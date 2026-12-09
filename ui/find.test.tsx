// SPDX-License-Identifier: MPL-2.0
//
// Finding a room by name is Rust's (`ClientState::find_rooms`, the
// terminal's filter): the page lists its answer for what was typed last,
// in its order (the room list's, not the order rooms are told in), and
// Enter opens the first of it.

import { expect, open, test } from "nsh/test";
import snapshot from "../ios/MothrixTests/Fixtures/snapshot.json";

function sent(app: Awaited<ReturnType<typeof open>>) {
  return app.host
    .posts()
    .filter((post) => post.name === "act")
    .map((post) => JSON.parse(String(post.data)));
}

test("the rooms found are Rust's, in its order, and Enter opens its first", async () => {
  const app = await open("entries/find-room.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  const rooms = snapshot.snapshot.rooms.map((room) => room.id);
  expect(rooms.length > 1).toBe(true);
  const asked = (query: string) => sent(app).filter((action) => action.type === "find_room" && action.query === query);
  // Asked at once, for nothing typed yet: the list as it is shown.
  await app.waitUntil(() => asked("").length > 0);
  await app.type("id:find", "!");
  await app.waitUntil(() => asked("!").length > 0);
  const answer = (number: number, query: string, found: string[]) =>
    app.host.send("event", JSON.stringify({ type: "found_rooms", asked: number, query, rooms: found }));
  // The answer for nothing typed comes late: not taken.
  await answer(asked("")[0].asked, "", rooms);
  const name = (key: string) => snapshot.snapshot.rooms.find((room) => room.id === key)!.name;
  expect(app.shows(`text:${name(rooms[0])}`)).toBe(false);
  // Rust's order, the last told room first.
  const order = [...rooms].reverse();
  await answer(asked("!")[0].asked, "!", order);
  await app.waitFor(`text:${name(order[0])}`);
  await app.submit("id:find");
  await app.waitUntil(() => sent(app).some((action) => action.type === "open"));
  expect(sent(app).find((action) => action.type === "open").room).toBe(order[0]);
});

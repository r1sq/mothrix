// SPDX-License-Identifier: MPL-2.0
//
// Searching messages: each search is a question of its own, and only the
// answer to the last one is shown. An answer for this room that comes
// after the search was asked again for all chats (or for other words) is
// not listed under it.

import { expect, open, test } from "nsh/test";
import snapshot from "../ios/MothrixTests/Fixtures/snapshot.json";

function sent(app: Awaited<ReturnType<typeof open>>) {
  return app.host
    .posts()
    .filter((post) => post.name === "act")
    .map((post) => JSON.parse(String(post.data)));
}

const hit = (text: string) => ({ room_id: "!a", room_name: "Lunch", event_id: "$1", sender: "Amy", text, ts_ms: 1 });

test("a late answer of this room's search is not shown under all chats", async () => {
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  await app.waitFor("text:Info");
  await app.press("text:Info");
  await app.press("text:Search in this room");
  await app.type("id:search", "lunch");
  await app.submit("id:search");
  await app.press("text:All chats");
  const searches = sent(app).filter((action) => action.type === "search");
  expect(searches.map((search) => search.everywhere)).toEqual([false, true]);
  const [here, everywhere] = searches.map((search) => search.asked);
  const answer = (asked: number, text: string) =>
    app.host.send("event", JSON.stringify({ type: "search_results", asked, query: "lunch", hits: [hit(text)] }));
  // This room's answer comes after all chats were asked: not shown.
  await answer(here, "only in this room");
  expect(app.shows("text:only in this room")).toBe(false);
  await answer(everywhere, "in all chats");
  await app.waitFor("text:in all chats");
  // Other words: the list before goes, and its answer does not come back.
  await app.clear("id:search");
  await app.type("id:search", "dinner");
  await app.submit("id:search");
  await app.waitUntil(() => !app.shows("text:in all chats"));
  await answer(everywhere, "in all chats");
  expect(app.shows("text:in all chats")).toBe(false);
});

test("the chats whose name has the words are listed above the messages, and one opens", async () => {
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  await app.waitFor("text:Info");
  await app.press("text:Info");
  await app.press("text:Search in this room");
  await app.type("id:search", "o");
  const asked = () => sent(app).filter((action) => action.type === "find_room" && action.query === "o");
  // Asked as it is typed, before Return.
  await app.waitUntil(() => asked().length > 0);
  const room = snapshot.snapshot.rooms[snapshot.snapshot.rooms.length - 1];
  await app.host.send("event", JSON.stringify({ type: "found_rooms", asked: asked()[0].asked, query: "o", rooms: [room.id] }));
  await app.waitFor("text:Chats");
  await app.press(`text:${room.name}`);
  await app.waitUntil(() => sent(app).some((action) => action.type === "open"));
  expect(sent(app).find((action) => action.type === "open").room).toBe(room.id);
});

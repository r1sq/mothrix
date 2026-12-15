// SPDX-License-Identifier: MPL-2.0
//
// The open polls page lists what Rust says waits for a vote (core's
// `open_polls`), in its order, with Rust's line about what the list is
// of. A poll pressed asks Rust to open its room at the poll's message,
// as a search hit.

import { expect, open, test } from "nsh/test";
import snapshot from "../ios/MothrixTests/Fixtures/snapshot.json";

function sent(app: Awaited<ReturnType<typeof open>>) {
  return app.host
    .posts()
    .filter((post) => post.name === "act")
    .map((post) => JSON.parse(String(post.data)));
}

const SCOPE = "Only polls this device has loaded are listed.";
const poll = (room_id: string, account: string, event_id: string, question: string) => ({
  room_id,
  room_name: "Lunch",
  account,
  event_id,
  ts_ms: 1,
  question,
  answers: ["Pizza", "Sushi"],
});
const answer = (asked: number, polls: unknown[], waiting = false, empty = "No open poll waits for your vote.") =>
  JSON.stringify({ type: "open_polls", asked, polls, waiting, scope: SCOPE, empty });

test("the open polls are listed with room, account and question under Rust's line, and one opens as a hit", async () => {
  const app = await open("entries/open-polls.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  const asked = () => sent(app).filter((action) => action.type === "open_polls");
  await app.waitUntil(() => asked().length > 0);
  const polls = [poll("work/!z", "Work", "$w", "Who brings the cake?"), poll("!z", "Home", "$h", "Where do we eat?")];
  // An answer to a question nobody asked is not listed.
  await app.host.send("event", answer(asked()[0].asked + 7, polls));
  expect(app.shows("id:poll-0")).toBe(false);
  // The first account's answer, the other still looked through.
  await app.host.send("event", answer(asked()[0].asked, [polls[1]], true));
  await app.waitFor("id:poll-0");
  expect(app.shows("text:Still looking…")).toBe(true);
  expect(app.shows("id:poll-1")).toBe(false);
  // Both: the same question's answer again, with all of them.
  await app.host.send("event", answer(asked()[0].asked, polls));
  await app.waitFor("id:poll-1");
  expect(app.shows("text:Still looking…")).toBe(false);
  expect(app.shows("text:Lunch · Work")).toBe(true);
  expect(app.shows("text:Lunch · Home")).toBe(true);
  expect(app.shows("text:Who brings the cake?")).toBe(true);
  expect(app.shows("text:Pizza · Sushi")).toBe(true);
  // What the list is of, in Rust's words.
  expect(app.shows(`text:${SCOPE}`)).toBe(true);

  // The second: its own room, at its message.
  const shown = () => sent(app).filter((action) => action.type === "show_hit");
  await app.press("id:poll-1");
  await app.waitUntil(() => shown().length === 1);
  expect([shown()[0].room, shown()[0].event_id]).toEqual(["!z", "$h"]);
  await app.waitFor("text:the page asked: opened");
});

test("with no open poll the page says what Rust says, and what the list is of", async () => {
  const app = await open("entries/open-polls.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  const asked = () => sent(app).filter((action) => action.type === "open_polls");
  await app.waitUntil(() => asked().length > 0);
  await app.host.send("event", answer(asked()[0].asked, [], true, "Looking…"));
  await app.waitFor("text:Looking…");
  await app.host.send("event", answer(asked()[0].asked, []));
  await app.waitFor("text:No open poll waits for your vote.");
  expect(app.shows("text:Looking…")).toBe(false);
  expect(app.shows(`text:${SCOPE}`)).toBe(true);
  expect(app.shows("id:poll-0")).toBe(false);
});

test("the search page leads to the open polls until words are typed, and a poll opened takes its pages away", async () => {
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  await app.waitFor("text:Info");
  await app.press("text:Info");
  await app.press("text:Search in this room");
  await app.waitFor("id:to-polls");
  await app.press("id:to-polls");
  const asked = () => sent(app).filter((action) => action.type === "open_polls");
  await app.waitUntil(() => asked().length > 0);
  const open_room = snapshot.snapshot.open_room;
  await app.host.send("event", answer(asked()[0].asked, [poll(open_room, "", "$here", "Where do we eat?")]));
  await app.waitFor("id:poll-0");
  // A poll of the room that is open: Rust is asked to show it there,
  // and the pages above the conversation go.
  await app.press("id:poll-0");
  await app.waitUntil(() => !app.shows("id:poll-0") && !app.shows("id:search"));
  const shown = sent(app).filter((action) => action.type === "show_hit");
  expect([shown[0].room, shown[0].event_id]).toEqual([open_room, "$here"]);
  // Words typed: the search page is for them.
  await app.press("text:Info");
  await app.press("text:Search in this room");
  await app.waitFor("id:to-polls");
  await app.type("id:search", "lunch");
  await app.waitUntil(() => !app.shows("id:to-polls"));
});

// SPDX-License-Identifier: MPL-2.0
//
// The drafts page lists what Rust says is written and not sent
// (`ClientState::draft_rows`), in its order: where, and only when asked
// what. A draft pressed asks Rust to open its own room and thread; the
// message box gets the text from Rust with `opened`, as always.

import { expect, open, test } from "nsh/test";
import snapshot from "../ios/MothrixTests/Fixtures/snapshot.json";

function sent(app: Awaited<ReturnType<typeof open>>) {
  return app.host
    .posts()
    .filter((post) => post.name === "act")
    .map((post) => JSON.parse(String(post.data)));
}

const draft = (room: string, thread: string | null, account: string, text: string, shown = false) => ({
  room,
  thread,
  place: thread ? "in a thread" : "",
  account,
  room_name: "Lunch",
  is_dm: false,
  text,
  shown,
});

// Two threads of one room, and a room of the same name on another account.
const drafts = [
  draft("!z", "$one", "Home", "to the first thread"),
  draft("!z", "$two", "Home", "to the second thread"),
  draft("work/!z", null, "Work", "to the other Lunch"),
  draft("!a", null, "Home", "to the room shown", true),
];

test("the drafts are listed without what is written until it is asked for, and each opens its own", async () => {
  const app = await open("entries/drafts.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  const asked = () => sent(app).filter((action) => action.type === "list_drafts");
  await app.waitUntil(() => asked().length > 0);
  // An answer to a question nobody asked is not listed.
  await app.host.send("event", JSON.stringify({ type: "drafts", asked: asked()[0].asked + 7, drafts }));
  expect(app.shows("id:draft-0")).toBe(false);
  await app.host.send("event", JSON.stringify({ type: "drafts", asked: asked()[0].asked, drafts }));
  await app.waitFor("id:draft-3");
  // Where: the account, and that it is a thread's.
  expect(app.shows("text:Home · in a thread")).toBe(true);
  expect(app.shows("text:Work")).toBe(true);
  expect(app.shows("text:Home · open now")).toBe(true);
  // Not what, until asked.
  for (const told of drafts) expect(app.shows(`text:${told.text}`)).toBe(false);
  await app.press("id:draft-texts");
  await app.waitFor("text:Hide what is written");
  for (const told of drafts) expect(app.shows(`text:${told.text}`)).toBe(true);
  await app.press("id:draft-texts");
  await app.waitFor("text:Show what is written");
  expect(app.shows("text:to the other Lunch")).toBe(false);

  // The second thread: its room and its thread, no other.
  const opened = () => sent(app).filter((action) => action.type === "open_draft");
  await app.press("id:draft-1");
  await app.waitUntil(() => opened().length === 1);
  expect([opened()[0].room, opened()[0].thread]).toEqual(["!z", "$two"]);
  await app.waitFor("text:the page asked: done");
  // The room of the same name on the other account.
  await app.press("id:draft-2");
  await app.waitUntil(() => opened().length === 2);
  expect([opened()[1].room, opened()[1].thread]).toEqual(["work/!z", null]);
  // The one that is open: nothing to open, back to it.
  await app.press("id:draft-3");
  await app.waitFor("text:the page asked: shown");
  expect(opened().length).toBe(2);
});

test("with no draft the page says so", async () => {
  const app = await open("entries/drafts.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  const asked = () => sent(app).filter((action) => action.type === "list_drafts");
  await app.waitUntil(() => asked().length > 0);
  await app.host.send("event", JSON.stringify({ type: "drafts", asked: asked()[0].asked, drafts: [] }));
  await app.waitFor("text:Nothing is written and not sent.");
  expect(app.shows("id:draft-texts")).toBe(false);
});

test("the search page leads to the drafts until words are typed, and a draft opened takes its pages away", async () => {
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  await app.waitFor("text:Info");
  await app.press("text:Info");
  await app.press("text:Search in this room");
  await app.waitFor("id:to-drafts");
  await app.press("id:to-drafts");
  const asked = () => sent(app).filter((action) => action.type === "list_drafts");
  await app.waitUntil(() => asked().length > 0);
  const open_room = snapshot.snapshot.open_room;
  const told = [draft(open_room, "$one", "", "to a thread here"), draft(open_room, null, "", "to this room", true)];
  await app.host.send("event", JSON.stringify({ type: "drafts", asked: asked()[0].asked, drafts: told }));
  await app.waitFor("id:draft-1");
  // The draft of the room that is open: the pages above it go, and
  // Rust is asked to open nothing.
  await app.press("id:draft-1");
  await app.waitUntil(() => !app.shows("id:draft-1") && !app.shows("id:search"));
  expect(sent(app).some((action) => action.type === "open_draft")).toBe(false);
  // Words typed: the search page is for them.
  await app.press("text:Info");
  await app.press("text:Search in this room");
  await app.waitFor("id:to-drafts");
  await app.type("id:search", "lunch");
  await app.waitUntil(() => !app.shows("id:to-drafts"));
});

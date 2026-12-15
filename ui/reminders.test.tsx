// SPDX-License-Identifier: MPL-2.0
//
// The reminders page lists what Rust says one asked to be reminded of
// (`ClientState::reminder_rows`), in its order and its words: where, and
// when it is due. A reminder pressed asks Rust to go to its message; one
// that cannot be gone to stays on the page. Each is dismissed or put to
// another time, for which Rust's times are listed; a message's menu asks
// for a new one the same way.

import { expect, open, test } from "nsh/test";
import snapshot from "../ios/MothrixTests/Fixtures/snapshot.json";

function sent(app: Awaited<ReturnType<typeof open>>) {
  return app.host
    .posts()
    .filter((post) => post.name === "act")
    .map((post) => JSON.parse(String(post.data)));
}

const reminder = (room: string, event_id: string, when: string, more: Record<string, unknown> = {}) => ({
  room,
  thread: null,
  event_id,
  account: "",
  room_name: "Lunch",
  is_dm: false,
  place: "",
  when,
  due: when.startsWith("due"),
  gone: "",
  text: "",
  ...more,
});

// One whose account does not run here, one due in a thread, one to come.
const reminders = [
  reminder("old/!q", "$o", "due since yesterday 14:00", { room_name: "", gone: "its account is not signed in here" }),
  reminder("!z", "$t", "due since 14:00", { thread: "$root", account: "Home", place: "in a thread", text: "bring the cake" }),
  reminder("work/!z", "$w", "tomorrow 9:00", { account: "Work" }),
];

const choices = [
  { key: "hour", label: "In an hour", when: "today 15:20", due: 1 },
  { key: "tomorrow", label: "Tomorrow morning", when: "tomorrow 9:00", due: 2 },
];

const told = (asked: number, list: unknown[]) => JSON.stringify({ type: "reminders", asked, reminders: list });

test("the reminders are listed in Rust's words, and one pressed goes to its message or stays where that is gone", async () => {
  const app = await open("entries/reminders.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  const asked = () => sent(app).filter((action) => action.type === "list_reminders");
  await app.waitUntil(() => asked().length > 0);
  // An answer to a question nobody asked is not listed.
  await app.host.send("event", told(asked()[0].asked + 7, reminders));
  expect(app.shows("id:reminder-0")).toBe(false);
  await app.host.send("event", told(asked()[0].asked, reminders));
  await app.waitFor("id:reminder-2");
  // Where and when, as Rust says them; the words of the one loaded.
  expect(app.shows("text:due since yesterday 14:00")).toBe(true);
  expect(app.shows("text:its account is not signed in here")).toBe(true);
  expect(app.shows("text:A chat")).toBe(true);
  expect(app.shows("text:Home · in a thread")).toBe(true);
  expect(app.shows("text:bring the cake")).toBe(true);
  expect(app.shows("text:tomorrow 9:00")).toBe(true);

  // The one in a thread: Rust is told which message, and the pages go.
  const opened = () => sent(app).filter((action) => action.type === "open_reminder");
  await app.press("id:reminder-1");
  await app.waitUntil(() => opened().length === 1);
  expect([opened()[0].room, opened()[0].event_id]).toEqual(["!z", "$t"]);
  await app.waitFor("text:the page asked: opened");
  // The other account's room of the same name: its own.
  await app.press("id:reminder-2");
  await app.waitUntil(() => opened().length === 2);
  expect([opened()[1].room, opened()[1].event_id]).toEqual(["work/!z", "$w"]);
});

test("a reminder that cannot be gone to keeps the page, and is dismissed there", async () => {
  const app = await open("entries/reminders.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  const asked = () => sent(app).filter((action) => action.type === "list_reminders");
  await app.waitUntil(() => asked().length > 0);
  await app.host.send("event", told(asked()[0].asked, reminders));
  await app.waitFor("id:reminder-0");
  // Rust is asked (it says why nothing opens); the page stays.
  await app.press("id:reminder-0");
  await app.waitUntil(() => sent(app).some((action) => action.type === "open_reminder"));
  expect(app.shows("text:the page asked: opened")).toBe(false);
  expect(app.shows("id:reminder-0")).toBe(true);
  // Dismissed: Rust is told which, and tells the list again.
  await app.press("id:reminder-dismiss-0");
  const dismissed = () => sent(app).filter((action) => action.type === "dismiss_reminder");
  await app.waitUntil(() => dismissed().length === 1);
  expect([dismissed()[0].room, dismissed()[0].event_id]).toEqual(["old/!q", "$o"]);
  await app.host.send("event", told(asked()[0].asked, reminders.slice(1)));
  await app.waitUntil(() => !app.shows("text:its account is not signed in here"));
  expect(app.shows("id:reminder-1")).toBe(true);
  // None left: the page says so.
  await app.host.send("event", told(asked()[0].asked, []));
  await app.waitFor("id:no-reminders");
});

test("another time is one of Rust's, taken for the reminder it was asked for", async () => {
  const app = await open("entries/reminders.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  const asked = (type: string) => sent(app).filter((action) => action.type === type);
  await app.waitUntil(() => asked("list_reminders").length > 0);
  await app.host.send("event", told(asked("list_reminders")[0].asked, reminders));
  await app.waitFor("id:reminder-again-2");
  await app.press("id:reminder-again-2");
  await app.waitUntil(() => asked("remind_choices").length > 0);
  await app.host.send(
    "event",
    JSON.stringify({ type: "remind_choices", asked: asked("remind_choices")[0].asked, choices }),
  );
  await app.waitFor("id:remind-tomorrow");
  expect(app.shows("text:Tomorrow morning")).toBe(true);
  expect(app.shows("text:today 15:20")).toBe(true);
  await app.press("id:remind-hour");
  await app.waitUntil(() => asked("reschedule_reminder").length === 1);
  const again = asked("reschedule_reminder")[0];
  expect([again.room, again.event_id, again.when]).toEqual(["work/!z", "$w", "hour"]);
  await app.waitFor("text:the page asked: done");
  // Nothing was made anew.
  expect(asked("remind").length).toBe(0);
});

test("a message's reminder is made for the conversation it was asked in, at the time taken", async () => {
  const app = await open("entries/remind.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  const asked = (type: string) => sent(app).filter((action) => action.type === type);
  await app.waitUntil(() => asked("remind_choices").length > 0);
  await app.host.send(
    "event",
    JSON.stringify({ type: "remind_choices", asked: asked("remind_choices")[0].asked, choices }),
  );
  await app.waitFor("id:remind-tomorrow");
  // Another conversation is shown by the time a time is taken.
  await app.host.send(
    "event",
    JSON.stringify({ type: "opened", room: "work/!b", thread: null, pinned: false, draft: "" }),
  );
  await app.press("id:remind-tomorrow");
  await app.waitUntil(() => asked("remind").length === 1);
  const made = asked("remind")[0];
  expect([made.event_id, made.when, made.in_room]).toEqual(["$1", "tomorrow", snapshot.snapshot.open_room]);
  await app.waitFor("text:the page asked: done");
  expect(asked("reschedule_reminder").length).toBe(0);
});

test("the search page leads to the reminders and says how many are due", async () => {
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  await app.waitFor("text:Info");
  await app.press("text:Info");
  await app.press("text:Search in this room");
  await app.waitFor("id:to-reminders");
  expect(app.shows("text:messages to come back to")).toBe(true);
  await app.host.send("event", JSON.stringify({ type: "reminders_due", due: 2 }));
  await app.waitFor("text:2 due");
  await app.press("id:to-reminders");
  const asked = () => sent(app).filter((action) => action.type === "list_reminders");
  await app.waitUntil(() => asked().length > 0);
  const open_room = snapshot.snapshot.open_room;
  await app.host.send("event", told(asked()[0].asked, [reminder(open_room, "$1", "due since 14:00")]));
  await app.waitFor("id:reminder-0");
  // One of the room that is open: the pages above the conversation go.
  await app.press("id:reminder-0");
  await app.waitUntil(() => !app.shows("id:reminder-0") && !app.shows("id:search"));
  const opened = sent(app).filter((action) => action.type === "open_reminder");
  expect([opened[0].room, opened[0].event_id]).toEqual([open_room, "$1"]);
});

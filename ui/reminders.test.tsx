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
import { pickedText } from "./src/Reminders";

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

/** Answer the last `remind_at` as Rust would: read, or refused. */
async function understood(app: Awaited<ReturnType<typeof open>>, when: string, why = "") {
  const asked = sent(app).filter((action) => action.type === "remind_at");
  const last = asked[asked.length - 1];
  await app.host.send("event", JSON.stringify({ type: "remind_at", asked: last.asked, text: last.text, when, why }));
  return last;
}

test("a typed time is read by Rust, shown under the field, and taken only once it is understood", async () => {
  const app = await open("entries/remind.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  const asked = (type: string) => sent(app).filter((action) => action.type === type);
  await app.waitUntil(() => asked("remind_choices").length > 0);
  await app.host.send(
    "event",
    JSON.stringify({ type: "remind_choices", asked: asked("remind_choices")[0].asked, choices, today: "2026-12-15" }),
  );
  await app.waitFor("id:remind-at");
  // Until something is typed nothing is said under the field.
  expect(app.shows("id:remind-understood")).toBe(false);
  // The times offered stay above the field.
  expect(app.shows("id:remind-tomorrow")).toBe(true);
  await app.type("id:remind-at", "30.2.");
  // Asked at each change, with the text as it is then.
  await app.waitUntil(() => asked("remind_at").some((action) => action.text === "30.2."));
  expect(asked("remind_at").some((action) => action.text === "30.")).toBe(true);
  // An answer to an earlier question is not shown for this text.
  const earlier = asked("remind_at").find((action) => action.text === "30.");
  await app.host.send(
    "event",
    JSON.stringify({ type: "remind_at", asked: earlier.asked, text: "30.", when: "", why: "an earlier answer" }),
  );
  expect(app.shows("text:an earlier answer")).toBe(false);
  const why = "No such day: 30.2. Type a date like 24.12. or 2026-12-24.";
  await understood(app, "", why);
  await app.waitFor(`text:${why}`);
  // Refused: neither the button nor the return key takes it, the page stays.
  await app.press("id:remind-set");
  await app.submit("id:remind-at");
  expect(asked("remind").length).toBe(0);
  expect(app.shows("text:the page asked: done")).toBe(false);

  // More typed: the reason goes with the new question, and the time
  // Rust reads shows in its words.
  await app.type("id:remind-at", " 15:30");
  await app.waitUntil(() => asked("remind_at").some((action) => action.text === "30.2. 15:30"));
  expect(app.shows(`text:${why}`)).toBe(false);
  await understood(app, "Thu 24 Dec, 15:30");
  await app.waitFor("text:Thu 24 Dec, 15:30");
  // Another conversation is shown by the time it is taken.
  await app.host.send(
    "event",
    JSON.stringify({ type: "opened", room: "work/!b", thread: null, pinned: false, draft: "" }),
  );
  await app.press("id:remind-set");
  await app.waitUntil(() => asked("remind").length === 1);
  const made = asked("remind")[0];
  // The text goes to Rust as it was typed, in place of a choice's key.
  expect([made.event_id, made.at, made.when, made.in_room]).toEqual([
    "$1",
    "30.2. 15:30",
    undefined,
    snapshot.snapshot.open_room,
  ]);
  await app.waitFor("text:the page asked: done");
  expect(asked("reschedule_reminder").length).toBe(0);
});

test("a reminder is put to a typed time with the return key", async () => {
  const app = await open("entries/reminders.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  const asked = (type: string) => sent(app).filter((action) => action.type === type);
  await app.waitUntil(() => asked("list_reminders").length > 0);
  await app.host.send("event", told(asked("list_reminders")[0].asked, reminders));
  await app.waitFor("id:reminder-again-2");
  await app.press("id:reminder-again-2");
  await app.waitFor("id:remind-at");
  await app.type("id:remind-at", "fri 8:15");
  await app.waitUntil(() => asked("remind_at").some((action) => action.text === "fri 8:15"));
  await understood(app, "Fri 8:15");
  await app.waitFor("text:Fri 8:15");
  await app.submit("id:remind-at");
  await app.waitUntil(() => asked("reschedule_reminder").length === 1);
  const again = asked("reschedule_reminder")[0];
  expect([again.room, again.event_id, again.at, again.when]).toEqual(["work/!z", "$w", "fri 8:15", undefined]);
  await app.waitFor("text:the page asked: done");
  expect(asked("remind").length).toBe(0);
});

test("a calendar's pick is the field's text, as one would type it", () => {
  expect(pickedText("2026-12-24T15:30")).toBe("24.12.2026 15:30");
  expect(pickedText("2027-01-05T09:05")).toBe("5.1.2027 9:05");
  expect(pickedText("2026-12-24")).toBe("24.12.2026");
  expect(pickedText("soon")).toBe("soon");
  // Nothing picked, a pick cleared, a range (never asked for).
  expect(pickedText(null)).toBe(null);
  expect(pickedText("")).toBe(null);
  expect(pickedText(["2026-12-24", null])).toBe(null);
});

test("a day picked from the calendar goes into the field and to Rust as typed text does", async () => {
  const app = await open("entries/remind.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  const asked = (type: string) => sent(app).filter((action) => action.type === type);
  await app.waitUntil(() => asked("remind_choices").length > 0);
  await app.host.send(
    "event",
    JSON.stringify({ type: "remind_choices", asked: asked("remind_choices")[0].asked, choices, today: "2026-12-15" }),
  );
  await app.waitFor("id:remind-pick");
  await app.press("id:remind-pick");
  await app.waitFor("id:remind-picked");
  // The month of the day Rust says it is, with its days and a time.
  expect(app.shows("text:Dec")).toBe(true);
  expect(app.shows("text:2026")).toBe(true);
  expect(app.shows("text:Time")).toBe(true);
  // A day before today takes no press.
  await expect(app.press("text:14")).rejects.toMatchObject({ code: "ERR_NSH_TEST_DISABLED" });
  expect(asked("remind_at").every((action) => action.text === "")).toBe(true);
  // A day picked: the calendar stays for the time, and the pick is the
  // field's text, which Rust is asked about as about typed text.
  await app.press("text:24");
  const picked = "24.12.2026 9:00";
  await app.waitUntil(() => asked("remind_at").some((action) => action.text === picked));
  expect(app.shows("id:remind-picked")).toBe(true);
  // Nothing is set by the pick.
  expect(asked("remind").length).toBe(0);
  await app.press("id:remind-picked");
  await app.waitUntil(() => !app.shows("id:remind-picked"));
  const last = await understood(app, "Thu 24 Dec, 9:00");
  expect(last.text).toBe(picked);
  await app.waitFor("text:Thu 24 Dec, 9:00");
  // The same button takes it, as the typed text's `at`.
  await app.press("id:remind-set");
  await app.waitUntil(() => asked("remind").length === 1);
  expect([asked("remind")[0].event_id, asked("remind")[0].at, asked("remind")[0].when]).toEqual(["$1", picked, undefined]);
  await app.waitFor("text:the page asked: done");
});

test("where the system has a picker of its own, its pick goes into the field and no calendar opens", async () => {
  const askedOf: unknown[] = [];
  const app = await open("entries/remind.tsx", {
    host: {
      handlers: {
        ready: null,
        act: null,
        // The iPhone's wheels: asked with what was picked before.
        pickDateTime: (data: unknown) => {
          askedOf.push(data);
          return "2026-12-24T15:30";
        },
      },
    },
  });
  await app.host.send("event", JSON.stringify(snapshot));
  const asked = (type: string) => sent(app).filter((action) => action.type === type);
  await app.waitUntil(() => asked("remind_choices").length > 0);
  await app.host.send(
    "event",
    JSON.stringify({ type: "remind_choices", asked: asked("remind_choices")[0].asked, choices, today: "2026-12-15" }),
  );
  await app.waitFor("id:remind-pick");
  await app.press("id:remind-pick");
  // As one would type it, and asked of Rust as typed text is.
  await app.waitUntil(() => asked("remind_at").some((action) => action.text === "24.12.2026 15:30"));
  expect(askedOf).toEqual([{ at: null }]);
  expect(app.shows("id:remind-picked")).toBe(false);
  // Nothing is set by the pick; asked again, the wheels start there.
  expect(asked("remind").length).toBe(0);
  await app.press("id:remind-pick");
  await app.waitUntil(() => askedOf.length === 2);
  expect(askedOf[1]).toEqual({ at: "2026-12-24T15:30" });
});

test("where the system has a picker of its own, a message's reminder is its pick and no page comes", async () => {
  // The iPhone's wheels: given up once, then a time taken.
  const picks = ["", "2026-12-24T15:30"];
  const askedOf: unknown[] = [];
  const app = await open("entries/ask-when.tsx", {
    host: {
      handlers: {
        ready: null,
        act: null,
        pickDateTime: (data: unknown) => {
          askedOf.push(data);
          return picks.shift();
        },
      },
    },
  });
  await app.host.send("event", JSON.stringify(snapshot));
  const asked = (type: string) => sent(app).filter((action) => action.type === type);
  await app.waitFor("id:ask");
  await app.press("id:ask");
  await app.waitUntil(() => askedOf.length === 1);
  await app.press("id:ask");
  await app.waitUntil(() => asked("remind").length === 1);
  // As typed text, for Rust to read, for the conversation shown.
  const made = asked("remind")[0];
  expect([made.event_id, made.at, made.in_room]).toEqual(["$1", "24.12.2026 15:30", snapshot.snapshot.open_room]);
  expect(askedOf).toEqual([{ at: null }, { at: null }]);
  // Neither the pick given up nor the one taken asked for the page.
  expect(app.shows("text:asked for the page")).toBe(false);
  expect(asked("remind_choices").length).toBe(0);
});

test("without a picker of the system's, a message's reminder asks for the page of the times", async () => {
  const app = await open("entries/ask-when.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  await app.waitFor("id:ask");
  await app.press("id:ask");
  await app.waitFor("text:asked for the page");
  expect(sent(app).filter((action) => action.type === "remind").length).toBe(0);
});

test("where the system has a picker of its own, another time for a reminder is its pick", async () => {
  const app = await open("entries/reminders.tsx", {
    host: { handlers: { ready: null, act: null, pickDateTime: () => "2026-12-24T15:30" } },
  });
  await app.host.send("event", JSON.stringify(snapshot));
  const asked = (type: string) => sent(app).filter((action) => action.type === type);
  await app.waitUntil(() => asked("list_reminders").length > 0);
  await app.host.send("event", told(asked("list_reminders")[0].asked, reminders));
  await app.waitFor("id:reminder-again-2");
  await app.press("id:reminder-again-2");
  await app.waitUntil(() => asked("reschedule_reminder").length === 1);
  const again = asked("reschedule_reminder")[0];
  expect([again.room, again.event_id, again.at]).toEqual(["work/!z", "$w", "24.12.2026 15:30"]);
  // The list stays; no page of times was made, nothing made anew.
  expect(app.shows("id:reminder-again-2")).toBe(true);
  expect(asked("remind_choices").length).toBe(0);
  expect(asked("remind").length).toBe(0);
});

test("typing after a pick gives the pick up, and a time Rust refuses is not taken", async () => {
  const app = await open("entries/remind.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  const asked = (type: string) => sent(app).filter((action) => action.type === type);
  await app.waitUntil(() => asked("remind_choices").length > 0);
  await app.host.send(
    "event",
    JSON.stringify({ type: "remind_choices", asked: asked("remind_choices")[0].asked, choices, today: "2026-12-15" }),
  );
  await app.waitFor("id:remind-pick");
  await app.press("id:remind-pick");
  await app.waitFor("id:remind-picked");
  // Today can be picked; at its time of nine it may be past, which is
  // Rust's to say.
  await app.press("text:15");
  await app.waitUntil(() => asked("remind_at").some((action) => action.text === "15.12.2026 9:00"));
  await app.press("id:remind-picked");
  const why = "That is past: today 9:00. Type a time still to come, like 15:30 or tomorrow 9:00.";
  await understood(app, "", why);
  await app.waitFor(`text:${why}`);
  await app.press("id:remind-set");
  expect(asked("remind").length).toBe(0);
  // Typed onto the pick: the text is the field's, and asked about.
  await app.type("id:remind-at", "x");
  await app.waitUntil(() => asked("remind_at").some((action) => action.text === "15.12.2026 9:00x"));
  expect(app.shows(`text:${why}`)).toBe(false);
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

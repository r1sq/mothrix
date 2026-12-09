// SPDX-License-Identifier: MPL-2.0
//
// A room's settings in its info: each choice is offered with what Rust
// says it means, and only what Rust says cannot be undone is asked about
// once more. A person's menu lists only what Rust offers for them, and
// asks before what Rust says to ask about. Rust's answers are played by
// this test (the samples mothrix-ffi writes, changed a little).

import { expect, open, test } from "nsh/test";
import events from "../ios/MothrixTests/Fixtures/events.json";
import snapshot from "../ios/MothrixTests/Fixtures/snapshot.json";

const choice = (value: string, label: string, more: { current?: boolean; warning?: string; ask?: boolean } = {}) => ({
  value,
  label,
  current: more.current ?? false,
  warning: more.warning ?? null,
  ask: more.ask ?? false,
});

const rows = [
  {
    key: "joining",
    label: "Who may join",
    value: "only who is invited",
    choices: [
      choice("invite", "only who is invited", { current: true }),
      choice("public", "anyone", { warning: "Anyone who knows the room's address can then come in." }),
    ],
    note: null,
  },
  {
    key: "encryption",
    label: "Encryption",
    value: "off",
    choices: [
      choice("off", "off", { current: true }),
      choice("on", "on", { warning: "It cannot be turned off again.", ask: true }),
    ],
    note: null,
  },
  { key: "history", label: "Who can read the history", value: "members, all of it", choices: [], note: "Set elsewhere." },
];

/** The room's info, its details told with the rows above. */
async function inInfo() {
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  await app.waitFor("text:Info");
  await app.press("text:Info");
  await app.waitUntil(() => sent(app).some((action) => action.type === "room_details"));
  const details = JSON.parse(JSON.stringify(events.find((event: { type: string }) => event.type === "room_details")));
  // The answer to the page's question, as Rust tells it.
  details.asked = sent(app).find((action) => action.type === "room_details").asked;
  details.admin.settings = rows;
  await app.host.send("event", JSON.stringify(details));
  await app.waitFor("text:Encryption");
  return app;
}

function sent(app: Awaited<ReturnType<typeof open>>) {
  return app.host
    .posts()
    .filter((post) => post.name === "act")
    .map((post) => JSON.parse(String(post.data)));
}

const set = (app: Awaited<ReturnType<typeof open>>) =>
  sent(app)
    .filter((action) => action.type === "set_room_setting")
    .map((action) => [action.room, action.key, action.value]);

test("a choice that can be undone is set at once, its meaning said with it", async () => {
  const app = await inInfo();
  app.onDialog((dialog) => (dialog.buttons.includes("anyone") ? "anyone" : null));
  await app.press("text:Who may join");
  await app.waitUntil(() => set(app).length > 0);
  expect(set(app)).toEqual([["!a", "joining", "public"]]);
  // One dialog, which said what "anyone" means; nothing asked after it.
  const dialogs = app.dialogs();
  expect(dialogs.length).toBe(1);
  expect(dialogs[0].message).toContain("anyone: Anyone who knows the room's address can then come in.");
});

test("a choice that cannot be undone is asked about once more", async () => {
  const app = await inInfo();
  const answers = ["on", "Cancel", "on", "Do it"];
  app.onDialog((dialog) => (dialog.buttons.includes(answers[0]) ? answers.shift()! : null));
  await app.press("text:Encryption");
  await app.waitUntil(() => answers.length === 2);
  expect(set(app)).toEqual([]);
  const asked = app.dialogs()[1];
  expect(asked.title).toBe("Encryption: on?");
  expect(asked.message).toBe("It cannot be turned off again.");
  await app.press("text:Encryption");
  await app.waitUntil(() => set(app).length > 0);
  expect(set(app)).toEqual([["!a", "encryption", "on"]]);
});

test("the current value, and a row that cannot be changed, send nothing", async () => {
  const app = await inInfo();
  app.onDialog((dialog) => (dialog.buttons.includes("off") ? "off" : dialog.buttons.includes("OK") ? "OK" : null));
  await app.press("text:Encryption");
  await app.press("text:Who can read the history");
  await app.waitUntil(() => app.dialogs().length === 2);
  expect(app.dialogs()[1].message).toBe("Set elsewhere.");
  expect(set(app)).toEqual([]);
});

/** The room's info with the sample's people: Amy (we, who may only lower
 * our role), Ben (who may be talked to, removed and banned, asked about
 * first) and Eve (banned, to let back). */
async function withPeople() {
  const app = await inInfo();
  await app.waitFor("text:Ben");
  return app;
}

const kicked = (app: Awaited<ReturnType<typeof open>>) =>
  sent(app)
    .filter((action) => action.type === "kick")
    .map((action) => action.user_id);

test("a person's menu lists only what Rust offers for them", async () => {
  const app = await withPeople();
  app.onDialog(() => "Cancel");
  await app.press("text:Ben");
  await app.waitUntil(() => app.dialogs().length === 1);
  expect(app.dialogs()[0].buttons).toEqual(["Message", "Verify", "Remove from room", "Ban", "Cancel"]);
  // Ourselves: no chat, no verification, nobody removed; our role only.
  await app.press("text:Amy");
  await app.waitUntil(() => app.dialogs().length === 2);
  expect(app.dialogs()[1].buttons).toEqual(["Role: admin…", "Cancel"]);
  expect(sent(app).filter((action) => action.type !== "room_details")).toEqual([]);
});

test("removing someone is asked about first, in Rust's words", async () => {
  const app = await withPeople();
  const answers = ["Remove from room", "Cancel", "Remove from room", "Remove"];
  app.onDialog((dialog) => (dialog.buttons.includes(answers[0]) ? answers.shift()! : null));
  await app.press("text:Ben");
  await app.waitUntil(() => answers.length === 2);
  expect(kicked(app)).toEqual([]);
  expect(app.dialogs()[1].title).toBe("Remove Ben from this room?");
  await app.press("text:Ben");
  await app.waitUntil(() => kicked(app).length > 0);
  expect(kicked(app)).toEqual(["@ben:example.org"]);
});

test("the banned whom Rust lets back are let back at once", async () => {
  const app = await withPeople();
  await app.waitFor("text:Eve");
  await app.press("text:Eve");
  await app.waitUntil(() => sent(app).some((action) => action.type === "unban"));
  expect(app.dialogs()).toEqual([]);
  expect(sent(app).filter((action) => action.type === "unban")).toEqual([
    { type: "unban", room: "!a", user_id: "@eve:example.org", in_room: "!a" },
  ]);
});

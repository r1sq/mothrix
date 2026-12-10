// SPDX-License-Identifier: MPL-2.0
//
// An account's menu in the settings: where its push notifications go
// (one stopped), and resetting its identity with the password, typed
// hidden. Rust's answers are played by this test.

import { expect, open, test } from "nsh/test";
import snapshot from "../ios/MothrixTests/Fixtures/snapshot.json";

async function inSettings() {
  const told = JSON.parse(JSON.stringify(snapshot));
  told.snapshot.open_room = null;
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(told));
  await app.waitFor("text:Settings");
  await app.press("text:Settings");
  await app.waitFor("text:work");
  return app;
}

function sent(app: Awaited<ReturnType<typeof open>>) {
  return app.host
    .posts()
    .filter((post) => post.name === "act")
    .map((post) => JSON.parse(String(post.data)));
}

test("an account's push targets are listed and one is stopped", async () => {
  const app = await inSettings();
  const answers = ["Push notifications…", "Old phone (mothrix)", "Stop"];
  app.onDialog((dialog) => dialog.buttons.find((button) => button === answers[0] && answers.shift()) ?? null);
  await app.press("text:work");
  await app.waitUntil(() => sent(app).some((action) => action.type === "pushers"));
  const asked = sent(app).find((action) => action.type === "pushers");
  expect(asked.account).toBe(1);
  // An answer to no question the screens asked is not listed.
  const targets = [{ app_id: "app", pushkey: "gone", app: "mothrix", device: "Gone", this_device: false }];
  await app.host.send("event", JSON.stringify({ type: "pushers", asked: asked.asked + 1, account: 1, pushers: targets }));
  await app.host.send(
    "event",
    JSON.stringify({
      type: "pushers",
      asked: asked.asked,
      account: 1,
      pushers: [
        { app_id: "app", pushkey: "mine", app: "mothrix", device: "iPhone", this_device: true },
        { app_id: "app", pushkey: "old", app: "mothrix", device: "Old phone", this_device: false },
      ],
    }),
  );
  await app.waitUntil(() => sent(app).some((action) => action.type === "remove_pusher"));
  const removed = sent(app).find((action) => action.type === "remove_pusher");
  expect([removed.account, removed.pushkey]).toEqual([1, "old"]);
});

test("the identity is reset only when confirmed, with the password", async () => {
  const app = await inSettings();
  const answers = ["Reset identity…", "Reset"];
  app.onDialog((dialog) => dialog.buttons.find((button) => button === answers[0] && answers.shift()) ?? null);
  await app.press("text:work");
  // The password in the dialog the screens draw: hidden as it is typed.
  await app.waitFor("id:asked");
  await app.type("id:asked", "hunter2");
  await app.press("text:Reset");
  await app.waitUntil(() => sent(app).some((action) => action.type === "reset_identity"));
  const reset = sent(app).find((action) => action.type === "reset_identity");
  expect([reset.account, reset.password]).toEqual([1, "hunter2"]);
});

test("an account is renamed: the question starts with its name, and what is answered goes to Rust", async () => {
  const app = await inSettings();
  const answers = ["Rename…", "Rename"];
  app.onDialog((dialog) => dialog.buttons.find((button) => button === answers[0] && answers.shift()) ?? null);
  await app.press("text:work");
  // The phone's alert, answered as it was offered (headless runs type nothing into it).
  await app.waitUntil(() => sent(app).some((action) => action.type === "rename_account"));
  const renamed = sent(app).find((action) => action.type === "rename_account");
  expect([renamed.account, renamed.name]).toEqual([1, "work"]);
});

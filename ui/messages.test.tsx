// SPDX-License-Identifier: MPL-2.0
//
// What the conversation does as the terminal does: folding a long
// message; formats and emoji in the message box. Rust's answers are
// played by this test (the samples mothrix-ffi writes, changed a little).
// The message's own menu (earlier versions, select text, copy code) is the
// system's on the iPhone, which the headless engine does not open.

import { expect, open, test } from "nsh/test";
import snapshot from "../ios/MothrixTests/Fixtures/snapshot.json";

/** The app with the sample snapshot, its first message long, folded
 * after two lines. */
async function started() {
  const told = JSON.parse(JSON.stringify(snapshot));
  const first = told.snapshot.items[0];
  first.body = Array.from({ length: 12 }, (_, line) => `line ${line + 1}`).join("\n");
  first.blocks = [];
  first.copy = first.body;
  told.snapshot.settings.prefs.long_messages = 2;
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(told));
  await app.waitFor("text:Yes!");
  return app;
}

function sent(app: Awaited<ReturnType<typeof open>>) {
  return app.host
    .posts()
    .filter((post) => post.name === "act")
    .map((post) => JSON.parse(String(post.data)));
}

test("a long message is folded, and opens and folds again", async () => {
  const app = await started();
  await app.waitFor("text:Show more");
  await app.press("text:Show more");
  await app.waitFor("text:Show less");
  await app.press("text:Show less");
  await app.waitFor("text:Show more");
  // A short one is not.
  expect(app.count("text:Show more")).toBe(1);
});

test("a format goes to Rust with the box's text and comes back into it", async () => {
  const app = await started();
  await app.type("text:Message", "hello");
  app.onDialog((dialog) => dialog.buttons.find((button) => button.startsWith("Bold")) ?? null);
  await app.press("label:Format");
  await app.waitUntil(() => sent(app).some((action) => action.type === "format"));
  const asked = sent(app).find((action) => action.type === "format");
  expect(asked.text).toBe("hello");
  expect(asked.format).toBe("bold");
  await app.host.send("event", JSON.stringify({ type: "formatted", text: "**hello**", start: 2, end: 7 }));
  await app.waitUntil(() => app.value("id:composer") === "**hello**");
  // The same answer again, after more was typed, is taken too.
  await app.type("id:composer", " x");
  await app.press("label:Format");
  await app.host.send("event", JSON.stringify({ type: "formatted", text: "**hello**", start: 2, end: 7 }));
  await app.waitUntil(() => app.value("id:composer") === "**hello**");
});

test("an emoji from the picker goes into the box and counts as used", async () => {
  const app = await started();
  app.onDialog((dialog) => (dialog.buttons.includes("Emoji") ? "Emoji" : null));
  await app.press("text:+");
  await app.waitFor("text:TAKEN MOST");
  await app.press("label:🦋");
  await app.waitUntil(() => (app.value("id:composer") ?? "").includes("🦋"));
  expect(sent(app).some((action) => action.type === "used_emoji" && action.emoji === "🦋")).toBe(true);
});

// SPDX-License-Identifier: MPL-2.0
//
// What the conversation does as the terminal does: folding a long
// message; formats and emoji in the message box. Rust's answers are
// played by this test (the samples mothrix-ffi writes, changed a little).
// The message's menu is drawn here (a sheet on the iPhone), with the
// favourite emoji in a row at its bottom.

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
  const answer = { type: "formatted", asked: asked.asked, text: "**hello**", start: 2, end: 7 };
  // An answer to another question (another box's) is not taken.
  await app.host.send("event", JSON.stringify({ ...answer, asked: asked.asked + 1000, text: "not this" }));
  await app.host.send("event", JSON.stringify(answer));
  await app.waitUntil(() => app.value("id:composer") === "**hello**");
  // The same text again, after more was typed, is taken too.
  await app.type("id:composer", " x");
  await app.press("label:Format");
  await app.waitUntil(() => sent(app).filter((action) => action.type === "format").length === 2);
  const again = sent(app).filter((action) => action.type === "format").pop();
  expect(again.asked === asked.asked).toBe(false);
  await app.host.send("event", JSON.stringify({ ...answer, asked: again.asked }));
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

test("the emoji page shows what Rust found for the words typed, and only for the last", async () => {
  const app = await started();
  app.onDialog((dialog) => (dialog.buttons.includes("Emoji") ? "Emoji" : null));
  await app.press("text:+");
  await app.waitFor("text:TAKEN MOST");
  await app.type("text:Find an emoji", "heart red");
  const asked = () => sent(app).filter((action) => action.type === "find_emoji");
  await app.waitUntil(() => asked().some((action) => action.query === "heart red"));
  const question = asked().pop();
  // Every word, in any order: the screens never matched "heart red" themselves.
  const answer = (number: number, emoji: string[]) =>
    app.host.send("event", JSON.stringify({ type: "found_emoji", asked: number, query: "heart red", emoji }));
  // An answer to a question before (fewer letters) is not shown.
  await answer(asked()[0].asked, ["🐈"]);
  expect(app.shows("label:🐈")).toBe(false);
  await answer(question.asked, ["❤️", "💘"]);
  await app.waitFor("label:❤️");
  expect(app.shows("label:💘")).toBe(true);
  expect(app.shows("text:TAKEN MOST")).toBe(false);
  await app.press("label:❤️");
  await app.waitUntil(() => (app.value("id:composer") ?? "").includes("❤️"));
});

test("a marked word in the box is corrected with a tap", async () => {
  const told = JSON.parse(JSON.stringify(snapshot));
  // The box is asked about once typing pauses; Rust says what is marked
  // (on the iPhone, where a LanguageTool server is set).
  told.snapshot.settings.prefs.spellcheck = true;
  told.snapshot.settings.prefs.languagetool_url = "https://lt.example.org";
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(told));
  await app.waitFor("text:Yes!");
  await app.type("id:composer", "say helo");
  await app.waitUntil(() => sent(app).some((action) => action.type === "check"));
  const asked = sent(app).find((action) => action.type === "check");
  expect(asked.text).toBe("say helo");
  await app.host.send(
    "event",
    JSON.stringify({
      type: "checked",
      asked: asked.asked,
      text: "say helo",
      marks: [{ start: 4, end: 8, word: "helo", message: null, suggestions: ["hello", "help"], spelling: true }],
    }),
  );
  await app.waitFor("text:hello");
  await app.press("text:hello");
  await app.waitUntil(() => app.value("id:composer") === "say hello");
  // What was marked in another text is not shown.
  expect(app.shows("text:help")).toBe(false);
});

test("what is typed is kept as the chat's draft, and is back in the box at the next start", async () => {
  const app = await started();
  await app.type("id:composer", "half a thought");
  await app.waitUntil(() => sent(app).some((action) => action.type === "draft"));
  const told = sent(app).filter((action) => action.type === "draft").pop();
  expect(told.text).toBe("half a thought");
  expect(told.in_room).toBe(snapshot.snapshot.open_room);

  // iOS ended the app; Rust read the draft back from disk and tells it
  // with the conversation shown.
  const again = JSON.parse(JSON.stringify(snapshot));
  again.snapshot.draft = "half a thought";
  const next = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await next.host.send("event", JSON.stringify(again));
  await next.waitFor("text:Yes!");
  await next.waitUntil(() => next.value("id:composer") === "half a thought");
});

test("what is typed goes to Rust at once when the app leaves the front", async () => {
  const app = await started();
  await app.type("id:composer", "before iOS ends it");
  await app.setLifecycle("background");
  const told = sent(app).filter((action) => action.type === "draft").pop();
  expect(told?.text).toBe("before iOS ends it");
});

test("a thread's draft comes back with it, and what is typed there is the thread's", async () => {
  const app = await started();
  const room = snapshot.snapshot.open_room as string;
  await app.type("id:composer", "to the chat");
  // Rust opened a thread of the chat, with what was written there.
  await app.host.send(
    "event",
    JSON.stringify({ type: "opened", room, thread: "$root", pinned: false, draft: "for the thread" }),
  );
  await app.host.send("event", JSON.stringify({ type: "timeline", room, thread: "$root", items: [] }));
  await app.waitUntil(() => app.value("id:composer") === "for the thread");
  await app.type("id:composer", ", more");
  await app.waitUntil(() =>
    sent(app).some((action) => action.type === "draft" && action.text === "for the thread, more"),
  );
  const told = sent(app).filter((action) => action.type === "draft").pop();
  expect(told.in_room).toBe(room);
  expect(told.in_thread).toBe("$root");
  // The chat's own went to the chat.
  const chat = sent(app).find((action) => action.type === "draft" && action.text === "to the chat");
  expect(chat.in_thread).toBe(undefined);
});

test("scrolled up, a button goes back to the newest message", async () => {
  const told = JSON.parse(JSON.stringify(snapshot));
  const first = told.snapshot.items[0];
  told.snapshot.items = Array.from({ length: 40 }, (_, n) => ({
    ...first,
    event_id: `$many${n}`,
    body: `message ${n}`,
    blocks: [],
    copy: `message ${n}`,
    continues: false,
  }));
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(told));
  await app.waitFor("text:message 39");
  expect(app.shows("label:To the newest message")).toBe(false);
  await app.scroll("text:message 39", -1500);
  await app.waitFor("label:To the newest message");
  await app.press("label:To the newest message");
  await app.waitUntil(() => !app.shows("label:To the newest message"));
});

test("an @-word is Rust's to answer, at the caret, and a pick replaces only it", async () => {
  const app = await started();
  await app.type("id:composer", "hi @am");
  // Asked with the text and where the caret is (UTF-16 units).
  await app.waitUntil(() => sent(app).some((action) => action.type === "mention" && action.text === "hi @am"));
  const asked = sent(app).filter((action) => action.type === "mention").pop();
  expect(asked.cursor).toBe(6);
  const amy = { user_id: "@amy:example.org", name: "Amy" };
  // An answer to an older question (another text) is not shown.
  const older = sent(app).find((action) => action.type === "mention" && action.text === "hi @a");
  await app.host.send(
    "event",
    JSON.stringify({ type: "mentions", asked: older.asked, text: "hi @a", cursor: 5, start: 3, members: [amy] }),
  );
  expect(app.shows("text:@amy:example.org")).toBe(false);
  await app.host.send(
    "event",
    JSON.stringify({ type: "mentions", asked: asked.asked, text: "hi @am", cursor: 6, start: 3, members: [amy] }),
  );
  await app.waitFor("text:@amy:example.org");
  await app.press("text:@amy:example.org");
  await app.waitUntil(() => app.value("id:composer") === "hi @Amy ");
  // Sent with the message, as mentioned.
  await app.press("text:↑");
  await app.waitUntil(() => sent(app).some((action) => action.type === "send"));
  const message = sent(app).find((action) => action.type === "send");
  expect(message.mentions).toEqual([amy]);
});

test("an emoji picked for a thread's box goes there, after the room's box gave up asking", async () => {
  const app = await started();
  const room = snapshot.snapshot.open_room as string;
  // The room's box asks for an emoji, and the user goes back without one.
  app.onDialog((dialog) => (dialog.buttons.includes("Emoji") ? "Emoji" : null));
  await app.press("text:+");
  await app.waitFor("text:TAKEN MOST");
  await app.back();
  await app.waitFor("text:Yes!");
  // A thread opens over the room; its box asks for one, and gets it.
  await app.host.send("event", JSON.stringify({ type: "opened", room, thread: "$root", pinned: false, draft: "" }));
  await app.host.send("event", JSON.stringify({ type: "timeline", room, thread: "$root", items: [] }));
  await app.waitUntil(() => !app.shows("text:Yes!"));
  await app.press("text:+");
  await app.waitFor("text:TAKEN MOST");
  await app.press("label:🦋");
  await app.waitUntil(() => (app.value("id:composer") ?? "").includes("🦋"));
  // Back in the room, its box has nothing of it.
  await app.host.send("event", JSON.stringify({ type: "opened", room, thread: null, pinned: false, draft: "" }));
  await app.host.send("event", JSON.stringify({ type: "timeline", room, thread: null, items: snapshot.snapshot.items }));
  await app.waitFor("text:Yes!");
  expect(app.value("id:composer") ?? "").toBe("");
});

test("a held message offers its favourite emoji in a row, and one reacts", async () => {
  const app = await started();
  await app.longPress("text:Yes!");
  await app.waitFor("label:React with 🎉");
  await app.press("label:React with 🎉");
  await app.waitUntil(() => sent(app).some((action) => action.type === "react"));
  const reacted = sent(app).find((action) => action.type === "react");
  expect([reacted.event_id, reacted.key]).toEqual(["$2", "🎉"]);
});

test("a double tap reacts with the emoji the settings name, once one is", async () => {
  const app = await started();
  // None set yet: nothing.
  await app.press("text:Yes!");
  await app.press("text:Yes!");
  await new Promise((resolve) => setTimeout(resolve, 100));
  expect(sent(app).filter((action) => action.type === "react").length).toBe(0);
  const told = JSON.parse(JSON.stringify(snapshot));
  told.snapshot.settings.prefs.double_tap_reaction = "❤️";
  await app.host.send("event", JSON.stringify({ type: "settings", ...told.snapshot.settings }));
  await new Promise((resolve) => setTimeout(resolve, 400));
  await app.press("text:Yes!");
  await app.press("text:Yes!");
  await app.waitUntil(() => sent(app).some((action) => action.type === "react"));
  const reacted = sent(app).find((action) => action.type === "react");
  expect([reacted.event_id, reacted.key]).toEqual(["$2", "❤️"]);
});

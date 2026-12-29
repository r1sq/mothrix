// SPDX-License-Identifier: MPL-2.0
//
// What the conversation does as the terminal does: folding a long
// message; formats and emoji in the message box. Rust's answers are
// played by this test (the samples mothrix-ffi writes, changed a little).
// The message's menu is drawn here (a sheet on the iPhone), with the
// favourite emoji in a row at its bottom; swiped left, a message is
// replied to.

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

test("a message shown whole stays so when something about it changes", async () => {
  const app = await started();
  await app.waitFor("text:Show more");
  await app.press("text:Show more");
  await app.waitFor("text:Show less");
  // Somebody reads it: Rust tells the timeline again, the row is drawn anew.
  const items = JSON.parse(JSON.stringify(snapshot.snapshot.items));
  const first = items[0];
  first.body = Array.from({ length: 12 }, (_, line) => `line ${line + 1}`).join("\n");
  first.blocks = [];
  first.copy = first.body;
  first.read_by_line = "✓ read by Zoe";
  const { open_room: room, open_thread: thread } = snapshot.snapshot as { open_room: string; open_thread?: string | null };
  await app.host.send("event", JSON.stringify({ type: "timeline", room, thread: thread ?? null, items }));
  await app.waitFor("text:✓ read by Zoe");
  await app.waitFor("text:Show less");
  expect(app.shows("text:Show more")).toBe(false);
  // And it still folds.
  await app.press("text:Show less");
  await app.waitFor("text:Show more");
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

test("a message swiped left is replied to; a short pull is not, and a swipe right is left to going back", async () => {
  const app = await started();
  // The box's reply bar shows the message's text a second time.
  await app.drag("text:Yes!", { x: -30 });
  await app.drag("text:Yes!", { x: 100 });
  await new Promise((resolve) => setTimeout(resolve, 200));
  expect(app.count("text:Yes!")).toBe(1);
  await app.drag("text:Yes!", { x: -100 });
  await app.waitUntil(() => app.count("text:Yes!") === 2);
  await app.waitFor("text:✕");
});

test("a timeline told again changes only the message that changed, in its place", async () => {
  const app = await started();
  const told = JSON.parse(JSON.stringify(snapshot)).snapshot;
  const timeline = { type: "timeline", room: told.open_room, thread: null, items: told.items };
  // Keys as Rust gives them, and the same timeline once more: as it was.
  told.items.forEach((m: { key: string }, index: number) => (m.key = `id${index}`));
  await app.host.send("event", JSON.stringify(timeline));
  await app.host.send("event", JSON.stringify(timeline));
  await app.waitFor("text:Yes!");
  expect(app.count("text:✓ read by Amy")).toBe(1);
  // Read by someone else now: the line changes under that message alone.
  told.items[1].read_by_line = "✓ read by Amy, Ben";
  await app.host.send("event", JSON.stringify(timeline));
  await app.waitFor("text:✓ read by Amy, Ben");
  expect(app.count("text:✓ read by Amy")).toBe(0);
  const texts = app.texts();
  const at = (text: string) => texts.findIndex((shown) => shown.includes(text));
  expect(at("Yes!")).toBeLessThan(at("✓ read by Amy, Ben"));
  expect(at("✓ read by Amy, Ben")).toBeLessThan(at("Lunch?"));
  // A message that came at the end is shown after the others.
  told.items.push({ ...told.items[1], key: "id9", event_id: "$9", body: "Later", copy: "Later", blocks: [], read_by_line: null });
  await app.host.send("event", JSON.stringify(timeline));
  await app.waitFor("text:Later");
  expect(app.texts().findIndex((shown) => shown.includes("Later"))).toBeGreaterThan(at("Lunch?"));
});

test("a link's preview that did not come is asked again when its room is shown again; one that came is not", async () => {
  const told = JSON.parse(JSON.stringify(snapshot));
  const url = "https://lunch.example/menu";
  told.snapshot.items[0].preview_link = url;
  told.snapshot.settings.prefs.link_previews = true;
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(told));
  const asked = () => sent(app).filter((action) => action.type === "preview_link" && action.url === url).length;
  await app.waitUntil(() => asked() === 1);
  // Another room and back: Rust dropped the question of the room left.
  const shown = async (room: string, items: unknown[]) => {
    await app.host.send("event", JSON.stringify({ type: "opened", room, thread: null, pinned: false, draft: "" }));
    await app.host.send("event", JSON.stringify({ type: "timeline", room, thread: null, items }));
  };
  await shown("work/!b", []);
  await shown("!a", told.snapshot.items);
  await app.waitUntil(() => asked() === 2);
  // Answered: kept, and not asked for again.
  await app.host.send("event", JSON.stringify({ type: "link_preview", url, title: "Menu", description: "Soup" }));
  await app.waitFor("text:Menu");
  await shown("work/!b", []);
  await shown("!a", told.snapshot.items);
  await app.waitFor("text:Menu");
  expect(asked()).toBe(2);
});

test("a voice message being recorded is thrown away when its box goes, and only once", async () => {
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null, voiceStart: true, voiceSend: null, voiceCancel: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  await app.waitFor("text:Yes!");
  const ended = () => app.host.calls().filter((call) => call.name === "voiceCancel" || call.name === "voiceSend");
  app.onDialog((dialog) => (dialog.buttons.includes("Voice message") ? "Voice message" : null));
  await app.press("text:+");
  await app.waitFor("text:Cancel");
  // Another room opened (a notification pressed): its box goes.
  await app.host.send("event", JSON.stringify({ type: "opened", room: "work/!b", thread: null, pinned: false, draft: "" }));
  await app.waitUntil(() => ended().length > 0);
  expect(ended().map((call) => call.name)).toEqual(["voiceCancel"]);
});

test("a voice message a call ended says so, and what there is can be sent", async () => {
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null, voiceStart: true, voiceSend: null, voiceCancel: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  await app.waitFor("text:Yes!");
  app.onDialog((dialog) => (dialog.buttons.includes("Voice message") ? "Voice message" : null));
  await app.press("text:+");
  await app.waitFor("text:Cancel");
  await app.host.send("event", JSON.stringify({ type: "voice_stopped", seconds: 62.4 }));
  await app.waitFor("text:1:02 · interrupted");
  await app.press("text:Send");
  await app.waitUntil(() => app.host.calls().some((call) => call.name === "voiceSend"));
  expect(app.host.calls().some((call) => call.name === "voiceCancel")).toBe(false);
});

/** Waits in real time for what the test reads itself: while an answer
 * the app waits for is still out (a sheet's, the host's), its steps do
 * not end, so they are begun and not awaited. */
async function until(held: () => boolean) {
  for (let tries = 0; tries < 1500 && !held(); tries++) await new Promise((resolve) => setTimeout(resolve, 20));
  expect(held()).toBe(true);
}

const otherRoom = JSON.stringify({ type: "opened", room: "work/!b", thread: null, pinned: false, draft: "" });

test("a voice message whose start is answered after its box went is thrown away", async () => {
  // The microphone's permission is asked first: the answer takes its time.
  let answer: (started: boolean) => void = () => {};
  const voiceStart = () => new Promise<boolean>((resolve) => (answer = resolve));
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null, voiceStart, voiceSend: null, voiceCancel: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  await app.waitFor("text:Yes!");
  const ended = () => app.host.calls().filter((call) => call.name === "voiceCancel" || call.name === "voiceSend");
  app.onDialog((dialog) => (dialog.buttons.includes("Voice message") ? "Voice message" : null));
  const pressed = app.press("text:+");
  await until(() => app.host.calls().some((call) => call.name === "voiceStart"));
  // Another room opened meanwhile: the box that asked is gone.
  const opened = app.host.send("event", otherRoom);
  await until(() => !app.shows("text:Yes!"));
  expect(ended()).toEqual([]);
  answer(true);
  await Promise.all([pressed, opened]);
  // No box shows a recording that nobody could end: it is ended.
  await app.waitUntil(() => ended().length > 0);
  expect(ended().map((call) => call.name)).toEqual(["voiceCancel"]);
  expect(app.shows("text:Send")).toBe(false);
});

for (const [action, name] of [
  ["file", "pickFile"],
  ["photo", "pickPhoto"],
  ["camera", "camera"],
]) {
  test(`what "${action}" of the + sheet picks after another room opened is for the room it was asked in`, async () => {
    // The sheet stays open until the test answers it.
    let answer: (answer: { action: string }) => void = () => {};
    let asked = false;
    const show = () => {
      asked = true;
      return new Promise<{ action: string }>((resolve) => (answer = resolve));
    };
    const app = await open("App.tsx", {
      host: { handlers: { ready: null, act: null, pickFile: null, pickPhoto: null, camera: null } },
      modules: { "nsh/base": { "AlertDialog.show": show } },
    });
    await app.host.send("event", JSON.stringify(snapshot));
    await app.waitFor("text:Yes!");
    const pressed = app.press("text:+");
    // Asked in this room; only then the other one opens.
    await until(() => asked);
    const opened = app.host.send("event", otherRoom);
    await until(() => !app.shows("text:Yes!"));
    answer({ action });
    await Promise.all([pressed, opened]);
    await app.waitUntil(() => app.host.calls().length > 0);
    const picks = app.host.calls();
    // Rust refuses it there: what is picked does not go into the room shown now.
    expect(picks.map((call) => [call.name, call.data])).toEqual([[name, { room: "!a", thread: null }]]);
  });
}

test("the room's name in the bar opens its info, as the button does", async () => {
  const app = await started();
  await app.press("id:title");
  await app.waitFor("text:Search in this room");
});

test("the next unread chat is offered beside the message box as Rust names it, and opens", async () => {
  const app = await started();
  expect(app.count("id:next-unread")).toBe(0);
  await app.host.send("event", JSON.stringify({ type: "next_unread", room: "work/!b" }));
  await app.waitFor("id:next-unread");
  // In a line of its own between the messages and the box: over no message.
  const edge = (selector: string) => app.layout(selector)!;
  const [pill, newest, box] = [edge("id:next-unread"), edge("text:Yes!"), edge("id:composer")];
  expect(pill.y + pill.height <= box.y).toBe(true);
  expect(app.layout("id:messages")!.y + app.layout("id:messages")!.height <= pill.y).toBe(true);
  expect(newest.y < pill.y).toBe(true);
  // Who is writing is said over it, right under the messages.
  await app.host.send("event", JSON.stringify({ type: "typing", room: JSON.parse(JSON.stringify(snapshot)).snapshot.open_room, line: "Amy is writing…" }));
  await app.waitFor("id:typing");
  const writing = edge("id:typing");
  expect(writing.y + writing.height <= edge("id:next-unread").y).toBe(true);
  await app.press("id:next-unread");
  await app.waitUntil(() => sent(app).some((action) => action.type === "open"));
  expect(sent(app).find((action) => action.type === "open").room).toBe("work/!b");
  // Nothing else unread any more: gone.
  await app.host.send("event", JSON.stringify({ type: "next_unread", room: null }));
  await app.waitUntil(() => app.count("id:next-unread") === 0);
});

test("a pass through unread chats takes the place of next unread: its progress, on, skip and stop as Rust says them", async () => {
  const app = await started();
  const steps = () => sent(app).filter((action) => action.type === "catch_up_step").map((action) => action.step);
  await app.host.send("event", JSON.stringify({ type: "next_unread", room: "work/!b" }));
  await app.waitFor("id:next-unread");
  const pass = { label: "School", running: true, at: 3, total: 12, next: "work/!b", next_name: "Standup", line: "School: 3 of 12", again: 0 };
  await app.host.send("event", JSON.stringify({ type: "catch_up", pass }));
  await app.waitFor("id:catch-up");
  // The chat of the list as it is now is not offered beside it.
  expect(app.count("id:next-unread")).toBe(0);
  expect(app.shows("text:School: 3 of 12")).toBe(true);
  expect(app.shows("label:Next of School: Standup")).toBe(true);
  // Over the message box, under the messages.
  const edge = (selector: string) => app.layout(selector)!;
  expect(edge("id:catch-up").y + edge("id:catch-up").height <= edge("id:composer").y).toBe(true);
  expect(edge("id:messages").y + edge("id:messages").height <= edge("id:catch-up").y).toBe(true);
  // On goes to the pass's next chat by Rust, never by opening a room itself.
  await app.press("id:catch-up-next");
  await app.waitUntil(() => steps().length === 1);
  await app.press("id:catch-up-skip");
  await app.waitUntil(() => steps().length === 2);
  expect(steps()).toEqual(["next", "skip"]);
  expect(sent(app).some((action) => action.type === "open")).toBe(false);
  // The last one: nothing to skip, going on finishes.
  await app.host.send("event", JSON.stringify({ type: "catch_up", pass: { ...pass, at: 12, next: null, next_name: "", line: "School: 12 of 12" } }));
  await app.waitFor("label:Finish School");
  expect(app.count("id:catch-up-skip")).toBe(0);
  // Through, with something new meanwhile: the second pass is offered.
  await app.host.send(
    "event",
    JSON.stringify({ type: "catch_up", pass: { ...pass, running: false, at: 12, next: null, next_name: "", line: "School: 3 more have something new", again: 3 } }),
  );
  await app.waitFor("id:catch-up-again");
  expect(app.shows("text:School: 3 more have something new")).toBe(true);
  expect(app.count("id:catch-up-next")).toBe(0);
  await app.press("id:catch-up-again");
  await app.waitUntil(() => steps().length === 3);
  await app.press("id:catch-up-stop");
  await app.waitUntil(() => steps().length === 4);
  expect(steps().slice(2)).toEqual(["again", "stop"]);
  // No pass any more: next unread is back.
  await app.host.send("event", JSON.stringify({ type: "catch_up", pass: null }));
  await app.waitUntil(() => app.count("id:catch-up") === 0);
  expect(app.count("id:next-unread")).toBe(1);
});

test("a conversation with unread messages opens at the line over them, not at its end", async () => {
  const told = JSON.parse(JSON.stringify(snapshot));
  const text = told.snapshot.items[1];
  const message = (n: number) => ({ ...text, key: `k${n}`, event_id: `$m${n}`, body: `message ${n}`, copy: `message ${n}`, blocks: [], continues: false });
  const marker = { ...told.snapshot.items[4], kind: "ReadMarker", key: "marker", body: "" };
  told.snapshot.items = [
    ...Array.from({ length: 30 }, (_, n) => message(n)),
    marker,
    ...Array.from({ length: 30 }, (_, n) => message(30 + n)),
  ];
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(told));
  await app.waitFor("text:NEW");
  await app.wait(800);
  const y = (selector: string) => app.layout(selector)?.y ?? NaN;
  const box = y("id:composer");
  // The line is in view, near the top, with what was read last above it;
  // the newest message is further down than the screen shows.
  expect(y("text:NEW") > 0 && y("text:NEW") < box / 2).toBe(true);
  expect(y("text:message 29") < y("text:NEW")).toBe(true);
  expect(y("text:message 59") > box).toBe(true);
});

test("a poll with a long line of voters is no wider than the screen", async () => {
  const told = JSON.parse(JSON.stringify(snapshot));
  const poll = told.snapshot.items.find((item: { kind: unknown }) => typeof item.kind === "object").kind.Poll;
  poll.results_visible = true;
  poll.voter_count = 12;
  poll.answers[0].voters = Array.from({ length: 12 }, (_, n) => `Somebody With A Long Name ${n}`);
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(told));
  await app.waitFor("id:poll");
  const card = app.layout("id:poll");
  const pane = app.layout("id:messages");
  expect(card && pane && card.x >= 0 && card.x + card.width <= pane.width).toBe(true);
});

test("the conversation shown, opened again as it is (the app coming back), stays where it was scrolled to", async () => {
  const told = JSON.parse(JSON.stringify(snapshot));
  const text = told.snapshot.items[1];
  told.snapshot.items = Array.from({ length: 60 }, (_, n) => ({ ...text, key: `k${n}`, event_id: `$m${n}`, body: `message ${n}`, copy: `message ${n}`, blocks: [], continues: false }));
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(told));
  await app.waitFor("text:message 59");
  await app.wait(800);
  // Scrolled up by hand, then told again: not put back at its end.
  await app.drag("id:messages", { y: 900 });
  await app.wait(300);
  const y = () => app.layout("text:message 59")?.y ?? NaN;
  const before = y();
  const s = told.snapshot;
  await app.host.send("event", JSON.stringify({ type: "opened", room: s.open_room, thread: s.thread ?? null, pinned: false, draft: "" }));
  await app.wait(900);
  expect(before > (app.layout("id:composer")?.y ?? NaN)).toBe(true);
  expect(y()).toBe(before);
});


test("a message looked for in a room that opens for it stays in view, not placed away at the end", async () => {
  const told = JSON.parse(JSON.stringify(snapshot));
  const text = told.snapshot.items[1];
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(told));
  await app.waitFor("text:Yes!");
  // A search hit in another room: Rust opens it, tells its messages, and
  // then which one to show.
  const room = "work/!b";
  const items = Array.from({ length: 60 }, (_, n) => ({ ...text, key: `b${n}`, event_id: `$b${n}`, body: `message ${n}`, copy: `message ${n}`, blocks: [], continues: false }));
  await app.host.send("event", JSON.stringify({ type: "opened", room, thread: null, pinned: false, draft: "" }));
  await app.host.send("event", JSON.stringify({ type: "timeline", room, thread: null, items }));
  await app.waitFor("text:message 59");
  await app.wait(100);
  await app.host.send("event", JSON.stringify({ type: "reveal", event_id: "$b5" }));
  await app.wait(1000);
  // A message that comes meanwhile (or a picture) grows what is laid out.
  const more = { ...items[0], key: "b60", event_id: "$b60", body: "message 60", copy: "message 60" };
  await app.host.send("event", JSON.stringify({ type: "timeline", room, thread: null, items: [...items, more] }));
  await app.wait(500);
  const hit = app.layout("text:message 5")?.y ?? NaN;
  expect(hit >= 0 && hit < (app.layout("id:composer")?.y ?? NaN)).toBe(true);
});

test("the room's page under its thread keeps the room's messages, not the thread's", async () => {
  const told = JSON.parse(JSON.stringify(snapshot));
  const text = told.snapshot.items[1];
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(told));
  await app.waitFor("text:Yes!");
  const room = told.snapshot.open_room as string;
  await app.host.send("event", JSON.stringify({ type: "opened", room, thread: "$root", pinned: false, draft: "" }));
  const reply = { ...text, key: "t1", event_id: "$t1", body: "in the thread", copy: "in the thread", blocks: [] };
  await app.host.send("event", JSON.stringify({ type: "timeline", room, thread: "$root", items: [reply] }));
  await app.waitFor("text:in the thread");
  await app.wait(300);
  // Back on the room's page, before Rust tells the room's messages
  // again: what it shows is the room's.
  await app.back();
  await app.waitFor("text:Yes!");
  expect(app.shows("text:in the thread")).toBe(false);
});

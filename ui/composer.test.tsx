// SPDX-License-Identifier: MPL-2.0
//
// The message box without its views (`src/composer.ts`): what it sends,
// and which of Rust's answers (and of the emoji page's) it takes. A
// stand-in field plays the text field (it tells the box its text as a
// real one does), and the box's timers run when the test says.

import { expect, test } from "nsh/test";
import { boxAt, Composer, type Place, type Widget } from "./src/composer";
import type { Member, Message } from "./src/protocol";

/** A text field as the box sees one: it keeps its text and selection,
 * and tells the box what changed. */
class Field implements Widget {
  text = "";
  start = 0;
  end = 0;
  focused = false;
  constructor(private box: Composer) {}
  focus() {
    this.focused = true;
  }
  select(start: number, end: number) {
    [this.start, this.end] = [start, end];
    this.box.selected({ start, end });
  }
  insert(text: string) {
    this.text = this.text.slice(0, this.start) + text + this.text.slice(this.end);
    this.start = this.end = this.start + text.length;
    // The text first, then the caret, as a real field tells them.
    this.box.typed(this.text);
    this.box.selected({ start: this.start, end: this.end });
  }
  setText(text: string) {
    this.text = text;
    this.box.typed(text);
  }
  /** The user types at the end. */
  type(text: string) {
    this.select(this.text.length, this.text.length);
    this.insert(text);
  }
}

/** A box of `place`, its field, what it sent, and its timers. */
function made(room = "!a", thread: string | null = null, attached = true) {
  const sent: { type: string; where?: Place; [field: string]: unknown }[] = [];
  const pages: number[] = [];
  let timers: { run: () => void; stopped: boolean }[] = [];
  const box = new Composer({
    room,
    thread,
    act: (type, fields = {}, where) => sent.push({ ...fields, type, where }),
    // As `bridge.ask`: a number of its own; Rust is asked all but `emoji`.
    ask: (kind, fields, by) => {
      const asked = ++questions;
      if (kind !== "emoji") sent.push({ ...fields, asked, type: kind });
      askers.push(by);
      return asked;
    },
    openEmoji: (asked) => pages.push(asked),
    schedule: (run) => {
      const timer = { run, stopped: false };
      timers.push(timer);
      return () => (timer.stopped = true);
    },
  });
  const field = new Field(box);
  if (attached) box.attach(field);
  /** Runs what is due (the pauses are over). */
  const later = () => {
    const due = timers;
    timers = [];
    for (const timer of due) if (!timer.stopped) timer.run();
  };
  const last = (type: string) => sent.filter((action) => action.type === type).pop() as any;
  return { box, field, sent, pages, later, last };
}

/** The numbers questions are asked with, and who asked each. */
let questions = 0;
const askers: string[] = [];

/** An emoji picked on the page for the question `asked`, as the
 * conversation hands it to its box (`picked`). */
const pick = (box: Composer, asked: number, emoji: string) => box.takeEmoji({ asked, emoji });

/** A message; `as_typed` is Rust's: the body as it goes into the box. */
const message = (event_id: string, body: string, as_typed = body, mentions: Member[] = []) =>
  ({ event_id, body, as_typed, mentions, sender_name: "Amy" }) as unknown as Message;

test("an emoji goes to the box that asked for it, not to one that asked before and went back", () => {
  const room = made("!a");
  const thread = made("!a", "$t");
  // The room's box opened the emoji page, and the user went back.
  room.box.askEmoji();
  // The thread's box asks; the pick is for it.
  thread.box.askEmoji();
  // Each asked as itself.
  expect(askers.slice(-2)).toEqual(["!a\n", "!a\n$t"]);
  expect(thread.pages[0] > room.pages[0]).toBe(true);
  // Every box hears of it; only the one that asked takes it.
  pick(room.box, thread.pages[0], "🦋");
  pick(thread.box, thread.pages[0], "🦋");
  expect(thread.field.text).toBe("🦋");
  expect(room.field.text).toBe("");
  expect(thread.sent.filter((action) => action.type === "used_emoji")).toHaveLength(1);
  expect(room.sent.filter((action) => action.type === "used_emoji")).toHaveLength(0);
  // Taken once: the same pick again puts nothing more in.
  pick(thread.box, thread.pages[0], "🦋");
  expect(thread.field.text).toBe("🦋");
  // The room's own question is still open; it goes in at the selection.
  room.field.type("ab");
  room.field.select(1, 1);
  pick(room.box, room.pages[0], "🐝");
  expect(room.field.text).toBe("a🐝b");
  room.box.dispose();
  thread.box.dispose();
});

test("a format's answer goes to the box that asked, and only to its last question", () => {
  const room = made("!a");
  const thread = made("!a", "$t");
  thread.field.type("hello");
  thread.field.select(0, 5);
  thread.box.askFormat("bold");
  const asked = thread.last("format");
  expect([asked.text, asked.start, asked.end, asked.format]).toEqual(["hello", 0, 5, "bold"]);
  const answer = { asked: asked.asked, text: "**hello**", start: 2, end: 7 };
  // Every box hears it; the room's did not ask.
  room.box.takeFormatted(answer);
  expect(room.field.text).toBe("");
  thread.box.takeFormatted(answer);
  expect(thread.field.text).toBe("**hello**");
  // The selection after the field took it.
  thread.later();
  expect([thread.field.start, thread.field.end]).toEqual([2, 7]);
  // An answer comes once: again it changes nothing.
  thread.field.type(" x");
  thread.box.takeFormatted(answer);
  expect(thread.field.text).toBe("**hello** x");
  room.box.dispose();
  thread.box.dispose();
});

test("what is marked is asked once typing pauses, and shown only for the text as it is", () => {
  const { box, field, later, last, sent } = made();
  field.type("say helo");
  expect(sent.some((action) => action.type === "check")).toBe(false);
  later();
  const asked = last("check");
  expect(asked.text).toBe("say helo");
  const mark = { start: 4, end: 8, word: "helo", message: null, suggestions: ["hello"], spelling: true };
  // Another box's answer, or an older one, is not taken.
  box.takeChecked({ asked: asked.asked + 1000, text: "say helo", marks: [mark] });
  expect(box.marks()).toEqual([]);
  box.takeChecked({ asked: asked.asked, text: "say helo", marks: [mark] });
  expect(box.marks()).toEqual([mark]);
  // LanguageTool's later answer to the same question is taken too.
  const grammar = { start: 0, end: 3, word: "say", message: "Say more.", suggestions: [], spelling: false };
  box.takeChecked({ asked: asked.asked, text: "say helo", marks: [grammar, mark] });
  expect(box.marks()).toHaveLength(2);
  // At the caret first.
  field.select(5, 5);
  expect(box.offered()[0].word).toBe("helo");
  // A correction: the word replaced, the caret after it, asked again.
  box.correct(mark, "hello");
  expect(field.text).toBe("say hello");
  later();
  expect([field.start, field.end]).toEqual([9, 9]);
  expect(last("check").text).toBe("say hello");
  // The marks were for another text.
  expect(box.marks()).toEqual([]);
  box.dispose();
});

test("an @-word is asked at each change and answered for the last question only; a pick replaces it", () => {
  const { box, field, last } = made();
  field.type("hi @a");
  const older = last("mention");
  field.type("m");
  const asked = last("mention");
  expect([asked.text, asked.cursor]).toEqual(["hi @am", 6]);
  const amy = { user_id: "@amy:example.org", name: "Amy" };
  box.takeMentions({ asked: older.asked, text: "hi @a", cursor: 5, start: 3, members: [amy] });
  expect(box.suggestions()).toEqual([]);
  box.takeMentions({ asked: asked.asked, text: "hi @am", cursor: 6, start: 3, members: [amy] });
  expect(box.suggestions()).toEqual([amy]);
  box.mention(amy);
  expect(field.text).toBe("hi @Amy ");
  // The question changed with the text: the list is gone.
  expect(box.suggestions()).toEqual([]);
  box.send();
  expect(last("send")).toMatchObject({ text: "hi @Amy", mentions: [amy] });
  // Sent with that message only.
  field.type("again");
  box.send();
  expect(last("send").mentions).toEqual([]);
  box.dispose();
});

test("the draft is told once typing pauses, at once on leaving, and is gone once sent", () => {
  const { box, field, later, sent } = made("!a", "$t");
  const drafts = () => sent.filter((action) => action.type === "draft");
  field.type("half a thought");
  expect(drafts()).toHaveLength(0);
  later();
  expect(drafts()[0]).toMatchObject({ text: "half a thought", where: { room: "!a", thread: "$t" } });
  // Told only when it changed.
  box.leave();
  expect(drafts()).toHaveLength(1);
  field.type(", more");
  box.leave();
  expect(drafts().pop()?.text).toBe("half a thought, more");
  box.send();
  expect(drafts().pop()?.text).toBe("");
  expect(field.text).toBe("");
  box.dispose();
});

test("Rust's draft fills the box of its conversation while it is empty, once its field is there", () => {
  const { box, field } = made("!a", null, false);
  box.draftTold({ room: "!a", thread: "$t", text: "the thread's" });
  box.draftTold({ room: "!a", thread: null, text: "the room's" });
  expect(field.text).toBe("");
  box.attach(field);
  expect(field.text).toBe("the room's");
  // Written in, it keeps its own.
  box.draftTold({ room: "!a", thread: null, text: "older" });
  expect(field.text).toBe("the room's");
  box.dispose();
});

test("Rust is told the text for typing notices at every change, and an empty box once sent", () => {
  const { box, field, sent } = made();
  field.type("a");
  field.type("b");
  box.send();
  expect(sent.filter((action) => action.type === "typing").map((action) => action.text)).toEqual(["a", "ab", ""]);
  box.dispose();
});

test("an edit starts with the message's words, keeps the draft, and the draft is back after it", () => {
  const { box, field, last, later, sent } = made();
  field.type("my draft");
  later();
  box.setMode({ edit: message("$1", "old words") });
  expect(field.text).toBe("old words");
  field.type("!");
  box.send();
  expect(last("edit")).toMatchObject({ event_id: "$1", text: "old words!" });
  expect(field.text).toBe("my draft");
  // The draft is not what the edit said, and it is not told as gone.
  expect(sent.filter((action) => action.type === "draft").map((action) => action.text)).toEqual(["my draft"]);
  // A reply goes as one; a cancelled edit brings the draft back.
  box.setMode({ edit: message("$2", "other") });
  box.cancelMode();
  expect(field.text).toBe("my draft");
  box.setMode({ reply: message("$3", "a question") });
  box.send();
  expect(last("reply")).toMatchObject({ event_id: "$3", text: "my draft" });
  expect(box.mode()).toBe(null);
  box.dispose();
});

test("a message given back goes into the box it was written in, after what was typed since", () => {
  const room = made("!a", null, false);
  const thread = made("!a", "$t");
  const back = [
    { room: "!a", thread: null, text: "first", mentions: [] },
    { room: "!a", thread: "$t", text: "in the thread", mentions: [] },
    { room: "!b", thread: null, text: "elsewhere", mentions: [] },
  ];
  thread.field.type("typed");
  const rest = thread.box.takeBack(back);
  expect(thread.field.text).toBe("typed\nin the thread");
  expect(rest.map((left) => left.text)).toEqual(["first", "elsewhere"]);
  // Nothing of its own: the list as it was.
  expect(thread.box.takeBack(rest)).toBe(rest);
  // A box whose field is not there yet takes it once it is.
  expect(room.box.takeBack(rest).map((left) => left.text)).toEqual(["elsewhere"]);
  room.box.attach(room.field);
  expect(room.field.text).toBe("first");
  room.box.dispose();
  thread.box.dispose();
});

test("the box of a conversation is found by it until it goes, and takes nothing after", () => {
  const { box, pages, field } = made("!c", "$x");
  expect(boxAt({ room: "!c", thread: "$x" })).toBe(box);
  expect(boxAt({ room: "!c", thread: null })).toBe(undefined);
  box.askEmoji();
  box.dispose();
  expect(boxAt({ room: "!c", thread: "$x" })).toBe(undefined);
  pick(box, pages[0], "🦋");
  expect(field.text).toBe("");
});

test("a draft that comes back tells nobody that one writes, until it is changed", () => {
  const { box, field, sent } = made("!a", null, false);
  const typing = () => sent.filter((action) => action.type === "typing").map((action) => action.text);
  box.draftTold({ room: "!a", thread: null, text: "kept from before" });
  box.attach(field);
  expect(field.text).toBe("kept from before");
  expect(typing()).toEqual([]);
  field.type("!");
  expect(typing()).toEqual(["kept from before!"]);
  // The same after an edit: the draft back is not being written.
  box.setMode({ edit: message("$1", "old words") });
  box.cancelMode();
  expect(field.text).toBe("kept from before!");
  expect(typing()).toEqual(["kept from before!", "old words", ""]);
  box.setMode({ edit: message("$1", "old words") });
  field.type("?");
  box.send();
  expect(field.text).toBe("kept from before!");
  expect(typing().slice(3)).toEqual(["old words", "old words?", ""]);
  box.dispose();
});

test("an emote put into the box to edit starts with /me, as Rust gives it, and goes out so", () => {
  const { box, field, last } = made();
  // Its body is "waves"; what says that it is an emote is Rust's text for the box.
  box.setMode({ edit: message("$1", "waves", "/me waves") });
  expect(field.text.startsWith("/me ")).toBe(true);
  field.type(" back");
  box.send();
  expect(last("edit")).toMatchObject({ event_id: "$1", text: "/me waves back" });
  // A message that only begins like a command has its slash doubled.
  box.setMode({ edit: message("$2", "/me waves", "//me waves") });
  expect(field.text).toBe("//me waves");
  box.dispose();
});

test("who was picked with @ stays with the draft: set aside during an edit, and back with the draft in a new box", () => {
  const amy = { user_id: "@amy:example.org", name: "Amy" };
  const first = made("!m");
  first.field.type("hi @A");
  first.box.takeMentions({ asked: first.last("mention").asked, text: "hi @A", cursor: 5, start: 3, members: [amy] });
  first.box.mention(amy);
  expect(first.field.text).toBe("hi @Amy ");
  // An edit begun meanwhile goes without the draft's mentions.
  first.box.setMode({ edit: message("$1", "old words") });
  first.box.send();
  expect(first.last("edit").mentions).toEqual([]);
  expect(first.field.text).toBe("hi @Amy ");
  // The box goes (another room opened) with the draft as it is.
  first.box.dispose();
  // Made again, the draft comes back with them.
  const again = made("!m", null, false);
  again.box.draftTold({ room: "!m", thread: null, text: "hi @Amy " });
  again.box.attach(again.field);
  again.field.type("there");
  again.box.send();
  expect(again.last("send")).toMatchObject({ text: "hi @Amy there", mentions: [amy] });
  again.box.dispose();
});

test("what a box sends and the typing it tells go with its own conversation, not the one shown", () => {
  const { box, field, last } = made("!a", "$t");
  field.type("in the thread");
  expect(last("typing").where).toEqual({ room: "!a", thread: "$t" });
  box.send();
  expect(last("send").where).toEqual({ room: "!a", thread: "$t" });
  box.setMode({ reply: message("$3", "a question") });
  field.type("an answer");
  box.send();
  expect(last("reply").where).toEqual({ room: "!a", thread: "$t" });
  box.dispose();
});

test("an edited message, and one that came back, mention whom they did", () => {
  const amy = { user_id: "@amy:x", name: "Amy" };
  const { box, field, last } = made();
  box.setMode({ edit: message("$1", "Amy, come", "@Amy, come", [amy]) });
  expect(field.text).toBe("@Amy, come");
  box.send();
  expect([last("edit").text, last("edit").mentions]).toEqual(["@Amy, come", [amy]]);
  // The queue did not take it.
  box.takeBack([{ room: "!a", thread: null, text: "@Amy, come", mentions: [amy] }]);
  box.send();
  expect([last("send").text, last("send").mentions]).toEqual(["@Amy, come", [amy]]);
  box.dispose();
});

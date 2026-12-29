// SPDX-License-Identifier: MPL-2.0
//
// The message box of one conversation, without its views: its text (and
// what iOS still holds as marked text), the selection, what it does
// besides writing a new message (a reply, an edit), who was picked with
// @, the draft Rust keeps, telling others that one writes, and the
// answers it asked Rust for (a format, what is marked, who an @-word is
// for) or the emoji page (an emoji). Each is a question asked the
// screens' one way (`bridge.ask`, handed in as `ask`, by this box's
// conversation), with a number of its own (`asked`) which the answer
// brings back: a box takes only the answers to its own last question,
// never another box's (a thread's box over its room's) nor an older one.
// The views (`MessageBox.tsx`, the iPhone's input and the desktop's
// editor) draw it and hand it what the user does; what it does to the
// text field goes through a `Widget`.

import { computed, signal, untracked } from "nsh";
import type { Asking, Checked, Formatted, Mark, Member, Mentions, Message, Picked, Unsent } from "./protocol";

/** What the box is doing besides writing a new message. */
export type Mode = { reply: Message } | { edit: Message } | null;

/** What the box does to its text field; offsets in UTF-16 units. */
export interface Widget {
  focus(): void;
  /** Selects from `start` to `end` (the caret, where they are one). */
  select(start: number, end: number): void;
  /** Puts `text` in place of what is selected. */
  insert(text: string): void;
  /** Gives the field this text whole. */
  setText(text: string): void;
}

/** A conversation: a room (its key) and the thread in it, if any. */
export interface Place {
  room: string | null;
  thread: string | null;
}

/** An action for Rust (`bridge.act`); `where`: the conversation it is
 * about, else the one shown. */
export type Act = (type: string, fields?: Record<string, unknown>, where?: Place) => void;

/** A question for Rust (`bridge.ask`) by `by`: its number. */
export type Ask = (kind: Asking, fields: Record<string, unknown>, by: string) => number;

/** Runs `run` in `ms` milliseconds; what it gives back stops that. */
export type Schedule = (run: () => void, ms: number) => () => void;

const timers: Schedule = (run, ms) => {
  const timer = setTimeout(run, ms);
  return () => clearTimeout(timer);
};

/** How long typing pauses before the text is checked (Rust's
 * `checking::PAUSE`), and before the draft is told. */
const CHECK_PAUSE = 700;
const DRAFT_PAUSE = 500;
/** How long the field takes to have a text it was given, before a
 * selection in it holds. */
const SETTLE = 80;

/** The boxes there are, by their conversation: the desktop's shortcuts
 * go to the box of the conversation shown. */
const boxes = new Map<string, Composer>();
const keyOf = (place: Place) => `${place.room ?? ""}\n${place.thread ?? ""}`;

/** Who was picked with @ in the draft of a box that went away, by its
 * conversation: they go with the draft when it comes back (Rust keeps
 * only its text; as the terminal's `draft_extras`). */
const mentionedInDrafts = new Map<string, Member[]>();

/** The message box of `place`, if one is there. */
export function boxAt(place: Place): Composer | undefined {
  return boxes.get(keyOf(place));
}

export interface ComposerOptions {
  room: string;
  thread: string | null;
  act: Act;
  ask: Ask;
  /** Opens the emoji page for this box's question. */
  openEmoji: (asked: number) => void;
  schedule?: Schedule;
}

export class Composer {
  readonly room: string;
  readonly thread: string | null;
  /** The field keeps its own text (a round trip per key would lose
   * keys); this follows it. */
  readonly text = signal("");
  /** What iOS still holds as marked text (the last words typed, before
   * it commits them): shown in the field, not yet in its value. */
  readonly composing = signal("");
  /** Where the caret is (the end of the selection). */
  readonly caret = signal(0);
  readonly mode = signal<Mode>(null);
  /** What is selected (UTF-16 units), for a format and an emoji. */
  private selection = { start: 0, end: 0 };
  /** Who was completed with @: sent as mentioned while their name stays
   * (Rust's rule). While a message is edited, the draft's are set aside. */
  private mentioned: Member[] = [];
  private draftMentioned: Member[] = [];
  private widget: Widget | undefined;
  /** What waits for the field to be there. */
  private waiting: (() => void)[] = [];
  private readonly act: Act;
  private readonly ask: Ask;
  private readonly openEmoji: (asked: number) => void;
  private readonly schedule: Schedule;
  /** The last question of each kind this box asked (0: none open). */
  private asked = { format: 0, check: 0, mention: 0, emoji: 0 };
  /** Rust's answers to this box's last questions. */
  private readonly checkedAnswer = signal<Checked | null>(null);
  private readonly mentionsAnswer = signal<Mentions | null>(null);
  /** What the last `mention` asked about. */
  private mentionFor = { text: "", cursor: 0 };
  private stopCheck: (() => void) | undefined;
  /** The text Rust was told last for typing notices. */
  private writing = "";
  /** A text the field is given that is not being written (a draft that
   * came back): taken without a word when the field tells it, so that
   * nothing is told until the user changes it. */
  private notNews: string | null = null;
  /** The draft as this box has it, and as Rust was told it last. */
  private kept = "";
  private told = "";
  private stopDraft: (() => void) | undefined;
  private wasEditing = false;

  constructor(options: ComposerOptions) {
    this.room = options.room;
    this.thread = options.thread;
    this.act = options.act;
    this.ask = options.ask;
    this.openEmoji = options.openEmoji;
    this.schedule = options.schedule ?? timers;
    boxes.set(keyOf(this.place), this);
  }

  get place(): Place {
    return { room: this.room, thread: this.thread };
  }

  /** Who asks, among the boxes. */
  private get by(): string {
    return keyOf(this.place);
  }

  /** The text with what iOS still holds. */
  private now(): string {
    return untracked(this.text) + untracked(this.composing);
  }

  /** What is marked in the text as it is now (misspelled words,
   * LanguageTool's findings), as Rust answered this box's last check. */
  readonly marks = computed<Mark[]>(() => {
    const told = this.checkedAnswer();
    return told && told.text === this.text() + this.composing() ? told.marks : [];
  });

  /** The marks for the bar: the one at the caret first (a click into an
   * underlined word brings its corrections to the front). */
  readonly offered = computed<Mark[]>(() => {
    const at = this.caret();
    const all = this.marks();
    const here = all.findIndex((mark) => mark.start <= at && at <= mark.end);
    return here <= 0 ? all : [all[here], ...all.slice(0, here), ...all.slice(here + 1)];
  });

  /** Who the @-word at the caret may be for, as Rust answered this box's
   * last `mention` (asked at each change of the text or the caret). */
  readonly suggestions = computed<Member[]>(() => this.mentionsAnswer()?.members ?? []);

  /** Something is written that can be sent. */
  readonly sendable = computed(() => this.text().trim().length > 0);

  // -- The field --------------------------------------------------------------

  /** The field is there (the desktop's editor comes a moment after the box). */
  attach(widget: Widget): void {
    this.widget = widget;
    const waiting = this.waiting;
    this.waiting = [];
    waiting.forEach((run) => run());
  }

  /** `run` with the field, now or once it is there. */
  private withWidget(run: (widget: Widget) => void): void {
    if (this.widget) run(this.widget);
    else this.waiting.push(() => run(this.widget!));
  }

  /** The field's text changed (typed, pasted, given). */
  typed(value: string): void {
    this.text.set(value);
    this.tellWriting(value);
    this.askCheck();
    this.remember(value);
    this.askMention();
  }

  /** What iOS holds as marked text, or nothing (committed). */
  composed(held: string): void {
    this.composing.set(held);
  }

  /** The selection moved. */
  selected(at: { start: number; end: number }): void {
    this.selection = at;
    this.caret.set(at.end);
    this.askMention();
  }

  /** The field gets `value` whole, and then the caret or selection
   * `select` (once it took the text). */
  private give(value: string, select?: [number, number]): void {
    this.withWidget((widget) => {
      widget.focus();
      widget.setText(value);
      if (select) this.schedule(() => this.widget?.select(select[0], select[1]), SETTLE);
    });
    this.text.set(value);
    this.askMention();
  }

  /** What is in the field replaced by `value`, as if typed. */
  private replaceText(value: string): void {
    this.widget?.select(0, this.now().length);
    this.widget?.insert(value);
  }

  // -- Sending ---------------------------------------------------------------

  /** Reply to a message, edit one, or neither (`null`). Editing starts
   * with the message's words in the field; after it, the draft is back. */
  setMode(mode: Mode): void {
    this.mode.set(mode);
    if (mode && "edit" in mode) {
      // Who the draft mentions is not who the edit does.
      if (!this.wasEditing) {
        this.draftMentioned = this.mentioned;
      }
      this.mentioned = [...mode.edit.mentions];
      this.wasEditing = true;
      // As Rust says it is typed (an emote with its "/me"), so that it
      // goes out as what it was.
      this.replaceText(mode.edit.as_typed);
      this.widget?.focus();
      return;
    }
    if (this.wasEditing) {
      this.wasEditing = false;
      this.mentioned = this.draftMentioned;
      this.draftMentioned = [];
      this.notNews = this.kept;
      this.give(this.kept);
    }
    if (mode && "reply" in mode) this.widget?.focus();
  }

  /** The ✕ of a reply or an edit: an edit's words go. */
  cancelMode(): void {
    if (this.editing()) this.replaceText("");
    this.setMode(null);
  }

  private editing(): boolean {
    const mode = untracked(this.mode);
    return !!mode && "edit" in mode;
  }

  /** Send what is written (a reply or an edit as the mode says). Marked
   * text is committed first (moving the caret does), so that the words
   * still held go out too. True: it went. */
  send(): boolean {
    const held = untracked(this.composing);
    if (!held) return this.sendNow();
    const end = this.now().length;
    this.widget?.select(end, end);
    this.schedule(() => this.sendNow(), SETTLE);
    return true;
  }

  private sendNow(): boolean {
    const body = this.now().trim();
    if (!body) return false;
    const mode = untracked(this.mode);
    const mentions = this.mentioned;
    this.mentioned = [];
    // Into this box's conversation: where another was opened meanwhile,
    // Rust gives it back rather than sending it there.
    if (mode && "reply" in mode) this.act("reply", { event_id: mode.reply.event_id, text: body, mentions }, this.place);
    else if (mode && "edit" in mode) this.act("edit", { event_id: mode.edit.event_id, text: body, mentions }, this.place);
    else this.act("send", { text: body, mentions }, this.place);
    // Sent: no draft (an edit leaves the draft as it was).
    if (!(mode && "edit" in mode)) {
      this.kept = "";
      this.tellDraft();
    }
    this.replaceText("");
    this.text.set("");
    this.composing.set("");
    this.tellWriting("");
    // After an edit the draft is back.
    this.setMode(null);
    return true;
  }

  /** Rust is told the text at every change: whether others are told
   * that one writes (a message, not a command line) is its rule, and
   * that only the open room is told (not from a box of another). */
  private tellWriting(now: string): void {
    if (now === this.writing) return;
    this.writing = now;
    // (What the field held before passes through first on the iPhone:
    // the same as before, nothing.)
    const given = this.notNews;
    this.notNews = null;
    if (now !== given) this.act("typing", { text: now }, this.place);
  }

  // -- The draft -------------------------------------------------------------

  /** What is written here and not sent (not a message being edited) is
   * this conversation's draft, which Rust keeps: told once typing
   * pauses, and at once when the box goes away or the app leaves the
   * front (`leave`). */
  private remember(value: string): void {
    if (this.editing()) return;
    this.kept = value + untracked(this.composing);
    this.stopDraft?.();
    if (this.kept) this.stopDraft = this.schedule(() => this.tellDraft(), DRAFT_PAUSE);
    else this.tellDraft();
  }

  private tellDraft(): void {
    this.stopDraft?.();
    this.stopDraft = undefined;
    if (this.kept === this.told) return;
    this.told = this.kept;
    this.act("draft", { text: this.kept }, this.place);
  }

  /** The box goes away, or the app leaves the front (iOS may end it in
   * the background without a word): the draft is told now. */
  leave(): void {
    this.tellDraft();
  }

  /** Rust told a conversation's draft (`opened`, the snapshot): this
   * box's, when it is made or later (a thread opened at once over its
   * room). An empty box takes it, focused to go on writing; one written
   * in keeps its own. */
  draftTold(said: { room: string | null; thread: string | null; text: string }): void {
    if (said.room !== this.room || said.thread !== this.thread || !said.text) return;
    if (this.editing() || this.now() !== "") return;
    this.kept = this.told = said.text;
    // With who was picked in it here before; and no typing notice for
    // it: a draft found is not being written (as in the terminal).
    this.mentioned = mentionedInDrafts.get(this.by) ?? [];
    mentionedInDrafts.delete(this.by);
    this.notNews = said.text;
    this.give(said.text);
    // Focused a moment after the field took it (on the iPhone the
    // keyboard comes up), to go on writing it.
    this.withWidget(() => this.schedule(() => this.widget?.focus(), 150));
  }

  // -- Answers ---------------------------------------------------------------

  /** Ask Rust to apply a format to the selection (or the word or line at
   * the caret); `takeFormatted` takes its answer. */
  askFormat(format: string): void {
    const question = { text: this.now(), start: this.selection.start, end: this.selection.end, format };
    this.asked.format = this.ask("format", question, this.by);
  }

  /** Rust's answer to a format: this box's last question's only. The
   * format sheet took the focus, and a field without it selects nothing. */
  takeFormatted(answer: Formatted): void {
    if (!this.asked.format || answer.asked !== this.asked.format) return;
    this.asked.format = 0;
    this.give(answer.text, [answer.start, answer.end]);
  }

  /** What is marked is asked once typing pauses. Rust decides what checks
   * it (the desktop's dictionaries, a LanguageTool server; the iPhone
   * spells by itself) and answers with what is marked (none where
   * nothing checks). */
  private askCheck(): void {
    this.stopCheck?.();
    this.stopCheck = this.schedule(() => {
      this.asked.check = this.ask("check", { text: this.now() }, this.by);
    }, CHECK_PAUSE);
  }

  /** Rust's answer to a check (also later, as LanguageTool answers). */
  takeChecked(answer: Checked): void {
    if (!this.asked.check || answer.asked !== this.asked.check) return;
    this.checkedAnswer.set(answer);
  }

  /** A correction of a mark: its word replaced, the caret after it. */
  correct(mark: Mark, word: string): void {
    const now = this.now();
    const fixed = now.slice(0, mark.start) + word + now.slice(mark.end);
    const caret = mark.start + word.length;
    this.give(fixed, [caret, caret]);
    this.askCheck();
  }

  /** Who the @-word at the caret is for is Rust's to say (as in the
   * terminal: at the caret, others than oneself, who start with it
   * first). An answer to an older question is not shown. */
  private askMention(): void {
    const text = untracked(this.text);
    const cursor = Math.min(untracked(this.caret), text.length);
    // Asked already (a click that did not move the caret).
    if (this.asked.mention && text === this.mentionFor.text && cursor === this.mentionFor.cursor) return;
    this.mentionFor = { text, cursor };
    this.mentionsAnswer.set(null);
    this.asked.mention = this.ask("mention", { text, cursor }, this.by);
  }

  takeMentions(answer: Mentions): void {
    if (!this.asked.mention || answer.asked !== this.asked.mention) return;
    this.mentionsAnswer.set(answer);
  }

  /** Someone picked for the @-word: only the "@…" Rust found at the
   * caret is replaced (as a correction is), the caret after the name. */
  mention(member: Member): void {
    const told = untracked(this.mentionsAnswer);
    if (!told) return;
    const inserted = `@${member.name} `;
    const after = told.start + inserted.length;
    this.give(told.text.slice(0, told.start) + inserted + told.text.slice(told.cursor), [after, after]);
    // Also one picked before: of several people of one name Rust takes
    // the one picked last.
    this.mentioned.push(member);
  }

  /** The emoji page, for an emoji to put in at the selection. */
  askEmoji(): void {
    this.asked.emoji = this.ask("emoji", {}, this.by);
    this.openEmoji(this.asked.emoji);
  }

  /** An emoji picked on the page this box opened (`picked`). */
  takeEmoji(answer: Picked): void {
    const { asked, emoji } = answer;
    if (!this.asked.emoji || asked !== this.asked.emoji) return;
    this.asked.emoji = 0;
    this.withWidget((widget) => {
      widget.focus();
      widget.select(this.selection.start, this.selection.end);
      widget.insert(emoji);
    });
    this.act("used_emoji", { emoji });
  }

  /** Messages Rust gave back unsent come back into the box they were
   * written in (this conversation's), after what was typed since: those
   * words are not lost for it. An edit that was refused comes back the
   * same way, as a text to send. Gives back the ones of other boxes. */
  takeBack(all: Unsent[]): Unsent[] {
    const mine = (back: Unsent) => back.room === this.room && back.thread === this.thread;
    if (!all.some(mine)) return all;
    const texts = all.filter(mine).map((back) => back.text);
    this.mentioned.push(...all.filter(mine).flatMap((back) => back.mentions));
    this.withWidget((widget) => {
      const typed = this.now();
      widget.select(typed.length, typed.length);
      widget.insert((typed ? "\n" : "") + texts.join("\n"));
    });
    return all.filter((back) => !mine(back));
  }

  /** The box goes away: its draft is told, and it takes no answers. */
  dispose(): void {
    this.leave();
    const mentioned = this.editing() ? this.draftMentioned : this.mentioned;
    if (this.kept && mentioned.length) mentionedInDrafts.set(this.by, mentioned);
    else mentionedInDrafts.delete(this.by);
    this.stopCheck?.();
    this.asked = { format: 0, check: 0, mention: 0, emoji: 0 };
    if (boxes.get(keyOf(this.place)) === this) boxes.delete(keyOf(this.place));
  }
}

// SPDX-License-Identifier: MPL-2.0
//
// What a row of the conversation holds, without its views: which kind of
// row a message is (a bubble of words or a file, a picture, a poll, a
// line in the middle, a date, the "new" line), what is shown with it
// (pinned, a warning, edited, its time or that it is not sent yet), the
// lines under it (its reactions, who read it, its thread) and its menu:
// one entry for each thing Rust says can be done to it (`can`, its
// `message::offered`), in one order, with what choosing it does. The
// words about it are Rust's (`read_by_line`, `thread_line`, `stand_in`),
// as the terminal says them. Every kind of row has all of these where its
// message has them: a poll or a picture is warned about and has a menu
// like words. `Conversation.tsx` lays out what this says and carries out
// what an entry does.

import type { Mode } from "./composer";
import type { Subpage } from "./Conversation";
import { clock, day } from "./format";
import type { Block, Message, Offered, Poll, Reaction } from "./protocol";

/** What a bubble holds. */
export type Content =
  // A file (a picture not here yet too): what kind it is, its name, and
  // what a tap on it does.
  | { kind: "file"; icon: string; name: string; hint: string }
  // An emote, as the terminal says it ("* Amy waves").
  | { kind: "emote"; text: string }
  // Words with their Markdown, as Rust parsed it.
  | { kind: "rich"; blocks: Block[] }
  // Words as they are.
  | { kind: "plain"; text: string };

/** Which kind of row a message is. */
export type Shape =
  // Words, a file, an emote (and a picture not here yet).
  | { kind: "bubble"; content: Content }
  // A picture that came (`src`), filling its bubble.
  | { kind: "picture"; src: string }
  // A poll: `vote`, its answers can be chosen; `end`, it can be ended.
  | { kind: "poll"; poll: Poll; vote: boolean; end: boolean }
  // A line in the middle: a join or leave, a deleted or unreadable message.
  | { kind: "line"; text: string }
  | { kind: "date"; text: string }
  // The "new" line: what is below it came since the room was read.
  | { kind: "marker" };

/** What is shown with a message, small, beside its time. */
export interface Badges {
  pinned: boolean;
  /** Why it is not to be trusted like the room's others ("not
   * encrypted"); null where nothing is wrong. */
  warning: string | null;
  edited: boolean;
  /** Its time, "sending…", or "not sent" (then `failed`). */
  status: string;
  failed: boolean;
}

/** A question asked before something that cannot be undone. */
export interface Question {
  title: string;
  description: string;
  /** The button that goes on, and what it does. */
  yes: string;
  then: Does;
}

/** What choosing a menu entry (or a button of the row) does. */
export type Does =
  | { type: "react"; key: string }
  | { type: "page"; page: Subpage }
  | { type: "mode"; mode: Mode }
  // An action for Rust (`bridge.act`).
  | { type: "act"; action: string; fields: Record<string, unknown> }
  | { type: "copy"; text: string }
  | { type: "open_url"; url: string }
  | { type: "open_media"; event_id: string }
  // Every reaction with who gave it.
  | { type: "who_reacted" }
  | { type: "ask"; question: Question };

/** An entry of a message's menu (nsh's `MenuButtonItem`, and what it does). */
export interface Entry {
  id: string;
  label: string;
  /** An SF Symbol, on the iPhone. */
  icon?: string;
  destructive?: boolean;
  /** The quick reactions: a row of their own, `items`. */
  inline?: boolean;
  items?: Entry[];
  does?: Does;
  /** What of `can` it is there for. */
  for: keyof Offered;
}

/** A thread started at a message, in Rust's words. */
export interface ThreadLine {
  /** "3 replies". */
  replies: string;
  /** "Ben: me too"; empty where it is not known. */
  newest: string;
  does: Does;
}

/** A row of the conversation. */
export interface Row {
  shape: Shape;
  badges: Badges;
  reactions: Reaction[];
  /** Who read it, in Rust's words ("✓ read by Amy, Ben"); null where
   * none is shown (Rust leaves it out as the preferences say). */
  readBy: string | null;
  thread: ThreadLine | null;
  /** Its menu, in order; empty where nothing can be done to it. */
  menu: Entry[];
  /** What a double tap on it does (the reaction the preferences name),
   * null where it does nothing. */
  doubleTap: Does | null;
}

/** What of `can` is no menu entry: what the row itself offers (a poll's
 * answers are the vote). */
export const NOT_IN_MENU: readonly (keyof Offered)[] = ["vote"];

/** How many of the favourite emoji the menu offers in its row. */
const QUICK_REACTIONS = 6;

/** What is seen besides the message: its picture once it came, the
 * emoji taken most. */
export interface Seen {
  picture?: string;
  favourites: readonly string[];
  /** The emoji a double tap reacts with (`double_tap_reaction`); empty
   * or none: a double tap does nothing. */
  doubleTap?: string;
}

/** The row `m` is. */
export function rowOf(m: Message, seen: Seen): Row {
  return {
    shape: shapeOf(m, seen.picture),
    badges: {
      pinned: m.pinned,
      warning: m.warning ? m.warning : null,
      edited: m.edited,
      status: m.failed ? "not sent" : m.pending ? "sending…" : clock(m.ts_ms),
      failed: m.failed,
    },
    reactions: m.reactions,
    readBy: m.read_by_line ?? null,
    // As in the terminal, only for a message the server knows.
    thread:
      m.thread_line && m.event_id
        ? {
            replies: m.thread_line[0],
            newest: m.thread_line[1],
            does: { type: "act", action: "open_thread", fields: { event_id: m.event_id } },
          }
        : null,
    menu: menuOf(m, seen.favourites),
    // Words and files only: a picture opens at the first tap.
    doubleTap:
      seen.doubleTap && m.can.react && shapeOf(m, seen.picture).kind === "bubble"
        ? { type: "react", key: seen.doubleTap }
        : null,
  };
}

function shapeOf(m: Message, picture: string | undefined): Shape {
  if (typeof m.kind === "object") {
    return { kind: "poll", poll: m.kind.Poll, vote: !!m.can.vote, end: !!m.can.end_poll };
  }
  switch (m.kind) {
    case "DateDivider":
      return { kind: "date", text: m.body || day(m.ts_ms) };
    case "ReadMarker":
      return { kind: "marker" };
    case "State":
      return { kind: "line", text: m.body };
    // Deleted, or not decrypted (yet): in Rust's words.
    case "Redacted":
    case "Undecryptable":
      return { kind: "line", text: m.stand_in ?? "" };
    case "Media":
      return m.image && picture ? { kind: "picture", src: picture } : { kind: "bubble", content: contentOf(m) };
    default:
      return { kind: "bubble", content: contentOf(m) };
  }
}

/** What the bubble of `m` holds. */
function contentOf(m: Message): Content {
  if (m.kind === "Media") {
    return {
      kind: "file",
      icon: m.image ? "🖼" : m.voice ? "🎤" : "📄",
      name: m.body,
      hint: m.image ? "loading picture…" : "tap to open",
    };
  }
  if (m.kind === "Emote") return { kind: "emote", text: `* ${m.sender_name} ${m.body}` };
  return m.blocks.length ? { kind: "rich", blocks: m.blocks } : { kind: "plain", text: m.body };
}

/** Ending a poll, asked first (the card's button and the menu's entry). */
export function endPoll(m: Message): Does {
  return {
    type: "ask",
    question: {
      title: "End this poll?",
      description: "Nobody can vote any more, and everyone sees the results.",
      yes: "End poll",
      then: { type: "act", action: "end_poll", fields: { event_id: m.event_id } },
    },
  };
}

/** The menu of `m`: for each of `can` that holds, in this order, its
 * entries. Delete comes last, where the iPhone puts what destroys. */
function menuOf(m: Message, favourites: readonly string[]): Entry[] {
  const can = m.can;
  const id = { event_id: m.event_id };
  const entries: Entry[] = [];
  const offer = (flag: keyof Offered, made: () => Entry[]) => {
    if (can[flag]) entries.push(...made());
  };
  offer("react", () => [
    ...(favourites.length
      ? [
          {
            id: "quick",
            label: "",
            inline: true,
            for: "react" as const,
            items: favourites.slice(0, QUICK_REACTIONS).map((emoji) => ({
              id: `react:${emoji}`,
              label: emoji,
              for: "react" as const,
              does: { type: "react", key: emoji } as Does,
            })),
          },
        ]
      : []),
    {
      id: "emoji",
      label: "More reactions…",
      icon: "face.smiling",
      for: "react",
      does: { type: "page", page: { name: "emoji", event_id: m.event_id } },
    },
  ]);
  offer("reply", () => [
    { id: "reply", label: "Reply", icon: "arrowshape.turn.up.left", for: "reply", does: { type: "mode", mode: { reply: m } } },
  ]);
  offer("edit", () => [{ id: "edit", label: "Edit", icon: "pencil", for: "edit", does: { type: "mode", mode: { edit: m } } }]);
  offer("open_media", () => [
    { id: "open", label: "Open", icon: "arrow.up.forward.square", for: "open_media", does: { type: "open_media", event_id: m.event_id } },
  ]);
  // The address Rust says "open link" opens (a mail address too).
  offer("open_link", () =>
    m.link ? [{ id: "link", label: "Open link", icon: "link", for: "open_link", does: { type: "open_url", url: m.link } }] : [],
  );
  offer("copy", () => [{ id: "copy", label: "Copy", icon: "doc.on.doc", for: "copy", does: { type: "copy", text: m.copy } }]);
  offer("select", () => [
    {
      id: "select",
      label: "Select text",
      icon: "selection.pin.in.out",
      for: "select",
      does: { type: "page", page: { name: "text", body: m.copy } },
    },
  ]);
  offer("copy_code", () => [
    {
      id: "code",
      label: "Copy code",
      icon: "chevron.left.forwardslash.chevron.right",
      for: "copy_code",
      does: { type: "copy", text: m.code },
    },
  ]);
  offer("pin", () => [
    {
      id: "pin",
      label: m.pinned ? "Unpin" : "Pin",
      icon: m.pinned ? "pin.slash" : "pin",
      for: "pin",
      does: { type: "act", action: "toggle_pin", fields: id },
    },
  ]);
  offer("forward", () => [
    {
      id: "forward",
      label: "Forward…",
      icon: "arrowshape.turn.up.right",
      for: "forward",
      does: { type: "page", page: { name: "forward", event_id: m.event_id } },
    },
  ]);
  // When is asked on a page of its own: the times offered are Rust's.
  offer("remind", () => [
    {
      id: "remind",
      label: "Remind me…",
      icon: "bell",
      for: "remind",
      does: { type: "page", page: { name: "remind", event_id: m.event_id } },
    },
  ]);
  offer("thread", () => [
    {
      id: "thread",
      label: m.thread ? "Open thread" : "Reply in thread",
      icon: "bubble.left.and.bubble.right",
      for: "thread",
      does: { type: "act", action: "open_thread", fields: id },
    },
  ]);
  offer("quoted", () => [
    {
      id: "quoted",
      label: "Go to quoted",
      icon: "arrow.turn.left.up",
      for: "quoted",
      does: { type: "act", action: "reveal", fields: { event_id: m.reply_to } },
    },
  ]);
  offer("history", () => [
    {
      id: "edits",
      label: "Earlier versions",
      icon: "clock.arrow.circlepath",
      for: "history",
      does: { type: "page", page: { name: "edits", event_id: m.event_id } },
    },
  ]);
  offer("end_poll", () => [{ id: "end_poll", label: "End poll", icon: "stop.circle", for: "end_poll", does: endPoll(m) }]);
  offer("reactions", () => [
    { id: "reactions", label: "Who reacted", icon: "face.smiling", for: "reactions", does: { type: "who_reacted" } },
  ]);
  offer("delete", () => [
    {
      id: "delete",
      label: "Delete",
      icon: "trash",
      destructive: true,
      for: "delete",
      does: {
        type: "ask",
        question: {
          title: "Delete this message?",
          description: "It goes for everyone in the room.",
          yes: "Delete",
          then: { type: "act", action: "delete", fields: id },
        },
      },
    },
  ]);
  return entries;
}

/** What the entry `id` of `menu` does (one of the quick reactions too). */
export function chosen(menu: readonly Entry[], id: string): Does | null {
  for (const entry of menu) {
    if (entry.id === id && entry.does) return entry.does;
    const inner = entry.items ? chosen(entry.items, id) : null;
    if (inner) return inner;
  }
  return null;
}

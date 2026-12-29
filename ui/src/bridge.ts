// SPDX-License-Identifier: MPL-2.0
//
// The screens' side of mothrix: Rust's events come in as JSON strings,
// what the user does goes out as actions, through the platform's
// transport (`platform.ts`). What each event does is `protocol.ts`'s
// (`reduce`); this keeps its state as signals, one per field, which the
// screens only read, and carries out what an event asks of the platform.
// What the screens do to that state themselves (a notice pressed away, a
// message revealed) goes through `reduce` too (`apply`, its `Local`
// inputs), and so does every question to Rust (`ask`): its answer is
// taken only while it is the last of its kind. All decisions are Rust's
// (mothrix-ffi's `view.rs`).

import { batch, signal, untracked, type Signal } from "nsh";
import { platform } from "./platform";
import {
  initialState,
  reduce,
  type Effect,
  type Event,
  type Input,
  type PushTarget,
  type Asking,
  type Room,
  type State,
} from "./protocol";

export * from "./protocol";
export { onDesktop, useTransport, type Transport } from "./platform";

// -- What the screens show ---------------------------------------------------

type View = { [K in keyof State]: Signal<State[K]> };
/** The same as the screens get them: to read; what changes them is `apply`. */
type Shown = { [K in keyof State]: () => State[K] };

/** The state as signals, one per field. */
const view = (() => {
  const first = initialState();
  const made = {} as Record<string, Signal<unknown>>;
  for (const key of Object.keys(first)) made[key] = signal((first as unknown as Record<string, unknown>)[key]);
  return made as unknown as View;
})();

/** The state as the signals hold it now. */
function current(): State {
  return untracked(() => {
    const state = {} as Record<string, unknown>;
    for (const [key, value] of Object.entries(view)) state[key] = (value as Signal<unknown>)();
    return state as unknown as State;
  });
}

/** Each field that changed into its signal, at once. */
function show(next: State, before: State) {
  batch(() => {
    for (const key of Object.keys(view) as (keyof State)[]) {
      if (next[key] !== before[key]) (view[key] as Signal<unknown>).set(next[key]);
    }
  });
}

export const {
  started,
  opened,
  accounts,
  rooms,
  lines,
  openRoom,
  openThread,
  openPinned,
  draft,
  items,
  pictures,
  avatars,
  typing,
  nextUnread,
  catchUp,
  settings,
  signIn,
  favourites,
  notice,
  lasting,
  release,
  about,
  searchHits,
  roomDetails,
  roomAdmin,
  recoveryKey,
  reveal,
  unsent,
  problems,
  mentions,
  forwardTargets,
  foundEmoji,
  foundRooms,
  pollMade,
  voiceStopped,
  changelog,
  draftList,
  openPolls,
  remindChoices,
  remindToday,
  remindAt,
  reminderList,
  remindersDue,
  linkPreviews,
  emojiGroups,
  formats,
  editHistory,
  checked,
  formatted,
  picked,
  verify,
} = view as Shown;

export function room(key: string | null): Room | undefined {
  return key ? rooms().find((room) => room.id === key) : undefined;
}

// -- What the platform does -------------------------------------------------

/** Who waits for the answer to a `pushers` question (`askPushers`), by its number. */
const pushersAsked = new Map<number, (targets: PushTarget[] | null) => void>();

function carryOut(effect: Effect) {
  const transport = platform();
  switch (effect.type) {
    case "notify":
      transport.notify?.(effect.room, effect.title, effect.body);
      break;
    case "raise":
      transport.raise?.();
      break;
    case "show_file":
      transport.showFile(effect.path);
      break;
    case "kept_file":
      transport.keptFile(effect.path);
      break;
    case "pushers":
      pushersAsked.get(effect.asked)?.(effect.targets);
      break;
  }
}

/** What an event of Rust's, or one of the screens' own (`Local`), does:
 * the only way the state changes. */
export function apply(input: Input) {
  const before = current();
  const { state, effects } = reduce(before, input);
  show(state, before);
  effects.forEach(carryOut);
}

export function start() {
  platform().start((json) => {
    try {
      apply(JSON.parse(json) as Event);
    } catch (error) {
      apply({ type: "say", text: `could not read an event: ${error}` });
    }
  });
}

/** The numbers questions are asked with: one count for all the screens. */
let questions = 0;

/** Ask Rust something whose answer comes as an event of its own: the
 * action `kind`, with `fields` and a number of its own (`asked`), which
 * the answer brings back. Only the answer to the last question of a kind
 * is taken (`protocol.ts`, `answers`), and asking clears the answer to
 * the one before. `by`: who asks, where several may ask the same at once
 * (a message box, by its conversation): each one's last question is
 * answered. `emoji` is the emoji page's question: Rust is not asked, a
 * pick answers it (`picked`). `where`: the conversation it was begun in
 * (as `act`'s). Returns the question's number. */
export function ask(kind: Asking, fields: Record<string, unknown> = {}, by = "", where: Place = place()): number {
  const asked = ++questions;
  apply({ type: "ask", kind, asked, by });
  if (kind !== "emoji") act(kind, { ...fields, asked }, where);
  return asked;
}

/** Links whose preview was asked for, with the conversation they were
 * asked in (`opened`'s count). Not a question (`ask`): many are asked at
 * once, each by its address, and each answer is kept by it
 * (`linkPreviews`); Rust asks the server once too. */
const previewsAsked = new Map<string, number>();

/** A link's preview, asked for once in each conversation shown until it
 * came: Rust drops the question of a conversation no longer open. */
export function askPreview(url: string): void {
  const now = untracked(opened);
  if (untracked(linkPreviews)[url] || previewsAsked.get(url) === now) return;
  previewsAsked.set(url, now);
  act("preview_link", { url });
}

/** A file or picture to send into `where`, the conversation it was
 * asked in. */
export function pickToSend(what: "photo" | "file", where: Place) {
  platform().pickToSend(what, where);
}

/** A new picture for a room, or for the account. */
export function pickAvatar(target: { room: string } | { account: number }) {
  platform().pickAvatar(target);
}

/** Fetch a message's file and open it (once it came, if this was the
 * last asked, in the conversation still shown). */
export function openMedia(eventId: string): void {
  ask("open_media", { event_id: eventId });
}

/** Install the newest release (the desktop GUI's engine does it). */
export function installRelease() {
  act("update", {});
}

/** Where the homeserver sends an account's push notifications: asked of
 * Rust, and given when its answer (`pushers`) comes; null when none came
 * within `ms`, or another account's were asked for meanwhile (the
 * question before is answered no more). */
export function askPushers(account: number, ms = 15000): Promise<PushTarget[] | null> {
  for (const told of [...pushersAsked.values()]) told(null);
  return new Promise((resolve) => {
    const asked = ask("pushers", { account });
    const told = (targets: PushTarget[] | null) => {
      clearTimeout(timer);
      pushersAsked.delete(asked);
      resolve(targets);
    };
    const timer = setTimeout(() => told(null), ms);
    pushersAsked.set(asked, told);
  });
}

// -- What the user does -----------------------------------------------------

/** A conversation: a room (its key) and the thread shown in it, if one is. */
export interface Place {
  room: string | null;
  thread: string | null;
}

/** The conversation shown now. */
export function place(): Place {
  return { room: openRoom(), thread: openThread() };
}

/** Something the user did. Rust is told which room and thread were shown
 * with every action, and decides which of them it binds: what goes into
 * the conversation is not sent into another it opened meanwhile. `where`:
 * the conversation this was begun in, for what takes its time (a page
 * filled in); without, the one shown now. */
export function act(type: string, fields: Record<string, unknown> = {}, where: Place = place()) {
  // Another message is looked for: the last one is no longer gone to
  // (the conversation would scroll to it once more while this one loads).
  if (type === "reveal" || type === "show_hit") {
    const last = untracked(reveal);
    if (last) apply({ type: "revealed", event_id: last });
  }
  const action: Record<string, unknown> = { ...fields, type };
  if (where.room) {
    action.in_room = where.room;
    if (where.thread) action.in_thread = where.thread;
  }
  platform().send(JSON.stringify(action));
}

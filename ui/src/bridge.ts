// SPDX-License-Identifier: MPL-2.0
//
// The screens' side of mothrix: Rust's events come in as JSON strings,
// what the user does goes out as actions, through the platform's
// transport (`platform.ts`). What each event does is `protocol.ts`'s
// (`reduce`); this keeps its state as signals, one per field, which the
// screens read (and set where they are done with something: a notice
// pressed away, a message revealed), and carries out what an event asks
// of the platform. All decisions are Rust's (mothrix-ffi's `view.rs`).

import { batch, signal, untracked, type Signal } from "nsh";
import { platform } from "./platform";
import {
  initialState,
  reduce,
  type Effect,
  type Event,
  type PushTarget,
  type Room,
  type State,
} from "./protocol";

export * from "./protocol";
export { onDesktop, useTransport, type Transport } from "./platform";

// -- What the screens show ---------------------------------------------------

type View = { [K in keyof State]: Signal<State[K]> };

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
  settings,
  signIn,
  favourites,
  notice,
  release,
  searchHits,
  roomDetails,
  roomAdmin,
  recoveryKey,
  reveal,
  unsent,
  problems,
  mentions,
  forwardTargets,
  linkPreviews,
  emojiGroups,
  formats,
  editHistory,
  checked,
  formatted,
  verify,
} = view;

export function room(key: string | null): Room | undefined {
  return key ? rooms().find((room) => room.id === key) : undefined;
}

// -- What the platform does -------------------------------------------------

/** Who waits for an account's push targets (`askPushers`). */
let pushersAsked: { account: number; told: (targets: PushTarget[]) => void }[] = [];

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
    case "pushers": {
      const answered = pushersAsked.filter((waiting) => waiting.account === effect.account);
      pushersAsked = pushersAsked.filter((waiting) => waiting.account !== effect.account);
      for (const waiting of answered) waiting.told(effect.targets);
      break;
    }
  }
}

/** One event, as JSON. */
function handle(json: string) {
  const before = current();
  const { state, effects } = reduce(before, JSON.parse(json) as Event);
  show(state, before);
  effects.forEach(carryOut);
}

export function start() {
  platform().start((json) => {
    try {
      handle(json);
    } catch (error) {
      notice.set(`could not read an event: ${error}`);
    }
  });
}

/** A file or picture to send into the open room. */
export function pickToSend(what: "photo" | "file") {
  platform().pickToSend(what);
}

/** A new picture for a room, or for the account. */
export function pickAvatar(target: { room: string } | { account: number }) {
  platform().pickAvatar(target);
}

/** Fetch a message's file and open it. */
export function openMedia(eventId: string): void {
  view.mediaAsked.set(eventId);
  act("open_media", { event_id: eventId });
}

/** Install the newest release (the desktop GUI's engine does it). */
export function installRelease() {
  act("update", {});
}

/** Where the homeserver sends an account's push notifications: asked of
 * Rust, and given when its answer (`pushers`) comes; null when none came
 * within `ms`. */
export function askPushers(account: number, ms = 15000): Promise<PushTarget[] | null> {
  return new Promise((resolve) => {
    const waiting = {
      account,
      told: (targets: PushTarget[]) => {
        clearTimeout(timer);
        resolve(targets);
      },
    };
    const timer = setTimeout(() => {
      pushersAsked = pushersAsked.filter((other) => other !== waiting);
      resolve(null);
    }, ms);
    pushersAsked.push(waiting);
    act("pushers", { account });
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
  const action: Record<string, unknown> = { ...fields, type };
  if (where.room) {
    action.in_room = where.room;
    if (where.thread) action.in_thread = where.thread;
  }
  platform().send(JSON.stringify(action));
}

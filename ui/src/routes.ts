// SPDX-License-Identifier: MPL-2.0
//
// Which pages follow from what Rust opened, and what going back tells
// Rust: the same on the iPhone's one stack and beside the desktop's room
// list. Nothing here draws; the shells (`Shell.tsx`) apply it.

import type { Subpage } from "./Conversation";

/** The pages both shells show above their own first one. */
export type Page =
  | { name: "chat"; room: string }
  | { name: "thread"; room: string; thread: string }
  | { name: "info"; room: string }
  | { name: "search"; everywhere: boolean }
  | { name: "settings" }
  // Find a room by its name (the desktop's Ctrl+K).
  | { name: "find" }
  // Where something is written and not sent (from the search page).
  | { name: "drafts" }
  // The open polls that wait for a vote (from the search page).
  | { name: "polls" }
  // The messages one asked to be reminded of (from the search page).
  | { name: "reminders" }
  // What each release brought (the settings' About).
  | { name: "changes" }
  | Subpage;

type Named = { name: string };

/** The pages to show now that Rust has `room` open, and `thread` in it:
 * a room (a tap, a notification, a search hit, a new chat), a thread of
 * it or its pinned messages come on top. `routes` are the pages shown,
 * `root` the shell's first one, which stays. Null: as they are.
 *
 * Only what Rust says counts, not the pages: a page the user went back
 * from is gone before Rust hears of it (`wentBack`), and reading the
 * pages as what is open would bring it back, again and again. */
export function pagesFor<R extends Named>(
  routes: readonly R[],
  root: R,
  room: string | null,
  thread: string | null,
): R[] | null {
  const page = (made: Page) => made as unknown as R;
  const chat = routes.find((route) => route.name === "chat") as (R & { room: string }) | undefined;
  if (!room) return chat ? [root] : null;
  if (!chat || chat.room !== room) {
    return [root, page({ name: "chat", room }), ...(thread ? [page({ name: "thread", room, thread })] : [])];
  }
  const shown = routes.find((route) => route.name === "thread") as (R & { thread: string }) | undefined;
  if (thread && !(shown && shown.thread === thread)) {
    return [...routes.filter((route) => route.name !== "thread"), page({ name: "thread", room, thread })];
  }
  if (!thread && shown) return routes.filter((route) => route !== shown);
  return null;
}

/** The user went back and `routes` are left: what Rust is told is no
 * longer shown, while it has `room` (and `thread`) open. The room first:
 * a pop of thread and room at once (a long press on back) closes the
 * room, and its thread with it; closing only the thread would leave the
 * room open, and `pagesFor` would bring its page back. */
export function wentBack(
  routes: readonly Named[],
  room: string | null,
  thread: string | null,
): "close_thread" | "close" | null {
  if (room && !routes.some((route) => route.name === "chat")) return "close";
  if (thread && !routes.some((route) => route.name === "thread")) return "close_thread";
  return null;
}

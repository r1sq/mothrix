// SPDX-License-Identifier: MPL-2.0
//
// The rule both shells go by: what Rust opened decides the pages, and
// going back tells Rust.

import { expect, test } from "nsh/test";
import { pagesFor, wentBack } from "./src/routes";

const root = { name: "rooms" };
const chat = (room: string) => ({ name: "chat", room });
const thread = (room: string, id: string) => ({ name: "thread", room, thread: id });
const names = (routes: { name: string }[] | null) => routes?.map((route) => route.name) ?? null;

test("a room Rust opened comes on top, with its thread", () => {
  expect(pagesFor([root], root, "!a", null)).toEqual([root, chat("!a")]);
  expect(pagesFor([root], root, "!a", "$t")).toEqual([root, chat("!a"), thread("!a", "$t")]);
  // Another room replaces what was above the first page, settings too.
  expect(pagesFor([root, chat("!a"), { name: "settings" }], root, "!b", null)).toEqual([root, chat("!b")]);
});

test("what is shown already stays as it is", () => {
  expect(pagesFor([root], root, null, null)).toBe(null);
  expect(pagesFor([root, chat("!a")], root, "!a", null)).toBe(null);
  expect(pagesFor([root, chat("!a"), thread("!a", "$t")], root, "!a", "$t")).toBe(null);
  // A page opened over the conversation is not Rust's to close.
  expect(pagesFor([root, chat("!a"), { name: "info", room: "!a" }], root, "!a", null)).toBe(null);
});

test("a thread comes over the room's pages and goes without them", () => {
  const info = { name: "info", room: "!a" };
  expect(names(pagesFor([root, chat("!a"), info], root, "!a", "$t"))).toEqual(["rooms", "chat", "info", "thread"]);
  // Another thread takes the first one's place.
  expect(pagesFor([root, chat("!a"), thread("!a", "$t")], root, "!a", "$u")).toEqual([
    root,
    chat("!a"),
    thread("!a", "$u"),
  ]);
  expect(pagesFor([root, chat("!a"), thread("!a", "$t")], root, "!a", null)).toEqual([root, chat("!a")]);
});

test("the room Rust closed leaves the first page alone", () => {
  expect(pagesFor([root, chat("!a"), thread("!a", "$t")], root, null, null)).toEqual([root]);
  // No conversation shown: settings or search stay.
  expect(pagesFor([root, { name: "settings" }], root, null, null)).toBe(null);
});

test("going back tells Rust what is no longer shown", () => {
  expect(wentBack([root, chat("!a")], "!a", "$t")).toBe("close_thread");
  expect(wentBack([root], "!a", null)).toBe("close");
  expect(wentBack([root, chat("!a")], "!a", null)).toBe(null);
  expect(wentBack([root, chat("!a"), thread("!a", "$t")], "!a", "$t")).toBe(null);
  // Thread and room popped at once: the room is closed, thread and all.
  expect(wentBack([root], "!a", "$t")).toBe("close");
  expect(pagesFor([root], root, null, null)).toBe(null);
  // Nothing open: nothing to tell.
  expect(wentBack([root], null, null)).toBe(null);
});

// SPDX-License-Identifier: MPL-2.0
//
// Where a message can be forwarded is Rust's to list (the open room's
// account's rooms first, as in the terminal): the page shows its answer
// for what is typed, in its order, and nothing it did not answer for.

import { expect, test } from "nsh/test";
import { forwardTargets, rooms, type Room } from "./src/bridge";
import { forwardList } from "./src/Pages";

const room = (id: string) => ({ id, name: id }) as Room;
const ids = (list: Room[]) => list.map((room) => room.id);

test("the rooms to forward to are Rust's, in its order, for what was typed", () => {
  rooms.set([room("!a"), room("work/!b"), room("!c")]);
  forwardTargets.set(null);
  expect(forwardList("")).toEqual([]);
  // The open room's account (work) first: not the room list's order.
  forwardTargets.set({ query: "", rooms: ["work/!b", "!a", "!c"] });
  expect(ids(forwardList(""))).toEqual(["work/!b", "!a", "!c"]);
  // Typed on since: the answer for the text before is not shown.
  expect(forwardList("c")).toEqual([]);
  forwardTargets.set({ query: "c", rooms: ["!c", "!gone"] });
  // A room no longer known is left out.
  expect(ids(forwardList("c"))).toEqual(["!c"]);
});

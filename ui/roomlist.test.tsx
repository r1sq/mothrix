// SPDX-License-Identifier: MPL-2.0
//
// A room's line finds its room by the key it names, not by a place in the
// list: lines and rooms come as two events, and a room sorted anew in
// between would hand the line's menu another room.

import { expect, test } from "nsh/test";
import { rooms, type Line, type Room } from "./src/bridge";
import { roomOf } from "./src/RoomList";

const room = (id: string) => ({ id, name: id }) as Room;
const line = (key: string, index: number) =>
  ({ row: { type: "room", index }, target: { type: "room", key } }) as unknown as Line;

test("a line finds its room by key, wherever the list put it", () => {
  rooms.set([room("!a"), room("!b")]);
  expect(roomOf(line("!b", 1))?.id).toBe("!b");
  // Sorted anew before the lines came: the place says !a, the key !b.
  rooms.set([room("!b"), room("!a")]);
  expect(roomOf(line("!b", 1))?.id).toBe("!b");
  expect(roomOf(line("!gone", 0))).toBe(undefined);
});

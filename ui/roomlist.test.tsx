// SPDX-License-Identifier: MPL-2.0
//
// A room's line finds its room by the key it names, not by a place in the
// list: lines and rooms come as two events, and a room sorted anew in
// between would hand the line's menu another room. Its key in the list is
// made of all its row shows (`roomRow`), so that no change keeps an old row.

import { expect, test } from "nsh/test";
import { apply, type Line, type Room } from "./src/bridge";
import { roomOf, roomRow, rowKey } from "./src/RoomList";

const room = (id: string) => ({ id, name: id }) as Room;
const line = (key: string, index: number) =>
  ({ row: { type: "room", index }, target: { type: "room", key } }) as unknown as Line;

test("a line finds its room by key, wherever the list put it", () => {
  apply({ type: "rooms", rooms: [room("!a"), room("!b")] });
  expect(roomOf(line("!b", 1))?.id).toBe("!b");
  // Sorted anew before the lines came: the place says !a, the key !b.
  apply({ type: "rooms", rooms: [room("!b"), room("!a")] });
  expect(roomOf(line("!b", 1))?.id).toBe("!b");
  expect(roomOf(line("!gone", 0))).toBe(undefined);
});

test("a room's row is keyed by all it shows: its menu after low priority or the order changed too", () => {
  const entry = { ...room("!a"), favourite: false, low_priority: false, is_dm: false, topic: "", latest: null } as Room;
  const own = { ...line("!a", 0), label: "!a", unread: 0, mentions: 0, indent: false, own: true } as Line;
  const how = { avatars: "pictures", picture: false, sort: "recent" };
  const labels = (row: ReturnType<typeof roomRow>) => row.menu.map((entry) => entry.label);
  expect(labels(roomRow(own, entry, how))).toContain("Low priority");
  expect(labels(roomRow(own, { ...entry, low_priority: true }, how))).toContain("Not low priority");
  expect(labels(roomRow(own, entry, { ...how, sort: "own" }))).toContain("Move up");
  // What the row shows is what its key is made of.
  apply({ type: "rooms", rooms: [entry] });
  const before = rowKey(own, 0);
  apply({ type: "rooms", rooms: [{ ...entry, low_priority: true }] });
  expect(rowKey(own, 0) === before).toBe(false);
  // A header by all of its line (whether it folds too).
  const header = { row: { type: "header", title: "ROOMS" }, label: "ROOMS", foldable: true, target: { type: "fold", key: "rooms" } } as unknown as Line;
  expect(rowKey(header, 1) === rowKey({ ...header, foldable: false }, 1)).toBe(false);
});

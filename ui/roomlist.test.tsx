// SPDX-License-Identifier: MPL-2.0
//
// A room's line finds its room by the key it names, not by a place in the
// list: lines and rooms come as two events, and a room sorted anew in
// between would hand the line's menu another room. Its key in the list is
// made of all its row shows (`roomRow`), so that no change keeps an old row.

import { expect, open, test } from "nsh/test";
import snapshot from "../ios/MothrixTests/Fixtures/snapshot.json";
import { apply, type Line, type Room } from "./src/bridge";
import { fromBottom, headerMenu, passOf, roomOf, roomRow, rowKey } from "./src/RoomList";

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
  const entry = { ...room("!a"), favourite: false, low_priority: false, is_dm: false, topic: "", latest: null, latest_line: null } as Room;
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
  // Its newest message as Rust says it, who wrote it in front.
  expect(roomRow(own, { ...entry, latest_line: "Ben: Soup today" }, how).subtitle).toBe("Ben: Soup today");
  expect(roomRow(own, { ...entry, topic: "Where to" }, how).subtitle).toBe("Where to");
  // A header by all of its line (whether it folds too).
  const header = { row: { type: "header", title: "ROOMS" }, label: "ROOMS", foldable: true, target: { type: "fold", key: "rooms" } } as unknown as Line;
  expect(rowKey(header, 1) === rowKey({ ...header, foldable: false }, 1)).toBe(false);
});

test("a room's swipes and its menu say read or unread by its news, and the pin by its pin; an invitation takes none", () => {
  const entry = { ...room("!a"), favourite: false, is_invite: false } as Room;
  const read = { ...line("!a", 0), label: "!a", unread: 0, mentions: 0 } as Line;
  const how = { avatars: "pictures", picture: false, sort: "recent" };
  const ids = (row: ReturnType<typeof roomRow>) => [row.swipe?.left.id, row.swipe?.right.label, row.menu[1].id];
  expect(ids(roomRow(read, entry, how))).toEqual(["unread", "Pin", "unread"]);
  expect(ids(roomRow({ ...read, unread: 2 }, { ...entry, favourite: true }, how))).toEqual(["read", "Unpin", "read"]);
  expect(ids(roomRow({ ...read, mentions: 1 }, entry, how))).toEqual(["read", "Pin", "read"]);
  expect(roomRow(read, { ...entry, is_invite: true }, how).swipe).toBe(null);
  expect(roomRow(read, undefined, how).swipe).toBe(null);
});

test("from the bottom, a section's first room is lowest and its header above its rooms, an account's line above its sections", () => {
  const header = (title: string, indent = false) =>
    ({ row: { type: "header", title }, label: title, indent, target: { type: "fold", key: title } }) as unknown as Line;
  const account = (index: number) =>
    ({ row: { type: "account", index }, label: `account ${index}`, indent: false, target: { type: "fold", key: `account ${index}` } }) as unknown as Line;
  const names = (lines: Line[]) => lines.map((l) => (l.target.type === "room" ? l.target.key : l.label));
  // The first item of an inverted list is the lowest.
  expect(names(fromBottom([header("UNREAD"), line("!a", 0), line("!b", 1), header("PINNED"), line("!c", 2)]))).toEqual([
    "!a", "!b", "UNREAD", "!c", "PINNED",
  ]);
  // A section's own rooms stay under its header, a subsection's under its own.
  expect(
    names(fromBottom([header("Family"), line("!a", 0), header("Kids", true), line("!b", 1), header("Work"), line("!c", 2)])),
  ).toEqual(["!a", "Family", "!b", "Kids", "!c", "Work"]);
  // A section with rooms only in its subsections stays above them.
  expect(
    names(fromBottom([header("Family"), header("Kids", true), line("!b", 1), header("Pets", true), line("!d", 3), header("Work"), line("!c", 2)])),
  ).toEqual(["!b", "Kids", "Family", "!d", "Pets", "!c", "Work"]);
  expect(names(fromBottom([account(0), header("ROOMS"), line("!a", 0), account(1), header("ROOMS"), line("!b", 1)]))).toEqual([
    "!a", "ROOMS", "account 0", "!b", "ROOMS", "account 1",
  ]);
  expect(fromBottom([])).toEqual([]);
});

/** The room list alone, told the sample snapshot with `prefs` and the unread view as said. */
test("catching up is offered on the lines Rust says a pass begins from, for that account or section", () => {
  const header = (row: Line["row"], catch_up: boolean) => ({ row, label: "x", catch_up, target: { type: "fold", key: "k" } }) as unknown as Line;
  const account = header({ type: "account", index: 1 }, true);
  expect(headerMenu(account).map((entry) => entry.label)).toEqual(["Catch up"]);
  expect(passOf(account)).toEqual({ account: 1 });
  // An own section by its full name, folded or not.
  expect(passOf(header({ type: "header", title: "School/Maths" }, true))).toEqual({ section: "School/Maths" });
  expect(passOf(header({ type: "folded", title: "School", rooms: 2, unread: 1, mentions: 0 }, true))).toEqual({ section: "School" });
  // A section that is not the user's own (Rust says so), and a room.
  const rooms = header({ type: "header", title: "ROOMS" }, false);
  expect(headerMenu(rooms)).toEqual([]);
  expect(passOf(rooms)).toBe(undefined);
  expect(passOf({ ...line("!a", 0), catch_up: true } as Line)).toBe(undefined);
  // As Rust sends them: each of the fixture's two accounts' lines, and
  // none of its other lines.
  const told = (snapshot.snapshot.lines as unknown as Line[]).filter((line) => passOf(line));
  expect(told.map((line) => passOf(line))).toEqual([{ account: 0 }, { account: 1 }]);
});

async function listed(prefs: Record<string, unknown>, unreadOnly: boolean, change?: (told: typeof snapshot) => void) {
  const told = JSON.parse(JSON.stringify(snapshot));
  change?.(told);
  Object.assign(told.snapshot.settings.prefs, prefs);
  told.snapshot.settings.unread_only = unreadOnly;
  const app = await open("entries/room-list.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(told));
  await app.waitFor("text:work/!b");
  return app;
}

function sent(app: Awaited<ReturnType<typeof open>>) {
  return app.host
    .posts()
    .filter((post) => post.name === "act")
    .map((post) => JSON.parse(String(post.data)));
}

test("a room's row pulled left is read or marked unread, pulled right pinned; a short pull does nothing", async () => {
  const app = await listed({}, false);
  const acts = () => sent(app).filter((action) => ["mark_read", "mark_unread", "favourite"].includes(action.type));
  await app.drag("text:work/!b", { x: -30 });
  await new Promise((resolve) => setTimeout(resolve, 200));
  expect(acts()).toEqual([]);
  // !a has two unread messages, work/!b none.
  await app.drag("text:!a", { x: -110 });
  await app.waitUntil(() => acts().length === 1);
  expect(acts()[0]).toMatchObject({ type: "mark_read", room: "!a" });
  await app.drag("text:work/!b", { x: -110 });
  await app.waitUntil(() => acts().length === 2);
  expect(acts()[1]).toMatchObject({ type: "mark_unread", room: "work/!b" });
  await app.drag("text:work/!b", { x: 110 });
  await app.waitUntil(() => acts().length === 3);
  expect(acts()[2]).toMatchObject({ type: "favourite", room: "work/!b", value: true });
});

test("the unread view grows from the bottom only where the preference says so", async () => {
  const top = await listed({ unread_from_bottom: false }, true);
  expect(top.count("id:rooms-from-bottom")).toBe(0);
  const all = await listed({ unread_from_bottom: true }, false);
  expect(all.count("id:rooms-from-bottom")).toBe(0);
  const bottom = await listed({ unread_from_bottom: true }, true);
  expect(bottom.count("id:rooms-from-bottom")).toBe(1);
  // The first chat is the lowest, its header above it.
  const y = (selector: string) => bottom.layout(selector)?.y ?? NaN;
  expect(y("text:PEOPLE") < y("text:!a")).toBe(true);
  expect(y("text:!a") > y("text:work/!b")).toBe(true);
  // And above the bar, not behind it.
  const row = bottom.layout("text:!a")!;
  expect(row.y + row.height <= y("label:Settings")).toBe(true);
});

test("the bar has no New where every account is in IServ mode", async () => {
  const iserv = (told: typeof snapshot, which: number[]) => {
    for (const index of which) told.snapshot.accounts[index].features.new_chats = false;
  };
  expect(snapshot.snapshot.accounts.length).toBe(2);
  const mixed = await listed({}, false, (told) => iserv(told, [0]));
  expect(mixed.count("label:New")).toBe(1);
  const all = await listed({}, false, (told) => iserv(told, [0, 1]));
  expect(all.count("label:New")).toBe(0);
  expect(all.count("label:Search")).toBe(1);
});

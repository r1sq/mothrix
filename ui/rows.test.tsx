// SPDX-License-Identifier: MPL-2.0
//
// What a row of the conversation holds (`src/rows.ts`) is the same for
// every kind of message: a picture, a poll or an unreadable message is
// warned about like words, has its menu, its reactions, who read it and
// its thread. Each thing Rust says can be done to a message (`can`) is an
// entry of its menu, and the words about it are Rust's. Over the samples
// mothrix-ffi writes, and messages made from them.

import { expect, open, test } from "nsh/test";
import snapshot from "../ios/MothrixTests/Fixtures/snapshot.json";
import type { Message, Offered } from "./src/protocol";
import { chosen, NOT_IN_MENU, rowOf } from "./src/rows";

const items = snapshot.snapshot.items as unknown as Message[];
const byId = (id: string) => JSON.parse(JSON.stringify(items.find((m) => m.event_id === id))) as Message;
const text = () => byId("$1");
const picture = () => byId("$3");
const poll = () => byId("$4");
/** A message that could not be decrypted, made from a text. */
function unreadable(): Message {
  return { ...text(), event_id: "$6", kind: "Undecryptable", body: "", blocks: [], stand_in: "Amy: 🔒 cannot decrypt this message yet", can: { ...text().can, copy: false, select: false, forward: false, copy_code: false, open_link: false } };
}
const seen = { picture: "data:image/png;base64,AQID", favourites: ["👍", "🦋"] };

/** Every flag Rust sends in `can` (a new one in Rust shows up here). */
const flags = Object.keys(items[0].can) as (keyof Offered)[];

test("every kind of row says its warning", () => {
  for (const m of [text(), picture(), poll(), unreadable()]) {
    m.warning = "not encrypted";
    expect(`${m.kind}: ${rowOf(m, seen).badges.warning}`).toBe(`${m.kind}: not encrypted`);
  }
  expect(rowOf(text(), seen).badges.warning).toBe(null);
});

test("a picture that came is a picture row, with its badges", () => {
  const m = { ...picture(), pinned: true, edited: true };
  const row = rowOf(m, seen);
  expect(row.shape).toEqual({ kind: "picture", src: seen.picture });
  expect(row.badges.pinned && row.badges.edited).toBe(true);
  // Not come yet: a file's bubble.
  expect(rowOf(m, { favourites: [] }).shape).toEqual({
    kind: "bubble",
    content: { kind: "file", icon: "🖼", name: "photo.jpg", hint: "loading picture…" },
  });
});

test("a bubble says what it holds: words as Rust parsed them, as they are, or an emote", () => {
  const shape = (m: Message) => rowOf(m, seen).shape;
  expect(shape(text())).toEqual({ kind: "bubble", content: { kind: "rich", blocks: text().blocks } });
  expect(shape({ ...text(), blocks: [] })).toEqual({ kind: "bubble", content: { kind: "plain", text: text().body } });
  expect(shape({ ...text(), kind: "Emote", body: "waves" })).toEqual({ kind: "bubble", content: { kind: "emote", text: "* Amy waves" } });
});

test("every flag of `can` is an entry of the menu, and nothing else is", () => {
  const none = Object.fromEntries(flags.map((flag) => [flag, false])) as unknown as Offered;
  for (const flag of flags) {
    const m = { ...text(), link: "https://example.org", can: { ...none, [flag]: true } };
    const menu = rowOf(m, seen).menu;
    if (NOT_IN_MENU.includes(flag)) {
      expect(`${flag}: ${menu.length}`).toBe(`${flag}: 0`);
      continue;
    }
    expect(`${flag}: ${menu.length > 0}`).toBe(`${flag}: true`);
    expect(menu.every((entry) => entry.for === flag)).toBe(true);
    // Each entry does something.
    for (const entry of menu) {
      for (const each of entry.items ?? [entry]) expect(`${each.id}: ${!!chosen(menu, each.id)}`).toBe(`${each.id}: true`);
    }
  }
  const nothing = rowOf({ ...text(), can: none }, seen);
  expect(nothing.menu).toEqual([]);
  // A reminder is asked for on a page of its own, which lists Rust's times.
  const reminded = rowOf({ ...text(), can: { ...none, remind: true } }, seen);
  expect(chosen(reminded.menu, "remind")).toEqual({ type: "page", page: { name: "remind", event_id: "$1" } });
});

test("a poll and an unreadable message have menus as Rust offers", () => {
  const card = rowOf(poll(), seen);
  expect(card.shape.kind).toBe("poll");
  const ids = card.menu.map((entry) => entry.id);
  expect(ids).toContain("reply");
  expect(ids).toContain("thread");
  expect(ids).toContain("pin");
  expect(chosen(card.menu, "react:🦋")).toEqual({ type: "react", key: "🦋" });
  expect(chosen(card.menu, "reply")).toEqual({ type: "mode", mode: { reply: poll() } });
  // Its answers are the vote: no entry for it.
  expect(ids.some((id) => id.includes("vote"))).toBe(false);
  // Its own, still running: ended from the menu too, asked first.
  const own = rowOf({ ...poll(), can: { ...poll().can, end_poll: true } }, seen);
  const end = chosen(own.menu, "end_poll");
  expect(end?.type === "ask" && end.question.then).toEqual({ type: "act", action: "end_poll", fields: { event_id: "$4" } });

  const line = rowOf(unreadable(), seen);
  expect(line.shape.kind).toBe("line");
  expect(line.menu.map((entry) => entry.id)).toEqual(["quick", "emoji", "reply", "pin", "remind", "thread", "reactions"]);
  // A deleted message: nothing to do.
  const gone = rowOf({ ...text(), kind: "Redacted", can: Object.fromEntries(flags.map((f) => [f, false])) as unknown as Offered }, seen);
  expect(gone.menu).toEqual([]);
});

test("what is said under a row is Rust's words", () => {
  const reply = rowOf(byId("$2"), seen);
  expect(reply.readBy).toBe("✓ read by Amy");
  expect(reply.thread?.replies).toBe("3 replies");
  expect(reply.thread?.newest).toBe("Ben: me too");
  // A deleted message and one not decrypted say so as Rust does.
  expect(rowOf(byId("$5"), seen).shape).toEqual({ kind: "line", text: "Ben: message deleted" });
  expect(rowOf(unreadable(), seen).shape).toEqual({ kind: "line", text: "Amy: 🔒 cannot decrypt this message yet" });
  // Rust left the line out (the preferences): nothing, names or not.
  expect(rowOf({ ...byId("$2"), read_by_line: null }, seen).readBy).toBe(null);
  // A poll and a picture have them too.
  const counted = { ...poll(), read_by: ["Amy", "Ben"], read_by_line: "✓ read by 2 people", thread_line: ["1 reply", "Amy"] as [string, string] };
  const card = rowOf(counted, seen);
  expect(card.readBy).toBe("✓ read by 2 people");
  expect(card.thread?.replies).toBe("1 reply");
  expect(card.thread?.does).toEqual({ type: "act", action: "open_thread", fields: { event_id: "$4" } });
});

/** The app with the sample snapshot, its messages changed by `change`. */
async function started(change: (told: { snapshot: { items: Message[]; pictures: Record<string, string> } }) => void) {
  const told = JSON.parse(JSON.stringify(snapshot));
  change(told);
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(told));
  await app.waitFor("text:Yes!");
  return app;
}

test("a picture, a poll and an unreadable message show their warning, as words do", async () => {
  const app = await started((told) => {
    told.snapshot.items.splice(4, 0, unreadable());
    for (const m of told.snapshot.items) if (m.kind !== "DateDivider") m.warning = "not encrypted";
    told.snapshot.pictures = { $3: seen.picture };
  });
  await app.waitFor("text:Lunch?");
  const warned = app.texts().filter((shown) => shown === "⚠ not encrypted").length;
  // $1, $2, the picture, the poll, the unreadable one, the deleted one.
  expect(warned).toBe(6);
});

test("who read a message and who is writing are shown as Rust says them", async () => {
  const app = await started((told) => {
    told.snapshot.items[0].read_by = ["Ben"];
    told.snapshot.items[0].read_by_line = null;
    told.snapshot.items[3].read_by_line = "✓ read by 2 people";
  });
  await app.waitFor("text:✓ read by Amy");
  await app.waitFor("text:✓ read by 2 people");
  await app.waitFor("text:3 replies");
  await app.waitFor("text:· Ben: me too");
  // Readers Rust gave no line for (read receipts off) show none.
  expect(app.texts().some((shown) => shown.includes("Ben") && shown.startsWith("✓"))).toBe(false);
  const room = snapshot.snapshot.open_room as string;
  await app.host.send("event", JSON.stringify({ type: "typing", room, line: "Amy and 2 others are writing…" }));
  await app.waitFor("text:Amy and 2 others are writing…");
  await app.host.send("event", JSON.stringify({ type: "typing", room, line: "" }));
  await app.waitUntil(() => !app.shows("text:Amy and 2 others are writing…"));
});

test("a double tap reacts with the chosen emoji, on words and files only", () => {
  const heart = { ...seen, doubleTap: "❤️" };
  expect(rowOf(text(), heart).doubleTap).toEqual({ type: "react", key: "❤️" });
  // None chosen: nothing.
  expect(rowOf(text(), seen).doubleTap).toBe(null);
  // A picture opens at the first tap; a poll is voted in.
  expect(rowOf(picture(), heart).doubleTap).toBe(null);
  expect(rowOf(poll(), heart).doubleTap).toBe(null);
  // Where no reaction can go.
  expect(rowOf(unreadable(), heart).doubleTap).toBe(null);
  expect(rowOf({ ...text(), can: { ...text().can, react: false } }, heart).doubleTap).toBe(null);
});

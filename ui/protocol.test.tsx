// SPDX-License-Identifier: MPL-2.0
//
// The screens against what Rust really sends: the samples mothrix-ffi
// writes (`MOTHRIX_WRITE_FIXTURES=1 cargo test -p mothrix-ffi`), which the
// Swift side decodes in its tests too. Every sample event goes through
// the screens' reducer (`src/protocol.ts`), and what it does to the state
// is checked field by field: a field Rust renamed, or a kind of event
// the screens do not know, fails here. Then the app is opened as on the
// iPhone, this test playing the Swift host: events come as `event`, the
// actions leave as `act`.

import { expect, open, test } from "nsh/test";
import events from "../ios/MothrixTests/Fixtures/events.json";
import snapshot from "../ios/MothrixTests/Fixtures/snapshot.json";
import {
  type Account,
  type Effect,
  type Event,
  initialState,
  type Input,
  type Line,
  type Message,
  type Asking,
  reduce,
  type Room,
  type Settings,
  type Snapshot,
  type State,
} from "./src/protocol";

/** What each kind of event carries, as the screens read it. Every kind
 * must be named (a new one in `Event` without its fields does not
 * compile), and a sample must carry exactly these. */
const FIELDS: { [K in Event["type"]]: Exclude<keyof Extract<Event, { type: K }>, "type">[] } = {
  snapshot: ["snapshot"],
  notify: ["room", "title", "body"],
  accounts: ["accounts"],
  rooms: ["rooms"],
  sidebar: ["lines"],
  opened: ["room", "thread", "pinned", "draft"],
  timeline: ["room", "thread", "items"],
  picture: ["event_id", "url"],
  avatar: ["room", "url"],
  link_preview: ["url", "title", "description"],
  typing: ["room", "line"],
  next_unread: ["room"],
  catch_up: ["pass"],
  notice: ["text"],
  settings: ["prefs", "rows", "section_rows", "account_filter", "unread_only", "theme", "themes", "shortcuts"],
  verify: ["state"],
  recovery_key: ["key"],
  pushers: ["asked", "account", "pushers"],
  room_details: ["asked", "details", "admin"],
  sign_in: ["busy", "error", "lines"],
  search_results: ["asked", "query", "hits"],
  reveal: ["event_id"],
  media: ["asked", "event_id", "path"],
  media_kept: ["asked", "event_id", "path", "name"],
  not_sent: ["room", "thread", "text", "mentions"],
  poll_made: ["asked", "problem"],
  checked: ["asked", "text", "marks"],
  edit_history: ["asked", "event_id", "versions"],
  formatted: ["asked", "text", "start", "end"],
  favourites: ["emoji"],
  problems: ["problems"],
  mentions: ["asked", "text", "cursor", "start", "members"],
  forward_targets: ["asked", "query", "rooms"],
  found_emoji: ["asked", "query", "emoji"],
  found_rooms: ["asked", "query", "rooms"],
  changelog: ["asked", "releases"],
  drafts: ["asked", "drafts"],
  open_polls: ["asked", "polls", "waiting", "scope", "empty"],
  remind_choices: ["asked", "choices", "today"],
  remind_at: ["asked", "text", "when", "why"],
  reminders: ["asked", "reminders"],
  reminders_due: ["due"],
  reminder_alarms: ["alarms"],
  release: ["version", "page", "installable", "step", "error", "installed", "say"],
  raise: [],
  voice_stopped: ["seconds"],
  about: ["version", "source"],
};

/** The desktop engine's own events, and the iPhone host's (the last): not
 * among mothrix-ffi's samples (crates/mothrix-gui tests the engine's lines). */
const ENGINE_ONLY = ["release", "raise", "about", "voice_stopped"];

/** What the screens read of the snapshot and of what is inside events:
 * each must be there (Rust may send more). */
const SNAPSHOT: (keyof Snapshot)[] = [
  "accounts", "rooms", "lines", "open_room", "thread", "pinned", "next_unread", "catch_up", "items", "pictures", "avatars",
  "link_previews", "settings", "verify", "sign_in", "problems", "favourites", "emoji", "formats", "draft", "reminders_due",
];
const MESSAGE: (keyof Message)[] = [
  "key", "event_id", "sender_id", "sender_name", "sender_color", "ts_ms", "kind", "body", "copy", "as_typed", "mentions", "code",
  "link", "preview_link", "continues", "voice", "blocks", "caption", "image", "is_own", "edited", "warning",
  "pending", "failed", "pinned", "reactions", "reply", "reply_to", "read_by", "read_by_line", "thread",
  "thread_line", "stand_in", "can",
];
const ROOM: (keyof Room)[] = [
  "id", "account", "name", "topic", "is_dm", "is_space", "is_invite", "favourite", "low_priority", "unread",
  "mentions", "marked_unread", "notify", "space", "latest", "latest_line", "avatar",
];
const ACCOUNT: (keyof Account)[] = ["label", "profile", "user_id", "own_name", "sync", "verified", "badge"];
const LINE: (keyof Line)[] = ["row", "label", "indent", "unread", "mentions", "folded", "foldable", "own", "catch_up", "target"];
const SETTINGS: (keyof Settings)[] = ["prefs", "rows", "section_rows", "account_filter", "unread_only", "theme", "themes", "shortcuts"];
const PREF_ROW: string[] = ["key", "label", "note", "group", "value", "kind"];

const samples = events as unknown as Event[];
const told = snapshot as unknown as Extract<Event, { type: "snapshot" }>;

function hasAll(value: object, keys: string[], what: string) {
  const missing = keys.filter((key) => !(key in value));
  expect(`${what} without ${missing.join(", ")}`).toBe(`${what} without `);
}

/** The question of each answer, by the answer's kind: every event that
 * carries `asked` answers one. */
const QUESTION_OF: Partial<Record<Event["type"], Asking>> = {
  search_results: "search",
  room_details: "room_details",
  edit_history: "edit_history",
  media: "open_media",
  media_kept: "open_media",
  pushers: "pushers",
  forward_targets: "forward_targets",
  found_emoji: "find_emoji",
  found_rooms: "find_room",
  changelog: "changelog",
  drafts: "list_drafts",
  open_polls: "open_polls",
  remind_choices: "remind_choices",
  remind_at: "remind_at",
  reminders: "list_reminders",
  poll_made: "create_poll",
  formatted: "format",
  checked: "check",
  mentions: "mention",
};

/** A message box's name as an asker (`composer.ts`): its conversation. */
const BOX = "!a\n";

/** The state with `asked` the last question of `kind` (by `by`). */
function asking(kind: Asking, asked: number, by = ""): Partial<State> {
  return { asked: { [kind]: { [by]: asked } } };
}

/** The state after the snapshot. */
function afterSnapshot(): State {
  return reduce(initialState(), told).state;
}

/** One sample event of this kind. */
function sample<K extends Event["type"]>(type: K, nth = 0): Extract<Event, { type: K }> {
  return samples.filter((event) => event.type === type)[nth] as Extract<Event, { type: K }>;
}

/** What `event` does to `state`. */
function step(state: State, event: Input): { state: State; effects: Effect[]; changed: string[] } {
  const { state: next, effects } = reduce(state, event);
  const changed = (Object.keys(next) as (keyof State)[]).filter((key) => next[key] !== state[key]);
  return { state: next, effects, changed: changed.sort() };
}

test("every kind of event in the samples is one the screens know, with the fields they read", () => {
  for (const event of [told, ...samples]) {
    const kind = event.type as Event["type"];
    expect(kind in FIELDS ? kind : `unknown: ${kind}`).toBe(kind);
    const keys = Object.keys(event).filter((key) => key !== "type").sort();
    expect(`${kind}: ${keys.join(", ")}`).toBe(`${kind}: ${[...FIELDS[kind]].sort().join(", ")}`);
  }
  // And every kind the screens know comes in the samples.
  const seen = new Set([told.type, ...samples.map((event) => event.type)]);
  const unseen = Object.keys(FIELDS).filter((kind) => !seen.has(kind as Event["type"]) && !ENGINE_ONLY.includes(kind));
  expect(unseen).toEqual([]);
});

test("what is inside the events has what the screens read", () => {
  const s = told.snapshot;
  hasAll(s, SNAPSHOT, "the snapshot");
  hasAll(s.settings, SETTINGS, "the settings");
  expect(s.settings.rows.length).toBeGreaterThan(0);
  for (const row of s.settings.rows) {
    hasAll(row, PREF_ROW, "a preference's row");
    expect(["switch", "choice", "number", "text"]).toContain(row.kind);
  }
  for (const message of s.items) hasAll(message, MESSAGE, "a message");
  for (const room of s.rooms) hasAll(room, ROOM, "a room");
  for (const account of s.accounts) hasAll(account, ACCOUNT, "an account");
  for (const line of s.lines) hasAll(line, LINE, "a line");
  for (const event of samples) {
    if (event.type === "timeline") for (const message of event.items) hasAll(message, MESSAGE, "a message");
    if (event.type === "rooms") for (const room of event.rooms) hasAll(room, ROOM, "a room");
    if (event.type === "sidebar") for (const line of event.lines) hasAll(line, LINE, "a line");
    if (event.type === "accounts") for (const account of event.accounts) hasAll(account, ACCOUNT, "an account");
  }
});

test("an event of a kind the screens do not know is refused, not passed over", () => {
  const unknown = { type: "something_new", text: "?" } as unknown as Event;
  expect(() => reduce(initialState(), unknown)).toThrow(/unknown event "something_new"/);
});

test("the snapshot is everything the screens show", () => {
  const s = told.snapshot;
  const state = afterSnapshot();
  expect(state.started).toBe(true);
  expect(state.accounts.map((account) => account.profile)).toEqual(["default", "work"]);
  expect(state.rooms.map((room) => room.id)).toEqual(s.rooms.map((room) => room.id));
  expect(state.rooms.length > 0).toBe(true);
  expect(state.lines.length > 0).toBe(true);
  expect(state.openRoom).toBe("!a");
  expect(state.openThread).toBe(null);
  expect(state.openPinned).toBe(false);
  expect(state.items.map((item) => item.body)).toContain("Yes!");
  expect(state.settings?.prefs.long_messages).toBe(s.settings.prefs.long_messages);
  expect(typeof state.settings?.prefs.long_messages).toBe("number");
  expect(state.signIn).toEqual({ busy: false, error: null, lines: [] });
  expect(state.favourites.length > 0).toBe(true);
  expect(state.emojiGroups.length > 0).toBe(true);
  expect(state.formats.map((entry) => entry.format)).toContain("bold");
  expect(state.draft).toEqual({ room: "!a", thread: null, text: "" });
  expect(state.verify).toBe(null);
});

/** What a sample event does: the fields of the state it changes (none
 * other may change), checked as `check` says, and what it asks of the
 * platform; `from`: the state it comes to, over the snapshot's. */
interface Does {
  from?: Partial<State>;
  changed: (keyof State)[];
  effects?: Effect[];
  check?: (after: State, event: any) => void;
}

const DOES: Record<Event["type"], Does | ((event: any) => Does) | null> = {
  // Checked on its own, above.
  snapshot: null,
  accounts: {
    changed: ["accounts"],
    check: (after) => {
      expect(after.accounts.map((account) => account.profile)).toEqual(["default", "school"]);
      expect(after.accounts[1].sync).toEqual({ Error: "no answer" });
    },
  },
  rooms: {
    changed: ["rooms"],
    check: (after) => {
      expect(after.rooms.map((room) => room.id)).toEqual(["!a", "work/!b"]);
      expect(after.rooms[0].unread).toBe(2);
      expect(after.rooms[0].latest).toBe(null);
    },
  },
  sidebar: {
    changed: ["lines"],
    check: (after) => {
      expect(after.lines[0].target).toEqual({ type: "fold", key: "@default" });
      expect(after.lines[0].row).toEqual({ type: "account", index: 0 });
    },
  },
  opened: {
    changed: ["draft", "opened", "typing"],
    from: { typing: "Amy is writing…" },
    check: (after) => {
      expect(after.openRoom).toBe("!a");
      expect(after.openThread).toBe(null);
      expect(after.openPinned).toBe(false);
      expect(after.draft).toEqual({ room: "!a", thread: null, text: "" });
      expect(after.opened).toBe(1);
      expect(after.typing).toBe("");
    },
  },
  timeline: {
    // Told into an empty conversation (the snapshot's holds the same).
    from: { items: [] },
    changed: ["items"],
    check: (after, event) => {
      expect(after.items).toEqual(event.items);
      expect(after.items[0].blocks[0]).toEqual({
        type: "text",
        runs: [
          { link: null, styles: ["bold"], text: "Hello" },
          { link: null, styles: [], text: " " },
          { link: null, styles: ["italic"], text: "there" },
          { link: null, styles: [], text: ", see " },
          { link: "https://example.org", styles: [], text: "https://example.org" },
        ],
      });
    },
  },
  picture: { changed: ["pictures"], check: (after) => expect(after.pictures).toEqual({ $3: "data:image/png;base64,AQID" }) },
  avatar: { changed: ["avatars"], check: (after) => expect(after.avatars["!a"]).toBe("data:image/png;base64,AQID") },
  link_preview: {
    changed: ["linkPreviews"],
    check: (after) => expect(after.linkPreviews["https://example.org"]).toEqual(["Example", "A domain for examples."]),
  },
  typing: { changed: ["typing"], check: (after) => expect(after.typing).toBe("Amy is writing…") },
  next_unread: { changed: ["nextUnread"], check: (after) => expect(after.nextUnread).toBe("!b") },
  catch_up: {
    changed: ["catchUp"],
    check: (after) => {
      expect(after.catchUp?.line).toBe("School: 3 of 12");
      expect(after.catchUp?.running).toBe(true);
      expect(after.catchUp?.next).toBe("work/!b");
      expect(after.catchUp?.next_name).toBe("Standup");
    },
  },
  notice: { changed: ["notice"], check: (after) => expect(after.notice).toBe("Open a room first.") },
  settings: {
    changed: ["settings"],
    check: (after) => {
      expect(after.settings?.prefs.long_messages).toBe(15);
      expect(after.settings?.prefs.avatars).toBe("pictures");
      expect(after.settings?.theme.name.length).toBeGreaterThan(0);
      expect(Array.isArray(after.settings?.shortcuts)).toBe(true);
      expect("type" in (after.settings ?? {})).toBe(false);
    },
  },
  verify: (event) => ({
    changed: event.state === null ? [] : ["verify"],
    check: (after) => expect(after.verify).toEqual(event.state),
  }),
  recovery_key: { changed: ["recoveryKey"], check: (after) => expect(after.recoveryKey).toBe("EsTc 5Sv9 fixt ure0") },
  pushers: {
    from: asking("pushers", 9),
    changed: [],
    effects: [
      {
        type: "pushers",
        asked: 9,
        account: 0,
        targets: [{ app: "mothrix", app_id: "de.tmrk.mothrix", device: "iPhone", name: "iPhone", pushkey: "a1b2c3", this_device: true }],
      },
    ],
  },
  room_details: {
    from: asking("room_details", 4),
    changed: ["roomAdmin", "roomDetails"],
    check: (after) => {
      expect(after.roomDetails?.room_id).toBe("!a");
      expect(after.roomAdmin?.banned[0].name).toBe("Eve");
      expect(after.roomAdmin?.members[0].roles[0].level).toBe(50);
      expect(after.roomAdmin?.members[1].can.remove).toBe(true);
      expect(after.roomAdmin?.members[1].ask.remove?.title).toBe("Remove Ben from this room?");
      expect(after.roomAdmin?.members[2].can.let_back).toBe(true);
    },
  },
  sign_in: {
    changed: ["signIn"],
    check: (after) => expect(after.signIn).toEqual({ busy: false, error: "password sign-in failed", lines: ["Signing in…"] }),
  },
  search_results: {
    from: asking("search", 5),
    changed: ["searchHits"],
    check: (after) => {
      expect(after.searchHits?.query).toBe("lunch");
      expect(after.searchHits?.hits[0]).toEqual({
        event_id: "$1",
        room_id: "!a",
        room_name: "Lunch",
        sender: "Amy",
        text: "lunch at one?",
        ts_ms: 1763500000000,
      });
    },
  },
  reveal: { changed: ["reveal"], check: (after) => expect(after.reveal).toBe("$1") },
  // The file asked for is shown, once (one not asked for is not: below).
  media: { from: asking("open_media", 6), changed: ["asked"], effects: [{ type: "show_file", path: "/tmp/photo.jpg" }] },
  media_kept: {
    from: asking("open_media", 7),
    changed: ["asked"],
    effects: [{ type: "kept_file", path: "/tmp/a1b2c3-invoice.html" }],
  },
  // Its conversation is not on the screen: said, so that the words are
  // not lost unseen (put back into its box: below).
  not_sent: (event) => ({
    changed: ["notice"],
    check: (after) => expect(after.notice).toBe(`Not sent: ${event.text}`),
  }),
  poll_made: {
    from: asking("create_poll", 14),
    changed: ["pollMade"],
    check: (after) =>
      expect(after.pollMade).toEqual({ problem: "A poll needs a question and at least two answers." }),
  },
  checked: {
    from: asking("check", 2, BOX),
    changed: ["checked"],
    check: (after) => {
      expect(after.checked?.asked).toBe(2);
      expect(after.checked?.text).toBe("He go hom");
      expect(after.checked?.marks).toEqual([
        { start: 3, end: 5, word: "go", message: "Use “goes”.", suggestions: ["goes"], spelling: false },
        { start: 6, end: 9, word: "hom", message: null, suggestions: ["home", "hum"], spelling: true },
      ]);
    },
  },
  edit_history: {
    from: asking("edit_history", 8),
    changed: ["editHistory"],
    check: (after) =>
      expect(after.editHistory).toEqual({
        event_id: "$1",
        versions: [
          { body: "helo", ts_ms: 1700000000000 },
          { body: "hello", ts_ms: 1700000060000 },
        ],
      }),
  },
  formatted: { from: asking("format", 1, BOX), changed: ["formatted"], check: (after) => expect(after.formatted).toEqual({ asked: 1, text: "say **hello**", start: 6, end: 11 }) },
  favourites: {
    changed: ["favourites"],
    check: (after) => {
      expect(after.favourites[0]).toBe("👍");
      expect(after.favourites).toHaveLength(12);
    },
  },
  problems: {
    changed: ["problems"],
    check: (after) => expect(after.problems).toEqual([{ profile: "old", text: "old: its store could not be opened", removable: true }]),
  },
  mentions: {
    from: asking("mention", 3, BOX),
    changed: ["mentions"],
    check: (after) =>
      expect(after.mentions).toEqual({
        asked: 3,
        text: "hi @am",
        cursor: 6,
        start: 3,
        members: [{ user_id: "@amy:example.org", name: "Amy" }],
      }),
  },
  forward_targets: {
    from: asking("forward_targets", 10),
    changed: ["forwardTargets"],
    check: (after) => expect(after.forwardTargets).toEqual({ query: "", rooms: ["!a", "work/!b"] }),
  },
  found_emoji: {
    from: asking("find_emoji", 11),
    changed: ["foundEmoji"],
    check: (after) => expect(after.foundEmoji).toEqual({ query: "heart red", emoji: ["❤️"] }),
  },
  found_rooms: {
    from: asking("find_room", 12),
    changed: ["foundRooms"],
    check: (after) => expect(after.foundRooms).toEqual({ query: "st", rooms: ["work/!b"] }),
  },
  changelog: {
    from: asking("changelog", 13),
    changed: ["changelog"],
    check: (after) => {
      expect(after.changelog?.[0]?.version).toBe("0.2.0");
      expect(after.changelog?.[0]?.lines.map((line) => line.type)).toEqual(["heading", "item"]);
    },
  },
  drafts: {
    from: asking("list_drafts", 14),
    changed: ["draftList"],
    check: (after) => {
      expect(after.draftList?.[0]).toEqual({
        room: "work/!b",
        thread: null,
        place: "",
        account: "Work",
        room_name: "Standup",
        is_dm: false,
        text: "half a thought",
        shown: true,
      });
      expect(after.draftList?.map((draft) => draft.thread)).toEqual([null, "$root"]);
    },
  },
  open_polls: {
    from: asking("open_polls", 15),
    changed: ["openPolls"],
    check: (after) => {
      expect(after.openPolls?.polls).toEqual([
        {
          room_id: "work/!b",
          room_name: "Standup",
          account: "Work",
          event_id: "$poll",
          ts_ms: 1_700_000_000_000,
          question: "Which day?",
          answers: ["Monday", "Tuesday"],
        },
      ]);
      expect(after.openPolls?.waiting).toBe(false);
      expect(after.openPolls?.scope).toContain("Only polls this device has loaded");
      expect(after.openPolls?.empty).toContain("No open poll waits");
    },
  },
  remind_choices: {
    from: asking("remind_choices", 16),
    changed: ["remindChoices", "remindToday"],
    check: (after) => {
      expect(after.remindChoices?.map((choice) => [choice.key, choice.label, choice.when])).toEqual([
        ["hour", "In an hour", "today 15:20"],
        ["tomorrow", "Tomorrow morning", "tomorrow 9:00"],
      ]);
      expect(after.remindToday).toBe("2026-12-15");
    },
  },
  remind_at: {
    from: asking("remind_at", 18),
    changed: ["remindAt"],
    check: (after) => expect(after.remindAt).toEqual({ text: "24.12. 15:30", when: "Thu 24 Dec, 15:30", why: "" }),
  },
  reminders: {
    from: asking("list_reminders", 17),
    changed: ["reminderList"],
    check: (after) => {
      expect(after.reminderList?.[1]).toEqual({
        room: "work/!b",
        thread: "$root",
        event_id: "$later",
        account: "Work",
        room_name: "Standup",
        is_dm: false,
        place: "in a thread",
        when: "tomorrow 9:00",
        due: false,
        gone: "",
        text: "bring the slides",
      });
      // One that cannot be gone to says why, and has no room's name.
      expect(after.reminderList?.[0]?.gone).toBe("its account is not signed in here");
      expect(after.reminderList?.[0]?.room_name).toBe("");
    },
  },
  reminders_due: { changed: ["remindersDue"], check: (after) => expect(after.remindersDue).toBe(1) },
  reminder_alarms: { changed: [] },
  notify: { changed: [], effects: [{ type: "notify", room: "work/!b", title: "Standup", body: "Amy: Lunch?" }] },
  // The engine's: below.
  release: null,
  voice_stopped: null,
  raise: null,
  about: null,
};

test("each sample event does to the state what it says, and nothing else", () => {
  const snapshotState = afterSnapshot();
  for (const event of samples) {
    const entry = DOES[event.type];
    if (!entry) continue;
    const does = typeof entry === "function" ? entry(event) : entry;
    const before = { ...snapshotState, ...does.from };
    const after = step(before, event);
    expect(`${event.type}: ${after.changed.join(", ")}`).toBe(`${event.type}: ${[...does.changed].sort().join(", ")}`);
    expect(after.effects).toEqual(does.effects ?? []);
    does.check?.(after.state, event);
  }
});

test("a message given back goes into the box of its conversation where that is shown", () => {
  const before = afterSnapshot();
  const thread = step({ ...before, openThread: "$1" }, sample("not_sent", 0));
  expect(thread.state.unsent).toEqual([{ room: "!a", thread: "$1", text: "written in a thread, @Amy", mentions: [{ user_id: "@amy:x", name: "Amy" }] }]);
  const room = step({ ...before, openRoom: "work/!b" }, sample("not_sent", 1));
  expect(room.state.unsent).toEqual([{ room: "work/!b", thread: null, text: "written in a room", mentions: [] }]);
  // The room's box stays under a thread opened over it.
  const under = step({ ...before, openRoom: "work/!b", openThread: "$t" }, sample("not_sent", 1));
  expect(under.changed).toEqual(["unsent"]);
});

test("an answer to no question, or to one before the last, is not taken", () => {
  const before = afterSnapshot();
  for (const event of samples) {
    if (!("asked" in event)) continue;
    const kind = QUESTION_OF[event.type];
    expect(`${event.type} answers ${kind}`).toBe(`${event.type} answers ${kind ?? "nothing named"}`);
    if (!kind) continue;
    const asked = (event as { asked: number }).asked;
    // Only a saved file is offered all the same (Rust said it was saved).
    const offered = event.type === "media_kept" ? [{ type: "kept_file", path: event.path }] : [];
    for (const from of [{}, asking(kind, asked + 1), asking(kind, asked + 1, BOX)]) {
      const after = step({ ...before, ...from }, event);
      expect(`${event.type}: ${after.changed.join(", ")}`).toBe(`${event.type}: `);
      expect(after.effects).toEqual(offered);
    }
  }
});

test("a question clears the answer to the one before; a box's last is answered when another box asked since", () => {
  let state = afterSnapshot();
  const take = (input: Input) => (state = reduce(state, input).state);
  const results = (asked: number, query: string) => ({ type: "search_results" as const, asked, query, hits: [] });
  // "lunch" in this room, then in all chats: the room's answer comes late.
  take({ type: "ask", kind: "search", asked: 1, by: "" });
  take({ type: "ask", kind: "search", asked: 2, by: "" });
  take(results(1, "lunch"));
  expect(state.searchHits).toBe(null);
  take(results(2, "lunch"));
  expect(state.searchHits).toEqual({ query: "lunch", hits: [] });
  // Other words: the answer before goes at once, and does not come back.
  take({ type: "ask", kind: "search", asked: 3, by: "" });
  expect(state.searchHits).toBe(null);
  take(results(2, "lunch"));
  expect(state.searchHits).toBe(null);
  // A page made anew forgets the question: nothing is taken for it.
  take(results(3, "pizza"));
  take({ type: "forget", kind: "search", by: "" });
  expect(state.searchHits).toBe(null);
  take(results(3, "pizza"));
  expect(state.searchHits).toBe(null);
  // Two boxes: each one's last question is answered.
  const checked = (asked: number) => ({ type: "checked" as const, asked, text: "x", marks: [] });
  take({ type: "ask", kind: "check", asked: 4, by: "!a\n" });
  take({ type: "ask", kind: "check", asked: 5, by: "!a\n$t" });
  take(checked(4));
  expect(state.checked?.asked).toBe(4);
  take(checked(5));
  expect(state.checked?.asked).toBe(5);
  take({ type: "ask", kind: "check", asked: 6, by: "!a\n" });
  take(checked(4));
  expect(state.checked).toBe(null);
  // The emoji page's question: answered by a pick, not by Rust.
  take({ type: "ask", kind: "emoji", asked: 7, by: "!a\n$t" });
  take({ type: "picked", asked: 1, emoji: "🐝" });
  expect(state.picked).toBe(null);
  take({ type: "picked", asked: 7, emoji: "🦋" });
  expect(state.picked).toEqual({ asked: 7, emoji: "🦋" });
});

test("a room's details sent again after a change are taken for the question that asked", () => {
  const details = sample("room_details");
  let state = { ...afterSnapshot(), ...asking("room_details", details.asked) };
  state = reduce(state, details).state;
  const again = { ...details, details: { ...details.details, name: "Dinner" } };
  expect(reduce(state, again).state.roomDetails?.name).toBe("Dinner");
  // Another room's, sent after a change there, answers nothing asked.
  expect(reduce(state, { ...again, asked: 0 }).state.roomDetails?.name).toBe("Lunch");
});

test("what the screens are done with goes through the reducer too", () => {
  const before = { ...afterSnapshot(), notice: "Saved.", recoveryKey: "EsTc", reveal: "$1" };
  // A notice gone by its time, or pressed; a newer one stays.
  expect(step(before, { type: "notice_gone", text: "Saved." }).state.notice).toBe(null);
  expect(step(before, { type: "notice_gone", text: "older" }).changed).toEqual([]);
  expect(step(before, { type: "say", text: "Saved: a.pdf" }).state.lasting).toBe(null);
  // One that stays (the desktop's engine ended): it is shown beside the
  // passing notices, so that a later one does not take its place, and
  // neither time nor a press ends it.
  const ended = step(before, { type: "say", text: "Engine ended.", stays: true }).state;
  expect([ended.notice, ended.lasting]).toEqual(["Saved.", "Engine ended."]);
  const later = step(ended, { type: "say", text: "Saved: a.pdf" }).state;
  expect([later.notice, later.lasting]).toEqual(["Saved: a.pdf", "Engine ended."]);
  const gone = step(later, { type: "notice_gone", text: "Saved: a.pdf" }).state;
  expect([gone.notice, gone.lasting]).toEqual([null, "Engine ended."]);
  expect(step(gone, { type: "notice_gone", text: "Engine ended." }).state.lasting).toBe("Engine ended.");
  expect(step(before, { type: "key_kept" }).state.recoveryKey).toBe(null);
  // Scrolled to: a message asked to be shown since stays.
  expect(step(before, { type: "revealed", event_id: "$1" }).state.reveal).toBe(null);
  expect(step(before, { type: "revealed", event_id: "$0" }).changed).toEqual([]);
  // Taken back by the box of its conversation: the others' stay.
  const unsent = [
    { room: "!a", thread: null, text: "room", mentions: [] },
    { room: "!a", thread: "$1", text: "thread", mentions: [] },
  ];
  const taken = step({ ...before, unsent }, { type: "taken_back", room: "!a", thread: null });
  expect(taken.state.unsent.map((back) => back.text)).toEqual(["thread"]);
  expect(step({ ...before, unsent }, { type: "taken_back", room: "work/!b", thread: null }).changed).toEqual([]);
});

test("a file not asked for (or asked for in another conversation) is not opened", () => {
  const before = afterSnapshot();
  expect(step(before, sample("media")).effects).toEqual([]);
  // Answered once.
  const once = step({ ...before, ...asking("open_media", 6) }, sample("media"));
  expect(step(once.state, sample("media")).effects).toEqual([]);
});

test("another room opened leaves the last one's pictures, messages and asked file behind; a thread keeps the pictures", () => {
  const before = { ...afterSnapshot(), pictures: { $3: "data:" }, ...asking("open_media", 6), typing: "Amy is writing…" };
  const thread = step(before, { type: "opened", room: "!a", thread: "$1", pinned: false, draft: "half" });
  expect(thread.state.pictures).toEqual({ $3: "data:" });
  expect(thread.state.asked.open_media).toBe(undefined);
  expect(step(thread.state, sample("media")).effects).toEqual([]);
  expect(thread.state.typing).toBe("");
  expect(thread.state.draft).toEqual({ room: "!a", thread: "$1", text: "half" });
  const other = step(before, { type: "opened", room: "work/!b", thread: null, pinned: false, draft: "" });
  expect(other.state.pictures).toEqual({});
  // Nor its messages, until the new one's timeline comes; a room closed
  // has none.
  expect(before.items.length).toBeGreaterThan(0);
  expect(thread.state.items).toEqual([]);
  expect(other.state.items).toEqual([]);
  const closed = step(before, { type: "opened", room: null, thread: null, pinned: false, draft: "" });
  expect(closed.state.items).toEqual([]);
  // The same conversation told again keeps them.
  const same = step(before, { type: "opened", room: before.openRoom, thread: null, pinned: false, draft: "" });
  expect(same.state.items).toBe(before.items);
  // A timeline of the conversation shown before is not taken.
  const late = step(other.state, sample("timeline"));
  expect(late.changed).toEqual([]);
});

test("a timeline told again keeps the messages that did not change, and the list when none did", () => {
  const before = afterSnapshot();
  const told = sample("timeline");
  const first = step({ ...before, items: [], openRoom: told.room, openThread: told.thread ?? null }, told).state;
  expect(first.items.length).toBeGreaterThan(1);
  // The same again, as new objects from JSON: nothing changes.
  const again = step(first, JSON.parse(JSON.stringify(told)));
  expect(again.changed).toEqual([]);
  expect(again.state.items).toBe(first.items);
  // One message read by someone: only its object is new.
  const read = JSON.parse(JSON.stringify(told));
  read.items[0].read_by_line = "Read by Amy";
  const after = step(first, read).state;
  expect(after.items[0]).not.toBe(first.items[0]);
  expect(after.items[0].read_by_line).toBe("Read by Amy");
  for (let i = 1; i < first.items.length; i++) expect(after.items[i]).toBe(first.items[i]);
});

test("a timeline built anew, with other keys and told empty first, changes nothing of the messages shown", () => {
  const before = afterSnapshot();
  const told = JSON.parse(JSON.stringify(sample("timeline")));
  told.items.forEach((m: { key: string }, index: number) => (m.key = `first${index}`));
  const first = step({ ...before, items: [], openRoom: told.room, openThread: told.thread ?? null }, told).state;
  // Told empty while it is built: the messages stay.
  const emptied = step(first, { ...told, items: [] });
  expect(emptied.state.items).toBe(first.items);
  // Every item under a new key, as the SDK gives them then: the same
  // messages, as the objects and under the keys they had.
  const anew = JSON.parse(JSON.stringify(told));
  anew.items.forEach((m: { key: string }, index: number) => (m.key = `anew${index}`));
  const after = step(first, anew);
  expect(after.state.items).toBe(first.items);
  // With one more at the end: only that one is new.
  const more = JSON.parse(JSON.stringify(anew));
  const last = more.items[more.items.length - 1];
  more.items.push({ ...last, key: "anew-more", event_id: "$more", body: "one more" });
  const grown = step(first, more).state;
  expect(grown.items.length).toBe(first.items.length + 1);
  for (let i = 0; i < first.items.length; i++) expect(grown.items[i]).toBe(first.items[i]);
  // The pinned messages can all go.
  const pinned = step({ ...first, openPinned: true }, { ...told, items: [] });
  expect(pinned.state.items).toEqual([]);
});

test("a timeline built anew that gives an old key to another message leaves no two rows under one key", () => {
  // Issue 6 on GitHub: $a was A and is told as C, $b was B and is told
  // as A. Never seen from the SDK; two rows under one key would be one row.
  const before = afterSnapshot();
  const told = JSON.parse(JSON.stringify(sample("timeline")));
  const one = told.items[told.items.length - 1];
  const of = (key: string, event_id: string) => ({ ...one, key, event_id, body: `said in ${event_id}` });
  const open = { ...before, items: [], openRoom: told.room, openThread: told.thread ?? null };
  const first = step(open, { ...told, items: [of("A", "$a"), of("B", "$b")] }).state;
  const after = step(first, { ...told, items: [of("C", "$a"), of("A", "$b")] }).state;
  expect(after.items.map((m) => m.event_id)).toEqual(["$a", "$b"]);
  expect(new Set(after.items.map((m) => m.key)).size).toBe(2);
  // Told the same key twice (which no timeline should): two rows still.
  const twice = step(first, { ...told, items: [of("A", "$a"), of("A", "$b"), of("A", "$c")] }).state;
  expect(new Set(twice.items.map((m) => m.key)).size).toBe(3);
});

test("a message looked for is no longer looked for once another conversation is shown", () => {
  // Issue 4 on GitHub: the target stayed over a room switch.
  const before = { ...afterSnapshot(), openRoom: "!a", openThread: null, openPinned: false, reveal: "$x" };
  const opened = { type: "opened", room: "!a", thread: null, pinned: false, draft: "" } as const;
  // The conversation shown, told again: still looked for.
  expect(step(before, opened).state.reveal).toBe("$x");
  expect(step(before, { ...opened, room: "!b" }).state.reveal).toBe(null);
  expect(step(before, { ...opened, thread: "$root" }).state.reveal).toBe(null);
  expect(step(before, { ...opened, pinned: true }).state.reveal).toBe(null);
  expect(step(before, { ...opened, room: null }).state.reveal).toBe(null);
});

test("the desktop engine's events: a release with what to say, raising the window, and which mothrix runs", () => {
  const release: Event = {
    type: "release",
    version: "0.15.0",
    page: "https://example.org/0.15.0",
    installable: true,
    step: null,
    error: null,
    installed: false,
    say: "mothrix 0.15.0 is out.",
  };
  const after = step(initialState(), release);
  expect(after.state.release).toEqual({
    version: "0.15.0",
    page: "https://example.org/0.15.0",
    installable: true,
    step: null,
    error: null,
    installed: false,
  });
  expect(after.state.notice).toBe("mothrix 0.15.0 is out.");
  expect(step(initialState(), { type: "raise" }).effects).toEqual([{ type: "raise" }]);
  // Which mothrix runs, for the settings' About.
  const about = step(initialState(), { type: "about", version: "0.17.3 (abc1234)", source: "https://example.org/mothrix" });
  expect(about.state.about).toEqual({ version: "0.17.3 (abc1234)", source: "https://example.org/mothrix" });
  expect(about.effects).toEqual([]);
});

test("pictures switched off are no longer shown", () => {
  const before = { ...afterSnapshot(), pictures: { $3: "data:" } };
  const settings = sample("settings");
  const off = { ...settings, prefs: { ...settings.prefs, images: "off" } };
  expect(step(before, off).state.pictures).toEqual({});
  expect(step(before, settings).state.pictures).toEqual({ $3: "data:" });
});

// -- The app, as on the iPhone -------------------------------------------------

async function started() {
  const app = await open("App.tsx", { host: { handlers: { ready: null, act: null } } });
  await app.host.send("event", JSON.stringify(snapshot));
  return app;
}

function unread(texts: string[]) {
  return texts.filter((text) => text.includes("could not read an event"));
}

test("the snapshot shows the open room's conversation", async () => {
  const app = await started();
  await app.waitFor("text:Yes!");
  expect(app.shows("text:Lunch?")).toBe(true);
  expect(unread(app.texts())).toEqual([]);
});

test("every sample event is read by the app", async () => {
  const app = await started();
  for (const event of events) {
    await app.host.send("event", JSON.stringify(event));
    expect(unread(app.texts())).toEqual([]);
  }
});

test("an event the screens do not know is said, not passed over", async () => {
  const app = await started();
  await app.host.send("event", JSON.stringify({ type: "something_new" }));
  await app.waitUntil(() => unread(app.texts()).length > 0);
});

test("every action says where the screens were", async () => {
  const app = await started();
  await app.waitFor("text:Yes!");
  await app.type("text:Message", "hello");
  await app.press("text:↑");
  const sent = app.host
    .posts()
    .filter((post) => post.name === "act")
    .map((post) => JSON.parse(String(post.data)));
  expect(sent.find((action) => action.type === "send")?.in_room).toBe("!a");
});

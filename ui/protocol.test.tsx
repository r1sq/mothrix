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
  type Line,
  type Message,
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
  notice: ["text"],
  settings: ["prefs", "rows", "sections", "section_rows", "account_filter", "unread_only", "theme", "themes", "shortcuts"],
  verify: ["state"],
  recovery_key: ["key"],
  pushers: ["account", "pushers"],
  room_details: ["details", "admin"],
  sign_in: ["busy", "error", "lines"],
  members: ["room", "members"],
  search_results: ["query", "hits"],
  reveal: ["event_id"],
  media: ["event_id", "path"],
  media_kept: ["event_id", "path", "name"],
  not_sent: ["room", "thread", "text"],
  checked: ["asked", "text", "marks"],
  edit_history: ["event_id", "versions"],
  formatted: ["asked", "text", "start", "end"],
  favourites: ["emoji"],
  problems: ["problems"],
  mentions: ["asked", "text", "cursor", "start", "members"],
  forward_targets: ["query", "rooms"],
  release: ["version", "page", "installable", "step", "error", "installed", "say"],
  raise: [],
};

/** The desktop engine's own events: not among mothrix-ffi's samples
 * (crates/mothrix-gui tests their lines). */
const ENGINE_ONLY = ["release", "raise"];

/** What the screens read of the snapshot and of what is inside events:
 * each must be there (Rust may send more). */
const SNAPSHOT: (keyof Snapshot)[] = [
  "accounts", "rooms", "lines", "open_room", "thread", "pinned", "items", "pictures", "avatars",
  "link_previews", "settings", "verify", "sign_in", "problems", "favourites", "emoji", "formats", "draft",
];
const MESSAGE: (keyof Message)[] = [
  "key", "event_id", "sender_id", "sender_name", "sender_color", "ts_ms", "kind", "body", "copy", "code",
  "link", "preview_link", "continues", "voice", "blocks", "caption", "image", "is_own", "edited", "warning",
  "pending", "failed", "pinned", "reactions", "reply", "reply_to", "read_by", "read_by_line", "thread",
  "thread_line", "can",
];
const ROOM: (keyof Room)[] = [
  "id", "account", "name", "topic", "is_dm", "is_space", "is_invite", "favourite", "low_priority", "unread",
  "mentions", "marked_unread", "notify", "space", "latest", "avatar",
];
const ACCOUNT: (keyof Account)[] = ["label", "profile", "user_id", "own_name", "sync", "verified"];
const LINE: (keyof Line)[] = ["row", "label", "indent", "unread", "mentions", "folded", "foldable", "own", "target"];
const SETTINGS: (keyof Settings)[] = ["prefs", "rows", "sections", "section_rows", "account_filter", "unread_only", "theme", "themes", "shortcuts"];
const PREF_ROW: string[] = ["key", "label", "note", "group", "value", "kind"];

const samples = events as unknown as Event[];
const told = snapshot as unknown as Extract<Event, { type: "snapshot" }>;

function hasAll(value: object, keys: string[], what: string) {
  const missing = keys.filter((key) => !(key in value));
  expect(`${what} without ${missing.join(", ")}`).toBe(`${what} without `);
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
function step(state: State, event: Event): { state: State; effects: Effect[]; changed: string[] } {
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
    changed: ["items"],
    check: (after, event) => {
      expect(after.items).toBe(event.items);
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
    changed: [],
    effects: [
      {
        type: "pushers",
        account: 0,
        targets: [{ app: "mothrix", app_id: "de.tmrk.mothrix", device: "iPhone", pushkey: "a1b2c3", this_device: true }],
      },
    ],
  },
  room_details: {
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
  // The classic screens': these ask Rust per @-word.
  members: { changed: [] },
  search_results: {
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
  // The file asked for is shown; one not asked for is not.
  media: { from: { mediaAsked: "$3" }, changed: ["mediaAsked"], effects: [{ type: "show_file", path: "/tmp/photo.jpg" }] },
  media_kept: {
    from: { mediaAsked: "$4" },
    changed: ["mediaAsked"],
    effects: [{ type: "kept_file", path: "/tmp/a1b2c3-invoice.html" }],
  },
  // Its conversation is not on the screen: said, so that the words are
  // not lost unseen (put back into its box: below).
  not_sent: (event) => ({
    changed: ["notice"],
    check: (after) => expect(after.notice).toBe(`Not sent: ${event.text}`),
  }),
  checked: {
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
  formatted: { changed: ["formatted"], check: (after) => expect(after.formatted).toEqual({ asked: 1, text: "say **hello**", start: 6, end: 11 }) },
  favourites: {
    changed: ["favourites"],
    check: (after) => {
      expect(after.favourites[0]).toBe("👍");
      expect(after.favourites).toHaveLength(12);
    },
  },
  problems: {
    changed: ["problems"],
    check: (after) => expect(after.problems).toEqual([{ profile: "old", text: "old: its store could not be opened" }]),
  },
  mentions: {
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
    changed: ["forwardTargets"],
    check: (after) => expect(after.forwardTargets).toEqual({ query: "", rooms: ["!a", "work/!b"] }),
  },
  notify: { changed: [], effects: [{ type: "notify", room: "work/!b", title: "Standup", body: "Amy: Lunch?" }] },
  // The engine's: below.
  release: null,
  raise: null,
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
  expect(thread.state.unsent).toEqual([{ room: "!a", thread: "$1", text: "written in a thread" }]);
  const room = step({ ...before, openRoom: "work/!b" }, sample("not_sent", 1));
  expect(room.state.unsent).toEqual([{ room: "work/!b", thread: null, text: "written in a room" }]);
  // The room's box stays under a thread opened over it.
  const under = step({ ...before, openRoom: "work/!b", openThread: "$t" }, sample("not_sent", 1));
  expect(under.changed).toEqual(["unsent"]);
});

test("a file not asked for (or asked for in another conversation) is not opened", () => {
  const before = afterSnapshot();
  expect(step(before, sample("media")).effects).toEqual([]);
  expect(step({ ...before, mediaAsked: "$9" }, sample("media")).changed).toEqual([]);
});

test("another room opened leaves the last one's pictures and asked file behind; a thread keeps the pictures", () => {
  const before = { ...afterSnapshot(), pictures: { $3: "data:" }, mediaAsked: "$3", typing: "Amy is writing…" };
  const thread = step(before, { type: "opened", room: "!a", thread: "$1", pinned: false, draft: "half" });
  expect(thread.state.pictures).toEqual({ $3: "data:" });
  expect(thread.state.mediaAsked).toBe(null);
  expect(thread.state.typing).toBe("");
  expect(thread.state.draft).toEqual({ room: "!a", thread: "$1", text: "half" });
  const other = step(before, { type: "opened", room: "work/!b", thread: null, pinned: false, draft: "" });
  expect(other.state.pictures).toEqual({});
  // A timeline of the conversation shown before is not taken.
  const late = step(other.state, sample("timeline"));
  expect(late.changed).toEqual([]);
});

test("the desktop engine's events: a release with what to say, and raising the window", () => {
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

// SPDX-License-Identifier: MPL-2.0
//
// The screens' side of mothrix: Rust's events come in as JSON strings,
// what the user does goes out as actions. On the iPhone through the Swift
// host (`host.on("event")`, `host.post("act")`); on the desktop through
// mothrix-engine, a child process (desktop/App.tsx sets that `Transport`).
// All decisions are Rust's (mothrix-ffi's `view.rs`); this only keeps what
// the events say, as signals.

import { batch, host, signal } from "nsh";

// -- What Rust sends ---------------------------------------------------------

export interface Account {
  label: string;
  profile: string;
  user_id: string;
  own_name: string | null;
  sync: string | { Error: string };
  verified: boolean | null;
}

export interface Room {
  id: string;
  account: number;
  name: string;
  topic: string;
  is_dm: boolean;
  is_space: boolean;
  is_invite: boolean;
  favourite: boolean;
  low_priority: boolean;
  unread: number;
  mentions: number;
  marked_unread: boolean;
  notify: string;
  space: string;
  /** The newest message. */
  latest: { sender: string; own: boolean; text: string; ts_ms: number } | null;
  /** The room's picture (`mxc://`); its `data:` address comes as `avatars`. */
  avatar?: string | null;
}

export type Row =
  | { type: "account"; index: number }
  | { type: "header"; title: string }
  | { type: "folded"; title: string; rooms: number; unread: number; mentions: number }
  | { type: "room"; index: number };

export interface Line {
  row: Row;
  label: string;
  indent: boolean;
  unread: number;
  mentions: number;
  folded: boolean;
  /** A header that folds: none does in the unread view. */
  foldable: boolean;
  /** A room in an own section, which keeps an order of its rooms. */
  own: boolean;
  target: { type: "fold"; key: string } | { type: "room"; key: string };
}

export interface Run {
  text: string;
  styles: string[];
  link: string | null;
}

export type Block =
  | { type: "text"; runs: Run[] }
  | { type: "code"; content: string; language: string };

export interface Reaction {
  key: string;
  count: number;
  mine: boolean;
  senders: string[];
}

export interface PollAnswer {
  id: string;
  text: string;
  /** Who voted for it (only ourselves while results are hidden). */
  voters: string[];
  self_voted: boolean;
  is_winner: boolean;
}

export interface Poll {
  question: string;
  max_selections: number;
  is_ended: boolean;
  results_visible: boolean;
  voter_count: number;
  answers: PollAnswer[];
}

export type Kind =
  | "Text"
  | "Emote"
  | "Notice"
  | "Media"
  | "State"
  | "Redacted"
  | "Undecryptable"
  | "DateDivider"
  | "ReadMarker"
  | { Poll: Poll };

export interface Message {
  key: string;
  event_id: string;
  sender_id: string;
  sender_name: string;
  sender_color: string;
  ts_ms: number;
  kind: Kind;
  body: string;
  /** What Copy takes: the text as Rust made it fit for a clipboard. */
  copy: string;
  /** What Copy code takes: its code blocks; empty where it has none. */
  code: string;
  /** What Open link opens (Rust's `message::link`; a mail address too). */
  link: string | null;
  /** The link whose preview is shown under it, and asked for. */
  preview_link: string | null;
  /** It goes on under the name above it: sender and time are not shown again. */
  continues: boolean;
  /** A voice message. */
  voice: boolean;
  blocks: Block[];
  caption: string;
  image: boolean;
  is_own: boolean;
  edited: boolean;
  /** Why it is not to be trusted like the room's others ("not encrypted"); empty where nothing is wrong. */
  warning?: string;
  pending: boolean;
  failed: boolean;
  pinned: boolean;
  reactions: Reaction[];
  reply: [string, string] | null;
  reply_to: string;
  read_by: string[];
  thread: [number, [string, string] | null] | null;
  can: Record<string, boolean>;
  /** Its picture, once Rust sent it (set here, not by Rust). */
  picture?: string;
}

export interface Palette {
  name: string;
  background: string;
  fg: string;
  dim: string;
  accent: string;
  border: string;
  error: string;
  success: string;
  mention: string;
  unread: string;
  selection_bg: string;
  selection_fg: string;
  senders: string[];
}

export interface Settings {
  prefs: Record<string, unknown> & {
    unread_pinned: boolean;
    unread_sections: string[];
    /** Beside a room in the list: "pictures", "initials" or "off". */
    avatars?: "pictures" | "initials" | "off";
    spellcheck?: boolean;
    languagetool_url?: string;
    /** Messages longer than this many lines are folded; 0: none. Always
     * there: Rust sends every preference, with its default. */
    long_messages: number;
  };
  sections: string[];
  account_filter: number | null;
  unread_only: boolean;
  theme: Palette;
  themes: string[];
  /** The desktop's shortcuts, with the keys `[keys]` gives them. */
  shortcuts?: Shortcut[];
}

export interface Shortcut {
  /** Its name in the config's `[keys]`. */
  name: string;
  does: string;
  /** "alt+s", "ctrl+k", "f2"; none where the config took them. */
  keys: string[];
}

export interface SearchHit {
  room_id: string;
  room_name: string;
  event_id: string;
  sender: string;
  text: string;
  ts_ms: number;
}

export interface RoomMember {
  user_id: string;
  name: string;
  /** "admin", "moderator" or "". */
  role: string;
  invited: boolean;
}

/** A value a row of a room's settings may take. */
export interface Choice {
  value: string;
  label: string;
  /** The value the row has now: choosing it changes nothing. */
  current: boolean;
  /** What setting it would mean, where its words do not say. */
  warning: string | null;
  /** Ask once more before setting it: it cannot be undone. */
  ask: boolean;
}

/** A row of a room's settings: what it is, and what it may become (none
 * where it may not be changed). Rust decides (room_settings.rs). */
export interface SettingsRow {
  key: string;
  label: string;
  value: string;
  choices: Choice[];
  /** Said of the row as a whole: why it may not be changed (where that
   * is not the role), or what any change of it means. */
  note: string | null;
}

export interface RoleChoice {
  level: number;
  label: string;
  /** Why it cannot be taken back, where it cannot. */
  warning: string | null;
}

/** A member's role, and what we may make them (none: we may not). */
export interface MemberRole {
  user_id: string;
  role: string;
  roles: RoleChoice[];
}

/** What may be done in a room beyond talking. */
export interface Admin {
  settings: SettingsRow[];
  roles: MemberRole[];
  /** Who is banned, to let back in. */
  banned: RoomMember[];
}

export interface RoomDetails {
  room_id: string;
  name: string;
  topic: string;
  alias: string;
  encrypted: boolean;
  members: RoomMember[];
  can_invite: boolean;
  can_kick: boolean;
  can_ban: boolean;
  can_rename: boolean;
  can_set_topic: boolean;
  can_set_avatar: boolean;
}

/** An account that is on this phone but did not start. */
export interface Problem {
  profile: string;
  text: string;
}

/** Someone in the open room, for @-mentions. */
export interface Member {
  user_id: string;
  name: string;
}

/** A format of the message box's menu (Rust's `format::Format`). */
export interface FormatEntry {
  format: string;
  label: string;
  /** What it looks like as Markdown. */
  example: string;
}

/** A version of an edited message: the first as sent, then each edit. */
export interface Version {
  ts_ms: number;
  body: string;
}

/** Something marked in the message box (Rust's `view::Mark`). */
export interface PushTarget {
  app_id: string;
  pushkey: string;
  app: string;
  device: string;
  this_device: boolean;
}

export interface Mark {
  /** Where it is (UTF-16 units). */
  start: number;
  end: number;
  word: string;
  /** What LanguageTool says is wrong; null for a misspelled word. */
  message: string | null;
  suggestions: string[];
  /** A misspelled word: it can be ignored for good. */
  spelling: boolean;
}

/** The message box's text after a format, and what is selected then
 * (UTF-16 units). */
export interface Formatted {
  text: string;
  start: number;
  end: number;
}

export interface EmojiGroup {
  title: string;
  /** The emoji and the words it is found by. */
  emoji: [string, string][];
}

/** Emoji verification as Rust tells it. */
export type Verify =
  | { Incoming: { device: string } }
  | "Waiting"
  | { Emojis: [string, string][] }
  | "Confirming"
  | "Done"
  | { Failed: string };

export interface SignIn {
  busy: boolean;
  error: string | null;
  lines: string[];
}

// -- What the screens show ---------------------------------------------------

export const started = signal(false);
/** Counts what Rust opened (a room, a thread, back to the room): a new
 * conversation starts at its newest message. */
export const opened = signal(0);
export const accounts = signal<Account[]>([]);
export const rooms = signal<Room[]>([]);
export const lines = signal<Line[]>([]);
export const openRoom = signal<string | null>(null);
export const openThread = signal<string | null>(null);
/** The thread shown is the room's pinned messages: nothing is written there. */
export const openPinned = signal(false);
export const items = signal<Message[]>([]);
/** Pictures by event id, as `data:` URLs. */
export const pictures = signal<Record<string, string>>({});
/** The rooms' pictures by room key, as `data:` addresses. */
export const avatars = signal<Record<string, string>>({});
export const typing = signal<string[]>([]);
export const settings = signal<Settings | null>(null);
export const signIn = signal<SignIn>({ busy: false, error: null, lines: [] });
export const favourites = signal<string[]>([]);
export const notice = signal<string | null>(null);

/** A newer release of the desktop GUI, from its engine (only there):
 * crates/mothrix-gui/src/updates.rs. */
export interface Release {
  version: string;
  page: string;
  /** This build can install it itself. */
  installable: boolean;
  /** What installing does now, in words. */
  step: string | null;
  error: string | null;
  /** Installed: it runs from the next start. */
  installed: boolean;
}
export const release = signal<Release | null>(null);

/** Install the newest release (the desktop GUI's engine does it). */
export function installRelease() {
  act("update", {});
}
export const searchHits = signal<{ query: string; hits: SearchHit[] } | null>(null);
export const roomDetails = signal<RoomDetails | null>(null);
/** What may be changed of the room in `roomDetails`. */
export const roomAdmin = signal<Admin | null>(null);
/** The message whose file was asked for (`openMedia`), until it came. */
let mediaAsked: string | null = null;

/** Fetch a message's file and open it. */
export function openMedia(eventId: string): void {
  mediaAsked = eventId;
  act("open_media", { event_id: eventId });
}
/** A new recovery key, shown until the user says it is kept. */
export const recoveryKey = signal<string | null>(null);
/** Who waits for an account's push targets (`askPushers`). */
let pushersAsked: { account: number; told: (targets: PushTarget[]) => void }[] = [];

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
/** A message to scroll to (a search hit, a reply's original). */
export const reveal = signal<string | null>(null);
/** A message that came back unsent, and where it was written. */
export interface Unsent {
  room: string;
  thread: string | null;
  text: string;
}
/** The messages that came back unsent, each until the message box of its
 * conversation took its text. */
export const unsent = signal<Unsent[]>([]);
export const problems = signal<Problem[]>([]);
/** The open room's members. */
export const members = signal<Member[]>([]);
/** Who the @-word at the message box's cursor may be for, as Rust
 * answered `mention` for that text and cursor: a pick replaces `start`
 * (its `@`) to `cursor` (UTF-16 units). */
export interface Mentions {
  text: string;
  cursor: number;
  start: number;
  members: Member[];
}
export const mentions = signal<Mentions | null>(null);
/** The rooms to forward to (their keys, in Rust's order), as answered for `query`. */
export const forwardTargets = signal<{ query: string; rooms: string[] } | null>(null);
/** Link previews by address: (title, description). */
export const linkPreviews = signal<Record<string, [string, string]>>({});
export const emojiGroups = signal<EmojiGroup[]>([]);
/** The message box's formats, in the menu's order. */
export const formats = signal<FormatEntry[]>([]);
/** The versions of the message whose edits were asked for last. */
export const editHistory = signal<{ event_id: string; versions: Version[] } | null>(null);
/** What is marked in the text last checked. */
export const checked = signal<{ text: string; marks: Mark[] } | null>(null);
/** The answer to the last `format`: the message box that asked takes it. */
export const formatted = signal<Formatted | null>(null);
export const verify = signal<Verify | null>(null);

export function room(key: string | null): Room | undefined {
  return key ? rooms().find((room) => room.id === key) : undefined;
}

type Event = { type: string; [field: string]: any };

function handle(event: Event) {
  switch (event.type) {
    case "snapshot": {
      const s = event.snapshot;
      batch(() => {
        started.set(true);
        accounts.set(s.accounts);
        rooms.set(s.rooms);
        lines.set(s.lines);
        openRoom.set(s.open_room);
        openThread.set(s.thread);
        openPinned.set(!!s.pinned);
        items.set(s.items);
        pictures.set(s.pictures ?? {});
        avatars.set(s.avatars ?? {});
        settings.set(s.settings);
        signIn.set(s.sign_in);
        favourites.set(s.favourites);
        problems.set(s.problems ?? []);
        members.set(s.members ?? []);
        linkPreviews.set(s.link_previews ?? {});
        emojiGroups.set(s.emoji ?? []);
        formats.set(s.formats ?? []);
        verify.set(s.verify ?? null);
        // Kept on disk by Rust; from here on this app holds them, newer.
        for (const [key, text] of Object.entries((s.drafts ?? {}) as Record<string, string>)) {
          if (!(key in drafts)) drafts[key] = text;
        }
      });
      break;
    }
    case "accounts":
      accounts.set(event.accounts);
      break;
    case "rooms":
      rooms.set(event.rooms);
      break;
    case "sidebar":
      lines.set(event.lines);
      break;
    case "opened":
      batch(() => {
        // Another room: what was known of the last one goes (who can be
        // mentioned, its pictures), as it does in Rust.
        if (event.room !== openRoom()) {
          members.set([]);
          pictures.set({});
        }
        // A file asked for in the conversation shown before would open
        // over this one.
        if (event.room !== openRoom() || event.thread !== openThread()) mediaAsked = null;
        openRoom.set(event.room);
        openThread.set(event.thread);
        openPinned.set(!!event.pinned);
        typing.set([]);
        opened.update((count) => count + 1);
      });
      break;
    case "timeline":
      if (event.room === openRoom() && (event.thread ?? null) === openThread()) {
        items.set(event.items);
      }
      break;
    case "avatar":
      // A room's picture, or under a user id an account's own; empty: none.
      avatars.update((all) => {
        const next = { ...all };
        if (event.url) next[event.room] = event.url;
        else delete next[event.room];
        return next;
      });
      break;
    case "picture":
      pictures.update((all) => ({ ...all, [event.event_id]: event.url }));
      break;
    case "typing":
      if (event.room === openRoom()) typing.set(event.names);
      break;
    case "settings": {
      const { type: _, ...rest } = event;
      settings.set(rest as Settings);
      // Pictures switched off: the ones loaded are not shown any more.
      if (event.prefs?.images === "off") pictures.set({});
      break;
    }
    case "sign_in": {
      const { type: _, ...rest } = event;
      signIn.set(rest as SignIn);
      break;
    }
    case "favourites":
      favourites.set(event.emoji);
      break;
    case "edit_history":
      editHistory.set({ event_id: event.event_id, versions: event.versions });
      break;
    case "checked":
      checked.set({ text: event.text, marks: event.marks });
      break;
    case "formatted":
      formatted.set({ text: event.text, start: event.start, end: event.end });
      break;
    case "notice":
      notice.set(event.text);
      break;
    case "release": {
      const { type: _, ...rest } = event;
      const before = release();
      release.set(rest as Release);
      if (!before) notice.set(`mothrix-gui ${event.version} is out: Settings, Update.`);
      else if (event.installed && !before.installed)
        notice.set(`mothrix-gui ${event.version} is installed: it runs from the next start.`);
      else if (event.error && event.error !== before.error) notice.set(`Not updated: ${event.error}`);
      break;
    }
    case "not_sent": {
      // Back into the message box it was written in, if that conversation
      // is on the screen (the room's box stays under an open thread);
      // else it is said, so that the words are not lost unseen.
      const thread: string | null = event.thread ?? null;
      if (event.room === openRoom() && (thread === null || thread === openThread())) {
        unsent.update((all) => [...all, { room: event.room, thread, text: event.text }]);
      } else {
        notice.set(`Not sent: ${event.text}`);
      }
      break;
    }
    case "search_results":
      searchHits.set({ query: event.query, hits: event.hits });
      break;
    case "room_details":
      roomDetails.set(event.details);
      roomAdmin.set(event.admin ?? null);
      break;
    case "recovery_key":
      recoveryKey.set(event.key);
      break;
    case "pushers": {
      const answered = pushersAsked.filter((waiting) => waiting.account === event.account);
      pushersAsked = pushersAsked.filter((waiting) => waiting.account !== event.account);
      for (const waiting of answered) waiting.told(event.pushers);
      break;
    }
    case "reveal":
      reveal.set(event.event_id);
      break;
    case "problems":
      problems.set(event.problems);
      break;
    case "members":
      if (event.room === openRoom()) members.set(event.members);
      break;
    case "mentions":
      mentions.set({ text: event.text, cursor: event.cursor, start: event.start, members: event.members });
      break;
    case "forward_targets":
      forwardTargets.set({ query: event.query, rooms: event.rooms });
      break;
    case "link_preview":
      linkPreviews.update((all) => ({ ...all, [event.url]: [event.title, event.description] }));
      break;
    case "verify":
      verify.set(event.state ?? null);
      break;
    case "notify":
      transport.notify?.(event.room, event.title, event.body);
      break;
    case "raise":
      transport.raise?.();
      break;
    case "media":
      // The file the user asked to open is there. The iPhone shows it
      // (Quick Look); on the desktop Rust opened it itself.
      if (mediaAsked === event.event_id) {
        mediaAsked = null;
        if (!onDesktop()) void host.call("openFile", event.path).catch(() => {});
      }
      break;
    case "media_kept":
      if (mediaAsked === event.event_id) mediaAsked = null;
      // Saved, not opened (a kind iOS does not show): the share sheet; on
      // the desktop, where it is.
      if (onDesktop()) notice.set(`Saved: ${event.path}`);
      else void host.call("share", event.path).catch(() => {});
      break;
    default:
      // Not shown on these screens yet.
      break;
  }
}

// -- How it reaches Rust ------------------------------------------------------

/** How actions reach Rust and its events come back. */
export interface Transport {
  /** Where it runs: what the platform can do differs (a camera, the classic screens). */
  platform: "ios" | "desktop";
  /** One action, as JSON. */
  send(json: string): void;
  /** Calls `handle` with each event, as JSON; then asks for everything (a snapshot). */
  start(handle: (json: string) => void): void;
  /** A room has news to notify (Rust decided: not the one being read),
   * and what to say of it. The iPhone's push does it there, and on Linux
   * the engine. */
  notify?(room: string, title: string, body: string): void;
  /** Bring the window to the front (a notification of the engine's was clicked). */
  raise?(): void;
}

/** The iPhone's: the Swift host (ios/App/NshHost.swift). */
const swiftHost: Transport = {
  platform: "ios",
  send: (json) => host.post("act", json),
  start(handle) {
    host.on<string>("event", handle);
    // The host answers with a fresh snapshot.
    host.post("ready");
  },
};

let transport: Transport = swiftHost;

/** Use another transport than the Swift host's (before `start`). */
export function useTransport(other: Transport) {
  transport = other;
}

/** Running on the desktop (no camera, no voice messages, no classic screens). */
export function onDesktop(): boolean {
  return transport.platform === "desktop";
}

/** A file or picture to send into the open room. */
export function pickToSend(what: "photo" | "file") {
  if (onDesktop()) act("pick", { what });
  else void host.call(what === "photo" ? "pickPhoto" : "pickFile").catch(() => {});
}

/** A new picture for a room, or for the account. */
export function pickAvatar(target: { room: string } | { account: number }) {
  if (onDesktop()) act("pick", { what: "avatar", ...target });
  else void host.call("pickAvatar", target).catch(() => {});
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

/** The message box's unsent text by conversation: what was typed last,
 * so that a box made again (the app back from the background, the page
 * drawn anew) starts with it. Rust keeps it on disk. */
const drafts: Record<string, string> = {};
const draftTimers: Record<string, ReturnType<typeof setTimeout>> = {};

function draftKey(room: string, thread: string | null | undefined): string {
  return thread ? `${room}|${thread}` : room;
}

/** What was written in `room` (and `thread`) and not sent. */
export function draftOf(room: string, thread: string | null): string {
  return drafts[draftKey(room, thread)] ?? "";
}

/** The box's text now: Rust is told once typing pauses, at once when it
 * is emptied (sent). */
export function keepDraft(room: string, thread: string | null, text: string) {
  const key = draftKey(room, thread);
  if ((drafts[key] ?? "") === text) return;
  drafts[key] = text;
  if (draftTimers[key]) clearTimeout(draftTimers[key]);
  const tell = () => {
    delete draftTimers[key];
    act("draft", { text }, { room, thread });
  };
  if (text) draftTimers[key] = setTimeout(tell, 500);
  else tell();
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
  transport.send(JSON.stringify(action));
}

export function start() {
  transport.start((json) => {
    try {
      handle(JSON.parse(json));
    } catch (error) {
      notice.set(`could not read an event: ${error}`);
    }
  });
}

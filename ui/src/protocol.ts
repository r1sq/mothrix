// SPDX-License-Identifier: MPL-2.0
//
// What Rust tells the screens (mothrix-ffi's `view.rs`, and the desktop
// engine's own lines), as types, and what each event does to what the
// screens know: `reduce`, a plain function of the state and an event. The
// screens' own doings go the same way (`Local`): a question asked, a
// notice gone, a recovery key kept. No transport, no platform, no
// signals here: `bridge.ts` keeps the state as signals and carries out
// the effects through the platform (`platform.ts`); `protocol.test.tsx`
// feeds it the samples Rust writes.
//
// What the screens ask Rust and get answered by an event of its own
// (search, a room's details, …: `Asking`) carries a number of its own
// (`asked`, from `bridge.ask`), which the answer brings back. Only the
// answer to the last question of each kind is taken (`answers`); a new
// question clears the answer to the one before.

// -- What Rust sends ---------------------------------------------------------

export interface Account {
  label: string;
  profile: string;
  user_id: string;
  own_name: string | null;
  sync: string | { Error: string };
  verified: boolean | null;
  /** IServ mode: only what IServ's messenger has (features.rs). */
  iserv: boolean;
  /** What its server offers, as Rust decides it (less in IServ mode). */
  features: Features;
  /** What it counts for on the iPhone's icon, as Rust decides it (the
   * Swift side shows the sum; the screens do not read it). */
  badge: number;
}

/** What an account's server offers (features.rs). */
export interface Features {
  spaces: boolean;
  new_threads: boolean;
  room_notify: boolean;
  new_chats: boolean;
  encryption: boolean;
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
  /** The newest message in one line, who wrote it in front ("You: …",
   * "Amy: …"; the words alone in a direct chat), as every front end says
   * it (Rust's `RoomEntry::latest_line`); null where there is none. */
  latest_line: string | null;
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
  /** A pass through its unread chats can be begun from it: an account's
   * line, or the header of an own section (its `row`'s title). */
  catch_up: boolean;
  target: { type: "fold"; key: string } | { type: "room"; key: string };
}

/** The pass through the unread chats of one account or own section, as
 * Rust tells it (core's `catch_up::Progress`): while it runs, how far it
 * is (`line`: "School: 3 of 12") and the chat going on leads to (none:
 * going on ends it); once it is through (`running` false), the second
 * pass it offers over the `again` chats that became unread meanwhile. */
export interface CatchUp {
  label: string;
  running: boolean;
  at: number;
  total: number;
  next: string | null;
  next_name: string;
  line: string;
  again: number;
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

/** What can be done to a message (Rust's `message::Offered`). */
export interface Offered {
  reply: boolean;
  react: boolean;
  edit: boolean;
  delete: boolean;
  /** It is a picture or file to open. */
  open_media: boolean;
  /** Its text has a link to open (`link`). */
  open_link: boolean;
  copy: boolean;
  /** Part of its text can be selected to copy. */
  select: boolean;
  /** Its text has a code block to copy alone (`code`). */
  copy_code: boolean;
  pin: boolean;
  forward: boolean;
  /** Its thread can be opened (not from inside a thread). */
  thread: boolean;
  /** It is a poll that still runs: it can be voted in. */
  vote: boolean;
  /** It is a poll of one's own that still runs. */
  end_poll: boolean;
  /** It was edited: its versions can be shown. */
  history: boolean;
  /** It has reactions: who gave each can be shown. */
  reactions: boolean;
  /** It replies to a message (`reply_to`), which can be gone to. */
  quoted: boolean;
  /** One can be reminded of it (the server knows it by an id). */
  remind: boolean;
}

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
  /** Its text as it goes into the message box to be edited: "/me " in
   * front of an emote, a slash doubled (Rust's `as_typed`). */
  as_typed: string;
  /** Whom that text mentions: sent back with the edit, they stay mentioned. */
  mentions: Member[];
  /** What Copy code takes: its code blocks; empty where it has none. */
  code: string;
  /** What Open link opens (Rust's `message::link`; a mail address too). */
  link: string | null;
  /** The link whose preview is shown under it, and asked for; null where
   * the preferences want no previews (Rust decides). */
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
  /** The line under it that says who read it, in Rust's words and as the
   * preferences want it ("✓ read by Amy, Ben"); null where none is shown. */
  read_by_line: string | null;
  thread: [number, [string, string] | null] | null;
  /** Under a message that a thread started at, in Rust's words: how many
   * replies ("3 replies"), and the newest with who wrote it ("Ben: me
   * too"; empty where it is not known). */
  thread_line: [string, string] | null;
  /** The line that stands where its words are not there, with who wrote
   * it ("Ben: message deleted", or that it cannot be decrypted yet), in
   * the terminal's words (Rust's `message::stand_in_line`); null for any
   * other message. */
  stand_in: string | null;
  /** What can be done to it (Rust's `message::offered`): each a menu entry,
   * but `vote`, which the poll's answers are. */
  can: Offered;
  /** Its picture, once Rust sent it (set by the conversation, not by Rust). */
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
  /** The preferences as rows of this front end, in Rust's words
   * (pref_rows.rs). A change is `set_pref` with the row's key. */
  rows: PrefRow[];
  /** The own sections as rows to change them by (sections.rs), and by
   * their names to move a room into from its menu. */
  section_rows: SectionRow[];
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
  /** The same as they are shown: "Alt+S", "Ctrl+K", "F2". */
  labels: string[];
}

/** A value a preference's choice row may take. */
export interface PrefChoice {
  /** What `set_pref` sends. */
  value: string | number | boolean;
  label: string;
  current: boolean;
}

/** One preference as a row: what it is, what to know before changing it
 * (`note`), what it is now in words (`value`), and what it may become by
 * its `kind`. Rust decides (pref_rows.rs); the screens draw it. */
export type PrefRow = {
  key: string;
  label: string;
  note: string | null;
  /** The heading it goes under. */
  group: string;
  value: string;
} & (
  | { kind: "switch"; on: boolean }
  | { kind: "choice"; choices: PrefChoice[] }
  | { kind: "number"; number: number; step: number; least: number; most: number }
  /** Typed: the field starts with `text` (empty for a secret); the typed
   * text goes to Rust as it is, a list's too. */
  | { kind: "text"; text: string; placeholder: string; secret: boolean; list: boolean }
);

/** One own section as a row: `unread` says whether the unread view lists
 * it (picked itself, with its parent, or not); `up` and `down` whether it
 * moves among its siblings. Renaming and removing are always offered. */
export interface SectionRow {
  /** Its whole name ("Parent/Name"), which a change names. */
  name: string;
  label: string;
  depth: number;
  unread: "picked" | "inherited" | "no";
  up: boolean;
  down: boolean;
  rooms: number;
}

/** A draft in the list of them (Rust's `DraftRow`): where it was
 * written, and what. `account` is the room's account's label where there
 * are several, else empty; `place` says where in the room in words
 * ("in a thread"), empty for the room's own conversation; `shown`: it is
 * the draft of the conversation open now. */
export interface Draft {
  room: string;
  thread: string | null;
  place: string;
  account: string;
  room_name: string;
  is_dm: boolean;
  text: string;
  shown: boolean;
}

/** A time a reminder is offered for (Rust's `reminders::Choice`): what
 * to send to take it (`key`), what it is called ("Tomorrow morning") and
 * the time it means now, in Rust's words ("tomorrow 9:00"). */
export interface ReminderChoice {
  key: string;
  label: string;
  when: string;
  due: number;
}

/** What Rust reads a typed time as (core's `reminders::typed`): the
 * `text` it was asked about, `when` the time in its words ("Thu 24 Dec,
 * 15:30") or `why` the sentence that says why it is none. Both are empty
 * for no text. The screens read no date themselves. */
export interface TypedTime {
  text: string;
  when: string;
  why: string;
}

/** A reminder in the list of them (Rust's `ReminderRow`, the terminal's
 * `/reminders`): which message (`room`, `event_id`, the `thread` it was
 * shown in) and, looked up by Rust now, where and when. `account` is the
 * room's account's label where there are several; `room_name` is empty
 * where the room is not listed; `place` says "in a thread" or nothing;
 * `when` says when it is due ("due since 14:00", "tomorrow 9:00"), and
 * `due` that its time has come. `gone` says why its message cannot be
 * gone to (empty where it can): such a one is only dismissed. `text` is
 * the message's words where Rust has them loaded, else empty. */
export interface Reminder {
  room: string;
  thread: string | null;
  event_id: string;
  account: string;
  room_name: string;
  is_dm: boolean;
  place: string;
  when: string;
  due: boolean;
  gone: string;
  text: string;
}

/** An open poll this account has not voted in (Rust's `OpenPoll`, the
 * terminal's `/polls`): where it was asked and what, never who voted or
 * how many. `account` is the room's account's label where there are
 * several, else empty; `event_id` is the poll's message, which
 * `show_hit` opens its room at. */
export interface OpenPoll {
  room_id: string;
  room_name: string;
  account: string;
  event_id: string;
  ts_ms: number;
  question: string;
  answers: string[];
}

/** The answer to `open_polls`: the polls, newest first; `waiting` while
 * an account has not answered; Rust's line about what the list is of
 * (`scope`: only what this device has loaded) and what to say where it
 * lists nothing (`empty`). */
export interface OpenPolls {
  polls: OpenPoll[];
  waiting: boolean;
  scope: string;
  empty: string;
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

/** What may be done to a person of a room's info. Rust decides
 * (member.rs: ourselves, levels, bans). */
export type MemberAct = "message" | "verify" | "role" | "remove" | "ban" | "let_back";

/** What is asked before something is done to a person, in words. */
export interface Question {
  title: string;
  detail: string | null;
  /** The answer that does it. */
  yes: string;
}

/** What may be done to one person (ourselves, the invited and the banned
 * too): their role and what we may make them (none: we may not), the rest
 * of what is offered, and what to ask before it (only what Rust names). */
export interface MemberOffers {
  user_id: string;
  /** Their role as the list of members shows it beside them, as the
   * terminal does: "" for a plain member. */
  listed: string;
  /** Their role among the choices: "member" too. */
  role: string;
  roles: RoleChoice[];
  can: Record<MemberAct, boolean>;
  ask: Partial<Record<MemberAct, Question>>;
}

/** What may be done in a room beyond talking. */
export interface Admin {
  settings: SettingsRow[];
  members: MemberOffers[];
  /** Who is banned and may be let back in by us. */
  banned: RoomMember[];
  /** What the server of the room's account offers (Rust's
   * `room_features`, by the room's key): whether its info speaks of
   * encryption and offers its notification setting. */
  features: Features;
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
  /** Whether "Remove" is offered: not while the config file cannot be
   * read, which every account needs to start. */
  removable: boolean;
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

/** A release in the changelog (CHANGELOG.md, built into Rust), newest
 * first; `running`: it is this program's version. */
export interface ChangelogRelease {
  version: string;
  running: boolean;
  lines: ChangelogLine[];
}

/** A heading, a paragraph or an item of a list (`depth` 1: under another). */
export type ChangelogLine =
  | { type: "heading"; runs: Run[] }
  | { type: "text"; runs: Run[] }
  | { type: "item"; depth: number; runs: Run[] };

/** A version of an edited message: the first as sent, then each edit. */
export interface Version {
  ts_ms: number;
  body: string;
}

/** Where the homeserver sends an account's push notifications. */
export interface PushTarget {
  app_id: string;
  pushkey: string;
  app: string;
  device: string;
  /** What it is called: its device's name, else its app id (Rust's words). */
  name: string;
  this_device: boolean;
}

/** Something marked in the message box (Rust's `view::Mark`). */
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
 * (UTF-16 units). `asked`: the number the box asked with (`format`). */
export interface Formatted {
  asked: number;
  text: string;
  start: number;
  end: number;
}

/** What is marked in the message box's `text`, answering the `check`
 * asked with `asked` (told again as LanguageTool answers later). */
export interface Checked {
  asked: number;
  text: string;
  marks: Mark[];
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

/** A newer release of the desktop GUI, from its engine (only there):
 * crates/mothrix-gui/src/updates.rs, over core's watcher, which decides
 * what is told once; its event carries what to say now (`say`). */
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

/** Which mothrix this is ("0.2.0", with the commit for a build that is
 * not the release; the iPhone's adds its build number), and where its
 * source is: the iPhone's host answers it, the desktop's engine tells it
 * (`about`). */
export interface About {
  version: string;
  source: string;
}

/** Everything there is to show, at the start and when asked again. */
export interface Snapshot {
  accounts: Account[];
  rooms: Room[];
  lines: Line[];
  open_room: string | null;
  thread: string | null;
  pinned: boolean;
  next_unread: string | null;
  catch_up: CatchUp | null;
  items: Message[];
  pictures: Record<string, string>;
  avatars: Record<string, string>;
  link_previews: Record<string, [string, string]>;
  settings: Settings;
  verify: Verify | null;
  sign_in: SignIn;
  problems: Problem[];
  favourites: string[];
  emoji: EmojiGroup[];
  formats: FormatEntry[];
  draft: string;
  /** How many reminders are due (as `reminders_due` tells it). */
  reminders_due: number;
}

/** Every event, by its `type` (Rust's `view::Event`, and the desktop
 * engine's `release`, `raise` and `about`). */
export type Event =
  | { type: "snapshot"; snapshot: Snapshot }
  | { type: "notify"; room: string; title: string; body: string }
  | { type: "accounts"; accounts: Account[] }
  | { type: "rooms"; rooms: Room[] }
  | { type: "sidebar"; lines: Line[] }
  | { type: "opened"; room: string | null; thread: string | null; pinned: boolean; draft: string }
  | { type: "timeline"; room: string; thread: string | null; items: Message[] }
  | { type: "picture"; event_id: string; url: string }
  | { type: "avatar"; room: string; url: string }
  | { type: "link_preview"; url: string; title: string; description: string }
  // Who is writing, as the conversation says it ("" when nobody is).
  | { type: "typing"; room: string; line: string }
  // The next chat with something unread after the open one, by its key.
  | { type: "next_unread"; room: string | null }
  // The pass through unread chats that runs or offers a second one.
  | { type: "catch_up"; pass: CatchUp | null }
  | { type: "notice"; text: string }
  | ({ type: "settings" } & Settings)
  | { type: "verify"; state: Verify | null }
  | { type: "recovery_key"; key: string }
  | { type: "pushers"; asked: number; account: number; pushers: PushTarget[] }
  | { type: "room_details"; asked: number; details: RoomDetails; admin: Admin }
  | ({ type: "sign_in" } & SignIn)
  | { type: "search_results"; asked: number; query: string; hits: SearchHit[] }
  | { type: "reveal"; event_id: string }
  | { type: "media"; asked: number; event_id: string; path: string }
  | { type: "media_kept"; asked: number; event_id: string; path: string; name: string }
  | { type: "not_sent"; room: string; thread: string | null; text: string; mentions: Member[] }
  // What came of `create_poll`: made, or the problem with it.
  | { type: "poll_made"; asked: number; problem: string | null }
  | ({ type: "checked" } & Checked)
  | { type: "edit_history"; asked: number; event_id: string; versions: Version[] }
  | ({ type: "formatted" } & Formatted)
  | { type: "favourites"; emoji: string[] }
  | { type: "problems"; problems: Problem[] }
  | ({ type: "mentions" } & Mentions)
  | { type: "forward_targets"; asked: number; query: string; rooms: string[] }
  // The emoji found for what was typed into the emoji page's search, best first.
  | { type: "found_emoji"; asked: number; query: string; emoji: string[] }
  // The rooms found by name, by key, in the room list's order.
  | { type: "found_rooms"; asked: number; query: string; rooms: string[] }
  // What each release brought, newest first.
  | { type: "changelog"; asked: number; releases: ChangelogRelease[] }
  // Where something is written and not sent, in Rust's order.
  | { type: "drafts"; asked: number; drafts: Draft[] }
  // The open polls that wait for a vote, among what this device has
  // loaded: told again with each account that answers.
  | ({ type: "open_polls"; asked: number } & OpenPolls)
  // The times a reminder is offered for now, soonest first, and the
  // day it is (an ISO date): a calendar offers none before it.
  | { type: "remind_choices"; asked: number; choices: ReminderChoice[]; today: string }
  // What a typed time (`text`) is read as: `when` in Rust's words, or
  // `why` it is none; both empty for no text.
  | { type: "remind_at"; asked: number; text: string; when: string; why: string }
  // The messages to come back to, the due ones first: told again when
  // one of them changed.
  | { type: "reminders"; asked: number; reminders: Reminder[] }
  // How many reminders are due.
  | { type: "reminders_due"; due: number }
  // The reminders to come, for the device to say at their times: the
  // iPhone app's own part reads it (ios/App/Store.swift), no screen.
  | { type: "reminder_alarms"; alarms: unknown[] }
  // The desktop engine's own (crates/mothrix-gui).
  | ({ type: "release"; say: string | null } & Release)
  | { type: "raise" }
  // The iPhone's host: something ended the voice message being recorded
  // (a call, the app left) after `seconds`; what was recorded is there.
  | { type: "voice_stopped"; seconds: number }
  // Which mothrix runs, for the settings' About.
  | ({ type: "about" } & About);

// -- What the screens ask and do ---------------------------------------------

/** What the screens ask whose answer comes as an event of its own, each
 * as the action of its name (`bridge.ask`) with a number (`asked`) its
 * answer brings back; `emoji` is the emoji page's, answered by `picked`
 * (Rust is not asked). Link previews are not among them: many are asked
 * at once, each once by its address, and every one is kept. */
export type Asking =
  | "search"
  | "room_details"
  | "edit_history"
  | "open_media"
  | "pushers"
  | "forward_targets"
  | "find_emoji"
  | "find_room"
  | "changelog"
  | "list_drafts"
  | "open_polls"
  | "remind_choices"
  | "remind_at"
  | "list_reminders"
  | "create_poll"
  | "format"
  | "check"
  | "mention"
  | "emoji";

/** What answers each question in the state: cleared when it is asked
 * anew. The answer to `open_media` and `pushers` is an effect. */
const ANSWERS: Record<Asking, (keyof State)[]> = {
  search: ["searchHits"],
  room_details: ["roomDetails", "roomAdmin"],
  edit_history: ["editHistory"],
  open_media: [],
  pushers: [],
  forward_targets: ["forwardTargets"],
  find_emoji: ["foundEmoji"],
  find_room: ["foundRooms"],
  changelog: ["changelog"],
  list_drafts: ["draftList"],
  open_polls: ["openPolls"],
  remind_choices: ["remindChoices", "remindToday"],
  remind_at: ["remindAt"],
  list_reminders: ["reminderList"],
  create_poll: ["pollMade"],
  format: ["formatted"],
  check: ["checked"],
  mention: ["mentions"],
  emoji: ["picked"],
};

/** What the screens do to what they know, beside Rust's events. */
export type Local =
  /** A question asked (`bridge.ask`), by `by` where several ask the same
   * at once (each message box, by its conversation; "" for the screens
   * as a whole): each one's last is answered. */
  | { type: "ask"; kind: Asking; asked: number; by: string }
  /** A question no longer asked (a page made anew), its answer gone. */
  | { type: "forget"; kind: Asking; by: string }
  /** An emoji picked on the emoji page, for the box that asked (`asked`). */
  | { type: "picked"; asked: number; emoji: string }
  /** What the screens say themselves (the desktop's engine ended, a file
   * saved, an event that could not be read). `stays`: it does not go, by
   * itself or when pressed, and no later notice takes its place (what it
   * says goes on holding: the desktop's engine ended, and nothing done
   * after it reaches Rust). */
  | { type: "say"; text: string; stays?: boolean }
  /** The notice `text` went (its time was up, or it was pressed); a
   * newer one stays. */
  | { type: "notice_gone"; text: string }
  /** The new recovery key was kept. */
  | { type: "key_kept" }
  /** The message `event_id` was scrolled to (or could not be found). */
  | { type: "revealed"; event_id: string }
  /** The message box of this conversation took back what came unsent there. */
  | { type: "taken_back"; room: string; thread: string | null };

/** What `reduce` takes: Rust's events and the screens' own. */
export type Input = Event | Local;

/** Whether `asked` is the number of the last question of `kind` that
 * someone asked (each asker's last counts: a thread's box and its room's
 * both). */
export function answers(state: State, kind: Asking, asked: number): boolean {
  return asked > 0 && Object.values(state.asked[kind] ?? {}).includes(asked);
}

/** The questions without those of `kind` (by `by`; all of them without). */
function forgotten(state: State, kind: Asking, by?: string): State["asked"] {
  const { [kind]: of, ...rest } = state.asked;
  if (by === undefined || !of) return rest;
  const { [by]: _, ...others } = of;
  return { ...rest, [kind]: others };
}

// -- What the screens know ---------------------------------------------------

/** A message that came back unsent, and where it was written. */
export interface Unsent {
  room: string;
  thread: string | null;
  text: string;
  /** Whom it mentions, sent again. */
  mentions: Member[];
}

/** Who the @-word at the message box's cursor may be for, as Rust
 * answered `mention` (asked with `asked`) for that text and cursor: a
 * pick replaces `start` (its `@`) to `cursor` (UTF-16 units). */
export interface Mentions {
  asked: number;
  text: string;
  cursor: number;
  start: number;
  members: Member[];
}

/** An emoji picked on the emoji page, answering the box's `asked`. */
export interface Picked {
  asked: number;
  emoji: string;
}

/** Everything the events told, as the screens show it. */
export interface State {
  /** The first snapshot came. */
  started: boolean;
  /** Counts what Rust opened (a room, a thread, back to the room): a new
   * conversation starts at its newest message. */
  opened: number;
  accounts: Account[];
  rooms: Room[];
  lines: Line[];
  openRoom: string | null;
  openThread: string | null;
  /** The thread shown is the room's pinned messages: nothing is written there. */
  openPinned: boolean;
  /** What was written in the conversation shown and not sent, as Rust
   * keeps it and tells it with that conversation (`opened`, the
   * snapshot). The message box of that conversation starts with it;
   * Rust is told the box's text (the `draft` action) and keeps every
   * conversation's. */
  draft: { room: string | null; thread: string | null; text: string };
  items: Message[];
  /** Pictures by event id, as `data:` URLs. */
  pictures: Record<string, string>;
  /** The rooms' pictures by room key (an account's own by its user id),
   * as `data:` addresses. */
  avatars: Record<string, string>;
  /** Who is writing in the open room, in Rust's words ("" when nobody is). */
  typing: string;
  /** The next chat with something unread after the open one (its key),
   * as Rust says it; null where nothing else is unread. */
  nextUnread: string | null;
  /** The pass through the unread chats of an account or section, as Rust
   * says it; null without one. */
  catchUp: CatchUp | null;
  settings: Settings | null;
  signIn: SignIn;
  favourites: string[];
  notice: string | null;
  /** A notice that stays (`say` with `stays`), shown beside `notice`:
   * what it says holds from then on (the desktop's engine ended). */
  lasting: string | null;
  release: Release | null;
  /** Which mothrix runs, as the desktop's engine told it (the iPhone's
   * host answers when asked: `Transport.about`). */
  about: About | null;
  searchHits: { query: string; hits: SearchHit[] } | null;
  roomDetails: RoomDetails | null;
  /** What may be changed of the room in `roomDetails`. */
  roomAdmin: Admin | null;
  /** A new recovery key, shown until the user says it is kept. */
  recoveryKey: string | null;
  /** A message to scroll to (a search hit, a reply's original). */
  reveal: string | null;
  /** The messages that came back unsent, each until the message box of
   * its conversation took its text. */
  unsent: Unsent[];
  problems: Problem[];
  /** The answer to the last `mention`: the message box that asked takes it. */
  mentions: Mentions | null;
  /** The rooms to forward to (their keys, in Rust's order), as answered for `query`. */
  forwardTargets: { query: string; rooms: string[] } | null;
  /** The emoji found for `query` (Rust's ranking, the terminal's), best first. */
  foundEmoji: { query: string; emoji: string[] } | null;
  /** The rooms found by name for `query` (their keys, in the room list's order). */
  foundRooms: { query: string; rooms: string[] } | null;
  /** What came of the last poll to be made: `problem` null when it was. */
  pollMade: { problem: string | null } | null;
  /** The last voice message that something else than its bar ended (a
   * new object each time). */
  voiceStopped: { seconds: number } | null;
  /** What each release brought, as answered last. */
  changelog: ChangelogRelease[] | null;
  /** Where something is written and not sent, as answered last (`draft`
   * is the one of the conversation shown, for its message box). */
  draftList: Draft[] | null;
  /** The open polls that wait for a vote, as answered last (by every
   * account that has answered so far). */
  openPolls: OpenPolls | null;
  /** The times a reminder is offered for, as answered last. */
  remindChoices: ReminderChoice[] | null;
  /** The day it was when they were answered, as Rust says it (an ISO
   * date, "2026-12-15"). */
  remindToday: string | null;
  /** What the time typed last is read as (`TypedTime`); null until Rust
   * answered. */
  remindAt: TypedTime | null;
  /** The reminders, as answered last and told again since. */
  reminderList: Reminder[] | null;
  /** How many reminders are due. */
  remindersDue: number;
  /** Link previews by address: (title, description). */
  linkPreviews: Record<string, [string, string]>;
  emojiGroups: EmojiGroup[];
  /** The message box's formats, in the menu's order. */
  formats: FormatEntry[];
  /** The versions of the message whose edits were asked for last. */
  editHistory: { event_id: string; versions: Version[] } | null;
  /** What is marked in the text last checked: the message box that
   * asked takes it. */
  checked: Checked | null;
  /** The answer to the last `format`: the message box that asked takes it. */
  formatted: Formatted | null;
  /** The emoji picked for the last `emoji` question: the box that asked takes it. */
  picked: Picked | null;
  verify: Verify | null;
  /** The last question of each kind, by who asked (`Local`'s `ask`): only
   * its answer is taken. A file asked for (`open_media`) is forgotten when
   * another conversation is shown: it is not opened over that one. */
  asked: { [K in Asking]?: Record<string, number> };
}

export function initialState(): State {
  return {
    started: false,
    opened: 0,
    accounts: [],
    rooms: [],
    lines: [],
    openRoom: null,
    openThread: null,
    openPinned: false,
    draft: { room: null, thread: null, text: "" },
    items: [],
    pictures: {},
    avatars: {},
    typing: "",
    nextUnread: null,
    catchUp: null,
    settings: null,
    signIn: { busy: false, error: null, lines: [] },
    favourites: [],
    notice: null,
    lasting: null,
    release: null,
    about: null,
    searchHits: null,
    roomDetails: null,
    roomAdmin: null,
    recoveryKey: null,
    reveal: null,
    unsent: [],
    problems: [],
    mentions: null,
    forwardTargets: null,
    foundEmoji: null,
    foundRooms: null,
    pollMade: null,
    voiceStopped: null,
    changelog: null,
    draftList: null,
    openPolls: null,
    remindChoices: null,
    remindToday: null,
    remindAt: null,
    reminderList: null,
    remindersDue: 0,
    linkPreviews: {},
    emojiGroups: [],
    formats: [],
    editHistory: null,
    checked: null,
    formatted: null,
    picked: null,
    verify: null,
    asked: {},
  };
}

/** What an event asks of the platform, beyond the state. */
export type Effect =
  /** A room has news to notify (Rust decided: not the one being read). */
  | { type: "notify"; room: string; title: string; body: string }
  /** Bring the window to the front (a notification of the engine's was clicked). */
  | { type: "raise" }
  /** The file the user asked to open is on disk, to be shown. */
  | { type: "show_file"; path: string }
  /** A file that is saved and not opened (a kind not shown), to be offered. */
  | { type: "kept_file"; path: string }
  /** An account's push targets, for whoever waits for the answer to `asked`. */
  | { type: "pushers"; asked: number; account: number; targets: PushTarget[] };

/** What an event made of the state, and what it asks of the platform. */
export interface Step {
  state: State;
  effects: Effect[];
}

/** What `event` (Rust's, or the screens' own) does to `state` (which
 * stays as it is). */
/** What a message is known by when its timeline's keys are not the ones
 * before: its event id; a date line by its day, the line over the unread
 * messages as the one there is. Nothing for one being sent. */
function knownBy(m: Message): string {
  if (m.event_id) return `e:${m.event_id}`;
  if (m.kind === "DateDivider") return `d:${m.ts_ms}`;
  if (m.kind === "ReadMarker") return "marker";
  return "";
}

/**
 * The messages of a timeline, with the object of the one before for
 * each message that did not change: Rust sends the whole timeline at
 * every change (a read receipt, a reaction), and the conversation draws
 * again only a row whose message is another object.
 *
 * A message keeps the key it was first told with. The SDK gives every
 * item new keys when it builds a room's timeline anew (after a gap in
 * the sync, or when the notification extension wrote to the store the
 * app shares with it, so on the iPhone with many a new message): by
 * those keys every row was another one, and the whole conversation was
 * drawn again.
 */
function keepSame(before: Message[], items: Message[]): Message[] {
  const was = new Map(before.map((m) => [m.key, m]));
  const known = new Map<string, Message>();
  for (const m of before) {
    const by = knownBy(m);
    if (by && !known.has(by)) known.set(by, m);
  }
  // Each message known from before under the key it had then, whatever
  // key it is told with now (the first one, where two were one's).
  const claimed = new Set<string>();
  const had = items.map((m) => {
    const old = known.get(knownBy(m));
    if (!old || claimed.has(old.key)) return undefined;
    claimed.add(old.key);
    return old.key;
  });
  // The others under the key they are told with. No two rows under one
  // key: a timeline built anew may give a key one message had to
  // another (its own key is the one it had), and then that other one
  // gets a key of its own.
  const told = new Set(items.map((m) => m.key));
  const taken = new Set<string>();
  let same = items.length === before.length;
  const kept = items.map((item, index) => {
    let key = had[index] ?? item.key;
    if (had[index] === undefined && (claimed.has(key) || taken.has(key))) {
      let nth = 2;
      const free = (k: string) => !claimed.has(k) && !taken.has(k) && !told.has(k);
      while (!free(`${item.key}#${nth}`)) nth++;
      key = `${item.key}#${nth}`;
    }
    taken.add(key);
    const m = key === item.key ? item : { ...item, key };
    // Where it was (most often), else by its key (older ones came in front).
    const text = JSON.stringify(m);
    const keep =
      [before[index], was.get(m.key)].find((old) => old?.key === m.key && JSON.stringify(old) === text) ?? m;
    if (keep !== before[index]) same = false;
    return keep;
  });
  // Nothing changed: the list itself stays, and nothing is drawn again.
  return same ? before : kept;
}

export function reduce(state: State, event: Input): Step {
  const effects: Effect[] = [];
  const next = (changes: Partial<State>): Step => ({ state: { ...state, ...changes }, effects });
  switch (event.type) {
    case "snapshot": {
      const s = event.snapshot;
      return next({
        started: true,
        accounts: s.accounts,
        rooms: s.rooms,
        lines: s.lines,
        openRoom: s.open_room,
        openThread: s.thread ?? null,
        openPinned: !!s.pinned,
        nextUnread: s.next_unread ?? null,
        catchUp: s.catch_up ?? null,
        items: s.items,
        pictures: s.pictures ?? {},
        avatars: s.avatars ?? {},
        settings: s.settings,
        signIn: s.sign_in,
        favourites: s.favourites,
        problems: s.problems ?? [],
        linkPreviews: s.link_previews ?? {},
        emojiGroups: s.emoji ?? [],
        formats: s.formats ?? [],
        verify: s.verify ?? null,
        draft: { room: s.open_room, thread: s.thread ?? null, text: s.draft ?? "" },
        remindersDue: s.reminders_due ?? 0,
      });
    }
    case "accounts":
      return next({ accounts: event.accounts });
    case "rooms":
      return next({ rooms: event.rooms });
    case "sidebar":
      return next({ lines: event.lines });
    case "opened": {
      const thread = event.thread ?? null;
      const room = event.room !== state.openRoom;
      const other = room || thread !== state.openThread || !!event.pinned !== state.openPinned;
      return next({
        // Another room: its pictures go (Rust's View forgets them too, and
        // tells the new room's as they come).
        ...(room ? { pictures: {} } : {}),
        // Another conversation: the last one's messages are not shown
        // over it until its timeline comes (none comes for a room closed),
        // and a message looked for in the last one is not looked for here
        // (a hit's `reveal` comes after its room's `opened`).
        ...(other ? { items: [], reveal: null } : {}),
        // A file asked for in the conversation shown before would open
        // over this one.
        ...(room || thread !== state.openThread ? { asked: forgotten(state, "open_media") } : {}),
        openRoom: event.room,
        openThread: thread,
        openPinned: !!event.pinned,
        draft: { room: event.room, thread, text: event.draft ?? "" },
        typing: "",
        opened: state.opened + 1,
      });
    }
    case "timeline":
      // Only the conversation shown: one Rust told before `opened` is gone.
      if (event.room !== state.openRoom || (event.thread ?? null) !== state.openThread) return next({});
      // A timeline being built anew is told empty first: the messages
      // shown stay until it has some (only the pinned ones can all go).
      if (!event.items.length && state.items.length && !state.openPinned) return next({});
      return next({ items: keepSame(state.items, event.items) });
    case "avatar": {
      // A room's picture, or under a user id an account's own; empty: none.
      const avatars = { ...state.avatars };
      if (event.url) avatars[event.room] = event.url;
      else delete avatars[event.room];
      return next({ avatars });
    }
    case "picture":
      return next({ pictures: { ...state.pictures, [event.event_id]: event.url } });
    case "next_unread":
      return next({ nextUnread: event.room ?? null });
    case "catch_up":
      return next({ catchUp: event.pass ?? null });
    case "typing":
      return event.room === state.openRoom ? next({ typing: event.line }) : next({});
    case "settings": {
      const { type: _, ...settings } = event;
      // Pictures switched off: the ones loaded are not shown any more
      // (Rust's View forgets them too).
      return next({ settings, ...(settings.prefs?.images === "off" ? { pictures: {} } : {}) });
    }
    case "sign_in": {
      const { type: _, ...signIn } = event;
      return next({ signIn });
    }
    case "favourites":
      return next({ favourites: event.emoji });
    case "edit_history":
      if (!answers(state, "edit_history", event.asked)) return next({});
      return next({ editHistory: { event_id: event.event_id, versions: event.versions } });
    case "checked":
      if (!answers(state, "check", event.asked)) return next({});
      return next({ checked: { asked: event.asked, text: event.text, marks: event.marks } });
    case "formatted":
      if (!answers(state, "format", event.asked)) return next({});
      return next({ formatted: { asked: event.asked, text: event.text, start: event.start, end: event.end } });
    case "notice":
      return next({ notice: event.text });
    case "release": {
      const { type: _, say, ...release } = event;
      return next({ release, ...(say ? { notice: say } : {}) });
    }
    case "not_sent": {
      // Back into the message box it was written in, if that conversation
      // is on the screen (the room's box stays under an open thread);
      // else it is said, so that the words are not lost unseen.
      const thread = event.thread ?? null;
      if (event.room === state.openRoom && (thread === null || thread === state.openThread)) {
        return next({ unsent: [...state.unsent, { room: event.room, thread, text: event.text, mentions: event.mentions }] });
      }
      return next({ notice: `Not sent: ${event.text}` });
    }
    case "search_results":
      // Only the last search's: an older one's, or the same words' in
      // the other place (this room, all chats), come late.
      if (!answers(state, "search", event.asked)) return next({});
      return next({ searchHits: { query: event.query, hits: event.hits } });
    case "room_details":
      // Also after a change, by itself, with the question's number.
      if (!answers(state, "room_details", event.asked)) return next({});
      return next({ roomDetails: event.details, roomAdmin: event.admin ?? null });
    case "recovery_key":
      return next({ recoveryKey: event.key });
    case "pushers":
      if (answers(state, "pushers", event.asked)) {
        effects.push({ type: "pushers", asked: event.asked, account: event.account, targets: event.pushers });
      }
      return next({});
    case "reveal":
      return next({ reveal: event.event_id });
    case "problems":
      return next({ problems: event.problems });
    case "mentions":
      if (!answers(state, "mention", event.asked)) return next({});
      return next({
        mentions: {
          asked: event.asked,
          text: event.text,
          cursor: event.cursor,
          start: event.start,
          members: event.members,
        },
      });
    case "forward_targets":
      if (!answers(state, "forward_targets", event.asked)) return next({});
      return next({ forwardTargets: { query: event.query, rooms: event.rooms } });
    case "found_emoji":
      if (!answers(state, "find_emoji", event.asked)) return next({});
      return next({ foundEmoji: { query: event.query, emoji: event.emoji } });
    case "poll_made":
      if (!answers(state, "create_poll", event.asked)) return next({});
      return next({ pollMade: { problem: event.problem } });
    case "voice_stopped":
      return next({ voiceStopped: { seconds: event.seconds } });
    case "found_rooms":
      if (!answers(state, "find_room", event.asked)) return next({});
      return next({ foundRooms: { query: event.query, rooms: event.rooms } });
    case "changelog":
      if (!answers(state, "changelog", event.asked)) return next({});
      return next({ changelog: event.releases });
    case "drafts":
      if (!answers(state, "list_drafts", event.asked)) return next({});
      return next({ draftList: event.drafts });
    case "open_polls":
      // Each account's answer to the last question, the later one with
      // the earlier one's polls in it.
      if (!answers(state, "open_polls", event.asked)) return next({});
      return next({
        openPolls: { polls: event.polls, waiting: event.waiting, scope: event.scope, empty: event.empty },
      });
    case "remind_choices":
      if (!answers(state, "remind_choices", event.asked)) return next({});
      return next({ remindChoices: event.choices, remindToday: event.today });
    case "remind_at":
      if (!answers(state, "remind_at", event.asked)) return next({});
      return next({ remindAt: { text: event.text, when: event.when, why: event.why } });
    case "reminders":
      // The answer to the last question, and the list again after a
      // reminder changed, which Rust tells with that question's number.
      if (!answers(state, "list_reminders", event.asked)) return next({});
      return next({ reminderList: event.reminders });
    case "reminders_due":
      return next({ remindersDue: event.due });
    case "reminder_alarms":
      return next({});
    case "link_preview":
      return next({ linkPreviews: { ...state.linkPreviews, [event.url]: [event.title, event.description] } });
    case "verify":
      return next({ verify: event.state ?? null });
    case "notify":
      effects.push({ type: "notify", room: event.room, title: event.title, body: event.body });
      return next({});
    case "raise":
      effects.push({ type: "raise" });
      return next({});
    case "about": {
      const { type: _, ...about } = event;
      return next({ about });
    }
    case "media":
      // Only the file the user asked to open last (in this conversation), once.
      if (!answers(state, "open_media", event.asked)) return next({});
      effects.push({ type: "show_file", path: event.path });
      return next({ asked: forgotten(state, "open_media") });
    case "media_kept":
      // Offered in any case (Rust said it was saved).
      effects.push({ type: "kept_file", path: event.path });
      return next(answers(state, "open_media", event.asked) ? { asked: forgotten(state, "open_media") } : {});

    // The screens' own.
    case "ask": {
      const cleared = Object.fromEntries(ANSWERS[event.kind].map((field) => [field, null])) as Partial<State>;
      const asked = { ...state.asked, [event.kind]: { ...state.asked[event.kind], [event.by]: event.asked } };
      return next({ ...cleared, asked });
    }
    case "forget": {
      const cleared = Object.fromEntries(ANSWERS[event.kind].map((field) => [field, null])) as Partial<State>;
      return next({ ...cleared, asked: forgotten(state, event.kind, event.by) });
    }
    case "picked":
      if (!answers(state, "emoji", event.asked)) return next({});
      return next({ picked: { asked: event.asked, emoji: event.emoji } });
    case "say":
      return next(event.stays ? { lasting: event.text } : { notice: event.text });
    case "notice_gone":
      return state.notice === event.text ? next({ notice: null }) : next({});
    case "key_kept":
      return next({ recoveryKey: null });
    case "revealed":
      return state.reveal === event.event_id ? next({ reveal: null }) : next({});
    case "taken_back": {
      const thread = event.thread ?? null;
      const unsent = state.unsent.filter((back) => back.room !== event.room || back.thread !== thread);
      return unsent.length === state.unsent.length ? next({}) : next({ unsent });
    }
    default: {
      // A kind the screens do not know: Rust and the screens went apart.
      const unknown: never = event;
      throw new Error(`unknown event ${JSON.stringify((unknown as { type: unknown }).type)}`);
    }
  }
}

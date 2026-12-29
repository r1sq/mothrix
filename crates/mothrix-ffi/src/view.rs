// SPDX-License-Identifier: MPL-2.0

//! What the app shows, kept on the Rust side: the accounts, the room
//! list, the open room or thread, the dialogs' state. [`View`] is what
//! [`Accounts`] serve (their [`accounts::FrontEnd`]).
//!
//! The app asks for things with an [`Action`] and gets [`Command`]s
//! back for the accounts; what changed leaves as [`Event`]s for the app;
//! what has to be done outside (saving the config, signing in, desktop
//! notifications) leaves as [`Effect`]s. Nothing here knows Swift or UniFFI, so it
//! is tested on plain data.
//!
//! [`Accounts`]: mothrix_core::accounts::Accounts

use std::collections::{BTreeMap, HashMap, HashSet};

use base64::Engine;
use mothrix_core::{
    accounts::{self, Account},
    catch_up::{Progress, Step},
    checking,
    client_state::{ClientState, ForFrontEnd, Opening},
    codeblock,
    composed::{self, Composed},
    config::{Config, Shown},
    drafts::{DraftRow, Drafts},
    emoji,
    features::{self, Features},
    format::{self, Format},
    matrix::{Command, PINNED_VIEW},
    member,
    message::{self, Offered},
    model::{
        Conversation, Item, ItemKind, Member, Notify, OpenPoll, RoomDetails, RoomEntry, RoomMember,
        SearchHit, VerifyState, Version,
    },
    pref_rows::{self, FrontEnd, PrefRow},
    prefs::Prefs,
    reminders::{Choice, Clock, ReminderRow, Reminders, Typed, When},
    room_key::RoomKey,
    room_list::Moved,
    room_settings::{RoleChoice, RoomSettings, Row as SettingsRow},
    sections::{OwnSections, SectionRow},
    sidebar::{Folds, Line},
    theme::Palette,
    theme_choice::ThemeChoice,
    verify::VerifyInput,
};
use serde::{Deserialize, Serialize};

use crate::cleaned::{Cleaned, shown, words};
use crate::rich;

/// News for the app, as the JSON it receives (`{"type": "sidebar", …}`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// Everything there is to show: at the start, and when the app asks
    /// again (`Mothrix::refresh`).
    Snapshot {
        snapshot: Box<Snapshot>,
    },
    /// A room has something new that the user should hear of (the app
    /// decides how: in the foreground the room list shows it, in the
    /// background the push does). It leaves as an [`Effect`], in its
    /// order. `body` is what a notification says of it: who wrote and
    /// the newest message, or only that there is one.
    Notify {
        room: RoomKey,
        title: Cleaned<String>,
        body: Cleaned<String>,
    },
    Accounts {
        accounts: Cleaned<Vec<AccountShown>>,
    },
    /// Every room, for what the app looks up by key (menus, the header).
    Rooms {
        rooms: Cleaned<Vec<RoomShown>>,
    },
    /// The room list as it is drawn.
    Sidebar {
        lines: Cleaned<Vec<Line>>,
    },
    /// The room shown (by key), and the thread in it (its first
    /// message's id). `pinned`: what is shown as its thread is the
    /// room's pinned messages, among which nothing is written. `draft`:
    /// what was written there and not sent (empty: nothing), for the
    /// message box (Rust keeps the drafts, the screens only tell it the
    /// box's text: [`Action::Draft`]).
    Opened {
        room: Option<RoomKey>,
        thread: Option<String>,
        pinned: bool,
        draft: String,
    },
    /// The next room with something unread after the open one
    /// ([`ClientState::next_unread`]), for "next unread" beside the
    /// message box; none where nothing else is unread.
    NextUnread {
        room: Option<RoomKey>,
    },
    /// The pass through the unread chats of one account or own section
    /// ([`mothrix_core::catch_up`]): how far it is and which chat is
    /// next, in core's words; once it is through, the second pass it
    /// offers; none without one. While one runs, "next unread" is its
    /// next chat ([`Action::CatchUpStep`]).
    CatchUp {
        pass: Cleaned<Option<Progress>>,
    },
    /// The conversation shown, oldest first.
    Timeline {
        room: RoomKey,
        thread: Option<String>,
        items: Vec<Message>,
    },
    /// A picture of a message, as a `data:` address.
    Picture {
        event_id: String,
        url: String,
    },
    /// A room's picture (its `avatar`), as a `data:` address; under an
    /// account's user id (`room`), the account's own picture, empty when
    /// it has none.
    Avatar {
        room: String,
        url: String,
    },
    /// What a web page says of itself: its words are whoever wrote it.
    LinkPreview {
        url: String,
        title: Cleaned<String>,
        description: Cleaned<String>,
    },
    /// Who is writing in the open room right now, as the conversation
    /// says it ([`message::typing_line`]); empty when nobody is.
    Typing {
        room: RoomKey,
        line: Cleaned<String>,
    },
    /// Something to tell the user, like an error of the server (which
    /// may name people and files).
    Notice {
        text: Cleaned<String>,
    },
    /// Boxed: much larger than the other events (JSON as without).
    Settings(Box<Settings>),
    /// A verification going on; `None` closes its dialog.
    Verify {
        state: Cleaned<Option<VerifyState>>,
    },
    /// A new recovery key, to show once.
    RecoveryKey {
        key: String,
    },
    /// Where the homeserver sends an account's push notifications
    /// (answering `pushers`, and after one was removed). `asked`: the
    /// account's last `pushers` (as with every answer: [`Asked`]).
    Pushers {
        asked: u64,
        account: usize,
        pushers: Cleaned<Vec<PushTarget>>,
    },
    /// A room's details, asked for (`room_details`) or sent again after
    /// a change. `asked`: the last `room_details`, where it was about
    /// this room; 0 where none was.
    RoomDetails {
        asked: u64,
        details: Cleaned<RoomDetails>,
        /// What may be changed of the room and its members, in words.
        admin: Cleaned<Admin>,
    },
    SignIn(Cleaned<SignIn>),
    /// What was found (all accounts' together, newest first). `asked`:
    /// the last `search`, where it looked for `query` there.
    SearchResults {
        asked: u64,
        query: String,
        hits: Cleaned<Vec<SearchHit>>,
    },
    /// The message to show is loaded now: scroll to it.
    Reveal {
        event_id: String,
    },
    /// An attachment is on disk, for the app to show. `asked`: the last
    /// `open_media`, where it asked for this message's.
    Media {
        asked: u64,
        event_id: String,
        path: String,
    },
    /// An attachment is on disk and of a kind that is not opened: for
    /// the app to offer for sharing, under the name its sender gave it.
    MediaKept {
        asked: u64,
        event_id: String,
        path: String,
        name: Cleaned<String>,
    },
    /// A message was not sent, since its conversation (`room`, `thread`)
    /// was not the open one any more: its text and whom it mentions, to
    /// give back.
    NotSent {
        room: RoomKey,
        thread: Option<String>,
        text: String,
        mentions: Cleaned<Vec<Member>>,
    },
    /// What came of `create_poll`, with its `asked`: made, or the
    /// `problem` with it. The page it is written on closes only then.
    PollMade {
        asked: u64,
        problem: Option<String>,
    },
    /// What is marked in the message box's `text`: misspelled words and
    /// what LanguageTool found, in order. `asked`: the `check` it answers
    /// (the last one), so that only the box that asked takes it; told
    /// again with it as LanguageTool answers later.
    Checked {
        asked: u64,
        text: String,
        marks: Cleaned<Vec<Mark>>,
    },
    /// The versions of an edited message, the first as it was sent;
    /// none where they could not be loaded. `asked`: the last
    /// `edit_history`, where it asked about this message.
    EditHistory {
        asked: u64,
        event_id: String,
        versions: Cleaned<Vec<Version>>,
    },
    /// The message box's text after a format (`format`, whose `asked`
    /// it carries back), and what is selected in it then (UTF-16 units).
    Formatted {
        asked: u64,
        text: String,
        start: usize,
        end: usize,
    },
    /// The emoji to offer first, the user's favourites.
    Favourites {
        emoji: Vec<String>,
    },
    /// The accounts that did not start, after one of them was removed.
    Problems {
        problems: Cleaned<Vec<Problem>>,
    },
    /// Who the @-word right before the message box's cursor may be for
    /// (answering `mention`, for its `text` and `cursor`), best first;
    /// none where no @-word is written there. A pick replaces what lies
    /// from `start` (its `@`) to `cursor` (UTF-16 units). `asked`: the
    /// `mention` it answers.
    Mentions {
        asked: u64,
        text: String,
        cursor: usize,
        start: usize,
        members: Cleaned<Vec<Member>>,
    },
    /// The rooms a message can be forwarded to (answering
    /// `forward_targets`, for its `query`, with its `asked`), by key, in
    /// their order.
    ForwardTargets {
        asked: u64,
        query: String,
        rooms: Vec<RoomKey>,
    },
    /// The emoji found for what was typed into the emoji page's search
    /// (answering `find_emoji`, for its `query`, with its `asked`), the
    /// best first ([`emoji::search`], as the terminal's picker).
    FoundEmoji {
        asked: u64,
        query: String,
        emoji: Vec<String>,
    },
    /// The rooms found by name (answering `find_room`, for its `query`,
    /// with its `asked`), by key, in the room list's order: Enter opens
    /// the first ([`ClientState::find_rooms`], as the terminal's filter).
    FoundRooms {
        asked: u64,
        query: String,
        rooms: Vec<RoomKey>,
    },
    /// What each release brought (answering `changelog`, with its
    /// `asked`), newest first: the CHANGELOG.md this was built with.
    Changelog {
        asked: u64,
        releases: Vec<ChangelogRelease>,
    },
    /// Where something is written and not sent (answering `list_drafts`,
    /// with its `asked`), in core's order ([`ClientState::draft_rows`],
    /// as the terminal's `/drafts`): each draft's room, account, whether
    /// it is a thread's, and its text, which a screen keeps back until
    /// it is asked for.
    Drafts {
        asked: u64,
        drafts: Cleaned<Vec<DraftRow>>,
    },
    /// The open polls the accounts shown have not voted in, among what
    /// this device has loaded (answering `open_polls`, with its `asked`),
    /// newest first, as the terminal's `/polls`: each poll's room,
    /// account, question and answers' texts, never a count or a voter.
    /// Told again with each account that answers; `waiting` while one
    /// has not. `scope` is core's line about what the list is of, and
    /// `empty` what to say where it lists nothing (that it is looked
    /// for, or that none waits). A poll is opened as a search hit
    /// (`show_hit`).
    OpenPolls {
        asked: u64,
        polls: Cleaned<Vec<OpenPoll>>,
        waiting: bool,
        scope: String,
        empty: String,
    },
    /// The times a reminder is offered for now (answering
    /// `remind_choices`, with its `asked`), soonest first, in core's
    /// words ([`mothrix_core::reminders::choices`]): a screen lists
    /// them, and sends the `key` of the one taken (`remind`,
    /// `reschedule_reminder`). `today` is the day it is, as an ISO date
    /// in the clock's zone: a calendar offers no day before it.
    RemindChoices {
        asked: u64,
        choices: Vec<Choice>,
        today: String,
    },
    /// What a typed time is read as (answering `remind_at`, with its
    /// `asked` and the `text` asked about): `when` is the time in core's
    /// words ("Thu 24 Dec, 15:30"), or `why` the sentence that says why
    /// it is none ([`mothrix_core::reminders::typed`]); both are empty
    /// for no text. A screen shows the one or the other under its field
    /// before the time is taken.
    RemindAt {
        asked: u64,
        text: Cleaned<String>,
        when: String,
        why: String,
    },
    /// The messages to come back to (answering `list_reminders`, with
    /// its `asked`, and again with that number when one of them
    /// changed), the due ones first, as the terminal's `/reminders`:
    /// each one's room, account, whether it was in a thread and when it
    /// is due, in core's words; `gone` says why one cannot be gone to.
    Reminders {
        asked: u64,
        reminders: Cleaned<Vec<ReminderRow>>,
    },
    /// How many reminders are due now: told when it changes (the
    /// snapshot's `reminders_due`).
    RemindersDue {
        due: usize,
    },
    /// The reminders still to come, for the device to say by itself at
    /// their times (the iPhone app hands them to iOS as notifications
    /// of its own, since it says nothing while it is closed): all of
    /// them each time, the next ones first, told when they differ and
    /// only once the rooms are listed. What was handed over before and
    /// is not among them is taken back. Empty where the preferences
    /// want no notifications. The screens do nothing with it.
    ReminderAlarms {
        alarms: Vec<AlarmShown>,
    },
}

/// One of [`Event::ReminderAlarms`]: core's `reminders::Alarm`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AlarmShown {
    /// What a tap opens (`open_reminder`).
    pub room: RoomKey,
    pub thread: Option<String>,
    pub event_id: String,
    /// When, in seconds since 1970 (UTC).
    pub at: i64,
    /// It names the room.
    pub title: Cleaned<String>,
    /// Who wrote the message and what, or where it is.
    pub body: Cleaned<String>,
}

// The account's label, the room's name and the message's words (where
// it is loaded) are words from outside; when and why are core's wording.
words!(ReminderRow { account, room_name, text; room, thread, event_id, is_dm, place, when, due, gone });

// The room's name, the account's label, the question and the answers
// are words from outside.
words!(OpenPoll { room_name, account, question, answers; room, event_id, ts_ms });

// The account's label, a section's name (which travels with the account)
// and a room's name are words from outside; the line is made of them.
words!(Progress { label, next_name, line; running, at, total, next, again });

// The account's label and the room's name are words from outside; the
// text is the user's own, but may be pasted from anywhere and is drawn.
// The place is core's wording.
words!(DraftRow { account, room_name, text; room, thread, place, is_dm, shown });

/// A release of the changelog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChangelogRelease {
    pub version: String,
    /// It is this program's version.
    pub running: bool,
    pub lines: Vec<ChangelogLine>,
}

/// A line of a release in the changelog, its Markdown as runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChangelogLine {
    Heading {
        runs: Vec<rich::Run>,
    },
    Text {
        runs: Vec<rich::Run>,
    },
    /// `depth`: 0 for an item of the list, 1 for one under it.
    Item {
        depth: u8,
        runs: Vec<rich::Run>,
    },
}

/// The built-in changelog as the screens are told it.
fn changelog() -> Vec<ChangelogRelease> {
    use mothrix_core::changelog::{self, Line};
    changelog::releases(changelog::TEXT)
        .into_iter()
        .map(|release| ChangelogRelease {
            running: release.version == env!("CARGO_PKG_VERSION"),
            version: release.version,
            lines: release
                .lines
                .into_iter()
                .map(|line| match line {
                    Line::Heading(text) => ChangelogLine::Heading {
                        runs: rich::runs(&text),
                    },
                    Line::Text(text) => ChangelogLine::Text {
                        runs: rich::runs(&text),
                    },
                    Line::Item { depth, text } => ChangelogLine::Item {
                        depth,
                        runs: rich::runs(&text),
                    },
                })
                .collect(),
        })
        .collect()
}

/// At most this many people are offered for an @-word.
const MENTIONS_OFFERED: usize = 5;

/// An account that is on the phone but did not start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub profile: String,
    /// The line to show: the profile and why it did not start.
    pub text: String,
    /// Whether it may be taken off ([`Action::RemoveAccount`]): not while
    /// the config file cannot be read, which every account needs to start
    /// (its proxy), so that one that is fine is not removed with its keys.
    pub removable: bool,
}

words!(Problem { text; profile, removable });

/// A conversation item as the app gets it: with its text's Markdown
/// parsed.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Message {
    #[serde(flatten)]
    pub item: Cleaned<Item>,
    /// The body as blocks of styled text and code; empty for items whose
    /// body is not a message's text.
    pub blocks: Cleaned<Vec<rich::Block>>,
    /// The colour of the sender's name, as the terminal gives it.
    pub sender_color: String,
    /// What can be done to it, and what "copy" takes.
    pub can: Offered,
    pub copy: Cleaned<String>,
    /// Its text as it goes into the message box to be edited
    /// ([`message::as_typed`]): `/me` in front of an emote, a second
    /// slash in front of a text that begins with one, so that
    /// [`Composed::edited`] reads back what it was. The screens put
    /// this into the box, never the body.
    pub as_typed: Cleaned<String>,
    /// Whom that text mentions: sent back with the edit, they stay
    /// mentioned.
    pub mentions: Cleaned<Vec<Member>>,
    /// What "open link" opens ([`message::link`]).
    pub link: Option<String>,
    /// The link whose preview is shown under it, and asked for
    /// ([`message::preview_link`]); none where the preferences want no
    /// previews (`link_previews`).
    pub preview_link: Option<String>,
    /// The line under it that says who read it, as the preferences want
    /// it ([`message::read_by_line`]); none where it is not shown.
    pub read_by_line: Cleaned<Option<String>>,
    /// Under a message that a thread started at: how many replies, and
    /// who wrote the newest with its words ([`message::thread_line`]).
    pub thread_line: Cleaned<Option<(String, String)>>,
    /// What "copy code" takes: its code blocks, one after the other
    /// (empty where it has none).
    pub code: Cleaned<String>,
    /// It goes on under the name above it ([`message::continues`]): its
    /// sender and time are not shown again.
    pub continues: bool,
    /// The line that stands where its words are not there, with who
    /// wrote it: it was deleted, or it cannot be decrypted (yet)
    /// ([`message::stand_in_line`], the terminal's words); none for
    /// any other.
    pub stand_in: Cleaned<Option<String>>,
}

/// A file the app handed over for sending was refused here, before it
/// became a command: its copy in the uploads folder goes now, as the
/// backend removes one it took ([`mothrix_core::folders::sent`]; a file of the
/// user's own, anywhere else, stays). Without this the copy, of what
/// may have been meant for an encrypted room, lay there until the next
/// start.
fn not_taken(path: &str) {
    mothrix_core::folders::sent(std::path::Path::new(path));
}

impl Message {
    /// `shown`: the conversation they are in (the room's, a thread, the
    /// pinned messages); `features`: what its account's server offers.
    /// Join and leave lines are left out where the preferences ask for
    /// none (`room_events`); read receipts and link previews are there as
    /// they ask.
    fn of(
        items: &[Item],
        shown_in: message::Shown,
        features: Features,
        prefs: &Prefs,
        theme: &Palette,
    ) -> Vec<Self> {
        let room_events = prefs.room_events;
        // The "new" line with nothing shown below it (only join lines
        // that are left out) would stand at the end alone.
        let kept = |item: &Item| room_events || item.kind != ItemKind::State;
        let items = match items.iter().rposition(kept) {
            Some(last) if items[last].kind == ItemKind::ReadMarker => &items[..last],
            _ => items,
        };
        items
            .iter()
            .zip(message::continues(items, room_events))
            .filter(|(item, _)| room_events || item.kind != ItemKind::State)
            .map(|(item, continues)| {
                let can = message::offered(item, shown_in, features);
                let copy = shown(message::copy_text(item));
                let (as_typed, mentions) = message::as_typed(item);
                let (as_typed, mentions) = (shown(as_typed), shown(mentions));
                let link = message::link(item);
                let preview_link = message::preview_link(item).filter(|_| prefs.link_previews);
                let read_by_line = shown(message::read_by_line(&item.read_by, prefs));
                let thread_line = shown(
                    item.thread
                        .as_ref()
                        .map(|(replies, newest)| message::thread_line(*replies, newest.as_ref())),
                );
                let stand_in = shown(message::stand_in_line(item));
                let code = shown(if can.copy_code {
                    codeblock::code_blocks(&item.body).join("\n\n")
                } else {
                    String::new()
                });
                // Other people's words as the screens may draw them.
                let item = shown(item.clone());
                Self {
                    can,
                    copy,
                    as_typed,
                    mentions,
                    code,
                    stand_in,
                    link,
                    preview_link,
                    read_by_line,
                    thread_line,
                    continues,
                    sender_color: theme.sender_color(&item.sender_id).to_string(),
                    blocks: shown(match item.kind {
                        ItemKind::Text | ItemKind::Notice | ItemKind::Emote => {
                            rich::blocks(&item.body)
                        }
                        _ => Vec::new(),
                    }),
                    item,
                }
            })
            .collect()
    }
}

/// What the settings dialog and the room list's switches show.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Settings {
    pub prefs: Prefs,
    /// The preferences as rows to change them by, those of this front
    /// end (core's `pref_rows`): what each is, means and may become. A
    /// change is `set_pref` with the row's key and a value it offers.
    pub rows: Vec<PrefRow>,
    /// The own sections as rows to change them by (and, by their names,
    /// to move a room into from its menu): how deep, whether the unread
    /// view lists each (picked, with its parent, or not), which way it
    /// moves among its siblings.
    pub section_rows: Vec<SectionRow>,
    pub account_filter: Option<usize>,
    pub unread_only: bool,
    /// The colours in use, and the names of all themes to pick from.
    pub theme: Palette,
    pub themes: Vec<String>,
    /// The desktop's shortcuts, with the keys the config's `[keys]` gives
    /// them (as the terminal has them).
    pub shortcuts: Vec<Shortcut>,
}

/// An account as the screens are told it: with what its server offers
/// ([`Features`]: less in IServ mode), so that they offer no more, and
/// what it counts for on the app's icon ([`ClientState::badge`]: the
/// app shows the sum).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccountShown {
    #[serde(flatten)]
    pub account: Account,
    pub features: Features,
    pub badge: usize,
}

impl std::ops::Deref for AccountShown {
    type Target = Account;

    fn deref(&self) -> &Account {
        &self.account
    }
}

words!(AccountShown { account; features, badge });

/// A room as the screens are told it: with its newest message in one
/// line, who wrote it in front, as every front end says it
/// ([`RoomEntry::latest_line`]).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RoomShown {
    #[serde(flatten)]
    pub room: RoomEntry,
    pub latest_line: Option<String>,
}

impl std::ops::Deref for RoomShown {
    type Target = RoomEntry;

    fn deref(&self) -> &RoomEntry {
        &self.room
    }
}

words!(RoomShown { room, latest_line; });

/// A shortcut of the desktop GUI: its name in `[keys]`, what it does, and
/// its keys ("alt+s", "ctrl+k", "f2"; none where the config took them),
/// and the same as they are shown ("Alt+S", "Ctrl+K", "F2").
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Shortcut {
    pub name: String,
    pub does: String,
    pub keys: Vec<String>,
    pub labels: Vec<String>,
}

/// The terminal's keys that work everywhere which the desktop's screens
/// have something for, with what they do there.
const DESKTOP_SHORTCUTS: [(&str, &str); 14] = [
    ("find_room", "Find a room by name"),
    ("search", "Search messages"),
    ("settings", "Settings"),
    ("accounts", "With several accounts: all of them, or one"),
    ("unread", "Only unread chats, or all"),
    ("emoji", "The emoji picker, for the message box"),
    ("format", "The format menu, for the message box"),
    ("room_info", "The open room's info"),
    ("theme", "The next theme"),
    ("previous_room", "The room above"),
    ("next_room", "The room below"),
    (
        "next_unread",
        "The next unread chat; while catching up, the next of that pass",
    ),
    ("bottom", "To the newest message"),
    ("quit", "Quit"),
];

/// The desktop's shortcuts as `config` leaves them.
fn shortcuts(config: &Config) -> Vec<Shortcut> {
    let (keys, _) = mothrix_core::keys::resolve(&config.keys);
    mothrix_core::keys::BINDINGS
        .iter()
        .zip(keys)
        .filter_map(|(binding, keys)| {
            let (name, does) = DESKTOP_SHORTCUTS
                .iter()
                .find(|(name, _)| *name == binding.name)?;
            Some(Shortcut {
                name: (*name).to_owned(),
                does: (*does).to_owned(),
                labels: keys
                    .iter()
                    .map(|key| mothrix_core::keys::label(key))
                    .collect(),
                keys,
            })
        })
        .collect()
}

/// How a sign-in from the app goes.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SignIn {
    pub busy: bool,
    /// What the server or the browser sign-in said so far.
    pub lines: Vec<String>,
    pub error: Option<String>,
}

words!(SignIn { lines, error; busy });

/// Everything the app needs when it (re)loads.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Snapshot {
    pub accounts: Cleaned<Vec<AccountShown>>,
    pub rooms: Cleaned<Vec<RoomShown>>,
    pub lines: Cleaned<Vec<Line>>,
    pub open_room: Option<RoomKey>,
    pub thread: Option<String>,
    /// The thread shown is the room's pinned messages.
    pub pinned: bool,
    /// As [`Event::NextUnread`] tells it.
    pub next_unread: Option<RoomKey>,
    /// As [`Event::CatchUp`] tells it.
    pub catch_up: Cleaned<Option<Progress>>,
    pub items: Vec<Message>,
    pub pictures: HashMap<String, String>,
    /// The rooms' pictures by room key, as `data:` addresses.
    pub avatars: HashMap<String, String>,
    /// Title and description by address ([`Event::LinkPreview`]).
    pub link_previews: Cleaned<HashMap<String, (String, String)>>,
    pub settings: Settings,
    pub verify: Cleaned<Option<VerifyState>>,
    pub sign_in: Cleaned<SignIn>,
    /// Accounts that could not be started, and why.
    pub problems: Cleaned<Vec<Problem>>,
    pub favourites: Vec<String>,
    /// Every emoji, by group, for the picker.
    pub emoji: Vec<emoji::Group>,
    /// The format menu of the message box, in its order.
    pub formats: Vec<FormatEntry>,
    /// What was written in the conversation shown and not sent, as
    /// `opened` tells it.
    pub draft: String,
    /// As [`Event::RemindersDue`] tells it.
    pub reminders_due: usize,
}

/// A format of the message box's menu: what to send (`format`), its
/// name, and what it looks like as Markdown.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FormatEntry {
    pub format: Format,
    pub label: String,
    pub example: String,
}

fn formats() -> Vec<FormatEntry> {
    Format::ALL
        .into_iter()
        .map(|format| FormatEntry {
            format,
            label: format.label().to_owned(),
            example: format.example().to_owned(),
        })
        .collect()
}

/// `at` UTF-16 units into `text` (the app's offsets), in chars (core's).
fn chars_at(text: &str, at: usize) -> usize {
    let mut units = 0;
    for (index, c) in text.chars().enumerate() {
        if units >= at {
            return index;
        }
        units += c.len_utf16();
    }
    text.chars().count()
}

/// `at` chars into `text`, in UTF-16 units.
fn units_at(text: &str, at: usize) -> usize {
    text.chars().take(at).map(char::len_utf16).sum()
}

/// What the app asks for.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    // The conversation.
    Open {
        room: RoomKey,
    },
    /// The room below the open one in the room list (above: not `down`),
    /// going round at the ends and passing over invitations
    /// ([`ClientState::neighbour`]).
    OpenNeighbour {
        down: bool,
    },
    /// "Next unread" by a key: the next chat of the pass through unread
    /// chats while one runs, else the next unread chat of the list as it
    /// is ([`ClientState::next_unread_step`]).
    OpenNextUnread,
    /// Begin a pass through what is unread right now in one own section
    /// (its name, with its subsections) or one account (its index), as a
    /// line of the room list offers it (`catch_up`), and show its first
    /// chat ([`ClientState::catch_up_start`]).
    CatchUp {
        #[serde(default)]
        account: Option<usize>,
        #[serde(default)]
        section: Option<String>,
    },
    /// A step of the pass: on to its next chat, the next chat passed by
    /// unopened (it stays unread), the second pass a pass that is
    /// through offers, or the pass given up.
    CatchUpStep {
        step: PassStep,
    },
    /// "Join" in the app's own question about an invitation: opens (and
    /// so joins) it without asking again.
    AcceptInvitation {
        room: RoomKey,
    },
    /// The message box's text, as typed (read by
    /// [`Composed`]: a command line is carried out or refused, never
    /// sent). `mentions`: the people picked with @ (their names are in
    /// the text).
    Send {
        text: String,
        #[serde(default)]
        mentions: Vec<Member>,
    },
    Reply {
        event_id: String,
        text: String,
        #[serde(default)]
        mentions: Vec<Member>,
    },
    Edit {
        event_id: String,
        text: String,
        #[serde(default)]
        mentions: Vec<Member>,
    },
    Delete {
        event_id: String,
    },
    React {
        event_id: String,
        key: String,
    },
    /// `answer` is the one tapped: picked, or no longer.
    Vote {
        event_id: String,
        answer: String,
    },
    EndPoll {
        event_id: String,
    },
    TogglePin {
        event_id: String,
    },
    OpenThread {
        event_id: String,
    },
    OpenPinned,
    CloseThread,
    /// Back to the room list: the room is no longer in view.
    Close,
    LoadOlder,
    OpenMedia {
        #[serde(default)]
        asked: u64,
        event_id: String,
    },
    /// Send this message of the open room on to another room (of any
    /// account).
    Forward {
        event_id: String,
        room: RoomKey,
    },
    /// The rooms to forward to, narrowed by what was typed (`query`):
    /// answered with `forward_targets`.
    ForwardTargets {
        #[serde(default)]
        asked: u64,
        query: String,
    },
    /// The emoji for what was typed into the emoji page's search:
    /// answered with `found_emoji`.
    FindEmoji {
        #[serde(default)]
        asked: u64,
        query: String,
    },
    /// The rooms for what was typed to find one by name: answered with
    /// `found_rooms`.
    FindRoom {
        #[serde(default)]
        asked: u64,
        query: String,
    },
    /// What each release brought: answered with `changelog`.
    Changelog {
        #[serde(default)]
        asked: u64,
    },
    /// Where something is written and not sent: answered with `drafts`.
    ListDrafts {
        #[serde(default)]
        asked: u64,
    },
    /// The open polls that wait for a vote, among what this device has
    /// loaded: answered with `open_polls`, once per account that
    /// answers.
    OpenPolls {
        #[serde(default)]
        asked: u64,
    },
    /// The times a reminder is offered for now: answered with
    /// `remind_choices`.
    RemindChoices {
        #[serde(default)]
        asked: u64,
    },
    /// What the typed time `text` is read as now: answered with
    /// `remind_at`. Asked at each change of a field, so that what would
    /// be taken is seen first; nothing is set by it.
    RemindAt {
        #[serde(default)]
        asked: u64,
        text: String,
    },
    /// Remind of a message of the conversation the action names
    /// (`in_room`, `in_thread`) at the time `when` names (a `key` of
    /// `remind_choices`), or at the time typed, `at`, as core reads it
    /// (`remind_at` says how). One of the two is given; of both, `at`
    /// counts. With neither, or with text that is read as no time, no
    /// reminder is made and a notice says why. A message has one
    /// reminder: one it has is put to that time.
    Remind {
        event_id: String,
        #[serde(default)]
        when: String,
        #[serde(default)]
        at: Option<String>,
    },
    /// The messages to come back to: answered with `reminders`.
    ListReminders {
        #[serde(default)]
        asked: u64,
    },
    /// Go to the message of a reminder: its room, the thread it was
    /// shown in, and the message there. One whose room is not listed or
    /// whose account does not run opens nothing, and why is said.
    OpenReminder {
        room: RoomKey,
        event_id: String,
    },
    /// No reminder of this message any more.
    DismissReminder {
        room: RoomKey,
        event_id: String,
    },
    /// Put the reminder of this message to the time `when` names, or
    /// to the typed time `at`, as `remind` takes them.
    RescheduleReminder {
        room: RoomKey,
        event_id: String,
        #[serde(default)]
        when: String,
        #[serde(default)]
        at: Option<String>,
    },
    /// Show the conversation a draft was written in: its room, and the
    /// `thread` in it if it is one's. The message box gets the draft
    /// with `opened`, as with every room or thread shown.
    OpenDraft {
        room: RoomKey,
        #[serde(default)]
        thread: Option<String>,
    },
    PreviewLink {
        url: String,
    },
    /// The message box's text, at every change: whether the room is told
    /// that someone writes is decided here ([`composed::typing`]).
    Typing {
        text: String,
    },
    /// A recorded voice message (a file the app wrote): its length and
    /// loudness over time, 0 to 1.
    SendVoice {
        path: String,
        duration_ms: u64,
        waveform: Vec<f32>,
    },
    /// A file the app read (picked or pasted), in base64.
    Upload {
        name: String,
        data: String,
        caption: Option<String>,
    },
    /// A file on this computer, sent as it is (the desktop GUI's engine
    /// picks it with the system's dialog).
    UploadPath {
        path: String,
        #[serde(default)]
        caption: Option<String>,
    },

    // The room list.
    Fold {
        key: String,
    },
    UnreadOnly {
        value: bool,
    },
    ShowAccount {
        account: Option<usize>,
    },
    Favourite {
        room: RoomKey,
        value: bool,
    },
    LowPriority {
        room: RoomKey,
        value: bool,
    },
    Notify {
        room: RoomKey,
        mode: Notify,
    },
    /// One place up or down among the rooms of its own section.
    MoveInSection {
        room: RoomKey,
        down: bool,
    },
    /// Into one of the user's own sections (made if new), or out of them.
    MoveToSection {
        room: RoomKey,
        section: Option<String>,
    },
    /// One of the user's own sections, with its subsections.
    RenameSection {
        from: String,
        to: String,
    },
    RemoveSection {
        name: String,
    },
    MoveSection {
        name: String,
        down: bool,
    },
    /// The unread view lists the own section `name` too, or no longer.
    KeepSectionUnread {
        name: String,
        keep: bool,
    },
    Leave {
        room: RoomKey,
    },
    /// Read up to the newest message of a room, without opening it.
    MarkRead {
        room: RoomKey,
    },
    /// Mark a room unread, to come back to it.
    MarkUnread {
        room: RoomKey,
    },

    // Rooms and people.
    /// Answered with `room_details`, and again after each change.
    RoomDetails {
        #[serde(default)]
        asked: u64,
        room: RoomKey,
    },
    Invite {
        room: RoomKey,
        user_id: String,
    },
    Kick {
        room: RoomKey,
        user_id: String,
    },
    Ban {
        room: RoomKey,
        user_id: String,
    },
    Unban {
        room: RoomKey,
        user_id: String,
    },
    /// Give a member another role: one of their `roles` in [`Admin`].
    SetRole {
        room: RoomKey,
        user_id: String,
        level: i64,
    },
    /// Give a row of the room's settings another value: one of its
    /// `choices` in [`Admin`].
    SetRoomSetting {
        room: RoomKey,
        key: String,
        value: String,
    },
    RenameRoom {
        room: RoomKey,
        name: String,
    },
    SetTopic {
        room: RoomKey,
        topic: String,
    },
    /// A new picture (`data`: a PNG or JPEG, base64) for a room, or
    /// without one for the account.
    SetAvatar {
        #[serde(default)]
        account: usize,
        #[serde(default)]
        room: Option<RoomKey>,
        #[serde(default)]
        data: String,
        /// Instead of `data`: a picture file on this computer (the
        /// desktop GUI's engine).
        #[serde(default)]
        path: Option<String>,
    },
    StartDm {
        account: usize,
        user_id: String,
    },
    CreateRoom {
        account: usize,
        name: String,
    },
    Join {
        account: usize,
        target: String,
    },

    // Encryption.
    VerifyDevice {
        account: usize,
    },
    VerifyUser {
        user_id: String,
    },
    VerifyAnswer {
        answer: Answer,
    },
    /// The verification dialog was closed.
    VerifyClose,
    Recover {
        account: usize,
        key: String,
    },
    Backup {
        account: usize,
        renew: bool,
    },
    /// Throw away the account's cross-signing identity and make a new
    /// one (other devices then verify again), with its password.
    ResetIdentity {
        account: usize,
        password: String,
    },
    /// Tell the account's push targets (`pushers`).
    Pushers {
        #[serde(default)]
        asked: u64,
        account: usize,
    },
    /// The homeserver stops sending push notifications there.
    RemovePusher {
        account: usize,
        app_id: String,
        pushkey: String,
    },

    // Accounts and settings.
    SignIn {
        server: String,
        user: String,
        password: String,
        name: String,
    },
    /// The phone's push token: have this account's homeserver push to it
    /// through `gateway`, as `app_id` (the gateway's name for the app).
    RegisterPush {
        account: usize,
        token: String,
        app_id: String,
        gateway: String,
        device: String,
        lang: String,
    },
    SignOut {
        account: usize,
    },
    /// The account's name in the room list and the menus; empty: its
    /// profile's again.
    RenameAccount {
        account: usize,
        name: String,
    },
    /// IServ mode on or off for the account ([`features`]).
    SetIserv {
        account: usize,
        on: bool,
    },
    /// Take an account that did not start (one of the snapshot's
    /// `problems`) off this phone.
    RemoveAccount {
        profile: String,
    },
    /// One preference, by its name in the config file, to a new value.
    SetPref {
        name: String,
        value: serde_json::Value,
    },

    // Searching, polls, help with writing.
    /// In the open room, or `everywhere`: answered with `search_results`.
    Search {
        #[serde(default)]
        asked: u64,
        text: String,
        everywhere: bool,
    },
    /// Show a message found: its room, scrolled to it.
    ShowHit {
        room: RoomKey,
        event_id: String,
    },
    /// Bring a message of the open room into the conversation (paging back
    /// if needed), to scroll to it: `reveal` comes when it is there.
    Reveal {
        event_id: String,
    },
    /// Answered with `poll_made`.
    CreatePoll {
        #[serde(default)]
        asked: u64,
        question: String,
        answers: Vec<String>,
        multiple: bool,
        hidden: bool,
    },
    /// An emoji was put into a message (reactions count by themselves).
    UsedEmoji {
        emoji: String,
    },
    /// The message box's text, unsent, for the conversation the action
    /// names (`in_room`, `in_thread`): kept on disk ([`Drafts`],
    /// which refuses what may not be kept), told back with that
    /// conversation (`opened`, the snapshot). Empty: none any more.
    Draft {
        text: String,
    },
    /// The message box's text, typing having paused (so the word at the
    /// cursor is finished too): answered with `checked`. `asked`: a
    /// number the screens chose for this question, told back with the
    /// answer ([`Asked`]); the same for `mention`, `format` and every
    /// other question whose answer comes as an event of its own.
    Check {
        #[serde(default)]
        asked: u64,
        text: String,
    },
    /// Never mark this word again.
    IgnoreWord {
        word: String,
    },
    /// The message box's text and its cursor (UTF-16 units), as either
    /// changed: answered with `mentions`.
    Mention {
        #[serde(default)]
        asked: u64,
        text: String,
        cursor: usize,
    },
    /// The earlier versions of an edited message of the open
    /// conversation; answered with `edit_history`.
    EditHistory {
        #[serde(default)]
        asked: u64,
        event_id: String,
    },
    /// The message box's `text` with `format` applied to its selection
    /// `start..end` (UTF-16 units; the same for the cursor alone);
    /// answered with `formatted`.
    Format {
        #[serde(default)]
        asked: u64,
        text: String,
        start: usize,
        end: usize,
        format: Format,
    },
    Theme {
        name: String,
    },
    /// The theme after the one shown, as the terminal goes round them
    /// (`ThemeChoice::step`).
    NextTheme,
}

/// What [`Action::CatchUpStep`] asks of the pass.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PassStep {
    Next,
    Skip,
    Again,
    Stop,
}

/// The conversation the app showed when an action was begun: every
/// action carries it (`in_room`, and `in_thread` inside a thread), and
/// [`Action::writes_into_conversation`] says which it binds. A poll sheet, a
/// file picker or a recording takes its time, and Rust may have opened
/// another conversation meanwhile (a notification tapped).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Place {
    #[serde(rename = "in_room")]
    pub room: Option<RoomKey>,
    #[serde(rename = "in_thread")]
    pub thread: Option<String>,
}

impl Action {
    /// Whether it writes into the conversation shown, and so goes only
    /// where the app showed that one too ([`View::act_in`]), and never
    /// among the pinned messages. Every action says. A message box's
    /// text does when it is a message, not when a command
    /// ([`Composed`]).
    pub fn writes_into_conversation(&self) -> bool {
        match self {
            Self::Send { text, .. } | Self::Reply { text, .. } => Composed::of(text).is_message(),
            Self::Edit { text, .. } => Composed::edited(text).is_message(),
            Self::SendVoice { .. }
            | Self::Upload { .. }
            | Self::UploadPath { .. }
            | Self::CreatePoll { .. } => true,
            Self::PreviewLink { .. }
            | Self::Open { .. }
            | Self::OpenNeighbour { .. }
            | Self::OpenNextUnread
            | Self::CatchUp { .. }
            | Self::CatchUpStep { .. }
            | Self::ForwardTargets { .. }
            | Self::FindEmoji { .. }
            | Self::FindRoom { .. }
            | Self::Changelog { .. }
            | Self::ListDrafts { .. }
            | Self::OpenPolls { .. }
            | Self::OpenDraft { .. }
            | Self::RemindChoices { .. }
            | Self::RemindAt { .. }
            | Self::Remind { .. }
            | Self::ListReminders { .. }
            | Self::OpenReminder { .. }
            | Self::DismissReminder { .. }
            | Self::RescheduleReminder { .. }
            | Self::Mention { .. }
            | Self::AcceptInvitation { .. }
            | Self::Delete { .. }
            | Self::React { .. }
            | Self::Vote { .. }
            | Self::EndPoll { .. }
            | Self::TogglePin { .. }
            | Self::OpenThread { .. }
            | Self::OpenPinned { .. }
            | Self::CloseThread { .. }
            | Self::Close { .. }
            | Self::LoadOlder { .. }
            | Self::OpenMedia { .. }
            | Self::Forward { .. }
            | Self::Typing { .. }
            | Self::Fold { .. }
            | Self::UnreadOnly { .. }
            | Self::ShowAccount { .. }
            | Self::Favourite { .. }
            | Self::LowPriority { .. }
            | Self::Notify { .. }
            | Self::MoveInSection { .. }
            | Self::MoveToSection { .. }
            | Self::RenameSection { .. }
            | Self::RemoveSection { .. }
            | Self::MoveSection { .. }
            | Self::KeepSectionUnread { .. }
            | Self::Leave { .. }
            | Self::MarkRead { .. }
            | Self::MarkUnread { .. }
            | Self::RoomDetails { .. }
            | Self::Invite { .. }
            | Self::Kick { .. }
            | Self::Ban { .. }
            | Self::Unban { .. }
            | Self::SetRole { .. }
            | Self::SetRoomSetting { .. }
            | Self::RenameRoom { .. }
            | Self::SetTopic { .. }
            | Self::SetAvatar { .. }
            | Self::StartDm { .. }
            | Self::CreateRoom { .. }
            | Self::Join { .. }
            | Self::VerifyDevice { .. }
            | Self::VerifyUser { .. }
            | Self::VerifyAnswer { .. }
            | Self::VerifyClose { .. }
            | Self::Recover { .. }
            | Self::Backup { .. }
            | Self::ResetIdentity { .. }
            | Self::Pushers { .. }
            | Self::RemovePusher { .. }
            | Self::SignIn { .. }
            | Self::RegisterPush { .. }
            | Self::SignOut { .. }
            | Self::RenameAccount { .. }
            | Self::SetIserv { .. }
            | Self::RemoveAccount { .. }
            | Self::SetPref { .. }
            | Self::Search { .. }
            | Self::ShowHit { .. }
            | Self::Reveal { .. }
            | Self::UsedEmoji { .. }
            | Self::Draft { .. }
            | Self::EditHistory { .. }
            | Self::Format { .. }
            | Self::Check { .. }
            | Self::IgnoreWord { .. }
            | Self::Theme { .. }
            | Self::NextTheme => false,
        }
    }
}

/// The buttons of the verification dialog.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Accept,
    Confirm,
    Cancel,
}

/// One thing for the world outside to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Write what is shown into the config file (see [`View::shown`]).
    SaveConfig,
    /// Tell the desktop about new messages in a room.
    Notify {
        room: RoomKey,
        title: String,
        body: String,
    },
    SignIn(accounts::SignIn),
    SignOut(usize),
    /// Remove the account of this profile, which is on disk but does not
    /// run; [`View::removed`] hears how it went.
    Remove(String),
    /// Keep this file (base64) on disk and send it to the open room.
    Upload {
        into: Conversation,
        name: String,
        data: String,
        caption: Option<String>,
    },
    /// Count an emoji in the file of favourites.
    UsedEmoji(String),
    /// Keep these drafts on disk, in place of those kept before.
    Drafts(Drafts),
    /// Keep these reminders on disk, in place of those kept before.
    Reminders(Reminders),
    /// Load the dictionaries of these languages
    /// (`checking::load`), for [`View::dictionaries_loaded`].
    LoadSpelling(Vec<String>),
    /// Ask the LanguageTool server ([`checking::Request::send`]), for
    /// [`View::grammar_result`].
    CheckGrammar(checking::Request),
    /// Add this word to the file of words never marked (`words.txt`).
    IgnoreWord(String),
}

/// A phone (or another app) the homeserver sends an account's push
/// notifications to.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PushTarget {
    pub app_id: String,
    pub pushkey: String,
    /// The app's name, as it registered.
    pub app: String,
    /// The device's name, as it registered.
    pub device: String,
    /// What it is called on the screen: its device's name, else its app
    /// id.
    pub name: String,
    /// This phone's own (the token this app registered).
    pub this_device: bool,
}

words!(PushTarget { app, device, name; app_id, pushkey, this_device });

/// Something marked in the message box: a word misspelled, or what
/// LanguageTool found.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Mark {
    /// Where it is in the text (UTF-16 units).
    pub start: usize,
    pub end: usize,
    pub word: String,
    /// What LanguageTool says is wrong; none for a misspelled word.
    pub message: Option<String>,
    /// What to put there instead, best first.
    pub suggestions: Vec<String>,
    /// A misspelled word, which can be ignored for good.
    pub spelling: bool,
}

// What LanguageTool says (a server's words); the word is the user's own,
// of the text the marks are in.
words!(Mark { message, suggestions; start, end, word, spelling });

/// How many misspelled words get suggestions (each is a search of the
/// dictionaries).
const SUGGESTED: usize = 8;

/// What the app was last told, to tell it only what changed.
#[derive(Default)]
struct Told {
    /// With what each counts for on the icon, which the rooms change.
    accounts: Vec<AccountShown>,
    rooms: Vec<RoomEntry>,
    /// The room list's lines, as they were before they were cleaned.
    lines: Vec<Line>,
    opened: (Option<RoomKey>, Option<String>),
    next_unread: Option<RoomKey>,
    catch_up: Option<Progress>,
    reminders_due: usize,
    /// None until the rooms were listed.
    alarms: Option<Vec<mothrix_core::reminders::Alarm>>,
    settings: Option<Settings>,
    /// What the settings were made of: the same again, they are not
    /// made again.
    settings_of: Option<SettingsOf>,
}

/// What [`View::settings`] makes them of (the shortcuts stay as the
/// config gave them).
struct SettingsOf {
    prefs: Prefs,
    sections: OwnSections,
    account_filter: Option<usize>,
    unread_only: bool,
    themes: ThemeChoice,
    front_end: FrontEnd,
}

impl SettingsOf {
    /// Whether `view`'s settings are made of these.
    fn is_of(&self, view: &View) -> bool {
        self.prefs == view.state.prefs
            && self.sections == view.state.sections
            && self.account_filter == view.state.account_filter
            && self.unread_only == view.state.unread_only
            && self.themes == view.themes
            && self.front_end == view.front_end
    }
}

/// The screens' last question of each kind whose answer comes later,
/// with what it was about. An answer is told with the number of the
/// question it answers (`asked`, the screens chose it), and with 0 where
/// it answers none of these (a room's details sent again for another
/// room, a search's answer for other words): the screens take only the
/// answer to their last question of a kind (`ui/src/protocol.ts`).
#[derive(Default)]
struct Asked {
    /// What was looked for, and in which room (its key; none: everywhere).
    search: Option<(u64, String, Option<RoomKey>)>,
    /// Whose details.
    details: Option<(u64, RoomKey)>,
    /// Whose versions (an event id of the open room).
    history: Option<(u64, String)>,
    /// Whose file (an event id).
    media: Option<(u64, String)>,
    /// By account (its profile: an account's place changes when one
    /// before it goes).
    pushers: HashMap<String, u64>,
    /// The last asking for the open polls; none before the first, and
    /// what comes then answers nothing.
    polls: u64,
    /// The last asking for the reminders: the list is told again with
    /// it when a reminder changed. None before the first.
    reminders: u64,
}

impl Asked {
    /// The number of the question `about` answers, if it is the last.
    fn answers<T: PartialEq>(question: &Option<(u64, T)>, about: &T) -> u64 {
        match question {
            Some((asked, of)) if of == about => *asked,
            _ => 0,
        }
    }
}

pub struct View {
    /// What core keeps of the accounts and rooms.
    state: ClientState,
    pictures: HashMap<String, String>,
    /// The rooms' pictures by room key (`data:` addresses), and which
    /// picture (`mxc://`) was asked for each.
    avatars: HashMap<String, String>,
    avatars_asked: HashMap<RoomKey, String>,
    /// The accounts (user ids) whose own picture was asked for.
    own_asked: HashSet<String>,
    /// Pictures asked for that did not come, by room key or user id: how
    /// often, and when to ask again (none: asked, or given up on).
    avatars_missed: HashMap<String, (u32, Option<std::time::Instant>)>,
    verify: Option<VerifyState>,
    sign_in: SignIn,
    problems: Vec<Problem>,
    told: Told,
    events: Vec<Event>,
    effects: Vec<Effect>,
    /// Commands that came up outside an action (a room to show once it
    /// is listed).
    later: Vec<Command>,
    emoji_usage: emoji::Usage,
    /// Which theme is shown, and what the config keeps of it.
    themes: ThemeChoice,
    /// The spelling languages, for tidying what is typed for LanguageTool:
    /// those chosen, then (on the desktop) those whose dictionaries
    /// loaded, as the terminal has them.
    dictionaries: Vec<String>,
    /// Checking the message box (the dictionaries on the desktop,
    /// LanguageTool where a server is set).
    checking: checking::Checking,
    /// The `check` that asked about the text being checked, told with
    /// every `checked` about it.
    checked_for: u64,
    /// The screens' last questions whose answers come later.
    asked: Asked,
    /// Where the time comes from, for the reminders: this device's
    /// clock, or the moment a test names.
    clock: Clock,
    /// The dictionaries were said to be missing.
    told_missing: bool,
    /// The push token this app registered (its pusher's key).
    push_token: Option<String>,
    /// The open room was told that someone writes ([`Action::Typing`]).
    typing: bool,
    /// The rooms left here and not opened since: listed until the server
    /// says otherwise, but no draft is kept for them any more.
    left: HashSet<RoomKey>,
    shortcuts: Vec<Shortcut>,
    /// Which screens these are: their preferences' rows differ.
    front_end: FrontEnd,
    /// The settings of the rooms whose details came, by room key: what
    /// a change of them is checked against.
    room_settings: HashMap<RoomKey, RoomSettings>,
}

/// What may be done in a room beyond talking, as its info shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Admin {
    /// Who may join, the history, encryption, each permission.
    pub settings: Vec<SettingsRow>,
    /// What may be done to each member, the invited and the banned
    /// among them, and to ourselves.
    pub members: Vec<MemberOffers>,
    /// Who is banned and may be let back in by us.
    pub banned: Vec<RoomMember>,
    /// What the server of the room's account offers
    /// ([`ClientState::room_features`], by its key): whether its info
    /// speaks of encryption and offers its notification setting.
    pub features: Features,
}

// The rows are ours; the questions name people.
words!(Admin { members, banned; settings, features });

/// What may be done to one person of a room's info: their role and what
/// we may make them (none where we may not change it), the rest of what
/// is offered ([`member::offered`]) and what is asked before it
/// ([`member::questions`], by what it is asked before: `remove`, `ban`).
/// `listed`: their role as the list of members shows it beside them,
/// as the terminal does ([`RoomSettings::listed_role`]: nothing for a
/// plain member); `role` names it also then ("member"), as the choices
/// do.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MemberOffers {
    pub user_id: String,
    pub listed: String,
    pub role: String,
    pub roles: Vec<RoleChoice>,
    pub can: member::Offered,
    pub ask: BTreeMap<member::Act, member::Question>,
}

// The roles are ours, made of the levels.
words!(MemberOffers { ask; user_id, listed, role, roles, can });

impl View {
    /// For these accounts (in the config's order), with the config file's
    /// names, sections and settings.
    pub fn new(mut accounts: Vec<Account>, problems: Vec<Problem>, config: &Config) -> Self {
        config.name_accounts(&mut accounts);
        let account_filter = config.account_filter(&accounts);
        let mut state = ClientState::new(accounts);
        state.account_filter = account_filter;
        state.unread_only = config.unread_only;
        // What was typed by hand tidied, as the terminal reads it.
        state.prefs = config.prefs.tidied(&config.dictionaries());
        state.sections = OwnSections::new(config.sections.clone());
        state.folded = Folds::new(config.folded.iter().cloned());
        let mut view = Self {
            state,
            themes: ThemeChoice::of(config).0,
            dictionaries: config.dictionaries(),
            pictures: HashMap::new(),
            avatars: HashMap::new(),
            avatars_asked: HashMap::new(),
            own_asked: HashSet::new(),
            avatars_missed: HashMap::new(),
            verify: None,
            sign_in: SignIn::default(),
            problems,
            told: Told::default(),
            events: Vec::new(),
            effects: Vec::new(),
            later: Vec::new(),
            emoji_usage: emoji::Usage::default(),
            room_settings: HashMap::new(),
            checking: checking::Checking::default(),
            checked_for: 0,
            asked: Asked::default(),
            clock: Clock::Wall,
            told_missing: false,
            typing: false,
            left: HashSet::new(),
            push_token: None,
            shortcuts: shortcuts(config),
            front_end: FrontEnd::Iphone,
        };
        // The app gets these with the snapshot.
        view.told.accounts = view.accounts_shown();
        view.told.rooms = view.state.rooms.clone();
        view.told.lines = view.state.sidebar("").lines();
        view.told.settings = Some(view.settings());
        view.told.settings_of = Some(view.settings_of());
        view
    }

    /// What may be done in the room of `details`: its settings' rows,
    /// what may be done to each person (ourselves among them), who is
    /// banned and may be let back.
    fn admin(&self, details: &RoomDetails) -> Admin {
        let settings = &details.settings;
        let me = self
            .state
            .rooms
            .iter()
            .find(|room| room.id == details.room)
            .and_then(|room| self.state.accounts.get(room.account))
            .map_or("", |account| account.user_id.as_str());
        let features = self.state.room_features(&details.room);
        let members: Vec<MemberOffers> = details
            .members
            .iter()
            .map(|person| {
                let can = member::offered(details, person, me, features);
                MemberOffers {
                    user_id: person.user_id.clone(),
                    listed: settings.listed_role(person.level),
                    role: settings.role_name(person.level),
                    roles: if can.role {
                        settings.roles(person.level, person.user_id == me)
                    } else {
                        Vec::new()
                    },
                    can,
                    ask: member::questions(can, &person.name),
                }
            })
            .collect();
        Admin {
            settings: settings.rows(features),
            banned: details
                .members
                .iter()
                .zip(&members)
                .filter(|(person, offers)| person.banned && offers.can.let_back)
                .map(|(person, _)| person.clone())
                .collect(),
            members,
            features,
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            accounts: shown(self.accounts_shown()),
            rooms: shown(self.rooms_shown()),
            lines: self.lines(),
            open_room: self.state.open_room.clone(),
            thread: self.state.open_thread.clone(),
            pinned: self.state.pinned_view(),
            next_unread: self.next_unread(),
            catch_up: shown(self.state.catch_up()),
            items: self.messages(),
            pictures: self.pictures.clone(),
            avatars: self.avatars.clone(),
            link_previews: shown(self.state.link_previews.clone()),
            settings: self.settings(),
            verify: shown(self.verify.clone()),
            sign_in: shown(self.sign_in.clone()),
            problems: shown(self.problems.clone()),
            favourites: self.favourites(),
            emoji: emoji::groups(),
            formats: formats(),
            draft: self.draft_shown(),
            reminders_due: self.state.reminders_due(self.clock.secs()),
        }
    }

    /// What the config file keeps of what is shown.
    pub fn shown(&self) -> Shown<'_> {
        self.state.shown()
    }

    fn lines(&self) -> Cleaned<Vec<Line>> {
        shown(self.state.sidebar("").lines())
    }

    fn settings_of(&self) -> SettingsOf {
        SettingsOf {
            prefs: self.state.prefs.clone(),
            sections: self.state.sections.clone(),
            account_filter: self.state.account_filter,
            unread_only: self.state.unread_only,
            themes: self.themes.clone(),
            front_end: self.front_end,
        }
    }

    fn settings(&self) -> Settings {
        Settings {
            prefs: self.state.prefs.clone(),
            rows: pref_rows::rows(&self.state.prefs, &self.state.sections, self.front_end),
            section_rows: self.state.sections.rows(&self.state.prefs),
            account_filter: self.state.account_filter,
            unread_only: self.state.unread_only,
            shortcuts: self.shortcuts.clone(),
            theme: self.themes.shown().clone(),
            themes: self.themes.names().into_iter().map(str::to_owned).collect(),
        }
    }

    /// The dictionaries came (`checking::load`); those for languages no
    /// longer chosen are dropped.
    pub fn dictionaries_loaded(&mut self, loaded: checking::Loaded) {
        if !self
            .checking
            .dictionaries_loaded(&self.state.prefs, &loaded)
        {
            return;
        }
        self.dictionaries = loaded.languages.clone();
        if !loaded.missing.is_empty() && self.state.prefs.spellcheck && !self.told_missing {
            self.told_missing = true;
            self.notice(format!(
                "No dictionary for {}: spelling is not checked in it.",
                loaded.missing.join(", ")
            ));
        }
        if let Some(problem) = loaded.problem {
            self.notice(format!("Spell check: {problem}"));
        }
        self.tell_checked(false);
    }

    /// The words never marked, from the file.
    pub fn set_ignored_words(&mut self, words: HashSet<String>) {
        self.checking.set_ignored(words);
    }

    /// LanguageTool's answer about `text` (an answer about anything but
    /// the latest asked is dropped).
    pub fn grammar_result(
        &mut self,
        text: String,
        result: Result<Vec<mothrix_core::model::GrammarMatch>, String>,
    ) {
        if let Some(said) = self.checking.answered(text, result) {
            self.notice(said);
        }
        self.tell_checked(false);
    }

    /// Tell the screens what is marked in the text last checked, where
    /// that changed or they `asked`, and ask LanguageTool about it where
    /// that is due.
    fn tell_checked(&mut self, asked: bool) {
        let Some(text) = self.checking.text().map(String::from) else {
            return;
        };
        let looked = self.checking.look(&self.state.prefs, &self.state.members);
        // The iPhone corrects by itself, as its keyboard is set: it has no
        // LanguageTool rows, and a server set before is never asked.
        if self.front_end != FrontEnd::Iphone
            && let Some(request) = self.checking.take_request(&self.state.prefs)
        {
            self.effects.push(Effect::CheckGrammar(request));
        }
        if looked.is_none() && !asked {
            return;
        }
        let marks = self
            .checking
            .with_suggestions(SUGGESTED)
            .into_iter()
            .map(|mark| Mark {
                start: units_at(&text, mark.start),
                end: units_at(&text, mark.end),
                word: mark.word,
                message: mark.message,
                suggestions: mark.suggestions,
                spelling: mark.spelling,
            })
            .collect();
        self.events.push(Event::Checked {
            asked: self.checked_for,
            text,
            marks: shown(marks),
        });
    }

    /// The name of the theme chosen, for the config file: empty when
    /// none is (`ThemeChoice::saved`).
    pub fn theme_name(&self) -> &str {
        self.themes.saved()
    }

    /// The themes other programs keep (Omarchy's, the themes folder's,
    /// `theme_files::all`), as they are now: the theme shown follows them
    /// (`ThemeChoice::follow`).
    pub fn follow_themes(&mut self, followed: Vec<Palette>) {
        if self.themes.follow(followed) {
            // Names take the new colours.
            self.tell_items();
        }
    }

    /// When the room list changes by itself next
    /// ([`ClientState::lingering_until`]).
    pub fn lingering_until(&self) -> Option<std::time::Instant> {
        self.state.lingering_until()
    }

    fn next_unread(&self) -> Option<RoomKey> {
        // Not offered (the preference): none to name.
        if !self.state.prefs.next_unread_button {
            return None;
        }
        self.state.next_unread().map(|room| room.id.clone())
    }

    fn open_entry(&self) -> Option<&RoomEntry> {
        let open = self.state.open_room.as_ref()?;
        self.state.rooms.iter().find(|room| room.id == *open)
    }

    /// What changed since the last call, in order: first what differs
    /// from what the app was told (the accounts, the room list, what is
    /// open, the settings), then the rest as it came.
    ///
    /// When another conversation is shown (a room, a thread of it, none),
    /// `opened` says so first, and its timeline follows right after it
    /// (empty while the account has sent none): a screen switches only on
    /// `opened` and takes the timeline after it as the whole
    /// conversation. Timelines that came before it in this round are
    /// left out: they were of the conversation shown before, or older
    /// than the one told.
    pub fn take_events(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        let accounts = self.accounts_shown();
        if accounts != self.told.accounts {
            self.told.accounts = accounts.clone();
            events.push(Event::Accounts {
                accounts: shown(accounts),
            });
        }
        if self.state.rooms != self.told.rooms {
            self.told.rooms = self.state.rooms.clone();
            events.push(Event::Rooms {
                rooms: shown(self.rooms_shown()),
            });
        }
        let lines = self.state.sidebar("").lines();
        if lines != self.told.lines {
            self.told.lines = lines.clone();
            events.push(Event::Sidebar {
                lines: shown(lines),
            });
        }
        let opened = (self.state.open_room.clone(), self.state.open_thread.clone());
        let switched = opened != self.told.opened;
        if switched {
            // Joined again, perhaps: its drafts are kept again.
            if let Some(room) = &opened.0 {
                self.left.remove(room);
            }
            self.told.opened = opened.clone();
            events.push(Event::Opened {
                room: opened.0,
                thread: opened.1,
                pinned: self.state.pinned_view(),
                draft: self.draft_shown(),
            });
            events.extend(self.timeline());
        }
        let next_unread = self.next_unread();
        if next_unread != self.told.next_unread {
            self.told.next_unread = next_unread.clone();
            events.push(Event::NextUnread { room: next_unread });
        }
        let catch_up = self.state.catch_up();
        if catch_up != self.told.catch_up {
            self.told.catch_up = catch_up.clone();
            events.push(Event::CatchUp {
                pass: shown(catch_up),
            });
        }
        let due = self.state.reminders_due(self.clock.secs());
        if due != self.told.reminders_due {
            self.told.reminders_due = due;
            events.push(Event::RemindersDue { due });
            // What a list of them says of each ("due since") changed too.
            self.reminders_changed();
        }
        if let Some(alarms) = self.state.reminder_alarms(self.clock.secs())
            && self.told.alarms.as_ref() != Some(&alarms)
        {
            events.push(Event::ReminderAlarms {
                alarms: alarms
                    .iter()
                    .cloned()
                    .map(|alarm| AlarmShown {
                        room: alarm.room,
                        thread: alarm.thread,
                        event_id: alarm.event_id,
                        at: alarm.at,
                        title: shown(alarm.title),
                        body: shown(alarm.body),
                    })
                    .collect(),
            });
            self.told.alarms = Some(alarms);
        }
        if !self
            .told
            .settings_of
            .as_ref()
            .is_some_and(|of| of.is_of(self))
        {
            self.told.settings_of = Some(self.settings_of());
            let settings = self.settings();
            if self.told.settings.as_ref() != Some(&settings) {
                self.told.settings = Some(settings.clone());
                events.push(Event::Settings(Box::new(settings)));
            }
        }
        events.extend(
            std::mem::take(&mut self.events)
                .into_iter()
                .filter(|event| !(switched && matches!(event, Event::Timeline { .. }))),
        );
        // The message looked for is loaded: the screens go to it. Asked
        // here, after what is open was told: a jump the account answered
        // before another room was opened is not that room's.
        if let Some(event_id) = self.state.take_found_jump() {
            events.push(Event::Reveal { event_id });
        }
        events
    }

    /// Commands for the accounts that came up outside an action.
    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.later)
    }

    /// What is to be done outside since the last call, in order.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        let mut effects = std::mem::take(&mut self.effects);
        if std::mem::take(&mut self.state.drafts_dirty) {
            effects.push(Effect::Drafts(self.state.drafts.clone()));
        }
        if std::mem::take(&mut self.state.reminders_dirty) {
            effects.push(Effect::Reminders(self.state.reminders.clone()));
        }
        if std::mem::take(&mut self.state.config_dirty) {
            effects.push(Effect::SaveConfig);
        }
        effects
    }

    /// A line for the user, from outside an action.
    pub fn say(&mut self, text: &str) {
        self.notice(text);
    }

    fn notice(&mut self, text: impl Into<String>) {
        self.events.push(Event::Notice {
            text: shown(text.into()),
        });
    }

    /// The app emptied its message box when it sent this, and it was not
    /// sent: the text goes back to the box of `place` (an answer's and a
    /// changed message's too, as a message). A file it copied for
    /// sending goes ([`not_taken`]).
    fn give_back(&mut self, action: Action, place: &Place) {
        match (action, place.room.clone()) {
            (
                Action::Send { text, mentions }
                | Action::Reply { text, mentions, .. }
                | Action::Edit { text, mentions, .. },
                Some(room),
            ) => self.events.push(Event::NotSent {
                room,
                thread: place.thread.clone(),
                text,
                mentions: shown(mentions),
            }),
            // (Said already, by who refused it.)
            (Action::CreatePoll { asked, .. }, _) => self.events.push(Event::PollMade {
                asked,
                problem: Some("The conversation it was written for is not shown.".to_owned()),
            }),
            (Action::SendVoice { path, .. } | Action::UploadPath { path, .. }, _) => {
                not_taken(&path);
            }
            _ => {}
        }
    }

    /// The conversation shown, as an action names it.
    #[cfg(test)]
    fn place_shown(&self) -> Place {
        Place {
            room: self.state.open_room.clone(),
            thread: self.state.open_thread.clone(),
        }
    }

    /// A command line from the message box (`text` as typed, read by
    /// [`Composed`]). What the screens have no button of their own for
    /// in the box is carried out as the terminal does it: `/recover KEY`
    /// (what the settings' "Enter recovery key" does, for the open
    /// room's account). The rest is refused, and the text is given back
    /// to the box of `place`, where it was typed, to be put right (or
    /// sent with `//`).
    fn command(&mut self, text: &str, name: &str, argument: &str, place: &Place) -> Vec<Command> {
        let key = argument.trim();
        // In whatever case it is typed, as core reads it
        // (`Composed::holds_secret`).
        let recover = name.eq_ignore_ascii_case("recover");
        if recover && !key.is_empty() && !self.state.active_features(None).encryption {
            // Nothing of the key is given back: it would stay on the screen.
            self.notice(features::NOT_ON_ISERV);
            return Vec::new();
        }
        if recover && !key.is_empty() {
            self.notice("Checking the recovery key…");
            return vec![Command::Recover(key.to_owned())];
        }
        // Never a word of what may be a recovery key on the screen.
        let begins_recover = name
            .get(..7)
            .is_some_and(|start| start.eq_ignore_ascii_case("recover"));
        self.notice(match begins_recover {
            true => "Which recovery key? /recover KEY".to_owned(),
            false => "No such command here (a message that starts with a slash: type //). \
                      There are: /me, /recover."
                .to_owned(),
        });
        self.give_back(
            Action::Send {
                text: text.to_owned(),
                mentions: Vec::new(),
            },
            place,
        );
        Vec::new()
    }

    /// The app got or lost the keyboard.
    pub fn focus(&mut self, focused: bool) {
        self.state.focused = focused;
    }

    /// The emoji the user takes most.
    pub fn set_emoji_usage(&mut self, emoji: emoji::Usage) {
        self.emoji_usage = emoji;
    }

    /// These are the desktop GUI's screens, not the iPhone's: their
    /// preferences' rows are the desktop's.
    pub fn on_desktop(&mut self) {
        self.front_end = FrontEnd::Desktop;
    }

    /// The drafts kept on disk.
    pub fn set_drafts(&mut self, drafts: Drafts) {
        self.state.drafts = drafts;
    }

    /// The reminders kept on disk.
    pub fn set_reminders(&mut self, reminders: Reminders) {
        self.state.reminders = reminders;
    }

    /// Say once which reminders came due, and tell the desktop where
    /// core says so ([`ClientState::reminders_told`]). The loop that
    /// runs the view calls this in every round, and wakes for the next
    /// one due ([`View::reminder_wait`]). It reads the list of reminders
    /// and the clock, never an account's store, so it need not wait
    /// while the accounts are paused (the iPhone app in the background).
    pub fn tell_reminders(&mut self) {
        let Some(told) = self.state.reminders_told(self.clock.secs()) else {
            return;
        };
        self.notice(told.line.clone());
        if let (true, Some(room)) = (told.notify, told.room) {
            self.effects.push(Effect::Notify {
                room,
                title: "Reminder".to_owned(),
                body: told.line,
            });
        }
    }

    /// How long until the next reminder is due, a minute at most (the
    /// device may have slept meanwhile, which a timer does not count);
    /// none without one to wait for.
    pub fn reminder_wait(&self) -> Option<std::time::Duration> {
        let now = self.clock.secs();
        let due = self.state.reminders.next_due(now)?;
        Some(std::time::Duration::from_secs(
            (due - now).clamp(1, 60).unsigned_abs(),
        ))
    }

    /// The reminders as a screen lists them, to the last `list_reminders`.
    fn tell_reminder_list(&mut self) {
        self.events.push(Event::Reminders {
            asked: self.asked.reminders,
            reminders: shown(self.clock.rows(&self.state)),
        });
    }

    /// A reminder was made, put to another time or dismissed: a screen
    /// that asked for the list gets it again.
    fn reminders_changed(&mut self) {
        if self.asked.reminders != 0 {
            self.tell_reminder_list();
        }
    }

    /// The time a reminder is asked for, with what it is called: the
    /// typed one, `at`, as core reads it now, else the one `when` names
    /// among those offered now. None, and a line that says why, where
    /// the text is read as no time, where the time named is not offered
    /// any more (later today, asked before nine in the evening and
    /// taken after), and where neither was given.
    fn reminder_time(&mut self, when: &str, at: Option<&str>) -> Option<Typed> {
        if let Some(text) = at {
            return match self.clock.typed(text) {
                Ok(typed) => Some(typed),
                Err(why) => {
                    self.notice(format!("No reminder. {why}"));
                    None
                }
            };
        }
        if when.is_empty() {
            self.notice("No reminder: no time was given.");
            return None;
        }
        let choice = When::from_key(when).and_then(|when| {
            self.clock
                .choices()
                .into_iter()
                .find(|choice| choice.key == when.key())
        });
        if choice.is_none() {
            self.notice("No reminder: that time is not offered any more.");
        }
        choice.map(|choice| Typed {
            due: choice.due,
            when: choice.when,
        })
    }

    /// Keep `text` as the draft of `room` (and `thread`); none where it
    /// may not be kept (nothing written, a secret). Kept on disk where
    /// it changed.
    fn keep_draft(&mut self, room: Option<&RoomKey>, thread: Option<&str>, text: &str) {
        let Some(room) = room else { return };
        // Told late (a box closing after its room was left or its account
        // signed out): nothing is kept for a room that is gone, which
        // nothing would ever take away. Emptied, it may go.
        let gone =
            self.left.contains(room) || !self.state.rooms.iter().any(|entry| entry.id == *room);
        if gone && !text.is_empty() {
            return;
        }
        if self.state.drafts.keep(room, thread, text) {
            self.state.drafts_dirty = true;
        }
    }

    /// The draft of the conversation shown, for its message box (empty:
    /// none, or no conversation).
    fn draft_shown(&self) -> String {
        let Some(room) = &self.state.open_room else {
            return String::new();
        };
        let thread = self.state.open_thread.as_deref();
        self.state
            .drafts
            .get(room, thread)
            .unwrap_or_default()
            .to_owned()
    }

    fn favourites(&self) -> Vec<String> {
        self.emoji_usage.favourites(24)
    }

    fn used_emoji(&mut self, emoji: String) {
        self.emoji_usage.note(&emoji);
        self.effects.push(Effect::UsedEmoji(emoji));
        self.events.push(Event::Favourites {
            emoji: self.favourites(),
        });
    }

    /// A line from a sign-in under way.
    pub fn sign_in_progress(&mut self, line: String) {
        self.sign_in.lines.push(line);
        self.events.push(Event::SignIn(shown(self.sign_in.clone())));
    }

    /// A sign-in came to an end: the new account, or what went wrong.
    pub fn sign_in_done(&mut self, result: Result<Account, String>) {
        match result {
            Ok(account) => {
                self.notice(format!("Signed in as {}.", account.user_id));
                self.state.accounts.push(account);
                self.sign_in = SignIn::default();
                self.state.config_dirty = true;
            }
            Err(error) => {
                self.sign_in.busy = false;
                self.sign_in.error = Some(error);
            }
        }
        self.events.push(Event::SignIn(shown(self.sign_in.clone())));
    }

    /// Whether the action's account is there.
    fn has_account(&self, account: usize) -> bool {
        account < self.state.accounts.len()
    }

    /// Do what the app asked, begun at `place`: what goes into the
    /// conversation ([`Action::writes_into_conversation`]) only if that is still
    /// the one shown here, so that nothing begun in one chat is sent into
    /// another opened meanwhile, nor a message of the room into a thread
    /// of it.
    pub fn act_in(&mut self, action: Action, place: &Place) -> Vec<Command> {
        // A link is looked up for the room its message was seen in (the
        // thread makes no difference to whom is asked), and the room is
        // told who writes in it, or neither at all, and without a word:
        // nobody sent anything.
        if matches!(action, Action::PreviewLink { .. } | Action::Typing { .. })
            && (self.state.open_room.is_none() || self.state.open_room != place.room)
        {
            return Vec::new();
        }
        if action.writes_into_conversation()
            && (self.state.open_room != place.room || self.state.open_thread != place.thread)
        {
            self.notice("Not sent: another chat was opened meanwhile.");
            self.give_back(action, place);
            return Vec::new();
        }
        // A message is read for forwarding where it is shown: one seen
        // in another conversation (the question where to was answered
        // after Rust opened this one) is not there, or another is.
        if matches!(action, Action::Forward { .. })
            && (self.state.open_room != place.room || self.state.open_thread != place.thread)
        {
            self.notice("Not forwarded: another chat was opened meanwhile.");
            return Vec::new();
        }
        // A pin is for the message pressed, in its room: Rust pins what
        // it is told in the room it follows. (Among the pinned messages
        // too, where nothing is written: an unpin is no writing.)
        if matches!(action, Action::TogglePin { .. })
            && (self.state.open_room != place.room || self.state.open_thread != place.thread)
        {
            self.notice("The pin was not changed: another chat was opened meanwhile.");
            return Vec::new();
        }
        self.act_at(action, place)
    }

    /// Do what the app asked, in the conversation shown (the tests'
    /// way: the app's actions say where they were begun). Returns the
    /// commands for the accounts.
    #[cfg(test)]
    pub fn act(&mut self, action: Action) -> Vec<Command> {
        let place = self.place_shown();
        self.act_at(action, &place)
    }

    /// Do what the app asked, begun at `place`, which is the conversation
    /// shown for what writes into it ([`View::act_in`]): a draft is kept
    /// for that one, and what is not sent goes back to its box.
    fn act_at(&mut self, action: Action, place: &Place) -> Vec<Command> {
        // What is for an account an action names goes to that one.
        let to = |account: usize, command: Command| Command::To {
            account,
            command: Box::new(command),
        };
        // What the account's server does not have (IServ mode).
        if self.offers(&action) == Some(false) {
            self.notice(features::NOT_ON_ISERV);
            return Vec::new();
        }
        // The pinned messages are for reading: nothing is written there
        // (it would not land where it seems to).
        if self.state.pinned_view() && action.writes_into_conversation() {
            self.notice("Back to the room to write: nothing is written among the pinned messages.");
            self.give_back(action, place);
            return Vec::new();
        }
        // A command line in the message box is carried out (or refused),
        // never sent; in a message being edited only a secret is one.
        let composed = match &action {
            Action::Send { text, .. } | Action::Reply { text, .. } => {
                Some((text, Composed::of(text)))
            }
            Action::Edit { text, .. } => Some((text, Composed::edited(text))),
            _ => None,
        };
        if let Some((text, Composed::Command { name, argument })) = composed {
            return self.command(text, &name, &argument, place);
        }
        match action {
            Action::Open { room } => return self.open(room),
            Action::OpenNeighbour { down } => {
                if let Some(room) = self.state.neighbour("", if down { 1 } else { -1 }) {
                    return self.open(room);
                }
            }
            Action::OpenNextUnread => {
                let step = self.state.next_unread_step();
                return self.catch_up_step(step);
            }
            Action::CatchUp { account, section } => {
                let scope = match &section {
                    Some(name) => self.state.catch_up_section(name),
                    None => account.and_then(|account| self.state.catch_up_account(account)),
                };
                match scope {
                    Some(scope) => {
                        let step = self.state.catch_up_start(scope);
                        return self.catch_up_step(step);
                    }
                    // Renamed, removed or signed out since the line was
                    // drawn.
                    None => self.notice("That is no longer in the list."),
                }
            }
            Action::CatchUpStep { step } => {
                let step = match step {
                    PassStep::Next => self.state.catch_up_next(),
                    PassStep::Skip => self.state.catch_up_skip(),
                    PassStep::Again => self.state.catch_up_again(),
                    PassStep::Stop => {
                        if let Some(stopped) = self.state.catch_up_stop() {
                            self.notice(stopped);
                        }
                        return Vec::new();
                    }
                };
                return self.catch_up_step(step);
            }
            Action::Mention {
                asked,
                text,
                cursor,
            } => {
                let before: String = text.chars().take(chars_at(&text, cursor)).collect();
                let (start, members) = match message::mention_query(&before) {
                    Some((at, query)) => {
                        let mut found = self.state.mention_matches(&query);
                        found.truncate(MENTIONS_OFFERED);
                        (units_at(&text, at), found)
                    }
                    None => (cursor, Vec::new()),
                };
                self.events.push(Event::Mentions {
                    asked,
                    text,
                    cursor,
                    start,
                    members: shown(members),
                });
            }
            Action::ForwardTargets { asked, query } => {
                let rooms = self
                    .state
                    .forward_targets(&query)
                    .into_iter()
                    .map(|room| room.id.clone())
                    .collect();
                self.events.push(Event::ForwardTargets {
                    asked,
                    query,
                    rooms,
                });
            }
            Action::FindEmoji { asked, query } => {
                let emoji = emoji::search(&query, &self.favourites())
                    .into_iter()
                    .map(|(emoji, _)| emoji.to_owned())
                    .collect();
                self.events.push(Event::FoundEmoji {
                    asked,
                    query,
                    emoji,
                });
            }
            Action::FindRoom { asked, query } => {
                let rooms = self
                    .state
                    .find_rooms(&query)
                    .into_iter()
                    .map(|room| room.id.clone())
                    .collect();
                self.events.push(Event::FoundRooms {
                    asked,
                    query,
                    rooms,
                });
            }
            Action::Changelog { asked } => {
                self.events.push(Event::Changelog {
                    asked,
                    releases: changelog(),
                });
            }
            // A view of the drafts kept: of the conversation shown what
            // its message box told last (`Action::Draft`: when typing
            // pauses, at once when emptied, and when the box goes), so
            // the keys of the last half second may be missing from it.
            Action::ListDrafts { asked } => {
                self.events.push(Event::Drafts {
                    asked,
                    drafts: shown(self.state.draft_rows()),
                });
            }
            // The accounts answer one by one; `Accounts` drops what an
            // earlier asking's bring late, so each answer is this one's.
            Action::OpenPolls { asked } => {
                self.asked.polls = asked;
                return vec![Command::OpenPolls { nth: 0 }];
            }
            Action::RemindChoices { asked } => {
                self.events.push(Event::RemindChoices {
                    asked,
                    choices: self.clock.choices(),
                    today: self.clock.today(),
                });
            }
            // The text comes back with the answer, cleaned as every
            // word a screen is given: it shows what it is told.
            Action::RemindAt { asked, text } => {
                let (when, why) = match self.clock.typed(&text) {
                    _ if text.trim().is_empty() => Default::default(),
                    Ok(typed) => (typed.when, String::new()),
                    Err(why) => (String::new(), why),
                };
                self.events.push(Event::RemindAt {
                    asked,
                    text: shown(text),
                    when,
                    why,
                });
            }
            // For the conversation the message was seen in, which the
            // action names: a reminder needs nothing of what is loaded,
            // so another conversation shown meanwhile changes nothing.
            Action::Remind { event_id, when, at } => {
                if let Some(room) = place.room.clone()
                    && let Some(choice) = self.reminder_time(&when, at.as_deref())
                {
                    let of = Conversation::new(room, place.thread.clone());
                    if self
                        .state
                        .remind(&of, &event_id, choice.due, self.clock.secs())
                    {
                        self.notice(format!("Reminder: {}.", choice.when));
                        self.reminders_changed();
                    }
                }
            }
            Action::ListReminders { asked } => {
                self.asked.reminders = asked;
                self.tell_reminder_list();
            }
            Action::DismissReminder { room, event_id } => {
                if self.state.dismiss_reminder(&room, &event_id) {
                    self.reminders_changed();
                }
            }
            Action::RescheduleReminder {
                room,
                event_id,
                when,
                at,
            } => {
                if let Some(choice) = self.reminder_time(&when, at.as_deref())
                    && self.state.reschedule_reminder(&room, &event_id, choice.due)
                {
                    self.notice(format!("Reminder: {}.", choice.when));
                    self.reminders_changed();
                }
            }
            Action::OpenReminder { room, event_id } => {
                let Some(reminder) = self.state.reminders.get(&room, &event_id).cloned() else {
                    return Vec::new();
                };
                // Nothing else opens in its place.
                if let Some(why) = self.state.reminder_gone(&room) {
                    self.notice(format!("Not opened: {why}."));
                    return Vec::new();
                }
                let Some(thread) = reminder.thread else {
                    // As a search hit: the room, and the message there.
                    let (opening, reveal) = self.state.open_hit(&room, &event_id);
                    let mut commands = self.opened(opening);
                    commands.extend(reveal);
                    return commands;
                };
                let mut commands = Vec::new();
                if self.state.open_room.as_ref() != Some(&room) {
                    commands.extend(self.open(room.clone()));
                }
                // The thread, where the room did open (an invitation
                // only asks), and the message in it, which the account
                // looks for in the thread it follows by then.
                if self.state.open_room.as_ref() == Some(&room) {
                    commands.extend(self.open_thread(thread.clone()));
                    if self.state.open_thread.as_deref() == Some(thread.as_str()) {
                        commands.push(self.state.jump_to(&event_id));
                    }
                }
                return commands;
            }
            Action::OpenDraft { room, thread } => {
                // The room, unless it is open and a thread of it is
                // asked for: opening the open room leads out of its
                // thread, which is the way to the room's own draft.
                let mut commands = Vec::new();
                if self.state.open_room.as_ref() != Some(&room) || thread.is_none() {
                    commands.extend(self.open(room.clone()));
                }
                // The thread, where the room did open (an invitation
                // only asks).
                if let Some(thread) = thread
                    && self.state.open_room.as_ref() == Some(&room)
                {
                    commands.extend(self.open_thread(thread));
                }
                return commands;
            }
            Action::AcceptInvitation { room } => {
                let opening = self.state.accept(&room);
                return self.opened(opening);
            }
            Action::Send { text, mentions } => {
                if let (Some(into), Composed::Message { text, emote }) =
                    (self.state.conversation(), Composed::of(&text))
                {
                    // Sent: no draft of it is kept.
                    self.keep_draft(Some(&into.room), into.thread.as_deref(), "");
                    self.typing = false;
                    return vec![
                        Command::Send {
                            into,
                            mentions: mothrix_core::mentions::kept(&text, mentions),
                            text,
                            emote,
                        },
                        Command::Typing(false),
                    ];
                }
            }
            // What is done to a message needs its conversation.
            Action::Reply { .. }
            | Action::Edit { .. }
            | Action::Delete { .. }
            | Action::React { .. }
            | Action::TogglePin { .. }
            | Action::OpenMedia { .. }
                if self.state.open_room.is_none() => {}
            Action::Reply {
                event_id,
                text,
                mentions,
            } => {
                if let Composed::Message { text, emote } = Composed::of(&text) {
                    let room = self.state.open_room.clone();
                    let thread = self.state.open_thread.clone();
                    self.keep_draft(room.as_ref(), thread.as_deref(), "");
                    return vec![Command::Reply {
                        event_id,
                        mentions: mothrix_core::mentions::kept(&text, mentions),
                        text,
                        emote,
                    }];
                }
            }
            Action::Edit {
                event_id,
                text,
                mentions,
            } => {
                if let Composed::Message { text, emote } = Composed::edited(&text) {
                    return vec![Command::Edit {
                        event_id,
                        mentions: mothrix_core::mentions::kept(&text, mentions),
                        text,
                        emote,
                    }];
                }
            }
            Action::Delete { event_id } => return vec![Command::Delete { event_id }],
            Action::React { event_id, key } => {
                if message::takes_emoji(&self.state.items, &event_id, &key) {
                    self.used_emoji(key.clone());
                }
                return vec![Command::React { event_id, key }];
            }
            Action::UsedEmoji { emoji } => self.used_emoji(emoji),
            // A draft belongs to the conversation it was written in, open
            // or not.
            Action::Draft { text } => {
                self.keep_draft(place.room.as_ref(), place.thread.as_deref(), &text);
            }
            Action::Check { asked, text } => {
                self.checked_for = asked;
                self.checking.typed(&text, None);
                self.tell_checked(true);
            }
            Action::IgnoreWord { word } => {
                if let Some(word) = self.checking.ignore(&word) {
                    self.effects.push(Effect::IgnoreWord(word));
                }
                self.tell_checked(false);
            }
            Action::EditHistory { asked, event_id } => {
                if let Some(open) = self.state.open_room.clone() {
                    self.asked.history = Some((asked, event_id.clone()));
                    return vec![Command::EditHistory {
                        room: open,
                        event_id,
                    }];
                }
            }
            Action::Format {
                asked,
                text,
                start,
                end,
                format,
            } => {
                let (start, end) = (chars_at(&text, start), chars_at(&text, end));
                let (text, start, end) = format::apply_to(&text, start, end, format);
                self.events.push(Event::Formatted {
                    asked,
                    start: units_at(&text, start),
                    end: units_at(&text, end),
                    text,
                });
            }
            Action::Theme { name } => {
                if self.themes.choose(&name) {
                    self.state.config_dirty = true;
                    // Names take the new theme's colours.
                    self.tell_items();
                }
            }
            Action::NextTheme => {
                self.themes.step(true);
                self.state.config_dirty = true;
                self.tell_items();
            }
            Action::Search {
                asked,
                text,
                everywhere,
            } => {
                let query = text.trim().to_owned();
                if !query.is_empty() && (everywhere || self.state.open_room.is_some()) {
                    let room = if everywhere {
                        None
                    } else {
                        self.state.open_room.clone()
                    };
                    self.asked.search = Some((asked, query.clone(), room.clone()));
                    return vec![Command::Search {
                        nth: 0,
                        query,
                        room,
                    }];
                }
            }
            Action::Reveal { event_id } if self.state.open_room.is_some() => {
                return vec![self.state.jump_to(&event_id)];
            }
            Action::Reveal { .. } => {}
            Action::ShowHit { room, event_id } => {
                // The open room again: out of its thread. The message is
                // looked for only where the hit's room opened.
                let (opening, reveal) = self.state.open_hit(&room, &event_id);
                let mut commands = self.opened(opening);
                commands.extend(reveal);
                return commands;
            }
            Action::CreatePoll {
                asked,
                question,
                answers,
                multiple,
                hidden,
            } => {
                let made = message::new_poll(&question, &answers).and_then(|poll| {
                    let into = self.state.conversation();
                    into.map(|into| (into, poll))
                        .ok_or_else(|| "Open a room first.".to_owned())
                });
                self.events.push(Event::PollMade {
                    asked,
                    problem: made.as_ref().err().cloned(),
                });
                if let Ok((into, (question, answers))) = made {
                    return vec![Command::CreatePoll {
                        into,
                        question,
                        answers,
                        multiple,
                        hidden,
                    }];
                }
            }
            Action::Vote { event_id, answer } => {
                if let Some(poll) = message::poll_of(&self.state.items, &event_id)
                    && let Some(answers) = message::vote(poll, &answer)
                {
                    return vec![Command::Vote {
                        format: poll.format,
                        poll_event_id: event_id,
                        answers,
                    }];
                }
            }
            Action::EndPoll { event_id } => {
                if let Some(poll) = message::poll_of(&self.state.items, &event_id) {
                    return vec![Command::EndPoll {
                        format: poll.format,
                        poll_event_id: event_id,
                    }];
                }
            }
            Action::TogglePin { event_id } => return vec![Command::TogglePin { event_id }],
            Action::OpenThread { event_id } => return self.open_thread(event_id),
            Action::OpenPinned => return self.open_thread(PINNED_VIEW.to_owned()),
            Action::Close => {
                let account = self.open_entry().map(|entry| entry.account);
                self.close();
                if let Some(account) = account
                    && self.has_account(account)
                {
                    return vec![to(account, Command::Close)];
                }
            }
            Action::CloseThread => {
                if self.state.leave_thread() {
                    return vec![Command::CloseThread];
                }
            }
            Action::LoadOlder if self.state.open_room.is_some() => return vec![Command::Paginate],
            Action::LoadOlder => {}
            Action::OpenMedia { asked, event_id } => {
                self.asked.media = Some((asked, event_id.clone()));
                return vec![Command::OpenMedia { event_id }];
            }
            Action::Forward { event_id, room } if self.state.open_room.is_some() => {
                let item = self
                    .state
                    .items
                    .iter()
                    .find(|item| item.event_id == event_id);
                if item.is_some_and(|item| {
                    !message::offered(item, message::Shown::Room, Features::ALL).forward
                }) {
                    self.notice("Only messages and files can be forwarded.");
                    return Vec::new();
                }
                return vec![Command::Forward { event_id, to: room }];
            }
            Action::Forward { .. } => {}
            Action::PreviewLink { url } => {
                // Of the open room: its account's homeserver is asked.
                if self.state.prefs.link_previews
                    && let Some(open) = self.state.open_room.clone()
                    && self.state.link_previews_asked.insert(url.clone())
                {
                    return vec![Command::PreviewLink { room: open, url }];
                }
            }
            // Again at every change while a message is written, so that
            // it does not time out; once when that ends (as the terminal).
            Action::Typing { text } => {
                let writing = self.state.prefs.typing_notices
                    && self.state.open_room.is_some()
                    && composed::typing(&text);
                let was_writing = std::mem::replace(&mut self.typing, writing);
                if writing || was_writing {
                    return vec![Command::Typing(writing)];
                }
            }
            Action::SendVoice {
                path,
                duration_ms,
                waveform,
            } => match self.state.conversation() {
                Some(into) => {
                    return vec![Command::SendVoice {
                        into,
                        path,
                        duration_ms,
                        waveform,
                    }];
                }
                None => {
                    not_taken(&path);
                    self.notice("Open a room first.");
                }
            },
            // The file is kept on disk first, outside: it goes into the
            // conversation shown now, whatever is shown by then.
            Action::Upload {
                name,
                data,
                caption,
            } => match self.state.conversation() {
                Some(into) => self.effects.push(Effect::Upload {
                    into,
                    name,
                    data,
                    caption,
                }),
                None => self.notice("Open a room first."),
            },
            Action::UploadPath { path, caption } => match self.state.conversation() {
                Some(into) => {
                    return vec![Command::SendFile {
                        into,
                        path,
                        caption,
                    }];
                }
                None => {
                    not_taken(&path);
                    self.notice("Open a room first.");
                }
            },

            Action::Fold { key } => {
                self.state.fold(&key);
            }
            Action::UnreadOnly { value } => self.state.set_unread_only(value),
            Action::ShowAccount { account } => self.state.show_account(account),
            Action::Favourite { room, value } => {
                if self.state.set_favourite(&room, value) {
                    return vec![Command::SetFavourite { room, value }];
                }
            }
            Action::MoveInSection { room, down } => match self.state.move_in_section(&room, down) {
                Moved::Done | Moved::Stays | Moved::NotListed => {}
                Moved::OrderTurnedOn => self.notice("Sorted by your own order now."),
                Moved::NotOwn => {
                    self.notice("Only your own sections keep an order of their rooms.");
                }
                Moved::UnreadView => self.notice("The unread view has its own order."),
            },
            Action::LowPriority { room, value } => {
                if self.state.set_low_priority(&room, value) {
                    return vec![Command::SetLowPriority { room, value }];
                }
            }
            Action::Notify { room, mode } => {
                return vec![Command::SetNotify { room, mode }];
            }
            Action::MoveToSection { room, section } => self.move_to_section(room, section),
            Action::RenameSection { from, to } => {
                if let Err(reason) = self.state.rename_section(&from, &to) {
                    self.notice(reason);
                }
            }
            Action::RemoveSection { name } => self.state.remove_section(&name),
            Action::MoveSection { name, down } => {
                if self.state.sections.move_section(&name, down) {
                    self.state.config_dirty = true;
                }
            }
            Action::KeepSectionUnread { name, keep } => self.state.keep_section_unread(&name, keep),
            Action::MarkRead { room } => return vec![Command::MarkRead { room }],
            Action::MarkUnread { room } => return vec![Command::MarkUnread { room }],
            Action::Leave { room } => {
                // Closed if open, its drafts (and its threads') gone.
                let left = self.state.leave(&room);
                self.left.insert(room);
                if left.closed {
                    self.pictures.clear();
                }
                return left.commands();
            }

            Action::RoomDetails { asked, room } => {
                self.asked.details = Some((asked, room.clone()));
                return vec![Command::RoomDetails { room }];
            }
            Action::Invite { room, user_id } => {
                return vec![Command::Invite {
                    room,
                    user_id: user_id.trim().to_owned(),
                }];
            }
            Action::Kick { room, user_id } => {
                return vec![Command::Kick { room, user_id }];
            }
            Action::Ban { room, user_id } => {
                return vec![Command::Ban { room, user_id }];
            }
            Action::Unban { room, user_id } => {
                return vec![Command::Unban { room, user_id }];
            }
            Action::SetRole {
                room,
                user_id,
                level,
            } => {
                return vec![Command::SetRole {
                    room,
                    user_id,
                    level,
                }];
            }
            Action::SetRoomSetting { room, key, value } => {
                let change = self.room_settings.get(&room).and_then(|settings| {
                    let features = self.state.room_features(&room);
                    settings.change(&room, &key, &value, features)
                });
                match change {
                    Some(command) => return vec![command],
                    None => self.notice("That cannot be set here.".to_owned()),
                }
            }
            Action::RenameRoom { room, name } => {
                return vec![Command::SetRoomName {
                    room,
                    name: name.trim().to_owned(),
                }];
            }
            Action::SetTopic { room, topic } => {
                return vec![Command::SetTopic {
                    room,
                    topic: topic.trim().to_owned(),
                }];
            }
            Action::SetAvatar {
                account,
                room,
                data,
                path,
            } => {
                let picture = match path {
                    Some(path) => std::fs::read(&path).ok().and_then(picture_in),
                    None => picture_of(&data),
                };
                let Some((data, mime)) = picture else {
                    self.notice("That is not a picture (PNG or JPEG).");
                    return Vec::new();
                };
                if let Some(room) = room {
                    return vec![Command::SetRoomAvatar { room, data, mime }];
                }
                if self.has_account(account) {
                    return vec![to(account, Command::SetOwnAvatar { data, mime })];
                }
            }
            Action::StartDm { account, user_id } if self.has_account(account) => {
                return vec![to(
                    account,
                    Command::StartDm {
                        user_id: user_id.trim().to_owned(),
                    },
                )];
            }
            Action::CreateRoom { account, name } if self.has_account(account) => {
                return vec![to(
                    account,
                    Command::CreateRoom {
                        name: name.trim().to_owned(),
                    },
                )];
            }
            Action::Join { account, target } if self.has_account(account) => {
                return vec![to(
                    account,
                    Command::Join {
                        target: target.trim().to_owned(),
                    },
                )];
            }
            Action::StartDm { .. } | Action::CreateRoom { .. } | Action::Join { .. } => {}

            Action::VerifyDevice { account } if self.has_account(account) => {
                return vec![to(account, Command::VerifyStart)];
            }
            Action::VerifyUser { user_id } => return vec![Command::VerifyUser { user_id }],
            Action::VerifyAnswer { answer } => {
                return vec![Command::Verify(match answer {
                    Answer::Accept => VerifyInput::Accept,
                    Answer::Confirm => VerifyInput::Confirm,
                    Answer::Cancel => VerifyInput::Cancel,
                })];
            }
            Action::VerifyClose => {
                let running = !matches!(
                    self.verify.take(),
                    None | Some(VerifyState::Done | VerifyState::Failed(_))
                );
                self.events.push(Event::Verify { state: shown(None) });
                if running {
                    return vec![Command::Verify(VerifyInput::Cancel)];
                }
            }
            Action::Recover { account, key } if self.has_account(account) => {
                return vec![to(account, Command::Recover(key.trim().to_owned()))];
            }
            Action::Backup { account, renew } if self.has_account(account) => {
                return vec![to(account, Command::Backup { renew })];
            }
            Action::RegisterPush {
                account,
                token,
                app_id,
                gateway,
                device,
                lang,
            } if self.has_account(account) => {
                self.push_token = Some(token.clone());
                let profile = self.state.accounts[account].profile.clone();
                return vec![to(
                    account,
                    Command::SetPusher(mothrix_core::push::Target {
                        gateway,
                        app_id,
                        pushkey: token,
                        device_name: device,
                        lang,
                        profile,
                    }),
                )];
            }
            Action::ResetIdentity { account, password } if self.has_account(account) => {
                if password.is_empty() {
                    self.notice("Your account's password is needed for that.");
                } else {
                    self.notice("Resetting your identity…");
                    return vec![to(account, Command::ResetIdentity { password })];
                }
            }
            Action::Pushers { asked, account } if self.has_account(account) => {
                let profile = self.state.accounts[account].profile.clone();
                self.asked.pushers.insert(profile, asked);
                return vec![to(account, Command::Pushers)];
            }
            Action::RemovePusher {
                account,
                app_id,
                pushkey,
            } if self.has_account(account) => {
                return vec![to(account, Command::RemovePusher { app_id, pushkey })];
            }
            Action::VerifyDevice { .. }
            | Action::Recover { .. }
            | Action::Backup { .. }
            | Action::ResetIdentity { .. }
            | Action::Pushers { .. }
            | Action::RemovePusher { .. }
            | Action::RegisterPush { .. } => {}

            Action::SignIn {
                server,
                user,
                password,
                name,
            } => self.start_sign_in(server, user, password, name),
            Action::SignOut { account } if account < self.state.accounts.len() => {
                self.effects.push(Effect::SignOut(account));
            }
            Action::SignOut { .. } => {}
            Action::RenameAccount { account, name } => {
                self.state.rename_account(account, &name);
            }
            Action::SetIserv { account, on } => {
                // The open conversation's messages offer threads or not.
                if self.state.set_iserv(account, on) {
                    self.tell_items();
                }
            }
            // Only one that is listed as not started, and may go.
            Action::RemoveAccount { profile } => {
                if self
                    .problems
                    .iter()
                    .any(|problem| problem.profile == profile && problem.removable)
                {
                    self.effects.push(Effect::Remove(profile));
                }
            }
            Action::SetPref { name, value } => {
                let messages = self.messages();
                let dictionaries = self.state.prefs.dictionaries();
                match self.state.set_pref(&name, value, &self.dictionaries) {
                    Ok(changed) => {
                        // Join and leave lines come or go, read receipts
                        // and link previews are shown or not.
                        let now = self.messages();
                        if messages != now
                            && let Some(room) = self.state.open_room.clone()
                        {
                            self.events.push(Event::Timeline {
                                room,
                                thread: self.state.open_thread.clone(),
                                items: now,
                            });
                        }
                        if changed.pictures_off {
                            self.pictures.clear();
                        }
                        if dictionaries != self.state.prefs.dictionaries() {
                            // Until (on the desktop) they have loaded.
                            self.dictionaries = self.state.prefs.dictionaries();
                            self.told_missing = false;
                            self.effects
                                .push(Effect::LoadSpelling(self.state.prefs.dictionaries()));
                        }
                        // Checked again as the settings are now (another
                        // LanguageTool server forgets what the last said).
                        self.tell_checked(false);
                        let mut commands = self.ask_avatars();
                        if changed.stop_typing {
                            self.typing = false;
                            commands.push(Command::Typing(false));
                        }
                        return commands;
                    }
                    Err(problem) => self.notice(problem),
                }
            }
        }
        Vec::new()
    }

    /// A picture (of a room by its key, of an account by its user id) did
    /// not come, for want of a network perhaps: asked for again in half a
    /// minute, then after twice as long each time, an hour at most.
    fn avatar_missed(&mut self, whose: String) {
        let (tries, again) = self.avatars_missed.entry(whose).or_default();
        let wait = std::time::Duration::from_secs((30 << (*tries).min(7)).min(3600));
        *tries += 1;
        *again = Some(std::time::Instant::now() + wait);
    }

    /// How long until a picture that did not come is asked for again;
    /// none without one. The loop that runs the view wakes then.
    pub fn avatars_wait(&self) -> Option<std::time::Duration> {
        let next = self.avatars_missed.values().filter_map(|(_, at)| *at).min();
        next.map(|at| at.saturating_duration_since(std::time::Instant::now()))
    }

    /// Ask again for the pictures whose time has come ([`View::avatars_wait`]).
    pub fn retry_avatars(&mut self) {
        let now = std::time::Instant::now();
        let mut any = false;
        for (whose, (_, again)) in &mut self.avatars_missed {
            if again.is_some_and(|at| at <= now) {
                *again = None;
                any = true;
                self.avatars_asked.remove(&RoomKey::from(whose.as_str()));
                self.own_asked.remove(whose);
            }
        }
        if any {
            let asked = self.ask_avatars();
            self.later.extend(asked);
        }
    }

    /// Ask for the rooms' pictures not asked for yet, or changed since,
    /// while the room list shows them.
    fn ask_avatars(&mut self) -> Vec<Command> {
        if self.state.prefs.avatars != "pictures" {
            return Vec::new();
        }
        let mut commands = Vec::new();
        // The accounts' own pictures: all asked again when one is new.
        if self
            .state
            .accounts
            .iter()
            .any(|account| !self.own_asked.contains(&account.user_id))
        {
            self.own_asked
                .extend(self.state.accounts.iter().map(|a| a.user_id.clone()));
            commands.push(Command::OwnAvatar);
        }
        for room in &self.state.rooms {
            if let Some(url) = &room.avatar
                && self.avatars_asked.get(&room.id) != Some(url)
            {
                self.avatars_asked.insert(room.id.clone(), url.clone());
                commands.push(Command::RoomAvatar {
                    room: room.id.clone(),
                });
            }
        }
        commands
    }

    /// Show a room (by its key).
    fn open(&mut self, room: RoomKey) -> Vec<Command> {
        // Again: out of a thread, back to the room.
        let opening = self.state.open(&room);
        self.opened(opening)
    }

    /// What follows from a step of the pass through unread chats: its
    /// room shown, or what came of it said. A step of a pass that is no
    /// more (two presses, the second after it ended) says nothing: the
    /// pass told as gone ([`Event::CatchUp`]) says it.
    fn catch_up_step(&mut self, step: Step) -> Vec<Command> {
        match &step {
            Step::Open(room) => return self.open(room.clone()),
            Step::NoPass => {}
            Step::Skipped(_) | Step::Ended(_) | Step::Nothing(_) => {
                if let Some(said) = step.notice() {
                    self.notice(said);
                }
            }
        }
        Vec::new()
    }

    /// Show a room nobody tapped just now (one the account says to go
    /// to, one that waited to be listed): an invitation is never joined
    /// this way.
    fn show(&mut self, room: RoomKey) -> Vec<Command> {
        let opening = self.state.show(&room);
        self.opened(opening)
    }

    /// What follows from opening a room here.
    fn opened(&mut self, opening: Opening) -> Vec<Command> {
        // An invitation is not joined by one tap (on the list, or on the
        // notification "X invited you"): the second one joins.
        if let Opening::Invitation { name } = &opening {
            self.notice(format!(
                "{name} is an invitation: open it again to join it."
            ));
        }
        // Its (still empty) timeline follows `opened` (`take_events`).
        if let Opening::Opened { .. } = opening {
            self.pictures.clear();
        }
        opening.commands()
    }

    fn close(&mut self) {
        self.state.close();
        self.pictures.clear();
    }

    /// Whether the account `action` is for offers it ([`Features`]: not
    /// in IServ mode); none for an action that needs nothing of it.
    fn offers(&self, action: &Action) -> Option<bool> {
        let of = |account: &usize| self.state.features(*account);
        Some(match action {
            Action::Notify { room, .. } => self.state.room_features(room).room_notify,
            Action::StartDm { account, .. } | Action::CreateRoom { account, .. } => {
                of(account).new_chats
            }
            Action::VerifyDevice { account }
            | Action::Recover { account, .. }
            | Action::Backup { account, .. }
            | Action::ResetIdentity { account, .. } => of(account).encryption,
            // Someone of the open room's info.
            Action::VerifyUser { .. } => self.state.active_features(None).encryption,
            // A thread started at a message without one.
            Action::OpenThread { event_id } => {
                let started = self
                    .state
                    .items
                    .iter()
                    .find(|item| item.event_id == *event_id)
                    .is_none_or(|item| item.thread.is_some());
                started || self.state.active_features(None).new_threads
            }
            _ => return None,
        })
    }

    /// The accounts as the screens are told them.
    fn accounts_shown(&self) -> Vec<AccountShown> {
        self.state
            .accounts
            .iter()
            .enumerate()
            .map(|(index, account)| AccountShown {
                features: account.features(),
                badge: self.state.badge(index),
                account: account.clone(),
            })
            .collect()
    }

    /// The rooms as the screens are told them.
    fn rooms_shown(&self) -> Vec<RoomShown> {
        self.state
            .rooms
            .iter()
            .map(|room| RoomShown {
                latest_line: room.latest_line(),
                room: room.clone(),
            })
            .collect()
    }

    fn open_thread(&mut self, root: String) -> Vec<Command> {
        if !self.state.enter_thread(&root) {
            return Vec::new();
        }
        vec![Command::OpenThread { event_id: root }]
    }

    /// The conversation shown, to the app.
    fn tell_items(&mut self) {
        let timeline = self.timeline();
        self.events.extend(timeline);
    }

    /// The conversation shown, as the app gets it; none without an open
    /// room.
    fn timeline(&self) -> Option<Event> {
        Some(Event::Timeline {
            room: self.state.open_room.clone()?,
            thread: self.state.open_thread.clone(),
            items: self.messages(),
        })
    }

    /// The conversation as the screens show it.
    fn messages(&self) -> Vec<Message> {
        let features = self
            .state
            .open_room
            .as_ref()
            .map_or(Features::ALL, |room| self.state.room_features(room));
        Message::of(
            &self.state.items,
            message::Shown::of(self.state.open_thread.as_deref()),
            features,
            &self.state.prefs,
            self.themes.shown(),
        )
    }

    /// A click on a notification about this room.
    pub fn notification_clicked(&mut self, room: RoomKey) -> Vec<Command> {
        // Tapped before the rooms are known (the app was not running):
        // it opens when its account's list has come.
        if !self.state.rooms.iter().any(|entry| entry.id == room) {
            self.state.goto = Some(room);
            return Vec::new();
        }
        self.open(room)
    }

    /// Removing an account that did not start came to an end.
    pub fn removed(&mut self, profile: &str, result: Result<Option<String>, String>) {
        match result {
            Ok(left) => {
                self.problems.retain(|problem| problem.profile != profile);
                self.events.push(Event::Problems {
                    problems: shown(self.problems.clone()),
                });
                // Its name is free again: the next account under it does
                // not take over its rooms in the sections, its folds, nor
                // its drafts.
                self.state.forget_profile(profile);
                // Still signed in on the server: its pusher goes on
                // sending this phone notifications nobody can read.
                let left = left.map(|left| format!(" {left}")).unwrap_or_default();
                self.notice(format!("'{profile}' is removed from this phone.{left}"));
            }
            Err(error) => self.notice(format!("'{profile}' could not be removed: {error}")),
        }
    }

    fn move_to_section(&mut self, room: RoomKey, section: Option<String>) {
        match self.state.put_into_section(&room, section.as_deref()) {
            Ok(Some(notice)) => self.notice(notice),
            Ok(None) => {}
            Err(reason) => self.notice(reason),
        }
    }

    fn start_sign_in(&mut self, server: String, user: String, password: String, name: String) {
        if self.sign_in.busy {
            return;
        }
        self.sign_in = SignIn::default();
        let taken: Vec<String> = self
            .state
            .accounts
            .iter()
            .map(|account| account.profile.clone())
            .collect();
        match accounts::SignIn::from_form(&server, &user, &password, &name, &taken) {
            Ok(request) => {
                self.sign_in.busy = true;
                self.sign_in.lines.push("Signing in…".to_owned());
                self.effects.push(Effect::SignIn(request));
            }
            Err(problem) => self.sign_in.error = Some(problem.text().to_owned()),
        }
        self.events.push(Event::SignIn(shown(self.sign_in.clone())));
    }
}

impl accounts::FrontEnd for View {
    fn state(&self) -> &ClientState {
        &self.state
    }

    fn state_mut(&mut self) -> &mut ClientState {
        &mut self.state
    }

    fn on_update(&mut self, update: ForFrontEnd) {
        match update {
            ForFrontEnd::Rooms { news, show } => {
                for news in news {
                    self.effects.push(Effect::Notify {
                        room: news.room,
                        title: news.title,
                        body: news.body,
                    });
                }
                // `take_events` tells the rooms, where they changed.
                let asked = self.ask_avatars();
                self.later.extend(asked);
                if let Some(room) = show {
                    let commands = self.show(room);
                    self.later.extend(commands);
                }
            }
            ForFrontEnd::Show(room) => {
                let commands = self.show(room);
                self.later.extend(commands);
            }
            // `take_events` says that the thread is left.
            ForFrontEnd::Items | ForFrontEnd::LeftThread { .. } => self.tell_items(),
            ForFrontEnd::Typing => {
                if let Some(room) = self.state.open_room.clone() {
                    let line = message::typing_line(&self.state.typing).unwrap_or_default();
                    self.events.push(Event::Typing {
                        room,
                        line: shown(line),
                    });
                }
            }
            // Who an @-word is for is asked (`Action::Mention`).
            ForFrontEnd::Members => {}
            ForFrontEnd::LinkPreview(url) => {
                if let Some((title, description)) = self.state.link_previews.get(&url).cloned() {
                    self.events.push(Event::LinkPreview {
                        url,
                        title: shown(title),
                        description: shown(description),
                    });
                }
            }
            // The app does not ask for them yet.
            ForFrontEnd::EditHistory {
                room,
                event_id,
                versions,
            } => {
                // Asked about the conversation shown: another room's is late.
                if self.state.open_room.as_ref() == Some(&room) {
                    self.events.push(Event::EditHistory {
                        asked: Asked::answers(&self.asked.history, &event_id),
                        event_id,
                        versions: shown(versions),
                    });
                }
            }
            ForFrontEnd::Preview { event_id, preview } => {
                if self.state.prefs.images != "off" && !preview.png.is_empty() {
                    let url = format!(
                        "data:image/png;base64,{}",
                        base64::engine::general_purpose::STANDARD.encode(&preview.png)
                    );
                    self.pictures.insert(event_id.clone(), url.clone());
                    self.events.push(Event::Picture { event_id, url });
                }
            }
            ForFrontEnd::RoomAvatarMissed { room } => self.avatar_missed(room.to_string()),
            ForFrontEnd::OwnAvatarMissed { user_id } => self.avatar_missed(user_id),
            ForFrontEnd::RoomAvatar { room, url, png } => {
                self.avatars_missed.remove(room.as_str());
                // Unless it changed again, or pictures were switched off.
                let current = self
                    .state
                    .rooms
                    .iter()
                    .any(|entry| entry.id == room && entry.avatar.as_ref() == Some(&url));
                if current && self.state.prefs.avatars == "pictures" {
                    let url = format!(
                        "data:image/png;base64,{}",
                        base64::engine::general_purpose::STANDARD.encode(&png)
                    );
                    // Under its key (an account's own, under its user id).
                    self.avatars.insert(room.to_string(), url.clone());
                    self.events.push(Event::Avatar {
                        room: room.to_string(),
                        url,
                    });
                }
            }
            // Kept with the rooms' pictures, under the user id.
            ForFrontEnd::OwnAvatar { user_id, png } => {
                self.avatars_missed.remove(&user_id);
                if self.state.prefs.avatars == "pictures" {
                    let url = if png.is_empty() {
                        self.avatars.remove(&user_id);
                        String::new()
                    } else {
                        let url = format!(
                            "data:image/png;base64,{}",
                            base64::engine::general_purpose::STANDARD.encode(&png)
                        );
                        self.avatars.insert(user_id.clone(), url.clone());
                        url
                    };
                    self.events.push(Event::Avatar { room: user_id, url });
                }
            }
            ForFrontEnd::Verify(state) => {
                self.verify = state.clone();
                self.events.push(Event::Verify {
                    state: shown(state),
                });
            }
            ForFrontEnd::RecoveryKey(key) => self.events.push(Event::RecoveryKey { key }),
            ForFrontEnd::Pushers { account, pushers } => {
                let pushers = pushers
                    .into_iter()
                    .map(|pusher| PushTarget {
                        this_device: self.push_token.as_deref() == Some(pusher.pushkey.as_str()),
                        name: match pusher.device_name.trim() {
                            "" => pusher.app_id.clone(),
                            device => device.to_owned(),
                        },
                        app: pusher.app_name,
                        device: pusher.device_name,
                        app_id: pusher.app_id,
                        pushkey: pusher.pushkey,
                    })
                    .collect();
                self.events.push(Event::Pushers {
                    asked: self
                        .state
                        .accounts
                        .get(account)
                        .and_then(|account| self.asked.pushers.get(&account.profile))
                        .copied()
                        .unwrap_or(0),
                    account,
                    pushers: shown(pushers),
                });
            }
            // Who is banned is for the terminal's room info, which can let
            // them back; these screens list the room's people.
            ForFrontEnd::RoomDetails(mut details) => {
                let admin = shown(self.admin(&details));
                details.members.retain(|member| !member.banned);
                self.room_settings
                    .insert(details.room.clone(), details.settings.clone());
                self.events.push(Event::RoomDetails {
                    asked: Asked::answers(&self.asked.details, &details.room),
                    details: shown(details),
                    admin,
                })
            }
            ForFrontEnd::Notice(text) => self.notice(text),
            ForFrontEnd::SearchResults {
                query,
                room,
                mut hits,
            } => {
                // In one line, without Markdown's marks, as the list
                // shows them.
                for hit in &mut hits {
                    hit.text = mothrix_core::message::one_line(&hit.text);
                }
                let asked = match &self.asked.search {
                    Some((asked, searched, asked_in))
                        if *searched == query && *asked_in == room =>
                    {
                        *asked
                    }
                    _ => 0,
                };
                self.events.push(Event::SearchResults {
                    asked,
                    query,
                    hits: shown(hits),
                });
            }
            ForFrontEnd::OpenPolls { polls, waiting } => {
                use mothrix_core::open_polls::{LOOKING, NONE, SCOPE};
                self.events.push(Event::OpenPolls {
                    asked: self.asked.polls,
                    polls: shown(polls),
                    waiting,
                    scope: SCOPE.to_owned(),
                    empty: match waiting {
                        true => LOOKING.to_owned(),
                        false => NONE.to_owned(),
                    },
                });
            }
            // Told with the next events (`take_events`), if it is still
            // the jump then: core keeps that it was found.
            ForFrontEnd::Reveal(_) => {}
            ForFrontEnd::MediaFile { event_id, path } => self.events.push(Event::Media {
                asked: Asked::answers(&self.asked.media, &event_id),
                event_id,
                path,
            }),
            // The app's own folders are none its user gets to: no use
            // in saying where it lies. The app offers to pass it on.
            ForFrontEnd::MediaKept {
                event_id,
                path,
                name,
            } => {
                self.notice(format!(
                    "{name} was saved and not opened: mothrix only opens pictures, sound, \
                     video and documents. It can be shared from its message."
                ));
                self.events.push(Event::MediaKept {
                    asked: Asked::answers(&self.asked.media, &event_id),
                    event_id,
                    path,
                    name: shown(name),
                });
            }
            ForFrontEnd::NotSent {
                into,
                text,
                mentions,
                why,
            } => {
                self.notice(why);
                self.events.push(Event::NotSent {
                    room: into.room,
                    thread: into.thread,
                    text,
                    mentions: shown(mentions),
                });
            }
            // Not for the app: what the terminal pastes.
            ForFrontEnd::PastedImage(_) | ForFrontEnd::PastedText(_) => {}
        }
    }

    // `take_events` tells the rooms without it.
    fn account_gone(&mut self, closed: bool) {
        if closed {
            self.pictures.clear();
        }
    }
}

/// A picture the app sent (base64), with its type: PNG and JPEG only.
fn picture_of(data: &str) -> Option<(Vec<u8>, String)> {
    picture_in(
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .ok()?,
    )
}

/// A picture's bytes with their type: PNG and JPEG only.
fn picture_in(bytes: Vec<u8>) -> Option<(Vec<u8>, String)> {
    let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "image/jpeg"
    } else {
        return None;
    };
    Some((bytes, mime.to_owned()))
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use mothrix_core::accounts::FrontEnd as _;
    use mothrix_core::client_state::NOTIFICATION_WARMUP;
    use mothrix_core::theme;
    use mothrix_core::{
        matrix::{SyncStatus, Update},
        model::{Poll, PollFormat, Preview},
        sidebar::{Row, Target},
    };

    use super::*;

    fn account(profile: &str) -> Account {
        Account {
            profile: profile.into(),
            label: profile.into(),
            user_id: format!("@me:{profile}"),
            own_name: None,
            sync: SyncStatus::Connecting,
            verified: None,
            iserv: false,
        }
    }

    fn room(id: &str, account: usize) -> RoomEntry {
        RoomEntry {
            id: id.into(),
            name: id.into(),
            account,
            ..RoomEntry::default()
        }
    }

    fn item(body: &str) -> Item {
        Item {
            body: body.into(),
            ..Item::default()
        }
    }

    fn view_with(config: &Config) -> View {
        let mut view = View::new(
            vec![account("default"), account("work")],
            Vec::new(),
            config,
        );
        view.tell(Update::Rooms(vec![room("!a", 0), room("work/!b", 1)]));
        view.take_events();
        view.take_effects();
        view
    }

    fn view() -> View {
        view_with(&Config::default())
    }

    fn send(text: &str) -> Action {
        Action::Send {
            text: text.into(),
            mentions: Vec::new(),
        }
    }

    /// Where the app was when an action was begun.
    fn place(room: &str, thread: Option<&str>) -> Place {
        Place {
            room: Some(room.into()),
            thread: thread.map(str::to_owned),
        }
    }

    fn act(view: &mut View, json: serde_json::Value) -> Vec<Command> {
        view.act(serde_json::from_value(json).expect("an action the app can send"))
    }

    #[test]
    fn only_the_open_room_reaches_the_app() {
        let mut view = view();
        assert_eq!(
            view.act(Action::Open {
                room: "work/!b".into()
            })
            .len(),
            1
        );
        assert!(
            view.act(Action::Open {
                room: "!gone".into()
            })
            .is_empty()
        );
        view.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![item("elsewhere")],
        });
        view.tell(Update::Timeline {
            room: "work/!b".into(),
            items: vec![item("hi")],
        });
        let timelines: Vec<Event> = view
            .take_events()
            .into_iter()
            .filter(|event| matches!(event, Event::Timeline { .. }))
            .collect();
        // Told once, as it is now: the earlier ones of this round are
        // older than it.
        assert_eq!(
            timelines,
            [Event::Timeline {
                room: "work/!b".into(),
                thread: None,
                items: Message::of(
                    &[item("hi")],
                    message::Shown::Room,
                    Features::ALL,
                    &view.state.prefs,
                    &theme::default_palette()
                )
            }]
        );
        assert_eq!(
            view.snapshot().items,
            Message::of(
                &[item("hi")],
                message::Shown::Room,
                Features::ALL,
                &view.state.prefs,
                &theme::default_palette()
            )
        );
        assert_eq!(view.snapshot().items[0].blocks.len(), 1);
        // Commands without a room go to the open room's account.
        assert_eq!(view.active_account(), 1);
    }

    #[test]
    fn the_app_is_told_what_is_open() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        assert!(view.take_events().contains(&Event::Opened {
            room: Some("!a".into()),
            thread: None,
            pinned: false,
            draft: String::new(),
        }));
    }

    #[test]
    fn a_draft_is_kept_for_its_conversation_and_comes_back_at_the_start() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        let drafts = |view: &mut View| -> Vec<Drafts> {
            view.take_effects()
                .into_iter()
                .filter_map(|effect| match effect {
                    Effect::Drafts(drafts) => Some(drafts),
                    _ => None,
                })
                .collect()
        };
        // Written in !a, told after another room opened: still !a's.
        view.act(Action::Open {
            room: "work/!b".into(),
        });
        view.act_in(
            Action::Draft {
                text: "half a thought".into(),
            },
            &Place {
                room: Some("!a".into()),
                thread: None,
            },
        );
        let kept = drafts(&mut view).pop().unwrap();
        assert_eq!(kept.get(&RoomKey::from("!a"), None), Some("half a thought"));
        // The next start's snapshot has it with the conversation (the
        // file read back), and so has `opened` when it is shown.
        let mut started = view_with_drafts(kept);
        assert_eq!(started.snapshot().draft, "");
        started.act(Action::Open { room: "!a".into() });
        assert_eq!(started.snapshot().draft, "half a thought");
        let events = started.take_events();
        assert_eq!(
            opened_then(&events).map(|(opened, _)| opened),
            Some(&Event::Opened {
                room: Some("!a".into()),
                thread: None,
                pinned: false,
                draft: "half a thought".into(),
            })
        );
        // The same text again is not written to disk again.
        view.act(Action::Open { room: "!a".into() });
        view.act(Action::Draft {
            text: "half a thought".into(),
        });
        assert!(drafts(&mut view).is_empty());
        // Sent, it is no draft any more.
        let commands = view.act(Action::Send {
            text: "a whole thought".into(),
            mentions: Vec::new(),
        });
        assert!(matches!(commands[0], Command::Send { .. }));
        assert!(drafts(&mut view).pop().unwrap().is_empty());
    }

    #[test]
    fn a_thread_has_its_own_draft_told_with_it_and_a_secret_is_none() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.act(Action::Draft {
            text: "to the room".into(),
        });
        view.act(Action::OpenThread {
            event_id: "$root".into(),
        });
        view.take_events();
        // The thread's box is empty: the room's draft is the room's.
        assert_eq!(view.snapshot().draft, "");
        view.act_in(
            Action::Draft {
                text: "to the thread".into(),
            },
            &Place {
                room: Some("!a".into()),
                thread: Some("$root".into()),
            },
        );
        // Back in the room, its own draft comes with it; in the thread
        // again, the thread's.
        view.act(Action::CloseThread);
        let events = view.take_events();
        assert!(matches!(
            opened_then(&events),
            Some((Event::Opened { thread: None, draft, .. }, _)) if draft == "to the room"
        ));
        view.act(Action::OpenThread {
            event_id: "$root".into(),
        });
        let events = view.take_events();
        assert!(matches!(
            opened_then(&events),
            Some((Event::Opened { thread: Some(_), draft, .. }, _)) if draft == "to the thread"
        ));
        // A recovery key is never kept, and takes the place of what was
        // (the draft was its beginning).
        view.take_effects();
        view.act(Action::Draft {
            text: "/recover EsTc 1234".into(),
        });
        let kept = view
            .take_effects()
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Drafts(drafts) => Some(drafts),
                _ => None,
            })
            .unwrap();
        assert_eq!(kept.get(&RoomKey::from("!a"), Some("$root")), None);
        assert_eq!(kept.get(&RoomKey::from("!a"), None), Some("to the room"));
        assert_eq!(view.snapshot().draft, "");
    }

    /// A Tuesday afternoon, 14:20.
    fn afternoon() -> chrono::DateTime<chrono::FixedOffset> {
        use chrono::TimeZone as _;
        chrono::FixedOffset::east_opt(3600)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 15, 14, 20, 0)
            .unwrap()
    }

    /// A view whose clock stands at that afternoon.
    fn view_at_afternoon() -> View {
        let mut view = view();
        view.clock = Clock::At(afternoon());
        view
    }

    fn notices(events: &[Event]) -> Vec<String> {
        events
            .iter()
            .filter_map(|event| match event {
                Event::Notice { text } => Some(text.to_string()),
                _ => None,
            })
            .collect()
    }

    /// The last list of reminders among `events`, with its `asked`.
    fn reminder_list(events: &[Event]) -> Option<(u64, Vec<ReminderRow>)> {
        events.iter().rev().find_map(|event| match event {
            Event::Reminders { asked, reminders } => Some((*asked, reminders.to_vec())),
            _ => None,
        })
    }

    fn reminders_kept(view: &mut View) -> Option<Reminders> {
        view.take_effects()
            .into_iter()
            .rev()
            .find_map(|effect| match effect {
                Effect::Reminders(reminders) => Some(reminders),
                _ => None,
            })
    }

    #[test]
    fn a_reminder_is_made_where_its_message_was_seen_listed_changed_and_kept_on_disk() {
        let mut view = view_at_afternoon();
        // The times offered are core's, in its words.
        act(
            &mut view,
            serde_json::json!({"type": "remind_choices", "asked": 3}),
        );
        let events = view.take_events();
        let Some(Event::RemindChoices {
            asked: 3,
            choices,
            today,
        }) = events.first()
        else {
            panic!("{events:?}");
        };
        // The day it is, for a calendar: the clock's, in its zone.
        assert_eq!(today, "2026-12-15");
        let offered: Vec<(&str, &str, &str)> = choices
            .iter()
            .map(|choice| {
                (
                    choice.key.as_str(),
                    choice.label.as_str(),
                    choice.when.as_str(),
                )
            })
            .collect();
        assert_eq!(
            offered,
            [
                ("hour", "In an hour", "today 15:20"),
                ("today", "Later today", "today 17:00"),
                ("tomorrow", "Tomorrow morning", "tomorrow 9:00"),
                ("week", "Next week", "Mon 9:00"),
            ]
        );

        // Made for the conversation the action names, whatever is open
        // by now: a thread of the other account's room.
        view.act(Action::Open { room: "!a".into() });
        let remind: Action = serde_json::from_value(
            serde_json::json!({"type": "remind", "event_id": "$1", "when": "tomorrow"}),
        )
        .unwrap();
        assert!(!remind.writes_into_conversation());
        assert!(
            view.act_in(remind, &place("work/!b", Some("$root")))
                .is_empty()
        );
        assert_eq!(notices(&view.take_events()), ["Reminder: tomorrow 9:00."]);
        let kept = reminders_kept(&mut view).expect("kept on disk");
        let reminder = kept.get(&"work/!b".into(), "$1").expect("the reminder");
        assert_eq!(reminder.thread.as_deref(), Some("$root"));
        assert_eq!(reminder.made, afternoon().timestamp());
        // The file names the message; its words only where it was among
        // what was loaded (here it was not).
        assert_eq!(
            serde_json::to_value(&kept).unwrap(),
            serde_json::json!({"version": 1, "reminders": [{
                "room": "work/!b", "thread": "$root", "event_id": "$1",
                "due": reminder.due, "made": reminder.made,
            }]})
        );

        // Listed: account, room, place and time. No list was asked for
        // before, so none was told with the reminder made.
        act(
            &mut view,
            serde_json::json!({"type": "list_reminders", "asked": 5}),
        );
        let (asked, rows) = reminder_list(&view.take_events()).expect("the list");
        assert_eq!(asked, 5);
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (
                rows[0].account.as_str(),
                rows[0].room_name.as_str(),
                rows[0].place.as_str(),
                rows[0].when.as_str(),
                rows[0].due,
                rows[0].gone.as_str(),
            ),
            ("work", "work/!b", "in a thread", "tomorrow 9:00", false, "")
        );

        // Another time: said, kept, and the list told again to the
        // question it answers.
        act(
            &mut view,
            serde_json::json!({
                "type": "reschedule_reminder", "room": "work/!b", "event_id": "$1", "when": "hour",
            }),
        );
        let events = view.take_events();
        assert_eq!(notices(&events), ["Reminder: today 15:20."]);
        let (asked, rows) = reminder_list(&events).expect("the list again");
        assert_eq!((asked, rows[0].when.as_str()), (5, "today 15:20"));
        assert_eq!(
            reminders_kept(&mut view)
                .and_then(|kept| kept.get(&"work/!b".into(), "$1").map(|kept| kept.due)),
            Some(afternoon().timestamp() + 3600)
        );
        // A time that is none, or of a message without a reminder:
        // nothing changes.
        act(
            &mut view,
            serde_json::json!({
                "type": "reschedule_reminder", "room": "work/!b", "event_id": "$1", "when": "never",
            }),
        );
        act(
            &mut view,
            serde_json::json!({
                "type": "reschedule_reminder", "room": "!a", "event_id": "$none", "when": "hour",
            }),
        );
        let events = view.take_events();
        assert_eq!(
            notices(&events),
            ["No reminder: that time is not offered any more."]
        );
        assert_eq!(reminder_list(&events), None);
        assert_eq!(reminders_kept(&mut view), None);

        // Dismissed: the list is empty, and so is the file.
        act(
            &mut view,
            serde_json::json!({"type": "dismiss_reminder", "room": "work/!b", "event_id": "$1"}),
        );
        assert_eq!(reminder_list(&view.take_events()), Some((5, Vec::new())));
        assert_eq!(reminders_kept(&mut view), Some(Reminders::default()));
    }

    /// The answers about a typed time among `events`: the number, the
    /// text asked about, what it is read as, and why not.
    fn read_times(events: &[Event]) -> Vec<(u64, String, String, String)> {
        events
            .iter()
            .filter_map(|event| match event {
                Event::RemindAt {
                    asked,
                    text,
                    when,
                    why,
                } => Some((*asked, text.to_string(), when.clone(), why.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_typed_time_is_said_back_as_core_reads_it_before_it_is_taken() {
        let mut view = view_at_afternoon();
        let mut ask = |asked: u64, text: &str| {
            act(
                &mut view,
                serde_json::json!({"type": "remind_at", "asked": asked, "text": text}),
            );
            read_times(&view.take_events())
        };
        let said = |asked: u64, text: &str, when: &str, why: &str| {
            vec![(asked, text.to_owned(), when.to_owned(), why.to_owned())]
        };
        assert_eq!(
            ask(4, "24.12. 15:30"),
            said(4, "24.12. 15:30", "Thu 24 Dec, 15:30", "")
        );
        // A calendar's value is read as typed text is.
        assert_eq!(
            ask(5, "2026-12-18T08:15"),
            said(5, "2026-12-18T08:15", "Fri 8:15", "")
        );
        assert_eq!(
            ask(6, "30.2."),
            said(
                6,
                "30.2.",
                "",
                "No such day: 30.2. Type a date like 24.12. or 2026-12-24."
            )
        );
        assert_eq!(
            ask(7, "2026-12-15T09:00"),
            said(
                7,
                "2026-12-15T09:00",
                "",
                "That is past: today 9:00. Type a time still to come, like 15:30 or tomorrow 9:00."
            )
        );
        // Nothing typed is neither a time nor refused.
        assert_eq!(ask(8, "  "), said(8, "  ", "", ""));
        // Asking sets nothing and says nothing else.
        assert!(view.state.reminders.is_empty());
        let asking: Action =
            serde_json::from_value(serde_json::json!({"type": "remind_at", "text": "9:00"}))
                .unwrap();
        assert!(!asking.writes_into_conversation());
        // Without a number, the answer names none.
        view.act(asking);
        assert_eq!(
            read_times(&view.take_events()),
            said(0, "9:00", "tomorrow 9:00", "")
        );
    }

    #[test]
    fn hostile_text_in_the_time_field_comes_back_cleaned_and_is_read_as_no_time() {
        let mut view = view_at_afternoon();
        view.act(Action::RemindAt {
            asked: 3,
            text: format!("15:30{HOSTILE}"),
        });
        let events = view.take_events();
        let [(3, text, when, why)] = &read_times(&events)[..] else {
            panic!("{events:?}");
        };
        assert_eq!(when, "");
        // The reason is core's sentence, with nothing of the text in it.
        assert_eq!(
            why,
            "Not read as a time. Type one like 15:30, tomorrow 9:00 or 24.12. 15:30."
        );
        assert!(text.starts_with("15:30A"), "{text:?}");
        let told = serde_json::to_value(&events).unwrap();
        assert_eq!(obeyed_in(&told), None, "{told}");
        // Taken all the same: nothing is set, and the notice is clean.
        view.act_in(
            Action::Remind {
                event_id: "$1".into(),
                when: String::new(),
                at: Some(format!("15:30{HOSTILE}")),
            },
            &place("!a", None),
        );
        let events = view.take_events();
        assert_eq!(
            notices(&events),
            [
                "No reminder. Not read as a time. Type one like 15:30, tomorrow 9:00 or 24.12. 15:30."
            ]
        );
        assert_eq!(obeyed_in(&serde_json::to_value(&events).unwrap()), None);
        assert!(view.state.reminders.is_empty());
    }

    #[test]
    fn a_reminder_is_made_and_put_to_a_typed_time_and_a_refused_one_says_why() {
        let mut view = view_at_afternoon();
        let remind = |at: serde_json::Value| -> Action {
            serde_json::from_value(serde_json::json!({
                "type": "remind", "event_id": "$1", "at": at,
            }))
            .expect("an action the app can send")
        };
        // Made for the conversation the action names, as with a choice.
        view.act_in(remind("fri 8:15".into()), &place("work/!b", Some("$root")));
        assert_eq!(notices(&view.take_events()), ["Reminder: Fri 8:15."]);
        let friday = afternoon().timestamp() + 3 * 24 * 3600 - 6 * 3600 - 5 * 60;
        let kept = reminders_kept(&mut view).expect("kept on disk");
        let reminder = kept.get(&"work/!b".into(), "$1").expect("the reminder");
        assert_eq!(reminder.due, friday);
        assert_eq!(reminder.thread.as_deref(), Some("$root"));
        // Of a choice's key and a typed time, the typed time counts.
        act(
            &mut view,
            serde_json::json!({
                "type": "reschedule_reminder", "room": "work/!b", "event_id": "$1",
                "when": "hour", "at": "24.12.2026 15:30",
            }),
        );
        act(
            &mut view,
            serde_json::json!({"type": "list_reminders", "asked": 5}),
        );
        let events = view.take_events();
        assert_eq!(notices(&events), ["Reminder: Thu 24 Dec, 15:30."]);
        let (_, rows) = reminder_list(&events).expect("the list");
        assert_eq!(rows[0].when, "Thu 24 Dec, 15:30");
        let christmas = afternoon().timestamp() + 9 * 24 * 3600 + 70 * 60;
        assert_eq!(
            reminders_kept(&mut view)
                .and_then(|kept| kept.get(&"work/!b".into(), "$1").map(|kept| kept.due)),
            Some(christmas)
        );

        // Text that is read as no time, a time that passed, and neither
        // a key nor a text: nothing changes, nothing is kept, the list
        // is not told again, and a notice says why.
        act(
            &mut view,
            serde_json::json!({
                "type": "reschedule_reminder", "room": "work/!b", "event_id": "$1", "at": "soon",
            }),
        );
        act(
            &mut view,
            serde_json::json!({
                "type": "reschedule_reminder", "room": "work/!b", "event_id": "$1",
                "at": "2026-12-15T09:00",
            }),
        );
        act(
            &mut view,
            serde_json::json!({
                "type": "reschedule_reminder", "room": "work/!b", "event_id": "$1",
            }),
        );
        view.act_in(remind("31.11.".into()), &place("!a", None));
        view.act_in(remind(serde_json::Value::Null), &place("!a", None));
        let events = view.take_events();
        assert_eq!(
            notices(&events),
            [
                "No reminder. Not read as a time. Type one like 15:30, tomorrow 9:00 or 24.12. 15:30.",
                "No reminder. That is past: today 9:00. Type a time still to come, like 15:30 or tomorrow 9:00.",
                "No reminder: no time was given.",
                "No reminder. No such day: 31.11. Type a date like 24.12. or 2026-12-24.",
                "No reminder: no time was given.",
            ]
        );
        assert_eq!(reminder_list(&events), None);
        assert_eq!(reminders_kept(&mut view), None);
        assert_eq!(view.state.reminders.len(), 1);
        // A typed time for a message without a reminder puts nothing.
        act(
            &mut view,
            serde_json::json!({
                "type": "reschedule_reminder", "room": "!a", "event_id": "$none", "at": "fri",
            }),
        );
        assert!(notices(&view.take_events()).is_empty());
        assert_eq!(view.state.reminders.len(), 1);
    }

    #[test]
    fn later_today_taken_too_late_makes_no_reminder() {
        let mut view = view();
        view.clock = Clock::At(afternoon() + chrono::Duration::hours(7));
        let remind = |when: &str| Action::Remind {
            event_id: "$1".into(),
            when: when.into(),
            at: None,
        };
        view.act_in(remind("today"), &place("!a", None));
        assert_eq!(
            notices(&view.take_events()),
            ["No reminder: that time is not offered any more."]
        );
        assert!(view.state.reminders.is_empty());
        // Without a conversation there is nothing to remind of.
        view.act_in(remind("hour"), &Place::default());
        assert!(view.state.reminders.is_empty());
    }

    #[test]
    fn a_reminder_opens_its_room_thread_and_message_and_nothing_where_that_is_gone() {
        let mut view = view_at_afternoon();
        let now = afternoon().timestamp();
        view.state.reminders.set(&"!a".into(), None, "$m", now, 1);
        view.state
            .reminders
            .set(&"work/!b".into(), Some("$root"), "$t", now, 1);
        view.state
            .reminders
            .set(&"old/!q".into(), None, "$o", now, 1);
        view.state
            .reminders
            .set(&"!left".into(), Some("$root"), "$l", now, 1);
        let open = |room: &str, event_id: &str| Action::OpenReminder {
            room: room.into(),
            event_id: event_id.into(),
        };
        let opened = |view: &View| {
            let snapshot = view.snapshot();
            (
                snapshot.open_room.map(|room| room.to_string()),
                snapshot.thread,
            )
        };

        // The room's own: the room, and the message looked for there.
        let commands = view.act(open("!a", "$m"));
        assert!(
            matches!(
                &commands[..],
                [Command::Open(room), Command::Reveal { event_id, .. }]
                    if *room == "!a" && event_id == "$m"
            ),
            "{commands:?}"
        );
        // One made in a thread: the room, its thread, and the message
        // looked for in it.
        let commands = view.act(open("work/!b", "$t"));
        assert!(
            matches!(
                &commands[..],
                [
                    Command::Open(room),
                    Command::OpenThread { event_id: thread },
                    Command::Reveal { event_id, .. }
                ] if *room == "work/!b" && thread == "$root" && event_id == "$t"
            ),
            "{commands:?}"
        );
        assert_eq!(
            opened(&view),
            (Some("work/!b".to_owned()), Some("$root".to_owned()))
        );
        assert_eq!(view.state.jump(), Some("$t"));
        // From inside that thread: only the message is looked for.
        let commands = view.act(open("work/!b", "$t"));
        assert!(
            matches!(&commands[..], [Command::Reveal { event_id, .. }] if event_id == "$t"),
            "{commands:?}"
        );
        view.take_events();

        // An account that does not run here, a room no longer listed,
        // and a message that has no reminder: nothing opens, the
        // conversation shown stays, and the first two say why.
        for (room, event_id, said) in [
            (
                "old/!q",
                "$o",
                Some("Not opened: its account is not signed in here."),
            ),
            (
                "!left",
                "$l",
                Some("Not opened: its chat is not in the room list."),
            ),
            ("!a", "$none", None),
        ] {
            let commands = view.act(open(room, event_id));
            assert!(commands.is_empty(), "{commands:?}");
            let events = view.take_events();
            assert_eq!(notices(&events), said.into_iter().collect::<Vec<_>>());
            assert!(
                !events
                    .iter()
                    .any(|event| matches!(event, Event::Opened { .. })),
                "{events:?}"
            );
            assert_eq!(
                opened(&view),
                (Some("work/!b".to_owned()), Some("$root".to_owned()))
            );
            assert_eq!(view.state.jump(), Some("$t"));
        }
        // Opening dismisses nothing; the gone ones are dismissed by hand.
        assert_eq!(view.state.reminders.len(), 4);
        view.act(Action::DismissReminder {
            room: "old/!q".into(),
            event_id: "$o".into(),
        });
        assert_eq!(view.state.reminders.len(), 3);

        // A room left takes its reminders, on disk too.
        view.act(Action::Leave { room: "!a".into() });
        let kept = reminders_kept(&mut view).expect("kept again");
        assert_eq!(kept.get(&"!a".into(), "$m"), None);
        assert_eq!(kept.len(), 2);
    }

    #[test]
    fn the_reminders_to_come_are_told_for_the_device_to_say_them_itself() {
        let alarms = |events: &[Event]| {
            events.iter().find_map(|event| match event {
                Event::ReminderAlarms { alarms } => Some(
                    alarms
                        .iter()
                        .map(|alarm| (alarm.event_id.clone(), alarm.at))
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
        };
        let mut view = view_at_afternoon();
        let now = afternoon().timestamp();
        // The rooms are listed, and that none is to come was said.
        assert_eq!(alarms(&view.take_events()), None);
        view.state
            .reminders
            .set(&"work/!b".into(), None, "$2", now + 3600, 1);
        view.state
            .reminders
            .set(&"!a".into(), None, "$1", now + 30, 1);
        // One in a room that is not listed has no name to be said with.
        view.state
            .reminders
            .set(&"!gone".into(), None, "$3", now + 60, 1);
        let events = view.take_events();
        assert_eq!(
            alarms(&events),
            Some(vec![
                ("$1".to_owned(), now + 30),
                ("$2".to_owned(), now + 3600)
            ])
        );
        let Some(Event::ReminderAlarms { alarms: told }) = events
            .iter()
            .find(|event| matches!(event, Event::ReminderAlarms { .. }))
        else {
            unreachable!()
        };
        assert_eq!(
            (
                told[0].title.clone().into_inner(),
                told[0].body.clone().into_inner()
            ),
            ("Reminder: !a".to_owned(), "A message in !a.".to_owned())
        );
        // The same again is not told again.
        assert_eq!(alarms(&view.take_events()), None);
        // One came due: the app says that itself, the device no more.
        view.clock = Clock::At(afternoon() + chrono::Duration::seconds(30));
        assert_eq!(
            alarms(&view.take_events()),
            Some(vec![("$2".to_owned(), now + 3600)])
        );
        // Put to another time, dismissed: told as it is now.
        view.state
            .reminders
            .set(&"work/!b".into(), None, "$2", now + 7200, 1);
        assert_eq!(
            alarms(&view.take_events()),
            Some(vec![("$2".to_owned(), now + 7200)])
        );
        view.act(Action::DismissReminder {
            room: "work/!b".into(),
            event_id: "$2".into(),
        });
        assert_eq!(alarms(&view.take_events()), Some(vec![]));
        // No notifications wanted: none to come either.
        view.state
            .reminders
            .set(&"!a".into(), None, "$4", now + 7200, 1);
        assert!(alarms(&view.take_events()).is_some_and(|list| list.len() == 1));
        view.state.prefs.notifications = false;
        assert_eq!(alarms(&view.take_events()), Some(vec![]));
    }

    #[test]
    fn what_comes_due_is_said_once_counted_for_the_screens_and_in_the_snapshot() {
        let mut view = view_at_afternoon();
        let now = afternoon().timestamp();
        view.state
            .reminders
            .set(&"!a".into(), None, "$1", now + 30, 1);
        view.state
            .reminders
            .set(&"work/!b".into(), None, "$2", now + 3600, 1);
        // A screen lists them.
        view.act(Action::ListReminders { asked: 2 });
        view.take_events();
        view.tell_reminders();
        assert_eq!(view.take_events(), []);
        assert_eq!(view.snapshot().reminders_due, 0);
        // The loop wakes when the next one is due, and after a minute
        // at most.
        assert_eq!(
            view.reminder_wait(),
            Some(std::time::Duration::from_secs(30))
        );

        view.clock = Clock::At(afternoon() + chrono::Duration::seconds(30));
        assert_eq!(
            view.reminder_wait(),
            Some(std::time::Duration::from_secs(60))
        );
        view.tell_reminders();
        let events = view.take_events();
        assert_eq!(notices(&events), ["Reminder: a message in !a."]);
        assert!(events.contains(&Event::RemindersDue { due: 1 }));
        // The list a screen shows says it too.
        let (asked, rows) = reminder_list(&events).expect("the list again");
        assert_eq!(
            (asked, rows[0].when.as_str(), rows[0].due),
            (2, "due since 14:20", true)
        );
        assert_eq!(view.snapshot().reminders_due, 1);
        // Looking at the app: no notification.
        assert!(
            !view
                .take_effects()
                .iter()
                .any(|effect| matches!(effect, Effect::Notify { .. }))
        );
        // Once.
        view.tell_reminders();
        assert_eq!(view.take_events(), []);

        // The next one while the window is not in front: the desktop is
        // told, with the room to go to.
        view.focus(false);
        view.clock = Clock::At(afternoon() + chrono::Duration::hours(1));
        assert_eq!(view.reminder_wait(), None);
        view.tell_reminders();
        assert!(view.take_effects().contains(&Effect::Notify {
            room: "work/!b".into(),
            title: "Reminder".into(),
            body: "Reminder: a message in work/!b.".into(),
        }));
        assert!(view.take_events().contains(&Event::RemindersDue { due: 2 }));
        // Dismissed, it no longer counts.
        view.act(Action::DismissReminder {
            room: "!a".into(),
            event_id: "$1".into(),
        });
        assert!(view.take_events().contains(&Event::RemindersDue { due: 1 }));
    }

    #[test]
    fn the_open_polls_are_asked_for_told_with_their_scope_and_one_opens_as_a_hit() {
        use mothrix_core::open_polls::{LOOKING, NONE, SCOPE};
        let mut view = view();
        view.tell(Update::Rooms(vec![room("!a", 0), room("work/!b", 1)]));
        view.take_events();
        let commands = act(
            &mut view,
            serde_json::json!({"type": "open_polls", "asked": 4}),
        );
        assert!(
            matches!(&commands[..], [Command::OpenPolls { .. }]),
            "{commands:?}"
        );
        let told = |view: &mut View| {
            let events = view.take_events();
            let answer = events.iter().find_map(|event| match event {
                Event::OpenPolls {
                    asked: 4,
                    polls,
                    waiting,
                    scope,
                    empty,
                } => Some((polls.to_vec(), *waiting, scope.clone(), empty.clone())),
                _ => None,
            });
            answer.unwrap_or_else(|| panic!("{events:?}"))
        };
        // While an account has not answered, nothing is said to be
        // missing; then, that none waits.
        view.on_update(ForFrontEnd::OpenPolls {
            polls: Vec::new(),
            waiting: true,
        });
        let (polls, waiting, scope, empty) = told(&mut view);
        assert!(polls.is_empty() && waiting);
        assert_eq!((scope.as_str(), empty.as_str()), (SCOPE, LOOKING));
        view.on_update(ForFrontEnd::OpenPolls {
            polls: Vec::new(),
            waiting: false,
        });
        assert_eq!(told(&mut view).3, NONE);

        view.on_update(ForFrontEnd::OpenPolls {
            polls: vec![OpenPoll {
                room: "work/!b".into(),
                room_name: "Standup".into(),
                account: "work".into(),
                event_id: "$poll".into(),
                ts_ms: 7,
                question: "Which day?".into(),
                answers: vec!["Monday".into(), "Tuesday".into()],
            }],
            waiting: false,
        });
        let (polls, ..) = told(&mut view);
        assert_eq!(polls[0].question, "Which day?");
        // What the screens are told of a poll: where, and what is
        // asked; nothing of who voted or how many.
        let told = serde_json::to_value(&polls[0]).unwrap();
        let mut fields: Vec<&str> = told
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        fields.sort_unstable();
        assert_eq!(
            fields,
            [
                "account",
                "answers",
                "event_id",
                "question",
                "room_id",
                "room_name",
                "ts_ms"
            ]
        );

        // Opened as a search hit: its room, and the jump to the ballot.
        let commands = act(
            &mut view,
            serde_json::json!({"type": "show_hit", "room": "work/!b", "event_id": "$poll"}),
        );
        assert!(
            matches!(
                &commands[..],
                [Command::Open(room), Command::Reveal { event_id, .. }]
                    if *room == "work/!b" && event_id == "$poll"
            ),
            "{commands:?}"
        );
    }

    /// The account's answer and the screens' next events are two
    /// moments: another room opened between them is not scrolled to the
    /// message looked for in the last one (GitHub pull request 11).
    #[test]
    fn a_jump_answered_before_another_room_opened_is_not_told_for_that_room() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.take_events();
        let commands = view.act(Action::Reveal {
            event_id: "$1".into(),
        });
        let [Command::Reveal { nth, .. }] = commands.as_slice() else {
            panic!("{commands:?}")
        };
        let found = Update::Reveal {
            nth: *nth,
            event_id: "$1".into(),
            found: true,
        };
        view.tell(found);
        view.act(Action::Open {
            room: "work/!b".into(),
        });
        let told = view.take_events();
        assert!(
            !told.iter().any(|e| matches!(e, Event::Reveal { .. })),
            "{told:?}"
        );
        // Told at once otherwise, after what is open.
        view.act(Action::Open { room: "!a".into() });
        let commands = view.act(Action::Reveal {
            event_id: "$1".into(),
        });
        let [Command::Reveal { nth, .. }] = commands.as_slice() else {
            panic!("{commands:?}")
        };
        view.tell(Update::Reveal {
            nth: *nth,
            event_id: "$1".into(),
            found: true,
        });
        let told = view.take_events();
        assert!(matches!(told.last(), Some(Event::Reveal { event_id }) if event_id == "$1"));
        assert!(
            matches!(told.first(), Some(Event::Opened { .. })),
            "{told:?}"
        );
    }

    #[test]
    fn the_drafts_are_listed_and_each_opens_its_own_conversation_with_its_own_text() {
        // Two accounts, each with a room called "Lunch".
        let mut view = view();
        view.tell(Update::Rooms(vec![
            RoomEntry {
                name: "Lunch".into(),
                ..room("!a", 0)
            },
            RoomEntry {
                name: "Lunch".into(),
                ..room("work/!b", 1)
            },
        ]));
        // Written as the screens tell it: each box says its text, with
        // the conversation it is in.
        let wrote = |view: &mut View, room: &str, thread: Option<&str>, text: &str| {
            view.act_in(Action::Draft { text: text.into() }, &place(room, thread));
        };
        wrote(&mut view, "!a", Some("$one"), "to the first thread");
        wrote(&mut view, "!a", Some("$two"), "to the second thread");
        wrote(&mut view, "work/!b", None, "to the other Lunch");
        wrote(&mut view, "!a", None, "/recover EsTc 1234");
        view.take_events();

        let listed = |view: &mut View| -> Vec<DraftRow> {
            act(view, serde_json::json!({"type": "list_drafts", "asked": 3}));
            let events = view.take_events();
            let answer = events.iter().find_map(|event| match event {
                Event::Drafts { asked: 3, drafts } => Some(drafts.to_vec()),
                _ => None,
            });
            answer.unwrap_or_else(|| panic!("{events:?}"))
        };
        let rows = listed(&mut view);
        let places: Vec<(&str, Option<&str>, &str, &str)> = rows
            .iter()
            .map(|row| {
                (
                    row.room.as_str(),
                    row.thread.as_deref(),
                    row.account.as_str(),
                    row.place.as_str(),
                )
            })
            .collect();
        // The recovery key is none of them.
        assert_eq!(
            places,
            [
                ("!a", Some("$one"), "default", "in a thread"),
                ("!a", Some("$two"), "default", "in a thread"),
                ("work/!b", None, "work", ""),
            ]
        );
        assert!(
            rows.iter()
                .all(|row| row.room_name == "Lunch" && !row.shown)
        );

        // What the box is told with the conversation opened.
        let draft_opened = |view: &mut View| -> (Option<RoomKey>, Option<String>, String) {
            let events = view.take_events();
            match opened_then(&events) {
                Some((
                    Event::Opened {
                        room,
                        thread,
                        draft,
                        ..
                    },
                    _,
                )) => (room.clone(), thread.clone(), draft.clone()),
                _ => panic!("{events:?}"),
            }
        };
        // The second thread: its room, then the thread in it.
        let commands = act(
            &mut view,
            serde_json::json!({"type": "open_draft", "room": "!a", "thread": "$two"}),
        );
        assert!(
            matches!(
                &commands[..],
                [Command::Open(room), Command::OpenThread { event_id }]
                    if *room == "!a" && event_id == "$two"
            ),
            "{commands:?}"
        );
        assert_eq!(
            draft_opened(&mut view),
            (
                Some("!a".into()),
                Some("$two".into()),
                "to the second thread".into()
            )
        );
        // It is the one shown now.
        let shown: Vec<bool> = listed(&mut view).iter().map(|row| row.shown).collect();
        assert_eq!(shown, [false, true, false]);

        // The other thread of the room that is open: only the thread.
        let commands = act(
            &mut view,
            serde_json::json!({"type": "open_draft", "room": "!a", "thread": "$one"}),
        );
        assert!(
            matches!(&commands[..], [Command::OpenThread { event_id }] if event_id == "$one"),
            "{commands:?}"
        );
        assert_eq!(draft_opened(&mut view).2, "to the first thread");

        // The room of the same name on the other account: its own text.
        let commands = act(
            &mut view,
            serde_json::json!({"type": "open_draft", "room": "work/!b"}),
        );
        assert!(
            matches!(&commands[..], [Command::Open(room)] if *room == "work/!b"),
            "{commands:?}"
        );
        assert_eq!(
            draft_opened(&mut view),
            (Some("work/!b".into()), None, "to the other Lunch".into())
        );
        // Nothing was lost by going from one to the other.
        assert_eq!(listed(&mut view).len(), 3);

        // A room's own draft from inside its thread: out of the thread.
        wrote(&mut view, "!a", None, "to the room");
        act(
            &mut view,
            serde_json::json!({"type": "open_draft", "room": "!a", "thread": "$one"}),
        );
        view.take_events();
        let commands = act(
            &mut view,
            serde_json::json!({"type": "open_draft", "room": "!a"}),
        );
        assert!(
            matches!(&commands[..], [Command::CloseThread]),
            "{commands:?}"
        );
        assert_eq!(
            draft_opened(&mut view),
            (Some("!a".into()), None, "to the room".into())
        );

        // Sent, left, signed out: gone from the list.
        view.act(send("to the room"));
        assert_eq!(listed(&mut view).len(), 3);
        act(
            &mut view,
            serde_json::json!({"type": "leave", "room": "!a"}),
        );
        let left = listed(&mut view);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].text, "to the other Lunch");
    }

    #[test]
    fn a_room_left_takes_its_drafts_and_its_threads_from_the_file() {
        let mut view = view_with_drafts(drafts_of(&[
            ("!a", "to the room"),
            ("!a|$root", "to the thread"),
            ("work/!b", "another room's"),
        ]));
        view.act(Action::Open { room: "!a".into() });
        view.take_effects();
        let commands = view.act(Action::Leave { room: "!a".into() });
        assert!(matches!(&commands[..], [Command::Leave { room: key }] if key == "!a"));
        assert_eq!(view.state.open_room, None);
        assert_eq!(
            view.take_effects(),
            [Effect::Drafts(drafts_of(&[("work/!b", "another room's")]))]
        );
        // A room that is not open, without drafts: nothing to write.
        view.act(Action::Open {
            room: "work/!b".into(),
        });
        view.take_effects();
        view.act(Action::Leave { room: "!a".into() });
        assert_eq!(
            view.state.open_room.as_ref().map(RoomKey::as_str),
            Some("work/!b")
        );
        assert!(view.take_effects().is_empty());
    }

    #[test]
    fn a_box_that_tells_its_text_after_its_room_went_keeps_no_draft() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.act(Action::Leave { room: "!a".into() });
        view.take_events();
        view.take_effects();
        let late = |view: &mut View, room: &str, text: &str| {
            view.act_in(Action::Draft { text: text.into() }, &place(room, None));
            view.take_effects()
        };
        // Left here, still listed until the server says so.
        assert!(late(&mut view, "!a", "half a thought").is_empty());
        // Its account signed out: its rooms are gone.
        let closed = view.state.forget_account(1);
        view.account_gone(closed);
        view.take_effects();
        assert!(late(&mut view, "work/!b", "another").is_empty());
        assert_eq!(view.state.drafts, Drafts::default());
        // Opened again (joined again): its drafts are kept again.
        view.act(Action::Open { room: "!a".into() });
        view.take_events();
        assert!(!late(&mut view, "!a", "back again").is_empty());
        assert_eq!(
            view.state.drafts.get(&RoomKey::from("!a"), None),
            Some("back again")
        );
    }

    #[test]
    fn the_rooms_the_list_and_the_settings_are_told_where_they_changed() {
        let mut view = view();
        let told = |view: &mut View| -> Vec<&'static str> {
            view.take_events()
                .iter()
                .filter_map(|event| match event {
                    Event::Rooms { .. } => Some("rooms"),
                    Event::Sidebar { .. } => Some("sidebar"),
                    Event::Settings(_) => Some("settings"),
                    _ => None,
                })
                .collect()
        };
        // The same list again (an account's sync): nothing is new.
        view.tell(Update::Rooms(vec![room("!a", 0), room("work/!b", 1)]));
        assert!(told(&mut view).is_empty());
        let mut renamed = room("!a", 0);
        renamed.name = "Lunch".into();
        view.tell(Update::Rooms(vec![renamed, room("work/!b", 1)]));
        assert_eq!(told(&mut view), ["rooms", "sidebar"]);
        view.act(Action::UnreadOnly { value: true });
        assert_eq!(told(&mut view), ["sidebar", "settings"]);
        // News in a room changes what its account counts for on the icon:
        // the accounts are told again, before the rooms.
        let mut news = room("work/!b", 1);
        news.unread = 3;
        view.tell(Update::Rooms(vec![room("!a", 0), news]));
        let events = view.take_events();
        let Some(Event::Accounts { accounts }) = events.first() else {
            panic!("{events:?}");
        };
        assert_eq!(accounts.iter().map(|a| a.badge).collect::<Vec<_>>(), [0, 1]);
        assert!(matches!(events.get(1), Some(Event::Rooms { .. })));
    }

    #[test]
    fn the_preferences_are_tidied_and_typed_for_the_languages_in_use() {
        let config: Config = toml::from_str(
            r#"
            images = "  "
            proxy = "  http://proxy:3128 "
            spell_languages = ["de_DE", " de_DE"]
            "#,
        )
        .unwrap();
        let mut view = view_with(&config);
        assert_eq!(view.state.prefs.proxy, "http://proxy:3128");
        assert_eq!(view.state.prefs.spell_languages, ["de_DE"]);
        assert_eq!(view.state.prefs.images, Prefs::default().images);
        // Other spelling languages: what is typed for LanguageTool is read
        // by them, not by those of the start.
        view.act(Action::SetPref {
            name: "spell_languages".into(),
            value: serde_json::json!(["en_GB"]),
        });
        assert_eq!(view.dictionaries, ["en_GB"]);
        view.dictionaries_loaded(checking::Loaded {
            asked: vec!["en_GB".into()],
            speller: None,
            languages: vec!["en_GB".into()],
            missing: Vec::new(),
            problem: None,
        });
        assert_eq!(view.dictionaries, ["en_GB"]);
    }

    /// Drafts as the file keeps them, by conversation key.
    fn drafts_of(kept: &[(&str, &str)]) -> Drafts {
        let kept: std::collections::BTreeMap<String, String> = kept
            .iter()
            .map(|(key, text)| ((*key).to_owned(), (*text).to_owned()))
            .collect();
        kept.into()
    }

    fn view_with_drafts(drafts: Drafts) -> View {
        let mut view = view();
        view.set_drafts(drafts);
        view
    }

    /// Where `opened` is in the events and the timeline after it.
    fn opened_then(events: &[Event]) -> Option<(&Event, Option<&Event>)> {
        let at = events
            .iter()
            .position(|event| matches!(event, Event::Opened { .. }))?;
        Some((&events[at], events.get(at + 1)))
    }

    #[test]
    fn opened_comes_first_and_its_timeline_right_after_it() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![item("in a")],
        });
        view.take_events();
        // Another room: none of the first room's messages under its name.
        view.act(Action::Open {
            room: "work/!b".into(),
        });
        let events = view.take_events();
        let Some((opened, Some(timeline))) = opened_then(&events) else {
            panic!("no timeline after opened: {events:?}");
        };
        assert_eq!(
            opened,
            &Event::Opened {
                room: Some("work/!b".into()),
                thread: None,
                pinned: false,
                draft: String::new(),
            }
        );
        assert_eq!(
            timeline,
            &Event::Timeline {
                room: "work/!b".into(),
                thread: None,
                items: Vec::new()
            }
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, Event::Timeline { .. }))
                .count(),
            1
        );
        // A thread of it: an empty conversation until the thread comes,
        // not the room's.
        view.tell(Update::Timeline {
            room: "work/!b".into(),
            items: vec![item("in b")],
        });
        view.take_events();
        view.act(Action::OpenThread {
            event_id: "$root".into(),
        });
        let events = view.take_events();
        assert_eq!(
            opened_then(&events),
            Some((
                &Event::Opened {
                    room: Some("work/!b".into()),
                    thread: Some("$root".into()),
                    pinned: false,
                    draft: String::new(),
                },
                Some(&Event::Timeline {
                    room: "work/!b".into(),
                    thread: Some("$root".into()),
                    items: Vec::new()
                })
            ))
        );
        // Closed: no timeline, there is no conversation.
        view.act(Action::Close);
        let events = view.take_events();
        assert_eq!(
            opened_then(&events),
            Some((
                &Event::Opened {
                    room: None,
                    thread: None,
                    pinned: false,
                    draft: String::new(),
                },
                None
            ))
        );
    }

    #[test]
    fn a_thread_replaces_the_conversation_until_it_is_closed() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        assert!(matches!(
            &view.act(Action::OpenThread { event_id: "$root".into() })[..],
            [Command::OpenThread { event_id }] if event_id == "$root"
        ));
        // The room's own conversation no longer reaches the app.
        view.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![item("room")],
        });
        view.tell(Update::Thread {
            room: "!a".into(),
            root: "$root".into(),
            items: vec![item("in the thread")],
        });
        assert_eq!(view.snapshot().items[0].item, item("in the thread"));
        assert_eq!(view.snapshot().thread.as_deref(), Some("$root"));
        // Clicking the open room again leads back out.
        assert!(matches!(
            &view.act(Action::Open { room: "!a".into() })[..],
            [Command::CloseThread]
        ));
        assert_eq!(view.snapshot().thread, None);
        assert!(matches!(
            &view.act(Action::OpenPinned)[..],
            [Command::OpenThread { event_id }] if event_id == PINNED_VIEW
        ));
    }

    #[test]
    fn a_thread_that_cannot_be_opened_leads_back_to_the_room() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.act(Action::OpenThread {
            event_id: "$root".into(),
        });
        view.take_events();
        view.tell(Update::ThreadFailed {
            room: "!a".into(),
            root: "$root".into(),
        });
        assert!(view.take_events().contains(&Event::Opened {
            room: Some("!a".into()),
            thread: None,
            pinned: false,
            draft: String::new(),
        }));
        // The room's conversation, which the account follows again.
        view.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![item("room")],
        });
        assert_eq!(view.snapshot().items[0].item, item("room"));
    }

    #[test]
    fn room_details_come_without_the_banned_and_with_names_cleaned() {
        use mothrix_core::model::{RoomDetails, RoomMember};
        let mut view = view();
        let member = |name: &str, banned| RoomMember {
            name: name.into(),
            banned,
            ..RoomMember::default()
        };
        view.tell(Update::RoomDetails(RoomDetails {
            room: "!a".into(),
            name: "Fin\u{202e}ance".into(),
            members: vec![member("Amy\u{202e}", false), member("Ben", true)],
            ..RoomDetails::default()
        }));
        let told = view
            .take_events()
            .into_iter()
            .find_map(|event| match event {
                Event::RoomDetails { details, .. } => Some(details),
                _ => None,
            });
        let details = told.expect("the details");
        assert_eq!(details.name, "Finance");
        assert_eq!(details.members, [member("Amy", false)]);
    }

    /// Words from outside with what would turn them around (an override,
    /// an isolate) or drive what prints them (ESC, BEL, a C1 CSI, DEL).
    const HOSTILE: &str = "A\u{202e}b\u{1b}[2J\u{7}\u{2067}c\u{9b}d\u{7f}";

    /// A string of `value` (or a key) with something obeyed in it. A
    /// line's `target` is left out: a fold key, made of a space's name,
    /// which the screens hand back and never show.
    fn obeyed_in(value: &serde_json::Value) -> Option<String> {
        let obeyed = |text: &str| {
            text.contains(|c: char| !matches!(c, '\n' | '\t') && message::obeyed(c))
                .then(|| text.to_owned())
        };
        match value {
            serde_json::Value::String(text) => obeyed(text),
            serde_json::Value::Array(values) => values.iter().find_map(obeyed_in),
            serde_json::Value::Object(map) => map
                .iter()
                .filter(|(key, _)| *key != "target")
                .find_map(|(key, value)| obeyed(key).or_else(|| obeyed_in(value))),
            _ => None,
        }
    }

    /// Every field that carries others' words is cleaned on the way out
    /// (`cleaned::Cleaned`): here each gets a hostile one, through the
    /// updates and calls that tell the app of it.
    #[test]
    fn no_event_carries_others_words_unclean() {
        use mothrix_core::model::{Latest, PollAnswer, Reaction, RoomMember};
        let words = || HOSTILE.to_owned();
        let problem = Problem {
            profile: "old".into(),
            text: words(),
            removable: true,
        };
        let mut view = View::new(vec![account("default")], vec![problem], &Config::default());
        view.tell(Update::Rooms(vec![RoomEntry {
            topic: words(),
            space: words(),
            latest: Some(Latest {
                sender: words(),
                text: words(),
                ..Latest::default()
            }),
            name: words(),
            ..room("!a", 0)
        }]));
        view.state.accounts[0].own_name = Some(words());
        view.state.accounts[0].label = words();
        // What the server, or the SDK, said went wrong.
        view.state.accounts[0].sync = SyncStatus::Error(words());
        view.act(Action::Open { room: "!a".into() });
        let poll = Poll {
            question: words(),
            answers: vec![PollAnswer {
                id: "a".into(),
                text: words(),
                voters: vec![words()],
                ..PollAnswer::default()
            }],
            ..Poll::default()
        };
        view.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![
                Item {
                    event_id: "$1".into(),
                    sender_name: words(),
                    caption: words(),
                    reactions: vec![Reaction {
                        key: words(),
                        count: 2,
                        mine: false,
                        senders: vec![words()],
                    }],
                    reply: Some((words(), words())),
                    read_by: vec![words()],
                    thread: Some((1, Some((words(), words())))),
                    ..item(&format!("{HOSTILE} https://example.org"))
                },
                Item {
                    event_id: "$2".into(),
                    kind: ItemKind::Poll(poll),
                    ..item(HOSTILE)
                },
                Item {
                    event_id: "$3".into(),
                    ..item(&format!("```\n{HOSTILE}\n```"))
                },
                Item {
                    event_id: "$4".into(),
                    kind: ItemKind::Undecryptable,
                    sender_name: words(),
                    ..item("")
                },
            ],
        });
        view.tell(Update::Typing {
            room: "!a".into(),
            names: vec![words()],
        });
        view.tell(Update::Members {
            room: "!a".into(),
            members: vec![Member {
                user_id: "@amy:x".into(),
                name: words(),
            }],
        });
        view.act(Action::Mention {
            asked: 1,
            text: "@a".into(),
            cursor: 2,
        });
        view.tell(Update::LinkPreview {
            url: "https://example.org".into(),
            title: words(),
            description: words(),
        });
        view.tell(Update::EditHistory {
            room: "!a".into(),
            event_id: "$1".into(),
            versions: vec![Version {
                ts_ms: 1,
                body: words(),
            }],
        });
        view.tell(Update::Verify(Some(VerifyState::Incoming {
            device: words(),
        })));
        view.tell(Update::Verify(Some(VerifyState::Failed(words()))));
        view.tell(Update::Pushers {
            account: 0,
            pushers: vec![mothrix_core::push::Registered {
                app_id: "app".into(),
                pushkey: "key".into(),
                app_name: words(),
                device_name: words(),
                gateway: String::new(),
                event_id_only: true,
            }],
        });
        // We are above both: the questions before removing and banning
        // name Amy, and Eve may be let back.
        let person = |user_id: &str, banned| RoomMember {
            user_id: user_id.into(),
            name: words(),
            banned,
            ..RoomMember::default()
        };
        view.tell(Update::RoomDetails(RoomDetails {
            room: "!a".into(),
            name: words(),
            topic: words(),
            alias: words(),
            members: vec![person("@amy:x", false), person("@eve:x", true)],
            can_kick: true,
            can_ban: true,
            settings: RoomSettings {
                own_level: 100,
                ..RoomSettings::default()
            },
            ..RoomDetails::default()
        }));
        view.tell(Update::Notice(words()));
        // A draft pasted from somewhere, in a thread that is not shown.
        view.state.drafts.keep(&"!a".into(), Some("$t"), HOSTILE);
        view.act(Action::ListDrafts { asked: 1 });
        // A reminder of a loaded message, in the room with that name,
        // already due: listed with the message's words, and said.
        view.state.reminders.set(&"!a".into(), None, "$1", 1, 1);
        view.act(Action::ListReminders { asked: 1 });
        // A typed time comes back with what it was read as.
        view.act(Action::RemindAt {
            asked: 2,
            text: words(),
        });
        view.tell_reminders();
        view.tell(Update::OpenPolls {
            nth: 0,
            polls: vec![OpenPoll {
                room: "!a".into(),
                room_name: words(),
                account: words(),
                event_id: "$1".into(),
                ts_ms: 1,
                question: words(),
                answers: vec![words()],
            }],
        });
        view.tell(Update::SearchResults {
            nth: 0,
            query: "lunch".into(),
            room: None,
            hits: vec![SearchHit {
                room: "!a".into(),
                room_name: words(),
                event_id: "$1".into(),
                sender: words(),
                ts_ms: 1,
                text: words(),
            }],
        });
        view.tell(Update::MediaKept {
            event_id: "$1".into(),
            path: "/tmp/kept".into(),
            name: words(),
        });
        view.sign_in_progress(words());
        view.sign_in_done(Err(words()));
        view.removed("other", Ok(None));
        let mut events = view.take_events();
        events.push(Event::Snapshot {
            snapshot: Box::new(view.snapshot()),
        });
        let mut kinds = std::collections::BTreeSet::new();
        for event in &events {
            let json = serde_json::to_value(event).unwrap();
            assert_eq!(obeyed_in(&json), None, "{json}");
            kinds.insert(json["type"].as_str().unwrap().to_owned());
        }
        for kind in [
            "accounts",
            "rooms",
            "sidebar",
            "timeline",
            "typing",
            "mentions",
            "link_preview",
            "edit_history",
            "verify",
            "pushers",
            "room_details",
            "notice",
            "search_results",
            "drafts",
            "reminders",
            "reminders_due",
            "reminder_alarms",
            "media_kept",
            "sign_in",
            "problems",
            "snapshot",
        ] {
            assert!(kinds.contains(kind), "no {kind} among {kinds:?}");
        }
        // They came, without what was obeyed.
        let clean = "Ab[2Jcd";
        assert!(events.contains(&Event::LinkPreview {
            url: "https://example.org".into(),
            title: shown(clean.to_owned()),
            description: shown(clean.to_owned()),
        }));
        let Some(Event::RoomDetails { admin, .. }) = events
            .iter()
            .find(|event| matches!(event, Event::RoomDetails { .. }))
        else {
            panic!("room details");
        };
        assert_eq!(
            admin.members[0].ask[&member::Act::Remove].title,
            format!("Remove {clean} from this room?")
        );
        assert_eq!(admin.banned[0].name, clean);
    }

    #[test]
    fn a_chosen_theme_another_program_keeps_follows_it_and_stays_chosen() {
        let config = Config {
            theme: "omarchy".into(),
            ..Config::default()
        };
        let mut view = view_with(&config);
        // Not there yet: the default colours, the choice kept for the config.
        assert_eq!(*view.themes.shown(), theme::default_palette());
        assert_eq!(view.theme_name(), "omarchy");
        let omarchy = |accent: u8| Palette {
            name: "omarchy".into(),
            accent: theme::Rgb(accent, 0, 0),
            ..theme::default_palette()
        };
        view.follow_themes(vec![omarchy(1)]);
        assert_eq!(*view.themes.shown(), omarchy(1));
        assert!(view.settings().themes.contains(&"omarchy".to_owned()));
        // Omarchy changes its theme: the colours follow.
        view.follow_themes(vec![omarchy(2)]);
        assert_eq!(view.themes.shown().accent, theme::Rgb(2, 0, 0));
        // A followed theme does not take a built-in one's name.
        let nord = Palette {
            name: "Nord".into(),
            ..omarchy(3)
        };
        view.follow_themes(vec![nord]);
        let names = view.settings().themes;
        assert_eq!(
            names
                .iter()
                .filter(|name| name.eq_ignore_ascii_case("nord"))
                .count(),
            1
        );
    }

    /// The marks of the last `checked` event, as (word, suggestions, message).
    fn marks(view: &mut View) -> Vec<(String, Vec<String>, Option<String>)> {
        view.take_events()
            .into_iter()
            .rev()
            .find_map(|event| match event {
                Event::Checked { marks, .. } => Some(marks.into_inner()),
                _ => None,
            })
            .expect("checked")
            .into_iter()
            .map(|mark| (mark.word, mark.suggestions, mark.message))
            .collect()
    }

    /// Dictionaries that know these words.
    fn knowing(view: &mut View, words: &'static [&'static str]) {
        let asked = view.state.prefs.dictionaries();
        view.dictionaries_loaded(checking::Loaded {
            asked,
            speller: Some(std::sync::Arc::new(mothrix_core::spell::Words(words))),
            languages: Vec::new(),
            missing: Vec::new(),
            problem: None,
        });
    }

    #[test]
    fn the_message_box_is_checked_with_the_dictionaries_and_a_word_can_be_ignored() {
        let mut view = view();
        view.state.prefs.spellcheck = true;
        knowing(&mut view, &["hello", "there", "help"]);
        view.act(Action::Check {
            asked: 1,
            text: "🦋 helo there ".into(),
        });
        assert_eq!(
            marks(&mut view),
            [(
                "helo".to_owned(),
                vec!["hello".to_owned(), "help".to_owned()],
                None
            )]
        );
        // Where it is, in the app's units: the butterfly is two. Asked
        // again, told again.
        view.act(Action::Check {
            asked: 1,
            text: "🦋 helo there ".into(),
        });
        let checked = view
            .take_events()
            .into_iter()
            .find_map(|event| match event {
                Event::Checked { marks, .. } => Some(marks),
                _ => None,
            });
        assert_eq!(checked.unwrap()[0].start, 3);
        view.act(Action::IgnoreWord {
            word: "Helo".into(),
        });
        assert!(
            view.take_effects()
                .contains(&Effect::IgnoreWord("helo".into()))
        );
        assert!(marks(&mut view).is_empty());
    }

    #[test]
    fn languagetool_is_asked_about_new_text_and_its_findings_are_marked() {
        use mothrix_core::model::GrammarMatch;
        let mut view = view();
        view.on_desktop();
        view.state.prefs.spellcheck = true;
        view.act(Action::SetPref {
            name: "languagetool_url".into(),
            value: serde_json::json!("http://lt.local"),
        });
        view.take_effects();
        let text = "He go home. ";
        view.act(Action::Check {
            asked: 4,
            text: text.into(),
        });
        // Answered at once (nothing marked yet), with the number asked.
        assert!(
            view.take_events()
                .iter()
                .any(|event| matches!(event, Event::Checked { asked: 4, .. }))
        );
        let effects = view.take_effects();
        let [Effect::CheckGrammar(request)] = &effects[..] else {
            panic!("{effects:?}");
        };
        assert_eq!(
            (request.text.as_str(), request.access.url.as_str()),
            (text, "http://lt.local")
        );
        let found = GrammarMatch {
            start: 3,
            end: 5,
            text: "go".into(),
            message: "Use “goes”.".into(),
            replacements: vec!["goes".into()],
            spelling: false,
        };
        view.grammar_result(text.into(), Ok(vec![found]));
        // LanguageTool's answer, told later, is for the same question.
        let events = view.take_events();
        assert!(events.iter().any(
            |event| matches!(event, Event::Checked { asked: 4, marks, .. } if marks.len() == 1)
        ));
        view.events = events;
        assert_eq!(
            marks(&mut view),
            [(
                "go".to_owned(),
                vec!["goes".to_owned()],
                Some("Use “goes”.".to_owned())
            )]
        );
        // An answer about an older text is dropped, and nothing told.
        view.grammar_result("He".into(), Ok(Vec::new()));
        assert!(view.take_events().is_empty());

        // Another server: the last one's findings go, the same text is
        // asked again, and its failure is said.
        view.act(Action::SetPref {
            name: "languagetool_url".into(),
            value: serde_json::json!("http://other.local"),
        });
        assert!(marks(&mut view).is_empty());
        let asked = view
            .take_effects()
            .into_iter()
            .find_map(|effect| match effect {
                Effect::CheckGrammar(request) => Some(request),
                _ => None,
            });
        let request = asked.expect("asked again");
        assert_eq!(request.access.url, "http://other.local");
        view.grammar_result(request.text, Err("cannot reach it".into()));
        assert!(view.take_events().iter().any(|event| matches!(
            event,
            Event::Notice { text } if text.contains("cannot reach it")
        )));
    }

    #[test]
    fn the_iphone_never_asks_languagetool() {
        let mut view = view();
        // A server set before (or in a config from elsewhere).
        view.state.prefs.languagetool_url = "http://lt.local".into();
        view.act(Action::Check {
            asked: 2,
            text: "He go home. ".into(),
        });
        // Answered, with nothing marked, and no server asked.
        assert!(view.take_events().iter().any(
            |event| matches!(event, Event::Checked { asked: 2, marks, .. } if marks.is_empty())
        ));
        assert!(
            !view
                .take_effects()
                .iter()
                .any(|effect| matches!(effect, Effect::CheckGrammar(_)))
        );
        // Nor does its settings page offer one.
        let rows = pref_rows::rows(&view.state.prefs, &view.state.sections, FrontEnd::Iphone);
        assert!(!rows.iter().any(|row| row.key.starts_with("languagetool")));
    }

    #[test]
    fn a_format_applies_to_the_selection_in_the_apps_units() {
        let mut view = view();
        // "🦋" is two UTF-16 units and one char.
        let commands = view.act(Action::Format {
            asked: 7,
            text: "🦋 hello there".into(),
            start: 3,
            end: 8,
            format: Format::Bold,
        });
        assert!(commands.is_empty());
        let formatted = view
            .take_events()
            .into_iter()
            .find_map(|event| match event {
                Event::Formatted {
                    asked,
                    text,
                    start,
                    end,
                } => Some((asked, text, start, end)),
                _ => None,
            });
        // Told back with the number it was asked with.
        assert_eq!(formatted, Some((7, "🦋 **hello** there".into(), 5, 10)));
    }

    #[test]
    fn each_person_comes_with_what_may_be_done_to_them_and_what_is_asked_first() {
        use mothrix_core::model::{RoomDetails, RoomMember};
        use mothrix_core::room_settings::{ADMIN, Level, MODERATOR, Permission};
        let mut view = view();
        let person = |id: &str, level, invited, banned| RoomMember {
            user_id: id.into(),
            name: id.trim_start_matches('@').into(),
            level,
            invited,
            banned,
        };
        let levels = Permission::ALL
            .into_iter()
            .map(|permission| Level {
                permission,
                level: match permission {
                    Permission::Kick | Permission::Ban | Permission::Permissions => MODERATOR,
                    _ => 0,
                },
            })
            .collect();
        // We are a moderator, with the ban level and not the kick level.
        view.tell(Update::RoomDetails(RoomDetails {
            room: "!a".into(),
            can_ban: true,
            members: vec![
                person("@me:default", MODERATOR, false, false),
                person("@amy:x", ADMIN, false, false),
                person("@ben:x", 0, true, false),
                person("@eve:x", 0, false, true),
            ],
            settings: RoomSettings {
                own_level: MODERATOR,
                levels,
                ..RoomSettings::default()
            },
            ..RoomDetails::default()
        }));
        let event = view
            .take_events()
            .into_iter()
            .find(|event| matches!(event, Event::RoomDetails { .. }))
            .expect("the details");
        let json = serde_json::to_value(&event).unwrap();
        let can = |at: usize| &json["admin"]["members"][at]["can"];
        // Ourselves: neither a chat nor a verification, nor removed.
        assert_eq!(can(0)["message"], false);
        assert_eq!(can(0)["verify"], false);
        assert_eq!(can(0)["ban"], false);
        // Above us: talked to, not banned.
        assert_eq!(can(1)["message"], true);
        assert_eq!(can(1)["ban"], false);
        // Invited: banned, asked about first; their role changed too.
        assert_eq!(can(2)["ban"], true);
        assert_eq!(can(2)["remove"], false);
        assert_eq!(can(2)["role"], true);
        assert_eq!(
            json["admin"]["members"][2]["ask"]["ban"]["title"],
            "Ban ben:x?"
        );
        assert!(json["admin"]["members"][2]["ask"].get("remove").is_none());
        // Banned: not let back with the ban level alone, so not listed
        // to let back.
        assert_eq!(can(3)["let_back"], false);
        assert_eq!(json["admin"]["banned"], serde_json::json!([]));
    }

    #[test]
    fn an_admin_is_offered_the_rooms_settings_and_roles_and_a_choice_goes_out() {
        use mothrix_core::model::{RoomDetails, RoomMember};
        use mothrix_core::room_settings::{ADMIN, Level, Permission};
        let mut view = view();
        let levels = Permission::ALL
            .into_iter()
            .map(|permission| Level {
                permission,
                level: if permission == Permission::UsersDefault {
                    0
                } else {
                    50
                },
            })
            .collect();
        let member = |id: &str, level, banned| RoomMember {
            user_id: id.into(),
            name: id.into(),
            level,
            banned,
            ..RoomMember::default()
        };
        view.tell(Update::RoomDetails(RoomDetails {
            room: "!a".into(),
            can_ban: true,
            can_kick: true,
            members: vec![member("@amy:x", 0, false), member("@ben:x", 0, true)],
            settings: RoomSettings {
                own_level: ADMIN,
                levels,
                ..RoomSettings::default()
            },
            ..RoomDetails::default()
        }));
        let admin = view
            .take_events()
            .into_iter()
            .find_map(|event| match event {
                Event::RoomDetails { admin, .. } => Some(admin),
                _ => None,
            })
            .expect("the details");
        assert_eq!(admin.banned.len(), 1);
        assert_eq!(admin.members.len(), 2);
        assert_eq!(admin.members[0].role, "member");
        assert_eq!(admin.members[0].roles.len(), 3);
        // The banned one: no role, only back in.
        assert!(admin.members[1].roles.is_empty() && admin.members[1].can.let_back);
        let joining = &admin.settings[0];
        assert_eq!(joining.key, "joining");
        assert!(!joining.choices.is_empty());
        // What a choice means, and which are asked about, come with it.
        let public = joining.choices.iter().find(|c| c.value == "public");
        assert!(public.is_some_and(|c| c.warning.is_some() && !c.ask && !c.current));
        let encryption = admin.settings.iter().find(|row| row.key == "encryption");
        assert!(encryption.is_some_and(|row| {
            row.choices
                .iter()
                .any(|c| c.value == "on" && c.ask && c.warning.is_some())
        }));
        let commands = view.act(Action::SetRoomSetting {
            room: "!a".into(),
            key: "joining".into(),
            value: "public".into(),
        });
        assert!(matches!(&commands[..], [Command::SetJoining { room, .. }] if room == "!a"));
        // Not one of the choices: nothing goes out, and it is said.
        let commands = view.act(Action::SetRoomSetting {
            room: "!a".into(),
            key: "ban".into(),
            value: "75".into(),
        });
        assert!(commands.is_empty());
        let commands = view.act(Action::Unban {
            room: "!a".into(),
            user_id: "@ben:x".into(),
        });
        assert!(matches!(&commands[..], [Command::Unban { user_id, .. }] if user_id == "@ben:x"));
    }

    #[test]
    fn a_closed_room_leaves_no_members_or_writers_behind() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.tell(Update::Typing {
            room: "!a".into(),
            names: vec!["Amy".into()],
        });
        view.tell(Update::Members {
            room: "!a".into(),
            members: vec![mothrix_core::model::Member::default()],
        });
        assert_eq!(view.state.typing, ["Amy"]);
        assert!(view.take_events().contains(&Event::Typing {
            room: "!a".into(),
            line: shown("Amy is writing…".to_owned())
        }));
        view.act(Action::Close);
        assert!(view.state.typing.is_empty() && view.state.members.is_empty());
    }

    /// What a message box's text is decides what goes out: a message
    /// (an emote with `/me`, a slash in front with `//`), a command
    /// carried out or refused, never sent as a message.
    #[test]
    fn a_command_line_is_never_sent_as_a_message() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.take_events();
        let is_sent = |commands: &[Command]| {
            commands
                .iter()
                .any(|command| matches!(command, Command::Send { .. } | Command::Reply { .. }))
        };
        // The recovery key: as the settings' "Enter recovery key" does,
        // from the room, an answer's box, a thread, another conversation
        // than the one shown, and the pinned messages.
        let recover = |view: &mut View, action: Action, place: &Place| {
            let commands = view.act_in(action, place);
            assert!(!is_sent(&commands), "{commands:?}");
            assert!(
                matches!(&commands[..], [Command::Recover(key)] if key == "EsTc 1234"),
                "{commands:?}"
            );
            let events = view.take_events();
            assert!(
                !events
                    .iter()
                    .any(|event| matches!(event, Event::NotSent { .. }))
            );
        };
        let reply = |text: &str| Action::Reply {
            event_id: "$1".into(),
            text: text.into(),
            mentions: Vec::new(),
        };
        recover(&mut view, send("/recover EsTc 1234"), &place("!a", None));
        recover(&mut view, send("  /recover EsTc 1234 "), &place("!a", None));
        recover(&mut view, reply("/recover EsTc 1234"), &place("!a", None));
        // In whatever case, as core keeps it from the drafts.
        recover(&mut view, send("/Recover EsTc 1234"), &place("!a", None));
        recover(
            &mut view,
            send("/recover EsTc 1234"),
            &place("work/!b", None),
        );
        view.act(Action::OpenPinned);
        recover(
            &mut view,
            send("/recover EsTc 1234"),
            &place("!a", Some(PINNED_VIEW)),
        );
        view.act(Action::CloseThread);
        view.take_events();

        // An emote, and a message that begins with a slash.
        let sent = |view: &mut View, typed: &str| match &view
            .act_in(send(typed), &place("!a", None))[..]
        {
            [Command::Send { text, emote, .. }, Command::Typing(false)] => (text.clone(), *emote),
            other => panic!("{typed}: {other:?}"),
        };
        assert_eq!(sent(&mut view, "/me waves"), ("waves".into(), true));
        assert_eq!(sent(&mut view, "//me waves"), ("/me waves".into(), false));
        assert_eq!(sent(&mut view, "//hello"), ("/hello".into(), false));
        assert!(matches!(
            &view.act(reply("/me nods"))[..],
            [Command::Reply { text, emote: true, .. }] if text == "nods"
        ));
        // An edit is never a command, whatever it starts with; `/me`
        // and `//` are read as in a new message.
        let edit = |text: &str| Action::Edit {
            event_id: "$1".into(),
            text: text.into(),
            mentions: Vec::new(),
        };
        assert!(matches!(
            &view.act(edit("/x"))[..],
            [Command::Edit { text, emote: false, .. }] if text == "/x"
        ));
        assert!(matches!(
            &view.act(edit("//x"))[..],
            [Command::Edit { text, emote: false, .. }] if text == "/x"
        ));
        assert!(matches!(
            &view.act(edit("/me nods"))[..],
            [Command::Edit { text, emote: true, .. }] if text == "nods"
        ));
        // But a recovery key typed into an edit is never its new text:
        // it is the command it is, there and among the pinned messages.
        recover(&mut view, edit("/recover EsTc 1234"), &place("!a", None));
        view.act(Action::OpenPinned);
        recover(
            &mut view,
            edit("/recover EsTc 1234"),
            &place("!a", Some(PINNED_VIEW)),
        );
        view.act(Action::CloseThread);
        view.take_events();

        // Another command: refused, said, and given back to the box, as
        // typed; a recovery key without its space is not said either.
        view.take_events();
        for typed in ["/foo bar", "/recover", "/recoverEsTc"] {
            assert!(
                view.act_in(send(typed), &place("!a", None)).is_empty(),
                "{typed}"
            );
            let events = view.take_events();
            assert!(
                events
                    .iter()
                    .any(|event| matches!(event, Event::Notice { text }
                    if !text.contains("EsTc") && !text.contains("bar"))),
                "{events:?}"
            );
            assert!(
                events.contains(&Event::NotSent {
                    room: "!a".into(),
                    thread: None,
                    text: typed.into(),
                    mentions: shown(Vec::new()),
                }),
                "{events:?}"
            );
        }
        // Typed in a box of a conversation no longer shown: it goes back
        // to that one, not into the box of the one shown now.
        assert!(
            view.act_in(send("/foo"), &place("work/!b", Some("$t")))
                .is_empty()
        );
        assert!(view.take_events().contains(&Event::NotSent {
            room: "work/!b".into(),
            thread: Some("$t".into()),
            text: "/foo".into(),
            mentions: shown(Vec::new()),
        }));
    }

    #[test]
    fn a_message_put_into_the_box_to_edit_goes_out_as_what_it_was() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        let of = |kind: ItemKind, body: &str| Item {
            kind,
            body: body.into(),
            ..Item::default()
        };
        // An emote, a message that begins like one, one that begins with
        // a slash, and a plain one.
        let items = [
            of(ItemKind::Emote, "waves"),
            of(ItemKind::Text, "/me waves"),
            of(ItemKind::Text, "/x"),
            of(ItemKind::Text, "hello"),
        ];
        let told = Message::of(
            &items,
            message::Shown::Room,
            Features::ALL,
            &view.state.prefs,
            &theme::default_palette(),
        );
        assert_eq!(told[0].as_typed, "/me waves");
        assert_eq!(told[3].as_typed, "hello");
        // What the screens are given for the box, sent back unchanged.
        for (item, message) in items.iter().zip(&told) {
            let edited = view.act(Action::Edit {
                event_id: "$1".into(),
                text: message.as_typed.to_string(),
                mentions: Vec::new(),
            });
            let emote = item.kind == ItemKind::Emote;
            assert!(
                matches!(
                    &edited[..],
                    [Command::Edit { text, emote: said, .. }] if *text == item.body && *said == emote
                ),
                "{:?}: {edited:?}",
                item.body
            );
        }
    }

    #[test]
    fn a_file_copied_for_sending_goes_when_the_view_refuses_it() {
        // A copy as the app makes one: a folder of its own in the
        // uploads folder, with the file in it.
        let copy = |name: &str| {
            let folder = mothrix_core::folders::uploads()
                .join(format!("test-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let file = folder.join("x.png");
            std::fs::write(&file, b"x").unwrap();
            file
        };
        let upload = |file: &std::path::Path| Action::UploadPath {
            path: file.display().to_string(),
            caption: None,
        };
        let voice = |file: &std::path::Path| Action::SendVoice {
            path: file.display().to_string(),
            duration_ms: 1,
            waveform: Vec::new(),
        };
        let mut view = view();
        // No room is open.
        for (name, action) in [("none", upload as fn(&_) -> _), ("none-voice", voice)] {
            let file = copy(name);
            assert!(view.act(action(&file)).is_empty());
            assert!(!file.exists(), "{name}");
        }
        // Another conversation was opened meanwhile.
        view.act(Action::Open { room: "!a".into() });
        for (name, action) in [("other", upload as fn(&_) -> _), ("other-voice", voice)] {
            let file = copy(name);
            assert!(
                view.act_in(action(&file), &place("work/!b", None))
                    .is_empty()
            );
            assert!(!file.exists(), "{name}");
        }
        // Among the pinned messages.
        view.act(Action::OpenPinned);
        let file = copy("pinned");
        assert!(view.act(upload(&file)).is_empty());
        assert!(!file.exists());
        // One that is sent stays for the backend, which removes it.
        view.act(Action::CloseThread);
        let file = copy("sent");
        assert!(matches!(
            &view.act(upload(&file))[..],
            [Command::SendFile { .. }]
        ));
        assert!(file.exists());
        mothrix_core::folders::sent(&file);
    }

    #[test]
    fn a_message_is_forwarded_only_from_the_conversation_it_was_seen_in() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.take_events();
        let forward = || Action::Forward {
            event_id: "$1".into(),
            room: "work/!b".into(),
        };
        // The page was opened in another room (or in a thread), and the
        // question answered after this one was shown: the open room has
        // no such message, or another one of that id.
        for seen_in in [place("work/!b", None), place("!a", Some("$t"))] {
            assert!(view.act_in(forward(), &seen_in).is_empty());
            assert!(view.take_events().iter().any(
                |event| matches!(event, Event::Notice { text } if text.contains("Not forwarded"))
            ));
        }
        assert!(matches!(
            &view.act_in(forward(), &place("!a", None))[..],
            [Command::Forward { .. }]
        ));
    }

    #[test]
    fn a_pin_is_changed_only_in_the_conversation_it_was_pressed_in() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.take_events();
        let pin = || Action::TogglePin {
            event_id: "$1".into(),
        };
        // Pressed in another room, a thread or among the pinned messages,
        // and another conversation opened by itself before it came.
        for pressed_in in [
            place("work/!b", None),
            place("!a", Some("$t")),
            place("!a", Some(PINNED_VIEW)),
        ] {
            assert!(view.act_in(pin(), &pressed_in).is_empty());
            assert!(view.take_events().iter().any(
                |event| matches!(event, Event::Notice { text } if text.contains("pin was not changed"))
            ));
        }
        assert!(matches!(
            &view.act_in(pin(), &place("!a", None))[..],
            [Command::TogglePin { .. }]
        ));
        // Among the pinned messages, where they are shown, a pin is taken off.
        view.act(Action::OpenPinned);
        view.take_events();
        assert!(matches!(
            &view.act_in(pin(), &place("!a", Some(PINNED_VIEW)))[..],
            [Command::TogglePin { .. }]
        ));
    }

    #[test]
    fn nothing_is_written_among_the_pinned_messages() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.act(Action::OpenPinned);
        view.take_events();
        let pinned = place("!a", Some(PINNED_VIEW));
        for action in [
            send("hello"),
            send("/me waves"),
            Action::Reply {
                event_id: "$1".into(),
                text: "yes".into(),
                mentions: Vec::new(),
            },
            Action::Edit {
                event_id: "$1".into(),
                text: "fixed".into(),
                mentions: Vec::new(),
            },
            Action::UploadPath {
                path: "/tmp/x.png".into(),
                caption: None,
            },
            Action::Upload {
                name: "x.png".into(),
                data: String::new(),
                caption: None,
            },
            Action::SendVoice {
                path: "/tmp/v.ogg".into(),
                duration_ms: 1000,
                waveform: Vec::new(),
            },
            Action::CreatePoll {
                asked: 3,
                question: "Lunch?".into(),
                answers: vec!["Yes".into(), "No".into()],
                multiple: false,
                hidden: false,
            },
        ] {
            assert!(action.writes_into_conversation(), "{action:?}");
            assert!(
                view.act_in(action.clone(), &pinned).is_empty(),
                "{action:?}"
            );
            assert!(
                view.take_effects()
                    .iter()
                    .all(|effect| !matches!(effect, Effect::Upload { .. }))
            );
            let events = view.take_events();
            assert!(
                events
                    .iter()
                    .any(|event| matches!(event, Event::Notice { .. })),
                "{action:?}: {events:?}"
            );
            // What was written in the box is given back.
            if matches!(
                action,
                Action::Send { .. } | Action::Reply { .. } | Action::Edit { .. }
            ) {
                assert!(
                    events
                        .iter()
                        .any(|event| matches!(event, Event::NotSent { .. })),
                    "{action:?}"
                );
            }
        }
    }

    #[test]
    fn the_room_is_told_while_a_message_is_written_not_a_command() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        let typing = |view: &mut View, text: &str| view.act(Action::Typing { text: text.into() });
        // Again at every change while writing, so that it does not time
        // out; once when it ends.
        assert!(matches!(
            typing(&mut view, "h")[..],
            [Command::Typing(true)]
        ));
        assert!(matches!(
            typing(&mut view, "hi")[..],
            [Command::Typing(true)]
        ));
        assert!(matches!(
            typing(&mut view, "/recover EsTc")[..],
            [Command::Typing(false)]
        ));
        assert!(typing(&mut view, "/recover EsTc 1234").is_empty());
        assert!(typing(&mut view, "   ").is_empty());
        assert!(matches!(
            typing(&mut view, "/me waves")[..],
            [Command::Typing(true)]
        ));
        assert!(matches!(
            typing(&mut view, "//x")[..],
            [Command::Typing(true)]
        ));
        // Sent: no longer.
        view.act(send("//x"));
        assert!(typing(&mut view, "").is_empty());
        // A key pressed in another room's box, told after this one
        // opened, tells this one nothing; a thread's box is its room's.
        assert!(
            view.act_in(
                Action::Typing { text: "hi".into() },
                &place("work/!b", None)
            )
            .is_empty()
        );
        assert!(matches!(
            view.act_in(
                Action::Typing { text: "hi".into() },
                &place("!a", Some("$t"))
            )[..],
            [Command::Typing(true)]
        ));
    }

    #[test]
    fn messages_go_to_the_open_room_and_blank_ones_nowhere() {
        let mut view = view();
        assert!(view.act(send("hello")).is_empty());
        view.act(Action::Open { room: "!a".into() });
        assert!(view.act(send("  \n")).is_empty());
        assert!(matches!(
            &view.act(send(" hello "))[..],
            [Command::Send { into, text, .. }, Command::Typing(false)]
                if into.room == "!a" && text == "hello"
        ));
        assert!(
            act(
                &mut view,
                serde_json::json!({"type": "reply", "event_id": "$1", "text": " "})
            )
            .is_empty()
        );
        assert!(matches!(
            &act(&mut view, serde_json::json!({"type": "edit", "event_id": "$1", "text": "fixed"}))[..],
            [Command::Edit { event_id, text, .. }] if event_id == "$1" && text == "fixed"
        ));
    }

    #[test]
    fn a_vote_goes_in_the_poll_s_own_format() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![Item {
                event_id: "$poll".into(),
                kind: ItemKind::Poll(Poll {
                    format: PollFormat::Mixed,
                    ..Poll::default()
                }),
                ..Item::default()
            }],
        });
        assert!(matches!(
            &act(&mut view, serde_json::json!({"type": "vote", "event_id": "$poll", "answer": "x"}))[..],
            [Command::Vote { format: PollFormat::Mixed, answers, .. }] if answers == &["x"]
        ));
        assert!(
            act(
                &mut view,
                serde_json::json!({"type": "vote", "event_id": "$other", "answer": "x"})
            )
            .is_empty()
        );
    }

    #[test]
    fn a_tap_on_an_answer_toggles_it_within_what_the_poll_allows() {
        use mothrix_core::model::PollAnswer;
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        let answer = |id: &str, self_voted: bool| PollAnswer {
            id: id.into(),
            self_voted,
            ..PollAnswer::default()
        };
        view.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![Item {
                event_id: "$poll".into(),
                kind: ItemKind::Poll(Poll {
                    max_selections: 2,
                    answers: vec![answer("a", true), answer("b", false), answer("c", false)],
                    ..Poll::default()
                }),
                ..Item::default()
            }],
        });
        let mut tap = |answer: &str| {
            act(
                &mut view,
                serde_json::json!({"type": "vote", "event_id": "$poll", "answer": answer}),
            )
        };
        // A second answer joins the first; the first tapped again goes.
        assert!(matches!(
            &tap("b")[..],
            [Command::Vote { answers, .. }] if answers == &["a", "b"]
        ));
        assert!(matches!(
            &tap("a")[..],
            [Command::Vote { answers, .. }] if answers.is_empty()
        ));
    }

    #[test]
    fn messages_say_what_can_be_done_to_them() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        let poll = Item {
            event_id: "$poll".into(),
            is_own: true,
            kind: ItemKind::Poll(Poll {
                question: "Lunch?".into(),
                ..Poll::default()
            }),
            ..Item::default()
        };
        let mut file = item("a.png");
        file.event_id = "$file".into();
        file.kind = ItemKind::Media;
        file.can_edit = true;
        view.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![poll, file],
        });
        let items = view.snapshot().items;
        assert!(items[0].can.end_poll && !items[0].can.forward && items[0].can.thread);
        assert_eq!(items[0].copy, "Lunch?");
        assert!(items[1].can.forward && items[1].can.open_media && !items[1].can.edit);
        // A poll is not forwarded, even when asked.
        let forward = |event_id: &str| Action::Forward {
            event_id: event_id.into(),
            room: "work/!b".into(),
        };
        assert!(view.act(forward("$poll")).is_empty());
        assert_eq!(view.act(forward("$file")).len(), 1);

        // Among the pinned messages nothing is written, and no thread opens.
        view.act(Action::OpenPinned);
        view.tell(Update::Thread {
            room: "!a".into(),
            root: PINNED_VIEW.into(),
            items: vec![item("pinned")],
        });
        assert!(!view.snapshot().items[0].can.thread);
        assert!(view.act(send("hello")).is_empty());
    }

    #[test]
    fn what_is_done_to_a_message_needs_an_open_room() {
        let mut view = view();
        for action in [
            serde_json::json!({"type": "reply", "event_id": "$1", "text": "hi"}),
            serde_json::json!({"type": "edit", "event_id": "$1", "text": "hi"}),
            serde_json::json!({"type": "delete", "event_id": "$1"}),
            serde_json::json!({"type": "react", "event_id": "$1", "key": "👍"}),
            serde_json::json!({"type": "toggle_pin", "event_id": "$1"}),
            serde_json::json!({"type": "open_media", "event_id": "$1"}),
        ] {
            assert!(act(&mut view, action.clone()).is_empty(), "{action}");
        }
        view.act(Action::Open { room: "!a".into() });
        // Only people still named in the text are mentioned.
        let amy = serde_json::json!({"user_id": "@amy:x", "name": "Amy"});
        let ben = serde_json::json!({"user_id": "@ben:x", "name": "Ben"});
        assert!(matches!(
            &act(&mut view, serde_json::json!({
                "type": "edit", "event_id": "$1", "text": "hi @Amy", "mentions": [amy, ben]
            }))[..],
            [Command::Edit { mentions, .. }] if mentions.len() == 1 && mentions[0].name == "Amy"
        ));
    }

    #[test]
    fn the_identity_is_reset_with_a_password_and_push_targets_are_listed_and_removed() {
        let mut view = view();
        // No password: nothing goes out, and the user is told.
        assert!(
            act(
                &mut view,
                serde_json::json!({"type": "reset_identity", "account": 1, "password": ""})
            )
            .is_empty()
        );
        assert!(matches!(
            &act(&mut view, serde_json::json!({"type": "reset_identity", "account": 1, "password": "pw"}))[..],
            [Command::To { account: 1, command }]
                if matches!(&**command, Command::ResetIdentity { password } if password == "pw")
        ));
        assert!(matches!(
            &act(&mut view, serde_json::json!({"type": "pushers", "account": 1}))[..],
            [Command::To { account: 1, command }] if matches!(**command, Command::Pushers)
        ));
        assert!(matches!(
            &act(&mut view, serde_json::json!({
                "type": "remove_pusher", "account": 1, "app_id": "app", "pushkey": "old"
            }))[..],
            [Command::To { account: 1, command }]
                if matches!(&**command, Command::RemovePusher { pushkey, .. } if pushkey == "old")
        ));
        // This phone's own is marked: the token it registered.
        view.act(Action::RegisterPush {
            account: 1,
            token: "mine".into(),
            app_id: "app".into(),
            gateway: "https://push.example.org".into(),
            device: "iPhone".into(),
            lang: "en".into(),
        });
        view.take_events();
        let pusher = |pushkey: &str| mothrix_core::push::Registered {
            app_id: "app".into(),
            pushkey: pushkey.into(),
            app_name: "mothrix".into(),
            device_name: "iPhone\u{202e}".into(),
            gateway: String::new(),
            event_id_only: true,
        };
        view.tell(Update::Pushers {
            account: 1,
            pushers: vec![pusher("mine"), pusher("old")],
        });
        let told = view
            .take_events()
            .into_iter()
            .find_map(|event| match event {
                Event::Pushers {
                    account: 1,
                    pushers,
                    ..
                } => Some(pushers),
                _ => None,
            });
        let told = told.unwrap();
        assert_eq!(
            told.iter()
                .map(|p| (p.pushkey.as_str(), p.this_device))
                .collect::<Vec<_>>(),
            [("mine", true), ("old", false)]
        );
        // Their names as the screens may show them: the device's, else
        // the app id (neither as it came).
        assert_eq!(told[0].device, "iPhone");
        assert_eq!(told[0].name, "iPhone");
        let nameless = mothrix_core::push::Registered {
            app_id: "other.app\u{202e}".into(),
            device_name: " ".into(),
            ..pusher("theirs")
        };
        view.tell(Update::Pushers {
            account: 1,
            pushers: vec![nameless],
        });
        let named = view
            .take_events()
            .into_iter()
            .find_map(|event| match event {
                Event::Pushers { pushers, .. } => Some(pushers[0].name.to_string()),
                _ => None,
            });
        assert_eq!(named.as_deref(), Some("other.app"));
    }

    #[test]
    fn the_desktops_shortcuts_have_the_keys_the_config_gives() {
        let mut config = Config::default();
        config.keys.insert(
            "search".into(),
            mothrix_core::config::Keys::One("alt+s".into()),
        );
        let view = view_with(&config);
        let keys = |name: &str| {
            view.settings()
                .shortcuts
                .into_iter()
                .find(|shortcut| shortcut.name == name)
                .map(|shortcut| shortcut.keys)
        };
        assert_eq!(keys("search").unwrap(), ["alt+s"]);
        // Taken from settings, as in the terminal.
        assert_eq!(keys("settings").unwrap(), ["f2"]);
        assert_eq!(keys("find_room").unwrap(), ["ctrl+k"]);
        // Only those the screens have something for.
        assert!(keys("reply").is_none());
    }

    #[test]
    fn account_commands_go_to_the_account_named() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        // Named with the command, whichever room is open.
        assert!(matches!(
            &view.act(Action::VerifyDevice { account: 1 })[..],
            [Command::To { account: 1, command }] if matches!(**command, Command::VerifyStart)
        ));
        assert_eq!(view.active_account(), 0);
        assert!(view.act(Action::VerifyDevice { account: 7 }).is_empty());
    }

    #[test]
    fn an_account_in_iserv_mode_is_offered_what_iserv_has() {
        let config: Config = toml::from_str(r#"iserv = ["work"]"#).unwrap();
        let mut view = view_with(&config);
        view.take_events();
        // Told with what its server offers.
        let json = serde_json::to_value(view.snapshot()).unwrap();
        assert_eq!(json["accounts"][1]["iserv"], true);
        assert_eq!(json["accounts"][1]["features"]["new_chats"], false);
        assert_eq!(json["accounts"][0]["features"]["encryption"], true);
        // A room's info goes by its key, also for a room not listed (yet):
        // no encryption, no notification setting.
        for (room, features) in [("work/!new", Features::ISERV), ("!new", Features::ALL)] {
            view.tell(Update::RoomDetails(mothrix_core::model::RoomDetails {
                room: room.into(),
                ..Default::default()
            }));
            let told = view
                .take_events()
                .into_iter()
                .find_map(|event| match event {
                    Event::RoomDetails { admin, .. } => Some(admin.features),
                    _ => None,
                });
            assert_eq!(told, Some(features), "{room}");
        }

        let refused = |view: &mut View, action: serde_json::Value| {
            let commands = act(view, action.clone());
            assert!(commands.is_empty(), "{action}: {commands:?}");
            assert!(
                view.take_events().iter().any(|event| matches!(
                    event,
                    Event::Notice { text } if text.as_str() == features::NOT_ON_ISERV
                )),
                "{action}"
            );
        };
        refused(
            &mut view,
            serde_json::json!({"type": "start_dm", "account": 1, "user_id": "@amy:x"}),
        );
        refused(
            &mut view,
            serde_json::json!({"type": "create_room", "account": 1, "name": "Club"}),
        );
        refused(
            &mut view,
            serde_json::json!({"type": "notify", "room": "work/!b", "mode": "Mute"}),
        );
        refused(
            &mut view,
            serde_json::json!({"type": "verify_device", "account": 1}),
        );
        refused(
            &mut view,
            serde_json::json!({"type": "backup", "account": 1, "renew": false}),
        );
        // Joining, and the other account, are as they were.
        assert_eq!(
            act(
                &mut view,
                serde_json::json!({"type": "join", "account": 1, "target": "#club:x"})
            )
            .len(),
            1
        );
        assert_eq!(
            act(
                &mut view,
                serde_json::json!({"type": "create_room", "account": 0, "name": "Club"})
            )
            .len(),
            1
        );

        // Switched off again: told, kept, and offered.
        act(
            &mut view,
            serde_json::json!({"type": "set_iserv", "account": 1, "on": false}),
        );
        assert!(view.state.config_dirty);
        assert!(view.take_events().iter().any(|event| matches!(
            event,
            Event::Accounts { accounts } if accounts[1].features == Features::ALL
        )));
        assert_eq!(
            act(
                &mut view,
                serde_json::json!({"type": "verify_device", "account": 1})
            )
            .len(),
            1
        );
    }

    /// Samples of what the app's screens read, from the real types:
    /// `MOTHRIX_WRITE_FIXTURES=1 cargo test -p mothrix-ffi` writes them to
    /// `ios/MothrixTests/Fixtures`, where the Swift tests and the nsh
    /// screens' (`ui/protocol.test.tsx`) read them; without, this fails
    /// when they are not what Rust sends now.
    #[test]
    fn what_the_swift_side_decodes() {
        let mut view = view();
        view.tell(Update::Rooms(vec![
            RoomEntry {
                unread: 2,
                mentions: 1,
                is_dm: true,
                ..room("!a", 0)
            },
            RoomEntry {
                latest: Some(mothrix_core::model::Latest {
                    sender: "Ben".into(),
                    own: false,
                    text: "Soup today".into(),
                    ts_ms: 1_763_500_000_000,
                }),
                ..room("work/!b", 1)
            },
        ]));
        view.act(Action::Open { room: "!a".into() });
        let poll = Poll {
            question: "Lunch?".into(),
            answers: vec![
                mothrix_core::model::PollAnswer {
                    id: "a".into(),
                    text: "Pizza".into(),
                    ..Default::default()
                },
                mothrix_core::model::PollAnswer {
                    id: "b".into(),
                    text: "Soup".into(),
                    ..Default::default()
                },
            ],
            ..Poll::default()
        };
        view.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![
                Item {
                    key: "k1".into(),
                    can_pin: true,
                    event_id: "$1".into(),
                    sender_id: "@amy:example.org".into(),
                    sender_name: "Amy".into(),
                    ts_ms: 1_763_500_000_000,
                    reactions: vec![mothrix_core::model::Reaction {
                        key: "👍".into(),
                        count: 2,
                        mine: true,
                        ..Default::default()
                    }],
                    ..item(
                        "**Hello** _there_, see https://example.org\n\n```rust\nfn main() {}\n```",
                    )
                },
                Item {
                    key: "k2".into(),
                    can_pin: true,
                    event_id: "$2".into(),
                    is_own: true,
                    reply: Some(("Amy".into(), "Hello there".into())),
                    thread: Some((3, Some(("Ben".into(), "me too".into())))),
                    read_by: vec!["Amy".into()],
                    ..item("Yes!")
                },
                Item {
                    key: "k3".into(),
                    can_pin: true,
                    event_id: "$3".into(),
                    kind: ItemKind::Media,
                    image: true,
                    ..item("photo.jpg")
                },
                Item {
                    key: "k4".into(),
                    can_pin: true,
                    event_id: "$4".into(),
                    kind: ItemKind::Poll(poll),
                    ..item("Lunch?")
                },
                Item {
                    key: "k5".into(),
                    kind: ItemKind::DateDivider,
                    ..item("Today")
                },
                Item {
                    key: "k6".into(),
                    event_id: "$5".into(),
                    kind: ItemKind::Redacted,
                    sender_id: "@ben:example.org".into(),
                    sender_name: "Ben".into(),
                    ..item("")
                },
            ],
        });
        view.problems = vec![Problem {
            profile: "old".into(),
            text: "old: its store could not be opened".into(),
            removable: true,
        }];
        // What came of the above (the rooms, the conversation, what is
        // open), and one of every other kind.
        let mut events = view.take_events();
        // The accounts' sample is the one below (the rooms' news told
        // them again, with what each counts for on the icon).
        events.retain(|event| !matches!(event, Event::Accounts { .. }));
        events.push(Event::Snapshot {
            snapshot: Box::new(view.snapshot()),
        });
        events.push(Event::Notify {
            room: "work/!b".into(),
            title: shown("Standup".into()),
            body: shown("Amy: Lunch?".into()),
        });
        let mut failing = account("school");
        failing.sync = SyncStatus::Error("no answer".into());
        let verify = |state| Event::Verify {
            state: shown(state),
        };
        events.extend([
            Event::Accounts {
                accounts: shown(
                    [account("default"), failing]
                        .map(|account| AccountShown {
                            features: account.features(),
                            badge: 2,
                            account,
                        })
                        .into(),
                ),
            },
            Event::Sidebar {
                lines: view.lines(),
            },
            Event::Picture {
                event_id: "$3".into(),
                url: "data:image/png;base64,AQID".into(),
            },
            Event::Avatar {
                room: "!a".into(),
                url: "data:image/png;base64,AQID".into(),
            },
            Event::LinkPreview {
                url: "https://example.org".into(),
                title: shown("Example".into()),
                description: shown("A domain for examples.".into()),
            },
            Event::Typing {
                room: "!a".into(),
                line: shown("Amy is writing…".to_owned()),
            },
            Event::NextUnread {
                room: Some("!b".into()),
            },
            Event::CatchUp {
                pass: shown(Some(Progress {
                    label: "School".into(),
                    running: true,
                    at: 3,
                    total: 12,
                    next: Some("work/!b".into()),
                    next_name: "Standup".into(),
                    line: "School: 3 of 12".into(),
                    again: 0,
                })),
            },
            Event::Notice {
                text: shown("Open a room first.".into()),
            },
            Event::Settings(Box::new(view.settings())),
            verify(Some(VerifyState::Incoming {
                device: "Amy's phone".into(),
            })),
            verify(Some(VerifyState::Waiting)),
            verify(Some(VerifyState::Emojis(vec![
                ("🐶".into(), "Dog".into()),
                ("🔑".into(), "Key".into()),
            ]))),
            verify(Some(VerifyState::Confirming)),
            verify(Some(VerifyState::Done)),
            verify(Some(VerifyState::Failed("the emoji did not match".into()))),
            verify(None),
            Event::RecoveryKey {
                key: "EsTc 5Sv9 fixt ure0".into(),
            },
            Event::RoomDetails {
                asked: 4,
                details: shown(RoomDetails {
                    room: "!a".into(),
                    name: "Lunch".into(),
                    topic: "Where to".into(),
                    alias: "#lunch:example.org".into(),
                    encrypted: true,
                    members: vec![
                        mothrix_core::model::RoomMember {
                            user_id: "@amy:example.org".into(),
                            name: "Amy".into(),
                            level: 100,
                            ..Default::default()
                        },
                        mothrix_core::model::RoomMember {
                            user_id: "@ben:example.org".into(),
                            name: "Ben".into(),
                            ..Default::default()
                        },
                    ],
                    can_invite: true,
                    can_kick: true,
                    can_ban: true,
                    ..RoomDetails::default()
                }),
                admin: shown(Admin {
                    settings: vec![SettingsRow {
                        key: "joining".into(),
                        label: "Who may join".into(),
                        value: "only who is invited".into(),
                        choices: vec![
                            mothrix_core::room_settings::Choice {
                                value: "invite".into(),
                                label: "only who is invited".into(),
                                current: true,
                                warning: None,
                                ask: false,
                            },
                            mothrix_core::room_settings::Choice {
                                value: "public".into(),
                                label: "anyone".into(),
                                current: false,
                                warning: Some(
                                    "Anyone who knows the room's address can then come in.".into(),
                                ),
                                ask: false,
                            },
                        ],
                        note: None,
                    }],
                    members: vec![
                        // Ourselves: only a lower role.
                        MemberOffers {
                            user_id: "@amy:example.org".into(),
                            listed: "admin".into(),
                            role: "admin".into(),
                            roles: vec![RoleChoice {
                                level: 50,
                                label: "moderator".into(),
                                warning: Some(
                                    "you cannot raise yourself again; only someone above you can"
                                        .into(),
                                ),
                            }],
                            can: member::Offered {
                                role: true,
                                ..member::Offered::default()
                            },
                            ask: BTreeMap::new(),
                        },
                        {
                            let can = member::Offered {
                                message: true,
                                verify: true,
                                remove: true,
                                ban: true,
                                ..member::Offered::default()
                            };
                            MemberOffers {
                                user_id: "@ben:example.org".into(),
                                listed: String::new(),
                                role: "member".into(),
                                roles: Vec::new(),
                                can,
                                ask: member::questions(can, "Ben"),
                            }
                        },
                        MemberOffers {
                            user_id: "@eve:example.org".into(),
                            listed: String::new(),
                            role: "member".into(),
                            roles: Vec::new(),
                            can: member::Offered {
                                message: true,
                                verify: true,
                                let_back: true,
                                ..member::Offered::default()
                            },
                            ask: BTreeMap::new(),
                        },
                    ],
                    banned: vec![mothrix_core::model::RoomMember {
                        user_id: "@eve:example.org".into(),
                        name: "Eve".into(),
                        banned: true,
                        ..Default::default()
                    }],
                    features: Features::ALL,
                }),
            },
            Event::SignIn(shown(SignIn {
                busy: false,
                lines: vec!["Signing in…".into()],
                error: Some("password sign-in failed".into()),
            })),
            Event::SearchResults {
                asked: 5,
                query: "lunch".into(),
                hits: shown(vec![SearchHit {
                    room: "!a".into(),
                    room_name: "Lunch".into(),
                    event_id: "$1".into(),
                    sender: "Amy".into(),
                    ts_ms: 1_763_500_000_000,
                    text: "lunch at one?".into(),
                }]),
            },
            Event::Reveal {
                event_id: "$1".into(),
            },
            Event::Media {
                asked: 6,
                event_id: "$3".into(),
                path: "/tmp/photo.jpg".into(),
            },
            Event::MediaKept {
                asked: 7,
                event_id: "$4".into(),
                path: "/tmp/a1b2c3-invoice.html".into(),
                name: shown("invoice.html".into()),
            },
            Event::NotSent {
                room: "!a".into(),
                thread: Some("$1".into()),
                text: "written in a thread, @Amy".into(),
                mentions: shown(vec![Member {
                    user_id: "@amy:x".into(),
                    name: "Amy".into(),
                }]),
            },
            Event::NotSent {
                room: "work/!b".into(),
                thread: None,
                text: "written in a room".into(),
                mentions: shown(Vec::new()),
            },
            Event::PollMade {
                asked: 14,
                problem: Some("A poll needs a question and at least two answers.".into()),
            },
            Event::Favourites {
                emoji: view.favourites(),
            },
            Event::Problems {
                problems: shown(view.problems.clone()),
            },
            Event::EditHistory {
                asked: 8,
                event_id: "$1".into(),
                versions: shown(vec![
                    Version {
                        ts_ms: 1_700_000_000_000,
                        body: "helo".into(),
                    },
                    Version {
                        ts_ms: 1_700_000_060_000,
                        body: "hello".into(),
                    },
                ]),
            },
            Event::Formatted {
                asked: 1,
                text: "say **hello**".into(),
                start: 6,
                end: 11,
            },
            Event::Checked {
                asked: 2,
                text: "He go hom".into(),
                marks: shown(vec![
                    Mark {
                        start: 3,
                        end: 5,
                        word: "go".into(),
                        message: Some("Use “goes”.".into()),
                        suggestions: vec!["goes".into()],
                        spelling: false,
                    },
                    Mark {
                        start: 6,
                        end: 9,
                        word: "hom".into(),
                        message: None,
                        suggestions: vec!["home".into(), "hum".into()],
                        spelling: true,
                    },
                ]),
            },
            Event::Pushers {
                asked: 9,
                account: 0,
                pushers: shown(vec![PushTarget {
                    app_id: "de.tmrk.mothrix".into(),
                    pushkey: "a1b2c3".into(),
                    app: "mothrix".into(),
                    device: "iPhone".into(),
                    name: "iPhone".into(),
                    this_device: true,
                }]),
            },
            Event::Mentions {
                asked: 3,
                text: "hi @am".into(),
                cursor: 6,
                start: 3,
                members: shown(vec![Member {
                    user_id: "@amy:example.org".into(),
                    name: "Amy".into(),
                }]),
            },
            Event::ForwardTargets {
                asked: 10,
                query: "".into(),
                rooms: vec!["!a".into(), "work/!b".into()],
            },
            Event::FoundEmoji {
                asked: 11,
                query: "heart red".into(),
                emoji: vec!["❤️".into()],
            },
            Event::FoundRooms {
                asked: 12,
                query: "st".into(),
                rooms: vec!["work/!b".into()],
            },
            Event::Drafts {
                asked: 14,
                drafts: shown(vec![
                    DraftRow {
                        room: "work/!b".into(),
                        thread: None,
                        place: String::new(),
                        account: "Work".into(),
                        room_name: "Standup".into(),
                        is_dm: false,
                        text: "half a thought".into(),
                        shown: true,
                    },
                    DraftRow {
                        room: "work/!b".into(),
                        thread: Some("$root".into()),
                        place: "in a thread".into(),
                        account: "Work".into(),
                        room_name: "Standup".into(),
                        is_dm: false,
                        text: "and\nanother".into(),
                        shown: false,
                    },
                ]),
            },
            Event::OpenPolls {
                asked: 15,
                polls: shown(vec![OpenPoll {
                    room: "work/!b".into(),
                    room_name: "Standup".into(),
                    account: "Work".into(),
                    event_id: "$poll".into(),
                    ts_ms: 1_700_000_000_000,
                    question: "Which day?".into(),
                    answers: vec!["Monday".into(), "Tuesday".into()],
                }]),
                waiting: false,
                scope: mothrix_core::open_polls::SCOPE.into(),
                empty: mothrix_core::open_polls::NONE.into(),
            },
            Event::RemindChoices {
                asked: 16,
                choices: vec![
                    Choice {
                        key: "hour".into(),
                        label: "In an hour".into(),
                        when: "today 15:20".into(),
                        due: 1_797_344_400,
                    },
                    Choice {
                        key: "tomorrow".into(),
                        label: "Tomorrow morning".into(),
                        when: "tomorrow 9:00".into(),
                        due: 1_797_408_000,
                    },
                ],
                today: "2026-12-15".into(),
            },
            Event::RemindAt {
                asked: 18,
                text: shown("24.12. 15:30".to_owned()),
                when: "Thu 24 Dec, 15:30".into(),
                why: String::new(),
            },
            Event::Reminders {
                asked: 17,
                reminders: shown(vec![
                    ReminderRow {
                        room: "old/!q".into(),
                        thread: None,
                        event_id: "$gone".into(),
                        account: String::new(),
                        room_name: String::new(),
                        is_dm: false,
                        place: String::new(),
                        when: "due since yesterday 14:00".into(),
                        due: true,
                        gone: mothrix_core::reminders::NOT_SIGNED_IN.into(),
                        text: String::new(),
                    },
                    ReminderRow {
                        room: "work/!b".into(),
                        thread: Some("$root".into()),
                        event_id: "$later".into(),
                        account: "Work".into(),
                        room_name: "Standup".into(),
                        is_dm: false,
                        place: "in a thread".into(),
                        when: "tomorrow 9:00".into(),
                        due: false,
                        gone: String::new(),
                        text: "bring the slides".into(),
                    },
                ]),
            },
            Event::RemindersDue { due: 1 },
            Event::ReminderAlarms {
                alarms: vec![AlarmShown {
                    room: "work/!b".into(),
                    thread: Some("$root".into()),
                    event_id: "$later".into(),
                    at: 1_797_000_000,
                    title: shown("Reminder: Standup".to_owned()),
                    body: shown("Amy: bring the slides".to_owned()),
                }],
            },
            Event::Changelog {
                asked: 13,
                releases: vec![ChangelogRelease {
                    version: "0.2.0".into(),
                    running: false,
                    lines: vec![
                        ChangelogLine::Heading {
                            runs: rich::runs("Fixed"),
                        },
                        ChangelogLine::Item {
                            depth: 0,
                            runs: rich::runs("**Bold** and `code`"),
                        },
                    ],
                }],
            },
        ]);
        // Every kind of event has to be among them. A new variant does
        // not compile here until it has a number: give it the next one,
        // raise `KINDS`, and add a sample above (and its case in
        // `ui/src/protocol.ts`).
        const KINDS: usize = 43;
        let kind = |event: &Event| match event {
            Event::Accounts { .. } => 0,
            Event::Rooms { .. } => 1,
            Event::Sidebar { .. } => 2,
            Event::Opened { .. } => 3,
            Event::Timeline { .. } => 4,
            Event::Picture { .. } => 5,
            Event::LinkPreview { .. } => 6,
            Event::Typing { .. } => 7,
            Event::Notice { .. } => 8,
            Event::Settings(_) => 9,
            Event::Verify { .. } => 10,
            Event::RecoveryKey { .. } => 11,
            Event::RoomDetails { .. } => 12,
            Event::SignIn(_) => 13,
            Event::SearchResults { .. } => 14,
            Event::Reveal { .. } => 15,
            Event::Media { .. } => 16,
            Event::Favourites { .. } => 17,
            Event::Problems { .. } => 18,
            Event::MediaKept { .. } => 19,
            Event::NotSent { .. } => 20,
            Event::Avatar { .. } => 21,
            Event::Snapshot { .. } => 22,
            Event::Notify { .. } => 23,
            Event::EditHistory { .. } => 24,
            Event::Formatted { .. } => 25,
            Event::Checked { .. } => 26,
            Event::Pushers { .. } => 27,
            Event::Mentions { .. } => 28,
            Event::ForwardTargets { .. } => 29,
            Event::FoundEmoji { .. } => 30,
            Event::FoundRooms { .. } => 31,
            Event::Changelog { .. } => 32,
            Event::NextUnread { .. } => 33,
            Event::Drafts { .. } => 34,
            Event::CatchUp { .. } => 35,
            Event::OpenPolls { .. } => 36,
            Event::RemindChoices { .. } => 37,
            Event::Reminders { .. } => 38,
            Event::RemindersDue { .. } => 39,
            Event::RemindAt { .. } => 40,
            Event::ReminderAlarms { .. } => 41,
            Event::PollMade { .. } => 42,
        };
        let sampled: std::collections::BTreeSet<usize> = events.iter().map(kind).collect();
        assert_eq!(
            sampled,
            (0..KINDS).collect(),
            "a sample of every kind of event"
        );
        let snapshot = events
            .iter()
            .find(|event| matches!(event, Event::Snapshot { .. }))
            .map(|event| serde_json::to_value(event).unwrap())
            .unwrap();
        // The snapshot is a file of its own (`snapshot.json`).
        let events: Vec<serde_json::Value> = events
            .iter()
            .filter(|event| !matches!(event, Event::Snapshot { .. }))
            .map(|event| serde_json::to_value(event).unwrap())
            .collect();
        for event in &events {
            assert!(event["type"].is_string(), "{event}");
        }
        // Written when asked; else what is there has to be what Rust
        // sends now, or the Swift and nsh tests read something else.
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../ios/MothrixTests/Fixtures");
        let pretty = |value: &serde_json::Value| serde_json::to_string_pretty(value).unwrap();
        let files = [
            ("snapshot.json", pretty(&snapshot)),
            ("events.json", pretty(&serde_json::Value::Array(events))),
        ];
        let write = std::env::var_os("MOTHRIX_WRITE_FIXTURES").is_some();
        if write {
            std::fs::create_dir_all(&dir).unwrap();
        }
        for (name, json) in files {
            let path = dir.join(name);
            if write {
                std::fs::write(&path, json).unwrap();
            } else {
                assert!(
                    std::fs::read_to_string(&path).is_ok_and(|there| there == json),
                    "{} is not what Rust sends now: MOTHRIX_WRITE_FIXTURES=1 cargo test -p mothrix-ffi",
                    path.display()
                );
            }
        }
    }

    #[test]
    fn closing_the_room_tells_its_account_and_the_app() {
        let mut view = view();
        view.act(Action::Open {
            room: "work/!b".into(),
        });
        view.take_events();
        assert!(matches!(
            &view.act(Action::Close)[..],
            [Command::To { account: 1, command }] if matches!(**command, Command::Close)
        ));
        assert!(view.take_events().contains(&Event::Opened {
            room: None,
            thread: None,
            pinned: false,
            draft: String::new(),
        }));
        assert!(view.act(Action::Close).is_empty());
    }

    #[test]
    fn a_downloaded_attachment_goes_to_the_app_and_forwarding_needs_an_open_room() {
        let mut view = view();
        assert!(
            act(
                &mut view,
                serde_json::json!({"type": "forward", "event_id": "$1", "room": "!a"})
            )
            .is_empty()
        );
        view.act(Action::Open { room: "!a".into() });
        assert!(matches!(
            &act(
                &mut view,
                serde_json::json!({"type": "forward", "event_id": "$1", "room": "!a"})
            )[..],
            [Command::Forward { .. }]
        ));
        view.take_events();
        view.tell(Update::MediaFile {
            event_id: "$1".into(),
            path: "/tmp/x.jpg".into(),
        });
        assert_eq!(
            view.take_events(),
            [Event::Media {
                asked: 0,
                event_id: "$1".into(),
                path: "/tmp/x.jpg".into()
            }]
        );
        // One of a kind that is not opened: the app is told too (its
        // row would else say "fetching" for ever), and the notice names
        // the file as its sender did.
        view.tell(Update::MediaKept {
            event_id: "$2".into(),
            path: "/tmp/a1b2c3-invoice.html".into(),
            name: "invoice.html".into(),
        });
        let events = view.take_events();
        assert!(
            matches!(
                &events[..],
                [Event::Notice { text }, Event::MediaKept { event_id, name, .. }]
                    if text.starts_with("invoice.html was saved") && event_id == "$2" && *name == "invoice.html"
            ),
            "{events:?}"
        );
    }

    #[test]
    fn a_voice_message_goes_to_the_open_room() {
        let mut view = view();
        let voice = serde_json::json!({"type": "send_voice", "path": "/tmp/v.m4a",
            "duration_ms": 4200, "waveform": [0.1, 0.9]});
        assert!(act(&mut view, voice.clone()).is_empty());
        view.act(Action::Open { room: "!a".into() });
        assert!(matches!(
            &act(&mut view, voice)[..],
            [Command::SendVoice { path, duration_ms: 4200, waveform, .. }]
                if path == "/tmp/v.m4a" && waveform.len() == 2
        ));
    }

    #[test]
    fn the_next_unread_room_is_told_when_it_changes() {
        let mut view = View::new(vec![account("default")], Vec::new(), &Config::default());
        let rooms = |unread: [u64; 3]| {
            Update::Rooms(
                ["!a", "!b", "!c"]
                    .into_iter()
                    .zip(unread)
                    .map(|(id, unread)| RoomEntry {
                        unread,
                        ..room(id, 0)
                    })
                    .collect(),
            )
        };
        let told = |view: &mut View| {
            view.take_events()
                .into_iter()
                .find_map(|event| match event {
                    Event::NextUnread { room } => Some(room.map(|room| room.as_str().to_owned())),
                    _ => None,
                })
        };
        view.tell(rooms([0, 0, 0]));
        // Nothing unread, as at the start: nothing to tell.
        assert_eq!(told(&mut view), None);
        view.tell(rooms([0, 2, 1]));
        assert_eq!(told(&mut view), Some(Some("!b".into())));
        assert_eq!(
            view.snapshot().next_unread.as_ref().map(RoomKey::as_str),
            Some("!b")
        );
        // The same again: not told twice.
        view.tell(rooms([0, 2, 1]));
        assert_eq!(told(&mut view), None);
        // It is opened: the one after it.
        view.act(Action::Open { room: "!b".into() });
        assert_eq!(told(&mut view), Some(Some("!c".into())));
        view.tell(rooms([0, 0, 0]));
        assert_eq!(told(&mut view), Some(None));
        // Not offered (the preference): none is named; offered again, it is.
        view.tell(rooms([0, 0, 3]));
        assert_eq!(told(&mut view), Some(Some("!c".into())));
        let offered = |view: &mut View, value: bool| {
            view.act(Action::SetPref {
                name: "next_unread_button".into(),
                value: serde_json::json!(value),
            });
        };
        offered(&mut view, false);
        assert_eq!(told(&mut view), Some(None));
        assert_eq!(view.snapshot().next_unread, None);
        offered(&mut view, true);
        assert_eq!(told(&mut view), Some(Some("!c".into())));
    }

    #[test]
    fn a_pass_through_a_sections_unread_chats_is_told_step_by_step() {
        let mut view = View::new(
            vec![account("default"), account("work")],
            Vec::new(),
            &Config::default(),
        );
        let rooms = |unread: [u64; 4]| {
            Update::Rooms(
                [("!a", 0), ("!b", 0), ("!c", 0), ("work/!w", 1)]
                    .into_iter()
                    .zip(unread)
                    .map(|((id, account), unread)| RoomEntry {
                        unread,
                        ..room(id, account)
                    })
                    .collect(),
            )
        };
        view.tell(rooms([1, 1, 1, 1]));
        for id in ["!a", "!b", "!c"] {
            act(
                &mut view,
                serde_json::json!({"type": "move_to_section", "room": id, "section": "School"}),
            );
        }
        // The section's header and each account's line say that a pass
        // begins there; a room's line does not.
        let offered: Vec<String> = view
            .state
            .sidebar("")
            .lines()
            .into_iter()
            .filter(|line| line.catch_up)
            .map(|line| line.label)
            .collect();
        assert_eq!(offered, ["default", "School", "work"]);
        view.take_events();

        let told = |view: &mut View| -> Vec<Option<Progress>> {
            view.take_events()
                .into_iter()
                .filter_map(|event| match event {
                    Event::CatchUp { pass } => Some((*pass).clone()),
                    _ => None,
                })
                .collect()
        };
        let noticed = |view: &mut View| -> Vec<String> {
            view.take_events()
                .into_iter()
                .filter_map(|event| match event {
                    Event::Notice { text } => Some(text.to_string()),
                    _ => None,
                })
                .collect()
        };
        let step = |view: &mut View, step: &str| {
            act(
                view,
                serde_json::json!({"type": "catch_up_step", "step": step}),
            )
        };
        // No pass: a step is nothing, and nothing is said.
        assert!(step(&mut view, "next").is_empty());
        assert!(view.take_events().is_empty());

        let commands = act(
            &mut view,
            serde_json::json!({"type": "catch_up", "section": "School"}),
        );
        assert!(
            matches!(&commands[..], [Command::Open(room)] if *room == "!a"),
            "{commands:?}"
        );
        let pass = told(&mut view).pop().flatten().expect("the pass is told");
        assert!(pass.running);
        assert_eq!(
            (pass.line.as_str(), pass.next.as_ref().map(RoomKey::as_str)),
            ("School: 1 of 3", Some("!b"))
        );
        assert_eq!(view.snapshot().catch_up.as_ref(), Some(&pass));
        // Read, and something new there at once; the other account's
        // chat is unread all along. The next chat is skipped: not opened.
        view.tell(rooms([4, 1, 1, 1]));
        assert!(step(&mut view, "skip").is_empty());
        assert_eq!(
            view.state.open_room.as_ref().map(RoomKey::as_str),
            Some("!a")
        );
        let pass = told(&mut view).pop().flatten().expect("told again");
        assert_eq!(
            (pass.line.as_str(), pass.next.as_ref().map(RoomKey::as_str)),
            ("School: 2 of 3", Some("!c"))
        );
        // On: the last one, and then the end, with the second pass offered.
        let commands = step(&mut view, "next");
        assert!(
            matches!(&commands[..], [Command::Open(room)] if *room == "!c"),
            "{commands:?}"
        );
        view.tell(rooms([4, 1, 0, 1]));
        assert_eq!(
            told(&mut view).pop().flatten().map(|pass| pass.line),
            Some("School: 3 of 3".into())
        );
        assert!(step(&mut view, "next").is_empty());
        let events = view.take_events();
        assert!(
            events.iter().any(|event| matches!(
                event,
                Event::Notice { text } if text.as_str()
                    == "Caught up with School: 3 chats (2 opened, 1 skipped). 1 more has something new."
            )),
            "{events:?}"
        );
        let offer = events.iter().find_map(|event| match event {
            Event::CatchUp { pass } => (**pass).clone(),
            _ => None,
        });
        let offer = offer.expect("the second pass is offered");
        assert!(!offer.running);
        assert_eq!(
            (offer.again, offer.line.as_str()),
            (1, "School: 1 more has something new")
        );
        // Taken: the busy room alone, the skipped one left out.
        let commands = step(&mut view, "again");
        assert!(
            matches!(&commands[..], [Command::Open(room)] if *room == "!a"),
            "{commands:?}"
        );
        assert_eq!(
            told(&mut view).pop().flatten().map(|pass| pass.line),
            Some("School: 1 of 1".into())
        );
        // Given up: said, and told as gone.
        assert!(step(&mut view, "stop").is_empty());
        let events = view.take_events();
        assert!(events.contains(&Event::CatchUp { pass: shown(None) }));
        assert!(events.iter().any(|event| matches!(
            event,
            Event::Notice { text } if text.as_str() == "Stopped catching up with School at 1 of 1."
        )));

        // Without a pass, the key for the next unread chat goes by the
        // list as it is: to the skipped chat, the first one unread.
        let commands = act(&mut view, serde_json::json!({"type": "open_next_unread"}));
        assert!(
            matches!(&commands[..], [Command::Open(room)] if *room == "!b"),
            "{commands:?}"
        );
        // An account, by its place in the list; one with nothing unread
        // says so, and a section that is no more too.
        view.tell(rooms([0, 0, 0, 1]));
        view.take_events();
        let commands = act(
            &mut view,
            serde_json::json!({"type": "catch_up", "account": 1}),
        );
        assert!(
            matches!(&commands[..], [Command::Open(room)] if *room == "work/!w"),
            "{commands:?}"
        );
        assert_eq!(
            told(&mut view).pop().flatten().map(|pass| pass.line),
            Some("work: 1 of 1".into())
        );
        act(
            &mut view,
            serde_json::json!({"type": "catch_up", "account": 0}),
        );
        assert_eq!(noticed(&mut view), ["Nothing unread in default."]);
        act(
            &mut view,
            serde_json::json!({"type": "catch_up", "section": "Gone"}),
        );
        assert_eq!(noticed(&mut view), ["That is no longer in the list."]);
    }

    #[test]
    fn a_pass_is_told_without_what_would_be_obeyed() {
        let mut view = View::new(vec![account("default")], Vec::new(), &Config::default());
        view.state.accounts[0].label = HOSTILE.into();
        view.tell(Update::Rooms(
            ["!a", "!b"]
                .map(|id| RoomEntry {
                    unread: 1,
                    name: HOSTILE.into(),
                    ..room(id, 0)
                })
                .into(),
        ));
        view.act(Action::CatchUp {
            account: Some(0),
            section: None,
        });
        view.act(Action::CatchUpStep {
            step: PassStep::Skip,
        });
        let mut events = view.take_events();
        events.push(Event::Snapshot {
            snapshot: Box::new(view.snapshot()),
        });
        let mut told = 0;
        for event in &events {
            let json = serde_json::to_value(event).unwrap();
            assert_eq!(obeyed_in(&json), None, "{json}");
            told += usize::from(matches!(event, Event::CatchUp { pass } if pass.is_some()));
        }
        assert_eq!(told, 1, "{events:?}");
    }

    #[test]
    fn marking_read_and_revealing_go_to_the_backend() {
        let mut view = view();
        assert!(matches!(
            &act(&mut view, serde_json::json!({"type": "mark_unread", "room": "work/!b"}))[..],
            [Command::MarkUnread { room: key }] if key == "work/!b"
        ));
        assert!(matches!(
            &act(&mut view, serde_json::json!({"type": "mark_read", "room": "work/!b"}))[..],
            [Command::MarkRead { room: key }] if key == "work/!b"
        ));
        assert!(
            act(
                &mut view,
                serde_json::json!({"type": "reveal", "event_id": "$1"})
            )
            .is_empty()
        );
        view.act(Action::Open { room: "!a".into() });
        assert!(matches!(
            &act(&mut view, serde_json::json!({"type": "reveal", "event_id": "$1"}))[..],
            [Command::Reveal { event_id, .. }] if event_id == "$1"
        ));
    }

    #[test]
    fn a_push_token_becomes_a_pusher_of_the_account_named() {
        let mut view = view();
        let commands = act(
            &mut view,
            serde_json::json!({
                "type": "register_push", "account": 1, "token": "ab12",
                "app_id": "de.tmrk.mothrix.dev", "gateway": "https://push.tmrk.de/_matrix/push/v1/notify",
                "device": "iPhone", "lang": "de",
            }),
        );
        let [
            Command::To {
                account: 1,
                command,
            },
        ] = &commands[..]
        else {
            panic!("{commands:?}");
        };
        let Command::SetPusher(target) = &**command else {
            panic!("{command:?}");
        };
        assert_eq!(target.pushkey, "ab12");
        assert_eq!(target.profile, view.state.accounts[1].profile);
        assert_eq!(target.app_id, "de.tmrk.mothrix.dev");
    }

    #[test]
    fn closing_a_running_verification_cancels_it() {
        let mut view = view();
        view.tell(Update::Verify(Some(VerifyState::Emojis(Vec::new()))));
        assert!(matches!(
            &view.act(Action::VerifyClose)[..],
            [Command::Verify(VerifyInput::Cancel)]
        ));
        view.tell(Update::Verify(Some(VerifyState::Done)));
        assert!(view.act(Action::VerifyClose).is_empty());
        assert!(
            view.take_events()
                .contains(&Event::Verify { state: shown(None) })
        );
        assert!(matches!(
            &act(
                &mut view,
                serde_json::json!({"type": "verify_answer", "answer": "confirm"})
            )[..],
            [Command::Verify(VerifyInput::Confirm)]
        ));
    }

    #[test]
    fn the_room_list_follows_the_config() {
        let config: Config = toml::from_str(
            r#"
            mixed_list = true
            account = "work"
            folded = ["work:Family"]
            [account_names]
            work = "Job"
            [[sections]]
            name = "Family"
            rooms = ["work/!b"]
            "#,
        )
        .unwrap();
        let view = view_with(&config);
        assert_eq!(view.state.accounts[1].label, "Job");
        let lines = view.snapshot().lines;
        // Only the work account, its own section folded.
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].label, "Family");
        assert!(lines[0].folded);
        assert_eq!(lines[0].target, Target::Fold("work:Family".into()));
    }

    #[test]
    fn an_account_is_renamed_saved_and_told() {
        let mut view = view();
        view.take_events();
        act(
            &mut view,
            serde_json::json!({"type": "rename_account", "account": 1, "name": " Job "}),
        );
        assert_eq!(view.state.accounts[1].label, "Job");
        assert_eq!(view.take_effects(), [Effect::SaveConfig]);
        assert!(view.take_events().iter().any(|event| matches!(
            event,
            Event::Accounts { accounts } if accounts[1].label == "Job"
        )));
        assert_eq!(view.shown().accounts[1].label, "Job");
        // Nothing typed: the profile's name again.
        act(
            &mut view,
            serde_json::json!({"type": "rename_account", "account": 1, "name": ""}),
        );
        assert_eq!(view.state.accounts[1].label, "work");
    }

    #[test]
    fn folding_and_sections_are_saved_and_redrawn() {
        let mut view = view();
        view.act(Action::ShowAccount { account: Some(0) });
        view.take_events();
        view.act(Action::MoveToSection {
            room: "!a".into(),
            section: Some("Family".into()),
        });
        assert!(view.take_effects().contains(&Effect::SaveConfig));
        let events = view.take_events();
        // The mixed list came on, for the section to show.
        assert!(events.iter().any(|event| matches!(
            event,
            Event::Settings(settings) if settings.prefs.mixed_list
                && settings.section_rows.iter().map(|row| row.name.as_str()).eq(["Family"])
        )));
        assert!(events.iter().any(|event| matches!(
            event,
            Event::Sidebar { lines } if lines[0].row == Row::Header { title: "Family".into() }
        )));
        view.act(Action::Fold {
            key: "Family".into(),
        });
        assert_eq!(view.take_effects(), [Effect::SaveConfig]);
        assert!(view.shown().folded.contains("Family"));
        // Out of it again: the emptied section goes.
        view.act(Action::MoveToSection {
            room: "!a".into(),
            section: None,
        });
        assert!(view.shown().sections.is_empty());
        // A name that cannot be is refused.
        view.act(Action::MoveToSection {
            room: "!a".into(),
            section: Some("Pinned".into()),
        });
        assert!(view.shown().sections.is_empty());
        assert!(
            view.take_events()
                .iter()
                .any(|event| matches!(event, Event::Notice { .. }))
        );
    }

    #[test]
    fn new_messages_notify_unless_their_room_is_in_view() {
        let mut view = view();
        view.state.started = Instant::now() - NOTIFICATION_WARMUP;
        // Told at once, not waiting for the message's words.
        view.state.prefs.notification_text = false;
        view.act(Action::Open { room: "!a".into() });
        view.take_effects();
        let mut rooms = vec![room("!a", 0), room("work/!b", 1)];
        rooms[0].unread = 1;
        rooms[1].unread = 1;
        rooms[1].name = "Standup".into();
        view.tell(Update::Rooms(rooms.clone()));
        let notified: Vec<Effect> = view
            .take_effects()
            .into_iter()
            .filter(|effect| matches!(effect, Effect::Notify { .. }))
            .collect();
        assert_eq!(
            notified,
            [Effect::Notify {
                room: "work/!b".into(),
                title: "Standup".into(),
                body: mothrix_core::client_state::NEW_MESSAGE.into(),
            }]
        );
        // With the app in the background, the open room counts too.
        view.focus(false);
        rooms[0].unread = 2;
        view.tell(Update::Rooms(rooms));
        assert!(view.take_effects().contains(&Effect::Notify {
            room: "!a".into(),
            title: "!a".into(),
            body: mothrix_core::client_state::NEW_MESSAGE.into(),
        }));
    }

    #[test]
    fn a_notification_s_event_names_its_kind_first() {
        // The desktop engine tells it from the other events by how it
        // begins, without reading them (`lines::notification`).
        let event = Event::Notify {
            room: "work/!b".into(),
            title: shown("Standup".into()),
            body: shown("Amy: Lunch?".into()),
        };
        assert_eq!(
            serde_json::to_string(&event).unwrap(),
            r#"{"type":"notify","room":"work/!b","title":"Standup","body":"Amy: Lunch?"}"#
        );
    }

    #[test]
    fn nothing_notifies_while_the_counts_catch_up_or_when_switched_off() {
        let mut view = view();
        let mut rooms = vec![room("!a", 0)];
        rooms[0].unread = 5;
        view.tell(Update::Rooms(rooms.clone()));
        assert!(
            !view
                .take_effects()
                .iter()
                .any(|e| matches!(e, Effect::Notify { .. }))
        );
        view.state.started = Instant::now() - NOTIFICATION_WARMUP;
        view.state.prefs.notifications = false;
        rooms[0].unread = 6;
        view.tell(Update::Rooms(rooms));
        assert!(
            !view
                .take_effects()
                .iter()
                .any(|e| matches!(e, Effect::Notify { .. }))
        );
    }

    #[test]
    fn pictures_arrive_as_data_addresses_unless_switched_off() {
        let mut view = view();
        let preview = Preview {
            png: vec![1, 2, 3],
            ..Preview::default()
        };
        view.tell(Update::Preview {
            event_id: "$1".into(),
            preview: preview.clone(),
        });
        assert_eq!(
            view.snapshot().pictures.get("$1").map(String::as_str),
            Some("data:image/png;base64,AQID")
        );
        view.act(Action::SetPref {
            name: "images".into(),
            value: "off".into(),
        });
        view.tell(Update::Preview {
            event_id: "$2".into(),
            preview,
        });
        assert!(view.snapshot().pictures.is_empty());
    }

    #[test]
    fn the_room_list_asks_for_each_rooms_picture_once_and_again_when_it_changes() {
        let mut view = view();
        let pictured = |id: &str, account, url: &str| RoomEntry {
            avatar: Some(url.into()),
            ..room(id, account)
        };
        let asked = |view: &mut View| -> Vec<RoomKey> {
            view.take_commands()
                .into_iter()
                .filter_map(|command| match command {
                    Command::RoomAvatar { room } => Some(room),
                    _ => None,
                })
                .collect()
        };
        view.tell(Update::Rooms(vec![
            pictured("!a", 0, "mxc://x/1"),
            room("work/!b", 1),
        ]));
        assert_eq!(asked(&mut view), ["!a"]);
        // The same list again asks for nothing; a new picture is asked for.
        view.tell(Update::Rooms(vec![
            pictured("!a", 0, "mxc://x/1"),
            room("work/!b", 1),
        ]));
        assert!(asked(&mut view).is_empty());
        view.tell(Update::Rooms(vec![
            pictured("!a", 0, "mxc://x/2"),
            room("work/!b", 1),
        ]));
        assert_eq!(asked(&mut view), ["!a"]);
        view.take_events();

        // The answer for the old picture came late: it is not shown.
        let answer = |url: &str| Update::RoomAvatar {
            room: "!a".into(),
            url: url.into(),
            png: vec![1, 2, 3],
        };
        view.tell(answer("mxc://x/1"));
        assert!(view.snapshot().avatars.is_empty());
        view.tell(answer("mxc://x/2"));
        assert_eq!(
            view.snapshot().avatars.get("!a").map(String::as_str),
            Some("data:image/png;base64,AQID")
        );
        assert!(view.take_events().iter().any(|event| matches!(
            event,
            Event::Avatar { room, .. } if room == "!a"
        )));

        // With initials (or none), nothing is asked; back to pictures, the
        // ones not asked for yet are.
        let avatars = |mode: &str| Action::SetPref {
            name: "avatars".into(),
            value: mode.into(),
        };
        assert!(view.act(avatars("initials")).is_empty());
        view.tell(Update::Rooms(vec![
            pictured("!a", 0, "mxc://x/2"),
            pictured("work/!b", 1, "mxc://y/1"),
        ]));
        assert!(asked(&mut view).is_empty());
        let commands = view.act(avatars("pictures"));
        assert!(matches!(
            commands.as_slice(),
            [Command::RoomAvatar { room: key }] if key == "work/!b"
        ));
    }

    #[test]
    fn a_picture_that_did_not_come_is_asked_for_again_later() {
        let mut view = view();
        let me = view.state.accounts[0].user_id.clone();
        let asked = |view: &mut View| -> (usize, usize) {
            let commands = view.take_commands();
            let count = |of: fn(&Command) -> bool| commands.iter().filter(|c| of(c)).count();
            (
                count(|c| matches!(c, Command::RoomAvatar { .. })),
                count(|c| matches!(c, Command::OwnAvatar)),
            )
        };
        let rooms = || {
            Update::Rooms(vec![RoomEntry {
                avatar: Some("mxc://x/1".into()),
                ..room("!a", 0)
            }])
        };
        view.tell(rooms());
        assert_eq!(asked(&mut view), (1, 1));
        assert_eq!(view.avatars_wait(), None);
        view.tell(Update::RoomAvatarMissed { room: "!a".into() });
        view.tell(Update::OwnAvatarMissed {
            user_id: me.clone(),
        });
        // Not at once, also when the list is told again.
        view.tell(rooms());
        view.retry_avatars();
        assert_eq!(asked(&mut view), (0, 0));
        let wait = view.avatars_wait().expect("a time to ask again");
        assert!(wait.as_secs() >= 25 && wait.as_secs() <= 30, "{wait:?}");
        // The time has come: once each, and then nothing to wait for.
        for (_, at) in view.avatars_missed.values_mut() {
            *at = Some(std::time::Instant::now());
        }
        view.retry_avatars();
        assert_eq!(asked(&mut view), (1, 1));
        assert_eq!(view.avatars_wait(), None);
        // Missed again: a longer wait. It came: none.
        view.tell(Update::RoomAvatarMissed { room: "!a".into() });
        assert!(view.avatars_wait().is_some_and(|wait| wait.as_secs() > 30));
        view.tell(Update::RoomAvatar {
            room: "!a".into(),
            url: "mxc://x/1".into(),
            png: vec![1],
        });
        assert_eq!(view.avatars_wait(), None);
    }

    #[test]
    fn own_pictures_are_asked_once_per_account_and_set_for_the_account_or_room() {
        let mut view = view();
        let own_asked = |view: &mut View| {
            view.take_commands()
                .iter()
                .filter(|command| matches!(command, Command::OwnAvatar))
                .count()
        };
        view.tell(Update::Rooms(vec![room("!a", 0)]));
        assert_eq!(own_asked(&mut view), 1);
        view.tell(Update::Rooms(vec![room("!a", 0), room("!b", 0)]));
        assert_eq!(own_asked(&mut view), 0);

        // The answer is kept under the user id; none takes it away.
        let me = view.state.accounts[0].user_id.clone();
        view.take_events();
        view.tell(Update::OwnAvatar {
            user_id: me.clone(),
            png: vec![1, 2, 3],
        });
        assert!(view.snapshot().avatars.contains_key(&me));
        view.tell(Update::OwnAvatar {
            user_id: me.clone(),
            png: Vec::new(),
        });
        assert!(!view.snapshot().avatars.contains_key(&me));
        assert!(matches!(
            view.take_events().as_slice(),
            [Event::Avatar { url: a, .. }, Event::Avatar { url: b, .. }]
                if a.starts_with("data:image/png") && b.is_empty()
        ));

        // A JPEG for the account, a PNG for a room; anything else is refused.
        let jpeg = base64::engine::general_purpose::STANDARD.encode([0xff, 0xd8, 0xff, 0xe0]);
        assert!(matches!(
            act(&mut view, serde_json::json!({"type": "set_avatar", "account": 0, "data": jpeg})).as_slice(),
            [Command::To { account: 0, command }]
                if matches!(&**command, Command::SetOwnAvatar { mime, .. } if mime == "image/jpeg")
        ));
        let png = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\n....");
        assert!(matches!(
            act(&mut view, serde_json::json!({"type": "set_avatar", "room": "!a", "data": png})).as_slice(),
            [Command::SetRoomAvatar { room: key, mime, .. }] if key == "!a" && mime == "image/png"
        ));
        let text = base64::engine::general_purpose::STANDARD.encode(b"hello");
        assert!(
            act(
                &mut view,
                serde_json::json!({"type": "set_avatar", "data": text})
            )
            .is_empty()
        );
    }

    #[test]
    fn the_desktop_sends_a_file_and_sets_a_picture_by_path() {
        let mut view = view();
        // No room open: nothing is sent.
        assert!(
            act(
                &mut view,
                serde_json::json!({"type": "upload_path", "path": "/tmp/a.pdf"})
            )
            .is_empty()
        );
        view.tell(Update::Rooms(vec![room("!a", 0)]));
        act(&mut view, serde_json::json!({"type": "open", "room": "!a"}));
        assert!(matches!(
            act(&mut view, serde_json::json!({"type": "upload_path", "path": "/tmp/a.pdf", "caption": "the plan"})).as_slice(),
            [Command::SendFile { into, path, caption: Some(caption) }]
                if into.room == "!a" && path == "/tmp/a.pdf" && caption == "the plan"
        ));

        let dir = std::env::temp_dir().join(format!("mothrix-view-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("me.png");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n....").unwrap();
        assert!(matches!(
            act(&mut view, serde_json::json!({"type": "set_avatar", "account": 0, "path": png})).as_slice(),
            [Command::To { account: 0, command }]
                if matches!(&**command, Command::SetOwnAvatar { mime, .. } if mime == "image/png")
        ));
        let text = dir.join("me.txt");
        std::fs::write(&text, b"hello").unwrap();
        assert!(
            act(
                &mut view,
                serde_json::json!({"type": "set_avatar", "path": text})
            )
            .is_empty()
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_room_joined_opens_once_it_is_listed() {
        let mut view = view();
        // (The accounts' own pictures are asked for alongside.)
        let taken = |view: &mut View| -> Vec<Command> {
            let mut commands = view.take_commands();
            commands.retain(|command| !matches!(command, Command::OwnAvatar));
            commands
        };
        view.tell(Update::GoTo("!new".into()));
        assert!(taken(&mut view).is_empty());
        view.tell(Update::Rooms(vec![room("!a", 0), room("!new", 0)]));
        assert!(matches!(&taken(&mut view)[..], [Command::Open(id)] if id == "!new"));
    }

    #[test]
    fn signing_in_names_a_free_profile_and_adds_the_account() {
        let mut view = view();
        act(
            &mut view,
            serde_json::json!({"type": "sign_in", "server": "@amy:work.example",
                "user": "", "password": "pw", "name": ""}),
        );
        assert_eq!(
            view.take_effects(),
            [Effect::SignIn(accounts::SignIn {
                profile: "work2".into(),
                label: String::new(),
                server: "@amy:work.example".into(),
                user: "@amy:work.example".into(),
                password: "pw".into(),
            })]
        );
        assert!(view.snapshot().sign_in.busy);
        view.sign_in_done(Ok(account("work2")));
        assert_eq!(view.state.accounts.len(), 3);
        assert_eq!(view.take_effects(), [Effect::SaveConfig]);
        // A name typed that is taken is not used.
        view.act(Action::SignIn {
            server: "matrix.org".into(),
            user: "amy".into(),
            password: "pw".into(),
            name: "work".into(),
        });
        assert!(view.snapshot().sign_in.error.is_some());
        assert!(view.take_effects().is_empty());
    }

    #[test]
    fn a_signed_out_account_takes_its_rooms_along() {
        let mut view = view();
        view.act(Action::Open {
            room: "work/!b".into(),
        });
        view.act(Action::ShowAccount { account: Some(1) });
        let closed = view.state.forget_account(1);
        assert!(closed);
        view.account_gone(closed);
        assert_eq!(view.state.accounts.len(), 1);
        assert_eq!(view.state.rooms, [room("!a", 0)]);
        assert_eq!(view.snapshot().open_room, None);
        assert_eq!(view.state.account_filter, None);
        // The last one can go too: the app then asks to sign in.
        view.state.forget_account(0);
        assert!(view.state.accounts.is_empty() && view.state.rooms.is_empty());
    }

    #[test]
    fn links_are_looked_up_once_and_only_when_wanted() {
        let mut view = view();
        let url = || Action::PreviewLink {
            url: "https://x.example".into(),
        };
        assert!(view.act(url()).is_empty());
        view.state.prefs.link_previews = true;
        // No room is open: there is no one to ask.
        assert!(view.act(url()).is_empty());
        view.act(Action::Open { room: "!a".into() });
        assert!(matches!(
            &view.act(url())[..],
            [Command::PreviewLink { room: key, .. }] if key == "!a"
        ));
        assert!(view.act(url()).is_empty());
        // The app saw the link in one room, and another is open here by
        // now: not asked, not of the other room's account, and no word.
        view.act(Action::Open {
            room: "work/!b".into(),
        });
        view.take_events();
        assert!(view.act_in(url(), &place("!a", None)).is_empty());
        assert!(view.take_events().is_empty());
        // In the room shown it is asked anew (also from a thread of it):
        // what was asked about is each room's own.
        assert!(matches!(
            &view.act_in(url(), &place("work/!b", Some("$root")))[..],
            [Command::PreviewLink { room: key, .. }] if key == "work/!b"
        ));
    }

    #[test]
    fn own_sections_are_renamed_moved_and_removed_with_their_subsections() {
        let config: Config = toml::from_str(
            r#"
            [[sections]]
            name = "School"
            rooms = ["!a"]
            [[sections]]
            name = "School/Maths"
            rooms = ["!m"]
            [[sections]]
            name = "Family"
            rooms = ["!f"]
            "#,
        )
        .unwrap();
        let mut view = view_with(&config);
        let names = |view: &View| -> Vec<String> {
            view.settings()
                .section_rows
                .into_iter()
                .map(|row| row.name)
                .collect()
        };
        view.act(Action::Fold {
            key: "School/Maths".into(),
        });
        view.act(Action::RenameSection {
            from: "School".into(),
            to: "Uni".into(),
        });
        assert_eq!(names(&view), ["Uni", "Uni/Maths", "Family"]);
        assert!(view.shown().folded.contains("Uni/Maths"));
        // Taken, regardless of case.
        view.act(Action::RenameSection {
            from: "Uni".into(),
            to: "family".into(),
        });
        assert_eq!(names(&view), ["Uni", "Uni/Maths", "Family"]);
        // Among its siblings: subsections travel with their parent.
        view.act(Action::MoveSection {
            name: "Family".into(),
            down: false,
        });
        assert_eq!(names(&view), ["Family", "Uni", "Uni/Maths"]);
        view.act(Action::RemoveSection { name: "Uni".into() });
        assert_eq!(names(&view), ["Family"]);
        assert!(view.shown().folded.is_empty());
        assert!(view.take_effects().contains(&Effect::SaveConfig));
    }

    #[test]
    fn the_screens_get_their_preferences_and_sections_as_rows() {
        let config: Config = toml::from_str(
            r#"
            unread_sections = ["School"]
            [[sections]]
            name = "School"
            rooms = ["!a"]
            [[sections]]
            name = "School/Maths"
            rooms = ["!m"]
            "#,
        )
        .unwrap();
        let mut view = view_with(&config);
        let keys = |view: &View| -> Vec<&'static str> {
            view.settings().rows.iter().map(|row| row.key).collect()
        };
        // The iPhone's: no updates (the App Store's), its pictures beside
        // a chat; the desktop's: updates.
        assert!(keys(&view).contains(&"avatars") && !keys(&view).contains(&"updates"));
        view.on_desktop();
        assert!(keys(&view).contains(&"updates"));
        let json = serde_json::to_value(view.settings()).unwrap();
        let receipts = json["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["key"] == "read_receipts")
            .unwrap();
        assert_eq!(receipts["kind"], "choice");
        assert_eq!(receipts["value"], "names");
        // A choice of the row goes back as it is, to set_pref.
        act(
            &mut view,
            serde_json::json!({"type": "set_pref", "name": "read_receipts", "value": "count"}),
        );
        let prefs = &view.settings().prefs;
        assert!(prefs.read_receipts && prefs.read_receipts_count);
        // The subsection is in the unread view with its parent, and
        // moves neither up nor down.
        let maths = &view.settings().section_rows[1];
        assert_eq!(maths.name, "School/Maths");
        assert_eq!(maths.unread, mothrix_core::sections::Unread::Inherited);
        assert!(!maths.up && !maths.down);
    }

    #[test]
    fn messages_say_whether_they_go_on_and_join_lines_go_when_not_wanted() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        let by = |kind: ItemKind, body: &str| Item {
            sender_id: "@amy:x.test".into(),
            kind,
            ..item(body)
        };
        view.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![
                by(ItemKind::Text, "one"),
                by(ItemKind::State, "Ben joined"),
                by(ItemKind::Text, "two"),
            ],
        });
        let shown = |view: &View| -> Vec<(String, bool)> {
            view.snapshot()
                .items
                .into_iter()
                .map(|message| (message.item.body.clone(), message.continues))
                .collect()
        };
        let said = |body: &str, continues| (body.to_owned(), continues);
        assert_eq!(
            shown(&view),
            [
                said("one", false),
                said("Ben joined", false),
                said("two", false)
            ]
        );
        // Without join and leave lines the second message goes on under
        // the first, and the screens are told the conversation again.
        view.take_events();
        view.act(Action::SetPref {
            name: "room_events".into(),
            value: false.into(),
        });
        assert_eq!(shown(&view), [said("one", false), said("two", true)]);
        // The "new" line goes when only a join line is below it.
        let marker = Message::of(
            &[
                by(ItemKind::Text, "one"),
                by(ItemKind::ReadMarker, ""),
                by(ItemKind::State, "Ben joined"),
            ],
            message::Shown::Room,
            Features::ALL,
            &Prefs {
                room_events: false,
                ..Prefs::default()
            },
            &theme::default_palette(),
        );
        assert_eq!(marker.len(), 1);
        assert!(
            view.take_events()
                .iter()
                .any(|event| matches!(event, Event::Timeline { items, .. } if items.len() == 2))
        );
    }

    #[test]
    fn read_receipts_threads_and_link_previews_come_said_as_the_preferences_want() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.state.prefs.link_previews = true;
        view.state.prefs.read_receipts = true;
        view.state.prefs.read_receipts_count = false;
        let readers = ["Amy", "Ben", "Cleo", "Dan"].map(String::from).to_vec();
        view.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![Item {
                event_id: "$1".into(),
                kind: ItemKind::Text,
                read_by: readers,
                thread: Some((2, Some(("Ben".into(), "me too".into())))),
                ..item("see https://x.example")
            }],
        });
        let first = |view: &View| view.snapshot().items.remove(0);
        let message = first(&view);
        assert_eq!(
            message.read_by_line.as_deref(),
            Some("✓ read by Amy, Ben, Cleo +1")
        );
        assert_eq!(
            *message.thread_line,
            Some(("2 replies".to_owned(), "Ben: me too".to_owned()))
        );
        assert_eq!(message.preview_link.as_deref(), Some("https://x.example"));
        // Each switch tells the conversation again, as it is now said.
        let set = |view: &mut View, name: &str, value: bool| {
            view.take_events();
            view.act(Action::SetPref {
                name: name.into(),
                value: value.into(),
            });
            view.take_events()
                .into_iter()
                .any(|event| matches!(event, Event::Timeline { .. }))
        };
        assert!(set(&mut view, "read_receipts_count", true));
        assert_eq!(
            first(&view).read_by_line.as_deref(),
            Some("✓ read by 4 people")
        );
        assert!(set(&mut view, "read_receipts", false));
        assert_eq!(*first(&view).read_by_line, None);
        assert!(set(&mut view, "link_previews", false));
        assert_eq!(first(&view).preview_link, None);
        // A switch that changes nothing of it does not.
        assert!(!set(&mut view, "typing_notices", false));
    }

    #[test]
    fn one_preference_changes_and_the_others_stay() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        let set = |view: &mut View, name: &str, value: serde_json::Value| {
            view.act(Action::SetPref {
                name: name.into(),
                value,
            })
        };
        // Two switches one after the other: neither undoes the other.
        set(&mut view, "read_receipts", false.into());
        set(&mut view, "sort", "name".into());
        let prefs = view.settings().prefs;
        assert!(!prefs.read_receipts);
        assert_eq!(prefs.sort, mothrix_core::prefs::SortMode::Name);
        assert!(view.take_effects().contains(&Effect::SaveConfig));

        // Typing notices off with a room open: the room is told.
        let commands = set(&mut view, "typing_notices", false.into());
        assert!(matches!(commands.as_slice(), [Command::Typing(false)]));

        // What is no setting, or no value for one, changes nothing and
        // is said.
        view.take_events();
        set(&mut view, "no_such", true.into());
        set(&mut view, "sort", "upside down".into());
        set(&mut view, "notifications", "yes".into());
        assert_eq!(
            view.settings().prefs,
            Prefs {
                typing_notices: false,
                ..prefs
            }
        );
        let notices = view
            .take_events()
            .into_iter()
            .filter(|event| matches!(event, Event::Notice { .. }))
            .count();
        assert_eq!(notices, 3);
    }

    #[test]
    fn the_room_list_goes_by_the_rules_the_terminal_has() {
        let mut view = view();
        view.tell(Update::Rooms(vec![
            RoomEntry {
                unread: 1,
                ..room("!a", 0)
            },
            room("!b", 0),
        ]));
        for id in ["!a", "!b"] {
            view.act(Action::MoveToSection {
                room: id.into(),
                section: Some("Team".into()),
            });
        }
        let team = |view: &View| view.shown().sections[0].rooms.clone();
        let fold = |view: &View| match &view.lines()[0].target {
            mothrix_core::sidebar::Target::Fold(key) => key.clone(),
            other => panic!("a header comes first, not {other:?}"),
        };

        // A room moves once the order is the user's own, which a setting
        // (or the first move) turns on.
        let down = |view: &mut View| {
            view.act(Action::MoveInSection {
                room: "!a".into(),
                down: true,
            });
        };
        down(&mut view);
        assert_eq!(view.shown().prefs.sort, mothrix_core::prefs::SortMode::Own);
        assert_eq!(team(&view), ["!a", "!b"]);
        down(&mut view);
        assert_eq!(team(&view), ["!b", "!a"]);
        assert!(view.lines().iter().any(|line| line.own));

        // A pin shows before the server answers.
        let commands = view.act(Action::Favourite {
            room: "!b".into(),
            value: true,
        });
        assert_eq!(commands.len(), 1);
        assert!(
            view.state
                .rooms
                .iter()
                .any(|room| room.id == "!b" && room.favourite)
        );

        // The unread view folds only what it keeps (here nothing: not
        // even the pinned rooms), is kept with the config, and its lines
        // say that they neither fold nor move.
        view.state.prefs.unread_pinned = false;
        view.take_effects();
        act(
            &mut view,
            serde_json::json!({"type": "unread_only", "value": true}),
        );
        assert!(view.shown().unread_only);
        assert!(view.take_effects().contains(&Effect::SaveConfig));
        let key = fold(&view);
        view.act(Action::Fold { key });
        assert!(view.shown().folded.is_empty());
        assert!(view.lines().iter().all(|line| !line.foldable && !line.own));
        down(&mut view);
        assert_eq!(team(&view), ["!b", "!a"]);
    }

    #[test]
    fn the_app_picks_what_the_unread_view_lists_besides_the_unread() {
        let mut view = view();
        view.tell(Update::Rooms(vec![
            RoomEntry {
                favourite: true,
                ..room("!pinned", 0)
            },
            room("!family", 0),
            RoomEntry {
                unread: 1,
                ..room("!news", 0)
            },
        ]));
        view.act(Action::MoveToSection {
            room: "!family".into(),
            section: Some("Family".into()),
        });
        act(
            &mut view,
            serde_json::json!({"type": "unread_only", "value": true}),
        );
        let labels = |view: &View| -> Vec<String> {
            view.lines()
                .iter()
                .map(|line| line.label.split(" · ").next().unwrap().to_owned())
                .collect()
        };
        // Pinned rooms are kept by default.
        assert_eq!(labels(&view), ["UNREAD", "!news", "PINNED", "!pinned"]);

        // The app names the one preference it changes, in Rust's
        // spelling; the others stay as they are. A section goes into the
        // unread view by itself, whatever the app last heard of the others.
        act(
            &mut view,
            serde_json::json!({"type": "set_pref", "name": "unread_pinned", "value": true}),
        );
        for _ in 0..2 {
            act(
                &mut view,
                serde_json::json!({"type": "keep_section_unread", "name": "Family", "keep": true}),
            );
        }
        assert!(view.settings().prefs.unread_pinned);
        assert_eq!(view.settings().prefs.unread_sections, ["Family"]);
        assert_eq!(
            labels(&view),
            ["UNREAD", "!news", "PINNED", "!pinned", "Family", "!family"]
        );

        // Renamed, the section stays picked; removed, it is forgotten.
        view.act(Action::RenameSection {
            from: "Family".into(),
            to: "Home".into(),
        });
        assert_eq!(view.settings().prefs.unread_sections, ["Home"]);
        view.act(Action::RemoveSection {
            name: "Home".into(),
        });
        assert!(view.settings().prefs.unread_sections.is_empty());
    }

    #[test]
    fn every_kind_of_line_reaches_the_app() {
        let mut view = view();
        view.act(Action::Fold {
            key: "work:ROOMS".into(),
        });
        let json = serde_json::to_value(view.snapshot()).unwrap();
        let rows: Vec<&str> = json["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|line| line["row"]["type"].as_str().unwrap())
            .collect();
        assert_eq!(rows, ["account", "header", "room", "account", "folded"]);
        assert_eq!(json["lines"][1]["row"]["title"], "ROOMS");
        let json = serde_json::to_value(Event::Settings(Box::new(view.settings()))).unwrap();
        assert_eq!(json["type"], "settings");
        assert_eq!(json["prefs"]["sort"], "recent");
    }

    #[test]
    fn search_finds_here_or_everywhere_and_a_hit_opens_where_it_is() {
        let mut view = view();
        assert!(
            view.act(Action::Search {
                asked: 0,
                text: "x".into(),
                everywhere: false
            })
            .is_empty()
        );
        assert!(matches!(
            &view.act(Action::Search { asked: 0, text: " lunch ".into(), everywhere: true })[..],
            [Command::Search { query, room: None, .. }] if query == "lunch"
        ));
        view.act(Action::Open { room: "!a".into() });
        assert!(matches!(
            &view.act(Action::Search { asked: 0, text: "x".into(), everywhere: false })[..],
            [Command::Search { room: Some(room), .. }] if room == "!a"
        ));
        assert!(matches!(
            &view.act(Action::ShowHit { room: "work/!b".into(), event_id: "$9".into() })[..],
            [Command::Open(room), Command::Reveal { event_id, .. }] if room == "work/!b" && event_id == "$9"
        ));
        view.tell(Update::Reveal {
            nth: 1,
            event_id: "$9".into(),
            found: true,
        });
        assert!(view.take_events().contains(&Event::Reveal {
            event_id: "$9".into()
        }));
    }

    #[test]
    fn a_hit_whose_room_does_not_open_is_not_looked_for_in_the_open_one() {
        let mut view = view();
        let mut rooms = view.state.rooms.clone();
        rooms.push(RoomEntry {
            is_invite: true,
            ..room("!party", 0)
        });
        view.tell(Update::Rooms(rooms));
        view.act(Action::Open { room: "!a".into() });
        let hit = |room: &str| Action::ShowHit {
            room: room.into(),
            event_id: "$9".into(),
        };
        // No longer listed, and an invitation (which is only asked about).
        assert!(view.act(hit("!gone")).is_empty());
        assert!(view.act(hit("!party")).is_empty());
        assert_eq!(
            view.snapshot().open_room.as_ref().map(RoomKey::as_str),
            Some("!a")
        );
        // In the open room itself: only looked for.
        assert!(matches!(
            &view.act(hit("!a"))[..],
            [Command::Reveal { event_id, .. }] if event_id == "$9"
        ));
    }

    #[test]
    fn an_invitation_is_asked_about_when_opened_and_joined_by_the_app_s_own_answer() {
        let mut view = view();
        let mut rooms = view.state.rooms.clone();
        rooms.push(RoomEntry {
            is_invite: true,
            name: "Party".into(),
            ..room("!party", 0)
        });
        view.tell(Update::Rooms(rooms));
        view.take_events();
        // A tap on the notification "X invited you" joins nothing.
        assert!(view.notification_clicked("!party".into()).is_empty());
        assert!(view.take_events().iter().any(|event| matches!(
            event, Event::Notice { text } if text.contains("Party") && text.contains("invitation")
        )));
        assert_eq!(view.snapshot().open_room, None);
        // "Join" in the room list's own question: one step.
        let mut view = self::view();
        let mut rooms = view.state.rooms.clone();
        rooms.push(RoomEntry {
            is_invite: true,
            ..room("!party", 0)
        });
        view.tell(Update::Rooms(rooms));
        view.take_events();
        assert!(matches!(
            &act(&mut view, serde_json::json!({"type": "accept_invitation", "room": "!party"}))[..],
            [Command::Open(room)] if room == "!party"
        ));
        assert_eq!(
            view.snapshot().open_room.as_ref().map(RoomKey::as_str),
            Some("!party")
        );
        assert!(
            !view
                .take_events()
                .iter()
                .any(|event| matches!(event, Event::Notice { .. }))
        );
    }

    #[test]
    fn only_what_goes_into_the_conversation_is_bound_to_it() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        // Shown nowhere (the app had no chat open then): not into this one.
        assert!(view.act_in(send("hi"), &Place::default()).is_empty());
        // What does not write into the conversation goes, wherever begun.
        assert!(matches!(
            &view.act_in(
                Action::Delete {
                    event_id: "$x".into()
                },
                &place("work/!b", None)
            )[..],
            [Command::Delete { .. }]
        ));
        // The app sends where it is with every action.
        let action = r#"{"type": "send", "text": "hi", "mentions": [], "in_room": "!a"}"#;
        assert_eq!(
            serde_json::from_str::<Place>(action).unwrap(),
            place("!a", None)
        );
    }

    #[test]
    fn what_was_begun_in_one_conversation_is_not_sent_into_another() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.take_events();
        let poll = || Action::CreatePoll {
            asked: 3,
            question: "Lunch?".into(),
            answers: vec!["Pizza".into(), "Soup".into()],
            multiple: false,
            hidden: false,
        };
        assert_eq!(view.act_in(poll(), &place("!a", None)).len(), 1);
        // A thread of the room was entered meanwhile.
        view.act(Action::OpenThread {
            event_id: "$root".into(),
        });
        assert!(view.act_in(poll(), &place("!a", None)).is_empty());
        assert!(view.act_in(send("hi"), &place("!a", None)).is_empty());
        assert!(matches!(
            &view.act_in(send("hi"), &place("!a", Some("$root")))[..],
            [Command::Send { into, .. }, ..] if into.thread.as_deref() == Some("$root")
        ));
        // Another room was opened meanwhile (a notification tapped).
        view.take_events();
        view.notification_clicked("work/!b".into());
        assert!(view.act_in(poll(), &place("!a", Some("$root"))).is_empty());
        assert!(view.act_in(send("hi"), &place("!a", None)).is_empty());
        let events = view.take_events();
        assert!(events.iter().any(|event| matches!(
            event, Event::Notice { text } if text.starts_with("Not sent")
        )));
        // The app emptied its message box: the text goes back, once, for
        // the conversation it was written in. (A poll's sheet is still
        // open, and holds what was typed.)
        let back: Vec<&Event> = events
            .iter()
            .filter(|event| matches!(event, Event::NotSent { .. }))
            .collect();
        assert_eq!(
            back,
            [&Event::NotSent {
                room: "!a".into(),
                thread: None,
                text: "hi".into(),
                mentions: shown(Vec::new()),
            }]
        );
        assert!(view.take_effects().is_empty());
        // The account refuses one too, when it follows another
        // conversation than the app shows (a thread that did not open).
        view.tell(Update::NotSent {
            into: Conversation::new(RoomKey::from("work/!b"), Some("$root".into())),
            text: "in the thread".into(),
            mentions: Vec::new(),
            why: mothrix_core::matrix::NO_LONGER_OPEN.into(),
        });
        assert!(view.take_events().contains(&Event::NotSent {
            room: "work/!b".into(),
            thread: Some("$root".into()),
            text: "in the thread".into(),
            mentions: shown(Vec::new()),
        }));
        // Or its send queue did not take it: why is said as it says it.
        view.tell(Update::NotSent {
            into: Conversation::new(RoomKey::from("work/!b"), Some("$root".into())),
            text: "in the thread".into(),
            mentions: Vec::new(),
            why: "Not sent: could not send the reply: the room is not joined.".into(),
        });
        let events = view.take_events();
        assert!(
            notices(&events).contains(
                &"Not sent: could not send the reply: the room is not joined.".to_owned()
            )
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(event, Event::NotSent { .. }))
        );
        // A file and a voice message name the conversation they go into.
        let voice = Action::SendVoice {
            path: "/tmp/v.m4a".into(),
            duration_ms: 1,
            waveform: Vec::new(),
        };
        assert!(matches!(
            &view.act_in(voice, &place("work/!b", None))[..],
            [Command::SendVoice { into, .. }] if *into == Conversation::new(RoomKey::from("work/!b"), None)
        ));
        let file = Action::Upload {
            name: "a.txt".into(),
            data: String::new(),
            caption: None,
        };
        view.act_in(file, &place("work/!b", None));
        assert!(matches!(
            &view.take_effects()[..],
            [Effect::Upload { into, .. }] if *into == Conversation::new(RoomKey::from("work/!b"), None)
        ));
    }

    #[test]
    fn an_account_that_did_not_start_can_be_removed() {
        let config: Config = toml::from_str(
            r#"
            folded = ["old:ROOMS"]
            [[sections]]
            name = "Family"
            rooms = ["old/!x", "!a"]
            "#,
        )
        .unwrap();
        let mut view = View::new(
            vec![account("default")],
            vec![Problem {
                profile: "old".into(),
                text: "old: its store could not be opened".into(),
                removable: true,
            }],
            &config,
        );
        view.set_drafts(drafts_of(&[("old/!x", "old's"), ("!a", "mine")]));
        view.take_effects();
        // Only one that is listed as not started: not a running one, no
        // name the app made up, and not one that did not start because
        // the config file cannot be read (it may be fine).
        view.problems.push(Problem {
            profile: "kept".into(),
            text: "kept: config.toml has a mistake in line 3".into(),
            removable: false,
        });
        for profile in ["default", "../x", "", "kept"] {
            act(
                &mut view,
                serde_json::json!({"type": "remove_account", "profile": profile}),
            );
            assert!(view.take_effects().is_empty(), "{profile}");
        }
        view.problems.pop();
        act(
            &mut view,
            serde_json::json!({"type": "remove_account", "profile": "old"}),
        );
        assert_eq!(view.take_effects(), [Effect::Remove("old".into())]);
        // It could not be: it stays listed, and the user reads why.
        view.take_events();
        view.removed("old", Err("another mothrix runs with it".into()));
        assert_eq!(view.snapshot().problems.len(), 1);
        assert!(view.take_events().iter().any(|event| matches!(
            event, Event::Notice { text } if text.contains("another mothrix")
        )));
        // Removed: no longer listed, and its rooms and folds do not wait
        // for the next account of that name.
        // (The server could not be told: that is said with it.)
        let left = "The device is still signed in on the server (no answer): remove it.";
        view.removed("old", Ok(Some(left.into())));
        assert!(view.snapshot().problems.is_empty());
        let events = view.take_events();
        assert!(events.contains(&Event::Problems {
            problems: shown(Vec::new())
        }));
        assert!(events.iter().any(|event| matches!(
            event, Event::Notice { text }
                if text.starts_with("'old' is removed") && text.contains("still signed in")
        )));
        assert_eq!(view.shown().sections[0].rooms, ["!a"]);
        assert!(view.shown().folded.is_empty());
        // Nor its drafts.
        assert_eq!(
            view.take_effects(),
            [
                Effect::Drafts(drafts_of(&[("!a", "mine")])),
                Effect::SaveConfig
            ]
        );
    }

    #[test]
    fn a_poll_needs_a_question_and_two_answers() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        let poll = |answers: &[&str]| Action::CreatePoll {
            asked: 3,
            question: "Lunch?".into(),
            answers: answers.iter().map(|answer| (*answer).to_owned()).collect(),
            multiple: true,
            hidden: false,
        };
        view.take_events();
        assert!(view.act(poll(&["Pizza", "  "])).is_empty());
        // Its page stays open, and says what is missing.
        let told = |view: &mut View| {
            view.take_events()
                .into_iter()
                .find_map(|event| match event {
                    Event::PollMade { asked: 3, problem } => Some(problem),
                    _ => None,
                })
        };
        assert!(
            told(&mut view)
                .flatten()
                .is_some_and(|p| p.contains("two answers"))
        );
        assert!(matches!(
            &view.act(poll(&[" Pizza ", "", "Noodles"]))[..],
            [Command::CreatePoll { answers, multiple: true, .. }] if answers == &["Pizza", "Noodles"]
        ));
        assert_eq!(told(&mut view), Some(None));
        // Another chat was opened meanwhile: nothing typed is lost either.
        assert!(
            view.act_in(poll(&["Pizza", "Noodles"]), &place("work/!b", None))
                .is_empty()
        );
        assert!(told(&mut view).flatten().is_some());
    }

    #[test]
    fn emoji_taken_move_to_the_front() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.take_events();
        view.act(Action::React {
            event_id: "$1".into(),
            key: "🦋".into(),
        });
        assert!(
            view.take_effects()
                .contains(&Effect::UsedEmoji("🦋".into()))
        );
        assert!(view.take_events().iter().any(|event| matches!(
            event, Event::Favourites { emoji } if emoji[0] == "🦋"
        )));
        assert_eq!(view.snapshot().favourites[0], "🦋");
    }

    #[test]
    fn a_reaction_taken_back_or_of_plain_text_is_no_emoji_taken() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![Item {
                event_id: "$1".into(),
                reactions: vec![mothrix_core::model::Reaction {
                    key: "🦋".into(),
                    count: 1,
                    mine: true,
                    ..Default::default()
                }],
                ..item("hi")
            }],
        });
        view.take_events();
        view.take_effects();
        let react = |key: &str| Action::React {
            event_id: "$1".into(),
            key: key.into(),
        };
        // Both still go to the server.
        assert_eq!(view.act(react("🦋")).len(), 1);
        assert_eq!(view.act(react("+1 from me")).len(), 1);
        assert!(view.take_effects().is_empty());
        assert!(
            !view
                .take_events()
                .iter()
                .any(|event| matches!(event, Event::Favourites { .. }))
        );
    }

    #[test]
    fn with_no_theme_chosen_another_programs_is_shown_and_none_saved() {
        let mut view = view();
        assert_eq!(view.theme_name(), "");
        let omarchy = Palette {
            name: "omarchy".into(),
            accent: theme::Rgb(1, 2, 3),
            ..theme::default_palette()
        };
        view.follow_themes(vec![omarchy.clone()]);
        assert_eq!(view.settings().theme, omarchy);
        assert_eq!(view.settings().themes[0], "omarchy");
        // Something else is saved: the theme is not.
        view.act(Action::SetPref {
            name: "spellcheck".into(),
            value: serde_json::json!(false),
        });
        assert!(view.take_effects().contains(&Effect::SaveConfig));
        assert_eq!(view.theme_name(), "");
    }

    #[test]
    fn the_next_theme_is_the_terminals() {
        let mut view = view();
        view.act(Action::NextTheme);
        assert_eq!(view.theme_name(), theme::BUILT_IN[1].name);
        assert!(view.take_effects().contains(&Effect::SaveConfig));
        let action: Action =
            serde_json::from_value(serde_json::json!({"type": "next_theme"})).unwrap();
        assert_eq!(action, Action::NextTheme);
    }

    #[test]
    fn a_theme_is_picked_by_name_and_saved() {
        let mut view = view();
        assert!(view.settings().themes.len() >= 6);
        view.act(Action::Theme {
            name: "Nord".into(),
        });
        assert_eq!(view.theme_name(), "nord");
        assert!(view.take_effects().contains(&Effect::SaveConfig));
        let json = serde_json::to_value(Event::Settings(Box::new(view.settings()))).unwrap();
        assert_eq!(json["theme"]["background"], "#2e3440");
        view.act(Action::Theme {
            name: "no such".into(),
        });
        assert_eq!(view.theme_name(), "nord");
    }

    #[test]
    fn events_are_tagged_for_the_app() {
        let json = serde_json::to_value(Event::Notice {
            text: shown("x".into()),
        })
        .unwrap();
        assert_eq!(json, serde_json::json!({"type": "notice", "text": "x"}));
        let line = &view().snapshot().lines[0];
        let json = serde_json::to_value(line).unwrap();
        assert_eq!(
            json["row"],
            serde_json::json!({"type": "account", "index": 0})
        );
        assert_eq!(
            json["target"],
            serde_json::json!({"type": "fold", "key": "@default"})
        );
    }

    #[test]
    fn the_next_room_goes_round_and_never_onto_an_invitation() {
        let mut view = view();
        let invitation = RoomEntry {
            is_invite: true,
            ..room("!invited", 0)
        };
        view.tell(Update::Rooms(vec![
            room("!a", 0),
            invitation,
            room("work/!b", 1),
        ]));
        view.act(Action::Open { room: "!a".into() });
        view.take_events();
        // Down and down again: round to the first, past the invitation,
        // which a second open would have joined.
        let mut opened = Vec::new();
        for _ in 0..4 {
            let commands = act(
                &mut view,
                serde_json::json!({"type": "open_neighbour", "down": true}),
            );
            assert!(matches!(&commands[..], [Command::Open(_)]), "{commands:?}");
            opened.push(view.state.open_room.clone().unwrap());
        }
        assert_eq!(opened, ["work/!b", "!a", "work/!b", "!a"]);
        view.act(Action::OpenNeighbour { down: false });
        assert_eq!(
            view.state.open_room.as_ref().map(RoomKey::as_str),
            Some("work/!b")
        );
    }

    #[test]
    fn a_message_says_which_link_opens_and_whether_its_text_can_be_selected() {
        let mut view = view();
        view.state.prefs.link_previews = true;
        view.act(Action::Open { room: "!a".into() });
        view.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![
                Item {
                    event_id: "$mail".into(),
                    ..item("write to [Amy](mailto:amy@example.org), see https://example.org")
                },
                Item {
                    event_id: "$web".into(),
                    ..item("see https://example.org")
                },
                Item {
                    event_id: "$file".into(),
                    kind: ItemKind::Media,
                    ..item("https://example.org.pdf")
                },
            ],
        });
        let items = view.snapshot().items;
        let [mail, web, file] = &items[..] else {
            panic!("three messages: {items:?}");
        };
        // The mail address is the first link: it is what opens, and no
        // preview is shown (as in the terminal).
        assert!(mail.can.open_link && mail.can.select);
        assert_eq!(mail.link.as_deref(), Some("mailto:amy@example.org"));
        assert_eq!(mail.preview_link, None);
        assert_eq!(web.link.as_deref(), Some("https://example.org"));
        assert_eq!(web.preview_link.as_deref(), Some("https://example.org"));
        // A file is opened and copied whole, not selected in part.
        assert!(file.can.copy && !file.can.select && !file.can.open_link);
        assert_eq!(file.link, None);
    }

    #[test]
    fn an_at_word_at_the_cursor_is_answered_with_others_who_start_with_it_first() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        let member = |user_id: &str, name: &str| Member {
            user_id: user_id.into(),
            name: name.into(),
        };
        view.tell(Update::Members {
            room: "!a".into(),
            members: vec![
                member("@me:default", "Me"),
                member("@zoe:x", "Zoe Anders"),
                member("@anna:x", "Anna"),
                member("@amy:x", "Amy"),
            ],
        });
        view.take_events();
        let mut mention = |text: &str, cursor: usize| {
            view.act(Action::Mention {
                asked: cursor as u64,
                text: text.into(),
                cursor,
            });
            match &view.take_events()[..] {
                // Told back with the number it was asked with.
                [
                    Event::Mentions {
                        asked,
                        start,
                        members,
                        ..
                    },
                ] if *asked == cursor as u64 => (
                    *start,
                    members
                        .iter()
                        .map(|member| member.name.clone())
                        .collect::<Vec<_>>(),
                ),
                other => panic!("{other:?}"),
            }
        };
        // UTF-16 units: the butterfly is two.
        assert_eq!(
            mention("🦋 hi @an", 9),
            (6, vec!["Anna".into(), "Zoe Anders".into()])
        );
        // At the cursor, not at the end; never the account writing.
        assert_eq!(
            mention("@ and more", 1),
            (0, vec!["Amy".into(), "Anna".into(), "Zoe Anders".into()])
        );
        // No @-word there: nobody.
        assert_eq!(mention("mail amy@x", 10), (10, vec![]));
        assert_eq!(mention("@amy done", 9), (9, vec![]));
    }

    #[test]
    fn forward_targets_come_with_the_open_rooms_account_first() {
        let mut view = view();
        view.act(Action::Open {
            room: "work/!b".into(),
        });
        view.take_events();
        let mut targets = |query: &str| {
            act(
                &mut view,
                serde_json::json!({"type": "forward_targets", "query": query}),
            );
            view.take_events()
        };
        assert_eq!(
            targets(""),
            [Event::ForwardTargets {
                asked: 0,
                query: String::new(),
                rooms: vec!["work/!b".into(), "!a".into()],
            }]
        );
        assert_eq!(
            targets("!A"),
            [Event::ForwardTargets {
                asked: 0,
                query: "!A".into(),
                rooms: vec!["!a".into()],
            }]
        );
    }
    #[test]
    fn emoji_and_rooms_are_found_as_the_terminal_finds_them() {
        let mut view = view();
        view.take_events();
        act(
            &mut view,
            serde_json::json!({"type": "find_emoji", "asked": 4, "query": "heart red"}),
        );
        let events = view.take_events();
        let [
            Event::FoundEmoji {
                asked: 4,
                query,
                emoji,
            },
        ] = &events[..]
        else {
            panic!("{events:?}")
        };
        assert_eq!(query, "heart red");
        // Every term, in any order; the terminal's picker finds the same.
        let terminal: Vec<String> = emoji::search("heart red", &view.favourites())
            .into_iter()
            .map(|(emoji, _)| emoji.to_owned())
            .collect();
        assert_eq!(emoji[0], "❤️");
        assert_eq!(*emoji, terminal);

        // By name, in the room list's order; with words typed, every
        // account's, also where one account is shown alone.
        view.state.show_account(Some(1));
        view.take_events();
        let mut found = |query: &str| {
            act(
                &mut view,
                serde_json::json!({"type": "find_room", "asked": 5, "query": query}),
            );
            view.take_events()
        };
        assert_eq!(
            found("!"),
            [Event::FoundRooms {
                asked: 5,
                query: "!".into(),
                rooms: vec!["!a".into(), "work/!b".into()],
            }]
        );
        assert_eq!(
            found(""),
            [Event::FoundRooms {
                asked: 5,
                query: String::new(),
                rooms: vec!["work/!b".into()],
            }]
        );
    }

    #[test]
    fn each_answer_brings_back_the_number_of_the_question_it_answers() {
        let mut view = view();
        view.act(Action::Open { room: "!a".into() });
        view.take_events();
        // The `asked` of the one event of `kind` that came.
        let answered = |view: &mut View, kind: &str| -> Vec<u64> {
            view.take_events()
                .into_iter()
                .map(|event| serde_json::to_value(event).unwrap())
                .filter(|json| json["type"] == kind)
                .map(|json| json["asked"].as_u64().expect("asked"))
                .collect()
        };
        let pusher = || mothrix_core::push::Registered {
            app_id: "app".into(),
            pushkey: "key".into(),
            app_name: String::new(),
            device_name: String::new(),
            gateway: String::new(),
            event_id_only: true,
        };

        act(
            &mut view,
            serde_json::json!({"type": "forward_targets", "asked": 11, "query": ""}),
        );
        assert_eq!(answered(&mut view, "forward_targets"), [11]);
        act(
            &mut view,
            serde_json::json!({"type": "find_emoji", "asked": 21, "query": "cat"}),
        );
        assert_eq!(answered(&mut view, "found_emoji"), [21]);
        act(
            &mut view,
            serde_json::json!({"type": "changelog", "asked": 23}),
        );
        assert_eq!(answered(&mut view, "changelog"), [23]);
        act(
            &mut view,
            serde_json::json!({"type": "find_room", "asked": 22, "query": "a"}),
        );
        assert_eq!(answered(&mut view, "found_rooms"), [22]);
        act(
            &mut view,
            serde_json::json!({"type": "list_drafts", "asked": 24}),
        );
        assert_eq!(answered(&mut view, "drafts"), [24]);
        // The open polls: each account's answer is the question's; one
        // before any was asked answers none.
        view.tell(Update::OpenPolls {
            nth: 0,
            polls: Vec::new(),
        });
        act(
            &mut view,
            serde_json::json!({"type": "open_polls", "asked": 25}),
        );
        view.tell(Update::OpenPolls {
            nth: 0,
            polls: Vec::new(),
        });
        assert_eq!(answered(&mut view, "open_polls"), [0, 25]);

        // The same words here, then in all chats: the room's late answer
        // answers no question asked now.
        act(
            &mut view,
            serde_json::json!({"type": "search", "asked": 12, "text": "lunch", "everywhere": false}),
        );
        act(
            &mut view,
            serde_json::json!({"type": "search", "asked": 13, "text": "lunch", "everywhere": true}),
        );
        for (query, room) in [("lunch", Some("!a")), ("lunch", None), ("old", None)] {
            view.tell(Update::SearchResults {
                nth: 0,
                query: query.into(),
                room: room.map(RoomKey::from),
                hits: Vec::new(),
            });
        }
        assert_eq!(answered(&mut view, "search_results"), [0, 13, 0]);

        // Sent again after a change: still the answer, for its room only.
        act(
            &mut view,
            serde_json::json!({"type": "room_details", "asked": 14, "room": "!a"}),
        );
        for room in ["!a", "work/!b", "!a"] {
            view.tell(Update::RoomDetails(RoomDetails {
                room: room.into(),
                ..RoomDetails::default()
            }));
        }
        assert_eq!(answered(&mut view, "room_details"), [14, 0, 14]);

        act(
            &mut view,
            serde_json::json!({"type": "edit_history", "asked": 15, "event_id": "$1"}),
        );
        for event_id in ["$2", "$1"] {
            view.tell(Update::EditHistory {
                room: "!a".into(),
                event_id: event_id.into(),
                versions: Vec::new(),
            });
        }
        assert_eq!(answered(&mut view, "edit_history"), [0, 15]);

        act(
            &mut view,
            serde_json::json!({"type": "open_media", "asked": 16, "event_id": "$1"}),
        );
        view.tell(Update::MediaFile {
            event_id: "$1".into(),
            path: "/tmp/a".into(),
        });
        assert_eq!(answered(&mut view, "media"), [16]);
        view.tell(Update::MediaKept {
            event_id: "$2".into(),
            path: "/tmp/b".into(),
            name: "b".into(),
        });
        assert_eq!(answered(&mut view, "media_kept"), [0]);

        // By account: the other account's are no answer to it.
        act(
            &mut view,
            serde_json::json!({"type": "pushers", "asked": 17, "account": 1}),
        );
        for account in [0, 1] {
            view.tell(Update::Pushers {
                account,
                pushers: vec![pusher()],
            });
        }
        assert_eq!(answered(&mut view, "pushers"), [0, 17]);
        // By the account itself, not its place: the one before it went
        // meanwhile, and the answer comes for its new place.
        act(
            &mut view,
            serde_json::json!({"type": "pushers", "asked": 18, "account": 1}),
        );
        let closed = view.state.forget_account(0);
        view.account_gone(closed);
        view.tell(Update::Pushers {
            account: 0,
            pushers: vec![pusher()],
        });
        assert_eq!(answered(&mut view, "pushers"), [18]);

        // Asked with no number: the answer names none.
        act(
            &mut view,
            serde_json::json!({"type": "room_details", "room": "work/!b"}),
        );
        view.tell(Update::RoomDetails(RoomDetails {
            room: "work/!b".into(),
            ..RoomDetails::default()
        }));
        assert_eq!(answered(&mut view, "room_details"), [0]);
    }
}

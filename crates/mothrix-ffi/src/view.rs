// SPDX-License-Identifier: MPL-2.0

//! What the app shows, kept on the Rust side: the accounts, the room
//! list, the open room or thread, the dialogs' state. [`View`] is what
//! [`Accounts`] serve (their [`Frontend`]).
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
    accounts::{self, Account, Frontend},
    checking,
    client_state::{ClientState, ForFrontEnd, Opening},
    codeblock,
    composed::{self, Composed},
    config::{Config, Shown},
    drafts::Drafts,
    emoji,
    format::{self, Format},
    matrix::{Command, PINNED_VIEW},
    member,
    message::{self, Offered},
    model::{
        Item, ItemKind, Member, Notify, RoomDetails, RoomEntry, RoomMember, SearchHit, VerifyState,
        Version,
    },
    pref_rows::{self, FrontEnd, PrefRow},
    prefs::Prefs,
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
        room: String,
        title: Cleaned<String>,
        body: Cleaned<String>,
    },
    Accounts {
        accounts: Cleaned<Vec<Account>>,
    },
    /// Every room, for what the app looks up by key (menus, the header).
    Rooms {
        rooms: Cleaned<Vec<RoomEntry>>,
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
        room: Option<String>,
        thread: Option<String>,
        pinned: bool,
        draft: String,
    },
    /// The conversation shown, oldest first.
    Timeline {
        room: String,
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
        room: String,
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
    /// Who can be @-mentioned in the open room.
    Members {
        room: String,
        members: Cleaned<Vec<Member>>,
    },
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
    /// was not the open one any more: its text, to give back.
    NotSent {
        room: String,
        thread: Option<String>,
        text: String,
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
        rooms: Vec<String>,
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
        rooms: Vec<String>,
    },
}

/// At most this many people are offered for an @-word.
const MENTIONS_OFFERED: usize = 5;

/// An account that is on the phone but did not start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub profile: String,
    /// The line to show: the profile and why it did not start.
    pub text: String,
}

words!(Problem { text; profile });

/// A conversation item as the app gets it: with its text's Markdown
/// parsed.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Message {
    #[serde(flatten)]
    pub item: Cleaned<Item>,
    /// The body as blocks of styled text and code; empty for items whose
    /// body is not a message's text.
    pub blocks: Vec<rich::Block>,
    /// The colour of the sender's name, as the terminal gives it.
    pub sender_color: String,
    /// What can be done to it, and what "copy" takes.
    pub can: Offered,
    pub copy: Cleaned<String>,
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
}

impl Message {
    /// `in_thread`: they are a thread's (or the pinned ones), not the
    /// room's conversation. Join and leave lines are left out where the
    /// preferences ask for none (`room_events`); read receipts and link
    /// previews are there as they ask.
    fn of(items: &[Item], in_thread: bool, prefs: &Prefs, theme: &Palette) -> Vec<Self> {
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
                let can = message::offered(item, in_thread);
                let copy = shown(message::copy_text(item));
                let link = message::link(item);
                let preview_link = message::preview_link(item).filter(|_| prefs.link_previews);
                let read_by_line = shown(message::read_by_line(&item.read_by, prefs));
                let thread_line = shown(
                    item.thread
                        .as_ref()
                        .map(|(replies, newest)| message::thread_line(*replies, newest.as_ref())),
                );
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
                    code,
                    link,
                    preview_link,
                    read_by_line,
                    thread_line,
                    continues,
                    sender_color: theme.sender_color(&item.sender_id).to_string(),
                    blocks: match item.kind {
                        ItemKind::Text | ItemKind::Notice | ItemKind::Emote => {
                            rich::blocks(&item.body)
                        }
                        _ => Vec::new(),
                    },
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
    /// The names of the user's own sections (the classic screens').
    pub sections: Vec<String>,
    /// The own sections as rows to change them by: how deep, whether the
    /// unread view lists each (picked, with its parent, or not), which
    /// way it moves among its siblings.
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
const DESKTOP_SHORTCUTS: [(&str, &str); 13] = [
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
    pub accounts: Cleaned<Vec<Account>>,
    pub rooms: Cleaned<Vec<RoomEntry>>,
    pub lines: Cleaned<Vec<Line>>,
    pub open_room: Option<String>,
    pub thread: Option<String>,
    /// The thread shown is the room's pinned messages.
    pub pinned: bool,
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
    pub members: Cleaned<Vec<Member>>,
    pub favourites: Vec<String>,
    /// Every emoji, by group, for the picker.
    pub emoji: Vec<emoji::Group>,
    /// The format menu of the message box, in its order.
    pub formats: Vec<FormatEntry>,
    /// What was written in the conversation shown and not sent, as
    /// `opened` tells it.
    pub draft: String,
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
        room: String,
    },
    /// The room below the open one in the room list (above: not `down`),
    /// going round at the ends and passing over invitations
    /// ([`ClientState::neighbour`]).
    OpenNeighbour {
        down: bool,
    },
    /// "Join" in the app's own question about an invitation: opens (and
    /// so joins) it without asking again.
    AcceptInvitation {
        room: String,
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
        room: String,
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
        room: String,
        value: bool,
    },
    LowPriority {
        room: String,
        value: bool,
    },
    Notify {
        room: String,
        mode: Notify,
    },
    /// One place up or down among the rooms of its own section.
    MoveInSection {
        room: String,
        down: bool,
    },
    /// Into one of the user's own sections (made if new), or out of them.
    MoveToSection {
        room: String,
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
        room: String,
    },
    /// Read up to the newest message of a room, without opening it.
    MarkRead {
        room: String,
    },

    // Rooms and people.
    /// Answered with `room_details`, and again after each change.
    RoomDetails {
        #[serde(default)]
        asked: u64,
        room: String,
    },
    Invite {
        room: String,
        user_id: String,
    },
    Kick {
        room: String,
        user_id: String,
    },
    Ban {
        room: String,
        user_id: String,
    },
    Unban {
        room: String,
        user_id: String,
    },
    /// Give a member another role: one of their `roles` in [`Admin`].
    SetRole {
        room: String,
        user_id: String,
        level: i64,
    },
    /// Give a row of the room's settings another value: one of its
    /// `choices` in [`Admin`].
    SetRoomSetting {
        room: String,
        key: String,
        value: String,
    },
    RenameRoom {
        room: String,
        name: String,
    },
    SetTopic {
        room: String,
        topic: String,
    },
    /// A new picture (`data`: a PNG or JPEG, base64) for a room, or
    /// without one for the account.
    SetAvatar {
        #[serde(default)]
        account: usize,
        #[serde(default)]
        room: Option<String>,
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
        room: String,
        event_id: String,
    },
    /// Bring a message of the open room into the conversation (paging back
    /// if needed), to scroll to it: `reveal` comes when it is there.
    Reveal {
        event_id: String,
    },
    CreatePoll {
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

/// The conversation the app showed when an action was begun: every
/// action carries it (`in_room`, and `in_thread` inside a thread), and
/// [`Action::writes_into_conversation`] says which it binds. A poll sheet, a
/// file picker or a recording takes its time, and Rust may have opened
/// another conversation meanwhile (a notification tapped).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Place {
    #[serde(rename = "in_room")]
    pub room: Option<String>,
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
            Self::Edit { .. }
            | Self::SendVoice { .. }
            | Self::Upload { .. }
            | Self::UploadPath { .. }
            | Self::CreatePoll { .. } => true,
            Self::PreviewLink { .. }
            | Self::Open { .. }
            | Self::OpenNeighbour { .. }
            | Self::ForwardTargets { .. }
            | Self::FindEmoji { .. }
            | Self::FindRoom { .. }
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
    /// Tell the desktop about new messages in a room (its key).
    Notify {
        room: String,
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
        /// The conversation it goes into.
        room_id: String,
        thread: Option<String>,
        name: String,
        data: String,
        caption: Option<String>,
    },
    /// Count an emoji in the file of favourites.
    UsedEmoji(String),
    /// Keep these drafts on disk, in place of those kept before.
    Drafts(Drafts),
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
    /// This phone's own (the token this app registered).
    pub this_device: bool,
}

words!(PushTarget { app, device; app_id, pushkey, this_device });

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
    accounts: Vec<Account>,
    lines: Cleaned<Vec<Line>>,
    opened: (Option<String>, Option<String>),
    settings: Option<Settings>,
}

/// The screens' last question of each kind whose answer comes later,
/// with what it was about. An answer is told with the number of the
/// question it answers (`asked`, the screens chose it), and with 0 where
/// it answers none of these (a room's details sent again for another
/// room, a search's answer for other words): the screens take only the
/// answer to their last question of a kind (`ui/src/protocol.ts`), and
/// the classic screens, which ask with none, all of them.
#[derive(Default)]
struct Asked {
    /// What was looked for, and in which room (its key; none: everywhere).
    search: Option<(u64, String, Option<String>)>,
    /// Whose details (a room key).
    details: Option<(u64, String)>,
    /// Whose versions (an event id of the open room).
    history: Option<(u64, String)>,
    /// Whose file (an event id).
    media: Option<(u64, String)>,
    /// By account.
    pushers: HashMap<usize, u64>,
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
    avatars_asked: HashMap<String, String>,
    /// The accounts (user ids) whose own picture was asked for.
    own_asked: HashSet<String>,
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
    /// The spelling languages, for tidying what is typed for LanguageTool.
    dictionaries: Vec<String>,
    /// Checking the message box (the dictionaries on the desktop,
    /// LanguageTool where a server is set).
    checking: checking::Checking,
    /// The `check` that asked about the text being checked, told with
    /// every `checked` about it.
    checked_for: u64,
    /// The screens' last questions whose answers come later.
    asked: Asked,
    /// The dictionaries were said to be missing.
    told_missing: bool,
    /// The push token this app registered (its pusher's key).
    push_token: Option<String>,
    /// The open room was told that someone writes ([`Action::Typing`]).
    typing: bool,
    shortcuts: Vec<Shortcut>,
    /// Which screens these are: their preferences' rows differ.
    front_end: FrontEnd,
    /// The settings of the rooms whose details came, by room key: what
    /// a change of them is checked against.
    room_settings: HashMap<String, RoomSettings>,
}

/// What may be done in a room beyond talking, as its info shows it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Admin {
    /// Who may join, the history, encryption, each permission.
    pub settings: Vec<SettingsRow>,
    /// What may be done to each member, the invited and the banned
    /// among them, and to ourselves.
    pub members: Vec<MemberOffers>,
    /// Who is banned and may be let back in by us.
    pub banned: Vec<RoomMember>,
}

// The rows are ours; the questions name people.
words!(Admin { members, banned; settings });

/// What may be done to one person of a room's info: their role and what
/// we may make them (none where we may not change it), the rest of what
/// is offered ([`member::offered`]) and what is asked before it
/// ([`member::questions`], by what it is asked before: `remove`, `ban`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MemberOffers {
    pub user_id: String,
    pub role: String,
    pub roles: Vec<RoleChoice>,
    pub can: member::Offered,
    pub ask: BTreeMap<member::Act, member::Question>,
}

// The roles are ours, made of the levels.
words!(MemberOffers { ask; user_id, role, roles, can });

impl View {
    /// For these accounts (in the config's order), with the config file's
    /// names, sections and settings.
    pub fn new(mut accounts: Vec<Account>, problems: Vec<Problem>, config: &Config) -> Self {
        config.name_accounts(&mut accounts);
        let account_filter = config.account_filter(&accounts);
        let mut state = ClientState::new(accounts);
        state.account_filter = account_filter;
        state.unread_only = config.unread_only;
        state.prefs = config.prefs.clone();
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
            told_missing: false,
            typing: false,
            push_token: None,
            shortcuts: shortcuts(config),
            front_end: FrontEnd::Iphone,
        };
        // The app gets these with the snapshot.
        view.told.accounts = view.state.accounts.clone();
        view.told.lines = view.lines();
        view.told.settings = Some(view.settings());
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
            .find(|room| room.id == details.room_id)
            .and_then(|room| self.state.accounts.get(room.account))
            .map_or("", |account| account.user_id.as_str());
        let members: Vec<MemberOffers> = details
            .members
            .iter()
            .map(|person| {
                let can = member::offered(details, person, me);
                MemberOffers {
                    user_id: person.user_id.clone(),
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
            settings: settings.rows(),
            banned: details
                .members
                .iter()
                .zip(&members)
                .filter(|(person, offers)| person.banned && offers.can.let_back)
                .map(|(person, _)| person.clone())
                .collect(),
            members,
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            accounts: shown(self.state.accounts.clone()),
            rooms: shown(self.state.rooms.clone()),
            lines: self.lines(),
            open_room: self.state.open_room.clone(),
            thread: self.state.open_thread.clone(),
            pinned: self.state.pinned_view(),
            items: self.messages(),
            pictures: self.pictures.clone(),
            avatars: self.avatars.clone(),
            link_previews: shown(self.state.link_previews.clone()),
            settings: self.settings(),
            verify: shown(self.verify.clone()),
            sign_in: shown(self.sign_in.clone()),
            problems: shown(self.problems.clone()),
            members: shown(self.state.members.clone()),
            favourites: self.favourites(),
            emoji: emoji::groups(),
            formats: formats(),
            draft: self.draft_shown(),
        }
    }

    /// What the config file keeps of what is shown.
    pub fn shown(&self) -> Shown<'_> {
        self.state.shown()
    }

    fn lines(&self) -> Cleaned<Vec<Line>> {
        shown(self.state.sidebar("").lines())
    }

    fn settings(&self) -> Settings {
        Settings {
            prefs: self.state.prefs.clone(),
            rows: pref_rows::rows(&self.state.prefs, &self.state.sections, self.front_end),
            section_rows: self.state.sections.rows(&self.state.prefs),
            sections: self
                .state
                .sections
                .iter()
                .map(|section| section.name.clone())
                .collect(),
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
        if let Some(request) = self.checking.take_request(&self.state.prefs) {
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
        if self.state.accounts != self.told.accounts {
            self.told.accounts = self.state.accounts.clone();
            events.push(Event::Accounts {
                accounts: shown(self.state.accounts.clone()),
            });
        }
        let lines = self.lines();
        if lines != self.told.lines {
            self.told.lines = lines.clone();
            events.push(Event::Sidebar { lines });
        }
        let opened = (self.state.open_room.clone(), self.state.open_thread.clone());
        let switched = opened != self.told.opened;
        if switched {
            self.told.opened = opened.clone();
            events.push(Event::Opened {
                room: opened.0,
                thread: opened.1,
                pinned: self.state.pinned_view(),
                draft: self.draft_shown(),
            });
            events.extend(self.timeline());
        }
        let settings = self.settings();
        if self.told.settings.as_ref() != Some(&settings) {
            self.told.settings = Some(settings.clone());
            events.push(Event::Settings(Box::new(settings)));
        }
        events.extend(
            std::mem::take(&mut self.events)
                .into_iter()
                .filter(|event| !(switched && matches!(event, Event::Timeline { .. }))),
        );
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
    /// changed message's too, as a message).
    fn give_back(&mut self, action: Action, place: &Place) {
        if let (
            Action::Send { text, .. } | Action::Reply { text, .. } | Action::Edit { text, .. },
            Some(room),
        ) = (action, place.room.clone())
        {
            self.events.push(Event::NotSent {
                room,
                thread: place.thread.clone(),
                text,
            });
        }
    }

    /// The conversation shown, as an action names it.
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
    /// to be put right (or sent with `//`).
    fn command(&mut self, text: &str, name: &str, argument: &str) -> Vec<Command> {
        let key = argument.trim();
        if name == "recover" && !key.is_empty() {
            self.notice("Checking the recovery key…");
            return vec![Command::Recover(key.to_owned())];
        }
        // Never a word of what may be a recovery key on the screen.
        self.notice(match name.starts_with("recover") {
            true => "Which recovery key? /recover KEY".to_owned(),
            false => "No such command here (a message that starts with a slash: type //). \
                      There are: /me, /recover."
                .to_owned(),
        });
        let place = self.place_shown();
        self.give_back(
            Action::Send {
                text: text.to_owned(),
                mentions: Vec::new(),
            },
            &place,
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

    /// Keep `text` as the draft of `room` (and `thread`); none where it
    /// may not be kept (nothing written, a secret). Kept on disk where
    /// it changed.
    fn keep_draft(&mut self, room: Option<&str>, thread: Option<&str>, text: &str) {
        let Some(room) = room else { return };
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
        // A draft belongs to the conversation it was written in, open or not.
        if let Action::Draft { text } = &action {
            self.keep_draft(place.room.as_deref(), place.thread.as_deref(), text);
            return Vec::new();
        }
        // A link is looked up for the room its message was seen in (the
        // thread makes no difference to whom is asked), or not at all,
        // and without a word: nobody sent anything.
        if matches!(action, Action::PreviewLink { .. }) {
            return match self.state.open_room.is_some() && self.state.open_room == place.room {
                true => self.act(action),
                false => Vec::new(),
            };
        }
        if !action.writes_into_conversation() {
            return self.act(action);
        }
        let same = self.state.open_room == place.room && self.state.open_thread == place.thread;
        if !same {
            self.notice("Not sent: another chat was opened meanwhile.");
            self.give_back(action, place);
            return Vec::new();
        }
        self.act(action)
    }

    /// Do what the app asked. Returns the commands for the accounts.
    pub fn act(&mut self, action: Action) -> Vec<Command> {
        // What is for an account an action names goes to that one.
        let to = |account: usize, command: Command| Command::To {
            account,
            command: Box::new(command),
        };
        // The pinned messages are for reading: nothing is written there
        // (it would not land where it seems to).
        if self.state.pinned_view() && action.writes_into_conversation() {
            self.notice("Back to the room to write: nothing is written among the pinned messages.");
            let place = self.place_shown();
            self.give_back(action, &place);
            return Vec::new();
        }
        // A command line in the message box is carried out (or refused),
        // never sent.
        if let Action::Send { text, .. } | Action::Reply { text, .. } = &action
            && let Composed::Command { name, argument } = Composed::of(text)
        {
            return self.command(text, &name, &argument);
        }
        match action {
            Action::Open { room } => return self.open(room),
            Action::OpenNeighbour { down } => {
                if let Some(room) = self.state.neighbour("", if down { 1 } else { -1 }) {
                    return self.open(room);
                }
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
            Action::AcceptInvitation { room } => {
                let opening = self.state.accept(&room);
                return self.opened(opening);
            }
            Action::Send { text, mentions } => {
                if let (Some(room), Composed::Message { text, emote }) =
                    (self.state.open_room.clone(), Composed::of(&text))
                {
                    let thread = self.state.open_thread.clone();
                    // Sent: no draft of it is kept.
                    self.keep_draft(Some(&room), thread.as_deref(), "");
                    self.typing = false;
                    return vec![
                        Command::Send {
                            room_id: room,
                            thread,
                            mentions: message::mentions_kept(&text, mentions),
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
                    self.keep_draft(room.as_deref(), thread.as_deref(), "");
                    return vec![Command::Reply {
                        event_id,
                        mentions: message::mentions_kept(&text, mentions),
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
                        mentions: message::mentions_kept(&text, mentions),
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
            Action::Draft { text } => {
                let room = self.state.open_room.clone();
                let thread = self.state.open_thread.clone();
                self.keep_draft(room.as_deref(), thread.as_deref(), &text);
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
                if let Some(room_id) = self.state.open_room.clone() {
                    self.asked.history = Some((asked, event_id.clone()));
                    return vec![Command::EditHistory { room_id, event_id }];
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
                    let room_id = if everywhere {
                        None
                    } else {
                        self.state.open_room.clone()
                    };
                    self.asked.search = Some((asked, query.clone(), room_id.clone()));
                    return vec![Command::Search { query, room_id }];
                }
            }
            Action::Reveal { event_id } if self.state.open_room.is_some() => {
                return vec![Command::Reveal { event_id }];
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
                question,
                answers,
                multiple,
                hidden,
            } => match (
                message::new_poll(&question, &answers),
                self.state.conversation(),
            ) {
                (Ok((question, answers)), Some((room_id, thread))) => {
                    return vec![Command::CreatePoll {
                        room_id,
                        thread,
                        question,
                        answers,
                        multiple,
                        hidden,
                    }];
                }
                (Ok(_), None) => self.notice("Open a room first."),
                (Err(problem), _) => self.notice(problem),
            },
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
                if item.is_some_and(|item| !message::offered(item, false).forward) {
                    self.notice("Only messages and files can be forwarded.");
                    return Vec::new();
                }
                return vec![Command::Forward {
                    event_id,
                    room_id: room,
                }];
            }
            Action::Forward { .. } => {}
            Action::PreviewLink { url } => {
                // Of the open room: its account's homeserver is asked.
                if self.state.prefs.link_previews
                    && let Some(room_id) = self.state.open_room.clone()
                    && self.state.link_previews_asked.insert(url.clone())
                {
                    return vec![Command::PreviewLink { room_id, url }];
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
                Some((room_id, thread)) => {
                    return vec![Command::SendVoice {
                        room_id,
                        thread,
                        path,
                        duration_ms,
                        waveform,
                    }];
                }
                None => self.notice("Open a room first."),
            },
            // The file is kept on disk first, outside: it goes into the
            // conversation shown now, whatever is shown by then.
            Action::Upload {
                name,
                data,
                caption,
            } => match self.state.conversation() {
                Some((room_id, thread)) => self.effects.push(Effect::Upload {
                    room_id,
                    thread,
                    name,
                    data,
                    caption,
                }),
                None => self.notice("Open a room first."),
            },
            Action::UploadPath { path, caption } => match self.state.conversation() {
                Some((room_id, thread)) => {
                    return vec![Command::SendFile {
                        room_id,
                        thread,
                        path,
                        caption,
                    }];
                }
                None => self.notice("Open a room first."),
            },

            Action::Fold { key } => {
                self.state.fold(&key);
            }
            Action::UnreadOnly { value } => self.state.set_unread_only(value),
            Action::ShowAccount { account } => self.state.show_account(account),
            Action::Favourite { room, value } => {
                if self.state.set_favourite(&room, value) {
                    return vec![Command::SetFavourite {
                        room_id: room,
                        value,
                    }];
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
                    return vec![Command::SetLowPriority {
                        room_id: room,
                        value,
                    }];
                }
            }
            Action::Notify { room, mode } => {
                return vec![Command::SetNotify {
                    room_id: room,
                    mode,
                }];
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
            Action::MarkRead { room } => return vec![Command::MarkRead { room_id: room }],
            Action::Leave { room } => {
                // Closed if open, its drafts (and its threads') gone.
                let left = self.state.leave(&room);
                if left.closed {
                    self.pictures.clear();
                }
                return left.commands();
            }

            Action::RoomDetails { asked, room } => {
                self.asked.details = Some((asked, room.clone()));
                return vec![Command::RoomDetails { room_id: room }];
            }
            Action::Invite { room, user_id } => {
                return vec![Command::Invite {
                    room_id: room,
                    user_id: user_id.trim().to_owned(),
                }];
            }
            Action::Kick { room, user_id } => {
                return vec![Command::Kick {
                    room_id: room,
                    user_id,
                }];
            }
            Action::Ban { room, user_id } => {
                return vec![Command::Ban {
                    room_id: room,
                    user_id,
                }];
            }
            Action::Unban { room, user_id } => {
                return vec![Command::Unban {
                    room_id: room,
                    user_id,
                }];
            }
            Action::SetRole {
                room,
                user_id,
                level,
            } => {
                return vec![Command::SetRole {
                    room_id: room,
                    user_id,
                    level,
                }];
            }
            Action::SetRoomSetting { room, key, value } => {
                let change = self
                    .room_settings
                    .get(&room)
                    .and_then(|settings| settings.change(&room, &key, &value));
                match change {
                    Some(command) => return vec![command],
                    None => self.notice("That cannot be set here.".to_owned()),
                }
            }
            Action::RenameRoom { room, name } => {
                return vec![Command::SetRoomName {
                    room_id: room,
                    name: name.trim().to_owned(),
                }];
            }
            Action::SetTopic { room, topic } => {
                return vec![Command::SetTopic {
                    room_id: room,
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
                    return vec![Command::SetRoomAvatar {
                        room_id: room,
                        data,
                        mime,
                    }];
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
                self.asked.pushers.insert(account, asked);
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
            // Only one that is listed as not started.
            Action::RemoveAccount { profile } => {
                if self
                    .problems
                    .iter()
                    .any(|problem| problem.profile == profile)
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
                        if messages != self.messages() {
                            self.events.extend(self.timeline());
                        }
                        if changed.pictures_off {
                            self.pictures.clear();
                        }
                        if dictionaries != self.state.prefs.dictionaries() {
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
                    room_id: room.id.clone(),
                });
            }
        }
        commands
    }

    /// Show a room (by its key).
    fn open(&mut self, room: String) -> Vec<Command> {
        // Again: out of a thread, back to the room.
        let opening = self.state.open(&room);
        self.opened(opening)
    }

    /// Show a room nobody tapped just now (one the account says to go
    /// to, one that waited to be listed): an invitation is never joined
    /// this way.
    fn show(&mut self, room: String) -> Vec<Command> {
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
        Message::of(
            &self.state.items,
            self.state.open_thread.is_some(),
            &self.state.prefs,
            self.themes.shown(),
        )
    }

    /// A click on a notification about this room.
    pub fn notification_clicked(&mut self, room: String) -> Vec<Command> {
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

    fn move_to_section(&mut self, room: String, section: Option<String>) {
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

impl Frontend for View {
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
                self.events.push(Event::Rooms {
                    rooms: shown(self.state.rooms.clone()),
                });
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
            ForFrontEnd::Members => {
                if let Some(room) = self.state.open_room.clone() {
                    self.events.push(Event::Members {
                        room,
                        members: shown(self.state.members.clone()),
                    });
                }
            }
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
                room_id,
                event_id,
                versions,
            } => {
                // Asked about the conversation shown: another room's is late.
                if self.state.open_room.as_deref() == Some(room_id.as_str()) {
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
            ForFrontEnd::RoomAvatar { room_id, url, png } => {
                // Unless it changed again, or pictures were switched off.
                let current = self
                    .state
                    .rooms
                    .iter()
                    .any(|room| room.id == room_id && room.avatar.as_ref() == Some(&url));
                if current && self.state.prefs.avatars == "pictures" {
                    let url = format!(
                        "data:image/png;base64,{}",
                        base64::engine::general_purpose::STANDARD.encode(&png)
                    );
                    self.avatars.insert(room_id.clone(), url.clone());
                    self.events.push(Event::Avatar { room: room_id, url });
                }
            }
            // Kept with the rooms' pictures, under the user id.
            ForFrontEnd::OwnAvatar { user_id, png } => {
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
                        app: pusher.app_name,
                        device: pusher.device_name,
                        app_id: pusher.app_id,
                        pushkey: pusher.pushkey,
                    })
                    .collect();
                self.events.push(Event::Pushers {
                    asked: self.asked.pushers.get(&account).copied().unwrap_or(0),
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
                    .insert(details.room_id.clone(), details.settings.clone());
                self.events.push(Event::RoomDetails {
                    asked: Asked::answers(&self.asked.details, &details.room_id),
                    details: shown(details),
                    admin,
                })
            }
            ForFrontEnd::Notice(text) => self.notice(text),
            ForFrontEnd::SearchResults {
                query,
                room_id,
                mut hits,
            } => {
                // In one line, without Markdown's marks, as the list
                // shows them.
                for hit in &mut hits {
                    hit.text = mothrix_core::message::one_line(&hit.text);
                }
                let asked = match &self.asked.search {
                    Some((asked, searched, room)) if *searched == query && *room == room_id => {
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
            ForFrontEnd::Reveal(event_id) => self.events.push(Event::Reveal { event_id }),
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
                room_id,
                thread,
                text,
            } => {
                self.notice("Not sent: that conversation is no longer open.");
                self.events.push(Event::NotSent {
                    room: room_id,
                    thread,
                    text,
                });
            }
            // Not for the app: what the terminal pastes.
            ForFrontEnd::PastedImage(_) | ForFrontEnd::PastedText(_) => {}
        }
    }

    fn account_gone(&mut self, closed: bool) {
        if closed {
            self.pictures.clear();
        }
        self.events.push(Event::Rooms {
            rooms: shown(self.state.rooms.clone()),
        });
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
            room_id: "!a".into(),
            items: vec![item("elsewhere")],
        });
        view.tell(Update::Timeline {
            room_id: "work/!b".into(),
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
                    false,
                    &view.state.prefs,
                    &theme::default_palette()
                )
            }]
        );
        assert_eq!(
            view.snapshot().items,
            Message::of(
                &[item("hi")],
                false,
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
        assert_eq!(kept.get("!a", None), Some("half a thought"));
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
        assert_eq!(kept.get("!a", Some("$root")), None);
        assert_eq!(kept.get("!a", None), Some("to the room"));
        assert_eq!(view.snapshot().draft, "");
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
        assert!(matches!(&commands[..], [Command::Leave { room_id }] if room_id == "!a"));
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
        assert_eq!(view.state.open_room.as_deref(), Some("work/!b"));
        assert!(view.take_effects().is_empty());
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
            room_id: "!a".into(),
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
            room_id: "work/!b".into(),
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
            room_id: "!a".into(),
            items: vec![item("room")],
        });
        view.tell(Update::Thread {
            room_id: "!a".into(),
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
            room_id: "!a".into(),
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
            room_id: "!a".into(),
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
            room_id: "!a".into(),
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
            room_id: "!a".into(),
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
            ],
        });
        view.tell(Update::Typing {
            room_id: "!a".into(),
            names: vec![words()],
        });
        view.tell(Update::Members {
            room_id: "!a".into(),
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
            room_id: "!a".into(),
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
            room_id: "!a".into(),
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
        view.tell(Update::SearchResults {
            query: "lunch".into(),
            room_id: None,
            hits: vec![SearchHit {
                room_id: "!a".into(),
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
            "members",
            "mentions",
            "link_preview",
            "edit_history",
            "verify",
            "pushers",
            "room_details",
            "notice",
            "search_results",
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
            ..RoomMember::default()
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
            room_id: "!a".into(),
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
            room_id: "!a".into(),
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
        assert!(matches!(&commands[..], [Command::SetJoining { room_id, .. }] if room_id == "!a"));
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
            room_id: "!a".into(),
            names: vec!["Amy".into()],
        });
        view.tell(Update::Members {
            room_id: "!a".into(),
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
        // An edit is text, whatever it starts with, but `/me`.
        let edit = |text: &str| Action::Edit {
            event_id: "$1".into(),
            text: text.into(),
            mentions: Vec::new(),
        };
        assert!(matches!(
            &view.act(edit("//x"))[..],
            [Command::Edit { text, emote: false, .. }] if text == "//x"
        ));
        assert!(matches!(
            &view.act(edit("/me nods"))[..],
            [Command::Edit { text, emote: true, .. }] if text == "nods"
        ));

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
                }),
                "{events:?}"
            );
        }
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
    }

    #[test]
    fn messages_go_to_the_open_room_and_blank_ones_nowhere() {
        let mut view = view();
        assert!(view.act(send("hello")).is_empty());
        view.act(Action::Open { room: "!a".into() });
        assert!(view.act(send("  \n")).is_empty());
        assert!(matches!(
            &view.act(send(" hello "))[..],
            [Command::Send { room_id, text, .. }, Command::Typing(false)]
                if room_id == "!a" && text == "hello"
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
            room_id: "!a".into(),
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
            room_id: "!a".into(),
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
            room_id: "!a".into(),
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
            room_id: "!a".into(),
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
        // Their names as the screens may show them.
        assert_eq!(told[0].device, "iPhone");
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
            room("work/!b", 1),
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
            room_id: "!a".into(),
            items: vec![
                Item {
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
                    event_id: "$2".into(),
                    is_own: true,
                    reply: Some(("Amy".into(), "Hello there".into())),
                    thread: Some((3, Some(("Ben".into(), "me too".into())))),
                    read_by: vec!["Amy".into()],
                    ..item("Yes!")
                },
                Item {
                    event_id: "$3".into(),
                    kind: ItemKind::Media,
                    image: true,
                    ..item("photo.jpg")
                },
                Item {
                    event_id: "$4".into(),
                    kind: ItemKind::Poll(poll),
                    ..item("Lunch?")
                },
                Item {
                    kind: ItemKind::DateDivider,
                    ..item("Today")
                },
            ],
        });
        view.problems = vec![Problem {
            profile: "old".into(),
            text: "old: its store could not be opened".into(),
        }];
        // What came of the above (the rooms, the conversation, what is
        // open), and one of every other kind.
        let mut events = view.take_events();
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
                accounts: shown(vec![account("default"), failing]),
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
                    room_id: "!a".into(),
                    name: "Lunch".into(),
                    topic: "Where to".into(),
                    alias: "#lunch:example.org".into(),
                    encrypted: true,
                    members: vec![
                        mothrix_core::model::RoomMember {
                            user_id: "@amy:example.org".into(),
                            name: "Amy".into(),
                            role: "admin".into(),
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
                                role: "member".into(),
                                roles: Vec::new(),
                                can,
                                ask: member::questions(can, "Ben"),
                            }
                        },
                        MemberOffers {
                            user_id: "@eve:example.org".into(),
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
                }),
            },
            Event::SignIn(shown(SignIn {
                busy: false,
                lines: vec!["Signing in…".into()],
                error: Some("password sign-in failed".into()),
            })),
            Event::Members {
                room: "!a".into(),
                members: shown(vec![Member {
                    user_id: "@amy:example.org".into(),
                    name: "Amy".into(),
                }]),
            },
            Event::SearchResults {
                asked: 5,
                query: "lunch".into(),
                hits: shown(vec![SearchHit {
                    room_id: "!a".into(),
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
                text: "written in a thread".into(),
            },
            Event::NotSent {
                room: "work/!b".into(),
                thread: None,
                text: "written in a room".into(),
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
        ]);
        // Every kind of event has to be among them. A new variant does
        // not compile here until it has a number: give it the next one,
        // raise `KINDS`, and add a sample above (and its decoding in
        // `ios/App/Models.swift`).
        const KINDS: usize = 33;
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
            Event::Members { .. } => 14,
            Event::SearchResults { .. } => 15,
            Event::Reveal { .. } => 16,
            Event::Media { .. } => 17,
            Event::Favourites { .. } => 18,
            Event::Problems { .. } => 19,
            Event::MediaKept { .. } => 20,
            Event::NotSent { .. } => 21,
            Event::Avatar { .. } => 22,
            Event::Snapshot { .. } => 23,
            Event::Notify { .. } => 24,
            Event::EditHistory { .. } => 25,
            Event::Formatted { .. } => 26,
            Event::Checked { .. } => 27,
            Event::Pushers { .. } => 28,
            Event::Mentions { .. } => 29,
            Event::ForwardTargets { .. } => 30,
            Event::FoundEmoji { .. } => 31,
            Event::FoundRooms { .. } => 32,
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
    fn marking_read_and_revealing_go_to_the_backend() {
        let mut view = view();
        assert!(matches!(
            &act(&mut view, serde_json::json!({"type": "mark_read", "room": "work/!b"}))[..],
            [Command::MarkRead { room_id }] if room_id == "work/!b"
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
            [Command::Reveal { event_id }] if event_id == "$1"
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
            Event::Settings(settings) if settings.prefs.mixed_list && settings.sections == ["Family"]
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
        let asked = |view: &mut View| -> Vec<String> {
            view.take_commands()
                .into_iter()
                .filter_map(|command| match command {
                    Command::RoomAvatar { room_id } => Some(room_id),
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
            room_id: "!a".into(),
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
            [Command::RoomAvatar { room_id }] if room_id == "work/!b"
        ));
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
            [Command::SetRoomAvatar { room_id, mime, .. }] if room_id == "!a" && mime == "image/png"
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
            [Command::SendFile { room_id, path, caption: Some(caption), .. }]
                if room_id == "!a" && path == "/tmp/a.pdf" && caption == "the plan"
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
            [Command::PreviewLink { room_id, .. }] if room_id == "!a"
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
            [Command::PreviewLink { room_id, .. }] if room_id == "work/!b"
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
        let names = |view: &View| view.settings().sections;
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
            room_id: "!a".into(),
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
            false,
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
            room_id: "!a".into(),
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

        // The unread view folds only what it keeps (here nothing), is
        // kept with the config, and its lines say that they neither fold
        // nor move.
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
        assert_eq!(labels(&view), ["UNREAD", "!news"]);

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
            ["PINNED", "!pinned", "Family", "!family", "UNREAD", "!news"]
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
            [Command::Search { query, room_id: None }] if query == "lunch"
        ));
        view.act(Action::Open { room: "!a".into() });
        assert!(matches!(
            &view.act(Action::Search { asked: 0, text: "x".into(), everywhere: false })[..],
            [Command::Search { room_id: Some(room), .. }] if room == "!a"
        ));
        assert!(matches!(
            &view.act(Action::ShowHit { room: "work/!b".into(), event_id: "$9".into() })[..],
            [Command::Open(room), Command::Reveal { event_id }] if room == "work/!b" && event_id == "$9"
        ));
        view.tell(Update::Reveal("$9".into()));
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
        assert_eq!(view.snapshot().open_room.as_deref(), Some("!a"));
        // In the open room itself: only looked for.
        assert!(matches!(
            &view.act(hit("!a"))[..],
            [Command::Reveal { event_id }] if event_id == "$9"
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
        assert_eq!(view.snapshot().open_room.as_deref(), Some("!party"));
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
            [Command::Send { thread: Some(thread), .. }, ..] if thread == "$root"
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
                text: "hi".into()
            }]
        );
        assert!(view.take_effects().is_empty());
        // The account refuses one too, when it follows another
        // conversation than the app shows (a thread that did not open).
        view.tell(Update::NotSent {
            room_id: "work/!b".into(),
            thread: Some("$root".into()),
            text: "in the thread".into(),
        });
        assert!(view.take_events().contains(&Event::NotSent {
            room: "work/!b".into(),
            thread: Some("$root".into()),
            text: "in the thread".into()
        }));
        // A file and a voice message name the conversation they go into.
        let voice = Action::SendVoice {
            path: "/tmp/v.m4a".into(),
            duration_ms: 1,
            waveform: Vec::new(),
        };
        assert!(matches!(
            &view.act_in(voice, &place("work/!b", None))[..],
            [Command::SendVoice { room_id, thread: None, .. }] if room_id == "work/!b"
        ));
        let file = Action::Upload {
            name: "a.txt".into(),
            data: String::new(),
            caption: None,
        };
        view.act_in(file, &place("work/!b", None));
        assert!(matches!(
            &view.take_effects()[..],
            [Effect::Upload { room_id, thread: None, .. }] if room_id == "work/!b"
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
            }],
            &config,
        );
        view.set_drafts(drafts_of(&[("old/!x", "old's"), ("!a", "mine")]));
        view.take_effects();
        // Only one that is listed as not started: not a running one, and
        // no name the app made up.
        for profile in ["default", "../x", ""] {
            act(
                &mut view,
                serde_json::json!({"type": "remove_account", "profile": profile}),
            );
            assert!(view.take_effects().is_empty(), "{profile}");
        }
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
            question: "Lunch?".into(),
            answers: answers.iter().map(|answer| (*answer).to_owned()).collect(),
            multiple: true,
            hidden: false,
        };
        assert!(view.act(poll(&["Pizza", "  "])).is_empty());
        assert!(matches!(
            &view.act(poll(&[" Pizza ", "", "Noodles"]))[..],
            [Command::CreatePoll { answers, multiple: true, .. }] if answers == &["Pizza", "Noodles"]
        ));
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
            room_id: "!a".into(),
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
        assert_eq!(view.state.open_room.as_deref(), Some("work/!b"));
    }

    #[test]
    fn a_message_says_which_link_opens_and_whether_its_text_can_be_selected() {
        let mut view = view();
        view.state.prefs.link_previews = true;
        view.act(Action::Open { room: "!a".into() });
        view.tell(Update::Timeline {
            room_id: "!a".into(),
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
            room_id: "!a".into(),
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
            serde_json::json!({"type": "find_room", "asked": 22, "query": "a"}),
        );
        assert_eq!(answered(&mut view, "found_rooms"), [22]);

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
        for (query, room_id) in [("lunch", Some("!a")), ("lunch", None), ("old", None)] {
            view.tell(Update::SearchResults {
                query: query.into(),
                room_id: room_id.map(String::from),
                hits: Vec::new(),
            });
        }
        assert_eq!(answered(&mut view, "search_results"), [0, 13, 0]);

        // Sent again after a change: still the answer, for its room only.
        act(
            &mut view,
            serde_json::json!({"type": "room_details", "asked": 14, "room": "!a"}),
        );
        for room_id in ["!a", "work/!b", "!a"] {
            view.tell(Update::RoomDetails(RoomDetails {
                room_id: room_id.into(),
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
                room_id: "!a".into(),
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

        // The classic screens ask with none: every answer comes to them.
        act(
            &mut view,
            serde_json::json!({"type": "room_details", "room": "work/!b"}),
        );
        view.tell(Update::RoomDetails(RoomDetails {
            room_id: "work/!b".into(),
            ..RoomDetails::default()
        }));
        assert_eq!(answered(&mut view, "room_details"), [0]);
    }
}

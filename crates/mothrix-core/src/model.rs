// SPDX-License-Identifier: MPL-2.0

//! Plain data the UI renders. Nothing in here knows about matrix-sdk, which
//! keeps the UI testable without a homeserver.

use crate::room_key::RoomKey;

/// A room as a room list shows it. Named by its key in a front end (and
/// the client state), by its id (`RoomEntry<String>`) in the backend,
/// until `Accounts::deliver` makes it a key ([`RoomEntry::map_room`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct RoomEntry<R = RoomKey> {
    /// Its key, or its id in the backend.
    pub id: R,
    /// Index of the account the room belongs to.
    pub account: usize,
    pub name: String,
    pub topic: String,
    pub is_dm: bool,
    /// A space: a group of rooms rather than a place to talk.
    pub is_space: bool,
    /// The space the room is in, as a section name (`Space` or
    /// `Space/Subspace`); empty for none.
    pub space: String,
    pub is_invite: bool,
    /// What the room notifies about.
    pub notify: Notify,
    /// Pinned to the top of the sidebar (Matrix "favourite" tag, shared
    /// with other clients).
    pub favourite: bool,
    pub low_priority: bool,
    pub unread: u64,
    pub mentions: u64,
    /// Unread only because the user marked it so (here or in another
    /// client): nothing new came, and nothing is to be told.
    #[serde(default)]
    pub marked_unread: bool,
    /// The newest message, for a list that shows it under the name.
    #[serde(default)]
    pub latest: Option<Latest>,
    /// The room's picture (an `mxc://` address); in a direct chat
    /// without one, the other person's. A list that shows it asks for it
    /// (`Command::RoomAvatar`).
    #[serde(default)]
    pub avatar: Option<String>,
}

impl<R> RoomEntry<R> {
    /// The same room, named another way: its id made its key.
    pub fn map_room<S>(self, f: impl FnOnce(R) -> S) -> RoomEntry<S> {
        let RoomEntry {
            id,
            account,
            name,
            topic,
            is_dm,
            is_space,
            space,
            is_invite,
            notify,
            favourite,
            low_priority,
            unread,
            mentions,
            marked_unread,
            latest,
            avatar,
        } = self;
        RoomEntry {
            id: f(id),
            account,
            name,
            topic,
            is_dm,
            is_space,
            space,
            is_invite,
            notify,
            favourite,
            low_priority,
            unread,
            mentions,
            marked_unread,
            latest,
            avatar,
        }
    }

    /// Its newest message in one line with who wrote it, as every front
    /// end says it outside the conversation: "You: …" for one's own,
    /// "Amy: …" for somebody else's, the words alone in a direct chat
    /// (whose name says who). None where there is none.
    pub fn latest_line(&self) -> Option<String> {
        let latest = self.latest.as_ref()?;
        Some(if latest.own {
            format!("You: {}", latest.text)
        } else if self.is_dm {
            latest.text.clone()
        } else {
            format!("{}: {}", latest.sender, latest.text)
        })
    }
}

/// A room's newest message, as a room list shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Latest {
    /// Who wrote it: their name in the room, or the name part of their id.
    pub sender: String,
    /// Written by the user.
    pub own: bool,
    /// Its words in one line as they are shown ([`crate::message::one_line`]
    /// of its first line), or what it is ("Photo", "Encrypted message").
    pub text: String,
    pub ts_ms: u64,
}

/// What a room notifies about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Notify {
    /// As the account's own rules say.
    #[default]
    Default,
    All,
    Mentions,
    Mute,
}

impl Notify {
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::All => "all messages",
            Self::Mentions => "mentions only",
            Self::Mute => "muted",
        }
    }

    /// The next choice when cycling through them; after all messages
    /// comes the account's own rules again.
    pub fn next(self) -> Self {
        match self {
            Self::Default => Self::Mentions,
            Self::Mentions => Self::Mute,
            Self::Mute => Self::All,
            Self::All => Self::Default,
        }
    }
}

/// A conversation something is written into: a room and the thread in
/// it (its first message; none for the room's own conversation). The
/// room is its key in a front end, and its id (`Conversation<String>`)
/// once `accounts::Accounts::send` routed a command that names it
/// (`matrix::Command::map_room`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Conversation<R = RoomKey> {
    pub room: R,
    pub thread: Option<String>,
}

impl<R> Conversation<R> {
    pub fn new(room: R, thread: Option<String>) -> Self {
        Self { room, thread }
    }

    /// The same conversation, its room named another way.
    pub fn map_room<S>(self, f: impl FnOnce(R) -> S) -> Conversation<S> {
        Conversation {
            room: f(self.room),
            thread: self.thread,
        }
    }
}

/// Someone in a room, as the room info dialog lists them.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct RoomMember {
    pub user_id: String,
    pub name: String,
    /// Invited, not there yet.
    pub invited: bool,
    /// Banned: listed so that the ban can be lifted.
    pub banned: bool,
    /// Their power level (`room_settings::CREATOR` for a creator); their
    /// role comes from it ([`RoomMember::role`]), its words from the
    /// room's settings (`RoomSettings::listed_role`).
    pub level: i64,
}

impl RoomMember {
    pub fn role(&self) -> Role {
        Role::of(self.level)
    }
}

/// A member's role, by their power level as Matrix clients split them;
/// a list of members puts admins first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    /// An admin or a creator.
    Admin,
    Moderator,
    /// No role of their own (maybe a level above new members').
    Member,
}

impl Role {
    pub fn of(level: i64) -> Self {
        use crate::room_settings::{ADMIN, MODERATOR};
        if level >= ADMIN {
            Self::Admin
        } else if level >= MODERATOR {
            Self::Moderator
        } else {
            Self::Member
        }
    }
}

/// What the room info dialog shows, and what we may do in the room.
/// Its room is named by its key in a front end, by its id in the backend.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct RoomDetails<R = RoomKey> {
    #[serde(rename = "room_id")]
    pub room: R,
    pub name: String,
    pub topic: String,
    /// The room's public address, like `#lunch:example.org`; may be empty.
    pub alias: String,
    pub encrypted: bool,
    pub members: Vec<RoomMember>,
    pub can_invite: bool,
    pub can_kick: bool,
    pub can_ban: bool,
    pub can_rename: bool,
    pub can_set_topic: bool,
    pub can_set_avatar: bool,
    /// Who may join, who reads the history, the permissions.
    pub settings: crate::room_settings::RoomSettings,
}

impl<R> RoomDetails<R> {
    /// The same details, the room named another way.
    pub fn map_room<S>(self, f: impl FnOnce(R) -> S) -> RoomDetails<S> {
        let RoomDetails {
            room,
            name,
            topic,
            alias,
            encrypted,
            members,
            can_invite,
            can_kick,
            can_ban,
            can_rename,
            can_set_topic,
            can_set_avatar,
            settings,
        } = self;
        RoomDetails {
            room: f(room),
            name,
            topic,
            alias,
            encrypted,
            members,
            can_invite,
            can_kick,
            can_ban,
            can_rename,
            can_set_topic,
            can_set_avatar,
            settings,
        }
    }
}

/// One version of an edited message: the first as it was sent, then each
/// edit.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Version {
    pub ts_ms: u64,
    pub body: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct PollAnswer {
    pub id: String,
    pub text: String,
    /// Display names of the voters. For open polls with hidden results this
    /// only ever contains ourselves.
    pub voters: Vec<String>,
    pub self_voted: bool,
    pub is_winner: bool,
}

/// The event formats polls come in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub enum PollFormat {
    /// `org.matrix.msc3381.poll.*`: what Element sends and the SDK handles.
    #[default]
    Unstable,
    /// `m.poll.*` events with the standard content (`m.poll`, `m.selections`).
    Standard,
    /// `m.poll.*` event names around the old content layout
    /// (`m.poll.start: {..}`, `m.poll.response: {answers}`), as sent by the
    /// IServ messenger.
    Mixed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Poll {
    pub question: String,
    pub max_selections: u64,
    pub is_ended: bool,
    pub results_visible: bool,
    pub voter_count: u64,
    pub answers: Vec<PollAnswer>,
    /// Which event format the poll uses; votes must be sent in the same.
    pub format: PollFormat,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub enum ItemKind {
    #[default]
    Text,
    Emote,
    Notice,
    /// Image, file, audio, video or sticker; `body` holds a short label.
    Media,
    /// Membership, profile and room state changes; `body` is the sentence.
    State,
    Poll(Poll),
    Redacted,
    Undecryptable,
    DateDivider,
    ReadMarker,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Reaction {
    pub key: String,
    pub count: usize,
    pub mine: bool,
    /// Names of the others who reacted so, in the order they did (the
    /// user is `mine`).
    pub senders: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Item {
    pub key: String,
    /// Empty while the message is a local echo that has not reached the server.
    pub event_id: String,
    pub kind: ItemKind,
    pub sender_id: String,
    pub sender_name: String,
    pub body: String,
    pub ts_ms: u64,
    pub is_own: bool,
    pub edited: bool,
    /// Our own text message that the server still lets us change.
    pub can_edit: bool,
    /// We may delete it: our own, or anyone's where we moderate.
    pub can_delete: bool,
    /// We may pin or unpin it: our level allows changing the room's
    /// pinned messages, and the server knows it by an id.
    #[serde(default)]
    pub can_pin: bool,
    /// An image or sticker, for which a [`Preview`] may arrive.
    /// What was written with a picture or file (its caption), apart
    /// from the file's name; empty without one.
    #[serde(default)]
    pub caption: String,
    /// A voice message (`body` then holds its length after "[voice]").
    pub voice: bool,
    pub image: bool,
    pub pending: bool,
    pub failed: bool,
    pub reactions: Vec<Reaction>,
    /// Why this message is not to be trusted like the others of its
    /// room, in a few words; empty where nothing is wrong. In an
    /// encrypted room: it came unencrypted (anyone between its sender
    /// and us, the server first, can have written it), or it is not from
    /// who it says.
    #[serde(default)]
    pub warning: String,
    /// (sender name, first line) of the message this one replies to.
    pub reply: Option<(String, String)>,
    /// The id of the message this one answers (empty if none).
    #[serde(default)]
    pub reply_to: String,
    /// Pinned in the room, for everyone.
    pub pinned: bool,
    /// Names of the others who have read up to this message.
    pub read_by: Vec<String>,
    /// The thread this message started: how many replies, and (sender
    /// name, first line) of the newest one.
    pub thread: Option<(u32, Option<(String, String)>)>,
    /// Whom a message we may edit mentions, each with how many times
    /// their name stands in the body before it is meant for them
    /// ([`crate::mentions::of_html`]).
    #[serde(skip)]
    pub mentions: Vec<(Member, usize)>,
}

/// A room member, for @-mention completion.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Member {
    pub user_id: String,
    pub name: String,
}

/// A small picture for the conversation view, drawn with half-block
/// characters: every terminal cell shows two pixels, one above the other.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preview {
    /// Width in pixels (= terminal cells).
    pub width: usize,
    /// Height in pixels; always even (two per text row).
    pub height: usize,
    /// Row-major RGBA, `width * height` entries.
    pub pixels: Vec<[u8; 4]>,
    /// A sharper PNG for terminals with real graphics support, and the
    /// box of cells it should fill. Empty when not available.
    pub png: Vec<u8>,
    pub png_columns: usize,
    pub png_rows: usize,
}

impl Preview {
    pub fn rows(&self) -> usize {
        self.height / 2
    }

    pub fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        self.pixels[y * self.width + x]
    }
}

/// Where a device verification stands, as shown in the verification dialog.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub enum VerifyState {
    /// Another of our devices asks to verify this one.
    Incoming {
        device: String,
    },
    /// Waiting for the other device to react.
    Waiting,
    /// Both devices show these seven (emoji, name) pairs; the user compares.
    Emojis(Vec<(String, String)>),
    /// We confirmed; waiting for the other device to confirm too.
    Confirming,
    Done,
    Failed(String),
}

/// A problem a LanguageTool server found in the message being written.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct GrammarMatch {
    /// Char range in the checked text.
    pub start: usize,
    pub end: usize,
    /// The text in that range.
    pub text: String,
    pub message: String,
    pub replacements: Vec<String>,
    /// A misspelled word (can be ignored for good) rather than grammar or style.
    pub spelling: bool,
}

/// A sidebar section the user made, holding rooms of their choice: by
/// their keys in the front ends and the config, by their ids
/// (`Section<String>`) in what one account stores ([`crate::sections`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Section<R = RoomKey> {
    pub name: String,
    #[serde(default = "Vec::new")]
    pub rooms: Vec<R>,
}

/// An open poll this account has not voted in, as a list of them shows
/// it ([`crate::open_polls`]): where it was asked, and what. Never how
/// many voted or who: of a poll whose results are hidden that is not to
/// be known, and the ballot itself (the poll's message, `event_id`)
/// says the rest. Its room named by its key in a front end, by its id
/// in the backend.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct OpenPoll<R = RoomKey> {
    #[serde(rename = "room_id")]
    pub room: R,
    pub room_name: String,
    /// The label of the room's account where there are several, else
    /// empty (`Accounts` says it: a backend knows of no other).
    pub account: String,
    /// The poll's first message: the ballot.
    pub event_id: String,
    /// When it was asked.
    pub ts_ms: u64,
    /// In one line.
    pub question: String,
    /// The answers' texts, in the poll's order, each in one line.
    pub answers: Vec<String>,
}

impl<R> OpenPoll<R> {
    /// The same poll, its room named another way.
    pub fn map_room<S>(self, f: impl FnOnce(R) -> S) -> OpenPoll<S> {
        let OpenPoll {
            room,
            room_name,
            account,
            event_id,
            ts_ms,
            question,
            answers,
        } = self;
        OpenPoll {
            room: f(room),
            room_name,
            account,
            event_id,
            ts_ms,
            question,
            answers,
        }
    }
}

/// A message found by search; its room named by its key in a front end,
/// by its id in the backend.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct SearchHit<R = RoomKey> {
    #[serde(rename = "room_id")]
    pub room: R,
    pub room_name: String,
    pub event_id: String,
    /// Display name of the sender.
    pub sender: String,
    pub ts_ms: u64,
    pub text: String,
}

impl<R> SearchHit<R> {
    /// The same hit, its room named another way.
    pub fn map_room<S>(self, f: impl FnOnce(R) -> S) -> SearchHit<S> {
        let SearchHit {
            room,
            room_name,
            event_id,
            sender,
            ts_ms,
            text,
        } = self;
        SearchHit {
            room: f(room),
            room_name,
            event_id,
            sender,
            ts_ms,
            text,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Latest, Notify, RoomEntry};

    #[test]
    fn the_newest_message_says_who_wrote_it_but_in_a_direct_chat() {
        let room = |own, is_dm| RoomEntry::<String> {
            is_dm,
            latest: Some(Latest {
                sender: "Amy".into(),
                own,
                text: "Lunch?".into(),
                ts_ms: 1,
            }),
            ..RoomEntry::default()
        };
        assert_eq!(room(false, false).latest_line().unwrap(), "Amy: Lunch?");
        assert_eq!(room(false, true).latest_line().unwrap(), "Lunch?");
        assert_eq!(room(true, true).latest_line().unwrap(), "You: Lunch?");
        assert_eq!(RoomEntry::<String>::default().latest_line(), None);
    }

    #[test]
    fn a_rooms_notifications_go_round_every_choice_and_back_to_the_accounts_rules() {
        let mut seen = vec![Notify::Default];
        let mut notify = Notify::Default.next();
        while notify != Notify::Default {
            assert!(!seen.contains(&notify), "{notify:?} twice");
            seen.push(notify);
            notify = notify.next();
        }
        assert_eq!(seen.len(), 4);
    }
}

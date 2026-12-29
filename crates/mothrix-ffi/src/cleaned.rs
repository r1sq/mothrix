// SPDX-License-Identifier: MPL-2.0

//! Other people's words as the app's screens may draw them. The terminal
//! cleans its finished screen (`ui::scrub`); the screens (iPhone, desktop)
//! draw what they are given, and a file called "invoice[turn around]fdp.exe"
//! would read as a PDF there, an escape sequence would reach whatever
//! prints it. So every field of an [`Event`](crate::view::Event) that
//! carries words from outside (names, room names and topics, messages,
//! a web page's title, what a server said) is [`Cleaned`], and only
//! [`shown`] makes one: a new field that forgets it does not compile.
//!
//! The desktop engine (`mothrix-gui`) words its own events (a notice,
//! a release) with these too: what the network said reaches no screen
//! uncleaned.
//!
//! What is cleaned of a value is its [`Words`]: each type says, field by
//! field, which are words and which stay as they are (ids, room keys,
//! addresses, numbers, our own labels). It names every field, so a field
//! added in core does not compile here until it is said which it is.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::ops::Deref;

use mothrix_core::{
    accounts::Account,
    matrix::SyncStatus,
    member::Question,
    message,
    model::{
        Item, ItemKind, Latest, Member, Poll, PollAnswer, Reaction, RoomDetails, RoomEntry,
        RoomMember, SearchHit, VerifyState, Version,
    },
    sidebar::{Line, Row},
};
use serde::Serialize;

/// A value whose words are fit for the screens ([`shown`]). It goes into
/// JSON as the value itself: a cleaned name is a string. Read through
/// `Deref`; never changed.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Cleaned<T>(T);

/// `value` with its words cleaned: control characters and what turns the
/// direction of writing stay behind (`message::copyable`); lines and tabs
/// are kept.
pub fn shown<T: Words>(value: T) -> Cleaned<T> {
    Cleaned(value.cleaned())
}

impl<T> Cleaned<T> {
    /// The cleaned value, to take apart.
    #[cfg(test)]
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> Deref for Cleaned<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

/// An empty value, cleaned like any other.
impl<T: Words + Default> Default for Cleaned<T> {
    fn default() -> Self {
        shown(T::default())
    }
}

impl<T: PartialEq> PartialEq<T> for Cleaned<T> {
    fn eq(&self, other: &T) -> bool {
        self.0 == *other
    }
}

impl PartialEq<&str> for Cleaned<String> {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

/// What carries words from outside.
pub trait Words {
    /// The value with its words cleaned, the rest as it was.
    fn cleaned(self) -> Self;
}

impl Words for String {
    fn cleaned(self) -> Self {
        if self.contains(|c: char| !matches!(c, '\n' | '\t') && message::obeyed(c)) {
            message::copyable(&self)
        } else {
            self
        }
    }
}

impl<T: Words> Words for Option<T> {
    fn cleaned(self) -> Self {
        self.map(Words::cleaned)
    }
}

impl<T: Words> Words for Vec<T> {
    fn cleaned(self) -> Self {
        self.into_iter().map(Words::cleaned).collect()
    }
}

impl<A: Words, B: Words> Words for (A, B) {
    fn cleaned(self) -> Self {
        (self.0.cleaned(), self.1.cleaned())
    }
}

/// Its values; the keys are what they are looked up by (an address, a
/// room key), not words.
impl<K: Eq + Hash, V: Words> Words for HashMap<K, V> {
    fn cleaned(self) -> Self {
        self.into_iter()
            .map(|(key, value)| (key, value.cleaned()))
            .collect()
    }
}

/// Its values, as a [`HashMap`]'s.
impl<K: Ord, V: Words> Words for BTreeMap<K, V> {
    fn cleaned(self) -> Self {
        self.into_iter()
            .map(|(key, value)| (key, value.cleaned()))
            .collect()
    }
}

/// [`Words`] for a struct: the fields that are words, then (after `;`)
/// those that stay as they are. Every field is named: one left out does
/// not compile.
macro_rules! words {
    ($type:ty { $($word:ident),* ; $($kept:ident),* $(,)? }) => {
        impl $crate::cleaned::Words for $type {
            fn cleaned(self) -> Self {
                let Self { $($word,)* $($kept,)* } = self;
                Self { $($word: $crate::cleaned::Words::cleaned($word),)* $($kept,)* }
            }
        }
    };
}
pub(crate) use words;

words!(RoomEntry {
    name, topic, space, latest;
    id, account, is_dm, is_space, is_invite, notify, favourite, low_priority, unread,
    mentions, marked_unread, avatar,
});
words!(Latest { sender, text; own, ts_ms });
words!(Member { name; user_id });
words!(RoomMember { name; user_id, invited, banned, level });
// The alias is an address, but one people choose and read.
words!(RoomDetails {
    name, topic, alias, members;
    room, encrypted, can_invite, can_kick, can_ban, can_rename, can_set_topic,
    can_set_avatar, settings,
});
words!(Version { body; ts_ms });
words!(SearchHit { room_name, sender, text; room, event_id, ts_ms });
// A reaction's key is any text its sender chose.
words!(Reaction { key, senders; count, mine });
words!(PollAnswer { text, voters; id, self_voted, is_winner });
words!(Poll {
    question, answers;
    max_selections, is_ended, results_visible, voter_count, format,
});
// The label is the user's or the profile; the own name the server's,
// and so is what went wrong with the sync.
words!(Account { label, own_name, sync; profile, user_id, verified, iserv });
// The target is a room key or a fold key, which the screens hand back.
words!(Line { row, label; indent, unread, mentions, folded, foldable, own, catch_up, target });
words!(Question { title, detail, yes; });

impl Words for Item {
    fn cleaned(self) -> Self {
        let Self {
            key,
            event_id,
            kind,
            sender_id,
            sender_name,
            body,
            ts_ms,
            is_own,
            edited,
            can_edit,
            can_delete,
            can_pin,
            caption,
            voice,
            image,
            pending,
            failed,
            reactions,
            warning,
            reply,
            reply_to,
            pinned,
            read_by,
            thread,
            mentions,
        } = self;
        Self {
            kind: kind.cleaned(),
            sender_name: sender_name.cleaned(),
            body: body.cleaned(),
            caption: caption.cleaned(),
            reactions: reactions.cleaned(),
            reply: reply.cleaned(),
            read_by: read_by.cleaned(),
            thread: thread.map(|(replies, newest)| (replies, newest.cleaned())),
            mentions: (mentions.into_iter())
                .map(|(member, before)| (member.cleaned(), before))
                .collect(),
            // Ours, in a few words.
            warning,
            key,
            event_id,
            sender_id,
            ts_ms,
            is_own,
            edited,
            can_edit,
            can_delete,
            can_pin,
            voice,
            image,
            pending,
            failed,
            reply_to,
            pinned,
        }
    }
}

impl Words for ItemKind {
    fn cleaned(self) -> Self {
        match self {
            Self::Poll(poll) => Self::Poll(poll.cleaned()),
            Self::Text
            | Self::Emote
            | Self::Notice
            | Self::Media
            | Self::State
            | Self::Redacted
            | Self::Undecryptable
            | Self::DateDivider
            | Self::ReadMarker => self,
        }
    }
}

impl Words for SyncStatus {
    fn cleaned(self) -> Self {
        match self {
            // What the server, or the SDK, said.
            Self::Error(why) => Self::Error(why.cleaned()),
            Self::Connecting | Self::Online | Self::Offline => self,
        }
    }
}

impl Words for VerifyState {
    fn cleaned(self) -> Self {
        match self {
            Self::Incoming { device } => Self::Incoming {
                device: device.cleaned(),
            },
            Self::Emojis(emojis) => Self::Emojis(emojis.cleaned()),
            Self::Failed(why) => Self::Failed(why.cleaned()),
            Self::Waiting | Self::Confirming | Self::Done => self,
        }
    }
}

impl Words for Row {
    fn cleaned(self) -> Self {
        match self {
            Self::Header { title } => Self::Header {
                title: title.cleaned(),
            },
            Self::Folded {
                title,
                rooms,
                unread,
                mentions,
            } => Self::Folded {
                title: title.cleaned(),
                rooms,
                unread,
                mentions,
            },
            Self::Room { .. } | Self::Account { .. } => self,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_lose_what_is_obeyed_and_keep_lines_and_tabs() {
        let name = shown("Fin\u{202e}ance\u{1b}[2J\u{2066}\u{7}\n\tok".to_owned());
        assert_eq!(name, "Finance[2J\n\tok");
        // Emoji keep what joins them.
        assert_eq!(
            shown("👨\u{200d}👩\u{fe0f}".to_owned()),
            "👨\u{200d}👩\u{fe0f}"
        );
        // Into JSON as the string itself.
        assert_eq!(
            serde_json::to_string(&name).unwrap(),
            r#""Finance[2J\n\tok""#
        );
    }
}

// SPDX-License-Identifier: MPL-2.0

//! Drafts: what was written in a conversation and not sent, for both
//! front ends alike. A draft belongs to a conversation, a room (its key)
//! and the thread in it, if one; what may be kept, and how a draft is
//! found again, is decided here and nowhere else.
//!
//! Each front end keeps its own file (the terminal its `state.json`, the
//! app's screens `screens-drafts.json`: both may run at once), each as
//! [`Drafts`] serializes it: an object of text by conversation, the key
//! the room key alone for a room's own conversation (as the terminal kept
//! them before there were drafts of threads), `room|thread` for a thread.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::composed::Composed;

/// Whether `text` may be kept as a draft: something is written, and it
/// is no command with a secret in it (`/recover` and the recovery key),
/// which must not be left in a file ([`Composed::keepable`]).
pub fn keepable(text: &str) -> bool {
    Composed::of(text).keepable()
}

/// The key of a conversation's draft: its room, and its thread after `|`.
fn key(room: &str, thread: Option<&str>) -> String {
    match thread {
        Some(thread) => format!("{room}|{thread}"),
        None => room.to_owned(),
    }
}

/// The room a key is of.
fn room_of(key: &str) -> &str {
    key.split_once('|').map_or(key, |(room, _)| room)
}

/// What was written and not sent, by conversation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "BTreeMap<String, String>", into = "BTreeMap<String, String>")]
pub struct Drafts(BTreeMap<String, String>);

impl From<BTreeMap<String, String>> for Drafts {
    /// As read from a file: what may not be kept is left out (an older
    /// build kept some of it).
    fn from(mut kept: BTreeMap<String, String>) -> Self {
        kept.retain(|_, text| keepable(text));
        Self(kept)
    }
}

impl From<Drafts> for BTreeMap<String, String> {
    fn from(drafts: Drafts) -> Self {
        drafts.0
    }
}

impl Drafts {
    /// The draft of `room` (its key) and `thread` in it, if it has one.
    pub fn get(&self, room: &str, thread: Option<&str>) -> Option<&str> {
        self.0.get(&key(room, thread)).map(String::as_str)
    }

    /// Keep `text` as the draft of `room` and `thread`; none when it may
    /// not be kept ([`keepable`]: nothing written, a secret). Whether that
    /// changed what is kept (the file is written again then).
    pub fn keep(&mut self, room: &str, thread: Option<&str>, text: &str) -> bool {
        let key = key(room, thread);
        if keepable(text) {
            self.0.insert(key, text.to_owned()).as_deref() != Some(text)
        } else {
            self.0.remove(&key).is_some()
        }
    }

    /// The draft of `room` and `thread`, which is none from now on.
    pub fn take(&mut self, room: &str, thread: Option<&str>) -> Option<String> {
        self.0.remove(&key(room, thread))
    }

    /// No draft of `room` and `thread` any more (sent). Whether there was.
    pub fn clear(&mut self, room: &str, thread: Option<&str>) -> bool {
        self.take(room, thread).is_some()
    }

    /// No draft of `room` any more, nor of its threads (the room was
    /// left). Whether there was one.
    pub fn forget_room(&mut self, room: &str) -> bool {
        let before = self.0.len();
        self.0.retain(|key, _| room_of(key) != room);
        self.0.len() != before
    }

    /// No draft of the account of `profile` any more, in any of its
    /// rooms: it was signed out, or another account takes its name. A
    /// room key is the profile's by its prefix ([`crate::accounts::split`]:
    /// a room id as it is is the default profile's). Whether there was one.
    pub fn forget_profile(&mut self, profile: &str) -> bool {
        let prefixes = [crate::accounts::prefix_for(profile)];
        let before = self.0.len();
        self.0
            .retain(|key, _| crate::accounts::split(&prefixes, room_of(key)).is_none());
        self.0.len() != before
    }

    /// Only the drafts of the rooms `keep` says yes to.
    pub fn retain_rooms(&mut self, mut keep: impl FnMut(&str) -> bool) {
        self.0.retain(|key, _| keep(room_of(key)));
    }

    /// These drafts too, in place of any of the same conversations.
    pub fn extend(&mut self, other: Drafts) {
        self.0.extend(other.0);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_or_nothing_is_no_draft() {
        assert!(keepable("half a thought"));
        assert!(keepable("/me waves"));
        assert!(!keepable("   \n"));
        assert!(!keepable("/recover EsTc 1234"));
        assert!(!keepable("  /recover EsTc"));
        // A message about the command is none.
        assert!(keepable("//recover is the command"));

        let mut drafts = Drafts::default();
        assert!(!drafts.keep("!a", None, "/recover"));
        assert!(!drafts.keep("!a", None, "/recover EsTc"));
        assert!(drafts.is_empty());
        // A secret written over a draft takes it away: the draft was
        // the start of it.
        drafts.keep("!a", None, "/rec");
        assert!(drafts.keep("!a", None, "/recover EsTc"));
        assert_eq!(drafts.get("!a", None), None);
    }

    #[test]
    fn a_room_and_each_of_its_threads_have_their_own() {
        let mut drafts = Drafts::default();
        assert!(drafts.keep("!a", None, "to the room"));
        assert!(drafts.keep("!a", Some("$root"), "to the thread"));
        assert!(drafts.keep("work/!a", None, "another account's"));
        // The same again changes nothing.
        assert!(!drafts.keep("!a", None, "to the room"));
        assert_eq!(drafts.get("!a", None), Some("to the room"));
        assert_eq!(drafts.get("!a", Some("$root")), Some("to the thread"));
        assert_eq!(drafts.get("!a", Some("$else")), None);
        assert_eq!(drafts.get("work/!a", None), Some("another account's"));

        // Taken, it is gone; cleared, too.
        assert_eq!(
            drafts.take("!a", Some("$root")).as_deref(),
            Some("to the thread")
        );
        assert_eq!(drafts.get("!a", Some("$root")), None);
        assert!(drafts.clear("!a", None));
        assert!(!drafts.clear("!a", None));
        // Emptied in the box: no draft.
        drafts.keep("!b", None, "x");
        assert!(drafts.keep("!b", None, ""));
        assert_eq!(drafts.len(), 1);
    }

    #[test]
    fn a_room_left_takes_its_threads_drafts_along() {
        let mut drafts = Drafts::default();
        drafts.keep("!a", None, "room");
        drafts.keep("!a", Some("$root"), "thread");
        drafts.keep("!ab", None, "another room");
        assert!(drafts.forget_room("!a"));
        assert!(!drafts.forget_room("!a"));
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts.get("!ab", None), Some("another room"));
    }

    #[test]
    fn a_profile_forgotten_takes_its_drafts_and_only_its() {
        let mut drafts = Drafts::default();
        drafts.keep("!a", None, "default's");
        drafts.keep("work/!b", None, "work's");
        drafts.keep("work/!b", Some("$t"), "work's thread");
        drafts.keep("workshop/!c", None, "another name");
        assert!(drafts.forget_profile("work"));
        assert!(!drafts.forget_profile("work"));
        assert_eq!(drafts.len(), 2);
        assert_eq!(drafts.get("workshop/!c", None), Some("another name"));
        // The default profile's rooms are the ones without a prefix.
        assert!(drafts.forget_profile("default"));
        assert_eq!(drafts.len(), 1);
    }

    #[test]
    fn the_files_of_before_still_read() {
        // The terminal's state.json kept drafts by room, the screens'
        // file by `room|thread`; a secret an older build kept is dropped.
        let read: Drafts = serde_json::from_str(
            r#"{"!a": "by room", "work/!b|$root": "in a thread", "!c": "/recover EsTc", "!d": " "}"#,
        )
        .unwrap();
        assert_eq!(read.get("!a", None), Some("by room"));
        assert_eq!(read.get("work/!b", Some("$root")), Some("in a thread"));
        assert_eq!(read.len(), 2);
        // And written the same way.
        let written = serde_json::to_value(&read).unwrap();
        assert_eq!(
            written,
            serde_json::json!({"!a": "by room", "work/!b|$root": "in a thread"})
        );
    }

    #[test]
    fn only_some_rooms_drafts_are_kept_and_others_added() {
        let mut drafts = Drafts::default();
        drafts.keep("!a", None, "mine");
        drafts.keep("work/!b", Some("$t"), "work's");
        drafts.retain_rooms(|room| room.starts_with("work/"));
        assert_eq!(drafts.len(), 1);
        let mut more = Drafts::default();
        more.keep("work/!b", Some("$t"), "newer");
        more.keep("!c", None, "another");
        drafts.extend(more);
        assert_eq!(drafts.get("work/!b", Some("$t")), Some("newer"));
        assert_eq!(drafts.get("!c", None), Some("another"));
    }
}

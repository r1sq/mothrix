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

use crate::{client_state::ClientState, composed::Composed, room_key::RoomKey};

/// Whether `text` may be kept as a draft: something is written, and it
/// is no command with a secret in it (`/recover` and the recovery key),
/// which must not be left in a file ([`Composed::keepable`]).
pub fn keepable(text: &str) -> bool {
    Composed::of(text).keepable()
}

/// The key of a conversation's draft: its room's key, and its thread
/// after `|`.
fn key(room: &RoomKey, thread: Option<&str>) -> String {
    match thread {
        Some(thread) => format!("{room}|{thread}"),
        None => room.to_string(),
    }
}

/// The room a draft's key is of.
fn room_of(key: &str) -> RoomKey {
    RoomKey::from(key.split_once('|').map_or(key, |(room, _)| room))
}

/// The room and the thread a draft's key is of.
fn conversation_of(key: &str) -> (RoomKey, Option<&str>) {
    match key.split_once('|') {
        Some((room, thread)) => (RoomKey::from(room), Some(thread)),
        None => (RoomKey::from(key), None),
    }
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
    pub fn get(&self, room: &RoomKey, thread: Option<&str>) -> Option<&str> {
        self.0.get(&key(room, thread)).map(String::as_str)
    }

    /// Keep `text` as the draft of `room` and `thread`; none when it may
    /// not be kept ([`keepable`]: nothing written, a secret). Whether that
    /// changed what is kept (the file is written again then).
    pub fn keep(&mut self, room: &RoomKey, thread: Option<&str>, text: &str) -> bool {
        let key = key(room, thread);
        if keepable(text) {
            self.0.insert(key, text.to_owned()).as_deref() != Some(text)
        } else {
            self.0.remove(&key).is_some()
        }
    }

    /// The draft of `room` and `thread`, which is none from now on.
    pub fn take(&mut self, room: &RoomKey, thread: Option<&str>) -> Option<String> {
        self.0.remove(&key(room, thread))
    }

    /// No draft of `room` and `thread` any more (sent). Whether there was.
    pub fn clear(&mut self, room: &RoomKey, thread: Option<&str>) -> bool {
        self.take(room, thread).is_some()
    }

    /// No draft of `room` any more, nor of its threads (the room was
    /// left). Whether there was one.
    pub fn forget_room(&mut self, room: &RoomKey) -> bool {
        let before = self.0.len();
        self.0.retain(|key, _| room_of(key) != *room);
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
            .retain(|key, _| crate::accounts::split(&prefixes, &room_of(key)).is_none());
        self.0.len() != before
    }

    /// Only the drafts of the rooms `keep` says yes to.
    pub fn retain_rooms(&mut self, mut keep: impl FnMut(&RoomKey) -> bool) {
        self.0.retain(|key, _| keep(&room_of(key)));
    }

    /// These drafts too, in place of any of the same conversations.
    pub fn extend(&mut self, other: Drafts) {
        self.0.extend(other.0);
    }

    /// Every draft: its room, its thread if it is one's, and its text.
    pub fn iter(&self) -> impl Iterator<Item = (RoomKey, Option<&str>, &str)> {
        self.0.iter().map(|(key, text)| {
            let (room, thread) = conversation_of(key);
            (room, thread, text.as_str())
        })
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
}

/// One unfinished draft as a list of them shows it (the terminal's
/// `/drafts`, the screens' "Drafts" page): where it was written, and
/// what. A front end shows the place and keeps the text back until it is
/// asked for: the list is also looked at with someone beside one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DraftRow {
    /// The room it was written in (its key).
    pub room: RoomKey,
    /// The thread of that room it was written in (its first message's
    /// id), if in one.
    pub thread: Option<String>,
    /// Where in the room, in words; empty for the room's own
    /// conversation. Of a thread only that it is one: what it is about
    /// is its first message, which is known only while it is shown.
    pub place: String,
    /// The label of the room's account where there are several, else
    /// empty: a room's name alone says whose it is then.
    pub account: String,
    /// The room's name, as the room list has it.
    pub room_name: String,
    pub is_dm: bool,
    /// What was written.
    pub text: String,
    /// It is the draft of the conversation shown now.
    pub shown: bool,
}

impl ClientState {
    /// The unfinished drafts, for a list to choose one from: a view of
    /// [`ClientState::drafts`], so what may not be kept ([`keepable`]: a
    /// `/recover` line) is never among them, and a draft sent, emptied,
    /// or gone with its room or account ([`ClientState::leave`],
    /// [`ClientState::forget_profile`]) is not either. Only those of the
    /// rooms listed now: a draft of an account that does not run here
    /// stays kept and cannot be opened.
    ///
    /// By the rooms' names, a room's own draft before its threads'; rooms
    /// of one name by account, as the accounts are ordered. (Not in the
    /// room list's order: that leaves out what is folded or not in the
    /// view shown, and a draft is looked for by where it was written.)
    ///
    /// Of the conversation shown this lists what `drafts` holds, so a
    /// front end tells it the message box's text first (the terminal
    /// when the list is opened; the screens tell it as it is typed).
    pub fn draft_rows(&self) -> Vec<DraftRow> {
        let several = self.accounts.len() > 1;
        let mut rows: Vec<(String, usize, DraftRow)> = self
            .drafts
            .iter()
            .filter_map(|(room, thread, text)| {
                let entry = self.rooms.iter().find(|entry| entry.id == room)?;
                let account = self
                    .accounts
                    .get(entry.account)
                    .filter(|_| several)
                    .map(|account| account.label.clone())
                    .unwrap_or_default();
                let shown =
                    self.open_room.as_ref() == Some(&room) && self.open_thread.as_deref() == thread;
                let place = match thread {
                    None => "",
                    Some(crate::matrix::PINNED_VIEW) => "among the pinned messages",
                    Some(_) => "in a thread",
                };
                let row = DraftRow {
                    room,
                    thread: thread.map(str::to_owned),
                    place: place.to_owned(),
                    account,
                    room_name: entry.name.clone(),
                    is_dm: entry.is_dm,
                    text: text.to_owned(),
                    shown,
                };
                Some((crate::fold::fold(&entry.name), entry.account, row))
            })
            .collect();
        rows.sort_by(|(name, account, row), (other_name, other_account, other)| {
            (name, account, &row.room, &row.thread).cmp(&(
                other_name,
                other_account,
                &other.room,
                &other.thread,
            ))
        });
        rows.into_iter().map(|(_, _, row)| row).collect()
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
        assert!(!drafts.keep(&RoomKey::from("!a"), None, "/recover"));
        assert!(!drafts.keep(&RoomKey::from("!a"), None, "/recover EsTc"));
        assert!(drafts.is_empty());
        // A secret written over a draft takes it away: the draft was
        // the start of it.
        drafts.keep(&RoomKey::from("!a"), None, "/rec");
        assert!(drafts.keep(&RoomKey::from("!a"), None, "/recover EsTc"));
        assert_eq!(drafts.get(&RoomKey::from("!a"), None), None);
    }

    #[test]
    fn a_room_and_each_of_its_threads_have_their_own() {
        let mut drafts = Drafts::default();
        assert!(drafts.keep(&RoomKey::from("!a"), None, "to the room"));
        assert!(drafts.keep(&RoomKey::from("!a"), Some("$root"), "to the thread"));
        assert!(drafts.keep(&RoomKey::from("work/!a"), None, "another account's"));
        // The same again changes nothing.
        assert!(!drafts.keep(&RoomKey::from("!a"), None, "to the room"));
        assert_eq!(drafts.get(&RoomKey::from("!a"), None), Some("to the room"));
        assert_eq!(
            drafts.get(&RoomKey::from("!a"), Some("$root")),
            Some("to the thread")
        );
        assert_eq!(drafts.get(&RoomKey::from("!a"), Some("$else")), None);
        assert_eq!(
            drafts.get(&RoomKey::from("work/!a"), None),
            Some("another account's")
        );

        // Taken, it is gone; cleared, too.
        assert_eq!(
            drafts.take(&RoomKey::from("!a"), Some("$root")).as_deref(),
            Some("to the thread")
        );
        assert_eq!(drafts.get(&RoomKey::from("!a"), Some("$root")), None);
        assert!(drafts.clear(&RoomKey::from("!a"), None));
        assert!(!drafts.clear(&RoomKey::from("!a"), None));
        // Emptied in the box: no draft.
        drafts.keep(&RoomKey::from("!b"), None, "x");
        assert!(drafts.keep(&RoomKey::from("!b"), None, ""));
        assert_eq!(drafts.len(), 1);
    }

    #[test]
    fn a_room_left_takes_its_threads_drafts_along() {
        let mut drafts = Drafts::default();
        drafts.keep(&RoomKey::from("!a"), None, "room");
        drafts.keep(&RoomKey::from("!a"), Some("$root"), "thread");
        drafts.keep(&RoomKey::from("!ab"), None, "another room");
        assert!(drafts.forget_room(&RoomKey::from("!a")));
        assert!(!drafts.forget_room(&RoomKey::from("!a")));
        assert_eq!(drafts.len(), 1);
        assert_eq!(
            drafts.get(&RoomKey::from("!ab"), None),
            Some("another room")
        );
    }

    #[test]
    fn a_profile_forgotten_takes_its_drafts_and_only_its() {
        let mut drafts = Drafts::default();
        drafts.keep(&RoomKey::from("!a"), None, "default's");
        drafts.keep(&RoomKey::from("work/!b"), None, "work's");
        drafts.keep(&RoomKey::from("work/!b"), Some("$t"), "work's thread");
        drafts.keep(&RoomKey::from("workshop/!c"), None, "another name");
        assert!(drafts.forget_profile("work"));
        assert!(!drafts.forget_profile("work"));
        assert_eq!(drafts.len(), 2);
        assert_eq!(
            drafts.get(&RoomKey::from("workshop/!c"), None),
            Some("another name")
        );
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
        assert_eq!(read.get(&RoomKey::from("!a"), None), Some("by room"));
        assert_eq!(
            read.get(&RoomKey::from("work/!b"), Some("$root")),
            Some("in a thread")
        );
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
        drafts.keep(&RoomKey::from("!a"), None, "mine");
        drafts.keep(&RoomKey::from("work/!b"), Some("$t"), "work's");
        drafts.retain_rooms(|room| room.as_str().starts_with("work/"));
        assert_eq!(drafts.len(), 1);
        let mut more = Drafts::default();
        more.keep(&RoomKey::from("work/!b"), Some("$t"), "newer");
        more.keep(&RoomKey::from("!c"), None, "another");
        drafts.extend(more);
        assert_eq!(
            drafts.get(&RoomKey::from("work/!b"), Some("$t")),
            Some("newer")
        );
        assert_eq!(drafts.get(&RoomKey::from("!c"), None), Some("another"));
    }

    use crate::{accounts::Account, matrix::SyncStatus, model::RoomEntry};

    fn account(profile: &str, label: &str) -> Account {
        Account {
            profile: profile.into(),
            label: label.into(),
            user_id: format!("@me:{profile}"),
            own_name: None,
            sync: SyncStatus::Online,
            verified: None,
            iserv: false,
        }
    }

    fn room(id: &str, name: &str, account: usize) -> RoomEntry {
        RoomEntry {
            id: id.into(),
            name: name.into(),
            account,
            ..RoomEntry::default()
        }
    }

    /// Two accounts, each with a room "Lunch"; the first also has "Ärger".
    fn state() -> ClientState {
        let mut state = ClientState::new(vec![account("default", "home"), account("work", "Work")]);
        state.rooms = vec![
            room("!z", "Lunch", 0),
            room("!a", "Ärger", 0),
            room("work/!z", "Lunch", 1),
        ];
        state
    }

    /// The rows as (room, thread, account, text).
    fn listed(state: &ClientState) -> Vec<(String, Option<String>, String, String)> {
        state
            .draft_rows()
            .into_iter()
            .map(|row| (row.room.to_string(), row.thread, row.account, row.text))
            .collect()
    }

    #[test]
    fn the_drafts_are_listed_by_room_name_each_with_its_place_and_its_own_text() {
        let mut state = state();
        let lunch = RoomKey::from("!z");
        state.drafts.keep(&lunch, Some("$two"), "second thread");
        state.drafts.keep(&lunch, Some("$one"), "first thread");
        state.drafts.keep(&lunch, None, "the room");
        state
            .drafts
            .keep(&RoomKey::from("work/!z"), None, "the other Lunch");
        state.drafts.keep(&RoomKey::from("!a"), None, "anger");
        // A room that is not listed (its account does not run here).
        state.drafts.keep(&RoomKey::from("old/!q"), None, "kept");
        let row = |room: &str, thread: Option<&str>, account: &str, text: &str| {
            (
                room.to_owned(),
                thread.map(str::to_owned),
                account.to_owned(),
                text.to_owned(),
            )
        };
        assert_eq!(
            listed(&state),
            [
                row("!a", None, "home", "anger"),
                row("!z", None, "home", "the room"),
                row("!z", Some("$one"), "home", "first thread"),
                row("!z", Some("$two"), "home", "second thread"),
                row("work/!z", None, "Work", "the other Lunch"),
            ]
        );
        assert!(state.draft_rows().iter().all(|row| !row.shown));
        assert_eq!(state.draft_rows()[1].room_name, "Lunch");
        let places: Vec<String> = state
            .draft_rows()
            .into_iter()
            .map(|row| row.place)
            .collect();
        assert_eq!(places, ["", "", "in a thread", "in a thread", ""]);

        // The conversation shown is said: the thread, not its room.
        state.open(&lunch);
        state.enter_thread("$two");
        let shown: Vec<bool> = state.draft_rows().iter().map(|row| row.shown).collect();
        assert_eq!(shown, [false, false, false, true, false]);

        // One account: its label says nothing.
        let mut alone = ClientState::new(vec![account("default", "home")]);
        alone.rooms = vec![room("!z", "Lunch", 0)];
        alone.drafts.keep(&lunch, None, "the room");
        assert_eq!(listed(&alone), [row("!z", None, "", "the room")]);
    }

    #[test]
    fn a_secret_is_never_listed_and_a_draft_goes_from_the_list_with_what_it_was_of() {
        let mut state = state();
        let lunch = RoomKey::from("!z");
        // A recovery key typed over a draft: neither is listed.
        state.drafts.keep(&lunch, None, "/rec");
        state.drafts.keep(&lunch, None, "/recover EsTc 1234");
        state
            .drafts
            .keep(&lunch, Some("$one"), "  /Recover EsTc 1234");
        assert_eq!(state.draft_rows(), []);
        // Nor one a file of an older build held.
        state.drafts = serde_json::from_str(r#"{"!z": "/recover EsTc", "!a": "anger"}"#).unwrap();
        assert_eq!(listed(&state).len(), 1);

        state.drafts.keep(&lunch, None, "the room");
        state.drafts.keep(&lunch, Some("$one"), "a thread");
        state
            .drafts
            .keep(&RoomKey::from("work/!z"), None, "the other Lunch");
        assert_eq!(listed(&state).len(), 4);
        // Sent (cleared): gone.
        state.drafts.clear(&lunch, Some("$one"));
        assert_eq!(listed(&state).len(), 3);
        // The room left: its drafts go, the other account's of the same
        // name stays.
        state.leave(&lunch);
        let left: Vec<String> = listed(&state).into_iter().map(|row| row.3).collect();
        assert_eq!(left, ["anger", "the other Lunch"]);
        // The account removed.
        state.forget_profile("work");
        let left: Vec<String> = listed(&state).into_iter().map(|row| row.3).collect();
        assert_eq!(left, ["anger"]);
    }
}

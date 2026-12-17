// SPDX-License-Identifier: MPL-2.0

//! What the user does to the room list, alike in every front end: folding
//! a section, the unread view, one account shown alone, a room put into
//! an own section or moved among that section's rooms, a pin, the room
//! above or below the open one, a room found by its name. Each with
//! its rule; a front end maps a key, a click or an action onto one of
//! these and words what came of it.

use crate::client_state::ClientState;
use crate::model::RoomEntry;
use crate::prefs::SortMode;
use crate::room_key::RoomKey;
use crate::sidebar::{Folds, Row, Sidebar, Target};

/// What came of moving a room among the rooms of its section
/// ([`ClientState::move_in_section`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    /// It changed places with the room beside it.
    Done,
    /// It is the first or the last of its section that way already.
    Stays,
    /// The list was not in the user's own order: now it is, and the room
    /// stays where that order has it. (What is sorted otherwise re-sorts
    /// under the hand that moves, so the first press only shows the order.)
    OrderTurnedOn,
    /// Its section is not one of the user's own: only those keep an order
    /// of their rooms.
    NotOwn,
    /// The unread view has its own order.
    UnreadView,
    /// No such room is listed.
    NotListed,
}

impl ClientState {
    /// What the room list is made from, as it is now; `filter` is what is
    /// typed to find a chat by name (nothing where a front end has none).
    pub fn sidebar<'a>(&'a self, filter: &'a str) -> Sidebar<'a> {
        Sidebar {
            rooms: &self.rooms,
            accounts: &self.accounts,
            sections: &self.sections,
            prefs: &self.prefs,
            folded: &self.folded,
            filter,
            unread_only: self.unread_only,
            account_filter: self.account_filter,
            open_room: self.open_room.as_ref(),
            lingering: self.lingering(),
        }
    }

    /// Fold or unfold what is kept under `key` (a line's
    /// [`Target::Fold`]). The unread view folds only the sections it keeps
    /// (under keys of their own, [`crate::sidebar::Folds`]): what is
    /// unread stays listed, and a fold of the other view would not show
    /// there. Returns whether it did.
    pub fn fold(&mut self, key: &str) -> bool {
        if self.unread_only && !crate::sidebar::Folds::is_unread_key(key) {
            return false;
        }
        self.folded.toggle(key);
        self.config_dirty = true;
        true
    }

    /// Unfold every section, in both views and of every account. Returns
    /// whether anything was folded.
    pub fn unfold_all(&mut self) -> bool {
        if self.folded.is_empty() {
            return false;
        }
        self.folded.clear();
        self.config_dirty = true;
        true
    }

    /// List only chats with something unread, or everything again. Kept
    /// with the config, as the account shown alone is.
    pub fn set_unread_only(&mut self, value: bool) {
        if self.unread_only != value {
            self.unread_only = value;
            self.config_dirty = true;
        }
    }

    /// Have the unread view list the own section `name` too (where there
    /// is one), or no longer: one section, whatever the others are, so
    /// that two changes in quick succession both count.
    pub fn keep_section_unread(&mut self, name: &str, keep: bool) {
        let kept = self.prefs.unread_sections.iter().any(|kept| kept == name);
        let own = self.sections.iter().any(|section| section.name == name);
        if kept != keep && (own || !keep) {
            self.prefs.keep_section_unread(name, keep);
            self.config_dirty = true;
        }
    }

    /// Show one account alone (its index), or all of them.
    pub fn show_account(&mut self, account: Option<usize>) {
        self.account_filter = account.filter(|account| *account < self.accounts.len());
        self.config_dirty = true;
    }

    /// Put a room into the own section `name` (made if new), or into
    /// none. The error says what is wrong with the name; then nothing
    /// changed. Own sections show in the mixed list only: where rooms and
    /// people were listed apart, a room that really went into one turns
    /// the mixed list on, and the notice returned says so.
    pub fn put_into_section(
        &mut self,
        room: &RoomKey,
        name: Option<&str>,
    ) -> Result<Option<&'static str>, String> {
        let before = self.section_names();
        self.sections.assign(room, name)?;
        self.sections_gone(&before);
        self.config_dirty = true;
        let into_one = name.is_some_and(|name| !name.trim().is_empty());
        if into_one && !self.prefs.mixed_list {
            self.prefs.mixed_list = true;
            return Ok(Some(
                "Your own sections are part of the mixed list; it is on now.",
            ));
        }
        Ok(None)
    }

    /// Move a room one place up or down among the rooms drawn beside it
    /// in its section, which has to be one of the user's own.
    pub fn move_in_section(&mut self, room: &RoomKey, down: bool) -> Moved {
        let Some(entry) = self.rooms.iter().find(|entry| entry.id == *room) else {
            return Moved::NotListed;
        };
        let sidebar = self.sidebar("");
        let title = sidebar.section_of(entry);
        if !self.sections.iter().any(|own| own.name == title) {
            return Moved::NotOwn;
        }
        if self.unread_only {
            return Moved::UnreadView;
        }
        if self.prefs.sort != SortMode::Own {
            self.prefs.sort = SortMode::Own;
            self.config_dirty = true;
            return Moved::OrderTurnedOn;
        }
        // The room drawn above or under it, when that is one of the same
        // section (of the same account, where each has its lines).
        let lines = sidebar.lines();
        let at = lines
            .iter()
            .position(|line| matches!(&line.target, Target::Room(id) if id == room));
        let beside = at
            .and_then(|at| match down {
                true => at.checked_add(1),
                false => at.checked_sub(1),
            })
            .and_then(|at| lines.get(at))
            .and_then(|line| match (&line.row, &line.target) {
                (Row::Room { index }, Target::Room(other))
                    if sidebar.section_of(&self.rooms[*index]) == title =>
                {
                    Some(other.clone())
                }
                _ => None,
            });
        match beside {
            Some(beside) if self.sections.place(room, &beside, down) => {
                self.config_dirty = true;
                Moved::Done
            }
            _ => Moved::Stays,
        }
    }

    /// The rooms the list shows for `query` typed to find a chat by name
    /// (the terminal's filter, Ctrl+K; the screens' "Find a room"), in
    /// its order: what the user sees and goes down, Enter opening the
    /// first. With words, every account's rooms whose name has them,
    /// whatever its case, the folds, the unread view and an account shown
    /// alone set aside ([`Sidebar::rows`]); invitations among them (a
    /// space's too, which opening asks about), joined spaces not. Without,
    /// the list as it is shown.
    pub fn find_rooms(&self, query: &str) -> Vec<&RoomEntry> {
        self.sidebar(query)
            .rows()
            .into_iter()
            .filter_map(|row| match row {
                Row::Room { index } => self.rooms.get(index),
                Row::Header { .. } | Row::Folded { .. } | Row::Account { .. } => None,
            })
            .collect()
    }

    /// The room `by` places below the open one (above, where negative)
    /// among the rooms the list shows (`filter` as in [`Self::sidebar`]),
    /// going round at either end; the first one where the open room is
    /// not listed. Invitations are passed over: opening one asks, and a
    /// second open soon after joins it, so two presses of "next room"
    /// would join a stranger's room. None where no room is listed.
    pub fn neighbour(&self, filter: &str, by: isize) -> Option<RoomKey> {
        let rooms: Vec<&RoomKey> = self
            .find_rooms(filter)
            .into_iter()
            .filter(|room| !room.is_invite)
            .map(|room| &room.id)
            .collect();
        if rooms.is_empty() {
            return None;
        }
        let open = self
            .open_room
            .as_ref()
            .and_then(|open| rooms.iter().position(|room| *room == open));
        let next = match open {
            Some(at) => (at as isize + by).rem_euclid(rooms.len() as isize) as usize,
            None => 0,
        };
        Some(rooms[next].clone())
    }

    /// The next room with something unread after the open one, in the
    /// list's order, going round; the screens' "next unread" beside the
    /// message box. Among all rooms of every account, the folds, the
    /// unread view and an account shown alone set aside: what is unread
    /// is to be read wherever the list keeps it. Never the open room,
    /// and no invitation (opening one asks). None where nothing else is
    /// unread.
    pub fn next_unread(&self) -> Option<&RoomEntry> {
        let rooms = self.rooms_in_order();
        let after = self
            .open_room
            .as_ref()
            .and_then(|open| rooms.iter().position(|room| room.id == *open))
            .map_or(0, |at| at + 1);
        let unread =
            |room: &&&RoomEntry| self.open_room.as_ref() != Some(&room.id) && has_unread(room);
        rooms[after..]
            .iter()
            .chain(&rooms[..after])
            .find(unread)
            .copied()
    }

    /// Every room the list has, in its order, the folds, the unread view
    /// and an account shown alone set aside: what "next unread" and a
    /// pass through the unread chats ([`crate::catch_up`]) go along.
    pub(crate) fn rooms_in_order(&self) -> Vec<&RoomEntry> {
        let folded = Folds::default();
        let listed = Sidebar {
            folded: &folded,
            unread_only: false,
            account_filter: None,
            ..self.sidebar("")
        };
        listed
            .rows()
            .into_iter()
            .filter_map(|row| match row {
                Row::Room { index } => self.rooms.get(index),
                Row::Header { .. } | Row::Folded { .. } | Row::Account { .. } => None,
            })
            .collect()
    }

    /// Pin a room or take its pin away, shown at once; the account's
    /// next list says what the server made of it. Returns whether such a
    /// room is listed (and the server is to be told).
    pub fn set_favourite(&mut self, room: &RoomKey, value: bool) -> bool {
        match self.rooms.iter_mut().find(|entry| entry.id == *room) {
            Some(entry) => {
                entry.favourite = value;
                true
            }
            None => false,
        }
    }

    /// The same for low priority.
    pub fn set_low_priority(&mut self, room: &RoomKey, value: bool) -> bool {
        match self.rooms.iter_mut().find(|entry| entry.id == *room) {
            Some(entry) => {
                entry.low_priority = value;
                true
            }
            None => false,
        }
    }
}

/// Whether a room has something to read for "next unread": something
/// unread, a mention, or the mark "unread". Never an invitation: opening
/// one asks.
pub(crate) fn has_unread(room: &RoomEntry) -> bool {
    !room.is_invite && (room.unread > 0 || room.mentions > 0 || room.marked_unread)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::Account;
    use crate::matrix::SyncStatus;
    use crate::model::{RoomEntry, Section};
    use crate::sections::OwnSections;

    fn room(id: &str) -> RoomEntry {
        RoomEntry {
            id: id.into(),
            name: id.trim_start_matches('!').to_uppercase(),
            ..RoomEntry::default()
        }
    }

    fn account(profile: &str) -> Account {
        Account {
            profile: profile.into(),
            label: profile.into(),
            user_id: format!("@me:{profile}"),
            own_name: None,
            sync: SyncStatus::Online,
            verified: None,
            iserv: false,
        }
    }

    /// One account, the mixed list in the own order; the own section
    /// "Team" holds !a, !b and !c, and !x is in none.
    fn state() -> ClientState {
        let mut state = ClientState::new(vec![account("default")]);
        state.rooms = ["!a", "!b", "!c", "!x"].map(room).into();
        state.sections = OwnSections::new(vec![Section {
            name: "Team".into(),
            rooms: vec!["!a".into(), "!b".into(), "!c".into()],
        }]);
        state.prefs.sort = SortMode::Own;
        state.prefs.mixed_list = true;
        state
    }

    fn team(state: &ClientState) -> Vec<RoomKey> {
        state.sections.iter().next().unwrap().rooms.clone()
    }

    #[test]
    fn the_unread_view_folds_only_what_it_keeps_and_apart_from_the_list() {
        let mut state = state();
        state.rooms[0].unread = 1;
        state.rooms[3].unread = 1;
        let header = |state: &ClientState, at: usize| {
            let line = state.sidebar("").lines()[at].clone();
            match line.target {
                Target::Fold(key) => (key, line.foldable),
                Target::Room(_) => panic!("a header at {at}"),
            }
        };
        let (key, foldable) = header(&state, 0);
        assert_eq!(key, "Team");
        assert!(foldable);
        state.set_unread_only(true);
        assert!(state.config_dirty, "the unread view is kept");
        state.config_dirty = false;
        // A fold of the list of all chats is not the unread view's.
        assert!(!state.fold(&key));
        assert!(state.folded.is_empty() && !state.config_dirty);
        // Nothing kept: only what is unread, which does not fold.
        let lines = state.sidebar("").lines();
        assert!(lines.iter().all(|line| !line.foldable && !line.own));
        let (unread, _) = header(&state, 0);
        assert!(!state.fold(&unread));

        // Team kept: its header folds there, under a key of its own.
        state.keep_section_unread("Team", true);
        let (kept, foldable) = header(&state, 3);
        assert_eq!(kept, ":unread:Team");
        assert!(foldable);
        assert!(state.fold(&kept));
        let lines = state.sidebar("").lines();
        assert!(lines[3].folded);
        // What is unread on top, Team's unread chat (!a) among it, then
        // its header, folded over the ones read.
        let rooms: Vec<&str> = lines.iter().map(|line| line.label.as_str()).collect();
        assert_eq!(rooms, ["UNREAD", "A", "X", "Team"]);
        assert_eq!(
            state.sidebar("").room_fold_key(&state.rooms[1]).as_deref(),
            Some(":unread:Team")
        );
        assert_eq!(state.sidebar("").room_fold_key(&state.rooms[0]), None);
        assert_eq!(state.sidebar("").room_fold_key(&state.rooms[3]), None);

        // The list of all chats is as it was, and folds on its own.
        state.set_unread_only(false);
        assert!(!state.sidebar("").lines()[0].folded);
        assert!(state.fold(&key));
        assert!(state.folded.contains(&key) && state.folded.contains(&kept));
        // A renamed section stays folded in both, a removed one in none.
        let accounts = state.accounts.clone();
        state.folded.rename_section("Team", "Crew", &accounts);
        assert_eq!(state.folded.keys(), [":unread:Crew", "Crew"]);
        state.folded.forget_section("Crew", &accounts);
        assert!(state.folded.is_empty());
    }

    #[test]
    fn a_kept_section_s_unread_chat_is_among_the_unread_ones_until_it_is_read() {
        let mut state = state();
        // Pinned rooms are kept by default: !x is pinned, Team is kept too.
        state.rooms[3].favourite = true;
        state.keep_section_unread("Team", true);
        state.set_unread_only(true);
        let labels = |state: &ClientState| -> Vec<String> {
            state
                .sidebar("")
                .lines()
                .into_iter()
                .map(|line| line.label)
                .collect()
        };
        assert_eq!(labels(&state), ["PINNED", "X", "Team", "A", "B", "C"]);
        // Something new in a pinned room and in one of Team: both up,
        // a mention first; the others stay in their sections.
        state.rooms[3].unread = 1;
        state.rooms[1].mentions = 1;
        assert_eq!(labels(&state), ["UNREAD", "B", "X", "Team", "A", "C"]);
        // Read, the open one too: back where it was.
        state.open_room = Some("!b".into());
        state.rooms[1].mentions = 0;
        assert_eq!(labels(&state), ["UNREAD", "X", "Team", "A", "B", "C"]);
        state.rooms[3].unread = 0;
        assert_eq!(labels(&state), ["PINNED", "X", "Team", "A", "B", "C"]);
    }

    #[test]
    fn a_chat_read_stays_among_the_unread_ones_while_open_and_some_seconds_after() {
        use std::time::{Duration, Instant};
        let mut state = state();
        // Team is kept; !x is in no section.
        state.keep_section_unread("Team", true);
        state.set_unread_only(true);
        let labels = |state: &ClientState| -> Vec<String> {
            state
                .sidebar("")
                .lines()
                .into_iter()
                .map(|line| line.label)
                .collect()
        };
        let told = |state: &mut ClientState, unread: [u64; 4]| {
            let mut rooms = state.rooms.clone();
            for (room, unread) in rooms.iter_mut().zip(unread) {
                room.unread = unread;
            }
            state.set_rooms(rooms);
        };
        // Some seconds ago, as far as the state knows.
        let earlier = |state: &mut ClientState, room: &str, seconds: u64| {
            *state.read_since.get_mut(room).expect("read a moment ago") =
                Instant::now() - Duration::from_secs(seconds);
        };
        told(&mut state, [1, 0, 0, 1]);
        assert_eq!(labels(&state), ["UNREAD", "A", "X", "Team", "B", "C"]);

        // At once (the default): read while open, both stay as long as
        // they are open, the one of a kept section too.
        state.open(&"!a".into());
        told(&mut state, [0, 0, 0, 1]);
        assert_eq!(labels(&state), ["UNREAD", "A", "X", "Team", "B", "C"]);
        assert_eq!(state.lingering_until(), None);
        state.open(&"!x".into());
        assert_eq!(labels(&state), ["UNREAD", "X", "Team", "A", "B", "C"]);
        told(&mut state, [0, 0, 0, 0]);
        state.close();
        assert_eq!(labels(&state), ["Team", "A", "B", "C"]);

        // Ten seconds: they stay that long after they were left.
        state.prefs.unread_linger = 10;
        told(&mut state, [1, 0, 0, 1]);
        state.open(&"!a".into());
        told(&mut state, [0, 0, 0, 1]);
        earlier(&mut state, "!a", 60);
        // Open for a minute: still there, and the time starts on leaving.
        assert_eq!(labels(&state), ["UNREAD", "A", "X", "Team", "B", "C"]);
        state.open(&"!x".into());
        assert_eq!(labels(&state), ["UNREAD", "A", "X", "Team", "B", "C"]);
        let until = state.lingering_until().expect("!a goes in ten seconds");
        assert!(until > Instant::now() + Duration::from_secs(8));
        earlier(&mut state, "!a", 10);
        assert_eq!(labels(&state), ["UNREAD", "X", "Team", "A", "B", "C"]);
        assert_eq!(state.lingering_until(), None);

        // Read without opening it (marked read): from then.
        told(&mut state, [0, 1, 0, 1]);
        told(&mut state, [0, 0, 0, 1]);
        assert_eq!(labels(&state), ["UNREAD", "B", "X", "Team", "A", "C"]);
        // Something new again: unread as any other, and no time runs.
        told(&mut state, [0, 2, 0, 1]);
        assert!(!state.read_since.contains_key("!b"));
        // A read chat that is only opened was never among them.
        state.open(&"!c".into());
        assert_eq!(labels(&state), ["UNREAD", "B", "X", "Team", "A", "C"]);
        // A time too long for the clock (written into the config by
        // hand): they stay, and no time to wake up for.
        state.prefs.unread_linger = u64::MAX;
        assert_eq!(state.lingering_until(), None);
        assert_eq!(labels(&state), ["UNREAD", "B", "X", "Team", "A", "C"]);
    }

    #[test]
    fn unfolding_all_unfolds_both_views_and_is_kept_only_when_something_was_folded() {
        let mut state = state();
        state.rooms[0].unread = 1;
        assert!(state.fold("Team"));
        state.keep_section_unread("Team", true);
        state.set_unread_only(true);
        assert!(state.fold(":unread:Team"));
        state.config_dirty = false;
        assert!(state.unfold_all());
        assert!(state.folded.is_empty() && state.config_dirty);
        state.config_dirty = false;
        assert!(!state.unfold_all());
        assert!(!state.config_dirty);
    }

    #[test]
    fn a_subsection_the_unread_view_keeps_shows_under_a_parent_folded_in_the_list() {
        let mut state = ClientState::new(vec![account("default")]);
        state.rooms = ["!a", "!b"].map(room).into();
        state.sections = OwnSections::new(vec![
            Section {
                name: "Work".into(),
                rooms: vec!["!a".into()],
            },
            Section {
                name: "Work/Urgent".into(),
                rooms: vec!["!b".into()],
            },
        ]);
        state.prefs.mixed_list = true;
        assert!(state.fold("Work"));
        state.keep_section_unread("Work/Urgent", true);
        state.set_unread_only(true);
        let lines = state.sidebar("").lines();
        let shown: Vec<(&str, bool, bool)> = lines
            .iter()
            .map(|line| (line.label.as_str(), line.folded, line.foldable))
            .collect();
        assert_eq!(
            shown,
            [
                ("Work", false, false),
                ("Urgent", false, true),
                ("B", false, false),
            ]
        );
    }

    #[test]
    fn an_account_in_iserv_mode_lists_no_spaces() {
        let mut state = ClientState::new(vec![account("default"), account("school")]);
        state.prefs.spaces = true;
        let mut ours = room("!a");
        ours.space = "Club".into();
        let mut school = room("school/!s");
        school.account = 1;
        school.space = "Grade 7".into();
        state.rooms = vec![ours, school];
        let titles = |state: &ClientState| -> Vec<String> {
            state
                .sidebar("")
                .lines()
                .into_iter()
                .filter(|line| matches!(line.target, Target::Fold(_)))
                .map(|line| line.label.split(" · ").next().unwrap().to_owned())
                .collect()
        };
        assert!(titles(&state).iter().any(|title| title.contains("Grade 7")));
        assert!(state.set_iserv(1, true));
        assert!(state.config_dirty);
        let shown = titles(&state);
        assert!(
            shown.iter().any(|title| title.contains("Club")),
            "{shown:?}"
        );
        assert!(
            !shown.iter().any(|title| title.contains("Grade 7")),
            "{shown:?}"
        );
        assert_eq!(
            state.room_features(&RoomKey::from("school/!s")),
            crate::features::Features::ISERV
        );
        assert_eq!(
            state.room_features(&RoomKey::from("!a")),
            crate::features::Features::ALL
        );
    }

    #[test]
    fn a_section_that_goes_with_its_last_room_takes_its_fold_and_unread_pick_along() {
        let mut state = state();
        state
            .put_into_section(&RoomKey::from("!x"), Some("Solo"))
            .unwrap();
        state.keep_section_unread("Solo", true);
        assert!(state.fold("Solo"));
        // Its only room moves out: it goes, and so does what was kept of it.
        state
            .put_into_section(&RoomKey::from("!x"), Some("Team"))
            .unwrap();
        assert!(state.prefs.unread_sections.is_empty());
        assert!(state.folded.is_empty());
        // Team keeps its own.
        assert!(state.fold("Team"));
        state
            .put_into_section(&RoomKey::from("!x"), Some("Solo"))
            .unwrap();
        assert_eq!(state.folded.keys(), ["Team"]);
        // A new section of the old name starts unfolded, out of the
        // unread view.
        let lines = state.sidebar("").lines();
        let solo = lines.iter().find(|line| line.label == "Solo").unwrap();
        assert!(!solo.folded);
    }

    #[test]
    fn a_section_is_kept_in_the_unread_view_one_at_a_time() {
        let mut state = state();
        state.prefs.unread_sections = vec!["Gone".into()];
        state.keep_section_unread("Team", true);
        assert_eq!(state.prefs.unread_sections, ["Gone", "Team"]);
        assert!(state.config_dirty);
        // Said twice (a screen that had not heard of the first yet): once.
        state.config_dirty = false;
        state.keep_section_unread("Team", true);
        assert_eq!(state.prefs.unread_sections, ["Gone", "Team"]);
        assert!(!state.config_dirty);
        // No section of that name: not kept, but taken out.
        state.keep_section_unread("Nowhere", true);
        assert_eq!(state.prefs.unread_sections, ["Gone", "Team"]);
        state.keep_section_unread("Gone", false);
        state.keep_section_unread("Team", false);
        assert!(state.prefs.unread_sections.is_empty());
    }

    #[test]
    fn a_room_moves_among_the_rooms_of_its_own_section_only() {
        let mut state = state();
        let lines = state.sidebar("").lines();
        let own: Vec<bool> = lines
            .iter()
            .filter(|line| matches!(line.row, Row::Room { .. }))
            .map(|line| line.own)
            .collect();
        assert_eq!(own, [true, true, true, false]);

        assert_eq!(
            state.move_in_section(&RoomKey::from("!a"), true),
            Moved::Done
        );
        assert_eq!(team(&state), ["!b", "!a", "!c"]);
        assert!(state.config_dirty);
        assert_eq!(
            state.move_in_section(&RoomKey::from("!b"), false),
            Moved::Stays
        );
        assert_eq!(
            state.move_in_section(&RoomKey::from("!c"), true),
            Moved::Stays
        );
        assert_eq!(
            state.move_in_section(&RoomKey::from("!c"), false),
            Moved::Done
        );
        assert_eq!(team(&state), ["!b", "!c", "!a"]);

        assert_eq!(
            state.move_in_section(&RoomKey::from("!x"), true),
            Moved::NotOwn
        );
        assert_eq!(
            state.move_in_section(&RoomKey::from("!gone"), true),
            Moved::NotListed
        );
        state.unread_only = true;
        assert_eq!(
            state.move_in_section(&RoomKey::from("!a"), false),
            Moved::UnreadView
        );
        assert_eq!(team(&state), ["!b", "!c", "!a"]);
    }

    #[test]
    fn the_first_move_only_turns_the_own_order_on() {
        let mut state = state();
        state.prefs.sort = SortMode::Recent;
        assert_eq!(
            state.move_in_section(&RoomKey::from("!a"), true),
            Moved::OrderTurnedOn
        );
        assert_eq!(state.prefs.sort, SortMode::Own);
        assert_eq!(team(&state), ["!a", "!b", "!c"]);
        assert_eq!(
            state.move_in_section(&RoomKey::from("!a"), true),
            Moved::Done
        );
    }

    #[test]
    fn a_room_put_into_a_section_turns_the_mixed_list_on_and_looking_does_not() {
        let mut state = state();
        state.prefs.mixed_list = false;
        // Taking a room out of its section, or a name that is none,
        // leaves the list as it is.
        assert_eq!(state.put_into_section(&RoomKey::from("!a"), None), Ok(None));
        assert!(
            state
                .put_into_section(&RoomKey::from("!a"), Some("a/b/c"))
                .is_err()
        );
        assert!(!state.prefs.mixed_list);
        let notice = state
            .put_into_section(&RoomKey::from("!x"), Some("Team"))
            .unwrap();
        assert!(notice.is_some_and(|notice| notice.contains("mixed list")));
        assert!(state.prefs.mixed_list);
        assert_eq!(
            state.put_into_section(&RoomKey::from("!a"), Some("Team")),
            Ok(None)
        );
    }

    #[test]
    fn one_account_is_shown_alone_only_if_there_is_such_an_account() {
        let mut state = state();
        state.accounts.push(account("work"));
        state.show_account(Some(1));
        assert_eq!(state.account_filter, Some(1));
        state.show_account(Some(2));
        assert_eq!(state.account_filter, None);
    }

    #[test]
    fn a_pin_shows_at_once() {
        let mut state = state();
        assert!(state.set_favourite(&RoomKey::from("!a"), true));
        assert!(state.rooms[0].favourite);
        assert!(state.set_low_priority(&RoomKey::from("!a"), true));
        assert!(state.rooms[0].low_priority);
        assert!(!state.set_favourite(&RoomKey::from("!gone"), true));
    }

    #[test]
    fn a_room_is_found_by_name_in_the_lists_order_past_folds_and_views() {
        let mut state = state();
        // Listed: Team (!a, !b, !c), then !x.
        for (room, name) in
            state
                .rooms
                .iter_mut()
                .zip(["Lunch", "Board", "lunch club", "Late Lunch"])
        {
            room.name = name.into();
        }
        let mut space = room("!s");
        space.name = "Lunch space".into();
        space.is_space = true;
        let mut invited = room("!i");
        invited.name = "Lunch invitation".into();
        invited.is_space = true;
        invited.is_invite = true;
        state.rooms.extend([space, invited]);
        let found = |state: &ClientState, query: &str| -> Vec<RoomKey> {
            state
                .find_rooms(query)
                .into_iter()
                .map(|room| room.id.clone())
                .collect()
        };
        // Invitations first, as the list has them; the joined space not.
        assert_eq!(found(&state, ""), ["!i", "!a", "!b", "!c", "!x"]);
        assert_eq!(found(&state, " LUNCH "), ["!i", "!a", "!c", "!x"]);
        // A folded section hides its rooms from the list, not from a
        // search by name; nor does the unread view.
        let team = state
            .sidebar("")
            .lines()
            .into_iter()
            .find(|line| line.label.eq_ignore_ascii_case("team"))
            .map(|line| line.target)
            .unwrap();
        let Target::Fold(key) = team else {
            panic!("Team folds")
        };
        assert!(state.fold(&key));
        assert_eq!(found(&state, ""), ["!i", "!x"]);
        assert_eq!(found(&state, "lunch"), ["!i", "!a", "!c", "!x"]);
        state.set_unread_only(true);
        assert_eq!(found(&state, ""), ["!i"]);
        assert_eq!(found(&state, "lunch"), ["!i", "!a", "!c", "!x"]);
    }

    #[test]
    fn a_room_is_found_by_its_name_typed_without_the_marks_of_its_letters() {
        let mut state = state();
        state.rooms[3].name = "Café Müller".into();
        let found = |state: &ClientState, query: &str| -> Vec<String> {
            state
                .find_rooms(query)
                .into_iter()
                .map(|room| room.id.as_str().to_owned())
                .collect()
        };
        assert_eq!(found(&state, "cafe"), ["!x"]);
        assert_eq!(found(&state, "mueller"), ["!x"]);
        assert_eq!(found(&state, "MULLER"), ["!x"]);
        let targets: Vec<&str> = state
            .forward_targets("cafe mul")
            .into_iter()
            .map(|room| room.id.as_str())
            .collect();
        assert_eq!(targets, ["!x"]);
    }

    #[test]
    fn the_next_room_goes_round_and_passes_over_invitations() {
        let mut state = state();
        // Listed: Team (!a, !b, !c), then !x, which is an invitation.
        state.rooms[3].is_invite = true;
        // Nothing open: the first.
        assert_eq!(
            state.neighbour("", 1).as_ref().map(RoomKey::as_str),
            Some("!a")
        );
        state.open_room = Some("!b".into());
        assert_eq!(
            state.neighbour("", 1).as_ref().map(RoomKey::as_str),
            Some("!c")
        );
        assert_eq!(
            state.neighbour("", -1).as_ref().map(RoomKey::as_str),
            Some("!a")
        );
        // Past the end: round to the first, never onto the invitation.
        state.open_room = Some("!c".into());
        assert_eq!(
            state.neighbour("", 1).as_ref().map(RoomKey::as_str),
            Some("!a")
        );
        state.open_room = Some("!a".into());
        assert_eq!(
            state.neighbour("", -1).as_ref().map(RoomKey::as_str),
            Some("!c")
        );
        // The invitation open (asked about): the first room.
        state.open_room = Some("!x".into());
        assert_eq!(
            state.neighbour("", 1).as_ref().map(RoomKey::as_str),
            Some("!a")
        );
        // Among what the filter leaves.
        state.open_room = Some("!a".into());
        assert_eq!(
            state.neighbour("c", 1).as_ref().map(RoomKey::as_str),
            Some("!c")
        );
        // Only invitations: none.
        for room in &mut state.rooms {
            room.is_invite = true;
        }
        assert_eq!(state.neighbour("", 1), None);
    }

    #[test]
    fn the_next_unread_room_is_looked_for_past_folds_and_goes_round() {
        let mut state = state();
        let next =
            |state: &ClientState| state.next_unread().map(|room| room.id.as_str().to_owned());
        // Listed: Team (!a, !b, !c), then !x. Nothing unread: none.
        for room in &mut state.rooms {
            (room.unread, room.mentions, room.marked_unread) = (0, 0, false);
        }
        assert_eq!(next(&state), None);
        let at = |state: &ClientState, id: &str| {
            state
                .rooms
                .iter()
                .position(|room| room.id.as_str() == id)
                .unwrap()
        };
        let (a, c, x) = (at(&state, "!a"), at(&state, "!c"), at(&state, "!x"));
        state.rooms[a].unread = 2;
        state.rooms[c].marked_unread = true;
        // Nothing open: the first; from !a on: the one after it, then round.
        assert_eq!(next(&state).as_deref(), Some("!a"));
        state.open_room = Some("!a".into());
        assert_eq!(next(&state).as_deref(), Some("!c"));
        state.open_room = Some("!c".into());
        assert_eq!(next(&state).as_deref(), Some("!a"));
        // The open room alone is unread: none.
        state.rooms[a].unread = 0;
        assert_eq!(next(&state), None);
        // An invitation is passed over, a mention counts.
        state.rooms[x].mentions = 1;
        state.rooms[x].is_invite = true;
        assert_eq!(next(&state), None);
        state.rooms[x].is_invite = false;
        assert_eq!(next(&state).as_deref(), Some("!x"));
        // A folded section and the unread view do not hide it.
        state.rooms[a].unread = 1;
        state.open_room = Some("!x".into());
        let team = state
            .sidebar("")
            .lines()
            .into_iter()
            .find(|line| line.label.eq_ignore_ascii_case("team"))
            .map(|line| line.target)
            .unwrap();
        let Target::Fold(key) = team else {
            panic!("Team folds")
        };
        assert!(state.fold(&key));
        assert_eq!(next(&state).as_deref(), Some("!a"));
        state.set_unread_only(true);
        assert_eq!(next(&state).as_deref(), Some("!a"));
    }
}

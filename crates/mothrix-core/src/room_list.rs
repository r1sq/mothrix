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
use crate::sidebar::{Row, Sidebar, Target};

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
            open_room: self.open_room.as_deref(),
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
        room: &str,
        name: Option<&str>,
    ) -> Result<Option<&'static str>, String> {
        self.sections.assign(room, name)?;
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
    pub fn move_in_section(&mut self, room: &str, down: bool) -> Moved {
        let Some(entry) = self.rooms.iter().find(|entry| entry.id == room) else {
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
    pub fn neighbour(&self, filter: &str, by: isize) -> Option<String> {
        let rooms: Vec<&str> = self
            .find_rooms(filter)
            .into_iter()
            .filter(|room| !room.is_invite)
            .map(|room| room.id.as_str())
            .collect();
        if rooms.is_empty() {
            return None;
        }
        let open = self
            .open_room
            .as_deref()
            .and_then(|open| rooms.iter().position(|room| *room == open));
        let next = match open {
            Some(at) => (at as isize + by).rem_euclid(rooms.len() as isize) as usize,
            None => 0,
        };
        Some(rooms[next].to_owned())
    }

    /// Pin a room or take its pin away, shown at once; the account's
    /// next list says what the server made of it. Returns whether such a
    /// room is listed (and the server is to be told).
    pub fn set_favourite(&mut self, room: &str, value: bool) -> bool {
        match self.rooms.iter_mut().find(|entry| entry.id == room) {
            Some(entry) => {
                entry.favourite = value;
                true
            }
            None => false,
        }
    }

    /// The same for low priority.
    pub fn set_low_priority(&mut self, room: &str, value: bool) -> bool {
        match self.rooms.iter_mut().find(|entry| entry.id == room) {
            Some(entry) => {
                entry.low_priority = value;
                true
            }
            None => false,
        }
    }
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

    fn team(state: &ClientState) -> Vec<String> {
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
        let (kept, foldable) = header(&state, 0);
        assert_eq!(kept, ":unread:Team");
        assert!(foldable);
        assert!(state.fold(&kept));
        let lines = state.sidebar("").lines();
        assert!(lines[0].folded);
        // Folded: its header, then what else is unread (!x).
        let rooms: Vec<&str> = lines.iter().map(|line| line.label.as_str()).collect();
        assert_eq!(rooms, ["Team", "UNREAD", "X"]);
        assert_eq!(
            state.sidebar("").room_fold_key(&state.rooms[0]).as_deref(),
            Some(":unread:Team")
        );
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

        assert_eq!(state.move_in_section("!a", true), Moved::Done);
        assert_eq!(team(&state), ["!b", "!a", "!c"]);
        assert!(state.config_dirty);
        assert_eq!(state.move_in_section("!b", false), Moved::Stays);
        assert_eq!(state.move_in_section("!c", true), Moved::Stays);
        assert_eq!(state.move_in_section("!c", false), Moved::Done);
        assert_eq!(team(&state), ["!b", "!c", "!a"]);

        assert_eq!(state.move_in_section("!x", true), Moved::NotOwn);
        assert_eq!(state.move_in_section("!gone", true), Moved::NotListed);
        state.unread_only = true;
        assert_eq!(state.move_in_section("!a", false), Moved::UnreadView);
        assert_eq!(team(&state), ["!b", "!c", "!a"]);
    }

    #[test]
    fn the_first_move_only_turns_the_own_order_on() {
        let mut state = state();
        state.prefs.sort = SortMode::Recent;
        assert_eq!(state.move_in_section("!a", true), Moved::OrderTurnedOn);
        assert_eq!(state.prefs.sort, SortMode::Own);
        assert_eq!(team(&state), ["!a", "!b", "!c"]);
        assert_eq!(state.move_in_section("!a", true), Moved::Done);
    }

    #[test]
    fn a_room_put_into_a_section_turns_the_mixed_list_on_and_looking_does_not() {
        let mut state = state();
        state.prefs.mixed_list = false;
        // Taking a room out of its section, or a name that is none,
        // leaves the list as it is.
        assert_eq!(state.put_into_section("!a", None), Ok(None));
        assert!(state.put_into_section("!a", Some("a/b/c")).is_err());
        assert!(!state.prefs.mixed_list);
        let notice = state.put_into_section("!x", Some("Team")).unwrap();
        assert!(notice.is_some_and(|notice| notice.contains("mixed list")));
        assert!(state.prefs.mixed_list);
        assert_eq!(state.put_into_section("!a", Some("Team")), Ok(None));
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
        assert!(state.set_favourite("!a", true));
        assert!(state.rooms[0].favourite);
        assert!(state.set_low_priority("!a", true));
        assert!(state.rooms[0].low_priority);
        assert!(!state.set_favourite("!gone", true));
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
        let found = |state: &ClientState, query: &str| -> Vec<String> {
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
    fn the_next_room_goes_round_and_passes_over_invitations() {
        let mut state = state();
        // Listed: Team (!a, !b, !c), then !x, which is an invitation.
        state.rooms[3].is_invite = true;
        // Nothing open: the first.
        assert_eq!(state.neighbour("", 1).as_deref(), Some("!a"));
        state.open_room = Some("!b".into());
        assert_eq!(state.neighbour("", 1).as_deref(), Some("!c"));
        assert_eq!(state.neighbour("", -1).as_deref(), Some("!a"));
        // Past the end: round to the first, never onto the invitation.
        state.open_room = Some("!c".into());
        assert_eq!(state.neighbour("", 1).as_deref(), Some("!a"));
        state.open_room = Some("!a".into());
        assert_eq!(state.neighbour("", -1).as_deref(), Some("!c"));
        // The invitation open (asked about): the first room.
        state.open_room = Some("!x".into());
        assert_eq!(state.neighbour("", 1).as_deref(), Some("!a"));
        // Among what the filter leaves.
        state.open_room = Some("!a".into());
        assert_eq!(state.neighbour("c", 1).as_deref(), Some("!c"));
        // Only invitations: none.
        for room in &mut state.rooms {
            room.is_invite = true;
        }
        assert_eq!(state.neighbour("", 1), None);
    }
}

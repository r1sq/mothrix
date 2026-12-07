// SPDX-License-Identifier: MPL-2.0

//! What the user does to the room list, alike in every front end: folding
//! a section, the unread view, one account shown alone, a room put into
//! an own section or moved among that section's rooms, a pin. Each with
//! its rule; a front end maps a key, a click or an action onto one of
//! these and words what came of it.

use crate::client_state::ClientState;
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
    /// [`Target::Fold`]). The unread view folds nothing: it lists what is
    /// unread, and a fold made there would only show in the other view.
    /// Returns whether it did.
    pub fn fold(&mut self, key: &str) -> bool {
        if self.unread_only {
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
    fn the_unread_view_folds_nothing_and_says_so_on_its_lines() {
        let mut state = state();
        state.rooms[0].unread = 1;
        let key = match &state.sidebar("").lines()[0].target {
            Target::Fold(key) => key.clone(),
            Target::Room(_) => panic!("a header comes first"),
        };
        assert!(state.sidebar("").lines()[0].foldable);
        state.set_unread_only(true);
        assert!(state.config_dirty, "the unread view is kept");
        state.config_dirty = false;
        assert!(!state.fold(&key));
        assert!(state.folded.is_empty() && !state.config_dirty);
        let lines = state.sidebar("").lines();
        assert!(lines.iter().all(|line| !line.foldable && !line.own));

        state.set_unread_only(false);
        assert!(state.fold(&key));
        assert!(state.folded.contains(&key) && state.config_dirty);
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
}

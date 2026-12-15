// SPDX-License-Identifier: MPL-2.0

//! Which rooms the room list shows, under which headings and in which
//! order: invites, favourites, the user's own sections, spaces, people,
//! rooms, low priority; folding, the account filter, the "only unread"
//! view and a typed filter. The terminal and the iPhone app list the same.
//!
//! How fold state is keyed (per account, when there are several) is
//! decided here alone: [`Folds`].

use std::collections::HashSet;

use crate::{
    accounts::Account,
    model::{RoomEntry, Section},
    prefs::{Prefs, SortMode},
    room_key::RoomKey,
    sections::{label, parent_name},
};

/// Which sections and accounts of the room list are folded, by fold key.
/// Kept per device. A section's key is its title, with `profile:` in
/// front when there are several accounts (each folds its own); an
/// account's rooms fold under `@profile`; a section the unread view
/// keeps folds there under `:unread:` and its title, apart from the list
/// of all chats (no profile is empty or has a `:`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folds(HashSet<String>);

/// What a section's fold key in the unread view begins with.
const UNREAD_PREFIX: &str = ":unread:";

impl Folds {
    /// The fold keys as the config file keeps them.
    pub fn new(keys: impl IntoIterator<Item = String>) -> Self {
        Self(keys.into_iter().collect())
    }

    pub fn contains(&self, key: &str) -> bool {
        self.0.contains(key)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Fold what is kept under `key`, or unfold it.
    pub fn toggle(&mut self, key: &str) {
        if !self.0.remove(key) {
            self.0.insert(key.to_owned());
        }
    }

    /// Unfold everything.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// The keys, sorted, for the config file.
    pub fn keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.0.iter().cloned().collect();
        keys.sort();
        keys
    }

    fn section_key(profile: Option<&str>, title: &str) -> String {
        match profile {
            Some(profile) => format!("{profile}:{title}"),
            None => title.to_owned(),
        }
    }

    fn account_key(profile: &str) -> String {
        format!("@{profile}")
    }

    /// A section's key in the unread view, whose sections are those of
    /// all accounts at once.
    fn unread_key(title: &str) -> String {
        format!("{UNREAD_PREFIX}{title}")
    }

    /// Whether `key` folds a section of the unread view.
    pub fn is_unread_key(key: &str) -> bool {
        key.starts_with(UNREAD_PREFIX)
    }

    /// Every key a section can be folded under: alone, under each
    /// account, and in the unread view.
    fn section_keys(title: &str, accounts: &[Account]) -> Vec<String> {
        std::iter::once(None)
            .chain(
                accounts
                    .iter()
                    .map(|account| Some(account.profile.as_str())),
            )
            .map(|profile| Self::section_key(profile, title))
            .chain(std::iter::once(Self::unread_key(title)))
            .collect()
    }

    /// A section got a new name: where it was folded, it stays folded.
    pub(crate) fn rename_section(&mut self, from: &str, to: &str, accounts: &[Account]) {
        let renamed = Self::section_keys(to, accounts);
        for (old, new) in Self::section_keys(from, accounts).iter().zip(renamed) {
            if self.0.remove(old) {
                self.0.insert(new);
            }
        }
    }

    /// A section is gone: so is its fold state.
    pub(crate) fn forget_section(&mut self, name: &str, accounts: &[Account]) {
        for key in Self::section_keys(name, accounts) {
            self.0.remove(&key);
        }
    }

    /// An account is gone (signed out), or its profile's name goes to
    /// another one: what was folded for it is not folded for the next
    /// account of that name. Returns whether anything was.
    pub fn forget_profile(&mut self, profile: &str) -> bool {
        let before = self.0.len();
        let sections = Self::section_key(Some(profile), "");
        let account = Self::account_key(profile);
        self.0
            .retain(|key| *key != account && !key.starts_with(&sections));
        self.0.len() != before
    }
}

/// One line of the room list.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Row {
    Header {
        title: String,
    },
    /// A folded section: its header with what is inside.
    Folded {
        title: String,
        rooms: usize,
        unread: usize,
        mentions: usize,
    },
    /// Index into the rooms.
    Room {
        index: usize,
    },
    /// The line above the rooms of an account (index into the accounts),
    /// when several are shown together.
    Account {
        index: usize,
    },
}

/// What a click on a line does.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "type", content = "key", rename_all = "snake_case")]
pub enum Target {
    /// Fold or unfold what is kept under this fold key.
    Fold(String),
    /// Open the room with this key.
    Room(RoomKey),
}

/// One line of the room list, ready to draw.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Line {
    pub row: Row,
    /// The section, account or room name (a subsection without its
    /// parent's name).
    pub label: String,
    /// A subsection, or a room in one.
    pub indent: bool,
    /// Unread messages and mentions in it.
    pub unread: usize,
    pub mentions: usize,
    /// A folded section or account.
    pub folded: bool,
    /// A header that folds: in the unread view only those of the sections
    /// it keeps (pinned rooms, own sections picked for it).
    pub foldable: bool,
    /// A room in one of the user's own sections, which keep an order of
    /// their rooms: it can be moved among them (not in the unread view,
    /// which has its own order).
    pub own: bool,
    /// A pass through its unread chats can be begun from it
    /// ([`crate::catch_up`]): an account's line, or the header of one of
    /// the user's own sections (`row`'s title is its name).
    pub catch_up: bool,
    pub target: Target,
}

/// What the room list is made from.
pub struct Sidebar<'a> {
    pub rooms: &'a [RoomEntry],
    pub accounts: &'a [Account],
    /// The user's own sections, shown in the mixed list.
    pub sections: &'a [Section],
    pub prefs: &'a Prefs,
    pub folded: &'a Folds,
    /// What is typed into the filter.
    pub filter: &'a str,
    /// Only chats with something unread.
    pub unread_only: bool,
    /// The account shown alone, if any.
    pub account_filter: Option<usize>,
    /// The open room stays in the unread view once it has been read.
    pub open_room: Option<&'a RoomKey>,
    /// The rooms read a moment ago, which stay among the unread ones of
    /// the unread view for now ([`crate::client_state::ClientState::lingering`]).
    pub lingering: Vec<&'a RoomKey>,
}

impl Sidebar<'_> {
    /// A name is being typed to find a chat by. That looks through all
    /// chats, whatever the list is narrowed to otherwise: the unread view
    /// and a single account's list are for reading, and a chat that is
    /// looked for by name is as often one of the others.
    fn finding(&self) -> bool {
        !self.filter.trim().is_empty()
    }

    /// The unread view is what is shown.
    fn unread_view(&self) -> bool {
        self.unread_only && !self.finding()
    }

    /// The one account whose chats are shown.
    fn one_account(&self) -> Option<usize> {
        self.account_filter.filter(|_| !self.finding())
    }

    /// The room list as it is drawn, line by line.
    pub fn lines(&self) -> Vec<Line> {
        // Section headers fold for the account they are under; the unread
        // view mixes the accounts.
        let mut account = self
            .one_account()
            .filter(|_| self.accounts.len() > 1 && !self.unread_view());
        self.rows()
            .into_iter()
            .map(|row| {
                if let Row::Account { index } = row {
                    account = Some(index);
                }
                self.line(row, account)
            })
            .collect()
    }

    fn line(&self, row: Row, account: Option<usize>) -> Line {
        let section = |title: &str, unread: usize, mentions: usize, folded: bool| Line {
            row: row.clone(),
            label: label(title).to_owned(),
            indent: parent_name(title).is_some(),
            unread,
            mentions,
            folded,
            foldable: !self.unread_view() || self.kept(title),
            own: false,
            catch_up: self.prefs.mixed_list && self.sections.iter().any(|own| own.name == title),
            target: Target::Fold(self.section_fold_key(account, title)),
        };
        match &row {
            Row::Header { title } => section(title, 0, 0, false),
            Row::Folded {
                title,
                unread,
                mentions,
                ..
            } => section(title, *unread, *mentions, true),
            Row::Account { index } => {
                let key = self.account_fold_key(*index);
                let (unread, mentions) = self.account_unread(*index);
                Line {
                    label: self.accounts[*index].label.clone(),
                    indent: false,
                    unread,
                    mentions,
                    folded: self.folded.contains(&key),
                    foldable: !self.unread_view(),
                    own: false,
                    catch_up: true,
                    target: Target::Fold(key),
                    row,
                }
            }
            Row::Room { index } => {
                let room = &self.rooms[*index];
                // The unread view mixes the accounts: say whose it is.
                let label = if self.unread_view() && self.accounts.len() > 1 {
                    let account = &self.accounts[room.account.min(self.accounts.len() - 1)];
                    format!("{} · {}", room.name, account.label)
                } else {
                    room.name.clone()
                };
                let section = self.section_of(room);
                Line {
                    label,
                    indent: section.contains('/')
                        && (!self.unread_view() || self.under_kept(room, &section)),
                    unread: room.unread as usize,
                    mentions: room.mentions as usize,
                    folded: false,
                    foldable: false,
                    own: !self.unread_view() && self.sections.iter().any(|own| own.name == section),
                    catch_up: false,
                    target: Target::Room(room.id.clone()),
                    row,
                }
            }
        }
    }

    /// Unread messages and mentions in all rooms of an account.
    pub fn account_unread(&self, account: usize) -> (usize, usize) {
        self.rooms
            .iter()
            .filter(|room| room.account == account)
            .fold((0, 0), |(unread, mentions), room| {
                (
                    unread + room.unread as usize,
                    mentions + room.mentions as usize,
                )
            })
    }

    /// The lines in display order, each section under a header, narrowed
    /// by the filter when one is typed. Folded sections show only their
    /// header, except while filtering; a folded section hides its
    /// subsections with it. With several accounts, each one's rooms come
    /// under a line of their own, unless only one account is shown.
    pub fn rows(&self) -> Vec<Row> {
        let needle = crate::fold::fold(self.filter.trim());
        if self.unread_view() {
            return self.unread_rows(&needle);
        }
        let listed = |account: Option<usize>| -> Vec<(usize, String)> {
            self.rooms
                .iter()
                .enumerate()
                .filter(|(_, room)| !room.is_space || room.is_invite)
                .filter(|(_, room)| account.is_none_or(|account| room.account == account))
                .filter(|(_, room)| needle.is_empty() || crate::fold::has(&room.name, &needle))
                .map(|(index, room)| (index, self.section_of(room)))
                .collect()
        };
        if self.accounts.len() < 2 {
            return self.section_rows(&listed(None), None, &needle, true);
        }
        if let Some(account) = self.one_account() {
            return self.section_rows(&listed(Some(account)), Some(account), &needle, true);
        }
        let mut rows = Vec::new();
        for account in 0..self.accounts.len() {
            let listed = listed(Some(account));
            // While filtering, accounts without a match stay out of the way.
            if listed.is_empty() && !needle.is_empty() {
                continue;
            }
            rows.push(Row::Account { index: account });
            if needle.is_empty() && self.folded.contains(&self.account_fold_key(account)) {
                continue;
            }
            rows.extend(self.section_rows(&listed, Some(account), &needle, true));
        }
        rows
    }

    /// The unread view: first one list of what is unread, from all
    /// accounts and sections, mentions first; then the sections it keeps
    /// (pinned, own ones picked), whole and as in the list, across all
    /// accounts. The open room stays, so that it does not vanish
    /// from under the cursor once it has been read.
    fn unread_rows(&self, needle: &str) -> Vec<Row> {
        let shown = self
            .rooms
            .iter()
            .enumerate()
            .filter(|(_, room)| !room.is_space || room.is_invite)
            .filter(|(_, room)| needle.is_empty() || crate::fold::has(&room.name, needle));
        let mut kept = Vec::new();
        let mut unread = Vec::new();
        for (index, room) in shown {
            let section = self.section_of(room);
            if self.under_kept(room, &section) {
                kept.push((index, section));
            } else if room.unread > 0
                || room.mentions > 0
                || room.is_invite
                || self.open_room == Some(&room.id)
                || self.lingering.contains(&&room.id)
            {
                unread.push(index);
            }
        }
        let mut rows = Vec::new();
        unread.sort_by_key(|index| self.rooms[*index].mentions == 0);
        if !unread.is_empty() {
            rows.push(Row::Header {
                title: "UNREAD".to_owned(),
            });
            rows.extend(unread.into_iter().map(|index| Row::Room { index }));
        }
        // Under them, as in the list, folded apart from it.
        rows.extend(self.section_rows(&kept, None, needle, true));
        rows
    }

    /// Whether the unread view lists `room` under the header of its
    /// section `title`, which it keeps: while the room is read. One with
    /// something new is among the unread ones, and back in its section
    /// once it is read and no longer lingers (there it stays listed, open
    /// or not).
    fn under_kept(&self, room: &RoomEntry, title: &str) -> bool {
        self.kept(title)
            && room.unread == 0
            && room.mentions == 0
            && !self.lingering.contains(&&room.id)
    }

    /// Whether the unread view lists the section `title` whole: pinned
    /// rooms when the switch says so, own sections (in the mixed list,
    /// where they are) as picked.
    fn kept(&self, title: &str) -> bool {
        if title == "PINNED" {
            return self.prefs.unread_pinned;
        }
        self.prefs.mixed_list
            && self.sections.iter().any(|section| section.name == title)
            && self.prefs.unread_keeps_section(title)
    }

    /// The title of the section a room is listed in. Own sections (mixed
    /// list) come before the space a room is in.
    pub fn section_of(&self, room: &RoomEntry) -> String {
        let own = || {
            self.sections
                .iter()
                .find(|section| section.rooms.contains(&room.id))
                .map(|section| section.name.clone())
        };
        let space = || self.in_space(room).then(|| room.space.clone());
        if room.is_invite {
            "INVITES".to_owned()
        } else if room.favourite {
            "PINNED".to_owned()
        } else if room.low_priority {
            "LOW PRIORITY".to_owned()
        } else if self.prefs.mixed_list {
            own().or_else(space).unwrap_or_else(|| "CHATS".to_owned())
        } else if let Some(space) = space() {
            space
        } else if room.is_dm {
            "PEOPLE".to_owned()
        } else {
            "ROOMS".to_owned()
        }
    }

    /// Whether `room` is listed under the space it is in: where spaces are
    /// shown, and its account's server has them (not in IServ mode).
    fn in_space(&self, room: &RoomEntry) -> bool {
        self.prefs.spaces
            && !room.space.is_empty()
            && self
                .accounts
                .get(room.account)
                .is_none_or(|account| account.features().spaces)
    }

    /// The name the fold state of a section is kept under. With several
    /// accounts each has its own, so that folding "CHATS" of one leaves
    /// the others open.
    pub fn fold_key(&self, account: Option<usize>, title: &str) -> String {
        let profile = account
            .and_then(|account| self.accounts.get(account))
            .filter(|_| self.accounts.len() > 1)
            .map(|account| account.profile.as_str());
        Folds::section_key(profile, title)
    }

    /// The fold key of the section `title` as it is shown: in the unread
    /// view, a section it keeps folds apart from the list of all chats.
    fn section_fold_key(&self, account: Option<usize>, title: &str) -> String {
        if self.unread_view() && self.kept(title) {
            Folds::unread_key(title)
        } else {
            self.fold_key(account, title)
        }
    }

    /// The fold key of the section `room` is listed in, where it can be
    /// folded: in the unread view only a section it keeps, and there
    /// only for a chat that is read (an unread one is among the unread).
    pub fn room_fold_key(&self, room: &RoomEntry) -> Option<String> {
        let title = self.section_of(room);
        if self.unread_view() && !self.under_kept(room, &title) {
            return None;
        }
        Some(self.section_fold_key(Some(room.account), &title))
    }

    /// The name the fold state of an account's rooms is kept under.
    pub fn account_fold_key(&self, account: usize) -> String {
        Folds::account_key(&self.accounts[account].profile)
    }

    /// The sections in display order. The user's own sections (kept with
    /// subsections right after their parent) belong to the mixed list;
    /// spaces follow by name, each before its subspaces.
    fn section_order(&self) -> Vec<String> {
        let mut order = vec!["INVITES".to_owned(), "PINNED".to_owned()];
        if self.prefs.mixed_list {
            order.extend(self.sections.iter().map(|section| section.name.clone()));
        }
        if self.prefs.spaces {
            let mut spaces: Vec<String> = Vec::new();
            for room in self.rooms {
                if !self.in_space(room) {
                    continue;
                }
                // A subspace needs the line of its space above it.
                let parent = parent_name(&room.space).map(str::to_owned);
                for name in parent.into_iter().chain([room.space.clone()]) {
                    if !spaces.contains(&name) && !order.contains(&name) {
                        spaces.push(name);
                    }
                }
            }
            spaces.sort_by_key(|name| name.to_lowercase());
            order.extend(spaces);
        }
        if self.prefs.mixed_list {
            order.push("CHATS".to_owned());
        } else {
            order.extend(["ROOMS".to_owned(), "PEOPLE".to_owned()]);
        }
        order.push("LOW PRIORITY".to_owned());
        // Each once: an own section or a space can be called what a
        // built-in section is called, and would else be listed twice with
        // all its rooms.
        let mut once: Vec<String> = Vec::with_capacity(order.len());
        for title in order {
            if !once.contains(&title) {
                once.push(title);
            }
        }
        once
    }

    fn section_rows(
        &self,
        listed: &[(usize, String)],
        account: Option<usize>,
        needle: &str,
        folding: bool,
    ) -> Vec<Row> {
        // The unread view folds only the sections it keeps, by its own
        // fold state: a parent it does not keep, folded in the list of
        // all chats, neither hides nor folds a subsection it keeps.
        let folded = |title: &str| {
            folding
                && needle.is_empty()
                && (!self.unread_view() || self.kept(title))
                && self.folded.contains(&self.section_fold_key(account, title))
        };

        let mut rows = Vec::new();
        for title in self.section_order() {
            if parent_name(&title).is_some_and(folded) {
                continue;
            }
            let mut members: Vec<usize> = listed
                .iter()
                .filter(|(_, section)| *section == title)
                .map(|(index, _)| *index)
                .collect();
            // Chats in its subsections.
            let below: Vec<usize> = listed
                .iter()
                .filter(|(_, section)| parent_name(section) == Some(title.as_str()))
                .map(|(index, _)| *index)
                .collect();
            // Stable sorts: ties keep the server's most-recent-first order.
            match self.prefs.sort {
                SortMode::Recent => {}
                SortMode::Name => {
                    members.sort_by_key(|index| self.rooms[*index].name.to_lowercase());
                }
                SortMode::Unread => members.sort_by_key(|index| {
                    let room = &self.rooms[*index];
                    (room.mentions == 0, room.unread == 0)
                }),
                // An own section's rooms as the section lists them.
                SortMode::Own => {
                    if let Some(own) = self.sections.iter().find(|own| own.name == title) {
                        members.sort_by_key(|index| {
                            let id = &self.rooms[*index].id;
                            own.rooms.iter().position(|key| key == id)
                        });
                    }
                }
            }
            if members.is_empty() && below.is_empty() {
                continue;
            }
            if folded(&title) {
                let inside = || {
                    members
                        .iter()
                        .chain(&below)
                        .map(|index| &self.rooms[*index])
                };
                rows.push(Row::Folded {
                    rooms: inside().count(),
                    unread: inside().map(|room| room.unread as usize).sum(),
                    mentions: inside().map(|room| room.mentions as usize).sum(),
                    title,
                });
                continue;
            }
            rows.push(Row::Header { title });
            rows.extend(members.into_iter().map(|index| Row::Room { index }));
        }
        rows
    }
}

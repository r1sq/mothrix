// SPDX-License-Identifier: MPL-2.0

//! Catching up: one pass through the unread chats of one account or one
//! own section, alike in every front end. "Next unread" looks at the
//! list as it is now, across all accounts, so a busy room pulls back to
//! itself again and again. A pass takes the chats that are unread when
//! it starts, in the list's order, and keeps that list: what comes in
//! later changes neither its order nor its length, and a chat it has
//! been to is not gone to again, whatever arrives there. What became
//! unread meanwhile is counted when the pass ends, and a second pass
//! over those is offered.
//!
//! The pass names the chat it goes to next before it is opened, so that
//! one can be skipped: a skipped chat is never opened by the pass, and
//! so stays unread (opening a room is what reads it here). Nothing of
//! this is kept on disk: a pass ends with the program.

use crate::client_state::ClientState;
use crate::model::RoomEntry;
use crate::room_key::RoomKey;
use crate::room_list::has_unread;
use crate::sections::parent_name;

/// What a pass goes through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The rooms of one account, named by its profile.
    Account(String),
    /// The rooms of one of the user's own sections (its name) and of
    /// its subsections, of whatever account.
    Section(String),
}

/// A pass: the chats it took when it started, and how far it is.
#[derive(Clone, Debug)]
pub struct CatchUp {
    scope: Scope,
    /// The account's label or the section's name, as it was at the start.
    label: String,
    /// The chats that were unread at the start, in the list's order then.
    rooms: Vec<RoomKey>,
    /// How many of them are behind: opened, skipped or passed over.
    behind: usize,
    /// How many of them the pass opened.
    opened: usize,
    /// The ones skipped, which a second pass leaves out too.
    skipped: Vec<RoomKey>,
    /// The pass is through, and kept only to offer a second one.
    over: bool,
}

impl CatchUp {
    /// Whether it goes through the account of this profile.
    pub(crate) fn is_of_account(&self, profile: &str) -> bool {
        matches!(&self.scope, Scope::Account(of) if of == profile)
    }
}

/// What came of a step of a pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Open this room: it is the pass's next one.
    Open(RoomKey),
    /// The room named was skipped; the pass goes on behind it.
    Skipped(String),
    /// The pass is through.
    Ended(Ended),
    /// Nothing is unread in what was to be gone through (its label): no
    /// pass was begun, and one that runs goes on.
    Nothing(String),
    /// No pass runs.
    NoPass,
}

impl Step {
    /// What to say about it, where there is something to say: opening a
    /// room says itself, and the progress is [`ClientState::catch_up`]'s.
    pub fn notice(&self) -> Option<String> {
        match self {
            Self::Open(_) => None,
            Self::Skipped(name) => Some(format!("{name} skipped: it stays unread.")),
            Self::Ended(ended) => Some(ended.line()),
            Self::Nothing(label) => Some(format!("Nothing unread in {label}.")),
            Self::NoPass => Some("No catching up is going on.".to_owned()),
        }
    }
}

/// How a pass ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    /// The account's label or the section's name.
    pub label: String,
    /// How many chats the pass had.
    pub total: usize,
    /// How many of them it opened, and how many were skipped. The rest
    /// were read elsewhere meanwhile, or are gone.
    pub opened: usize,
    pub skipped: usize,
    /// How many chats there became unread meanwhile: what a second pass
    /// would go through.
    pub again: usize,
}

impl Ended {
    /// It in one line: "Caught up with School: 12 chats (9 opened, 2
    /// skipped, 1 read elsewhere). 3 more have something new."
    pub fn line(&self) -> String {
        let mut line = format!("Caught up with {}: {}", self.label, chats(self.total));
        let elsewhere = self.total.saturating_sub(self.opened + self.skipped);
        if self.skipped > 0 || elsewhere > 0 {
            let mut parts = vec![format!("{} opened", self.opened)];
            if self.skipped > 0 {
                parts.push(format!("{} skipped", self.skipped));
            }
            if elsewhere > 0 {
                parts.push(format!("{elsewhere} read elsewhere"));
            }
            line.push_str(&format!(" ({})", parts.join(", ")));
        }
        line.push('.');
        if self.again > 0 {
            line.push(' ');
            line.push_str(&more(self.again));
            line.push('.');
        }
        line
    }
}

fn chats(count: usize) -> String {
    match count {
        1 => "1 chat".to_owned(),
        count => format!("{count} chats"),
    }
}

/// "3 more have something new", of the chats a second pass would take.
fn more(count: usize) -> String {
    match count {
        1 => "1 more has something new".to_owned(),
        count => format!("{count} more have something new"),
    }
}

/// A pass as a front end shows it: while it runs, how far it is and
/// which chat is next; once it is through, the second pass it offers.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Progress {
    /// The account's label or the section's name.
    pub label: String,
    /// The pass runs. Not: it is through, and `again` chats became
    /// unread meanwhile, which a second pass is offered for.
    pub running: bool,
    /// How many of its `total` chats are behind, the one opened last
    /// among them: "3 of 12".
    pub at: usize,
    pub total: usize,
    /// The chat going on leads to, with its name; none where the rest
    /// was read elsewhere or this is the last one: going on ends the
    /// pass then.
    pub next: Option<RoomKey>,
    pub next_name: String,
    /// It in words: "School: 3 of 12", or "School: 3 more have
    /// something new" of a pass that is through.
    pub line: String,
    /// How many chats a second pass would take, of a pass that is
    /// through.
    pub again: usize,
}

impl ClientState {
    /// What `name` asks to catch up with: the account of that label (or
    /// profile) or the own section of that name, a subsection by its
    /// full name (`Parent/Name`) or, where only one is called so, by its
    /// own; letters as [`crate::fold`] makes them alike. Without a name,
    /// the account of the open room (the first one where none is open).
    /// The error says what is wrong with the name.
    pub fn catch_up_scope(&self, name: &str) -> Result<Scope, String> {
        let name = name.trim();
        if name.is_empty() {
            let account = self.active_account(None);
            return self
                .catch_up_account(account)
                .ok_or_else(|| "No account to catch up with.".to_owned());
        }
        let wanted = crate::fold::fold(name);
        let alike = |other: &str| crate::fold::fold(other) == wanted;
        let mut found: Vec<(Scope, String)> = self
            .accounts
            .iter()
            .filter(|account| alike(&account.label) || alike(&account.profile))
            .map(|account| {
                (
                    Scope::Account(account.profile.clone()),
                    format!("the account {}", account.label),
                )
            })
            .collect();
        let section = |full: bool| {
            self.sections
                .iter()
                .filter(move |section| match full {
                    true => alike(&section.name),
                    false => alike(crate::sections::label(&section.name)),
                })
                .map(|section| {
                    (
                        Scope::Section(section.name.clone()),
                        format!("your section {}", section.name),
                    )
                })
        };
        found.extend(section(true));
        if found.is_empty() {
            found.extend(section(false));
        }
        match found.len() {
            0 => Err(format!(
                "No account and no section of yours is called '{name}'."
            )),
            1 => Ok(found.remove(0).0),
            _ => {
                let names: Vec<String> = found.into_iter().map(|(_, words)| words).collect();
                Err(format!(
                    "'{name}' is {}: which one is meant cannot be told.",
                    names.join(" and ")
                ))
            }
        }
    }

    /// The account at `account` in the list, as what to catch up with.
    pub fn catch_up_account(&self, account: usize) -> Option<Scope> {
        self.accounts
            .get(account)
            .map(|account| Scope::Account(account.profile.clone()))
    }

    /// Whether the user has an own section of this name: one a pass can
    /// go through.
    pub fn catch_up_section(&self, name: &str) -> Option<Scope> {
        self.sections
            .iter()
            .any(|section| section.name == name)
            .then(|| Scope::Section(name.to_owned()))
    }

    /// Begin a pass through what is unread in `scope` right now, in the
    /// list's order, and go to its first chat. The open room is not
    /// among them: it is being read. A pass that runs is given up for
    /// it, unless nothing is unread there.
    pub fn catch_up_start(&mut self, scope: Scope) -> Step {
        let label = self.catch_up_label(&scope);
        let rooms = self.catch_up_unread(&scope, &[]);
        if rooms.is_empty() {
            return Step::Nothing(label);
        }
        self.catch_up = Some(CatchUp {
            scope,
            label,
            rooms,
            behind: 0,
            opened: 0,
            skipped: Vec::new(),
            over: false,
        });
        self.catch_up_next()
    }

    /// Go on: to the next chat of the pass that is still unread. One
    /// that was read elsewhere meanwhile, or is gone (left, its account
    /// signed out), is passed over; one the pass has been to is behind
    /// it, whatever came in there since. With none left the pass ends.
    pub fn catch_up_next(&mut self) -> Step {
        match self.catch_up_advance() {
            Ok(room) => {
                if let Some(pass) = &mut self.catch_up {
                    pass.opened += 1;
                }
                Step::Open(room)
            }
            Err(step) => step,
        }
    }

    /// Where "next unread" goes, in every front end: to the pass's next
    /// chat while one runs (or its end), else to the next unread chat of
    /// the list as it is ([`ClientState::next_unread`]); [`Step::NoPass`]
    /// where nothing else is unread.
    pub fn next_unread_step(&mut self) -> Step {
        match self.catch_up_next() {
            Step::NoPass => self
                .next_unread()
                .map_or(Step::NoPass, |room| Step::Open(room.id.clone())),
            step => step,
        }
    }

    /// Pass the next chat of the pass by without opening it: it stays
    /// unread, and a second pass leaves it out too. With none left the
    /// pass ends, as by going on.
    pub fn catch_up_skip(&mut self) -> Step {
        match self.catch_up_advance() {
            Ok(room) => {
                let name = self.room_name(&room);
                if let Some(pass) = &mut self.catch_up {
                    pass.skipped.push(room);
                }
                Step::Skipped(name)
            }
            Err(step) => step,
        }
    }

    /// The second pass a pass that is through offers: over what became
    /// unread there meanwhile, the chats skipped left out.
    pub fn catch_up_again(&mut self) -> Step {
        let Some(pass) = self.catch_up.as_ref().filter(|pass| pass.over) else {
            return Step::NoPass;
        };
        let (scope, label) = (pass.scope.clone(), pass.label.clone());
        let rooms = self.catch_up_unread(&scope, &pass.skipped);
        if rooms.is_empty() {
            self.catch_up = None;
            return Step::Nothing(label);
        }
        let skipped = pass.skipped.clone();
        self.catch_up = Some(CatchUp {
            scope,
            label,
            rooms,
            behind: 0,
            opened: 0,
            skipped,
            over: false,
        });
        self.catch_up_next()
    }

    /// Give the pass up where it is, or the second one it offers. Says
    /// what was given up; nothing where there was no pass.
    pub fn catch_up_stop(&mut self) -> Option<String> {
        let pass = self.catch_up.take()?;
        Some(match pass.over {
            true => format!("Done with {}.", pass.label),
            false => format!(
                "Stopped catching up with {} at {} of {}.",
                pass.label,
                pass.behind,
                pass.rooms.len()
            ),
        })
    }

    /// The pass as it is shown now; none without one, and none once a
    /// pass is through and nothing is left for a second one.
    pub fn catch_up(&self) -> Option<Progress> {
        let pass = self.catch_up.as_ref()?;
        if pass.over {
            let again = self.catch_up_unread(&pass.scope, &pass.skipped).len();
            return (again > 0).then(|| Progress {
                label: pass.label.clone(),
                running: false,
                at: pass.rooms.len(),
                total: pass.rooms.len(),
                next: None,
                next_name: String::new(),
                line: format!("{}: {}", pass.label, more(again)),
                again,
            });
        }
        let next = self.catch_up_waiting(pass).map(|at| pass.rooms[at].clone());
        Some(Progress {
            label: pass.label.clone(),
            running: true,
            at: pass.behind,
            total: pass.rooms.len(),
            next_name: next
                .as_ref()
                .map(|room| self.room_name(room))
                .unwrap_or_default(),
            next,
            line: format!("{}: {} of {}", pass.label, pass.behind, pass.rooms.len()),
            again: 0,
        })
    }

    /// Put the pass's next chat that still waits behind it, and say
    /// which it was; where there is none, what came of it instead: no
    /// pass runs, or this one ended.
    fn catch_up_advance(&mut self) -> Result<RoomKey, Step> {
        let Some(pass) = self.catch_up_running() else {
            return Err(Step::NoPass);
        };
        let next = self.catch_up_waiting(pass);
        match (next, &mut self.catch_up) {
            (Some(at), Some(pass)) => {
                pass.behind = at + 1;
                Ok(pass.rooms[at].clone())
            }
            _ => Err(self.catch_up_end()),
        }
    }

    /// The pass, while it runs.
    fn catch_up_running(&self) -> Option<&CatchUp> {
        self.catch_up.as_ref().filter(|pass| !pass.over)
    }

    /// Where in the pass the next chat is that still waits to be read:
    /// listed, unread, and not the one open.
    fn catch_up_waiting(&self, pass: &CatchUp) -> Option<usize> {
        (pass.behind..pass.rooms.len()).find(|at| {
            let key = &pass.rooms[*at];
            self.open_room.as_ref() != Some(key)
                && self
                    .rooms
                    .iter()
                    .any(|room| room.id == *key && has_unread(room))
        })
    }

    /// The pass is through: what is said of it, and kept only where
    /// something became unread meanwhile.
    fn catch_up_end(&mut self) -> Step {
        let Some(mut pass) = self.catch_up.take() else {
            return Step::NoPass;
        };
        let again = self.catch_up_unread(&pass.scope, &pass.skipped).len();
        let ended = Ended {
            label: pass.label.clone(),
            total: pass.rooms.len(),
            opened: pass.opened,
            skipped: pass.skipped.len(),
            again,
        };
        if again > 0 {
            pass.behind = pass.rooms.len();
            pass.over = true;
            self.catch_up = Some(pass);
        }
        Step::Ended(ended)
    }

    /// The own section `from` is called `to` now, its subsections with
    /// it ([`ClientState::rename_section`]): a pass through one of them
    /// goes on under the new name, and says it.
    pub(crate) fn catch_up_section_renamed(&mut self, from: &str, to: &str) {
        let Some(pass) = self.catch_up.as_mut() else {
            return;
        };
        let Scope::Section(name) = &pass.scope else {
            return;
        };
        let renamed = match name == from {
            true => Some(to.to_owned()),
            false => name
                .strip_prefix(&format!("{from}/"))
                .map(|rest| format!("{to}/{rest}")),
        };
        if let Some(renamed) = renamed {
            pass.scope = Scope::Section(renamed.clone());
            pass.label = renamed;
        }
    }

    /// Of the own sections called `before`, the pass's went (on another
    /// device, which tells no renaming: its rooms moved): where the rooms
    /// it took are now in one section that was not there before, renamed
    /// there, the pass follows it ([`Self::catch_up_section_renamed`]).
    pub(crate) fn catch_up_section_gone(&mut self, before: &[String]) {
        let Some(pass) = self.catch_up.as_ref() else {
            return;
        };
        let Scope::Section(name) = &pass.scope else {
            return;
        };
        if self.sections.iter().any(|section| section.name == *name) {
            return;
        }
        // Where a section went, its subsections went with it: what it is
        // called now is the top of the new ones that hold its rooms.
        let top = parent_name(name).is_none();
        let mut now: Vec<&str> = self
            .sections
            .iter()
            .filter(|section| !before.contains(&section.name))
            .filter(|section| section.rooms.iter().any(|room| pass.rooms.contains(room)))
            .map(|section| match top {
                true => parent_name(&section.name).unwrap_or(&section.name),
                false => &section.name,
            })
            .collect();
        now.sort_unstable();
        now.dedup();
        if let [to] = now[..] {
            let (from, to) = (name.clone(), to.to_owned());
            self.catch_up_section_renamed(&from, &to);
        }
    }

    /// The chats of `scope` that are unread now, in the list's order,
    /// without the open one and without `skipped`.
    fn catch_up_unread(&self, scope: &Scope, skipped: &[RoomKey]) -> Vec<RoomKey> {
        self.rooms_in_order()
            .into_iter()
            .filter(|room| has_unread(room))
            .filter(|room| self.open_room.as_ref() != Some(&room.id))
            .filter(|room| !skipped.contains(&room.id))
            .filter(|room| self.catch_up_holds(scope, room))
            .map(|room| room.id.clone())
            .collect()
    }

    /// Whether `room` is of what `scope` names.
    fn catch_up_holds(&self, scope: &Scope, room: &RoomEntry) -> bool {
        match scope {
            Scope::Account(profile) => self
                .accounts
                .get(room.account)
                .is_some_and(|account| account.profile == *profile),
            Scope::Section(name) => self
                .sections
                .iter()
                .filter(|section| {
                    section.name == *name || parent_name(&section.name) == Some(name.as_str())
                })
                .any(|section| section.rooms.contains(&room.id)),
        }
    }

    fn catch_up_label(&self, scope: &Scope) -> String {
        match scope {
            Scope::Account(profile) => self
                .accounts
                .iter()
                .find(|account| account.profile == *profile)
                .map_or_else(|| profile.clone(), |account| account.label.clone()),
            Scope::Section(name) => name.clone(),
        }
    }

    fn room_name(&self, key: &RoomKey) -> String {
        self.rooms
            .iter()
            .find(|room| room.id == *key)
            .map(|room| room.name.clone())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::Account;
    use crate::matrix::SyncStatus;
    use crate::model::Section;
    use crate::prefs::SortMode;
    use crate::sections::OwnSections;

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

    fn room(id: &str, account: usize) -> RoomEntry {
        RoomEntry {
            id: id.into(),
            name: id.rsplit('!').next().unwrap_or(id).to_uppercase(),
            account,
            ..RoomEntry::default()
        }
    }

    /// Two accounts. The first has the own section "School" with !a, !b
    /// and !c, its subsection "School/Maths" with !m, the section "Club"
    /// with !k, and !x in none; the second ("Work") has work/!v and
    /// work/!w, the first of them in "Club" too. Listed in this order,
    /// nothing unread.
    fn state() -> ClientState {
        let mut state = ClientState::new(vec![account("default", "Home"), account("work", "Work")]);
        state.rooms = ["!a", "!b", "!c", "!m", "!k", "!x"]
            .map(|id| room(id, 0))
            .into_iter()
            .chain(["work/!v", "work/!w"].map(|id| room(id, 1)))
            .collect();
        let section = |name: &str, rooms: &[&str]| Section {
            name: name.into(),
            rooms: rooms.iter().map(|room| RoomKey::from(*room)).collect(),
        };
        state.sections = OwnSections::new(vec![
            section("School", &["!a", "!b", "!c"]),
            section("School/Maths", &["!m"]),
            section("Club", &["!k", "work/!v"]),
        ]);
        state.prefs.sort = SortMode::Own;
        state.prefs.mixed_list = true;
        state
    }

    fn entry<'a>(state: &'a mut ClientState, id: &str) -> &'a mut RoomEntry {
        state
            .rooms
            .iter_mut()
            .find(|room| room.id.as_str() == id)
            .unwrap_or_else(|| panic!("no room {id}"))
    }

    fn unread(state: &mut ClientState, ids: &[&str]) {
        for id in ids {
            entry(state, id).unread += 1;
        }
    }

    /// What a front end does with a room the pass says to open: it is
    /// shown, and so read.
    fn open(state: &mut ClientState, step: &Step) -> String {
        let Step::Open(room) = step else {
            panic!("a room to open: {step:?}")
        };
        state.open_room = Some(room.clone());
        let entry = entry(state, room.as_str());
        (entry.unread, entry.mentions, entry.marked_unread) = (0, 0, false);
        room.as_str().to_owned()
    }

    fn school(state: &ClientState) -> Scope {
        state.catch_up_scope("school").unwrap()
    }

    fn line(state: &ClientState) -> String {
        state.catch_up().map(|pass| pass.line).unwrap_or_default()
    }

    #[test]
    fn a_pass_keeps_its_list_and_order_while_new_messages_arrive() {
        let mut state = state();
        unread(&mut state, &["!a", "!c", "!m", "!x"]);
        let scope = school(&state);
        let step = state.catch_up_start(scope);
        assert_eq!(open(&mut state, &step), "!a");
        assert_eq!(line(&state), "School: 1 of 3");
        let next = state.catch_up().unwrap();
        assert_eq!(next.next.as_ref().map(RoomKey::as_str), Some("!c"));
        assert_eq!(next.next_name, "C");
        // The room just read is busy, one that was read at the start gets
        // something, and so does a chat outside the section: the pass is
        // what it was, three chats, !c next.
        unread(&mut state, &["!a", "!a", "!b", "!x", "work/!w"]);
        entry(&mut state, "!a").mentions = 1;
        assert_eq!(line(&state), "School: 1 of 3");
        // "Next unread" as it is without a pass would go back and forth:
        // from !a to !b, which the pass never had.
        assert_eq!(state.next_unread().map(|room| room.id.as_str()), Some("!b"));
        let step = state.catch_up_next();
        assert_eq!(open(&mut state, &step), "!c");
        // !a has a mention by now, and is still not gone back to.
        let step = state.catch_up_next();
        assert_eq!(open(&mut state, &step), "!m");
        assert_eq!(line(&state), "School: 3 of 3");
        assert_eq!(state.catch_up().unwrap().next, None);

        // Through: what became unread meanwhile is counted, of the
        // section alone, and a second pass is offered for it.
        let ended = state.catch_up_next();
        assert_eq!(
            ended,
            Step::Ended(Ended {
                label: "School".into(),
                total: 3,
                opened: 3,
                skipped: 0,
                again: 2,
            })
        );
        assert_eq!(
            ended.notice().as_deref(),
            Some("Caught up with School: 3 chats. 2 more have something new.")
        );
        let offer = state.catch_up().unwrap();
        assert!(!offer.running);
        assert_eq!(
            (offer.again, offer.line.as_str()),
            (2, "School: 2 more have something new")
        );
        // Going on is nothing of a pass that is through.
        assert_eq!(state.catch_up_next(), Step::NoPass);
        // "Next unread" is the list's again: from !m on, round to !a.
        assert_eq!(state.next_unread_step(), Step::Open("!x".into()));

        // The second pass takes only those, in the list's order.
        let step = state.catch_up_again();
        assert_eq!(open(&mut state, &step), "!a");
        assert_eq!(line(&state), "School: 1 of 2");
        let step = state.catch_up_next();
        assert_eq!(open(&mut state, &step), "!b");
        let ended = state.catch_up_next();
        assert_eq!(
            ended.notice().as_deref(),
            Some("Caught up with School: 2 chats.")
        );
        // Nothing new: nothing is offered, and no pass is left.
        assert_eq!(state.catch_up(), None);
        assert_eq!(state.catch_up_again(), Step::NoPass);
        // What is outside the section was never touched.
        assert_eq!(entry(&mut state, "!x").unread, 2);
    }

    #[test]
    fn a_chat_read_elsewhere_or_gone_is_passed_over_and_counts_as_done() {
        let mut state = state();
        unread(&mut state, &["!a", "!b", "!c", "!m"]);
        let scope = school(&state);
        let step = state.catch_up_start(scope);
        assert_eq!(open(&mut state, &step), "!a");
        // !b is read on the phone, !c is left there.
        entry(&mut state, "!b").unread = 0;
        state.rooms.retain(|room| room.id.as_str() != "!c");
        let next = state.catch_up().unwrap();
        assert_eq!(next.next.as_ref().map(RoomKey::as_str), Some("!m"));
        let step = state.catch_up_next();
        assert_eq!(open(&mut state, &step), "!m");
        assert_eq!(line(&state), "School: 4 of 4");
        let ended = state.catch_up_next();
        assert_eq!(
            ended.notice().as_deref(),
            Some("Caught up with School: 4 chats (2 opened, 2 read elsewhere).")
        );
        assert_eq!(state.catch_up(), None);
    }

    #[test]
    fn the_rest_read_elsewhere_ends_the_pass_by_going_on() {
        let mut state = state();
        unread(&mut state, &["!a", "!b"]);
        let scope = school(&state);
        let step = state.catch_up_start(scope);
        assert_eq!(open(&mut state, &step), "!a");
        entry(&mut state, "!b").unread = 0;
        let pass = state.catch_up().unwrap();
        assert!(pass.running);
        assert_eq!((pass.at, pass.total, pass.next), (1, 2, None));
        assert!(matches!(state.catch_up_next(), Step::Ended(_)));
    }

    #[test]
    fn a_skipped_chat_is_not_opened_and_stays_unread() {
        let mut state = state();
        unread(&mut state, &["!a", "!b", "!c"]);
        entry(&mut state, "!b").marked_unread = true;
        let scope = school(&state);
        let step = state.catch_up_start(scope);
        assert_eq!(open(&mut state, &step), "!a");
        let skipped = state.catch_up_skip();
        assert_eq!(skipped, Step::Skipped("B".into()));
        assert_eq!(
            skipped.notice().as_deref(),
            Some("B skipped: it stays unread.")
        );
        // Not opened: !a is still the room shown, and !b as unread as
        // it was.
        assert_eq!(state.open_room.as_ref().map(RoomKey::as_str), Some("!a"));
        assert_eq!(entry(&mut state, "!b").unread, 1);
        assert!(entry(&mut state, "!b").marked_unread);
        assert_eq!(line(&state), "School: 2 of 3");
        let step = state.catch_up_next();
        assert_eq!(open(&mut state, &step), "!c");
        // Something new in !a: the second pass is for that, and leaves
        // the skipped chat out, however much is unread there.
        unread(&mut state, &["!a", "!b"]);
        let ended = state.catch_up_next();
        assert_eq!(
            ended.notice().as_deref(),
            Some("Caught up with School: 3 chats (2 opened, 1 skipped). 1 more has something new.")
        );
        let step = state.catch_up_again();
        assert_eq!(open(&mut state, &step), "!a");
        assert_eq!(line(&state), "School: 1 of 1");
        assert!(matches!(state.catch_up_next(), Step::Ended(_)));
        assert_eq!(entry(&mut state, "!b").unread, 2);
        // A pass begun anew takes it again.
        let scope = school(&state);
        let step = state.catch_up_start(scope);
        assert_eq!(open(&mut state, &step), "!b");
    }

    #[test]
    fn skipping_the_last_chat_ends_the_pass() {
        let mut state = state();
        unread(&mut state, &["!a", "!b"]);
        let scope = school(&state);
        let step = state.catch_up_start(scope);
        open(&mut state, &step);
        assert!(matches!(state.catch_up_skip(), Step::Skipped(_)));
        let ended = state.catch_up_skip();
        assert_eq!(
            ended.notice().as_deref(),
            Some("Caught up with School: 2 chats (1 opened, 1 skipped).")
        );
        assert_eq!(state.catch_up(), None);
    }

    #[test]
    fn a_pass_is_stopped_where_it_is_and_an_offer_is_put_away() {
        let mut state = state();
        assert_eq!(state.catch_up_stop(), None);
        assert_eq!(state.catch_up_skip(), Step::NoPass);
        unread(&mut state, &["!a", "!b", "!c"]);
        let scope = school(&state);
        let step = state.catch_up_start(scope);
        open(&mut state, &step);
        assert_eq!(
            state.catch_up_stop().as_deref(),
            Some("Stopped catching up with School at 1 of 3.")
        );
        assert_eq!(state.catch_up(), None);
        assert_eq!(state.catch_up_next(), Step::NoPass);
        // What was not gone to is as unread as before.
        assert_eq!(entry(&mut state, "!b").unread, 1);

        // A pass that is through and offers a second one.
        let scope = school(&state);
        let step = state.catch_up_start(scope);
        open(&mut state, &step);
        let step = state.catch_up_next();
        open(&mut state, &step);
        unread(&mut state, &["!a"]);
        assert!(matches!(state.catch_up_next(), Step::Ended(_)));
        assert!(state.catch_up().is_some());
        assert_eq!(state.catch_up_stop().as_deref(), Some("Done with School."));
        assert_eq!(state.catch_up(), None);
    }

    #[test]
    fn an_offer_goes_when_what_was_new_is_read_elsewhere() {
        let mut state = state();
        unread(&mut state, &["!a", "!b"]);
        let scope = school(&state);
        let step = state.catch_up_start(scope);
        open(&mut state, &step);
        let step = state.catch_up_next();
        open(&mut state, &step);
        unread(&mut state, &["!a"]);
        assert!(matches!(state.catch_up_next(), Step::Ended(_)));
        assert_eq!(state.catch_up().map(|pass| pass.again), Some(1));
        entry(&mut state, "!a").unread = 0;
        assert_eq!(state.catch_up(), None);
        assert_eq!(state.catch_up_again(), Step::Nothing("School".into()));
    }

    #[test]
    fn an_account_is_gone_through_or_a_section_with_its_subsections() {
        let mut state = state();
        let all = ["!a", "!m", "!k", "!x", "work/!v", "work/!w"];
        let pass = |state: &mut ClientState, name: &str| -> Vec<String> {
            for room in &mut state.rooms {
                room.unread = 0;
            }
            state.open_room = None;
            unread(state, &all);
            let scope = state.catch_up_scope(name).unwrap();
            let mut step = state.catch_up_start(scope);
            let mut opened = Vec::new();
            while matches!(step, Step::Open(_)) {
                opened.push(open(state, &step));
                step = state.catch_up_next();
            }
            opened
        };
        // The section with its subsection; a subsection alone, by its
        // full name or its own; a section over two accounts.
        assert_eq!(pass(&mut state, "School"), ["!a", "!m"]);
        assert_eq!(pass(&mut state, "school/maths"), ["!m"]);
        assert_eq!(pass(&mut state, " Maths "), ["!m"]);
        assert_eq!(pass(&mut state, "Club"), ["!k", "work/!v"]);
        // An account, by its label or its profile: its rooms alone, in
        // whatever section.
        assert_eq!(pass(&mut state, "Work"), ["work/!v", "work/!w"]);
        assert_eq!(pass(&mut state, "default"), ["!a", "!m", "!k", "!x"]);
        // No name: the account of the open room, the first with none.
        state.open_room = Some("work/!w".into());
        assert_eq!(state.catch_up_scope(""), Ok(Scope::Account("work".into())));
        state.open_room = None;
        assert_eq!(
            state.catch_up_scope(" "),
            Ok(Scope::Account("default".into()))
        );
        // An invitation is not gone to (opening one asks), nor a space.
        entry(&mut state, "!a").is_invite = true;
        entry(&mut state, "!m").is_space = true;
        assert!(pass(&mut state, "School").is_empty());
    }

    #[test]
    fn a_pass_through_a_section_follows_it_when_it_is_renamed() {
        let mut state = state();
        unread(&mut state, &["!a", "!b", "!m"]);
        let step = state.catch_up_start(school(&state));
        assert_eq!(open(&mut state, &step), "!a");
        assert_eq!(line(&state), "School: 1 of 3");
        // Renamed here: the pass goes on through it, by its new name.
        state.rename_section("School", "Class").unwrap();
        assert_eq!(line(&state), "Class: 1 of 3");
        let step = state.catch_up_next();
        assert_eq!(open(&mut state, &step), "!b");
        // Renamed on another device, which tells only the sections as
        // they are now; its subsection went along.
        let before = state.section_names();
        let section = |name: &str, rooms: &[&str]| Section {
            name: name.into(),
            rooms: rooms.iter().map(|room| RoomKey::from(*room)).collect(),
        };
        state.sections = OwnSections::new(vec![
            section("Team", &["!a", "!b", "!c"]),
            section("Team/Maths", &["!m"]),
            section("Club", &["!k", "work/!v"]),
        ]);
        state.sections_gone(&before);
        assert_eq!(line(&state), "Team: 2 of 3");
        let step = state.catch_up_next();
        assert_eq!(open(&mut state, &step), "!m");
        // Through, and what came meanwhile is offered again: in the
        // section as it is called now.
        unread(&mut state, &["!c"]);
        let Step::Ended(ended) = state.catch_up_next() else {
            panic!("the end")
        };
        assert_eq!(ended.label, "Team");
        assert!(matches!(state.catch_up_again(), Step::Open(room) if room.as_str() == "!c"));

        // A subsection renamed alone, or its parent: a pass through it
        // follows.
        let mut state = super::tests::state();
        unread(&mut state, &["!m"]);
        let maths = state.catch_up_scope("Maths").unwrap();
        let step = state.catch_up_start(maths);
        assert_eq!(open(&mut state, &step), "!m");
        state.rename_section("School", "Class").unwrap();
        assert_eq!(line(&state), "Class/Maths: 1 of 1");
        state
            .rename_section("Class/Maths", "Class/Algebra")
            .unwrap();
        assert_eq!(line(&state), "Class/Algebra: 1 of 1");
    }

    #[test]
    fn a_name_that_is_nobodys_or_two_things_is_refused() {
        let mut state = state();
        assert_eq!(
            state.catch_up_scope("Lunch").unwrap_err(),
            "No account and no section of yours is called 'Lunch'."
        );
        // An account called as a section is.
        state.accounts[1].label = "Club".into();
        assert_eq!(
            state.catch_up_scope("club").unwrap_err(),
            "'club' is the account Club and your section Club: which one is meant cannot be told."
        );
        // The account's profile still names it.
        assert_eq!(
            state.catch_up_scope("work"),
            Ok(Scope::Account("work".into()))
        );
        // Two subsections of one name: each by its full name only.
        let mut sections = state.sections.to_vec();
        sections.push(Section {
            name: "Club/Maths".into(),
            rooms: vec!["!x".into()],
        });
        state.sections = OwnSections::new(sections);
        assert!(state.catch_up_scope("maths").is_err());
        assert_eq!(
            state.catch_up_scope("Club/Maths"),
            Ok(Scope::Section("Club/Maths".into()))
        );
    }

    #[test]
    fn nothing_unread_begins_no_pass_and_leaves_the_one_that_runs() {
        let mut state = state();
        let scope = school(&state);
        assert_eq!(state.catch_up_start(scope), Step::Nothing("School".into()));
        assert_eq!(state.catch_up(), None);
        unread(&mut state, &["!a", "!b"]);
        let scope = school(&state);
        let step = state.catch_up_start(scope);
        open(&mut state, &step);
        let club = state.catch_up_scope("Club").unwrap();
        let nothing = state.catch_up_start(club);
        assert_eq!(nothing.notice().as_deref(), Some("Nothing unread in Club."));
        assert_eq!(line(&state), "School: 1 of 2");
        // The open room is being read: a pass does not begin with it.
        unread(&mut state, &["!a"]);
        let scope = school(&state);
        let step = state.catch_up_start(scope);
        assert_eq!(open(&mut state, &step), "!b");
        assert_eq!(line(&state), "School: 1 of 1");
    }

    #[test]
    fn an_account_signed_out_takes_its_pass_and_leaves_a_sections() {
        let mut state = state();
        unread(&mut state, &["!k", "work/!v", "work/!w"]);
        let work = state.catch_up_scope("Work").unwrap();
        let step = state.catch_up_start(work);
        open(&mut state, &step);
        state.forget_account(1);
        assert_eq!(state.catch_up(), None);

        // A section's pass goes on without the rooms that went with it.
        let mut state = self::state();
        unread(&mut state, &["!k", "work/!v"]);
        let club = state.catch_up_scope("Club").unwrap();
        let step = state.catch_up_start(club);
        assert_eq!(open(&mut state, &step), "!k");
        state.forget_account(1);
        state.rooms.retain(|room| room.account == 0);
        assert_eq!(state.catch_up().unwrap().next, None);
        let ended = state.catch_up_next();
        assert_eq!(
            ended.notice().as_deref(),
            Some("Caught up with Club: 2 chats (1 opened, 1 read elsewhere).")
        );
    }

    #[test]
    fn the_headers_of_accounts_and_own_sections_say_that_a_pass_begins_there() {
        let state = state();
        let offered: Vec<String> = state
            .sidebar("")
            .lines()
            .into_iter()
            .filter(|line| line.catch_up)
            .map(|line| line.label)
            .collect();
        // CHATS is no section of the user's own, and no room offers it.
        assert_eq!(offered, ["Home", "School", "Maths", "Club", "Work", "Club"]);
    }
}

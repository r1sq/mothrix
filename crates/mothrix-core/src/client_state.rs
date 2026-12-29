// SPDX-License-Identifier: MPL-2.0

//! Client state: what both front ends (the terminal's `App`, the iPhone
//! app's `View`) know about the accounts and rooms, apart from how they
//! show it. Each holds one, as `state`; [`crate::accounts::Accounts`]
//! serves it.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use crate::{
    accounts::Account,
    config::Shown,
    drafts::Drafts,
    features::Features,
    matrix::{Command, Update},
    model::{Conversation, Item, Member, Notify, RoomEntry},
    prefs::Prefs,
    reminders::Reminders,
    room_key::RoomKey,
    sections::OwnSections,
    sidebar::Folds,
};

/// After the start, unread counts catch up with what came in meanwhile:
/// no notifications for that.
pub const NOTIFICATION_WARMUP: Duration = Duration::from_secs(12);
/// How long news waits for its message: a room's unread count comes
/// before the list has its newest message (and long before, where that
/// has to be decrypted). After this it is told without.
pub const NEWS_WAIT: Duration = Duration::from_secs(3);

/// How long after an invitation was asked about opening it again joins
/// it: the second Enter or tap of someone who means it comes soon, and a
/// slip an hour later is asked again.
pub const INVITATION_ASKED: Duration = Duration::from_secs(60);

/// What a front end is to do once the preferences changed
/// ([`ClientState::prefs_changed`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PrefsChanged {
    /// Typing notices went off while a room is open: tell it that nobody
    /// is writing (`Command::Typing(false)`).
    pub stop_typing: bool,
    /// Pictures went off: the ones loaded are not shown any more.
    pub pictures_off: bool,
}

/// What a notification says where nothing of the message is shown.
pub const NEW_MESSAGE: &str = "New message";

/// A room with new messages, to tell the user about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub room: RoomKey,
    /// The room's name.
    pub title: String,
    /// The newest message as the room list shows it, after who wrote it
    /// (not in a direct chat, whose name says that); [`NEW_MESSAGE`]
    /// where the preferences ask for no text, or the message is not
    /// known (yet).
    pub body: String,
}

/// What came of leaving a room ([`ClientState::leave`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    /// The room left.
    pub room: RoomKey,
    /// It was the open room, which is closed now: the front end lets go
    /// of what it showed of it.
    pub closed: bool,
}

impl Left {
    /// What the account is to do about it.
    pub fn commands(&self) -> Vec<Command> {
        vec![Command::Leave {
            room: self.room.clone(),
        }]
    }
}

/// What came of opening a room ([`ClientState::open`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
    /// It is not listed (yet): nothing happened.
    NotListed,
    /// It is an invitation (of this name), and opening it would accept
    /// it: nothing happened but that the user is to be asked. Opening it
    /// again soon ([`INVITATION_ASKED`]) joins.
    Invitation { name: String },
    /// It was open already; `left_thread`: a thread of it was shown, and
    /// the room is now.
    Again { left_thread: bool },
    /// It is open now (its notifications are read), after `previous`.
    /// (`previous` is the room itself for an invitation of the open room,
    /// kicked from and invited again while it was shown, that was
    /// accepted: opening it anew is what joins it.)
    Opened {
        room: RoomKey,
        previous: Option<RoomKey>,
    },
}

impl Opening {
    /// What the account is to do about it.
    pub fn commands(&self) -> Vec<Command> {
        match self {
            Self::NotListed | Self::Invitation { .. } | Self::Again { left_thread: false } => {
                Vec::new()
            }
            Self::Again { left_thread: true } => vec![Command::CloseThread],
            Self::Opened { room, .. } => vec![Command::Open(room.clone())],
        }
    }
}

/// What reaches a front end of an account's update, once
/// [`crate::accounts::Accounts`] and the client state took theirs
/// ([`ClientState::take`], [`crate::accounts::FrontEnd::on_update`]).
/// What only `Accounts` need (the sections an account stores, a message
/// to forward, sync status, own name, whether the device is verified,
/// the sync paused) has no variant: it never gets here.
#[derive(Debug)]
pub enum ForFrontEnd {
    /// The rooms are listed anew. `news`: the rooms to notify about;
    /// `show`: a room that waited to be shown ([`ClientState::goto`]) and
    /// is listed now.
    Rooms {
        news: Vec<Notification>,
        show: Option<RoomKey>,
    },
    /// A room to show now: the account says to go there, and it is listed.
    Show(RoomKey),
    /// The conversation shown has other messages now.
    Items,
    /// Other people are writing in the open room.
    Typing,
    /// The open room's members are known (anew).
    Members,
    /// A link preview came in, for this address.
    LinkPreview(String),
    /// The thread `root` shown could not be opened: the room's
    /// conversation is shown again (the account went back to it by
    /// itself).
    LeftThread {
        root: String,
    },
    /// A picture from the clipboard, saved to this file, ready to send.
    PastedImage(String),
    /// Text from the clipboard.
    PastedText(String),
    /// A new recovery key, to show once so that it can be written down.
    RecoveryKey(String),
    /// Where the homeserver sends the push notifications of the account
    /// at `account`.
    Pushers {
        account: usize,
        pushers: Vec<crate::push::Registered>,
    },
    /// The answer to [`Command::RoomDetails`].
    RoomDetails(crate::model::RoomDetails),
    /// The answer to [`Command::EditHistory`]: the first version, then
    /// each edit; empty where they could not be loaded.
    EditHistory {
        room: RoomKey,
        event_id: String,
        versions: Vec<crate::model::Version>,
    },
    /// The answer to [`Command::RoomAvatar`], a small square PNG.
    RoomAvatar {
        room: RoomKey,
        url: String,
        png: Vec<u8>,
    },
    /// An account's own picture as a small square PNG; empty when it has
    /// none.
    OwnAvatar {
        user_id: String,
        png: Vec<u8>,
    },
    /// A picture asked for did not come: to be asked for again later.
    RoomAvatarMissed {
        room: RoomKey,
    },
    OwnAvatarMissed {
        user_id: String,
    },
    /// A downloaded picture, ready to show under its message.
    Preview {
        event_id: String,
        preview: crate::model::Preview,
    },
    /// Results of the search that asked for `query` in the room `room`
    /// (its key), or with `None` everywhere, over all accounts.
    SearchResults {
        query: String,
        room: Option<RoomKey>,
        hits: Vec<crate::model::SearchHit>,
    },
    /// The open polls the accounts shown have not voted in, among what
    /// this device has loaded ([`crate::open_polls`]), over all of them,
    /// newest first: the answer to [`Command::OpenPolls`], told again
    /// with each account that answers. `waiting`: not every account
    /// asked has answered yet.
    OpenPolls {
        polls: Vec<crate::model::OpenPoll>,
        waiting: bool,
    },
    /// The message asked for with [`Command::Reveal`] is now loaded.
    Reveal(String),
    /// An attachment asked for with [`Command::OpenMedia`] is on disk, for
    /// the app to show.
    MediaFile {
        event_id: String,
        path: String,
    },
    /// A message was not sent ([`Update::NotSent`]): its text, to give
    /// back, and why, to say.
    NotSent {
        into: Conversation,
        text: String,
        mentions: Vec<Member>,
        why: String,
    },
    /// An attachment asked for with [`Command::OpenMedia`] is on disk and
    /// was not opened ([`Update::MediaKept`]).
    MediaKept {
        event_id: String,
        path: String,
        name: String,
    },
    /// Progress of the one device verification; `None` closes the dialog.
    Verify(Option<crate::model::VerifyState>),
    /// One-line message for the status bar.
    Notice(String),
}

#[derive(Debug)]
pub struct ClientState {
    /// The accounts, in the order shown.
    pub accounts: Vec<Account>,
    /// The rooms of all accounts, known by their keys.
    pub rooms: Vec<RoomEntry>,
    pub prefs: Prefs,
    pub sections: OwnSections,
    pub folded: Folds,
    /// The account shown alone, if any.
    pub account_filter: Option<usize>,
    /// Only rooms with something unread are listed.
    pub unread_only: bool,
    /// The room shown (its key), and the thread in it (its first message,
    /// or [`crate::matrix::PINNED_VIEW`]).
    pub open_room: Option<RoomKey>,
    pub open_thread: Option<String>,
    /// The message looked for in the conversation shown (a search hit,
    /// the message a reply quotes), with its jump's number: the last one
    /// asked ([`ClientState::jump_to`]). Another conversation shown, and
    /// it is no longer looked for. Last, whether the account said that
    /// it is loaded ([`ClientState::take_found_jump`]).
    jump: Option<(u64, String, bool)>,
    /// How many jumps were asked.
    jumps: u64,
    /// The conversation of the open room or thread.
    pub items: Vec<Item>,
    /// The open room's members.
    pub members: Vec<Member>,
    /// Who is writing in the open room.
    pub typing: Vec<String>,
    /// A room to open as soon as it is listed (one just joined).
    pub goto: Option<RoomKey>,
    /// Link previews by address (title, description), and the addresses
    /// asked for (once each while a room is shown).
    pub link_previews: HashMap<String, (String, String)>,
    pub link_previews_asked: HashSet<String>,
    /// Whether the user looks at mothrix: the terminal has the focus, the
    /// app is in front.
    pub focused: bool,
    /// Until [`NOTIFICATION_WARMUP`] after this, nothing notifies.
    pub started: Instant,
    /// When each account's rooms were first seen, by profile; `None`:
    /// in the first list, with the program's start.
    accounts_seen: HashMap<String, Option<Instant>>,
    /// What the config file keeps of this ([`ClientState::shown`]) changed.
    pub config_dirty: bool,
    /// What was written and not sent, by conversation. Each front end
    /// keeps them in its own file (see [`crate::drafts`]), and writes it
    /// again when `drafts_dirty` says so.
    pub drafts: Drafts,
    /// The drafts changed: by a step here (a room left, a profile
    /// forgotten), or by the front end, which sets it then.
    pub drafts_dirty: bool,
    /// The messages to come back to, and when ([`crate::reminders`]).
    /// Each front end keeps them in its own file, as the drafts, and
    /// writes it again when `reminders_dirty` says so.
    pub reminders: Reminders,
    /// The reminders changed: one made, put to another time or
    /// dismissed, a room left, a profile forgotten.
    pub reminders_dirty: bool,
    /// Unread counts as last seen, by room key.
    last_unread: HashMap<RoomKey, u64>,
    /// Rooms with news whose message the list does not have yet
    /// ([`NEWS_WAIT`]): since when, and the time of the newest message
    /// listed then.
    news_waiting: HashMap<RoomKey, (Instant, Option<u64>)>,
    /// The invitation the user was just asked about, and when (see
    /// [`ClientState::open`]).
    invite_asked: Option<(RoomKey, Instant)>,
    /// The rooms a command of the user asked for (joined, made, a chat
    /// started), and since when: should the list still call one an
    /// invitation when it opens, there is nothing left to ask. Each for
    /// [`INVITATION_ASKED`] at most, and until it is listed as joined.
    wanted: HashMap<RoomKey, Instant>,
    /// The rooms that were unread and have been read, and since when
    /// each is read and not the open one: for so long after it the
    /// unread view keeps it among the unread ones (`unread_linger`).
    pub(crate) read_since: HashMap<RoomKey, Instant>,
    /// The pass through the unread chats of one account or section that
    /// runs, or is through and offers a second one ([`crate::catch_up`]).
    pub(crate) catch_up: Option<crate::catch_up::CatchUp>,
}

impl Default for ClientState {
    fn default() -> Self {
        Self {
            accounts: Vec::new(),
            rooms: Vec::new(),
            prefs: Prefs::default(),
            sections: OwnSections::default(),
            folded: Folds::default(),
            account_filter: None,
            unread_only: false,
            open_room: None,
            open_thread: None,
            jump: None,
            jumps: 0,
            items: Vec::new(),
            members: Vec::new(),
            typing: Vec::new(),
            goto: None,
            link_previews: HashMap::new(),
            link_previews_asked: HashSet::new(),
            focused: true,
            started: Instant::now(),
            accounts_seen: HashMap::new(),
            config_dirty: false,
            drafts: Drafts::default(),
            drafts_dirty: false,
            reminders: Reminders::default(),
            reminders_dirty: false,
            last_unread: HashMap::new(),
            news_waiting: HashMap::new(),
            invite_asked: None,
            wanted: HashMap::new(),
            read_since: HashMap::new(),
            catch_up: None,
        }
    }
}

impl ClientState {
    /// For these accounts, everything else as at the start.
    pub fn new(accounts: Vec<Account>) -> Self {
        Self {
            accounts,
            ..Self::default()
        }
    }

    /// Change one preference, by a row's key or the config file's name
    /// (see [`crate::pref_rows::change`]); what was typed by hand is tidied (`dictionaries`: the spelling languages in use).
    /// Returns what the front end is to do about it.
    pub fn set_pref(
        &mut self,
        name: &str,
        value: serde_json::Value,
        dictionaries: &[String],
    ) -> Result<PrefsChanged, String> {
        let prefs = crate::pref_rows::change(&self.prefs, name, value)?.tidied(dictionaries);
        let before = std::mem::replace(&mut self.prefs, prefs);
        Ok(self.prefs_changed(&before))
    }

    /// The preferences are no longer what they were (`before`): what
    /// follows from that here, and what the front end is to do. Every
    /// front end calls this after a change, however it made it.
    pub fn prefs_changed(&mut self, before: &Prefs) -> PrefsChanged {
        self.config_dirty = true;
        // Asked again when previews are wanted again.
        if !self.prefs.link_previews {
            self.link_previews_asked.clear();
        }
        PrefsChanged {
            stop_typing: before.typing_notices
                && !self.prefs.typing_notices
                && self.open_room.is_some(),
            pictures_off: self.prefs.images == "off" && before.images != "off",
        }
    }

    /// What the config file keeps of it.
    pub fn shown(&self) -> Shown<'_> {
        Shown {
            prefs: &self.prefs,
            accounts: &self.accounts,
            account_filter: self.account_filter,
            unread_only: self.unread_only,
            sections: &self.sections,
            folded: &self.folded,
        }
    }

    /// Give the own section `from` a new name (see
    /// [`OwnSections::rename`]); what is folded stays folded, what the
    /// unread view lists stays listed. Returns the new name.
    pub fn rename_section(&mut self, from: &str, typed: &str) -> Result<String, String> {
        let name = self
            .sections
            .rename(from, typed, &mut self.folded, &self.accounts)?;
        self.prefs.section_renamed(from, &name);
        self.catch_up_section_renamed(from, &name);
        self.config_dirty = true;
        Ok(name)
    }

    /// The names of the own sections, to tell afterwards which went
    /// ([`Self::sections_gone`]).
    pub(crate) fn section_names(&self) -> Vec<String> {
        self.sections
            .iter()
            .map(|section| section.name.clone())
            .collect()
    }

    /// Of the own sections called `before`, those that went by
    /// themselves (their last room moved out or gone, here or on
    /// another device) take what is kept of them beside along, as one
    /// removed does: their fold state and the unread view's pick. A new
    /// section of such a name starts as new.
    pub(crate) fn sections_gone(&mut self, before: &[String]) {
        self.catch_up_section_gone(before);
        for name in before {
            if !self.sections.iter().any(|section| section.name == *name) {
                self.folded.forget_section(name, &self.accounts);
                self.prefs.section_removed(name);
                self.config_dirty = true;
            }
        }
    }

    /// Take the own section `name` away, with its subsections; their rooms
    /// go back to the general list.
    pub fn remove_section(&mut self, name: &str) {
        self.sections.remove(name, &mut self.folded, &self.accounts);
        self.prefs.section_removed(name);
        self.config_dirty = true;
    }

    /// The account commands without a room go to, unless they name one
    /// ([`Command::To`]): the open room's, else the one shown alone, else
    /// the one the front end suggests (`hint`: the terminal's cursor),
    /// else the first.
    pub fn active_account(&self, hint: Option<usize>) -> usize {
        let open = self.open_room.as_ref().and_then(|key| self.account_of(key));
        open.or(self.account_filter)
            .or(hint)
            .filter(|account| *account < self.accounts.len())
            .unwrap_or(0)
    }

    /// The account the room `key` belongs to, by the key itself: a room
    /// is not always listed (while the lists are incomplete, the open
    /// one too).
    fn account_of(&self, key: &RoomKey) -> Option<usize> {
        crate::accounts::split(&self.prefixes(), key).map(|(account, _)| account)
    }

    /// The prefix of each account's room keys, in the accounts' order.
    pub(crate) fn prefixes(&self) -> Vec<String> {
        self.accounts
            .iter()
            .map(|account| crate::accounts::prefix_for(&account.profile))
            .collect()
    }

    /// Give account `account` the name `typed` in the room list and the
    /// menus (kept in the config file); nothing typed gives it back its
    /// profile's name. Returns whether there is such an account.
    pub fn rename_account(&mut self, account: usize, typed: &str) -> bool {
        let Some(account) = self.accounts.get_mut(account) else {
            return false;
        };
        let typed = typed.trim();
        account.label = if typed.is_empty() {
            account.profile.clone()
        } else {
            typed.to_owned()
        };
        self.config_dirty = true;
        true
    }

    /// Put account `account` into IServ mode or take it out (kept in the
    /// config file). Returns whether there is such an account.
    pub fn set_iserv(&mut self, account: usize, on: bool) -> bool {
        let Some(account) = self.accounts.get_mut(account) else {
            return false;
        };
        account.iserv = on;
        self.config_dirty = true;
        true
    }

    /// What the server of account `account` offers ([`Features`]): all
    /// of Matrix for one that is not there.
    pub fn features(&self, account: usize) -> Features {
        self.accounts
            .get(account)
            .map_or(Features::ALL, Account::features)
    }

    /// What account `account` counts for on an app's icon: its rooms with
    /// something new and its invitations (as Synapse counts for a push,
    /// so that the number does not change when the app opens or goes),
    /// muted rooms left out.
    pub fn badge(&self, account: usize) -> usize {
        self.rooms
            .iter()
            .filter(|room| room.account == account)
            .filter(|room| {
                room.is_invite
                    || ((room.unread > 0 || room.mentions > 0) && room.notify != Notify::Mute)
            })
            .count()
    }

    /// What the server of the account of the room `key` offers.
    pub fn room_features(&self, key: &RoomKey) -> Features {
        self.account_of(key)
            .map_or(Features::ALL, |account| self.features(account))
    }

    /// What the server of the account that commands without a room go to
    /// offers ([`Self::active_account`]).
    pub fn active_features(&self, hint: Option<usize>) -> Features {
        self.features(self.active_account(hint))
    }

    /// Accounts `a` and `b` change places; their rooms go with them.
    pub fn swap_accounts(&mut self, a: usize, b: usize) {
        if a == b || a >= self.accounts.len() || b >= self.accounts.len() {
            return;
        }
        let other = |index: usize| match index {
            index if index == a => b,
            index if index == b => a,
            index => index,
        };
        self.accounts.swap(a, b);
        for room in &mut self.rooms {
            room.account = other(room.account);
        }
        self.rooms.sort_by_key(|room| room.account);
        self.account_filter = self.account_filter.map(other);
        self.config_dirty = true;
    }

    /// The account was signed out: it goes, with its rooms (and the open
    /// room, if it was one of them). Returns whether that closed the open
    /// room.
    pub fn forget_account(&mut self, account: usize) -> bool {
        if account >= self.accounts.len() {
            return false;
        }
        let open = self.open_room.as_ref().and_then(|key| self.account_of(key));
        let closed = open == Some(account) && self.close();
        // A room it was to go to, or asked about, is nobody's now.
        let prefixes = self.prefixes();
        let its = |key: &RoomKey| {
            crate::accounts::split(&prefixes, key).is_some_and(|(of, _)| of == account)
        };
        if self.goto.as_ref().is_some_and(its) {
            self.goto = None;
        }
        if (self.invite_asked.as_ref()).is_some_and(|(key, _)| its(key)) {
            self.invite_asked = None;
        }
        self.wanted.retain(|key, _| !its(key));
        // What was known of it for notifying goes too: an account signed
        // in under its profile's name later in this run is a new one,
        // whose unread rooms are no news ([`ClientState::set_rooms`]).
        let gone = self.accounts.remove(account);
        self.accounts_seen.remove(&gone.profile);
        // A pass through its unread chats has nothing left to go through.
        if (self.catch_up.as_ref()).is_some_and(|pass| pass.is_of_account(&gone.profile)) {
            self.catch_up = None;
        }
        for room in self.rooms.iter().filter(|room| room.account == account) {
            self.last_unread.remove(&room.id);
        }
        self.rooms.retain(|room| room.account != account);
        for room in &mut self.rooms {
            if room.account > account {
                room.account -= 1;
            }
        }
        self.account_filter = match self.account_filter {
            Some(shown) if shown == account => None,
            Some(shown) if shown > account => Some(shown - 1),
            other => other,
        };
        self.config_dirty = true;
        closed
    }

    /// Take out what this device keeps of the account of `profile`
    /// beside its own files: its rooms in the own sections, its fold
    /// state, its drafts, its reminders. For an account signed out, removed without
    /// having started, or whose profile's name another account signs in
    /// under (which would else take them for its own, and store the
    /// sections as its share). Accounts that are only not running (left
    /// out at this start) keep theirs. (What the account stores of its
    /// sections stays with it, for its other devices and the next
    /// sign-in.) Returns whether there was anything.
    pub fn forget_profile(&mut self, profile: &str) -> bool {
        let prefixes = [crate::accounts::prefix_for(profile)];
        let before = self.section_names();
        let config =
            self.sections.forget_account(&prefixes, 0) | self.folded.forget_profile(profile);
        self.sections_gone(&before);
        let drafts = self.drafts.forget_profile(profile);
        let reminders = self.reminders.forget_profile(profile);
        self.config_dirty |= config;
        self.drafts_dirty |= drafts;
        self.reminders_dirty |= reminders;
        config || drafts || reminders
    }

    /// The user leaves a room (its key): it is closed if it is open, and
    /// its drafts go, its threads' too, its reminders, and its place in
    /// an own section (a section it was the last room of goes too).
    /// Returns what the account is to do, and whether the open room was
    /// closed.
    pub fn leave(&mut self, room: &RoomKey) -> Left {
        let closed = self.open_room.as_ref() == Some(room) && self.close();
        self.drafts_dirty |= self.drafts.forget_room(room);
        self.reminders_dirty |= self.reminders.forget_room(room);
        if self
            .sections
            .iter()
            .any(|section| section.rooms.contains(room))
        {
            let before = self.section_names();
            // Out of every section: no name to be wrong.
            let _ = self.sections.assign(room, None);
            self.sections_gone(&before);
            self.config_dirty = true;
        }
        Left {
            room: room.to_owned(),
            closed,
        }
    }

    /// Open the room of a search hit, as the user's open
    /// ([`ClientState::open`]: the open room again leads out of its
    /// thread, where the message is not), and the command that looks for
    /// the message (`event_id`) there. That looks in the open room: none
    /// where the hit's room did not open (no longer listed, an invitation
    /// asked about, also the open room's own invitation after a kick),
    /// and another room stays open.
    pub fn open_hit(&mut self, room: &RoomKey, event_id: &str) -> (Opening, Option<Command>) {
        let opening = self.open(room);
        let opened = matches!(opening, Opening::Opened { .. } | Opening::Again { .. });
        let reveal = opened.then(|| self.jump_to(event_id));
        (opening, reveal)
    }

    /// Look for the message `event_id` in the conversation shown: the
    /// command that loads history until it is there. It is the jump now
    /// ([`ClientState::jump`]); one asked before is given up, and its
    /// answer, whenever it comes, moves nothing (`take`).
    pub fn jump_to(&mut self, event_id: &str) -> Command {
        self.jumps += 1;
        self.jump = Some((self.jumps, event_id.to_owned(), false));
        Command::Reveal {
            nth: self.jumps,
            event_id: event_id.to_owned(),
        }
    }

    /// The message looked for in the conversation shown, until it was
    /// shown ([`ClientState::jumped`]), could not be loaded or another
    /// conversation is shown.
    pub fn jump(&self) -> Option<&str> {
        self.jump.as_ref().map(|(_, event_id, _)| event_id.as_str())
    }

    /// The message looked for, once the account said that it is loaded:
    /// taken, for a front end that tells its screens to go there. Asked
    /// when the screens are told (not when the account's answer comes):
    /// another conversation shown in between gave the jump up, and its
    /// message is not gone to in that one.
    pub fn take_found_jump(&mut self) -> Option<String> {
        let (_, event_id, _) = self.jump.take_if(|(_, _, found)| *found)?;
        Some(event_id)
    }

    /// The front end showed the message looked for.
    pub fn jumped(&mut self) {
        self.jump = None;
    }

    /// Show a room (by its key), if it is listed; the open one again
    /// leads out of its thread.
    ///
    /// An invitation is accepted by opening it ([`Command::Open`] joins),
    /// so the first time only says so ([`Opening::Invitation`]) and
    /// opening it again soon joins: a slip of the hand, or a tap on the
    /// notification "X invited you", would else join a stranger's room.
    ///
    /// This is for what the user did: a key, a click, a tap. A room that
    /// opens by itself goes through [`ClientState::show`].
    pub fn open(&mut self, room: &RoomKey) -> Opening {
        self.open_as(room, true)
    }

    /// Show a room nobody pressed a key for just now: the one open last
    /// time, one the account says to go to, one that waited to be listed.
    /// As [`ClientState::open`], but it never answers the question about
    /// an invitation: only the user's own second open joins, however
    /// soon after the first this comes. (An invitation asked about this
    /// way is joined by the user's next open, as after their own first.)
    pub fn show(&mut self, room: &RoomKey) -> Opening {
        self.open_as(room, false)
    }

    /// `by_user`: the user opened it, so this may be the second open of
    /// an invitation that joins it.
    fn open_as(&mut self, room: &RoomKey, by_user: bool) -> Opening {
        let Some(known) = self.rooms.iter().find(|known| known.id == *room) else {
            return Opening::NotListed;
        };
        let is_invite = known.is_invite;
        let name = known.name.clone();
        let wanted = self
            .wanted
            .remove(room)
            .is_some_and(|since| since.elapsed() < INVITATION_ASKED);
        if is_invite && !wanted {
            let asked = self
                .invite_asked
                .as_ref()
                .is_some_and(|(asked, at)| asked == room && at.elapsed() < INVITATION_ASKED);
            if !(asked && by_user) {
                // Asked already and shown by itself again: the question
                // stands as it was put, with its time.
                if !asked {
                    self.invite_asked = Some((room.to_owned(), Instant::now()));
                }
                return Opening::Invitation { name };
            }
        }
        self.invite_asked = None;
        // An invitation that is the open room (kicked and invited again
        // while it was shown) is opened anew: that is what joins it.
        if self.open_room.as_ref() == Some(room) && !is_invite {
            return Opening::Again {
                left_thread: self.leave_thread(),
            };
        }
        let previous = self.open_room.replace(room.to_owned());
        self.left_open(previous.as_ref());
        // Which links were asked about is the room's that was shown: an
        // account that would not look one up there (the room encrypted,
        // or not the one it followed yet) is asked again in the next.
        self.link_previews_asked.clear();
        self.open_thread = None;
        self.jump = None;
        self.items.clear();
        self.members.clear();
        self.typing.clear();
        Opening::Opened {
            room: room.to_owned(),
            previous,
        }
    }

    /// Open an invitation the front end itself asked about (the iPhone's
    /// "join or decline" on a tap in the room list): the answer was
    /// "join", so there is nothing left to ask. Anything else opens as
    /// [`ClientState::open`] opens it.
    pub fn accept(&mut self, room: &RoomKey) -> Opening {
        if self
            .rooms
            .iter()
            .any(|known| known.id == *room && known.is_invite)
        {
            self.wanted.insert(room.to_owned(), Instant::now());
        }
        self.open(room)
    }

    /// When an invitation was asked about, if one was and has not been
    /// opened again yet.
    pub fn invitation_asked(&self) -> Option<Instant> {
        self.invite_asked.as_ref().map(|(_, at)| *at)
    }

    /// The user went on to something else: opening the invitation asked
    /// about asks again.
    pub fn forget_invitation(&mut self) {
        self.invite_asked = None;
    }

    /// Show no room. Returns whether one was shown.
    pub fn close(&mut self) -> bool {
        self.open_thread = None;
        self.jump = None;
        self.items.clear();
        self.members.clear();
        self.typing.clear();
        let previous = self.open_room.take();
        self.left_open(previous.as_ref());
        previous.is_some()
    }

    /// `room` is no longer the open one: if it was read while it was,
    /// its time among the unread ones starts now.
    fn left_open(&mut self, room: Option<&RoomKey>) {
        if let Some(since) = room.and_then(|room| self.read_since.get_mut(room)) {
            *since = Instant::now();
        }
    }

    /// How long a read chat stays among the unread ones (the preference).
    fn linger(&self) -> Duration {
        Duration::from_secs(self.prefs.unread_linger)
    }

    /// The rooms read a moment ago that the unread view still lists
    /// among the unread ones: one read while it was open for as long as
    /// it is, and each for the preference's seconds after it was read or
    /// was last the open one. So that going on to the next unread chat
    /// does not find the list moved (a chat back in its section may be
    /// far from the unread ones).
    pub fn lingering(&self) -> Vec<&RoomKey> {
        let linger = self.linger();
        self.read_since
            .iter()
            .filter(|(room, since)| {
                self.open_room.as_ref() == Some(room) || since.elapsed() < linger
            })
            .map(|(room, _)| room)
            .collect()
    }

    /// When the next of them goes, so that the list is drawn again then;
    /// none while only the open room lingers, or nothing does, or when
    /// that is further away than a clock can say (a time written into
    /// the config by hand: they stay).
    pub fn lingering_until(&self) -> Option<Instant> {
        let linger = self.linger();
        self.read_since
            .iter()
            .filter(|(room, since)| {
                self.open_room.as_ref() != Some(room) && since.elapsed() < linger
            })
            .filter_map(|(_, since)| since.checked_add(linger))
            .min()
    }

    /// Show the thread that starts at this message of the open room (or
    /// [`crate::matrix::PINNED_VIEW`]), also from another thread. Returns
    /// whether it is shown now and was not before
    /// ([`Command::OpenThread`] then tells the account).
    pub fn enter_thread(&mut self, root: &str) -> bool {
        if self.open_room.is_none() || root.is_empty() || self.open_thread.as_deref() == Some(root)
        {
            return false;
        }
        self.open_thread = Some(root.to_owned());
        self.jump = None;
        self.items.clear();
        true
    }

    /// The conversation shown, for what is written into it: the room
    /// (its key) and the thread in it. Commands that write name it
    /// ([`Command::Send`]), and the account refuses them when it follows
    /// another by then.
    pub fn conversation(&self) -> Option<Conversation> {
        Some(Conversation::new(
            self.open_room.clone()?,
            self.open_thread.clone(),
        ))
    }

    /// Who of the open room's members an @-word being written (`query`,
    /// in lower case) is for, best first, without the account that
    /// writes ([`crate::message::mention_matches`]).
    pub fn mention_matches(&self, query: &str) -> Vec<Member> {
        let own = self
            .accounts
            .get(self.active_account(None))
            .map_or("", |account| account.user_id.as_str());
        crate::message::mention_matches(&self.members, query, own)
    }

    /// The rooms a message can be forwarded to, of every account: the
    /// rooms of the open room's account first (the copy goes out as the
    /// account of the room it goes into), each part in the order of the
    /// list of rooms; narrowed to the names that have what was typed
    /// (`filter`). Spaces and invitations are none.
    pub fn forward_targets(&self, filter: &str) -> Vec<&RoomEntry> {
        let account = self.active_account(None);
        let needle = crate::fold::fold(filter.trim());
        let mut targets: Vec<&RoomEntry> = self
            .rooms
            .iter()
            .filter(|room| !room.is_space && !room.is_invite)
            .filter(|room| needle.is_empty() || crate::fold::has(&room.name, &needle))
            .collect();
        targets.sort_by_key(|room| room.account != account);
        targets
    }

    /// Whether the open room's pinned messages are shown: nothing can be
    /// written there.
    pub fn pinned_view(&self) -> bool {
        self.open_thread.as_deref() == Some(crate::matrix::PINNED_VIEW)
    }

    /// Take in what an account says about the rooms and the conversation
    /// shown; news of rooms and threads that are not shown (any more),
    /// or of a room to go to that is not listed yet, is nothing for the
    /// front end. The rest of the update is the front end's, as it is.
    pub fn take(&mut self, update: Update) -> Option<ForFrontEnd> {
        let shown = |state: &Self, room: &RoomKey| state.open_room.as_ref() == Some(room);
        Some(match update {
            Update::Rooms(rooms) => {
                let news = self.set_rooms(rooms);
                ForFrontEnd::Rooms {
                    news,
                    show: self.take_goto(),
                }
            }
            Update::GoTo(room) => {
                self.wanted.insert(room.clone(), Instant::now());
                self.goto = Some(room);
                return self.take_goto().map(ForFrontEnd::Show);
            }
            Update::Timeline { room, items } => {
                if !shown(self, &room) || self.open_thread.is_some() {
                    return None;
                }
                self.items = items;
                ForFrontEnd::Items
            }
            Update::Thread { room, root, items } => {
                if !shown(self, &room) || self.open_thread.as_deref() != Some(root.as_str()) {
                    return None;
                }
                self.items = items;
                ForFrontEnd::Items
            }
            Update::ThreadFailed { room, root } => {
                if !shown(self, &room) || self.open_thread.as_deref() != Some(root.as_str()) {
                    return None;
                }
                self.leave_thread();
                ForFrontEnd::LeftThread { root }
            }
            Update::Typing { room, names } => {
                if !shown(self, &room) {
                    return None;
                }
                self.typing = names;
                ForFrontEnd::Typing
            }
            Update::Members { room, members } => {
                if !shown(self, &room) {
                    return None;
                }
                self.members = members;
                ForFrontEnd::Members
            }
            Update::LinkPreview {
                url,
                title,
                description,
            } => {
                self.link_previews.insert(url.clone(), (title, description));
                ForFrontEnd::LinkPreview(url)
            }
            Update::PastedImage(path) => ForFrontEnd::PastedImage(path),
            Update::PastedText(text) => ForFrontEnd::PastedText(text),
            Update::RecoveryKey(key) => ForFrontEnd::RecoveryKey(key),
            Update::Pushers { account, pushers } => ForFrontEnd::Pushers { account, pushers },
            Update::RoomDetails(details) => ForFrontEnd::RoomDetails(details),
            Update::EditHistory {
                room,
                event_id,
                versions,
            } => ForFrontEnd::EditHistory {
                room,
                event_id,
                versions,
            },
            Update::RoomAvatar { room, url, png } => ForFrontEnd::RoomAvatar { room, url, png },
            Update::OwnAvatar { user_id, png } => ForFrontEnd::OwnAvatar { user_id, png },
            Update::RoomAvatarMissed { room } => ForFrontEnd::RoomAvatarMissed { room },
            Update::OwnAvatarMissed { user_id } => ForFrontEnd::OwnAvatarMissed { user_id },
            Update::Preview { event_id, preview } => ForFrontEnd::Preview { event_id, preview },
            Update::SearchResults {
                query, room, hits, ..
            } => ForFrontEnd::SearchResults { query, room, hits },
            // `Accounts` puts the accounts' answers together and says
            // whether one is missing; alone, an answer is whole.
            Update::OpenPolls { polls, .. } => ForFrontEnd::OpenPolls {
                polls,
                waiting: false,
            },
            // Only the last jump asked, and only while its conversation
            // is shown (another one shown gave it up): an earlier one's
            // answer, come late, would move the selection away again or
            // say of a message nobody waits for that it is not there.
            Update::Reveal { nth, .. } if self.jump.as_ref().map(|(n, _, _)| *n) != Some(nth) => {
                return None;
            }
            Update::Reveal {
                event_id,
                found: true,
                ..
            } => {
                if let Some((_, _, found)) = &mut self.jump {
                    *found = true;
                }
                ForFrontEnd::Reveal(event_id)
            }
            Update::Reveal { .. } => {
                self.jump = None;
                ForFrontEnd::Notice("That message could not be loaded here.".to_owned())
            }
            Update::MediaFile { event_id, path } => ForFrontEnd::MediaFile { event_id, path },
            Update::NotSent {
                into,
                text,
                mentions,
                why,
            } => ForFrontEnd::NotSent {
                into,
                text,
                mentions,
                why,
            },
            Update::MediaKept {
                event_id,
                path,
                name,
            } => ForFrontEnd::MediaKept {
                event_id,
                path,
                name,
            },
            Update::Verify(state) => ForFrontEnd::Verify(state),
            Update::Notice(text) => ForFrontEnd::Notice(text),
            // The accounts' own: `Accounts::deliver` keeps them and hands
            // none of them on.
            Update::Sections(_)
            | Update::ToForward { .. }
            | Update::Sync(_)
            | Update::Paused(_)
            | Update::OwnName(_)
            | Update::Verified(_) => return None,
        })
    }

    /// Back from a thread to its room's conversation. Returns whether a
    /// thread was shown ([`Command::CloseThread`] then tells the account).
    pub fn leave_thread(&mut self) -> bool {
        let left = self.open_thread.take().is_some();
        if left {
            self.jump = None;
            self.items.clear();
        }
        left
    }

    /// The room to show now that it is listed, if one is waiting
    /// ([`ClientState::goto`]: a room just joined).
    pub fn take_goto(&mut self) -> Option<RoomKey> {
        let room = self.goto.as_ref()?;
        if !self.rooms.iter().any(|known| known.id == *room) {
            return None;
        }
        self.goto.take()
    }

    /// What a notification says of `room`'s news, when the newest
    /// message listed before was of the time `before`: the newest one
    /// now, if that is another and somebody else's. None: the list
    /// does not have the new message (yet).
    fn news_text(&self, room: &RoomEntry, before: Option<u64>) -> Option<String> {
        let latest = room.latest.as_ref()?;
        if before == Some(latest.ts_ms) {
            return None;
        }
        // Our own words from another device are not the news.
        if latest.own {
            return Some(NEW_MESSAGE.to_owned());
        }
        // Other people's words, shown by programs that draw no screen
        // of ours: nothing in them is obeyed.
        Some(crate::message::for_terminal(&room.latest_line()?))
    }

    /// A new room list (of all accounts). Returns the rooms with new
    /// messages to tell the user about: with notifications on, once the
    /// start has settled, unless the room is on screen in front of them.
    pub fn set_rooms(&mut self, rooms: Vec<RoomEntry>) -> Vec<Notification> {
        let settled = self.started.elapsed() >= NOTIFICATION_WARMUP;
        // Each account has its own start: one signed in later brings its
        // rooms with what is unread in them, which is no news either.
        // (Those of the program's first list, while it starts, start with
        // the program. A first list after that came from signing in: an
        // app started without an account, or after its last went.)
        let first_seen = (!self.last_unread.is_empty() || settled).then(Instant::now);
        for room in &rooms {
            if let Some(account) = self.accounts.get(room.account) {
                self.accounts_seen
                    .entry(account.profile.clone())
                    .or_insert(first_seen);
            }
        }
        let mut news = Vec::new();
        for room in &rooms {
            let settled = settled
                && self
                    .accounts
                    .get(room.account)
                    .and_then(|account| self.accounts_seen.get(&account.profile).copied())
                    .flatten()
                    .is_none_or(|seen| seen.elapsed() >= NOTIFICATION_WARMUP);
            // A room only marked unread counts one with no message in
            // it: the first message that comes is news all the same.
            let counted = if room.marked_unread { 0 } else { room.unread };
            let before = self
                .last_unread
                .insert(room.id.clone(), counted)
                .unwrap_or(0);
            let watching = self.focused && self.open_room.as_ref() == Some(&room.id);
            if settled
                && self.prefs.notifications
                && room.unread > before
                && !room.marked_unread
                && !watching
            {
                let was = self.rooms.iter().find(|known| known.id == room.id);
                let before = was
                    .and_then(|was| was.latest.as_ref())
                    .map(|latest| latest.ts_ms);
                let text = if self.prefs.notification_text {
                    self.news_text(room, before)
                } else {
                    Some(NEW_MESSAGE.to_owned())
                };
                match text {
                    Some(body) => {
                        self.news_waiting.remove(&room.id);
                        news.push(Notification {
                            room: room.id.clone(),
                            title: room.name.clone(),
                            body,
                        });
                    }
                    // The count came before the message: told when that
                    // is listed (below), or after a while without it.
                    None => {
                        self.news_waiting
                            .entry(room.id.clone())
                            .or_insert((Instant::now(), before));
                    }
                }
            } else if let Some(&(since, before)) = self.news_waiting.get(&room.id) {
                // News that waited for its message.
                let body = if watching || room.unread == 0 {
                    // Read meanwhile: nothing to tell.
                    self.news_waiting.remove(&room.id);
                    None
                } else {
                    self.news_text(room, before)
                        .or_else(|| (since.elapsed() >= NEWS_WAIT).then(|| NEW_MESSAGE.to_owned()))
                };
                if let Some(body) = body {
                    self.news_waiting.remove(&room.id);
                    news.push(Notification {
                        room: room.id.clone(),
                        title: room.name.clone(),
                        body,
                    });
                }
            }
        }
        self.news_waiting
            .retain(|waiting, _| rooms.iter().any(|room| room.id == *waiting));
        // What was unread and is read now lingers among the unread ones
        // from now; what has something new again, or is gone, does not.
        let unread = |room: &RoomEntry| room.unread > 0 || room.mentions > 0;
        for room in &rooms {
            let was = self.rooms.iter().find(|old| old.id == room.id);
            if unread(room) {
                self.read_since.remove(&room.id);
            } else if was.is_some_and(unread) {
                self.read_since.insert(room.id.clone(), Instant::now());
            }
        }
        let (linger, open) = (self.linger(), self.open_room.clone());
        self.read_since.retain(|room, since| {
            rooms.iter().any(|listed| listed.id == *room)
                && (open.as_ref() == Some(room) || since.elapsed() < linger)
        });
        self.rooms = rooms;
        // A room asked for is waited for until the list calls it joined,
        // and not for long: an invitation to it that comes another day
        // is asked about like any other.
        let rooms = &self.rooms;
        self.wanted.retain(|wanted, since| {
            since.elapsed() < INVITATION_ASKED
                && !rooms
                    .iter()
                    .any(|room| room.id == *wanted && !room.is_invite)
        });
        news
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(id: &str, unread: u64) -> RoomEntry {
        RoomEntry {
            id: id.into(),
            name: id.to_uppercase(),
            unread,
            ..RoomEntry::default()
        }
    }

    fn rooms(state: &mut ClientState, rooms: &[(&str, u64)]) -> Vec<String> {
        let rooms = rooms.iter().map(|(id, unread)| room(id, *unread)).collect();
        let news = state.set_rooms(rooms);
        news.into_iter().map(|news| news.title).collect()
    }

    fn account(profile: &str) -> Account {
        Account {
            profile: profile.into(),
            label: profile.into(),
            user_id: format!("@me:{profile}"),
            own_name: None,
            sync: crate::matrix::SyncStatus::Connecting,
            verified: None,
            iserv: false,
        }
    }

    /// Accounts "default" (rooms !a, !b) and "work" (work/!c).
    fn two_accounts() -> ClientState {
        let mut state = ClientState::new(vec![account("default"), account("work")]);
        let mut rooms = vec![room("!a", 0), room("!b", 0), room("work/!c", 0)];
        rooms[2].account = 1;
        state.set_rooms(rooms);
        state
    }

    #[test]
    fn an_accounts_badge_counts_its_rooms_with_news_and_invitations_but_the_muted() {
        let mut state = two_accounts();
        let mut rooms = vec![room("!a", 2), room("!b", 0), room("!m", 5), room("!i", 0)];
        rooms[1].mentions = 1;
        rooms[2].notify = Notify::Mute;
        rooms[3].is_invite = true;
        let mut work = room("work/!c", 3);
        work.account = 1;
        rooms.push(work);
        state.rooms = rooms;
        assert_eq!(state.badge(0), 3);
        assert_eq!(state.badge(1), 1);
        assert_eq!(state.badge(7), 0);
    }

    #[test]
    fn forwarding_offers_the_open_rooms_account_first_and_no_spaces_or_invitations() {
        let mut state = two_accounts();
        let mut space = room("!space", 0);
        space.is_space = true;
        let mut invite = room("!invite", 0);
        invite.is_invite = true;
        state.rooms.extend([space, invite]);
        let ids = |state: &ClientState, filter: &str| -> Vec<RoomKey> {
            state
                .forward_targets(filter)
                .into_iter()
                .map(|room| room.id.clone())
                .collect()
        };
        assert_eq!(ids(&state, ""), ["!a", "!b", "work/!c"]);
        state.open_room = Some("work/!c".into());
        assert_eq!(ids(&state, ""), ["work/!c", "!a", "!b"]);
        // By name, whatever its case.
        assert_eq!(ids(&state, " b "), ["!b"]);
    }

    #[test]
    fn the_open_rooms_account_is_known_by_its_key_while_it_is_not_listed() {
        let mut state = two_accounts();
        state.accounts[1].iserv = true;
        state.open_room = Some("work/!c".into());
        // The lists are incomplete: the open room is not among them.
        state.rooms.retain(|room| room.id != "work/!c");
        assert_eq!(state.active_account(Some(0)), 1);
        assert_eq!(
            state.room_features(&RoomKey::from("work/!c")),
            Features::ISERV
        );
        assert_eq!(state.room_features(&RoomKey::from("!a")), Features::ALL);
        // A key of no account here is nobody's.
        assert_eq!(
            state.room_features(&RoomKey::from("gone/!x")),
            Features::ALL
        );
        state.open_room = Some("gone/!x".into());
        assert_eq!(state.active_account(Some(1)), 1);
    }

    #[test]
    fn an_at_word_is_not_for_the_account_that_writes() {
        let mut state = two_accounts();
        state.open_room = Some("work/!c".into());
        state.members = ["@me:work", "@me:default", "@amy:x"]
            .map(|user_id| Member {
                user_id: user_id.into(),
                name: user_id.into(),
            })
            .into();
        let found: Vec<String> = state
            .mention_matches("")
            .into_iter()
            .map(|member| member.user_id)
            .collect();
        // The room's account is "work": the other account is someone else here.
        assert_eq!(found, ["@amy:x", "@me:default"]);
    }

    #[test]
    fn a_notification_says_who_wrote_and_the_newest_message() {
        use crate::model::Latest;
        let said = |unread, sender: &str, text: &str, ts_ms, own| RoomEntry {
            latest: Some(Latest {
                sender: sender.into(),
                own,
                text: text.into(),
                ts_ms,
            }),
            ..room("!a", unread)
        };
        let mut state = ClientState {
            started: Instant::now() - NOTIFICATION_WARMUP,
            focused: false,
            ..ClientState::default()
        };
        let news = |state: &mut ClientState, room: RoomEntry| -> Vec<String> {
            let news = state.set_rooms(vec![room]);
            news.into_iter().map(|news| news.body).collect()
        };
        assert!(news(&mut state, said(0, "Amy", "old", 1, false)).is_empty());
        // In a room: who and what. In a direct chat its name says who.
        assert_eq!(
            news(&mut state, said(1, "Amy", "Lunch?", 2, false)),
            ["Amy: Lunch?"]
        );
        let direct = RoomEntry {
            is_dm: true,
            ..said(2, "Amy", "At 12", 3, false)
        };
        assert_eq!(news(&mut state, direct), ["At 12"]);
        // The count comes before the message (as a server sends them):
        // the news waits for it, and is told once, with it.
        assert!(news(&mut state, said(3, "Amy", "At 12", 3, false)).is_empty());
        assert!(news(&mut state, said(3, "Amy", "At 12", 3, false)).is_empty());
        assert_eq!(
            news(&mut state, said(3, "Ben", "Coming", 4, false)),
            ["Ben: Coming"]
        );
        assert!(news(&mut state, said(3, "Ben", "Coming", 4, false)).is_empty());
        // A message that does not come (not decrypted, a thread's):
        // after a while it is said that there is one.
        assert!(news(&mut state, said(4, "Ben", "Coming", 4, false)).is_empty());
        state.news_waiting.get_mut("!a").expect("waiting").0 = Instant::now() - NEWS_WAIT;
        assert_eq!(
            news(&mut state, said(4, "Ben", "Coming", 4, false)),
            [NEW_MESSAGE]
        );
        // Read on another device while it waited: nothing is told.
        assert!(news(&mut state, said(5, "Ben", "Coming", 4, false)).is_empty());
        assert!(news(&mut state, said(0, "Ben", "Coming", 4, false)).is_empty());
        state
            .news_waiting
            .insert("!a".into(), (Instant::now() - NEWS_WAIT, Some(4)));
        assert!(news(&mut state, said(0, "Ben", "Coming", 4, false)).is_empty());
        // Our own words from another device are not the news either.
        assert_eq!(
            news(&mut state, said(4, "Me", "fine", 5, true)),
            [NEW_MESSAGE]
        );
        // Asked to show no text.
        state.prefs.notification_text = false;
        assert_eq!(
            news(&mut state, said(5, "Amy", "secret", 6, false)),
            [NEW_MESSAGE]
        );
    }

    #[test]
    fn commands_without_a_room_go_to_the_open_then_shown_account() {
        let mut state = two_accounts();
        assert_eq!(state.active_account(None), 0);
        assert_eq!(state.active_account(Some(1)), 1);
        state.account_filter = Some(1);
        assert_eq!(state.active_account(Some(0)), 1);
        state.open_room = Some("!a".into());
        assert_eq!(state.active_account(Some(1)), 0);
        // One that is not there (any more).
        state.open_room = None;
        state.account_filter = Some(5);
        assert_eq!(state.active_account(None), 0);
    }

    #[test]
    fn an_account_is_renamed_and_nothing_typed_gives_back_its_profile() {
        let mut state = two_accounts();
        assert!(state.rename_account(1, "  Office "));
        assert_eq!(state.accounts[1].label, "Office");
        assert!(std::mem::take(&mut state.config_dirty));
        assert!(state.rename_account(1, "   "));
        assert_eq!(state.accounts[1].label, "work");
        assert!(!state.rename_account(2, "Nobody"));
    }

    #[test]
    fn accounts_change_places_and_go_with_their_rooms() {
        let mut state = two_accounts();
        state.account_filter = Some(1);
        state.swap_accounts(0, 1);
        assert_eq!(state.accounts[0].profile, "work");
        let rooms: Vec<_> = state
            .rooms
            .iter()
            .map(|room| (room.id.as_str(), room.account))
            .collect();
        assert_eq!(rooms, [("work/!c", 0), ("!a", 1), ("!b", 1)]);
        assert_eq!(state.account_filter, Some(0));
        assert!(std::mem::take(&mut state.config_dirty));

        // Signing out the one whose room is open closes it.
        state.open_room = Some("work/!c".into());
        state.items.push(Item::default());
        assert!(state.forget_account(0));
        assert_eq!(state.open_room, None);
        assert!(state.items.is_empty());
        assert_eq!(state.account_filter, None);
        let rooms: Vec<_> = state
            .rooms
            .iter()
            .map(|room| (room.id.as_str(), room.account))
            .collect();
        assert_eq!(rooms, [("!a", 0), ("!b", 0)]);
        // The last one can go too.
        assert!(!state.forget_account(0));
        assert!(state.accounts.is_empty() && state.rooms.is_empty());
        assert!(state.config_dirty);
    }

    #[test]
    fn a_listed_room_opens_and_the_open_one_again_leads_out_of_its_thread() {
        let mut state = two_accounts();
        assert_eq!(state.open(&RoomKey::from("!x")), Opening::NotListed);
        assert_eq!(state.open_room, None);
        state.link_previews_asked.insert("https://x.example".into());
        let opening = state.open(&RoomKey::from("!a"));
        assert!(matches!(&opening.commands()[..], [Command::Open(room)] if room == "!a"));
        // Which links were asked about is each room's own.
        assert!(state.link_previews_asked.is_empty());
        state.open_thread = Some("$root".into());
        state.items.push(Item::default());
        state.members.push(Member::default());
        // Again: out of the thread, back to the room.
        let again = state.open(&RoomKey::from("!a"));
        assert_eq!(again, Opening::Again { left_thread: true });
        assert!(matches!(&again.commands()[..], [Command::CloseThread]));
        assert!(state.items.is_empty() && state.open_thread.is_none());
        assert_eq!(
            state.open(&RoomKey::from("!a")),
            Opening::Again { left_thread: false }
        );
        // Another room: what was shown of the first one goes.
        assert_eq!(
            state.open(&RoomKey::from("work/!c")),
            Opening::Opened {
                room: "work/!c".into(),
                previous: Some("!a".into())
            }
        );
        assert!(state.members.is_empty());
    }

    #[test]
    fn a_left_room_leaves_no_draft_nor_its_threads() {
        let mut state = two_accounts();
        state.drafts.keep(&RoomKey::from("!a"), None, "to the room");
        state
            .drafts
            .keep(&RoomKey::from("!a"), Some("$root"), "to the thread");
        state
            .drafts
            .keep(&RoomKey::from("!b"), None, "another room's");
        state.open(&RoomKey::from("!a"));
        state.enter_thread("$root");
        let left = state.leave(&RoomKey::from("!a"));
        assert!(left.closed && state.open_room.is_none() && state.open_thread.is_none());
        assert!(matches!(&left.commands()[..], [Command::Leave { room }] if *room == "!a"));
        assert!(state.drafts_dirty);
        assert_eq!(state.drafts.get(&RoomKey::from("!a"), None), None);
        assert_eq!(state.drafts.get(&RoomKey::from("!a"), Some("$root")), None);
        assert_eq!(
            state.drafts.get(&RoomKey::from("!b"), None),
            Some("another room's")
        );
        // A room that is not open: the open one stays, and without
        // drafts nothing is to be written again.
        state.open(&RoomKey::from("work/!c"));
        state.drafts_dirty = false;
        let left = state.leave(&RoomKey::from("!a"));
        assert!(!left.closed && !state.drafts_dirty);
        assert_eq!(
            state.open_room.as_ref().map(RoomKey::as_str),
            Some("work/!c")
        );
    }

    #[test]
    fn a_left_room_goes_from_the_own_sections_and_a_section_of_it_alone_with_it() {
        let mut state = two_accounts();
        let section = |name: &str, rooms: &[&str]| crate::model::Section {
            name: name.into(),
            rooms: rooms.iter().map(|room| (*room).into()).collect(),
        };
        state.sections = OwnSections::new(vec![
            section("Team", &["!a", "work/!c"]),
            section("Alone", &["!a"]),
            section("Others", &["!b"]),
        ]);
        state.folded = Folds::new(["Alone".to_owned()]);
        state.leave(&RoomKey::from("!a"));
        assert_eq!(
            state.sections[..],
            [section("Team", &["work/!c"]), section("Others", &["!b"])]
        );
        // What is kept of the section that went goes with it.
        assert!(state.folded.keys().is_empty());
        assert!(std::mem::take(&mut state.config_dirty));
        // A room in none: nothing changes.
        state.leave(&RoomKey::from("!x"));
        assert!(!state.config_dirty);
    }

    #[test]
    fn forgetting_a_profile_takes_its_sections_folds_and_drafts_and_leaves_the_others() {
        let mut state = two_accounts();
        let section = |name: &str, rooms: &[&str]| crate::model::Section {
            name: name.into(),
            rooms: rooms.iter().map(|room| (*room).into()).collect(),
        };
        state.sections = OwnSections::new(vec![
            section("Team", &["!a", "work/!c"]),
            section("Clients", &["work/!c"]),
        ]);
        state.folded = Folds::new(["@work", "work:Team", "Team"].map(str::to_owned));
        state.drafts.keep(&RoomKey::from("!a"), None, "mine");
        state
            .drafts
            .keep(&RoomKey::from("work/!c"), Some("$t"), "work's");
        assert!(state.forget_profile("work"));
        assert_eq!(state.sections[..], [section("Team", &["!a"])]);
        assert_eq!(state.folded.keys(), ["Team"]);
        assert_eq!(
            state.drafts.get(&RoomKey::from("work/!c"), Some("$t")),
            None
        );
        assert_eq!(state.drafts.get(&RoomKey::from("!a"), None), Some("mine"));
        assert!(state.config_dirty && state.drafts_dirty);
        // Nothing more of it: nothing to write again.
        state.config_dirty = false;
        state.drafts_dirty = false;
        assert!(!state.forget_profile("work"));
        assert!(!state.config_dirty && !state.drafts_dirty);
    }

    /// Issue 4 on GitHub: a jump's answer said only which message, so
    /// an earlier jump's, come late, moved the selection again, also in
    /// the room opened meanwhile.
    #[test]
    fn only_the_last_jump_of_the_conversation_shown_is_answered() {
        let answer = |command: &Command, found| match command {
            Command::Reveal { nth, event_id } => Update::Reveal {
                nth: *nth,
                event_id: event_id.clone(),
                found,
            },
            other => panic!("{other:?}"),
        };
        let mut state = invited();
        state.open(&RoomKey::from("!a"));
        // X, then Y; Y's answer comes first, X's last.
        let x = state.jump_to("$x");
        let y = state.jump_to("$y");
        assert_eq!(state.jump(), Some("$y"));
        assert!(matches!(
            state.take(answer(&y, true)),
            Some(ForFrontEnd::Reveal(event_id)) if event_id == "$y"
        ));
        assert!(state.take(answer(&x, true)).is_none());
        // Nor does X's failure say anything: nobody waits for it.
        assert!(state.take(answer(&x, false)).is_none());
        assert_eq!(state.jump(), Some("$y"));
        state.jumped();
        assert_eq!(state.jump(), None);

        // Found, for a front end that tells its screens later: taken
        // once, not before the account said so, and not after another
        // conversation was shown in between or another jump was asked.
        let x = state.jump_to("$x");
        assert_eq!(state.take_found_jump(), None);
        assert_eq!(state.jump(), Some("$x"));
        state.take(answer(&x, true));
        assert_eq!(state.take_found_jump().as_deref(), Some("$x"));
        assert_eq!(state.take_found_jump(), None);
        let x = state.jump_to("$x");
        state.take(answer(&x, true));
        state.jump_to("$z");
        assert_eq!(state.take_found_jump(), None);
        let z = state.jump_to("$z");
        state.take(answer(&z, true));
        state.open(&RoomKey::from("!b"));
        assert_eq!(state.take_found_jump(), None);
        state.open(&RoomKey::from("!a"));

        // Another conversation shown gives the jump up: another room,
        // a thread, out of it, no room. Its answer moves nothing there,
        // nor back in the room it was asked in.
        let changes: [fn(&mut ClientState); 4] = [
            |state| {
                state.open(&RoomKey::from("!b"));
            },
            |state| {
                state.enter_thread("$root");
            },
            |state| {
                state.enter_thread("$root");
                state.leave_thread();
            },
            |state| {
                state.close();
            },
        ];
        for change in changes {
            let mut state = invited();
            state.open(&RoomKey::from("!a"));
            let x = state.jump_to("$x");
            change(&mut state);
            assert_eq!(state.jump(), None);
            assert!(state.take(answer(&x, true)).is_none());
            state.open(&RoomKey::from("!a"));
            assert!(state.take(answer(&x, false)).is_none());
        }

        // The last one, not found: said, and no longer looked for. Found
        // later than it was asked: still the one to show.
        let mut state = invited();
        state.open(&RoomKey::from("!a"));
        let x = state.jump_to("$x");
        assert!(matches!(
            state.take(answer(&x, false)),
            Some(ForFrontEnd::Notice(text)) if text.contains("could not be loaded")
        ));
        assert_eq!(state.jump(), None);
        let z = state.jump_to("$z");
        assert!(matches!(
            state.take(answer(&z, true)),
            Some(ForFrontEnd::Reveal(event_id)) if event_id == "$z"
        ));
    }

    #[test]
    fn a_search_hit_is_looked_for_only_where_its_room_opened() {
        let mut state = invited();
        state.open(&RoomKey::from("!a"));
        state.enter_thread("$root");
        // The open room again: out of its thread, and looked for there.
        let (opening, reveal) = state.open_hit(&RoomKey::from("!a"), "$1");
        assert_eq!(opening, Opening::Again { left_thread: true });
        assert!(matches!(reveal, Some(Command::Reveal { event_id, .. }) if event_id == "$1"));
        // Another room opens, and the message is looked for in it.
        let (opening, reveal) = state.open_hit(&RoomKey::from("!b"), "$2");
        assert!(matches!(opening, Opening::Opened { .. }));
        assert!(matches!(reveal, Some(Command::Reveal { event_id, .. }) if event_id == "$2"));
        // A room no longer listed, or an invitation, does not open: the
        // message is not looked for in the room that stays open.
        assert!(matches!(
            state.open_hit(&RoomKey::from("!gone"), "$3"),
            (Opening::NotListed, None)
        ));
        let (opening, reveal) = state.open_hit(&RoomKey::from("!party"), "$4");
        assert!(matches!(opening, Opening::Invitation { .. }) && reveal.is_none());
        assert_eq!(state.open_room.as_ref().map(RoomKey::as_str), Some("!b"));
    }

    /// The rooms of `two_accounts`, and an invitation "!party".
    fn invited() -> ClientState {
        let mut state = two_accounts();
        let mut rooms = state.rooms.clone();
        rooms.push(RoomEntry {
            is_invite: true,
            ..room("!party", 0)
        });
        state.set_rooms(rooms);
        state
    }

    #[test]
    fn an_invitation_the_front_end_asked_about_itself_is_joined_at_once() {
        let mut state = invited();
        let joined = state.accept(&RoomKey::from("!party"));
        assert!(matches!(&joined.commands()[..], [Command::Open(room)] if room == "!party"));
        assert_eq!(
            state.open_room.as_ref().map(RoomKey::as_str),
            Some("!party")
        );
        // A room that is not listed is not waited for: listed later as
        // an invitation, it is asked about like any other.
        let mut state = two_accounts();
        assert_eq!(state.accept(&RoomKey::from("!party")), Opening::NotListed);
        let mut rooms = state.rooms.clone();
        rooms.push(RoomEntry {
            is_invite: true,
            ..room("!party", 0)
        });
        state.set_rooms(rooms);
        assert!(matches!(
            state.open(&RoomKey::from("!party")),
            Opening::Invitation { .. }
        ));
        // A room joined long ago opens as ever, and leaves nothing behind.
        let mut state = invited();
        assert!(matches!(
            state.accept(&RoomKey::from("!a")),
            Opening::Opened { .. }
        ));
        assert!(matches!(
            state.open(&RoomKey::from("!party")),
            Opening::Invitation { .. }
        ));
    }

    #[test]
    fn an_invitation_is_asked_about_first_and_joined_when_opened_again_soon() {
        let mut state = invited();
        state.open(&RoomKey::from("!a"));
        let first = state.open(&RoomKey::from("!party"));
        assert_eq!(
            first,
            Opening::Invitation {
                name: "!PARTY".into()
            }
        );
        assert!(first.commands().is_empty());
        assert_eq!(state.open_room.as_ref().map(RoomKey::as_str), Some("!a"));
        assert!(state.invitation_asked().is_some());
        // Again: joined.
        let second = state.open(&RoomKey::from("!party"));
        assert!(matches!(&second.commands()[..], [Command::Open(room)] if room == "!party"));
        assert_eq!(state.invitation_asked(), None);

        // Another room opened in between, the front end saying the user
        // went on, or a long while: asked again.
        let mut state = invited();
        state.open(&RoomKey::from("!party"));
        state.open(&RoomKey::from("!a"));
        assert!(matches!(
            state.open(&RoomKey::from("!party")),
            Opening::Invitation { .. }
        ));
        state.forget_invitation();
        assert!(matches!(
            state.open(&RoomKey::from("!party")),
            Opening::Invitation { .. }
        ));
        state.invite_asked = Some(("!party".into(), Instant::now() - INVITATION_ASKED));
        assert!(matches!(
            state.open(&RoomKey::from("!party")),
            Opening::Invitation { .. }
        ));
        assert_eq!(state.open_room.as_ref().map(RoomKey::as_str), Some("!a"));
    }

    #[test]
    fn a_room_a_command_asked_for_opens_without_asking_though_listed_as_an_invitation() {
        // "/join" of a room one was invited to: the list may still call
        // it an invitation when the account says to go there.
        let mut state = invited();
        assert!(matches!(
            state.take(Update::GoTo("!party".into())),
            Some(ForFrontEnd::Show(room)) if room == "!party"
        ));
        assert!(matches!(
            state.open(&RoomKey::from("!party")),
            Opening::Opened { .. }
        ));
    }

    #[test]
    fn a_room_that_opens_by_itself_never_answers_the_question_about_an_invitation() {
        // The room open last time is an invitation now; every room list
        // of the start shows it again.
        let mut state = invited();
        assert!(matches!(
            state.show(&RoomKey::from("!party")),
            Opening::Invitation { .. }
        ));
        let asked = state.invitation_asked();
        assert!(asked.is_some());
        assert!(matches!(
            state.show(&RoomKey::from("!party")),
            Opening::Invitation { .. }
        ));
        assert_eq!(state.open_room, None);
        // The question stands as it was put: the user's own open joins.
        assert_eq!(state.invitation_asked(), asked);
        assert!(matches!(
            state.open(&RoomKey::from("!party")),
            Opening::Opened { .. }
        ));

        // The user asked, and the room is shown by itself right after.
        let mut state = invited();
        assert!(matches!(
            state.open(&RoomKey::from("!party")),
            Opening::Invitation { .. }
        ));
        assert!(matches!(
            state.show(&RoomKey::from("!party")),
            Opening::Invitation { .. }
        ));
        assert_eq!(state.open_room, None);
        // Any other room shows as it opens.
        assert!(matches!(
            state.show(&RoomKey::from("!a")),
            Opening::Opened { .. }
        ));
    }

    #[test]
    fn the_invitation_of_the_open_room_is_asked_about_and_then_joined() {
        // Kicked and invited again while the room is shown.
        let mut state = two_accounts();
        state.open(&RoomKey::from("!a"));
        let mut rooms = state.rooms.clone();
        rooms[0].is_invite = true;
        state.set_rooms(rooms);
        assert!(matches!(
            state.open(&RoomKey::from("!a")),
            Opening::Invitation { .. }
        ));
        let second = state.open(&RoomKey::from("!a"));
        assert_eq!(
            second,
            Opening::Opened {
                room: "!a".into(),
                previous: Some("!a".into())
            }
        );
        assert!(matches!(&second.commands()[..], [Command::Open(room)] if room == "!a"));
        // The front end's own "join" does the same.
        let mut state = two_accounts();
        state.open(&RoomKey::from("!a"));
        let mut rooms = state.rooms.clone();
        rooms[0].is_invite = true;
        state.set_rooms(rooms);
        assert!(matches!(
            state.accept(&RoomKey::from("!a")),
            Opening::Opened { .. }
        ));
    }

    #[test]
    fn rooms_asked_for_are_waited_for_each_for_a_while_and_until_joined() {
        // Two "/join"s, the second answered first: both open unasked.
        let mut state = invited();
        let mut rooms = state.rooms.clone();
        rooms.push(RoomEntry {
            is_invite: true,
            ..room("!club", 0)
        });
        state.set_rooms(rooms.clone());
        state.take(Update::GoTo("!party".into()));
        state.take(Update::GoTo("!club".into()));
        assert!(matches!(
            state.show(&RoomKey::from("!party")),
            Opening::Opened { .. }
        ));
        assert!(matches!(
            state.show(&RoomKey::from("!club")),
            Opening::Opened { .. }
        ));

        // Listed as joined: no longer waited for. Left, and invited
        // again later, it is asked about.
        let mut state = invited();
        state.take(Update::GoTo("!party".into()));
        let mut joined = state.rooms.clone();
        joined[3].is_invite = false;
        state.set_rooms(joined.clone());
        assert!(state.wanted.is_empty());
        joined[3].is_invite = true;
        state.set_rooms(joined);
        assert!(matches!(
            state.open(&RoomKey::from("!party")),
            Opening::Invitation { .. }
        ));

        // Asked for long ago (the room list never called it joined).
        let mut state = invited();
        state
            .wanted
            .insert("!party".into(), Instant::now() - INVITATION_ASKED);
        assert!(matches!(
            state.show(&RoomKey::from("!party")),
            Opening::Invitation { .. }
        ));
    }

    #[test]
    fn a_room_to_go_to_waits_until_it_is_listed() {
        let mut state = two_accounts();
        state.goto = Some("!new".into());
        assert_eq!(state.take_goto(), None);
        let mut rooms = state.rooms.clone();
        rooms.push(room("!new", 0));
        state.set_rooms(rooms);
        assert_eq!(state.take_goto(), Some("!new".into()));
        assert_eq!(state.goto, None);
    }

    #[test]
    fn new_messages_notify_once_the_start_settled_unless_their_room_is_watched() {
        let mut state = ClientState::default();
        // Told at once, not waiting for a message's words.
        state.prefs.notification_text = false;
        // Counts filling in at the start are not news.
        assert!(rooms(&mut state, &[("!a", 2)]).is_empty());
        state.started = Instant::now() - NOTIFICATION_WARMUP;
        assert_eq!(rooms(&mut state, &[("!a", 3), ("!b", 1)]), ["!A", "!B"]);
        // The same counts again, or fewer: nothing.
        assert!(rooms(&mut state, &[("!a", 3), ("!b", 0)]).is_empty());
        assert_eq!(state.rooms.len(), 2);

        // The open room, while the user looks: nothing; once away: news.
        state.open_room = Some("!a".into());
        assert!(rooms(&mut state, &[("!a", 4)]).is_empty());
        state.focused = false;
        assert_eq!(rooms(&mut state, &[("!a", 5)]), ["!A"]);

        // Switched off.
        state.prefs.notifications = false;
        assert!(rooms(&mut state, &[("!a", 6), ("!b", 9)]).is_empty());
    }

    #[test]
    fn the_first_message_in_a_room_marked_unread_notifies() {
        let mut state = ClientState::default();
        state.prefs.notification_text = false;
        state.started = Instant::now() - NOTIFICATION_WARMUP;
        // Marked unread: it counts one, and that is no news.
        let marked = RoomEntry {
            marked_unread: true,
            ..room("!a", 1)
        };
        assert!(state.set_rooms(vec![marked]).is_empty());
        // A message comes: still one, now a real one.
        let titles: Vec<String> = state
            .set_rooms(vec![room("!a", 1)])
            .into_iter()
            .map(|news| news.title)
            .collect();
        assert_eq!(titles, ["!A"]);
    }

    #[test]
    fn an_account_added_later_brings_its_unread_rooms_without_news() {
        let mut state = two_accounts();
        // As at a start with one account only.
        state.accounts.truncate(1);
        state.accounts_seen.clear();
        state.last_unread.clear();
        let first: Vec<RoomEntry> = state
            .rooms
            .iter()
            .filter(|r| r.account == 0)
            .cloned()
            .collect();
        state.set_rooms(first.clone());
        state.started = Instant::now() - NOTIFICATION_WARMUP;
        state.prefs.notification_text = false;
        // "work" signs in from the dialog: its rooms come with what is
        // unread in them.
        let work = two_accounts();
        state.accounts = work.accounts.clone();
        let mut all = first;
        all.extend(
            work.rooms
                .iter()
                .filter(|r| r.account == 1)
                .cloned()
                .map(|mut room| {
                    room.unread = 3;
                    room
                }),
        );
        assert!(state.set_rooms(all.clone()).is_empty());
        // The first account's rooms still tell.
        all[0].unread += 1;
        assert_eq!(state.set_rooms(all).len(), 1);
    }

    #[test]
    fn signing_in_to_an_app_started_without_an_account_brings_no_news() {
        let mut state = two_accounts();
        state.accounts.truncate(1);
        state.accounts_seen.clear();
        state.last_unread.clear();
        state.prefs.notification_text = false;
        // Signed in a while after the start: the first list of all.
        state.started = Instant::now() - NOTIFICATION_WARMUP;
        let mut rooms: Vec<RoomEntry> = state
            .rooms
            .iter()
            .filter(|r| r.account == 0)
            .cloned()
            .collect();
        for room in &mut rooms {
            room.unread = 3;
        }
        assert!(state.set_rooms(rooms).is_empty());
    }

    #[test]
    fn a_profile_name_used_again_in_one_run_brings_its_unread_rooms_without_news() {
        let mut state = two_accounts();
        let all = state.rooms.clone();
        state.set_rooms(all.clone());
        state.started = Instant::now() - NOTIFICATION_WARMUP;
        // "work" is signed out, and another account signs in under that
        // name: its rooms (the same room among them) come with what is
        // unread in them.
        let work = state.accounts[1].clone();
        state.forget_account(1);
        state.accounts.push(work);
        let unread: Vec<RoomEntry> = all
            .into_iter()
            .map(|mut room| {
                if room.account == 1 {
                    room.unread = 3;
                }
                room
            })
            .collect();
        assert!(state.set_rooms(unread).is_empty());
    }

    #[test]
    fn a_signed_out_accounts_rooms_are_no_longer_waited_for() {
        let mut state = two_accounts();
        state.goto = Some("work/!new".into());
        state.wanted.insert("work/!new".into(), Instant::now());
        state.wanted.insert("!other".into(), Instant::now());
        state.invite_asked = Some(("work/!party".into(), Instant::now()));
        state.forget_account(1);
        assert_eq!(state.goto, None);
        assert_eq!(state.invite_asked, None);
        assert_eq!(state.wanted.keys().collect::<Vec<_>>(), ["!other"]);
    }

    fn item(event_id: &str) -> Item {
        Item {
            event_id: event_id.into(),
            ..Item::default()
        }
    }

    fn timeline(room: &str, event_id: &str) -> Update {
        Update::Timeline {
            room: room.into(),
            items: vec![item(event_id)],
        }
    }

    fn thread(room: &str, root: &str, event_id: &str) -> Update {
        Update::Thread {
            room: room.into(),
            root: root.into(),
            items: vec![item(event_id)],
        }
    }

    fn shown(state: &ClientState) -> Vec<&str> {
        state
            .items
            .iter()
            .map(|item| item.event_id.as_str())
            .collect()
    }

    #[test]
    fn only_news_of_the_conversation_shown_is_taken() {
        let mut state = two_accounts();
        state.open(&RoomKey::from("!a"));
        assert!(state.take(timeline("!b", "$other")).is_none());
        assert!(matches!(
            state.take(timeline("!a", "$one")),
            Some(ForFrontEnd::Items)
        ));
        assert_eq!(shown(&state), ["$one"]);
        // A thread that is not shown says nothing.
        assert!(state.take(thread("!a", "$root", "$reply")).is_none());

        assert!(state.enter_thread("$root"));
        assert!(shown(&state).is_empty());
        // The room's own conversation waits while its thread is shown.
        assert!(state.take(timeline("!a", "$two")).is_none());
        assert!(state.take(thread("!a", "$else", "$reply")).is_none());
        assert!(matches!(
            state.take(thread("!a", "$root", "$reply")),
            Some(ForFrontEnd::Items)
        ));
        assert_eq!(shown(&state), ["$reply"]);

        let typing = |room: &str| Update::Typing {
            room: room.into(),
            names: vec!["Amy".into()],
        };
        assert!(state.take(typing("!b")).is_none());
        assert!(matches!(
            state.take(typing("!a")),
            Some(ForFrontEnd::Typing)
        ));
        assert_eq!(state.typing, ["Amy"]);
        let members = |room: &str| Update::Members {
            room: room.into(),
            members: vec![Member::default()],
        };
        assert!(state.take(members("!b")).is_none());
        assert!(matches!(
            state.take(members("!a")),
            Some(ForFrontEnd::Members)
        ));
        assert_eq!(state.members.len(), 1);
    }

    #[test]
    fn closing_leaves_nothing_of_the_room() {
        let mut state = two_accounts();
        assert!(!state.close());
        state.open(&RoomKey::from("!a"));
        state.enter_thread("$root");
        state.take(thread("!a", "$root", "$reply"));
        state.typing = vec!["Amy".into()];
        state.members = vec![Member::default()];
        assert!(state.close());
        assert_eq!((&state.open_room, &state.open_thread), (&None, &None));
        assert!(state.items.is_empty() && state.members.is_empty() && state.typing.is_empty());
    }

    #[test]
    fn a_thread_is_entered_from_the_room_or_another_thread() {
        let mut state = two_accounts();
        assert!(!state.enter_thread("$root"), "no room is open");
        state.open(&RoomKey::from("!a"));
        assert!(!state.enter_thread(""));
        assert!(state.enter_thread("$root"));
        assert!(!state.enter_thread("$root"), "it is shown already");
        assert!(state.enter_thread(crate::matrix::PINNED_VIEW));
        assert!(state.pinned_view());
    }

    #[test]
    fn a_thread_that_could_not_be_opened_leads_back_to_the_room() {
        let mut state = two_accounts();
        state.open(&RoomKey::from("!a"));
        state.enter_thread("$root");
        let failed = |room: &str, root: &str| Update::ThreadFailed {
            room: room.into(),
            root: root.into(),
        };
        // About a thread left meanwhile: nothing.
        assert!(state.take(failed("!a", "$else")).is_none());
        assert!(state.take(failed("!b", "$root")).is_none());
        assert!(matches!(
            state.take(failed("!a", "$root")),
            Some(ForFrontEnd::LeftThread { root }) if root == "$root"
        ));
        assert_eq!(state.open_thread, None);
        // The room's conversation, which the account went back to, shows.
        assert!(matches!(
            state.take(timeline("!a", "$one")),
            Some(ForFrontEnd::Items)
        ));
    }

    #[test]
    fn a_room_to_go_to_is_shown_once_it_is_listed() {
        let mut state = two_accounts();
        assert!(state.take(Update::GoTo("!new".into())).is_none());
        let listed = Update::Rooms(vec![room("!a", 0), room("!new", 0)]);
        let Some(ForFrontEnd::Rooms { show, .. }) = state.take(listed) else {
            panic!("rooms");
        };
        assert_eq!(show.as_ref().map(RoomKey::as_str), Some("!new"));
        assert!(matches!(
            state.take(Update::GoTo("!a".into())),
            Some(ForFrontEnd::Show(room)) if room == "!a"
        ));
        // What is not about rooms goes on to the front end; what is the
        // accounts' own never does.
        assert!(matches!(
            state.take(Update::Notice("hello".into())),
            Some(ForFrontEnd::Notice(_))
        ));
        assert!(
            state
                .take(Update::Sync(crate::matrix::SyncStatus::Online))
                .is_none()
        );
        assert!(state.take(Update::OwnName("Me".into())).is_none());
        assert!(state.take(Update::Verified(true)).is_none());
    }
}

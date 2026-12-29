// SPDX-License-Identifier: MPL-2.0

//! UI state and input handling. Pure logic: it turns key, mouse and backend
//! events into state changes plus [`Command`]s for the backend, and never
//! touches the terminal or the network itself.

use std::collections::{HashMap, HashSet};

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};

use crate::{
    client_state::{ForFrontEnd, Opening},
    composed::Composed,
    input::Input,
    matrix::{Command, SyncStatus},
    model::{Conversation, Item, ItemKind, Member, PollFormat, RoomEntry, VerifyState},
    room_key::RoomKey,
    theme::{self, Theme},
    verify::VerifyInput,
};
use mothrix_core::{catch_up::Step, theme::Palette, theme_choice::ThemeChoice};

mod accounts;
mod actions;
mod dialogs;
mod drafts_dialog;
mod edit_history;
mod effects;
mod emoji_picker;
mod format_menu;
mod help;
mod info_panel;
mod keys_dialog;
mod overlay;
mod polls_dialog;
mod reminders_dialog;
mod room_settings;
mod roominfo;
mod select_text;
mod settings;
mod sidebar;
mod spell_languages;
mod suggestions;
mod updates;
mod viewport;

pub use crate::accounts::Account;
pub use crate::pictures::{Graphics, Pictures};
pub use effects::Effect;

pub use emoji_picker::{CELL_WIDTH, EmojiPicker, GridRow, PickFor, reveal as emoji_picker_reveal};

pub use overlay::{Overlay, Overlays, RecoveryKey, ResetPrompt, SettingsDialog};

pub use sidebar::{Badge, Cursor, SidebarRow};

pub use edit_history::EditHistory;
pub use info_panel::{Border, InfoPanel, columns};
pub use room_settings::RoomSettingsDialog;
pub use roominfo::{InfoAction, InfoConfirm, InfoInput, InfoMode, RoomInfo};

pub use accounts::{
    ADD_FIELDS, AccountRequest, AccountsAction, AccountsDialog, AccountsMode, AddForm,
};

pub use dialogs::{
    RoomMenu, RoomMenuItem, Search, SectionEdit, SectionManager, SectionPicker, SectionRow,
};

pub use drafts_dialog::DraftsDialog;
pub use format_menu::FormatMenu;
pub use help::{Help, HelpLine};
pub use keys_dialog::{KeysDialog, Listening};
pub use polls_dialog::PollsDialog;
pub use reminders_dialog::RemindersDialog;
pub use select_text::{Drag, ScreenText, TextSelect, rows as select_text_rows};
pub use settings::Setting;
pub use spell_languages::SpellLanguages;

pub use suggestions::Popup;

pub use viewport::Viewport;

/// How many suggestions the @-mention popup shows.
pub const MENTION_ROWS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Timeline,
    Composer,
    /// The room info beside the conversation.
    Panel,
}

/// The commands of the message box: (name, what it does, takes an argument).
/// Two clicks on a message within this are a double-click.
const DOUBLE_CLICK: std::time::Duration = std::time::Duration::from_millis(400);

pub const COMMANDS: [(&str, &str, bool); 27] = [
    ("me", "<action>  say what you are doing", true),
    (
        "poll",
        "Question | Answer 1 | Answer 2 [--multi] [--hidden]",
        true,
    ),
    (
        "file",
        "<path> [| caption]  send a file (also /upload)",
        true,
    ),
    ("paste", "send the picture on the clipboard", false),
    ("search", "[words]  search messages", true),
    ("drafts", "where something is written and not sent", false),
    (
        "reminders",
        "the messages you asked to be reminded of, the due ones first",
        false,
    ),
    (
        "polls",
        "the open polls you have not voted in, among what is loaded",
        false,
    ),
    (
        "catchup",
        "[account or section | skip | stop]  go once through its unread chats, as they are now",
        false,
    ),
    ("settings", "open the settings", false),
    ("help", "every key and command", false),
    ("accounts", "add, rename or sign out accounts", false),
    (
        "verify",
        "[who]  verify this device with another of yours, or a person",
        false,
    ),
    (
        "recover",
        "<recovery key>  read older encrypted messages",
        true,
    ),
    (
        "backup",
        "[new]  set up key backup, or make a new recovery key",
        false,
    ),
    (
        "reset-identity",
        "start over with encryption when all else is lost",
        false,
    ),
    ("theme", "<name>  switch the colours", true),
    ("pins", "show the pinned messages of this room", false),
    ("stop", "stop the audio that is playing", false),
    ("update", "install a new release of mothrix", false),
    (
        "info",
        "who is in this room, and what can be done here",
        false,
    ),
    (
        "invite",
        "<@user:server>  invite someone into this room",
        true,
    ),
    ("dm", "<@user:server>  start a direct chat", true),
    ("room", "<name>  make a new private room", true),
    ("join", "<#room:server>  join a room", true),
    ("leave", "leave this room", false),
    ("quit", "leave mothrix (also /q)", false),
];

/// A Matrix id cut in the middle to at most `max` characters; some
/// servers hand out very long ones.
pub fn short_id(id: &str, max: usize) -> String {
    let chars: Vec<char> = id.chars().collect();
    if chars.len() <= max.max(5) {
        return id.to_owned();
    }
    let keep = max.max(5) - 1;
    let head: String = chars[..keep.div_ceil(2)].iter().collect();
    let tail: String = chars[chars.len() - keep / 2..].iter().collect();
    format!("{head}…{tail}")
}

/// What Enter in the message box does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Compose {
    Message,
    Reply { event_id: String, label: String },
    Edit { event_id: String },
}

/// The strip shown under the conversation while a message is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bar {
    Actions,
    Emoji,
    /// The answers of the selected poll, to vote with.
    Vote,
    ConfirmDelete,
    ConfirmEndPoll,
}

/// Buttons of the selected-message strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BarAction {
    /// Copy only the code blocks of the message.
    CopyCode,
    /// Unfold or fold a long message.
    Expand,
    /// Open the thread of the message, or start one.
    Thread,
    /// Pin the message for everyone in the room, or unpin it.
    Pin,
    /// Send a copy into another room.
    Forward,
    Reply,
    React,
    Edit,
    Delete,
    Open,
    /// Put the message text on the clipboard.
    Copy,
    /// Choose a part of the message's text to copy.
    SelectText,
    /// Show the versions of an edited message.
    History,
    /// Go to the message it replies to.
    Quoted,
    /// Ask when to be reminded of the message.
    Remind,
    Emoji(String),
    /// Open the emoji picker to react with any emoji.
    MoreEmoji,
    /// Show the poll's answers to vote with.
    Vote,
    /// Vote for this answer (by its id), or take the vote back where
    /// several may be chosen.
    VoteFor(String),
    /// Ask whether to end one's own poll.
    EndPoll,
    ConfirmDelete,
    ConfirmEndPoll,
    /// Back out of a confirmation or the emoji row; closes the strip otherwise.
    Cancel,
}

/// What a click on a screen region does. Regions are rebuilt on every draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HitAction {
    OpenRoom(RoomKey),
    FocusComposer,
    FocusTimeline,
    OpenThread(String),
    CloseThread,
    /// Go to the message with this event id, which a reply quotes.
    GoTo(String),
    /// Open this web address in the browser.
    OpenLink(String),
    /// Select (or deselect) the message with this event id.
    Select(String),
    Vote {
        poll_event_id: String,
        answer_id: String,
    },
    React {
        event_id: String,
        key: String,
    },
    AskEndPoll(String),
    Bar(BarAction),
    JumpToBottom,
    NextTheme,
    NextSort,
    /// List only unread chats, or all again.
    ToggleUnread,
    /// Fold or unfold this sidebar section.
    ToggleSection(String),
    /// Show all accounts (`None`) or only one.
    AccountTab(Option<usize>),
    /// Choose this row of the section picker.
    SectionPick(SectionRow),
    SectionEdit(SectionEdit),
    /// Choose this entry of a room's right-click menu.
    RoomMenuPick(RoomMenuItem),
    /// Copy one code block of a message.
    CopyCode {
        event_id: String,
        index: usize,
    },
    /// Show a long message in full, or fold it again.
    ToggleExpand(String),
    /// Put a `/poll` example into the message box.
    PollTemplate,
    /// Tick or untick the language in this row of the spelling languages.
    SpellLanguage(usize),
    /// Wait for a new key for this row of the keys dialog.
    KeyRow(usize),
    /// Start a `/file` line with path suggestions.
    FileTemplate,
    /// Open the emoji picker for the message box.
    OpenEmojiPicker,
    /// Open the format menu (where its button is).
    OpenFormatMenu {
        x: u16,
        y: u16,
    },
    /// Apply this format to the message box.
    FormatPick(crate::format::Format),
    /// Take this emoji of the picker.
    EmojiPick(String),
    /// Complete the @-mention with this suggestion (index into the popup).
    MentionPick(usize),
    Verify(VerifyInput),
    OpenSettings,
    Accounts(AccountsAction),
    RoomInfo(InfoAction),
    /// Choose the next value of this row of the room settings.
    RoomSetting(usize),
    /// Set the value chosen in the room settings.
    RoomSettingSet,
    /// Drop what was chosen in the room settings, or close them.
    RoomSettingBack,
    /// Open the room info beside the conversation, or close it.
    ToggleInfoPanel,
    /// Give the keys to the room info beside the conversation.
    FocusPanel,
    /// Begin dragging this border.
    Border(Border),
    /// Forward the chosen message to this room.
    ForwardTo(RoomKey),
    /// Open the conversation this draft was written in.
    OpenDraft(Conversation),
    /// Show what was written in the drafts listed, or only where again.
    DraftTexts,
    /// A row of the reminders dialog: the cursor goes there, and from
    /// there to its message.
    Reminder {
        room: RoomKey,
        event_id: String,
    },
    /// Take this row of the times a reminder is offered for.
    ReminderTime(usize),
    /// Dismiss the reminder under the reminders dialog's cursor.
    DismissReminder,
    /// Ask for another time for the reminder under the cursor.
    RescheduleReminder,
    /// Open this poll of the polls dialog: its room, at its message.
    OpenPoll {
        room: RoomKey,
        event_id: String,
    },
    /// Change this setting.
    Setting(Setting),
    OpenSearch,
    /// Search this chat (`false`) or all chats (`true`).
    SearchScope(bool),
    /// Open this search result.
    SearchHit {
        room: RoomKey,
        event_id: String,
    },
    CloseDialogs,
    /// Swallow the click (the area under an open dialog).
    Blocked,
    CancelCompose,
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub rect: Rect,
    pub action: HitAction,
}

/// The dialog for choosing where a message is forwarded to.
#[derive(Clone, Debug)]
pub struct Forward {
    pub event_id: String,
    pub filter: Input,
    /// The room the cursor is on, not its row: the list is in the order
    /// of the newest messages, and one arriving anywhere moves the rows
    /// before Enter lands.
    pub on: Option<RoomKey>,
}

/// A message being written, set aside while an earlier one is edited:
/// its text, who is mentioned in it, and the message it answers.
#[derive(Clone, Debug)]
struct SetAside {
    text: String,
    mentions: Vec<Member>,
    answering: Option<Compose>,
}

pub struct App {
    /// What core keeps of the accounts and rooms (not the state file).
    pub state: crate::client_state::ClientState,
    /// New releases of mothrix itself, as core's watcher knows them.
    pub updates: crate::update::watch::Known,
    /// Where the time comes from, for the reminders: this computer's
    /// clock, or the moment a test names.
    pub clock: crate::reminders::Clock,
    /// The messages whose reminder was dismissed or put to another time
    /// from the list since the state file was written: the file is told
    /// of these also where their account does not run here
    /// ([`App::take_reminders_changed`]).
    reminders_changed: Vec<(RoomKey, String)>,
    /// The message clicked last, and when: for double-clicks.
    last_click: Option<(String, std::time::Instant)>,
    /// Until when a dialog that came up by itself (someone asks to
    /// verify, the emoji to compare, the recovery key) takes no key: the
    /// Enter of someone who was writing a message would else accept the
    /// request, confirm emoji never looked at, or close the key.
    settles: Option<std::time::Instant>,
    /// What was in the message box when an edit of an earlier message
    /// began; back there when the edit is sent or given up.
    set_aside: Option<SetAside>,
    /// A conversation's draft that a command typed with no room open
    /// took the box from when the room opened: back in the box once the
    /// command has run, and kept as the draft meanwhile.
    draft_waiting: Option<(Conversation, String)>,
    /// The accounts dialog's form of a sign-in under way, as it was sent
    /// (and the last line about it), until it ends.
    signing_in: Option<Box<AddForm>>,
    /// How long that is.
    pub(crate) key_guard: std::time::Duration,
    /// What is to be done outside, in order (see [`Effect`]).
    effects: Vec<Effect>,
    /// The dialogs and menus open over the main screen.
    pub overlays: Overlays,
    /// The last frame could not show the dialog on top, or not all of
    /// what it asks about (a terminal too small; set while drawing, as
    /// the click targets are): it takes no key but Esc.
    pub overlay_unseen: bool,
    /// The same of the room info beside the conversation: the last
    /// frame listed none of the room's people, whom its keys are about.
    pub panel_unseen: bool,
    /// The same of the popup above the message box: the last frame had
    /// no room for a row of it, so it takes no keys (Enter, Tab and the
    /// arrows do what they do without it).
    pub popup_unseen: bool,
    /// The colours drawn: those of `themes.shown()`.
    pub theme: Theme,
    /// Which theme is shown, and what the config keeps of it.
    pub themes: ThemeChoice,
    /// Long messages the user unfolded.
    pub expanded: HashSet<String>,
    /// Which emoji the user takes most, for the reaction bar and `:`.
    pub emoji_usage: crate::emoji::Usage,
    /// What each key does: the built-in keys, or the config's own.
    pub keymap: crate::keys::Keymap,
    /// The config's `[keys]` as written, which the keys dialog changes
    /// and the config file keeps.
    pub key_config: std::collections::BTreeMap<String, crate::config::Keys>,
    /// The text we last told the room we were writing (empty: not writing).
    typing_told: String,
    /// The room that was told so (its key: the account it belongs to can
    /// have moved in the list since).
    typing_room: RoomKey,
    /// The room to open again once it is listed (the one open last time).
    reopen: Option<RoomKey>,
    /// Drafts or the open room changed; the main loop saves them (the
    /// drafts, which `state` holds, also with its `drafts_dirty`).
    pub state_dirty: bool,
    /// Where the room list's cursor is (keyboard navigation).
    pub cursor: Cursor,
    /// Cursor position the sidebar last scrolled into view.
    pub sidebar_cursor_seen: Cursor,
    pub sidebar_scroll: usize,
    pub filter: Input,
    pub filtering: bool,
    /// Which lines of the conversation are in view.
    pub viewport: Viewport,
    /// Event id of the selected message.
    pub selected: Option<String>,
    pub bar: Bar,
    pub composer: Input,
    pub compose: Compose,
    /// Mentions completed in the current composer text.
    composer_mentions: Vec<Member>,
    /// How many updates were taken (see `ui::conversation::Made`).
    pub(crate) updates_taken: u64,
    /// The conversation as laid out last, and from what.
    pub(crate) laid_out: Option<(
        crate::ui::conversation::Made,
        std::rc::Rc<crate::ui::conversation::Layout>,
    )>,
    /// Whether that is used again while nothing it was made from changed.
    /// Not in tests, which also change messages in place.
    pub(crate) keeps_layout: bool,
    /// The files last found for a path being typed: (what was typed,
    /// when, what was found).
    #[allow(clippy::type_complexity)]
    pub(crate) path_cache:
        std::cell::RefCell<Option<(String, std::time::Instant, Vec<(String, String)>)>>,
    /// What belongs to a conversation's draft besides its text: who is
    /// mentioned in it, and the message it answers. Goes with the draft
    /// (a room left: [`App::forget_room`]).
    #[allow(clippy::type_complexity)]
    draft_extras: HashMap<Conversation, (Vec<Member>, Option<Compose>)>,
    pub mention_selected: usize,
    /// Esc closed the popup; typing more opens it again.
    mention_hidden: bool,
    /// The pictures of the conversation shown, and how they are drawn.
    pub pictures: Pictures,
    /// Languages of the loaded dictionaries (empty until loaded).
    pub spell_languages: Vec<String>,
    /// Languages chosen for spelling that have no dictionary installed.
    pub spell_missing: Vec<String>,
    /// Where dictionaries are looked for (`spell::dictionary_dirs`).
    pub dictionary_dirs: Vec<std::path::PathBuf>,
    /// Checking the message box: what it marks, what LanguageTool is
    /// asked, the words never marked.
    pub(crate) checking: crate::checking::Checking,
    /// The marked word under the cursor and its corrections.
    spell_popup: Option<dialogs::SpellPopup>,
    /// Where the message box text was drawn, for click-to-place-cursor.
    pub composer_text_area: Rect,
    pub composer_first_row: usize,
    pub focus: Focus,
    pub notice: Option<String>,
    pub should_quit: bool,

    // Filled in by the last draw; used for mouse hit-testing and scrolling.
    pub hits: Vec<Hit>,
    pub sidebar_area: Rect,
    pub timeline_area: Rect,
    /// How wide the screen was.
    pub screen_width: u16,
    /// The room info beside the conversation, while it is open.
    pub panel: Option<InfoPanel>,
    /// A border being dragged.
    pub resizing: Option<Border>,
    /// The conversation's text as drawn, for copying part of it.
    pub timeline_text: ScreenText,
    /// A drag over the conversation, while the button is held.
    pub drag: Option<Drag>,
    /// What the press that began it does if it was a click after all.
    drag_click: Option<HitAction>,
    /// Where the last left click was (a double-click copies the word there).
    pointer: Position,
}

impl App {
    pub fn new(theme: Theme, user_id: String) -> Self {
        Self {
            state: crate::client_state::ClientState::new(vec![Account {
                profile: "default".to_owned(),
                label: "default".to_owned(),
                user_id,
                own_name: None,
                sync: SyncStatus::Connecting,
                verified: None,
                iserv: false,
            }]),
            updates: crate::update::watch::Known::new(crate::update::Build::Development, false),
            clock: crate::reminders::Clock::Wall,
            reminders_changed: Vec::new(),
            last_click: None,
            settles: None,
            set_aside: None,
            draft_waiting: None,
            signing_in: None,
            // Tests press their keys at once.
            key_guard: std::time::Duration::from_millis(if cfg!(test) { 0 } else { 900 }),
            overlays: Overlays::default(),
            overlay_unseen: false,
            popup_unseen: false,
            panel_unseen: false,
            viewport: Viewport::default(),
            effects: Vec::new(),
            theme,
            themes: ThemeChoice::default(),
            expanded: HashSet::new(),
            emoji_usage: crate::emoji::Usage::default(),
            keymap: crate::keys::Keymap::default(),
            key_config: std::collections::BTreeMap::new(),
            typing_told: String::new(),
            typing_room: RoomKey::default(),
            reopen: None,
            state_dirty: false,
            cursor: Cursor::Nowhere,
            sidebar_cursor_seen: Cursor::Nowhere,
            sidebar_scroll: 0,
            filter: Input::default(),
            filtering: false,
            selected: None,
            bar: Bar::Actions,
            composer: Input::default(),
            compose: Compose::Message,
            composer_mentions: Vec::new(),
            updates_taken: 0,
            laid_out: None,
            keeps_layout: !cfg!(test),
            path_cache: std::cell::RefCell::new(None),
            draft_extras: HashMap::new(),
            mention_selected: 0,
            mention_hidden: false,
            pictures: Pictures::default(),
            spell_languages: Vec::new(),
            spell_missing: Vec::new(),
            dictionary_dirs: crate::spell::dictionary_dirs(),
            checking: Default::default(),
            spell_popup: None,
            composer_text_area: Rect::default(),
            composer_first_row: 0,
            focus: Focus::Sidebar,
            notice: None,
            should_quit: false,
            hits: Vec::new(),
            sidebar_area: Rect::default(),
            timeline_area: Rect::default(),
            screen_width: 0,
            panel: None,
            resizing: None,
            timeline_text: ScreenText::default(),
            drag: None,
            drag_click: None,
            pointer: Position::default(),
        }
    }

    pub fn open_room_entry(&self) -> Option<&RoomEntry> {
        let open = self.state.open_room.as_ref()?;
        self.state.rooms.iter().find(|room| room.id == *open)
    }

    pub fn selected_item(&self) -> Option<&Item> {
        let id = self.selected.as_deref()?;
        self.state.items.iter().find(|item| item.event_id == id)
    }

    /// The account commands without a room go to: the one of the open
    /// room, else the one being shown, else the one the cursor is in.
    pub fn active_account(&self) -> usize {
        crate::accounts::FrontEnd::active_account(self)
    }

    pub fn account(&self) -> &Account {
        &self.state.accounts[self.active_account()]
    }

    /// Show a long message in full, or fold it again.
    fn toggle_expand(&mut self, event_id: &str) {
        if !self.expanded.remove(event_id) {
            self.expanded.insert(event_id.to_owned());
        }
    }

    fn copy_code(&mut self, event_id: &str, index: Option<usize>) {
        let Some(item) = self
            .state
            .items
            .iter()
            .find(|item| item.event_id == event_id)
        else {
            return;
        };
        let blocks = crate::codeblock::code_blocks(&item.body);
        let text = match index {
            Some(index) => blocks.get(index).cloned(),
            // From the keyboard: all the code in the message.
            None if !blocks.is_empty() => Some(blocks.join("\n\n")),
            None => None,
        };
        if let Some(text) = text {
            // Someone else's text, as the whole message is.
            self.effects
                .push(Effect::Copy(crate::message::copyable(&text)));
            self.notice = Some("Code copied to the clipboard.".to_owned());
        }
    }

    /// Open a room because the user said so (a key, a click).
    fn open(&mut self, room: RoomKey, commands: &mut Vec<Command>) {
        let left = self.state.conversation();
        let opening = self.state.open(&room);
        self.opened(room, left, opening, true, commands);
    }

    /// What follows from opening `room` here, from the conversation
    /// shown before (`left`); `by_user`: with a key or click, not by
    /// itself.
    fn opened(
        &mut self,
        room: RoomKey,
        left: Option<Conversation>,
        opening: Opening,
        by_user: bool,
        commands: &mut Vec<Command>,
    ) {
        // Whoever was told we are writing in the room we leave hears that
        // we stopped, before the backend turns to the other room.
        if matches!(opening, Opening::Opened { .. }) && !self.typing_told.is_empty() {
            // To the account that was told: the room now open can be
            // another one's, and a command without a room goes there.
            let told = self
                .state
                .rooms
                .iter()
                .find(|room| room.id == self.typing_room)
                .map(|room| room.account);
            match told {
                Some(account) if account == self.active_account() => {
                    commands.push(Command::Typing(false));
                }
                Some(account) => commands.push(Command::To {
                    account,
                    command: Box::new(Command::Typing(false)),
                }),
                // Its account is gone, and its backend with it.
                None => {}
            }
            self.typing_told.clear();
        }
        commands.extend(opening.commands());
        match opening {
            Opening::NotListed => return,
            // Opening it would accept it: the first time only asks (the
            // rule is the client state's).
            Opening::Invitation { name } => {
                // The room open last time is not waited for any longer:
                // every room list of the start would show it again.
                let last_time = self.reopen.as_ref() == Some(&room);
                if last_time {
                    self.reopen = None;
                }
                if last_time && !by_user {
                    // Nobody asked to open it now, so nothing is asked
                    // that the next Enter would answer.
                    self.state.forget_invitation();
                    self.notice = Some(format!(
                        "{name}, open last time, is an invitation now: marked in the list."
                    ));
                } else {
                    self.notice = Some(format!(
                        "{name} is an invitation: Enter or a click again joins it; its menu (right click, m) has \"Leave\" to turn it down."
                    ));
                }
                self.cursor = Cursor::Room(room);
                return;
            }
            Opening::Opened { .. } => {}
            // Clicking the room again leads out of a thread.
            Opening::Again { left_thread } => {
                self.went_to_room(&room);
                if left_thread {
                    self.changed_conversation(left);
                    self.reset_conversation();
                }
                return;
            }
        }
        self.went_to_room(&room);
        self.effects.push(Effect::RoomOpened(room.clone()));
        // Pictures of the room we are leaving are no longer needed.
        self.drop_pictures();
        self.viewport.follow_newest();
        self.notice = None;
        self.clear_selection();
        // What was typed with no room open (Enter said "Open a room
        // first.") was waiting for this one.
        let typed = Some(self.composer.text().to_owned())
            .filter(|typed| left.is_none() && !typed.trim().is_empty());
        self.changed_conversation(left);
        if let Some(typed) = typed {
            self.put_after_draft(&typed);
        }
        self.reopen = None;
        self.state_dirty = true;
    }

    /// `typed` into the message box after the draft found there, if there
    /// is one: neither is lost. A command is not made text that way: it
    /// takes the box alone, and the draft waits until it has run.
    fn put_after_draft(&mut self, typed: &str) {
        if typed.trim().is_empty() {
            return;
        }
        let draft = self.composer.text().to_owned();
        if draft.trim().is_empty() {
            self.composer.set(typed);
        } else if matches!(Composed::of(typed), Composed::Command { .. })
            && let Some(shown) = self.state.conversation()
        {
            self.composer.set(typed);
            self.draft_waiting = Some((shown, draft));
            self.notice =
                Some("This room's draft is back in the box once the command has run.".to_owned());
        } else {
            self.composer.set(&format!("{draft}\n{typed}"));
        }
    }

    /// The box was emptied (a command ran, a message went out): a draft
    /// that waited for that is back in it.
    fn draft_back(&mut self) {
        if !self.composer.text().trim().is_empty() {
            return;
        }
        if let Some((waiting, draft)) = self.draft_waiting.take() {
            if self.state.conversation().as_ref() == Some(&waiting) {
                self.composer.set(&draft);
            } else {
                self.draft_waiting = Some((waiting, draft));
            }
        }
    }

    /// The thread `root` could not be opened, and the room is shown in
    /// its place: the room's draft is back, with what was typed for the
    /// thread after it (the thread may never open, and would hide it).
    fn thread_failed(&mut self, root: String) {
        if matches!(self.compose, Compose::Edit { .. }) {
            self.cancel_compose();
        }
        let typed = self.composer.text().to_owned();
        let mentions = std::mem::take(&mut self.composer_mentions);
        if let Some(room) = self.state.open_room.clone() {
            self.state.drafts.clear(&room, Some(&root));
            self.draft_extras
                .remove(&Conversation::new(room, Some(root)));
        }
        self.changed_conversation(None);
        self.put_after_draft(&typed);
        self.composer_mentions.extend(mentions);
        self.reset_conversation();
        self.state_dirty = true;
    }

    /// The cursor and the keys go to the room just opened (or again).
    fn went_to_room(&mut self, room: &RoomKey) {
        self.cursor = Cursor::Room(room.clone());
        self.focus = Focus::Composer;
        self.filtering = false;
        self.filter.clear();
    }

    /// What was being written stays with the conversation it was written
    /// in (`left`, if one was shown), with who it mentions and what it
    /// answers (until mothrix ends); the message box takes the draft of
    /// the conversation shown now, if it has one. An edit of an earlier
    /// message is given up: what was set aside for it is the draft. So
    /// are forwarding a message and reacting to one from the picker (a
    /// room opened under them by a notification's click): their commands
    /// are about a message of the room open, which it no longer is.
    fn changed_conversation(&mut self, left: Option<Conversation>) {
        if matches!(self.compose, Compose::Edit { .. }) {
            self.cancel_compose();
        }
        let reacting = self
            .overlays
            .get::<EmojiPicker>()
            .is_some_and(|picker| matches!(picker.target, PickFor::React(_)));
        if reacting {
            self.overlays.close::<EmojiPicker>();
        }
        if self.overlays.take::<Forward>().is_some() || reacting {
            self.notice = Some("Given up: that message's room is no longer shown.".to_owned());
        }
        let mentions = std::mem::take(&mut self.composer_mentions);
        let answering = matches!(self.compose, Compose::Reply { .. }).then(|| self.compose.clone());
        self.compose = Compose::Message;
        if let Some(left) = left {
            self.keep_draft(&left);
            self.draft_waiting = None;
            if self
                .state
                .drafts
                .get(&left.room, left.thread.as_deref())
                .is_some()
            {
                self.draft_extras.insert(left, (mentions, answering));
            } else {
                self.draft_extras.remove(&left);
            }
        }
        self.composer.clear();
        let Some(shown) = self.state.conversation() else {
            return;
        };
        let extras = self.draft_extras.remove(&shown);
        if let Some(draft) = self.state.drafts.get(&shown.room, shown.thread.as_deref()) {
            let draft = draft.to_owned();
            self.composer.set(&draft);
            if let Some((mentions, answering)) = extras {
                self.composer_mentions = mentions;
                if let Some(answering) = answering {
                    self.compose = answering;
                }
            }
            // A draft found there is not being written: no notice for it
            // until it changes.
            if crate::composed::typing(&draft) {
                self.typing_told = draft;
                self.typing_room = shown.room.clone();
            }
        }
    }

    /// Keep what the message box holds as the draft of `conversation`
    /// (what may be kept is core's rule, [`crate::drafts::keepable`]).
    fn keep_draft(&mut self, conversation: &Conversation) {
        // While a message is edited, the draft is what was set aside
        // (which stays there: this is also asked at every save).
        let text = match (&self.compose, &self.set_aside) {
            (Compose::Edit { .. }, aside) => aside
                .as_ref()
                .map(|aside| aside.text.clone())
                .unwrap_or_default(),
            _ => self.composer.text().to_owned(),
        };
        // A draft that waits for a command keeps its place: as it was,
        // while the box holds the command or nothing, else with what was
        // written in the command's place after it.
        let text = match &self.draft_waiting {
            Some((waiting, draft)) if waiting == conversation => match Composed::of(&text) {
                Composed::Command { .. } | Composed::Nothing => draft.clone(),
                Composed::Message { .. } => format!("{draft}\n{text}"),
            },
            _ => text,
        };
        self.state
            .drafts
            .keep(&conversation.room, conversation.thread.as_deref(), &text);
    }

    /// The open room and the drafts, for the next start.
    pub fn session_state(&mut self) -> (Option<RoomKey>, crate::drafts::Drafts) {
        if let Some(shown) = self.state.conversation() {
            self.keep_draft(&shown);
        }
        (self.state.open_room.clone(), self.state.drafts.clone())
    }

    /// The reminders the last run kept (the state file's).
    pub fn restore_reminders(&mut self, reminders: crate::reminders::Reminders) {
        self.state.reminders = reminders;
    }

    /// The messages whose reminder the list changed since the last
    /// call. The state file takes the reminders of the accounts that run
    /// here as they are; of the others it keeps what it has (another
    /// mothrix may run with them), but for these, which were dismissed
    /// or put to another time here.
    pub fn take_reminders_changed(&mut self) -> Vec<(RoomKey, String)> {
        std::mem::take(&mut self.reminders_changed)
    }

    /// Pick up where the last run stopped: its drafts, and its open room
    /// as soon as that is listed.
    pub fn restore_session(&mut self, last_room: Option<RoomKey>, drafts: crate::drafts::Drafts) {
        self.state.drafts = drafts;
        self.reopen = last_room.filter(|id| !id.is_empty());
    }

    /// Whether the user is writing a message or has a dialog open: no
    /// room opens by itself then.
    fn busy(&self) -> bool {
        !self.composer.is_empty() || self.dialog_open()
    }

    /// A room a command asked for (joined, a chat started) is listed,
    /// right away or some lists later. It opens, but not under the hands
    /// of someone who went on writing or opened a dialog meanwhile: the
    /// rest of the sentence would go into the new room.
    fn show_asked_for(&mut self, room: RoomKey) {
        if !self.busy() {
            return self.show_by_itself(room);
        }
        let name = self
            .state
            .rooms
            .iter()
            .find(|entry| entry.id == room)
            .map_or_else(|| "The room".to_owned(), |entry| entry.name.clone());
        self.cursor = Cursor::Room(room);
        self.notice = Some(format!("{name} is there: marked in the list."));
    }

    /// Open a room the user asked for outside a key press or click in
    /// the terminal (a click on its notification).
    pub(crate) fn open_later(&mut self, room: RoomKey) {
        let mut commands = Vec::new();
        self.open(room, &mut commands);
        self.effects
            .extend(commands.into_iter().map(Effect::Command));
    }

    /// Open a room nobody pressed a key for just now (the one open last
    /// time, one a command asked for that is listed at last): an
    /// invitation is never joined this way ([`ClientState::show`]).
    fn show_by_itself(&mut self, room: RoomKey) {
        let left = self.state.conversation();
        let opening = self.state.show(&room);
        let mut commands = Vec::new();
        self.opened(room, left, opening, false, &mut commands);
        self.effects
            .extend(commands.into_iter().map(Effect::Command));
    }

    /// The Matrix id meant by what was typed after `/dm` or `/invite`: an
    /// id as it is, or the name of someone in the open room (as the
    /// @-completion writes it).
    fn user_id_for(&self, typed: &str) -> String {
        let typed = typed.trim();
        if typed.starts_with('@') && typed.contains(':') {
            return typed.to_owned();
        }
        let name = typed.trim_start_matches('@').to_lowercase();
        // Only a name one person has: anyone can take the name of
        // another, and would get the chat or the verification meant for
        // them. With two of a name the backend asks for the Matrix id.
        let mut named = self
            .state
            .members
            .iter()
            .filter(|member| member.name.to_lowercase() == name);
        match (named.next(), named.next()) {
            (Some(member), None) => member.user_id.clone(),
            _ => typed.to_owned(),
        }
    }

    /// The rooms a message can be forwarded to, of every account (the open
    /// room's first), narrowed by what was typed
    /// ([`ClientState::forward_targets`]).
    pub fn forward_targets(&self) -> Vec<&RoomEntry> {
        let Some(forward) = self.overlays.get::<Forward>() else {
            return Vec::new();
        };
        self.state.forward_targets(forward.filter.text())
    }

    fn forward_to(&mut self, key: RoomKey, commands: &mut Vec<Command>) {
        if let Some(forward) = self.overlays.take::<Forward>() {
            commands.push(Command::Forward {
                event_id: forward.event_id,
                to: key,
            });
            self.clear_selection();
            self.focus = Focus::Composer;
        }
    }

    /// The row of the forward dialog the cursor is on: where its room is
    /// listed now. None when that room is no longer offered.
    pub fn forward_cursor(&self) -> Option<usize> {
        let on = self.overlays.get::<Forward>()?.on.as_ref()?;
        self.forward_targets()
            .iter()
            .position(|room| room.id == *on)
    }

    /// Put the forward dialog's cursor on this row of what it lists now.
    fn forward_choose(&mut self, row: usize) {
        let on = self.forward_targets().get(row).map(|room| room.id.clone());
        if let Some(forward) = self.overlays.get_mut::<Forward>() {
            forward.on = on;
        }
    }

    fn on_forward_key(&mut self, key: KeyEvent, commands: &mut Vec<Command>) {
        let cursor = self.forward_cursor();
        let Some(forward) = self.overlays.get_mut::<Forward>() else {
            return;
        };
        match key.code {
            KeyCode::Esc => self.overlays.close::<Forward>(),
            // The room the cursor was put on, wherever it is listed now;
            // if it went, nothing is forwarded to another in its row.
            KeyCode::Enter => {
                if let Some(to) = forward.on.clone().filter(|_| cursor.is_some()) {
                    self.forward_to(to, commands);
                }
            }
            KeyCode::Up => self.forward_choose(cursor.map_or(0, |row| row.saturating_sub(1))),
            KeyCode::Down => {
                let last = self.forward_targets().len().saturating_sub(1);
                self.forward_choose(cursor.map_or(0, |row| (row + 1).min(last)));
            }
            _ => {
                if forward.filter.edit(key) {
                    self.forward_choose(0);
                }
            }
        }
    }

    /// Ask for previews of the links in the newest messages that have not
    /// been asked about yet (when the setting is on).
    pub(crate) fn ask_link_previews(&mut self) {
        if !self.state.prefs.link_previews {
            return;
        }
        let wanted: Vec<String> = self
            .state
            .items
            .iter()
            .rev()
            .take(40)
            .filter_map(crate::message::preview_link)
            .collect();
        // Of the open room: its account's homeserver is the one to ask.
        let Some(room) = self.state.open_room.clone() else {
            return;
        };
        for url in wanted {
            if self.state.link_previews_asked.insert(url.clone()) {
                self.send_later(Command::PreviewLink {
                    room: room.clone(),
                    url,
                });
            }
        }
    }

    /// Whether a dialog covers the conversation.
    pub fn dialog_open(&self) -> bool {
        !self.overlays.is_empty()
    }

    /// Select the first message after the "new messages" line.
    fn jump_to_unread(&mut self) {
        let after_marker = self
            .state
            .items
            .iter()
            .skip_while(|item| item.kind != ItemKind::ReadMarker)
            .find(|item| Self::selectable(item))
            .map(|item| item.event_id.clone());
        match after_marker {
            Some(event_id) => {
                self.select(event_id);
                self.viewport.reveal_selection();
                self.focus = Focus::Timeline;
            }
            None => self.notice = Some("Nothing new in this room.".to_owned()),
        }
    }

    /// Forget what the conversation view shows, before it shows something
    /// else of the same room (what is written goes with its conversation:
    /// [`App::changed_conversation`], first).
    fn reset_conversation(&mut self) {
        self.state.items.clear();
        self.drop_pictures();
        self.viewport.follow_newest();
        self.clear_selection();
        self.focus = Focus::Composer;
    }

    /// Read (and write in) the thread that starts at this message.
    pub(crate) fn enter_thread(&mut self, event_id: String, commands: &mut Vec<Command>) {
        let left = self.state.conversation();
        if self.state.enter_thread(&event_id) {
            self.changed_conversation(left);
            self.reset_conversation();
            commands.push(Command::OpenThread { event_id });
        }
    }

    /// Back from a thread to the room's conversation.
    pub(crate) fn leave_thread(&mut self, commands: &mut Vec<Command>) {
        let left = self.state.conversation();
        if self.state.leave_thread() {
            self.changed_conversation(left);
            self.reset_conversation();
            commands.push(Command::CloseThread);
        }
    }

    /// Open the room before/after the open one in sidebar order.
    /// Invitations are passed over: the open room stays the same while
    /// one only asks, so the same key again would join it.
    fn open_neighbour(&mut self, delta: isize, commands: &mut Vec<Command>) {
        if let Some(room) = self.state.neighbour(self.filter.text(), delta) {
            self.open(room, commands);
        }
    }

    /// The next chat with something unread: of the pass through an
    /// account's or a section's unread chats while one runs
    /// ([`mothrix_core::catch_up`]), else the next one in the list after
    /// the open room, of whatever account.
    fn open_next_unread(&mut self, commands: &mut Vec<Command>) {
        match self.state.next_unread_step() {
            Step::NoPass => self.notice = Some("Nothing else is unread.".to_owned()),
            step => self.catch_up_step(step, commands),
        }
    }

    /// `/catchup`: a pass through the unread chats of the account or own
    /// section named (the open room's account with no name), which goes
    /// on with the key for the next unread chat or the command alone;
    /// `skip` passes the chat named next by, `stop` gives the pass up.
    fn catch_up_command(&mut self, text: &str, argument: &str, commands: &mut Vec<Command>) {
        let step = match argument.trim() {
            "stop" => {
                self.notice = Some(
                    self.state
                        .catch_up_stop()
                        .unwrap_or_else(|| "No catching up is going on.".to_owned()),
                );
                return;
            }
            "skip" => self.state.catch_up_skip(),
            // Alone: on with the pass that runs, or the second one a pass
            // that is through offers.
            "" if self.state.catch_up().is_some_and(|pass| pass.running) => {
                self.state.catch_up_next()
            }
            "" if self.state.catch_up().is_some() => self.state.catch_up_again(),
            name => match self.state.catch_up_scope(name) {
                Ok(scope) => self.state.catch_up_start(scope),
                Err(problem) => {
                    // Kept, so that the name can be put right.
                    self.composer.set(text);
                    self.notice = Some(problem);
                    return;
                }
            },
        };
        self.catch_up_step(step, commands);
    }

    /// What follows from a step of a pass: its room opened, and what
    /// came of it said. The progress itself stays in the status line
    /// while nothing else is said there ([`App::catch_up_line`]).
    fn catch_up_step(&mut self, step: Step, commands: &mut Vec<Command>) {
        if let Step::Open(room) = &step {
            self.open(room.clone(), commands);
            return;
        }
        let mut notice = step.notice().unwrap_or_default();
        match &step {
            Step::Ended(ended) if ended.again > 0 => {
                notice.push_str(" /catchup goes through them.");
            }
            Step::Skipped(_) => {
                if let Some(line) = self.catch_up_line() {
                    notice.push_str(&format!(" {line}"));
                }
            }
            _ => {}
        }
        self.notice = Some(notice);
    }

    /// The pass that runs, for the status line: how far it is, which
    /// chat is next and what goes there; of a pass that is through, the
    /// second one it offers. None without a pass.
    pub(crate) fn catch_up_line(&self) -> Option<String> {
        let pass = self.state.catch_up()?;
        let key = self.key_for(crate::keys::Act::NextUnread, "/catchup");
        Some(match (pass.running, &pass.next) {
            (true, Some(_)) => format!(
                "{} · {key} next: {} · /catchup skip, /catchup stop",
                pass.line, pass.next_name
            ),
            (true, None) => format!("{} · {key} ends the pass", pass.line),
            (false, _) => format!(
                "{} · /catchup goes through them, /catchup stop not",
                pass.line
            ),
        })
    }

    fn toggle_pin(&mut self, key: &RoomKey, commands: &mut Vec<Command>) {
        let pinned = self.state.rooms.iter().find(|room| room.id == *key);
        let value = !pinned.is_some_and(|room| room.favourite);
        if self.state.set_favourite(key, value) {
            commands.push(Command::SetFavourite {
                room: key.to_owned(),
                value,
            });
        }
    }

    fn toggle_low_priority(&mut self, key: &RoomKey, commands: &mut Vec<Command>) {
        let low = self.state.rooms.iter().find(|room| room.id == *key);
        let value = !low.is_some_and(|room| room.low_priority);
        if self.state.set_low_priority(key, value) {
            commands.push(Command::SetLowPriority {
                room: key.to_owned(),
                value,
            });
        }
    }

    /// The themes other programs keep changed (Omarchy set another, a
    /// file in the themes folder was written): the one shown changes its
    /// colours at once (`ThemeChoice::follow`). One that cannot be read
    /// keeps the colours it had, and the status bar says why.
    pub fn followed_themes(&mut self, themes: Vec<Palette>, problems: Vec<String>) {
        if self.themes.follow(themes) {
            self.theme = theme::Theme::from(self.themes.shown());
        }
        if let Some(problem) = problems.into_iter().next() {
            self.notice = Some(problem);
        }
    }

    /// The theme of that name chosen (`/theme`); false where there is none.
    fn choose_theme(&mut self, name: &str) -> bool {
        let found = self.themes.choose(name);
        if found {
            self.theme = theme::Theme::from(self.themes.shown());
            self.state.config_dirty = true;
        }
        found
    }

    /// The next theme chosen (the one before: not `forward`).
    pub(crate) fn step_theme(&mut self, forward: bool) {
        self.themes.step(forward);
        self.theme = theme::Theme::from(self.themes.shown());
        self.state.config_dirty = true;
    }

    fn next_sort(&mut self) {
        let next = self.state.prefs.sort.next().label();
        self.set_pref("sort", next.into());
    }

    // -- timeline -----------------------------------------------------------

    fn scroll_by(&mut self, delta: isize, commands: &mut Vec<Command>) {
        // Scrolling past the oldest loaded line asks the server for more.
        if self.viewport.scroll_by(delta) && self.state.open_room.is_some() {
            commands.push(Command::Paginate);
        }
    }

    fn selectable(item: &Item) -> bool {
        !item.event_id.is_empty()
            && !matches!(
                item.kind,
                ItemKind::State | ItemKind::DateDivider | ItemKind::ReadMarker
            )
    }

    fn clear_selection(&mut self) {
        self.selected = None;
        self.bar = Bar::Actions;
    }

    /// What was done to the selected message is done: the strip goes, and
    /// the keys go back to the message box.
    fn done_with_message(&mut self) {
        self.clear_selection();
        self.focus = Focus::Composer;
    }

    fn select(&mut self, event_id: String) {
        self.selected = Some(event_id);
        self.bar = Bar::Actions;
        self.focus = Focus::Timeline;
    }

    /// Move the selection to the previous/next message.
    fn move_selection(&mut self, delta: isize, commands: &mut Vec<Command>) {
        let ids: Vec<&str> = self
            .state
            .items
            .iter()
            .filter(|item| Self::selectable(item))
            .map(|item| item.event_id.as_str())
            .collect();
        if ids.is_empty() {
            return;
        }
        let current = self
            .selected
            .as_deref()
            .and_then(|id| ids.iter().position(|candidate| *candidate == id));
        let next = match current {
            Some(0) if delta < 0 => {
                // Already on the oldest loaded message: fetch more.
                commands.push(Command::Paginate);
                0
            }
            Some(index) => (index as isize + delta).clamp(0, ids.len() as isize - 1) as usize,
            None => ids.len() - 1,
        };
        let id = ids[next].to_owned();
        self.select(id);
        self.viewport.reveal_selection();
    }

    fn on_bar(&mut self, action: BarAction, commands: &mut Vec<Command>) {
        let Some(item) = self.selected_item().cloned() else {
            self.clear_selection();
            // No message is selected (it was deleted, the newest were
            // shown): Esc still leads back to the message box.
            if action == BarAction::Cancel {
                self.focus = Focus::Composer;
            }
            return;
        };
        // Keys and old clicks reach here for every message: only what the
        // strip offers for this one goes through.
        let offered = self.message_actions(&item);
        let message_action = !matches!(
            action,
            BarAction::Emoji(_)
                | BarAction::VoteFor(_)
                | BarAction::MoreEmoji
                | BarAction::ConfirmDelete
                | BarAction::ConfirmEndPoll
                | BarAction::Cancel
        );
        if message_action && !offered.iter().any(|offer| offer.action == action) {
            return;
        }
        match action {
            BarAction::Reply => {
                let snippet = item
                    .body
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                // An edit under way is over: the box holds that
                // message's text, and what was set aside for it would
                // else come back after some later edit, anywhere.
                self.cancel_compose();
                self.compose = Compose::Reply {
                    event_id: item.event_id,
                    label: format!("{}: {snippet}", item.sender_name),
                };
                self.clear_selection();
                self.focus = Focus::Composer;
            }
            BarAction::React => self.bar = Bar::Emoji,
            BarAction::Vote => self.bar = Bar::Vote,
            BarAction::EndPoll => self.bar = Bar::ConfirmEndPoll,
            BarAction::VoteFor(answer_id) if self.bar == Bar::Vote => {
                let ItemKind::Poll(poll) = &item.kind else {
                    return;
                };
                if let Some(answers) = crate::message::vote(poll, &answer_id) {
                    commands.push(Command::Vote {
                        poll_event_id: item.event_id.clone(),
                        answers,
                        format: poll.format,
                    });
                }
                // Where several may be chosen, the answers stay for the
                // next one.
                if poll.max_selections <= 1 {
                    self.done_with_message();
                }
            }
            BarAction::MoreEmoji => self.open_emoji_picker(PickFor::React(item.event_id)),
            BarAction::Emoji(key) => {
                commands.push(Command::React {
                    event_id: item.event_id,
                    key,
                });
                self.done_with_message();
            }
            BarAction::Edit => {
                // What is being written waits until the edit is done,
                // with its mentions and the message it answers.
                let answering =
                    matches!(self.compose, Compose::Reply { .. }).then(|| self.compose.clone());
                // (From one edit to the next, what waits is still what
                // was written before the first.) Whatever was set aside
                // before goes: nothing empty leaves an older text there.
                if !matches!(self.compose, Compose::Edit { .. }) {
                    let waits = !self.composer.is_empty() || answering.is_some();
                    self.set_aside = waits.then(|| SetAside {
                        text: self.composer.text().to_owned(),
                        mentions: std::mem::take(&mut self.composer_mentions),
                        answering,
                    });
                }
                // As it would be typed, so that Enter sends what it was:
                // an emote with its `/me`, a slash at the start doubled,
                // and whom it mentions.
                let (text, mentions) = crate::message::as_typed(&item);
                self.composer.set(&text);
                self.composer_mentions = mentions;
                self.compose = Compose::Edit {
                    event_id: item.event_id,
                };
                self.clear_selection();
                self.focus = Focus::Composer;
            }
            BarAction::Delete => {
                self.bar = Bar::ConfirmDelete;
            }
            BarAction::ConfirmDelete if self.bar == Bar::ConfirmDelete => {
                commands.push(Command::Delete {
                    event_id: item.event_id,
                });
                self.clear_selection();
            }
            BarAction::ConfirmEndPoll if self.bar == Bar::ConfirmEndPoll => {
                let format = match &item.kind {
                    ItemKind::Poll(poll) => poll.format,
                    _ => PollFormat::default(),
                };
                commands.push(Command::EndPoll {
                    poll_event_id: item.event_id,
                    format,
                });
                self.clear_selection();
            }
            BarAction::CopyCode => {
                self.copy_code(&item.event_id, None);
                self.clear_selection();
                self.focus = Focus::Composer;
            }
            BarAction::Expand => self.toggle_expand(&item.event_id),
            BarAction::Thread => self.enter_thread(item.event_id.clone(), commands),
            BarAction::History => {
                self.open_edit_history(item.event_id.clone(), commands);
                self.done_with_message();
            }
            BarAction::Quoted => self.go_to_quoted(item.reply_to.clone(), commands),
            BarAction::Remind => self.remind_of(item.event_id.clone()),
            BarAction::Pin => {
                commands.push(Command::TogglePin {
                    event_id: item.event_id.clone(),
                });
                self.done_with_message();
            }
            BarAction::Forward => {
                self.overlays.open(Forward {
                    event_id: item.event_id.clone(),
                    filter: Input::default(),
                    on: None,
                });
                self.forward_choose(0);
                self.done_with_message();
            }
            BarAction::SelectText => {
                self.overlays
                    .open(TextSelect::new(&crate::message::copy_text(&item)));
                self.done_with_message();
            }
            BarAction::Copy => {
                self.effects
                    .push(Effect::Copy(crate::message::copy_text(&item)));
                self.notice = Some("Copied to the clipboard.".to_owned());
                self.clear_selection();
                self.focus = Focus::Composer;
            }
            BarAction::Open if matches!(item.kind, ItemKind::Media) => {
                self.notice = Some("Downloading…".to_owned());
                commands.push(Command::OpenMedia {
                    event_id: item.event_id,
                });
                self.done_with_message();
            }
            // No attachment: the first link of the message.
            BarAction::Open => {
                if let Some(address) = crate::message::link(&item) {
                    commands.push(Command::OpenLink(address));
                }
                self.done_with_message();
            }
            BarAction::Cancel => {
                if self.bar == Bar::Actions {
                    self.clear_selection();
                    self.focus = Focus::Composer;
                } else {
                    self.bar = Bar::Actions;
                }
            }
            _ => {}
        }
    }

    // -- device verification -------------------------------------------------

    fn on_verify_input(&mut self, input: VerifyInput, commands: &mut Vec<Command>) {
        // A finished dialog just closes; the backend has nothing to tell.
        if matches!(
            self.overlays.get::<VerifyState>(),
            Some(VerifyState::Done | VerifyState::Failed(_))
        ) {
            self.overlays.close::<VerifyState>();
        }
        commands.push(Command::Verify(input));
    }

    /// A dialog comes up by itself: no key for a moment.
    fn settle(&mut self) {
        self.settles = Some(std::time::Instant::now() + self.key_guard);
    }

    /// Whether such a dialog only just came up, or keys have kept coming
    /// since: each key it does not take starts the wait anew, so that
    /// someone who goes on writing for a while answers nothing, however
    /// long the sentence.
    pub(crate) fn unsettled(&mut self) -> bool {
        let unsettled = self
            .settles
            .is_some_and(|until| std::time::Instant::now() < until);
        if unsettled {
            self.settle();
        }
        unsettled
    }

    fn on_verify_key(&mut self, key: KeyEvent, commands: &mut Vec<Command>) {
        if self.unsettled() {
            return;
        }
        let input = match (self.overlays.get::<VerifyState>(), key.code) {
            (Some(VerifyState::Incoming { .. }), KeyCode::Enter) => VerifyInput::Accept,
            (Some(VerifyState::Emojis(_)), KeyCode::Enter) => VerifyInput::Confirm,
            (Some(VerifyState::Done | VerifyState::Failed(_)), KeyCode::Enter) => {
                VerifyInput::Cancel
            }
            (Some(_), KeyCode::Esc) => VerifyInput::Cancel,
            _ => return,
        };
        self.on_verify_input(input, commands);
    }

    fn cancel_compose(&mut self) {
        self.end_compose(true);
    }

    /// No reply, no edit any more. Every way out of an edit but sending
    /// it leads through here: what was set aside for it is taken up
    /// again, as the reply it was only with `answering`.
    fn end_compose(&mut self, answering: bool) {
        let editing = matches!(self.compose, Compose::Edit { .. });
        self.compose = Compose::Message;
        if editing {
            self.composer.clear();
            self.composer_mentions.clear();
            self.take_up_again(answering);
        }
    }

    // -- backend updates ----------------------------------------------------

    /// Have the logo of the start screen ready as a picture.
    pub fn ensure_logo(&mut self) {
        let sequence = self.pictures.ensure_logo();
        self.effects.extend(sequence.map(Effect::Terminal));
    }

    /// Let go of the pictures of the conversation shown.
    pub(crate) fn drop_pictures(&mut self) {
        let sequences = self.pictures.clear();
        self.effects
            .extend(sequences.into_iter().map(Effect::Terminal));
    }

    /// What is left of an account's update for the terminal
    /// ([`crate::accounts::FrontEnd::on_update`]).
    pub fn on_update(&mut self, update: ForFrontEnd) {
        self.take_update(update);
        self.follow_panel();
        // An update can put other text into the message box (a room
        // opens with its draft, a pasted picture's path): the marks and
        // the corrections offered are for the text that is there.
        self.refresh_spelling();
    }

    fn take_update(&mut self, update: ForFrontEnd) {
        self.updates_taken += 1;
        match update {
            ForFrontEnd::Rooms { news, show } => {
                for news in news {
                    self.effects.push(Effect::Notify {
                        room: news.room,
                        title: news.title,
                        body: news.body,
                    });
                }
                self.keep_cursor_listed();
                // A menu for a room that is gone has nothing left to offer.
                if self.room_menu_rows().is_empty() {
                    self.overlays.close::<RoomMenu>();
                }
                // A room we were told to go to; else back into the one
                // that was open last time (which waits, like the other,
                // for hands that are free: its draft would take the
                // place of what is being typed).
                if let Some(room) = show {
                    self.show_asked_for(room);
                } else if let Some(room) = self.reopen.clone().filter(|id| {
                    self.state.open_room.is_none()
                        && !self.busy()
                        && self.state.rooms.iter().any(|room| room.id == *id)
                }) {
                    self.show_by_itself(room);
                }
            }
            ForFrontEnd::Show(room) => self.show_asked_for(room),
            ForFrontEnd::Items => {
                // The selected message may have been deleted meanwhile.
                if self.selected.is_some() && self.selected_item().is_none() {
                    self.clear_selection();
                }
                self.try_reveal();
                self.ask_link_previews();
            }
            ForFrontEnd::LeftThread { root } => self.thread_failed(root),
            ForFrontEnd::Typing | ForFrontEnd::Members | ForFrontEnd::LinkPreview(_) => {}
            ForFrontEnd::SearchResults { query, room, hits } => {
                self.on_search_results(query, room.is_none(), hits)
            }
            ForFrontEnd::OpenPolls { polls, waiting } => self.on_open_polls(polls, waiting),
            // The jump core keeps (`ClientState::jump`): its message is
            // loaded, and selected once it is among the items.
            ForFrontEnd::Reveal(_) => self.try_reveal(),
            // Only for apps that show attachments themselves (iOS); the
            // terminal opens them with the desktop's viewer.
            ForFrontEnd::MediaFile { .. } => {}
            // The terminal's room list shows no pictures (and never asks).
            ForFrontEnd::RoomAvatar { .. }
            | ForFrontEnd::OwnAvatar { .. }
            | ForFrontEnd::RoomAvatarMissed { .. }
            | ForFrontEnd::OwnAvatarMissed { .. } => {}
            ForFrontEnd::NotSent {
                into,
                text,
                mentions,
                why,
            } => self.not_sent(&into, text, mentions, &why),
            ForFrontEnd::MediaKept { path, .. } => {
                self.notice = Some(format!(
                    "Saved as {path} and not opened: mothrix only opens pictures, sound, video \
                     and documents by itself."
                ));
            }
            ForFrontEnd::RoomDetails(details) => self.on_room_details(details),
            ForFrontEnd::EditHistory {
                event_id, versions, ..
            } => self.on_edit_history(&event_id, versions),
            // Asked by the app's screens only; `mothrix pushers` here.
            ForFrontEnd::Pushers { .. } => {}
            ForFrontEnd::RecoveryKey(key) => {
                self.notice = None;
                self.settle();
                self.overlays.open(RecoveryKey(key));
            }
            ForFrontEnd::Preview { event_id, preview } => {
                let sequence = self.pictures.add(event_id, preview);
                self.effects.extend(sequence.map(Effect::Terminal));
            }
            ForFrontEnd::Verify(Some(state)) => {
                // A step that asks for an answer, new on the screen.
                let asks = matches!(state, VerifyState::Incoming { .. } | VerifyState::Emojis(_));
                let shown = self
                    .overlays
                    .get::<VerifyState>()
                    .map(std::mem::discriminant);
                if asks && shown != Some(std::mem::discriminant(&state)) {
                    self.settle();
                }
                self.overlays.open(state);
            }
            ForFrontEnd::Verify(None) => self.overlays.close::<VerifyState>(),
            ForFrontEnd::Notice(text) => self.notice = Some(text),
            ForFrontEnd::PastedText(text) => {
                self.on_event(Event::Paste(text));
            }
            ForFrontEnd::PastedImage(path) => {
                if self.state.open_room.is_none() {
                    self.notice = Some("Open a room first.".to_owned());
                } else if matches!(self.compose, Compose::Edit { .. }) {
                    // Enter would make the line the edited message's text.
                    self.notice = Some(
                        "Send the edit or give it up first, then paste the picture.".to_owned(),
                    );
                } else if self.composer.is_empty() {
                    self.composer.set(&format!("/file {path}"));
                    self.focus = Focus::Composer;
                    self.notice =
                        Some("Press Enter to send this picture, Ctrl+U to drop it.".to_owned());
                } else {
                    self.notice = Some(
                        "Send or clear your message first, then paste the picture.".to_owned(),
                    );
                }
            }
        }
    }

    // -- terminal events ----------------------------------------------------

    pub fn on_event(&mut self, event: Event) -> Vec<Command> {
        // An invitation asked about is joined by the very next key or
        // click, if that opens it again; any other one takes the
        // question back.
        let pressed = match &event {
            Event::Key(key) => key.kind != KeyEventKind::Release,
            Event::Mouse(mouse) => matches!(mouse.kind, MouseEventKind::Down(_)),
            _ => false,
        };
        if pressed && let Some(asked) = self.state.invitation_asked() {
            let commands = self.on_event_asked(event);
            if self.state.invitation_asked() == Some(asked) {
                self.state.forget_invitation();
            }
            return commands;
        }
        self.on_event_asked(event)
    }

    /// `on_event`, whatever was asked about an invitation before.
    fn on_event_asked(&mut self, event: Event) -> Vec<Command> {
        let mut commands = Vec::new();
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => self.on_key(key, &mut commands),
            Event::Mouse(mouse) => self.on_mouse(mouse, &mut commands),
            // The terminal pasted, but nothing: it pastes only text, and
            // the clipboard holds a picture (a screenshot; Omarchy's paste
            // is Shift+Insert, which the terminal takes itself). Read the
            // clipboard as Ctrl+V does.
            Event::Paste(text) if text.is_empty() => commands.push(Command::ClipboardPaste),
            Event::Paste(text) if self.overlay_paste(&text) => {}
            // Typing the room list's filter: the text is part of it.
            Event::Paste(text) if self.filtering && self.focus == Focus::Sidebar => {
                let line = text.split(['\r', '\n']).collect::<Vec<_>>().join(" ");
                self.filter.insert_str(line.trim());
                self.snap_cursor_to_filter();
            }
            // Typing into the panel's field: one line, as in the dialog.
            Event::Paste(text) if self.panel_input().is_some() => {
                let line = text.split(['\r', '\n']).collect::<Vec<_>>().join(" ");
                if let Some(input) = self.panel_input() {
                    input.insert_str(line.trim());
                }
            }
            Event::Paste(text) => {
                self.focus = Focus::Composer;
                // Dropping a file onto the terminal pastes its path.
                match dropped_file(&text) {
                    // (Not into an edit: Enter would send the line as
                    // the message's new text. There the path is text.)
                    Some(path)
                        if self.composer.is_empty()
                            && !matches!(self.compose, Compose::Edit { .. }) =>
                    {
                        self.composer.set(&format!("/file {path}"));
                        self.notice = Some("Press Enter to send this file.".to_owned());
                    }
                    // Keep the line breaks: a pasted code block stays a block.
                    _ => {
                        let text = text.replace("\r\n", "\n").replace('\r', "\n");
                        self.composer.insert_str(text.trim_end_matches('\n'));
                    }
                }
            }
            Event::Resize(..) => self.pictures.wiped(),
            Event::FocusGained => self.state.focused = true,
            Event::FocusLost => self.state.focused = false,
            _ => {}
        }
        self.follow_panel();
        self.refresh_spelling();
        self.tell_typing();
        for command in &commands {
            // A reaction given, not one taken back, and an emoji.
            if let Command::React { event_id, key } = command
                && crate::message::takes_emoji(&self.state.items, event_id, key)
            {
                self.used_emoji(key.clone());
            }
        }
        commands
    }

    /// How a notice names the key of `act` (the user's, which can be
    /// another than the built-in one), or `otherwise` where it has none.
    pub(crate) fn key_for(&self, act: crate::keys::Act, otherwise: &str) -> String {
        self.keymap
            .short(act)
            .unwrap_or_else(|| otherwise.to_owned())
    }

    /// The emoji on the reaction bar: the user's favourites.
    pub fn quick_reactions(&self) -> Vec<String> {
        self.emoji_usage.favourites(9)
    }

    /// The user took an emoji: it moves up in the reaction bar and `:`.
    pub(crate) fn used_emoji(&mut self, emoji: String) {
        self.emoji_usage.note(&emoji);
        self.effects.push(Effect::UsedEmoji(emoji));
    }

    /// Let the room know when we start or stop writing a message (not a
    /// command). Goes out with [`App::take_commands`].
    fn tell_typing(&mut self) {
        let text = self.composer.text();
        let writing = self.state.prefs.typing_notices
            && self.state.open_room.is_some()
            && crate::composed::typing(text);
        let now = if writing { text } else { "" };
        if now == self.typing_told {
            return;
        }
        // Again with every change while writing, so that it does not time
        // out; once when it ends.
        let was_writing = !self.typing_told.is_empty();
        self.typing_told = now.to_owned();
        self.typing_room = self.state.open_room.clone().unwrap_or_default();
        if writing || was_writing {
            self.send_later(Command::Typing(writing));
        }
    }

    fn on_key(&mut self, key: KeyEvent, commands: &mut Vec<Command>) {
        use crate::keys::{Act, Place};
        let key = crate::keys::as_meant(key);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        // The keys dialog waiting for a key takes any.
        if self.keys_dialog_listens() && !(ctrl && key.code == KeyCode::Char('c')) {
            return self.on_keys_dialog_key(key);
        }
        // What the key does wherever no dialog takes it. Shift+Tab (and
        // Shift with the key of switch_pane) goes round the other way.
        let back = key.code == KeyCode::BackTab
            || (key.modifiers.contains(KeyModifiers::SHIFT)
                && self.keymap.act(Place::Everywhere, &key).is_none());
        let unshifted = KeyEvent::new(
            if key.code == KeyCode::BackTab {
                KeyCode::Tab
            } else {
                key.code
            },
            key.modifiers - KeyModifiers::SHIFT,
        );
        let global = self.keymap.act(Place::Everywhere, &key).or_else(|| {
            (back && self.keymap.is(Act::SwitchPane, &unshifted)).then_some(Act::SwitchPane)
        });

        // An open dialog or popup gets the keys before anything else
        // (quitting still works).
        let quitting = (ctrl && key.code == KeyCode::Char('c')) || global == Some(Act::Quit);
        // The help opens over any dialog, and closes again.
        if global == Some(Act::Help) {
            return self.toggle_help();
        }
        if !quitting && self.overlay_key(key, commands) {
            return;
        }
        if ctrl && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }
        // `?` is the help, except where it is typed.
        if key.code == KeyCode::Char('?')
            && self.focus != Focus::Composer
            && !self.filtering
            && self.panel_input().is_none()
        {
            return self.toggle_help();
        }
        if self.focus == Focus::Composer && !ctrl && !alt && self.on_mention_key(key) {
            return;
        }
        // The panel's keys are the room info's, PageUp and Down too; going
        // round and the shortcuts with Ctrl, Alt or an F key are what they
        // are everywhere.
        let shortcut = ctrl || alt || matches!(key.code, KeyCode::F(_));
        if self.focus == Focus::Panel
            && !(global.is_some() && shortcut)
            && global != Some(Act::SwitchPane)
        {
            if self.panel_shown() {
                return self.on_panel_key(key, commands);
            }
            self.focus = Focus::Composer;
        }

        // Global shortcuts first.
        let Some(act) = global else {
            return self.on_focused_key(key, commands);
        };
        match act {
            Act::Quit => self.should_quit = true,
            Act::Help => self.toggle_help(),
            Act::FindRoom => {
                self.focus = Focus::Sidebar;
                self.filtering = true;
                self.filter.clear();
                self.snap_cursor_to_filter();
            }
            Act::Theme => self.step_theme(true),
            Act::Search => self.open_search(""),
            // Terminals paste only text themselves; ask the clipboard, which
            // may hold a picture.
            Act::Paste => commands.push(Command::ClipboardPaste),
            Act::Settings => self.overlays.open(SettingsDialog::default()),
            Act::Accounts => self.next_account_filter(),
            Act::Unread => self.toggle_unread_only(),
            Act::Emoji => self.open_emoji_picker(PickFor::Insert),
            Act::Format => self.open_format_menu_at_composer(),
            Act::RoomInfo => self.toggle_info_panel(commands),
            Act::BorderLeft => self.move_border(false),
            Act::BorderRight => self.move_border(true),
            Act::PreviousRoom => self.open_neighbour(-1, commands),
            Act::NextRoom => self.open_neighbour(1, commands),
            Act::NextUnread => self.open_next_unread(commands),
            Act::ScrollUp => self.scroll_by(self.viewport.page(), commands),
            Act::ScrollDown => self.scroll_by(-self.viewport.page(), commands),
            Act::Bottom => self.viewport.follow_newest(),
            // Round the parts: the room list, the message box, the panel
            // where it is shown; with Shift the other way.
            Act::SwitchPane => {
                self.filtering = false;
                let mut parts = vec![Focus::Sidebar, Focus::Composer];
                if self.panel_shown() {
                    parts.push(Focus::Panel);
                }
                if back {
                    parts.reverse();
                }
                let now = match self.focus {
                    Focus::Timeline => Focus::Composer,
                    focus => focus,
                };
                let at = parts.iter().position(|part| *part == now).unwrap_or(0);
                self.focus = parts[(at + 1) % parts.len()];
            }
            // Keys of the room list and the conversation are never found
            // everywhere.
            _ => {}
        }
    }

    /// A key that does nothing everywhere, to the part that has the keys.
    fn on_focused_key(&mut self, key: KeyEvent, commands: &mut Vec<Command>) {
        match self.focus {
            Focus::Sidebar => self.on_sidebar_key(key, commands),
            Focus::Timeline => self.on_timeline_key(key, commands),
            Focus::Composer => self.on_composer_key(key, commands),
            Focus::Panel => self.on_panel_key(key, commands),
        }
    }

    fn on_sidebar_key(&mut self, key: KeyEvent, commands: &mut Vec<Command>) {
        // On a section's header, Enter folds or unfolds it. The keys that
        // are about a room ask for the one under the cursor
        // (`room_under_cursor`), which is none there.
        if !self.filtering && self.cursor.on_header() && key.code == KeyCode::Enter {
            return self.fold_cursor_section();
        }
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Up if shift && !self.filtering => self.move_room_in_section(false),
            KeyCode::Down if shift && !self.filtering => self.move_room_in_section(true),
            KeyCode::Up => self.move_cursor(-1),
            KeyCode::Down => self.move_cursor(1),
            KeyCode::Enter => {
                let listed = self.visible_rooms();
                let target = self
                    .cursor
                    .room()
                    .cloned()
                    .filter(|room| listed.contains(room))
                    .or_else(|| listed.first().cloned());
                if let Some(target) = target {
                    self.open(target, commands);
                }
            }
            KeyCode::Esc => {
                if self.filtering || !self.filter.is_empty() {
                    self.filtering = false;
                    self.filter.clear();
                } else if self.state.open_room.is_some() {
                    self.focus = Focus::Composer;
                }
            }
            _ if self.filtering && self.filter.edit(key) => self.snap_cursor_to_filter(),
            KeyCode::Char('k') => self.move_cursor(-1),
            KeyCode::Char('j') => self.move_cursor(1),
            _ => {
                if let Some(act) = self.keymap.act(crate::keys::Place::RoomList, &key) {
                    self.on_room_list_act(act, commands);
                }
            }
        }
    }

    /// What a key of the room list does.
    fn on_room_list_act(&mut self, act: crate::keys::Act, commands: &mut Vec<Command>) {
        use crate::keys::Act;
        match act {
            Act::Filter => {
                self.filtering = true;
                self.filter.clear();
                self.snap_cursor_to_filter();
            }
            Act::MoveUp => self.move_room_in_section(false),
            Act::MoveDown => self.move_room_in_section(true),
            Act::PreviousSection => self.jump_section(-1),
            Act::NextSection => self.jump_section(1),
            Act::Pin => {
                if let Some(key) = self.room_under_cursor() {
                    self.toggle_pin(&key, commands);
                }
            }
            Act::LowPriority => {
                if let Some(key) = self.room_under_cursor() {
                    self.toggle_low_priority(&key, commands);
                }
            }
            Act::Sort => self.next_sort(),
            Act::Mix => self.toggle_mixed_list(),
            Act::NextAccount => self.next_account_filter(),
            Act::UnreadView => self.toggle_unread_only(),
            // Notifications of the room: mentions only, muted, all, the
            // account's rules.
            Act::Notifications => {
                let cursor = self.room_under_cursor();
                if cursor
                    .as_ref()
                    .is_some_and(|room| !self.state.room_features(room).room_notify)
                {
                    self.notice = Some(crate::features::NOT_ON_ISERV.to_owned());
                } else if let Some(room) = self
                    .state
                    .rooms
                    .iter_mut()
                    .find(|room| Some(&room.id) == cursor.as_ref())
                {
                    room.notify = room.notify.next();
                    commands.push(Command::SetNotify {
                        room: room.id.clone(),
                        mode: room.notify,
                    });
                    self.notice = Some(format!("{}: {}.", room.name, room.notify.label()));
                }
            }
            Act::Info => {
                if let Some(key) = self.room_under_cursor() {
                    self.show_room_info(key, commands);
                }
            }
            Act::ToSection => self.open_section_picker(),
            Act::Sections => self.open_section_manager(0),
            Act::Fold => self.fold_cursor_section(),
            Act::UnfoldAll => {
                self.state.unfold_all();
            }
            _ => {}
        }
    }

    fn on_timeline_key(&mut self, key: KeyEvent, commands: &mut Vec<Command>) {
        if self.bar == Bar::Emoji
            && let KeyCode::Char(c @ '1'..='9') = key.code
            && let Some(key) = self.quick_reactions().get(c as usize - '1' as usize)
        {
            return self.on_bar(BarAction::Emoji(key.clone()), commands);
        }
        if self.bar == Bar::Emoji && key.code == KeyCode::Char('0') {
            return self.on_bar(BarAction::MoreEmoji, commands);
        }
        if self.bar == Bar::Vote
            && let KeyCode::Char(c @ '1'..='9') = key.code
            && let Some(ItemKind::Poll(poll)) = self.selected_item().map(|item| &item.kind)
            && let Some(answer) = poll.answers.get(c as usize - '1' as usize)
        {
            let id = answer.id.clone();
            return self.on_bar(BarAction::VoteFor(id), commands);
        }
        match crate::keys::as_arrow(key).code {
            KeyCode::Up => self.move_selection(-1, commands),
            KeyCode::Down => self.move_selection(1, commands),
            KeyCode::Esc => self.on_bar(BarAction::Cancel, commands),
            KeyCode::Enter | KeyCode::Char('y') if self.bar == Bar::ConfirmDelete => {
                self.on_bar(BarAction::ConfirmDelete, commands);
            }
            KeyCode::Enter | KeyCode::Char('y') if self.bar == Bar::ConfirmEndPoll => {
                self.on_bar(BarAction::ConfirmEndPoll, commands);
            }
            KeyCode::Enter => self.on_bar(BarAction::Reply, commands),
            _ => {
                use crate::keys::{Act, Place};
                match self.keymap.act(Place::Conversation, &key) {
                    Some(Act::Newest) => {
                        self.viewport.follow_newest();
                        self.clear_selection();
                    }
                    Some(Act::ToMessageBox) => {
                        self.clear_selection();
                        self.focus = Focus::Composer;
                    }
                    Some(Act::FirstUnread) => self.jump_to_unread(),
                    _ => {
                        let Some(act) = self.keymap.act(Place::Message, &key) else {
                            return;
                        };
                        if let Some(action) = self.message_action_for(act) {
                            self.on_bar(action, commands);
                        } else if let Some(notice) = Self::unavailable_notice(act)
                            && self.selected_item().is_some()
                        {
                            self.notice = Some(notice.to_owned());
                        }
                    }
                }
            }
        }
    }

    fn on_composer_key(&mut self, key: KeyEvent, commands: &mut Vec<Command>) {
        match key.code {
            // Alt+Enter (or Shift+Enter where the terminal tells them apart)
            // starts a new line; plain Enter sends.
            KeyCode::Enter
                if key
                    .modifiers
                    .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT) =>
            {
                self.composer.insert('\n');
                self.mention_edited();
            }
            KeyCode::Enter => self.submit(commands),
            KeyCode::Esc => {
                if self.compose != Compose::Message {
                    self.cancel_compose();
                } else if self.state.open_thread.is_some() {
                    self.leave_thread(commands);
                } else {
                    self.focus = Focus::Sidebar;
                }
            }
            // Up moves within a message of several lines; from its first
            // line it walks into the conversation.
            KeyCode::Up => {
                if !self.composer.line_up() {
                    self.move_selection(-1, commands);
                }
            }
            KeyCode::Down => {
                self.composer.line_down();
            }
            // The keys every field edits with; the popup above the box
            // shows again for what the text has become.
            _ => {
                let length = self.composer.text().len();
                if self.composer.edit(key) && self.composer.text().len() != length {
                    self.mention_edited();
                }
            }
        }
    }

    /// Whether the message box holds a message being edited.
    pub(crate) fn editing(&self) -> bool {
        matches!(self.compose, Compose::Edit { .. })
    }

    /// Enter in the message box: what its text is, core decides
    /// ([`Composed`]): a message (or an answer, or an edit), a command,
    /// or nothing.
    fn submit(&mut self, commands: &mut Vec<Command>) {
        let composed = match self.editing() {
            true => Composed::edited(self.composer.text()),
            false => Composed::of(self.composer.text()),
        };
        match composed {
            Composed::Nothing => self.composer.clear(),
            Composed::Message { text, emote } => self.send_message(text, emote, commands),
            Composed::Command { name, argument } => {
                let typed = self.composer.take();
                self.run_command(typed.trim(), &name, &argument, commands);
            }
        }
        self.draft_back();
    }

    /// The conversation a command that writes into it writes into; none
    /// where there is no room (or only the pinned messages), and then
    /// the command (`typed`) stays in the box, to be sent where it can.
    fn conversation_to_write(&mut self, typed: &str) -> Option<Conversation> {
        if self.state.pinned_view() {
            self.composer.set(typed);
            self.pinned_is_for_reading();
            return None;
        }
        let conversation = self.state.conversation();
        if conversation.is_none() {
            self.no_room(typed);
        }
        conversation
    }

    /// The pinned messages are for reading; a message typed there would
    /// not land where it seems to.
    fn pinned_is_for_reading(&mut self) {
        self.notice = Some("Esc goes back to the room, where you can write.".to_owned());
    }

    /// A command line (`text`, as it was in the box, which is empty
    /// now): `/name argument`.
    fn run_command(&mut self, text: &str, name: &str, argument: &str, commands: &mut Vec<Command>) {
        // `/recover` in whatever case it is typed, as core reads it
        // (`Composed::holds_secret`): its key is not put back in the box.
        let name = match name.eq_ignore_ascii_case("recover") {
            true => "recover",
            false => name,
        };
        // What the account's server does not have (IServ mode).
        let features = self.state.features(self.active_account());
        let offered = match name {
            "dm" | "room" => features.new_chats,
            "verify" | "recover" | "backup" | "reset-identity" => features.encryption,
            _ => true,
        };
        if !offered {
            // It stays in the box, as a line that is no command does: but
            // never a recovery key.
            if name != "recover" {
                self.composer.set(text);
            }
            self.notice = Some(crate::features::NOT_ON_ISERV.to_owned());
            return;
        }
        match name {
            "quit" | "q" => self.should_quit = true,
            "backup" => commands.push(Command::Backup {
                renew: argument.trim() == "new",
            }),
            "reset-identity" => {
                let account = self.active_account();
                self.overlays.open(ResetPrompt(Input::default(), account));
            }
            "stop" => commands.push(Command::StopAudio),
            "pins" if self.state.open_room.is_none() => self.no_room(text),
            "pins" => {
                self.enter_thread(crate::matrix::PINNED_VIEW.to_owned(), commands);
            }
            "info" | "invite" | "leave" if self.state.open_room.is_none() => {
                self.no_room(text);
            }
            "info" => {
                let open = self.state.open_room.clone().unwrap_or_default();
                self.show_room_info(open, commands);
            }
            "leave" => {
                let open = self.state.open_room.clone().unwrap_or_default();
                self.open_room_info(open, commands);
                if let Some(info) = self.overlays.get_mut::<RoomInfo>() {
                    info.mode = InfoMode::Confirm(InfoConfirm::Leave);
                }
            }
            "invite" | "dm" | "room" | "join" | "me" | "file" | "upload" | "recover"
                if argument.trim().is_empty() =>
            {
                self.composer.set(&format!("/{name} "));
                self.notice = Some(
                    match name {
                        "room" => "Give the new room a name: /room Book club",
                        "join" => "Which room? /join #name:server",
                        "me" => "What are you doing? /me waves",
                        "file" | "upload" => "Which file? /file ~/photo.jpg | a caption",
                        "recover" => "Type your recovery key after /recover.",
                        _ => "Who? Like @name:server",
                    }
                    .to_owned(),
                );
            }
            "invite" => commands.push(Command::Invite {
                room: self.state.open_room.clone().unwrap_or_default(),
                user_id: self.user_id_for(argument),
            }),
            "dm" => commands.push(Command::StartDm {
                user_id: self.user_id_for(argument),
            }),
            "room" => commands.push(Command::CreateRoom {
                name: argument.trim().to_owned(),
            }),
            "join" => commands.push(Command::Join {
                target: argument.trim().to_owned(),
            }),
            "theme" => {
                if !self.choose_theme(argument) {
                    let names = self.themes.names().join(", ");
                    self.notice = Some(format!("Themes: {names}"));
                }
            }
            "poll" => match parse_poll(argument) {
                Ok((question, answers, multiple, hidden)) => {
                    let Some(into) = self.conversation_to_write(text) else {
                        return;
                    };
                    self.viewport.follow_newest();
                    commands.push(Command::CreatePoll {
                        into,
                        question,
                        answers,
                        multiple,
                        hidden,
                    });
                }
                Err(problem) => {
                    // Keep what was typed so it can be corrected.
                    self.composer.set(text);
                    self.notice = Some(problem);
                }
            },
            "file" | "upload" if !argument.trim().is_empty() => {
                if let Some(into) = self.conversation_to_write(text) {
                    self.viewport.follow_newest();
                    let (path, caption) = file_and_caption(argument, |path| {
                        mothrix_core::folders::expand_home(path).is_file()
                    });
                    commands.push(Command::SendFile {
                        into,
                        path: path.trim().to_owned(),
                        caption: (!caption.is_empty()).then(|| caption.to_owned()),
                    });
                }
            }
            "paste" => {
                if let Some(into) = self.conversation_to_write(text) {
                    self.viewport.follow_newest();
                    self.notice = Some("Sending the picture from the clipboard…".to_owned());
                    commands.push(Command::PasteImage { into });
                }
            }
            "verify" if !argument.trim().is_empty() => commands.push(Command::VerifyUser {
                user_id: self.user_id_for(argument),
            }),
            "verify" => commands.push(Command::VerifyStart),
            "settings" => self.overlays.open(SettingsDialog::default()),
            "help" => self.toggle_help(),
            "update" => self.update_command(),
            "accounts" => self.open_accounts(),
            "drafts" => self.open_drafts(),
            "polls" => self.open_polls(commands),
            "reminders" => self.open_reminders(),
            "catchup" => self.catch_up_command(text, argument, commands),
            "search" => {
                self.open_search(argument.trim());
                if !argument.trim().is_empty() {
                    self.on_search_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), commands);
                }
            }
            "recover" if !argument.trim().is_empty() => {
                self.notice = Some("Checking the recovery key…".to_owned());
                commands.push(Command::Recover(argument.trim().to_owned()));
            }
            _ => {
                // Not a command: perhaps a message (a path, a typing
                // mistake in a long line). It stays to be put right.
                self.composer.set(text);
                let names: Vec<String> = COMMANDS
                    .iter()
                    .map(|(name, _, _)| format!("/{name}"))
                    .collect();
                self.notice = Some(format!(
                    "No such command (a message that starts with a slash: type //). There are: {}. {} says what each does.",
                    names.join(", "),
                    self.key_for(crate::keys::Act::Help, "/help"),
                ));
            }
        }
    }

    /// A message (as it goes out: [`Composed::Message`]) into the
    /// conversation shown, as what the box is for: a new one, an answer,
    /// an edit.
    fn send_message(&mut self, text: String, emote: bool, commands: &mut Vec<Command>) {
        if self.state.pinned_view() {
            return self.pinned_is_for_reading();
        }
        let Some(into) = self.state.conversation() else {
            // As typed.
            let typed = self.composer.text().trim().to_owned();
            return self.no_room(&typed);
        };
        self.composer.clear();
        self.viewport.follow_newest();
        // Only mentions whose text survived the editing count.
        let mentions =
            mothrix_core::mentions::kept(&text, std::mem::take(&mut self.composer_mentions));
        match std::mem::replace(&mut self.compose, Compose::Message) {
            Compose::Message => commands.push(Command::Send {
                into,
                text,
                emote,
                mentions,
            }),
            Compose::Reply { event_id, .. } => commands.push(Command::Reply {
                event_id,
                text,
                emote,
                mentions: mentions.clone(),
            }),
            Compose::Edit { event_id } => {
                commands.push(Command::Edit {
                    event_id,
                    text,
                    emote,
                    mentions: mentions.clone(),
                });
                self.take_up_again(true);
            }
        }
    }

    /// The account refused a message: the conversation it was written
    /// in is not the one followed (a thread that did not open, and the
    /// room is shown in its place). Its text is not lost: back into the
    /// message box when that is empty, else into the draft of its room
    /// (its own conversation, where it is seen when the room opens) when
    /// that room is not shown and has none, else at least on the screen.
    /// Another thread of its room is not its place either: that one's
    /// box stays as it is, and the room has the text under it.
    fn not_sent(&mut self, into: &Conversation, text: String, mentions: Vec<Member>, why: &str) {
        let key = &into.room;
        // The room's own conversation (where a thread that did not open
        // left the user) or the very thread it was written in.
        let shown = self.state.open_room.as_ref() == Some(key)
            && (self.state.open_thread.is_none() || self.state.open_thread == into.thread);
        if self.composer.is_empty()
            && self.compose == Compose::Message
            && (shown || self.state.open_room.is_none())
        {
            self.composer.set(&text);
            self.composer_mentions = mentions;
            self.focus = Focus::Composer;
            self.notice = Some(format!("{why} Your text is back in the message box."));
        } else if !shown
            && self.state.drafts.get(key, None).is_none()
            // Said only of what is kept (not of what may not be).
            && self.state.drafts.keep(key, None, &text)
        {
            self.draft_extras
                .insert(Conversation::new(key.clone(), None), (mentions, None));
            self.state_dirty = true;
            self.notice = Some(format!("{why} Your text is kept as that room's draft."));
        } else {
            self.notice = Some(format!("{why} It was: {text}"));
        }
    }

    /// Whether a command line may be put into the message box for the
    /// user (a button's template, a pasted picture's `/file`): only into
    /// an empty box, which would else lose what is written there, and
    /// not while a message is edited, where Enter would send the line as
    /// the message's new text. Says why not.
    fn box_takes_command(&mut self) -> bool {
        if matches!(self.compose, Compose::Edit { .. }) {
            self.notice = Some(
                "You are editing a message: send the edit (Enter) or give it up (Esc) first."
                    .to_owned(),
            );
            return false;
        }
        if !self.composer.is_empty() {
            self.notice = Some("The message box is not empty: send or clear it first.".to_owned());
            return false;
        }
        true
    }

    /// Enter where it needs a room and none is open: what was typed stays
    /// in the message box for when one is.
    fn no_room(&mut self, typed: &str) {
        self.composer.set(typed);
        self.notice = Some("Open a room first.".to_owned());
    }

    /// The edit is over: what was being written before it is back, with
    /// its mentions, and as a reply if it was one (`answering`: unless
    /// the conversation shown is another now).
    fn take_up_again(&mut self, answering: bool) {
        if let Some(aside) = self.set_aside.take() {
            self.composer.set(&aside.text);
            self.composer_mentions = aside.mentions;
            if let Some(reply) = aside.answering.filter(|_| answering) {
                self.compose = reply;
            }
        }
    }

    fn on_mouse(&mut self, mouse: MouseEvent, commands: &mut Vec<Command>) {
        let position = Position::new(mouse.column, mouse.row);
        // Later regions sit on top of earlier ones.
        let hit_at = |hits: &[Hit]| {
            hits.iter()
                .rev()
                .find(|hit| hit.rect.contains(position))
                .map(|hit| hit.action.clone())
        };
        match mouse.kind {
            // The wheel scrolls the emoji picker, but does not reach past
            // an open dialog.
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
                if matches!(self.overlays.top(), Some(Overlay::EmojiPicker(_))) =>
            {
                let up = mouse.kind == MouseEventKind::ScrollUp;
                self.scroll_emoji_picker(if up { -3 } else { 3 });
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
                if matches!(self.overlays.top(), Some(Overlay::Help(_))) =>
            {
                if let Some(help) = self.overlays.get_mut::<Help>() {
                    help.scroll = match mouse.kind {
                        MouseEventKind::ScrollUp => help.scroll.saturating_sub(3),
                        _ => help.scroll.saturating_add(3),
                    };
                }
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown if self.dialog_open() => {}
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let up = mouse.kind == MouseEventKind::ScrollUp;
                if self.sidebar_area.contains(position) {
                    self.sidebar_scroll = if up {
                        self.sidebar_scroll.saturating_sub(2)
                    } else {
                        // Clamped to the content by the next draw.
                        self.sidebar_scroll + 2
                    };
                } else if self.timeline_area.contains(position) {
                    self.scroll_by(if up { 3 } else { -3 }, commands);
                }
            }
            // A drag over the conversation marks what it passes; letting
            // go copies it.
            MouseEventKind::Drag(MouseButton::Left) if self.resizing.is_some() => {
                // The border under the pointer: the room list's is its
                // last column, the panel's its first.
                match self.resizing {
                    Some(Border::List) => self.border_to(Border::List, position.x + 1),
                    Some(border) => self.border_to(border, position.x),
                    None => {}
                }
            }
            MouseEventKind::Up(MouseButton::Left) if self.resizing.is_some() => {
                self.resizing = None;
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(drag) = self.drag.as_mut() {
                    let area = self.timeline_text.area;
                    // `max` before `min`: an area shrunk to nothing (the
                    // terminal made small while dragging) cannot panic.
                    drag.to = Position {
                        x: position.x.min(area.right().saturating_sub(1)).max(area.x),
                        y: position.y.min(area.bottom().saturating_sub(1)).max(area.y),
                    };
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let click = self.drag_click.take();
                if let Some(drag) = self.drag.take() {
                    match click {
                        Some(action) if drag.from == drag.to => self.on_hit(action, commands),
                        _ => self.copy_dragged(drag),
                    }
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                self.pointer = position;
                // A drag whose letting go never came (the terminal lost the
                // pointer) ends here.
                (self.drag, self.drag_click, self.resizing) = (None, None, None);
                let popup_hit = matches!(hit_at(&self.hits), Some(HitAction::MentionPick(_)));
                if !self.dialog_open() && !popup_hit && self.composer_text_area.contains(position) {
                    // Click into the text: put the cursor there.
                    let index = crate::ui::composer_index_at(
                        self.composer.text(),
                        self.composer_text_area.width,
                        self.composer_first_row + (position.y - self.composer_text_area.y) as usize,
                        position.x - self.composer_text_area.x,
                    );
                    self.composer.set_cursor(index);
                    self.mention_hidden = false;
                    self.focus = Focus::Composer;
                } else if let Some(action) = hit_at(&self.hits) {
                    // On a message's text a press may begin a drag, which
                    // copies: it selects the message only when let go where
                    // it was pressed. Links and buttons act at once.
                    let text = !self.dialog_open()
                        && self.timeline_text.area.contains(position)
                        && matches!(action, HitAction::Select(_) | HitAction::FocusTimeline);
                    if text {
                        self.drag = Some(Drag {
                            from: position,
                            to: position,
                        });
                        self.drag_click = Some(action);
                    } else {
                        self.on_hit(action, commands);
                    }
                }
            }
            // Right-click a room for its menu.
            MouseEventKind::Down(MouseButton::Right) => {
                match hit_at(&self.hits) {
                    Some(HitAction::OpenRoom(room)) => {
                        self.overlays.open(dialogs::RoomMenu {
                            room,
                            x: position.x,
                            y: position.y,
                            cursor: 0,
                        });
                    }
                    // Right-click one of your own sections to rename or move it.
                    Some(action @ HitAction::ToggleSection(_)) => {
                        if let Some(at) = self.own_section_of(&action) {
                            self.open_section_manager(at);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub fn on_hit(&mut self, action: HitAction, commands: &mut Vec<Command>) {
        match action {
            HitAction::OpenRoom(room) => self.open(room, commands),
            HitAction::FocusComposer => self.focus = Focus::Composer,
            HitAction::FocusTimeline => self.focus = Focus::Timeline,
            HitAction::OpenThread(event_id) => self.enter_thread(event_id, commands),
            HitAction::GoTo(event_id) => self.go_to_quoted(event_id, commands),
            HitAction::CloseThread => self.leave_thread(commands),
            HitAction::OpenLink(address) => commands.push(Command::OpenLink(address)),
            HitAction::Select(event_id) => {
                // A second click on the same message soon after: a
                // double-click, which opens a file or picture.
                let now = std::time::Instant::now();
                let double = self.last_click.take().is_some_and(|(id, at)| {
                    id == event_id && now.duration_since(at) <= DOUBLE_CLICK
                });
                if double {
                    self.select(event_id);
                    let media = self
                        .selected_item()
                        .is_some_and(|item| matches!(item.kind, ItemKind::Media));
                    if media {
                        self.on_bar(BarAction::Open, commands);
                    } else {
                        self.copy_word_at(self.pointer);
                    }
                    return;
                }
                self.last_click = Some((event_id.clone(), now));
                if self.selected.as_deref() == Some(event_id.as_str()) {
                    self.clear_selection();
                } else {
                    self.select(event_id);
                }
            }
            HitAction::JumpToBottom => self.viewport.follow_newest(),
            HitAction::NextTheme => self.step_theme(true),
            HitAction::NextSort => self.next_sort(),
            HitAction::ToggleUnread => self.toggle_unread_only(),
            HitAction::ToggleSection(title) => self.toggle_section(&title),
            HitAction::AccountTab(filter) => self.set_account_filter(filter),
            HitAction::SectionPick(row) => self.pick_section(row),
            HitAction::SectionEdit(edit) => self.edit_section(edit),
            HitAction::RoomMenuPick(item) => self.pick_room_menu(item, commands),
            HitAction::CopyCode { event_id, index } => self.copy_code(&event_id, Some(index)),
            HitAction::ToggleExpand(event_id) => self.toggle_expand(&event_id),
            HitAction::SpellLanguage(row) => self.choose_language(row),
            HitAction::KeyRow(row) => self.listen_for_key(row, Listening::Instead),
            HitAction::PollTemplate if !self.box_takes_command() => {}
            HitAction::FileTemplate if !self.box_takes_command() => {}
            HitAction::PollTemplate => {
                self.composer.set("/poll Question? | Answer 1 | Answer 2");
                self.focus = Focus::Composer;
                self.notice = Some(
                    "Edit the question and answers, then press Enter. Add --multi or --hidden if wanted."
                        .to_owned(),
                );
            }
            HitAction::FileTemplate => {
                self.composer.set("/file ~/");
                self.mention_hidden = false;
                self.mention_selected = 0;
                self.focus = Focus::Composer;
                self.notice = Some(
                    "Type to narrow down, Tab to complete, Enter to send. /paste sends a copied picture."
                        .to_owned(),
                );
            }
            HitAction::OpenEmojiPicker => self.open_emoji_picker(PickFor::Insert),
            HitAction::OpenFormatMenu { x, y } => self.open_format_menu(x, y),
            HitAction::FormatPick(format) => self.apply_format(format),
            HitAction::EmojiPick(emoji) => self.pick_emoji(emoji, commands),
            HitAction::CancelCompose => self.cancel_compose(),
            HitAction::MentionPick(index) => {
                self.accept_suggestion(index);
                self.focus = Focus::Composer;
            }
            // A dialog that came up by itself takes no click on what
            // agrees to it at first either: the click was under way for
            // what stood there before.
            HitAction::Verify(input) => {
                if input == crate::verify::VerifyInput::Cancel || !self.unsettled() {
                    self.on_verify_input(input, commands);
                }
            }
            HitAction::Blocked => {}
            HitAction::OpenSettings => {
                self.overlays.close::<Search>();
                self.overlays.open(SettingsDialog::default());
            }
            HitAction::Accounts(action) => self.accounts_action(action),
            HitAction::RoomInfo(action) => self.room_info_action(action, commands),
            HitAction::RoomSetting(row) => self.room_setting_clicked(row),
            HitAction::RoomSettingSet => self.room_setting_set(commands),
            HitAction::ToggleInfoPanel => self.toggle_info_panel(commands),
            HitAction::FocusPanel => self.focus = Focus::Panel,
            HitAction::Border(border) => self.resizing = Some(border),
            HitAction::RoomSettingBack => self.on_room_settings_key(
                crossterm::event::KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
                commands,
            ),
            HitAction::ForwardTo(room) => self.forward_to(room, commands),
            HitAction::OpenDraft(of) => self.open_draft(of, commands),
            HitAction::DraftTexts => self.drafts_show_texts(),
            HitAction::Reminder { room, event_id } => {
                self.reminder_clicked(room, event_id, commands);
            }
            HitAction::ReminderTime(choice) => self.reminder_at(choice),
            HitAction::DismissReminder => self.dismiss_reminder(),
            HitAction::RescheduleReminder => self.reschedule_reminder(),
            HitAction::OpenPoll { room, event_id } => self.open_poll(room, event_id, commands),
            HitAction::Setting(setting) => {
                if let Some(settings) = self.overlays.get_mut::<SettingsDialog>() {
                    settings.cursor = setting.index();
                }
                self.change_setting(setting, true);
            }
            HitAction::OpenSearch => self.open_search(""),
            HitAction::SearchScope(all_chats) => self.set_search_scope(all_chats),
            HitAction::SearchHit { room, event_id } => self.open_hit(room, event_id, commands),
            HitAction::CloseDialogs => self.overlays.click_outside(),
            HitAction::React { event_id, key } => commands.push(Command::React { event_id, key }),
            HitAction::AskEndPoll(event_id) => {
                self.select(event_id);
                self.bar = Bar::ConfirmEndPoll;
            }
            HitAction::Bar(action) => self.on_bar(action, commands),
            HitAction::Vote {
                poll_event_id,
                answer_id,
            } => {
                if let Some(poll) = crate::message::poll_of(&self.state.items, &poll_event_id)
                    && let Some(answers) = crate::message::vote(poll, &answer_id)
                {
                    commands.push(Command::Vote {
                        poll_event_id,
                        answers,
                        format: poll.format,
                    });
                }
            }
        }
    }
}

/// If `text` is the path of an existing file (as terminals paste it when a
/// file is dropped onto them: possibly quoted, backslash-escaped or as a
/// `file://` address), return the cleaned path.
pub fn dropped_file(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains('\n') {
        return None;
    }
    let unquoted = text
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .or_else(|| {
            text.strip_prefix('"')
                .and_then(|rest| rest.strip_suffix('"'))
        });
    let path = match (unquoted, text.strip_prefix("file://")) {
        (Some(inner), _) => inner.to_owned(),
        (None, Some(url_path)) => percent_decode(url_path),
        (None, None) => text.replace("\\ ", " "),
    };
    // Not what lies in a hidden folder or is hidden itself: a path that
    // was copied to be quoted ("~/.ssh/id_ed25519") is pasted as this is,
    // and nobody drags their keys into a chat.
    let hidden = path.split('/').any(|part| part.starts_with('.'));
    (path.starts_with('/') && !hidden && std::path::Path::new(&path).is_file()).then_some(path)
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = (bytes[index] == b'%')
            .then(|| text.get(index + 1..index + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                index += 3;
            }
            None => {
                out.push(bytes[index]);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parse `/poll Question | A | B [--multi] [--hidden]` into
/// (question, answers, multiple choice, hidden results).
pub fn parse_poll(argument: &str) -> Result<(String, Vec<String>, bool, bool), String> {
    let mut multiple = false;
    let mut hidden = false;
    let words: Vec<&str> = argument
        .split_whitespace()
        .filter(|word| match *word {
            "--multi" => {
                multiple = true;
                false
            }
            "--hidden" => {
                hidden = true;
                false
            }
            _ => true,
        })
        .collect();
    let cleaned = words.join(" ");
    let mut parts = cleaned
        .split('|')
        .map(str::trim)
        .filter(|part| !part.is_empty());
    let usage = "Usage: /poll Question | Answer 1 | Answer 2 [--multi] [--hidden]";
    let question = parts.next().ok_or(usage)?.to_owned();
    let answers: Vec<String> = parts.map(str::to_owned).collect();
    if answers.len() < 2 {
        return Err(usage.to_owned());
    }
    let (question, answers) = crate::message::new_poll(&question, &answers)?;
    Ok((question, answers, multiple, hidden))
}

/// `/file`'s argument as path and caption: "picture.png | what it shows".
/// A file whose name has " | " in it is taken whole (or up to the " | "
/// where a file ends), so that it is not cut into a path and a caption.
fn file_and_caption(argument: &str, is_file: impl Fn(&str) -> bool) -> (&str, &str) {
    let argument = argument.trim();
    if argument.contains(" | ") && !is_file(argument) {
        let splits: Vec<usize> = argument.match_indices(" | ").map(|(at, _)| at).collect();
        let at = splits
            .iter()
            .rev()
            .find(|&&at| is_file(&argument[..at]))
            .unwrap_or(&splits[0]);
        return (argument[..*at].trim(), argument[*at + 3..].trim());
    }
    (argument, "")
}

#[cfg(test)]
mod followed_tests {
    use super::*;

    fn omarchy(accent: &str) -> Palette {
        mothrix_core::omarchy::palette_of(&format!(
            "foreground = \"#a9b1d6\"\naccent = \"{accent}\""
        ))
        .unwrap()
    }

    #[test]
    fn with_nothing_chosen_the_followed_theme_is_shown_and_nothing_saved() {
        let mut app = App::new(crate::theme::THEMES[0], "@me:x".into());
        app.followed_themes(vec![omarchy("#ff0000")], Vec::new());
        assert_eq!(app.themes.shown().name, "omarchy");
        assert_eq!(app.theme.accent, ratatui::style::Color::Rgb(0xff, 0, 0));
        assert!(!app.state.config_dirty);
        assert_eq!(app.themes.saved(), "");
        // Omarchy sets another: the colours follow.
        app.followed_themes(vec![omarchy("#00ff00")], Vec::new());
        assert_eq!(app.theme.accent, ratatui::style::Color::Rgb(0, 0xff, 0));
    }

    #[test]
    fn another_theme_chosen_stays() {
        let mut app = App::new(crate::theme::THEMES[0], "@me:x".into());
        assert!(app.choose_theme("nord"));
        app.followed_themes(vec![omarchy("#ff0000")], vec!["theme file 'x': …".into()]);
        assert_eq!(app.themes.shown().name, "nord");
        assert_eq!(app.theme, crate::theme::THEMES[4]);
        assert_eq!(app.notice.as_deref(), Some("theme file 'x': …"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::FrontEnd as _;
    use crate::matrix::Update;
    use crate::model::Poll;
    use crate::model::PollAnswer;
    use mothrix_core::prefs::SortMode;

    fn room(id: &str, name: &str, is_dm: bool) -> RoomEntry {
        RoomEntry {
            id: id.into(),
            name: name.into(),
            is_dm,
            ..RoomEntry::default()
        }
    }

    fn app() -> App {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.tell(Update::Rooms(vec![
            room("!a", "Lunch Club", false),
            room("!b", "Amy Winter", true),
            room("!c", "Dev Chat", false),
        ]));
        app
    }

    fn message(event_id: &str, body: &str, own: bool) -> Item {
        Item {
            key: event_id.into(),
            event_id: event_id.into(),
            sender_name: "Amy".into(),
            body: body.into(),
            is_own: own,
            can_edit: own,
            can_delete: own,
            // As where one may change the pinned messages.
            can_pin: true,
            ..Item::default()
        }
    }

    /// An app with room `!a` open and three messages loaded.
    fn chat() -> App {
        let mut app = app();
        app.on_event(key(KeyCode::Enter));
        app.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![
                message("$1", "first", false),
                message("$2", "mine", true),
                message("$3", "last", false),
            ],
        });
        app
    }

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn ctrl(c: char) -> Event {
        Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
    }

    fn type_text(app: &mut App, text: &str) {
        for c in text.chars() {
            app.on_event(key(KeyCode::Char(c)));
        }
    }

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> Event {
        Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    }

    /// The usual three rooms, plus a second account "work" with two.
    fn two_accounts() -> App {
        let mut app = app();
        let mut work = app.state.accounts[0].clone();
        work.profile = "work".into();
        work.label = "work".into();
        work.user_id = "@me:work".into();
        app.state.accounts.push(work);
        let mut rooms = app.state.rooms.clone();
        for (id, name, is_dm) in [("work/!a", "Standup", false), ("work/!z", "Boss", true)] {
            rooms.push(RoomEntry {
                account: 1,
                unread: 2,
                ..room(id, name, is_dm)
            });
        }
        app.tell(Update::Rooms(rooms));
        app
    }

    /// Click the sidebar line that [`row_names`] calls `name`.
    fn click_row(app: &mut App, name: &str) {
        let at = row_names(app).iter().position(|row| row == name);
        let action = app.sidebar_lines()[at.expect(name)].action.clone();
        app.on_hit(action, &mut Vec::new());
    }

    fn row_names(app: &App) -> Vec<String> {
        app.sidebar_rows()
            .into_iter()
            .map(|row| match row {
                SidebarRow::Account { index } => format!("[{}]", app.state.accounts[index].profile),
                SidebarRow::Header { title } => title,
                SidebarRow::Folded { title, .. } => format!("{title} (folded)"),
                SidebarRow::Room { index } => app.state.rooms[index].name.clone(),
            })
            .collect()
    }

    #[test]
    fn catchup_goes_once_through_an_accounts_unread_chats_and_the_key_goes_on() {
        let mut app = two_accounts();
        let typed = |app: &mut App, text: &str| {
            app.focus = Focus::Composer;
            app.composer.set(text);
            app.on_event(key(KeyCode::Enter))
        };
        let next = |app: &mut App| {
            app.on_event(Event::Key(KeyEvent::new(
                KeyCode::Char('n'),
                KeyModifiers::ALT,
            )))
        };
        let opens = |commands: &[Command], room: &str| {
            assert!(
                commands
                    .iter()
                    .any(|command| matches!(command, Command::Open(key) if key.as_str() == room)),
                "{room}: {commands:?}"
            );
        };
        let unread = |app: &mut App, room: &str, count: u64| {
            let entry = app.state.rooms.iter_mut().find(|entry| entry.id == room);
            entry.unwrap().unread = count;
        };
        // Something unread in the other account, before the pass's rooms
        // in the list: the pass is the account's alone.
        unread(&mut app, "!a", 3);

        // A name that is nobody's: said, and kept to be put right.
        assert!(typed(&mut app, "/catchup nobody").is_empty());
        assert_eq!(app.composer.text(), "/catchup nobody");
        assert!(app.notice.as_deref().unwrap().contains("'nobody'"));
        assert_eq!(app.catch_up_line(), None);

        opens(&typed(&mut app, "/catchup work"), "work/!a");
        assert_eq!(app.composer.text(), "");
        assert_eq!(app.notice, None);
        assert_eq!(
            app.catch_up_line().as_deref(),
            Some("work: 1 of 2 · Alt+N next: Boss · /catchup skip, /catchup stop")
        );
        // Read, and busy again at once: the key goes on to the next of
        // the pass, not back and not to the other account's chat.
        unread(&mut app, "work/!a", 5);
        opens(&next(&mut app), "work/!z");
        unread(&mut app, "work/!z", 0);
        assert_eq!(
            app.catch_up_line().as_deref(),
            Some("work: 2 of 2 · Alt+N ends the pass")
        );
        assert!(next(&mut app).is_empty());
        assert_eq!(
            app.notice.as_deref(),
            Some(
                "Caught up with work: 2 chats. 1 more has something new. /catchup goes through them."
            )
        );
        // The second pass, by the command alone.
        opens(&typed(&mut app, "/catchup"), "work/!a");
        unread(&mut app, "work/!a", 0);
        assert_eq!(
            app.catch_up_line().as_deref(),
            Some("work: 1 of 1 · Alt+N ends the pass")
        );
        assert!(typed(&mut app, "/catchup stop").is_empty());
        assert_eq!(
            app.notice.as_deref(),
            Some("Stopped catching up with work at 1 of 1.")
        );
        assert_eq!(app.catch_up_line(), None);
        assert!(typed(&mut app, "/catchup stop").is_empty());
        assert_eq!(app.notice.as_deref(), Some("No catching up is going on."));

        // Without a pass the key is the next unread chat of the list as
        // it is, whatever account's.
        opens(&next(&mut app), "!a");
        unread(&mut app, "!a", 0);
        assert!(next(&mut app).is_empty());
        assert_eq!(app.notice.as_deref(), Some("Nothing else is unread."));
    }

    #[test]
    fn catchup_skips_a_chat_without_opening_it() {
        let mut app = two_accounts();
        let typed = |app: &mut App, text: &str| {
            app.focus = Focus::Composer;
            app.composer.set(text);
            app.on_event(key(KeyCode::Enter))
        };
        // No name: the account of the open room.
        app.open("work/!a".into(), &mut Vec::new());
        app.state.rooms[1].unread = 1;
        let commands = typed(&mut app, "/catchup");
        assert!(
            matches!(&commands[..], [.., Command::Open(room)] if room.as_str() == "work/!z"),
            "{commands:?}"
        );
        app.state.rooms[4].unread = 0;
        // The open room is being read and was none of it; one chat came
        // in since, which the pass does not have.
        assert_eq!(
            app.catch_up_line().as_deref(),
            Some("work: 1 of 1 · Alt+N ends the pass")
        );
        assert!(typed(&mut app, "/catchup stop").is_empty());

        app.state.rooms[0].unread = 1;
        app.state.rooms[2].unread = 1;
        let commands = typed(&mut app, "/catchup default");
        assert!(
            matches!(&commands[..], [.., Command::Open(room)] if room.as_str() == "!a"),
            "{commands:?}"
        );
        app.state.rooms[0].unread = 0;
        // Listed: Lunch Club, Dev Chat, then the people: Amy Winter.
        assert!(typed(&mut app, "/catchup skip").is_empty());
        assert_eq!(
            app.notice.as_deref(),
            Some(
                "Dev Chat skipped: it stays unread. default: 2 of 3 · Alt+N next: Amy Winter · /catchup skip, /catchup stop"
            )
        );
        assert_eq!(
            app.state.open_room.as_ref().map(RoomKey::as_str),
            Some("!a")
        );
        assert_eq!(app.state.rooms[2].unread, 1);
    }

    #[test]
    fn several_accounts_are_listed_one_under_the_other() {
        let app = two_accounts();
        assert_eq!(
            row_names(&app),
            [
                "[default]",
                "ROOMS",
                "Lunch Club",
                "Dev Chat",
                "PEOPLE",
                "Amy Winter",
                "[work]",
                "ROOMS",
                "Standup",
                "PEOPLE",
                "Boss"
            ]
        );
    }

    #[test]
    fn a_cycles_through_the_accounts_and_back_to_all() {
        let mut app = two_accounts();
        app.focus = Focus::Sidebar;
        app.on_event(key(KeyCode::Char('a')));
        assert_eq!(app.state.account_filter, Some(0));
        assert_eq!(
            row_names(&app),
            ["ROOMS", "Lunch Club", "Dev Chat", "PEOPLE", "Amy Winter"]
        );
        app.on_event(key(KeyCode::Char('a')));
        assert_eq!(row_names(&app), ["ROOMS", "Standup", "PEOPLE", "Boss"]);
        // The cursor moved along to a room that is listed.
        assert_eq!(app.cursor.room().map(RoomKey::as_str), Some("work/!a"));
        assert_eq!(app.active_account(), 1);
        app.on_event(Event::Key(KeyEvent::new(KeyCode::F(3), KeyModifiers::NONE)));
        assert_eq!(app.state.account_filter, None);
        assert!(app.state.config_dirty);
    }

    #[test]
    fn folding_a_section_of_one_account_leaves_the_others_open() {
        let mut app = two_accounts();
        // The cursor is in the first account's ROOMS.
        app.cursor = Cursor::Room("!a".into());
        app.focus = Focus::Sidebar;
        app.on_event(key(KeyCode::Char('z')));
        assert_eq!(
            row_names(&app),
            [
                "[default]",
                "ROOMS (folded)",
                "PEOPLE",
                "Amy Winter",
                "[work]",
                "ROOMS",
                "Standup",
                "PEOPLE",
                "Boss"
            ]
        );
        // The same holds while only that account is shown.
        app.on_hit(HitAction::AccountTab(Some(0)), &mut Vec::new());
        assert_eq!(row_names(&app), ["ROOMS (folded)", "PEOPLE", "Amy Winter"]);
        app.on_hit(HitAction::AccountTab(Some(1)), &mut Vec::new());
        assert_eq!(row_names(&app), ["ROOMS", "Standup", "PEOPLE", "Boss"]);
    }

    #[test]
    fn finding_a_room_by_name_looks_through_all_chats() {
        // A read room of each account: the unread view lists neither,
        // and one account's list not the other's.
        let mut app = two_accounts();
        let mut rooms = app.state.rooms.clone();
        for room in &mut rooms {
            room.unread = 0;
            room.mentions = 0;
        }
        let name_of = |account: usize| {
            let room = rooms.iter().find(|room| room.account == account);
            room.expect("a room of each account").name.clone()
        };
        let (here, there) = (name_of(0), name_of(1));
        app.tell(Update::Rooms(rooms));
        let find = |app: &mut App, name: &str| {
            app.on_event(Event::Key(KeyEvent::new(
                KeyCode::Char('k'),
                KeyModifiers::CONTROL,
            )));
            for c in name.chars() {
                app.on_event(key(KeyCode::Char(c)));
            }
            row_names(app)
        };

        app.focus = Focus::Sidebar;
        app.on_event(key(KeyCode::Char('U')));
        assert!(!row_names(&app).contains(&here));
        assert!(find(&mut app, &here).contains(&here));
        // Esc ends it, and the unread view is as it was.
        app.on_event(key(KeyCode::Esc));
        assert!(app.state.unread_only && !row_names(&app).contains(&here));
        app.on_event(key(KeyCode::Char('U')));

        app.set_account_filter(Some(0));
        assert!(!row_names(&app).contains(&there));
        assert!(find(&mut app, &there).contains(&there));
        app.on_event(key(KeyCode::Esc));
        assert_eq!(app.state.account_filter, Some(0));
        assert!(!row_names(&app).contains(&there));
    }

    #[test]
    fn the_unread_view_lists_only_unread_chats_of_all_accounts() {
        let mut app = two_accounts();
        let mut rooms = app.state.rooms.clone();
        rooms[1].mentions = 1; // Amy Winter (default account)
        rooms[1].unread = 1;
        app.tell(Update::Rooms(rooms));
        app.focus = Focus::Sidebar;
        app.on_event(key(KeyCode::Char('U')));
        // Mentions first; then the unread rooms of the other account.
        assert_eq!(row_names(&app), ["UNREAD", "Amy Winter", "Standup", "Boss"]);

        // The open room stays listed after it was read.
        let mut commands = Vec::new();
        app.on_hit(HitAction::OpenRoom("work/!a".into()), &mut commands);
        let mut rooms = app.state.rooms.clone();
        for room in &mut rooms {
            if room.id == "work/!a" {
                room.unread = 0;
            }
        }
        app.tell(Update::Rooms(rooms));
        assert_eq!(row_names(&app), ["UNREAD", "Amy Winter", "Standup", "Boss"]);
        app.on_hit(HitAction::OpenRoom("work/!z".into()), &mut commands);
        assert_eq!(row_names(&app), ["UNREAD", "Amy Winter", "Boss"]);

        // Alt+U leads back to everything.
        app.on_event(Event::Key(KeyEvent::new(KeyCode::F(4), KeyModifiers::NONE)));
        assert!(row_names(&app).contains(&"Lunch Club".to_owned()));
    }

    #[test]
    fn an_account_folds_like_a_section() {
        let mut app = two_accounts();
        click_row(&mut app, "[default]");
        assert_eq!(
            row_names(&app),
            ["[default]", "[work]", "ROOMS", "Standup", "PEOPLE", "Boss"]
        );
        // Filtering looks inside, and leaves out accounts without a match.
        app.filter.set("lunch");
        assert_eq!(row_names(&app), ["[default]", "ROOMS", "Lunch Club"]);
    }

    #[test]
    fn commands_without_a_room_follow_the_open_room() {
        let mut app = two_accounts();
        assert_eq!(app.active_account(), 0);
        let mut commands = Vec::new();
        app.on_hit(HitAction::OpenRoom("work/!a".into()), &mut commands);
        assert!(matches!(&commands[0], Command::Open(id) if id == "work/!a"));
        assert_eq!(app.active_account(), 1);
        assert_eq!(app.account().user_id, "@me:work");
        // Also while only the other account is listed.
        app.on_hit(HitAction::AccountTab(Some(0)), &mut commands);
        assert_eq!(app.active_account(), 1);
    }

    #[test]
    fn one_account_has_no_account_lines_and_a_does_nothing() {
        let mut app = app();
        app.focus = Focus::Sidebar;
        app.on_event(key(KeyCode::Char('a')));
        assert_eq!(app.state.account_filter, None);
        assert!(!row_names(&app).iter().any(|row| row.starts_with('[')));
    }

    #[test]
    fn rooms_of_a_space_are_listed_under_it_and_spaces_themselves_are_not() {
        let mut app = app();
        app.state.prefs.spaces = true;
        let mut rooms = app.state.rooms.clone();
        rooms[0].space = "School".into(); // Lunch Club
        rooms[2].space = "School/Class 7b".into(); // Dev Chat
        rooms.push(RoomEntry {
            is_space: true,
            ..room("!s", "School", false)
        });
        app.tell(Update::Rooms(rooms));
        assert_eq!(
            row_names(&app),
            [
                "School",
                "Lunch Club",
                "School/Class 7b",
                "Dev Chat",
                "PEOPLE",
                "Amy Winter"
            ]
        );
        // Folding the space takes its subspace along.
        click_row(&mut app, "School");
        assert_eq!(row_names(&app), ["School (folded)", "PEOPLE", "Amy Winter"]);
        app.state.folded.clear();

        // An own section (mixed list) wins over the space.
        app.state.prefs.mixed_list = true;
        app.state.sections = crate::sections::OwnSections::new(vec![crate::model::Section {
            name: "Mine".into(),
            rooms: vec!["!a".into()],
        }]);
        assert_eq!(
            row_names(&app),
            [
                "Mine",
                "Lunch Club",
                "School",
                "School/Class 7b",
                "Dev Chat",
                "CHATS",
                "Amy Winter"
            ]
        );

        // Switched off, spaces play no part.
        app.state.prefs.mixed_list = false;
        app.state.prefs.spaces = false;
        assert_eq!(
            row_names(&app),
            ["ROOMS", "Lunch Club", "Dev Chat", "PEOPLE", "Amy Winter"]
        );
    }

    #[test]
    fn what_was_typed_stays_with_its_room() {
        let mut app = chat();
        let first = app.state.open_room.clone().unwrap();
        type_text(&mut app, "half a thought");
        let other = app
            .state
            .rooms
            .iter()
            .find(|room| room.id != first)
            .unwrap()
            .id
            .clone();
        app.on_hit(HitAction::OpenRoom(other.clone()), &mut Vec::new());
        assert!(app.composer.is_empty());
        type_text(&mut app, "something else");
        app.on_hit(HitAction::OpenRoom(first.clone()), &mut Vec::new());
        assert_eq!(app.composer.text(), "half a thought");

        // Sent: nothing is left over.
        app.on_event(key(KeyCode::Enter));
        let (open, drafts) = app.session_state();
        assert_eq!(open, Some(first));
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts.get(&other, None), Some("something else"));
    }

    #[test]
    fn the_room_open_last_time_is_opened_again_once_it_is_listed() {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.restore_session(Some("!c".into()), drafts_of(&[("!c", "draft")]));
        app.tell(Update::Rooms(vec![room("!a", "Lunch Club", false)]));
        assert!(app.take_commands().is_empty());
        app.tell(Update::Rooms(vec![
            room("!a", "Lunch Club", false),
            room("!c", "Dev Chat", false),
        ]));
        assert!(matches!(&app.take_commands()[..], [Command::Open(id)] if id == "!c"));
        assert_eq!(app.composer.text(), "draft");
    }

    #[test]
    fn esc_leads_back_to_the_message_box_also_with_no_message_selected() {
        let mut app = chat();
        app.focus = Focus::Timeline;
        app.on_event(key(KeyCode::Up));
        assert!(app.selected.is_some());
        // Back to the newest: nothing is selected, the keys stay here.
        app.on_event(key(KeyCode::Char('G')));
        assert!(app.selected.is_none());
        assert_eq!(app.focus, Focus::Timeline);
        app.on_event(key(KeyCode::Esc));
        assert_eq!(app.focus, Focus::Composer);
    }

    #[test]
    fn u_jumps_to_the_first_new_message() {
        let mut app = chat();
        let mut items = vec![message("$old", "seen", false)];
        items.push(Item {
            key: "marker".into(),
            kind: ItemKind::ReadMarker,
            ..Item::default()
        });
        items.push(message("$new1", "first new", false));
        items.push(message("$new2", "second new", false));
        let room = app.state.open_room.clone().unwrap();
        app.tell(Update::Timeline { room, items });
        app.focus = Focus::Timeline;
        app.on_event(key(KeyCode::Char('u')));
        assert_eq!(app.selected.as_deref(), Some("$new1"));
    }

    #[test]
    fn leaving_a_room_ends_the_writing_there_and_a_draft_found_is_not_writing() {
        let mut app = chat();
        type_text(&mut app, "half a");
        app.take_commands();
        let mut commands = Vec::new();
        app.open("!b".into(), &mut commands);
        // "Stopped" goes out before the backend turns to the other room.
        assert!(
            matches!(
                &commands[..],
                [Command::Typing(false), Command::Open { .. }, ..]
            ),
            "{commands:?}"
        );
        assert!(app.take_commands().is_empty());
        // Back: the draft is there again, and nobody is told we write.
        app.open("!a".into(), &mut Vec::new());
        assert_eq!(app.composer.text(), "half a");
        app.on_event(key(KeyCode::Left));
        assert!(app.take_commands().is_empty(), "nothing was typed");
    }

    #[test]
    fn the_account_told_we_write_hears_that_we_stopped_after_the_accounts_swapped() {
        let mut app = two_accounts();
        app.open("work/!a".into(), &mut Vec::new());
        type_text(&mut app, "half a");
        app.take_commands();
        // "work" goes to the top: the room told is the first account's now.
        app.state.swap_accounts(0, 1);
        let mut commands = Vec::new();
        app.open("!a".into(), &mut commands);
        assert_eq!(app.active_account(), 1);
        assert!(
            matches!(
                &commands[..],
                [Command::To { account: 0, command }, ..] if matches!(**command, Command::Typing(false))
            ),
            "{commands:?}"
        );
    }

    #[test]
    fn a_command_without_what_it_needs_stays_in_the_box_with_how_it_goes() {
        let mut app = chat();
        for (typed, hint) in [
            ("/me", "/me waves"),
            ("/file  ", "Which file?"),
            ("/upload", "Which file?"),
            ("/recover", "recovery key"),
        ] {
            app.composer.set(typed);
            let mut commands = Vec::new();
            app.submit(&mut commands);
            assert!(commands.is_empty(), "{typed}: {commands:?}");
            let name = typed.trim();
            assert_eq!(app.composer.text(), format!("{name} "));
            let notice = app.notice.take().unwrap_or_default();
            assert!(notice.contains(hint), "{typed}: {notice}");
        }
    }

    #[test]
    fn an_invitation_is_joined_only_when_opened_twice() {
        let mut app = chat();
        let mut rooms = app.state.rooms.clone();
        rooms.push(RoomEntry {
            id: "!party".into(),
            name: "Party".into(),
            is_invite: true,
            ..RoomEntry::default()
        });
        app.tell(Update::Rooms(rooms));
        let mut commands = Vec::new();
        app.open("!party".into(), &mut commands);
        assert!(commands.is_empty(), "{commands:?}");
        assert_eq!(
            app.state.open_room.as_ref().map(RoomKey::as_str),
            Some("!a")
        );
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|notice| notice.contains("invitation"))
        );
        app.open("!party".into(), &mut commands);
        assert!(
            matches!(&commands[..], [Command::Open { .. }, ..]),
            "{commands:?}"
        );
        assert_eq!(
            app.state.open_room.as_ref().map(RoomKey::as_str),
            Some("!party")
        );
    }

    #[test]
    fn the_room_open_last_time_is_not_joined_at_the_start_when_it_is_an_invitation_now() {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.restore_session(Some("!party".into()), Default::default());
        let rooms = vec![
            RoomEntry {
                id: "!a".into(),
                name: "A".into(),
                ..RoomEntry::default()
            },
            RoomEntry {
                id: "!party".into(),
                name: "Party".into(),
                is_invite: true,
                ..RoomEntry::default()
            },
        ];
        // The start brings several room lists within the minute.
        for _ in 0..3 {
            app.tell(Update::Rooms(rooms.clone()));
        }
        assert_eq!(app.state.open_room, None);
        let effects = app.take_effects();
        assert!(
            !effects
                .iter()
                .any(|effect| matches!(effect, Effect::Command(Command::Open(_)))),
            "{effects:?}"
        );
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|notice| notice.contains("invitation"))
        );
        // Nothing was asked that one Enter would answer: the first asks.
        app.focus = Focus::Sidebar;
        assert_eq!(app.cursor.room().map(RoomKey::as_str), Some("!party"));
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert_eq!(app.state.open_room, None);
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Open(room)] if room == "!party"),
            "{commands:?}"
        );
    }

    /// `chat()` with an invitation "Party" in the list, the cursor on it.
    fn invited() -> App {
        let mut app = chat();
        let mut rooms = app.state.rooms.clone();
        rooms.push(RoomEntry {
            id: "!party".into(),
            name: "Party".into(),
            is_invite: true,
            ..RoomEntry::default()
        });
        app.tell(Update::Rooms(rooms));
        app.focus = Focus::Sidebar;
        app.cursor = Cursor::Room("!party".into());
        app
    }

    #[test]
    fn any_other_key_takes_the_question_about_an_invitation_back() {
        let mut app = invited();
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert!(app.state.invitation_asked().is_some());
        // Away and back: Enter asks again.
        app.on_event(key(KeyCode::Down));
        assert!(app.state.invitation_asked().is_none());
        app.on_event(key(KeyCode::Up));
        assert_eq!(app.cursor.room().map(RoomKey::as_str), Some("!party"));
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert_eq!(
            app.state.open_room.as_ref().map(RoomKey::as_str),
            Some("!a")
        );
        // Enter right again joins.
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Open(room)] if room == "!party"),
            "{commands:?}"
        );
    }

    #[test]
    fn the_keys_for_the_next_room_pass_over_invitations() {
        let mut app = invited();
        let alt = |code| Event::Key(KeyEvent::new(code, KeyModifiers::ALT));
        let mut seen = Vec::new();
        for _ in 0..8 {
            app.on_event(alt(KeyCode::Down));
            seen.push(app.state.open_room.clone().unwrap_or_default());
        }
        assert!(seen.iter().all(|room| room != "!party"), "{seen:?}");
        assert!(seen.contains(&RoomKey::from("!b")), "{seen:?}");
        assert!(app.state.invitation_asked().is_none());
    }

    #[test]
    fn a_room_that_comes_later_does_not_open_under_someone_writing() {
        let mut app = chat();
        type_text(&mut app, "still writing here");
        app.tell(Update::GoTo("!b".into()));
        assert_eq!(
            app.state.open_room.as_ref().map(RoomKey::as_str),
            Some("!a")
        );
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|notice| notice.contains("marked"))
        );
        // With nothing being written it opens.
        app.composer.clear();
        app.tell(Update::GoTo("!b".into()));
        assert_eq!(
            app.state.open_room.as_ref().map(RoomKey::as_str),
            Some("!b")
        );
    }

    #[test]
    fn a_room_listed_after_its_command_does_not_open_under_someone_writing_either() {
        // "/join": the account says to go there before the room is listed.
        let mut app = chat();
        app.tell(Update::GoTo("!new".into()));
        type_text(&mut app, "still writing here");
        let mut rooms = app.state.rooms.clone();
        rooms.push(room("!new", "Book Club", false));
        app.tell(Update::Rooms(rooms.clone()));
        assert_eq!(
            app.state.open_room.as_ref().map(RoomKey::as_str),
            Some("!a")
        );
        assert_eq!(app.composer.text(), "still writing here");
        assert_eq!(app.cursor.room().map(RoomKey::as_str), Some("!new"));
        assert_eq!(
            app.notice.as_deref(),
            Some("Book Club is there: marked in the list.")
        );
        // The room open last time waits for free hands as well.
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.restore_session(Some("!new".into()), Default::default());
        app.focus = Focus::Composer;
        type_text(&mut app, "/the");
        app.tell(Update::Rooms(rooms.clone()));
        assert_eq!(app.state.open_room, None);
        assert_eq!(app.composer.text(), "/the");
        app.composer.clear();
        app.tell(Update::Rooms(rooms));
        assert_eq!(
            app.state.open_room.as_ref().map(RoomKey::as_str),
            Some("!new")
        );
    }

    #[test]
    fn the_message_box_moves_and_deletes_by_words() {
        let mut app = chat();
        type_text(&mut app, "hello big world");
        let with = |code, modifiers| Event::Key(KeyEvent::new(code, modifiers));
        app.on_event(with(KeyCode::Left, KeyModifiers::CONTROL));
        app.on_event(with(KeyCode::Left, KeyModifiers::ALT));
        assert_eq!(app.composer.before_cursor(), "hello ");
        app.on_event(with(KeyCode::Right, KeyModifiers::CONTROL));
        app.on_event(with(KeyCode::Backspace, KeyModifiers::CONTROL));
        assert_eq!(app.composer.text(), "hello  world");
        app.on_event(ctrl('h'));
        assert_eq!(app.composer.text(), " world");
        app.on_event(with(KeyCode::Delete, KeyModifiers::CONTROL));
        assert_eq!(app.composer.text(), "");
        assert_eq!(app.focus, Focus::Composer);
    }

    #[test]
    fn the_message_box_edits_as_every_field_does() {
        let mut app = chat();
        type_text(&mut app, "hi :sm");
        // An Alt key bound to nothing types nothing, as in any field.
        app.on_event(Event::Key(KeyEvent::new(
            KeyCode::Char('x'),
            KeyModifiers::ALT,
        )));
        assert_eq!(app.composer.text(), "hi :sm");
        app.on_event(ctrl('a'));
        assert_eq!(app.composer.cursor(), 0);
        app.on_event(ctrl('e'));
        assert_eq!(app.composer.before_cursor(), "hi :sm");
        // Any deletion lets the popup show again, Ctrl+W's too.
        assert!(!app.emoji_matches().is_empty());
        app.on_event(key(KeyCode::Esc));
        assert!(app.mention_hidden && app.emoji_matches().is_empty());
        app.on_event(ctrl('w'));
        assert_eq!(app.composer.text(), "hi ");
        assert!(!app.mention_hidden);
    }

    #[test]
    fn alt_letters_open_the_dialogs_and_the_f_keys_still_do() {
        let mut app = chat();
        let alt = |c| Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT));
        type_text(&mut app, "hi");
        app.on_event(alt('s'));
        assert!(app.overlays.is_open::<SettingsDialog>());
        app.on_event(alt('s'));
        assert!(!app.overlays.is_open::<SettingsDialog>());
        app.on_event(key(KeyCode::F(2)));
        assert!(app.overlays.is_open::<SettingsDialog>());
        // The help opens over a dialog, and closes again.
        app.on_event(alt('h'));
        assert!(app.overlays.is_open::<help::Help>());
        app.on_event(key(KeyCode::F(1)));
        assert!(!app.overlays.is_open::<help::Help>());
        app.on_event(key(KeyCode::Esc));
        app.on_event(alt('e'));
        assert!(app.overlays.is_open::<emoji_picker::EmojiPicker>());
        app.on_event(key(KeyCode::Esc));
        app.on_event(alt('m'));
        assert!(app.overlays.is_open::<format_menu::FormatMenu>());
        app.on_event(key(KeyCode::Esc));
        // None of them typed its letter.
        assert_eq!(app.composer.text(), "hi");
    }

    #[test]
    fn the_room_hears_when_we_write_and_when_we_stop() {
        let mut app = chat();
        type_text(&mut app, "hi");
        let told = app.take_commands();
        assert!(
            matches!(&told[..], [Command::Typing(true), Command::Typing(true)]),
            "{told:?}"
        );
        app.on_event(key(KeyCode::Enter));
        assert!(matches!(&app.take_commands()[..], [Command::Typing(false)]));

        // Commands are not messages being written; and it can be switched off.
        type_text(&mut app, "/se");
        assert!(app.take_commands().is_empty());
        app.composer.clear();
        // Also with a space in front, which runs as a command too.
        type_text(&mut app, " /recover EsTc");
        assert!(app.take_commands().is_empty());
        app.composer.clear();
        app.state.prefs.typing_notices = false;
        type_text(&mut app, "quiet");
        assert!(app.take_commands().is_empty());
    }

    #[test]
    fn recover_is_read_in_whatever_case_it_is_typed() {
        let mut app = chat();
        type_text(&mut app, "/Recover EsTc 1234");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Recover(key)] if key == "EsTc 1234"),
            "{commands:?}"
        );
        assert_eq!(app.composer.text(), "");
    }

    #[test]
    fn an_account_in_iserv_mode_starts_no_chat_and_keeps_no_keys() {
        let mut app = chat();
        app.state.set_iserv(0, true);
        let refused = |app: &mut App, line: &str| {
            type_text(app, line);
            let commands = app.on_event(key(KeyCode::Enter));
            assert!(commands.is_empty(), "{line}: {commands:?}");
            assert_eq!(
                app.notice.as_deref(),
                Some(crate::features::NOT_ON_ISERV),
                "{line}"
            );
            app.notice = None;
            app.composer.clear();
        };
        for line in [
            "/dm @amy:x",
            "/room Club",
            "/verify",
            "/backup",
            "/recover EsTc",
        ] {
            refused(&mut app, line);
        }
        // What was typed is not lost with it (a key never stays).
        type_text(&mut app, "/dm @amy:x");
        app.on_event(key(KeyCode::Enter));
        assert_eq!(app.composer.text(), "/dm @amy:x");
        app.composer.clear();
        type_text(&mut app, "/Recover EsTc");
        app.on_event(key(KeyCode::Enter));
        assert!(app.composer.is_empty());
        app.notice = None;
        // Joining is there.
        type_text(&mut app, "/join #club:x");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Join { .. }]),
            "{commands:?}"
        );
        // A message without a thread starts none; leaving is there.
        let item = app.state.items[0].clone();
        let offered = app.message_actions(&item);
        assert!(
            !offered
                .iter()
                .any(|offer| offer.action == BarAction::Thread)
        );
        app.overlays.open(RoomMenu {
            room: "!a".into(),
            ..RoomMenu::default()
        });
        let rows = app.room_menu_rows();
        assert!(!rows.iter().any(|(item, _)| *item == RoomMenuItem::Notify));
        assert!(rows.iter().any(|(item, _)| *item == RoomMenuItem::Leave));
    }

    #[test]
    fn dm_and_invite_take_an_id_or_a_completed_name() {
        let mut app = with_members(chat());
        type_text(&mut app, "/dm @am");
        // Tab completes the name, as in a message.
        app.on_event(key(KeyCode::Tab));
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::StartDm { user_id }] if user_id == "@amy:x"),
            "{commands:?} / {:?}",
            app.composer.text()
        );
        type_text(&mut app, "/invite @new:other.org");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Invite { user_id, .. }] if user_id == "@new:other.org"),
            "{commands:?}"
        );
        type_text(&mut app, "/room Book club");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(&commands[..], [Command::CreateRoom { name }] if name == "Book club"));
    }

    #[test]
    fn a_message_is_pinned_with_p_and_forwarded_with_f() {
        let mut app = chat();
        app.on_event(key(KeyCode::Up));
        let selected = app.selected.clone().unwrap();
        let commands = app.on_event(key(KeyCode::Char('p')));
        assert!(
            matches!(&commands[..], [Command::TogglePin { event_id }] if *event_id == selected)
        );
        // Done: the strip went with the selection.
        assert_eq!(app.selected, None);
        assert_eq!(app.focus, Focus::Composer);

        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Char('f')));
        assert!(app.overlays.is_open::<Forward>());
        let names: Vec<&str> = app
            .forward_targets()
            .iter()
            .map(|room| room.name.as_str())
            .collect();
        assert_eq!(names, ["Lunch Club", "Amy Winter", "Dev Chat"]);
        type_text(&mut app, "dev");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Forward { event_id, to }]
                if *event_id == selected && *to == "!c"),
            "{commands:?}"
        );
        assert!(!app.overlays.is_open::<Forward>());
    }

    #[test]
    fn a_room_opened_under_forward_or_react_closes_them() {
        // A notification's click opens another room under the dialog:
        // its command would go to that room, where the message is not.
        let mut app = chat();
        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Char('f')));
        assert!(app.overlays.is_open::<Forward>());
        app.open_from_notification("!b".into());
        assert!(!app.overlays.is_open::<Forward>());
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|n| n.contains("Given up"))
        );
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            !commands
                .iter()
                .any(|command| matches!(command, Command::Forward { .. })),
            "{commands:?}"
        );

        let mut app = chat();
        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Char('a')));
        app.on_event(key(KeyCode::Char('0')));
        assert!(app.overlays.is_open::<EmojiPicker>());
        app.open_from_notification("!b".into());
        assert!(!app.overlays.is_open::<EmojiPicker>());

        // One for the message box stays: the box is there in any room.
        let mut app = chat();
        app.open_emoji_picker(PickFor::Insert);
        app.open_from_notification("!b".into());
        assert!(app.overlays.is_open::<EmojiPicker>());
    }

    #[test]
    fn forwarding_means_the_room_the_cursor_was_put_on_when_the_list_moves() {
        let mut app = chat();
        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Char('f')));
        app.on_event(key(KeyCode::Down));
        let on = app.forward_targets()[1].id.clone();
        assert_eq!(app.forward_cursor(), Some(1));
        // A message arrives somewhere: the list is in another order.
        let mut rooms = app.state.rooms.clone();
        rooms.rotate_left(1);
        app.tell(Update::Rooms(rooms.clone()));
        assert_eq!(app.forward_cursor(), Some(0));
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Forward { to, .. }] if *to == on),
            "{commands:?}"
        );
        // The room chosen went: Enter forwards to no other in its row.
        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Char('f')));
        let on = app.forward_targets()[0].id.clone();
        rooms.retain(|room| room.id != on);
        app.tell(Update::Rooms(rooms));
        assert_eq!(app.forward_cursor(), None);
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert!(app.overlays.is_open::<Forward>());
        // The arrow keys choose anew.
        app.on_event(key(KeyCode::Down));
        assert_eq!(app.forward_cursor(), Some(0));
    }

    #[test]
    fn the_pinned_view_is_for_reading() {
        let mut app = chat();
        type_text(&mut app, "/pins");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::OpenThread { event_id }] if event_id == "pinned"),
            "{commands:?}"
        );
        type_text(&mut app, "hello");
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert_eq!(app.composer.text(), "hello");
        // Every command that writes into the conversation (both names of
        // the one that sends a file).
        for command in [
            "/file /tmp/x.png",
            "/upload /tmp/x.png",
            "/me waves",
            "//hello",
            "/poll Lunch? | Yes | No",
            "/paste",
        ] {
            app.composer.set(command);
            assert!(app.on_event(key(KeyCode::Enter)).is_empty(), "{command}");
            assert_eq!(app.composer.text(), command);
        }
        app.composer.clear();
        let commands = app.on_event(key(KeyCode::Esc));
        assert!(matches!(&commands[..], [Command::CloseThread]));
    }

    #[test]
    fn link_previews_are_asked_for_once_and_only_when_switched_on() {
        let mut app = chat();
        let key = app.state.open_room.clone().unwrap();
        let items = vec![message(
            "$l",
            "look: https://example.org/a and https://b.example",
            false,
        )];
        app.tell(Update::Timeline {
            room: key.clone(),
            items: items.clone(),
        });
        assert!(app.take_commands().is_empty());

        app.state.prefs.link_previews = true;
        app.tell(Update::Timeline {
            room: key.clone(),
            items: items.clone(),
        });
        let asked = app.take_commands();
        assert!(
            matches!(
                &asked[..],
                [Command::PreviewLink { room, url }]
                    if url == "https://example.org/a" && *room == key
            ),
            "{asked:?}"
        );
        app.tell(Update::Timeline { room: key, items });
        assert!(app.take_commands().is_empty());
    }

    #[test]
    fn a_key_bound_in_the_config_does_what_the_built_in_one_does() {
        let mut app = chat();
        let bound = [(
            "search".to_owned(),
            crate::config::Keys::One("ctrl+s".to_owned()),
        )]
        .into_iter()
        .collect();
        app.keymap = crate::keys::Keymap::of(&bound).0;
        app.on_event(ctrl('s'));
        assert!(app.overlays.is_open::<Search>());
        app.overlays.close::<Search>();
        // The built-in key no longer is.
        app.on_event(ctrl('f'));
        assert!(!app.overlays.is_open::<Search>());
        // Ctrl+C quits wherever the keys are.
        app.focus = Focus::Panel;
        app.on_event(ctrl('c'));
        assert!(app.should_quit);
    }

    #[test]
    fn the_recovery_key_is_shown_until_closed_and_can_be_copied() {
        let mut app = chat();
        type_text(&mut app, "/backup");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(&commands[..], [Command::Backup { renew: false }]));
        app.tell(Update::RecoveryKey("EsTc 1234 abcd".into()));
        app.on_event(key(KeyCode::Char('c')));
        assert_eq!(app.take_clipboard().as_deref(), Some("EsTc 1234 abcd"));
        assert!(app.overlays.is_open::<RecoveryKey>());
        app.on_event(key(KeyCode::Esc));
        assert!(!app.overlays.is_open::<RecoveryKey>());
    }

    #[test]
    fn resetting_the_identity_asks_for_the_password_first() {
        let mut app = chat();
        type_text(&mut app, "/reset-identity");
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert!(app.overlays.is_open::<ResetPrompt>());
        type_text(&mut app, "hunter2");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::To { account: 0, command }]
                if matches!(&**command, Command::ResetIdentity { password } if password == "hunter2")),
            "{commands:?}"
        );
        // Esc backs out without doing anything.
        type_text(&mut app, "/reset-identity");
        app.on_event(key(KeyCode::Enter));
        assert!(app.on_event(key(KeyCode::Esc)).is_empty());
        assert!(!app.overlays.is_open::<ResetPrompt>());
    }

    #[test]
    fn rooms_and_people_can_share_one_section() {
        let mut app = app();
        app.focus = Focus::Sidebar;
        app.on_event(key(KeyCode::Char('m')));
        assert!(app.state.prefs.mixed_list && app.state.config_dirty);
        assert_eq!(
            app.sidebar_rows(),
            [
                SidebarRow::Header {
                    title: "CHATS".into()
                },
                SidebarRow::Room { index: 0 },
                SidebarRow::Room { index: 1 },
                SidebarRow::Room { index: 2 },
            ]
        );
    }

    #[test]
    fn a_section_folded_by_key_unfolds_by_key_and_the_cursor_jumps_between_sections() {
        // Rows: ROOMS, Lunch Club, Dev Chat, PEOPLE, Amy Winter.
        let mut app = app();
        app.focus = Focus::Sidebar;
        app.cursor = Cursor::Room("!c".into());
        let press = |app: &mut App, c| app.on_event(key(KeyCode::Char(c)));

        // z folds the room's section and leaves the cursor on its
        // header; z or Enter there brings the rooms back.
        press(&mut app, 'z');
        assert_eq!(row_names(&app)[0], "ROOMS (folded)");
        let rooms = app
            .cursor
            .header()
            .map(str::to_owned)
            .expect("on the header");
        press(&mut app, 'z');
        assert_eq!(row_names(&app)[0], "ROOMS");
        assert_eq!(app.cursor.header().map(str::to_owned), Some(rooms.clone()));
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert_eq!(row_names(&app)[0], "ROOMS (folded)");
        assert_eq!(app.state.open_room, None);
        // The keys about a room have none there.
        assert!(press(&mut app, 'p').is_empty());
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|notice| notice.contains("room first"))
        );

        // Shift+arrows too (as < and >): no room is moved, and the sort
        // order is not turned to the own one.
        let sort = app.state.prefs.sort;
        for code in [KeyCode::Down, KeyCode::Up] {
            app.notice = None;
            app.on_event(Event::Key(KeyEvent::new(code, KeyModifiers::SHIFT)));
            assert!(
                app.notice
                    .as_deref()
                    .is_some_and(|n| n.contains("room first"))
            );
            assert_eq!(app.state.prefs.sort, sort);
            assert_eq!(app.cursor.header().map(str::to_owned), Some(rooms.clone()));
        }

        // J and K go from header to header, folded or not, and stop at
        // the list's ends.
        press(&mut app, 'J');
        let people = app
            .cursor
            .header()
            .map(str::to_owned)
            .expect("on the next header");
        assert_ne!(people, rooms);
        press(&mut app, 'J');
        assert_eq!(app.cursor.header().map(str::to_owned), Some(people.clone()));
        press(&mut app, 'K');
        assert_eq!(app.cursor.header().map(str::to_owned), Some(rooms.clone()));
        press(&mut app, 'K');
        assert_eq!(app.cursor.header().map(str::to_owned), Some(rooms.clone()));

        // Down from a header is the first room under it (here past the
        // folded rooms), up from one the room above it.
        app.on_event(key(KeyCode::Down));
        assert_eq!(app.cursor.header().map(str::to_owned), None);
        assert_eq!(app.cursor.room().map(RoomKey::as_str), Some("!b"));
        // From a room, K is its own section's header.
        press(&mut app, 'K');
        assert_eq!(app.cursor.header().map(str::to_owned), Some(people.clone()));
        press(&mut app, 'K');
        press(&mut app, 'z');
        press(&mut app, 'J');
        app.on_event(key(KeyCode::Up));
        assert_eq!(app.cursor.room().map(RoomKey::as_str), Some("!c"));

        // Opening a room takes the cursor to it.
        press(&mut app, 'K');
        click_row(&mut app, "Amy Winter");
        assert_eq!(app.cursor.header().map(str::to_owned), None);
    }

    #[test]
    fn sections_fold_to_a_summary_and_filtering_looks_inside() {
        let mut app = app();
        app.focus = Focus::Sidebar;
        app.state.rooms[2].unread = 3;
        app.cursor = Cursor::Room(app.state.rooms[0].id.clone());
        app.on_event(key(KeyCode::Char('z')));
        assert_eq!(
            app.sidebar_rows(),
            [
                SidebarRow::Folded {
                    title: "ROOMS".into(),
                    rooms: 2,
                    unread: 3,
                    mentions: 0
                },
                SidebarRow::Header {
                    title: "PEOPLE".into()
                },
                SidebarRow::Room { index: 1 },
            ]
        );
        // The cursor left the folded rooms for their section's header;
        // down from there is the first room listed.
        assert!(app.cursor.on_header());
        app.on_event(key(KeyCode::Down));
        assert_eq!(app.cursor.room(), Some(&app.state.rooms[1].id));
        // Moving skips the folded rooms.
        app.on_event(key(KeyCode::Up));
        assert_eq!(app.cursor.room(), Some(&app.state.rooms[1].id));

        // A filter finds rooms in folded sections too.
        let name = app.state.rooms[0].name.clone();
        app.filter.set(&name);
        assert!(app.sidebar_rows().contains(&SidebarRow::Room { index: 0 }));
        app.filter.clear();

        click_row(&mut app, "ROOMS (folded)");
        assert_eq!(
            app.sidebar_rows()[0],
            SidebarRow::Header {
                title: "ROOMS".into()
            }
        );
        click_row(&mut app, "PEOPLE");
        app.on_event(key(KeyCode::Char('Z')));
        assert!(app.state.folded.is_empty());
    }

    #[test]
    fn y_copies_only_the_code_and_x_unfolds() {
        let mut app = chat();
        let code = Item {
            key: "c".into(),
            event_id: "$c".into(),
            body: "run this:\n```sh\nls -la\n```\nthanks".into(),
            ..Item::default()
        };
        app.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![code],
        });
        // Folded from two lines on, which the drawing finds out.
        app.state.prefs.long_messages = 2;
        crate::ui::render_to_text(&mut app, 80, 24);
        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Char('x')));
        assert!(app.expanded.contains("$c"));
        app.on_event(key(KeyCode::Char('y')));
        assert_eq!(app.take_clipboard().as_deref(), Some("ls -la"));

        app.on_hit(
            HitAction::CopyCode {
                event_id: "$c".into(),
                index: 0,
            },
            &mut Vec::new(),
        );
        assert_eq!(app.take_clipboard().as_deref(), Some("ls -la"));
        app.on_hit(
            HitAction::CopyCode {
                event_id: "$c".into(),
                index: 5,
            },
            &mut Vec::new(),
        );
        assert!(app.take_clipboard().is_none());
    }

    #[test]
    fn the_message_box_takes_several_lines() {
        let mut app = chat();
        app.on_event(Event::Paste("```\nls -la\n```\n".into()));
        assert_eq!(app.composer.text(), "```\nls -la\n```");
        // Up moves inside the text first; only from the first line does it
        // go to the conversation.
        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Up));
        assert!(app.selected.is_none());
        assert_eq!(app.composer.cursor(), 3);
        app.on_event(key(KeyCode::Down));
        assert_eq!(app.composer.cursor(), 7);

        app.composer.clear();
        app.on_event(key(KeyCode::Char('a')));
        app.on_event(Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT)));
        app.on_event(key(KeyCode::Char('b')));
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(&commands[..], [Command::Send { text, .. }] if text == "a\nb"));
    }

    #[test]
    fn ctrl_v_asks_the_clipboard_and_a_picture_waits_for_enter() {
        let mut app = chat();
        let commands = app.on_event(Event::Key(KeyEvent::new(
            KeyCode::Char('v'),
            KeyModifiers::CONTROL,
        )));
        assert!(matches!(&commands[..], [Command::ClipboardPaste]));

        app.tell(Update::PastedText("hello\nthere".into()));
        assert_eq!(app.composer.text(), "hello\nthere");
        // With text in the box the picture is not put on top of it.
        app.tell(Update::PastedImage("/tmp/p.png".into()));
        assert_eq!(app.composer.text(), "hello\nthere");

        app.composer.clear();
        app.tell(Update::PastedImage("/tmp/p.png".into()));
        assert_eq!(app.composer.text(), "/file /tmp/p.png");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(&commands[..], [Command::SendFile { path, .. }] if path == "/tmp/p.png"));
    }

    #[test]
    fn slash_suggests_commands_and_enter_runs_the_ones_without_arguments() {
        let mut app = chat();
        app.on_event(key(KeyCode::Char('/')));
        let Popup { title, rows, .. } = app.popup();
        assert_eq!(title, " commands · Tab ");
        assert_eq!(rows.len(), COMMANDS.len());

        // "/p" narrows it down; Tab completes and leaves room for the argument.
        app.on_event(key(KeyCode::Char('p')));
        let names: Vec<String> = app.popup().rows.into_iter().map(|row| row.0).collect();
        assert_eq!(names, ["/poll", "/paste", "/polls", "/pins"]);
        app.on_event(key(KeyCode::Tab));
        assert_eq!(app.composer.text(), "/poll ");
        assert!(
            app.command_matches().is_empty(),
            "no popup once the name is done"
        );

        // Enter on a command without argument runs it at once.
        app.composer.clear();
        for c in "/set".chars() {
            app.on_event(key(KeyCode::Char(c)));
        }
        app.on_event(key(KeyCode::Enter));
        assert!(app.overlays.is_open::<SettingsDialog>());
        assert!(app.composer.is_empty());

        // Enter on one with an argument only completes it.
        app.overlays.close::<SettingsDialog>();
        for c in "/th".chars() {
            app.on_event(key(KeyCode::Char(c)));
        }
        app.on_event(key(KeyCode::Enter));
        assert_eq!(app.composer.text(), "/theme ");
    }

    #[test]
    fn long_ids_are_cut_in_the_middle() {
        assert_eq!(short_id("@amy:example.org", 30), "@amy:example.org");
        let long =
            "@11111111-2222-4333-8444-555555555555:66666666-7777-4888-9999-aaaaaaaaaaaa.iserv.host";
        let short = short_id(long, 30);
        assert_eq!(short.chars().count(), 30);
        assert!(
            short.starts_with("@11111111-2222") && short.ends_with(".iserv.host"),
            "{short}"
        );
    }

    #[test]
    fn sidebar_groups_rooms_before_people() {
        assert_eq!(
            app().sidebar_rows(),
            [
                SidebarRow::Header {
                    title: "ROOMS".into()
                },
                SidebarRow::Room { index: 0 },
                SidebarRow::Room { index: 2 },
                SidebarRow::Header {
                    title: "PEOPLE".into()
                },
                SidebarRow::Room { index: 1 },
            ]
        );
    }

    #[test]
    fn pinned_rooms_and_people_move_to_their_own_section_on_top() {
        let mut app = app();
        app.on_event(key(KeyCode::Down)); // cursor on Dev Chat
        let commands = app.on_event(key(KeyCode::Char('p')));
        assert!(
            matches!(&commands[..], [Command::SetFavourite { room, value: true }] if room == "!c")
        );
        assert_eq!(
            app.sidebar_rows(),
            [
                SidebarRow::Header {
                    title: "PINNED".into()
                },
                SidebarRow::Room { index: 2 },
                SidebarRow::Header {
                    title: "ROOMS".into()
                },
                SidebarRow::Room { index: 0 },
                SidebarRow::Header {
                    title: "PEOPLE".into()
                },
                SidebarRow::Room { index: 1 },
            ]
        );
        // Pressing it again unpins.
        let commands = app.on_event(key(KeyCode::Char('p')));
        assert!(matches!(
            &commands[..],
            [Command::SetFavourite { value: false, .. }]
        ));
    }

    #[test]
    fn right_click_on_a_room_opens_its_menu() {
        let mut app = app();
        app.hits.push(Hit {
            rect: Rect::new(1, 4, 20, 1),
            action: HitAction::OpenRoom("!b".into()),
        });
        let commands = app.on_event(mouse(MouseEventKind::Down(MouseButton::Right), 5, 4));
        assert!(commands.is_empty());
        assert!(
            app.state.open_room.is_none(),
            "right-click must not open the room"
        );
        assert_eq!(
            app.room_menu_rows()
                .into_iter()
                .map(|(_, label)| label)
                .collect::<Vec<_>>(),
            [
                "Open",
                "Pin to top",
                "Move to section…",
                "Low priority",
                "Notify: default",
                "Room info…",
                "Leave…"
            ]
        );

        // Second row: pin.
        app.on_event(key(KeyCode::Down));
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::SetFavourite { room, value: true }] if *room == "!b")
        );
        assert!(!app.overlays.is_open::<RoomMenu>());

        // "Move to section…" opens the section picker for that room.
        app.on_event(mouse(MouseEventKind::Down(MouseButton::Right), 5, 4));
        app.on_hit(
            HitAction::RoomMenuPick(RoomMenuItem::Section),
            &mut Vec::new(),
        );
        assert_eq!(
            app.overlays
                .get::<SectionPicker>()
                .map(|picker| picker.room.as_str()),
            Some("!b")
        );
    }

    #[test]
    fn sort_modes_reorder_within_sections() {
        let mut app = app();
        app.state.rooms[2].unread = 4;
        app.on_event(key(KeyCode::Char('s')));
        assert_eq!(app.state.prefs.sort, SortMode::Name);
        assert_eq!(
            app.sidebar_rows()[1..3],
            [SidebarRow::Room { index: 2 }, SidebarRow::Room { index: 0 }]
        );
        app.on_event(key(KeyCode::Char('s')));
        assert_eq!(app.state.prefs.sort, SortMode::Unread);
        assert_eq!(
            app.sidebar_rows()[1..3],
            [SidebarRow::Room { index: 2 }, SidebarRow::Room { index: 0 }]
        );
        app.state.rooms[2].unread = 0;
        assert_eq!(
            app.sidebar_rows()[1..3],
            [SidebarRow::Room { index: 0 }, SidebarRow::Room { index: 2 }]
        );
        assert!(app.state.config_dirty);
    }

    #[test]
    fn enter_opens_the_cursor_room_and_focuses_the_composer() {
        let mut app = app();
        app.on_event(key(KeyCode::Down));
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(&commands[..], [Command::Open(id)] if id == "!c"));
        assert_eq!(
            app.state.open_room.as_ref().map(RoomKey::as_str),
            Some("!c")
        );
        assert_eq!(app.focus, Focus::Composer);
    }

    #[test]
    fn filter_narrows_the_sidebar_and_enter_opens_the_match() {
        let mut app = app();
        app.on_event(ctrl('k'));
        type_text(&mut app, "amy");
        assert_eq!(
            app.sidebar_rows(),
            [
                SidebarRow::Header {
                    title: "PEOPLE".into()
                },
                SidebarRow::Room { index: 1 }
            ]
        );
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(&commands[..], [Command::Open(id)] if id == "!b"));
        assert!(app.filter.is_empty());
    }

    #[test]
    fn text_pasted_while_filtering_goes_into_the_filter() {
        let mut app = app();
        app.on_event(ctrl('k'));
        app.on_event(Event::Paste("am\ny".into()));
        assert_eq!(app.filter.text(), "am y");
        assert!(app.composer.is_empty());
        app.on_event(key(KeyCode::Backspace));
        app.on_event(key(KeyCode::Backspace));
        assert_eq!(
            app.sidebar_rows(),
            [
                SidebarRow::Header {
                    title: "PEOPLE".into()
                },
                SidebarRow::Room { index: 1 }
            ]
        );
        // Not filtering: a paste is for the message box.
        app.on_event(key(KeyCode::Esc));
        app.on_event(Event::Paste("hello".into()));
        assert_eq!(app.composer.text(), "hello");
    }

    #[test]
    fn typing_and_enter_sends_to_the_open_room() {
        let mut app = chat();
        type_text(&mut app, "hi there");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(
            &commands[..],
            [Command::Send { into, text, .. }] if into.room == "!a" && text == "hi there"
        ));
        assert!(app.composer.is_empty());
    }

    #[test]
    fn slash_commands_are_not_sent_as_messages() {
        let mut app = chat();
        type_text(&mut app, "/theme nord");
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert_eq!(app.themes.shown().name, "nord");
        assert!(app.state.config_dirty);
    }

    #[test]
    fn up_from_the_composer_selects_the_newest_message_and_r_replies() {
        let mut app = chat();
        app.on_event(key(KeyCode::Up));
        assert_eq!(app.selected.as_deref(), Some("$3"));
        assert_eq!(app.focus, Focus::Timeline);
        app.on_event(key(KeyCode::Char('r')));
        assert_eq!(app.focus, Focus::Composer);
        assert!(matches!(
            &app.compose,
            Compose::Reply { event_id, label } if event_id == "$3" && label == "Amy: last"
        ));
        type_text(&mut app, "ok");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(
            &commands[..],
            [Command::Reply { event_id, text, .. }] if event_id == "$3" && text == "ok"
        ));
        assert_eq!(app.compose, Compose::Message);
    }

    #[test]
    fn editing_prefills_the_composer_and_escape_cancels_it() {
        let mut app = chat();
        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Up)); // "$2", our own message
        app.on_event(key(KeyCode::Char('e')));
        assert_eq!(app.composer.text(), "mine");
        app.on_event(key(KeyCode::Esc));
        assert!(app.composer.is_empty());
        assert_eq!(app.compose, Compose::Message);

        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Char('e')));
        type_text(&mut app, "!");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(
            &commands[..],
            [Command::Edit { event_id, text, .. }] if event_id == "$2" && text == "mine!"
        ));
    }

    #[test]
    fn an_emote_edited_stays_an_emote_and_a_message_that_looks_like_one_a_message() {
        let mut app = app();
        app.on_event(key(KeyCode::Enter));
        let mut emote = message("$1", "waves", true);
        emote.kind = ItemKind::Emote;
        app.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![emote, message("$2", "/me is cool", true)],
        });

        // The box holds each as it would be typed to go out as it was.
        app.select("$1".into());
        let mut commands = Vec::new();
        app.on_bar(BarAction::Edit, &mut commands);
        assert_eq!(app.composer.text(), "/me waves");
        type_text(&mut app, " twice");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(
                &commands[..],
                [Command::Edit { event_id, text, emote: true, .. }]
                    if event_id == "$1" && text == "waves twice"
            ),
            "{commands:?}"
        );

        app.select("$2".into());
        let mut commands = Vec::new();
        app.on_bar(BarAction::Edit, &mut commands);
        assert_eq!(app.composer.text(), "//me is cool");
        type_text(&mut app, "!");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(
                &commands[..],
                [Command::Edit { event_id, text, emote: false, .. }]
                    if event_id == "$2" && text == "/me is cool!"
            ),
            "{commands:?}"
        );
    }

    #[test]
    fn a_message_being_edited_is_offered_no_command_and_never_sends_a_secret() {
        let mut app = chat();
        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Up)); // "$2", our own message
        app.on_event(key(KeyCode::Char('e')));
        app.composer.set("");
        type_text(&mut app, "/se");
        assert!(app.command_matches().is_empty());
        app.composer.set("");
        type_text(&mut app, "/file /");
        assert!(app.path_matches().is_empty());
        // Any other line is the message's text, as typed.
        app.composer.set("");
        type_text(&mut app, "/settings");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Edit { text, .. }] if text == "/settings"),
            "{commands:?}"
        );
        // A recovery key is the command it is, never the message's text.
        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Char('e')));
        app.composer.set("");
        type_text(&mut app, "/recover EsTc 1234");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Recover(key)] if key == "EsTc 1234"),
            "{commands:?}"
        );
        // Out of the edit the popup offers them again.
        app.on_event(key(KeyCode::Esc));
        assert_eq!(app.compose, Compose::Message);
        app.composer.set("");
        type_text(&mut app, "/se");
        assert!(!app.command_matches().is_empty());
    }

    #[test]
    fn other_peoples_messages_cannot_be_edited_or_deleted() {
        let mut app = chat();
        app.on_event(key(KeyCode::Up)); // "$3", not ours
        assert!(app.on_event(key(KeyCode::Char('e'))).is_empty());
        assert_eq!(app.compose, Compose::Message);
        app.on_event(key(KeyCode::Char('d')));
        assert_eq!(app.bar, Bar::Actions);
    }

    #[test]
    fn delete_asks_before_sending() {
        let mut app = chat();
        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Up));
        assert!(app.on_event(key(KeyCode::Char('d'))).is_empty());
        assert_eq!(app.bar, Bar::ConfirmDelete);
        // Escape backs out without deleting.
        assert!(app.on_event(key(KeyCode::Esc)).is_empty());
        assert_eq!(app.bar, Bar::Actions);
        app.on_event(key(KeyCode::Char('d')));
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(&commands[..], [Command::Delete { event_id }] if event_id == "$2"));
        assert!(app.selected.is_none());
    }

    #[test]
    fn reacting_picks_an_emoji_by_number() {
        let mut app = chat();
        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Char('a')));
        assert_eq!(app.bar, Bar::Emoji);
        let commands = app.on_event(key(KeyCode::Char('2')));
        assert!(matches!(
            &commands[..],
            [Command::React { event_id, key }] if event_id == "$3" && key == "❤️"
        ));
    }

    #[test]
    fn poll_command_creates_a_poll() {
        let mut app = chat();
        type_text(&mut app, "/poll Lunch? | Pizza | Sushi --multi");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(
            &commands[..],
            [Command::CreatePoll { question, answers, multiple: true, hidden: false, .. }]
                if question == "Lunch?" && answers == &["Pizza".to_owned(), "Sushi".to_owned()]
        ));
    }

    #[test]
    fn incomplete_poll_command_keeps_the_text_and_explains() {
        let mut app = chat();
        type_text(&mut app, "/poll Lunch? | Pizza");
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert_eq!(app.composer.text(), "/poll Lunch? | Pizza");
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|notice| notice.starts_with("Usage"))
        );
    }

    #[test]
    fn ending_a_poll_needs_confirmation() {
        let mut app = chat();
        app.on_hit(HitAction::AskEndPoll("$2".into()), &mut Vec::new());
        assert_eq!(app.bar, Bar::ConfirmEndPoll);
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::EndPoll { poll_event_id, .. }] if poll_event_id == "$2")
        );
    }

    #[test]
    fn clicking_a_room_region_opens_it() {
        let mut app = app();
        app.hits.push(Hit {
            rect: Rect::new(1, 4, 20, 1),
            action: HitAction::OpenRoom("!b".into()),
        });
        let commands = app.on_event(mouse(MouseEventKind::Down(MouseButton::Left), 5, 4));
        assert!(matches!(&commands[..], [Command::Open(id)] if id == "!b"));
    }

    #[test]
    fn wheel_scrolls_the_timeline_and_asks_for_older_messages_at_the_top() {
        let mut app = app();
        app.state.open_room = Some("!a".into());
        app.timeline_area = Rect::new(30, 0, 50, 20);
        app.viewport.laid_out(24, 20, "$1", None);
        assert!(
            app.on_event(mouse(MouseEventKind::ScrollUp, 40, 5))
                .is_empty()
        );
        assert_eq!(app.viewport.scroll(), 3);
        let commands = app.on_event(mouse(MouseEventKind::ScrollUp, 40, 5));
        assert_eq!(app.viewport.scroll(), 4);
        assert!(matches!(&commands[..], [Command::Paginate]));
        app.on_event(mouse(MouseEventKind::ScrollDown, 40, 5));
        assert_eq!(app.viewport.scroll(), 1);
    }

    #[test]
    fn ctrl_end_goes_to_the_newest_message_from_the_message_box() {
        let mut app = app();
        app.state.open_room = Some("!a".into());
        app.focus = Focus::Composer;
        app.composer.set("half a line");
        app.viewport.laid_out(60, 20, "$1", None);
        app.on_event(Event::Key(KeyEvent::from(KeyCode::PageUp)));
        assert!(!app.viewport.at_bottom());
        app.on_event(Event::Key(KeyEvent::new(
            KeyCode::End,
            KeyModifiers::CONTROL,
        )));
        assert!(app.viewport.at_bottom());
        // The key is not the text field's.
        assert_eq!(app.composer.text(), "half a line");
    }

    #[test]
    fn new_unread_messages_are_reported_once_startup_has_settled() {
        let mut app = app();
        // Told at once, not waiting for the message's words.
        app.state.prefs.notification_text = false;
        let mut rooms = app.state.rooms.clone();
        rooms[2].unread = 2;
        // Still warming up: counters filling in are not news.
        app.tell(Update::Rooms(rooms.clone()));
        assert!(app.take_notifications().is_empty());

        app.state.started = std::time::Instant::now() - std::time::Duration::from_secs(60);
        rooms[2].unread = 3;
        rooms[1].unread = 1;
        app.tell(Update::Rooms(rooms.clone()));
        assert_eq!(app.take_notifications(), ["Amy Winter", "Dev Chat"]);
        // Same counts again: nothing new.
        app.tell(Update::Rooms(rooms.clone()));
        assert!(app.take_notifications().is_empty());

        // The room on screen in a focused terminal does not notify.
        app.state.open_room = Some("!c".into());
        rooms[2].unread = 4;
        app.tell(Update::Rooms(rooms.clone()));
        assert!(app.take_notifications().is_empty());
        // ...but it does once the terminal lost focus.
        app.on_event(Event::FocusLost);
        rooms[2].unread = 5;
        app.tell(Update::Rooms(rooms));
        assert_eq!(app.take_notifications(), ["Dev Chat"]);
    }

    fn poll(max: u64, voted: &[&str]) -> Poll {
        Poll {
            max_selections: max,
            answers: ["a", "b", "c"]
                .iter()
                .map(|id| PollAnswer {
                    id: (*id).into(),
                    self_voted: voted.contains(id),
                    ..PollAnswer::default()
                })
                .collect(),
            ..Poll::default()
        }
    }

    fn with_members(mut app: App) -> App {
        app.tell(Update::Members {
            room: "!a".into(),
            members: vec![
                Member {
                    user_id: "@amy:x".into(),
                    name: "Amy Winter".into(),
                },
                Member {
                    user_id: "@ben:x".into(),
                    name: "Ben Okafor".into(),
                },
                Member {
                    user_id: "@amanda:x".into(),
                    name: "Zed (amanda)".into(),
                },
                Member {
                    user_id: "@me:x".into(),
                    name: "Me".into(),
                },
            ],
        });
        app
    }

    #[test]
    fn typing_at_sign_suggests_members_and_tab_completes() {
        let mut app = with_members(chat());
        type_text(&mut app, "hi @am");
        let names: Vec<String> = app.mention_matches().into_iter().map(|m| m.name).collect();
        // Display name and user id both match; never ourselves.
        assert_eq!(names, ["Amy Winter", "Zed (amanda)"]);

        app.on_event(key(KeyCode::Tab));
        assert_eq!(app.composer.text(), "hi @Amy Winter ");
        assert_eq!(
            app.focus,
            Focus::Composer,
            "Tab must complete, not switch panes"
        );
        assert!(app.mention_matches().is_empty());

        type_text(&mut app, "lunch?");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(
            &commands[..],
            [Command::Send { text, mentions, .. }]
                if text == "hi @Amy Winter lunch?" && mentions.len() == 1 && mentions[0].user_id == "@amy:x"
        ));
    }

    #[test]
    fn mention_popup_can_be_navigated_and_dismissed() {
        let mut app = with_members(chat());
        type_text(&mut app, "@");
        assert_eq!(app.mention_matches().len(), 3);
        app.on_event(key(KeyCode::Down));
        app.on_event(key(KeyCode::Enter));
        assert_eq!(app.composer.text(), "@Ben Okafor ");

        type_text(&mut app, "@z");
        app.on_event(key(KeyCode::Esc));
        assert!(app.mention_matches().is_empty());
        assert_eq!(app.focus, Focus::Composer, "Esc only closes the popup");
        // Enter now sends instead of completing.
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(&commands[..], [Command::Send { mentions, .. }] if mentions.len() == 1));
    }

    #[test]
    fn email_addresses_do_not_open_the_mention_popup() {
        let mut app = with_members(chat());
        type_text(&mut app, "mail me at amy@am");
        assert!(app.mention_matches().is_empty());
    }

    #[test]
    fn a_mention_removed_while_editing_is_dropped() {
        let mut app = with_members(chat());
        type_text(&mut app, "@be");
        app.on_event(key(KeyCode::Tab));
        app.on_event(ctrl('u'));
        type_text(&mut app, "plain");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(&commands[..], [Command::Send { mentions, .. }] if mentions.is_empty()));
    }

    #[test]
    fn copy_puts_the_message_text_on_the_clipboard() {
        let mut app = chat();
        app.on_event(key(KeyCode::Up));
        assert!(app.on_event(key(KeyCode::Char('c'))).is_empty());
        assert_eq!(app.take_clipboard().as_deref(), Some("last"));
        assert!(app.take_clipboard().is_none());
        assert!(app.selected.is_none());

        let poll_item = Item {
            kind: ItemKind::Poll(Poll {
                question: "Lunch?".into(),
                answers: vec![
                    PollAnswer {
                        text: "Pizza".into(),
                        ..PollAnswer::default()
                    },
                    PollAnswer {
                        text: "Sushi".into(),
                        ..PollAnswer::default()
                    },
                ],
                ..Poll::default()
            }),
            ..Item::default()
        };
        assert_eq!(
            crate::message::copy_text(&poll_item),
            "Lunch?\n- Pizza\n- Sushi"
        );
    }

    #[test]
    fn votes_and_ending_use_the_format_of_the_poll() {
        let mut app = chat();
        let mut standard = poll(1, &[]);
        standard.format = PollFormat::Mixed;
        app.state.items[0].kind = ItemKind::Poll(standard);
        let mut commands = Vec::new();
        app.on_hit(
            HitAction::Vote {
                poll_event_id: "$1".into(),
                answer_id: "b".into(),
            },
            &mut commands,
        );
        assert!(matches!(
            &commands[..],
            [Command::Vote {
                format: PollFormat::Mixed,
                ..
            }]
        ));

        app.on_hit(HitAction::AskEndPoll("$1".into()), &mut Vec::new());
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(
            &commands[..],
            [Command::EndPoll {
                format: PollFormat::Mixed,
                ..
            }]
        ));
    }

    #[test]
    fn a_file_named_with_a_bar_is_not_cut_into_a_caption() {
        let files = ["a | b.png", "x.png"];
        let is_file = |path: &str| files.contains(&path);
        assert_eq!(file_and_caption("x.png", is_file), ("x.png", ""));
        assert_eq!(
            file_and_caption("x.png | what it shows", is_file),
            ("x.png", "what it shows")
        );
        assert_eq!(file_and_caption("a | b.png", is_file), ("a | b.png", ""));
        assert_eq!(
            file_and_caption("a | b.png | a | caption", is_file),
            ("a | b.png", "a | caption")
        );
        // No such file: the first bar, as typed, and the backend says so.
        assert_eq!(
            file_and_caption("no.png | c | d", is_file),
            ("no.png", "c | d")
        );
    }

    #[test]
    fn file_paths_are_suggested_and_completed() {
        let dir = std::env::temp_dir().join(format!("mothrix-paths-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Pictures")).expect("temp dir");
        std::fs::write(dir.join("plan.txt"), "x").expect("file");
        std::fs::write(dir.join("photo.png"), "x").expect("file");
        std::fs::write(dir.join(".hidden"), "x").expect("file");
        let base = dir.to_string_lossy().into_owned();

        let mut app = chat();
        type_text(&mut app, &format!("/file {base}/"));
        let names: Vec<String> = app
            .path_matches()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        // Folders first, hidden files left out.
        assert_eq!(names, ["Pictures/", "photo.png", "plan.txt"]);
        assert_eq!(app.popup().title, " files · Tab ");

        type_text(&mut app, "pl");
        app.on_event(key(KeyCode::Tab));
        assert_eq!(app.composer.text(), format!("/file {base}/plan.txt"));
        // The path is complete: no popup, and Enter sends.
        assert!(app.path_matches().is_empty());
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::SendFile { path, .. }] if *path == format!("{base}/plan.txt"))
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_button_starts_in_the_home_folder_and_paste_sends_the_clipboard() {
        let mut app = chat();
        app.on_hit(HitAction::FileTemplate, &mut Vec::new());
        assert_eq!(app.composer.text(), "/file ~/");
        assert_eq!(app.focus, Focus::Composer);

        app.composer.clear();
        type_text(&mut app, "/paste");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::PasteImage { into }] if *into == Conversation::new(RoomKey::from("!a"), None))
        );
    }

    #[test]
    fn an_empty_paste_reads_the_clipboard_for_a_picture() {
        // The terminal pasted nothing (only a picture on the clipboard):
        // mothrix reads it as Ctrl+V does.
        let mut app = chat();
        let commands = app.on_event(Event::Paste(String::new()));
        assert!(matches!(&commands[..], [Command::ClipboardPaste]));
        // Text pasted goes in as it is, without asking the clipboard.
        let commands = app.on_event(Event::Paste("hello".into()));
        assert!(commands.is_empty());
        assert_eq!(app.composer.text(), "hello");
    }

    #[test]
    fn a_template_button_leaves_what_is_in_the_message_box() {
        for button in [HitAction::PollTemplate, HitAction::FileTemplate] {
            // An unsent message stays.
            let mut app = chat();
            type_text(&mut app, "half a thought");
            app.on_hit(button.clone(), &mut Vec::new());
            assert_eq!(app.composer.text(), "half a thought", "{button:?}");
            assert_eq!(
                app.notice.as_deref(),
                Some("The message box is not empty: send or clear it first.")
            );

            // An edit stays an edit of that message, even with its text
            // taken out: Enter must not send a template as its new text.
            let mut app = chat();
            app.select("$2".into());
            app.on_bar(BarAction::Edit, &mut Vec::new());
            for emptied in [false, true] {
                if emptied {
                    app.composer.clear();
                }
                app.notice = None;
                app.on_hit(button.clone(), &mut Vec::new());
                let expected = if emptied { "" } else { "mine" };
                assert_eq!(app.composer.text(), expected, "{button:?}");
                assert!(
                    app.notice
                        .as_deref()
                        .is_some_and(|notice| notice.starts_with("You are editing a message")),
                    "{:?}",
                    app.notice
                );
            }
            let commands = app.on_event(key(KeyCode::Enter));
            assert!(
                !commands
                    .iter()
                    .any(|command| matches!(command, Command::Edit { .. })),
                "{commands:?}"
            );

            // An answer not yet begun takes it, as it takes a typed command.
            let mut app = chat();
            app.select("$1".into());
            app.on_bar(BarAction::Reply, &mut Vec::new());
            app.on_hit(button.clone(), &mut Vec::new());
            assert!(app.composer.text().starts_with('/'), "{button:?}");
        }
    }

    #[test]
    fn a_pasted_picture_or_dropped_file_is_no_command_line_in_an_edit() {
        let mut app = chat();
        app.select("$2".into());
        app.on_bar(BarAction::Edit, &mut Vec::new());
        app.composer.clear();
        app.tell(Update::PastedImage("/tmp/p.png".into()));
        assert_eq!(app.composer.text(), "");
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|notice| notice.starts_with("Send the edit")),
            "{:?}",
            app.notice
        );
        // A dropped file's path is text there, as any paste.
        let file = std::env::temp_dir().join(format!("mothrix-dropped-{}.txt", std::process::id()));
        std::fs::write(&file, "x").unwrap();
        let dropped = file.to_string_lossy().into_owned();
        assert_eq!(dropped_file(&dropped), Some(dropped.clone()));
        app.on_event(Event::Paste(dropped.clone()));
        std::fs::remove_file(&file).ok();
        assert_eq!(app.composer.text(), dropped);
        assert!(matches!(app.compose, Compose::Edit { .. }));
    }

    #[test]
    fn a_file_can_be_sent_with_a_caption() {
        let mut app = chat();
        type_text(&mut app, "/file ~/cat.png | our new cat");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::SendFile { path, caption: Some(caption), .. }]
                if path == "~/cat.png" && caption == "our new cat"),
            "{commands:?}"
        );
    }

    #[test]
    fn file_and_verify_commands() {
        let mut app = chat();
        type_text(&mut app, "/file ~/notes.txt");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(&commands[..], [Command::SendFile { path, .. }] if path == "~/notes.txt"));
        type_text(&mut app, "/verify");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(&commands[..], [Command::VerifyStart]));
    }

    #[test]
    fn dropping_a_file_prepares_sending_it() {
        let dir = std::env::temp_dir().join(format!("mothrix-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let file = dir.join("my report.txt");
        std::fs::write(&file, "x").expect("temp file");
        let path = file.to_string_lossy().into_owned();

        assert_eq!(dropped_file(&format!("'{path}'")), Some(path.clone()));
        assert_eq!(dropped_file(&path.replace(' ', "\\ ")), Some(path.clone()));
        assert_eq!(
            dropped_file(&format!("file://{}", path.replace(' ', "%20"))),
            Some(path.clone())
        );
        assert_eq!(dropped_file("just some pasted words"), None);
        assert_eq!(dropped_file("/definitely/not/there.txt"), None);

        let mut app = chat();
        app.on_event(Event::Paste(format!("'{path}'")));
        assert_eq!(app.composer.text(), format!("/file {path}"));
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(&commands[..], [Command::SendFile { path: sent, .. }] if *sent == path));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_dialog_that_comes_by_itself_takes_no_key_at_first() {
        let mut app = chat();
        app.key_guard = std::time::Duration::from_secs(3600);
        type_text(&mut app, "see you at");
        app.tell(Update::Verify(Some(VerifyState::Incoming {
            device: "Phone".into(),
        })));
        // The Enter meant to send the message accepts nothing.
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        app.tell(Update::RecoveryKey("EsTc 1234".into()));
        app.on_event(key(KeyCode::Enter));
        assert!(app.overlays.is_open::<RecoveryKey>());
        // Later it does.
        app.settles = None;
        app.on_event(key(KeyCode::Enter));
        assert!(!app.overlays.is_open::<RecoveryKey>());
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(
            &commands[..],
            [Command::Verify(VerifyInput::Accept)]
        ));
    }

    #[test]
    fn keys_that_keep_coming_keep_such_a_dialog_from_taking_one() {
        let mut app = chat();
        let hour = std::time::Duration::from_secs(3600);
        app.key_guard = 2 * hour;
        app.tell(Update::Verify(Some(VerifyState::Incoming {
            device: "Phone".into(),
        })));
        // Nearly over, and the user is still writing their sentence:
        let nearly = std::time::Instant::now() + std::time::Duration::from_secs(5);
        app.settles = Some(nearly);
        assert!(app.on_event(key(KeyCode::Char('x'))).is_empty());
        // the wait starts anew.
        assert!(app.settles.is_some_and(|until| until > nearly + hour));
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert!(app.overlays.is_open::<VerifyState>());
    }

    #[test]
    fn what_is_not_a_command_stays_and_two_slashes_start_a_message() {
        let mut app = chat();
        type_text(&mut app, "/usr/bin/foo is broken");
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert_eq!(app.composer.text(), "/usr/bin/foo is broken");
        app.composer.set("//usr/bin/foo is broken");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Send { text, emote: false, .. }] if text == "/usr/bin/foo is broken"),
            "{commands:?}"
        );
        // "/me" says what one does; "//me" is a message that begins so.
        for (typed, sent, emote) in [
            ("/me waves", "waves", true),
            ("//me waves", "/me waves", false),
        ] {
            app.composer.set(typed);
            let commands = app.on_event(key(KeyCode::Enter));
            assert!(
                matches!(&commands[..], [Command::Send { text, emote: e, .. }] if text == sent && *e == emote),
                "{typed}: {commands:?}"
            );
        }
        // The identity reset wants its password, not just Enter again.
        app.composer.set("/reset-identity");
        app.on_event(key(KeyCode::Enter));
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert!(app.overlays.is_open::<ResetPrompt>());
    }

    #[test]
    fn editing_an_earlier_message_keeps_what_was_being_written() {
        let mut app = chat();
        type_text(&mut app, "half a thought");
        app.select("$2".into());
        let mut commands = Vec::new();
        app.on_bar(BarAction::Edit, &mut commands);
        assert_eq!(app.composer.text(), "mine");
        app.composer.set("/mine, corrected");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Edit { text, .. }] if text == "/mine, corrected"),
            "an edit is text, whatever it starts with: {commands:?}"
        );
        assert_eq!(app.composer.text(), "half a thought");
        // Given up: back as well.
        app.select("$2".into());
        app.on_bar(BarAction::Edit, &mut Vec::new());
        app.on_event(key(KeyCode::Esc));
        assert_eq!(app.composer.text(), "half a thought");
    }

    #[test]
    fn an_edited_or_returned_message_mentions_whom_it_did() {
        let mut app = chat();
        let amy = Member {
            user_id: "@amy:x".into(),
            name: "Amy".into(),
        };
        let item = app
            .state
            .items
            .iter_mut()
            .find(|item| item.event_id == "$2")
            .unwrap();
        item.body = "Amy, come".into();
        item.mentions = vec![(amy.clone(), 0)];
        app.select("$2".into());
        app.on_bar(BarAction::Edit, &mut Vec::new());
        assert_eq!(app.composer.text(), "@Amy, come");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Edit { text, mentions, .. }]
                if text == "@Amy, come" && *mentions == [amy.clone()]),
            "{commands:?}"
        );
        // Not sent: back in the box, and sent again it still does.
        app.tell(Update::NotSent {
            into: Conversation::new("!a".into(), None),
            text: "@Amy, come".into(),
            mentions: vec![amy.clone()],
            why: "Not sent.".into(),
        });
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            commands.iter().any(|command| matches!(command,
                Command::Send { mentions, .. } if *mentions == [amy.clone()])),
            "{commands:?}"
        );
    }

    #[test]
    fn editing_an_earlier_message_keeps_the_draft_s_mentions_and_what_it_answers() {
        let mut app = chat();
        let amy = Member {
            user_id: "@amy:x".into(),
            name: "Amy".into(),
        };
        app.select("$1".into());
        app.on_bar(BarAction::Reply, &mut Vec::new());
        type_text(&mut app, "yes @Amy ");
        app.composer_mentions.push(amy.clone());
        app.select("$2".into());
        app.on_bar(BarAction::Edit, &mut Vec::new());
        // The state is saved while the edit goes on (any time): the
        // draft is what was set aside, and it stays set aside.
        let (_, drafts) = app.session_state();
        assert_eq!(drafts.get(&RoomKey::from("!a"), None), Some("yes @Amy "));
        let (_, drafts) = app.session_state();
        assert_eq!(drafts.get(&RoomKey::from("!a"), None), Some("yes @Amy "));
        app.composer.set("mine, corrected");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Edit { mentions, .. }] if mentions.is_empty()),
            "{commands:?}"
        );
        // Back in the reply, with its mention.
        assert_eq!(app.composer.text(), "yes @Amy ");
        assert!(matches!(&app.compose, Compose::Reply { event_id, .. } if event_id == "$1"));
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Reply { event_id, mentions, .. }]
                if event_id == "$1" && *mentions == [amy.clone()]),
            "{commands:?}"
        );

        // An edit given up, and one ended by going to another room.
        app.select("$1".into());
        app.on_bar(BarAction::Reply, &mut Vec::new());
        type_text(&mut app, "no");
        app.select("$2".into());
        app.on_bar(BarAction::Edit, &mut Vec::new());
        app.on_event(key(KeyCode::Esc));
        assert_eq!(app.composer.text(), "no");
        assert!(matches!(app.compose, Compose::Reply { .. }));
        app.select("$2".into());
        app.on_bar(BarAction::Edit, &mut Vec::new());
        app.open("!b".into(), &mut Vec::new());
        assert_eq!(app.composer.text(), "");
        app.open("!a".into(), &mut Vec::new());
        assert_eq!(app.composer.text(), "no");
        assert!(matches!(app.compose, Compose::Reply { .. }));
    }

    #[test]
    fn a_reply_begun_during_an_edit_ends_the_edit_and_leaves_nothing_set_aside() {
        let mut app = chat();
        type_text(&mut app, "half a sentence");
        app.select("$2".into());
        app.on_bar(BarAction::Edit, &mut Vec::new());
        assert_eq!(app.composer.text(), "mine");
        // Now a reply to another message: the edit is given up, the
        // sentence is back and becomes the reply.
        app.select("$1".into());
        app.on_bar(BarAction::Reply, &mut Vec::new());
        assert_eq!(app.composer.text(), "half a sentence");
        assert!(matches!(app.compose, Compose::Reply { .. }));
        assert!(app.set_aside.is_none());
        // Sent; a later edit with an empty box brings nothing back.
        app.on_event(key(KeyCode::Enter));
        assert!(app.composer.is_empty());
        app.select("$2".into());
        app.on_bar(BarAction::Edit, &mut Vec::new());
        app.on_event(key(KeyCode::Esc));
        assert_eq!(app.composer.text(), "");

        // Starting an edit always says anew what waits: here nothing.
        let mut app = chat();
        app.set_aside = Some(SetAside {
            text: "from long ago".into(),
            mentions: Vec::new(),
            answering: None,
        });
        app.select("$2".into());
        app.on_bar(BarAction::Edit, &mut Vec::new());
        app.on_event(key(KeyCode::Esc));
        assert_eq!(app.composer.text(), "");
    }

    #[test]
    fn a_reply_set_aside_for_an_edit_is_not_taken_into_another_conversation() {
        let mut app = chat();
        app.select("$1".into());
        app.on_bar(BarAction::Reply, &mut Vec::new());
        type_text(&mut app, "an answer");
        app.select("$2".into());
        app.on_bar(BarAction::Edit, &mut Vec::new());
        // Into a thread while editing: the edit is given up, and what was
        // set aside for it stays the room's draft, not the thread's.
        app.enter_thread("$3".into(), &mut Vec::new());
        assert_eq!(app.composer.text(), "");
        assert_eq!(app.compose, Compose::Message);
        assert!(app.set_aside.is_none());
        // Back in the room it is there again, still the reply it was.
        app.leave_thread(&mut Vec::new());
        assert_eq!(app.composer.text(), "an answer");
        assert!(matches!(app.compose, Compose::Reply { .. }));
    }

    #[test]
    fn a_thread_keeps_its_own_draft_and_the_room_its_own() {
        let mut app = chat();
        type_text(&mut app, "to the room");
        app.enter_thread("$1".into(), &mut Vec::new());
        assert_eq!(app.composer.text(), "");
        type_text(&mut app, "to the thread");
        app.leave_thread(&mut Vec::new());
        assert_eq!(app.composer.text(), "to the room");
        // The thread's draft comes back when it is opened again, also
        // after another room and in the next start.
        app.open("!b".into(), &mut Vec::new());
        app.open("!a".into(), &mut Vec::new());
        assert_eq!(app.composer.text(), "to the room");
        app.enter_thread("$1".into(), &mut Vec::new());
        assert_eq!(app.composer.text(), "to the thread");
        let (_, drafts) = app.session_state();
        assert_eq!(
            drafts.get(&RoomKey::from("!a"), Some("$1")),
            Some("to the thread")
        );
        assert_eq!(drafts.get(&RoomKey::from("!a"), None), Some("to the room"));
        let mut next = app_with_draft();
        next.restore_session(None, drafts);
        next.open("!a".into(), &mut Vec::new());
        next.enter_thread("$1".into(), &mut Vec::new());
        assert_eq!(next.composer.text(), "to the thread");
        // A recovery key is no draft, in a thread either.
        next.composer.set("/recover EsTc");
        let (_, drafts) = next.session_state();
        assert_eq!(drafts.get(&RoomKey::from("!a"), Some("$1")), None);

        // A thread that does not open: the room's draft is back, with
        // what was typed for the thread after it.
        let mut app = chat();
        type_text(&mut app, "to the room");
        app.enter_thread("$1".into(), &mut Vec::new());
        type_text(&mut app, "for the thread");
        app.tell(Update::ThreadFailed {
            room: "!a".into(),
            root: "$1".into(),
        });
        assert_eq!(app.composer.text(), "to the room\nfor the thread");
        let (_, drafts) = app.session_state();
        assert_eq!(drafts.get(&RoomKey::from("!a"), Some("$1")), None);
    }

    #[test]
    fn what_is_written_names_its_conversation_and_a_refused_message_comes_back() {
        let mut app = chat();
        app.enter_thread("$1".into(), &mut Vec::new());
        // Everything that writes into the thread says so.
        for typed in [
            "/file /tmp/a.png",
            "/paste",
            "/poll Lunch? | Yes | No",
            "hello",
        ] {
            app.composer.set(typed);
            let commands = app.on_event(key(KeyCode::Enter));
            let named = match &commands[..] {
                [Command::SendFile { into, .. }, ..]
                | [Command::PasteImage { into }, ..]
                | [Command::CreatePoll { into, .. }, ..]
                | [Command::Send { into, .. }, ..] => {
                    *into == Conversation::new(RoomKey::from("!a"), Some("$1".into()))
                }
                _ => false,
            };
            assert!(named, "{typed}: {commands:?}");
        }
        // The thread did not open: the room is shown again, and the
        // account refuses what was written for the thread. The text is
        // back in the box.
        app.tell(Update::ThreadFailed {
            room: "!a".into(),
            root: "$1".into(),
        });
        let refused = || Update::NotSent {
            into: Conversation::new("!a".into(), Some("$1".into())),
            text: "hello".into(),
            mentions: Vec::new(),
            why: mothrix_core::matrix::NO_LONGER_OPEN.into(),
        };
        app.tell(refused());
        assert_eq!(app.composer.text(), "hello");
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|n| n.contains("Not sent"))
        );
        // Refused by the send queue: why is said with it.
        app.composer.clear();
        app.tell(Update::NotSent {
            into: Conversation::new("!a".into(), Some("$1".into())),
            text: "hello".into(),
            mentions: Vec::new(),
            why: "Not sent: could not send the message: the room is not joined.".into(),
        });
        assert_eq!(app.composer.text(), "hello");
        assert_eq!(
            app.notice.as_deref(),
            Some(
                "Not sent: could not send the message: the room is not joined. \
                 Your text is back in the message box."
            )
        );
        // With other text there by now, it is shown at least.
        app.composer.set("something else");
        app.tell(refused());
        assert_eq!(app.composer.text(), "something else");
        assert!(app.notice.as_deref().is_some_and(|n| n.contains("hello")));
        // Another room is shown meanwhile: it is that room's draft.
        app.composer.clear();
        app.open("!b".into(), &mut Vec::new());
        app.tell(refused());
        assert_eq!(app.composer.text(), "");
        assert_eq!(
            app.state.drafts.get(&RoomKey::from("!a"), None),
            Some("hello")
        );
    }

    /// Issue 5 on GitHub: the refusal named the thread, and the terminal
    /// looked at the room alone.
    #[test]
    fn a_refused_message_is_not_put_into_another_threads_box() {
        let mut app = app();
        app.open("!a".into(), &mut Vec::new());
        // Another thread of the room is open by now, nothing written.
        app.enter_thread("$2".into(), &mut Vec::new());
        app.focus = Focus::Composer;
        let refused = || Update::NotSent {
            into: Conversation::new("!a".into(), Some("$1".into())),
            text: "for thread one".into(),
            mentions: Vec::new(),
            why: mothrix_core::matrix::NO_LONGER_OPEN.into(),
        };
        app.tell(refused());
        assert_eq!(app.composer.text(), "");
        assert_eq!(
            app.state.drafts.get(&RoomKey::from("!a"), None),
            Some("for thread one")
        );
        assert_eq!(app.state.drafts.get(&RoomKey::from("!a"), Some("$2")), None);
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|n| n.contains("that room's draft"))
        );
        // The room has a draft already: said at least, nothing replaced.
        app.tell(Update::NotSent {
            into: Conversation::new("!a".into(), Some("$1".into())),
            text: "a second one".into(),
            mentions: Vec::new(),
            why: mothrix_core::matrix::NO_LONGER_OPEN.into(),
        });
        assert_eq!(app.composer.text(), "");
        assert_eq!(
            app.state.drafts.get(&RoomKey::from("!a"), None),
            Some("for thread one")
        );
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|n| n.contains("a second one"))
        );
        // What may not be kept as a draft is not said to be kept.
        app.open("!b".into(), &mut Vec::new());
        app.state.drafts.clear(&RoomKey::from("!a"), None);
        app.tell(Update::NotSent {
            into: Conversation::new("!a".into(), Some("$1".into())),
            text: "/recover EsTc".into(),
            mentions: Vec::new(),
            why: mothrix_core::matrix::NO_LONGER_OPEN.into(),
        });
        assert_eq!(app.state.drafts.get(&RoomKey::from("!a"), None), None);
        assert!(app.notice.as_deref().is_some_and(|n| !n.contains("draft")));
        app.open("!a".into(), &mut Vec::new());
        app.state
            .drafts
            .keep(&RoomKey::from("!a"), None, "for thread one");
        app.enter_thread("$2".into(), &mut Vec::new());
        // Its own thread shown: back into the box, as before.
        app.enter_thread("$1".into(), &mut Vec::new());
        assert_eq!(app.composer.text(), "");
        app.tell(refused());
        assert_eq!(app.composer.text(), "for thread one");
    }

    #[test]
    fn enter_without_a_room_keeps_what_was_typed() {
        let mut app = app();
        app.focus = Focus::Composer;
        for typed in [
            "a long message written too early",
            "//usr/bin is a path",
            "/poll Lunch? | Yes | No",
            "/file /tmp/picture.png | look",
            "/invite @amy:x",
        ] {
            app.composer.set(typed);
            assert!(app.on_event(key(KeyCode::Enter)).is_empty(), "{typed}");
            assert_eq!(app.composer.text(), typed);
            assert_eq!(app.notice.as_deref(), Some("Open a room first."));
        }
        // And it is there when a room is opened: that is what it stayed
        // for.
        app.composer.set("a long message written too early");
        app.on_event(key(KeyCode::Enter));
        app.open("!a".into(), &mut Vec::new());
        assert_eq!(app.composer.text(), "a long message written too early");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Send { text, .. }, ..] if text.starts_with("a long")),
            "{commands:?}"
        );
        // It stays that room's: another one opens with its own draft.
        type_text(&mut app, "for a");
        app.open("!b".into(), &mut Vec::new());
        assert_eq!(app.composer.text(), "");
        assert_eq!(
            app.state.drafts.get(&RoomKey::from("!a"), None),
            Some("for a")
        );

        // A room that has a draft keeps it, with what was typed after it.
        let mut app = app_with_draft();
        app.composer.set("written too early");
        app.open("!a".into(), &mut Vec::new());
        assert_eq!(app.composer.text(), "left here\nwritten too early");
    }

    #[test]
    fn a_command_typed_without_a_room_stays_a_command_beside_a_draft() {
        // It takes the box alone, and runs: the draft is back after it.
        let mut app = app_with_draft();
        app.composer.set("/invite @amy:x");
        app.open("!a".into(), &mut Vec::new());
        assert_eq!(app.composer.text(), "/invite @amy:x");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            commands.iter().any(|command| matches!(
                command,
                Command::Invite { user_id, .. } if user_id == "@amy:x"
            )),
            "{commands:?}"
        );
        assert_eq!(app.composer.text(), "left here");

        // Not run, the room left: the draft is kept as it was.
        let mut app = app_with_draft();
        app.composer.set("/invite @amy:x");
        app.open("!a".into(), &mut Vec::new());
        app.open("!b".into(), &mut Vec::new());
        assert_eq!(
            app.state.drafts.get(&RoomKey::from("!a"), None),
            Some("left here")
        );
        app.open("!a".into(), &mut Vec::new());
        assert_eq!(app.composer.text(), "left here");

        // Words written in the command's place are kept after it.
        let mut app = app_with_draft();
        app.composer.set("/invite @amy:x");
        app.open("!a".into(), &mut Vec::new());
        app.composer.set("and more");
        app.open("!b".into(), &mut Vec::new());
        assert_eq!(
            app.state.drafts.get(&RoomKey::from("!a"), None),
            Some("left here\nand more")
        );
    }

    /// `app()` with a draft "left here" in room `!a`, and no room open.
    fn app_with_draft() -> App {
        let mut app = app();
        app.focus = Focus::Composer;
        app.restore_session(None, drafts_of(&[("!a", "left here")]));
        app
    }

    /// Drafts as a file keeps them, by conversation key.
    fn drafts_of(kept: &[(&str, &str)]) -> crate::drafts::Drafts {
        kept.iter()
            .map(|(key, text)| (key.to_string(), text.to_string()))
            .collect::<std::collections::BTreeMap<_, _>>()
            .into()
    }

    #[test]
    fn what_is_no_command_is_answered_with_all_there_are() {
        let mut app = chat();
        type_text(&mut app, "/nonsense now");
        app.on_event(key(KeyCode::Enter));
        let notice = app.notice.clone().unwrap_or_default();
        for (name, _, _) in COMMANDS {
            assert!(notice.contains(&format!("/{name}")), "/{name}: {notice}");
        }
    }

    #[test]
    fn verification_dialog_takes_the_keys() {
        let mut app = chat();
        app.tell(Update::Verify(Some(VerifyState::Incoming {
            device: "Phone".into(),
        })));
        // Typing goes nowhere while the dialog is open.
        type_text(&mut app, "x");
        assert!(app.composer.is_empty());
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(
            &commands[..],
            [Command::Verify(VerifyInput::Accept)]
        ));

        app.tell(Update::Verify(Some(VerifyState::Emojis(vec![(
            "🐶".into(),
            "Dog".into(),
        )]))));
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(
            &commands[..],
            [Command::Verify(VerifyInput::Confirm)]
        ));
        app.tell(Update::Verify(Some(VerifyState::Emojis(vec![(
            "🐶".into(),
            "Dog".into(),
        )]))));
        let commands = app.on_event(key(KeyCode::Esc));
        assert!(matches!(
            &commands[..],
            [Command::Verify(VerifyInput::Cancel)]
        ));

        // A finished dialog closes on Enter.
        app.tell(Update::Verify(Some(VerifyState::Done)));
        app.on_event(key(KeyCode::Enter));
        assert!(!app.overlays.is_open::<VerifyState>());
    }

    #[test]
    fn poll_arguments_are_parsed_with_flags_anywhere() {
        assert_eq!(
            parse_poll("--hidden Where to? | Here | There  --multi"),
            Ok((
                "Where to?".to_owned(),
                vec!["Here".to_owned(), "There".to_owned()],
                true,
                true
            ))
        );
        assert!(parse_poll("Only a question").is_err());
        assert!(parse_poll("").is_err());
    }
}

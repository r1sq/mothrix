// SPDX-License-Identifier: MPL-2.0

//! The settings dialog: its rows, what each shows, and how it changes.
//!
//! A new setting is a new [`Setting`] variant, put into [`Setting::ALL`]
//! where it should show; the compiler then asks for its label, value and
//! change. Saving it is `config.rs`.

use super::*;

/// One row of the settings dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Theme,
    RoomOrder,
    Pictures,
    Notifications,
    NotificationText,
    SpellCheck,
    SpellLanguages,
    RoomEvents,
    MixedList,
    UnreadView,
    RoomListWidth,
    InfoPanelWidth,
    Keys,
    LongMessages,
    LanguageToolServer,
    LanguageToolLanguages,
    LanguageToolUser,
    LanguageToolKey,
    Accounts,
    Spaces,
    TypingNotices,
    ReadReceipts,
    LinkPreviews,
    Proxy,
    Updates,
}

const LONG_MESSAGE_LIMITS: [usize; 4] = [0, 8, 15, 30];

const IMAGE_MODES: [&str; 5] = ["auto", "kitty", "sixel", "blocks", "off"];

impl Setting {
    /// The rows in display order.
    pub const ALL: [Setting; 25] = [
        Self::Theme,
        Self::RoomOrder,
        Self::Pictures,
        Self::Notifications,
        Self::NotificationText,
        Self::SpellCheck,
        Self::SpellLanguages,
        Self::RoomEvents,
        Self::MixedList,
        Self::UnreadView,
        Self::RoomListWidth,
        Self::InfoPanelWidth,
        Self::Keys,
        Self::LongMessages,
        Self::LanguageToolServer,
        Self::LanguageToolLanguages,
        Self::LanguageToolUser,
        Self::LanguageToolKey,
        Self::Accounts,
        Self::Spaces,
        Self::TypingNotices,
        Self::ReadReceipts,
        Self::LinkPreviews,
        Self::Proxy,
        Self::Updates,
    ];

    /// The row at `index` in display order (the last for any beyond).
    pub fn at(index: usize) -> Self {
        Self::ALL[index.min(Self::ALL.len() - 1)]
    }

    /// Its position in display order.
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|setting| *setting == self)
            .unwrap_or(0)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Theme => "Theme",
            Self::RoomOrder => "Room order",
            Self::Pictures => "Pictures",
            Self::Notifications => "Notifications",
            Self::NotificationText => "Notifications show",
            Self::SpellCheck => "Spell check",
            Self::SpellLanguages => "Spelling languages",
            Self::RoomEvents => "Join and leave messages",
            Self::MixedList => "Rooms and people",
            Self::UnreadView => "Unread view",
            Self::RoomListWidth => "Room list width",
            Self::InfoPanelWidth => "Room info beside",
            Self::Keys => "Keys",
            Self::LongMessages => "Long messages",
            Self::LanguageToolServer => "LanguageTool server",
            Self::LanguageToolLanguages => "LanguageTool languages",
            Self::LanguageToolUser => "LanguageTool user",
            Self::LanguageToolKey => "LanguageTool API key",
            Self::Accounts => "Accounts",
            Self::Spaces => "Spaces",
            Self::TypingNotices => "Typing notices",
            Self::ReadReceipts => "Read receipts",
            Self::LinkPreviews => "Link previews",
            Self::Proxy => "Proxy",
            Self::Updates => "Updates",
        }
    }

    /// What to know before changing it, shown while the cursor is on it.
    pub fn note(self) -> Option<&'static str> {
        match self {
            Self::LanguageToolServer => {
                Some(" What you write is sent to this server to be checked. Empty: off.")
            }
            Self::LanguageToolLanguages => {
                Some(" Like: de, en. Other languages are then never assumed. Empty: any.")
            }
            Self::LanguageToolUser => {
                Some(" Only for the paid service (api.languagetoolplus.com): your e-mail.")
            }
            Self::LanguageToolKey => {
                Some(" Only for the paid service: the API key from your account.")
            }
            Self::Accounts => Some(" Add an account, give one a name of its own, or sign one out."),
            Self::Keys => Some(" Enter: give any key another, or none."),
            Self::SpellLanguages => {
                Some(" Enter: choose them, and get the dictionaries that are not installed.")
            }
            Self::Proxy => Some(
                " Only where there is no direct way out, like http://proxy:3128. From the next start.",
            ),
            Self::LinkPreviews => Some(
                " Your server fetches the pages, so it learns the links (also from encrypted rooms).",
            ),
            Self::Updates => {
                Some(" GitHub sees where you ask from. /update installs a new release.")
            }
            Self::RoomListWidth => {
                Some(" Also: drag its border, or Alt+Shift+← → in the room list.")
            }
            Self::InfoPanelWidth => Some(
                " Alt+I or a click on the room's name opens it. Drag its border, or Alt+Shift+← → in it.",
            ),
            Self::UnreadView => Some(
                " Enter: pinned rooms in it or not. Own sections: u in the sections dialog (G).",
            ),
            Self::ReadReceipts => {
                Some(" Enter: who read each message, only how many (for large rooms), or neither.")
            }
            Self::NotificationText => Some(
                " The message: who wrote and its first line, also over a shared screen. Or only the room.",
            ),
            Self::Theme
            | Self::RoomOrder
            | Self::Pictures
            | Self::Notifications
            | Self::SpellCheck
            | Self::RoomEvents
            | Self::MixedList
            | Self::LongMessages
            | Self::Spaces
            | Self::TypingNotices => None,
        }
    }
}

/// A width two columns wider (narrower, going back).
fn width_step(width: u16, forward: bool) -> u16 {
    if forward {
        width.saturating_add(2)
    } else {
        width.saturating_sub(2)
    }
}

fn on_off(value: bool) -> String {
    if value { "on" } else { "off" }.to_owned()
}

impl App {
    /// What the unread view lists besides what is unread.
    fn unread_view_setting(&self) -> String {
        let prefs = &self.state.prefs;
        let mut kept: Vec<&str> = Vec::new();
        if prefs.unread_pinned {
            kept.push("pinned");
        }
        // Own sections show in the mixed list only, and only those there.
        if prefs.mixed_list {
            kept.extend(
                self.state
                    .sections
                    .iter()
                    .map(|section| section.name.as_str())
                    .filter(|name| prefs.unread_sections.iter().any(|kept| kept == name)),
            );
        }
        if kept.is_empty() {
            "only unread chats".to_owned()
        } else {
            format!("also {}", kept.join(", "))
        }
    }
}

/// The next of `choices` after `current` (before it, going back), round.
fn step<T: PartialEq + Copy>(choices: &[T], current: T, forward: bool) -> T {
    let count = choices.len();
    let at = choices
        .iter()
        .position(|choice| *choice == current)
        .unwrap_or(0);
    choices[if forward { at + 1 } else { at + count - 1 } % count]
}

impl App {
    /// What a row of the settings dialog shows as its value.
    pub fn setting_value(&self, setting: Setting) -> String {
        let shown = |on: bool, yes: &str, no: &str| if on { yes } else { no }.to_owned();
        match setting {
            Setting::Theme => self.theme.name.to_owned(),
            Setting::RoomOrder => match self.state.prefs.sort {
                mothrix_core::prefs::SortMode::Own => {
                    "own (< > move a room in your sections)".to_owned()
                }
                sort => sort.label().to_owned(),
            },
            Setting::Pictures => match (self.state.prefs.images.as_str(), self.pictures.graphics) {
                ("auto", Graphics::Kitty) => "auto (sharp, kitty graphics)".to_owned(),
                ("auto", Graphics::Sixel) => "auto (sharp, sixel graphics)".to_owned(),
                ("auto", _) => "auto (blocks)".to_owned(),
                (other, _) => other.to_owned(),
            },
            Setting::Notifications => on_off(self.state.prefs.notifications),
            Setting::NotificationText => shown(
                self.state.prefs.notification_text,
                "the message",
                "only the room",
            ),
            Setting::SpellCheck => {
                match (self.state.prefs.spellcheck, self.spell_languages.is_empty()) {
                    (false, _) => "off".to_owned(),
                    (true, true) => "on (no dictionary: see Spelling languages)".to_owned(),
                    (true, false) => format!("on ({})", self.spell_languages.join(", ")),
                }
            }
            Setting::Keys => {
                let own = crate::keys::BINDINGS
                    .iter()
                    .filter(|binding| self.key_config.contains_key(binding.name))
                    .count();
                match own {
                    0 => "as built in".to_owned(),
                    1 => "one of your own".to_owned(),
                    own => format!("{own} of your own"),
                }
            }
            Setting::SpellLanguages => {
                let mut value = match &self.spell_languages[..] {
                    [] => "none".to_owned(),
                    languages => languages.join(", "),
                };
                if !self.spell_missing.is_empty() {
                    value.push_str(&format!(
                        " · no dictionary: {}",
                        self.spell_missing.join(", ")
                    ));
                }
                value + " · Enter to choose"
            }
            Setting::RoomEvents => shown(self.state.prefs.room_events, "shown", "hidden"),
            Setting::MixedList => {
                shown(self.state.prefs.mixed_list, "one list", "separate sections")
            }
            Setting::UnreadView => self.unread_view_setting(),
            Setting::RoomListWidth => format!("{} columns", self.state.prefs.room_list_width),
            Setting::InfoPanelWidth => format!(
                "{} columns, {}",
                self.state.prefs.info_panel_width,
                if self.state.prefs.info_panel {
                    "open"
                } else {
                    "closed"
                }
            ),
            Setting::LongMessages if self.state.prefs.long_messages == 0 => {
                "shown in full".to_owned()
            }
            Setting::LongMessages => {
                format!("folded after {} lines", self.state.prefs.long_messages)
            }
            Setting::LanguageToolServer if self.state.prefs.languagetool_url.is_empty() => {
                "not set".to_owned()
            }
            Setting::LanguageToolServer => self.state.prefs.languagetool_url.clone(),
            Setting::LanguageToolLanguages
                if self.state.prefs.languagetool_languages.is_empty() =>
            {
                "any (detected)".to_owned()
            }
            Setting::LanguageToolLanguages => self.state.prefs.languagetool_languages.join(", "),
            Setting::LanguageToolUser if self.state.prefs.languagetool_username.is_empty() => {
                "none (not needed)".to_owned()
            }
            Setting::LanguageToolUser => self.state.prefs.languagetool_username.clone(),
            Setting::LanguageToolKey if self.state.prefs.languagetool_api_key.is_empty() => {
                "none (not needed)".to_owned()
            }
            // Never shown again once entered.
            Setting::LanguageToolKey => "set (hidden)".to_owned(),
            Setting::Proxy if self.state.prefs.proxy.is_empty() => "none (direct)".to_owned(),
            Setting::Proxy => self.state.prefs.proxy.clone(),
            Setting::Accounts => {
                let names: Vec<&str> = self
                    .state
                    .accounts
                    .iter()
                    .map(|account| account.label.as_str())
                    .collect();
                format!("{} · Enter to manage", names.join(", "))
            }
            Setting::Spaces => shown(self.state.prefs.spaces, "group the room list", "not used"),
            Setting::TypingNotices => shown(
                self.state.prefs.typing_notices,
                "others see when you write",
                "not sent",
            ),
            Setting::ReadReceipts => match (
                self.state.prefs.read_receipts,
                self.state.prefs.read_receipts_count,
            ) {
                (false, _) => "hidden".to_owned(),
                (true, false) => "names".to_owned(),
                (true, true) => "how many".to_owned(),
            },
            Setting::LinkPreviews => shown(self.state.prefs.link_previews, "shown", "off"),
            Setting::Updates => self.updates_setting(),
        }
    }

    /// Change a setting to its next value (its previous one, going back).
    /// Settings that are typed open a text field instead.
    pub(super) fn change_setting(&mut self, setting: Setting, forward: bool) {
        if let Some(settings) = self.overlays.get_mut::<SettingsDialog>() {
            settings.edit = None;
        }
        let before = self.state.prefs.clone();
        match setting {
            Setting::Theme => {
                let themes = theme::all();
                let names: Vec<&str> = themes.iter().map(|theme| theme.name).collect();
                let next = step(&names, self.theme.name, forward);
                self.theme = themes[names.iter().position(|name| *name == next).unwrap_or(0)];
            }
            Setting::RoomOrder => {
                // Four modes: going back is going forward three times.
                self.state.prefs.sort = if forward {
                    self.state.prefs.sort.next()
                } else {
                    self.state.prefs.sort.next().next().next()
                };
                self.sidebar_scroll = 0;
            }
            Setting::Pictures => {
                let current = IMAGE_MODES
                    .iter()
                    .copied()
                    .find(|mode| *mode == self.state.prefs.images)
                    .unwrap_or(IMAGE_MODES[0]);
                self.state.prefs.images = step(&IMAGE_MODES, current, forward).to_owned();
                self.pictures.set_mode(&self.state.prefs.images);
                self.notice =
                    Some("The picture setting applies to pictures loaded from now on.".to_owned());
            }
            Setting::Notifications => {
                self.state.prefs.notifications = !self.state.prefs.notifications
            }
            Setting::NotificationText => {
                self.state.prefs.notification_text = !self.state.prefs.notification_text
            }
            Setting::SpellCheck => {
                self.state.prefs.spellcheck = !self.state.prefs.spellcheck;
                self.spell_key = None;
                self.refresh_spelling();
            }
            Setting::RoomEvents => self.state.prefs.room_events = !self.state.prefs.room_events,
            Setting::MixedList => self.toggle_mixed_list(),
            Setting::UnreadView => {
                self.state.prefs.unread_pinned = !self.state.prefs.unread_pinned;
                self.keep_cursor_listed();
            }
            Setting::RoomListWidth => {
                let (narrowest, widest) = super::info_panel::LIST_WIDTHS;
                let prefs = &mut self.state.prefs;
                prefs.room_list_width =
                    width_step(prefs.room_list_width, forward).clamp(narrowest, widest);
            }
            Setting::InfoPanelWidth => {
                let (narrowest, widest) = super::info_panel::PANEL_WIDTHS;
                let prefs = &mut self.state.prefs;
                prefs.info_panel_width =
                    width_step(prefs.info_panel_width, forward).clamp(narrowest, widest);
            }
            Setting::LongMessages => {
                self.state.prefs.long_messages = step(
                    &LONG_MESSAGE_LIMITS,
                    self.state.prefs.long_messages,
                    forward,
                );
            }
            Setting::Accounts => return self.open_accounts(),
            Setting::SpellLanguages => return self.open_spell_languages(),
            Setting::Keys => return self.open_keys(),
            Setting::LinkPreviews => {
                self.state.prefs.link_previews = !self.state.prefs.link_previews;
                self.ask_link_previews();
            }
            Setting::TypingNotices => {
                self.state.prefs.typing_notices = !self.state.prefs.typing_notices
            }
            // Names, then how many, then hidden.
            Setting::ReadReceipts => {
                const WAYS: [(bool, bool); 3] = [(true, false), (true, true), (false, false)];
                let prefs = &mut self.state.prefs;
                let now = (
                    prefs.read_receipts,
                    prefs.read_receipts && prefs.read_receipts_count,
                );
                (prefs.read_receipts, prefs.read_receipts_count) = step(&WAYS, now, forward);
            }
            Setting::Spaces => {
                self.state.prefs.spaces = !self.state.prefs.spaces;
                self.sidebar_scroll = 0;
            }
            Setting::Updates => self.state.prefs.updates = !self.state.prefs.updates,
            Setting::LanguageToolServer
            | Setting::LanguageToolLanguages
            | Setting::LanguageToolUser
            | Setting::LanguageToolKey
            | Setting::Proxy => {
                let mut input = Input::default();
                match setting {
                    Setting::Proxy => input.set(&self.state.prefs.proxy),
                    Setting::LanguageToolLanguages => {
                        input.set(&self.state.prefs.languagetool_languages.join(", "))
                    }
                    Setting::LanguageToolUser => input.set(&self.state.prefs.languagetool_username),
                    // The key is typed anew rather than shown.
                    Setting::LanguageToolKey => {}
                    _ => input.set(&self.state.prefs.languagetool_url),
                }
                if let Some(settings) = self.overlays.get_mut::<SettingsDialog>() {
                    settings.edit = Some(input);
                }
                return;
            }
        }
        self.prefs_changed(&before);
    }

    /// The preferences changed here: what follows from that (see
    /// [`ClientState::prefs_changed`]), as in every front end.
    fn prefs_changed(&mut self, before: &mothrix_core::prefs::Prefs) {
        // Typing notices off: the open room hears that nobody writes.
        if self.state.prefs_changed(before).stop_typing {
            self.tell_typing();
        }
    }

    /// Take what was typed for a setting.
    fn set_typed_setting(&mut self, setting: Setting, typed: String) {
        let before = self.state.prefs.clone();
        if setting == Setting::Proxy {
            self.state.prefs.proxy = typed;
            self.notice = Some("The proxy is used from the next start.".to_owned());
            self.state.config_dirty = true;
            return;
        }
        let mut url = self.state.prefs.languagetool_url.clone();
        match setting {
            Setting::LanguageToolLanguages => {
                let variants = crate::languagetool::preferred_variants(&self.spell_languages);
                self.state.prefs.languagetool_languages =
                    crate::languagetool::parse_languages(&typed, &variants);
            }
            Setting::LanguageToolUser => self.state.prefs.languagetool_username = typed,
            Setting::LanguageToolKey => self.state.prefs.languagetool_api_key = typed,
            _ => url = typed,
        }
        // Check again with what changed.
        self.set_languagetool_url(url);
        self.prefs_changed(&before);
    }

    pub(super) fn on_settings_key(&mut self, key: KeyEvent) {
        let Some(settings) = self.overlays.get_mut::<SettingsDialog>() else {
            return;
        };
        let setting = Setting::at(settings.cursor);
        if let Some(input) = settings.edit.as_mut() {
            match key.code {
                KeyCode::Esc => settings.edit = None,
                KeyCode::Enter => {
                    let typed = input.text().trim().to_owned();
                    settings.edit = None;
                    self.set_typed_setting(setting, typed);
                }
                _ => {
                    input.edit(key);
                }
            }
            return;
        }
        let count = Setting::ALL.len();
        if self.keymap.is(crate::keys::Act::Settings, &key) {
            return self.overlays.close::<SettingsDialog>();
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.overlays.close::<SettingsDialog>(),
            KeyCode::Up | KeyCode::Char('k') => {
                settings.cursor = (settings.cursor + count - 1) % count;
            }
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
                settings.cursor = (settings.cursor + 1) % count;
            }
            KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Right | KeyCode::Char('l') => {
                self.change_setting(setting, true);
            }
            KeyCode::Left | KeyCode::Char('h') => self.change_setting(setting, false),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn every_row_shows_a_value_and_enter_changes_it() {
        for setting in Setting::ALL {
            let mut app = App::new(theme::THEMES[0], "@me:x".into());
            app.overlays.open(SettingsDialog {
                cursor: setting.index(),
                edit: None,
            });
            let before = app.setting_value(setting);
            assert!(!before.is_empty(), "{setting:?}");
            app.on_event(key(KeyCode::Enter));
            match setting {
                Setting::Accounts => assert!(app.overlays.is_open::<AccountsDialog>()),
                Setting::SpellLanguages => assert!(app.overlays.is_open::<SpellLanguages>()),
                Setting::Keys => assert!(app.overlays.is_open::<KeysDialog>()),
                Setting::LanguageToolServer
                | Setting::LanguageToolLanguages
                | Setting::LanguageToolUser
                | Setting::LanguageToolKey
                | Setting::Proxy => {
                    let settings = app.overlays.get::<SettingsDialog>();
                    assert!(settings.is_some_and(|s| s.edit.is_some()), "{setting:?}");
                }
                _ => {
                    assert!(app.state.config_dirty, "{setting:?}");
                    assert_ne!(app.setting_value(setting), before, "{setting:?}");
                    // Left goes back to where it was.
                    app.on_event(key(KeyCode::Left));
                    assert_eq!(app.setting_value(setting), before, "{setting:?}");
                }
            }
        }
    }

    #[test]
    fn the_cursor_goes_round() {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.on_event(key(KeyCode::F(2)));
        app.on_event(key(KeyCode::Up));
        let cursor = app.overlays.get::<SettingsDialog>().map(|s| s.cursor);
        assert_eq!(cursor, Some(Setting::Updates.index()));
        app.on_event(key(KeyCode::Down));
        let cursor = app.overlays.get::<SettingsDialog>().map(|s| s.cursor);
        assert_eq!(cursor, Some(Setting::Theme.index()));
    }

    #[test]
    fn a_proxy_is_typed_in_and_saved() {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.overlays.open(SettingsDialog {
            cursor: Setting::Proxy.index(),
            edit: None,
        });
        assert_eq!(app.setting_value(Setting::Proxy), "none (direct)");
        app.on_event(key(KeyCode::Enter));
        for c in "http://p:3128".chars() {
            app.on_event(key(KeyCode::Char(c)));
        }
        app.on_event(key(KeyCode::Enter));
        assert_eq!(app.state.prefs.proxy, "http://p:3128");
        assert!(app.state.config_dirty);
    }
}

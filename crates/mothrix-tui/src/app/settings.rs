// SPDX-License-Identifier: MPL-2.0

//! The settings dialog: its rows, what each shows, and how it changes.
//!
//! The preferences' rows are core's (`pref_rows`: label, note, value and
//! what a change sends); [`Setting::ALL`] puts them in the terminal's
//! order, between the rows only the terminal has (theme, keys, accounts,
//! the spelling languages' dialog). A change goes through core
//! (`ClientState::set_pref`), and what the terminal does about it
//! follows from what changed ([`App::after_prefs`]). Saving is
//! `config.rs`.

use mothrix_core::pref_rows::{self, FrontEnd, Kind, PrefRow};

use super::*;

/// One row of the settings dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Theme,
    SpellLanguages,
    Keys,
    Accounts,
    /// A preference: its row's key in core's `pref_rows`.
    Pref(&'static str),
}

impl Setting {
    /// The rows in display order.
    pub const ALL: [Setting; 25] = [
        Self::Theme,
        Self::Pref("sort"),
        Self::Pref("images"),
        Self::Pref("notifications"),
        Self::Pref("notification_text"),
        Self::Pref("spellcheck"),
        Self::SpellLanguages,
        Self::Pref("room_events"),
        Self::Pref("mixed_list"),
        Self::Pref("unread_pinned"),
        Self::Pref("room_list_width"),
        Self::Pref("info_panel_width"),
        Self::Keys,
        Self::Pref("long_messages"),
        Self::Pref("languagetool_url"),
        Self::Pref("languagetool_languages"),
        Self::Pref("languagetool_username"),
        Self::Pref("languagetool_api_key"),
        Self::Accounts,
        Self::Pref("spaces"),
        Self::Pref("typing_notices"),
        Self::Pref("read_receipts"),
        Self::Pref("link_previews"),
        Self::Pref("proxy"),
        Self::Pref("updates"),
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
            Self::SpellLanguages => "Spelling languages",
            Self::Keys => "Keys",
            Self::Accounts => "Accounts",
            Self::Pref(key) => {
                pref_rows::def_of(key, FrontEnd::Terminal).map_or(key, |def| def.label)
            }
        }
    }

    /// What to know before changing it, shown while the cursor is on it:
    /// core's note, and how to do it here.
    pub fn note(self) -> Option<String> {
        let (note, keys) = match self {
            Self::Theme => (None, None),
            Self::SpellLanguages => (
                None,
                Some("Enter: choose them, and get the dictionaries that are not installed."),
            ),
            Self::Keys => (None, Some("Enter: give any key another, or none.")),
            Self::Accounts => (
                None,
                Some("Add an account, give one a name of its own, or sign one out."),
            ),
            Self::Pref(key) => (
                pref_rows::def_of(key, FrontEnd::Terminal).and_then(|def| def.note),
                match key {
                    "sort" => Some("< > move a room in your sections."),
                    "unread_pinned" => Some("u in the sections dialog (G)."),
                    "updates" => Some("/update installs a new release."),
                    _ => None,
                },
            ),
        };
        match (note, keys) {
            (Some(note), Some(keys)) => Some(format!("{note} {keys}")),
            (note, keys) => note.or(keys).map(str::to_owned),
        }
    }
}

impl App {
    /// The preference row `key` as it is now.
    fn pref_row(&self, key: &str) -> Option<PrefRow> {
        pref_rows::row_of(
            key,
            &self.state.prefs,
            &self.state.sections,
            FrontEnd::Terminal,
        )
    }

    /// What a row of the settings dialog shows as its value.
    pub fn setting_value(&self, setting: Setting) -> String {
        let key = match setting {
            Setting::Theme => return self.themes.shown().name.to_string(),
            Setting::Keys => {
                let own = crate::keys::BINDINGS
                    .iter()
                    .filter(|binding| self.key_config.contains_key(binding.name))
                    .count();
                return match own {
                    0 => "as built in".to_owned(),
                    1 => "one of your own".to_owned(),
                    own => format!("{own} of your own"),
                };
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
                return value + " · Enter to choose";
            }
            Setting::Accounts => {
                let names: Vec<&str> = self
                    .state
                    .accounts
                    .iter()
                    .map(|account| account.label.as_str())
                    .collect();
                return format!("{} · Enter to manage", names.join(", "));
            }
            Setting::Pref(key) => key,
        };
        let value = self.pref_row(key).map(|row| row.value).unwrap_or_default();
        // What only the terminal knows: how it draws pictures, which
        // dictionaries it loaded, what its updates found.
        match key {
            "images" if self.state.prefs.images == "auto" => match self.pictures.graphics {
                Graphics::Kitty => "auto (sharp, kitty graphics)".to_owned(),
                Graphics::Sixel => "auto (sharp, sixel graphics)".to_owned(),
                _ => "auto (blocks)".to_owned(),
            },
            "spellcheck" if self.state.prefs.spellcheck => match &self.spell_languages[..] {
                [] => "on (no dictionary: see Spelling languages)".to_owned(),
                languages => format!("on ({})", languages.join(", ")),
            },
            "updates" => self.updates_setting(&value),
            _ => value,
        }
    }

    /// Change a setting to its next value (its previous one, going back).
    /// Settings that are typed open a text field instead.
    pub(super) fn change_setting(&mut self, setting: Setting, forward: bool) {
        if let Some(settings) = self.overlays.get_mut::<SettingsDialog>() {
            settings.edit = None;
        }
        let key = match setting {
            Setting::Theme => return self.step_theme(forward),
            Setting::Accounts => return self.open_accounts(),
            Setting::SpellLanguages => return self.open_spell_languages(),
            Setting::Keys => return self.open_keys(),
            Setting::Pref(key) => key,
        };
        let Some(row) = self.pref_row(key) else {
            return;
        };
        let value = match row.kind {
            Kind::Switch { on } => serde_json::Value::Bool(!on),
            Kind::Choice { choices } => {
                let count = choices.len();
                let at = choices.iter().position(|choice| choice.current);
                let next = match at {
                    Some(at) if forward => (at + 1) % count,
                    Some(at) => (at + count - 1) % count,
                    None => 0,
                };
                choices[next].value.clone()
            }
            Kind::Number {
                number,
                step,
                least,
                most,
            } => {
                let step = if forward { step } else { -step };
                serde_json::Value::from((number + step).clamp(least, most))
            }
            Kind::Text { text, .. } => {
                let mut input = Input::default();
                // A secret is typed anew rather than shown (its text is
                // empty).
                input.set(&text);
                if let Some(settings) = self.overlays.get_mut::<SettingsDialog>() {
                    settings.edit = Some(input);
                }
                return;
            }
        };
        self.set_pref(key, value);
    }

    /// Change the preference `key` through core, and do what follows.
    pub(super) fn set_pref(&mut self, key: &str, value: serde_json::Value) {
        let before = self.state.prefs.clone();
        match self.state.set_pref(key, value, &self.spell_languages) {
            Ok(changed) => self.after_prefs(&before, changed),
            Err(error) => self.notice = Some(error),
        }
    }

    /// What the terminal does about preferences that are no longer
    /// `before`, as core said (`changed`) and by what differs.
    fn after_prefs(
        &mut self,
        before: &mothrix_core::prefs::Prefs,
        changed: mothrix_core::client_state::PrefsChanged,
    ) {
        let now = self.state.prefs.clone();
        // Typing notices off: the open room hears that nobody writes.
        if changed.stop_typing {
            self.tell_typing();
        }
        if now.images != before.images {
            self.pictures.set_mode(&now.images);
            self.notice =
                Some("The picture setting applies to pictures loaded from now on.".to_owned());
        }
        if (now.sort, now.spaces, now.mixed_list) != (before.sort, before.spaces, before.mixed_list)
        {
            self.sidebar_scroll = 0;
        }
        if now.unread_pinned != before.unread_pinned {
            self.keep_cursor_listed();
        }
        if now.link_previews && !before.link_previews {
            self.ask_link_previews();
        }
        // Checked again with what changed.
        let checking = |prefs: &mothrix_core::prefs::Prefs| {
            (
                prefs.spellcheck,
                prefs.languagetool_url.clone(),
                prefs.languagetool_languages.clone(),
                prefs.languagetool_username.clone(),
                prefs.languagetool_api_key.clone(),
            )
        };
        if checking(&now) != checking(before) {
            self.refresh_spelling();
        }
        if now.proxy != before.proxy {
            self.notice = Some("The proxy is used from the next start.".to_owned());
        }
    }

    /// Take what was typed for a setting.
    fn set_typed_setting(&mut self, setting: Setting, typed: String) {
        if let Setting::Pref(key) = setting {
            self.set_pref(key, serde_json::Value::String(typed));
        }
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
                Setting::Pref("languagetool_url")
                | Setting::Pref("languagetool_languages")
                | Setting::Pref("languagetool_username")
                | Setting::Pref("languagetool_api_key")
                | Setting::Pref("proxy") => {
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
    fn the_dialog_has_every_row_core_gives_the_terminal() {
        let app = App::new(theme::THEMES[0], "@me:x".into());
        let core: Vec<&str> = pref_rows::rows(&app.state.prefs, &[], FrontEnd::Terminal)
            .iter()
            .map(|row| row.key)
            .collect();
        let mut here: Vec<&str> = Setting::ALL
            .iter()
            .filter_map(|setting| match setting {
                Setting::Pref(key) => Some(*key),
                _ => None,
            })
            .collect();
        let mut core_sorted = core.clone();
        core_sorted.sort_unstable();
        here.sort_unstable();
        assert_eq!(here, core_sorted);
    }

    #[test]
    fn read_receipts_go_names_how_many_hidden_through_core() {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        let receipts = Setting::Pref("read_receipts");
        let mut seen = Vec::new();
        for _ in 0..3 {
            seen.push(app.setting_value(receipts));
            app.change_setting(receipts, true);
        }
        assert_eq!(seen, ["names", "how many", "hidden"]);
        assert_eq!(app.setting_value(receipts), "names");
        // Hidden is hidden: not "how many" with receipts off.
        app.change_setting(receipts, false);
        let prefs = &app.state.prefs;
        assert_eq!(
            (prefs.read_receipts, prefs.read_receipts_count),
            (false, false)
        );
    }

    #[test]
    fn the_cursor_goes_round() {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.on_event(key(KeyCode::F(2)));
        app.on_event(key(KeyCode::Up));
        let cursor = app.overlays.get::<SettingsDialog>().map(|s| s.cursor);
        assert_eq!(cursor, Some(Setting::Pref("updates").index()));
        app.on_event(key(KeyCode::Down));
        let cursor = app.overlays.get::<SettingsDialog>().map(|s| s.cursor);
        assert_eq!(cursor, Some(Setting::Theme.index()));
    }

    #[test]
    fn a_proxy_is_typed_in_and_saved() {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.overlays.open(SettingsDialog {
            cursor: Setting::Pref("proxy").index(),
            edit: None,
        });
        assert_eq!(app.setting_value(Setting::Pref("proxy")), "none (direct)");
        app.on_event(key(KeyCode::Enter));
        for c in "http://p:3128".chars() {
            app.on_event(key(KeyCode::Char(c)));
        }
        app.on_event(key(KeyCode::Enter));
        assert_eq!(app.state.prefs.proxy, "http://p:3128");
        assert!(app.state.config_dirty);
    }
}

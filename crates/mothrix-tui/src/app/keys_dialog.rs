// SPDX-License-Identifier: MPL-2.0

//! The keys dialog (the settings' "Keys"): every key that can be given
//! elsewhere ([`keys::BINDINGS`]), with the keys it has now. Enter, then a
//! key, gives it that key instead; `+` adds one; Backspace leaves it
//! without; `d` gives it its built-in keys back. A key it takes from
//! another is that one's no more, and the dialog says so. What changes is
//! the config's `[keys]` (`App::key_config`), saved like the settings.

use super::*;
use crate::keys::{self, Act, BINDINGS, Keymap};

/// The keys dialog: the row under the cursor, and whether it waits for a
/// key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeysDialog {
    /// An index into [`BINDINGS`].
    pub cursor: usize,
    pub listening: Option<Listening>,
    /// What came of the last change, or why it was refused.
    pub said: Option<String>,
}

/// What the key pressed next is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listening {
    /// In place of the keys it has.
    Instead,
    /// Besides them.
    Besides,
}

impl App {
    /// The keys dialog (the settings' row).
    pub(super) fn open_keys(&mut self) {
        self.overlays.open(KeysDialog::default());
    }

    /// Whether the keys dialog is on top and waits for a key: then it gets
    /// every key, the help's and quitting's too (Ctrl+C still quits).
    pub(super) fn keys_dialog_listens(&self) -> bool {
        matches!(
            self.overlays.top(),
            Some(Overlay::Keys(KeysDialog {
                listening: Some(_),
                ..
            }))
        )
    }

    pub(super) fn on_keys_dialog_key(&mut self, key: KeyEvent) {
        let Some(dialog) = self.overlays.get_mut::<KeysDialog>() else {
            return;
        };
        if let Some(listening) = dialog.listening.take() {
            if key.code == KeyCode::Esc {
                dialog.said = None;
                return;
            }
            let act = BINDINGS[dialog.cursor].act;
            let mut chosen = match listening {
                Listening::Instead => Vec::new(),
                Listening::Besides => self.keymap.keys(act).to_vec(),
            };
            if !chosen.iter().any(|had| keys::same(had, &key)) {
                chosen.push(key);
            }
            return self.give_keys(act, &chosen);
        }
        let count = BINDINGS.len();
        let at = dialog.cursor;
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.overlays.close::<KeysDialog>(),
            KeyCode::Up | KeyCode::Char('k') => dialog.cursor = (at + count - 1) % count,
            KeyCode::Down | KeyCode::Char('j') => dialog.cursor = (at + 1) % count,
            KeyCode::PageUp => dialog.cursor = at.saturating_sub(10),
            KeyCode::PageDown => dialog.cursor = (at + 10).min(count - 1),
            KeyCode::Home => dialog.cursor = 0,
            KeyCode::End => dialog.cursor = count - 1,
            KeyCode::Enter | KeyCode::Char(' ') => self.listen_for_key(at, Listening::Instead),
            KeyCode::Char('+') => self.listen_for_key(at, Listening::Besides),
            KeyCode::Backspace | KeyCode::Delete => self.give_keys(BINDINGS[at].act, &[]),
            KeyCode::Char('d') => {
                let built_in: Vec<KeyEvent> = BINDINGS[at]
                    .defaults
                    .iter()
                    .filter_map(|spec| keys::parse_key(spec))
                    .collect();
                self.give_keys(BINDINGS[at].act, &built_in);
            }
            _ => {}
        }
    }

    /// Wait for the key for row `at` (a click on it, Enter, `+`).
    pub(super) fn listen_for_key(&mut self, at: usize, listening: Listening) {
        if let Some(dialog) = self.overlays.get_mut::<KeysDialog>() {
            dialog.cursor = at.min(BINDINGS.len() - 1);
            dialog.listening = Some(listening);
            dialog.said = None;
        }
    }

    /// Give `act` these keys and say what came of it.
    fn give_keys(&mut self, act: Act, chosen: &[KeyEvent]) {
        let binding = keys::binding(act);
        let said = match keys::bind(&self.key_config, act, chosen) {
            Ok((config, lost)) => {
                self.keymap = Keymap::of(&config).0;
                self.key_config = config;
                self.state.config_dirty = true;
                let now = match self.keymap.label(act) {
                    keys if keys.is_empty() => "no key".to_owned(),
                    keys => keys,
                };
                let lost: Vec<&str> = lost.iter().map(|act| keys::binding(*act).name).collect();
                if lost.is_empty() {
                    format!("{}: {now}.", binding.name)
                } else {
                    format!(
                        "{}: {now}, no longer {}'s.",
                        binding.name,
                        lost.join("'s, ")
                    )
                }
            }
            Err(why) => format!("Not for {}: {why}", binding.name),
        };
        if let Some(dialog) = self.overlays.get_mut::<KeysDialog>() {
            dialog.said = Some(said);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Keys;

    fn press(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
        app.on_event(Event::Key(KeyEvent::new(code, modifiers)));
    }

    fn to(app: &mut App, name: &str) {
        let at = BINDINGS.iter().position(|b| b.name == name).unwrap();
        app.overlays.get_mut::<KeysDialog>().unwrap().cursor = at;
    }

    fn said(app: &App) -> String {
        app.overlays
            .get::<KeysDialog>()
            .and_then(|dialog| dialog.said.clone())
            .unwrap_or_default()
    }

    #[test]
    fn a_key_pressed_in_the_dialog_is_given_and_saved() {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.overlays.open(SettingsDialog {
            cursor: Setting::Keys.index(),
            edit: None,
        });
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert!(app.overlays.is_open::<KeysDialog>());
        to(&mut app, "search");
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        // Even the help's key, while it waits: it is refused, not opened.
        press(&mut app, KeyCode::Char('h'), KeyModifiers::ALT);
        assert!(!app.overlays.is_open::<Help>());
        let alt_h = KeyEvent::new(KeyCode::Char('h'), KeyModifiers::ALT);
        assert_eq!(said(&app), "search: Alt+H, no longer help's.");
        assert!(!app.keymap.is(Act::Help, &alt_h));
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        press(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
        assert_eq!(said(&app), "search: Ctrl+K, no longer find_room's.");
        assert!(app.state.config_dirty);
        assert_eq!(
            app.key_config.get("search"),
            Some(&Keys::One("ctrl+k".into()))
        );
        // Nothing has Alt+H now: it is the help's again.
        assert!(app.keymap.is(Act::Help, &alt_h));
        press(&mut app, KeyCode::Char('d'), KeyModifiers::NONE);
        assert_eq!(said(&app), "search: Ctrl+F.");
        // Refused, with the reason; Backspace leaves it without.
        to(&mut app, "theme");
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        press(&mut app, KeyCode::Char('x'), KeyModifiers::NONE);
        assert_eq!(
            said(&app),
            "Not for theme: x needs Ctrl or Alt, or is an F key."
        );
        press(&mut app, KeyCode::Backspace, KeyModifiers::NONE);
        assert_eq!(said(&app), "theme: no key.");
        // `+` adds one.
        to(&mut app, "reply");
        press(&mut app, KeyCode::Char('+'), KeyModifiers::NONE);
        press(&mut app, KeyCode::Char('R'), KeyModifiers::SHIFT);
        assert_eq!(said(&app), "reply: r  R.");
        // Esc while it waits changes nothing.
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
        assert!(app.overlays.is_open::<KeysDialog>());
        assert_eq!(app.keymap.label(Act::Reply), "r  R");
    }
}

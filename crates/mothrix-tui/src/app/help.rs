// SPDX-License-Identifier: MPL-2.0

//! The help dialog (`Alt+H`, `?`, `/help`): every key and command, in
//! sections, narrowed by what is typed. The keys that can be given
//! elsewhere and the slash commands come from their own tables
//! ([`crate::keys::BINDINGS`] with the user's keys, [`COMMANDS`]); the
//! rest is written here, and the tests check that every message action
//! and command is in it.

use super::*;

/// The help dialog: what is typed to narrow it, and how far it is
/// scrolled.
#[derive(Clone, Debug, Default)]
pub struct Help {
    pub filter: Input,
    pub scroll: usize,
}

/// One line of the help.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelpLine {
    Section(&'static str),
    Entry { keys: String, what: String },
}

/// The room list's keys that are not given elsewhere; the others come
/// from `keys::BINDINGS`.
const ROOM_LIST: &[(&str, &str)] = &[
    ("↑ ↓  j k", "move"),
    ("Enter", "open the room"),
    ("right-click", "the room's menu"),
];

const CONVERSATION: &[(&str, &str)] = &[
    ("↑", "from the message box: select the newest message"),
    ("↑ ↓  j k", "select another message"),
    ("Enter", "reply to the selected message"),
    ("Esc", "a step back"),
];

const ROOM_INFO: &[(&str, &str)] = &[
    ("m  v", "a direct chat with the person, verify them"),
    ("i", "invite someone"),
    ("x  b", "remove, ban (where you may)"),
    ("u", "let someone banned back"),
    (
        "r",
        "their role: ← → choose member, moderator, admin, Enter sets it",
    ),
    ("n  t", "the room's name, its topic"),
    (
        "s",
        "settings: who may join, who reads the history, encryption, what each role may do",
    ),
    ("L", "leave the room"),
    (
        "Alt+I  Tab",
        "beside the conversation: open or close it; Tab gives it the keys, Esc gives them back",
    ),
    (
        "Alt+Shift+← →",
        "move the border of the room list (of this panel, while it has the keys)",
    ),
];

const MESSAGE_BOX: &[(&str, &str)] = &[
    ("Enter", "send"),
    (
        "Alt+Enter  Shift+Enter",
        "a new line (Shift+Enter where the terminal tells it from Enter)",
    ),
    (
        "Ctrl+← →",
        "a word back or on (Alt too); Ctrl+Backspace, Ctrl+Delete delete one",
    ),
    (
        "@name",
        "suggests members: ↑ ↓ choose, Tab or Enter completes",
    ),
    (":name", "suggests emoji the same way"),
    ("/", "suggests the commands below"),
    ("//", "starts a message that begins with a slash"),
    (
        "Esc",
        "stop replying or editing; else leave the thread, or go to the room list",
    ),
    (
        "Alt+M or + format",
        "format the word or line at the cursor (b bold, i italic, k code block …)",
    ),
];

const EMOJI_PICKER: &[(&str, &str)] = &[
    ("type", "search by name (heart, party, tada)"),
    ("arrows  PgUp PgDn  Home End", "move"),
    ("Enter or a click", "take it"),
    ("Esc", "close"),
];

const MOUSE: &[(&str, &str)] = &[
    ("click", "open a room, select a message, press a button"),
    (
        "double-click",
        "open a file or picture; copy a word of a message",
    ),
    ("drag", "copy what it passes over in the conversation"),
    ("click a header", "fold or unfold a section"),
    ("right-click", "a room's menu"),
    ("wheel", "scroll the room list or the conversation"),
    (
        "drag a border",
        "make the room list or the room info beside the conversation wider or narrower",
    ),
    (
        "click the room's name",
        "its info beside the conversation, or not",
    ),
    ("click a link", "open it"),
];

/// Whether every word of `needle` (lower case) begins a word of `line`:
/// "pin" finds "pins" and "pinned", not "typing"; keys like "/" or "?"
/// match where they stand.
fn matches(line: &str, needle: &str) -> bool {
    let line = line.to_lowercase();
    let words: Vec<&str> = line
        .split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == ',' || c == ':')
        .filter(|word| !word.is_empty())
        .collect();
    needle.split_whitespace().all(|part| {
        words.iter().any(|word| {
            word.starts_with(part) || word.trim_start_matches(['/', '@', ':']).starts_with(part)
        })
    })
}

impl App {
    /// Open the help, or close it if it is open.
    pub(super) fn toggle_help(&mut self) {
        if self.overlays.is_open::<Help>() {
            self.overlays.close::<Help>();
        } else {
            self.overlays.open(Help::default());
        }
    }

    /// All of the help, in sections.
    pub fn help_lines(&self) -> Vec<HelpLine> {
        let entry = |keys: &str, what: &str| HelpLine::Entry {
            keys: keys.to_owned(),
            what: what.to_owned(),
        };
        use crate::keys::{BINDINGS, Place};
        let mut lines = Vec::new();
        let keys_of = |lines: &mut Vec<HelpLine>, place: Place| {
            for binding in BINDINGS.iter().filter(|binding| binding.place == place) {
                let keys = self.keymap.label(binding.act);
                let keys = if keys.is_empty() {
                    "(no key)".to_owned()
                } else {
                    keys
                };
                lines.push(entry(&keys, binding.does));
            }
        };
        lines.push(HelpLine::Section(Place::Everywhere.heading()));
        keys_of(&mut lines, Place::Everywhere);
        lines.push(entry("Ctrl+C", "quit, as Ctrl+Q does"));
        lines.push(entry("Esc", "close a dialog"));
        lines.push(entry(
            "Alt+S  Keys",
            "give any of these keys another, or none",
        ));
        for (place, fixed) in [
            (Place::RoomList, ROOM_LIST),
            (Place::Conversation, CONVERSATION),
            (Place::Message, &[][..]),
        ] {
            lines.push(HelpLine::Section(place.heading()));
            lines.extend(fixed.iter().map(|(keys, what)| entry(keys, what)));
            keys_of(&mut lines, place);
        }
        for (section, entries) in [
            ("In the message box", MESSAGE_BOX),
            ("In the room info", ROOM_INFO),
            ("In the emoji picker", EMOJI_PICKER),
            ("With the mouse", MOUSE),
        ] {
            lines.push(HelpLine::Section(section));
            lines.extend(entries.iter().map(|(keys, what)| entry(keys, what)));
        }
        lines.push(HelpLine::Section("Commands in the message box"));
        for (name, what, _) in COMMANDS {
            // "<action>  say what you are doing": the argument goes with
            // the command.
            let (argument, what) = what.split_once("  ").unwrap_or(("", what));
            let command = format!("/{name} {argument}");
            lines.push(entry(command.trim_end(), what));
        }
        lines
    }

    /// The help as it is shown: the lines that match what is typed, under
    /// the headings of their sections.
    pub fn help_shown(&self) -> Vec<HelpLine> {
        let needle = self
            .overlays
            .get::<Help>()
            .map(|help| help.filter.text().trim().to_lowercase())
            .unwrap_or_default();
        if needle.is_empty() {
            return self.help_lines();
        }
        let mut shown = Vec::new();
        let mut section = None;
        for line in self.help_lines() {
            match line {
                HelpLine::Section(_) => section = Some(line),
                HelpLine::Entry { ref keys, ref what } => {
                    if matches(&format!("{keys} {what}"), &needle) {
                        shown.extend(section.take());
                        shown.push(line);
                    }
                }
            }
        }
        shown
    }

    pub(super) fn on_help_key(&mut self, key: KeyEvent) {
        let Some(help) = self.overlays.get_mut::<Help>() else {
            return;
        };
        match key.code {
            KeyCode::Esc => self.overlays.close::<Help>(),
            KeyCode::Up => help.scroll = help.scroll.saturating_sub(1),
            KeyCode::Down => help.scroll += 1,
            KeyCode::PageUp => help.scroll = help.scroll.saturating_sub(10),
            KeyCode::PageDown => help.scroll += 10,
            KeyCode::Home => help.scroll = 0,
            KeyCode::End => help.scroll = usize::MAX,
            _ => {
                help.filter.edit(key);
                help.scroll = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(app: &App) -> String {
        app.help_lines()
            .into_iter()
            .map(|line| match line {
                HelpLine::Section(title) => format!("## {title}\n"),
                HelpLine::Entry { keys, what } => format!("{keys} | {what}\n"),
            })
            .collect()
    }

    #[test]
    fn every_shortcut_command_and_message_action_is_in_the_help() {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        let help = text(&app);
        for binding in crate::keys::BINDINGS.iter() {
            assert!(
                help.contains(&format!("| {}\n", binding.does)),
                "no help for the key {}",
                binding.name
            );
        }
        for (name, _, _) in COMMANDS {
            assert!(
                help.contains(&format!("/{name}")),
                "/{name} is not in the help"
            );
        }
        // A message with everything: own, with a link and code, long.
        let mut item = Item {
            key: "$1".into(),
            event_id: "$1".into(),
            body: "see https://x.example\n```\ncode\n```".into(),
            kind: ItemKind::Text,
            can_edit: true,
            can_delete: true,
            ..Item::default()
        };
        app.state.prefs.long_messages = 1;
        assert!(crate::ui::can_expand(&app, &item));
        item.pinned = false;
        // Each with its key on the selected message, so in the help there.
        for action in app.message_actions(&item) {
            let binding = crate::keys::binding(action.act);
            assert_eq!(
                binding.place,
                crate::keys::Place::Message,
                "{}",
                binding.name
            );
            assert!(action.key.is_some(), "{} has no key", binding.name);
        }
    }

    #[test]
    fn the_keys_and_commands_with_a_second_name_are_in_the_help_too() {
        let app = App::new(theme::THEMES[0], "@me:x".into());
        let help = text(&app);
        for wanted in [
            "/upload",
            "/q)",
            "/verify [who] |",
            "U | only unread",
            "Ctrl+C | quit",
            "Alt+H  F1 | this help",
            "Shift+Enter",
        ] {
            assert!(help.contains(wanted), "{wanted} is not in the help");
        }
    }

    #[test]
    fn own_keys_show_in_place_of_the_built_in_ones() {
        use crate::config::Keys;
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        let config = std::collections::BTreeMap::from([
            ("search".to_owned(), Keys::One("alt+x".to_owned())),
            ("theme".to_owned(), Keys::One(String::new())),
            (
                "reply".to_owned(),
                Keys::Several(vec!["r".into(), "R".into()]),
            ),
        ]);
        app.keymap = crate::keys::Keymap::of(&config).0;
        let help = text(&app);
        assert!(help.contains("Alt+X | search messages"), "{help}");
        assert!(help.contains("Alt+S  F2 | settings"));
        assert!(help.contains("(no key) | the next theme"));
        assert!(help.contains("r  R | reply"));
    }

    #[test]
    fn f1_opens_and_closes_it_over_anything_and_typing_narrows_it() {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.overlays.open(SettingsDialog::default());
        app.on_event(Event::Key(KeyEvent::from(KeyCode::F(1))));
        assert!(matches!(app.overlays.top(), Some(Overlay::Help(_))));
        for c in "thread".chars() {
            app.on_event(Event::Key(KeyEvent::from(KeyCode::Char(c))));
        }
        let shown = app.help_shown();
        assert!(shown.len() >= 2, "{shown:?}");
        assert!(shown.iter().all(|line| match line {
            HelpLine::Entry { keys, what } =>
                format!("{keys} {what}").to_lowercase().contains("thread"),
            HelpLine::Section(_) => true,
        }));
        assert!(matches("/pins show the pinned messages", "pin"));
        assert!(matches("p pin to the top", "pin"));
        assert!(!matches("this help (? not while typing)", "pin"));
        assert!(matches("ctrl+f search messages", "search mess"));
        app.on_event(Event::Key(KeyEvent::from(KeyCode::F(1))));
        assert!(!app.overlays.is_open::<Help>());
        assert!(app.overlays.is_open::<SettingsDialog>());
    }

    #[test]
    fn question_mark_opens_it_except_while_typing() {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.focus = Focus::Sidebar;
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Char('?'))));
        assert!(app.overlays.is_open::<Help>());
        app.overlays.close::<Help>();
        app.focus = Focus::Composer;
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Char('?'))));
        assert!(!app.overlays.is_open::<Help>());
        assert_eq!(app.composer.text(), "?");
    }
}

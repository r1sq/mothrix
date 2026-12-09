// SPDX-License-Identifier: MPL-2.0

//! Key bindings from the config file. A binding gives one of mothrix's
//! shortcuts a second key: the key chosen is turned into the built-in one
//! before anything else sees it.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// The shortcuts that can be given another key: (name in the config, the
/// built-in key).
pub const ACTIONS: [(&str, &str); 15] = [
    ("quit", "ctrl+q"),
    ("find_room", "ctrl+k"),
    ("search", "ctrl+f"),
    ("settings", "alt+s"),
    ("accounts", "alt+a"),
    ("unread", "alt+u"),
    ("emoji", "alt+e"),
    ("format", "alt+m"),
    ("room_info", "alt+i"),
    ("theme", "ctrl+t"),
    ("paste", "ctrl+v"),
    ("previous_room", "alt+up"),
    ("next_room", "alt+down"),
    ("switch_pane", "tab"),
    ("scroll_up", "pageup"),
];

/// A key as the keyboard meant it. Windows sends AltGr as Ctrl+Alt with
/// the character it makes (`@` on a German keyboard, `ą` on a Polish
/// one): that is typed. An Alt shortcut with Shift or Caps Lock comes as
/// its capital letter: it is the shortcut.
pub fn as_meant(mut key: KeyEvent) -> KeyEvent {
    let ctrl_alt = KeyModifiers::CONTROL | KeyModifiers::ALT;
    if let KeyCode::Char(c) = key.code {
        if key.modifiers.contains(ctrl_alt) && !c.is_ascii_alphanumeric() && !c.is_control() {
            key.modifiers.remove(ctrl_alt);
        } else if key.modifiers.contains(KeyModifiers::ALT)
            && !key.modifiers.contains(KeyModifiers::CONTROL)
            && c.is_ascii_uppercase()
        {
            key.code = KeyCode::Char(c.to_ascii_lowercase());
            key.modifiers.remove(KeyModifiers::SHIFT);
        }
    }
    key
}

/// The F keys that were the shortcuts before the Alt ones, and still work
/// as them: F1 the help, F2 to F6 those of [`ACTIONS`]. A binding of an F
/// key in the config comes first.
pub fn f_key_alias(key: KeyEvent) -> KeyEvent {
    let letter = match key.code {
        KeyCode::F(1) => 'h',
        KeyCode::F(2) => 's',
        KeyCode::F(3) => 'a',
        KeyCode::F(4) => 'u',
        KeyCode::F(5) => 'e',
        KeyCode::F(6) => 'm',
        _ => return key,
    };
    if !key.modifiers.is_empty() {
        return key;
    }
    KeyEvent::new(KeyCode::Char(letter), KeyModifiers::ALT)
}

/// Keys with a meaning that is not among [`ACTIONS`] and would be lost to
/// a binding: (the key, what it does, as the refusal says it).
const FIXED: [(&str, &str); 3] = [
    ("alt+h", "opens the help"),
    ("ctrl+c", "quits"),
    ("alt+enter", "starts a new line"),
];

/// A key as written in the config: `ctrl+k`, `alt+up`, `f5`, `ctrl+shift+p`.
pub fn parse_key(spec: &str) -> Option<KeyEvent> {
    let mut modifiers = KeyModifiers::NONE;
    let mut code = None;
    for part in spec.split('+').map(|part| part.trim().to_lowercase()) {
        match part.as_str() {
            "ctrl" | "control" => modifiers |= KeyModifiers::CONTROL,
            "alt" | "meta" => modifiers |= KeyModifiers::ALT,
            "shift" => modifiers |= KeyModifiers::SHIFT,
            "up" => code = Some(KeyCode::Up),
            "down" => code = Some(KeyCode::Down),
            "left" => code = Some(KeyCode::Left),
            "right" => code = Some(KeyCode::Right),
            "tab" => code = Some(KeyCode::Tab),
            "enter" => code = Some(KeyCode::Enter),
            "esc" => code = Some(KeyCode::Esc),
            "space" => code = Some(KeyCode::Char(' ')),
            "pageup" => code = Some(KeyCode::PageUp),
            "pagedown" => code = Some(KeyCode::PageDown),
            "home" => code = Some(KeyCode::Home),
            "end" => code = Some(KeyCode::End),
            key if key.len() > 1 && key.starts_with('f') => {
                code = Some(KeyCode::F(
                    key[1..].parse().ok().filter(|n| (1..=12).contains(n))?,
                ));
            }
            key if key.chars().count() == 1 => code = key.chars().next().map(KeyCode::Char),
            _ => return None,
        }
    }
    Some(KeyEvent::new(code?, modifiers))
}

/// Whether two key presses are the same key. Terminals differ in whether
/// they report Shift for a capital letter, so letters compare without case.
fn same(a: &KeyEvent, b: &KeyEvent) -> bool {
    let fold = |code: KeyCode| match code {
        KeyCode::Char(c) => KeyCode::Char(c.to_ascii_lowercase()),
        other => other,
    };
    let relevant = KeyModifiers::CONTROL | KeyModifiers::ALT;
    fold(a.code) == fold(b.code) && (a.modifiers & relevant) == (b.modifiers & relevant)
}

/// The bindings of a config: (key chosen, built-in key it stands for).
/// Entries that cannot be used come back as messages.
pub fn keymap(
    configured: &std::collections::BTreeMap<String, String>,
) -> (Vec<(KeyEvent, KeyEvent)>, Vec<String>) {
    let mut map = Vec::new();
    let mut problems = Vec::new();
    for (action, spec) in configured {
        let Some((_, default)) = ACTIONS.iter().find(|(name, _)| name == action) else {
            let names: Vec<&str> = ACTIONS.iter().map(|(name, _)| *name).collect();
            problems.push(format!(
                "[keys] {action}: unknown (there are: {})",
                names.join(", ")
            ));
            continue;
        };
        let Some(key) = parse_key(spec) else {
            problems.push(format!(
                "[keys] {action}: '{spec}' is not a key (like ctrl+k, alt+up, f5)"
            ));
            continue;
        };
        // A plain letter would no longer be typeable.
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            && !matches!(key.code, KeyCode::F(_));
        if plain {
            problems.push(format!(
                "[keys] {action}: '{spec}' needs ctrl or alt, or an F key"
            ));
            continue;
        }
        // A key that already does something else would lose that: another
        // action's own key, one chosen above, or one the text field uses.
        let taken = ACTIONS
            .iter()
            .filter(|(name, _)| name != action)
            .filter_map(|(name, built_in)| Some((*name, parse_key(built_in)?)))
            .find(|(_, built_in)| same(built_in, &key))
            .map(|(name, _)| format!("is the key of {name}"))
            .or_else(|| {
                map.iter()
                    .any(|(chosen, _): &(KeyEvent, KeyEvent)| same(chosen, &key))
                    .then(|| "is chosen twice".to_owned())
            })
            .or_else(|| {
                [
                    "ctrl+a",
                    "ctrl+e",
                    "ctrl+u",
                    "ctrl+w",
                    "ctrl+v",
                    "ctrl+h",
                    "ctrl+left",
                    "ctrl+right",
                    "alt+left",
                    "alt+right",
                    // A word back, a word on, the word after deleted.
                    "alt+b",
                    "alt+f",
                    "alt+d",
                ]
                .iter()
                .filter_map(|editing| parse_key(editing))
                .any(|editing| same(&editing, &key))
                .then(|| "edits the text being written".to_owned())
            })
            // Kitty reports a clicked notification with keys that begin
            // with this one; it is held back until the next key says
            // which it was.
            .or_else(|| {
                parse_key("alt+]")
                    .is_some_and(|click| same(&click, &key))
                    .then(|| "is how a clicked notification is reported".to_owned())
            })
            .or_else(|| {
                FIXED
                    .iter()
                    .filter_map(|(fixed, does)| Some((parse_key(fixed)?, does)))
                    .find(|(fixed, _)| same(fixed, &key))
                    .map(|(_, does)| (*does).to_owned())
            });
        if let Some(taken) = taken {
            problems.push(format!("[keys] {action}: '{spec}' {taken}"));
            continue;
        }
        if let Some(default) = parse_key(default) {
            map.push((key, default));
        }
    }
    (map, problems)
}

/// The built-in key a pressed key stands for, if it is bound.
pub fn translate(map: &[(KeyEvent, KeyEvent)], key: KeyEvent) -> KeyEvent {
    map.iter()
        .find(|(bound, _)| same(bound, &key))
        .map(|(_, default)| KeyEvent::new(default.code, default.modifiers))
        .unwrap_or(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn altgr_types_and_a_capital_alt_letter_is_the_shortcut() {
        let key = |c, modifiers| KeyEvent::new(KeyCode::Char(c), modifiers);
        let ctrl_alt = KeyModifiers::CONTROL | KeyModifiers::ALT;
        assert_eq!(as_meant(key('@', ctrl_alt)), key('@', KeyModifiers::NONE));
        assert_eq!(as_meant(key('ą', ctrl_alt)), key('ą', KeyModifiers::NONE));
        // Ctrl+Alt with a letter is a key of its own.
        assert_eq!(as_meant(key('k', ctrl_alt)), key('k', ctrl_alt));
        let alt_shift = KeyModifiers::ALT | KeyModifiers::SHIFT;
        assert_eq!(as_meant(key('S', alt_shift)), key('s', KeyModifiers::ALT));
        assert_eq!(
            as_meant(key('S', KeyModifiers::ALT)),
            key('s', KeyModifiers::ALT)
        );
        assert_eq!(
            as_meant(key('S', KeyModifiers::SHIFT)),
            key('S', KeyModifiers::SHIFT)
        );
    }

    #[test]
    fn a_key_that_already_does_something_is_not_taken() {
        let configured = [
            ("search", "ctrl+k"),  // find_room's own
            ("emoji", "ctrl+u"),   // clears the text field
            ("theme", "alt+left"), // a word back
            ("accounts", "alt+a"),
            ("settings", "alt+A"), // the same key as accounts' new one
            ("format", "alt+f"),   // a word on
            ("unread", "alt+x"),
        ]
        .into_iter()
        .map(|(action, key)| (action.to_owned(), key.to_owned()))
        .collect();
        let (map, problems) = keymap(&configured);
        assert_eq!(map.len(), 2, "{problems:?}");
        assert_eq!(problems.len(), 5, "{problems:?}");
        assert!(problems.iter().any(|problem| problem.contains("find_room")));
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("'alt+f' edits"))
        );
    }

    #[test]
    fn the_keys_for_help_quitting_and_a_new_line_are_not_given_away() {
        let configured = [
            ("search", "alt+h"),
            ("emoji", "ctrl+c"),
            ("format", "alt+enter"),
            ("theme", "alt+t"),
        ]
        .into_iter()
        .map(|(action, key)| (action.to_owned(), key.to_owned()))
        .collect();
        let (map, problems) = keymap(&configured);
        assert_eq!(map.len(), 1, "{problems:?}");
        for said in [
            "'alt+h' opens the help",
            "'ctrl+c' quits",
            "'alt+enter' starts",
        ] {
            assert!(
                problems.iter().any(|problem| problem.contains(said)),
                "{said}: {problems:?}"
            );
        }
    }

    #[test]
    fn keys_are_read_as_written() {
        assert_eq!(
            parse_key("Ctrl+K"),
            Some(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL))
        );
        assert_eq!(
            parse_key("alt + up"),
            Some(KeyEvent::new(KeyCode::Up, KeyModifiers::ALT))
        );
        assert_eq!(
            parse_key("f5"),
            Some(KeyEvent::new(KeyCode::F(5), KeyModifiers::NONE))
        );
        assert_eq!(parse_key("f99"), None);
        assert_eq!(parse_key("ctrl+banana"), None);
    }

    #[test]
    fn a_bound_key_stands_for_the_built_in_one() {
        let configured = [
            ("search".to_owned(), "ctrl+s".to_owned()),
            ("settings".to_owned(), "f9".to_owned()),
            ("quit".to_owned(), "x".to_owned()),
            ("fly".to_owned(), "ctrl+y".to_owned()),
        ]
        .into_iter()
        .collect();
        let (map, problems) = keymap(&configured);
        assert_eq!(map.len(), 2);
        assert_eq!(problems.len(), 2, "{problems:?}");

        let pressed = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
        assert_eq!(
            translate(&map, pressed),
            KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL)
        );
        let other = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE);
        assert_eq!(translate(&map, other), other);
    }
}

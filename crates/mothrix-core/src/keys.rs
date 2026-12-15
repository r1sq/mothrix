// SPDX-License-Identifier: MPL-2.0

//! Keys: what each one does and where (everywhere, in the room list, in
//! the conversation, on the selected message), its built-in keys, and the
//! config's own (`[keys]`), which take the built-in ones' place. A key the
//! config names is no longer the built-in key of anything else where both
//! work, so it can be given away; `""` leaves one without a key.
//!
//! Keys are compared as their canonical names ([`canonical`]: "ctrl+k",
//! "alt+shift+left", "G"): the terminal turns them into its key presses,
//! the desktop GUI into its keymap's keystrokes ([`resolve`] for both).

use std::collections::BTreeMap;

use crate::config::Keys;

/// Where a key does what it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Wherever no dialog takes it first.
    Everywhere,
    RoomList,
    /// The conversation, also without a message selected.
    Conversation,
    /// The selected message.
    Message,
}

impl Place {
    pub fn heading(self) -> &'static str {
        match self {
            Self::Everywhere => "Everywhere",
            Self::RoomList => "In the room list",
            Self::Conversation => "In the conversation",
            Self::Message => "On the selected message",
        }
    }

    /// Whether a key of one place can be pressed where a key of the other
    /// is meant: everywhere is everywhere; the conversation and its
    /// selected message are one.
    pub fn meets(self, other: Self) -> bool {
        let scope = |place| match place {
            Self::Everywhere => 0,
            Self::RoomList => 1,
            Self::Conversation | Self::Message => 2,
        };
        self == Self::Everywhere || other == Self::Everywhere || scope(self) == scope(other)
    }
}

/// One thing a key can do: its name in the config, where, its built-in
/// keys, and what it does in words.
pub struct Binding {
    pub name: &'static str,
    pub place: Place,
    pub defaults: &'static [&'static str],
    pub does: &'static str,
}

const fn b(
    name: &'static str,
    place: Place,
    defaults: &'static [&'static str],
    does: &'static str,
) -> Binding {
    Binding {
        name,
        place,
        defaults,
        does,
    }
}

use Place::{Conversation as C, Everywhere as E, Message as M, RoomList as R};

#[rustfmt::skip]
pub const BINDINGS: &[Binding] = &[
    b("help", E, &["alt+h", "f1"], "this help (? too, where nothing is typed)"),
    b("quit", E, &["ctrl+q"], "quit (Ctrl+C too)"),
    b("find_room", E, &["ctrl+k"], "find a room by name"),
    b("search", E, &["ctrl+f"], "search messages"),
    b("settings", E, &["alt+s", "f2"], "settings"),
    b("accounts", E, &["alt+a", "f3"], "with several accounts: all of them, or one at a time"),
    b("unread", E, &["alt+u", "f4"], "only unread chats, or all"),
    b("emoji", E, &["alt+e", "f5"], "the emoji picker, for the message box"),
    b("format", E, &["alt+m", "f6"], "the format menu: bold, code, headings, lists … at the cursor"),
    b("room_info", E, &["alt+i"], "the room's info beside the conversation, or not"),
    b("theme", E, &["ctrl+t"], "the next theme"),
    b("paste", E, &["ctrl+v", "shift+insert"], "paste a picture or text from the clipboard"),
    b("previous_room", E, &["alt+up"], "the room above"),
    b("next_room", E, &["alt+down"], "the room below"),
    b("next_unread", E, &["alt+n"], "the next unread chat; while catching up (/catchup), the next chat of that pass"),
    b("switch_pane", E, &["tab"], "between the room list, the message box and the room info beside the conversation (with Shift the other way)"),
    b("scroll_up", E, &["pageup"], "scroll the conversation up"),
    b("scroll_down", E, &["pagedown"], "scroll the conversation down"),
    b("bottom", E, &["ctrl+end"], "to the newest message, from wherever the conversation is scrolled"),
    b("border_left", E, &["alt+shift+left"], "the room list's border to the left (the room info's, while it has the keys)"),
    b("border_right", E, &["alt+shift+right"], "the room list's border to the right (the room info's, while it has the keys)"),
    b("filter", R, &["/"], "find a room by name, among all chats (also in the unread view)"),
    b("pin", R, &["p"], "pin to the top, or unpin"),
    b("low_priority", R, &["l"], "low priority, or normal"),
    b("info", R, &["i"], "the room's info (beside the conversation where it is open)"),
    b("notifications", R, &["M"], "change its notifications"),
    b("unread_view", R, &["U"], "only unread chats, or all"),
    b("sort", R, &["s"], "sort: recent, name, unread first, your own order"),
    b("move_up", R, &["<"], "move the room up in its section (your own sections, in your own order; Shift+↑ too)"),
    b("move_down", R, &[">"], "move the room down in its section (Shift+↓ too)"),
    b("next_account", R, &["a"], "go through the accounts"),
    b("mix", R, &["m"], "rooms and people in one list, or two"),
    b("to_section", R, &["g"], "put the room into one of your sections"),
    b("sections", R, &["G"], "rename, reorder or remove your sections, or keep one in the unread view"),
    b("next_section", R, &["J"], "to the next section's header"),
    b("previous_section", R, &["K"], "to the previous section's header"),
    b("fold", R, &["z"], "fold the section the cursor is in; on its header (Enter too): unfold it again"),
    b("unfold_all", R, &["Z"], "unfold all"),
    b("newest", C, &["G", "end"], "back to the newest, nothing selected"),
    b("first_unread", C, &["u"], "the first new message"),
    b("to_message_box", C, &["i"], "back to the message box"),
    b("reply", M, &["r"], "reply (Enter too)"),
    b("react", M, &["a"], "react: then 1-9 your favourites, 0 all emoji"),
    b("edit", M, &["e"], "edit (your own)"),
    b("delete", M, &["d"], "delete (asks first)"),
    b("open", M, &["o"], "open the attachment or the link"),
    b("copy", M, &["c"], "copy the text"),
    b("select_text", M, &["v"], "copy part of it: arrows (Ctrl by words) with Shift mark, Enter copies (the word at the cursor where nothing is marked)"),
    b("copy_code", M, &["y"], "copy a code block (the text where there is none)"),
    b("expand", M, &["x"], "show a long message in full, or fold it; who reacted or read it"),
    b("pin_message", M, &["p"], "pin for everyone, or unpin"),
    b("forward", M, &["f"], "forward"),
    b("thread", M, &["t"], "open its thread, or start one"),
    b("edits", M, &["h"], "its earlier versions, where it was edited"),
    b("quoted", M, &["g"], "go to the message it replies to"),
    b("remind", M, &["m"], "remind me of it: in an hour, later today, tomorrow morning, next week (/reminders lists them)"),
    b("vote", M, &["b"], "vote in a poll: then 1-9 its answers"),
    b("end_poll", M, &["E"], "end your poll for everyone (asks first)"),
];

/// The binding named `name`.
pub fn named(name: &str) -> Option<&'static Binding> {
    BINDINGS.iter().find(|binding| binding.name == name)
}

/// Keys that keep what they do, wherever: (the key, what it does).
const FIXED: [(&str, &str); 4] = [
    ("ctrl+c", "quits"),
    ("alt+enter", "starts a new line"),
    ("backtab", "goes round the other way"),
    // Kitty reports a clicked notification with keys that begin with
    // this one; it is held back until the next key says which it was.
    ("alt+]", "is how a clicked notification is reported"),
];

/// Keys of the text field, which a key that works everywhere would take
/// from it.
const EDITING: [&str; 13] = [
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
];

/// Keys without Ctrl or Alt that may work everywhere: they type nothing.
const UNTYPED: [&str; 3] = ["tab", "pageup", "pagedown"];

/// The keys that move and open in a place, which stay as they are.
fn fixed_in(place: Place) -> &'static [&'static str] {
    match place {
        Place::Everywhere => &[],
        Place::RoomList => &[
            "up",
            "down",
            "j",
            "k",
            "enter",
            "esc",
            "shift+up",
            "shift+down",
        ],
        Place::Conversation | Place::Message => &[
            "up", "down", "j", "k", "enter", "esc", "0", "1", "2", "3", "4", "5", "6", "7", "8",
            "9",
        ],
    }
}

/// The keys with a name of their own.
const NAMED: [&str; 15] = [
    "up",
    "down",
    "left",
    "right",
    "tab",
    "backtab",
    "enter",
    "esc",
    "backspace",
    "delete",
    "insert",
    "pageup",
    "pagedown",
    "home",
    "end",
];

/// A key as written in the config (`ctrl+k`, `alt+up`, `f5`, `G`,
/// `shift+g`, the same, `ctrl+shift+p`, `+`) the one way it is compared
/// and saved: Ctrl, Alt and Shift in that order, a key's own name; a
/// character carries its own Shift (`shift+g` is `G`), and with Ctrl or
/// Alt it is lower case (terminals differ in the case they send).
pub fn canonical(spec: &str) -> Option<String> {
    let spec = spec.trim();
    // `+` alone, or at the end after another `+`: the key itself.
    let (rest, plus) = match spec.strip_suffix("++") {
        Some(rest) => (rest, true),
        None if spec == "+" => ("", true),
        None => (spec, false),
    };
    let (mut ctrl, mut alt, mut shift) = (false, false, false);
    let mut key: Option<String> = plus.then(|| "+".to_owned());
    let mut character = plus;
    for part in rest
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        let lower = part.to_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" | "meta" => alt = true,
            "shift" => shift = true,
            "space" => (key, character) = (Some(" ".to_owned()), true),
            named if NAMED.contains(&named) => (key, character) = (Some(lower.clone()), false),
            _ if lower.len() > 1 && lower.starts_with('f') => {
                let n: u8 = lower[1..].parse().ok().filter(|n| (1..=12).contains(n))?;
                (key, character) = (Some(format!("f{n}")), false);
            }
            // A letter keeps its case: `g` and `G` are two keys.
            _ if part.chars().count() == 1 => (key, character) = (Some(part.to_owned()), true),
            _ => return None,
        }
    }
    let mut key = key?;
    if character {
        key = if ctrl || alt {
            key.to_lowercase()
        } else if shift {
            key.to_uppercase()
        } else {
            key
        };
        shift = false;
    }
    if key == " " {
        key = "space".to_owned();
    }
    // Shift+Tab is a key of its own to the terminal (crossterm's
    // BackTab, which it reports with Shift or without).
    if key == "backtab" || (key == "tab" && shift) {
        (key, shift) = ("backtab".to_owned(), false);
    }
    let mut out = String::new();
    for (on, name) in [(ctrl, "ctrl+"), (alt, "alt+"), (shift, "shift+")] {
        if on {
            out.push_str(name);
        }
    }
    out.push_str(&key);
    Some(out)
}

/// A key as written in the config (canonical, see [`canonical`]) as the
/// screen shows it: "Ctrl+K", "Alt+↑", "F2", "G", "g". The terminal's
/// dialogs and help and the desktop's settings show keys alike.
pub fn label(spec: &str) -> String {
    let mut rest = spec;
    let mut label = String::new();
    for (prefix, name) in [("ctrl+", "Ctrl+"), ("alt+", "Alt+"), ("shift+", "Shift+")] {
        if let Some(after) = rest.strip_prefix(prefix).filter(|after| !after.is_empty()) {
            label.push_str(name);
            rest = after;
        }
    }
    let shortcut = label.starts_with("Ctrl+") || label.starts_with("Alt+");
    let key = match rest {
        "space" => "Space".to_owned(),
        "up" => "↑".to_owned(),
        "down" => "↓".to_owned(),
        "left" => "←".to_owned(),
        "right" => "→".to_owned(),
        "pageup" => "PgUp".to_owned(),
        "pagedown" => "PgDn".to_owned(),
        "backtab" => "Shift+Tab".to_owned(),
        character if character.chars().count() == 1 => match shortcut {
            true => character.to_uppercase(),
            false => character.to_owned(),
        },
        named => {
            let mut chars = named.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    };
    label.push_str(&key);
    label
}

/// Whether two keys as written are the same key.
fn same(a: &str, b: &str) -> bool {
    canonical(a).is_some_and(|a| canonical(b).as_deref() == Some(&a))
}

/// Why `key` (canonical) cannot be given to `binding`, if it cannot.
pub fn refused(binding: &Binding, key: &str) -> Option<String> {
    let is = |spec: &str| same(spec, key);
    if let Some((_, does)) = FIXED.iter().find(|(fixed, _)| is(fixed)) {
        return Some((*does).to_owned());
    }
    if fixed_in(binding.place).iter().any(|fixed| is(fixed)) {
        return Some(format!(
            "moves or opens {}",
            binding.place.heading().to_lowercase()
        ));
    }
    if binding.place != Place::Everywhere || binding.defaults.iter().any(|own| is(own)) {
        return None;
    }
    // Everywhere a key that types would no longer type.
    let name = key.rsplit_once('+').map_or(key, |(_, name)| name);
    let name = if name.is_empty() { "+" } else { name };
    let modified = key.starts_with("ctrl+") || key.starts_with("alt+");
    let function = name.len() > 1 && name.starts_with('f') && name[1..].parse::<u8>().is_ok();
    if !(modified || function || UNTYPED.iter().any(|untyped| is(untyped))) {
        return Some("needs Ctrl or Alt, or is an F key".to_owned());
    }
    if EDITING.iter().any(|editing| is(editing)) {
        return Some("edits the text being written".to_owned());
    }
    None
}

/// The keys of each of [`BINDINGS`] (canonical, in its order) that
/// `config` leaves, and what is wrong in it. A key named there is taken
/// from the built-in keys of anything it meets; one named twice where both
/// work stays with the first.
pub fn resolve(config: &BTreeMap<String, Keys>) -> (Vec<Vec<String>>, Vec<String>) {
    let mut problems = Vec::new();
    for name in config.keys() {
        if named(name).is_none() {
            problems.push(format!(
                "[keys] {name}: there is no such key (the settings' Keys name them)"
            ));
        }
    }
    // What the config names, where it names something.
    let mut chosen: Vec<Option<Vec<String>>> = vec![None; BINDINGS.len()];
    let holder = |chosen: &[Option<Vec<String>>], place: Place, key: &str| {
        BINDINGS
            .iter()
            .zip(chosen)
            .find(|(other, keys)| {
                other.place.meets(place)
                    && keys
                        .as_ref()
                        .is_some_and(|keys| keys.iter().any(|k| k == key))
            })
            .map(|(other, _)| other.name)
    };
    for (index, binding) in BINDINGS.iter().enumerate() {
        let Some(specs) = config.get(binding.name) else {
            continue;
        };
        let mut keys: Vec<String> = Vec::new();
        for spec in specs.specs() {
            let Some(key) = canonical(spec) else {
                problems.push(format!(
                    "[keys] {}: '{spec}' is not a key (like ctrl+k, alt+up, f5, g)",
                    binding.name
                ));
                continue;
            };
            let why = refused(binding, &key).or_else(|| {
                holder(&chosen, binding.place, &key)
                    .map(|name| format!("is chosen for {name} already"))
            });
            match why {
                Some(why) => problems.push(format!("[keys] {}: '{spec}' {why}", binding.name)),
                None if keys.contains(&key) => {}
                None => keys.push(key),
            }
        }
        chosen[index] = Some(keys);
    }
    let keys = BINDINGS
        .iter()
        .zip(&chosen)
        .map(|(binding, own)| match own {
            Some(keys) => keys.clone(),
            None => binding
                .defaults
                .iter()
                .filter_map(|spec| canonical(spec))
                .filter(|key| holder(&chosen, binding.place, key).is_none())
                .collect(),
        })
        .collect();
    (keys, problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_shown_as_the_screen_says_them() {
        for (spec, shown) in [
            ("ctrl+k", "Ctrl+K"),
            ("alt+up", "Alt+↑"),
            ("alt+shift+left", "Alt+Shift+←"),
            ("f2", "F2"),
            ("G", "G"),
            ("g", "g"),
            ("ctrl++", "Ctrl++"),
            ("+", "+"),
            ("space", "Space"),
            ("esc", "Esc"),
            ("pagedown", "PgDn"),
            ("backtab", "Shift+Tab"),
        ] {
            assert_eq!(label(spec), shown, "{spec}");
        }
    }

    #[test]
    fn keys_have_one_name_each() {
        assert_eq!(canonical(" Alt + S ").as_deref(), Some("alt+s"));
        assert_eq!(canonical("shift+g").as_deref(), Some("G"));
        // With Ctrl or Alt a character's Shift is not told apart.
        assert_eq!(canonical("ctrl+shift+P").as_deref(), Some("ctrl+p"));
        assert_eq!(
            canonical("shift+alt+Left").as_deref(),
            Some("alt+shift+left")
        );
        assert_eq!(canonical("ctrl++").as_deref(), Some("ctrl++"));
        assert_eq!(canonical("F5").as_deref(), Some("f5"));
        assert_eq!(canonical("space").as_deref(), Some("space"));
        assert_eq!(canonical("f13"), None);
        assert_eq!(canonical("hyper+x"), None);
        // Shift+Tab is the terminal's BackTab, whatever it is called.
        for spec in ["shift+tab", "Shift+Tab", "backtab", "shift+backtab"] {
            assert_eq!(canonical(spec).as_deref(), Some("backtab"), "{spec}");
        }
        assert_eq!(canonical("ctrl+shift+tab").as_deref(), Some("ctrl+backtab"));
        // And it keeps what it does.
        let search = named("search").unwrap();
        assert!(refused(search, "backtab").is_some());
    }

    #[test]
    fn the_desktop_and_the_terminal_get_the_same_keys_from_the_config() {
        let config: BTreeMap<String, Keys> =
            [("search".to_owned(), Keys::One("alt+s".into()))].into();
        let (keys, problems) = resolve(&config);
        assert!(problems.is_empty(), "{problems:?}");
        let of = |name: &str| &keys[BINDINGS.iter().position(|b| b.name == name).unwrap()];
        assert_eq!(of("search"), &["alt+s"]);
        // Taken from settings, which keeps its other key.
        assert_eq!(of("settings"), &["f2"]);
        assert_eq!(of("find_room"), &["ctrl+k"]);
    }
}

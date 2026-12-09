// SPDX-License-Identifier: MPL-2.0

//! Keys: what each one does and where (everywhere, in the room list, in
//! the conversation, on the selected message), its built-in keys, and the
//! config's own (`[keys]`), which take the built-in ones' place. A key the
//! config names is no longer the built-in key of anything else where both
//! work, so it can be given away; `""` leaves one without a key. The keys
//! dialog (`Keys` in the settings) changes them through [`bind`].

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mothrix_core::config::Keys;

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

/// Everything a key can be given to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Act {
    Help,
    Quit,
    FindRoom,
    Search,
    Settings,
    Accounts,
    Unread,
    Emoji,
    Format,
    RoomInfo,
    Theme,
    Paste,
    PreviousRoom,
    NextRoom,
    SwitchPane,
    ScrollUp,
    ScrollDown,
    BorderLeft,
    BorderRight,
    // The room list.
    Filter,
    Pin,
    LowPriority,
    Info,
    Notifications,
    UnreadView,
    Sort,
    MoveUp,
    MoveDown,
    NextAccount,
    Mix,
    ToSection,
    Sections,
    NextSection,
    PreviousSection,
    Fold,
    UnfoldAll,
    // The conversation.
    Newest,
    FirstUnread,
    ToMessageBox,
    // The selected message.
    Reply,
    React,
    Edit,
    Delete,
    Open,
    Copy,
    SelectText,
    CopyCode,
    Expand,
    PinMessage,
    Forward,
    Thread,
    Edits,
}

/// One thing a key can do: its name in the config, where, its built-in
/// keys, and what it does in words.
pub struct Binding {
    pub act: Act,
    pub name: &'static str,
    pub place: Place,
    pub defaults: &'static [&'static str],
    pub does: &'static str,
}

const fn b(
    act: Act,
    name: &'static str,
    place: Place,
    defaults: &'static [&'static str],
    does: &'static str,
) -> Binding {
    Binding {
        act,
        name,
        place,
        defaults,
        does,
    }
}

use Act as A;
use Place::{Conversation as C, Everywhere as E, Message as M, RoomList as R};

/// Every key that can be given to something else, in the order the help
/// and the keys dialog show them.
#[rustfmt::skip]
pub const BINDINGS: &[Binding] = &[
    b(A::Help, "help", E, &["alt+h", "f1"], "this help (? too, where nothing is typed)"),
    b(A::Quit, "quit", E, &["ctrl+q"], "quit (Ctrl+C too)"),
    b(A::FindRoom, "find_room", E, &["ctrl+k"], "find a room by name"),
    b(A::Search, "search", E, &["ctrl+f"], "search messages"),
    b(A::Settings, "settings", E, &["alt+s", "f2"], "settings"),
    b(A::Accounts, "accounts", E, &["alt+a", "f3"], "with several accounts: all of them, or one at a time"),
    b(A::Unread, "unread", E, &["alt+u", "f4"], "only unread chats, or all"),
    b(A::Emoji, "emoji", E, &["alt+e", "f5"], "the emoji picker, for the message box"),
    b(A::Format, "format", E, &["alt+m", "f6"], "the format menu: bold, code, headings, lists … at the cursor"),
    b(A::RoomInfo, "room_info", E, &["alt+i"], "the room's info beside the conversation, or not"),
    b(A::Theme, "theme", E, &["ctrl+t"], "the next theme"),
    b(A::Paste, "paste", E, &["ctrl+v"], "paste a picture or text from the clipboard"),
    b(A::PreviousRoom, "previous_room", E, &["alt+up"], "the room above"),
    b(A::NextRoom, "next_room", E, &["alt+down"], "the room below"),
    b(A::SwitchPane, "switch_pane", E, &["tab"], "between the room list, the message box and the room info beside the conversation (with Shift the other way)"),
    b(A::ScrollUp, "scroll_up", E, &["pageup"], "scroll the conversation up"),
    b(A::ScrollDown, "scroll_down", E, &["pagedown"], "scroll the conversation down"),
    b(A::BorderLeft, "border_left", E, &["alt+shift+left"], "the room list's border to the left (the room info's, while it has the keys)"),
    b(A::BorderRight, "border_right", E, &["alt+shift+right"], "the room list's border to the right (the room info's, while it has the keys)"),
    b(A::Filter, "filter", R, &["/"], "find a room by name, among all chats (also in the unread view)"),
    b(A::Pin, "pin", R, &["p"], "pin to the top, or unpin"),
    b(A::LowPriority, "low_priority", R, &["l"], "low priority, or normal"),
    b(A::Info, "info", R, &["i"], "the room's info (beside the conversation where it is open)"),
    b(A::Notifications, "notifications", R, &["M"], "change its notifications"),
    b(A::UnreadView, "unread_view", R, &["U"], "only unread chats, or all"),
    b(A::Sort, "sort", R, &["s"], "sort: recent, name, unread first, your own order"),
    b(A::MoveUp, "move_up", R, &["<"], "move the room up in its section (your own sections, in your own order; Shift+↑ too)"),
    b(A::MoveDown, "move_down", R, &[">"], "move the room down in its section (Shift+↓ too)"),
    b(A::NextAccount, "next_account", R, &["a"], "go through the accounts"),
    b(A::Mix, "mix", R, &["m"], "rooms and people in one list, or two"),
    b(A::ToSection, "to_section", R, &["g"], "put the room into one of your sections"),
    b(A::Sections, "sections", R, &["G"], "rename, reorder or remove your sections, or keep one in the unread view"),
    b(A::NextSection, "next_section", R, &["J"], "to the next section's header"),
    b(A::PreviousSection, "previous_section", R, &["K"], "to the previous section's header"),
    b(A::Fold, "fold", R, &["z"], "fold the section the cursor is in; on its header (Enter too): unfold it again"),
    b(A::UnfoldAll, "unfold_all", R, &["Z"], "unfold all"),
    b(A::Newest, "newest", C, &["G", "end"], "back to the newest, nothing selected"),
    b(A::FirstUnread, "first_unread", C, &["u"], "the first new message"),
    b(A::ToMessageBox, "to_message_box", C, &["i"], "back to the message box"),
    b(A::Reply, "reply", M, &["r"], "reply (Enter too)"),
    b(A::React, "react", M, &["a"], "react: then 1-9 your favourites, 0 all emoji"),
    b(A::Edit, "edit", M, &["e"], "edit (your own)"),
    b(A::Delete, "delete", M, &["d"], "delete (asks first)"),
    b(A::Open, "open", M, &["o"], "open the attachment or the link"),
    b(A::Copy, "copy", M, &["c"], "copy the text"),
    b(A::SelectText, "select_text", M, &["v"], "copy part of it: arrows (Ctrl by words) with Shift mark, Enter copies (the word at the cursor where nothing is marked)"),
    b(A::CopyCode, "copy_code", M, &["y"], "copy a code block (the text where there is none)"),
    b(A::Expand, "expand", M, &["x"], "show a long message in full, or fold it; who reacted or read it"),
    b(A::PinMessage, "pin_message", M, &["p"], "pin for everyone, or unpin"),
    b(A::Forward, "forward", M, &["f"], "forward"),
    b(A::Thread, "thread", M, &["t"], "open its thread, or start one"),
    b(A::Edits, "edits", M, &["h"], "its earlier versions, where it was edited"),
];

/// The binding of `act`.
pub fn binding(act: Act) -> &'static Binding {
    BINDINGS
        .iter()
        .find(|binding| binding.act == act)
        .expect("every act has a binding")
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

/// A key as written in the config: `ctrl+k`, `alt+up`, `f5`, `G`,
/// `shift+g` (the same), `ctrl+shift+p`, `+`.
pub fn parse_key(spec: &str) -> Option<KeyEvent> {
    let spec = spec.trim();
    // `+` alone, or at the end after another `+`: the key itself.
    let (rest, plus) = match spec.strip_suffix("++") {
        Some(rest) => (rest, true),
        None if spec == "+" => ("", true),
        None => (spec, false),
    };
    let mut modifiers = KeyModifiers::NONE;
    let mut code = plus.then_some(KeyCode::Char('+'));
    for part in rest
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        match part.to_lowercase().as_str() {
            "ctrl" | "control" => modifiers |= KeyModifiers::CONTROL,
            "alt" | "meta" => modifiers |= KeyModifiers::ALT,
            "shift" => modifiers |= KeyModifiers::SHIFT,
            "up" => code = Some(KeyCode::Up),
            "down" => code = Some(KeyCode::Down),
            "left" => code = Some(KeyCode::Left),
            "right" => code = Some(KeyCode::Right),
            "tab" => code = Some(KeyCode::Tab),
            "backtab" => code = Some(KeyCode::BackTab),
            "enter" => code = Some(KeyCode::Enter),
            "esc" => code = Some(KeyCode::Esc),
            "space" => code = Some(KeyCode::Char(' ')),
            "backspace" => code = Some(KeyCode::Backspace),
            "delete" => code = Some(KeyCode::Delete),
            "insert" => code = Some(KeyCode::Insert),
            "pageup" => code = Some(KeyCode::PageUp),
            "pagedown" => code = Some(KeyCode::PageDown),
            "home" => code = Some(KeyCode::Home),
            "end" => code = Some(KeyCode::End),
            lower if lower.len() > 1 && lower.starts_with('f') => {
                code = Some(KeyCode::F(
                    lower[1..].parse().ok().filter(|n| (1..=12).contains(n))?,
                ));
            }
            // A letter keeps its case: `g` and `G` are two keys.
            _ if part.chars().count() == 1 => code = part.chars().next().map(KeyCode::Char),
            _ => return None,
        }
    }
    Some(normal(KeyEvent::new(code?, modifiers)))
}

/// A character carries its own Shift: `shift+g` is `G`. With Ctrl or Alt
/// terminals differ in the case they send, so it is lower case there.
fn normal(mut key: KeyEvent) -> KeyEvent {
    if let KeyCode::Char(c) = key.code {
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            key.code = KeyCode::Char(c.to_ascii_lowercase());
        } else if key.modifiers.contains(KeyModifiers::SHIFT) {
            key.code = KeyCode::Char(c.to_ascii_uppercase());
        }
        key.modifiers.remove(KeyModifiers::SHIFT);
    }
    key
}

/// Whether two key presses are the same key.
pub fn same(a: &KeyEvent, b: &KeyEvent) -> bool {
    let relevant = KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT;
    let (a, b) = (normal(*a), normal(*b));
    a.code == b.code && (a.modifiers & relevant) == (b.modifiers & relevant)
}

/// A key as the config writes it: "ctrl+k", "alt+shift+left", "G".
pub fn spec(key: &KeyEvent) -> String {
    let key = normal(*key);
    let mut spec = String::new();
    for (modifier, name) in [
        (KeyModifiers::CONTROL, "ctrl+"),
        (KeyModifiers::ALT, "alt+"),
        (KeyModifiers::SHIFT, "shift+"),
    ] {
        if key.modifiers.contains(modifier) {
            spec.push_str(name);
        }
    }
    spec.push_str(&match key.code {
        KeyCode::Char(' ') => "space".to_owned(),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::F(n) => format!("f{n}"),
        other => format!("{other:?}").to_lowercase(),
    });
    spec
}

/// A key as the screen shows it: "Ctrl+K", "Alt+↑", "F2", "G", "g".
pub fn label(key: &KeyEvent) -> String {
    let key = normal(*key);
    let mut label = String::new();
    let shortcut = key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    for (modifier, name) in [
        (KeyModifiers::CONTROL, "Ctrl+"),
        (KeyModifiers::ALT, "Alt+"),
        (KeyModifiers::SHIFT, "Shift+"),
    ] {
        if key.modifiers.contains(modifier) {
            label.push_str(name);
        }
    }
    label.push_str(&match key.code {
        KeyCode::Char(' ') => "Space".to_owned(),
        KeyCode::Char(c) if shortcut => c.to_uppercase().to_string(),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::F(n) => format!("F{n}"),
        KeyCode::Up => "↑".to_owned(),
        KeyCode::Down => "↓".to_owned(),
        KeyCode::Left => "←".to_owned(),
        KeyCode::Right => "→".to_owned(),
        KeyCode::PageUp => "PgUp".to_owned(),
        KeyCode::PageDown => "PgDn".to_owned(),
        KeyCode::BackTab => "Shift+Tab".to_owned(),
        other => format!("{other:?}"),
    });
    label
}

/// Why `key` cannot be given to `binding`, if it cannot.
fn refused(binding: &Binding, key: &KeyEvent) -> Option<String> {
    let is = |spec: &str| parse_key(spec).is_some_and(|fixed| same(&fixed, key));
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
    let shortcut = key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        || matches!(key.code, KeyCode::F(_))
        || UNTYPED.iter().any(|untyped| is(untyped));
    if !shortcut {
        return Some("needs Ctrl or Alt, or is an F key".to_owned());
    }
    if EDITING.iter().any(|editing| is(editing)) {
        return Some("edits the text being written".to_owned());
    }
    None
}

/// The keys of everything: the built-in ones where the config says
/// nothing else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keymap {
    /// The keys of each of [`BINDINGS`], in its order.
    keys: Vec<Vec<KeyEvent>>,
}

impl Default for Keymap {
    fn default() -> Self {
        Self::of(&BTreeMap::new()).0
    }
}

impl Keymap {
    /// The keys `config` gives, and what is wrong in it. A key named
    /// there is taken from the built-in keys of anything it meets; one
    /// named twice where both work stays with the first.
    pub fn of(config: &BTreeMap<String, Keys>) -> (Self, Vec<String>) {
        let mut problems = Vec::new();
        for name in config.keys() {
            if !BINDINGS.iter().any(|binding| binding.name == name) {
                problems.push(format!(
                    "[keys] {name}: there is no such key (the settings' Keys name them)"
                ));
            }
        }
        // What the config names, where it names something.
        let mut chosen: Vec<Option<Vec<KeyEvent>>> = vec![None; BINDINGS.len()];
        let holder = |chosen: &[Option<Vec<KeyEvent>>], place: Place, key: &KeyEvent| {
            BINDINGS
                .iter()
                .zip(chosen)
                .find(|(other, keys)| {
                    other.place.meets(place)
                        && keys
                            .as_ref()
                            .is_some_and(|keys| keys.iter().any(|k| same(k, key)))
                })
                .map(|(other, _)| other.name)
        };
        for (index, binding) in BINDINGS.iter().enumerate() {
            let Some(specs) = config.get(binding.name) else {
                continue;
            };
            let mut keys: Vec<KeyEvent> = Vec::new();
            for spec in specs.specs() {
                let Some(key) = parse_key(spec) else {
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
                    None if keys.iter().any(|k| same(k, &key)) => {}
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
                    .filter_map(|spec| parse_key(spec))
                    .filter(|key| holder(&chosen, binding.place, key).is_none())
                    .collect(),
            })
            .collect();
        (Self { keys }, problems)
    }

    /// What `key` does in `place`, if anything.
    pub fn act(&self, place: Place, key: &KeyEvent) -> Option<Act> {
        BINDINGS
            .iter()
            .zip(&self.keys)
            .find(|(binding, keys)| binding.place == place && keys.iter().any(|k| same(k, key)))
            .map(|(binding, _)| binding.act)
    }

    /// Whether `key` is one of `act`'s.
    pub fn is(&self, act: Act, key: &KeyEvent) -> bool {
        self.keys(act).iter().any(|k| same(k, key))
    }

    /// The keys of `act`.
    pub fn keys(&self, act: Act) -> &[KeyEvent] {
        BINDINGS
            .iter()
            .position(|binding| binding.act == act)
            .map_or(&[], |index| &self.keys[index])
    }

    /// The keys of `act` as the screen shows them, "" for none.
    pub fn label(&self, act: Act) -> String {
        self.keys(act)
            .iter()
            .map(label)
            .collect::<Vec<_>>()
            .join("  ")
    }

    /// Its first key, the short way: "^F", "Alt+S", "p".
    pub fn short(&self, act: Act) -> Option<String> {
        self.keys(act).first().map(|key| {
            let label = label(key);
            match label.strip_prefix("Ctrl+") {
                Some(rest) => format!("^{rest}"),
                None => label,
            }
        })
    }
}

/// The keys of `act` changed to `keys` in `config`: the config as it then
/// is, and what lost a key to it. A key another one has where both work
/// is taken from it; one that cannot be given is refused, saying why.
pub fn bind(
    config: &BTreeMap<String, Keys>,
    act: Act,
    keys: &[KeyEvent],
) -> Result<(BTreeMap<String, Keys>, Vec<Act>), String> {
    let binding = binding(act);
    if let Some((key, why)) = keys
        .iter()
        .find_map(|key| refused(binding, key).map(|why| (key, why)))
    {
        return Err(format!("{} {why}.", label(key)));
    }
    let (before, _) = Keymap::of(config);
    let mut config = config.clone();
    // Taken from whatever the config gave it to.
    for other in BINDINGS {
        if other.act == act || !other.place.meets(binding.place) {
            continue;
        }
        let Some(specs) = config.get(other.name) else {
            continue;
        };
        let all = specs.specs();
        let kept: Vec<String> = all
            .iter()
            .filter(|spec| !parse_key(spec).is_some_and(|k| keys.iter().any(|key| same(&k, key))))
            .map(|spec| (*spec).to_owned())
            .collect();
        if kept.len() != all.len() {
            config.insert(other.name.to_owned(), Keys::of(kept));
        }
    }
    let built_in: Vec<KeyEvent> = binding
        .defaults
        .iter()
        .filter_map(|spec| parse_key(spec))
        .collect();
    let as_built =
        keys.len() == built_in.len() && keys.iter().zip(&built_in).all(|(a, b)| same(a, b));
    if as_built {
        config.remove(binding.name);
    } else {
        config.insert(
            binding.name.to_owned(),
            Keys::of(keys.iter().map(spec).collect()),
        );
    }
    let (after, problems) = Keymap::of(&config);
    let prefix = format!("[keys] {}:", binding.name);
    if let Some(problem) = problems.iter().find(|problem| problem.starts_with(&prefix)) {
        return Err(problem[prefix.len()..].trim().to_owned());
    }
    let lost = BINDINGS
        .iter()
        .filter(|other| other.act != act)
        .filter(|other| after.keys(other.act).len() < before.keys(other.act).len())
        .map(|other| other.act)
        .collect();
    Ok((config, lost))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(entries: &[(&str, &str)]) -> BTreeMap<String, Keys> {
        entries
            .iter()
            .map(|(name, spec)| ((*name).to_owned(), Keys::One((*spec).to_owned())))
            .collect()
    }

    fn key(spec: &str) -> KeyEvent {
        parse_key(spec).unwrap()
    }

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
    fn keys_are_read_as_written_and_a_letter_keeps_its_case() {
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
        assert_eq!(parse_key("G"), Some(KeyEvent::from(KeyCode::Char('G'))));
        assert_eq!(parse_key("shift+g"), parse_key("G"));
        assert_eq!(parse_key("+"), Some(KeyEvent::from(KeyCode::Char('+'))));
        assert_eq!(
            parse_key("ctrl++"),
            Some(KeyEvent::new(KeyCode::Char('+'), KeyModifiers::CONTROL))
        );
        assert_eq!(parse_key("f99"), None);
        assert_eq!(parse_key("ctrl+banana"), None);
        assert_eq!(parse_key("ctrl+"), None);
        // `g` and `G` are two keys; Shift from the terminal changes nothing.
        assert!(!same(&key("g"), &key("G")));
        assert!(same(
            &key("G"),
            &KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT)
        ));
        assert!(same(
            &key("ctrl+k"),
            &KeyEvent::new(KeyCode::Char('K'), KeyModifiers::CONTROL)
        ));
        assert!(!same(&key("alt+left"), &key("alt+shift+left")));
        for written in [
            "ctrl+k",
            "alt+shift+left",
            "G",
            "f5",
            "pageup",
            "/",
            "space",
        ] {
            assert_eq!(spec(&key(written)), written);
        }
        assert_eq!(label(&key("ctrl+k")), "Ctrl+K");
        assert_eq!(label(&key("G")), "G");
        assert_eq!(label(&key("g")), "g");
    }

    #[test]
    fn the_built_in_keys_where_the_config_says_nothing() {
        let keys = Keymap::default();
        assert_eq!(
            keys.act(Place::Everywhere, &key("ctrl+f")),
            Some(Act::Search)
        );
        assert_eq!(keys.act(Place::Everywhere, &key("f2")), Some(Act::Settings));
        assert_eq!(keys.act(Place::RoomList, &key("p")), Some(Act::Pin));
        assert_eq!(keys.act(Place::Message, &key("p")), Some(Act::PinMessage));
        assert_eq!(keys.act(Place::Conversation, &key("G")), Some(Act::Newest));
        assert_eq!(keys.act(Place::RoomList, &key("G")), Some(Act::Sections));
        assert_eq!(keys.act(Place::RoomList, &key("g")), Some(Act::ToSection));
        // Each built-in key can be given where it is: none meets another.
        let all = BINDINGS
            .iter()
            .map(|binding| {
                let defaults = binding.defaults.iter().map(|d| (*d).to_owned()).collect();
                (binding.name.to_owned(), Keys::Several(defaults))
            })
            .collect();
        let (every, problems) = Keymap::of(&all);
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(every, keys);
        let mut seen = std::collections::HashSet::new();
        assert!(
            BINDINGS.iter().all(|binding| seen.insert(binding.name)),
            "a name twice"
        );
    }

    #[test]
    fn a_key_of_its_own_takes_the_place_of_the_built_in_one() {
        let (keys, problems) = Keymap::of(&config(&[
            ("search", "ctrl+s"),
            ("theme", ""),
            ("pin", "P"),
        ]));
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(
            keys.act(Place::Everywhere, &key("ctrl+s")),
            Some(Act::Search)
        );
        // The built-in key is free: it does nothing now.
        assert_eq!(keys.act(Place::Everywhere, &key("ctrl+f")), None);
        assert_eq!(keys.label(Act::Theme), "");
        assert_eq!(keys.act(Place::RoomList, &key("p")), None);
        assert_eq!(keys.act(Place::RoomList, &key("P")), Some(Act::Pin));
        assert_eq!(keys.short(Act::Search).as_deref(), Some("^S"));
    }

    #[test]
    fn a_key_named_for_one_is_taken_from_the_built_in_keys_of_others() {
        let (keys, problems) = Keymap::of(&config(&[("search", "ctrl+k"), ("reply", "p")]));
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(
            keys.act(Place::Everywhere, &key("ctrl+k")),
            Some(Act::Search)
        );
        assert!(keys.keys(Act::FindRoom).is_empty());
        // Where they meet only: the room list keeps its `p`.
        assert_eq!(keys.act(Place::Message, &key("p")), Some(Act::Reply));
        assert!(keys.keys(Act::PinMessage).is_empty());
        assert_eq!(keys.act(Place::RoomList, &key("p")), Some(Act::Pin));
    }

    #[test]
    fn keys_that_cannot_be_given_say_why() {
        let (keys, problems) = Keymap::of(&config(&[
            ("emoji", "ctrl+u"),
            ("theme", "alt+left"),
            ("format", "alt+f"),
            ("quit", "x"),
            ("search", "ctrl+c"),
            ("settings", "alt+enter"),
            ("pin", "j"),
            ("reply", "1"),
            ("fly", "ctrl+y"),
            ("accounts", "alt+x"),
            ("unread", "alt+x"),
            ("scroll_up", "pagedown"),
        ]));
        assert_eq!(problems.len(), 10, "{problems:?}");
        for said in [
            "'ctrl+u' edits",
            "'alt+f' edits",
            "'x' needs Ctrl or Alt",
            "'ctrl+c' quits",
            "'alt+enter' starts a new line",
            "'j' moves or opens in the room list",
            "'1' moves or opens on the selected message",
            "fly: there is no such key",
            "unread: 'alt+x' is chosen for accounts",
        ] {
            assert!(
                problems.iter().any(|problem| problem.contains(said)),
                "{said}: {problems:?}"
            );
        }
        assert_eq!(
            keys.act(Place::Everywhere, &key("alt+x")),
            Some(Act::Accounts)
        );
        // PgUp and PgDn may change places.
        assert_eq!(
            keys.act(Place::Everywhere, &key("pagedown")),
            Some(Act::ScrollUp)
        );
    }

    #[test]
    fn the_dialog_takes_a_key_from_what_had_it_and_says_so() {
        let empty = BTreeMap::new();
        let (config, lost) = bind(&empty, Act::Search, &[key("ctrl+k")]).unwrap();
        assert_eq!(lost, [Act::FindRoom]);
        assert_eq!(config.get("search"), Some(&Keys::One("ctrl+k".into())));
        // Given back to find_room: taken from search's own.
        let (config, lost) = bind(&config, Act::FindRoom, &[key("ctrl+k")]).unwrap();
        assert_eq!(lost, [Act::Search]);
        assert_eq!(config.get("search"), Some(&Keys::One(String::new())));
        assert_eq!(config.get("find_room"), None, "as built in");
        // None, and refused keys.
        let (config, _) = bind(&config, Act::Theme, &[]).unwrap();
        assert_eq!(config.get("theme"), Some(&Keys::One(String::new())));
        assert_eq!(
            bind(&config, Act::Theme, &[key("x")]).unwrap_err(),
            "x needs Ctrl or Alt, or is an F key."
        );
        let (config, _) = bind(&config, Act::Reply, &[key("r"), key("R")]).unwrap();
        assert_eq!(
            config.get("reply"),
            Some(&Keys::Several(vec!["r".into(), "R".into()]))
        );
    }
}

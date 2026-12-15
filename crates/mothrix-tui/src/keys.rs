// SPDX-License-Identifier: MPL-2.0

//! Keys: what each one does and where (everywhere, in the room list, in
//! the conversation, on the selected message), its built-in keys, and the
//! config's own (`[keys]`), which take the built-in ones' place. A key the
//! config names is no longer the built-in key of anything else where both
//! work, so it can be given away; `""` leaves one without a key. The keys
//! dialog (`Keys` in the settings) changes them through [`bind`].

use std::collections::BTreeMap;
use std::sync::LazyLock;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mothrix_core::config::Keys;
pub use mothrix_core::keys::Place;
use mothrix_core::keys::{canonical, refused as refused_in_core};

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
    NextUnread,
    SwitchPane,
    ScrollUp,
    ScrollDown,
    Bottom,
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
    Quoted,
    Remind,
    Vote,
    EndPoll,
}

/// One thing a key can do (core's [`mothrix_core::keys::BINDINGS`]) and
/// what it is here.
pub struct Binding {
    pub act: Act,
    pub name: &'static str,
    pub place: Place,
    pub defaults: &'static [&'static str],
    pub does: &'static str,
    core: &'static mothrix_core::keys::Binding,
}

use Act as A;

/// What each of core's bindings is in the terminal.
fn act_named(name: &str) -> Act {
    match name {
        "help" => A::Help,
        "quit" => A::Quit,
        "find_room" => A::FindRoom,
        "search" => A::Search,
        "settings" => A::Settings,
        "accounts" => A::Accounts,
        "unread" => A::Unread,
        "emoji" => A::Emoji,
        "format" => A::Format,
        "room_info" => A::RoomInfo,
        "theme" => A::Theme,
        "paste" => A::Paste,
        "previous_room" => A::PreviousRoom,
        "next_room" => A::NextRoom,
        "next_unread" => A::NextUnread,
        "switch_pane" => A::SwitchPane,
        "scroll_up" => A::ScrollUp,
        "scroll_down" => A::ScrollDown,
        "bottom" => A::Bottom,
        "border_left" => A::BorderLeft,
        "border_right" => A::BorderRight,
        "filter" => A::Filter,
        "pin" => A::Pin,
        "low_priority" => A::LowPriority,
        "info" => A::Info,
        "notifications" => A::Notifications,
        "unread_view" => A::UnreadView,
        "sort" => A::Sort,
        "move_up" => A::MoveUp,
        "move_down" => A::MoveDown,
        "next_account" => A::NextAccount,
        "mix" => A::Mix,
        "to_section" => A::ToSection,
        "sections" => A::Sections,
        "next_section" => A::NextSection,
        "previous_section" => A::PreviousSection,
        "fold" => A::Fold,
        "unfold_all" => A::UnfoldAll,
        "newest" => A::Newest,
        "first_unread" => A::FirstUnread,
        "to_message_box" => A::ToMessageBox,
        "reply" => A::Reply,
        "react" => A::React,
        "edit" => A::Edit,
        "delete" => A::Delete,
        "open" => A::Open,
        "copy" => A::Copy,
        "select_text" => A::SelectText,
        "copy_code" => A::CopyCode,
        "expand" => A::Expand,
        "pin_message" => A::PinMessage,
        "forward" => A::Forward,
        "thread" => A::Thread,
        "edits" => A::Edits,
        "quoted" => A::Quoted,
        "remind" => A::Remind,
        "vote" => A::Vote,
        "end_poll" => A::EndPoll,
        other => panic!("no act for the key binding {other}"),
    }
}

/// Every binding, in core's order, with its act.
pub static BINDINGS: LazyLock<Vec<Binding>> = LazyLock::new(|| {
    mothrix_core::keys::BINDINGS
        .iter()
        .map(|core| Binding {
            act: act_named(core.name),
            name: core.name,
            place: core.place,
            defaults: core.defaults,
            does: core.does,
            core,
        })
        .collect()
});

/// The binding of `act`.
pub fn binding(act: Act) -> &'static Binding {
    BINDINGS
        .iter()
        .find(|binding| binding.act == act)
        .expect("every act has a binding")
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

/// `j` and `k` as the arrows ↓ and ↑, which they are in every list
/// where nothing is typed (the conversation, each dialog's rows); any
/// other key as it is. One place for it, so no list leaves them out.
pub fn as_arrow(mut key: KeyEvent) -> KeyEvent {
    key.code = match key.code {
        KeyCode::Char('j') => KeyCode::Down,
        KeyCode::Char('k') => KeyCode::Up,
        code => code,
    };
    key
}

/// A key as written in the config: `ctrl+k`, `alt+up`, `f5`, `G`,
/// `shift+g` (the same), `ctrl+shift+p`, `+` (read by core's
/// [`canonical`]).
pub fn parse_key(spec: &str) -> Option<KeyEvent> {
    let canonical = canonical(spec)?;
    let mut rest = canonical.as_str();
    let mut modifiers = KeyModifiers::NONE;
    for (prefix, modifier) in [
        ("ctrl+", KeyModifiers::CONTROL),
        ("alt+", KeyModifiers::ALT),
        ("shift+", KeyModifiers::SHIFT),
    ] {
        if rest.len() > prefix.len()
            && let Some(after) = rest.strip_prefix(prefix)
        {
            rest = after;
            modifiers |= modifier;
        }
    }
    let code = match rest {
        "space" => KeyCode::Char(' '),
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "tab" => KeyCode::Tab,
        "backtab" => KeyCode::BackTab,
        "enter" => KeyCode::Enter,
        "esc" => KeyCode::Esc,
        "backspace" => KeyCode::Backspace,
        "delete" => KeyCode::Delete,
        "insert" => KeyCode::Insert,
        "pageup" => KeyCode::PageUp,
        "pagedown" => KeyCode::PageDown,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        f if f.len() > 1 && f.starts_with('f') => KeyCode::F(f[1..].parse().ok()?),
        c if c.chars().count() == 1 => KeyCode::Char(c.chars().next()?),
        _ => return None,
    };
    Some(normal(KeyEvent::new(code, modifiers)))
}

/// A character carries its own Shift: `shift+g` is `G`. With Ctrl or Alt
/// terminals differ in the case they send, so it is lower case there.
fn normal(mut key: KeyEvent) -> KeyEvent {
    // Shift+Tab is BackTab, which terminals send with Shift or without.
    if key.code == KeyCode::BackTab {
        key.modifiers.remove(KeyModifiers::SHIFT);
    }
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

/// A key as the screen shows it: "Ctrl+K", "Alt+↑", "F2", "G", "g"
/// (core's words, as the desktop's settings have them).
pub fn label(key: &KeyEvent) -> String {
    mothrix_core::keys::label(&spec(key))
}

/// Why `key` cannot be given to `binding`, if it cannot (core's rule).
fn refused(binding: &Binding, key: &KeyEvent) -> Option<String> {
    refused_in_core(binding.core, &spec(key))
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
        let (keys, problems) = mothrix_core::keys::resolve(config);
        let keys = keys
            .iter()
            .map(|keys| keys.iter().filter_map(|key| parse_key(key)).collect())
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
    for other in BINDINGS.iter() {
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
        assert!(same(
            &key("ctrl+shift+tab"),
            &KeyEvent::new(
                KeyCode::BackTab,
                KeyModifiers::CONTROL | KeyModifiers::SHIFT
            )
        ));
        assert_eq!(
            spec(&KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)),
            "backtab"
        );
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
        assert_eq!(keys.act(Place::Message, &key("g")), Some(Act::Quoted));
        // Shift+Insert pastes too, as crossterm reports it (Omarchy's
        // "paste" sends it to the window).
        let shift_insert = KeyEvent::new(KeyCode::Insert, KeyModifiers::SHIFT);
        assert_eq!(keys.act(Place::Everywhere, &shift_insert), Some(Act::Paste));
        // Insert alone is left alone.
        let insert = KeyEvent::new(KeyCode::Insert, KeyModifiers::NONE);
        assert_eq!(keys.act(Place::Everywhere, &insert), None);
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

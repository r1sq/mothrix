// SPDX-License-Identifier: MPL-2.0

//! The preferences as rows of a settings page, alike in every front end:
//! each one's label, what to know before changing it, what it is now in
//! words, what it may become, and on which front end it shows. The
//! terminal's settings dialog and the app's screens only draw them; a
//! change names the row's key and one of the values it offers, and goes
//! through [`change`] (`ClientState::set_pref`), whoever makes it.
//!
//! A new preference is a field of `Prefs` and a [`Def`] in [`DEFS`] with
//! its words in [`row`]; or it is named in [`WITHOUT_ROW`]. The tests
//! hold every field to one or the other.

use serde::Serialize;
use serde_json::Value;

use crate::{
    model::Section,
    prefs::{Prefs, SortMode},
};

/// Where a row shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FrontEnd {
    Terminal,
    /// The desktop GUI (the nsh screens on Linux and Windows).
    Desktop,
    /// The iPhone app's nsh screens.
    Iphone,
}

use FrontEnd::{Desktop, Iphone, Terminal};

const EVERYWHERE: &[FrontEnd] = &[Terminal, Desktop, Iphone];
const SCREENS: &[FrontEnd] = &[Desktop, Iphone];
const COMPUTERS: &[FrontEnd] = &[Terminal, Desktop];

/// What a row is, apart from what it is now: the same at every call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Def {
    /// The preference a change names, as the config file spells it.
    pub key: &'static str,
    pub label: &'static str,
    /// What to know before changing it.
    pub note: Option<&'static str>,
    /// The heading it goes under on the app's screens.
    pub group: &'static str,
    pub on: &'static [FrontEnd],
}

const fn def(
    key: &'static str,
    label: &'static str,
    note: Option<&'static str>,
    group: &'static str,
    on: &'static [FrontEnd],
) -> Def {
    Def {
        key,
        label,
        note,
        group,
        on,
    }
}

const ROOM_LIST: &str = "Room list";
const MESSAGES: &str = "Messages";
const NOTIFICATIONS: &str = "Notifications";
const WRITING: &str = "Writing";
const CONNECTION: &str = "Connection";

/// Every row, in the order of the app's screens (the terminal has its
/// own order, with rows of its own between them).
pub const DEFS: &[Def] = &[
    def(
        "sort",
        "Room order",
        Some("Own: in your own sections as you moved the rooms, elsewhere recent first."),
        ROOM_LIST,
        EVERYWHERE,
    ),
    def(
        "avatars",
        "Beside each chat",
        Some(
            "Pictures: the room's, or in a direct chat the other person's; initials where there is none.",
        ),
        ROOM_LIST,
        SCREENS,
    ),
    def(
        "mixed_list",
        "Rooms and people",
        None,
        ROOM_LIST,
        EVERYWHERE,
    ),
    def(
        "spaces",
        "Spaces",
        Some("The rooms of a space listed under its name."),
        ROOM_LIST,
        EVERYWHERE,
    ),
    def(
        "unread_pinned",
        "Unread view",
        Some(
            "Pinned rooms in it too, read or not. Own sections are picked for it in their own list.",
        ),
        ROOM_LIST,
        EVERYWHERE,
    ),
    def(
        "room_list_width",
        "Room list width",
        Some("Also: drag its border, or Alt+Shift+← → in the room list."),
        ROOM_LIST,
        &[Terminal],
    ),
    def(
        "info_panel_width",
        "Room info beside",
        Some(
            "Alt+I or a click on the room's name opens it. Drag its border, or Alt+Shift+← → in it.",
        ),
        ROOM_LIST,
        &[Terminal],
    ),
    def("images", "Pictures", None, MESSAGES, &[Terminal]),
    def(
        "images",
        "Pictures",
        Some(
            "Those sent into a chat, and link previews' pictures; off, a picture is a file to open.",
        ),
        MESSAGES,
        SCREENS,
    ),
    def(
        "long_messages",
        "Long messages",
        Some("Folded after so many lines, with show more under them."),
        MESSAGES,
        EVERYWHERE,
    ),
    def(
        "room_events",
        "Join and leave messages",
        None,
        MESSAGES,
        EVERYWHERE,
    ),
    def(
        "read_receipts",
        "Read receipts",
        Some("Who read each message, only how many (for large rooms), or neither."),
        MESSAGES,
        EVERYWHERE,
    ),
    def(
        "typing_notices",
        "Typing notices",
        None,
        MESSAGES,
        EVERYWHERE,
    ),
    def(
        "link_previews",
        "Link previews",
        Some("Your server fetches the pages, so it learns the links (also from encrypted rooms)."),
        MESSAGES,
        EVERYWHERE,
    ),
    def(
        "double_tap_reaction",
        "Double tap reacts with",
        Some("An emoji, like 👍: a double tap on a message reacts with it (again: takes it back)."),
        MESSAGES,
        &[Iphone],
    ),
    def(
        "notifications",
        "Notifications",
        None,
        NOTIFICATIONS,
        EVERYWHERE,
    ),
    def(
        "notification_text",
        "Notifications show",
        Some(
            "The message: who wrote and its first line, also over a shared screen. Or only the room.",
        ),
        NOTIFICATIONS,
        // The iPhone's come from its notification extension, and iOS has
        // "Show Previews" for them.
        COMPUTERS,
    ),
    def("spellcheck", "Spell check", None, WRITING, EVERYWHERE),
    def(
        "spell_languages",
        "Spelling languages",
        Some(
            "The Hunspell dictionaries, by language and country, like de_DE, en_US. None: your system's language and US English.",
        ),
        WRITING,
        // The terminal chooses them in a dialog of its own, which also
        // downloads them; the iPhone spells by itself.
        &[Desktop],
    ),
    def(
        "languagetool_url",
        "LanguageTool server",
        Some("What you write is sent to this server to be checked. Empty: off."),
        WRITING,
        EVERYWHERE,
    ),
    def(
        "languagetool_languages",
        "LanguageTool languages",
        Some("Like: de, en. Other languages are then never assumed. Empty: any."),
        WRITING,
        EVERYWHERE,
    ),
    def(
        "languagetool_username",
        "LanguageTool user",
        Some("Only for the paid service (api.languagetoolplus.com): your e-mail."),
        WRITING,
        EVERYWHERE,
    ),
    def(
        "languagetool_api_key",
        "LanguageTool API key",
        Some("Only for the paid service: the API key from your account."),
        WRITING,
        EVERYWHERE,
    ),
    def(
        "proxy",
        "Proxy",
        Some("Only where there is no direct way out, like http://proxy:3128. From the next start."),
        CONNECTION,
        EVERYWHERE,
    ),
    def(
        "updates",
        "Updates",
        Some("GitHub sees where you ask from."),
        CONNECTION,
        // The iPhone app comes from the App Store.
        COMPUTERS,
    ),
];

/// The preferences no row changes, and why.
pub const WITHOUT_ROW: &[(&str, &str)] = &[
    (
        "unread_sections",
        "each own section's row (`OwnSections::rows`, `keep_section_unread`)",
    ),
    ("read_receipts_count", "part of the read receipts' row"),
    (
        "info_panel",
        "opened and closed where it is (Alt+I, a click on the room's name)",
    ),
];

/// The widths the terminal's room list and room info may have, in
/// columns.
pub const LIST_WIDTHS: (u16, u16) = (16, 60);
pub const PANEL_WIDTHS: (u16, u16) = (30, 80);

/// The lines after which a long message folds; 0: never.
const LONG_MESSAGE_LIMITS: [usize; 4] = [0, 8, 15, 30];

const IMAGE_MODES: [&str; 5] = ["auto", "kitty", "sixel", "blocks", "off"];

/// The row `key` of `front`, if it shows there.
pub fn def_of(key: &str, front: FrontEnd) -> Option<&'static Def> {
    DEFS.iter()
        .find(|def| def.key == key && def.on.contains(&front))
}

/// One row as a front end shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PrefRow {
    pub key: &'static str,
    pub label: &'static str,
    pub note: Option<&'static str>,
    pub group: &'static str,
    /// What it is now, in words.
    pub value: String,
    #[serde(flatten)]
    pub kind: Kind,
}

/// What a row may become, and what a change of it sends (as `value`,
/// with the row's key).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Kind {
    /// On or off: a change sends the other (`true`, `false`).
    Switch { on: bool },
    /// One of these: a change sends a choice's `value`.
    Choice { choices: Vec<Choice> },
    /// A number between `least` and `most`, which the terminal moves by
    /// `step`: a change sends the number.
    Number {
        number: i64,
        step: i64,
        least: i64,
        most: i64,
    },
    /// Typed: what the field starts with (empty for a secret, which is
    /// typed anew), what it shows while empty. A change sends the text
    /// as typed; a list's words apart by spaces or commas.
    Text {
        text: String,
        placeholder: &'static str,
        secret: bool,
        list: bool,
    },
}

/// A value a choice row may take.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Choice {
    /// What a change sends.
    pub value: Value,
    pub label: String,
    /// The value the row has now.
    pub current: bool,
}

/// The rows `front` shows, as `prefs` are now (`sections`: the own ones,
/// which the unread view's row names).
pub fn rows(prefs: &Prefs, sections: &[Section], front: FrontEnd) -> Vec<PrefRow> {
    DEFS.iter()
        .filter(|def| def.on.contains(&front))
        .map(|def| row(def, prefs, sections))
        .collect()
}

/// The row `key` of `front` as `prefs` are now.
pub fn row_of(key: &str, prefs: &Prefs, sections: &[Section], front: FrontEnd) -> Option<PrefRow> {
    def_of(key, front).map(|def| row(def, prefs, sections))
}

fn choices<T: PartialEq>(
    now: &T,
    all: impl IntoIterator<Item = (T, Value, String)>,
) -> (String, Kind) {
    let choices: Vec<Choice> = all
        .into_iter()
        .map(|(it, value, label)| Choice {
            value,
            label,
            current: it == *now,
        })
        .collect();
    let value = choices
        .iter()
        .find(|choice| choice.current)
        .map(|choice| choice.label.clone())
        .unwrap_or_default();
    (value, Kind::Choice { choices })
}

fn switch(on: bool, yes: &str, no: &str) -> (String, Kind) {
    (if on { yes } else { no }.to_owned(), Kind::Switch { on })
}

fn yes_no(on: bool, yes: &str, no: &str) -> (String, Kind) {
    choices(
        &on,
        [false, true].map(|it| (it, Value::Bool(it), if it { yes } else { no }.to_owned())),
    )
}

fn text(now: &str, empty: &str, placeholder: &'static str) -> (String, Kind) {
    (
        if now.is_empty() { empty } else { now }.to_owned(),
        Kind::Text {
            text: now.to_owned(),
            placeholder,
            secret: false,
            list: false,
        },
    )
}

fn list(now: &[String], empty: &str, placeholder: &'static str) -> (String, Kind) {
    let joined = now.join(", ");
    (
        if now.is_empty() { empty } else { &joined }.to_owned(),
        Kind::Text {
            text: joined.clone(),
            placeholder,
            secret: false,
            list: true,
        },
    )
}

fn width(now: u16, (least, most): (u16, u16)) -> Kind {
    Kind::Number {
        number: now.into(),
        step: 2,
        least: least.into(),
        most: most.into(),
    }
}

fn folded(lines: usize) -> String {
    match lines {
        0 => "shown in full".to_owned(),
        lines => format!("folded after {lines} lines"),
    }
}

/// The ways read receipts are shown: (shown, as a number), its value and
/// its words.
const RECEIPTS: [((bool, bool), &str, &str); 3] = [
    ((true, false), "names", "names"),
    ((true, true), "count", "how many"),
    ((false, false), "off", "hidden"),
];

fn row(def: &Def, prefs: &Prefs, sections: &[Section]) -> PrefRow {
    let (value, kind) = match def.key {
        "sort" => choices(
            &prefs.sort,
            [
                SortMode::Recent,
                SortMode::Name,
                SortMode::Unread,
                SortMode::Own,
            ]
            .map(|sort| (sort, Value::from(sort.label()), sort.label().to_owned())),
        ),
        "avatars" => choices(
            &prefs.avatars.as_str(),
            [
                ("pictures", "pictures"),
                ("initials", "initials"),
                ("off", "nothing"),
            ]
            .map(|(mode, label)| (mode, Value::from(mode), label.to_owned())),
        ),
        "mixed_list" => yes_no(prefs.mixed_list, "one list", "separate sections"),
        "spaces" => switch(prefs.spaces, "group the room list", "not used"),
        "unread_pinned" => {
            let (_, kind) = yes_no(
                prefs.unread_pinned,
                "also pinned rooms",
                "only unread chats",
            );
            (unread_view(prefs, sections), kind)
        }
        "room_list_width" => (
            format!("{} columns", prefs.room_list_width),
            width(prefs.room_list_width, LIST_WIDTHS),
        ),
        "info_panel_width" => (
            format!(
                "{} columns, {}",
                prefs.info_panel_width,
                if prefs.info_panel { "open" } else { "closed" }
            ),
            width(prefs.info_panel_width, PANEL_WIDTHS),
        ),
        "images" if def.on.contains(&Terminal) => choices(
            &prefs.images.as_str(),
            IMAGE_MODES.map(|mode| (mode, Value::from(mode), mode.to_owned())),
        ),
        "images" => switch(prefs.images != "off", "shown", "off"),
        "long_messages" => {
            let mut limits = LONG_MESSAGE_LIMITS.to_vec();
            // One written into the config by hand is among them while
            // it is the one set.
            if !limits.contains(&prefs.long_messages) {
                limits.push(prefs.long_messages);
                limits.sort_unstable();
            }
            choices(
                &prefs.long_messages,
                limits
                    .into_iter()
                    .map(|lines| (lines, Value::from(lines), folded(lines))),
            )
        }
        "room_events" => switch(prefs.room_events, "shown", "hidden"),
        "read_receipts" => choices(
            &(
                prefs.read_receipts,
                prefs.read_receipts && prefs.read_receipts_count,
            ),
            RECEIPTS.map(|(way, value, label)| (way, Value::from(value), label.to_owned())),
        ),
        "typing_notices" => switch(
            prefs.typing_notices,
            "others see when you write",
            "not sent",
        ),
        "link_previews" => switch(prefs.link_previews, "shown", "off"),
        "double_tap_reaction" => text(&prefs.double_tap_reaction, "nothing", "👍"),
        "notifications" => switch(prefs.notifications, "on", "off"),
        "notification_text" => yes_no(prefs.notification_text, "the message", "only the room"),
        "spellcheck" => switch(prefs.spellcheck, "on", "off"),
        "spell_languages" => list(
            &prefs.spell_languages,
            "your system's language and US English",
            "de_DE, en_US",
        ),
        "languagetool_url" => text(&prefs.languagetool_url, "not set", "https://lt.example.org"),
        "languagetool_languages" => list(
            &prefs.languagetool_languages,
            "any (detected)",
            "de-DE, en-US",
        ),
        "languagetool_username" => text(
            &prefs.languagetool_username,
            "none (not needed)",
            "you@example.org",
        ),
        // Never shown again once entered.
        "languagetool_api_key" => (
            if prefs.languagetool_api_key.is_empty() {
                "none (not needed)"
            } else {
                "set (hidden)"
            }
            .to_owned(),
            Kind::Text {
                text: String::new(),
                placeholder: "API key",
                secret: true,
                list: false,
            },
        ),
        "proxy" => text(
            &prefs.proxy,
            "none (direct)",
            "http://proxy:3128 or socks5://…",
        ),
        "updates" => switch(prefs.updates, "check daily", "off"),
        key => unreachable!("a row without words: {key}"),
    };
    PrefRow {
        key: def.key,
        label: def.label,
        note: def.note,
        group: def.group,
        value,
        kind,
    }
}

/// What the unread view lists besides what is unread.
fn unread_view(prefs: &Prefs, sections: &[Section]) -> String {
    let mut kept: Vec<&str> = Vec::new();
    if prefs.unread_pinned {
        kept.push("pinned");
    }
    // Own sections show in the mixed list only, and only those there.
    if prefs.mixed_list {
        kept.extend(
            sections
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

/// The same preferences with the row `key` (or any preference by its
/// name) given `value`: one a row offers, or what the config file would
/// hold. The read receipts' row takes its way ("names", "count", "off"),
/// the pictures' switch on or off (on: as they were, else "auto"), a
/// list typed text. The error says what is wrong; then nothing changed.
pub fn change(prefs: &Prefs, key: &str, value: Value) -> Result<Prefs, String> {
    match (key, &value) {
        ("read_receipts", Value::String(way)) => {
            let Some(((shown, count), _, _)) = RECEIPTS.iter().find(|(_, name, _)| name == way)
            else {
                return Err(format!("“read_receipts” cannot be {value}."));
            };
            prefs
                .with("read_receipts", Value::Bool(*shown))?
                .with("read_receipts_count", Value::Bool(*count))
        }
        ("images", Value::Bool(on)) => {
            let mode = match (on, prefs.images.as_str()) {
                (false, _) => "off",
                (true, "off") => "auto",
                (true, mode) => mode,
            };
            prefs.with("images", Value::from(mode))
        }
        ("spell_languages" | "languagetool_languages", Value::String(typed)) => {
            let words: Vec<Value> = typed
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|word| !word.is_empty())
                .map(Value::from)
                .collect();
            prefs.with(key, Value::Array(words))
        }
        _ => prefs.with(key, value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_front_end() -> [FrontEnd; 3] {
        [Terminal, Desktop, Iphone]
    }

    #[test]
    fn every_preference_has_a_row_or_says_why_not() {
        let Value::Object(fields) = serde_json::to_value(Prefs::default()).unwrap() else {
            panic!("preferences are an object");
        };
        for name in fields.keys() {
            let rows = DEFS.iter().filter(|def| def.key == name).count();
            let without = WITHOUT_ROW.iter().any(|(without, _)| without == name);
            assert!(
                rows > 0 || without,
                "{name} has no row and is not said to need none"
            );
            assert!(
                !(rows > 0 && without),
                "{name} has a row and is said to need none"
            );
        }
        for def in DEFS {
            assert!(fields.contains_key(def.key), "{} is no preference", def.key);
        }
        // No front end has two rows of one key.
        for front in every_front_end() {
            let keys: Vec<&str> = rows(&Prefs::default(), &[], front)
                .iter()
                .map(|row| row.key)
                .collect();
            let mut once = keys.clone();
            once.dedup();
            assert_eq!(keys, once, "{front:?}");
        }
    }

    #[test]
    fn each_front_end_has_its_rows() {
        let keys = |front| -> Vec<&str> {
            rows(&Prefs::default(), &[], front)
                .iter()
                .map(|row| row.key)
                .collect()
        };
        let terminal = keys(Terminal);
        let desktop = keys(Desktop);
        let iphone = keys(Iphone);
        // The terminal's widths, the screens' pictures beside a chat.
        assert!(terminal.contains(&"room_list_width") && !desktop.contains(&"room_list_width"));
        assert!(!terminal.contains(&"avatars") && iphone.contains(&"avatars"));
        // What the iPhone does by itself, or the App Store does for it.
        for key in ["notification_text", "updates", "spell_languages"] {
            assert!(desktop.contains(&key) && !iphone.contains(&key), "{key}");
        }
        // The terminal chooses its dictionaries in a dialog of its own.
        assert!(!terminal.contains(&"spell_languages"));
        // Pictures: the terminal's ways of drawing them, the screens' on
        // or off.
        let images = |front| {
            row_of("images", &Prefs::default(), &[], front)
                .unwrap()
                .kind
        };
        assert!(matches!(images(Terminal), Kind::Choice { choices } if choices.len() == 5));
        assert!(matches!(images(Iphone), Kind::Switch { on: true }));
    }

    #[test]
    fn every_value_a_row_offers_is_what_it_then_has() {
        let sections = [Section {
            name: "Family".into(),
            rooms: vec!["!a".into()],
        }];
        for front in every_front_end() {
            for start in rows(&Prefs::default(), &sections, front) {
                let key = start.key;
                let now = |prefs: &Prefs| row_of(key, prefs, &sections, front).unwrap();
                match &start.kind {
                    Kind::Switch { on } => {
                        let prefs = change(&Prefs::default(), key, Value::Bool(!on)).unwrap();
                        let after = now(&prefs);
                        assert_eq!(after.kind, Kind::Switch { on: !on }, "{key}");
                        assert_ne!(after.value, start.value, "{key}");
                        let back = change(&prefs, key, Value::Bool(*on)).unwrap();
                        assert_eq!(back, Prefs::default(), "{key}");
                    }
                    Kind::Choice { choices } => {
                        assert_eq!(
                            choices.iter().filter(|choice| choice.current).count(),
                            1,
                            "{key}"
                        );
                        for choice in choices {
                            let prefs =
                                change(&Prefs::default(), key, choice.value.clone()).unwrap();
                            let Kind::Choice { choices: after } = now(&prefs).kind else {
                                panic!("{key} is no choice any more");
                            };
                            let current: Vec<&str> = after
                                .iter()
                                .filter(|it| it.current)
                                .map(|it| it.label.as_str())
                                .collect();
                            assert_eq!(current, [choice.label.as_str()], "{key}");
                        }
                    }
                    Kind::Number {
                        number,
                        step,
                        least,
                        most,
                    } => {
                        assert!((least..=most).contains(&number), "{key}");
                        let to = (number + step).min(*most);
                        let prefs = change(&Prefs::default(), key, Value::from(to)).unwrap();
                        assert!(
                            matches!(now(&prefs).kind, Kind::Number { number, .. } if number == to),
                            "{key}"
                        );
                    }
                    Kind::Text { secret, list, .. } => {
                        let typed = match key {
                            _ if *list => "de-DE, en-US",
                            // An emoji, or nothing.
                            "double_tap_reaction" => "👍",
                            _ => "typed",
                        };
                        let prefs = change(&Prefs::default(), key, Value::from(typed)).unwrap();
                        let after = now(&prefs);
                        let Kind::Text { text, .. } = after.kind else {
                            panic!("{key} is no text any more");
                        };
                        if *secret {
                            assert_eq!((text.as_str(), after.value.as_str()), ("", "set (hidden)"));
                        } else {
                            assert_eq!((text.as_str(), after.value.as_str()), (typed, typed));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_double_tap_reacts_with_one_emoji_or_nothing() {
        let prefs = change(&Prefs::default(), "double_tap_reaction", "❤️".into()).unwrap();
        assert_eq!(prefs.double_tap_reaction, "❤️");
        assert!(change(&prefs, "double_tap_reaction", "love".into()).is_err());
        assert!(change(&prefs, "double_tap_reaction", "👍👍".into()).is_err());
        let off = change(&prefs, "double_tap_reaction", "".into()).unwrap();
        assert_eq!(off.double_tap_reaction, "");
        assert_eq!(Prefs::default().double_tap_reaction, "");
    }

    #[test]
    fn read_receipts_are_one_of_three_ways() {
        let receipts = |prefs: &Prefs| (prefs.read_receipts, prefs.read_receipts_count);
        let count = change(&Prefs::default(), "read_receipts", "count".into()).unwrap();
        assert_eq!(receipts(&count), (true, true));
        // Hidden is hidden: no count without receipts.
        let off = change(&count, "read_receipts", "off".into()).unwrap();
        assert_eq!(receipts(&off), (false, false));
        assert!(change(&off, "read_receipts", "some".into()).is_err());
        // A switch of its own still goes (the classic screens send one).
        assert!(
            change(&off, "read_receipts", true.into())
                .unwrap()
                .read_receipts
        );
    }

    #[test]
    fn the_pictures_switch_keeps_the_way_they_are_drawn() {
        let kitty = change(&Prefs::default(), "images", "kitty".into()).unwrap();
        assert_eq!(
            change(&kitty, "images", true.into()).unwrap().images,
            "kitty"
        );
        let off = change(&kitty, "images", false.into()).unwrap();
        assert_eq!(off.images, "off");
        assert_eq!(change(&off, "images", true.into()).unwrap().images, "auto");
    }

    #[test]
    fn long_messages_fold_after_the_terminal_s_limits_or_one_set_by_hand() {
        let limits = |prefs: &Prefs| -> Vec<Value> {
            match row_of("long_messages", prefs, &[], Iphone).unwrap().kind {
                Kind::Choice { choices } => choices.into_iter().map(|it| it.value).collect(),
                _ => Vec::new(),
            }
        };
        assert_eq!(limits(&Prefs::default()), [0, 8, 15, 30].map(Value::from));
        let five = change(&Prefs::default(), "long_messages", 5.into()).unwrap();
        assert_eq!(limits(&five), [0, 5, 8, 15, 30].map(Value::from));
        assert_eq!(
            row_of("long_messages", &five, &[], Terminal).unwrap().value,
            "folded after 5 lines"
        );
    }

    #[test]
    fn the_unread_view_names_what_it_lists_besides() {
        let sections = [Section {
            name: "Family".into(),
            rooms: vec!["!a".into()],
        }];
        let mut prefs = Prefs::default();
        let value = |prefs: &Prefs| {
            row_of("unread_pinned", prefs, &sections, Desktop)
                .unwrap()
                .value
        };
        assert_eq!(value(&prefs), "only unread chats");
        prefs.unread_pinned = true;
        prefs.unread_sections = vec!["Family".into()];
        assert_eq!(value(&prefs), "also pinned");
        prefs.mixed_list = true;
        assert_eq!(value(&prefs), "also pinned, Family");
    }
}

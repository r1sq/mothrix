// SPDX-License-Identifier: MPL-2.0
//
// The engine's lines: what the screens write to its stdin (`Input`), and
// what it writes to stdout of its own (`Output`), besides the View's
// events, which leave as `Mothrix` makes them.

use mothrix_ffi::cleaned::{Cleaned, shown};
use serde::{Deserialize, Serialize};

/// A line from the screens.
#[derive(Debug, PartialEq)]
pub enum Input {
    /// Everything again, as a snapshot.
    Refresh,
    /// The window gained (true) or lost the focus: whether a room's news
    /// is notified (not the one being read).
    Focus(bool),
    /// The notification of this room (shown by nsh) was clicked.
    Clicked(String),
    /// The system's file dialog, for what is said.
    Pick(Pick),
    /// Install the newest release (`{"type": "update"}`, `updates.rs`).
    Update,
    /// An action, as the iPhone app sends them (`{"type": "send", …}`):
    /// `Mothrix::act` reads it.
    Act(String),
    /// A line that is not done, with what the user is told: an action
    /// that names a file on this computer (`upload_path`, `set_avatar`
    /// with a `path`, `send_voice`), which only the engine's file dialog
    /// gives ([`Pick::action`]), so that the screens cannot send any file
    /// the user can read; and a line that is not a JSON object, which
    /// serde would read as an action too (an array, its fields in order)
    /// without the kind being seen here.
    Refused(String),
}

/// The View's `{"type": "notify", "room", "title", "body"}`: a room's
/// news, with what a notification says of it.
#[derive(Debug, Deserialize, PartialEq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct Notification {
    pub room: String,
    pub title: String,
    pub body: String,
}

/// The notification an event of the View asks for, if it is one. (On
/// Linux the engine shows it itself, and the screens never see it.)
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn notification(event: &str) -> Option<Notification> {
    // The kind comes first in what the View writes: most events are
    // told apart without being read.
    if !event.starts_with(r#"{"type":"notify""#) {
        return None;
    }
    serde_json::from_str(event).ok()
}

/// `{"type": "pick", "what": …}`: a file or picture to send into the
/// conversation the screens showed (`in_room`, `in_thread`, which every
/// action carries), or a new picture for a room (`room`) or else for an
/// account (`account`).
#[derive(Debug, Default, Deserialize, PartialEq)]
pub struct Pick {
    #[serde(default)]
    pub what: What,
    pub room: Option<String>,
    #[serde(default)]
    pub account: usize,
    pub in_room: Option<String>,
    pub in_thread: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum What {
    #[default]
    File,
    Photo,
    Avatar,
}

impl Pick {
    /// The action for what was picked (at `path`), as `Mothrix::act`
    /// takes it.
    pub fn action(&self, path: &str) -> String {
        let action = match self.what {
            What::Avatar => serde_json::json!({
                "type": "set_avatar",
                "account": self.account,
                "room": self.room,
                "path": path,
            }),
            What::File | What::Photo => serde_json::json!({
                "type": "upload_path",
                "path": path,
                "in_room": self.in_room,
                "in_thread": self.in_thread,
            }),
        };
        action.to_string()
    }
}

/// Only the kind of a JSON line, without reading the rest into memory (an
/// action can carry a whole file).
#[derive(Deserialize)]
struct Kind<'a> {
    #[serde(rename = "type", borrow)]
    kind: std::borrow::Cow<'a, str>,
}

/// Whether an action names a file by its path, without reading it.
#[derive(Deserialize)]
struct Path {
    path: Option<serde::de::IgnoredAny>,
}

/// What a line from the screens says; nothing for an empty one.
pub fn parse(line: &str) -> Option<Input> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    if line == "refresh" {
        return Some(Input::Refresh);
    }
    if let Some(focused) = line.strip_prefix("focus ") {
        return Some(Input::Focus(focused == "true"));
    }
    // The room's key as JSON: a server names its rooms, and a line break
    // in a bare key would be the next line, read as an action.
    if let Some(room) = line.strip_prefix("clicked ") {
        return serde_json::from_str(room).ok().map(Input::Clicked);
    }
    // Only an object is read for its kind: serde takes an action written
    // as an array too (`["set_avatar", 0, null, "/x.png"]`), whose kind
    // `Kind` does not see.
    if !line.starts_with('{') {
        return Some(Input::Refused(
            "Not done: an action is a JSON object.".to_owned(),
        ));
    }
    let kind = serde_json::from_str::<Kind>(line).map(|kind| kind.kind);
    match kind.as_deref() {
        Ok("update") => return Some(Input::Update),
        Ok("pick") => {
            if let Ok(pick) = serde_json::from_str(line) {
                return Some(Input::Pick(pick));
            }
        }
        Ok(kind @ ("upload_path" | "send_voice")) => return Some(Input::Refused(by_dialog(kind))),
        Ok(kind @ "set_avatar")
            if serde_json::from_str::<Path>(line).map_or(true, |named| named.path.is_some()) =>
        {
            return Some(Input::Refused(by_dialog(kind)));
        }
        _ => {}
    }
    Some(Input::Act(line.to_owned()))
}

/// Why an action of this kind that names a file is not done.
fn by_dialog(kind: &str) -> String {
    format!("Not done ({kind}): a file is chosen in the file dialog.")
}

/// What the engine writes to stdout itself, as the View's events are
/// written (`{"type": …}`). Words that may come from outside (an error
/// of the network, of the system) are `Cleaned`, as the View's are.
#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Output {
    /// A line for the user.
    Notice { text: Cleaned<String> },
    /// Bring the window forward (its notification was clicked).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Raise,
    /// Which mothrix this is ("0.2.0", with the commit for a build that
    /// is not the release), and where its source is: the settings'
    /// About, as the iPhone's host answers it.
    About { version: String, source: String },
}

impl Output {
    /// A line for the user, its words cleaned.
    pub fn notice(text: impl Into<String>) -> Self {
        Self::Notice {
            text: shown(text.into()),
        }
    }

    /// This program's version and source.
    pub fn about() -> Self {
        Self::About {
            version: mothrix_ffi::mothrix_version(),
            source: mothrix_ffi::mothrix_repository(),
        }
    }

    pub fn json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screens_lines_are_read() {
        assert_eq!(parse("  "), None);
        assert_eq!(parse("refresh"), Some(Input::Refresh));
        assert_eq!(parse(r#"{"type": "update"}"#), Some(Input::Update));
        assert_eq!(parse("focus true"), Some(Input::Focus(true)));
        assert_eq!(parse("focus false"), Some(Input::Focus(false)));
        assert_eq!(
            parse(r#"clicked "work/!b""#),
            Some(Input::Clicked("work/!b".into()))
        );
        // An action, also when its text speaks of picking.
        let send = r#"{"text": "\"pick\" one", "type": "send", "in_room": "!a"}"#;
        assert_eq!(parse(send), Some(Input::Act(send.into())));
    }

    #[test]
    fn a_file_by_its_path_comes_only_from_the_file_dialog() {
        for line in [
            r#"{"type": "upload_path", "path": "/home/me/.ssh/id_ed25519", "in_room": "!a"}"#,
            r#"{"type": "set_avatar", "account": 0, "path": "/home/me/.ssh/id_ed25519"}"#,
            r#"{"type": "send_voice", "path": "/etc/passwd", "duration_ms": 1, "waveform": []}"#,
        ] {
            assert!(matches!(parse(line), Some(Input::Refused(_))), "{line}");
        }
        // serde reads an action written as an array too, its fields in
        // order, and `Kind` sees no kind in it.
        for line in [
            r#"["set_avatar",null,"/x.png"]"#,
            r#"["set_avatar", 0, null, "", "/home/me/x.jpg"]"#,
            r#"["upload_path", "/home/me/.ssh/id_ed25519", null]"#,
            r#"["send_voice", "/etc/passwd", 1, []]"#,
            r#"  ["upload_path", "/etc/passwd"]"#,
            r#""upload_path""#,
            "42",
        ] {
            assert_eq!(
                parse(line),
                Some(Input::Refused(
                    "Not done: an action is a JSON object.".into()
                )),
                "{line}"
            );
        }
        // A second kind is no action (serde refuses it as `Mothrix::act`
        // reads it), whichever comes first.
        let twice = r#"{"type": "send", "type": "upload_path", "path": "/etc/passwd"}"#;
        assert_eq!(parse(twice), Some(Input::Act(twice.into())));
        // A picture the screens read themselves is theirs to send.
        let picture =
            r#"{"type": "set_avatar", "account": 0, "data": "iVBORw0KGgo=", "path": null}"#;
        assert_eq!(parse(picture), Some(Input::Act(picture.into())));
    }

    #[test]
    fn what_is_picked_goes_where_it_was_meant() {
        let Some(Input::Pick(file)) =
            parse(r#"{"what": "file", "type": "pick", "in_room": "!a", "in_thread": "$t"}"#)
        else {
            panic!("not a pick");
        };
        let action: serde_json::Value = serde_json::from_str(&file.action("/f.pdf")).unwrap();
        assert_eq!(
            action,
            serde_json::json!({
                "type": "upload_path",
                "path": "/f.pdf",
                "in_room": "!a",
                "in_thread": "$t",
            })
        );
        let Some(Input::Pick(avatar)) =
            parse(r#"{"type": "pick", "what": "avatar", "account": 1, "in_room": "!a"}"#)
        else {
            panic!("not a pick");
        };
        let action: serde_json::Value = serde_json::from_str(&avatar.action("/me.png")).unwrap();
        assert_eq!(
            action,
            serde_json::json!({
                "type": "set_avatar",
                "account": 1,
                "room": null,
                "path": "/me.png",
            })
        );
    }

    #[test]
    fn a_notification_is_told_from_the_view_s_other_events() {
        // As the View writes it (its test
        // `a_notification_s_event_names_its_kind_first` keeps it so).
        let json = r#"{"type":"notify","room":"work/!b","title":"Standup","body":"Amy: Lunch?"}"#;
        assert_eq!(
            notification(json),
            Some(Notification {
                room: "work/!b".into(),
                title: "Standup".into(),
                body: "Amy: Lunch?".into(),
            })
        );
        assert_eq!(notification(&Output::Raise.json()), None);
        // A message that only speaks of one.
        assert_eq!(
            notification(r#"{"type":"notice","text":"{\"type\":\"notify\"}"}"#),
            None
        );
    }

    #[test]
    fn the_engines_own_lines_are_events_too() {
        assert_eq!(Output::Raise.json(), r#"{"type":"raise"}"#);
        assert_eq!(
            Output::notice("x").json(),
            r#"{"type":"notice","text":"x"}"#
        );
        // What the network said, with what would turn it around or drive
        // what prints it: cleaned.
        assert_eq!(
            Output::notice("no\u{202e} answer\u{1b}[2J").json(),
            r#"{"type":"notice","text":"no answer[2J"}"#
        );
        let about: serde_json::Value = serde_json::from_str(&Output::about().json()).unwrap();
        assert_eq!(about["type"], "about");
        assert_eq!(about["version"], mothrix_ffi::mothrix_version());
        assert_eq!(about["source"], env!("CARGO_PKG_REPOSITORY"));
    }
}

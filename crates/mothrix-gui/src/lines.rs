// SPDX-License-Identifier: MPL-2.0
//
// The engine's lines: what the screens write to its stdin (`Input`), and
// what it writes to stdout of its own (`Output`), besides the View's
// events, which leave as `Mothrix` makes them.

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
    /// Show a notification (Linux: the engine shows them; see `notify`).
    Notify(Notification),
    /// The system's file dialog, for what is said.
    Pick(Pick),
    /// An action, as the iPhone app sends them (`{"type": "send", …}`):
    /// `Mothrix::act` reads it.
    Act(String),
}

/// `notify {"room", "title", "body"}`.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Notification {
    pub room: String,
    #[serde(default = "mothrix")]
    pub title: String,
    #[serde(default)]
    pub body: String,
}

fn mothrix() -> String {
    "mothrix".to_owned()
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

/// What a line from the screens says; nothing for an empty one or a
/// `notify` that cannot be read.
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
    if let Some(asked) = line.strip_prefix("notify ") {
        return serde_json::from_str(asked).ok().map(Input::Notify);
    }
    if serde_json::from_str::<Kind>(line).is_ok_and(|kind| kind.kind == "pick")
        && let Ok(pick) = serde_json::from_str(line)
    {
        return Some(Input::Pick(pick));
    }
    Some(Input::Act(line.to_owned()))
}

/// What the engine writes to stdout itself, as the View's events are
/// written (`{"type": …}`).
#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Output {
    /// A line for the user.
    Notice { text: String },
    /// Bring the window forward (its notification was clicked).
    Raise,
}

impl Output {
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
        assert_eq!(parse("focus true"), Some(Input::Focus(true)));
        assert_eq!(parse("focus false"), Some(Input::Focus(false)));
        assert_eq!(
            parse(r#"clicked "work/!b""#),
            Some(Input::Clicked("work/!b".into()))
        );
        assert_eq!(
            parse(r#"notify {"room": "!a", "body": "hi"}"#),
            Some(Input::Notify(Notification {
                room: "!a".into(),
                title: "mothrix".into(),
                body: "hi".into(),
            }))
        );
        assert_eq!(parse("notify {"), None);
        // An action, also when its text speaks of picking.
        let send = r#"{"text": "\"pick\" one", "type": "send", "in_room": "!a"}"#;
        assert_eq!(parse(send), Some(Input::Act(send.into())));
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
    fn the_engines_own_lines_are_events_too() {
        assert_eq!(Output::Raise.json(), r#"{"type":"raise"}"#);
        assert_eq!(
            Output::Notice { text: "x".into() }.json(),
            r#"{"type":"notice","text":"x"}"#
        );
    }
}

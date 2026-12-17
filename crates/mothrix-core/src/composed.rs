// SPDX-License-Identifier: MPL-2.0

//! What the message box's text becomes, for every front end alike: a
//! message as it goes out, a command with its argument, or nothing to
//! send ([`Composed`]). Decided here and nowhere else, and so are the
//! facts others ask of the box's text: whether it may be kept as a
//! draft ([`Composed::keepable`]), whether the room is told that
//! someone writes ([`typing`]), from where its words are checked
//! ([`words_from`]).
//!
//! The rules: spaces around the text do not count. A line that starts
//! with `/` is a command (`/name argument`), except `/me words`, a
//! message that says what one does (an emote), and `//…`, a message
//! that begins with a slash (the first one is taken off). A message
//! being edited is never a command, whatever it starts with, but `/me`
//! makes it an emote and `//` loses its first slash there too: the box
//! is filled with the message as it would be typed ([`as_typed`]), and
//! so it comes back as it was.

/// What the message box's text is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Composed {
    /// Nothing is written (or only spaces).
    Nothing,
    /// A message, as it goes out: `text` without the marks in front
    /// (`/me `, the first slash of `//`), Markdown as typed.
    Message { text: String, emote: bool },
    /// `/name argument`: `name` without its slash, `argument` what
    /// follows the first space (empty without one).
    Command { name: String, argument: String },
}

impl Composed {
    /// The text of a new message (or an answer to one).
    pub fn of(text: &str) -> Self {
        read(text, false).0
    }

    /// The text of a message being edited, where the box was filled
    /// with [`as_typed`]: a message, never a command, but for one with a
    /// secret ([`Composed::holds_secret`]), which must not become the
    /// message's text and is the command it is.
    pub fn edited(text: &str) -> Self {
        let typed = Self::of(text);
        if typed.holds_secret() {
            return typed;
        }
        read(text, true).0
    }

    /// Whether it is a message (and so is sent into the conversation).
    pub fn is_message(&self) -> bool {
        matches!(self, Self::Message { .. })
    }

    /// A command with a secret in it (`/recover` and the recovery key,
    /// in whatever case it is typed), which must not be left in a file
    /// nor sent anywhere as text.
    pub fn holds_secret(&self) -> bool {
        matches!(self, Self::Command { name, .. }
            if name.get(..7).is_some_and(|start| start.eq_ignore_ascii_case("recover")))
    }

    /// Whether it may be kept as a draft: something is written, and no
    /// secret.
    pub fn keepable(&self) -> bool {
        *self != Self::Nothing && !self.holds_secret()
    }
}

/// Whether the room is told that someone writes while `text` is in the
/// message box: a message is written, not a command.
pub fn typing(text: &str) -> bool {
    Composed::of(text).is_message()
}

/// Where (in chars of `text`) the words of the message begin that the
/// box holds, behind the spaces and marks in front (`/me `, the first
/// slash of `//`): from there it is checked for spelling and grammar.
/// `None`: no message (a command, which may hold a recovery key, or
/// nothing).
pub fn words_from(text: &str) -> Option<usize> {
    read(text, false).1
}

/// The command in `text` as it stands there, for completing it while it
/// is typed: its name (without the slash) and what follows the first
/// space, spaces and all (`None` before one is typed). `None` where the
/// text is no command ([`Composed::of`]), and while a message is
/// `editing`: its text is the message's, and no command is offered
/// there.
pub fn command_typed(text: &str, editing: bool) -> Option<(&str, Option<&str>)> {
    if editing || !matches!(Composed::of(text), Composed::Command { .. }) {
        return None;
    }
    let command = text.trim_start().strip_prefix('/')?;
    Some(match command.split_once(' ') {
        Some((name, argument)) => (name, Some(argument)),
        None => (command, None),
    })
}

/// A message's text as it would be typed into the box to go out again
/// as it was: `/me` in front of an emote, a second slash in front of a
/// message that begins with one. For a message that is given back, and
/// for one put into the box to be edited ([`Composed::edited`] reads
/// it back as it was).
pub fn as_typed(text: &str, emote: bool) -> String {
    match (emote, text.starts_with('/')) {
        (true, _) => format!("/me {text}"),
        (false, true) => format!("/{text}"),
        (false, false) => text.to_owned(),
    }
}

/// What `text` is, and where its message's words begin (in chars).
fn read(text: &str, editing: bool) -> (Composed, Option<usize>) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return (Composed::Nothing, None);
    }
    // The chars in front of `rest`, the end of `trimmed`: the spaces
    // and what was taken off.
    let spaces = text[..text.len() - text.trim_start().len()].chars().count();
    let from = |rest: &str| Some(spaces + trimmed[..trimmed.len() - rest.len()].chars().count());
    let message = |rest: &str, emote: bool| Composed::Message {
        text: rest.to_owned(),
        emote,
    };
    if let Some(words) = trimmed
        .strip_prefix("/me")
        .filter(|rest| rest.starts_with(char::is_whitespace))
    {
        let words = words.trim_start();
        return (message(words, true), from(words));
    }
    // Also in a message being edited: the box is filled with the
    // message as it would be typed ([`as_typed`]), which puts a slash
    // in front of one that begins with one.
    if trimmed.starts_with("//") {
        let rest = &trimmed[1..];
        return (message(rest, false), from(rest));
    }
    if editing {
        return (message(trimmed, false), from(trimmed));
    }
    match trimmed.strip_prefix('/') {
        Some(command) => {
            let (name, argument) = command.split_once(' ').unwrap_or((command, ""));
            let command = Composed::Command {
                name: name.to_owned(),
                argument: argument.to_owned(),
            };
            (command, None)
        }
        None => (message(trimmed, false), from(trimmed)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(text: &str, emote: bool) -> Composed {
        Composed::Message {
            text: text.into(),
            emote,
        }
    }

    fn command(name: &str, argument: &str) -> Composed {
        Composed::Command {
            name: name.into(),
            argument: argument.into(),
        }
    }

    #[test]
    fn what_the_box_holds_becomes_a_message_a_command_or_nothing() {
        let table = [
            ("hello", message("hello", false), Some(0)),
            ("  hello there \n", message("hello there", false), Some(2)),
            ("/me waves", message("waves", true), Some(4)),
            (" /me  waves", message("waves", true), Some(6)),
            ("//me waves", message("/me waves", false), Some(1)),
            (
                "//usr/bin is a path",
                message("/usr/bin is a path", false),
                Some(1),
            ),
            ("//", message("/", false), Some(1)),
            ("/recover EsTc 1234", command("recover", "EsTc 1234"), None),
            ("  /recover EsTc", command("recover", "EsTc"), None),
            ("/recover", command("recover", ""), None),
            (
                "/file ~/a.png | look",
                command("file", "~/a.png | look"),
                None,
            ),
            ("/foo", command("foo", ""), None),
            ("/me", command("me", ""), None),
            ("/meet you", command("meet", "you"), None),
            ("", Composed::Nothing, None),
            ("  \n ", Composed::Nothing, None),
        ];
        for (typed, composed, from) in table {
            assert_eq!(Composed::of(typed), composed, "{typed:?}");
            assert_eq!(words_from(typed), from, "{typed:?}");
            assert_eq!(typing(typed), composed.is_message(), "{typed:?}");
        }
    }

    #[test]
    fn a_command_being_typed_is_read_as_it_stands() {
        let table = [
            ("/fi", Some(("fi", None))),
            ("  /file ~/My ", Some(("file", Some("~/My ")))),
            ("/file  a", Some(("file", Some(" a")))),
            ("/file ", Some(("file", Some("")))),
            ("/me waves", None),
            ("//file x", None),
            ("hello /file", None),
            ("", None),
        ];
        for (typed, command) in table {
            assert_eq!(command_typed(typed, false), command, "{typed:?}");
            assert_eq!(command_typed(typed, true), None, "{typed:?}");
        }
    }

    #[test]
    fn a_message_being_edited_is_never_a_command() {
        let table = [
            ("/settings", message("/settings", false)),
            ("/file ~/a.png", message("/file ~/a.png", false)),
            ("/", message("/", false)),
            ("//x", message("/x", false)),
            ("//me waves", message("/me waves", false)),
            ("/me waves", message("waves", true)),
            ("  fixed ", message("fixed", false)),
            (" ", Composed::Nothing),
        ];
        for (typed, composed) in table {
            assert_eq!(Composed::edited(typed), composed, "{typed:?}");
        }
    }

    #[test]
    fn a_secret_typed_into_a_message_being_edited_is_never_its_text() {
        for typed in [
            "/recover EsTc 1234",
            " /RECOVER EsTc",
            "/recover",
            "/recovery x",
        ] {
            let composed = Composed::edited(typed);
            assert!(composed.holds_secret(), "{typed:?}");
            assert!(!composed.is_message(), "{typed:?}");
        }
        assert_eq!(
            Composed::edited("/recover EsTc 1234"),
            command("recover", "EsTc 1234")
        );
        // Put into the box as typed, a message that begins with it is
        // still the message.
        assert_eq!(
            Composed::edited(&as_typed("/recover is a command", false)),
            message("/recover is a command", false)
        );
    }

    #[test]
    fn a_message_put_into_the_box_to_be_edited_comes_back_as_it_was() {
        let table = [
            ("waves", true),
            ("/me waves", true),
            ("hello", false),
            ("/me waves", false),
            ("/recover is a command", false),
            ("/", false),
            ("//x", false),
            ("///", false),
        ];
        for (text, emote) in table {
            assert_eq!(
                Composed::edited(&as_typed(text, emote)),
                message(text, emote),
                "{text:?} {emote}"
            );
        }
    }

    #[test]
    fn a_secret_is_never_kept_and_nothing_written_neither() {
        assert!(Composed::of("half a thought").keepable());
        assert!(Composed::of("/me waves").keepable());
        assert!(Composed::of("/poll Lunch? | Yes | No").keepable());
        assert!(Composed::of("//recover is the command").keepable());
        assert!(!Composed::of("   \n").keepable());
        for secret in [
            "/recover EsTc 1234",
            " /recover EsTc",
            "/recover",
            "/recoverEsTc",
            "/Recover EsTc 1234",
            "/RECOVER EsTc",
        ] {
            assert!(Composed::of(secret).holds_secret(), "{secret}");
            assert!(!Composed::of(secret).keepable(), "{secret}");
        }
    }

    #[test]
    fn a_message_given_back_goes_out_again_as_it_was() {
        for typed in ["hello", "/me waves", "//usr/bin is a path", "//me waves"] {
            let Composed::Message { text, emote } = Composed::of(typed) else {
                panic!("{typed}");
            };
            assert_eq!(as_typed(&text, emote), typed);
            assert_eq!(Composed::of(&as_typed(&text, emote)), Composed::of(typed));
        }
    }
}

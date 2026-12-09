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
//! being edited is text, whatever it starts with, but `/me` makes it an
//! emote there too.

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

    /// The text of a message being edited.
    pub fn edited(text: &str) -> Self {
        read(text, true).0
    }

    /// Whether it is a message (and so is sent into the conversation).
    pub fn is_message(&self) -> bool {
        matches!(self, Self::Message { .. })
    }

    /// A command with a secret in it (`/recover` and the recovery key),
    /// which must not be left in a file nor sent anywhere as text.
    pub fn holds_secret(&self) -> bool {
        matches!(self, Self::Command { name, .. } if name.starts_with("recover"))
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

/// A message's text as it would be typed into the box to go out again
/// as it was: `/me` in front of an emote, a second slash in front of a
/// message that begins with one. For a message that is given back.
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
    if editing {
        return (message(trimmed, false), from(trimmed));
    }
    if trimmed.starts_with("//") {
        let rest = &trimmed[1..];
        return (message(rest, false), from(rest));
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
    fn a_message_being_edited_is_text_whatever_it_starts_with_but_me() {
        let table = [
            (
                "/recover is a command",
                message("/recover is a command", false),
            ),
            ("//x", message("//x", false)),
            ("/me waves", message("waves", true)),
            ("  fixed ", message("fixed", false)),
            (" ", Composed::Nothing),
        ];
        for (typed, composed) in table {
            assert_eq!(Composed::edited(typed), composed, "{typed:?}");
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

// SPDX-License-Identifier: MPL-2.0

//! The rules about one message, alike in both front ends: what can be
//! done to it, what "copy" takes, which link "open link" opens, which
//! poll answers a vote sends, what a new poll needs, who an @-word is
//! for and which mentions go out with a text; and the words said around
//! messages (who read one, its thread, who is writing).

use crate::features::Features;
use crate::model::{Item, ItemKind, Member, Poll};

/// MSC3381 allows at most 20 answers.
pub const MAX_POLL_ANSWERS: usize = 20;

/// What can be done to a message ([`offered`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Offered {
    pub reply: bool,
    pub react: bool,
    pub edit: bool,
    pub delete: bool,
    /// It is a picture or file to open.
    pub open_media: bool,
    /// Its text has a link to open.
    pub open_link: bool,
    pub copy: bool,
    /// Part of its text can be selected to copy (a file's copy is its
    /// name, taken whole).
    pub select: bool,
    /// Its text has a code block to copy alone.
    pub copy_code: bool,
    pub pin: bool,
    pub forward: bool,
    /// Its thread can be opened (not from inside a thread).
    pub thread: bool,
    /// It is a poll that still runs: it can be voted in.
    pub vote: bool,
    /// It is a poll of one's own that still runs.
    pub end_poll: bool,
    /// It was edited: its versions can be shown.
    pub history: bool,
    /// It has reactions: who gave each can be shown.
    pub reactions: bool,
    /// It replies to a message, which can be gone to (loaded first where
    /// it is older than what is).
    pub quoted: bool,
    /// The user can be reminded of it ([`crate::reminders`]): the server
    /// knows it by an id, so it can be found again.
    pub remind: bool,
}

/// Which conversation a message is shown in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// The room's own.
    Room,
    /// A thread of it.
    Thread,
    /// Its pinned messages, which are for reading: nothing is written
    /// there.
    Pinned,
}

impl Shown {
    /// The conversation shown, by the thread open in the room
    /// ([`crate::client_state::ClientState::open_thread`]).
    pub fn of(open_thread: Option<&str>) -> Self {
        match open_thread {
            None => Self::Room,
            Some(crate::matrix::PINNED_VIEW) => Self::Pinned,
            Some(_) => Self::Thread,
        }
    }
}

/// What can be done to `item`, shown in the conversation `shown`
/// (among the pinned messages no answer and no edit is written, and a
/// thread is opened only from the room's); `features`: what its
/// account's server offers (in IServ mode no thread is started, one that
/// is there opens). Pinning goes by the user's level in the room
/// ([`Item::can_pin`]).
pub fn offered(item: &Item, shown: Shown, features: Features) -> Offered {
    let writes = shown != Shown::Pinned;
    let redacted = matches!(item.kind, ItemKind::Redacted);
    let message = !matches!(
        item.kind,
        ItemKind::State | ItemKind::DateDivider | ItemKind::ReadMarker
    );
    let readable = message && !matches!(item.kind, ItemKind::Redacted | ItemKind::Undecryptable);
    let alive = message && !redacted;
    let media = matches!(item.kind, ItemKind::Media);
    Offered {
        reply: alive && writes,
        react: alive,
        edit: writes && item.can_edit && matches!(item.kind, ItemKind::Text | ItemKind::Emote),
        delete: item.can_delete && alive,
        open_media: media,
        open_link: link(item).is_some(),
        copy: readable,
        select: readable && !media,
        copy_code: matches!(item.kind, ItemKind::Text | ItemKind::Notice)
            && !crate::codeblock::code_blocks(&item.body).is_empty(),
        pin: alive && item.can_pin,
        forward: matches!(
            item.kind,
            ItemKind::Text | ItemKind::Notice | ItemKind::Emote | ItemKind::Media
        ),
        thread: alive && shown == Shown::Room && (features.new_threads || item.thread.is_some()),
        vote: matches!(&item.kind, ItemKind::Poll(poll) if !poll.is_ended),
        end_poll: matches!(&item.kind, ItemKind::Poll(poll) if item.is_own && !poll.is_ended),
        history: item.edited && alive && !item.event_id.is_empty(),
        reactions: alive && !item.reactions.is_empty(),
        quoted: alive && !item.reply_to.is_empty(),
        remind: alive && !item.event_id.is_empty() && !item.pending && !item.failed,
    }
}

/// The address "open link" opens for a message: the first link of its
/// text, whatever its kind (a `mailto:` one too). None for a file, which
/// is opened itself, and where nothing can be read.
pub fn link(item: &Item) -> Option<String> {
    let readable = !matches!(
        item.kind,
        ItemKind::State
            | ItemKind::DateDivider
            | ItemKind::ReadMarker
            | ItemKind::Redacted
            | ItemKind::Undecryptable
            | ItemKind::Media
    );
    readable
        .then(|| crate::inline::parse_links(&item.body).1.into_iter().next())
        .flatten()
}

/// The address whose preview is shown under a message (and asked for):
/// the first link of a text or a notice, where it is a web address. One
/// whose first link is a `mailto:` shows none.
pub fn preview_link(item: &Item) -> Option<String> {
    matches!(item.kind, ItemKind::Text | ItemKind::Notice)
        .then(|| link(item))
        .flatten()
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
}

/// What "copy" puts on the clipboard for a message: its text, and for a
/// poll the question with its answers.
pub fn copy_text(item: &Item) -> String {
    let text = match &item.kind {
        ItemKind::Poll(poll) => {
            let mut text = poll.question.clone();
            for answer in &poll.answers {
                text.push_str("\n- ");
                text.push_str(&answer.text);
            }
            text
        }
        _ => item.body.clone(),
    };
    copyable(&text)
}

/// Characters that are obeyed rather than shown: control characters (C0,
/// C1, DEL) and the bidi embeddings, overrides and isolates, which let a
/// text show in another order than it has.
pub fn obeyed(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Other people's text as it goes to the clipboard: what is pasted into
/// a terminal or an editor next is typed there, so an escape sequence or
/// a text that reads otherwise than it is stays behind. Lines and tabs
/// are kept.
pub fn copyable(text: &str) -> String {
    text.chars()
        .filter(|c| matches!(c, '\n' | '\t') || !obeyed(*c))
        .collect()
}

/// Text for a plain terminal: what the command-line modes print of a
/// server's words (names, event types, error messages), where no screen
/// is drawn that would take care. An escape sequence there could write
/// the clipboard or answer as if typed. A control character shows as
/// "\u{fffd}", the bidi ones go; lines and tabs are kept.
pub fn for_terminal(text: &str) -> String {
    text.chars()
        .filter_map(|c| match c {
            '\n' | '\t' => Some(c),
            c if c.is_control() => Some('\u{fffd}'),
            c if obeyed(c) => None,
            c => Some(c),
        })
        .collect()
}

/// Whether reacting with `key` to the message `event_id` of `items` is an
/// emoji taken, to count among the user's favourites: a reaction given,
/// not one taken back, and an emoji. Others' reactions can be any text,
/// and joining one of those is no emoji taken.
pub fn takes_emoji(items: &[Item], event_id: &str, key: &str) -> bool {
    crate::emoji::is_emoji(key)
        && !items.iter().any(|item| {
            item.event_id == event_id
                && item
                    .reactions
                    .iter()
                    .any(|reaction| reaction.key == key && reaction.mine)
        })
}

/// The poll of the message `event_id` among `items`.
pub fn poll_of<'a>(items: &'a [Item], event_id: &str) -> Option<&'a Poll> {
    items.iter().find_map(|item| match &item.kind {
        ItemKind::Poll(poll) if item.event_id == event_id => Some(poll),
        _ => None,
    })
}

/// The selection to send after picking `answer_id`, or `None` when the pick
/// changes nothing (poll ended, same single choice, or the limit is reached).
pub fn vote(poll: &Poll, answer_id: &str) -> Option<Vec<String>> {
    if poll.is_ended {
        return None;
    }
    let mut selection: Vec<String> = poll
        .answers
        .iter()
        .filter(|answer| answer.self_voted)
        .map(|answer| answer.id.clone())
        .collect();
    let position = selection.iter().position(|id| id == answer_id);

    if poll.max_selections <= 1 {
        if position.is_some() {
            return None;
        }
        return Some(vec![answer_id.to_owned()]);
    }
    match position {
        Some(index) => {
            selection.remove(index);
        }
        None if selection.len() as u64 >= poll.max_selections => return None,
        None => selection.push(answer_id.to_owned()),
    }
    Some(selection)
}

/// The question and answers of a new poll, tidied; or what is wrong
/// with them.
pub fn new_poll(question: &str, answers: &[String]) -> Result<(String, Vec<String>), String> {
    let question = question.trim();
    let answers: Vec<String> = answers
        .iter()
        .map(|answer| answer.trim().to_owned())
        .filter(|answer| !answer.is_empty())
        .collect();
    if question.is_empty() || answers.len() < 2 {
        return Err("A poll needs a question and at least two answers.".to_owned());
    }
    if answers.len() > MAX_POLL_ANSWERS {
        return Err(format!(
            "A poll can have at most {MAX_POLL_ANSWERS} answers."
        ));
    }
    Ok((question.to_owned(), answers))
}

/// The people completed with @ who go out with `text` as mentioned: those
/// whose name survived the editing, each once.
pub fn mentions_kept(text: &str, mentions: Vec<Member>) -> Vec<Member> {
    let mut kept: Vec<Member> = Vec::new();
    for member in mentions {
        // The name as a word: "@Ann" is not in "@Anna".
        let tag = format!("@{}", member.name);
        let stands = text.match_indices(&tag).any(|(at, _)| {
            !text[at + tag.len()..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric)
        });
        if stands && !kept.iter().any(|known| known.user_id == member.user_id) {
            kept.push(member);
        }
    }
    kept
}

/// The `@word` written right before the cursor (`before`: the text up to
/// it): the char index of its `@`, and the word after it, folded
/// ([`crate::fold`]: lower case, base letters, so "@noel" is for Noël).
/// Only at the start or after a space, so that an e-mail address is none.
pub fn mention_query(before: &str) -> Option<(usize, String)> {
    let at = before.rfind('@')?;
    let query = &before[at + 1..];
    let boundary = before[..at]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace);
    if !boundary || query.contains(char::is_whitespace) {
        return None;
    }
    Some((before[..at].chars().count(), crate::fold::fold(query)))
}

/// Who of `members` an @-word (`query`, in lower case, without the `@`)
/// may be for, best first: those whose name or user name starts with it,
/// then those whose name has it elsewhere, each in the order of their
/// names. The account writing (`own`, its user id) is not among them.
pub fn mention_matches(members: &[Member], query: &str, own: &str) -> Vec<Member> {
    let mut matches: Vec<(bool, &Member)> = members
        .iter()
        .filter(|member| member.user_id != own)
        .filter_map(|member| {
            let local = member.user_id.trim_start_matches('@');
            let starts =
                crate::fold::starts(&member.name, query) || crate::fold::starts(local, query);
            (starts || crate::fold::has(&member.name, query)).then_some((!starts, member))
        })
        .collect();
    matches.sort_by_key(|(not_prefix, member)| (*not_prefix, member.name.to_lowercase()));
    matches
        .into_iter()
        .map(|(_, member)| member.clone())
        .collect()
}

/// Messages by one person that follow each other within this time are
/// one group, the name shown once.
const GROUP_WINDOW_MS: u64 = 5 * 60 * 1000;

/// For each of `items` (oldest first), whether it continues the message
/// shown above it: by the same person, soon after, and that one an
/// ordinary message (words, a picture, a file). The name and time are
/// then not shown again. A date, the "new" line, a join or leave line
/// that is shown (`show_room_events`), a poll, a deleted or unreadable
/// message: what comes after any of these begins anew. A reply continues
/// like any other message.
pub fn continues(items: &[Item], show_room_events: bool) -> Vec<bool> {
    // (sender, time) of the message above, if it is one to continue.
    let mut above: Option<(&str, u64)> = None;
    items
        .iter()
        .map(|item| {
            let ordinary = match item.kind {
                ItemKind::Text | ItemKind::Emote | ItemKind::Notice | ItemKind::Media => true,
                // Not shown: as if it were not there.
                ItemKind::State if !show_room_events => return false,
                ItemKind::DateDivider | ItemKind::ReadMarker | ItemKind::State => {
                    above = None;
                    return false;
                }
                ItemKind::Poll(_) | ItemKind::Redacted | ItemKind::Undecryptable => false,
            };
            let continues = above.is_some_and(|(sender, ts)| {
                sender == item.sender_id && item.ts_ms.saturating_sub(ts) < GROUP_WINDOW_MS
            });
            above = ordinary.then_some((item.sender_id.as_str(), item.ts_ms));
            continues
        })
        .collect()
}

/// How many names a line of them (who read a message, who reacted so)
/// shows before "+N"; the rest show where the whole message is shown.
pub const NAMES_SHOWN: usize = 3;

/// The line under a message that says it was read, as a number when the
/// names would be too many to read (`read_receipts_count`): "✓ read by
/// 12 people". Nothing when nobody has read it.
pub fn read_by_count(readers: usize) -> Option<String> {
    match readers {
        0 => None,
        1 => Some("✓ read by 1 person".to_owned()),
        n => Some(format!("✓ read by {n} people")),
    }
}

/// The line under a message that says who read it, by name: "✓ read by
/// Amy, Ben, Cleo", with every one of `names` (`all`) or the first
/// [`NAMES_SHOWN`], and then how many more there are ("+2"). Nothing when
/// nobody has read it.
pub fn read_by_names(names: &[String], all: bool) -> Option<(String, Option<String>)> {
    if names.is_empty() {
        return None;
    }
    let shown = if all {
        names.len()
    } else {
        names.len().min(NAMES_SHOWN)
    };
    let more = (shown < names.len()).then(|| format!("+{}", names.len() - shown));
    Some((format!("✓ read by {}", names[..shown].join(", ")), more))
}

/// The line under a message that says who read it, in one line as the
/// preferences want it: none where read receipts are not shown
/// (`read_receipts`), how many (`read_receipts_count`), else the first
/// names and how many more ("✓ read by Amy, Ben, Cleo +2").
pub fn read_by_line(names: &[String], prefs: &crate::prefs::Prefs) -> Option<String> {
    if !prefs.read_receipts {
        None
    } else if prefs.read_receipts_count {
        read_by_count(names.len())
    } else {
        read_by_names(names, false).map(|(line, more)| match more {
            Some(more) => format!("{line} {more}"),
            None => line,
        })
    }
}

/// What stands where a message's words are not there, as the terminal
/// says it under its sender's name: it was deleted, or it cannot be
/// decrypted (yet; `/recover` with the recovery key restores old ones,
/// in every front end's message box). None for any other message.
pub fn stand_in(kind: &ItemKind) -> Option<&'static str> {
    match kind {
        ItemKind::Redacted => Some("message deleted"),
        ItemKind::Undecryptable => {
            Some("🔒 cannot decrypt this message yet (/recover <key> restores old messages)")
        }
        _ => None,
    }
}

/// [`stand_in`] with who wrote it in front, for screens that show it as
/// a line of its own, without the name above: "Amy: message deleted".
pub fn stand_in_line(item: &Item) -> Option<String> {
    stand_in(&item.kind).map(|words| format!("{}: {words}", item.sender_name))
}

/// What is said under a message that a thread started at: how many
/// replies it has ("1 reply", "3 replies"), and who wrote the newest one
/// with its words ("Ben: me too"; the name alone where it has none; empty
/// where that is not known).
pub fn thread_line(replies: u32, newest: Option<&(String, String)>) -> (String, String) {
    let count = match replies {
        1 => "1 reply".to_owned(),
        count => format!("{count} replies"),
    };
    let newest = match newest {
        Some((name, text)) if !text.is_empty() => format!("{name}: {text}"),
        Some((name, _)) => name.clone(),
        None => String::new(),
    };
    (count, newest)
}

/// Who is writing in the open room, as the conversation says it: "Amy is
/// writing…", "Amy and Ben are writing…", "Amy and 2 others are
/// writing…". Nothing when nobody is.
pub fn typing_line(names: &[String]) -> Option<String> {
    match names {
        [] => None,
        [one] => Some(format!("{one} is writing…")),
        [one, two] => Some(format!("{one} and {two} are writing…")),
        [one, rest @ ..] => Some(format!("{one} and {} others are writing…", rest.len())),
    }
}

/// The most of a message that is shown in one line: a list's line and
/// a notification show less, and a message may be as long as an event.
pub const ONE_LINE_CHARS: usize = 300;

/// A message's words in one line, as a list or a notification shows
/// them: without the quote a reply carries, without Markdown's marks and
/// a code block's fences, its lines joined by spaces, and no more than
/// [`ONE_LINE_CHARS`] of them (then with "…").
pub fn one_line(body: &str) -> String {
    one_line_within(body, ONE_LINE_CHARS)
}

/// [`one_line`], of at most `chars` chars (and "…" where more was said).
pub fn one_line_within(body: &str, chars: usize) -> String {
    let body = crate::convert::reply_fallback(body).map_or(body, |fallback| fallback.rest);
    let mut line = String::new();
    // One more than is shown says that there was more.
    let mut left = chars + 1;
    for words in body.lines() {
        let words = words.trim();
        // A fence, with the language it may name.
        if words.starts_with("```") {
            continue;
        }
        let words = words.trim_start_matches('#').trim_start();
        let shown: String = crate::inline::parse_links(words)
            .0
            .into_iter()
            .map(|(c, _)| c)
            .collect();
        let shown = shown.trim();
        if shown.is_empty() {
            continue;
        }
        let between = if line.is_empty() { "" } else { " " };
        for c in between.chars().chain(shown.chars()).take(left) {
            line.push(c);
            left -= 1;
        }
        if left == 0 {
            break;
        }
    }
    if left == 0 {
        line.pop();
        line.push('…');
    }
    line
}

#[cfg(test)]
mod tests {
    #[test]
    fn read_receipts_as_a_number() {
        assert_eq!(super::read_by_count(0), None);
        assert_eq!(super::read_by_count(1).unwrap(), "✓ read by 1 person");
        assert_eq!(super::read_by_count(50).unwrap(), "✓ read by 50 people");
    }

    #[test]
    fn a_deleted_or_unreadable_message_is_stood_in_for_with_its_sender() {
        use crate::model::{Item, ItemKind};
        let item = |kind| Item {
            kind,
            sender_name: "Amy".into(),
            body: "secret".into(),
            ..Item::default()
        };
        assert_eq!(
            super::stand_in_line(&item(ItemKind::Redacted)).unwrap(),
            "Amy: message deleted"
        );
        assert!(
            super::stand_in_line(&item(ItemKind::Undecryptable))
                .unwrap()
                .starts_with("Amy: 🔒 cannot decrypt this message yet")
        );
        assert_eq!(super::stand_in_line(&item(ItemKind::Text)), None);
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn read_receipts_by_name_show_three_and_how_many_more() {
        assert_eq!(read_by_names(&[], false), None);
        let said = |list: &[&str], all| read_by_names(&names(list), all).unwrap();
        assert_eq!(said(&["Amy"], false), ("✓ read by Amy".into(), None));
        assert_eq!(
            said(&["Amy", "Ben"], false),
            ("✓ read by Amy, Ben".into(), None)
        );
        assert_eq!(
            said(&["Amy", "Ben", "Cleo"], false),
            ("✓ read by Amy, Ben, Cleo".into(), None)
        );
        let five = ["Amy", "Ben", "Cleo", "Dan", "Eve"];
        assert_eq!(
            said(&five, false),
            ("✓ read by Amy, Ben, Cleo".into(), Some("+2".into()))
        );
        assert_eq!(
            said(&five, true),
            ("✓ read by Amy, Ben, Cleo, Dan, Eve".into(), None)
        );
    }

    #[test]
    fn the_read_receipts_line_is_as_the_preferences_want_it() {
        let mut prefs = crate::prefs::Prefs {
            read_receipts: true,
            read_receipts_count: false,
            ..Default::default()
        };
        let five = names(&["Amy", "Ben", "Cleo", "Dan", "Eve"]);
        assert_eq!(
            read_by_line(&five, &prefs).unwrap(),
            "✓ read by Amy, Ben, Cleo +2"
        );
        assert_eq!(
            read_by_line(&five[..2], &prefs).unwrap(),
            "✓ read by Amy, Ben"
        );
        assert_eq!(read_by_line(&[], &prefs), None);
        prefs.read_receipts_count = true;
        assert_eq!(read_by_line(&five, &prefs).unwrap(), "✓ read by 5 people");
        assert_eq!(
            read_by_line(&five[..1], &prefs).unwrap(),
            "✓ read by 1 person"
        );
        prefs.read_receipts = false;
        assert_eq!(read_by_line(&five, &prefs), None);
    }

    #[test]
    fn a_thread_says_how_many_replies_and_the_newest() {
        let newest = ("Ben".to_owned(), "me too".to_owned());
        assert_eq!(
            thread_line(1, Some(&newest)),
            ("1 reply".into(), "Ben: me too".into())
        );
        let unread = ("Ben".to_owned(), String::new());
        assert_eq!(
            thread_line(3, Some(&unread)),
            ("3 replies".into(), "Ben".into())
        );
        assert_eq!(thread_line(0, None), ("0 replies".into(), String::new()));
    }

    #[test]
    fn who_is_writing_names_two_and_counts_the_rest() {
        assert_eq!(typing_line(&[]), None);
        assert_eq!(typing_line(&names(&["Amy"])).unwrap(), "Amy is writing…");
        assert_eq!(
            typing_line(&names(&["Amy", "Ben"])).unwrap(),
            "Amy and Ben are writing…"
        );
        assert_eq!(
            typing_line(&names(&["Amy", "Ben", "Cleo"])).unwrap(),
            "Amy and 2 others are writing…"
        );
        assert_eq!(
            typing_line(&names(&["Amy", "Ben", "Cleo", "Dan", "Eve"])).unwrap(),
            "Amy and 4 others are writing…"
        );
    }

    use super::*;
    use crate::model::PollAnswer;

    #[test]
    fn a_message_continues_the_one_above_by_the_same_person_soon_after() {
        let said = |kind: ItemKind, sender: &str, minute: u64| Item {
            sender_id: sender.into(),
            ts_ms: minute * 60_000,
            ..item(kind, "x")
        };
        let text = |sender: &str, minute| said(ItemKind::Text, sender, minute);
        let items = [
            text("@amy", 0),
            text("@amy", 1),
            text("@ben", 2),
            text("@ben", 9),
            said(ItemKind::Media, "@ben", 10),
            text("@ben", 11),
            said(ItemKind::Redacted, "@ben", 12),
            text("@ben", 13),
            said(ItemKind::State, "@ben", 13),
            text("@ben", 14),
            said(ItemKind::DateDivider, "", 14),
            text("@ben", 15),
        ];
        // Another person; too long after; after a picture it goes on; a
        // deleted message joins its group and ends it; a date ends it.
        let shown = [
            false, true, false, false, true, true, true, false, false, false, false, false,
        ];
        assert_eq!(continues(&items, true), shown);
        // A join line that is not shown ends nothing.
        let mut hidden = shown;
        hidden[9] = true;
        assert_eq!(continues(&items, false), hidden);
        // A reply continues like any other message.
        let reply = Item {
            reply: Some(("Amy".into(), "what".into())),
            ..text("@amy", 2)
        };
        assert_eq!(continues(&[text("@amy", 1), reply], true), [false, true]);
    }

    #[test]
    fn a_long_message_in_one_line_is_cut() {
        let long = one_line(&"word ".repeat(100_000));
        assert_eq!(long.chars().count(), ONE_LINE_CHARS + 1);
        assert!(long.ends_with('…'));
        // By chars, not bytes, and many lines count like one.
        let long = one_line(&"äö\n".repeat(100_000));
        assert_eq!(long.chars().count(), ONE_LINE_CHARS + 1);
        assert!(long.starts_with("äö äö äö"));
        let exact = "x".repeat(ONE_LINE_CHARS);
        assert_eq!(one_line(&exact), exact);
        assert_eq!(one_line_within("👍🏽 and more", 4), "👍🏽 a…");
        assert_eq!(one_line_within("👍", 4), "👍");
    }

    #[test]
    fn a_message_in_one_line_has_no_marks_no_quote_and_no_fences() {
        assert_eq!(one_line("**Lunch** at `12`?"), "Lunch at 12?");
        assert_eq!(
            one_line("see [the plan](https://x.test/p) ~~now~~"),
            // A link says where it goes, as in the conversation.
            "see the plan (x.test) now"
        );
        assert_eq!(one_line("# Heading\n\nand text"), "Heading and text");
        assert_eq!(
            one_line("```rust\nlet a = 1;\n```\ndone"),
            "let a = 1; done"
        );
        assert_eq!(
            one_line("> <@amy:x.test> what she wrote\n> more\n\nmy answer"),
            "my answer"
        );
        // What is no mark stays as typed.
        assert_eq!(one_line("snake_case and 2 * 3"), "snake_case and 2 * 3");
        assert_eq!(one_line("  \n"), "");
    }

    #[test]
    fn only_an_emoji_given_counts_as_one_taken() {
        let mut reacted = item(ItemKind::Text, "hi");
        reacted.event_id = "$1".into();
        reacted.reactions = vec![
            crate::model::Reaction {
                key: "👍".into(),
                count: 2,
                mine: true,
                ..Default::default()
            },
            crate::model::Reaction {
                key: "🦋".into(),
                count: 1,
                ..Default::default()
            },
        ];
        let items = [reacted];
        // Given: one nobody gave yet, and one of someone else's.
        assert!(takes_emoji(&items, "$1", "🎉"));
        assert!(takes_emoji(&items, "$1", "🦋"));
        // Taken back.
        assert!(!takes_emoji(&items, "$1", "👍"));
        // Our own on another message is not this one's.
        assert!(takes_emoji(&items, "$2", "👍"));
        // A reaction of any text is no emoji.
        assert!(!takes_emoji(&items, "$1", "+1 from me"));
    }

    #[test]
    fn copy_leaves_out_what_a_terminal_or_editor_would_obey() {
        let body = "run\tthis:\n\u{1b}]52;c;ZXZpbA==\u{7}ls \u{202e}gnp.exe\u{2069}\r";
        assert_eq!(
            copy_text(&item(ItemKind::Text, body)),
            "run\tthis:\n]52;c;ZXZpbA==ls gnp.exe"
        );
        assert_eq!(copyable("plain ä 漢 👍"), "plain ä 漢 👍");
    }

    #[test]
    fn a_plain_terminal_gets_no_control_characters() {
        assert_eq!(
            for_terminal("M_FORBIDDEN: \u{1b}]52;c;eA==\u{7}no\u{9b}\u{202e}\n\tnext"),
            "M_FORBIDDEN: \u{fffd}]52;c;eA==\u{fffd}no\u{fffd}\n\tnext"
        );
        assert_eq!(for_terminal("Zoë's room"), "Zoë's room");
    }

    fn item(kind: ItemKind, body: &str) -> Item {
        Item {
            key: "$1".into(),
            event_id: "$1".into(),
            body: body.into(),
            kind,
            ..Item::default()
        }
    }

    fn poll(max_selections: u64, voted: &[&str]) -> Poll {
        Poll {
            max_selections,
            answers: ["a", "b", "c"]
                .iter()
                .map(|id| PollAnswer {
                    id: (*id).to_owned(),
                    text: id.to_uppercase(),
                    self_voted: voted.contains(id),
                    ..PollAnswer::default()
                })
                .collect(),
            ..Poll::default()
        }
    }

    #[test]
    fn each_kind_of_message_offers_what_works_on_it() {
        let text = offered(&item(ItemKind::Text, "hi"), Shown::Room, Features::ALL);
        assert!(text.reply && text.react && text.copy && text.forward && text.thread);
        assert!(!text.edit && !text.delete && !text.open_link && !text.copy_code);

        let mut own = item(ItemKind::Text, "see https://x.example\n```\ncode\n```");
        own.can_edit = true;
        own.can_delete = true;
        let own = offered(&own, Shown::Room, Features::ALL);
        assert!(own.edit && own.delete && own.open_link && own.copy_code);

        // A file is opened and forwarded; what was written with it is
        // not edited as a message's text.
        let mut media = item(ItemKind::Media, "a.png");
        media.can_edit = true;
        let media = offered(&media, Shown::Room, Features::ALL);
        assert!(media.open_media && media.forward && !media.open_link && !media.edit);

        assert_eq!(
            offered(&item(ItemKind::Redacted, ""), Shown::Room, Features::ALL),
            Offered::default()
        );
        assert_eq!(
            offered(
                &item(ItemKind::State, "Amy joined"),
                Shown::Room,
                Features::ALL
            ),
            Offered::default()
        );
        let lost = offered(
            &item(ItemKind::Undecryptable, ""),
            Shown::Room,
            Features::ALL,
        );
        assert!(lost.reply && !lost.copy && !lost.forward);

        // A reminder is of a message the server knows: every kind that
        // is one, also in a thread; not one on its way or not sent, which
        // has no id to find it by again.
        assert!(text.remind && lost.remind && media.remind);
        assert!(offered(&item(ItemKind::Text, "hi"), Shown::Thread, Features::ALL).remind);
        let mut unsent = item(ItemKind::Text, "hi");
        unsent.pending = true;
        assert!(!offered(&unsent, Shown::Room, Features::ALL).remind);
        unsent.pending = false;
        unsent.failed = true;
        assert!(!offered(&unsent, Shown::Room, Features::ALL).remind);
        unsent.failed = false;
        unsent.event_id = String::new();
        assert!(!offered(&unsent, Shown::Room, Features::ALL).remind);

        // Polls cannot be forwarded; one's own can be ended while it runs.
        let mut question = item(ItemKind::Poll(poll(1, &[])), "Lunch?");
        assert!(
            !offered(&question, Shown::Room, Features::ALL).forward
                && !offered(&question, Shown::Room, Features::ALL).end_poll
        );
        question.is_own = true;
        assert!(offered(&question, Shown::Room, Features::ALL).end_poll);
        question.kind = ItemKind::Poll(Poll {
            is_ended: true,
            ..poll(1, &[])
        });
        assert!(!offered(&question, Shown::Room, Features::ALL).end_poll);

        // Inside a thread there is no thread to open.
        assert!(!offered(&item(ItemKind::Text, "hi"), Shown::Thread, Features::ALL).thread);
        // In IServ mode none is started; one that is there opens.
        let mut started = item(ItemKind::Text, "hi");
        assert!(!offered(&started, Shown::Room, Features::ISERV).thread);
        started.thread = Some((2, None));
        assert!(offered(&started, Shown::Room, Features::ISERV).thread);
    }

    #[test]
    fn pinning_goes_by_the_level_and_the_pinned_messages_are_for_reading() {
        let mut text = item(ItemKind::Text, "hi");
        assert!(!offered(&text, Shown::Room, Features::ALL).pin);
        text.can_pin = true;
        assert!(offered(&text, Shown::Room, Features::ALL).pin);
        assert!(offered(&text, Shown::Pinned, Features::ALL).pin);
        let mut gone = item(ItemKind::Redacted, "");
        gone.can_pin = true;
        assert!(!offered(&gone, Shown::Room, Features::ALL).pin);

        // No answer and no edit is written among the pinned messages; in
        // a thread both are.
        text.can_edit = true;
        let pinned = offered(&text, Shown::Pinned, Features::ALL);
        assert!(!pinned.reply && !pinned.edit && !pinned.thread);
        assert!(pinned.react && pinned.copy && pinned.remind);
        let thread = offered(&text, Shown::Thread, Features::ALL);
        assert!(thread.reply && thread.edit && !thread.thread);

        assert_eq!(Shown::of(None), Shown::Room);
        assert_eq!(Shown::of(Some("$root")), Shown::Thread);
        assert_eq!(Shown::of(Some(crate::matrix::PINNED_VIEW)), Shown::Pinned);
    }

    #[test]
    fn part_of_a_text_is_selected_and_a_file_is_copied_whole() {
        assert!(offered(&item(ItemKind::Text, "hi"), Shown::Room, Features::ALL).select);
        assert!(offered(&item(ItemKind::Notice, "hi"), Shown::Room, Features::ALL).select);
        // A poll's question with its answers is text too.
        assert!(
            offered(
                &item(ItemKind::Poll(poll(1, &[])), "Lunch?"),
                Shown::Room,
                Features::ALL
            )
            .select
        );
        let file = offered(&item(ItemKind::Media, "a.png"), Shown::Room, Features::ALL);
        assert!(file.copy && !file.select);
        assert!(
            !offered(
                &item(ItemKind::Undecryptable, ""),
                Shown::Room,
                Features::ALL
            )
            .select
        );
    }

    #[test]
    fn open_link_opens_the_first_link_and_a_preview_is_of_a_web_address() {
        let mail = item(ItemKind::Text, "write to [Amy](mailto:amy@example.org)");
        assert_eq!(link(&mail).as_deref(), Some("mailto:amy@example.org"));
        assert!(offered(&mail, Shown::Room, Features::ALL).open_link);
        // A mail address first: no preview, not even of a web address after it.
        assert_eq!(preview_link(&mail), None);
        let both = item(
            ItemKind::Text,
            "[Amy](mailto:amy@example.org) or https://example.org",
        );
        assert_eq!(link(&both).as_deref(), Some("mailto:amy@example.org"));
        assert_eq!(preview_link(&both), None);
        let web = item(
            ItemKind::Notice,
            "see https://example.org/a and https://b.example",
        );
        assert_eq!(link(&web).as_deref(), Some("https://example.org/a"));
        assert_eq!(preview_link(&web).as_deref(), Some("https://example.org/a"));
        // An emote's link opens, and shows no preview (as in the terminal).
        let emote = item(ItemKind::Emote, "likes https://example.org");
        assert!(link(&emote).is_some() && preview_link(&emote).is_none());
        // A file's name is no link to open: the file is opened.
        assert_eq!(link(&item(ItemKind::Media, "https://example.org")), None);
        assert_eq!(link(&item(ItemKind::Text, "no link")), None);
    }

    #[test]
    fn an_at_word_is_for_others_who_start_with_it_first() {
        let member = |user_id: &str, name: &str| Member {
            user_id: user_id.into(),
            name: name.into(),
        };
        let members = [
            member("@zoe:x", "Zoe Anna"),
            member("@anna:x", "Anna"),
            member("@me:x", "Annabel"),
            member("@bob:x", "Bob"),
            member("@ann2:x", "Ann"),
        ];
        let names = |found: Vec<Member>| -> Vec<String> {
            found.into_iter().map(|member| member.name).collect()
        };
        // Prefix matches (by name or user name) first, each by name; not
        // the one writing.
        assert_eq!(
            names(mention_matches(&members, "ann", "@me:x")),
            ["Ann", "Anna", "Zoe Anna"]
        );
        assert_eq!(names(mention_matches(&members, "bo", "@me:x")), ["Bob"]);
        assert_eq!(names(mention_matches(&members, "", "@me:x")).len(), 4);
        // Typed without the letter's marks, a name with them is found.
        let marked = [member("@n:x", "Noël"), member("@j:x", "Jürgen")];
        assert_eq!(names(mention_matches(&marked, "noe", "@me:x")), ["Noël"]);
        assert_eq!(names(mention_matches(&marked, "jue", "@me:x")), ["Jürgen"]);
        assert_eq!(mention_query("@Noë"), Some((0, "noe".into())));

        // The word right before the cursor, from its `@`.
        assert_eq!(mention_query("hi @An"), Some((3, "an".into())));
        assert_eq!(mention_query("@"), Some((0, String::new())));
        assert_eq!(mention_query("hä @Zo"), Some((3, "zo".into())));
        // An e-mail address, or a word finished: none.
        assert_eq!(mention_query("amy@example"), None);
        assert_eq!(mention_query("@Ann and"), None);
        assert_eq!(mention_query("no at"), None);
    }

    #[test]
    fn a_vote_toggles_within_what_the_poll_allows() {
        assert_eq!(vote(&poll(1, &["a"]), "b"), Some(vec!["b".to_owned()]));
        assert_eq!(vote(&poll(1, &["a"]), "a"), None);
        assert_eq!(
            vote(&poll(2, &["a"]), "b"),
            Some(vec!["a".to_owned(), "b".to_owned()])
        );
        assert_eq!(vote(&poll(2, &["a", "b"]), "c"), None);
        assert_eq!(vote(&poll(2, &["a", "b"]), "a"), Some(vec!["b".to_owned()]));
        let ended = Poll {
            is_ended: true,
            ..poll(1, &[])
        };
        assert_eq!(vote(&ended, "a"), None);
    }

    #[test]
    fn a_poll_is_copied_with_its_answers_and_found_by_its_message() {
        let mut question = item(ItemKind::Poll(poll(1, &[])), "");
        if let ItemKind::Poll(poll) = &mut question.kind {
            poll.question = "Lunch?".into();
        }
        assert_eq!(copy_text(&question), "Lunch?\n- A\n- B\n- C");
        assert_eq!(copy_text(&item(ItemKind::Text, "hi")), "hi");
        let items = [item(ItemKind::Text, "hi"), question];
        assert!(poll_of(&items[1..], "$1").is_some());
        assert!(poll_of(&items[..1], "$1").is_none());
        assert!(poll_of(&items, "$2").is_none());
    }

    #[test]
    fn a_new_poll_needs_a_question_and_two_to_twenty_answers() {
        let answers = |count: usize| -> Vec<String> {
            (0..count)
                .map(|index| format!(" answer {index} "))
                .collect()
        };
        assert_eq!(
            new_poll(" Where? ", &[" Here".into(), " ".into(), "There ".into()]),
            Ok(("Where?".to_owned(), vec!["Here".into(), "There".into()]))
        );
        assert!(new_poll("Where?", &answers(1)).is_err());
        assert!(new_poll("  ", &answers(2)).is_err());
        assert!(new_poll("Where?", &answers(20)).is_ok());
        assert!(new_poll("Where?", &answers(21)).is_err());
    }

    #[test]
    fn only_mentions_still_in_the_text_go_out_once_each() {
        let member = |name: &str| Member {
            user_id: format!("@{}:x", name.to_lowercase()),
            name: name.into(),
        };
        let kept = mentions_kept(
            "hello @Amy and @Amy",
            vec![member("Amy"), member("Ben"), member("Amy")],
        );
        assert_eq!(kept, [member("Amy")]);
    }
}

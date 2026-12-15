// SPDX-License-Identifier: MPL-2.0

//! The open polls this account has not voted in, for a list of them (the
//! terminal's `/polls`, the screens' "Open polls" page).
//!
//! They are read from the local message cache, as the message search
//! reads it ([`crate::search`]): everything this device has loaded so
//! far, already decrypted. So a poll in a room never opened here, or
//! further back than was read, is not listed, and the list says so
//! ([`SCOPE`]). The server is not asked: it cannot read the polls of an
//! encrypted room, and a poll's answers are whole only where every one of
//! them was loaded.
//!
//! A poll is read and tallied by [`crate::stable_polls`], which knows
//! every format polls come in (the older `org.matrix.msc3381.poll.*`,
//! the standard `m.poll.*`, and IServ's mix of the two) and its rules:
//! each person's latest answer counts, an empty one takes the vote back,
//! only the poll's author ends it.

use std::collections::HashMap;

use matrix_sdk::{Client, Room};
use matrix_sdk_base::event_cache::store::EventCacheStoreLockState;
use serde_json::{Value, json};

use crate::{
    model::{OpenPoll, PollFormat},
    stable_polls::{self, StablePoll},
};

/// Said with the list, in every front end: what it is a list of.
pub const SCOPE: &str = "Only polls this device has loaded are listed: one in a chat never \
                         opened here, or further back than was read, may be missing. In an \
                         encrypted chat only what was decrypted here counts.";

/// Said where the list is empty.
pub const NONE: &str = "No open poll waits for your vote among what this device has loaded.";

/// Said until every account asked has answered.
pub const LOOKING: &str = "Looking through what this device has loaded…";

/// Most polls one answer lists (newest first).
pub const MAX: usize = 200;

/// The event type of a poll's start in the older format, which the
/// SDK's timeline shows itself; [`stable_polls::START_TYPES`] are the
/// others.
const UNSTABLE_START: &str = "org.matrix.msc3381.poll.start";

/// The event types a poll's start is stored under in the cache.
const START_TYPES: [&str; 3] = [
    UNSTABLE_START,
    stable_polls::START_TYPES[0],
    stable_polls::START_TYPES[1],
];

/// One event of the cache: what it says, and whether it came encrypted.
#[derive(Clone, Debug)]
pub struct Cached {
    pub event: Value,
    pub encrypted: bool,
}

/// One poll of a room that waits for this account's vote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub event_id: String,
    pub ts_ms: u64,
    pub question: String,
    pub answers: Vec<String>,
}

/// `text` in one line, and no more of it than a list's line shows.
fn line(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = flat.chars();
    let mut short: String = chars
        .by_ref()
        .take(crate::message::ONE_LINE_CHARS)
        .collect();
    if chars.next().is_some() {
        short.push('…');
    }
    short
}

/// The message an event is an edit of (`m.replace`), if it is one.
fn edits(event: &Value) -> Option<&str> {
    let relation = &event["content"]["m.relates_to"];
    (relation["rel_type"].as_str() == Some("m.replace"))
        .then(|| relation["event_id"].as_str())
        .flatten()
}

/// The polls among the events of one room that are open and that
/// `own_user_id` has no vote in, in no order.
///
/// Where the room is encrypted or may be (not `plain`), only what came
/// encrypted counts, as in the search: the server can put an event of
/// its own making among the others, and a poll made up by it would stand
/// in the list under the room's name; an end or a vote "of mine" made up
/// by it would take a real one out. A redacted event counts for nothing:
/// a deleted poll is none, and a deleted answer was not given.
///
/// A poll's edit (by its author) gives the question and answers as they
/// are now; the votes are counted as [`StablePoll::votes`] counts them,
/// so one for an answer that is no longer there is none.
pub fn waiting(events: &[Cached], plain: bool, own_user_id: &str) -> Vec<Waiting> {
    let counted = || {
        events
            .iter()
            .filter(|cached| plain || cached.encrypted)
            .map(|cached| &cached.event)
            .filter(|event| event["unsigned"].get("redacted_because").is_none())
    };
    let kind = |event: &Value| event["type"].as_str().unwrap_or_default().to_owned();
    let sender = |event: &Value| event["sender"].as_str().unwrap_or_default().to_owned();
    let sent_at = |event: &Value| event["origin_server_ts"].as_u64().unwrap_or_default();
    let starts = || counted().filter(|event| START_TYPES.contains(&kind(event).as_str()));

    // The polls by their first message's id, with when they were asked.
    let mut polls: HashMap<&str, (StablePoll, u64)> = HashMap::new();
    for event in starts().filter(|event| edits(event).is_none()) {
        if let Some(event_id) = event["event_id"].as_str()
            && let Some(poll) = stable_polls::parse_start(&sender(event), &event["content"])
        {
            polls.insert(event_id, (poll, sent_at(event)));
        }
    }
    // Each one as its author edited it last.
    let mut edited: HashMap<&str, (u64, StablePoll)> = HashMap::new();
    for event in starts() {
        let Some(original) = edits(event) else {
            continue;
        };
        let Some((poll, _)) = polls.get(original) else {
            continue;
        };
        let by = sender(event);
        let at = sent_at(event);
        if by == poll.sender
            && edited.get(original).is_none_or(|(known, _)| at >= *known)
            && let Some(new) = stable_polls::parse_start(&by, &event["content"]["m.new_content"])
        {
            edited.insert(original, (at, new));
        }
    }
    for (original, (_, new)) in edited {
        if let Some((poll, _)) = polls.get_mut(original) {
            poll.question = new.question;
            poll.answers = new.answers;
            poll.max_selections = new.max_selections;
        }
    }
    // The answers and ends, each to its poll.
    for event in counted() {
        let kind = kind(event);
        if stable_polls::is_poll_update(&kind)
            && let Some(about) = event["content"]["m.relates_to"]["event_id"].as_str()
            && let Some((poll, _)) = polls.get_mut(about)
        {
            poll.apply(&kind, &sender(event), sent_at(event), &event["content"]);
        }
    }
    polls
        .into_iter()
        .filter(|(_, (poll, _))| {
            !poll.is_ended()
                && !poll
                    .votes()
                    .values()
                    .any(|voters| voters.iter().any(|voter| voter == own_user_id))
        })
        .map(|(event_id, (poll, ts_ms))| Waiting {
            event_id: event_id.to_owned(),
            ts_ms,
            question: line(&poll.question),
            answers: poll.answers.iter().map(|(_, text)| line(text)).collect(),
        })
        .collect()
}

/// A vote this mothrix sent (`answers`; none takes it back), as the
/// event the cache will hold once the server sent it back: until then
/// the poll would still be listed. Kept by the backend and handed to
/// [`open_polls`] with the room it went to.
pub fn sent_vote(own_user_id: &str, poll_event_id: &str, answers: &[String], now_ms: u64) -> Value {
    // In a layout the tally reads; which one the vote went out in makes
    // no difference to it.
    let (kind, content) =
        stable_polls::response_event(PollFormat::Standard, poll_event_id, answers);
    json!({
        "type": kind,
        "sender": own_user_id,
        "origin_server_ts": now_ms,
        "content": content,
    })
}

/// The end of a poll this mothrix sent, as [`sent_vote`].
pub fn sent_end(own_user_id: &str, poll_event_id: &str, now_ms: u64) -> Value {
    let (kind, content) = stable_polls::end_event(PollFormat::Standard, poll_event_id, "");
    json!({
        "type": kind,
        "sender": own_user_id,
        "origin_server_ts": now_ms,
        "content": content,
    })
}

/// The open polls of every joined room that `own_user_id` has not voted
/// in, among what the cache holds, newest first. `sent` is what this
/// mothrix sent about polls since it started (the room's id, and the
/// event of [`sent_vote`] or [`sent_end`]): it counts as if it were in
/// the cache already.
pub async fn open_polls(
    client: &Client,
    own_user_id: &str,
    sent: &[(String, Value)],
) -> Vec<OpenPoll<String>> {
    let rooms: Vec<Room> = client.joined_rooms();
    let mut found: Vec<OpenPoll<String>> = Vec::new();
    let Ok(EventCacheStoreLockState::Clean(store) | EventCacheStoreLockState::Dirty(store)) =
        client.event_cache_store().lock().await
    else {
        return found;
    };
    for room in &rooms {
        let room_id = room.room_id();
        // The cache gives the events of one type at a time (the type
        // they have once decrypted). First the starts: most rooms have
        // no poll, and are done with that.
        let mut events: Vec<Cached> = Vec::new();
        let read = async |kinds: &[&str], events: &mut Vec<Cached>| {
            for kind in kinds {
                let Ok(stored) = store.get_room_events(room_id, Some(kind), None).await else {
                    continue;
                };
                events.extend(stored.iter().filter_map(|event| {
                    Some(Cached {
                        event: serde_json::from_str(event.raw().json().get()).ok()?,
                        encrypted: event.encryption_info().is_some(),
                    })
                }));
            }
        };
        read(&START_TYPES, &mut events).await;
        if events.is_empty() {
            continue;
        }
        read(&stable_polls::UPDATE_TYPES, &mut events).await;
        // What was sent from here is the user's own word, whatever the
        // room is.
        events.extend(
            sent.iter()
                .filter(|(to, _)| to == room_id.as_str())
                .map(|(_, event)| Cached {
                    event: event.clone(),
                    encrypted: true,
                }),
        );
        // The rooms known not to be encrypted, as in the search.
        let plain = matches!(
            room.encryption_state(),
            matrix_sdk::EncryptionState::NotEncrypted
        );
        let waiting = waiting(&events, plain, own_user_id);
        if waiting.is_empty() {
            continue;
        }
        let room_name = crate::search::room_name(room).await;
        found.extend(waiting.into_iter().map(|poll| OpenPoll {
            room: room_id.to_string(),
            room_name: room_name.clone(),
            account: String::new(),
            event_id: poll.event_id,
            ts_ms: poll.ts_ms,
            question: poll.question,
            answers: poll.answers,
        }));
    }
    newest_first(&mut found);
    found.truncate(MAX);
    found
}

/// The order of the list: the newest first, and polls asked at the same
/// time always in the same order.
pub fn newest_first<R>(polls: &mut [OpenPoll<R>]) {
    polls.sort_by(|a, b| (b.ts_ms.cmp(&a.ts_ms)).then_with(|| a.event_id.cmp(&b.event_id)));
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "@me:x";

    fn event(kind: &str, id: &str, sender: &str, ts: u64, content: Value) -> Cached {
        Cached {
            event: json!({
                "type": kind,
                "event_id": id,
                "sender": sender,
                "origin_server_ts": ts,
                "content": content,
            }),
            encrypted: true,
        }
    }

    fn about(poll: &str, mut content: Value) -> Value {
        content["m.relates_to"] = json!({"rel_type": "m.reference", "event_id": poll});
        content
    }

    /// The older format, as Element sends it.
    fn unstable_start(id: &str, kind: &str) -> Cached {
        event(
            "org.matrix.msc3381.poll.start",
            id,
            "@amy:x",
            100,
            json!({"org.matrix.msc3381.poll.start": {
                "kind": kind,
                "max_selections": 1,
                "question": {"org.matrix.msc1767.text": "Lunch?"},
                "answers": [
                    {"id": "a", "org.matrix.msc1767.text": "Pizza"},
                    {"id": "b", "org.matrix.msc1767.text": "Sushi"},
                ],
            }}),
        )
    }

    fn unstable_vote(poll: &str, sender: &str, ts: u64, answers: &[&str]) -> Cached {
        event(
            "org.matrix.msc3381.poll.response",
            &format!("$v{sender}{ts}"),
            sender,
            ts,
            about(
                poll,
                json!({"org.matrix.msc3381.poll.response": {"answers": answers}}),
            ),
        )
    }

    /// The standard format.
    fn standard_start(id: &str) -> Cached {
        event(
            "m.poll.start",
            id,
            "@amy:x",
            200,
            json!({"m.poll": {
                "kind": "m.disclosed",
                "question": {"m.text": [{"body": "Which day?"}]},
                "answers": [
                    {"m.id": "mon", "m.text": [{"body": "Monday"}]},
                    {"m.id": "tue", "m.text": [{"body": "Tuesday"}]},
                ],
            }}),
        )
    }

    fn standard_vote(poll: &str, sender: &str, ts: u64, answers: &[&str]) -> Cached {
        event(
            "m.poll.response",
            &format!("$v{sender}{ts}"),
            sender,
            ts,
            about(poll, json!({"m.selections": answers})),
        )
    }

    /// IServ's: the standard names around the older layout.
    fn mixed_start(id: &str) -> Cached {
        event(
            "m.poll.start",
            id,
            "@amy:x",
            300,
            json!({"m.poll.start": {
                "kind": "m.poll.disclosed",
                "question": {"body": "Who brings\nthe cake?"},
                "answers": [
                    {"id": "1", "m.text": [{"body": "Me"}]},
                    {"id": "2", "m.text": [{"body": "Not me"}]},
                ],
            }}),
        )
    }

    fn mixed_vote(poll: &str, sender: &str, ts: u64, answers: &[&str]) -> Cached {
        event(
            "m.poll.response",
            &format!("$v{sender}{ts}"),
            sender,
            ts,
            about(poll, json!({"m.poll.response": {"answers": answers}})),
        )
    }

    fn end(kind: &str, poll: &str, sender: &str, ts: u64) -> Cached {
        event(
            kind,
            &format!("$e{sender}{ts}"),
            sender,
            ts,
            about(poll, json!({})),
        )
    }

    fn ids(events: &[Cached]) -> Vec<String> {
        let mut ids: Vec<String> = waiting(events, false, ME)
            .into_iter()
            .map(|poll| poll.event_id)
            .collect();
        ids.sort();
        ids
    }

    #[test]
    fn a_poll_of_each_format_waits_until_it_has_my_vote() {
        let starts = [
            unstable_start("$old", "org.matrix.msc3381.poll.disclosed"),
            standard_start("$std"),
            mixed_start("$mix"),
        ];
        assert_eq!(ids(&starts), ["$mix", "$old", "$std"]);
        let found = waiting(&starts, false, ME);
        let mix = found.iter().find(|poll| poll.event_id == "$mix").unwrap();
        assert_eq!(mix.question, "Who brings the cake?");
        assert_eq!(mix.answers, ["Me", "Not me"]);
        assert_eq!(mix.ts_ms, 300);

        // Others' votes change nothing, in whatever format they answer.
        let mut events = starts.to_vec();
        events.push(unstable_vote("$old", "@ben:x", 400, &["a"]));
        events.push(mixed_vote("$old", "@cleo:x", 401, &["b"]));
        events.push(standard_vote("$std", "@ben:x", 402, &["mon"]));
        events.push(mixed_vote("$mix", "@ben:x", 403, &["1"]));
        assert_eq!(ids(&events), ["$mix", "$old", "$std"]);

        // Mine takes each out: in the poll's own format, and in
        // another (as IServ answers the older format).
        events.push(unstable_vote("$old", ME, 500, &["a"]));
        assert_eq!(ids(&events), ["$mix", "$std"]);
        events.push(standard_vote("$std", ME, 501, &["tue"]));
        assert_eq!(ids(&events), ["$mix"]);
        events.push(mixed_vote("$mix", ME, 502, &["2"]));
        assert!(ids(&events).is_empty());

        let mut events = starts.to_vec();
        events.push(mixed_vote("$old", ME, 500, &["b"]));
        assert_eq!(ids(&events), ["$mix", "$std"]);
    }

    #[test]
    fn a_vote_taken_back_or_for_no_answer_of_the_poll_is_none() {
        let mut events = vec![standard_start("$std")];
        events.push(standard_vote("$std", ME, 500, &["mon"]));
        assert!(ids(&events).is_empty());
        // Taken back: the latest answer counts, and it names none.
        events.push(standard_vote("$std", ME, 600, &[]));
        assert_eq!(ids(&events), ["$std"]);
        // And given again.
        events.push(standard_vote("$std", ME, 700, &["tue"]));
        assert!(ids(&events).is_empty());
        // Whatever order the cache gives them in.
        events.reverse();
        assert!(ids(&events).is_empty());

        // An answer the poll does not have is no vote.
        let events = [
            standard_start("$std"),
            standard_vote("$std", ME, 500, &["x"]),
        ];
        assert_eq!(ids(&events), ["$std"]);
        // A deleted vote was not given.
        let mut deleted = standard_vote("$std", ME, 500, &["mon"]);
        deleted.event["unsigned"] = json!({"redacted_because": {"type": "m.room.redaction"}});
        assert_eq!(ids(&[standard_start("$std"), deleted]), ["$std"]);
    }

    #[test]
    fn a_poll_its_author_ended_is_gone_and_nobody_else_ends_it() {
        for kind in [
            "m.poll.end",
            "org.matrix.msc3381.poll.end",
            "org.matrix.msc3381.v2.poll.end",
        ] {
            let start = unstable_start("$old", "org.matrix.msc3381.poll.disclosed");
            // Somebody else's end is none (the tally's rule).
            let events = [start.clone(), end(kind, "$old", "@mallory:x", 400)];
            assert_eq!(ids(&events), ["$old"], "{kind}");
            let events = [start, end(kind, "$old", "@amy:x", 400)];
            assert!(ids(&events).is_empty(), "{kind}");
        }
        let events = [
            standard_start("$std"),
            end("m.poll.end", "$std", "@amy:x", 400),
        ];
        assert!(ids(&events).is_empty());
        let events = [
            mixed_start("$mix"),
            end("m.poll.end", "$mix", "@amy:x", 400),
        ];
        assert!(ids(&events).is_empty());
        // An end of another poll ends only that one.
        let events = [
            standard_start("$std"),
            mixed_start("$mix"),
            end("m.poll.end", "$mix", "@amy:x", 400),
        ];
        assert_eq!(ids(&events), ["$std"]);
    }

    #[test]
    fn in_an_encrypted_room_only_what_came_encrypted_counts() {
        let plainly = |mut cached: Cached| {
            cached.encrypted = false;
            cached
        };
        // A poll the server put there is not listed, where the room is
        // encrypted or may be; in a room known not to be, it is.
        let made_up = plainly(standard_start("$fake"));
        let events = [standard_start("$real"), made_up];
        let listed = |plain: bool| {
            let mut ids: Vec<String> = waiting(&events, plain, ME)
                .into_iter()
                .map(|poll| poll.event_id)
                .collect();
            ids.sort();
            ids
        };
        assert_eq!(listed(false), ["$real"]);
        assert_eq!(listed(true), ["$fake", "$real"]);

        // Nor does a vote under my name or an end under the author's
        // take a real poll out.
        let events = [
            standard_start("$real"),
            plainly(standard_vote("$real", ME, 500, &["mon"])),
            plainly(end("m.poll.end", "$real", "@amy:x", 501)),
        ];
        assert_eq!(waiting(&events, false, ME).len(), 1);
        assert!(waiting(&events, true, ME).is_empty());
    }

    #[test]
    fn hidden_results_give_the_question_and_answers_and_nothing_of_the_votes() {
        let events = [
            unstable_start("$old", "org.matrix.msc3381.poll.undisclosed"),
            unstable_vote("$old", "@ben:x", 400, &["a"]),
            unstable_vote("$old", "@cleo:x", 401, &["a"]),
        ];
        let found = waiting(&events, false, ME);
        assert_eq!(
            found,
            [Waiting {
                event_id: "$old".into(),
                ts_ms: 100,
                question: "Lunch?".into(),
                answers: vec!["Pizza".into(), "Sushi".into()],
            }]
        );
        // What a front end is told of it names no voter and no count.
        let told = serde_json::to_string(&OpenPoll {
            room: "!r:x".to_owned(),
            room_name: "Lunch Club".into(),
            account: String::new(),
            event_id: found[0].event_id.clone(),
            ts_ms: found[0].ts_ms,
            question: found[0].question.clone(),
            answers: found[0].answers.clone(),
        })
        .unwrap();
        for word in ["ben", "cleo", "voter", "votes"] {
            assert!(!told.contains(word), "{told}");
        }
    }

    #[test]
    fn a_deleted_poll_is_none_and_an_edited_one_is_listed_once_as_it_is_now() {
        // Deleted: the cache keeps the event without what it said.
        let mut deleted = standard_start("$gone");
        deleted.event["content"] = json!({});
        deleted.event["unsigned"] = json!({"redacted_because": {"type": "m.room.redaction"}});
        assert!(ids(&[deleted]).is_empty());

        let edit = |id: &str, sender: &str, ts: u64, question: &str| {
            let new = json!({"org.matrix.msc3381.poll.start": {
                "question": {"org.matrix.msc1767.text": question},
                "answers": [
                    {"id": "a", "org.matrix.msc1767.text": "Pizza"},
                    {"id": "c", "org.matrix.msc1767.text": "Soup"},
                ],
            }});
            let mut content = new.clone();
            content["m.new_content"] = new;
            content["m.relates_to"] = json!({"rel_type": "m.replace", "event_id": "$old"});
            event("org.matrix.msc3381.poll.start", id, sender, ts, content)
        };
        let events = [
            edit("$e2", "@amy:x", 300, "Dinner?"),
            unstable_start("$old", "org.matrix.msc3381.poll.disclosed"),
            edit("$e1", "@amy:x", 200, "Brunch?"),
            // Not its author's: nothing of it.
            edit("$e3", "@mallory:x", 400, "Free money?"),
        ];
        let found = waiting(&events, false, ME);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].event_id, "$old");
        assert_eq!(found[0].ts_ms, 100);
        assert_eq!(found[0].question, "Dinner?");
        assert_eq!(found[0].answers, ["Pizza", "Soup"]);
    }

    #[test]
    fn what_was_sent_from_here_counts_before_the_cache_has_it() {
        let start = standard_start("$std");
        let sent = |event: Value| Cached {
            event,
            encrypted: true,
        };
        let voted = sent(sent_vote(ME, "$std", &["mon".to_owned()], 900));
        assert!(ids(&[start.clone(), voted.clone()]).is_empty());
        // Taken back after that: it waits again.
        let back = sent(sent_vote(ME, "$std", &[], 950));
        assert_eq!(ids(&[start.clone(), voted, back]), ["$std"]);
        // An end sent from here ends my own poll, and nobody else's.
        let ended = sent(sent_end(ME, "$std", 900));
        assert_eq!(ids(&[start, ended.clone()]), ["$std"]);
        let mut mine = standard_start("$std");
        mine.event["sender"] = json!(ME);
        assert!(ids(&[mine, ended]).is_empty());
    }

    #[test]
    fn the_newest_is_first() {
        let poll = |id: &str, ts_ms: u64| OpenPoll {
            room: "!r".to_owned(),
            event_id: id.into(),
            ts_ms,
            ..OpenPoll::default()
        };
        let mut polls = vec![poll("$b", 5), poll("$c", 9), poll("$a", 5)];
        newest_first(&mut polls);
        let order: Vec<&str> = polls.iter().map(|poll| poll.event_id.as_str()).collect();
        assert_eq!(order, ["$c", "$a", "$b"]);
    }
}

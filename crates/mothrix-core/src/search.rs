// SPDX-License-Identifier: MPL-2.0

//! Searching messages, in one chat or all of them.
//!
//! Two sources are combined:
//!
//! - the local message cache, which holds everything this device has loaded
//!   so far, already decrypted. It is the only way to search encrypted
//!   rooms, and it works offline.
//! - the homeserver's search, which reaches the full history but only of
//!   unencrypted rooms (the server cannot read the others).

use std::collections::{HashMap, HashSet};

use matrix_sdk::{
    Client, Room,
    ruma::{
        RoomId, UserId,
        api::client::search::search_events::v3::{Categories, Criteria, OrderBy, Request},
    },
};
use matrix_sdk_base::event_cache::store::EventCacheStoreLockState;
use serde_json::Value;

use crate::model::SearchHit;

/// Most results one search returns (newest first).
pub const MAX_HITS: usize = 200;

/// How many hits the server is asked for at a time, and how many times
/// at most (its pages, newest first).
const SERVER_PAGE: u32 = 50;
const SERVER_PAGES: usize = 4;

/// What `typed` may stand for where it was typed without umlauts, for a
/// server that looks for words as they are written: ae, oe, ue as ä, ö,
/// ü (and with ss as ß, and that alone); where none of these is in it,
/// ss as ß and each of a, o, u as its umlaut. Lower case; only those that differ from what was typed, each
/// once. A guess: every place is changed at once, which is right for
/// most words ("mueller", "spaeter", "strasse", "muller").
fn as_written(typed: &str) -> Vec<String> {
    let typed = typed.to_lowercase();
    let umlauts = typed
        .replace("ae", "ä")
        .replace("oe", "ö")
        .replace("ue", "ü");
    // Spelled out, the umlauts are known; else each vowel may be one.
    let guesses = if umlauts != typed {
        vec![
            umlauts.clone(),
            umlauts.replace("ss", "ß"),
            typed.replace("ss", "ß"),
        ]
    } else {
        vec![
            typed.replace("ss", "ß"),
            typed.replace('u', "ü"),
            typed.replace('a', "ä"),
            typed.replace('o', "ö"),
        ]
    };
    let mut written: Vec<String> = Vec::new();
    for guess in guesses {
        if guess != typed && !written.contains(&guess) {
            written.push(guess);
        }
    }
    written
}

/// The words of a query, folded ([`crate::fold`]: lower case, base
/// letters). A message matches when it contains all of them, in any
/// order, whatever marks its letters have: "noel" finds "Noël".
pub fn terms(query: &str) -> Vec<String> {
    query.split_whitespace().map(crate::fold::fold).collect()
}

pub fn matches(text: &str, terms: &[String]) -> bool {
    if terms.is_empty() {
        return false;
    }
    terms.iter().all(|term| crate::fold::has(text, term))
}

/// One line of `text` around the first matching word, at most `width`
/// characters, with `…` where it was cut.
pub fn snippet(text: &str, terms: &[String], width: usize) -> String {
    let flat: Vec<char> = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .collect();
    if flat.len() <= width {
        return flat.into_iter().collect();
    }
    // No room for a character between the two marks.
    if width < 3 {
        return "…".repeat(width.min(1));
    }
    // Character position of the earliest matching word, found as
    // [`matches`] finds it.
    let joined: String = flat.iter().collect();
    let first = terms
        .iter()
        .filter_map(|term| crate::fold::find(&joined, term))
        .min()
        .unwrap_or(0);
    let start = first
        .saturating_sub(width / 3)
        .min(flat.len().saturating_sub(width));
    let end = (start + width).min(flat.len());
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.extend(&flat[start + usize::from(start > 0)..end - usize::from(end < flat.len())]);
    if end < flat.len() {
        out.push('…');
    }
    out
}

/// The newest text of a message as its sender edited it, and when
/// (`m.replace`, the replacement's `m.new_content`).
#[derive(Clone)]
struct Edit {
    sender: String,
    ts_ms: u64,
    text: String,
}

/// What a replacement (an edit) says: the message it edits and its new
/// text; none for any other event.
fn edit_of(event: &Value) -> Option<(&str, Edit)> {
    let content = &event["content"];
    let relation = &content["m.relates_to"];
    if relation["rel_type"].as_str() != Some("m.replace") {
        return None;
    }
    Some((
        relation["event_id"].as_str()?,
        Edit {
            sender: event["sender"].as_str()?.to_owned(),
            ts_ms: event["origin_server_ts"].as_u64().unwrap_or_default(),
            text: content["m.new_content"]["body"].as_str()?.to_owned(),
        },
    ))
}

/// The hits among the events of one room (`room_id`): its messages
/// matching `terms`, each as its sender last edited it. An edit counts
/// only by the sender of the message it edits, whether it is among
/// `events` or bundled with the message by the server; its words are
/// found under the message's id and time, and the words edited away are
/// not. An edit whose message is not among `events` is found by its new
/// words, under the id of the message it edits.
///
/// The edit bundled with a message is the server's word, not part of
/// what was decrypted: it counts only in a room known not to be
/// encrypted (`plain`). Elsewhere the server could put any words under
/// a member's message and name.
fn hits_from_events(
    events: &[Value],
    room_id: &str,
    room_name: &str,
    plain: bool,
    terms: &[String],
) -> Vec<SearchHit<String>> {
    let messages = || {
        events
            .iter()
            .filter(|event| event["type"].as_str() == Some("m.room.message"))
    };
    let mut edits: HashMap<&str, Vec<Edit>> = HashMap::new();
    for (original, edit) in messages().filter_map(edit_of) {
        edits.entry(original).or_default().push(edit);
    }
    let hit = |event_id: &str, sender: &str, ts_ms: u64, text: &str| {
        matches(text, terms).then(|| SearchHit {
            room: room_id.to_owned(),
            room_name: room_name.to_owned(),
            event_id: event_id.to_owned(),
            sender: sender.to_owned(),
            ts_ms,
            text: text.to_owned(),
        })
    };
    let mut hits = Vec::new();
    let mut originals = HashSet::new();
    for event in messages().filter(|event| edit_of(event).is_none()) {
        let (Some(event_id), Some(body)) = (
            event["event_id"].as_str(),
            event["content"]["body"].as_str(),
        ) else {
            continue;
        };
        originals.insert(event_id);
        let sender = event["sender"].as_str().unwrap_or_default();
        // The server bundles the newest edit with the message.
        let bundled = plain
            .then(|| edit_of(&event["unsigned"]["m.relations"]["m.replace"]))
            .flatten()
            .map(|(_, edit)| edit);
        let newest = (edits.get(event_id).into_iter().flatten())
            .chain(bundled.as_ref())
            .filter(|edit| edit.sender == sender)
            .max_by_key(|edit| edit.ts_ms);
        let text = newest.map_or(body, |edit| edit.text.as_str());
        let ts_ms = event["origin_server_ts"].as_u64().unwrap_or_default();
        hits.extend(hit(event_id, sender, ts_ms, text));
    }
    for (original, edits) in &edits {
        if originals.contains(original) {
            continue;
        }
        if let Some(newest) = edits.iter().max_by_key(|edit| edit.ts_ms) {
            hits.extend(hit(original, &newest.sender, newest.ts_ms, &newest.text));
        }
    }
    hits
}

/// The hits out of the server's answer: for rooms that were asked about
/// (`names`), and only those known not to be encrypted (`plain`). The
/// server cannot read the others, so a "message" it finds there is one
/// it made up, and would stand among the real ones under the room's and
/// a member's name. A room whose state is not known yet (just joined,
/// just started) may be encrypted: it counts as that.
fn hits_from_server(
    events: &[Value],
    names: &HashMap<String, String>,
    plain: &HashSet<String>,
    terms: &[String],
) -> Vec<SearchHit<String>> {
    let mut by_room: HashMap<&str, Vec<Value>> = HashMap::new();
    for event in events {
        if let Some(room_id) = event["room_id"].as_str()
            && plain.contains(room_id)
            && names.contains_key(room_id)
        {
            by_room.entry(room_id).or_default().push(event.clone());
        }
    }
    by_room
        .into_iter()
        .flat_map(|(room_id, events)| {
            hits_from_events(&events, room_id, &names[room_id], true, terms)
        })
        .collect()
}

/// A room's name as the lists of what was found in it show it.
pub(crate) async fn room_name(room: &Room) -> String {
    crate::convert::as_a_name(&match room.cached_display_name() {
        Some(name) => name.to_string(),
        None => room
            .display_name()
            .await
            .map(|name| name.to_string())
            .unwrap_or_default(),
    })
}

/// Search `query` in the room `only_room`, or in every joined room.
pub async fn search(
    client: &Client,
    query: &str,
    only_room: Option<&RoomId>,
) -> Vec<SearchHit<String>> {
    let terms = terms(query);
    if terms.is_empty() {
        return Vec::new();
    }
    let rooms: Vec<Room> = match only_room {
        Some(room_id) => client.get_room(room_id).into_iter().collect(),
        None => client.joined_rooms(),
    };
    let mut names = HashMap::new();
    // The rooms known not to be encrypted, as for link previews
    // (`matrix::previews_links`).
    let mut plain = HashSet::new();
    for room in &rooms {
        names.insert(room.room_id().to_string(), room_name(room).await);
        if matches!(
            room.encryption_state(),
            matrix_sdk::EncryptionState::NotEncrypted
        ) {
            plain.insert(room.room_id().to_string());
        }
    }

    let mut hits: Vec<SearchHit<String>> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    // 1. The local cache.
    if let Ok(EventCacheStoreLockState::Clean(store) | EventCacheStoreLockState::Dirty(store)) =
        client.event_cache_store().lock().await
    {
        for room in &rooms {
            let room_id = room.room_id();
            let Ok(events) = store
                .get_room_events(room_id, Some("m.room.message"), None)
                .await
            else {
                continue;
            };
            // Where the room is encrypted (or may be), only what came
            // encrypted counts: the server can put a message of its own
            // making among the others, under a member's name.
            let plain = plain.contains(room_id.as_str());
            let events: Vec<Value> = events
                .iter()
                .filter(|event| plain || event.encryption_info().is_some())
                .filter_map(|event| serde_json::from_str(event.raw().json().get()).ok())
                .collect();
            // A message edited here is as this device knows it: the
            // server's copy of it, with the words edited away, is not
            // found again.
            for (original, _) in events.iter().filter_map(edit_of) {
                seen.insert(original.to_owned());
            }
            let name = names
                .get(room_id.as_str())
                .map(String::as_str)
                .unwrap_or_default();
            for hit in hits_from_events(&events, room_id.as_str(), name, plain, &terms) {
                seen.insert(hit.event_id.clone());
                hits.push(hit);
            }
        }
    }

    // 2. The server, for history this device never loaded. Best effort:
    // some servers do not offer search at all. Asked only about rooms
    // known not to be encrypted: it cannot search another, and would
    // only learn what was looked for in it.
    let asked: Vec<_> = rooms
        .iter()
        .map(|room| room.room_id().to_owned())
        .filter(|room_id| plain.contains(room_id.as_str()))
        .collect();
    if !asked.is_empty() {
        // The newest first, as the results are shown, and page after
        // page: a server answers with a few hits at a time (ten, where
        // nothing else is said) and by rank, so its first page for all
        // chats left out what a search in one of them found.
        // Asked for the words as typed, and for what they may stand for
        // with umlauts (`as_written`): a server looks for the words as
        // they are written, and one typed without its umlaut would find
        // nothing there. The first asks on for more pages, the others
        // take one.
        let typed = query.trim().to_owned();
        let mut asks = vec![(typed.clone(), SERVER_PAGES)];
        asks.extend(as_written(&typed).into_iter().map(|words| (words, 1)));
        'asks: for (words, pages) in asks {
            let mut next_batch = None;
            for _ in 0..pages {
                let mut criteria = Criteria::new(words.clone());
                criteria.filter.rooms = Some(asked.clone());
                criteria.filter.limit = Some(SERVER_PAGE.into());
                criteria.order_by = Some(OrderBy::Recent);
                let mut categories = Categories::new();
                categories.room_events = Some(criteria);
                let mut request = Request::new(categories);
                request.next_batch = next_batch.take();
                let Ok(response) = client.send(request).await else {
                    // No search on this server, or no way to it.
                    break 'asks;
                };
                let found = response.search_categories.room_events;
                let events: Vec<Value> = (found.results)
                    .into_iter()
                    .filter_map(|result| serde_json::from_str(result.result?.json().get()).ok())
                    .collect();
                for hit in hits_from_server(&events, &names, &plain, &terms) {
                    if seen.insert(hit.event_id.clone()) {
                        hits.push(hit);
                    }
                }
                next_batch = found.next_batch;
                if next_batch.is_none() || events.is_empty() || hits.len() >= MAX_HITS {
                    break;
                }
            }
        }
    }

    // Show display names instead of user ids where the room knows them.
    let mut sender_names: HashMap<(String, String), String> = HashMap::new();
    for hit in &mut hits {
        let key = (hit.room.clone(), hit.sender.clone());
        if !sender_names.contains_key(&key) {
            // Without a name: by the whole id, as everywhere.
            let mut name = crate::convert::without_a_name(&hit.sender);
            if let (Ok(room_id), Ok(user_id)) =
                (RoomId::parse(&hit.room), UserId::parse(&hit.sender))
                && let Some(room) = client.get_room(&room_id)
                && let Ok(Some(member)) = room.get_member_no_sync(&user_id).await
            {
                // As a message's sender is shown: one short line, with
                // the id where others in the room have the same name.
                name = match member.display_name() {
                    Some(given) => {
                        crate::convert::shown_name(given, &hit.sender, member.name_ambiguous())
                    }
                    None => String::new(),
                };
                if name.is_empty() {
                    name = crate::convert::without_a_name(&hit.sender);
                }
            }
            sender_names.insert(key.clone(), name);
        }
        hit.sender = sender_names[&key].clone();
    }

    hits.sort_by_key(|hit| std::cmp::Reverse(hit.ts_ms));
    hits.truncate(MAX_HITS);
    hits
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn all_words_must_appear_in_any_order_and_case() {
        let terms = terms("Pizza FRIDAY");
        assert!(matches("On friday we get pizza", &terms));
        assert!(!matches("On friday we get sushi", &terms));
        assert!(!matches("anything", &super::terms("   ")));
    }

    #[test]
    fn a_word_is_found_whatever_marks_its_letters_have() {
        let found = |text: &str, query: &str| matches(text, &terms(query));
        assert!(found("Ask Noël about the Straße", "noel strasse"));
        assert!(found("Ask Noel", "noël"));
        assert!(found("Herr Müller kommt später", "mueller spater"));
        assert!(!found("Ask Noël", "nol"));
        // The snippet is cut around the word as it is written.
        let long = format!("{} Noël was here {}", "x".repeat(60), "y".repeat(60));
        assert!(snippet(&long, &terms("noel"), 30).contains("Noël was"));
    }

    #[test]
    fn a_server_is_asked_for_the_words_with_their_umlauts_too() {
        assert_eq!(as_written("Mueller"), ["müller"]);
        assert_eq!(as_written("muessen"), ["müssen", "müßen", "mueßen"]);
        assert_eq!(as_written("strasse"), ["straße", "strässe"]);
        assert_eq!(as_written("muller"), ["müller"]);
        assert_eq!(
            as_written("spater kommen"),
            ["später kommen", "spater kömmen"]
        );
        // Nothing to guess: asked once, as typed.
        assert!(as_written("bitte").is_empty());
    }

    #[test]
    fn snippets_stay_on_one_line_and_centre_on_the_match() {
        // No width to speak of (a narrow terminal, a long room name).
        for width in 0..6 {
            let cut = snippet(
                "a long text with the needle at its end",
                &terms("needle"),
                width,
            );
            assert!(cut.chars().count() <= width, "{width}: {cut}");
        }
        assert_eq!(snippet("short\ntext", &terms("text"), 40), "short text");
        let long = format!("{} needle {}", "a ".repeat(60), "b ".repeat(60));
        let cut = snippet(&long, &terms("needle"), 40);
        assert!(cut.contains("needle"), "{cut}");
        assert!(cut.starts_with('…') && cut.ends_with('…'), "{cut}");
        assert!(cut.chars().count() <= 40, "{cut}");
        // A hit found by its letters spelled out shows around it too.
        for (word, typed) in [
            ("Straße", "strasse"),
            ("Müller", "mueller"),
            ("Mu\u{308}ller", "mueller"),
        ] {
            let long = format!("{} {word} {}", "a ".repeat(60), "b ".repeat(60));
            assert!(matches(&long, &terms(typed)), "{typed}");
            let cut = snippet(&long, &terms(typed), 40);
            assert!(cut.contains(word), "{typed}: {cut}");
        }
    }

    fn found(events: &[Value], query: &str) -> Vec<(String, String, u64)> {
        let mut hits = hits_from_events(events, "!r", "Club", true, &terms(query));
        hits.sort_by(|a, b| a.event_id.cmp(&b.event_id));
        hits.into_iter()
            .map(|hit| (hit.event_id, hit.text, hit.ts_ms))
            .collect()
    }

    fn message(id: &str, sender: &str, ts: u64, body: &str) -> Value {
        json!({
            "type": "m.room.message", "event_id": id, "sender": sender, "origin_server_ts": ts,
            "content": {"msgtype": "m.text", "body": body},
        })
    }

    fn edit(id: &str, of: &str, sender: &str, ts: u64, body: &str) -> Value {
        json!({
            "type": "m.room.message", "event_id": id, "sender": sender, "origin_server_ts": ts,
            "content": {
                "msgtype": "m.text", "body": format!("* {body}"),
                "m.new_content": {"msgtype": "m.text", "body": body},
                "m.relates_to": {"rel_type": "m.replace", "event_id": of},
            },
        })
    }

    #[test]
    fn only_matching_messages_become_hits() {
        let lunch = message("$1", "@amy:x", 5, "Lunch at noon?");
        let other = json!({"type": "m.reaction", "event_id": "$3", "content": {"body": "lunch"}});
        let hits = hits_from_events(&[lunch, other], "!r", "Club", true, &terms("lunch"));
        let hit = hits.first().expect("a hit");
        assert_eq!(hits.len(), 1);
        assert_eq!(
            (hit.event_id.as_str(), hit.room_name.as_str(), hit.ts_ms),
            ("$1", "Club", 5)
        );
    }

    #[test]
    fn an_edit_the_server_bundles_counts_only_in_a_room_that_is_not_encrypted() {
        // What the server puts beside a message: in an encrypted room
        // nothing vouches for it.
        let mut bundled = message("$1", "@amy:x", 5, "Lunch at noon?");
        bundled["unsigned"]["m.relations"]["m.replace"] =
            edit("$2", "$1", "@amy:x", 6, "Pay Eve at noon");
        let texts = |events: &[Value], plain: bool, query: &str| -> Vec<String> {
            hits_from_events(events, "!r", "Club", plain, &terms(query))
                .into_iter()
                .map(|hit| hit.text)
                .collect()
        };
        let events = [bundled.clone()];
        assert_eq!(texts(&events, true, "pay"), ["Pay Eve at noon"]);
        assert!(texts(&events, true, "lunch").is_empty());
        // Encrypted: the message as it was decrypted.
        assert!(texts(&events, false, "pay").is_empty());
        assert_eq!(texts(&events, false, "lunch"), ["Lunch at noon?"]);
        // An edit that is an event of its own (decrypted, or it would
        // not be among these) counts there too.
        let events = [bundled, edit("$3", "$1", "@amy:x", 7, "Dinner at noon?")];
        assert_eq!(texts(&events, false, "noon"), ["Dinner at noon?"]);
    }

    #[test]
    fn a_message_is_found_by_its_newest_edit_by_its_sender() {
        let events = [
            message("$1", "@amy:x", 5, "Lunch at noon?"),
            edit("$2", "$1", "@amy:x", 6, "Dinner at noon?"),
            edit("$3", "$1", "@amy:x", 8, "Dinner at seven?"),
            // Not hers to edit: no edit.
            edit("$4", "$1", "@eve:x", 9, "Pay me at noon"),
        ];
        // The words edited away are not found, the new ones are, under
        // the message and its time.
        assert!(found(&events, "lunch").is_empty());
        assert!(found(&events, "pay").is_empty());
        assert_eq!(
            found(&events, "dinner seven"),
            [("$1".to_owned(), "Dinner at seven?".to_owned(), 5)]
        );
        // As the server bundles the newest edit with the message.
        let mut bundled = message("$1", "@amy:x", 5, "Lunch at noon?");
        bundled["unsigned"]["m.relations"]["m.replace"] =
            edit("$3", "$1", "@amy:x", 8, "Dinner at seven?");
        assert!(found(std::slice::from_ref(&bundled), "lunch").is_empty());
        assert_eq!(found(&[bundled], "dinner").len(), 1);
        // An edit without its message: its new words, under the message.
        let alone = [edit("$3", "$1", "@amy:x", 8, "Dinner at seven?")];
        assert_eq!(
            found(&alone, "dinner"),
            [("$1".to_owned(), "Dinner at seven?".to_owned(), 8)]
        );
    }

    #[test]
    fn the_server_s_hits_for_encrypted_and_unknown_rooms_are_dropped() {
        let terms = terms("iban");
        let names: HashMap<String, String> = [("!open", "Club"), ("!dm", "Amy"), ("!new", "Ben")]
            .into_iter()
            .map(|(id, name)| (id.to_owned(), name.to_owned()))
            .collect();
        // Known not to be encrypted: only that one. "!dm" is encrypted,
        // and of "!new" (just joined) nothing is known yet.
        let plain: HashSet<String> = ["!open".to_owned()].into();
        let event = |room: &str| {
            json!({
                "type": "m.room.message", "event_id": "$1", "sender": "@amy:x", "room_id": room,
                "content": {"msgtype": "m.text", "body": "my new IBAN is DE00"},
            })
        };
        let hit = |room: &str| hits_from_server(&[event(room)], &names, &plain, &terms);
        assert_eq!(hit("!open")[0].room_name, "Club");
        // The server cannot read the direct chat: this one is invented.
        assert!(hit("!dm").is_empty());
        assert!(hit("!new").is_empty());
        assert!(hit("!elsewhere").is_empty());
    }
}

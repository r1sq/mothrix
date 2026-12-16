// SPDX-License-Identifier: MPL-2.0

//! `mothrix events`: a room's newest events printed as their shapes,
//! every word of a message replaced by how it is built, so that what a
//! server sends can be shared without what was said.

use anyhow::{Context, Result, bail};
use matrix_sdk::{Client, ruma::UInt};
use serde_json::Value;

use crate::convert;

/// Replace every string, number and list item in `value` by its type, but
/// keep the structure (keys) and a handful of fields that describe the
/// event's format rather than its text. A message's text says only how it
/// is built ([`text_shape`], [`html_shape`]): how many lines, which of
/// them quoted, which HTML tags. Lets people share what a room's events
/// look like without sharing what was said.
pub fn shape_of(value: &Value) -> Value {
    const KEEP: [&str; 8] = [
        "msgtype",
        "rel_type",
        "kind",
        "max_selections",
        "membership",
        "format",
        "algorithm",
        "mimetype",
    ];
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, inner)| {
                    let kept =
                        KEEP.contains(&key.as_str()) && !inner.is_object() && !inner.is_array();
                    let shape = match (key.as_str(), inner) {
                        _ if kept => inner.clone(),
                        ("body", Value::String(text)) => Value::String(text_shape(text)),
                        ("formatted_body", Value::String(html)) => Value::String(html_shape(html)),
                        _ => shape_of(inner),
                    };
                    (key.clone(), shape)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().take(3).map(shape_of).collect()),
        Value::String(_) => Value::String("<text>".to_owned()),
        Value::Number(_) => Value::String("<number>".to_owned()),
        other => other.clone(),
    }
}

/// Which of `rooms` (id, name) `typed` means: the one of that id, else
/// the one of that name (whatever its case), else the only one whose name
/// has it in it. Several of those: an error that names them, rather than
/// a guess.
fn pick_room(rooms: &[(&str, &str)], typed: &str) -> Result<Option<usize>> {
    if let Some(at) = rooms.iter().position(|(id, _)| *id == typed) {
        return Ok(Some(at));
    }
    let wanted = typed.to_lowercase();
    let named: Vec<usize> = (0..rooms.len())
        .filter(|at| rooms[*at].1.to_lowercase() == wanted)
        .collect();
    let found: Vec<usize> = if named.is_empty() {
        (0..rooms.len())
            .filter(|at| rooms[*at].1.to_lowercase().contains(&wanted))
            .collect()
    } else {
        named
    };
    match found[..] {
        [] => Ok(None),
        [at] => Ok(Some(at)),
        _ => {
            let names: Vec<String> = found
                .iter()
                .map(|at| format!("\"{}\"", crate::message::for_terminal(rooms[*at].1)))
                .collect();
            bail!(
                "several rooms are named like that: {}; give more of the name",
                names.join(", ")
            )
        }
    }
}

/// How a plain text is built, without a word of it: its lines, those
/// quoted (`>`), and whether it begins with the quote some clients put in
/// front of a reply (`> <@user:server> …`).
fn text_shape(text: &str) -> String {
    let lines = text.lines().count();
    let quoted = text.lines().filter(|line| line.starts_with('>')).count();
    let mut shape = format!("<text: {lines} line{}", if lines == 1 { "" } else { "s" });
    if quoted > 0 {
        let first = text.lines().next().unwrap_or_default();
        let at = if first.starts_with('>') {
            "from the first line"
        } else {
            "further down"
        };
        shape.push_str(&format!(", {quoted} quoted {at}"));
        if first.starts_with("> <@") || first.starts_with("> * <@") {
            shape.push_str(", starting with a user's id");
        }
    }
    // HTML where plain text belongs (a client that copies a message's
    // HTML into `body`): which tags, and in how many lines, apart for
    // the quoted lines and the others.
    let tagged = |quoted: bool| {
        let mut tags: Vec<&str> = Vec::new();
        let mut count = 0;
        for line in text.lines().filter(|line| line.starts_with('>') == quoted) {
            let found = tags_in(line);
            if !found.is_empty() {
                count += 1;
            }
            for tag in found {
                if !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
        }
        (count, tags.join(" "))
    };
    let (in_quote, tags) = tagged(true);
    if in_quote > 0 {
        shape.push_str(&format!(", HTML tags in {in_quote} quoted ({tags})"));
    }
    let (in_own, tags) = tagged(false);
    if in_own > 0 {
        shape.push_str(&format!(", HTML tags in {in_own} not quoted ({tags})"));
    }
    shape.push('>');
    shape
}

/// The HTML tags written out in a line of plain text, by name: only
/// names HTML has, so that no word somebody put in angle brackets is
/// said.
fn tags_in(line: &str) -> Vec<&'static str> {
    const TAGS: [&str; 24] = [
        "p",
        "br",
        "b",
        "i",
        "u",
        "s",
        "a",
        "em",
        "strong",
        "del",
        "code",
        "pre",
        "blockquote",
        "ul",
        "ol",
        "li",
        "h1",
        "h2",
        "h3",
        "h4",
        "span",
        "div",
        "mx-reply",
        "font",
    ];
    let mut found = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        let name = rest.strip_prefix('/').unwrap_or(rest);
        let end = name
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .unwrap_or(name.len());
        let closes = name[end..].starts_with(['>', ' ', '/']);
        if let Some(tag) = TAGS
            .iter()
            .find(|tag| name[..end].eq_ignore_ascii_case(tag))
            && closes
            && !found.contains(tag)
        {
            found.push(*tag);
        }
    }
    found
}

/// How an HTML text is built, without a word of it: its tags in the order
/// they first come, a link said by what it points at (a person, a room,
/// a message, elsewhere).
fn html_shape(html: &str) -> String {
    let mut tags: Vec<String> = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect::<String>()
            .to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        let tag = if name == "a" {
            let end = rest.find('>').unwrap_or(rest.len());
            let attributes = &rest[..end];
            let to = if attributes.contains("matrix.to/#/@") {
                "person"
            } else if attributes.contains("matrix.to/#/!") || attributes.contains("matrix.to/#/#") {
                if attributes.contains("/$") {
                    "message"
                } else {
                    "room"
                }
            } else {
                "elsewhere"
            };
            format!("a({to})")
        } else {
            name
        };
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    if tags.is_empty() {
        "<html: no tags>".to_owned()
    } else {
        format!("<html: {}>", tags.join(" "))
    }
}

/// Print the most recent events of a room: type, sender, and the shape of
/// the content (no message text).
pub async fn print_events(client: &Client, room_name: Option<&str>, limit: u32) -> Result<()> {
    let mut rooms = Vec::new();
    for room in client.joined_rooms() {
        let name = room
            .display_name()
            .await
            .map(|name| name.to_string())
            .unwrap_or_default();
        rooms.push((room, name));
    }
    let (room, name) = match room_name {
        // Without a name, the first room.
        None => rooms.into_iter().next(),
        Some(typed) => {
            let listed: Vec<(&str, &str)> = rooms
                .iter()
                .map(|(room, name)| (room.room_id().as_str(), name.as_str()))
                .collect();
            pick_room(&listed, typed)?.map(|at| rooms.swap_remove(at))
        }
    }
    .context(
        "no such room among this account's (another account: --profile NAME; \
         start mothrix once so it knows its rooms, then pass part of the room's name)",
    )?;
    // The name, and below the types and senders, are other people's
    // text: nothing of it is to be obeyed by the terminal.
    println!(
        "# {}  ({limit} events, newest first; no words, only how texts are built)",
        crate::message::for_terminal(&name)
    );

    let mut options = matrix_sdk::room::MessagesOptions::backward();
    options.limit = UInt::from(limit);
    let messages = room
        .messages(options)
        .await
        .context("could not read the room's history")?;
    for event in messages.chunk {
        let Ok(value) = serde_json::from_str::<Value>(event.raw().json().get()) else {
            continue;
        };
        let sender = value["sender"].as_str().unwrap_or("?");
        let line = format!(
            "{}  from {}\n    {}",
            value["type"].as_str().unwrap_or("?"),
            convert::localpart(sender),
            shape_of(&value["content"]),
        );
        println!("{}", crate::message::for_terminal(&line));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{pick_room, shape_of};

    #[test]
    fn a_room_is_picked_by_its_id_its_whole_name_or_the_only_name_with_it() {
        let rooms = [
            ("!a:x", "Berlin Support"),
            ("!b:x", "Berlin Support Info"),
            ("!C:x", "Hamburg"),
        ];
        // The whole name wins over one that only has it in it.
        assert_eq!(pick_room(&rooms, "berlin support").unwrap(), Some(0));
        assert_eq!(pick_room(&rooms, "info").unwrap(), Some(1));
        // An id as it is, upper case and all.
        assert_eq!(pick_room(&rooms, "!C:x").unwrap(), Some(2));
        assert_eq!(pick_room(&rooms, "Munich").unwrap(), None);
        // Several: no guess.
        let error = pick_room(&rooms, "berlin").unwrap_err().to_string();
        assert!(error.contains("\"Berlin Support Info\""), "{error}");
    }

    #[test]
    fn event_shapes_keep_structure_but_hide_text() {
        let shape = shape_of(&serde_json::json!({
            "msgtype": "m.text",
            "body": "secret words",
            "m.poll": {"kind": "m.disclosed", "max_selections": 2, "answers": [{"m.id": "a"}]},
            "m.relates_to": {"rel_type": "m.reference", "event_id": "$abc"},
        }));
        assert_eq!(shape["msgtype"], "m.text");
        assert_eq!(shape["body"], "<text: 1 line>");
        assert_eq!(shape["m.poll"]["kind"], "m.disclosed");
        assert_eq!(shape["m.poll"]["max_selections"], 2);
        assert_eq!(shape["m.poll"]["answers"][0]["m.id"], "<text>");
        assert_eq!(shape["m.relates_to"]["rel_type"], "m.reference");
        assert_eq!(shape["m.relates_to"]["event_id"], "<text>");

        // How a message is built, without its words.
        let shape = shape_of(&serde_json::json!({
            "body": "> <@amy:x> secret\n> more\n\nmy answer",
            "formatted_body": "<mx-reply><blockquote><a href=\"https://matrix.to/#/!r:x/$e\">In reply to</a> \
                <a href=\"https://matrix.to/#/@amy:x\">Amy</a><br>secret</blockquote></mx-reply><p>my <b>answer</b></p>",
            "m.new_content": {"body": "> quoted later?\nno: first"},
        }));
        assert_eq!(
            shape["body"],
            "<text: 4 lines, 2 quoted from the first line, starting with a user's id>"
        );
        assert_eq!(
            shape["formatted_body"],
            "<html: mx-reply blockquote a(message) a(person) br p b>"
        );
        assert_eq!(
            shape["m.new_content"]["body"],
            "<text: 2 lines, 1 quoted from the first line>"
        );
        let shown = shape.to_string();
        assert!(!shown.contains("secret") && !shown.contains("amy") && !shown.contains("answer"));

        // HTML written into the plain text is said by its tags alone,
        // apart for the quote and the rest; a word in angle brackets is
        // not a tag.
        let shape = shape_of(&serde_json::json!({
            "body": "> <@amy:x> <p>secret</p><p>more</p>\n\n<p>my <b>answer</b></p>\n<hidden> x </p>\nplain",
        }));
        assert_eq!(
            shape["body"],
            "<text: 5 lines, 1 quoted from the first line, starting with a user's id, \
             HTML tags in 1 quoted (p), HTML tags in 2 not quoted (p b)>"
        );
        assert!(!shape.to_string().contains("hidden"));
    }
}

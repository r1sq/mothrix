// SPDX-License-Identifier: MPL-2.0
//! Who a text mentions: the `@Name`s in it that were completed from the
//! member list, alike in every front end. Which of them go out with a
//! message ([`kept`]), who each stands for ([`each`]), and a sent
//! message's mentions made what was typed again, to edit it ([`of_html`],
//! [`typed`]). A name inside code is no mention: links are not shown
//! there, and nobody is to be notified for a piece of code.

use std::ops::Range;

use matrix_sdk::ruma::{MatrixToUri, matrix_uri::MatrixId};

use crate::model::Member;

/// Where the Markdown `text` has code: spans in backticks and blocks,
/// with their marks. Read by the parser that makes the message's HTML.
fn code(text: &str) -> Vec<Range<usize>> {
    use pulldown_cmark::{Event, Options, Parser, Tag};
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    Parser::new_ext(text, options)
        .into_offset_iter()
        .filter(|(event, _)| matches!(event, Event::Code(_) | Event::Start(Tag::CodeBlock(_))))
        .map(|(_, at)| at)
        .collect()
}

/// Where `name` stands in `text` as a word: "Ann" is not in "Anna", nor
/// "@Ann" in "x@Ann".
fn words<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = usize> + 'a {
    let part_of_word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    text.match_indices(name)
        .map(|(at, _)| at)
        .filter(move |at| {
            !name.is_empty()
                && !part_of_word(text[..*at].chars().next_back())
                && !part_of_word(text[at + name.len()..].chars().next())
        })
}

/// Each `@Name` of `mentions` in `text`, in its order, and who it is for.
/// Of several people of one name the first standing is for the one
/// completed first, the next for the next (see [`kept`]).
pub fn each<'a>(text: &str, mentions: &'a [Member]) -> Vec<(Range<usize>, &'a Member)> {
    let mut names: Vec<&str> = mentions
        .iter()
        .map(|member| member.name.as_str())
        .filter(|name| !name.is_empty())
        .collect();
    // Longest first, so "@Amy Winter" is not cut short by "@Amy".
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    names.dedup();
    if names.is_empty() || !text.contains('@') {
        return Vec::new();
    }
    let mut taken = code(text);
    let mut found: Vec<(Range<usize>, &'a Member)> = Vec::new();
    for name in names {
        let tag = format!("@{name}");
        let people: Vec<&'a Member> = mentions
            .iter()
            .filter(|member| member.name == name)
            .collect();
        let places: Vec<Range<usize>> = words(text, &tag)
            .map(|at| at..at + tag.len())
            .filter(|at| {
                !taken
                    .iter()
                    .any(|other| at.start < other.end && other.start < at.end)
            })
            .collect();
        // The last one of the name stands for the rest too.
        let last = people.len() - 1;
        for (nth, at) in places.into_iter().enumerate() {
            taken.push(at.clone());
            found.push((at, people[nth.min(last)]));
        }
    }
    found.sort_by_key(|(at, _)| at.start);
    found
}

/// The people completed with @ who go out with `text` as mentioned (in
/// the order they were completed, one who was completed again named
/// again): those whose name survived the editing. Each once, but where
/// several people have one name: then as many of them as it stands
/// there, the ones completed last. (The wrong one completed and deleted
/// again, then the right one: the name stands there once, for the
/// right one.)
pub fn kept(text: &str, mentions: Vec<Member>) -> Vec<Member> {
    let standing = each(text, &mentions);
    let keeps: Vec<bool> = mentions
        .iter()
        .enumerate()
        .map(|(index, member)| {
            let same = |other: &&Member| other.name == member.name;
            let count = standing.iter().filter(|(_, other)| same(other)).count();
            let one_person = mentions
                .iter()
                .filter(same)
                .all(|other| other.user_id == member.user_id);
            if one_person {
                count > 0 && !mentions[..index].iter().any(|other| same(&other))
            } else {
                mentions[index + 1..].iter().filter(same).count() < count
            }
        })
        .collect();
    mentions
        .into_iter()
        .zip(keeps)
        .filter_map(|(member, keep)| keep.then_some(member))
        .collect()
}

/// Whom a message's `html` links to, in its order, by the words of the
/// link; with how many times the name stands before it in the message's
/// words (another "Amy" there is no mention).
pub fn of_html(html: &str) -> Vec<(Member, usize)> {
    let mut found = Vec::new();
    let mut said = String::new();
    let mut link: Option<(String, usize)> = None;
    // The quote in front of a reply is not the message's own.
    let mut rest = html.rsplit_once("</mx-reply>").map_or(html, |(_, own)| own);
    while !rest.is_empty() {
        let text = rest.find('<').unwrap_or(rest.len());
        said.push_str(&unescaped(&rest[..text]));
        rest = &rest[text..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        if tag == "/a" {
            if let Some((user_id, from)) = link.take() {
                // (Some clients write the @ into the link.)
                let name = said[from..].trim_start_matches('@').to_owned();
                let before = words(&said[..from], &name).count();
                if !name.is_empty() {
                    found.push((Member { user_id, name }, before));
                }
            }
        } else if let Some(address) = tag
            .strip_prefix("a ")
            .and_then(|tag| tag.split_once("href=\""))
            .and_then(|(_, address)| address.split_once('"'))
            .map(|(address, _)| unescaped(address))
        {
            link = match MatrixToUri::parse(&address).map(|uri| uri.id().clone()) {
                Ok(MatrixId::User(user_id)) => Some((user_id.to_string(), said.len())),
                _ => None,
            };
        } else if matches!(tag.trim_end_matches([' ', '/']), "br" | "p" | "/p" | "li") {
            // Words of two lines are not one word.
            said.push('\n');
        }
    }
    found
}

/// HTML text as what it says.
fn unescaped(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&amp;", "&")
}

/// A sent message's `body` as it was typed, an `@` in front of each name
/// that is one of `mentions` ([`of_html`]), and the people of them, for
/// the message box: sent again, they are mentioned as before.
pub fn typed(body: &str, mentions: &[(Member, usize)]) -> (String, Vec<Member>) {
    let mut places: Vec<(usize, &Member)> = Vec::new();
    for (member, before) in mentions {
        if let Some(at) = words(body, &member.name).nth(*before)
            && !places.iter().any(|(other, _)| *other == at)
        {
            places.push((at, member));
        }
    }
    places.sort_by_key(|(at, _)| *at);
    let mut text = String::with_capacity(body.len() + places.len());
    let mut done = 0;
    for (at, _) in &places {
        text.push_str(&body[done..*at]);
        if !text.ends_with('@') {
            text.push('@');
        }
        done = *at;
    }
    text.push_str(&body[done..]);
    let people = places.into_iter().map(|(_, member)| member.clone());
    (text, people.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(user_id: &str, name: &str) -> Member {
        Member {
            user_id: user_id.into(),
            name: name.into(),
        }
    }

    fn ids(members: &[Member]) -> Vec<&str> {
        members.iter().map(|m| m.user_id.as_str()).collect()
    }

    #[test]
    fn of_two_people_with_one_name_the_one_completed_last_is_meant() {
        let one = member("@alex1:x", "Alex");
        let two = member("@alex2:x", "Alex");
        // The wrong one completed and deleted, then the right one.
        let both = vec![one.clone(), two.clone()];
        assert_eq!(ids(&kept("@Alex please call", both.clone())), ["@alex2:x"]);
        // Back to the first after all.
        let again = vec![one.clone(), two.clone(), one.clone()];
        assert_eq!(ids(&kept("@Alex please call", again)), ["@alex1:x"]);
        // Both named: each stands for its own.
        let text = "@Alex and @Alex";
        let kept = kept(text, both);
        assert_eq!(ids(&kept), ["@alex1:x", "@alex2:x"]);
        let each: Vec<&str> = each(text, &kept)
            .into_iter()
            .map(|(_, member)| member.user_id.as_str())
            .collect();
        assert_eq!(each, ["@alex1:x", "@alex2:x"]);
    }

    #[test]
    fn a_name_in_code_or_inside_a_word_is_no_mention() {
        let amy = [member("@amy:x", "Amy")];
        for text in [
            "`@Amy`",
            "```\n@Amy\n```",
            "see ``a ` @Amy`` there",
            "x@Amy",
            "@Amyx",
        ] {
            assert!(each(text, &amy).is_empty(), "{text}");
            assert!(kept(text, amy.to_vec()).is_empty(), "{text}");
        }
        let text = "`@Amy` is @Amy, @Amy";
        let found: Vec<_> = each(text, &amy).into_iter().map(|(at, _)| at).collect();
        assert_eq!(found, [10..14, 16..20]);
        // A longer name is not taken for a shorter one.
        let two = [amy[0].clone(), member("@aw:x", "Amy Winter")];
        let found: Vec<_> = each("@Amy Winter and @Amy", &two)
            .into_iter()
            .map(|(at, member)| (at.start, member.user_id.as_str()))
            .collect();
        assert_eq!(found, [(0, "@aw:x"), (16, "@amy:x")]);
    }

    #[test]
    fn a_sent_message_is_typed_again_with_its_mentions() {
        let people = [
            member("@amy:x.org", "Amy"),
            member("@bo:x.org", "Bo & <Co>"),
        ];
        for text in [
            "Amy? @Amy can you **come** with @Bo & <Co>, @Amy?",
            "`Amy` no, @Amy",
            "one\n\n- @Amy\n- Amy",
            "no one",
        ] {
            let sent = crate::matrix::MessageParts::new(text, &people, false);
            let mentions = of_html(sent.html.as_deref().unwrap_or_default());
            let (again, named) = typed(&sent.plain, &mentions);
            assert_eq!(again, text);
            // Sent once more, it is the message it was.
            let resent = crate::matrix::MessageParts::new(&again, &kept(&again, named), false);
            assert_eq!(resent.html, sent.html, "{text}");
            assert_eq!(resent.mentioned, sent.mentioned, "{text}");
        }
        // The people a reply's quote names are not the reply's.
        let quoted = "<mx-reply><a href=\"https://matrix.to/#/@amy:x.org\">Amy</a></mx-reply>yes";
        assert!(of_html(quoted).is_empty());
        // Links to rooms and pages are none, and broken HTML ends it.
        let other =
            "<a href=\"https://matrix.to/#/!r:x.org\">Amy</a> <a href=\"https://x.org\">Amy</a> <a";
        assert!(of_html(other).is_empty());
    }
}

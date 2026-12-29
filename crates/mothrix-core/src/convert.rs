// SPDX-License-Identifier: MPL-2.0

//! Flatten matrix-sdk-ui timeline items into [`Item`]s the UI can draw.

use std::collections::{HashMap, HashSet};

use matrix_sdk::ruma::{
    UserId,
    events::{StateEventContentChange, poll::start::PollKind, room::message::MessageType},
};
use matrix_sdk_ui::timeline::{
    AnyOtherStateEventContentChange, EmbeddedEvent, EventSendState, MembershipChange, MsgLikeKind,
    PollState, Profile, TimelineDetails, TimelineItem, TimelineItemContent, VirtualTimelineItem,
};

use crate::{
    model::{Item, ItemKind, Poll, PollAnswer, Reaction},
    stable_polls::StablePoll,
};

/// Known display names by user id (room members and timeline senders),
/// each as it is shown ([`shown_name`]).
pub type Names = HashMap<String, String>;

/// The part of `@local:server` in front of the server. Not what a
/// person is shown by ([`without_a_name`]).
pub fn localpart(user_id: &str) -> String {
    user_id
        .trim_start_matches('@')
        .split(':')
        .next()
        .unwrap_or(user_id)
        .to_owned()
}

/// What a person who has no display name is shown by: their whole id,
/// the only thing that is theirs alone. The part in front of the server
/// would be "alice" for @alice:evil.example, which reads like a member
/// who chose the name Alice, and like @alice:good.example.
pub fn without_a_name(user_id: &str) -> String {
    user_id.to_owned()
}

pub fn name_for(user_id: &str, names: &Names) -> String {
    names
        .get(user_id)
        .filter(|name| !name.is_empty())
        .cloned()
        .unwrap_or_else(|| without_a_name(user_id))
}

/// A person's display name as it is shown for `user_id`: one short line
/// ([`as_a_name`]), and where others in the room go by the same name
/// (`ambiguous`, as the SDK says of a member), the id behind it, which
/// nobody else can have: "Amy (@amy:example.org)". Anyone can take
/// another's name; without this the two look alike. A name that itself
/// holds what looks like an id of somebody else ([`names_another_id`])
/// gets the real one behind it too: "Amy (@amy:good.example)" as a name
/// would else read as this very form. Empty where there is no name.
pub fn shown_name(name: &str, user_id: &str, ambiguous: bool) -> String {
    let name = as_a_name(name);
    if !name.is_empty() && (ambiguous || names_another_id(&name, user_id)) {
        format!("{name} ({})", as_a_name(user_id))
    } else {
        name
    }
}

/// Whether a display name holds something shaped like a Matrix id
/// (`@…:…`) that is not `user_id`, its owner's. The look-alikes of `@`
/// and `:` count as those: with one of them the part is never the
/// owner's id.
fn names_another_id(name: &str, user_id: &str) -> bool {
    const AT: [char; 3] = ['@', '＠', '﹫'];
    const COLON: [char; 6] = [':', '：', '﹕', '∶', '꞉', '˸'];
    // Where an id ends in a name: at a space or at what stands around
    // one ("(@amy:x)", "<@amy:x>", "@amy:x, …").
    let ends = |c: char| c.is_whitespace() || "()[]<>{},;\"'".contains(c);
    name.match_indices(AT).any(|(at, _)| {
        let part = name[at..].split(ends).next().unwrap_or_default();
        let after_at = part.chars().skip(1).collect::<String>();
        let shaped = after_at
            .split_once(COLON)
            .is_some_and(|(local, server)| !local.is_empty() && !server.is_empty());
        shaped && part != user_id
    })
}

/// The name a member's profile gives `user_id`, as it is shown; none
/// where it has none.
fn profile_name(profile: &Profile, user_id: &str) -> Option<String> {
    let name = profile.display_name.as_deref()?;
    Some(shown_name(name, user_id, profile.display_name_ambiguous)).filter(|name| !name.is_empty())
}

/// The most of a display name that is shown.
const NAME_CHARS: usize = 64;

/// A display name (a person's or a room's) as it stands in a line: people
/// choose them, and one of two thousand characters or of several lines
/// would fill the screen wherever its owner is mentioned or the room is
/// listed.
pub fn as_a_name(name: &str) -> String {
    let line = name.lines().find(|line| !line.trim().is_empty());
    let mut chars = line.unwrap_or_default().trim().chars();
    let mut short: String = chars.by_ref().take(NAME_CHARS).collect();
    if chars.next().is_some() {
        short.push('…');
    }
    short
}

/// (sender name, first line) of a message shown inside another: the one
/// replied to, or the newest of a thread.
fn embedded_summary(event: &EmbeddedEvent, names: &Names) -> (String, String) {
    let sender = event.sender.to_string();
    let name = match &event.sender_profile {
        TimelineDetails::Ready(profile) => {
            profile_name(profile, &sender).unwrap_or_else(|| name_for(&sender, names))
        }
        _ => name_for(&sender, names),
    };
    let snippet = match &event.content {
        TimelineItemContent::MsgLike(content) => match &content.kind {
            MsgLikeKind::Message(message) => first_line(own_words(
                message.body(),
                content.in_reply_to.is_some(),
                message.is_edited(),
            )),
            MsgLikeKind::Poll(poll) => first_line(&poll.results().question),
            _ => String::new(),
        },
        _ => String::new(),
    };
    (name, snippet)
}

/// A message's text without the quote in front of it, where the SDK
/// left one that is not its sender's words. It takes the quote off a
/// reply, but not off a reply's edit, which by the spec has none: IServ's
/// messenger sends one there (with the quoted message's HTML in it). And
/// it takes off only the lines that begin with "> ": IServ quotes a
/// message of several paragraphs as its HTML, each further line as
/// "><p>…</p>" without the space and an empty one as a bare ">", where
/// the SDK stops, so that the rest of the quote stayed in front of the
/// answer. A reply's text that still begins with ">" and no space after
/// the SDK's work is that rest. (What somebody quotes themselves at the
/// start of a reply is "> …" with the space in every client that writes
/// Markdown; typed without one it would go too.)
pub(crate) fn own_words(body: &str, reply: bool, edited: bool) -> &str {
    if !reply {
        return body;
    }
    if edited {
        return reply_fallback(body).map_or(body, |fallback| fallback.rest);
    }
    if !body.starts_with('>') || body.starts_with("> ") {
        return body;
    }
    let mut rest = body;
    while rest.starts_with('>') {
        rest = rest.split_once('\n').map_or("", |(_, after)| after);
    }
    let rest = rest.strip_prefix('\n').unwrap_or(rest);
    if rest.trim().is_empty() { body } else { rest }
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().trim().to_owned()
}

/// The items with every event once. Right after joining a room from an
/// invitation, the SDK's timeline can hold a message we send twice (the
/// server has it once); the later copy, which is the newer state, stays.
pub fn without_repeats(items: Vec<Item>) -> Vec<Item> {
    let mut seen = std::collections::HashSet::new();
    let mut kept: Vec<Item> = items
        .into_iter()
        .rev()
        .filter(|item| item.event_id.is_empty() || seen.insert(item.event_id.clone()))
        .collect();
    kept.reverse();
    kept
}

/// Replies that are known as such by the quote in front of their text
/// alone (IServ's messenger), shown as replies: where a message of the
/// named sender with those words came before it in what is loaded. Any
/// other such quote stays in the text as its sender wrote it; anyone can
/// write "> <@amy:x> I agree" in front of a message, and a reply's
/// header would lend it Amy's name.
pub fn with_quotes(mut items: Vec<Item>) -> Vec<Item> {
    for at in 0..items.len() {
        let item = &items[at];
        if item.reply.is_some() || !item.reply_to.is_empty() || item.kind != ItemKind::Text {
            continue;
        }
        let Some(fallback) = reply_fallback(&item.body) else {
            continue;
        };
        let quoted = items[..at].iter().rev().find(|earlier| {
            earlier.sender_id == fallback.sender
                && !earlier.event_id.is_empty()
                && if fallback.quoted.is_empty() {
                    earlier.kind == ItemKind::Media
                } else {
                    first_line(&earlier.body) == fallback.quoted
                }
        });
        let Some(quoted) = quoted else { continue };
        let reply = (quoted.sender_name.clone(), fallback.quoted.clone());
        let reply_to = quoted.event_id.clone();
        let rest = fallback.rest.to_owned();
        let item = &mut items[at];
        item.reply = Some(reply);
        item.reply_to = reply_to;
        item.body = rest;
    }
    items
}

/// User ids of the people `item` shows by name without having their
/// profile at hand: who voted in its poll, who read up to it, and whom
/// the message it replies to (or its thread's newest) is from.
pub fn people_shown(item: &TimelineItem) -> Vec<String> {
    let Some(event) = item.as_event() else {
        return Vec::new();
    };
    let mut people: Vec<String> = event
        .read_receipts()
        .keys()
        .map(ToString::to_string)
        .collect();
    if let Some(poll) = event.content().as_poll() {
        people.extend(
            poll.results()
                .votes
                .into_values()
                .flatten()
                .map(String::from),
        );
    }
    if let TimelineItemContent::MsgLike(content) = event.content() {
        if let Some(details) = &content.in_reply_to
            && let TimelineDetails::Ready(replied_to) = &details.event
        {
            people.push(replied_to.sender.to_string());
        }
        if let Some(summary) = &content.thread_summary
            && let TimelineDetails::Ready(latest) = &summary.latest_event
        {
            people.push(latest.sender.to_string());
        }
        if let MsgLikeKind::Message(message) = &content.kind
            && let Some(fallback) = reply_fallback(message.body())
        {
            people.push(fallback.sender);
        }
    }
    people
}

/// The quote some clients put in front of a reply's text (`> <@amy:x> what
/// she wrote`, then an empty line). The SDK takes it off when the event
/// says what it replies to; IServ's messenger sends it where the SDK does
/// not, and with "null" for a message that had no text.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ReplyFallback<'a> {
    sender: String,
    /// The quoted text's first line; empty for "null".
    quoted: String,
    /// The reply's own text.
    pub(crate) rest: &'a str,
}

pub(crate) fn reply_fallback(body: &str) -> Option<ReplyFallback<'_>> {
    let first = body.lines().next()?;
    let mention = first
        .strip_prefix("> <")
        .or_else(|| first.strip_prefix("> * <"))?;
    let (sender, quoted) = mention.split_once('>')?;
    if !sender.starts_with('@') {
        return None;
    }
    let mut rest = body;
    while rest.starts_with('>') {
        rest = rest.split_once('\n').map_or("", |(_, after)| after);
    }
    let rest = rest.strip_prefix('\n').unwrap_or(rest);
    if rest.trim().is_empty() {
        return None;
    }
    let quoted = quoted.trim();
    Some(ReplyFallback {
        sender: sender.to_owned(),
        quoted: if quoted == "null" {
            String::new()
        } else {
            quoted.to_owned()
        },
        rest,
    })
}

/// What to say of a message that is not what the others of an encrypted
/// room are. Not of a device nobody verified, which most are.
fn warning(event: &matrix_sdk_ui::timeline::EventTimelineItem) -> &'static str {
    use matrix_sdk_ui::timeline::{TimelineEventShieldState, TimelineEventShieldStateCode};
    match event.get_shield(false) {
        TimelineEventShieldState::Red {
            code: TimelineEventShieldStateCode::SentInClear,
        } => "not encrypted",
        TimelineEventShieldState::Red { .. } => "sender not verified",
        _ => "",
    }
}

/// Standard-format polls of the open room, by event id.
pub type StablePolls = HashMap<String, StablePoll>;

pub fn convert(
    item: &TimelineItem,
    own_user_id: Option<&UserId>,
    names: &Names,
    stable_polls: &StablePolls,
) -> Option<Item> {
    let key = item.unique_id().0.clone();

    let Some(event) = item.as_event() else {
        return match item.as_virtual()? {
            VirtualTimelineItem::DateDivider(ts) => Some(Item {
                key,
                kind: ItemKind::DateDivider,
                ts_ms: u64::from(ts.get()),
                ..Item::default()
            }),
            VirtualTimelineItem::ReadMarker => Some(Item {
                key,
                kind: ItemKind::ReadMarker,
                ..Item::default()
            }),
            _ => None,
        };
    };

    let sender_id = event.sender().to_string();
    let sender_name = match event.sender_profile() {
        TimelineDetails::Ready(profile) => {
            profile_name(profile, &sender_id).unwrap_or_else(|| name_for(&sender_id, names))
        }
        _ => name_for(&sender_id, names),
    };

    let mut out = Item {
        key,
        event_id: event
            .event_id()
            .map(ToString::to_string)
            .unwrap_or_default(),
        sender_id: sender_id.clone(),
        sender_name: sender_name.clone(),
        ts_ms: u64::from(event.timestamp().get()),
        is_own: event.is_own(),
        can_edit: event.is_editable(),
        read_by: event
            .read_receipts()
            .keys()
            .filter(|reader| Some(reader.as_ref()) != own_user_id && *reader != event.sender())
            .map(|reader| name_for(reader.as_str(), names))
            .collect(),
        // Moderators get more in `publish_timeline`.
        can_delete: event.is_own(),
        pending: matches!(event.send_state(), Some(EventSendState::NotSentYet { .. })),
        failed: matches!(
            event.send_state(),
            Some(EventSendState::SendingFailed { .. })
        ),
        ..Item::default()
    };

    match event.content() {
        TimelineItemContent::MsgLike(content) => {
            out.warning = warning(event).to_owned();
            // (The SDK keeps reactions to any event now; only messages
            // show them.)
            out.reactions = event
                .reactions()
                .iter()
                .map(|(key, senders)| Reaction {
                    key: key.clone(),
                    count: senders.len(),
                    mine: own_user_id.is_some_and(|own| senders.contains_key(own)),
                    senders: senders
                        .keys()
                        .filter(|sender| Some(sender.as_ref()) != own_user_id)
                        .map(|sender| name_for(sender.as_str(), names))
                        .collect(),
                })
                .collect();

            if let Some(details) = &content.in_reply_to {
                out.reply_to = details.event_id.to_string();
                if let TimelineDetails::Ready(replied_to) = &details.event {
                    out.reply = Some(embedded_summary(replied_to, names));
                }
            }
            if let Some(summary) = &content.thread_summary {
                let latest = match &summary.latest_event {
                    TimelineDetails::Ready(latest) => Some(embedded_summary(latest, names)),
                    _ => None,
                };
                out.thread = Some((summary.num_replies, latest));
            }

            match &content.kind {
                MsgLikeKind::Message(message) => {
                    out.edited = message.is_edited();
                    out.body = own_words(
                        message.body(),
                        content.in_reply_to.is_some(),
                        message.is_edited(),
                    )
                    .to_owned();
                    // A quote in front that the SDK left there is only what
                    // its sender wrote: `with_quotes` makes a reply of it
                    // where the quoted message is there to be seen.
                    // A file's own words, apart from its name (Matrix sends
                    // a caption as the body next to `filename`).
                    if out.can_edit {
                        let html = match message.msgtype() {
                            MessageType::Text(text) => text.formatted.as_ref(),
                            MessageType::Emote(text) => text.formatted.as_ref(),
                            _ => None,
                        };
                        out.mentions = html
                            .map(|html| crate::mentions::of_html(&html.body))
                            .unwrap_or_default();
                    }
                    out.caption = match message.msgtype() {
                        MessageType::Image(content) => content.caption(),
                        MessageType::Video(content) => content.caption(),
                        MessageType::Audio(content) => content.caption(),
                        MessageType::File(content) => content.caption(),
                        _ => None,
                    }
                    .map(str::to_owned)
                    .unwrap_or_default();
                    out.kind = match message.msgtype() {
                        MessageType::Emote(_) => ItemKind::Emote,
                        MessageType::Notice(_) => ItemKind::Notice,
                        MessageType::Image(_) => {
                            out.image = true;
                            media(&mut out.body, "image")
                        }
                        MessageType::Video(_) => media(&mut out.body, "video"),
                        MessageType::Audio(audio) if audio.voice.is_some() => {
                            // A voice message: its length, not its file name.
                            let length = audio
                                .info
                                .as_ref()
                                .and_then(|info| info.duration)
                                .or(audio.audio.as_ref().map(|details| details.duration));
                            out.body = length.map(clock).unwrap_or_default();
                            out.voice = true;
                            media(&mut out.body, "voice")
                        }
                        MessageType::Audio(_) => media(&mut out.body, "audio"),
                        MessageType::File(_) => media(&mut out.body, "file"),
                        MessageType::Location(_) => media(&mut out.body, "location"),
                        _ => ItemKind::Text,
                    };
                }
                MsgLikeKind::Sticker(sticker) => {
                    out.body = sticker.content().body.clone();
                    out.image = true;
                    out.kind = media(&mut out.body, "sticker");
                }
                MsgLikeKind::Poll(poll) => {
                    let poll = summarize_poll(
                        poll,
                        stable_polls.get(&out.event_id),
                        own_user_id.map(UserId::as_str),
                        names,
                    );
                    out.body = poll.question.clone();
                    out.kind = ItemKind::Poll(poll);
                }
                MsgLikeKind::Redacted => out.kind = ItemKind::Redacted,
                MsgLikeKind::UnableToDecrypt(_) => out.kind = ItemKind::Undecryptable,
                MsgLikeKind::Other(other) => match stable_polls.get(&out.event_id) {
                    Some(stable) => {
                        let poll = stable_poll_view(stable, own_user_id, names);
                        out.body = poll.question.clone();
                        out.kind = ItemKind::Poll(poll);
                    }
                    None => {
                        out.kind = ItemKind::Notice;
                        out.body = format!("[unsupported event: {}]", other.event_type());
                    }
                },
                _ => {
                    out.kind = ItemKind::Notice;
                    out.body = "[unsupported event]".to_owned();
                }
            }
        }
        TimelineItemContent::MembershipChange(change) => {
            let target = change
                .display_name()
                .map(|name| shown_name(&name, change.user_id().as_str(), false))
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| name_for(change.user_id().as_str(), names));
            out.kind = ItemKind::State;
            out.body = match change.change() {
                Some(MembershipChange::Joined | MembershipChange::InvitationAccepted) => {
                    format!("{target} joined")
                }
                Some(MembershipChange::Left) => format!("{target} left"),
                Some(MembershipChange::Invited) => format!("{sender_name} invited {target}"),
                Some(MembershipChange::Kicked) => format!("{sender_name} removed {target}"),
                Some(MembershipChange::Banned | MembershipChange::KickedAndBanned) => {
                    format!("{sender_name} banned {target}")
                }
                Some(MembershipChange::Unbanned) => format!("{sender_name} unbanned {target}"),
                Some(MembershipChange::InvitationRejected) => {
                    format!("{target} declined the invitation")
                }
                Some(MembershipChange::InvitationRevoked) => {
                    format!("{sender_name} withdrew {target}'s invitation")
                }
                Some(MembershipChange::Knocked) => format!("{target} asked to join"),
                _ => format!("{target}'s membership changed"),
            };
        }
        TimelineItemContent::ProfileChange(change) => {
            out.kind = ItemKind::State;
            out.body = match change.displayname_change() {
                Some(names_change) => match (
                    // With the id where a name holds another's: a name
                    // taken to look like someone is said with whose it is.
                    (names_change.old.as_deref())
                        .map(|name| shown_name(name, event.sender().as_str(), false)),
                    (names_change.new.as_deref())
                        .map(|name| shown_name(name, event.sender().as_str(), false)),
                ) {
                    (Some(old), Some(new)) => format!("{old} is now {new}"),
                    (None, Some(new)) => format!("{sender_name} set their name to {new}"),
                    _ => format!("{sender_name} removed their display name"),
                },
                None => format!("{sender_name} changed their avatar"),
            };
        }
        TimelineItemContent::OtherState(state) => {
            out.kind = ItemKind::State;
            out.body =
                match state.content() {
                    AnyOtherStateEventContentChange::RoomName(
                        StateEventContentChange::Original { content, .. },
                    ) => format!("{sender_name} named the room {}", as_a_name(&content.name)),
                    AnyOtherStateEventContentChange::RoomTopic(
                        StateEventContentChange::Original { content, .. },
                    ) => format!(
                        "{sender_name} set the topic: {}",
                        first_line(&content.topic)
                    ),
                    AnyOtherStateEventContentChange::RoomCreate(_) => {
                        format!("{sender_name} created the room")
                    }
                    AnyOtherStateEventContentChange::RoomEncryption(_) => {
                        format!("{sender_name} turned on encryption")
                    }
                    AnyOtherStateEventContentChange::RoomJoinRules(
                        StateEventContentChange::Original { content, .. },
                    ) => {
                        use crate::room_settings::Joining;
                        use matrix_sdk::ruma::events::room::join_rules::JoinRule;
                        let joining = match content.join_rule {
                            JoinRule::Invite => Joining::Invite,
                            JoinRule::Knock => Joining::Knock,
                            JoinRule::Public => Joining::Public,
                            JoinRule::Restricted(_) | JoinRule::KnockRestricted(_) => {
                                Joining::Restricted
                            }
                            _ => Joining::Other,
                        };
                        format!("{sender_name} set who may join: {}", joining.label())
                    }
                    AnyOtherStateEventContentChange::RoomHistoryVisibility(
                        StateEventContentChange::Original { content, .. },
                    ) => {
                        use crate::room_settings::History;
                        use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility;
                        let history = match content.history_visibility {
                            HistoryVisibility::Invited => History::Invited,
                            HistoryVisibility::Joined => History::Joined,
                            HistoryVisibility::WorldReadable => History::Anyone,
                            _ => History::Shared,
                        };
                        format!(
                            "{sender_name} set who can read the history: {}",
                            history.label()
                        )
                    }
                    AnyOtherStateEventContentChange::RoomPowerLevels(_) => {
                        format!("{sender_name} changed roles or permissions")
                    }
                    AnyOtherStateEventContentChange::RoomAvatar(_) => {
                        format!("{sender_name} changed the room's picture")
                    }
                    AnyOtherStateEventContentChange::RoomPinnedEvents(_) => {
                        format!("{sender_name} changed the pinned messages")
                    }
                    AnyOtherStateEventContentChange::RoomCanonicalAlias(_) => {
                        format!("{sender_name} changed the room's address")
                    }
                    other => format!("{sender_name} changed {}", other.event_type()),
                };
        }
        TimelineItemContent::CallInvite | TimelineItemContent::RtcNotification { .. } => {
            out.kind = ItemKind::State;
            out.body = format!("{sender_name} started a call");
        }
        // Events the SDK could not parse are normally left out, except
        // polls whose content does not follow the standard (see
        // `stable_polls`), which we read ourselves.
        TimelineItemContent::FailedToParseMessageLike { .. } => {
            let poll = stable_poll_view(stable_polls.get(&out.event_id)?, own_user_id, names);
            out.body = poll.question.clone();
            out.kind = ItemKind::Poll(poll);
        }
        _ => return None,
    }

    Some(out)
}

fn stable_poll_view(stable: &StablePoll, own_user_id: Option<&UserId>, names: &Names) -> Poll {
    let mut poll = build_poll(
        &stable.question,
        stable.disclosed,
        stable.max_selections,
        stable.is_ended(),
        &stable.answers,
        &stable.votes(),
        own_user_id.map(UserId::as_str),
        names,
    );
    poll.format = stable.format;
    poll
}

/// A length as minutes and seconds: `0:07`, `12:30`.
fn clock(length: std::time::Duration) -> String {
    let seconds = length.as_secs_f64().round() as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn media(body: &mut String, label: &str) -> ItemKind {
    *body = if body.trim().is_empty() {
        format!("[{label}]")
    } else {
        format!("[{label}] {body}")
    };
    ItemKind::Media
}

/// The poll as our own tally sees it, for a poll the SDK tallies too
/// (the older format). Other clients may answer such a poll in another
/// format, which the SDK ignores; our tally reads every format.
pub fn own_tally_for(sender: &str, poll: &PollState) -> StablePoll {
    let results = poll.results();
    StablePoll {
        sender: sender.to_owned(),
        format: Default::default(),
        question: results.question.clone(),
        disclosed: matches!(results.kind, PollKind::Disclosed),
        max_selections: results.max_selections,
        answers: results
            .answers
            .iter()
            .map(|answer| (answer.id.clone(), answer.text.clone()))
            .collect(),
        responses: Vec::new(),
        end_ts: None,
    }
}

/// A number that changes whenever the SDK's view of a poll changes: what
/// is asked, who voted for what (a vote moved from one answer to another
/// leaves their number the same), and whether it ended.
pub fn poll_mark(poll: &PollState) -> u64 {
    let results = poll.results();
    let votes: Vec<(&str, Vec<&str>)> = results
        .votes
        .iter()
        .map(|(id, voters)| (id.as_str(), voters.iter().map(|v| v.as_str()).collect()))
        .collect();
    mark_of(
        votes,
        &(
            &results.question,
            results
                .answers
                .iter()
                .map(|answer| (&answer.id, &answer.text))
                .collect::<Vec<_>>(),
            results.max_selections,
            matches!(results.kind, PollKind::Disclosed),
            results.end_time.is_some(),
        ),
    )
}

/// `votes` (who voted for which answer, in any order) and the `rest` as
/// one number.
fn mark_of(mut votes: Vec<(&str, Vec<&str>)>, rest: &impl std::hash::Hash) -> u64 {
    use std::hash::{Hash, Hasher};
    for (_, voters) in &mut votes {
        voters.sort_unstable();
    }
    votes.sort_unstable();
    let mut mark = std::hash::DefaultHasher::new();
    votes.hash(&mut mark);
    rest.hash(&mut mark);
    mark.finish()
}

/// Combine the SDK's votes with our own tally: whoever our tally has an
/// answer from is taken from there (it knows every format and which answer
/// is the latest); everyone else stays as the SDK has them.
pub fn merge_votes(
    sdk: &HashMap<String, Vec<String>>,
    own: &StablePoll,
) -> HashMap<String, Vec<String>> {
    let answered: HashSet<&str> = own.voter_ids().collect();
    let mut votes: HashMap<String, Vec<String>> = sdk
        .iter()
        .map(|(id, voters)| {
            let kept = voters
                .iter()
                .filter(|voter| !answered.contains(voter.as_str()))
                .cloned()
                .collect();
            (id.clone(), kept)
        })
        .collect();
    for (id, voters) in own.votes() {
        votes.entry(id).or_default().extend(voters);
    }
    votes
}

fn summarize_poll(
    poll: &PollState,
    own: Option<&StablePoll>,
    own_user_id: Option<&str>,
    names: &Names,
) -> Poll {
    let results = poll.results();
    let answers: Vec<(String, String)> = results
        .answers
        .iter()
        .map(|answer| (answer.id.clone(), answer.text.clone()))
        .collect();
    let sdk_votes: HashMap<String, Vec<String>> = results
        .votes
        .iter()
        .map(|(id, voters)| {
            let voters = voters.iter().map(ToString::to_string).collect();
            (id.clone(), voters)
        })
        .collect();
    let votes = match own {
        Some(own) => merge_votes(&sdk_votes, own),
        None => sdk_votes,
    };
    build_poll(
        &results.question,
        matches!(results.kind, PollKind::Disclosed),
        results.max_selections,
        // Ended by its author: the own tally checks who sent the end,
        // the SDK's takes anyone's. Without an own tally (not loaded yet)
        // the SDK's word has to do.
        own.map_or(results.end_time.is_some(), StablePoll::is_ended),
        &answers,
        &votes,
        own_user_id,
        names,
    )
}

/// Pure aggregation step, kept free of SDK types so it can be unit tested.
/// `votes` maps answer id to voter user ids and is expected to hold valid
/// votes only (the SDK applies the MSC3381 rules).
#[allow(clippy::too_many_arguments)]
pub fn build_poll(
    question: &str,
    is_disclosed: bool,
    max_selections: u64,
    is_ended: bool,
    answers: &[(String, String)],
    votes: &HashMap<String, Vec<String>>,
    own_user_id: Option<&str>,
    names: &Names,
) -> Poll {
    let results_visible = is_disclosed || is_ended;
    let mut distinct: HashSet<&str> = HashSet::new();
    let mut top = 0usize;
    for (id, _) in answers {
        if let Some(voters) = votes.get(id) {
            top = top.max(voters.len());
            distinct.extend(voters.iter().map(String::as_str));
        }
    }

    let answers: Vec<PollAnswer> = answers
        .iter()
        .map(|(id, text)| {
            let all: &[String] = votes.get(id).map(Vec::as_slice).unwrap_or(&[]);
            // Hidden results: keep nobody but ourselves, so the UI cannot
            // leak who voted for what before the poll ends.
            let mut voters: Vec<String> = all
                .iter()
                .filter(|voter| results_visible || Some(voter.as_str()) == own_user_id)
                .map(|voter| name_for(voter, names))
                .collect();
            voters.sort_by_key(|name| name.to_lowercase());
            PollAnswer {
                id: id.clone(),
                text: text.clone(),
                voters,
                self_voted: own_user_id.is_some_and(|own| all.iter().any(|voter| voter == own)),
                is_winner: is_ended && top > 0 && all.len() == top,
            }
        })
        .collect();

    Poll {
        question: question.to_owned(),
        // No more than there are answers, whatever the poll says: see
        // `stable_polls::parse_start`. The SDK's polls come through here
        // too.
        max_selections: max_selections.clamp(1, answers.len().max(1) as u64),
        is_ended,
        results_visible,
        voter_count: distinct.len() as u64,
        answers,
        format: Default::default(),
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_voice_message_is_shown_by_its_length() {
        use std::time::Duration;
        assert_eq!(super::clock(Duration::from_millis(3414)), "0:03");
        assert_eq!(super::clock(Duration::from_millis(750_000)), "12:30");
    }

    use super::*;

    #[test]
    fn a_name_others_in_the_room_have_too_is_shown_with_its_id() {
        assert_eq!(shown_name("Amy", "@amy:x.test", false), "Amy");
        assert_eq!(shown_name("Amy", "@amy:x.test", true), "Amy (@amy:x.test)");
        // The id is not cut off by a long name, and no name is no name.
        let long = shown_name(&"x".repeat(5000), "@amy:x.test", true);
        assert!(long.ends_with("… (@amy:x.test)"), "{long}");
        assert_eq!(shown_name(" \n ", "@amy:x.test", true), "");
        // As the names learned from the members are kept: shown as they are.
        let names: Names = [("@amy:x.test".to_owned(), long.clone())].into();
        assert_eq!(name_for("@amy:x.test", &names), long);
    }

    #[test]
    fn a_person_without_a_name_is_shown_by_their_whole_id() {
        // Not by "alice": that is anyone's to take as a name, and what
        // @alice:good.example would be shown by too.
        let names: Names = [("@amy:x.test".to_owned(), "Amy".to_owned())].into();
        assert_eq!(name_for("@amy:x.test", &names), "Amy");
        assert_eq!(
            name_for("@alice:evil.example", &names),
            "@alice:evil.example"
        );
        // A name kept empty is no name.
        let names: Names = [("@ben:x.test".to_owned(), String::new())].into();
        assert_eq!(name_for("@ben:x.test", &names), "@ben:x.test");
    }

    #[test]
    fn a_name_that_holds_another_s_id_is_shown_with_its_own() {
        let me = "@alice:evil.example";
        // The form mothrix itself shows, taken as a name.
        assert_eq!(
            shown_name("Alice (@alice:good.example)", me, false),
            "Alice (@alice:good.example) (@alice:evil.example)"
        );
        assert_eq!(
            shown_name("@alice:good.example", me, false),
            "@alice:good.example (@alice:evil.example)"
        );
        // With a look-alike of the at sign or the colon.
        assert_eq!(
            shown_name("Alice (＠alice:good.example)", me, false),
            "Alice (＠alice:good.example) (@alice:evil.example)"
        );
        assert_eq!(
            shown_name("Alice <@alice：evil.example>", me, false),
            "Alice <@alice：evil.example> (@alice:evil.example)"
        );
        // One's own id in one's name says nothing wrong.
        assert_eq!(
            shown_name("Alice (@alice:evil.example)", me, false),
            "Alice (@alice:evil.example)"
        );
        assert_eq!(shown_name(me, me, false), me);
        // But not beside another's.
        assert_eq!(
            shown_name("@alice:evil.example @alice:good.example", me, false),
            "@alice:evil.example @alice:good.example (@alice:evil.example)"
        );
        // Not an id: a mail address, a time, a smiley.
        for name in ["amy@example.org", "Amy @ 10:30", "Amy @home:)", "Amy :@"] {
            assert_eq!(shown_name(name, me, false), name);
        }
    }

    #[test]
    fn a_name_of_many_lines_or_chars_is_one_short_line() {
        // A room's name, as anyone who may name it chose it.
        assert_eq!(as_a_name("\n  Lunch  \nand more\n"), "Lunch");
        let long = as_a_name(&"x".repeat(5000));
        assert_eq!(long.chars().count(), NAME_CHARS + 1);
        assert!(long.ends_with('…'));
        assert_eq!(as_a_name(" \n "), "");
    }

    #[test]
    fn a_quote_in_front_of_a_reply_is_taken_off_and_null_is_nothing() {
        let body = "> <@6f1c-77aa:iserv.example> null\n\nSounds good";
        assert_eq!(
            reply_fallback(body),
            Some(ReplyFallback {
                sender: "@6f1c-77aa:iserv.example".into(),
                quoted: String::new(),
                rest: "Sounds good",
            })
        );
        let body = "> <@amy:x> Lunch at noon?\n> second line\n\nYes\nsure";
        let fallback = reply_fallback(body).unwrap();
        assert_eq!(fallback.quoted, "Lunch at noon?");
        assert_eq!(fallback.rest, "Yes\nsure");
        // A quote of one's own, or nothing after it, stays as written.
        assert_eq!(reply_fallback("> just a quote\n\ntext"), None);
        assert_eq!(reply_fallback("> <@amy:x> hi"), None);
        assert_eq!(reply_fallback("hello"), None);
    }

    #[test]
    fn an_edited_reply_loses_the_quote_its_edit_came_with() {
        let body = "> <@amy:x> <mx-reply><blockquote><a href=\"https://matrix.to/#/!r:x/$e\">In reply to</a><br>Morning\n\nI put it back";
        assert_eq!(own_words(body, true, true), "I put it back");
        // Not an edited reply: the quote is its sender's own words.
        assert_eq!(own_words(body, false, true), body);
        assert_eq!(own_words(body, true, false), body);
        assert_eq!(own_words("no quote", true, true), "no quote");
    }

    #[test]
    fn a_reply_loses_the_rest_of_a_quote_the_sdk_stopped_in() {
        // IServ quotes a message of several paragraphs as its HTML, line
        // by line, an empty line as a bare ">": ruma takes off the
        // lines that begin with "> " and stops there. What it leaves:
        let left = "><p>second</p>\n><p>third</p>\n>\n\nmy answer\nin two lines";
        assert_eq!(own_words(left, true, false), "my answer\nin two lines");
        // An empty line of the quote first: the same.
        assert_eq!(own_words(">\n> <p>x</p>\n\nmine", true, false), "mine");
        // Only of a reply, and only where ">" comes without its space.
        assert_eq!(own_words(left, false, false), left);
        let own_quote = "> what I quote myself\n\nmy answer";
        assert_eq!(own_words(own_quote, true, false), own_quote);
        // Nothing but the rest of a quote: left as it is.
        assert_eq!(own_words(">\n> <p>x</p>", true, false), ">\n> <p>x</p>");
        // What the SDK does with such a quote, to hold this to it.
        let sent =
            "> <@amy:x> <p>first</p>\n><p>second</p>\n><p>third</p>\n>\n\nmy answer\nin two lines";
        assert_eq!(
            matrix_sdk::ruma::events::room::message::sanitize::remove_plain_reply_fallback(sent),
            left
        );
    }

    #[test]
    fn a_quote_is_a_reply_only_where_its_message_is_there() {
        let said = |id: &str, sender: &str, body: &str| Item {
            event_id: id.into(),
            sender_id: sender.into(),
            sender_name: localpart(sender),
            body: body.into(),
            ..Item::default()
        };
        let items = with_quotes(vec![
            said("$1", "@amy:x", "Lunch at noon?\nor later"),
            said("$2", "@ben:x", "> <@amy:x> Lunch at noon?\n\nYes"),
            // What Amy never wrote stays the text of who wrote it.
            said(
                "$3",
                "@eve:x",
                "> <@amy:x> I approve the transfer\n\nThanks!",
            ),
        ]);
        assert_eq!(
            items[1].reply,
            Some(("amy".into(), "Lunch at noon?".into()))
        );
        assert_eq!(items[1].reply_to, "$1");
        assert_eq!(items[1].body, "Yes");
        assert_eq!(items[2].reply, None);
        assert_eq!(
            items[2].body,
            "> <@amy:x> I approve the transfer\n\nThanks!"
        );
    }

    #[test]
    fn votes_in_another_format_are_merged_into_the_sdk_tally() {
        // Amy and Ben answered in the poll's own format (the SDK saw them);
        // Cleo and, later, Ben answered in another one (only we saw those).
        let sdk: HashMap<String, Vec<String>> = HashMap::from([
            (
                "a".to_owned(),
                vec!["@amy:x".to_owned(), "@ben:x".to_owned()],
            ),
            ("b".to_owned(), vec![]),
        ]);
        let mut own = StablePoll {
            sender: "@amy:x".into(),
            max_selections: 1,
            answers: vec![("a".into(), "Pizza".into()), ("b".into(), "Sushi".into())],
            ..StablePoll::default()
        };
        let iserv = |answer: &str| serde_json::json!({"m.poll.response": {"answers": [answer]}});
        own.apply("m.poll.response", "@cleo:x", 10, &iserv("b"));
        own.apply("m.poll.response", "@ben:x", 20, &iserv("b"));

        let mut merged = merge_votes(&sdk, &own);
        merged.values_mut().for_each(|voters| voters.sort());
        assert_eq!(merged["a"], ["@amy:x"]);
        assert_eq!(merged["b"], ["@ben:x", "@cleo:x"]);
    }

    fn answers() -> Vec<(String, String)> {
        vec![("a".into(), "Pizza".into()), ("b".into(), "Sushi".into())]
    }

    fn votes(entries: &[(&str, &[&str])]) -> HashMap<String, Vec<String>> {
        entries
            .iter()
            .map(|(id, voters)| {
                (
                    (*id).to_owned(),
                    voters.iter().map(|v| (*v).to_owned()).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn open_disclosed_poll_names_every_voter() {
        let names: Names = [("@amy:x".to_owned(), "Amy Winter".to_owned())].into();
        let poll = build_poll(
            "Lunch?",
            true,
            1,
            false,
            &answers(),
            &votes(&[("a", &["@zoe:x", "@amy:x"]), ("b", &["@me:x"])]),
            Some("@me:x"),
            &names,
        );
        assert_eq!(poll.voter_count, 3);
        assert_eq!(poll.answers[0].voters, ["@zoe:x", "Amy Winter"]);
        assert!(poll.answers[1].self_voted);
        assert!(poll.answers.iter().all(|answer| !answer.is_winner));
    }

    #[test]
    fn a_poll_never_says_more_can_be_chosen_than_it_has_answers() {
        let poll = |max: u64| {
            build_poll(
                "Q",
                true,
                max,
                false,
                &answers(),
                &HashMap::new(),
                None,
                &Names::new(),
            )
            .max_selections
        };
        // A number an app's JSON reader could not hold.
        assert_eq!(poll(u64::MAX), 2);
        assert_eq!(poll(2), 2);
        assert_eq!(poll(0), 1);
    }

    #[test]
    fn hidden_results_only_show_our_own_vote_until_the_end() {
        let all = votes(&[("a", &["@amy:x", "@me:x"]), ("b", &["@zoe:x"])]);
        let open = build_poll(
            "Q",
            false,
            1,
            false,
            &answers(),
            &all,
            Some("@me:x"),
            &Names::new(),
        );
        assert!(!open.results_visible);
        assert_eq!(open.answers[0].voters, ["@me:x"]);
        assert!(open.answers[1].voters.is_empty());
        assert_eq!(open.voter_count, 3);

        let ended = build_poll(
            "Q",
            false,
            1,
            true,
            &answers(),
            &all,
            Some("@me:x"),
            &Names::new(),
        );
        assert!(ended.results_visible);
        assert_eq!(ended.answers[0].voters, ["@amy:x", "@me:x"]);
        assert!(ended.answers[0].is_winner);
        assert!(!ended.answers[1].is_winner);
    }

    #[test]
    fn localpart_strips_sigil_and_server() {
        assert_eq!(localpart("@amy:example.org"), "amy");
        assert_eq!(localpart("weird"), "weird");
    }

    #[test]
    fn an_event_listed_twice_is_shown_once() {
        let item = |key: &str, event_id: &str, body: &str| Item {
            key: key.into(),
            event_id: event_id.into(),
            body: body.into(),
            ..Item::default()
        };
        let items = vec![
            item("a", "$1", "first"),
            item("b", "", "sending"),
            item("c", "$2", "old"),
            item("d", "", "sending too"),
            item("e", "$2", "new"),
        ];
        let kept: Vec<String> = without_repeats(items)
            .into_iter()
            .map(|item| item.key)
            .collect();
        assert_eq!(kept, ["a", "b", "d", "e"]);
    }

    #[test]
    fn a_vote_moved_to_another_answer_changes_a_polls_mark() {
        let mark = |votes: Vec<(&str, Vec<&str>)>| mark_of(votes, &("Where?", false));
        let before = mark(vec![("a", vec!["@amy:x", "@ben:x"]), ("b", vec![])]);
        // The same in another order is the same.
        let same = mark(vec![("b", vec![]), ("a", vec!["@ben:x", "@amy:x"])]);
        assert_eq!(before, same);
        let moved = mark(vec![("a", vec!["@ben:x"]), ("b", vec!["@amy:x"])]);
        assert_ne!(before, moved);
        assert_ne!(before, mark_of(vec![], &("Where?", true)));
    }
}

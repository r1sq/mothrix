// SPDX-License-Identifier: MPL-2.0

//! Everything that talks to matrix-sdk: the background task that feeds
//! the UI with rooms and timeline snapshots and carries out its commands.
//! An account's files, its lock and signing in and out are [`account`];
//! attachments opened on this computer are [`media`].

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use matrix_sdk::room::{IncludeRelations, RelationsOptions};
use matrix_sdk::{
    Client, Room, RoomMemberships, RoomState,
    attachment::{AttachmentInfo, BaseAudioInfo, BaseImageInfo, Thumbnail},
    deserialized_responses::SyncOrStrippedState,
    encryption::verification::VerificationRequest,
    encryption::{CrossSigningResetAuthType, recovery::RecoveryState},
    media::{MediaFormat, MediaRequestParameters},
    notification_settings::{NotificationSettings, RoomNotificationMode},
    room::edit::EditedContent,
    ruma::{
        EventId, MilliSecondsSinceUnixEpoch, MxcUri, OwnedEventId, OwnedMxcUri, OwnedRoomId,
        OwnedUserId, RoomId, RoomOrAliasId, UInt, UserId,
        api::client::{receipt::create_receipt::v3::ReceiptType, room::create_room, uiaa},
        events::{
            AnyMessageLikeEventContent, AnySyncMessageLikeEvent, AnySyncTimelineEvent,
            InitialStateEvent, Mentions, StateEventType, SyncStateEvent,
            key::verification::request::ToDeviceKeyVerificationRequestEvent,
            poll::{
                start::PollKind,
                unstable_end::UnstablePollEndEventContent,
                unstable_response::UnstablePollResponseEventContent,
                unstable_start::{
                    NewUnstablePollStartEventContent, UnstablePollAnswer, UnstablePollAnswers,
                    UnstablePollStartContentBlock, UnstablePollStartEventContent,
                },
            },
            receipt::ReceiptThread,
            relation::RelationType,
            room::{
                ImageInfo, MediaSource,
                encryption::RoomEncryptionEventContent,
                history_visibility::HistoryVisibility,
                join_rules::JoinRule,
                member::MembershipState,
                message::{
                    FormattedBody, MessageType, OriginalSyncRoomMessageEvent,
                    RoomMessageEventContent, RoomMessageEventContentWithoutRelation,
                    TextMessageEventContent,
                },
                power_levels::{RoomPowerLevels, UserPowerLevel},
            },
            space::child::SpaceChildEventContent,
        },
        serde::Raw,
    },
};
use matrix_sdk_ui::{
    eyeball_im::{Vector, VectorDiff},
    room_list_service::filters::new_filter_non_left,
    sync_service::{State as SyncState, SyncService},
    timeline::{
        AttachmentConfig, AttachmentSource, EventTimelineItem, MsgLikeKind, RoomExt, Timeline,
        TimelineDetails, TimelineEventItemId, TimelineFocus, TimelineItem, TimelineItemContent,
        TimelineReadReceiptTracking, default_event_filter,
    },
};
use serde_json::Value;
use tokio::{sync::mpsc, task::JoinHandle};

use crate::{
    convert::{self, Names, StablePolls},
    model::{
        Conversation, Item, Latest, Member, Notify, PollFormat, Preview, RoomDetails, RoomEntry,
        RoomMember, SearchHit, Section, VerifyState,
    },
    preview,
    room_key::RoomKey,
    room_watch::{RoomWatch, Seen},
    stable_polls::{self, StablePoll},
    verify::{self, VerifyInput},
};

pub mod account;
pub mod events;
pub mod media;

/// The sections to keep in the account, with the number of the write
/// ([`crate::sections::Written`]); for [`keep_sections`].
type SectionsToKeep = Option<(u64, Vec<Section<String>>)>;

/// Tell the UI what the account stores of its sections: first as the
/// server has it (or, offline, the local store), then each change a sync
/// brings into the local store ([`crate::sections::Watch`] says which of
/// them are news). `waiting`: the write [`keep_sections`] has still to
/// get to the server, if any. It is given up when another device's
/// content is told: it is a picture from before that, and would go over
/// what the other device made of the sections, hours later when it waited
/// for the network.
async fn watch_sections(
    client: Client,
    waiting: tokio::sync::watch::Sender<SectionsToKeep>,
    tx: mpsc::UnboundedSender<Update<String>>,
    paused: tokio::sync::watch::Receiver<bool>,
) {
    use matrix_sdk::ruma::events::GlobalAccountDataEventType;
    let kind = GlobalAccountDataEventType::from(crate::sections::EVENT_TYPE);
    // In one spelling, whichever way it came: the server's answer and
    // the store's copy of the same content are then the same text.
    let json = |raw: Option<Raw<matrix_sdk::ruma::events::AnyGlobalAccountDataEventContent>>| {
        raw.map(
            |raw| match serde_json::from_str::<Value>(raw.json().get()) {
                Ok(value) => value.to_string(),
                Err(_) => raw.json().get().to_owned(),
            },
        )
    };
    let in_store = || async {
        json(
            client
                .account()
                .account_data_raw(kind.clone())
                .await
                .ok()
                .flatten(),
        )
    };
    let device = client
        .device_id()
        .map(ToString::to_string)
        .unwrap_or_default();
    // The store first: what it holds now is older than the server's
    // answer, or the same.
    let mut watch = crate::sections::Watch::new(&device, in_store().await);
    let tell = |told: crate::sections::Told| {
        if told.ends_waiting_write() {
            waiting.send_if_modified(|waiting| waiting.take().is_some());
        }
        let _ = tx.send(Update::Sections(told));
    };
    match client.account().fetch_account_data(kind.clone()).await {
        Ok(raw) => tell(watch.fetched(json(raw))),
        Err(_) => {
            if let Some(said) = watch.not_fetched() {
                tell(said);
            }
        }
    }
    let mut tick = tokio::time::interval(Duration::from_secs(4));
    // While the account has not spoken (no answer and an empty store),
    // the server is asked again, further and further apart.
    let (mut ticks, mut ask_at) = (0u32, 2u32);
    loop {
        tick.tick().await;
        if tx.is_closed() {
            break;
        }
        // Not into the store while the app is paused ([`Command::Pause`]).
        if *paused.borrow() {
            continue;
        }
        if let Some(told) = watch.look(in_store().await) {
            tell(told);
        }
        if watch.has_told() {
            continue;
        }
        ticks += 1;
        if ticks >= ask_at {
            ticks = 0;
            ask_at = (ask_at * 2).min(75);
            if let Ok(raw) = client.account().fetch_account_data(kind.clone()).await {
                tell(watch.fetched(json(raw)));
            }
        }
    }
}

/// How long to wait before a write of the sections that failed `tries`
/// times is tried once more: further apart, and then every quarter of an
/// hour for as long as mothrix runs. Giving up would leave the change on
/// this device alone, with nothing to send it again.
fn sections_retry_after(tries: usize) -> Duration {
    const WAITS: [u64; 5] = [5, 15, 60, 300, 900];
    Duration::from_secs(WAITS[tries.min(WAITS.len() - 1)])
}

/// After how many failed tries the user is told (once per change).
const SECTIONS_TRIES_SAID: usize = 5;

/// Write the account's sections into its account data, one write at a
/// time and always the newest asked for: two changes in quick succession
/// cannot reach the server the wrong way round, and one that did not get
/// there (no network) is tried again, further and further apart, until it
/// is there, a newer one takes its place, or it is given up
/// ([`watch_sections`] empties `wanted`).
async fn keep_sections(
    client: Client,
    mut wanted: tokio::sync::watch::Receiver<SectionsToKeep>,
    tx: mpsc::UnboundedSender<Update<String>>,
) {
    while wanted.changed().await.is_ok() {
        let mut tries = 0;
        loop {
            let Some((write, sections)) = wanted.borrow_and_update().clone() else {
                break;
            };
            let Err(error) = store_sections(&client, sections, write).await else {
                break;
            };
            tries += 1;
            if tries == SECTIONS_TRIES_SAID {
                let _ = tx.send(Update::Notice(format!(
                    "Your sections are not kept in the account yet (mothrix goes on trying): \
                     {error:#}"
                )));
            }
            // Again after a while, or at once with something newer.
            tokio::select! {
                () = tokio::time::sleep(sections_retry_after(tries - 1)) => {}
                changed = wanted.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    tries = 0;
                }
            }
        }
    }
}

/// Keep `sections` (this account's share) in the account data, as this
/// device's write number `write`.
async fn store_sections(client: &Client, sections: Vec<Section<String>>, write: u64) -> Result<()> {
    use matrix_sdk::ruma::events::GlobalAccountDataEventType;
    let by = client.device_id().map(|device| crate::sections::Written {
        device: device.to_string(),
        write,
    });
    let content = serde_json::value::to_raw_value(&crate::sections::Stored { sections, by })?;
    client
        .account()
        .set_account_data_raw(
            GlobalAccountDataEventType::from(crate::sections::EVENT_TYPE),
            Raw::from_json(content),
        )
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Background task
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub enum SyncStatus {
    Connecting,
    Online,
    Offline,
    Error(String),
}

/// What an account's backend tells. [`crate::accounts::Accounts::deliver`]
/// routes each one: the accounts' own stays there, and the rest reaches
/// the front end through the client state
/// ([`crate::client_state::ClientState::take`]) as a
/// [`crate::client_state::ForFrontEnd`].
#[derive(Debug)]
pub enum Update<R = RoomKey> {
    /// Our own display name.
    OwnName(String),
    /// A picture from the clipboard, saved to this file, ready to send.
    PastedImage(String),
    /// Text from the clipboard.
    PastedText(String),
    Rooms(Vec<RoomEntry<R>>),
    Timeline {
        room: R,
        items: Vec<Item>,
    },
    /// The messages of a thread of the open room, first message included.
    Thread {
        room: R,
        root: String,
        items: Vec<Item>,
    },
    /// The thread (or the pinned messages) asked for could not be opened:
    /// the room's conversation is followed again.
    ThreadFailed {
        room: R,
        root: String,
    },
    /// What the homeserver found behind a web address; empty when it
    /// found nothing.
    LinkPreview {
        url: String,
        title: String,
        description: String,
    },
    /// A new recovery key, to show once so that it can be written down.
    RecoveryKey(String),
    /// Where the homeserver sends this account's push notifications
    /// (`Command::Pushers`, and after one was removed). `account` is
    /// filled in by [`crate::accounts::Accounts`].
    Pushers {
        account: usize,
        pushers: Vec<crate::push::Registered>,
    },
    /// The answer to [`Command::RoomDetails`].
    RoomDetails(RoomDetails<R>),
    /// The answer to [`Command::EditHistory`]: the first version, then
    /// each edit; empty where they could not be loaded.
    EditHistory {
        room: R,
        event_id: String,
        versions: Vec<crate::model::Version>,
    },
    /// A picture [`Command::RoomAvatar`] or [`Command::OwnAvatar`] asked
    /// for did not come (no network, say): to be asked for again later.
    RoomAvatarMissed {
        room: R,
    },
    OwnAvatarMissed {
        user_id: String,
    },
    /// The answer to [`Command::RoomAvatar`]: the picture at `url` as a
    /// small square PNG ([`preview::make_avatar`]).
    RoomAvatar {
        room: R,
        url: String,
        png: Vec<u8>,
    },
    /// The account's own picture as a small square PNG, answering
    /// [`Command::OwnAvatar`] or [`Command::SetOwnAvatar`]; empty when it
    /// has none.
    OwnAvatar {
        user_id: String,
        png: Vec<u8>,
    },
    /// Show this room (one just made or joined) as soon as it is listed.
    GoTo(R),
    /// Who is writing in the open room right now (display names).
    Typing {
        room: R,
        names: Vec<String>,
    },
    /// Joined members of the open room, for @-mention completion.
    Members {
        room: R,
        members: Vec<Member>,
    },
    /// A downloaded picture, ready to show under its message.
    Preview {
        event_id: String,
        preview: Preview,
    },
    Sync(SyncStatus),
    /// The sync stopped after [`Command::Pause`] and the stores are
    /// closed: this account holds nothing of its store any more. With
    /// the pause's number: the answer to an earlier one, resumed from
    /// since, says nothing about the one asked last.
    Paused(u64),
    /// Results for the search that asked for `query` in the room
    /// `room_id`, or with `None` everywhere. Which search it answers is
    /// `nth`, the command's: the same words can be looked for twice, in
    /// other accounts or another place, and only the last one's count.
    SearchResults {
        nth: u64,
        query: String,
        room: Option<R>,
        hits: Vec<SearchHit<R>>,
    },
    /// The answer to [`Command::OpenPolls`]: the open polls this account
    /// has not voted in, among what this device has loaded, newest
    /// first. `nth` is the command's, as a search's.
    OpenPolls {
        nth: u64,
        polls: Vec<crate::model::OpenPoll<R>>,
    },
    /// The message asked for with [`Command::Reveal`] is now loaded
    /// (`found`), or was not there to load. `nth` is the command's: only
    /// the last jump asked counts, in the conversation it was asked in
    /// (`ClientState::take`).
    Reveal {
        nth: u64,
        event_id: String,
        found: bool,
    },
    /// What the account stores of the user's own sections
    /// ([`crate::sections`]).
    Sections(crate::sections::Told),
    /// An attachment asked for with [`Command::OpenMedia`] is on disk, for
    /// the app to show ([`media::hand_media_over`]).
    MediaFile {
        event_id: String,
        path: String,
    },
    /// A message was not sent: [`Command::Send`] refused, since the
    /// conversation it was written in is not the one followed (any more),
    /// or a message, an answer or an edit the SDK's send queue did not
    /// take. Its text as it was typed and whom it mentions, for the front
    /// end to give back to the user in the box of `into`, and `why`, a
    /// sentence to say.
    NotSent {
        into: Conversation<R>,
        text: String,
        mentions: Vec<Member>,
        why: String,
    },
    /// An attachment asked for with [`Command::OpenMedia`] is on disk and
    /// was not opened: it is of a kind mothrix opens by nothing (a web
    /// page, a program), or not the sound its name says. `name`: what
    /// its sender called it. The terminal says where it lies; an app,
    /// whose folders its user does not get to, offers to pass it on.
    MediaKept {
        event_id: String,
        path: String,
        name: String,
    },
    /// Progress of a device verification; `None` closes the dialog.
    Verify(Option<VerifyState>),
    /// Whether this device is verified (trusted by our other devices).
    Verified(bool),
    /// One-line message for the status bar.
    Notice(String),
    /// A message read for [`Command::Forward`], for `Accounts` to hand to
    /// the account of `to` (a room key) as [`Command::SendForwarded`].
    ToForward {
        to: RoomKey,
        content: String,
        encrypted_file: bool,
    },
}

impl<R> Command<R> {
    /// The room a command is about, where it names one: its key in a
    /// front end, its id once `Accounts::send` has routed it.
    pub fn room(&self) -> Option<&R> {
        match self {
            Self::To { command, .. } => command.room(),
            Self::Send { into, .. }
            | Self::SendFile { into, .. }
            | Self::SendVoice { into, .. }
            | Self::PasteImage { into }
            | Self::CreatePoll { into, .. } => Some(&into.room),
            Self::Open(room)
            | Self::SetFavourite { room, .. }
            | Self::SetLowPriority { room, .. }
            | Self::SetNotify { room, .. }
            | Self::RoomDetails { room }
            | Self::RoomAvatar { room }
            | Self::SetRoomAvatar { room, .. }
            | Self::Invite { room, .. }
            | Self::Kick { room, .. }
            | Self::Ban { room, .. }
            | Self::SetRole { room, .. }
            | Self::SetPermission { room, .. }
            | Self::SetJoining { room, .. }
            | Self::SetHistory { room, .. }
            | Self::EnableEncryption { room }
            | Self::Unban { room, .. }
            | Self::EditHistory { room, .. }
            | Self::SetRoomName { room, .. }
            | Self::SetTopic { room, .. }
            | Self::SendForwarded { room, .. }
            | Self::Leave { room }
            | Self::PreviewLink { room, .. }
            | Self::MarkRead { room }
            | Self::MarkUnread { room } => Some(room),
            Self::Search { room, .. } => room.as_ref(),
            // About the open room, an account as a whole, or the desktop.
            // (Forward: to the open room's account; its target stays a key.)
            Self::Close
            | Self::Pause(_)
            | Self::Resume
            | Self::Forward { .. }
            | Self::Typing(_)
            | Self::OpenThread { .. }
            | Self::CloseThread
            | Self::Reply { .. }
            | Self::Edit { .. }
            | Self::ClipboardPaste
            | Self::OpenPolls { .. }
            | Self::Reveal { .. }
            | Self::VerifyStart
            | Self::VerifyUser { .. }
            | Self::Verify(_)
            | Self::Delete { .. }
            | Self::React { .. }
            | Self::Paginate
            | Self::Vote { .. }
            | Self::EndPoll { .. }
            | Self::TogglePin { .. }
            | Self::StopAudio
            | Self::OpenLink(_)
            | Self::OpenMedia { .. }
            | Self::StartDm { .. }
            | Self::CreateRoom { .. }
            | Self::Join { .. }
            | Self::Recover(_)
            | Self::SetSections { .. }
            | Self::SetPusher(_)
            | Self::RemovePusher { .. }
            | Self::Pushers
            | Self::Backup { .. }
            | Self::OwnAvatar
            | Self::SetOwnAvatar { .. }
            | Self::ResetIdentity { .. } => None,
        }
    }

    /// The same command, its room named another way: `Accounts::send`
    /// gives the account the room's id for its key. ([`Command::Forward`]
    /// keeps its target's key: it comes back to `Accounts`.)
    pub fn map_room<S>(self, f: impl FnOnce(R) -> S) -> Command<S> {
        match self {
            Self::To { account, command } => Command::To {
                account,
                command: Box::new(command.map_room(f)),
            },
            Self::Open(x) => Command::Open(f(x)),
            Self::Close => Command::Close,
            Self::Pause(number) => Command::Pause(number),
            Self::Resume => Command::Resume,
            Self::Typing(x) => Command::Typing(x),
            Self::OpenThread { event_id } => Command::OpenThread { event_id },
            Self::CloseThread => Command::CloseThread,
            Self::Send {
                into,
                text,
                emote,
                mentions,
            } => Command::Send {
                into: into.map_room(f),
                text,
                emote,
                mentions,
            },
            Self::Reply {
                event_id,
                text,
                emote,
                mentions,
            } => Command::Reply {
                event_id,
                text,
                emote,
                mentions,
            },
            Self::Edit {
                event_id,
                text,
                emote,
                mentions,
            } => Command::Edit {
                event_id,
                text,
                emote,
                mentions,
            },
            Self::SendFile {
                into,
                path,
                caption,
            } => Command::SendFile {
                into: into.map_room(f),
                path,
                caption,
            },
            Self::SendVoice {
                into,
                path,
                duration_ms,
                waveform,
            } => Command::SendVoice {
                into: into.map_room(f),
                path,
                duration_ms,
                waveform,
            },
            Self::PasteImage { into } => Command::PasteImage {
                into: into.map_room(f),
            },
            Self::ClipboardPaste => Command::ClipboardPaste,
            Self::Search { nth, query, room } => Command::Search {
                nth,
                query,
                room: room.map(f),
            },
            Self::OpenPolls { nth } => Command::OpenPolls { nth },
            Self::Reveal { nth, event_id } => Command::Reveal { nth, event_id },
            Self::VerifyStart => Command::VerifyStart,
            Self::VerifyUser { user_id } => Command::VerifyUser { user_id },
            Self::Verify(x) => Command::Verify(x),
            Self::Delete { event_id } => Command::Delete { event_id },
            Self::React { event_id, key } => Command::React { event_id, key },
            Self::Paginate => Command::Paginate,
            Self::CreatePoll {
                into,
                question,
                answers,
                multiple,
                hidden,
            } => Command::CreatePoll {
                into: into.map_room(f),
                question,
                answers,
                multiple,
                hidden,
            },
            Self::Vote {
                poll_event_id,
                answers,
                format,
            } => Command::Vote {
                poll_event_id,
                answers,
                format,
            },
            Self::EndPoll {
                poll_event_id,
                format,
            } => Command::EndPoll {
                poll_event_id,
                format,
            },
            Self::TogglePin { event_id } => Command::TogglePin { event_id },
            Self::Forward { event_id, to } => Command::Forward { event_id, to },
            Self::SendForwarded {
                room,
                content,
                encrypted_file,
            } => Command::SendForwarded {
                room: f(room),
                content,
                encrypted_file,
            },
            Self::PreviewLink { room, url } => Command::PreviewLink { room: f(room), url },
            Self::StopAudio => Command::StopAudio,
            Self::OpenLink(x) => Command::OpenLink(x),
            Self::OpenMedia { event_id } => Command::OpenMedia { event_id },
            Self::SetFavourite { room, value } => Command::SetFavourite {
                room: f(room),
                value,
            },
            Self::SetLowPriority { room, value } => Command::SetLowPriority {
                room: f(room),
                value,
            },
            Self::SetNotify { room, mode } => Command::SetNotify {
                room: f(room),
                mode,
            },
            Self::RoomDetails { room } => Command::RoomDetails { room: f(room) },
            Self::RoomAvatar { room } => Command::RoomAvatar { room: f(room) },
            Self::OwnAvatar => Command::OwnAvatar,
            Self::SetOwnAvatar { data, mime } => Command::SetOwnAvatar { data, mime },
            Self::SetRoomAvatar { room, data, mime } => Command::SetRoomAvatar {
                room: f(room),
                data,
                mime,
            },
            Self::Invite { room, user_id } => Command::Invite {
                room: f(room),
                user_id,
            },
            Self::SetRole {
                room,
                user_id,
                level,
            } => Command::SetRole {
                room: f(room),
                user_id,
                level,
            },
            Self::SetPermission {
                room,
                permission,
                level,
            } => Command::SetPermission {
                room: f(room),
                permission,
                level,
            },
            Self::SetJoining { room, joining } => Command::SetJoining {
                room: f(room),
                joining,
            },
            Self::SetHistory { room, history } => Command::SetHistory {
                room: f(room),
                history,
            },
            Self::EnableEncryption { room } => Command::EnableEncryption { room: f(room) },
            Self::Unban { room, user_id } => Command::Unban {
                room: f(room),
                user_id,
            },
            Self::EditHistory { room, event_id } => Command::EditHistory {
                room: f(room),
                event_id,
            },
            Self::Kick { room, user_id } => Command::Kick {
                room: f(room),
                user_id,
            },
            Self::Ban { room, user_id } => Command::Ban {
                room: f(room),
                user_id,
            },
            Self::SetRoomName { room, name } => Command::SetRoomName {
                room: f(room),
                name,
            },
            Self::SetTopic { room, topic } => Command::SetTopic {
                room: f(room),
                topic,
            },
            Self::Leave { room } => Command::Leave { room: f(room) },
            Self::MarkRead { room } => Command::MarkRead { room: f(room) },
            Self::MarkUnread { room } => Command::MarkUnread { room: f(room) },
            Self::StartDm { user_id } => Command::StartDm { user_id },
            Self::CreateRoom { name } => Command::CreateRoom { name },
            Self::Join { target } => Command::Join { target },
            Self::Recover(x) => Command::Recover(x),
            Self::SetSections { write, sections } => Command::SetSections { write, sections },
            Self::SetPusher(x) => Command::SetPusher(x),
            Self::RemovePusher { app_id, pushkey } => Command::RemovePusher { app_id, pushkey },
            Self::Pushers => Command::Pushers,
            Self::Backup { renew } => Command::Backup { renew },
            Self::ResetIdentity { password } => Command::ResetIdentity { password },
        }
    }
}

impl<R> Update<R> {
    /// The same update, every room it names named another way:
    /// `Accounts::deliver` makes the backend's ids keys. (A
    /// [`Update::ToForward`] carries a key already.)
    pub fn map_rooms<S>(self, mut f: impl FnMut(R) -> S) -> Update<S> {
        match self {
            Self::OwnName(x) => Update::OwnName(x),
            Self::PastedImage(x) => Update::PastedImage(x),
            Self::PastedText(x) => Update::PastedText(x),
            Self::Rooms(x) => {
                Update::Rooms(x.into_iter().map(|one| one.map_room(&mut f)).collect())
            }
            Self::Timeline { room, items } => Update::Timeline {
                room: f(room),
                items,
            },
            Self::Thread { room, root, items } => Update::Thread {
                room: f(room),
                root,
                items,
            },
            Self::ThreadFailed { room, root } => Update::ThreadFailed {
                room: f(room),
                root,
            },
            Self::LinkPreview {
                url,
                title,
                description,
            } => Update::LinkPreview {
                url,
                title,
                description,
            },
            Self::RecoveryKey(x) => Update::RecoveryKey(x),
            Self::Pushers { account, pushers } => Update::Pushers { account, pushers },
            Self::RoomDetails(x) => Update::RoomDetails(x.map_room(f)),
            Self::EditHistory {
                room,
                event_id,
                versions,
            } => Update::EditHistory {
                room: f(room),
                event_id,
                versions,
            },
            Self::RoomAvatarMissed { room } => Update::RoomAvatarMissed { room: f(room) },
            Self::OwnAvatarMissed { user_id } => Update::OwnAvatarMissed { user_id },
            Self::RoomAvatar { room, url, png } => Update::RoomAvatar {
                room: f(room),
                url,
                png,
            },
            Self::OwnAvatar { user_id, png } => Update::OwnAvatar { user_id, png },
            Self::GoTo(x) => Update::GoTo(f(x)),
            Self::Typing { room, names } => Update::Typing {
                room: f(room),
                names,
            },
            Self::Members { room, members } => Update::Members {
                room: f(room),
                members,
            },
            Self::Preview { event_id, preview } => Update::Preview { event_id, preview },
            Self::Sync(x) => Update::Sync(x),
            Self::Paused(number) => Update::Paused(number),
            Self::SearchResults {
                nth,
                query,
                room,
                hits,
            } => Update::SearchResults {
                nth,
                query,
                room: room.map(&mut f),
                hits: hits.into_iter().map(|one| one.map_room(&mut f)).collect(),
            },
            Self::OpenPolls { nth, polls } => Update::OpenPolls {
                nth,
                polls: polls.into_iter().map(|one| one.map_room(&mut f)).collect(),
            },
            Self::Reveal {
                nth,
                event_id,
                found,
            } => Update::Reveal {
                nth,
                event_id,
                found,
            },
            Self::Sections(x) => Update::Sections(x),
            Self::MediaFile { event_id, path } => Update::MediaFile { event_id, path },
            Self::NotSent {
                into,
                text,
                mentions,
                why,
            } => Update::NotSent {
                mentions,
                into: into.map_room(f),
                text,
                why,
            },
            Self::MediaKept {
                event_id,
                path,
                name,
            } => Update::MediaKept {
                event_id,
                path,
                name,
            },
            Self::Verify(x) => Update::Verify(x),
            Self::Verified(x) => Update::Verified(x),
            Self::Notice(x) => Update::Notice(x),
            Self::ToForward {
                to,
                content,
                encrypted_file,
            } => Update::ToForward {
                to,
                content,
                encrypted_file,
            },
        }
    }
}

#[derive(Debug)]
pub enum Command<R = RoomKey> {
    /// `command`, for this account (its place among the front end's
    /// accounts) where it names no room: the account the user's action
    /// was about (a dialog of one account, another account's room info).
    /// Only front ends make it, and `accounts::Accounts::send` unwraps
    /// it: no account's backend gets it.
    To {
        account: usize,
        command: Box<Command<R>>,
    },
    Open(R),
    /// Stop following the open room (another account's room is shown).
    Close,
    /// The app went to the background (iOS): stop syncing and close the
    /// stores (`Client::pause`), so that nothing holds them when iOS
    /// suspends the app (it ends an app that holds a lock on a shared file
    /// then, `0xdead10cc`), and say so with [`Update::Paused`], which
    /// brings this pause's number back.
    Pause(u64),
    /// Back in the front after [`Command::Pause`]: the stores open again,
    /// and the sync starts.
    Resume,
    /// Tell the open room that we are writing, or stopped.
    Typing(bool),
    /// Show the thread that starts at this message of the open room.
    OpenThread {
        event_id: String,
    },
    /// Back from the thread to the room's conversation.
    CloseThread,
    /// Text is sent as Markdown; `mentions` are the completed @-mentions.
    ///
    /// Like everything that writes something new into the conversation
    /// (this, [`Command::SendFile`], [`Command::SendVoice`],
    /// [`Command::CreatePoll`], [`Command::PasteImage`]), it names the
    /// conversation it was written `into`, and is refused when that is
    /// not the conversation followed ([`written_into`]): what the
    /// front end shows and what the backend follows differ for a moment
    /// after every change, and for good after a thread failed to open.
    /// Of a refused message the text comes back ([`Update::NotSent`]).
    ///
    /// `text` is the message as it goes out and `emote` whether it says
    /// what one does: the front end read the message box
    /// ([`crate::composed::Composed`]); nothing here reads `/me` again.
    Send {
        into: Conversation<R>,
        text: String,
        emote: bool,
        mentions: Vec<Member>,
    },
    Reply {
        event_id: String,
        text: String,
        emote: bool,
        mentions: Vec<Member>,
    },
    Edit {
        event_id: String,
        text: String,
        emote: bool,
        mentions: Vec<Member>,
    },
    /// Upload a local file into the conversation named.
    SendFile {
        into: Conversation<R>,
        path: String,
        /// Text to show with it.
        caption: Option<String>,
    },
    /// Upload a recorded voice message into the conversation named
    /// (MSC3245): its length and loudness over time (values 0 to 1).
    SendVoice {
        into: Conversation<R>,
        path: String,
        duration_ms: u64,
        waveform: Vec<f32>,
    },
    /// Send the picture that is on the system clipboard into the
    /// conversation named.
    PasteImage {
        into: Conversation<R>,
    },
    /// Ctrl+V: hand the clipboard's picture (as a file) or text to the UI.
    ClipboardPaste,
    /// Search messages in one room (by id) or, with `None`, everywhere.
    /// `nth` says which search it is, and comes back with the answer:
    /// `Accounts::send` numbers them, whatever a front end put (0).
    Search {
        nth: u64,
        query: String,
        room: Option<R>,
    },
    /// Load history of the open room until this message is on hand.
    /// List the open polls this account has not voted in, among what
    /// this device has loaded ([`crate::open_polls`]). Sent to every
    /// account shown; `nth` says which asking it is and comes back with
    /// the answer, as a search's (`Accounts::send` gives it).
    OpenPolls {
        nth: u64,
    },
    /// Made by `ClientState::jump_to`, which numbers the jumps (`nth`,
    /// brought back by the answer).
    Reveal {
        nth: u64,
        event_id: String,
    },
    /// Ask our other devices to verify this one.
    VerifyStart,
    /// Ask another person to verify with us.
    VerifyUser {
        user_id: String,
    },
    Verify(VerifyInput),
    Delete {
        event_id: String,
    },
    /// Add the reaction, or take it back if we already gave it.
    React {
        event_id: String,
        key: String,
    },
    /// Load older messages of the open room.
    Paginate,
    /// A new poll, in the conversation named.
    CreatePoll {
        into: Conversation<R>,
        question: String,
        answers: Vec<String>,
        multiple: bool,
        hidden: bool,
    },
    /// `answers` is the complete new selection.
    Vote {
        poll_event_id: String,
        answers: Vec<String>,
        format: PollFormat,
    },
    EndPoll {
        poll_event_id: String,
        format: PollFormat,
    },
    /// Pin a message of the open room for everyone, or take the pin off.
    TogglePin {
        event_id: String,
    },
    /// Send a copy of a message of the open room into another room, of
    /// this account or another one. `Accounts` sends it to the account
    /// whose room is open, with `room_id` left a key: that account reads
    /// the message and answers with [`Update::ToForward`].
    Forward {
        event_id: String,
        to: RoomKey,
    },
    /// Send what an account read for [`Command::Forward`]: `content` is the
    /// message's type as JSON; an encrypted file is not sent into an
    /// unencrypted room.
    SendForwarded {
        room: R,
        content: String,
        encrypted_file: bool,
    },
    /// Ask the homeserver what is behind a web address (title, summary)
    /// that stands in a message of this room. The room says which
    /// account's homeserver is asked, and lets the backend refuse for a
    /// room it does not show or that is encrypted.
    PreviewLink {
        room: R,
        url: String,
    },
    /// Stop the audio that is playing.
    StopAudio,
    /// Hand a web address from a message to the browser.
    OpenLink(String),
    /// Download an image or file and hand it to the desktop's default app.
    OpenMedia {
        event_id: String,
    },
    SetFavourite {
        room: R,
        value: bool,
    },
    SetLowPriority {
        room: R,
        value: bool,
    },
    SetNotify {
        room: R,
        mode: Notify,
    },
    /// Ask for what the room info dialog shows.
    RoomDetails {
        room: R,
    },
    /// Fetch the room's picture as it is now ([`RoomEntry::avatar`]),
    /// answered with [`Update::RoomAvatar`]: for a list that shows them.
    RoomAvatar {
        room: R,
    },
    /// Fetch every account's own picture, answered with
    /// [`Update::OwnAvatar`] (`Accounts::send` hands it to all).
    OwnAvatar,
    /// A new picture for the account (`data`: an image of type `mime`).
    SetOwnAvatar {
        data: Vec<u8>,
        mime: String,
    },
    /// A new picture for the room.
    SetRoomAvatar {
        room: R,
        data: Vec<u8>,
        mime: String,
    },
    Invite {
        room: R,
        user_id: String,
    },
    /// Give a member another power level (a role).
    SetRole {
        room: R,
        user_id: String,
        level: i64,
    },
    /// Change the level a permission needs.
    SetPermission {
        room: R,
        permission: crate::room_settings::Permission,
        level: i64,
    },
    SetJoining {
        room: R,
        joining: crate::room_settings::Joining,
    },
    SetHistory {
        room: R,
        history: crate::room_settings::History,
    },
    /// Turn encryption on (it cannot be turned off).
    EnableEncryption {
        room: R,
    },
    Unban {
        room: R,
        user_id: String,
    },
    /// Every version of an edited message ([`Update::EditHistory`]).
    EditHistory {
        room: R,
        event_id: String,
    },
    Kick {
        room: R,
        user_id: String,
    },
    Ban {
        room: R,
        user_id: String,
    },
    SetRoomName {
        room: R,
        name: String,
    },
    SetTopic {
        room: R,
        topic: String,
    },
    Leave {
        room: R,
    },
    /// Read up to the newest message of a room that is not open (a swipe
    /// in the list, a notification's action).
    MarkRead {
        room: R,
    },
    /// Mark a room unread, to come back to it (a swipe in the list):
    /// the flag other clients show too, cleared when the room is read.
    MarkUnread {
        room: R,
    },
    /// Start (or find) the direct chat with someone.
    StartDm {
        user_id: String,
    },
    /// Make a new private room.
    CreateRoom {
        name: String,
    },
    /// Join a room by its address or id.
    Join {
        target: String,
    },
    Recover(String),
    /// Store the user's own sections (this account's share) in its account
    /// data ([`crate::sections`]), as this device's write of this number
    /// ([`crate::sections::Sync::to_send`] makes it).
    SetSections {
        write: u64,
        sections: Vec<Section<String>>,
    },
    /// Have the homeserver send push notifications for this account to a
    /// phone ([`crate::push`]); or stop it.
    SetPusher(crate::push::Target),
    RemovePusher {
        app_id: String,
        pushkey: String,
    },
    /// Tell the account's pushers (`Update::Pushers`).
    Pushers,
    /// Say how key backup stands; set it up if there is none. With
    /// `renew`, make a new recovery key (the old one stops working).
    Backup {
        renew: bool,
    },
    /// Throw away our cross-signing identity and make a new one. Asks
    /// the server with the account password.
    ResetIdentity {
        password: String,
    },
}

/// An account's backend, which names rooms by their ids.
pub struct Backend {
    pub updates: mpsc::UnboundedReceiver<Update<String>>,
    pub commands: mpsc::UnboundedSender<Command<String>>,
    pub user_id: String,
}

pub fn spawn(client: Client) -> Backend {
    let (update_tx, updates) = mpsc::unbounded_channel();
    let (commands, command_rx) = mpsc::unbounded_channel();
    let user_id = client
        .user_id()
        .map(ToString::to_string)
        .unwrap_or_default();
    tokio::spawn(async move {
        let failures = update_tx.clone();
        if let Err(error) = run(client, update_tx, command_rx).await {
            tracing::error!(%error, "backend stopped");
            let _ = failures.send(Update::Sync(SyncStatus::Error(format!("{error:#}"))));
        }
    });
    Backend {
        updates,
        commands,
        user_id,
    }
}

/// A task that ends when this is dropped.
struct EndsWith(JoinHandle<()>);

impl Drop for EndsWith {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct OpenRoom {
    room_id: String,
    /// The thread followed (its first message, or [`PINNED_VIEW`]); none
    /// for the room's own conversation.
    thread: Option<String>,
    room: Room,
    timeline: Arc<Timeline>,
    /// The timeline task, ended with the room: else it would follow the
    /// room on (and keep the updates' channel open) once nothing shows it.
    task: EndsWith,
    /// Tell the timeline task about something it cannot see itself.
    nudge: mpsc::UnboundedSender<Nudge>,
}

/// News for the timeline task of the open room.
enum Nudge {
    /// A poll got a new answer or was ended (its event id).
    PollChanged(String),
    /// Something shown changed outside the timeline (a pin): show it anew.
    Republish,
}

/// What a room list shows of a message: its words (the first line, without
/// the quote a reply carries), or what it is; nothing for what is no message.
fn latest_text(content: &TimelineItemContent) -> Option<String> {
    if let Some(message) = content.as_message() {
        let body = message.body();
        let words = || {
            let first = convert::reply_fallback(body)
                .map_or(body, |fallback| fallback.rest)
                .lines()
                .find(|line| !line.trim().is_empty() && !line.trim().starts_with("```"))
                .unwrap_or_default();
            crate::message::one_line(first)
        };
        return Some(match message.msgtype() {
            MessageType::Image(_) => "Photo".to_owned(),
            MessageType::Video(_) => "Video".to_owned(),
            MessageType::Audio(_) => "Audio".to_owned(),
            MessageType::File(_) => format!("File: {}", crate::message::one_line(body)),
            MessageType::Location(_) => "Location".to_owned(),
            MessageType::Emote(_) => format!("* {}", words()),
            _ => words(),
        });
    }
    if let Some(poll) = content.as_poll() {
        return Some(format!(
            "Poll: {}",
            crate::message::one_line(&poll.results().question)
        ));
    }
    match &content.as_msglike()?.kind {
        MsgLikeKind::Sticker(_) => Some("Sticker".to_owned()),
        MsgLikeKind::UnableToDecrypt(_) => Some("Encrypted message".to_owned()),
        MsgLikeKind::Redacted => Some("Deleted message".to_owned()),
        MsgLikeKind::Other(other) if other.event_type().to_string().contains("poll") => {
            Some("Poll".to_owned())
        }
        _ => None,
    }
}

/// A room's newest message, as the SDK keeps it (once it was asked to:
/// [`publish_rooms`]).
async fn latest_of(room: &Room) -> Option<Latest> {
    use matrix_sdk_ui::timeline::{LatestEventValue, Profile};
    let name = |sender: &UserId, profile: &TimelineDetails<Profile>| match profile {
        TimelineDetails::Ready(profile) => profile
            .display_name
            .as_deref()
            .map(|name| convert::shown_name(name, sender.as_str(), profile.display_name_ambiguous))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| convert::without_a_name(sender.as_str())),
        // A profile that is not there yet: the id.
        _ => convert::without_a_name(sender.as_str()),
    };
    match room.latest_event().await {
        LatestEventValue::Remote {
            timestamp,
            sender,
            is_own,
            profile,
            content,
        } => Some(Latest {
            sender: name(&sender, &profile),
            own: is_own,
            text: latest_text(&content)?,
            ts_ms: timestamp.0.into(),
        }),
        LatestEventValue::Local {
            timestamp,
            sender,
            profile,
            content,
            ..
        } => Some(Latest {
            sender: name(&sender, &profile),
            own: true,
            text: latest_text(&content)?,
            ts_ms: timestamp.0.into(),
        }),
        LatestEventValue::None | LatestEventValue::RemoteInvite { .. } => None,
    }
}

/// How long the fetching of one avatar may take: a small picture the
/// server makes.
const AVATAR_TIMEOUT: Duration = Duration::from_secs(30);

/// How long the fetching of one picture for the conversation may take
/// (at most [`crate::room_watch::MAX_PREVIEW_BYTES`], which a slow line
/// brings in this time). What a message says of its picture's size is
/// its sender's word, and the SDK reads an answer whole: without this a
/// file of any size would be read to its end.
const PREVIEW_TIMEOUT: Duration = Duration::from_secs(180);

/// Avatars fetched at once: a long room list asks for many.
static AVATAR_DOWNLOADS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);

/// A room's picture; in a direct chat without one, the other person's.
async fn avatar_of(room: &Room) -> Option<OwnedMxcUri> {
    if let Some(url) = room.avatar_url() {
        return Some(url);
    }
    if !room.is_direct().await.unwrap_or(false) {
        return None;
    }
    match room.heroes().await.as_slice() {
        [other] => other.avatar_url.clone(),
        _ => None,
    }
}

/// The picture at `url` as a small square PNG: the server's thumbnail,
/// or the picture itself where it makes none.
async fn fetch_avatar(client: &Client, url: &MxcUri) -> Option<Vec<u8>> {
    use matrix_sdk::media::MediaThumbnailSettings;
    use matrix_sdk::ruma::media::Method;
    let side = preview::AVATAR_SIDE.into();
    let thumbnail = MediaRequestParameters {
        source: MediaSource::Plain(url.to_owned()),
        format: MediaFormat::Thumbnail(MediaThumbnailSettings::with_method(
            Method::Crop,
            side,
            side,
        )),
    };
    // Only the small picture the server makes: the whole file is as
    // large as whoever set it liked, and a stranger's invitation is
    // enough to have it asked for.
    // The SDK reads an answer whole, however long it is: the time it
    // may take is the bound there is.
    let media = client.media();
    let fetch = media.get_media_content(&thumbnail, true);
    let bytes = tokio::time::timeout(AVATAR_TIMEOUT, fetch)
        .await
        .ok()?
        .ok()?;
    if bytes.len() as u64 > crate::room_watch::MAX_PREVIEW_BYTES {
        return None;
    }
    tokio::task::spawn_blocking(move || preview::make_avatar(&bytes))
        .await
        .ok()
        .flatten()
}

/// The most of a room's topic that goes with the room list: it is sent
/// with every room each time the list changes, and a topic is as long
/// as whoever set it liked.
const LISTED_TOPIC_CHARS: usize = 1000;

/// A room's topic as the room list carries it: its lines as they are,
/// cut after [`LISTED_TOPIC_CHARS`] (the room's info has all of it).
fn listed_topic(topic: &str) -> String {
    match topic.char_indices().nth(LISTED_TOPIC_CHARS) {
        Some((end, _)) => format!("{}…", &topic[..end]),
        None => topic.to_owned(),
    }
}

/// What is to be sent of `now`, the room list as it is: all of it where
/// it differs from what was sent last (`told`, none before the first),
/// nothing where it is the same. The list is looked at every few
/// seconds, and mostly nothing has changed.
fn news_of<T: PartialEq + Clone>(told: &mut Option<T>, now: T) -> Option<T> {
    if told.as_ref() == Some(&now) {
        return None;
    }
    *told = Some(now.clone());
    Some(now)
}

async fn room_entry(room: &Room) -> RoomEntry<String> {
    // One line, of a length a name has, wherever it shows (the room list,
    // notifications, the conversation's title).
    let name = crate::convert::as_a_name(&match room.cached_display_name() {
        Some(name) => name.to_string(),
        None => room
            .display_name()
            .await
            .map(|name| name.to_string())
            .unwrap_or_default(),
    });
    let server = room.unread_notification_counts();
    let (unread, mentions) = unread_counts(
        (room.num_unread_notifications(), room.num_unread_mentions()),
        (server.notification_count, server.highlight_count),
        room.is_marked_unread(),
    );
    RoomEntry {
        account: 0,
        id: room.room_id().to_string(),
        name: if name.is_empty() {
            room.room_id().to_string()
        } else {
            name
        },
        topic: listed_topic(&room.topic().unwrap_or_default()),
        is_dm: room.is_direct().await.unwrap_or(false),
        is_space: room.is_space(),
        space: String::new(),
        is_invite: room.state() == RoomState::Invited,
        notify: Notify::Default,
        favourite: room.is_favourite(),
        low_priority: room.is_low_priority(),
        unread,
        mentions,
        marked_unread: room.is_marked_unread()
            && room.num_unread_notifications() == 0
            && server.notification_count == 0,
        latest: latest_of(room).await,
        avatar: avatar_of(room).await.map(|url| url.to_string()),
    }
}

async fn run(
    client: Client,
    tx: mpsc::UnboundedSender<Update<String>>,
    mut rx: mpsc::UnboundedReceiver<Command<String>>,
) -> Result<()> {
    let _ = tx.send(Update::Sync(SyncStatus::Connecting));

    // The status bar shows our name rather than the id.
    {
        let (client, tx) = (client.clone(), tx.clone());
        tokio::spawn(async move {
            if let Ok(Some(name)) = client.account().get_display_name().await
                && !name.trim().is_empty()
            {
                let _ = tx.send(Update::OwnName(name));
            }
        });
    }

    // The user's own sections, as the account stores them: at the start
    // from the server, then whenever a sync brings a change.
    // (Ended with this backend: it holds a sender of the updates, and
    // whoever forwards them waits for the last sender to go, so a
    // signed-out account would else keep both tasks for good.)
    let (sections, sections_to_keep) = tokio::sync::watch::channel(None);
    // Whether the app is paused ([`Command::Pause`]): then what looks
    // into the store from time to time does not.
    let (paused, paused_rx) = tokio::sync::watch::channel(false);
    let _watching = EndsWith(tokio::spawn(watch_sections(
        client.clone(),
        sections.clone(),
        tx.clone(),
        paused_rx,
    )));

    let sync = SyncService::builder(client.clone())
        .with_offline_mode()
        .build()
        .await
        .context("could not set up sync (the server may lack sliding sync support)")?;
    let room_list_service = sync.room_list_service();
    let room_list = room_list_service.all_rooms().await?;
    let (entries, controller) = room_list.entries_with_dynamic_adapters(10_000);
    controller.set_filter(Box::new(new_filter_non_left()));
    let mut entries = Box::pin(entries);
    let mut sync_state = sync.state();

    let own_user_id: Option<OwnedUserId> = client.user_id().map(ToOwned::to_owned);
    let notifications = client.notification_settings().await;
    let mut rooms = Vector::new();
    // Unread counters can change without the list itself changing order.
    let mut refresh = tokio::time::interval(Duration::from_secs(4));

    // Verification requests from our other devices arrive as to-device
    // events; hand them to this loop, which runs one verification at a time.
    let (incoming_tx, mut incoming) = mpsc::unbounded_channel::<VerificationRequest>();
    let incoming_tx_rooms = incoming_tx.clone();
    client.add_event_handler(
        move |event: ToDeviceKeyVerificationRequestEvent, client: Client| {
            let incoming_tx = incoming_tx.clone();
            async move {
                let request = client
                    .encryption()
                    .get_verification_request(&event.sender, &event.content.transaction_id)
                    .await;
                if let Some(request) = request {
                    let _ = incoming_tx.send(request);
                }
            }
        },
    );
    // Other people ask in the direct chat with us, as a message.
    {
        let incoming_tx = incoming_tx_rooms;
        client.add_event_handler(move |event: OriginalSyncRoomMessageEvent, client: Client| {
            let incoming_tx = incoming_tx.clone();
            async move {
                if !matches!(event.content.msgtype, MessageType::VerificationRequest(_))
                    || Some(event.sender.as_ref()) == client.user_id()
                {
                    return;
                }
                // Requests run out after ten minutes; older ones in the
                // history are of no use.
                let age = MilliSecondsSinceUnixEpoch::now()
                    .get()
                    .saturating_sub(event.origin_server_ts.get());
                if u64::from(age) > 10 * 60 * 1000 {
                    return;
                }
                // The crypto machine takes the request in while it
                // handles the same sync; give it a moment, beside the
                // handler: the sync waits for its handlers to end.
                tokio::spawn(async move {
                    for _ in 0..10 {
                        let request = client
                            .encryption()
                            .get_verification_request(&event.sender, &event.event_id)
                            .await;
                        if let Some(request) = request {
                            let _ = incoming_tx.send(request);
                            return;
                        }
                        tokio::time::sleep(Duration::from_millis(300)).await;
                    }
                });
            }
        });
    }
    let mut verified: Option<bool> = None;

    // Responses to standard-format polls are not aggregated by the SDK;
    // note which poll changed so the open timeline can re-read it.
    let (poll_tx, mut poll_events) = mpsc::unbounded_channel::<(String, String)>();
    // Listen to raw events: the SDK cannot parse the responses some
    // clients send, so a typed handler would never see them.
    client.add_event_handler(move |raw: Raw<AnySyncMessageLikeEvent>, room: Room| {
        let poll_tx = poll_tx.clone();
        async move {
            let Ok(event) = serde_json::from_str::<Value>(raw.json().get()) else {
                return;
            };
            let about_a_poll = event["type"]
                .as_str()
                .is_some_and(stable_polls::is_poll_update);
            if let (true, Some(poll_id)) = (
                about_a_poll,
                event["content"]["m.relates_to"]["event_id"].as_str(),
            ) {
                let _ = poll_tx.send((room.room_id().to_string(), poll_id.to_owned()));
            }
        }
    });
    // Only now: a request or a vote in the first sync finds its handler.
    sync.start().await;

    let (account, account_commands) = mpsc::unbounded_channel();
    let lanes = Lanes::default();
    tokio::spawn(account_lane(
        client.clone(),
        account_commands,
        tx.clone(),
        paused.subscribe(),
        Arc::clone(&lanes.account),
    ));
    let (beside, beside_events) = mpsc::unbounded_channel();
    let sent_about_polls = SentAboutPolls::default();
    tokio::spawn(beside_lane(
        beside_events,
        tx.clone(),
        Arc::clone(&sent_about_polls),
        paused.subscribe(),
        Arc::clone(&lanes.beside),
    ));
    let _keeping = EndsWith(tokio::spawn(keep_sections(
        client.clone(),
        sections_to_keep,
        tx.clone(),
    )));
    let mut session = Session {
        client: client.clone(),
        sync,
        own_user_id,
        open: None,
        verifying: None,
        tx: tx.clone(),
        account,
        beside,
        sections,
        paused,
        sent_about_polls,
    };

    let mut gate = EmptyListGate::default();
    // The rooms whose newest message the SDK keeps (see `publish_rooms`).
    let mut listening = HashSet::new();
    // The room list as it was sent last: it is sent when it differs.
    let mut told = None;
    // Commands that came while paused, for `Resume` (see `holds`).
    let mut held = std::collections::VecDeque::new();
    // Ended by the UI (Ok) or by a stream of the sync; either way the
    // sync is stopped and the open room's task ends with the session.
    let ended = loop {
        tokio::select! {
            diffs = entries.next() => {
                let Some(diffs) = diffs else { break Err(anyhow!("room list stream ended")) };
                for diff in diffs {
                    diff.apply(&mut rooms);
                }
                if gate.show(rooms.is_empty(), Instant::now()) {
                    publish_rooms(&rooms, &notifications, &mut listening, &mut told, &tx).await;
                }
            }
            _ = refresh.tick() => {
                // Paused: nothing new to show, and the store stays alone.
                if *session.paused.borrow() {
                    continue;
                }
                if gate.show(rooms.is_empty(), Instant::now()) {
                    publish_rooms(&rooms, &notifications, &mut listening, &mut told, &tx).await;
                }
                let now = match client.encryption().get_own_device().await {
                    // Signed by our own identity, i.e. trusted by our other
                    // devices. (`is_verified` is always true for the device
                    // we are running on.)
                    Ok(Some(device)) => Some(device.is_cross_signed_by_owner()),
                    _ => None,
                };
                if now.is_some() && now != verified {
                    verified = now;
                    let _ = tx.send(Update::Verified(now == Some(true)));
                }
            }
            Some((room_id, poll_id)) = poll_events.recv() => {
                if let Some(current) = session.open.as_ref().filter(|current| current.room_id == room_id) {
                    let _ = current.nudge.send(Nudge::PollChanged(poll_id));
                }
            }
            request = incoming.recv() => {
                // A request nobody answered yet makes way for a newer one
                // (what is left over from an earlier run comes first).
                let busy = session
                    .verifying
                    .as_ref()
                    .is_some_and(|running| !running.is_closed() && !running.is_unanswered());
                // From another of our devices, or from another person.
                if let Some(request) = request
                    && !busy
                {
                    session.verifying = Some(spawn_verification(&client, request, true, &tx));
                }
            }
            state = sync_state.next() => {
                let status = match state {
                    Some(SyncState::Running) => SyncStatus::Online,
                    Some(SyncState::Offline) => SyncStatus::Offline,
                    Some(SyncState::Error(error)) => SyncStatus::Error(error.to_string()),
                    Some(SyncState::Idle | SyncState::Terminated) => SyncStatus::Connecting,
                    None => break Err(anyhow!("sync state stream ended")),
                };
                let _ = tx.send(Update::Sync(status));
            }
            command = rx.recv() => {
                // The UI is gone: shut down.
                let Some(mut command) = command else { break Ok(()) };
                if let Command::Pause(number) = command {
                    // What a lane has begun comes to its end first: its
                    // stores closed under it, it would fail halfway.
                    // Nothing new begins there.
                    session.paused.send_replace(true);
                    command = lanes
                        .done(number, PAUSING_LANES, &mut rx, &mut held)
                        .await;
                }
                if holds(*session.paused.borrow(), &command) {
                    held.push_back(command);
                    continue;
                }
                let resumes = matches!(command, Command::Resume);
                if let Err(error) = session.handle(command).await {
                    let _ = tx.send(Update::Notice(format!("{error:#}")));
                }
                // What waited for the stores, in the order it came.
                if resumes {
                    while let Some(command) = held.pop_front() {
                        if let Err(error) = session.handle(command).await {
                            let _ = tx.send(Update::Notice(format!("{error:#}")));
                        }
                    }
                }
            }
        }
    };

    session.open = None;
    session.sync.stop().await;
    ended
}

/// A local file made ready to upload: its name, type, and the details
/// other clients want (a picture's size and small version).
struct Attachment {
    path: PathBuf,
    name: String,
    mime: mime::Mime,
    config: AttachmentConfig,
}

impl Attachment {
    async fn prepare(path: &str, caption: Option<String>) -> Result<Self> {
        let path = crate::folders::expand_home(path);
        let metadata =
            std::fs::metadata(&path).with_context(|| format!("cannot read {}", path.display()))?;
        if !metadata.is_file() {
            bail!("{} is not a file", path.display());
        }
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mime = mime_guess::from_path(&path).first_or_octet_stream();
        let mut config = AttachmentConfig {
            caption: caption.map(TextMessageEventContent::markdown),
            ..AttachmentConfig::default()
        };
        // Pictures go with their size and a small version, so that other
        // clients can lay them out and preview them.
        if mime.type_() == mime::IMAGE {
            let file = path.clone();
            let size = metadata.len();
            if let Ok(Some((info, thumbnail))) =
                tokio::task::spawn_blocking(move || picture_details(&file, size)).await
            {
                config.info = Some(AttachmentInfo::Image(info));
                config.thumbnail = thumbnail;
            }
        }
        Ok(Self {
            path,
            name,
            mime,
            config,
        })
    }

    /// Send it as a voice message: an audio clip marked as voice, with its
    /// length and waveform.
    fn make_voice(&mut self, duration_ms: u64, waveform: Vec<f32>) {
        // AAC in an MP4 box (".m4a"), as players know it.
        if self.mime.type_() != mime::AUDIO || self.mime.subtype() == "m4a" {
            self.mime = "audio/mp4".parse().expect("a valid type");
        }
        let size = std::fs::metadata(&self.path).ok().map(|m| m.len());
        self.config.info = Some(AttachmentInfo::Voice(BaseAudioInfo {
            duration: Some(Duration::from_millis(duration_ms)),
            size: size.and_then(UInt::new),
            waveform: Some(
                waveform
                    .into_iter()
                    .map(|level| level.clamp(0.0, 1.0))
                    .collect(),
            ),
        }));
    }
}

/// For a short-lived process (the share extension, a notification's
/// action) that has a signed-in client but no sync running: send `text`
/// into a room, as an emote with `emote`.
pub async fn send_text(
    client: &Client,
    room_id: &str,
    text: &str,
    emote: bool,
    thread: Option<&str>,
) -> Result<()> {
    use matrix_sdk::ruma::events::room::message::Relation;
    let room = room_of(client, room_id)?;
    let mut content = MessageParts::new(text, &[], emote).into_content();
    // Into the thread the message answered is in (its root standing in
    // for the latest message there, which only the timeline would know).
    if let Some(root) = thread {
        let root = EventId::parse(root)?;
        content.relates_to = Some(Relation::Thread(
            matrix_sdk::ruma::events::relation::Thread::plain(root.clone(), root),
        ));
    }
    room.send(content)
        .await
        .context("could not send the message")?;
    Ok(())
}

/// The largest file [`send_files`] sends. It is read whole, and an
/// encrypted room's copy is made beside it: the iPhone's share extension,
/// which sends this way, is ended by the system at some 120 MB.
pub const SHARED_FILE_LIMIT: u64 = 40 * 1024 * 1024;

/// Why a file of `len` bytes is not sent by [`send_files`], if it is not.
fn too_large_to_share(name: &str, len: u64) -> Option<String> {
    const MB: u64 = 1024 * 1024;
    (len > SHARED_FILE_LIMIT).then(|| {
        format!(
            "{name} is too large to share from here ({} MB, {} MB at most): \
             send it from the chat in mothrix.",
            len.div_ceil(MB),
            SHARED_FILE_LIMIT / MB
        )
    })
}

/// Like [`send_text`], for files: each uploaded, the caption with the
/// first. None is sent when one is too large ([`SHARED_FILE_LIMIT`]).
/// `sent` counts those that went, also when a later one fails or the
/// time is up: the next try is for the rest alone.
pub async fn send_files(
    client: &Client,
    room_id: &str,
    paths: &[String],
    mut caption: Option<String>,
    sent: &std::sync::atomic::AtomicU32,
) -> Result<()> {
    let room = room_of(client, room_id)?;
    for path in paths {
        let path = crate::folders::expand_home(path);
        let len = std::fs::metadata(&path)
            .with_context(|| format!("cannot read {}", path.display()))?
            .len();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if let Some(why) = too_large_to_share(&name, len) {
            bail!(why);
        }
    }
    for path in paths {
        let file = Attachment::prepare(path, caption.take()).await?;
        let data = tokio::fs::read(&file.path).await?;
        let config = matrix_sdk::attachment::AttachmentConfig {
            info: file.config.info,
            thumbnail: file.config.thumbnail,
            caption: file.config.caption,
            ..Default::default()
        };
        room.send_attachment(file.name.clone(), &file.mime, data, config)
            .await
            .with_context(|| format!("could not send {}", file.name))?;
        sent.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    Ok(())
}

/// Read a room up to its newest message, without opening it.
pub async fn read_newest(room: &Room) {
    let mut options = matrix_sdk::room::MessagesOptions::backward();
    options.limit = 1u32.into();
    if let Ok(page) = room.messages(options).await
        && let Some(newest) = page.chunk.first().and_then(|event| event.event_id())
    {
        let _ = room
            .send_single_receipt(
                ReceiptType::Read,
                ReceiptThread::Unthreaded,
                newest.to_owned(),
            )
            .await;
    }
    if room.is_marked_unread() {
        let _ = room.set_unread_flag(false).await;
    }
}

/// A room's unread messages and mentions, from the SDK's own counts and
/// the server's (each: messages, mentions). The SDK counts from the events
/// it saw, and loses them when a room it does not follow got several at
/// once (a gap); the server cannot see mentions inside encrypted messages.
/// The larger of the two is right in both cases. A room marked unread
/// counts at least one.
fn unread_counts(sdk: (u64, u64), server: (u64, u64), marked: bool) -> (u64, u64) {
    let unread = sdk.0.max(server.0).max(u64::from(marked));
    (unread, sdk.1.max(server.1))
}

/// A room's notification setting from the user's own rule for it (`None`:
/// none, the account's default holds).
fn notify_of(mode: Option<RoomNotificationMode>) -> Notify {
    match mode {
        Some(RoomNotificationMode::AllMessages) => Notify::All,
        Some(RoomNotificationMode::MentionsAndKeywordsOnly) => Notify::Mentions,
        Some(RoomNotificationMode::Mute) => Notify::Mute,
        None => Notify::Default,
    }
}

/// The rule [`notify_of`] reads back as `notify`; `None`: the room's own
/// rules go.
fn mode_of(notify: Notify) -> Option<RoomNotificationMode> {
    match notify {
        Notify::Default => None,
        Notify::All => Some(RoomNotificationMode::AllMessages),
        Notify::Mentions => Some(RoomNotificationMode::MentionsAndKeywordsOnly),
        Notify::Mute => Some(RoomNotificationMode::Mute),
    }
}

/// Whether a message's attachment is encrypted: its key travels in the
/// message.
fn holds_encrypted_file(msgtype: &MessageType) -> bool {
    // Wherever it stands: the file itself, its thumbnail, or in a kind of
    // message this build has no name for.
    fn has_key(value: &Value) -> bool {
        match value {
            Value::Object(fields) => {
                (fields.contains_key("key") && fields.contains_key("iv"))
                    || fields.values().any(has_key)
            }
            Value::Array(items) => items.iter().any(has_key),
            _ => false,
        }
    }
    // What cannot be looked at is not passed on as harmless.
    serde_json::to_value(msgtype).map_or(true, |content| has_key(&content))
}

pub(crate) fn room_of(client: &Client, room_id: &str) -> Result<Room> {
    client
        .get_room(&RoomId::parse(room_id)?)
        .ok_or_else(|| anyhow!("unknown room"))
}

/// A Matrix id as typed: `@name:server`, with the `@` optional.
fn parse_user(typed: &str) -> Result<OwnedUserId> {
    let typed = typed.trim();
    let full = if typed.starts_with('@') {
        typed.to_owned()
    } else {
        format!("@{typed}")
    };
    UserId::parse(&full).map_err(|_| anyhow!("'{typed}' is not a Matrix ID (@name:server)"))
}

/// Send fresh room details once the server had a moment to apply a change.
fn refresh_details(
    room: Room,
    tx: &mpsc::UnboundedSender<Update<String>>,
    paused: &tokio::sync::watch::Receiver<bool>,
) {
    let (tx, mut paused) = (tx.clone(), paused.clone());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(900)).await;
        // Its people come from the store: not while paused.
        if !resumed(&mut paused).await {
            return;
        }
        // The local member list does not always learn of the change (one
        // removed while invited stayed listed): ask the server again.
        room.mark_members_missing();
        let _ = tx.send(Update::RoomDetails(room_details(&room).await));
    });
}

async fn room_details(room: &Room) -> RoomDetails<String> {
    let shown = RoomMemberships::JOIN | RoomMemberships::INVITE | RoomMemberships::BAN;
    // From the server when it answers, else what is known locally.
    let listed = match room.members(shown).await {
        Ok(members) => members,
        Err(_) => room.members_no_sync(shown).await.unwrap_or_default(),
    };
    let own = listed
        .iter()
        .find(|member| member.user_id() == room.own_user_id());
    let levels = room.power_levels_or_default().await;
    let settings = {
        use crate::room_settings::{History, Joining, RoomSettings};
        RoomSettings {
            joining: match room.join_rule() {
                Some(JoinRule::Invite) | None => Joining::Invite,
                Some(JoinRule::Knock) => Joining::Knock,
                Some(JoinRule::Public) => Joining::Public,
                Some(JoinRule::Restricted(_) | JoinRule::KnockRestricted(_)) => Joining::Restricted,
                Some(_) => Joining::Other,
            },
            history: match room.history_visibility_or_default() {
                HistoryVisibility::Invited => History::Invited,
                HistoryVisibility::Joined => History::Joined,
                HistoryVisibility::WorldReadable => History::Anyone,
                _ => History::Shared,
            },
            encrypted: room.encryption_state().is_encrypted(),
            own_level: level_of(&levels, room.own_user_id()),
            levels: permission_levels(&levels),
        }
    };
    let mut members: Vec<RoomMember> = listed
        .iter()
        .map(|member| RoomMember {
            user_id: member.user_id().to_string(),
            name: convert::as_a_name(member.name()),
            invited: *member.membership() == MembershipState::Invite,
            banned: *member.membership() == MembershipState::Ban,
            level: level_of(&levels, member.user_id()),
        })
        .collect();
    members.sort_by_key(|member| {
        (
            member.banned,
            member.invited,
            member.role(),
            member.name.to_lowercase(),
        )
    });
    RoomDetails {
        room: room.room_id().to_string(),
        name: room
            .cached_display_name()
            .map(|name| name.to_string())
            .unwrap_or_default(),
        topic: room.topic().unwrap_or_default(),
        alias: room
            .canonical_alias()
            .map(|alias| alias.to_string())
            .unwrap_or_default(),
        encrypted: room.encryption_state().is_encrypted(),
        members,
        can_invite: own.is_some_and(|own| own.can_invite()),
        can_kick: own.is_some_and(|own| own.can_kick()),
        can_ban: own.is_some_and(|own| own.can_ban()),
        can_rename: own.is_some_and(|own| own.can_send_state(StateEventType::RoomName)),
        can_set_topic: own.is_some_and(|own| own.can_send_state(StateEventType::RoomTopic)),
        can_set_avatar: own.is_some_and(|own| own.can_send_state(StateEventType::RoomAvatar)),
        settings,
    }
}

/// The rooms a space lists as its children (by room id).
async fn space_children(space: &Room) -> Vec<String> {
    let Ok(events) = space
        .get_state_events_static::<SpaceChildEventContent>()
        .await
    else {
        return Vec::new();
    };
    events
        .into_iter()
        .filter_map(|raw| match raw.deserialize().ok()? {
            // An entry without servers to join through was taken back.
            SyncOrStrippedState::Sync(SyncStateEvent::Original(event))
                if !event.content.via.is_empty() =>
            {
                Some(event.state_key.to_string())
            }
            _ => None,
        })
        .collect()
}

/// A space of the room list, with the rooms it lists (by room id).
struct Space {
    id: String,
    name: String,
    children: Vec<String>,
}

/// Section names for the rooms that are in a space: the space's name, or
/// `Space/Subspace` one level down.
fn space_sections(spaces: &[Space]) -> HashMap<String, String> {
    let parent_of = |id: &str| {
        spaces
            .iter()
            .find(|space| space.children.iter().any(|child| child == id))
    };
    let mut sections = HashMap::new();
    for Space { id, name, children } in spaces {
        let section = match parent_of(id) {
            Some(parent) => crate::sections::sub_name(
                &crate::sections::part_name(&parent.name),
                &crate::sections::part_name(name),
            ),
            None => crate::sections::part_name(name),
        };
        for child in children {
            // A room in a subspace is listed there, not again in the
            // space above.
            let deeper = sections
                .get(child)
                .is_some_and(|known: &String| known.contains('/'));
            if !deeper {
                sections.insert(child.clone(), section.clone());
            }
        }
    }
    sections
}

/// The SDK's room list can be empty for a few seconds while it starts
/// over (seen soon after starting). Showing that empties the sidebar of
/// an account; so once rooms were shown, an empty list counts only after
/// it stayed empty for a while.
#[derive(Default)]
struct EmptyListGate {
    shown_rooms: bool,
    empty_since: Option<Instant>,
}

const EMPTY_LIST_GRACE: Duration = Duration::from_secs(10);

impl EmptyListGate {
    /// Whether to show the list as it is now.
    fn show(&mut self, empty: bool, now: Instant) -> bool {
        if !empty {
            self.shown_rooms = true;
            self.empty_since = None;
            return true;
        }
        if !self.shown_rooms {
            return true;
        }
        let since = *self.empty_since.get_or_insert(now);
        now.duration_since(since) >= EMPTY_LIST_GRACE
    }
}

/// Send the room list as it is now, where it is not what was sent last
/// (`told`).
async fn publish_rooms<R>(
    rooms: &Vector<R>,
    notifications: &NotificationSettings,
    listening: &mut HashSet<OwnedRoomId>,
    told: &mut Option<Vec<RoomEntry<String>>>,
    tx: &mpsc::UnboundedSender<Update<String>>,
) where
    R: std::ops::Deref<Target = Room> + Clone,
{
    let mut out = Vec::with_capacity(rooms.len());
    let mut spaces = Vec::new();
    let client = rooms.iter().next().map(|room| room.client());
    // None also where the SDK keeps no event cache (it always does here).
    let latest_events = match &client {
        Some(client) => client.latest_events().await,
        None => None,
    };
    for room in rooms.iter() {
        // The SDK keeps a room's newest message once asked to, once
        // (`listening`: the rooms it was asked for).
        if let Some(latest_events) = &latest_events
            && !listening.contains(room.room_id())
        {
            match latest_events.listen_to_room(room.room_id()).await {
                Ok(true) => {
                    listening.insert(room.room_id().to_owned());
                }
                Ok(false) => {}
                Err(error) => {
                    tracing::debug!(%error, "the newest message of a room is not kept");
                }
            }
        }
        let mut entry = room_entry(room).await;
        entry.notify = notify_of(
            notifications
                .get_user_defined_room_notification_mode(room.room_id())
                .await,
        );
        if entry.is_space {
            spaces.push(Space {
                id: entry.id.clone(),
                name: entry.name.clone(),
                children: space_children(room).await,
            });
        }
        out.push(entry);
    }
    let sections = space_sections(&spaces);
    for entry in &mut out {
        if !entry.is_space
            && let Some(section) = sections.get(&entry.id)
        {
            entry.space = section.clone();
        }
    }
    // Whoever takes the updates keeps the list it was sent.
    if let Some(rooms) = news_of(told, out) {
        let _ = tx.send(Update::Rooms(rooms));
    }
}

/// What the backend of one account keeps while it runs.
struct Session {
    client: Client,
    sync: SyncService,
    own_user_id: Option<OwnedUserId>,
    /// The conversation followed: a room, and its timeline, a thread's or
    /// its pinned messages'.
    open: Option<OpenRoom>,
    verifying: Option<Verifying>,
    tx: mpsc::UnboundedSender<Update<String>>,
    /// Commands for [`account_lane`].
    account: mpsc::UnboundedSender<Command<String>>,
    /// Events for [`beside_lane`].
    beside: mpsc::UnboundedSender<Beside>,
    /// The sections to keep in the account, for [`keep_sections`].
    sections: tokio::sync::watch::Sender<SectionsToKeep>,
    /// Paused by the app ([`Command::Pause`]): the sync is stopped, and
    /// the timers that look into the store wait.
    paused: tokio::sync::watch::Sender<bool>,
    /// What was sent about polls since the start (a vote, an end), with
    /// the room it went to, as [`crate::open_polls::open_polls`] takes
    /// it: the list of polls to vote in is right about them before the
    /// server sent them back.
    /// Shared with [`beside_lane`], which adds what it sent.
    sent_about_polls: SentAboutPolls,
}

impl Session {
    /// Carry out a command, or pass it on. Three kinds, by what they wait
    /// for:
    ///
    /// - What uses or changes the conversation followed (open, send,
    ///   react, …) is done here, in the order it was asked for. Messages
    ///   go through the SDK's send queue, so this does not wait for the
    ///   server, except to open a room (and to accept its invitation).
    /// - What changes something on the server for a room by its id or for
    ///   the account (invite, rename, join, key backup, …) goes to
    ///   [`account_lane`]: in order among themselves, and however long the
    ///   server takes, the room list and the conversation go on.
    /// - What only looks something up (search, room details, a link's
    ///   preview, a file, older messages) gets a task of its own.
    ///
    /// (Events the timeline's queue cannot send, a vote in a format the
    /// SDK has no type for, leave through [`beside_lane`].)
    ///
    /// What writes something new into the conversation says which one it
    /// was written for, and is refused when another is followed
    /// ([`written_into`]).
    ///
    /// An error becomes a notice, whichever way.
    async fn handle(&mut self, command: Command<String>) -> Result<()> {
        let Self {
            client,
            sync,
            own_user_id,
            open,
            verifying,
            tx,
            account,
            beside,
            sections: sections_to_keep,
            paused,
            sent_about_polls,
        } = self;
        let (client, sync, tx) = (&*client, &*sync, &*tx);
        let own_user_id = own_user_id.as_deref();
        // `Accounts::send` unwraps it; were it ever not, it is meant here.
        let mut command = command;
        while let Command::To { command: inner, .. } = command {
            command = *inner;
        }
        match command {
            Command::To { .. } => {}
            Command::Close => {
                *open = None;
            }
            // In the loop: what came before is done, what comes after
            // waits for the sync to be stopped (or started) whole.
            Command::Pause(number) => {
                paused.send_replace(true);
                // What waits to be sent waits on: the queue writes to the
                // store with every message. One on its way is not cut off
                // (the SDK ends it), the next does not start.
                client.send_queue().set_enabled(false).await;
                sync.stop().await;
                // The SDK's own tasks (its event cache, encryption, media
                // cache) go on writing after the sync stopped: the stores
                // are closed, once what is being written is written, so
                // that no file of them is locked while the app is
                // suspended. What still comes is refused until `Resume`.
                if let Err(error) = client.pause().await {
                    tracing::warn!(%error, "the stores did not close");
                }
                let _ = tx.send(Update::Paused(number));
            }
            Command::Resume => {
                // The stores first: what waited for the pause to end
                // reads them as soon as it is told.
                if let Err(error) = client.resume().await {
                    tracing::warn!(%error, "the stores did not open again");
                }
                paused.send_replace(false);
                sync.start().await;
            }
            Command::Open(room_id) => {
                if open.as_ref().is_some_and(|current| {
                    follows_already(&current.room_id, &room_id, current.room.state())
                }) {
                    return Ok(());
                }
                *open = None;
                let parsed = RoomId::parse(&room_id)?;
                let room = client
                    .get_room(&parsed)
                    .ok_or_else(|| anyhow!("unknown room"))?;
                if room.state() == RoomState::Invited {
                    room.join()
                        .await
                        .context("could not accept the invitation")?;
                }
                // Ask the server for this room's full timeline, not just the
                // latest event the room list needs.
                sync.room_list_service()
                    .set_room_subscriptions(&[&parsed])
                    .await;
                *open = Some(
                    open_timeline(room, View::Live, own_user_id, tx, paused.subscribe()).await?,
                );
            }
            Command::Typing(typing) => {
                if let Some(current) = open.as_ref() {
                    // Beside the loop: a server that is slow to take the
                    // notice must not hold up the message sent after it.
                    // Not worth a message in the status bar if it fails.
                    let room = current.room.clone();
                    tokio::spawn(async move {
                        let _ = room.typing_notice(typing).await;
                    });
                }
            }
            Command::OpenThread { event_id } => {
                let room_id = open.as_ref().map(|current| current.room_id.clone());
                let room_id = room_id.ok_or_else(|| anyhow!("open a room first"))?;
                let view = if event_id == PINNED_VIEW {
                    View::Pinned
                } else {
                    // Before the room is let go of: with an id that is
                    // none, the room stays followed, and the UI is told
                    // to go back to it.
                    match EventId::parse(&event_id) {
                        Ok(root) => View::Thread(root),
                        Err(error) => {
                            let _ = tx.send(Update::ThreadFailed {
                                room: room_id,
                                root: event_id,
                            });
                            return Err(anyhow!(error).context("could not open the thread"));
                        }
                    }
                };
                let Some(current) = open.take() else {
                    return Ok(());
                };
                drop(current.task);
                let room = current.room.clone();
                *open = Some(
                    match open_timeline(room, view, own_user_id, tx, paused.subscribe()).await {
                        Ok(thread) => thread,
                        // Back to the room rather than to nothing.
                        Err(error) => {
                            let _ = tx.send(Update::ThreadFailed {
                                room: current.room_id.clone(),
                                root: event_id,
                            });
                            *open = Some(
                                open_timeline(
                                    current.room,
                                    View::Live,
                                    own_user_id,
                                    tx,
                                    paused.subscribe(),
                                )
                                .await?,
                            );
                            return Err(error.context("could not open the thread"));
                        }
                    },
                );
            }
            Command::CloseThread => {
                if let Some(current) = open.take() {
                    drop(current.task);
                    *open = Some(
                        open_timeline(
                            current.room,
                            View::Live,
                            own_user_id,
                            tx,
                            paused.subscribe(),
                        )
                        .await?,
                    );
                }
            }
            Command::Send {
                into,
                text,
                emote,
                mentions,
            } => {
                // Refused, the text goes back to whoever wrote it, as it
                // was typed.
                let Ok(timeline) = written_into(open, &into, String::new) else {
                    let _ = tx.send(Update::NotSent {
                        into,
                        text: crate::composed::as_typed(&text, emote),
                        mentions,
                        why: NO_LONGER_OPEN.to_owned(),
                    });
                    return Ok(());
                };
                let message = MessageParts::new(&text, &mentions, emote);
                let sent = timeline
                    .send(message.into_content().into())
                    .await
                    .context("could not send the message");
                if let Err(error) = sent {
                    give_back(tx, into, &text, emote, mentions, &error);
                }
            }
            Command::SendFile {
                into,
                path,
                caption,
            } => {
                let queued = async {
                    let timeline =
                        written_into(open, &into, || unsent_file(&path, caption.as_deref()))?;
                    let file = Attachment::prepare(&path, caption).await?;
                    let _ = tx.send(Update::Notice(format!("Sending {}…", file.name)));
                    timeline
                        .send_attachment(AttachmentSource::File(file.path), file.mime, file.config)
                        .use_send_queue()
                        .await
                        .with_context(|| format!("could not send {}", file.name))
                }
                .await;
                // The queue has read the file by now, or it was refused
                // or failed: a copy made for sending goes either way.
                crate::folders::sent(Path::new(&path));
                queued?;
            }
            Command::SendVoice {
                into,
                path,
                duration_ms,
                waveform,
            } => {
                let timeline = written_into(open, &into, || "the voice message".to_owned())?;
                let mut file = Attachment::prepare(&path, None).await?;
                file.make_voice(duration_ms, waveform);
                timeline
                    .send_attachment(AttachmentSource::File(file.path), file.mime, file.config)
                    .use_send_queue()
                    .await
                    .context("could not send the voice message")?;
            }
            Command::Search {
                nth,
                query,
                room: room_id,
            } => {
                let client = client.clone();
                let tx = tx.clone();
                // It reads the store's events: not while paused.
                spawn_resumed(paused.subscribe(), async move {
                    let room = room_id.as_deref().and_then(|id| RoomId::parse(id).ok());
                    let hits = crate::search::search(&client, &query, room.as_deref()).await;
                    let _ = tx.send(Update::SearchResults {
                        nth,
                        query,
                        room: room_id,
                        hits,
                    });
                });
            }
            Command::OpenPolls { nth } => {
                let client = client.clone();
                let tx = tx.clone();
                let own = own_user_id.map(ToString::to_string).unwrap_or_default();
                let sent = lock(sent_about_polls).clone();
                // It reads the store's events: not while paused.
                spawn_resumed(paused.subscribe(), async move {
                    let polls = crate::open_polls::open_polls(&client, &own, &sent).await;
                    let _ = tx.send(Update::OpenPolls { nth, polls });
                });
            }
            Command::Reveal { nth, event_id } => {
                // Nowhere to look, or nothing to look for: answered too,
                // so that the jump ends and is not waited for.
                let (Ok(timeline), Ok(id)) = (timeline_of(open), EventId::parse(&event_id)) else {
                    let _ = tx.send(Update::Reveal {
                        nth,
                        event_id,
                        found: false,
                    });
                    return Ok(());
                };
                let timeline = Arc::clone(timeline);
                let tx = tx.clone();
                let mut paused = paused.subscribe();
                tokio::spawn(async move {
                    // Page back through history until the message turns up.
                    for _ in 0..60 {
                        // Each page goes into the store: not while paused.
                        if !resumed(&mut paused).await {
                            return;
                        }
                        if timeline.item_by_event_id(&id).await.is_some() {
                            let _ = tx.send(Update::Reveal {
                                nth,
                                event_id,
                                found: true,
                            });
                            return;
                        }
                        match timeline.paginate_backwards(100).await {
                            Ok(false) => {}
                            Ok(true) | Err(_) => break,
                        }
                    }
                    let found = timeline.item_by_event_id(&id).await.is_some();
                    let _ = tx.send(Update::Reveal {
                        nth,
                        event_id,
                        found,
                    });
                });
            }
            Command::PasteImage { into } => {
                // Beside the loop, like the two below: a clipboard tool
                // waits for the program that owns the clipboard, which
                // may never answer, and a verification's start waits for
                // the server. The picture goes into the conversation that
                // was followed when it was asked for.
                let timeline = Arc::clone(written_into(open, &into, || {
                    "the pasted picture".to_owned()
                })?);
                let tx = tx.clone();
                tokio::spawn(async move {
                    let pasted = async {
                        let (bytes, mime_type) = from_clipboard(read_clipboard_image).await?;
                        let extension = mime_type.rsplit('/').next().unwrap_or("png");
                        let filename = format!("pasted-{}.{extension}", seconds_now());
                        let mime: mime::Mime = mime_type.parse().unwrap_or(mime::IMAGE_PNG);
                        timeline
                            .send_attachment(
                                AttachmentSource::Data { bytes, filename },
                                mime,
                                AttachmentConfig::default(),
                            )
                            .use_send_queue()
                            .await
                            .context("could not send the picture")?;
                        anyhow::Ok(())
                    };
                    if let Err(error) = pasted.await {
                        let _ = tx.send(Update::Notice(format!("{error:#}")));
                    }
                });
            }
            Command::ClipboardPaste => {
                let tx = tx.clone();
                tokio::spawn(async move {
                    let pasted = async {
                        let clip = from_clipboard(|| match read_clipboard_image() {
                            Ok(image) => Ok(Ok(image)),
                            Err(no_image) => read_clipboard_text().map(Err).ok_or(no_image),
                        })
                        .await?;
                        Ok(match clip {
                            Ok((bytes, mime_type)) => {
                                let extension = mime_type.rsplit('/').next().unwrap_or("png");
                                let dir = crate::folders::cache()
                                    .context("no cache directory on this system")?
                                    .join("pasted");
                                crate::folders::private_dir(&dir)?;
                                let file =
                                    dir.join(format!("pasted-{}.{extension}", seconds_now()));
                                crate::folders::write_private(&file, &bytes)?;
                                Update::PastedImage(file.display().to_string())
                            }
                            Err(text) => Update::PastedText(text),
                        })
                    };
                    let update = pasted.await.unwrap_or_else(|error: anyhow::Error| {
                        Update::Notice(format!("{error:#}"))
                    });
                    let _ = tx.send(update);
                });
            }
            Command::VerifyStart => {
                if verifying.as_ref().is_some_and(|inputs| !inputs.is_closed()) {
                    bail!("a verification is already running");
                }
                let asking = client.clone();
                *verifying = Some(start_verification(client, tx, async move {
                    verify::request(&asking).await
                }));
            }
            Command::VerifyUser { user_id } => {
                if verifying.as_ref().is_some_and(|inputs| !inputs.is_closed()) {
                    bail!("a verification is already running");
                }
                let user = parse_user(&user_id)?;
                let asking = client.clone();
                *verifying = Some(start_verification(client, tx, async move {
                    verify::request_user(&asking, &user).await
                }));
            }
            Command::Verify(input) => {
                let delivered = verifying
                    .as_ref()
                    .is_some_and(|inputs| inputs.send(input).is_ok());
                // Nothing is running any more (finished or failed): this just
                // dismisses the dialog.
                if !delivered {
                    *verifying = None;
                    let _ = tx.send(Update::Verify(None));
                }
            }
            Command::Paginate => {
                if let Some(current) = open.as_ref()
                    && pages(current.thread.as_deref())
                {
                    let timeline = Arc::clone(&current.timeline);
                    // The page goes into the store: not while paused.
                    let tx = tx.clone();
                    spawn_resumed(paused.subscribe(), async move {
                        if let Err(error) = timeline.paginate_backwards(40).await {
                            tracing::warn!("earlier messages: {error}");
                            let _ = tx.send(Update::Notice(format!(
                                "Could not load earlier messages: {error}"
                            )));
                        }
                    });
                }
            }
            Command::Vote {
                poll_event_id,
                answers,
                format,
            } => {
                let timeline = timeline_of(open)?;
                followed_message(timeline, &poll_event_id, "The vote was not sent").await?;
                // What the list of open polls is told once it went out.
                let about = own_user_id.map(|own| {
                    (
                        timeline.room().room_id().to_string(),
                        crate::open_polls::sent_vote(
                            own.as_str(),
                            &poll_event_id,
                            &answers,
                            now_ms(),
                        ),
                    )
                });
                // Answer in the format the poll was asked in.
                match format {
                    PollFormat::Unstable => {
                        let content = UnstablePollResponseEventContent::new(
                            answers,
                            EventId::parse(&poll_event_id)?,
                        );
                        timeline
                            .send(AnyMessageLikeEventContent::UnstablePollResponse(content))
                            .await
                            .context("could not send the vote")?;
                        lock(sent_about_polls).extend(about);
                    }
                    // These go out as raw JSON: the SDK's types cannot express
                    // the layouts other clients use.
                    PollFormat::Standard | PollFormat::Mixed => {
                        let (event_type, content) =
                            stable_polls::response_event(format, &poll_event_id, &answers);
                        let _ = beside.send(Beside {
                            room: timeline.room().clone(),
                            event_type: event_type.into(),
                            content,
                            what: "the vote",
                            about,
                        });
                    }
                }
            }
            Command::Reply {
                event_id,
                text,
                emote,
                mentions,
            } => {
                let (timeline, into) = followed(open)?;
                let sent = async {
                    let id = EventId::parse(&event_id)?;
                    let mut message = MessageParts::new(&text, &mentions, emote);
                    // The quote in front is for clients that know a reply by it
                    // alone (IServ's messenger); the others take it off again.
                    if let Some(quoted) = timeline
                        .item_by_event_id(&id)
                        .await
                        .and_then(|item| Quoted::of(&item))
                    {
                        message = message.quoting(&quoted, timeline.room().room_id().as_str());
                    }
                    timeline
                        .send_reply(message.into_content_without_relation(), id)
                        .await
                        .context("could not send the reply")
                }
                .await;
                if let Err(error) = sent {
                    give_back(tx, into, &text, emote, mentions, &error);
                }
            }
            Command::Edit {
                event_id,
                text,
                emote,
                mentions,
            } => {
                let (timeline, into) = followed(open)?;
                let content =
                    MessageParts::new(&text, &mentions, emote).into_content_without_relation();
                let edited = async {
                    timeline
                        .edit(&item_id(&event_id)?, EditedContent::RoomMessage(content))
                        .await
                        .context("could not edit the message")
                }
                .await;
                // The new text comes back as a refused edit's does in the
                // app's view: into the box, to be put right or copied.
                if let Err(error) = edited {
                    give_back(tx, into, &text, emote, mentions, &error);
                }
            }
            Command::Delete { event_id } => {
                timeline_of(open)?
                    .redact(&item_id(&event_id)?, None)
                    .await
                    .context("could not delete the message")?;
            }
            Command::React { event_id, key } => {
                timeline_of(open)?
                    .toggle_reaction(&item_id(&event_id)?, &key)
                    .await
                    .context("could not send the reaction")?;
            }
            Command::CreatePoll {
                into,
                question,
                answers,
                multiple,
                hidden,
            } => {
                let content = build_poll_start(&question, &answers, multiple, hidden)?;
                written_into(open, &into, || unsent_poll(&question, &answers))?
                    .send(AnyMessageLikeEventContent::UnstablePollStart(
                        UnstablePollStartEventContent::New(content),
                    ))
                    .await
                    .context("could not create the poll")?;
            }
            Command::EndPoll {
                poll_event_id,
                format,
            } => {
                let timeline = timeline_of(open)?;
                followed_message(timeline, &poll_event_id, "The poll was not ended").await?;
                let text = "The poll has ended.";
                let about = own_user_id.map(|own| {
                    (
                        timeline.room().room_id().to_string(),
                        crate::open_polls::sent_end(own.as_str(), &poll_event_id, now_ms()),
                    )
                });
                match format {
                    PollFormat::Unstable => {
                        let content =
                            UnstablePollEndEventContent::new(text, EventId::parse(&poll_event_id)?);
                        timeline
                            .send(AnyMessageLikeEventContent::UnstablePollEnd(content))
                            .await
                            .context("could not end the poll")?;
                        lock(sent_about_polls).extend(about);
                    }
                    PollFormat::Standard | PollFormat::Mixed => {
                        let (event_type, content) =
                            stable_polls::end_event(format, &poll_event_id, text);
                        let _ = beside.send(Beside {
                            room: timeline.room().clone(),
                            event_type: event_type.into(),
                            content,
                            what: "the poll's end",
                            about,
                        });
                    }
                }
            }
            Command::TogglePin { event_id } => {
                let current = open.as_ref().ok_or_else(|| anyhow!("open a room first"))?;
                let id = followed_message(&current.timeline, &event_id, "The pin was not changed")
                    .await?;
                let pinned = current
                    .room
                    .pinned_event_ids()
                    .is_some_and(|ids| ids.contains(&id));
                let (room, tx, nudge) = (current.room.clone(), tx.clone(), current.nudge.clone());
                // On its own, with a time limit: a server that never answers
                // (seen with IServ) must not hold up the account's other commands.
                tokio::spawn(async move {
                    let change = async {
                        if pinned {
                            room.unpin_event(&id).await
                        } else {
                            room.pin_event(&id).await
                        }
                    };
                    let notice = match tokio::time::timeout(Duration::from_secs(20), change).await {
                        Ok(Ok(_)) if pinned => "Unpinned.".to_owned(),
                        Ok(Ok(_)) => "Pinned for everyone in the room.".to_owned(),
                        Ok(Err(error)) => {
                            format!(
                                "Could not change the pin (you may not be allowed to here): {error}"
                            )
                        }
                        Err(_) => "The server did not answer the pin in 20 seconds.".to_owned(),
                    };
                    let _ = tx.send(Update::Notice(notice));
                    // Show it once the server has confirmed.
                    tokio::time::sleep(Duration::from_millis(1200)).await;
                    let _ = nudge.send(Nudge::Republish);
                });
            }
            Command::Forward {
                event_id,
                to: room_id,
            } => {
                let timeline = timeline_of(open)?;
                let item = timeline
                    .item_by_event_id(&EventId::parse(&event_id)?)
                    .await
                    .ok_or_else(|| anyhow!("that message is no longer loaded"))?;
                let message = item
                    .content()
                    .as_message()
                    .ok_or_else(|| anyhow!("only messages and files can be forwarded"))?;
                // The same content (for files: the same upload, unless the
                // copy goes out through another homeserver), without the
                // reply or thread it belonged to, and saying who wrote it.
                let msgtype = message.msgtype();
                // By the name the conversation shows: with the id where
                // others in the room have the same one.
                let sender = item.sender().to_string();
                let from = match item.sender_profile() {
                    TimelineDetails::Ready(profile) => {
                        profile.display_name.as_deref().map(|name| {
                            convert::shown_name(name, &sender, profile.display_name_ambiguous)
                        })
                    }
                    _ => None,
                }
                .filter(|name| !name.is_empty())
                .unwrap_or(sender);
                let content = crate::forward::attributed(serde_json::to_value(msgtype)?, &from);
                let _ = tx.send(Update::ToForward {
                    to: room_id,
                    content: content.to_string(),
                    encrypted_file: holds_encrypted_file(msgtype),
                });
            }
            Command::PreviewLink { room: room_id, url } => {
                let shown = open.as_ref().map(|current| {
                    let plain = matches!(
                        current.room.encryption_state(),
                        matrix_sdk::EncryptionState::NotEncrypted
                    );
                    (current.room_id.as_str(), plain)
                });
                if !previews_links(shown, &room_id) {
                    return Ok(());
                }
                let client = client.clone();
                let tx = tx.clone();
                tokio::spawn(async move {
                    let data = client
                        .media()
                        .get_media_preview(&url, None)
                        .await
                        .ok()
                        .flatten()
                        .and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok())
                        .unwrap_or_default();
                    let text = |key: &str| {
                        data[key]
                            .as_str()
                            .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
                            .unwrap_or_default()
                    };
                    let _ = tx.send(Update::LinkPreview {
                        title: text("og:title"),
                        description: text("og:description"),
                        url,
                    });
                });
            }
            Command::StopAudio => {
                let notice = if media::stop_audio() {
                    "Stopped."
                } else {
                    "Nothing is playing."
                };
                let _ = tx.send(Update::Notice(notice.to_owned()));
            }
            Command::OpenLink(address) => {
                // Only what a browser or mail program is meant to get.
                if !desktop_opens(&address) {
                    bail!("mothrix does not open this kind of address");
                }
                media::open_with_desktop(address.as_ref())
                    .context("could not start the browser")?;
                let _ = tx.send(Update::Notice(format!("Opened {address}")));
            }
            Command::OpenMedia { event_id } => {
                let timeline = Arc::clone(timeline_of(open)?);
                let client = client.clone();
                let tx = tx.clone();
                // Downloads can take a while; do not hold up other commands.
                // Not into the store (its media cache) while paused.
                spawn_resumed(paused.subscribe(), async move {
                    let _ = tx.send(media::open_media(&client, &timeline, event_id).await);
                });
            }
            Command::RoomDetails { room: room_id } => {
                let room = room_of(client, &room_id)?;
                let tx = tx.clone();
                // Its people come from the store: not while paused.
                spawn_resumed(paused.subscribe(), async move {
                    let _ = tx.send(Update::RoomDetails(room_details(&room).await));
                });
            }
            Command::EditHistory {
                room: room_id,
                event_id,
            } => {
                let found = room_of(client, &room_id).and_then(|room| {
                    Ok((room, EventId::parse(&event_id).context("not a message")?))
                });
                let (room, id) = match found {
                    Ok(found) => found,
                    Err(error) => {
                        // The dialog waits for an answer: an empty one.
                        let _ = tx.send(Update::EditHistory {
                            room: room_id,
                            event_id,
                            versions: Vec::new(),
                        });
                        return Err(error);
                    }
                };
                let tx = tx.clone();
                // Edits are decrypted, the store's work: not while paused.
                spawn_resumed(paused.subscribe(), async move {
                    let versions = match edit_history(&room, &id).await {
                        Ok(versions) => versions,
                        Err(error) => {
                            let _ = tx.send(Update::Notice(format!(
                                "Could not load the edits: {error:#}"
                            )));
                            Vec::new()
                        }
                    };
                    let _ = tx.send(Update::EditHistory {
                        room: room_id,
                        event_id,
                        versions,
                    });
                });
            }
            Command::RoomAvatar { room: room_id } => {
                let room = room_of(client, &room_id)?;
                let Some(url) = avatar_of(&room).await else {
                    return Ok(());
                };
                let (client, tx) = (client.clone(), tx.clone());
                let mut paused = paused.subscribe();
                tokio::spawn(async move {
                    let Ok(_permit) = AVATAR_DOWNLOADS.acquire().await else {
                        return;
                    };
                    // Not into the store (its media cache) while paused.
                    if !resumed(&mut paused).await {
                        return;
                    }
                    let _ = tx.send(match fetch_avatar(&client, &url).await {
                        Some(png) => Update::RoomAvatar {
                            room: room_id,
                            url: url.to_string(),
                            png,
                        },
                        None => Update::RoomAvatarMissed { room: room_id },
                    });
                });
            }
            Command::OwnAvatar => {
                let (client, tx) = (client.clone(), tx.clone());
                // Not into the store (its media cache) while paused.
                spawn_resumed(paused.subscribe(), async move {
                    let Some(user_id) = client.user_id().map(|id| id.to_string()) else {
                        return;
                    };
                    let png = match client.account().get_avatar_url().await {
                        Ok(Some(url)) => fetch_avatar(&client, &url).await,
                        Ok(None) => Some(Vec::new()),
                        Err(_) => None,
                    };
                    let _ = tx.send(match png {
                        Some(png) => Update::OwnAvatar { user_id, png },
                        // Not known now: what was shown stays.
                        None => Update::OwnAvatarMissed { user_id },
                    });
                });
            }
            Command::MarkRead { room: room_id } => {
                let room = room_of(client, &room_id)?;
                spawn_resumed(paused.subscribe(), async move {
                    read_newest(&room).await;
                });
            }
            Command::MarkUnread { room: room_id } => {
                let room = room_of(client, &room_id)?;
                let tx = tx.clone();
                spawn_resumed(paused.subscribe(), async move {
                    if let Err(error) = room.set_unread_flag(true).await {
                        let _ = tx.send(Update::Notice(format!(
                            "Could not mark the room unread: {error}"
                        )));
                    }
                });
            }
            Command::SetSections { write, sections } => {
                let _ = sections_to_keep.send(Some((write, sections)));
            }
            Command::Leave { room: room_id } => {
                if open
                    .as_ref()
                    .is_some_and(|current| current.room_id == room_id)
                {
                    *open = None;
                }
                let _ = account.send(Command::Leave { room: room_id });
            }
            command @ (Command::SendForwarded { .. }
            | Command::SetFavourite { .. }
            | Command::SetLowPriority { .. }
            | Command::SetNotify { .. }
            | Command::Invite { .. }
            | Command::Kick { .. }
            | Command::Ban { .. }
            | Command::SetRole { .. }
            | Command::SetPermission { .. }
            | Command::SetJoining { .. }
            | Command::SetHistory { .. }
            | Command::EnableEncryption { .. }
            | Command::Unban { .. }
            | Command::SetRoomName { .. }
            | Command::SetTopic { .. }
            | Command::SetOwnAvatar { .. }
            | Command::SetRoomAvatar { .. }
            | Command::StartDm { .. }
            | Command::CreateRoom { .. }
            | Command::Join { .. }
            | Command::Backup { .. }
            | Command::ResetIdentity { .. }
            | Command::SetPusher(_)
            | Command::RemovePusher { .. }
            | Command::Pushers
            | Command::Recover(_)) => {
                let _ = account.send(command);
            }
        }
        Ok(())
    }
}

/// Carries out, one after the other, the commands that change something
/// on the server for a room by its id or for the account
/// ([`Session::handle`] says which). A server that takes its time (or a
/// reset waiting to be approved in the browser) holds up only these.
async fn account_lane(
    client: Client,
    mut commands: mpsc::UnboundedReceiver<Command<String>>,
    tx: mpsc::UnboundedSender<Update<String>>,
    mut paused: tokio::sync::watch::Receiver<bool>,
    turn: Arc<tokio::sync::Semaphore>,
) {
    while let Some(command) = commands.recv().await {
        // Each goes into the store: none starts while paused, and one
        // begun before goes on to its end, which the pause waits for by
        // the turn ([`Lanes`]).
        let Some(_turn) = permit_while_running(&turn, &mut paused).await else {
            return;
        };
        if let Err(error) = account_command(&client, command, &tx, &paused).await {
            let _ = tx.send(Update::Notice(format!("{error:#}")));
        }
    }
}

/// How long a pause waits for what the lanes have begun: with stopping
/// the sync and closing the stores after it, less than iOS gives an app
/// that goes to the background.
const PAUSING_LANES: Duration = Duration::from_secs(12);

/// The turns of [`account_lane`] and [`beside_lane`]: a lane has its own
/// while it carries something out, so that a pause can wait for it.
struct Lanes {
    account: Arc<tokio::sync::Semaphore>,
    beside: Arc<tokio::sync::Semaphore>,
}

impl Default for Lanes {
    fn default() -> Self {
        let turn = || Arc::new(tokio::sync::Semaphore::new(1));
        Self {
            account: turn(),
            beside: turn(),
        }
    }
}

impl Lanes {
    /// Wait, `limit` at most, until neither lane has anything under way
    /// (the app was said to be paused: they begin nothing), and give the
    /// command to go on with: the pause (the last one's number, if it was
    /// asked for again), or the `Resume` that came meanwhile: the app is
    /// in front again, and must not wait for a slow server. Other
    /// commands that come go to `held`.
    async fn done(
        &self,
        mut number: u64,
        limit: Duration,
        commands: &mut mpsc::UnboundedReceiver<Command<String>>,
        held: &mut std::collections::VecDeque<Command<String>>,
    ) -> Command<String> {
        let idle = async {
            let _ = tokio::join!(self.account.acquire(), self.beside.acquire());
        };
        let idle = tokio::time::timeout(limit, idle);
        tokio::pin!(idle);
        loop {
            tokio::select! {
                biased;
                done = &mut idle => {
                    if done.is_err() {
                        tracing::warn!("pausing while a command is still under way");
                    }
                    return Command::Pause(number);
                }
                command = commands.recv() => match command {
                    Some(Command::Pause(again)) => number = again,
                    Some(Command::Resume) => return Command::Resume,
                    Some(command) => held.push_back(command),
                    // The UI is gone: the loop sees it next.
                    None => return Command::Pause(number),
                },
            }
        }
    }
}

async fn account_command(
    client: &Client,
    command: Command<String>,
    tx: &mpsc::UnboundedSender<Update<String>>,
    paused: &tokio::sync::watch::Receiver<bool>,
) -> Result<()> {
    match command {
        Command::SendForwarded {
            room: room_id,
            content,
            encrypted_file,
        } => {
            let target = room_of(client, &room_id)?;
            crate::forward::only_encrypted(&target, encrypted_file).await?;
            let msgtype: MessageType = serde_json::from_str(&content)?;
            target
                .send(RoomMessageEventContent::new(msgtype))
                .await
                .context("could not forward the message")?;
            let name = target
                .cached_display_name()
                .map(|name| crate::convert::as_a_name(&name.to_string()))
                .unwrap_or_default();
            let _ = tx.send(Update::Notice(format!("Forwarded to {name}.")));
        }
        Command::SetFavourite {
            room: room_id,
            value,
        } => {
            let room = room_of(client, &room_id)?;
            room.set_is_favourite(value, None)
                .await
                .context("could not change the pin")?;
        }
        Command::SetLowPriority {
            room: room_id,
            value,
        } => {
            let room = room_of(client, &room_id)?;
            room.set_is_low_priority(value, None)
                .await
                .context("could not change the priority")?;
        }
        Command::SetNotify {
            room: room_id,
            mode,
        } => {
            let room_id = RoomId::parse(&room_id)?;
            let settings = client.notification_settings().await;
            match mode_of(mode) {
                None => settings.delete_user_defined_room_rules(&room_id).await,
                Some(mode) => settings.set_room_notification_mode(&room_id, mode).await,
            }
            .context("could not change the notifications")?;
        }
        Command::Invite {
            room: room_id,
            user_id,
        } => {
            let room = room_of(client, &room_id)?;
            let user = parse_user(&user_id)?;
            room.invite_user_by_id(&user)
                .await
                .with_context(|| format!("could not invite {user}"))?;
            let _ = tx.send(Update::Notice(format!("Invited {user}.")));
            refresh_details(room, tx, paused);
        }
        Command::Kick {
            room: room_id,
            user_id,
        } => {
            let room = room_of(client, &room_id)?;
            let user = parse_user(&user_id)?;
            room.kick_user(&user, None)
                .await
                .with_context(|| format!("could not remove {user}"))?;
            let _ = tx.send(Update::Notice(format!("Removed {user} from the room.")));
            refresh_details(room, tx, paused);
        }
        Command::Unban {
            room: room_id,
            user_id,
        } => {
            let room = room_of(client, &room_id)?;
            let user = parse_user(&user_id)?;
            room.unban_user(&user, None)
                .await
                .with_context(|| format!("could not lift the ban on {user}"))?;
            let _ = tx.send(Update::Notice(format!(
                "{user} may come back (with an invitation where one is needed)."
            )));
            refresh_details(room, tx, paused);
        }
        Command::SetRole {
            room: room_id,
            user_id,
            level,
        } => {
            let room = room_of(client, &room_id)?;
            let user = parse_user(&user_id)?;
            change_power_levels(&room, |levels| set_role(levels, user.as_str(), level))
                .await
                .with_context(|| format!("could not change the role of {user}"))?;
            let _ = tx.send(Update::Notice(format!("Changed the role of {user}.")));
            refresh_details(room, tx, paused);
        }
        Command::SetPermission {
            room: room_id,
            permission,
            level,
        } => {
            let room = room_of(client, &room_id)?;
            change_power_levels(&room, |levels| set_permission(levels, permission, level))
                .await
                .context("could not change the permission")?;
            refresh_details(room, tx, paused);
        }
        Command::SetJoining {
            room: room_id,
            joining,
        } => {
            use crate::room_settings::Joining;
            let room = room_of(client, &room_id)?;
            let rule = match joining {
                Joining::Invite => JoinRule::Invite,
                Joining::Knock => JoinRule::Knock,
                Joining::Public => JoinRule::Public,
                Joining::Restricted | Joining::Other => bail!("mothrix cannot set that rule"),
            };
            room.privacy_settings()
                .update_join_rule(rule)
                .await
                .context("could not change who may join")?;
            refresh_details(room, tx, paused);
        }
        Command::SetHistory {
            room: room_id,
            history,
        } => {
            use crate::room_settings::History;
            let room = room_of(client, &room_id)?;
            let visibility = match history {
                History::Shared => HistoryVisibility::Shared,
                History::Invited => HistoryVisibility::Invited,
                History::Joined => HistoryVisibility::Joined,
                History::Anyone => HistoryVisibility::WorldReadable,
            };
            room.privacy_settings()
                .update_room_history_visibility(visibility)
                .await
                .context("could not change who reads the history")?;
            refresh_details(room, tx, paused);
        }
        Command::EnableEncryption { room: room_id } => {
            let room = room_of(client, &room_id)?;
            room.enable_encryption()
                .await
                .context("could not turn encryption on")?;
            let _ = tx.send(Update::Notice("The room is encrypted now.".to_owned()));
            refresh_details(room, tx, paused);
        }
        Command::Ban {
            room: room_id,
            user_id,
        } => {
            let room = room_of(client, &room_id)?;
            let user = parse_user(&user_id)?;
            room.ban_user(&user, None)
                .await
                .with_context(|| format!("could not ban {user}"))?;
            let _ = tx.send(Update::Notice(format!("Banned {user}.")));
            refresh_details(room, tx, paused);
        }
        Command::SetRoomName {
            room: room_id,
            name,
        } => {
            let room = room_of(client, &room_id)?;
            room.set_name(name)
                .await
                .context("could not rename the room")?;
            refresh_details(room, tx, paused);
        }
        Command::SetTopic {
            room: room_id,
            topic,
        } => {
            let room = room_of(client, &room_id)?;
            room.set_room_topic(&topic)
                .await
                .context("could not change the topic")?;
            refresh_details(room, tx, paused);
        }
        Command::SetOwnAvatar { data, mime } => {
            let mime: mime_guess::mime::Mime = mime.parse().context("not a picture")?;
            client
                .account()
                .upload_avatar(&mime, data.clone())
                .await
                .context("could not change your picture")?;
            if let Some(user_id) = client.user_id().map(|id| id.to_string()) {
                let png = tokio::task::spawn_blocking(move || preview::make_avatar(&data))
                    .await
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                let _ = tx.send(Update::OwnAvatar { user_id, png });
            }
        }
        Command::SetRoomAvatar {
            room: room_id,
            data,
            mime,
        } => {
            let room = room_of(client, &room_id)?;
            let mime: mime_guess::mime::Mime = mime.parse().context("not a picture")?;
            room.upload_avatar(&mime, data, None)
                .await
                .context("could not change the room's picture")?;
            refresh_details(room, tx, paused);
        }
        Command::StartDm { user_id } => {
            let user = parse_user(&user_id)?;
            let room = match client.get_dm_room(&user) {
                Some(room) => room,
                None => client
                    .create_dm(&user)
                    .await
                    .with_context(|| format!("could not start a chat with {user}"))?,
            };
            let _ = tx.send(Update::GoTo(room.room_id().to_string()));
        }
        Command::CreateRoom { name } => {
            let mut request = create_room::v3::Request::new();
            request.name = Some(name);
            request.preset = Some(create_room::v3::RoomPreset::PrivateChat);
            // Private rooms are encrypted from the start, as other clients
            // make them.
            request.initial_state = vec![
                InitialStateEvent::with_empty_state_key(
                    RoomEncryptionEventContent::with_recommended_defaults(),
                )
                .to_raw_any(),
            ];
            let room = client
                .create_room(request)
                .await
                .context("could not make the room")?;
            let _ = tx.send(Update::GoTo(room.room_id().to_string()));
        }
        Command::Join { target } => {
            let target = <&RoomOrAliasId>::try_from(target.trim())
                .map_err(|_| anyhow!("'{target}' is not a room address (#name:server) or id"))?;
            let room = client
                .join_room_by_id_or_alias(target, &[])
                .await
                .with_context(|| format!("could not join {target}"))?;
            let _ = tx.send(Update::GoTo(room.room_id().to_string()));
        }
        Command::Backup { renew } => {
            let recovery = client.encryption().recovery();
            match backup_step(recovery.state(), renew) {
                BackupStep::Say(text) => {
                    let _ = tx.send(Update::Notice(text.to_owned()));
                }
                BackupStep::NewKey => {
                    let key = recovery
                        .reset_key()
                        .await
                        .context("could not make a new recovery key")?;
                    let _ = tx.send(Update::RecoveryKey(key));
                }
                BackupStep::SetUp => {
                    let _ = tx.send(Update::Notice("Setting up key backup…".to_owned()));
                    let key = recovery
                        .enable()
                        .await
                        .context("could not set up key backup")?;
                    let _ = tx.send(Update::RecoveryKey(key));
                }
            }
        }
        Command::ResetIdentity { password } => {
            let recovery = client.encryption().recovery();
            let handle = recovery
                .reset_identity()
                .await
                .context("could not start the reset")?;
            if let Some(handle) = handle {
                match handle.auth_type() {
                    CrossSigningResetAuthType::Uiaa(info) => {
                        let user = client
                            .user_id()
                            .ok_or_else(|| anyhow!("not signed in"))?
                            .to_owned();
                        let auth = info.as_password_auth_data(
                            uiaa::UserIdentifier::Matrix(uiaa::MatrixUserIdentifier::new(
                                user.to_string(),
                            )),
                            password,
                        );
                        handle
                            .reset(auth)
                            .await
                            .context("the identity was not reset")?;
                    }
                    CrossSigningResetAuthType::OAuth(info) => {
                        let url = info.approval_url.to_string();
                        // Any other address is only shown.
                        if approval_opens(&url) {
                            let _ = media::open_with_desktop(url.as_ref());
                        }
                        let _ = tx.send(Update::Notice(format!(
                            "Approve the reset in your browser: {url}"
                        )));
                        // The SDK asks until it is approved, for two
                        // minutes; this is only in case it should not
                        // end: everything else that changes the account
                        // waits behind it.
                        tokio::time::timeout(
                            Duration::from_secs(10 * 60),
                            handle.reset(info.as_auth_data()),
                        )
                        .await
                        .context("the reset was not approved in time; nothing was changed")?
                        .context("the reset was not approved; nothing was changed")?;
                    }
                }
            }
            // The old backup went with the old identity.
            let key = recovery
                .enable()
                .await
                .context("identity reset, but key backup could not be set up again")?;
            let _ = tx.send(Update::Notice(
                "Identity reset. Verify your other devices again.".to_owned(),
            ));
            let _ = tx.send(Update::RecoveryKey(key));
        }
        Command::SetPusher(target) => {
            if let Err(error) = crate::push::add(client, &target).await {
                let _ = tx.send(Update::Notice(format!(
                    "Push notifications could not be set up: {error:#}"
                )));
            }
        }
        Command::RemovePusher { app_id, pushkey } => {
            crate::push::remove(client, &app_id, &pushkey)
                .await
                .context("the push target could not be removed")?;
            let pushers = crate::push::list(client).await?;
            let _ = tx.send(Update::Pushers {
                account: 0,
                pushers,
            });
        }
        Command::Pushers => {
            let pushers = crate::push::list(client)
                .await
                .context("the push targets could not be read")?;
            let _ = tx.send(Update::Pushers {
                account: 0,
                pushers,
            });
        }
        Command::Recover(key) => {
            client
                .encryption()
                .recovery()
                .recover(key.trim())
                .await
                .context("the recovery key was not accepted")?;
            let _ = tx.send(Update::Notice(
                "Encryption recovery set up; old messages will decrypt as they load.".to_owned(),
            ));
        }
        Command::Leave { room: room_id } => {
            let room = room_of(client, &room_id)?;
            room.leave().await.context("could not leave the room")?;
            let _ = tx.send(Update::Notice("Left the room.".to_owned()));
        }
        // `Session::handle` keeps everything else.
        other => bail!("not a command for the account's lane: {other:?}"),
    }
    Ok(())
}

/// Whether the homeserver is asked what is behind a link of the room
/// `asked`. It makes the preview, and would learn of a link from a room
/// it cannot read otherwise: only for the room open here (`shown`: its
/// id, and whether it is known not to be encrypted), so that the answer
/// is this account's own and about a room whose state it has.
fn previews_links(shown: Option<(&str, bool)>, asked: &str) -> bool {
    shown.is_some_and(|(room_id, plain)| plain && room_id == asked)
}

/// A user, room or event id as it stands in a matrix.to address. Ids
/// from the early days may hold nearly anything: a `)` would end the
/// Markdown link the id is put into, a `"` the HTML attribute, and what
/// follows would be read as Markdown or HTML of ours. Whatever is not
/// usual in an id is percent-encoded.
fn in_address(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric() || b"@!$:._=-/+".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Whether an address is one a browser or mail program is meant to get:
/// the same ones a message shows as links ([`crate::inline::site`]).
fn desktop_opens(address: &str) -> bool {
    crate::inline::site(address).is_some()
}

/// Whether the address a homeserver names for approving an identity
/// reset is opened in the browser. The server may name anything: only a
/// web page, and only an encrypted one.
fn approval_opens(address: &str) -> bool {
    address.starts_with("https://") && desktop_opens(address)
}

/// What `/backup` (`renew`: `/backup new`) does about key backup.
#[derive(Debug, PartialEq, Eq)]
enum BackupStep {
    /// Nothing; say this.
    Say(&'static str),
    /// Make a new recovery key for the backup there is.
    NewKey,
    /// Set key backup up, with its recovery key.
    SetUp,
}

fn backup_step(state: RecoveryState, renew: bool) -> BackupStep {
    match (state, renew) {
        (RecoveryState::Enabled, false) => {
            BackupStep::Say("Key backup is on. `/backup new` makes a new recovery key.")
        }
        (RecoveryState::Incomplete, false) => BackupStep::Say(
            "Key backup exists, but this device lacks its key: /recover <recovery key>, or /verify.",
        ),
        (RecoveryState::Enabled | RecoveryState::Incomplete, true) => BackupStep::NewKey,
        (RecoveryState::Disabled, _) => BackupStep::SetUp,
        // Not read from the server yet (right after the start): setting
        // up now would make new secret storage over a backup there may
        // be, and its written-down recovery key would no longer open it.
        (RecoveryState::Unknown, _) => BackupStep::Say(
            "Whether key backup is on is not known yet: try /backup again in a moment.",
        ),
    }
}

/// The verification that is running.
struct Verifying {
    inputs: mpsc::UnboundedSender<VerifyInput>,
    /// An incoming request the user has not accepted yet.
    unanswered: Arc<std::sync::atomic::AtomicBool>,
}

impl Verifying {
    fn is_closed(&self) -> bool {
        self.inputs.is_closed()
    }

    fn send(&self, input: VerifyInput) -> Result<(), mpsc::error::SendError<VerifyInput>> {
        self.inputs.send(input)
    }

    fn is_unanswered(&self) -> bool {
        self.unanswered.load(std::sync::atomic::Ordering::Relaxed)
    }
}

fn spawn_verification(
    client: &Client,
    request: VerificationRequest,
    incoming: bool,
    tx: &mpsc::UnboundedSender<Update<String>>,
) -> Verifying {
    let (inputs_tx, inputs) = mpsc::unbounded_channel();
    let unanswered = Arc::new(std::sync::atomic::AtomicBool::new(false));
    tokio::spawn(verify::run(
        client.clone(),
        request,
        incoming,
        tx.clone(),
        inputs,
        Arc::clone(&unanswered),
    ));
    Verifying {
        inputs: inputs_tx,
        unanswered,
    }
}

/// Start a verification of our asking: `ask` sends the request (to our
/// other devices, or to another person), in the verification's own task,
/// since the server may take its time over it. Esc meanwhile ends it
/// there and then ([`unless_given_up`]).
fn start_verification(
    client: &Client,
    tx: &mpsc::UnboundedSender<Update<String>>,
    ask: impl Future<Output = Result<VerificationRequest>> + Send + 'static,
) -> Verifying {
    let (inputs_tx, mut inputs) = mpsc::unbounded_channel();
    let unanswered = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (client, tx, waits) = (client.clone(), tx.clone(), Arc::clone(&unanswered));
    let _ = tx.send(Update::Verify(Some(VerifyState::Waiting)));
    tokio::spawn(async move {
        let asking = tokio::time::timeout(Duration::from_secs(60), ask);
        let Some(asked) = unless_given_up(asking, &mut inputs).await else {
            // Without a word, but for closing the dialog should it
            // still be there.
            let _ = tx.send(Update::Verify(None));
            return;
        };
        let failed = match asked {
            Ok(Ok(request)) => {
                return verify::run(client, request, false, tx, inputs, waits).await;
            }
            Ok(Err(error)) => format!("{error:#}"),
            Err(_) => "The server did not answer the request.".to_owned(),
        };
        let _ = tx.send(Update::Verify(Some(VerifyState::Failed(failed))));
    });
    Verifying {
        inputs: inputs_tx,
        unanswered,
    }
}

/// What `asking` (a verification's request on its way to the server)
/// comes to; none when the user gave it up meanwhile (Esc), or nobody
/// waits for it any more. Left to wait for the request, the Esc was
/// taken only once that was out, up to a minute later: the dialog, long
/// closed, came back to say "Cancelled".
async fn unless_given_up<T>(
    asking: impl Future<Output = T>,
    inputs: &mut mpsc::UnboundedReceiver<VerifyInput>,
) -> Option<T> {
    tokio::pin!(asking);
    loop {
        tokio::select! {
            asked = &mut asking => return Some(asked),
            input = inputs.recv() => match input {
                Some(VerifyInput::Cancel) | None => return None,
                // Nothing to accept or confirm yet.
                Some(VerifyInput::Accept | VerifyInput::Confirm) => {}
            },
        }
    }
}

/// Read the clipboard with `read` (which runs a clipboard tool and waits
/// for it), off the async threads and not for ever.
async fn from_clipboard<T: Send + 'static>(
    read: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    match tokio::time::timeout(Duration::from_secs(10), tokio::task::spawn_blocking(read)).await {
        Ok(read) => read.context("could not read the clipboard")?,
        Err(_) => bail!("the clipboard did not answer"),
    }
}

/// The time in seconds, for the name of a pasted picture.
fn seconds_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default()
}

/// The time in milliseconds, as events are dated.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or_default()
}

/// Picture formats looked for on the clipboard, best first.
const CLIPBOARD_IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];

/// From the formats a clipboard tool lists, pick the picture to take.
pub fn pick_clipboard_image_type(listed: &str) -> Option<&'static str> {
    CLIPBOARD_IMAGE_TYPES
        .into_iter()
        .find(|wanted| listed.lines().any(|offered| offered.trim() == *wanted))
}

/// Read a picture from the system clipboard with `wl-paste` (Wayland) or
/// `xclip` (X11). Returns the bytes and their MIME type.
fn read_clipboard_image() -> Result<(Vec<u8>, String)> {
    use std::process::Command as Process;

    let tools: [(&str, &[&str], &[&str]); 2] = [
        ("wl-paste", &["--list-types"], &["--type"]),
        (
            "xclip",
            &["-selection", "clipboard", "-t", "TARGETS", "-o"],
            &["-selection", "clipboard", "-o", "-t"],
        ),
    ];
    let mut tool_found = false;
    for (tool, list_args, read_args) in tools {
        let Ok(listed) = Process::new(tool).args(list_args).output() else {
            continue;
        };
        tool_found = true;
        let Some(mime_type) = pick_clipboard_image_type(&String::from_utf8_lossy(&listed.stdout))
        else {
            continue;
        };
        let data = Process::new(tool).args(read_args).arg(mime_type).output()?;
        if data.status.success() && !data.stdout.is_empty() {
            return Ok((data.stdout, mime_type.to_owned()));
        }
    }
    // macOS has no tool of its own for pictures; pngpaste is the usual one.
    if let Ok(data) = Process::new("pngpaste").arg("-").output() {
        if data.status.success() && !data.stdout.is_empty() {
            return Ok((data.stdout, "image/png".to_owned()));
        }
        tool_found = true;
    }
    if tool_found {
        bail!("there is no picture on the clipboard");
    }
    bail!(
        "reading a picture from the clipboard needs wl-paste (Wayland), xclip (X11) or pngpaste (macOS)"
    )
}

/// Text on the system clipboard, if a clipboard tool is there and has any.
fn read_clipboard_text() -> Option<String> {
    use std::process::Command as Process;

    let tools: [(&str, &[&str]); 4] = [
        ("wl-paste", &["--no-newline", "--type", "text"]),
        ("xclip", &["-selection", "clipboard", "-o"]),
        // macOS and Windows.
        ("pbpaste", &[]),
        (
            "powershell",
            &["-NoProfile", "-Command", "Get-Clipboard -Raw"],
        ),
    ];
    for (tool, args) in tools {
        if let Ok(output) = Process::new(tool).args(args).output()
            && output.status.success()
            && !output.stdout.is_empty()
        {
            return Some(String::from_utf8_lossy(&output.stdout).into_owned());
        }
    }
    None
}

/// The longest side of the small version sent along with a picture.
const THUMBNAIL_SIDE: u32 = 800;

/// Size of a picture file (as it is shown, upright) and, when it is
/// large, a smaller JPEG of it: none where decoding it would take more
/// memory than is safe ([`preview::make_thumbnail`]). `None` when the
/// file cannot be read as a picture.
fn picture_details(path: &Path, bytes: u64) -> Option<(BaseImageInfo, Option<Thumbnail>)> {
    let file = std::fs::read(path).ok()?;
    let (width, height) = preview::upright_size(&file)?;
    let info = BaseImageInfo {
        width: UInt::new(u64::from(width)),
        height: UInt::new(u64::from(height)),
        size: UInt::new(bytes),
        ..BaseImageInfo::default()
    };
    if width.max(height) <= THUMBNAIL_SIDE {
        return Some((info, None));
    }
    let Some(small) = preview::make_thumbnail(&file, THUMBNAIL_SIDE) else {
        return Some((info, None));
    };
    drop(file);
    let mut data = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 80)
        .encode_image(&small)
        .ok()?;
    let thumbnail = Thumbnail {
        content_type: mime::IMAGE_JPEG,
        width: UInt::new(u64::from(small.width()))?,
        height: UInt::new(u64::from(small.height()))?,
        size: UInt::new(data.len() as u64)?,
        data,
    };
    Some((info, Some(thumbnail)))
}

/// A message ready to send: plain text, optional HTML, and who is mentioned.
pub struct MessageParts {
    pub plain: String,
    pub html: Option<String>,
    pub mentioned: Vec<OwnedUserId>,
    pub emote: bool,
}

impl MessageParts {
    /// `text` is Markdown as typed. Every `@Display Name` that was completed
    /// from the member list ([`crate::mentions`]) becomes a proper mention: a link in the HTML,
    /// the bare name in the plain text, and an entry in `m.mentions` (which
    /// is what makes the other person's client notify them). `emote`:
    /// it says what the sender does (`m.emote`).
    pub fn new(text: &str, mentions: &[Member], emote: bool) -> Self {
        let mut plain = String::with_capacity(text.len());
        let mut source = String::with_capacity(text.len());
        let mut mentioned: Vec<OwnedUserId> = Vec::new();

        // One pass over the text as typed: each name where it stands as a
        // word, and not in code. Replacing name after name in the whole
        // text would also find a short name inside the link just made for
        // a longer one, or inside an e-mail address.
        let mut done = 0;
        for (at, member) in crate::mentions::each(text, mentions) {
            let Ok(user_id) = UserId::parse(&member.user_id) else {
                continue;
            };
            let before = &text[done..at.start];
            // The name is another person's text: as Markdown it must stay
            // a name, whatever marks or HTML it holds.
            let label: String = member
                .name
                .chars()
                .flat_map(|c| {
                    c.is_ascii_punctuation()
                        .then_some('\\')
                        .into_iter()
                        .chain([c])
                })
                .collect();
            source.push_str(before);
            source.push_str(&format!(
                "[{label}](https://matrix.to/#/{})",
                in_address(&member.user_id)
            ));
            plain.push_str(before);
            plain.push_str(&member.name);
            if !mentioned.contains(&user_id) {
                mentioned.push(user_id);
            }
            done = at.end;
        }
        plain.push_str(&text[done..]);
        source.push_str(&text[done..]);

        // `None` when the text has no formatting at all: then plain is enough.
        let html = FormattedBody::markdown(&source).map(|formatted| formatted.body);
        Self {
            plain,
            html,
            mentioned,
            emote,
        }
    }

    pub fn into_content(self) -> RoomMessageEventContent {
        let content = match (self.emote, self.html) {
            (false, Some(html)) => RoomMessageEventContent::text_html(self.plain, html),
            (false, None) => RoomMessageEventContent::text_plain(self.plain),
            (true, Some(html)) => RoomMessageEventContent::emote_html(self.plain, html),
            (true, None) => RoomMessageEventContent::emote_plain(self.plain),
        };
        if self.mentioned.is_empty() {
            content
        } else {
            content.add_mentions(Mentions::with_user_ids(self.mentioned))
        }
    }

    pub fn into_content_without_relation(self) -> RoomMessageEventContentWithoutRelation {
        let content = match (self.emote, self.html) {
            (false, Some(html)) => {
                RoomMessageEventContentWithoutRelation::text_html(self.plain, html)
            }
            (false, None) => RoomMessageEventContentWithoutRelation::text_plain(self.plain),
            (true, Some(html)) => {
                RoomMessageEventContentWithoutRelation::emote_html(self.plain, html)
            }
            (true, None) => RoomMessageEventContentWithoutRelation::emote_plain(self.plain),
        };
        if self.mentioned.is_empty() {
            content
        } else {
            content.add_mentions(Mentions::with_user_ids(self.mentioned))
        }
    }

    /// A reply with the quote of what it answers in front (the "reply
    /// fallback" the spec had until v1.13): `> <@amy:x> her words` and an
    /// empty line in the text, an `<mx-reply>` block in the HTML. Clients
    /// that know replies by `m.in_reply_to` take it off again (the SDK,
    /// Element); some know a reply by the quote alone (IServ's
    /// messenger). The quoted words go in as text, never as HTML.
    pub fn quoting(mut self, quoted: &Quoted, room_id: &str) -> Self {
        let star = if quoted.emote { "* " } else { "" };
        let mut lines = quoted.text.lines();
        let mut plain = format!(
            "> {star}<{}> {}\n",
            quoted.sender,
            lines.next().unwrap_or_default()
        );
        for line in lines {
            plain.push_str(&format!("> {line}\n"));
        }
        plain.push('\n');
        let own_html = self
            .html
            .take()
            .unwrap_or_else(|| text_as_html(&self.plain));
        plain.push_str(&self.plain);
        self.plain = plain;
        self.html = Some(format!(
            "<mx-reply><blockquote><a href=\"https://matrix.to/#/{}/{}\">In reply to</a> \
             {star}<a href=\"https://matrix.to/#/{}\">{}</a><br>{}</blockquote></mx-reply>{own_html}",
            in_address(room_id),
            in_address(&quoted.event_id),
            in_address(&quoted.sender),
            crate::forward::escape(&quoted.sender),
            text_as_html(&quoted.text),
        ));
        self
    }
}

/// Text as HTML that shows it as it is: its lines kept.
fn text_as_html(text: &str) -> String {
    crate::forward::escape(text).replace('\n', "<br>")
}

/// The beginning of a message, for quoting it in a reply: the quote
/// goes into the reply's text and into its HTML, and with all of a long
/// message (a pasted log) in both the reply is larger than a server
/// takes, however short the answer.
fn quote_of(text: &str) -> String {
    const LINES: usize = 6;
    const CHARS: usize = 600;
    let mut quote: String = text.lines().take(LINES).collect::<Vec<_>>().join("\n");
    let mut cut = text.lines().nth(LINES).is_some();
    if let Some((at, _)) = quote.char_indices().nth(CHARS) {
        quote.truncate(at);
        cut = true;
    }
    if cut {
        quote.push('…');
    }
    quote
}

/// What a reply quotes of the message it answers (see
/// [`MessageParts::quoting`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quoted {
    pub event_id: String,
    pub sender: String,
    /// The words, without a quote of their own in front; for a file what
    /// the spec says in its place ("sent an image.").
    pub text: String,
    pub emote: bool,
}

impl Quoted {
    /// What there is to quote of a timeline item; nothing for what is no
    /// message (a state event, one that could not be decrypted).
    fn of(item: &EventTimelineItem) -> Option<Self> {
        let content = item.content();
        let (text, emote) = if let Some(message) = content.as_message() {
            let text = match message.msgtype() {
                MessageType::Image(_) => "sent an image.".to_owned(),
                MessageType::Video(_) => "sent a video.".to_owned(),
                MessageType::Audio(_) => "sent an audio file.".to_owned(),
                MessageType::File(_) => "sent a file.".to_owned(),
                MessageType::Location(_) => "sent a location.".to_owned(),
                _ => {
                    let body = message.body();
                    quote_of(convert::reply_fallback(body).map_or(body, |fallback| fallback.rest))
                }
            };
            (text, matches!(message.msgtype(), MessageType::Emote(_)))
        } else if let Some(poll) = content.as_poll() {
            (quote_of(&poll.results().question), false)
        } else {
            match &content.as_msglike()?.kind {
                MsgLikeKind::Sticker(_) => ("sent a sticker.".to_owned(), false),
                // Polls in the formats the SDK does not take (IServ's).
                MsgLikeKind::Other(other) if other.event_type().to_string().contains("poll") => {
                    ("sent a poll.".to_owned(), false)
                }
                _ => return None,
            }
        };
        Some(Self {
            event_id: item.event_id()?.to_string(),
            sender: item.sender().to_string(),
            text,
            emote,
        })
    }
}

/// An event that does not go through the timeline's queue (a vote or a
/// poll's end in a format the SDK's types cannot say).
struct Beside {
    room: Room,
    event_type: String,
    content: Value,
    /// What to call it when it could not be sent.
    what: &'static str,
    /// What the list of open polls is told once it went out (the room
    /// id, and the event as [`crate::open_polls`] reads it).
    about: Option<(String, Value)>,
}

/// What was sent about polls since the start, with the room it went to
/// ([`Session::sent_about_polls`]).
type SentAboutPolls = Arc<std::sync::Mutex<Vec<(String, Value)>>>;

/// The list behind a lock; one that a panic left is still the list.
fn lock<T>(shared: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    shared
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Send what does not go through the timeline's queue, beside the
/// backend's loop: the server may take its time (or ask to wait and try
/// again), and what the user does next must not wait for it. One after
/// the other, in the order they were asked for: of two votes in one poll
/// the later one counts, and sent each on its own the first, tried
/// again, could arrive last.
async fn beside_lane(
    mut events: mpsc::UnboundedReceiver<Beside>,
    tx: mpsc::UnboundedSender<Update<String>>,
    sent_about_polls: SentAboutPolls,
    mut paused: tokio::sync::watch::Receiver<bool>,
    turn: Arc<tokio::sync::Semaphore>,
) {
    while let Some(event) = events.recv().await {
        // Not while paused, as the account's lane.
        let Some(_turn) = permit_while_running(&turn, &mut paused).await else {
            return;
        };
        match event.room.send_raw(&event.event_type, event.content).await {
            // Only what went out takes a poll off the list.
            Ok(_) => lock(&sent_about_polls).extend(event.about),
            Err(error) => {
                let what = event.what;
                let _ = tx.send(Update::Notice(format!("Could not send {what}: {error}")));
            }
        }
    }
}

/// The conversation followed, for writing something new into it that was
/// written `into` that conversation. Refused when that is not the one followed: a message
/// written in a thread that then could not be opened must not go into
/// the room's own conversation, which is followed in its place, nor a
/// file picked in one room into another opened meanwhile. The refusal
/// names `what` was not sent, which does not come back as a message's
/// text does ([`Update::NotSent`]).
fn written_into<'a>(
    open: &'a Option<OpenRoom>,
    into: &Conversation<String>,
    what: impl FnOnce() -> String,
) -> Result<&'a Arc<Timeline>> {
    open.as_ref()
        .filter(|current| writes_into(&current.room_id, &current.thread, into))
        .map(|current| &current.timeline)
        .ok_or_else(|| anyhow!("Not sent: {}: that conversation is no longer open.", what()))
}

/// A file that was not sent, as a refusal names it: its name, and the
/// caption written for it.
fn unsent_file(path: &str, caption: Option<&str>) -> String {
    let name = Path::new(path).file_name().map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    match caption {
        Some(caption) => format!("{name} with the caption \"{caption}\""),
        None => name,
    }
}

/// A poll that was not sent, as a refusal names it: its question and
/// answers, for writing it again.
fn unsent_poll(question: &str, answers: &[String]) -> String {
    format!("the poll \"{question}\" ({})", answers.join(", "))
}

/// Whether what was written `into` a conversation goes into the one
/// followed (`open_room`, `open_thread`).
fn writes_into(open_room: &str, open_thread: &Option<String>, into: &Conversation<String>) -> bool {
    open_room == into.room && *open_thread == into.thread
}

/// Whether opening `room_id` leaves things as they are, since it is the
/// room followed (`followed`, now in `state`). Not where it is an
/// invitation again (one was removed from the room, then invited back
/// while it stayed open): opening it is what accepts it
/// (`ClientState::open` asked first).
fn follows_already(followed: &str, room_id: &str, state: RoomState) -> bool {
    followed == room_id && state != RoomState::Invited
}

/// Why a message that was refused since its conversation is no longer
/// open was not sent ([`Update::NotSent`]).
pub const NO_LONGER_OPEN: &str = "Not sent: that conversation is no longer open.";

/// The timeline followed and its conversation, which a message written
/// into it goes back to when it is not sent.
fn followed(open: &Option<OpenRoom>) -> Result<(&Arc<Timeline>, Conversation<String>)> {
    let current = open.as_ref().ok_or_else(|| anyhow!("no room is open"))?;
    let into = Conversation::new(current.room_id.clone(), current.thread.clone());
    Ok((&current.timeline, into))
}

/// A message's `text` (a reply's, an edit's) that the send queue did not
/// take: back to the conversation it was written `into`, as it was typed,
/// with the `error` said ([`Update::NotSent`]). Else it would be gone:
/// the front end emptied the box as it sent it.
fn give_back(
    tx: &mpsc::UnboundedSender<Update<String>>,
    into: Conversation<String>,
    text: &str,
    emote: bool,
    mentions: Vec<Member>,
    error: &anyhow::Error,
) {
    let _ = tx.send(Update::NotSent {
        into,
        text: crate::composed::as_typed(text, emote),
        mentions,
        why: format!("Not sent: {error:#}."),
    });
}

fn timeline_of(open: &Option<OpenRoom>) -> Result<&Arc<Timeline>> {
    open.as_ref()
        .map(|current| &current.timeline)
        .ok_or_else(|| anyhow!("no room is open"))
}

/// `event_id`, where it is a message of the conversation followed; else
/// why `not_done`. A command about a message by its id alone (a pin, a
/// vote, a poll's end) goes into the room it is sent in whatever that id
/// is, as the SDK does not check it, and the message pressed may be of a
/// room that is no longer followed (another opened by itself meanwhile:
/// shown, gone to, a notification).
async fn followed_message(
    timeline: &Timeline,
    event_id: &str,
    not_done: &str,
) -> Result<OwnedEventId> {
    let id = EventId::parse(event_id)?;
    if timeline.item_by_event_id(&id).await.is_none() {
        bail!("{not_done}: that message is not in the conversation open now.");
    }
    Ok(id)
}

fn item_id(event_id: &str) -> Result<TimelineEventItemId> {
    Ok(TimelineEventItemId::EventId(EventId::parse(event_id)?))
}

/// Build a poll in the unstable MSC3381 format (what Element sends and the
/// SDK timeline aggregates).
pub fn build_poll_start(
    question: &str,
    answers: &[String],
    multiple: bool,
    hidden: bool,
) -> Result<NewUnstablePollStartEventContent> {
    let question = question.trim();
    if question.is_empty() {
        bail!("a poll needs a question");
    }
    let texts: Vec<&str> = answers
        .iter()
        .map(|answer| answer.trim())
        .filter(|answer| !answer.is_empty())
        .collect();
    if texts.len() < 2 {
        bail!("a poll needs at least two answers");
    }
    if texts.len() > crate::message::MAX_POLL_ANSWERS {
        bail!(
            "a poll cannot have more than {} answers",
            crate::message::MAX_POLL_ANSWERS
        );
    }

    let poll_answers: Vec<UnstablePollAnswer> = texts
        .iter()
        .enumerate()
        .map(|(index, text)| UnstablePollAnswer::new(format!("answer-{}", index + 1), *text))
        .collect();
    let poll_answers = UnstablePollAnswers::try_from(poll_answers)
        .map_err(|error| anyhow!("invalid poll answers: {error}"))?;

    let mut block = UnstablePollStartContentBlock::new(question, poll_answers);
    block.kind = if hidden {
        PollKind::Undisclosed
    } else {
        PollKind::Disclosed
    };
    block.max_selections = UInt::from(if multiple { texts.len() as u32 } else { 1 });

    // Plain-text fallback for clients that cannot show polls.
    let mut fallback = question.to_owned();
    for (index, text) in texts.iter().enumerate() {
        fallback.push_str(&format!("\n{}. {}", index + 1, text));
    }
    Ok(NewUnstablePollStartEventContent::plain_text(
        fallback, block,
    ))
}

/// What [`Command::OpenThread`] is given to show the pinned messages
/// instead of a thread.
pub const PINNED_VIEW: &str = "pinned";

/// What of a room the conversation view shows.
enum View {
    Live,
    Thread(OwnedEventId),
    Pinned,
}

/// Start following the conversation of a room, or one thread in it.
async fn open_timeline(
    room: Room,
    view: View,
    own_user_id: Option<&UserId>,
    tx: &mpsc::UnboundedSender<Update<String>>,
    paused: tokio::sync::watch::Receiver<bool>,
) -> Result<OpenRoom> {
    let focus = match &view {
        View::Thread(root) => TimelineFocus::Thread {
            thread_id: root.clone(),
        },
        View::Pinned => TimelineFocus::PinnedEvents,
        View::Live => TimelineFocus::Live {
            hide_threaded_events: true,
        },
    };
    let timeline = Arc::new(
        room.timeline_builder()
            .with_focus(focus)
            .track_read_marker_and_receipts(TimelineReadReceiptTracking::MessageLikeEvents)
            // Also keep poll starts in the standard format, which
            // the SDK would otherwise drop (see `stable_polls`).
            .event_filter(|event, rules| {
                default_event_filter(event, rules) || is_standard_poll_start(event)
            })
            .build()
            .await?,
    );
    let thread = match view {
        View::Thread(root) => Some(root.to_string()),
        View::Pinned => Some(PINNED_VIEW.to_owned()),
        View::Live => None,
    };
    let (nudge, nudges) = mpsc::unbounded_channel();
    let task = tokio::spawn(timeline_loop(
        room.clone(),
        thread.clone(),
        Arc::clone(&timeline),
        own_user_id.map(ToOwned::to_owned),
        tx.clone(),
        nudges,
        paused,
    ));
    Ok(OpenRoom {
        room_id: room.room_id().to_string(),
        thread,
        room,
        timeline,
        task: EndsWith(task),
        nudge,
    })
}

/// Follow one room's timeline and send a fresh snapshot on every change.
async fn timeline_loop(
    room: Room,
    thread: Option<String>,
    timeline: Arc<Timeline>,
    own_user_id: Option<OwnedUserId>,
    tx: mpsc::UnboundedSender<Update<String>>,
    mut nudges: mpsc::UnboundedReceiver<Nudge>,
    mut paused: tokio::sync::watch::Receiver<bool>,
) {
    let room_id = room.room_id().to_string();
    let mut watch = RoomWatch::new(match thread.as_deref() {
        None => crate::room_watch::Shown::Room,
        Some(PINNED_VIEW) => crate::room_watch::Shown::Pinned,
        Some(_) => crate::room_watch::Shown::Thread,
    });
    let (poll_loaded_tx, mut poll_loaded) = mpsc::unbounded_channel::<PollLoaded>();
    let (receipt_failed_tx, mut receipt_failed) = mpsc::unbounded_channel::<bool>();
    // How many receipts in a row did not go out.
    let receipt_tries = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (mut items, stream) = timeline.subscribe().await;
    let mut stream = Box::pin(stream);
    let mut names = Names::new();
    // Who was not found among the members, not looked for again until
    // they are loaded.
    let mut missed = HashSet::new();
    let downloads = Arc::new(tokio::sync::Semaphore::new(3));
    // Closed when this loop ends: what waits to try something again for
    // the room (a picture) then gives up.
    let (following, _followed) = mpsc::channel::<()>(1);
    let (members_loaded_tx, mut members_loaded) = mpsc::unbounded_channel::<()>();

    // Load the member list so senders and poll voters show their display
    // names (rooms are lazy-loaded), and fill the screen on first open.
    {
        let timeline = Arc::clone(&timeline);
        // The pinned messages are all there are.
        let short = items.len() < 30 && pages(thread.as_deref());
        let room = room.clone();
        let room_id = room_id.clone();
        let tx = tx.clone();
        let (paused, following) = (paused.clone(), following.clone());
        // The members go into the store: not while paused.
        spawn_resumed(paused.clone(), async move {
            timeline.fetch_members().await;
            if let Ok(joined) = room.members_no_sync(RoomMemberships::JOIN).await {
                let members = joined
                    .iter()
                    .map(|member| Member {
                        user_id: member.user_id().to_string(),
                        name: convert::as_a_name(member.name()),
                    })
                    .collect();
                let _ = tx.send(Update::Members {
                    room: room_id,
                    members,
                });
            }
            let _ = members_loaded_tx.send(());
            if short {
                fill(&timeline, paused, following).await;
            }
        });
    }

    let (_typing_guard, mut typing) = room.subscribe_to_typing_notifications();

    // Whether what is shown may have changed since it was last published
    // (not after a typing notice that named nobody new).
    let mut changed = true;
    loop {
        // Paused: the store stays alone, and what came meanwhile is shown
        // when it goes on.
        if !resumed(&mut paused).await {
            break;
        }
        if std::mem::replace(&mut changed, true) {
            while let Ok(with_threads) = receipt_failed.try_recv() {
                receipt_did_not_go(&mut watch, with_threads);
            }
            let (seen, pictures) = seen_in(&items, &watch);
            let todo = watch.see(seen);
            for poll in todo.load_polls {
                tokio::spawn(load_poll_events(
                    room.clone(),
                    poll,
                    poll_loaded_tx.clone(),
                    paused.clone(),
                ));
            }

            publish_timeline(
                &room,
                &room_id,
                thread.as_deref(),
                &items,
                own_user_id.as_deref(),
                &mut names,
                &mut missed,
                watch.polls(),
                &tx,
            )
            .await;

            for event_id in todo.fetch_pictures {
                if let Some(source) = pictures.get(&event_id) {
                    tokio::spawn(fetch_preview(
                        room.client(),
                        source.clone(),
                        event_id,
                        Arc::clone(&downloads),
                        tx.clone(),
                        paused.clone(),
                        following.clone(),
                    ));
                }
            }
            // The quoted messages of replies to older ones, one after the
            // other beside the loop; the timeline shows each as it comes.
            let quoted: Vec<OwnedEventId> = todo
                .fetch_quoted
                .into_iter()
                .filter_map(|id| OwnedEventId::try_from(id).ok())
                .collect();
            if !quoted.is_empty() {
                let (timeline, mut paused) = (Arc::clone(&timeline), paused.clone());
                tokio::spawn(async move {
                    for reply in quoted {
                        // Not into the store while paused.
                        if !resumed(&mut paused).await {
                            return;
                        }
                        if let Err(error) = timeline.fetch_details_for_event(&reply).await {
                            tracing::debug!("the message {reply} replies to: {error}");
                        }
                    }
                });
            }
            // Receipts go out beside the loop: a slow or rate-limiting server
            // must not hold up showing what arrives. One that did not go out
            // is said to the loop after a wait that grows with each failure
            // in a row, and the loop then comes round and sends it again: a
            // room in which nothing else happens would stay unread.
            let newest = todo
                .read_with_threads
                .and_then(|id| OwnedEventId::try_from(id).ok());
            // Asked of every snapshot of the room: only where it is set.
            let clear_flag = todo.clear_unread_flag && room.is_marked_unread();
            if todo.mark_read || newest.is_some() || clear_flag {
                let (timeline, room, failed, tries) = (
                    Arc::clone(&timeline),
                    room.clone(),
                    receipt_failed_tx.clone(),
                    Arc::clone(&receipt_tries),
                );
                let mark_read = todo.mark_read;
                let receipts = mark_read || newest.is_some();
                tokio::spawn(async move {
                    let read = !mark_read || timeline.mark_as_read(ReceiptType::Read).await.is_ok();
                    let with_threads = match newest {
                        Some(newest) => room
                            .send_single_receipt(
                                ReceiptType::Read,
                                ReceiptThread::Unthreaded,
                                newest,
                            )
                            .await
                            .is_ok(),
                        None => true,
                    };
                    if clear_flag && room.is_marked_unread() {
                        let _ = room.set_unread_flag(false).await;
                    }
                    let Some(wait) = receipts_tried(&tries, receipts, read && with_threads) else {
                        return;
                    };
                    tokio::time::sleep(wait).await;
                    if !read {
                        let _ = failed.send(false);
                    }
                    if !with_threads {
                        let _ = failed.send(true);
                    }
                });
            }
        }

        tokio::select! {
            diffs = stream.next() => {
                let Some(diffs) = diffs else { break };
                for diff in diffs {
                    apply(diff, &mut items);
                }
            }
            Some((poll_id, events)) = poll_loaded.recv() => {
                tracing::info!(poll_id, related_events = events.len(), "poll answers read");
                // It changed while it was read: once more.
                if watch.poll_loaded(&poll_id, &events) {
                    tokio::spawn(load_poll_events(
                        room.clone(),
                        poll_id,
                        poll_loaded_tx.clone(),
                        paused.clone(),
                    ));
                }
            }
            Ok(users) = typing.recv() => {
                // Only a name learned changes what else is shown.
                changed = resumed(&mut paused).await
                    && learn_names(
                        &room,
                        users.iter().map(ToString::to_string),
                        &mut names,
                        &mut missed,
                    )
                    .await;
                let names = users
                    .iter()
                    .map(|user| convert::name_for(user.as_str(), &names))
                    .collect();
                let _ = tx.send(Update::Typing { room: room_id.clone(), names });
            }
            // The member list is in: names not found before may be now.
            Some(()) = members_loaded.recv() => missed.clear(),
            // A receipt did not go out, and its wait is over: once more.
            Some(with_threads) = receipt_failed.recv() => {
                receipt_did_not_go(&mut watch, with_threads);
            }
            Some(nudge) = nudges.recv() => match nudge {
                Nudge::PollChanged(poll_id) if watch.poll_changed(&poll_id) => {
                    tokio::spawn(load_poll_events(
                        room.clone(),
                        poll_id,
                        poll_loaded_tx.clone(),
                        paused.clone(),
                    ));
                }
                // The loop goes round and publishes again.
                Nudge::PollChanged(_) | Nudge::Republish => {}
            },
        }
    }
}

/// Where a picture is fetched from to be shown.
#[derive(Clone, Debug)]
struct PictureSource {
    /// The small version its sender put along, where that shows it as
    /// well ([`preview::small_version_will_do`]), and its size.
    small: Option<(MediaSource, Option<u64>)>,
    /// The picture, and its size; what its sender said of both.
    full: MediaSource,
    full_size: Option<u64>,
}

impl PictureSource {
    fn of(full: MediaSource, info: Option<&ImageInfo>) -> Self {
        let size = |size: Option<UInt>| size.map(u64::from);
        let pixels = |width: Option<UInt>, height: Option<UInt>| {
            Some((
                u32::try_from(u64::from(width?)).ok()?,
                u32::try_from(u64::from(height?)).ok()?,
            ))
        };
        let small = info.and_then(|info| {
            let (source, small) = (
                info.thumbnail_source.as_ref()?,
                info.thumbnail_info.as_ref()?,
            );
            preview::small_version_will_do(
                pixels(info.width, info.height)?,
                pixels(small.width, small.height)?,
            )
            .then(|| (source.clone(), size(small.size)))
        });
        Self {
            small,
            full,
            full_size: info.and_then(|info| size(info.size)),
        }
    }

    /// The size of what is fetched first (as its sender said).
    fn size(&self) -> Option<u64> {
        match &self.small {
            Some((_, size)) => *size,
            None => self.full_size,
        }
    }
}

/// Read what [`RoomWatch`] decides on out of the SDK's timeline items,
/// and where each picture is to be fetched from.
fn seen_in(
    items: &Vector<Arc<TimelineItem>>,
    watch: &RoomWatch,
) -> (Seen, HashMap<String, PictureSource>) {
    let mut seen = Seen {
        now: MilliSecondsSinceUnixEpoch::now().get().into(),
        ..Seen::default()
    };
    let mut pictures = HashMap::new();
    for event in items.iter().filter_map(|item| item.as_event()) {
        let event_id = event.event_id().map(ToString::to_string);
        if let Some(id) = &event_id {
            seen.newest = Some(id.clone());
            seen.times.push(event.timestamp().get().into());
        }
        // The newest reply of a thread that starts here.
        if let TimelineItemContent::MsgLike(content) = event.content()
            && let Some(summary) = &content.thread_summary
            && let TimelineDetails::Ready(reply) = &summary.latest_event
            && let TimelineEventItemId::EventId(id) = &reply.identifier
        {
            seen.replies
                .push((reply.timestamp.get().into(), id.to_string()));
        }
        let Some(id) = event_id else {
            continue;
        };
        // A reply to a message older than what is loaded.
        if let TimelineItemContent::MsgLike(content) = event.content()
            && let Some(details) = &content.in_reply_to
            && matches!(details.event, TimelineDetails::Unavailable)
        {
            seen.replies_without_quoted.push(id.clone());
        }
        match event.content() {
            // A poll the SDK tallies itself (the older format).
            TimelineItemContent::MsgLike(content) => match &content.kind {
                MsgLikeKind::Poll(state) => seen.sdk_polls.push((
                    id,
                    convert::poll_mark(state),
                    convert::own_tally_for(event.sender().as_str(), state),
                )),
                MsgLikeKind::Message(message) => {
                    if let MessageType::Image(content) = message.msgtype() {
                        let picture =
                            PictureSource::of(content.source.clone(), content.info.as_deref());
                        seen.pictures.push((id.clone(), picture.size()));
                        pictures.insert(id, picture);
                    }
                }
                // A sticker is a picture too, and is laid out as one.
                MsgLikeKind::Sticker(sticker) => {
                    let content = sticker.content();
                    let picture = PictureSource::of(
                        MediaSource::from(content.source.clone()),
                        Some(&content.info),
                    );
                    seen.pictures.push((id.clone(), picture.size()));
                    pictures.insert(id, picture);
                }
                // A standard-format poll the SDK knows but does not show.
                MsgLikeKind::Other(other) => {
                    let event_type = other.event_type().to_string();
                    if let Some(poll) = standard_poll_start(event, &event_type, &id, watch) {
                        seen.new_standard_polls.push((id, poll));
                    }
                }
                _ => {}
            },
            // One whose content the SDK could not parse at all (IServ's
            // layout).
            TimelineItemContent::FailedToParseMessageLike { event_type, .. } => {
                let event_type = event_type.to_string();
                if let Some(poll) = standard_poll_start(event, &event_type, &id, watch) {
                    seen.new_standard_polls.push((id, poll));
                }
            }
            _ => {}
        }
    }
    (seen, pictures)
}

/// The poll an event starts, in one of the standard formats, if it is one
/// not followed yet.
fn standard_poll_start(
    event: &EventTimelineItem,
    event_type: &str,
    id: &str,
    watch: &RoomWatch,
) -> Option<StablePoll> {
    if !stable_polls::START_TYPES.contains(&event_type) || watch.tracks(id) {
        return None;
    }
    let content = event
        .original_json()
        .and_then(|raw| serde_json::from_str::<Value>(raw.json().get()).ok())
        .map(|mut value| value["content"].take())?;
    stable_polls::parse_start(event.sender().as_str(), &content)
}

fn is_standard_poll_start(event: &AnySyncTimelineEvent) -> bool {
    match event {
        AnySyncTimelineEvent::MessageLike(message) => {
            message.original_content().is_some()
                && stable_polls::START_TYPES.contains(&message.event_type().to_string().as_str())
        }
        AnySyncTimelineEvent::State(_) => false,
    }
}

/// Read every event that refers to a poll (its responses and end) from the
/// server and hand them to the timeline task as raw JSON. A reading that
/// failed on the way (no network, a server that says to wait) is no
/// reading: it is made again after a pause, and again, until one went
/// through or the room is no longer followed.
/// [`RoomWatch`] sees to it that one poll has one of these at a time.
async fn load_poll_events(
    room: Room,
    poll_id: String,
    done: mpsc::UnboundedSender<PollLoaded>,
    mut paused: tokio::sync::watch::Receiver<bool>,
) {
    let Ok(event_id) = EventId::parse(&poll_id) else {
        return;
    };
    let mut tries = 0;
    loop {
        // Reading decrypts, which is the store's work: not while paused.
        if !resumed(&mut paused).await {
            return;
        }
        if let Some(events) = read_poll_events(&room, &event_id).await {
            let _ = done.send((poll_id, events));
            return;
        }
        tokio::select! {
            () = tokio::time::sleep(retry_after(tries)) => {}
            () = done.closed() => return,
        }
        tries += 1;
    }
}

/// Whether a command waits for [`Command::Resume`] in the backend's loop:
/// every one that comes while paused but the pause's own. The stores are
/// closed then, and a room opened from a notification's tap comes before
/// the app is told it is in front again: opened at once, it would read a
/// closed store ("the store is closed") and show nothing.
fn holds(paused: bool, command: &Command<String>) -> bool {
    paused && !matches!(command, Command::Pause(_) | Command::Resume)
}

/// Wait while the app is paused ([`Command::Pause`]); false when the
/// account is gone, and nobody will say that it goes on.
async fn resumed(paused: &mut tokio::sync::watch::Receiver<bool>) -> bool {
    paused.wait_for(|paused| !*paused).await.is_ok()
}

/// A turn at what `turns` lets only so many do at once and what goes
/// into the store (a download into its media cache), had while the app
/// is not paused; none when the account is gone. Whether the app is
/// paused is looked at with the turn in hand: one who waited for a turn
/// may get it long after the app was paused, and one who looked first
/// would then go on. A turn that came while paused is given back for
/// the wait, so that it is not kept from who may go on by then.
async fn permit_while_running<'a>(
    turns: &'a tokio::sync::Semaphore,
    paused: &mut tokio::sync::watch::Receiver<bool>,
) -> Option<tokio::sync::SemaphorePermit<'a>> {
    loop {
        let permit = turns.acquire().await.ok()?;
        if !*paused.borrow_and_update() {
            return Some(permit);
        }
        drop(permit);
        if !resumed(paused).await {
            return None;
        }
    }
}

/// Do `work` unless the app is paused before it is done (then it is
/// dropped, and none is the answer). The account gone, it is done.
async fn unless_paused<T>(
    paused: &mut tokio::sync::watch::Receiver<bool>,
    work: impl Future<Output = T>,
) -> Option<T> {
    let pausing = async {
        if paused.wait_for(|paused| *paused).await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    tokio::select! {
        done = work => Some(done),
        () = pausing => None,
    }
}

/// Do `work`, which goes into the store, in a task of its own once the
/// app is not paused ([`resumed`]); never, when the account is gone
/// first.
fn spawn_resumed(
    mut paused: tokio::sync::watch::Receiver<bool>,
    work: impl Future<Output = ()> + Send + 'static,
) {
    tokio::spawn(async move {
        if resumed(&mut paused).await {
            work.await;
        }
    });
}

/// A receipt did not go out: the next snapshot asks for it again.
fn receipt_did_not_go(watch: &mut RoomWatch, with_threads: bool) {
    if with_threads {
        watch.read_with_threads_failed();
    } else {
        watch.read_failed();
    }
}

/// Fill the screen of a room that opened with few messages: a page of
/// earlier ones, asked for again after a wait while the server does not
/// answer (a room opened without a connection would stay empty), until
/// the room is no longer followed.
async fn fill(
    timeline: &Timeline,
    mut paused: tokio::sync::watch::Receiver<bool>,
    following: mpsc::Sender<()>,
) {
    let mut tries = 0;
    while let Err(error) = timeline.paginate_backwards(40).await {
        tracing::warn!("earlier messages of a room just opened: {error}");
        tokio::select! {
            () = following.closed() => return,
            () = tokio::time::sleep(retry_after(tries)) => {}
        }
        tries += 1;
        // The page goes into the store: not while paused.
        if !resumed(&mut paused).await {
            return;
        }
    }
}

/// Whether the conversation followed (`thread`, as [`OpenRoom`] has it)
/// has earlier pages to load. The pinned messages have none: the SDK's
/// timeline of them is all there is, and refuses to page back
/// (`NotSupported`), every time it is asked.
fn pages(thread: Option<&str>) -> bool {
    thread != Some(PINNED_VIEW)
}

/// What came of sending receipts, for the count of failures in a row
/// (`tries`): `sent`, whether any was sent; `went`, whether all went
/// out. Returns how long to wait before they are asked for again, where
/// one did not go out. Only what sent a receipt counts: the unread flag
/// alone, cleared on every change of the room, would else start the
/// count anew each time, and a server that keeps refusing would be asked
/// every 5 s.
fn receipts_tried(
    tries: &std::sync::atomic::AtomicUsize,
    sent: bool,
    went: bool,
) -> Option<Duration> {
    use std::sync::atomic::Ordering::Relaxed;
    if !sent {
        return None;
    }
    if went {
        tries.store(0, Relaxed);
        return None;
    }
    Some(retry_after(tries.fetch_add(1, Relaxed)))
}

/// How long to wait before something the server did not answer (a
/// poll's answers, a receipt, a room's first page) is asked once more,
/// after `tries` that failed.
fn retry_after(tries: usize) -> Duration {
    const WAITS: [u64; 4] = [5, 15, 60, 300];
    Duration::from_secs(WAITS[tries.min(WAITS.len() - 1)])
}

/// One reading of a poll's answers; none when it failed on the way.
/// Half an answer is none: counting only what came before the network
/// failed would show a poll with votes missing, and the reading is made
/// again.
async fn read_poll_events(room: &Room, event_id: &EventId) -> Option<Vec<Value>> {
    let mut read = PollPages::default();
    let mut from = None;
    loop {
        let options = RelationsOptions {
            from: from.take(),
            include_relations: IncludeRelations::RelationsOfType(RelationType::Reference),
            // Not the server's own page size, which can be a handful.
            limit: Some(100u32.into()),
            ..Default::default()
        };
        let page = room.relations(event_id.to_owned(), options).await.ok()?;
        // In an encrypted room only what came encrypted counts: a vote
        // in the clear is whoever's the server says it is.
        let encrypted = room.encryption_state().is_encrypted();
        let events = page
            .chunk
            .iter()
            .filter(|event| !encrypted || event.encryption_info().is_some())
            .filter_map(|event| serde_json::from_str::<Value>(event.raw().json().get()).ok());
        match read.take(events, page.next_batch_token) {
            Some(next) => from = Some(next),
            None => break,
        }
    }
    if read.cut_off {
        tracing::warn!(
            poll_id = %event_id,
            "a poll has more answers than are read: it is counted from the first {}",
            read.events.len()
        );
    }
    Some(read.events)
}

/// Every version of a message: as it was sent, then each edit its sender
/// made, oldest first. In an encrypted room an edit that came in the
/// clear does not count, as the timeline does not show it either.
async fn edit_history(room: &Room, event_id: &EventId) -> Result<Vec<crate::model::Version>> {
    let original = room
        .load_or_fetch_event(event_id, None)
        .await
        .context("the message is not there")?;
    let original: Value = serde_json::from_str(original.raw().json().get())?;
    let sender = original["sender"].as_str().unwrap_or_default().to_owned();
    // A reply's versions without the quote in front: the conversation
    // shows none either (IServ's messenger sends one with each edit).
    let reply = original["content"]["m.relates_to"]["m.in_reply_to"].is_object();
    let version = |event: &Value, content: &Value| crate::model::Version {
        ts_ms: event["origin_server_ts"].as_u64().unwrap_or_default(),
        body: convert::own_words(content["body"].as_str().unwrap_or_default(), reply, true)
            .to_owned(),
    };
    let mut versions = vec![version(&original, &original["content"])];
    let encrypted = room.encryption_state().is_encrypted();
    let mut edits = Vec::new();
    let mut from = None;
    for _ in 0..EDIT_PAGES {
        let options = RelationsOptions {
            from: from.take(),
            include_relations: IncludeRelations::RelationsOfType(RelationType::Replacement),
            limit: Some(100u32.into()),
            ..Default::default()
        };
        let page = room.relations(event_id.to_owned(), options).await?;
        edits.extend(
            page.chunk
                .iter()
                .filter(|event| !encrypted || event.encryption_info().is_some())
                .filter_map(|event| serde_json::from_str::<Value>(event.raw().json().get()).ok())
                // Only its sender can change a message.
                .filter(|event| event["sender"] == sender.as_str())
                .map(|event| version(&event, &event["content"]["m.new_content"])),
        );
        match page.next_batch_token {
            Some(next) => from = Some(next),
            None => break,
        }
    }
    edits.sort_by_key(|version| version.ts_ms);
    versions.extend(edits);
    Ok(versions)
}

/// How many pages of a message's edits are read.
const EDIT_PAGES: usize = 10;

/// Change the room's power levels: read as the server has them now (the
/// store has a change sent a moment ago only once the sync brings it
/// back, and the event is sent whole: an older copy would undo that
/// change), changed only where `change` says, and sent back with
/// everything else in them as it was, keys this build does not know too.
async fn change_power_levels(
    room: &Room,
    change: impl FnOnce(&mut serde_json::Map<String, Value>),
) -> Result<()> {
    use matrix_sdk::ruma::api::client::state::get_state_event_for_key;
    let now = room
        .client()
        .send(get_state_event_for_key::v3::Request::new(
            room.room_id().to_owned(),
            StateEventType::RoomPowerLevels,
            String::new(),
        ))
        .await
        .context("could not read the room's permissions")?;
    let mut levels: serde_json::Map<String, Value> =
        serde_json::from_str(now.event_or_content.get())
            .context("the room's permissions could not be read")?;
    change(&mut levels);
    room.send_state_event_raw("m.room.power_levels", "", Value::Object(levels))
        .await?;
    Ok(())
}

/// A person's level set into the room's power levels (as JSON).
fn set_role(levels: &mut serde_json::Map<String, Value>, user: &str, level: i64) {
    let users = levels
        .entry("users")
        .or_insert_with(|| Value::Object(Default::default()));
    if !users.is_object() {
        *users = Value::Object(Default::default());
    }
    if let Value::Object(users) = users {
        users.insert(user.to_owned(), level.into());
    }
}

/// The state events whose level the room settings show a row of their
/// own for: each falls back to `state_default` ("Change other settings")
/// while it has no level of its own.
const OWN_STATE_ROWS: [&str; 11] = [
    "m.room.name",
    "m.room.topic",
    "m.room.avatar",
    "m.room.canonical_alias",
    "m.room.pinned_events",
    "m.room.join_rules",
    "m.room.history_visibility",
    "m.room.encryption",
    "m.room.server_acl",
    "m.room.tombstone",
    "m.room.power_levels",
];

/// The same for events in the timeline: these fall back to
/// `events_default` ("Write messages").
const OWN_MESSAGE_ROWS: [&str; 2] = ["m.reaction", "m.room.redaction"];

/// The level of a permission set into the room's power levels (as
/// JSON). Changing "write messages" (`events_default`) or "other
/// settings" (`state_default`) first gives the rows of their own that
/// went by it their level as it is, so that only what the row says
/// changes.
fn set_permission(
    levels: &mut serde_json::Map<String, Value>,
    permission: crate::room_settings::Permission,
    level: i64,
) {
    use crate::room_settings::Permission as P;
    fn object<'a>(
        levels: &'a mut serde_json::Map<String, Value>,
        key: &str,
    ) -> &'a mut serde_json::Map<String, Value> {
        let value = levels
            .entry(key)
            .or_insert_with(|| Value::Object(Default::default()));
        if !value.is_object() {
            *value = Value::Object(Default::default());
        }
        match value {
            Value::Object(map) => map,
            _ => unreachable!("made an object above"),
        }
    }
    let event = |levels: &mut serde_json::Map<String, Value>, kind: &str| {
        object(levels, "events").insert(kind.to_owned(), level.into());
    };
    let key = match permission {
        P::UsersDefault => "users_default",
        P::Send => "events_default",
        P::Invite => "invite",
        P::Kick => "kick",
        P::Ban => "ban",
        P::Redact => "redact",
        P::OtherSettings => "state_default",
        P::NotifyEveryone => {
            object(levels, "notifications").insert("room".to_owned(), level.into());
            return;
        }
        P::React => return event(levels, "m.reaction"),
        P::DeleteOwn => return event(levels, "m.room.redaction"),
        P::Name => return event(levels, "m.room.name"),
        P::Topic => return event(levels, "m.room.topic"),
        P::Avatar => return event(levels, "m.room.avatar"),
        P::Address => return event(levels, "m.room.canonical_alias"),
        P::Pin => return event(levels, "m.room.pinned_events"),
        P::Joining => return event(levels, "m.room.join_rules"),
        P::History => return event(levels, "m.room.history_visibility"),
        P::Encryption => return event(levels, "m.room.encryption"),
        P::Servers => return event(levels, "m.room.server_acl"),
        P::Upgrade => return event(levels, "m.room.tombstone"),
        P::Permissions => return event(levels, "m.room.power_levels"),
    };
    // The spec's defaults where the room's event has none.
    let rows: &[&str] = match permission {
        P::Send => &OWN_MESSAGE_ROWS,
        P::OtherSettings => &OWN_STATE_ROWS,
        _ => &[],
    };
    if !rows.is_empty() {
        let default = if permission == P::Send { 0 } else { 50 };
        let was = levels.get(key).and_then(json_level).unwrap_or(default);
        let events = object(levels, "events");
        for kind in rows {
            events.entry(*kind).or_insert(was.into());
        }
    }
    levels.insert(key.to_owned(), level.into());
}

/// A level as the event has it: a number, or (in old rooms) a string of
/// one.
fn json_level(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
}

/// The level each permission needs, as the room's power levels say.
fn permission_levels(levels: &RoomPowerLevels) -> Vec<crate::room_settings::Level> {
    use crate::room_settings::{Level, Permission as P};
    use matrix_sdk::ruma::events::MessageLikeEventType;
    let state = |kind: StateEventType| levels.for_state(kind);
    P::ALL
        .into_iter()
        .map(|permission| {
            let level = match permission {
                P::UsersDefault => levels.users_default,
                P::Send => levels.events_default,
                P::React => levels.for_message(MessageLikeEventType::Reaction),
                P::DeleteOwn => levels.for_message(MessageLikeEventType::RoomRedaction),
                P::NotifyEveryone => levels.notifications.room,
                P::Invite => levels.invite,
                P::Kick => levels.kick,
                P::Ban => levels.ban,
                P::Redact => levels.redact,
                P::OtherSettings => levels.state_default,
                P::Name => state(StateEventType::RoomName),
                P::Topic => state(StateEventType::RoomTopic),
                P::Avatar => state(StateEventType::RoomAvatar),
                P::Address => state(StateEventType::RoomCanonicalAlias),
                P::Pin => state(StateEventType::RoomPinnedEvents),
                P::Joining => state(StateEventType::RoomJoinRules),
                P::History => state(StateEventType::RoomHistoryVisibility),
                P::Encryption => state(StateEventType::RoomEncryption),
                P::Servers => state(StateEventType::RoomServerAcl),
                P::Upgrade => state(StateEventType::RoomTombstone),
                P::Permissions => state(StateEventType::RoomPowerLevels),
            };
            Level {
                permission,
                level: level.into(),
            }
        })
        .collect()
}

/// A member's level as a number; a creator's is above any.
fn level_of(levels: &RoomPowerLevels, user: &UserId) -> i64 {
    match levels.for_user(user) {
        UserPowerLevel::Infinite => crate::room_settings::CREATOR,
        UserPowerLevel::Int(level) => level.into(),
        _ => 0,
    }
}

/// How many pages of a poll's answers are read.
const POLL_PAGES: usize = 40;

/// A poll's answers as they are read from the server, page by page.
#[derive(Default)]
struct PollPages {
    events: Vec<Value>,
    pages: usize,
    /// There were more pages than are read.
    cut_off: bool,
}

impl PollPages {
    /// A page was read: its events, and where the next one begins if
    /// there is one. Returns where to read on; none when that was the
    /// last page, or it is enough ([`POLL_PAGES`]). What was read by
    /// then is the reading: calling it a failure had a poll with
    /// thousands of answers read again for ever, and shown with no votes
    /// at all.
    fn take(
        &mut self,
        events: impl Iterator<Item = Value>,
        next: Option<String>,
    ) -> Option<String> {
        self.events.extend(events);
        self.pages += 1;
        self.cut_off = next.is_some() && self.pages >= POLL_PAGES;
        next.filter(|_| !self.cut_off)
    }
}

/// A poll's answers as read from the server, all of them.
type PollLoaded = (String, Vec<Value>);

/// What came of asking for a picture once.
enum Fetched {
    Preview(crate::model::Preview),
    /// Nothing to show, and asking again would bring nothing else: it
    /// is too large, no picture, or gone from the server.
    Nothing,
    /// It could not be fetched (no network, a server that says to
    /// wait, one that took too long).
    Failed,
}

/// Fetch a picture of the conversation and send it made small. One that
/// could not be fetched is asked for again after a pause
/// ([`picture_retry_after`]), until it came, it was tried often enough
/// or the room is no longer followed (`following` is closed then): a
/// picture that failed once while the network was away stayed empty
/// until the room was opened again.
async fn fetch_preview(
    client: Client,
    source: PictureSource,
    event_id: String,
    downloads: Arc<tokio::sync::Semaphore>,
    tx: mpsc::UnboundedSender<Update<String>>,
    mut paused: tokio::sync::watch::Receiver<bool>,
    following: mpsc::Sender<()>,
) {
    let mut tries = 0;
    loop {
        let fetched = {
            // Held while fetching only, not while waiting to try again.
            let Some(_permit) = permit_while_running(&downloads, &mut paused).await else {
                return;
            };
            // Paused while it comes: given up, and asked for again once
            // the app is back (it would go into the media cache).
            match unless_paused(&mut paused, fetch_preview_once(&client, &source)).await {
                Some(fetched) => fetched,
                None => continue,
            }
        };
        match fetched {
            Fetched::Preview(preview) => {
                let _ = tx.send(Update::Preview { event_id, preview });
                return;
            }
            Fetched::Nothing => return,
            Fetched::Failed => {}
        }
        tries += 1;
        let Some(pause) = picture_retry_after(tries) else {
            return;
        };
        tokio::select! {
            () = tokio::time::sleep(pause) => {}
            () = following.closed() => return,
        }
    }
}

/// How often a picture is asked for before it stays empty: one that is
/// gone for good, on a server that does not say so, is not asked for
/// for ever.
const PICTURE_TRIES: usize = 4;

/// How long to wait before a picture is asked for once more, after
/// `tries` times that failed; none when that was often enough.
fn picture_retry_after(tries: usize) -> Option<Duration> {
    (1..PICTURE_TRIES)
        .contains(&tries)
        .then(|| retry_after(tries - 1))
}

/// Ask for a picture once: its small version first, the picture itself
/// where that does not show.
async fn fetch_preview_once(client: &Client, source: &PictureSource) -> Fetched {
    use matrix_sdk::ruma::api::error::ErrorKind;
    let full_too_big = source
        .full_size
        .is_some_and(|size| size > crate::room_watch::MAX_PREVIEW_BYTES);
    let sources = (source.small.iter().map(|(small, _)| small))
        .chain((!full_too_big).then_some(&source.full));
    let mut failed = false;
    for source in sources {
        let request = MediaRequestParameters {
            source: source.clone(),
            format: MediaFormat::File,
        };
        let media = client.media();
        let fetch = media.get_media_content(&request, true);
        let bytes = match tokio::time::timeout(PREVIEW_TIMEOUT, fetch).await {
            Ok(Ok(bytes)) => bytes,
            // The server says it has no such file: it will not later.
            Ok(Err(error))
                if matches!(error.client_api_error_kind(), Some(ErrorKind::NotFound)) =>
            {
                continue;
            }
            Ok(Err(_)) | Err(_) => {
                failed = true;
                continue;
            }
        };
        // What the message said of its size was the sender's word.
        if bytes.len() as u64 > crate::room_watch::MAX_PREVIEW_BYTES {
            continue;
        }
        // Decoding and scaling is CPU work; keep it off the async threads.
        let scaled = tokio::task::spawn_blocking(move || preview::make_preview(&bytes)).await;
        if let Ok(Some(preview)) = scaled {
            return Fetched::Preview(preview);
        }
    }
    if failed {
        Fetched::Failed
    } else {
        Fetched::Nothing
    }
}

fn apply(diff: VectorDiff<Arc<TimelineItem>>, items: &mut Vector<Arc<TimelineItem>>) {
    diff.apply(items);
}

/// Look up the display names of `people` not known yet, in the local
/// member store (never the network); whether one was learned. Someone not
/// found goes into `missed`, and is looked for again once that is cleared
/// (when the members are loaded: they load lazily). On some servers
/// (IServ) user ids are random, so without this a reader shows as a long
/// run of letters.
async fn learn_names(
    room: &Room,
    people: impl Iterator<Item = String>,
    names: &mut Names,
    missed: &mut HashSet<String>,
) -> bool {
    let unknown: HashSet<String> = people
        .filter(|id| !names.contains_key(id) && !missed.contains(id))
        .collect();
    let mut learned = false;
    for id in unknown {
        if let Ok(user_id) = UserId::parse(&id)
            && let Ok(Some(member)) = room.get_member_no_sync(&user_id).await
            && let Some(name) = member.display_name()
        {
            let name = convert::shown_name(name, &id, member.name_ambiguous());
            names.insert(id, name);
            learned = true;
        } else {
            missed.insert(id);
        }
    }
    learned
}

#[allow(clippy::too_many_arguments)]
async fn publish_timeline(
    room: &Room,
    room_id: &str,
    thread: Option<&str>,
    items: &Vector<Arc<TimelineItem>>,
    own_user_id: Option<&UserId>,
    names: &mut Names,
    missed: &mut HashSet<String>,
    stable_polls: &StablePolls,
    tx: &mpsc::UnboundedSender<Update<String>>,
) {
    // Poll voters and readers may never have written a message.
    let people = items
        .iter()
        .flat_map(|item| convert::people_shown(item))
        .chain(
            stable_polls
                .values()
                .flat_map(|poll| poll.voter_ids())
                .map(ToOwned::to_owned),
        );
    learn_names(room, people, names, missed).await;

    // Where we moderate, other people's messages can be deleted too;
    // where our level allows changing the pinned messages, any can be
    // pinned.
    let (moderator, pins) = match (own_user_id, room.power_levels().await) {
        (Some(own), Ok(levels)) => (
            levels.user_can_redact_event_of_other(own),
            levels.user_can_send_state(own, StateEventType::RoomPinnedEvents),
        ),
        _ => (false, false),
    };
    let pinned: Vec<String> = room
        .pinned_event_ids()
        .unwrap_or_default()
        .iter()
        .map(ToString::to_string)
        .collect();
    let converted = convert::with_quotes(convert::without_repeats(
        items
            .iter()
            .filter_map(|item| convert::convert(item, own_user_id, names, stable_polls))
            .map(|mut item| {
                item.can_delete |= moderator && !item.event_id.is_empty();
                item.can_pin = pins && !item.event_id.is_empty();
                item.pinned = !item.event_id.is_empty() && pinned.contains(&item.event_id);
                item
            })
            .collect(),
    ));
    let _ = tx.send(match thread {
        Some(root) => Update::Thread {
            room: room_id.to_owned(),
            root: root.to_owned(),
            items: converted,
        },
        None => Update::Timeline {
            room: room_id.to_owned(),
            items: converted,
        },
    });
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    #[test]
    fn while_paused_a_command_waits_for_the_resume_but_the_pause_s_own_do_not() {
        use super::{Command, holds};
        let open = Command::<String>::Open("!a:x".into());
        // A room opened from a notification's tap before the app is in front.
        assert!(holds(true, &open));
        assert!(holds(true, &Command::Close));
        assert!(!holds(true, &Command::Resume));
        assert!(!holds(true, &Command::Pause(1)));
        assert!(!holds(false, &open));
    }

    #[test]
    fn a_picture_that_failed_is_asked_again_some_times_and_then_no_more() {
        use std::time::Duration;
        let waits: Vec<_> = (1..=super::PICTURE_TRIES + 1)
            .map(super::picture_retry_after)
            .collect();
        let secs = |secs| Some(Duration::from_secs(secs));
        assert_eq!(waits, [secs(5), secs(15), secs(60), None, None]);
    }

    #[test]
    fn the_room_list_is_sent_at_first_and_then_only_when_it_changed() {
        use crate::model::RoomEntry;
        let room = |unread| RoomEntry::<String> {
            id: "!a:x".into(),
            unread,
            ..RoomEntry::default()
        };
        let mut told = None;
        // The first, also when there is no room.
        assert_eq!(super::news_of(&mut told, vec![]), Some(vec![]));
        assert_eq!(
            super::news_of(&mut told, Vec::<RoomEntry<String>>::new()),
            None
        );
        assert_eq!(
            super::news_of(&mut told, vec![room(0)]),
            Some(vec![room(0)])
        );
        assert_eq!(super::news_of(&mut told, vec![room(0)]), None);
        assert_eq!(
            super::news_of(&mut told, vec![room(1)]),
            Some(vec![room(1)])
        );
        assert_eq!(super::news_of(&mut told, vec![room(1)]), None);
        assert_eq!(
            super::news_of(&mut told, vec![room(0)]),
            Some(vec![room(0)])
        );
        assert_eq!(super::news_of(&mut told, vec![]), Some(vec![]));
    }

    #[test]
    fn a_long_topic_is_cut_for_the_room_list() {
        assert_eq!(super::listed_topic("Lunch\nat noon"), "Lunch\nat noon");
        let cut = super::listed_topic(&"ä".repeat(50_000));
        assert_eq!(cut.chars().count(), super::LISTED_TOPIC_CHARS + 1);
        assert!(cut.ends_with('…'));
        let exact = "x".repeat(super::LISTED_TOPIC_CHARS);
        assert_eq!(super::listed_topic(&exact), exact);
    }

    #[test]
    fn a_permission_changes_only_its_own_key() {
        use crate::room_settings::Permission;
        let mut levels: serde_json::Map<String, Value> =
            serde_json::from_value(serde_json::json!({
                "users": {"@a:x": 100, "@b:x": 50},
                "kick": 50,
                "events": {"m.room.name": 50},
                "org.example.unknown": true,
            }))
            .unwrap();
        super::set_permission(&mut levels, Permission::Kick, 100);
        super::set_role(&mut levels, "@b:x", 0);
        assert_eq!(
            Value::Object(levels),
            serde_json::json!({
                "users": {"@a:x": 100, "@b:x": 0},
                "kick": 100,
                "events": {"m.room.name": 50},
                "org.example.unknown": true,
            })
        );
    }

    #[test]
    fn other_settings_leave_the_rows_of_their_own_where_they_were() {
        use crate::room_settings::Permission;
        let mut levels: serde_json::Map<String, Value> =
            serde_json::from_value(serde_json::json!({
                "state_default": 50,
                "events": {"m.room.name": 100},
            }))
            .unwrap();
        super::set_permission(&mut levels, Permission::OtherSettings, 0);
        assert_eq!(levels["state_default"], 0);
        let events = &levels["events"];
        // Its own level stays; the others keep the one they went by.
        assert_eq!(events["m.room.name"], 100);
        assert_eq!(events["m.room.join_rules"], 50);
        assert_eq!(events["m.room.topic"], 50);
        assert_eq!(events["m.room.power_levels"], 50);
        assert_eq!(events["m.room.tombstone"], 50);
        assert!(events.get("m.reaction").is_none());
    }

    #[test]
    fn writing_messages_leaves_reactions_where_they_were() {
        use crate::room_settings::Permission;
        let mut levels: serde_json::Map<String, Value> =
            serde_json::from_value(serde_json::json!({"events_default": 0})).unwrap();
        super::set_permission(&mut levels, Permission::Send, 50);
        assert_eq!(levels["events_default"], 50);
        assert_eq!(levels["events"]["m.reaction"], 0);
        assert_eq!(levels["events"]["m.room.redaction"], 0);
        assert!(levels["events"].get("m.room.name").is_none());
        super::set_permission(&mut levels, Permission::NotifyEveryone, 100);
        super::set_permission(&mut levels, Permission::React, 50);
        assert_eq!(levels["notifications"], serde_json::json!({"room": 100}));
        assert_eq!(levels["events"]["m.reaction"], 50);
    }

    use super::{
        BackupStep, EMPTY_LIST_GRACE, EmptyListGate, MessageParts, MessageType, Notify,
        RecoveryState, backup_step, build_poll_start, desktop_opens, holds_encrypted_file, mode_of,
        notify_of, pick_clipboard_image_type, unread_counts,
    };

    #[test]
    fn unread_counts_take_the_larger_and_a_marked_room_counts_one() {
        // A gap the SDK did not see: the server's count.
        assert_eq!(unread_counts((1, 0), (5, 0), false), (5, 0));
        // A mention inside an encrypted message: only the SDK sees it.
        assert_eq!(unread_counts((2, 1), (2, 0), false), (2, 1));
        assert_eq!(unread_counts((0, 0), (0, 0), true), (1, 0));
        assert_eq!(unread_counts((3, 0), (0, 0), true), (3, 0));
        assert_eq!(unread_counts((0, 0), (0, 0), false), (0, 0));
    }

    #[test]
    fn a_notification_setting_reads_back_as_it_was_set() {
        for notify in [Notify::Default, Notify::All, Notify::Mentions, Notify::Mute] {
            assert_eq!(notify_of(mode_of(notify)), notify);
        }
    }

    #[test]
    fn a_forwarded_message_travels_as_json_and_its_encrypted_file_is_known() {
        let text: MessageType =
            serde_json::from_str(r#"{"msgtype":"m.text","body":"hi"}"#).unwrap();
        let json = serde_json::to_string(&text).unwrap();
        let back: MessageType = serde_json::from_str(&json).unwrap();
        assert_eq!(back.body(), "hi");
        assert!(!holds_encrypted_file(&text));

        let plain: MessageType =
            serde_json::from_str(r#"{"msgtype":"m.image","body":"a.png","url":"mxc://x.org/a"}"#)
                .unwrap();
        assert!(!holds_encrypted_file(&plain));
        let encrypted: MessageType = serde_json::from_str(
            r#"{"msgtype":"m.file","body":"a.pdf","file":{
                "url":"mxc://x.org/a","v":"v2","iv":"AAAAAAAAAAAAAAAAAAAAAA",
                "hashes":{"sha256":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"},
                "key":{"kty":"oct","key_ops":["encrypt","decrypt"],"alg":"A256CTR",
                       "k":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA","ext":true}}}"#,
        )
        .unwrap();
        assert!(holds_encrypted_file(&encrypted));
        let json = serde_json::to_string(&encrypted).unwrap();
        assert!(holds_encrypted_file(
            &serde_json::from_str::<MessageType>(&json).unwrap()
        ));
    }

    #[test]
    fn a_room_list_that_empties_for_a_moment_is_not_shown_empty() {
        let start = std::time::Instant::now();
        let mut gate = EmptyListGate::default();
        // A new account without rooms shows its empty list.
        assert!(gate.show(true, start));
        assert!(gate.show(false, start));
        assert!(!gate.show(true, start));
        assert!(!gate.show(true, start + EMPTY_LIST_GRACE / 2));
        // Back before the grace is over: never shown empty.
        assert!(gate.show(false, start + EMPTY_LIST_GRACE / 2));
        assert!(!gate.show(true, start + EMPTY_LIST_GRACE));
        // Empty for good: the last room was left.
        assert!(gate.show(true, start + EMPTY_LIST_GRACE * 2));
    }

    #[test]
    fn large_pictures_get_a_small_version_and_small_ones_do_not() {
        let dir = std::env::temp_dir().join(format!("mothrix-thumb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let large = dir.join("large.png");
        image::RgbImage::from_pixel(1600, 400, image::Rgb([200, 80, 40]))
            .save(&large)
            .unwrap();
        let (info, thumbnail) = super::picture_details(&large, 1234).unwrap();
        assert_eq!(info.width.map(u64::from), Some(1600));
        assert_eq!(info.height.map(u64::from), Some(400));
        let thumbnail = thumbnail.expect("a small version");
        assert_eq!(u64::from(thumbnail.width), 800);
        assert_eq!(u64::from(thumbnail.height), 200);
        assert_eq!(&thumbnail.data[..2], [0xFF, 0xD8], "a JPEG");

        let small = dir.join("small.png");
        image::RgbImage::new(64, 64).save(&small).unwrap();
        let (info, thumbnail) = super::picture_details(&small, 99).unwrap();
        assert_eq!(info.width.map(u64::from), Some(64));
        assert!(thumbnail.is_none());

        std::fs::write(dir.join("text.png"), "not a picture").unwrap();
        assert!(super::picture_details(&dir.join("text.png"), 13).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_picture_is_fetched_as_its_small_version_where_that_shows_it_as_well() {
        use matrix_sdk::ruma::{
            UInt,
            events::room::{ImageInfo, MediaSource, ThumbnailInfo},
            owned_mxc_uri,
        };
        let full = || MediaSource::Plain(owned_mxc_uri!("mxc://x.org/full"));
        let mut info = ImageInfo::new();
        info.width = Some(UInt::from(4000u32));
        info.height = Some(UInt::from(3000u32));
        info.size = Some(UInt::from(20_000_000u32));
        // Without a small version: the picture.
        let picture = super::PictureSource::of(full(), Some(&info));
        assert!(picture.small.is_none());
        assert_eq!(picture.size(), Some(20_000_000));
        // With one of 800 x 600: that, and its size counts.
        info.thumbnail_source = Some(MediaSource::Plain(owned_mxc_uri!("mxc://x.org/small")));
        let mut small = ThumbnailInfo::new();
        small.width = Some(UInt::from(800u32));
        small.height = Some(UInt::from(600u32));
        small.size = Some(UInt::from(90_000u32));
        info.thumbnail_info = Some(Box::new(small.clone()));
        let picture = super::PictureSource::of(full(), Some(&info));
        assert!(picture.small.is_some());
        assert_eq!(picture.size(), Some(90_000));
        assert_eq!(picture.full_size, Some(20_000_000));
        // Too small a one, or one that does not say its size, will not do.
        small.width = Some(UInt::from(160u32));
        small.height = Some(UInt::from(120u32));
        info.thumbnail_info = Some(Box::new(small));
        assert!(
            super::PictureSource::of(full(), Some(&info))
                .small
                .is_none()
        );
        info.thumbnail_info = Some(Box::new(ThumbnailInfo::new()));
        assert!(
            super::PictureSource::of(full(), Some(&info))
                .small
                .is_none()
        );
        assert!(super::PictureSource::of(full(), None).small.is_none());
    }

    #[test]
    fn rooms_get_the_section_of_their_space_one_level_deep() {
        let space = |id: &str, name: &str, children: &[&str]| super::Space {
            id: id.to_owned(),
            name: name.to_owned(),
            children: children.iter().map(|child| (*child).to_owned()).collect(),
        };
        let spaces = vec![
            space("!school", "School", &["!hall", "!7b", "!maths"]),
            space("!7b", "Class 7b / A", &["!maths"]),
        ];
        let sections = super::space_sections(&spaces);
        assert_eq!(sections["!hall"], "School");
        // Listed in both: the subspace is where it shows.
        assert_eq!(sections["!maths"], "School/Class 7b - A");
        assert_eq!(sections["!7b"], "School");
    }

    #[test]
    fn clipboard_pictures_are_picked_by_preference() {
        assert_eq!(
            pick_clipboard_image_type("text/plain\nimage/jpeg\nimage/png\n"),
            Some("image/png")
        );
        assert_eq!(
            pick_clipboard_image_type("TARGETS\nimage/webp\n"),
            Some("image/webp")
        );
        assert_eq!(pick_clipboard_image_type("text/plain\nUTF8_STRING\n"), None);
    }

    #[tokio::test]
    async fn a_download_on_its_way_is_given_up_when_the_app_is_paused() {
        use super::unless_paused;
        use std::time::Duration;
        let (pause, mut paused) = tokio::sync::watch::channel(false);
        // Done before the pause: its answer.
        assert_eq!(unless_paused(&mut paused, async { 7 }).await, Some(7));
        // Still coming when the app is paused: dropped.
        let pausing = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            pause.send(true).unwrap();
            pause
        });
        let slow = async {
            tokio::time::sleep(Duration::from_secs(30)).await;
            7
        };
        assert_eq!(unless_paused(&mut paused, slow).await, None);
        // The account gone: what was begun is done.
        let pause = pausing.await.unwrap();
        pause.send(false).unwrap();
        drop(pause);
        let work = async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            7
        };
        assert_eq!(unless_paused(&mut paused, work).await, Some(7));
    }

    #[tokio::test]
    async fn a_pause_waits_for_what_a_lane_has_begun_but_not_for_ever() {
        use super::{Command, Lanes};
        use std::time::Duration;
        use tokio::sync::mpsc;
        let long = Duration::from_secs(60);
        let lanes = Lanes::default();
        let (commands, mut rx) = mpsc::unbounded_channel::<Command<String>>();
        let mut held = std::collections::VecDeque::new();
        // Nothing under way: at once.
        let next = lanes.done(1, long, &mut rx, &mut held).await;
        assert!(matches!(next, Command::Pause(1)));

        // A command under way: only once it is done; what comes
        // meanwhile waits, and a pause asked for again is the one answered.
        let turn = lanes.account.clone().acquire_owned().await.unwrap();
        commands.send(Command::Close).unwrap();
        commands.send(Command::Pause(3)).unwrap();
        let done = async {
            tokio::time::sleep(Duration::from_millis(30)).await;
            drop(turn);
        };
        let begun = std::time::Instant::now();
        let (next, ()) = tokio::join!(lanes.done(2, long, &mut rx, &mut held), done);
        assert!(matches!(next, Command::Pause(3)));
        assert!(begun.elapsed() >= Duration::from_millis(30));
        assert!(matches!(held.pop_front(), Some(Command::Close)));

        // It takes too long: the pause goes on.
        let _turn = lanes.beside.clone().acquire_owned().await.unwrap();
        let short = Duration::from_millis(10);
        let next = lanes.done(4, short, &mut rx, &mut held).await;
        assert!(matches!(next, Command::Pause(4)));
        // The app in front again: no pause, and no waiting.
        commands.send(Command::Resume).unwrap();
        let next = lanes.done(5, long, &mut rx, &mut held).await;
        assert!(matches!(next, Command::Resume));
    }

    #[tokio::test]
    async fn a_download_that_waited_for_its_turn_does_not_start_while_paused() {
        use super::permit_while_running;
        use std::sync::Arc;
        use std::time::Duration;
        use tokio::sync::{Semaphore, watch};
        let turns = Arc::new(Semaphore::new(1));
        let (pause, paused) = watch::channel(false);
        // Another download has the only turn; ours waits for it, and the
        // app was not paused when it began to.
        let held = turns.clone().acquire_owned().await.unwrap();
        let waiting = tokio::spawn({
            let (turns, mut paused) = (turns.clone(), paused.clone());
            async move {
                let got = permit_while_running(&turns, &mut paused).await.is_some();
                (got, *paused.borrow())
            }
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        // The app is paused, then the turn comes.
        pause.send(true).unwrap();
        drop(held);
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!waiting.is_finished(), "it went on while paused");
        // The turn is not kept while it waits for the app.
        let free = turns.try_acquire().expect("the turn was kept while paused");
        drop(free);
        pause.send(false).unwrap();
        assert_eq!(waiting.await.unwrap(), (true, false));

        // The account gone while paused: no turn, and nothing waits on.
        pause.send(true).unwrap();
        let mut gone = paused.clone();
        drop((pause, paused));
        assert!(permit_while_running(&turns, &mut gone).await.is_none());
    }

    use crate::model::Member;

    fn member(user_id: &str, name: &str) -> Member {
        Member {
            user_id: user_id.into(),
            name: name.into(),
        }
    }

    #[test]
    fn plain_text_stays_plain() {
        let parts = MessageParts::new("just words", &[], false);
        assert_eq!(parts.plain, "just words");
        assert!(parts.html.is_none());
        assert!(parts.mentioned.is_empty());
    }

    #[test]
    fn a_reply_quotes_what_it_answers_in_text_and_html() {
        let quoted = super::Quoted {
            event_id: "$ev:x.org".into(),
            sender: "@amy:x.org".into(),
            text: "Lunch <b>at</b> noon?\nor later".into(),
            emote: false,
        };
        let parts = MessageParts::new("yes", &[], false).quoting(&quoted, "!room:x.org");
        assert_eq!(
            parts.plain,
            "> <@amy:x.org> Lunch <b>at</b> noon?\n> or later\n\nyes"
        );
        assert_eq!(
            parts.html.as_deref(),
            Some(
                "<mx-reply><blockquote><a href=\"https://matrix.to/#/!room:x.org/$ev:x.org\">\
                 In reply to</a> <a href=\"https://matrix.to/#/@amy:x.org\">@amy:x.org</a><br>\
                 Lunch &lt;b&gt;at&lt;/b&gt; noon?<br>or later</blockquote></mx-reply>yes"
            )
        );
        // The quote is what the SDK takes off again, and so do we.
        let fallback = crate::convert::reply_fallback(&parts.plain).unwrap();
        assert_eq!(fallback.rest, "yes");

        // Formatted words keep their HTML after the quote; an emote is
        // quoted with its star.
        let emote = super::Quoted {
            emote: true,
            ..quoted
        };
        let parts = MessageParts::new("**sure**", &[], false).quoting(&emote, "!room:x.org");
        assert!(
            parts.plain.starts_with("> * <@amy:x.org> Lunch"),
            "{}",
            parts.plain
        );
        let html = parts.html.unwrap();
        assert!(html.contains("</a> * <a href"), "{html}");
        assert!(html.ends_with("</mx-reply><strong>sure</strong>"), "{html}");
    }

    #[test]
    fn markdown_becomes_html() {
        let parts = MessageParts::new("this is **bold** and `code`", &[], false);
        let html = parts.html.expect("formatted");
        assert!(html.contains("<strong>bold</strong>"), "{html}");
        assert!(html.contains("<code>code</code>"), "{html}");
        assert_eq!(parts.plain, "this is **bold** and `code`");
    }

    #[test]
    fn a_mentioned_name_stays_a_name_and_stands_as_a_word() {
        let members = [
            member(
                "@mal:x.org",
                "Bob</a><a href=\"https://evil.example\">sign in",
            ),
            member("@a:x.org", "a"),
            member("@amyw:x.org", "Amy Winter"),
        ];
        let text =
            "@Bob</a><a href=\"https://evil.example\">sign in and @Amy Winter, mail me@abc.de, @a";
        let parts = MessageParts::new(text, &members, false);
        let html = parts.html.expect("mentions make html");
        assert!(!html.contains("<a href=\"https://evil.example\""), "{html}");
        assert_eq!(
            html.matches("<a href=").count(),
            3,
            "three mentions, no more: {html}"
        );
        // The short name is found neither in the address nor in the link
        // made for the long one.
        assert!(html.contains("me@abc.de"), "{html}");
        assert!(
            html.contains(r#"<a href="https://matrix.to/#/@amyw:x.org">Amy Winter</a>"#),
            "{html}"
        );
        assert_eq!(parts.mentioned.len(), 3);
    }

    #[test]
    fn a_message_the_send_queue_did_not_take_comes_back_as_typed() {
        use super::{Conversation, Update, give_back};
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let error = anyhow::anyhow!("the room is not joined").context("could not edit the message");
        let into = Conversation::new("!a".to_owned(), Some("$root".to_owned()));
        let named = vec![member("@amy:x", "Amy")];
        give_back(&tx, into.clone(), "waves", true, named.clone(), &error);
        let Ok(Update::NotSent {
            into: back,
            text,
            mentions,
            why,
        }) = rx.try_recv()
        else {
            panic!("nothing came back");
        };
        assert_eq!(back, into);
        assert_eq!(mentions, named);
        assert_eq!(text, "/me waves");
        assert_eq!(
            why,
            "Not sent: could not edit the message: the room is not joined."
        );
    }

    #[test]
    fn a_file_too_large_for_the_share_extension_is_refused_with_its_size() {
        use super::{SHARED_FILE_LIMIT, too_large_to_share};
        assert_eq!(too_large_to_share("a.mov", SHARED_FILE_LIMIT), None);
        assert_eq!(
            too_large_to_share("a.mov", 300 * 1024 * 1024 + 1).as_deref(),
            Some(
                "a.mov is too large to share from here (301 MB, 40 MB at most): \
                 send it from the chat in mothrix."
            )
        );
    }

    #[test]
    fn receipts_that_keep_failing_are_asked_for_less_often() {
        use super::receipts_tried;
        use std::time::Duration;
        let tries = std::sync::atomic::AtomicUsize::new(0);
        assert_eq!(
            receipts_tried(&tries, true, false),
            Some(Duration::from_secs(5))
        );
        // Nothing sent in between (the unread flag only): the count stays.
        assert_eq!(receipts_tried(&tries, false, true), None);
        assert_eq!(
            receipts_tried(&tries, true, false),
            Some(Duration::from_secs(15))
        );
        assert_eq!(
            receipts_tried(&tries, true, false),
            Some(Duration::from_secs(60))
        );
        // One that goes out starts it anew.
        assert_eq!(receipts_tried(&tries, true, true), None);
        assert_eq!(
            receipts_tried(&tries, true, false),
            Some(Duration::from_secs(5))
        );
    }

    #[test]
    fn the_pinned_messages_are_not_paged_back() {
        use super::{PINNED_VIEW, pages};
        assert!(pages(None));
        assert!(pages(Some("$root")));
        assert!(!pages(Some(PINNED_VIEW)));
    }

    #[test]
    fn opening_the_room_followed_again_accepts_its_invitation() {
        use super::follows_already;
        use matrix_sdk::RoomState;
        assert!(follows_already("!a", "!a", RoomState::Joined));
        assert!(!follows_already("!a", "!b", RoomState::Joined));
        // Removed and invited back while it stayed open: the open the
        // user confirmed joins it.
        assert!(!follows_already("!a", "!a", RoomState::Invited));
    }

    #[test]
    fn what_was_written_for_another_conversation_than_the_one_followed_is_refused() {
        use super::{Command, Conversation, writes_into};
        let thread = Some("$root".to_owned());
        let into = |thread: &Option<String>| Conversation::new("!a".to_owned(), thread.clone());
        // The thread did not open, and the room is followed in its
        // place; or another room was opened meanwhile.
        assert!(!writes_into("!a", &None, &into(&thread)));
        assert!(!writes_into("!a", &thread, &into(&None)));
        assert!(!writes_into("!b", &None, &into(&None)));
        assert!(!writes_into("!a", &thread, &into(&Some("$other".into()))));
        assert!(writes_into("!a", &None, &into(&None)));
        assert!(writes_into("!a", &thread, &into(&thread)));
        // What does not come back is named in the refusal.
        assert_eq!(
            super::unsent_file("/home/me/lunch.jpg", Some("the menu")),
            "lunch.jpg with the caption \"the menu\""
        );
        assert_eq!(super::unsent_file("lunch.jpg", None), "lunch.jpg");
        assert_eq!(
            super::unsent_poll("Pizza?", &["yes".to_owned(), "no".to_owned()]),
            "the poll \"Pizza?\" (yes, no)"
        );
        // Everything that writes into the conversation names it: these
        // are routed by their room, like `Send`.
        let commands = vec![
            Command::Send {
                into: into(&thread),
                text: String::new(),
                emote: false,
                mentions: Vec::new(),
            },
            Command::SendFile {
                into: into(&thread),
                path: String::new(),
                caption: None,
            },
            Command::SendVoice {
                into: into(&thread),
                path: String::new(),
                duration_ms: 0,
                waveform: Vec::new(),
            },
            Command::CreatePoll {
                into: into(&thread),
                question: String::new(),
                answers: Vec::new(),
                multiple: false,
                hidden: false,
            },
            Command::PasteImage {
                into: into(&thread),
            },
        ];
        for command in &commands {
            assert_eq!(
                command.room().map(String::as_str),
                Some("!a"),
                "{command:?}"
            );
        }
    }

    #[test]
    fn a_poll_with_more_answers_than_are_read_is_counted_from_what_was_read() {
        use super::{POLL_PAGES, PollPages};
        let vote = || serde_json::json!({"type": "m.poll.response"});
        let votes = || [vote(), vote()].into_iter();
        // Pages without end: the reading stops, and is one.
        let mut read = PollPages::default();
        let mut pages = 0;
        while read.take(votes(), Some("next".to_owned())).is_some() {
            pages += 1;
            assert!(pages < 1000, "read for ever");
        }
        assert_eq!(read.pages, POLL_PAGES);
        assert_eq!(read.events.len(), 2 * POLL_PAGES);
        assert!(read.cut_off);
        // A poll of three pages is read whole, from token to token.
        let mut read = PollPages::default();
        assert_eq!(read.take(votes(), Some("b".into())).as_deref(), Some("b"));
        assert_eq!(read.take(votes(), Some("c".into())).as_deref(), Some("c"));
        assert_eq!(read.take(votes(), None), None);
        assert_eq!((read.events.len(), read.cut_off), (6, false));
        // One of exactly as many pages as are read is whole too.
        let mut read = PollPages::default();
        for _ in 1..POLL_PAGES {
            read.take(votes(), Some("next".into()));
        }
        assert_eq!(read.take(votes(), None), None);
        assert!(!read.cut_off);
    }

    #[tokio::test]
    async fn a_verification_given_up_while_its_request_is_on_the_way_ends_there() {
        use super::{VerifyInput, mpsc, unless_given_up};
        // The server takes its time over the request, and the user
        // presses Esc: over at once, not when the server answers.
        let (tx, mut inputs) = mpsc::unbounded_channel();
        tx.send(VerifyInput::Confirm).unwrap();
        tx.send(VerifyInput::Cancel).unwrap();
        let never = std::future::pending::<u8>();
        assert_eq!(unless_given_up(never, &mut inputs).await, None);
        // Nobody waits for it any more.
        let (tx, mut inputs) = mpsc::unbounded_channel::<VerifyInput>();
        drop(tx);
        let never = std::future::pending::<u8>();
        assert_eq!(unless_given_up(never, &mut inputs).await, None);
        // Left alone, the request goes out; a key that answers nothing
        // yet does not end it.
        let (tx, mut inputs) = mpsc::unbounded_channel();
        tx.send(VerifyInput::Accept).unwrap();
        let soon = async {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            7
        };
        assert_eq!(unless_given_up(soon, &mut inputs).await, Some(7));
    }

    #[test]
    fn completed_mentions_become_links_and_m_mentions() {
        let members = [
            member("@amy:x.org", "Amy"),
            member("@amyw:x.org", "Amy Winter"),
        ];
        let parts = MessageParts::new("hi @Amy Winter and @Amy!", &members, false);
        assert_eq!(parts.plain, "hi Amy Winter and Amy!");
        let html = parts.html.clone().expect("mentions make html");
        assert!(
            html.contains(r#"<a href="https://matrix.to/#/@amyw:x.org">Amy Winter</a>"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<a href="https://matrix.to/#/@amy:x.org">Amy</a>"#),
            "{html}"
        );
        let ids: Vec<String> = parts.mentioned.iter().map(ToString::to_string).collect();
        assert_eq!(ids, ["@amyw:x.org", "@amy:x.org"]);

        let json = serde_json::to_value(parts.into_content()).expect("serializable");
        assert_eq!(
            json["m.mentions"]["user_ids"],
            serde_json::json!(["@amy:x.org", "@amyw:x.org"])
        );
        assert_eq!(json["format"], "org.matrix.custom.html");
    }

    #[test]
    fn a_user_id_cannot_put_a_link_or_html_into_a_mention() {
        assert_eq!(super::in_address("@amy:x.org"), "@amy:x.org");
        assert_eq!(
            super::in_address("@a)<b>*[ä%:x.org"),
            "@a%29%3Cb%3E%2A%5B%C3%A4%25:x.org"
        );
        let id = "@a)[pay-here](//evil.example/x)<img src=x>:evil.example";
        let parts = MessageParts::new("hi @Amy", &[member(id, "Amy")], false);
        // The id is one the SDK takes, so the mention is made.
        assert_eq!(parts.mentioned.len(), 1, "the id must count as one");
        let html = parts.html.expect("mentions make html");
        assert_eq!(html.matches("<a ").count(), 1, "{html}");
        assert!(!html.contains("<img"), "{html}");
        assert!(
            html.contains(
                "href=\"https://matrix.to/#/@a%29%5Bpay-here%5D%28//evil.example/x%29%3Cimg%20src=x%3E:evil.example\""
            ),
            "{html}"
        );
    }

    #[test]
    fn links_are_previewed_only_for_the_open_room_when_it_is_not_encrypted() {
        use super::previews_links;
        assert!(previews_links(Some(("!a:x", true)), "!a:x"));
        // Encrypted, or not known yet.
        assert!(!previews_links(Some(("!a:x", false)), "!a:x"));
        // Another account's room is open, and this one has none open or
        // another one: its homeserver is not asked.
        assert!(!previews_links(None, "!a:x"));
        assert!(!previews_links(Some(("!b:x", true)), "!a:x"));
    }

    #[test]
    fn a_mention_that_was_deleted_again_is_not_sent() {
        let parts = MessageParts::new("never mind", &[member("@amy:x.org", "Amy")], false);
        assert!(parts.mentioned.is_empty());
        assert!(parts.html.is_none());
    }

    #[test]
    fn only_web_and_mail_addresses_are_opened() {
        assert!(desktop_opens("https://example.org/a"));
        assert!(desktop_opens("http://example.org"));
        assert!(desktop_opens("mailto:amy@example.org"));
        assert!(!desktop_opens("file:///etc/passwd"));
        assert!(!desktop_opens("javascript:alert(1)"));
        assert!(!desktop_opens(" https://example.org"));
        assert!(!desktop_opens("/usr/bin/true"));
        // Nothing a shell or an opener could take for a second argument.
        assert!(!desktop_opens("https://example.org/ --flag"));
        assert!(!desktop_opens("https://example.org/\"&calc"));
        assert!(!desktop_opens("https://example.org/\u{1b}[2J"));
        // Nor what a browser reads differently from how it looks, or
        // what is no address.
        assert!(!desktop_opens("https://evil.example\\@bank.example/login"));
        assert!(!desktop_opens("https://"));
        assert!(!desktop_opens("mailto:"));
    }

    #[test]
    fn an_identity_reset_opens_only_a_web_page_the_server_names() {
        assert!(super::approval_opens(
            "https://account.example.org/reset?x=1"
        ));
        for address in [
            "file://host/share/x.exe",
            "smb://host/share",
            "ms-msdt:/id",
            "http://account.example.org/reset",
            "mailto:amy@example.org",
            "https://evil.example\\@account.example.org/",
        ] {
            assert!(!super::approval_opens(address), "{address}");
        }
    }

    #[test]
    fn backup_is_set_up_once_and_renewed_only_when_asked() {
        use RecoveryState::{Disabled, Enabled, Incomplete, Unknown};
        assert!(matches!(backup_step(Enabled, false), BackupStep::Say(_)));
        assert!(matches!(backup_step(Incomplete, false), BackupStep::Say(_)));
        assert_ne!(backup_step(Enabled, false), backup_step(Incomplete, false));
        assert_eq!(backup_step(Enabled, true), BackupStep::NewKey);
        assert_eq!(backup_step(Incomplete, true), BackupStep::NewKey);
        for renew in [false, true] {
            assert_eq!(backup_step(Disabled, renew), BackupStep::SetUp);
            // Not known yet: nothing is made over what may be there.
            assert!(matches!(backup_step(Unknown, renew), BackupStep::Say(_)));
        }
    }

    #[test]
    fn emotes_keep_their_type() {
        let json = serde_json::to_value(MessageParts::new("waves", &[], true).into_content())
            .expect("serializable");
        assert_eq!(json["msgtype"], "m.emote");
        assert_eq!(json["body"], "waves");
    }

    #[test]
    fn poll_start_uses_the_unstable_msc3381_shape() {
        let answers = vec!["Pizza".to_owned(), " ".to_owned(), "Sushi ".to_owned()];
        let content = build_poll_start(" Lunch? ", &answers, true, true).expect("valid poll");
        let json = serde_json::to_value(&content).expect("serializable");
        let poll = &json["org.matrix.msc3381.poll.start"];
        assert_eq!(poll["question"]["org.matrix.msc1767.text"], "Lunch?");
        assert_eq!(poll["kind"], "org.matrix.msc3381.poll.undisclosed");
        assert_eq!(poll["max_selections"], 2);
        assert_eq!(poll["answers"].as_array().expect("answers").len(), 2);
        assert_eq!(
            json["org.matrix.msc1767.text"],
            "Lunch?\n1. Pizza\n2. Sushi"
        );

        assert!(build_poll_start("Q", &["only one".to_owned()], false, false).is_err());
        assert!(build_poll_start(" ", &answers, false, false).is_err());
    }
}

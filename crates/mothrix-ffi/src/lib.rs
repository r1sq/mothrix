// SPDX-License-Identifier: MPL-2.0

//! mothrix-core for the iOS app, through UniFFI. The interface is small on
//! purpose: the app starts a [`Mothrix`] on its folder, sends what the user
//! does as JSON actions ([`view::Action`]) and gets what changed as JSON
//! events ([`view::Event`]) through its
//! [`Listener`]. All state is kept here, in [`view::View`], and tested
//! on plain data; the Swift side draws and asks.
//!
//! The notification extension calls [`notification`]: a process of its
//! own that shares the app's store (`matrix::account::share_stores`).

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use base64::Engine;
use cleaned::Words;
use mothrix_core::{
    accounts::{self, Accounts},
    composed::Composed,
    config::Config,
    folders,
    matrix::{self, Command, account::Paths},
    room_key::RoomKey,
};
use tokio::sync::mpsc;
use view::{Action, Effect, View};

pub mod cleaned;
mod rich;
mod view;

uniffi::setup_scaffolding!();

/// Where the app hears what changed: one JSON object per call, with its
/// kind in `"type"`.
#[uniffi::export(with_foreign)]
pub trait Listener: Send + Sync {
    fn on_event(&self, json: String);
}

#[derive(Debug, uniffi::Error)]
pub enum MothrixError {
    /// What went wrong, for showing.
    Failed { message: String },
}

impl std::fmt::Display for MothrixError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed { message } => f.write_str(message),
        }
    }
}

impl std::error::Error for MothrixError {}

impl From<anyhow::Error> for MothrixError {
    fn from(error: anyhow::Error) -> Self {
        Self::Failed {
            message: format!("{error:#}"),
        }
    }
}

/// The running [`Mothrix`] of this process, while there is one: what is
/// done from outside the app's views (a notification's action) has to go
/// through its clients.
static RUNNING: std::sync::Mutex<Option<mpsc::WeakUnboundedSender<Request>>> =
    std::sync::Mutex::new(None);

/// Held by each short-lived client of this process (a notification being
/// fetched, something shared, an action answered) from start to end. iOS
/// can hand one extension process several pushes at once, and they all
/// take the store's lock under the same name: without this two clients
/// would use one account's encryption keys at the same time.
static ONE_CLIENT: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// How long a short-lived client may work while it has the turn
/// ([`ONE_CLIENT`]). The app's start waits for a notification's Reply
/// that is still being sent, and the SDK tries a request the server
/// answers with an error again and again, for a quarter of an hour:
/// nobody waits that long for the app to come up. (iOS gives a
/// notification's extension and an action about half a minute anyway.)
const TURN: std::time::Duration = std::time::Duration::from_secs(25);

/// How long [`Mothrix::pause`] waits for the accounts: iOS gives an app
/// going to the background about half a minute, and a command that was
/// begun may take some seconds of it (core's `PAUSING_LANES`).
const PAUSING: std::time::Duration = std::time::Duration::from_secs(20);

/// The share extension's turn: a file takes its time to go up, but not
/// for ever either. Its process is its own, so no app waits for it.
const SHARING: std::time::Duration = std::time::Duration::from_secs(300);

/// `work`, given up after `limit`.
async fn within<T>(
    limit: std::time::Duration,
    work: impl Future<Output = anyhow::Result<T>>,
) -> anyhow::Result<T> {
    match tokio::time::timeout(limit, work).await {
        Ok(done) => done,
        Err(_) => Err(anyhow::anyhow!("the server did not answer in time")),
    }
}

/// [`ONE_CLIENT`], waited for at most `limit`: none when it was not free
/// by then.
fn one_client_within(limit: std::time::Duration) -> Option<std::sync::MutexGuard<'static, ()>> {
    let until = std::time::Instant::now() + limit;
    loop {
        match ONE_CLIENT.try_lock() {
            Ok(alone) => return Some(alone),
            Err(std::sync::TryLockError::Poisoned(poisoned)) => return Some(poisoned.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) if std::time::Instant::now() >= until => {
                return None;
            }
            Err(std::sync::TryLockError::WouldBlock) => {
                std::thread::sleep(std::time::Duration::from_millis(50))
            }
        }
    }
}

fn one_client() -> std::sync::MutexGuard<'static, ()> {
    ONE_CLIENT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// [`ONE_CLIENT`], held for a task: until this is dropped.
struct Alone {
    _release: std::sync::mpsc::Sender<()>,
}

/// Take [`ONE_CLIENT`] from a task, which can neither wait for it (it
/// would hold up the runtime's thread) nor keep its guard over an
/// `await`: a thread of its own waits, and keeps it for as long as the
/// [`Alone`] lives.
async fn alone() -> Alone {
    let (release, released) = std::sync::mpsc::channel::<()>();
    let (held, holding) = tokio::sync::oneshot::channel();
    tokio::task::spawn_blocking(move || {
        let _alone = one_client();
        let _ = held.send(());
        // Ends when the `Alone` is dropped (nothing is ever sent).
        let _ = released.recv();
    });
    let _ = holding.await;
    Alone { _release: release }
}

/// The accounts' task of this process, if one is running.
fn running() -> Option<mpsc::UnboundedSender<Request>> {
    RUNNING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .and_then(mpsc::WeakUnboundedSender::upgrade)
}

/// A line in the log (`mothrix-gui.log` on the desktop), for the engine's
/// own diagnostics.
pub fn log_warning(text: &str) {
    tracing::warn!("{text}");
}

/// Started by [`Mothrix::desktop`]: the store's passphrase goes into the
/// system keyring there (the core says when there is none), not the
/// iPhone's Keychain.
static DESKTOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The accounts, running. One per app process.
#[derive(uniffi::Object)]
pub struct Mothrix {
    requests: Requests,
    /// Runs the accounts' task; dropped with the app's last reference.
    _runtime: tokio::runtime::Runtime,
}

#[uniffi::export]
impl Mothrix {
    /// Start every signed-in account kept under `folder` (the app group's
    /// folder, shared with the notification extension). The first events
    /// follow at once, a `snapshot` among them.
    #[uniffi::constructor]
    pub fn new(folder: String, listener: Arc<dyn Listener>) -> Result<Arc<Self>, MothrixError> {
        let runtime = start(Path::new(&folder), "app")?;
        Ok(Self::running(runtime, listener))
    }
}

impl Mothrix {
    /// For a desktop front end (`mothrix-engine`, which the nsh screens of
    /// mothrix-gui start): the terminal client's folders, config, keyring
    /// and account locks (one process per account, as there), and
    /// attachments opened with the desktop's own viewer. Not for Swift.
    pub fn desktop(listener: Arc<dyn Listener>) -> Result<Arc<Self>, MothrixError> {
        DESKTOP.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(data) = folders::data() {
            init_logging(&data, "gui");
        }
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_stack_size(mothrix_core::WORKER_STACK)
            .enable_all()
            .build()
            .map_err(anyhow::Error::from)?;
        Ok(Self::running(runtime, listener))
    }

    /// The accounts' task started on `runtime`, telling `listener`.
    fn running(runtime: tokio::runtime::Runtime, listener: Arc<dyn Listener>) -> Arc<Self> {
        let (sender, incoming) = mpsc::unbounded_channel();
        *RUNNING
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(sender.downgrade());
        let requests = Requests(sender);
        runtime.spawn(run(listener, requests.clone(), incoming));
        requests.ask(Request::Snapshot);
        Arc::new(Self {
            requests,
            _runtime: runtime,
        })
    }
}

#[uniffi::export]
impl Mothrix {
    /// Something the user did, as a JSON action (`{"type": "send", …}`).
    pub fn act(&self, json: String) -> Result<(), MothrixError> {
        let action: Action = serde_json::from_str(&json).map_err(|error| MothrixError::Failed {
            message: format!("not an action: {error}"),
        })?;
        if cfg!(debug_assertions) {
            // What kind, not what it says: a password, a recovery key or a
            // whole file can be in it.
            let kind = serde_json::from_str::<serde_json::Value>(&json)
                .ok()
                .and_then(|value| value["type"].as_str().map(str::to_owned))
                .unwrap_or_default();
            tracing::warn!("action {kind}");
        }
        // Where the app was when this was begun, for what goes into the
        // conversation: Rust may have opened another meanwhile.
        let place: view::Place = serde_json::from_str(&json).unwrap_or_default();
        self.requests.ask(Request::Act(action, place));
        Ok(())
    }

    /// Ask for everything there is to show, as a `snapshot` event (after
    /// the app's views were rebuilt, say).
    pub fn refresh(&self) {
        self.requests.ask(Request::Snapshot);
    }

    /// The app came to the front (true) or went to the background. Back
    /// in the front, paused accounts ([`Mothrix::pause`]) sync again.
    pub fn focus(&self, focused: bool) {
        self.requests.ask(Request::Focus(focused));
    }

    /// The app goes to the background: every account stops syncing and
    /// lets go of the store it shares with the notification extension.
    /// iOS ends an app it suspends while it holds a lock on a file there
    /// (`0xdead10cc`), so the app asks for time to run in the background
    /// and calls this before it gives that time back. Waits until all
    /// accounts have stopped, or at most `PAUSING`; call it off the main
    /// thread.
    pub fn pause(&self) {
        let (done, paused) = std::sync::mpsc::channel();
        self.requests.ask(Request::Pause(done));
        if paused.recv_timeout(PAUSING).is_err() {
            tracing::warn!("the accounts did not stop syncing in time");
        }
    }

    /// A notification about this room (its key) was tapped.
    pub fn open_from_notification(&self, room: String) {
        self.requests
            .ask(Request::Clicked(RoomKey::from(room.as_str())));
    }
}

/// What a notification shows.
#[derive(Debug, uniffi::Record)]
pub struct NotificationContent {
    /// The room's name, or for a direct chat the sender's.
    pub title: String,
    /// Who wrote it, in a room; empty in a direct chat.
    pub subtitle: String,
    pub body: String,
    /// The room's key, for opening it when the notification is tapped.
    pub room: String,
    pub thread_root: Option<String>,
    pub noisy: bool,
    /// An invitation, not a message: "Reply" and "Mark as read" have
    /// nothing to work on, so the notification does not offer them.
    pub invitation: bool,
}

impl NotificationContent {
    /// What the notification says about `found`, in the room `room_id`
    /// of the account `profile`.
    /// Other people's words without what would make them read otherwise
    /// than they are (a file name turned around by a bidi mark).
    fn of(found: mothrix_core::push::Notification, profile: &str, room_id: &str) -> Self {
        // Not an event: the extension takes plain strings.
        let shown = |words: &String| Words::cleaned(words.clone());
        Self {
            title: if found.direct {
                shown(&found.sender)
            } else {
                shown(&found.room_name)
            },
            subtitle: if found.direct {
                String::new()
            } else {
                shown(&found.sender)
            },
            body: shown(&found.body),
            room: RoomKey::of(&accounts::prefix_for(profile), room_id).to_string(),
            thread_root: found.thread_root,
            noisy: found.noisy,
            invitation: found.invitation,
        }
    }
}

/// For the notification extension: fetch and decrypt the event a push was
/// about, for the account `profile`, from the store under `folder`. None:
/// nothing to show (the push rules filter it out, or it is gone).
#[uniffi::export]
pub fn notification(
    folder: String,
    profile: String,
    room_id: String,
    event_id: String,
) -> Result<Option<NotificationContent>, MothrixError> {
    // The turn counts from the push: iOS gives up on it then, and a
    // notification that waited for another one's turn (several pushes at
    // once) must not open the shared store after that.
    let started = std::time::Instant::now();
    let Some(_alone) = one_client_within(TURN) else {
        return Err(anyhow::anyhow!("another notification took the time").into());
    };
    let left = TURN.saturating_sub(started.elapsed());
    let runtime = start(Path::new(&folder), "nse")?;
    let content: anyhow::Result<_> = runtime.block_on(within(left, async {
        let client = signed_in(&profile).await?;
        let found = mothrix_core::push::notification(&client, &room_id, &event_id).await?;
        Ok(found.map(|found| NotificationContent::of(found, &profile, &room_id)))
    }));
    Ok(content?)
}

/// Which mothrix this is: "0.2.0", or with the commit for a build that is
/// not the release (`crates/build-version.rs`); for the app's menu and
/// its logs.
#[uniffi::export]
pub fn mothrix_version() -> String {
    env!("MOTHRIX_VERSION").to_owned()
}

/// Where mothrix's source is (Cargo.toml's `repository`), for the app's
/// menu.
#[uniffi::export]
pub fn mothrix_repository() -> String {
    env!("CARGO_PKG_REPOSITORY").to_owned()
}

/// For a notification's actions when the app is not running: send `text`
/// (if any) into the room with the key `room` and read it up to the
/// newest message, from the store under `folder`.
#[uniffi::export]
pub fn respond(
    folder: String,
    room: String,
    text: Option<String>,
    thread: Option<String>,
) -> Result<(), MothrixError> {
    respond_within(TURN, folder, room, text, thread)
}

/// [`respond`], all of it within `turn`: it counts from the action, as
/// iOS counts, also where it waited for the app or for an earlier
/// answer's turn (two quick replies), so that it never sends after iOS
/// may have suspended it.
fn respond_within(
    turn: std::time::Duration,
    folder: String,
    room: String,
    text: Option<String>,
    thread: Option<String>,
) -> Result<(), MothrixError> {
    let until = std::time::Instant::now() + turn;
    let left = || until.saturating_duration_since(std::time::Instant::now());
    let room = RoomKey::from(room.as_str());
    // The app is running in this process (in the background, say): its
    // accounts answer. A client of our own on their store would encrypt
    // with keys the running one has moved on from.
    if let Some(answer) = through_the_app(&room, &text, &thread, until) {
        return Ok(answer?);
    }
    let Some(mut alone) = one_client_within(left()) else {
        return Err(anyhow::anyhow!("another answer took the time").into());
    };
    // The app was opened while this waited for its turn (an earlier
    // answer was still being sent): its accounts have the stores now, or
    // wait for us to let go of the turn before they start on them.
    if running().is_some() {
        drop(alone);
        if let Some(answer) = through_the_app(&room, &text, &thread, until) {
            return Ok(answer?);
        }
        // It ended before it answered, and its clients with it.
        let Some(again) = one_client_within(left()) else {
            return Err(anyhow::anyhow!("another answer took the time").into());
        };
        alone = again;
    }
    let _alone = alone;
    let runtime = start(Path::new(&folder), "action")?;
    let done: anyhow::Result<()> = runtime.block_on(within(left(), async {
        let (profile, room_id) =
            accounts::split_by_profile(&matrix::account::signed_in_profiles(), &room);
        let client = signed_in(&profile).await?;
        answer_in(&client, room_id, text, thread).await
    }));
    Ok(done?)
}

/// Have the app's running accounts do a notification's action, by
/// `until`. `None`: no app is running in this process (or it went
/// before it answered).
fn through_the_app(
    room: &RoomKey,
    text: &Option<String>,
    thread: &Option<String>,
    until: std::time::Instant,
) -> Option<anyhow::Result<()>> {
    let running = running()?;
    let (done, answer) = std::sync::mpsc::channel();
    running
        .send(Request::Respond {
            room: room.clone(),
            text: text.clone(),
            thread: thread.clone(),
            until,
            done,
        })
        .ok()?;
    answered_by(&answer, until)
}

/// The app's answer to a notification's action, waited for until
/// `until`: an error once that has passed (a run loop held up by
/// something else), none when the app went without answering.
fn answered_by(
    answer: &std::sync::mpsc::Receiver<anyhow::Result<()>>,
    until: std::time::Instant,
) -> Option<anyhow::Result<()>> {
    let left = until.saturating_duration_since(std::time::Instant::now());
    match answer.recv_timeout(left) {
        Ok(answered) => Some(answered),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            Some(Err(anyhow::anyhow!("the app did not answer in time")))
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => None,
    }
}

/// A notification's action in a room: send `text` (if any), and read the
/// room up to its newest message. The text is read as the message box
/// reads it ([`Composed`]): `/me` sends an emote, and a command is not
/// sent as a message (it is not carried out either: a reply to a
/// notification is for words).
async fn answer_in(
    client: &matrix_sdk::Client,
    room_id: &str,
    text: Option<String>,
    thread: Option<String>,
) -> anyhow::Result<()> {
    match Composed::of(text.as_deref().unwrap_or_default()) {
        Composed::Message { text, emote } => {
            matrix::send_text(client, room_id, &text, emote, thread.as_deref()).await?;
        }
        Composed::Command { name, .. } => {
            anyhow::bail!("/{name} is a command: it is not sent from a notification")
        }
        Composed::Nothing => {}
    }
    if let Some(room) = client.get_room(<&matrix_sdk::ruma::RoomId>::try_from(room_id)?) {
        matrix::read_newest(&room).await;
    }
    Ok(())
}

/// The passphrase new accounts' stores are encrypted with, and those made
/// with it are opened with: the app's, from the phone's Keychain. To be
/// called before anything else here, in the app and in each extension;
/// only the first call counts.
#[uniffi::export]
pub fn store_passphrase(passphrase: String) {
    mothrix_core::store_key::give(passphrase);
}

/// What came of [`share`].
#[derive(Debug, PartialEq, Eq, uniffi::Record)]
pub struct Shared {
    /// How many of the files went, the first ones, with the text (their
    /// caption) if there is one: not to be sent again.
    pub sent: u32,
    /// Why not all went; none when all is done.
    pub problem: Option<String>,
}

/// For the share extension: send `text` (if any) and the files at `files`
/// (the text as their caption when there are files) into the room with the
/// key `room`.
#[uniffi::export]
pub fn share(folder: String, room: String, text: Option<String>, files: Vec<String>) -> Shared {
    let _alone = one_client();
    let sent = std::sync::atomic::AtomicU32::new(0);
    let room = RoomKey::from(room.as_str());
    let done = start(Path::new(&folder), "share").and_then(|runtime| {
        runtime.block_on(within(SHARING, async {
            let (profile, room_id) =
                accounts::split_by_profile(&matrix::account::signed_in_profiles(), &room);
            let client = signed_in(&profile).await?;
            let text = text.filter(|text| !text.trim().is_empty());
            if files.is_empty() {
                if let Some(text) = text {
                    // Shared from another app: as it is, a slash in front
                    // too.
                    matrix::send_text(&client, room_id, &text, false, None).await?;
                }
            } else {
                matrix::send_files(&client, room_id, &files, text, &sent).await?;
            }
            Ok(())
        }))
    });
    Shared {
        sent: sent.into_inner(),
        problem: done.err().map(|error| format!("{error:#}")),
    }
}

async fn signed_in(profile: &str) -> anyhow::Result<matrix_sdk::Client> {
    let paths = Paths::for_profile(profile)?;
    matrix::account::restore(&paths)
        .await?
        .ok_or_else(|| anyhow::anyhow!("account '{profile}' is not signed in"))
}

/// Keep everything under `folder`, share stores under `holder`, log to
/// `mothrix-<holder>.log` there, and make the runtime the accounts run on.
fn start(folder: &Path, holder: &str) -> anyhow::Result<tokio::runtime::Runtime> {
    if !folders::set_root(folder) {
        anyhow::bail!("mothrix already keeps its files elsewhere");
    }
    matrix::account::share_stores(holder);
    matrix::media::hand_media_over();
    init_logging(folder, holder);
    Ok(tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(mothrix_core::WORKER_STACK)
        .enable_all()
        .build()?)
}

/// Diagnostics to `mothrix-<holder>.log` in the folder: warnings, and of
/// mothrix-ffi itself what the app goes through (front, background,
/// pausing), so that the log shows what came before an end. A panic is
/// written there too, with where it happened, before it goes on.
fn init_logging(folder: &Path, holder: &str) {
    use tracing_subscriber::{Layer, layer::SubscriberExt, util::SubscriberInitExt};
    let _ = std::fs::create_dir_all(folder);
    if let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(folder.join(format!("mothrix-{holder}.log")))
    {
        let only = tracing_subscriber::filter::Targets::new()
            .with_default(tracing::Level::WARN)
            .with_target("mothrix_ffi", tracing::Level::INFO);
        let _ = tracing_subscriber::registry()
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(std::sync::Mutex::new(file))
                    .with_ansi(false)
                    .with_filter(only),
            )
            .try_init();
        tracing::info!(version = env!("MOTHRIX_VERSION"), "started");
    }
    // Once a process: an extension starts a client for every push.
    static HOOKED: std::sync::Once = std::sync::Once::new();
    HOOKED.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            let thread = std::thread::current();
            tracing::error!(
                thread = thread.name().unwrap_or("unnamed"),
                "panic: {panic}"
            );
            before(panic);
        }));
    });
}

/// What reaches the accounts' task.
enum Request {
    Snapshot,
    /// An action, and the conversation shown when it was begun.
    Act(Action, view::Place),
    /// The app came to the front or went to the background.
    Focus(bool),
    /// The app goes to the background: the accounts stop syncing, and
    /// `done` hears once they all have.
    Pause(std::sync::mpsc::Sender<()>),
    /// A notification about this room was tapped.
    Clicked(RoomKey),
    /// News from a sign-in under way.
    SignIn(mothrix_core::accounts::SignInEvent),
    /// An account that did not start was removed from the phone, or
    /// could not be.
    Removed {
        profile: String,
        /// `Ok(Some(..))`: removed, but still signed in on the server.
        result: Result<Option<String>, String>,
    },
    /// The themes other programs keep changed (the desktop's only).
    Themes(Vec<mothrix_core::theme::Palette>),
    /// The dictionaries loaded.
    Speller(mothrix_core::checking::Loaded),
    /// LanguageTool's answer about a text.
    Grammar {
        text: String,
        result: Result<Vec<mothrix_core::model::GrammarMatch>, String>,
    },
    /// A notification's action in a room (its key), while the app runs;
    /// `done` hears how it went.
    Respond {
        room: RoomKey,
        text: Option<String>,
        /// The thread the message answered is in, if any.
        thread: Option<String>,
        /// When who asked stops waiting (iOS counting): the answer is
        /// given up then.
        until: std::time::Instant,
        done: std::sync::mpsc::Sender<anyhow::Result<()>>,
    },
    /// An answer begun with [`Request::Respond`] is over, however it went.
    Responded,
}

/// A notification's action that waits to be carried out.
struct Respond {
    room: RoomKey,
    text: Option<String>,
    thread: Option<String>,
    until: std::time::Instant,
    done: std::sync::mpsc::Sender<anyhow::Result<()>>,
}

/// Notifications' actions through the running app, and the pause: they
/// use the stores a pause closes. So a pause waits for those under way
/// (each has its limit, [`TURN`]), and one that comes while the accounts
/// are still pausing waits for that to be done, then opens the stores.
#[derive(Default)]
struct Responding {
    waiting: Vec<Respond>,
    under_way: usize,
    /// A pause asked for while answers were under way.
    pause: bool,
    /// Whether the accounts are paused, for the answers' tasks: told
    /// before the accounts are.
    paused: Arc<std::sync::atomic::AtomicBool>,
}

impl Responding {
    /// The app goes to the background.
    fn pause(&mut self) {
        self.pause = true;
    }

    /// The app is in front.
    fn resume(&mut self) {
        self.pause = false;
        self.paused
            .store(false, std::sync::atomic::Ordering::SeqCst);
    }

    /// Whether the accounts are to pause now; said once for each pause.
    fn pauses(&mut self) -> bool {
        let now = self.pause && self.under_way == 0;
        if now {
            self.pause = false;
            self.paused.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        now
    }

    /// The answers that can begin, counted as under way from now on.
    /// None while the accounts are closing their stores.
    fn begin(&mut self, accounts_pausing: bool) -> Vec<Respond> {
        if accounts_pausing {
            return Vec::new();
        }
        self.under_way += self.waiting.len();
        std::mem::take(&mut self.waiting)
    }

    fn ended(&mut self) {
        self.under_way = self.under_way.saturating_sub(1);
    }
}

/// Says that an answer is over when it goes, also by a panic: a pause
/// waits for it.
struct Responded(Requests);

impl Drop for Responded {
    fn drop(&mut self) {
        self.0.ask(Request::Responded);
    }
}

/// Carry out a notification's action with a running account's client.
async fn respond_with(
    client: matrix_sdk::Client,
    room_id: String,
    respond: Respond,
    paused: Arc<std::sync::atomic::AtomicBool>,
    _responded: Responded,
) {
    let is_paused = || paused.load(std::sync::atomic::Ordering::SeqCst);
    // Paused, the stores are closed: they open for the answer, and the
    // app pauses again after it.
    if is_paused() {
        if let Err(error) = client.resume().await {
            tracing::warn!(%error, "the stores did not open for the answer");
        }
        // What waits in the send queue waits on.
        client.send_queue().set_enabled(false).await;
        // The app came to the front meanwhile: its `Resume` may have
        // turned the queue on before this turned it off. (One that comes
        // after this look turns it on after it.)
        if !is_paused() {
            client.send_queue().set_enabled(true).await;
        }
    }
    // Within the time `respond` has left: who asked waits for this, with
    // iOS counting.
    let left = respond
        .until
        .saturating_duration_since(std::time::Instant::now());
    let answered = within(
        left,
        answer_in(&client, &room_id, respond.text, respond.thread),
    );
    let _ = respond.done.send(answered.await);
}

/// Who waits for the accounts to stop syncing ([`Mothrix::pause`], each
/// with its [`Request::Pause`]).
#[derive(Default)]
struct Pausing(Vec<std::sync::mpsc::Sender<()>>);

impl Pausing {
    fn wait(&mut self, done: std::sync::mpsc::Sender<()>) {
        self.0.push(done);
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// There is nothing left to wait for: the accounts have stopped, or
    /// the app is in the front again and they sync. Everyone waiting is
    /// told, and nobody waits any more.
    fn answer(&mut self) {
        for done in self.0.drain(..) {
            let _ = done.send(());
        }
    }
}

#[derive(Clone)]
struct Requests(mpsc::UnboundedSender<Request>);

impl Requests {
    fn ask(&self, request: Request) {
        let _ = self.0.send(request);
    }
}

/// The kinds of event that carry a secret (a new recovery key): the
/// debug builds' log and `debug/` folder get nothing of them.
const SECRET: &[&str] = &["recovery_key"];

/// The fields in which an event gives the message box's text back (what
/// was checked, formatted, asked about an @-word, not sent).
const BOX_TEXT: &[&str] = &["text", "draft"];

/// Whether the debug builds write nothing of an event but its kind: one
/// of a [`SECRET`] kind, one whose kind cannot be read, and one that
/// gives back a message box that holds a secret (`/recover` and the key
/// typed into it, [`Composed::holds_secret`]), whatever its kind.
fn not_written_down(kind: &str, json: &str) -> bool {
    if kind.is_empty() || SECRET.contains(&kind) {
        return true;
    }
    let Ok(event) = serde_json::from_str::<serde_json::Value>(json) else {
        return true;
    };
    BOX_TEXT.iter().any(|field| {
        event[field]
            .as_str()
            .is_some_and(|text| Composed::of(text).holds_secret())
    })
}

/// An event's kind (its `type`); empty where it says none.
fn kind_of(json: &str) -> String {
    serde_json::from_str::<serde_json::Value>(json)
        .ok()
        .and_then(|value| value["type"].as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// What the debug builds' log says of an event: how it begins, or of one
/// with a secret ([`not_written_down`]) only the kind.
fn log_start(kind: &str, json: &str) -> String {
    if not_written_down(kind, json) {
        return format!("of kind {kind:?}, not logged");
    }
    // By characters: a cut inside one would end the accounts' task, and
    // with it every event after.
    json.chars().take(120).collect()
}

fn emit(listener: &dyn Listener, event: &impl serde::Serialize) {
    match serde_json::to_string(event) {
        Ok(json) => {
            // Debug builds: what went to the app, in the log.
            if cfg!(debug_assertions) {
                let kind = kind_of(&json);
                tracing::warn!(len = json.len(), "event {}", log_start(&kind, &json));
                // And the last one of each kind whole, in debug/: other
                // people's messages, so for the owner alone.
                if let Some(root) = folders::root()
                    && !not_written_down(&kind, &json)
                {
                    let dir = root.join("debug");
                    let _ = folders::private_dir(&dir);
                    let _ =
                        folders::write_private(&dir.join(format!("{kind}.json")), json.as_bytes());
                }
            }
            listener.on_event(json)
        }
        Err(error) => tracing::warn!(%error, "an event could not be written"),
    }
}

/// The themes other programs keep, as they are now; what could not be
/// read goes to the log.
fn followed_themes(
    (themes, problems): (Vec<mothrix_core::theme::Palette>, Vec<String>),
) -> Vec<mothrix_core::theme::Palette> {
    for problem in problems {
        tracing::warn!(%problem, "a followed theme");
    }
    themes
}

fn config_file() -> Option<PathBuf> {
    Paths::for_profile("default")
        .ok()
        .map(|paths| paths.config_file)
}

/// The accounts' task: start them, then hand updates to the view and
/// the app's requests to the accounts, until the app goes.
async fn run(
    listener: Arc<dyn Listener>,
    requests: Requests,
    mut incoming: mpsc::UnboundedReceiver<Request>,
) {
    // `read`: a config with a mistake in it is not taken for an empty one
    // (nor saved over: `Effect::SaveConfig` reads it again).
    let read = config_file().map_or(Ok(Config::default()), |file| Config::read(&file));
    let broken = read.as_ref().err().map(mothrix_core::config::unusable);
    let config = read.unwrap_or_default();
    let _ = std::fs::remove_dir_all(folders::uploads());
    // The attachments opened more than a day ago go, and the folders
    // they and the drafts lie in are the owner's alone: they are there
    // decrypted, and nothing else deletes them. For the iPhone app and
    // the desktop's engine alike (both start here). A day, never less:
    // a file handed to Quick Look or the share sheet is still shown.
    folders::keep_private();
    // Not while a short-lived client of this process is on the stores (a
    // notification's Reply still being sent when the app is opened): the
    // accounts wait for its turn to end, and `respond` looks for them
    // again once it has the turn.
    let turn = alone().await;
    let (clients, problems) = restore_accounts(&config, broken.is_none()).await;
    drop(turn);
    let (mut accounts, list) = accounts::spawn(clients);
    let mut view = View::new(list, problems, &config);
    if let Some(said) = &broken {
        view.say(said);
    }
    view.set_emoji_usage(mothrix_core::emoji::Usage::load());
    view.set_drafts(load_drafts());
    view.set_reminders(load_reminders());
    if DESKTOP.load(std::sync::atomic::Ordering::Relaxed) {
        view.on_desktop();
        view.follow_themes(followed_themes(mothrix_core::theme_files::all()));
        // Omarchy or a desktop's theming sets another theme: its colours
        // follow, as in the terminal.
        let to_view = requests.clone();
        tokio::spawn(mothrix_core::theme_files::watch(move |themes| {
            to_view
                .0
                .send(Request::Themes(followed_themes(themes)))
                .is_ok()
        }));
        // Spelling as in the terminal: its dictionaries, its ignored words.
        if let Some(file) = config_file() {
            let file = mothrix_core::checking::words_file(&file);
            view.set_ignored_words(mothrix_core::checking::read_words(&file));
        }
        load_spelling(config.prefs.dictionaries(), &requests);
    }
    let mut pausing = Pausing::default();
    let mut responding = Responding::default();
    // Sign-ins and removals under way: they work on the stores too.
    let mut busy = 0usize;
    let mut grammar = GrammarClient::default();
    loop {
        if responding.pauses() {
            accounts.pause();
        }
        for respond in responding.begin(accounts.pausing() && !accounts.paused()) {
            // Dropped at the end of the task, or here where there is none.
            let responded = Responded(requests.clone());
            match accounts.client_of(&respond.room) {
                // In a task: the server may take its time.
                Some((client, room_id)) => {
                    let paused = Arc::clone(&responding.paused);
                    tokio::spawn(respond_with(
                        client.clone(),
                        room_id.to_owned(),
                        respond,
                        paused,
                        responded,
                    ));
                }
                None => {
                    let _ = respond
                        .done
                        .send(Err(anyhow::anyhow!("the room's account is not signed in")));
                }
            }
        }
        if !pausing.is_empty() && !responding.pause && accounts.paused() && busy == 0 {
            tracing::info!("paused: no account syncs");
            pausing.answer();
        }
        // Effects can lead to more (signing out saves the config).
        loop {
            let effects = view.take_effects();
            if effects.is_empty() {
                break;
            }
            for effect in effects {
                if matches!(effect, Effect::SignIn(_) | Effect::Remove(_)) {
                    busy += 1;
                }
                carry_out(
                    effect,
                    &mut view,
                    &mut accounts,
                    &*listener,
                    &requests,
                    &mut grammar,
                );
            }
        }
        // Sections changed here go to the accounts that keep them.
        accounts.sync_sections(&mut view);
        view.retry_avatars();
        let later = view.take_commands();
        send_all(&mut accounts, &view, later);
        // Reminders that came due are said, once each. This and the
        // timer below read the reminders and the clock, no store: they
        // need not wait while the accounts are paused.
        view.tell_reminders();
        for event in view.take_events() {
            emit(&*listener, &event);
        }
        // A chat read a moment ago leaves the unread ones when its time
        // is up: the list is told again then.
        let lingering = view.lingering_until();
        // A reminder due, or a picture to ask for again: the round after
        // the wait does it.
        let wake = view
            .reminder_wait()
            .into_iter()
            .chain(view.avatars_wait())
            .min();
        tokio::select! {
            () = tokio::time::sleep(wake.unwrap_or_default()), if wake.is_some() => {}
            Some((id, update)) = accounts.updates.recv() => accounts.deliver(&mut view, id, update),
            () = tokio::time::sleep_until(
                lingering.map_or_else(tokio::time::Instant::now, Into::into)
            ), if lingering.is_some() => {}
            request = incoming.recv() => {
                let Some(request) = request else { break };
                let commands = match request {
                    Request::Snapshot => {
                        emit(&*listener, &view::Event::Snapshot {
                            snapshot: Box::new(view.snapshot()),
                        });
                        Vec::new()
                    }
                    Request::Act(action, place) => view.act_in(action, &place),
                    Request::Focus(focused) => {
                        tracing::info!(focused, "the app is in the front, or not");
                        if focused {
                            responding.resume();
                            accounts.resume();
                            // Whoever still waits for the pause waits
                            // for nothing now: the accounts sync again,
                            // as the app in the front wants them to.
                            pausing.answer();
                        }
                        view.focus(focused);
                        Vec::new()
                    }
                    Request::Pause(done) => {
                        tracing::info!("the app goes to the background: pausing");
                        responding.pause();
                        pausing.wait(done);
                        Vec::new()
                    }
                    Request::Clicked(room) => view.notification_clicked(room),
                    Request::Themes(themes) => {
                        view.follow_themes(themes);
                        Vec::new()
                    }
                    Request::Speller(loaded) => {
                        view.dictionaries_loaded(loaded);
                        Vec::new()
                    }
                    Request::Grammar { text, result } => {
                        view.grammar_result(text, result);
                        Vec::new()
                    }
                    Request::SignIn(event) => {
                        if matches!(event, mothrix_core::accounts::SignInEvent::Done { .. }) {
                            busy = busy.saturating_sub(1);
                        }
                        finish_sign_in(event, &mut view, &mut accounts);
                        Vec::new()
                    }
                    Request::Removed { profile, result } => {
                        busy = busy.saturating_sub(1);
                        view.removed(&profile, result);
                        Vec::new()
                    }
                    Request::Respond { room, text, thread, until, done } => {
                        responding.waiting.push(Respond { room, text, thread, until, done });
                        Vec::new()
                    }
                    Request::Responded => {
                        responding.ended();
                        Vec::new()
                    }
                };
                send_all(&mut accounts, &view, commands);
            }
        }
    }
}

fn send_all(accounts: &mut Accounts, view: &View, commands: Vec<Command>) {
    for command in commands {
        accounts.send(view, command);
    }
}

/// The HTTP client LanguageTool is asked with, through the proxy the
/// config file names now: made again only when that changed, so that
/// its connections are kept from one check to the next.
#[derive(Default)]
struct GrammarClient(Option<(Option<String>, matrix_sdk::reqwest::Client)>);

impl GrammarClient {
    fn get(&mut self) -> matrix_sdk::reqwest::Client {
        let file = config_file();
        // The proxy named; none where the file cannot be read (the
        // client then reaches nothing).
        let proxy = file
            .as_deref()
            .and_then(|file| Config::read(file).ok())
            .map(|config| config.prefs.proxy);
        match &self.0 {
            Some((made_for, client)) if *made_for == proxy => client.clone(),
            _ => {
                let client = file
                    .map(|file| Config::http_client_at(&file))
                    .unwrap_or_default();
                self.0 = Some((proxy, client.clone()));
                client
            }
        }
    }
}

fn carry_out(
    effect: Effect,
    view: &mut View,
    accounts: &mut Accounts,
    listener: &dyn Listener,
    requests: &Requests,
    grammar: &mut GrammarClient,
) {
    match effect {
        Effect::SaveConfig => {
            // Never over a file that cannot be read as a config.
            if let Some(file) = config_file()
                && let Ok(config) = Config::read(&file)
                && let Err(error) = (Config {
                    theme: view.theme_name().to_owned(),
                    ..config.with_shown(view.shown())
                })
                .save(&file)
            {
                tracing::warn!(%error, "could not save the config");
            }
        }
        // The app decides: in the foreground a banner, in the background
        // the push does it.
        Effect::Notify { room, title, body } => {
            emit(
                listener,
                &view::Event::Notify {
                    room,
                    title: cleaned::shown(title),
                    body: cleaned::shown(body),
                },
            );
        }
        Effect::SignIn(request) => {
            let requests = requests.clone();
            // Browser sign-in (SSO) is not there yet in the app: always
            // with the password.
            mothrix_core::accounts::start_sign_in(request, false, move |event| {
                requests.ask(Request::SignIn(event));
            });
        }
        Effect::SignOut(account) => {
            accounts.sign_out(view, account);
        }
        Effect::Remove(profile) => {
            // In a task: its session is signed out on the server, which
            // may take its time.
            let removal = accounts.remove_left_out(&profile);
            let requests = requests.clone();
            tokio::spawn(async move {
                let result = removal.await.map_err(|error| format!("{error:#}"));
                requests.ask(Request::Removed { profile, result });
            });
        }
        Effect::Upload {
            into,
            name,
            data,
            caption,
        } => match keep_upload(&name, &data) {
            Ok(path) => accounts.send(
                view,
                Command::SendFile {
                    into,
                    path: path.display().to_string(),
                    caption,
                },
            ),
            Err(error) => {
                tracing::warn!(%error, "could not keep the file to send");
                view.say(&format!("Not sent: the file could not be kept ({error})."));
            }
        },
        Effect::UsedEmoji(emoji) => mothrix_core::emoji::Usage::store(&emoji),
        Effect::Drafts(drafts) => store_drafts(&drafts),
        Effect::Reminders(reminders) => store_reminders(&reminders),
        // The iPhone has its own spelling, and no dictionaries.
        Effect::LoadSpelling(languages) => {
            if DESKTOP.load(std::sync::atomic::Ordering::Relaxed) {
                load_spelling(languages, requests);
            }
        }
        Effect::CheckGrammar(request) => {
            let http = grammar.get();
            let requests = requests.clone();
            tokio::spawn(async move {
                let result = request.send(&http).await;
                requests.ask(Request::Grammar {
                    text: request.text,
                    result,
                });
            });
        }
        Effect::IgnoreWord(word) => remember_word(&word),
    }
}

/// Keep `word` in the file of words never marked (the terminal's).
fn remember_word(word: &str) {
    let Some(file) = config_file() else { return };
    let file = mothrix_core::checking::words_file(&file);
    if let Err(error) = mothrix_core::checking::remember_word(&file, word) {
        tracing::warn!(%error, "could not keep an ignored word");
    }
}

/// Load the dictionaries of `languages` in the background (German is
/// large); they come back as [`Request::Speller`].
fn load_spelling(languages: Vec<String>, requests: &Requests) {
    let requests = requests.clone();
    tokio::task::spawn_blocking(move || {
        let loaded = mothrix_core::checking::load(languages);
        if let Some(problem) = &loaded.problem {
            tracing::warn!(%problem, "a dictionary could not be loaded");
        }
        requests.ask(Request::Speller(loaded));
    });
}

/// The file the app read, on disk under its own name, for sending.
fn keep_upload(name: &str, data: &str) -> anyhow::Result<PathBuf> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(data)?;
    // Only the last part of the name, and nothing a path could be made of.
    let name: String = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    let name = match name.trim_start_matches('.') {
        "" => "file".to_owned(),
        name => name.to_owned(),
    };
    // A folder per upload: two files of the same name do not meet.
    let dir = folders::uploads().join(format!(
        "{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|time| time.as_nanos())
            .unwrap_or_default()
    ));
    folders::private_dir(&dir)?;
    let path = dir.join(name);
    folders::write_private(&path, &bytes)?;
    Ok(path)
}

fn finish_sign_in(
    event: mothrix_core::accounts::SignInEvent,
    view: &mut View,
    accounts: &mut Accounts,
) {
    use mothrix_core::accounts::SignInEvent;
    match event {
        SignInEvent::Progress(line) => view.sign_in_progress(line),
        SignInEvent::Done {
            profile,
            label,
            result,
        } => {
            let signed_in = result.is_ok();
            view.sign_in_done(result.map(|client| accounts.signed_in(profile, label, client)));
            // The sign-in's own line about it goes away with the form.
            if signed_in
                && mothrix_core::store_key::given().is_none()
                && !DESKTOP.load(std::sync::atomic::Ordering::Relaxed)
            {
                view.say(
                    "Signed in, but the Keychain gave no passphrase: this account's \
                     encryption keys are kept without one on this phone.",
                );
            }
        }
    }
}

/// Every signed-in account, in the config's order. One that cannot start
/// is left out and named. While the config file cannot be read
/// (`config_read` false), none can start, and none is offered for
/// removal: it may be fine.
async fn restore_accounts(
    config: &Config,
    config_read: bool,
) -> (Vec<(String, matrix_sdk::Client)>, Vec<view::Problem>) {
    let mut profiles = matrix::account::signed_in_profiles();
    config.order_profiles(&mut profiles);
    let (clients, problems) = mothrix_core::accounts::restore_all(profiles).await;
    let problems = problems
        .into_iter()
        .map(|(profile, error)| view::Problem {
            text: format!("{profile}: {error:#}"),
            profile,
            removable: config_read,
        })
        .collect();
    (clients, problems)
}

/// Where the screens' drafts are kept (the terminal keeps its own with
/// its state): private, as what is not sent is.
fn drafts_file() -> Option<std::path::PathBuf> {
    Some(folders::data()?.join("screens-drafts.json"))
}

fn load_drafts() -> mothrix_core::drafts::Drafts {
    drafts_file()
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Where the screens' reminders are kept (the terminal keeps its own
/// with its state): which messages and when, none of their words;
/// private all the same, as it says with whom one talks.
fn reminders_file() -> Option<std::path::PathBuf> {
    Some(folders::data()?.join("screens-reminders.json"))
}

/// What the file has of reminders: none where there is no file, or
/// where it is damaged.
fn load_reminders() -> mothrix_core::reminders::Reminders {
    reminders_file()
        .and_then(|file| std::fs::read(file).ok())
        .map(|bytes| mothrix_core::reminders::Reminders::read(&bytes))
        .unwrap_or_default()
}

fn store_reminders(reminders: &mothrix_core::reminders::Reminders) {
    let Some(file) = reminders_file() else { return };
    let saved = (|| {
        if let Some(dir) = file.parent() {
            folders::private_dir(dir)?;
        }
        let json = serde_json::to_vec(reminders).map_err(std::io::Error::other)?;
        folders::write_private(&file, &json)
    })();
    if let Err(error) = saved {
        tracing::warn!(%error, "could not keep the reminders");
    }
}

fn store_drafts(drafts: &mothrix_core::drafts::Drafts) {
    let Some(file) = drafts_file() else { return };
    let saved = (|| {
        if let Some(dir) = file.parent() {
            folders::private_dir(dir)?;
        }
        let json = serde_json::to_vec(drafts).map_err(std::io::Error::other)?;
        folders::write_private(&file, &json)
    })();
    if let Err(error) = saved {
        tracing::warn!(%error, "could not keep the drafts");
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn free() -> bool {
        ONE_CLIENT.try_lock().is_ok()
    }

    #[test]
    fn who_waits_for_the_pause_is_answered_once_and_waits_no_longer() {
        let mut pausing = Pausing::default();
        let (done, paused) = std::sync::mpsc::channel();
        pausing.wait(done);
        assert!(!pausing.is_empty());
        assert!(paused.try_recv().is_err());
        // As when the accounts have stopped, or the app came to the
        // front before they had: `pause` returns, without its time out.
        pausing.answer();
        assert_eq!(paused.recv_timeout(Duration::from_millis(10)), Ok(()));
        assert!(pausing.is_empty());
    }

    #[test]
    fn a_pause_waits_for_the_answers_under_way_and_an_answer_for_the_pause() {
        let answer = || {
            let (done, _) = std::sync::mpsc::channel();
            Respond {
                room: RoomKey::from("!a:x"),
                text: None,
                thread: None,
                until: std::time::Instant::now(),
                done,
            }
        };
        let paused =
            |responding: &Responding| responding.paused.load(std::sync::atomic::Ordering::SeqCst);
        let mut responding = Responding::default();
        responding.pause();
        assert!(responding.pauses());
        assert!(!responding.pauses(), "once for each pause");
        assert!(paused(&responding));
        // The accounts are still closing their stores: not yet.
        responding.waiting.push(answer());
        assert!(responding.begin(true).is_empty());
        // Closed: two answers begin, and the pause after the first waits
        // for the second.
        responding.waiting.push(answer());
        assert_eq!(responding.begin(false).len(), 2);
        responding.ended();
        responding.pause();
        assert!(!responding.pauses());
        responding.ended();
        assert!(responding.pauses());
        // The app in front before the answer is over: no pause comes late.
        responding.waiting.push(answer());
        assert_eq!(responding.begin(false).len(), 1);
        responding.pause();
        responding.resume();
        assert!(!paused(&responding));
        responding.ended();
        assert!(!responding.pauses());
    }

    #[test]
    fn the_log_has_nothing_of_an_event_that_carries_a_secret() {
        let key = r#"{"type":"recovery_key","key":"EsTc 1234 5678"}"#;
        assert_eq!(kind_of(key), "recovery_key");
        let logged = log_start(&kind_of(key), key);
        assert!(
            logged.contains("recovery_key") && !logged.contains("EsTc"),
            "{logged}"
        );
        // Any other begins as it is, cut between characters.
        let long = format!(r#"{{"type":"notice","text":"{}"}}"#, "ü".repeat(200));
        let logged = log_start(&kind_of(&long), &long);
        assert!(logged.starts_with(r#"{"type":"notice""#));
        assert_eq!(logged.chars().count(), 120);
        // What says no kind is not logged either.
        assert!(!log_start(&kind_of("{\"key\":\"x\"}"), "{\"key\":\"x\"}").contains('x'));
        // Nor what gives back a message box with the recovery key typed
        // into it, of whatever kind, nor is it kept in debug/.
        for typed in [
            r#"{"type":"checked","asked":3,"text":"/recover EsTc 1234","marks":[]}"#,
            r#"{"type":"mentions","asked":4,"text":"/RECOVER EsTc 1234 @a","cursor":21,"start":19,"members":[]}"#,
            r#"{"type":"formatted","asked":5,"text":"  /recover EsTc 1234","start":0,"end":0}"#,
            r#"{"type":"not_sent","room":"!a","thread":null,"text":"/recover EsTc 1234"}"#,
        ] {
            let kind = kind_of(typed);
            assert!(not_written_down(&kind, typed), "{typed}");
            let logged = log_start(&kind, typed);
            assert!(!logged.contains("EsTc"), "{logged}");
        }
        // A message that speaks of it is the message, as the box reads it.
        let told = r#"{"type":"checked","asked":3,"text":"use /recover EsTc","marks":[]}"#;
        assert!(!not_written_down(&kind_of(told), told));
    }

    #[test]
    fn a_turn_not_free_in_time_is_not_taken() {
        let held = std::thread::spawn(|| {
            let _alone = one_client();
            std::thread::sleep(Duration::from_millis(300));
        });
        std::thread::sleep(Duration::from_millis(50));
        assert!(one_client_within(Duration::from_millis(60)).is_none());
        held.join().unwrap();
        // Other tests take turns too.
        assert!(one_client_within(Duration::from_secs(10)).is_some());
    }

    #[test]
    fn a_notification_s_action_waits_no_longer_than_its_turn() {
        // An earlier answer holds the turn: this one gives up when its
        // own time is over, without opening a store after it.
        let _earlier = one_client();
        let started = std::time::Instant::now();
        let refused = respond_within(
            Duration::from_millis(60),
            "/nonexistent/mothrix".into(),
            "!a:x".into(),
            Some("hi".into()),
            None,
        )
        .unwrap_err();
        assert!(refused.to_string().contains("took the time"), "{refused}");
        assert!(started.elapsed() < Duration::from_secs(2));
        // The app's run loop, held up: its answer is waited for until
        // the turn is over, not for ever.
        let (busy, answer) = std::sync::mpsc::channel::<anyhow::Result<()>>();
        let until = std::time::Instant::now() + Duration::from_millis(40);
        let late = answered_by(&answer, until).unwrap().unwrap_err();
        assert!(late.to_string().contains("in time"), "{late}");
        busy.send(Ok(())).unwrap();
        assert!(answered_by(&answer, until).unwrap().is_ok());
        // An app that went without answering: `respond` goes on alone.
        drop(busy);
        assert!(answered_by(&answer, until).is_none());
    }

    #[test]
    fn a_short_lived_client_s_work_is_given_up_after_its_time() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        // A server that never answers (or the SDK trying it again and
        // again): the turn ends all the same.
        let short = std::time::Duration::from_millis(30);
        let never = within(short, std::future::pending::<anyhow::Result<()>>());
        let error = runtime.block_on(never).unwrap_err();
        assert!(error.to_string().contains("in time"), "{error}");
        let soon = within(TURN, async {
            tokio::time::sleep(short).await;
            Ok(7)
        });
        assert_eq!(runtime.block_on(soon).unwrap(), 7);
        // Short enough for someone waiting for the app to come up.
        assert!(TURN <= std::time::Duration::from_secs(30));
    }

    fn wait_until(what: impl Fn() -> bool) {
        for _ in 0..200 {
            if what() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("waited two seconds in vain");
    }

    /// The scenario of the app opened while a notification's Reply is
    /// being sent: the accounts' task gets its turn only when the
    /// short-lived client is done, and keeps others out until it lets go.
    #[test]
    fn the_accounts_wait_for_a_short_lived_client_and_keep_others_out() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let answering = one_client();
        let (got, turn) = std::sync::mpsc::channel();
        runtime.spawn(async move {
            let turn = alone().await;
            let _ = got.send(turn);
        });
        assert!(
            turn.recv_timeout(Duration::from_millis(200)).is_err(),
            "started on the stores beside a short-lived client"
        );
        drop(answering);
        let held = turn.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(!free());
        drop(held);
        wait_until(free);
    }

    #[test]
    fn an_invitation_s_notification_says_that_it_is_one() {
        let found = |invitation| mothrix_core::push::Notification {
            room_name: "Party".into(),
            sender: "Amy".into(),
            body: "invited you".into(),
            invitation,
            ..Default::default()
        };
        let content = NotificationContent::of(found(true), "work", "!party:x");
        assert!(content.invitation);
        assert_eq!(content.room, "work/!party:x");
        assert_eq!(
            (content.title.as_str(), content.subtitle.as_str()),
            ("Party", "Amy")
        );
        assert!(!NotificationContent::of(found(false), "default", "!a:x").invitation);
    }
}

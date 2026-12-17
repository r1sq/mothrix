// SPDX-License-Identifier: MPL-2.0

//! An account's files on this computer, and getting a client for them.
//! A profile's folder ([`Paths`]) holds the session file (the access
//! token, and where the store's passphrase is), the SDK's store and the
//! log; this module reads and writes them, keeps other mothrix processes
//! away from a profile in use (its lock), signs in and out, and hands
//! back a [`Client`] that [`super::spawn`] then runs.

use std::{path::PathBuf, time::Duration};

use anyhow::{Context, Result, anyhow, bail};
use matrix_sdk::{
    Client,
    authentication::matrix::MatrixSession,
    encryption::{BackupDownloadStrategy, EncryptionSettings},
    ruma::api::client::session::get_login_types::v3::LoginType,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::media::open_with_desktop;

#[derive(Clone, Debug)]
pub struct Paths {
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
}

impl Paths {
    pub fn for_profile(profile: &str) -> Result<Self> {
        let config = crate::folders::config().context("no config directory on this system")?;
        let data = crate::folders::data().context("no data directory on this system")?;
        Ok(Self {
            config_file: config.join("config.toml"),
            data_dir: data.join(profile),
        })
    }

    fn session_file(&self) -> PathBuf {
        self.data_dir.join("session.json")
    }

    fn store_dir(&self) -> PathBuf {
        self.data_dir.join("store")
    }

    pub fn log_file(&self) -> PathBuf {
        self.data_dir.join("mothrix.log")
    }
}

/// The profiles that hold a signed-in account, "default" first.
pub fn signed_in_profiles() -> Vec<String> {
    let Some(data) = crate::folders::data() else {
        return Vec::new();
    };
    let mut profiles: Vec<String> = std::fs::read_dir(data)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().join("session.json").is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    profiles.sort_by_key(|profile| (profile != "default", profile.to_lowercase()));
    profiles
}

/// Whether a profile holds an account: its session file is there. Also
/// one that cannot be read counts (damaged, or a later mothrix's): the
/// store beside it holds that account's keys, and "no account here"
/// would let a sign-in delete them.
pub fn has_session(paths: &Paths) -> bool {
    paths.session_file().exists()
}

/// The Matrix id a profile is signed in as, read from its session file;
/// none also when the file cannot be read ([`has_session`] says whether
/// there is an account).
pub fn signed_in_as(paths: &Paths) -> Option<String> {
    let stored: StoredSession =
        serde_json::from_slice(&std::fs::read(paths.session_file()).ok()?).ok()?;
    Some(stored.session.meta.user_id.to_string())
}

#[derive(Serialize, Deserialize)]
struct StoredSession {
    homeserver: String,
    session: MatrixSession,
    /// Where the passphrase of the store is ([`crate::store_key`]); none
    /// for a store that is not encrypted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    store_key: Option<String>,
}

/// The name this process takes the SDK's cross-process store locks under,
/// when it shares account stores with another process (see
/// [`share_stores`]).
static SHARED_AS: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// This process shares the account stores with another one that runs at
/// the same time: the iOS app and its notification extension, each under
/// its own `holder` name ("app", "nse"). Instead of mothrix's own lock,
/// which keeps a second process out, the SDK's cross-process locks take
/// turns on the store and its encryption keys. Call it before the first
/// account starts; only the first call counts.
pub fn share_stores(holder: &str) {
    let _ = SHARED_AS.set(holder.to_owned());
}

/// The profiles this process holds, each with its open, locked file.
static HELD: std::sync::Mutex<Vec<(PathBuf, std::fs::File)>> = std::sync::Mutex::new(Vec::new());

/// The lock's file in a profile's folder.
const LOCK: &str = "lock";

/// Delete what a profile keeps on this computer: session, store, log.
/// Its lock file stays (empty, in an otherwise empty folder): the lock is
/// on the file, and with the file gone this process would go on holding
/// nothing while another one locks a new file and opens the same account.
fn forget(paths: &Paths) -> std::io::Result<()> {
    if SHARED_AS.get().is_none() {
        crate::store_key::remove(&paths.data_dir);
    }
    let entries = match std::fs::read_dir(&paths.data_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        if entry.file_name() == LOCK {
            continue;
        }
        if entry.file_type()?.is_dir() {
            std::fs::remove_dir_all(entry.path())?;
        } else {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// Let go of a profile this process no longer uses (signed out, or the
/// sign-in failed), so that another mothrix can take it.
fn release(paths: &Paths) {
    let path = paths.data_dir.join(LOCK);
    HELD.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .retain(|(known, _)| *known != path);
}

/// Whether this process holds a profile ([`hold`]).
fn holds(paths: &Paths) -> bool {
    let path = paths.data_dir.join(LOCK);
    HELD.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
        .any(|(known, _)| *known == path)
}

/// Whether this process is signing in to a profile now: it holds it,
/// and no session is written there yet.
pub fn signing_in(paths: &Paths) -> bool {
    holds(paths) && !has_session(paths)
}

/// Keep other mothrix processes away from a profile while this one uses
/// it: two at once on one store would mix up its encryption keys. Held
/// until the process ends. Not when stores are shared ([`share_stores`]).
fn hold(paths: &Paths) -> Result<()> {
    take(paths, true)
}

/// [`hold`], or the reason why not; `again`: a profile this process
/// holds already is fine (else refused, as for a second sign-in there).
fn take(paths: &Paths, again: bool) -> Result<()> {
    if SHARED_AS.get().is_some() {
        return Ok(());
    }
    let mut held = HELD.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let path = paths.data_dir.join(LOCK);
    if held.iter().any(|(known, _)| *known == path) {
        if again {
            return Ok(());
        }
        bail!("a sign-in to this account's name is under way here already");
    }
    crate::folders::private_dir(&paths.data_dir)?;
    let file = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .with_context(|| format!("could not open {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => {
            held.push((path, file));
            Ok(())
        }
        Err(std::fs::TryLockError::WouldBlock) => {
            bail!("another mothrix is running with this account; close it first")
        }
        Err(std::fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

async fn build_client(paths: &Paths, homeserver: &str, passphrase: Option<&str>) -> Result<Client> {
    let store = paths.store_dir();
    let builder = Client::builder()
        .with_encryption_settings(EncryptionSettings {
            auto_enable_cross_signing: true,
            auto_enable_backups: true,
            // Fetch room keys from the server-side backup lazily, when a
            // message fails to decrypt (what Element X does).
            backup_download_strategy: BackupDownloadStrategy::AfterDecryptionFailure,
        })
        // In-thread replies stay out of the room's own conversation and
        // are read in a thread view.
        .with_threading_support(matrix_sdk::ThreadingSupport::Enabled {
            with_subscriptions: false,
        })
        .sqlite_store(&store, passphrase);
    let builder = match SHARED_AS.get() {
        Some(holder) => builder.cross_process_store_config(
            matrix_sdk::cross_process_lock::CrossProcessLockConfig::multi_process(holder.clone()),
        ),
        None => builder,
    };
    // Networks without a direct way out (school labs) have a proxy.
    let builder =
        builder.http_client(crate::config::Config::read(&paths.config_file)?.matrix_http_client()?);

    let homeserver = homeserver.trim();
    let builder = if homeserver.starts_with("http://") || homeserver.starts_with("https://") {
        builder.homeserver_url(homeserver)
    } else {
        builder.server_name_or_homeserver_url(homeserver)
    };

    builder
        .build()
        .await
        .with_context(|| format!("could not reach homeserver '{homeserver}'"))
}

/// With shared stores ([`share_stores`]): take turns on the encryption
/// store with the other process. Only once the client has a session: the
/// encryption machine does not exist before.
async fn share_encryption_store(client: &Client) -> Result<()> {
    if let Some(holder) = SHARED_AS.get() {
        client
            .encryption()
            .enable_cross_process_store_lock(holder.clone())
            .await
            .context("could not share the encryption store")?;
    }
    Ok(())
}

fn save_session(paths: &Paths, client: &Client, store_key: Option<String>) -> Result<()> {
    let session = client
        .matrix_auth()
        .session()
        .context("login produced no session")?;
    let stored = StoredSession {
        homeserver: client.homeserver().to_string(),
        session,
        store_key,
    };
    crate::folders::private_dir(&paths.data_dir)?;
    // The file holds the access token: owner-only.
    crate::folders::write_private(&paths.session_file(), &serde_json::to_vec_pretty(&stored)?)?;
    Ok(())
}

/// Restore the saved session, if there is one.
pub async fn restore(paths: &Paths) -> Result<Option<Client>> {
    let file = paths.session_file();
    if !file.exists() {
        return Ok(None);
    }
    let stored: StoredSession = serde_json::from_slice(&std::fs::read(&file)?)
        .with_context(|| format!("the session file ({}) cannot be read", file.display()))?;
    let held_before = holds(paths);
    hold(paths)?;
    let restored = restore_held(paths, stored).await;
    // An account that did not start is not in use here: another mothrix
    // (one that reaches the keyring, say) may take it.
    if restored.is_err() && !held_before {
        release(paths);
    }
    restored.map(Some)
}

/// [`restore`], with the profile's lock held.
async fn restore_held(paths: &Paths, stored: StoredSession) -> Result<Client> {
    let passphrase = match stored.store_key.as_deref() {
        Some(crate::store_key::IN_KEYRING) => {
            let data_dir = paths.data_dir.clone();
            // Asking the keyring waits for another program.
            Some(tokio::task::spawn_blocking(move || crate::store_key::fetch(&data_dir)).await??)
        }
        Some(crate::store_key::FROM_APP) => Some(
            crate::store_key::given()
                .context(
                    "this account's store is locked with the app's passphrase, which the \
                     Keychain did not give out",
                )?
                .to_owned(),
        ),
        Some(other) => {
            bail!("this account's store is locked in a way this mothrix does not know ({other})")
        }
        None => None,
    };
    let client = build_client(paths, &stored.homeserver, passphrase.as_deref()).await?;
    client
        .restore_session(stored.session)
        .await
        .context("could not restore the saved session")?;
    share_encryption_store(&client).await?;
    Ok(client)
}

/// Sign a running account out and delete what it kept on this computer.
pub async fn sign_out(client: Client, paths: Paths) {
    // Not for as long as an unreachable server lets us wait: quitting
    // meanwhile would leave the account on the disk, back at the next
    // start.
    let _ = tokio::time::timeout(SIGN_OUT_WAIT, client.matrix_auth().logout()).await;
    // The client first: it has the store's files open.
    drop(client);
    let _ = forget(&paths);
    release(&paths);
}

/// Sign the device out on the server and remove the saved session and
/// local store. Not while another mothrix runs with the account: that one
/// would go on with files that are gone, still signed in.
///
/// The files go whatever the server says. When the device could not be
/// signed out there, `Some` says so, for the user: the device stays in
/// the account's list, and a phone's pusher goes on sending it
/// notifications, until its session is removed from another device.
pub async fn logout(paths: &Paths) -> Result<Option<String>> {
    if !paths.data_dir.exists() {
        return Ok(None);
    }
    hold(paths)?;
    let stored = std::fs::read(paths.session_file())
        .ok()
        .and_then(|bytes| serde_json::from_slice::<StoredSession>(&bytes).ok());
    let left = match stored {
        Some(stored) => sign_out_on_server(paths, stored).await.err(),
        // A session file that cannot be read has no token to go by.
        None if has_session(paths) => Some(anyhow!("its session file cannot be read")),
        None => None,
    };
    let forgotten = forget(paths);
    release(paths);
    forgotten?;
    Ok(left.map(|why| {
        format!(
            "The device is still signed in on the server ({why:#}): remove its session from \
             another device of the account."
        )
    }))
}

/// How long a sign-out waits for the server: quitting meanwhile would
/// leave the account on the disk, back at the next start.
const SIGN_OUT_WAIT: Duration = Duration::from_secs(15);

/// Sign the device of a saved session out on its server: through the SDK
/// where the store still opens, else with the session file's access token
/// alone. An account is mostly removed this way because its store does
/// not open (a passphrase the keyring or the Keychain lost, a damaged
/// file), and its device and pusher would else stay on the server.
async fn sign_out_on_server(paths: &Paths, stored: StoredSession) -> Result<()> {
    let homeserver = stored.homeserver.clone();
    let token = stored.session.tokens.access_token.clone();
    match restore_held(paths, stored).await {
        Ok(client) => {
            // (The client goes with this arm: it has the store's files
            // open, which are deleted next.)
            match tokio::time::timeout(SIGN_OUT_WAIT, client.matrix_auth().logout()).await {
                Ok(Ok(_)) => Ok(()),
                Ok(Err(error)) => Err(anyhow!("the server did not take the sign-out: {error}")),
                Err(_) => bail!("the server did not answer"),
            }
        }
        Err(_) => {
            let client = crate::config::Config::http_client_at(&paths.config_file);
            let request = logout_request(&client, &homeserver, &token)?;
            // Without the request's address in the words: the user knows
            // the server, and nothing of a request belongs in a notice.
            let response = client.execute(request).await.map_err(|error| {
                anyhow!("the server could not be reached: {}", error.without_url())
            })?;
            let status = response.status().as_u16();
            logout_answer(status, &response.text().await.unwrap_or_default())
        }
    }
}

/// The request that signs a device out with its access token alone
/// (`POST /_matrix/client/v3/logout`; the server removes the device's
/// pushers with it), for the homeserver of a session file. With a time
/// limit, and for `client` to send: the one that goes through the
/// proxies ([`crate::config::Config::http_client_at`]). The token is in
/// its header only, never in the address, which errors and logs name.
fn logout_request(
    client: &matrix_sdk::reqwest::Client,
    homeserver: &str,
    access_token: &str,
) -> Result<matrix_sdk::reqwest::Request> {
    let homeserver = homeserver.trim().trim_end_matches('/');
    if !(homeserver.starts_with("https://") || homeserver.starts_with("http://")) {
        bail!("the session file names no homeserver address");
    }
    Ok(client
        .post(format!("{homeserver}/_matrix/client/v3/logout"))
        .bearer_auth(access_token)
        .header("Content-Type", "application/json")
        .body("{}")
        .timeout(SIGN_OUT_WAIT)
        .build()?)
}

/// What the server's answer to [`logout_request`] means. A token it no
/// longer knows is a device that is signed out already; one that only
/// ran out (`soft_logout`) is still a device of the account.
fn logout_answer(status: u16, body: &str) -> Result<()> {
    if (200..300).contains(&status) {
        return Ok(());
    }
    let body: Value = serde_json::from_str(body).unwrap_or_default();
    let gone = status == 401
        && body["errcode"] == "M_UNKNOWN_TOKEN"
        && body["soft_logout"].as_bool() != Some(true);
    if gone {
        return Ok(());
    }
    bail!("the server answered {status}")
}

// ---------------------------------------------------------------------------
// Signing in (`mothrix login` asks in the terminal, the apps hand it over)
// ---------------------------------------------------------------------------

fn prompt(label: &str) -> Result<String> {
    use std::io::Write;
    print!("{label}");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_owned())
}

/// The server part of a Matrix ID (`@you:server`), or the input itself
/// when it is not one; trimmed either way.
pub(crate) fn server_from_input(input: &str) -> &str {
    let input = input.trim();
    match input.strip_prefix('@') {
        Some(rest) => rest
            .split_once(':')
            .map(|(_, server)| server)
            .unwrap_or(rest),
        None => input,
    }
}

pub struct LoginOptions {
    /// Homeserver name/URL or a full Matrix ID. Prompted for when `None`.
    pub server: Option<String>,
    pub user: Option<String>,
    /// Force password login even when the server offers browser login.
    pub password_login: bool,
}

pub async fn login(paths: &Paths, options: LoginOptions) -> Result<Client> {
    let input = match options.server {
        Some(server) => server,
        None => prompt("Homeserver or Matrix ID (e.g. matrix.org or @you:matrix.org): ")?,
    };
    let default_user = input.starts_with('@').then(|| input.clone());
    let user = options.user.or(default_user);
    sign_in(
        paths,
        &input,
        options.password_login,
        move || {
            let user = match user {
                Some(user) => user,
                None => prompt("Username or Matrix ID: ")?,
            };
            let password = match std::env::var("MOTHRIX_PASSWORD") {
                Ok(password) if !password.is_empty() => password,
                _ => rpassword::prompt_password("Password: ")?,
            };
            Ok((user, password))
        },
        // A line may hold the server's words (its address for signing in).
        |line| println!("{}", crate::message::for_terminal(&line)),
    )
    .await
}

/// Sign in to `server` (a homeserver name or URL, or a full Matrix ID) and
/// save the session under `paths`. Through the browser when the server
/// offers that, unless `password_login` asks for the password instead;
/// `credentials` is only called for a password sign-in. `say` gets the
/// lines the user should see, like the address to open.
pub async fn sign_in(
    paths: &Paths,
    server: &str,
    password_login: bool,
    credentials: impl FnOnce() -> Result<(String, String)>,
    say: impl Fn(String) + Clone + Send + Sync + 'static,
) -> Result<Client> {
    if server.trim().is_empty() {
        bail!("no homeserver given");
    }
    refuse_over_an_account(paths)?;
    // Before anything is touched: another mothrix may be signing in here.
    // A profile this process holds without an account in it is another
    // sign-in's under way, whose files a second one would delete.
    take(paths, false)?;
    // Again, now that nobody else can be at it.
    let signed_in = match refuse_over_an_account(paths) {
        Ok(()) => sign_in_held(paths, server, password_login, credentials, say).await,
        Err(error) => {
            release(paths);
            return Err(error);
        }
    };
    if signed_in.is_err() {
        // Nothing of a sign-in that failed stays, and the profile is free.
        let _ = forget(paths);
        release(paths);
    }
    signed_in
}

/// A sign-in starts with an empty folder and leaves one when it fails:
/// where there is a session file there is an account, whose store must
/// not go that way. Also when the file cannot be read: it says nothing
/// of whether the keys beside it are still wanted.
fn refuse_over_an_account(paths: &Paths) -> Result<()> {
    if has_session(paths) {
        bail!(
            "there is already an account in {} (if its session file is damaged, remove \
             the account first: `{}`)",
            paths.data_dir.display(),
            logout_command(paths)
        );
    }
    Ok(())
}

/// What to type to remove the account of these paths: its profile is
/// the folder's name, and only "default" goes without saying.
fn logout_command(paths: &Paths) -> String {
    match paths.data_dir.file_name().and_then(|name| name.to_str()) {
        Some(profile) if profile != "default" => format!("mothrix logout --profile {profile}"),
        _ => "mothrix logout".to_owned(),
    }
}

async fn sign_in_held(
    paths: &Paths,
    server: &str,
    password_login: bool,
    credentials: impl FnOnce() -> Result<(String, String)>,
    say: impl Fn(String) + Clone + Send + Sync + 'static,
) -> Result<Client> {
    // A previous half-finished login would leave a crypto store belonging to
    // another device behind; start clean.
    if paths.store_dir().exists() {
        std::fs::remove_dir_all(paths.store_dir())?;
    }
    // The store's passphrase: the one the app hands over (the iPhone's,
    // from its Keychain, where its extensions read it too), else one made
    // here and put into the system keyring, where there is one.
    let from_app = crate::store_key::given().map(str::to_owned);
    let passphrase = if from_app.is_some() {
        from_app.clone()
    } else if SHARED_AS.get().is_some() {
        // The iPhone app, whose Keychain gave no passphrase (it is
        // locked away, or could not be written): said, as it is said
        // of a desktop without a keyring.
        tracing::warn!("no passphrase from the app for the store");
        say(
            "The Keychain gave no passphrase: this account's encryption keys are kept \
             without one, protected by the phone's own file protection only."
                .to_owned(),
        );
        None
    } else {
        let data_dir = paths.data_dir.clone();
        match tokio::task::spawn_blocking(move || crate::store_key::create(&data_dir)).await? {
            Ok(passphrase) => Some(passphrase),
            Err(error) => {
                tracing::warn!(%error, "no keyring for the store's passphrase");
                say(
                    "No system keyring could be reached: this account's encryption keys are \
                     kept without a passphrase, protected by the file permissions only."
                        .to_owned(),
                );
                None
            }
        }
    };
    let client = build_client(paths, server_from_input(server), passphrase.as_deref()).await?;
    let flows = client
        .matrix_auth()
        .get_login_types()
        .await
        .context("the homeserver did not answer the login query")?
        .flows;
    let has_sso = flows.iter().any(|flow| matches!(flow, LoginType::Sso(_)));
    let has_password = flows
        .iter()
        .any(|flow| matches!(flow, LoginType::Password(_)));

    if has_sso && !(password_login && has_password) {
        say("This server signs you in through your browser (single sign-on).".to_owned());
        client
            .matrix_auth()
            .login_sso(move |url| async move {
                say(format!(
                    "Open this address in a browser on this computer and sign in: {url}"
                ));
                // Best effort; the address shown is the fallback.
                let _ = open_with_desktop(url.as_ref());
                say(format!(
                    "Waiting for the browser sign-in to finish… If no page opened: {url}"
                ));
                Ok(())
            })
            .initial_device_display_name("mothrix")
            .await
            .context("browser sign-in failed")?;
    } else if has_password {
        let (user, password) = credentials()?;
        client
            .matrix_auth()
            .login_username(&user, &password)
            .initial_device_display_name("mothrix")
            .await
            .context("password sign-in failed")?;
    } else {
        bail!(
            "this server offers neither browser (SSO) nor password login; \
             it probably requires the newer OAuth login, which mothrix does not support yet"
        );
    }

    let store_key = passphrase.map(|_| {
        if from_app.is_some() {
            crate::store_key::FROM_APP.to_owned()
        } else {
            crate::store_key::IN_KEYRING.to_owned()
        }
    });
    // The server has a new device now. If it cannot be kept here (a full
    // disk, the store), it is signed out again: nothing on this computer
    // would know it, and it would stay in the account's list for good.
    let kept = match save_session(paths, &client, store_key) {
        Ok(()) => share_encryption_store(&client).await,
        Err(error) => Err(error),
    };
    if let Err(error) = kept {
        let _ = tokio::time::timeout(Duration::from_secs(15), client.matrix_auth().logout()).await;
        return Err(error);
    }
    // Signing in kicks off key uploads and cross-signing setup in the
    // background. Let them finish, so that quitting right after `mothrix login`
    // does not leave the new device half set up.
    client
        .encryption()
        .wait_for_e2ee_initialization_tasks()
        .await;
    Ok(client)
}

#[cfg(test)]
mod tests {
    use super::{Paths, hold, server_from_input};

    #[test]
    fn a_profile_s_lock_outlives_what_is_deleted_and_is_let_go_when_asked() {
        let dir = std::env::temp_dir().join(format!("mothrix-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = super::Paths {
            config_file: dir.join("config.toml"),
            data_dir: dir.join("work"),
        };
        let lock = paths.data_dir.join(super::LOCK);
        let taken = |path: &std::path::Path| {
            let file = std::fs::File::options().write(true).open(path).unwrap();
            matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock))
        };
        super::hold(&paths).unwrap();
        std::fs::write(paths.session_file(), "{}").unwrap();
        std::fs::create_dir_all(paths.store_dir().join("deep")).unwrap();
        // A failed sign-in or a sign-out deletes the account's files: the
        // lock's file is not among them, so the profile is still held.
        super::forget(&paths).unwrap();
        assert!(!paths.session_file().exists() && !paths.store_dir().exists());
        assert!(taken(&lock), "a second mothrix is still kept out");
        super::hold(&paths).unwrap();
        assert!(taken(&lock));
        super::release(&paths);
        assert!(!taken(&lock), "free for another mothrix");
        // A profile that never was: nothing to delete.
        let none = super::Paths {
            config_file: dir.join("config.toml"),
            data_dir: dir.join("none"),
        };
        super::forget(&none).unwrap();
        assert!(!none.data_dir.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_device_is_signed_out_with_its_token_alone_at_the_session_s_homeserver() {
        use super::{logout_answer, logout_request};
        let client = matrix_sdk::reqwest::Client::new();
        for homeserver in ["https://matrix.example.org/", " https://matrix.example.org"] {
            let request = logout_request(&client, homeserver, "syt_secret").unwrap();
            assert_eq!(request.method().as_str(), "POST");
            assert_eq!(
                request.url().as_str(),
                "https://matrix.example.org/_matrix/client/v3/logout"
            );
            assert_eq!(request.headers()["authorization"], "Bearer syt_secret");
            assert!(request.timeout().is_some());
            // The token is in the header alone.
            assert!(!request.url().as_str().contains("syt_secret"));
        }
        // A server under a path keeps it; what is no address is refused.
        let request = logout_request(&client, "http://127.0.0.1:16167/hs", "t").unwrap();
        assert_eq!(
            request.url().as_str(),
            "http://127.0.0.1:16167/hs/_matrix/client/v3/logout"
        );
        assert!(logout_request(&client, "matrix.example.org", "t").is_err());
        assert!(logout_request(&client, "", "t").is_err());

        assert!(logout_answer(200, "{}").is_ok());
        // Signed out already: that is what was wanted.
        assert!(logout_answer(401, r#"{"errcode":"M_UNKNOWN_TOKEN"}"#).is_ok());
        // A token that ran out still names a device of the account.
        let soft = r#"{"errcode":"M_UNKNOWN_TOKEN","soft_logout":true}"#;
        assert!(logout_answer(401, soft).is_err());
        assert!(logout_answer(401, r#"{"errcode":"M_MISSING_TOKEN"}"#).is_err());
        assert!(logout_answer(502, "<html>").is_err());
    }

    #[test]
    fn the_way_to_remove_an_account_names_its_profile() {
        let paths = |profile: &str| super::Paths {
            config_file: "/c/config.toml".into(),
            data_dir: std::path::Path::new("/d").join(profile),
        };
        assert_eq!(super::logout_command(&paths("default")), "mothrix logout");
        assert_eq!(
            super::logout_command(&paths("work")),
            "mothrix logout --profile work"
        );
    }

    #[test]
    fn server_is_taken_from_a_matrix_id() {
        assert_eq!(server_from_input("@amy:example.org"), "example.org");
        assert_eq!(server_from_input(" matrix.org "), "matrix.org");
        assert_eq!(
            server_from_input("https://m.example.org"),
            "https://m.example.org"
        );
        assert_eq!(server_from_input("@a:b:8448"), "b:8448");
    }

    #[test]
    fn a_profile_in_use_is_kept_from_other_processes() {
        let dir = std::env::temp_dir().join(format!("mothrix-lock-test-{}", std::process::id()));
        let paths = Paths {
            config_file: dir.join("config.toml"),
            data_dir: dir.join("work"),
        };
        hold(&paths).unwrap();
        // Again from the same process (signing in anew): fine.
        hold(&paths).unwrap();
        // Another process opens the file on its own and finds it taken.
        let other = std::fs::File::open(paths.data_dir.join("lock")).unwrap();
        assert!(matches!(
            other.try_lock(),
            Err(std::fs::TryLockError::WouldBlock)
        ));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn profile(name: &str) -> (std::path::PathBuf, Paths) {
        let dir = std::env::temp_dir().join(format!("mothrix-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = Paths {
            config_file: dir.join("config.toml"),
            data_dir: dir.join("work"),
        };
        std::fs::create_dir_all(paths.store_dir()).unwrap();
        (dir, paths)
    }

    #[tokio::test]
    async fn a_damaged_session_file_is_still_an_account_and_its_store_is_not_deleted() {
        let (dir, paths) = profile("damaged");
        // The file was cut short (a full disk, an editor); the store
        // beside it holds the device's keys.
        std::fs::write(paths.session_file(), r#"{"homeserver": "https://exa"#).unwrap();
        let keys = paths.store_dir().join("keys");
        std::fs::write(&keys, "secret").unwrap();
        assert!(super::has_session(&paths));
        assert_eq!(super::signed_in_as(&paths), None);
        // Starting says what is wrong, and signing in under that name is
        // refused: neither deletes anything.
        let error = super::restore(&paths).await.expect_err("not restored");
        assert!(format!("{error:#}").contains("session"), "{error:#}");
        let signed_in = super::sign_in(
            &paths,
            "example.invalid",
            true,
            || Ok(("amy".to_owned(), "pw".to_owned())),
            |_| {},
        )
        .await;
        let error = signed_in.expect_err("refused");
        assert!(error.to_string().contains("already an account"), "{error}");
        assert_eq!(std::fs::read(&keys).unwrap(), b"secret");
        assert!(paths.session_file().exists());
        assert!(!super::holds(&paths));
        // `mothrix logout` (and removing a left-out account in an app)
        // is how it goes.
        super::logout(&paths).await.unwrap();
        assert!(!paths.session_file().exists() && !paths.store_dir().exists());
        assert!(!super::holds(&paths));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn a_second_sign_in_to_a_profile_leaves_the_first_one_s_files_alone() {
        let (dir, paths) = profile("twice");
        // The first sign-in holds the profile and has begun its store.
        super::hold(&paths).unwrap();
        assert!(super::signing_in(&paths));
        let begun = paths.store_dir().join("begun");
        std::fs::create_dir_all(paths.store_dir()).unwrap();
        std::fs::write(&begun, "first").unwrap();
        let signed_in = super::sign_in(
            &paths,
            "example.invalid",
            true,
            || Ok(("amy".to_owned(), "pw".to_owned())),
            |_| {},
        )
        .await;
        let error = signed_in.expect_err("refused");
        assert!(error.to_string().contains("under way"), "{error}");
        assert_eq!(std::fs::read(&begun).unwrap(), b"first");
        assert!(super::holds(&paths), "still the first one's");
        super::release(&paths);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn an_account_that_does_not_start_lets_go_of_its_profile() {
        let (dir, paths) = profile("unstarted");
        // Its store is locked in a way this mothrix cannot open (the
        // keyring's answer failing goes the same way).
        let session = serde_json::json!({
            "homeserver": "https://example.invalid",
            "session": {
                "user_id": "@amy:example.invalid",
                "device_id": "DEVICE",
                "access_token": "token",
            },
            "store_key": "elsewhere",
        });
        std::fs::write(paths.session_file(), session.to_string()).unwrap();
        let error = super::restore(&paths).await.expect_err("not restored");
        assert!(error.to_string().contains("does not know"), "{error:#}");
        // Another mothrix, which may be able to open it, is not kept out.
        assert!(!super::holds(&paths));
        let lock = std::fs::File::options()
            .write(true)
            .open(paths.data_dir.join(super::LOCK))
            .unwrap();
        assert!(lock.try_lock().is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod pause_tests {
    use matrix_sdk::store::StateStoreDataKey;

    /// The iPhone app closes an account's stores while it is in the
    /// background (`Command::Pause`) and opens them again in the front:
    /// stores made as an account's are (encrypted with a passphrase)
    /// refuse what comes meanwhile and read as before afterwards.
    #[tokio::test]
    async fn an_account_s_stores_close_and_open_again() {
        let dir = std::env::temp_dir().join(format!("mothrix-pause-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = super::Paths {
            config_file: dir.join("config.toml"),
            data_dir: dir.join("default"),
        };
        // No server is asked: the address is only kept.
        let client = super::build_client(&paths, "http://127.0.0.1:9", Some("secret"))
            .await
            .unwrap();
        let read = || async {
            client
                .state_store()
                .get_kv_data(StateStoreDataKey::SyncToken)
                .await
        };
        assert!(read().await.is_ok());
        client.pause().await.unwrap();
        assert!(read().await.is_err(), "closed");
        // Twice is no harm: an answer to a notification may pause again.
        client.pause().await.unwrap();
        client.resume().await.unwrap();
        client.resume().await.unwrap();
        assert!(read().await.is_ok(), "open again");
        drop(client);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

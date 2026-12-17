// SPDX-License-Identifier: MPL-2.0
//
// mothrix-gui: mothrix's desktop GUI as one program. Started by the user,
// it unpacks the nsh runner and screens packed into it (once per build,
// into the cache folder) and runs them (`launch`). They start it again as
// `mothrix-engine` (a link to it beside them, found on PATH): then it is
// the accounts for the GUI, and talks to the screens in lines (`lines`):
// each line on stdin is an action (as the iPhone app sends them) or one of
// the engine's own; each event goes out on stdout (see `frame`). When
// stdin ends (the GUI closed), so does it. Nothing else may write to
// stdout: logs go to mothrix-gui.log. A release build updates itself
// (`updates`).

// No console window beside the GUI on Windows; the engine's stdin and
// stdout are the pipes the screens start it with.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod lines;
mod updates;

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mothrix_ffi::{Listener, Mothrix};

/// The longest piece of an event on one line. A picture's `data:` address
/// can be large; the screens read lines, and a line has to stay short.
const PIECE: usize = 60_000;

/// An event as lines: `=` before the last (or only) piece, `+` before the
/// ones that come before it.
fn frame(json: &str) -> String {
    let mut out = String::with_capacity(json.len() + json.len() / PIECE + 2);
    let mut rest = json;
    while rest.len() > PIECE {
        let mut cut = PIECE;
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        out.push('+');
        out.push_str(&rest[..cut]);
        out.push('\n');
        rest = &rest[cut..];
    }
    out.push('=');
    out.push_str(rest);
    out.push('\n');
    out
}

struct Stdout(Mutex<std::io::Stdout>);

/// Where a room's news goes on Linux: to the thread that shows the
/// notifications (see [`notify`]). Empty until the engine runs, and where
/// nsh's notifications were asked for (`MOTHRIX_NSH_NOTIFICATIONS=1`).
#[cfg(target_os = "linux")]
static NOTIFICATIONS: std::sync::OnceLock<Mutex<std::sync::mpsc::Sender<lines::Notification>>> =
    std::sync::OnceLock::new();

impl Listener for Stdout {
    fn on_event(&self, json: String) {
        // On Linux the engine shows a notification itself (a click on one
        // of nsh's opened its host's empty window); elsewhere the screens
        // do, with nsh's.
        #[cfg(target_os = "linux")]
        if let Some(shown) = NOTIFICATIONS.get()
            && let Some(asked) = lines::notification(&json)
        {
            let _ = shown
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .send(asked);
            return;
        }
        let mut out = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // A GUI that went away: stdin ends too, and so does this.
        let _ = out.write_all(frame(&json).as_bytes());
        let _ = out.flush();
    }
}

/// The system's file dialog, then what was picked goes where it was
/// meant ([`lines::Pick::action`]). The dialog runs on a thread of its
/// own; nothing picked, nothing done.
fn pick(mothrix: Arc<Mothrix>, asked: lines::Pick) {
    std::thread::spawn(move || {
        let dialog = rfd::FileDialog::new();
        let dialog = match asked.what {
            lines::What::Photo => dialog.set_title("Send a picture").add_filter(
                "Pictures and videos",
                &[
                    "jpg", "jpeg", "png", "gif", "webp", "heic", "mp4", "mov", "webm",
                ],
            ),
            lines::What::Avatar => dialog
                .set_title("New picture")
                .add_filter("Pictures", &["jpg", "jpeg", "png"]),
            lines::What::File => dialog.set_title("Send a file"),
        };
        let Some(path) = dialog.pick_file() else {
            return;
        };
        let _ = mothrix.act(asked.action(&path.display().to_string()));
    });
}

/// The runner and the screens (a .tar.gz of nsh's package), packed in by
/// build.rs; empty in a build without them.
static PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/gui.tar.gz"));

/// The name the screens start the engine by (desktop/nsh.json).
const ENGINE: &str = "mothrix-engine";

fn main() {
    let started_as = std::env::args_os()
        .next()
        .map(PathBuf::from)
        .and_then(|path| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .unwrap_or_default();
    // What the updater asks of a new program before it takes this one's
    // place.
    // As the system gives them: an argument that is not Unicode (a
    // file's name) is no reason to end.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--version")
    {
        println!("mothrix-gui {}", mothrix_ffi::mothrix_version());
        return;
    }
    if started_as == ENGINE || std::env::args_os().any(|arg| arg == "--engine") {
        engine();
    } else if let Err(error) = launch() {
        not_started(&error);
        std::process::exit(1);
    }
}

/// Say why the GUI did not start. On Windows in a message box: the
/// program has no console there (`windows_subsystem`), so what goes to
/// stderr is seen by nobody. Elsewhere stderr is the terminal's or the
/// desktop's log.
fn not_started(error: &str) {
    eprintln!("mothrix-gui: {error}");
    if cfg!(windows) {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("mothrix did not start")
            .set_description(error)
            .show();
    }
}

/// Where the unpacked copies are: `mothrix/gui` in `XDG_CACHE_HOME`
/// where that is set (on every system, as before), else in the cache
/// folder core keeps its own files in (`core`: the system's, which
/// Windows and macOS name without `HOME` or any `XDG_` variable).
fn copies_in(xdg: Option<std::ffi::OsString>, core: Option<PathBuf>) -> Option<PathBuf> {
    xdg.map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|cache| cache.join("mothrix"))
        .or(core)
        .map(|mothrix| mothrix.join("gui"))
}

/// Unpack the runner and the screens where they are not yet, put the
/// engine's name beside them, and run the runner with that folder first on
/// its PATH (its children's too).
fn launch() -> Result<(), String> {
    if PACKED.is_empty() {
        return Err(
            "this build has no screens packed in (dev/gui-build.sh makes one with them)".into(),
        );
    }
    let dir = copies_in(
        std::env::var_os("XDG_CACHE_HOME"),
        mothrix_core::folders::cache(),
    )
    .ok_or("no cache folder: neither XDG_CACHE_HOME nor the system names one")?
    .join(env!("MOTHRIX_GUI_HASH"));
    let runner = dir.join("mothrix").join(RUNNER);
    // Held for as long as the GUI runs (this program waits for it): the
    // start of another build leaves this one's copy alone.
    let _in_use = ready(&dir, PACKED)
        .map_err(|error| format!("could not unpack into {}: {error}", dir.display()))?;
    forget_other_builds(&dir);
    let app = dir.join("mothrix");
    // The engine is this program, under the name the screens start.
    let me = std::env::current_exe().map_err(|error| error.to_string())?;
    let link = app.join(ENGINE);
    if !links_to(&me, &link) {
        let _ = std::fs::remove_file(&link);
        or_made_meanwhile(link_to(&me, &link), &me, &link)
            .map_err(|error| format!("could not link {}: {error}", link.display()))?;
    }
    let path = std::env::join_paths(
        std::iter::once(app.clone()).chain(
            std::env::var_os("PATH")
                .iter()
                .flat_map(std::env::split_paths),
        ),
    )
    .map_err(|error| error.to_string())?;
    let status = std::process::Command::new(runner)
        .args(std::env::args_os().skip(1))
        .env("PATH", path)
        // Which program an update replaces: the engine may be a copy.
        .env("MOTHRIX_GUI_EXE", &me)
        .current_dir(&app)
        .status()
        .map_err(|error| format!("could not start the GUI: {error}"))?;
    std::process::exit(status.code().unwrap_or(1));
}

/// The runner's name in nsh's package.
const RUNNER: &str = if cfg!(windows) {
    "mothrix.exe"
} else {
    "mothrix"
};

/// The file that says a copy is whole: written last into the folder a
/// copy is unpacked in, before that folder gets its name, so it is
/// there with everything or not at all. The program that runs a copy
/// holds a lock on it ([`used`]).
const COMPLETE: &str = ".complete";

/// How long what a start left behind (a half-unpacked copy, one being
/// taken away) stays before another start removes it: longer than any
/// start takes.
const LEFT_BEHIND: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// Whether the copy in `dir` is whole: its marker is there, and the
/// program it is run by (a cache cleaner or a virus scanner may have
/// taken that and left the marker).
fn whole(dir: &Path) -> bool {
    dir.join(COMPLETE).exists() && dir.join("mothrix").join(RUNNER).is_file()
}

/// Whether `error` says that files cannot be locked here at all (NFS
/// without its lock service, some network shares), not that another
/// program holds the lock.
fn no_locks(error: &std::io::Error) -> bool {
    // ENOLCK, which has no kind of its own; on Windows
    // ERROR_INVALID_FUNCTION, what a share without locks answers.
    const NO_LOCKS: i32 = if cfg!(windows) {
        1
    } else if cfg!(any(target_os = "linux", target_os = "android")) {
        37
    } else {
        77
    };
    error.kind() == std::io::ErrorKind::Unsupported || error.raw_os_error() == Some(NO_LOCKS)
}

/// Whether what `data` is of was last changed longer ago than
/// [`LEFT_BEHIND`]; not where that cannot be known.
fn left_behind(data: std::io::Result<std::fs::Metadata>) -> bool {
    data.and_then(|data| data.modified())
        .ok()
        .and_then(|changed| changed.elapsed().ok())
        .is_some_and(|since| since > LEFT_BEHIND)
}

/// The whole copy in `dir`, marked as used by this program until the
/// file is dropped; none where there is no whole copy.
fn used(dir: &Path) -> Option<std::fs::File> {
    // Shared with every other start of this build. It waits only for a
    // start of another build that is just looking whether to take the
    // copy away ([`forget_other_builds`]), and then it is gone.
    used_by(dir, std::fs::File::lock_shared)
}

/// [`used`], with the marker locked by `lock`. Where files cannot be
/// locked ([`no_locks`]) the copy is used all the same, held by nothing:
/// its marker is given this moment as its time instead, and a start of
/// another build leaves such a copy alone for a day after that.
fn used_by(
    dir: &Path,
    lock: impl FnOnce(&std::fs::File) -> std::io::Result<()>,
) -> Option<std::fs::File> {
    let marker = dir.join(COMPLETE);
    let file = std::fs::File::open(&marker).ok()?;
    match lock(&file) {
        Ok(()) => {}
        Err(error) if no_locks(&error) => {
            if let Ok(marker) = std::fs::OpenOptions::new().write(true).open(&marker) {
                let _ = marker.set_modified(std::time::SystemTime::now());
            }
        }
        Err(_) => return None,
    }
    whole(dir).then_some(file)
}

/// A whole copy of `packed` in `dir`, unpacked where there is none, and
/// held as in use ([`used`]). A folder that is not whole ([`whole`]: a
/// start that was stopped, a disk that was full, a copy someone took
/// files out of, the marker with them or the runner alone) is removed
/// and unpacked again.
fn ready(dir: &Path, packed: &[u8]) -> std::io::Result<std::fs::File> {
    if let Some(held) = used(dir) {
        return Ok(held);
    }
    // A copy that is not whole (its runner gone) and yet held: a GUI of
    // this build runs from it, and taking the folder away would take
    // its engine and screens from under it. That one is closed first.
    if let Ok(marker) = std::fs::File::open(dir.join(COMPLETE))
        && matches!(marker.try_lock(), Err(std::fs::TryLockError::WouldBlock))
    {
        return Err(std::io::Error::other(
            "its unpacked copy is damaged while another mothrix runs from it: close that one, then start again",
        ));
    }
    // Set aside under a name of this start's own before it goes:
    // another start of this build may have put its whole copy here
    // since the look above, and that one is put back.
    let aside = dir.with_file_name(format!(
        ".{}-{}-aside",
        dir.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    ));
    match std::fs::rename(dir, &aside) {
        Ok(()) => {
            if whole(&aside) && std::fs::rename(&aside, dir).is_ok() {
                return used(dir)
                    .ok_or_else(|| std::io::Error::other("the unpacked copy is not whole"));
            }
            std::fs::remove_dir_all(&aside)?;
        }
        // Nothing there: never unpacked, or another start of this
        // build just set it aside itself. Unpacked now either way.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    unpack(dir, packed)?;
    used(dir).ok_or_else(|| std::io::Error::other("the unpacked copy is not whole"))
}

/// The unpacked copies of other builds (an update leaves the old one's),
/// taken away, but for one in use: the program that runs it holds its
/// marker ([`used`]), for as long as its GUI runs. A copy without a
/// marker goes too: it is not whole, or of a build from before there
/// were markers, of which nothing says whether it runs. What a start
/// left half done goes after a day.
fn forget_other_builds(dir: &Path) {
    forget_other_builds_by(dir, std::fs::File::try_lock);
}

/// [`forget_other_builds`], with a marker locked by `try_lock`. Where
/// files cannot be locked ([`no_locks`]) nothing says whether a whole
/// copy runs: it goes a day after it was last started ([`used_by`]
/// gives its marker that time).
fn forget_other_builds_by(
    dir: &Path,
    try_lock: impl Fn(&std::fs::File) -> Result<(), std::fs::TryLockError>,
) {
    let Some(parent) = dir.parent() else { return };
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path == dir || !path.is_dir() {
            continue;
        }
        // A half-unpacked copy of another start (".hash-pid"), or one
        // being taken away: that start may be at it now.
        if name.starts_with('.') {
            if left_behind(entry.metadata()) {
                let _ = std::fs::remove_dir_all(&path);
            }
            continue;
        }
        let marker = path.join(COMPLETE);
        if let Ok(file) = std::fs::File::open(&marker) {
            match try_lock(&file) {
                Ok(()) => {}
                Err(std::fs::TryLockError::Error(error)) if no_locks(&error) => {
                    if !left_behind(file.metadata()) {
                        continue;
                    }
                }
                Err(_) => continue,
            }
            // Not whole from here on: a start of that build which comes
            // now unpacks it again, and takes no part of what goes.
            let _ = std::fs::remove_file(&marker);
        }
        // Under another name first: gone at once, or (where the system
        // does not let go of a folder with open files) left as it is.
        let gone = parent.join(format!(".gone-{name}-{}", std::process::id()));
        if std::fs::rename(&path, &gone).is_ok() {
            let _ = std::fs::remove_dir_all(&gone);
        }
    }
}

/// Whether `link` already is the engine for `me`: a link to it (Unix),
/// or a copy of the same size and age (Windows).
fn links_to(me: &Path, link: &Path) -> bool {
    if cfg!(unix) {
        return std::fs::read_link(link).ok().as_deref() == Some(me);
    }
    let copy = link.with_extension("exe");
    let (Ok(a), Ok(b)) = (std::fs::metadata(me), std::fs::metadata(&copy)) else {
        return false;
    };
    a.len() == b.len() && a.modified().ok() <= b.modified().ok()
}

/// Unpack into a folder beside `dir` first, mark it whole ([`COMPLETE`])
/// and rename it: a start that stops halfway leaves no half-unpacked
/// copy under the name, and none without its marker.
fn unpack(dir: &Path, packed: &[u8]) -> std::io::Result<()> {
    let parent = dir.parent().expect("a folder in the cache");
    std::fs::create_dir_all(parent)?;
    let mut partial = std::ffi::OsString::from(".");
    partial.push(dir.file_name().expect("a build's name"));
    partial.push(format!("-{}", std::process::id()));
    let partial = parent.join(partial);
    let _ = std::fs::remove_dir_all(&partial);
    let unpacked = tar::Archive::new(flate2::read::GzDecoder::new(packed))
        .unpack(&partial)
        .and_then(|()| std::fs::write(partial.join(COMPLETE), b""));
    if let Err(error) = unpacked {
        // What was written until then (the disk was full) goes: every
        // start would leave another such folder.
        let _ = std::fs::remove_dir_all(&partial);
        return Err(error);
    }
    match std::fs::rename(&partial, dir) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_dir_all(&partial);
            // Another start unpacked it meanwhile, whole; a folder that
            // is only there is not that.
            if whole(dir) { Ok(()) } else { Err(error) }
        }
    }
}

/// A notification about a room, through the desktop's notification
/// service; a click opens the room and brings the GUI's window forward
/// (`{"type": "raise"}`, and niri's IPC). A room's next one replaces it.
#[cfg(target_os = "linux")]
fn notify(mothrix: Arc<Mothrix>, listener: Arc<Stdout>, asked: lines::Notification) {
    let Some(notifier) = Notifier::get(mothrix, listener) else {
        return;
    };
    let lines::Notification { room, title, body } = asked;
    // As nsh sends its own: a click on the notification itself is the
    // "default" action, without a label (with one, shells such as
    // Noctalia show a button instead); the app's desktop entry; the text
    // without markup.
    let body = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let replaces = notifier
        .ids
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .find(|(_, r)| **r == room)
        .map_or(0, |(id, _)| *id);
    let hints = std::collections::HashMap::from([(
        "desktop-entry",
        zbus::zvariant::Value::from("de.tmrk.mothrix.desktop"),
    )]);
    let shown: zbus::Result<u32> = notifier.proxy.call(
        "Notify",
        &(
            "mothrix",
            replaces,
            "",
            title.as_str(),
            body.as_str(),
            vec!["default", ""],
            hints,
            -1i32,
        ),
    );
    match shown {
        Ok(id) => {
            mothrix_ffi::log_warning(&format!("notification {id} shown for {room}"));
            let mut ids = notifier.ids.lock().unwrap_or_else(|p| p.into_inner());
            ids.retain(|_, r| *r != room);
            ids.insert(id, room);
        }
        Err(error) => mothrix_ffi::log_warning(&format!("no notification: {error}")),
    }
}

/// One connection to the notification service, for showing and for the
/// clicks: some services (Noctalia's) send `ActionInvoked` only to the
/// connection that showed the notification.
#[cfg(target_os = "linux")]
struct Notifier {
    proxy: zbus::blocking::Proxy<'static>,
    /// The notifications shown, by the service's id: their rooms.
    ids: Arc<Mutex<std::collections::HashMap<u32, String>>>,
}

#[cfg(target_os = "linux")]
impl Notifier {
    fn get(mothrix: Arc<Mothrix>, listener: Arc<Stdout>) -> Option<&'static Notifier> {
        static NOTIFIER: std::sync::OnceLock<Option<Notifier>> = std::sync::OnceLock::new();
        NOTIFIER
            .get_or_init(|| match Notifier::connect(mothrix, listener) {
                Ok(notifier) => Some(notifier),
                Err(error) => {
                    mothrix_ffi::log_warning(&format!("no notification service: {error}"));
                    None
                }
            })
            .as_ref()
    }

    fn connect(mothrix: Arc<Mothrix>, listener: Arc<Stdout>) -> zbus::Result<Notifier> {
        let connection = zbus::blocking::Connection::session()?;
        let proxy = zbus::blocking::Proxy::new(
            &connection,
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
        )?;
        // Listened to before the first one shows, on this connection.
        let clicks = proxy.receive_signal("ActionInvoked")?;
        let ids: Arc<Mutex<std::collections::HashMap<u32, String>>> = Arc::default();
        let rooms = ids.clone();
        std::thread::spawn(move || {
            for click in clicks {
                let Ok((id, action)) = click.body().deserialize::<(u32, String)>() else {
                    continue;
                };
                let room = rooms
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&id)
                    .cloned();
                mothrix_ffi::log_warning(&format!(
                    "notification {id} clicked ({action}): {room:?}"
                ));
                if let (Some(room), "default") = (room, action.as_str()) {
                    mothrix.open_from_notification(room);
                    listener.on_event(lines::Output::Raise.json());
                    niri_focus_gui();
                }
            }
        });
        Ok(Notifier { proxy, ids })
    }
}

/// Under niri, focus the GUI's window through niri's IPC: on Wayland a
/// window only comes forward with an activation token, which the click
/// gave to this process, not to the GUI. The GUI is the window of this
/// process's parent (nsh's runner). Elsewhere nothing happens.
#[cfg(target_os = "linux")]
fn niri_focus_gui() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    let Some(socket) = std::env::var_os("NIRI_SOCKET") else {
        return;
    };
    let ask = |request: &serde_json::Value| -> Option<serde_json::Value> {
        let mut stream = UnixStream::connect(&socket).ok()?;
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .ok()?;
        writeln!(stream, "{request}").ok()?;
        let mut reply = String::new();
        BufReader::new(stream).read_line(&mut reply).ok()?;
        serde_json::from_str(&reply).ok()
    };
    let gui = std::os::unix::process::parent_id();
    let Some(reply) = ask(&serde_json::json!("Windows")) else {
        return;
    };
    let window = reply["Ok"]["Windows"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|window| window["pid"].as_u64() == Some(u64::from(gui)))
        .and_then(|window| window["id"].as_u64());
    if let Some(id) = window {
        let _ = ask(&serde_json::json!({"Action": {"FocusWindow": {"id": id}}}));
    }
    mothrix_ffi::log_warning(&format!("niri: the GUI (pid {gui}) is window {window:?}"));
}

/// What making the engine's link came to ([`link_to`]): done too where
/// it was there already and is the right one, which another start of
/// this build made since this one looked.
fn or_made_meanwhile(made: std::io::Result<()>, me: &Path, link: &Path) -> std::io::Result<()> {
    match made {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && links_to(me, link) => {
            Ok(())
        }
        made => made,
    }
}

#[cfg(unix)]
fn link_to(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(not(unix))]
fn link_to(target: &Path, link: &Path) -> std::io::Result<()> {
    // Windows: a copy, with the extension it is found by.
    std::fs::copy(target, link.with_extension("exe")).map(|_| ())
}

/// The accounts for the screens: actions in on stdin, events out on stdout.
fn engine() {
    let listener = Arc::new(Stdout(Mutex::new(std::io::stdout())));
    let notice = |text: String| listener.on_event(lines::Output::notice(text).json());
    // Which mothrix this is, for the settings' About (again with each
    // snapshot asked for: the screens were loaded anew).
    listener.on_event(lines::Output::about().json());
    let mothrix = match Mothrix::desktop(listener.clone()) {
        Ok(mothrix) => mothrix,
        Err(error) => {
            notice(format!("mothrix did not start: {error}"));
            std::process::exit(1);
        }
    };
    // One after the other, off the accounts' thread: the notification
    // service is asked and answers.
    #[cfg(target_os = "linux")]
    if std::env::var("MOTHRIX_NSH_NOTIFICATIONS").as_deref() != Ok("1") {
        let (send, asked) = std::sync::mpsc::channel();
        let (mothrix, listener) = (mothrix.clone(), listener.clone());
        std::thread::spawn(move || {
            for asked in asked {
                notify(mothrix.clone(), listener.clone(), asked);
            }
        });
        let _ = NOTIFICATIONS.set(Mutex::new(send));
    }
    let install = {
        let listener = listener.clone();
        updates::start(move |line| listener.on_event(line))
    };
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Some(input) = lines::parse(&line) else {
            continue;
        };
        match input {
            lines::Input::Refresh => {
                mothrix.refresh();
                listener.on_event(lines::Output::about().json());
            }
            lines::Input::Focus(focused) => mothrix.focus(focused),
            lines::Input::Clicked(room) => mothrix.open_from_notification(room),
            lines::Input::Pick(asked) => pick(mothrix.clone(), asked),
            lines::Input::Update => {
                let _ = install.send(());
            }
            lines::Input::Act(json) => {
                if let Err(error) = mothrix.act(json) {
                    notice(error.to_string());
                }
            }
            lines::Input::Refused(why) => notice(why),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A package as nsh makes one, small: `mothrix/<runner>`.
    fn package() -> Vec<u8> {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        let mut header = tar::Header::new_gnu();
        header.set_size(6);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, format!("mothrix/{RUNNER}"), &b"runner"[..])
            .unwrap();
        tar.into_inner().unwrap().finish().unwrap()
    }

    /// An empty folder for one test's copies.
    fn copies(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mothrix-gui-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_unpacked_copy_is_whole_only_with_its_marker() {
        let parent = copies("whole");
        let dir = parent.join("abc");
        let held = ready(&dir, &package()).unwrap();
        assert!(dir.join("mothrix").join(RUNNER).exists());
        assert!(dir.join(COMPLETE).exists());
        // Nothing half done is left beside it.
        assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 1);
        drop(held);
        // The runner alone says nothing: a copy that lost a file (and
        // its marker) is unpacked again, whole.
        std::fs::remove_file(dir.join(COMPLETE)).unwrap();
        std::fs::write(dir.join("mothrix").join("stale"), b"").unwrap();
        assert!(used(&dir).is_none());
        let _held = ready(&dir, &package()).unwrap();
        assert!(dir.join(COMPLETE).exists());
        assert!(dir.join("mothrix").join(RUNNER).exists());
        assert!(!dir.join("mothrix").join("stale").exists());
        std::fs::remove_dir_all(&parent).unwrap();
    }

    #[test]
    fn a_copy_that_lost_its_runner_is_unpacked_again() {
        let parent = copies("runner");
        let dir = parent.join("abc");
        drop(ready(&dir, &package()).unwrap());
        // A cache cleaner, or a virus scanner, took the program and
        // left the marker.
        let runner = dir.join("mothrix").join(RUNNER);
        std::fs::remove_file(&runner).unwrap();
        assert!(used(&dir).is_none());
        let _held = ready(&dir, &package()).unwrap();
        assert!(runner.exists());
        assert!(dir.join(COMPLETE).exists());
        assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 1);
        std::fs::remove_dir_all(&parent).unwrap();
    }

    #[test]
    fn a_copy_that_lost_its_runner_stays_while_a_gui_runs_from_it() {
        let parent = copies("runner-held");
        let dir = parent.join("abc");
        let held = ready(&dir, &package()).unwrap();
        std::fs::remove_file(dir.join("mothrix").join(RUNNER)).unwrap();
        // The GUI that runs from it still has its engine and screens
        // there: a second start says so and takes nothing.
        assert!(ready(&dir, &package()).is_err());
        assert!(dir.join(COMPLETE).exists());
        assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 1);
        drop(held);
        drop(ready(&dir, &package()).unwrap());
        assert!(dir.join("mothrix").join(RUNNER).exists());
        std::fs::remove_dir_all(&parent).unwrap();
    }

    #[test]
    fn a_copy_that_could_not_be_unpacked_leaves_nothing_behind() {
        let parent = copies("failed");
        let dir = parent.join("abc");
        // A package that ends early, as a full disk ends the unpacking:
        // some of it is written, then the error.
        let package = package();
        assert!(ready(&dir, &package[..package.len() / 2]).is_err());
        assert!(ready(&dir, b"no package").is_err());
        assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 0);
        std::fs::remove_dir_all(&parent).unwrap();
    }

    #[test]
    fn a_folder_that_is_only_there_is_not_taken_for_an_unpacked_copy() {
        let parent = copies("there");
        let dir = parent.join("abc");
        // In the way of the rename, and not whole.
        std::fs::create_dir_all(dir.join("mothrix")).unwrap();
        std::fs::write(dir.join("mothrix").join("half"), b"").unwrap();
        assert!(unpack(&dir, &package()).is_err());
        // Nor is one with the marker alone.
        std::fs::write(dir.join(COMPLETE), b"").unwrap();
        assert!(unpack(&dir, &package()).is_err());
        // One another start made whole meanwhile is.
        std::fs::write(dir.join("mothrix").join(RUNNER), b"runner").unwrap();
        assert!(unpack(&dir, &package()).is_ok());
        // Either way nothing half done stays.
        assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 1);
        std::fs::remove_dir_all(&parent).unwrap();
    }

    #[test]
    fn other_builds_copies_go_but_not_one_in_use() {
        let parent = copies("others");
        let package = package();
        let (mine, running, left, old) = (
            parent.join("mine"),
            parent.join("running"),
            parent.join("left"),
            parent.join("old"),
        );
        let _mine = ready(&mine, &package).unwrap();
        // Another build's GUI runs: its program holds the copy.
        let in_use = ready(&running, &package).unwrap();
        // One that ran, and one of a build from before the markers.
        drop(ready(&left, &package).unwrap());
        std::fs::create_dir_all(old.join("mothrix")).unwrap();
        // A start of now, half done.
        let partial = parent.join(".new-1");
        std::fs::create_dir_all(&partial).unwrap();
        forget_other_builds(&mine);
        let names = |parent: &Path| {
            let mut names: Vec<String> = std::fs::read_dir(parent)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        assert_eq!(names(&parent), [".new-1", "mine", "running"]);
        assert!(running.join("mothrix").join(RUNNER).exists());
        // Once that GUI is closed, the next start takes its copy away.
        drop(in_use);
        forget_other_builds(&mine);
        assert_eq!(names(&parent), [".new-1", "mine"]);
        std::fs::remove_dir_all(&parent).unwrap();
    }

    /// What locking answers on a file system without locks.
    fn unsupported() -> std::io::Error {
        std::io::ErrorKind::Unsupported.into()
    }

    /// The marker of the copy in `dir` made as old as `age`.
    fn aged(dir: &Path, age: std::time::Duration) {
        std::fs::OpenOptions::new()
            .write(true)
            .open(dir.join(COMPLETE))
            .unwrap()
            .set_modified(std::time::SystemTime::now() - age)
            .unwrap();
    }

    #[test]
    fn where_files_cannot_be_locked_a_whole_copy_is_used_all_the_same() {
        let parent = copies("nolock");
        let dir = parent.join("abc");
        drop(ready(&dir, &package()).unwrap());
        aged(&dir, LEFT_BEHIND * 2);
        assert!(used_by(&dir, |_| Err(unsupported())).is_some());
        // Used from now, as its marker's time says.
        assert!(!left_behind(std::fs::metadata(dir.join(COMPLETE))));
        // ENOLCK, as NFS says it, is the same.
        let enolck = if cfg!(any(target_os = "linux", target_os = "android")) {
            37
        } else {
            77
        };
        if cfg!(unix) {
            assert!(used_by(&dir, |_| Err(std::io::Error::from_raw_os_error(enolck))).is_some());
        }
        // Any other failure is none of that, and neither is a copy
        // without its marker, locks or not.
        assert!(used_by(&dir, |_| Err(std::io::ErrorKind::PermissionDenied.into())).is_none());
        std::fs::remove_file(dir.join(COMPLETE)).unwrap();
        assert!(used_by(&dir, |_| Err(unsupported())).is_none());
        std::fs::remove_dir_all(&parent).unwrap();
    }

    #[test]
    fn where_files_cannot_be_locked_another_builds_copy_goes_only_a_day_after_its_last_start() {
        let parent = copies("nolock-others");
        let package = package();
        let (mine, fresh, old) = (
            parent.join("mine"),
            parent.join("fresh"),
            parent.join("old"),
        );
        for dir in [&mine, &fresh, &old] {
            drop(ready(dir, &package).unwrap());
        }
        // One not started for two days; one that was, just now, though
        // it was unpacked long before.
        aged(&old, LEFT_BEHIND * 2);
        aged(&fresh, LEFT_BEHIND * 2);
        assert!(used_by(&fresh, |_| Err(unsupported())).is_some());
        let names = |parent: &Path| {
            let mut names: Vec<String> = std::fs::read_dir(parent)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        let no_locks = |_: &std::fs::File| Err(std::fs::TryLockError::Error(unsupported()));
        forget_other_builds_by(&mine, no_locks);
        assert_eq!(names(&parent), ["fresh", "mine"]);
        assert!(fresh.join(COMPLETE).exists());
        // A lock another holds is as ever: the copy stays, however old.
        aged(&fresh, LEFT_BEHIND * 2);
        forget_other_builds_by(&mine, |_| Err(std::fs::TryLockError::WouldBlock));
        assert_eq!(names(&parent), ["fresh", "mine"]);
        forget_other_builds_by(&mine, no_locks);
        assert_eq!(names(&parent), ["mine"]);
        std::fs::remove_dir_all(&parent).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_engines_link_another_start_made_meanwhile_is_taken() {
        let parent = copies("link");
        let (me, other, link) = (parent.join("me"), parent.join("other"), parent.join(ENGINE));
        // Another start of this build made it since this one looked.
        link_to(&me, &link).unwrap();
        assert!(or_made_meanwhile(link_to(&me, &link), &me, &link).is_ok());
        // One that is there and another's is not that.
        std::fs::remove_file(&link).unwrap();
        link_to(&other, &link).unwrap();
        let made = or_made_meanwhile(link_to(&me, &link), &me, &link);
        assert_eq!(made.unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        std::fs::remove_dir_all(&parent).unwrap();
    }

    #[test]
    fn the_copies_are_in_the_systems_cache_folder_where_xdg_names_none() {
        let core = Some(PathBuf::from("/system/cache/mothrix"));
        // Windows, as a rule: neither HOME nor XDG_CACHE_HOME.
        assert_eq!(
            copies_in(None, core.clone()),
            Some(PathBuf::from("/system/cache/mothrix/gui"))
        );
        let root = if cfg!(windows) { "C:\\x" } else { "/x" };
        assert_eq!(
            copies_in(Some(root.into()), core.clone()),
            Some(Path::new(root).join("mothrix").join("gui"))
        );
        // Not a path from the root: not taken, as the XDG rules say.
        assert_eq!(
            copies_in(Some("cache".into()), core),
            Some(PathBuf::from("/system/cache/mothrix/gui"))
        );
        assert_eq!(copies_in(None, None), None);
    }

    #[test]
    fn a_short_event_is_one_line_and_a_long_one_pieces_that_join_again() {
        assert_eq!(frame(r#"{"type":"x"}"#), "={\"type\":\"x\"}\n");
        let long = format!(
            "{{\"a\":\"{}ü{}\"}}",
            "x".repeat(PIECE - 7),
            "y".repeat(PIECE * 2)
        );
        let framed = frame(&long);
        let lines: Vec<&str> = framed.lines().collect();
        assert!(lines.len() >= 3);
        assert!(
            lines[..lines.len() - 1]
                .iter()
                .all(|line| line.starts_with('+'))
        );
        assert!(lines.last().unwrap().starts_with('='));
        assert!(lines.iter().all(|line| line.len() <= PIECE + 1));
        let joined: String = lines.iter().map(|line| &line[1..]).collect();
        assert_eq!(joined, long);
    }
}

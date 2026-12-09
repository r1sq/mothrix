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
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("mothrix-gui {}", mothrix_ffi::mothrix_version());
        return;
    }
    if started_as == ENGINE || std::env::args().any(|arg| arg == "--engine") {
        engine();
    } else if let Err(error) = launch() {
        eprintln!("mothrix-gui: {error}");
        std::process::exit(1);
    }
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
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .ok_or("no cache folder (neither XDG_CACHE_HOME nor HOME is set)")?;
    let dir = cache
        .join("mothrix")
        .join("gui")
        .join(env!("MOTHRIX_GUI_HASH"));
    let runner = dir.join("mothrix").join(RUNNER);
    if !runner.exists() {
        unpack(&dir)
            .map_err(|error| format!("could not unpack into {}: {error}", dir.display()))?;
        forget_other_builds(&dir);
    }
    let app = dir.join("mothrix");
    // The engine is this program, under the name the screens start.
    let me = std::env::current_exe().map_err(|error| error.to_string())?;
    let link = app.join(ENGINE);
    if !links_to(&me, &link) {
        let _ = std::fs::remove_file(&link);
        link_to(&me, &link)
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

/// The unpacked copies of other builds (an update leaves the old one's),
/// taken away; one in use stays where the system will not let it go.
fn forget_other_builds(dir: &Path) {
    let Some(parent) = dir.parent() else { return };
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        // Not a half-unpacked one of another start (".hash-pid").
        if path != dir && !name.to_string_lossy().starts_with('.') && path.is_dir() {
            let _ = std::fs::remove_dir_all(&path);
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

/// Unpack into a folder beside `dir` first and rename it: a start that
/// stops halfway leaves no half-unpacked copy behind.
fn unpack(dir: &Path) -> std::io::Result<()> {
    let parent = dir.parent().expect("a folder in the cache");
    std::fs::create_dir_all(parent)?;
    let partial = parent.join(format!(
        ".{}-{}",
        env!("MOTHRIX_GUI_HASH"),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&partial);
    tar::Archive::new(flate2::read::GzDecoder::new(PACKED)).unpack(&partial)?;
    match std::fs::rename(&partial, dir) {
        Ok(()) => Ok(()),
        // Another start unpacked it meanwhile.
        Err(_) if dir.exists() => std::fs::remove_dir_all(&partial),
        Err(error) => Err(error),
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
    let notice = |text: String| listener.on_event(lines::Output::Notice { text }.json());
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
            lines::Input::Refresh => mothrix.refresh(),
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
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

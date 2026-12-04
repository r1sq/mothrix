// SPDX-License-Identifier: MPL-2.0
//
// mothrix-engine: the accounts for mothrix's desktop GUI. The nsh screens
// (desktop/) start it as their child and talk to it in lines: each line
// on stdin is an action (`{"type": "send", …}`, as the iPhone app sends
// them), `refresh` (everything again, as a snapshot), or a `pick` (see
// `pick`); each event goes out on stdout (see `frame`). When stdin ends (the GUI closed), so does
// it. Nothing else may write to stdout: logs go to mothrix-gui.log.

use std::io::{BufRead, Write};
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

impl Listener for Stdout {
    fn on_event(&self, json: String) {
        let mut out = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // A GUI that went away: stdin ends too, and so does this.
        let _ = out.write_all(frame(&json).as_bytes());
        let _ = out.flush();
    }
}

/// `{"type": "pick", "what": …}`: the system's file dialog, then what was
/// picked goes where it was meant: `file` and `photo` into the
/// conversation the screens showed (`in_room`, `in_thread`), `avatar` as
/// the picture of the room (`room`) or else of the account (`account`).
/// The dialog runs on a thread of its own; nothing picked, nothing done.
fn pick(mothrix: Arc<Mothrix>, asked: serde_json::Value) {
    std::thread::spawn(move || {
        let what = asked["what"].as_str().unwrap_or("file");
        let mut dialog = rfd::FileDialog::new();
        dialog = match what {
            "photo" => dialog.set_title("Send a picture").add_filter(
                "Pictures and videos",
                &[
                    "jpg", "jpeg", "png", "gif", "webp", "heic", "mp4", "mov", "webm",
                ],
            ),
            "avatar" => dialog
                .set_title("New picture")
                .add_filter("Pictures", &["jpg", "jpeg", "png"]),
            _ => dialog.set_title("Send a file"),
        };
        let Some(path) = dialog.pick_file() else {
            return;
        };
        let path = path.display().to_string();
        let action = if what == "avatar" {
            serde_json::json!({
                "type": "set_avatar",
                "account": asked["account"].as_u64().unwrap_or(0),
                "room": asked["room"],
                "path": path,
            })
        } else {
            serde_json::json!({
                "type": "upload_path",
                "path": path,
                "in_room": asked["in_room"],
                "in_thread": asked["in_thread"],
            })
        };
        let _ = mothrix.act(action.to_string());
    });
}

fn main() {
    let listener = Arc::new(Stdout(Mutex::new(std::io::stdout())));
    let mothrix = match Mothrix::desktop(listener.clone()) {
        Ok(mothrix) => mothrix,
        Err(error) => {
            let notice = serde_json::json!({"type": "notice", "text": format!("mothrix did not start: {error}")});
            listener.on_event(notice.to_string());
            std::process::exit(1);
        }
    };
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line == "refresh" {
            mothrix.refresh();
        } else if line.contains(r#""pick""#)
            && let Ok(asked) = serde_json::from_str::<serde_json::Value>(line)
            && asked["type"] == "pick"
        {
            pick(mothrix.clone(), asked);
        } else if !line.is_empty()
            && let Err(error) = mothrix.act(line.to_owned())
        {
            let notice = serde_json::json!({"type": "notice", "text": error.to_string()});
            listener.on_event(notice.to_string());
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

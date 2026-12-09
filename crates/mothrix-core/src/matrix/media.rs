// SPDX-License-Identifier: MPL-2.0

//! Attachments on this computer: an attachment downloaded into the
//! cache, saved under a name that cannot leave its folder and says what
//! it is, and then opened by the desktop's program for it, played with
//! mpv, handed to the app ([`hand_media_over`]) or only kept, by what it
//! is. Also what hands a file or web address to the desktop.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use matrix_sdk::{
    Client,
    media::{MediaFormat, MediaRequestParameters},
    ruma::{EventId, events::room::message::MessageType},
};
use matrix_sdk_ui::timeline::Timeline;

use super::Update;

/// Attachments are handed to the app rather than opened here
/// ([`hand_media_over`]).
static HAND_MEDIA_OVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Do not open attachments with the desktop's viewer or play audio with
/// mpv: download them and say where they are ([`Update::MediaFile`]), for
/// an app that shows them itself (iOS: QuickLook).
pub fn hand_media_over() {
    HAND_MEDIA_OVER.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Hand a file or web address to the desktop's default application.
pub(super) fn open_with_desktop(target: &std::ffi::OsStr) -> std::io::Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(windows) {
        // Not `cmd /C start`: the shell would read `&`, `|` and `%NAME%`
        // in an address as its own, and a link in a message could then run
        // a program. This hands the target to the desktop as one string.
        let mut command = std::process::Command::new("rundll32.exe");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        std::process::Command::new("xdg-open")
    };
    command
        .arg(target)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
}

/// The audio player started for a voice message or audio file, if any.
static AUDIO: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);

/// Stop the audio that is playing; whether there was any.
pub(super) fn stop_audio() -> bool {
    let Ok(mut playing) = AUDIO.lock() else {
        return false;
    };
    match playing.take() {
        Some(mut child) => {
            let was_running = matches!(child.try_wait(), Ok(None));
            let _ = child.kill();
            let _ = child.wait();
            was_running
        }
        None => false,
    }
}

/// Play an audio file in the background with mpv, if that is installed.
fn play_audio(path: &Path) -> bool {
    stop_audio();
    let child = std::process::Command::new("mpv")
        .args([
            "--no-video",
            "--really-quiet",
            "--no-terminal",
            // Nothing but this file: no fetching through yt-dlp, and
            // should mpv take it for a list after all, nothing the list
            // names that is not a plain file beside it.
            "--no-ytdl",
            "--load-unsafe-playlists=no",
        ])
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    match (child, AUDIO.lock()) {
        (Ok(child), Ok(mut playing)) => {
            *playing = Some(child);
            true
        }
        _ => false,
    }
}

/// A name for a downloaded file that stays inside the folder it is put
/// in, whatever the sender called it.
fn safe_file_name(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe = match safe.trim_matches(|c| c == '.' || c == ' ') {
        "" => "attachment".to_owned(),
        safe => shortened(safe),
    };
    // Windows keeps these names for devices, with any ending.
    let stem = safe.split('.').next().unwrap_or_default().to_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    if device { format!("_{safe}") } else { safe }
}

/// The longest name a downloaded file gets, in bytes. File systems take
/// 255; the name is saved with a mark in front, perhaps an ending added,
/// and under a longer name first while it is written.
const MAX_FILE_NAME: usize = 150;

/// `name` cut down to [`MAX_FILE_NAME`], keeping its ending: that is what
/// says how the file is opened.
fn shortened(name: &str) -> String {
    if name.len() <= MAX_FILE_NAME {
        return name.to_owned();
    }
    // An "ending" longer than any real one is part of the name.
    let ending = match name.rsplit_once('.') {
        Some((_, ending)) if ending.len() <= 16 => format!(".{ending}"),
        _ => String::new(),
    };
    let mut cut = MAX_FILE_NAME - ending.len();
    while !name.is_char_boundary(cut) {
        cut -= 1;
    }
    let stem = name[..cut].trim_end_matches(['.', ' ']);
    format!("{stem}{ending}")
}

/// What became of a downloaded attachment.
#[derive(Debug, PartialEq, Eq)]
enum Opened {
    /// Handed to the desktop's program for it.
    Shown,
    /// Played here, with mpv.
    Playing,
    /// Saved only.
    Kept,
    /// Saved for the app to show ([`hand_media_over`]).
    Handed,
}

/// The kinds of file the desktop is asked to open, by the ending of the
/// name: pictures, sound, video and documents. The name comes from
/// whoever sent the file, and "open" would run a program, a script or a
/// shortcut called `holiday.bat` as readily as it shows a picture.
///
/// No `svg`: where no viewer is set for it the browser opens it, and to
/// a browser it is a page with scripts.
const OPENED_BY_ITSELF: [&str; 33] = [
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "mp3", "ogg", "oga", "opus", "m4a", "aac",
    "flac", "wav", "mp4", "webm", "mkv", "mov", "avi", "pdf", "txt", "md", "csv", "odt", "ods",
    "odp", "docx", "xlsx", "pptx", "rtf", "epub", "ics",
];

/// The endings mpv is given: by a name like `voice.m3u` or `voice.txt` it
/// would take a file for a list of addresses to play, whatever the file
/// begins with.
const SOUND_ENDINGS: [&str; 9] = [
    "mp3", "ogg", "oga", "opus", "m4a", "aac", "flac", "wav", "webm",
];

fn ending_in(name: &str, endings: &[&str]) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ending)| endings.contains(&ending.to_lowercase().as_str()))
}

fn opened_by_itself(name: &str) -> bool {
    ending_in(name, &OPENED_BY_ITSELF)
}

fn named_as_sound(name: &str) -> bool {
    ending_in(name, &SOUND_ENDINGS)
}

/// The ending a picture's own bytes call for, whatever its name says.
fn picture_ending(bytes: &[u8]) -> Option<&'static str> {
    match image::guess_format(bytes).ok()? {
        image::ImageFormat::Png => Some("png"),
        image::ImageFormat::Jpeg => Some("jpg"),
        image::ImageFormat::Gif => Some("gif"),
        image::ImageFormat::WebP => Some("webp"),
        image::ImageFormat::Bmp => Some("bmp"),
        _ => None,
    }
}

/// The ending a sound file's own bytes call for; none for what does not
/// begin like sound. mpv would also take a list of addresses to play
/// (called `voice.ogg`), and fetch them.
fn sound_ending(bytes: &[u8]) -> Option<&'static str> {
    let starts = |magic: &[u8]| bytes.starts_with(magic);
    if starts(b"OggS") {
        Some("ogg")
    } else if starts(b"ID3") || matches!(bytes, [0xff, second, ..] if second & 0xe0 == 0xe0) {
        Some("mp3")
    } else if starts(b"fLaC") {
        Some("flac")
    } else if starts(b"\x1a\x45\xdf\xa3") {
        Some("webm")
    } else if starts(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
        Some("wav")
    } else if bytes.get(4..8) == Some(b"ftyp") {
        Some("m4a")
    } else {
        None
    }
}

/// The name an attachment is saved under: the sender's, made harmless,
/// with the ending its bytes call for (`ending`: of a picture or, with
/// `sound`, of an audio message) unless it has a fitting one, and a mark
/// of its message in front so that two files of one name do not overwrite
/// each other.
fn saved_name(name: &str, event_id: &str, ending: Option<&'static str>, sound: bool) -> String {
    let mut name = safe_file_name(name);
    let fits = if sound {
        named_as_sound(&name)
    } else {
        opened_by_itself(&name)
    };
    if let Some(ending) = ending
        && !fits
    {
        name = format!("{name}.{ending}");
    }
    let mark = hex::encode(&<sha2::Sha256 as sha2::Digest>::digest(event_id.as_bytes())[..3]);
    format!("{mark}-{name}")
}

/// A saved attachment's name without the mark [`saved_name`] put in
/// front: what its sender called it, for telling the user about it.
fn unmarked(saved: &str) -> &str {
    saved.split_once('-').map_or(saved, |(_, name)| name)
}

/// What is done with a downloaded attachment saved as `name`. `audio`:
/// it came as an audio message; `sound`: it begins like sound
/// ([`sound_ending`]); `hand_over`: an app shows files itself.
fn way_to_open(name: &str, audio: bool, sound: bool, hand_over: bool) -> Opened {
    // What came as sound or is called like sound, and does not begin
    // like it, is something else under that name (a list of addresses a
    // player would fetch): nothing gets to open it, whichever kind of
    // message it was sent as.
    let not_the_sound_it_says = (audio || named_as_sound(name)) && !sound;
    if not_the_sound_it_says || !opened_by_itself(name) {
        Opened::Kept
    } else if hand_over {
        Opened::Handed
    } else if audio && named_as_sound(name) {
        Opened::Playing
    } else {
        Opened::Shown
    }
}

/// Download the attachment of a message of `timeline` and open it
/// ([`Command::OpenMedia`](super::Command::OpenMedia)); what the user is
/// told of it.
pub(super) async fn open_media(client: &Client, timeline: &Timeline, event_id: String) -> Update {
    match download_and_open(client, timeline, &event_id).await {
        Ok((path, Opened::Handed)) => Update::MediaFile {
            event_id,
            path: path.display().to_string(),
        },
        Ok((path, Opened::Kept)) => Update::MediaKept {
            event_id,
            name: unmarked(&path.file_name().unwrap_or_default().to_string_lossy()).to_owned(),
            path: path.display().to_string(),
        },
        Ok((_, Opened::Playing)) => Update::Notice("Playing; /stop ends it.".to_owned()),
        Ok((path, Opened::Shown)) => Update::Notice(format!("Opened {}", path.display())),
        Err(error) => Update::Notice(format!("{error:#}")),
    }
}

/// Download an attachment and open it. Returns where it was saved, and
/// whether it is being played here (audio, with mpv) rather than handed
/// to the desktop.
async fn download_and_open(
    client: &Client,
    timeline: &Timeline,
    event_id: &str,
) -> Result<(PathBuf, Opened)> {
    let event = timeline
        .item_by_event_id(&EventId::parse(event_id)?)
        .await
        .ok_or_else(|| anyhow!("that message is no longer loaded"))?;
    let message = event
        .content()
        .as_message()
        .ok_or_else(|| anyhow!("nothing to open here"))?;
    let (source, name) = match message.msgtype() {
        MessageType::Image(content) => (content.source.clone(), content.filename().to_owned()),
        MessageType::File(content) => (content.source.clone(), content.filename().to_owned()),
        MessageType::Audio(content) => (content.source.clone(), content.filename().to_owned()),
        MessageType::Video(content) => (content.source.clone(), content.filename().to_owned()),
        _ => bail!("this message has no attachment"),
    };

    let bytes = client
        .media()
        .get_media_content(
            &MediaRequestParameters {
                source,
                format: MediaFormat::File,
            },
            true,
        )
        .await
        .context("could not download the attachment")?;

    let dir = crate::folders::cache()
        .context("no cache directory")?
        .join("media");
    // What an encrypted room sent lies here decrypted.
    crate::folders::private_dir(&dir)?;
    let audio = matches!(message.msgtype(), MessageType::Audio(_));
    let ending = match message.msgtype() {
        MessageType::Image(_) => picture_ending(&bytes),
        MessageType::Audio(_) => sound_ending(&bytes),
        _ => None,
    };
    let path = dir.join(saved_name(&name, event_id, ending, audio));
    crate::folders::write_private(&path, &bytes)?;

    let hand_over = HAND_MEDIA_OVER.load(std::sync::atomic::Ordering::Relaxed);
    let way = way_to_open(
        &path.to_string_lossy(),
        audio,
        sound_ending(&bytes).is_some(),
        hand_over,
    );
    match way {
        Opened::Kept | Opened::Handed => return Ok((path, way)),
        // Without mpv the desktop's player gets it.
        Opened::Playing if play_audio(&path) => return Ok((path, way)),
        Opened::Playing | Opened::Shown => {}
    }
    open_with_desktop(path.as_os_str())
        .with_context(|| format!("saved to {}, but could not start a viewer", path.display()))?;
    Ok((path, Opened::Shown))
}

#[cfg(test)]
mod tests {
    use super::safe_file_name;

    #[test]
    fn only_harmless_kinds_of_file_are_opened_and_under_a_name_that_fits() {
        use super::{
            Opened, opened_by_itself, picture_ending, saved_name, sound_ending, way_to_open,
        };
        assert!(opened_by_itself("Holiday.PNG") && opened_by_itself("minutes.pdf"));
        for name in [
            "holiday.bat",
            "setup.exe",
            "page.html",
            "x.desktop",
            "run.sh",
            "noending",
            // A browser would run its scripts.
            "drawing.svg",
        ] {
            assert!(!opened_by_itself(name), "{name}");
        }
        // A picture is called what it is; anything else keeps its name.
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        assert_eq!(picture_ending(&png), Some("png"));
        assert!(
            saved_name("holiday.bat", "$1", picture_ending(&png), false)
                .ends_with("-holiday.bat.png")
        );
        assert!(
            saved_name("holiday.png", "$1", picture_ending(&png), false).ends_with("-holiday.png")
        );
        assert_ne!(
            saved_name("a.png", "$1", None, false),
            saved_name("a.png", "$2", None, false)
        );
        assert!(
            saved_name("../../CON.txt", "$1", None, false).ends_with("-_.._CON.txt")
                || saved_name("CON.txt", "$1", None, false).ends_with("-_CON.txt")
        );
        assert_eq!(super::safe_file_name("nul"), "_nul");
        assert_eq!(super::safe_file_name("com1.txt"), "_com1.txt");
        // Sound is sound; a list of addresses is not.
        assert_eq!(sound_ending(b"OggS\0\x02"), Some("ogg"));
        assert_eq!(sound_ending(b"ID3\x04"), Some("mp3"));
        assert_eq!(sound_ending(b"RIFF\0\0\0\0WAVEfmt "), Some("wav"));
        assert_eq!(sound_ending(b"#EXTM3U\nhttps://example.org/a.mp3"), None);
        assert_eq!(sound_ending(b"https://x"), None);

        // Hand a file to the app only when it is of a kind that is
        // opened. An audio message that begins like sound is played.
        assert_eq!(way_to_open("a.png", false, false, false), Opened::Shown);
        assert_eq!(way_to_open("voice.ogg", true, true, false), Opened::Playing);
        // A sound file sent as a file goes to the desktop's player.
        assert_eq!(way_to_open("song.mp3", false, true, false), Opened::Shown);
        for name in ["invoice.html", "x.svg", "page.webarchive", "model.usdz"] {
            assert_eq!(
                way_to_open(name, false, false, false),
                Opened::Kept,
                "{name}"
            );
            assert_eq!(
                way_to_open(name, false, false, true),
                Opened::Kept,
                "{name}"
            );
        }
        assert_eq!(way_to_open("a.png", false, false, true), Opened::Handed);
        assert_eq!(way_to_open("voice.ogg", true, true, true), Opened::Handed);
        // The user is told of a kept file by its sender's name.
        let saved = saved_name("in-voice 3.html", "$1", None, false);
        assert_eq!(super::unmarked(&saved), "in-voice 3.html");
    }

    #[test]
    fn what_is_called_like_sound_and_is_none_reaches_no_player_as_a_file_or_video_either() {
        use super::{Opened, saved_name, sound_ending, way_to_open};
        // A list of addresses called `voice.ogg`, sent as a file or as a
        // video: the desktop would hand it to its player by its name.
        let list = b"#EXTM3U\nhttps://example.org/a.mp3";
        let name = saved_name("voice.ogg", "$1", None, false);
        let sound = sound_ending(list).is_some();
        for hand_over in [false, true] {
            assert_eq!(way_to_open(&name, false, sound, hand_over), Opened::Kept);
        }
        // Real sound sent as a file opens as before, and so does what is
        // not called like sound.
        let sound = sound_ending(b"OggS\0\x02").is_some();
        assert_eq!(way_to_open(&name, false, sound, false), Opened::Shown);
        assert_eq!(way_to_open("film.mp4", false, false, false), Opened::Shown);
        assert_eq!(way_to_open("notes.pdf", false, false, true), Opened::Handed);
    }

    #[test]
    fn an_audio_message_that_is_not_sound_reaches_no_player() {
        use super::{Opened, saved_name, sound_ending, way_to_open};
        // A list of addresses called `voice.ogg`: neither mpv nor the
        // desktop's player (nor the app) gets it.
        let list = b"#EXTM3U\nhttps://example.org/a.mp3";
        let name = saved_name("voice.ogg", "$1", sound_ending(list), true);
        assert!(name.ends_with("-voice.ogg"), "{name}");
        for hand_over in [false, true] {
            assert_eq!(way_to_open(&name, true, false, hand_over), Opened::Kept);
        }
        // A list that begins like sound, under a list's name: saved as
        // the sound it begins like, so that mpv does not read it by its
        // name.
        let name = saved_name("voice.m3u", "$1", sound_ending(b"OggS\nhttps://x"), true);
        assert!(name.ends_with("-voice.m3u.ogg"), "{name}");
        assert_eq!(way_to_open(&name, true, true, false), Opened::Playing);
        // Also under a name that is opened, but not as sound.
        let name = saved_name("voice.txt", "$1", sound_ending(b"OggS\0"), true);
        assert!(name.ends_with("-voice.txt.ogg"), "{name}");
        // And never played under a name mpv could read as a list.
        assert_eq!(way_to_open("voice.txt", true, true, false), Opened::Shown);
        assert_eq!(way_to_open("voice.m3u", true, true, false), Opened::Kept);
        // A voice message without an ending still plays.
        let name = saved_name("Voice message", "$1", sound_ending(b"OggS\0"), true);
        assert_eq!(way_to_open(&name, true, true, false), Opened::Playing);
    }

    #[test]
    fn a_long_attachment_name_is_cut_to_one_that_can_be_saved() {
        // Longer than a file name may be (255 bytes), in letters of two
        // bytes each.
        let long = format!("{}.pdf", "ä".repeat(200));
        let saved = super::saved_name(&long, "$event", None, false);
        assert!(saved.len() < 200, "{}", saved.len());
        assert!(saved.ends_with(".pdf"));
        assert!(super::opened_by_itself(&saved));
        // A name without an ending, and one that fits, as it is.
        assert_eq!(safe_file_name(&"x".repeat(400)).len(), super::MAX_FILE_NAME);
        assert_eq!(safe_file_name("notes.txt"), "notes.txt");
    }

    #[test]
    fn a_downloaded_file_s_name_cannot_leave_its_folder() {
        assert_eq!(safe_file_name("cat picture-1.png"), "cat picture-1.png");
        assert_eq!(safe_file_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_file_name("a\\b:c"), "a_b_c");
        assert_eq!(safe_file_name(".bashrc"), "bashrc");
        assert_eq!(safe_file_name(" .. "), "attachment");
        assert_eq!(safe_file_name(""), "attachment");
        assert_eq!(safe_file_name("grüße.txt"), "grüße.txt");
    }
}

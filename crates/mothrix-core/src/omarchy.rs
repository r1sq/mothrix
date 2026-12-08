// SPDX-License-Identifier: MPL-2.0

//! The colours of the theme Omarchy (the Arch Linux setup) has chosen, as
//! a theme named "omarchy". Omarchy writes the palette of its current
//! theme to `colors.toml` whenever one is set, and recolours its own apps
//! from it; mothrix reads the same file. Omarchy 4 keeps it under
//! `~/.local/state/omarchy/current/theme/`, Omarchy 3 under
//! `~/.config/omarchy/current/theme/` (with ANSI-numbered keys then).

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::theme::{Palette, Rgb, SENDER_COLORS};

/// The name of the theme that follows Omarchy's.
pub const NAME: &str = "omarchy";

/// Where Omarchy keeps the palette of its current theme, the newer layout
/// first; none where Omarchy is not installed.
pub fn colors_file() -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .unwrap_or_else(|| home.join(".local/state"));
    [
        state.join("omarchy/current/theme/colors.toml"),
        home.join(".config/omarchy/current/theme/colors.toml"),
    ]
    .into_iter()
    .find(|file| file.is_file())
}

/// What changes when Omarchy sets another theme: the file and when it was
/// written. Omarchy replaces the whole folder, so a new theme is always a
/// new file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp(PathBuf, Option<SystemTime>, u64);

pub fn stamp(file: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(file).ok()?;
    Some(Stamp(file.to_owned(), meta.modified().ok(), meta.len()))
}

/// The current Omarchy theme as a palette; none where Omarchy is not
/// installed or its file says too little.
pub fn palette() -> Option<Palette> {
    palette_of(&std::fs::read_to_string(colors_file()?).ok()?)
}

/// A palette from the text of Omarchy's `colors.toml`. The names Omarchy 4
/// gives its colours come first, then its short and ANSI-numbered ones
/// (Omarchy 3); a theme needs at least a foreground.
pub fn palette_of(text: &str) -> Option<Palette> {
    let table: toml::Table = toml::from_str(text).ok()?;
    let get = |keys: &[&str]| {
        keys.iter().find_map(|key| {
            table
                .get(*key)
                .and_then(|value| value.as_str())
                .and_then(Rgb::parse)
        })
    };
    let fg = get(&["foreground", "fg", "color7"])?;
    let background = get(&["background", "bg", "color0"]).unwrap_or(Rgb(0, 0, 0));
    let red = get(&["red", "color1"]).unwrap_or(Rgb(0xe0, 0x56, 0x5b));
    let green = get(&["green", "color2"]).unwrap_or(Rgb(0xa9, 0xc9, 0x8a));
    let yellow = get(&["yellow", "color3"]).unwrap_or(Rgb(0xe0, 0xaf, 0x68));
    let blue = get(&["blue", "color4"]).unwrap_or(fg);
    let magenta = get(&["bright_magenta", "magenta", "color13", "color5"]).unwrap_or(blue);
    let cyan = get(&["bright_cyan", "cyan", "color14", "color6"]).unwrap_or(blue);
    let orange = get(&["orange", "bright_yellow", "color11"]).unwrap_or(yellow);
    let accent = get(&["accent"]).unwrap_or(blue);
    let senders: [Rgb; SENDER_COLORS] = [accent, magenta, cyan, green, yellow, orange];
    Some(Palette {
        name: NAME.into(),
        background,
        fg,
        dim: get(&["dark_foreground", "dark_fg", "color8", "muted"]).unwrap_or(fg),
        accent,
        border: get(&["muted", "color8", "lighter_background", "color0"]).unwrap_or(fg),
        selection_bg: get(&[
            "selection",
            "lighter_background",
            "color0",
            "selection_background",
        ])
        .unwrap_or(background),
        selection_fg: get(&[
            "bright_foreground",
            "bright_fg",
            "selection_foreground",
            "foreground",
        ])
        .unwrap_or(fg),
        unread: yellow,
        mention: red,
        error: red,
        success: green,
        senders,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omarchy_4_names_its_colours() {
        let palette = palette_of(
            r##"
            mode = "dark"
            accent = "#7aa2f7"
            selection = "#292e42"
            muted = "#414868"
            background = "#1a1b26"
            foreground = "#a9b1d6"
            dark_foreground = "#565f89"
            bright_foreground = "#c0caf5"
            red = "#f7768e"
            yellow = "#e0af68"
            orange = "#eb927b"
            green = "#9ece6a"
            cyan = "#449dab"
            blue = "#7aa2f7"
            bright_magenta = "#bb9af7"
            bright_cyan = "#0db9d7"
            "##,
        )
        .unwrap();
        assert_eq!(palette.name, "omarchy");
        assert_eq!(palette.fg, Rgb::hex(0xa9b1d6));
        assert_eq!(palette.dim, Rgb::hex(0x565f89));
        assert_eq!(palette.border, Rgb::hex(0x414868));
        assert_eq!(palette.selection_bg, Rgb::hex(0x292e42));
        assert_eq!(palette.selection_fg, Rgb::hex(0xc0caf5));
        assert_eq!(palette.unread, Rgb::hex(0xe0af68));
        assert_eq!(palette.mention, Rgb::hex(0xf7768e));
        assert_eq!(palette.success, Rgb::hex(0x9ece6a));
        assert_eq!(palette.senders[1], Rgb::hex(0xbb9af7));
        assert_eq!(palette.senders[5], Rgb::hex(0xeb927b));
    }

    #[test]
    fn omarchy_3_numbers_them() {
        let palette = palette_of(
            r##"
            accent = "#7aa2f7"
            foreground = "#a9b1d6"
            background = "#1a1b26"
            selection_foreground = "#c0caf5"
            selection_background = "#7aa2f7"
            color0 = "#32344a"
            color1 = "#f7768e"
            color2 = "#9ece6a"
            color3 = "#e0af68"
            color4 = "#7aa2f7"
            color8 = "#444b6a"
            color11 = "#ff9e64"
            color13 = "#bb9af7"
            "##,
        )
        .unwrap();
        assert_eq!(palette.dim, Rgb::hex(0x444b6a));
        assert_eq!(palette.selection_bg, Rgb::hex(0x32344a));
        assert_eq!(palette.selection_fg, Rgb::hex(0xc0caf5));
        assert_eq!(palette.mention, Rgb::hex(0xf7768e));
        assert_eq!(palette.senders[5], Rgb::hex(0xff9e64));
    }

    #[test]
    fn too_little_is_no_theme() {
        assert_eq!(palette_of("accent = \"#123456\""), None);
        assert_eq!(palette_of("not toml at all ["), None);
        // Legacy short names do.
        assert!(palette_of("fg = \"#ffffff\"").is_some());
    }
}

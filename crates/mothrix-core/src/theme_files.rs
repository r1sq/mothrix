// SPDX-License-Identifier: MPL-2.0

//! Themes that other programs keep for mothrix, followed while it runs:
//! Omarchy's current one ([`crate::omarchy`]), and each file in mothrix's
//! themes folder (`~/.config/mothrix/themes/NAME.toml`), which a desktop's
//! theming writes there: Noctalia's template (`packaging/noctalia/`),
//! or one of matugen, wallust or pywal. A file holds what a theme in the
//! config file does (`[[themes]]`), without its name: the file's name is
//! the theme's.

use std::path::{Path, PathBuf};

use crate::config::CustomTheme;
use crate::omarchy;
use crate::theme::{self, BUILT_IN, Palette};

/// Where other programs put themes for mothrix.
pub fn folder() -> Option<PathBuf> {
    Some(crate::folders::config()?.join("themes"))
}

/// What says that a theme was changed, added or taken away: the files
/// and when each was written. Looked at every two seconds.
pub fn stamp() -> Vec<omarchy::Stamp> {
    let mut files: Vec<PathBuf> = omarchy::colors_file().into_iter().collect();
    files.extend(folder().map(|dir| theme_files(&dir)).unwrap_or_default());
    files
        .iter()
        .filter_map(|file| omarchy::stamp(file))
        .collect()
}

/// Look every two seconds whether a theme was changed, added or taken
/// away ([`stamp`]; a look is a few file lookups), and hand `changed`
/// the themes as they are then ([`all`]). Ends when `changed` says
/// nobody hears any more. Both front ends run it.
pub async fn watch(mut changed: impl FnMut((Vec<Palette>, Vec<String>)) -> bool) {
    let mut seen = stamp();
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let now = stamp();
        if now != seen {
            seen = now;
            if !changed(all()) {
                break;
            }
        }
    }
}

/// Omarchy's theme where it is installed, then the folder's in the order
/// of their names, and what could not be read of the folder's (those
/// are left out).
pub fn all() -> (Vec<Palette>, Vec<String>) {
    let mut themes: Vec<Palette> = omarchy::palette().into_iter().collect();
    let mut problems = Vec::new();
    for file in folder().map(|dir| theme_files(&dir)).unwrap_or_default() {
        let name = name_of(&file);
        let theme = std::fs::read_to_string(&file)
            .map_err(|error| format!("theme '{name}': {error}"))
            .and_then(|text| read(&name, &text));
        match theme {
            Ok(theme) if theme::find(BUILT_IN, &theme.name).is_some() => problems.push(format!(
                "theme file '{name}': a built-in theme has that name"
            )),
            Ok(theme) if theme::find(&themes, &theme.name).is_some() => {
                problems.push(format!("theme file '{name}': that name is taken"))
            }
            Ok(theme) => themes.push(theme),
            Err(problem) => problems.push(problem),
        }
    }
    (themes, problems)
}

/// A theme named `name` from the text of its file.
pub fn read(name: &str, text: &str) -> Result<Palette, String> {
    let mut table: toml::Table = toml::from_str(text)
        .map_err(|error| format!("theme file '{name}': {}", error.message()))?;
    table.insert("name".to_owned(), toml::Value::String(name.to_owned()));
    let entry: CustomTheme = table
        .try_into()
        .map_err(|error: toml::de::Error| format!("theme file '{name}': {}", error.message()))?;
    theme::custom(&entry)
}

/// The theme files of a folder (`*.toml`), in the order of their names.
fn theme_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml") && path.is_file())
        .filter(|path| !name_of(path).trim().is_empty())
        .collect();
    files.sort();
    files
}

fn name_of(file: &Path) -> String {
    file.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Rgb;

    #[test]
    fn a_file_is_a_theme_named_after_it() {
        let theme = read(
            "noctalia",
            r##"
            base = "nord"
            fg = "#e6e1e5"
            accent = "#d0bcff"
            senders = ["#d0bcff", "#ccc2dc"]
            "##,
        )
        .unwrap();
        assert_eq!(theme.name, "noctalia");
        assert_eq!(theme.fg, Rgb::hex(0xe6e1e5));
        assert_eq!(theme.accent, Rgb::hex(0xd0bcff));
        assert_eq!(theme.senders[2], Rgb::hex(0xd0bcff));
        // What it leaves out comes from its base.
        let nord = theme::find(BUILT_IN, "nord").unwrap();
        assert_eq!(theme.unread, nord.unread);
    }

    #[test]
    fn the_file_name_wins_over_a_name_inside() {
        let theme = read("wallust", "name = \"other\"\nfg = \"#ffffff\"").unwrap();
        assert_eq!(theme.name, "wallust");
    }

    #[test]
    fn what_cannot_be_read_says_which_file() {
        let problem = read("noctalia", "fg = \"white\"").unwrap_err();
        assert!(problem.contains("noctalia"), "{problem}");
        let problem = read("noctalia", "fg = [").unwrap_err();
        assert!(problem.starts_with("theme file 'noctalia'"), "{problem}");
        let problem = read("noctalia", "senders = \"#ffffff\"").unwrap_err();
        assert!(problem.starts_with("theme file 'noctalia'"), "{problem}");
    }

    #[test]
    fn the_folder_lists_toml_files_by_name() {
        let dir = std::env::temp_dir().join(format!("mothrix-theme-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for file in ["b.toml", "a.toml", "notes.txt", ".toml"] {
            std::fs::write(dir.join(file), "").unwrap();
        }
        let names: Vec<String> = theme_files(&dir).iter().map(|file| name_of(file)).collect();
        assert_eq!(names, ["a", "b"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

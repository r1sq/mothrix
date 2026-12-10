// SPDX-License-Identifier: MPL-2.0

//! What the user can set: the preferences the settings dialog changes and
//! the config file stores (as fields at its top level).

use serde::{Deserialize, Serialize};

use crate::languagetool;

/// Order of rooms inside each sidebar section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortMode {
    /// Most recent activity first (the order the server reports).
    #[default]
    Recent,
    Name,
    /// Rooms with mentions, then unread rooms, then the rest by activity.
    Unread,
    /// In the user's own sections, the order they gave the rooms (the
    /// order of [`crate::model::Section::rooms`]); elsewhere by activity.
    Own,
}

impl SortMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "recent",
            Self::Name => "name",
            Self::Unread => "unread",
            Self::Own => "own",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Recent => Self::Name,
            Self::Name => Self::Unread,
            Self::Unread => Self::Own,
            Self::Own => Self::Recent,
        }
    }

    pub fn from_label(label: &str) -> Self {
        match label.trim() {
            "name" => Self::Name,
            "unread" => Self::Unread,
            "own" => Self::Own,
            _ => Self::Recent,
        }
    }
}

/// The preferences the settings dialog changes (besides the theme), as
/// the UI holds them and the config file stores them. Their defaults are
/// the ones here, for a new file and a fresh UI alike.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prefs {
    /// Sidebar order: "recent", "name" or "unread".
    #[serde(default, with = "sort_label")]
    pub sort: SortMode,
    /// Desktop notifications for new messages (default on).
    #[serde(default = "default_true")]
    pub notifications: bool,
    /// How pictures are drawn: "auto", "kitty", "sixel", "blocks" or "off".
    #[serde(default = "default_images")]
    pub images: String,
    /// A desktop notification says who wrote and the message's first
    /// line (default on); off: only the room and "New message". The
    /// iPhone's come from its notification extension, and iOS has "Show
    /// Previews" for them.
    #[serde(default = "default_true")]
    pub notification_text: bool,
    /// Underline misspelled words in the message box (default on).
    #[serde(default = "default_true")]
    pub spellcheck: bool,
    /// Show joins, leaves and other room changes (default on).
    #[serde(default = "default_true")]
    pub room_events: bool,
    /// Rooms and people in one sidebar section (default: two).
    #[serde(default)]
    pub mixed_list: bool,
    /// Rooms of a space are listed under the space's name (default on).
    #[serde(default = "default_true")]
    pub spaces: bool,
    /// Tell rooms when you are writing (default on).
    #[serde(default = "default_true")]
    pub typing_notices: bool,
    /// Show who has read up to which message (default on).
    #[serde(default = "default_true")]
    pub read_receipts: bool,
    /// Read receipts as how many have read, not who (default off: names).
    #[serde(default)]
    pub read_receipts_count: bool,
    /// Ask the homeserver what is behind links in messages (default off:
    /// the server learns the addresses, also from encrypted rooms).
    #[serde(default)]
    pub link_previews: bool,
    /// Dictionaries to check spelling with, like ["de_DE", "en_US"].
    /// Empty (the default): the system's language and US English.
    #[serde(default)]
    pub spell_languages: Vec<String>,
    /// Address of a LanguageTool server for grammar checking, like
    /// "https://lt.example.org". Empty (the default): not used. What
    /// you write is sent to that server.
    #[serde(default)]
    pub languagetool_url: String,
    /// Languages LanguageTool checks in, like ["de-DE", "en-US"]: the
    /// text is checked in each and every sentence keeps the one that fits.
    /// Empty (the default): the server detects one language per message.
    #[serde(default)]
    pub languagetool_languages: Vec<String>,
    /// Account of the paid LanguageTool service (server
    /// "https://api.languagetoolplus.com"): e-mail and API key.
    #[serde(default)]
    pub languagetool_username: String,
    #[serde(default)]
    pub languagetool_api_key: String,
    /// A proxy for every connection, like "http://proxy:3128" (or
    /// socks5://…), for networks without a direct way out. Empty (the
    /// default): the environment's (`HTTPS_PROXY`, `HTTP_PROXY`,
    /// `ALL_PROXY`, but for the hosts in `NO_PROXY`) if set, else direct.
    /// Used from the next start (and by new sign-ins).
    #[serde(default)]
    pub proxy: String,
    /// Fold messages longer than this many lines; 0 shows all in full.
    #[serde(default = "default_long_messages")]
    pub long_messages: usize,
    /// Look for a new release on GitHub after the start and then daily
    /// (default on; only release builds and packaged ones look, see
    /// `update.rs`). GitHub then sees the address mothrix runs from.
    #[serde(default = "default_true")]
    pub updates: bool,
    /// The unread view lists the pinned rooms too, read or not, above
    /// what is unread (default off).
    #[serde(default)]
    pub unread_pinned: bool,
    /// Own sections the unread view lists too, read or not, each with its
    /// subsections (by name, as on this device: what travels with the
    /// account are the sections, not this).
    #[serde(default)]
    pub unread_sections: Vec<String>,
    /// What the iPhone's room list shows beside a room: "pictures" (the
    /// room's or person's picture, initials where there is none; the
    /// default), "initials", or "off". The terminal shows none.
    #[serde(default = "default_avatars")]
    pub avatars: String,
    /// The terminal's room list, in columns (default 32). A narrower
    /// terminal shows less of it, or none.
    #[serde(default = "default_room_list_width")]
    pub room_list_width: u16,
    /// The terminal's room info beside the conversation, open or not
    /// (default closed).
    #[serde(default)]
    pub info_panel: bool,
    /// Its width in columns (default 44).
    #[serde(default = "default_info_panel_width")]
    pub info_panel_width: u16,
    /// The emoji a double tap on a message reacts with, on the iPhone.
    /// Empty (the default): a double tap does nothing.
    #[serde(default)]
    pub double_tap_reaction: String,
}

fn default_avatars() -> String {
    "pictures".to_owned()
}

fn default_room_list_width() -> u16 {
    32
}

fn default_info_panel_width() -> u16 {
    44
}

impl Default for Prefs {
    fn default() -> Self {
        toml::from_str("").expect("every preference has a default")
    }
}

impl Prefs {
    /// The same with what was typed by hand tidied up: spaces around the
    /// texts, an empty picture mode, languages spelled like "de".
    pub fn tidied(&self, dictionaries: &[String]) -> Self {
        let images = self.images.trim();
        Self {
            images: if images.is_empty() {
                default_images()
            } else {
                images.to_owned()
            },
            avatars: match self.avatars.trim() {
                mode @ ("pictures" | "initials" | "off") => mode.to_owned(),
                _ => default_avatars(),
            },
            spell_languages: self
                .spell_languages
                .iter()
                .fold(Vec::new(), |mut kept, language| {
                    let language = language.trim();
                    if !language.is_empty() && !kept.iter().any(|known| known == language) {
                        kept.push(language.to_owned());
                    }
                    kept
                }),
            languagetool_url: self.languagetool_url.trim().to_owned(),
            proxy: self.proxy.trim().to_owned(),
            double_tap_reaction: self.double_tap_reaction.trim().to_owned(),
            languagetool_username: self.languagetool_username.trim().to_owned(),
            languagetool_api_key: self.languagetool_api_key.trim().to_owned(),
            languagetool_languages: languagetool::parse_languages(
                &self.languagetool_languages.join(","),
                &languagetool::preferred_variants(dictionaries),
            ),
            ..self.clone()
        }
    }

    /// The same with one preference changed: `name` as the config file
    /// spells it, `value` as it is written there (a switch `true` or
    /// `false`, the order "recent", a list of names). Who changes a
    /// setting names that one, and need not know the others. The error
    /// says what is wrong; then there is nothing new.
    pub fn with(&self, name: &str, value: serde_json::Value) -> Result<Self, String> {
        let mut all = serde_json::to_value(self).map_err(|error| error.to_string())?;
        match all.as_object_mut().and_then(|all| all.get_mut(name)) {
            Some(old) => *old = value.clone(),
            None => return Err(format!("There is no setting called “{name}”.")),
        }
        let wrong = || format!("“{name}” cannot be {value}.");
        let changed: Self = serde_json::from_value(all).map_err(|_| wrong())?;
        // The config file is read leniently (an order it does not know is
        // "recent"); a change that would not be kept as given is refused.
        let kept = serde_json::to_value(&changed).map_err(|error| error.to_string())?;
        if kept.get(name) != Some(&value) {
            return Err(wrong());
        }
        let reaction = &changed.double_tap_reaction;
        if name == "double_tap_reaction"
            && !reaction.is_empty()
            && !crate::emoji::is_emoji(reaction)
        {
            return Err(format!("“{reaction}” is not one emoji."));
        }
        Ok(changed)
    }

    /// The dictionaries to check spelling with: the ones chosen, or the
    /// system's language and US English.
    pub fn dictionaries(&self) -> Vec<String> {
        if self.spell_languages.is_empty() {
            crate::spell::default_languages()
        } else {
            self.spell_languages.clone()
        }
    }

    /// Whether the unread view lists the own section `name` too: picked
    /// itself, or its parent is.
    pub fn unread_keeps_section(&self, name: &str) -> bool {
        let parent = crate::sections::parent_name(name);
        self.unread_sections
            .iter()
            .any(|kept| *kept == name || Some(kept.as_str()) == parent)
    }

    /// Pick the own section `name` for the unread view, or no longer.
    pub fn keep_section_unread(&mut self, name: &str, keep: bool) {
        self.unread_sections.retain(|kept| kept != name);
        if keep {
            self.unread_sections.push(name.to_owned());
        }
    }

    /// The own section `from` is called `to` now, and its subsections
    /// with it: what was picked for the unread view stays picked.
    pub(crate) fn section_renamed(&mut self, from: &str, to: &str) {
        let prefix = format!("{from}/");
        for kept in &mut self.unread_sections {
            if kept == from {
                *kept = to.to_owned();
            } else if let Some(rest) = kept.strip_prefix(&prefix) {
                *kept = format!("{to}/{rest}");
            }
        }
    }

    /// The own section `name` is gone, with its subsections.
    pub(crate) fn section_removed(&mut self, name: &str) {
        let prefix = format!("{name}/");
        self.unread_sections
            .retain(|kept| kept != name && !kept.starts_with(&prefix));
    }
}

/// The sort order as its label in the file.
mod sort_label {
    use serde::{Deserialize, Deserializer, Serializer};

    use super::SortMode;

    pub fn serialize<S: Serializer>(sort: &SortMode, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(sort.label())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<SortMode, D::Error> {
        Ok(SortMode::from_label(&String::deserialize(deserializer)?))
    }
}

fn default_long_messages() -> usize {
    15
}

fn default_images() -> String {
    "auto".to_owned()
}

fn default_true() -> bool {
    true
}

// SPDX-License-Identifier: MPL-2.0

//! The spelling languages: which dictionaries check the message box,
//! chosen in a list (the settings' "Spelling languages"). It lists the
//! dictionaries that are installed, the ones mothrix can download and the
//! ones chosen without a dictionary, each with a way to get it; a change
//! loads the dictionaries again at once. What was chosen is the
//! preference `spell_languages`; none chosen means the system's language
//! and US English.

use std::path::PathBuf;

use crossterm::event::KeyCode;

use super::*;
use crate::spell;

/// The list of languages, as it was when it opened (a download marks its
/// language installed).
#[derive(Clone, Debug, Default)]
pub struct SpellLanguages {
    pub cursor: usize,
    pub rows: Vec<LanguageRow>,
}

/// One language in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageRow {
    /// Like "de_DE".
    pub language: String,
    pub installed: bool,
    pub downloading: bool,
}

impl LanguageRow {
    /// Whether mothrix knows where to download its dictionary.
    pub fn downloadable(&self) -> bool {
        spell::download_urls(&self.language).is_some()
    }
}

impl SpellLanguages {
    /// The installed languages first, then those that can be downloaded
    /// or are chosen without a dictionary; each part in alphabetical
    /// order, so that rows do not move while they are ticked.
    pub fn new(installed: &[String], chosen: &[String]) -> Self {
        let mut rows: Vec<LanguageRow> = Vec::new();
        let others = chosen.iter().cloned().chain(
            spell::DOWNLOADABLE
                .iter()
                .map(|(language, _)| (*language).to_owned()),
        );
        for language in installed.iter().cloned().chain(others) {
            if !rows.iter().any(|row| row.language == language) {
                rows.push(LanguageRow {
                    installed: installed.contains(&language),
                    language,
                    downloading: false,
                });
            }
        }
        rows.sort_by(|a, b| (!a.installed, &a.language).cmp(&(!b.installed, &b.language)));
        Self { cursor: 0, rows }
    }
}

impl App {
    /// The list of spelling languages (the settings' row).
    pub(super) fn open_spell_languages(&mut self) {
        let installed = spell::available_languages(&self.dictionary_dirs);
        let mut list = SpellLanguages::new(&installed, &self.state.prefs.dictionaries());
        // The cursor on the first language in use.
        let chosen = self.state.prefs.dictionaries();
        list.cursor = list
            .rows
            .iter()
            .position(|row| chosen.contains(&row.language))
            .unwrap_or(0);
        self.overlays.open(list);
    }

    pub(super) fn on_spell_languages_key(&mut self, key: KeyEvent) {
        let Some(list) = self.overlays.get_mut::<SpellLanguages>() else {
            return;
        };
        let count = list.rows.len().max(1);
        match key.code {
            KeyCode::Esc => self.overlays.close::<SpellLanguages>(),
            KeyCode::Up | KeyCode::Char('k') => list.cursor = (list.cursor + count - 1) % count,
            KeyCode::Down | KeyCode::Char('j') => list.cursor = (list.cursor + 1) % count,
            KeyCode::Char(' ') | KeyCode::Enter => {
                let at = list.cursor;
                self.choose_language(at);
            }
            KeyCode::Char('d') => {
                let at = list.cursor;
                self.download_language(at);
            }
            _ => {}
        }
    }

    /// Tick or untick the language in row `at`. One ticked without a
    /// dictionary is downloaded where mothrix knows how.
    pub(super) fn choose_language(&mut self, at: usize) {
        let Some(row) = self
            .overlays
            .get::<SpellLanguages>()
            .and_then(|list| list.rows.get(at))
            .cloned()
        else {
            return;
        };
        if let Some(list) = self.overlays.get_mut::<SpellLanguages>() {
            list.cursor = at;
        }
        let mut chosen = self.state.prefs.dictionaries();
        let ticked = !chosen.contains(&row.language);
        if ticked {
            chosen.push(row.language.clone());
        } else if chosen.len() == 1 {
            self.notice = Some(
                "One language stays: Spell check, in the settings, switches it off.".to_owned(),
            );
            return;
        } else {
            chosen.retain(|language| *language != row.language);
        }
        self.state.prefs.spell_languages = chosen;
        self.state.config_dirty = true;
        self.effects
            .push(Effect::LoadSpelling(self.state.prefs.dictionaries()));
        if ticked && !row.installed {
            if row.downloadable() {
                self.download_language(at);
            } else {
                self.notice = Some(format!(
                    "No dictionary for {}: {}.",
                    row.language,
                    spell::install_hint(&row.language)
                ));
            }
        }
    }

    /// Download the dictionary of row `at`, where mothrix knows how.
    pub(super) fn download_language(&mut self, at: usize) {
        let Some(row) = self
            .overlays
            .get_mut::<SpellLanguages>()
            .and_then(|list| list.rows.get_mut(at))
        else {
            return;
        };
        let language = row.language.clone();
        self.notice = Some(if row.installed {
            format!("The {language} dictionary is installed already.")
        } else if row.downloading {
            format!("The {language} dictionary is on its way.")
        } else if !row.downloadable() {
            format!(
                "mothrix cannot download {language}: {}.",
                spell::install_hint(&language)
            )
        } else {
            row.downloading = true;
            self.effects
                .push(Effect::DownloadDictionary(language.clone()));
            format!("Downloading the {language} dictionary…")
        });
    }

    /// A download asked for ended: into `Ok(folder)`, or with what went
    /// wrong. A language in use is loaded at once.
    pub fn dictionary_downloaded(&mut self, language: &str, result: Result<PathBuf, String>) {
        if let Some(row) = self
            .overlays
            .get_mut::<SpellLanguages>()
            .and_then(|list| list.rows.iter_mut().find(|row| row.language == language))
        {
            row.downloading = false;
            row.installed |= result.is_ok();
        }
        match result {
            Ok(folder) => {
                self.notice = Some(format!(
                    "The {language} dictionary is installed (in {}).",
                    folder.display()
                ));
                if self
                    .state
                    .prefs
                    .dictionaries()
                    .iter()
                    .any(|l| l == language)
                {
                    self.effects
                        .push(Effect::LoadSpelling(self.state.prefs.dictionaries()));
                }
            }
            Err(error) => {
                self.notice = Some(format!("The {language} dictionary: {error}"));
            }
        }
    }

    /// Dictionaries loaded (in the background, `checking::load`): those
    /// that loaded, the languages that have none installed, what is
    /// wrong with one. An answer for languages that are no longer the
    /// ones chosen is dropped.
    pub fn spelling_loaded(&mut self, loaded: crate::checking::Loaded) {
        if !self
            .checking
            .dictionaries_loaded(&self.state.prefs, &loaded)
        {
            return;
        }
        let news = loaded.missing != self.spell_missing;
        self.spell_missing = loaded.missing;
        self.spell_languages = loaded.languages;
        self.refresh_spelling();
        if news && !self.spell_missing.is_empty() && !self.overlays.is_open::<SpellLanguages>() {
            self.notice = Some(format!(
                "Spell check: no dictionary for {} (Alt+S, Spelling languages, gets one).",
                self.spell_missing.join(", ")
            ));
        }
        if let Some(problem) = loaded.problem {
            self.notice = Some(format!("Spell check: {problem}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checking::Loaded;
    use crossterm::event::KeyModifiers;

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn strings(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn app_with(installed: &[&str], chosen: &[&str]) -> App {
        let dir = std::env::temp_dir().join(format!(
            "mothrix-langs-{}-{}",
            std::process::id(),
            installed.join("-")
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for language in installed {
            std::fs::write(dir.join(format!("{language}.aff")), "SET UTF-8\n").unwrap();
            std::fs::write(dir.join(format!("{language}.dic")), "1\nhello\n").unwrap();
        }
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.dictionary_dirs = vec![dir];
        app.state.prefs.spell_languages = strings(chosen);
        app
    }

    fn rows(app: &App) -> Vec<(String, bool)> {
        app.overlays
            .get::<SpellLanguages>()
            .unwrap()
            .rows
            .iter()
            .map(|row| (row.language.clone(), row.installed))
            .collect()
    }

    #[test]
    fn installed_come_first_then_downloadable_and_chosen_ones() {
        let mut app = app_with(&["en_US", "xx_XX"], &["en_US", "fr_FR"]);
        app.open_spell_languages();
        let rows = rows(&app);
        assert_eq!(rows[..2], [("en_US".into(), true), ("xx_XX".into(), true)]);
        assert!(rows.contains(&("de_DE".into(), false)));
        assert!(rows.contains(&("fr_FR".into(), false)));
        assert_eq!(rows.iter().filter(|(l, _)| l == "en_US").count(), 1);
    }

    #[test]
    fn ticking_saves_loads_and_downloads_what_is_missing() {
        let mut app = app_with(&["en_US"], &["en_US"]);
        app.open_spell_languages();
        let german = rows(&app).iter().position(|(l, _)| l == "de_DE").unwrap();
        app.overlays.get_mut::<SpellLanguages>().unwrap().cursor = german;
        app.on_event(key(KeyCode::Char(' ')));
        assert_eq!(app.state.prefs.spell_languages, ["en_US", "de_DE"]);
        let effects = app.take_effects();
        assert!(effects.iter().any(
            |effect| matches!(effect, Effect::LoadSpelling(languages) if languages == &["en_US", "de_DE"])
        ));
        assert!(effects.iter().any(
            |effect| matches!(effect, Effect::DownloadDictionary(language) if language == "de_DE")
        ));
        assert!(
            effects
                .iter()
                .any(|effect| matches!(effect, Effect::SaveConfig))
        );
        // Done: the row is installed, and the languages load again.
        app.dictionary_downloaded("de_DE", Ok("/d".into()));
        assert!(rows(&app).contains(&("de_DE".into(), true)));
        assert!(
            app.take_effects()
                .iter()
                .any(|e| matches!(e, Effect::LoadSpelling(_)))
        );
        // Unticking; the last one stays.
        app.on_event(key(KeyCode::Enter));
        assert_eq!(app.state.prefs.spell_languages, ["en_US"]);
        let english = rows(&app).iter().position(|(l, _)| l == "en_US").unwrap();
        app.overlays.get_mut::<SpellLanguages>().unwrap().cursor = english;
        app.on_event(key(KeyCode::Enter));
        assert_eq!(app.state.prefs.spell_languages, ["en_US"]);
        assert!(app.notice.as_deref().unwrap().contains("switches it off"));
    }

    #[test]
    fn a_language_without_a_download_says_how_to_get_it() {
        let mut app = app_with(&["en_US"], &["en_US", "fr_FR"]);
        app.open_spell_languages();
        let french = rows(&app).iter().position(|(l, _)| l == "fr_FR").unwrap();
        app.overlays.get_mut::<SpellLanguages>().unwrap().cursor = french;
        app.on_event(key(KeyCode::Char('d')));
        assert!(app.notice.as_deref().unwrap().contains("hunspell-fr"));
        assert!(app.take_effects().is_empty());
    }

    #[test]
    fn a_missing_dictionary_is_said_once_and_old_answers_are_dropped() {
        let mut app = app_with(&["en_US"], &["en_US", "de_DE"]);
        let loaded = |asked: Vec<String>, languages: &[&str], missing: &[&str]| Loaded {
            asked,
            speller: None,
            languages: strings(languages),
            missing: strings(missing),
            problem: None,
        };
        let asked = app.state.prefs.dictionaries();
        app.spelling_loaded(loaded(asked.clone(), &["en_US"], &["de_DE"]));
        assert_eq!(app.spell_missing, ["de_DE"]);
        assert!(
            app.notice
                .as_deref()
                .unwrap()
                .contains("no dictionary for de_DE")
        );
        assert!(app.setting_value(Setting::SpellLanguages).contains("de_DE"));
        app.notice = None;
        app.spelling_loaded(loaded(asked, &["en_US"], &["de_DE"]));
        assert_eq!(app.notice, None);
        // The answer for what was chosen before is too late.
        app.spelling_loaded(loaded(strings(&["en_US"]), &[], &[]));
        assert_eq!(app.spell_missing, ["de_DE"]);
    }
}

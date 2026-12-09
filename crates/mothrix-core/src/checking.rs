// SPDX-License-Identifier: MPL-2.0

//! Checking the message box, alike in both front ends: the dictionaries
//! ([`spell`]) and a LanguageTool server ([`languagetool`]) over the text
//! being written, and what comes of them: the marks with their
//! corrections.
//!
//! [`Checking`] keeps the text last seen and its cursor, whether typing
//! paused, what LanguageTool was asked about and what it answered, the
//! words never marked and the dictionaries. A front end tells it what
//! the box holds ([`Checking::typed`]) and when typing paused
//! ([`Checking::paused`], after [`PAUSE`]), carries out the requests it
//! hands out ([`Checking::take_request`], [`Request::send`]) and gives it
//! the answers ([`Checking::answered`]); it draws [`Checking::marks`]. The
//! preferences are read at every look: a changed server, its languages
//! or the dictionaries the variants come from forget what was asked.
//!
//! What both front ends do on disk for it is here too: the words never
//! marked (`words.txt`, beside the config file) and loading the
//! dictionaries ([`load`]).

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use matrix_sdk::reqwest;

use crate::{
    composed,
    languagetool::{self, Access},
    model::{GrammarMatch, Member},
    prefs::Prefs,
    spell::{self, Speller},
};

/// How long the text has to stay as it is for typing to count as
/// paused: then the word at the cursor is checked too, and LanguageTool
/// is asked.
pub const PAUSE: Duration = Duration::from_millis(700);

/// How many corrections a mark offers at most.
const CORRECTIONS: usize = 5;

/// Something marked in the text: a word misspelled, or what LanguageTool
/// found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// Where it is in the text, in characters (end exclusive).
    pub start: usize,
    pub end: usize,
    /// The text there.
    pub word: String,
    /// What LanguageTool says is wrong; none for a word the dictionaries
    /// do not know.
    pub message: Option<String>,
    /// What to put there instead, best first: LanguageTool's; a
    /// dictionary's only where asked ([`Checking::with_suggestions`],
    /// [`Checking::suggest`]).
    pub suggestions: Vec<String>,
    /// A misspelled word, which can be ignored for good (drawn as one);
    /// otherwise grammar or style.
    pub spelling: bool,
}

/// What a look found changed ([`Checking::look`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Looked {
    /// The same text with the same findings: the cursor moved, or typing
    /// paused. What is offered about a mark may stay as it is.
    Moved,
    /// Another text, or something new is known about it.
    Anew,
}

/// LanguageTool to be asked about a text, with everything the request
/// needs as the preferences are now.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub text: String,
    pub access: Access,
    /// The languages to check in; none: the server detects one.
    pub languages: Vec<String>,
    /// The variants it is to prefer, from the dictionaries chosen.
    pub variants: String,
}

impl Request {
    /// Ask the server; the answer goes to [`Checking::answered`] with
    /// this request's text.
    pub async fn send(&self, http: &reqwest::Client) -> Result<Vec<GrammarMatch>, String> {
        languagetool::check_in(
            http,
            &self.access,
            &self.text,
            &self.languages,
            &self.variants,
        )
        .await
    }
}

/// The LanguageTool server as the preferences name it. What it found
/// stays only while this does not change.
#[derive(Clone, Debug, PartialEq)]
struct Server {
    access: Access,
    languages: Vec<String>,
    variants: String,
}

impl Server {
    fn of(prefs: &Prefs) -> Option<Self> {
        (!prefs.languagetool_url.trim().is_empty()).then(|| Self {
            access: Access {
                url: prefs.languagetool_url.clone(),
                username: prefs.languagetool_username.clone(),
                api_key: prefs.languagetool_api_key.clone(),
            },
            languages: prefs.languagetool_languages.clone(),
            variants: languagetool::preferred_variants(&prefs.dictionaries()),
        })
    }
}

/// What checking the message box keeps (see the module).
#[derive(Default)]
pub struct Checking {
    speller: Option<Arc<dyn Speller>>,
    /// Never marked (lower case).
    ignored: HashSet<String>,
    /// The box's text (none before the first [`Checking::typed`]) and
    /// where its cursor is, in characters.
    text: Option<String>,
    cursor: usize,
    /// Typing paused since the text last changed: the word at the cursor
    /// counts too, and LanguageTool may be asked.
    paused: bool,
    /// The text changed while typing: the front end is to wait for a
    /// pause ([`Checking::take_wait`]).
    wait: bool,
    /// The preferences as last read.
    spellcheck: bool,
    server: Option<Server>,
    /// The text LanguageTool was last asked about, and the one its
    /// findings are for.
    requested: Option<String>,
    checked: Option<String>,
    findings: Vec<GrammarMatch>,
    /// Its last answer was an error (said once).
    failed: bool,
    /// Something changed since the last look; `anew`: more than the
    /// cursor or the pause.
    changed: bool,
    anew: bool,
    marks: Vec<Mark>,
}

impl Checking {
    /// The box holds `text`, with the cursor at `cursor` (characters)
    /// while typing; `None`: typing paused at this text (the screens ask
    /// only then). A new text while typing waits for a pause again.
    pub fn typed(&mut self, text: &str, cursor: Option<usize>) {
        let new = self.text.as_deref() != Some(text);
        match cursor {
            Some(cursor) => {
                if new && self.text.is_some() {
                    self.paused = false;
                    self.wait = true;
                }
                self.changed |= new || cursor != self.cursor;
                self.cursor = cursor;
            }
            None => {
                self.changed |= new || !self.paused;
                self.paused = true;
                self.wait = false;
                self.cursor = text.chars().count();
            }
        }
        if new {
            self.anew = true;
            self.text = Some(text.to_owned());
        }
    }

    /// Typing paused ([`PAUSE`] after the last [`Checking::take_wait`]).
    pub fn paused(&mut self) {
        if !self.paused {
            self.paused = true;
            self.changed = true;
        }
    }

    /// Whether the text changed while typing since the last call: the
    /// front end is to call [`Checking::paused`] once it stays as it is
    /// for [`PAUSE`] (each of these starts the wait again).
    pub fn take_wait(&mut self) -> bool {
        std::mem::take(&mut self.wait)
    }

    /// LanguageTool to be asked about the text: a server is set, typing
    /// paused, and the text is new and a message (no command, which can
    /// hold a recovery key: [`composed::words_from`]).
    pub fn take_request(&mut self, prefs: &Prefs) -> Option<Request> {
        self.follow(prefs);
        let server = self.server.clone().filter(|_| self.spellcheck)?;
        let text = self.text.as_deref().unwrap_or_default();
        if composed::words_from(text).is_none() {
            self.requested = None;
            return None;
        }
        if !self.paused || self.requested.as_deref() == Some(text) {
            return None;
        }
        self.requested = Some(text.to_owned());
        Some(Request {
            text: text.to_owned(),
            access: server.access,
            languages: server.languages,
            variants: server.variants,
        })
    }

    /// LanguageTool's answer about `text`. One about anything but the
    /// latest asked is dropped. A failure is to be said (what this
    /// returns) once, until an answer comes again: the dictionaries go
    /// on alone meanwhile.
    pub fn answered(
        &mut self,
        text: String,
        result: Result<Vec<GrammarMatch>, String>,
    ) -> Option<String> {
        if self.requested.as_deref() != Some(text.as_str()) {
            return None;
        }
        self.changed = true;
        self.anew = true;
        match result {
            Ok(found) => {
                self.findings = found;
                self.checked = Some(text);
                self.failed = false;
                None
            }
            Err(error) => {
                let said = (!self.failed)
                    .then(|| format!("LanguageTool: {error}. Using the built-in spell check."));
                self.failed = true;
                self.findings.clear();
                self.checked = None;
                said
            }
        }
    }

    /// Dictionaries came ([`load`]). Those of languages that are no
    /// longer the ones chosen are dropped: whether they were taken.
    pub fn dictionaries_loaded(&mut self, prefs: &Prefs, loaded: &Loaded) -> bool {
        if loaded.asked != prefs.dictionaries() {
            return false;
        }
        self.speller = loaded.speller.clone();
        self.changed = true;
        self.anew = true;
        true
    }

    /// The words never marked, as the file has them.
    pub fn set_ignored(&mut self, words: HashSet<String>) {
        self.ignored = words;
        self.changed = true;
        self.anew = true;
    }

    /// Never mark `word` again: the word to keep in the file
    /// ([`remember_word`]), unless it was ignored already.
    pub fn ignore(&mut self, word: &str) -> Option<String> {
        let word = word.trim().to_lowercase();
        if word.is_empty() || !self.ignored.insert(word.clone()) {
            return None;
        }
        self.changed = true;
        self.anew = true;
        Some(word)
    }

    /// Mark the text again where anything changed since the last look
    /// (the text, the cursor, a pause, an answer, the preferences);
    /// `members` are the people of the open room, whose names are no
    /// typos. Nothing: the marks are as they were.
    pub fn look(&mut self, prefs: &Prefs, members: &[Member]) -> Option<Looked> {
        self.follow(prefs);
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        self.marks = self.marked(members);
        Some(if std::mem::take(&mut self.anew) {
            Looked::Anew
        } else {
            Looked::Moved
        })
    }

    /// What is marked in the text, by where it starts (as of the last
    /// [`Checking::look`]).
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    /// The marks, the first `at_most` of the dictionaries' with their
    /// corrections (each is a search of the dictionaries).
    pub fn with_suggestions(&self, at_most: usize) -> Vec<Mark> {
        let mut left = at_most;
        self.marks
            .iter()
            .cloned()
            .map(|mut mark| {
                if mark.message.is_none() && left > 0 {
                    left -= 1;
                    mark.suggestions = self.suggest(&mark.word);
                }
                mark
            })
            .collect()
    }

    /// The dictionaries' corrections for `word`, best first.
    pub fn suggest(&self, word: &str) -> Vec<String> {
        let Some(speller) = &self.speller else {
            return Vec::new();
        };
        let mut found = speller.suggest(word);
        found.truncate(CORRECTIONS);
        found
    }

    /// The text last seen.
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// Read what of the preferences checking goes by. A changed server
    /// (its address, account, languages, variants) forgets what was
    /// asked and found: the same text is asked again, and a failure is
    /// said again.
    fn follow(&mut self, prefs: &Prefs) {
        if self.spellcheck != prefs.spellcheck {
            self.spellcheck = prefs.spellcheck;
            self.changed = true;
            self.anew = true;
        }
        let server = Server::of(prefs);
        if server != self.server {
            self.server = server;
            self.requested = None;
            self.checked = None;
            self.findings.clear();
            self.failed = false;
            self.changed = true;
            self.anew = true;
        }
    }

    /// A word nobody need mark: ignored for good, or part of the name of
    /// someone in the room.
    fn ignores(&self, word: &str, members: &[Member]) -> bool {
        let lower = word.to_lowercase();
        self.ignored.contains(&lower)
            || members.iter().any(|member| {
                member
                    .name
                    .split_whitespace()
                    .any(|part| part.to_lowercase() == lower)
            })
    }

    /// LanguageTool's findings for the part of the text it has seen, the
    /// dictionaries' for what was typed since (or for all, without a
    /// server).
    fn marked(&self, members: &[Member]) -> Vec<Mark> {
        if !self.spellcheck {
            return Vec::new();
        }
        let text = self.text.as_deref().unwrap_or_default();
        let chars: Vec<char> = text.chars().collect();
        let word = |start: usize, end: usize| chars[start..end].iter().collect::<String>();
        let ignores = |word: &str| self.ignores(word, members);
        let covered = match &self.checked {
            Some(checked) if self.server.is_some() => languagetool::coverage(checked, text),
            _ => 0,
        };
        // Not what is said of the marks in front (`/me`, `//`).
        let words = composed::words_from(text).unwrap_or(chars.len());
        let mut marks: Vec<Mark> = self
            .findings
            .iter()
            .filter(|found| found.start >= words)
            .filter(|found| found.start < found.end && found.end <= covered)
            .filter(|found| !(found.spelling && ignores(&found.text)))
            .map(|found| Mark {
                start: found.start,
                end: found.end,
                word: word(found.start, found.end),
                message: Some(found.message.clone()),
                suggestions: found
                    .replacements
                    .iter()
                    .take(CORRECTIONS)
                    .cloned()
                    .collect(),
                spelling: found.spelling,
            })
            .collect();
        if let Some(speller) = &self.speller {
            let typing = (!self.paused).then_some(self.cursor);
            let words = spell::misspelled(text, typing, speller.as_ref(), &ignores);
            marks.extend(
                words
                    .into_iter()
                    .filter(|(start, _)| *start >= covered)
                    .map(|(start, end)| Mark {
                        start,
                        end,
                        word: word(start, end),
                        message: None,
                        suggestions: Vec::new(),
                        spelling: true,
                    }),
            );
        }
        // LanguageTool's first where both start at one place.
        marks.sort_by_key(|mark| mark.start);
        marks
    }
}

/// The dictionaries loaded for `asked` ([`load`]), for
/// [`Checking::dictionaries_loaded`].
pub struct Loaded {
    pub asked: Vec<String>,
    /// None: none of them could be used.
    pub speller: Option<Arc<dyn Speller>>,
    /// The languages that loaded.
    pub languages: Vec<String>,
    /// Those that have no dictionary installed.
    pub missing: Vec<String>,
    /// What is wrong with one that is installed and could not be used,
    /// to be said.
    pub problem: Option<String>,
}

/// Load the dictionaries of `asked` from where they are installed
/// ([`spell::dictionary_dirs`]). Takes a moment (German is large): not on
/// a thread that draws.
pub fn load(asked: Vec<String>) -> Loaded {
    load_from(asked, &spell::dictionary_dirs())
}

fn load_from(asked: Vec<String>, dirs: &[PathBuf]) -> Loaded {
    let mut loaded = Loaded {
        asked,
        speller: None,
        languages: Vec::new(),
        missing: Vec::new(),
        problem: None,
    };
    match spell::load(&loaded.asked, dirs) {
        Ok(dictionaries) => {
            loaded.languages = dictionaries.languages();
            loaded.missing = dictionaries.missing().to_vec();
            loaded.problem = dictionaries.problems().first().cloned();
            loaded.speller = Some(Arc::new(dictionaries));
        }
        Err(error) => match error.downcast_ref::<spell::NoneInstalled>() {
            Some(none) => loaded.missing = none.0.clone(),
            None => loaded.problem = Some(format!("{error:#}")),
        },
    }
    loaded
}

/// The file of the words never marked, one per line: beside the config
/// file.
pub fn words_file(config_file: &Path) -> PathBuf {
    config_file.with_file_name("words.txt")
}

/// The words never marked (lower case); none where the file is not there.
pub fn read_words(file: &Path) -> HashSet<String> {
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .map(|word| word.trim().to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

/// Add `word` to the file of words never marked.
pub fn remember_word(file: &Path, word: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?;
    writeln!(out, "{word}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spell::Words;

    const KNOWN: Words = Words(&[
        "hello", "there", "this", "is", "fine", "the", "then", "he", "home",
    ]);

    fn prefs() -> Prefs {
        Prefs {
            spellcheck: true,
            spell_languages: vec!["en_US".into()],
            ..Prefs::default()
        }
    }

    fn with_server() -> Prefs {
        Prefs {
            languagetool_url: "http://lt.test".into(),
            ..prefs()
        }
    }

    /// Checking with the known words as its dictionary.
    fn checking(prefs: &Prefs) -> Checking {
        let mut checking = Checking::default();
        assert!(checking.dictionaries_loaded(
            prefs,
            &Loaded {
                asked: prefs.dictionaries(),
                speller: Some(Arc::new(KNOWN)),
                languages: prefs.dictionaries(),
                missing: Vec::new(),
                problem: None,
            },
        ));
        checking
    }

    /// Type `text` with the cursor at its end, and look.
    fn type_in(checking: &mut Checking, prefs: &Prefs, text: &str) -> Option<Looked> {
        checking.typed(text, Some(text.chars().count()));
        checking.look(prefs, &[])
    }

    fn words(checking: &Checking) -> Vec<&str> {
        checking
            .marks()
            .iter()
            .map(|mark| mark.word.as_str())
            .collect()
    }

    fn finding(start: usize, end: usize, text: &str, spelling: bool) -> GrammarMatch {
        GrammarMatch {
            start,
            end,
            text: text.into(),
            message: "Subject and verb do not agree".into(),
            replacements: vec!["is".into()],
            spelling,
        }
    }

    #[test]
    fn the_word_being_typed_waits_for_a_pause() {
        let prefs = prefs();
        let mut checking = checking(&prefs);
        type_in(&mut checking, &prefs, "");
        assert!(!checking.take_wait(), "nothing typed yet");
        type_in(&mut checking, &prefs, "hello thre");
        assert!(checking.marks().is_empty());
        assert!(checking.take_wait(), "the front end is to wait");
        assert!(!checking.take_wait());

        checking.paused();
        assert_eq!(checking.look(&prefs, &[]), Some(Looked::Moved));
        assert_eq!(words(&checking), ["thre"]);
        assert_eq!(
            (checking.marks()[0].start, checking.marks()[0].end),
            (6, 10)
        );
        assert!(checking.marks()[0].spelling && checking.marks()[0].message.is_none());

        // Typing on: it waits again.
        assert_eq!(
            type_in(&mut checking, &prefs, "hello there"),
            Some(Looked::Anew)
        );
        assert!(checking.marks().is_empty() && checking.take_wait());
        // A finished word is marked at once.
        type_in(&mut checking, &prefs, "hello there teh ");
        assert_eq!(words(&checking), ["teh"]);
        // Nothing changed: nothing to look at again.
        assert_eq!(checking.look(&prefs, &[]), None);
        // The cursor moved: the same marks, said to be the same.
        checking.typed("hello there teh ", Some(13));
        assert_eq!(checking.look(&prefs, &[]), Some(Looked::Moved));
    }

    #[test]
    fn the_screens_ask_once_typing_paused() {
        let prefs = prefs();
        let mut checking = checking(&prefs);
        checking.typed("🦋 helo there", None);
        checking.look(&prefs, &[]);
        assert_eq!(words(&checking), ["helo"]);
        assert_eq!((checking.marks()[0].start, checking.marks()[0].end), (2, 6));
        assert!(!checking.take_wait());
        // Corrections for as many as asked.
        let suggested = checking.with_suggestions(8);
        assert_eq!(suggested[0].suggestions, ["hello", "he", "home"]);
        assert!(checking.with_suggestions(0)[0].suggestions.is_empty());
    }

    #[test]
    fn ignored_words_and_names_of_the_room_are_not_marked() {
        let prefs = prefs();
        let mut checking = checking(&prefs);
        type_in(&mut checking, &prefs, "hello Okafor ");
        assert_eq!(words(&checking), ["Okafor"]);
        assert_eq!(checking.ignore("Okafor").as_deref(), Some("okafor"));
        assert_eq!(checking.ignore("okafor"), None, "kept once");
        assert_eq!(checking.look(&prefs, &[]), Some(Looked::Anew));
        assert!(checking.marks().is_empty());

        let cleo = Member {
            user_id: "@cleo:x".into(),
            name: "Cleo Marchetti".into(),
        };
        checking.typed("hello Marchetti ", Some(16));
        checking.look(&prefs, std::slice::from_ref(&cleo));
        assert!(checking.marks().is_empty());
        checking.typed("hello Marchetti there ", Some(22));
        checking.look(&prefs, &[]);
        assert_eq!(words(&checking), ["Marchetti"]);

        checking.set_ignored(HashSet::from(["marchetti".to_owned()]));
        checking.look(&prefs, &[]);
        assert!(checking.marks().is_empty());
    }

    #[test]
    fn nothing_is_marked_or_asked_with_spell_check_off() {
        let mut prefs = with_server();
        let mut checking = checking(&prefs);
        type_in(&mut checking, &prefs, "teh ");
        assert_eq!(words(&checking), ["teh"]);
        prefs.spellcheck = false;
        assert_eq!(checking.look(&prefs, &[]), Some(Looked::Anew));
        assert!(checking.marks().is_empty());
        checking.paused();
        assert!(checking.take_request(&prefs).is_none());
    }

    #[test]
    fn languagetool_is_asked_once_typing_paused_and_once_per_text() {
        let prefs = prefs();
        let mut checking = checking(&prefs);
        type_in(&mut checking, &prefs, "this are fine");
        checking.paused();
        assert!(
            checking.take_request(&prefs).is_none(),
            "nothing is sent without a server"
        );

        let prefs = Prefs {
            spell_languages: vec!["de_DE".into(), "en_GB".into()],
            languagetool_languages: vec!["de-DE".into()],
            languagetool_username: "me@example.org".into(),
            languagetool_api_key: "key".into(),
            ..with_server()
        };
        type_in(&mut checking, &prefs, "this are fine ok");
        assert!(checking.take_request(&prefs).is_none(), "typing goes on");
        checking.paused();
        let request = checking.take_request(&prefs).expect("asked");
        assert_eq!(
            request,
            Request {
                text: "this are fine ok".into(),
                access: Access {
                    url: "http://lt.test".into(),
                    username: "me@example.org".into(),
                    api_key: "key".into(),
                },
                languages: vec!["de-DE".into()],
                variants: "de-DE,en-GB".into(),
            }
        );
        assert!(checking.take_request(&prefs).is_none(), "asked once");
        // Empty and commands are not sent: a command can hold a recovery
        // key, also after spaces.
        for text in ["   ", "/poll teh", " /recover EsTc teh"] {
            checking.typed(text, None);
            assert!(checking.take_request(&prefs).is_none(), "{text:?}");
        }
        // Back to the text asked about: asked again.
        checking.typed("this are fine ok", None);
        assert!(checking.take_request(&prefs).is_some());
    }

    #[test]
    fn findings_cover_what_the_server_saw_and_the_dictionaries_the_rest() {
        let prefs = with_server();
        let mut checking = checking(&prefs);
        checking.typed("this are fine", None);
        let request = checking.take_request(&prefs).unwrap();
        assert_eq!(
            checking.answered(request.text, Ok(vec![finding(5, 8, "are", false)])),
            None
        );
        assert_eq!(checking.look(&prefs, &[]), Some(Looked::Anew));
        let mark = &checking.marks()[0];
        assert_eq!(
            (mark.start, mark.end, mark.spelling, mark.message.as_deref()),
            (5, 8, false, Some("Subject and verb do not agree"))
        );
        assert_eq!(mark.suggestions, ["is"]);

        // Typing on keeps the finding; the new part is checked here.
        type_in(&mut checking, &prefs, "this are fine teh ");
        assert_eq!(words(&checking), ["are", "teh"]);
        // A change inside what was checked drops what came after it.
        type_in(&mut checking, &prefs, "this is fine teh ");
        assert_eq!(words(&checking), ["teh"]);
    }

    #[test]
    fn an_emote_is_checked_from_its_words_on() {
        let prefs = with_server();
        let mut checking = checking(&prefs);
        checking.typed("/me this are fine", None);
        let request = checking.take_request(&prefs).unwrap();
        // What the server says of "/me" is not marked: it is not sent.
        let found = vec![finding(0, 3, "/me", true), finding(9, 12, "are", false)];
        checking.answered(request.text, Ok(found));
        checking.look(&prefs, &[]);
        assert_eq!(words(&checking), ["are"]);
    }

    #[test]
    fn languagetool_spelling_findings_can_be_ignored() {
        let prefs = with_server();
        let mut checking = checking(&prefs);
        checking.typed("hello Okafor", None);
        let request = checking.take_request(&prefs).unwrap();
        checking.answered(request.text, Ok(vec![finding(6, 12, "Okafor", true)]));
        checking.look(&prefs, &[]);
        let marks = checking.marks();
        // The server's, not also the dictionaries' for the same word.
        assert_eq!(marks.len(), 1);
        assert!(marks[0].spelling && marks[0].message.is_some());
        checking.ignore("Okafor");
        checking.look(&prefs, &[]);
        assert!(checking.marks().is_empty());
    }

    #[test]
    fn stale_answers_are_dropped() {
        let prefs = with_server();
        let mut checking = checking(&prefs);
        checking.typed("this are", None);
        checking.take_request(&prefs).unwrap();
        type_in(&mut checking, &prefs, "this are fine");
        checking.paused();
        checking.take_request(&prefs).unwrap();
        assert_eq!(
            checking.answered("this are".into(), Ok(vec![finding(5, 8, "are", false)])),
            None
        );
        checking.look(&prefs, &[]);
        assert!(checking.marks().iter().all(|mark| mark.message.is_none()));
        // Nor is a failure about an older text said.
        assert_eq!(checking.answered("this".into(), Err("down".into())), None);
    }

    #[test]
    fn a_failure_is_said_once_and_the_dictionaries_go_on() {
        let prefs = with_server();
        let mut checking = checking(&prefs);
        checking.typed("teh", None);
        let request = checking.take_request(&prefs).unwrap();
        let said = checking.answered(request.text, Err("cannot reach http://lt.test".into()));
        assert_eq!(
            said.as_deref(),
            Some("LanguageTool: cannot reach http://lt.test. Using the built-in spell check.")
        );
        checking.look(&prefs, &[]);
        assert_eq!(words(&checking), ["teh"]);

        checking.typed("teh x", None);
        let request = checking.take_request(&prefs).unwrap();
        assert_eq!(checking.answered(request.text, Err("again".into())), None);
        // An answer, then a failure: said again.
        checking.typed("teh xy", None);
        let request = checking.take_request(&prefs).unwrap();
        checking.answered(request.text, Ok(Vec::new()));
        checking.typed("teh xyz", None);
        let request = checking.take_request(&prefs).unwrap();
        assert!(
            checking
                .answered(request.text, Err("down".into()))
                .is_some()
        );
    }

    #[test]
    fn another_server_forgets_what_the_last_one_said() {
        let mut prefs = with_server();
        let mut checking = checking(&prefs);
        checking.typed("this are fine", None);
        let request = checking.take_request(&prefs).unwrap();
        checking.answered(request.text, Ok(vec![finding(5, 8, "are", false)]));
        checking.look(&prefs, &[]);
        assert_eq!(words(&checking), ["are"]);

        prefs.languagetool_url = "http://other.test".into();
        assert_eq!(checking.look(&prefs, &[]), Some(Looked::Anew));
        assert!(
            checking.marks().iter().all(|mark| mark.message.is_none()),
            "the old server's findings go"
        );
        let request = checking
            .take_request(&prefs)
            .expect("the same text, asked again");
        assert_eq!(request.access.url, "http://other.test");
        assert!(
            checking
                .answered(request.text, Err("down".into()))
                .is_some()
        );
        // Other languages: asked again, and a failure said again.
        prefs.languagetool_languages = vec!["de-DE".into()];
        let request = checking.take_request(&prefs).expect("other languages");
        assert!(
            checking
                .answered(request.text, Err("down".into()))
                .is_some()
        );

        // Other dictionaries are other variants: asked again with them.
        prefs.spell_languages = vec!["en_GB".into()];
        let request = checking.take_request(&prefs).expect("other variants");
        assert_eq!(request.variants, "en-GB");

        // No server: nothing of it stays.
        prefs.languagetool_url = String::new();
        assert!(checking.take_request(&prefs).is_none());
    }

    #[test]
    fn dictionaries_for_languages_no_longer_chosen_are_dropped() {
        let prefs = prefs();
        let mut checking = Checking::default();
        type_in(&mut checking, &prefs, "teh ");
        assert!(checking.marks().is_empty(), "no dictionaries yet");
        let loaded = |asked: &[&str]| Loaded {
            asked: asked
                .iter()
                .map(|language| (*language).to_owned())
                .collect(),
            speller: Some(Arc::new(KNOWN)),
            languages: Vec::new(),
            missing: Vec::new(),
            problem: None,
        };
        assert!(!checking.dictionaries_loaded(&prefs, &loaded(&["de_DE"])));
        assert_eq!(checking.look(&prefs, &[]), None);
        assert!(checking.dictionaries_loaded(&prefs, &loaded(&["en_US"])));
        checking.look(&prefs, &[]);
        assert_eq!(words(&checking), ["teh"]);
    }

    #[test]
    fn dictionaries_load_with_what_is_missing_and_what_is_wrong() {
        let dir = std::env::temp_dir().join(format!("mothrix-checking-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("xx_XX.aff"), "SET UTF-8\n").unwrap();
        std::fs::write(dir.join("xx_XX.dic"), "1\nhello\n").unwrap();
        std::fs::write(dir.join("yy_YY.aff"), "SET UTF-8\n").unwrap();
        std::fs::write(dir.join("yy_YY.dic"), "not a number\nhello\n").unwrap();
        let dirs = [dir.clone()];
        let strings = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();

        let loaded = load_from(strings(&["xx_XX", "yy_YY", "zz_ZZ"]), &dirs);
        assert!(loaded.speller.as_ref().is_some_and(|it| it.check("hello")));
        assert_eq!(loaded.languages, ["xx_XX"]);
        assert_eq!(loaded.missing, ["zz_ZZ"]);
        assert!(
            loaded
                .problem
                .is_some_and(|problem| problem.contains("yy_YY"))
        );

        // None installed: only what is missing, nothing wrong.
        let loaded = load_from(strings(&["zz_ZZ"]), &dirs);
        assert!(loaded.speller.is_none() && loaded.problem.is_none());
        assert_eq!(loaded.missing, ["zz_ZZ"]);
        // Only a broken one: that is what is wrong.
        let loaded = load_from(strings(&["yy_YY"]), &dirs);
        assert!(loaded.speller.is_none() && loaded.missing.is_empty());
        assert!(loaded.problem.is_some());

        // The words never marked.
        let file = words_file(&dir.join("sub").join("config.toml"));
        assert_eq!(file, dir.join("sub").join("words.txt"));
        assert!(read_words(&file).is_empty());
        remember_word(&file, "okafor").unwrap();
        remember_word(&file, "marchetti").unwrap();
        let both = HashSet::from(["okafor".to_owned(), "marchetti".to_owned()]);
        assert_eq!(read_words(&file), both);
        // As written by hand.
        std::fs::write(&file, "okafor\n  Marchetti \n\n").unwrap();
        assert_eq!(read_words(&file), both);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

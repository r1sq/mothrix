// SPDX-License-Identifier: MPL-2.0

//! Offline spell checking for the message box, using Hunspell dictionaries
//! (`.aff` + `.dic`) through the pure-Rust `spellbook` engine. Nothing typed
//! ever leaves the machine.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// Something that knows which words are spelled correctly.
pub trait Speller: Send + Sync {
    fn check(&self, word: &str) -> bool;
    /// Corrections for a misspelled word, best first.
    fn suggest(&self, word: &str) -> Vec<String>;
}

/// One or more loaded dictionaries. A word is fine if any of them knows it,
/// so writing in two languages does not light everything up.
pub struct Dictionaries {
    loaded: Vec<(String, spellbook::Dictionary)>,
    /// What is wrong with each dictionary that is installed but could not
    /// be used.
    problems: Vec<String>,
    /// The languages asked for that have no dictionary installed.
    missing: Vec<String>,
}

/// Why [`load`] loaded nothing: none of the languages (these) has a
/// dictionary installed.
#[derive(Debug)]
pub struct NoneInstalled(pub Vec<String>);

impl std::fmt::Display for NoneInstalled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no dictionary found for {}", self.0.join(", "))
    }
}

impl std::error::Error for NoneInstalled {}

impl Dictionaries {
    /// The dictionaries left out, each with what is wrong with it.
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    /// The languages asked for that have no dictionary installed.
    pub fn missing(&self) -> &[String] {
        &self.missing
    }

    pub fn languages(&self) -> Vec<String> {
        self.loaded
            .iter()
            .map(|(language, _)| language.clone())
            .collect()
    }
}

impl Speller for Dictionaries {
    fn check(&self, word: &str) -> bool {
        self.loaded
            .iter()
            .any(|(_, dictionary)| dictionary.check(word))
    }

    fn suggest(&self, word: &str) -> Vec<String> {
        let mut all = Vec::new();
        for (_, dictionary) in &self.loaded {
            let mut found = Vec::new();
            dictionary.suggest(word, &mut found);
            for suggestion in found {
                if !all.contains(&suggestion) {
                    all.push(suggestion);
                }
            }
        }
        all.truncate(MAX_SUGGESTIONS);
        all
    }
}

pub const MAX_SUGGESTIONS: usize = 5;

/// Where dictionaries are looked for: mothrix's own folder first (so a user
/// copy wins), then the usual system locations.
pub fn dictionary_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(data) = crate::folders::data() {
        dirs.push(data.join("dictionaries"));
    }
    for system in [
        "/usr/share/hunspell",
        "/usr/share/myspell",
        "/usr/share/myspell/dicts",
        "/usr/local/share/hunspell",
        // macOS: Homebrew and the system-wide folder.
        "/opt/homebrew/share/hunspell",
        "/Library/Spelling",
        "/var/lib/flatpak/runtime/org.freedesktop.Platform/x86_64/current/active/files/share/hunspell",
    ] {
        dirs.push(PathBuf::from(system));
    }
    dirs
}

/// The folder `mothrix dictionary <language>` downloads into.
pub fn user_dictionary_dir() -> Result<PathBuf> {
    Ok(crate::folders::data()
        .context("no data directory")?
        .join("dictionaries"))
}

fn find(language: &str, dirs: &[PathBuf]) -> Option<(PathBuf, PathBuf)> {
    dirs.iter().find_map(|dir| {
        let aff = dir.join(format!("{language}.aff"));
        let dic = dir.join(format!("{language}.dic"));
        (aff.is_file() && dic.is_file()).then_some((aff, dic))
    })
}

/// Languages (like `en_US`) for which a dictionary is installed.
pub fn available_languages(dirs: &[PathBuf]) -> Vec<String> {
    let mut languages = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.extension().is_some_and(|extension| extension == "aff")
                && path.with_extension("dic").is_file()
                && let Some(language) = path.file_stem().and_then(|stem| stem.to_str())
                && !languages.iter().any(|known| known == language)
            {
                languages.push(language.to_owned());
            }
        }
    }
    languages.sort();
    languages
}

/// The languages to check when none are configured: the system language
/// (from `LC_ALL` / `LC_MESSAGES` / `LANG`, e.g. `de_DE.UTF-8`) and US
/// English, which turns up in most chats.
pub fn default_languages() -> Vec<String> {
    let mut languages = Vec::new();
    for variable in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(variable) {
            let language = value
                .split(['.', '@'])
                .next()
                .unwrap_or_default()
                .to_owned();
            if language.contains('_') && !languages.contains(&language) {
                languages.push(language);
            }
        }
    }
    if !languages.iter().any(|language| language == "en_US") {
        languages.push("en_US".to_owned());
    }
    languages
}

fn read_text(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    // Older dictionaries are Latin-1; decode those byte for byte.
    Ok(String::from_utf8(bytes).unwrap_or_else(|error| {
        error
            .into_bytes()
            .iter()
            .map(|&byte| byte as char)
            .collect()
    }))
}

/// Load the dictionaries for `languages`, skipping those that are not
/// installed. One that is there and cannot be used is left out and named
/// ([`Dictionaries::problems`]): the others still check. Fails only when
/// none could be loaded; with [`NoneInstalled`] when there was none.
pub fn load(languages: &[String], dirs: &[PathBuf]) -> Result<Dictionaries> {
    let mut loaded = Vec::new();
    let mut problems = Vec::new();
    let mut missing = Vec::new();
    for language in languages {
        let Some((aff, dic)) = find(language, dirs) else {
            missing.push(language.clone());
            continue;
        };
        let dictionary = read_text(&aff).and_then(|aff_text| {
            spellbook::Dictionary::new(&aff_text, &read_text(&dic)?).map_err(|error| {
                anyhow::anyhow!("{} is not a usable dictionary: {error}", aff.display())
            })
        });
        match dictionary {
            Ok(dictionary) => loaded.push((language.clone(), dictionary)),
            Err(error) => problems.push(format!("{error:#}")),
        }
    }
    if loaded.is_empty() {
        if problems.is_empty() {
            bail!(NoneInstalled(missing));
        }
        bail!("{}", problems.join("; "));
    }
    Ok(Dictionaries {
        loaded,
        problems,
        missing,
    })
}

/// A language's name in English, for those mothrix knows ("German
/// (Germany)"); by its first part where the country is not known.
pub fn language_name(language: &str) -> Option<String> {
    const NAMES: [(&str, &str); 16] = [
        ("de", "German"),
        ("en", "English"),
        ("es", "Spanish"),
        ("it", "Italian"),
        ("nl", "Dutch"),
        ("pl", "Polish"),
        ("pt", "Portuguese"),
        ("da", "Danish"),
        ("fr", "French"),
        ("sv", "Swedish"),
        ("nb", "Norwegian"),
        ("fi", "Finnish"),
        ("cs", "Czech"),
        ("ru", "Russian"),
        ("tr", "Turkish"),
        ("uk", "Ukrainian"),
    ];
    const COUNTRIES: [(&str, &str); 14] = [
        ("DE", "Germany"),
        ("AT", "Austria"),
        ("CH", "Switzerland"),
        ("US", "US"),
        ("GB", "UK"),
        ("AU", "Australia"),
        ("CA", "Canada"),
        ("ES", "Spain"),
        ("MX", "Mexico"),
        ("PT", "Portugal"),
        ("BR", "Brazil"),
        ("FR", "France"),
        ("BE", "Belgium"),
        ("NL", "Netherlands"),
    ];
    let (code, country) = language.split_once('_').unwrap_or((language, ""));
    let (_, name) = NAMES.iter().find(|(known, _)| *known == code)?;
    Some(
        match COUNTRIES.iter().find(|(known, _)| *known == country) {
            Some((_, country)) => format!("{name} ({country})"),
            None => (*name).to_owned(),
        },
    )
}

/// Where to get a dictionary for `language`, said to someone who has none:
/// mothrix's download where it knows one, and the system's Hunspell
/// packages, which are named after the language.
pub fn install_hint(language: &str) -> String {
    let code = language
        .split('_')
        .next()
        .unwrap_or(language)
        .to_lowercase();
    let package = format!(
        "your system's Hunspell dictionary for it (a package named like hunspell-{code}; \
         mothrix looks in /usr/share/hunspell and its own folder)"
    );
    if download_urls(language).is_some() {
        format!("mothrix can download it (from LibreOffice's dictionaries), or install {package}")
    } else {
        format!("install {package}")
    }
}

/// The most one file of a dictionary may be long (the largest known
/// are some megabytes): what answers under the address may be anything.
const MAX_DICTIONARY_FILE: usize = 64 << 20;

/// Download the dictionary for `language` into mothrix's own folder
/// ([`user_dictionary_dir`]) and check that it loads, before it takes
/// the place of one that is there ([`install`]). Where it went.
pub async fn download(language: &str, http: &matrix_sdk::reqwest::Client) -> Result<PathBuf> {
    let (aff_url, dic_url) =
        download_urls(language).with_context(|| format!("no download known for {language}"))?;
    let target = user_dictionary_dir()?;
    std::fs::create_dir_all(&target)?;
    let aff = fetch(http, &aff_url).await?;
    let dic = fetch(http, &dic_url).await?;
    let (language, into) = (language.to_owned(), target.clone());
    tokio::task::spawn_blocking(move || install(&language, &into, &aff, &dic)).await??;
    Ok(target)
}

/// What is at `url`, read as it comes and given up once it is longer
/// than a dictionary's file may be.
async fn fetch(http: &matrix_sdk::reqwest::Client, url: &str) -> Result<Vec<u8>> {
    let too_long = || anyhow::anyhow!("{url} is too large for a dictionary");
    let mut response = http.get(url).send().await?.error_for_status()?;
    if (response.content_length()).is_some_and(|length| length > MAX_DICTIONARY_FILE as u64) {
        return Err(too_long());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if bytes.len() + chunk.len() > MAX_DICTIONARY_FILE {
            return Err(too_long());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Put a downloaded dictionary into `target`: written into a folder of
/// its own first and loaded from there, and only one that loads is
/// moved to its place. What does not load (a page that some network put
/// in the way, half a file) goes, and a dictionary of that language
/// that was there stays as it was.
fn install(language: &str, target: &Path, aff: &[u8], dic: &[u8]) -> Result<()> {
    install_by(language, target, aff, dic, &|from, to| {
        std::fs::rename(from, to)
    })
}

/// [`install`], moving files with `rename`. Its two files are moved one
/// after the other: what was there is set aside first, and put back
/// should the second not get to its place, so that never one file of
/// the new dictionary stands beside one of the old.
fn install_by(
    language: &str,
    target: &Path,
    aff: &[u8],
    dic: &[u8],
    rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<()> {
    let new = target.join(format!(".{language}.{}.new", std::process::id()));
    let _ = std::fs::remove_dir_all(&new);
    let kept = new.join("kept");
    std::fs::create_dir_all(&kept)?;
    let names = [format!("{language}.aff"), format!("{language}.dic")];
    let installed = (|| {
        for (name, bytes) in names.iter().zip([aff, dic]) {
            std::fs::write(new.join(name), bytes)?;
        }
        load(&[language.to_owned()], std::slice::from_ref(&new))
            .context("the downloaded dictionary could not be loaded")?;
        let moved = (|| {
            for name in &names {
                if target.join(name).exists() {
                    rename(&target.join(name), &kept.join(name))?;
                }
            }
            for name in &names {
                rename(&new.join(name), &target.join(name))?;
            }
            std::io::Result::Ok(())
        })();
        if moved.is_err() {
            // Back as it was: the old files where they were, and none of
            // the new one.
            for name in &names {
                if kept.join(name).exists() {
                    let _ = rename(&kept.join(name), &target.join(name));
                } else if !new.join(name).exists() {
                    let _ = std::fs::remove_file(target.join(name));
                }
            }
        }
        moved.context("the downloaded dictionary could not be put in place")
    })();
    let _ = std::fs::remove_dir_all(&new);
    installed
}

/// Dictionaries `mothrix dictionary` can fetch: language and the path of its
/// files (without extension) in the LibreOffice dictionaries repository.
pub const DOWNLOADABLE: [(&str, &str); 11] = [
    ("de_DE", "de/de_DE_frami"),
    ("de_AT", "de/de_AT_frami"),
    ("de_CH", "de/de_CH_frami"),
    ("en_US", "en/en_US"),
    ("en_GB", "en/en_GB"),
    ("es_ES", "es/es_ES"),
    ("it_IT", "it_IT/it_IT"),
    ("nl_NL", "nl_NL/nl_NL"),
    ("pl_PL", "pl_PL/pl_PL"),
    ("pt_PT", "pt_PT/pt_PT"),
    ("da_DK", "da_DK/da_DK"),
];

pub fn download_urls(language: &str) -> Option<(String, String)> {
    let (_, path) = DOWNLOADABLE.iter().find(|(known, _)| *known == language)?;
    let base = "https://raw.githubusercontent.com/LibreOffice/dictionaries/master";
    Some((format!("{base}/{path}.aff"), format!("{base}/{path}.dic")))
}

fn is_word_char(c: char) -> bool {
    c.is_alphabetic()
}

/// Character ranges (start, end; end exclusive) of the misspelled words in
/// `text`.
///
/// Left alone: the word still being typed (the last one, with `cursor`
/// right behind it; `None` once typing paused: then it counts too, as
/// LanguageTool's answer, asked after a pause, does), words inside links, `code`, mentions and anything with digits, single
/// letters, and whole `/commands` (the words of a message only, behind
/// `/me`: [`crate::composed::words_from`]). `ignore`
/// decides about words the user or the room vouches for (names).
pub fn misspelled(
    text: &str,
    cursor: Option<usize>,
    speller: &dyn Speller,
    ignore: &dyn Fn(&str) -> bool,
) -> Vec<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    // The words of a message, not a command's (as it is when sent).
    let Some(start_at) = crate::composed::words_from(text) else {
        return Vec::new();
    };

    let mut found = Vec::new();
    let mut in_code = false;
    let mut index = start_at;
    while index < chars.len() {
        if chars[index] == '`' {
            in_code = !in_code;
            index += 1;
            continue;
        }
        if chars[index].is_whitespace() {
            index += 1;
            continue;
        }
        // One whitespace-delimited chunk at a time, so links and the like
        // can be skipped as a whole.
        let chunk_start = index;
        while index < chars.len() && !chars[index].is_whitespace() && chars[index] != '`' {
            index += 1;
        }
        let chunk = &chars[chunk_start..index];
        let technical = chunk
            .iter()
            .any(|c| c.is_ascii_digit() || matches!(c, '/' | '\\' | '_' | '@' | '#'))
            || chunk.windows(3).any(|window| window == [':', '/', '/'])
            || chunk.iter().filter(|c| **c == '.').count() > 1 && !chunk.ends_with(&['.']);
        if in_code || technical {
            continue;
        }

        let mut position = 0;
        while position < chunk.len() {
            if !is_word_char(chunk[position]) {
                position += 1;
                continue;
            }
            let word_start = position;
            while position < chunk.len()
                && (is_word_char(chunk[position])
                    // Apostrophes inside a word belong to it ("don't").
                    || (matches!(chunk[position], '\'' | '’')
                        && position + 1 < chunk.len()
                        && is_word_char(chunk[position + 1])))
            {
                position += 1;
            }
            let (start, end) = (chunk_start + word_start, chunk_start + position);
            let word: String = chars[start..end].iter().collect();
            // Only the last word, with the cursor right behind it, counts as
            // unfinished; a word the cursor merely touches stays marked.
            let being_typed = cursor == Some(end) && end == chars.len();
            if end - start < 2 || being_typed || ignore(&word) {
                continue;
            }
            if !speller.check(&word) {
                found.push((start, end));
            }
        }
    }
    found
}

/// A speller that knows a fixed list of words (for tests, here and in
/// the terminal UI).
pub struct Words(pub &'static [&'static str]);

impl Speller for Words {
    fn check(&self, word: &str) -> bool {
        self.0.iter().any(|known| known.eq_ignore_ascii_case(word))
    }

    fn suggest(&self, word: &str) -> Vec<String> {
        self.0
            .iter()
            .filter(|known| known.chars().next() == word.chars().next())
            .map(|known| (*known).to_owned())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOWN: Words = Words(&[
        "hello", "there", "this", "is", "fine", "don't", "see", "waves", "the", "link", "and",
        "plus",
    ]);

    fn flagged(text: &str, cursor: usize) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        misspelled(text, Some(cursor), &KNOWN, &|word| word == "Okafor")
            .into_iter()
            .map(|(start, end)| chars[start..end].iter().collect())
            .collect()
    }

    #[test]
    fn languages_have_names_and_a_way_to_get_them() {
        assert_eq!(language_name("de_DE").as_deref(), Some("German (Germany)"));
        assert_eq!(language_name("en_GB").as_deref(), Some("English (UK)"));
        assert_eq!(language_name("fr_XX").as_deref(), Some("French"));
        assert_eq!(language_name("xx_XX"), None);
        assert!(install_hint("de_DE").starts_with("mothrix can download it"));
        assert!(install_hint("de_DE").contains("hunspell-de"));
        assert!(install_hint("fr_FR").starts_with("install"));
        assert!(install_hint("fr_FR").contains("hunspell-fr"));
    }

    #[test]
    fn misspelled_words_are_found_with_their_position() {
        let text = "hello thre, this is fnie";
        assert_eq!(
            misspelled(text, Some(0), &KNOWN, &|_| false),
            [(6, 10), (20, 24)]
        );
        assert_eq!(flagged(text, 0), ["thre", "fnie"]);
    }

    #[test]
    fn the_word_being_typed_is_left_alone_until_it_is_finished() {
        assert!(flagged("hello thr", 9).is_empty());
        assert_eq!(flagged("hello thr ", 10), ["thr"]);
        // Typing paused: it counts.
        assert_eq!(misspelled("hello thr", None, &KNOWN, &|_| false), [(6, 9)]);
    }

    #[test]
    fn links_code_mentions_numbers_and_commands_are_skipped() {
        assert!(
            flagged(
                "see https://exmaple.org/pgae and `teh code` plus v2beta @bneo #roomz",
                0
            )
            .is_empty()
        );
        assert!(flagged("/file ~/Dokumnte/x.txt", 0).is_empty());
        assert_eq!(flagged("/me wavse", 0), ["wavse"]);
        // A command is one after spaces too, as it is when sent.
        assert!(flagged("  /recover EsTa Dokumnte", 0).is_empty());
        assert_eq!(flagged("  /me wavse", 0), ["wavse"]);
    }

    #[test]
    fn a_download_that_does_not_load_leaves_the_dictionary_that_was_there() {
        let dir = std::env::temp_dir().join(format!("mothrix-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let checks = |word: &str| {
            load(&["xx_XX".to_owned()], std::slice::from_ref(&dir))
                .is_ok_and(|dictionaries| dictionaries.check(word))
        };
        install("xx_XX", &dir, b"SET UTF-8\n", b"1\nhello\n").unwrap();
        assert!(checks("hello"));
        // A page some network answers every address with.
        let page = b"<html><body>Please sign in to the WiFi</body></html>";
        let error = install("xx_XX", &dir, page, page).unwrap_err();
        assert!(
            format!("{error:#}").contains("could not be loaded"),
            "{error:#}"
        );
        assert!(checks("hello"), "the old one stays");
        // A newer one that loads takes its place.
        install("xx_XX", &dir, b"SET UTF-8\n", b"1\nworld\n").unwrap();
        assert!(checks("world") && !checks("hello"));
        // Nothing but the dictionary is left, whichever way it went.
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["xx_XX.aff", "xx_XX.dic"]);

        // The second file does not get to its place (a full disk, a
        // file in use on Windows): the old dictionary is put back whole,
        // not its .dic beside the new .aff.
        let refuse_new_dic = |from: &Path, to: &Path| {
            let put_back = from.parent().is_some_and(|parent| parent.ends_with("kept"));
            if to == dir.join("xx_XX.dic") && !put_back {
                return Err(std::io::Error::other("refused"));
            }
            std::fs::rename(from, to)
        };
        let error = install_by(
            "xx_XX",
            &dir,
            b"SET UTF-8\nTRY x\n",
            b"1\nagain\n",
            &refuse_new_dic,
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("put in place"), "{error:#}");
        assert!(checks("world") && !checks("again"));
        let aff = std::fs::read_to_string(dir.join("xx_XX.aff")).unwrap();
        assert_eq!(aff, "SET UTF-8\n", "the old .aff is back");
        // Where there was none, none is left half.
        std::fs::remove_file(dir.join("xx_XX.aff")).unwrap();
        std::fs::remove_file(dir.join("xx_XX.dic")).unwrap();
        assert!(
            install_by(
                "xx_XX",
                &dir,
                b"SET UTF-8\n",
                b"1\nagain\n",
                &refuse_new_dic
            )
            .is_err()
        );
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert!(left.is_empty(), "{left:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_broken_dictionary_is_named_and_the_others_still_check() {
        let dir = std::env::temp_dir().join(format!("mothrix-spell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("xx_XX.aff"), "SET UTF-8\n").unwrap();
        std::fs::write(dir.join("xx_XX.dic"), "1\nhello\n").unwrap();
        // Its word list is not text a dictionary can be made of.
        std::fs::write(dir.join("yy_YY.aff"), "SET UTF-8\n").unwrap();
        std::fs::write(dir.join("yy_YY.dic"), "not a number\nhello\n").unwrap();
        let dirs = [dir.clone()];
        let languages = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
        let both: Vec<String> = languages(&["yy_YY", "xx_XX", "zz_ZZ"]);
        let dictionaries = load(&both, &dirs).expect("the good one loads");
        assert_eq!(dictionaries.languages(), ["xx_XX"]);
        assert!(dictionaries.check("hello"));
        assert_eq!(dictionaries.problems().len(), 1);
        assert!(dictionaries.problems()[0].contains("yy_YY"));
        // One that is not installed is named as missing, not as broken.
        assert_eq!(dictionaries.missing(), ["zz_ZZ"]);
        // Only the broken one: that is what is wrong, not "none found".
        let only: Vec<String> = languages(&["yy_YY"]);
        let error = load(&only, &dirs).err().expect("nothing loads");
        assert!(!error.is::<NoneInstalled>(), "{error}");
        let none: Vec<String> = languages(&["zz_ZZ"]);
        let error = load(&none, &dirs).err().unwrap();
        assert_eq!(
            error
                .downcast_ref::<NoneInstalled>()
                .map(|none| &none.0[..]),
            Some(&["zz_ZZ".to_owned()][..])
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn apostrophes_names_and_single_letters() {
        assert!(flagged("don't", 0).is_empty());
        assert!(
            flagged("hello Okafor x", 0).is_empty(),
            "ignored names and single letters pass"
        );
        assert_eq!(flagged("hello Okafr", 0), ["Okafr"]);
    }

    #[test]
    fn system_language_comes_first_and_english_is_always_included() {
        // Not asserting on the environment itself, only on the invariant.
        let languages = default_languages();
        assert!(languages.iter().any(|language| language == "en_US"));
    }

    #[test]
    fn download_addresses_exist_for_known_languages_only() {
        let (aff, dic) = download_urls("de_DE").expect("german is known");
        assert!(aff.ends_with("/de/de_DE_frami.aff") && dic.ends_with("/de/de_DE_frami.dic"));
        assert!(download_urls("xx_XX").is_none());
    }

    #[test]
    fn a_real_dictionary_checks_and_suggests() {
        // Uses the system's English dictionary where there is one.
        let dirs = dictionary_dirs();
        let Ok(dictionaries) = load(&["en_US".to_owned()], &dirs) else {
            return;
        };
        assert!(dictionaries.check("hello"));
        assert!(!dictionaries.check("helllo"));
        assert!(dictionaries.suggest("helllo").contains(&"hello".to_owned()));
        assert_eq!(dictionaries.languages(), ["en_US"]);
        assert!(available_languages(&dirs).contains(&"en_US".to_owned()));
    }
}

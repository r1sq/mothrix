// SPDX-License-Identifier: MPL-2.0

//! A small single-buffer line editor: the message box and every field a
//! dialog types into. [`Input::edit`] takes the editing keys and
//! [`Input::view`] says what of the text to draw and where the cursor goes,
//! so fields edit and look the same everywhere.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Input {
    text: String,
    /// Cursor position as a char index (not bytes).
    cursor: usize,
}

impl Input {
    /// Take an editing key: typing, Backspace, Delete, ←, →, Home, End
    /// (and Ctrl+A, Ctrl+E), Ctrl+U (clear), Ctrl+W (the word before the
    /// cursor) and the [word keys](Self::edit_word). False for any other
    /// key, which is the caller's (Enter, Esc, ↑, ↓, …); a Ctrl or Alt
    /// key that is none of these types nothing.
    pub fn edit(&mut self, key: KeyEvent) -> bool {
        if self.edit_word(key) {
            return true;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete(),
            KeyCode::Left => self.left(),
            KeyCode::Right => self.right(),
            KeyCode::Home => self.home(),
            KeyCode::End => self.end(),
            KeyCode::Char('a') if ctrl && !alt => self.home(),
            KeyCode::Char('e') if ctrl && !alt => self.end(),
            KeyCode::Char('u') if ctrl => self.clear(),
            KeyCode::Char('w') if ctrl => self.delete_word(),
            KeyCode::Char(c) if !ctrl && !alt => self.insert(c),
            _ => return false,
        }
        true
    }

    /// Take a key that moves by words or deletes one: Ctrl or Alt with ←
    /// and → (Alt+B and Alt+F, which terminals on macOS send for them),
    /// with Backspace and with Delete (Alt+D). Most terminals send
    /// Ctrl+Backspace as Ctrl+H, which is taken for it too. False for any
    /// other key.
    pub fn edit_word(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Left if ctrl || alt => self.word_left(),
            KeyCode::Right if ctrl || alt => self.word_right(),
            KeyCode::Char('b') if alt && !ctrl => self.word_left(),
            KeyCode::Char('f') if alt && !ctrl => self.word_right(),
            KeyCode::Backspace if ctrl || alt => self.delete_word_before(),
            KeyCode::Char('h') if ctrl && !alt => self.delete_word_before(),
            KeyCode::Delete if ctrl || alt => self.delete_word_after(),
            KeyCode::Char('d') if alt && !ctrl => self.delete_word_after(),
            _ => return false,
        }
        true
    }

    /// What of the text fits into `width` terminal cells with the cursor in
    /// view, and the cell the cursor is in (counted from the left of it).
    /// Characters drawn as one (an emoji with a skin tone, a family joined
    /// of several) are measured as one and never cut; a tab shows as a
    /// space.
    pub fn view(&self, width: usize) -> (String, u16) {
        let graphemes: Vec<&str> = self.text.graphemes(true).collect();
        let cursor = self.cursor.min(self.len_chars());
        // The graphemes wholly before the cursor.
        let mut before = 0;
        let mut at = 0;
        for grapheme in &graphemes {
            at += grapheme.chars().count();
            if at > cursor {
                break;
            }
            before += 1;
        }
        let cells = |grapheme: &&str| grapheme_cells(grapheme);
        // Start as far left as the cursor (and a cell for it) allows.
        let mut skip = before;
        let mut used = 1;
        while skip > 0 && used + cells(&graphemes[skip - 1]) <= width {
            skip -= 1;
            used += cells(&graphemes[skip]);
        }
        let mut shown = String::new();
        let mut filled = 0;
        for grapheme in &graphemes[skip..] {
            if filled + cells(grapheme) > width {
                break;
            }
            filled += cells(grapheme);
            shown.extend(grapheme.chars().map(drawn));
        }
        let column: usize = graphemes[skip..before].iter().map(cells).sum();
        (shown, column as u16)
    }

    /// The same with every character shown as `•` (a password).
    pub fn masked(&self) -> Self {
        Self {
            text: self.text.chars().map(|_| '•').collect(),
            cursor: self.cursor,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn byte_index(&self, char_index: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_index)
            .map(|(index, _)| index)
            .unwrap_or(self.text.len())
    }

    fn len_chars(&self) -> usize {
        self.text.chars().count()
    }

    pub fn insert(&mut self, c: char) {
        let at = self.byte_index(self.cursor);
        self.text.insert(at, c);
        self.cursor += 1;
    }

    /// Put `s` in at the cursor, without its carriage returns (a pasted
    /// Windows line end is one line break), and the cursor after it.
    pub fn insert_str(&mut self, s: &str) {
        let s: String = s.chars().filter(|c| *c != '\r').collect();
        let at = self.byte_index(self.cursor);
        self.text.insert_str(at, &s);
        self.cursor += s.chars().count();
    }

    /// Where the characters the screen draws as one begin (a letter with
    /// its accent, an emoji with its skin tone or joined to others), as
    /// char indices, and the end.
    fn boundaries(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(0).chain(self.text.graphemes(true).scan(0, |at, grapheme| {
            *at += grapheme.chars().count();
            Some(*at)
        }))
    }

    fn grapheme_before(&self) -> usize {
        self.boundaries()
            .take_while(|at| *at < self.cursor)
            .last()
            .unwrap_or(0)
    }

    fn grapheme_after(&self) -> usize {
        self.boundaries()
            .find(|at| *at > self.cursor)
            .unwrap_or(self.len_chars())
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let from = self.grapheme_before();
        let start = self.byte_index(from);
        let end = self.byte_index(self.cursor);
        self.text.replace_range(start..end, "");
        self.cursor = from;
    }

    pub fn delete(&mut self) {
        if self.cursor >= self.len_chars() {
            return;
        }
        let start = self.byte_index(self.cursor);
        let end = self.byte_index(self.grapheme_after());
        self.text.replace_range(start..end, "");
    }

    pub fn left(&mut self) {
        self.cursor = self.grapheme_before();
    }

    pub fn right(&mut self) {
        self.cursor = self.grapheme_after().min(self.len_chars());
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.len_chars();
    }

    /// Delete the word before the cursor (Ctrl+W).
    pub fn delete_word(&mut self) {
        let chars: Vec<char> = self.text.chars().collect();
        self.cursor = self.cursor.min(chars.len());
        let mut start = self.cursor;
        while start > 0 && chars[start - 1].is_whitespace() {
            start -= 1;
        }
        while start > 0 && !chars[start - 1].is_whitespace() {
            start -= 1;
        }
        let from = self.byte_index(start);
        let to = self.byte_index(self.cursor);
        self.text.replace_range(from..to, "");
        self.cursor = start;
    }

    /// Where the word before the cursor starts: past the spaces before
    /// it, then past letters and digits, or past other marks when the
    /// cursor is after those (so `foo.bar` is three words, as in most
    /// editors). Ctrl+W goes by spaces alone, as in a shell. It steps by
    /// what the screen draws as one (a letter with its accent, an emoji
    /// with VS16, a keycap), never into one.
    fn word_start(&self) -> usize {
        let cursor = self.cursor.min(self.len_chars());
        let clusters = self.clusters();
        let before = clusters.partition_point(|(start, _)| *start < cursor);
        let mut at = before;
        while at > 0 && clusters[at - 1].1 == Kind::Space {
            at -= 1;
        }
        if let Some(kind) = at.checked_sub(1).map(|last| &clusters[last].1) {
            while at > 0 && clusters[at - 1].1 == *kind {
                at -= 1;
            }
        }
        match at < before {
            true => clusters[at].0,
            false => cursor,
        }
    }

    /// Where the word after the cursor ends, the same way.
    fn word_end(&self) -> usize {
        let cursor = self.cursor.min(self.len_chars());
        let clusters = self.clusters();
        // From the one the cursor is in, or the first after it.
        let mut at = clusters
            .partition_point(|(start, _)| *start <= cursor)
            .saturating_sub(1);
        if at < clusters.len() && self.cluster_end(&clusters, at) <= cursor {
            at += 1;
        }
        while at < clusters.len() && clusters[at].1 == Kind::Space {
            at += 1;
        }
        if let Some((_, kind)) = clusters.get(at) {
            while at < clusters.len() && clusters[at].1 == *kind {
                at += 1;
            }
        }
        clusters
            .get(at)
            .map_or(self.len_chars(), |(start, _)| *start)
    }

    /// What the screen draws as one, in order: where each begins (a char
    /// index), and what it is to the word keys (by its first char: the
    /// accent, VS16 or the keycap's mark that follows belongs to it).
    fn clusters(&self) -> Vec<(usize, Kind)> {
        let mut at = 0;
        self.text
            .graphemes(true)
            .map(|grapheme| {
                let start = at;
                at += grapheme.chars().count();
                (start, word_kind(grapheme.chars().next().unwrap_or(' ')))
            })
            .collect()
    }

    /// Where cluster `index` of `clusters` ends (a char index).
    fn cluster_end(&self, clusters: &[(usize, Kind)], index: usize) -> usize {
        clusters
            .get(index + 1)
            .map_or(self.len_chars(), |(start, _)| *start)
    }

    /// The cursor to the start of the word before it (Ctrl+←).
    pub fn word_left(&mut self) {
        self.cursor = self.word_start();
    }

    /// The cursor to the end of the word after it (Ctrl+→).
    pub fn word_right(&mut self) {
        self.cursor = self.word_end();
    }

    /// Delete the word before the cursor (Ctrl+Backspace).
    pub fn delete_word_before(&mut self) {
        let start = self.word_start();
        self.cursor = self.cursor.min(self.len_chars());
        let (from, to) = (self.byte_index(start), self.byte_index(self.cursor));
        self.text.replace_range(from..to, "");
        self.cursor = start;
    }

    /// Delete the word after the cursor (Ctrl+Delete).
    pub fn delete_word_after(&mut self) {
        let end = self.word_end();
        self.cursor = self.cursor.min(self.len_chars());
        let (from, to) = (self.byte_index(self.cursor), self.byte_index(end));
        self.text.replace_range(from..to, "");
    }

    /// Replace the chars in `start..end` with `with` and put the cursor
    /// right after the inserted text. A range past the end of the text
    /// (one made for a text that was replaced since) ends with the text:
    /// the cursor is never left beyond it.
    pub fn replace_range(&mut self, start: usize, end: usize, with: &str) {
        let start = start.min(self.len_chars());
        let from = self.byte_index(start);
        let to = self.byte_index(end.max(start));
        self.text.replace_range(from..to, with);
        self.cursor = start + with.chars().count();
    }

    /// Move the cursor to the given char index (clamped to the text).
    pub fn set_cursor(&mut self, index: usize) {
        self.cursor = index.min(self.len_chars());
    }

    /// Move the cursor to the line above, in text with line breaks.
    /// False (and nothing moves) on the first line.
    pub fn line_up(&mut self) -> bool {
        let chars: Vec<char> = self.text().chars().collect();
        let cursor = self.cursor().min(chars.len());
        let start_of = |end: usize| {
            chars[..end]
                .iter()
                .rposition(|c| *c == '\n')
                .map_or(0, |at| at + 1)
        };
        let line_start = start_of(cursor);
        if line_start == 0 {
            return false;
        }
        let above_end = line_start - 1;
        let above_start = start_of(above_end);
        self.set_cursor(above_start + (cursor - line_start).min(above_end - above_start));
        true
    }

    /// Move the cursor to the line below. False on the last line.
    pub fn line_down(&mut self) -> bool {
        let chars: Vec<char> = self.text().chars().collect();
        let cursor = self.cursor().min(chars.len());
        let Some(to_break) = chars[cursor..].iter().position(|c| *c == '\n') else {
            return false;
        };
        let line_start = chars[..cursor]
            .iter()
            .rposition(|c| *c == '\n')
            .map_or(0, |at| at + 1);
        let below_start = cursor + to_break + 1;
        let below_end = chars[below_start..]
            .iter()
            .position(|c| *c == '\n')
            .map_or(chars.len(), |at| below_start + at);
        self.set_cursor(below_start + (cursor - line_start).min(below_end - below_start));
        true
    }

    /// The text before the cursor.
    pub fn before_cursor(&self) -> &str {
        &self.text[..self.byte_index(self.cursor)]
    }

    /// Replace the text and put the cursor at its end.
    pub fn set(&mut self, text: &str) {
        self.text = text.to_owned();
        self.cursor = self.len_chars();
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    /// Take the text out, leaving the input empty.
    pub fn take(&mut self) -> String {
        self.cursor = 0;
        std::mem::take(&mut self.text)
    }
}

/// The cells ratatui draws `grapheme` in: the width of all of it, so an
/// emoji with a skin tone, or several joined, is two. A line break takes
/// none; a tab or another control character is drawn as a space
/// ([`drawn`]), one cell.
pub fn grapheme_cells(grapheme: &str) -> usize {
    match grapheme {
        "\n" | "\r\n" => 0,
        _ if grapheme.contains(char::is_control) => 1,
        _ => unicode_width::UnicodeWidthStr::width(grapheme),
    }
}

/// A character as it is drawn: ratatui leaves out what holds a control
/// character, so a tab (or another) is a space, the one cell
/// [`grapheme_cells`] gives it. What is sent keeps it.
pub fn drawn(c: char) -> char {
    if c.is_control() { ' ' } else { c }
}

/// What a character is to the word keys: letters and digits make words,
/// and so does a run of other marks (`...`, `://`); spaces part them.
#[derive(PartialEq)]
enum Kind {
    Space,
    Word,
    Mark,
}

fn word_kind(c: char) -> Kind {
    if c.is_whitespace() {
        Kind::Space
    } else if c.is_alphanumeric() || c == '_' {
        Kind::Word
    } else {
        Kind::Mark
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn editing_keys_edit_and_others_are_left_to_the_caller() {
        let mut input = Input::default();
        for c in "hello world".chars() {
            assert!(input.edit(key(KeyCode::Char(c), KeyModifiers::NONE)));
        }
        assert!(input.edit(key(KeyCode::Char('w'), KeyModifiers::CONTROL)));
        assert_eq!(input.text(), "hello ");
        assert!(input.edit(key(KeyCode::Left, KeyModifiers::NONE)));
        assert!(input.edit(key(KeyCode::Backspace, KeyModifiers::NONE)));
        assert_eq!(input.text(), "hell ");
        assert!(!input.edit(key(KeyCode::Enter, KeyModifiers::NONE)));
        assert!(!input.edit(key(KeyCode::Up, KeyModifiers::NONE)));
        assert!(!input.edit(key(KeyCode::Char('x'), KeyModifiers::ALT)));
        assert!(input.edit(key(KeyCode::Char('u'), KeyModifiers::CONTROL)));
        assert!(input.is_empty());
    }

    #[test]
    fn the_view_keeps_the_cursor_in_sight_and_counts_wide_characters() {
        let mut input = Input::default();
        input.set("abcdefghij");
        // The end shows, with a cell left for the cursor.
        assert_eq!(input.view(5), ("ghij".to_owned(), 4));
        input.home();
        assert_eq!(input.view(5), ("abcde".to_owned(), 0));
        // Wide characters take two cells each.
        input.set("日本語です");
        assert_eq!(input.view(7), ("語です".to_owned(), 6));
        input.set_cursor(1);
        assert_eq!(input.view(20), ("日本語です".to_owned(), 2));
        assert_eq!(input.masked().view(20), ("•••••".to_owned(), 1));
    }

    #[test]
    fn the_view_measures_an_emoji_drawn_as_one_as_two_cells() {
        let mut input = Input::default();
        // A thumb with a skin tone, a family joined of four: two cells each.
        input.set("👍🏽x👨‍👩‍👧‍👦");
        assert_eq!(input.view(20), ("👍🏽x👨‍👩‍👧‍👦".to_owned(), 5));
        // Where only part fits, none of it is cut.
        assert_eq!(input.view(4), ("x👨‍👩‍👧‍👦".to_owned(), 3));
        input.set_cursor(2);
        assert_eq!(input.view(20).1, 2);
        // A tab is drawn as a space, one cell, and kept in the text.
        input.set("a\tb");
        assert_eq!(input.view(20), ("a b".to_owned(), 3));
        assert_eq!(input.text(), "a\tb");
    }

    #[test]
    fn a_long_paste_goes_in_at_once_without_carriage_returns() {
        let mut input = Input::default();
        input.set("[]");
        input.set_cursor(1);
        let line = "line with ümlauts\r\n";
        let pasted = line.repeat(4000);
        input.insert_str(&pasted);
        let expected = format!("[{}]", "line with ümlauts\n".repeat(4000));
        assert_eq!(input.text(), expected);
        assert_eq!(input.cursor(), expected.chars().count() - 1);
    }

    #[test]
    fn an_emoji_drawn_as_one_is_stepped_over_and_deleted_as_one() {
        let mut input = Input::default();
        // A thumb with a skin tone, then a family joined of four.
        input.insert_str("👍🏽x👨‍👩‍👧‍👦");
        input.backspace();
        assert_eq!(input.text(), "👍🏽x");
        input.left();
        input.left();
        assert_eq!(input.cursor(), 0);
        input.right();
        input.insert('a');
        assert_eq!(input.text(), "👍🏽ax");
        input.home();
        input.delete();
        assert_eq!(input.text(), "ax");
    }

    #[test]
    fn edits_respect_multibyte_characters() {
        let mut input = Input::default();
        input.insert_str("héllo wörld");
        assert_eq!(input.cursor(), 11);
        input.backspace();
        assert_eq!(input.text(), "héllo wörl");
        input.home();
        input.right();
        input.right();
        input.backspace();
        assert_eq!(input.text(), "hllo wörl");
        input.delete();
        assert_eq!(input.text(), "hlo wörl");
    }

    #[test]
    fn word_keys_move_and_delete_by_words_and_marks() {
        let mut input = Input::default();
        input.insert_str("see https://x.org now");
        let ctrl = |code| key(code, KeyModifiers::CONTROL);
        assert!(input.edit(ctrl(KeyCode::Left)));
        assert_eq!(input.before_cursor(), "see https://x.org ");
        input.edit(ctrl(KeyCode::Left));
        assert_eq!(input.before_cursor(), "see https://x.");
        input.edit(key(KeyCode::Char('b'), KeyModifiers::ALT));
        assert_eq!(input.before_cursor(), "see https://x");
        input.edit(ctrl(KeyCode::Right));
        assert_eq!(input.before_cursor(), "see https://x.");
        input.edit(key(KeyCode::Right, KeyModifiers::ALT));
        assert_eq!(input.before_cursor(), "see https://x.org");

        // Ctrl+Backspace, and Ctrl+H, as most terminals send it.
        input.edit(ctrl(KeyCode::Backspace));
        assert_eq!(input.text(), "see https://x. now");
        input.edit(ctrl(KeyCode::Char('h')));
        assert_eq!(input.text(), "see https://x now");
        input.edit(key(KeyCode::Backspace, KeyModifiers::ALT));
        assert_eq!(input.text(), "see https:// now");
        input.edit(ctrl(KeyCode::Backspace));
        assert_eq!(input.text(), "see https now");

        input.home();
        input.edit(ctrl(KeyCode::Delete));
        assert_eq!(input.text(), " https now");
        input.edit(key(KeyCode::Char('d'), KeyModifiers::ALT));
        assert_eq!(input.text(), " now");
        assert_eq!(input.cursor(), 0);
    }

    #[test]
    fn word_keys_stop_at_the_ends_and_skip_spaces() {
        let mut input = Input::default();
        input.insert_str("  ...  ");
        input.delete_word_before();
        assert_eq!(input.text(), "  ");
        input.word_left();
        assert_eq!(input.cursor(), 0);
        input.delete_word_before();
        input.word_right();
        assert_eq!(input.cursor(), 2);
        input.delete_word_after();
        assert_eq!(input.text(), "  ");
        // Multibyte characters are words like any.
        input.set("grüße 👋");
        input.delete_word_before();
        assert_eq!(input.text(), "grüße ");
        input.delete_word_before();
        assert_eq!(input.text(), "");
    }

    #[test]
    fn word_keys_take_what_is_drawn_as_one_whole() {
        // "café" with its accent as a mark of its own (NFD).
        let mut input = Input::default();
        input.set("au cafe\u{301}");
        input.delete_word_before();
        assert_eq!(input.text(), "au ");
        input.set("au cafe\u{301}");
        input.word_left();
        assert_eq!(input.before_cursor(), "au ");
        input.word_right();
        assert_eq!(input.before_cursor(), "au cafe\u{301}");
        // A heart with VS16 and a keycap, which are marks: one word each
        // here, never split.
        input.set("so ❤\u{fe0f}");
        input.delete_word_before();
        assert_eq!(input.text(), "so ");
        input.set("#\u{fe0f}\u{20e3} go");
        input.home();
        input.delete_word_after();
        assert_eq!(input.text(), " go");
        input.set("e\u{301}e\u{301}!");
        input.home();
        input.word_right();
        assert_eq!(input.before_cursor(), "e\u{301}e\u{301}");
    }

    #[test]
    fn delete_word_removes_the_previous_word_and_spaces() {
        let mut input = Input::default();
        input.insert_str("one two  ");
        input.delete_word();
        assert_eq!(input.text(), "one ");
        input.delete_word();
        assert_eq!(input.text(), "");
        assert_eq!(input.cursor(), 0);
    }

    #[test]
    fn a_range_past_the_end_leaves_the_cursor_inside_the_text() {
        // A range made for a longer text that was replaced since.
        let mut input = Input::default();
        input.set("ab");
        input.replace_range(6, 9, "there");
        assert_eq!(input.text(), "abthere");
        assert_eq!(input.cursor(), 7);
        // Every key after it works on the text that is there.
        input.delete_word();
        assert_eq!(input.text(), "");
        input.set("ab");
        input.replace_range(6, 9, "");
        input.insert('c');
        input.backspace();
        input.delete();
        input.line_up();
        input.line_down();
        assert_eq!((input.text(), input.cursor()), ("ab", 2));
        assert_eq!(input.before_cursor(), "ab");
    }

    #[test]
    fn take_empties_the_input() {
        let mut input = Input::default();
        input.insert_str("hi");
        assert_eq!(input.take(), "hi");
        assert!(input.is_empty());
        assert_eq!(input.cursor(), 0);
    }
}

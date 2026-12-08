// SPDX-License-Identifier: MPL-2.0

//! Copying part of a message, not all of it (`c` does that).
//!
//! With the mouse: dragging over the conversation marks the cells passed
//! over, as a terminal's own selection does, and lets go of them onto the
//! clipboard; a double-click on a word of a text message copies that word.
//! Both read the conversation as it was drawn ([`ScreenText`], recorded by
//! `ui::draw`), so what is copied is what was seen.
//!
//! With keys: `v` on the selected message opens [`TextSelect`], its text
//! with a cursor. The arrows and the word keys move it, Shift with them (or
//! `v` first) marks, and Enter copies what is marked, or the word at the
//! cursor where nothing is.

use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::layout::{Position, Rect};

use super::*;

/// The conversation as last drawn: one string per cell, row by row, of
/// the area inside its border.
#[derive(Clone, Debug, Default)]
pub struct ScreenText {
    pub area: Rect,
    pub rows: Vec<Vec<String>>,
}

/// A drag with the left button over the conversation: where it began and
/// where the pointer is now (inside the conversation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drag {
    pub from: Position,
    pub to: Position,
}

impl Drag {
    /// The first and last cell, in reading order.
    pub fn ends(&self) -> (Position, Position) {
        let (a, b) = (self.from, self.to);
        if (a.y, a.x) <= (b.y, b.x) {
            (a, b)
        } else {
            (b, a)
        }
    }

    /// Whether the cell at `at` is among those passed over: from the first
    /// one to the end of its row, whole rows between, and the last row up
    /// to the last one, as terminals select.
    pub fn covers(&self, at: Position) -> bool {
        let (first, last) = self.ends();
        (at.y, at.x) >= (first.y, first.x) && (at.y, at.x) <= (last.y, last.x)
    }
}

/// What a cell shows, as text: nothing for the cells of a picture (kitty's
/// placeholders) and for the second half of a wide character.
fn cell_text(symbol: &str) -> &str {
    if symbol.starts_with('\u{10EEEE}') {
        " "
    } else {
        symbol
    }
}

impl ScreenText {
    /// The row at screen row `y`, if it is one of the conversation's.
    fn row(&self, y: u16) -> Option<&Vec<String>> {
        let index = y.checked_sub(self.area.y)?;
        self.rows.get(usize::from(index))
    }

    /// The text of the cells `drag` passed over: each row without the
    /// spaces at its end, rows on lines of their own.
    pub fn between(&self, drag: Drag) -> String {
        let (first, last) = drag.ends();
        let mut lines = Vec::new();
        for y in first.y..=last.y {
            let Some(row) = self.row(y) else {
                continue;
            };
            let left = self.area.x;
            let from = if y == first.y {
                first.x.saturating_sub(left)
            } else {
                0
            };
            let to = if y == last.y {
                last.x.saturating_sub(left)
            } else {
                self.area.width.saturating_sub(1)
            };
            let line: String = row
                .iter()
                .enumerate()
                .filter(|(x, _)| (from..=to).contains(&(*x as u16)))
                .map(|(_, symbol)| cell_text(symbol))
                .collect();
            lines.push(line.trim_end().to_owned());
        }
        lines.join("\n").trim().to_owned()
    }

    /// The word under the cell at `at`: what is not space around it, without
    /// the marks that end a sentence or enclose a word (so a link in
    /// brackets is taken without them).
    pub fn word_at(&self, at: Position) -> Option<String> {
        let row = self.row(at.y)?;
        let chars: Vec<char> = row.iter().flat_map(|s| cell_text(s).chars()).collect();
        // A wide character takes two cells and one char: the chars of the
        // cells before the one pointed at.
        let column = usize::from(at.x.checked_sub(self.area.x)?);
        let index = row
            .iter()
            .take(column)
            .map(|symbol| cell_text(symbol).chars().count())
            .sum();
        let (start, end) = word_around(&chars, index)?;
        Some(chars[start..end].iter().collect())
    }
}

/// The word around the char at `at` in `chars` (start, end): the run of
/// what is not space, without enclosing marks at its ends. None on a space.
pub fn word_around(chars: &[char], at: usize) -> Option<(usize, usize)> {
    if chars.get(at).is_none_or(|c| c.is_whitespace()) {
        return None;
    }
    let mut start = at;
    while start > 0 && !chars[start - 1].is_whitespace() {
        start -= 1;
    }
    let mut end = at + 1;
    while end < chars.len() && !chars[end].is_whitespace() {
        end += 1;
    }
    const AROUND: &[char] = &[
        '(', ')', '[', ']', '{', '}', '<', '>', '"', '\'', '«', '»', '“', '”', '„', '‘', '’', ',',
        '.', ';', ':', '!', '?', '*', '_', '`', '~',
    ];
    while start < end && AROUND.contains(&chars[start]) {
        start += 1;
    }
    while end > start && AROUND.contains(&chars[end - 1]) {
        end -= 1;
    }
    (start < end).then_some((start, end))
}

/// The rows `text` takes at `width` cells, as char ranges (start, end):
/// broken at its line ends, and where a row is full after its last space
/// (inside a word that has none).
pub fn rows(text: &str, width: usize) -> Vec<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let cells = |c: &char| crate::inline::cells(*c);
    let width = width.max(1);
    let mut rows = Vec::new();
    let (mut start, mut used, mut space, mut at) = (0, 0, None, 0);
    while at < chars.len() {
        let c = chars[at];
        if c == '\n' {
            rows.push((start, at));
            (start, used, space) = (at + 1, 0, None);
            at += 1;
            continue;
        }
        if used + cells(&c) > width && at > start {
            let cut = match space {
                Some(space) if space > start => space + 1,
                _ => at,
            };
            rows.push((start, cut));
            start = cut;
            used = chars[start..at].iter().map(cells).sum();
            space = None;
            continue;
        }
        if c == ' ' {
            space = Some(at);
        }
        used += cells(&c);
        at += 1;
    }
    rows.push((start, chars.len()));
    rows
}

/// The dialog that copies part of one message: its text, a cursor in it
/// and where marking began.
#[derive(Clone, Debug, Default)]
pub struct TextSelect {
    /// The text, with the cursor (read only: only moves).
    pub text: Input,
    /// Where the marked part begins (a char index), while there is one.
    pub anchor: Option<usize>,
    /// `v` was pressed: the cursor marks as it moves, without Shift.
    pub marking: bool,
}

impl TextSelect {
    pub fn new(text: &str) -> Self {
        let mut input = Input::default();
        input.set(text);
        input.home();
        Self {
            text: input,
            ..Self::default()
        }
    }

    /// The marked chars (start, end), if any are.
    pub fn marked(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        let cursor = self.text.cursor();
        let (start, end) = (anchor.min(cursor), anchor.max(cursor));
        (start < end).then_some((start, end))
    }

    /// What Enter copies: the marked part, else the word at the cursor.
    pub fn to_copy(&self) -> Option<String> {
        let chars: Vec<char> = self.text.text().chars().collect();
        let (start, end) = self
            .marked()
            .or_else(|| word_around(&chars, self.text.cursor()))?;
        Some(chars[start..end].iter().collect())
    }

    /// Move the cursor by `key`; true when it was a key that moves. With
    /// Shift, or after `v`, the part passed over is marked.
    pub fn moved(&mut self, key: KeyEvent) -> bool {
        let words = key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let before = self.text.cursor();
        let text = &mut self.text;
        match key.code {
            KeyCode::Left if words => text.word_left(),
            KeyCode::Right if words => text.word_right(),
            KeyCode::Left | KeyCode::Char('h') => text.left(),
            KeyCode::Right | KeyCode::Char('l') => text.right(),
            KeyCode::Char('b') => text.word_left(),
            KeyCode::Char('w') => text.word_right(),
            KeyCode::Up | KeyCode::Char('k') => {
                text.line_up();
            }
            KeyCode::Down | KeyCode::Char('j') => {
                text.line_down();
            }
            KeyCode::Home | KeyCode::Char('0') => text.home(),
            KeyCode::End | KeyCode::Char('$') => text.end(),
            _ => return false,
        }
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        if shift || self.marking {
            self.anchor.get_or_insert(before);
        } else {
            self.anchor = None;
        }
        true
    }
}

impl App {
    pub(super) fn on_text_select_key(&mut self, key: KeyEvent) {
        let Some(select) = self.overlays.get_mut::<TextSelect>() else {
            return;
        };
        if select.moved(key) {
            return;
        }
        match key.code {
            KeyCode::Esc => self.overlays.close::<TextSelect>(),
            KeyCode::Char('v') => {
                select.marking = !select.marking;
                select.anchor = select.marking.then(|| select.text.cursor());
            }
            KeyCode::Char('a') => {
                select.anchor = Some(0);
                select.text.end();
            }
            KeyCode::Enter | KeyCode::Char('y' | 'c') => {
                let copied = select.to_copy();
                match copied {
                    Some(text) => {
                        self.overlays.close::<TextSelect>();
                        self.copy_part(text);
                    }
                    None => {
                        self.notice =
                            Some("Nothing marked: Shift with the arrows marks.".to_owned())
                    }
                }
            }
            _ => {}
        }
    }

    /// Put `text`, part of a message, on the clipboard and say so.
    pub(super) fn copy_part(&mut self, text: String) {
        let shown: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let shown = if shown.chars().count() > 40 {
            format!("{}…", shown.chars().take(39).collect::<String>())
        } else {
            shown
        };
        self.notice = Some(format!("Copied: {shown}"));
        self.effects.push(Effect::Copy(text));
    }

    /// A drag over the conversation was let go: copy what it passed over.
    pub(super) fn copy_dragged(&mut self, drag: Drag) {
        if drag.from == drag.to {
            return;
        }
        let text = self.timeline_text.between(drag);
        if !text.is_empty() {
            self.copy_part(text);
        }
    }

    /// A double-click on a text message: copy the word under the pointer.
    pub(super) fn copy_word_at(&mut self, at: Position) {
        if let Some(word) = self.timeline_text.word_at(at) {
            self.copy_part(word);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(lines: &[&str]) -> ScreenText {
        ScreenText {
            area: Rect::new(10, 5, 20, lines.len() as u16),
            rows: lines
                .iter()
                .map(|line| {
                    let mut row: Vec<String> = line.chars().map(String::from).collect();
                    row.resize(20, " ".into());
                    row
                })
                .collect(),
        }
    }

    fn at(x: u16, y: u16) -> Position {
        Position { x, y }
    }

    #[test]
    fn a_drag_copies_the_cells_passed_over_in_reading_order() {
        let screen = screen(&["amy  hello there", "     second line"]);
        // From "there" back to "second", dragged upwards.
        let drag = Drag {
            from: at(10 + 10, 6),
            to: at(10 + 11, 5),
        };
        assert_eq!(screen.between(drag), "there\n     second");
        let one_word = Drag {
            from: at(15, 5),
            to: at(19, 5),
        };
        assert_eq!(screen.between(one_word), "hello");
        assert!(drag.covers(at(29, 5)) && drag.covers(at(10, 6)));
        assert!(!drag.covers(at(20, 5)) && !drag.covers(at(21, 6)));
    }

    #[test]
    fn a_double_click_takes_the_word_without_the_marks_around_it() {
        let screen = screen(&["see (https://x.org)."]);
        assert_eq!(screen.word_at(at(16, 5)).as_deref(), Some("https://x.org"));
        assert_eq!(screen.word_at(at(11, 5)).as_deref(), Some("see"));
        assert_eq!(screen.word_at(at(13, 5)), None);
        assert_eq!(screen.word_at(at(16, 9)), None);
    }

    #[test]
    fn picture_cells_are_not_copied() {
        let mut screen = screen(&["ab"]);
        screen.rows[0][0] = "\u{10EEEE}\u{0305}".into();
        let drag = Drag {
            from: at(10, 5),
            to: at(11, 5),
        };
        assert_eq!(screen.between(drag), "b");
    }

    #[test]
    fn rows_break_at_line_ends_and_after_the_last_space_that_fits() {
        assert_eq!(rows("one two three", 8), [(0, 8), (8, 13)]);
        assert_eq!(rows("abcdefghij", 4), [(0, 4), (4, 8), (8, 10)]);
        assert_eq!(rows("a\n\nb", 10), [(0, 1), (2, 2), (3, 4)]);
        assert_eq!(rows("", 10), [(0, 0)]);
        // A wide character that does not fit goes to the next row.
        assert_eq!(rows("abc👋", 4), [(0, 3), (3, 4)]);
    }

    #[test]
    fn keys_mark_with_shift_or_after_v_and_enter_takes_the_word_otherwise() {
        let press = |code, modifiers| KeyEvent::new(code, modifiers);
        let mut select = TextSelect::new("one two, three");
        assert_eq!(select.to_copy().as_deref(), Some("one"));
        select.moved(press(KeyCode::Char('w'), KeyModifiers::NONE));
        select.moved(press(KeyCode::Right, KeyModifiers::NONE));
        assert_eq!(select.to_copy().as_deref(), Some("two"));
        select.moved(press(
            KeyCode::Right,
            KeyModifiers::SHIFT | KeyModifiers::CONTROL,
        ));
        select.moved(press(
            KeyCode::Right,
            KeyModifiers::SHIFT | KeyModifiers::CONTROL,
        ));
        assert_eq!(select.to_copy().as_deref(), Some("two,"));
        // Moving without Shift lets go of it.
        select.moved(press(KeyCode::End, KeyModifiers::NONE));
        assert_eq!(select.marked(), None);
        select.marking = true;
        select.moved(press(KeyCode::Left, KeyModifiers::CONTROL));
        assert_eq!(select.to_copy().as_deref(), Some("three"));
        assert!(!select.moved(press(KeyCode::Char('x'), KeyModifiers::NONE)));
    }
}

// SPDX-License-Identifier: MPL-2.0

//! Crossterm's backend, with wide characters written so that every
//! terminal shows them where ratatui put them.
//!
//! Terminals disagree on the width of some emoji (those with VS16, as ❤️
//! or the 👍️ other clients send: two columns in kitty and Ghostty, one in
//! others). Ratatui's diff writes the column behind such an emoji right
//! after it, and the backend writes it as "the next column" without
//! moving the cursor: where the emoji took two columns, that text and
//! everything after it lands one column further on (a count of 2 next to
//! a stale 1 read "21"), and where only that column is written, it wipes
//! the emoji's second half and with it the emoji (a "1" with no emoji).
//! Here the columns behind a wide character are blanked first, the
//! character is written over them, and whatever follows it is put in its
//! place with a cursor move.

use std::io::{self, Write};

use ratatui::backend::{Backend, ClearType, CrosstermBackend, WindowSize};
use ratatui::buffer::{Cell, CellWidth};
use ratatui::layout::{Position, Size};

pub struct Screen<W: Write> {
    inner: CrosstermBackend<W>,
}

impl<W: Write> Screen<W> {
    pub fn new(writer: W) -> Self {
        Self {
            inner: CrosstermBackend::new(writer),
        }
    }
}

impl<W: Write> Backend for Screen<W> {
    type Error = io::Error;

    fn draw<'a, I>(&mut self, content: I) -> io::Result<()>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        // Each of the inner backend's draws starts with a cursor move.
        let mut run: Vec<(u16, u16, &Cell)> = Vec::new();
        // The columns (row, up to) the last wide character covers.
        let mut covered: Option<(u16, u16)> = None;
        for (x, y, cell) in content {
            if let Some((row, end)) = covered
                && row == y
                && x < end
            {
                // Blanked before the character, which covers it.
                continue;
            }
            let width = cell.cell_width();
            if width <= 1 {
                run.push((x, y, cell));
                continue;
            }
            self.inner.draw(run.drain(..))?;
            let mut blank = cell.clone();
            blank.set_symbol(" ");
            self.inner
                .draw((1..width).map(|offset| (x.saturating_add(offset), y, &blank)))?;
            self.inner.draw(std::iter::once((x, y, cell)))?;
            covered = Some((y, x.saturating_add(width)));
        }
        self.inner.draw(run.into_iter())
    }

    fn append_lines(&mut self, n: u16) -> io::Result<()> {
        self.inner.append_lines(n)
    }

    fn hide_cursor(&mut self) -> io::Result<()> {
        self.inner.hide_cursor()
    }

    fn show_cursor(&mut self) -> io::Result<()> {
        self.inner.show_cursor()
    }

    fn get_cursor_position(&mut self) -> io::Result<Position> {
        self.inner.get_cursor_position()
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> io::Result<()> {
        self.inner.set_cursor_position(position)
    }

    fn clear(&mut self) -> io::Result<()> {
        self.inner.clear()
    }

    fn clear_region(&mut self, clear_type: ClearType) -> io::Result<()> {
        self.inner.clear_region(clear_type)
    }

    fn size(&self) -> io::Result<Size> {
        self.inner.size()
    }

    fn window_size(&mut self) -> io::Result<WindowSize> {
        self.inner.window_size()
    }

    fn flush(&mut self) -> io::Result<()> {
        Backend::flush(&mut self.inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use unicode_segmentation::UnicodeSegmentation;

    /// A terminal as far as text and cursor moves go: it draws an emoji
    /// with VS16 two columns wide, or one (`narrow_vs16`). Writing into
    /// either half of a wide character wipes it, as terminals do.
    struct Model {
        cells: Vec<Vec<String>>,
        narrow_vs16: bool,
    }

    impl Model {
        fn new(width: usize, height: usize, narrow_vs16: bool) -> Self {
            Self {
                cells: vec![vec![" ".to_owned(); width]; height],
                narrow_vs16,
            }
        }

        fn width_of(&self, grapheme: &str) -> usize {
            if self.narrow_vs16 && grapheme.contains('\u{fe0f}') {
                return 1;
            }
            unicode_width::UnicodeWidthStr::width(grapheme)
        }

        fn put(&mut self, row: usize, column: usize, grapheme: &str, width: usize) {
            let line = &mut self.cells[row];
            // What this lands on goes, wide characters whole.
            for at in column..(column + width).min(line.len()) {
                if line[at].is_empty() && at > 0 {
                    line[at - 1] = " ".to_owned();
                }
                if at + 1 < line.len() && line[at + 1].is_empty() {
                    line[at + 1] = " ".to_owned();
                }
                line[at] = " ".to_owned();
            }
            if column < line.len() {
                line[column] = grapheme.to_owned();
                for at in column + 1..(column + width).min(line.len()) {
                    line[at] = String::new();
                }
            }
        }

        /// Plays what a backend wrote.
        fn play(&mut self, bytes: &[u8]) {
            let text = String::from_utf8_lossy(bytes).into_owned();
            let (mut row, mut column) = (0usize, 0usize);
            let mut rest = text.as_str();
            while !rest.is_empty() {
                if let Some(after) = rest.strip_prefix("\x1b[") {
                    let end = after
                        .find(|c: char| ('@'..='~').contains(&c))
                        .expect("a finished sequence");
                    if after.as_bytes()[end] == b'H' {
                        let mut numbers = after[..end].split(';');
                        row = numbers.next().unwrap().parse::<usize>().unwrap() - 1;
                        column = numbers.next().unwrap().parse::<usize>().unwrap() - 1;
                    }
                    rest = &after[end + 1..];
                    continue;
                }
                let grapheme = rest.graphemes(true).next().unwrap();
                let grapheme = &grapheme[..grapheme.find('\x1b').unwrap_or(grapheme.len())];
                let width = self.width_of(grapheme);
                self.put(row, column, grapheme, width);
                column += width;
                rest = &rest[grapheme.len()..];
            }
        }

        fn line(&self, row: usize) -> String {
            self.cells[row].concat().trim_end().to_owned()
        }
    }

    fn buffer(text: &str) -> Buffer {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 20, 1));
        buffer.set_string(0, 0, text, ratatui::style::Style::new());
        buffer
    }

    /// What the terminal shows after the screen went from `before` to
    /// `after`, written by `draw` (a backend over a byte buffer).
    fn shown(narrow_vs16: bool, frames: &[&str], ours: bool) -> String {
        let mut model = Model::new(20, 1, narrow_vs16);
        let mut previous = Buffer::empty(Rect::new(0, 0, 20, 1));
        for frame in frames {
            let next = buffer(frame);
            let mut bytes = Vec::new();
            if ours {
                let mut screen = Screen::new(&mut bytes);
                screen.draw(previous.diff(&next).into_iter()).unwrap();
            } else {
                let mut screen = CrosstermBackend::new(&mut bytes);
                screen.draw(previous.diff(&next).into_iter()).unwrap();
            }
            model.play(&bytes);
            previous = next;
        }
        model.line(0)
    }

    #[test]
    fn a_reaction_count_stays_beside_its_emoji_in_every_terminal() {
        // A reaction row that changed under the emoji's second column,
        // then one with a count that changed.
        for frames in [
            &["ab 1  👍️ 3", "❤️ 1  👍️ 3", "❤️ 2  👍️ 3"][..],
            &["xy12", "❤️ 2"],
            &["👍️ 21", "❤️ 2  👍️ 1"],
        ] {
            for narrow in [false, true] {
                // As the last screen drawn whole.
                let whole = shown(narrow, &frames[frames.len() - 1..], true);
                assert_eq!(
                    shown(narrow, frames, true),
                    whole,
                    "{frames:?}, narrow VS16: {narrow}"
                );
            }
        }
        assert_eq!(shown(false, &["❤️ 2"], true), "❤️ 2");
        // Crossterm's own backend, where the emoji is two columns wide,
        // loses the count: the bug this is for.
        assert_eq!(shown(false, &["xy12", "❤️ 2"], false), "❤️");
    }

    #[test]
    fn what_was_behind_an_emoji_goes_where_it_is_drawn_one_column_wide() {
        let frames = ["xyz", "❤️z"];
        assert_eq!(shown(true, &frames, true), "❤️ z");
        assert_eq!(shown(false, &frames, true), "❤️z");
    }
}

// SPDX-License-Identifier: MPL-2.0

//! Pictures on the terminal: which way they are drawn (kitty graphics,
//! Sixel, half blocks, not at all), the ones held for the conversation
//! shown and the logo, the rows they take in a layout, and what has to
//! be written to the terminal for them. Nothing else asks which
//! protocol is in use to show a picture.

use std::collections::HashMap;

use ratatui::{
    buffer::Buffer,
    style::{Color, Style},
    text::{Line, Span},
};

use crate::model::Preview;

/// How pictures are drawn in the conversation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Graphics {
    /// Sharp pictures through the kitty graphics protocol.
    Kitty,
    /// Sharp pictures as Sixel graphics.
    Sixel,
    /// Coloured half-block characters; works in any true-colour terminal.
    #[default]
    Blocks,
    Off,
}

impl Graphics {
    /// `auto` (or anything unknown) picks kitty graphics where supported.
    pub fn from_label(label: &str, kitty_supported: bool, sixel_supported: bool) -> Self {
        match label.trim() {
            "kitty" => Self::Kitty,
            "sixel" => Self::Sixel,
            "blocks" => Self::Blocks,
            "off" => Self::Off,
            _ if kitty_supported => Self::Kitty,
            _ if sixel_supported => Self::Sixel,
            _ => Self::Blocks,
        }
    }
}

/// A Sixel picture and the cells it fills on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub x: u16,
    pub y: u16,
    pub columns: u16,
    pub rows: u16,
    /// Which picture: its message's event id, or the logo's key.
    pub key: String,
    /// The message is selected (its background differs).
    pub selected: bool,
}

/// How a picture goes into a layout ([`Pictures::drawn`]).
pub enum Drawn {
    /// As these lines (placeholder cells for kitty, or half blocks).
    Lines(Vec<Line<'static>>),
    /// Painted over this many rows and columns kept free for it
    /// ([`Pictures::place`] says where, once all of them are in view).
    Painted { rows: usize, columns: usize },
}

#[derive(Debug)]
pub struct Pictures {
    /// The way in use: what the setting asks for and the terminal can do.
    pub graphics: Graphics,
    /// Whether the terminal can show pictures itself (kitty graphics).
    pub kitty_supported: bool,
    /// Whether the terminal is known to draw Sixel graphics.
    pub sixel_supported: bool,
    /// The rows the conversation has on screen (0: not known yet). A
    /// Sixel picture is painted only when all of it is in view: one
    /// taller than this is made smaller ([`fitted`]).
    pub view_rows: usize,
    /// The pictures held, by their message's event id (or the logo's key).
    previews: HashMap<String, Preview>,
    /// Those the terminal has a copy of (kitty), with its id there.
    kitty_ids: HashMap<String, u32>,
    next_kitty_id: u32,
    /// Those made into Sixel sequences.
    sixel: HashMap<String, String>,
    /// What those were made of (the picture, its columns and rows), to
    /// make them again for another cell size: a Sixel picture has its
    /// size in pixels.
    sixel_made_of: HashMap<String, (Vec<u8>, usize, usize)>,
    /// Smaller copies of those, for where the whole one has no room: the
    /// last size each was painted at (columns, rows), and its sequence.
    sixel_fitted: HashMap<String, ((usize, usize), String)>,
    /// The size of a terminal cell in pixels, for Sixel pictures.
    cell_px: (u16, u16),
    /// For which way of drawing (and cell size) the logo was made.
    logo_for: Option<(Graphics, (u16, u16))>,
    /// Where the frame being drawn wants Sixel pictures.
    placements: Vec<Placement>,
    /// The Sixel pictures painted on the terminal right now.
    painted: Vec<Placement>,
}

impl Default for Pictures {
    fn default() -> Self {
        Self {
            graphics: Graphics::default(),
            kitty_supported: false,
            sixel_supported: false,
            view_rows: 0,
            previews: HashMap::new(),
            kitty_ids: HashMap::new(),
            next_kitty_id: 1,
            sixel: HashMap::new(),
            sixel_made_of: HashMap::new(),
            sixel_fitted: HashMap::new(),
            cell_px: (10, 20),
            logo_for: None,
            placements: Vec::new(),
            painted: Vec::new(),
        }
    }
}

impl Pictures {
    /// Follow the picture setting (`auto`, `kitty`, `sixel`, `blocks`,
    /// `off`). Pictures loaded from now on are drawn that way.
    pub fn set_mode(&mut self, label: &str) {
        self.graphics = Graphics::from_label(label, self.kitty_supported, self.sixel_supported);
    }

    /// The terminal's cells have this size in pixels (Sixel pictures are
    /// made to fit them).
    /// When that changed (the terminal zoomed), the pictures are made
    /// again for it and painted anew; the logo is made again by itself
    /// ([`Pictures::ensure_logo`]).
    pub fn set_cell_px(&mut self, cell_px: (u16, u16)) {
        if cell_px == self.cell_px {
            return;
        }
        self.cell_px = cell_px;
        for (key, (png, columns, rows)) in &self.sixel_made_of {
            match crate::sixel::for_preview(png, *columns, *rows, cell_px) {
                Some(sixel) => self.sixel.insert(key.clone(), sixel),
                None => self.sixel.remove(key),
            };
        }
        // Made again when they are painted next.
        self.sixel_fitted.clear();
        self.painted.clear();
    }

    /// Take a picture in, under `key`. Returns what to write to the
    /// terminal for it (kitty gets its copy).
    pub fn add(&mut self, key: String, mut preview: Preview) -> Option<String> {
        if self.graphics == Graphics::Off {
            return None;
        }
        let mut sequence = None;
        if !preview.png.is_empty() {
            match self.graphics {
                Graphics::Sixel => {
                    if let Some(sixel) = crate::sixel::for_preview(
                        &preview.png,
                        preview.png_columns,
                        preview.png_rows,
                        self.cell_px,
                    ) {
                        self.sixel.insert(key.clone(), sixel);
                        if key != crate::logo::KEY {
                            self.sixel_made_of.insert(
                                key.clone(),
                                (preview.png.clone(), preview.png_columns, preview.png_rows),
                            );
                        }
                    }
                }
                Graphics::Kitty => {
                    let id = self.next_kitty_id;
                    self.next_kitty_id += 1;
                    sequence = Some(crate::kitty::transmit(
                        id,
                        &preview.png,
                        preview.png_columns,
                        preview.png_rows,
                    ));
                    self.kitty_ids.insert(key.clone(), id);
                }
                Graphics::Blocks | Graphics::Off => {}
            }
        }
        // The terminal has its copy now (or does not want one).
        preview.png = Vec::new();
        self.previews.insert(key, preview);
        sequence
    }

    /// Let go of the conversation's pictures (the logo stays). Returns
    /// what to write to the terminal so that it lets go of its copies.
    pub fn clear(&mut self) -> Vec<String> {
        let logo = crate::logo::KEY;
        self.previews.retain(|key, _| key == logo);
        self.sixel.retain(|key, _| key == logo);
        self.sixel_made_of.clear();
        self.sixel_fitted.clear();
        let gone: Vec<String> = self
            .kitty_ids
            .keys()
            .filter(|key| *key != logo)
            .cloned()
            .collect();
        gone.iter()
            .filter_map(|key| self.kitty_ids.remove(key))
            .map(crate::kitty::delete)
            .collect()
    }

    /// Have the logo of the start screen ready, made for how pictures are
    /// drawn now (again when that changed). Nothing when pictures are
    /// off: the start screen shows the text moth then. Returns what to
    /// write to the terminal for it.
    pub fn ensure_logo(&mut self) -> Option<String> {
        let now = (self.graphics, self.cell_px);
        if self.graphics == Graphics::Off || self.logo_for == Some(now) {
            return None;
        }
        self.logo_for = Some(now);
        let key = crate::logo::KEY;
        self.previews.remove(key);
        self.sixel.remove(key);
        let stale = self.kitty_ids.remove(key).map(crate::kitty::delete);
        let fresh = crate::logo::preview(self.graphics == Graphics::Kitty)
            .and_then(|preview| self.add(key.to_owned(), preview));
        match (stale, fresh) {
            (Some(stale), Some(fresh)) => Some(stale + fresh.as_str()),
            (stale, fresh) => stale.or(fresh),
        }
    }

    /// The rows and columns the picture under `key` takes.
    pub fn size(&self, key: &str) -> Option<(usize, usize)> {
        let preview = self.previews.get(key)?;
        Some(match self.graphics {
            Graphics::Kitty | Graphics::Sixel => (preview.png_rows, preview.png_columns),
            Graphics::Blocks | Graphics::Off => (preview.rows(), preview.width),
        })
    }

    /// The picture under `key` for a layout with room for `max_width`
    /// cells of it. Lines are indented by two cells, as in a message.
    pub fn drawn(&self, key: &str, max_width: usize) -> Option<Drawn> {
        let preview = self.previews.get(key)?;
        // (Only while Sixel is what is drawn with: after the setting
        // changed, a picture made for it earlier is drawn the new way.)
        if self.graphics == Graphics::Sixel && self.sixel.contains_key(key) {
            let whole = (preview.png_columns, preview.png_rows);
            // A picture whose original is kept is made smaller where the
            // whole one has no room (the logo only shows where it fits).
            let size = if self.sixel_made_of.contains_key(key) {
                fitted(whole, max_width, rows_for_picture(self.view_rows))
            } else {
                let fits =
                    whole.0 <= max_width && (self.view_rows == 0 || whole.1 <= self.view_rows);
                fits.then_some(whole)
            };
            if let Some((columns, rows)) = size {
                return Some(Drawn::Painted { rows, columns });
            }
        }
        Some(Drawn::Lines(match self.kitty_ids.get(key) {
            Some(id) => placeholder_lines(preview, *id, max_width),
            None => block_lines(preview, max_width),
        }))
    }

    /// What a layout with pictures in it depends on, of this: when it
    /// changes, they have to be laid out anew.
    pub fn made_of(&self) -> (Graphics, usize, usize, usize, (u16, u16), usize) {
        (
            self.graphics,
            self.previews.len(),
            self.kitty_ids.len(),
            self.sixel.len(),
            self.cell_px,
            self.view_rows,
        )
    }

    /// The terminal wiped its screen (it was resized): what was painted
    /// on it is gone, and is painted again with the next frame.
    pub fn wiped(&mut self) {
        self.painted.clear();
    }

    /// A new frame is drawn: nothing is placed yet.
    pub fn start_frame(&mut self) {
        self.placements.clear();
    }

    /// The frame being drawn keeps these cells free for a painted picture.
    pub fn place(&mut self, placement: Placement) {
        self.placements.push(placement);
    }

    /// The placements of the frame just drawn into `buffer` that can be
    /// painted: those whose cells are all blank (nothing covers them).
    pub fn visible(&self, buffer: &Buffer) -> Vec<Placement> {
        let free = |placement: &Placement| {
            (placement.y..placement.y + placement.rows).all(|y| {
                (placement.x..placement.x + placement.columns)
                    .all(|x| buffer.cell((x, y)).is_some_and(|cell| cell.symbol() == " "))
            })
        };
        self.placements
            .iter()
            .filter(|placement| free(placement))
            .cloned()
            .collect()
    }

    /// Whether the painted pictures are no longer the `visible` ones.
    /// Sixel pictures sit on top of the text: then the screen is to be
    /// wiped, drawn again, and [`Pictures::paint`]ed.
    pub fn stale(&self, visible: &[Placement]) -> bool {
        // Also once after Sixel was switched off, to wipe what it painted.
        (self.graphics == Graphics::Sixel || !self.painted.is_empty()) && self.painted != visible
    }

    /// What to write to the terminal to paint `visible` onto a frame
    /// freshly drawn; the cursor stays where the frame put it.
    pub fn paint(&mut self, visible: Vec<Placement>) -> String {
        let mut out = String::from("\x1b7");
        for placement in &visible {
            if let Some(sixel) = self.sixel_for(placement) {
                out.push_str(&format!("\x1b[{};{}H", placement.y + 1, placement.x + 1));
                out.push_str(sixel);
            }
        }
        out.push_str("\x1b8");
        self.painted = visible;
        out
    }

    /// The Sixel sequence for a placement: the whole picture, or a copy
    /// made for the smaller size it was laid out at (made once per size).
    fn sixel_for(&mut self, placement: &Placement) -> Option<&String> {
        let key = &placement.key;
        let size = (usize::from(placement.columns), usize::from(placement.rows));
        let whole = self
            .previews
            .get(key)
            .map(|preview| (preview.png_columns, preview.png_rows));
        if whole == Some(size) || !self.sixel_made_of.contains_key(key) {
            return self.sixel.get(key);
        }
        if self
            .sixel_fitted
            .get(key)
            .is_none_or(|(made, _)| *made != size)
        {
            let (png, _, _) = &self.sixel_made_of[key];
            let sixel = crate::sixel::for_preview(png, size.0, size.1, self.cell_px)?;
            self.sixel_fitted.insert(key.clone(), (size, sixel));
        }
        self.sixel_fitted.get(key).map(|(_, sixel)| sixel)
    }

    /// What to write to the terminal when mothrix leaves it.
    pub fn leave(&self) -> Option<String> {
        (self.graphics == Graphics::Kitty).then(crate::kitty::delete_all)
    }
}

/// The rows of the conversation in view (0: not known) that a picture
/// may fill: as many as leave room for what comes with it when its
/// message is selected (the name, a caption, the actions below), so that
/// all of it can be in view at once.
fn rows_for_picture(view_rows: usize) -> usize {
    const AROUND: usize = 3;
    if view_rows == 0 {
        0
    } else {
        view_rows.saturating_sub(AROUND).max(1)
    }
}

/// The columns and rows a Sixel picture of `whole` (columns, rows) takes
/// where `max_width` columns and `view_rows` rows (0: any) are there: all
/// of it, or both made smaller by the same factor until it fits (its
/// pixels are scaled into them with their shape kept: [`crate::sixel`]).
/// Never less than a cell; nothing where there is no column at all.
fn fitted(whole: (usize, usize), max_width: usize, view_rows: usize) -> Option<(usize, usize)> {
    let (columns, rows) = whole;
    if columns == 0 || rows == 0 || max_width == 0 {
        return None;
    }
    let mut scale = (max_width as f64 / columns as f64).min(1.0);
    if view_rows > 0 {
        scale = scale.min(view_rows as f64 / rows as f64);
    }
    if scale >= 1.0 {
        return Some(whole);
    }
    let smaller = |count: usize| ((count as f64 * scale).floor() as usize).max(1);
    Some((smaller(columns), smaller(rows)))
}

/// Reserve the cells for a picture the terminal draws itself (kitty
/// graphics): each cell holds a placeholder that names the picture (by
/// its colour) and which part of it belongs there.
fn placeholder_lines(preview: &Preview, id: u32, max_width: usize) -> Vec<Line<'static>> {
    let columns = preview
        .png_columns
        .min(max_width)
        .min(crate::kitty::MAX_CELLS);
    let (r, g, b) = crate::kitty::id_color(id);
    let style = Style::new().fg(Color::Rgb(r, g, b));
    (0..preview.png_rows.min(crate::kitty::MAX_CELLS))
        .map(|row| {
            let mut spans = vec![Span::raw("  ")];
            spans.extend(
                (0..columns)
                    .map(|column| Span::styled(crate::kitty::placeholder(row, column), style)),
            );
            Line::from(spans)
        })
        .collect()
}

/// Draw a picture with half-block characters: each cell shows the upper
/// pixel as foreground and the lower one as background of `▀`.
fn block_lines(preview: &Preview, max_width: usize) -> Vec<Line<'static>> {
    let width = preview.width.min(max_width);
    let visible = |pixel: [u8; 4]| pixel[3] >= 128;
    let color = |pixel: [u8; 4]| Color::Rgb(pixel[0], pixel[1], pixel[2]);
    (0..preview.rows())
        .map(|row| {
            let mut spans = vec![Span::raw("  ")];
            for x in 0..width {
                let top = preview.pixel(x, row * 2);
                let bottom = preview.pixel(x, row * 2 + 1);
                spans.push(match (visible(top), visible(bottom)) {
                    (true, true) => {
                        Span::styled("▀", Style::new().fg(color(top)).bg(color(bottom)))
                    }
                    (true, false) => Span::styled("▀", Style::new().fg(color(top))),
                    (false, true) => Span::styled("▄", Style::new().fg(color(bottom))),
                    (false, false) => Span::raw(" "),
                });
            }
            Line::from(spans)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use ratatui::layout::Rect;

    use super::*;

    fn preview() -> Preview {
        Preview {
            width: 2,
            height: 2,
            pixels: vec![[1, 2, 3, 255]; 4],
            png: b"png".to_vec(),
            png_columns: 6,
            png_rows: 2,
        }
    }

    fn pictures(graphics: Graphics) -> Pictures {
        Pictures {
            graphics,
            ..Pictures::default()
        }
    }

    fn text(drawn: Option<Drawn>) -> Vec<String> {
        match drawn {
            Some(Drawn::Lines(lines)) => lines.iter().map(ToString::to_string).collect(),
            _ => panic!("lines"),
        }
    }

    #[test]
    fn half_blocks_need_nothing_of_the_terminal() {
        let mut pictures = pictures(Graphics::Blocks);
        assert_eq!(pictures.add("$a".into(), preview()), None);
        assert_eq!(pictures.size("$a"), Some((1, 2)));
        assert_eq!(text(pictures.drawn("$a", 40)), ["  ▀▀"]);
        // No wider than there is room.
        assert_eq!(text(pictures.drawn("$a", 1)), ["  ▀"]);
        assert!(pictures.drawn("$other", 40).is_none());
        assert!(pictures.clear().is_empty());
        assert!(pictures.drawn("$a", 40).is_none());
        assert_eq!(pictures.leave(), None);
    }

    #[test]
    fn pictures_switched_off_are_not_kept() {
        let mut pictures = pictures(Graphics::Off);
        assert_eq!(pictures.add("$a".into(), preview()), None);
        assert!(pictures.drawn("$a", 40).is_none());
        assert_eq!(pictures.ensure_logo(), None);
    }

    #[test]
    fn kitty_gets_each_picture_once_and_is_told_to_let_go() {
        let mut pictures = pictures(Graphics::Kitty);
        let first = pictures.add("$a".into(), preview()).expect("sent");
        assert!(first.contains("i=1,c=6,r=2"), "{first:?}");
        let second = pictures.add("$b".into(), preview()).expect("sent");
        assert!(second.contains("i=2,"), "{second:?}");
        assert_eq!(pictures.size("$a"), Some((2, 6)));
        // Placeholder cells: two rows of six.
        let rows = text(pictures.drawn("$a", 40));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].matches('\u{10EEEE}').count(), 6);

        // The logo stays through a change of room.
        let logo = pictures.ensure_logo();
        assert!(logo.is_some_and(|sequence| sequence.contains("i=3,")));
        assert_eq!(pictures.ensure_logo(), None);
        let mut gone = pictures.clear();
        gone.sort();
        assert_eq!(gone, [crate::kitty::delete(1), crate::kitty::delete(2)]);
        assert!(pictures.drawn("$a", 40).is_none());
        assert!(pictures.drawn(crate::logo::KEY, 200).is_some());
        assert_eq!(pictures.ensure_logo(), None);
        assert_eq!(pictures.leave(), Some(crate::kitty::delete_all()));

        // Another way of drawing: the logo is made anew, the old one goes.
        pictures.graphics = Graphics::Blocks;
        assert_eq!(pictures.ensure_logo(), Some(crate::kitty::delete(3)));
    }

    #[test]
    fn a_sixel_picture_is_made_again_for_another_cell_size() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(60, 40, image::Rgba([200, 30, 30, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let mut pictures = pictures(Graphics::Sixel);
        pictures.add("$a".into(), Preview { png, ..preview() });
        let before = pictures.sixel["$a"].clone();
        pictures.painted = vec![Placement {
            key: "$a".into(),
            x: 0,
            y: 0,
            columns: 6,
            rows: 2,
            selected: false,
        }];
        // Zoomed out: smaller cells, a smaller picture in the same cells.
        pictures.set_cell_px((8, 16));
        assert_ne!(pictures.sixel["$a"], before);
        assert!(pictures.painted.is_empty(), "painted again");
        pictures.clear();
        assert!(pictures.sixel_made_of.is_empty());
    }

    #[test]
    fn a_picture_with_no_room_for_all_of_it_is_made_smaller_with_its_shape() {
        // Room enough: all of it.
        assert_eq!(fitted((60, 18), 80, 30), Some((60, 18)));
        assert_eq!(fitted((60, 18), 60, 0), Some((60, 18)));
        // Half the width: half of each.
        assert_eq!(fitted((60, 18), 30, 30), Some((30, 9)));
        // Too tall for the rows in view.
        assert_eq!(fitted((20, 18), 80, 9), Some((10, 9)));
        // Both: whichever leaves less.
        assert_eq!(fitted((60, 18), 45, 6), Some((20, 6)));
        // Never less than a cell, nothing without a column.
        assert_eq!(fitted((60, 2), 20, 30), Some((20, 1)));
        assert_eq!(fitted((60, 18), 0, 30), None);
    }

    #[test]
    fn a_sixel_picture_is_painted_smaller_where_all_of_it_has_no_room() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(60, 40, image::Rgba([200, 30, 30, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let mut pictures = pictures(Graphics::Sixel);
        pictures.view_rows = 30;
        // Too tall for the rows in view, with its name and actions.
        pictures.add(
            "$tall".into(),
            Preview {
                png: png.clone(),
                png_columns: 30,
                png_rows: 30,
                ..preview()
            },
        );
        assert!(matches!(
            pictures.drawn("$tall", 80),
            Some(Drawn::Painted {
                rows: 27,
                columns: 27
            })
        ));
        assert_eq!(rows_for_picture(2), 1);
        assert_eq!(rows_for_picture(0), 0);
        let preview = Preview {
            png,
            png_columns: 30,
            png_rows: 10,
            ..preview()
        };
        pictures.add("$a".into(), preview);
        assert!(matches!(
            pictures.drawn("$a", 15),
            Some(Drawn::Painted {
                rows: 5,
                columns: 15
            })
        ));
        let placement = |columns: u16, rows: u16| Placement {
            x: 2,
            y: 1,
            columns,
            rows,
            key: "$a".into(),
            selected: false,
        };
        let whole = pictures.paint(vec![placement(30, 10)]);
        assert!(whole.contains(&pictures.sixel["$a"]));
        // Painted at its smaller size: a copy made for it, once.
        let smaller = pictures.paint(vec![placement(15, 5)]);
        assert_ne!(smaller, whole);
        assert!(smaller.contains("\"1;1;150;100"), "{smaller:?}");
        assert_eq!(pictures.paint(vec![placement(15, 5)]), smaller);
        assert_eq!(pictures.sixel_fitted.len(), 1);
        // Another cell size: made again when it is painted next.
        pictures.set_cell_px((8, 16));
        assert!(pictures.sixel_fitted.is_empty());
        pictures.paint(vec![placement(15, 5)]);
        assert_eq!(pictures.sixel_fitted["$a"].0, (15, 5));
        pictures.clear();
        assert!(pictures.sixel_fitted.is_empty());
    }

    #[test]
    fn sixel_pictures_are_painted_where_nothing_covers_them() {
        let mut pictures = pictures(Graphics::Sixel);
        // A picture that is a Sixel sequence already.
        pictures.previews.insert("$a".into(), preview());
        pictures.sixel.insert("$a".into(), "SIXEL".into());
        assert!(matches!(
            pictures.drawn("$a", 6),
            Some(Drawn::Painted {
                rows: 2,
                columns: 6
            })
        ));
        // Too wide for the room there is, and without its original to
        // make a smaller one of (as the logo): half blocks instead.
        assert!(matches!(pictures.drawn("$a", 5), Some(Drawn::Lines(_))));

        let placement = |x: u16, key: &str| Placement {
            x,
            y: 1,
            columns: 6,
            rows: 2,
            key: key.into(),
            selected: false,
        };
        let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 5));
        pictures.start_frame();
        pictures.place(placement(2, "$a"));
        pictures.place(placement(20, "$a"));
        // Something (a popup) is drawn into the second one's cells.
        buffer.set_string(22, 2, "x", Style::new());
        let visible = pictures.visible(&buffer);
        assert_eq!(visible, [placement(2, "$a")]);

        assert!(pictures.stale(&visible));
        assert_eq!(pictures.paint(visible.clone()), "\x1b7\x1b[2;3HSIXEL\x1b8");
        assert!(!pictures.stale(&visible), "painted: nothing to do");
        // It scrolled out of view: the screen is to be wiped.
        pictures.start_frame();
        assert!(pictures.stale(&pictures.visible(&buffer)));

        // Without Sixel nothing is ever painted over the text.
        pictures.graphics = Graphics::Blocks;
        assert!(!pictures.stale(&[placement(2, "$a")]));
    }
}

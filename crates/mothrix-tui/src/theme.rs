// SPDX-License-Identifier: MPL-2.0

//! The colour themes (`mothrix_core::theme`) in the terminal's colours. The
//! background is never painted, so mothrix blends into whatever the
//! terminal (and its transparency/blur) already shows. Which theme is
//! shown, and what the config keeps of it, is core's
//! (`mothrix_core::theme_choice`); the terminal draws in its colours.

use mothrix_core::theme::{BUILT_IN, Palette, Rgb, SENDER_COLORS, sender_slot};
use ratatui::style::Color;

/// The colours of a theme; its name is the palette's
/// (`ThemeChoice::shown`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub fg: Color,
    pub dim: Color,
    pub accent: Color,
    pub border: Color,
    pub selection_bg: Color,
    pub selection_fg: Color,
    pub unread: Color,
    pub mention: Color,
    pub error: Color,
    pub success: Color,
    /// Colours handed out to message senders, by hash of their user id.
    pub senders: [Color; SENDER_COLORS],
}

const fn color(rgb: Rgb) -> Color {
    Color::Rgb(rgb.0, rgb.1, rgb.2)
}

/// A palette in the terminal's colours.
const fn from_palette(palette: &Palette) -> Theme {
    let mut senders = [Color::Reset; SENDER_COLORS];
    let mut index = 0;
    while index < SENDER_COLORS {
        senders[index] = color(palette.senders[index]);
        index += 1;
    }
    Theme {
        fg: color(palette.fg),
        dim: color(palette.dim),
        accent: color(palette.accent),
        border: color(palette.border),
        selection_bg: color(palette.selection_bg),
        selection_fg: color(palette.selection_fg),
        unread: color(palette.unread),
        mention: color(palette.mention),
        error: color(palette.error),
        success: color(palette.success),
        senders,
    }
}

/// The built-in themes, in the order of `mothrix_core::theme::BUILT_IN`.
pub const THEMES: &[Theme] = &{
    let mut themes = [from_palette(&BUILT_IN[0]); BUILT_IN.len()];
    let mut index = 1;
    while index < BUILT_IN.len() {
        themes[index] = from_palette(&BUILT_IN[index]);
        index += 1;
    }
    themes
};

impl From<&Palette> for Theme {
    fn from(palette: &Palette) -> Self {
        from_palette(palette)
    }
}

impl Theme {
    pub fn sender_color(&self, user_id: &str) -> Color {
        self.senders[sender_slot(user_id)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_terminal_has_the_core_themes_in_its_colours() {
        assert_eq!(THEMES.len(), BUILT_IN.len());
        for (theme, palette) in THEMES.iter().zip(BUILT_IN) {
            assert_eq!(theme.accent, color(palette.accent));
            assert_eq!(theme.senders[5], color(palette.senders[5]));
        }
        assert_eq!(THEMES[0].fg, Color::Rgb(0xef, 0xdc, 0xb8));
        let own = Palette {
            name: "mine".to_owned().into(),
            ..BUILT_IN[2].clone()
        };
        assert_eq!(Theme::from(&own), THEMES[2]);
    }
}

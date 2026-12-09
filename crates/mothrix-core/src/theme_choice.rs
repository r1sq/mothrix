// SPDX-License-Identifier: MPL-2.0

//! Which theme is shown, and what the config keeps of it: one rule for
//! both front ends. The user chooses a theme by its name, or none: then
//! the first one another program keeps is shown (Omarchy's, the themes
//! folder's first, [`crate::theme_files`]), and without those the
//! built-in default. A name chosen stays chosen while its theme is not
//! there (Omarchy not running yet, a file being written): it is shown
//! when it comes, and its colours stay when it goes. What is saved is
//! the name chosen, and nothing when none is, so that a config never
//! names the default only because it was shown.

use crate::config::Config;
use crate::theme::{self, BUILT_IN, Palette};

/// The themes to choose from and the one chosen; what is shown follows
/// from them.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeChoice {
    /// The name chosen, as the config or the theme spells it; none: the
    /// default ([`ThemeChoice::shown`]).
    chosen: Option<String>,
    /// The user's own themes (`[[themes]]`), as [`theme::own`] read them.
    own: Vec<Palette>,
    /// The themes other programs keep, as they were last read.
    followed: Vec<Palette>,
    shown: Palette,
}

impl Default for ThemeChoice {
    /// None chosen, no own themes, none followed: the built-in default.
    fn default() -> Self {
        Self::new("", Vec::new())
    }
}

impl ThemeChoice {
    /// The config's choice (`theme`, empty for none) among the built-in
    /// themes and its own, and what could not be read of those.
    pub fn of(config: &Config) -> (Self, Vec<String>) {
        let (own, problems) = theme::own(&config.themes);
        (Self::new(&config.theme, own), problems)
    }

    /// `chosen` (empty: none) among the built-in themes and `own`.
    pub fn new(chosen: &str, own: Vec<Palette>) -> Self {
        let chosen = chosen.trim();
        let mut choice = Self {
            chosen: (!chosen.is_empty()).then(|| chosen.to_owned()),
            own,
            followed: Vec::new(),
            shown: theme::default_palette(),
        };
        if let Some(wanted) = choice.wanted() {
            choice.shown = wanted.clone();
        }
        choice
    }

    /// Every theme to choose from, each name once: the followed ones,
    /// the built-in ones, then the user's own. A followed theme wins over
    /// an own one of its name (it is the one that changes, which the user
    /// asked another program for); none takes a built-in one's name
    /// (refused when read, [`crate::theme_files::all`], [`theme::own`],
    /// and passed over here).
    pub fn all(&self) -> Vec<&Palette> {
        let followed = self
            .followed
            .iter()
            .filter(|theme| theme::find(BUILT_IN, &theme.name).is_none());
        let mut themes: Vec<&Palette> = Vec::new();
        for theme in followed.chain(BUILT_IN).chain(&self.own) {
            if !themes.iter().any(|known| same(&known.name, &theme.name)) {
                themes.push(theme);
            }
        }
        themes
    }

    /// The names of [`ThemeChoice::all`], in its order.
    pub fn names(&self) -> Vec<&str> {
        self.all().into_iter().map(|theme| &*theme.name).collect()
    }

    /// The theme shown.
    pub fn shown(&self) -> &Palette {
        &self.shown
    }

    /// The name chosen; none when the default is shown for want of one.
    pub fn chosen(&self) -> Option<&str> {
        self.chosen.as_deref()
    }

    /// What the config file keeps (`theme = "…"`): the name chosen, even
    /// while its theme is not there; empty when none is.
    pub fn saved(&self) -> &str {
        self.chosen().unwrap_or("")
    }

    /// Choose the theme of that name (whatever the case, spaces around
    /// it); false, and nothing changes, when there is none.
    pub fn choose(&mut self, name: &str) -> bool {
        let Some(found) = self.find(name).cloned() else {
            return false;
        };
        self.chosen = Some(found.name.to_string());
        self.shown = found;
        true
    }

    /// Choose the theme after the one shown (before it: not `forward`),
    /// going round at the ends.
    pub fn step(&mut self, forward: bool) {
        let names: Vec<String> = self.names().into_iter().map(str::to_owned).collect();
        let count = names.len();
        let next = match names.iter().position(|name| same(name, &self.shown.name)) {
            Some(at) if forward => (at + 1) % count,
            Some(at) => (at + count - 1) % count,
            // The one shown is gone (its colours stayed): from the start.
            None if forward => 0,
            None => count - 1,
        };
        self.choose(&names[next]);
    }

    /// The themes other programs keep, as they are now
    /// ([`crate::theme_files::all`]). True when the theme shown changes
    /// with them (its colours, or another one now that none is chosen):
    /// the front end draws again.
    pub fn follow(&mut self, followed: Vec<Palette>) -> bool {
        self.followed = followed;
        match self.wanted() {
            Some(wanted) if *wanted != self.shown => {
                self.shown = wanted.clone();
                true
            }
            _ => false,
        }
    }

    /// The theme of that name, as [`ThemeChoice::all`] offers it.
    fn find(&self, name: &str) -> Option<&Palette> {
        self.all()
            .into_iter()
            .find(|theme| same(&theme.name, name.trim()))
    }

    /// What should be shown: the theme chosen (none while it is not
    /// there), or for want of a choice the first of all: the first
    /// followed one, else the built-in default.
    fn wanted(&self) -> Option<&Palette> {
        match &self.chosen {
            Some(name) => self.find(name),
            None => self.all().first().copied(),
        }
    }
}

fn same(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Rgb;

    fn themed(name: &str, accent: u8) -> Palette {
        Palette {
            name: name.to_owned().into(),
            accent: Rgb(accent, 0, 0),
            ..theme::default_palette()
        }
    }

    fn omarchy(accent: u8) -> Palette {
        themed("omarchy", accent)
    }

    #[test]
    fn nothing_chosen_shows_the_default_and_saves_nothing() {
        let choice = ThemeChoice::default();
        assert_eq!(*choice.shown(), theme::default_palette());
        assert_eq!(choice.chosen(), None);
        assert_eq!(choice.saved(), "");
        assert_eq!(ThemeChoice::new("  ", Vec::new()), choice);
    }

    #[test]
    fn nothing_chosen_and_omarchy_present_shows_omarchy_and_saves_nothing() {
        let mut choice = ThemeChoice::default();
        assert!(choice.follow(vec![omarchy(1), themed("noctalia", 2)]));
        assert_eq!(*choice.shown(), omarchy(1));
        assert_eq!(choice.saved(), "");
        // Omarchy sets another theme: its colours follow.
        assert!(choice.follow(vec![omarchy(2)]));
        assert_eq!(choice.shown().accent, Rgb(2, 0, 0));
        assert!(!choice.follow(vec![omarchy(2)]));
        // Omarchy gone: the default again, and still nothing to save.
        assert!(choice.follow(Vec::new()));
        assert_eq!(*choice.shown(), theme::default_palette());
        assert_eq!(choice.saved(), "");
    }

    #[test]
    fn a_chosen_theme_that_is_not_there_yet_stays_chosen() {
        let mut choice = ThemeChoice::new("Omarchy", Vec::new());
        assert_eq!(*choice.shown(), theme::default_palette());
        assert_eq!(choice.saved(), "Omarchy");
        // Another program's theme comes first: still not the one chosen.
        assert!(!choice.follow(vec![themed("noctalia", 3)]));
        assert_eq!(*choice.shown(), theme::default_palette());
        assert!(choice.follow(vec![themed("noctalia", 3), omarchy(1)]));
        assert_eq!(*choice.shown(), omarchy(1));
        // Gone, or not readable: its colours stay, and so does the choice.
        assert!(!choice.follow(Vec::new()));
        assert_eq!(*choice.shown(), omarchy(1));
        assert_eq!(choice.saved(), "Omarchy");
    }

    #[test]
    fn a_followed_theme_wins_over_an_own_one_of_its_name() {
        let own = vec![themed("Noctalia", 9), themed("mine", 8)];
        let mut choice = ThemeChoice::new("noctalia", own);
        assert_eq!(choice.shown().accent, Rgb(9, 0, 0));
        assert!(choice.follow(vec![themed("noctalia", 3)]));
        assert_eq!(choice.shown().accent, Rgb(3, 0, 0));
        let names = choice.names();
        assert_eq!(names.first(), Some(&"noctalia"));
        assert_eq!(names.last(), Some(&"mine"));
        assert_eq!(
            names.iter().filter(|name| same(name, "noctalia")).count(),
            1
        );
        // The followed one goes: the own one of that name is there again.
        assert!(choice.follow(Vec::new()));
        assert_eq!(choice.shown().accent, Rgb(9, 0, 0));
    }

    #[test]
    fn themes_are_followed_then_built_in_then_own() {
        let mut choice = ThemeChoice::new("", vec![themed("mine", 8)]);
        choice.follow(vec![omarchy(1)]);
        let mut names = vec!["omarchy"];
        names.extend(BUILT_IN.iter().map(|theme| &*theme.name));
        names.push("mine");
        assert_eq!(choice.names(), names);
    }

    #[test]
    fn choosing_takes_the_name_as_the_theme_spells_it() {
        let mut choice = ThemeChoice::default();
        assert!(choice.choose(" NORD "));
        assert_eq!(choice.shown().name, "nord");
        assert_eq!(choice.saved(), "nord");
        assert!(!choice.choose("nonesuch"));
        assert_eq!(choice.saved(), "nord");
    }

    #[test]
    fn stepping_goes_round_in_the_order_of_all() {
        let mut choice = ThemeChoice::new("", vec![themed("mine", 8)]);
        choice.follow(vec![omarchy(1)]);
        // Nothing chosen, Omarchy's shown: the next is the first built-in.
        choice.step(true);
        assert_eq!(choice.saved(), BUILT_IN[0].name);
        choice.step(false);
        choice.step(false);
        assert_eq!(choice.saved(), "mine");
        choice.step(true);
        assert_eq!(choice.saved(), "omarchy");
        // The one shown is gone: from the start, or the end going back.
        choice.follow(Vec::new());
        assert_eq!(choice.shown().name, "omarchy");
        choice.step(true);
        assert_eq!(choice.saved(), BUILT_IN[0].name);
        let mut choice = ThemeChoice::new("omarchy", Vec::new());
        choice.follow(vec![omarchy(1)]);
        choice.follow(Vec::new());
        choice.step(false);
        assert_eq!(choice.saved(), BUILT_IN[BUILT_IN.len() - 1].name);
    }

    #[test]
    fn the_config_names_the_choice_and_its_own_themes() {
        let config: Config = toml::from_str(
            r##"
            theme = "MINE"
            [[themes]]
            name = "mine"
            background = "#ffffff"
            [[themes]]
            name = "bad"
            accent = "orange"
            "##,
        )
        .unwrap();
        let (choice, problems) = ThemeChoice::of(&config);
        assert_eq!(choice.shown().name, "mine");
        assert_eq!(choice.shown().background, Rgb(255, 255, 255));
        assert_eq!(choice.saved(), "MINE");
        assert_eq!(
            problems,
            ["theme 'bad': accent = 'orange' is not a colour (#rrggbb)"]
        );
        assert_eq!(
            ThemeChoice::of(&Config::default()).0,
            ThemeChoice::default()
        );
    }
}

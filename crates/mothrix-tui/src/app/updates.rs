// SPDX-License-Identifier: MPL-2.0

//! Updates of mothrix itself, as the app shows them. Core's watcher
//! (`update::watch`, run by the main loop) decides when to look, what is
//! known and told once, and installs one release at a time; the app asks
//! it for `/update` ([`Effect::Update`]), words what it tells
//! ([`App::update_told`]) and shows what is known in the settings row.

use super::*;
use crate::update::{
    Available, Build,
    watch::{Cannot, Known, News},
};

impl App {
    /// What the watcher tells: what is known now, and what to say.
    pub fn update_told(&mut self, known: Known, news: Option<News>) {
        self.updates = known;
        if let Some(said) = news.and_then(|news| self.update_news(news)) {
            self.notice = Some(said);
        }
    }

    /// The watcher's news in words, for the status bar.
    fn update_news(&self, news: News) -> Option<String> {
        Some(match news {
            News::Out(available) => self.release_out(&available),
            News::Looking => "Looking for a new release…".to_owned(),
            News::Newest => format!("mothrix {} is the newest release.", crate::VERSION),
            News::NotLooked(error) => format!("Could not look for a new release: {error}"),
            News::Cannot(Cannot::NotRelease) => format!(
                "This build is not a release ({}): it does not update itself.",
                crate::VERSION
            ),
            News::Cannot(Cannot::NoKey) => {
                "This build has no release key: it cannot look for updates.".to_owned()
            }
            News::Step(version, step) => step.say(&version),
            // The main loop takes it and starts the new program.
            News::Installed(version, _) => format!("mothrix {version} is installed."),
            News::Failed(error) => format!("Could not update: {error}"),
        })
    }

    /// What to tell about a newer release.
    fn release_out(&self, available: &Available) -> String {
        let version = &available.version;
        match (self.updates.build, &available.file) {
            (Build::Packaged, _) => format!("mothrix {version} is out: update your package."),
            (_, Some(_)) => format!("mothrix {version} is out: /update installs it."),
            (_, None) => format!("mothrix {version} is out: {}", available.page),
        }
    }

    /// `/update`: the watcher installs the newer release, looks for one
    /// first, or says why not.
    pub(super) fn update_command(&mut self) {
        self.effects.push(Effect::Update);
    }

    /// The updates' row: whether it looks (`looks`, core's words), and
    /// what this build and the watcher know.
    pub(super) fn updates_setting(&self, looks: &str) -> String {
        let extra = match (&self.updates.available, self.updates.build) {
            (_, Build::Development) => " (not a release build)".to_owned(),
            _ if !self.updates.has_key => " (no release key in this build)".to_owned(),
            (Some(available), _) => format!(" · {} is out", available.version),
            (None, Build::Packaged) => " (tells only: a package)".to_owned(),
            (None, Build::Release) => String::new(),
        };
        format!("{looks}{extra}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::Step;

    fn release(file: bool) -> Available {
        Available {
            version: "9.0.0".into(),
            page: "https://github.com/r1sq/mothrix/releases/tag/v9.0.0".into(),
            file: file.then(|| ("f".into(), "https://x/f".into(), "00".into())),
        }
    }

    fn app(build: Build) -> App {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.updates = Known::new(build, true);
        app
    }

    fn known(build: Build, available: Option<Available>) -> Known {
        Known {
            available,
            ..Known::new(build, true)
        }
    }

    #[test]
    fn the_watchers_news_is_said_and_update_asks_it() {
        let mut app = app(Build::Release);
        app.update_told(
            known(Build::Release, Some(release(true))),
            Some(News::Out(release(true))),
        );
        assert_eq!(
            app.notice.take().as_deref(),
            Some("mothrix 9.0.0 is out: /update installs it.")
        );
        assert!(app.updates_setting("check daily").contains("9.0.0 is out"));
        // What is known changed without a word: nothing said.
        app.update_told(known(Build::Release, None), None);
        assert_eq!(app.notice, None);
        assert_eq!(
            app.setting_value(crate::app::Setting::Pref("updates")),
            "check daily"
        );

        app.update_command();
        assert!(
            app.take_effects()
                .iter()
                .any(|effect| matches!(effect, Effect::Update))
        );
        app.update_told(
            known(Build::Release, Some(release(true))),
            Some(News::Step(
                "9.0.0".into(),
                Step::Downloading {
                    done: 40_500_000,
                    total: Some(112_000_000),
                },
            )),
        );
        assert_eq!(
            app.notice.take().as_deref(),
            Some("Downloading mothrix 9.0.0… 40 MB of 112 MB")
        );
        app.update_told(
            known(Build::Release, Some(release(true))),
            Some(News::Failed("disk full".into())),
        );
        assert_eq!(app.notice.as_deref(), Some("Could not update: disk full"));
    }

    #[test]
    fn packaged_builds_only_tell_and_others_say_why_not() {
        let mut app = app(Build::Packaged);
        app.update_told(
            known(Build::Packaged, Some(release(true))),
            Some(News::Out(release(true))),
        );
        assert_eq!(
            app.notice.take().as_deref(),
            Some("mothrix 9.0.0 is out: update your package.")
        );
        let mut app = self::app(Build::Release);
        app.update_told(known(Build::Release, None), Some(News::Newest));
        assert!(app.notice.take().unwrap().contains("is the newest release"));
        app.update_told(
            known(Build::Development, None),
            Some(News::Cannot(Cannot::NotRelease)),
        );
        assert!(app.notice.take().unwrap().contains("not a release"));
        assert!(
            app.updates_setting("check daily")
                .contains("not a release build")
        );

        let mut app = self::app(Build::Release);
        app.state.prefs.updates = false;
        assert!(
            app.setting_value(crate::app::Setting::Pref("updates"))
                .starts_with("off")
        );
    }
}

// SPDX-License-Identifier: MPL-2.0
//
// The GUI's updates, as the terminal client's: core's watcher
// (mothrix_core::update::watch) looks for a newer release at the start and
// once a day by the clock on the wall (unless the settings' `updates` is
// off), tells once, and installs when the screens ask (`update`), one
// install at a time, looked for once more first: the file of this system,
// checked against the signed release.json, tried once (`mothrix-gui
// --version`) and put in place of the program that was started. The engine
// words what the watcher tells as lines for the screens (`{"type":
// "release", …}`, with what to say now in `say`); the new one runs from
// the next start.

use std::path::PathBuf;
use std::time::SystemTime;

use mothrix_core::config::Config;
use mothrix_core::update::{
    self, Build, Program,
    watch::{self, Cannot, Known, News, Told},
};
use serde::Serialize;
use tokio::sync::mpsc;

use crate::lines;

/// What the screens are told of a release.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Release {
    /// The newest release, newer than this one.
    pub version: String,
    /// Its page on GitHub.
    pub page: String,
    /// Whether this build may install it (a release build, with a file
    /// for this system).
    pub installable: bool,
    /// What installing is doing now, in words; none while it is not.
    pub step: Option<String>,
    /// Why the last try failed.
    pub error: Option<String>,
    /// Installed: it runs from the next start.
    pub installed: bool,
    /// What to tell now (in the status line), if anything: the screens
    /// say it as it is.
    pub say: Option<String>,
}

impl Release {
    /// As the line the screens read.
    pub fn json(&self) -> String {
        let mut value = serde_json::to_value(self).unwrap_or_default();
        value["type"] = "release".into();
        value.to_string()
    }
}

/// What this build may do: only a release from GitHub looks and installs.
pub fn build() -> Build {
    Build::of(
        &mothrix_ffi::mothrix_version(),
        env!("CARGO_PKG_VERSION"),
        false,
    )
}

/// The program that was started, which a new release replaces: the
/// launcher says (`MOTHRIX_GUI_EXE`), as the engine may be its copy.
fn program() -> anyhow::Result<PathBuf> {
    std::env::var_os("MOTHRIX_GUI_EXE")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::current_exe().ok())
        .ok_or_else(|| anyhow::anyhow!("where mothrix-gui is cannot be found"))
}

fn config_file() -> Option<PathBuf> {
    mothrix_core::folders::config().map(|dir| dir.join("config.toml"))
}

/// Whether the settings let it look (`updates`, on unless turned off).
fn wanted() -> bool {
    config_file()
        .and_then(|file| Config::read(&file).ok())
        .is_none_or(|config| config.prefs.updates)
}

fn fetch() -> update::Http {
    update::Http {
        client: config_file()
            .map(|file| Config::http_client_at(&file))
            .unwrap_or_default(),
        agent: format!("mothrix-gui/{}", env!("CARGO_PKG_VERSION")),
    }
}

/// Start the watcher; `tell` gets each line for the screens. What is
/// sent on the channel returned asks it to install (the screens'
/// `update`). A build that is not a release, or has no release key,
/// never looks, and says so when asked.
pub fn start(tell: impl Fn(String) + Send + Sync + 'static) -> mpsc::UnboundedSender<()> {
    let (ask, asked) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        let key = update::public_key();
        runtime.block_on(watch::run(
            watch::Watch::new(build(), key.is_some(), SystemTime::now()),
            watch::Wall,
            watch::GitHub {
                program: Program::Gui,
                current: env!("CARGO_PKG_VERSION").to_owned(),
                repository: env!("CARGO_PKG_REPOSITORY").to_owned(),
                key,
                fetch,
                exe: program,
            },
            wanted,
            asked,
            move |told| {
                if let Some(line) = line(told) {
                    tell(line);
                }
                true
            },
        ));
    });
    ask
}

/// What the watcher told, as a line for the screens: the release row
/// with what to say, or only what to say while no release is known.
fn line(told: Told) -> Option<String> {
    let say = told.news.and_then(|news| said(news, &told.known));
    let Some(available) = &told.known.available else {
        return say.map(|text| lines::Output::Notice { text }.json());
    };
    let known = &told.known;
    Some(
        Release {
            version: available.version.clone(),
            page: available.page.clone(),
            installable: known.installable(),
            step: known
                .installing
                .as_ref()
                .map(|(version, step)| step.say(version)),
            error: known.failed.clone(),
            installed: known.installed.is_some(),
            say,
        }
        .json(),
    )
}

/// The watcher's news in words; steps are shown in the row, not said.
fn said(news: News, known: &Known) -> Option<String> {
    let version = env!("CARGO_PKG_VERSION");
    match news {
        News::Out(available) if known.installable() => Some(format!(
            "mothrix-gui {} is out: Settings, Update.",
            available.version
        )),
        News::Out(available) => Some(format!(
            "mothrix-gui {} is out: {}",
            available.version, available.page
        )),
        News::Looking => Some("Looking for a new release…".to_owned()),
        News::Newest => Some(format!("mothrix-gui {version} is the newest release.")),
        News::NotLooked(error) => Some(format!("Could not look for a new release: {error}")),
        News::Cannot(Cannot::NotRelease) => Some(format!(
            "This build is not a release ({}): it does not update itself.",
            mothrix_ffi::mothrix_version()
        )),
        News::Cannot(Cannot::NoKey) => {
            Some("This build has no release key: it cannot look for updates.".to_owned())
        }
        News::Step(..) => None,
        News::Installed(version, _) => Some(format!(
            "mothrix-gui {version} is installed: it runs from the next start."
        )),
        News::Failed(error) => Some(format!("Not updated: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mothrix_core::update::{Available, Step};

    fn release(file: bool) -> Available {
        Available {
            version: "0.12.0".into(),
            page: "https://github.com/r1sq/mothrix/releases/tag/v0.12.0".into(),
            file: file.then(|| ("f".into(), "https://x/f".into(), "00".into())),
        }
    }

    fn value(line: Option<String>) -> serde_json::Value {
        serde_json::from_str(&line.unwrap()).unwrap()
    }

    #[test]
    fn the_screens_line_says_what_installing_does() {
        let known = Known {
            available: Some(release(true)),
            installing: Some(("0.12.0".into(), Step::Looking)),
            ..Known::new(Build::Release, true)
        };
        let value = value(line(Told {
            known,
            news: Some(News::Step("0.12.0".into(), Step::Looking)),
        }));
        assert_eq!(value["type"], "release");
        assert_eq!(value["version"], "0.12.0");
        assert_eq!(value["installable"], true);
        assert_eq!(value["step"], "Looking for the newest release…");
        assert_eq!(value["installed"], false);
        assert!(value["error"].is_null());
        // A step is shown in the row, not said.
        assert!(value["say"].is_null());
    }

    #[test]
    fn what_the_watcher_tells_is_said_once_as_it_tells_it() {
        let known = Known {
            available: Some(release(true)),
            ..Known::new(Build::Release, true)
        };
        let out = value(line(Told {
            known: known.clone(),
            news: Some(News::Out(release(true))),
        }));
        assert_eq!(out["say"], "mothrix-gui 0.12.0 is out: Settings, Update.");
        // Known again without news (the daily look): nothing said.
        assert!(
            value(line(Told {
                known: known.clone(),
                news: None
            }))["say"]
                .is_null()
        );
        let failed = Known {
            failed: Some("disk full".into()),
            ..known
        };
        let value = value(line(Told {
            known: failed,
            news: Some(News::Failed("disk full".into())),
        }));
        assert_eq!(value["error"], "disk full");
        assert_eq!(value["say"], "Not updated: disk full");
        // Nothing known: a notice, or nothing.
        let none = Known::new(Build::Development, true);
        let notice = line(Told {
            known: none.clone(),
            news: Some(News::Cannot(Cannot::NotRelease)),
        })
        .unwrap();
        assert!(notice.starts_with(r#"{"type":"notice""#), "{notice}");
        assert!(
            line(Told {
                known: none,
                news: None
            })
            .is_none()
        );
    }

    #[test]
    fn a_build_from_a_commit_never_looks() {
        // Tests run from a checkout whose version names a commit or
        // differs from the tag: not a release.
        if mothrix_ffi::mothrix_version() != env!("CARGO_PKG_VERSION") {
            assert_eq!(build(), Build::Development);
        }
    }
}

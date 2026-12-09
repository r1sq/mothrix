// SPDX-License-Identifier: MPL-2.0
//
// The GUI's updates, as the terminal client's (mothrix_core::update): a
// release build looks for a newer release at the start and once a day
// (unless the settings' `updates` is off), tells the screens
// (`{"type": "release", …}`), and installs it when they ask (`update`):
// the file of this system, checked against the signed release.json, tried
// once (`mothrix-gui --version`) and put in place of the program that was
// started. The screens say what it is doing; the new one runs from the
// next start.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use mothrix_core::config::Config;
use mothrix_core::update::{self, Available, Build, Program, Step};
use serde::Serialize;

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
fn program() -> Option<PathBuf> {
    std::env::var_os("MOTHRIX_GUI_EXE")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::current_exe().ok())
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

/// Look now and then, and install when `install` says so; `tell` gets
/// each [`Release`] line. Nothing happens in a build that is not a
/// release, or without a release key.
pub fn start(tell: impl Fn(String) + Send + Sync + 'static) -> mpsc::Sender<()> {
    let (install, asked) = mpsc::channel::<()>();
    if build() != Build::Release {
        return install;
    }
    let Some(key) = update::public_key() else {
        return install;
    };
    std::thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        let current = env!("CARGO_PKG_VERSION");
        let look = |fetch: &update::Http| {
            runtime.block_on(update::check(
                fetch,
                Program::Gui,
                env!("CARGO_PKG_REPOSITORY"),
                current,
                &key,
            ))
        };
        let mut known: Option<Available> = None;
        // A little after the start, then once a day; or when asked.
        let mut wait = Duration::from_secs(20);
        loop {
            let asked = match asked.recv_timeout(wait) {
                Ok(()) => true,
                Err(mpsc::RecvTimeoutError::Timeout) => false,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            };
            wait = Duration::from_secs(24 * 3600);
            if !asked {
                if !wanted() {
                    continue;
                }
                // What fails here is said again only when asked.
                if let Ok(Some(found)) = look(&fetch()) {
                    tell(shown(&found, None, None, false));
                    known = Some(found);
                }
                continue;
            }
            let Some(available) = known.clone() else {
                continue;
            };
            let version = available.version.clone();
            let step = |step: Step| tell(shown(&available, Some(step.say(&version)), None, false));
            step(Step::Looking);
            // Looked for once more: another start may have installed a
            // newer one meanwhile, which an older one must not replace.
            let fetch = fetch();
            let result = match look(&fetch) {
                Ok(Some(newest)) => runtime
                    .block_on(update::download(&fetch, &newest, &|s| step(s)))
                    .and_then(|data| {
                        let exe = program().ok_or_else(|| {
                            anyhow::anyhow!("where mothrix-gui is cannot be found")
                        })?;
                        update::install_tried(&exe, &data, Program::Gui, &newest.version, step)
                    })
                    .map(|_| newest),
                Ok(None) => Err(anyhow::anyhow!("mothrix-gui {version} is no longer out")),
                Err(error) => Err(error),
            };
            match result {
                Ok(newest) => tell(shown(&newest, None, None, true)),
                Err(error) => tell(shown(&available, None, Some(format!("{error:#}")), false)),
            }
        }
    });
    install
}

fn shown(
    available: &Available,
    step: Option<String>,
    error: Option<String>,
    installed: bool,
) -> String {
    Release {
        version: available.version.clone(),
        page: available.page.clone(),
        installable: available.file.is_some(),
        step,
        error,
        installed,
    }
    .json()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screens_line_says_what_installing_does() {
        let line = Release {
            version: "0.12.0".into(),
            page: "https://github.com/r1sq/mothrix/releases/tag/v0.12.0".into(),
            installable: true,
            step: Some("Downloading".into()),
            ..Release::default()
        }
        .json();
        let value: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["type"], "release");
        assert_eq!(value["version"], "0.12.0");
        assert_eq!(value["installable"], true);
        assert_eq!(value["step"], "Downloading");
        assert_eq!(value["installed"], false);
        assert!(value["error"].is_null());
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

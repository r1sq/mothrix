// SPDX-License-Identifier: MPL-2.0

//! The watcher of releases, for both programs that update themselves (the
//! terminal client and the desktop GUI's engine): when to look (a little
//! after the start, then once a day by the clock on the wall, while the
//! `updates` preference wants it and the build may: [`Build`]), what is
//! known (the newest release seen, told once), one install at a time,
//! and a look again right before installing.
//!
//! [`Watch`] is the state and its rules, with the time handed in; [`run`]
//! carries them out with a [`Clock`] and [`Releases`] given in ([`Wall`]
//! and [`GitHub`], or stand-ins in tests), and hands each change to the
//! front end as a [`Told`]: what is known now and what to tell, which the
//! terminal words as its notices and the GUI's engine as its JSON lines.

use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::Arc,
    time::{Duration, SystemTime},
};

use anyhow::{Result, anyhow};
use tokio::sync::mpsc;

use super::{Available, Build, Http, Installed, Program, Step, VerifyingKey};

/// The first look, this long after the start.
pub const START: Duration = Duration::from_secs(10);
/// Then one look a day, by the clock on the wall.
pub const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// How often the clock on the wall is read: a timer stands still while
/// the machine sleeps, so a day of timer can be days on the wall.
pub const POLL: Duration = Duration::from_secs(15 * 60);

/// Why a build does not update itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cannot {
    /// Not a release (its version names a commit).
    NotRelease,
    /// Without the key releases are signed with.
    NoKey,
}

/// What a front end tells the user.
#[derive(Debug)]
pub enum News {
    /// A newer release is out: told the first time a look finds it, and
    /// whenever asked.
    Out(Available),
    /// Asked, and nothing is known yet: looking.
    Looking,
    /// Asked: this program is the newest release.
    Newest,
    /// Asked, and looking failed (a look by itself fails into the log).
    NotLooked(String),
    /// Asked, and this build does not update itself.
    Cannot(Cannot),
    /// Installing this version came this far; told again when asked
    /// meanwhile.
    Step(String, Step),
    /// This version is in place: it runs from the next start (the
    /// terminal starts it at once on Linux).
    Installed(String, Installed),
    /// Installing failed, and why.
    Failed(String),
}

/// What is known about updates, for the rows that show it (the
/// terminal's settings, the GUI's Update).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub build: Build,
    /// Whether this build has the key releases are signed with.
    pub has_key: bool,
    /// The newest release seen, newer than this program.
    pub available: Option<Available>,
    /// Installing now: which version, how far.
    pub installing: Option<(String, Step)>,
    /// Why the last install failed.
    pub failed: Option<String>,
    /// The version installed while running, which runs from the next
    /// start.
    pub installed: Option<String>,
}

impl Known {
    pub fn new(build: Build, has_key: bool) -> Self {
        Self {
            build,
            has_key,
            available: None,
            installing: None,
            failed: None,
            installed: None,
        }
    }

    /// Whether this build looks for releases at all.
    pub fn looks(&self) -> bool {
        self.has_key && self.build != Build::Development
    }

    /// Whether this build installs the release known itself.
    pub fn installable(&self) -> bool {
        self.build == Build::Release
            && self
                .available
                .as_ref()
                .is_some_and(|available| available.file.is_some())
    }
}

/// What the watcher hands the front end: what is known now, and what to
/// tell, if anything.
#[derive(Debug)]
pub struct Told {
    pub known: Known,
    pub news: Option<News>,
}

/// What comes next of an ask or a look.
#[derive(Debug)]
pub enum Next {
    /// Tell this.
    Say(News),
    /// Look, as asked (telling [`News::Looking`] first).
    Look,
    /// Install this release, looked for once more first.
    Install(Available),
}

/// The watcher's state and rules; the time comes from outside.
#[derive(Debug)]
pub struct Watch {
    known: Known,
    /// The version the user was last told about.
    told: Option<String>,
    /// When the next look by itself is due, on the clock on the wall.
    next: SystemTime,
}

impl Watch {
    /// Started `now`: the first look comes [`START`] after it.
    pub fn new(build: Build, has_key: bool, now: SystemTime) -> Self {
        Self {
            known: Known::new(build, has_key),
            told: None,
            next: now + START,
        }
    }

    pub fn known(&self) -> &Known {
        &self.known
    }

    /// Whether to look by itself `now`: when it is time by the clock on
    /// the wall (or that clock was set back by more than a day), never
    /// while installing, and while `wanted` (the preference, asked last)
    /// says so. A look that came due while unwanted happens as soon as it
    /// is wanted again.
    pub fn due(&self, now: SystemTime, wanted: impl FnOnce() -> bool) -> bool {
        let time = match self.next.duration_since(now) {
            Ok(ahead) => ahead.is_zero() || ahead > DAY,
            Err(_) => true,
        };
        self.known.looks() && self.known.installing.is_none() && time && wanted()
    }

    /// How long to wait before asking [`Watch::due`] again: never past
    /// [`POLL`], since the wait is a timer and the day is the wall's.
    pub fn wait(&self, now: SystemTime) -> Duration {
        match self.next.duration_since(now) {
            Ok(ahead) if !ahead.is_zero() => ahead.min(POLL),
            _ => POLL,
        }
    }

    /// What a look `now` found; `asked`: by the user, who then hears what
    /// it found in any case, and gets a release this build installs
    /// installed.
    pub fn looked(
        &mut self,
        now: SystemTime,
        found: Result<Option<Available>>,
        asked: bool,
    ) -> Option<Next> {
        if !asked {
            self.next = now + DAY;
        }
        match found {
            Ok(Some(available)) => {
                let new = self.told.as_ref() != Some(&available.version);
                self.told = Some(available.version.clone());
                self.know(available.clone());
                if asked && self.known.installable() {
                    Some(self.install(available))
                } else {
                    (new || asked).then_some(Next::Say(News::Out(available)))
                }
            }
            Ok(None) => {
                self.known.available = None;
                asked.then_some(Next::Say(News::Newest))
            }
            Err(error) if asked => Some(Next::Say(News::NotLooked(format!("{error:#}")))),
            Err(error) => {
                tracing::warn!("looking for a new release: {error:#}");
                None
            }
        }
    }

    /// The newest release seen; another than the one installed or failed
    /// starts afresh.
    fn know(&mut self, available: Available) {
        let other = |version: &Option<String>| version.as_ref() != Some(&available.version);
        if other(&self.known.installed) {
            self.known.installed = None;
        }
        if self.known.available.as_ref().map(|known| &known.version) != Some(&available.version) {
            self.known.failed = None;
        }
        self.known.available = Some(available);
    }

    /// The user asks to update (`/update`, the GUI's press): install
    /// what is known, look first when nothing is, or say why not.
    pub fn asked(&mut self) -> Next {
        let known = &self.known;
        if known.build == Build::Development {
            return Next::Say(News::Cannot(Cannot::NotRelease));
        }
        if !known.has_key {
            return Next::Say(News::Cannot(Cannot::NoKey));
        }
        // Once: two installs would write and move the same files.
        if let Some((version, step)) = &known.installing {
            return Next::Say(News::Step(version.clone(), *step));
        }
        match known.available.clone() {
            Some(available) if known.installable() => self.install(available),
            Some(available) => Next::Say(News::Out(available)),
            None => Next::Look,
        }
    }

    fn install(&mut self, available: Available) -> Next {
        self.known.installing = Some((available.version.clone(), Step::Looking));
        self.known.failed = None;
        Next::Install(available)
    }

    /// Installing came this far; nothing once it is over.
    pub fn step(&mut self, version: String, step: Step) -> Option<News> {
        let installing = self.known.installing.as_mut()?;
        *installing = (version.clone(), step);
        Some(News::Step(version, step))
    }

    /// What came of installing: the release looked for once more and put
    /// in place, or why not.
    pub fn installed(&mut self, result: Result<(Available, Installed)>) -> News {
        self.known.installing = None;
        match result {
            Ok((newest, installed)) => {
                let version = newest.version.clone();
                self.told = Some(version.clone());
                self.know(newest);
                self.known.installed = Some(version.clone());
                News::Installed(version, installed)
            }
            Err(error) => {
                let error = format!("{error:#}");
                self.known.failed = Some(error.clone());
                News::Failed(error)
            }
        }
    }
}

/// Time, as the watcher needs it.
pub trait Clock: Send + Sync {
    /// The clock on the wall, which goes on while the machine sleeps.
    fn now(&self) -> SystemTime;
    /// Wait this long while the machine runs (a timer).
    fn sleep(&self, wait: Duration) -> impl Future<Output = ()> + Send;
}

/// The system's clocks.
pub struct Wall;

impl Clock for Wall {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }

    fn sleep(&self, wait: Duration) -> impl Future<Output = ()> + Send {
        tokio::time::sleep(wait)
    }
}

/// How far installing has come, heard while it runs.
pub type Progress = Arc<dyn Fn(Step) + Send + Sync>;

/// Where releases come from, and how one is put in place.
pub trait Releases: Send + Sync {
    /// The newest release, if it is newer than this program.
    fn look(&self) -> impl Future<Output = Result<Option<Available>>> + Send;
    /// Download `available`, check it, try it and put it in place.
    fn install(
        &self,
        available: Available,
        progress: Progress,
    ) -> impl Future<Output = Result<Installed>> + Send;
}

/// The releases on GitHub, of one program.
pub struct GitHub<F> {
    pub program: Program,
    /// The version of the program that runs.
    pub current: String,
    /// Where its releases are (`https://github.com/owner/name`).
    pub repository: String,
    /// The key they are signed with; without it nothing is looked for.
    pub key: Option<VerifyingKey>,
    /// The client to fetch with, made anew for each look (the proxy
    /// setting may have changed).
    pub fetch: F,
    /// Where the program that runs is, which the new one replaces.
    pub exe: fn() -> Result<PathBuf>,
}

impl<F: Fn() -> Http + Send + Sync> Releases for GitHub<F> {
    async fn look(&self) -> Result<Option<Available>> {
        let key = self
            .key
            .ok_or_else(|| anyhow!("this build has no release key"))?;
        let fetch = (self.fetch)();
        super::check(&fetch, self.program, &self.repository, &self.current, &key).await
    }

    async fn install(&self, available: Available, progress: Progress) -> Result<Installed> {
        let fetch = (self.fetch)();
        let data = super::download(&fetch, &available, &*progress).await?;
        let exe = (self.exe)()?;
        let program = self.program;
        // Off the async threads: the new program is started once to try it.
        tokio::task::spawn_blocking(move || {
            super::install_tried(&exe, &data, program, &available.version, |step| {
                progress(step)
            })
        })
        .await?
    }
}

type Installing<'a> = Pin<Box<dyn Future<Output = Result<(Available, Installed)>> + Send + 'a>>;

/// Watch for releases until `asked` closes or `tell` says nobody listens
/// any more (it returns false). `wanted` is the `updates` preference,
/// read when a look is due; `asked` is the user asking to update.
pub async fn run(
    mut watch: Watch,
    clock: impl Clock,
    releases: impl Releases,
    wanted: impl Fn() -> bool + Send,
    mut asked: mpsc::UnboundedReceiver<()>,
    mut tell: impl FnMut(Told) -> bool + Send,
) {
    let releases = &releases;
    let (steps_tx, mut steps) = mpsc::unbounded_channel::<(String, Step)>();
    let mut installing: Option<Installing<'_>> = None;
    loop {
        if watch.due(clock.now(), &wanted) {
            let before = watch.known().clone();
            let found = releases.look().await;
            let said = match watch.looked(clock.now(), found, false) {
                Some(Next::Say(said)) => Some(said),
                _ => None,
            };
            if !hand_on(&mut tell, &watch, &before, said.into_iter().collect()) {
                return;
            }
        }
        let wait = watch.wait(clock.now());
        let before = watch.known().clone();
        let mut news: Vec<News> = Vec::new();
        tokio::select! {
            ask = asked.recv() => {
                let Some(()) = ask else { return };
                let mut next = Some(watch.asked());
                if matches!(next, Some(Next::Look)) {
                    if !tell(Told { known: watch.known().clone(), news: Some(News::Looking) }) {
                        return;
                    }
                    let found = releases.look().await;
                    next = watch.looked(clock.now(), found, true);
                }
                match next {
                    Some(Next::Say(said)) => news.push(said),
                    Some(Next::Install(available)) => {
                        news.push(News::Step(available.version.clone(), Step::Looking));
                        installing = Some(Box::pin(install(releases, available, steps_tx.clone())));
                    }
                    Some(Next::Look) | None => {}
                }
            }
            Some((version, step)) = steps.recv() => {
                news.extend(watch.step(version, step));
            }
            result = async {
                match installing.as_mut() {
                    Some(installing) => installing.await,
                    None => std::future::pending().await,
                }
            } => {
                installing = None;
                // The steps that came before the end, then the end.
                while let Ok((version, step)) = steps.try_recv() {
                    news.extend(watch.step(version, step));
                }
                news.push(watch.installed(result));
            }
            () = clock.sleep(wait) => {}
        }
        if !hand_on(&mut tell, &watch, &before, news) {
            return;
        }
    }
}

/// Tell each of `news` with what is known; what changed without a word
/// (a look found nothing newer) is handed on too. False when nobody
/// listens any more.
fn hand_on(
    tell: &mut impl FnMut(Told) -> bool,
    watch: &Watch,
    before: &Known,
    news: Vec<News>,
) -> bool {
    let mut told: Vec<Option<News>> = news.into_iter().map(Some).collect();
    if told.is_empty() && watch.known() != before {
        told.push(None);
    }
    told.into_iter().all(|news| {
        tell(Told {
            known: watch.known().clone(),
            news,
        })
    })
}

/// The newest release, looked for once more: what was found may be a day
/// old, and another start may have put a newer one in place since, which
/// an older one must not replace. Then installed.
async fn install(
    releases: &impl Releases,
    available: Available,
    steps: mpsc::UnboundedSender<(String, Step)>,
) -> Result<(Available, Installed)> {
    let Some(newest) = releases.look().await? else {
        return Err(anyhow!("release {} is no longer out", available.version));
    };
    let version = newest.version.clone();
    let progress: Progress = Arc::new(move |step| {
        let _ = steps.send((version.clone(), step));
    });
    let installed = releases.install(newest.clone(), progress).await?;
    Ok((newest, installed))
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    };

    use super::*;

    fn release(version: &str, file: bool) -> Available {
        Available {
            version: version.into(),
            page: format!("https://github.com/r1sq/mothrix/releases/tag/v{version}"),
            file: file.then(|| ("f".into(), "https://x/f".into(), "00".into())),
        }
    }

    fn t0() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(2_000_000_000)
    }

    fn out(next: Option<Next>) -> Option<String> {
        match next {
            Some(Next::Say(News::Out(available))) => Some(available.version),
            _ => None,
        }
    }

    #[test]
    fn the_first_look_comes_after_the_start_then_daily_by_the_wall() {
        let mut watch = Watch::new(Build::Release, true, t0());
        assert!(!watch.due(t0(), || true));
        assert_eq!(watch.wait(t0()), START);
        let first = t0() + START;
        assert!(watch.due(first, || true));
        let next = watch.looked(first, Ok(Some(release("9.0.0", true))), false);
        assert_eq!(out(next).as_deref(), Some("9.0.0"));
        // The wait is never longer than a poll: the day is the wall's.
        assert_eq!(watch.wait(first), POLL);
        assert!(!watch.due(first + DAY - Duration::from_secs(1), || true));
        assert!(watch.due(first + DAY, || true));
        // The clock set back by days: a look at once, as nothing says when.
        assert!(watch.due(first - 2 * DAY, || true));
    }

    #[test]
    fn unwanted_it_does_not_look_and_wanted_again_it_looks_at_once() {
        let mut watch = Watch::new(Build::Release, true, t0());
        let later = t0() + 3 * DAY;
        assert!(!watch.due(later, || false));
        // Polled, not slept for a day.
        assert_eq!(watch.wait(later), POLL);
        assert!(watch.due(later, || true));
        watch.looked(later, Ok(None), false);
        assert!(!watch.due(later + POLL, || true));
    }

    #[test]
    fn a_release_is_told_once_and_a_newer_one_again() {
        let mut watch = Watch::new(Build::Release, true, t0());
        let found = |watch: &mut Watch, version| {
            out(watch.looked(t0(), Ok(Some(release(version, true))), false))
        };
        assert_eq!(found(&mut watch, "9.0.0").as_deref(), Some("9.0.0"));
        assert_eq!(found(&mut watch, "9.0.0"), None);
        assert_eq!(found(&mut watch, "9.1.0").as_deref(), Some("9.1.0"));
        assert_eq!(
            watch.known().available.as_ref().map(|a| a.version.as_str()),
            Some("9.1.0")
        );
        // Failing by itself says nothing, and forgets nothing.
        assert!(watch.looked(t0(), Err(anyhow!("offline")), false).is_none());
        assert!(watch.known().available.is_some());
    }

    #[test]
    fn asked_it_installs_one_at_a_time_and_again_after_a_failure() {
        let mut watch = Watch::new(Build::Release, true, t0());
        // Nothing known: a look first, and what it finds is installed.
        assert!(matches!(watch.asked(), Next::Look));
        let next = watch.looked(t0(), Ok(Some(release("9.0.0", true))), true);
        assert!(matches!(next, Some(Next::Install(ref a)) if a.version == "9.0.0"));
        assert_eq!(
            watch.known().installing,
            Some(("9.0.0".into(), Step::Looking))
        );
        // Asked again meanwhile: how far it is, not a second install.
        assert!(matches!(
            watch.asked(),
            Next::Say(News::Step(_, Step::Looking))
        ));
        let downloading = Step::Downloading {
            done: 40_000_000,
            total: None,
        };
        watch.step("9.0.0".into(), downloading);
        assert!(matches!(watch.asked(), Next::Say(News::Step(_, step)) if step == downloading));
        // No look by itself while installing.
        assert!(!watch.due(t0() + 2 * DAY, || true));

        let news = watch.installed(Err(anyhow!("disk full")));
        assert!(matches!(news, News::Failed(ref e) if e == "disk full"));
        assert_eq!(watch.known().failed.as_deref(), Some("disk full"));
        assert_eq!(watch.known().installing, None);
        // A step that comes late changes nothing.
        assert!(watch.step("9.0.0".into(), Step::Trying).is_none());
        // Tried again.
        assert!(matches!(watch.asked(), Next::Install(_)));
        assert_eq!(watch.known().failed, None);
    }

    #[test]
    fn asked_it_says_what_a_look_found() {
        let mut watch = Watch::new(Build::Release, true, t0());
        assert!(matches!(watch.asked(), Next::Look));
        assert!(matches!(
            watch.looked(t0(), Ok(None), true),
            Some(Next::Say(News::Newest))
        ));
        assert!(matches!(
            watch.looked(t0(), Err(anyhow!("offline")), true),
            Some(Next::Say(News::NotLooked(ref e))) if e == "offline"
        ));
        // No file for this system: said, with its page.
        let next = watch.looked(t0(), Ok(Some(release("9.0.0", false))), true);
        assert_eq!(out(next).as_deref(), Some("9.0.0"));
        assert!(!watch.known().installable());
        assert_eq!(out(Some(watch.asked())).as_deref(), Some("9.0.0"));
    }

    #[test]
    fn builds_that_do_not_install_say_why() {
        let mut watch = Watch::new(Build::Packaged, true, t0());
        assert!(watch.due(t0() + START, || true));
        watch.looked(t0(), Ok(Some(release("9.0.0", true))), false);
        // A package only tells, as often as asked.
        assert_eq!(out(Some(watch.asked())).as_deref(), Some("9.0.0"));
        assert_eq!(out(Some(watch.asked())).as_deref(), Some("9.0.0"));

        let mut watch = Watch::new(Build::Development, true, t0());
        assert!(!watch.due(t0() + 2 * DAY, || true));
        assert!(matches!(
            watch.asked(),
            Next::Say(News::Cannot(Cannot::NotRelease))
        ));
        let mut watch = Watch::new(Build::Release, false, t0());
        assert!(!watch.due(t0() + 2 * DAY, || true));
        assert!(matches!(
            watch.asked(),
            Next::Say(News::Cannot(Cannot::NoKey))
        ));
    }

    /// A clock whose timers run only while the machine does, and whose
    /// wall goes on while it sleeps.
    struct Fake {
        wall: Mutex<SystemTime>,
        timer: tokio::sync::watch::Sender<Duration>,
    }

    impl Fake {
        /// The machine runs this long.
        fn run_for(&self, time: Duration) {
            *self.wall.lock().unwrap() += time;
            self.timer.send_modify(|timer| *timer += time);
        }

        /// The machine sleeps this long.
        fn suspend(&self, time: Duration) {
            *self.wall.lock().unwrap() += time;
        }
    }

    struct Clocked(Arc<Fake>);

    impl Clock for Clocked {
        fn now(&self) -> SystemTime {
            *self.0.wall.lock().unwrap()
        }

        fn sleep(&self, wait: Duration) -> impl Future<Output = ()> + Send {
            let mut timer = self.0.timer.subscribe();
            let until = *timer.borrow() + wait;
            async move {
                let _ = timer.wait_for(|timer| *timer >= until).await;
            }
        }
    }

    /// Releases from memory: what a look finds, and when it was asked.
    struct Stand {
        clock: Arc<Fake>,
        newest: Mutex<Option<Available>>,
        looks: Mutex<Vec<SystemTime>>,
        installs: Mutex<Vec<String>>,
        /// An install ends when told.
        done: tokio::sync::Notify,
    }

    struct Shared(Arc<Stand>);

    impl Releases for Shared {
        fn look(&self) -> impl Future<Output = Result<Option<Available>>> + Send {
            let stand = &self.0;
            let now = *stand.clock.wall.lock().unwrap();
            stand.looks.lock().unwrap().push(now);
            let newest = stand.newest.lock().unwrap().clone();
            async move { Ok(newest) }
        }

        fn install(
            &self,
            available: Available,
            progress: Progress,
        ) -> impl Future<Output = Result<Installed>> + Send {
            let stand = self.0.clone();
            async move {
                stand.installs.lock().unwrap().push(available.version);
                progress(Step::Downloading {
                    done: 1_000_000,
                    total: Some(2_000_000),
                });
                stand.done.notified().await;
                Ok(Installed {
                    exe: PathBuf::new(),
                    old: PathBuf::new(),
                })
            }
        }
    }

    struct Running {
        clock: Arc<Fake>,
        stand: Arc<Stand>,
        wanted: Arc<AtomicBool>,
        ask: mpsc::UnboundedSender<()>,
        told: Arc<Mutex<Vec<Told>>>,
    }

    impl Running {
        fn start(newest: Option<Available>) -> Self {
            let clock = Arc::new(Fake {
                wall: Mutex::new(t0()),
                timer: tokio::sync::watch::channel(Duration::ZERO).0,
            });
            let stand = Arc::new(Stand {
                clock: clock.clone(),
                newest: Mutex::new(newest),
                looks: Mutex::default(),
                installs: Mutex::default(),
                done: tokio::sync::Notify::new(),
            });
            let wanted = Arc::new(AtomicBool::new(true));
            let told = Arc::new(Mutex::new(Vec::new()));
            let (ask, asked) = mpsc::unbounded_channel();
            let (want, hear) = (wanted.clone(), told.clone());
            tokio::spawn(run(
                Watch::new(Build::Release, true, t0()),
                Clocked(clock.clone()),
                Shared(stand.clone()),
                move || want.load(Ordering::Relaxed),
                asked,
                move |told| {
                    hear.lock().unwrap().push(told);
                    true
                },
            ));
            Self {
                clock,
                stand,
                wanted,
                ask,
                told,
            }
        }

        /// The machine runs this long, a minute at a time.
        async fn pass(&self, mut time: Duration) {
            while !time.is_zero() {
                let step = time.min(Duration::from_secs(60));
                self.clock.run_for(step);
                time -= step;
                settle().await;
            }
        }

        fn looks(&self) -> Vec<SystemTime> {
            self.stand.looks.lock().unwrap().clone()
        }

        /// What was told since asked last, without what is known.
        fn said(&self) -> Vec<News> {
            let told = std::mem::take(&mut *self.told.lock().unwrap());
            told.into_iter().filter_map(|told| told.news).collect()
        }
    }

    async fn settle() {
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
    }

    const HOUR: Duration = Duration::from_secs(3600);

    #[tokio::test]
    async fn a_day_is_one_on_the_wall_even_across_a_suspend() {
        let running = Running::start(Some(release("9.0.0", true)));
        running.pass(Duration::from_secs(60)).await;
        assert_eq!(running.looks(), [t0() + Duration::from_secs(60)]);
        assert!(matches!(&running.said()[..], [News::Out(a)] if a.version == "9.0.0"));

        // Two hours, twenty asleep, one more: 23 hours on the wall.
        running.pass(2 * HOUR).await;
        running.clock.suspend(20 * HOUR);
        running.pass(HOUR).await;
        assert_eq!(running.looks().len(), 1);
        // The 24th: looked, not twenty hours of timer later; told once.
        running.pass(HOUR).await;
        let looks = running.looks();
        assert_eq!(looks.len(), 2);
        let after = looks[1].duration_since(looks[0]).unwrap();
        assert!(after >= DAY && after <= DAY + POLL + Duration::from_secs(60));
        assert!(running.said().is_empty());
    }

    #[tokio::test]
    async fn the_preference_off_skips_looks_and_on_again_looks_soon() {
        let running = Running::start(Some(release("9.0.0", true)));
        running.wanted.store(false, Ordering::Relaxed);
        running.pass(3 * DAY).await;
        assert!(running.looks().is_empty());
        running.wanted.store(true, Ordering::Relaxed);
        running.pass(POLL + Duration::from_secs(60)).await;
        assert_eq!(running.looks().len(), 1);
    }

    #[tokio::test]
    async fn an_install_looks_again_first_and_runs_once() {
        let running = Running::start(Some(release("9.0.0", true)));
        running.pass(Duration::from_secs(60)).await;
        running.said();
        // Another start installed 9.0.0 meanwhile, and 9.1.0 is out.
        *running.stand.newest.lock().unwrap() = Some(release("9.1.0", true));
        running.ask.send(()).unwrap();
        settle().await;
        assert_eq!(running.looks().len(), 2);
        assert_eq!(*running.stand.installs.lock().unwrap(), ["9.1.0"]);
        assert!(matches!(
            &running.said()[..],
            [
                News::Step(first, Step::Looking),
                News::Step(newest, Step::Downloading { .. })
            ] if first == "9.0.0" && newest == "9.1.0"
        ));
        // Asked again while it runs: how far it is, nothing more.
        running.ask.send(()).unwrap();
        running.ask.send(()).unwrap();
        settle().await;
        let said = running.said();
        assert_eq!(said.len(), 2);
        assert!(
            said.iter().all(
                |news| matches!(news, News::Step(v, Step::Downloading { .. }) if v == "9.1.0")
            )
        );
        assert_eq!(running.stand.installs.lock().unwrap().len(), 1);

        running.stand.done.notify_one();
        settle().await;
        let told = std::mem::take(&mut *running.told.lock().unwrap());
        let [Told { known, news }] = &told[..] else {
            panic!("{told:?}");
        };
        assert!(matches!(news, Some(News::Installed(v, _)) if v == "9.1.0"));
        assert_eq!(known.installed.as_deref(), Some("9.1.0"));
        assert_eq!(known.installing, None);
        assert_eq!(
            known.available.as_ref().map(|a| a.version.as_str()),
            Some("9.1.0")
        );
    }
}

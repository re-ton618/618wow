//! 618wow's own updates, as 618 Player does them: a check asks the app's
//! GitHub Releases (`nsh.json`'s `"updater"`) for a newer version, and the
//! user says what becomes of the one it finds. Nothing downloads before
//! they do.
//!
//! NSH's updater checks, downloads and replaces the app; the window it
//! would ask in is replaced by the app's prompt (`shell::update`) and
//! Settings' version row, which both show a [`State`] and give an
//! [`Answer`]. The app checks at launch and every hour while it runs, and
//! offers a version by itself until the user ignores it.
//!
//! Only a build of `nsh package` updates: `cargo run`, `nsh run` and tests
//! carry no update configuration.

use std::{fs, path::Path, time::Duration};

use nsh_core::{
    element::Owner,
    platform::{HttpCache, HttpRequest},
    prelude::*,
    runtime::{UpdatePrompt, UpdatePromptOptions, prompt_for_update, set_update_presenter},
};

use crate::storage;

/// How often the app checks while it runs, after its check at launch.
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);
/// The most the manifest or its signature may be.
const MOST_BYTES: usize = 1 << 20;
/// Where the user gets a version the app cannot install over itself (a
/// `.deb`'s, an `.rpm`'s, the AUR's).
const RELEASES: &str = "https://github.com/re-ton618/618wow/releases/latest";
/// What NSH names the folder a process unpacks an update into, beside the
/// app's, before the process' id and a dot (`nsh_updater::install`).
const STAGED: &str = ".nsh-updater-staged-";

/// How far an update is.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) enum Step {
    /// Nothing checked yet, or what was found is ignored.
    #[default]
    Idle,
    Checking,
    /// This is the newest version.
    Newest,
    /// This build does not update.
    Unavailable,
    /// The check failed: why.
    CheckFailed(String),

    // From here on there is a `State::release`.
    /// It waits for an answer.
    Found,
    Downloading {
        received: u64,
        total: Option<u64>,
    },
    /// Unpacked: it installs as the app quits.
    Ready,
    /// Being installed; the app then starts again.
    Installing,
    /// The download or the install failed: why.
    Failed(String),
}

/// A newer version.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Release {
    pub version: String,
    /// What changed, as Markdown.
    pub notes: Option<String>,
    /// Whether the app installs it over itself; else its page opens.
    pub installable: bool,
}

/// When an update installs, once it is downloaded.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum When {
    #[default]
    Now,
    OnQuit,
}

/// What the user can say to an update.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Answer {
    /// Never by itself again, and dropped if it is on its way.
    Ignore,
    /// Installed as the app quits.
    Later,
    /// Installed as soon as it is downloaded: the app starts again in it.
    Now,
    /// Its page: the app cannot install it.
    Page,
    /// Again, after a failure.
    Retry,
}

/// The app's update, as the views show it.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct State {
    pub step: Step,
    /// The version found, until it is ignored.
    pub release: Option<Release>,
    /// Whether the prompt is over the app.
    pub prompt: bool,
    when: When,
}

impl State {
    /// What can be answered now, in the order it is offered. What was
    /// already chosen is left out; the other choice stays open until the
    /// update installs.
    pub(crate) fn answers(&self) -> &'static [Answer] {
        let Some(release) = &self.release else {
            return &[];
        };
        match (&self.step, self.when) {
            (Step::Found, _) if !release.installable => &[Answer::Ignore, Answer::Page],
            (Step::Found, _) => &[Answer::Ignore, Answer::Later, Answer::Now],
            (Step::Downloading { .. }, When::Now) => &[Answer::Ignore, Answer::Later],
            (Step::Downloading { .. }, When::OnQuit) | (Step::Ready, _) => {
                &[Answer::Ignore, Answer::Now]
            }
            (Step::Failed(_), _) => &[Answer::Ignore, Answer::Retry],
            _ => &[],
        }
    }

    /// How much of the update is here, `0.0` to `1.0`; `None` while that
    /// is unknown or nothing is on its way.
    pub(crate) fn fraction(&self) -> Option<f32> {
        match self.step {
            Step::Downloading {
                received,
                total: Some(total),
            } if total > 0 => Some((received.min(total) as f64 / total as f64) as f32),
            Step::Ready | Step::Installing => Some(1.0),
            _ => None,
        }
    }
}

/// The app's update, and what can be done with it. `Copy`: a handle of
/// signals, as the store that holds it is.
#[derive(Clone, Copy)]
pub(crate) struct AppUpdate {
    /// The shell's owner: a download outlives the panel it was started in.
    owner: Owner,
    pub state: Signal<State>,
    /// NSH's hold on the version found.
    offer: Stored<Option<UpdatePrompt>>,
    /// The download, then the unpacking, on their way.
    work: Stored<Option<Spawned<()>>>,
}

impl AppUpdate {
    /// Made once, by the store.
    pub(crate) fn new() -> Self {
        Self {
            owner: Owner::current(),
            state: signal(State::default()),
            offer: stored(None),
            work: stored(None),
        }
    }

    /// Takes the place of NSH's prompt, checks, and goes on checking.
    pub(crate) fn start(self) {
        set_update_presenter(move |offer| {
            self.found(offer);
            true
        });
        self.check(false);
        self.owner
            .run(|| set_interval(CHECK_EVERY, move || self.check(false)));
    }

    /// Looks for a newer version. `asked`: by the user, who is then offered
    /// one they ignored too. The version found stands until it is answered.
    pub(crate) fn check(self, asked: bool) {
        let busy = self
            .state
            .with_untracked(|state| state.release.is_some() || state.step == Step::Checking);
        if busy {
            return;
        }
        self.settle(Step::Checking);
        self.run(async move {
            let step = match newer().await {
                Ok(Found::Newer(version))
                    if asked
                        || storage::load_settings().ignored_update.as_ref() != Some(&version) =>
                {
                    // NSH finds it again, and hands it to `found`. Checked
                    // first above, as NSH says in alerts of its own when
                    // there is none and when the check fails.
                    prompt_for_update(UpdatePromptOptions::default()).await;
                    if self.state.with_untracked(|state| state.release.is_some()) {
                        return;
                    }
                    Step::Idle
                }
                Ok(Found::Newer(_)) => Step::Idle,
                Ok(Found::Newest) => Step::Newest,
                Ok(Found::Unconfigured) => Step::Unavailable,
                Err(error) => {
                    log::warn!("618wow: the update check failed: {error}");
                    Step::CheckFailed(error)
                }
            };
            self.settle(step);
        });
    }

    /// NSH found `offer`: the prompt asks about it.
    fn found(self, offer: &UpdatePrompt) {
        self.offer.replace(Some(offer.clone()));
        self.state.set(State {
            step: Step::Found,
            release: Some(Release {
                version: offer.version.clone(),
                notes: offer.notes.clone(),
                installable: offer.can_install,
            }),
            prompt: true,
            when: When::default(),
        });
    }

    /// Opens the prompt, with what changed.
    pub(crate) fn show(self) {
        self.state
            .update(|state| state.prompt = state.release.is_some());
    }

    /// Closes the prompt, answering nothing: Settings still offers the
    /// version.
    pub(crate) fn dismiss(self) {
        self.state.update(|state| state.prompt = false);
    }

    pub(crate) fn answer(self, answer: Answer) {
        match answer {
            Answer::Ignore => self.ignore(),
            Answer::Later => {
                self.dismiss();
                self.install(When::OnQuit);
            }
            Answer::Now => self.install(When::Now),
            Answer::Page => {
                self.dismiss();
                self.run(async {
                    open_url(RELEASES).await;
                });
            }
            Answer::Retry => self.download(),
        }
    }

    /// Has the update install at `when`, downloading it first if it is not
    /// on its way.
    fn install(self, when: When) {
        self.state.update(|state| state.when = when);
        match self.state.with_untracked(|state| state.step.clone()) {
            Step::Found => self.download(),
            Step::Ready if when == When::Now => self.relaunch(),
            _ => {}
        }
    }

    fn download(self) {
        let Some(offer) = self.offer.get() else {
            return;
        };
        let progress = move |received, total| self.settle(Step::Downloading { received, total });
        progress(0, None);
        let work = self.run(async move {
            if let Err(error) = offer.download(progress).await {
                return self.failed(error);
            }
            let on_quit = || {
                self.state
                    .with_untracked(|state| state.when == When::OnQuit)
            };
            if on_quit() {
                // Unpacked now, so that quitting only moves it into place.
                if let Err(error) = offer.install_on_quit().await {
                    return self.failed(error);
                }
                // The user may have changed their mind meanwhile.
                if on_quit() {
                    return self.settle(Step::Ready);
                }
            }
            self.relaunch();
        });
        self.work.replace(Some(work));
    }

    /// Installs what is downloaded; the app quits, and starts again in it.
    fn relaunch(self) {
        let Some(offer) = self.offer.get() else {
            return;
        };
        self.settle(Step::Installing);
        self.run(async move {
            if let Err(error) = offer.install_and_restart().await {
                self.failed(error);
            }
        });
    }

    /// Drops the version found, with what is here of it, and keeps the
    /// app's own checks from offering it again.
    fn ignore(self) {
        if let Some(work) = self.work.replace(None) {
            work.cancel();
        }
        self.offer.replace(None);
        if let Ok(executable) = std::env::current_exe() {
            unstage(&executable);
        }
        let dropped = self.state.with_untracked(|state| state.release.clone());
        if let Some(release) = dropped {
            storage::update_settings(|settings| settings.ignored_update = Some(release.version));
        }
        self.state.set(State::default());
    }

    fn failed(self, error: String) {
        log::warn!("618wow: the update failed: {error}");
        self.settle(Step::Failed(error));
    }

    fn settle(self, step: Step) {
        self.state.update(|state| state.step = step);
    }

    /// Runs `task` for as long as the app does.
    fn run(self, task: impl Future<Output = ()> + 'static) -> Spawned<()> {
        self.owner.run(|| spawn(task))
    }
}

/// Removes what this process unpacked to install as it quits. NSH has no
/// call that takes such an install back; without its files it fails, which
/// leaves the app as it was.
fn unstage(executable: &Path) {
    let mine = format!("{STAGED}{}.", std::process::id());
    // Beside the app's folder.
    let Some(beside) = executable.ancestors().nth(2) else {
        return;
    };
    for entry in fs::read_dir(beside).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(&mine)
            && let Err(error) = fs::remove_dir_all(entry.path())
        {
            log::warn!("618wow: the ignored update stays: {error}");
        }
    }
}

/// What a check found.
enum Found {
    /// A build that does not update.
    Unconfigured,
    Newest,
    /// This version.
    Newer(String),
}

/// Asks the release's manifest for a newer version by the rules of NSH's
/// updater, with the configuration `nsh package` put among the app's
/// assets.
async fn newer() -> Result<Found, String> {
    let config = match fetch("asset:/nsh-updater.json").await {
        Ok(response) if response.ok() => response.body,
        _ => return Ok(Found::Unconfigured),
    };
    let config = nsh_updater::Config::parse(&config).map_err(|error| error.to_string())?;
    let manifest = read(config.manifest_url()).await?;
    let signature = match config.signature_url() {
        Some(url) => Some(read(url).await?),
        None => None,
    };
    let available = config
        .check(&manifest, signature.as_deref(), &nsh_updater::platform())
        .map_err(|error| error.to_string())?;
    Ok(available.map_or(Found::Newest, |available| Found::Newer(available.version)))
}

/// The small file at `url`, never from a cache.
async fn read(url: String) -> Result<Vec<u8>, String> {
    let response = fetch(HttpRequest::get(url.as_str()).cache(HttpCache::NoStore))
        .await
        .map_err(|error| format!("{url}: {error}"))?;
    if !response.ok() {
        return Err(format!("{url}: HTTP {}", response.status()));
    }
    if response.body.len() > MOST_BYTES {
        return Err(format!("{url}: over 1 MiB"));
    }
    Ok(response.body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(step: Step, when: When, installable: bool) -> State {
        State {
            step,
            release: Some(Release {
                version: "2.0.0".to_owned(),
                notes: None,
                installable,
            }),
            prompt: false,
            when,
        }
    }

    #[test]
    fn an_update_offers_what_is_still_to_choose() {
        use Answer::*;
        let downloading = || Step::Downloading {
            received: 1,
            total: Some(4),
        };
        let answers = |step, when| state(step, when, true).answers();
        assert_eq!(answers(Step::Found, When::Now), [Ignore, Later, Now]);
        assert_eq!(answers(downloading(), When::Now), [Ignore, Later]);
        assert_eq!(answers(downloading(), When::OnQuit), [Ignore, Now]);
        assert_eq!(answers(Step::Ready, When::OnQuit), [Ignore, Now]);
        assert_eq!(answers(Step::Installing, When::Now), []);
        let failed = Step::Failed("offline".to_owned());
        assert_eq!(answers(failed, When::Now), [Ignore, Retry]);
        // One the app cannot install over itself.
        let page = state(Step::Found, When::Now, false);
        assert_eq!(page.answers(), [Ignore, Page]);
        assert_eq!(State::default().answers(), []);
    }

    #[test]
    fn a_download_s_share_is_known_with_its_size() {
        let of = |received, total| {
            state(Step::Downloading { received, total }, When::Now, true).fraction()
        };
        assert_eq!(of(1, Some(4)), Some(0.25));
        assert_eq!(of(9, Some(4)), Some(1.0));
        assert_eq!(of(1, Some(0)), None);
        assert_eq!(of(1, None), None);
    }

    /// Guards [`STAGED`] and where it is looked for against NSH's updater.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_ignored_update_that_was_unpacked_leaves_the_app_as_it_was() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().unwrap();
        let app = |parent: &str, says: &str| {
            let root = dir.path().join(parent).join("app");
            fs::create_dir_all(&root).unwrap();
            fs::write(root.join("618wow"), says).unwrap();
            fs::set_permissions(root.join("618wow"), fs::Permissions::from_mode(0o755)).unwrap();
            root
        };
        let installed = app("opt", "old");
        app("new", "new");
        let archive = dir.path().join("new.tar.gz");
        let packed = std::process::Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(dir.path().join("new"))
            .arg("app")
            .status()
            .unwrap();
        assert!(packed.success());

        let executable = installed.join("618wow");
        let installation =
            nsh_updater::install::Installation::directory(&installed, &executable).unwrap();
        let staged = installation.stage(&archive).unwrap();
        unstage(&executable);
        assert!(staged.finish().is_err());
        assert_eq!(fs::read_to_string(&executable).unwrap(), "old");
        let beside = fs::read_dir(dir.path().join("opt")).unwrap();
        assert_eq!(beside.count(), 1, "nothing is left beside the app");
    }
}

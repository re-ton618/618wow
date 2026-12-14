//! The app's state, and everything that changes it.
//!
//! One [`Store`] is made by the shell and handed to every view (it is
//! `Copy`). Its fields are signals: a view reads the ones it shows and is
//! drawn again when they change. Its methods are what the user can do;
//! each runs its disk and network work off the UI thread ([`Store::job`])
//! and writes the answer back into the signals. What it does to an install
//! is [`ops`]'s, which the command line shares.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use nsh_core::{
    element::Owner,
    file_dialog::{FileFilter, OpenDialog, SaveDialog},
    prelude::*,
    runtime::{UpdatePromptOptions, prompt_for_update},
};
use serde::{Deserialize, Serialize};

use crate::{
    backup::{self, Backup},
    installer, ops,
    pack::{self, Pack},
    source::{self, Channel, Check, Keys, Latest, SourceKind},
    storage,
    theme::ActiveTheme,
    ui::Voice,
    wow::{self, Addon, Install, Sources, Tracked},
};

/// How long a strip that says something went well stays.
const PASSED_FOR: Duration = Duration::from_secs(4);
/// How many addons are downloaded and installed at once.
const MAX_PARALLEL_UPDATES: usize = 3;

/// What the addon region lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tab {
    /// Every addon of the install.
    Installed,
    /// The ones a site has a newer build of.
    Updates,
}

/// The column the addon lists are sorted by.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SortBy {
    #[default]
    Name,
    Installed,
    Latest,
    Source,
}

/// How the addon lists are sorted.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Sort {
    pub by: SortBy,
    pub descending: bool,
}

/// Sorts `shown` (indexes into `addons`, by name) by `sort`; addons that
/// sort the same stay by name. `source`: the site an addon is updated
/// from, asked only to sort by it.
fn order(
    shown: &mut [usize],
    addons: &[Addon],
    sort: Sort,
    checks: &BTreeMap<String, Check>,
    source: impl Fn(&Addon) -> Option<SourceKind>,
) {
    fn by<K: Ord>(shown: &mut [usize], descending: bool, key: impl Fn(usize) -> K) {
        if descending {
            shown.sort_by_cached_key(|&at| Reverse(key(at)));
        } else {
            shown.sort_by_cached_key(|&at| key(at));
        }
    }
    let rank = |check: Option<&Check>| match check {
        Some(Check::Update(_)) => 0,
        Some(Check::Failed(_)) => 1,
        Some(Check::UpToDate(_)) => 2,
        Some(Check::Unavailable(_)) => 3,
        Some(Check::Ignored) => 4,
        None => 5,
    };
    match sort.by {
        SortBy::Name => {
            if sort.descending {
                shown.reverse();
            }
        }
        SortBy::Installed => by(shown, sort.descending, |at| {
            addons[at].version.to_lowercase()
        }),
        SortBy::Latest => by(shown, sort.descending, |at| {
            rank(checks.get(&addons[at].id))
        }),
        SortBy::Source => by(shown, sort.descending, |at| {
            let kind = source(&addons[at]);
            (kind.is_none(), kind.map(SourceKind::tag))
        }),
    }
}

/// What a strip says, and how.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Said {
    pub voice: Voice,
    pub text: String,
}

impl Said {
    fn new(voice: Voice, text: impl Into<String>) -> Self {
        Self {
            voice,
            text: text.into(),
        }
    }
}

/// The notes on the newest build of the addon shown in the detail region.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Changelog {
    pub id: String,
    pub version: String,
    /// `None` while it is read.
    pub text: Option<String>,
}

/// How a run of updates went so far.
#[derive(Clone, Copy, Default)]
struct Tally {
    updated: usize,
    reinstalled: usize,
    failed: usize,
}

/// A build in line to be installed over an addon's folders: an update,
/// or the build it has again (`repair`).
struct Queued {
    id: String,
    latest: Latest,
    repair: bool,
}

/// An addon to install by its ids, into `install`.
struct Wanted {
    name: String,
    sources: Sources,
    install: Install,
}

/// A run of installs by id: how far it is, and how it went.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct Batch {
    pub total: usize,
    pub done: usize,
    installed: usize,
    /// Already installed: not asked about.
    skipped: usize,
    /// Naming no site.
    unknown: usize,
    /// `name: why`.
    failed: Vec<String>,
    /// What the run took in: never taken twice.
    seen: Vec<Sources>,
}

impl Batch {
    /// What the strip says once it ran, and how.
    fn summary(&self) -> (Voice, String) {
        let others = self.skipped + self.unknown + self.failed.len();
        let mut said = Vec::new();
        if self.installed > 0 || others == 0 {
            said.push(format!("Installed {}.", counted(self.installed, "addon")));
        }
        if self.skipped > 0 {
            said.push(format!("{} already installed.", self.skipped));
        }
        if self.unknown > 0 {
            said.push(format!("{} without a known site.", self.unknown));
        }
        if !self.failed.is_empty() {
            said.push(format!(
                "{} failed: {}",
                self.failed.len(),
                self.failed.join("; ")
            ));
        }
        let voice = if !self.failed.is_empty() {
            Voice::Failed
        } else if others == 0 {
            Voice::Passed
        } else {
            Voice::Plain
        };
        (voice, said.join(" "))
    }
}

/// A file dropped on the window to install: what it holds.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Dropped {
    pub path: PathBuf,
    /// Its file name.
    pub name: String,
    /// The addons' folders it would install, or why it installs none.
    pub holds: Result<Vec<String>, String>,
    /// What it keeps about its addons, where it is a pack.
    pub pack: Option<Pack>,
}

impl Dropped {
    /// Reads what `path` holds. Blocking.
    fn read(path: PathBuf) -> Self {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let read = if path.is_dir() {
            Err("A folder, not a zip archive.".to_owned())
        } else {
            installer::addons_in(&path)
                .and_then(|folders| pack::read(&path, &folders).map(|pack| (folders, pack)))
        };
        let (holds, pack) = match read {
            Ok((folders, pack)) => (Ok(folders), pack),
            Err(why) => (Err(why), None),
        };
        Self {
            path,
            name,
            holds,
            pack,
        }
    }
}

/// The folder named on the command line (`618wow <folder>`), whose install
/// opens instead of the one open last. Never saved.
fn asked_for() -> Option<PathBuf> {
    if cfg!(test) {
        // A test binary's arguments are its filters.
        return None;
    }
    // A site's Install button starts the app with its link: no folder.
    std::env::args_os()
        .nth(1)
        .filter(|arg| !arg.to_str().is_some_and(crate::is_app_link))
        .map(PathBuf::from)
}

/// What a site's Install link says while no install is shown.
const NO_INSTALL_FOR_LINK: &str = "Open your World of Warcraft folder to install the addon.";
/// What files dropped while no install is shown say.
const NO_INSTALL_FOR_FILES: &str = "Open your World of Warcraft folder to install the addons.";

/// The name an export of `install` is offered under, its file `extension`.
fn exported(install: &Install, extension: &str) -> String {
    format!(
        "618wow-{}-addons.{extension}",
        install.flavor.dir().replace('_', "")
    )
}

/// `count` and its noun, which takes an `s` past one.
fn counted(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// The app's state. `Copy`: a handle of signals, as each of them is.
#[derive(Clone, Copy)]
pub(crate) struct Store {
    /// The shell's owner: what a method starts lives as long as the app,
    /// not as long as the cell whose press called it.
    owner: Owner,
    pub theme: ActiveTheme,

    /// Every install found, and the one shown.
    pub installs: Signal<Arc<Vec<Install>>>,
    pub install: Signal<Option<Install>>,
    /// Its addons, by name.
    pub addons: Signal<Arc<Vec<Addon>>>,
    /// What the app installed in it, by addon.
    pub tracked: Signal<Arc<BTreeMap<String, Tracked>>>,
    /// How each addon stands against its site, by addon, once checked.
    pub checks: Signal<Rc<BTreeMap<String, Check>>>,
    pub keys: Signal<Keys>,
    /// The channel of the addons that name none of their own.
    pub channel: Signal<Channel>,
    /// How the addon lists are sorted.
    pub sort: Signal<Sort>,

    pub tab: Signal<Tab>,
    /// What the Everything Bar's search field holds: it filters the lists.
    pub query: Signal<String>,
    /// The addon the detail region shows.
    pub selected: Signal<Option<String>>,
    /// The addons being updated, or waiting to be.
    pub updating: Signal<BTreeSet<String>>,
    /// The addon whose removal waits for its confirmation.
    pub removing: Signal<Option<String>>,
    pub checking: Signal<bool>,
    /// False until the installs were first looked for: nothing to show.
    pub ready: Signal<bool>,
    pub said: Signal<Option<Said>>,
    /// Why the entry form's last path opened nothing.
    pub entry_failed: Signal<Option<String>>,
    /// The Add panel's link field, and whether its addon is being
    /// installed, or why it was not.
    pub link: Signal<String>,
    pub installing: Signal<bool>,
    pub install_failed: Signal<Option<String>>,
    /// The run of installs by id (an imported list, missing libraries),
    /// while one runs.
    pub batch: Signal<Option<Batch>>,
    /// The files last dropped on the window, while their Import panel is
    /// open; whether the ones chosen are being installed.
    pub dropped: Signal<Option<Arc<Vec<Dropped>>>>,
    pub unzipping: Signal<bool>,
    /// The settings backups of the install shown, the newest first; what
    /// is being done with them; the one whose restoring waits for its
    /// confirmation, by name.
    pub backups: Signal<Arc<Vec<Backup>>>,
    pub backup_busy: Signal<Option<&'static str>>,
    pub restoring: Signal<Option<String>>,
    /// The notes on the selected addon's newest build, once asked for.
    pub changelog: Signal<Option<Changelog>>,

    /// The updates waiting for their turn, and how many run.
    queue: Stored<VecDeque<Queued>>,
    running: Signal<usize>,
    tally: Stored<Tally>,
    /// Which reading of the addons is the latest: an older one's answer is
    /// dropped.
    scan_turn: Signal<u64>,
    /// The installs checked by themselves this run.
    auto_checked: Signal<BTreeSet<String>>,
    /// The addons CurseForge did not know by their fingerprints this run,
    /// by install key and addon id: not asked about again until F5.
    not_found: Stored<BTreeSet<(String, String)>>,
    /// The installs by id waiting for their turn, how many run, and the
    /// last of their stage folders' numbers.
    wanted: Stored<VecDeque<Wanted>>,
    adding: Stored<usize>,
    stage_turn: Stored<u64>,
    /// A site's Install link that came while no install was shown: it is
    /// installed once one opens.
    pending_link: Stored<Option<String>>,
}

impl Store {
    /// Made once, by the shell: draws the app in its saved theme, finds the
    /// installs and opens the one open last.
    pub(crate) fn new() -> Self {
        let settings = storage::load_settings();
        let store = Self {
            owner: Owner::current(),
            theme: ActiveTheme::restore(),
            installs: signal(Arc::default()),
            install: signal(None),
            addons: signal(Arc::default()),
            tracked: signal(Arc::default()),
            checks: signal(Rc::default()),
            keys: signal(Keys {
                curseforge: settings.curseforge_key,
                github: settings.github_token,
                wago: settings.wago_key,
                off: settings.sites_off,
            }),
            channel: signal(settings.channel),
            sort: signal(settings.sort),
            tab: signal(Tab::Installed),
            query: signal(String::new()),
            selected: signal(None),
            updating: signal(BTreeSet::new()),
            removing: signal(None),
            checking: signal(false),
            ready: signal(false),
            said: signal(None),
            entry_failed: signal(None),
            link: signal(String::new()),
            installing: signal(false),
            install_failed: signal(None),
            batch: signal(None),
            dropped: signal(None),
            unzipping: signal(false),
            backups: signal(Arc::default()),
            backup_busy: signal(None),
            restoring: signal(None),
            changelog: signal(None),
            queue: stored(VecDeque::new()),
            running: signal(0),
            tally: stored(Tally::default()),
            scan_turn: signal(0),
            auto_checked: signal(BTreeSet::new()),
            not_found: stored(BTreeSet::new()),
            wanted: stored(VecDeque::new()),
            adding: stored(0),
            stage_turn: stored(0),
            pending_link: stored(None),
        };
        store.detect(asked_for());
        store
    }

    /// Runs `work` off the UI thread, and hands its answer to `then` back
    /// on it.
    fn job<T: Send + 'static>(
        self,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(T) + 'static,
    ) {
        let running = blocking(work);
        self.owner.run(|| {
            spawn(async move {
                match running.await {
                    Ok(value) => then(value),
                    Err(error) => {
                        self.say(Voice::Failed, format!("A background job stopped: {error}."));
                    }
                }
            });
        });
    }

    /// Shows `text` in the addon region's strip. What went well goes by
    /// itself after a while; the rest stays until the next thing is said.
    fn say(self, voice: Voice, text: impl Into<String>) {
        let said = Said::new(voice, text);
        self.said.set(Some(said.clone()));
        if voice == Voice::Passed {
            self.owner.run(|| {
                set_timeout(PASSED_FOR, move || {
                    if self.said.with_untracked(|now| now.as_ref() == Some(&said)) {
                        self.said.set(None);
                    }
                });
            });
        }
    }

    /// The key of the install shown.
    fn install_key(self) -> Option<String> {
        self.install
            .with_untracked(|install| install.as_ref().map(Install::key))
    }

    // ----- installs ----------------------------------------------------

    /// Looks for the installs: under `asked` (a folder the user named),
    /// the folders opened before, and where the game usually is. Opens the
    /// one under `asked`, else the one open last, else the first.
    fn detect(self, asked: Option<PathBuf>) {
        let saved: Vec<PathBuf> = storage::load_settings()
            .roots
            .into_iter()
            .map(PathBuf::from)
            .collect();
        self.job(
            move || {
                let asked = asked.and_then(|path| wow::root_of(&path));
                let mut roots: Vec<PathBuf> = asked.iter().cloned().chain(saved).collect();
                if !cfg!(test) {
                    roots.extend(wow::find_roots());
                }
                (wow::installs(&roots), asked)
            },
            move |(installs, asked)| {
                let active = storage::load_settings().active;
                let open = asked
                    .and_then(|root| installs.iter().find(|install| install.root == root))
                    .or_else(|| {
                        let active = active?;
                        installs.iter().find(|install| install.key() == active)
                    })
                    .or(installs.first())
                    .cloned();
                batch(|| {
                    self.installs.set(Arc::new(installs));
                    self.ready.set(true);
                });
                match open {
                    Some(install) => self.open_install(install),
                    None => {
                        if self.pending_link.with(|pending| pending.is_some()) {
                            self.entry_failed.set(Some(NO_INSTALL_FOR_LINK.to_owned()));
                        }
                    }
                }
            },
        );
    }

    /// Shows `install`'s addons, and remembers it.
    pub(crate) fn open_install(self, install: Install) {
        let key = install.key();
        storage::update_settings(|settings| settings.active = Some(key.clone()));
        let tracked = storage::load_tracked(&key);
        batch(|| {
            self.install.set(Some(install));
            self.tracked.set(Arc::new(tracked));
            self.addons.set(Arc::default());
            self.checks.set(Rc::default());
            self.selected.set(None);
            self.removing.set(None);
            self.entry_failed.set(None);
            self.install_failed.set(None);
            self.backups.set(Arc::default());
            self.restoring.set(None);
            self.changelog.set(None);
        });
        self.scan();
        if let Some(link) = self.pending_link.with(Option::take) {
            self.install_from(link, false);
        }
    }

    /// Asks the user for the `World of Warcraft` folder, in the system's
    /// dialog.
    pub(crate) fn choose_folder(self) {
        let dialog = OpenDialog::folders()
            .title("Choose the World of Warcraft folder")
            .button_label("Open");
        self.owner.run(|| {
            spawn(async move {
                match pick_paths(dialog).await {
                    Ok(picked) => {
                        if let Some(path) = picked.into_iter().flatten().next() {
                            self.open_folder_path(path);
                        }
                    }
                    Err(error) => {
                        self.not_opened(format!("The folder dialog did not open: {error}."));
                    }
                }
            });
        });
    }

    /// Opens the install at the path typed in `text`.
    pub(crate) fn open_path(self, text: &str) {
        let text = text.trim();
        if !text.is_empty() {
            self.open_folder_path(PathBuf::from(text));
        }
    }

    /// Opens the install `path` is (or is in), and remembers its folder.
    fn open_folder_path(self, path: PathBuf) {
        self.entry_failed.set(None);
        let asked = path.clone();
        self.job(
            move || wow::root_of(&path),
            move |root| match root {
                Some(root) => {
                    let saved = root.display().to_string();
                    storage::update_settings(|settings| {
                        if !settings.roots.contains(&saved) {
                            settings.roots.push(saved);
                        }
                    });
                    self.detect(Some(root));
                }
                None => self.not_opened(format!(
                    "No World of Warcraft install in {}.",
                    asked.display()
                )),
            },
        );
    }

    /// Says why a folder opened nothing: in the entry form, and in the
    /// strip while an install shows.
    fn not_opened(self, why: String) {
        if self.install.with_untracked(Option::is_some) {
            self.say(Voice::Failed, why.clone());
        }
        self.entry_failed.set(Some(why));
    }

    /// Installs the addon the link in `link` leads to.
    pub(crate) fn install_link(self) {
        let link = self.link.with_untracked(|link| link.trim().to_owned());
        self.install_from(link, true);
    }

    /// Installs the addon a site's Install button links to (`url`), in the
    /// install shown; with none shown, once one opens.
    pub(crate) fn install_url(self, url: String) {
        if self.install.with_untracked(Option::is_some) {
            self.install_from(url, false);
            return;
        }
        self.pending_link.with(|pending| *pending = Some(url));
        if self.ready.get_untracked() {
            self.entry_failed.set(Some(NO_INSTALL_FOR_LINK.to_owned()));
        }
    }

    /// Installs the addon `link` leads to in the install shown. `in_panel`:
    /// the Add panel's link, which says how it went in the panel; else the
    /// strip says it.
    fn install_from(self, link: String, in_panel: bool) {
        if self.installing.get_untracked() {
            if !in_panel {
                self.say(Voice::Waiting, "Another addon is still being installed.");
            }
            return;
        }
        let Some(install) = self.install.get_untracked() else {
            return;
        };
        if link.is_empty() {
            return;
        }
        let keys = self.keys.get_untracked();
        let channel = self.channel.get_untracked();
        let tracked = self.tracked.get_untracked();
        let key = install.key();
        let into = install.clone();
        batch(|| {
            self.installing.set(true);
            self.install_failed.set(None);
        });
        if !in_panel {
            self.say(Voice::Waiting, "Installing the addon…");
        }
        self.job(
            move || ops::install_link(&install, &link, &keys, &tracked, channel),
            move |added| {
                self.installing.set(false);
                let added = match added {
                    Ok(added) => added,
                    Err(why) if in_panel => {
                        self.install_failed.set(Some(why));
                        return;
                    }
                    Err(why) => {
                        self.say(Voice::Failed, why);
                        return;
                    }
                };
                let said = format!("Installed {} {}.", added.id, added.latest.version);
                if self.keep_added(&key, &added) {
                    self.want_needed(&into, &added.latest);
                    batch(|| {
                        self.selected.set(Some(added.id));
                        if in_panel {
                            self.link.set(String::new());
                        }
                    });
                    self.scan();
                }
                self.say(Voice::Passed, said);
            },
        );
    }

    /// Keeps `added`, installed in the install `key`: in storage, and in
    /// the signals while that install is shown. Whether it is.
    fn keep_added(self, key: &str, added: &ops::Added) -> bool {
        let ops::Added {
            id,
            tracked,
            latest,
        } = added;
        storage::update_tracked(key, |held| {
            held.insert(id.clone(), tracked.clone());
        });
        if self.install_key().as_deref() != Some(key) {
            return false;
        }
        batch(|| {
            self.tracked.update(|held| {
                Arc::make_mut(held).insert(id.clone(), tracked.clone());
            });
            self.checks.update(|checks| {
                Rc::make_mut(checks).insert(id.clone(), Check::UpToDate(Box::new(latest.clone())));
            });
        });
        true
    }

    // ----- installs by id ----------------------------------------------

    /// Whether an addon of `sources` is installed, kept, or taken into the
    /// run of installs by id (tracked).
    fn has(self, sources: &Sources) -> bool {
        self.addons
            .with(|addons| addons.iter().any(|addon| addon.sources.shares(sources)))
            || self
                .tracked
                .with(|tracked| tracked.values().any(|held| held.sources.shares(sources)))
            || self.batch.with(|batch| {
                batch
                    .as_ref()
                    .is_some_and(|batch| batch.seen.iter().any(|seen| seen.shares(sources)))
            })
    }

    /// Puts the addons of `wanted` that are not had yet in line, in the
    /// run of installs by id (started if none runs). How many it took.
    fn want(self, wanted: Vec<Wanted>) -> usize {
        let mut taken: Vec<Wanted> = Vec::new();
        for one in wanted {
            let had = untracked(|| self.has(&one.sources))
                || taken.iter().any(|held| held.sources.shares(&one.sources));
            if !had {
                taken.push(one);
            }
        }
        let count = taken.len();
        if count == 0 {
            return 0;
        }
        self.batch.update(|batch| {
            let batch = batch.get_or_insert_with(Batch::default);
            batch.total += count;
            batch
                .seen
                .extend(taken.iter().map(|one| one.sources.clone()));
        });
        self.wanted.with(|queue| queue.extend(taken));
        self.pump_wanted();
        count
    }

    /// Starts the installs by id in line, while fewer than the most run.
    fn pump_wanted(self) {
        while self.adding.get() < MAX_PARALLEL_UPDATES {
            let Some(wanted) = self.wanted.with(VecDeque::pop_front) else {
                break;
            };
            let turn = self.stage_turn.with(|turn| {
                *turn += 1;
                *turn
            });
            self.adding.with(|adding| *adding += 1);
            let keys = self.keys.get_untracked();
            let channel = self.channel.get_untracked();
            let key = wanted.install.key();
            let tracked = if self.install_key().as_deref() == Some(&key) {
                self.tracked.get_untracked()
            } else {
                Arc::new(storage::load_tracked(&key))
            };
            let (install, sources) = (wanted.install.clone(), wanted.sources.clone());
            self.job(
                move || {
                    let stage = format!("id-{turn}");
                    ops::install_id(&install, &sources, &keys, &tracked, channel, &stage)
                },
                move |added| self.added_by_id(wanted, added),
            );
        }
    }

    /// Takes in how installing `wanted` went, then starts the next; says
    /// how the run went once all ran.
    fn added_by_id(self, wanted: Wanted, added: Result<ops::Added, String>) {
        self.adding.with(|adding| *adding -= 1);
        let failed = match added {
            Ok(added) => {
                if self.keep_added(&wanted.install.key(), &added) {
                    self.want_needed(&wanted.install, &added.latest);
                }
                None
            }
            Err(why) => Some(format!("{}: {why}", wanted.name)),
        };
        self.batch.update(|batch| {
            if let Some(batch) = batch {
                batch.done += 1;
                match failed {
                    Some(failed) => batch.failed.push(failed),
                    None => batch.installed += 1,
                }
            }
        });
        self.pump_wanted();
        if self.adding.get() == 0 && self.wanted.with(|queue| queue.is_empty()) {
            self.finish_batch();
        }
    }

    /// The CurseForge mods `latest` needs beside it that are not had
    /// (tracked).
    pub(crate) fn missing(self, latest: &Latest) -> Vec<u32> {
        latest
            .requires
            .iter()
            .copied()
            .filter(|&id| {
                !self.has(&Sources {
                    curse: Some(id),
                    ..Sources::default()
                })
            })
            .collect()
    }

    /// Installs into `install` the mods `latest` needs that are missing.
    fn want_needed(self, install: &Install, latest: &Latest) {
        let wanted = untracked(|| self.missing(latest))
            .into_iter()
            .map(|id| Wanted {
                name: format!("CurseForge mod {id}"),
                sources: Sources {
                    curse: Some(id),
                    ..Sources::default()
                },
                install: install.clone(),
            })
            .collect();
        self.want(wanted);
    }

    /// Installs the mods the addon `id`'s newest build needs that are
    /// missing.
    pub(crate) fn install_needed(self, id: &str) {
        let Some(install) = self.install.get_untracked() else {
            return;
        };
        let latest = self.checks.with_untracked(|checks| match checks.get(id) {
            Some(Check::Update(latest) | Check::UpToDate(latest)) => Some(Latest::clone(latest)),
            _ => None,
        });
        if let Some(latest) = latest {
            self.want_needed(&install, &latest);
        }
    }

    /// Ends the run of installs by id: reads the addons again and says how
    /// it went.
    fn finish_batch(self) {
        let Some(batch) = self.batch.get_untracked() else {
            return;
        };
        self.batch.set(None);
        self.scan();
        let (voice, said) = batch.summary();
        self.say(voice, said);
    }

    // ----- addons ------------------------------------------------------

    /// Reads the install's addons again.
    fn scan(self) {
        self.scan_then(false);
    }

    /// Reads the addons again (F5, the bar's check cell) and checks them
    /// for updates.
    pub(crate) fn refresh(self) {
        if let Some(key) = self.install_key() {
            self.not_found
                .with(|not_found| not_found.retain(|(install, _)| *install != key));
        }
        self.scan_then(true);
    }

    /// Reads the addons again, then checks them for updates when `check`,
    /// or when this install was not checked yet this run.
    fn scan_then(self, check: bool) {
        let Some(install) = self.install.get_untracked() else {
            return;
        };
        let turn = self.scan_turn.get_untracked() + 1;
        self.scan_turn.set(turn);
        let tracked = self.tracked.get_untracked();
        let key = install.key();
        self.job(
            move || {
                wow::scan(&install.addons_dir(), install.flavor)
                    .map(|folders| wow::group(folders, &tracked))
            },
            move |read| {
                if self.scan_turn.get_untracked() != turn
                    || self.install_key().as_deref() != Some(&key)
                {
                    return;
                }
                let addons = match read {
                    Ok(addons) => addons,
                    Err(error) => {
                        self.say(
                            Voice::Failed,
                            format!("Unable to read the addons: {error}."),
                        );
                        return;
                    }
                };
                let ids: BTreeSet<String> = addons.iter().map(|addon| addon.id.clone()).collect();
                // Known without asking.
                let ignored: Vec<String> = self.tracked.with_untracked(|tracked| {
                    ids.iter()
                        .filter(|id| tracked.get(*id).is_some_and(|held| held.ignored))
                        .cloned()
                        .collect()
                });
                batch(|| {
                    self.checks.update(|checks| {
                        let checks = Rc::make_mut(checks);
                        checks.retain(|id, _| ids.contains(id));
                        checks.extend(ignored.into_iter().map(|id| (id, Check::Ignored)));
                    });
                    if self
                        .selected
                        .with_untracked(|id| id.as_ref().is_some_and(|id| !ids.contains(id)))
                    {
                        self.selected.set(None);
                    }
                    self.addons.set(Arc::new(addons));
                });
                self.load_changelog();
                let first = !cfg!(test)
                    && self
                        .auto_checked
                        .with_untracked(|done| !done.contains(&key));
                if first {
                    self.auto_checked.update(|done| {
                        done.insert(key);
                    });
                }
                if check || first {
                    self.check();
                }
            },
        );
    }

    /// Asks each addon's site for its newest build.
    pub(crate) fn check(self) {
        if self.checking.get_untracked() {
            return;
        }
        let Some(install) = self.install.get_untracked() else {
            return;
        };
        let addons = self.addons.get_untracked();
        let tracked = self.tracked.get_untracked();
        let keys = self.keys.get_untracked();
        let channel = self.channel.get_untracked();
        let key = install.key();
        let skip: BTreeSet<String> = self.not_found.with(|not_found| {
            not_found
                .iter()
                .filter(|(install, _)| *install == key)
                .map(|(_, id)| id.clone())
                .collect()
        });
        self.checking.set(true);
        self.job(
            move || {
                // CurseForge off, or no way to ask it: not a run.
                let found = source::can_identify(&keys)
                    .then(|| {
                        source::identify(&install.addons_dir(), &addons, &tracked, &keys, &skip)
                            .map_err(|why| log::warn!("618wow: unable to recognise addons: {why}"))
                            .ok()
                    })
                    .flatten();
                let (addons, tracked) = match found.as_deref() {
                    Some(found) if !found.is_empty() => {
                        let (addons, tracked) = source::adopted(&addons, &tracked, found);
                        (Arc::new(addons), Arc::new(tracked))
                    }
                    _ => (addons, tracked),
                };
                let discovered =
                    source::discover(&addons, &tracked, install.flavor, &keys, channel);
                let checks = if discovered.is_empty() {
                    source::check(&addons, &tracked, install.flavor, &keys, channel)
                } else {
                    let (addons, tracked) = source::adopted(&addons, &tracked, &discovered);
                    source::check(&addons, &tracked, install.flavor, &keys, channel)
                };
                (found, discovered, checks)
            },
            move |(found, discovered, checks)| {
                self.checking.set(false);
                let recognised = found.as_ref().map_or(0, Vec::len);
                let elsewhere = discovered
                    .iter()
                    .filter(|(_, entry)| {
                        entry.sources.github.is_some() || entry.sources.wowi.is_some()
                    })
                    .count();
                let mut taken: Vec<(String, Tracked)> = found.clone().unwrap_or_default();
                taken.extend(discovered);
                if !taken.is_empty() {
                    storage::update_tracked(&key, |held| held.extend(taken.iter().cloned()));
                }
                if self.install_key().as_deref() != Some(&key) {
                    return;
                }
                if found.is_some() || !taken.is_empty() {
                    self.take_in(&key, &taken);
                }
                let updates = checks
                    .iter()
                    .any(|(_, check)| matches!(check, Check::Update(_)));
                let fine = checks
                    .iter()
                    .any(|(_, check)| matches!(check, Check::UpToDate(_)));
                let checkable = checks
                    .iter()
                    .filter(|(_, check)| !matches!(check, Check::Unavailable(_) | Check::Ignored))
                    .count();
                let failed: Vec<&String> = checks
                    .iter()
                    .filter_map(|(_, check)| match check {
                        Check::Failed(why) => Some(why),
                        _ => None,
                    })
                    .collect();
                if !failed.is_empty() && failed.len() == checkable {
                    self.say(Voice::Failed, failed[0].clone());
                } else if recognised > 0 {
                    self.say(
                        Voice::Passed,
                        format!("Recognised {} on CurseForge.", counted(recognised, "addon")),
                    );
                } else if elsewhere > 0 {
                    self.say(
                        Voice::Passed,
                        format!(
                            "Found {} on GitHub or WoWInterface.",
                            counted(elsewhere, "addon")
                        ),
                    );
                } else if !updates && failed.is_empty() && fine {
                    self.say(Voice::Passed, "Everything is up to date.");
                }
                self.checks.update(|held| Rc::make_mut(held).extend(checks));
                self.load_changelog();
            },
        );
    }

    /// Takes in what CurseForge recognised in the install `key` (shown) by
    /// fingerprint, and notes the addons it did not know.
    fn take_in(self, key: &str, found: &[(String, Tracked)]) {
        let mut regroup = false;
        if !found.is_empty() {
            batch(|| {
                self.tracked
                    .update(|held| Arc::make_mut(held).extend(found.iter().cloned()));
                self.addons.update(|addons| {
                    for addon in Arc::make_mut(addons) {
                        let Some((_, entry)) = found.iter().find(|(id, _)| *id == addon.id) else {
                            continue;
                        };
                        regroup |= entry.folders != addon.folders;
                        addon.sources =
                            entry.sources.clone().or(std::mem::take(&mut addon.sources));
                    }
                });
            });
        }
        let keys = self.keys.get_untracked();
        let unknown: Vec<(String, String)> = self.tracked.with_untracked(|tracked| {
            self.addons.with_untracked(|addons| {
                addons
                    .iter()
                    .filter(|addon| source::unknown(addon, tracked.get(&addon.id), &keys))
                    .map(|addon| (key.to_owned(), addon.id.clone()))
                    .collect()
            })
        });
        self.not_found.with(|not_found| not_found.extend(unknown));
        if regroup {
            self.scan();
        }
    }

    /// The addon `id`'s check, when it says there is an update the app can
    /// install (tracked).
    pub(crate) fn update_of(self, id: &str) -> Option<Latest> {
        self.checks.with(|checks| match checks.get(id) {
            Some(Check::Update(latest)) if latest.download_url.is_some() => {
                Some(Latest::clone(latest))
            }
            _ => None,
        })
    }

    /// The addon `id`'s build, when it is up to date and the app can
    /// install it again (tracked).
    pub(crate) fn repair_of(self, id: &str) -> Option<Latest> {
        self.checks.with(|checks| match checks.get(id) {
            Some(Check::UpToDate(latest)) if latest.download_url.is_some() => {
                Some(Latest::clone(latest))
            }
            _ => None,
        })
    }

    /// Updates the addon `id`.
    pub(crate) fn update(self, id: &str) {
        if let Some(latest) = untracked(|| self.update_of(id)) {
            self.enqueue(vec![Queued {
                id: id.to_owned(),
                latest,
                repair: false,
            }]);
        }
    }

    /// Downloads the addon `id`'s build again over its folders.
    pub(crate) fn reinstall(self, id: &str) {
        if let Some(latest) = untracked(|| self.repair_of(id)) {
            self.enqueue(vec![Queued {
                id: id.to_owned(),
                latest,
                repair: true,
            }]);
        }
    }

    /// Updates every addon there is an update of.
    pub(crate) fn update_all(self) {
        let builds = self.checks.with_untracked(|checks| {
            checks
                .iter()
                .filter_map(|(id, check)| match check {
                    Check::Update(latest) if latest.download_url.is_some() => Some(Queued {
                        id: id.clone(),
                        latest: Latest::clone(latest),
                        repair: false,
                    }),
                    _ => None,
                })
                .collect()
        });
        self.enqueue(builds);
    }

    /// Puts `builds` in line, but those of addons already in line.
    fn enqueue(self, builds: Vec<Queued>) {
        let builds: Vec<Queued> = self.updating.with_untracked(|updating| {
            builds
                .into_iter()
                .filter(|build| !updating.contains(&build.id))
                .collect()
        });
        if builds.is_empty() {
            return;
        }
        self.updating
            .update(|updating| updating.extend(builds.iter().map(|build| build.id.clone())));
        self.queue.with(|queue| queue.extend(builds));
        self.pump();
    }

    /// Starts the builds in line, while fewer than the most run. Once all
    /// ran, reads the addons again and says how it went.
    fn pump(self) {
        let Some(install) = self.install.get_untracked() else {
            return;
        };
        while self.running.get_untracked() < MAX_PARALLEL_UPDATES {
            let Some(queued) = self.queue.with(VecDeque::pop_front) else {
                break;
            };
            let Some(addon) = self.addon(&queued.id) else {
                self.updating.update(|updating| {
                    updating.remove(&queued.id);
                });
                continue;
            };
            let held = self
                .tracked
                .with_untracked(|held| held.get(&queued.id).cloned());
            self.running.update(|running| *running += 1);
            let (install, key) = (install.clone(), install.key());
            let wanted = queued.latest.clone();
            self.job(
                move || ops::update(&install, &addon, held.as_ref(), &wanted),
                move |installed| self.installed(&key, queued, installed),
            );
        }
    }

    /// Takes in how installing `queued` over its addon of the install
    /// `key` went, then starts the next.
    fn installed(self, key: &str, queued: Queued, installed: Result<Tracked, String>) {
        let Queued { id, latest, repair } = queued;
        self.running.update(|running| *running -= 1);
        let shown = self.install_key().as_deref() == Some(key);
        match installed {
            Ok(tracked) => {
                storage::update_tracked(key, |held| {
                    held.insert(id.clone(), tracked.clone());
                });
                if shown {
                    batch(|| {
                        self.tracked
                            .update(|held| drop(Arc::make_mut(held).insert(id.clone(), tracked)));
                        self.checks.update(|checks| {
                            Rc::make_mut(checks)
                                .insert(id.clone(), Check::UpToDate(Box::new(latest)));
                        });
                    });
                }
                self.tally.with(|tally| {
                    if repair {
                        tally.reinstalled += 1;
                    } else {
                        tally.updated += 1;
                    }
                });
            }
            Err(why) => {
                let said = if repair {
                    format!("Reinstall failed: {why}")
                } else {
                    format!("Update failed: {why}")
                };
                if shown {
                    self.checks.update(|checks| {
                        Rc::make_mut(checks).insert(id.clone(), Check::Failed(said.clone()));
                    });
                }
                self.tally.with(|tally| tally.failed += 1);
                self.say(Voice::Failed, said);
            }
        }
        self.updating.update(|updating| {
            updating.remove(&id);
        });
        self.pump();
        let done = self.running.get_untracked() == 0 && self.queue.with(|queue| queue.is_empty());
        if done {
            let tally = self.tally.replace(Tally::default());
            self.scan();
            if tally.failed == 0 {
                let said: Vec<String> = [
                    ("Updated", tally.updated),
                    ("Reinstalled", tally.reinstalled),
                ]
                .into_iter()
                .filter(|(_, count)| *count > 0)
                .map(|(done, count)| format!("{done} {}.", counted(count, "addon")))
                .collect();
                if !said.is_empty() {
                    self.say(Voice::Passed, said.join(" "));
                }
            }
        }
    }

    /// Asks to remove the addon `id`, in the detail region.
    pub(crate) fn ask_remove(self, id: &str) {
        self.removing.set(Some(id.to_owned()));
    }

    /// Removes the addon asked about when `confirmed`; forgets the question
    /// either way.
    pub(crate) fn answer_remove(self, confirmed: bool) {
        let Some(id) = self.removing.get_untracked() else {
            return;
        };
        let (Some(install), Some(addon)) = (self.install.get_untracked(), self.addon(&id)) else {
            self.removing.set(None);
            return;
        };
        if !confirmed {
            self.removing.set(None);
            return;
        }
        let (addons_dir, key) = (install.addons_dir(), install.key());
        let folders = addon.folders.clone();
        self.job(
            move || installer::remove(&addons_dir, &folders),
            move |removed| {
                self.removing.set(None);
                match removed {
                    Ok(()) => {
                        storage::update_tracked(&key, |held| drop(held.remove(&addon.id)));
                        if self.install_key().as_deref() == Some(&key) {
                            batch(|| {
                                self.tracked
                                    .update(|held| drop(Arc::make_mut(held).remove(&addon.id)));
                                self.checks
                                    .update(|checks| drop(Rc::make_mut(checks).remove(&addon.id)));
                            });
                        }
                        self.scan();
                        self.say(Voice::Passed, format!("Removed {}.", addon.name));
                    }
                    Err(why) => {
                        self.scan();
                        self.say(Voice::Failed, why);
                    }
                }
            },
        );
    }

    /// The names of the other addons that need one of the addon `id`'s
    /// folders (tracked).
    pub(crate) fn needed_by(self, id: &str) -> Vec<String> {
        self.addons.with(|addons| {
            let Some(addon) = addons.iter().find(|addon| addon.id == id) else {
                return Vec::new();
            };
            addons
                .iter()
                .filter(|other| {
                    other.id != id
                        && other.deps.iter().any(|dep| {
                            addon
                                .folders
                                .iter()
                                .any(|folder| folder.eq_ignore_ascii_case(dep))
                        })
                })
                .map(|other| other.name.clone())
                .collect()
        })
    }

    /// The addon `id` of the install shown.
    pub(crate) fn addon(self, id: &str) -> Option<Addon> {
        self.addons
            .with_untracked(|addons| addons.iter().find(|addon| addon.id == id).cloned())
    }

    /// Changes what is kept about the addon `id` with `change`, here and in
    /// storage; an entry that says nothing any more goes.
    fn change_tracked(self, id: &str, change: impl FnOnce(&mut Tracked)) {
        let (Some(key), Some(addon)) = (self.install_key(), self.addon(id)) else {
            return;
        };
        let mut entry = self
            .tracked
            .with_untracked(|held| held.get(id).cloned())
            .unwrap_or_else(|| Tracked {
                // Pins the grouping as it is shown.
                folders: addon.folders.clone(),
                ..Tracked::default()
            });
        change(&mut entry);
        let blank = entry.is_blank();
        storage::update_tracked(&key, |held| {
            if blank {
                held.remove(id);
            } else {
                held.insert(id.to_owned(), entry.clone());
            }
        });
        self.tracked.update(|held| {
            let held = Arc::make_mut(held);
            if blank {
                held.remove(id);
            } else {
                held.insert(id.to_owned(), entry);
            }
        });
    }

    /// Whether the addon `id` is ignored (tracked).
    pub(crate) fn ignored(self, id: &str) -> bool {
        self.tracked
            .with(|tracked| tracked.get(id).is_some_and(|held| held.ignored))
    }

    /// Sets the addon `id` aside from update checks, or takes it back in.
    pub(crate) fn set_ignored(self, id: &str, ignored: bool) {
        self.change_tracked(id, |held| held.ignored = ignored);
        if ignored {
            self.checks.update(|checks| {
                Rc::make_mut(checks).insert(id.to_owned(), Check::Ignored);
            });
        } else {
            self.checks
                .update(|checks| drop(Rc::make_mut(checks).remove(id)));
            self.check();
        }
    }

    /// Shows `tab` in the addon region.
    pub(crate) fn show(self, tab: Tab) {
        self.tab.set(tab);
    }

    /// Shows the addon `id` in the detail region.
    pub(crate) fn select(self, id: &str) {
        self.selected.set(Some(id.to_owned()));
        if self
            .removing
            .with_untracked(|removing| removing.as_deref() != Some(id))
        {
            self.removing.set(None);
        }
        self.load_changelog();
    }

    /// Reads the notes on the selected addon's newest build, once a check
    /// found it; forgets them while there is none.
    fn load_changelog(self) {
        let wanted = self.selected.get_untracked().and_then(|id| {
            let latest = self.checks.with_untracked(|checks| match checks.get(&id) {
                Some(Check::Update(latest) | Check::UpToDate(latest)) => {
                    Some(Latest::clone(latest))
                }
                _ => None,
            })?;
            Some((self.addon(&id)?, latest))
        });
        let Some((addon, latest)) = wanted else {
            self.changelog.set(None);
            return;
        };
        let is_it = {
            let (id, version) = (addon.id.clone(), latest.version.clone());
            move |held: &Option<Changelog>| {
                held.as_ref()
                    .is_some_and(|held| held.id == id && held.version == version)
            }
        };
        if self.changelog.with_untracked(&is_it) {
            return;
        }
        self.changelog.set(Some(Changelog {
            id: addon.id.clone(),
            version: latest.version.clone(),
            text: None,
        }));
        let keys = self.keys.get_untracked();
        let (id, version) = (addon.id.clone(), latest.version.clone());
        self.job(
            move || source::changelog(&addon, &latest, &keys),
            move |read| {
                if !self.changelog.with_untracked(&is_it) {
                    return;
                }
                let text = read.unwrap_or_else(|why| {
                    log::warn!("618wow: unable to read the changelog of {id}: {why}");
                    String::new()
                });
                self.changelog.set(Some(Changelog {
                    id,
                    version,
                    text: Some(text),
                }));
            },
        );
    }

    /// The addons `tab` lists, as indexes into `addons`: those whose name
    /// or a folder holds the search; on Updates, those with an update. In
    /// the order of [`Store::sort`].
    pub(crate) fn shown(self, tab: Tab) -> Memo<Rc<Vec<usize>>> {
        computed(move || {
            let query = self.query.with(|query| query.trim().to_lowercase());
            let checks = self.checks.get();
            let sort = self.sort.get();
            self.addons.with(|addons| {
                let mut shown: Vec<usize> = addons
                    .iter()
                    .enumerate()
                    .filter(|(_, addon)| {
                        query.is_empty()
                            || addon.name.to_lowercase().contains(&query)
                            || addon
                                .folders
                                .iter()
                                .any(|folder| folder.to_lowercase().contains(&query))
                    })
                    .filter(|(_, addon)| {
                        tab == Tab::Installed
                            || matches!(checks.get(&addon.id), Some(Check::Update(_)))
                    })
                    .map(|(at, _)| at)
                    .collect();
                order(&mut shown, addons, sort, &checks, |addon| {
                    self.source_of(addon).ok()
                });
                Rc::new(shown)
            })
        })
    }

    /// Sorts the addon lists by `by`; by it again, the other way.
    pub(crate) fn sort_by(self, by: SortBy) {
        let held = self.sort.get_untracked();
        let sort = Sort {
            by,
            descending: held.by == by && !held.descending,
        };
        storage::update_settings(|settings| settings.sort = sort);
        self.sort.set(sort);
    }

    /// The site the addon `id` is updated from (tracked).
    pub(crate) fn source_of(self, addon: &Addon) -> Result<SourceKind, String> {
        let keys = self.keys.get();
        self.tracked
            .with(|tracked| source::source_of(addon, tracked.get(&addon.id), &keys))
    }

    /// The web page of the addon `id`, once its site was asked (tracked).
    pub(crate) fn page_of(self, id: &str) -> Option<String> {
        self.checks.with(|checks| match checks.get(id) {
            Some(Check::Update(latest) | Check::UpToDate(latest)) => latest.page_url.clone(),
            _ => None,
        })
    }

    /// Opens the addon `id`'s web page.
    pub(crate) fn open_page(self, id: &str) {
        if let Some(url) = untracked(|| self.page_of(id)) {
            drop(open_url(url));
        }
    }

    /// Shows the addon `id`'s folder in the file manager.
    pub(crate) fn open_folder(self, id: &str) {
        if let Some(install) = self.install.get_untracked() {
            drop(reveal_path(install.addons_dir().join(id)));
        }
    }

    // ----- settings backups --------------------------------------------

    /// Reads the install's settings backups again.
    pub(crate) fn load_backups(self) {
        let Some(install) = self.install.get_untracked() else {
            return;
        };
        let key = install.key();
        self.job(
            move || backup::list(&install.flavor_dir()),
            move |backups| {
                if self.install_key().as_deref() == Some(&key) {
                    self.backups.set(Arc::new(backups));
                }
            },
        );
    }

    /// Backs up the install's settings folder.
    pub(crate) fn back_up(self) {
        if self.backup_busy.with_untracked(Option::is_some) {
            return;
        }
        let Some(install) = self.install.get_untracked() else {
            return;
        };
        self.backup_busy.set(Some("Backing up the settings…"));
        self.job(
            move || backup::make(&install.flavor_dir(), &backup::stamp()),
            move |made| {
                self.backup_busy.set(None);
                match made {
                    Ok(made) => {
                        self.say(Voice::Passed, format!("Settings backed up: {}.", made.name));
                    }
                    Err(why) => self.say(Voice::Failed, why),
                }
                self.load_backups();
            },
        );
    }

    /// Asks to restore the backup `name`, in its row.
    pub(crate) fn ask_restore(self, name: &str) {
        self.restoring.set(Some(name.to_owned()));
    }

    /// Restores the backup asked about when `confirmed`; forgets the
    /// question either way.
    pub(crate) fn answer_restore(self, confirmed: bool) {
        if !confirmed {
            self.restoring.set(None);
            return;
        }
        if self.backup_busy.with_untracked(Option::is_some) {
            return;
        }
        let Some(install) = self.install.get_untracked() else {
            return;
        };
        let Some(name) = self.restoring.get_untracked() else {
            return;
        };
        let Some(path) = self.backups.with_untracked(|backups| {
            backups
                .iter()
                .find(|backup| backup.name == name)
                .map(|backup| backup.path.clone())
        }) else {
            self.restoring.set(None);
            return;
        };
        self.backup_busy.set(Some("Restoring the settings…"));
        self.job(
            move || backup::restore(&install.flavor_dir(), &path, &backup::stamp()),
            move |restored| {
                batch(|| {
                    self.backup_busy.set(None);
                    self.restoring.set(None);
                });
                match restored {
                    Ok(()) => self.say(Voice::Passed, format!("Settings restored from {name}.")),
                    Err(why) => self.say(Voice::Failed, why),
                }
                self.load_backups();
            },
        );
    }

    /// Shows the install's backups folder in the file manager.
    pub(crate) fn open_backups(self) {
        if let Some(install) = self.install.get_untracked() {
            drop(reveal_path(backup::dir(&install.flavor_dir())));
        }
    }

    // ----- the list ----------------------------------------------------

    /// The install shown, and its addon list as JSON: every addon, or the
    /// ones of `only`; and how many it names.
    fn list_of(self, only: Option<&BTreeSet<String>>) -> Option<(Install, String, usize)> {
        let install = self.install.get_untracked()?;
        let (list, count) = self.addons.with_untracked(|addons| {
            let listed = || {
                addons
                    .iter()
                    .filter(|addon| only.is_none_or(|only| only.contains(&addon.id)))
            };
            (wow::json(install.flavor, listed()), listed().count())
        });
        Some((install, list, count))
    }

    /// What the strip says once the list of `count` addons was `done`
    /// (`copied`, `saved`): of them all, or of `only`.
    fn listed_said(only: bool, done: &str, count: usize) -> String {
        if only {
            format!("{} {done}.", counted(count, "addon"))
        } else {
            format!("Addon list {done}.")
        }
    }

    /// Puts the addon list on the clipboard: every addon, or the ones of
    /// `only`.
    pub(crate) fn copy_list(self, only: Option<&BTreeSet<String>>) {
        let Some((_, list, count)) = self.list_of(only) else {
            return;
        };
        let said = Self::listed_said(only.is_some(), "copied", count);
        let written = set_clipboard_text(list);
        self.owner.run(|| {
            spawn(async move {
                if written.await == ClipboardWrite::Failed {
                    self.say(Voice::Failed, "The clipboard refused the list.");
                } else {
                    self.say(Voice::Passed, said);
                }
            });
        });
    }

    /// Saves the addon list where the user chooses: every addon, or the
    /// ones of `only`.
    pub(crate) fn save_list(self, only: Option<&BTreeSet<String>>) {
        let Some((install, list, count)) = self.list_of(only) else {
            return;
        };
        let said = Self::listed_said(only.is_some(), "saved", count);
        let name = exported(&install, "json");
        let dialog = SaveDialog::new().file_name(name);
        self.owner.run(|| {
            spawn(async move {
                match pick_save_path(dialog).await {
                    Ok(Some(path)) => self.job(
                        move || std::fs::write(path, list),
                        move |written| match written {
                            Ok(()) => self.say(Voice::Passed, said),
                            Err(error) => {
                                self.say(
                                    Voice::Failed,
                                    format!("Unable to save the list: {error}."),
                                );
                            }
                        },
                    ),
                    Ok(None) => {}
                    Err(error) => {
                        self.say(
                            Voice::Failed,
                            format!("The save dialog did not open: {error}."),
                        );
                    }
                }
            });
        });
    }

    /// Saves the addons where the user chooses, every one or the ones of
    /// `only`, as a pack: their folders in one zip archive, with what the
    /// app keeps about each.
    pub(crate) fn save_zip(self, only: Option<&BTreeSet<String>>) {
        let Some(install) = self.install.get_untracked() else {
            return;
        };
        let tracked = self.tracked.get_untracked();
        let packed: Pack = self.addons.with_untracked(|addons| {
            addons
                .iter()
                .filter(|addon| only.is_none_or(|only| only.contains(&addon.id)))
                .map(|addon| {
                    let kept = tracked.get(&addon.id).cloned().unwrap_or_default();
                    let kept = Tracked {
                        folders: addon.folders.clone(),
                        ..kept
                    };
                    (addon.id.clone(), kept)
                })
                .collect()
        });
        let addons = counted(packed.len(), "addon");
        let dialog = SaveDialog::new().file_name(exported(&install, "zip"));
        self.owner.run(|| {
            spawn(async move {
                match pick_save_path(dialog).await {
                    Ok(Some(path)) => {
                        self.say(Voice::Waiting, format!("Zipping {addons}…"));
                        self.job(
                            move || pack::write(&install.addons_dir(), &packed, &path),
                            move |written| match written {
                                Ok(()) => self.say(Voice::Passed, format!("{addons} zipped.")),
                                Err(why) => self.say(Voice::Failed, why),
                            },
                        );
                    }
                    Ok(None) => {}
                    Err(error) => {
                        self.say(
                            Voice::Failed,
                            format!("The save dialog did not open: {error}."),
                        );
                    }
                }
            });
        });
    }

    /// Installs the addons of a list file the user picks.
    pub(crate) fn import_file(self) {
        let dialog = OpenDialog::files()
            .title("Import an addon list")
            .button_label("Import")
            .filter(FileFilter::new("Addon list", ["json"]));
        self.owner.run(|| {
            spawn(async move {
                match pick_paths(dialog).await {
                    Ok(picked) => {
                        if let Some(path) = picked.into_iter().flatten().next() {
                            self.job(
                                move || std::fs::read_to_string(path),
                                move |read| match read {
                                    Ok(text) => self.import(text),
                                    Err(error) => self.say(
                                        Voice::Failed,
                                        format!("Unable to read the list: {error}."),
                                    ),
                                },
                            );
                        }
                    }
                    Err(error) => {
                        self.say(
                            Voice::Failed,
                            format!("The open dialog did not open: {error}."),
                        );
                    }
                }
            });
        });
    }

    /// Installs the addons of the list on the clipboard.
    pub(crate) fn import_clipboard(self) {
        self.owner.run(|| {
            spawn(async move {
                let text = clipboard_text().await;
                if text.trim().is_empty() {
                    self.say(Voice::Failed, "The clipboard holds no text.");
                } else {
                    self.import(text);
                }
            });
        });
    }

    /// Installs the addons of the list `text` the install shown lacks,
    /// each its newest build for that install.
    fn import(self, text: String) {
        let Some(install) = self.install.get_untracked() else {
            return;
        };
        if self.batch.with_untracked(Option::is_some) {
            self.say(Voice::Waiting, "Addons are still being installed.");
            return;
        }
        let listed = match wow::read_list(&text) {
            Ok(listed) => listed,
            Err(why) => {
                self.say(Voice::Failed, why);
                return;
            }
        };
        if listed.is_empty() {
            self.say(Voice::Plain, "The list holds no addon.");
            return;
        }
        let (mut skipped, mut unknown, mut wanted) = (0, 0, Vec::new());
        self.addons.with_untracked(|addons| {
            for entry in listed {
                let installed = addons.iter().any(|addon| {
                    addon.sources.shares(&entry.sources)
                        || (!entry.folder.is_empty()
                            && addon
                                .folders
                                .iter()
                                .any(|folder| folder.eq_ignore_ascii_case(&entry.folder)))
                });
                if installed {
                    skipped += 1;
                } else if entry.sources == Sources::default() {
                    unknown += 1;
                } else {
                    let name = if entry.name.is_empty() {
                        entry.folder
                    } else {
                        entry.name
                    };
                    wanted.push(Wanted {
                        name,
                        sources: entry.sources,
                        install: install.clone(),
                    });
                }
            }
        });
        let asked = wanted.len();
        self.batch.set(Some(Batch {
            skipped,
            unknown,
            ..Batch::default()
        }));
        let taken = self.want(wanted);
        self.batch.update(|batch| {
            if let Some(batch) = batch {
                batch.skipped += asked - taken;
            }
        });
        if taken == 0 {
            self.finish_batch();
        }
    }

    // ----- dropped files -----------------------------------------------

    /// Reads what the files dropped on the window hold (`uris`, their
    /// `file:` URLs), and opens their Import panel.
    pub(crate) fn drop_files(self, uris: &[String]) {
        if self.install.with_untracked(Option::is_none) {
            self.entry_failed.set(Some(NO_INSTALL_FOR_FILES.to_owned()));
            return;
        }
        if self.unzipping.get_untracked() {
            self.say(
                Voice::Waiting,
                "The dropped addons are still being installed.",
            );
            return;
        }
        let mut paths: Vec<PathBuf> = Vec::new();
        for path in uris
            .iter()
            .filter_map(|uri| nsh_core::access::file_url_path(uri))
        {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        if paths.is_empty() {
            return;
        }
        self.job(
            move || paths.into_iter().map(Dropped::read).collect::<Vec<_>>(),
            move |dropped| self.dropped.set(Some(Arc::new(dropped))),
        );
    }

    /// Installs the dropped zip archives `zips` in the install shown, one
    /// after another (a later one over an earlier one's folders), then
    /// closes their Import panel and says how it went.
    pub(crate) fn install_dropped(self, zips: Vec<Dropped>) {
        if zips.is_empty() || self.unzipping.get_untracked() {
            return;
        }
        let Some(install) = self.install.get_untracked() else {
            return;
        };
        let tracked = self.tracked.get_untracked();
        let key = install.key();
        self.unzipping.set(true);
        self.job(
            move || {
                zips.into_iter()
                    .map(|zip| {
                        let installed =
                            ops::install_file(&install, &zip.path, &tracked, "zip", zip.pack);
                        (zip.name, installed)
                    })
                    .collect::<Vec<_>>()
            },
            move |results| {
                let mut added = Vec::new();
                let mut run = Batch::default();
                for (name, installed) in results {
                    match installed {
                        Ok(some) => added.extend(some),
                        Err(why) => run.failed.push(format!("{name}: {why}")),
                    }
                }
                run.installed = added.len();
                self.keep_dropped(&key, &added);
                batch(|| {
                    self.unzipping.set(false);
                    self.dropped.set(None);
                });
                let (voice, said) = run.summary();
                self.say(voice, said);
            },
        );
    }

    /// Keeps the addons installed from dropped files in the install `key`
    /// (`added`: id, and what to keep): in storage, and in the signals
    /// while that install is shown, which then reads its addons again.
    fn keep_dropped(self, key: &str, added: &[(String, Tracked)]) {
        if added.is_empty() {
            return;
        }
        storage::update_tracked(key, |held| held.extend(added.iter().cloned()));
        // CurseForge may know them by their new fingerprints.
        self.not_found.with(|not_found| {
            not_found.retain(|(install, id)| {
                install != key || !added.iter().any(|(added, _)| added == id)
            });
        });
        if self.install_key().as_deref() != Some(key) {
            return;
        }
        batch(|| {
            self.tracked
                .update(|held| Arc::make_mut(held).extend(added.iter().cloned()));
            // What a site said of them was of the folders they replaced.
            self.checks.update(|checks| {
                let checks = Rc::make_mut(checks);
                for (id, _) in added {
                    checks.remove(id);
                }
            });
            if let [(id, _)] = added {
                self.selected.set(Some(id.clone()));
            }
        });
        self.scan();
    }

    // ----- the app's own updates -------------------------------------

    /// Asks the app's GitHub Releases for a newer 618wow (`nsh.json`'s
    /// `"updater"`) and offers it in NSH's prompt. `quiet`: the check at
    /// launch, which shows nothing unless there is one. A build `nsh
    /// package` did not make (`cargo run`, tests) has nothing to check.
    pub(crate) fn check_app_update(self, quiet: bool) {
        self.owner.run(|| {
            spawn(prompt_for_update(
                UpdatePromptOptions::default().quiet(quiet),
            ));
        });
    }

    // ----- settings ----------------------------------------------------

    /// Makes `channel` the one of the addons that name none of their own,
    /// and checks again with it.
    pub(crate) fn set_channel(self, channel: Channel) {
        if self.channel.get_untracked() == channel {
            return;
        }
        storage::update_settings(|settings| settings.channel = channel);
        self.channel.set(channel);
        self.check();
    }

    /// The channel the addon `id` names of its own (tracked).
    pub(crate) fn channel_of(self, id: &str) -> Option<Channel> {
        self.tracked
            .with(|tracked| tracked.get(id).and_then(|held| held.channel))
    }

    /// Gives the addon `id` a channel of its own, or the default back
    /// (`None`), and checks again.
    pub(crate) fn set_addon_channel(self, id: &str, channel: Option<Channel>) {
        if untracked(|| self.channel_of(id)) == channel {
            return;
        }
        self.change_tracked(id, |held| held.channel = channel);
        self.checks
            .update(|checks| drop(Rc::make_mut(checks).remove(id)));
        self.check();
    }

    /// The sites the addon can be updated from, in order (tracked).
    pub(crate) fn sites_of(self, addon: &Addon) -> Vec<SourceKind> {
        self.keys.with(|keys| source::usable(&addon.sources, keys))
    }

    /// The site the addon is updated from where the user chooses none
    /// (tracked).
    pub(crate) fn default_source_of(self, addon: &Addon) -> Option<SourceKind> {
        let keys = self.keys.get();
        self.tracked.with(|tracked| {
            let installed = tracked
                .get(&addon.id)
                .and_then(|held| held.installed.as_ref())
                .map(|installed| installed.source);
            source::pick(&addon.sources, None, installed, &keys).ok()
        })
    }

    /// The site the user chose for the addon `id` (tracked).
    pub(crate) fn source_choice_of(self, id: &str) -> Option<SourceKind> {
        self.tracked
            .with(|tracked| tracked.get(id).and_then(|held| held.source))
    }

    /// Has the addon `id` updated from `source`, or from its default site
    /// (`None`), and checks again.
    pub(crate) fn set_addon_source(self, id: &str, source: Option<SourceKind>) {
        if untracked(|| self.source_choice_of(id)) == source {
            return;
        }
        self.change_tracked(id, |held| held.source = source);
        self.checks
            .update(|checks| drop(Rc::make_mut(checks).remove(id)));
        self.check();
    }

    /// Keeps the user's keys to the sites, and checks again with them.
    pub(crate) fn set_keys(self, keys: Keys) {
        let mut off = keys.off;
        off.sort();
        off.dedup();
        let keys = Keys {
            curseforge: keys.curseforge.trim().to_owned(),
            github: keys.github.trim().to_owned(),
            wago: keys.wago.trim().to_owned(),
            off,
        };
        if self.keys.with_untracked(|held| *held == keys) {
            return;
        }
        storage::update_settings(|settings| {
            settings.curseforge_key.clone_from(&keys.curseforge);
            settings.github_token.clone_from(&keys.github);
            settings.wago_key.clone_from(&keys.wago);
            settings.sites_off.clone_from(&keys.off);
        });
        self.keys.set(keys);
        self.check();
    }

    /// Turns the site `kind` on or off for checks and updates, and checks
    /// again.
    pub(crate) fn set_site(self, kind: SourceKind, on: bool) {
        let mut keys = self.keys.get_untracked();
        keys.off.retain(|off| *off != kind);
        if !on {
            keys.off.push(kind);
        }
        self.set_keys(keys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_of_installs_says_only_what_happened() {
        let batch = |installed, skipped, unknown, failed: &[&str]| Batch {
            installed,
            skipped,
            unknown,
            failed: failed.iter().map(|why| (*why).to_owned()).collect(),
            ..Batch::default()
        };
        assert_eq!(
            batch(2, 0, 0, &[]).summary(),
            (Voice::Passed, "Installed 2 addons.".to_owned())
        );
        assert_eq!(
            batch(0, 0, 0, &[]).summary(),
            (Voice::Passed, "Installed 0 addons.".to_owned())
        );
        assert_eq!(
            batch(1, 3, 1, &[]).summary(),
            (
                Voice::Plain,
                "Installed 1 addon. 3 already installed. 1 without a known site.".to_owned()
            )
        );
        assert_eq!(
            batch(0, 1, 0, &["A: No.", "B: Gone."]).summary(),
            (
                Voice::Failed,
                "1 already installed. 2 failed: A: No.; B: Gone.".to_owned()
            )
        );
    }

    #[test]
    fn the_lists_sort_by_a_column_and_keep_name_order_among_equals() {
        let addon = |id: &str| Addon {
            id: id.to_owned(),
            name: id.to_owned(),
            version: String::new(),
            author: String::new(),
            notes: String::new(),
            folders: vec![id.to_owned()],
            interfaces: Vec::new(),
            sources: Sources::default(),
            deps: Vec::new(),
        };
        let addons = ["A", "B", "C", "D"].map(addon);
        let latest = Box::new(Latest {
            source: SourceKind::Tukui,
            version: "1".to_owned(),
            file_id: None,
            file_name: String::new(),
            download_url: None,
            page_url: None,
            changelog: None,
            requires: Vec::new(),
        });
        let checks = BTreeMap::from([
            ("A".to_owned(), Check::UpToDate(latest.clone())),
            ("B".to_owned(), Check::Update(latest.clone())),
            ("C".to_owned(), Check::UpToDate(latest)),
        ]);
        let sorted = |by, descending| {
            let mut shown = vec![0, 1, 2, 3];
            order(
                &mut shown,
                &addons,
                Sort { by, descending },
                &checks,
                |_| None,
            );
            shown
        };
        assert_eq!(sorted(SortBy::Latest, false), [1, 0, 2, 3]);
        assert_eq!(sorted(SortBy::Latest, true), [3, 0, 2, 1]);
        assert_eq!(sorted(SortBy::Name, true), [3, 2, 1, 0]);
        assert_eq!(sorted(SortBy::Name, false), [0, 1, 2, 3]);
    }
}

//! The app's state, and everything that changes it.
//!
//! One [`Store`] is made by the shell and handed to every view (it is
//! `Copy`). Its fields are signals: a view reads the ones it shows and is
//! drawn again when they change. Its methods are what the user can do;
//! each runs its disk and network work off the UI thread ([`Store::job`])
//! and writes the answer back into the signals. What it does to an install
//! is [`ops`]'s, which the command line shares.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use nsh_core::{
    element::Owner,
    file_dialog::{OpenDialog, SaveDialog},
    prelude::*,
};

use crate::{
    backup::{self, Backup},
    installer, ops,
    source::{self, Channel, Check, Keys, Latest, SourceKind},
    storage,
    theme::ActiveTheme,
    ui::Voice,
    wow::{self, Addon, Install, Tracked},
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
    failed: usize,
}

/// The folder named on the command line (`618wow <folder>`), whose install
/// opens instead of the one open last. Never saved.
fn asked_for() -> Option<PathBuf> {
    if cfg!(test) {
        // A test binary's arguments are its filters.
        return None;
    }
    std::env::args_os().nth(1).map(PathBuf::from)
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
    /// The settings backups of the install shown, the newest first; what
    /// is being done with them; the one whose restoring waits for its
    /// confirmation, by name.
    pub backups: Signal<Arc<Vec<Backup>>>,
    pub backup_busy: Signal<Option<&'static str>>,
    pub restoring: Signal<Option<String>>,
    /// The notes on the selected addon's newest build, once asked for.
    pub changelog: Signal<Option<Changelog>>,

    /// The updates waiting for their turn, and how many run.
    queue: Stored<VecDeque<String>>,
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
            }),
            channel: signal(settings.channel),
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
                if let Some(install) = open {
                    self.open_install(install);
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
        if self.installing.get_untracked() {
            return;
        }
        let link = self.link.with_untracked(|link| link.trim().to_owned());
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
        batch(|| {
            self.installing.set(true);
            self.install_failed.set(None);
        });
        self.job(
            move || ops::install_link(&install, &link, &keys, &tracked, channel),
            move |added| {
                self.installing.set(false);
                let added = match added {
                    Ok(added) => added,
                    Err(why) => {
                        self.install_failed.set(Some(why));
                        return;
                    }
                };
                let ops::Added {
                    id,
                    tracked,
                    latest,
                } = added;
                storage::update_tracked(&key, |held| {
                    held.insert(id.clone(), tracked.clone());
                });
                if self.install_key().as_deref() != Some(&key) {
                    return;
                }
                let said = format!("Installed {id} {}.", latest.version);
                batch(|| {
                    self.tracked
                        .update(|held| drop(Arc::make_mut(held).insert(id.clone(), tracked)));
                    self.checks.update(|checks| {
                        Rc::make_mut(checks).insert(id.clone(), Check::UpToDate(Box::new(latest)));
                    });
                    self.selected.set(Some(id));
                    self.link.set(String::new());
                });
                self.scan();
                self.say(Voice::Passed, said);
            },
        );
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
                // Without a key nothing is asked: not a run.
                let found = (!keys.curseforge.is_empty())
                    .then(|| {
                        source::identify(&install.addons_dir(), &addons, &tracked, &keys, &skip)
                            .map_err(|why| log::warn!("618wow: unable to recognise addons: {why}"))
                            .ok()
                    })
                    .flatten();
                let checks = match found.as_deref() {
                    Some(found) if !found.is_empty() => {
                        let (addons, tracked) = source::adopted(&addons, &tracked, found);
                        source::check(&addons, &tracked, install.flavor, &keys, channel)
                    }
                    _ => source::check(&addons, &tracked, install.flavor, &keys, channel),
                };
                (found, checks)
            },
            move |(found, checks)| {
                self.checking.set(false);
                let recognised = found.as_ref().map_or(0, Vec::len);
                if let Some(found) = found.as_ref().filter(|found| !found.is_empty()) {
                    storage::update_tracked(&key, |held| held.extend(found.iter().cloned()));
                }
                if self.install_key().as_deref() != Some(&key) {
                    return;
                }
                if let Some(found) = &found {
                    self.take_in(&key, found);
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

    /// Updates the addon `id`.
    pub(crate) fn update(self, id: &str) {
        self.enqueue(vec![id.to_owned()]);
    }

    /// Updates every addon there is an update of.
    pub(crate) fn update_all(self) {
        let ids = self.checks.with_untracked(|checks| {
            checks
                .iter()
                .filter(|(_, check)| {
                    matches!(check, Check::Update(latest) if latest.download_url.is_some())
                })
                .map(|(id, _)| id.clone())
                .collect()
        });
        self.enqueue(ids);
    }

    /// Puts the addons `ids` that can be updated, and are not yet, in line.
    fn enqueue(self, ids: Vec<String>) {
        let ids: Vec<String> = ids
            .into_iter()
            .filter(|id| {
                untracked(|| self.update_of(id).is_some())
                    && self
                        .updating
                        .with_untracked(|updating| !updating.contains(id))
            })
            .collect();
        if ids.is_empty() {
            return;
        }
        self.updating
            .update(|updating| updating.extend(ids.iter().cloned()));
        self.queue.with(|queue| queue.extend(ids));
        self.pump();
    }

    /// Starts the updates in line, while fewer than the most run. Once all
    /// ran, reads the addons again and says how it went.
    fn pump(self) {
        let Some(install) = self.install.get_untracked() else {
            return;
        };
        while self.running.get_untracked() < MAX_PARALLEL_UPDATES {
            let Some(id) = self.queue.with(VecDeque::pop_front) else {
                break;
            };
            let addon = self.addon(&id);
            let latest = untracked(|| self.update_of(&id));
            let Some((addon, latest)) = addon.zip(latest) else {
                self.updating.update(|updating| {
                    updating.remove(&id);
                });
                continue;
            };
            let held = self.tracked.with_untracked(|held| held.get(&id).cloned());
            self.running.update(|running| *running += 1);
            let (install, key) = (install.clone(), install.key());
            let wanted = latest.clone();
            self.job(
                move || ops::update(&install, &addon, held.as_ref(), &wanted),
                move |installed| self.installed(&key, id, latest, installed),
            );
        }
    }

    /// Takes in how updating the addon `id` of the install `key` to
    /// `latest` went, then starts the next.
    fn installed(self, key: &str, id: String, latest: Latest, installed: Result<Tracked, String>) {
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
                self.tally.with(|tally| tally.updated += 1);
            }
            Err(why) => {
                let said = format!("Update failed: {why}");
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
            if tally.updated > 0 && tally.failed == 0 {
                self.say(
                    Voice::Passed,
                    format!("Updated {}.", counted(tally.updated, "addon")),
                );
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
    /// or a folder holds the search; on Updates, those with an update.
    pub(crate) fn shown(self, tab: Tab) -> Memo<Rc<Vec<usize>>> {
        computed(move || {
            let query = self.query.with(|query| query.trim().to_lowercase());
            let checks = self.checks.get();
            self.addons.with(|addons| {
                let shown = addons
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
                Rc::new(shown)
            })
        })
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

    /// Puts the addon list on the clipboard.
    pub(crate) fn copy_list(self) {
        let Some(install) = self.install.get_untracked() else {
            return;
        };
        let list = wow::json(install.flavor, &self.addons.get_untracked());
        let written = set_clipboard(list);
        self.owner.run(|| {
            spawn(async move {
                if written.await == ClipboardWrite::Failed {
                    self.say(Voice::Failed, "The clipboard refused the list.");
                } else {
                    self.say(Voice::Passed, "Addon list copied.");
                }
            });
        });
    }

    /// Saves the addon list where the user chooses.
    pub(crate) fn save_list(self) {
        let Some(install) = self.install.get_untracked() else {
            return;
        };
        let list = wow::json(install.flavor, &self.addons.get_untracked());
        let name = format!(
            "618wow-{}-addons.json",
            install.flavor.dir().replace('_', "")
        );
        let dialog = SaveDialog::new().file_name(name);
        self.owner.run(|| {
            spawn(async move {
                match pick_save_path(dialog).await {
                    Ok(Some(path)) => self.job(
                        move || std::fs::write(path, list),
                        move |written| match written {
                            Ok(()) => self.say(Voice::Passed, "Addon list saved."),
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

    /// Keeps the user's keys to the sites, and checks again with them.
    pub(crate) fn set_keys(self, keys: Keys) {
        let keys = Keys {
            curseforge: keys.curseforge.trim().to_owned(),
            github: keys.github.trim().to_owned(),
            wago: keys.wago.trim().to_owned(),
        };
        if self.keys.with_untracked(|held| *held == keys) {
            return;
        }
        storage::update_settings(|settings| {
            settings.curseforge_key.clone_from(&keys.curseforge);
            settings.github_token.clone_from(&keys.github);
            settings.wago_key.clone_from(&keys.wago);
        });
        self.keys.set(keys);
        self.check();
    }
}

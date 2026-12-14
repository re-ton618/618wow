//! Where updates come from: the sites an addon's TOC file names, asked
//! for the newest build of each addon for the install's flavor, and the
//! links to addons' pages there. Blocking, plain Rust: the store and the
//! command line run it off the UI thread.

mod catalogue;
mod curseforge;
mod github;
mod http;
mod link;
mod text;
mod tukui;
mod wago;
mod wowinterface;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::wow::{self, Addon, Flavor, Installed, Sources, Toc, Tracked};

pub(crate) use http::download;

/// How many GitHub repositories are asked at once.
const GITHUB_AT_ONCE: usize = 6;
/// Whether CurseForge is asked without a key, through its site's pages:
/// never under test, where nothing talks to a site.
const CURSE_KEYLESS: bool = !cfg!(test);

/// Whether CurseForge can be asked with `keys`: with a key, or through its
/// site's pages.
fn curse_usable(keys: &Keys) -> bool {
    CURSE_KEYLESS || !keys.curseforge.is_empty()
}

/// Whether CurseForge can be asked what unknown addons are ([`identify`]).
pub(crate) fn can_identify(keys: &Keys) -> bool {
    keys.on(SourceKind::CurseForge) && curse_usable(keys)
}

/// A site addons are updated from.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SourceKind {
    Tukui,
    CurseForge,
    WowInterface,
    GitHub,
    Wago,
}

impl SourceKind {
    /// Every site, in the order an addon's is picked when it names several.
    pub(crate) const ALL: [Self; 5] = [
        Self::Tukui,
        Self::CurseForge,
        Self::Wago,
        Self::WowInterface,
        Self::GitHub,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Tukui => "Tukui",
            Self::CurseForge => "CurseForge",
            Self::WowInterface => "WoWInterface",
            Self::GitHub => "GitHub",
            Self::Wago => "Wago",
        }
    }

    /// Its name where room is short.
    pub(crate) const fn short(self) -> &'static str {
        match self {
            Self::Tukui => "Tukui",
            Self::CurseForge => "Curse",
            Self::WowInterface => "WoWI",
            Self::GitHub => "GitHub",
            Self::Wago => "Wago",
        }
    }

    /// Its tag in a list.
    pub(crate) const fn tag(self) -> &'static str {
        match self {
            Self::Tukui => "TUKUI",
            Self::CurseForge => "CURSE",
            Self::WowInterface => "WOWI",
            Self::GitHub => "GITHUB",
            Self::Wago => "WAGO",
        }
    }

    /// What it is saved and picked as.
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Tukui => "tukui",
            Self::CurseForge => "curseforge",
            Self::WowInterface => "wowinterface",
            Self::GitHub => "github",
            Self::Wago => "wago",
        }
    }

    /// The site whose [`id`](Self::id) is `id`.
    pub(crate) fn of_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// Whether the site tells betas from releases.
    pub(crate) const fn has_channels(self) -> bool {
        matches!(self, Self::CurseForge | Self::GitHub | Self::Wago)
    }
}

/// How finished a build must be to be offered. A channel takes the newest
/// build at or above it: beta never hides a newer stable.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Channel {
    #[default]
    Stable,
    Beta,
    Alpha,
}

impl Channel {
    pub(crate) const ALL: [Self; 3] = [Self::Stable, Self::Beta, Self::Alpha];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Stable => "Stable",
            Self::Beta => "Beta",
            Self::Alpha => "Alpha",
        }
    }

    /// What it is saved and picked as.
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
            Self::Alpha => "alpha",
        }
    }

    /// The channel whose [`id`](Self::id) is `id`.
    pub(crate) fn of_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|channel| channel.id() == id)
    }
}

/// The newest build of an addon a site has for the flavor.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Latest {
    pub source: SourceKind,
    pub version: String,
    /// The site's id of the file, where it has one (CurseForge).
    pub file_id: Option<u64>,
    pub file_name: String,
    /// `None` where the author keeps the file off other apps.
    pub download_url: Option<String>,
    pub page_url: Option<String>,
    /// The site's notes on it, where its answer to the check already held
    /// them.
    pub changelog: Option<String>,
    /// The CurseForge mods it needs beside it, where the site says.
    pub requires: Vec<u32>,
}

impl Latest {
    /// What is kept of it once it is installed.
    pub(crate) fn installed(&self) -> Installed {
        Installed {
            source: self.source,
            version: self.version.clone(),
            file_id: self.file_id,
            file_name: self.file_name.clone(),
        }
    }
}

/// How an addon stands against its site.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Check {
    /// Boxed: a check is also what a site answers in place of a build, and
    /// a build is large.
    UpToDate(Box<Latest>),
    Update(Box<Latest>),
    /// It cannot be checked: no site, no key, no build for the flavor.
    Unavailable(String),
    /// The site could not be asked, or its answer not read.
    Failed(String),
    /// The user set it aside: never asked about.
    Ignored,
}

/// What a site answers about one addon: its newest build, or the check
/// that says why there is none.
pub(crate) type Found = Result<Latest, Check>;

/// The user's keys to the sites that want one, and the sites they turned
/// off: never asked about their addons.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct Keys {
    pub curseforge: String,
    pub github: String,
    pub wago: String,
    /// Sorted, each once.
    pub off: Vec<SourceKind>,
}

impl Keys {
    /// Whether the site `kind` is left on.
    pub(crate) fn on(&self, kind: SourceKind) -> bool {
        !self.off.contains(&kind)
    }
}

/// Whether `sources` names the addon on the site `kind`.
fn names(sources: &Sources, kind: SourceKind) -> bool {
    match kind {
        SourceKind::Tukui => sources.tukui.is_some(),
        SourceKind::CurseForge => sources.curse.is_some(),
        SourceKind::WowInterface => sources.wowi.is_some(),
        SourceKind::GitHub => sources.github.is_some(),
        SourceKind::Wago => sources.wago.is_some(),
    }
}

/// The sites `sources` names that can be asked with `keys`, in the order
/// of [`SourceKind::ALL`]: Tukui, CurseForge (with a key, or through its
/// site), Wago (with a key), WoWInterface and GitHub; the ones turned off
/// left out.
pub(crate) fn usable(sources: &Sources, keys: &Keys) -> Vec<SourceKind> {
    SourceKind::ALL
        .into_iter()
        .filter(|kind| {
            names(sources, *kind)
                && keys.on(*kind)
                && match kind {
                    SourceKind::CurseForge => curse_usable(keys),
                    SourceKind::Wago => !keys.wago.is_empty(),
                    _ => true,
                }
        })
        .collect()
}

/// Why no site of `sources` can be asked with `keys`.
pub(crate) fn no_source(sources: &Sources, keys: &Keys) -> String {
    if sources.curse.is_some() && keys.on(SourceKind::CurseForge) {
        "Needs a CurseForge API key (Settings).".to_owned()
    } else if sources.wago.is_some() && keys.on(SourceKind::Wago) {
        "Needs a Wago API key (Settings).".to_owned()
    } else if SourceKind::ALL.iter().any(|kind| names(sources, *kind)) {
        "Its sites are turned off (Settings).".to_owned()
    } else {
        "No known source.".to_owned()
    }
}

/// The site to ask about an addon of `sources`: `chosen` (the user's),
/// else `installed` (where it came from), else the first usable one; each
/// only while it can be asked.
pub(crate) fn pick(
    sources: &Sources,
    chosen: Option<SourceKind>,
    installed: Option<SourceKind>,
    keys: &Keys,
) -> Result<SourceKind, String> {
    let usable = usable(sources, keys);
    chosen
        .filter(|kind| usable.contains(kind))
        .or_else(|| installed.filter(|kind| usable.contains(kind)))
        .or_else(|| usable.first().copied())
        .ok_or_else(|| no_source(sources, keys))
}

/// The site `addon` is updated from: the one the user chose, else the one
/// it was installed from, while it still names them, else the first of
/// [`usable`]. One site an addon: no other is tried.
pub(crate) fn source_of(
    addon: &Addon,
    tracked: Option<&Tracked>,
    keys: &Keys,
) -> Result<SourceKind, String> {
    let installed = tracked
        .and_then(|tracked| tracked.installed.as_ref())
        .map(|installed| installed.source);
    let chosen = tracked.and_then(|tracked| tracked.source);
    pick(&addon.sources, chosen, installed, keys)
}

/// The newest build for `flavor` on `channel` of the addon `sources`
/// names, asked of the site `kind` alone.
pub(crate) fn newest(
    kind: SourceKind,
    sources: &Sources,
    flavor: Flavor,
    keys: &Keys,
    channel: Channel,
) -> Found {
    let first = |found: Vec<Found>| found.into_iter().next().unwrap_or_else(stopped);
    match (kind, sources) {
        (
            SourceKind::Tukui,
            Sources {
                tukui: Some(id), ..
            },
        ) => first(tukui::latest(&[*id], flavor)),
        (
            SourceKind::CurseForge,
            Sources {
                curse: Some(id), ..
            },
        ) => first(curseforge::latest(
            &[(*id, channel)],
            flavor,
            &keys.curseforge,
        )),
        (SourceKind::WowInterface, Sources { wowi: Some(id), .. }) => {
            first(wowinterface::latest(&[*id]))
        }
        (
            SourceKind::GitHub,
            Sources {
                github: Some(repo), ..
            },
        ) => github::latest(repo, flavor, &keys.github, channel),
        (SourceKind::Wago, Sources { wago: Some(id), .. }) => {
            first(wago::latest(&[(id.as_str(), channel)], flavor, &keys.wago))
        }
        _ => Err(Check::Unavailable("No known source.".to_owned())),
    }
}

/// Whether no site is known for `addon`: none usable, and no CurseForge
/// id.
pub(crate) fn unknown(addon: &Addon, tracked: Option<&Tracked>, keys: &Keys) -> bool {
    addon.sources.curse.is_none() && source_of(addon, tracked, keys).is_err()
}

/// Asks CurseForge what the unknown addons are, by the fingerprint of each
/// one's main folder; `skip`: addon ids not to ask about. What to keep
/// about each one found, by addon id.
pub(crate) fn identify(
    addons_dir: &Path,
    addons: &[Addon],
    tracked: &BTreeMap<String, Tracked>,
    keys: &Keys,
    skip: &BTreeSet<String>,
) -> Result<Vec<(String, Tracked)>, String> {
    if !can_identify(keys) {
        return Ok(Vec::new());
    }
    let unknowns: Vec<&Addon> = addons
        .iter()
        .filter(|addon| {
            let held = tracked.get(&addon.id);
            !skip.contains(&addon.id)
                && !held.is_some_and(|held| held.ignored)
                && unknown(addon, held, keys)
        })
        .collect();
    if keys.curseforge.is_empty() {
        return Ok(recognised(&unknowns, addons, tracked));
    }
    let candidates: Vec<(&Addon, u32)> = unknowns
        .into_iter()
        .filter_map(|addon| match wow::fingerprint(addons_dir, &addon.id) {
            Ok(fingerprint) => Some((addon, fingerprint)),
            Err(error) => {
                log::warn!("618wow: unable to fingerprint {}: {error}", addon.id);
                None
            }
        })
        .collect();
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let fingerprints: Vec<u32> = candidates.iter().map(|(_, print)| *print).collect();
    let known = curseforge::identify(&fingerprints, &keys.curseforge)?;

    // One addon a mod: the one with the shortest id.
    let mut by_mod: BTreeMap<u32, (&Addon, &curseforge::Known)> = BTreeMap::new();
    for found in &known {
        let Some(&(addon, _)) = candidates
            .iter()
            .find(|(_, print)| *print == found.fingerprint)
        else {
            continue;
        };
        let better = by_mod.get(&found.curse).is_none_or(|(held, _)| {
            (addon.id.len(), addon.id.to_lowercase()) < (held.id.len(), held.id.to_lowercase())
        });
        if better {
            by_mod.insert(found.curse, (addon, found));
        }
    }

    let on_disk = |name: &str| {
        addons
            .iter()
            .flat_map(|addon| &addon.folders)
            .find(|folder| folder.eq_ignore_ascii_case(name))
            .cloned()
    };
    let mut found: Vec<(String, Tracked)> = by_mod
        .into_values()
        .map(|(addon, known)| {
            let mut folders: Vec<String> = vec![addon.id.clone()];
            let more = known
                .folders
                .iter()
                .filter_map(|name| on_disk(name))
                .chain(addon.folders.iter().cloned());
            for folder in more {
                if !folders
                    .iter()
                    .any(|held| held.eq_ignore_ascii_case(&folder))
                {
                    folders.push(folder);
                }
            }
            let mut entry = tracked.get(&addon.id).cloned().unwrap_or_default();
            entry.installed = Some(known.installed.clone());
            entry.sources.curse = Some(known.curse);
            entry.folders = folders;
            (addon.id.clone(), entry)
        })
        .collect();
    found.sort_by(|(a, _), (b, _)| a.cmp(b));
    Ok(found)
}

/// What CurseForge is, without a key, of each of `unknowns`
/// ([`curseforge::recognise`]), among `addons`; one addon a mod, the one
/// with the shortest id. What to keep about each one found, by addon id.
fn recognised(
    unknowns: &[&Addon],
    addons: &[Addon],
    tracked: &BTreeMap<String, Tracked>,
) -> Vec<(String, Tracked)> {
    let mut by_mod: BTreeMap<u32, (&Addon, Installed)> = BTreeMap::new();
    for chunk in unknowns.chunks(GITHUB_AT_ONCE) {
        let found: Vec<(&Addon, (u32, Installed))> = std::thread::scope(|scope| {
            let asking: Vec<_> = chunk
                .iter()
                .map(|&addon| {
                    let parents = parents(addon, addons, tracked);
                    let asking = scope.spawn(move || {
                        curseforge::recognise(&addon.id, &addon.name, &addon.version, &parents)
                    });
                    (addon, asking)
                })
                .collect();
            asking
                .into_iter()
                .filter_map(|(addon, asking)| Some((addon, asking.join().ok().flatten()?)))
                .collect()
        });
        for (addon, (curse, installed)) in found {
            let better = by_mod.get(&curse).is_none_or(|(held, _)| {
                (addon.id.len(), addon.id.to_lowercase()) < (held.id.len(), held.id.to_lowercase())
            });
            if better {
                by_mod.insert(curse, (addon, installed));
            }
        }
    }
    let mut found: Vec<(String, Tracked)> = by_mod
        .into_iter()
        .map(|(curse, (addon, installed))| {
            let mut entry = tracked.get(&addon.id).cloned().unwrap_or_default();
            entry.installed = Some(installed);
            entry.sources.curse = Some(curse);
            entry.folders.clone_from(&addon.folders);
            (addon.id.clone(), entry)
        })
        .collect();
    found.sort_by(|(a, _), (b, _)| a.cmp(b));
    found
}

/// The folders `addon` needs of its own family, whose names start as its
/// main folder's or title's does (`GoonbergTerminal` of
/// `GoonbergData_EU_Normal_Alliance`, not `Ace3`): each with its
/// CurseForge mod, where one of `addons` is it and names one.
fn parents<'a>(
    addon: &'a Addon,
    addons: &[Addon],
    tracked: &BTreeMap<String, Tracked>,
) -> Vec<(&'a str, Option<u32>)> {
    let letters = |text: &str| -> Vec<char> {
        text.chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|char| char.to_ascii_lowercase())
            .collect()
    };
    let shared = |a: &[char], b: &[char]| a.iter().zip(b).take_while(|(a, b)| a == b).count();
    let ours = [letters(&addon.id), letters(&addon.name)];
    addon
        .deps
        .iter()
        .filter(|dep| {
            let theirs = letters(dep);
            ours.iter().any(|ours| shared(ours, &theirs) >= 4)
        })
        .map(|dep| {
            let known = addons
                .iter()
                .find(|other| other.id.eq_ignore_ascii_case(dep))
                .and_then(|other| {
                    other
                        .sources
                        .curse
                        .or_else(|| tracked.get(&other.id).and_then(|held| held.sources.curse))
                });
            (dep.as_str(), known)
        })
        .collect()
}

/// `addons` and `tracked` with `found` taken in.
pub(crate) fn adopted(
    addons: &[Addon],
    tracked: &BTreeMap<String, Tracked>,
    found: &[(String, Tracked)],
) -> (Vec<Addon>, BTreeMap<String, Tracked>) {
    let mut tracked = tracked.clone();
    let mut addons = addons.to_vec();
    for (id, entry) in found {
        tracked.insert(id.clone(), entry.clone());
        if let Some(addon) = addons.iter_mut().find(|addon| addon.id == *id) {
            addon.sources = entry.sources.clone().or(std::mem::take(&mut addon.sources));
        }
    }
    (addons, tracked)
}

/// Asks each site about its addons, the sites at once, and says how each
/// addon stands, by its id. `channel`: the one of the addons that name
/// none of their own.
pub(crate) fn check(
    addons: &[Addon],
    tracked: &BTreeMap<String, Tracked>,
    flavor: Flavor,
    keys: &Keys,
    channel: Channel,
) -> Vec<(String, Check)> {
    let mut checks = Vec::with_capacity(addons.len());
    let mut by_tukui = Vec::new();
    let mut by_curse = Vec::new();
    let mut by_wowi = Vec::new();
    let mut by_github = Vec::new();
    let mut by_wago = Vec::new();
    for addon in addons {
        if tracked.get(&addon.id).is_some_and(|held| held.ignored) {
            checks.push((addon.id.clone(), Check::Ignored));
            continue;
        }
        let held = tracked.get(&addon.id);
        let channel = held.and_then(|held| held.channel).unwrap_or(channel);
        let kind = match source_of(addon, held, keys) {
            Ok(kind) => kind,
            Err(why) => {
                checks.push((addon.id.clone(), Check::Unavailable(why)));
                continue;
            }
        };
        match (kind, &addon.sources) {
            (
                SourceKind::Tukui,
                Sources {
                    tukui: Some(id), ..
                },
            ) => by_tukui.push((addon, *id)),
            (
                SourceKind::CurseForge,
                Sources {
                    curse: Some(id), ..
                },
            ) => by_curse.push((addon, (*id, channel))),
            (SourceKind::WowInterface, Sources { wowi: Some(id), .. }) => {
                by_wowi.push((addon, *id))
            }
            (
                SourceKind::GitHub,
                Sources {
                    github: Some(repo), ..
                },
            ) => {
                by_github.push((addon, (repo.as_str(), channel)));
            }
            (SourceKind::Wago, Sources { wago: Some(id), .. }) => {
                by_wago.push((addon, (id.as_str(), channel)))
            }
            _ => checks.push((
                addon.id.clone(),
                Check::Unavailable("No known source.".to_owned()),
            )),
        }
    }

    let ids = |of: &[(&Addon, u32)]| of.iter().map(|(_, id)| *id).collect::<Vec<_>>();
    let asked = |of: &[(&Addon, (u32, Channel))]| of.iter().map(|(_, id)| *id).collect::<Vec<_>>();
    let found: Vec<(&Addon, Found)> = std::thread::scope(|scope| {
        let tukui_ids = scope.spawn(|| {
            let ids: Vec<i32> = by_tukui.iter().map(|(_, id)| *id).collect();
            answered(&by_tukui, || tukui::latest(&ids, flavor))
        });
        let curse_ids = scope.spawn(|| {
            answered(&by_curse, || {
                curseforge::latest(&asked(&by_curse), flavor, &keys.curseforge)
            })
        });
        let wowi_ids = scope.spawn(|| answered(&by_wowi, || wowinterface::latest(&ids(&by_wowi))));
        let repos = scope.spawn(|| {
            by_github
                .chunks(GITHUB_AT_ONCE)
                .flat_map(|chunk| {
                    std::thread::scope(|scope| {
                        let asked: Vec<_> = chunk
                            .iter()
                            .map(|&(addon, (repo, channel))| {
                                (
                                    addon,
                                    scope.spawn(move || {
                                        github::latest(repo, flavor, &keys.github, channel)
                                    }),
                                )
                            })
                            .collect();
                        asked
                            .into_iter()
                            .map(|(addon, asking)| {
                                (addon, asking.join().unwrap_or_else(|_| stopped()))
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect::<Vec<_>>()
        });
        let wago_ids = scope.spawn(|| {
            answered(&by_wago, || {
                let ids: Vec<(&str, Channel)> = by_wago.iter().map(|(_, id)| *id).collect();
                wago::latest(&ids, flavor, &keys.wago)
            })
        });
        [tukui_ids, curse_ids, wowi_ids, repos, wago_ids]
            .into_iter()
            .flat_map(|site| site.join().unwrap_or_default())
            .collect()
    });

    let found = retried(found, tracked, flavor, keys, channel);
    checks.extend(found.into_iter().map(|(addon, found)| {
        let check = match found {
            Ok(latest) => decide(addon, tracked.get(&addon.id), latest),
            Err(check) => check,
        };
        (addon.id.clone(), check)
    }));
    checks
}

/// Whether a site's answer offers nothing to install: no build, or one
/// its author keeps off other apps.
fn offers_nothing(found: &Found) -> bool {
    match found {
        Ok(latest) => latest.download_url.is_none(),
        Err(_) => true,
    }
}

/// The sites to ask about `addon` when its own offers nothing: the other
/// usable ones, in order; none where the user chose its site.
fn elsewhere(addon: &Addon, held: Option<&Tracked>, keys: &Keys) -> Vec<SourceKind> {
    let Ok(asked) = source_of(addon, held, keys) else {
        return Vec::new();
    };
    if held.and_then(|held| held.source) == Some(asked) {
        return Vec::new();
    }
    usable(&addon.sources, keys)
        .into_iter()
        .filter(|kind| *kind != asked)
        .collect()
}

/// `found`, each answer that offers nothing replaced by the first build
/// to install of the addon's other sites ([`elsewhere`]), asked in turn;
/// kept where none has one.
fn retried<'a>(
    mut found: Vec<(&'a Addon, Found)>,
    tracked: &BTreeMap<String, Tracked>,
    flavor: Flavor,
    keys: &Keys,
    channel: Channel,
) -> Vec<(&'a Addon, Found)> {
    let asks: Vec<(usize, Vec<SourceKind>, Channel)> = found
        .iter()
        .enumerate()
        .filter(|(_, (_, answer))| offers_nothing(answer))
        .filter_map(|(at, (addon, _))| {
            let held = tracked.get(&addon.id);
            let others = elsewhere(addon, held, keys);
            let channel = held.and_then(|held| held.channel).unwrap_or(channel);
            (!others.is_empty()).then_some((at, others, channel))
        })
        .collect();
    for chunk in asks.chunks(GITHUB_AT_ONCE) {
        let answers: Vec<(usize, Option<Latest>)> = std::thread::scope(|scope| {
            let asking: Vec<_> = chunk
                .iter()
                .map(|(at, others, channel)| {
                    let addon: &Addon = found[*at].0;
                    let asking = scope.spawn(move || {
                        others.iter().find_map(|kind| {
                            newest(*kind, &addon.sources, flavor, keys, *channel)
                                .ok()
                                .filter(|latest| latest.download_url.is_some())
                        })
                    });
                    (*at, asking)
                })
                .collect();
            asking
                .into_iter()
                .map(|(at, asking)| (at, asking.join().ok().flatten()))
                .collect()
        });
        for (at, latest) in answers {
            if let Some(latest) = latest {
                found[at].1 = Ok(latest);
            }
        }
    }
    found
}

/// Looks for the addons none of whose sites can be asked (CurseForge or
/// Wago without a key, or turned off) on the sites that want no key. First
/// in the catalogue of the addons on GitHub, for the repository that names
/// one of their ids and is built for `flavor`: one file read for them all,
/// so every check looks there again, the catalogue growing by the day.
/// Then, once an addon, as what is kept about it says (unless a site could
/// not be asked): on WoWInterface for a file of their folders built for
/// `flavor`, and by a search of GitHub for a repository whose TOC file
/// names one of their ids. A repository is taken once it has a release for
/// `flavor`. What to keep about each one found or searched for, by addon
/// id.
pub(crate) fn discover(
    addons: &[Addon],
    tracked: &BTreeMap<String, Tracked>,
    flavor: Flavor,
    keys: &Keys,
    channel: Channel,
) -> Vec<(String, Tracked)> {
    let stuck: Vec<&Addon> = addons
        .iter()
        .filter(|addon| {
            let held = tracked.get(&addon.id);
            let ids = &addon.sources;
            !held.is_some_and(|held| held.ignored)
                && (ids.curse.is_some() || ids.wago.is_some() || ids.wowi.is_some())
                && source_of(addon, held, keys).is_err()
        })
        .collect();
    if stuck.is_empty() {
        return Vec::new();
    }
    let searched = |addon: &Addon| tracked.get(&addon.id).is_some_and(|held| held.searched);
    let channel_of = |addon: &Addon| {
        tracked
            .get(&addon.id)
            .and_then(|held| held.channel)
            .unwrap_or(channel)
    };
    let mut found: BTreeMap<&str, Sources> = BTreeMap::new();
    // The addons a site that could not be asked may still know.
    let mut unsure: BTreeSet<&str> = BTreeSet::new();
    if keys.on(SourceKind::GitHub) {
        match catalogue::list() {
            Ok(listed) => {
                let named: Vec<(&Addon, &str, Channel)> = stuck
                    .iter()
                    .filter_map(|addon| {
                        let repo = catalogue::by_ids(&listed, &addon.sources, flavor)?;
                        Some((*addon, repo, channel_of(addon)))
                    })
                    .collect();
                for chunk in named.chunks(GITHUB_AT_ONCE) {
                    let built: Vec<Found> = std::thread::scope(|scope| {
                        let asking: Vec<_> = chunk
                            .iter()
                            .map(|&(_, repo, channel)| {
                                scope.spawn(move || {
                                    github::latest(repo, flavor, &keys.github, channel)
                                })
                            })
                            .collect();
                        asking
                            .into_iter()
                            .map(|asking| asking.join().unwrap_or_else(|_| stopped()))
                            .collect()
                    });
                    for (&(addon, repo, _), built) in chunk.iter().zip(built) {
                        match built {
                            Ok(_) => {
                                found.entry(&addon.id).or_default().github = Some(repo.to_owned());
                            }
                            Err(Check::Failed(why)) => {
                                log::warn!("618wow: unable to ask GitHub about {repo}: {why}");
                                unsure.insert(&addon.id);
                            }
                            Err(_) => {}
                        }
                    }
                }
            }
            Err(why) => log::warn!("618wow: unable to read the catalogue of GitHub: {why}"),
        }
    }
    let wanted: Vec<&Addon> = stuck
        .iter()
        .copied()
        .filter(|addon| {
            let id = addon.id.as_str();
            !searched(addon) && !found.contains_key(id) && !unsure.contains(id)
        })
        .collect();
    if keys.on(SourceKind::WowInterface) && !wanted.is_empty() {
        match wowinterface::list() {
            Ok(listed) => {
                for addon in &wanted {
                    if let Some(id) = wowinterface::by_folders(&listed, &addon.folders, flavor) {
                        found.entry(&addon.id).or_default().wowi = Some(id);
                    }
                }
            }
            Err(why) => {
                log::warn!("618wow: unable to read WoWInterface's list: {why}");
                unsure.extend(wanted.iter().map(|addon| addon.id.as_str()));
            }
        }
    }
    if keys.on(SourceKind::GitHub) {
        let rest: Vec<&Addon> = wanted
            .iter()
            .copied()
            .filter(|addon| !found.contains_key(addon.id.as_str()))
            .collect();
        for (at, addon) in rest.iter().enumerate() {
            let ours = &addon.sources;
            let same = |toc: &Toc| {
                (ours.curse.is_some() && toc.curse == ours.curse)
                    || (ours.wago.is_some() && toc.wago == ours.wago)
                    || (ours.wowi.is_some() && toc.wowi == ours.wowi)
            };
            let repo = github::find(&addon.id, flavor, &keys.github, same).and_then(|repo| {
                let Some(repo) = repo else {
                    return Ok(None);
                };
                match github::latest(&repo, flavor, &keys.github, channel_of(addon)) {
                    Ok(_) => Ok(Some(repo)),
                    Err(Check::Failed(why)) => Err(why),
                    Err(_) => Ok(None),
                }
            });
            match repo {
                Ok(Some(repo)) => found.entry(&addon.id).or_default().github = Some(repo),
                Ok(None) => {}
                Err(why) => {
                    log::warn!("618wow: unable to search GitHub: {why}");
                    unsure.extend(rest[at..].iter().map(|addon| addon.id.as_str()));
                    break;
                }
            }
        }
    }
    stuck
        .into_iter()
        .filter_map(|addon| {
            let sources = found.remove(addon.id.as_str());
            // Nothing new to keep, or a site may still know it.
            if sources.is_none() && (searched(addon) || unsure.contains(addon.id.as_str())) {
                return None;
            }
            let mut entry = tracked.get(&addon.id).cloned().unwrap_or_default();
            if entry.folders.is_empty() {
                entry.folders.clone_from(&addon.folders);
            }
            if let Some(sources) = sources {
                entry.sources = sources.or(entry.sources);
            }
            entry.searched = true;
            Some((addon.id.clone(), entry))
        })
        .collect()
}

/// What a link to an addon's page leads to: its id on that site, and its
/// newest build for `flavor` on `channel`.
pub(crate) fn resolve(
    text: &str,
    flavor: Flavor,
    keys: &Keys,
    channel: Channel,
) -> Result<(Sources, Latest), String> {
    let (sources, found) = match link::parse(text)? {
        link::Link::CurseForgeId { id } => {
            if !curse_usable(keys) {
                return Err("Needs a CurseForge API key (Settings).".to_owned());
            }
            let sources = Sources {
                curse: Some(id),
                ..Sources::default()
            };
            let found = newest(SourceKind::CurseForge, &sources, flavor, keys, channel);
            (sources, found)
        }
        link::Link::CurseForge { slug } => {
            if !curse_usable(keys) {
                return Err("Needs a CurseForge API key (Settings).".to_owned());
            }
            let (id, latest) =
                curseforge::by_slug(&slug, flavor, &keys.curseforge, channel).map_err(said)?;
            let sources = Sources {
                curse: Some(id),
                ..Sources::default()
            };
            (sources, Ok(latest))
        }
        link::Link::Wago { slug } => {
            if keys.wago.is_empty() {
                return Err("Needs a Wago API key (Settings).".to_owned());
            }
            let (id, latest) = wago::by_slug(&slug, flavor, &keys.wago, channel).map_err(said)?;
            let sources = Sources {
                wago: Some(id),
                ..Sources::default()
            };
            (sources, Ok(latest))
        }
        link::Link::WowInterface { id } => {
            let sources = Sources {
                wowi: Some(id),
                ..Sources::default()
            };
            let found = wowinterface::latest(&[id])
                .into_iter()
                .next()
                .unwrap_or_else(stopped);
            (sources, found)
        }
        link::Link::GitHub { repo } => {
            let found = github::latest(&repo, flavor, &keys.github, channel);
            let sources = Sources {
                github: Some(repo),
                ..Sources::default()
            };
            (sources, found)
        }
    };
    found.map(|latest| (sources, latest)).map_err(said)
}

/// What a check that found no build says.
pub(crate) fn said(check: Check) -> String {
    match check {
        Check::Unavailable(why) | Check::Failed(why) => why,
        Check::UpToDate(_) | Check::Update(_) | Check::Ignored => {
            "The site gave no answer.".to_owned()
        }
    }
}

/// The notes on `latest`, `addon`'s newest build, as plain text: the ones
/// the check already held, else CurseForge's for its file, or GitHub's for
/// its release. Empty where the site keeps none.
pub(crate) fn changelog(addon: &Addon, latest: &Latest, keys: &Keys) -> Result<String, String> {
    if let Some(notes) = &latest.changelog {
        return Ok(text::plain(notes));
    }
    match (latest.source, addon.sources.curse, latest.file_id) {
        (SourceKind::CurseForge, Some(mod_id), Some(file_id)) if curse_usable(keys) => {
            curseforge::changelog(mod_id, file_id, &keys.curseforge).map(|html| text::plain(&html))
        }
        (SourceKind::GitHub, ..) => match &latest.page_url {
            Some(page) => github::notes(page).map(|html| text::plain(&html)),
            None => Ok(String::new()),
        },
        _ => Ok(String::new()),
    }
}

/// What a site's thread answers when it stopped without answering.
fn stopped() -> Found {
    Err(Check::Failed("The check stopped.".to_owned()))
}

/// Each of `asked`'s addons with what `ask` answered about it, in order.
fn answered<'a, T>(
    asked: &[(&'a Addon, T)],
    ask: impl FnOnce() -> Vec<Found>,
) -> Vec<(&'a Addon, Found)> {
    if asked.is_empty() {
        return Vec::new();
    }
    let mut answers = ask().into_iter();
    asked
        .iter()
        .map(|(addon, _)| (*addon, answers.next().unwrap_or_else(stopped)))
        .collect()
}

/// Whether `latest` is newer than what is installed: by the file's id
/// where the app installed it from that site, else by its version.
fn decide(addon: &Addon, tracked: Option<&Tracked>, latest: Latest) -> Check {
    let installed = tracked
        .and_then(|tracked| tracked.installed.as_ref())
        .filter(|installed| installed.source == latest.source);
    let update = match installed {
        Some(installed) => match (installed.file_id, latest.file_id) {
            (Some(have), Some(newest)) => newest > have,
            _ => !wow::same(&installed.version, &latest.version),
        },
        None => {
            !(wow::same(&addon.version, &latest.version)
                || wow::same(&addon.version, &latest.file_name))
        }
    };
    if update {
        Check::Update(Box::new(latest))
    } else {
        Check::UpToDate(Box::new(latest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addon(version: &str, sources: Sources) -> Addon {
        Addon {
            id: "Thing".to_owned(),
            name: "Thing".to_owned(),
            version: version.to_owned(),
            author: String::new(),
            notes: String::new(),
            folders: vec!["Thing".to_owned()],
            interfaces: Vec::new(),
            sources,
            deps: Vec::new(),
        }
    }

    fn keys(curseforge: &str) -> Keys {
        Keys {
            curseforge: curseforge.to_owned(),
            ..Keys::default()
        }
    }

    fn installed_from(source: SourceKind, version: &str, file_id: Option<u64>) -> Tracked {
        Tracked {
            folders: vec!["Thing".to_owned()],
            installed: Some(Installed {
                source,
                version: version.to_owned(),
                file_id,
                file_name: String::new(),
            }),
            ..Tracked::default()
        }
    }

    fn latest(source: SourceKind, version: &str, file_id: Option<u64>, file_name: &str) -> Latest {
        Latest {
            source,
            version: version.to_owned(),
            file_id,
            file_name: file_name.to_owned(),
            download_url: None,
            page_url: None,
            changelog: None,
            requires: Vec::new(),
        }
    }

    #[test]
    fn an_addon_is_checked_on_one_site_in_order() {
        let all = Sources {
            tukui: Some(-2),
            curse: Some(1),
            wowi: Some(2),
            wago: None,
            github: Some("a/b".to_owned()),
        };
        let thing = addon("1", all.clone());
        assert_eq!(source_of(&thing, None, &keys("key")), Ok(SourceKind::Tukui));
        let no_tukui = addon(
            "1",
            Sources {
                tukui: None,
                ..all.clone()
            },
        );
        assert_eq!(
            source_of(&no_tukui, None, &keys("key")),
            Ok(SourceKind::CurseForge)
        );
        assert_eq!(
            source_of(&no_tukui, None, &keys("")),
            Ok(SourceKind::WowInterface)
        );
        let only_github = addon(
            "1",
            Sources {
                github: Some("a/b".to_owned()),
                ..Sources::default()
            },
        );
        assert_eq!(
            source_of(&only_github, None, &keys("")),
            Ok(SourceKind::GitHub)
        );
        // Where the app installed it from, while the addon still names it.
        let tracked = installed_from(SourceKind::GitHub, "1", None);
        assert_eq!(
            source_of(&thing, Some(&tracked), &keys("")),
            Ok(SourceKind::GitHub)
        );
        let tracked = installed_from(SourceKind::CurseForge, "1", Some(3));
        assert_eq!(
            source_of(&no_tukui, Some(&tracked), &keys("")),
            Ok(SourceKind::WowInterface)
        );
        let only_curse = addon(
            "1",
            Sources {
                curse: Some(1),
                ..Sources::default()
            },
        );
        assert_eq!(
            source_of(&only_curse, None, &keys("")),
            Err("Needs a CurseForge API key (Settings).".to_owned())
        );
        let only_wago = addon(
            "1",
            Sources {
                wago: Some("x".to_owned()),
                ..Sources::default()
            },
        );
        assert_eq!(
            source_of(&only_wago, None, &keys("key")),
            Err("Needs a Wago API key (Settings).".to_owned())
        );
        let wago_key = Keys {
            wago: "key".to_owned(),
            ..Keys::default()
        };
        assert_eq!(source_of(&only_wago, None, &wago_key), Ok(SourceKind::Wago));
        assert_eq!(
            source_of(&addon("1", Sources::default()), None, &keys("key")),
            Err("No known source.".to_owned())
        );
        // The site the user chose, while it can be asked.
        let chosen = |source| Tracked {
            source: Some(source),
            ..Tracked::default()
        };
        assert_eq!(
            source_of(&thing, Some(&chosen(SourceKind::GitHub)), &keys("")),
            Ok(SourceKind::GitHub)
        );
        assert_eq!(
            source_of(&thing, Some(&chosen(SourceKind::CurseForge)), &keys("")),
            Ok(SourceKind::Tukui)
        );
    }

    #[test]
    fn the_usable_sites_come_in_order_and_a_chosen_one_wins_while_usable() {
        let all = Sources {
            tukui: Some(-2),
            curse: Some(1),
            wowi: Some(2),
            wago: Some("x".to_owned()),
            github: Some("a/b".to_owned()),
        };
        let both = Keys {
            curseforge: "key".to_owned(),
            wago: "key".to_owned(),
            ..Keys::default()
        };
        assert_eq!(
            usable(&all, &both),
            [
                SourceKind::Tukui,
                SourceKind::CurseForge,
                SourceKind::Wago,
                SourceKind::WowInterface,
                SourceKind::GitHub
            ]
        );
        assert_eq!(
            usable(&all, &Keys::default()),
            [
                SourceKind::Tukui,
                SourceKind::WowInterface,
                SourceKind::GitHub
            ]
        );
        assert_eq!(
            pick(
                &all,
                Some(SourceKind::GitHub),
                Some(SourceKind::WowInterface),
                &both
            ),
            Ok(SourceKind::GitHub)
        );
        assert_eq!(
            pick(
                &all,
                Some(SourceKind::Wago),
                Some(SourceKind::WowInterface),
                &Keys::default()
            ),
            Ok(SourceKind::WowInterface)
        );
        assert_eq!(
            pick(&all, Some(SourceKind::Wago), None, &Keys::default()),
            Ok(SourceKind::Tukui)
        );
    }

    #[test]
    fn a_newer_file_or_another_version_is_an_update() {
        let thing = addon("v16.02", Sources::default());
        let newest = latest(SourceKind::Tukui, "16.04", None, "elvui-16.04.zip");
        assert!(matches!(decide(&thing, None, newest), Check::Update(_)));
        let same = latest(SourceKind::Tukui, "16.02", None, "elvui-16.02.zip");
        assert!(matches!(decide(&thing, None, same), Check::UpToDate(_)));
        // The file's name says it where the version does not.
        let questie = addon("12.18.0", Sources::default());
        let named = latest(
            SourceKind::CurseForge,
            "Questie 12.18.0",
            Some(9),
            "Questie-v12.18.0+v1.1.10.zip",
        );
        assert!(matches!(decide(&questie, None, named), Check::UpToDate(_)));

        // Installed by the app: its file's id decides, whatever the TOC says.
        let tracked = installed_from(SourceKind::CurseForge, "old", Some(10));
        let file = |id| latest(SourceKind::CurseForge, "new", Some(id), "x.zip");
        assert!(matches!(
            decide(&thing, Some(&tracked), file(10)),
            Check::UpToDate(_)
        ));
        assert!(matches!(
            decide(&thing, Some(&tracked), file(11)),
            Check::Update(_)
        ));
        let tracked = installed_from(SourceKind::Tukui, "16.04", None);
        let newest = latest(SourceKind::Tukui, "16.04", None, "elvui-16.04.zip");
        assert!(matches!(
            decide(&thing, Some(&tracked), newest),
            Check::UpToDate(_)
        ));
    }

    #[test]
    fn addons_that_cannot_be_checked_say_why_without_asking() {
        let thing = addon(
            "1",
            Sources {
                curse: Some(1),
                ..Sources::default()
            },
        );
        let checks = check(
            &[thing],
            &BTreeMap::new(),
            Flavor::Forever,
            &keys(""),
            Channel::Stable,
        );
        assert_eq!(
            checks,
            [(
                "Thing".to_owned(),
                Check::Unavailable("Needs a CurseForge API key (Settings).".to_owned())
            )]
        );
    }

    #[test]
    fn an_ignored_addon_is_never_asked_about() {
        let thing = addon(
            "1",
            Sources {
                wowi: Some(25159),
                ..Sources::default()
            },
        );
        let tracked = BTreeMap::from([(
            "Thing".to_owned(),
            Tracked {
                ignored: true,
                ..Tracked::default()
            },
        )]);
        let checks = check(
            &[thing],
            &tracked,
            Flavor::Forever,
            &keys(""),
            Channel::Stable,
        );
        assert_eq!(checks, [("Thing".to_owned(), Check::Ignored)]);
    }
}

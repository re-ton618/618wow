//! Where updates come from: the sites an addon's TOC file names, asked
//! for the newest build of each addon for the install's flavor. Blocking,
//! plain Rust: the store runs it off the UI thread.

mod curseforge;
mod github;
mod http;
mod tukui;
mod wowinterface;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::wow::{self, Addon, Flavor, Sources, Tracked};

pub(crate) use http::download;

/// How many GitHub repositories are asked at once.
const GITHUB_AT_ONCE: usize = 6;

/// A site addons are updated from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SourceKind {
    Tukui,
    CurseForge,
    WowInterface,
    GitHub,
}

impl SourceKind {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Tukui => "Tukui",
            Self::CurseForge => "CurseForge",
            Self::WowInterface => "WoWInterface",
            Self::GitHub => "GitHub",
        }
    }

    /// Its tag in a list.
    pub(crate) const fn tag(self) -> &'static str {
        match self {
            Self::Tukui => "TUKUI",
            Self::CurseForge => "CURSE",
            Self::WowInterface => "WOWI",
            Self::GitHub => "GITHUB",
        }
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
}

/// How an addon stands against its site.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Check {
    UpToDate(Latest),
    Update(Latest),
    /// It cannot be checked: no site, no key, no build for the flavor.
    Unavailable(String),
    /// The site could not be asked, or its answer not read.
    Failed(String),
}

/// What a site answers about one addon: its newest build, or the check
/// that says why there is none.
pub(crate) type Found = Result<Latest, Check>;

/// The user's keys to the sites that want one.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct Keys {
    pub curseforge: String,
    pub github: String,
}

/// The site `addon` is updated from: the one it was installed from while
/// it still names it, else the first it names of Tukui, CurseForge (with a
/// key), WoWInterface and GitHub. One site an addon: no other is tried.
pub(crate) fn source_of(
    addon: &Addon,
    tracked: Option<&Tracked>,
    keys: &Keys,
) -> Result<SourceKind, String> {
    let sources = &addon.sources;
    let usable = |kind: &SourceKind| match kind {
        SourceKind::Tukui => sources.tukui.is_some(),
        SourceKind::CurseForge => sources.curse.is_some() && !keys.curseforge.is_empty(),
        SourceKind::WowInterface => sources.wowi.is_some(),
        SourceKind::GitHub => sources.github.is_some(),
    };
    let installed = tracked
        .and_then(|tracked| tracked.installed.as_ref())
        .map(|installed| installed.source)
        .filter(usable);
    let order = [
        SourceKind::Tukui,
        SourceKind::CurseForge,
        SourceKind::WowInterface,
        SourceKind::GitHub,
    ];
    installed
        .or_else(|| order.into_iter().find(usable))
        .ok_or_else(|| {
            if sources.curse.is_some() {
                "Needs a CurseForge API key (Settings).".to_owned()
            } else {
                "No known source.".to_owned()
            }
        })
}

/// Asks each site about its addons, the sites at once, and says how each
/// addon stands, by its id.
pub(crate) fn check(
    addons: &[Addon],
    tracked: &BTreeMap<String, Tracked>,
    flavor: Flavor,
    keys: &Keys,
) -> Vec<(String, Check)> {
    let mut checks = Vec::with_capacity(addons.len());
    let mut by_tukui = Vec::new();
    let mut by_curse = Vec::new();
    let mut by_wowi = Vec::new();
    let mut by_github = Vec::new();
    for addon in addons {
        let kind = match source_of(addon, tracked.get(&addon.id), keys) {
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
            ) => by_curse.push((addon, *id)),
            (SourceKind::WowInterface, Sources { wowi: Some(id), .. }) => {
                by_wowi.push((addon, *id))
            }
            (
                SourceKind::GitHub,
                Sources {
                    github: Some(repo), ..
                },
            ) => {
                by_github.push((addon, repo.as_str()));
            }
            _ => checks.push((
                addon.id.clone(),
                Check::Unavailable("No known source.".to_owned()),
            )),
        }
    }

    let ids = |of: &[(&Addon, u32)]| of.iter().map(|(_, id)| *id).collect::<Vec<_>>();
    let found: Vec<(&Addon, Found)> = std::thread::scope(|scope| {
        let tukui_ids = scope.spawn(|| {
            let ids: Vec<i32> = by_tukui.iter().map(|(_, id)| *id).collect();
            answered(&by_tukui, || tukui::latest(&ids, flavor))
        });
        let curse_ids = scope.spawn(|| {
            answered(&by_curse, || {
                curseforge::latest(&ids(&by_curse), flavor, &keys.curseforge)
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
                            .map(|&(addon, repo)| {
                                (
                                    addon,
                                    scope.spawn(move || github::latest(repo, flavor, &keys.github)),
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
        [tukui_ids, curse_ids, wowi_ids, repos]
            .into_iter()
            .flat_map(|site| site.join().unwrap_or_default())
            .collect()
    });

    checks.extend(found.into_iter().map(|(addon, found)| {
        let check = match found {
            Ok(latest) => decide(addon, tracked.get(&addon.id), latest),
            Err(check) => check,
        };
        (addon.id.clone(), check)
    }));
    checks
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
        Check::Update(latest)
    } else {
        Check::UpToDate(latest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wow::Installed;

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
        }
    }

    fn keys(curseforge: &str) -> Keys {
        Keys {
            curseforge: curseforge.to_owned(),
            github: String::new(),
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
        let nothing = addon(
            "1",
            Sources {
                wago: Some("x".to_owned()),
                ..Sources::default()
            },
        );
        assert_eq!(
            source_of(&nothing, None, &keys("key")),
            Err("No known source.".to_owned())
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
        let checks = check(&[thing], &BTreeMap::new(), Flavor::Forever, &keys(""));
        assert_eq!(
            checks,
            [(
                "Thing".to_owned(),
                Check::Unavailable("Needs a CurseForge API key (Settings).".to_owned())
            )]
        );
    }
}

//! The addons of an install: its AddOns folders, each read from its TOC
//! file, then grouped into the addons they belong to (one download often
//! holds several folders).

use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    io::{self, BufReader},
    mem::take,
    path::Path,
};

use serde::{Deserialize, Serialize};

use super::{Flavor, Toc, Tracked, toc};

/// How far a folder's parents are followed to the root of its addon.
const MOST_HOPS: usize = 8;
/// The least a common start of folder names takes to name their addon.
const LEAST_PREFIX: usize = 3;

/// A folder of `Interface/AddOns`, and its TOC file.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Folder {
    pub name: String,
    pub toc: Toc,
}

/// Where an addon can be updated from: its id on each site.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Sources {
    pub tukui: Option<i32>,
    pub curse: Option<u32>,
    pub wowi: Option<u32>,
    pub wago: Option<String>,
    pub github: Option<String>,
}

impl Sources {
    /// These ids, each missing one filled from `other`.
    pub(crate) fn or(self, other: Sources) -> Sources {
        Sources {
            tukui: self.tukui.or(other.tukui),
            curse: self.curse.or(other.curse),
            wowi: self.wowi.or(other.wowi),
            wago: self.wago.or(other.wago),
            github: self.github.or(other.github),
        }
    }

    /// Whether `other` names the same addon on some site.
    pub(crate) fn shares(&self, other: &Sources) -> bool {
        fn same<T: PartialEq>(one: &Option<T>, other: &Option<T>) -> bool {
            one.is_some() && one == other
        }
        same(&self.tukui, &other.tukui)
            || same(&self.curse, &other.curse)
            || same(&self.wowi, &other.wowi)
            || same(&self.wago, &other.wago)
            || same(&self.github, &other.github)
    }
}

/// An addon: one folder, or several that come and go together.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Addon {
    /// Its main folder's name.
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub notes: String,
    /// Its folders, the main one first.
    pub folders: Vec<String>,
    pub interfaces: Vec<u32>,
    pub sources: Sources,
    /// The folders of other addons its folders need, each once.
    pub deps: Vec<String>,
}

impl Addon {
    /// Whether one of its interface numbers is `flavor`'s: the game loads
    /// it without asking.
    pub(crate) fn made_for(&self, flavor: Flavor) -> bool {
        let made_for = flavor.interfaces();
        self.interfaces
            .iter()
            .any(|interface| made_for.contains(interface))
    }
}

/// Reads every folder of `addons_dir` that has a TOC file, by name. A
/// missing `addons_dir` holds none.
pub(crate) fn scan(addons_dir: &Path, flavor: Flavor) -> io::Result<Vec<Folder>> {
    let entries = match fs::read_dir(addons_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut folders = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') || !path.is_dir() {
            continue;
        }
        let Some(file) = toc_file(&path, &name, flavor)? else {
            continue;
        };
        let file = BufReader::new(File::open(path.join(file))?);
        let toc = toc::read(file, flavor)?;
        folders.push(Folder { name, toc });
    }
    folders.sort_by_cached_key(|folder| folder.name.to_lowercase());
    Ok(folders)
}

/// The TOC file of the folder `name` at `path` the game loads for
/// `flavor`: the first of its suffixes there is, else the plain one, else
/// the first by name.
fn toc_file(path: &Path, name: &str, flavor: Flavor) -> io::Result<Option<String>> {
    let folder = name.to_lowercase();
    let mut candidates: Vec<(String, String)> = Vec::new();
    for entry in fs::read_dir(path)? {
        let Ok(file) = entry?.file_name().into_string() else {
            continue;
        };
        let lower = file.to_lowercase();
        let Some(stem) = lower.strip_suffix(".toc") else {
            continue;
        };
        let ours = stem
            .strip_prefix(&folder)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('_') || rest.starts_with('-'));
        if ours {
            candidates.push((stem.to_owned(), file));
        }
    }
    candidates.sort();
    let named = |stem: &str| candidates.iter().find(|(held, _)| held == stem);
    let suffixed = flavor.toc_suffixes().iter().find_map(|suffix| {
        let suffix = suffix.to_lowercase();
        named(&format!("{folder}_{suffix}")).or_else(|| named(&format!("{folder}-{suffix}")))
    });
    Ok(suffixed
        .or_else(|| named(&folder))
        .or(candidates.first())
        .map(|(_, file)| file.clone()))
}

/// The folder's own ids.
fn sources_of(toc: &Toc) -> Sources {
    Sources {
        tukui: toc.tukui,
        curse: toc.curse,
        wowi: toc.wowi,
        wago: toc.wago.clone(),
        github: toc.github.clone(),
    }
}

/// Whether the folder has an id of a site that downloads whole addons.
fn has_site(toc: &Toc) -> bool {
    toc.curse.is_some() || toc.wowi.is_some() || toc.tukui.is_some()
}

/// The folder `folders[at]` belongs under, by what the TOC files say.
fn parent_of(folders: &[Folder], by_name: &HashMap<String, usize>, at: usize) -> Option<usize> {
    let folder = &folders[at];
    let lower = folder.name.to_lowercase();
    let not_self = |index: usize| (index != at).then_some(index);
    // A download that lists its folders.
    let listed = folders.iter().position(|other| {
        other
            .toc
            .tukui_folders
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&folder.name))
    });
    if let Some(parent) = listed.and_then(not_self) {
        return Some(parent);
    }
    let toc = &folder.toc;
    if let Some(curse) = toc.curse {
        return folders
            .iter()
            .position(|other| other.toc.curse == Some(curse))
            .and_then(not_self);
    }
    if has_site(toc) {
        return None;
    }
    let needed = toc.deps.iter().find_map(|dep| {
        let parent = *by_name.get(&dep.to_lowercase())?;
        let named = folders[parent].name.to_lowercase();
        (parent != at && lower.starts_with(&named)).then_some(parent)
    });
    if needed.is_some() || toc.group.is_empty() {
        return needed;
    }
    if let Some(&parent) = by_name.get(&toc.group.to_lowercase())
        && parent != at
    {
        return Some(parent);
    }
    folders
        .iter()
        .position(|other| other.toc.group == toc.group && !has_site(&other.toc))
        .and_then(not_self)
}

/// The folders, as the addons they make: what the app installed as one
/// (`tracked`, by its main folder), then the rest by what their TOC files
/// say. By name.
pub(crate) fn group(folders: Vec<Folder>, tracked: &BTreeMap<String, Tracked>) -> Vec<Addon> {
    let by_name: HashMap<String, usize> = folders
        .iter()
        .enumerate()
        .map(|(at, folder)| (folder.name.to_lowercase(), at))
        .collect();
    // The root of each folder's addon.
    let mut root: Vec<Option<usize>> = vec![None; folders.len()];
    for (id, tracked) in tracked {
        let Some(&main) = by_name.get(&id.to_lowercase()) else {
            continue;
        };
        if root[main].is_some() {
            continue;
        }
        root[main] = Some(main);
        for name in &tracked.folders {
            if let Some(&member) = by_name.get(&name.to_lowercase()) {
                root[member].get_or_insert(main);
            }
        }
    }
    let parents: Vec<Option<usize>> = (0..folders.len())
        .map(|at| {
            root[at]
                .is_none()
                .then(|| parent_of(&folders, &by_name, at))
                .flatten()
        })
        .collect();
    for at in 0..folders.len() {
        if root[at].is_some() {
            continue;
        }
        let mut top = at;
        for _ in 0..MOST_HOPS {
            match parents[top] {
                Some(parent) => top = parent,
                None => break,
            }
            if root[top].is_some() {
                break;
            }
        }
        // A parent inside a tracked addon joins it.
        root[at] = Some(root[top].unwrap_or(top));
    }

    let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (at, main) in root.iter().enumerate() {
        let main = main.unwrap_or(at);
        let group = members.entry(main).or_default();
        if at != main {
            group.push(at);
        }
    }
    let mut addons: Vec<Addon> = members
        .into_iter()
        .map(|(main, rest)| addon(&folders, main, &rest))
        .collect();
    // The ids the app found for an addon win over its TOC files'.
    for addon in &mut addons {
        if let Some(entry) = tracked.get(&addon.id) {
            addon.sources = entry.sources.clone().or(take(&mut addon.sources));
        }
    }
    addons.sort_by_cached_key(|addon| addon.name.to_lowercase());
    addons
}

/// The main folder of the ones a download installed (`installed`, read in
/// `folders`): the one most of the others' TOC files name in their deps;
/// then the shortest name; then the first by name.
pub(crate) fn main_of(folders: &[Folder], installed: &[String]) -> Option<String> {
    let toc_of = |name: &str| {
        folders
            .iter()
            .find(|folder| folder.name.eq_ignore_ascii_case(name))
            .map(|folder| &folder.toc)
    };
    let needed_by = |name: &str| {
        installed
            .iter()
            .filter(|other| !other.eq_ignore_ascii_case(name))
            .filter_map(|other| toc_of(other))
            .filter(|toc| toc.deps.iter().any(|dep| dep.eq_ignore_ascii_case(name)))
            .count()
    };
    installed
        .iter()
        .map(|name| {
            (
                std::cmp::Reverse(needed_by(name)),
                name.len(),
                name.to_lowercase(),
                name,
            )
        })
        .min()
        .map(|(_, _, _, name)| name.clone())
}

/// The addon whose main folder is `folders[main]`, with `rest` (by name).
fn addon(folders: &[Folder], main: usize, rest: &[usize]) -> Addon {
    let root = &folders[main];
    let all: Vec<&Folder> = std::iter::once(main)
        .chain(rest.iter().copied())
        .map(|at| &folders[at])
        .collect();
    let first = |of: fn(&Toc) -> &String| {
        all.iter()
            .map(|folder| of(&folder.toc))
            .find(|value| !value.is_empty())
            .cloned()
            .unwrap_or_default()
    };
    let title = if root.toc.title.is_empty() {
        root.name.clone()
    } else {
        root.toc.title.clone()
    };
    let lower = root.name.to_lowercase();
    let under_root = rest
        .iter()
        .all(|&at| folders[at].name.to_lowercase().starts_with(&lower));
    let name = if under_root {
        title
    } else {
        let prefix = common_prefix(all.iter().map(|folder| folder.name.as_str()));
        let prefix = prefix.trim_end_matches(['_', '-']);
        if prefix.chars().count() >= LEAST_PREFIX {
            prefix.to_owned()
        } else {
            title
        }
    };
    Addon {
        id: root.name.clone(),
        name,
        version: first(|toc| &toc.version),
        author: first(|toc| &toc.author),
        notes: first(|toc| &toc.notes),
        folders: all.iter().map(|folder| folder.name.clone()).collect(),
        interfaces: all
            .iter()
            .map(|folder| &folder.toc.interfaces)
            .find(|interfaces| !interfaces.is_empty())
            .cloned()
            .unwrap_or_default(),
        sources: all
            .iter()
            .map(|folder| sources_of(&folder.toc))
            .fold(Sources::default(), Sources::or),
        deps: all
            .iter()
            .flat_map(|folder| &folder.toc.deps)
            .filter(|dep| {
                !all.iter()
                    .any(|folder| folder.name.eq_ignore_ascii_case(dep))
            })
            .fold(Vec::new(), |mut deps: Vec<String>, dep| {
                if !deps.iter().any(|held| held.eq_ignore_ascii_case(dep)) {
                    deps.push(dep.clone());
                }
                deps
            }),
    }
}

/// The longest start every name shares.
fn common_prefix<'a>(mut names: impl Iterator<Item = &'a str>) -> &'a str {
    let Some(first) = names.next() else {
        return "";
    };
    let mut end = first.len();
    for name in names {
        end = first[..end]
            .char_indices()
            .zip(name.chars())
            .find(|((_, a), b)| a != b)
            .map_or(end.min(name.len()), |((at, _), _)| at);
    }
    &first[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{source::SourceKind, wow::Installed};

    /// A folder whose TOC file is `toc`.
    fn folder(name: &str, toc: &str) -> Folder {
        Folder {
            name: name.to_owned(),
            toc: toc::parse(toc, Flavor::Forever),
        }
    }

    fn write(dir: &Path, path: &str, text: &str) {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn the_toc_file_made_for_the_flavor_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "Questie/Questie.toc", "## Title: Not supported\n");
        write(root, "Questie/Questie_Vanilla.toc", "## Title: Vanilla\n");
        write(root, "Questie/Questie_Forever.toc", "## Title: Questie\n");
        write(
            root,
            "QuestieTrace/QuestieTrace-Classic.toc",
            "## Title: Classic\n",
        );
        write(
            root,
            "QuestieTrace/QuestieTrace-Forever.toc",
            "## Title: Trace\n",
        );
        write(root, "Details/Details.toc", "## Title: Plain\n");
        write(root, "Details/Details_Camelot.toc", "## Title: Details\n");
        write(root, "Plain/Plain.toc", "## Title: Plain\n");
        write(root, "Odd/odd_mists.toc", "## Title: Odd\n");
        write(root, "auxForever-bak/auxForever.toc", "## Title: aux\n");
        write(root, ".git/.git.toc", "## Title: hidden\n");
        write(root, "Empty/readme.txt", "");
        let names: Vec<(String, String)> = scan(root, Flavor::Forever)
            .unwrap()
            .into_iter()
            .map(|folder| (folder.name, folder.toc.title))
            .collect();
        let expected = [
            ("Details", "Details"),
            ("Odd", "Odd"),
            ("Plain", "Plain"),
            ("Questie", "Questie"),
            ("QuestieTrace", "Trace"),
        ];
        assert_eq!(names, expected.map(|(a, b)| (a.to_owned(), b.to_owned())));
        assert!(
            scan(&root.join("missing"), Flavor::Forever)
                .unwrap()
                .is_empty()
        );
    }

    /// Folders shaped like a real Forever install.
    fn install() -> Vec<Folder> {
        let mut folders = vec![
            folder(
                "ElvUI",
                "## Title: |cff1784d1ElvUI|r Forever [AllowLoadGameType camelot]\n## Version: v16.02\n## X-Tukui-ProjectID: -2\n## X-Tukui-ProjectFolders: ElvUI, ElvUI_Libraries, ElvUI_Options\n## Group: ElvUI\n",
            ),
            folder(
                "ElvUI_Libraries",
                "## Title: Libraries\n## Version: v16.02\n## Group: ElvUI_Libraries\n",
            ),
            folder(
                "ElvUI_Options",
                "## Title: Options\n## RequiredDeps: ElvUI\n## Group: ElvUI_Options\n",
            ),
            folder(
                "ElvUI_MerathilisUI",
                "## Title: ElvUI MerathilisUI\n## X-Curse-Project-ID: 97589\n## Dependencies: ElvUI, ElvUI_WindTools\n## Group: ElvUI\n",
            ),
            folder(
                "ElvUI_WindTools",
                "## Title: ElvUI WindTools\n## X-Curse-Project-ID: 300361\n## X-WoWI-ID: 25687\n## RequiredDeps: ElvUI\n",
            ),
            folder(
                "Details",
                "## Title: Details! Damage Meter\n## Version: #Details.20261124.15450.172\n## X-Curse-Project-ID: 61284\n## X-Wago-ID: qv63A7Gb\n",
            ),
            folder(
                "Details_Compare2",
                "## Title: Compare\n## RequiredDeps: Details\n",
            ),
            folder(
                "Details_DataStorage",
                "## Title: Storage\n## Dependencies: Details\n",
            ),
            folder(
                "Details_Streamer",
                "## Title: Streamer\n## RequiredDeps: Details\n## X-Wago-ID: VBNB9MGx\n",
            ),
            folder(
                "RatingBuster",
                "## Title: RatingBuster\n## X-Curse-Project-ID: 837687\n## Dependencies: StatLogic\n## Group: RatingBuster\n",
            ),
            folder("StatLogic", "## Title: StatLogic\n## Group: RatingBuster\n"),
            folder(
                "Goldwright",
                "## Title: Goldwright\n## X-Curse-Project-ID: 1796909\n",
            ),
            folder(
                "Questie",
                "## Title: Questie\n## Version: 12.18.0\n## X-Curse-Project-ID: 334372\n",
            ),
            folder("QuestieDB", "## Title: QuestieDB\n## Version: 1.1.10\n"),
            folder("QuestieTrace", "## Title: QuestieTrace\n"),
        ];
        for region in ["EU_Normal", "EU_PvP", "Names_deDE", "US_Normal"] {
            folders.push(folder(
                &format!("GoldwrightData_{region}"),
                "## Title: Goldwright Data\n## Version: 2026.12.07\n## Dependencies: Goldwright\n## X-Curse-Project-ID: 1796919\n",
            ));
        }
        for region in ["EU_Normal_Alliance", "EU_Normal_Horde", "US_PvP_Neutral"] {
            folders.push(folder(
                &format!("GoonbergData_{region}"),
                "## Title: Goonberg Data\n## Version: 2026.12.02\n## Group: GoonbergTerminal\n## Dependencies: GoonbergTerminal\n",
            ));
        }
        folders.sort_by_key(|folder| folder.name.to_lowercase());
        folders
    }

    fn summary(addons: &[Addon]) -> Vec<(&str, &str, Vec<&str>)> {
        addons
            .iter()
            .map(|addon| {
                (
                    addon.name.as_str(),
                    addon.id.as_str(),
                    addon.folders.iter().map(String::as_str).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn folders_are_grouped_into_the_addons_they_belong_to() {
        let addons = group(install(), &BTreeMap::new());
        assert_eq!(
            summary(&addons),
            [
                (
                    "Details! Damage Meter",
                    "Details",
                    vec![
                        "Details",
                        "Details_Compare2",
                        "Details_DataStorage",
                        "Details_Streamer"
                    ]
                ),
                (
                    "ElvUI Forever",
                    "ElvUI",
                    vec!["ElvUI", "ElvUI_Libraries", "ElvUI_Options"]
                ),
                (
                    "ElvUI MerathilisUI",
                    "ElvUI_MerathilisUI",
                    vec!["ElvUI_MerathilisUI"]
                ),
                (
                    "ElvUI WindTools",
                    "ElvUI_WindTools",
                    vec!["ElvUI_WindTools"]
                ),
                ("Goldwright", "Goldwright", vec!["Goldwright"]),
                (
                    "GoldwrightData",
                    "GoldwrightData_EU_Normal",
                    vec![
                        "GoldwrightData_EU_Normal",
                        "GoldwrightData_EU_PvP",
                        "GoldwrightData_Names_deDE",
                        "GoldwrightData_US_Normal"
                    ]
                ),
                (
                    "GoonbergData",
                    "GoonbergData_EU_Normal_Alliance",
                    vec![
                        "GoonbergData_EU_Normal_Alliance",
                        "GoonbergData_EU_Normal_Horde",
                        "GoonbergData_US_PvP_Neutral"
                    ]
                ),
                ("Questie", "Questie", vec!["Questie"]),
                ("QuestieDB", "QuestieDB", vec!["QuestieDB"]),
                ("QuestieTrace", "QuestieTrace", vec!["QuestieTrace"]),
                (
                    "RatingBuster",
                    "RatingBuster",
                    vec!["RatingBuster", "StatLogic"]
                ),
            ]
        );
        let elvui = &addons[1];
        assert_eq!(elvui.version, "v16.02");
        assert_eq!(elvui.sources.tukui, Some(-2));
        let details = &addons[0];
        assert_eq!(details.sources.curse, Some(61284));
        assert_eq!(details.sources.wago.as_deref(), Some("qv63A7Gb"));
        // Its folders name each other: no other addon is needed.
        assert!(elvui.deps.is_empty());
        let windtools = addons
            .iter()
            .find(|addon| addon.id == "ElvUI_WindTools")
            .unwrap();
        assert_eq!(windtools.deps, ["ElvUI"]);
    }

    #[test]
    fn what_the_app_installed_as_one_stays_one() {
        let mut tracked = BTreeMap::new();
        tracked.insert(
            "Questie".to_owned(),
            Tracked {
                folders: vec!["Questie".into(), "QuestieDB".into(), "QuestieTrace".into()],
                installed: Some(Installed {
                    source: SourceKind::CurseForge,
                    version: "12.18.0".into(),
                    file_id: Some(1),
                    file_name: "Questie.zip".into(),
                }),
                ..Tracked::default()
            },
        );
        let addons = group(install(), &tracked);
        let questie = addons.iter().find(|addon| addon.id == "Questie").unwrap();
        assert_eq!(questie.folders, ["Questie", "QuestieDB", "QuestieTrace"]);
        assert_eq!(questie.name, "Questie");
        assert!(!addons.iter().any(|addon| addon.id == "QuestieDB"));
    }

    #[test]
    fn the_ids_the_app_found_are_kept_with_the_addon() {
        let mut tracked = BTreeMap::new();
        tracked.insert(
            "QuestieTrace".to_owned(),
            Tracked {
                sources: Sources {
                    curse: Some(7),
                    ..Sources::default()
                },
                ..Tracked::default()
            },
        );
        let addons = group(install(), &tracked);
        let trace = addons
            .iter()
            .find(|addon| addon.id == "QuestieTrace")
            .unwrap();
        assert_eq!(trace.sources.curse, Some(7));
        assert_eq!(trace.folders, ["QuestieTrace"]);
    }

    #[test]
    fn the_folder_the_others_need_is_the_main_one() {
        let names = |list: &[&str]| {
            list.iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>()
        };
        let dbm = [
            folder("DBM-Core", "## Title: Core\n"),
            folder("DBM-GUI", "## Title: GUI\n## Dependencies: DBM-Core\n"),
            folder(
                "DBM-StatusBarTimers",
                "## Title: Timers\n## RequiredDeps: DBM-Core\n",
            ),
        ];
        assert_eq!(
            main_of(
                &dbm,
                &names(&["DBM-GUI", "DBM-Core", "DBM-StatusBarTimers"])
            )
            .as_deref(),
            Some("DBM-Core")
        );
        let elvui = names(&["ElvUI", "ElvUI_Libraries", "ElvUI_Options"]);
        assert_eq!(main_of(&install(), &elvui).as_deref(), Some("ElvUI"));
        assert_eq!(main_of(&install(), &[]), None);
    }

    #[test]
    fn the_common_start_of_names_is_cut_on_a_character() {
        assert_eq!(common_prefix(["Gold_a", "Gold_b"].into_iter()), "Gold_");
        assert_eq!(common_prefix(["añb", "añc"].into_iter()), "añ");
        assert_eq!(common_prefix(["aé", "aè"].into_iter()), "a");
        assert_eq!(common_prefix(["abc", "ab"].into_iter()), "ab");
    }
}

//! The addon list, as a file another install (or another app) can read,
//! and read back.

use serde::{Deserialize, Serialize};

use super::{Addon, Flavor, Sources};

/// What a list says it is.
const FORMAT: &str = "618wow-addons";
/// The newest version of the list this app reads.
const VERSION: u32 = 1;

#[derive(Serialize)]
struct List<'a> {
    format: &'static str,
    version: u32,
    flavor: Flavor,
    addons: Vec<Entry<'a>>,
}

#[derive(Serialize)]
struct Entry<'a> {
    name: &'a str,
    /// The addon's main folder.
    folder: &'a str,
    version: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    curse: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wowi: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wago: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tukui: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    github: Option<&'a str>,
}

/// `addons` of `flavor`, in their order, as pretty JSON.
pub(crate) fn json<'a>(flavor: Flavor, addons: impl IntoIterator<Item = &'a Addon>) -> String {
    let list = List {
        format: FORMAT,
        version: VERSION,
        flavor,
        addons: addons
            .into_iter()
            .map(|addon| Entry {
                name: &addon.name,
                folder: &addon.id,
                version: &addon.version,
                curse: addon.sources.curse,
                wowi: addon.sources.wowi,
                wago: addon.sources.wago.as_deref(),
                tukui: addon.sources.tukui,
                github: addon.sources.github.as_deref(),
            })
            .collect(),
    };
    serde_json::to_string_pretty(&list).expect("an addon list always serializes")
}

/// An addon of a list read back: what to call it, its main folder, and
/// where it can be installed from.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Listed {
    pub name: String,
    pub folder: String,
    pub sources: Sources,
}

#[derive(Deserialize)]
struct Read {
    format: String,
    version: u32,
    addons: Vec<ReadEntry>,
}

#[derive(Deserialize)]
struct ReadEntry {
    #[serde(default)]
    name: String,
    #[serde(default)]
    folder: String,
    #[serde(flatten)]
    sources: Sources,
}

/// The addons of the list `text`, as [`json`] writes it. The file is
/// anyone's: an id that could reach past its site's page is dropped.
pub(crate) fn read_list(text: &str) -> Result<Vec<Listed>, String> {
    let read: Read =
        serde_json::from_str(text).map_err(|error| format!("Not an addon list: {error}."))?;
    if read.format != FORMAT {
        return Err("Not a 618wow addon list.".to_owned());
    }
    if read.version > VERSION {
        return Err(format!(
            "The list is of a newer 618wow (version {}).",
            read.version
        ));
    }
    Ok(read
        .addons
        .into_iter()
        .map(|entry| Listed {
            name: entry.name,
            folder: entry.folder,
            sources: safe_sources(entry.sources),
        })
        .collect())
}

/// `sources`, of a file that is anyone's, without an id that could reach
/// past its site's page.
pub(crate) fn safe_sources(mut sources: Sources) -> Sources {
    sources.github = sources.github.filter(|repo| is_repo(repo));
    sources.wago = sources
        .wago
        .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric()));
    sources
}

/// Whether `repo` is a GitHub `owner/repo`, and nothing more.
fn is_repo(repo: &str) -> bool {
    let part = |part: Option<&str>| {
        part.is_some_and(|part| {
            !matches!(part, "" | "." | "..")
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
    };
    let mut parts = repo.split('/');
    part(parts.next()) && part(parts.next()) && parts.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_names_each_addon_and_only_the_ids_it_has() {
        let addon = |id: &str, sources: Sources| Addon {
            id: id.to_owned(),
            name: format!("{id} name"),
            version: "1.0".to_owned(),
            author: String::new(),
            notes: String::new(),
            folders: vec![id.to_owned()],
            interfaces: vec![16001],
            sources,
            deps: Vec::new(),
        };
        let addons = [
            addon(
                "ElvUI",
                Sources {
                    tukui: Some(-2),
                    ..Sources::default()
                },
            ),
            addon(
                "AuctionDB",
                Sources {
                    curse: Some(336518),
                    wowi: Some(25159),
                    wago: Some("R4N2zdNL".to_owned()),
                    github: Some("mooreatv/AuctionDB".to_owned()),
                    ..Sources::default()
                },
            ),
        ];
        let value: serde_json::Value =
            serde_json::from_str(&json(Flavor::Forever, &addons)).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "format": "618wow-addons",
                "version": 1,
                "flavor": "forever",
                "addons": [
                    { "name": "ElvUI name", "folder": "ElvUI", "version": "1.0", "tukui": -2 },
                    {
                        "name": "AuctionDB name", "folder": "AuctionDB", "version": "1.0",
                        "curse": 336518, "wowi": 25159, "wago": "R4N2zdNL",
                        "github": "mooreatv/AuctionDB"
                    }
                ]
            })
        );
    }

    #[test]
    fn a_list_is_read_back_and_its_odd_ids_dropped() {
        let addon = |id: &str, sources: Sources| Addon {
            id: id.to_owned(),
            name: format!("{id} name"),
            version: "1.0".to_owned(),
            author: String::new(),
            notes: String::new(),
            folders: vec![id.to_owned()],
            interfaces: Vec::new(),
            sources,
            deps: Vec::new(),
        };
        let sources = Sources {
            curse: Some(336518),
            wago: Some("R4N2zdNL".to_owned()),
            github: Some("mooreatv/AuctionDB".to_owned()),
            ..Sources::default()
        };
        let addons = [
            addon("AuctionDB", sources.clone()),
            addon("Plain", Sources::default()),
        ];
        assert_eq!(
            read_list(&json(Flavor::Forever, &addons)),
            Ok(vec![
                Listed {
                    name: "AuctionDB name".to_owned(),
                    folder: "AuctionDB".to_owned(),
                    sources,
                },
                Listed {
                    name: "Plain name".to_owned(),
                    folder: "Plain".to_owned(),
                    sources: Sources::default(),
                },
            ])
        );

        assert_eq!(
            read_list(r#"{"format": "other", "version": 1, "addons": []}"#),
            Err("Not a 618wow addon list.".to_owned())
        );
        assert_eq!(
            read_list(r#"{"format": "618wow-addons", "version": 2, "addons": []}"#),
            Err("The list is of a newer 618wow (version 2).".to_owned())
        );
        assert!(
            read_list("{}")
                .unwrap_err()
                .starts_with("Not an addon list: ")
        );
        let odd = r#"{"format": "618wow-addons", "version": 1, "addons": [
            {"name": "X", "github": "a/b/../c", "wago": "a/b", "wowi": 7}
        ]}"#;
        assert_eq!(
            read_list(odd),
            Ok(vec![Listed {
                name: "X".to_owned(),
                folder: String::new(),
                sources: Sources {
                    wowi: Some(7),
                    ..Sources::default()
                },
            }])
        );
    }
}

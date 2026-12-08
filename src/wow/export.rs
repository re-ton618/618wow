//! The addon list, as a file another install (or another app) can read.

use serde::Serialize;

use super::{Addon, Flavor};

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
pub(crate) fn json(flavor: Flavor, addons: &[Addon]) -> String {
    let list = List {
        format: "618wow-addons",
        version: 1,
        flavor,
        addons: addons
            .iter()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wow::Sources;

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
}

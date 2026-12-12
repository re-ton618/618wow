//! WoWInterface (MMOUI): many files' details in one request.

use serde::Deserialize;

use super::{Check, Found, Latest, SourceKind, http};
use crate::wow::Flavor;

/// Every file WoWInterface has, with the folders each holds.
const LIST: &str = "https://api.mmoui.com/v4/game/WOW/filelist.json";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    id: u32,
    version: String,
    file_name: String,
    download_uri: String,
    #[serde(default)]
    change_log: String,
}

/// A file of WoWInterface's [`list`].
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Listed {
    id: u32,
    #[serde(default)]
    last_update: u64,
    /// The game versions it is built for.
    #[serde(default)]
    game_versions: Option<Vec<String>>,
    /// The folders it holds.
    #[serde(default)]
    addons: Option<Vec<Folder>>,
}

#[derive(Deserialize)]
struct Folder {
    path: String,
}

/// Every file WoWInterface has.
pub(crate) fn list() -> Result<Vec<Listed>, String> {
    http::get(LIST, &[]).map_err(|failure| failure.said)
}

/// The file of `listed` that holds the addon of `folders` (its main one
/// first), built for `flavor`: one whose folders are all the addon's, its
/// main one among them; the newest where several are.
pub(crate) fn by_folders(listed: &[Listed], folders: &[String], flavor: Flavor) -> Option<u32> {
    let main = folders.first()?;
    let ours = |name: &str| {
        folders
            .iter()
            .any(|folder| folder.eq_ignore_ascii_case(name))
    };
    listed
        .iter()
        .filter(|file| {
            let built = file.game_versions.iter().flatten().any(|version| {
                flavor
                    .game_versions()
                    .iter()
                    .any(|made| version.starts_with(made))
            });
            let held = file.addons.as_deref().unwrap_or_default();
            built
                && held
                    .iter()
                    .any(|folder| folder.path.eq_ignore_ascii_case(main))
                && held.iter().all(|folder| ours(&folder.path))
        })
        .max_by_key(|file| file.last_update)
        .map(|file| file.id)
}

/// The newest file of each of `ids`, in order.
pub(crate) fn latest(ids: &[u32]) -> Vec<Found> {
    let joined: Vec<String> = ids.iter().map(u32::to_string).collect();
    let url = format!(
        "https://api.mmoui.com/v4/game/WOW/filedetails/{}.json",
        joined.join(",")
    );
    match http::get::<Vec<File>>(&url, &[]) {
        Ok(files) => ids.iter().map(|&id| pick(&files, id)).collect(),
        Err(failure) => ids
            .iter()
            .map(|_| Err(Check::Failed(failure.said.clone())))
            .collect(),
    }
}

fn pick(files: &[File], id: u32) -> Found {
    let file = files
        .iter()
        .find(|file| file.id == id)
        .ok_or_else(|| Check::Unavailable("Not on WoWInterface.".to_owned()))?;
    Ok(Latest {
        source: SourceKind::WowInterface,
        version: file.version.clone(),
        file_id: None,
        file_name: file.file_name.clone(),
        download_url: Some(file.download_uri.clone()),
        page_url: Some(format!("https://www.wowinterface.com/downloads/info{id}")),
        changelog: (!file.change_log.trim().is_empty()).then(|| file.change_log.clone()),
        requires: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: &str = r#"[
        {"id":25159,"categoryId":160,"version":"v2.8.4","lastUpdate":1796578668000,
         "checksum":"cbde53b7bceca8fea334b13e70e73692","fileName":"AuctionDB-v2.8.4.zip",
         "downloadUri":"https://cdn.wowinterface.com/downloads/getfile.php?id=25159&d=1796578668&minion",
         "pendingUpdate":0,"title":"Auction House DataBase (AHDB) Classic","author":"MooreaTv"}
    ]"#;

    const LISTED: &str = r#"[
        {"id":1,"lastUpdate":10,"gameVersions":["1.13.7"],"addons":[{"path":"Questie"}]},
        {"id":2,"lastUpdate":20,"gameVersions":["1.15.9"],"addons":[{"path":"Questie"}]},
        {"id":3,"lastUpdate":30,"gameVersions":["1.15.9"],"addons":[{"path":"Questie"},{"path":"Other"}]},
        {"id":4,"lastUpdate":40,"gameVersions":null,"addons":[{"path":"Questie"}]},
        {"id":5,"lastUpdate":50,"gameVersions":["1.15.9"]}
    ]"#;

    #[test]
    fn a_file_is_found_by_the_folders_it_holds_for_the_flavor() {
        let listed: Vec<Listed> = serde_json::from_str(LISTED).unwrap();
        let folders = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        };
        let era = Flavor::ClassicEra;
        assert_eq!(
            by_folders(&listed, &folders(&["Questie", "QuestieDB"]), era),
            Some(2)
        );
        assert_eq!(
            by_folders(&listed, &folders(&["questie", "Other"]), era),
            Some(3)
        );
        assert_eq!(
            by_folders(&listed, &folders(&["Questie"]), Flavor::Retail),
            None
        );
        assert_eq!(by_folders(&listed, &folders(&["QuestieDB"]), era), None);
    }

    #[test]
    fn each_file_is_found_by_its_id() {
        let files: Vec<File> = serde_json::from_str(FILES).unwrap();
        let found = pick(&files, 25159).unwrap();
        assert_eq!(found.version, "v2.8.4");
        assert_eq!(found.file_name, "AuctionDB-v2.8.4.zip");
        assert_eq!(
            found.page_url.as_deref(),
            Some("https://www.wowinterface.com/downloads/info25159")
        );
        assert_eq!(
            pick(&files, 1),
            Err(Check::Unavailable("Not on WoWInterface.".to_owned()))
        );
    }
}

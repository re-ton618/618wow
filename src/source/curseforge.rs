//! CurseForge: needs the user's own API key. Its mods are asked for in
//! batches; a mod whose latest files hold none for the flavor is asked for
//! its files for it.

use serde::Deserialize;

use super::{
    Check, Found, Latest, SourceKind,
    http::{self, Failure},
};
use crate::wow::Flavor;

const API: &str = "https://api.curseforge.com/v1";
/// The most mods asked for in one request.
const BATCH: usize = 50;
/// A file released as final, not beta or alpha.
const RELEASE: u8 = 1;

#[derive(Deserialize)]
struct Mods {
    data: Vec<Mod>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mod {
    id: u32,
    links: Links,
    #[serde(default)]
    latest_files: Vec<File>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Links {
    website_url: Option<String>,
}

#[derive(Deserialize)]
struct Files {
    data: Vec<File>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    id: u64,
    display_name: String,
    file_name: String,
    release_type: u8,
    file_date: String,
    /// `None` where the author keeps the file off other apps.
    download_url: Option<String>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    sortable_game_versions: Vec<Sortable>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sortable {
    game_version_type_id: Option<u32>,
}

/// The newest file of each of `ids` for `flavor`, in order.
pub(crate) fn latest(ids: &[u32], flavor: Flavor, key: &str) -> Vec<Found> {
    let headers = [("x-api-key", key), ("Accept", "application/json")];
    let mut found = Vec::with_capacity(ids.len());
    for batch in ids.chunks(BATCH) {
        let body = serde_json::json!({ "modIds": batch });
        match http::post::<Mods>(&format!("{API}/mods"), &headers, &body) {
            Ok(mods) => found.extend(
                batch
                    .iter()
                    .map(|&id| answer(&mods.data, id, flavor, &headers)),
            ),
            Err(failure) => {
                let check = failed(failure);
                found.extend(batch.iter().map(|_| Err(check.clone())));
            }
        }
    }
    found
}

/// What a failed request says.
fn failed(failure: Failure) -> Check {
    match failure.status {
        Some(401 | 403) => Check::Failed("CurseForge refused the API key.".to_owned()),
        _ => Check::Failed(failure.said),
    }
}

/// The newest file of the mod `id` for `flavor`: among its latest files,
/// else among its files for the flavor.
fn answer(mods: &[Mod], id: u32, flavor: Flavor, headers: &[(&str, &str)]) -> Found {
    let Some(found) = mods.iter().find(|found| found.id == id) else {
        return Err(Check::Unavailable("Not on CurseForge.".to_owned()));
    };
    let page = found.links.website_url.clone();
    if let Some(file) = pick(&found.latest_files, flavor) {
        return Ok(latest_of(file, page));
    }
    let url = format!(
        "{API}/mods/{id}/files?gameVersionTypeId={}&pageSize=20",
        flavor.curse_type()
    );
    let files: Files = http::get(&url, headers).map_err(failed)?;
    pick(&files.data, flavor)
        .map(|file| latest_of(file, page))
        .ok_or_else(|| Check::Unavailable(format!("No {} file on CurseForge.", flavor.label())))
}

/// The newest of `files` made for `flavor`, a release where there is one.
fn pick(files: &[File], flavor: Flavor) -> Option<&File> {
    let made_for = |file: &&File| {
        file.sortable_game_versions
            .iter()
            .any(|version| version.game_version_type_id == Some(flavor.curse_type()))
            || file.game_versions.iter().any(|version| {
                flavor
                    .game_versions()
                    .iter()
                    .any(|start| version.starts_with(start))
            })
    };
    let fitting: Vec<&File> = files.iter().filter(made_for).collect();
    let released = fitting.iter().any(|file| file.release_type == RELEASE);
    fitting
        .into_iter()
        .filter(|file| !released || file.release_type == RELEASE)
        .max_by(|a, b| (&a.file_date, a.id).cmp(&(&b.file_date, b.id)))
}

fn latest_of(file: &File, page_url: Option<String>) -> Latest {
    let version = if file.display_name.is_empty() {
        file.file_name.clone()
    } else {
        file.display_name.clone()
    };
    Latest {
        source: SourceKind::CurseForge,
        version,
        file_id: Some(file.id),
        file_name: file.file_name.clone(),
        download_url: file.download_url.clone(),
        page_url,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODS: &str = r#"{"data":[{
        "id": 334372,
        "links": {"websiteUrl": "https://www.curseforge.com/wow/addons/questie"},
        "latestFiles": [
            {"id": 100, "displayName": "Questie 12.17.0", "fileName": "Questie-v12.17.0.zip",
             "releaseType": 1, "fileDate": "2026-11-01T10:00:00Z",
             "downloadUrl": "https://edge.forgecdn.net/files/100/Questie.zip",
             "gameVersions": ["1.60.1"], "sortableGameVersions": [{"gameVersionTypeId": 88568}]},
            {"id": 101, "displayName": "Questie 12.18.0", "fileName": "Questie-v12.18.0.zip",
             "releaseType": 1, "fileDate": "2026-12-01T10:00:00Z", "downloadUrl": null,
             "gameVersions": ["1.60.1"], "sortableGameVersions": [{"gameVersionTypeId": null}]},
            {"id": 102, "displayName": "Questie 12.19.0-beta", "fileName": "Questie-v12.19.0-beta.zip",
             "releaseType": 2, "fileDate": "2026-12-05T10:00:00Z", "downloadUrl": null,
             "gameVersions": ["1.60.1"], "sortableGameVersions": []},
            {"id": 103, "displayName": "Questie Mists", "fileName": "Questie-mists.zip",
             "releaseType": 1, "fileDate": "2026-12-09T10:00:00Z", "downloadUrl": null,
             "gameVersions": ["5.5.1"], "sortableGameVersions": [{"gameVersionTypeId": 79434}]}
        ]
    }]}"#;

    #[test]
    fn the_newest_release_for_the_flavor_is_picked() {
        let mods: Mods = serde_json::from_str(MODS).unwrap();
        let files = &mods.data[0].latest_files;
        let file = pick(files, Flavor::Forever).unwrap();
        assert_eq!(file.id, 101);
        let latest = latest_of(file, mods.data[0].links.website_url.clone());
        assert_eq!(latest.version, "Questie 12.18.0");
        assert_eq!(latest.file_id, Some(101));
        // The author keeps it off other apps: no URL is made up.
        assert_eq!(latest.download_url, None);
        assert_eq!(pick(files, Flavor::Classic).unwrap().id, 103);
        assert!(pick(files, Flavor::Retail).is_none());
        // Only betas: the newest beta.
        let betas: Vec<File> = serde_json::from_str::<Mods>(MODS)
            .unwrap()
            .data
            .remove(0)
            .latest_files
            .into_iter()
            .filter(|file| file.release_type != RELEASE)
            .collect();
        assert_eq!(pick(&betas, Flavor::Forever).unwrap().id, 102);
        assert_eq!(
            answer(&mods.data, 1, Flavor::Forever, &[]),
            Err(Check::Unavailable("Not on CurseForge.".to_owned()))
        );
    }

    #[test]
    fn a_refused_key_says_so() {
        let refused = Failure {
            status: Some(403),
            said: "HTTP 403.".to_owned(),
        };
        assert_eq!(
            failed(refused),
            Check::Failed("CurseForge refused the API key.".to_owned())
        );
    }
}

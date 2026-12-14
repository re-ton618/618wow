//! CurseForge. With the user's API key its API is asked: mods in
//! batches, a mod whose latest files hold none for the flavor asked for its
//! files for it, and folders that name no site by their fingerprints.
//! Without one, the JSON its own pages read is asked instead ([`web`]):
//! mod by mod, and never by fingerprint.

mod web;

use serde::Deserialize;

use super::{
    Channel, Check, Found, Latest, SourceKind,
    http::{self, Failure},
};
use crate::wow::{Flavor, Installed};

const API: &str = "https://api.curseforge.com/v1";
/// The most mods asked for in one request.
const BATCH: usize = 50;
/// A file's release type: final, beta, alpha.
const RELEASE: u8 = 1;
const BETA: u8 = 2;
const ALPHA: u8 = 3;

#[derive(Deserialize)]
struct Mods {
    data: Vec<Mod>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mod {
    id: u32,
    #[serde(default)]
    slug: String,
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
    /// `dateCreated` on the site's pages.
    #[serde(alias = "dateCreated")]
    file_date: String,
    /// `None` where the author keeps the file off other apps.
    download_url: Option<String>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    sortable_game_versions: Vec<Sortable>,
    /// The game version types it is for, on the site's pages.
    #[serde(default)]
    game_version_type_ids: Vec<u32>,
    /// The folders it holds, each with its fingerprint.
    #[serde(default)]
    modules: Vec<Module>,
    /// The mods it names beside it.
    #[serde(default)]
    dependencies: Vec<Dependency>,
}

/// A mod a file names beside it, and how it needs it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Dependency {
    mod_id: u32,
    relation_type: u8,
}

/// The relation of a mod the file cannot do without.
const REQUIRED: u8 = 3;

#[derive(Deserialize)]
struct Module {
    name: String,
    fingerprint: u32,
}

#[derive(Deserialize)]
struct Fingerprints {
    data: Matches,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Matches {
    #[serde(default)]
    exact_matches: Vec<Match>,
}

#[derive(Deserialize)]
struct Match {
    /// The mod's id.
    id: u32,
    file: File,
}

/// A folder CurseForge knows by its fingerprint: its mod, the file it is
/// of, and that file's folders.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Known {
    pub fingerprint: u32,
    pub curse: u32,
    pub installed: Installed,
    pub folders: Vec<String>,
}

/// What CurseForge knows of the folders whose fingerprints are
/// `fingerprints`: one [`Known`] for each it knows.
pub(crate) fn identify(fingerprints: &[u32], key: &str) -> Result<Vec<Known>, String> {
    let headers = [("x-api-key", key), ("Accept", "application/json")];
    let body = serde_json::json!({ "fingerprints": fingerprints });
    let answer: Fingerprints =
        http::post(&format!("{API}/fingerprints/1"), &headers, &body).map_err(said)?;
    Ok(known(&answer.data.exact_matches, fingerprints))
}

/// One [`Known`] for each of `fingerprints` among the folders of
/// `matches`' files; the first match wins.
fn known(matches: &[Match], fingerprints: &[u32]) -> Vec<Known> {
    fingerprints
        .iter()
        .filter_map(|&fingerprint| {
            let found = matches.iter().find(|found| {
                found
                    .file
                    .modules
                    .iter()
                    .any(|module| module.fingerprint == fingerprint)
            })?;
            let latest = latest_of(&found.file, None);
            Some(Known {
                fingerprint,
                curse: found.id,
                installed: latest.installed(),
                folders: found
                    .file
                    .modules
                    .iter()
                    .map(|module| module.name.clone())
                    .collect(),
            })
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sortable {
    game_version_type_id: Option<u32>,
}

/// The mod an addon whose TOC names no site is, without a key: by a slug of
/// its `folder` or `title`, or among the mods that need one of its
/// `parents` (folder, and mod where known), where one of the mod's files is
/// its `version`. The mod's id and the file installed.
pub(crate) fn recognise(
    folder: &str,
    title: &str,
    version: &str,
    parents: &[(&str, Option<u32>)],
) -> Option<(u32, Installed)> {
    web::recognise(folder, title, version, parents)
}

/// The newest file of each of `ids` for `flavor` on its channel, in order;
/// asked of the site's pages where `key` is empty.
pub(crate) fn latest(ids: &[(u32, Channel)], flavor: Flavor, key: &str) -> Vec<Found> {
    if key.is_empty() {
        return web::latest(ids, flavor);
    }
    let headers = [("x-api-key", key), ("Accept", "application/json")];
    let mut found = Vec::with_capacity(ids.len());
    for batch in ids.chunks(BATCH) {
        let mod_ids: Vec<u32> = batch.iter().map(|(id, _)| *id).collect();
        let body = serde_json::json!({ "modIds": mod_ids });
        match http::post::<Mods>(&format!("{API}/mods"), &headers, &body) {
            Ok(mods) => found.extend(
                batch
                    .iter()
                    .map(|&(id, channel)| answer(&mods.data, id, flavor, channel, &headers)),
            ),
            Err(failure) => {
                let check = failed(failure);
                found.extend(batch.iter().map(|_| Err(check.clone())));
            }
        }
    }
    found
}

/// The mod whose page is `…/wow/addons/<slug>`: its id and newest file for
/// `flavor` on `channel`; asked of the site's pages where `key` is empty.
pub(crate) fn by_slug(
    slug: &str,
    flavor: Flavor,
    key: &str,
    channel: Channel,
) -> Result<(u32, Latest), Check> {
    if key.is_empty() {
        return web::by_slug(slug, flavor, channel);
    }
    let headers = [("x-api-key", key), ("Accept", "application/json")];
    let url = format!("{API}/mods/search?gameId=1&classId=1&slug={slug}");
    let mods: Mods = http::get(&url, &headers).map_err(failed)?;
    let id = mods
        .data
        .iter()
        .find(|found| found.slug.eq_ignore_ascii_case(slug))
        .map(|found| found.id)
        .ok_or_else(|| Check::Unavailable("Not on CurseForge.".to_owned()))?;
    answer(&mods.data, id, flavor, channel, &headers).map(|latest| (id, latest))
}

/// What a failed request says.
fn said(failure: Failure) -> String {
    match failure.status {
        Some(401 | 403) => "CurseForge refused the API key.".to_owned(),
        _ => failure.said,
    }
}

/// The check a failed request makes.
fn failed(failure: Failure) -> Check {
    Check::Failed(said(failure))
}

/// The newest file of the mod `id` for `flavor` on `channel`: among its
/// latest files, else among its files for the flavor.
fn answer(
    mods: &[Mod],
    id: u32,
    flavor: Flavor,
    channel: Channel,
    headers: &[(&str, &str)],
) -> Found {
    let Some(found) = mods.iter().find(|found| found.id == id) else {
        return Err(Check::Unavailable("Not on CurseForge.".to_owned()));
    };
    let page = found.links.website_url.clone();
    if let Some(file) = pick(&found.latest_files, flavor, channel) {
        return Ok(latest_of(file, page));
    }
    let url = format!(
        "{API}/mods/{id}/files?gameVersionTypeId={}&pageSize=20",
        flavor.curse_type()
    );
    let files: Files = http::get(&url, headers).map_err(failed)?;
    pick(&files.data, flavor, channel)
        .map(|file| latest_of(file, page))
        .ok_or_else(|| Check::Unavailable(format!("No {} file on CurseForge.", flavor.label())))
}

/// The newest of `files` made for `flavor` that `channel` allows, else the
/// newest made for it.
fn pick(files: &[File], flavor: Flavor, channel: Channel) -> Option<&File> {
    let made_for = |file: &&File| {
        file.sortable_game_versions
            .iter()
            .any(|version| version.game_version_type_id == Some(flavor.curse_type()))
            || file.game_version_type_ids.contains(&flavor.curse_type())
            || file.game_versions.iter().any(|version| {
                flavor
                    .game_versions()
                    .iter()
                    .any(|start| version.starts_with(start))
            })
    };
    let most = match channel {
        Channel::Stable => RELEASE,
        Channel::Beta => BETA,
        Channel::Alpha => ALPHA,
    };
    let newest = |a: &&File, b: &&File| (&a.file_date, a.id).cmp(&(&b.file_date, b.id));
    let fitting: Vec<&File> = files.iter().filter(made_for).collect();
    fitting
        .iter()
        .copied()
        .filter(|file| file.release_type <= most)
        .max_by(newest)
        .or_else(|| fitting.iter().copied().max_by(newest))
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
        changelog: None,
        requires: file
            .dependencies
            .iter()
            .filter(|dependency| dependency.relation_type == REQUIRED)
            .map(|dependency| dependency.mod_id)
            .collect(),
    }
}

/// The notes on the file `file_id` of the mod `mod_id`, as CurseForge
/// keeps them (HTML); asked of the site's pages where `key` is empty.
pub(crate) fn changelog(mod_id: u32, file_id: u64, key: &str) -> Result<String, String> {
    if key.is_empty() {
        return web::changelog(mod_id, file_id);
    }
    #[derive(Deserialize)]
    struct Changelog {
        data: String,
    }
    let headers = [("x-api-key", key), ("Accept", "application/json")];
    let url = format!("{API}/mods/{mod_id}/files/{file_id}/changelog");
    http::get::<Changelog>(&url, &headers)
        .map(|changelog| changelog.data)
        .map_err(said)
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
        let file = pick(files, Flavor::Forever, Channel::Stable).unwrap();
        assert_eq!(file.id, 101);
        let latest = latest_of(file, mods.data[0].links.website_url.clone());
        assert_eq!(latest.version, "Questie 12.18.0");
        assert_eq!(latest.file_id, Some(101));
        // The author keeps it off other apps: no URL is made up.
        assert_eq!(latest.download_url, None);
        assert_eq!(
            pick(files, Flavor::Classic, Channel::Stable).unwrap().id,
            103
        );
        assert!(pick(files, Flavor::Retail, Channel::Stable).is_none());
        // A newer beta on the beta channel; nothing newer on the alpha's.
        assert_eq!(pick(files, Flavor::Forever, Channel::Beta).unwrap().id, 102);
        assert_eq!(
            pick(files, Flavor::Forever, Channel::Alpha).unwrap().id,
            102
        );
        // Only betas: the newest beta.
        let betas: Vec<File> = serde_json::from_str::<Mods>(MODS)
            .unwrap()
            .data
            .remove(0)
            .latest_files
            .into_iter()
            .filter(|file| file.release_type != RELEASE)
            .collect();
        assert_eq!(
            pick(&betas, Flavor::Forever, Channel::Stable).unwrap().id,
            102
        );
        assert_eq!(
            answer(&mods.data, 1, Flavor::Forever, Channel::Stable, &[]),
            Err(Check::Unavailable("Not on CurseForge.".to_owned()))
        );
    }

    #[test]
    fn a_file_s_required_mods_are_kept() {
        let file: File = serde_json::from_str(
            r#"{"id": 1, "displayName": "A", "fileName": "a.zip", "releaseType": 1,
                "fileDate": "2026-12-01T10:00:00Z", "downloadUrl": null,
                "dependencies": [{"modId": 5, "relationType": 3},
                                 {"modId": 6, "relationType": 2}]}"#,
        )
        .unwrap();
        assert_eq!(latest_of(&file, None).requires, [5]);
    }

    #[test]
    fn a_fingerprint_finds_its_mod_file_and_folders() {
        let answer = r#"{"data":{"isCacheBuilt":true,"exactMatches":[{
            "id": 61284,
            "file": {"id": 7001, "displayName": "Details 20261124", "fileName": "Details.zip",
                     "releaseType": 1, "fileDate": "2026-11-24T10:00:00Z", "downloadUrl": null,
                     "modules": [{"name": "Details", "fingerprint": 11},
                                 {"name": "Details_Compare2", "fingerprint": 12}]}
        }],"exactFingerprints":[11],"partialMatches":[]}}"#;
        let answer: Fingerprints = serde_json::from_str(answer).unwrap();
        let found = known(&answer.data.exact_matches, &[11, 99]);
        assert_eq!(
            found,
            [Known {
                fingerprint: 11,
                curse: 61284,
                installed: Installed {
                    source: SourceKind::CurseForge,
                    version: "Details 20261124".to_owned(),
                    file_id: Some(7001),
                    file_name: "Details.zip".to_owned(),
                },
                folders: vec!["Details".to_owned(), "Details_Compare2".to_owned()],
            }]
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

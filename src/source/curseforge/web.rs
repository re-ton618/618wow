//! CurseForge without a key: the JSON its own pages read, at
//! `www.curseforge.com/api/v1`, or at the proxy the build names in its
//! place (`CURSEFORGE_PROXY`, see `worker/curseforge`). It answers one mod
//! a request, knows no fingerprints and searches nothing: a slug, a link's
//! or one made of an addon's folder or title, is looked up on cfwidget.
//! Files download from CurseForge's CDN, through the site's redirect.

use serde::Deserialize;

use super::{Files, latest_of, pick};
use crate::{
    source::{
        Channel, Check, Found, Latest, SourceKind,
        http::{self, Failure},
    },
    wow::{self, Flavor, Installed},
};

/// Where the site's JSON is asked: the proxy the build names, else the site
/// (also where the variable is set but empty, as an unset CI variable is).
const BASE: &str = match option_env!("CURSEFORGE_PROXY") {
    Some(base) if !base.is_empty() => base,
    _ => "https://www.curseforge.com/api/v1",
};
/// Where a mod is looked up by its slug or id, with all its files: the
/// site's own search and mod pages turn apps away.
const WIDGET: &str = "https://api.cfwidget.com";
/// How many pages of a mod's dependents are read when looking for one.
const DEPENDENT_PAGES: u32 = 3;
/// How many pages of a mod's files, and how many files a page, are read
/// when looking for the one installed.
const FILE_PAGES: u32 = 4;
const FILES_A_PAGE: usize = 50;
/// How many slugs of a title less its last words are tried.
const SHORTER_TITLES: usize = 4;
/// How many mods are asked about at once.
const AT_ONCE: usize = 6;
/// The relation of a mod another cannot do without, as the site names it.
const REQUIRED: &str = "RequiredDependency";

/// The newest file of each of `ids` for `flavor` on its channel, in order.
pub(super) fn latest(ids: &[(u32, Channel)], flavor: Flavor) -> Vec<Found> {
    ids.chunks(AT_ONCE)
        .flat_map(|chunk| {
            std::thread::scope(|scope| {
                let asking: Vec<_> = chunk
                    .iter()
                    .map(|&(id, channel)| scope.spawn(move || newest(id, flavor, channel)))
                    .collect();
                asking
                    .into_iter()
                    .map(|asked| {
                        asked
                            .join()
                            .unwrap_or_else(|_| Err(Check::Failed("The check stopped.".to_owned())))
                    })
                    .collect::<Vec<_>>()
            })
        })
        .collect()
}

/// A mod as cfwidget knows it. Only its id is read: the files it lists
/// lag the site's by days.
#[derive(Deserialize)]
struct Widget {
    id: u32,
}

/// A file of a mod: its id, the name it is shown by and its file name.
#[derive(Deserialize)]
struct Listed {
    id: u64,
    #[serde(default)]
    display: String,
    #[serde(default)]
    name: String,
}

/// The mod cfwidget knows by `slug`. cfwidget learns a new mod's slug only
/// after a while.
fn widget(slug: &str) -> Result<Widget, Failure> {
    http::get(&format!("{WIDGET}/wow/addons/{slug}"), &[])
}

/// The mod `id` and its file that is `version` ([`file_of`]), among its
/// newest files as the site lists them now, a page at a time.
fn installed_of(id: u32, version: &str) -> Option<(u32, Installed)> {
    for index in 0..FILE_PAGES {
        let url = format!(
            "{BASE}/mods/{id}/files?pageIndex={index}&pageSize={FILES_A_PAGE}&sort=dateCreated&sortDescending=true"
        );
        let files: Files = match http::get(&url, &[]) {
            Ok(files) => files,
            Err(failure) => {
                log::warn!(
                    "618wow: unable to ask CurseForge for the files of {id}: {}",
                    failure.said
                );
                return None;
            }
        };
        let listed: Vec<Listed> = files
            .data
            .iter()
            .map(|file| Listed {
                id: file.id,
                display: file.display_name.clone(),
                name: file.file_name.clone(),
            })
            .collect();
        if let Some(file) = file_of(&listed, version) {
            let shown = if file.display.is_empty() {
                &file.name
            } else {
                &file.display
            };
            return Some((
                id,
                Installed {
                    source: SourceKind::CurseForge,
                    version: shown.clone(),
                    file_id: Some(file.id),
                    file_name: file.name.clone(),
                },
            ));
        }
        if listed.len() < FILES_A_PAGE {
            break;
        }
    }
    None
}

/// A mod that needs another, as the site lists it.
#[derive(Deserialize)]
struct Dependent {
    id: u32,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    name: String,
}

/// The mods that need the mod `id`: its first few pages of them.
fn dependents(id: u32) -> Vec<Dependent> {
    #[derive(Deserialize)]
    struct Page {
        data: Vec<Dependent>,
    }
    let mut all = Vec::new();
    for index in 0..DEPENDENT_PAGES {
        let url = format!("{BASE}/mods/{id}/dependents?page={index}");
        match http::get::<Page>(&url, &[]) {
            Ok(page) if !page.data.is_empty() => {
                let full = page.data.len() >= 20;
                all.extend(page.data);
                if !full {
                    break;
                }
            }
            Ok(_) => break,
            Err(failure) => {
                log::warn!(
                    "618wow: unable to ask CurseForge what needs {id}: {}",
                    failure.said
                );
                break;
            }
        }
    }
    all
}

/// What a link whose slug cfwidget does not know (yet) says.
pub(super) const SLUG_UNKNOWN: &str = "CurseForge's page could not be looked up by its name: \
     paste its Install button's link, or curseforge.com/projects/ and its Project ID \
     (under About on the page).";

/// The mod whose page is `…/wow/addons/<slug>`: its id and newest file for
/// `flavor` on `channel`.
pub(super) fn by_slug(
    slug: &str,
    flavor: Flavor,
    channel: Channel,
) -> Result<(u32, Latest), Check> {
    let widget = widget(slug).map_err(|failure| match failure.status {
        Some(404) => Check::Unavailable(SLUG_UNKNOWN.to_owned()),
        _ => Check::Failed(failure.said),
    })?;
    newest(widget.id, flavor, channel).map(|latest| (widget.id, latest))
}

/// The mod an addon whose TOC names no site is, and the file of it
/// installed. Looked for by the slugs its main `folder` and `title` make
/// ([`slugs`]), then among the mods that need one of its `parents` (the
/// folders it needs of its own family, each with its mod where known): a
/// mod of one of its slugs, or any where a parent has three dependents or
/// fewer. Taken only where one of the mod's files is the addon's own
/// `version`, so a mod that merely shares the name, or one older than the
/// addon, is not.
pub(super) fn recognise(
    folder: &str,
    title: &str,
    version: &str,
    parents: &[(&str, Option<u32>)],
) -> Option<(u32, Installed)> {
    if !version.chars().any(|char| char.is_ascii_digit()) {
        return None;
    }
    let ours = slugs(folder, title);
    ours.iter()
        .find_map(|slug| installed_of(asked(widget(slug), slug)?.id, version))
        .or_else(|| {
            parents.iter().find_map(|&(parent, known)| {
                let id = known.or_else(|| {
                    slugs(parent, parent)
                        .iter()
                        .find_map(|slug| asked(widget(slug), slug).map(|widget| widget.id))
                })?;
                let dependents = dependents(id);
                let named: Vec<u32> = dependents
                    .iter()
                    .filter(|dependent| {
                        ours.contains(&dependent.slug)
                            || ours.contains(&slug(&dependent.name, false, false))
                    })
                    .map(|dependent| dependent.id)
                    .collect();
                let tried = if named.is_empty() && dependents.len() <= 3 {
                    dependents.iter().map(|dependent| dependent.id).collect()
                } else {
                    named
                };
                tried.into_iter().find_map(|id| installed_of(id, version))
            })
        })
}

/// What cfwidget answered about `what`, where it knew it.
fn asked(answer: Result<Widget, Failure>, what: &str) -> Option<Widget> {
    answer
        .map_err(|failure| {
            if failure.status != Some(404) {
                log::warn!(
                    "618wow: unable to ask cfwidget about {what}: {}",
                    failure.said
                );
            }
        })
        .ok()
}

/// The slugs an addon's page may have, the likeliest first, each once: its
/// `folder` and `title` as they are, split where their words' capitals
/// start (`LayerSwap` → `layer-swap`), and the title without the text it
/// colours (`QuestieDB|cFF00FF00 v1.1.14|r` → `questiedb`).
/// The slugs an addon's page may have, the likeliest first, each once: its
/// `folder` and `title` as they are, split where their words' capitals
/// start (`LayerSwap` → `layer-swap`), the title without the text it
/// colours (`QuestieDB|cFF00FF00 v1.1.14|r` → `questiedb`), then the
/// title less its last words, down to two (`MarketGhoul Forever Data: US
/// Normal Alliance` → `marketghoul-forever-data-us`).
fn slugs(folder: &str, title: &str) -> Vec<String> {
    let plain = slug(title, true, false);
    let words: Vec<&str> = plain.split('-').collect();
    let shorter = (2..words.len())
        .rev()
        .take(SHORTER_TITLES)
        .map(|count| words[..count].join("-"));
    let mut slugs: Vec<String> = Vec::new();
    for slug in [
        slug(folder, false, false),
        slug(title, false, false),
        plain.clone(),
        slug(folder, false, true),
        slug(title, true, true),
    ]
    .into_iter()
    .chain(shorter)
    {
        if !slug.is_empty() && !slugs.contains(&slug) {
            slugs.push(slug);
        }
    }
    slugs
}

/// A slug made of `text`: its letters and digits, lowercased, each run of
/// the rest one `-`; the game's colour codes (`|cffrrggbb`, `|r`) left out,
/// and with `uncoloured` the text they colour too. With `words`, a `-` also
/// where a capital starts a word (`LayerSwap`, `XPMeter`).
fn slug(text: &str, uncoloured: bool, words: bool) -> String {
    let mut plain: Vec<char> = Vec::new();
    let mut coloured = false;
    let mut chars = text.chars();
    while let Some(char) = chars.next() {
        if char != '|' {
            if !(uncoloured && coloured) {
                plain.push(char);
            }
            continue;
        }
        match chars.next() {
            Some('c' | 'C') => {
                chars.by_ref().take(8).for_each(drop);
                coloured = true;
            }
            Some('r' | 'R') => coloured = false,
            _ => {}
        }
    }
    let mut slug = String::new();
    for (at, &char) in plain.iter().enumerate() {
        if !char.is_ascii_alphanumeric() {
            if !slug.is_empty() && !slug.ends_with('-') {
                slug.push('-');
            }
            continue;
        }
        let before = at.checked_sub(1).map(|at| plain[at]);
        let after = plain.get(at + 1).copied();
        let starts_word = char.is_ascii_uppercase()
            && before.is_some_and(|before| {
                before.is_ascii_lowercase()
                    || before.is_ascii_digit()
                    || (before.is_ascii_uppercase()
                        && after.is_some_and(|after| after.is_ascii_lowercase()))
            });
        if words && starts_word && !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        slug.push(char.to_ascii_lowercase());
    }
    slug.trim_end_matches('-').to_owned()
}

/// The one of `files` that is `version`: the one shown as it, else the
/// newest whose name holds it whole (`2.5.0` in `v2.5.0-forever`, not in
/// `2.5.01` or `12.5.0`).
/// The one of `files` that is `version` ([`wow::same`]): the newest that
/// is it whole, else the newest that is its numbers (`0.9.0.1` of
/// `forever-0.9.0.1` in `auxForever 0.9.0.1`).
/// The one of `files` that is `version`: the newest shown or named as it
/// exactly, else the newest that holds it whole ([`wow::same`]), else the
/// newest that holds its numbers (`0.9.0.1` of `forever-0.9.0.1` in
/// `auxForever 0.9.0.1`).
/// The one of `files` that is `version`: the newest shown or named as it
/// exactly, else the newest that holds it whole ([`wow::same`]), else the
/// newest that holds its numbers in the same order, however they are
/// joined (`0.9.0.1` of `forever-0.9.0.1` in `auxForever 0.9.0.1`,
/// `2026.12.01` in `GoonbergData-2026-12-01.zip`).
fn file_of<'a>(files: &'a [Listed], version: &str) -> Option<&'a Listed> {
    let normal = |text: &str| {
        let text = text.trim().to_lowercase();
        let text = text.strip_suffix(".zip").unwrap_or(&text);
        text.strip_prefix('v').unwrap_or(text).to_owned()
    };
    let is = |version: &str, file: &&Listed| {
        wow::same(version, &file.display) || wow::same(version, &file.name)
    };
    let version = version.trim().trim_start_matches('#');
    let exact = normal(version);
    files
        .iter()
        .find(|file| normal(&file.display) == exact || normal(&file.name) == exact)
        .or_else(|| files.iter().find(|file| is(version, file)))
        .or_else(|| {
            let ours = numbers(version)?;
            files.iter().find(|file| {
                runs(&file.display)
                    .into_iter()
                    .chain(runs(&file.name))
                    .any(|run| run == ours)
            })
        })
}

/// The longest run of digits and dots in `version`, where it is three
/// characters or more: a lone `0` or `12` names no build.
/// The longest run of numbers in `version` ([`runs`]), where it names a
/// build: two numbers or more, or one of four digits or more (a lone `0` or
/// `12` names none).
fn numbers(version: &str) -> Option<Vec<String>> {
    runs(version)
        .into_iter()
        .max_by_key(Vec::len)
        .filter(|run| run.len() >= 2 || run.first().is_some_and(|number| number.len() >= 4))
}

/// The runs of numbers in `text`: digits joined by `.`, `-` or `_` with a
/// digit after it, each number without its leading zeros (`2026-12-01`
/// and `2026.12.1` are one run, `2026 12 1`).
fn runs(text: &str) -> Vec<Vec<String>> {
    let chars: Vec<char> = text.chars().collect();
    let mut runs: Vec<Vec<String>> = Vec::new();
    let mut run: Vec<String> = Vec::new();
    let mut number = String::new();
    for (at, &char) in chars.iter().enumerate() {
        if char.is_ascii_digit() {
            number.push(char);
            continue;
        }
        if !number.is_empty() {
            let trimmed = number.trim_start_matches('0');
            run.push(if trimmed.is_empty() { "0" } else { trimmed }.to_owned());
            number.clear();
        }
        let joins = matches!(char, '.' | '-' | '_')
            && !run.is_empty()
            && chars.get(at + 1).is_some_and(char::is_ascii_digit);
        if !joins && !run.is_empty() {
            runs.push(std::mem::take(&mut run));
        }
    }
    if !number.is_empty() {
        let trimmed = number.trim_start_matches('0');
        run.push(if trimmed.is_empty() { "0" } else { trimmed }.to_owned());
    }
    if !run.is_empty() {
        runs.push(run);
    }
    runs
}

/// The notes on the file `file_id` of the mod `mod_id` (HTML).
pub(super) fn changelog(mod_id: u32, file_id: u64) -> Result<String, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Changelog {
        changelog_body: String,
    }
    let url = format!("{BASE}/mods/{mod_id}/files/{file_id}/change-log");
    http::get::<Changelog>(&url, &[])
        .map(|changelog| changelog.changelog_body)
        .map_err(said)
}

/// The newest file of the mod `id` for `flavor` on `channel`, among its
/// latest files for the flavor.
fn newest(id: u32, flavor: Flavor, channel: Channel) -> Found {
    let url = format!(
        "{BASE}/mods/{id}/files?gameFlavorId={}&pageSize=20&sort=dateCreated&sortDescending=true",
        flavor.curse_type()
    );
    let files: Files = http::get(&url, &[]).map_err(failed)?;
    let file = pick(&files.data, flavor, channel)
        .ok_or_else(|| Check::Unavailable(format!("No {} file on CurseForge.", flavor.label())))?;
    let page = format!("https://www.curseforge.com/projects/{id}");
    Ok(Latest {
        download_url: Some(format!("{BASE}/mods/{id}/files/{}/download", file.id)),
        requires: required(id),
        ..latest_of(file, Some(page))
    })
}

/// The mods the mod `id` cannot do without: the site names them for the
/// mod, not for each file. None where it could not be asked.
fn required(id: u32) -> Vec<u32> {
    #[derive(Deserialize)]
    struct Dependencies {
        data: Vec<Dependency>,
    }
    #[derive(Deserialize)]
    struct Dependency {
        id: u32,
        #[serde(rename = "type")]
        relation: String,
    }
    match http::get::<Dependencies>(&format!("{BASE}/mods/{id}/dependencies"), &[]) {
        Ok(found) => needed(
            found
                .data
                .into_iter()
                .map(|found| (found.id, found.relation)),
        ),
        Err(failure) => {
            log::warn!(
                "618wow: unable to ask CurseForge what {id} needs: {}",
                failure.said
            );
            Vec::new()
        }
    }
}

/// The ids of `dependencies` the mod cannot do without.
fn needed(dependencies: impl IntoIterator<Item = (u32, String)>) -> Vec<u32> {
    dependencies
        .into_iter()
        .filter(|(_, relation)| relation == REQUIRED)
        .map(|(id, _)| id)
        .collect()
}

/// What a failed request says: the site turns away what looks like a bot.
fn said(failure: Failure) -> String {
    match failure.status {
        Some(403 | 429) => "CurseForge's site turned the request away; try again later.".to_owned(),
        _ => failure.said,
    }
}

fn failed(failure: Failure) -> Check {
    Check::Failed(said(failure))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two files as the site's pages list them, the newer an alpha.
    const FILES: &str = r#"{"data":[
        {"id": 10187926, "dateCreated": "2026-12-10T12:44:36.42Z", "dateModified": "2026-12-10T12:48:44Z",
         "displayName": "Details.20261210", "fileName": "Details-20261210.zip", "status": 4,
         "projectId": 61284, "releaseType": 1, "gameVersions": ["12.1.7", "1.60.1"],
         "gameVersionTypeIds": [517, 88568]},
        {"id": 10187999, "dateCreated": "2026-12-11T09:00:00Z",
         "displayName": "Details.alpha", "fileName": "Details-alpha.zip",
         "releaseType": 3, "gameVersions": ["12.1.7"], "gameVersionTypeIds": [517]}
    ],"pagination":{"index":0,"pageSize":20,"totalCount":2}}"#;

    #[test]
    fn the_site_s_files_are_picked_for_the_flavor_and_channel() {
        let files: Files = serde_json::from_str(FILES).unwrap();
        let file = pick(&files.data, Flavor::Retail, Channel::Stable).unwrap();
        assert_eq!(file.id, 10187926);
        assert_eq!(latest_of(file, None).version, "Details.20261210");
        assert_eq!(
            pick(&files.data, Flavor::Retail, Channel::Alpha)
                .unwrap()
                .id,
            10187999
        );
        assert_eq!(
            pick(&files.data, Flavor::Forever, Channel::Alpha)
                .unwrap()
                .id,
            10187926
        );
        assert!(pick(&files.data, Flavor::Classic, Channel::Stable).is_none());
    }

    #[test]
    fn an_addon_s_folder_and_title_make_slugs() {
        assert_eq!(slugs("NeedRoll", "NeedRoll"), ["needroll", "need-roll"]);
        assert_eq!(slugs("LayerSwap", "LayerSwap"), ["layerswap", "layer-swap"]);
        assert_eq!(slugs("XPMeter", "XP Meter"), ["xpmeter", "xp-meter"]);
        assert_eq!(
            slugs("QuestieDB", "QuestieDB|cFF00FF00 v1.1.14|r"),
            ["questiedb", "questiedb-v1-1-14", "questie-db"]
        );
        assert_eq!(
            slugs("ElvUI_WindTools", "|cff1784d1ElvUI|r Windtools"),
            ["elvui-windtools", "windtools", "elv-ui-wind-tools"]
        );
        assert_eq!(
            slugs(
                "MarketWatch_Data_US_Normal_Alliance",
                "MarketGhoul Forever Data: US Normal Alliance"
            ),
            [
                "marketwatch-data-us-normal-alliance",
                "marketghoul-forever-data-us-normal-alliance",
                "market-watch-data-us-normal-alliance",
                "market-ghoul-forever-data-us-normal-alliance",
                "marketghoul-forever-data-us-normal",
                "marketghoul-forever-data-us",
                "marketghoul-forever-data",
                "marketghoul-forever",
            ]
        );
        assert_eq!(
            slug("Details! Damage Meter", false, false),
            "details-damage-meter"
        );
    }

    #[test]
    fn a_mod_is_taken_only_with_the_addon_s_own_version() {
        let files: Vec<Listed> = serde_json::from_str(
            r#"[{"id": 3, "display": "v2.6.0-forever", "name": "NeedRoll-v2.6.0-forever.zip"},
                {"id": 2, "display": "v2.5.0-forever", "name": "NeedRoll-v2.5.0-forever.zip"},
                {"id": 1, "display": "v12.5.0", "name": "x.zip"}]"#,
        )
        .unwrap();
        assert_eq!(file_of(&files, "v2.5.0").unwrap().id, 2);
        assert!(file_of(&files, "2.5").is_none());
        assert!(file_of(&files, "2.4.0").is_none());
        let details: Vec<Listed> = serde_json::from_str(
            r#"[{"id": 9, "display": "Details.20261210.15472.172-1-gfd6b62d", "name": "a.zip"},
                {"id": 8, "display": "Details.20261210.15472.172", "name": "b.zip"}]"#,
        )
        .unwrap();
        assert_eq!(
            file_of(&details, "#Details.20261210.15472.172").unwrap().id,
            8
        );
    }

    #[test]
    fn a_version_is_matched_by_its_numbers_where_it_is_written_otherwise() {
        let files: Vec<Listed> = serde_json::from_str(
            r#"[{"id": 5, "display": "LayerSwap-1.14.84", "name": "LayerSwap-1.14.84.zip"},
                {"id": 4, "display": "LayerSwap-1.14.79", "name": "LayerSwap-1.14.79.zip"},
                {"id": 3, "display": "auxForever 0.9.0.1", "name": "auxForever-0.9.0.1.zip"},
                {"id": 2, "display": "MarketGhoul Forever 1.23.0", "name": "m.zip"}]"#,
        )
        .unwrap();
        assert_eq!(file_of(&files, "1.14.79").unwrap().id, 4);
        assert_eq!(file_of(&files, "forever-0.9.0.1").unwrap().id, 3);
        assert!(file_of(&files, "0").is_none());
        assert_eq!(numbers("forever-0.9.0.1").unwrap(), ["0", "9", "0", "1"]);
        assert_eq!(numbers("v12"), None);
        assert_eq!(numbers("0"), None);
        assert_eq!(numbers("1797227703").unwrap(), ["1797227703"]);
    }

    #[test]
    fn dated_versions_match_however_their_numbers_are_joined() {
        let files: Vec<Listed> = serde_json::from_str(
            r#"[{"id": 3, "display": "Goonberg Data 2026.12.14", "name": "GoonbergData-2026.12.14.zip"},
                {"id": 2, "display": "Goonberg Data 2026.12.02", "name": "GoonbergData-2026.12.02.zip"},
                {"id": 1, "display": "GoonbergData-2026-12-01.zip", "name": "GoonbergData-2026-12-01.zip"}]"#,
        )
        .unwrap();
        assert_eq!(file_of(&files, "2026.12.02").unwrap().id, 2);
        assert_eq!(file_of(&files, "2026.12.01").unwrap().id, 1);
        assert_eq!(file_of(&files, "2026.12.1").unwrap().id, 1);
        assert!(file_of(&files, "2026.12").is_none());
        assert_eq!(
            runs("Details.20261210.15472.172-1-gfd6b62d")[0],
            ["20261210", "15472", "172", "1"]
        );
        assert_eq!(runs("v2.5.0-forever"), [["2", "5", "0"]]);
    }

    #[test]
    fn only_required_mods_are_kept() {
        let found = [
            (14320, "EmbeddedLibrary".to_owned()),
            (3358, "RequiredDependency".to_owned()),
            (5, "OptionalDependency".to_owned()),
        ];
        assert_eq!(needed(found), [3358]);
    }

    #[test]
    fn a_turned_away_request_says_so() {
        let refused = Failure {
            status: Some(403),
            said: "HTTP 403.".to_owned(),
        };
        assert_eq!(
            said(refused),
            "CurseForge's site turned the request away; try again later."
        );
    }
}

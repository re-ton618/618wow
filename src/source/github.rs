//! GitHub: a repository's newest release that has a zip of the addon.

use serde::Deserialize;

use super::{Channel, Check, Found, Latest, SourceKind, http};
use crate::wow::Flavor;

/// Words in a zip's name that say it is for some flavor.
const FLAVOR_WORDS: [&str; 13] = [
    "classic", "vanilla", "era", "tbc", "bcc", "wrath", "cata", "mop", "mists", "retail",
    "mainline", "forever", "camelot",
];

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
    /// The release's notes, in Markdown.
    #[serde(default)]
    body: Option<String>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// The newest release of `repo` (`owner/name`) with a zip for `flavor` on
/// `channel`. `token` lifts GitHub's limit on requests, where there is one.
pub(crate) fn latest(repo: &str, flavor: Flavor, token: &str, channel: Channel) -> Found {
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=10");
    let bearer = format!("Bearer {token}");
    let mut headers = vec![("Accept", "application/vnd.github+json")];
    if !token.is_empty() {
        headers.push(("Authorization", bearer.as_str()));
    }
    let releases: Vec<Release> =
        http::get(&url, &headers).map_err(|failure| match failure.status {
            Some(403 | 429) => {
                Check::Failed("GitHub's rate limit is reached; add a token in Settings.".to_owned())
            }
            Some(404) => Check::Unavailable("No such GitHub repository.".to_owned()),
            _ => Check::Failed(failure.said),
        })?;
    pick(&releases, flavor, channel)
        .ok_or_else(|| Check::Unavailable("No release on GitHub.".to_owned()))
}

/// The first published release with a zip for `flavor`; prereleases count
/// past the stable channel.
fn pick(releases: &[Release], flavor: Flavor, channel: Channel) -> Option<Latest> {
    releases
        .iter()
        .filter(|release| !release.draft && (channel != Channel::Stable || !release.prerelease))
        .find_map(|release| {
            let asset = pick_asset(&release.assets, flavor)?;
            Some(Latest {
                source: SourceKind::GitHub,
                version: clean_tag(&release.tag_name),
                file_id: None,
                file_name: asset.name.clone(),
                download_url: Some(asset.browser_download_url.clone()),
                page_url: Some(release.html_url.clone()),
                changelog: release.body.clone().filter(|body| !body.trim().is_empty()),
                requires: Vec::new(),
            })
        })
}

/// The zip of `assets` for `flavor` (the ones without libraries left out):
/// the only one, else the first named for the flavor, else the first named
/// for none, else the first.
fn pick_asset(assets: &[Asset], flavor: Flavor) -> Option<&Asset> {
    let zips: Vec<(&Asset, String)> = assets
        .iter()
        .map(|asset| (asset, asset.name.to_lowercase()))
        .filter(|(_, name)| name.ends_with(".zip") && !name.contains("nolib"))
        .collect();
    if let [(only, _)] = zips.as_slice() {
        return Some(only);
    }
    let named = |words: &[&str], name: &str| words.iter().any(|word| name.contains(word));
    zips.iter()
        .find(|(_, name)| named(flavor.asset_words(), name))
        .or_else(|| zips.iter().find(|(_, name)| !named(&FLAVOR_WORDS, name)))
        .or(zips.first())
        .map(|(asset, _)| *asset)
}

/// The version a release's tag gives: what follows its last `/`, and its
/// last `-` where a digit follows that, without a leading `v`.
fn clean_tag(tag: &str) -> String {
    let tag = tag.rsplit('/').next().unwrap_or(tag);
    let tag = match tag.rsplit_once('-') {
        Some((_, after)) if after.starts_with(|c: char| c.is_ascii_digit()) => after,
        _ => tag,
    };
    tag.strip_prefix('v').unwrap_or(tag).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assets(names: &[&str]) -> Vec<Asset> {
        names
            .iter()
            .map(|name| Asset {
                name: (*name).to_owned(),
                browser_download_url: format!("https://example.com/{name}"),
            })
            .collect()
    }

    fn picked(names: &[&str], flavor: Flavor) -> Option<String> {
        pick_asset(&assets(names), flavor).map(|asset| asset.name.clone())
    }

    #[test]
    fn the_zip_for_the_flavor_is_picked() {
        assert_eq!(
            picked(&["Thing-classic.zip", "release.json"], Flavor::Forever).as_deref(),
            Some("Thing-classic.zip")
        );
        assert_eq!(
            picked(
                &["Thing-mists.zip", "Thing-forever.zip", "Thing.zip"],
                Flavor::Forever
            )
            .as_deref(),
            Some("Thing-forever.zip")
        );
        assert_eq!(
            picked(
                &["Thing-mists.zip", "Thing.zip", "Thing-nolib.zip"],
                Flavor::Forever
            )
            .as_deref(),
            Some("Thing.zip")
        );
        assert_eq!(
            picked(&["Thing-mists.zip", "Thing-tbc.zip"], Flavor::Forever).as_deref(),
            Some("Thing-mists.zip")
        );
        assert_eq!(picked(&["release.json"], Flavor::Forever), None);
    }

    #[test]
    fn a_tag_gives_its_version() {
        assert_eq!(clean_tag("bundle/v12.18.0+v1.1.10"), "12.18.0+v1.1.10");
        assert_eq!(clean_tag("v2.8.4"), "2.8.4");
        assert_eq!(clean_tag("Thing-1.2.3"), "1.2.3");
        assert_eq!(clean_tag("release-candidate"), "release-candidate");
    }

    #[test]
    fn drafts_prereleases_and_releases_without_a_zip_are_passed_over() {
        let release = |tag: &str, draft: bool, prerelease: bool, names: &[&str]| Release {
            tag_name: tag.to_owned(),
            html_url: format!("https://github.com/a/b/releases/tag/{tag}"),
            draft,
            prerelease,
            assets: assets(names),
            body: None,
        };
        let releases = [
            release("v3", true, false, &["a.zip"]),
            release("v2.1", false, true, &["a.zip"]),
            release("v2", false, false, &["notes.txt"]),
            release("v1", false, false, &["a.zip"]),
        ];
        let latest = pick(&releases, Flavor::Forever, Channel::Stable).unwrap();
        assert_eq!(latest.version, "1");
        assert_eq!(
            latest.download_url.as_deref(),
            Some("https://example.com/a.zip")
        );
        assert_eq!(
            latest.page_url.as_deref(),
            Some("https://github.com/a/b/releases/tag/v1")
        );
        let beta = pick(&releases, Flavor::Forever, Channel::Beta).unwrap();
        assert_eq!(beta.version, "2.1");
    }
}

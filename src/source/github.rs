//! GitHub: a repository's newest release that has a zip of the addon.

use serde::{Deserialize, de::DeserializeOwned};

use super::{Channel, Check, Found, Latest, SourceKind, http};
use crate::wow::{self, Flavor, Toc};

/// How many repositories a search finds are looked into, and how many TOC
/// files of one are read.
const MOST_REPOS: usize = 3;
const MOST_TOCS: usize = 4;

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

/// What a search answers: the repositories it found, the best first.
#[derive(Deserialize)]
struct Search {
    items: Vec<Repo>,
}

#[derive(Deserialize)]
struct Repo {
    full_name: String,
    #[serde(default)]
    archived: bool,
}

/// A file or folder of a repository's listing.
#[derive(Deserialize)]
struct Entry {
    name: String,
    path: String,
    #[serde(rename = "type")]
    kind: String,
}

/// What the packager (BigWigsMods') writes beside a release's zips, as
/// `release.json`: each zip, and the clients it is built for.
#[derive(Deserialize)]
struct Packaged {
    releases: Vec<Zip>,
}

#[derive(Deserialize)]
struct Zip {
    filename: String,
    /// Without the libraries it needs.
    #[serde(default)]
    nolib: bool,
    #[serde(default)]
    metadata: Vec<Built>,
}

/// A client a zip is built for.
#[derive(Deserialize)]
struct Built {
    /// The packager's name for it ([`Flavor::packaged`]).
    #[serde(default)]
    flavor: String,
    #[serde(default)]
    interface: u32,
}

/// `GET url` of GitHub's API, its JSON answer read as `T`. `token` lifts
/// GitHub's limit on requests, where there is one.
fn ask<T: DeserializeOwned>(url: &str, token: &str) -> Result<T, http::Failure> {
    let bearer = format!("Bearer {token}");
    let mut headers = vec![("Accept", "application/vnd.github+json")];
    if !token.is_empty() {
        headers.push(("Authorization", bearer.as_str()));
    }
    http::get(url, &headers)
}

/// What a failed request to GitHub says.
fn said(failure: http::Failure) -> String {
    match failure.status {
        Some(403 | 429) => {
            "GitHub's hourly limit is reached: try again later, or add a token in Settings."
                .to_owned()
        }
        _ => failure.said,
    }
}

/// The newest release of `repo` (`owner/name`) with a zip for `flavor` on
/// `channel`. A stable one is read from its `release.json` where it has
/// one ([`packaged`]), which GitHub counts no request for; its API, which
/// lets an hour only so many, is asked for the rest.
pub(crate) fn latest(repo: &str, flavor: Flavor, token: &str, channel: Channel) -> Found {
    if channel == Channel::Stable
        && let Some(latest) = packaged(repo, flavor)
    {
        return Ok(latest);
    }
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=10");
    let releases: Vec<Release> = ask(&url, token).map_err(|failure| match failure.status {
        Some(404) => Check::Unavailable("No such GitHub repository.".to_owned()),
        _ => Check::Failed(said(failure)),
    })?;
    pick(&releases, flavor, channel)
        .ok_or_else(|| Check::Unavailable("No release on GitHub.".to_owned()))
}

/// The release GitHub's site calls `repo`'s latest (its newest full one),
/// as the `release.json` among its files tells it: the site is asked, not
/// the API. `None` where it has none, or no zip in it for `flavor`.
fn packaged(repo: &str, flavor: Flavor) -> Option<Latest> {
    let url = format!("https://github.com/{repo}/releases/latest/download/release.json");
    let (text, through) = http::followed(&url).ok()?;
    of_packaged(repo, &text, &through, flavor)
}

/// The build for `flavor` that the `release.json` `text` of `repo` lists,
/// `through` being the URLs asked for it: the one of its release says its
/// tag.
fn of_packaged(repo: &str, text: &str, through: &[String], flavor: Flavor) -> Option<Latest> {
    let listed: Packaged = serde_json::from_str(text).ok()?;
    let tag = through.iter().find_map(|url| tag_of(url))?;
    let zip = pick_zip(&listed.releases, flavor)?;
    Some(Latest {
        source: SourceKind::GitHub,
        version: clean_tag(&unescaped(tag)),
        file_id: None,
        file_name: zip.filename.clone(),
        download_url: Some(format!(
            "https://github.com/{repo}/releases/download/{tag}/{}",
            escaped(&zip.filename)
        )),
        page_url: Some(format!("https://github.com/{repo}/releases/tag/{tag}")),
        // Read when they are asked for ([`notes`]).
        changelog: None,
        requires: Vec::new(),
    })
}

/// The tag in the URL of a release's file (`…/releases/download/<tag>/<file>`),
/// as the URL writes it.
fn tag_of(url: &str) -> Option<&str> {
    let (_, rest) = url.split_once("/releases/download/")?;
    let rest = rest.split(['?', '#']).next()?;
    let (tag, _) = rest.rsplit_once('/')?;
    (!tag.is_empty()).then_some(tag)
}

/// The zip of `zips` for `flavor` (the ones without libraries left out):
/// the only one, else the first built for it.
fn pick_zip(zips: &[Zip], flavor: Flavor) -> Option<&Zip> {
    let mut whole = zips
        .iter()
        .filter(|zip| !zip.nolib && zip.filename.to_lowercase().ends_with(".zip"));
    let first = whole.next()?;
    let Some(second) = whole.next() else {
        return Some(first);
    };
    [first, second].into_iter().chain(whole).find(|zip| {
        zip.metadata.iter().any(|built| {
            flavor.interfaces().contains(&built.interface)
                || built.flavor.eq_ignore_ascii_case(flavor.packaged())
        })
    })
}

/// The notes of the release whose page is `page` (`…/releases/tag/<tag>`),
/// in HTML, from the feed of the repository's releases on GitHub's site:
/// empty where the feed, which holds the newest few, has none of it.
pub(crate) fn notes(page: &str) -> Result<String, String> {
    let Some((repo, tag)) = page.split_once("/releases/tag/") else {
        return Ok(String::new());
    };
    let feed = http::text(&format!("{repo}/releases.atom"), &[]).map_err(|failure| failure.said)?;
    Ok(notes_of(&feed, &unescaped(tag)).unwrap_or_default())
}

/// The notes, in HTML, of the release tagged `tag` in the Atom `feed` of a
/// repository's releases.
fn notes_of(feed: &str, tag: &str) -> Option<String> {
    fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
        let (_, rest) = text.split_once(open)?;
        let (held, _) = rest.split_once(close)?;
        Some(held)
    }
    feed.split("<entry>").skip(1).find_map(|entry| {
        let link = between(entry, "href=\"", "\"")?;
        let (_, named) = link.split_once("/releases/tag/")?;
        if unescaped(named) != tag {
            return None;
        }
        let content = between(entry, "<content", "</content>")?;
        let (_, html) = content.split_once('>')?;
        // The feed holds the HTML as text: its tags are escaped, and its
        // own `&` once more.
        Some(
            html.replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&"),
        )
    })
}

/// The repository of the addon whose main folder is `folder`: of the ones
/// a search by its name finds, the first with a TOC file of `folder` that
/// `same` takes for the addon's (the one made for `flavor` read first).
/// `None` where none has one; an error where GitHub could not be asked.
pub(crate) fn find(
    folder: &str,
    flavor: Flavor,
    token: &str,
    same: impl Fn(&Toc) -> bool,
) -> Result<Option<String>, String> {
    let url = format!(
        "https://api.github.com/search/repositories?q={}+in:name+fork:false&per_page=5",
        escaped(folder)
    );
    let search: Search = ask(&url, token).map_err(said)?;
    for repo in search
        .items
        .iter()
        .filter(|repo| !repo.archived)
        .take(MOST_REPOS)
    {
        for path in tocs_of(&repo.full_name, folder, flavor, token)? {
            let url = format!(
                "https://raw.githubusercontent.com/{}/HEAD/{}",
                repo.full_name,
                path.split('/').map(escaped).collect::<Vec<_>>().join("/")
            );
            let Ok(text) = http::text(&url, &[]) else {
                continue;
            };
            if same(&wow::read_toc(&text, flavor)) {
                return Ok(Some(repo.full_name.clone()));
            }
        }
    }
    Ok(None)
}

/// The paths of `repo`'s TOC files of `folder`, at its top or else in a
/// folder of that name ([`toc_paths`]).
fn tocs_of(repo: &str, folder: &str, flavor: Flavor, token: &str) -> Result<Vec<String>, String> {
    let listing = |path: &str| {
        let url = format!(
            "https://api.github.com/repos/{repo}/contents/{}",
            escaped(path)
        );
        match ask::<Vec<Entry>>(&url, token) {
            Ok(entries) => Ok(entries),
            Err(failure) if failure.status == Some(404) => Ok(Vec::new()),
            Err(failure) => Err(said(failure)),
        }
    };
    let top = listing("")?;
    let tocs = toc_paths(&top, folder, flavor);
    if !tocs.is_empty() {
        return Ok(tocs);
    }
    match top
        .iter()
        .find(|entry| entry.kind == "dir" && entry.name.eq_ignore_ascii_case(folder))
    {
        Some(dir) => Ok(toc_paths(&listing(&dir.path)?, folder, flavor)),
        None => Ok(Vec::new()),
    }
}

/// The paths of the TOC files of `folder` among `entries`: the ones made
/// for `flavor` first, then the plain one, then the rest; at most
/// [`MOST_TOCS`].
fn toc_paths(entries: &[Entry], folder: &str, flavor: Flavor) -> Vec<String> {
    let folder = folder.to_lowercase();
    let suffixes: Vec<String> = flavor
        .toc_suffixes()
        .iter()
        .map(|suffix| suffix.to_lowercase())
        .collect();
    let mut found: Vec<(u8, &Entry)> = entries
        .iter()
        .filter(|entry| entry.kind == "file")
        .filter_map(|entry| {
            let name = entry.name.to_lowercase();
            let rest = name.strip_suffix(".toc")?.strip_prefix(folder.as_str())?;
            if rest.is_empty() {
                return Some((1, entry));
            }
            let suffix = rest.strip_prefix(['_', '-'])?;
            let made = suffixes.iter().any(|made| made == suffix);
            Some((if made { 0 } else { 2 }, entry))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found
        .into_iter()
        .take(MOST_TOCS)
        .map(|(_, entry)| entry.path.clone())
        .collect()
}

/// `text` as it goes in a URL's path or query.
fn escaped(text: &str) -> String {
    text.bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-_.".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// `text` as it reads once what a URL escaped (`%2B`) is itself again.
fn unescaped(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let byte = text
            .get(at + 1..at + 3)
            .filter(|_| bytes[at] == b'%')
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match byte {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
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
    fn the_toc_files_of_a_folder_come_made_for_the_flavor_first() {
        let entries: Vec<Entry> = [
            ("Questie.toc", "file"),
            ("Questie_Vanilla.toc", "file"),
            ("Questie_Forever.toc", "file"),
            ("QuestieDB.toc", "file"),
            ("Questie", "dir"),
            ("README.md", "file"),
        ]
        .iter()
        .map(|(name, kind)| Entry {
            name: (*name).to_owned(),
            path: (*name).to_owned(),
            kind: (*kind).to_owned(),
        })
        .collect();
        assert_eq!(
            toc_paths(&entries, "Questie", Flavor::Forever),
            ["Questie_Forever.toc", "Questie.toc", "Questie_Vanilla.toc"]
        );
        assert!(toc_paths(&entries, "Details", Flavor::Forever).is_empty());
        assert_eq!(escaped("Elv UI+"), "Elv%20UI%2B");
    }

    const RELEASE_JSON: &str = r#"{"releases":[
        {"filename":"Thing-v1.2.0-nolib.zip","nolib":true,
         "metadata":[{"flavor":"forever","interface":16001}]},
        {"filename":"Thing-v1.2.0-classic.zip","nolib":false,
         "metadata":[{"flavor":"classic","interface":11508},{"flavor":"mists","interface":50503}]},
        {"filename":"Thing-v1.2.0+b.zip","nolib":false,
         "metadata":[{"flavor":"mainline","interface":120000},{"flavor":"forever","interface":16001}]}
    ]}"#;

    #[test]
    fn a_release_json_gives_the_build_for_the_flavor_without_the_api() {
        let through = [
            "https://github.com/a/Thing/releases/latest/download/release.json".to_owned(),
            "https://github.com/a/Thing/releases/download/bundle/v1.2.0%2Bb/release.json"
                .to_owned(),
            "https://release-assets.githubusercontent.com/x/y?sig=1".to_owned(),
        ];
        let latest = of_packaged("a/Thing", RELEASE_JSON, &through, Flavor::Forever).unwrap();
        assert_eq!(latest.source, SourceKind::GitHub);
        // As the API's tag gives it: an install made from either is the same.
        assert_eq!(latest.version, "1.2.0+b");
        assert_eq!(latest.file_name, "Thing-v1.2.0+b.zip");
        assert_eq!(
            latest.download_url.as_deref(),
            Some(
                "https://github.com/a/Thing/releases/download/bundle/v1.2.0%2Bb/Thing-v1.2.0%2Bb.zip"
            )
        );
        assert_eq!(
            latest.page_url.as_deref(),
            Some("https://github.com/a/Thing/releases/tag/bundle/v1.2.0%2Bb")
        );
        let era = of_packaged("a/Thing", RELEASE_JSON, &through, Flavor::ClassicEra).unwrap();
        assert_eq!(era.file_name, "Thing-v1.2.0-classic.zip");
        // By the interface number, whatever the flavor is called.
        let mists = of_packaged("a/Thing", RELEASE_JSON, &through, Flavor::Classic).unwrap();
        assert_eq!(mists.file_name, "Thing-v1.2.0-classic.zip");
        // None of several is built for it: the API is asked.
        assert!(of_packaged("a/Thing", RELEASE_JSON, &through, Flavor::Anniversary).is_none());
        // The only zip is taken as it is.
        let only = r#"{"releases":[{"filename":"Thing.zip","nolib":false,
            "metadata":[{"flavor":"mainline","interface":120000}]}]}"#;
        let taken = of_packaged("a/Thing", only, &through, Flavor::Forever).unwrap();
        assert_eq!(taken.file_name, "Thing.zip");
        // No release's URL among the ones asked, or no list: nothing.
        assert!(of_packaged("a/Thing", only, &through[..1], Flavor::Forever).is_none());
        assert!(of_packaged("a/Thing", "<html>", &through, Flavor::Forever).is_none());
        assert_eq!(
            tag_of("https://github.com/a/b/releases/download/v1/x.zip?y=1"),
            Some("v1")
        );
        assert_eq!(unescaped("bundle%2Fv1.2.0%2Bb%"), "bundle/v1.2.0+b%");
    }

    #[test]
    fn a_release_s_notes_are_read_from_the_feed_by_its_tag() {
        let feed = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <link type="text/html" rel="alternate" href="https://github.com/a/Thing/releases"/>
  <entry>
    <id>tag:github.com,2008:Repository/1/v1.2.0</id>
    <link rel="alternate" type="text/html" href="https://github.com/a/Thing/releases/tag/v1.2.0"/>
    <title>v1.2.0</title>
    <content type="html">&lt;p&gt;Plain&lt;/p&gt;</content>
  </entry>
  <entry>
    <id>tag:github.com,2008:Repository/1/bundle/v1.2.0+b</id>
    <link rel="alternate" type="text/html" href="https://github.com/a/Thing/releases/tag/bundle%2Fv1.2.0%2Bb"/>
    <title>Bundle</title>
    <content type="html">&lt;ul&gt;&lt;li&gt;Fixed &amp;amp; faster&lt;/li&gt;&lt;/ul&gt;</content>
  </entry>
</feed>"#;
        assert_eq!(
            notes_of(feed, "bundle/v1.2.0+b").as_deref(),
            Some("<ul><li>Fixed &amp; faster</li></ul>")
        );
        assert_eq!(notes_of(feed, "v1.2.0").as_deref(), Some("<p>Plain</p>"));
        assert_eq!(notes_of(feed, "v1.1.0"), None);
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

//! Wago Addons: needs the user's own API key. Its addons' newest releases
//! are asked for in one request; a page's addon is found by its slug.

use std::collections::HashMap;

use serde::Deserialize;

use super::{
    Channel, Check, Found, Latest, SourceKind,
    http::{self, Failure},
};
use crate::wow::Flavor;

const API: &str = "https://addons.wago.io/api/external";

#[derive(Deserialize)]
struct Recents {
    #[serde(default)]
    addons: HashMap<String, Addon>,
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    data: Vec<Addon>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Addon {
    id: String,
    website_url: Option<String>,
    #[serde(alias = "recent_release")]
    recent_releases: Releases,
}

/// The newest release of each stability.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Releases {
    stable: Option<Release>,
    beta: Option<Release>,
    alpha: Option<Release>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Release {
    label: String,
    created_at: String,
    #[serde(alias = "download_link")]
    link: Option<String>,
    changelog: Option<String>,
}

/// The headers of a request with `key`.
fn headers(bearer: &str) -> [(&str, &str); 2] {
    [("Authorization", bearer), ("Accept", "application/json")]
}

/// The check a failed request makes.
fn failed(failure: Failure) -> Check {
    match failure.status {
        Some(401 | 403) => Check::Failed("Wago refused the API key.".to_owned()),
        _ => Check::Failed(failure.said),
    }
}

/// The newest release of each of `ids` for `flavor` on its channel, in
/// order.
pub(crate) fn latest(ids: &[(&str, Channel)], flavor: Flavor, key: &str) -> Vec<Found> {
    let bearer = format!("Bearer {key}");
    let addons: Vec<&str> = ids.iter().map(|(id, _)| *id).collect();
    let body = serde_json::json!({ "game_version": flavor.wago(), "addons": addons });
    match http::post::<Recents>(&format!("{API}/addons/_recents"), &headers(&bearer), &body) {
        Ok(recents) => ids
            .iter()
            .map(|&(id, channel)| answer(&recents, id, flavor, channel, key))
            .collect(),
        Err(failure) => {
            let check = failed(failure);
            ids.iter().map(|_| Err(check.clone())).collect()
        }
    }
}

/// What `recents` says of the addon `id`.
fn answer(recents: &Recents, id: &str, flavor: Flavor, channel: Channel, key: &str) -> Found {
    match recents.addons.get(id) {
        Some(addon) => latest_of(addon, flavor, channel, key),
        None => Err(Check::Unavailable("Not on Wago.".to_owned())),
    }
}

/// The addon whose page is `…/addons/<slug>`: its id and newest release on
/// `channel`.
pub(crate) fn by_slug(
    slug: &str,
    flavor: Flavor,
    key: &str,
    channel: Channel,
) -> Result<(String, Latest), Check> {
    let bearer = format!("Bearer {key}");
    let headers = headers(&bearer);
    let game = flavor.wago();
    let addon = match http::get::<Addon>(
        &format!("{API}/addons/{slug}?game_version={game}"),
        &headers,
    ) {
        Ok(addon) => addon,
        Err(Failure {
            status: Some(404), ..
        }) => {
            let url =
                format!("{API}/addons/_search?query={slug}&game_version={game}&stability=stable");
            let found: Search = http::get(&url, &headers).map_err(failed)?;
            let page = format!("/addons/{}", slug.to_lowercase());
            found
                .data
                .into_iter()
                .find(|addon| {
                    addon
                        .website_url
                        .as_deref()
                        .is_some_and(|url| url.to_lowercase().ends_with(&page))
                })
                .ok_or_else(|| Check::Unavailable("Not on Wago.".to_owned()))?
        }
        Err(failure) => return Err(failed(failure)),
    };
    let latest = latest_of(&addon, flavor, channel, key)?;
    Ok((addon.id, latest))
}

/// The release of `releases` to offer on `channel`: the newest of the
/// stable one and those `channel` allows, else the first there is of the
/// stable one, the beta and the alpha.
fn pick(releases: &Releases, channel: Channel) -> Option<&Release> {
    let allowed = [
        (Channel::Stable, &releases.stable),
        (Channel::Beta, &releases.beta),
        (Channel::Alpha, &releases.alpha),
    ];
    allowed
        .iter()
        .filter(|(at, _)| *at <= channel)
        .filter_map(|(_, release)| release.as_ref())
        .max_by(|a, b| a.created_at.cmp(&b.created_at))
        .or_else(|| allowed.iter().find_map(|(_, release)| release.as_ref()))
}

/// The newest build of `addon` on `channel` as a [`Latest`]; its download
/// carries `key`, which Wago asks for.
fn latest_of(addon: &Addon, flavor: Flavor, channel: Channel, key: &str) -> Found {
    let release = pick(&addon.recent_releases, channel)
        .ok_or_else(|| Check::Unavailable(format!("No {} release on Wago.", flavor.label())))?;
    let file_name = release
        .link
        .as_deref()
        .and_then(|link| link.split('?').next()?.rsplit('/').next())
        .filter(|name| !name.is_empty())
        .map_or_else(|| format!("{}.zip", release.label), str::to_owned);
    let download_url = release.link.as_deref().map(|link| {
        let join = if link.contains('?') { '&' } else { '?' };
        format!("{link}{join}token={key}")
    });
    Ok(Latest {
        source: SourceKind::Wago,
        version: release.label.clone(),
        file_id: None,
        file_name,
        download_url,
        page_url: addon.website_url.clone(),
        changelog: release
            .changelog
            .clone()
            .filter(|notes| !notes.trim().is_empty()),
        requires: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECENTS: &str = r#"{"addons": {
        "qv63A7Gb": {
            "id": "qv63A7Gb",
            "website_url": "https://addons.wago.io/addons/details",
            "recent_release": {
                "stable": {"label": "Details.20261124.15450.172", "created_at": "2026-11-24T10:00:00Z",
                           "download_link": "https://addons.wago.io/api/external/addons/qv63A7Gb/versions/1/download",
                           "changelog": "Fixes."},
                "beta": {"label": "Details.20261130.beta", "created_at": "2026-11-30T10:00:00Z",
                         "download_link": "https://addons.wago.io/b.zip?x=1"}
            }
        }
    }}"#;

    #[test]
    fn the_newest_stable_release_is_offered_with_the_key() {
        let recents: Recents = serde_json::from_str(RECENTS).unwrap();
        let addon = &recents.addons["qv63A7Gb"];
        let latest = latest_of(addon, Flavor::Forever, Channel::Stable, "secret").unwrap();
        assert_eq!(latest.source, SourceKind::Wago);
        assert_eq!(latest.version, "Details.20261124.15450.172");
        assert_eq!(latest.file_name, "download");
        assert_eq!(
            latest.download_url.as_deref(),
            Some(
                "https://addons.wago.io/api/external/addons/qv63A7Gb/versions/1/download?token=secret"
            )
        );
        assert_eq!(
            latest.page_url.as_deref(),
            Some("https://addons.wago.io/addons/details")
        );
        // The newer beta on the beta channel, its link already asking.
        let beta = latest_of(addon, Flavor::Forever, Channel::Beta, "secret").unwrap();
        assert_eq!(beta.version, "Details.20261130.beta");
        assert_eq!(beta.file_name, "b.zip");
        assert_eq!(
            beta.download_url.as_deref(),
            Some("https://addons.wago.io/b.zip?x=1&token=secret")
        );
        assert_eq!(
            answer(
                &recents,
                "missing",
                Flavor::Forever,
                Channel::Stable,
                "secret"
            ),
            Err(Check::Unavailable("Not on Wago.".to_owned()))
        );
        let none = Addon::default();
        assert_eq!(
            latest_of(&none, Flavor::Forever, Channel::Stable, "secret"),
            Err(Check::Unavailable("No Forever release on Wago.".to_owned()))
        );
    }

    #[test]
    fn a_refused_key_says_so() {
        let refused = Failure {
            status: Some(401),
            said: "HTTP 401.".to_owned(),
        };
        assert_eq!(
            failed(refused),
            Check::Failed("Wago refused the API key.".to_owned())
        );
    }
}

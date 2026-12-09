//! Tukui: ElvUI and Tukui, one list of every addon it has.

use serde::Deserialize;

use super::{Check, Found, Latest, SourceKind, http};
use crate::wow::Flavor;

const ADDONS: &str = "https://api.tukui.org/v1/addons";

#[derive(Deserialize)]
struct Addon {
    id: i32,
    slug: String,
    version: String,
    url: String,
    web_url: Option<String>,
    /// The game versions it is built for.
    #[serde(default)]
    patch: Vec<String>,
}

/// The newest build of each of `ids` for `flavor`, in order.
pub(crate) fn latest(ids: &[i32], flavor: Flavor) -> Vec<Found> {
    match http::get::<Vec<Addon>>(ADDONS, &[]) {
        Ok(addons) => ids.iter().map(|&id| pick(&addons, id, flavor)).collect(),
        Err(failure) => ids
            .iter()
            .map(|_| Err(Check::Failed(failure.said.clone())))
            .collect(),
    }
}

fn pick(addons: &[Addon], id: i32, flavor: Flavor) -> Found {
    let Some(addon) = addons.iter().find(|addon| addon.id == id) else {
        return Err(Check::Unavailable("Not on Tukui.".to_owned()));
    };
    let built = addon.patch.iter().any(|patch| {
        flavor
            .game_versions()
            .iter()
            .any(|version| patch.starts_with(version))
    });
    if !built {
        return Err(Check::Unavailable(format!(
            "Tukui has no {} build.",
            flavor.label()
        )));
    }
    Ok(Latest {
        source: SourceKind::Tukui,
        version: addon.version.clone(),
        file_id: None,
        file_name: format!("{}-{}.zip", addon.slug, addon.version),
        download_url: Some(addon.url.clone()),
        page_url: addon.web_url.clone(),
        changelog: None,
        requires: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADDONS: &str = r#"[
        {"id":-2,"slug":"elvui","author":"Elv","name":"ElvUI",
         "url":"https://api.tukui.org/v1/download/elvui/abc","version":"16.04",
         "patch":["12.1.5","1.60.1","5.5.4","1.15.9","2.5.6"],
         "web_url":"https://tukui.org/elvui","directories":["ElvUI","ElvUI_Libraries","ElvUI_Options"]},
        {"id":-1,"slug":"tukui","name":"Tukui","url":"https://api.tukui.org/v1/download/tukui/def",
         "version":"20.463","patch":["11.1.7","5.5.0","1.15.7"],"web_url":"https://tukui.org/tukui"}
    ]"#;

    #[test]
    fn the_build_for_the_flavor_is_picked() {
        let addons: Vec<Addon> = serde_json::from_str(ADDONS).unwrap();
        let elvui = pick(&addons, -2, Flavor::Forever).unwrap();
        assert_eq!(elvui.version, "16.04");
        assert_eq!(elvui.file_name, "elvui-16.04.zip");
        assert_eq!(
            elvui.download_url.as_deref(),
            Some("https://api.tukui.org/v1/download/elvui/abc")
        );
        assert_eq!(elvui.page_url.as_deref(), Some("https://tukui.org/elvui"));
        assert_eq!(
            pick(&addons, -1, Flavor::Forever),
            Err(Check::Unavailable("Tukui has no Forever build.".to_owned()))
        );
        assert!(pick(&addons, -1, Flavor::ClassicEra).is_ok());
        assert_eq!(
            pick(&addons, 7, Flavor::Forever),
            Err(Check::Unavailable("Not on Tukui.".to_owned()))
        );
    }
}

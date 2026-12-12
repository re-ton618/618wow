//! What is done to an install, for the window and the command line alike.
//! Blocking, plain Rust that knows nothing of NSH, and keeps nothing: the
//! caller saves what these answer.

use std::{collections::BTreeMap, path::Path};

use crate::{
    installer,
    pack::Pack,
    source::{self, Channel, Keys, Latest},
    wow::{self, Addon, Install, Sources, Tracked},
};

/// What a file kept off other apps says.
const KEPT_OFF: &str = "Its author keeps this file off other apps.";

/// Downloads `latest` over `addon`'s folders. What to keep about it: `held`
/// with the new folders and file.
pub(crate) fn update(
    install: &Install,
    addon: &Addon,
    held: Option<&Tracked>,
    latest: &Latest,
) -> Result<Tracked, String> {
    let url = latest.download_url.as_deref().ok_or(KEPT_OFF)?;
    let folders = installer::install(&install.addons_dir(), &addon.id, &addon.folders, url)?;
    Ok(Tracked {
        folders,
        installed: Some(latest.installed()),
        ..held.cloned().unwrap_or_default()
    })
}

/// An addon installed from a link: its id (main folder), what to keep
/// about it, and the build installed.
pub(crate) struct Added {
    pub id: String,
    pub tracked: Tracked,
    pub latest: Latest,
}

/// Installs the addon the link `link` leads to, its newest build on
/// `channel`. `tracked`: what is kept about the install's addons.
pub(crate) fn install_link(
    install: &Install,
    link: &str,
    keys: &Keys,
    tracked: &BTreeMap<String, Tracked>,
    channel: Channel,
) -> Result<Added, String> {
    let (sources, latest) = source::resolve(link, install.flavor, keys, channel)?;
    install_found(install, sources, latest, tracked, "link")
}

/// Installs `latest`, the newest build of the addon `sources` names. Its
/// download is unpacked in the stage folder `stage`, which no other
/// install running at once may share.
pub(crate) fn install_found(
    install: &Install,
    sources: Sources,
    latest: Latest,
    tracked: &BTreeMap<String, Tracked>,
    stage: &str,
) -> Result<Added, String> {
    let url = latest.download_url.as_deref().ok_or(KEPT_OFF)?;
    let installed = installer::install(&install.addons_dir(), stage, &[], url)?;
    let (id, folders, held) = settle(install, installed, tracked)?;
    let tracked = Tracked {
        folders,
        installed: Some(latest.installed()),
        sources: sources.or(held.sources.clone()),
        ..held
    };
    Ok(Added {
        id,
        tracked,
        latest,
    })
}

/// Installs the addons of the zip archive `zip`, a file of the user's,
/// over the folders of the same names; unpacked in the stage folder
/// `stage`, as [`install_found`]'s. What to keep about each, by its id
/// (main folder): what the pack `pack` keeps where the zip is one; else
/// the zip is one addon, of no site's build.
pub(crate) fn install_file(
    install: &Install,
    zip: &Path,
    tracked: &BTreeMap<String, Tracked>,
    stage: &str,
    pack: Option<Pack>,
) -> Result<Vec<(String, Tracked)>, String> {
    let installed = installer::install_file(&install.addons_dir(), stage, zip)?;
    if let Some(pack) = pack {
        return Ok(pack.into_iter().collect());
    }
    let (id, folders, held) = settle(install, installed, tracked)?;
    let tracked = Tracked {
        folders,
        installed: None,
        ..held
    };
    Ok(vec![(id, tracked)])
}

/// The main folder of `installed`, the folders one download just put in
/// `install`; them, the main one first; and what was kept about it.
fn settle(
    install: &Install,
    installed: Vec<String>,
    tracked: &BTreeMap<String, Tracked>,
) -> Result<(String, Vec<String>, Tracked), String> {
    let folders = wow::scan(&install.addons_dir(), install.flavor)
        .map_err(|error| format!("Unable to read the addons: {error}."))?;
    let id = wow::main_of(&folders, &installed).unwrap_or_else(|| installed[0].clone());
    let folders = std::iter::once(id.clone())
        .chain(installed.into_iter().filter(|name| *name != id))
        .collect();
    let held = tracked.get(&id).cloned().unwrap_or_default();
    Ok((id, folders, held))
}

/// Installs the addon `sources` names, its newest build on `channel`: from
/// the first site of [`source::usable`] that offers one to download.
pub(crate) fn install_id(
    install: &Install,
    sources: &Sources,
    keys: &Keys,
    tracked: &BTreeMap<String, Tracked>,
    channel: Channel,
    stage: &str,
) -> Result<Added, String> {
    let mut first_why = None;
    for kind in source::usable(sources, keys) {
        let why = match source::newest(kind, sources, install.flavor, keys, channel) {
            Ok(latest) if latest.download_url.is_some() => {
                return install_found(install, sources.clone(), latest, tracked, stage);
            }
            Ok(_) => KEPT_OFF.to_owned(),
            Err(check) => source::said(check),
        };
        first_why.get_or_insert(why);
    }
    Err(first_why.unwrap_or_else(|| source::no_source(sources, keys)))
}

//! What is done to an install, for the window and the command line alike.
//! Blocking, plain Rust that knows nothing of NSH, and keeps nothing: the
//! caller saves what these answer.

use std::collections::BTreeMap;

use crate::{
    installer,
    source::{self, Channel, Keys, Latest},
    wow::{self, Addon, Install, Tracked},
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
    let url = latest.download_url.as_deref().ok_or(KEPT_OFF)?;
    let addons_dir = install.addons_dir();
    let installed = installer::install(&addons_dir, "link", &[], url)?;
    let folders = wow::scan(&addons_dir, install.flavor)
        .map_err(|error| format!("Unable to read the addons: {error}."))?;
    let id = wow::main_of(&folders, &installed).unwrap_or_else(|| installed[0].clone());
    let folders = std::iter::once(id.clone())
        .chain(installed.into_iter().filter(|name| *name != id))
        .collect();
    let tracked = Tracked {
        folders,
        installed: Some(latest.installed()),
        sources,
        ..tracked.get(&id).cloned().unwrap_or_default()
    };
    Ok(Added {
        id,
        tracked,
        latest,
    })
}

//! What the app keeps about an addon, since everything else is read from
//! the TOC files again: what it installed, and what the user or the app
//! settled about it.

use serde::{Deserialize, Serialize};

use super::Sources;
use crate::source::{Channel, SourceKind};

/// What the app keeps about an addon, by its main folder.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub(crate) struct Tracked {
    /// The folders its download held.
    pub folders: Vec<String>,
    pub installed: Option<Installed>,
    /// Never checked for updates nor updated with the rest.
    pub ignored: bool,
    /// The ids the app found for it that its TOC files do not name (the
    /// link it was installed from, its fingerprint).
    pub sources: Sources,
    /// Its channel, where it is not the default.
    pub channel: Option<Channel>,
    /// The site it is updated from, where the user chose one.
    pub source: Option<SourceKind>,
    /// Searched for on the sites that want no key (WoWInterface's list,
    /// GitHub's search), since none of its own could be asked: not
    /// searched for again. The catalogue of GitHub is still read for it.
    pub searched: bool,
}

impl Tracked {
    /// Whether it says nothing worth keeping.
    pub(crate) fn is_blank(&self) -> bool {
        self.installed.is_none()
            && !self.ignored
            && self.sources == Sources::default()
            && self.channel.is_none()
            && self.source.is_none()
            && !self.searched
    }
}

/// The download it was installed from.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub(crate) struct Installed {
    pub source: SourceKind,
    pub version: String,
    /// The site's id of the file, where it has one (CurseForge).
    pub file_id: Option<u64>,
    pub file_name: String,
}

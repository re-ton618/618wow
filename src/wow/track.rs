//! What the app installed: the one thing it keeps about an addon, since
//! everything else is read from the TOC files again.

use serde::{Deserialize, Serialize};

use crate::source::SourceKind;

/// An addon the app installed, by its main folder.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub(crate) struct Tracked {
    /// The folders its download held.
    pub folders: Vec<String>,
    pub installed: Option<Installed>,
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

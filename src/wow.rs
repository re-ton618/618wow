//! The game on disk: its installs and flavors, the addons in each (read
//! from their TOC files, known to CurseForge by their fingerprints), what
//! the app keeps about them, and the addon list it exports and imports.
//! Plain Rust: nothing here knows of NSH.

mod fingerprint;
mod flavor;
mod install;
mod list;
mod scan;
mod toc;
mod track;
mod version;

pub(crate) use fingerprint::fingerprint;
pub(crate) use flavor::Flavor;
pub(crate) use install::{Install, find_roots, installs, root_of};
pub(crate) use list::{json, read_list, safe_sources};
pub(crate) use scan::{Addon, Sources, group, main_of, scan};
pub(crate) use toc::{Toc, github_repo, parse as read_toc};
pub(crate) use track::{Installed, Tracked};
pub(crate) use version::same;

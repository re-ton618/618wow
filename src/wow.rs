//! The game on disk: its installs and flavors, the addons in each (read
//! from their TOC files), what the app installed, and the addon list it
//! exports. Plain Rust: nothing here knows of NSH.

mod export;
mod flavor;
mod install;
mod scan;
mod toc;
mod track;
mod version;

pub(crate) use export::json;
pub(crate) use flavor::Flavor;
pub(crate) use install::{Install, find_roots, installs, root_of};
pub(crate) use scan::{Addon, Sources, group, scan};
pub(crate) use toc::Toc;
pub(crate) use track::{Installed, Tracked};
pub(crate) use version::same;

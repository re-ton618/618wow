//! The game's flavors: each its own folder in an install, with its own
//! TOC files, interface numbers and builds on each site.

use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

/// A flavor of the game. Only `Forever` is checked against a real install;
/// the rest follow what the sites and clients are known to use.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Flavor {
    Forever,
    Retail,
    Classic,
    ClassicEra,
    Anniversary,
}

impl Flavor {
    /// Every flavor, in the order an install's are listed.
    pub(crate) const ALL: [Self; 5] = [
        Self::Forever,
        Self::Retail,
        Self::Classic,
        Self::ClassicEra,
        Self::Anniversary,
    ];

    /// Its folder in an install.
    pub(crate) const fn dir(self) -> &'static str {
        match self {
            Self::Forever => "_forever_",
            Self::Retail => "_retail_",
            Self::Classic => "_classic_",
            Self::ClassicEra => "_classic_era_",
            Self::Anniversary => "_anniversary_",
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Forever => "Forever",
            Self::Retail => "Retail",
            Self::Classic => "Classic",
            Self::ClassicEra => "Classic Era",
            Self::Anniversary => "Anniversary",
        }
    }

    /// What a TOC file made for it ends in (`Questie_Forever.toc`), the
    /// best first.
    pub(crate) const fn toc_suffixes(self) -> &'static [&'static str] {
        match self {
            Self::Forever => &["Forever", "Camelot"],
            Self::Retail => &["Mainline"],
            Self::Classic => &["Mists", "Classic"],
            Self::ClassicEra => &["Vanilla", "Classic"],
            Self::Anniversary => &["TBC", "BCC", "Classic"],
        }
    }

    /// The names its client goes by in a TOC's `[AllowLoadGameType …]`.
    pub(crate) const fn game_types(self) -> &'static [&'static str] {
        match self {
            Self::Forever => &["camelot"],
            Self::Retail => &["standard", "mainline"],
            Self::Classic => &["mists", "classic"],
            Self::ClassicEra => &["vanilla", "classic"],
            Self::Anniversary => &["tbc", "classic"],
        }
    }

    /// The interface numbers its client reports.
    pub(crate) const fn interfaces(self) -> RangeInclusive<u32> {
        match self {
            Self::Forever => 16000..=16999,
            Self::Retail => 100_000..=199_999,
            Self::Classic => 50000..=59999,
            Self::ClassicEra => 11000..=11999,
            Self::Anniversary => 20000..=29999,
        }
    }

    /// Wago's name for its game version (`/api/data/game`).
    pub(crate) const fn wago(self) -> &'static str {
        match self {
            Self::Forever => "forever",
            Self::Retail => "retail",
            Self::Classic => "mop",
            Self::ClassicEra => "classic",
            Self::Anniversary => "bc",
        }
    }

    /// CurseForge's game version type for it.
    pub(crate) const fn curse_type(self) -> u32 {
        match self {
            Self::Forever => 88568,
            Self::Retail => 517,
            Self::Classic => 79434,
            Self::ClassicEra => 67408,
            Self::Anniversary => 73246,
        }
    }

    /// What the game versions its builds are for start with, on
    /// CurseForge and Tukui.
    pub(crate) const fn game_versions(self) -> &'static [&'static str] {
        match self {
            Self::Forever => &["1.60."],
            Self::Retail => &["12.", "11."],
            Self::Classic => &["5.5."],
            Self::ClassicEra => &["1.15."],
            Self::Anniversary => &["2.5."],
        }
    }

    /// The packager's name for it (BigWigsMods'): in a GitHub release's
    /// `release.json`, and in the catalogue of the addons on GitHub.
    pub(crate) const fn packaged(self) -> &'static str {
        match self {
            Self::Forever => "forever",
            Self::Retail => "mainline",
            Self::Classic => "mists",
            Self::ClassicEra => "classic",
            Self::Anniversary => "bcc",
        }
    }

    /// Words in the name of a release's file made for it.
    pub(crate) const fn asset_words(self) -> &'static [&'static str] {
        match self {
            Self::Forever => &["forever", "camelot"],
            Self::Retail => &["retail", "mainline"],
            Self::Classic => &["mists", "mop", "classic"],
            Self::ClassicEra => &["vanilla", "era", "classic"],
            Self::Anniversary => &["tbc", "bcc", "anniversary"],
        }
    }
}

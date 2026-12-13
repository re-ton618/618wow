//! The catalogue of the addons on GitHub (layday's
//! `github-wow-addon-catalogue`, gathered again each day): every repository
//! with the ids its TOC files name on the other sites, and the clients its
//! releases are built for. One file, no key, and none of the requests
//! GitHub counts.

use std::{
    mem::take,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use super::http;
use crate::wow::{Flavor, Sources};

const LIST: &str =
    "https://raw.githubusercontent.com/layday/github-wow-addon-catalogue/main/addons.csv";
/// How long the catalogue is kept once read.
const KEPT: Duration = Duration::from_secs(6 * 60 * 60);

/// The catalogue last read this run, and when.
static HELD: Mutex<Option<(Instant, Arc<Vec<Listed>>)>> = Mutex::new(None);

/// A repository of the catalogue that names its addon on another site.
#[derive(Debug, PartialEq)]
pub(crate) struct Listed {
    /// `owner/name`.
    repo: String,
    /// The clients its releases are built for, as the packager names them
    /// ([`Flavor::packaged`]).
    flavors: Vec<String>,
    curse: Option<u32>,
    wago: Option<String>,
    wowi: Option<u32>,
}

/// The catalogue: read once, then kept for [`KEPT`].
pub(crate) fn list() -> Result<Arc<Vec<Listed>>, String> {
    // Held while it is read: whoever asks meanwhile waits for that answer.
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((at, listed)) = held.as_ref()
        && at.elapsed() < KEPT
    {
        return Ok(listed.clone());
    }
    let text = http::text(LIST, &[]).map_err(|failure| failure.said)?;
    let listed = Arc::new(read(&text));
    if listed.is_empty() {
        return Err("The catalogue names no addon.".to_owned());
    }
    *held = Some((Instant::now(), listed.clone()));
    Ok(listed)
}

/// The repositories of the catalogue's CSV `text` that name their addon on
/// another site; its columns are found by their names.
fn read(text: &str) -> Vec<Listed> {
    let mut rows = rows(text).into_iter();
    let Some(names) = rows.next() else {
        return Vec::new();
    };
    let column = |name: &str| names.iter().position(|held| held == name);
    let (Some(repo), Some(flavors), Some(curse), Some(wago), Some(wowi)) = (
        column("full_name"),
        column("flavors"),
        column("curse_id"),
        column("wago_id"),
        column("wowi_id"),
    ) else {
        return Vec::new();
    };
    rows.filter_map(|row| {
        let cell = |at: usize| row.get(at).map_or("", |cell| cell.trim());
        // `0` stands for none.
        let id = |at: usize| cell(at).parse::<u32>().ok().filter(|id| *id != 0);
        let listed = Listed {
            repo: cell(repo).to_owned(),
            flavors: cell(flavors)
                .split(',')
                .map(|flavor| flavor.trim().to_lowercase())
                .filter(|flavor| !flavor.is_empty())
                .collect(),
            curse: id(curse),
            wago: Some(cell(wago).to_owned()).filter(|id| !id.is_empty()),
            wowi: id(wowi),
        };
        let named = listed.curse.is_some() || listed.wago.is_some() || listed.wowi.is_some();
        (named && listed.repo.contains('/')).then_some(listed)
    })
    .collect()
}

/// The rows of the CSV `text`, each its cells: a cell in quotes holds its
/// commas and line breaks, and `""` for a quote.
fn rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(take(&mut cell)),
            '\n' if !quoted => {
                row.push(take(&mut cell));
                rows.push(take(&mut row));
            }
            '\r' if !quoted => {}
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// The repository of `listed` that holds the addon `sources` names, with
/// releases built for `flavor`: the one whose TOC files name one of the
/// addon's ids on the other sites. `None` where none does, or several do
/// (a fork beside its origin): which is the addon's is not known.
pub(crate) fn by_ids<'a>(
    listed: &'a [Listed],
    sources: &Sources,
    flavor: Flavor,
) -> Option<&'a str> {
    fn same<T: PartialEq>(one: &Option<T>, other: &Option<T>) -> bool {
        one.is_some() && one == other
    }
    let mut named = listed.iter().filter(|repo| {
        repo.flavors.iter().any(|built| built == flavor.packaged())
            && (same(&repo.curse, &sources.curse)
                || same(&repo.wago, &sources.wago)
                || same(&repo.wowi, &sources.wowi))
    });
    let repo = named.next()?;
    named.next().is_none().then_some(repo.repo.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSV: &str = "id,name,full_name,url,description,last_updated,flavors,curse_id,wago_id,wowi_id,has_release_json,last_seen\r\n\
        1,Questie,Questie/Questie,https://github.com/Questie/Questie,\"Questie: the \"\"quest\"\" helper,\nfor Classic\",2026-12-10,\"bcc,classic,forever,mists\",334372,qv634BKb,,True,2026-12-12\n\
        2,Plain,someone/Plain,https://github.com/someone/Plain,No ids,2026-12-10,mainline,,,,True,2026-12-12\n\
        3,Aura,origin/Aura,https://github.com/origin/Aura,,2026-12-10,\"classic,mists\",65387,,,True,2026-12-12\n\
        4,Aura-Fork,fork/Aura-Fork,https://github.com/fork/Aura-Fork,,2026-12-10,\"mainline,mists\",65387,,,True,2026-12-12\n\
        5,Zero,someone/Zero,https://github.com/someone/Zero,,2026-12-10,forever,0,,24910,False,2026-12-12\n";

    fn named(curse: Option<u32>, wago: Option<&str>, wowi: Option<u32>) -> Sources {
        Sources {
            curse,
            wago: wago.map(str::to_owned),
            wowi,
            ..Sources::default()
        }
    }

    #[test]
    fn the_catalogue_is_read_by_its_columns_names() {
        let listed = read(CSV);
        let repos: Vec<&str> = listed.iter().map(|repo| repo.repo.as_str()).collect();
        // The one that names no id is left out.
        assert_eq!(
            repos,
            [
                "Questie/Questie",
                "origin/Aura",
                "fork/Aura-Fork",
                "someone/Zero"
            ]
        );
        assert_eq!(
            listed[0],
            Listed {
                repo: "Questie/Questie".to_owned(),
                flavors: ["bcc", "classic", "forever", "mists"]
                    .map(str::to_owned)
                    .to_vec(),
                curse: Some(334_372),
                wago: Some("qv634BKb".to_owned()),
                wowi: None,
            }
        );
        // `0` is no id.
        assert_eq!(listed[3].curse, None);
        assert_eq!(listed[3].wowi, Some(24910));
        // Other columns, or none: nothing is read.
        assert!(read("name,stars\nQuestie,1\n").is_empty());
        assert!(read("").is_empty());
    }

    #[test]
    fn a_repository_is_found_by_an_id_its_toc_names_for_the_flavor() {
        let listed = read(CSV);
        let found = |sources: Sources, flavor| by_ids(&listed, &sources, flavor);
        assert_eq!(
            found(named(Some(334_372), None, None), Flavor::Forever),
            Some("Questie/Questie")
        );
        assert_eq!(
            found(named(None, Some("qv634BKb"), None), Flavor::ClassicEra),
            Some("Questie/Questie")
        );
        assert_eq!(
            found(named(Some(1), None, Some(24910)), Flavor::Forever),
            Some("someone/Zero")
        );
        // Not built for the flavor.
        assert_eq!(
            found(named(Some(334_372), None, None), Flavor::Retail),
            None
        );
        // Two built for it name the id: neither is taken.
        assert_eq!(found(named(Some(65387), None, None), Flavor::Classic), None);
        assert_eq!(
            found(named(Some(65387), None, None), Flavor::ClassicEra),
            Some("origin/Aura")
        );
        // An addon without ids matches none, nor does `0`.
        assert_eq!(found(Sources::default(), Flavor::Forever), None);
        assert_eq!(found(named(Some(0), None, None), Flavor::Forever), None);
    }
}

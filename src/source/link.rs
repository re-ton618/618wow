//! A link to an addon's page on a site, as the user pastes it.

use crate::wow;

/// The page a link leads to: the addon's id there, or what finds it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Link {
    /// CurseForge's Install button, or `curseforge.com/projects/<id>`: the
    /// mod's id.
    CurseForgeId {
        id: u32,
    },
    CurseForge {
        slug: String,
    },
    WowInterface {
        id: u32,
    },
    GitHub {
        repo: String,
    },
    Wago {
        slug: String,
    },
}

/// What a link to no known site says.
const NOT_A_LINK: &str = "Not a CurseForge, WoWInterface, GitHub or Wago addon link.";

/// The page `text` links to. The scheme and `www.` are optional, the host
/// is read in any case, and the query and fragment are left out but where
/// they name the addon. The sites' Install buttons' links
/// (`curseforge://install?addonId=…`, `wago-app://addons/…`) are read too.
pub(crate) fn parse(text: &str) -> Result<Link, String> {
    let text = text.trim();
    let lower = text.to_lowercase();
    if let Some(rest) = lower.strip_prefix("curseforge://") {
        let id = rest
            .split_once('?')
            .map(|(_, query)| query)
            .unwrap_or_default()
            .split('&')
            .find_map(|pair| pair.strip_prefix("addonid=").and_then(leading_number));
        return id
            .map(|id| Link::CurseForgeId { id })
            .ok_or_else(|| NOT_A_LINK.to_owned());
    }
    const WAGO_APP: &str = "wago-app://addons/";
    if text
        .get(..WAGO_APP.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(WAGO_APP))
    {
        // In its own case: it may be a Wago id, which is case-sensitive.
        let slug = segment(&text[WAGO_APP.len()..]);
        return if is_slug(slug) {
            Ok(Link::Wago {
                slug: slug.to_owned(),
            })
        } else {
            Err(NOT_A_LINK.to_owned())
        };
    }
    if let Some(rest) = after(&lower, "curseforge.com/wow/addons/") {
        let slug = segment(rest);
        if is_slug(slug) {
            return Ok(Link::CurseForge {
                slug: slug.to_owned(),
            });
        }
    }
    if let Some(id) = after(&lower, "curseforge.com/projects/").and_then(leading_number) {
        return Ok(Link::CurseForgeId { id });
    }
    if let Some(rest) = after(&lower, "addons.wago.io/addons/") {
        let slug = segment(rest);
        if is_slug(slug) {
            return Ok(Link::Wago {
                slug: slug.to_owned(),
            });
        }
    }
    if let Some(rest) = after(&lower, "wowinterface.com/downloads/") {
        let id = ["info", "download", "fileinfo.php?id="]
            .iter()
            .find_map(|start| rest.strip_prefix(start).and_then(leading_number));
        if let Some(id) = id {
            return Ok(Link::WowInterface { id });
        }
    }
    if let Some(repo) = wow::github_repo(text) {
        return Ok(Link::GitHub { repo });
    }
    Err(NOT_A_LINK.to_owned())
}

/// What follows the first `marker` in `text`.
fn after<'a>(text: &'a str, marker: &str) -> Option<&'a str> {
    text.find(marker).map(|at| &text[at + marker.len()..])
}

/// The first path segment of `rest`: up to a `/`, the query, the fragment
/// or white space.
fn segment(rest: &str) -> &str {
    rest.split(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace())
        .next()
        .unwrap_or_default()
}

/// Whether `slug` can be a site's name for an addon page.
fn is_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// The number `text` starts with.
fn leading_number(text: &str) -> Option<u32> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    text[..end].parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_site_s_page_is_read() {
        assert_eq!(
            parse("https://www.curseforge.com/wow/addons/questie/files/123"),
            Ok(Link::CurseForge {
                slug: "questie".to_owned()
            })
        );
        assert_eq!(
            parse("  CurseForge.com/wow/addons/Deadly-Boss-Mods?x=1 "),
            Ok(Link::CurseForge {
                slug: "deadly-boss-mods".to_owned()
            })
        );
        let wowi = Ok(Link::WowInterface { id: 25159 });
        assert_eq!(
            parse("https://www.wowinterface.com/downloads/info25159-AHDB.html"),
            wowi
        );
        assert_eq!(
            parse("https://www.wowinterface.com/downloads/fileinfo.php?id=25159"),
            wowi
        );
        assert_eq!(parse("wowinterface.com/downloads/download25159-AHDB"), wowi);
        assert_eq!(
            parse("github.com/mooreatv/AuctionDB/releases"),
            Ok(Link::GitHub {
                repo: "mooreatv/AuctionDB".to_owned()
            })
        );
        assert_eq!(
            parse("https://addons.wago.io/addons/details/versions"),
            Ok(Link::Wago {
                slug: "details".to_owned()
            })
        );
        assert_eq!(
            parse("https://www.curseforge.com/projects/1844986"),
            Ok(Link::CurseForgeId { id: 1844986 })
        );
        assert_eq!(parse("https://example.com/x"), Err(NOT_A_LINK.to_owned()));
        assert_eq!(
            parse("https://www.curseforge.com/wow/addons/"),
            Err(NOT_A_LINK.to_owned())
        );
    }

    #[test]
    fn the_sites_install_buttons_are_read() {
        assert_eq!(
            parse("curseforge://install?addonId=263966&fileId=3148178"),
            Ok(Link::CurseForgeId { id: 263966 })
        );
        assert_eq!(
            parse("CurseForge://install?fileId=1"),
            Err(NOT_A_LINK.to_owned())
        );
        assert_eq!(
            parse("wago-app://addons/qv63A7Gb"),
            Ok(Link::Wago {
                slug: "qv63A7Gb".to_owned()
            })
        );
    }
}

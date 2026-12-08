//! Whether two versions an addon gives are the same one: sites and TOC
//! files write one version in many ways (`v16.02`, `16.02`,
//! `Questie-v12.18.0+v1.1.10.zip`).

/// `text` as versions are compared: trimmed, lowercased, without a
/// trailing `.zip` and one leading `v`.
fn normal(text: &str) -> String {
    let text = text.trim().to_lowercase();
    let text = text.strip_suffix(".zip").unwrap_or(&text);
    text.strip_prefix('v').unwrap_or(text).to_owned()
}

/// Whether `c` joins a version's token: a letter, a digit or a dot.
fn joins(c: char) -> bool {
    c.is_alphanumeric() || c == '.'
}

/// Whether `installed` and `latest` are the same version: equal, or the
/// shorter a whole token of the longer.
pub(crate) fn same(installed: &str, latest: &str) -> bool {
    let (installed, latest) = (normal(installed), normal(latest));
    if installed.is_empty() {
        return false;
    }
    if installed == latest {
        return true;
    }
    let (short, long) = if installed.len() <= latest.len() {
        (&installed, &latest)
    } else {
        (&latest, &installed)
    };
    if short.is_empty() {
        return false;
    }
    long.match_indices(short.as_str()).any(|(at, _)| {
        let before = &long[..at];
        let mut back = before.chars().rev();
        let starts = match back.next() {
            None => true,
            Some('v') => back.next().is_none_or(|c| !joins(c)),
            Some(c) => !joins(c),
        };
        let ends = long[at + short.len()..]
            .chars()
            .next()
            .is_none_or(|c| !joins(c));
        starts && ends
    })
}

#[cfg(test)]
mod tests {
    use super::same;

    #[test]
    fn versions_compare_by_whole_tokens() {
        assert!(!same("v2.8.2", "v2.8.4"));
        assert!(same("v16.02", "16.02"));
        assert!(same(
            "#Details.20261124.15450.172",
            "Details.20261124.15450.172"
        ));
        assert!(same("12.18.0", "Questie-v12.18.0+v1.1.10.zip"));
        assert!(!same("1.0", "1.0.2"));
        assert!(!same("1.0.2", "1.0.21"));
    }

    #[test]
    fn an_unknown_version_is_never_the_latest() {
        assert!(!same("", "1.0"));
        assert!(!same("  ", ""));
        assert!(!same("1.0", ""));
    }
}

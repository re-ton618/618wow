//! The sites' notes as plain text: HTML taken apart, Markdown and BBCode
//! left as they are.

/// The most of a text kept: a changelog is read, not archived.
const MOST_CHARS: usize = 8000;

/// `markup` as plain text: its HTML tags gone (lines and list items kept as
/// line breaks and `- `), its entities decoded, its blank lines at most
/// one at a time, trimmed, and cut at [`MOST_CHARS`] with a `…`.
pub(crate) fn plain(markup: &str) -> String {
    let markup = markup.replace("\r\n", "\n");
    let mut out = String::with_capacity(markup.len());
    let mut rest = markup.as_str();
    while let Some(at) = rest.find(['<', '&']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with('<') {
            match tag(rest) {
                Some((name, len)) => {
                    out.push_str(tag_text(&name));
                    rest = &rest[len..];
                }
                None => {
                    out.push('<');
                    rest = &rest[1..];
                }
            }
        } else {
            match entity(rest) {
                Some((decoded, len)) => {
                    out.push(decoded);
                    rest = &rest[len..];
                }
                None => {
                    out.push('&');
                    rest = &rest[1..];
                }
            }
        }
    }
    out.push_str(rest);
    tidy(&out)
}

/// The tag `text` starts with: its name, lowercased (`/p` for a closing
/// one), and its length. A tag is `<` and a letter, `/` or `!`, up to the
/// next `>`.
fn tag(text: &str) -> Option<(String, usize)> {
    let after = text[1..].chars().next()?;
    if !(after.is_ascii_alphabetic() || after == '/' || after == '!') {
        return None;
    }
    let end = text.find('>')?;
    let inner = &text[1..end];
    let name: String = inner
        .chars()
        .enumerate()
        .take_while(|(at, c)| c.is_ascii_alphanumeric() || (*at == 0 && *c == '/'))
        .map(|(_, c)| c.to_ascii_lowercase())
        .collect();
    Some((name, end + 1))
}

/// What the tag `name` stands for in plain text.
fn tag_text(name: &str) -> &'static str {
    match name {
        "br" | "/p" | "/div" | "/li" | "/tr" | "/h1" | "/h2" | "/h3" | "/h4" | "/h5" | "/h6" => {
            "\n"
        }
        "li" => "- ",
        _ => "",
    }
}

/// The entity `text` starts with, decoded, and its length.
fn entity(text: &str) -> Option<(char, usize)> {
    let end = text.get(..12).unwrap_or(text).find(';')?;
    let name = &text[1..end];
    let decoded = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" | "#39" => '\'',
        "nbsp" => ' ',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)?
        }
    };
    Some((decoded, end + 1))
}

/// `text` with each line's trailing spaces cut, no more than one blank line
/// in a row, trimmed, and cut at [`MOST_CHARS`].
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank = 0;
    for line in text.split('\n') {
        let line = line.trim_end();
        if line.is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(line);
        out.push('\n');
    }
    let out = out.trim();
    match out.char_indices().nth(MOST_CHARS) {
        Some((at, _)) => format!("{}…", &out[..at]),
        None => out.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_reads_as_plain_text() {
        assert_eq!(
            plain("<p>Fixed &amp; faster</p><ul><li>a &lt; b</li></ul>"),
            "Fixed & faster\n- a < b"
        );
        assert_eq!(plain("a < b"), "a < b");
        assert_eq!(plain("x &unknown; &#233;&#x41; y"), "x &unknown; éA y");
        assert_eq!(
            plain("one<br>two<br/>\r\n\r\n\r\n\r\nthree  \n<!-- gone -->"),
            "one\ntwo\n\nthree"
        );
        assert_eq!(
            plain("## v2\n- **Bold** [b]x[/b]"),
            "## v2\n- **Bold** [b]x[/b]"
        );
        let long = "a".repeat(MOST_CHARS + 5);
        let cut = plain(&long);
        assert_eq!(cut.chars().count(), MOST_CHARS + 1);
        assert!(cut.ends_with('…'));
    }
}

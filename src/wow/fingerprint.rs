//! The fingerprint CurseForge knows an addon folder by: a hash of the
//! hashes of the files its TOC files load (and those files load), each
//! without its white space. A port of WowUp's `CurseFolderScanner`.

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

/// What a TOC file's name may add to its folder's name, after `-` or `_`.
const TOC_SUFFIXES: [&str; 11] = [
    "mainline", "bcc", "tbc", "classic", "vanilla", "wrath", "wotlkc", "cata", "mists", "forever",
    "camelot",
];

/// The fingerprint CurseForge knows the folder `name` of `addons_dir` by.
pub(crate) fn fingerprint(addons_dir: &Path, name: &str) -> io::Result<u32> {
    let folder = addons_dir.join(name);
    let mut files = HashMap::new();
    walk(&folder, &name.to_lowercase(), &mut files)?;

    let mut scan = Scan {
        files: &files,
        matching: Vec::new(),
        seen: HashSet::new(),
    };
    let lower = name.to_lowercase();
    if let Some(bindings) = files.get(&format!("{lower}/bindings.xml")) {
        scan.matching.push(bindings.clone());
        scan.seen.insert(format!("{lower}/bindings.xml"));
    }
    let mut tocs: Vec<&String> = files.keys().filter(|key| is_toc_of(key, &lower)).collect();
    tocs.sort();
    for toc in tocs {
        scan.include(toc);
    }

    let mut hashes: Vec<u32> = scan
        .matching
        .iter()
        .filter_map(|path| fs::read(path).ok())
        .map(|bytes| file_hash(&bytes))
        .collect();
    hashes.sort_unstable();
    let joined: String = hashes.iter().map(u32::to_string).collect();
    Ok(murmur2(joined.bytes(), 1))
}

/// Each file under `dir` by its path relative to the AddOns folder
/// (`prefix` is `dir`'s), lowercased with `/` between its parts.
fn walk(dir: &Path, prefix: &str, files: &mut HashMap<String, PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let key = format!("{prefix}/{name}");
        if kind.is_dir() {
            walk(&entry.path(), &key, files)?;
        } else if kind.is_file() {
            files.insert(key, entry.path());
        }
    }
    Ok(())
}

/// Whether `key` is a TOC file directly in the folder `folder`: its name,
/// or its name and a client's after `-`, `_` or `|`.
fn is_toc_of(key: &str, folder: &str) -> bool {
    let Some(stem) = key
        .strip_prefix(folder)
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|file| file.strip_suffix(".toc"))
    else {
        return false;
    };
    let Some(rest) = stem.strip_prefix(folder) else {
        return false;
    };
    if rest.is_empty() {
        return true;
    }
    let Some(suffix) = rest.strip_prefix(['-', '_', '|']) else {
        return false;
    };
    TOC_SUFFIXES.contains(&suffix)
}

/// The files of a folder that make its fingerprint, found so far.
struct Scan<'a> {
    files: &'a HashMap<String, PathBuf>,
    /// Their real paths, in the order found, and their keys.
    matching: Vec<PathBuf>,
    seen: HashSet<String>,
}

impl Scan<'_> {
    /// Takes in the file `key` (relative, lowercased) and the files it
    /// loads.
    fn include(&mut self, key: &str) {
        let Some(path) = self.files.get(key) else {
            return;
        };
        if !self.seen.insert(key.to_owned()) {
            return;
        }
        self.matching.push(path.clone());
        let extension = path.extension().and_then(|extension| extension.to_str());
        let includes = match extension {
            Some("toc") | Some("xml") => {
                let Ok(bytes) = fs::read(path) else {
                    return;
                };
                let text = String::from_utf8_lossy(&bytes);
                if extension == Some("toc") {
                    toc_includes(&text)
                } else {
                    xml_includes(&text)
                }
            }
            _ => return,
        };
        let dir = key.rsplit_once('/').map_or("", |(dir, _)| dir);
        for include in includes {
            if include.chars().any(|c| c == '|' || c < ' ') {
                break;
            }
            let joined = std::iter::once(dir)
                .chain(include.split(['/', '\\']))
                .filter(|part| !part.is_empty() && *part != ".")
                .collect::<Vec<_>>()
                .join("/")
                .to_lowercase();
            self.include(&joined);
        }
    }
}

/// The files a TOC file loads: its lines that name a `.xml` or `.lua`
/// file, without what follows a `#`.
fn toc_includes(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| line.split('#').next().unwrap_or_default().trim())
        .filter(|line| {
            let lower = line.to_lowercase();
            (lower.ends_with(".xml") || lower.ends_with(".lua"))
                && line.len() > ".xml".len()
                && !line.contains("..")
        })
        .map(str::to_owned)
        .collect()
}

/// The files an XML file loads: each line's first `<Include file="…"/>`
/// or `<Script file="…"/>`, its comments left out.
fn xml_includes(text: &str) -> Vec<String> {
    let text = without_comments(text);
    text.lines()
        .filter_map(|line| first_file(line.trim()))
        .map(str::to_owned)
        .collect()
}

/// `text` without its `<!-- … -->` comments.
fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("<!--") {
        out.push_str(&rest[..open]);
        match rest[open + 4..].find("-->") {
            Some(close) => rest = &rest[open + 4 + close + 3..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// The file the first `<Include file=…/>` or `<Script file=…/>` of `line`
/// names: from its quote to the line's last quote followed by `/>`.
fn first_file(line: &str) -> Option<&str> {
    let lower = line.to_ascii_lowercase();
    // The last quote followed by optional white space and `/>`.
    let close = line
        .char_indices()
        .rev()
        .find(|(at, c)| matches!(c, '"' | '\'') && line[at + 1..].trim_start().starts_with("/>"))
        .map(|(at, _)| at)?;
    let mut from = 0;
    while let Some(found) = ["<include", "<script"]
        .iter()
        .filter_map(|tag| lower[from..].find(tag).map(|at| (from + at, tag.len())))
        .min()
    {
        let (at, tag) = found;
        from = at + 1;
        let after = &line[at + tag..];
        let spaced = after.trim_start();
        if spaced.len() == after.len() {
            continue;
        }
        if !spaced
            .get(..5)
            .is_some_and(|key| key.eq_ignore_ascii_case("file="))
        {
            continue;
        }
        let quoted = &spaced[5..];
        if !quoted.starts_with(['"', '\'']) {
            continue;
        }
        let start = line.len() - quoted.len() + 1;
        if close <= start {
            continue;
        }
        let file = &line[start..close];
        if !file.is_empty() && !file.contains("..") {
            return Some(file);
        }
    }
    None
}

/// A file's hash: of its bytes without tabs, line ends and spaces.
fn file_hash(bytes: &[u8]) -> u32 {
    murmur2(
        bytes
            .iter()
            .copied()
            .filter(|byte| !matches!(byte, 9 | 10 | 13 | 32)),
        1,
    )
}

/// MurmurHash2, 32 bits, of `bytes` (iterated twice: once for the length).
fn murmur2(bytes: impl Iterator<Item = u8> + Clone, seed: u32) -> u32 {
    const M: u32 = 0x5bd1_e995;
    const R: u32 = 24;
    let len = bytes.clone().count();
    let mut h = seed ^ len as u32;
    let mut bytes = bytes;
    let mut block = [0u8; 4];
    let mut filled = 0;
    let mut full = len / 4;
    while full > 0 {
        for slot in &mut block {
            *slot = bytes.next().unwrap_or_default();
        }
        let mut k = u32::from_le_bytes(block);
        k = k.wrapping_mul(M);
        k ^= k >> R;
        k = k.wrapping_mul(M);
        h = h.wrapping_mul(M);
        h ^= k;
        full -= 1;
    }
    for byte in bytes {
        block[filled] = byte;
        filled += 1;
    }
    if filled == 3 {
        h ^= u32::from(block[2]) << 16;
    }
    if filled >= 2 {
        h ^= u32::from(block[1]) << 8;
    }
    if filled >= 1 {
        h ^= u32::from(block[0]);
        h = h.wrapping_mul(M);
    }
    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^= h >> 15;
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(bytes: &[u8]) -> u32 {
        murmur2(bytes.iter().copied(), 1)
    }

    #[test]
    fn murmur2_hashes_as_curseforge_does() {
        assert_eq!(hash(b""), 1_540_447_798);
        assert_eq!(hash(b"abc"), 1_621_425_345);
        assert_eq!(hash(b"abcd"), 3_376_380_438);
        assert_eq!(file_hash(b"hello world"), 2_824_650_221);
        assert_eq!(file_hash(b"hello world"), hash(b"helloworld"));
    }

    #[test]
    fn the_files_the_tocs_load_make_the_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        let write = |path: &str, text: &str| {
            let path = dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write(
            "Thing/Thing.toc",
            "## Interface: 16001\r\n## Title: Thing\r\n# a comment\r\nCore.lua\r\nembeds.xml # trailing\r\n..\\Other\\Evil.lua\r\nmissing.lua\r\n",
        );
        write(
            "Thing/Thing_Forever.toc",
            "## Interface: 16001\nCore.lua\nForever.lua\n",
        );
        write("Thing/Core.lua", "local a = 1\n");
        write("Thing/Forever.lua", "local f = 2\n");
        write("Thing/Libs/Lib.lua", "lib = {}\n");
        write("Thing/Deep.lua", "deep = true\n");
        write("Thing/Hidden.lua", "hidden\n");
        write("Thing/Unlisted.lua", "never\n");
        write("Thing/Bindings.xml", "<Bindings/>\n");
        write(
            "Thing/embeds.xml",
            "<Ui>\n<!-- <Script file=\"Hidden.lua\"/> -->\n<Script file=\"Libs\\Lib.lua\"/>\n<Include file='more.xml' />\n</Ui>\n",
        );
        write("Thing/more.xml", "<Ui><Script file=\"Deep.lua\"/></Ui>\n");
        write("Other/Evil.lua", "evil\n");
        assert_eq!(fingerprint(dir.path(), "Thing").unwrap(), 406_136_559);
    }

    #[test]
    fn an_xml_line_names_the_file_up_to_its_last_quote() {
        assert_eq!(first_file("<Script file=\"a.lua\"/>"), Some("a.lua"));
        assert_eq!(first_file("<INCLUDE  FILE='b\\c.xml' />"), Some("b\\c.xml"));
        assert_eq!(first_file("<Script file=\"../x.lua\"/>"), None);
        assert_eq!(first_file("<Scriptfile=\"a.lua\"/>"), None);
        assert_eq!(first_file("<Script file=\"a.lua\">"), None);
    }
}

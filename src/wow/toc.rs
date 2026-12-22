//! An addon folder's TOC file: the `## Key: value` lines that say what the
//! addon is, which version, and where it comes from.

use std::io::{self, BufRead};

use super::Flavor;

/// What a TOC file says about its addon.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct Toc {
    pub title: String,
    pub version: String,
    pub author: String,
    pub notes: String,
    pub interfaces: Vec<u32>,
    /// CurseForge's project id.
    pub curse: Option<u32>,
    /// WoWInterface's file id.
    pub wowi: Option<u32>,
    /// Wago's project id.
    pub wago: Option<String>,
    /// Tukui's project id, and the folders its download holds.
    pub tukui: Option<i32>,
    pub tukui_folders: Vec<String>,
    /// The GitHub repository, as `owner/repo`.
    pub github: Option<String>,
    /// The addons it needs.
    pub deps: Vec<String>,
    /// The game's addon list groups it under this addon.
    pub group: String,
}

/// The lines whose value can differ by client, each held at its best so
/// far: how well it fits the flavor (lower is better), and its value.
#[derive(Default)]
struct Picked {
    title: Option<(u8, String)>,
    version: Option<(u8, String)>,
    author: Option<(u8, String)>,
    notes: Option<(u8, String)>,
}

/// Keeps `value` in `slot` when it fits the flavor better than what is
/// there: the first line made for the flavor, else the first made for
/// every client, else the first.
fn pick(slot: &mut Option<(u8, String)>, fit: u8, value: &str) {
    if slot.as_ref().is_none_or(|(held, _)| fit < *held) {
        *slot = Some((fit, value.to_owned()));
    }
}

/// A TOC file being read, line by line.
struct Reading {
    flavor: Flavor,
    toc: Toc,
    picked: Picked,
}

impl Reading {
    fn new(flavor: Flavor) -> Self {
        Self {
            flavor,
            toc: Toc::default(),
            picked: Picked::default(),
        }
    }

    /// Takes in the file's next line.
    fn line(&mut self, line: &str) {
        let line = line.trim_start_matches('\u{feff}').trim();
        let Some(rest) = line.strip_prefix("##") else {
            return;
        };
        let Some((key, value)) = rest.split_once(':') else {
            return;
        };
        let key = key.trim();
        let is = |name: &str| key.eq_ignore_ascii_case(name);
        let (value, allowed) = directives(value);
        if value.is_empty() {
            return;
        }
        // How well the line fits the flavor.
        let fit = || match &allowed {
            Some(types)
                if types
                    .iter()
                    .any(|kind| self.flavor.game_types().contains(&kind.as_str())) =>
            {
                0
            }
            None => 1,
            Some(_) => 2,
        };
        if is("title") {
            pick(&mut self.picked.title, fit(), value);
        } else if is("version") {
            pick(&mut self.picked.version, fit(), value);
        } else if is("author") {
            pick(&mut self.picked.author, fit(), value);
        } else if is("notes") || is("notes-enus") {
            pick(&mut self.picked.notes, fit(), value);
        } else if is("interface") {
            self.toc.interfaces = list(value).filter_map(|n| n.parse().ok()).collect();
        } else if is("x-curse-project-id") {
            self.toc.curse = value.parse().ok();
        } else if is("x-wowi-id") {
            self.toc.wowi = value.parse().ok();
        } else if is("x-wago-id") {
            self.toc.wago = Some(value.to_owned());
        } else if is("x-tukui-projectid") {
            self.toc.tukui = value.parse().ok();
        } else if is("x-tukui-projectfolders") {
            self.toc.tukui_folders = list(value).map(str::to_owned).collect();
        } else if is("dependencies") || is("requireddeps") || is("dep") {
            self.toc.deps.extend(list(value).map(str::to_owned));
        } else if is("group") {
            value.clone_into(&mut self.toc.group);
        } else if self.toc.github.is_none()
            && key.get(..2).is_some_and(|x| x.eq_ignore_ascii_case("x-"))
        {
            self.toc.github = github_repo(value);
        }
    }

    /// What the lines taken in say.
    fn done(mut self) -> Toc {
        let plain_of =
            |slot: Option<(u8, String)>| slot.map(|(_, value)| plain(&value)).unwrap_or_default();
        self.toc.title = plain_of(self.picked.title);
        self.toc.version = plain_of(self.picked.version);
        self.toc.author = plain_of(self.picked.author);
        self.toc.notes = plain_of(self.picked.notes);
        self.toc
    }
}

/// Reads a TOC file's text for `flavor`.
pub(crate) fn parse(text: &str, flavor: Flavor) -> Toc {
    let mut reading = Reading::new(flavor);
    for line in text.lines() {
        reading.line(line);
    }
    reading.done()
}

/// Reads the TOC file `file` for `flavor`, holding a line of it at a time:
/// an addon may keep its data in there (QuestieDB's is 18 MB for Forever,
/// 57 MB for Mists).
pub(crate) fn read(mut file: impl BufRead, flavor: Flavor) -> io::Result<Toc> {
    let mut reading = Reading::new(flavor);
    let mut line = Vec::new();
    while file.read_until(b'\n', &mut line)? > 0 {
        reading.line(&String::from_utf8_lossy(&line));
        line.clear();
    }
    Ok(reading.done())
}

/// A comma list's items, trimmed, the empty ones left out.
fn list(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
}

/// `value` without the `[AllowLoadGameType …]` and `[ExcludeLoadGameType …]`
/// it ends in, trimmed, and the client types the first names, lowercased
/// (`None` without one).
fn directives(value: &str) -> (&str, Option<Vec<String>>) {
    let mut value = value.trim();
    let mut allowed = None;
    while value.ends_with(']') {
        let Some(open) = value.rfind('[') else {
            break;
        };
        let inner = &value[open + 1..value.len() - 1];
        let (name, types) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
        if name.eq_ignore_ascii_case("AllowLoadGameType") {
            allowed = Some(list(types).map(str::to_ascii_lowercase).collect());
        } else if !name.eq_ignore_ascii_case("ExcludeLoadGameType") {
            break;
        }
        value = value[..open].trim_end();
    }
    (value, allowed)
}

/// The `owner/repo` of the GitHub URL in `value`, if there is one.
pub(crate) fn github_repo(value: &str) -> Option<String> {
    const HOST: &str = "github.com/";
    let at = value.find(HOST)?;
    let path = value[at + HOST.len()..]
        .split(|c: char| c.is_whitespace() || c == '?' || c == '#')
        .next()?;
    let mut segments = path.split('/').filter(|segment| !segment.is_empty());
    let owner = segments.next()?;
    let repo = segments.next()?;
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    (!repo.is_empty()).then(|| format!("{owner}/{repo}"))
}

/// `text` without the game's markup: colors (`|cffRRGGBB`, `|cnNAME:`,
/// `|r`), textures and atlases (`|T…|t`, `|A…|a`); `|n` is a space and
/// `||` a bar. Runs of white space become one space.
pub(crate) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '|' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some('|') => {
                chars.next();
                out.push('|');
            }
            Some('r') => {
                chars.next();
            }
            Some('n') => {
                chars.next();
                out.push(' ');
            }
            Some('c') => {
                chars.next();
                if chars.peek() == Some(&'n') {
                    // A named color, up to its `:`.
                    for skipped in chars.by_ref() {
                        if skipped == ':' {
                            break;
                        }
                    }
                } else {
                    let hex = chars
                        .clone()
                        .take(8)
                        .filter(char::is_ascii_hexdigit)
                        .count();
                    if hex == 8 {
                        chars.nth(7);
                    } else {
                        out.push_str("|c");
                    }
                }
            }
            Some(open @ ('T' | 'A')) => {
                let close = open.to_ascii_lowercase();
                chars.next();
                while let Some(skipped) = chars.next() {
                    if skipped == '|' && chars.peek() == Some(&close) {
                        chars.next();
                        break;
                    }
                }
            }
            _ => out.push('|'),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ELVUI: &str = "\u{feff}## Interface: 11509, 16001, 120105
## Version: v16.02
## Author: Elv, Simpy
## RequiredDeps: ElvUI_Libraries
## Notes: User Interface Replacement
## Title: |cff1784d1ElvUI|r |cfd9b9b9bMists|r [AllowLoadGameType mists]
## Title: |cff1784d1ElvUI|r |cfd9b9b9bMidnight|r [AllowLoadGameType standard]
## Title: |cff1784d1ElvUI|r |cfd9b9b9bForever|r [AllowLoadGameType camelot][ExcludeLoadGameType standard, classic]
## Title: |cff1784d1ElvUI|r |cfd9b9b9bClassic|r [AllowLoadGameType vanilla]
## X-Tukui-ProjectID: -2
## X-Tukui-ProjectFolders: ElvUI, ElvUI_Libraries, ElvUI_Options
## Group: ElvUI
Game\\load_mists.xml [AllowLoadGameType mists]
";

    #[test]
    fn the_title_made_for_the_flavor_wins_over_the_others() {
        let toc = parse(ELVUI, Flavor::Forever);
        assert_eq!(toc.title, "ElvUI Forever");
        assert_eq!(parse(ELVUI, Flavor::Retail).title, "ElvUI Midnight");
        assert_eq!(parse(ELVUI, Flavor::Classic).title, "ElvUI Mists");
        assert_eq!(toc.version, "v16.02");
        assert_eq!(toc.author, "Elv, Simpy");
        assert_eq!(toc.notes, "User Interface Replacement");
        assert_eq!(toc.interfaces, [11509, 16001, 120105]);
        assert_eq!(toc.tukui, Some(-2));
        assert_eq!(
            toc.tukui_folders,
            ["ElvUI", "ElvUI_Libraries", "ElvUI_Options"]
        );
        assert_eq!(toc.deps, ["ElvUI_Libraries"]);
        assert_eq!(toc.group, "ElvUI");
    }

    #[test]
    fn a_title_for_every_client_wins_over_one_for_another() {
        let text =
            "## Title: Other [AllowLoadGameType vanilla]\n## Title: Every\n## Title: Later\n";
        assert_eq!(parse(text, Flavor::Forever).title, "Every");
        let text = "## Title: First [AllowLoadGameType vanilla]\n## Title: Second [AllowLoadGameType tbc]\n";
        assert_eq!(parse(text, Flavor::Forever).title, "First");
    }

    #[test]
    fn color_codes_are_taken_out_of_a_title() {
        let text = "## Title: |cff1784d1ElvUI|r |cff5385edW|r|cff5094eai|r|cff4da4e7n|r|cff4ab4e4d|r|cff47c0e1T|r|cff44cbdfo|r|cff41d7ddo|r|cff41d7ddl|r|cff41d7dds|r [AllowLoadGameType standard, camelot]\n";
        assert_eq!(parse(text, Flavor::Forever).title, "ElvUI WindTools");
        let text = "## Title: Questie|cFF00FF00 v12.18.0|r\n";
        assert_eq!(parse(text, Flavor::Forever).title, "Questie v12.18.0");
    }

    #[test]
    fn the_ids_and_the_repository_are_read() {
        let text = "## X-Curse-Project-ID: 336518
## X-OpenSource-License: LGPLv3
## X-OpenSource-Releases: https://github.com/mooreatv/AuctionDB/releases
## X-Website: https://github.com/someone/else
## X-Wago-ID: R4N2zdNL
## x-wowi-id: 25159
## Dependencies: A, B
## Dep: C
";
        let toc = parse(text, Flavor::Forever);
        assert_eq!(toc.curse, Some(336518));
        assert_eq!(toc.wowi, Some(25159));
        assert_eq!(toc.wago.as_deref(), Some("R4N2zdNL"));
        assert_eq!(toc.github.as_deref(), Some("mooreatv/AuctionDB"));
        assert_eq!(toc.deps, ["A", "B", "C"]);
        assert_eq!(
            github_repo("git@x https://github.com/palanimForever/XPForever.git").as_deref(),
            Some("palanimForever/XPForever")
        );
        assert_eq!(github_repo("https://github.com/only"), None);
    }

    #[test]
    fn a_file_reads_as_its_text_does() {
        // Windows line ends, a byte that is no UTF-8, no line end at the end.
        let file =
            b"\xef\xbb\xbf## Title: Caf\xe9\r\n\r\nCore.lua\r\n## Version: 2\r\n## Author: Someone";
        let toc = read(&file[..], Flavor::Forever).unwrap();
        assert_eq!(toc, parse(&String::from_utf8_lossy(file), Flavor::Forever));
        assert_eq!(toc.title, "Caf\u{fffd}");
        assert_eq!((&*toc.version, &*toc.author), ("2", "Someone"));
    }

    #[test]
    fn empty_values_and_lines_without_two_hashes_are_skipped() {
        let text = "# Title: Not\n## Title:\n## RequiredDeps:\n## Title: Yes\n";
        let toc = parse(text, Flavor::Forever);
        assert_eq!(toc.title, "Yes");
        assert!(toc.deps.is_empty());
    }

    #[test]
    fn markup_is_taken_out_character_by_character() {
        assert_eq!(plain("|cnRED_FONT_COLOR:Red|r text"), "Red text");
        assert_eq!(plain("a|nb"), "a b");
        assert_eq!(plain("x |TInterface\\Icons\\a:16|t y"), "x y");
        assert_eq!(plain("x |A:atlas:16:16|a y"), "x y");
        assert_eq!(plain("a || b"), "a | b");
        assert_eq!(plain("|cff49b8e3工|r|cff42d3dd具|r 箱 ünï"), "工具 箱 ünï");
        assert_eq!(plain("  many   spaces\t"), "many spaces");
        assert_eq!(plain("|cnot hex"), "");
        assert_eq!(plain("|cXYZ"), "|cXYZ");
        assert_eq!(plain("end|"), "end|");
    }
}

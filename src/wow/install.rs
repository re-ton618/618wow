//! The game's installs: the folders it is installed in, each holding a
//! folder per flavor (`_forever_`, `_retail_`, …), and where to look for
//! them on this machine.

use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use super::Flavor;

/// One flavor of an install: what the app manages the addons of.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Install {
    /// The `World of Warcraft` folder.
    pub root: PathBuf,
    pub flavor: Flavor,
}

/// How far above a path its install's folder may be: from
/// `_forever_/Interface/AddOns` up to `World of Warcraft`.
const MOST_LEVELS_UP: usize = 3;
/// How many of a path's leading parts its label keeps before `…`.
const LEADING_PARTS: usize = 3;

impl Install {
    /// The flavor's folder (`…/World of Warcraft/_forever_`).
    pub(crate) fn flavor_dir(&self) -> PathBuf {
        self.root.join(self.flavor.dir())
    }

    pub(crate) fn addons_dir(&self) -> PathBuf {
        self.flavor_dir().join("Interface").join("AddOns")
    }

    /// What it is saved under.
    pub(crate) fn key(&self) -> String {
        self.flavor_dir().display().to_string()
    }

    /// Its flavor and where it is, short: `Forever · ~/Games/battlenet/…/World
    /// of Warcraft`, the home folder as `~`.
    pub(crate) fn label(&self) -> String {
        format!("{} · {}", self.flavor.label(), short(&self.root))
    }
}

/// `path` with the home folder as `~` and its middle parts as `…`.
fn short(path: &Path) -> String {
    let separator = std::path::MAIN_SEPARATOR_STR;
    let home = std::env::home_dir().filter(|home| !home.as_os_str().is_empty());
    let (start, rest) = match home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(rest) => (format!("~{separator}"), rest),
        None => {
            // The drive and the root, which are no parts of their own.
            let lead: PathBuf = path
                .components()
                .take_while(|part| matches!(part, Component::Prefix(_) | Component::RootDir))
                .collect();
            let rest = path.strip_prefix(&lead).unwrap_or(path);
            (lead.display().to_string(), rest)
        }
    };
    let parts: Vec<_> = rest
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    let shown = if parts.len() > LEADING_PARTS {
        let mut kept = parts[..LEADING_PARTS - 1].to_vec();
        kept.push("…".into());
        kept.push(parts[parts.len() - 1].clone());
        kept.join(separator)
    } else {
        parts.join(separator)
    };
    format!("{start}{shown}")
}

/// The flavors installed under each of `roots`, once each: a flavor's
/// folder with an `Interface/AddOns` or a `WTF` folder in it.
pub(crate) fn installs(roots: &[PathBuf]) -> Vec<Install> {
    let mut seen = Vec::new();
    let mut found = Vec::new();
    for root in roots {
        for flavor in Flavor::ALL {
            let install = Install {
                root: root.clone(),
                flavor,
            };
            let dir = install.flavor_dir();
            let used = dir.join("Interface").join("AddOns").is_dir() || dir.join("WTF").is_dir();
            if !dir.is_dir() || !used {
                continue;
            }
            let real = fs::canonicalize(&dir).unwrap_or(dir);
            if !seen.contains(&real) {
                seen.push(real);
                found.push(install);
            }
        }
    }
    found
}

/// The `World of Warcraft` folder `path` is, or is in (its flavor's
/// folder, its AddOns folder): the nearest that has an install.
pub(crate) fn root_of(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .take(MOST_LEVELS_UP + 1)
        .find(|root| !installs(&[root.to_path_buf()]).is_empty())
        .map(Path::to_path_buf)
}

/// The `World of Warcraft` folders where the game is usually installed on
/// this machine that are there.
pub(crate) fn find_roots() -> Vec<PathBuf> {
    candidates()
        .into_iter()
        .filter(|root| root.is_dir())
        .collect()
}

/// The folders `parent/*/then`, one for each folder in `parent`.
fn under_each(parent: &Path, then: &[&str]) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| then.iter().fold(entry.path(), |path, part| path.join(part)))
        .collect();
    found.sort();
    found
}

#[cfg(not(windows))]
fn candidates() -> Vec<PathBuf> {
    const WOW: &str = "World of Warcraft";
    const X86: &str = "Program Files (x86)";
    let mut roots = Vec::new();
    if let Some(home) = std::env::home_dir() {
        let games = home.join("Games");
        if let Ok(entries) = fs::read_dir(&games) {
            let mut prefixes: Vec<PathBuf> =
                entries.filter_map(Result::ok).map(|e| e.path()).collect();
            prefixes.sort();
            for prefix in prefixes {
                for files in [X86, "Program Files"] {
                    roots.push(prefix.join("drive_c").join(files).join(WOW));
                }
            }
        }
        roots.push(games.join(WOW));
        roots.push(home.join(".wine/drive_c").join(X86).join(WOW));
        roots.extend(under_each(
            &home.join(".local/share/bottles/bottles"),
            &["drive_c", X86, WOW],
        ));
        roots.extend(under_each(
            &home.join(".var/app/com.usebottles.bottles/data/bottles/bottles"),
            &["drive_c", X86, WOW],
        ));
    }
    roots.extend(under_each(Path::new("/mnt"), &[X86, WOW]));
    if let Ok(user) = std::env::var("USER") {
        roots.extend(under_each(&Path::new("/run/media").join(user), &[X86, WOW]));
    }
    roots
}

#[cfg(windows)]
fn candidates() -> Vec<PathBuf> {
    use std::os::windows::process::CommandExt;
    /// Keeps `reg` from flashing a console window.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const KEYS: [&str; 3] = [
        r"HKLM\SOFTWARE\WOW6432Node\Blizzard Entertainment\World of Warcraft",
        r"HKLM\SOFTWARE\Blizzard Entertainment\World of Warcraft",
        r"HKCU\SOFTWARE\Blizzard Entertainment\World of Warcraft",
    ];
    let mut roots: Vec<PathBuf> = KEYS
        .iter()
        .filter_map(|key| {
            let output = std::process::Command::new("reg")
                .args(["query", key, "/v", "InstallPath"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .ok()?;
            install_path(&String::from_utf8_lossy(&output.stdout))
        })
        .collect();
    for drive in 'C'..='G' {
        for place in [
            r"Program Files (x86)\World of Warcraft",
            r"Program Files\World of Warcraft",
            r"Games\World of Warcraft",
            r"World of Warcraft",
        ] {
            roots.push(PathBuf::from(format!(r"{drive}:\{place}")));
        }
    }
    roots
}

/// The install folder in what `reg query … /v InstallPath` printed: the
/// text after `REG_SZ`, the flavor's folder it may name taken off.
#[cfg(any(windows, test))]
fn install_path(reg_output: &str) -> Option<PathBuf> {
    let line = reg_output.lines().find(|line| line.contains("REG_SZ"))?;
    let (_, path) = line.split_once("REG_SZ")?;
    let path = path.trim().trim_end_matches(['\\', '/']);
    if path.is_empty() {
        return None;
    }
    let path = match path.rfind(['\\', '/']) {
        Some(at)
            if Flavor::ALL
                .iter()
                .any(|flavor| flavor.dir().eq_ignore_ascii_case(&path[at + 1..])) =>
        {
            &path[..at]
        }
        _ => path,
    };
    Some(PathBuf::from(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_used_flavor_of_an_install_is_found_once() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("World of Warcraft");
        fs::create_dir_all(root.join("_forever_/Interface/AddOns")).unwrap();
        fs::create_dir_all(root.join("_retail_/WTF")).unwrap();
        // Neither addons nor settings: not used.
        fs::create_dir_all(root.join("_classic_/Data")).unwrap();
        let found = installs(&[root.clone(), dir.path().join("missing"), root.clone()]);
        assert_eq!(
            found,
            [
                Install {
                    root: root.clone(),
                    flavor: Flavor::Forever
                },
                Install {
                    root: root.clone(),
                    flavor: Flavor::Retail
                },
            ]
        );
        assert_eq!(
            found[0].addons_dir(),
            root.join("_forever_").join("Interface").join("AddOns")
        );
        // From the install's folder, or a folder in it.
        assert_eq!(root_of(&root), Some(root.clone()));
        assert_eq!(root_of(&found[0].addons_dir()), Some(root.clone()));
        assert_eq!(root_of(dir.path()), None);
    }

    #[test]
    fn a_label_is_short() {
        // In the system's separator, as the label is.
        let native = |label: &str| label.replace('/', std::path::MAIN_SEPARATOR_STR);
        let install = Install {
            root: PathBuf::from("/mnt/windows/Program Files (x86)/World of Warcraft"),
            flavor: Flavor::Forever,
        };
        assert_eq!(
            install.label(),
            native("Forever · /mnt/windows/…/World of Warcraft")
        );
        let home = std::env::home_dir().unwrap();
        let install = Install {
            root: home.join("Games/battlenet/drive_c/Program Files (x86)/World of Warcraft"),
            flavor: Flavor::Forever,
        };
        assert_eq!(
            install.label(),
            native("Forever · ~/Games/battlenet/…/World of Warcraft")
        );
        let install = Install {
            root: PathBuf::from("/games/World of Warcraft"),
            flavor: Flavor::ClassicEra,
        };
        assert_eq!(
            install.label(),
            native("Classic Era · /games/World of Warcraft")
        );
    }

    #[test]
    fn the_registry_names_the_install_folder() {
        let output = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432Node\\Blizzard Entertainment\\World of Warcraft\r\n    InstallPath    REG_SZ    C:\\Program Files (x86)\\World of Warcraft\\_retail_\\\r\n\r\n";
        assert_eq!(
            install_path(output),
            Some(PathBuf::from(r"C:\Program Files (x86)\World of Warcraft"))
        );
        let output = "    InstallPath    REG_SZ    D:\\Games\\World of Warcraft\r\n";
        assert_eq!(
            install_path(output),
            Some(PathBuf::from(r"D:\Games\World of Warcraft"))
        );
        assert_eq!(
            install_path(
                "ERROR: The system was unable to find the specified registry key or value."
            ),
            None
        );
    }
}

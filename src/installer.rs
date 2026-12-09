//! Installing an addon's download into an AddOns folder, and taking an
//! addon out of it. Blocking, plain Rust: the store runs it off the UI
//! thread.
//!
//! A download is unpacked into a stage folder inside the AddOns folder
//! first (`.618wow-stage-<id>`, which the game skips), then swapped in by
//! renames: the old folders go into the stage, the new ones out of it. A
//! failure part way puts the old ones back. Nothing outside the AddOns
//! folder is touched: the addons' settings in `WTF` stay as they are.

use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, BufReader},
    path::{Component, Path, PathBuf},
    thread,
    time::Duration,
};

use zip::ZipArchive;

use crate::source;

/// How long a rename the system refused waits before each next try: a
/// file of the folder may be open (Windows locks those).
const RETRY_WAITS: [Duration; 3] = [
    Duration::from_millis(80),
    Duration::from_millis(160),
    Duration::from_millis(240),
];

/// Whether `name` is a folder of the AddOns folder the app may touch: one
/// plain name, not hidden.
fn plain(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\']) && !name.starts_with('.')
}

/// Downloads `url` and installs what it holds in `addons_dir`, in place of
/// the folders `replaces` (the addon `id` had). Says the folders installed,
/// by name.
pub(crate) fn install(
    addons_dir: &Path,
    id: &str,
    replaces: &[String],
    url: &str,
) -> Result<Vec<String>, String> {
    staged(addons_dir, id, |stage| {
        let zip = stage.join("download.zip");
        source::download(url, &zip)?;
        install_zip(addons_dir, stage, replaces, &zip)
    })
}

/// Installs the addons the zip archive `zip` (a file of the user's) holds
/// in `addons_dir`, over the folders of the same names, by way of the
/// stage folder of `id`. Says the folders installed, by name.
pub(crate) fn install_file(addons_dir: &Path, id: &str, zip: &Path) -> Result<Vec<String>, String> {
    staged(addons_dir, id, |stage| {
        install_zip(addons_dir, stage, &[], zip)
    })
}

/// Runs `work` in the stage folder of `id`, made empty for it, then takes
/// the folder away.
fn staged(
    addons_dir: &Path,
    id: &str,
    work: impl FnOnce(&Path) -> Result<Vec<String>, String>,
) -> Result<Vec<String>, String> {
    if !plain(id) {
        return Err(format!("“{id}” is no addon folder."));
    }
    let stage = addons_dir.join(format!(".618wow-stage-{id}"));
    if stage.exists() {
        fs::remove_dir_all(&stage).map_err(|error| said("clear the last try", &error))?;
    }
    fs::create_dir_all(&stage).map_err(|error| said("make the stage folder", &error))?;
    let installed = work(&stage);
    if let Err(error) = fs::remove_dir_all(&stage) {
        log::warn!("618wow: unable to remove {}: {error}", stage.display());
    }
    installed
}

/// What failing to `doing` says.
fn said(doing: &str, error: &io::Error) -> String {
    format!("Unable to {doing}: {error}.")
}

/// One file or folder of the archive to unpack.
struct Entry {
    index: usize,
    path: PathBuf,
    is_dir: bool,
}

/// The parts of `path`, as text.
fn parts(path: &Path) -> Vec<&str> {
    path.components()
        .filter_map(|part| match part {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect()
}

fn is_toc(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("toc"))
}

/// An open zip archive: what of it is unpacked (the folder around the
/// addons' folders taken off), and the addons' folders among it.
struct Contents {
    archive: ZipArchive<BufReader<File>>,
    entries: Vec<Entry>,
    new: BTreeSet<String>,
}

/// Opens the zip archive `zip` and finds the addons in it.
fn read_zip(zip: &Path) -> Result<Contents, String> {
    let file = File::open(zip).map_err(|error| said("open the archive", &error))?;
    let mut archive = ZipArchive::new(BufReader::new(file))
        .map_err(|error| format!("Not a zip archive: {error}."))?;

    let mut entries = Vec::new();
    for index in 0..archive.len() {
        let file = archive
            .by_index(index)
            .map_err(|error| format!("The archive is damaged: {error}."))?;
        // What would land outside the folder it is unpacked in has no name.
        let Some(path) = file.enclosed_name() else {
            continue;
        };
        let top = parts(&path).first().copied().unwrap_or_default().to_owned();
        if top.is_empty() || top == "__MACOSX" || top.starts_with('.') {
            continue;
        }
        entries.push(Entry {
            index,
            path,
            is_dir: file.is_dir(),
        });
    }

    // One folder around the addons' folders: they are what is installed.
    let tops: BTreeSet<String> = entries
        .iter()
        .filter(|entry| entry.is_dir || parts(&entry.path).len() > 1)
        .filter_map(|entry| parts(&entry.path).first().map(|top| (*top).to_owned()))
        .collect();
    let toc_at = |depth: usize| {
        entries.iter().any(|entry| {
            let parts = parts(&entry.path);
            !entry.is_dir && parts.len() == depth && is_toc(parts[depth - 1])
        })
    };
    let wrapped = tops.len() == 1 && !toc_at(2) && toc_at(3);
    if wrapped {
        for entry in &mut entries {
            entry.path = entry.path.components().skip(1).collect();
        }
    }

    // The folders that hold a TOC file: the addons.
    let new: BTreeSet<String> = entries
        .iter()
        .filter(|entry| !entry.is_dir)
        .filter_map(|entry| match parts(&entry.path).as_slice() {
            [folder, file] if is_toc(file) && plain(folder) => Some((*folder).to_owned()),
            _ => None,
        })
        .collect();
    if new.is_empty() {
        return Err("The archive holds no addon.".to_owned());
    }
    Ok(Contents {
        archive,
        entries,
        new,
    })
}

/// The addons' folders the zip archive `zip` would install, by name.
pub(crate) fn addons_in(zip: &Path) -> Result<Vec<String>, String> {
    read_zip(zip).map(|contents| contents.new.into_iter().collect())
}

/// Installs the archive `zip` in `addons_dir`, by way of `stage`, in place
/// of the folders `replaces`. Says the folders installed, by name.
pub(crate) fn install_zip(
    addons_dir: &Path,
    stage: &Path,
    replaces: &[String],
    zip: &Path,
) -> Result<Vec<String>, String> {
    let Contents {
        mut archive,
        entries,
        new,
    } = read_zip(zip)?;

    let unpacked = stage.join("new");
    for entry in &entries {
        let parts = parts(&entry.path);
        let inside = parts.first().is_some_and(|folder| new.contains(*folder));
        if !inside || (parts.len() < 2 && !entry.is_dir) {
            continue;
        }
        let to = unpacked.join(&entry.path);
        if entry.is_dir {
            fs::create_dir_all(&to).map_err(|error| said("unpack the archive", &error))?;
            continue;
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(|error| said("unpack the archive", &error))?;
        }
        let mut file = archive
            .by_index(entry.index)
            .map_err(|error| format!("The archive is damaged: {error}."))?;
        let mut out = File::create(&to).map_err(|error| said("unpack the archive", &error))?;
        io::copy(&mut file, &mut out).map_err(|error| said("unpack the archive", &error))?;
    }

    let old = stage.join("old");
    fs::create_dir_all(&old).map_err(|error| said("make the stage folder", &error))?;
    let replaced: BTreeSet<&str> = replaces
        .iter()
        .map(String::as_str)
        .filter(|name| plain(name))
        .chain(new.iter().map(String::as_str))
        .collect();
    let mut moved_out = Vec::new();
    let mut moved_in = Vec::new();
    let swapped = swap(
        addons_dir,
        &unpacked,
        &old,
        &replaced,
        &new,
        &mut moved_out,
        &mut moved_in,
    );
    if let Err(error) = swapped {
        // Back as it was: the new folders out, the old ones in.
        for name in moved_in.iter().rev() {
            if let Err(error) = retry(|| fs::rename(addons_dir.join(name), unpacked.join(name))) {
                log::warn!("618wow: unable to take {name} back out: {error}");
            }
        }
        for name in moved_out.iter().rev() {
            if let Err(error) = retry(|| fs::rename(old.join(name), addons_dir.join(name))) {
                log::warn!("618wow: unable to put {name} back: {error}");
            }
        }
        return Err(said("replace the addon's folders", &error));
    }
    Ok(new.into_iter().collect())
}

/// Moves each of `replaced` that is in `addons_dir` into `old`, then each
/// of `new` from `unpacked` into `addons_dir`, noting each move done.
fn swap<'a>(
    addons_dir: &Path,
    unpacked: &Path,
    old: &Path,
    replaced: &BTreeSet<&'a str>,
    new: &'a BTreeSet<String>,
    moved_out: &mut Vec<&'a str>,
    moved_in: &mut Vec<&'a str>,
) -> io::Result<()> {
    for &name in replaced {
        let live = addons_dir.join(name);
        if fs::symlink_metadata(&live).is_ok() {
            retry(|| fs::rename(&live, old.join(name)))?;
            moved_out.push(name);
        }
    }
    for name in new {
        retry(|| fs::rename(unpacked.join(name), addons_dir.join(name)))?;
        moved_in.push(name);
    }
    Ok(())
}

/// Runs `step` until it works, waiting longer each time, or it has failed
/// as many times as there are waits and once more.
pub(crate) fn retry(mut step: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    for wait in RETRY_WAITS {
        if step().is_ok() {
            return Ok(());
        }
        thread::sleep(wait);
    }
    step()
}

/// Takes the folders `folders` out of `addons_dir`.
pub(crate) fn remove(addons_dir: &Path, folders: &[String]) -> Result<(), String> {
    for name in folders.iter().filter(|name| plain(name)) {
        match fs::remove_dir_all(addons_dir.join(name)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("Unable to remove {name}: {error}.")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::*;

    /// A zip at `path` holding `files` (`(name, text)`; a name ending in
    /// `/` is a folder).
    fn zip(path: &Path, files: &[(&str, &str)]) {
        let mut writer = ZipWriter::new(File::create(path).unwrap());
        let options = SimpleFileOptions::default();
        for (name, text) in files {
            if name.ends_with('/') {
                writer.add_directory(*name, options).unwrap();
            } else {
                writer.start_file(*name, options).unwrap();
                writer.write_all(text.as_bytes()).unwrap();
            }
        }
        writer.finish().unwrap();
    }

    /// An AddOns folder holding `folders`, each with its TOC file saying
    /// `old`, and a stage folder and a `WTF` folder beside it.
    fn addons(folders: &[&str]) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let addons = dir.path().join("Interface/AddOns");
        for folder in folders {
            fs::create_dir_all(addons.join(folder)).unwrap();
            fs::write(addons.join(folder).join(format!("{folder}.toc")), "old").unwrap();
        }
        fs::create_dir_all(dir.path().join("WTF")).unwrap();
        fs::write(dir.path().join("WTF/keep"), "").unwrap();
        let stage = addons.join(".618wow-stage-test");
        fs::create_dir_all(&stage).unwrap();
        (dir, addons, stage)
    }

    fn read(path: PathBuf) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn a_folder_around_the_addon_is_taken_off() {
        let (_dir, addons, stage) = addons(&["Thing"]);
        let archive = stage.join("download.zip");
        zip(
            &archive,
            &[
                ("Thing-1.2/", ""),
                ("Thing-1.2/Thing/", ""),
                ("Thing-1.2/Thing/Thing.toc", "new"),
                ("Thing-1.2/Thing/core/main.lua", "code"),
                ("Thing-1.2/README.md", "read me"),
            ],
        );
        let installed = install_zip(&addons, &stage, &["Thing".to_owned()], &archive).unwrap();
        assert_eq!(installed, ["Thing"]);
        assert_eq!(read(addons.join("Thing/Thing.toc")), "new");
        assert_eq!(read(addons.join("Thing/core/main.lua")), "code");
        assert!(!addons.join("Thing-1.2").exists());
        assert!(!addons.join("README.md").exists());
    }

    #[test]
    fn every_folder_of_a_download_is_installed_and_stale_ones_go() {
        let (dir, addons, stage) = addons(&["Big", "Big_Options", "Big_Old", "Other"]);
        let archive = stage.join("download.zip");
        zip(
            &archive,
            &[
                ("Big/Big.toc", "new"),
                ("Big_Options/Big_Options.toc", "new"),
                ("Big_Libraries/Big_Libraries.toc", "new"),
                ("__MACOSX/Big/._Big.toc", "junk"),
                (".hidden/x.toc", "junk"),
                ("loose.txt", "junk"),
            ],
        );
        let replaces = ["Big", "Big_Options", "Big_Old", "../WTF"].map(str::to_owned);
        let installed = install_zip(&addons, &stage, &replaces, &archive).unwrap();
        assert_eq!(installed, ["Big", "Big_Libraries", "Big_Options"]);
        for folder in installed {
            assert_eq!(
                read(addons.join(&folder).join(format!("{folder}.toc"))),
                "new"
            );
        }
        assert!(!addons.join("Big_Old").exists());
        assert_eq!(read(addons.join("Other/Other.toc")), "old");
        assert!(!addons.join("__MACOSX").exists());
        assert!(!addons.join(".hidden").exists());
        assert!(!addons.join("loose.txt").exists());
        assert!(dir.path().join("WTF/keep").exists());
    }

    #[test]
    fn an_entry_that_climbs_out_is_skipped() {
        let (dir, addons, stage) = addons(&[]);
        let archive = stage.join("download.zip");
        zip(
            &archive,
            &[
                ("Thing/Thing.toc", "new"),
                ("../../../escaped.txt", "evil"),
                ("Thing/../../escaped.txt", "evil"),
            ],
        );
        let installed = install_zip(&addons, &stage, &[], &archive).unwrap();
        assert_eq!(installed, ["Thing"]);
        assert!(!dir.path().join("escaped.txt").exists());
        assert!(!addons.join("escaped.txt").exists());
        assert!(!stage.join("escaped.txt").exists());
    }

    #[test]
    fn an_archive_without_an_addon_changes_nothing() {
        let (_dir, addons, stage) = addons(&["Thing"]);
        let archive = stage.join("download.zip");
        zip(
            &archive,
            &[("Thing/readme.txt", "no toc"), ("notes.txt", "")],
        );
        let failed = install_zip(&addons, &stage, &["Thing".to_owned()], &archive);
        assert_eq!(failed, Err("The archive holds no addon.".to_owned()));
        assert_eq!(read(addons.join("Thing/Thing.toc")), "old");
        assert!(!addons.join("Thing/readme.txt").exists());
    }

    #[test]
    fn a_zip_of_the_user_s_is_read_then_installed_over_its_folders() {
        let (dir, addons, _stage) = addons(&["Thing", "Other"]);
        let archive = dir.path().join("Thing-2.0.zip");
        zip(
            &archive,
            &[
                ("Thing-2.0/Thing/Thing.toc", "new"),
                ("Thing-2.0/Thing_Config/Thing_Config.toc", "new"),
            ],
        );
        assert_eq!(addons_in(&archive).unwrap(), ["Thing", "Thing_Config"]);
        let installed = install_file(&addons, "zip", &archive).unwrap();
        assert_eq!(installed, ["Thing", "Thing_Config"]);
        assert_eq!(read(addons.join("Thing/Thing.toc")), "new");
        assert_eq!(read(addons.join("Other/Other.toc")), "old");
        assert!(archive.exists());
        assert!(!addons.join(".618wow-stage-zip").exists());
    }

    #[test]
    fn a_file_that_is_no_zip_holds_no_addon() {
        let (dir, _addons, _stage) = addons(&[]);
        let file = dir.path().join("notes.zip");
        fs::write(&file, "not a zip").unwrap();
        assert!(
            addons_in(&file)
                .unwrap_err()
                .starts_with("Not a zip archive: ")
        );
    }

    #[test]
    fn removing_takes_only_the_addons_folders() {
        let (dir, addons, _stage) = addons(&["Thing", "Thing_Data", "Other"]);
        let folders = ["Thing", "Thing_Data", "Gone", "..", "../WTF"].map(str::to_owned);
        remove(&addons, &folders).unwrap();
        assert!(!addons.join("Thing").exists());
        assert!(!addons.join("Thing_Data").exists());
        assert!(addons.join("Other").exists());
        assert!(dir.path().join("WTF/keep").exists());
    }
}

//! The settings folder (`WTF`) of a flavor, as zips beside it in
//! `618wow-backups`, and one of them put back. Blocking, plain Rust: the
//! store and the command line run it off the UI thread.
//!
//! A backup is written as `WTF-<stamp>.zip.part`, then renamed: a zip
//! without `.part` is whole. Restoring unpacks into a stage folder beside
//! `WTF` first (`.618wow-restore-<stamp>`), backs up the `WTF` there, then
//! swaps the folders by renames.

use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter},
    path::{Component, Path, PathBuf},
};

use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::installer::retry;

/// The folder of a flavor's folder the backups are kept in.
const DIR: &str = "618wow-backups";
/// The settings folder, and what a backup's name starts and ends with.
const WTF: &str = "WTF";
const PREFIX: &str = "WTF-";
const SUFFIX: &str = ".zip";

/// A backup of the settings: its file's name, where it is, and its size in
/// bytes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Backup {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
}

impl Backup {
    /// When it was made, `2026-12-08 14:30:00` from
    /// `WTF-20261208-143000.zip`; its name when it is shaped otherwise.
    pub(crate) fn when(&self) -> String {
        let stamp = self
            .name
            .strip_prefix(PREFIX)
            .and_then(|rest| rest.strip_suffix(SUFFIX))
            .filter(|stamp| {
                stamp.len() == 15
                    && stamp.bytes().enumerate().all(|(at, byte)| {
                        if at == 8 {
                            byte == b'-'
                        } else {
                            byte.is_ascii_digit()
                        }
                    })
            });
        match stamp {
            Some(s) => format!(
                "{}-{}-{} {}:{}:{}",
                &s[..4],
                &s[4..6],
                &s[6..8],
                &s[9..11],
                &s[11..13],
                &s[13..15]
            ),
            None => self.name.clone(),
        }
    }
}

/// Now, as backups are named: local time, `YYYYMMDD-HHMMSS`.
pub(crate) fn stamp() -> String {
    jiff::ZonedDateTime::now()
        .strftime("%Y%m%d-%H%M%S")
        .to_string()
}

/// Where the backups of the flavor's folder `flavor_dir` are kept.
pub(crate) fn dir(flavor_dir: &Path) -> PathBuf {
    flavor_dir.join(DIR)
}

/// Zips `flavor_dir/WTF` into `618wow-backups/WTF-<stamp>.zip` beside it.
pub(crate) fn make(flavor_dir: &Path, stamp: &str) -> Result<Backup, String> {
    let wtf = flavor_dir.join(WTF);
    if !wtf.is_dir() {
        return Err("No WTF folder to back up.".to_owned());
    }
    let dir = dir(flavor_dir);
    let name = format!("{PREFIX}{stamp}{SUFFIX}");
    let path = dir.join(&name);
    let part = dir.join(format!("{name}.part"));
    let written = fs::create_dir_all(&dir)
        .map_err(|error| error.to_string())
        .and_then(|()| write_zip(&wtf, &part))
        .and_then(|()| fs::rename(&part, &path).map_err(|error| error.to_string()))
        .and_then(|()| fs::metadata(&path).map_err(|error| error.to_string()));
    match written {
        Ok(metadata) => Ok(Backup {
            name,
            path,
            size: metadata.len(),
        }),
        Err(error) => {
            drop(fs::remove_file(&part));
            Err(format!("Unable to back up the settings: {error}."))
        }
    }
}

/// Writes the folder `wtf` into the zip `to`, its entries under `WTF/`.
fn write_zip(wtf: &Path, to: &Path) -> Result<(), String> {
    let file = File::create(to).map_err(|error| error.to_string())?;
    let mut writer = ZipWriter::new(BufWriter::new(file));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    writer
        .add_directory(format!("{WTF}/"), options)
        .map_err(|error| error.to_string())?;
    add_folder(&mut writer, wtf, WTF, options)?;
    writer.finish().map_err(|error| error.to_string())?;
    Ok(())
}

/// Adds what the folder `dir` holds to `writer` under `prefix`, by name;
/// links are left out.
pub(crate) fn add_folder(
    writer: &mut ZipWriter<BufWriter<File>>,
    dir: &Path,
    prefix: &str,
    options: SimpleFileOptions,
) -> Result<(), String> {
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(dir)
        .and_then(Iterator::collect)
        .map_err(|error: io::Error| error.to_string())?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        let name = format!("{prefix}/{}", entry.file_name().to_string_lossy());
        if kind.is_dir() {
            writer
                .add_directory(format!("{name}/"), options)
                .map_err(|error| error.to_string())?;
            add_folder(writer, &entry.path(), &name, options)?;
        } else if kind.is_file() {
            writer
                .start_file(name, options)
                .map_err(|error| error.to_string())?;
            let mut file = File::open(entry.path()).map_err(|error| error.to_string())?;
            io::copy(&mut file, writer).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

/// The backups of `flavor_dir`, the newest first.
pub(crate) fn list(flavor_dir: &Path) -> Vec<Backup> {
    let Ok(entries) = fs::read_dir(dir(flavor_dir)) else {
        return Vec::new();
    };
    let mut backups: Vec<Backup> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let metadata = entry.metadata().ok()?;
            (name.starts_with(PREFIX) && name.ends_with(SUFFIX) && metadata.is_file()).then(|| {
                Backup {
                    path: entry.path(),
                    name,
                    size: metadata.len(),
                }
            })
        })
        .collect();
    backups.sort_by(|a, b| b.name.cmp(&a.name));
    backups
}

/// Puts the backup `zip` back as `flavor_dir/WTF`, after backing up the one
/// there (as `WTF-<stamp>.zip`).
pub(crate) fn restore(flavor_dir: &Path, zip: &Path, stamp: &str) -> Result<(), String> {
    let stage = flavor_dir.join(format!(".618wow-restore-{stamp}"));
    if stage.exists() {
        fs::remove_dir_all(&stage)
            .map_err(|error| format!("Unable to clear the last try: {error}."))?;
    }
    let restored = restore_by(flavor_dir, zip, stamp, &stage);
    if let Err(error) = fs::remove_dir_all(&stage)
        && error.kind() != io::ErrorKind::NotFound
    {
        log::warn!("618wow: unable to remove {}: {error}", stage.display());
    }
    restored
}

/// [`restore`] by way of `stage`.
fn restore_by(flavor_dir: &Path, zip: &Path, stamp: &str, stage: &Path) -> Result<(), String> {
    unpack(zip, stage)?;
    let new = stage.join(WTF);
    if !new.is_dir() {
        return Err("The backup holds no WTF folder.".to_owned());
    }
    let live = flavor_dir.join(WTF);
    let old = stage.join("old");
    let had = live.exists();
    if had {
        make(flavor_dir, stamp)?;
        retry(|| fs::rename(&live, &old))
            .map_err(|error| format!("Unable to replace the WTF folder: {error}."))?;
    }
    if let Err(error) = retry(|| fs::rename(&new, &live)) {
        if had && let Err(error) = retry(|| fs::rename(&old, &live)) {
            log::warn!("618wow: unable to put the WTF folder back: {error}");
        }
        return Err(format!("Unable to replace the WTF folder: {error}."));
    }
    Ok(())
}

/// Unpacks the entries of `zip` under `WTF/` into `stage`.
fn unpack(zip: &Path, stage: &Path) -> Result<(), String> {
    let damaged = |error: zip::result::ZipError| format!("The backup is damaged: {error}.");
    let unable = |error: io::Error| format!("Unable to unpack the backup: {error}.");
    let file = File::open(zip).map_err(|error| format!("Unable to open the backup: {error}."))?;
    let mut archive = ZipArchive::new(BufReader::new(file)).map_err(damaged)?;
    fs::create_dir_all(stage).map_err(unable)?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(damaged)?;
        // What would land outside the folder it is unpacked in has no name.
        let Some(path) = entry.enclosed_name() else {
            continue;
        };
        let in_wtf = path
            .components()
            .next()
            .is_some_and(|first| first == Component::Normal(WTF.as_ref()));
        if !in_wtf {
            continue;
        }
        let to = stage.join(&path);
        if entry.is_dir() {
            fs::create_dir_all(&to).map_err(unable)?;
            continue;
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(unable)?;
        }
        let mut out = File::create(&to).map_err(unable)?;
        io::copy(&mut entry, &mut out).map_err(unable)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use super::*;

    fn read(path: PathBuf) -> String {
        fs::read_to_string(path).unwrap()
    }

    /// The text of `name` in the zip `zip`.
    fn in_zip(zip: &Path, name: &str) -> String {
        let mut archive = ZipArchive::new(File::open(zip).unwrap()).unwrap();
        let mut text = String::new();
        archive
            .by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    }

    #[test]
    fn a_backup_is_made_listed_and_put_back() {
        let dir = tempfile::tempdir().unwrap();
        let flavor = dir.path();
        fs::create_dir_all(flavor.join("WTF/Account")).unwrap();
        fs::create_dir_all(flavor.join("WTF/Empty")).unwrap();
        fs::write(flavor.join("WTF/Account/x.lua"), "old").unwrap();

        let made = make(flavor, "20261208-143000").unwrap();
        let first = flavor.join("618wow-backups/WTF-20261208-143000.zip");
        assert_eq!(made.path, first);
        assert!(first.exists());
        assert!(
            !flavor
                .join("618wow-backups/WTF-20261208-143000.zip.part")
                .exists()
        );
        assert_eq!(list(flavor), std::slice::from_ref(&made));
        assert_eq!(made.when(), "2026-12-08 14:30:00");

        fs::write(flavor.join("WTF/Account/x.lua"), "new").unwrap();
        fs::remove_dir(flavor.join("WTF/Empty")).unwrap();
        restore(flavor, &first, "20261208-150000").unwrap();
        assert_eq!(read(flavor.join("WTF/Account/x.lua")), "old");
        assert!(flavor.join("WTF/Empty").is_dir());
        let second = flavor.join("618wow-backups/WTF-20261208-150000.zip");
        assert_eq!(in_zip(&second, "WTF/Account/x.lua"), "new");
        let names: Vec<String> = list(flavor).into_iter().map(|b| b.name).collect();
        assert_eq!(
            names,
            ["WTF-20261208-150000.zip", "WTF-20261208-143000.zip"]
        );
        let staged = fs::read_dir(flavor)
            .unwrap()
            .filter_map(Result::ok)
            .any(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".618wow-restore-")
            });
        assert!(!staged);
    }

    #[test]
    fn a_zip_without_wtf_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let flavor = dir.path();
        fs::create_dir_all(flavor.join("WTF")).unwrap();
        fs::write(flavor.join("WTF/keep"), "kept").unwrap();
        let zip = flavor.join("other.zip");
        let mut writer = ZipWriter::new(File::create(&zip).unwrap());
        writer
            .start_file("Interface/x.lua", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"x").unwrap();
        writer.finish().unwrap();
        assert_eq!(
            restore(flavor, &zip, "20261208-150000"),
            Err("The backup holds no WTF folder.".to_owned())
        );
        assert_eq!(read(flavor.join("WTF/keep")), "kept");
        assert!(list(flavor).is_empty());
        assert_eq!(
            make(&flavor.join("missing"), "x"),
            Err("No WTF folder to back up.".to_owned())
        );
    }

    #[test]
    fn an_oddly_named_backup_is_shown_by_its_name() {
        let backup = Backup {
            name: "WTF-old.zip".to_owned(),
            path: PathBuf::new(),
            size: 0,
        };
        assert_eq!(backup.when(), "WTF-old.zip");
    }
}

//! An addon pack: the folders of some addons in one zip archive, with what
//! the app keeps about each (`618wow-pack.json` beside them): the ids its
//! TOC files do not name, the build it is, whether its updates are
//! ignored, its channel and site. Dropped on another install's window, it
//! installs the addons as they are here, kept as they are here. Blocking,
//! plain Rust: the store runs it off the UI thread.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{BufReader, BufWriter, Read as _},
    path::Path,
};

use serde::{Deserialize, Serialize};
use zip::{CompressionMethod, ZipArchive, ZipWriter, result::ZipError, write::SimpleFileOptions};

use crate::{
    backup,
    wow::{self, Tracked},
};

/// The file of a pack that says what it is, at its root.
const MANIFEST: &str = "618wow-pack.json";
/// What a pack says it is.
const FORMAT: &str = "618wow-pack";
/// The newest version of the pack this app reads.
const VERSION: u32 = 1;

/// The addons of a pack: what is kept about each, by its main folder.
pub(crate) type Pack = BTreeMap<String, Tracked>;

#[derive(Serialize)]
struct Written<'a> {
    format: &'static str,
    version: u32,
    addons: &'a Pack,
}

#[derive(Deserialize)]
struct Read {
    format: String,
    version: u32,
    #[serde(default)]
    addons: Pack,
}

/// Writes the addons of `addons_dir` that `pack` names, every folder of
/// each, into the zip `to`, with what `pack` keeps about them.
pub(crate) fn write(addons_dir: &Path, pack: &Pack, to: &Path) -> Result<(), String> {
    write_zip(addons_dir, pack, to).map_err(|error| {
        drop(fs::remove_file(to));
        format!("Unable to zip the addons: {error}.")
    })
}

fn write_zip(addons_dir: &Path, pack: &Pack, to: &Path) -> Result<(), String> {
    let file = File::create(to).map_err(|error| error.to_string())?;
    let mut writer = ZipWriter::new(BufWriter::new(file));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    writer
        .start_file(MANIFEST, options)
        .map_err(|error| error.to_string())?;
    let manifest = Written {
        format: FORMAT,
        version: VERSION,
        addons: pack,
    };
    serde_json::to_writer_pretty(&mut writer, &manifest).map_err(|error| error.to_string())?;
    let folders: BTreeSet<&str> = pack
        .values()
        .flat_map(|tracked| tracked.folders.iter().map(String::as_str))
        .collect();
    for folder in folders {
        writer
            .add_directory(format!("{folder}/"), options)
            .map_err(|error| error.to_string())?;
        backup::add_folder(&mut writer, &addons_dir.join(folder), folder, options)?;
    }
    writer.finish().map_err(|error| error.to_string())?;
    Ok(())
}

/// The pack the zip archive `zip` is, which holds the addons' folders
/// `folders`; `None` where it is a zip of addons and no pack. The file is
/// anyone's: what it keeps is only taken of addons whose main folder it
/// holds, of their folders the ones it holds, and of their ids the ones
/// an addon list would take. A folder no addon of it names is installed
/// as its TOC files say.
pub(crate) fn read(zip: &Path, folders: &[String]) -> Result<Option<Pack>, String> {
    let file = File::open(zip).map_err(|error| format!("Unable to open the archive: {error}."))?;
    let mut archive = ZipArchive::new(BufReader::new(file))
        .map_err(|error| format!("Not a zip archive: {error}."))?;
    let mut text = String::new();
    match archive.by_name(MANIFEST) {
        Ok(mut manifest) => {
            manifest
                .read_to_string(&mut text)
                .map_err(|error| format!("The archive is damaged: {error}."))?;
        }
        Err(ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(format!("The archive is damaged: {error}.")),
    }
    let read: Read =
        serde_json::from_str(&text).map_err(|error| format!("Not a 618wow pack: {error}."))?;
    if read.format != FORMAT {
        return Err("Not a 618wow pack.".to_owned());
    }
    if read.version > VERSION {
        return Err(format!(
            "The pack is of a newer 618wow (version {}).",
            read.version
        ));
    }
    let holds = |name: &str| folders.iter().any(|folder| folder == name);
    Ok(Some(
        read.addons
            .into_iter()
            .filter(|(id, _)| holds(id))
            .map(|(id, mut tracked)| {
                let rest = tracked
                    .folders
                    .into_iter()
                    .filter(|folder| *folder != id && holds(folder));
                tracked.folders = std::iter::once(id.clone()).chain(rest).collect();
                tracked.sources = wow::safe_sources(tracked.sources);
                (id, tracked)
            })
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;
    use crate::{
        installer,
        source::{Channel, SourceKind},
        wow::{Installed, Sources},
    };

    /// An AddOns folder holding `folders`, each with its TOC file saying
    /// `text`.
    fn addons(dir: &Path, folders: &[&str], text: &str) -> std::path::PathBuf {
        let addons = dir.join("Interface/AddOns");
        for folder in folders {
            fs::create_dir_all(addons.join(folder)).unwrap();
            fs::write(addons.join(folder).join(format!("{folder}.toc")), text).unwrap();
        }
        addons
    }

    #[test]
    fn a_pack_installs_its_addons_kept_as_they_were() {
        let dir = tempfile::tempdir().unwrap();
        let here = addons(
            &dir.path().join("here"),
            &["auxForever", "ElvUI", "ElvUI_Options", "Other"],
            "mine",
        );
        fs::create_dir_all(here.join("auxForever/core")).unwrap();
        fs::write(here.join("auxForever/core/edit.lua"), "-- my change").unwrap();
        let aux = Tracked {
            folders: vec!["auxForever".to_owned()],
            ignored: true,
            ..Tracked::default()
        };
        let elvui = Tracked {
            folders: vec!["ElvUI".to_owned(), "ElvUI_Options".to_owned()],
            installed: Some(Installed {
                source: SourceKind::Tukui,
                version: "v16.02".to_owned(),
                file_id: None,
                file_name: "elvui-16.02.zip".to_owned(),
            }),
            sources: Sources {
                github: Some("tukui-org/ElvUI".to_owned()),
                ..Sources::default()
            },
            channel: Some(Channel::Beta),
            ..Tracked::default()
        };
        let pack = Pack::from([
            ("auxForever".to_owned(), aux.clone()),
            ("ElvUI".to_owned(), elvui.clone()),
        ]);
        let zip = dir.path().join("pack.zip");
        write(&here, &pack, &zip).unwrap();

        let folders = installer::addons_in(&zip).unwrap();
        assert_eq!(folders, ["ElvUI", "ElvUI_Options", "auxForever"]);
        assert_eq!(read(&zip, &folders).unwrap(), Some(pack));

        let there = addons(&dir.path().join("there"), &["auxForever"], "theirs");
        installer::install_file(&there, "zip", &zip).unwrap();
        assert_eq!(
            fs::read_to_string(there.join("auxForever/core/edit.lua")).unwrap(),
            "-- my change"
        );
        assert_eq!(
            fs::read_to_string(there.join("ElvUI_Options/ElvUI_Options.toc")).unwrap(),
            "mine"
        );
        assert!(!there.join("Other").exists());
    }

    #[test]
    fn a_zip_without_its_file_is_no_pack() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("plain.zip");
        let mut writer = ZipWriter::new(File::create(&zip).unwrap());
        writer
            .start_file("Thing/Thing.toc", SimpleFileOptions::default())
            .unwrap();
        writer.finish().unwrap();
        assert_eq!(read(&zip, &["Thing".to_owned()]).unwrap(), None);
    }

    #[test]
    fn a_pack_keeps_only_what_it_holds_and_safe_ids() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("odd.zip");
        let manifest = serde_json::json!({
            "format": FORMAT,
            "version": 1,
            "addons": {
                "Thing": {
                    "folders": ["Thing_Data", "Missing", "../WTF"],
                    "sources": { "github": "../../evil", "wago": "ok1", "curse": 7 },
                },
                "Missing": { "ignored": true },
            },
        });
        let mut writer = ZipWriter::new(File::create(&zip).unwrap());
        let options = SimpleFileOptions::default();
        writer.start_file(MANIFEST, options).unwrap();
        writer.write_all(manifest.to_string().as_bytes()).unwrap();
        writer.start_file("Thing/Thing.toc", options).unwrap();
        writer
            .start_file("Thing_Data/Thing_Data.toc", options)
            .unwrap();
        writer.finish().unwrap();

        let folders = installer::addons_in(&zip).unwrap();
        let pack = read(&zip, &folders).unwrap().unwrap();
        let thing = Tracked {
            folders: vec!["Thing".to_owned(), "Thing_Data".to_owned()],
            sources: Sources {
                wago: Some("ok1".to_owned()),
                curse: Some(7),
                ..Sources::default()
            },
            ..Tracked::default()
        };
        assert_eq!(pack, Pack::from([("Thing".to_owned(), thing)]));
    }

    #[test]
    fn a_pack_of_a_newer_app_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("new.zip");
        let mut writer = ZipWriter::new(File::create(&zip).unwrap());
        writer
            .start_file(MANIFEST, SimpleFileOptions::default())
            .unwrap();
        writer
            .write_all(br#"{"format":"618wow-pack","version":2,"addons":{}}"#)
            .unwrap();
        writer.finish().unwrap();
        assert_eq!(
            read(&zip, &[]).unwrap_err(),
            "The pack is of a newer 618wow (version 2)."
        );
    }
}

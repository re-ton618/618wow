//! The shell, headless: the app's root on an engine without a window,
//! against AddOns folders made in temporary folders. These check what the
//! views show and do; how they look needs a real host. Nothing here talks
//! to a site: under test the app checks for updates only when asked.

use std::{fs, path::Path};

use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::{Headless, MemoryStorage};

const SETTINGS_KEY: &str = "618wow.settings.v1";

/// The app, with `roots` saved as the folders opened before.
fn start(roots: &[&Path]) -> Headless {
    let roots: Vec<String> = roots
        .iter()
        .map(|root| root.display().to_string())
        .collect();
    let settings = serde_json::json!({ "roots": roots });
    let saved = Some((SETTINGS_KEY.to_owned(), settings.to_string()));
    Headless::start(desktop(MemoryStorage::new(saved))).unwrap()
}

/// The app as it runs on a desktop, where there is a mouse to hover and
/// to turn the wheel with, in a window of the default size.
fn desktop(storage: std::sync::Arc<MemoryStorage>) -> EngineConfig {
    let mut config = EngineConfig::new(
        nsh_testing::windowed_root::<crate::App>().url_schemes(crate::URL_SCHEMES),
    );
    config.viewport = Size::new(px(1280.0), px(800.0));
    config.environment.os = nsh_core::platform::Os::Windows;
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    config.storage = Some(storage);
    config
}

/// A `World of Warcraft` folder whose Forever AddOns folder holds an
/// addon of three folders, one of two, and two of one.
fn install() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("World of Warcraft");
    let addons = root.join("_forever_/Interface/AddOns");
    let toc = |folder: &str, text: &str| {
        fs::create_dir_all(addons.join(folder)).unwrap();
        fs::write(addons.join(folder).join(format!("{folder}.toc")), text).unwrap();
    };
    toc(
        "ElvUI",
        "## Title: |cff1784d1ElvUI|r Forever [AllowLoadGameType camelot]\n## Title: ElvUI Classic [AllowLoadGameType vanilla]\n## Version: v16.02\n## Interface: 16001\n## X-Tukui-ProjectID: -2\n## X-Tukui-ProjectFolders: ElvUI, ElvUI_Libraries, ElvUI_Options\n",
    );
    toc(
        "ElvUI_Libraries",
        "## Title: Libraries\n## Version: v16.02\n",
    );
    toc(
        "ElvUI_Options",
        "## Title: Options\n## RequiredDeps: ElvUI\n",
    );
    toc(
        "RatingBuster",
        "## Title: RatingBuster\n## Author: Whitetooth\n## X-Curse-Project-ID: 837687\n## Group: RatingBuster\n",
    );
    toc("StatLogic", "## Title: StatLogic\n## Group: RatingBuster\n");
    toc(
        "AuctionDB",
        "## Title: Auction House DataBase (AHDB)\n## Version: v2.8.2\n## X-WoWI-ID: 25159\n",
    );
    toc("Plain", "## Title: Plain Addon\n## Version: 1.0\n");
    fs::create_dir_all(root.join("_forever_/WTF")).unwrap();
    fs::write(root.join("_forever_/WTF/keep"), "").unwrap();
    (dir, root)
}

/// The update configuration `nsh package` leaves among the app's assets.
struct UpdaterConfig;

impl nsh_engine::Assets for UpdaterConfig {
    fn read(&self, uri: &str) -> Result<Vec<u8>, String> {
        if uri != "asset:/nsh-updater.json" {
            return Err(format!("no {uri}"));
        }
        let config = serde_json::json!({
            "id": crate::APP_ID, "version": "1.0.0", "github": "someone/618wow"
        });
        Ok(config.to_string().into_bytes())
    }
}

/// The app as version 1.0.0 of a package, with `storage`, whose newest
/// release is `newest`; `None`: the release cannot be reached. A test
/// binary is no installed app: it cannot install the update over itself.
fn start_packaged(storage: std::sync::Arc<MemoryStorage>, newest: Option<&str>) -> Headless {
    let mut platforms = serde_json::Map::new();
    platforms.insert(
        nsh_updater::platform(),
        serde_json::json!({ "url": "618wow.zip", "sha256": "00" }),
    );
    let routes = newest.map(|version| {
        let manifest = serde_json::json!({
            "id": crate::APP_ID,
            "version": version,
            "notes": "## Changes\n- **Faster** checks",
            "platforms": platforms,
        });
        let mut response = nsh_testing::StubResponse::default();
        response.status = 200;
        response.body = manifest.to_string().into_bytes();
        let url = "https://github.com/someone/618wow/releases/latest/download/latest.json";
        (url.to_owned(), response)
    });
    let mut config = desktop(storage);
    config.assets = Some(std::sync::Arc::new(UpdaterConfig));
    config.network = Some(std::sync::Arc::new(nsh_testing::StubNetwork::new(routes)));
    Headless::start(config).unwrap()
}

/// Whether a view `selector` names is on screen.
fn on_screen(app: &Headless, selector: &str) -> bool {
    app.screen().matches(selector).unwrap()
}

#[test]
fn the_entry_form_shows_while_no_install_is_found_and_opens_one_by_its_path() {
    let (_dir, root) = install();
    let elsewhere = tempfile::tempdir().unwrap();
    let mut app = start(&[]);
    app.wait_for("id:welcome").unwrap();
    assert!(app.shows("618WOW"));
    assert!(app.shows("Choose a folder…"));

    // A folder without an install says so in the form.
    app.type_text("id:open-path", &elsewhere.path().display().to_string())
        .unwrap();
    app.press("id:open-typed").unwrap();
    app.wait_for("text:/^No World of Warcraft install in /")
        .unwrap();

    // The install's AddOns folder opens the install it is in.
    app.clear("id:open-path").unwrap();
    let addons = root.join("_forever_/Interface/AddOns");
    app.type_text("id:open-path", &addons.display().to_string())
        .unwrap();
    app.press("id:open-typed").unwrap();
    app.wait_for("label:ElvUI Forever").unwrap();
    assert!(app.shows("Forever"));
    app.wait_for_gone("id:welcome", nsh_testing::WAIT).unwrap();
}

#[test]
fn the_list_shows_the_addons_grouped_and_the_search_filters_it() {
    let (_dir, root) = install();
    let mut app = start(&[&root]);
    app.wait_for("label:ElvUI Forever").unwrap();
    for name in [
        "RatingBuster",
        "Auction House DataBase (AHDB)",
        "Plain Addon",
    ] {
        assert!(
            on_screen(&app, &format!("label:{name}")),
            "{name} is listed"
        );
    }
    // The folders of one addon are no addons of their own.
    for folder in ["ElvUI_Libraries", "ElvUI_Options", "StatLogic", "Libraries"] {
        assert!(
            !on_screen(&app, &format!("label:{folder}")),
            "{folder} is not listed"
        );
    }
    app.wait_for("id:tab-installed >> text:4").unwrap();
    assert!(app.shows("v16.02"));
    // Nothing is checked by itself under test: nothing to update yet.
    assert!(!app.screen().enabled("id:update-all").unwrap());

    app.type_text("id:search", "rating").unwrap();
    app.wait_for_gone("label:ElvUI Forever", nsh_testing::WAIT)
        .unwrap();
    assert!(on_screen(&app, "label:RatingBuster"));
    app.wait_for("id:tab-installed >> text:1").unwrap();

    // A folder's name finds its addon too.
    app.clear("id:search").unwrap();
    app.type_text("id:search", "elvui_options").unwrap();
    app.wait_for("label:ElvUI Forever").unwrap();
    app.wait_for_gone("label:RatingBuster", nsh_testing::WAIT)
        .unwrap();

    app.clear("id:search").unwrap();
    app.type_text("id:search", "nothing like it").unwrap();
    app.wait_for("Nothing matches.").unwrap();
}

#[test]
fn a_press_on_a_row_shows_the_addon_in_the_detail_region() {
    let (_dir, root) = install();
    let mut app = start(&[&root]);
    app.wait_for("label:RatingBuster").unwrap();
    assert!(app.shows("Select an addon."));
    app.press("label:RatingBuster").unwrap();
    app.wait_for("id:detail >> text:Whitetooth").unwrap();
    assert!(on_screen(&app, "id:detail >> text:RatingBuster"));
    // Its two folders.
    assert!(on_screen(&app, "id:detail >> text:2"));
    assert!(on_screen(&app, "id:remove"));
}

#[test]
fn removing_asks_again_then_deletes_the_addons_folders() {
    let (_dir, root) = install();
    let addons = root.join("_forever_/Interface/AddOns");
    let mut app = start(&[&root]);
    app.wait_for("label:RatingBuster").unwrap();
    app.press("label:RatingBuster").unwrap();

    // The question shows in place; cancelling keeps the folders.
    app.press("id:remove").unwrap();
    app.wait_for("id:remove-confirm").unwrap();
    assert!(app.shows("Remove RatingBuster"));
    app.press("id:remove-cancel").unwrap();
    app.wait_for_gone("id:remove-confirm", nsh_testing::WAIT)
        .unwrap();
    assert!(addons.join("RatingBuster").exists());
    assert!(addons.join("StatLogic").exists());

    app.press("id:remove").unwrap();
    app.wait_for("id:remove-confirm").unwrap();
    app.press("id:remove-confirm").unwrap();
    app.wait_for("Removed RatingBuster.").unwrap();
    app.wait_for_gone("label:RatingBuster", nsh_testing::WAIT)
        .unwrap();
    assert!(!addons.join("RatingBuster").exists());
    assert!(!addons.join("StatLogic").exists());
    assert!(addons.join("ElvUI").exists());
    assert!(root.join("_forever_/WTF/keep").exists());
    app.wait_for("Select an addon.").unwrap();
}

#[test]
fn a_link_to_no_known_site_says_so_in_the_add_panel() {
    let (_dir, root) = install();
    let mut app = start(&[&root]);
    app.wait_for("label:ElvUI Forever").unwrap();
    app.press("id:add-button").unwrap();
    app.wait_for("id:install-link").unwrap();
    app.type_text("id:install-link", "not a link").unwrap();
    app.press("id:install-go").unwrap();
    app.wait_for("Not a CurseForge, WoWInterface, GitHub or Wago addon link.")
        .unwrap();
}

#[test]
fn an_ignored_addon_says_so_and_stays_ignored() {
    let (_dir, root) = install();
    let settings = serde_json::json!({ "roots": [root.display().to_string()] });
    let storage = MemoryStorage::new(Some((SETTINGS_KEY.to_owned(), settings.to_string())));
    let mut app = Headless::start(desktop(storage.clone())).unwrap();
    app.wait_for("label:Plain Addon").unwrap();
    app.right_click("label:Plain Addon").unwrap();
    app.press("Ignore updates").unwrap();
    app.wait_for("label:Plain Addon >> text:Ignored").unwrap();
    drop(app);

    let mut app = Headless::start(desktop(storage)).unwrap();
    app.wait_for("label:Plain Addon >> text:Ignored").unwrap();
    assert!(!on_screen(&app, "label:RatingBuster >> text:Ignored"));
}

#[test]
fn the_settings_are_backed_up_and_restored_from_the_backups_panel() {
    let (_dir, root) = install();
    let flavor = root.join("_forever_");
    let mut app = start(&[&root]);
    app.wait_for("label:ElvUI Forever").unwrap();
    app.press("id:export-menu").unwrap();
    app.press("Settings backups…").unwrap();
    app.wait_for("No backups yet.").unwrap();
    app.press("id:backup-now").unwrap();
    app.wait_for("text:/^Settings backed up: WTF-/").unwrap();
    let zips: Vec<String> = fs::read_dir(flavor.join("618wow-backups"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(zips.len(), 1, "{zips:?}");

    fs::write(flavor.join("WTF/keep"), "changed").unwrap();
    app.wait_for(&format!("id:restore-{}", zips[0])).unwrap();
    app.press(&format!("id:restore-{}", zips[0])).unwrap();
    app.press("id:restore-confirm").unwrap();
    app.wait_for("text:/^Settings restored from /").unwrap();
    assert_eq!(fs::read_to_string(flavor.join("WTF/keep")).unwrap(), "");
}

#[test]
fn an_addon_with_no_toc_for_the_flavor_is_tagged() {
    let (_dir, root) = install();
    let mut app = start(&[&root]);
    app.wait_for("label:Plain Addon >> text:NO TOC").unwrap();
    assert!(!on_screen(&app, "label:ElvUI Forever >> text:NO TOC"));
}

#[test]
fn a_pasted_list_installs_what_is_missing_and_says_how_it_went() {
    let (_dir, root) = install();
    let mut app = start(&[&root]);
    app.wait_for("label:RatingBuster").unwrap();
    let list = serde_json::json!({
        "format": "618wow-addons",
        "version": 1,
        "flavor": "forever",
        "addons": [
            { "name": "RatingBuster", "folder": "RatingBuster", "curse": 837687 },
            { "name": "Nowhere", "folder": "Nowhere" },
            { "name": "Questie", "folder": "Questie", "curse": 334372 }
        ]
    });
    app.set_clipboard(Some(list.to_string()));
    app.press("id:add-button").unwrap();
    app.press("id:import-clipboard").unwrap();
    app.wait_for(
        "id:said >> text:1 already installed. 1 without a known site. 1 failed: Questie: Needs a CurseForge API key (Settings).",
    )
    .unwrap();
}

#[test]
fn a_picked_file_that_is_no_list_says_so() {
    let (dir, root) = install();
    let file = dir.path().join("list.json");
    fs::write(&file, "{}").unwrap();
    let mut app = start(&[&root]);
    app.wait_for("label:RatingBuster").unwrap();
    app.on_pick_paths(vec![file]).unwrap();
    app.press("id:add-button").unwrap();
    app.press("id:import-file").unwrap();
    app.wait_for("id:said >> text:/^Not an addon list: /")
        .unwrap();
}

#[test]
fn a_site_s_install_button_installs_in_the_install_shown() {
    let (_dir, root) = install();
    let mut app = start(&[&root]);
    app.wait_for("label:RatingBuster").unwrap();
    app.open_with_url("curseforge://install?addonId=1&fileId=2")
        .unwrap();
    app.wait_for("id:said >> text:Needs a CurseForge API key (Settings).")
        .unwrap();
}

#[test]
fn an_addon_on_several_sites_offers_a_choice_of_site() {
    let (_dir, root) = install();
    let twin = root.join("_forever_/Interface/AddOns/Twin");
    fs::create_dir_all(&twin).unwrap();
    fs::write(
        twin.join("Twin.toc"),
        "## Title: Twin\n## X-WoWI-ID: 1\n## X-Website: https://github.com/a/b\n",
    )
    .unwrap();
    let mut app = start(&[&root]);
    app.wait_for("label:Twin").unwrap();
    app.press("label:Twin").unwrap();
    app.wait_for("id:detail >> text:Default (WoWInterface)")
        .unwrap();

    app.press("label:Auction House DataBase (AHDB)").unwrap();
    app.wait_for("id:detail >> text:v2.8.2").unwrap();
    assert!(on_screen(&app, "id:detail >> text:WoWInterface"));
    assert!(!on_screen(&app, "id:detail >> text:/^Default \\(/"));
}

#[test]
fn removing_an_addon_another_needs_says_which() {
    let (_dir, root) = install();
    let needy = root.join("_forever_/Interface/AddOns/Needy");
    fs::create_dir_all(&needy).unwrap();
    fs::write(
        needy.join("Needy.toc"),
        "## Title: Needy\n## Dependencies: Plain\n",
    )
    .unwrap();
    let mut app = start(&[&root]);
    app.wait_for("label:Plain Addon").unwrap();
    app.press("label:Plain Addon").unwrap();
    app.press("id:remove").unwrap();
    app.wait_for("id:remove-needed >> text:Needed by Needy.")
        .unwrap();

    app.press("label:RatingBuster").unwrap();
    app.press("id:remove").unwrap();
    app.wait_for("id:remove-confirm").unwrap();
    assert!(!on_screen(&app, "id:remove-needed"));
}

#[test]
fn a_column_title_sorts_the_list_and_the_sort_is_kept() {
    let (_dir, root) = install();
    let settings = serde_json::json!({ "roots": [root.display().to_string()] });
    let storage = MemoryStorage::new(Some((SETTINGS_KEY.to_owned(), settings.to_string())));
    let mut app = Headless::start(desktop(storage.clone())).unwrap();
    app.wait_for("label:RatingBuster").unwrap();
    assert!(on_screen(&app, "id:sort-name >> text:▴"));
    app.press("id:sort-latest").unwrap();
    app.wait_for("id:sort-latest >> text:▴").unwrap();
    assert!(!on_screen(&app, "id:sort-name >> text:▴"));
    drop(app);

    let mut app = Headless::start(desktop(storage)).unwrap();
    app.wait_for("label:RatingBuster").unwrap();
    app.wait_for("id:sort-latest >> text:▴").unwrap();
}

#[test]
fn the_checked_addons_alone_are_saved_as_a_list() {
    let (dir, root) = install();
    let file = dir.path().join("some.json");
    let mut app = start(&[&root]);
    app.wait_for("label:RatingBuster").unwrap();
    app.on_pick_save_path(Some(file.clone())).unwrap();
    app.press("id:export-menu").unwrap();
    app.press("Choose addons…").unwrap();
    app.wait_for("id:export-RatingBuster").unwrap();
    assert!(!app.screen().enabled("id:export-save").unwrap());

    app.press("id:export-RatingBuster").unwrap();
    // A filter hides rows; what it hides stays checked.
    app.type_text("id:export-filter", "auction").unwrap();
    app.wait_for_gone("id:export-RatingBuster", nsh_testing::WAIT)
        .unwrap();
    app.press("id:export-AuctionDB").unwrap();
    app.wait_for("id:export >> text:2 of 4 checked").unwrap();
    app.press("id:export-save").unwrap();
    app.wait_for("id:said >> text:2 addons saved.").unwrap();

    let listed = crate::wow::read_list(&fs::read_to_string(&file).unwrap()).unwrap();
    let folders: Vec<&str> = listed.iter().map(|addon| addon.folder.as_str()).collect();
    assert_eq!(folders, ["AuctionDB", "RatingBuster"]);
}

#[test]
fn a_row_s_menu_copies_that_addon_alone_as_a_list() {
    let (_dir, root) = install();
    let mut app = start(&[&root]);
    app.wait_for("label:Plain Addon").unwrap();
    app.right_click("label:Plain Addon").unwrap();
    app.press("Copy as list").unwrap();
    app.wait_for("id:said >> text:1 addon copied.").unwrap();
    let copied = app.screen().clipboard().unwrap().to_owned();
    let listed = crate::wow::read_list(&copied).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].folder, "Plain");
}

/// A zip archive `name` in `dir` holding `files` (`(name, text)`), and its
/// `file:` URL, as a file manager hands it over.
fn zip_file(dir: &Path, name: &str, files: &[(&str, &str)]) -> String {
    use std::io::Write;
    let path = dir.join(name);
    let mut writer = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    for (name, text) in files {
        writer
            .start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(text.as_bytes()).unwrap();
    }
    writer.finish().unwrap();
    nsh_core::platform::clipboard::file_url(&path.display().to_string())
}

#[test]
fn dropped_zips_are_offered_all_checked_and_the_checked_ones_installed() {
    let (dir, root) = install();
    let addons = root.join("_forever_/Interface/AddOns");
    let questie = zip_file(
        dir.path(),
        "Questie-11.0.zip",
        &[(
            "Questie/Questie.toc",
            "## Title: Questie\n## Version: 11.0\n",
        )],
    );
    let details = zip_file(
        dir.path(),
        "Details.zip",
        &[("Details/Details.toc", "## Title: Details\n")],
    );
    let plain = zip_file(
        dir.path(),
        "Plain-2.0.zip",
        &[(
            "Plain-2.0/Plain/Plain.toc",
            "## Title: Plain Addon\n## Version: 2.0\n",
        )],
    );
    let notes = dir.path().join("notes.txt");
    fs::write(&notes, "not a zip").unwrap();
    let notes = nsh_core::platform::clipboard::file_url(&notes.display().to_string());

    let mut app = start(&[&root]);
    app.wait_for("label:RatingBuster").unwrap();
    app.drop_files("id:everything-bar", vec![questie, details, plain, notes])
        .unwrap();
    app.wait_for("id:dropped >> text:3 of 3 checked").unwrap();
    app.wait_for("id:dropped >> text:/^Not a zip archive: /")
        .unwrap();
    app.press("label:Details.zip").unwrap();
    app.wait_for("id:dropped >> text:2 of 3 checked").unwrap();
    app.press("id:dropped-install").unwrap();
    app.wait_for("id:said >> text:Installed 2 addons.").unwrap();
    app.wait_for("label:Questie").unwrap();
    assert!(!on_screen(&app, "id:dropped"));
    assert!(!addons.join("Details").exists());
    assert!(
        fs::read_to_string(addons.join("Plain/Plain.toc"))
            .unwrap()
            .contains("2.0")
    );
}

#[test]
fn settings_says_inline_what_the_update_check_found() {
    let said = |mut app: Headless, said: &str| {
        app.wait_for("id:settings-button").unwrap();
        app.press("id:settings-button").unwrap();
        app.wait_for(&format!("id:version-row >> text:{said}"))
            .unwrap();
        // Asked for, it says so in the same place: no alert.
        app.press("id:app-update").unwrap();
        app.settle();
        app.wait_for(&format!("id:version-row >> text:{said}"))
            .unwrap();
        assert!(app.pending_dialog().is_none());
        assert!(!on_screen(&app, "id:update-prompt"));
        assert!(on_screen(&app, "id:app-update"));
    };
    said(
        start_packaged(MemoryStorage::new(None), Some("1.0.0")),
        "Up to date",
    );
    said(
        start_packaged(MemoryStorage::new(None), None),
        "Couldn't check for updates",
    );
    said(start(&[]), "Development build");
}

#[test]
fn a_newer_version_is_offered_over_the_app_and_in_settings() {
    let mut app = start_packaged(MemoryStorage::new(None), Some("1.1.0"));
    app.wait_for("id:update-prompt >> text:618wow 1.1.0 is available")
        .unwrap();
    assert!(on_screen(&app, "id:update-prompt >> text:Faster checks"));

    // Closed, it answers nothing: Settings offers the version in place of
    // the check, and opens the prompt again.
    app.press("id:prompt-close").unwrap();
    app.wait_for_gone("id:update-prompt", nsh_testing::WAIT)
        .unwrap();
    app.press("id:settings-button").unwrap();
    app.wait_for("id:version-row >> text:1.1.0 available")
        .unwrap();
    assert!(on_screen(&app, "id:app-update-page"));
    assert!(!on_screen(&app, "id:app-update"));
    app.press("id:app-update-notes").unwrap();
    app.wait_for("id:update-prompt").unwrap();
}

#[test]
fn an_ignored_version_is_offered_again_only_when_asked_for_or_newer() {
    let storage = MemoryStorage::new(None);
    let mut app = start_packaged(storage.clone(), Some("1.1.0"));
    app.wait_for("id:prompt-ignore").unwrap();
    app.press("id:prompt-ignore").unwrap();
    app.wait_for_gone("id:update-prompt", nsh_testing::WAIT)
        .unwrap();
    drop(app);

    let mut app = start_packaged(storage.clone(), Some("1.1.0"));
    app.wait_for("id:settings-button").unwrap();
    app.press("id:settings-button").unwrap();
    // The check at launch is over once another can be asked for.
    app.wait_until("the check at launch is over", nsh_testing::WAIT, |app| {
        app.enabled("id:app-update").unwrap_or(false)
    })
    .unwrap();
    assert!(!on_screen(&app, "id:update-prompt"));
    app.press("id:app-update").unwrap();
    app.wait_for("id:update-prompt").unwrap();
    drop(app);

    let mut app = start_packaged(storage, Some("1.2.0"));
    app.wait_for("id:update-prompt >> text:618wow 1.2.0 is available")
        .unwrap();
}

#[test]
fn files_dropped_with_no_install_open_say_to_open_one() {
    let dir = tempfile::tempdir().unwrap();
    let zip = zip_file(dir.path(), "Thing.zip", &[("Thing/Thing.toc", "")]);
    let mut app = start(&[]);
    app.wait_for("id:welcome").unwrap();
    app.drop_files("id:everything-bar", vec![zip]).unwrap();
    app.wait_for("Open your World of Warcraft folder to install the addons.")
        .unwrap();
}

#[test]
fn checked_addons_saved_as_a_zip_install_elsewhere_as_they_were_kept() {
    let (dir, root) = install();
    let edited = root.join("_forever_/Interface/AddOns/Plain/edit.lua");
    fs::write(&edited, "-- mine").unwrap();
    let file = dir.path().join("pack.zip");
    let mut app = start(&[&root]);
    app.wait_for("label:Plain Addon").unwrap();
    app.right_click("label:Plain Addon").unwrap();
    app.press("Ignore updates").unwrap();
    app.wait_for("label:Plain Addon >> text:Ignored").unwrap();
    app.on_pick_save_path(Some(file.clone())).unwrap();
    app.press("id:export-menu").unwrap();
    app.press("Choose addons…").unwrap();
    app.wait_for("id:export-Plain").unwrap();
    assert!(!app.screen().enabled("id:export-zip").unwrap());
    app.press("id:export-Plain").unwrap();
    app.press("id:export-RatingBuster").unwrap();
    app.press("id:export-zip").unwrap();
    app.wait_for("id:said >> text:2 addons zipped.").unwrap();
    drop(app);

    // Another install, with nothing kept about its addons.
    let (_other, there) = install();
    let mut app = start(&[&there]);
    app.wait_for("label:Plain Addon").unwrap();
    assert!(!on_screen(&app, "label:Plain Addon >> text:Ignored"));
    let url = nsh_core::platform::clipboard::file_url(&file.display().to_string());
    app.drop_files("id:everything-bar", vec![url]).unwrap();
    app.wait_for("id:dropped-install").unwrap();
    app.press("id:dropped-install").unwrap();
    app.wait_for("id:said >> text:Installed 2 addons.").unwrap();
    app.wait_for("label:Plain Addon >> text:Ignored").unwrap();
    assert!(!on_screen(&app, "label:RatingBuster >> text:Ignored"));
    let addons = there.join("_forever_/Interface/AddOns");
    assert_eq!(
        fs::read_to_string(addons.join("Plain/edit.lua")).unwrap(),
        "-- mine"
    );
    assert!(addons.join("StatLogic/StatLogic.toc").exists());
}

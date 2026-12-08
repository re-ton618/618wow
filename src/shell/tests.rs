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
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<crate::App>());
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

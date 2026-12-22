//! What the app remembers between runs, through NSH's platform storage
//! service (a file in the app's data directory on the desktops). The
//! command line, which runs no engine, reads and writes that file itself
//! ([`open_direct`]).

use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::{cell::RefCell, path::Path, sync::Arc};

use nsh_core::storage::Storage;
#[cfg(not(target_arch = "wasm32"))]
use nsh_core::storage::{StorageBackend, StorageChange};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    source::{Channel, SourceKind},
    store::Sort,
    wow::Tracked,
};

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    /// The storage file the command line reads and writes on this thread,
    /// while it is open.
    static DIRECT: RefCell<Option<Arc<nsh_engine::FileStorage>>> = const { RefCell::new(None) };
}

const SETTINGS_KEY: &str = "618wow.settings.v1";
/// What the app installed, by install (`Install::key`), then by addon.
const TRACKED_KEY: &str = "618wow.tracked.v1";

/// What the app installed in each install, by the addon's main folder.
type TrackedByInstall = BTreeMap<String, BTreeMap<String, Tracked>>;

/// The user's preferences and where they left off. A field added later
/// takes its default, so earlier saves keep loading.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct StoredSettings {
    /// The chosen theme's id (its file name in `themes/`).
    pub theme: Option<String>,
    /// The `World of Warcraft` folders the user opened, besides the ones
    /// found where the game usually is.
    pub roots: Vec<String>,
    /// The install open when the app was last used (`Install::key`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<String>,
    /// The user's keys to the sites, kept in the clear as everything here.
    pub curseforge_key: String,
    pub github_token: String,
    pub wago_key: String,
    /// The sites the user turned off.
    pub sites_off: Vec<SourceKind>,
    /// The channel of the addons that name none of their own.
    pub channel: Channel,
    /// How the addon lists are sorted.
    pub sort: Sort,
    /// The newer 618wow the user ignored: not offered by itself again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignored_update: Option<String>,
}

/// Reads and writes the file NSH keeps the app's storage in
/// (`dir/storage.json`, and since NSH 0.10 the `storage.log` of the changes
/// since it was last written) directly, on this thread: the command line has
/// no engine to ask.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn open_direct(dir: &Path) {
    let storage = nsh_engine::FileStorage::open(dir);
    DIRECT.with_borrow_mut(|direct| *direct = Some(storage));
}

/// Ends [`open_direct`], waiting for what was changed to be written.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn close_direct() {
    // The last reference's drop joins its writer.
    drop(DIRECT.with_borrow_mut(Option::take));
}

/// The file [`open_direct`] opened, while it is open.
#[cfg(not(target_arch = "wasm32"))]
fn direct() -> Option<Arc<nsh_engine::FileStorage>> {
    DIRECT.with_borrow(Option::clone)
}

/// What is kept under `key`.
fn get(key: &str) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(storage) = direct() {
        return match storage.load() {
            Ok(mut entries) => entries.remove(key),
            Err(error) => {
                log::warn!("618wow: unable to read the storage: {error}");
                None
            }
        };
    }
    Storage::get_item(key)
}

/// Keeps `contents` under `key`.
fn set(key: &str, contents: String) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(storage) = direct() {
        return storage.write(StorageChange::Set(key.to_owned(), contents));
    }
    Storage::set_item(key, contents).map_err(|error| error.to_string())
}

/// What is saved under `key`; nothing or something malformed is the
/// default.
fn load<T: DeserializeOwned + Default>(key: &str) -> T {
    let Some(contents) = get(key) else {
        return T::default();
    };
    serde_json::from_str(&contents).unwrap_or_else(|error| {
        log::warn!("618wow: ignoring malformed {key}: {error}");
        T::default()
    })
}

/// Changes what is saved under `key` with `change` and keeps it. A failure
/// to save is logged: the app carries on with what it has in memory.
fn update<T: Serialize + DeserializeOwned + Default>(key: &str, change: impl FnOnce(&mut T)) {
    let mut value = load(key);
    change(&mut value);
    let saved = serde_json::to_string(&value)
        .map_err(|error| error.to_string())
        .and_then(|contents| set(key, contents));
    if let Err(error) = saved {
        log::warn!("618wow: unable to save {key}: {error}");
    }
}

/// Load the saved preferences; missing or malformed ones are the defaults.
pub(crate) fn load_settings() -> StoredSettings {
    load(SETTINGS_KEY)
}

/// Changes the saved preferences with `change` and keeps them.
pub(crate) fn update_settings(change: impl FnOnce(&mut StoredSettings)) {
    update(SETTINGS_KEY, change);
}

/// What the app installed in `install` (its key), by addon.
pub(crate) fn load_tracked(install: &str) -> BTreeMap<String, Tracked> {
    load::<TrackedByInstall>(TRACKED_KEY)
        .remove(install)
        .unwrap_or_default()
}

/// Changes what the app installed in `install` with `change` and keeps it.
pub(crate) fn update_tracked(install: &str, change: impl FnOnce(&mut BTreeMap<String, Tracked>)) {
    update::<TrackedByInstall>(TRACKED_KEY, |all| {
        let tracked = all.entry(install.to_owned()).or_default();
        change(tracked);
        if tracked.is_empty() {
            all.remove(install);
        }
    });
}

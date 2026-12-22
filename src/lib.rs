//! 618wow: a World of Warcraft addon manager in the 618 style. One Rust
//! UI, which `nsh run`, `nsh package` and `cargo run` mount: `nsh.json`'s
//! `"root"` names [`App`].
//!
//! `wow`, `source`, `installer` and `ops` are plain Rust that knows
//! nothing of NSH; `store` (the window) and `cli` (the command line) are
//! the callers of `ops`, `source` and `installer`, and the views (`shell`,
//! `ui`, `theme`) only read and call the store.

pub mod app;
mod app_update;
mod assets;
mod backup;
#[cfg(not(target_arch = "wasm32"))]
mod cli;
mod installer;
mod ops;
mod pack;
mod shell;
mod source;
mod storage;
mod store;
mod theme;
mod ui;
mod wow;

use nsh_core::{desktop::WindowPosition, prelude::*};

/// The window's size the first time it opens; later it opens as it was
/// left.
const DEFAULT_SIZE: (f32, f32) = (1280.0, 800.0);

/// The app's id on the platforms that name apps by one (`nsh.json`'s too),
/// and the name of its data directory.
pub(crate) const APP_ID: &str = "com.wow618.app";

/// The schemes of the sites' Install buttons' links, which open the app
/// (`nsh.json`'s `schemes` too).
pub(crate) const URL_SCHEMES: [&str; 2] = ["curseforge", "wago-app"];

/// Whether `text` is a link of one of [`URL_SCHEMES`].
pub(crate) fn is_app_link(text: &str) -> bool {
    text.split_once(':').is_some_and(|(scheme, _)| {
        URL_SCHEMES
            .iter()
            .any(|known| scheme.eq_ignore_ascii_case(known))
    })
}

/// Runs the subcommand the command line names, if it names one, and says
/// its exit code. `None`: open the window.
#[cfg(not(target_arch = "wasm32"))]
pub fn cli() -> Option<std::process::ExitCode> {
    subcommand().map(std::process::ExitCode::from)
}

/// [`cli`]'s exit code, as a number.
#[cfg(not(target_arch = "wasm32"))]
fn subcommand() -> Option<u8> {
    if cfg!(test) {
        // A test binary's arguments are its filters.
        return None;
    }
    cli::run(std::env::args().skip(1).collect())
}

#[native_module("618wow/native")]
fn native(registry: &mut Registry) {
    // The one code of the crate NSH's own runners call before the window:
    // a subcommand runs and exits here.
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(code) = subcommand() {
        std::process::exit(i32::from(code));
    }
    registry.register::<App>().assets(assets!());
}

/// The app's root: the main window, which shows the shell.
#[component]
pub fn App() -> impl IntoElement {
    nsh_core::element::desktop::window()
        .id("main")
        .title(shell::TITLE)
        .default_size(size(px(DEFAULT_SIZE.0), px(DEFAULT_SIZE.1)))
        .default_position(WindowPosition::Center)
        .restore_bounds(true)
        .attributes(shell::window_attributes())
        .content(shell::shell)
}

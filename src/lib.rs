//! 618wow: a World of Warcraft addon manager in the 618 style. One Rust
//! UI, which `nsh run`, `nsh package` and `cargo run` mount: `nsh.json`'s
//! `"root"` names [`App`].
//!
//! `wow`, `source` and `installer` are plain Rust that knows nothing of
//! NSH; `store` is the one caller of `source` and `installer`, and the
//! views (`shell`, `ui`, `theme`) only read and call the store.

pub mod app;
mod assets;
mod installer;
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

#[native_module("618wow/native")]
fn native(registry: &mut Registry) {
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

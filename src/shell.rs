//! The app's window: the Everything Bar over the addons of the install
//! shown and the detail of the one selected, or over the entry form while
//! no install is found.
//!
//! ```text
//! ┌────────┬───────────┬────────┬─────┬────┬──────────────────┬───┬───┬───┐
//! │ 618WOW │ Forever ▾ │ Export │ Add │    │ ⌕ Search addons  │ ↻ │ ⚙ │ × │  40, SURFACE
//! └────────┴───────────┴────────┴─────┴────┴──────────────────┴───┴───┴───┘
//!   8
//! ┌───────────┬─────────┬──────────────┬────────────┐  ┌──────────────────┐
//! │ Installed │ Updates │              │ Update all │  │ ElvUI Forever    │  32, SURFACE
//! ├───────────┴─────────┴──────────────┴────────────┤  ├──────────────────┤
//! │ NAME          INSTALLED   LATEST   SOURCE        │8 │ Version  v16.02  │
//! │ the addons                                       │  │ …                │
//! └──────────────────────────────────────────────────┘  └──────────────────┘
//! ```

mod addons;
mod backups;
mod detail;
mod dropped;
mod everything_bar;
mod export;
mod install;
mod parts;
mod settings;
#[cfg(test)]
mod tests;
mod update;
mod welcome;
mod window_frame;

use nsh_core::{
    desktop::{WindowAttributes, WindowFrameStyle},
    element::desktop::{current_window, on_reopen},
    prelude::*,
};

use crate::{
    store::{Store, Tab},
    theme, ui,
    wow::Install,
};

/// What the window is called.
pub(crate) const TITLE: &str = "618wow";
/// The least the window gets: the list, and the detail region beside it.
const MIN_WINDOW_SIZE: (f32, f32) = (840.0, 520.0);
/// The default text of the app.
const TEXT_SIZE: Points = px(11.0);

/// The window's attributes: frameless on every target, the Everything Bar
/// being its title bar.
pub(crate) fn window_attributes() -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.frame = Some(WindowFrameStyle::None);
    attributes.min_size = Some(Some(size(px(MIN_WINDOW_SIZE.0), px(MIN_WINDOW_SIZE.1))));
    attributes
}

/// The app's root view.
pub(crate) fn shell() -> impl IntoElement {
    // Before any scroll view is drawn.
    ui::use_app_scrollbars();
    // Before anything that renders: making it draws the app in its saved
    // theme. Every view is handed it.
    let store = Store::new();
    // A site's Install button (the launch's link included), and a later
    // launch: the window comes forward.
    spawn(async move {
        loop {
            store.install_url(next_url_scheme_open().await);
        }
    });
    let main = current_window();
    on_reopen(move || main.focus());
    store.app_update.start();
    let search = element_ref();
    // While files are dragged over the window: it is framed in the accent.
    let dragging = signal(false);

    on_key("f5", move |_| store.refresh());
    on_key("mod+1", move |_| store.show(Tab::Installed));
    on_key("mod+2", move |_| store.show(Tab::Updates));
    on_key("mod+f", move |_| search.focus());
    on_key("mod+k", move |_| search.focus());

    // Each install gets a workspace of its own: opening another starts its
    // lists at their tops.
    let open = computed(move || {
        store
            .install
            .with(|install| install.as_ref().map(Install::key))
    });
    let body = dynamic(move || {
        if !store.ready.get() {
            return view().flex_1().into_element();
        }
        match open.get() {
            Some(_) => workspace(store).into_element(),
            None => welcome::form(store).into_element(),
        }
    });

    view()
        .flex_1()
        .flex_col()
        .p(ui::REGION_GAP)
        .gap(ui::REGION_GAP)
        .bg(theme::BACKGROUND)
        .text_color(theme::TEXT)
        .font_family("IBM Plex Mono")
        .text_size(TEXT_SIZE)
        .style_when(dragging, |style| {
            style
                .outline(ui::EDGE)
                .outline_color(theme::ACCENT)
                .outline_offset(-ui::EDGE)
        })
        .on_file_drag_enter(move || dragging.set(true))
        .on_file_drag_leave(move || dragging.set(false))
        .on_file_drop(move |event: &FileDropEvent| {
            dragging.set(false);
            store.drop_files(&event.uris);
        })
        .child(everything_bar::bar(store, search))
        .child(body)
        .children(window_frame::resize_edges())
        .child(update::prompt(store.app_update))
}

/// The two regions of an install: its addons, and the one selected.
fn workspace(store: Store) -> View {
    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_row()
        .gap(ui::REGION_GAP)
        .child(addons::region(store))
        .child(detail::region(store))
}

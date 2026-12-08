//! The Add panel, which the Everything Bar's Add cell opens: a link to an
//! addon's page, and the cell that installs what it leads to.

use nsh_core::prelude::*;

use crate::{
    store::Store,
    theme,
    ui::{self, Tone, Voice},
};

const PANEL_WIDTH: Points = px(400.0);
/// The `Install` cell.
const ACTION_WIDTH: Points = px(60.0);

/// The Add panel, below the right end of `anchor`.
pub(super) fn panel(
    store: Store,
    anchor: &ElementRef,
    on_close: impl Fn() + Clone + 'static,
) -> Overlay {
    let blank = move || store.link.with(|link| link.trim().is_empty());
    let by_link = view()
        .h(ui::ROW_HEIGHT)
        .w_full()
        .flex_none()
        .flex_row()
        .child(
            ui::text_field(store.link)
                .flex_1()
                .placeholder("Link to the addon's page")
                .label("Addon link")
                .test_id("install-link")
                .on_submit(move |_: &str| store.install_link()),
        )
        .child(
            ui::button("Install", Tone::Accent)
                .w(ACTION_WIDTH)
                .flex_none()
                .justify_center()
                .border_l_1()
                .border_color(theme::BORDER)
                .label("Install the addon the link leads to")
                .test_id("install-go")
                .disabled(move || store.installing.get() || blank())
                .on_press(move || store.install_link()),
        );
    let said = dynamic(move || {
        let strip = if store.installing.get() {
            ui::strip("Installing…", Voice::Waiting)
        } else if let Some(why) = store.install_failed.get() {
            ui::strip(why, Voice::Failed)
        } else {
            ui::strip(
                "A CurseForge, WoWInterface, GitHub or Wago page.",
                Voice::Plain,
            )
        };
        strip.border_t_1().border_color(theme::BORDER)
    });
    let body = view()
        .test_id("install")
        .flex_col()
        .child(by_link)
        .child(said);
    ui::floating_panel(anchor, PANEL_WIDTH, "Install from a link", on_close, body)
}

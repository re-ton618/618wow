//! What shows while no install is found: the one floating piece that gets
//! one. A `World of Warcraft` folder is opened by its path or from the
//! folder dialog.

use nsh_core::prelude::*;

use crate::{
    store::Store,
    theme,
    ui::{self, Tone, Voice},
};

/// The piece: at most this wide, with this much around it.
const FORM_MAX_WIDTH: Points = px(360.0);
const FORM_MARGIN: Points = px(16.0);
/// The `Open` cell.
const ACTION_WIDTH: Points = px(60.0);

/// The entry form, in the middle of the window's body.
pub(super) fn form(store: Store) -> View {
    let typed = signal(String::new());
    let open_typed = move || store.open_path(&typed.get_untracked());
    let by_path = view()
        .h(ui::ROW_HEIGHT)
        .w_full()
        .flex_none()
        .flex_row()
        .child(
            ui::text_field(typed)
                .flex_1()
                .placeholder("World of Warcraft folder")
                .label("World of Warcraft folder")
                .test_id("open-path")
                .on_submit(move |_: &str| open_typed()),
        )
        .child(
            ui::button("Open", Tone::Normal)
                .w(ACTION_WIDTH)
                .flex_none()
                .justify_center()
                .border_l_1()
                .border_color(theme::BORDER)
                .label("Open the folder at the path")
                .test_id("open-typed")
                .on_press(open_typed),
        );
    let by_dialog = view()
        .h(ui::ROW_HEIGHT + ui::EDGE)
        .w_full()
        .flex_none()
        .flex_row()
        .border_t_1()
        .border_color(theme::BORDER)
        .child(
            ui::button("Choose a folder…", Tone::Accent)
                .flex_1()
                .justify_center()
                .test_id("choose-folder")
                .on_press(move || store.choose_folder()),
        );
    let failed = dynamic(move || {
        store.entry_failed.get().map(|why| {
            ui::strip(why, Voice::Waiting)
                .border_t_1()
                .border_color(theme::BORDER)
        })
    });

    view()
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .p(FORM_MARGIN)
        .child(
            view()
                .test_id("welcome")
                .w_full()
                .max_w(FORM_MAX_WIDTH)
                .flex_col()
                .bg(theme::PANEL)
                .border_1()
                .border_color(theme::BORDER)
                .child(by_path)
                .child(by_dialog)
                .child(failed),
        )
}

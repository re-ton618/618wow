//! The Import panel, which files dropped on the window open: each file,
//! with the addons' folders it holds, a check on each zip archive that
//! holds some (all checked at first), and the cell that installs the ones
//! checked. A file that holds none says why, and has no check.

use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

use nsh_core::{Checked, prelude::*};

use crate::{
    store::{Dropped, Store},
    theme,
    ui::{self, Tone, Voice},
};

const PANEL_WIDTH: Points = px(440.0);
/// The rows scroll past ten.
const LIST_HEIGHT: Points = px(370.0);
/// The cell of a row's check, and a cell's inset.
const MARK_WIDTH: Points = px(36.0);
const CELL_PADDING: Points = px(10.0);

/// The Import panel of `dropped`, below the right end of `anchor`.
pub(super) fn panel(
    store: Store,
    dropped: Arc<Vec<Dropped>>,
    anchor: &ElementRef,
    on_close: impl Fn() + Clone + 'static,
) -> Overlay {
    let installable: BTreeSet<PathBuf> = dropped
        .iter()
        .filter(|file| file.holds.is_ok())
        .map(|file| file.path.clone())
        .collect();
    let total = installable.len();
    let picked = signal(installable.clone());
    let count = move || picked.with(BTreeSet::len);
    let busy = move || store.unzipping.get();

    // Only a choice among several needs All and None.
    let choose = (total > 1).then(|| {
        view()
            .h(ui::ROW_HEIGHT)
            .w_full()
            .flex_none()
            .flex_row()
            .items_center()
            .child(
                ui::button("All", Tone::Normal)
                    .px(CELL_PADDING)
                    .flex_none()
                    .label("Check every zip")
                    .test_id("dropped-all")
                    .disabled(busy)
                    .on_press(move || picked.set(installable.clone())),
            )
            .child(
                ui::button("None", Tone::Normal)
                    .px(CELL_PADDING)
                    .flex_none()
                    .border_l_1()
                    .border_color(theme::BORDER)
                    .label("Uncheck every zip")
                    .test_id("dropped-none")
                    .disabled(busy)
                    .on_press(move || picked.update(BTreeSet::clear)),
            )
            .child(
                view()
                    .h_full()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .justify_end()
                    .px(CELL_PADDING)
                    .border_l_1()
                    .border_color(theme::BORDER)
                    .text_color(theme::TEXT_MUTED)
                    .child(
                        text(move || format!("{} of {total} checked", count()))
                            .tabular_nums()
                            .number_of_lines(1),
                    ),
            )
    });
    let first = choose.is_none();
    let rows = dropped
        .iter()
        .enumerate()
        .map(|(at, file)| file_row(store, picked, file, first && at == 0))
        .collect::<Vec<_>>();
    let list = scroll()
        .max_h(LIST_HEIGHT)
        .child(view().w_full().flex_col().children(rows));
    let said = dynamic(move || {
        let strip = if store.unzipping.get() {
            ui::strip("Installing…", Voice::Waiting)
        } else if total == 0 {
            ui::strip("Nothing here is a zip archive of addons.", Voice::Failed)
        } else {
            let into = store.install.with(|install| {
                install
                    .as_ref()
                    .map_or_else(String::new, |install| install.label())
            });
            ui::strip(
                format!("Into {into}, over the folders of the same names."),
                Voice::Plain,
            )
        };
        strip.border_t_1().border_color(theme::BORDER)
    });
    let close = on_close.clone();
    let actions = view()
        .h(ui::ROW_HEIGHT + ui::EDGE)
        .w_full()
        .flex_none()
        .flex_row()
        .border_t_1()
        .border_color(theme::BORDER)
        .child(
            ui::button(move || format!("Install {}", count()), Tone::Accent)
                .flex_1()
                .justify_center()
                .label("Install the checked zips")
                .test_id("dropped-install")
                .disabled(move || busy() || count() == 0)
                .on_press(move || {
                    let chosen = picked.with_untracked(|picked| {
                        dropped
                            .iter()
                            .filter(|file| picked.contains(&file.path))
                            .cloned()
                            .collect()
                    });
                    store.install_dropped(chosen);
                }),
        )
        .child(
            ui::button("Cancel", Tone::Normal)
                .flex_1()
                .justify_center()
                .border_l_1()
                .border_color(theme::BORDER)
                .test_id("dropped-cancel")
                .disabled(busy)
                .on_press(close),
        );
    let body = view()
        .test_id("dropped")
        .flex_col()
        // More files dropped on the panel take its place.
        .on_file_drop(move |event: &FileDropEvent| store.drop_files(&event.uris))
        .children(choose)
        .child(list)
        .child(said)
        .child(actions);
    ui::floating_panel(anchor, PANEL_WIDTH, "Import addons", on_close, body)
}

/// A dropped file: its check, its name, and the folders it holds or why
/// it holds none. A press checks or unchecks a zip that holds addons in
/// `picked`. `first`: the panel's first row, without a top line.
fn file_row(store: Store, picked: Signal<BTreeSet<PathBuf>>, file: &Dropped, first: bool) -> View {
    let (holds, installable) = match &file.holds {
        Ok(folders) => (folders.join(", "), true),
        Err(why) => (why.clone(), false),
    };
    let checked = {
        let path = file.path.clone();
        move || picked.with(|picked| picked.contains(&path))
    };
    let mark = {
        let checked = checked.clone();
        move || if checked() { "✓" } else { "" }
    };
    let row = view()
        .h(ui::ROW_HEIGHT + ui::EDGE)
        .w_full()
        .flex_none()
        .flex_row()
        .items_center()
        .label(file.name.clone())
        .test_id(&format!("dropped-{}", file.name))
        .tooltip(ui::hint({
            let holds = holds.clone();
            move || holds.clone()
        }))
        .child(
            view()
                .h_full()
                .w(MARK_WIDTH)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .border_r_1()
                .border_color(theme::BORDER)
                .text_color(theme::ACCENT)
                .child(text(mark)),
        )
        .child(
            view()
                .h_full()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .px(CELL_PADDING)
                .child(text(file.name.clone()).flex_1().min_w(px(0.0)).truncate()),
        )
        .child(
            view()
                .h_full()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .px(CELL_PADDING)
                .text_color(if installable {
                    theme::TEXT_MUTED
                } else {
                    theme::DANGER
                })
                .child(text(holds).flex_1().min_w(px(0.0)).truncate()),
        );
    let row = if first {
        row
    } else {
        row.border_t_1().border_color(theme::BORDER)
    };
    if !installable {
        return row.text_color(theme::TEXT_MUTED);
    }
    let path = file.path.clone();
    row.role(AccessibilityRole::Checkbox)
        .accessibility_state(move || AccessibilityState {
            checked: Some(if checked() {
                Checked::True
            } else {
                Checked::False
            }),
            ..Default::default()
        })
        .transition_colors()
        .hover(|style| style.bg(theme::SURFACE))
        .focus_visible(|style| style.outline(ui::EDGE).outline_color(theme::ACCENT))
        .disabled(move || store.unzipping.get())
        .on_press(move || {
            picked.update(|picked| {
                if !picked.remove(&path) {
                    picked.insert(path.clone());
                }
            });
        })
}

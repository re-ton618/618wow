//! The Export addons panel, which Export's menu opens: the install's
//! addons, a check each, and the cells that copy or save the list of the
//! ones checked, or save them as a zip. A filter narrows the rows; what it
//! hides stays checked.

use std::collections::BTreeSet;

use nsh_core::{Checked, prelude::*};

use crate::{
    store::Store,
    theme,
    ui::{self, Tone, Voice},
};

const PANEL_WIDTH: Points = px(400.0);
/// The rows scroll past ten.
const LIST_HEIGHT: Points = px(370.0);
/// The cell of a row's check, and a cell's inset.
const MARK_WIDTH: Points = px(36.0);
const CELL_PADDING: Points = px(10.0);

/// The Export addons panel, below the right end of `anchor`.
pub(super) fn panel(
    store: Store,
    anchor: &ElementRef,
    on_close: impl Fn() + Clone + 'static,
) -> Overlay {
    let picked = signal(BTreeSet::<String>::new());
    let filter = signal(String::new());
    // The addons the filter keeps: id and name.
    let shown = computed(move || {
        let query = filter.with(|query| query.trim().to_lowercase());
        store.addons.with(|addons| {
            addons
                .iter()
                .filter(|addon| {
                    query.is_empty()
                        || addon.name.to_lowercase().contains(&query)
                        || addon
                            .folders
                            .iter()
                            .any(|folder| folder.to_lowercase().contains(&query))
                })
                .map(|addon| (addon.id.clone(), addon.name.clone()))
                .collect::<Vec<_>>()
        })
    });
    let count = move || picked.with(BTreeSet::len);

    let search = view().h(ui::ROW_HEIGHT).w_full().flex_none().child(
        ui::text_field(filter)
            .flex_1()
            .placeholder("Filter addons")
            .label("Filter addons")
            .test_id("export-filter"),
    );
    let choose = row()
        .child(
            ui::button("All", Tone::Normal)
                .px(CELL_PADDING)
                .flex_none()
                .label("Check every addon listed")
                .test_id("export-all")
                .on_press(move || {
                    shown.with(|shown| {
                        picked.update(|picked| {
                            picked.extend(shown.iter().map(|(id, _)| id.clone()));
                        });
                    });
                }),
        )
        .child(
            ui::button("None", Tone::Normal)
                .px(CELL_PADDING)
                .flex_none()
                .border_l_1()
                .border_color(theme::BORDER)
                .label("Uncheck every addon")
                .test_id("export-none")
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
                    text(move || {
                        let total = store.addons.with(|addons| addons.len());
                        format!("{} of {total} checked", count())
                    })
                    .tabular_nums()
                    .number_of_lines(1),
                ),
        );
    let rows = each(
        move || shown.get(),
        |(id, _)| id.clone(),
        move |item, _| {
            let (id, name) = item.get_untracked();
            addon_row(picked, id, name)
        },
    );
    let empty = dynamic(move || {
        shown
            .with(Vec::is_empty)
            .then(|| ui::strip("Nothing matches.", Voice::Plain))
    });
    let list = scroll()
        .max_h(LIST_HEIGHT)
        .border_t_1()
        .border_color(theme::BORDER)
        .child(view().w_full().flex_col().child(rows).child(empty));
    let actions = row()
        .child(
            ui::button(move || format!("Copy {}", count()), Tone::Accent)
                .flex_1()
                .justify_center()
                .label("Copy the list of the checked addons")
                .test_id("export-copy")
                .disabled(move || count() == 0)
                .on_press(move || store.copy_list(Some(&picked.get_untracked()))),
        )
        .child(
            ui::button(move || format!("Save {}…", count()), Tone::Accent)
                .flex_1()
                .justify_center()
                .border_l_1()
                .border_color(theme::BORDER)
                .label("Save the list of the checked addons")
                .test_id("export-save")
                .disabled(move || count() == 0)
                .on_press(move || store.save_list(Some(&picked.get_untracked()))),
        )
        .child(
            ui::button(move || format!("Zip {}…", count()), Tone::Accent)
                .flex_1()
                .justify_center()
                .border_l_1()
                .border_color(theme::BORDER)
                .label("Save the checked addons as a zip")
                .test_id("export-zip")
                .disabled(move || count() == 0)
                .on_press(move || store.save_zip(Some(&picked.get_untracked()))),
        );
    let body = view()
        .test_id("export")
        .flex_col()
        .child(search)
        .child(choose)
        .child(list)
        .child(actions);
    ui::floating_panel(anchor, PANEL_WIDTH, "Export addons", on_close, body)
}

/// A row after the first: with its top line.
fn row() -> View {
    view()
        .h(ui::ROW_HEIGHT + ui::EDGE)
        .w_full()
        .flex_none()
        .flex_row()
        .items_center()
        .border_t_1()
        .border_color(theme::BORDER)
}

/// An addon, `name`: a press checks or unchecks it in `picked`.
fn addon_row(picked: Signal<BTreeSet<String>>, id: String, name: String) -> View {
    let checked = {
        let id = id.clone();
        move || picked.with(|picked| picked.contains(&id))
    };
    let mark = {
        let checked = checked.clone();
        move || if checked() { "✓" } else { "" }
    };
    let test_id = format!("export-{id}");
    view()
        .h(ui::ROW_HEIGHT + ui::EDGE)
        .w_full()
        .flex_none()
        .flex_row()
        .items_center()
        .border_b_1()
        .border_color(theme::BORDER)
        .role(AccessibilityRole::Checkbox)
        .label(name.clone())
        .test_id(&test_id)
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
        .on_press(move || {
            picked.update(|picked| {
                if !picked.remove(&id) {
                    picked.insert(id.clone());
                }
            });
        })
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
                .child(text(name).flex_1().min_w(px(0.0)).truncate()),
        )
}

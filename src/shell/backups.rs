//! The Settings backups panel, which Export's menu opens: backing up the
//! install's `WTF` folder now, the backups there are (restoring one asks
//! again in its row), and their folder.

use nsh_core::prelude::*;

use crate::{
    backup::Backup,
    store::Store,
    theme,
    ui::{self, Tone, Voice},
};

const PANEL_WIDTH: Points = px(400.0);
/// How many backups are listed; the rest are counted.
const LISTED: usize = 8;
/// A backup row's size and Restore cells.
const SIZE_WIDTH: Points = px(80.0);
const RESTORE_WIDTH: Points = px(70.0);
/// A cell's inset.
const CELL_PADDING: Points = px(10.0);
const MIB: u64 = 1 << 20;

/// The Settings backups panel, below the right end of `anchor`.
pub(super) fn panel(
    store: Store,
    anchor: &ElementRef,
    on_close: impl Fn() + Clone + 'static,
) -> Overlay {
    store.load_backups();
    let now = view()
        .h(ui::ROW_HEIGHT)
        .w_full()
        .flex_none()
        .flex_row()
        .child(
            ui::button("Back up settings now", Tone::Accent)
                .flex_1()
                .justify_center()
                .test_id("backup-now")
                .disabled(move || store.backup_busy.get().is_some())
                .on_press(move || store.back_up()),
        );
    let busy = dynamic(move || {
        store.backup_busy.get().map(|says| {
            ui::strip(says, Voice::Waiting)
                .border_t_1()
                .border_color(theme::BORDER)
        })
    });
    let listed = dynamic(move || {
        let backups = store.backups.get();
        let asked = store.restoring.get();
        if backups.is_empty() {
            return vec![
                ui::strip("No backups yet.", Voice::Plain)
                    .border_t_1()
                    .border_color(theme::BORDER),
            ];
        }
        let mut rows: Vec<View> = backups
            .iter()
            .take(LISTED)
            .map(|backup| {
                if asked.as_deref() == Some(backup.name.as_str()) {
                    confirm_row(store)
                } else {
                    backup_row(store, backup)
                }
            })
            .collect();
        if backups.len() > LISTED {
            rows.push(
                ui::strip(
                    format!("{} older in the folder.", backups.len() - LISTED),
                    Voice::Plain,
                )
                .border_t_1()
                .border_color(theme::BORDER),
            );
        }
        rows
    });
    let folder = row().child(
        ui::button("Open folder ›", Tone::Normal)
            .flex_1()
            .justify_center()
            .test_id("backups-folder")
            .on_press(move || store.open_backups()),
    );
    let body = view()
        .test_id("backups")
        .flex_col()
        .child(now)
        .child(busy)
        .child(listed)
        .child(folder);
    ui::floating_panel(anchor, PANEL_WIDTH, "Settings backups", on_close, body)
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

/// How big `bytes` is, short.
fn size(bytes: u64) -> String {
    if bytes >= MIB {
        format!("{:.1} MB", bytes as f64 / MIB as f64)
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}

/// A backup: when it was made, its size, and its Restore cell.
fn backup_row(store: Store, backup: &Backup) -> View {
    let name = backup.name.clone();
    let shown = name.clone();
    row()
        .child(
            view()
                .h_full()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .px(CELL_PADDING)
                .tooltip(ui::hint(move || shown.clone()))
                .child(text(backup.when()).flex_1().min_w(px(0.0)).truncate()),
        )
        .child(
            view()
                .h_full()
                .w(SIZE_WIDTH)
                .flex_none()
                .flex()
                .items_center()
                .px(CELL_PADDING)
                .border_l_1()
                .border_color(theme::BORDER)
                .text_color(theme::TEXT_MUTED)
                .child(text(size(backup.size)).tabular_nums().number_of_lines(1)),
        )
        .child(
            ui::button("Restore", Tone::Normal)
                .w(RESTORE_WIDTH)
                .flex_none()
                .justify_center()
                .border_l_1()
                .border_color(theme::BORDER)
                .label(format!("Restore {}", backup.when()))
                .test_id(&format!("restore-{name}"))
                .disabled(move || store.backup_busy.get().is_some())
                .on_press(move || store.ask_restore(&name)),
        )
}

/// The backup being asked about: cancelling, or restoring it.
fn confirm_row(store: Store) -> View {
    row()
        .test_id("confirm-restore")
        .child(
            ui::button("Cancel", Tone::Normal)
                .flex_1()
                .justify_center()
                .test_id("restore-cancel")
                .on_press(move || store.answer_restore(false)),
        )
        .child(
            ui::button("Restore, replacing WTF", Tone::Danger)
                .flex_1()
                .min_w(px(0.0))
                .justify_center()
                .border_l_1()
                .border_color(theme::BORDER)
                .test_id("restore-confirm")
                .tooltip(ui::hint(|| {
                    "Backs up the settings as they are first. Close the game before restoring: it writes them as it quits.".to_owned()
                }))
                .disabled(move || store.backup_busy.get().is_some())
                .on_press(move || store.answer_restore(true)),
        )
}

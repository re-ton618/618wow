//! The detail region: the addon selected, what its TOC files and its site
//! say about it, and what can be done with it. Removing asks again in
//! place.

use nsh_core::prelude::*;

use super::{addons::latest_reads, parts};
use crate::{
    source::Check,
    store::Store,
    theme::{self, Role},
    ui::{self, Tone, Voice},
    wow::Addon,
};

/// The region is this wide, its lines included; the addons take the rest.
const WIDTH: Points = px(340.0);
/// A value cell's inset.
const CELL_PADDING: Points = px(10.0);

pub(super) fn region(store: Store) -> View {
    let addon = computed(move || {
        let id = store.selected.get()?;
        store
            .addons
            .with(|addons| addons.iter().find(|addon| addon.id == id).cloned())
    });
    let title = move || {
        addon.with(|addon| {
            addon
                .as_ref()
                .map_or_else(|| "Details".to_owned(), |addon| addon.name.clone())
        })
    };
    parts::region()
        .test_id("detail")
        .w(WIDTH)
        .flex_none()
        .child(parts::header().child(parts::header_title(title)))
        .child(dynamic(move || match addon.get() {
            None => ui::strip("Select an addon.", Voice::Plain).into_element(),
            Some(addon) => body(store, addon).into_element(),
        }))
}

/// A row after the first: with its top line.
fn edged(row: View) -> View {
    row.h(ui::ROW_HEIGHT + ui::EDGE)
        .border_t_1()
        .border_color(theme::BORDER)
}

/// A row of what is known: `name`, then `value` cut to fit (its whole in
/// the tooltip, `hint`), in `role`.
fn info(
    name: &'static str,
    value: impl Fn() -> String + 'static,
    role: impl Fn() -> Role + 'static,
    hint: impl Fn() -> String + 'static,
) -> View {
    ui::label_column_row(name).child(
        view()
            .h_full()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .items_center()
            .px(CELL_PADDING)
            .border_l_1()
            .border_color(theme::BORDER)
            .text_color(move || role().get())
            .tooltip(ui::hint(hint))
            .child(text(value).flex_1().min_w(px(0.0)).truncate()),
    )
}

/// A full-width row pinned under the rest, with its top line.
fn action_row() -> View {
    view()
        .h(ui::ROW_HEIGHT + ui::EDGE)
        .w_full()
        .flex_none()
        .flex_row()
        .border_t_1()
        .border_color(theme::BORDER)
}

/// `says` or `—` when it is empty.
fn or_dash(says: String) -> String {
    if says.is_empty() {
        "—".to_owned()
    } else {
        says
    }
}

/// What the region shows of `addon`.
fn body(store: Store, addon: Addon) -> View {
    let id = addon.id.clone();
    let check = {
        let id = id.clone();
        computed(move || store.checks.with(|checks| checks.get(&id).cloned()))
    };
    let latest = computed(move || check.with(|check| latest_reads(check.as_ref())));
    let source = {
        let addon = addon.clone();
        computed(move || {
            store
                .source_of(&addon)
                .map_or_else(|_| "None".to_owned(), |source| source.label().to_owned())
        })
    };
    let fixed = |says: String| move || says.clone();
    let muted = || theme::TEXT_MUTED;
    let plain = || theme::TEXT;
    let version = or_dash(addon.version.clone());
    let author = or_dash(addon.author.clone());
    let interfaces = or_dash(
        addon
            .interfaces
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", "),
    );
    // Made for this client: the game loads it without asking.
    let current = store.install.with_untracked(|install| {
        install.as_ref().is_none_or(|install| {
            let made_for = install.flavor.interfaces();
            addon
                .interfaces
                .iter()
                .any(|interface| made_for.contains(interface))
        })
    });
    let interface_role = move || {
        if current {
            theme::TEXT_MUTED
        } else {
            theme::WARNING
        }
    };
    let interface_hint = if current {
        interfaces.clone()
    } else {
        format!("{interfaces}: made for another version of the game.")
    };
    let folders = addon.folders.len().to_string();
    let folder_names = addon.folders.join("\n");

    let rows = view()
        .w_full()
        .flex_none()
        .flex_col()
        .child(info(
            "Version",
            fixed(version.clone()),
            plain,
            fixed(version),
        ))
        .child(edged(info(
            "Latest",
            move || latest.with(|(says, _, _)| says.clone()),
            move || latest.with(|(_, role, _)| *role),
            move || latest.with(|(_, _, why)| why.clone()),
        )))
        .child(edged(info(
            "Source",
            move || source.get(),
            muted,
            move || source.get(),
        )))
        .child(edged(info(
            "Author",
            fixed(author.clone()),
            plain,
            fixed(author),
        )))
        .child(edged(info(
            "Interface",
            fixed(interfaces),
            interface_role,
            fixed(interface_hint),
        )))
        .child(edged(info(
            "Folders",
            fixed(folders),
            muted,
            fixed(folder_names),
        )));

    let notes = (!addon.notes.is_empty()).then(|| {
        ui::strip(addon.notes.clone(), Voice::Plain)
            .border_t_1()
            .border_color(theme::BORDER)
    });
    let reason = dynamic(move || {
        check
            .with(|check| match check {
                Some(Check::Failed(why)) => Some((why.clone(), Voice::Failed)),
                Some(Check::Unavailable(why)) => Some((why.clone(), Voice::Plain)),
                _ => None,
            })
            .map(|(why, voice)| {
                ui::strip(why, voice)
                    .border_t_1()
                    .border_color(theme::BORDER)
            })
    });

    let update = {
        let id = id.clone();
        dynamic(move || {
            let updating = store.updating.with(|updating| updating.contains(&id));
            let latest = store.update_of(&id);
            if !updating && latest.is_none() {
                return None;
            }
            let says = match latest {
                Some(latest) if !updating => format!("Update to {}", latest.version),
                _ => "…".to_owned(),
            };
            let id = id.clone();
            Some(
                action_row().child(
                    ui::button(says, Tone::Accent)
                        .flex_1()
                        .min_w(px(0.0))
                        .justify_center()
                        .test_id("update")
                        .disabled(move || updating)
                        .on_press(move || store.update(&id)),
                ),
            )
        })
    };
    let page = {
        let id = id.clone();
        dynamic(move || {
            store.page_of(&id).map(|_| {
                let id = id.clone();
                action_row().child(
                    ui::button("Open web page ›", Tone::Normal)
                        .flex_1()
                        .justify_center()
                        .test_id("open-page")
                        .on_press(move || store.open_page(&id)),
                )
            })
        })
    };
    let folder = {
        let id = id.clone();
        action_row().child(
            ui::button("Open folder ›", Tone::Normal)
                .flex_1()
                .justify_center()
                .test_id("open-folder")
                .on_press(move || store.open_folder(&id)),
        )
    };
    let remove = {
        let name = addon.name.clone();
        dynamic(move || {
            if store.removing.get().as_deref() != Some(id.as_str()) {
                let id = id.clone();
                return action_row().child(
                    ui::button("Remove", Tone::Quiet)
                        .flex_1()
                        .justify_center()
                        .label(format!("Remove {name}"))
                        .test_id("remove")
                        .on_press(move || store.ask_remove(&id)),
                );
            }
            action_row()
                .test_id("confirm-remove")
                .child(
                    ui::button("Cancel", Tone::Normal)
                        .flex_1()
                        .justify_center()
                        .test_id("remove-cancel")
                        .on_press(move || store.answer_remove(false)),
                )
                .child(
                    ui::button(format!("Remove {name}"), Tone::Danger)
                        .flex_1()
                        .min_w(px(0.0))
                        .justify_center()
                        .border_l_1()
                        .border_color(theme::BORDER)
                        .test_id("remove-confirm")
                        .tooltip(ui::hint({
                            let name = name.clone();
                            move || format!("Deletes {name}'s folders. Its settings stay.")
                        }))
                        .on_press(move || store.answer_remove(true)),
                )
        })
    };

    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_col()
        .child(
            view()
                .flex_1()
                .min_h(px(0.0))
                .flex_col()
                .overflow_hidden()
                .child(rows)
                .children(notes)
                .child(reason),
        )
        .child(update)
        .child(page)
        .child(folder)
        .child(remove)
}

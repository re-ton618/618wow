//! The detail region: the addon selected, what its TOC files and its site
//! say about it, and what can be done with it. Removing asks again in
//! place.

use nsh_base::SelectItem;
use nsh_core::prelude::*;

use super::{addons::latest_reads, parts};
use crate::{
    source::{Channel, Check, SourceKind},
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

/// What the item of an addon's channel picker that follows the default
/// is picked as.
const DEFAULT_CHANNEL: &str = "default";

/// The addon's channel, while its site tells betas from releases: the
/// default (named), or one of its own.
fn channel_row(store: Store, addon: Addon) -> impl IntoElement {
    let id = addon.id.clone();
    let shown = computed(move || {
        store
            .source_of(&addon)
            .is_ok_and(|kind| kind.has_channels())
    });
    dynamic(move || {
        if !shown.get() {
            return None;
        }
        let items = move || {
            let default = format!("Default ({})", store.channel.get().label());
            std::iter::once(SelectItem::new(DEFAULT_CHANNEL, default))
                .chain(
                    Channel::ALL
                        .iter()
                        .map(|channel| SelectItem::new(channel.id(), channel.label())),
                )
                .collect()
        };
        let (of, of_shown, picked) = (id.clone(), id.clone(), id.clone());
        let picker = ui::dropdown(
            items,
            move || SharedString::from(store.channel_of(&of).map_or(DEFAULT_CHANNEL, Channel::id)),
            move || match store.channel_of(&of_shown) {
                Some(channel) => channel.label().to_owned(),
                None => format!("Default ({})", store.channel.get().label()),
            },
            move |chosen| store.set_addon_channel(&picked, Channel::of_id(chosen)),
            "Channel",
        );
        Some(edged(ui::label_column_row("Channel").child(picker)))
    })
}

/// What the item of an addon's site picker that follows the default is
/// picked as.
const DEFAULT_SOURCE: &str = "default";

/// The site the addon is updated from: a picker while it can be updated
/// from several, the default (named) or one the user chose.
fn source_row(store: Store, addon: Addon) -> impl IntoElement {
    let sites = {
        let addon = addon.clone();
        computed(move || store.sites_of(&addon))
    };
    dynamic(move || {
        if sites.with(Vec::len) < 2 {
            let addon = addon.clone();
            let source = computed(move || {
                store
                    .source_of(&addon)
                    .map_or_else(|_| "None".to_owned(), |source| source.label().to_owned())
            });
            return edged(info(
                "Source",
                move || source.get(),
                || theme::TEXT_MUTED,
                move || source.get(),
            ));
        }
        let default = {
            let addon = addon.clone();
            move || {
                let default = store.default_source_of(&addon);
                format!("Default ({})", default.map_or("None", SourceKind::label))
            }
        };
        let items = {
            let default = default.clone();
            move || {
                std::iter::once(SelectItem::new(DEFAULT_SOURCE, default()))
                    .chain(
                        sites
                            .get()
                            .into_iter()
                            .map(|kind| SelectItem::new(kind.id(), kind.label())),
                    )
                    .collect()
            }
        };
        let (of, of_shown, picked) = (addon.id.clone(), addon.id.clone(), addon.id.clone());
        let picker = ui::dropdown(
            items,
            move || {
                SharedString::from(
                    store
                        .source_choice_of(&of)
                        .map_or(DEFAULT_SOURCE, SourceKind::id),
                )
            },
            move || {
                let chosen = store
                    .source_choice_of(&of_shown)
                    .filter(|chosen| sites.with(|sites| sites.contains(chosen)));
                match chosen {
                    Some(chosen) => chosen.label().to_owned(),
                    None => default(),
                }
            },
            move |chosen| store.set_addon_source(&picked, SourceKind::of_id(chosen)),
            "Source",
        );
        edged(ui::label_column_row("Source").child(picker))
    })
}

/// What the region shows of `addon`.
fn body(store: Store, addon: Addon) -> View {
    let id = addon.id.clone();
    let check = {
        let id = id.clone();
        computed(move || store.checks.with(|checks| checks.get(&id).cloned()))
    };
    let latest = computed(move || check.with(|check| latest_reads(check.as_ref())));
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
        install
            .as_ref()
            .is_none_or(|install| addon.made_for(install.flavor))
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
        .child(source_row(store, addon.clone()))
        .child(channel_row(store, addon.clone()))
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
    let changelog = {
        let id = id.clone();
        dynamic(move || {
            let held = store
                .changelog
                .get()
                .filter(|changelog| changelog.id == id)?;
            let Some(text) = held.text else {
                return Some(
                    ui::strip("Reading the changelog…", Voice::Plain)
                        .border_t_1()
                        .border_color(theme::BORDER),
                );
            };
            if text.is_empty() {
                return None;
            }
            let version = held.version;
            Some(
                view()
                    .test_id("changelog")
                    .flex_1()
                    .min_h(px(0.0))
                    .flex_col()
                    .border_t_1()
                    .border_color(theme::BORDER)
                    .child(info(
                        "Changelog",
                        {
                            let version = version.clone();
                            move || version.clone()
                        },
                        || theme::TEXT_MUTED,
                        move || version.clone(),
                    ))
                    .child(
                        scroll()
                            .flex_1()
                            .min_h(px(0.0))
                            .border_t_1()
                            .border_color(theme::BORDER)
                            .child(ui::strip(text, Voice::Plain)),
                    ),
            )
        })
    };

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
    let reinstall = {
        let id = id.clone();
        dynamic(move || {
            let updating = store.updating.with(|updating| updating.contains(&id));
            let latest = store.repair_of(&id).filter(|_| !updating)?;
            let id = id.clone();
            Some(
                action_row().child(
                    ui::button("Reinstall", Tone::Normal)
                        .flex_1()
                        .justify_center()
                        .test_id("reinstall")
                        .tooltip(ui::hint(move || {
                            format!(
                                "Downloads {} again over the addon's folders. Its settings stay.",
                                latest.version
                            )
                        }))
                        .on_press(move || store.reinstall(&id)),
                ),
            )
        })
    };
    let needed = {
        let id = id.clone();
        dynamic(move || {
            if store.batch.with(Option::is_some) {
                return None;
            }
            let missing = check.with(|check| match check {
                Some(Check::Update(latest) | Check::UpToDate(latest)) => {
                    store.missing(latest).len()
                }
                _ => 0,
            });
            let says = match missing {
                0 => return None,
                1 => "Install 1 library".to_owned(),
                count => format!("Install {count} libraries"),
            };
            let id = id.clone();
            Some(
                action_row().child(
                    ui::button(says, Tone::Accent)
                        .flex_1()
                        .justify_center()
                        .test_id("install-needed")
                        .on_press(move || store.install_needed(&id)),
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
            let needed_by = store.needed_by(&id);
            let warning = (!needed_by.is_empty()).then(|| {
                ui::strip(
                    format!("Needed by {}.", needed_by.join(", ")),
                    Voice::Waiting,
                )
                .test_id("remove-needed")
                .border_t_1()
                .border_color(theme::BORDER)
            });
            let confirm = action_row()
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
                );
            view()
                .w_full()
                .flex_none()
                .flex_col()
                .children(warning)
                .child(confirm)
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
                .child(reason)
                .child(changelog),
        )
        .child(update)
        .child(reinstall)
        .child(needed)
        .child(page)
        .child(folder)
        .child(remove)
}

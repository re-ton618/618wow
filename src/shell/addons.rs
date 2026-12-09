//! The addon region: the install's addons, all of them or the ones with an
//! update, a tab each, under what the app has to say and the titles of
//! the list's columns. A row's menu does what the detail region does.

use std::{collections::BTreeSet, rc::Rc};

use nsh_core::prelude::*;

use super::parts;
use crate::{
    source::Check,
    store::{SortBy, Store, Tab},
    theme::{self, Role},
    ui::{self, MenuRow, RowMenu, RowScroll, Tone, Voice},
    wow::Addon,
};

/// A row of the list, and the titles over it: 28 and their line.
const LINE: Points = px(29.0);
/// A cell's inset.
const CELL_PADDING: Points = px(10.0);
/// A tab's inset, and the room between its name and its count.
const TAB_PADDING: Points = px(12.0);
const TAB_GAP: Points = px(6.0);
/// The `×` that takes a strip away.
const DISMISS_WIDTH: Points = px(28.0);
/// The columns: a version's, the source's and the action's.
const VERSION_WIDTH: Points = px(150.0);
const SOURCE_WIDTH: Points = px(80.0);
const ACTION_WIDTH: Points = px(60.0);
/// The column titles: 10pt, semibold, spaced.
const TITLE_TEXT_SIZE: Points = px(10.0);
const TITLE_LETTER_SPACING: Points = px(0.8);
/// The room between a sorted column's title and its arrow.
const ARROW_GAP: Points = px(4.0);
/// Below this window width the installed version and the source go.
const NARROW: f32 = 1100.0;

pub(super) fn region(store: Store) -> View {
    let installed = store.shown(Tab::Installed);
    let updates = store.shown(Tab::Updates);
    let updatable = computed(move || {
        store.checks.with(|checks| {
            store.updating.with(|updating| {
                checks.iter().any(|(id, check)| {
                    matches!(check, Check::Update(latest) if latest.download_url.is_some())
                        && !updating.contains(id)
                })
            })
        })
    });
    let narrow = computed(|| window().width.0 < NARROW);

    let header = parts::header()
        .role(AccessibilityRole::Tablist)
        .label("Addons")
        .child(tab(store, Tab::Installed, "Installed", installed))
        .child(tab(store, Tab::Updates, "Updates", updates))
        .child(view().flex_1())
        .child(
            ui::button("Update all", Tone::Accent)
                .flex_none()
                .border_l_1()
                .border_color(theme::BORDER)
                .label("Update every addon")
                .test_id("update-all")
                .disabled(move || !updatable.get())
                .on_press(move || store.update_all()),
        );

    // Both lists stay made, the one not shown hidden, so each keeps where
    // it was scrolled to.
    let hidden = move |tab: Tab| move || store.tab.get() != tab;
    parts::region()
        .test_id("addons")
        .flex_1()
        .min_w(px(0.0))
        .child(header)
        .child(strips(store))
        .child(titles(store, narrow))
        .child(
            list(store, Tab::Installed, installed, narrow)
                .style_when(hidden(Tab::Installed), |style| style.hidden()),
        )
        .child(
            list(store, Tab::Updates, updates, narrow)
                .style_when(hidden(Tab::Updates), |style| style.hidden()),
        )
}

/// A tab of the header, with its right edge: the shown one joins the body
/// in the background and the text color, the other stays on the surface,
/// muted. Its count is how many addons it lists.
fn tab(store: Store, tab: Tab, name: &'static str, shown_in: Memo<Rc<Vec<usize>>>) -> View {
    let shown = move || store.tab.get() == tab;
    let count = move || shown_in.with(|shown| shown.len());
    view()
        .h_full()
        .flex_none()
        .flex()
        .items_center()
        .gap(TAB_GAP)
        .px(TAB_PADDING)
        .border_r_1()
        .border_color(theme::BORDER)
        .bg(move || {
            if shown() {
                theme::BACKGROUND.get()
            } else {
                theme::SURFACE.get()
            }
        })
        .text_color(move || {
            if shown() {
                theme::TEXT.get()
            } else {
                theme::TEXT_MUTED.get()
            }
        })
        .role(AccessibilityRole::Tab)
        .label(name)
        .test_id(&format!("tab-{}", name.to_lowercase()))
        .accessibility_state(move || AccessibilityState {
            selected: shown(),
            ..Default::default()
        })
        .transition_colors()
        .hover(|style| style.bg(theme::BACKGROUND))
        .active(|style| style.bg(theme::BORDER))
        .focus_visible(|style| style.outline(ui::EDGE).outline_color(theme::ACCENT))
        .on_press(move || store.show(tab))
        .child(text(name).number_of_lines(1))
        .child(
            text(move || count().to_string())
                .tabular_nums()
                .text_color(theme::TEXT_FAINT)
                .style_when(move || count() == 0, |style| style.hidden()),
        )
}

/// What the app has to say, as strips under the header: a check that is
/// running, and how the last thing done went. The last stays until the
/// next thing is said or its `×` is pressed (what went well goes by
/// itself).
fn strips(store: Store) -> impl IntoElement {
    dynamic(move || {
        let checking = store.checking.get().then(|| {
            ui::strip("Checking for updates…", Voice::Waiting)
                .border_b_1()
                .border_color(theme::BORDER)
        });
        let installing = store
            .batch
            .get()
            .filter(|batch| batch.done < batch.total)
            .map(|batch| {
                ui::strip(
                    format!("Installing addons: {} of {}…", batch.done, batch.total),
                    Voice::Waiting,
                )
                .border_b_1()
                .border_color(theme::BORDER)
            });
        let said = store.said.get().map(|said| {
            view()
                .w_full()
                .flex_none()
                .flex_row()
                .border_b_1()
                .border_color(theme::BORDER)
                .test_id("said")
                .child(ui::strip(said.text, said.voice).flex_1().min_w(px(0.0)))
                .child(
                    ui::button("×", Tone::Quiet)
                        .w(DISMISS_WIDTH)
                        .flex_none()
                        .justify_center()
                        .border_l_1()
                        .border_color(theme::BORDER)
                        .label("Dismiss")
                        .test_id("said-dismiss")
                        .on_press(move || store.said.set(None)),
                )
        });
        checking
            .into_iter()
            .chain(installing)
            .chain(said)
            .collect::<Vec<View>>()
    })
}

/// A cell of a row or of the titles: inset, its text on one line.
fn cell() -> View {
    view()
        .h_full()
        .flex_none()
        .flex()
        .items_center()
        .px(CELL_PADDING)
        .overflow_hidden()
}

/// `cell` after the first: with its left edge.
fn edged(cell: View) -> View {
    cell.border_l_1().border_color(theme::BORDER)
}

/// The titles of the list's columns, which sort it: the sorted one in the
/// accent, with its way.
fn titles(store: Store, narrow: Memo<bool>) -> View {
    let title = move |says: &'static str, by: SortBy, id: &'static str, label: &'static str| {
        let sorted = move || store.sort.with(|sort| sort.by == by);
        cell()
            .gap(ARROW_GAP)
            .role(AccessibilityRole::Button)
            .transition_colors()
            .hover(|style| style.bg(theme::BACKGROUND))
            .text_color(move || {
                if sorted() {
                    theme::ACCENT.get()
                } else {
                    theme::TEXT_MUTED.get()
                }
            })
            .label(label)
            .test_id(id)
            .on_press(move || store.sort_by(by))
            .child(text(says).number_of_lines(1))
            .child(dynamic(move || {
                store.sort.with(|sort| {
                    (sort.by == by).then(|| text(if sort.descending { "▾" } else { "▴" }))
                })
            }))
    };
    view()
        .h(LINE)
        .w_full()
        .flex_none()
        .flex_row()
        .bg(theme::SURFACE)
        .border_b_1()
        .border_color(theme::BORDER)
        .text_size(TITLE_TEXT_SIZE)
        .font_weight(FontWeight::SEMIBOLD)
        .letter_spacing(AbsoluteLength::from(TITLE_LETTER_SPACING))
        .text_color(theme::TEXT_MUTED)
        .child(
            title("NAME", SortBy::Name, "sort-name", "Sort by name")
                .flex_1()
                .min_w(px(0.0)),
        )
        .child(
            edged(title(
                "INSTALLED",
                SortBy::Installed,
                "sort-installed",
                "Sort by the installed version",
            ))
            .w(VERSION_WIDTH)
            .style_when(move || narrow.get(), |style| style.hidden()),
        )
        .child(
            edged(title(
                "LATEST",
                SortBy::Latest,
                "sort-latest",
                "Sort by what the site has",
            ))
            .w(VERSION_WIDTH),
        )
        .child(
            edged(title(
                "SOURCE",
                SortBy::Source,
                "sort-source",
                "Sort by site",
            ))
            .w(SOURCE_WIDTH)
            .style_when(move || narrow.get(), |style| style.hidden()),
        )
        .child(edged(cell()).w(ACTION_WIDTH))
}

/// The list of `tab`: the addons `shown` names, a row each.
fn list(store: Store, tab: Tab, shown: Memo<Rc<Vec<usize>>>, narrow: Memo<bool>) -> View {
    let count = computed(move || shown.with(|shown| shown.len()));
    let rows = element_ref();
    let scroll = RowScroll::new(rows, LINE, move || count.get());
    let menu = RowMenu::new();
    let empty = move || {
        if store.query.with(|query| !query.trim().is_empty()) {
            "Nothing matches.".to_owned()
        } else if tab == Tab::Installed {
            "No addons installed.".to_owned()
        } else {
            "No updates.".to_owned()
        }
    };
    let list = scroll
        .drive(nsh_core::element::list(
            move || count.get(),
            move |at| row(store, shown, menu, narrow, at),
        ))
        .element_ref(&rows)
        .estimated_item_size(LINE)
        .keys(move || {
            let shown = shown.get();
            store.addons.with(|addons| {
                shown
                    .iter()
                    .map(|&at| ui::row_key(&addons[at].id))
                    .collect::<Vec<_>>()
            })
        })
        .empty(ui::strip(empty, Voice::Plain));
    let id = match tab {
        Tab::Installed => "installed-list",
        Tab::Updates => "updates-list",
    };
    let list = scroll
        .frame(view().flex_1().min_h(px(0.0)), list, "Scroll the addons")
        .test_id(id);
    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_col()
        .child(menu.around(list, scroll, move |row| addon_menu(store, shown, row)))
}

/// What a row's action cell offers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    /// An update the app installs.
    Update,
    /// An update whose author keeps it off other apps: its page.
    Open,
    /// Being updated.
    Waiting,
    Nothing,
}

/// How the latest version reads in a cell: its text, its color, and the
/// reason behind it as the cell's tooltip.
pub(super) fn latest_reads(check: Option<&Check>) -> (String, Role, String) {
    match check {
        Some(Check::Update(latest)) => (
            latest.version.clone(),
            theme::WARNING,
            latest.version.clone(),
        ),
        Some(Check::UpToDate(latest)) => (
            "Up to date".to_owned(),
            theme::TEXT_FAINT,
            latest.version.clone(),
        ),
        Some(Check::Unavailable(why)) => ("—".to_owned(), theme::TEXT_FAINT, why.clone()),
        Some(Check::Failed(why)) => ("Failed".to_owned(), theme::DANGER, why.clone()),
        Some(Check::Ignored) => (
            "Ignored".to_owned(),
            theme::TEXT_FAINT,
            "Ignored: not checked for updates.".to_owned(),
        ),
        None => (String::new(), theme::TEXT_FAINT, String::new()),
    }
}

/// A cell of the list: it shows whichever addon it is given. A row with its
/// bottom edge: the name, the version installed, the latest, the source
/// and what can be done. A press shows its detail; the secondary button
/// opens the list's menu about it ([`addon_menu`]).
fn row(
    store: Store,
    shown: Memo<Rc<Vec<usize>>>,
    menu: RowMenu,
    narrow: Memo<bool>,
    at: Position,
) -> impl IntoElement {
    let addon = computed(move || {
        let index = shown.with(|shown| shown.get(at.index()).copied())?;
        store.addons.with(|addons| addons.get(index).cloned())
    });
    let read = move |of: fn(&Addon) -> &String| {
        addon.with(|addon| addon.as_ref().map(of).cloned().unwrap_or_default())
    };
    let id = move || read(|addon| &addon.id);
    let name = move || read(|addon| &addon.name);
    let version = move || {
        let version = read(|addon| &addon.version);
        if version.is_empty() {
            "—".to_owned()
        } else {
            version
        }
    };
    // Why the game would not load it for this client: no interface number
    // of the install's flavor.
    let no_toc = computed(move || {
        let flavor = store
            .install
            .with(|install| install.as_ref().map(|install| install.flavor))?;
        addon.with(|addon| {
            let addon = addon.as_ref().filter(|addon| !addon.made_for(flavor))?;
            let numbers = if addon.interfaces.is_empty() {
                "none".to_owned()
            } else {
                addon
                    .interfaces
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            Some(format!(
                "No TOC for {}: made for interface {numbers}.",
                flavor.label()
            ))
        })
    });
    let check = computed(move || {
        let id = id();
        store.checks.with(|checks| checks.get(&id).cloned())
    });
    let latest = computed(move || check.with(|check| latest_reads(check.as_ref())));
    let selected = move || {
        let id = id();
        !id.is_empty()
            && store
                .selected
                .with(|selected| selected.as_deref() == Some(&id))
    };
    let source = move || {
        addon.with(|addon| {
            addon
                .as_ref()
                .and_then(|addon| store.source_of(addon).ok())
                .map_or("—", |source| source.tag())
                .to_owned()
        })
    };
    let action = computed(move || {
        let id = id();
        if store.updating.with(|updating| updating.contains(&id)) {
            Action::Waiting
        } else if store.update_of(&id).is_some() {
            Action::Update
        } else if check.with(|check| matches!(check, Some(Check::Update(_))))
            && store.page_of(&id).is_some()
        {
            Action::Open
        } else {
            Action::Nothing
        }
    });
    // The addon the cell shows when it is asked about, not when it was made.
    let ask = move |about: fn(Store, &str)| {
        let id = id();
        if !id.is_empty() {
            about(store, &id);
        }
    };

    let action_cell = dynamic(move || {
        let (says, tone) = match action.get() {
            Action::Update => ("Update", Tone::Accent),
            Action::Open => ("Open", Tone::Normal),
            Action::Waiting => ("…", Tone::Normal),
            Action::Nothing => return view().into_element(),
        };
        ui::button(says, tone)
            .w_full()
            .justify_center()
            .label(move || format!("{says} {}", name()))
            .disabled(move || action.get() == Action::Waiting)
            .on_press(move || match action.get_untracked() {
                Action::Update => ask(|store, id| store.update(id)),
                Action::Open => ask(|store, id| store.open_page(id)),
                Action::Waiting | Action::Nothing => {}
            })
            .into_element()
    });

    let face = view()
        .h(LINE)
        .w_full()
        .flex_row()
        .border_b_1()
        .border_color(theme::BORDER)
        .role(AccessibilityRole::Button)
        .label(name)
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..Default::default()
        })
        .transition_colors()
        .style_when(selected, |style| style.bg(theme::SURFACE))
        .hover(|style| style.bg(theme::SURFACE))
        .active(|style| style.bg(theme::BORDER))
        .focus_visible(|style| style.outline(ui::EDGE).outline_color(theme::ACCENT))
        .on_press(move || ask(|store, id| store.select(id)))
        .child(
            cell()
                .flex_1()
                .min_w(px(0.0))
                .gap(TAB_GAP)
                .tooltip(ui::hint(move || match no_toc.get() {
                    Some(why) => format!("{}\n{why}", name()),
                    None => name(),
                }))
                .child(
                    text(name)
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .text_color(move || {
                            if selected() {
                                theme::ACCENT.get()
                            } else {
                                theme::TEXT.get()
                            }
                        }),
                )
                .child(
                    ui::tag("NO TOC")
                        .flex_none()
                        .text_color(theme::WARNING)
                        .style_when(move || no_toc.with(Option::is_none), |style| style.hidden()),
                ),
        )
        .child(
            edged(cell())
                .w(VERSION_WIDTH)
                .text_color(theme::TEXT_MUTED)
                .tooltip(ui::hint(version))
                .style_when(move || narrow.get(), |style| style.hidden())
                .child(
                    text(version)
                        .tabular_nums()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate(),
                ),
        )
        .child(
            edged(cell())
                .w(VERSION_WIDTH)
                .text_color(move || latest.with(|(_, role, _)| role.get()))
                .tooltip(
                    ui::hint(move || latest.with(|(_, _, why)| why.clone())).style_when(
                        move || latest.with(|(_, _, why)| why.is_empty()),
                        |style| style.hidden(),
                    ),
                )
                .child(
                    text(move || latest.with(|(says, _, _)| says.clone()))
                        .tabular_nums()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate(),
                ),
        )
        .child(
            edged(cell())
                .w(SOURCE_WIDTH)
                .text_color(theme::TEXT_MUTED)
                .style_when(move || narrow.get(), |style| style.hidden())
                .child(ui::tag(source)),
        )
        .child(edged(view().h_full().w(ACTION_WIDTH).flex_none()).child(action_cell));

    menu.row(face, at)
}

/// The rows of the menu about the addon at `row` of the list. They are
/// about that addon from then on, wherever a later reading puts it.
fn addon_menu(store: Store, shown: Memo<Rc<Vec<usize>>>, row: usize) -> Vec<MenuRow> {
    let id = shown
        .with_untracked(|shown| shown.get(row).copied())
        .and_then(|at| {
            store
                .addons
                .with_untracked(|addons| addons.get(at).map(|addon| addon.id.clone()))
        });
    let Some(id) = id else {
        return Vec::new();
    };
    let updatable = untracked(|| store.update_of(&id).is_some());
    let has_page = untracked(|| store.page_of(&id).is_some());
    let ignored = untracked(|| store.ignored(&id));
    let repairable = untracked(|| store.repair_of(&id).is_some())
        && store
            .updating
            .with_untracked(|updating| !updating.contains(&id));
    let id = Rc::<str>::from(id);
    let about = move |does: fn(Store, &str)| {
        let id = id.clone();
        move || does(store, &id)
    };
    let mut actions = Vec::new();
    if updatable {
        actions.push(ui::menu_row("Update", about(|store, id| store.update(id))));
    }
    if repairable {
        actions.push(ui::menu_row(
            "Reinstall",
            about(|store, id| store.reinstall(id)),
        ));
    }
    if has_page {
        actions.push(ui::menu_row(
            "Open web page",
            about(|store, id| store.open_page(id)),
        ));
    }
    actions.push(ui::menu_row(
        "Open folder",
        about(|store, id| store.open_folder(id)),
    ));
    actions.push(ui::menu_row(
        "Copy as list",
        about(|store, id| store.copy_list(Some(&BTreeSet::from([id.to_owned()])))),
    ));
    actions.push(if ignored {
        ui::menu_row(
            "Stop ignoring",
            about(|store, id| store.set_ignored(id, false)),
        )
    } else {
        ui::menu_row(
            "Ignore updates",
            about(|store, id| store.set_ignored(id, true)),
        )
    });
    let mut rows = vec![ui::menu_row(
        "Show details",
        about(|store, id| store.select(id)),
    )];
    rows.extend(
        actions
            .into_iter()
            .enumerate()
            .map(|(at, row)| if at == 0 { ui::group_start(row) } else { row }),
    );
    rows.push(
        ui::group_start(ui::menu_row(
            "Remove…",
            about(|store, id| {
                store.select(id);
                store.ask_remove(id);
            }),
        ))
        .text_color(theme::DANGER),
    );
    rows
}

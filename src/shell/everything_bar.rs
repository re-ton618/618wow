//! The Everything Bar: the window's title bar, and the one row that says
//! which install is shown and finds an addon in it.
//!
//! Left, each cell owning its right edge: the wordmark, the install (its
//! menu lists the others and adds a folder), Export, and Add (an addon
//! from a link). In the middle,
//! the search that filters the lists. Right, each cell owning its left
//! edge: checking for updates, Settings, and the window's buttons. The
//! slots either side of the search are what the window is taken by; the
//! cells in them still press.

use nsh_base::MenuEvent;
use nsh_core::{
    desktop::{WindowControl, WindowMode},
    element::desktop::current_window,
    prelude::*,
};

use super::{backups, dropped, export, install, settings};
use crate::{
    store::Store,
    theme::{self, Role},
    ui::{self, Icon},
    wow::Install,
};

/// The bar, its border included.
const BAR_HEIGHT: Points = px(40.0);
/// At this width or narrower the bar goes compact.
const COMPACT_AT: f32 = 960.0;
/// An icon cell, and a compact one.
const ICON_CELL: f32 = 40.0;
const ICON_CELL_COMPACT: f32 = 36.0;
/// The wordmark's inset and its text, and their compact sizes.
const WORDMARK_PADDING: f32 = 16.0;
const WORDMARK_PADDING_COMPACT: f32 = 12.0;
const WORDMARK_TEXT_SIZE: f32 = 14.0;
const WORDMARK_TEXT_SIZE_COMPACT: f32 = 12.0;
/// A label cell: its inset, its text, and the room before its `▾`.
const LABEL_PADDING: Points = px(12.0);
const LABEL_TEXT_SIZE: Points = px(12.0);
const LABEL_GAP: Points = px(8.0);
/// The search cell, and in a compact bar; its icon's cell and its text.
const SEARCH_WIDTH: f32 = 360.0;
const SEARCH_WIDTH_COMPACT: f32 = 280.0;
const SEARCH_ICON_CELL: Points = px(32.0);
const SEARCH_TEXT_SIZE: Points = px(12.0);
const SEARCH_PADDING_RIGHT: Points = px(12.0);

/// The floating panel the bar has open: one at a time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Panel {
    Settings,
    Add,
    Backups,
    Export,
    /// The files dropped on the window ([`Store::dropped`]).
    Dropped,
}

/// The bar. `search` is its field, which the keyboard focuses.
pub(super) fn bar(store: Store, search: ElementRef) -> impl IntoElement {
    let compact = computed(|| window().width.0 <= COMPACT_AT);
    let has_install = computed(move || store.install.with(Option::is_some));
    let open = signal(None::<Panel>);
    let bar_ref = element_ref();

    let wordmark = dynamic(move || {
        let compact = compact.get();
        view()
            .test_id("wordmark")
            .h_full()
            .flex_none()
            .flex()
            .items_center()
            .px(px(if compact {
                WORDMARK_PADDING_COMPACT
            } else {
                WORDMARK_PADDING
            }))
            .text_size(px(if compact {
                WORDMARK_TEXT_SIZE_COMPACT
            } else {
                WORDMARK_TEXT_SIZE
            }))
            .font_weight(FontWeight::BOLD)
            .border_r_1()
            .border_color(theme::BORDER)
            .child(text("618WOW"))
    });

    // Files dropped on the window open their panel in place of the one
    // open; another panel opening sets them aside.
    effect(move || {
        if store.dropped.with(Option::is_some) {
            open.set(Some(Panel::Dropped));
        }
    });
    let show = move |panel: Option<Panel>| {
        store.dropped.set(None);
        open.set(panel);
    };
    let toggle = move |panel: Panel| {
        show((open.get_untracked() != Some(panel)).then_some(panel));
    };
    let add = label_cell(|| "Add".to_owned(), move || open.get() == Some(Panel::Add))
        .label("Install an addon from a link, or the addons of a list")
        .test_id("add-button")
        .tooltip(ui::hint(|| {
            "Install an addon from a link, or the addons of a list".to_owned()
        }))
        .on_press(move || toggle(Panel::Add));
    let export = view()
        .h_full()
        .flex_none()
        .flex_row()
        .style_when(move || !has_install.get(), |style| style.hidden())
        .child(export_cell(
            store,
            move || show(Some(Panel::Export)),
            move || show(Some(Panel::Backups)),
        ))
        .child(add);

    let left = view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .items_center()
        .window_drag(true)
        .child(wordmark)
        .child(install_cell(store))
        .child(export);

    let check = dynamic(move || {
        ui::icon_cell(Icon::Refresh, px(icon_cell_width(compact.get())))
            .border_l_1()
            .border_color(theme::BORDER)
            .text_color(move || {
                if store.checking.get() {
                    theme::ACCENT.get()
                } else {
                    theme::TEXT_MUTED.get()
                }
            })
            .hover(|style| style.bg(theme::BACKGROUND).text_color(theme::TEXT))
            .label("Check for updates")
            .test_id("check")
            .disabled(move || !has_install.get())
            .tooltip(ui::hint(|| "Check for updates (F5)".to_owned()))
            .window_drag(false)
            .on_press(move || store.refresh())
    });
    let gear = dynamic(move || {
        ui::icon_cell(Icon::Settings, px(icon_cell_width(compact.get())))
            .border_l_1()
            .border_color(theme::BORDER)
            .text_color(move || {
                if open.get() == Some(Panel::Settings) {
                    theme::ACCENT.get()
                } else {
                    theme::TEXT_MUTED.get()
                }
            })
            .hover(|style| style.bg(theme::BACKGROUND))
            .label("Settings")
            .test_id("settings-button")
            .accessibility_state(move || AccessibilityState {
                expanded: Some(open.get() == Some(Panel::Settings)),
                ..Default::default()
            })
            .tooltip(ui::hint(|| "Settings".to_owned()))
            .window_drag(false)
            .on_press(move || toggle(Panel::Settings))
    });
    let right = view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .items_center()
        .justify_end()
        .window_drag(true)
        .child(check)
        .child(gear)
        .child(window_buttons(compact));

    view()
        .element_ref(&bar_ref)
        .test_id("everything-bar")
        .role(AccessibilityRole::Toolbar)
        .label("Everything Bar")
        .h(BAR_HEIGHT)
        .w_full()
        .flex_none()
        .flex_row()
        .items_center()
        .border_1()
        .border_color(theme::BORDER)
        .bg(theme::SURFACE)
        .child(left)
        .child(search_cell(store, search, compact))
        .child(right)
        // Outside the bar's `dynamic`s, so the panel survives the bar
        // going compact under it.
        .child(dynamic(move || {
            let close = move || open.set(None);
            match open.get()? {
                Panel::Settings => Some(settings::panel(store, &bar_ref, close)),
                Panel::Add => Some(install::panel(store, &bar_ref, close)),
                Panel::Backups => Some(backups::panel(store, &bar_ref, close)),
                Panel::Export => Some(export::panel(store, &bar_ref, close)),
                // Drawn again for each drop; gone once they are installed.
                Panel::Dropped => store.dropped.get().map(|files| {
                    dropped::panel(store, files, &bar_ref, move || {
                        store.dropped.set(None);
                        open.set(None);
                    })
                }),
            }
        }))
}

fn icon_cell_width(compact: bool) -> f32 {
    if compact {
        ICON_CELL_COMPACT
    } else {
        ICON_CELL
    }
}

/// A fitted cell that says `says`: muted at rest, in the accent while
/// `lit`; it owns its right edge.
fn label_cell(
    says: impl Fn() -> String + 'static,
    lit: impl Fn() -> bool + Copy + 'static,
) -> View {
    view()
        .h_full()
        .flex_none()
        .flex()
        .items_center()
        .gap(LABEL_GAP)
        .px(LABEL_PADDING)
        .border_r_1()
        .border_color(theme::BORDER)
        .text_size(LABEL_TEXT_SIZE)
        .text_color(in_state(lit, theme::TEXT))
        .role(AccessibilityRole::Button)
        .accessibility_state(move || AccessibilityState {
            expanded: Some(lit()),
            ..Default::default()
        })
        .transition_colors()
        .hover(|style| style.bg(theme::BACKGROUND))
        .active(|style| style.bg(theme::BORDER))
        .focus_visible(|style| style.outline(ui::EDGE).outline_color(theme::ACCENT))
        // Linux reads the bar's drag before the cell: a press here would
        // wait to drag the window and never open the menu.
        .window_drag(false)
        .child(text(says).number_of_lines(1))
}

/// `rest`'s color, the accent's while `lit`.
fn in_state(lit: impl Fn() -> bool + 'static, rest: Role) -> impl Fn() -> AdaptiveColor + 'static {
    move || {
        if lit() {
            theme::ACCENT.get()
        } else {
            rest.get()
        }
    }
}

/// A [`label_cell`] that opens a menu: `says`, then `▾`.
fn menu_cell(says: impl Fn() -> String + 'static, open: Signal<bool>) -> View {
    let lit = move || open.get();
    label_cell(says, lit).child(text("▾").text_color(in_state(lit, theme::TEXT_FAINT)))
}

/// The install's cell and its menu: every install found (the one shown in
/// the accent), then adding a folder.
fn install_cell(store: Store) -> impl IntoElement {
    let open = signal(false);
    let says = move || {
        store.install.with(|install| {
            install.as_ref().map_or_else(
                || "No install".to_owned(),
                |install| install.flavor.label().to_owned(),
            )
        })
    };
    let trigger = menu_cell(says, open)
        .label(move || format!("Install, {}", says()))
        .test_id("install-menu")
        .tooltip(ui::hint(move || {
            store.install.with(|install| {
                install.as_ref().map_or_else(String::new, |install| {
                    install.flavor_dir().display().to_string()
                })
            })
        }));
    let installs = each(
        move || store.installs.with(|installs| installs.as_ref().clone()),
        Install::key,
        move |install, _| {
            let install = install.get_untracked();
            let key = install.key();
            let current = move || {
                store.install.with(|shown| shown.as_ref().map(Install::key)) == Some(key.clone())
            };
            let label = install.label();
            let place = install.flavor_dir().display().to_string();
            ui::menu_row(label, move || store.open_install(install.clone()))
                .text_color(move || {
                    if current() {
                        theme::ACCENT.get()
                    } else {
                        theme::TEXT.get()
                    }
                })
                .tooltip(ui::hint(move || place.clone()))
        },
    );
    // A new group, when there is a group before it.
    let add = dynamic(move || {
        let row = ui::menu_row("Add WoW folder…", move || store.choose_folder());
        if store.installs.with(|installs| installs.is_empty()) {
            row
        } else {
            ui::group_start(row)
        }
    });
    ui::bar_menu(trigger)
        .on_open_change(move |event: &MenuEvent| {
            if let MenuEvent::OpenChange(now, _) = event {
                open.set(*now);
            }
        })
        .child(installs)
        .child(add)
}

/// Export and its menu: the addon list onto the clipboard, or into a file;
/// the addons themselves as a zip (a pack); the list or pack of the addons
/// the user checks (`choose` opens their panel); and the settings backups
/// (`open_backups` opens their panel).
fn export_cell(
    store: Store,
    choose: impl Fn() + 'static,
    open_backups: impl Fn() + 'static,
) -> impl IntoElement {
    let open = signal(false);
    let trigger = menu_cell(|| "Export".to_owned(), open)
        .label("Export the addon list")
        .test_id("export-menu");
    ui::bar_menu(trigger)
        .on_open_change(move |event: &MenuEvent| {
            if let MenuEvent::OpenChange(now, _) = event {
                open.set(*now);
            }
        })
        .child(ui::menu_row("Copy addon list", move || {
            store.copy_list(None)
        }))
        .child(ui::menu_row("Save addon list…", move || {
            store.save_list(None)
        }))
        .child(ui::menu_row("Save addons as zip…", move || {
            store.save_zip(None)
        }))
        .child(ui::menu_row("Choose addons…", choose))
        .child(ui::group_start(ui::menu_row(
            "Settings backups…",
            open_backups,
        )))
}

/// The search: its icon, which focuses it, and the field, which filters
/// both lists as it is typed in. Lighter while it has the focus.
fn search_cell(store: Store, search: ElementRef, compact: Memo<bool>) -> View {
    let focused = signal(false);
    let field = ui::text_field(store.query)
        .element_ref(&search)
        .test_id("search")
        .flex_1()
        .h_full()
        .pl(px(0.0))
        .pr(SEARCH_PADDING_RIGHT)
        .text_size(SEARCH_TEXT_SIZE)
        .bg(theme::SURFACE)
        .focus(|style| style.bg(theme::PANEL))
        .placeholder("Search addons")
        .label("Search addons")
        .on_focus(move || focused.set(true))
        .on_blur(move || focused.set(false));
    // In a cell of its own rather than over the field: the field is the
    // platform's text box, which draws over what is laid on it.
    let icon = view()
        .h_full()
        .w(SEARCH_ICON_CELL)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .bg(move || {
            if focused.get() {
                theme::PANEL.get()
            } else {
                theme::SURFACE.get()
            }
        })
        .text_color(theme::TEXT_FAINT)
        .on_press(move || search.focus())
        .child(Icon::Search.view(ui::ICON_SIZE));
    view()
        .h_full()
        .w(move || {
            px(if compact.get() {
                SEARCH_WIDTH_COMPACT
            } else {
                SEARCH_WIDTH
            })
        })
        .flex_none()
        .flex_row()
        .border_l_1()
        .border_r_1()
        .border_color(theme::BORDER)
        .child(icon)
        .child(field)
}

/// The window's buttons, amber, green and red under the pointer; only
/// Close under a tiling window manager, which minimizes no window and lays
/// it out itself. None has a press handler: the platform hit-tests each as
/// the system's own button and carries its press out.
fn window_buttons(compact: Memo<bool>) -> impl IntoElement {
    let main_window = current_window();
    // The window's state changes with every move and resize; the buttons
    // are only drawn again when its mode does.
    let maximized = computed(move || {
        main_window
            .state()
            .is_some_and(|state| state.mode == WindowMode::Maximized)
    });
    let tiling = tiling_window_manager();
    dynamic(move || {
        let width = px(icon_cell_width(compact.get()));
        let button = |control: WindowControl, label: &'static str, icon: Icon, hovered: Role| {
            ui::icon_cell(icon, width)
                .border_l_1()
                .border_color(theme::BORDER)
                .label(label)
                .window_drag(false)
                .window_control(control)
                .hover(move |style| style.bg(theme::BACKGROUND).text_color(hovered))
        };
        let mut buttons = view().h_full().flex_none().flex_row();
        if !tiling {
            let (zoom_label, zoom_icon) = if maximized.get() {
                ("Restore window", Icon::Restore)
            } else {
                ("Maximize window", Icon::Maximize)
            };
            buttons = buttons
                .child(button(
                    WindowControl::Minimize,
                    "Minimize window",
                    Icon::Minimize,
                    theme::WARNING,
                ))
                .child(button(
                    WindowControl::Maximize,
                    zoom_label,
                    zoom_icon,
                    theme::SUCCESS,
                ));
        }
        buttons.child(button(
            WindowControl::Close,
            "Close window",
            Icon::Close,
            theme::DANGER,
        ))
    })
}

/// Whether the session's window manager tiles: named by
/// `XDG_CURRENT_DESKTOP` (a `:`-separated list), or its IPC socket set.
#[cfg(target_os = "linux")]
fn tiling_window_manager() -> bool {
    const DESKTOPS: [&str; 12] = [
        "Hyprland",
        "sway",
        "i3",
        "niri",
        "river",
        "qtile",
        "bspwm",
        "dwm",
        "awesome",
        "xmonad",
        "herbstluftwm",
        "leftwm",
    ];
    const SOCKETS: [&str; 3] = ["HYPRLAND_INSTANCE_SIGNATURE", "SWAYSOCK", "NIRI_SOCKET"];
    let named = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktops| {
        desktops
            .split(':')
            .any(|d| DESKTOPS.iter().any(|t| d.eq_ignore_ascii_case(t)))
    });
    named || SOCKETS.iter().any(|v| std::env::var_os(v).is_some())
}

#[cfg(not(target_os = "linux"))]
fn tiling_window_manager() -> bool {
    false
}

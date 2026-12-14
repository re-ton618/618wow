//! The Settings panel, which the Everything Bar's gear opens: the theme,
//! the default release channel, the sites addons are checked on, the
//! user's keys to the sites that want one, and the app's version with its
//! update check.

use nsh_base::SelectItem;
use nsh_core::{Checked, prelude::*};

use crate::{
    source::{Channel, Keys, SourceKind},
    store::Store,
    theme::{self, ActiveTheme},
    ui::{self, Tone},
};

const PANEL_WIDTH: Points = px(400.0);
/// A key row's `Save` cell.
const SAVE_WIDTH: Points = px(60.0);
/// The update check cell's inset.
const CELL_PADDING: Points = px(10.0);

/// The Settings panel, below the right end of `anchor`.
pub(super) fn panel(
    store: Store,
    anchor: &ElementRef,
    on_close: impl Fn() + Clone + 'static,
) -> Overlay {
    let body = view()
        .test_id("settings")
        .flex_col()
        .child(theme_row(store.theme))
        .child(channel_row(store))
        .child(sites_row(store))
        .child(key_row(
            store,
            "CurseForge",
            "API key (optional)",
            "curseforge-key",
            |keys| &mut keys.curseforge,
        ))
        .child(key_row(
            store,
            "GitHub",
            "Token (optional)",
            "github-token",
            |keys| &mut keys.github,
        ))
        .child(key_row(store, "Wago", "API key", "wago-key", |keys| {
            &mut keys.wago
        }))
        .child(version_row(store));
    ui::floating_panel(anchor, PANEL_WIDTH, "Settings", on_close, body)
}

/// The app's version, and the cell that asks for a newer one.
fn version_row(store: Store) -> View {
    ui::label_column_row("Version")
        .h(ui::ROW_HEIGHT + ui::EDGE)
        .border_t_1()
        .border_color(theme::BORDER)
        .child(text(env!("CARGO_PKG_VERSION")).flex_1().tabular_nums())
        .child(
            ui::button("Check for updates", Tone::Normal)
                .px(CELL_PADDING)
                .flex_none()
                .border_l_1()
                .border_color(theme::BORDER)
                .label("Check for a newer 618wow")
                .test_id("app-update")
                .on_press(move || store.check_app_update(false)),
        )
}

/// The channel of the addons that name none of their own.
fn channel_row(store: Store) -> View {
    let items: Vec<SelectItem> = Channel::ALL
        .iter()
        .map(|channel| SelectItem::new(channel.id(), channel.label()))
        .collect();
    let picker = ui::dropdown(
        move || items.clone(),
        move || SharedString::from(store.channel.get().id()),
        move || store.channel.get().label().to_owned(),
        move |id| {
            if let Some(channel) = Channel::of_id(id) {
                store.set_channel(channel);
            }
        },
        "Channel",
    );
    ui::label_column_row("Channel")
        .h(ui::ROW_HEIGHT + ui::EDGE)
        .border_t_1()
        .border_color(theme::BORDER)
        .child(picker)
}

/// The sites addons are checked and updated on, a cell each that turns
/// one on or off.
fn sites_row(store: Store) -> View {
    SourceKind::ALL.into_iter().fold(
        ui::label_column_row("Sites")
            .h(ui::ROW_HEIGHT + ui::EDGE)
            .border_t_1()
            .border_color(theme::BORDER),
        |row, kind| row.child(site_cell(store, kind)),
    )
}

/// The site `kind`'s cell of [`sites_row`]: checked while it is on.
fn site_cell(store: Store, kind: SourceKind) -> View {
    let on = move || store.keys.with(|keys| keys.on(kind));
    ui::button(
        move || {
            if on() {
                format!("✓ {}", kind.short())
            } else {
                kind.short().to_owned()
            }
        },
        Tone::Normal,
    )
    .flex_1()
    .min_w(px(0.0))
    .px(px(4.0))
    .justify_center()
    .border_l_1()
    .border_color(theme::BORDER)
    .role(AccessibilityRole::Checkbox)
    .accessibility_state(move || AccessibilityState {
        checked: Some(if on() { Checked::True } else { Checked::False }),
        ..Default::default()
    })
    .label(format!("Check addons on {}", kind.label()))
    .test_id(&format!("site-{}", kind.id()))
    .on_press(move || store.set_site(kind, !untracked(on)))
}

/// A key to a site: its masked field, and the cell that saves it while it
/// differs from the one saved. Return in the field saves it too.
fn key_row(
    store: Store,
    name: &'static str,
    placeholder: &'static str,
    id: &'static str,
    key: fn(&mut Keys) -> &mut String,
) -> View {
    let saved = move || {
        let mut keys = store.keys.get();
        std::mem::take(key(&mut keys))
    };
    let draft = signal(untracked(saved));
    let changed = move || draft.with(|draft| draft.trim().to_owned()) != saved();
    let save = move || {
        let mut keys = store.keys.get_untracked();
        *key(&mut keys) = draft.get_untracked();
        store.set_keys(keys);
    };
    ui::label_column_row(name)
        .h(ui::ROW_HEIGHT + ui::EDGE)
        .border_t_1()
        .border_color(theme::BORDER)
        .child(
            ui::text_field(draft)
                .masked(true)
                .flex_1()
                .h_full()
                .border_l_1()
                .border_color(theme::BORDER)
                .placeholder(placeholder)
                .label(format!("{name} {placeholder}"))
                .test_id(id)
                .on_submit(move |_: &str| save()),
        )
        .child(
            ui::button(
                move || if changed() { "Save" } else { "Saved" }.to_owned(),
                Tone::Accent,
            )
            .w(SAVE_WIDTH)
            .flex_none()
            .justify_center()
            .border_l_1()
            .border_color(theme::BORDER)
            .label(format!("Save the {name} key"))
            .test_id(&format!("{id}-save"))
            .disabled(move || !changed())
            .on_press(save),
        )
}

/// "Theme", then the previous theme button, a dropdown of every theme
/// showing the current one, and the next theme button. The buttons wrap
/// around at either end of the list.
fn theme_row(active: ActiveTheme) -> View {
    let items: Vec<SelectItem> = theme::all()
        .iter()
        .map(|theme| SelectItem::new(theme.id, theme.name.clone()))
        .collect();
    let picker = ui::dropdown(
        move || items.clone(),
        move || SharedString::from(active.get().id),
        move || active.get().name.clone(),
        move |id| active.select(id),
        "Theme",
    );
    ui::label_column_row("Theme")
        .child(step(active, -1, "‹", "Previous theme"))
        .child(picker)
        .child(step(active, 1, "›", "Next theme"))
}

/// A square button that switches `by` themes along the list.
fn step(active: ActiveTheme, by: isize, glyph: &'static str, label: &'static str) -> View {
    ui::button(glyph, Tone::Normal)
        .w(ui::ROW_HEIGHT)
        .flex_none()
        .justify_center()
        .border_l_1()
        .border_color(theme::BORDER)
        .label(label)
        .test_id(if by < 0 {
            "theme-previous"
        } else {
            "theme-next"
        })
        .on_press(move || active.step(by))
}

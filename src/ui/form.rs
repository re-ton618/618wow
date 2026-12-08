//! Settings rows and their controls: a row with a name column, and the
//! dropdown that fills the rest of one.

use nsh_base::{SelectItem, select};
use nsh_core::prelude::*;

use super::{CELL_PADDING, ROW_HEIGHT, TEXT_SIZE};
use crate::theme;

/// The name column of a [`label_column_row`].
const LABEL_COLUMN_WIDTH: Points = px(78.0);
/// A row of a dropdown's list, the list's inset, and its most height.
const ITEM_HEIGHT: Points = px(30.0);
const LIST_PADDING_Y: Points = px(4.0);
const LIST_MAX_HEIGHT: Points = px(320.0);
/// The room between a dropdown's value and its `▾`.
const TRIGGER_GAP: Points = px(6.0);

/// A settings row with its name in a fixed 78pt column, muted, and the
/// cells the caller adds right after it, each with its left edge, filling
/// the rest.
pub(crate) fn label_column_row(name: &'static str) -> View {
    view()
        .h(ROW_HEIGHT)
        .w_full()
        .flex_row()
        .items_center()
        .text_size(TEXT_SIZE)
        .child(
            view()
                .w(LABEL_COLUMN_WIDTH)
                .flex_none()
                .px(CELL_PADDING)
                .text_color(theme::TEXT_MUTED)
                .child(text(name).number_of_lines(1)),
        )
}

/// A dropdown filling the rest of a [`label_column_row`]: it shows `shown`,
/// lists `items` (as they are while it is open), marks the one whose id is
/// `value`, and calls `on_pick` with a picked id.
pub(crate) fn dropdown(
    items: impl Fn() -> Vec<SelectItem> + 'static,
    value: impl Fn() -> SharedString + 'static,
    shown: impl Fn() -> String + 'static,
    on_pick: impl Fn(&str) + 'static,
    label: &'static str,
) -> impl IntoElement {
    let trigger = view()
        .size_full()
        .flex()
        .items_center()
        .gap(TRIGGER_GAP)
        .px(CELL_PADDING)
        .text_color(theme::TEXT)
        .hover(|style| style.bg(theme::SURFACE))
        .active(|style| style.bg(theme::BORDER))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(text(shown).number_of_lines(1)),
        )
        .child(text("▾").text_color(theme::TEXT_FAINT));
    select_from(items, value, on_pick, label, trigger)
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .border_l_1()
        .border_color(theme::BORDER)
}

/// The select every dropdown is: `trigger` opens the list of `items`, the
/// one whose id is `value` marked, and a pick calls `on_pick`. Styled once
/// here, so every list in the app looks alike.
fn select_from(
    items: impl Fn() -> Vec<SelectItem> + 'static,
    value: impl Fn() -> SharedString + 'static,
    on_pick: impl Fn(&str) + 'static,
    label: &'static str,
    trigger: View,
) -> impl Styled + IntoElement {
    select()
        .items(items)
        .value(value)
        .on_change(move |id: &Option<SharedString>| {
            if let Some(id) = id {
                on_pick(id);
            }
        })
        .accessibility_label(label)
        .trigger(trigger)
        .popup_style(|style| {
            style
                .py(LIST_PADDING_Y)
                .max_h(LIST_MAX_HEIGHT)
                .bg(theme::PANEL)
                .border_1()
                .border_color(theme::BORDER)
                .text_color(theme::TEXT)
                .text_size(TEXT_SIZE)
        })
        .item_style(|style| style.h(ITEM_HEIGHT).px(CELL_PADDING).flex().items_center())
        // The rows' states are classes; every role is a Tailwind color.
        .item_class("focus:bg-surface selected:text-accent")
}

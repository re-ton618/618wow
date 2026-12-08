//! The pieces the shell's views share: a region and its header.

use nsh_core::prelude::*;

use crate::{theme, ui};

/// A header's title: inset 12.
const TITLE_PADDING: Points = px(12.0);

/// A top-level region: a box on the background with one line around it,
/// which holds a [`header`] over its body.
pub(super) fn region() -> View {
    view()
        .h_full()
        .flex_col()
        .bg(theme::BACKGROUND)
        .border_1()
        .border_color(theme::BORDER)
}

/// A region's header: a 32pt row of cells on the surface, and its bottom
/// line.
pub(super) fn header() -> View {
    view()
        .h(ui::HEADER_HEIGHT + ui::EDGE)
        .w_full()
        .flex_none()
        .flex_row()
        .bg(theme::SURFACE)
        .border_b_1()
        .border_color(theme::BORDER)
}

/// The title of a region without tabs: the header's first cell, which
/// takes the room its trailing cells leave and is cut to fit, the whole of
/// it in its tooltip.
pub(super) fn header_title(says: impl Fn() -> String + Copy + 'static) -> View {
    view()
        .h_full()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .items_center()
        .px(TITLE_PADDING)
        .text_color(theme::TEXT_MUTED)
        .tooltip(ui::hint(says))
        .child(text(says).flex_1().min_w(px(0.0)).truncate())
}

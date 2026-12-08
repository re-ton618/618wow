//! The app's icons: one family of line glyphs on a 24 × 24 grid, at one
//! stroke width with square ends, drawn in the text color of their cell.

use nsh_core::{element::ImageSrc, prelude::*};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Icon {
    Settings,
    /// Read again; check for updates.
    Refresh,
    Search,
    Minimize,
    Maximize,
    /// Back from maximized.
    Restore,
    Close,
}

impl Icon {
    fn paths(self) -> &'static str {
        match self {
            Self::Settings => {
                r#"<path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>"#
            }
            Self::Refresh => {
                r#"<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>"#
            }
            Self::Search => r#"<circle cx="11" cy="11" r="7"/><path d="m21 21-4.35-4.35"/>"#,
            Self::Minimize => r#"<path d="M5 12h14"/>"#,
            Self::Maximize => r#"<rect x="5" y="5" width="14" height="14"/>"#,
            Self::Restore => r#"<path d="M5 9h10v10H5z"/><path d="M9 9V5h10v10h-4"/>"#,
            Self::Close => r#"<path d="M18 6 6 18M6 6l12 12"/>"#,
        }
    }

    fn markup(self) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="square" stroke-linejoin="miter">{}</svg>"#,
            self.paths()
        )
    }

    /// The glyph, `size` points square, in its cell's text color.
    pub(crate) fn view(self, size: Points) -> Svg {
        svg(ImageSrc::svg_markup(&self.markup()))
            .w(size)
            .h(size)
            .flex_shrink_0()
    }
}

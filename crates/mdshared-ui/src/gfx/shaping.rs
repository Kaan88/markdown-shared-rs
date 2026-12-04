//! The font and layout contexts of a [`Gfx`], for a caller that shapes its own layouts
//! ([`crate::richtext::block`]) and so must use the same fonts as every other text of the window:
//! the system's families in a [`Gfx::new`], the test files in a [`Gfx::with_fonts`].
//!
//! Deliberately not here: shaping itself (the caller's) and any cache (the caller's).

use super::{Brush, Gfx, MONO_FAMILY, UI_FAMILY};
use parley::{FontContext, FontFamily, LayoutContext};

/// What a caller needs to build a parley layout the way `Gfx` builds its own.
pub(crate) struct Shaping<'a> {
    pub fonts: &'a mut FontContext,
    pub layouts: &'a mut LayoutContext<Brush>,
    /// The family list of [`Face::Ui`](super::Face::Ui).
    pub ui: FontFamily<'static>,
    /// The family list of [`Face::Mono`](super::Face::Mono).
    pub mono: FontFamily<'static>,
    /// The family strings of `ui` and `mono` when they are the system's, which the colour emoji
    /// runs are given as the family to fall back to; `None` under [`Gfx::with_fonts`], whose
    /// fonts have no emoji run.
    pub system: Option<(&'static str, &'static str)>,
}

impl Gfx {
    /// The contexts and family lists this window shapes with. Shaping through them leaves the
    /// window's own label cache alone.
    pub(crate) fn shaping(&mut self) -> Shaping<'_> {
        let (ui, mono, system) = match &self.fixed {
            Some(list) => (list.clone(), list.clone(), None),
            None => (
                FontFamily::from(UI_FAMILY),
                FontFamily::from(MONO_FAMILY),
                Some((UI_FAMILY, MONO_FAMILY)),
            ),
        };
        Shaping {
            fonts: &mut self.fonts,
            layouts: &mut self.layouts,
            ui,
            mono,
            system,
        }
    }
}

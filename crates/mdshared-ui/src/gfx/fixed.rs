//! [`Gfx::with_fonts`]: a `Gfx` that lays out every face with a fixed list of font files
//! ([`mdshared_text::FixedFonts`]) instead of the system's collection.
//!
//! What changes against [`Gfx::new`] is where a layout's fonts come from, and nothing else: the
//! painter, the glyph cache, the subpixel order, the layout cache and every drawing call are the
//! same. The fonts are the collection [`FixedFonts::font_context`] gives (the files' fonts, no
//! system font, no fallback, no generic family), and every face ([`Face::Ui`],
//! [`Face::Semibold`] and [`Face::Mono`] alike) asks for [`FixedFonts::families`], so a family
//! name installed on the machine, a script's fallback or the colour emoji families can never
//! draw a glyph. A character none of the files has is drawn as the `.notdef` of the first
//! family's font for the face's weight; [`FixedFonts::has_glyph`] with [`Face::weight`] says
//! beforehand where that will happen, so the caller can write the character another way.
//!
//! Deliberately not here: choosing the files (the caller's; the host takes them through
//! `Config::fonts`), a mixed mode in which some faces use the system's fonts, and changing the
//! fonts of a `Gfx` once made (make another).

#[cfg(doc)]
use super::Face;
use super::Gfx;
use mdshared_text::{FixedFonts, TextEngine};
use parley::LayoutContext;
use std::collections::HashMap;

impl Gfx {
    /// A `Gfx` that lays out every [`Face`] with the families of `fonts`, in the order of the
    /// files that brought them, and nothing else: no family list of names, no generic family at
    /// the end, no fallback by script or locale, no colour emoji run. A character none of them has
    /// is drawn as the `.notdef` of the first family's font for the face's weight (the first
    /// file's for [`Face::Ui`] and [`Face::Mono`] when the list starts with a regular file; the
    /// semibold file's for [`Face::Semibold`] when the family has one). [`Face::Mono`] uses the
    /// same list. [`shared_fonts`](mdshared_text::shared_fonts) is not called, so the system's
    /// fonts are not enumerated; the system's subpixel order is still read, as in
    /// [`Gfx::new`].
    ///
    /// Two things a caller that escapes what the fonts lack must know. [`Painter::text`] and
    /// [`Painter::elide`] shorten a line that does not fit by ending it in U+2026 (the ellipsis),
    /// a character the caller never passed: the fonts must have it, or the caller draws its
    /// lines unshortened (`max` infinite) and shortens them itself. The shortening cuts between
    /// characters, not clusters, so it can also split a letter from its combining mark or cut an
    /// escape such as `\u{65e5}` short. And a character drawable alone may not be drawable in a
    /// cluster ([`FixedFonts::has_glyph`] against [`FixedFonts::undrawn`]); escape by `undrawn`
    /// on the whole line.
    ///
    /// [`Painter::text`]: super::Painter::text
    /// [`Painter::elide`]: super::Painter::elide
    pub fn with_fonts(fonts: &FixedFonts) -> Gfx {
        let mut engine = TextEngine::new(2 << 20);
        engine.set_subpixel(crate::platform::subpixel_order());
        Gfx {
            context_id: Self::next_context_id(),
            fonts: fonts.font_context(),
            fixed: Some(fonts.families()),
            layouts: LayoutContext::new(),
            engine,
            cache: HashMap::new(),
            cache_text: 0,
            cache_old: HashMap::new(),
            icons: HashMap::new(),
            inks: HashMap::new(),
        }
    }
}

#[cfg(test)]
impl Gfx {
    /// The family names of this `Gfx`'s own font context, for tests that check where its fonts
    /// come from (a `FontContext::new()` would list the system's families here).
    pub(crate) fn family_names(&mut self) -> Vec<String> {
        self.fonts
            .collection
            .family_names()
            .map(str::to_string)
            .collect()
    }

    /// Sets the antialiasing of this `Gfx`'s glyphs (see [`TextEngine::set_subpixel`]), for tests
    /// whose pixels must not depend on the machine's own setting.
    pub(crate) fn set_subpixel(&mut self, subpixel: mdshared_text::Subpixel) {
        self.engine.set_subpixel(subpixel);
    }
}

#[cfg(test)]
#[path = "fixed_tests.rs"]
mod tests;

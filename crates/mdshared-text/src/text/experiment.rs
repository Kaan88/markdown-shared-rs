//! Rendering switches for the text-sharpness comparison sheet (`mdshared-ui`'s example
//! `text_sheet`, roadmap TS3 to TS5). They are hidden from the documentation and are not part of
//! the supported API: the owner compares the sheet's columns and decides, and a decided switch
//! becomes a real setting or the default. The default [`Experiment`] is today's rendering
//! exactly, and an engine that is never given one draws as before.
//!
//! Deliberately not here: the rounding of the font size (TS2), which changes the layout and is
//! the caller's (it lays out at a whole device size), and DirectWrite (TS6), which the example
//! draws itself.

/// What an engine does differently from today. Every field's default is "as today".
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Experiment {
    /// TS3: glyphs of a run whose device font size is under this are put on whole pixels (the
    /// pen's x rounded, X phase 0) instead of quarter pixels. 0 is off.
    pub whole_pixel_below: f32,
    /// TS4: which glyphs count as "small light text": a run under this device size whose brush
    /// is light (the mean of its three channels at least 128). 0 is off.
    pub light_below: f32,
    /// TS4, stem darkening: such glyphs' outlines are widened by this many device px
    /// horizontally (the glyph's left edge stays put on average: the widening is split between
    /// both sides). 0 is off.
    pub darken: f32,
    /// TS4, a separate gamma: such glyphs blend through a table of this gamma, with the
    /// contrast boost of the second number applied on any background (today's table boosts
    /// only dark text). `None` is off.
    pub light_blend: Option<(f32, f32)>,
    /// TS5: the gamma and contrast of the blend table for all text, in place of today's
    /// `(1.4, 0.5)`. `None` is today's.
    pub blend: Option<(f32, f32)>,
    /// TS5: ClearType's level, from 0 (greyscale) to 1 (the full subpixel mask): each channel of
    /// a subpixel mask is mixed toward the mean of the three. 1 is today's.
    pub cleartype_level: f32,
    /// TS5: the antialiasing mode to switch to, for an owner of an engine who cannot reach
    /// [`TextEngine::set_subpixel`](super::TextEngine::set_subpixel) (the painter's `Gfx`).
    /// `None` leaves the mode as it is.
    pub subpixel: Option<super::Subpixel>,
}

impl Default for Experiment {
    fn default() -> Experiment {
        Experiment {
            whole_pixel_below: 0.0,
            light_below: 0.0,
            darken: 0.0,
            light_blend: None,
            blend: None,
            cleartype_level: 1.0,
            subpixel: None,
        }
    }
}

impl Experiment {
    /// Whether a run of this device `size` and `brush` is small light text.
    pub(super) fn is_light_small(&self, size: f32, brush: [u8; 4]) -> bool {
        size < self.light_below
            && (u32::from(brush[0]) + u32::from(brush[1]) + u32::from(brush[2])) >= 3 * 128
    }

    /// The ClearType level, made safe: NaN is 1, anything else is clamped to 0..=1.
    pub(super) fn level(&self) -> f32 {
        if self.cleartype_level.is_nan() {
            1.0
        } else {
            self.cleartype_level.clamp(0.0, 1.0)
        }
    }

    /// The darkening width, made safe: not finite or negative is 0, and at most 2 px.
    pub(super) fn darken_px(&self) -> f32 {
        if self.darken.is_finite() {
            self.darken.clamp(0.0, 2.0)
        } else {
            0.0
        }
    }
}

/// A gamma and contrast made safe for the blend table: a gamma outside 0.5..=4 or a contrast
/// outside 0..=4 (or not finite) gives today's `(1.4, 0.5)`.
pub(super) fn sane_blend((gamma, contrast): (f32, f32)) -> (f32, f32) {
    if (0.5..=4.0).contains(&gamma) && (0.0..=4.0).contains(&contrast) {
        (gamma, contrast)
    } else {
        (1.4, 0.5)
    }
}

#[cfg(test)]
#[path = "experiment_tests.rs"]
mod tests;

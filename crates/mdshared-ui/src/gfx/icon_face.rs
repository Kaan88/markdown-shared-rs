//! A Windows icon font glyph painted in an application-supplied box and ink.
//! The text engine supplies the coverage. The painter snaps its placement, keeps it inside
//! the box and the current clip, and blends it like the toolkit's stock icons.
//! Deliberately not here: choosing an icon, switching faces between glyphs or installing fonts.

use super::{Gfx, Painter, Rect, Rgb};

impl Gfx {
    /// Which installed Windows icon family will be drawn by [`Painter::system_icon`]. Prefers
    /// Segoe Fluent Icons and tries Segoe MDL2 Assets when the first family is unavailable.
    /// Returns `None` off Windows, when neither face can be loaded, or when this painter's
    /// fonts come from [`Gfx::with_fonts`], which only uses the files the application names.
    pub fn system_icon_family(&self) -> Option<&'static str> {
        if self.fixed.is_some() {
            return None;
        }
        self.engine.system_icon_family()
    }

    /// Whether the selected [`system_icon_family`](Self::system_icon_family) has a glyph for
    /// `code`. Returns `false` for NUL (`'\0'`) or a missing glyph or family so the application
    /// can draw a stock [`glyph`](crate::glyph) icon instead.
    pub fn has_system_icon(&self, code: char) -> bool {
        self.fixed.is_none() && self.engine.has_system_icon(code)
    }
}

impl Painter<'_> {
    /// Draws one glyph of the installed Windows icon face in `color`, at `size` logical px.
    /// The glyph's visible ink is centred in `rect` to the nearest whole device pixel and
    /// uses a grayscale coverage mask. If the ink would overhang `rect`, it is rasterized at
    /// a smaller whole device size so it fits. The painter's current clip also applies.
    /// NUL, missing glyphs and families, empty or non-finite rectangles, and sizes that do not
    /// round to 1 through 256 device pixels draw nothing. Use [`Gfx::has_system_icon`] to
    /// choose a stock icon when the installed face has no glyph for this code point.
    pub fn system_icon(&mut self, code: char, size: f32, rect: Rect, color: Rgb) {
        if self.gfx.fixed.is_some()
            || !(self.scale.is_finite() && self.scale > 0.0 && rect.w > 0.0 && rect.h > 0.0)
        {
            return;
        }
        let [left, top, right, bottom] =
            [rect.x, rect.y, rect.right(), rect.bottom()].map(|v| v * self.scale);
        if ![left, top, right, bottom].into_iter().all(f32::is_finite) {
            return;
        }
        let x = |v: f32| (v.round() as i32).saturating_add(self.origin.0);
        let y = |v: f32| (v.round() as i32).saturating_add(self.origin.1);
        let (left, top, right, bottom) = (x(left), y(top), x(right), y(bottom));
        let clip = (
            left.max(self.clip.0),
            top.max(self.clip.1),
            right.min(self.clip.2),
            bottom.min(self.clip.3),
        );
        if clip.0 >= clip.2 || clip.1 >= clip.3 {
            return;
        }
        let box_width = (i64::from(right) - i64::from(left)) as f32;
        let box_height = (i64::from(bottom) - i64::from(top)) as f32;
        let mut device_size = (size * self.scale).round();
        // As `blit_icon_mask`: a layered painter keeps true alpha over a slot.
        let ink_over_chrome = self.ink_over_chrome || self.layered();
        while let Some((width, coverage)) = self.gfx.engine.system_icon_mask_dev(code, device_size)
        {
            let height = coverage.len() / width;
            let fit = (box_width / width as f32).min(box_height / height as f32);
            if fit >= 1.0 {
                Self::blit_icon_coverage(
                    self.bmp,
                    clip,
                    ink_over_chrome,
                    (
                        centered_start(left, right, width),
                        centered_start(top, bottom, height),
                    ),
                    (width, coverage),
                    color,
                );
                return;
            }
            // Ink can extend beyond the font's em square. Reduce the raster size in
            // proportion to the overhang and check again after hinting.
            device_size = smaller_device_size(device_size, fit);
        }
    }
}

/// The next whole device size when `fit` is below one. A size below one ends the draw.
fn smaller_device_size(size: f32, fit: f32) -> f32 {
    (size * fit).floor().min(size - 1.0)
}

/// Start of an ink extent, rounded toward the far edge on a tie. Use a wider integer for
/// the middle so even a rectangle that extends far outside the bitmap can be centred.
fn centered_start(first: i32, last: i32, extent: usize) -> i32 {
    let start = (i64::from(first) + i64::from(last) - extent as i64 + 1).div_euclid(2);
    start.clamp(i64::from(i32::MIN), i64::from(i32::MAX) - extent as i64) as i32
}

#[cfg(test)]
#[path = "icon_face_tests.rs"]
mod tests;

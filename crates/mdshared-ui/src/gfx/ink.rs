//! Text centred by what is seen: the ink of the glyphs, not the line box they are shaped in.
//!
//! A line box is as tall as the font says, and the letters sit in it wherever the font put
//! them: capitals sit low or high in it depending on the family, so a letter centred by its
//! line box looks off centre in a tile. [`Painter::text_ink_center`] instead draws the line
//! once into a small scratch bitmap, finds the box of the pixels that show, remembers it, and
//! places the line so the middle of that box is the middle of the rectangle. It needs no
//! metric of the font, so it is right for any family and for letters with tails (`Q`, `J`).
//!
//! Deliberately not here: eliding or wrapping (the caller clips), several lines, and any
//! other alignment. The one line is drawn as it is shaped.

use super::{Face, Gfx, Painter, Rect, Rgb};
use mdshared_text::Bitmap;
use std::hash::{Hash, Hasher};

/// The most boxes kept before the table is emptied. A box is four numbers; a window has a few
/// dozen avatars, so this is only a bound against text that changes at every call.
const MAX_INKS: usize = 2000;

/// The most pixels a scratch bitmap may have. A larger line has no measured ink and is not drawn.
const MAX_SCRATCH_PIXELS: usize = 4 << 20;

/// A pixel counts as ink when its three channels together differ from the white ground by more
/// than this (the rule of the DirectWrite tests).
const INK_THRESHOLD: i32 = 24;

/// The ink box of a line relative to its layout's origin, in device px: left, top, right and
/// bottom, the last two exclusive.
type InkBox = (i32, i32, i32, i32);

impl Gfx {
    /// The box of the pixels `text` shows when drawn at an integer origin, or `None` when it
    /// shows none (a space) or is too large to measure. Cached: a whole-pixel shift does not
    /// change the box and neither does the colour, so the key is the face, the device size and
    /// the text.
    fn ink_box(&mut self, face: Face, dsize: f32, text: &str) -> Option<InkBox> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (face, dsize.to_bits(), text).hash(&mut h);
        let k = h.finish();
        if let Some(found) = self.inks.get(&k) {
            return *found;
        }
        if self.inks.len() >= MAX_INKS {
            self.inks.clear();
        }
        let measured = self.measure_ink(face, dsize, text);
        self.inks.insert(k, measured);
        measured
    }

    fn measure_ink(&mut self, face: Face, dsize: f32, text: &str) -> Option<InkBox> {
        let layout = self.layout(face, dsize, [0, 0, 0], 0.0, text);
        // Room around the line for glyphs that overhang it.
        let pad = dsize.ceil() as i64 + 2;
        let w = i64::from(layout.width().ceil() as i32) + 2 * pad;
        let h = i64::from(layout.height().ceil() as i32) + 2 * pad;
        if w <= 0 || h <= 0 || (w * h) as usize > MAX_SCRATCH_PIXELS {
            return None;
        }
        let mut scratch = Bitmap::new(w as u32, h as u32);
        scratch.clear([255, 255, 255]);
        let whole = (0, 0, w as i32, h as i32);
        self.engine
            .draw_layout_clipped(&mut scratch, &layout, pad as f32, pad as f32, whole);
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let o = (y as usize * w as usize + x as usize) * 4;
                let d: i32 = scratch.pixels[o..o + 3]
                    .iter()
                    .map(|&c| (255 - i32::from(c)).abs())
                    .sum();
                if d > INK_THRESHOLD {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x + 1);
                    y1 = y1.max(y + 1);
                }
            }
        }
        let pad = pad as i32;
        (x0 < x1 && y0 < y1).then_some((x0 - pad, y0 - pad, x1 - pad, y1 - pad))
    }
}

impl Painter<'_> {
    /// One line of `text` in `c`, placed so the box of the pixels the glyphs show is centred on
    /// the centre of `r`, to the nearest whole device pixel on each axis. The line is not
    /// elided or wrapped; clip first ([`clip`](Self::clip)) where it may be wider than `r`.
    ///
    /// The painter places a line at whole device pixels, so a half-pixel error either way is the
    /// best that can be had; that is what this gives. It does not depend on any font metric,
    /// only on what the font draws, so it is the same fact for every family. The box is
    /// measured once for a face, size and text and then remembered, so drawing the same label
    /// each frame costs a lookup. Empty text, a size that is not a positive number, a
    /// rectangle that is not finite, text that shows no ink (a space) or a line too large to
    /// measure draws nothing.
    pub fn text_ink_center(&mut self, face: Face, size: f32, r: Rect, text: &str, c: Rgb) {
        let dsize = size * self.scale;
        let finite = [r.x, r.y, r.w, r.h, r.right(), r.bottom()]
            .iter()
            .all(|v| v.is_finite());
        if text.is_empty() || !(size.is_finite() && dsize.is_finite() && dsize > 0.0) || !finite {
            return;
        }
        let Some((ix0, iy0, ix1, iy1)) = self.gfx.ink_box(face, dsize, text) else {
            return;
        };
        let (x0, y0, x1, y1) = self.dev_rect(r);
        let ox = (x0 + x1 - (ix0 + ix1)).div_euclid(2);
        let oy = (y0 + y1 - (iy0 + iy1)).div_euclid(2);
        let layout = self.gfx.layout(face, dsize, [0, 0, 0], 0.0, text);
        self.gfx
            .engine
            .draw_layout_clipped_tinted(self.bmp, &layout, ox as f32, oy as f32, self.clip, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_is_measured_once_for_a_text_whatever_its_colour_or_place() {
        let mut gfx = Gfx::new();
        let mut bmp = Bitmap::new(80, 80);
        let r = Rect::new(10.0, 10.0, 40.0, 40.0);
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.text_ink_center(Face::Semibold, 18.0, r, "W", [0, 0, 0]);
            p.text_ink_center(Face::Semibold, 18.0, r, "W", [200, 0, 0]);
            p.text_ink_center(
                Face::Semibold,
                18.0,
                Rect::new(3.3, 9.9, 40.0, 40.0),
                "W",
                [0, 0, 0],
            );
        }
        assert_eq!(gfx.inks.len(), 1);
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.text_ink_center(Face::Semibold, 18.0, r, "Q", [0, 0, 0]);
            p.text_ink_center(Face::Semibold, 18.0, r, " ", [0, 0, 0]);
        }
        // A blank line is remembered as having no box, so it is not measured again either.
        assert_eq!(gfx.inks.len(), 3);
        assert_eq!(gfx.inks.values().filter(|b| b.is_none()).count(), 1);
        gfx.release_caches();
        assert!(gfx.inks.is_empty());
    }

    #[test]
    fn the_table_of_boxes_is_turned_over_when_it_is_full() {
        let mut gfx = Gfx::new();
        for i in 0..MAX_INKS + 5 {
            gfx.ink_box(Face::Ui, 12.0, &i.to_string());
        }
        assert!(gfx.inks.len() <= MAX_INKS);
    }
}

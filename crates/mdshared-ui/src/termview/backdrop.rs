//! The terminal's own background opacity, independent of the chrome's key and veil. Background
//! runs replace pixels with premultiplied colour before the ink is composited over them.

use crate::cover::luminance;
use crate::frost::avoid_mark;
use crate::gfx::{Painter, Rgb};
use mdshared_text::bitmap::blend_premultiplied;

/// How much of the terminal's default background to keep over the window backdrop. Pass this
/// to [`super::draw_screen_with_background`] or [`super::draw_rows_with_background`].
///
/// The result is already premultiplied. The toolkit's ordinary scrollbars (including animated
/// and horizontal variants) and [`Painter::text`] are not safe directly over those pixels.
/// Reserve an opaque gutter for a scrollbar or paint an opaque backing under the overlay,
/// including its antialiased edges, before drawing it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackgroundOpacity {
    requested: u8,
    pub(super) padding: bool,
}

impl BackgroundOpacity {
    /// Requests an opacity from 0 (all backdrop) to 1 (the original opaque drawing). Finite
    /// values outside that range are clamped; non-finite values give the original drawing.
    /// The renderer may raise the opacity of the whole screen so the scheme's foreground keeps
    /// 4.5:1, and lifts other ink rather than the background under it. Padding stays opaque.
    pub fn new(opacity: f32) -> Self {
        let requested = if opacity.is_finite() {
            (opacity.clamp(0.0, 1.0) * 255.0).round() as u8
        } else {
            255
        };
        Self {
            requested: avoid_mark(requested),
            padding: false,
        }
    }

    /// Makes the slack at the right and bottom of the grid use the same opacity as a blank
    /// default cell when `on` is true. There is no change to hit testing or layout.
    pub fn with_padding(mut self, on: bool) -> Self {
        self.padding = on;
        self
    }

    pub(super) fn active(self, p: &Painter) -> Option<Self> {
        (self.requested < 255 && p.frost_key().is_some()).then_some(self)
    }

    /// The one alpha for the default background and every explicit background near it: the requested value,
    /// raised only as far as the scheme's own foreground needs to keep 4.5:1 over any desktop.
    pub(super) fn for_screen(self, background: Rgb, foreground: Rgb) -> u8 {
        if worst_contrast(background, self.requested, foreground) >= 4.5 {
            return self.requested;
        }
        // A scheme whose foreground fails even when opaque keeps its original drawing.
        if worst_contrast(background, 255, foreground) < 4.5 {
            return 255;
        }
        let (mut low, mut high) = (self.requested + 1, 255);
        while low < high {
            let mid = low + (high - low) / 2;
            if worst_contrast(background, mid, foreground) >= 4.5 {
                high = mid;
            } else {
                low = mid + 1;
            }
        }
        avoid_mark(low)
    }
}

/// The ink to draw over `background` kept at `alpha`. The backdrop stays even; the ink moves
/// instead, towards white over a darker background or black over a lighter one, until its
/// contrast against the least favourable desktop reaches its target. Ink that had 4.5:1 over
/// the opaque background keeps 4.5:1. Dim ink, below 4.5:1 when opaque, is aimed at 3:1 (or its
/// opaque contrast, if lower) so it stays dimmer than the foreground. Ink that cannot reach its
/// target ends at white or black; [`explicit_alpha`] keeps that from happening on an explicit
/// background.
pub(super) fn lift_ink(background: Rgb, alpha: u8, ink: Rgb) -> Rgb {
    let opaque = worst_contrast(background, 255, ink);
    let target = if opaque >= 4.5 { 4.5 } else { opaque.min(DIM) };
    if worst_contrast(background, alpha, ink) >= target {
        return ink;
    }
    let end = if luminance(ink) >= luminance(background) {
        255
    } else {
        0
    };
    let mix =
        |t: u16| ink.map(|c| (i32::from(c) + (end - i32::from(c)) * i32::from(t) / 255) as u8);
    let (mut low, mut high) = (1u16, 255u16);
    while low < high {
        let mid = (low + high) / 2;
        if worst_contrast(background, alpha, mix(mid)) >= target {
            high = mid;
        } else {
            low = mid + 1;
        }
    }
    mix(low)
}

/// The alpha for an explicit `background` under `ink`: the screen's `alpha` when the ink,
/// lifted all the way, can reach its target there, otherwise the least alpha at which it can
/// (opaque if none). A bar close to the scheme's background stays even with the screen; a
/// contrasting one (a light status bar under a dark scheme) rises instead of losing its text.
pub(super) fn explicit_alpha(background: Rgb, alpha: u8, ink: Rgb) -> u8 {
    let opaque = worst_contrast(background, 255, ink);
    let target = if opaque >= 4.5 { 4.5 } else { opaque.min(DIM) };
    let end = if luminance(ink) >= luminance(background) {
        [255; 3]
    } else {
        [0; 3]
    };
    if worst_contrast(background, alpha, end) >= target {
        return alpha;
    }
    let (mut low, mut high) = (alpha + 1, 255);
    while low < high {
        let mid = low + (high - low) / 2;
        if worst_contrast(background, mid, end) >= target {
            high = mid;
        } else {
            low = mid + 1;
        }
    }
    avoid_mark(low)
}

/// The contrast dim ink is lifted to: WCAG's minimum for large text and interface parts.
const DIM: f32 = 3.0;

/// The contrast of `ink` against the least favourable desktop under `background` at `alpha`.
/// Black and white bound each channel and therefore the luminance of any desktop. Check the
/// nearer end: if the interval contains the ink, some intermediate desktop matches it.
fn worst_contrast(background: Rgb, alpha: u8, ink: Rgb) -> f32 {
    let ink = luminance(ink) + 0.05;
    let lo = background.map(|c| premul(c, alpha));
    let hi = lo.map(|c| c + (255 - alpha));
    let (lo, hi) = (luminance(lo) + 0.05, luminance(hi) + 0.05);
    (ink / hi).max(lo / ink).max(1.0)
}

fn premul(channel: u8, alpha: u8) -> u8 {
    ((u16::from(channel) * u16::from(alpha) + 127) / 255) as u8
}

/// Replaces an already clipped device rectangle instead of stacking on last frame's alpha.
pub(super) fn replace(p: &mut Painter, rect: (i32, i32, i32, i32), [r, g, b]: Rgb, alpha: u8) {
    let pixel = [premul(b, alpha), premul(g, alpha), premul(r, alpha), alpha];
    for row in rows(p, rect) {
        for px in row.as_chunks_mut::<4>().0 {
            *px = pixel;
        }
    }
}

/// Blends a partly covered box-drawing piece. On opaque pixels keep the painter's exact
/// rounding; on translucent pixels the source covers RGB and alpha together.
pub(super) fn blend_piece(p: &mut Painter, rect: (i32, i32, i32, i32), rgb: Rgb, alpha: f32) {
    let coverage = (alpha * 255.0).round() as u8;
    let opaque = (alpha * 256.0) as u32;
    for row in rows(p, rect) {
        for px in row.as_chunks_mut::<4>().0 {
            if px[3] == 255 {
                for (d, s) in px.iter_mut().zip(rgb.into_iter().rev()) {
                    *d = ((u32::from(s) * opaque + u32::from(*d) * (256 - opaque)) >> 8) as u8;
                }
            } else {
                blend_premultiplied(px, rgb, coverage);
            }
        }
    }
}

fn rows<'a>(
    p: &'a mut Painter,
    (x0, y0, x1, y1): (i32, i32, i32, i32),
) -> impl Iterator<Item = &'a mut [u8]> {
    let width = p.bmp.width as i32;
    let (x0, x1) = (x0.clamp(0, width), x1.clamp(0, width));
    let stride = p.bmp.width.max(1) as usize * 4;
    p.bmp
        .pixels
        .chunks_exact_mut(stride)
        .take(y1.max(0) as usize)
        .skip(y0.max(0) as usize)
        .map(move |row| &mut row[x0 as usize * 4..x1.max(x0) as usize * 4])
}

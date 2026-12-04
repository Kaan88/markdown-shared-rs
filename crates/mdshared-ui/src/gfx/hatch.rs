//! Hatch fills and dashed lines for the painter: diagonal stripes inside a rounded rectangle
//! ([`Painter::hatch`]), a dashed line along a path ([`Painter::stroke_path_dashed`]) and a
//! dashed frame ([`Painter::frame_dashed`]). A hatch marks a part as an estimate or as weak
//! evidence; a dashed frame marks a place something may be dropped.
//!
//! The caller owns the colours, the base fill and the decision to draw. This module only
//! draws what it is told.
//!
//! Deliberately not here: free angles (stripes are on whole device pixels, which is exact only
//! at 45 degrees, so a hatch is [rising](Hatch::rising) or falling and nothing between);
//! antialiased stripe edges; a base fill under the stripes (draw the tint with
//! [`Painter::rbox`] first, so the hatch is only ever the stripes); and any knowledge of the
//! palette (the high-contrast rule is [`crate::tokens::hatch_ink`]).

use super::shapes::corner_cover;
use super::{Painter, Rect, Rgb};

/// The look of a hatch: the colour, how opaque, how far apart the stripes are and how thick.
///
/// Build one with [`Hatch::new`] and the builder methods; the type is `non_exhaustive`, so
/// later looks can add a field without breaking a caller. The defaults are the Purge mockup's
/// hatched tile: the whole ink, stripes 7 logical px apart and 1.5 thick, rising to the right.
///
/// `pitch` and `stroke` are logical px measured across the stripes, as CSS measures a
/// `repeating-linear-gradient`, so the mockup's 7/1.5, 6/2 and 5/2 carry over unchanged. The
/// painter turns them into a run along a row of device px, where the stripes are cut:
///
/// - `P = round(pitch * scale * sqrt(2))`, at least 2;
/// - `S = round(stroke * scale * sqrt(2))`, at least 1 and at most `P - 1`.
///
/// A stripe is therefore always `S` device px wide along a row and there is always a gap.
#[non_exhaustive]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hatch {
    /// The colour of the stripes.
    pub ink: Rgb,
    /// How opaque the stripes are, 0 to 1. A value above 1 is 1; zero, below zero, NaN or
    /// infinite draws nothing.
    pub alpha: f32,
    /// Logical px from one stripe to the next, measured across the stripes.
    pub pitch: f32,
    /// Logical px thickness of a stripe, measured across the stripes.
    pub stroke: f32,
    /// Whether the stripes rise to the right (`/`, the default) or fall (`\`).
    pub rising: bool,
}

impl Hatch {
    /// A hatch of `ink`, whole ink, pitch 7, stroke 1.5, rising.
    pub const fn new(ink: Rgb) -> Hatch {
        Hatch {
            ink,
            alpha: 1.0,
            pitch: 7.0,
            stroke: 1.5,
            rising: true,
        }
    }

    /// The same hatch at another opacity.
    pub const fn alpha(mut self, alpha: f32) -> Hatch {
        self.alpha = alpha;
        self
    }

    /// The same hatch with the stripes another distance apart, in logical px across them.
    pub const fn pitch(mut self, pitch: f32) -> Hatch {
        self.pitch = pitch;
        self
    }

    /// The same hatch with another stripe thickness, in logical px across the stripe.
    pub const fn stroke(mut self, stroke: f32) -> Hatch {
        self.stroke = stroke;
        self
    }

    /// The same hatch rising to the right (`true`) or falling (`false`).
    pub const fn rising(mut self, rising: bool) -> Hatch {
        self.rising = rising;
        self
    }
}

/// The most a device length from a caller is allowed to be, so a rounding to `i32` is exact.
const MOST: f32 = (1 << 20) as f32;

/// The distance between device edges, without overflowing at the coordinate limits.
pub(super) fn extent(lo: i32, hi: i32) -> i64 {
    i64::from(hi) - i64::from(lo)
}

impl Painter<'_> {
    /// Stripes inside the rounded rectangle `r` (corner `radius` in logical px), in the look
    /// `h`. It draws no base fill: draw the tint with [`rbox`](Self::rbox) first.
    ///
    /// The stripes are on whole device pixels, not antialiased, so they look the same at
    /// every scale and the pitch is the same number of device px along every row (see
    /// [`Hatch`] for the conversion). The corners are antialiased as [`rbox`](Self::rbox)'s
    /// are: a stripe pixel at a rounded corner is blended by how much of it the corner covers.
    ///
    /// The pattern is anchored to the painter's origin, not to the rectangle: two hatches that
    /// touch join up into one set of stripes, a rectangle that grows does not make its stripes
    /// swim, and a [`offset`](Self::offset) slides the stripes along with what is drawn. A
    /// `Picture` or a child window drawn into a bitmap of its own starts its own pattern, and
    /// content scrolled by changing its logical coordinates (instead of `offset`) slides under a
    /// pattern that stays still.
    ///
    /// A pitch, stroke or alpha that is not a number, an infinite one, one at or below zero,
    /// a radius that is not a number or an empty rectangle draws nothing.
    pub fn hatch(&mut self, r: Rect, radius: f32, h: Hatch) {
        let (x0, y0, x1, y1) = self.dev_rect(r);
        let good = |v: f32| v.is_finite() && v > 0.0;
        if x1 <= x0 || y1 <= y0 || radius.is_nan() {
            return;
        }
        if !good(h.alpha) || !good(h.pitch) || !good(h.stroke) {
            return;
        }
        let alpha = h.alpha.min(1.0);
        let along = |v: f32| {
            (v * self.scale * std::f32::consts::SQRT_2)
                .round()
                .min(MOST) as i32
        };
        let pitch = along(h.pitch).max(2);
        let stroke = along(h.stroke).clamp(1, pitch - 1);
        let rad = (radius * self.scale)
            .min(extent(x0, x1) as f32 / 2.0)
            .min(extent(y0, y1) as f32 / 2.0)
            .max(0.0);
        let band = rad.ceil() as i32;
        let (ox, oy) = self.origin;
        let (lo, hi) = (x0.max(self.clip.0), x1.min(self.clip.2));
        for y in y0.max(self.clip.1)..y1.min(self.clip.3) {
            let rim = rad > 0.0
                && (i64::from(y) < i64::from(y0) + i64::from(band)
                    || i64::from(y) >= i64::from(y1) - i64::from(band));
            // The phase of the pattern at x = 0 on this row, from the origin.
            let dy = y as i64 - oy as i64;
            let base = if h.rising {
                dy - ox as i64
            } else {
                -dy - ox as i64
            };
            // Where the stripe at the left of `lo` starts: `u = x + base`, inked in its first
            // `stroke` px of every `pitch`.
            let phase = (lo as i64 + base).rem_euclid(pitch as i64) as i32;
            let mut start = lo - phase;
            while start < hi {
                let (a, b) = (start.max(lo), (start + stroke).min(hi));
                if a < b {
                    if rim {
                        for x in a..b {
                            let cover = corner_cover(x, y, (x0, y0, x1, y1), rad);
                            self.span(y, x, x + 1, h.ink, alpha * cover);
                        }
                    } else {
                        self.span(y, a, b, h.ink, alpha);
                    }
                }
                start += pitch;
            }
        }
    }

    /// A dashed line along `path`, `width` logical px thick, with `dash` and `gap` logical px
    /// of line and of nothing in turn, in colour `c` at `alpha`.
    ///
    /// The ends of a dash are flat (butt) and the corners round: a round end would eat into
    /// the gap and shorten it by a whole width. The path is moved to device pixels first and
    /// dashed there, so a dash and a gap under one logical px still work at a scale above 1;
    /// the line is solid only when every dash, or every gap, is under one *device* px (the
    /// rasterizer's rule). A `gap` of zero or less is a solid line. A width, a dash or an
    /// alpha that is not a number, infinite or at or below zero, or a gap that is not a
    /// number or is infinite, draws nothing.
    pub fn stroke_path_dashed(
        &mut self,
        path: &super::Path,
        width: f32,
        dash: f32,
        gap: f32,
        c: Rgb,
        alpha: f32,
    ) {
        let good = |v: f32| v.is_finite() && v > 0.0;
        if !good(width) || !good(dash) || !gap.is_finite() || !good(alpha) {
            return;
        }
        let s = self.scale;
        self.dashed_dev(path, width * s, dash * s, gap * s, c, alpha.min(1.0));
    }

    /// A dashed frame inside `r`, `width` logical px thick (at least one device px), with
    /// rounded corners of `radius`, in an opaque `c`.
    ///
    /// The frame stays inside `r`: its outer edge is the snapped edge of the rectangle, as
    /// [`frame`](Self::frame)'s is, and the line is laid on whole device pixels so its edges are
    /// sharp. The dashes are fitted to the frame: a whole number of dash-and-gap pairs is made
    /// to fit round it, each pair the asked length to within a fraction, so the spacing is even
    /// and no dash is cut short at the start. While `r` is resized the dashes stretch a little
    /// and the count steps now and then; nothing flickers. The corners are cubic curves, a hair
    /// shorter than true arcs, so the spacing is even to within a device px.
    ///
    /// A width or a dash that is not a number, infinite or at or below zero, a gap that is
    /// not a number or infinite, a radius that is not a number, a rectangle with a side that is
    /// not finite, one too small for the line or one over a million device px wide draws nothing. A `gap` of zero or less is a solid frame.
    pub fn frame_dashed(&mut self, r: Rect, radius: f32, width: f32, dash: f32, gap: f32, c: Rgb) {
        let good = |v: f32| v.is_finite() && v > 0.0;
        if !good(width) || !good(dash) || !gap.is_finite() || radius.is_nan() {
            return;
        }
        if ![r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) {
            return;
        }
        let (x0, y0, x1, y1) = self.dev_rect(r);
        let s = self.scale;
        let w = ((width * s).round().min(MOST) as i32).max(1);
        let half = w as f32 / 2.0;
        // The centre line of the stroke, in device px.
        let (cw, ch) = (
            (extent(x0, x1) - i64::from(w)) as f32,
            (extent(y0, y1) - i64::from(w)) as f32,
        );
        // A frame wider than any bitmap would only make zeno cut an endless path.
        if cw <= 0.0 || ch <= 0.0 || cw > MOST || ch > MOST {
            return;
        }
        let rad = (radius.max(0.0) * s - half)
            .min(cw / 2.0)
            .min(ch / 2.0)
            .max(0.0);
        let (ox, oy) = self.origin;
        let centre = Rect::new(
            (x0 as f32 + half - ox as f32) / s,
            (y0 as f32 + half - oy as f32) / s,
            cw / s,
            ch / s,
        );
        let path = crate::focus::rounded_rect(centre, rad / s);
        let (dash_dev, gap_dev) = if gap <= 0.0 {
            (dash * s, 0.0)
        } else {
            let length = 2.0 * (cw + ch) - (8.0 - 2.0 * std::f32::consts::PI) * rad;
            let pair = (dash + gap) * s;
            let n = (length / pair).round().max(1.0);
            let k = length / (n * pair);
            (dash * s * k, gap * s * k)
        };
        self.dashed_dev(&path, w as f32, dash_dev, gap_dev, c, 1.0);
    }

    /// Strokes `path` with flat ends, round corners and dashes, all three lengths in device
    /// px. A `gap` of zero or less draws one unbroken line.
    fn dashed_dev(
        &mut self,
        path: &super::Path,
        width: f32,
        dash: f32,
        gap: f32,
        c: Rgb,
        alpha: f32,
    ) {
        let lengths = [dash, gap];
        let mut stroke = zeno::Stroke::new(width);
        // `scale(false)`: the path is moved to device px first, and the width and dashes stay
        // in device px. Otherwise they would be measured in the path's own units.
        stroke
            .cap(zeno::Cap::Butt)
            .join(zeno::Join::Round)
            .scale(false);
        if gap > 0.0 {
            stroke.dash(&lengths, 0.0);
        }
        self.draw_path(path, stroke, c, alpha);
    }
}

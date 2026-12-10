//! Soft drop shadows as a web page's `box-shadow` draws them: the box, moved, blurred by a
//! Gaussian whose deviation is half the blur, darkening only what lies outside the box. A
//! shadow has one or more layers ([`Shade`]), each `dx dy blur alpha` as CSS writes them, so a
//! look designed in a browser can be drawn here as it was seen there.
//!
//! [`Painter::soft_shadow`] works the blur out exactly, not with stacked boxes: a box's
//! blur is the product of two error functions, one across and one down, and a rounded corner
//! takes away the blur of the little piece the curve cuts off the square corner, summed over
//! a few strips of it. Everything a row or a column shares is computed once for it, so each
//! pixel costs a few multiplications per layer and is blended once, rounded to the nearest
//! value: a shadow never sinks a dark page to black the way many faint boxes, each rounded
//! down, do.
//!
//! The pixels inside the box are not touched, as CSS leaves them, and that is also where most
//! of a large card's area is: the caller draws the box over it next. A pixel the box's rounded
//! corner covers in part gets the shadow for the part it leaves.
//!
//! Deliberately not here: a spread, and inset shadows. A coloured shadow is
//! [`Painter::soft_shadow_tinted`]. [`Painter::shadow_with`] and the shadows of the existing
//! widgets are unchanged; a widget draws this shadow only when its caller asks (`menu::Look::soft_shadow`,
//! `settings::Style`).

use super::{Painter, Rect, Rgb};

/// One layer of a soft shadow, in logical px: what CSS writes as
/// `box-shadow: <dx> <dy> <blur> rgb(0 0 0 / <alpha>)`. The blur is CSS's: the Gaussian's
/// standard deviation is half of it, and the shadow fades out about one and a half blurs
/// from the box's edge. `alpha` is the darkness of the shadow where it is whole, 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shade {
    pub dx: f32,
    pub dy: f32,
    pub blur: f32,
    pub alpha: f32,
}

impl Shade {
    pub const fn new(dx: f32, dy: f32, blur: f32, alpha: f32) -> Shade {
        Shade {
            dx,
            dy,
            blur,
            alpha,
        }
    }

    /// A popup's shadow (a menu, a dialog card): a wide one well below the box and a tight one
    /// just under it, `0 8px 24px 55%, 0 2px 6px 35%`. At strength 1 it is the darkest the
    /// popup should cast; a look's shadow setting scales it.
    pub const POPUP: [Shade; 2] = [
        Shade::new(0.0, 8.0, 24.0, 0.55),
        Shade::new(0.0, 2.0, 6.0, 0.35),
    ];

    /// The shadow of a control a menu hangs from ([`crate::menu::join_under`]): `0 2px 10px 45%`.
    pub const TAB: [Shade; 1] = [Shade::new(0.0, 2.0, 10.0, 0.45)];
}

/// What a shadow's strength is multiplied by on a light palette: a black shadow shows more on
/// a light page, so the same look casts it under half as dark there.
pub const LIGHT_SHADOW: f32 = 0.45;

/// The largest blur and offset a layer is drawn with, in logical px; a larger one is taken as
/// this, so a hand-edited look cannot make a shadow cover the screen.
const MAX_REACH: f32 = 200.0;

/// How far a layer is drawn past its box, in standard deviations: beyond it a layer of alpha 1
/// darkens by under 0.4 of 255.
const SIGMAS: f32 = 3.0;

/// The most strips a rounded corner is cut into.
const MAX_STRIPS: usize = 48;

/// How many strips a corner of `rad` device px is cut into under a blur of deviation `sigma`:
/// one for each half deviation of its curve (strips are spaced evenly round the curve, not down
/// it), as the blur smooths away a step much finer than itself. A popup's wide layer at 150%
/// (18 px corners, a deviation of 18) takes four; strips a pixel high took eighteen whatever
/// the blur. The shadow stays within half a level of 255 of the corner cut finely
/// (`coarse_strips_cost_under_half_a_level`).
fn strips_for(rad: f32, sigma: f32) -> usize {
    if rad > 0.0 {
        ((std::f32::consts::PI * rad / sigma).ceil() as usize).clamp(1, MAX_STRIPS)
    } else {
        0
    }
}

/// Everything [`Painter::soft_shadow`] with these layers can touch around `r`, in logical px:
/// for the damage rectangle of something that fades or moves with its shadow. An empty
/// rectangle at `r` when no layer draws.
pub fn soft_bounds(r: Rect, layers: &[Shade]) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (r.x, r.y, r.right(), r.bottom());
    for s in layers.iter().filter_map(|s| s.sane()) {
        let reach = s.blur / 2.0 * SIGMAS + 1.0;
        x0 = x0.min(r.x + s.dx - reach);
        y0 = y0.min(r.y + s.dy - reach);
        x1 = x1.max(r.right() + s.dx + reach);
        y1 = y1.max(r.bottom() + s.dy + reach);
    }
    let (x0, y0) = (x0.floor(), y0.floor());
    Rect::new(x0, y0, x1.ceil() - x0, y1.ceil() - y0)
}

impl Shade {
    /// The layer with its blur and offsets held to [`MAX_REACH`], or None when it draws
    /// nothing: a number that is not finite, or an alpha of 0 or less.
    fn sane(self) -> Option<Shade> {
        let finite = [self.dx, self.dy, self.blur, self.alpha]
            .iter()
            .all(|v| v.is_finite());
        if !finite || self.alpha <= 0.0 {
            return None;
        }
        Some(Shade {
            dx: self.dx.clamp(-MAX_REACH, MAX_REACH),
            dy: self.dy.clamp(-MAX_REACH, MAX_REACH),
            blur: self.blur.clamp(0.0, MAX_REACH),
            alpha: self.alpha.min(1.0),
        })
    }
}

/// The standard normal distribution's cumulative function, within 2e-7 (Abramowitz and Stegun's
/// 7.1.26 for the error function). 0 below -6 and 1 above 6.
fn phi(t: f32) -> f32 {
    if t <= -6.0 {
        return 0.0;
    }
    if t >= 6.0 {
        return 1.0;
    }
    let z = t.abs() * std::f32::consts::FRAC_1_SQRT_2;
    let u = 1.0 / (1.0 + 0.327_591_1 * z);
    let poly = ((((1.061_405_4 * u - 1.453_152) * u + 1.421_413_8) * u - 0.284_496_74) * u
        + 0.254_829_6)
        * u;
    let erf = 1.0 - poly * (-z * z).exp();
    if t < 0.0 {
        0.5 * (1.0 - erf)
    } else {
        0.5 * (1.0 + erf)
    }
}

/// One layer worked out for the columns and rows of the area drawn: its blur across each
/// column and down each row, and for its rounded corners, each strip's share of each.
struct Layer {
    alpha: f32,
    /// The blur across, per column: how much of a column's Gaussian falls between the box's
    /// sides.
    across: Vec<f32>,
    /// The same down, per row.
    down: Vec<f32>,
    /// Strips each corner is cut into; 0 for a square box.
    strips: usize,
    /// Per column, `strips` values: how much of the column's Gaussian falls on the part of
    /// each strip the curve cuts off, at the left corner and the right one together.
    cut_across: Vec<f32>,
    /// Per row, `strips` values: how much of the row's Gaussian falls on each strip's height,
    /// at the top corners and the bottom ones together.
    cut_down: Vec<f32>,
    /// Per column and per row, whether any strip there counts.
    cut_col: Vec<bool>,
    cut_row: Vec<bool>,
}

/// The area a corner of radius `rad` leaves outside its curve between `lo` and `hi` into the
/// corner (0 at the box's top or bottom edge, `rad` where the curve meets the side): the integral
/// of the notch's width, `rad - sqrt(rad^2 - (rad - t)^2)`, from `lo` to `hi`.
fn notch(rad: f32, lo: f32, hi: f32) -> f32 {
    // The integral of sqrt(rad^2 - u^2) du.
    let g = |u: f32| {
        let u = u.clamp(-rad, rad);
        (u * (rad * rad - u * u).max(0.0).sqrt() + rad * rad * (u / rad).asin()) / 2.0
    };
    (rad * (hi - lo) - (g(rad - lo) - g(rad - hi))).max(0.0)
}

/// Below this a strip's share is left out.
const NEGLIGIBLE: f32 = 1e-5;

impl Layer {
    /// The layer for the box `(x0, y0, x1, y1)` (device px, already moved) with corners of
    /// `rad` device px and a deviation of `sigma`, over columns from `cx0` and rows from `cy0`.
    #[allow(clippy::too_many_arguments)] // a box, a blur and an area: no natural grouping
    fn new(
        alpha: f32,
        b: (f32, f32, f32, f32),
        rad: f32,
        sigma: f32,
        cx0: i32,
        cols: usize,
        cy0: i32,
        rows: usize,
    ) -> Layer {
        let strips = strips_for(rad, sigma);
        Layer::with_strips(alpha, b, rad, sigma, (cx0, cols, cy0, rows), strips)
    }

    /// [`Layer::new`] with the corners cut into `strips` strips (none for square corners).
    fn with_strips(
        alpha: f32,
        (x0, y0, x1, y1): (f32, f32, f32, f32),
        rad: f32,
        sigma: f32,
        (cx0, cols, cy0, rows): (i32, usize, i32, usize),
        strips: usize,
    ) -> Layer {
        let at = |v: i32, i: usize| (v + i as i32) as f32 + 0.5;
        let across: Vec<f32> = (0..cols)
            .map(|c| {
                let x = at(cx0, c);
                phi((x1 - x) / sigma) - phi((x0 - x) / sigma)
            })
            .collect();
        let down: Vec<f32> = (0..rows)
            .map(|r| {
                let y = at(cy0, r);
                phi((y1 - y) / sigma) - phi((y0 - y) / sigma)
            })
            .collect();
        // The corner the curve cuts off, as strips across: strip k lies from `lo` to `hi` into
        // the corner from the box's top (or bottom), and is cut `cut` deep at the box's side,
        // the notch's own width averaged over the strip, so each strip takes off exactly the
        // area the curve leaves in it. The strips take equal turns of the curve, so they are
        // thin where it runs nearly level, along the box's edge, and deep where it runs down.
        let strips = if rad > 0.0 { strips } else { 0 };
        let step = std::f32::consts::FRAC_PI_2 / strips.max(1) as f32;
        let depth = |k: usize| rad * (1.0 - (k as f32 * step).cos());
        let cuts: Vec<(f32, f32, f32)> = (0..strips)
            .map(|k| {
                let (lo, hi) = (depth(k), if k + 1 == strips { rad } else { depth(k + 1) });
                let cut = if hi > lo {
                    notch(rad, lo, hi) / (hi - lo)
                } else {
                    0.0
                };
                (lo, hi, cut)
            })
            .collect();
        let mut cut_across = vec![0.0; cols * strips];
        let mut cut_col = vec![false; cols];
        // Past six deviations from a corner's columns (or rows) a strip's share is 0.
        let far = 6.0 * sigma + rad;
        for c in 0..cols {
            let x = at(cx0, c);
            if strips == 0 || ((x - x0).abs() > far && (x - x1).abs() > far) {
                continue;
            }
            let mut any = false;
            for (k, &(_, _, cut)) in cuts.iter().enumerate() {
                let left = phi((x0 + cut - x) / sigma) - phi((x0 - x) / sigma);
                let right = phi((x1 - x) / sigma) - phi((x1 - cut - x) / sigma);
                let v = left + right;
                any |= v > NEGLIGIBLE;
                cut_across[c * strips + k] = v;
            }
            cut_col[c] = any;
        }
        let mut cut_down = vec![0.0; rows * strips];
        let mut cut_row = vec![false; rows];
        for r in 0..rows {
            let y = at(cy0, r);
            if strips == 0 || ((y - y0).abs() > far && (y - y1).abs() > far) {
                continue;
            }
            let mut any = false;
            for (k, &(lo, hi, _)) in cuts.iter().enumerate() {
                let band = |a: f32, b: f32| phi((b - y) / sigma) - phi((a - y) / sigma);
                let v = band(y0 + lo, y0 + hi) + band(y1 - hi, y1 - lo);
                any |= v > NEGLIGIBLE;
                cut_down[r * strips + k] = v;
            }
            cut_row[r] = any;
        }
        Layer {
            alpha,
            across,
            down,
            strips,
            cut_across,
            cut_down,
            cut_col,
            cut_row,
        }
    }

    /// How much of the blurred box covers the pixel at column `c`, row `r` of the area, 0 to 1.
    #[inline]
    fn cover(&self, c: usize, r: usize) -> f32 {
        let mut v = self.across[c] * self.down[r];
        if self.cut_row[r] && self.cut_col[c] {
            let n = self.strips;
            let a = &self.cut_across[c * n..c * n + n];
            let d = &self.cut_down[r * n..r * n + n];
            v -= a.iter().zip(d).map(|(a, d)| a * d).sum::<f32>();
        }
        v.clamp(0.0, 1.0)
    }
}

impl Painter<'_> {
    /// A soft drop shadow round the box `r` with corners of `radius`, as CSS's `box-shadow`
    /// draws `layers` (see [`Shade`]), each layer's alpha times `k`: 1 is the layers as given,
    /// 0.5 half as dark. Black, blended once per pixel, outside the box only: the pixels the
    /// box covers wholly are not touched, and one its rounded corner covers in part is
    /// shadowed for the part it leaves, as `rbox`/`frame` of the same box and radius cover it.
    /// So the box is drawn over it next, as CSS draws an element over its shadow. Logical px;
    /// the blur and the offsets are multiplied by the scale, so the shadow at 150% is the
    /// shadow at 100% made larger. It honours the clip and the offset.
    ///
    /// Nothing is drawn for `k` that is 0, negative or not a number, for an empty box, or for
    /// a layer with a number that is not finite or an alpha of 0 or less. `k` is held to 4, a
    /// layer's alpha (times `k`) to 1, its blur and offsets to 200 px. A radius that is not a
    /// number is taken as `rbox` takes it. [`soft_bounds`] says how far it reaches.
    pub fn soft_shadow(&mut self, r: Rect, radius: f32, layers: &[Shade], k: f32) {
        self.soft_shadow_in(r, radius, layers, k, None);
    }

    /// [`soft_shadow`](Self::soft_shadow) in the colour `tint` instead of black: each pixel moves
    /// toward `tint` by the shadow's share of it, as CSS draws `box-shadow: 0 6px 16px
    /// rgb(accent / 48%)`. With a black `tint` it is `soft_shadow` to within one level. The same
    /// cases draw nothing.
    pub fn soft_shadow_tinted(
        &mut self,
        r: Rect,
        radius: f32,
        layers: &[Shade],
        k: f32,
        tint: Rgb,
    ) {
        self.soft_shadow_in(r, radius, layers, k, Some(tint));
    }

    fn soft_shadow_in(
        &mut self,
        r: Rect,
        radius: f32,
        layers: &[Shade],
        k: f32,
        tint: Option<Rgb>,
    ) {
        if k.is_nan() || k <= 0.0 {
            return;
        }
        let k = k.min(4.0) * Self::shadow_k();
        if k <= 0.0 {
            return;
        }
        if ![r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) {
            return;
        }
        let (x0, y0, x1, y1) = self.dev_rect(r);
        // A box too large for device px to hold its size draws nothing, like an empty one.
        let (Some(w), Some(h)) = (x1.checked_sub(x0), y1.checked_sub(y0)) else {
            return;
        };
        if w <= 0 || h <= 0 {
            return;
        }
        let scale = if self.scale.is_finite() && self.scale > 0.0 {
            self.scale
        } else {
            1.0
        };
        // The corners' radius, as `rbox_dev` holds it for this box.
        let rad = (radius * scale)
            .min(w as f32 / 2.0)
            .min(h as f32 / 2.0)
            .max(0.0);
        // Each layer's box (moved), its deviation and how far it reaches, in device px.
        let mut boxes = Vec::with_capacity(layers.len());
        let (mut bx0, mut by0, mut bx1, mut by1) = (x0, y0, x1, y1);
        for s in layers.iter().filter_map(|s| s.sane()) {
            let alpha = (s.alpha * k).min(1.0);
            // CSS's blur is twice the deviation; under half a device px it is taken as that.
            let sigma = (s.blur * scale / 2.0).max(0.5);
            let (dx, dy) = (s.dx * scale, s.dy * scale);
            let b = (
                x0 as f32 + dx,
                y0 as f32 + dy,
                x1 as f32 + dx,
                y1 as f32 + dy,
            );
            let reach = SIGMAS * sigma + 1.0;
            bx0 = bx0.min((b.0 - reach).floor() as i32);
            by0 = by0.min((b.1 - reach).floor() as i32);
            bx1 = bx1.max((b.2 + reach).ceil() as i32);
            by1 = by1.max((b.3 + reach).ceil() as i32);
            boxes.push((alpha, b, sigma));
        }
        let c = self.clip;
        let (bx0, by0, bx1, by1) = (bx0.max(c.0), by0.max(c.1), bx1.min(c.2), by1.min(c.3));
        if boxes.is_empty() || bx1 <= bx0 || by1 <= by0 {
            return;
        }
        let (cols, rows) = ((bx1 - bx0) as usize, (by1 - by0) as usize);
        let layers: Vec<Layer> = boxes
            .iter()
            .map(|&(alpha, b, sigma)| Layer::new(alpha, b, rad, sigma, bx0, cols, by0, rows))
            .collect();
        let band = rad.ceil() as i32;
        let span = (bx0, bx1);
        for y in by0..by1 {
            if y < y0 || y >= y1 {
                self.soft_span(
                    &layers,
                    (y, (y - by0) as usize),
                    span,
                    (bx0, bx1),
                    tint,
                    |_| 1.0,
                );
                continue;
            }
            // Beside the box, and the box's corner pixels it covers in part, each with the
            // share of the shadow the box leaves (as `rbox_dev` covers them).
            self.soft_span(
                &layers,
                (y, (y - by0) as usize),
                span,
                (bx0, x0),
                tint,
                |_| 1.0,
            );
            self.soft_span(
                &layers,
                (y, (y - by0) as usize),
                span,
                (x1, bx1),
                tint,
                |_| 1.0,
            );
            let fy = y as f32 + 0.5;
            let qy = if fy < y0 as f32 + rad {
                y0 as f32 + rad - fy
            } else if fy > y1 as f32 - rad {
                fy - (y1 as f32 - rad)
            } else {
                0.0
            };
            if qy > 0.0 && band > 0 {
                let mid = x0 + w / 2;
                self.soft_span(
                    &layers,
                    (y, (y - by0) as usize),
                    span,
                    (x0, (x0 + band).min(mid)),
                    tint,
                    |x| {
                        let qx = (x0 as f32 + rad - (x as f32 + 0.5)).max(0.0);
                        1.0 - (rad - qx.hypot(qy) + 0.5).clamp(0.0, 1.0)
                    },
                );
                self.soft_span(
                    &layers,
                    (y, (y - by0) as usize),
                    span,
                    ((x1 - band).max(mid), x1),
                    tint,
                    |x| {
                        let qx = ((x as f32 + 0.5) - (x1 as f32 - rad)).max(0.0);
                        1.0 - (rad - qx.hypot(qy) + 0.5).clamp(0.0, 1.0)
                    },
                );
            }
        }
    }

    /// Row `y` of a soft shadow from `from.0` to `from.1` (device px, cut to the columns of
    /// the area drawn, `area`, which is inside the clip; `row` is `y`'s row in it), each pixel
    /// darkened by the layers' shadow times its `part`, rounded to the nearest value.
    fn soft_span(
        &mut self,
        layers: &[Layer],
        (y, row): (i32, usize),
        area: (i32, i32),
        from: (i32, i32),
        tint: Option<Rgb>,
        part: impl Fn(i32) -> f32,
    ) {
        let width = self.bmp.width as usize;
        let layered = self.layered();
        for x in from.0.max(area.0)..from.1.min(area.1) {
            let part = part(x);
            if part <= 0.0 {
                continue;
            }
            let col = (x - area.0) as usize;
            let mut keep = 1.0;
            for l in layers {
                keep *= 1.0 - l.alpha * l.cover(col, row);
            }
            let a = (((1.0 - keep) * part * 256.0 + 0.5) as u32).min(256);
            if a == 0 {
                continue;
            }
            let o = (y as usize * width + x as usize) * 4;
            match tint {
                None => {
                    for d in &mut self.bmp.pixels[o..o + 3] {
                        *d = ((*d as u32 * (256 - a) + 128) >> 8) as u8;
                    }
                }
                Some(t) => {
                    // The bitmap is BGRA; the tint is RGB.
                    let bgra = [t[2], t[1], t[0]];
                    for (d, c) in self.bmp.pixels[o..o + 3].iter_mut().zip(bgra) {
                        *d = ((*d as u32 * (256 - a) + c as u32 * a + 128) >> 8) as u8;
                    }
                }
            }
            if layered {
                self.bmp.pixels[o + 3] = super::over_alpha(self.bmp.pixels[o + 3], a);
            }
        }
    }
}

#[cfg(test)]
#[path = "soft_tests.rs"]
mod tests;

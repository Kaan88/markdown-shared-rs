//! A blurred, tinted copy of part of the frame: what a surface shows when the window's own
//! content is to be seen through it out of focus, as through frosted glass (a "frosted" or
//! "acrylic" menu). This is not the system backdrop of [`crate::frost`], which lets the
//! desktop behind the window through the chrome; here the pixels are the window's own, the
//! ones already drawn into the frame where the surface will stand.
//!
//! It is two steps, so that the costly one is done once:
//!
//! 1. [`Painter::blur_behind`] reads a rectangle of the frame as it is now, blurs it and mixes
//!    it with a tint, and gives the result back as a [`Blurred`], a bitmap of its own. The
//!    frame is not changed.
//! 2. [`Painter::blurred`] lays a `Blurred` (or a part of it) back down where it was taken,
//!    with rounded corners, inside the clip. This is a copy of the pixels and costs about what
//!    an opaque fill costs.
//!
//! The caller keeps the `Blurred` for as long as what was under it stays the same and lays it
//! down again on every frame; it takes a new one when the content changed, the surface moved
//! outside what the old one holds ([`Blurred::serves`]), or the tint did. Nothing here reads a
//! clock or decides when: [`crate::menu::Glass`] is the menus' use of it and says how an
//! application tells a menu that the content changed.
//!
//! The blur is a Gaussian's, made of three box blurs one after another, across and then down
//! (their widths chosen so that the three together spread as far as the Gaussian does, to
//! within a few hundredths of it), on sixteen times the precision of
//! a byte so that a slow gradient does not come out in bands; a wide blur is worked out on a
//! frame shrunk to a half or a quarter and enlarged again, which the eye cannot tell from the
//! full one and which costs a fraction. `radius` is the Gaussian's standard deviation in
//! logical px, the number CSS's `blur()` and `backdrop-filter` take, so a look made in a
//! browser carries over. Beyond the frame's edge the edge's own pixels are repeated, so a
//! surface at the window's side does not darken there.
//!
//! Alpha: a pixel of the frame is opaque when its alpha byte is 255 or the chrome's mark
//! ([`crate::frost::MARK`]); it is then taken as the colour that was drawn. Any other alpha
//! is a premultiplied, see-through pixel (a fill laid over frosted chrome, the terminal view's
//! translucent cells); it is blurred as such, colour and alpha together, and what it leaves
//! see-through is filled with the tint, since the desktop that would show there is not known.
//! A pixel that cannot be premultiplied (a colour byte above its alpha, as a blend on a bitmap
//! never filled leaves) is taken as opaque. The result is always opaque, so text and icons are
//! drawn on it by the ordinary calls.
//!
//! In a [layered](Painter::layered) painter (a window with composition layers) every pixel is
//! taken as the colour it shows, whatever its alpha byte: over a layer's slot the frame holds
//! the slot's ground with what the toolkit drew over it, and the layer's own content (a web
//! page) is in no pixel the painter can read. A surface over a slot so shows the ground
//! blurred, opaque, never the content. Laid down, its pixels raise the alpha by what they cover
//! as [`rbox`](Painter::rbox) raises it, so its curved edge shows over the content as an
//! `rbox`'s does.
//!
//! Deliberately not here: a blur of what is drawn afterwards (it is a copy of the frame at the
//! moment of the call), noise or a texture over the tint, a blur wider than [`MAX_BLUR`],
//! and motion.

use super::{Painter, Rect, Rgb};
use crate::frost::MARK;
use mdshared_text::Bitmap;

/// The widest blur [`Painter::blur_behind`] makes, in logical px; a wider one is this wide.
pub const MAX_BLUR: f32 = 64.0;

/// The widest blur in device px, whatever the scale: [`MAX_BLUR`] at a scale of 8. A scale
/// out of all reason then cannot ask for boxes wider than memory.
const MAX_DEV_BLUR: f32 = 512.0;

/// One value of a channel at the working precision: sixteen steps to a byte's one.
const ONE: u32 = 255 * 16;

/// The order in which the sixteenths of a byte are rounded up, by pixel: a slow gradient is
/// then written as a fine weave of two neighbouring values, not as bands. A value that is a
/// whole byte is written as itself.
const WEAVE: [[u32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// A blurred, tinted copy of a rectangle of the frame, kept to be laid down again
/// ([`Painter::blurred`]). It remembers where in the frame it was taken, at what scale and
/// with what blur and tint. One taken where nothing of the frame lies is empty and draws
/// nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct Blurred {
    /// What it holds, in device px of the frame.
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    /// The size of the frame it was taken from.
    of: (u32, u32),
    scale: f32,
    radius: f32,
    tint: Rgb,
    strength: f32,
    /// Blue, green, red and 255, row after row.
    pixels: Vec<u8>,
}

/// `radius` as [`Painter::blur_behind`] takes it: 0 for one that is not a number or is
/// negative, and at most [`MAX_BLUR`].
fn sane_radius(radius: f32) -> f32 {
    if radius.is_finite() {
        radius.clamp(0.0, MAX_BLUR)
    } else {
        0.0
    }
}

/// `strength` held to 0..=1; one that is not a number is 1, the tint alone.
fn sane_strength(strength: f32) -> f32 {
    if strength.is_nan() {
        1.0
    } else {
        strength.clamp(0.0, 1.0)
    }
}

impl Blurred {
    /// Whether nothing was taken: the rectangle lay outside the frame or had no size.
    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    /// How much of it is the tint, 0 to 1, as it was mixed: the strength asked of
    /// [`Painter::blur_behind`], made sane, or the one chosen from the content.
    pub fn strength(&self) -> f32 {
        self.strength
    }

    /// What it holds, in device px of the frame it was taken from: x0, y0, x1, y1.
    pub fn dev_rect(&self) -> (i32, i32, i32, i32) {
        (self.x0, self.y0, self.x0 + self.w, self.y0 + self.h)
    }

    /// Whether this copy can be laid down by `p` over `r` in place of a new one made with
    /// `radius`, `tint` and `strength`: it was taken from a frame of the size and scale `p`
    /// draws into, it holds all of `r` that lies inside the frame (as `p` rounds it, any
    /// [offset](Painter::offset) included), and its blur and tint are the ones asked for. It
    /// cannot know whether the content under it changed; that is the caller's to say.
    pub fn serves(&self, p: &Painter, r: Rect, radius: f32, tint: Rgb, strength: f32) -> bool {
        if self.of != (p.bmp.width, p.bmp.height)
            || self.scale != p.scale
            || self.radius != sane_radius(radius)
            || self.tint != tint
            || self.strength != sane_strength(strength)
        {
            return false;
        }
        let Some((x0, y0, x1, y1)) = within(p.bmp, p.dev_rect(r)) else {
            // Nothing of `r` is in the frame: any copy serves, there is nothing to lay down.
            return true;
        };
        let (bx0, by0, bx1, by1) = self.dev_rect();
        x0 >= bx0 && y0 >= by0 && x1 <= bx1 && y1 <= by1
    }

    /// The pixels of row `y` from `x0` to `x1` (device px of the frame, inside what is held).
    fn row(&self, y: i32, x0: i32, x1: i32) -> &[u8] {
        let o = ((y - self.y0) as usize * self.w as usize + (x0 - self.x0) as usize) * 4;
        &self.pixels[o..o + (x1 - x0) as usize * 4]
    }

    /// The colour already laid down by the copy at a device pixel inside it.
    pub(crate) fn color_dev(&self, x: i32, y: i32) -> Option<Rgb> {
        let (x0, y0, x1, y1) = self.dev_rect();
        if !(x0..x1).contains(&x) || !(y0..y1).contains(&y) {
            return None;
        }
        let pixel = self.row(y, x, x + 1);
        Some([pixel[2], pixel[1], pixel[0]])
    }
}

/// The device rectangle cut to the bitmap; `None` when nothing is left.
fn within(bmp: &Bitmap, (x0, y0, x1, y1): (i32, i32, i32, i32)) -> Option<(i32, i32, i32, i32)> {
    let (w, h) = (
        bmp.width.min(i32::MAX as u32) as i32,
        bmp.height.min(i32::MAX as u32) as i32,
    );
    let (x0, y0, x1, y1) = (x0.max(0), y0.max(0), x1.min(w), y1.min(h));
    (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1))
}

/// One pixel of the frame as the blur takes it: blue, green, red and alpha at the working
/// precision, premultiplied. See the module's documentation for which alphas are opaque;
/// `opaque` takes every pixel as opaque (a layered painter's frame).
#[inline]
fn taken(px: &[u8], opaque: bool) -> [u32; 4] {
    let (b, g, r, a) = (px[0] as u32, px[1] as u32, px[2] as u32, px[3] as u32);
    if opaque || px[3] >= MARK || b.max(g).max(r) > a {
        [b, g, r, 255]
    } else {
        [b, g, r, a]
    }
}

/// The three boxes that stand in for a Gaussian of deviation `sigma`, each as how far it
/// reaches to either side of its pixel. A box 2k + 1 wide spreads by a variance of
/// k (k + 1) / 3, and variances add: the boxes are of the two odd widths round the ideal one,
/// as many of the narrower as brings their sum nearest to `sigma` squared (Kovesi's "fast
/// almost-Gaussian" choice). A box of reach 0 does nothing and is left out; a blur too
/// narrow for any box gives none.
fn boxes(sigma: f32) -> Vec<usize> {
    let want = 12.0 * sigma * sigma;
    // The ideal width of each of three equal boxes, and the odd width at or under it.
    let ideal = (want / 3.0 + 1.0).sqrt();
    let mut narrow = ideal.floor() as i64;
    if narrow % 2 == 0 {
        narrow -= 1;
    }
    let narrow = narrow.max(1);
    let n = narrow as f32;
    let narrower = ((want - 3.0 * n * n - 12.0 * n - 9.0) / (-4.0 * n - 4.0)).round();
    let narrower = narrower.clamp(0.0, 3.0) as usize;
    (0..3)
        .map(|i| if i < narrower { narrow } else { narrow + 2 })
        .map(|width| (width / 2) as usize)
        .filter(|&reach| reach > 0)
        .collect()
}

/// `sum / d` to the nearest, as a multiplication: `recip` is 2^32 / d, rounded up.
#[inline]
fn mean(sum: u32, recip: u64) -> u16 {
    ((sum as u64 * recip + (1 << 31)) >> 32) as u16
}

/// One box blur across every row of `src` (`w` wide) into `dst`: each pixel the mean of
/// itself and the `reach` pixels to either side of it, the row's end pixels repeated past its
/// ends.
fn box_across(src: &[[u16; 4]], dst: &mut [[u16; 4]], w: usize, reach: usize) {
    let (before, after) = (reach, reach);
    let recip = (1u64 << 32).div_ceil((before + after + 1) as u64);
    for (s, o) in src.chunks_exact(w).zip(dst.chunks_exact_mut(w)) {
        let mut sum = [0u32; 4];
        for k in 0..=before + after {
            let at = k.saturating_sub(before).min(w - 1);
            for c in 0..4 {
                sum[c] += s[at][c] as u32;
            }
        }
        for i in 0..w {
            for c in 0..4 {
                o[i][c] = mean(sum[c], recip);
            }
            let (add, sub) = (s[(i + after + 1).min(w - 1)], s[i.saturating_sub(before)]);
            for c in 0..4 {
                sum[c] = sum[c] + add[c] as u32 - sub[c] as u32;
            }
        }
    }
}

/// [`box_across`], down every column: the sums of a whole row of columns are kept and moved
/// down a row at a time, so memory is read row by row.
fn box_down(src: &[[u16; 4]], dst: &mut [[u16; 4]], w: usize, reach: usize) {
    let (before, after) = (reach, reach);
    let h = src.len() / w;
    let recip = (1u64 << 32).div_ceil((before + after + 1) as u64);
    let row = |j: usize| &src[j * w..(j + 1) * w];
    let mut sums = vec![[0u32; 4]; w];
    for k in 0..=before + after {
        for (sum, s) in sums
            .iter_mut()
            .zip(row(k.saturating_sub(before).min(h - 1)))
        {
            for c in 0..4 {
                sum[c] += s[c] as u32;
            }
        }
    }
    for (j, o) in dst.chunks_exact_mut(w).enumerate() {
        for (o, sum) in o.iter_mut().zip(&sums) {
            for c in 0..4 {
                o[c] = mean(sum[c], recip);
            }
        }
        let (add, sub) = (
            row((j + after + 1).min(h - 1)),
            row(j.saturating_sub(before)),
        );
        for ((sum, add), sub) in sums.iter_mut().zip(add).zip(sub) {
            for c in 0..4 {
                sum[c] = sum[c] + add[c] as u32 - sub[c] as u32;
            }
        }
    }
}

/// A rectangle of the frame blurred and not yet tinted: the cells the blur worked on (each a
/// mean of f x f pixels of the frame, then blurred) and how each pixel of the rectangle lies
/// between them. [`Cells::finish`] makes the copy's pixels; [`Cells::spread`] measures what
/// they will be before the strength of the tint is chosen.
struct Cells {
    /// Blue, green, red and alpha of each cell, premultiplied, at the working precision.
    low: Vec<[u16; 4]>,
    /// How many cells across and down.
    lw: usize,
    lh: usize,
    /// How many pixels of the frame a cell is wide and high.
    f: usize,
    /// For each column and row of the rectangle: the first of the two cells it lies between
    /// and how much of the second it takes, in 256ths.
    cols: Vec<(usize, u32)>,
    rows: Vec<(usize, u32)>,
    /// Where the rectangle starts in the frame, for the weave.
    x0: i32,
    y0: i32,
    /// The tint at the working precision: blue, green, red.
    tint16: [u32; 3],
}

impl Cells {
    /// The rectangle `x0..x1`, `y0..y1` of `bmp` (inside it, not empty), blurred by a Gaussian
    /// of deviation `sigma` device px; `tint` is what shows where the frame is see-through.
    /// `opaque`: every pixel is taken as the colour it shows (a layered painter's frame).
    fn blur(
        bmp: &Bitmap,
        (x0, y0, x1, y1): (i32, i32, i32, i32),
        sigma: f32,
        tint: Rgb,
        opaque: bool,
    ) -> Cells {
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        // A wide blur is made on a smaller frame: each cell the mean of f x f pixels.
        let f: usize = if sigma >= 12.0 {
            4
        } else if sigma >= 5.0 {
            2
        } else {
            1
        };
        // Shrinking spreads the picture a little and enlarging it again a little more (a box
        // and a triangle f wide); the boxes make up the rest of the Gaussian.
        let spread = if f > 1 {
            (f * f - 1) as f32 / 12.0 + (f * f) as f32 / 6.0
        } else {
            0.0
        };
        let boxes = boxes((sigma * sigma - spread).max(0.0).sqrt() / f as f32);
        // The cells kept round the rectangle: as far as the three boxes reach, and one more
        // for the enlarging to mix with.
        let m = boxes.iter().sum::<usize>() + usize::from(f > 1);
        let (lw, lh) = (w.div_ceil(f) + 2 * m, h.div_ceil(f) + 2 * m);
        let (bw, bh) = (bmp.width as i64, bmp.height as i64);
        // The frame's column under each column of each cell, the edge's repeated beyond it.
        let xs: Vec<usize> = (0..lw * f)
            .map(|k| (x0 as i64 + k as i64 - (m * f) as i64).clamp(0, bw - 1) as usize * 4)
            .collect();
        let mut low = vec![[0u16; 4]; lw * lh];
        let mut sums = vec![[0u32; 4]; lw];
        let up = (16 / (f * f)) as u32;
        for (j, cells) in low.chunks_exact_mut(lw).enumerate() {
            sums.fill([0; 4]);
            for dy in 0..f {
                let y =
                    (y0 as i64 + (j * f + dy) as i64 - (m * f) as i64).clamp(0, bh - 1) as usize;
                let line =
                    &bmp.pixels[y * bmp.width as usize * 4..(y + 1) * bmp.width as usize * 4];
                for (sum, xs) in sums.iter_mut().zip(xs.chunks_exact(f)) {
                    for &x in xs {
                        let px = taken(&line[x..x + 4], opaque);
                        for c in 0..4 {
                            sum[c] += px[c];
                        }
                    }
                }
            }
            for (cell, sum) in cells.iter_mut().zip(&sums) {
                for c in 0..4 {
                    cell[c] = (sum[c] * up) as u16;
                }
            }
        }
        let mut other = vec![[0u16; 4]; low.len()];
        for &reach in &boxes {
            box_across(&low, &mut other, lw, reach);
            std::mem::swap(&mut low, &mut other);
        }
        for &reach in &boxes {
            box_down(&low, &mut other, lw, reach);
            std::mem::swap(&mut low, &mut other);
        }
        let between = |n: usize, cells: usize| -> Vec<(usize, u32)> {
            (0..n)
                .map(|k| {
                    if f == 1 {
                        return (k + m, 0);
                    }
                    let at = (k as f32 + 0.5) / f as f32 - 0.5 + m as f32;
                    let first = (at.floor().max(0.0) as usize).min(cells - 2);
                    (
                        first,
                        ((at - first as f32) * 256.0).round().clamp(0.0, 256.0) as u32,
                    )
                })
                .collect()
        };
        Cells {
            cols: between(w, lw),
            rows: between(h, lh),
            low,
            lw,
            lh,
            f,
            x0,
            y0,
            tint16: [
                tint[2] as u32 * 16,
                tint[1] as u32 * 16,
                tint[0] as u32 * 16,
            ],
        }
    }

    /// The copy's pixels: each pixel of the rectangle mixed from the cells round it, what is
    /// see-through filled with the tint, then mixed with the tint at `strength` and rounded
    /// to bytes by the weave. Blue, green, red and 255, row after row.
    fn finish(&self, strength: f32) -> Vec<u8> {
        let (low, lw, lh) = (&self.low, self.lw, self.lh);
        let (w, h) = (self.cols.len(), self.rows.len());
        let s = (strength * 256.0).round() as u32;
        let tint16 = self.tint16;
        let mut out = vec![255u8; w * h * 4];
        let mut mixed = vec![[0u32; 4]; lw];
        for ((y, line), &(j, wy)) in out.chunks_exact_mut(w * 4).enumerate().zip(&self.rows) {
            let (a, b) = (&low[j * lw..(j + 1) * lw], &low[(j + 1).min(lh - 1) * lw..]);
            for ((mix, a), b) in mixed.iter_mut().zip(a).zip(b) {
                for c in 0..4 {
                    mix[c] = a[c] as u32 * (256 - wy) + b[c] as u32 * wy;
                }
            }
            let weave = WEAVE[(self.y0 as usize + y) & 3];
            for ((x, px), &(i, wx)) in line
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
                .zip(&self.cols)
            {
                let (l, r) = (mixed[i], mixed[(i + 1).min(lw - 1)]);
                let v = |c: usize| (l[c] * (256 - wx) + r[c] * wx + (1 << 15)) >> 16;
                let alpha = v(3).min(ONE);
                let round = weave[(self.x0 as usize + x) & 3];
                for c in 0..3 {
                    // What the pixel leaves see-through shows the tint.
                    let under = v(c) + ((ONE - alpha) * tint16[c] + ONE / 2) / ONE;
                    let tinted = (under * (256 - s) + tint16[c] * s + 128) >> 8;
                    px[c] = ((tinted + round) >> 4).min(255) as u8;
                }
            }
        }
        out
    }

    /// What the copy's pixels are before the tint, measured over the cells the pixels
    /// are mixed from. Large copies use the any-content tint without measuring.
    fn spread(&self) -> Option<Spread> {
        let (Some(&(i0, _)), Some(&(i1, _)), Some(&(j0, _)), Some(&(j1, _))) = (
            self.cols.first(),
            self.cols.last(),
            self.rows.first(),
            self.rows.last(),
        ) else {
            return Some(Spread::default());
        };
        // A pixel is mixed from the cell it lies at and the next across and down, unless the
        // cells are the pixels themselves.
        let next = usize::from(self.f > 1);
        let (i1, j1) = ((i1 + next).min(self.lw - 1), (j1 + next).min(self.lh - 1));
        let cw = i1 - i0 + 1;
        let count = cw * (j1 - j0 + 1);
        if count > MAX_MEASURED_BLUR_CELLS {
            return None;
        }
        // The content each cell shows, what is see-through filled with the tint, as the
        // pixels work it out: red, green, blue.
        let mut under = Vec::with_capacity(count);
        for j in j0..=j1 {
            for cell in &self.low[j * self.lw + i0..=j * self.lw + i1] {
                let alpha = (cell[3] as u32).min(ONE);
                let see = ONE - alpha;
                let u = |c: usize| {
                    (cell[c] as u32 + (see * self.tint16[c] + ONE / 2) / ONE).min(u16::MAX as u32)
                        as u16
                };
                under.push([u(2), u(1), u(0)]);
            }
        }
        // The least of each channel over the cells each pixel is mixed from, and the most;
        // they go into two tables, one entry for each sixty-fourth of red and of green, which
        // keep the least blue of the least corners and the most blue of the most corners.
        const BINS: usize = 64;
        const NONE: u16 = u16::MAX;
        let mut least = vec![NONE; BINS * BINS];
        let mut most = vec![NONE; BINS * BINS];
        let firsts = |all: &[(usize, u32)]| {
            let mut v: Vec<usize> = all.iter().map(|&(k, _)| k).collect();
            v.dedup();
            v
        };
        let (across, down) = (firsts(&self.cols), firsts(&self.rows));
        for &j in &down {
            let rows = [j - j0, (j + next).min(j1) - j0];
            for &i in &across {
                let cols = [i - i0, (i + next).min(i1) - i0];
                let (mut lo, mut hi) = ([u16::MAX; 3], [0u16; 3]);
                for r in rows {
                    for c in cols {
                        let u = under[r * cw + c];
                        for k in 0..3 {
                            lo[k] = lo[k].min(u[k]);
                            hi[k] = hi[k].max(u[k]);
                        }
                    }
                }
                // Mixing between cells and rounding move a pixel by less than two sixteenths.
                let lo = lo.map(|v| v.saturating_sub(SLACK));
                let hi = hi.map(|v| v.saturating_add(SLACK));
                let at = |v: [u16; 3]| bin(v[0]) * BINS + bin(v[1]);
                let (l, m) = (&mut least[at(lo)], &mut most[at(hi)]);
                *l = if *l == NONE { lo[2] } else { (*l).min(lo[2]) };
                *m = if *m == NONE { hi[2] } else { (*m).max(hi[2]) };
            }
        }
        let corners = |table: &[u16], top: u16| -> Vec<[u16; 3]> {
            table
                .iter()
                .enumerate()
                .filter(|(_, b)| **b != NONE)
                .map(|(k, &b)| {
                    let (r, g) = ((k / BINS) as u16, (k % BINS) as u16);
                    [(r << BIN_SHIFT) | top, (g << BIN_SHIFT) | top, b]
                })
                .collect()
        };
        Some(Spread {
            low: corners(&least, 0),
            high: corners(&most, (1 << BIN_SHIFT) - 1),
        })
    }
}

/// Most contributing cells measured per capture. Each needs six bytes of scratch space.
const MAX_MEASURED_BLUR_CELLS: usize = 256 * 1024;

/// How far, in sixteenths of a byte, a pixel of a copy can lie outside the cells it is mixed
/// from, by the rounding of the mixing.
const SLACK: u16 = 2;

/// A channel at the working precision, 0 to 4095 and a little more, is put in one of 64 bins
/// by its top six bits.
const BIN_SHIFT: u16 = 6;

fn bin(v: u16) -> usize {
    ((v >> BIN_SHIFT) as usize).min(63)
}

/// What a blurred copy's pixels are before the tint, measured when the copy is taken, so that
/// the strength of the tint can be chosen from the content ([`Painter::blur_behind_fit`]).
///
/// Two short lists of colours, red, green and blue at the working precision (sixteenths of a
/// byte, 4080 for 255): for every pixel of the copy, some colour of `low` is no lighter in any
/// channel than what the pixel shows before the tint, and some colour of `high` no darker.
/// Mixing with the tint and rounding keep that order channel by channel, so whatever holds
/// for the copy's pixels made from them at a strength ([`tinted_low`], [`tinted_high`]) holds
/// for every pixel: a dark ink's least contrast is found among `low`, a light ink's among
/// `high`. The lists are bounded (4096 colours each) and are short for content that is mostly
/// a few colours, which after a blur is most content.
///
/// It is the worst of every pixel and not an average, so a single bright pixel counts; but a
/// pixel is the copy's, after the blur, in which one bright pixel of the frame is a faint
/// smear. Each pixel is bounded by the cells it is mixed from, so nothing between two cells is
/// missed.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Spread {
    pub(crate) low: Vec<[u16; 3]>,
    pub(crate) high: Vec<[u16; 3]>,
}

impl Spread {
    /// The spread of any content at all: white and black, which bound every colour.
    pub(crate) fn any() -> Spread {
        let ends = vec![[ONE as u16; 3], [0; 3]];
        Spread {
            low: ends.clone(),
            high: ends,
        }
    }
}

/// The least byte a channel of a copy can be where its content, before the tint, is at least
/// `u` (sixteenths of a byte) and its tint's channel is `tint` at `s` 256ths of strength, as
/// the copy is worked out.
pub(crate) fn tinted_low(u: u16, tint: u8, s: u32) -> u8 {
    let s = s.min(256);
    (((u as u32 * (256 - s) + tint as u32 * 16 * s + 128) >> 8) >> 4).min(255) as u8
}

/// The most byte a channel of a copy can be where its content, before the tint, is at most
/// `u`: [`tinted_low`] the other way, the weave's rounding up included.
pub(crate) fn tinted_high(u: u16, tint: u8, s: u32) -> u8 {
    let s = s.min(256);
    ((((u as u32 * (256 - s) + tint as u32 * 16 * s + 128) >> 8) + 15) >> 4).min(255) as u8
}

impl<'a> Painter<'a> {
    /// A blurred copy of the frame under `r` as it is now, mixed with `tint`: each pixel is
    /// `strength` of the tint and the rest of the blurred frame, so 0 is the blur alone and 1
    /// the tint alone. `radius` is the blur's standard deviation in logical px (CSS's
    /// `blur()`), multiplied by the scale; 0 does not blur. The frame is not changed, and the
    /// clip does not matter: the part of `r` inside the frame is taken, the
    /// [offset](Painter::offset) applied. Lay it down with [`blurred`](Self::blurred).
    ///
    /// A radius that is not a number or is negative is 0, and one over [`MAX_BLUR`] is that;
    /// a strength is held to 0..=1 and one that is not a number is 1. A rectangle that is not
    /// finite, has no size or lies outside the frame gives an empty copy.
    ///
    /// The cost is the rectangle's area and little else whatever the radius: the frame is read
    /// once and the result written once (see the feature note for measurements). Take it once
    /// and keep it; see the [module](self).
    pub fn blur_behind(&self, r: Rect, radius: f32, tint: Rgb, strength: f32) -> Blurred {
        let strength = sane_strength(strength);
        self.blur_with(r, radius, tint, |cells| match cells {
            Some(cells) => (strength, cells.finish(strength)),
            None => (strength, Vec::new()),
        })
    }

    /// [`blur_behind`](Self::blur_behind) with the strength of the tint chosen from what the
    /// copy shows: `fit` is given the copy's pixels before the tint, measured ([`Spread`]),
    /// and answers the strength, which is then made sane as `blur_behind` makes it. A copy
    /// taken where nothing of the frame lies gives `fit` an empty spread. The measuring costs
    /// a pass over the blur's cells, once for the copy. Above the measurement limit,
    /// `fallback` is used and `fit` is skipped.
    pub(crate) fn blur_behind_fit(
        &self,
        r: Rect,
        radius: f32,
        tint: Rgb,
        fallback: f32,
        fit: impl FnOnce(&Spread) -> f32,
    ) -> Blurred {
        self.blur_with(r, radius, tint, |cells| match cells {
            Some(cells) => {
                let strength = sane_strength(cells.spread().as_ref().map_or(fallback, fit));
                (strength, cells.finish(strength))
            }
            None => (sane_strength(fit(&Spread::default())), Vec::new()),
        })
    }

    /// The copy of the frame under `r` blurred by `radius`, its pixels and strength made by
    /// `finish` from the blurred cells (none when nothing of the frame lies under `r`).
    fn blur_with(
        &self,
        r: Rect,
        radius: f32,
        tint: Rgb,
        finish: impl FnOnce(Option<Cells>) -> (f32, Vec<u8>),
    ) -> Blurred {
        let radius = sane_radius(radius);
        let finite = [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite());
        let rect = if finite && self.scale.is_finite() && self.scale > 0.0 {
            within(self.bmp, self.dev_rect(r))
        } else {
            None
        };
        let (x0, y0, x1, y1) = rect.unwrap_or((0, 0, 0, 0));
        let sigma = (radius * self.scale).min(MAX_DEV_BLUR);
        let opaque = self.layered();
        let (strength, pixels) =
            finish(rect.map(|rect| Cells::blur(self.bmp, rect, sigma, tint, opaque)));
        Blurred {
            x0,
            y0,
            w: x1 - x0,
            h: y1 - y0,
            of: (self.bmp.width, self.bmp.height),
            scale: self.scale,
            radius,
            tint,
            strength,
            pixels,
        }
    }

    /// Feeds `to` the frame's pixels under `r` as they are now (the part of `r` inside the
    /// frame, the [offset](Painter::offset) applied), for telling whether what was drawn there
    /// changed. False, with nothing fed, when the clip leaves out a part of it: the frame
    /// there may then be an earlier frame's, not this one's.
    pub(crate) fn hash_frame(&self, r: Rect, to: &mut impl std::hash::Hasher) -> bool {
        if ![r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) {
            return true;
        }
        let Some((x0, y0, x1, y1)) = within(self.bmp, self.dev_rect(r)) else {
            return true;
        };
        let c = self.clip;
        if x0 < c.0 || y0 < c.1 || x1 > c.2 || y1 > c.3 {
            return false;
        }
        let stride = self.bmp.width as usize * 4;
        for y in y0 as usize..y1 as usize {
            let o = y * stride;
            to.write(&self.bmp.pixels[o + x0 as usize * 4..o + x1 as usize * 4]);
        }
        true
    }

    /// Lays `b` down over `r`, with corners of `corner` logical px rounded as
    /// [`rbox`](Self::rbox) rounds them: the pixels of `b` where it was taken, inside `r` and
    /// the clip. Where `r` reaches past what `b` holds nothing is drawn, and nothing at all
    /// when `b` was taken from a frame of another size or at another scale
    /// ([`Blurred::serves`] says beforehand).
    pub fn blurred(&mut self, b: &Blurred, r: Rect, corner: f32) {
        let (x0, y0, x1, y1) = self.dev_rect(r);
        self.blurred_dev(b, (x0, y0, x1, y1), corner * self.scale, 1.0);
    }

    /// [`frame`](Self::frame) with `b` for the fill: a box with a one-device-pixel outline in
    /// `stroke` and corners of `corner` logical px, pixel for pixel the shape `frame` draws.
    /// Nothing, the outline included, when `b` is empty or was taken from a frame of another
    /// size or at another scale.
    pub fn blurred_frame(&mut self, b: &Blurred, r: Rect, corner: f32, stroke: Rgb) {
        if b.is_empty() || b.of != (self.bmp.width, self.bmp.height) || b.scale != self.scale {
            return;
        }
        let (x0, y0, x1, y1) = self.dev_rect(r);
        let rad = corner * self.scale;
        self.rbox_dev(x0, y0, x1, y1, rad, stroke, 1.0);
        let inner = (x0 + 1, y0 + 1, x1 - 1, y1 - 1);
        self.blurred_dev(b, inner, (rad - 1.0).max(0.0), 1.0);
    }

    /// Blurs the frame under `r` where it stands and mixes it with `tint`:
    /// [`blur_behind`](Self::blur_behind) and [`blurred`](Self::blurred) in one, for a surface
    /// drawn once. One drawn on every frame keeps the copy instead.
    pub fn blur_in_place(&mut self, r: Rect, corner: f32, radius: f32, tint: Rgb, strength: f32) {
        let b = self.blur_behind(r, radius, tint, strength);
        self.blurred(&b, r, corner);
    }

    /// [`blurred`](Self::blurred) in device px of the frame (`x0, y0, x1, y1`, the corners'
    /// radius `rad` too), blended at `alpha`: the pixels [`rbox_a`](Self::rbox_a) would cover,
    /// each with the coverage it would have.
    pub(crate) fn blurred_dev(
        &mut self,
        b: &Blurred,
        (x0, y0, x1, y1): (i32, i32, i32, i32),
        rad: f32,
        alpha: f32,
    ) {
        if x1 <= x0
            || y1 <= y0
            || b.is_empty()
            || b.of != (self.bmp.width, self.bmp.height)
            || b.scale != self.scale
        {
            return;
        }
        let rad = rad
            .min((x1 - x0) as f32 / 2.0)
            .min((y1 - y0) as f32 / 2.0)
            .max(0.0);
        let band = rad.ceil() as i32;
        for y in y0.max(self.clip.1)..y1.min(self.clip.3) {
            let fy = y as f32 + 0.5;
            let qy = if fy < y0 as f32 + rad {
                y0 as f32 + rad - fy
            } else if fy > y1 as f32 - rad {
                fy - (y1 as f32 - rad)
            } else {
                0.0
            };
            if qy <= 0.0 || band == 0 {
                self.blurred_span(b, y, x0, x1, alpha);
                continue;
            }
            self.blurred_span(b, y, x0 + band, x1 - band, alpha);
            for i in 0..band {
                for x in [x0 + i, x1 - 1 - i] {
                    let fx = x as f32 + 0.5;
                    let qx = if fx < x0 as f32 + rad {
                        x0 as f32 + rad - fx
                    } else if fx > x1 as f32 - rad {
                        fx - (x1 as f32 - rad)
                    } else {
                        0.0
                    };
                    let cover = (rad - qx.hypot(qy) + 0.5).clamp(0.0, 1.0);
                    self.blurred_span(b, y, x, x + 1, alpha * cover);
                    if x0 + i == x1 - 1 - i {
                        break;
                    }
                }
            }
        }
    }

    /// The pixels of `b` in row `y` from `x0` to `x1`, cut to the clip and to what `b` holds,
    /// blended at `a` as [`span`](Self::span) blends a colour: copied whole at 1. In a
    /// layered painter a blend rounds to the nearest level and raises the alpha as `span`'s.
    fn blurred_span(&mut self, b: &Blurred, y: i32, x0: i32, x1: i32, a: f32) {
        let (bx0, by0, bx1, by1) = b.dev_rect();
        let (x0, x1) = (x0.max(self.clip.0).max(bx0), x1.min(self.clip.2).min(bx1));
        if y < self.clip.1.max(by0) || y >= self.clip.3.min(by1) || x0 >= x1 || a.is_nan() {
            return;
        }
        if a <= 0.0 {
            return;
        }
        let o = (y as usize * self.bmp.width as usize + x0 as usize) * 4;
        let layered = self.layered();
        let row = &mut self.bmp.pixels[o..o + (x1 - x0) as usize * 4];
        let from = b.row(y, x0, x1);
        if a >= 1.0 {
            row.copy_from_slice(from);
        } else if layered {
            let a = ((a * 256.0 + 0.5) as u32).min(256);
            let ia = 256 - a;
            for (d, s) in row
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(from.as_chunks::<4>().0)
            {
                d[0] = ((s[0] as u32 * a + d[0] as u32 * ia + 128) >> 8) as u8;
                d[1] = ((s[1] as u32 * a + d[1] as u32 * ia + 128) >> 8) as u8;
                d[2] = ((s[2] as u32 * a + d[2] as u32 * ia + 128) >> 8) as u8;
                d[3] = super::over_alpha(d[3], a);
            }
        } else {
            let a = (a * 256.0) as u32;
            let ia = 256 - a;
            for (d, s) in row
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(from.as_chunks::<4>().0)
            {
                d[0] = ((s[0] as u32 * a + d[0] as u32 * ia) >> 8) as u8;
                d[1] = ((s[1] as u32 * a + d[1] as u32 * ia) >> 8) as u8;
                d[2] = ((s[2] as u32 * a + d[2] as u32 * ia) >> 8) as u8;
            }
        }
    }
}

#[cfg(test)]
#[path = "blurred_tests.rs"]
mod tests;

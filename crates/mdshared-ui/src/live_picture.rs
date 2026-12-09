//! A picture whose pixels change every frame, copied straight into the painter's bitmap: what
//! a 3D view read back from the graphics card, a video preview or a camera image wants. A
//! [`Picture`](crate::picture::Picture) prepares its source once (a rescale, the rounded
//! corners folded into alpha) and is the wrong tool for pixels that are new on every tick; a
//! [`LivePicture`] prepares nothing. It keeps no pixels and allocates nothing. When the frame
//! has the rectangle's size in device px (the usual case), is [`Format::Opaque`] and the
//! corners are square, it reads each source pixel in view once and the write is a plain
//! row-by-row copy; a stretched frame reads some source pixels more than once or not at all,
//! and a premultiplied frame or a rounded corner reads the bitmap's pixel as well.
//!
//! The caller owns the pixels, their lifetime and the clock: it lends them for one call as a
//! [`Frame`] (BGRA bytes, top-down, with the number of bytes between two rows, so memory
//! mapped from a graphics card can be lent as it is, padding included). The [`LivePicture`]
//! itself is three small settings said once (the [`Format`], the [`Fit`] and the corner
//! radius) and is `Copy`. [`LivePicture::draw`] is the only drawing call; the painter's clip
//! and offset apply as they do to every other shape, so a redraw clipped to a part of the
//! picture copies only that part.
//!
//! What is drawn over the picture (a legend, a tooltip, a panel) is drawn again after each
//! copy, by the caller, in the same frame: the copy replaces the pixels under it. To repaint
//! only the picture, ask for a redraw of its rectangle alone (the window host's
//! `Cx::request_redraw(rect)`); the frame is then clipped to it, and on a steady tick (the
//! window's buffer is the one presented last, buffer age 1) only that part of the window is
//! presented; after a resize, or with a buffer of another age, the host presents it whole. [`device_size`] says how large to make the frame for a rectangle, so
//! the application can size what it renders before the first draw.
//!
//! Deliberately not here: smooth scaling (a frame of another size is cut or stretched by
//! [`Fit`], with nearest-neighbour sampling; [`Painter::image`] scales smoothly); a group
//! alpha (draw into a [`Painter::snapshot`] and [`fade`](Painter::fade) for that); pixel
//! orders other than BGRA; colour management; a clock, a thread or a buffer of its own.

use crate::gfx::{Painter, Rect, corner_cover};

/// What the fourth byte of each pixel of a [`Frame`] means. The first three are always blue,
/// green and red, the order of the painter's own bitmap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Format {
    /// Opaque pixels, BGRX: the fourth byte is ignored, whatever it holds, and the bitmap's
    /// own fourth byte is written as 255, as every opaque shape of the painter writes it.
    /// One exception: a pixel only partly covered by a rounded corner is blended and keeps
    /// the bitmap's fourth byte, as [`Painter::image`] does at its corners.
    /// This is the fast case: a frame of the rectangle's size is copied row by row.
    #[default]
    Opaque,
    /// BGRA with the colours already multiplied by alpha, as a graphics card's render target
    /// holds them: each pixel is laid over what the bitmap has there
    /// (`source + destination * (255 - alpha) / 255`), a pixel with alpha 255 replaces it and
    /// one of all zeros leaves it alone. The bitmap's own fourth byte is left as it was. A
    /// colour byte above its alpha (not premultiplied after all) stops at 255. This reads
    /// the destination for every pixel and costs several times the opaque copy.
    Premultiplied,
}

/// What happens when the frame's size is not the rectangle's size in device px. When the two
/// are equal both rules draw the same pixels, each source pixel on its own device pixel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Fit {
    /// The frame is laid at the rectangle's top-left corner, pixel for pixel, and cut at the
    /// rectangle's right and bottom edges. Where the frame is smaller than the rectangle, the
    /// rest of the rectangle is not touched: the caller paints it (before the picture) if it
    /// may show. Right while a window is being resized and the frame is one step behind.
    #[default]
    Clip,
    /// The frame is stretched or squeezed to fill the rectangle, each axis on its own, with
    /// nearest-neighbour sampling: device pixel `i` of `n` takes the source pixel
    /// `floor((2 * i + 1) * source / (2 * n))`, the one under its centre. Nothing is
    /// averaged, so a squeezed frame loses rows and columns and a stretched one repeats them.
    Stretch,
}

/// Pixels lent for one draw: BGRA bytes, top-down, `width` by `height`, each row starting
/// `stride` bytes after the one before. The caller owns them.
///
/// A `Frame` is two numbers, a slice and a stride; making one costs nothing and checks
/// nothing. [`usable`](Self::usable) says whether it can be drawn, and
/// [`LivePicture::draw`] asks it first, so a frame that is not draws nothing.
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    pixels: &'a [u8],
    width: u32,
    height: u32,
    stride: usize,
}

impl std::fmt::Debug for Frame<'_> {
    /// The size, the stride and the number of bytes, not the pixels.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("stride", &self.stride)
            .field("bytes", &self.pixels.len())
            .finish()
    }
}

impl<'a> Frame<'a> {
    /// A frame whose rows follow each other with nothing between them: `stride` is
    /// `width * 4`.
    pub fn new(pixels: &'a [u8], width: u32, height: u32) -> Frame<'a> {
        Frame {
            pixels,
            width,
            height,
            stride: (width as usize).saturating_mul(4),
        }
    }

    /// A frame whose rows are `stride` bytes apart: the `RowPitch` of a mapped Direct3D
    /// texture, which may be more than `width * 4`. The bytes past a row's pixels are never
    /// read.
    pub fn with_stride(pixels: &'a [u8], width: u32, height: u32, stride: usize) -> Frame<'a> {
        Frame {
            pixels,
            width,
            height,
            stride,
        }
    }

    /// The frame's width and height in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Whether the frame can be drawn: neither side is zero, a row is at least `width * 4`
    /// bytes, and the slice holds every row (the last one needs only its pixels, not a whole
    /// stride). A size whose byte count does not fit in memory is not usable.
    pub fn usable(&self) -> bool {
        self.needed().is_some_and(|n| self.pixels.len() >= n)
    }

    /// The fewest bytes a frame of this size and stride holds, or `None` for a zero side, a
    /// stride shorter than a row or a count past `usize`.
    fn needed(&self) -> Option<usize> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let row = (self.width as usize).checked_mul(4)?;
        if self.stride < row {
            return None;
        }
        self.stride
            .checked_mul(self.height as usize - 1)?
            .checked_add(row)
    }
}

/// The size in device px that [`LivePicture::draw`] gives the rectangle `dst` (logical px) at
/// the display scale `scale`: the size to render a frame at so that it is copied pixel for
/// pixel. It is the painter's own rounding ([`Painter::dev_rect`]): each edge is rounded to
/// the nearest device pixel on its own, so the size depends on where the rectangle sits as
/// well as on how large it is, and at a fractional scale the same rectangle moved by one
/// logical px can be a device pixel wider or narrower.
///
/// `None` for a rectangle or a scale that is not made of finite numbers, a scale that is not
/// above zero, and a rectangle that rounds to no pixels.
pub fn device_size(dst: Rect, scale: f32) -> Option<(u32, u32)> {
    if !rect_is_finite(dst) || !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let edge = |v: f32| i64::from((v * scale).round() as i32);
    let w = edge(dst.right()) - edge(dst.x);
    let h = edge(dst.bottom()) - edge(dst.y);
    (w > 0 && h > 0).then_some((w as u32, h as u32))
}

fn rect_is_finite(r: Rect) -> bool {
    r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite()
}

/// How a picture that changes every frame is drawn: its pixel [`Format`], the [`Fit`] for a
/// frame of the wrong size and a corner radius. Said once and kept by the caller (it is
/// `Copy` and holds no pixels); each frame is then one [`draw`](Self::draw).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LivePicture {
    format: Format,
    fit: Fit,
    radius: f32,
}

impl Default for LivePicture {
    /// [`Format::Opaque`], [`Fit::Clip`], square corners.
    fn default() -> LivePicture {
        LivePicture::new(Format::Opaque)
    }
}

impl LivePicture {
    /// A picture of frames in `format`, cut ([`Fit::Clip`]) when a frame has the wrong size,
    /// with square corners.
    pub const fn new(format: Format) -> LivePicture {
        LivePicture {
            format,
            fit: Fit::Clip,
            radius: 0.0,
        }
    }

    /// The same picture with another rule for a frame of the wrong size.
    pub const fn fit(mut self, fit: Fit) -> LivePicture {
        self.fit = fit;
        self
    }

    /// The same picture with the rectangle's corners rounded by `radius` logical px, with
    /// the coverage [`Painter::image`] and [`Painter::rbox`] give their corners. Only the
    /// pixels in the four corner squares are blended; every other pixel is still copied, so
    /// the radius costs next to nothing. Zero or less is square; an infinite or NaN radius
    /// rounds as far as half the smaller side, as it does in [`Painter::image`].
    pub const fn radius(mut self, radius: f32) -> LivePicture {
        self.radius = radius;
        self
    }

    /// Draws `frame` into `dst` (logical px) and says whether any pixel was written.
    ///
    /// The rectangle is placed as [`Painter::dev_rect`] places it, the painter's offset
    /// included, and cut by the painter's clip. A frame of the rectangle's device size
    /// ([`device_size`]) is copied pixel for pixel. When it is also [`Format::Opaque`] and the
    /// corners are square, the drawn area then holds exactly the frame's bytes, with the
    /// fourth byte 255; a premultiplied frame is laid over the bitmap and a rounded corner is
    /// blended, so there the bytes are a mix. A frame of another size follows the [`Fit`]. Nothing outside the rectangle is ever written, and nothing
    /// is read outside the frame's `width * 4` bytes a row.
    ///
    /// `false` also when the rectangle meets the clip only in the cut-away part of its rounded
    /// corners, where no pixel is written.
    ///
    /// Nothing is drawn, and `false` is the answer, for a frame that is not
    /// [`usable`](Frame::usable) (a zero side, a short buffer, a stride under a row), a
    /// rectangle that is empty, lies outside the clip or is not made of finite numbers, a
    /// scale that is not a finite number above zero, and a bitmap whose buffer is shorter
    /// than its size says. None of these panics.
    ///
    /// This changes the bitmap only: no state is kept between calls, so two windows, or two
    /// rectangles of one, can draw through the same `LivePicture`.
    pub fn draw(&self, p: &mut Painter<'_>, frame: Frame<'_>, dst: Rect) -> bool {
        if !rect_is_finite(dst) || !p.scale.is_finite() || p.scale <= 0.0 || !frame.usable() {
            return false;
        }
        let bitmap = (p.bmp.width, p.bmp.height);
        let enough = (bitmap.0 as usize)
            .checked_mul(bitmap.1 as usize)
            .and_then(|n| n.checked_mul(4))
            .is_some_and(|n| p.bmp.pixels.len() >= n);
        if !enough {
            return false;
        }
        let placed = place(p, dst);
        let Some(plan) = Plan::new(frame.size(), placed, p.clip_dev(), bitmap, self.fit) else {
            return false;
        };
        let (pw, ph) = (
            placed.2 as i64 - placed.0 as i64,
            placed.3 as i64 - placed.1 as i64,
        );
        let rad = (self.radius * p.scale)
            .min(pw as f32 / 2.0)
            .min(ph as f32 / 2.0)
            .max(0.0);
        // The corner squares, as whole device px: outside them the coverage is 1.
        let band = rad.ceil() as i64;
        let (x0, y0, x1, y1) = plan.seen;
        let stride = bitmap.0 as usize * 4;
        let row_bytes = frame.width as usize * 4;
        let mut wrote = false;
        for y in y0..y1 {
            let sy = plan.source_row(y);
            let src = &frame.pixels[sy * frame.stride..sy * frame.stride + row_bytes];
            let at = y as usize * stride;
            let row = &mut p.bmp.pixels[at + x0 as usize * 4..at + x1 as usize * 4];
            let in_band = band > 0 && (y < placed.1 as i64 + band || y >= placed.3 as i64 - band);
            // The row is three runs: a left corner, the plain middle, a right corner. Away
            // from the top and bottom bands the middle is the whole row.
            let (left, right) = if in_band {
                let left = (placed.0 as i64 + band).clamp(x0, x1);
                (left, (placed.2 as i64 - band).clamp(left, x1))
            } else {
                (x0, x1)
            };
            let cut = |x: i64| (x - x0) as usize * 4;
            if left > x0 {
                wrote |=
                    plan.corner_run(&mut row[..cut(left)], src, x0, y, placed, rad, self.format);
            }
            if right > left {
                plan.plain_run(&mut row[cut(left)..cut(right)], src, left, self.format);
                wrote = true;
            }
            if x1 > right {
                wrote |= plan.corner_run(
                    &mut row[cut(right)..],
                    src,
                    right,
                    y,
                    placed,
                    rad,
                    self.format,
                );
            }
        }
        wrote
    }
}

/// The rectangle `r` (logical px) in device px of the bitmap, the painter's offset included:
/// for every rectangle and offset an application draws with, the very numbers
/// [`Painter::dev_rect`] gives. The edges are added to the offset in 64 bits and then held to
/// the `i32` range, so a huge finite rectangle under an offset is placed at the far end of
/// that range instead of overflowing (`dev_rect` adds in `i32`, which a checked build
/// stops on).
fn place(p: &Painter<'_>, r: Rect) -> (i32, i32, i32, i32) {
    let (ox, oy) = p.origin();
    let edge = |v: f32, o: i32| {
        (i64::from((v * p.scale).round() as i32) + i64::from(o))
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    };
    (
        edge(r.x, ox),
        edge(r.y, oy),
        edge(r.right(), ox),
        edge(r.bottom(), oy),
    )
}

/// Where a frame goes, in device px of the bitmap: the part of the placed rectangle that is
/// written, and how a device pixel finds its source pixel. Pure numbers; `draw` does the
/// writing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Plan {
    /// The pixels written: x0, y0, x1, y1, far edges outside; inside the placed rectangle,
    /// the clip and the bitmap, and not empty.
    seen: (i64, i64, i64, i64),
    /// The placed rectangle's left and top.
    origin: (i64, i64),
    /// The placed rectangle's width and height.
    placed: (i64, i64),
    /// The frame's width and height.
    source: (i64, i64),
    /// True when the frame is stretched or squeezed; false when each device pixel takes the
    /// source pixel at its own offset from the placed rectangle's corner.
    scaled: bool,
}

impl Plan {
    /// The plan for a frame of `source` pixels in the rectangle `placed`, cut by `clip` and
    /// by a bitmap of `bitmap` pixels (all device px, far edges outside). `None` when
    /// nothing would be written.
    fn new(
        source: (u32, u32),
        placed: (i32, i32, i32, i32),
        clip: (i32, i32, i32, i32),
        bitmap: (u32, u32),
        fit: Fit,
    ) -> Option<Plan> {
        let wide = |v: i32| i64::from(v);
        let (px0, py0, px1, py1) = (
            wide(placed.0),
            wide(placed.1),
            wide(placed.2),
            wide(placed.3),
        );
        let (pw, ph) = (px1 - px0, py1 - py0);
        let (fw, fh) = (i64::from(source.0), i64::from(source.1));
        if pw <= 0 || ph <= 0 || fw <= 0 || fh <= 0 {
            return None;
        }
        let scaled = fit == Fit::Stretch && (fw, fh) != (pw, ph);
        // Cut to the frame's own size unless it is stretched to the rectangle's.
        let (far_x, far_y) = if scaled {
            (px1, py1)
        } else {
            (px1.min(px0 + fw), py1.min(py0 + fh))
        };
        let x0 = px0.max(wide(clip.0)).max(0);
        let y0 = py0.max(wide(clip.1)).max(0);
        let x1 = far_x.min(wide(clip.2)).min(i64::from(bitmap.0));
        let y1 = far_y.min(wide(clip.3)).min(i64::from(bitmap.1));
        (x0 < x1 && y0 < y1).then_some(Plan {
            seen: (x0, y0, x1, y1),
            origin: (px0, py0),
            placed: (pw, ph),
            source: (fw, fh),
            scaled,
        })
    }

    /// The source pixel under the centre of device pixel `i` of `n`, for a source `len`
    /// pixels long: `floor((2 * i + 1) * len / (2 * n))`, never past the last one.
    fn nearest(i: i64, n: i64, len: i64) -> usize {
        (((2 * i as i128 + 1) * len as i128) / (2 * n as i128)).min(len as i128 - 1) as usize
    }

    /// The source row drawn on the device row `y` (inside `seen`).
    fn source_row(&self, y: i64) -> usize {
        let i = y - self.origin.1;
        if self.scaled {
            Plan::nearest(i, self.placed.1, self.source.1)
        } else {
            i as usize
        }
    }

    /// The source column drawn on the device column `x` (inside `seen`).
    fn source_col(&self, x: i64) -> usize {
        let i = x - self.origin.0;
        if self.scaled {
            Plan::nearest(i, self.placed.0, self.source.0)
        } else {
            i as usize
        }
    }

    /// Writes a run of whole pixels: `row` is the bitmap's bytes from the device column `x`
    /// on, `src` the frame's row.
    fn plain_run(&self, row: &mut [u8], src: &[u8], x: i64, format: Format) {
        let pixels = row.as_chunks_mut::<4>().0;
        if !self.scaled {
            let from = (x - self.origin.0) as usize * 4;
            let src = src[from..from + pixels.len() * 4].as_chunks::<4>().0;
            match format {
                Format::Opaque => {
                    // The row as it is, then its fourth bytes: a row is small enough to
                    // still be in the nearest cache for the second pass, and the two
                    // together are faster than one pass that builds each pixel.
                    pixels.copy_from_slice(src);
                    for d in pixels.iter_mut() {
                        d[3] = 255;
                    }
                }
                Format::Premultiplied => {
                    for (d, s) in pixels.iter_mut().zip(src) {
                        over(d, *s);
                    }
                }
            }
            return;
        }
        // Stretched: walk the source columns by whole steps and a remainder, which gives
        // `nearest` for every column without a division a pixel.
        let src = src.as_chunks::<4>().0;
        let den = 2 * self.placed.0 as u128;
        let first = (2 * (x - self.origin.0) as u128 + 1) * self.source.0 as u128;
        let (mut col, mut rem) = ((first / den) as usize, first % den);
        let add = 2 * self.source.0 as u128;
        let (step, step_rem) = ((add / den) as usize, add % den);
        let last = src.len() - 1;
        for d in pixels {
            let s = src[col.min(last)];
            match format {
                Format::Opaque => *d = [s[0], s[1], s[2], 255],
                Format::Premultiplied => over(d, s),
            }
            col += step;
            rem += step_rem;
            if rem >= den {
                rem -= den;
                col += 1;
            }
        }
    }

    /// Writes a run of pixels inside a corner square, each at the coverage the rounded
    /// rectangle `placed` gives it: `row` is the bitmap's bytes from the device column `x`
    /// on, in the device row `y`. Says whether any pixel was written: a run that lies wholly
    /// in the cut-away part of a corner writes none.
    #[allow(clippy::too_many_arguments)] // the run, its source, where it is and how it is cut
    fn corner_run(
        &self,
        row: &mut [u8],
        src: &[u8],
        x: i64,
        y: i64,
        placed: (i32, i32, i32, i32),
        rad: f32,
        format: Format,
    ) -> bool {
        let src = src.as_chunks::<4>().0;
        let mut wrote = false;
        for (i, d) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let at = x + i as i64;
            let cover = corner_cover(at as i32, y as i32, placed, rad);
            if cover <= 0.0 {
                continue;
            }
            let s = src[self.source_col(at).min(src.len() - 1)];
            wrote = true;
            if cover >= 1.0 {
                match format {
                    Format::Opaque => *d = [s[0], s[1], s[2], 255],
                    Format::Premultiplied => over(d, s),
                }
                continue;
            }
            // Part of the pixel: the source's share is its alpha times the coverage.
            let alpha = match format {
                Format::Opaque => 1.0,
                Format::Premultiplied => s[3] as f32 / 255.0,
            };
            let keep = 1.0 - alpha * cover;
            for ch in 0..3 {
                let v = s[ch] as f32 * cover + d[ch] as f32 * keep;
                d[ch] = (v + 0.5).min(255.0) as u8;
            }
        }
        wrote
    }
}

/// Lays the premultiplied BGRA pixel `s` over the bitmap's pixel `d`: each colour is
/// `s + d * (255 - alpha) / 255`, rounded to the nearest and stopped at 255. The bitmap's
/// fourth byte stays.
#[inline]
fn over(d: &mut [u8; 4], s: [u8; 4]) {
    let keep = 255 - u32::from(s[3]);
    for ch in 0..3 {
        // (x + 128 + ((x + 128) >> 8)) >> 8 is x / 255 rounded, for x up to 255 * 255.
        let t = u32::from(d[ch]) * keep + 128;
        let under = (t + (t >> 8)) >> 8;
        d[ch] = (u32::from(s[ch]) + under).min(255) as u8;
    }
}

#[cfg(test)]
#[path = "live_picture_tests.rs"]
mod tests;

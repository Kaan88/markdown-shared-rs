//! The pixel route of the composition layers: the host is the compositor. Linux uses it (see
//! `docs/features/j1-layers-linux.md` for why); the model and the arithmetic build everywhere,
//! so the tests run on every system.
//!
//! A layer's content is handed to the host as pixels ([`LayerPixels::write`], from any thread:
//! a WebKitGTK view drawn off screen, a video decoder, a WPE view's frames). At every present
//! the host lays the frame's pixels over a slot on that content, by the same alpha the
//! Windows route gives the system's compositor: the toolkit's pixels over the slot are taken off
//! their ground ([`lifted`](super::lifted)) and laid over the content, so a menu, a tooltip, a
//! shadow or a scrim drawn across the slot shows above the content with its true alpha, and in
//! the same present as the rest of the frame. A new frame of the content alone is presented
//! without the application drawing anything: the host lays the frame it already has over it
//! again, in the changed rectangle only.
//!
//! **Who owns what.** The application owns the content's producer, its size (in device px; the
//! content's top-left corner is the slot's, and what lies outside the slot is cut), the input
//! it forwards to the content, and the rule of the Windows route: every draw that paints a
//! slot's area calls `place_layer` first. The host owns the copy of the last frame of each
//! layer's content, when it is laid under the frame, and the wake that brings a new one to
//! the screen.
//!
//! Deliberately not here: any engine (the crate depends on none); a GPU (the content is laid
//! under the frame by the loop's thread, as the rest of the frame is drawn); scaling the
//! content (a frame of another size than the slot is cut, or the ground shows beside it);
//! input for the content; layers shown through the system's compositor (Wayland subsurfaces,
//! XComposite: weighed and left for later in the feature note).

// Built everywhere for its tests; only Linux's host uses it.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use mdshared_text::Bitmap;

#[cfg(target_os = "linux")]
use super::LayerTarget;
use super::{
    DevRect, LayerError, LayerFrame, LayerId, Placed, Slots, WideRect, cut, lifted, open_at,
};
use crate::gfx::Rgb;

/// The last number given to a layer's content in this process: a handle that outlived its
/// content (a removed layer, a rebuild) names nothing.
static LAST_CONTENT: AtomicU64 = AtomicU64::new(0);

/// Every live content of the process, by number. A window keeps at most
/// [`MAX_LAYERS`](super::MAX_LAYERS), so a list is enough.
static CONTENTS: Mutex<Vec<(u64, Arc<Content>)>> = Mutex::new(Vec::new());

fn contents() -> std::sync::MutexGuard<'static, Vec<(u64, Arc<Content>)>> {
    CONTENTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What wakes the host's loop when a layer's content has a new frame.
pub(in crate::host) type Waker = Arc<dyn Fn() + Send + Sync>;

/// One layer's content: the last frame handed over and what changed in it since the host last
/// laid it under the window.
struct Content {
    frame: Mutex<Frame>,
    wake: Waker,
    /// A wake was sent and the host has not taken the change yet: one wake for many frames.
    woken: AtomicBool,
}

#[derive(Default)]
struct Frame {
    width: u32,
    height: u32,
    /// Premultiplied `0xAARRGGBB`, `width * height`.
    px: Vec<u32>,
    /// What changed since the host last took it, in the content's px: x0, y0, x1, y1.
    dirty: Option<DevRect>,
}

impl Content {
    fn frame(&self) -> std::sync::MutexGuard<'_, Frame> {
        self.frame.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn changed(&self, r: DevRect) {
        {
            let mut f = self.frame();
            f.dirty = Some(match f.dirty {
                Some(d) => (d.0.min(r.0), d.1.min(r.1), d.2.max(r.2), d.3.max(r.3)),
                None => r,
            });
        }
        if !self.woken.swap(true, Ordering::AcqRel) {
            (self.wake)();
        }
    }
}

/// Where a layer's content is handed over as pixels, on systems where the host lays the content
/// under its frame itself (Linux; [`LayerTarget::pixels`]). A small copyable name, good on any
/// thread: each call finds the content by it, so a handle kept after its layer was removed, or
/// after [`Event::LayersRebuilt`](crate::host::Event::LayersRebuilt), does nothing and answers
/// false.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayerPixels(u64);

impl LayerPixels {
    fn content(self) -> Option<Arc<Content>> {
        contents()
            .iter()
            .find(|(n, _)| *n == self.0)
            .map(|(_, c)| c.clone())
    }

    /// Hands the layer a new frame of its content: `width` x `height` device px of premultiplied
    /// BGRA (each pixel the bytes B, G, R, A; cairo's `ARGB32` on a little-endian machine, and
    /// the toolkit's `Bitmap`), rows `stride` bytes apart. `changed` is the part that differs
    /// from the last frame, x, y, width, height in the frame's px (`None`: all of it); only
    /// that part is read, and only it is presented again. The frame's top-left corner lies at
    /// the slot's; what lies outside the slot is cut, and where the frame does not reach the
    /// ground shows. A pixel whose alpha is below 255 shows the ground through it.
    ///
    /// The host's loop is woken, once for any number of frames written before it turns, and
    /// presents the change without asking the application to draw. A frame of another size
    /// than the last is taken whole, whatever `changed` says.
    ///
    /// False, with nothing changed, when the layer is gone (removed, or its content let go of
    /// by a rebuild), when `stride` is less than `width * 4` or `bytes` is shorter than the
    /// frame, or when a side is more than 16384 px. A frame with no area takes the content
    /// away (the ground shows) and answers true.
    pub fn write(
        &self,
        width: u32,
        height: u32,
        stride: usize,
        bytes: &[u8],
        changed: Option<(u32, u32, u32, u32)>,
    ) -> bool {
        let Some(content) = self.content() else {
            return false;
        };
        if width == 0 || height == 0 {
            return clear(&content);
        }
        const MOST: u32 = 16384;
        let (w, h) = (width as usize, height as usize);
        let fits = width <= MOST
            && height <= MOST
            && stride >= w * 4
            && bytes.len() >= stride * (h - 1) + w * 4;
        if !fits {
            return false;
        }
        let r = {
            let mut f = content.frame();
            let resized = f.width != width || f.height != height;
            if resized {
                f.width = width;
                f.height = height;
                f.px.clear();
                f.px.resize(w * h, 0);
            }
            let r = match changed {
                _ if resized => Some((0, 0, width, height)),
                None => Some((0, 0, width, height)),
                Some((x, y, cw, ch)) => {
                    let r = (
                        x.min(width),
                        y.min(height),
                        x.saturating_add(cw).min(width),
                        y.saturating_add(ch).min(height),
                    );
                    (r.0 < r.2 && r.1 < r.3).then_some(r)
                }
            };
            let Some(r) = r else {
                return true;
            };
            for y in r.1 as usize..r.3 as usize {
                let from = &bytes[y * stride + r.0 as usize * 4..y * stride + r.2 as usize * 4];
                let to = &mut f.px[y * w + r.0 as usize..y * w + r.2 as usize];
                for (d, px) in to.iter_mut().zip(from.as_chunks::<4>().0) {
                    *d = u32::from_le_bytes(*px);
                }
            }
            r
        };
        content.changed(r);
        true
    }

    /// Takes the content away: the slot shows its ground until the next
    /// [`write`](Self::write). False when the layer is gone.
    pub fn clear(&self) -> bool {
        self.content().is_some_and(|c| clear(&c))
    }

    /// The size of the last frame written, device px; `None` when there is none or the layer
    /// is gone.
    pub fn size(&self) -> Option<(u32, u32)> {
        let c = self.content()?;
        let f = c.frame();
        (f.width > 0).then_some((f.width, f.height))
    }
}

fn clear(content: &Content) -> bool {
    let had = {
        let mut f = content.frame();
        let had = (f.width, f.height);
        *f = Frame::default();
        had
    };
    if had.0 > 0 && had.1 > 0 {
        content.changed((0, 0, had.0, had.1));
    }
    true
}

/// A new content in the process's list, its wake `wake`.
fn register(wake: &Waker) -> (u64, Arc<Content>) {
    let n = LAST_CONTENT.fetch_add(1, Ordering::Relaxed) + 1;
    let c = Arc::new(Content {
        frame: Mutex::new(Frame::default()),
        wake: wake.clone(),
        woken: AtomicBool::new(false),
    });
    contents().push((n, c.clone()));
    (n, c)
}

fn unregister(n: u64) {
    contents().retain(|(m, _)| *m != n);
}

/// The pixel route's layers of one window: the books ([`Slots`]) and one content beside each
/// slot, in the same order.
pub(in crate::host) struct Soft {
    slots: Slots,
    contents: Vec<(u64, Arc<Content>)>,
    wake: Waker,
    generation: u64,
    last: Option<LayerFrame>,
    /// Pixels laid under the frame since the last frame's books were kept, and the time it took.
    laid: Cell<(u64, Duration)>,
}

impl Drop for Soft {
    fn drop(&mut self) {
        for (n, _) in &self.contents {
            unregister(*n);
        }
    }
}

impl Soft {
    /// No layer yet. `wake` is called (on whatever thread wrote the frame) when a layer's
    /// content has a new frame and the host is not yet known to have been woken for it.
    pub(in crate::host) fn new(wake: Waker) -> Soft {
        Soft {
            slots: Slots::default(),
            contents: Vec::new(),
            wake,
            generation: 0,
            last: None,
            laid: Cell::new((0, Duration::ZERO)),
        }
    }

    pub(in crate::host) fn create(&mut self) -> Result<LayerId, LayerError> {
        let id = self.slots.create()?;
        let c = register(&self.wake);
        self.contents.push(c);
        Ok(id)
    }

    /// Takes the layer out: its content handle names nothing from now on. `None` for an
    /// unknown id; nothing can fail here, so never `Some(true)` (the Windows route's "a call
    /// failed").
    pub(in crate::host) fn remove(&mut self, id: LayerId) -> Option<bool> {
        let i = self.slots.remove(id)?;
        if i < self.contents.len() {
            let (n, _) = self.contents.remove(i);
            unregister(n);
        }
        Some(false)
    }

    pub(in crate::host) fn place(
        &mut self,
        id: LayerId,
        rect: WideRect,
        ground: Rgb,
    ) -> Result<(), LayerError> {
        self.slots.place(id, rect, ground)
    }

    pub(in crate::host) fn hide(&mut self, id: LayerId) -> Result<(), LayerError> {
        self.slots.hide(id)
    }

    pub(in crate::host) fn known(&self, id: LayerId) -> bool {
        self.slots.index(id).is_some()
    }

    pub(in crate::host) fn wanted(&self, id: LayerId) -> Option<Placed> {
        self.slots.wanted(id)
    }

    #[cfg(target_os = "linux")]
    pub(in crate::host) fn target(&self, id: LayerId) -> Result<LayerTarget, LayerError> {
        let i = self.slots.index(id).ok_or(LayerError::UnknownLayer)?;
        let n = self
            .contents
            .get(i)
            .map(|c| c.0)
            .ok_or(LayerError::UnknownLayer)?;
        Ok(LayerTarget {
            visual: std::ptr::null_mut(),
            device: std::ptr::null_mut(),
            generation: self.generation,
            software: true,
            pixels: LayerPixels(n),
        })
    }

    /// The handle of a layer's content, for the tests on systems where the target has none.
    #[cfg(test)]
    pub(in crate::host) fn pixels(&self, id: LayerId) -> Option<LayerPixels> {
        Some(LayerPixels(self.contents.get(self.slots.index(id)?)?.0))
    }

    pub(in crate::host) fn last(&self) -> Option<LayerFrame> {
        self.last
    }

    pub(in crate::host) fn open_at(&self, bmp: &Bitmap, at: Option<(i64, i64)>) -> bool {
        at.is_some_and(|(x, y)| open_at(bmp, &self.slots, x, y))
    }

    /// The top-most layer whose slot holds device px `(x, y)`, and the slot.
    pub(in crate::host) fn at(&self, x: i64, y: i64) -> Option<(LayerId, WideRect)> {
        self.slots.at(x, y)
    }

    /// Lets go of every content, as the Windows route lets go of its system objects: the
    /// layers keep their ids and slots, every handle given out before names nothing, and the
    /// new ones show the ground until written.
    pub(in crate::host) fn rebuild(&mut self) {
        for (n, _) in std::mem::take(&mut self.contents) {
            unregister(n);
        }
        for _ in 0..self.slots.len() {
            let c = register(&self.wake);
            self.contents.push(c);
        }
        self.slots.reset();
        self.generation = self.generation.saturating_add(1);
    }

    /// After a frame was drawn and presented (`presented`, the device rectangles it drew, in a
    /// frame of `size` device px): the books take this frame's slots as shown, and what the
    /// present laid is kept for [`last`](Self::last) (`uploaded` is the pixels laid, `key`
    /// the time it took; nothing is committed). Answers the device rectangles to draw again:
    /// slots that moved or changed ground in a frame that did not draw all of them.
    pub(in crate::host) fn after_frame(
        &mut self,
        frame: u64,
        size: (u32, u32),
        presented: &[DevRect],
    ) -> Vec<DevRect> {
        let laid = self.laid.take();
        let plan = self.slots.plan(size, presented, false);
        if laid.0 > 0 || !plan.is_empty() {
            self.last = Some(LayerFrame {
                frame,
                whole: false,
                uploaded: laid.0,
                committed: false,
                key: laid.1,
                upload: Duration::ZERO,
                commit: Duration::ZERO,
            });
        }
        plan.redraw
    }

    /// What changed in the contents since the last call, as device rectangles of a window of
    /// `size` device px, each cut to its slot as the application last placed it: what a present
    /// of the content alone must send. Hidden layers' changes are dropped (their slot shows
    /// what the application drew there).
    pub(in crate::host) fn take_changes(&mut self, size: (u32, u32)) -> Vec<DevRect> {
        let mut out = Vec::new();
        for (i, (_, c)) in self.contents.iter().enumerate() {
            c.woken.store(false, Ordering::Release);
            let Some(d) = c.frame().dirty.take() else {
                continue;
            };
            let Some(p) = self.slots.slots.get(i).and_then(|s| s.want) else {
                continue;
            };
            let at = |o: i32, v: u32| o.saturating_add(v.min(i32::MAX as u32) as i32);
            let moved = (
                at(p.rect.0, d.0),
                at(p.rect.1, d.1),
                at(p.rect.0, d.2),
                at(p.rect.1, d.3),
            );
            let inside = (
                moved.0.max(p.rect.0),
                moved.1.max(p.rect.1),
                moved.2.min(p.rect.2),
                moved.3.min(p.rect.3),
            );
            if let Some(r) = cut(inside, size) {
                out.push(r);
            }
        }
        out
    }

    /// Lays the content of every placed layer under the frame `bmp`'s pixels of device rect `r`
    /// and writes the result into `dst`, a buffer of rows `stride` pixels long whose pixel
    /// `(x + m, y + m)` is the frame's `(x, y)` (`m` is the shadow's margin; 0 without one).
    /// Pixels of `r` outside every slot are left as they are. Later layers lie above earlier
    /// ones. Answers how many pixels were laid.
    pub(in crate::host) fn lay(
        &self,
        bmp: &Bitmap,
        dst: &mut [u32],
        stride: usize,
        m: usize,
        r: DevRect,
    ) -> u64 {
        let t = Instant::now();
        let mut n = 0;
        for (i, s) in self.slots.slots.iter().enumerate() {
            let (Some(p), Some((_, c))) = (s.want, self.contents.get(i)) else {
                continue;
            };
            let Some(slot) = cut(p.rect, (bmp.width, bmp.height)) else {
                continue;
            };
            let Some(part) = super::overlap(slot, r) else {
                continue;
            };
            let f = c.frame();
            n += lay(bmp, dst, stride, m, part, p, &f);
        }
        let (was, took) = self.laid.get();
        self.laid.set((was + n, took + t.elapsed()));
        n
    }

    /// Drops what was laid since the last frame's books were kept: a present of the content
    /// alone is not a frame, and is not in [`LayerFrame`]'s figures.
    pub(in crate::host) fn forget_laid(&self) {
        self.laid.set((0, Duration::ZERO));
    }
}

/// Lays `frame` (the content of a layer placed at `p`) under `bmp`'s pixels of `r`, which lies
/// inside the slot and the bitmap, into `dst` (see [`Soft::lay`]). The pixels laid.
fn lay(
    bmp: &Bitmap,
    dst: &mut [u32],
    stride: usize,
    m: usize,
    r: DevRect,
    p: Placed,
    frame: &Frame,
) -> u64 {
    let w = bmp.width as usize;
    if bmp.pixels.len() < w * bmp.height as usize * 4 {
        return 0;
    }
    let g = [
        u32::from(p.ground[0]),
        u32::from(p.ground[1]),
        u32::from(p.ground[2]),
    ];
    let ground = 0xff00_0000 | (g[0] << 16) | (g[1] << 8) | g[2];
    let mut n = 0;
    for y in r.1 as usize..r.3 as usize {
        let row = y + m;
        let Some(out) =
            dst.get_mut(row * stride + m + r.0 as usize..row * stride + m + r.2 as usize)
        else {
            continue;
        };
        // The content's row, as it lies under this row of the slot.
        let cy = y as i64 - i64::from(p.rect.1);
        let crow = (cy >= 0 && (cy as u32) < frame.height)
            .then(|| &frame.px[cy as usize * frame.width as usize..][..frame.width as usize]);
        let from = &bmp.pixels[(y * w + r.0 as usize) * 4..(y * w + r.2 as usize) * 4];
        for (k, (d, px)) in out.iter_mut().zip(from.as_chunks::<4>().0).enumerate() {
            let px = u32::from_le_bytes(*px);
            if px >= 0xff00_0000 {
                // Opaque toolkit pixels: the frame's, as the plain present writes them.
                *d = px;
                continue;
            }
            let cx = (r.0 as usize + k) as i64 - i64::from(p.rect.0);
            let under = match crow {
                Some(row) if cx >= 0 && (cx as u32) < frame.width => over(row[cx as usize], ground),
                _ => ground,
            };
            *d = over(lifted(px, g), under);
            n += 1;
        }
    }
    n
}

/// The premultiplied pixel `top` laid over the opaque pixel `under`, both `0xAARRGGBB`: each
/// colour channel `top + (1 - alpha) * under`, rounded to the nearest level and held to 255.
/// The result is opaque.
pub(super) fn over(top: u32, under: u32) -> u32 {
    let a = top >> 24;
    match a {
        255 => top,
        0 if top & 0x00ff_ffff == 0 => under | 0xff00_0000,
        _ => {
            let keep = 255 - a;
            let ch = |s: u32| {
                let t = (top >> s) & 0xff;
                let u = (under >> s) & 0xff;
                (t + (keep * u + 127) / 255).min(255)
            };
            0xff00_0000 | (ch(16) << 16) | (ch(8) << 8) | ch(0)
        }
    }
}

#[cfg(test)]
#[path = "pixels_tests.rs"]
mod tests;

//! What decides a frame and sends it: the damage (each rectangle kept, as well as the one that
//! holds them all), the two deadlines that wake the loop, whether the window is seen at all, and
//! the copy of the bitmap into the window's buffer. All but [`present`] are pure and tested in
//! `host_tests.rs`.

use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::Instant;

use mdshared_text::Bitmap;
use winit::window::Window;

use super::input::clean_scale;
use super::margin::{HostShadow, copy_inset};
use super::presents::Sent;
use super::timers::NamedTimers;
use crate::frost;
use crate::gfx::{Gfx, Rect};
use crate::platform::child_window::Piece;

/// The most pieces a frame keeps before it falls back to their union. Every `request_redraw`
/// adds a piece when the application draws regions, and a window left minimized or hidden for
/// long would otherwise collect them without end.
pub(super) const KEEP_PIECES: usize = 16;

/// The rectangles asked for before the next frame: the one that holds them all (what a frame
/// drawn whole is given) and each rectangle on its own (what an application that draws regions
/// separately is given, one call each).
///
/// Pieces are kept only for an application that asked ([`Damage::with_pieces`]); every other
/// one pays one rectangle and no allocation, as before, and its pieces are empty. Pieces that
/// overlap are joined into one as they are added, and the list is capped at [`KEEP_PIECES`]:
/// beyond that the union is drawn as one rectangle, so a long-hidden window cannot grow it
/// without bound.
///
/// Pieces are disjoint in logical px. At a fractional scale the outward rounding can make two
/// neighbours share one device column: the present then copies that column twice (the same
/// pixels), which is harmless. Rectangles that only touch, or that are apart, stay pieces of
/// their own.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Damage {
    /// The rectangle holding every piece; what the old one-rectangle frame drew.
    pub(super) rect: Option<Rect>,
    pub(super) full: bool,
    /// The pieces, overlapping ones already joined. Empty while `full` is set, while the list
    /// overflowed, and for an application that did not ask for regions.
    regions: Vec<Rect>,
    /// Whether pieces are kept at all (the application's `damage_regions`).
    collect: bool,
    /// More than [`KEEP_PIECES`] disjoint pieces were asked for: the union is drawn instead.
    capped: bool,
}

impl Damage {
    /// Damage for an application that does (`true`) or does not draw regions separately.
    pub(super) fn with_pieces(collect: bool) -> Damage {
        Damage {
            collect,
            ..Damage::default()
        }
    }

    /// Whether this damage keeps pieces.
    pub(super) fn collects(&self) -> bool {
        self.collect
    }

    /// Empties it for the next frame, keeping whether pieces are collected.
    pub(super) fn reset(&mut self) {
        self.rect = None;
        self.full = false;
        self.capped = false;
        self.regions.clear();
    }

    /// Takes what was asked for and leaves it empty for the next frame, keeping whether pieces
    /// are collected.
    pub(super) fn take(&mut self) -> Damage {
        std::mem::replace(self, Damage::with_pieces(self.collect))
    }

    /// Adds `r`. A rectangle with a side that is not a positive number, or with a corner that
    /// is not a number, adds nothing.
    pub(super) fn add(&mut self, r: Rect) {
        let finite = r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite();
        if !finite || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        self.rect = Some(match self.rect {
            None => r,
            Some(o) => join(o, r),
        });
        // A whole-window frame already covers everything; only the union is needed then.
        if self.collect && !self.full && !self.capped {
            self.add_piece(r);
        }
    }

    /// Adds `r` to the pieces, joining it with every piece it overlaps. A join makes `r` larger,
    /// which can reach a piece the scan has already passed, so the scan restarts from the top.
    fn add_piece(&mut self, mut r: Rect) {
        let mut i = 0;
        while i < self.regions.len() {
            if overlaps(self.regions[i], r) {
                r = join(self.regions.remove(i), r);
                i = 0;
            } else {
                i += 1;
            }
        }
        if self.regions.len() >= KEEP_PIECES {
            // Too many to be worth several draws: the union, one rectangle.
            self.capped = true;
            self.regions.clear();
            return;
        }
        self.regions.push(r);
    }

    /// The whole window.
    pub(super) fn all(&mut self) {
        self.full = true;
        self.capped = false;
        self.regions.clear();
    }

    pub(super) fn is_empty(&self) -> bool {
        !self.full && self.rect.is_none()
    }

    /// The pieces asked for, in the order they were added (overlaps joined). Empty while the
    /// whole window is due, after the list overflowed, and when pieces are not collected.
    pub(super) fn regions(&self) -> &[Rect] {
        &self.regions
    }

    /// Joins `other` in.
    pub(super) fn merge(&mut self, other: Damage) {
        if other.full {
            self.all();
            return;
        }
        if self.full {
            return;
        }
        // `other`'s pieces carry its union too; the fallback covers a union set without a
        // piece (a full window, an overflowed list, or an application that kept none).
        if other.regions.is_empty() {
            if let Some(r) = other.rect {
                self.add(r);
            }
            return;
        }
        for r in other.regions {
            self.add(r);
        }
    }

    /// The damage in device px of a `w` x `h` bitmap at `scale`: x0, y0, x1, y1, rounded
    /// outwards and cut to the bitmap. `None` when nothing of it is in the bitmap.
    pub(super) fn device(&self, scale: f32, w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
        if w == 0 || h == 0 {
            return None;
        }
        if self.full {
            return Some((0, 0, w, h));
        }
        rect_device(self.rect?, scale, w, h)
    }

    /// The damage in device px, one rectangle per piece (the whole bitmap when `full`, the
    /// union when the list overflowed), each rounded outwards and cut to the bitmap. Pieces
    /// wholly outside the bitmap are left out.
    pub(super) fn pieces(&self, scale: f32, w: u32, h: u32) -> Vec<(u32, u32, u32, u32)> {
        if w == 0 || h == 0 {
            return Vec::new();
        }
        if self.full {
            return vec![(0, 0, w, h)];
        }
        if self.capped {
            return self.device(scale, w, h).into_iter().collect();
        }
        self.regions()
            .iter()
            .filter_map(|r| rect_device(*r, scale, w, h))
            .collect()
    }
}

/// The least rectangle holding both.
fn join(a: Rect, b: Rect) -> Rect {
    let (x0, y0) = (a.x.min(b.x), a.y.min(b.y));
    let (x1, y1) = (a.right().max(b.right()), a.bottom().max(b.bottom()));
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// Whether the two rectangles share area (touching edges do not count).
fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

/// `r` in device px of a `w` x `h` bitmap at `scale`, rounded outwards and cut to the bitmap.
fn rect_device(r: Rect, scale: f32, w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
    let s = clean_scale(f64::from(scale));
    // `as` saturates: a rectangle far outside the bitmap is cut to it.
    let x0 = ((r.x * s).floor().max(0.0) as u32).min(w);
    let y0 = ((r.y * s).floor().max(0.0) as u32).min(h);
    let x1 = ((r.right() * s).ceil().max(0.0) as u32).min(w);
    let y1 = ((r.bottom() * s).ceil().max(0.0) as u32).min(h);
    (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1))
}

/// Whether a frame is wanted now: there is damage and the window can be seen. A window the
/// application hid is not drawn, though its timers still come. Both the redraw request and
/// `after` read this one decision.
pub(super) fn wants_frame(hidden: bool, damage: &Damage) -> bool {
    !hidden && !damage.is_empty()
}

/// When the loop must wake next: the earliest of the animator's and one-shot deadlines
/// ([`Deadlines::next`]), the earliest named timer and the earliest cover expiry. A hidden window leaves out the
/// animator's deadline inside `Deadlines::next`; named timers always count.
pub(super) fn next_wake(
    deadlines: &Deadlines,
    timers: &NamedTimers,
    hidden: bool,
    cover: Option<Instant>,
) -> Option<Instant> {
    deadlines
        .next(hidden)
        .into_iter()
        .chain(timers.next())
        .chain(cover)
        .min()
}

/// Whether the window can be seen: not covered (winit's `Occluded`, which winit 0.30 sends on
/// some systems only), not minimized (which every system shows as a size of zero or
/// `is_minimized`), and not hidden by the application (`Cx::hide_window`, close to tray). A
/// window that cannot be seen is not drawn, though its timers and worker messages still come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Visibility {
    occluded: bool,
    minimized: bool,
    /// The application hid the window on purpose.
    app: bool,
    /// A window that owns this one is minimized or hidden, and this one is off the screen with it.
    owner: bool,
}

impl Visibility {
    /// True while the window is covered, minimized, or hidden by the application.
    pub(super) fn hidden(self) -> bool {
        self.occluded || self.gone()
    }

    /// True while it is off the screen for a reason that lasts: minimized or hidden, by itself or
    /// with its owner. A covered window is not.
    pub(super) fn gone(self) -> bool {
        self.minimized || self.app || self.owner
    }

    /// The window's owner went out of sight (`true`) or came back. True when that makes it seen
    /// again.
    pub(super) fn set_owner_gone(&mut self, gone: bool) -> bool {
        let was = self.hidden();
        self.owner = gone;
        was && !self.hidden()
    }

    /// Whether it is out of sight with its owner.
    pub(super) fn owner_gone(self) -> bool {
        self.owner
    }

    /// Whether the system minimized the window itself.
    pub(super) fn minimized(self) -> bool {
        self.minimized
    }

    /// The application hid the window (`true`) or showed it again. True when that makes it seen
    /// again: the caller then redraws everything.
    pub(super) fn set_app_hidden(&mut self, hidden: bool) -> bool {
        let was = self.hidden();
        self.app = hidden;
        was && !self.hidden()
    }

    /// Whether the application hid the window (whether or not it is also covered or minimized).
    pub(super) fn app_hidden(self) -> bool {
        self.app
    }

    /// Whether the system hid it: covered or minimized, whatever the application asked.
    pub(super) fn os_hidden(self) -> bool {
        self.occluded || self.minimized
    }

    /// The window was covered (`true`) or uncovered. True when that makes it seen again: the
    /// caller then redraws everything.
    pub(super) fn set_occluded(&mut self, occluded: bool) -> bool {
        let was = self.hidden();
        self.occluded = occluded;
        was && !self.hidden()
    }

    /// The window was minimized (`true`) or restored. True when that makes it seen again.
    pub(super) fn set_minimized(&mut self, minimized: bool) -> bool {
        let was = self.hidden();
        self.minimized = minimized;
        was && !self.hidden()
    }
}

/// When the host lets go of what it draws with
/// ([`Config::release_when_hidden`](super::Config::release_when_hidden)): once each time the
/// window goes out of sight because it was minimized or the application hid it. A window that
/// is only covered keeps everything: it can be uncovered at any moment, as often as another
/// window is moved over it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Release {
    enabled: bool,
    /// Already let go of since the window was last seen.
    released: bool,
}

impl Release {
    /// Off when `enabled` is false: [`due`](Self::due) then never answers true.
    pub(super) fn new(enabled: bool) -> Release {
        Release {
            enabled,
            released: false,
        }
    }

    /// Whether the window's own was let go of since it was last seen.
    pub(super) fn released(self) -> bool {
        self.released
    }

    /// Whether anything may ever be let go of.
    pub(super) fn enabled(self) -> bool {
        self.enabled
    }

    /// Whether to let go now, asked after anything that may have changed what is seen.
    /// `system_minimized` is winit's `is_minimized` read at this moment: where a minimized
    /// window is told of by `Occluded` alone, `vis` knows only that it is covered. A window
    /// `vis` can see is never released, whatever the system says, since it would be drawn, and
    /// so built, again at once.
    pub(super) fn due(&mut self, vis: Visibility, system_minimized: Option<bool>) -> bool {
        if !vis.hidden() {
            self.released = false;
            return false;
        }
        let gone = vis.gone() || system_minimized == Some(true);
        if !self.enabled || self.released || !gone {
            return false;
        }
        self.released = true;
        true
    }
}

/// Lets go of the frame's bitmap and of `gfx`'s caches, and asks for the whole window: the next
/// frame makes a bitmap of the window's size again, which holds nothing of the last frame. The
/// window's own buffer is the caller's, which has the surface.
pub(super) fn let_go(bmp: &mut Bitmap, gfx: &mut Gfx, damage: &mut Damage) {
    let_go_frame(bmp, damage);
    gfx.release_caches();
}

/// [`let_go`] without the caches, for a window that shares them with one that is still seen.
pub(super) fn let_go_frame(bmp: &mut Bitmap, damage: &mut Damage) {
    *bmp = Bitmap::new(1, 1);
    damage.all();
}

/// Whether a window whose client area is `size` device px, and which says `is_minimized`
/// (winit's answer, `None` where the system does not say), is minimized: a size of zero either
/// way is (Windows reports a minimized window so), or the system says it.
pub(super) fn minimized(size: (u32, u32), is_minimized: Option<bool>) -> bool {
    size.0 == 0 || size.1 == 0 || is_minimized == Some(true)
}

/// What [`Cx::restore`](super::cx::Cx::restore) does to the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Restore {
    Unminimize,
    Unmaximize,
    Nothing,
}

/// The step for a window that says `is_minimized` (winit's answer, `None` where the system does
/// not say) and `is_maximized`. A maximized window is only brought to its normal size when it is
/// known not to be minimized: with no answer, it may be minimized, and nothing is done.
/// `unminimize_activates` is true where bringing a minimized window back would give it the
/// keyboard against the background mode (X11): it then stays minimized.
pub(super) fn restore_step(
    is_minimized: Option<bool>,
    is_maximized: bool,
    unminimize_activates: bool,
) -> Restore {
    match is_minimized {
        Some(true) if !unminimize_activates => Restore::Unminimize,
        Some(false) if is_maximized => Restore::Unmaximize,
        _ => Restore::Nothing,
    }
}

/// The two things that wake the loop: the animator's deadline and the application's timer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Deadlines {
    pub(super) anim: Option<Instant>,
    pub(super) timer: Option<Instant>,
}

/// Which of the [`Deadlines`] came.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Due {
    pub(super) anim: bool,
    pub(super) timer: bool,
}

impl Deadlines {
    /// Asks for the timer at `at`; the earliest asked for wins.
    pub(super) fn wake_at(&mut self, at: Instant) {
        self.timer = Some(self.timer.map_or(at, |t| t.min(at)));
    }

    /// When the loop must wake next: the earlier of the two. The animator's is left out while
    /// the window cannot be seen (`hidden`), since nothing is drawn then. `None`: wait for an
    /// event.
    pub(super) fn next(&self, hidden: bool) -> Option<Instant> {
        let anim = self.anim.filter(|_| !hidden);
        match (anim, self.timer) {
            (Some(a), Some(t)) => Some(a.min(t)),
            (a, t) => a.or(t),
        }
    }

    /// Takes the deadlines that have come by `now`. A hidden window's animator deadline is
    /// dropped instead: the window is drawn whole when it is seen again.
    pub(super) fn take_due(&mut self, now: Instant, hidden: bool) -> Due {
        let anim = self.anim.is_some_and(|a| a <= now);
        let timer = self.timer.is_some_and(|t| t <= now);
        if anim || hidden {
            self.anim = None;
        }
        if timer {
            self.timer = None;
        }
        Due {
            anim: anim && !hidden,
            timer,
        }
    }
}

/// Copies the device rectangle `r` (x0, y0, x1, y1, inside both) of `src`, BGRA bytes in rows of
/// `stride` pixels, into `dst`, pixels of `0xAARRGGBB` in rows of the same stride.
pub(super) fn copy_rect(
    src: &[u8],
    dst: &mut [u32],
    stride: usize,
    r: (usize, usize, usize, usize),
) {
    let (x0, y0, x1, y1) = r;
    let rows = (dst.len() / stride.max(1)).min(src.len() / (stride * 4).max(1));
    let (x1, y1) = (x1.min(stride), y1.min(rows));
    if x0 >= x1 {
        return;
    }
    for y in y0..y1 {
        let from = &src[(y * stride + x0) * 4..(y * stride + x1) * 4];
        let to = &mut dst[y * stride + x0..y * stride + x1];
        for (d, px) in to.iter_mut().zip(from.as_chunks::<4>().0) {
            *d = u32::from_le_bytes(*px);
        }
    }
}

/// The device rectangle `r` (x0, y0, x1, y1) of `bmp`, cut to the bitmap, and its pixels as a
/// block of their own: `0xAARRGGBB` in rows of the cut rectangle's width, with the frosted
/// chrome's flat colour taken out by `key` ([`frost::key_out`]). These are the values
/// [`present`] writes to the window for that rectangle. `None` when nothing of `r` is in the
/// bitmap.
pub(super) fn rect_pixels(
    bmp: &Bitmap,
    r: (u32, u32, u32, u32),
    key: Option<&frost::Key>,
) -> Option<Piece> {
    let (w, h) = (bmp.width as usize, bmp.height as usize);
    if bmp.pixels.len() < w * h * 4 {
        return None;
    }
    let (x0, y0) = (r.0 as usize, r.1 as usize);
    let (x1, y1) = ((r.2 as usize).min(w), (r.3 as usize).min(h));
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let width = x1 - x0;
    let mut out = Vec::with_capacity(width * (y1 - y0));
    for y in y0..y1 {
        let row = &bmp.pixels[(y * w + x0) * 4..(y * w + x1) * 4];
        out.extend(
            row.as_chunks::<4>()
                .0
                .iter()
                .map(|px| u32::from_le_bytes(*px)),
        );
    }
    if let Some(key) = key {
        frost::key_out(key, &mut out, width, (0, 0, width, y1 - y0));
    }
    Some(((r.0, r.1, x1 as u32, y1 as u32), out))
}

/// The softbuffer damage rectangles for device rectangles `rects`; one with no area has none.
pub(super) fn softbuffer_damage(rects: &[(u32, u32, u32, u32)]) -> Vec<softbuffer::Rect> {
    rects
        .iter()
        .filter_map(|&(x0, y0, x1, y1)| {
            Some(softbuffer::Rect {
                x: x0,
                y: y0,
                width: NonZeroU32::new(x1.checked_sub(x0)?)?,
                height: NonZeroU32::new(y1.checked_sub(y0)?)?,
            })
        })
        .collect()
}

/// What [`present`] calls to lay a layer's content under the frame's pixels of one rectangle:
/// the frame, the buffer, its row length in pixels, the margin (the buffer's pixel
/// `(x + m, y + m)` is the frame's `(x, y)`) and the rectangle in the frame's device px.
pub(super) type Under<'a> = &'a dyn Fn(&Bitmap, &mut [u32], usize, usize, DevBox);

/// A device rectangle: x0, y0, x1, y1, the far edges not included.
pub(super) type DevBox = (u32, u32, u32, u32);

/// Copies the device rectangles `devs` of `bmp` to the window and presents them: the whole
/// buffer when the window's buffer does not hold the last frame (its age is not 1). `key` takes
/// the frosted chrome's flat colour out ([`frost::key_out`]). Says how it went: nothing to
/// present, taken, or the step that failed with softbuffer's message.
///
/// `bmp` and `devs` are in content device px. With a Linux shadow on a client route
/// ([`HostShadow`], feature `host-shadow`) the buffer is the surface, larger by the margin on
/// every side: the content is copied to the margin's offset with alpha 0xFF, the shadow painted
/// around it when the buffer's margin may be stale (the whole surface is then damaged) and the
/// rounded corners cut. With no margin and no alpha (every other window) this is the plain copy.
///
/// `under` is called after each rectangle is copied, with the frame, the buffer, its row
/// length in pixels, the margin and the rectangle: it lays what a layer shows under the
/// frame's pixels over a slot (Linux's pixel route; a closure that does nothing elsewhere).
pub(super) fn present(
    surface: &mut softbuffer::Surface<Rc<Window>, Rc<Window>>,
    bmp: &Bitmap,
    devs: &[(u32, u32, u32, u32)],
    key: Option<&frost::Key>,
    shadow: &mut HostShadow,
    under: Under<'_>,
) -> Sent {
    if devs.is_empty() {
        return Sent::Nothing;
    }
    let (w, h) = (bmp.width, bmp.height);
    let inset = shadow.inset();
    let framed = inset.m > 0 || shadow.opaque_copy();
    let (sw, sh) = inset.surface((w, h));
    let (Some(nw), Some(nh)) = (NonZeroU32::new(sw), NonZeroU32::new(sh)) else {
        return Sent::Nothing;
    };
    if w == 0 || h == 0 {
        return Sent::Nothing;
    }
    if let Err(e) = surface.resize(nw, nh) {
        return Sent::Failed(format!("resize: {e}"));
    }
    let mut buffer = match surface.buffer_mut() {
        Ok(b) => b,
        Err(e) => return Sent::Failed(format!("buffer: {e}")),
    };
    let age = buffer.age();
    // A buffer that does not hold the last frame needs all of it, whichever pieces changed.
    let rects: Vec<(u32, u32, u32, u32)> = if age == 1 {
        devs.to_vec()
    } else {
        vec![(0, 0, w, h)]
    };
    if !framed {
        for &d in &rects {
            let r = (d.0 as usize, d.1 as usize, d.2 as usize, d.3 as usize);
            copy_rect(&bmp.pixels, &mut buffer, w as usize, r);
            under(bmp, &mut buffer, w as usize, 0, d);
            if let Some(key) = key {
                frost::key_out(key, &mut buffer, w as usize, r);
            }
        }
    } else {
        let m = inset.m as usize;
        let opaque = shadow.opaque_copy();
        let copied: Vec<(usize, usize, usize, usize)> = rects
            .iter()
            .map(|d| (d.0 as usize, d.1 as usize, d.2 as usize, d.3 as usize))
            .collect();
        for &r in &copied {
            copy_inset(
                &bmp.pixels,
                w as usize,
                &mut buffer,
                sw as usize,
                m,
                r,
                opaque,
            );
            under(
                bmp,
                &mut buffer,
                sw as usize,
                m,
                (r.0 as u32, r.1 as u32, r.2 as u32, r.3 as u32),
            );
            if let Some(key) = key {
                let s = (r.0 + m, r.1 + m, r.2 + m, r.3 + m);
                frost::key_out(key, &mut buffer, sw as usize, s);
            }
        }
        // The corners are cut where content was copied: all of it in a buffer that was not
        // the last frame's.
        let cut = (age == 1).then_some(copied.as_slice());
        let painted = shadow.after_copy(&mut buffer, (sw, sh), age, &bmp.pixels, cut);
        let damage = if painted || age != 1 {
            vec![(0, 0, sw, sh)]
        } else {
            rects.iter().map(|&r| inset.to_surface(r)).collect()
        };
        let damage = softbuffer_damage(&damage);
        if damage.is_empty() {
            return Sent::Nothing;
        }
        return match buffer.present_with_damage(&damage) {
            Ok(()) => Sent::Done,
            Err(e) => Sent::Failed(format!("present: {e}")),
        };
    }
    let damage = softbuffer_damage(&rects);
    if damage.is_empty() {
        return Sent::Nothing;
    }
    match buffer.present_with_damage(&damage) {
        Ok(()) => Sent::Done,
        Err(e) => Sent::Failed(format!("present: {e}")),
    }
}

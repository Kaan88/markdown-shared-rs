//! Windows and macOS: the host's layers at work. Keeps the books ([`Slots`]) and the system's objects
//! ([`Compositor`]) side by side and carries each frame's [`Plan`] out. No decision is made
//! here about what a frame shows that the model does not make, and no system call that
//! `platform/layers.rs` does not wrap. What is decided here is what follows a failure: the
//! system's objects are let go of, made again when it was the device that was lost (a few
//! times in a row at most), and the host is told so that the application hears
//! `Event::LayersRebuilt`.
//!
//! The system is reached through [`System`], which [`Compositor`] is the one real case of:
//! the tests (`run_tests.rs`) put a recording one in its place, with calls that fail on demand.

use std::time::{Duration, Instant};

use mdshared_text::Bitmap;

use super::{
    DevRect, LayerError, LayerFrame, LayerId, LayerTarget, Placed, Plan, Slots, WideRect, keyed,
    open_at,
};
use crate::gfx::Rgb;
use crate::platform::layers::{Compositor, Error, Kept, Result as SysResult, Visuals, no_device};

/// What a frame's layer work leaves for the host to do.
#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::host) struct After {
    /// Device rectangles to draw again in the next frame.
    pub(in crate::host) redraw: Vec<DevRect>,
    /// The system's objects were dropped during the frame (and made again, when that worked):
    /// everything is to be drawn again and the application told.
    pub(in crate::host) reset: bool,
}

/// The system's side of the layers, as [`Books`] uses it: [`Compositor`]'s calls, one for one.
pub(in crate::host) trait System: Sized {
    /// One layer's objects.
    type Visuals;
    /// What keeps a layer's target alive after the rest is gone.
    type Kept;
    fn make(hwnd: isize, size: (u32, u32), warp: bool) -> SysResult<Self>;
    fn warp(&self) -> bool;
    fn lost(&self) -> bool;
    fn add(&self) -> SysResult<Self::Visuals>;
    fn remove(&self, v: &Self::Visuals) -> SysResult<()>;
    fn place(&self, v: &Self::Visuals, to: Option<WideRect>) -> SysResult<()>;
    /// Cuts a shown layer's content to `rect` with corners of `radius` device px.
    fn round(&self, v: &Self::Visuals, rect: WideRect, radius: u32) -> SysResult<()>;
    fn raw_target(&self, v: &Self::Visuals) -> (*mut std::ffi::c_void, *mut std::ffi::c_void);
    fn keep(&self, v: &Self::Visuals) -> Self::Kept;
    fn resize_front(&mut self, size: (u32, u32)) -> SysResult<()>;
    fn upload(&self, r: DevRect, pixels: &[u32]) -> SysResult<()>;
    fn upload_bytes(&self, r: DevRect, bytes: &[u8], stride: u32) -> SysResult<()>;
    fn trim(&self, keep: &[DevRect]) -> SysResult<()>;
    fn commit(&self) -> SysResult<()>;
}

impl System for Compositor {
    type Visuals = Visuals;
    type Kept = Kept;
    fn make(hwnd: isize, size: (u32, u32), warp: bool) -> SysResult<Self> {
        Compositor::new(hwnd, size, warp)
    }
    fn warp(&self) -> bool {
        self.warp()
    }
    fn lost(&self) -> bool {
        self.lost()
    }
    fn add(&self) -> SysResult<Visuals> {
        self.add()
    }
    fn remove(&self, v: &Visuals) -> SysResult<()> {
        self.remove(v)
    }
    fn place(&self, v: &Visuals, to: Option<WideRect>) -> SysResult<()> {
        self.place(v, to)
    }
    fn round(&self, v: &Visuals, rect: WideRect, radius: u32) -> SysResult<()> {
        // DirectComposition cuts to rounded corners; on macOS the slot stays square, and the
        // frame's own pixels in the corners hide what lies past the curve.
        #[cfg(windows)]
        {
            self.round(v, rect, radius)
        }
        #[cfg(not(windows))]
        {
            let _ = (v, rect, radius);
            Ok(())
        }
    }
    fn raw_target(&self, v: &Visuals) -> (*mut std::ffi::c_void, *mut std::ffi::c_void) {
        self.raw_target(v)
    }
    fn keep(&self, v: &Visuals) -> Kept {
        self.keep(v)
    }
    fn resize_front(&mut self, size: (u32, u32)) -> SysResult<()> {
        self.resize_front(size)
    }
    fn upload(&self, r: DevRect, pixels: &[u32]) -> SysResult<()> {
        self.upload(r, pixels)
    }
    fn upload_bytes(&self, r: DevRect, bytes: &[u8], stride: u32) -> SysResult<()> {
        self.upload_bytes(r, bytes, stride)
    }
    fn trim(&self, keep: &[DevRect]) -> SysResult<()> {
        self.trim(keep)
    }
    fn commit(&self) -> SysResult<()> {
        self.commit()
    }
}

/// The layers of the host's window.
pub(in crate::host) type Layers = Books<Compositor>;

/// How many frames in a row may find the device lost and make it again. One more and the
/// layers stay down until the application asks ([`Books::rebuild`]): a device that is lost
/// again as soon as it is made would otherwise be made, and the whole window drawn, every
/// frame.
pub(super) const LOST_IN_A_ROW: u8 = 3;

/// The layers of one window: the books and the system's objects, side by side.
pub(in crate::host) struct Books<S: System> {
    slots: Slots,
    /// The system's objects: `None` until the first layer is made, and after a rebuild failed.
    comp: Option<S>,
    /// One per slot, in the same order; empty while `comp` is `None`.
    visuals: Vec<S::Visuals>,
    /// The targets of system objects that were let go of, kept alive until the application
    /// has been told ([`released`](Self::released)): the pointers it holds are not those of
    /// freed objects in any call it gets before `Event::LayersRebuilt`.
    retired: Vec<S::Kept>,
    warp: bool,
    generation: u64,
    /// Frames in a row that found the device lost.
    lost_run: u8,
    scratch: Vec<u32>,
    last: Option<LayerFrame>,
    /// The application asked, during the frame being drawn, that its composition change wait
    /// until this instant at the latest ([`hold`](Self::hold)).
    hold_next: Option<Instant>,
    /// A frame's composition change is waiting for its commit, until this instant at the
    /// latest ([`release`](Self::release), [`due`](Self::due)).
    held_until: Option<Instant>,
}

fn failed(e: Error) -> LayerError {
    LayerError::Failed(e.to_string())
}

impl<S: System> Books<S> {
    /// No layer and no device yet. `warp` asks for the software rasterizer.
    pub(in crate::host) fn new(warp: bool) -> Books<S> {
        Books {
            slots: Slots::default(),
            comp: None,
            visuals: Vec::new(),
            retired: Vec::new(),
            warp,
            generation: 0,
            lost_run: 0,
            scratch: Vec::new(),
            last: None,
            hold_next: None,
            held_until: None,
        }
    }

    /// The devices, made at the first need of them.
    fn ensure(&mut self, hwnd: isize, size: (u32, u32)) -> Result<(), LayerError> {
        if self.comp.is_some() {
            return Ok(());
        }
        let comp = S::make(hwnd, size, self.warp).map_err(failed)?;
        let mut visuals = Vec::with_capacity(self.slots.len());
        for _ in 0..self.slots.len() {
            visuals.push(comp.add().map_err(failed)?);
        }
        self.comp = Some(comp);
        self.visuals = visuals;
        self.slots.reset();
        Ok(())
    }

    /// A new layer on the window `hwnd`, whose client area is `size` device px.
    pub(in crate::host) fn create(
        &mut self,
        hwnd: isize,
        size: (u32, u32),
    ) -> Result<LayerId, LayerError> {
        // Before anything is asked of the system.
        if self.slots.len() >= super::MAX_LAYERS {
            return Err(LayerError::TooManyLayers);
        }
        self.ensure(hwnd, size)?;
        let Some(comp) = self.comp.as_ref() else {
            return Err(LayerError::Failed(String::from("no device")));
        };
        let visuals = comp.add().map_err(failed)?;
        let id = match self.slots.create() {
            Ok(id) => id,
            Err(e) => {
                let _ = comp.remove(&visuals);
                return Err(e);
            }
        };
        self.visuals.push(visuals);
        Ok(id)
    }

    /// Takes the layer out of the window at once: its visuals go, the front surface keeps only
    /// the other slots, and the change is committed. `None` for an unknown id. `Some(true)`
    /// when a call of it failed: what the screen shows is then not known, so the system's
    /// objects were let go of as after any failure ([`fail`](Self::fail)) and the caller has
    /// the application told. `window` is the host's window and its size, for a device that is
    /// made again. The commit takes a held frame's change with it: nothing is held after.
    pub(in crate::host) fn remove(
        &mut self,
        id: LayerId,
        window: Option<(isize, (u32, u32))>,
    ) -> Option<bool> {
        let i = self.slots.remove(id)?;
        if let Some(comp) = self.comp.as_ref()
            && i < self.visuals.len()
        {
            let gone = self.visuals.remove(i);
            let done = comp
                .remove(&gone)
                .and_then(|()| comp.trim(&self.slots.kept()))
                .and_then(|()| comp.commit());
            // Committed or let go of: a held frame's change is not waiting any more.
            self.held_until = None;
            if done.is_err() {
                // The layer's content or its overlay may still be on screen, and no id names
                // it any more.
                self.fail(window);
                return Some(true);
            }
        }
        Some(false)
    }

    pub(in crate::host) fn place(
        &mut self,
        id: LayerId,
        rect: WideRect,
        ground: Rgb,
        radius: u32,
    ) -> Result<(), LayerError> {
        self.slots.place_rounded(id, rect, ground, radius)
    }

    pub(in crate::host) fn hide(&mut self, id: LayerId) -> Result<(), LayerError> {
        self.slots.hide(id)
    }

    /// Whether a layer has this id.
    pub(in crate::host) fn known(&self, id: LayerId) -> bool {
        self.slots.index(id).is_some()
    }

    pub(in crate::host) fn wanted(&self, id: LayerId) -> Option<Placed> {
        self.slots.wanted(id)
    }

    /// What the application attaches the layer's content to.
    pub(in crate::host) fn target(&self, id: LayerId) -> Result<LayerTarget, LayerError> {
        let i = self.slots.index(id).ok_or(LayerError::UnknownLayer)?;
        let (Some(comp), Some(v)) = (self.comp.as_ref(), self.visuals.get(i)) else {
            return Err(LayerError::Failed(String::from("no device")));
        };
        let (visual, device) = comp.raw_target(v);
        Ok(LayerTarget {
            visual,
            device,
            generation: self.generation,
            software: comp.warp(),
        })
    }

    /// Commits what the application set on its targets, and a held frame's change with it.
    pub(in crate::host) fn commit(&mut self) -> Result<(), LayerError> {
        match self.comp.as_ref() {
            Some(comp) => {
                comp.commit().map_err(failed)?;
                self.held_until = None;
                Ok(())
            }
            None => Err(LayerError::Failed(String::from("no device"))),
        }
    }

    /// The frame being drawn keeps its composition change uncommitted until
    /// [`release`](Self::release), [`commit`](Self::commit), a later frame that is not held
    /// (the host draws none while one is held), or `until`, whichever is first. A hold already
    /// in force, or asked before in the same frame, keeps its own instant when that is
    /// earlier.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(in crate::host) fn hold(&mut self, until: Instant) {
        let until = self.held_until.map_or(until, |t| t.min(until));
        self.hold_next = Some(self.hold_next.map_or(until, |t| t.min(until)));
    }

    /// Forgets a hold asked during a frame that brought no layer work (it presented nothing).
    pub(in crate::host) fn drop_hold(&mut self) {
        self.hold_next = None;
    }

    /// Commits a held frame's change now. `Ok(false)` when nothing was held; `Err` when the
    /// commit failed, after which the system's objects were let go of as after any failure
    /// (the caller has the application told). `window` is as for [`remove`](Self::remove).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(in crate::host) fn release(
        &mut self,
        window: Option<(isize, (u32, u32))>,
    ) -> Result<bool, LayerError> {
        if self.held_until.take().is_none() {
            return Ok(false);
        }
        let Some(comp) = self.comp.as_ref() else {
            return Ok(false);
        };
        match comp.commit() {
            Ok(()) => Ok(true),
            Err(e) => {
                self.fail(window);
                Err(failed(e))
            }
        }
    }

    /// The instant a held frame's change is committed at the latest, while one waits.
    pub(in crate::host) fn held_until(&self) -> Option<Instant> {
        self.held_until
    }

    /// Whether a frame's change is held and `now` is past its instant.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(in crate::host) fn due(&self, now: Instant) -> bool {
        self.held_until.is_some_and(|t| now >= t)
    }

    pub(in crate::host) fn last(&self) -> Option<LayerFrame> {
        self.last
    }

    /// The layer whose content shows at device px `(x, y)` with nothing of the toolkit's over
    /// it in the last frame, and its slot ([`Slots::open_layer_at`]).
    pub(in crate::host) fn open_layer_at(&self, x: i64, y: i64) -> Option<(LayerId, WideRect)> {
        self.slots.open_layer_at(x, y)
    }

    /// Whether a press at device px `at` of the frame `bmp` lands on a layer's content with
    /// nothing of the toolkit's over it ([`open_at`]). With no place known for the pointer
    /// (`None`: no move seen yet, or the pointer left) it does not.
    pub(in crate::host) fn open_at(&self, bmp: &Bitmap, at: Option<(i64, i64)>) -> bool {
        at.is_some_and(|(x, y)| open_at(bmp, &self.slots, x, y))
    }

    /// The top-most layer whose slot holds device px `(x, y)`, and the slot.
    pub(in crate::host) fn at(&self, x: i64, y: i64) -> Option<(LayerId, WideRect)> {
        self.slots.at(x, y)
    }

    /// Drops every system object and makes them again, as after a lost device: the layers keep
    /// their ids and their slots, every target is new, and the front surface is empty until
    /// the next frame. On failure nothing of the system's is left, and a later call tries
    /// again. This is the application's asking: the count of lost devices starts again.
    pub(in crate::host) fn rebuild(
        &mut self,
        hwnd: isize,
        size: (u32, u32),
    ) -> Result<(), LayerError> {
        self.take_down();
        self.lost_run = 0;
        self.ensure(hwnd, size)
    }

    /// Lets go of every system object. The layers keep their ids and their slots. What the
    /// targets handed out point at is kept until [`released`](Self::released).
    fn take_down(&mut self) {
        if let Some(comp) = self.comp.take() {
            self.retired
                .extend(self.visuals.iter().map(|v| comp.keep(v)));
        }
        self.visuals.clear();
        self.slots.reset();
        self.generation = self.generation.saturating_add(1);
        // Nothing uncommitted outlives the objects it was set on.
        self.held_until = None;
        self.hold_next = None;
    }

    /// The application has been told (`Event::LayersRebuilt`): the targets of the objects let
    /// go of before are no longer kept alive.
    pub(in crate::host) fn released(&mut self) {
        self.retired.clear();
    }

    /// A system call failed, or the device was found lost: the books no longer match the
    /// system. Everything of the system's is let go of. A lost device is made again, unless
    /// that has been done [`LOST_IN_A_ROW`] frames running or the window is not known; any
    /// other failure would only fail again in the next frame, so the layers stay down until
    /// the application asks for them ([`rebuild`](Self::rebuild)).
    fn fail(&mut self, window: Option<(isize, (u32, u32))>) {
        let lost = self.comp.as_ref().is_some_and(S::lost);
        self.take_down();
        if let (true, Some((hwnd, size))) = (lost && self.lost_run < LOST_IN_A_ROW, window) {
            self.lost_run += 1;
            let _ = self.ensure(hwnd, size);
        }
    }

    /// After a frame's present: brings the layers and the front surface up to the frame `bmp`
    /// (numbered `frame`), of which `presented` (device px) was drawn, and commits. `whole_ok`
    /// false keeps the front surface to the slots at a new size. A frame that asks nothing of
    /// the system makes no system call, not even to ask after the device; a frame that does
    /// asks first, and a lost device is made again here, and the answer says so.
    pub(in crate::host) fn after_present(
        &mut self,
        hwnd: isize,
        frame: u64,
        bmp: &Bitmap,
        presented: &[DevRect],
        whole_ok: bool,
    ) -> After {
        let mut after = After::default();
        // Asked during this frame's draw, so it is this frame's or nothing.
        let hold = self.hold_next.take();
        // No device: no layer was made yet, or a rebuild failed and nothing is tried again
        // until the application asks.
        if self.comp.is_none() {
            return after;
        }
        let size = (bmp.width, bmp.height);
        let mut plan = self
            .slots
            .plan_held(size, presented, whole_ok, hold.is_some());
        after.redraw.clone_from(&plan.redraw);
        if plan.is_empty() {
            self.last = Some(LayerFrame {
                frame,
                whole: false,
                uploaded: 0,
                committed: false,
                held: false,
                key: Default::default(),
                upload: Default::default(),
                commit: Default::default(),
            });
            return after;
        }
        let mut made_again = false;
        if self.comp.as_ref().is_some_and(S::lost) {
            after.reset = true;
            self.fail(Some((hwnd, size)));
            if self.comp.is_none() {
                return after;
            }
            // The books were reset with the devices: this frame is planned again from nothing.
            made_again = true;
            plan = self
                .slots
                .plan_held(size, presented, whole_ok, hold.is_some());
            after.redraw.clone_from(&plan.redraw);
            if plan.is_empty() {
                return after;
            }
        }
        match self.carry_out(frame, bmp, &plan, hold) {
            Ok(report) => {
                self.last = Some(report);
                if !made_again {
                    self.lost_run = 0;
                }
            }
            Err(_) => {
                after.reset = true;
                self.fail(Some((hwnd, size)));
            }
        }
        after
    }

    fn carry_out(
        &mut self,
        frame: u64,
        bmp: &Bitmap,
        plan: &Plan,
        hold: Option<Instant>,
    ) -> SysResult<LayerFrame> {
        let Some(comp) = self.comp.as_mut() else {
            return Err(no_device());
        };
        let started = Instant::now();
        let mut key = std::time::Duration::ZERO;
        let mut uploaded = 0u64;
        if let Some(size) = plan.resize {
            comp.resize_front(size)?;
        }
        if plan.whole {
            let all = (0, 0, bmp.width, bmp.height);
            comp.upload_bytes(all, &bmp.pixels, bmp.width)?;
            uploaded += u64::from(bmp.width) * u64::from(bmp.height);
        }
        for &(i, to) in &plan.moves {
            if let Some(v) = self.visuals.get(i) {
                comp.place(v, to)?;
            }
        }
        for &(i, rect, radius) in &plan.rounds {
            if let Some(v) = self.visuals.get(i) {
                comp.round(v, rect, radius)?;
            }
        }
        for up in &plan.uploads {
            let t = Instant::now();
            let overlay = keyed(bmp, up.rect, up.ground, &mut self.scratch);
            self.slots.note_open(up.slot, up.rect, bmp);
            key += t.elapsed();
            self.slots.wrote(up, overlay);
            if !overlay && up.skip_if_clear {
                continue;
            }
            comp.upload(up.rect, &self.scratch)?;
            uploaded += u64::from(up.rect.2 - up.rect.0) * u64::from(up.rect.3 - up.rect.1);
        }
        if let Some(keep) = &plan.trim {
            comp.trim(keep)?;
        }
        let upload = started.elapsed().saturating_sub(key);
        // A frame whose blocks were all clear and stayed clear changed nothing on screen.
        let changed = plan.resize.is_some()
            || plan.whole
            || !plan.moves.is_empty()
            || plan.trim.is_some()
            || uploaded > 0;
        let t = Instant::now();
        let held = changed && hold.is_some();
        if held {
            // Set on the system's objects, shown at the release.
            self.held_until = hold;
        } else if changed || self.held_until.is_some() {
            // A frame that is not held commits what an earlier held one left too.
            comp.commit()?;
            self.held_until = None;
        }
        Ok(LayerFrame {
            frame,
            whole: plan.whole,
            uploaded,
            committed: changed && !held,
            held,
            key,
            upload,
            commit: if held { Duration::ZERO } else { t.elapsed() },
        })
    }
}

#[cfg(target_os = "macos")]
impl Books<Compositor> {
    /// The inner view of the layer whose target is `ptr`, if any is: what
    /// `Cx::register_focus_child` takes on macOS.
    pub(in crate::host) fn target_view(
        &self,
        ptr: *const std::ffi::c_void,
    ) -> Option<objc2::rc::Retained<objc2_app_kit::NSView>> {
        self.visuals.iter().find_map(|v| v.target_if(ptr))
    }

    /// The layer whose target is `ptr`, if any is.
    pub(in crate::host) fn layer_of_target(&self, ptr: *const std::ffi::c_void) -> Option<LayerId> {
        let i = self
            .visuals
            .iter()
            .position(|v| v.target_if(ptr).is_some())?;
        self.slots.id_at(i)
    }
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;

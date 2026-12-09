//! Windows: the host's layers at work. Keeps the books ([`Slots`]) and the system's objects
//! ([`Compositor`]) side by side and carries each frame's [`Plan`] out. No decision is made
//! here that the model does not make, and no system call that `platform/layers.rs` does not
//! wrap.

use std::time::Instant;

use mdshared_text::Bitmap;

use super::{
    DevRect, LayerError, LayerFrame, LayerId, LayerTarget, Placed, Plan, Slots, WideRect, keyed,
    open_at,
};
use crate::gfx::Rgb;
use crate::platform::layers::{Compositor, Visuals};

/// What a frame's layer work leaves for the host to do.
#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::host) struct After {
    /// Device rectangles to draw again in the next frame.
    pub(in crate::host) redraw: Vec<DevRect>,
    /// The system's objects were dropped during the frame (and made again, when that worked):
    /// everything is to be drawn again and the application told.
    pub(in crate::host) reset: bool,
}

/// The layers of the host's window.
pub(in crate::host) struct Layers {
    slots: Slots,
    /// The system's objects: `None` until the first layer is made, and after a rebuild failed.
    comp: Option<Compositor>,
    /// One per slot, in the same order; empty while `comp` is `None`.
    visuals: Vec<Visuals>,
    warp: bool,
    generation: u64,
    scratch: Vec<u32>,
    last: Option<LayerFrame>,
}

fn failed(e: windows::core::Error) -> LayerError {
    LayerError::Failed(e.to_string())
}

impl Layers {
    /// No layer and no device yet. `warp` asks for the software rasterizer.
    pub(in crate::host) fn new(warp: bool) -> Layers {
        Layers {
            slots: Slots::default(),
            comp: None,
            visuals: Vec::new(),
            warp,
            generation: 0,
            scratch: Vec::new(),
            last: None,
        }
    }

    /// The devices, made at the first need of them.
    fn ensure(&mut self, hwnd: isize, size: (u32, u32)) -> Result<(), LayerError> {
        if self.comp.is_some() {
            return Ok(());
        }
        let comp = Compositor::new(hwnd, size, self.warp).map_err(failed)?;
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
    /// the other slots, and the change is committed. False for an unknown id.
    pub(in crate::host) fn remove(&mut self, id: LayerId) -> bool {
        let Some(i) = self.slots.remove(id) else {
            return false;
        };
        if let Some(comp) = self.comp.as_ref()
            && i < self.visuals.len()
        {
            let gone = self.visuals.remove(i);
            let _ = comp.remove(&gone);
            let _ = comp.trim(&self.slots.kept());
            let _ = comp.commit();
        }
        true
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

    /// Commits what the application set on its targets.
    pub(in crate::host) fn commit(&self) -> Result<(), LayerError> {
        match self.comp.as_ref() {
            Some(comp) => comp.commit().map_err(failed),
            None => Err(LayerError::Failed(String::from("no device"))),
        }
    }

    pub(in crate::host) fn last(&self) -> Option<LayerFrame> {
        self.last
    }

    /// Whether a press at device px `(x, y)` of the frame `bmp` lands on a layer's content
    /// with nothing of the toolkit's over it ([`open_at`]).
    pub(in crate::host) fn open_at(&self, bmp: &Bitmap, x: i64, y: i64) -> bool {
        open_at(bmp, &self.slots, x, y)
    }

    /// Drops every system object and makes them again, as after a lost device: the layers keep
    /// their ids and their slots, every target is new, and the front surface is empty until
    /// the next frame. On failure nothing of the system's is left, and a later call tries
    /// again.
    pub(in crate::host) fn rebuild(
        &mut self,
        hwnd: isize,
        size: (u32, u32),
    ) -> Result<(), LayerError> {
        self.take_down();
        self.ensure(hwnd, size)
    }

    /// Lets go of every system object. The layers keep their ids and their slots.
    fn take_down(&mut self) {
        self.visuals.clear();
        self.comp = None;
        self.slots.reset();
        self.generation = self.generation.saturating_add(1);
    }

    /// After a frame's present: brings the layers and the front surface up to the frame `bmp`
    /// (numbered `frame`), of which `presented` (device px) was drawn, and commits. `whole_ok`
    /// false keeps the front surface to the slots at a new size. A lost device is made again
    /// here, and the answer says so.
    pub(in crate::host) fn after_present(
        &mut self,
        hwnd: isize,
        frame: u64,
        bmp: &Bitmap,
        presented: &[DevRect],
        whole_ok: bool,
    ) -> After {
        let mut after = After::default();
        if self.slots.len() == 0 && self.comp.is_none() {
            return after;
        }
        let size = (bmp.width, bmp.height);
        match self.comp.as_ref() {
            // A rebuild failed: nothing is tried again until the application asks.
            None => return after,
            Some(comp) if comp.lost() => {
                after.reset = true;
                if self.rebuild(hwnd, size).is_err() {
                    return after;
                }
            }
            Some(_) => {}
        }
        let plan = self.slots.plan(size, presented, whole_ok);
        after.redraw.clone_from(&plan.redraw);
        if plan.is_empty() {
            self.last = Some(LayerFrame {
                frame,
                whole: false,
                uploaded: 0,
                committed: false,
                key: Default::default(),
                upload: Default::default(),
                commit: Default::default(),
            });
            return after;
        }
        match self.carry_out(frame, bmp, &plan) {
            Ok(report) => self.last = Some(report),
            Err(_) => {
                // The books no longer match the system. A lost device is made again; any
                // other failure would only fail again in the next frame, so the layers are
                // taken down and stay down until the application asks for them again.
                after.reset = true;
                if self.comp.as_ref().is_some_and(Compositor::lost) {
                    let _ = self.rebuild(hwnd, size);
                } else {
                    self.take_down();
                }
            }
        }
        after
    }

    fn carry_out(
        &mut self,
        frame: u64,
        bmp: &Bitmap,
        plan: &Plan,
    ) -> windows::core::Result<LayerFrame> {
        let Some(comp) = self.comp.as_mut() else {
            return Err(windows::core::Error::empty());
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
        for up in &plan.uploads {
            let t = Instant::now();
            let overlay = keyed(bmp, up.rect, up.ground, &mut self.scratch);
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
        if changed {
            comp.commit()?;
        }
        Ok(LayerFrame {
            frame,
            whole: plan.whole,
            uploaded,
            committed: changed,
            key,
            upload,
            commit: t.elapsed(),
        })
    }
}

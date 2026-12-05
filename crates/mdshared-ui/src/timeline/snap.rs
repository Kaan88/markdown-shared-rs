//! Resting offsets and the handoff from a snap animation back to direct input.
//! The application still owns the clock and drives the animator each frame.

use std::hash::Hash;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::{Rows, Timeline};

/// Keeps the last shown offset without making the read-only drawing call borrow the model
/// mutably. Each value is independent. The atomics preserve Timeline's thread-safety and
/// allow its clones to keep their own copy of the last frame.
#[derive(Debug)]
pub(super) struct SnapMotion {
    pub(super) active: bool,
    shown: AtomicU32,
    restart: AtomicU32,
}

const UNSET: u32 = f32::NAN.to_bits();

impl Default for SnapMotion {
    fn default() -> Self {
        Self {
            active: false,
            shown: AtomicU32::new(UNSET),
            restart: AtomicU32::new(UNSET),
        }
    }
}

impl Clone for SnapMotion {
    fn clone(&self) -> Self {
        Self {
            active: self.active,
            shown: AtomicU32::new(self.shown.load(Relaxed)),
            restart: AtomicU32::new(self.restart.load(Relaxed)),
        }
    }
}

impl SnapMotion {
    pub(super) fn record(&self, shown: f32) {
        self.shown.store(shown.to_bits(), Relaxed);
    }

    pub(super) fn restart_from(&mut self, shown: f64) {
        *self.restart.get_mut() = (shown as f32).to_bits();
    }

    pub(super) fn take_restart(&self) -> Option<f32> {
        let shown = f32::from_bits(self.restart.swap(UNSET, Relaxed));
        shown.is_finite().then_some(shown)
    }
}

impl<K: Clone + Eq + Hash> Timeline<K> {
    /// If a snap is still on its way, direct input starts from the frame the person saw.
    pub(super) fn interrupted_snap_offset(&self) -> Option<f64> {
        if !self.snap_motion.active {
            return None;
        }
        let shown = f64::from(f32::from_bits(self.snap_motion.shown.load(Relaxed)));
        let shown = shown.clamp(0.0, self.scroll.max().0);
        (shown.is_finite() && shown != f64::from(self.scroll.offset().0 as f32)).then_some(shown)
    }

    pub(super) fn snap_scroll(&mut self, wheel_start: Option<f64>) -> bool {
        let width = f64::from(self.column_w);
        if width <= 0.0 {
            return false;
        }
        let target = self.snap_target(width, wheel_start);
        self.snap_to(target)
    }

    /// Keep the newly revealed column whole. The first usable edge puts its right end inside
    /// the view. The last usable edge is its left end. The scroll limit can also be an edge.
    pub(super) fn snap_revealed(&mut self, rows: Rows, i: usize) -> bool {
        let (width, view) = (f64::from(rows.row_h), f64::from(rows.view));
        if !(width.is_finite() && width > 0.0 && view.is_finite() && view >= width) {
            return false;
        }
        let left = i as f64 * width;
        let first = ((left + width - view) / width).ceil().max(0.0) * width;
        let max = self.scroll.max().0;
        let target = self
            .snap_target(width, None)
            .clamp(first.min(left).min(max), left.min(max));
        self.snap_to(target)
    }

    fn snap_target(&self, width: f64, wheel_start: Option<f64>) -> f64 {
        let offset = self.scroll.offset().0;
        let lower = (offset / width).floor() * width;
        let upper = (lower + width).min(self.scroll.max().0);
        let nearest = if offset - lower < upper - offset {
            lower
        } else {
            upper
        };
        let movement = offset - nearest;
        let threshold = (width / 10.0).max(8.0);
        if wheel_start == Some(nearest) && movement.abs() >= threshold {
            if movement > 0.0 { upper } else { lower }
        } else {
            nearest
        }
    }

    fn snap_to(&mut self, target: f64) -> bool {
        let moved = self.page_to(target);
        self.snap_motion.active |= moved;
        moved
    }
}

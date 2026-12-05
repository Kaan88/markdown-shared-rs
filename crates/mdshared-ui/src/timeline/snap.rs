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
    /// The last drawn position, when an opt-in Timeline glide is still on its way.
    pub(super) fn shown_while_gliding(&self) -> Option<f64> {
        if !(self.snap_to_columns && self.glide) {
            return None;
        }
        let shown = f64::from(f32::from_bits(self.snap_motion.shown.load(Relaxed)));
        let shown = shown.clamp(0.0, self.scroll.max().0);
        (shown.is_finite() && shown != f64::from(self.scroll.offset().0 as f32)).then_some(shown)
    }

    /// Reports and clears scrolling done by [`Self::press`], [`Self::set_points`],
    /// [`Self::select`] or [`Self::select_key`] while snapping is enabled. Redraw if this
    /// returns `true` even when the call's own result only reports a hit or selection.
    /// The flag stays set until it is read or snapping is turned off.
    pub fn take_scrolled(&mut self) -> bool {
        std::mem::take(&mut self.scrolled)
    }

    pub(super) fn record_scroll(&mut self, before: f64) {
        self.scrolled |= self.snap_to_columns && self.scroll.offset().0 != before;
    }

    pub(super) fn snap_scroll(&mut self, wheel_start: Option<f64>) -> bool {
        let width = f64::from(self.column_w);
        if width <= 0.0 {
            return false;
        }
        let target = self.snap_target(width, self.scroll.offset().0, wheel_start);
        self.snap_to(target)
    }

    pub(super) fn select_with(&mut self, rows: Rows, i: usize) -> (bool, bool) {
        let changed = self.set_selected(Some(i));
        let moved = if !changed && self.wheel_start.is_some() {
            self.finish_wheel()
        } else {
            self.reveal_with(rows, i)
        };
        (changed, moved)
    }

    /// Brings column `i` wholly into view using the current scroll geometry.
    pub(super) fn reveal(&mut self, i: usize) {
        self.reveal_with(self.current_rows(), i);
    }

    pub(super) fn current_rows(&self) -> Rows {
        Rows {
            row_h: self.column_w,
            view: self.scroll.view().0 as f32,
            count: self.points.len(),
            scroll: self.scroll.offset().0 as f32,
        }
    }

    pub(super) fn reveal_with(&mut self, rows: Rows, i: usize) -> bool {
        let pending = self.wheel_start.take().is_some();
        if rows.row_h.is_nan() || rows.row_h <= 0.0 || rows.view.is_nan() || rows.view <= 0.0 {
            return pending && self.snap_scroll(None);
        }
        let to = f64::from(rows.reveal(i));
        if self.snap_to_columns && (pending || to != self.scroll.offset().0) {
            self.snap_revealed(rows, i, to)
        } else {
            self.page_to(to)
        }
    }

    /// Project the ordinary reveal onto resting places, keeping the selected column in view.
    /// For a narrow view only the column's left edge or the scroll limit can show the column.
    fn snap_revealed(&mut self, rows: Rows, i: usize, to: f64) -> bool {
        let (width, view) = (f64::from(rows.row_h), f64::from(rows.view));
        if !(width.is_finite() && view.is_finite()) {
            return self.snap_scroll(None);
        }
        let left = i as f64 * width;
        let right = left + width;
        let max = self.scroll.max().0;
        let left = left.min(max);
        let (first, last) = if view < width {
            (left, if max < right { max } else { left })
        } else {
            let first = ((right - view) / width).ceil().max(0.0) * width;
            (first.min(left), left)
        };
        let nearest = self.snap_target(width, to.clamp(0.0, max), None);
        self.snap_to(nearest.clamp(first, last))
    }

    fn snap_target(&self, width: f64, offset: f64, wheel_start: Option<f64>) -> f64 {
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

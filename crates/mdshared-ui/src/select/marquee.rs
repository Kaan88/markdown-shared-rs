//! A rubber band in a vertically scrolling list. The application owns the selection, the
//! hit test for draggable content, pointer capture and the timer. No file drag starts here.

use super::{Mods, Rows, Selection};
use crate::dnd::{AutoScroll, Drag};
use crate::gfx::{Painter, Rect};
use crate::theme::Palette;
use std::time::Instant;

#[derive(Clone, Debug)]
struct Origin {
    x: f32,
    y: f64,
    mods: Mods,
    base: Selection,
}

/// One list's primary-button gesture. Give it the body only (no header or scrollbar).
/// While held, draw [`preview`](Self::preview) in preference to the committed selection.
/// Call [`drag`](Self::drag) on moves, after a wheel scroll and at the release position,
/// then [`release`](Self::release) to commit. Cancel before replacing or reordering rows,
/// on Escape and on a lost press. The committed selection stays untouched until release.
#[derive(Clone, Debug, Default)]
pub struct Marquee {
    drag: Drag<Origin, ()>,
    // Preserve motion smaller than one f32 scroll step between ticks.
    scroll: Option<(Instant, f64)>,
    preview: Selection,
}

fn valid(rows: &Rows, area: Rect) -> bool {
    area.w > 0.0
        && area.h > 0.0
        && rows.row_h > 0.0
        && rows.view > 0.0
        && [
            area.x,
            area.y,
            area.right(),
            area.bottom(),
            rows.scroll,
            rows.row_h,
            rows.view,
        ]
        .iter()
        .all(|v| v.is_finite())
}

impl Marquee {
    /// Arms a possible band. Pass `true` for `on_item` on the actual icon or name, not
    /// the whole name column: those presses belong to the application's item drag.
    /// Returns false there, outside the body, for bad geometry or if already held.
    /// A press beside a row or below the last one is empty space.
    pub fn press(
        &mut self,
        rows: &Rows,
        area: Rect,
        at: (f32, f32),
        on_item: bool,
        mods: Mods,
        selection: &Selection,
    ) -> bool {
        let (x, y) = at;
        if on_item || self.drag.is_pressed() || !valid(rows, area) || !area.contains(x, y) {
            return false;
        }
        let origin = Origin {
            x: x - area.x,
            y: content_y(y, area, rows),
            mods,
            base: Selection {
                anchor: selection.anchor,
                cursor: selection.cursor,
                runs: if mods.ctrl {
                    selection.runs.clone()
                } else {
                    Vec::new()
                },
            },
        };
        self.drag.press(x, y, origin, area);
        true
    }

    /// The whole band in this frame's coordinates, including its scrolled-off part.
    /// None until the pointer leaves the [`crate::dnd::THRESHOLD`] square. The moving end
    /// stops at the viewport edge; the fixed end stays on the content where it started.
    pub fn band(&self, rows: &Rows, area: Rect) -> Option<Rect> {
        let (x, y) = self.drag.pointer()?;
        let from = self.drag.source()?;
        if !valid(rows, area) {
            return None;
        }
        let a = (
            area.x + from.x,
            area.y + (from.y - f64::from(rows.scroll)) as f32,
        );
        let b = (
            x.clamp(area.x, area.right()),
            y.clamp(area.y, area.bottom()),
        );
        Some(crate::grid::band_rect(a, b))
    }

    /// Recomputes the preview from the press, even when only the scroll has changed.
    /// Returns true for an active band (redraw). Plain replaces, Ctrl adds as in
    /// [`Selection::set_band`]. Shift includes the run back to the old anchor, Ctrl+Shift
    /// adds that run. The cursor follows the moving end, even going upwards.
    pub fn drag(&mut self, rows: &Rows, area: Rect, at: (f32, f32)) -> bool {
        if !valid(rows, area) || !at.0.is_finite() || !at.1.is_finite() {
            return false;
        }
        self.drag.move_to(at.0, at.1);
        let Some(from) = self.drag.source() else {
            return false;
        };
        // Both ends are already inside the list's horizontal extent. Never recover a
        // content coordinate from the rounded drawing rectangle after a scroll.
        let end = content_y(at.1.clamp(area.y, area.bottom()), area, rows);
        let height = f64::from(rows.row_h);
        let start = (from.y.min(end) / height).floor() as usize;
        let stop = if from.y == end {
            start.saturating_add(1)
        } else {
            (from.y.max(end) / height).ceil() as usize
        };
        let mut run = start..stop.min(rows.count);
        let s = &mut self.preview;
        if from.mods.ctrl {
            s.runs.clone_from(&from.base.runs);
        } else {
            s.clear();
        }
        s.cursor = from.base.cursor;
        s.anchor = from.base.anchor;
        s.truncate(rows.count);
        if !run.is_empty() {
            let (first, last) = if end < from.y {
                (run.end - 1, run.start)
            } else {
                (run.start, run.end - 1)
            };
            let anchor = if from.mods.shift {
                s.anchor.or(s.cursor).unwrap_or(first)
            } else {
                first
            };
            run.start = run.start.min(anchor);
            run.end = run.end.max(anchor + 1);
            s.insert(run);
            s.anchor = Some(anchor);
            s.cursor = Some(last);
        }
        true
    }

    /// The selection to display, or None when idle or still within the click threshold.
    pub fn preview(&self) -> Option<&Selection> {
        self.drag.is_dragging().then_some(&self.preview)
    }

    /// Call after a drag and on each requested tick. Updates the vertical scroll and
    /// preview even with a stationary pointer. True asks for another tick after
    /// [`crate::dnd::FRAME`] (or the application's interval, e.g. 30 ms); false stops
    /// the timer. Use the body's height as `rows.view`.
    pub fn tick(&mut self, rows: &mut Rows, area: Rect, now: Instant) -> bool {
        let Some(at) = self.drag.pointer() else {
            return false;
        };
        if !valid(rows, area) {
            self.scroll = None;
            return false;
        }
        let speed = AutoScroll::new().speed(area.y, area.bottom(), at.1);
        let max = rows.max_scroll();
        if !max.is_finite()
            || speed == 0.0
            || (speed < 0.0 && rows.scroll <= 0.0)
            || (speed > 0.0 && rows.scroll >= max)
        {
            self.scroll = None;
            return false;
        }
        let (last, previous) = self.scroll.unwrap_or((now, f64::from(rows.scroll)));
        let offset = if previous as f32 == rows.scroll {
            previous
        } else {
            f64::from(rows.scroll)
        };
        let dt = now
            .saturating_duration_since(last)
            .min(crate::dnd::MAX_STEP);
        let next = (offset + f64::from(speed) * dt.as_secs_f64()).clamp(0., f64::from(max));
        self.scroll = Some((now, next));
        rows.scroll = next as f32;
        self.drag(rows, area, at);
        true
    }

    /// Commits a band and returns true. False leaves the selection alone: for a press
    /// accepted but never dragged, let the application handle its usual click.
    pub fn release(&mut self, selection: &mut Selection) -> bool {
        let dragged = self.drag.is_dragging();
        if dragged {
            *selection = std::mem::take(&mut self.preview);
        }
        self.cancel();
        dragged
    }

    /// Discards a press or a preview. Returns whether either was held.
    pub fn cancel(&mut self) -> bool {
        self.scroll = None;
        self.preview.reset();
        self.drag.cancel().is_some()
    }
}

fn content_y(y: f32, area: Rect, rows: &Rows) -> f64 {
    f64::from(y) - f64::from(area.y) + f64::from(rows.scroll)
}

impl crate::press::LetGo for Marquee {
    fn let_go(&mut self) -> bool {
        self.cancel()
    }
}

/// Draws a translucent accent wash and an inset accent edge over the rows. Clips to
/// the body without drawing a false horizontal edge where the band scrolled out.
/// A horizontal or vertical drag still draws a line. Nothing is drawn before a drag.
pub fn draw_marquee(p: &mut Painter, pal: &Palette, rows: &Rows, area: Rect, marquee: &Marquee) {
    let Some(b) = marquee.band(rows, area) else {
        return;
    };
    let clip = p.clip(area);
    let top = b.y.max(area.y);
    let bottom = b.bottom().min(area.bottom());
    let w = b.w.max(1.0);
    let h = (bottom - top).max(1.0);
    p.fill_a(Rect::new(b.x, top, w, h), pal.accent, 0.12);
    for x in [b.x, b.x + w - 1.0] {
        p.fill(Rect::new(x, top, 1.0, h), pal.accent);
    }
    if b.y >= area.y {
        p.fill(Rect::new(b.x, top, w, 1.0), pal.accent);
    }
    if b.bottom() <= area.bottom() {
        p.fill(Rect::new(b.x, top + h - 1.0, w, 1.0), pal.accent);
    }
    p.restore(clip);
}

#[cfg(test)]
#[path = "marquee_tests.rs"]
mod tests;

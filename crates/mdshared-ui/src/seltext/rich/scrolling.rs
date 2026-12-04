//! The scrollers of a [`RichView`]: the bars' geometry and pointer, and the scrolling of a drag
//! that goes past a window's edge. Two kinds of deadline share one timer name, so
//! [`deadline`](RichView::deadline) is the earlier of the bar's repeat and the edge scroll, and
//! [`tick`](RichView::tick) does whichever is due.

use super::{Axis, Drag, Flow, Outcome, RichView, Scroller};
use crate::scroll::{BarOutcome, Bars, bar_at, hscrollbar, scrollbar};
use crate::viewport::Viewport;
use std::time::{Duration, Instant};

/// How often a drag held past a window's edge scrolls it again.
const EDGE_INTERVAL: Duration = Duration::from_millis(16);

/// The most a step of the edge scroll moves, in px.
const MAX_STEP: f32 = 24.0;

/// A length that is a number, not negative.
fn sane(v: f32) -> f64 {
    if v.is_finite() {
        f64::from(v.max(0.0))
    } else {
        0.0
    }
}

impl Scroller {
    /// The bars of this scroller at `offset`, the vertical first as [`Bars`] has them; `(None,
    /// None)` while the content fits or the rectangle is too small for a bar.
    pub(super) fn bars(&self, offset: f32) -> Bars {
        if !self.overflows() {
            return (None, None);
        }
        match self.axis {
            Axis::Across => (
                None,
                hscrollbar(self.rect, self.extent, self.rect.w, offset),
            ),
            Axis::Down => (scrollbar(self.rect, self.extent, self.rect.h, offset), None),
        }
    }

    /// A viewport for one call of the bar's pointer model: the content, the window and the
    /// offset along the axis.
    fn viewport(&self, offset: f32) -> Viewport {
        let (w, h, e) = (sane(self.rect.w), sane(self.rect.h), sane(self.extent));
        let mut vp = match self.axis {
            Axis::Across => Viewport::new((e, h), (w, h)),
            Axis::Down => Viewport::new((w, e), (w, h)),
        };
        vp.offset = match self.axis {
            Axis::Across => (f64::from(offset), 0.0),
            Axis::Down => (0.0, f64::from(offset)),
        };
        vp
    }

    /// Which side of the window `at` is on along the axis: -1 before it, 1 after it, 0 inside
    /// it or while the content fits.
    fn side(&self, at: (f32, f32)) -> i32 {
        if !self.overflows() {
            return 0;
        }
        let view = self.view();
        let (v, lo, hi) = match self.axis {
            Axis::Across => (at.0, view.x, view.right()),
            Axis::Down => (at.1, view.y, view.bottom()),
        };
        if v < lo {
            -1
        } else if v >= hi {
            1
        } else {
            0
        }
    }

    /// How far `at` is past the window's edge on `side`, in px.
    fn beyond(&self, at: (f32, f32), side: i32) -> f32 {
        let view = self.view();
        let (v, lo, hi) = match self.axis {
            Axis::Across => (at.0, view.x, view.right()),
            Axis::Down => (at.1, view.y, view.bottom()),
        };
        if side < 0 { lo - v } else { v - hi }
    }
}

/// What a bar's answer means to the caller of the view.
fn outcome(out: BarOutcome) -> Outcome {
    if out.changed || out.scrolled {
        Outcome::Redraw
    } else {
        Outcome::Taken
    }
}

impl RichView {
    /// The scroller whose bar holds `(x, y)`, with its bars.
    pub(super) fn bar_hit<'a>(
        &self,
        flow: &Flow<'a>,
        x: f32,
        y: f32,
    ) -> Option<(&'a Scroller, Bars)> {
        let geo = self.geo(flow);
        flow.scrollers.iter().find_map(|sc| {
            let bars = sc.bars(geo.offset(sc));
            bar_at(bars, x, y).map(|_| (sc, bars))
        })
    }

    /// Runs `f` on the bar's pointer with a viewport for the scroller `id`, and keeps the offset
    /// it left. `None` when the flow has no such scroller.
    fn with_bar<R>(
        &mut self,
        flow: &Flow,
        id: u64,
        f: impl FnOnce(&mut crate::scroll::BarPointer, &mut Viewport, Bars) -> R,
    ) -> Option<R> {
        let sc = flow.scroller(id)?;
        let offset = self.geo(flow).offset(sc);
        let mut vp = sc.viewport(offset);
        let bars = sc.bars(offset);
        let out = f(&mut self.bar, &mut vp, bars);
        let to = match sc.axis {
            Axis::Across => vp.at().0,
            Axis::Down => vp.at().1,
        } as f32;
        if to != offset {
            self.set_offset(id, to);
        }
        Some(out)
    }

    /// A press on a bar: the bar's, and nothing else's. `None` when the point is on no bar.
    pub(super) fn bar_press(
        &mut self,
        flow: &Flow,
        x: f32,
        y: f32,
        now: Instant,
    ) -> Option<Outcome> {
        let Some((sc, _)) = self.bar_hit(flow, x, y) else {
            // A bar held from an earlier press whose release was lost is let go.
            self.bar.cancel();
            self.bar_owner = None;
            return None;
        };
        if self.bar_owner != Some(sc.id) {
            self.bar.leave();
        }
        self.bar_owner = Some(sc.id);
        self.hovered = None;
        let out = self.with_bar(flow, sc.id, |bar, vp, bars| bar.press(vp, bars, x, y, now))?;
        Some(outcome(out))
    }

    /// A move while a bar is held, or over a bar, or off the bar it was over. `None` when the
    /// bars have nothing to do with it and the text takes the move.
    pub(super) fn bar_move(&mut self, flow: &Flow, x: f32, y: f32) -> Option<Outcome> {
        if self.bar.held().is_some() {
            let Some(id) = self.bar_owner else {
                self.bar.cancel();
                return None;
            };
            let Some(out) =
                self.with_bar(flow, id, |bar, vp, bars| bar.pointer_move(vp, bars, x, y))
            else {
                self.bar.cancel();
                self.bar_owner = None;
                return Some(Outcome::Redraw);
            };
            return Some(outcome(out));
        }
        let Some(id) = self.bar_hit(flow, x, y).map(|(sc, _)| sc.id) else {
            // Off the bar it was hovering: it lets go of its highlight, and the text takes the
            // move.
            if self.bar_owner.take().is_some() {
                self.bar.leave();
            }
            return None;
        };
        if self.bar_owner != Some(id) {
            self.bar.leave();
        }
        self.bar_owner = Some(id);
        let hover_gone = self.hovered.take().is_some();
        let out = self.with_bar(flow, id, |bar, vp, bars| bar.pointer_move(vp, bars, x, y))?;
        Some(if hover_gone {
            Outcome::Redraw
        } else {
            outcome(out)
        })
    }

    /// The release of a press the bar holds. `None` when it holds none.
    pub(super) fn bar_release(&mut self, flow: &Flow, x: f32, y: f32) -> Option<Outcome> {
        self.bar.held()?;
        let id = self.bar_owner?;
        let out = self.with_bar(flow, id, |bar, _, bars| bar.release(bars, x, y));
        Some(match out {
            Some(out) => outcome(out),
            None => {
                self.bar.cancel();
                self.bar_owner = None;
                Outcome::Redraw
            }
        })
    }

    /// Which side of its scroller's window a held drag is on: 0 when it is inside, holds no
    /// scroller or the scroller is not in the flow.
    pub(super) fn edge_side(&self, flow: &Flow, drag: Drag) -> i32 {
        drag.scroller
            .and_then(|id| flow.scroller(id))
            .map_or(0, |sc| sc.side(drag.at))
    }

    /// One step of the scroll a drag past a window's edge does: moves the offset towards the
    /// pointer, extends the selection to the piece it now lands in, and sets the next deadline
    /// while there is more to scroll. Returns whether anything moved.
    pub(super) fn edge_step(&mut self, flow: &Flow, now: Instant) -> bool {
        self.edge = None;
        let Some(drag) = self.drag else {
            return false;
        };
        let Some(sc) = drag.scroller.and_then(|id| flow.scroller(id)) else {
            return false;
        };
        let side = sc.side(drag.at);
        if side == 0 {
            return false;
        }
        let before = (self.caret, self.offset(sc.id));
        let step = sc.beyond(drag.at, side).clamp(2.0, MAX_STEP);
        let offset = self.geo(flow).offset(sc);
        let to = (offset + side as f32 * step).clamp(0.0, sc.max_offset());
        self.set_offset(sc.id, to);
        self.extend_drag(flow, drag.scroller, drag.at.0, drag.at.1);
        let more = if side < 0 {
            to > 0.0
        } else {
            to < sc.max_offset()
        };
        let moved = to != offset;
        if more && moved {
            self.edge = now.checked_add(EDGE_INTERVAL);
        }
        before != (self.caret, self.offset(sc.id))
    }

    /// When the view next needs a call to [`tick`](Self::tick): the earlier of the bar's repeat
    /// (a held track) and the scroll of a drag held past a window's edge. `None` when neither is
    /// due. A hosted view sets its timer from this.
    pub fn deadline(&self) -> Option<Instant> {
        [self.edge, self.bar.deadline()].into_iter().flatten().min()
    }

    /// Does what is due at `now`: pages a held track again, scrolls a drag held past an edge.
    /// [`Outcome::Redraw`] when something moved, [`Outcome::Taken`] when a deadline passed
    /// without a change, [`Outcome::Unused`] when nothing was due (including a clock that has
    /// not reached the deadline yet).
    pub fn tick(&mut self, flow: &Flow, now: Instant) -> Outcome {
        if !flow.usable() {
            self.edge = None;
            return Outcome::Unused;
        }
        self.sync(flow);
        let mut due = false;
        let mut moved = false;
        if self.bar.deadline().is_some_and(|at| now >= at)
            && let Some(id) = self.bar_owner
        {
            due = true;
            match self.with_bar(flow, id, |bar, vp, bars| bar.tick(vp, bars, now)) {
                Some(out) => moved |= out.changed || out.scrolled,
                None => {
                    self.bar.cancel();
                    self.bar_owner = None;
                    moved = true;
                }
            }
        }
        if self.edge.is_some_and(|at| now >= at) {
            due = true;
            moved |= self.edge_step(flow, now);
        }
        match (due, moved) {
            (_, true) => Outcome::Redraw,
            (true, false) => Outcome::Taken,
            (false, _) => Outcome::Unused,
        }
    }
}

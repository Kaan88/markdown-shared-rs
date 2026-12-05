//! Per-event geometry for a text area inside a scrolling pane. The application owns the
//! pane, its scroll position, and the painter clip.

use super::Area;
use crate::gfx::Rect;

/// A text area's full layout and the pane that limits its visible input. Pass a fresh value
/// each time the pane or layout moves. Use the full layout for drawing and caret geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputArea {
    pub(super) layout: Area,
    pub(super) clip: Option<Rect>,
}

impl Area {
    /// Limits fresh pointer hits and keyboard menu anchors to the part of this area within
    /// `clip`, in logical client coordinates. An empty intersection pauses a held drag. A
    /// text grab also pauses when the pane shows just the scrollbar gutter.
    pub fn with_hit_clip(self, clip: Rect) -> InputArea {
        InputArea {
            layout: self,
            clip: Some(clip),
        }
    }

    pub(super) fn unclipped(self) -> InputArea {
        InputArea {
            layout: self,
            clip: None,
        }
    }
}

impl InputArea {
    /// The original area, including the full rectangle used for wrapping and the scrollbars.
    pub fn layout(&self) -> Area {
        self.layout
    }

    /// The positive intersection of the layout and pane in logical pixels. Returns `None`
    /// for an invalid layout, a nonfinite or empty pane, or rectangles that only touch or
    /// are disjoint. A positive visible strip can be narrower than a scrollbar gutter.
    pub fn visible(&self) -> Option<Rect> {
        let bounds = self.bounds()?;
        Some(if bounds == Bounds::of(self.layout.rect) {
            self.layout.rect
        } else {
            bounds.rect()
        })
    }

    /// Whether a finite point is inside both the layout and pane. The right and bottom
    /// edges are excluded at every scale.
    pub fn contains(&self, at: (f32, f32)) -> bool {
        self.bounds().is_some_and(|r| r.contains(at))
    }

    /// The positive part of the given caret rectangle inside the visible area. Use this to
    /// place an IME candidate window. If it returns `None` and the editor keeps IME focus,
    /// keep IME permission on and skip placement.
    pub fn visible_caret(&self, caret: Rect) -> Option<Rect> {
        let original = Bounds::checked(caret)?;
        let visible = self.bounds()?.intersect(original)?;
        Some(if visible == original {
            caret
        } else {
            visible.rect()
        })
    }

    pub(super) fn bounds(&self) -> Option<Bounds> {
        if !self.layout.valid() {
            return None;
        }
        let layout = Bounds::of(self.layout.rect);
        match self.clip {
            Some(clip) => layout.intersect(Bounds::checked(clip)?),
            None => Some(layout),
        }
    }
}

/// Keep the original edges for hit testing and projection. Storing their difference as a
/// width or height and then adding it back can round a fractional far edge.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Bounds {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Bounds {
    pub(super) fn of(r: Rect) -> Self {
        Self {
            left: r.x,
            top: r.y,
            right: r.right(),
            bottom: r.bottom(),
        }
    }

    fn checked(r: Rect) -> Option<Self> {
        let bounds = Self::of(r);
        (r.w.is_finite()
            && r.h.is_finite()
            && r.w > 0.0
            && r.h > 0.0
            && [bounds.left, bounds.top, bounds.right, bounds.bottom]
                .into_iter()
                .all(f32::is_finite))
        .then_some(bounds)
    }

    pub(super) fn intersect(self, other: Self) -> Option<Self> {
        let both = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        (both.right > both.left && both.bottom > both.top).then_some(both)
    }

    fn rect(self) -> Rect {
        Rect::new(
            self.left,
            self.top,
            self.right - self.left,
            self.bottom - self.top,
        )
    }

    fn contains(self, (x, y): (f32, f32)) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub(super) fn project(self, at: (f32, f32)) -> (f32, f32) {
        self.project_on_cut_sides(at, None)
    }

    /// When the text viewport is given, only clip sides that hide some of that viewport.
    pub(super) fn project_on_cut_sides(
        self,
        (mut x, mut y): (f32, f32),
        full: Option<Self>,
    ) -> (f32, f32) {
        if x < self.left && full.is_none_or(|v| self.left > v.left) {
            x = self.left;
        } else if x >= self.right && full.is_none_or(|v| self.right < v.right) {
            x = self.right.next_down().max(self.left);
        }
        if y < self.top && full.is_none_or(|v| self.top > v.top) {
            y = self.top;
        } else if y >= self.bottom && full.is_none_or(|v| self.bottom < v.bottom) {
            y = self.bottom.next_down().max(self.top);
        }
        (x, y)
    }
}

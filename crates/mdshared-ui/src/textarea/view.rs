//! The view of a text area: where the caret is on screen, bringing it into view, the byte under
//! a point, the rectangles of a range, and the paragraphs that show.

use std::ops::Range;

use parley::Affinity;

use super::layout::{Geo, Shaped};
use super::{Area, TextArea};
use crate::gfx::{Gfx, Rect};

impl TextArea {
    /// The caret's rectangle in the area, logical px, at the current scroll: one pixel wide,
    /// as tall as its line. `None` when the area cannot show text.
    pub fn caret_rect(&mut self, gfx: &mut Gfx, area: Area) -> Option<Rect> {
        let geo = self.geo(area)?;
        self.settle(gfx, &geo);
        Some(self.caret_rect_in(gfx, &geo))
    }

    pub(super) fn caret_rect_in(&mut self, gfx: &mut Gfx, geo: &Geo) -> Rect {
        let (para, _, x, ly, lh) = self.caret_place(gfx, geo);
        let (tp, tdy) = self.top(gfx, geo);
        let y = geo.view.y + self.offset_between(gfx, geo, (tp, tdy), para) + ly;
        let x = geo.view.x - self.scroll.x + x;
        Rect::new(x, y, (1.0 / geo.scale).max(1.0), lh)
    }

    /// How far below the top of the view paragraph `para` starts (negative above it), shaping
    /// the paragraphs between: callers ask only about paragraphs near the view.
    pub(super) fn offset_between(
        &mut self,
        gfx: &mut Gfx,
        geo: &Geo,
        (tp, tdy): (usize, f32),
        para: usize,
    ) -> f32 {
        if para >= tp {
            let mut y = -tdy;
            for i in tp..para {
                y += self.height(gfx, geo, i);
            }
            y
        } else {
            let mut y = -tdy;
            for i in (para..tp).rev() {
                y -= self.height(gfx, geo, i);
            }
            y
        }
    }

    /// Brings the caret into view if a change asked for it ([`TextArea::reveal`]), and holds
    /// the scroll inside the text.
    pub(super) fn settle(&mut self, gfx: &mut Gfx, geo: &Geo) {
        if std::mem::take(&mut self.reveal) {
            self.reveal_caret(gfx, geo);
        }
        self.scroll_x(geo, 0.0);
    }

    /// Scrolls as little as shows the caret's whole line (and, without wrapping, its x).
    pub(super) fn reveal_caret(&mut self, gfx: &mut Gfx, geo: &Geo) -> bool {
        let (para, _, x, ly, lh) = self.caret_place(gfx, geo);
        let top = self.top(gfx, geo);
        let mut moved = false;
        if (para, ly) < top {
            moved |= self.set_top(gfx, geo, para, ly);
        } else {
            let lowest = self.walk(gfx, geo, para, ly + lh - geo.view.h);
            if lowest.0 > top.0 || (lowest.0 == top.0 && lowest.1 > top.1) {
                moved |= self.set_top(gfx, geo, lowest.0, lowest.1);
            }
        }
        if geo.wrap.is_none() {
            let before = self.scroll.x;
            let w = geo.view.w;
            if x - self.scroll.x > w - 1.0 {
                self.scroll.x = x - (w - 1.0);
            }
            if x < self.scroll.x {
                self.scroll.x = x;
            }
            self.scroll_x(geo, 0.0);
            moved |= self.scroll.x != before;
        }
        moved
    }

    /// The byte and side under the point `(x, y)` of the area: above the text its start, below
    /// it its end, left and right of a line its ends.
    pub(super) fn hit_point(
        &mut self,
        gfx: &mut Gfx,
        geo: &Geo,
        (x, y): (f32, f32),
    ) -> (usize, Affinity) {
        let (tp, tdy) = self.top(gfx, geo);
        let y = if y.is_finite() { y } else { geo.view.y };
        let x = if x.is_finite() { x } else { geo.view.x };
        let (para, dy) = self.walk(gfx, geo, tp, tdy + (y - geo.view.y));
        let s = self.shape(gfx, geo, para, false);
        if dy >= s.height && para + 1 == self.buf.paras() {
            return (self.buf.len(), Affinity::Downstream);
        }
        let k = s.line_at(dy);
        s.hit(k, x - geo.view.x + self.scroll.x)
    }

    /// The rectangles that cover the bytes `range` on screen, one per visual line it touches,
    /// for the visible lines only (a caller that draws a squiggle under a misspelt word, or a
    /// mark of its own). In the area's logical px, at the current scroll. Nothing for an area
    /// that cannot show text.
    pub fn range_rects(&mut self, gfx: &mut Gfx, area: Area, range: Range<usize>) -> Vec<Rect> {
        let Some(geo) = self.geo(area) else {
            return Vec::new();
        };
        self.settle(gfx, &geo);
        let mut out = Vec::new();
        for (para, s, top) in self.visible(gfx, &geo) {
            let p = self.buf.para(para);
            let (a, b) = (range.start.max(p.start), range.end.min(p.end));
            if a >= b {
                continue;
            }
            let (da, db) = (s.display_from(a), s.display(b));
            for l in &s.lines {
                l.cells.spans(da..db, |sp| {
                    out.push(Rect::new(
                        geo.view.x - self.scroll.x + sp.start,
                        top + l.y,
                        sp.end - sp.start,
                        l.h,
                    ));
                });
            }
        }
        out
    }

    /// Each paragraph that shows in the view, shaped with the preedit, and the y of its top on
    /// screen.
    pub(super) fn visible(&mut self, gfx: &mut Gfx, geo: &Geo) -> Vec<(usize, Shaped, f32)> {
        let (mut para, dy) = self.top(gfx, geo);
        let mut y = geo.view.y - dy;
        let bottom = geo.view.bottom();
        let mut out = Vec::new();
        while y < bottom && para < self.buf.paras() {
            let s = self.shape(gfx, geo, para, true);
            let h = s.height;
            out.push((para, s, y));
            y += h;
            para += 1;
        }
        out
    }
}

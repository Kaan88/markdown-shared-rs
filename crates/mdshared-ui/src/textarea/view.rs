//! The view of a text area: where the caret is on screen, bringing it into view, the byte under
//! a point, the rectangles of a range, and the paragraphs that show.

use std::ops::Range;

use parley::Affinity;

use super::layout::{Geo, Shaped};
use super::options::{CARET_TEXT_HEIGHT, CaretAnchor};
use super::{Area, InputArea, TextArea};
use crate::gfx::{Gfx, Rect};

impl TextArea {
    /// The caret's rectangle in the area, logical px, at the current scroll: one pixel wide.
    /// This is the one rectangle the caret is drawn as, the input method's candidate window
    /// and the stock Shift+F10 menu are placed by, and [`draw`](TextArea::draw) returns.
    ///
    /// Its height and place, in the order that decides them:
    ///
    /// * After [`caret_height`](TextArea::caret_height) or
    ///   [`caret_anchor`](TextArea::caret_anchor): the factor (1.25 if only an anchor was
    ///   given) times the size, never taller than the line box, centred on the line box or
    ///   standing on the text's bottom as [`CaretAnchor`] says.
    /// * Otherwise, in an area given its own [`line_height`](TextArea::line_height): the text's
    ///   height, 1.25 times the size centred on the line as a single-line field draws it (never
    ///   taller than the line), so a tall line does not give a caret taller than the letters.
    /// * Otherwise (an area that touches none of these): the whole line box, as ever.
    ///
    /// The line box itself decides selection and scrolling into view, whatever the caret is;
    /// [`caret_line_box`](TextArea::caret_line_box) returns it. `None` when the area cannot
    /// show text.
    pub fn caret_rect(&mut self, gfx: &mut Gfx, area: Area) -> Option<Rect> {
        let geo = self.geo(area)?;
        self.settle(gfx, &geo);
        Some(self.caret_rect_in(gfx, &geo))
    }

    /// The line box at the caret, in the same space as [`caret_rect`](TextArea::caret_rect)
    /// (the area's logical px, at the current scroll), for an application that draws its own
    /// caret or marks the line.
    ///
    /// It is the whole visual line the caret is drawn on: `y` and the height are the line's
    /// (the line height times the size, to a whole device pixel), `x` is the text's left edge
    /// (moved by a horizontal scroll) and the width is how wide the line's text is, nothing
    /// for an empty line. At a soft wrap the caret has two places, the end of the upper line
    /// and the start of the lower one; the box is the line the caret rectangle is on, so the
    /// two never disagree. In an empty text it is the one empty line. While an input method
    /// composes it is the line of the input method's caret. `None` when the area cannot show
    /// text.
    pub fn caret_line_box(&mut self, gfx: &mut Gfx, area: Area) -> Option<Rect> {
        let geo = self.geo(area)?;
        self.settle(gfx, &geo);
        Some(self.caret_line_box_in(gfx, &geo))
    }

    pub(super) fn caret_line_box_in(&mut self, gfx: &mut Gfx, geo: &Geo) -> Rect {
        let (para, k, _, ly, lh, _) = self.caret_place(gfx, geo);
        let w = self.shape(gfx, geo, para, true).lines[k]
            .cells
            .width
            .max(0.0);
        let (tp, tdy) = self.top(gfx, geo);
        let y = geo.view.y + self.offset_between(gfx, geo, (tp, tdy), para) + ly;
        Rect::new(geo.view.x - self.scroll.x, y, w, lh)
    }

    pub(super) fn caret_rect_in(&mut self, gfx: &mut Gfx, geo: &Geo) -> Rect {
        let (para, _, x, ly, lh, bottom) = self.caret_place(gfx, geo);
        let (tp, tdy) = self.top(gfx, geo);
        let y = geo.view.y + self.offset_between(gfx, geo, (tp, tdy), para) + ly;
        let x = geo.view.x - self.scroll.x + x;
        let (y, h) = self.caret_span(y, lh, bottom - ly, geo.size);
        Rect::new(x, y, (1.0 / geo.scale).max(1.0), h)
    }

    /// The caret's top and height on a line whose box starts at `y` and is `lh` tall, the text
    /// on it ending `bottom` below `y`: see [`TextArea::caret_rect`] for the three cases. The
    /// result is always inside the box.
    pub(super) fn caret_span(&self, y: f32, lh: f32, bottom: f32, size: f32) -> (f32, f32) {
        if !size.is_finite() {
            return (y, lh);
        }
        let opted = self.caret_factor.is_some() || self.caret_anchor != CaretAnchor::Centred;
        if !opted && self.line == super::layout::LINE {
            return (y, lh);
        }
        let factor = self.caret_factor.unwrap_or(CARET_TEXT_HEIGHT);
        let h = (size * factor).min(lh).max(0.0);
        match self.caret_anchor {
            CaretAnchor::TextBottom => {
                let top = (bottom - h).clamp(0.0, (lh - h).max(0.0));
                (y + top, h)
            }
            _ => (y + (lh - h) / 2.0, h),
        }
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
        let (para, _, x, ly, lh, _) = self.caret_place(gfx, geo);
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

    /// The UTF-8 byte offset under `at`, measured in logical pixels as for a right press.
    /// Within the area, a point past a line lands at its nearest end and one below the
    /// text lands at the end of the text. Over a scrollbar this gives the text offset under
    /// its track. Returns `None` outside the area, for an invalid point or if the area
    /// cannot show text.
    ///
    /// Use this to find the word before building the menu for a right press. It uses the
    /// same layout as the press and may fill layout caches. The text, caret, selection,
    /// scroll, menu and undo state are left alone.
    pub fn hit_test(&mut self, gfx: &mut Gfx, area: Area, at: (f32, f32)) -> Option<usize> {
        self.hit_test_in(gfx, area.unclipped(), at)
    }

    /// Finds the byte under a visible point, including over a scrollbar track, in the full
    /// text layout. Hidden points give `None`. Selection, scroll and undo state stay as they were.
    pub fn hit_test_in(
        &mut self,
        gfx: &mut Gfx,
        input: InputArea,
        at: (f32, f32),
    ) -> Option<usize> {
        let area = input.layout;
        if !input.contains(at) {
            return None;
        }
        let geo = self.geo(area)?;
        let (scroll, reveal) = (self.scroll, self.reveal);
        self.settle(gfx, &geo);
        let (offset, _) = self.hit_point(gfx, &geo, at);
        self.scroll = scroll;
        self.reveal = reveal;
        Some(offset)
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
    ///
    /// Each call shapes the paragraphs that show. A caller with many ranges to ask about (a mark
    /// under every misspelt word) should ask once with
    /// [`range_rects_many`](TextArea::range_rects_many), which gives the same rectangles.
    pub fn range_rects(&mut self, gfx: &mut Gfx, area: Area, range: Range<usize>) -> Vec<Rect> {
        let Some(geo) = self.geo(area) else {
            return Vec::new();
        };
        self.settle(gfx, &geo);
        let shown = self.visible(gfx, &geo);
        let mut out = Vec::new();
        self.range_rects_in(&geo, &shown, &range, &mut out);
        out
    }

    /// [`range_rects`](TextArea::range_rects) for many ranges at once: element `i` of the answer
    /// is exactly what `range_rects(gfx, area, ranges[i].clone())` returns (the same rectangles
    /// in the same order; an empty range, an inverted one, one outside the text or one that
    /// ends inside a character give what the single call gives), and `ranges` may be in any
    /// order and overlap. The paragraphs that show are shaped once for the whole call, where
    /// asking one range at a time shapes them again for every range: a caller that marks every
    /// word of a long wrapped paragraph asks once instead of paying the paragraph's length for
    /// each word.
    ///
    /// Nothing is kept between calls (the area is given the rectangle on every call, and the
    /// text, the width, the scale, the face or the line height may change between two), so
    /// there is no cache to go stale; ask again after a change. Nothing for an area that cannot
    /// show text: every element is empty.
    pub fn range_rects_many(
        &mut self,
        gfx: &mut Gfx,
        area: Area,
        ranges: &[Range<usize>],
    ) -> Vec<Vec<Rect>> {
        let Some(geo) = self.geo(area) else {
            return vec![Vec::new(); ranges.len()];
        };
        self.settle(gfx, &geo);
        let shown = self.visible(gfx, &geo);
        ranges
            .iter()
            .map(|range| {
                let mut out = Vec::new();
                self.range_rects_in(&geo, &shown, range, &mut out);
                out
            })
            .collect()
    }

    /// The rectangles of `range` in the paragraphs `shown` (from [`visible`](Self::visible)),
    /// appended to `out`. Both [`range_rects`](TextArea::range_rects) and
    /// [`range_rects_many`](TextArea::range_rects_many) are this.
    fn range_rects_in(
        &self,
        geo: &Geo,
        shown: &[(usize, Shaped, f32)],
        range: &Range<usize>,
        out: &mut Vec<Rect>,
    ) {
        // The paragraphs shown are consecutive and in order: skip those that end before the range.
        let first = shown.partition_point(|(para, ..)| self.buf.para(*para).end < range.start);
        for (para, s, top) in &shown[first..] {
            let p = self.buf.para(*para);
            if p.start >= range.end {
                break;
            }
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
    }

    /// The bytes of the text that show in `area` at the current scroll: from the start of the
    /// first visual line that is at least partly in the view to the end of the last one. It is
    /// line-granular, not pixel-granular: a line cut by the view's top or bottom edge is
    /// inside, whole, so the range covers a little more than the pixels do, never less. A
    /// caller limits its per-word work to it (a spelling check, marks of its own) and then asks
    /// for the rectangles with [`range_rects_many`](TextArea::range_rects_many).
    ///
    /// Both ends are on character boundaries (a soft wrap breaks between clusters, a tab is one
    /// byte, and an input method's preedit is not part of the text). The end of a paragraph
    /// that is not the last is before its `\n`, so the line break between two shown paragraphs
    /// is inside the range and the one after the last shown line is not. Without wrapping the
    /// lines are the paragraphs' lines, and a horizontal scroll changes nothing: the range is
    /// about rows, not columns. An empty text gives `0..0`, and so does an area that cannot
    /// show text. Like [`range_rects`](TextArea::range_rects) it first brings the caret into
    /// view when a change asked for it.
    pub fn visible_range(&mut self, gfx: &mut Gfx, area: Area) -> Range<usize> {
        let Some(geo) = self.geo(area) else {
            return 0..0;
        };
        self.settle(gfx, &geo);
        let shown = self.visible(gfx, &geo);
        let (view_top, view_bottom) = (geo.view.y, geo.view.bottom());
        let mut start = None;
        let mut end = 0;
        for (_, s, top) in &shown {
            let lines = s
                .lines
                .iter()
                .filter(|l| top + l.y < view_bottom && top + l.y + l.h > view_top);
            let (mut first, mut last) = (None, None);
            for l in lines {
                first.get_or_insert(l);
                last = Some(l);
            }
            // A paragraph in the list has a line in view; hold to the whole paragraph if
            // rounding says otherwise.
            let (Some(first), Some(last)) = (first.or(s.lines.first()), last.or(s.lines.last()))
            else {
                continue;
            };
            if start.is_none() {
                start = Some(s.model(first.range.start));
            }
            end = s.model(last.range.end);
        }
        let start = start.unwrap_or(0);
        self.buf.floor(start)..self.buf.floor(end.max(start))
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

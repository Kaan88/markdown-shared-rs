//! Where the text of a text area is on screen. A paragraph is shaped on its own (tabs expanded
//! to spaces, a preedit put in at the caret), into visual lines that are hit-tested with the
//! single-line field's shaped line. Only the paragraphs a call needs are shaped: those it draws,
//! and those it walks over to move a screen up or down. Their heights are kept, keyed by the
//! geometry that shaped them, and the others are estimated.
//!
//! The scroll is a byte (the start of the visual line at the top of the view) and how far into
//! that line the view starts, so the same text stays at the top when the width changes.

use std::ops::Range;
use std::rc::Rc;

use parley::{Affinity, Layout};

use super::{Area, GUTTER, TextArea};
use crate::gfx::{Brush, Face, Gfx, Rect};
use crate::textfield::line::{Line, Stop};

/// The height of a visual line, as a multiple of the size: what [`Gfx::area_layout_lined`] shapes
/// with.
pub(super) const LINE: f32 = 1.45;

/// The least and the most a line height set by [`TextArea::line_height`] can be, as a multiple
/// of the size.
pub(super) const LINE_RANGE: (f32, f32) = (1.0, 3.0);

/// The visual lines a paragraph of `bytes` bytes is guessed to wrap into at `width`, in the
/// unit of `size`, before it is shaped: half the size per byte, and at least one line.
/// [`crate::seltext::LongText`] estimates with it too.
pub(crate) fn estimated_lines(bytes: usize, size: f32, width: f32) -> f32 {
    (bytes as f32 * 0.5 * size / width.max(1.0)).ceil().max(1.0)
}

#[cfg(test)]
thread_local! {
    /// How many paragraphs [`TextArea::shape`] has laid out on this thread, for the tests that
    /// count layouts instead of timing them.
    pub(super) static SHAPED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The scroll: see the [module](self).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Scroll {
    /// A byte at or near the start of the visual line at the top of the view.
    pub top: usize,
    /// How far into that line the view starts, logical px.
    pub into: f32,
    /// How far the view is scrolled across (only without wrapping), logical px.
    pub x: f32,
}

/// What shaped the kept heights: when it changes, they are forgotten.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Key {
    face: Face,
    size: f32,
    scale: f32,
    wrap: Option<f32>,
    tab: usize,
    line: f32,
}

/// The measured height and width of each paragraph, NaN where it was never shaped with the
/// current key.
#[derive(Clone, Debug, Default)]
pub(super) struct Measure {
    key: Option<Key>,
    heights: Vec<f32>,
    widths: Vec<f32>,
    /// The paragraph whose kept height and width include a preedit.
    composed: Option<usize>,
}

impl Measure {
    /// Forgets every measurement, for a text of `paras` paragraphs.
    pub(super) fn reset(&mut self, paras: usize) {
        self.heights = vec![f32::NAN; paras];
        self.widths = vec![f32::NAN; paras];
        self.composed = None;
    }

    /// Forgets what was measured with a preedit in it: the preedit changed, moved or went.
    pub(super) fn forget_composed(&mut self) {
        if let Some(i) = self.composed.take() {
            if let Some(h) = self.heights.get_mut(i) {
                *h = f32::NAN;
            }
            if let Some(w) = self.widths.get_mut(i) {
                *w = f32::NAN;
            }
        }
    }

    /// The paragraphs `old` became `new` paragraphs, not measured yet.
    pub(super) fn splice(&mut self, old: Range<usize>, new: usize) {
        let fresh = std::iter::repeat_n(f32::NAN, new);
        let old = old.start.min(self.heights.len())..old.end.min(self.heights.len());
        self.composed = match self.composed {
            Some(c) if c >= old.end => Some(c - old.len() + new),
            Some(c) if c >= old.start => None,
            c => c,
        };
        self.heights.splice(old.clone(), fresh.clone());
        self.widths.splice(old, fresh);
    }
}

/// The geometry of one call: the face, size and scale, the wrap width, the tab width, and the
/// view the text is drawn in (the area less its gutters).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Geo {
    pub face: Face,
    pub size: f32,
    pub scale: f32,
    pub wrap: Option<f32>,
    pub tab: usize,
    /// The line height as a multiple of the size.
    pub line: f32,
    pub view: Rect,
}

impl Geo {
    /// The height of a visual line, logical px.
    pub(super) fn pitch(&self) -> f32 {
        self.line * self.size
    }

    fn key(&self) -> Key {
        Key {
            face: self.face,
            size: self.size,
            scale: self.scale,
            wrap: self.wrap,
            tab: self.tab,
            line: self.line,
        }
    }
}

/// One visual line of a shaped paragraph: its bytes in the paragraph's display text, its top
/// and height from the paragraph's top, and its cells.
pub(super) struct VLine {
    pub range: Range<usize>,
    pub y: f32,
    pub h: f32,
    /// The baseline, from the paragraph's top.
    pub base: f32,
    /// The bottom of the text on this line (the baseline plus the font's descent), from the
    /// paragraph's top. Inside the line box; an empty line's is the same guess its baseline is.
    pub text_bottom: f32,
    pub cells: Line,
}

/// A shaped paragraph.
pub(super) struct Shaped {
    /// The paragraph's first byte in the text.
    pub start: usize,
    /// Each tab, as its byte offset in the paragraph and the spaces it is drawn as.
    tabs: Vec<(usize, usize)>,
    /// A preedit put in: where (the display offset) and how many bytes.
    pre: Option<(usize, usize)>,
    /// `None` for an empty paragraph.
    pub layout: Option<Rc<Layout<Brush>>>,
    pub lines: Vec<VLine>,
    pub height: f32,
    pub width: f32,
}

impl Shaped {
    /// The display offset of byte `at` of the text (in or at the end of this paragraph). A
    /// preedit's text comes after the byte it was put in at.
    pub(super) fn display(&self, at: usize) -> usize {
        let m = at.saturating_sub(self.start);
        let mut d = m;
        for &(t, n) in &self.tabs {
            if t < m {
                d += n - 1;
            }
        }
        match self.pre {
            Some((p, len)) if d > p => d + len,
            _ => d,
        }
    }

    /// Where a range that starts at byte `at` is drawn from: [`display`](Self::display), but
    /// past a preedit put in at that byte, which is not part of the range.
    pub(super) fn display_from(&self, at: usize) -> usize {
        let d = self.display(at);
        match self.pre {
            Some((p, len)) if d == p => p + len,
            _ => d,
        }
    }

    /// The byte of the text at display offset `d`: a place inside a tab's spaces goes to the
    /// nearer side of the tab, and one inside a preedit to the place it was put in at.
    pub(super) fn model(&self, d: usize) -> usize {
        let mut d = d;
        if let Some((p, len)) = self.pre {
            if d >= p + len {
                d -= len;
            } else if d > p {
                d = p;
            }
        }
        let mut extra = 0;
        for &(t, n) in &self.tabs {
            let ds = t + extra;
            if d <= ds {
                break;
            }
            if d < ds + n {
                return self.start + if (d - ds) * 2 >= n { t + 1 } else { t };
            }
            extra += n - 1;
        }
        self.start + d - extra
    }

    /// Where a preedit was put in (its display offset) and how many bytes it is.
    pub(super) fn pre_span(&self) -> Option<(usize, usize)> {
        self.pre
    }

    /// The visual line that display offset `d` is drawn on: at a soft wrap, the end of the
    /// earlier line when `upstream`, else the start of the later one.
    pub(super) fn line_of(&self, d: usize, upstream: bool) -> usize {
        let n = self.lines.len();
        for (k, l) in self.lines.iter().enumerate() {
            if d < l.range.end || k + 1 == n || (d == l.range.end && upstream) {
                return k;
            }
        }
        0
    }

    /// The visual line at `y` from the paragraph's top: the first above it, the last below it.
    pub(super) fn line_at(&self, y: f32) -> usize {
        let n = self.lines.len();
        self.lines
            .iter()
            .position(|l| y < l.y + l.h)
            .unwrap_or(n.saturating_sub(1))
    }

    /// The x of display offset `d` on line `k`, from the text's left edge.
    pub(super) fn x(&self, k: usize, d: usize, upstream: bool) -> f32 {
        let affinity = if upstream {
            Affinity::Upstream
        } else {
            Affinity::Downstream
        };
        self.lines
            .get(k)
            .map_or(0.0, |l| l.cells.x(Stop { byte: d, affinity }))
    }

    /// The byte and side nearest to `x` (from the text's left edge) on line `k`.
    pub(super) fn hit(&self, k: usize, x: f32) -> (usize, Affinity) {
        let Some(l) = self.lines.get(k) else {
            return (self.start, Affinity::Downstream);
        };
        if l.range.is_empty() {
            return (self.model(l.range.start), Affinity::Downstream);
        }
        let stop = l.cells.hit(x);
        // A hit past the last cell of a wrapped line lands after its trailing space, which is
        // the start of the next line: keep it on this one.
        let byte = stop.byte.clamp(l.range.start, l.range.end);
        let upstream = byte == l.range.end && k + 1 < self.lines.len();
        (
            self.model(byte),
            if upstream {
                Affinity::Upstream
            } else {
                stop.affinity
            },
        )
    }
}

impl TextArea {
    /// The geometry of `area`, or `None` when it cannot show text. Forgets the kept heights
    /// when the geometry that shaped them changed.
    pub(super) fn geo(&mut self, area: Area) -> Option<Geo> {
        if !area.valid() {
            return None;
        }
        let r = area.rect;
        let view = if self.wrap {
            Rect::new(r.x, r.y, r.w - GUTTER, r.h)
        } else {
            Rect::new(r.x, r.y, r.w - GUTTER, (r.h - GUTTER).max(area.size))
        };
        let geo = Geo {
            face: area.face,
            size: area.size,
            scale: area.scale,
            wrap: self.wrap.then_some(view.w),
            tab: self.tab_width,
            line: self.line,
            view,
        };
        let key = Some(geo.key());
        if self.measure.key != key || self.measure.heights.len() != self.buf.paras() {
            self.measure.key = key;
            self.measure.reset(self.buf.paras());
        }
        // A preedit that went, or moved with the caret, since its paragraph was measured.
        let composing = self.preedit.as_ref().map(|_| self.buf.para_of(self.caret));
        if self.measure.composed != composing {
            self.measure.forget_composed();
        }
        Some(geo)
    }

    /// Paragraph `i` shaped, with the preedit put in when it is in this paragraph and `pre`
    /// asks for it. Records its height and width.
    pub(super) fn shape(&mut self, gfx: &mut Gfx, geo: &Geo, i: usize, pre: bool) -> Shaped {
        #[cfg(test)]
        SHAPED.with(|n| n.set(n.get() + 1));
        let range = self.buf.para(i);
        let text = &self.buf.text()[range.clone()];
        let mut display = String::with_capacity(text.len());
        let mut tabs = Vec::new();
        let mut col = 0;
        for (at, c) in text.char_indices() {
            if c == '\t' {
                let n = geo.tab - col % geo.tab;
                tabs.push((at, n));
                display.extend(std::iter::repeat_n(' ', n));
                col += n;
            } else {
                display.push(c);
                col += 1;
            }
        }
        let mut shaped = Shaped {
            start: range.start,
            tabs,
            pre: None,
            layout: None,
            lines: Vec::new(),
            height: geo.pitch(),
            width: 0.0,
        };
        let composing = self
            .preedit
            .as_ref()
            .filter(|_| pre && range.start <= self.caret && self.caret <= range.end);
        if let Some(p) = composing {
            if self.measure.composed != Some(i) {
                self.measure.forget_composed();
                self.measure.composed = Some(i);
            }
            let d = shaped.display(self.caret);
            display.insert_str(d, &p.text);
            shaped.pre = Some((d, p.text.len()));
        }
        if display.is_empty() {
            shaped.lines.push(VLine {
                range: 0..0,
                y: 0.0,
                h: geo.pitch(),
                base: geo.pitch() * 0.75,
                text_bottom: (geo.pitch() * 0.75 + geo.size * 0.25).min(geo.pitch()),
                cells: Line::empty(),
            });
        } else {
            let layout =
                gfx.area_layout_lined(geo.face, geo.size, geo.scale, geo.wrap, &display, geo.line);
            for line in layout.lines() {
                let m = line.metrics();
                let cells = Line::of(&line, geo.scale);
                shaped.width = shaped.width.max(cells.width);
                shaped.lines.push(VLine {
                    range: line.text_range(),
                    y: m.block_min_coord / geo.scale,
                    h: (m.block_max_coord - m.block_min_coord) / geo.scale,
                    base: m.baseline / geo.scale,
                    text_bottom: text_bottom(
                        m.content_block_max_coord / geo.scale,
                        m.block_min_coord / geo.scale,
                        m.block_max_coord / geo.scale,
                    ),
                    cells,
                });
            }
            if let Some(last) = shaped.lines.last() {
                shaped.height = last.y + last.h;
            }
            shaped.layout = Some(layout);
        }
        if let Some(h) = self.measure.heights.get_mut(i) {
            *h = shaped.height;
        }
        if let Some(w) = self.measure.widths.get_mut(i) {
            *w = shaped.width;
        }
        shaped
    }

    /// The height of paragraph `i`, shaping it if it was never measured.
    pub(super) fn height(&mut self, gfx: &mut Gfx, geo: &Geo, i: usize) -> f32 {
        match self.measure.heights.get(i) {
            Some(h) if !h.is_nan() => *h,
            _ => self.shape(gfx, geo, i, false).height,
        }
    }

    /// The kept height of paragraph `i`, or an estimate from its length.
    pub(super) fn guess(&self, geo: &Geo, i: usize) -> f32 {
        if let Some(h) = self.measure.heights.get(i).filter(|h| !h.is_nan()) {
            return *h;
        }
        let pitch = geo.pitch();
        match geo.wrap {
            Some(w) => {
                let r = self.buf.para(i);
                estimated_lines(r.end - r.start, geo.size, w) * pitch
            }
            None => pitch,
        }
    }

    /// The height of the whole text, with estimates for the paragraphs never shaped.
    pub(super) fn total_height(&self, geo: &Geo) -> f32 {
        (0..self.buf.paras()).map(|i| self.guess(geo, i)).sum()
    }

    /// The widest paragraph measured so far (only without wrapping is it wider than the view).
    pub(super) fn total_width(&self) -> f32 {
        self.measure
            .widths
            .iter()
            .filter(|w| !w.is_nan())
            .fold(0.0, |a, &b| a.max(b))
    }

    /// The top of paragraph `i` from the top of the text, with estimates.
    pub(super) fn para_y(&self, geo: &Geo, i: usize) -> f32 {
        (0..i.min(self.buf.paras()))
            .map(|k| self.guess(geo, k))
            .sum()
    }

    /// `(para, dy)` moved to the paragraph `dy` falls in, shaping each paragraph it passes:
    /// `dy` is then at least 0 and less than that paragraph's height, except before the start
    /// (0 in the first) and past the end (in the last, past its height).
    pub(super) fn walk(&mut self, gfx: &mut Gfx, geo: &Geo, para: usize, dy: f32) -> (usize, f32) {
        let last = self.buf.paras() - 1;
        let (mut para, mut dy) = (para.min(last), if dy.is_finite() { dy } else { 0.0 });
        while dy < 0.0 && para > 0 {
            para -= 1;
            dy += self.height(gfx, geo, para);
        }
        if dy < 0.0 {
            return (0, 0.0);
        }
        loop {
            let h = self.height(gfx, geo, para);
            if dy >= h && para < last {
                dy -= h;
                para += 1;
            } else {
                return (para, dy);
            }
        }
    }

    /// The top of the view as `(para, dy)`: the paragraph and how far into it.
    pub(super) fn top(&mut self, gfx: &mut Gfx, geo: &Geo) -> (usize, f32) {
        let top = self.buf.floor(self.scroll.top);
        let para = self.buf.para_of(top);
        let s = self.shape(gfx, geo, para, true);
        let k = s.line_of(s.display(top), false);
        let line = &s.lines[k];
        (para, line.y + self.scroll.into.clamp(0.0, line.h.max(0.0)))
    }

    /// The highest top the view can have: a view's height above the end of the text.
    fn bottom_top(&mut self, gfx: &mut Gfx, geo: &Geo) -> (usize, f32) {
        let last = self.buf.paras() - 1;
        let h = self.height(gfx, geo, last);
        self.walk(gfx, geo, last, h - geo.view.h)
    }

    /// Puts the top of the view at `(para, dy)`, held between the start of the text and
    /// [`bottom_top`](Self::bottom_top). True when the view moved.
    pub(super) fn set_top(&mut self, gfx: &mut Gfx, geo: &Geo, para: usize, dy: f32) -> bool {
        let before = self.top(gfx, geo);
        let mut at = self.walk(gfx, geo, para, dy);
        let max = self.bottom_top(gfx, geo);
        if at.0 > max.0 || (at.0 == max.0 && at.1 > max.1) {
            at = max;
        }
        let s = self.shape(gfx, geo, at.0, true);
        let k = s.line_at(at.1);
        let line = &s.lines[k];
        self.scroll.top = s.model(line.range.start);
        self.scroll.into = (at.1 - line.y).clamp(0.0, line.h);
        before != self.top(gfx, geo)
    }

    /// Scrolls the view down by `dy` logical px (up when negative). True when it moved.
    pub(super) fn scroll_y(&mut self, gfx: &mut Gfx, geo: &Geo, dy: f32) -> bool {
        if !dy.is_finite() || dy == 0.0 {
            return false;
        }
        let (para, at) = self.top(gfx, geo);
        self.set_top(gfx, geo, para, at + dy)
    }

    /// Scrolls the view across by `dx` (only without wrapping). True when it moved.
    pub(super) fn scroll_x(&mut self, geo: &Geo, dx: f32) -> bool {
        let before = self.scroll.x;
        let max = self.max_scroll_x(geo);
        let x = if dx.is_finite() { before + dx } else { before };
        self.scroll.x = x.clamp(0.0, max);
        self.scroll.x != before
    }

    fn max_scroll_x(&self, geo: &Geo) -> f32 {
        if geo.wrap.is_some() {
            0.0
        } else {
            (self.total_width() + 1.0 - geo.view.w).max(0.0)
        }
    }

    pub(super) fn can_scroll_x(&self, geo: &Geo, direction: f32) -> bool {
        if direction < 0.0 {
            self.scroll.x > 0.0
        } else {
            self.scroll.x < self.max_scroll_x(geo)
        }
    }

    pub(super) fn can_scroll_y(&mut self, gfx: &mut Gfx, geo: &Geo, direction: f32) -> bool {
        let top = self.top(gfx, geo);
        if direction < 0.0 {
            top > (0, 0.0)
        } else {
            top < self.bottom_top(gfx, geo)
        }
    }

    /// Where the caret is: its paragraph, its visual line, its x from the text's left edge and
    /// the line's top, height and text bottom from the paragraph's top. While composing, the
    /// input method's caret in the preedit.
    pub(super) fn caret_place(
        &mut self,
        gfx: &mut Gfx,
        geo: &Geo,
    ) -> (usize, usize, f32, f32, f32, f32) {
        let para = self.buf.para_of(self.caret);
        let s = self.shape(gfx, geo, para, true);
        let mut d = s.display(self.caret);
        if let (Some(p), Some((at, _))) = (&self.preedit, s.pre) {
            d = at + p.caret();
        }
        let upstream = self.affinity == Affinity::Upstream && self.preedit.is_none();
        let k = s.line_of(d, upstream);
        let x = s.x(k, d, upstream);
        let line = &s.lines[k];
        (para, k, x, line.y, line.h, line.text_bottom)
    }
}

impl Line {
    /// A line with no cells: an empty paragraph's.
    pub(crate) fn empty() -> Line {
        Line::new(&Layout::new(), 1.0)
    }
}

/// A NaN value gives the finite block minimum (with ordered, finite bounds), unlike `clamp`.
fn text_bottom(value: f32, min: f32, max: f32) -> f32 {
    value.max(min).min(max)
}

#[cfg(test)]
mod clamp_regression_tests {
    use super::text_bottom;
    #[test]
    fn text_bottom_handles_invalid_bounds_and_matches_clamp_for_normal_values() {
        for value in [-5.0_f32, 0.0, 3.0, 10.0] {
            assert_eq!(text_bottom(value, 0.0, 5.0), value.clamp(0.0, 5.0));
        }
        assert_eq!(text_bottom(f32::NAN, 0.0, 5.0), 0.0);
        assert_eq!(text_bottom(2.0, 5.0, 1.0), 1.0);
        assert_eq!(text_bottom(2.0, f32::NAN, 3.0), 2.0);
        assert_eq!(text_bottom(2.0, 0.0, f32::NAN), 2.0);
    }
}

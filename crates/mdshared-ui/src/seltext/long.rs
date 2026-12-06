//! Long read-only text, a mail body or a licence: [`LongText`] shapes only the paragraphs on
//! screen and a margin around them, and gives [`SelectableText`] the lines it needs. The model,
//! its selection, its keys and its copy are the same; only where the lines come from differs.
//!
//! # How a pane uses it
//!
//! The pane keeps a [`SelectableText`], a `LongText` beside it and a scroll offset, usually a
//! [`ScrollArea`](crate::scrollarea::ScrollArea). Each frame, before drawing:
//!
//! ```text
//! let f = long.frame(&mut p, &pal, view.w, face, size, &model, scroll.offset().1, view.h as f64);
//! scroll.set_view((view.w as f64, view.h as f64));
//! scroll.set_content((view.w as f64, f.height));   // before the offset: it clamps to this
//! scroll.set_offset((0.0, f.top));
//! let saved = scroll.scrolled(&mut p, view);
//! long.draw(&mut p, &pal, Rect::new(0.0, 0.0, view.w, f.height as f32), face, size, &model, true);
//! saved.restore(&mut p);
//! ```
//!
//! On a press or a drag at `(x, y)` of the text, and before a key:
//!
//! ```text
//! let lines = long.lines_at(&mut p, &pal, width, face, size, &model, y);
//! model.press(&lines, x, y, mods, clicks);         // or model.drag(&lines, x, y)
//!
//! let lines = long.lines_at_caret(&mut p, &pal, width, face, size, &model);
//! model.set_lines(&lines);
//! let action = model.key(&key, mods);
//! ```
//!
//! The lines are those of a few paragraphs, with byte ranges in the whole text and `y` from its
//! top, so the model works on them as on the lines of the whole. **Give it fresh ones before
//! every key**: Up and Down need the neighbouring paragraph, which the last call's lines may not
//! hold. [`SelectableText::caret_line`] is then an index into those lines, not into the text;
//! [`LongText::caret_rect`] says where the caret is, to scroll to it.
//!
//! # Heights are estimates
//!
//! [`Frame::height`] adds the measured paragraphs and a guess for the others (half the size per
//! byte, wrapped to the width: [`crate::textarea`]'s), so a scrollbar built on it changes a
//! little as the pane scrolls into text not seen before. The view does not jump: `LongText`
//! remembers the text at the top of the view and answers with the offset that keeps it there
//! ([`Frame::top`]), whatever happened to the heights above it, so the offset must be taken back
//! every frame. A change of width, size, face, wrap or scale forgets every measurement and keeps
//! that text at the top. [`LongText::exact_height`] shapes everything and gives the true height,
//! at the cost the rest of this type avoids.
//!
//! An offset that differs from the last answer by at most two views (a wheel, a page, an arrow)
//! is walked from the text at the top through the paragraphs passed. A larger one (a thumb
//! dragged far) is looked up in the estimates, and only where it lands is shaped. The offset 0
//! is the start and an offset that reaches the end of the content shows the end of the text.
//! With [`SmoothScroll`](crate::scroll::SmoothScroll), pass the difference between
//! `Frame::top` and the requested top to [`shift_by`](crate::scroll::SmoothScroll::shift_by)
//! to carry the correction through the rest of the glide.
//!
//! # Small text, and one enormous paragraph
//!
//! A text of at most [`WHOLE_TEXT_LIMIT`] bytes is not split at all: `LongText` hands it to
//! [`lines`](super::lines) and [`draw`](super::draw), so its pixels are theirs. A longer text is
//! split at its line breaks and each paragraph shaped on its own. Its glyphs are the same; a
//! paragraph's first line is on the same device row as in the whole layout when the paragraphs
//! above it are measured, and the later lines of a wrapped paragraph may be one device px away
//! (the whole layout rounds a running sum of line heights, a paragraph rounds its own).
//!
//! By default the unit of work is a paragraph, even for a megabyte on one line.
//! [`SelectableText::with_windowed_wrap`] lets a paragraph over [`WHOLE_TEXT_LIMIT`] use
//! smaller source slices instead. Each starts on its own visual row. The paragraph count,
//! source offsets, and copying still refer to the original text.
//!
//! Deliberately not here: scrolling itself (the offset is the caller's), find, a caret to draw,
//! and keeping its own layouts (they are the painter's cache, shared with every label).

use super::{SelectableText, highlight, is_break, x_of};
use crate::gfx::{Face, Line, Painter, Rect, Wrap, layout_lines};
use crate::textarea::estimated_lines;
use crate::theme::Palette;

#[path = "windowed.rs"]
mod windowed;

/// A text of at most this many bytes is laid out whole by [`LongText`], exactly as
/// [`draw`](super::draw) lays it out.
pub const WHOLE_TEXT_LIMIT: usize = 16 * 1024;

/// The line height of a wrapped paragraph, as a multiple of the size.
const LINE: f32 = 1.45;

/// What [`LongText::frame`] answers, both in logical px.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    /// Where the top of the view is, from the top of the text: the offset asked for, moved by
    /// as much as the heights above the view changed. Give it back to the scroll offset. It is
    /// negative only when the offset asked for was (something above the text shows).
    pub top: f64,
    /// The height of the whole text, with estimates for unmeasured paragraphs or windows.
    pub height: f64,
}

/// What shaped the measurements: when it changes they are forgotten.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Key {
    stamp: u64,
    len: usize,
    face: Face,
    size: f32,
    scale: f32,
    width: f32,
    wrap: Wrap,
}

/// The text at the top of the view: the first byte of a visual line, and how far below that
/// line's top the view starts, logical px.
#[derive(Clone, Copy, Debug)]
struct Anchor {
    byte: usize,
    into: f64,
}

/// The layout state of one long [`SelectableText`]: see the [module](self). Keep one beside the
/// model; it notices a new text, width, face, size, wrap or scale by itself.
#[derive(Clone, Debug, Default)]
pub struct LongText {
    windowed: Option<Box<windowed::Windowed>>,
    key: Option<Key>,
    /// The first byte of each paragraph. A paragraph runs to the next one's start, its line
    /// break included.
    starts: Vec<usize>,
    /// The height of each paragraph in device px, not rounded; NaN until it is shaped.
    heights: Vec<f64>,
    measured: usize,
    anchor: Option<Anchor>,
    /// The `top` and `height` last answered.
    last: Option<Frame>,
}

/// A shaped paragraph: its lines, in the whole text's bytes and with `y` from the paragraph's
/// top in logical px, and its height in device px.
struct Para {
    lines: Vec<Line>,
    height: f64,
}

/// The paragraphs of `text`: where each starts. A line break (`\r\n` is one) ends a paragraph.
/// A break at the very end of the text starts no paragraph: the empty line after it belongs to
/// the paragraph it ends, as the layout has it.
fn paragraphs(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (i, c) in text.char_indices() {
        if !is_break(c) || (c == '\r' && text.as_bytes().get(i + 1) == Some(&b'\n')) {
            continue;
        }
        let next = i + c.len_utf8();
        if next < text.len() {
            starts.push(next);
        }
    }
    starts
}

/// Whether the geometry can show text at all.
fn valid(width: f32, size: f32, scale: f32) -> bool {
    [width, size, scale]
        .iter()
        .all(|v| v.is_finite() && *v > 0.0)
}

impl LongText {
    /// Nothing measured yet.
    pub fn new() -> LongText {
        LongText::default()
    }

    /// The number of paragraphs of the text last given; 0 before the first call, and for a
    /// text of at most [`WHOLE_TEXT_LIMIT`] bytes, which is not split.
    pub fn paragraphs(&self) -> usize {
        self.windowed
            .as_ref()
            .map_or(self.starts.len(), |w| w.paragraphs())
    }

    /// How many of those paragraphs have been shaped at the current width, face, size, wrap
    /// and scale. A paragraph laid out in windows counts once all its windows are measured.
    pub fn shaped_paragraphs(&self) -> usize {
        self.windowed
            .as_ref()
            .map_or(self.measured, |w| w.complete())
    }

    fn empty(&mut self, model: &SelectableText) -> bool {
        if !model.text.is_empty() {
            return false;
        }
        if model.windowed.is_some() || self.windowed.is_some() {
            *self = Self::default();
        }
        true
    }

    /// Forgets the measurements when what shaped them changed, and splits a new text. True
    /// when the text is long enough to be split.
    fn sync(
        &mut self,
        p: &Painter,
        width: f32,
        face: Face,
        size: f32,
        model: &SelectableText,
    ) -> bool {
        let key = Key {
            stamp: model.stamp.0,
            len: model.text.len(),
            face,
            size,
            scale: p.scale,
            width,
            wrap: model.wrap,
        };
        let long = model.text.len() > WHOLE_TEXT_LIMIT;
        let same_source = self.windowed.as_ref().map_or_else(
            || self.key.is_some_and(|old| old.stamp == key.stamp),
            |w| w.same_source(key),
        );
        if let Some(index) = model.window_index() {
            if !same_source {
                self.anchor = None;
                self.last = None;
            }
            if self.key.take().is_some() {
                self.starts.clear();
                self.heights.clear();
                self.measured = 0;
            }
            self.windowed
                .get_or_insert_with(Box::default)
                .sync(key, p, model, index.clone());
            return true;
        }
        let was_active = self.windowed.take().is_some();
        if was_active {
            model.save_hit_rows(Vec::new());
        }
        if self.key == Some(key) {
            return long;
        }
        let new_text = self
            .key
            .is_none_or(|k| k.stamp != key.stamp || k.len != key.len);
        if new_text {
            self.starts = if long {
                model.source_index().map_or_else(
                    || paragraphs(&model.text),
                    |index| index.paragraphs.iter().map(|p| p.content.start).collect(),
                )
            } else {
                Vec::new()
            };
            if !was_active || !same_source {
                self.anchor = None;
                self.last = None;
            }
        }
        self.heights = vec![f64::NAN; self.starts.len()];
        self.measured = 0;
        self.key = Some(key);
        long
    }

    fn key(&self) -> Key {
        self.key.expect("sync comes first")
    }

    /// The bytes of paragraph `i`, its line break included.
    fn range(&self, i: usize) -> std::ops::Range<usize> {
        let end = self.starts.get(i + 1).copied().unwrap_or(self.key().len);
        self.starts[i]..end
    }

    fn para_of(&self, byte: usize) -> usize {
        self.starts
            .partition_point(|&s| s <= byte)
            .saturating_sub(1)
    }

    /// Shapes paragraph `i`, records its height and gives its layout.
    fn layout(
        &mut self,
        p: &mut Painter,
        model: &SelectableText,
        i: usize,
    ) -> std::rc::Rc<parley::Layout<crate::gfx::Brush>> {
        let key = self.key();
        let range = self.range(i);
        let piece = &model.text[range.clone()];
        let layout = p.gfx.block_layout(
            key.face,
            key.size * key.scale,
            [0; 3],
            (key.width * key.scale).max(1.0),
            piece,
            key.wrap,
        );
        let kept = self.kept(&layout, i, piece.len());
        let height = layout
            .lines()
            .take(kept)
            .map(|l| f64::from(l.metrics().line_height))
            .sum();
        if self.heights[i].is_nan() {
            self.measured += 1;
        }
        self.heights[i] = height;
        layout
    }

    /// How many lines of paragraph `i`'s layout are its own: all, but for the empty line after
    /// the line break of a paragraph that is not the last, which is the next paragraph's.
    fn kept(&self, layout: &parley::Layout<crate::gfx::Brush>, i: usize, len: usize) -> usize {
        let n = layout.len();
        let trailing = i + 1 < self.starts.len()
            && n > 1
            && layout
                .get(n - 1)
                .is_some_and(|l| l.text_range().start >= len);
        n - usize::from(trailing)
    }

    /// Paragraph `i` with its lines.
    fn shape(&mut self, p: &mut Painter, model: &SelectableText, i: usize) -> Para {
        let layout = self.layout(p, model, i);
        let range = self.range(i);
        let piece = &model.text[range.clone()];
        let mut lines = layout_lines(&layout, piece, self.key().scale);
        lines.truncate(self.kept(&layout, i, piece.len()));
        for l in &mut lines {
            l.range = l.range.start + range.start..l.range.end + range.start;
        }
        Para {
            lines,
            height: self.heights[i],
        }
    }

    /// The height of paragraph `i` in device px, shaping it if it never was.
    fn height(&mut self, p: &mut Painter, model: &SelectableText, i: usize) -> f64 {
        if self.heights[i].is_nan() {
            self.layout(p, model, i);
        }
        self.heights[i]
    }

    /// The height of paragraph `i` in device px: measured, or an estimate from its length.
    fn guess(&self, i: usize) -> f64 {
        let h = self.heights[i];
        if !h.is_nan() {
            return h;
        }
        let key = self.key();
        let range = self.range(i);
        let lines = estimated_lines(range.end - range.start, key.size, key.width);
        f64::from(lines * LINE * key.size * key.scale)
    }

    /// The top of paragraph `i` from the top of the text, in device px.
    fn para_y(&self, i: usize) -> f64 {
        (0..i).map(|k| self.guess(k)).sum()
    }

    fn total(&self) -> f64 {
        self.para_y(self.starts.len())
    }

    /// The paragraph that holds device-px height `y` and how far into it, by the heights as
    /// they stand; nothing is shaped. Above the text it is the first, below it the last.
    fn find(&self, y: f64) -> (usize, f64) {
        let mut dy = y;
        let last = self.starts.len() - 1;
        for i in 0..last {
            let h = self.guess(i);
            if dy < h {
                return (i, dy);
            }
            dy -= h;
        }
        (last, dy)
    }

    /// `(para, dy)` moved to the paragraph `dy` falls in, shaping each paragraph it passes.
    /// Before the start `dy` stays negative in the first; past the end, past the last's height.
    fn walk(
        &mut self,
        p: &mut Painter,
        model: &SelectableText,
        mut para: usize,
        mut dy: f64,
    ) -> (usize, f64) {
        while dy < 0.0 && para > 0 {
            para -= 1;
            dy += self.height(p, model, para);
        }
        while para + 1 < self.starts.len() {
            let h = self.height(p, model, para);
            if dy < h {
                break;
            }
            dy -= h;
            para += 1;
        }
        (para, dy)
    }

    /// The first byte and the top (device px from the paragraph's) of the first line of
    /// paragraph `para` that `wanted` takes, given its end byte and its bottom, or of the
    /// last line. No caret stops are built: this runs every frame.
    fn line_where(
        &mut self,
        p: &mut Painter,
        model: &SelectableText,
        para: usize,
        wanted: impl Fn(usize, f64) -> bool,
    ) -> (usize, f64) {
        let layout = self.layout(p, model, para);
        let range = self.range(para);
        let kept = self.kept(&layout, para, range.len());
        let mut found = (range.start, 0.0);
        for line in layout.lines().take(kept) {
            let m = line.metrics();
            let bytes = line.text_range();
            found = (range.start + bytes.start, f64::from(m.block_min_coord));
            if wanted(range.start + bytes.end, f64::from(m.block_max_coord)) {
                break;
            }
        }
        found
    }

    /// The paragraph of the anchor, and how far into it the top of the view is, device px.
    fn place(&mut self, p: &mut Painter, model: &SelectableText, a: Anchor) -> (usize, f64) {
        let para = self.para_of(a.byte);
        let (_, top) = self.line_where(p, model, para, |end, _| a.byte < end);
        (para, top + a.into * f64::from(self.key().scale))
    }

    /// Lays out what a view `view_h` tall shows when its top is `top` logical px below the top
    /// of the text, with a margin of half a view above and below, and answers where the view's
    /// top is now and how tall the text is: see the [module](self). `width` is the wrap width,
    /// and `face`, `size`, `model` are what [`draw`](Self::draw) is given.
    ///
    /// A `top` that is not finite is taken as the last answer, a `view_h` that is not a
    /// positive finite number as 0. A width, size or scale that is not a positive finite
    /// number gives a height of 0 and the top 0, as does empty text.
    #[allow(clippy::too_many_arguments)] // as `lines`, and the view
    pub fn frame(
        &mut self,
        p: &mut Painter,
        pal: &Palette,
        width: f32,
        face: Face,
        size: f32,
        model: &SelectableText,
        top: f64,
        view_h: f64,
    ) -> Frame {
        if !valid(width, size, p.scale) || self.empty(model) {
            return Frame::default();
        }
        let asked = top;
        let top = if top.is_finite() {
            top
        } else {
            self.last.map_or(0.0, |f| f.top)
        };
        let view_h = if view_h.is_finite() {
            view_h.max(0.0)
        } else {
            0.0
        };
        let scale = f64::from(p.scale);
        if !self.sync(p, width, face, size, model) {
            let layout = p.gfx.block_layout(
                face,
                size * p.scale,
                pal.text,
                (width * p.scale).max(1.0),
                &model.text,
                model.wrap,
            );
            let height = f64::from(layout.height()) / scale;
            return Frame { top, height };
        }
        if let Some(windowed) = &mut self.windowed {
            let top = if asked.is_finite() {
                top
            } else {
                self.last.map_or(0.0, |f| f.top)
            };
            let f = windowed.frame(p, model, top, view_h, self.last, &mut self.anchor);
            if view_h > 0.0 {
                self.last = Some(f);
            }
            return f;
        }
        let view = view_h * scale;
        let want = top * scale;
        let last = self.starts.len() - 1;
        let total = self.last.map_or_else(|| self.total(), |f| f.height * scale);
        let moved = self.last.map(|f| (top - f.top) * scale);
        let still = moved.is_some_and(|d| d.abs() < 0.01);
        let (para, dy) = match self.anchor {
            // The same offset as last time: keep the text where it is.
            Some(a) if still => self.place(p, model, a),
            _ if want <= 0.0 => (0, want),
            // The end, or what is past it: as far from the end as was asked.
            _ if want + view >= total - 0.5 => {
                let h = self.height(p, model, last);
                self.walk(p, model, last, h - (total - want))
            }
            // A short move: from the text that was at the top, through what is passed.
            Some(a) if moved.is_some_and(|d| d.abs() <= 2.0 * view) => {
                let (para, dy) = self.place(p, model, a);
                self.walk(p, model, para, dy + moved.unwrap_or(0.0))
            }
            _ => {
                let (para, dy) = self.find(want);
                self.height(p, model, para);
                self.walk(p, model, para, dy)
            }
        };
        // The view and half a view below it.
        let margin = view / 2.0;
        let mut below = -dy;
        let mut i = para;
        while i <= last && below < view + margin {
            below += self.height(p, model, i);
            i += 1;
        }
        // Half a view above, and more when the text ends inside the view: a caller that
        // clamps its offset to the end then lands on measured paragraphs.
        let reach = margin + (view - below).max(0.0);
        let mut above = dy;
        let mut i = para;
        while i > 0 && above < reach {
            i -= 1;
            above += self.height(p, model, i);
        }
        if !still || self.anchor.is_none() {
            let (byte, line_y) = self.line_where(p, model, para, |_, bottom| dy < bottom);
            self.anchor = Some(Anchor {
                byte,
                into: (dy - line_y) / scale,
            });
        }
        let frame = Frame {
            top: (self.para_y(para) + dy) / scale,
            height: self.total() / scale,
        };
        self.last = Some(frame);
        frame
    }

    /// The exact height of the text in logical px, by shaping every paragraph not yet shaped:
    /// the cost of laying out the whole text, which fills the painter's layout cache over and
    /// over for a text of many thousands of lines. For printing or a test, not for a frame.
    /// 0 for empty text and for a width, size or scale that is not a positive finite number.
    pub fn exact_height(
        &mut self,
        p: &mut Painter,
        pal: &Palette,
        width: f32,
        face: Face,
        size: f32,
        model: &SelectableText,
    ) -> f64 {
        if !valid(width, size, p.scale) || self.empty(model) {
            return 0.0;
        }
        if !self.sync(p, width, face, size, model) {
            return self
                .frame(p, pal, width, face, size, model, 0.0, 0.0)
                .height;
        }
        if let Some(windowed) = &mut self.windowed {
            return windowed.exact_height(p, model);
        }
        for i in 0..self.starts.len() {
            self.height(p, model, i);
        }
        self.total() / f64::from(p.scale)
    }

    /// The lines around height `y` of the text (logical px from its top), for
    /// [`SelectableText::press`] and [`SelectableText::drag`] with the same `y`: those of the
    /// paragraph there and of its two neighbours, with byte ranges in the whole text and `y`
    /// from the top of the text. For a text of at most [`WHOLE_TEXT_LIMIT`] bytes they are
    /// [`lines`](super::lines). A point above or below the text gives its first or last lines;
    /// a `y` that is not a number counts as 0. Nothing for empty text or nonsense geometry.
    /// With windowed wrapping these are the rows near the pointer, located at the origins
    /// used by the last draw if the pointer is in its clip.
    #[allow(clippy::too_many_arguments)] // as `lines`, and the height
    pub fn lines_at(
        &mut self,
        p: &mut Painter,
        pal: &Palette,
        width: f32,
        face: Face,
        size: f32,
        model: &SelectableText,
        y: f32,
    ) -> Vec<Line> {
        if !valid(width, size, p.scale) || self.empty(model) {
            return Vec::new();
        }
        if !self.sync(p, width, face, size, model) {
            return super::lines(p, pal, width, face, size, model);
        }
        if let Some(windowed) = &mut self.windowed {
            return windowed.lines_at(p, model, y);
        }
        let y = if y.is_nan() { 0.0 } else { f64::from(y) };
        let (para, _) = self.find(y * f64::from(p.scale));
        self.around(p, model, para, false)
    }

    /// The lines around the caret, for [`SelectableText::set_lines`] before a key: those of
    /// its paragraph and the two neighbours, as [`lines_at`](Self::lines_at) gives them.
    /// Windowed wrapping returns the caret's row with its adjacent rows and includes a
    /// successor when available so that a move to the end of the next row keeps its affinity.
    pub fn lines_at_caret(
        &mut self,
        p: &mut Painter,
        pal: &Palette,
        width: f32,
        face: Face,
        size: f32,
        model: &SelectableText,
    ) -> Vec<Line> {
        if !valid(width, size, p.scale) || self.empty(model) {
            return Vec::new();
        }
        if !self.sync(p, width, face, size, model) {
            return super::lines(p, pal, width, face, size, model);
        }
        if let Some(windowed) = &mut self.windowed {
            return windowed.lines_at_caret(p, model);
        }
        let para = self.para_of(model.caret);
        self.around(p, model, para, true)
    }

    /// Where the caret is, in logical px from the top left of the text: one device px wide and
    /// as tall as its line, for scrolling to it (a
    /// [`ScrollArea::reveal`](crate::scrollarea::ScrollArea::reveal)). When the caret is far
    /// from the view its `y` rests on estimates; after the [`frame`](Self::frame) that follows
    /// the scroll, ask and reveal once more. `None` for empty text or nonsense geometry.
    pub fn caret_rect(
        &mut self,
        p: &mut Painter,
        pal: &Palette,
        width: f32,
        face: Face,
        size: f32,
        model: &SelectableText,
    ) -> Option<Rect> {
        let mut lines = self.lines_at_caret(p, pal, width, face, size, model);
        lines.retain(|l| l.range.start <= model.caret && model.caret <= l.range.end);
        let line = match lines.as_slice() {
            [] => return None,
            [one] => one,
            [first, second, ..] => {
                if model.upstream {
                    first
                } else {
                    second
                }
            }
        };
        let x = x_of(line, &model.text, model.caret);
        Some(Rect::new(x, line.y, 1.0 / p.scale, line.height))
    }

    /// The lines of paragraph `para` and its neighbours. With `settled` the paragraph before it
    /// is measured first, because its height is part of where `para` starts: the top is then by
    /// the heights as they stand once that is known, and shaping the other two (which do not lie
    /// above `para`) cannot move it, so two asks in a row with nothing changed agree. That is for
    /// the caret, which is asked about again and again, and must not be placed by an estimate once
    /// and by the measure next time. Without it (a press, [`lines_at`](Self::lines_at)) the top
    /// is by the heights as they stand before any of the three is shaped, which is where
    /// [`draw`](Self::draw) put the paragraph on the screen the press came from, so the lines are
    /// where the person pressed.
    fn around(
        &mut self,
        p: &mut Painter,
        model: &SelectableText,
        para: usize,
        settled: bool,
    ) -> Vec<Line> {
        let scale = f64::from(p.scale);
        let mut before = None;
        if settled && para > 0 {
            before = Some(self.shape(p, model, para - 1));
        }
        let y = self.para_y(para);
        let mut out = Vec::new();
        let here = self.shape(p, model, para);
        let push = |out: &mut Vec<Line>, lines: Vec<Line>, top: f64| {
            // The device px row the paragraph is drawn from.
            let top = (top.round() / scale) as f32;
            out.extend(lines.into_iter().map(|mut l| {
                l.y += top;
                l
            }));
        };
        if para > 0 {
            let before = match before {
                Some(before) => before,
                None => self.shape(p, model, para - 1),
            };
            push(&mut out, before.lines, y - before.height);
        }
        push(&mut out, here.lines, y);
        if para + 1 < self.starts.len() {
            let after = self.shape(p, model, para + 1);
            push(&mut out, after.lines, y + here.height);
        }
        out
    }

    /// [`draw`](super::draw) for long text: `area` is the whole text's rectangle (its top left
    /// where the text starts, its width the wrap width, its height [`Frame::height`]), usually
    /// mostly outside the clip, and only the paragraphs inside the clip are shaped and drawn,
    /// with the selection behind them when `focused`. A text of at most
    /// [`WHOLE_TEXT_LIMIT`] bytes is drawn by [`draw`](super::draw) itself.
    #[allow(clippy::too_many_arguments)] // as `draw`
    pub fn draw(
        &mut self,
        p: &mut Painter,
        pal: &Palette,
        area: Rect,
        face: Face,
        size: f32,
        model: &SelectableText,
        focused: bool,
    ) {
        let finite = area.x.is_finite() && area.y.is_finite() && area.h > 0.0;
        if !finite || !valid(area.w, size, p.scale) || self.empty(model) {
            return;
        }
        if !self.sync(p, area.w, face, size, model) {
            super::draw(p, pal, area, face, size, model, focused);
            return;
        }
        if let Some(windowed) = &mut self.windowed {
            windowed.draw(p, pal, area, model, focused);
            return;
        }
        let old = p.clip(area);
        // The device px corner of the text, and the heights of the text the clip shows.
        let corner = ((area.x * p.scale).round(), (area.y * p.scale).round());
        let (_, clip_top, _, clip_bottom) = p.clip_dev();
        let origin = f64::from(corner.1) + f64::from(p.origin().1);
        let (y0, y1) = (
            f64::from(clip_top) - origin,
            f64::from(clip_bottom) - origin,
        );
        if y1 > y0 {
            let (mut para, dy) = self.find(y0);
            let mut y = y0 - dy;
            let selection = model.selection();
            // One device px more: a paragraph's rows are rounded.
            while para < self.starts.len() && y < y1 + 1.0 {
                let layout = self.layout(p, model, para);
                let range = self.range(para);
                let top = corner.1 + y.round() as f32;
                if focused && selection.start < range.end && selection.end > range.start {
                    let lines = self.shape(p, model, para).lines;
                    highlight(p, pal, (corner.0, top), &lines, face, size, model);
                }
                p.draw_layout_tinted(&layout, corner.0 / p.scale, top / p.scale, pal.text);
                y += self.height(p, model, para).max(1.0);
                para += 1;
            }
        }
        p.restore(old);
    }
}

#[cfg(test)]
#[path = "long_tests.rs"]
mod tests;

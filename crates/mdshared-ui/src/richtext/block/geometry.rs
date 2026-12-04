//! A shaped block and what it answers: the lines, the boxes, a point to a caret, a caret to a
//! rectangle, a range to rectangles. Every query is pure: the block never changes after it is
//! shaped.

use super::Span;
use crate::gfx::{Brush, Rect, Rgb};
use crate::textfield::line::{Line, Stop};
use parley::{Cluster, Layout};
use std::ops::Range;

/// Which side of an offset a caret is on where one offset stands at two places: the end of a
/// wrapped line and the start of the next, the seam between left-to-right and right-to-left
/// text. Hit testing returns the side the point was on; a caret rectangle is drawn on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Affinity {
    /// Attached to the character after the offset: at a wrap, the start of the later line.
    #[default]
    Downstream,
    /// Attached to the character before the offset: at a wrap, the end of the earlier line.
    Upstream,
}

impl Affinity {
    fn parley(self) -> parley::Affinity {
        match self {
            Affinity::Downstream => parley::Affinity::Downstream,
            Affinity::Upstream => parley::Affinity::Upstream,
        }
    }

    pub(super) fn of(a: parley::Affinity) -> Self {
        match a {
            parley::Affinity::Downstream => Affinity::Downstream,
            parley::Affinity::Upstream => Affinity::Upstream,
        }
    }
}

/// A place between two characters of a block: a byte offset into its text and the [`Affinity`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Caret {
    /// The UTF-8 byte offset, on a character boundary.
    pub offset: usize,
    /// The side, where the offset is at two places.
    pub affinity: Affinity,
}

impl Caret {
    /// A caret at `offset` attached to the character after it.
    pub fn at(offset: usize) -> Self {
        Self {
            offset,
            affinity: Affinity::Downstream,
        }
    }
}

/// One visual line of a block, in logical px from the block's top left. Lines are stacked: each
/// line's `top` is the one before it's `top + height`, the first is at 0.
///
/// `#[non_exhaustive]`: a field may be added.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct LineMetrics {
    /// The line's bytes, including the line break that ends it, if it ends in one. The range of
    /// a wrapped line ends where the next begins.
    pub range: Range<usize>,
    /// Where the line's text ends: `range.end` without its line break. A caret never stands
    /// between the text and the break.
    pub content_end: usize,
    /// The top of the line box.
    pub top: f32,
    /// The height of the line box: the line height of the largest text on the line.
    pub height: f32,
    /// The baseline, from the block's top.
    pub baseline: f32,
    /// The distance from the baseline up to the top of the tallest text on the line.
    pub ascent: f32,
    /// The distance from the baseline down to the bottom of the deepest text on the line.
    pub descent: f32,
    /// The left edge of the line's content (not zero when the block is aligned).
    pub left: f32,
    /// The width of the line's content, an inline box included.
    pub width: f32,
}

/// One rectangle of a selection: a stretch of one line.
///
/// `#[non_exhaustive]`: a field may be added.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct RangeRect {
    /// The stretch, as tall as its line box.
    pub rect: Rect,
    /// The index of its line in [`RichBlock::lines`].
    pub line: usize,
}

/// An inline box placed by the layout.
///
/// `#[non_exhaustive]`: a field may be added.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct PlacedBox {
    /// The caller's name for the box.
    pub id: u64,
    /// The byte of the U+FFFC the box stands at.
    pub at: usize,
    /// Where the box is, in logical px from the block's top left.
    pub rect: Rect,
}

/// What is under a point, as [`RichBlock::hit_exact`] says.
///
/// `#[non_exhaustive]`: a kind may be added.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Inside {
    /// A character: the byte offset where its cluster starts, and the link id of the span it is
    /// in, if that span is a link.
    Text {
        /// The cluster's first byte.
        offset: usize,
        /// The link the character belongs to.
        link: Option<u32>,
    },
    /// An inline box, by its id.
    Box(u64),
}

/// A block of text shaped at one width and scale, immutable. Made by
/// [`RichLayouts::layout`](super::RichLayouts::layout); see the [module](super) for what it
/// answers in and for what it leaves to the caller.
pub struct RichBlock {
    pub(super) layout: Layout<Brush>,
    pub(super) scale: f32,
    pub(super) len: usize,
    /// The block's text as the caller gave it (boxes at their U+FFFC), for the movement by word
    /// and by grapheme.
    pub(super) text: Box<str>,
    pub(super) lines: Vec<LineMetrics>,
    /// The cells of each line, parallel to `lines`.
    pub(super) cells: Vec<Line>,
    /// The spans that were usable, sorted.
    pub(super) spans: Vec<Span>,
    pub(super) boxes: Vec<PlacedBox>,
    pub(super) height: f32,
    pub(super) width: f32,
    /// The ascent and descent of the block's own style with no text, for a caret in an empty
    /// line.
    pub(super) reference: (f32, f32),
    /// What `Ink::Text` and `Ink::Link` resolved to when the block was shaped, for the
    /// decorations the drawing adds.
    pub(super) colours: (Rgb, Rgb),
    /// What an input method's preedit adds, for a block made by `RichLayouts::compose`: with it,
    /// `text`, `len`, `lines` and `boxes` are the shaped text's and the public queries map.
    pub(super) composed: Option<Box<super::compose::Composed>>,
}

impl RichBlock {
    /// The block of a text that cannot be shaped (a width or a scale that is not a usable
    /// number): no lines, height 0.
    pub(super) fn nothing(len: usize) -> Self {
        Self {
            layout: Layout::new(),
            scale: 1.0,
            len,
            text: Box::from(""),
            lines: Vec::new(),
            cells: Vec::new(),
            spans: Vec::new(),
            boxes: Vec::new(),
            height: 0.0,
            width: 0.0,
            reference: (0.0, 0.0),
            colours: ([0; 3], [0; 3]),
            composed: None,
        }
    }

    /// The height of all the lines, 0 for a block that could not be shaped. An empty text has
    /// one line, of its style's height.
    pub fn height(&self) -> f32 {
        self.height
    }

    /// The right edge of the rightmost line's content, in logical px.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// The length of the block's text in bytes.
    pub fn text_len(&self) -> usize {
        self.doc_len()
    }

    /// The lines, top to bottom. There is at least one unless the block could not be shaped, and
    /// a text that ends in a line break has a last, empty line after it.
    pub fn lines(&self) -> &[LineMetrics] {
        self.doc_lines()
    }

    /// The inline boxes that were placed, sorted by their position in the text.
    pub fn boxes(&self) -> &[PlacedBox] {
        self.doc_boxes()
    }

    /// The index of the line `caret` is on: at a wrap, the earlier line for an upstream caret
    /// and the later one for a downstream caret. The bytes of a hard break belong to the line
    /// it ends and both affinities just after it belong to the next line. An offset past the
    /// text is on the last line. 0 for a block with no lines.
    pub fn line_of(&self, caret: Caret) -> usize {
        self.line_of_d(self.disp(caret))
    }

    /// [`line_of`](Self::line_of) for a caret in the shaped text.
    pub(super) fn line_of_d(&self, caret: Caret) -> usize {
        let n = self.lines.len();
        for (k, l) in self.lines.iter().enumerate() {
            let before_end = caret.offset < l.range.end;
            let wrap_end = caret.offset == l.range.end
                && l.content_end == l.range.end
                && caret.affinity == Affinity::Upstream;
            if before_end || wrap_end || k + 1 == n {
                return k;
            }
        }
        0
    }

    /// The line at `y` from the block's top: the first for a point above the block, the last for
    /// one below it.
    pub(super) fn line_at(&self, y: f32) -> usize {
        self.lines
            .iter()
            .position(|l| y < l.top + l.height)
            .unwrap_or(self.lines.len().saturating_sub(1))
    }

    /// The caret nearest to the point `(x, y)`, always at a stop the block has (a place between
    /// two clusters, an inline box's edge). A point above the block hits its first line, below
    /// it the last; left or right of a line hits its start or end. The end of a wrapped line is
    /// [`Affinity::Upstream`] and a line that ends in a break is hit before the break. NaN
    /// coordinates hit the last line's end or the first cell, never panic.
    pub fn hit_test(&self, x: f32, y: f32) -> Caret {
        self.model(self.hit_test_d(x, y))
    }

    fn hit_test_d(&self, x: f32, y: f32) -> Caret {
        let k = self.line_at(y);
        let (Some(line), Some(cells)) = (self.lines.get(k), self.cells.get(k)) else {
            return Caret::default();
        };
        if line.range.is_empty() {
            return Caret::at(line.range.start);
        }
        let stop = cells.hit(x);
        if stop.byte > line.content_end && line.content_end < line.range.end {
            return Caret::at(line.content_end);
        }
        let offset = stop.byte.clamp(line.range.start, line.range.end);
        let wrapped = offset == line.range.end && k + 1 < self.lines.len();
        Caret {
            offset,
            affinity: if wrapped {
                Affinity::Upstream
            } else {
                Affinity::of(stop.affinity)
            },
        }
    }

    /// What is exactly under the point `(x, y)`: the character cell or the inline box it is on,
    /// or `None` for a point outside the block, left or right of the line's content, or on a
    /// line break. Unlike [`hit_test`](Self::hit_test) it never rounds to a stop, so it says
    /// whether a click landed on a link or an image.
    pub fn hit_exact(&self, x: f32, y: f32) -> Option<Inside> {
        match self.hit_exact_d(x, y)? {
            Inside::Text { offset, link } => Some(Inside::Text {
                offset: self.model_off(offset),
                link,
            }),
            other => Some(other),
        }
    }

    fn hit_exact_d(&self, x: f32, y: f32) -> Option<Inside> {
        if !(y >= 0.0 && y < self.height) {
            return None;
        }
        let bytes = self.cells.get(self.line_at(y))?.cell_exact(x)?;
        if let Some(b) = self.boxes.iter().find(|b| b.at == bytes.start) {
            return Some(Inside::Box(b.id));
        }
        let i = self.spans.partition_point(|s| s.range.end <= bytes.start);
        let link = self
            .spans
            .get(i)
            .filter(|s| s.range.start <= bytes.start)
            .and_then(|s| s.style.get_link());
        Some(Inside::Text {
            offset: bytes.start,
            link,
        })
    }

    /// The stop `caret` names on line `k`: an offset inside the line break is before it.
    pub(super) fn stop(&self, k: usize, caret: Caret) -> Stop {
        let line = &self.lines[k];
        if caret.offset > line.content_end && line.content_end < line.range.end {
            return Stop {
                byte: line.content_end,
                affinity: parley::Affinity::Downstream,
            };
        }
        Stop {
            byte: caret.offset,
            affinity: caret.affinity.parley(),
        }
    }

    /// The ascent and descent of the text at `caret`: the character after the offset for a
    /// downstream caret, before it for an upstream one, and the other when there is none; an
    /// empty line has its style's.
    fn text_at(&self, caret: Caret) -> (f32, f32) {
        let probe = |byte: usize| {
            Cluster::from_byte_index(&self.layout, byte)
                .filter(|c| !c.text_range().is_empty())
                .map(|c| {
                    let run = c.run();
                    let m = run.font_metrics();
                    (m.ascent / self.scale, m.descent / self.scale)
                })
        };
        let after = probe(caret.offset).filter(|_| caret.offset < self.len);
        let before = caret
            .offset
            .checked_sub(1)
            .and_then(probe)
            .filter(|_| caret.offset <= self.len);
        let found = match caret.affinity {
            Affinity::Downstream => after.or(before),
            Affinity::Upstream => before.or(after),
        };
        found.unwrap_or(self.reference)
    }

    /// The caret's rectangle: one device pixel wide (the caller widens it), at the caret's x,
    /// as tall as the text at the caret (its run's ascent and descent, standing on the line's
    /// baseline, held inside the line box), so a caret in small text on a line with large text is
    /// short. Next to an inline box it is as tall as the box. A caret in an empty line is as
    /// tall as the block's style. A block that could not be shaped gives an empty rectangle at
    /// the origin.
    pub fn caret_rect(&self, caret: Caret) -> Rect {
        let w = 1.0 / self.scale;
        if self.lines.is_empty() {
            return Rect::new(0.0, 0.0, w, 0.0);
        }
        let caret = self.disp_for_caret(caret);
        let caret = Caret {
            offset: caret.offset.min(self.len),
            ..caret
        };
        let k = self.line_of_d(caret);
        let line = &self.lines[k];
        let x = self.cells[k].x(self.stop(k, caret));
        let beside_box = self.boxes.iter().find(|b| match caret.affinity {
            Affinity::Downstream => b.at == caret.offset,
            Affinity::Upstream => b.at + 3 == caret.offset,
        });
        let (top, bottom) = match beside_box {
            Some(b) => (b.rect.y, b.rect.y + b.rect.h),
            None => {
                let (ascent, descent) = self.text_at(caret);
                (line.baseline - ascent, line.baseline + descent)
            }
        };
        let (floor, ceiling) = (line.top, line.top + line.height);
        let top = top.clamp(floor, ceiling);
        let bottom = bottom.clamp(top, ceiling);
        Rect::new(x, top, w, bottom - top)
    }

    /// The whole line the caret is on, as a one-device-pixel-wide rectangle as tall as the line
    /// box, for a caller that wants a caret that spans the line.
    pub fn caret_line_box(&self, caret: Caret) -> Rect {
        let w = 1.0 / self.scale;
        if self.lines.is_empty() {
            return Rect::new(0.0, 0.0, w, 0.0);
        }
        let caret = self.disp_for_caret(caret);
        let caret = Caret {
            offset: caret.offset.min(self.len),
            ..caret
        };
        let k = self.line_of_d(caret);
        let line = &self.lines[k];
        Rect::new(
            self.cells[k].x(self.stop(k, caret)),
            line.top,
            w,
            line.height,
        )
    }

    /// The rectangles each of `ranges` covers, one answer per range in the order asked: for each
    /// line the range touches, top to bottom, one rectangle per stretch that is joined
    /// visually, as tall as the line box. Right-to-left text inside a line can give several for
    /// one line. The rectangles cover whole clusters (a range that ends inside one covers it).
    /// A line break is not covered, so a selected break has no band of its own; the caller makes
    /// one from [`lines`](Self::lines) if it wants it. An empty or reversed range, or one past
    /// the text, gives an empty answer for its place (past the text it is cut to the text first).
    pub fn range_rects(&self, ranges: &[Range<usize>]) -> Vec<Vec<RangeRect>> {
        ranges.iter().map(|r| self.rects_of(r)).collect()
    }

    fn rects_of(&self, range: &Range<usize>) -> Vec<RangeRect> {
        let (start, end) = (
            self.disp_off(range.start),
            self.disp_off(range.end).min(self.len),
        );
        let mut out = Vec::new();
        if start >= end {
            return out;
        }
        for (k, line) in self.lines.iter().enumerate() {
            if line.range.start >= end || line.range.end <= start {
                continue;
            }
            self.cells[k].spans(start..end, |s| {
                out.push(RangeRect {
                    rect: Rect::new(s.start, line.top, s.end - s.start, line.height),
                    line: k,
                });
            });
        }
        out
    }
}

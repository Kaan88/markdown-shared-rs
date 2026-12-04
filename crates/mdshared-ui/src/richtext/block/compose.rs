//! A block while an input method composes in it: the preedit shaped in place of the range the
//! commit will replace, and every question answered in the document's offsets.
//!
//! [`RichLayouts::compose`](super::RichLayouts::compose) shapes the block's text with the preedit
//! standing where [`Composition::replace`] is, styled as the run at the start of that range (the
//! run before it where two runs meet), so the text after the caret moves along instead of being
//! covered, and the line breaks follow. The result is a [`RichBlock`] like any other, and the
//! caller draws it the same way ([`draw_composition`](super::draw_composition) adds the
//! underline); what differs is that every offset it takes or gives is the document's:
//!
//! - An offset inside `replace` is `replace.start`, and one after it is where it stands in the
//!   document, not in the shaped text (the rule of `TextArea`'s `Shaped::display` and `model`).
//! - A hit inside the preedit gives `replace.start`.
//! - [`caret_rect`](RichBlock::caret_rect) of a caret anywhere in `replace` (the caller's caret
//!   is at its start) is where the input method's own caret stands in the preedit.
//! - [`lines`](RichBlock::lines) and [`boxes`](RichBlock::boxes) are in document offsets too; a
//!   line that is wholly inside the preedit has the empty range at `replace.start`.
//! - [`ime_area`](RichBlock::ime_area) is the rectangle to give the input method.
//!
//! Nothing is applied to the document: a commit is the caller's edit, as
//! [`Composer`](crate::richtext::ime::Composer) reports it.
//!
//! Deliberately not here: the state of a composition across events
//! ([`Composer`](crate::richtext::ime::Composer)), and a composition in two blocks.

use super::geometry::{Caret, LineMetrics, PlacedBox, RichBlock};
use super::shape::{shape, valid_boxes, valid_spans};
use super::{BlockText, InlineBox, Span};
use crate::gfx::{Gfx, Rect};
use crate::textfield::Preedit;
use std::ops::Range;

/// A composition in one block: the preedit shown in place of `replace`.
///
/// `#[non_exhaustive]`: built with [`Composition::new`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Composition {
    /// The caller's id of the block, as given to [`RichLayouts::layout`](super::RichLayouts::layout).
    pub block: u64,
    /// The bytes of the block's text the commit will replace: the selection when the composition
    /// began, fixed while it lasts. A range that is out of the text, reversed or not on character
    /// boundaries is cut to the text, put in order and brought to boundaries.
    pub replace: Range<usize>,
    /// What the input method is composing and where its caret or clause is in it.
    pub preedit: Preedit,
}

impl Composition {
    /// The composition of `preedit` over `replace` in block `block`.
    pub fn new(block: u64, replace: Range<usize>, preedit: Preedit) -> Self {
        Self {
            block,
            replace,
            preedit,
        }
    }
}

/// What a composed block knows beyond a plain one.
pub(super) struct Composed {
    /// The replaced range, in the document's offsets (sane: in the text, on boundaries).
    replace: Range<usize>,
    /// Where the preedit starts in the shaped text (`replace.start`) and its length.
    start: usize,
    plen: usize,
    /// The input method's caret in the shaped text.
    pub(super) caret: usize,
    /// The input method's clause in the shaped text, when it has one.
    pub(super) clause: Option<Range<usize>>,
    /// The document's length.
    doc_len: usize,
    /// The lines and boxes with the document's offsets.
    lines: Vec<LineMetrics>,
    boxes: Vec<PlacedBox>,
}

impl Composed {
    /// The shaped text's offset of the document's `o`.
    pub(super) fn display(&self, o: usize) -> usize {
        if o <= self.start {
            o
        } else if o < self.replace.end {
            self.start
        } else {
            (o - self.replace.end).saturating_add(self.start + self.plen)
        }
    }

    /// The document's offset of the shaped text's `d`.
    pub(super) fn model(&self, d: usize) -> usize {
        if d <= self.start {
            d
        } else if d < self.start + self.plen {
            self.start
        } else {
            (d - self.start - self.plen).saturating_add(self.replace.end)
        }
    }

    /// The shaped range of the preedit.
    pub(super) fn preedit(&self) -> Range<usize> {
        self.start..self.start + self.plen
    }
}

/// `range` cut to `text` and brought to character boundaries, in order.
fn sane(text: &str, range: &Range<usize>) -> Range<usize> {
    let cut = |mut o: usize, up: bool| {
        o = o.min(text.len());
        while !text.is_char_boundary(o) {
            if up {
                o += 1;
            } else {
                o -= 1;
            }
        }
        o
    };
    let (a, b) = (range.start.min(range.end), range.start.max(range.end));
    cut(a, false)..cut(b, true)
}

/// The spans of the document as they stand around a preedit of `plen` bytes that replaces
/// `replace`: the run at the start of `replace` takes the preedit in, the others keep their text.
fn spans_around(spans: &[Span], replace: &Range<usize>, plen: usize) -> Vec<Span> {
    let (start, end) = (replace.start, replace.end);
    let shift = |o: usize| o - end + start + plen;
    // The run before the caret, so typing after a bold word is bold and typing before it is not;
    // at the very start of the text, the run that begins there.
    let pick = if start == 0 {
        spans.iter().position(|s| s.range.start == 0)
    } else {
        spans
            .iter()
            .position(|s| s.range.start < start && start <= s.range.end)
    };
    let mut out = Vec::new();
    for (i, s) in spans.iter().enumerate() {
        let (a, b) = (s.range.start, s.range.end);
        if Some(i) == pick {
            let to = if b >= end { shift(b) } else { start + plen };
            out.push(Span::new(a.min(start)..to, s.style));
            continue;
        }
        if a < start {
            out.push(Span::new(a..b.min(start), s.style));
        }
        if b > end {
            out.push(Span::new(shift(a.max(end))..shift(b), s.style));
        }
    }
    out.retain(|s| s.range.start < s.range.end);
    out.sort_by_key(|s| s.range.start);
    out
}

/// The boxes of the document as they stand after the replacement: those inside it are gone.
fn boxes_around(boxes: &[InlineBox], replace: &Range<usize>, plen: usize) -> Vec<InlineBox> {
    let mut out = Vec::new();
    for b in boxes {
        let mut b = b.clone();
        if b.at + 3 <= replace.start {
            out.push(b);
        } else if b.at >= replace.end {
            b.at = b.at - replace.end + replace.start + plen;
            out.push(b);
        }
    }
    out
}

/// Shapes `text` with `comp`'s preedit in place of its `replace`.
pub(super) fn shape_composed(
    gfx: &mut Gfx,
    width: f32,
    scale: f32,
    text: &BlockText<'_>,
    comp: &Composition,
) -> RichBlock {
    let replace = sane(text.text, &comp.replace);
    let pre = &comp.preedit.text;
    let plen = pre.len();
    let mut display = String::with_capacity(text.text.len() + plen);
    display.push_str(&text.text[..replace.start]);
    display.push_str(pre);
    display.push_str(&text.text[replace.end..]);
    let spans = spans_around(&valid_spans(text.text, text.spans), &replace, plen);
    let boxes = boxes_around(&valid_boxes(text.text, text.boxes), &replace, plen);
    let shaped = BlockText::new(&display, text.style)
        .spans(&spans)
        .boxes(&boxes);
    let mut block = shape(gfx, width, scale, &shaped);

    let ok = |i: usize| i <= plen && pre.is_char_boundary(i);
    let cursor = comp
        .preedit
        .cursor
        .filter(|&(a, b)| a <= b && ok(a) && ok(b));
    let start = replace.start;
    let mut c = Composed {
        start,
        plen,
        caret: start + cursor.map_or(plen, |c| c.1),
        clause: cursor
            .filter(|c| c.0 < c.1)
            .map(|c| start + c.0..start + c.1),
        doc_len: text.text.len(),
        lines: Vec::new(),
        boxes: Vec::new(),
        replace,
    };
    c.lines = block
        .lines
        .iter()
        .map(|l| {
            let mut l = l.clone();
            l.range = c.model(l.range.start)..c.model(l.range.end);
            l.content_end = c.model(l.content_end).clamp(l.range.start, l.range.end);
            l
        })
        .collect();
    c.boxes = block
        .boxes
        .iter()
        .map(|b| {
            let mut b = b.clone();
            b.at = c.model(b.at);
            b
        })
        .collect();
    block.composed = Some(Box::new(c));
    block
}

impl RichBlock {
    /// The shaped text's offset of the document's `offset` (the same for a plain block).
    pub(super) fn disp_off(&self, offset: usize) -> usize {
        self.composed.as_ref().map_or(offset, |c| c.display(offset))
    }

    /// The document's offset of the shaped text's `offset`.
    pub(super) fn model_off(&self, offset: usize) -> usize {
        self.composed.as_ref().map_or(offset, |c| c.model(offset))
    }

    /// `caret` in the shaped text.
    pub(super) fn disp(&self, caret: Caret) -> Caret {
        Caret {
            offset: self.disp_off(caret.offset),
            ..caret
        }
    }

    /// `caret` of the shaped text in the document.
    pub(super) fn model(&self, caret: Caret) -> Caret {
        Caret {
            offset: self.model_off(caret.offset),
            ..caret
        }
    }

    /// The caret to draw for the document's `caret`: inside the replaced range, the input
    /// method's own caret in the preedit; elsewhere the plain mapping.
    pub(super) fn disp_for_caret(&self, caret: Caret) -> Caret {
        match &self.composed {
            Some(c) if c.plen > 0 && (c.start..=c.replace.end).contains(&caret.offset) => Caret {
                offset: c.caret,
                affinity: if c.caret > c.start {
                    super::geometry::Affinity::Upstream
                } else {
                    super::geometry::Affinity::Downstream
                },
            },
            _ => self.disp(caret),
        }
    }

    /// Whether the block has an input method's preedit in it ([`RichLayouts::compose`](super::RichLayouts::compose)).
    pub fn is_composed(&self) -> bool {
        self.composed.is_some()
    }

    /// The rectangle to give the input method as the composition's place (through
    /// [`candidate_area`](crate::richtext::ime::candidate_area) and `Cx::set_ime_focus`, after the
    /// block's origin is added): from the start of the preedit to its end on the line the
    /// input method's caret is on, or only its clause when it marks one, as tall as that line.
    /// On Windows the candidate list is then placed beside it and not over it. It holds the
    /// caret. `None` for a block that is not composed or could not be shaped.
    pub fn ime_area(&self) -> Option<Rect> {
        let c = self.composed.as_ref()?;
        if self.lines.is_empty() {
            return None;
        }
        let caret = self.disp_for_caret(Caret::at(c.start));
        let k = self.line_of_d(caret);
        let (line, cells) = (&self.lines[k], &self.cells[k]);
        let caret_x = cells.x(self.stop(k, caret));
        let range = c.clause.clone().unwrap_or_else(|| c.preedit());
        let (mut x0, mut x1) = (caret_x, caret_x);
        let (lo, hi) = (
            range.start.max(line.range.start),
            range.end.min(line.content_end),
        );
        if lo < hi {
            cells.spans(lo..hi, |s| {
                x0 = x0.min(s.start);
                x1 = x1.max(s.end);
            });
        }
        let w = (x1 - x0).max(1.0 / self.scale);
        Some(Rect::new(x0, line.top, w, line.height))
    }

    /// The document's length when composed, else the text's (what `text_len` answers).
    pub(super) fn doc_len(&self) -> usize {
        self.composed.as_ref().map_or(self.len, |c| c.doc_len)
    }

    pub(super) fn doc_lines(&self) -> &[LineMetrics] {
        self.composed.as_ref().map_or(&self.lines, |c| &c.lines)
    }

    pub(super) fn doc_boxes(&self) -> &[PlacedBox] {
        self.composed.as_ref().map_or(&self.boxes, |c| &c.boxes)
    }
}

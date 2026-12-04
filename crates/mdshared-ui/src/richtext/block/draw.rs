//! Drawing a shaped block, in three passes the caller can put its own drawing between: the
//! background ([`draw_back`]: highlights, then the selection), the text ([`draw_text`]: glyphs in
//! their inks, then underlines, strike-throughs and link underlines) and the caret
//! ([`draw_caret`]). A caller with inline boxes draws its images after the text and before the
//! caret, and a selection tint over them with [`draw_box_selection`]; a caller without boxes
//! calls [`draw`], which is the three in order.
//!
//! The glyphs are drawn by [`Painter::rich_text`] from the layout the block kept, so they come
//! from the same glyph cache and masks as every other text. A brush can carry a colour and
//! nothing else, so the rest is drawn here, in device pixels, from the same numbers the geometry
//! answers with: a highlight is the run's content box (its font's ascent and descent on the
//! line's baseline, held inside the line box) over the run's stretch of each line, a selection
//! is [`RichBlock::range_rects`] at 0.35 alpha as a text field draws it, an underline and a
//! strike are the run's font's own offsets and thickness, at least one device pixel, kept inside
//! the line box. An inline box's U+FFFC draws no ink and no decoration runs over it.
//!
//! Every function takes the block's top left corner `(x, y)` in logical px, honours the
//! painter's offset and clip, changes nothing it is given, and draws nothing for an origin that
//! is not a number, or when the painter's scale is not the scale the block was shaped at (the
//! glyphs would be the wrong size; ask [`RichLayouts`](super::RichLayouts) again at the scale
//! being drawn at).
//!
//! A block made by [`RichLayouts::compose`](super::RichLayouts::compose) has the input method's
//! preedit in its text, so the passes above draw it as text (in the run it stands in, selection
//! and caret in the document's offsets); [`draw_composition`] adds what marks it: a thin
//! underline under the whole preedit and a thick one under the clause the input method selects,
//! which [`draw`] does after the text. A caller that draws the passes itself calls it after
//! [`draw_text`].
//!
//! Deliberately not here: spelling squiggles (the caller draws them with
//! [`Painter::wavy_underline`] from [`RichBlock::range_rects`] and [`LineMetrics`]), the images
//! and the blink (the caller says whether the caret shows).

use super::Ink;
use super::geometry::{Caret, RichBlock};
use crate::gfx::{Painter, Rect, Rgb};
use crate::theme::Palette;
use parley::Cluster;
use std::ops::Range;

/// The share of the selection colour laid over the background, as a text field draws it.
const SELECTION_ALPHA: f32 = 0.35;

/// The colours the three passes use that no run carries.
///
/// `#[non_exhaustive]`: built with [`BlockColors::new`] or [`BlockColors::from_palette`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct BlockColors {
    /// The selection, laid over the background at 0.35 alpha.
    pub selection: Rgb,
    /// The caret.
    pub caret: Rgb,
    /// The underline of the input method's preedit ([`draw_composition`]).
    pub preedit: Rgb,
}

impl BlockColors {
    /// These two colours, with the caret's colour for the preedit's underline too (change it
    /// with [`with_preedit`](Self::with_preedit)).
    pub fn new(selection: Rgb, caret: Rgb) -> Self {
        Self {
            selection,
            caret,
            preedit: caret,
        }
    }

    /// The palette's selection colour and its text colour for the caret and the preedit's
    /// underline, as the toolkit's text fields use them.
    pub fn from_palette(pal: &Palette) -> Self {
        Self::new(pal.selection, pal.text)
    }

    /// These colours with `preedit` as the underline of the input method's preedit.
    pub fn with_preedit(mut self, preedit: Rgb) -> Self {
        self.preedit = preedit;
        self
    }
}

/// Where a block is on the bitmap: its origin in device px, and the scale.
struct Frame {
    x: i32,
    y: i32,
    scale: f32,
}

impl Frame {
    /// `None` when nothing can be drawn: an origin or a scale that is not a number, or a
    /// painter whose scale is not the one the block was shaped at.
    fn of(p: &Painter<'_>, block: &RichBlock, x: f32, y: f32) -> Option<Frame> {
        let scale = p.scale;
        let usable = x.is_finite()
            && y.is_finite()
            && scale.is_finite()
            && scale > 0.0
            && (scale - block.scale).abs() <= 1e-4 * scale;
        usable.then(|| {
            let (ox, oy) = p.origin();
            Frame {
                x: ((x * scale).round() as i32).saturating_add(ox),
                y: ((y * scale).round() as i32).saturating_add(oy),
                scale,
            }
        })
    }

    fn dx(&self, v: f32) -> i32 {
        self.x.saturating_add((v * self.scale).round() as i32)
    }

    fn dy(&self, v: f32) -> i32 {
        self.y.saturating_add((v * self.scale).round() as i32)
    }

    /// Fills `r` (logical px from the block's corner) at `alpha`. Edges are rounded the way the
    /// glyphs are placed, so two rectangles that share an edge share a pixel row or column.
    fn fill(&self, p: &mut Painter<'_>, r: Rect, c: Rgb, alpha: f32) {
        p.fill_dev(
            self.dx(r.x),
            self.dy(r.y),
            self.dx(r.x + r.w),
            self.dy(r.y + r.h),
            c,
            alpha,
        );
    }
}

/// One stretch of a run on one line: where it is across, and the font numbers of its run, in
/// device px.
struct Piece {
    line: usize,
    x0: f32,
    x1: f32,
    ascent: f32,
    descent: f32,
    underline: (f32, f32),
    strike: (f32, f32),
}

/// Calls `visit` for each visual stretch of `range` on each line it touches, without the line
/// breaks and, with `skip_boxes`, without the inline boxes' bytes.
fn pieces(block: &RichBlock, range: Range<usize>, skip_boxes: bool, mut visit: impl FnMut(Piece)) {
    let mut parts = vec![range.clone()];
    if skip_boxes {
        parts.clear();
        let mut from = range.start;
        for b in block.boxes.iter().filter(|b| b.at >= range.start) {
            if b.at >= range.end {
                break;
            }
            if b.at > from {
                parts.push(from..b.at);
            }
            from = b.at + 3;
        }
        if from < range.end {
            parts.push(from..range.end);
        }
    }
    for part in parts {
        for (k, line) in block.lines.iter().enumerate() {
            let (lo, hi) = (
                part.start.max(line.range.start),
                part.end.min(line.content_end),
            );
            if lo >= hi {
                continue;
            }
            let Some(cluster) = Cluster::from_byte_index(&block.layout, lo) else {
                continue;
            };
            let m = *cluster.run().font_metrics();
            block.cells[k].spans(lo..hi, |s| {
                visit(Piece {
                    line: k,
                    x0: s.start,
                    x1: s.end,
                    ascent: m.ascent,
                    descent: m.descent,
                    underline: (m.underline_offset, m.underline_size),
                    // A font whose strike-through sits near the baseline (or has no usable
                    // number) would draw it as a second baseline: it goes at half the ascent.
                    strike: (
                        if m.strikethrough_offset >= m.ascent * 0.2 {
                            m.strikethrough_offset
                        } else {
                            m.ascent / 2.0
                        },
                        m.strikethrough_size,
                    ),
                });
            });
        }
    }
}

/// The background pass: the highlights of the runs that have one (explicit colours, kept
/// whatever the theme), then the `selection` ranges (byte ranges of the block's text; empty,
/// reversed and out-of-range ones draw nothing) in `colors.selection` at 0.35 alpha, so the
/// selection shows over a highlight and the text drawn after both shows over it.
///
/// A highlight is the run's content box on each line it is on; a selection is as tall as the
/// line box, the same rectangles [`RichBlock::range_rects`] answers. A selected inline box is
/// covered here too, under the caller's image: [`draw_box_selection`] tints over it.
pub fn draw_back(
    p: &mut Painter<'_>,
    block: &RichBlock,
    x: f32,
    y: f32,
    colors: &BlockColors,
    selection: &[Range<usize>],
) {
    let Some(f) = Frame::of(p, block, x, y) else {
        return;
    };
    for span in &block.spans {
        let Some(colour) = span.style.get_highlight() else {
            continue;
        };
        pieces(block, span.range.clone(), false, |s| {
            let line = &block.lines[s.line];
            let base = line.baseline;
            let top = (base - s.ascent / f.scale).clamp(line.top, line.top + line.height);
            let bottom = (base + s.descent / f.scale).clamp(top, line.top + line.height);
            f.fill(
                p,
                Rect::new(s.x0, top, s.x1 - s.x0, bottom - top),
                colour,
                1.0,
            );
        });
    }
    for rects in block.range_rects(selection) {
        for r in rects {
            f.fill(p, r.rect, colors.selection, SELECTION_ALPHA);
        }
    }
}

/// The text pass: the glyphs in their inks (the block's colours for [`Ink::Text`](super::Ink)
/// and [`Ink::Link`](super::Ink), the run's own for an explicit one), then the underlines and
/// strike-throughs of the runs that have them, in the run's ink. A run that is a link
/// ([`RunStyle::link`](super::RunStyle::link)) is underlined too. An inline box's place draws
/// nothing; the caller's image goes there after this pass.
pub fn draw_text(p: &mut Painter<'_>, block: &RichBlock, x: f32, y: f32) {
    let Some(f) = Frame::of(p, block, x, y) else {
        return;
    };
    p.rich_text(&block.layout, x, y);
    for span in &block.spans {
        let run = &span.style;
        let underline = run.is_underlined() || run.get_link().is_some();
        if !underline && !run.is_struck() {
            continue;
        }
        let colour = match run.get_ink() {
            Ink::Text => block.colours.0,
            Ink::Link => block.colours.1,
            Ink::Rgb(c) => c,
        };
        pieces(block, span.range.clone(), true, |s| {
            let line = &block.lines[s.line];
            let (floor, ceiling) = (f.dy(line.top), f.dy(line.top + line.height));
            let base = f.y.saturating_add((line.baseline * f.scale).round() as i32);
            let mut bar = |top: f32, size: f32, below: bool| {
                let thick = (size.round() as i32).max(1);
                let mut top = (top.round() as i32).saturating_add(base);
                if below {
                    top = top.max(base.saturating_add(1));
                }
                let top = top.min(ceiling - thick).max(floor);
                p.fill_dev(
                    f.dx(s.x0),
                    top,
                    f.dx(s.x1),
                    (top + thick).min(ceiling.max(top + 1)),
                    colour,
                    1.0,
                );
            };
            if underline {
                // The font's offsets are up from the baseline: an underline's is below zero.
                bar(-s.underline.0, s.underline.1, true);
            }
            if run.is_struck() {
                bar(-s.strike.0, s.strike.1, false);
            }
        });
    }
}

/// The caret pass: the caret's rectangle ([`RichBlock::caret_rect`]) as one device pixel wide
/// in `colors.caret`, when `on` (the caller's blink). Returns the rectangle in the painter's
/// logical px (the block's origin added), whether or not it was drawn, so a caller can scroll to
/// it or hand it to the input method. An origin that is not a number answers an empty rectangle
/// there.
pub fn draw_caret(
    p: &mut Painter<'_>,
    block: &RichBlock,
    x: f32,
    y: f32,
    caret: Caret,
    colors: &BlockColors,
    on: bool,
) -> Rect {
    let Some(f) = Frame::of(p, block, x, y) else {
        return Rect::new(x, y, 0.0, 0.0);
    };
    let r = block.caret_rect(caret);
    if on && r.h > 0.0 {
        let x0 = f.dx(r.x);
        let wide = ((r.w * f.scale).round() as i32).max(1);
        p.fill_dev(x0, f.dy(r.y), x0 + wide, f.dy(r.y + r.h), colors.caret, 1.0);
    }
    Rect::new(x + r.x, y + r.y, r.w, r.h)
}

/// A selection tint over each inline box the `selection` ranges cover completely, for the caller
/// to draw after its images (the tint [`draw_back`] laid under them is hidden by them).
pub fn draw_box_selection(
    p: &mut Painter<'_>,
    block: &RichBlock,
    x: f32,
    y: f32,
    colors: &BlockColors,
    selection: &[Range<usize>],
) {
    let Some(f) = Frame::of(p, block, x, y) else {
        return;
    };
    for b in block.boxes() {
        if selection
            .iter()
            .any(|r| r.start <= b.at && b.at + 3 <= r.end)
        {
            f.fill(p, b.rect, colors.selection, SELECTION_ALPHA);
        }
    }
}

/// The marks of the input method's preedit on a block made by
/// [`RichLayouts::compose`](super::RichLayouts::compose): a thin underline (a logical pixel,
/// at least one device pixel) under the whole preedit and, where the input method selects a
/// clause, a thick one (two logical pixels) under that, in `colors.preedit`, on the font's
/// underline position held inside the line box, and across every line a wrapped preedit
/// touches. Draws nothing for a block that is not composed or whose preedit is empty. Call it
/// after [`draw_text`] and before [`draw_caret`].
pub fn draw_composition(
    p: &mut Painter<'_>,
    block: &RichBlock,
    x: f32,
    y: f32,
    colors: &BlockColors,
) {
    let (Some(f), Some(c)) = (Frame::of(p, block, x, y), &block.composed) else {
        return;
    };
    let thin = (f.scale.round() as i32).max(1);
    let thick = ((2.0 * f.scale).round() as i32).max(thin + 1);
    let mut underline = |range: Range<usize>, size: i32| {
        pieces(block, range, false, |s| {
            let line = &block.lines[s.line];
            let (floor, ceiling) = (f.dy(line.top), f.dy(line.top + line.height));
            let base = f.y.saturating_add((line.baseline * f.scale).round() as i32);
            let top = ((-s.underline.0).round() as i32)
                .saturating_add(base)
                .max(base.saturating_add(1));
            let top = top.min(ceiling - size).max(floor);
            p.fill_dev(
                f.dx(s.x0),
                top,
                f.dx(s.x1),
                (top + size).min(ceiling.max(top + 1)),
                colors.preedit,
                1.0,
            );
        });
    };
    underline(c.preedit(), thin);
    if let Some(clause) = c.clause.clone() {
        underline(clause, thick);
    }
}

/// All three passes for a block with no inline images: [`draw_back`], [`draw_text`], the
/// preedit's underline ([`draw_composition`], nothing for a block that is not composed), then the
/// caret when one is given as `(caret, on)`. Returns the caret's rectangle as
/// [`draw_caret`] does.
pub fn draw(
    p: &mut Painter<'_>,
    block: &RichBlock,
    x: f32,
    y: f32,
    colors: &BlockColors,
    selection: &[Range<usize>],
    caret: Option<(Caret, bool)>,
) -> Option<Rect> {
    draw_back(p, block, x, y, colors, selection);
    draw_text(p, block, x, y);
    draw_composition(p, block, x, y, colors);
    caret.map(|(c, on)| draw_caret(p, block, x, y, c, colors, on))
}

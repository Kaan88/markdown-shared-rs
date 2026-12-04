//! Shaping one block: the caller's text, spans and boxes become a parley layout through the
//! window's own contexts, and the layout becomes the lines, cells and boxes of a [`RichBlock`].
//!
//! A box stands at a U+FFFC in the caller's text. Shaping replaces it with U+2060 (word joiner),
//! which is also three bytes and shapes to nothing, so every byte offset is the same in the
//! caller's text and in the shaped one and no offset map is needed, and puts parley's inline box
//! at it. The cell walk ([`Line::of_items`]) then makes the box one atomic cell over those three
//! bytes. Which invisible character stands in made no difference to where lines break in the
//! cases tried (U+200B, U+200C, U+2060, U+2063 and U+FEFF gave the same lines and the same
//! boxes): parley breaks around a box by the box, not by the character at its index. The
//! character must be default-ignorable, which the shaper hides at zero advance whatever the
//! font has, and so the same in the test fonts and a system's; `box_tests` checks that it takes no
//! width and that a box wider than the room left goes whole to the next line.

use super::geometry::{LineMetrics, PlacedBox, RichBlock};
use super::{Align, BlockStyle, BlockText, Ink, InlineBox, Span};
use crate::gfx::{Brush, Gfx, Rect, Rgb};
use crate::textfield::line::Line;
use parley::{
    Alignment, AlignmentOptions, FontStyle, FontWeight, InlineBoxKind, Layout, LineHeight,
    PositionedLayoutItem, StyleProperty, VerticalAlign,
};
use std::borrow::Cow;
use std::ops::Range;

/// What a box's U+FFFC is shaped as.
const PLACEHOLDER: char = '\u{2060}';
/// The object replacement character a box stands at in the caller's text.
const OBJECT: char = '\u{FFFC}';
/// Spans past this many are ignored: parley keeps a table of at most 65,535 styles, and each
/// span adds some.
const MAX_SPANS: usize = 4000;
/// The most colour-emoji ranges pushed for a block (see `mdshared_text::push_emoji_runs_up_to`).
const MAX_EMOJI: usize = 8000;

/// The spans of `text` that are usable: in range, on character boundaries, not empty and not
/// overlapping an earlier one.
pub(super) fn valid_spans(text: &str, spans: &[Span]) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let mut end = 0;
    for span in spans {
        let r = &span.range;
        let usable = r.start < r.end
            && r.end <= text.len()
            && r.start >= end
            && text.is_char_boundary(r.start)
            && text.is_char_boundary(r.end);
        if usable && out.len() < MAX_SPANS {
            end = r.end;
            out.push(span.clone());
        }
    }
    out
}

/// The boxes of `text` that are usable, sorted by position: each at a U+FFFC, with a positive
/// finite size (a baseline that is not finite is dropped), not at the same character as an
/// earlier one.
pub(super) fn valid_boxes(text: &str, boxes: &[InlineBox]) -> Vec<InlineBox> {
    let mut found: Vec<InlineBox> = boxes
        .iter()
        .filter(|b| {
            let sized = |v: f32| v.is_finite() && v > 0.0;
            sized(b.width)
                && sized(b.height)
                && text
                    .get(b.at..)
                    .is_some_and(|rest| rest.starts_with(OBJECT))
        })
        .cloned()
        .collect();
    found.sort_by_key(|b| b.at);
    found.dedup_by_key(|b| b.at);
    for b in &mut found {
        b.baseline = b.baseline.filter(|v| v.is_finite());
    }
    found
}

fn brush(colour: Rgb) -> Brush {
    [colour[0], colour[1], colour[2], 255]
}

pub(super) fn resolve(ink: Ink, style: &BlockStyle) -> Rgb {
    match ink {
        Ink::Text => style.text,
        Ink::Link => style.link,
        Ink::Rgb(colour) => colour,
    }
}

/// Everything one layout is made from.
struct Source<'a> {
    /// The text as shaped: the caller's with each box's U+FFFC replaced.
    text: &'a str,
    style: &'a BlockStyle,
    spans: &'a [Span],
    boxes: &'a [InlineBox],
    /// The wrap width in device px, `None` for no wrap.
    wrap: Option<f32>,
    scale: f32,
}

fn lay_out(gfx: &mut Gfx, src: &Source<'_>) -> Layout<Brush> {
    let (style, scale) = (src.style, src.scale);
    let sh = gfx.shaping();
    let mut b = sh.layouts.ranged_builder(sh.fonts, src.text, 1.0, true);
    b.push_default(StyleProperty::FontFamily(if style.mono {
        sh.mono.clone()
    } else {
        sh.ui.clone()
    }));
    b.push_default(StyleProperty::FontSize(style.size * scale));
    b.push_default(StyleProperty::FontWeight(FontWeight::new(style.weight)));
    b.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
        style.line_height,
    )));
    b.push_default(StyleProperty::Brush(brush(style.text)));
    for span in src.spans {
        let (r, run) = (span.range.clone(), &span.style);
        if let Some(w) = run.weight {
            b.push(StyleProperty::FontWeight(FontWeight::new(w)), r.clone());
        }
        if run.italic {
            b.push(StyleProperty::FontStyle(FontStyle::Italic), r.clone());
        }
        if let Some(s) = run.size {
            b.push(StyleProperty::FontSize(s * scale), r.clone());
        }
        if run.mono != style.mono && run.mono {
            b.push(StyleProperty::FontFamily(sh.mono.clone()), r.clone());
        }
        let colour = resolve(run.ink, style);
        if colour != style.text {
            b.push(StyleProperty::Brush(brush(colour)), r);
        }
    }
    if let Some((ui, mono)) = sh.system {
        let base = if style.mono { mono } else { ui };
        mdshared_text::push_emoji_runs_up_to(&mut b, src.text, base, MAX_EMOJI);
    }
    for (i, bx) in src.boxes.iter().enumerate() {
        b.push_inline_box(parley::InlineBox {
            id: i as u64,
            kind: InlineBoxKind::InFlow,
            index: bx.at,
            width: bx.width * scale,
            height: bx.height * scale,
            baseline: bx.baseline.map(|v| v * scale),
            vertical_align: VerticalAlign::BASELINE,
        });
    }
    let mut layout = b.build(src.text);
    layout.break_all_lines(src.wrap);
    layout.align(
        match style.align {
            Align::Center => Alignment::Center,
            Align::End => Alignment::End,
            Align::Justify => Alignment::Justify,
            Align::Start => Alignment::Start,
        },
        AlignmentOptions::default(),
    );
    layout
}

/// The height, baseline, ascent and descent (logical px) of one line of the block's default
/// style with no text: what an empty line is given.
fn reference(gfx: &mut Gfx, style: &BlockStyle, scale: f32) -> (f32, f32, f32, f32) {
    let src = Source {
        text: " ",
        style,
        spans: &[],
        boxes: &[],
        wrap: None,
        scale,
    };
    let layout = lay_out(gfx, &src);
    match layout.get(0) {
        Some(line) => {
            let m = line.metrics();
            (
                (m.block_max_coord - m.block_min_coord) / scale,
                (m.baseline - m.block_min_coord) / scale,
                (m.baseline - m.content_block_min_coord) / scale,
                (m.content_block_max_coord - m.baseline) / scale,
            )
        }
        None => {
            let h = style.size * style.line_height;
            (h, h * 0.8, style.size * 0.8, style.size * 0.2)
        }
    }
}

/// Where the line's text ends, using the last logical cluster when Parley forced a break.
fn content_end(line: &parley::Line<'_, Brush>, range: &Range<usize>) -> usize {
    if line.break_reason() != parley::BreakReason::Explicit || range.is_empty() {
        return range.end;
    }
    let last = range.end - 1;
    line.runs()
        .find(|run| run.text_range().contains(&last))
        .and_then(|run| run.clusters().last())
        .filter(|cluster| cluster.is_hard_line_break())
        .map_or(range.end, |cluster| {
            cluster.text_range().start.max(range.start)
        })
}

/// The horizontal position of a blank line created by the block.
fn blank_x(layout: &Layout<Brush>, width: f32, scale: f32, align: Align) -> f32 {
    let span = if width.is_finite() {
        width
    } else {
        layout.width() / scale
    };
    match (align, layout.is_rtl()) {
        (Align::Center, _) => span / 2.0,
        (Align::End, false) | (Align::Start | Align::Justify, true) => span,
        _ => 0.0,
    }
}

/// Shapes `text` at the wrap width `width` (logical px; infinity for none) and `scale`. The
/// caller has checked that both are usable.
pub(super) fn shape(gfx: &mut Gfx, width: f32, scale: f32, text: &BlockText<'_>) -> RichBlock {
    let style = &text.style;
    let spans = valid_spans(text.text, text.spans);
    let boxes = valid_boxes(text.text, text.boxes);
    let placeholders: Vec<Range<usize>> = boxes.iter().map(|b| b.at..b.at + 3).collect();
    let shaped: Cow<'_, str> = if boxes.is_empty() {
        Cow::Borrowed(text.text)
    } else {
        let mut s = String::with_capacity(text.text.len());
        let mut last = 0;
        for b in &boxes {
            s.push_str(&text.text[last..b.at]);
            s.push(PLACEHOLDER);
            last = b.at + OBJECT.len_utf8();
        }
        s.push_str(&text.text[last..]);
        Cow::Owned(s)
    };
    let src = Source {
        text: &shaped,
        style,
        spans: &spans,
        boxes: &boxes,
        wrap: width.is_finite().then_some(width * scale),
        scale,
    };
    let layout = lay_out(gfx, &src);

    let mut lines: Vec<LineMetrics> = Vec::new();
    let mut cells: Vec<Line> = Vec::new();
    let mut placed: Vec<PlacedBox> = Vec::new();
    let mut right = 0.0f32;
    // parley gives an empty text one line over a byte that is not there; it is made below instead.
    let counted = if text.text.is_empty() { 0 } else { usize::MAX };
    for line in layout.lines().take(counted) {
        let m = line.metrics();
        let mut range = line.text_range();
        // The bytes of the boxes on this line (parley's range holds only the text runs'): a line
        // of boxes alone has the range `usize::MAX..0`, and a box at the end of a line has its
        // placeholder in the next line's first run.
        let mut on_line: Option<Range<usize>> = None;
        let line_cells = Line::of_items(&line, scale, &placeholders, layout.is_rtl());
        let left = (m.offset + m.inline_min_coord) / scale;
        for item in line.items() {
            let PositionedLayoutItem::InlineBox(b) = item else {
                continue;
            };
            let Some(bx) = usize::try_from(b.id).ok().and_then(|k| boxes.get(k)) else {
                continue;
            };
            on_line = Some(match on_line.take() {
                Some(r) => r.start.min(bx.at)..r.end.max(bx.at + 3),
                None => bx.at..bx.at + 3,
            });
            placed.push(PlacedBox {
                id: bx.id,
                at: bx.at,
                rect: Rect::new(b.x / scale, b.y / scale, b.width / scale, b.height / scale),
            });
        }
        let before = lines.last().map_or(0, |l: &LineMetrics| l.range.end);
        if range.start > range.end {
            range = on_line.clone().unwrap_or(before..before);
        } else if let Some(r) = &on_line {
            range = range.start.min(r.start)..range.end.max(r.end);
        }
        // The lines tile the text: one that starts inside the box bytes the line before took
        // starts where that one ends.
        range.start = range.start.max(before.min(range.end));
        let content_end = content_end(&line, &range);
        right = right.max(line_cells.width);
        lines.push(LineMetrics {
            range,
            content_end,
            top: m.block_min_coord / scale,
            height: (m.block_max_coord - m.block_min_coord) / scale,
            baseline: m.baseline / scale,
            ascent: (m.baseline - m.content_block_min_coord) / scale,
            descent: (m.content_block_max_coord - m.baseline) / scale,
            left,
            width: (line_cells.width - left).max(0.0),
        });
        cells.push(line_cells);
    }
    placed.sort_by_key(|b| b.at);
    // parley rounds each line's height but not where it starts, so two lines can overlap by a
    // pixel; a line is as high as the distance to the next one, and the lines tile the block.
    for k in 1..lines.len() {
        lines[k - 1].height = (lines[k].top - lines[k - 1].top).max(0.0);
    }

    let (ref_height, ref_baseline, ref_ascent, ref_descent) = reference(gfx, style, scale);
    let needs_blank = lines
        .last()
        .is_none_or(|l| l.content_end < l.range.end && l.range.end == text.text.len());
    if needs_blank {
        let top = lines.last().map_or(0.0, |l| l.top + l.height);
        let x = blank_x(&layout, width, scale, style.align);
        lines.push(LineMetrics {
            range: text.text.len()..text.text.len(),
            content_end: text.text.len(),
            top,
            height: ref_height,
            baseline: top + ref_baseline,
            ascent: ref_ascent,
            descent: ref_descent,
            left: x,
            width: 0.0,
        });
        cells.push(Line::blank(x));
        right = right.max(x);
    }
    let height = lines.last().map_or(0.0, |l| l.top + l.height);
    RichBlock {
        layout,
        scale,
        len: text.text.len(),
        text: Box::from(text.text),
        lines,
        cells,
        spans,
        boxes: placed,
        height,
        width: right,
        reference: (ref_ascent, ref_descent),
        colours: style.colours(),
        composed: None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::support::{gfx, near, shaped};
    use super::*;

    #[test]
    fn a_synthesized_blank_line_uses_the_layout_direction_and_alignment_width() {
        let mut g = gfx();
        // Parley also supplies a trailing line for this input. Exercise the block's
        // own blank-line positioning directly, using the same layout as the block.
        let rtl = shaped(&mut g, "\u{5d0}\u{5d1}\n", 400.0);
        assert!(rtl.layout.is_rtl());
        assert!(near(blank_x(&rtl.layout, 400.0, 1.0, Align::Start), 400.0));
        assert!(near(
            blank_x(&rtl.layout, 400.0, 1.0, Align::Justify),
            400.0
        ));
        assert!(near(blank_x(&rtl.layout, 400.0, 1.0, Align::End), 0.0));

        let ltr = shaped(&mut g, "longer line\na\n", f32::INFINITY);
        let span = ltr.lines()[0].width;
        assert!(span > ltr.lines()[1].width);
        assert!(near(
            blank_x(&ltr.layout, f32::INFINITY, 1.0, Align::Center),
            span / 2.0
        ));
        assert!(near(
            blank_x(&ltr.layout, f32::INFINITY, 1.0, Align::End),
            span
        ));
    }
}

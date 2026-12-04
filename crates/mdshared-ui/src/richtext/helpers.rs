//! Three helpers for a caller that shapes its own parley layouts and draws them with
//! [`Painter::rich_text`]: the layout's lines as the text models read them ([`lines`]), the
//! underline and strike-through the glyph engine does not draw ([`draw_decorations`]), and where
//! the inline boxes went ([`inline_boxes`]).
//!
//! They add to [`richtext`](super) and change nothing there: [`Painter::rich_text`] draws the
//! same pixels as before, and a layout is decorated by a second call, so a caller that wants
//! no lines on its text does not pay for them.
//!
//! The decorations are placed as the toolkit places every other underline and strike
//! ([`Painter::underline_range`], [`Painter::strikethrough_range`], [`draw_preedit`]): one device
//! pixel thick, the underline two device pixels below the baseline and the strike three tenths
//! of the font size above it. That is the house placement and not the font's own offsets, so a
//! link in a transcript sits under its letters as a link in a settings page does. The styled
//! block of [`block`](super::block) draws its own decorations from the font's offsets and
//! thickness, from its own spans, and is not changed by this.

use super::Brush;
use crate::gfx::{Painter, Rect, layout_lines};
use parley::{Layout, PositionedLayoutItem};

/// The lines of `layout`, which was shaped from `text` at `scale` device px to a logical px:
/// each with its byte range, its top and height in logical px from the layout's top, and the x
/// of every character boundary (see [`gfx::Line`](crate::gfx::Line)). It is what
/// [`Painter::paragraph_lines_wrapped`] reports for a paragraph the painter shapes, here for a
/// layout the caller shapes, so a selection model can hit test it
/// ([`SelectableText`](crate::seltext::SelectableText) takes these lines).
///
/// A scale that is not a positive number, or a `text` that is not the text the layout was
/// shaped from, gives no lines for the part that does not fit rather than a panic: a line whose
/// range is not in `text`, or does not end on a char boundary, is left out.
pub fn lines(layout: &Layout<Brush>, text: &str, scale: f32) -> Vec<crate::gfx::Line> {
    if !scale.is_finite() || scale <= 0.0 {
        return Vec::new();
    }
    layout_lines(layout, text, scale)
}

/// Draws the underline and the strike-through of every run of `layout` whose style has them
/// (parley's `StyleProperty::Underline` and `Strikethrough`), each in the colour of its
/// decoration's brush, which is the run's own unless the caller set another. Nothing else is
/// drawn: the glyphs are [`Painter::rich_text`]'s, and a layout without decorations draws
/// nothing here.
///
/// The layout is placed as `rich_text` places it: `(x, y)` is its top left in logical px, moved
/// to whole device pixels at the painter's scale, and the painter's offset and clip apply. A line
/// is one device pixel thick and as long as the run's advance, on whole device pixels: the
/// underline on the row two below the baseline's, the strike on the row three tenths of the
/// run's font size (in device px) above it. A run raised or lowered by the brush's baseline byte
/// (superscript, subscript) takes its decorations with it. The brush's last byte is never read as
/// an alpha. A place that is not a number, or a painter whose scale is not a positive number,
/// draws nothing.
///
/// Call it straight after `rich_text` with the same layout and place.
pub fn draw_decorations(p: &mut Painter, layout: &Layout<Brush>, x: f32, y: f32) {
    let scale = p.scale;
    if !x.is_finite() || !y.is_finite() || !scale.is_finite() || scale <= 0.0 {
        return;
    }
    let (ox, oy) = p.origin();
    let (dx, dy) = (
        (x * scale).round() + ox as f32,
        (y * scale).round() + oy as f32,
    );
    for line in layout.lines() {
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };
            let style = run.style();
            if style.underline.is_none() && style.strikethrough.is_none() {
                continue;
            }
            let size = run.run().font_size();
            let shift = mdshared_text::text::baseline_shift(style.brush, size);
            let base = (run.baseline().round() + shift).max(-1.0e9);
            let (left, right) = (
                (dx + run.offset()).round() as i32,
                (dx + run.offset() + run.advance()).round() as i32,
            );
            if right <= left {
                continue;
            }
            let mut bar = |row: f32, brush: Brush| {
                let row = (dy + row) as i32;
                p.fill_dev(
                    left,
                    row,
                    right,
                    row + 1,
                    [brush[0], brush[1], brush[2]],
                    1.0,
                );
            };
            if let Some(d) = &style.underline {
                bar(base + 2.0, d.brush);
            }
            if let Some(d) = &style.strikethrough {
                bar(
                    (run.baseline().round() - 0.3 * size).round() + shift,
                    d.brush,
                );
            }
        }
    }
}

/// Where one inline box of a layout went, in logical px.
///
/// `#[non_exhaustive]`: a field may be added without breaking an application.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct BoxAt {
    /// The id the caller gave the box when it built the layout.
    pub id: u64,
    /// Where the box is, from the layout's top left corner.
    pub rect: Rect,
}

/// The inline boxes of `layout` that the layout placed, in reading order line by line, with
/// their rectangles in logical px from the layout's own top left corner: the numbers parley
/// gives are in the layout's device px, so they are divided by `scale`. A caller puts a button
/// or an image on the box, at the layout's place plus this rectangle, and draws it itself.
///
/// A box the caller made out of flow is listed with no size, as parley places it. A scale that
/// is not a positive number gives nothing.
pub fn inline_boxes(layout: &Layout<Brush>, scale: f32) -> Vec<BoxAt> {
    if !scale.is_finite() || scale <= 0.0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for line in layout.lines() {
        for item in line.items() {
            if let PositionedLayoutItem::InlineBox(b) = item {
                out.push(BoxAt {
                    id: b.id,
                    rect: Rect::new(b.x / scale, b.y / scale, b.width / scale, b.height / scale),
                });
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "helpers_tests.rs"]
mod tests;

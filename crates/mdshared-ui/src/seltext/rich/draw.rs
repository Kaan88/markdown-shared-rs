//! The drawing of a [`RichView`]: the selection, the caller's text with its underlines and
//! strikes, a hovered link's underline, focus rings, the controls made with
//! [`Piece::button`] and the scrollers' bars. It reads the view and the flow and changes nothing.

use super::{Flow, Piece, RichView, Scroller, Target};
use crate::controls::button;
use crate::focus::draw_ring;
use crate::gfx::{Painter, Rect};
use crate::richtext::parley::{Affinity, Cursor, Layout, PositionedLayoutItem, Selection};
use crate::scroll::draw_pair;
use crate::theme::Palette;
use crate::{gfx::Brush, richtext};
use std::ops::Range;

/// The radius of a link's focus ring, as [`link::draw_link`](crate::link::draw_link) has it.
const RING_RADIUS: f32 = 3.0;

/// How a [`RichView`] is drawn just now. The default shows the selection and no rings.
///
/// `#[non_exhaustive]`: built with [`Look::default`] and its methods.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Look {
    show_selection: bool,
    rings: bool,
}

impl Default for Look {
    fn default() -> Look {
        Look {
            show_selection: true,
            rings: false,
        }
    }
}

impl Look {
    /// Whether the selection is painted behind the text. On by default; off for a row that is
    /// not the one the keyboard is on, if the application dims the others'.
    pub fn show_selection(mut self, on: bool) -> Look {
        self.show_selection = on;
        self
    }

    /// Whether the focused target has a ring: the link's rectangles, or the control's. Off by
    /// default; pass [`Focus::ring_visible`](crate::focus::Focus::ring_visible), so the ring
    /// shows after a key and not after a click.
    pub fn rings(mut self, on: bool) -> Look {
        self.rings = on;
        self
    }
}

/// Draws the row `flow` as `view` has it.
///
/// For each text piece, in the order of the flow: the selection behind the text, in
/// `pal.selection` at the 0.35 alpha the text field uses (from parley's geometry of the selected
/// bytes, so it follows wrapping, and an empty line inside it shows a little); then the layout
/// with [`Painter::rich_text`]; then its underlines and strike-throughs
/// ([`richtext::draw_decorations`]); then a one-device-pixel underline at the same row under each
/// fragment of the hovered link, over the runs whose style has no underline of their own. A piece
/// in a scroller is clipped to the scroller's window, and one scrolled wholly out of it is not
/// drawn. After all the text: a focus ring for each fragment of the focused target (only with
/// [`Look::rings`]); the controls made with [`Piece::button`], through [`button::draw`], hovered,
/// pressed (while armed and still under the pointer), focused (with rings) or disabled as the
/// view says; and the bar of each scroller that overflows, thin at rest and wide while the pointer
/// is on it or holds it.
///
/// There is no tint while a link is pressed: its colour is in the layout the caller shaped. The
/// painter's scale is the one the layouts were shaped for. A flow whose scale is not a positive
/// number draws nothing.
pub fn draw(p: &mut Painter, pal: &Palette, flow: &Flow, view: &RichView, look: Look) {
    if !flow.usable() {
        return;
    }
    let geo = view.geo(flow);
    let parts = if look.show_selection {
        view.parts(flow)
    } else {
        Vec::new()
    };
    // The text.
    for (i, piece) in flow.pieces.iter().enumerate() {
        let (Some((layout, _)), Some(placed)) = (piece.text_of(), geo.placed(i)) else {
            continue;
        };
        if piece.scroller.is_some() && placed.visible.is_none() {
            continue;
        }
        let saved = clip_to_window(p, flow, piece);
        let (x, y) = placed.origin;
        if let Some((_, range)) = parts.iter().find(|(k, _)| *k == i) {
            selection(p, pal, layout, placed.origin, range);
        }
        p.rich_text(layout, x, y);
        richtext::draw_decorations(p, layout, x, y);
        if let Some(Target::Link { piece: key, id }) = view.hovered
            && key == piece.key
            && let Some(span) = piece.valid_spans().into_iter().find(|s| s.id == id)
        {
            hover_underline(p, piece, &span.range, placed.origin);
        }
        if let Some(saved) = saved {
            p.restore(saved);
        }
    }
    // The ring of the focused target.
    if look.rings
        && let Some(target) = view.focused
    {
        draw_focus(p, pal, flow, view, target);
    }
    // The controls the view paints.
    for (i, piece) in flow.pieces.iter().enumerate() {
        let (Some((label, kind)), Some(placed)) = (piece.button, geo.placed(i)) else {
            continue;
        };
        if piece.scroller.is_some() && placed.visible.is_none() {
            continue;
        }
        let saved = clip_to_window(p, flow, piece);
        let target = Target::Control { piece: piece.key };
        let hovered = view.hovered == Some(target);
        let at = Rect::new(placed.origin.0, placed.origin.1, piece.rect.w, piece.rect.h);
        let state = button::Look {
            hovered,
            pressed: hovered && view.arm == Some(target),
            focused: look.rings && view.focused == Some(target),
            disabled: !piece.enabled,
            ..button::Look::default()
        };
        button::draw(p, pal, at, label, kind, state);
        if let Some(saved) = saved {
            p.restore(saved);
        }
    }
    // The bars.
    for sc in flow.scrollers {
        let bars = sc.bars(geo.offset(sc));
        let active = if view.bar_owner == Some(sc.id) {
            view.bar.active()
        } else {
            (false, false)
        };
        draw_pair(p, pal, bars, active);
    }
}

/// Clips the painter to the window of the scroller `piece` is in, if it is in one, and returns
/// the clip to give back.
fn clip_to_window(p: &mut Painter, flow: &Flow, piece: &Piece) -> Option<(i32, i32, i32, i32)> {
    let sc: &Scroller = flow.scroller(piece.scroller?)?;
    Some(p.clip(sc.view()))
}

/// The ring of the focused `target`: one for each visible fragment of a link, and one for a
/// control that the caller paints (a button the view paints draws its own).
fn draw_focus(p: &mut Painter, pal: &Palette, flow: &Flow, view: &RichView, target: Target) {
    let geo = view.geo(flow);
    let Some(i) = flow.index_of(target.piece()) else {
        return;
    };
    let piece = &flow.pieces[i];
    let rects = match target {
        Target::Link { id, .. } => piece
            .valid_spans()
            .into_iter()
            .find(|s| s.id == id)
            .map(|s| geo.link_rects(i, &s.range))
            .unwrap_or_default(),
        Target::Control { .. } if piece.button.is_some() || !piece.enabled => Vec::new(),
        Target::Control { .. } => geo
            .placed(i)
            .and_then(|placed| placed.visible)
            .into_iter()
            .collect(),
    };
    for r in rects {
        draw_ring(p, pal, r, RING_RADIUS);
    }
}

/// The highlight of `range` of `layout`, drawn with the layout's top left at `origin`: the
/// rectangles parley gives for the bytes, placed in device px as the glyphs are. A box with no
/// width (an empty line) is given a little, so that a selected blank line shows.
fn selection(
    p: &mut Painter,
    pal: &Palette,
    layout: &Layout<Brush>,
    origin: (f32, f32),
    range: &Range<usize>,
) {
    let scale = p.scale;
    let (ox, oy) = p.origin();
    let (dx, dy) = (
        (origin.0 * scale).round() + ox as f32,
        (origin.1 * scale).round() + oy as f32,
    );
    let from = Cursor::from_byte_index(layout, range.start, Affinity::Downstream);
    let to = Cursor::from_byte_index(layout, range.end, Affinity::Upstream);
    let (mut boxes, mut empty) = (Vec::new(), true);
    Selection::new(from, to).geometry_with(layout, |b, _| {
        empty = false;
        boxes.push((b.x0 as f32, b.y0 as f32, b.x1 as f32, b.y1 as f32));
    });
    if empty && range.is_empty() {
        return;
    }
    for (x0, y0, x1, y1) in boxes {
        let (left, top, bottom) = (
            (dx + x0).round() as i32,
            (dy + y0).round() as i32,
            (dy + y1).round() as i32,
        );
        let mut right = (dx + x1).round() as i32;
        if right <= left {
            right = left + ((y1 - y0) * 0.3).round().max(2.0) as i32;
        }
        p.fill_dev(left, top, right, bottom, pal.selection, 0.35);
    }
}

/// A one-device-pixel underline under each fragment of the link `range` of `piece`, drawn only
/// under the glyph runs whose style has no underline, at the row the decorations use
/// (`baseline.round() + 2`) and in the run's own colour.
fn hover_underline(p: &mut Painter, piece: &Piece, range: &Range<usize>, origin: (f32, f32)) {
    let Some((layout, _)) = piece.text_of() else {
        return;
    };
    let scale = p.scale;
    let (ox, oy) = p.origin();
    let (dx, dy) = (
        (origin.0 * scale).round() + ox as f32,
        (origin.1 * scale).round() + oy as f32,
    );
    let fragments: Vec<(f32, f32, f32, f32)> = piece
        .fragments(range, scale)
        .iter()
        .map(|f| {
            (
                f.x * scale,
                f.y * scale,
                f.right() * scale,
                f.bottom() * scale,
            )
        })
        .collect();
    for line in layout.lines() {
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };
            let style = run.style();
            if style.underline.is_some() {
                continue;
            }
            let baseline = run.baseline();
            let Some(&(x0, _, x1, _)) = fragments
                .iter()
                .find(|&&(_, y0, _, y1)| baseline > y0 && baseline <= y1)
            else {
                continue;
            };
            let shift = mdshared_text::text::baseline_shift(style.brush, run.run().font_size());
            let left = (dx + run.offset().max(x0)).round() as i32;
            let right = (dx + (run.offset() + run.advance()).min(x1)).round() as i32;
            let row = (dy + baseline.round() + 2.0 + shift) as i32;
            let b = style.brush;
            if right > left {
                p.fill_dev(left, row, right, row + 1, [b[0], b[1], b[2]], 1.0);
            }
        }
    }
}

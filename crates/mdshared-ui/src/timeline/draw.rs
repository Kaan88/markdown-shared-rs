//! Paints a timeline and, on request, reports what it drew. The caller owns the content in
//! each marker and chip and any tooltip shown for a shortened title.

use super::{
    COLUMN_RADIUS, DATE_SIZE, HALO, Hit, LINE, Layout, Look, MARKER_RADIUS, Parts, RING, RING_GAP,
    SIDE, TITLE_SIZE, Timeline,
};
use crate::controls::{button, icon_button};
use crate::focus::{draw_ring, rounded_rect};
use crate::gfx::{Face, Painter, Rect, Rgb};
use crate::glyph;
use crate::theme::Palette;
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};

/// The drawing options for [`draw_timeline_with`]. Start with a [`Look`], and use
/// [`Look::selected_fill`] to give the selected column a colour of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawLook {
    look: Look,
    selected_fill: Option<Rgb>,
}

impl From<Look> for DrawLook {
    fn from(look: Look) -> Self {
        Self {
            look,
            selected_fill: None,
        }
    }
}

impl Look {
    /// Gives the selected column a fill for [`draw_timeline_with`]. `None` uses the palette's
    /// usual selection fill. The fill also shows between the selected marker and its ring.
    /// Under high contrast the column is drawn with its outline.
    pub fn selected_fill(self, fill: Option<Rgb>) -> DrawLook {
        DrawLook {
            look: self,
            selected_fill: fill,
        }
    }
}

/// What [`draw_timeline_with`] visited, for a caller that draws the tiles and chips afterwards.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Drawn {
    /// The strip's clip in logical coordinates relative to the painter's origin at draw time,
    /// with room for the focus ring above and below. Pass it to [`Painter::clip`] with that same
    /// origin and outer clip.
    pub clip: Rect,
    /// The visible column indices and their drawn parts in drawing order. Empty when the strip
    /// has no visible columns. [`Parts::title_cut`] reports which titles were elided.
    pub parts: Vec<(usize, Parts)>,
}

/// Draws the timeline: its two buttons, then, inside the strip, the fills of the selected,
/// hovered and pressed columns, the line through the markers, the halo of each marker (in
/// `card`, the colour of what the strip lies on, which cuts the line round the marker), the
/// ring of the selected point, the focus ring, and each column's date and title. For every
/// visible column it then calls `draw_point` with the column's index and [`Parts`], to draw the
/// tile in `parts.marker` and the chip in `parts.chip`; the painter is clipped to the strip.
/// Nothing is changed in `tl`.
///
/// Under high contrast ([`Look::high_contrast`], or `pal` being [`HIGH_CONTRAST_LIGHT`] or
/// [`HIGH_CONTRAST_DARK`]) the selected column has no fill: it is a 2 px accent outline round
/// the column. With no points only the two disabled buttons are drawn.
pub fn draw_timeline<K>(
    p: &mut Painter,
    pal: &Palette,
    tl: &Timeline<K>,
    layout: &Layout,
    card: Rgb,
    look: Look,
    mut draw_point: impl FnMut(&mut Painter, usize, &Parts),
) {
    draw_strip(
        p,
        pal,
        tl,
        layout,
        card,
        look.into(),
        |p, i, mut parts, _| {
            parts.title_cut = false;
            draw_point(p, i, &parts);
        },
    );
}

/// Draws the timeline with an optional fill for the selected column. Each visible column's
/// callback receives the painter with the strip clip applied, the index, the painted parts,
/// and that same logical clip rectangle. The parts report whether the title was elided at
/// this painter's scale.
///
/// Returns the strip clip and the same columns in drawing order. The painter's outer clip is
/// restored, so callers that draw their tiles and chips afterwards can reapply [`Drawn::clip`].
/// With no visible columns the callback is skipped and [`Drawn::parts`] is empty.
pub fn draw_timeline_with<K>(
    p: &mut Painter,
    pal: &Palette,
    tl: &Timeline<K>,
    layout: &Layout,
    card: Rgb,
    look: impl Into<DrawLook>,
    mut draw_point: impl FnMut(&mut Painter, usize, &Parts, Rect),
) -> Drawn {
    let mut parts = Vec::new();
    let clip = draw_strip(
        p,
        pal,
        tl,
        layout,
        card,
        look.into(),
        |p, i, column, clip| {
            draw_point(p, i, &column, clip);
            parts.push((i, column));
        },
    );
    Drawn { clip, parts }
}

fn draw_strip<K>(
    p: &mut Painter,
    pal: &Palette,
    tl: &Timeline<K>,
    layout: &Layout,
    card: Rgb,
    look: DrawLook,
    mut draw_point: impl FnMut(&mut Painter, usize, Parts, Rect),
) -> Rect {
    let contrast =
        look.look.high_contrast || *pal == HIGH_CONTRAST_LIGHT || *pal == HIGH_CONTRAST_DARK;
    let selected_fill = look.selected_fill.unwrap_or(pal.on);
    for (r, icon, hit, can) in [
        (
            layout.earlier,
            glyph::BACK,
            Hit::Earlier,
            layout.can_earlier,
        ),
        (layout.later, glyph::FORWARD, Hit::Later, layout.can_later),
    ] {
        let hovered = tl.hover == hit;
        icon_button::draw(
            p,
            pal,
            r,
            icon,
            button::Look {
                hovered,
                pressed: hovered && tl.pressed == hit,
                disabled: !can,
                ..button::Look::default()
            },
        );
    }
    // A little taller than the strip, so a focus ring is not cut at the top and the bottom.
    let strip_clip = Rect::new(
        layout.strip.x,
        layout.strip.y - 4.0,
        layout.strip.w,
        layout.strip.h + 8.0,
    );
    let visible = layout.visible();
    if visible.is_empty() || layout.strip.w <= 0.0 {
        return strip_clip;
    }
    let clip = p.clip(strip_clip);
    let selected = tl.selected.filter(|&i| i < layout.count);
    let panning = tl.panning();
    // The fills, under the line.
    for i in visible.clone() {
        let column = layout.parts(i).column;
        if selected == Some(i) {
            if contrast {
                p.stroke_path(
                    &rounded_rect(column.inset(1.0), COLUMN_RADIUS - 1.0),
                    2.0,
                    pal.accent,
                    1.0,
                );
            } else {
                p.rbox(column, COLUMN_RADIUS, selected_fill);
            }
        } else if !panning && tl.hover == Hit::Point(i) {
            let c = if tl.pressed == Hit::Point(i) {
                pal.press
            } else {
                pal.hover
            };
            p.rbox(column, COLUMN_RADIUS, c);
        }
    }
    // The line: one rectangle from the first marker's centre to the last one's, so no seam
    // shows where two columns meet at a fraction of a pixel.
    if layout.count >= 2 {
        let first = layout.parts(0).marker;
        let last = layout.parts(layout.count - 1).marker;
        let x0 = first.cx().max(layout.strip.x);
        let x1 = last.cx().min(layout.strip.right());
        if x1 > x0 {
            p.fill(
                Rect::new(x0, first.cy() - LINE / 2.0, x1 - x0, LINE),
                pal.line,
            );
        }
    }
    // The halos, and the ring of the selected point.
    for i in visible.clone() {
        let marker = layout.parts(i).marker;
        p.rbox(marker.inset(-HALO), MARKER_RADIUS + HALO, card);
        if selected == Some(i) {
            let ring = RING_GAP + RING;
            p.rbox(marker.inset(-ring), MARKER_RADIUS + ring, pal.accent);
            p.rbox(
                marker.inset(-RING_GAP),
                MARKER_RADIUS + RING_GAP,
                if contrast { card } else { selected_fill },
            );
        }
    }
    if look.look.focused {
        let at = selected
            .filter(|i| visible.contains(i))
            .unwrap_or(visible.start);
        draw_ring(p, pal, layout.parts(at).column, COLUMN_RADIUS);
    }
    for i in visible {
        let mut parts = layout.parts(i);
        if let Some(point) = tl.points.get(i) {
            let max = (parts.column.w - 2.0 * SIDE).max(0.0);
            let w = p.measure(Face::Ui, DATE_SIZE, &point.date).min(max);
            p.text(
                Face::Ui,
                DATE_SIZE,
                parts.date.cx() - w / 2.0,
                parts.date.cy(),
                &point.date,
                pal.muted,
                max,
            );
            let max = parts.title.w;
            let w = p.measure(Face::Semibold, TITLE_SIZE, &point.title).min(max);
            (_, parts.title_cut) = p.text_with_cut(
                Face::Semibold,
                TITLE_SIZE,
                parts.title.cx() - w / 2.0,
                parts.title.cy(),
                &point.title,
                pal.text,
                max,
            );
        }
        draw_point(p, i, parts, strip_clip);
    }
    p.restore(clip);
    strip_clip
}

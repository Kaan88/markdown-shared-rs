//! Drawing one tile of a treemap: [`draw_tile`], its [`TileLook`] and [`tile_fill`]. It changes
//! nothing but the pixels of the tile and records no hit; the caller draws every tile, then the
//! focus ring of the tile that has the keyboard.

use super::{Tile, ink_on};
use crate::gfx::{Face, Hatch, Painter, Rect, Rgb, mix};
use crate::theme::Palette;
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT, hatch_ink, selected};

const WHITE: Rgb = [255, 255, 255];
const BLACK: Rgb = [0, 0, 0];

/// The mockup's text: 12 px on 16 px lines, inset 7 px from the top and 9 px from the sides.
const TEXT: f32 = 12.0;
const LINE: f32 = 16.0;
const PAD_Y: f32 = 7.0;
const PAD_X: f32 = 9.0;
/// How thick the selection ring is, in logical px.
const RING: f32 = 2.0;
/// The padding round a line of text on its plate under high contrast, in logical px.
const PLATE_PAD: f32 = 2.0;
/// The mockup's darkening of the hatched band (`#0002`) and the stripes' alpha (`#fff4`).
const BAND_TINT: f32 = 0.13;
const STRIPE_ALPHA: f32 = 0.27;
/// The 1 px line along the top of the band (`#fff8`).
const LINE_ALPHA: f32 = 0.53;

/// The fill of a tile for a program or folder of `colour`: the colour mixed 78% with the
/// palette's `pane` (the card the treemap sits on), as the mockup's `color-mix` does, so that
/// the many colours sit quietly on either theme.
pub fn tile_fill(pal: &Palette, colour: Rgb) -> Rgb {
    mix(pal.pane, colour, 0.78)
}

/// How one tile is drawn. Build it with [`TileLook::new`] and the builder methods; the type is
/// non-exhaustive and its fields are private, so that more can be added. It borrows the label
/// and value it was given.
#[derive(Clone, Copy, PartialEq, Debug)]
#[non_exhaustive]
pub struct TileLook<'a> {
    fill: Rgb,
    hatch: f32,
    label: &'a str,
    value: &'a str,
    hover: bool,
    selected: bool,
    high_contrast: bool,
    radius: f32,
    min_share: f32,
    band_line_inside: bool,
    inspected: bool,
    distinct_high_contrast: bool,
}

impl<'a> TileLook<'a> {
    /// A plain tile of `fill` (see [`tile_fill`]) with no hatch, no label, no ring and
    /// corners rounded by 5 px.
    pub const fn new(fill: Rgb) -> TileLook<'a> {
        TileLook {
            fill,
            hatch: 0.0,
            label: "",
            value: "",
            hover: false,
            selected: false,
            high_contrast: false,
            radius: 5.0,
            min_share: 0.0,
            band_line_inside: false,
            inspected: false,
            distinct_high_contrast: false,
        }
    }

    /// The share of the tile, from its bottom, that is hatched: 0 to 1; more is 1, NaN or
    /// less is 0. The band's height is snapped to whole device pixels.
    pub const fn hatch(mut self, share: f32) -> TileLook<'a> {
        self.hatch = share;
        self
    }

    /// The tile's name, written at its top left in semibold and shortened with an ellipsis to
    /// the tile's width. It is left out when no more than the ellipsis would show, when a line
    /// does not fit the tile's height or when the tile is under [`min_label_share`](Self::min_label_share).
    pub const fn label(mut self, label: &'a str) -> TileLook<'a> {
        self.label = label;
        self
    }

    /// A second line under the name, such as a size. It is written whole or not at all, never
    /// shortened, and only when the name was written.
    pub const fn value(mut self, value: &'a str) -> TileLook<'a> {
        self.value = value;
        self
    }

    /// Whether the pointer is over the tile: a one-pixel ring in the ink colour.
    pub const fn hover(mut self, hover: bool) -> TileLook<'a> {
        self.hover = hover;
        self
    }

    /// Whether the tile is the selected one: a ring of 2 logical px in the ink colour (the
    /// palette's Highlight under high contrast). Over hover, when both are set.
    pub const fn selected(mut self, selected: bool) -> TileLook<'a> {
        self.selected = selected;
        self
    }

    /// Draw for the system's high-contrast mode (from
    /// [`platform::system_high_contrast`](crate::platform::system_high_contrast) or the
    /// host's `Cx::high_contrast`); the toolkit's two high-contrast palettes count as high
    /// contrast by themselves. The caller's fill is then ignored: the tile is the palette's
    /// `page` with a one-pixel `text` outline and `text`-coloured stripes and ink.
    pub const fn high_contrast(mut self, on: bool) -> TileLook<'a> {
        self.high_contrast = on;
        self
    }

    /// Makes hover and inspected rings distinct under high contrast. Hover uses an inner line,
    /// and the inspected ring sits inside the selected ring. Outside high contrast an inspected
    /// ring with less than 3:1 contrast against the fill uses the tile's legible ink instead.
    /// The option is off by default, preserving the original drawing.
    pub const fn distinct_high_contrast(mut self, on: bool) -> TileLook<'a> {
        self.distinct_high_contrast = on;
        self
    }

    /// The radius of the corners in logical px. NaN counts as 0.
    pub const fn radius(mut self, radius: f32) -> TileLook<'a> {
        self.radius = radius;
        self
    }

    /// A tile whose width or height is under this share of the area's ([`Tile::share_w`] and
    /// `share_h`, 0.09 for the mockup) shows no label, however much room it has. This is
    /// beside the fit test on the real font, not instead of it. NaN or less is 0, which is no
    /// such rule.
    pub const fn min_label_share(mut self, share: f32) -> TileLook<'a> {
        self.min_share = share;
        self
    }

    /// Whether the one-pixel line along the top of the hatched band is drawn only where the band
    /// starts below the tile's top (default off: the line is always drawn, as it was before this
    /// method existed). A band that fills the whole tile (`hatch(1.0)`) then has no line, so the
    /// line marks where the estimate starts and never stands in for the tile's own edge; a band
    /// that starts lower than half a device pixel under the top keeps its line exactly as before.
    /// It applies under high contrast too, where the `text` outline already marks the edge.
    pub const fn band_line_inside_only(mut self, on: bool) -> TileLook<'a> {
        self.band_line_inside = on;
        self
    }

    /// Whether the tile is the one being inspected, as the mockup's `outline: 2px` shows it: a
    /// ring of 2 logical px in the palette's `accent` over the tile's whole box, following its
    /// corner radius (default off). Under high contrast that is the colour of the selected ring
    /// ([`tokens::selected`](crate::tokens::selected)), so the colour is the same in every
    /// palette. It is drawn after the hover and selected rings, at the same place and as thick
    /// as the selected ring, so it covers them and in effect replaces both. The ring lies inside
    /// the tile's rectangle (the box the caller gives, which is the leaf's whole box including
    /// its card edge) and the label, being inset from the edge, is not touched by it. The
    /// [`distinct_high_contrast`](Self::distinct_high_contrast) option changes that placement
    /// in high contrast and supplies a contrast fallback outside high contrast.
    pub const fn inspected(mut self, on: bool) -> TileLook<'a> {
        self.inspected = on;
        self
    }
}

/// The colours the tile's text may stand on: the fill, and when a band is hatched the fill
/// under the band's tint and under the tint and the lightest of the stripes. Under high
/// contrast the tile is the page colour alone.
fn grounds(fill: Rgb, hatched: bool) -> Vec<Rgb> {
    let mut v = vec![fill];
    if hatched {
        let tinted = mix(fill, BLACK, BAND_TINT);
        v.push(tinted);
        v.push(mix(tinted, WHITE, STRIPE_ALPHA));
    }
    v
}

/// The ink for a tile: [`ink_on`] over every ground, and when no single colour reaches 4.5:1
/// over all three (white on the stripes of a mid-tone fill, black on its tint), over the solid
/// grounds alone, the fill and its tint. The stripes cover about a fifth of the band and are
/// then the part that reads least well.
fn ink_for(pal: &Palette, fill: Rgb, hatched: bool) -> Rgb {
    let g = grounds(fill, hatched);
    let ink = ink_on(pal, &g);
    if g.iter().all(|c| crate::cover::contrast(ink, *c) >= 4.5) {
        ink
    } else {
        ink_on(pal, &g[..g.len().min(2)])
    }
}

/// Draws `tile` as `look` says, over whatever is there. Returns whether the label was drawn,
/// so that a caller whose tiles sometimes show none can offer a tooltip.
///
/// In order: the fill (rounded); the hatched band along the bottom (the fill darkened by 13%,
/// white stripes at 27% from [`Painter::hatch`], and a one-pixel line along its top at 53%),
/// clipped to the tile's rounded shape (the line only where the band starts below the tile's top,
/// when [`TileLook::band_line_inside_only`] is on); the hover or selection ring, then the accent
/// ring of [`TileLook::inspected`] over them; the label and, under it,
/// the value. The ink comes from [`ink_on`] over the fill and, where there is a band, the
/// band's two grounds; under high contrast it is the palette's `text`. Nothing is drawn for a
/// tile with no room or with a rectangle that is not finite.
///
/// The label is written with the tile's top-left padding (7 px down, 9 px in) in 12 px
/// semibold on a 16 px line. It needs a tile 30 px high and wider than its padding; the value
/// needs 46 px of height and must fit the width whole. The tile is clipped while the text is
/// drawn.
pub fn draw_tile(p: &mut Painter, pal: &Palette, tile: &Tile, look: &TileLook) -> bool {
    let r = tile.rect;
    if ![r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) || r.w <= 0.0 || r.h <= 0.0 {
        return false;
    }
    let hc = look.high_contrast || *pal == HIGH_CONTRAST_LIGHT || *pal == HIGH_CONTRAST_DARK;
    let radius = if look.radius.is_nan() {
        0.0
    } else {
        look.radius
    };
    let share = if look.hatch.is_nan() {
        0.0
    } else {
        look.hatch.clamp(0.0, 1.0)
    };
    let px = p.px();
    // The band is whole device pixels tall and sits on the tile's bottom.
    let band = ((r.h * share / px).round() * px).min(r.h);

    if hc {
        p.rbox(r, radius, pal.page);
    } else {
        p.rbox(r, radius, look.fill);
    }
    if band > 0.0 {
        let top = r.bottom() - band;
        let old = p.clip(Rect::new(r.x, top, r.w, band));
        if !hc {
            p.rbox_a(r, radius, BLACK, BAND_TINT);
        }
        p.hatch(
            r,
            radius,
            hatch_ink(pal, hc, Hatch::new(WHITE).alpha(STRIPE_ALPHA)),
        );
        p.restore(old);
        // Opt in: no line where the band is the whole tile, as its top is then the tile's edge.
        if !look.band_line_inside || top > r.y + px / 2.0 {
            let old = p.clip(Rect::new(r.x, top, r.w, px));
            if hc {
                p.rbox(r, radius, pal.text);
            } else {
                p.rbox_a(r, radius, WHITE, LINE_ALPHA);
            }
            p.restore(old);
        }
    }
    if hc {
        p.outline(r, radius, pal.text);
    }

    let ink = if hc {
        pal.text
    } else {
        ink_for(pal, look.fill, band > 0.0)
    };
    let ring_of = |p: &mut Painter, colour: Rgb, inset: f32| {
        let layers = (RING / px).round().max(1.0) as u32;
        for k in 0..layers {
            let d = inset + k as f32 * px;
            p.outline(r.inset(d), (radius - d).max(0.0), colour);
        }
    };
    if look.selected {
        ring_of(p, if hc { selected(pal, true).0 } else { ink }, 0.0);
    } else if look.hover {
        let d = if hc && look.distinct_high_contrast {
            RING
        } else {
            0.0
        };
        p.outline(r.inset(d), (radius - d).max(0.0), ink);
    }
    if look.inspected {
        let colour = if look.distinct_high_contrast
            && !hc
            && crate::cover::contrast(pal.accent, look.fill) < 3.0
        {
            ink
        } else {
            pal.accent
        };
        let d = if hc && look.distinct_high_contrast {
            RING + px
        } else {
            0.0
        };
        ring_of(p, colour, d);
    }

    let plate = (hc && band > 0.0).then(|| (pal.page, r.bottom() - band));
    draw_text(p, tile, look, ink, plate)
}

/// The plate behind a line of text of `width` that starts at `x` and is centred on `cy`: the
/// font's line height tall and 2 px of padding round it. Where the painter rounds the text's
/// place it can move a pixel, which the padding covers.
fn plate_rect(p: &mut Painter, face: Face, x: f32, cy: f32, width: f32) -> Rect {
    let (h, _) = p.text_metrics(face, TEXT);
    Rect::new(
        x - PLATE_PAD,
        cy - h / 2.0 - PLATE_PAD,
        width + 2.0 * PLATE_PAD,
        h + 2.0 * PLATE_PAD,
    )
}

/// The label and the value; whether the label was drawn.
fn draw_text(
    p: &mut Painter,
    tile: &Tile,
    look: &TileLook,
    ink: Rgb,
    plate: Option<(Rgb, f32)>,
) -> bool {
    let r = tile.rect;
    let min = if look.min_share.is_nan() {
        0.0
    } else {
        look.min_share
    };
    let avail = r.w - 2.0 * PAD_X;
    if look.label.is_empty()
        || avail <= 0.0
        || r.h < 2.0 * PAD_Y + LINE
        || tile.share_w < min
        || tile.share_h < min
    {
        return false;
    }
    let shown = p.elide(Face::Semibold, TEXT, look.label, avail);
    // An ellipsis alone says nothing.
    if shown.is_empty() || shown == "…" {
        return false;
    }
    let old = p.clip(r);
    let (x, y) = (r.x + PAD_X, r.y + PAD_Y + LINE / 2.0);
    // Under high contrast a line that reaches into the hatched band stands on a plate of the page
    // colour, so that the stripes do not run through the letters.
    let plated = |p: &mut Painter, face: Face, cy: f32, text: &str| {
        if let Some((ground, band_top)) = plate {
            let w = p.measure(face, TEXT, text).min(avail);
            let rect = plate_rect(p, face, x, cy, w);
            if rect.bottom() > band_top {
                p.fill(rect, ground);
            }
        }
    };
    plated(p, Face::Semibold, y, &shown);
    p.text(Face::Semibold, TEXT, x, y, &shown, ink, avail);
    if !look.value.is_empty()
        && r.h >= 2.0 * PAD_Y + 2.0 * LINE
        && p.measure(Face::Ui, TEXT, look.value) <= avail
    {
        plated(p, Face::Ui, y + LINE, look.value);
        p.text(Face::Ui, TEXT, x, y + LINE, look.value, ink, avail);
    }
    p.restore(old);
    true
}

#[cfg(test)]
pub(super) fn plate_rect_for_tests(p: &mut Painter, face: Face, x: f32, cy: f32, w: f32) -> Rect {
    plate_rect(p, face, x, cy, w)
}

#[cfg(test)]
pub(super) fn ink_for_tests(pal: &Palette, fill: Rgb, hatched: bool) -> Rgb {
    ink_for(pal, fill, hatched)
}

#[cfg(test)]
pub(super) fn grounds_for_tests(fill: Rgb, hatched: bool) -> Vec<Rgb> {
    grounds(fill, hatched)
}

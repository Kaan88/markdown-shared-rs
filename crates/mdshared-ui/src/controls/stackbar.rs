//! A stacked bar: one bar split into segments whose lengths are in proportion to their weights,
//! and the legend that names them. Purge's use is a drive or a scan split by category (safe,
//! likely, weak, protected), but nothing here knows that.
//!
//! The caller owns the numbers and the words. It builds a list of [`Part`]s each frame (a
//! weight, a colour, a label and a value already formatted), asks [`bar_rects`] where they go,
//! calls [`draw`] and, below it, [`legend`] and [`draw_legend`]. The bar's accessible name is
//! [`describe`]; with the `a11y` feature, [`crate::a11y::image`] is its node.
//!
//! How the bar looks:
//!
//! - The bar is a track, a pill of the palette's quiet track colour, with the parts laid over
//!   it left to right, [`GAP`] apart. The gaps show the track. Only the outer ends of the bar
//!   are round; where two parts meet their edges are square.
//! - A part is never narrower than [`MIN_PART`], so a part that is a tiny fraction of the whole
//!   is still seen. The room it takes is taken from the other parts, in proportion to what they
//!   are given, so the parts still end exactly at the bar's end. With more live parts than fit
//!   at [`MIN_PART`] each (a 40 DIP bar holds eight), the last parts run past the end and are cut
//!   off by it.
//! - Edges are on device pixels, so at any scale the parts and their gaps tile the bar with
//!   no pixel lost or counted twice.
//! - A [hatched](Part::hatched) part draws stripes in its colour over the track instead of
//!   a solid fill, so a band that stands for "weak evidence" or "estimate" reads differently
//!   from a solid one without relying on colour.
//! - Under high contrast each part is drawn with a one device px edge in the text colour, and
//!   a hatched part's stripes are the text colour, so the parts are told apart by their edges
//!   and the track is the page's own colour. A bar with bare track left over (see
//!   [`StackLook::whole`]) also gets a one device px text-colour outline round the whole bar, so
//!   the remainder has a visible extent.
//! - The legend is a wrapping row of items: a marker (a dot, open for a hatched part), the
//!   label in the quiet text colour, and the value in the text colour, semibold.
//!
//! Deliberately not here: formatting of the values, which the caller does; sorting or merging
//! of small parts; a hover or a click on a part (the caller keeps [`bar_rects`] and tests its
//! own pointer); animation of the weights; vertical bars; and a change to
//! [`crate::slider::draw_progress`], which keeps its own track.
//!
//! The sheet: `cargo test --release -p mdshared-ui stackbar_sheet -- --ignored` writes
//! PNGs to the folder named by the environment variable `STACKBAR_SPECIMEN_DIR`, or to
//! `target/specimen/` when it is not set.

use crate::controls::{button, sane};
use crate::gfx::{Face, Hatch, Painter, Rect, Rgb, mix};
use crate::layout::{Flex, Item};
use crate::theme::Palette;
use crate::tokens::hatch_ink;

/// The space between two parts, in logical px: the track shows through it.
pub const GAP: f32 = 2.0;
/// The least width of a live part, in logical px.
pub const MIN_PART: f32 = 3.0;
/// The width and height of the legend's marker dot.
pub const MARKER: f32 = 8.0;
/// The space between the marker and the label.
pub const MARKER_GAP: f32 = 6.0;
/// The space between the label and the value.
pub const LABEL_GAP: f32 = 4.0;
/// The legend's text size.
pub const LEGEND_TEXT: f32 = 12.0;
/// The height of one line of the legend.
pub const LEGEND_LINE: f32 = 16.0;
/// The space between two legend items on a line.
pub const LEGEND_GAP_X: f32 = 16.0;
/// The space between two lines of the legend.
pub const LEGEND_GAP_Y: f32 = 4.0;

/// The pitch and stroke of a hatched part's stripes, in logical px across the stripes.
/// Logical px a legend text may be wider than its item before it is shortened.
const SNAP_SLACK: f32 = 1.0;

const HATCH_PITCH: f32 = 5.0;
const HATCH_STROKE: f32 = 2.0;

/// One part of a stacked bar. Build it with [`Part::new`]; the struct is `#[non_exhaustive]`, so
/// a field added later breaks nobody.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Part<'a> {
    /// The part's share, in any unit (bytes, items). Only the proportions matter. A weight that
    /// is not finite or is zero or less makes the part not live: it has no rectangle in the bar,
    /// but it keeps its place in the legend.
    pub weight: f32,
    /// The part's colour: the solid fill, or the colour of the stripes when the part is [hatched](Part::hatched).
    pub fill: Rgb,
    /// Draw stripes over the track instead of a solid fill.
    pub hatch: bool,
    /// The legend's label, for example "Safe".
    pub label: &'a str,
    /// The legend's value, formatted by the caller, for example "12.4 GB". May be empty.
    pub value: &'a str,
}

impl<'a> Part<'a> {
    /// A solid part.
    pub const fn new(weight: f32, fill: Rgb, label: &'a str, value: &'a str) -> Part<'a> {
        Part {
            weight,
            fill,
            hatch: false,
            label,
            value,
        }
    }

    /// The same part drawn as stripes over the track.
    pub const fn hatched(mut self) -> Part<'a> {
        self.hatch = true;
        self
    }

    fn live(&self) -> bool {
        self.weight.is_finite() && self.weight > 0.0
    }
}

/// How [`draw_with`] draws a bar. Build it as `StackLook::default()` and call the methods; the
/// struct is `#[non_exhaustive]`.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct StackLook {
    /// Use the system's high-contrast colours: an edge on every part, stripes in the text colour
    /// and the page's own colour for the track. The toolkit's two high-contrast palettes count
    /// without it.
    pub high_contrast: bool,
    /// The track's colour. `None` is the quiet track [`crate::slider::draw_progress`] uses. Under
    /// high contrast the track is the page's colour whatever this says.
    pub track: Option<Rgb>,
    /// What the whole bar stands for, in the same unit as the weights. When the parts add up to
    /// less, they take only that share of the bar's length and the rest is bare track (a drive's
    /// free space). `None`, a value that is not finite or at or below zero, or one at or below the
    /// parts' sum makes the parts fill the bar.
    pub whole: Option<f32>,
    height: Option<f32>,
}

impl StackLook {
    /// The same look with the high-contrast form on or off.
    pub const fn high_contrast(mut self, on: bool) -> StackLook {
        self.high_contrast = on;
        self
    }

    /// The same look with this track colour.
    pub const fn track(mut self, track: Rgb) -> StackLook {
        self.track = Some(track);
        self
    }

    /// The same look with the bar standing for `whole`; see [`whole`](Self::whole).
    pub const fn whole(mut self, whole: f32) -> StackLook {
        self.whole = Some(whole);
        self
    }

    /// The same look with the bar drawn up to `height` logical pixels high, starting at the
    /// supplied rectangle's top edge and limited by its height. Use 4.0 for a compact bar.
    /// A nonpositive or nonfinite height restores the default of using the rectangle's height.
    /// An invalid rectangle gives no drawing or part rectangles.
    pub const fn height(mut self, height: f32) -> StackLook {
        self.height = if height.is_finite() && height > 0.0 {
            Some(height)
        } else {
            None
        };
        self
    }

    fn bar_rect(&self, r: Rect) -> Rect {
        if let Some(height) = self.height
            && sane(r)
        {
            return Rect::new(r.x, r.y, r.w, height.min(r.h));
        }
        r
    }
}

/// Where each part goes in the bar `r` at `scale`: one entry for each part, in order, `None` for
/// a part that is not live (see [`Part::weight`]). The rectangles are on device pixels, each at
/// least [`MIN_PART`] wide, [`GAP`] apart, the first starting at `r.x` and the last ending at
/// `r.right()`. A rectangle that is not sane gives `None` for every part. Pure arithmetic: no
/// painter is needed, so a caller can use it to test where the pointer is.
pub fn bar_rects(r: Rect, parts: &[Part], scale: f32) -> Vec<Option<Rect>> {
    bar_rects_with(r, parts, scale, None)
}

/// Where each part of [`draw_with`] goes at `scale`, using the same height and whole overrides
/// as the drawing. Like [`bar_rects`], this can be used for hit testing without a painter.
pub fn bar_rects_with_look(
    r: Rect,
    parts: &[Part],
    scale: f32,
    look: &StackLook,
) -> Vec<Option<Rect>> {
    bar_rects_with(look.bar_rect(r), parts, scale, look.whole)
}

/// [`bar_rects`] for a bar that stands for `whole` (see [`StackLook::whole`]): the parts take
/// the share `sum / whole` of the length, and the last ends before `r.right()` when that is
/// less than 1.
pub fn bar_rects_with(
    r: Rect,
    parts: &[Part],
    scale: f32,
    whole: Option<f32>,
) -> Vec<Option<Rect>> {
    let mut out = vec![None; parts.len()];
    if !sane(r) {
        return out;
    }
    let live: Vec<usize> = (0..parts.len()).filter(|&i| parts[i].live()).collect();
    if live.is_empty() {
        return out;
    }
    // Weights as parts of the largest, so that no size of number overflows the layout's cleaning.
    let top = live
        .iter()
        .map(|&i| f64::from(parts[i].weight))
        .fold(0.0, f64::max);
    let sum: f64 = live.iter().map(|&i| f64::from(parts[i].weight)).sum();
    let share = match whole {
        Some(w) if w.is_finite() && w > 0.0 && f64::from(w) > sum => sum / f64::from(w),
        _ => 1.0,
    };
    let step = if scale.is_finite() && scale > 0.0 {
        1.0 / scale
    } else {
        1.0
    };
    // The bar's own edges are the grid's, so the snapped end is the bar's end.
    let area = Rect::new(r.x, r.y, (f64::from(r.w) * share) as f32, r.h);
    let items: Vec<Item> = live
        .iter()
        .map(|&i| Item::flex((f64::from(parts[i].weight) / top) as f32).min(MIN_PART))
        .collect();
    let rects = Flex::row().gap(GAP).snap(step).layout(area, &items);
    for (k, &i) in live.iter().enumerate() {
        let c = rects[k];
        // Parts that do not fit at their least widths are cut off by the bar's end.
        let right = c.right().min(r.right());
        let x = c.x.min(r.right());
        out[i] = Some(Rect::new(x, c.y, (right - x).max(0.0), c.h));
    }
    out
}

/// Draws the bar: see the module's text. `high_contrast` is the system's high-contrast flag (the
/// toolkit's two high-contrast palettes count without it). A rectangle that is not sane draws
/// nothing. No live part draws the track alone (and its outline under high contrast).
pub fn draw(p: &mut Painter, pal: &Palette, r: Rect, parts: &[Part], high_contrast: bool) {
    draw_with(
        p,
        pal,
        r,
        parts,
        &StackLook::default().high_contrast(high_contrast),
    );
}

/// [`draw`] with a [`StackLook`]: another height or track colour, or a bar that stands for
/// more than its parts add up to.
pub fn draw_with(p: &mut Painter, pal: &Palette, r: Rect, parts: &[Part], look: &StackLook) {
    let r = look.bar_rect(r);
    if !sane(r) {
        return;
    }
    let hc = button::high_contrast(pal, look.high_contrast);
    let radius = r.h / 2.0;
    let track = if hc {
        pal.page
    } else {
        look.track.unwrap_or_else(|| mix(pal.line, pal.text, 0.18))
    };
    p.rbox(r, radius, track);
    let rects = bar_rects_with(r, parts, p.scale, look.whole);
    let mut any = false;
    for (part, rect) in parts.iter().zip(&rects) {
        let Some(rect) = *rect else { continue };
        any = true;
        let old = p.clip(rect);
        ends(p, pal, r, rect, radius, part, hc);
        p.restore(old);
    }
    // Bare track has no colour of its own under high contrast, so a bar with a remainder (or no
    // part at all) is enclosed by an edge in the text colour.
    let sum: f64 = parts
        .iter()
        .filter(|part| part.live())
        .map(|part| f64::from(part.weight))
        .sum();
    let remainder = matches!(look.whole, Some(w) if w.is_finite() && f64::from(w) > sum);
    if hc && (!any || remainder) {
        p.outline(r, radius, pal.text);
    }
}

/// One part, drawn as the bar's own pill cut to the part's rectangle (the caller has set the
/// clip), so the outer ends are round and the inner edges square, with nothing to extend.
fn ends(p: &mut Painter, pal: &Palette, bar: Rect, rect: Rect, radius: f32, part: &Part, hc: bool) {
    if part.hatch {
        let h = hatch_ink(
            pal,
            hc,
            Hatch::new(part.fill)
                .pitch(HATCH_PITCH)
                .stroke(HATCH_STROKE),
        );
        p.hatch(bar, radius, h);
    } else {
        p.rbox(bar, radius, part.fill);
    }
    if hc {
        p.outline(bar, radius, pal.text);
        let (x0, _, x1, _) = p.dev_rect(rect);
        let (bx0, by0, bx1, by1) = p.dev_rect(bar);
        if x0 > bx0 {
            p.fill_dev(x0, by0, x0 + 1, by1, pal.text, 1.0);
        }
        if x1 < bx1 {
            p.fill_dev(x1 - 1, by0, x1, by1, pal.text, 1.0);
        }
    }
}

/// Where the pieces of a legend are: what [`legend`] measured and [`draw_legend`] draws from.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Legend {
    /// The caption's rectangle, when there is one.
    pub caption: Option<Rect>,
    /// One rectangle for each part, in order, parts that are not live included.
    pub items: Vec<Rect>,
    /// How high the legend is, all its lines and the gaps between them, in logical px.
    pub height: f32,
}

fn value_width(p: &mut Painter, part: &Part) -> f32 {
    p.measure(Face::Semibold, LEGEND_TEXT, part.value)
}

/// Lays out the legend in `area` (only its x, y and width matter; the height is returned): an
/// optional caption, then one item for each part, wrapping onto further lines. An item wider than
/// a line has a line of its own, and its label is shortened when drawn. A caption that is `None`
/// or empty leaves no caption. An area whose x, y or width is not finite, or whose width is not above zero, gives empty
/// rectangles and height 0.
pub fn legend(p: &mut Painter, area: Rect, caption: Option<&str>, parts: &[Part]) -> Legend {
    let caption = caption.filter(|c| !c.is_empty());
    if !(area.w > 0.0 && [area.x, area.y, area.w].iter().all(|v| v.is_finite())) {
        return Legend {
            caption: caption.map(|_| Rect::default()),
            items: vec![Rect::default(); parts.len()],
            height: 0.0,
        };
    }
    let mut items = Vec::with_capacity(parts.len() + 1);
    if let Some(c) = caption {
        let w = p.measure(Face::Ui, LEGEND_TEXT, c);
        items.push(Item::fixed(w).shrink(1.0).cross(LEGEND_LINE));
    }
    for part in parts {
        let value_w = value_width(p, part);
        let mut natural = MARKER + MARKER_GAP + p.measure(Face::Ui, LEGEND_TEXT, part.label);
        if !part.value.is_empty() {
            natural += LABEL_GAP + value_w;
        }
        items.push(
            Item::fixed(natural)
                .shrink(1.0)
                // Never wider than the area: a value that alone overflows it is clipped in
                // its own line rather than pushing the item past the area's right edge.
                .min((MARKER + MARKER_GAP + value_w).min(area.w))
                .cross(LEGEND_LINE),
        );
    }
    let flex = Flex::row()
        .wrap(true)
        .gap(LEGEND_GAP_X)
        .line_gap(LEGEND_GAP_Y)
        .snap(1.0 / clean_scale(p.scale));
    let mut rects = flex.layout(area, &items);
    let height = flex.cross_extent(area.w, &items);
    let caption_rect = caption.map(|_| rects.remove(0));
    Legend {
        caption: caption_rect,
        items: rects,
        height,
    }
}

fn clean_scale(s: f32) -> f32 {
    if s.is_finite() && s > 0.0 { s } else { 1.0 }
}

/// Draws a legend that [`legend`] laid out, from the same `caption` and `parts`. A rectangle
/// with no width is skipped. Under high contrast every marker is the text colour, a solid dot for
/// a solid part and an open one for a hatched part.
pub fn draw_legend(
    p: &mut Painter,
    pal: &Palette,
    legend: &Legend,
    caption: Option<&str>,
    parts: &[Part],
    high_contrast: bool,
) {
    let hc = button::high_contrast(pal, high_contrast);
    if let (Some(c), Some(rect)) = (caption.filter(|c| !c.is_empty()), legend.caption)
        && rect.w > 0.0
    {
        p.text(
            Face::Ui,
            LEGEND_TEXT,
            rect.x,
            rect.cy(),
            c,
            pal.muted,
            rect.w + SNAP_SLACK,
        );
    }
    for (part, item) in parts.iter().zip(&legend.items) {
        if !sane(*item) {
            continue;
        }
        let ink = if hc { pal.text } else { part.fill };
        let marker = Rect::new(item.x, item.cy() - MARKER / 2.0, MARKER, MARKER);
        if part.hatch {
            p.outline(marker, MARKER / 2.0, ink);
        } else {
            p.rbox(marker, MARKER / 2.0, ink);
        }
        let value_w = value_width(p, part);
        let gap = if part.value.is_empty() {
            0.0
        } else {
            LABEL_GAP
        };
        let x = item.x + MARKER + MARKER_GAP;
        // The layout snapped the item to device pixels, which can shave a text its last pixel.
        let room = (item.w - MARKER - MARKER_GAP - value_w - gap + SNAP_SLACK).max(0.0);
        let label = p.elide(Face::Ui, LEGEND_TEXT, part.label, room);
        let drawn = p.text(Face::Ui, LEGEND_TEXT, x, item.cy(), &label, pal.muted, room);
        let value_x = x + drawn + if drawn > 0.0 { gap } else { 0.0 };
        // A value wider than the area is cut at the item's right edge, never past it.
        let value_room = (value_w + 2.0).min((item.right() - value_x + SNAP_SLACK).max(0.0));
        p.text(
            Face::Semibold,
            LEGEND_TEXT,
            value_x,
            item.cy(),
            part.value,
            pal.text,
            value_room,
        );
    }
}

/// The bar's accessible name: "Caption: Label value, Label value", every part in order, those
/// that are not live included, the values exactly as given. A part with no label and no value is
/// left out; an empty or missing caption leaves out the caption and its colon.
pub fn describe(caption: Option<&str>, parts: &[Part]) -> String {
    let list: Vec<String> = parts
        .iter()
        .filter_map(
            |part| match (part.label.is_empty(), part.value.is_empty()) {
                (true, true) => None,
                (false, true) => Some(part.label.to_string()),
                (true, false) => Some(part.value.to_string()),
                (false, false) => Some(format!("{} {}", part.label, part.value)),
            },
        )
        .collect();
    let list = list.join(", ");
    match caption.filter(|c| !c.is_empty()) {
        Some(c) if list.is_empty() => c.to_string(),
        Some(c) => format!("{c}: {list}"),
        None => list,
    }
}

#[cfg(test)]
#[path = "stackbar_tests.rs"]
mod tests;

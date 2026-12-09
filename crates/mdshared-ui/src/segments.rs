//! A segmented switch: two or three labelled options in one rounded frame, one of them chosen
//! (or none, for a question not answered yet), and a selector bar of any number of options, like
//! a tab strip. Geometry and drawing only; the caller records the hits and handles the pointer,
//! the keyboard and the value.
//!
//! The switch keeps to a few options: it is read left to right and every option must stay
//! readable, so a longer list belongs in a menu or a dropdown. The selector bar is the same look
//! without that limit, for a place a Windows tab strip or a radio group would be: [`bar_width`],
//! [`selector_rects`], [`selector_at`], [`selector_key`], [`draw_selector`] and
//! [`draw_selector_animated`]. Both kinds lay their options out with [`segment_rects`], so the
//! options tile the rectangle in the same way.
//!
//! An option of a selector bar may carry a count ("Apps 27"): [`Segment`] and the `_with` forms
//! of the bar's functions ([`bar_width_with`], [`selector_rects_with`], [`draw_selector_with`],
//! [`draw_selector_animated_with`]). The `&str` forms are those forms over options without one.
//!
//! [`draw_segments_underline`] gives a tab strip a sliding underline (with
//! [`draw_segments_underline_animated`]), count pills and a keyboard focus ring. Its tabs are
//! spaced apart and use [`underline_rects`] for their hit rectangles.
//!
//! Deliberately not here: the chosen value itself, the pointer and key events, and the
//! accessibility nodes. The caller keeps the selection, handles the keys, and gives the
//! accessibility layer one rectangle per option.

use crate::anim::{Animator, AsId, Id, fluent};
use crate::cover::contrast;
use crate::gfx::{Face, Painter, Rect, Rgb, mix};
use crate::keys::KeyName;
use crate::theme::Palette;
use std::borrow::Cow;

#[path = "segments_underline.rs"]
mod underline;
pub use underline::{
    UNDERLINE_H, UnderlineState, draw_segments_underline, draw_segments_underline_animated,
    underline_rects, underline_width,
};

/// The height a switch wants, and what each side of a label keeps inside its own segment.
pub const SEGMENT_H: f32 = 28.0;
pub const SEGMENT_PAD: f32 = 14.0;
/// The size of a segment's label.
const SEGMENT_TEXT: f32 = 13.0;

/// The width a switch of these labels wants: every label plus [`SEGMENT_PAD`] on each side. A
/// caller that makes its rectangle this wide gets segments that tile it exactly; a narrower one
/// squeezes the last segments, which is the caller's choice and not this module's.
pub fn switch_width(p: &mut Painter, labels: &[&str]) -> f32 {
    bar_width(p, labels)
}

/// The width a selector bar of these labels wants: every label plus [`SEGMENT_PAD`] on each side,
/// the same measurement [`switch_width`] makes. A bar laid out at this width gives each option its
/// label's room exactly; a wider one gives the last option the rest.
pub fn bar_width(p: &mut Painter, labels: &[&str]) -> f32 {
    bar_width_with(p, &plain(labels))
}

/// The gap between an option's label and its count.
const COUNT_GAP: f32 = 6.0;
/// How much of the label's ink the count keeps: 80 %, the rest mixed toward the backdrop.
const COUNT_FADE: f32 = 0.2;
/// The contrast a count's ink keeps against its backdrop where 80 % would fall below it (WCAG AA
/// for body text).
const COUNT_CONTRAST: f32 = 4.5;

/// One option of a selector bar: a label and, optionally, a count shown after it ("Apps 27").
///
/// The label is the option's name; the count is not part of it. An application gives the label
/// to the accessibility layer as the tab's name and [`Segment::count_text`] as its description
/// (see `a11y::tab`), so a reader says "Apps" and then "27" and not one string.
///
/// The count is never capped: 100 000 shows as "100,000". In the filled selector the option
/// reserves the width of the widest digit for each digit of the count, so the bar's width
/// changes with the number of digits. The underline look measures the pill's own text.
/// Build an option with [`Segment::new`] or `Segment::from(label)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment<'a> {
    label: &'a str,
    count: Option<u64>,
    pill: Option<&'a str>,
    icon: Option<&'a str>,
    disabled: bool,
}

impl<'a> Segment<'a> {
    /// An option with this label and no count.
    pub fn new(label: &'a str) -> Self {
        Segment {
            label,
            count: None,
            pill: None,
            icon: None,
            disabled: false,
        }
    }

    /// The same option showing `n` after its label.
    pub fn with_count(self, n: u64) -> Self {
        Segment {
            count: Some(n),
            ..self
        }
    }

    /// The label.
    pub fn label(&self) -> &'a str {
        self.label
    }

    /// The count, if there is one.
    pub fn count(&self) -> Option<u64> {
        self.count
    }

    /// The count as it is drawn ([`mdshared_app::fmt::count`]: "27", "1,284"), for the
    /// application to give as the tab's description. `None` without a count.
    pub fn count_text(&self) -> Option<String> {
        self.count.map(mdshared_app::fmt::count)
    }

    /// Shows this short text in an underline tab's pill. Empty text clears the override,
    /// so a supplied number is shown again. The filled selector still uses [`Self::count`].
    pub fn with_pill(mut self, text: &'a str) -> Self {
        self.pill = Some(text).filter(|s| !s.is_empty());
        self
    }

    /// The underline tab's pill text, including the full formatted number when a number was
    /// supplied with [`Self::with_count`]. An application can give this to its tab's reader as
    /// the description. `None` means the tab has no pill.
    pub fn pill_text(&self) -> Option<Cow<'a, str>> {
        self.pill
            .map(Cow::Borrowed)
            .or_else(|| self.count_text().map(Cow::Owned))
    }

    /// Draws a leading icon in the underline look. Give it a glyph from [`crate::glyph`].
    /// An empty glyph clears the icon.
    pub fn with_icon(mut self, glyph: &'a str) -> Self {
        self.icon = Some(glyph).filter(|s| !s.is_empty());
        self
    }

    /// Gives an underline tab the disabled look. It keeps its rectangle so the caller can
    /// report it to accessibility; use [`Self::is_disabled`] when routing pointer and keys.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Whether this tab is disabled in the underline look.
    pub fn is_disabled(&self) -> bool {
        self.disabled
    }
}

impl<'a> From<&'a str> for Segment<'a> {
    fn from(label: &'a str) -> Self {
        Segment::new(label)
    }
}

/// Labels as options without counts: how the `&str` functions reach the `_with` ones.
fn plain<'a>(labels: &[&'a str]) -> Vec<Segment<'a>> {
    labels.iter().map(|l| Segment::from(*l)).collect()
}

/// The width an option's count takes: its text with every digit as wide as the widest digit of
/// the interface face. The figures are not tabular; this keeps the width a function of the
/// digit count.
fn count_slot(p: &mut Painter, text: &str) -> f32 {
    let widest = ('0'..='9')
        .map(|d| (d, p.measure(Face::Ui, SEGMENT_TEXT, &d.to_string())))
        .fold(('0', f32::MIN), |a, b| if b.1 > a.1 { b } else { a })
        .0;
    let slot: String = text
        .chars()
        .map(|c| if c.is_ascii_digit() { widest } else { c })
        .collect();
    p.measure(Face::Ui, SEGMENT_TEXT, &slot)
}

/// The width of each option: the label in the semibold face plus [`SEGMENT_PAD`] on each side,
/// and with a count the gap and the count's slot. The one place the width is computed.
fn widths(p: &mut Painter, segs: &[Segment]) -> Vec<f32> {
    segs.iter()
        .map(|s| {
            let mut w = p.measure(Face::Semibold, SEGMENT_TEXT, s.label) + 2.0 * SEGMENT_PAD;
            if let Some(text) = s.count_text() {
                w += COUNT_GAP + count_slot(p, &text);
            }
            w
        })
        .collect()
}

/// The ink of a count: the label's `ink` 80 % strong over `ground`, moved back toward the
/// label's ink by the least that reaches 4.5:1 where 80 % would not. A label that does not reach
/// 4.5:1 itself gives its own ink.
fn count_ink(ink: Rgb, ground: Rgb) -> Rgb {
    let faded = mix(ink, ground, COUNT_FADE);
    if contrast(ink, ground) < COUNT_CONTRAST {
        return ink;
    }
    if contrast(faded, ground) >= COUNT_CONTRAST {
        return faded;
    }
    // The contrast falls as the mix grows: the largest mix that still reaches it, by halving.
    let (mut lo, mut hi) = (0.0f32, COUNT_FADE);
    for _ in 0..16 {
        let mid = (lo + hi) / 2.0;
        if contrast(mix(ink, ground, mid), ground) >= COUNT_CONTRAST {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    mix(ink, ground, lo)
}

/// One option's text in `seg`. Without a count it is exactly `text_center` of the label. With
/// one, the label and count are centred as a pair; when they do not fit, the label is elided
/// first and the count kept; when even an ellipsis does not fit before the count, the count
/// goes and the label is centred alone.
fn draw_one(p: &mut Painter, face: Face, seg: Rect, s: &Segment, ink: Rgb, count: Rgb) {
    let Some(text) = s.count_text() else {
        p.text_center(face, SEGMENT_TEXT, seg, s.label, ink);
        return;
    };
    let slot = count_slot(p, &text);
    let lw = p.measure(face, SEGMENT_TEXT, s.label);
    let (x0, label_room) = if lw + COUNT_GAP + slot <= seg.w {
        (seg.x + (seg.w - (lw + COUNT_GAP + slot)) / 2.0, lw)
    } else {
        let room = seg.w - COUNT_GAP - slot;
        if room.is_nan() || room < p.measure(face, SEGMENT_TEXT, "\u{2026}") {
            p.text_center(face, SEGMENT_TEXT, seg, s.label, ink);
            return;
        }
        (seg.x, room)
    };
    let cy = seg.cy();
    let drawn = p.text(face, SEGMENT_TEXT, x0, cy, s.label, ink, label_room);
    let x = if label_room == lw {
        x0 + lw
    } else {
        x0 + drawn
    };
    p.text(
        Face::Ui,
        SEGMENT_TEXT,
        x + COUNT_GAP,
        cy,
        &text,
        count,
        slot,
    );
}

/// [`bar_width`] for options that may carry a count: each option's label plus [`SEGMENT_PAD`] on
/// each side, and for an option with a count also a gap of 6 px and room for the count (see
/// [`Segment`]). With no counts it is exactly [`bar_width`].
pub fn bar_width_with(p: &mut Painter, segments: &[Segment]) -> f32 {
    widths(p, segments).iter().sum()
}

/// [`selector_rects`] for options that may carry a count: [`segment_rects`] over the options'
/// own widths, counts included. With no counts it is exactly [`selector_rects`].
pub fn selector_rects_with(p: &mut Painter, r: Rect, segments: &[Segment]) -> Vec<Rect> {
    let widths = widths(p, segments);
    segment_rects(r, &widths)
}

/// [`draw_selector`] for options that may carry a count. The count follows the label after a
/// gap of 6 px, in the regular face, in 80 % of the label's ink (mixed toward what is behind it,
/// and moved back toward the label's ink where that would fall under 4.5:1 contrast), written as
/// [`mdshared_app::fmt::count`] does and never capped. Label and count are centred as a pair;
/// when the option is too narrow the label is elided first and the count kept, and when not
/// even an ellipsis and the count fit, the count goes. Returns the options' rectangles, as
/// [`selector_rects_with`] gives them. With no counts it draws exactly [`draw_selector`].
pub fn draw_selector_with(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    segments: &[Segment],
    selected: Option<usize>,
    hovered: Option<usize>,
) -> Vec<Rect> {
    draw_bar(p, pal, r, segments, selected, hovered)
}

/// [`draw_selector_animated`] for options that may carry a count: the count's ink follows the
/// label's through the slide and the hover fade. At rest it draws exactly
/// [`draw_selector_with`], and so on every frame under reduced motion.
#[allow(clippy::too_many_arguments)] // the arguments of `draw_selector_with`, the animator and a name
pub fn draw_selector_animated_with(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    r: Rect,
    segments: &[Segment],
    selected: Option<usize>,
    hovered: Option<usize>,
) -> Vec<Rect> {
    draw_bar_animated(p, pal, anim, Id::new(id), r, segments, selected, hovered)
}

/// The rectangle of each segment of a switch that fills
/// `r`, from `widths`, left to right. Each
/// segment is as wide as its width and the last one takes whatever is left, so the rectangles
/// tile `r` with no gap and no overlap; a width past the right edge leaves the segments after it
/// empty. It lays out and measures nothing, so it can be asked again without a painter.
pub fn segment_rects(r: Rect, widths: &[f32]) -> Vec<Rect> {
    let mut out = Vec::with_capacity(widths.len());
    let mut x = r.x;
    for (k, w) in widths.iter().enumerate() {
        let right = if k + 1 == widths.len() {
            r.right()
        } else {
            (x + w).min(r.right())
        };
        out.push(Rect::new(x, r.y, (right - x).max(0.0), r.h));
        x = right;
    }
    out
}

/// Which segment a point falls in, or `None` outside the switch. The rectangles tile the switch,
/// so a point inside is in exactly one.
pub fn segment_at(rects: &[Rect], x: f32, y: f32) -> Option<usize> {
    rects.iter().position(|s| s.contains(x, y))
}

/// The rectangle of each option of a selector bar that fills `r`, left to right, measured from
/// `labels`. It is [`segment_rects`] over the labels' own widths, so the options tile `r` with no
/// gap and no overlap and the last one takes whatever is left. A rectangle narrower than
/// [`bar_width`] squeezes the options from the right: each keeps its label's width until the
/// space runs out, and the options after that get nothing, with their labels elided in the
/// smaller ones that remain. That is how a switch behaves too, and it is the caller's choice of
/// rectangle, not this module's.
///
/// No labels give no rectangles. This is the list an accessibility layer reports a tab item for.
pub fn selector_rects(p: &mut Painter, r: Rect, labels: &[&str]) -> Vec<Rect> {
    selector_rects_with(p, r, &plain(labels))
}

/// Which option of a selector bar a point falls in, or `None` outside it. The options tile the
/// bar, so a point on the edge between two is in the later one, as [`segment_at`] has it. A point
/// that is not a number is in none.
pub fn selector_at(rects: &[Rect], x: f32, y: f32) -> Option<usize> {
    segment_at(rects, x, y)
}

/// What a key does to the selection of a selector bar of `count` options: the new selected option,
/// or `None` when the key is not one of the four or would move past an end. Left and Right move by
/// one, Home and End go to the first and the last. It does not wrap, as a Windows tab strip does
/// not: Left on the first and Right on the last change nothing.
///
/// With nothing selected (`selected` is `None`) any of the four picks an option: Left, Right and
/// Home the first, End the last. A selection past the end, from a caller's damaged state, is
/// repaired by any of the four: Right and End give the last, Left the one before it (the last when
/// there is only one), Home the first. No options, or any other key, give `None`. It reads no
/// clock, no painter and no state of its own.
pub fn selector_key(selected: Option<usize>, count: usize, key: &KeyName) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let last = count - 1;
    match key {
        KeyName::Left => match selected {
            Some(0) => None,
            Some(k) if k > last => Some(last.saturating_sub(1)),
            Some(k) => Some(k - 1),
            None => Some(0),
        },
        KeyName::Right => match selected {
            Some(k) if k < last => Some(k + 1),
            Some(k) if k > last => Some(last),
            Some(_) => None,
            None => Some(0),
        },
        KeyName::Home => match selected {
            Some(0) => None,
            _ => Some(0),
        },
        KeyName::End => match selected {
            Some(k) if k == last => None,
            _ => Some(last),
        },
        _ => None,
    }
}

/// Draws a switch of `labels` in `r`, of which `selected` is the chosen one and `hovered` the one
/// under the pointer (from the caller's own state). The chosen segment is filled with the accent
/// and its label is the on-accent colour in the semibold face; the others carry the text colour,
/// with the hovered one filled quiet. Returns the segment rectangles, in order, for the caller to
/// record as hits; it records none itself. With no labels it draws nothing at all and returns no
/// rectangles: a switch without options is a caller's mistake, not a frame to show.
pub fn draw_segments(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    labels: &[&str],
    selected: Option<usize>,
    hovered: Option<usize>,
) -> Vec<Rect> {
    draw_bar(p, pal, r, &plain(labels), selected, hovered)
}

/// [`draw_segments`] for any number of options: the same frame, the same chosen and hovered
/// fills and the same labels, with each option as wide as its label plus [`SEGMENT_PAD`] on each
/// side. The options tile `r` left to right exactly as [`segment_rects`] lays them out, so a
/// rectangle narrower than [`bar_width`] squeezes the options from the right and elides their
/// labels, and a wider one gives the last option the rest. With two or three labels the pixels
/// are exactly those of [`draw_segments`].
///
/// Returns one rectangle per option, in order, for the caller to record as hits and for an
/// accessibility layer to report. With no labels it draws nothing and returns no rectangles.
pub fn draw_selector(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    labels: &[&str],
    selected: Option<usize>,
    hovered: Option<usize>,
) -> Vec<Rect> {
    draw_bar(p, pal, r, &plain(labels), selected, hovered)
}

/// [`draw_segments_animated`] for any number of options: the accent fill slides from the option
/// that was chosen to the one that is, the hover fill fades in and out, and a choice made or
/// taken away fades. `id` names this bar in `anim`; two bars need two names.
///
/// At rest it draws exactly the pixels of [`draw_selector`], and so it does on every frame when
/// the animator does not animate (reduced motion). The fill moves relative to the bar, so a bar
/// that moves with its window (a resize, a scroll) does not set it sliding. The rectangles
/// returned are the options' own: the hits do not move with the fill. The frame that first shows
/// a bar shows it at rest.
///
/// As with every animated drawing, the caller ends its frame with [`Animator::end_frame`] and
/// draws again when that asks for it.
#[allow(clippy::too_many_arguments)] // the arguments of `draw_selector`, the animator and a name
pub fn draw_selector_animated(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    r: Rect,
    labels: &[&str],
    selected: Option<usize>,
    hovered: Option<usize>,
) -> Vec<Rect> {
    draw_bar_animated(
        p,
        pal,
        anim,
        Id::new(id),
        r,
        &plain(labels),
        selected,
        hovered,
    )
}

/// The pixels both plain drawings make: a switch and a selector bar look the same.
fn draw_bar(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    segs: &[Segment],
    selected: Option<usize>,
    hovered: Option<usize>,
) -> Vec<Rect> {
    if segs.is_empty() {
        return Vec::new();
    }
    let widths = widths(p, segs);
    let rects = segment_rects(r, &widths);
    p.frame(r, 6.0, pal.popup, pal.popup_line);
    for (k, (s, seg)) in segs.iter().zip(&rects).enumerate() {
        if selected == Some(k) {
            p.rbox(seg.inset(1.0), 5.0, pal.accent);
            let count = count_ink(pal.on_accent, pal.accent);
            draw_one(p, Face::Semibold, *seg, s, pal.on_accent, count);
        } else {
            let mut ground = pal.popup;
            if hovered == Some(k) {
                p.rbox(seg.inset(1.0), 5.0, pal.hover);
                ground = pal.hover;
            }
            draw_one(p, Face::Ui, *seg, s, pal.text, count_ink(pal.text, ground));
        }
    }
    rects
}

/// [`draw_segments`] with motion: the accent fill slides from the segment that was
/// chosen to the one that is, the hover fill fades in and out, and a choice made or taken away
/// fades. `id` names this switch in `anim`; two switches need two names.
///
/// At rest it draws exactly the pixels of [`draw_segments`], and so it does on every frame when
/// the animator does not animate (reduced motion). On the way, a label takes the on-accent
/// colour by how much of its segment the fill covers, and the semibold face once that is half.
/// The fill moves relative to the switch, so a switch that moves with its window (a resize, a
/// scroll) does not set it sliding. The rectangles returned are the segments' own, as always:
/// the hits do not move with the fill.
///
/// The frame that first shows a switch shows it at rest. As with every animated drawing, the
/// caller ends its frame with [`Animator::end_frame`] and draws again when that asks for it.
#[allow(clippy::too_many_arguments)] // the arguments of `draw_segments`, the animator and a name
pub fn draw_segments_animated(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    r: Rect,
    labels: &[&str],
    selected: Option<usize>,
    hovered: Option<usize>,
) -> Vec<Rect> {
    draw_bar_animated(
        p,
        pal,
        anim,
        Id::new(id),
        r,
        &plain(labels),
        selected,
        hovered,
    )
}

/// The moving pixels both animated drawings make.
#[allow(clippy::too_many_arguments)] // the arguments of the bar, the animator and its name
fn draw_bar_animated(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: Id,
    r: Rect,
    segs: &[Segment],
    selected: Option<usize>,
    hovered: Option<usize>,
) -> Vec<Rect> {
    if segs.is_empty() {
        return Vec::new();
    }
    let widths = widths(p, segs);
    let rects = segment_rects(r, &widths);
    p.frame(r, 6.0, pal.popup, pal.popup_line);
    let mut hovers = Vec::with_capacity(rects.len());
    for (k, seg) in rects.iter().enumerate() {
        let on = hovered == Some(k) && selected != Some(k);
        let hover = anim.toggle(id.with(("hover", k)), on, fluent::FADE);
        if hover > 0.0 {
            p.rbox_a(seg.inset(1.0), 5.0, pal.hover, hover);
        }
        hovers.push(hover);
    }
    // The fill: how much of it is there, and where, as an offset from the switch's corner.
    let chosen = selected.filter(|&k| k < rects.len());
    let there = anim.toggle(id.with("chosen"), chosen.is_some(), fluent::FADE);
    let place = id.with("fill");
    let fill = match chosen {
        Some(k) => {
            let at = rects[k].inset(1.0);
            let rest = Rect::new(at.x - r.x, at.y - r.y, at.w, at.h);
            Some(anim.value(place, rest, fluent::MOVE))
        }
        // A choice taken away fades out where it was. If its fill was on its way from one
        // segment to another, it goes on there while it fades: `keep` moves it to this frame.
        None if there > 0.0 => {
            anim.keep(place);
            anim.get::<Rect>(place)
        }
        None => None,
    }
    .map(|rel| Rect::new(r.x + rel.x, r.y + rel.y, rel.w, rel.h));
    if let Some(fill) = fill {
        p.rbox_a(fill, 5.0, pal.accent, there);
    }
    for ((s, seg), hover) in segs.iter().zip(&rects).zip(hovers) {
        // How much of this segment the fill covers, and how solid the fill is.
        let covered = fill.map_or(0.0, |f| {
            let inner = seg.inset(1.0);
            let overlap = f.right().min(inner.right()) - f.x.max(inner.x);
            if inner.w > 0.0 {
                (overlap / inner.w).clamp(0.0, 1.0) * there
            } else {
                0.0
            }
        });
        let face = if covered >= 0.5 {
            Face::Semibold
        } else {
            Face::Ui
        };
        let colour = mix(pal.text, pal.on_accent, covered);
        let ground = mix(mix(pal.popup, pal.hover, hover), pal.accent, covered);
        draw_one(p, face, *seg, s, colour, count_ink(colour, ground));
    }
    rects
}

#[cfg(test)]
#[path = "segments_tests.rs"]
mod selector_tests;

#[cfg(test)]
#[path = "segments_count_tests.rs"]
mod count_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::{Clock, ManualClock, Policy};
    use crate::gfx::Gfx;
    use crate::theme::{DARK, LIGHT};
    use mdshared_text::Bitmap;

    const TWO: [&str; 2] = ["Changes", "Preview"];
    const THREE: [&str; 3] = ["Off", "Some", "All"];
    const PAGE: Rect = Rect::new(0.0, 0.0, 300.0, 60.0);

    fn painter<'a>(bmp: &'a mut Bitmap, gfx: &'a mut Gfx) -> Painter<'a> {
        Painter::new(bmp, gfx, 1.0)
    }

    /// The measured width of each label's segment.
    fn widths(p: &mut Painter, labels: &[&str]) -> Vec<f32> {
        labels
            .iter()
            .map(|l| p.measure(Face::Semibold, SEGMENT_TEXT, l) + 2.0 * SEGMENT_PAD)
            .collect()
    }

    fn at(bmp: &Bitmap, x: f32, y: f32) -> [u8; 3] {
        let o = (y as usize * bmp.width as usize + x as usize) * 4;
        [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
    }

    #[test]
    fn the_segments_tile_the_switch_and_a_point_lands_in_one() {
        let mut bmp = Bitmap::new(8, 8);
        let mut gfx = Gfx::new();
        let mut p = painter(&mut bmp, &mut gfx);
        for labels in [&TWO[..], &THREE[..]] {
            let w = switch_width(&mut p, labels);
            let r = Rect::new(10.0, 20.0, w, SEGMENT_H);
            let rects = segment_rects(r, &widths(&mut p, labels));
            assert_eq!(rects.len(), labels.len());
            assert_eq!(rects[0].x, r.x);
            for pair in rects.windows(2) {
                assert_eq!(
                    pair[0].right(),
                    pair[1].x,
                    "{pair:?} overlap or leave a gap"
                );
            }
            assert_eq!(rects.last().unwrap().right(), r.right());
            for s in &rects {
                assert_eq!((s.y, s.h), (r.y, r.h));
                assert!(s.w > 0.0);
            }
            // Every segment, at both edges and in the middle, and nothing outside.
            for (k, s) in rects.iter().enumerate() {
                assert_eq!(segment_at(&rects, s.x, s.cy()), Some(k));
                assert_eq!(segment_at(&rects, s.cx(), s.cy()), Some(k));
                assert_eq!(segment_at(&rects, s.right() - 0.01, s.cy()), Some(k));
            }
            assert_eq!(segment_at(&rects, r.x - 0.01, r.cy()), None);
            assert_eq!(segment_at(&rects, r.right(), r.cy()), None);
            assert_eq!(segment_at(&rects, r.cx(), r.y - 0.01), None);
            assert_eq!(segment_at(&rects, r.cx(), r.bottom()), None);
        }
        // A rectangle narrower than the labels squeezes from the right and never overflows; a
        // wider one gives the rest to the last segment.
        let rects = segment_rects(Rect::new(0.0, 0.0, 40.0, SEGMENT_H), &[30.0, 30.0, 30.0]);
        assert_eq!((rects[0].w, rects[1].w, rects[2].w), (30.0, 10.0, 0.0));
        let rects = segment_rects(Rect::new(0.0, 0.0, 80.0, SEGMENT_H), &[30.0, 30.0]);
        assert_eq!((rects[0].w, rects[1].w), (30.0, 50.0));
        // A switch with no options draws nothing, not an empty frame.
        let r = Rect::new(10.0, 20.0, 100.0, SEGMENT_H);
        assert!(draw_segments(&mut p, &LIGHT, r, &[], None, None).is_empty());
    }

    #[test]
    fn only_the_chosen_segment_is_filled_with_the_accent() {
        for pal in [&LIGHT, &DARK] {
            for selected in [None, Some(0), Some(1)] {
                let mut bmp = Bitmap::new(300, 60);
                let mut gfx = Gfx::new();
                let r = {
                    let mut p = painter(&mut bmp, &mut gfx);
                    p.fill(PAGE, pal.pane);
                    let w = switch_width(&mut p, &TWO);
                    Rect::new(10.0, 16.0, w, SEGMENT_H)
                };
                let rects = {
                    let mut p = painter(&mut bmp, &mut gfx);
                    draw_segments(&mut p, pal, r, &TWO, selected, None)
                };
                for (k, s) in rects.iter().enumerate() {
                    // Just inside the left edge, clear of the centred label.
                    let look = at(&bmp, s.x + 3.0, s.cy());
                    if selected == Some(k) {
                        assert_eq!(look, pal.accent, "segment {k} of {selected:?}");
                    } else {
                        assert_eq!(look, pal.popup, "segment {k} of {selected:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_hovered_segment_is_filled_quiet_and_the_chosen_one_keeps_the_accent() {
        let mut bmp = Bitmap::new(300, 60);
        let mut gfx = Gfx::new();
        let r = {
            let mut p = painter(&mut bmp, &mut gfx);
            p.fill(PAGE, LIGHT.pane);
            let w = switch_width(&mut p, &TWO);
            Rect::new(10.0, 16.0, w, SEGMENT_H)
        };
        let rects = {
            let mut p = painter(&mut bmp, &mut gfx);
            draw_segments(&mut p, &LIGHT, r, &TWO, None, Some(1))
        };
        assert_eq!(at(&bmp, rects[1].x + 3.0, rects[1].cy()), LIGHT.hover);
        assert_eq!(at(&bmp, rects[0].x + 3.0, rects[0].cy()), LIGHT.popup);
        // Chosen and hovered at once: the accent wins.
        let mut bmp = Bitmap::new(300, 60);
        let rects = {
            let mut p = painter(&mut bmp, &mut gfx);
            draw_segments(&mut p, &LIGHT, r, &TWO, Some(1), Some(1))
        };
        assert_eq!(at(&bmp, rects[1].x + 3.0, rects[1].cy()), LIGHT.accent);
    }

    /// A switch of `THREE` drawn through the animator, frame after frame, on one clock.
    struct Moving {
        clock: ManualClock,
        anim: Animator,
        gfx: Gfx,
        r: Rect,
    }

    impl Moving {
        fn new() -> Moving {
            let mut probe = Bitmap::new(8, 8);
            let mut gfx = Gfx::new();
            let w = switch_width(&mut painter(&mut probe, &mut gfx), &THREE);
            Moving {
                clock: ManualClock::new(),
                anim: Animator::new(),
                gfx,
                r: Rect::new(10.0, 16.0, w, SEGMENT_H),
            }
        }

        /// One frame `ms` later: the bitmap, the segments, and whether another frame is asked.
        fn frame(
            &mut self,
            ms: u64,
            selected: Option<usize>,
            hovered: Option<usize>,
        ) -> (Bitmap, Vec<Rect>, bool) {
            self.clock.advance_ms(ms);
            self.anim.begin_frame(self.clock.now());
            let mut bmp = Bitmap::new(300, 60);
            let rects = {
                let mut p = painter(&mut bmp, &mut self.gfx);
                p.fill(PAGE, LIGHT.pane);
                draw_segments_animated(
                    &mut p,
                    &LIGHT,
                    &mut self.anim,
                    "switch",
                    self.r,
                    &THREE,
                    selected,
                    hovered,
                )
            };
            (bmp, rects, self.anim.end_frame().is_some())
        }

        /// The same state as the plain switch draws it.
        fn plain(&mut self, selected: Option<usize>, hovered: Option<usize>) -> Bitmap {
            let mut bmp = Bitmap::new(300, 60);
            let mut p = painter(&mut bmp, &mut self.gfx);
            p.fill(PAGE, LIGHT.pane);
            draw_segments(&mut p, &LIGHT, self.r, &THREE, selected, hovered);
            bmp
        }

        /// Frames of 10 ms until no further one is asked for; the last bitmap.
        fn settle(&mut self, selected: Option<usize>, hovered: Option<usize>) -> Bitmap {
            for _ in 0..200 {
                let (bmp, _, more) = self.frame(10, selected, hovered);
                if !more {
                    return bmp;
                }
            }
            panic!("the switch never comes to rest");
        }
    }

    /// The first and last column of row `y` that hold exactly `c`.
    fn run_of(bmp: &Bitmap, y: f32, c: [u8; 3]) -> Option<(usize, usize)> {
        let xs: Vec<usize> = (0..bmp.width as usize)
            .filter(|&x| at(bmp, x as f32, y) == c)
            .collect();
        Some((*xs.first()?, *xs.last()?))
    }

    #[test]
    fn the_animated_switch_at_rest_is_the_plain_switch_pixel_for_pixel() {
        let mut m = Moving::new();
        for (selected, hovered) in [
            (Some(0), None),
            (Some(2), Some(1)),
            (None, Some(0)),
            (Some(1), Some(1)),
            (None, None),
        ] {
            // First seen, or come to rest after a change: no difference.
            let rest = m.settle(selected, hovered);
            assert!(
                rest.pixels == m.plain(selected, hovered).pixels,
                "{selected:?} {hovered:?} at rest"
            );
        }
        // The very first frame of a switch is at rest, and asks for no other.
        let mut fresh = Moving::new();
        let (bmp, rects, more) = fresh.frame(0, Some(1), None);
        assert!(!more);
        assert!(bmp.pixels == fresh.plain(Some(1), None).pixels);
        assert_eq!(rects.len(), 3);
        // No labels: nothing drawn, nothing remembered.
        let mut bmp = Bitmap::new(300, 60);
        let mut p = painter(&mut bmp, &mut fresh.gfx);
        fresh.anim.begin_frame(fresh.clock.now());
        let none = draw_segments_animated(
            &mut p,
            &LIGHT,
            &mut fresh.anim,
            "empty",
            fresh.r,
            &[],
            None,
            None,
        );
        assert!(none.is_empty());
        fresh.anim.end_frame();
        assert!(fresh.anim.is_empty());
    }

    #[test]
    fn the_fill_slides_from_the_old_choice_to_the_new_one() {
        let mut m = Moving::new();
        let (_, rects, _) = m.frame(0, Some(0), None);
        let y = rects[0].y + 3.0;
        let start = run_of(&m.plain(Some(0), None), y, LIGHT.accent).unwrap();
        let end = run_of(&m.plain(Some(2), None), y, LIGHT.accent).unwrap();
        // The frame that brings the new choice still draws the old place, and asks for more.
        let (bmp, hits, more) = m.frame(0, Some(2), None);
        assert!(more);
        assert_eq!(run_of(&bmp, y, LIGHT.accent), Some(start));
        assert_eq!(hits, rects, "the hits are the segments, not the fill");
        // On the way the left edge only moves right, and never past its end.
        let mut last = start.0;
        let mut between = 0;
        for _ in 0..40 {
            let (bmp, _, more) = m.frame(10, Some(2), None);
            let (left, right) = run_of(&bmp, y, LIGHT.accent).unwrap();
            assert!(
                left >= last && left <= end.0 && right <= end.1,
                "{left}..{right}"
            );
            between += usize::from(left > start.0 && left < end.0);
            last = left;
            if !more {
                break;
            }
        }
        assert!(between >= 5, "only {between} frames between the two places");
        assert_eq!(last, end.0);
        assert!(m.settle(Some(2), None).pixels == m.plain(Some(2), None).pixels);
        // 167 ms: by a quarter of a second it is over.
        m.frame(0, Some(0), None);
        let mut frames = 0;
        while m.frame(10, Some(0), None).2 {
            frames += 1;
        }
        assert!((14..=18).contains(&frames), "{frames} frames of 10 ms");
    }

    #[test]
    fn a_hover_and_a_choice_fade_and_the_switch_moving_does_not_slide_the_fill() {
        let mut m = Moving::new();
        let (_, rects, _) = m.frame(0, None, None);
        let (x, y) = (rects[1].x + 3.0, rects[1].cy());
        // Hover: on the way the colour is between the popup and the hover fill.
        m.frame(0, None, Some(1));
        let (bmp, _, more) = m.frame(40, None, Some(1));
        let mid = at(&bmp, x, y);
        assert!(more && mid != LIGHT.popup && mid != LIGHT.hover, "{mid:?}");
        assert_eq!(at(&m.settle(None, Some(1)), x, y), LIGHT.hover);
        // A choice made where there was none fades in at its place; taken away, it fades out
        // there.
        m.settle(None, None);
        m.frame(0, Some(1), None);
        let (bmp, _, _) = m.frame(40, Some(1), None);
        let mid = at(&bmp, x, y);
        assert!(mid != LIGHT.popup && mid != LIGHT.accent, "{mid:?}");
        assert_eq!(at(&m.settle(Some(1), None), x, y), LIGHT.accent);
        m.frame(0, None, None);
        let (bmp, _, more) = m.frame(40, None, None);
        let mid = at(&bmp, x, y);
        assert!(more && mid != LIGHT.popup && mid != LIGHT.accent, "{mid:?}");
        assert!(m.settle(None, None).pixels == m.plain(None, None).pixels);

        // The whole switch moved (its window was resized): the fill is with it at once.
        m.settle(Some(0), None);
        m.r.x += 40.0;
        let (bmp, _, more) = m.frame(10, Some(0), None);
        assert!(!more);
        assert!(bmp.pixels == m.plain(Some(0), None).pixels);
    }

    #[test]
    fn a_choice_taken_away_while_its_fill_slides_goes_on_sliding_as_it_fades() {
        let mut m = Moving::new();
        m.frame(0, Some(0), None);
        m.frame(0, Some(2), None);
        m.frame(40, Some(2), None);
        // The fill's place, read as the widget keeps it: under the switch's own id.
        let fill = Id::new("switch").with("fill");
        let x = |m: &Moving| m.anim.get::<Rect>(fill).map(|r| r.x);
        let a = x(&m).unwrap();
        let end = {
            let (_, rects, _) = Moving::new().frame(0, Some(2), None);
            rects[2].inset(1.0).x - m.r.x
        };
        assert!(a > 1.0 && a < end, "{a} on the way to {end}");
        // The choice is taken away half way: the fill is no longer asked for, only kept, and
        // it must not stop where it was while it fades.
        let (_, _, more) = m.frame(10, None, None);
        let b = x(&m).unwrap();
        assert!(more && b > a && b < end, "{b} after {a}");
        let (_, _, more) = m.frame(10, None, None);
        let c = x(&m).unwrap();
        assert!(more && c > b && c <= end, "{c} after {b}");
        // It comes to rest as the plain switch with no choice, and the fill is forgotten.
        assert!(m.settle(None, None).pixels == m.plain(None, None).pixels);
        assert_eq!(x(&m), None);
        assert!(!m.anim.animating());
    }

    #[test]
    fn with_reduced_motion_the_animated_switch_is_the_plain_one_on_every_frame() {
        let mut m = Moving::new();
        m.anim.set_policy(Policy::Never);
        for (selected, hovered) in [(Some(0), None), (Some(2), Some(0)), (None, Some(1))] {
            let (bmp, _, more) = m.frame(10, selected, hovered);
            assert!(!more);
            assert!(bmp.pixels == m.plain(selected, hovered).pixels);
        }
    }

    /// The "Changes / Preview" switch as the editor's review draws it today (`ai_ui::review`): the
    /// shape this one must keep, so the review can adopt it without changing a pixel.
    fn review_switch(p: &mut Painter, pal: &Palette, right: f32, y: f32, preview: bool) {
        let seg_w = |p: &mut Painter, s: &str| p.measure(Face::Semibold, 13.0, s) + 28.0;
        let (cw, pw) = (seg_w(p, "Changes"), seg_w(p, "Preview"));
        let sw = Rect::new(right - cw - pw, y, cw + pw, 28.0);
        p.frame(sw, 6.0, pal.popup, pal.popup_line);
        for (k, (label, on)) in [("Changes", !preview), ("Preview", preview)]
            .into_iter()
            .enumerate()
        {
            let seg = if k == 0 {
                Rect::new(sw.x, sw.y, cw, sw.h)
            } else {
                Rect::new(sw.x + cw, sw.y, pw, sw.h)
            };
            if on {
                p.rbox(seg.inset(1.0), 5.0, pal.accent);
                p.text_center(Face::Semibold, 13.0, seg, label, pal.on_accent);
            } else {
                p.text_center(Face::Ui, 13.0, seg, label, pal.text);
            }
        }
    }

    #[test]
    fn the_switch_draws_as_the_review_switch_draws_it_today() {
        let mut probe = Bitmap::new(300, 60);
        let mut gfx = Gfx::new();
        let w = {
            let mut p = painter(&mut probe, &mut gfx);
            switch_width(&mut p, &TWO)
        };
        let sw = Rect::new(10.0, 16.0, w, SEGMENT_H);
        for pal in [&LIGHT, &DARK] {
            for preview in [false, true] {
                let mut before = Bitmap::new(300, 60);
                let mut gfx = Gfx::new();
                {
                    let mut p = painter(&mut before, &mut gfx);
                    p.fill(PAGE, pal.pane);
                    review_switch(&mut p, pal, sw.right(), sw.y, preview);
                }
                let mut after = Bitmap::new(300, 60);
                let mut gfx = Gfx::new();
                {
                    let mut p = painter(&mut after, &mut gfx);
                    p.fill(PAGE, pal.pane);
                    draw_segments(&mut p, pal, sw, &TWO, Some(usize::from(preview)), None);
                }
                assert_eq!(
                    before.pixels, after.pixels,
                    "preview {preview}: the shared switch draws elsewhere"
                );
            }
        }
    }
}

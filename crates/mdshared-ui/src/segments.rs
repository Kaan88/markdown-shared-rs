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
//! How the options are drawn, as one choice (the mockup's chips: pills, soft pills, a segmented
//! track with a thumb, rectangles), is [`chip_shape::ChipShape`] and the `_shaped` forms of the
//! bar's functions ([`draw_selector_shaped`], [`draw_selector_animated_shaped`], and their
//! `_with` forms). With [`chip_shape::ChipShape::Standard`] they are the plain functions, pixel
//! for pixel.
//!
//! [`draw_segments_underline`] gives a tab strip a sliding underline (with
//! [`draw_segments_underline_animated`]), count pills and a keyboard focus ring. Its tabs are
//! spaced apart and use [`underline_rects`] for their hit rectangles.
//!
//! Deliberately not here: the chosen value itself, the pointer and key events, and the
//! accessibility nodes. The caller keeps the selection, handles the keys, and gives the
//! accessibility layer one rectangle per option.

use crate::anim::{Animator, AsId, Id, fluent};
use crate::chip_shape::{self, ChipShape, ChipState};
use crate::control_shape::sane;
use crate::cover::contrast;
use crate::gfx::{Face, Painter, Rect, Rgb, mix};
use crate::keys::KeyName;
use crate::press_feedback::{Feel, PressFeedback, compose, legible_ink};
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
/// changes from 9 to 10 and stays the same from 11 to 12. The drawn figures keep their natural,
/// non-tabular widths. The underline look measures the pill's own text.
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
pub(crate) fn count_ink(ink: Rgb, ground: Rgb) -> Rgb {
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

/// [`draw_selector_animated`] with a press feedback ([`PressFeedback`]) for the options: the
/// option under the pointer (`hovered`, held when `pressed`) is shown by `feedback`.
///
/// With [`PressFeedback::Standard`] it is [`draw_selector_animated`] and `pressed` is not read.
/// With another kind the bar is drawn as that function draws it without a hover fill (the
/// accent fill still slides), and each option is washed as the kind says, in its own animation
/// named from `id`. The chosen option is accent-filled (washed in the label's colour, 16%
/// hover and 26% pressed); the others are plain. An option does not move or cast a shadow: it is
/// a fill inside the bar's frame, and moving it would only move its label. Returns the options'
/// rectangles, as [`draw_selector`] does.
#[allow(clippy::too_many_arguments)] // the arguments of `draw_selector_animated` and the press
pub fn draw_selector_feedback(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    r: Rect,
    labels: &[&str],
    selected: Option<usize>,
    hovered: Option<usize>,
    pressed: bool,
    feedback: PressFeedback,
) -> Vec<Rect> {
    let id = Id::new(id);
    if feedback.is_standard() {
        // Drawn the plain way for a while: the feedback frames after it start afresh.
        for k in 0..labels.len() {
            PressFeedback::forget_kind(anim, id.with(("feedback", k)));
        }
        return draw_selector_animated(p, pal, anim, id, r, labels, selected, hovered);
    }
    // A kind that has changed leaves no hover fade of the plain drawing running under the wash.
    let feels: Vec<Feel> = (0..labels.len())
        .map(|k| {
            let key = id.with(("feedback", k));
            if feedback.settle_kind(anim, key) {
                anim.set(id.with(("hover", k)), 0.0_f32);
            }
            let over = hovered == Some(k);
            feedback.feel(anim, key, over, over && pressed)
        })
        .collect();
    let segs = plain(labels);
    draw_bar_with(
        p,
        pal,
        anim,
        id,
        r,
        &segs,
        selected,
        None,
        Some((feedback, &feels)),
    )
}

/// What a shaped selector bar shows besides its choice and its hover
/// ([`draw_selector_shaped`]): a held press, the keyboard's option, a disabled group, and the
/// caller's own word for high contrast. The default is none of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SelectorLook {
    /// A press is held on the hovered option.
    pub pressed: bool,
    /// The option the keyboard is on: it wears the shape's focus ring.
    pub focused: Option<usize>,
    /// The whole group cannot be used: no hover, no press, no ring, and quiet inks.
    pub disabled: bool,
    /// High contrast is on, by the caller's own reckoning: every shape draws the standard look.
    /// The toolkit's two high-contrast palettes are recognised without it; a palette made from
    /// the system's colours ([`crate::tokens::Tokens::from_system_colors`]) is not, and needs it.
    pub high_contrast: bool,
}

/// Draws a selector bar in `r` as the chip shape `shape` says ([`chip_shape::ChipShape`]): the
/// mockup's pills, soft pills, segmented track with a thumb, or rectangles, instead of the
/// standard frame. `selected` is the picked option and `hovered` the one under the pointer, as
/// [`draw_selector`] takes them; `look` says whether a press is held on the hovered option, which
/// option the keyboard is on (it wears the shape's focus ring), whether the group is disabled
/// (it drops the hover, the press and the ring) and whether the caller has high contrast on.
/// Returns the options' rectangles, as [`draw_selector`] does: the shape changes the drawing,
/// never the layout or the hits. With no labels it draws nothing and returns no rectangles.
///
/// The drawing can reach past `r`: a focused Pills, Soft pills or Rectangles option's ring lies
/// 3 px above and below it. [`chip_shape::ChipShape::bounds`] answers the rectangle a partial
/// repaint must cover.
///
/// With [`ChipShape::Standard`] this is [`draw_selector`], pixel for pixel, inside `r`
/// (`look.pressed` and `look.focused` are not read; a disabled group shows no hover, as the
/// standard one does not). It is kept inside `r`, which is what
/// [`chip_shape::ChipShape::bounds`] answers for it: where the plain drawing reaches past the
/// bar (an option narrower than an ellipsis draws the ellipsis past its tile; in the animated
/// drawing, the accent fill of the frame after the bar shrinks is the old width), this one is
/// cut at the bar. Under high contrast (a high-contrast palette, or `look.high_contrast`)
/// every shape draws the standard look, kept inside `r` the same way.
#[allow(clippy::too_many_arguments)] // the arguments of `draw_selector`, the look and the shape
pub fn draw_selector_shaped(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    labels: &[&str],
    selected: Option<usize>,
    hovered: Option<usize>,
    look: SelectorLook,
    shape: ChipShape,
) -> Vec<Rect> {
    draw_shaped_bar(
        p,
        pal,
        r,
        &plain(labels),
        selected,
        hovered,
        look,
        shape,
        None,
    )
}

/// [`draw_selector_shaped`] for options that may carry a count, as [`draw_selector_with`] is to
/// [`draw_selector`]: the count follows the label in the shape's count ink
/// ([`chip_shape::ChipStyle::count`]), centred with it in the option's box. With no counts it
/// draws exactly [`draw_selector_shaped`].
#[allow(clippy::too_many_arguments)] // the arguments of `draw_selector_shaped`
pub fn draw_selector_shaped_with(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    segments: &[Segment],
    selected: Option<usize>,
    hovered: Option<usize>,
    look: SelectorLook,
    shape: ChipShape,
) -> Vec<Rect> {
    draw_shaped_bar(p, pal, r, segments, selected, hovered, look, shape, None)
}

/// [`draw_selector_shaped`] with motion, as [`draw_selector_animated`] is to [`draw_selector`]:
/// every shape's hover and press fade in and out on [`fluent::FADE`], and a
/// [`ChipShape::Segmented`] thumb slides to the option that is now picked on [`fluent::MOVE`]
/// (fading in where a choice is made from none, and out where it is taken away; the other
/// shapes' picked fills change at once, as the mockup's chips transition their colour and
/// border but not their fill). The other arguments are [`draw_selector_shaped`]'s. At rest, and
/// on every frame when the animator does not animate (reduced motion), this draws exactly
/// [`draw_selector_shaped`]. As with every animated drawing, the caller ends its frame with
/// [`Animator::end_frame`] and draws again when that asks for it; a partial repaint covers
/// [`chip_shape::ChipShape::bounds`].
#[allow(clippy::too_many_arguments)] // the arguments of `draw_selector_shaped`, the animator and a name
pub fn draw_selector_animated_shaped(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    r: Rect,
    labels: &[&str],
    selected: Option<usize>,
    hovered: Option<usize>,
    look: SelectorLook,
    shape: ChipShape,
) -> Vec<Rect> {
    draw_shaped_bar(
        p,
        pal,
        r,
        &plain(labels),
        selected,
        hovered,
        look,
        shape,
        Some((anim, Id::new(id))),
    )
}

/// [`draw_selector_animated_shaped`] for options that may carry a count. With no counts it
/// draws exactly [`draw_selector_animated_shaped`].
#[allow(clippy::too_many_arguments)] // the arguments of `draw_selector_animated_shaped`
pub fn draw_selector_animated_shaped_with(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    r: Rect,
    segments: &[Segment],
    selected: Option<usize>,
    hovered: Option<usize>,
    look: SelectorLook,
    shape: ChipShape,
) -> Vec<Rect> {
    draw_shaped_bar(
        p,
        pal,
        r,
        segments,
        selected,
        hovered,
        look,
        shape,
        Some((anim, Id::new(id))),
    )
}

/// The pixels the shaped drawings make, still or animated (`anim` is `None` for the still ones,
/// whose hover shows at once). [`ChipShape::Standard`] is the plain drawing, whatever the rest
/// of the arguments say. The order is the one the `chip_shape` module doc gives a group of the
/// application's own: the track, every option's box (its hover and press included), the thumb,
/// the labels, and last the focus ring.
#[allow(clippy::too_many_arguments)] // the arguments of every `_shaped` form above
fn draw_shaped_bar(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    segs: &[Segment],
    selected: Option<usize>,
    hovered: Option<usize>,
    look: SelectorLook,
    shape: ChipShape,
    mut anim: Option<(&mut Animator, Id)>,
) -> Vec<Rect> {
    let shape = chip_shape::effective(shape, pal, look.high_contrast);
    let disabled = look.disabled;
    // A hovered option of a disabled group shows nothing, as the plain drawing draws none.
    let plain_hover = if disabled { None } else { hovered };
    if shape.is_standard() {
        // Kept to the bar, which is what `ChipShape::bounds` answers for the standard look.
        let clip = p.clip(r);
        let rects = match anim {
            Some((anim, id)) => draw_bar_animated(p, pal, anim, id, r, segs, selected, plain_hover),
            None => draw_bar(p, pal, r, segs, selected, plain_hover),
        };
        p.restore(clip);
        return rects;
    }
    if segs.is_empty() || !sane(r) {
        return Vec::new();
    }
    let widths = widths(p, segs);
    let rects = segment_rects(r, &widths);
    if let Some(track) = shape.track(pal) {
        chip_shape::paint_chip_track(p, r, &track);
    }
    // Every option's box, with its hover and press (fading, when animated). A picked option
    // takes neither; a fade it had is dropped, so that it does not run on unseen.
    let mut boxes = Vec::with_capacity(rects.len());
    for (k, tile) in rects.iter().enumerate() {
        let picked = selected == Some(k);
        let over = hovered == Some(k);
        let state = ChipState {
            hovered: over,
            pressed: look.pressed && over,
            focused: look.focused == Some(k),
            disabled,
        };
        let live = !disabled && !picked;
        let (mut hover, mut press) = (
            if live && over { 1.0 } else { 0.0 },
            if live && state.pressed { 1.0 } else { 0.0 },
        );
        if let Some((a, id)) = anim.as_mut() {
            let (hk, pk) = (id.with(("hover", k)), id.with(("press", k)));
            if live {
                hover = a.toggle(hk, hover > 0.0, fluent::FADE);
                press = a.toggle(pk, press > 0.0, fluent::FADE);
            } else {
                a.set(hk, 0.0_f32);
                a.set(pk, 0.0_f32);
            }
        }
        let box_r = shape.option_box(r, *tile);
        let Some(st) = shape.style_at(pal, picked, state, pal.pane, hover, press) else {
            return rects;
        };
        chip_shape::paint_chip_box(p, box_r, &st);
        boxes.push((box_r, st));
    }
    // The thumb rides over the options' hover and press and under the labels.
    if let Some(thumb) = shape.thumb(pal) {
        let chosen = selected.filter(|&k| k < rects.len());
        let mut there = if chosen.is_some() { 1.0 } else { 0.0 };
        if let Some((a, id)) = anim.as_mut() {
            there = a.toggle(id.with("thumb-on"), chosen.is_some(), fluent::FADE);
        }
        let rel: Option<Rect> = match chosen {
            Some(k) => {
                let at = chip_shape::thumb_rect(r, rects[k]);
                let q = Rect::new(at.x - r.x, at.y - r.y, at.w, at.h);
                // Kept relative to the bar, so a bar that moves with its window does not set
                // the thumb sliding: the same trick the standard accent fill uses.
                if let Some((a, id)) = anim.as_mut() {
                    Some(a.value(id.with("thumb"), q, fluent::MOVE))
                } else {
                    Some(q)
                }
            }
            // A choice taken away fades out where it was (going on where it was going).
            None if there > 0.0 => anim.as_mut().and_then(|(a, id)| {
                let key = id.with("thumb");
                a.keep(key);
                a.get::<Rect>(key)
            }),
            None => None,
        };
        if let Some(q) = rel {
            // Wherever the slide has got to, the thumb stays inside the track as it is now:
            // a bar resized mid-slide does not leave it taller or shorter than the track.
            let at = chip_shape::inside_track(r, Rect::new(r.x + q.x, r.y + q.y, q.w, q.h));
            chip_shape::paint_chip_thumb(p, at, &thumb, there, r);
        }
    }
    // The labels, centred in their boxes, inside the boxes' edges and kept there.
    for (s, (box_r, st)) in segs.iter().zip(&boxes) {
        let area = st.text_area(*box_r);
        if !sane(area) {
            continue;
        }
        let face = if st.semibold {
            Face::Semibold
        } else {
            Face::Ui
        };
        let clip = p.clip(area);
        draw_one(p, face, area, s, st.ink, st.count);
        p.restore(clip);
    }
    // The ring last, so that no neighbour's box, the thumb or a label covers it.
    for (box_r, st) in &boxes {
        chip_shape::paint_chip_ring(p, *box_r, st);
    }
    rects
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
    draw_bar_with(p, pal, anim, id, r, segs, selected, hovered, None)
}

/// What a tab's label is drawn on and in, in a bar whose options are washed by a press feedback:
/// the ground under the label (the bar, the hover fade, the sliding accent fill as far as it
/// covers the option, then the wash) and the ink, which is the label's own colour or black or
/// white where that does not read on the ground at 4.5:1. The wash is chosen by `covered`, how
/// much of the option the fill covers right now, not by which option is chosen.
pub(crate) fn feedback_label(
    pal: &Palette,
    feedback: PressFeedback,
    feel: Feel,
    hover: f32,
    covered: f32,
) -> (Rgb, Rgb, Option<crate::press_feedback::Wash>) {
    let colour = mix(pal.text, pal.on_accent, covered);
    let ground = mix(mix(pal.popup, pal.hover, hover), pal.accent, covered);
    let wash = feedback.tab_wash(pal, feel, covered);
    let ground = compose(ground, wash);
    (ground, legible_ink(colour, ground), wash)
}

/// [`draw_bar_animated`] with, for each option, the [`Feel`] of a press feedback to wash it
/// by (`None`: no wash). The wash is laid before the label, which is drawn in the ink
/// [`feedback_label`] picks.
#[allow(clippy::too_many_arguments)] // the arguments of the bar, the animator and the feel
fn draw_bar_with(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: Id,
    r: Rect,
    segs: &[Segment],
    selected: Option<usize>,
    hovered: Option<usize>,
    feedback: Option<(PressFeedback, &[Feel])>,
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
    for (k, ((s, seg), hover)) in segs.iter().zip(&rects).zip(hovers).enumerate() {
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
        let mut colour = mix(pal.text, pal.on_accent, covered);
        let mut ground = mix(mix(pal.popup, pal.hover, hover), pal.accent, covered);
        if let Some((kind, feels)) = feedback
            && let Some(&feel) = feels.get(k)
        {
            let (under, ink, wash) = feedback_label(pal, kind, feel, hover, covered);
            if let Some(w) = wash {
                p.rbox_a(seg.inset(1.0), 5.0, w.color, w.alpha);
            }
            (ground, colour) = (under, ink);
        }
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
#[path = "segments_switch_tests.rs"]
mod tests;

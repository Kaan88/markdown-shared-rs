//! The underline look for `segments`. The caller keeps selection, focus and pointer state,
//! and routes input using the tab rectangles. This module measures and draws the tabs only.

use super::{SEGMENT_PAD, Segment};
use crate::anim::{Animator, AsId, Id, fluent};
use crate::focus::draw_ring;
use crate::gfx::{Face, Painter, Rect, Rgb};
use crate::theme::Palette;
use std::borrow::Cow;

/// The preferred height of the underline tab row, in logical pixels.
pub const UNDERLINE_H: f32 = 42.0;
const ROW_PAD: f32 = 20.0;
const TAB_GAP: f32 = 4.0;
const CONTENT_GAP: f32 = 7.0;
const LABEL_SIZE: f32 = 14.0;
const LABEL_LINE_H: f32 = LABEL_SIZE * 1.3;
const TAB_H: f32 = LABEL_LINE_H + 2.0 * 8.0;
const ICON_SIZE: f32 = 16.0;
const PILL_SIZE: f32 = 11.0;
const PILL_H: f32 = 17.0;
const PILL_PAD: f32 = 6.0;
const LINE_H: f32 = 3.0;
const LINE_BOTTOM: f32 = 1.0;
// A tab's measured width is added to its x and then recovered by subtraction.
const WIDTH_EPSILON: f32 = 0.001;

/// The indices the caller wants to show as chosen, hovered, pressed or keyboard focused.
/// All start absent. An index outside the list or on a disabled tab has no visual effect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnderlineState {
    /// The current choice, whose underline and pill use the accent colour.
    pub selected: Option<usize>,
    /// The tab under the pointer. It takes a quiet fill when it is unselected.
    pub hovered: Option<usize>,
    /// The tab showing an active press. Its fill takes precedence over hover.
    pub pressed: Option<usize>,
    /// The tab whose keyboard focus ring is visible.
    pub focused: Option<usize>,
}

struct TabText<'a> {
    label_w: f32,
    pill: Option<(Cow<'a, str>, f32)>,
    icon: Option<&'a str>,
}

impl<'a> TabText<'a> {
    fn measure(p: &mut Painter, tab: &Segment<'a>) -> Self {
        Self {
            label_w: p.measure(Face::Ui, LABEL_SIZE, tab.label()),
            pill: tab.pill_text().map(|text| {
                let w = p.measure(Face::Semibold, PILL_SIZE, &text) + 2.0 * PILL_PAD;
                (text, w)
            }),
            icon: tab.icon,
        }
    }

    fn width(&self) -> f32 {
        let icon_w = self.icon.map_or(0.0, |_| ICON_SIZE + CONTENT_GAP);
        let pill_w = self.pill.as_ref().map_or(0.0, |(_, w)| CONTENT_GAP + w);
        2.0 * SEGMENT_PAD + icon_w + self.label_w + pill_w
    }
}

/// Measures the width the underline row wants, including its outer padding, its gaps, and
/// each tab's label, padding, icon and pill. Returns zero for an empty row. Measure and draw
/// with the same painter scale so that the fonts are measured at the size they are drawn.
pub fn underline_width(p: &mut Painter, segments: &[Segment]) -> f32 {
    if segments.is_empty() {
        return 0.0;
    }
    2.0 * ROW_PAD
        + (segments.len() - 1) as f32 * TAB_GAP
        + segments
            .iter()
            .map(|tab| TabText::measure(p, tab).width())
            .sum::<f32>()
}

fn valid(r: Rect) -> bool {
    [r.x, r.y, r.right(), r.bottom()]
        .into_iter()
        .all(f32::is_finite)
        && r.w > 0.0
        && r.h > 0.0
}

fn tab_rects(r: Rect, widths: impl Iterator<Item = f32>) -> Vec<Rect> {
    let h = r.h.min(TAB_H);
    let y = (r.h - h) / 2.0;
    let right = (r.w - ROW_PAD).max(0.0);
    let mut x = ROW_PAD.min(right);
    widths
        .map(|w| {
            let end = (x + w).min(right);
            let tab = Rect::new(x, y, end - x, h);
            x = (end + TAB_GAP).min(right);
            tab
        })
        .collect()
}

fn in_row(tab: Rect, row: Rect) -> Rect {
    Rect::new(row.x + tab.x, row.y + tab.y, tab.w, tab.h)
}

/// Measures the underline tabs' rectangles, in order, for hit testing with
/// [`super::selector_at`] and for accessibility. Gaps and outer padding belong to no tab. A
/// wider row leaves the extra space after the last tab. A narrower row clips from the right,
/// giving zero width to any tabs that run out of room. An invalid row gives no rectangles.
/// Disabled tabs have the same geometry as enabled tabs. The caller decides whether they act.
pub fn underline_rects(p: &mut Painter, r: Rect, segments: &[Segment]) -> Vec<Rect> {
    if !valid(r) {
        return Vec::new();
    }
    tab_rects(
        r,
        segments.iter().map(|tab| TabText::measure(p, tab).width()),
    )
    .into_iter()
    .map(|tab| in_row(tab, r))
    .collect()
}

fn line_target(segments: &[Segment], rects: &[Rect], state: UnderlineState) -> Option<Rect> {
    let i = state.selected?;
    let tab = *rects.get(i)?;
    let w = tab.w - 2.0 * SEGMENT_PAD;
    (w > 0.0 && tab.h >= LINE_H + LINE_BOTTOM && !segments[i].is_disabled()).then(|| {
        Rect::new(
            tab.x + SEGMENT_PAD,
            tab.bottom() - LINE_BOTTOM - LINE_H,
            w,
            LINE_H,
        )
    })
}

/// Draws the underline look over the caller's background, with the accent line under the
/// chosen tab. A number supplied by [`Segment::with_count`] or text from [`Segment::with_pill`]
/// is drawn in a pill after the label. A short tab gives up the icon and can elide the label
/// or drop the pill if space runs out. Returns the same rectangles as [`underline_rects`]. An
/// empty list or invalid row draws nothing. Pointer, keyboard and accessibility stay with
/// the caller.
pub fn draw_segments_underline(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    segments: &[Segment],
    state: UnderlineState,
) -> Vec<Rect> {
    draw(p, pal, r, segments, state, |line| line)
}

/// Draws the same tabs with the line's position and width sliding to the current choice.
/// Name each row with its own `id`. The first choice appears in place, and an absent, disabled
/// or invisible choice clears the line. A new target during a slide starts where the line has
/// reached. Hits stay on the tabs throughout the slide. At rest and under reduced motion,
/// the pixels are those of [`draw_segments_underline`].
///
/// The caller supplies the frame time through [`Animator::begin_frame`] and asks
/// [`Animator::end_frame`] when to draw again. The line moves relative to the row, so moving the
/// whole row does not restart the slide.
pub fn draw_segments_underline_animated(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    r: Rect,
    segments: &[Segment],
    state: UnderlineState,
) -> Vec<Rect> {
    let id = Id::new(id).with("tab underline");
    draw(p, pal, r, segments, state, |line| {
        if let Some(line) = line {
            Some(anim.value(id, line, fluent::MOVE))
        } else {
            anim.forget(id);
            None
        }
    })
}

fn draw(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    segments: &[Segment],
    state: UnderlineState,
    line: impl FnOnce(Option<Rect>) -> Option<Rect>,
) -> Vec<Rect> {
    if segments.is_empty() || !valid(r) {
        line(None);
        return Vec::new();
    }
    let text: Vec<_> = segments.iter().map(|s| TabText::measure(p, s)).collect();
    let mut rects = tab_rects(r, text.iter().map(TabText::width));
    let line = line(line_target(segments, &rects, state));
    let row_clip = p.clip(r);
    for (i, ((tab, text), rect)) in segments.iter().zip(&text).zip(&mut rects).enumerate() {
        *rect = in_row(*rect, r);
        let rect = *rect;
        if rect.w <= 0.0 {
            continue;
        }
        let clip = p.clip(rect);
        let disabled = tab.is_disabled();
        if !disabled {
            let fill = if state.pressed == Some(i) {
                Some(pal.press)
            } else if state.hovered == Some(i) && state.selected != Some(i) {
                Some(pal.hover)
            } else {
                None
            };
            if let Some(fill) = fill {
                p.rbox(rect.inset(1.0), 5.0, fill);
            }
            if state.focused == Some(i) {
                draw_ring(p, pal, rect.inset(3.0), 4.0);
            }
        }
        if rect.h >= LABEL_LINE_H {
            let ink = if disabled { pal.faint } else { pal.text };
            let pill_colours = if !disabled && state.selected == Some(i) {
                (pal.accent, pal.on_accent)
            } else {
                (pal.popup_line, ink)
            };
            draw_text(p, rect, tab.label(), text, ink, pill_colours);
        }
        p.restore(clip);
    }
    if let Some(line) = line {
        p.rbox(in_row(line, r), 2.0, pal.accent);
    }
    p.restore(row_clip);
    rects
}

fn draw_text(
    p: &mut Painter,
    tab: Rect,
    label: &str,
    text: &TabText,
    ink: Rgb,
    (pill_fill, pill_ink): (Rgb, Rgb),
) {
    let room = tab.w - 2.0 * SEGMENT_PAD;
    let minimum = text.label_w.min(p.measure(Face::Ui, LABEL_SIZE, "…"));
    if room <= 0.0 || room + WIDTH_EPSILON < minimum {
        return;
    }
    let pill = text
        .pill
        .as_ref()
        .filter(|(_, w)| minimum + CONTENT_GAP + w <= room + WIDTH_EPSILON);
    let pill_space = pill.map_or(0.0, |(_, w)| CONTENT_GAP + w);
    let mut x = tab.x + SEGMENT_PAD;
    let cy = tab.cy();
    if let Some(icon) = text
        .icon
        .filter(|_| minimum + pill_space + ICON_SIZE + CONTENT_GAP <= room + WIDTH_EPSILON)
    {
        p.icon(icon, ICON_SIZE, x + ICON_SIZE / 2.0, cy, ink);
        x += ICON_SIZE + CONTENT_GAP;
    }
    let label_room = tab.right() - SEGMENT_PAD - x - pill_space;
    let max = if text.label_w <= label_room + WIDTH_EPSILON {
        text.label_w
    } else {
        label_room
    };
    let label_w = p.text(Face::Ui, LABEL_SIZE, x, cy, label, ink, max);
    if let Some((value, width)) = pill {
        let pill = Rect::new(x + label_w + CONTENT_GAP, cy - PILL_H / 2.0, *width, PILL_H);
        p.rbox(pill, 9.0, pill_fill);
        let (label_h, label_base) = p.text_metrics(Face::Ui, LABEL_SIZE);
        let (pill_h, pill_base) = p.text_metrics(Face::Semibold, PILL_SIZE);
        // Centre the body of the pill, and put its smaller text on the label's baseline.
        let pill_cy = cy + (label_base - label_h / 2.0) - (pill_base - pill_h / 2.0);
        p.text(
            Face::Semibold,
            PILL_SIZE,
            pill.x + PILL_PAD,
            pill_cy,
            value,
            pill_ink,
            f32::INFINITY,
        );
    }
}

#[cfg(test)]
#[path = "segments_underline_tests.rs"]
mod tests;

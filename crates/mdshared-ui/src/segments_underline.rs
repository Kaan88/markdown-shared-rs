//! The underline look for `segments`. The caller keeps selection, focus and pointer state,
//! and routes input using the tab rectangles. This module measures and draws the tabs only.

use super::{SEGMENT_PAD, Segment};
use crate::anim::{Animator, AsId, Id, fluent};
use crate::controls::{ChoiceLook, button, chip, surface};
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

/// The face of a tab in a row that uses the underline tab geometry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabShape {
    /// The active tab has an accent stripe below its label.
    #[default]
    Underline,
    /// Each tab has round ends, with the active tab filled in the accent colour.
    Pills,
}

/// Per-row appearance for [`draw_tabs_styled`]. The default is the plain underline row.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TabStyle {
    /// How the current tab is marked.
    pub shape: TabShape,
    /// Override the radius of an underline tab's hover face.
    pub radius: Option<f32>,
    /// Feedback for a tab under the pointer or held down.
    pub press: surface::PressStyle,
    /// Timing and travel. `None` leaves the tab's contents in place.
    pub motion: surface::MotionStyle,
    /// The finish of pill tabs.
    pub finish: surface::Finish,
    /// Set when drawing with the system's high-contrast palette.
    pub high_contrast: bool,
}

/// Draws underline or pill tabs using [`underline_rects`] for both looks. With an animator
/// and a stable row ID it animates the press feedback and the underline when enabled. An
/// empty or invalid row draws nothing. Keyboard and pointer hits stay on the original tabs.
/// The first draw and reduced motion use the settled appearance. Soft depth casts outside the
/// row. Leave that space in the painter's clip and use [`styled_tabs_damage`] for repainting.
pub fn draw_tabs_styled(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    segments: &[Segment],
    state: UnderlineState,
    style: TabStyle,
    mut anim: Option<(&mut Animator, Id)>,
) -> Vec<Rect> {
    if style == TabStyle::default() {
        return draw_segments_underline(p, pal, r, segments, state);
    }
    let line_id = |id: Id| id.with("styled tab underline");
    if !valid(r) || segments.is_empty() {
        if let Some((anim, id)) = anim {
            anim.forget(line_id(id));
        }
        return Vec::new();
    }
    let text: Vec<_> = segments.iter().map(|s| TabText::measure(p, s)).collect();
    let mut rects = tab_rects(r, text.iter().map(TabText::width));
    let line = (style.shape == TabShape::Underline)
        .then(|| line_target(segments, &rects, state))
        .flatten();
    let line = if let Some((anim, id)) = &mut anim {
        if let Some(line) = line {
            Some(anim.value(line_id(*id), line, style.motion.transition()))
        } else {
            anim.forget(line_id(*id));
            None
        }
    } else {
        line
    };
    let hc = button::high_contrast(pal, style.high_contrast);
    for (i, ((tab, text), rect)) in segments.iter().zip(&text).zip(&mut rects).enumerate() {
        *rect = in_row(*rect, r);
        if rect.w <= 0.0 {
            continue;
        }
        let look = ChoiceLook {
            disabled: tab.is_disabled(),
            hovered: state.hovered == Some(i),
            pressed: state.pressed == Some(i),
            focused: state.focused == Some(i),
            high_contrast: hc,
        };
        let selected =
            state.selected == Some(i) && (!look.disabled || style.shape == TabShape::Pills);
        let feedback = if hc || look.disabled || style.press == surface::PressStyle::None {
            None
        } else {
            let pointer = if look.pressed {
                surface::State::Pressed
            } else if look.hovered {
                surface::State::Hovered
            } else {
                surface::State::Rest
            };
            Some(if let Some((anim, id)) = &mut anim {
                style
                    .press
                    .animate(anim, id.with(i), pointer, style.motion, false)
            } else {
                style.press.pose(pointer, style.motion, false)
            })
        };
        let (posed, face, ink) = if style.shape == TabShape::Pills {
            chip::choice_surface(
                p,
                pal,
                *rect,
                look,
                chip::ChoiceStyle {
                    selected,
                    finish: style.finish,
                    feedback,
                    ..Default::default()
                },
                false,
                Some(r),
            )
        } else {
            let clip = p.clip(r);
            let radius = style.radius.unwrap_or(5.0);
            let fill = if look.disabled || feedback.is_some() {
                None
            } else if look.pressed {
                Some(pal.press)
            } else if look.hovered && !selected {
                Some(pal.hover)
            } else {
                None
            };
            let pose = feedback.unwrap_or_default();
            surface::Surface {
                radius,
                fill,
                ..Default::default()
            }
            .draw(p, pal, rect.inset(1.0), pose);
            if look.focused && !look.disabled {
                draw_ring(p, pal, rect.inset(3.0), (radius - 1.0).max(0.0));
            }
            p.restore(clip);
            (pose.rect(*rect), Face::Ui, look.ink(pal))
        };
        if rect.h >= LABEL_LINE_H {
            let scale = feedback.map_or(1.0, surface::Pose::scale);
            let pill = if look.disabled && !(selected && hc) {
                (pal.popup_line, ink)
            } else if selected && style.shape == TabShape::Underline {
                (pal.accent, pal.on_accent)
            } else if selected {
                (pal.on_accent, pal.accent)
            } else {
                (pal.popup_line, ink)
            };
            let clip = p.clip(r);
            let _ = p.clip(posed);
            draw_text(p, posed, tab.label(), text, ink, pill, (face, scale));
            p.restore(clip);
        }
    }
    if let Some(line) = line {
        let clip = p.clip(r);
        p.rbox(in_row(line, r), 2.0, pal.accent);
        p.restore(clip);
    }
    rects
}

/// Everything [`draw_tabs_styled`] may paint at any point in its motion, including pill
/// shadows. Repaint the old and new bounds after a resize or style change. An invalid
/// row gives an empty rectangle.
pub fn styled_tabs_damage(r: Rect, style: TabStyle) -> Rect {
    if !valid(r) {
        return Rect::default();
    }
    if style.shape == TabShape::Pills
        && style.finish == surface::Finish::SoftDepth
        && !style.high_contrast
    {
        surface::Surface {
            fill: Some([0; 3]),
            finish: style.finish,
            ..Default::default()
        }
        .damage(r)
    } else {
        r
    }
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
            draw_text(
                p,
                rect,
                tab.label(),
                text,
                ink,
                pill_colours,
                (Face::Ui, 1.0),
            );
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
    (face, scale): (Face, f32),
) {
    let gap = CONTENT_GAP * scale;
    let icon_size = ICON_SIZE * scale;
    let label_size = LABEL_SIZE * scale;
    let label_w = if (face, scale) == (Face::Ui, 1.0) {
        text.label_w
    } else {
        p.measure(face, label_size, label)
    };
    // The hit layout reserves the regular label's width. Keep the same hits when a pill
    // takes the semibold face and use some of its padding for the wider letters.
    let extra = (label_w - text.label_w * scale).max(0.0);
    let pad = (SEGMENT_PAD * scale - extra / 2.0).max(6.0 * scale);
    let room = tab.w - 2.0 * pad;
    let minimum = label_w.min(p.measure(face, label_size, "…"));
    if room <= 0.0 || room + WIDTH_EPSILON < minimum {
        return;
    }
    let pill = text
        .pill
        .as_ref()
        .filter(|(_, w)| minimum + gap + w * scale <= room + WIDTH_EPSILON);
    let pill_space = pill.map_or(0.0, |(_, w)| gap + w * scale);
    let mut x = tab.x + pad;
    let cy = tab.cy();
    if let Some(icon) = text
        .icon
        .filter(|_| minimum + pill_space + icon_size + gap <= room + WIDTH_EPSILON)
    {
        p.icon(icon, icon_size, x + icon_size / 2.0, cy, ink);
        x += icon_size + gap;
    }
    let label_room = tab.right() - pad - x - pill_space;
    let max = if label_w <= label_room + WIDTH_EPSILON {
        label_w
    } else {
        label_room
    };
    let label_w = p.text(face, label_size, x, cy, label, ink, max);
    if let Some((value, width)) = pill {
        let h = PILL_H * scale;
        let pill = Rect::new(x + label_w + gap, cy - h / 2.0, width * scale, h);
        p.rbox(pill, 9.0 * scale, pill_fill);
        p.text_ink_center(Face::Semibold, PILL_SIZE * scale, pill, value, pill_ink);
    }
}

#[cfg(test)]
#[path = "segments_underline_tests.rs"]
mod tests;

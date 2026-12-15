//! Free drawing functions for [`PathBar`]: they paint from a [`Layout`], a [`Palette`] and
//! caller-supplied [`DrawLook`] flags without caching geometry or reading a clock.

use std::time::Duration;

use crate::anim::{Animator, AsId};
use crate::controls::button::{self, Look as ButtonLook};
use crate::controls::field::{error_ink, focus_glow};
use crate::controls::icon_button;
use crate::focus::draw_ring;
use crate::gfx::{Face, Painter, Path, Rect, Rgb, mix};
use crate::glyph;
use crate::textfield::FieldColors;
use crate::theme::Palette;
use crate::tokens;

use super::layout::{Hit, Layout, sane};
use super::model::PathBar;
use super::popup::OpenPopup;
use super::{
    FocusTarget, ICON_GAP, MESSAGE_TEXT, MessageTone, SEGMENT_ICON, SEGMENT_PAD, SEGMENT_RADIUS,
    Separator,
};

/// The 10 vertices of [`glyph::STAR`] on its 16×16 grid, used to fill the star when starred.
const STAR_POINTS: [(f32, f32); 10] = [
    (8.0, 2.0),
    (9.5, 6.1),
    (13.9, 6.3),
    (10.5, 9.0),
    (11.6, 13.2),
    (8.0, 10.8),
    (4.4, 13.2),
    (5.5, 9.0),
    (2.1, 6.3),
    (6.5, 6.1),
];

/// Caller-supplied visual flags for [`draw_pathbar`].
///
/// Text size and corner radius come from [`PathBar::sizes`] so measurement, hit-testing and
/// drawing always use the same metrics (L2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawLook {
    /// The path bar (or its edit field) holds keyboard focus.
    pub focused: bool,
    /// Whether keyboard focus rings should be visible on focused breadcrumb controls
    /// (typically [`crate::focus::Focus::ring_visible`]).
    pub ring_visible: bool,
    /// The path bar is disabled: muted frame and faint inks.
    pub disabled: bool,
    /// High-contrast theme is active (also detected from the toolkit's built-in HC palettes).
    pub high_contrast: bool,
    /// Optional segment index highlighted as an active drag-and-drop target.
    pub drop_target: Option<usize>,
}

/// Draws the path bar (optional Up button, rounded frame, breadcrumb segments or inline edit
/// field, scroll overflow indicators, optional Star button, and any message line under the field).
///
/// Any open popup menu (chevron, overflow, completion list, or field edit menu) is drawn
/// separately and last with [`draw_pathbar_popup`].
pub fn draw_pathbar<K: Clone + PartialEq, M: Clone>(
    p: &mut Painter,
    pal: &Palette,
    layout: &Layout,
    bar: &mut PathBar<K, M>,
    look: DrawLook,
    caret_on: bool,
) {
    if !sane(layout.area) {
        return;
    }

    let hc = button::high_contrast(pal, look.high_contrast);
    let err_ink = error_ink(pal, hc);
    let radius = bar.frame_radius();
    let text_size = bar.text_size();
    let seg_radius = (radius - 1.5).clamp(2.0, SEGMENT_RADIUS.max(radius));
    let focus_target = bar.effective_focus(layout);

    // 1. Optional left Up button.
    if let Some(up) = layout.up_rect {
        let up_disabled = look.disabled || !bar.up_enabled();
        let up_look = ButtonLook {
            hovered: !up_disabled && bar.hover() == Hit::Up,
            pressed: !up_disabled && bar.shows_pressed_up(),
            focused: !up_disabled && look.ring_visible && focus_target == Some(FocusTarget::Up),
            disabled: up_disabled,
            high_contrast: hc,
            ..Default::default()
        };
        icon_button::draw(p, pal, up, glyph::ARROW_UP, up_look);
    }

    // 2. Outer bar frame (breadcrumbs or inline text field + optional Star).
    let r = layout.box_rect;
    if sane(r) {
        let has_error = bar.message().is_some_and(|(_, t)| t == MessageTone::Error);
        let edge = if look.disabled {
            pal.line
        } else if has_error {
            err_ink
        } else if bar.is_editing() && look.focused {
            pal.accent
        } else if hc {
            pal.line
        } else {
            tokens::legible(mix(pal.line, pal.text, 0.3), pal.field, 3.0)
        };
        p.frame(r, radius, pal.field, edge);

        if bar.is_editing() && look.focused && !look.disabled {
            focus_glow(p, r, edge, hc);
        }

        if bar.is_editing() {
            let colors = FieldColors {
                text: if look.disabled { pal.faint } else { pal.text },
                placeholder: if look.disabled { pal.faint } else { pal.muted },
                selection: pal.selection,
                caret: if look.disabled { pal.faint } else { pal.text },
            };
            let focused = look.focused && !look.disabled;
            let placeholder = bar.placeholder().to_string();
            if hc && !look.disabled {
                let hp = tokens::highlight_pair(pal, true);
                bar.field_mut().draw_highlighted(
                    p,
                    layout.text_rect,
                    Face::Ui,
                    text_size,
                    &colors,
                    hp,
                    &placeholder,
                    focused,
                    caret_on,
                );
            } else {
                bar.field_mut().draw(
                    p,
                    layout.text_rect,
                    Face::Ui,
                    text_size,
                    &colors,
                    &placeholder,
                    focused,
                    caret_on,
                );
            }
        } else if sane(layout.strip_rect) {
            // M8: Leading/trailing scroll overflow indicators sit in their own reserved slots
            // outside `scroll_view_rect`, so clipped segments never paint under them.
            if let Some(sl) = layout.scroll_left_rect {
                draw_scroll_indicator(
                    p,
                    pal,
                    sl,
                    true,
                    !look.disabled && bar.hover() == Hit::ScrollLeft,
                    !look.disabled && bar.shows_pressed_scroll_left(),
                    !look.disabled
                        && look.ring_visible
                        && focus_target == Some(FocusTarget::ScrollLeft),
                    look.disabled,
                    hc,
                    seg_radius,
                );
            }
            if sane(layout.scroll_view_rect) {
                let clip_r = Rect::new(
                    layout.scroll_view_rect.x,
                    layout.box_rect.y,
                    layout.scroll_view_rect.w,
                    layout.box_rect.h,
                );
                let prev_clip = p.clip(clip_r);
                draw_breadcrumbs(
                    p,
                    pal,
                    layout,
                    bar,
                    look,
                    focus_target,
                    hc,
                    text_size,
                    seg_radius,
                );
                p.restore(prev_clip);
            }
            if let Some(sr) = layout.scroll_right_rect {
                draw_scroll_indicator(
                    p,
                    pal,
                    sr,
                    false,
                    !look.disabled && bar.hover() == Hit::ScrollRight,
                    !look.disabled && bar.shows_pressed_scroll_right(),
                    !look.disabled
                        && look.ring_visible
                        && focus_target == Some(FocusTarget::ScrollRight),
                    look.disabled,
                    hc,
                    seg_radius,
                );
            }
        }

        // 3. Optional right Star toggle button.
        if let Some(star) = layout.star_rect {
            draw_star(p, pal, star, bar, look, focus_target, hc);
        }
    }

    // 4. Optional message line under the field.
    if let (Some(msg_rect), Some((message, tone))) = (layout.message_rect, bar.message()) {
        let (icon, ink) = match tone {
            MessageTone::Error => (glyph::WARN, err_ink),
            MessageTone::Info => (
                glyph::INFO,
                if look.disabled { pal.faint } else { pal.muted },
            ),
        };
        let cy = msg_rect.cy();
        p.icon(icon, 12.0, msg_rect.x + 7.0, cy, ink);
        p.text(
            Face::Ui,
            MESSAGE_TEXT,
            msg_rect.x + 17.0,
            cy,
            message,
            ink,
            (msg_rect.w - 17.0).max(0.0),
        );
    }
}

/// [`draw_pathbar`] with a caret that blinks at the system's rate when in edit mode, matching
/// [`crate::controls::field::draw_blinking`].
#[allow(clippy::too_many_arguments)]
pub fn draw_pathbar_blinking<K: Clone + PartialEq, M: Clone>(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    blink: Option<Duration>,
    layout: &Layout,
    bar: &mut PathBar<K, M>,
    look: DrawLook,
) {
    let active = bar.is_editing() && look.focused && !look.disabled;
    let caret_on = bar.field_mut().blink_caret(anim, id, blink, active);
    draw_pathbar(p, pal, layout, bar, look, caret_on);
}

/// Draws any open popup of `bar` (chevron menu, overflow menu, completion list, or edit field
/// context menu) inside `area` (typically the window rectangle). Call this last so popups paint
/// over the rest of the window.
///
/// This function never mutates semantic model state (`reconcile` is an explicit model step called
/// after `layout` and on input, M6); a popup whose anchor is absent from `layout`, or a
/// completion popup while the edit context menu is open (M2), is simply not drawn.
pub fn draw_pathbar_popup<K: Clone + PartialEq, M: Clone>(
    p: &mut Painter,
    pal: &Palette,
    layout: &Layout,
    bar: &mut PathBar<K, M>,
    area: Rect,
) {
    if bar.sync_popup_anchor(layout) {
        match &mut bar.popup {
            Some(OpenPopup::Chevron { menu, .. }) => menu.draw_in(p, pal, area),
            Some(OpenPopup::Overflow { menu, .. }) => menu.draw_in(p, pal, area),
            Some(OpenPopup::Completions { menu }) => menu.draw_in(p, pal, area),
            None => {}
        }
    }
    if bar.is_editing() {
        bar.field_input_mut().draw_menu(p, pal, area);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_scroll_indicator(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    leading: bool,
    hovered: bool,
    pressed: bool,
    focused: bool,
    disabled: bool,
    hc: bool,
    radius: f32,
) {
    let btn = if leading {
        Rect::new(r.x, r.y, (r.w - 3.0).max(0.0), r.h)
    } else {
        Rect::new(r.x + 3.0, r.y, (r.w - 3.0).max(0.0), r.h)
    };
    if !disabled && btn.w >= 1.0 {
        if pressed {
            p.rbox(btn, radius, if hc { pal.accent } else { pal.press });
        } else if hovered {
            p.rbox(btn, radius, pal.hover);
        }
    }
    // High-contrast-visible hairline with 2px breathing room before the clipped breadcrumb strip.
    let divider_x = if leading { r.right() - 2.0 } else { r.x + 1.0 };
    let divider_h = (r.h - 6.0).max(1.0);
    p.fill(
        Rect::new(divider_x, r.cy() - divider_h / 2.0, 1.0, divider_h),
        if hc { pal.text } else { pal.line },
    );
    // L2: Stronger resting chevron (12 px, legible ink) so scroll overflow is unmistakable.
    let ink = if disabled {
        pal.faint
    } else if pressed && hc {
        pal.on_accent
    } else if hovered || pressed || hc {
        pal.text
    } else {
        tokens::legible(mix(pal.muted, pal.text, 0.35), pal.field, 4.5)
    };
    let cx = btn.cx();
    let cy = btn.cy();
    if leading {
        p.icon_rotated(glyph::RIGHT, 12.0, cx, cy, 180.0, ink);
    } else {
        p.icon(glyph::RIGHT, 12.0, cx, cy, ink);
    }
    if focused && sane(btn) {
        draw_ring(p, pal, btn.inset(2.0), (radius - 1.5).max(1.5));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_breadcrumbs<K: Clone + PartialEq, M: Clone>(
    p: &mut Painter,
    pal: &Palette,
    layout: &Layout,
    bar: &PathBar<K, M>,
    look: DrawLook,
    focus_target: Option<FocusTarget>,
    hc: bool,
    text_size: f32,
    seg_radius: f32,
) {
    let n = bar.segments().len();

    // Overflow "…" button and its separator.
    if let Some(ov) = layout.overflow_rect {
        let open = bar.is_overflow_open();
        let hovered = !look.disabled && bar.hover() == Hit::Overflow;
        let focused =
            !look.disabled && look.ring_visible && focus_target == Some(FocusTarget::Overflow);
        if !look.disabled {
            if open {
                p.rbox(ov, seg_radius, if hc { pal.accent } else { pal.press });
            } else if hovered {
                p.rbox(ov, seg_radius, pal.hover);
            }
        }
        let ink = if look.disabled {
            pal.faint
        } else if open && hc {
            pal.on_accent
        } else {
            pal.text
        };
        p.icon(glyph::MORE, 14.0, ov.cx(), ov.cy(), ink);
        if focused {
            draw_ring(p, pal, ov.inset(2.0), (seg_radius - 1.5).max(1.5));
        }
        if let Some(sep_r) = layout.overflow_sep_rect {
            draw_passive_separator(p, pal, sep_r, bar.separator(), look.disabled, text_size);
        }
    }

    // Visible segments + their chevrons or passive separators.
    for seg_l in layout.visible_segments() {
        let Some(seg) = bar.segments().get(seg_l.index) else {
            continue;
        };
        let idx = seg_l.index;
        let is_last = idx + 1 == n;
        let r = seg_l.draw_rect;
        let is_drop = !look.disabled && look.drop_target == Some(idx);
        let pressed = !look.disabled && bar.shows_pressed_segment(idx);
        let hovered = !look.disabled && bar.hover() == Hit::Segment(idx);
        let focused =
            !look.disabled && look.ring_visible && focus_target == Some(FocusTarget::Segment(idx));

        if is_drop {
            p.rbox_a(r, seg_radius, pal.accent, 0.14);
            p.frame_dashed(r, seg_radius, 1.5, 4.0, 3.0, pal.accent);
        } else if pressed {
            p.rbox(r, seg_radius, if hc { pal.accent } else { pal.press });
        } else if hovered {
            p.rbox(r, seg_radius, pal.hover);
        }

        let ink = if look.disabled {
            pal.faint
        } else if pressed && hc {
            pal.on_accent
        } else {
            pal.text
        };
        let face = if is_last { Face::Semibold } else { Face::Ui };

        let mut tx = r.x + SEGMENT_PAD;
        if let Some(icon) = seg.icon {
            let icon_ink = if look.disabled {
                pal.faint
            } else if pressed && hc {
                pal.on_accent
            } else {
                pal.muted
            };
            p.icon(
                icon,
                SEGMENT_ICON,
                tx + SEGMENT_ICON / 2.0,
                r.cy(),
                icon_ink,
            );
            tx += SEGMENT_ICON + ICON_GAP;
        }
        let max_text_w = (r.right() - SEGMENT_PAD - tx).max(0.0);
        if max_text_w > 0.0 && !seg.label.is_empty() {
            if seg_l.elided {
                let shown = p.elide(face, text_size, &seg.label, max_text_w);
                p.text(face, text_size, tx, r.cy(), &shown, ink, max_text_w);
            } else {
                p.text(face, text_size, tx, r.cy(), &seg.label, ink, max_text_w);
            }
        }
        if focused {
            draw_ring(p, pal, r.inset(2.0), (seg_radius - 1.5).max(1.5));
        }

        // Clickable chevron button.
        if let Some(ch) = seg_l.chevron_draw_rect {
            let open = bar.open_chevron_index() == Some(idx);
            let ch_hovered = !look.disabled && bar.hover() == Hit::Chevron(idx);
            if !look.disabled {
                if open {
                    p.rbox(ch, seg_radius, if hc { pal.accent } else { pal.press });
                } else if ch_hovered {
                    p.rbox(ch, seg_radius, pal.hover);
                }
            }
            let ch_ink = if look.disabled {
                pal.faint
            } else if open && hc {
                pal.on_accent
            } else if open || ch_hovered {
                pal.text
            } else {
                pal.muted
            };
            let glyph_path = if open { glyph::DOWN } else { glyph::RIGHT };
            p.icon(glyph_path, 10.0, ch.cx(), ch.cy(), ch_ink);
        }

        // Passive separator.
        if let Some(sep_r) = seg_l.separator_rect {
            draw_passive_separator(p, pal, sep_r, bar.separator(), look.disabled, text_size);
        }
    }
}

fn draw_passive_separator(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    sep: Separator,
    disabled: bool,
    text_size: f32,
) {
    let ink = if disabled { pal.faint } else { pal.muted };
    match sep {
        Separator::Slash => p.text_center(Face::Ui, text_size, r, "/", ink),
        Separator::Backslash => p.text_center(Face::Ui, text_size, r, "\\", ink),
        Separator::Arrow | Separator::Chevron => {
            p.icon(glyph::RIGHT, 10.0, r.cx(), r.cy(), ink);
        }
    }
}

fn draw_star<K: Clone + PartialEq, M: Clone>(
    p: &mut Painter,
    pal: &Palette,
    star: Rect,
    bar: &PathBar<K, M>,
    look: DrawLook,
    focus_target: Option<FocusTarget>,
    hc: bool,
) {
    let fill = star.inset(3.0);
    let pressed = !look.disabled && bar.shows_pressed_star();
    let hovered = !look.disabled && bar.hover() == Hit::Star;
    let focused = !look.disabled && look.ring_visible && focus_target == Some(FocusTarget::Star);
    if !look.disabled && sane(fill) {
        if pressed {
            p.rbox(fill, 3.0, if hc { pal.accent } else { pal.press });
        } else if hovered {
            p.rbox(fill, 3.0, pal.hover);
        }
    }
    let size = 14.0f32;
    let (cx, cy) = (star.cx(), star.cy());
    if bar.is_starred() {
        let ink = if look.disabled {
            pal.faint
        } else if pressed && hc {
            pal.on_accent
        } else {
            pal.accent
        };
        let scale = size / glyph::GRID;
        let ox = cx - size / 2.0;
        let oy = cy - size / 2.0;
        let pts: [(f32, f32); 10] = STAR_POINTS.map(|(x, y)| (ox + x * scale, oy + y * scale));
        p.fill_path(&Path::polygon(&pts), ink, 1.0);
        p.icon(glyph::STAR, size, cx, cy, ink);
    } else {
        let ink: Rgb = if look.disabled {
            pal.faint
        } else if pressed && hc {
            pal.on_accent
        } else if hovered || pressed {
            pal.text
        } else {
            pal.muted
        };
        p.icon(glyph::STAR, size, cx, cy, ink);
    }
    if focused && sane(fill) {
        draw_ring(p, pal, fill, 3.0);
    }
}

//! The opt-in tick shape and drawn stroke. The caller supplies the value and the box.
//! This module keeps neither the pointer capture nor the focus.

use super::{Tick, draw_tick_state, mixed_bar};
use crate::anim::{Animator, Id, Motion};
use crate::controls::{button, checkbox::State, sane, surface};
use crate::gfx::{ControlStroke, Painter, Path, Rect, Rgb, mix};
use crate::theme::Palette;

/// The outline of an opt-in tick box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TickShape {
    /// The original tick box and glyph.
    #[default]
    Toolkit,
    /// A square-sided box with corners of the given logical radius. Zero gives sharp corners.
    Square(f32),
    /// A circular tick box when set in a square.
    Round,
}

/// The appearance of the empty box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TickWell {
    /// A 1.5 logical pixel outline over the surrounding surface.
    #[default]
    Outlined,
    /// A quiet fill with no resting outline.
    SoftFilled,
}

/// A tick's shape, empty well, finish and motion. The default uses the existing tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TickStyle {
    /// Choose a drawn tick with `Square` or `Round`.
    pub shape: TickShape,
    /// The face when unchecked.
    pub well: TickWell,
    /// Soft depth adds the inner top light to the accent face.
    pub finish: surface::Finish,
    /// How quickly the mark draws in when a value changes.
    pub motion: surface::MotionStyle,
    /// Press-in shrinks the box to 90%. The other press styles leave the box still.
    pub press: surface::PressStyle,
    /// The caller is drawing an active press on the tick box.
    pub pressed: bool,
    /// Set when drawing with a system high-contrast palette.
    pub high_contrast: bool,
}

/// Draws a rounded or square tick box. With an animator and a stable ID its check and
/// mixed bar draw along their strokes. Without an animator and under reduced motion it
/// draws the current state in full. A box first seen also appears in its current state.
/// The caller gives the hit rectangle separately. Invalid or empty boxes draw nothing.
#[allow(clippy::too_many_arguments)] // separate widget state, style, and optional animation
pub fn draw_tick_styled(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    state: State,
    tick: Tick,
    style: TickStyle,
    mut anim: Option<(&mut Animator, Id)>,
) {
    if !sane(r) {
        return;
    }
    let radius = match style.shape {
        TickShape::Toolkit => return draw_tick_state(p, pal, r, state, tick),
        TickShape::Round => r.w.min(r.h) / 2.0,
        TickShape::Square(radius) if radius.is_finite() => radius.clamp(0.0, r.w.min(r.h) / 2.0),
        TickShape::Square(_) => 0.0,
    };
    let hc = button::high_contrast(pal, style.high_contrast);
    let pose = if tick.enabled && !hc {
        style.press.indicator_pose(
            style.pressed,
            style.motion,
            anim.as_mut().map(|(anim, id)| (&mut **anim, *id)),
        )
    } else {
        surface::Pose::default()
    };
    let settled_size = !tick.enabled
        || hc
        || anim.as_ref().is_none_or(|(anim, _)| !anim.animates())
        || pose.scale()
            == style
                .press
                .indicator_pose(style.pressed, style.motion, None)
                .scale();
    let r = pose.rect(r);
    let radius = radius * pose.scale();
    let target = match state {
        State::Unchecked => (0.0, 0.0),
        State::Checked => (1.0, 0.0),
        State::Mixed => (0.0, 1.0),
    };
    let (checked, mixed) = if let Some((anim, id)) = anim {
        let timing = if tick.enabled && !hc {
            style.motion.fade()
        } else {
            Motion::SNAP
        };
        anim.value(id.with("tick stroke"), target, timing)
    } else {
        target
    };
    let settled = settled_size && (checked, mixed) == target;
    let coverage = (checked + mixed).clamp(0.0, 1.0);
    let clip = p.clip(r);
    if coverage < 1.0 {
        if style.well == TickWell::SoftFilled && !hc && !(tick.enabled && tick.focused) {
            p.rbox(r, radius, pal.hover);
        } else {
            let edge = if !tick.enabled || hc {
                pal.line
            } else if tick.focused {
                pal.accent
            } else {
                pal.muted
            };
            let width = if hc { p.px() } else { 1.5 };
            let outline = r.inset(width / 2.0);
            if outline.w > 0.0 && outline.h > 0.0 {
                let radius = (radius - width / 2.0).max(0.0);
                let path = |r| crate::focus::rounded_rect(r, radius);
                if settled {
                    p.stroke_control_path(
                        (ControlStroke::TickOutline, radius),
                        outline,
                        width,
                        edge,
                        1.0,
                        path,
                    );
                } else {
                    p.stroke_path(&path(outline), width, edge, 1.0);
                }
            }
        }
    }
    if coverage > 0.0 {
        let fill = if tick.enabled {
            pal.accent
        } else {
            mix(pal.field, pal.accent, 0.4)
        };
        p.rbox_a(r, radius, fill, coverage);
        if tick.enabled && tick.focused {
            p.outline(r.inset(1.0), (radius - 1.0).max(0.0), pal.on_accent);
        }
        if tick.enabled && !hc && style.finish == surface::Finish::SoftDepth {
            surface::top_light_with_cache(
                p,
                r.inset(1.5),
                radius - 1.5,
                [255; 3],
                coverage * surface::Depth::Selected.top_alpha(pal.dark),
                settled,
            );
        }
        let ink = if tick.enabled {
            pal.on_accent
        } else {
            pal.faint
        };
        draw_mark(p, r, ink, checked, mixed, settled);
    }
    p.restore(clip);
}

fn draw_mark(p: &mut Painter, r: Rect, ink: Rgb, checked: f32, mixed: f32, settled: bool) {
    let k = r.w.min(r.h) / 18.0;
    if checked > 0.0 {
        let path = |r| check_path(r, k, checked);
        if settled {
            p.stroke_control_path((ControlStroke::CheckMark, 0.0), r, 2.2 * k, ink, 1.0, path);
        } else {
            p.stroke_path(&path(r), 2.2 * k, ink, 1.0);
        }
    }
    if mixed > 0.0 {
        let bar = mixed_bar(r);
        let w = (16.0 * k * mixed).min(bar.w);
        p.rbox(Rect::new(bar.x, bar.y, w, bar.h), k, ink);
    }
}

fn check_path(r: Rect, k: f32, checked: f32) -> Path {
    let point = |x: f32, y: f32| (r.cx() + (x - 6.0) * k, r.cy() + (y - 6.0) * k);
    let from = point(2.5, 6.2);
    let elbow = point(5.0, 8.6);
    let end = point(9.6, 3.6);
    let first = (elbow.0 - from.0).hypot(elbow.1 - from.1);
    let second = (end.0 - elbow.0).hypot(end.1 - elbow.1);
    let distance = 16.0 * k * checked;
    let mut path = Path::new().move_to(from.0, from.1);
    let (a, b, t) = if distance > first {
        path = path.line_to(elbow.0, elbow.1);
        (elbow, end, (distance - first) / second)
    } else {
        (from, elbow, distance / first)
    };
    let t = t.min(1.0);
    path.line_to(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::{Clock, ManualClock};
    use crate::gfx::Gfx;
    use crate::theme::{DARK, LIGHT};
    use mdshared_text::Bitmap;

    #[test]
    fn scrolling_ticks_reuse_a_few_masks_across_rows_and_inks() {
        for scale in [1.0, 1.5] {
            let mut gfx = Gfx::new();
            let mut bmp = Bitmap::new(48, 254);
            let style = TickStyle {
                shape: TickShape::Round,
                finish: surface::Finish::SoftDepth,
                ..TickStyle::default()
            };
            for frame in 0..300 {
                let phase = if frame % 2 == 0 { 0.2 } else { 0.7 };
                let scroll = (3.0 * frame as f32 + phase) / scale;
                let first = (scroll / 24.0).ceil() as usize;
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                for row in first..first + 6 {
                    let tint = [(frame + row * 37) as u8, 30, 90];
                    let pal = Palette {
                        muted: tint,
                        on_accent: tint,
                        ..LIGHT
                    };
                    let state = if row % 2 == 0 {
                        State::Unchecked
                    } else {
                        State::Checked
                    };
                    let r = Rect::new(8.0, row as f32 * 24.0 - scroll, 18.0, 18.0);
                    draw_tick_styled(&mut p, &pal, r, state, Tick::new(true), style, None);
                }
            }
            // Two fractional offsets each for the outline, check mark and top light.
            assert_eq!(gfx.cached_control_strokes(), 6, "scale {scale}");
        }
    }

    #[test]
    fn an_unchecked_tick_smaller_than_its_stroke_has_no_outline() {
        for (pal, scale) in [(&LIGHT, 1.0), (&DARK, 1.5)] {
            let mut gfx = Gfx::new();
            let mut bmp = Bitmap::new(48, 48);
            bmp.clear(pal.page);
            let blank = bmp.pixels.clone();
            for (w, h) in [(1.25, 18.0), (18.0, 1.25), (1.5, 18.0)] {
                draw_tick_styled(
                    &mut Painter::new(&mut bmp, &mut gfx, scale),
                    pal,
                    Rect::new(8.0, 8.0, w, h),
                    State::Unchecked,
                    Tick::new(true),
                    TickStyle {
                        shape: TickShape::Round,
                        ..TickStyle::default()
                    },
                    None,
                );
            }
            assert!(bmp.pixels == blank);
            assert_eq!(gfx.cached_control_strokes(), 0);
        }
    }

    #[test]
    fn settled_ticks_reuse_masks_and_partial_check_and_press_frames_leave_the_cache_alone() {
        let r = Rect::new(10.0, 10.0, 18.0, 18.0);
        let tick = Tick::new(true).with_focus();
        let style = TickStyle {
            shape: TickShape::Round,
            finish: surface::Finish::SoftDepth,
            motion: surface::MotionStyle::Subtle,
            press: surface::PressStyle::PressIn,
            ..TickStyle::default()
        };
        for pal in [&LIGHT, &DARK] {
            for scale in [1.0, 1.5] {
                let clock = ManualClock::new();
                let mut anim = Animator::new();
                anim.set_max_step(std::time::Duration::from_secs(1));
                let mut gfx = Gfx::new();
                let mut bmp = Bitmap::new(64, 64);
                let mut frame = |ms, state, pressed| {
                    clock.advance_ms(ms);
                    anim.begin_frame(clock.now());
                    bmp.clear(pal.page);
                    draw_tick_styled(
                        &mut Painter::new(&mut bmp, &mut gfx, scale),
                        pal,
                        r,
                        state,
                        tick,
                        TickStyle { pressed, ..style },
                        Some((&mut anim, Id::new("tick"))),
                    );
                    anim.end_frame();
                    (gfx.cached_control_strokes(), bmp.pixels.clone())
                };

                let empty = frame(0, State::Unchecked, false);
                assert_eq!(empty.0, 1);
                assert!(frame(16, State::Unchecked, false) == empty);
                frame(0, State::Checked, false);
                let partial = frame(24, State::Checked, false);
                assert_eq!(partial.0, 1);
                assert!(partial.1 != empty.1);
                let checked = frame(250, State::Checked, false);
                assert_eq!(checked.0, 3);
                assert!(checked.1 != partial.1);
                assert!(frame(16, State::Checked, false) == checked);
                frame(0, State::Checked, true);
                let shrinking = frame(30, State::Checked, true);
                assert_eq!(shrinking.0, checked.0);
                assert!(shrinking.1 != checked.1);
                let pressed = frame(250, State::Checked, true);
                assert_eq!(pressed.0, 5);
                assert!(frame(16, State::Checked, true) == pressed);

                gfx.release_caches();
                assert_eq!(gfx.cached_control_strokes(), 0);
                bmp.clear(pal.page);
                draw_tick_styled(
                    &mut Painter::new(&mut bmp, &mut gfx, scale),
                    pal,
                    r,
                    State::Checked,
                    tick,
                    style,
                    None,
                );
                assert!(bmp.pixels == checked.1);
            }
        }
    }
}

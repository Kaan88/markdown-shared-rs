//! The opt-in tick shape and drawn stroke. The caller supplies the value and the box.
//! This module keeps neither the pointer capture nor the focus.

use super::{Tick, draw_tick_state, mixed_bar};
use crate::anim::{Animator, Id, Motion};
use crate::controls::{button, checkbox::State, sane, surface};
use crate::gfx::{Painter, Path, Rect, Rgb, mix};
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
            p.stroke_path(
                &crate::focus::rounded_rect(outline, (radius - width / 2.0).max(0.0)),
                width,
                edge,
                1.0,
            );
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
            surface::top_light(
                p,
                r.inset(1.5),
                radius - 1.5,
                [255; 3],
                coverage * surface::Depth::Selected.top_alpha(pal.dark),
            );
        }
        let ink = if tick.enabled {
            pal.on_accent
        } else {
            pal.faint
        };
        draw_mark(p, r, ink, checked, mixed);
    }
    p.restore(clip);
}

fn draw_mark(p: &mut Painter, r: Rect, ink: Rgb, checked: f32, mixed: f32) {
    let k = r.w.min(r.h) / 18.0;
    let point = |x: f32, y: f32| (r.cx() + (x - 6.0) * k, r.cy() + (y - 6.0) * k);
    if checked > 0.0 {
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
        path = path.line_to(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        p.stroke_path(&path, 2.2 * k, ink, 1.0);
    }
    if mixed > 0.0 {
        let bar = mixed_bar(r);
        let w = (16.0 * k * mixed).min(bar.w);
        p.rbox(Rect::new(bar.x, bar.y, w, bar.h), k, ink);
    }
}

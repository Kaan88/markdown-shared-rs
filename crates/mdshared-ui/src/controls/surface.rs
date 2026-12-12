//! The face of a card, row or control, with optional top light, depth and press feedback.
//! The caller supplies the rectangle, colours, pointer state and frame time. It keeps the
//! original rectangle for hits and draws its content in the returned rectangle and scale.
//! Deliberately not here are input capture, window backdrops and application theme presets.
//!
//! The light and dark specimen is made by
//! `cargo test -p mdshared-ui theme_styles_sheet -- --ignored`.

use crate::anim::{Animator, AsId, Easing, Id, Motion};
use crate::gfx::{ControlStroke, Painter, Path, Rect, Rgb, Shade, mix};
use crate::theme::Palette;

const PRESS_BEZIER_Y2: f32 = 1.35;
const MIN_PRESS_TARGET: f32 = 0.9;
const MAX_LIFT: f32 = 2.0;
// A Bezier stays inside its control points. Bound the excess after repeated reversals by
// solving excess = (target_range + excess) * (max_easing - 1).
const SCALE_EXCESS: f32 =
    (1.0 - MIN_PRESS_TARGET) * (PRESS_BEZIER_Y2 - 1.0) / (2.0 - PRESS_BEZIER_Y2);

/// Motion for a theme that opts in. Use `None` when the desktop asks for reduced motion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MotionStyle {
    /// Snap to the new state and keep pressed content in place.
    #[default]
    None,
    /// A short transition with restrained movement.
    Subtle,
    /// A longer transition with more travel and a small overshoot.
    Lively,
}

impl MotionStyle {
    /// The transition shared by a switch, sliding tab line and popup reveal. A caller can
    /// pass it directly to an animator. `None` finishes on the current frame.
    pub const fn transition(self) -> Motion {
        match self {
            Self::None => Motion::SNAP,
            Self::Subtle => Motion::tween_ms(160, Easing::bezier(0.2, 0.8, 0.2, 1.0)),
            Self::Lively => Motion::tween_ms(340, Easing::bezier(0.3, 1.55, 0.5, 1.0)),
        }
    }

    /// The opacity transition for a popup, sharing the travel's duration with a curve
    /// that stays between zero and one.
    pub const fn fade(self) -> Motion {
        match self {
            Self::None => Motion::SNAP,
            Self::Subtle => Motion::tween_ms(160, Easing::EASE),
            Self::Lively => Motion::tween_ms(340, Easing::EASE),
        }
    }
}

/// Which pointer feedback a surface takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PressStyle {
    /// No change on hover or press.
    #[default]
    None,
    /// Lift on hover and sink on press, with a light and a dark wash respectively.
    LiftAndSink,
    /// A stronger wash and a deeper scale on press, with a small overshoot.
    PressIn,
    /// A clear light or dark wash, with stationary content.
    ClearFade,
    /// A faint wash with stationary content, shown at once.
    Faint,
}

/// What a surface is showing. Disabled controls should use `Rest`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// No pointer feedback.
    #[default]
    Rest,
    /// The pointer is over the control.
    Hovered,
    /// The press is showing, including when a control holds a menu open.
    Pressed,
}

/// The finish of a surface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Finish {
    /// A face by itself.
    #[default]
    Flat,
    /// A soft drop shadow and a light that follows the top edge.
    SoftDepth,
}

/// The surface that casts the shadow. The primary action takes the accent as its shadow ink.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Depth {
    /// A small control such as a button or a chip.
    #[default]
    Control,
    /// A selected chip, with a brighter inner light.
    Selected,
    /// The view's primary action.
    Primary,
    /// A panel or card.
    Card,
    /// A menu, dialog or other floating panel.
    Popup,
    /// An individually raised row.
    Row,
}

/// Colours and geometry of an opt-in surface. The default draws no face, edge, light or shadow.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Surface {
    /// Logical corner radius. Negative and non-finite values are square.
    pub radius: f32,
    /// Face colour, or `None` for a transparent surface.
    pub fill: Option<Rgb>,
    /// The frame's colour, when the surface has a face.
    pub edge: Option<Rgb>,
    /// Whether there is a shadow and a top light.
    pub finish: Finish,
    /// Which shadow to cast with soft depth.
    pub depth: Depth,
}

/// A surface's sampled feedback. Keep its motion on the painting side of the control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    // Amount of the palette's pointer wash, followed by the black press wash.
    wash: (f32, f32),
    travel: (f32, f32),
    shadow: (f32, f32),
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            wash: (0.0, 0.0),
            travel: (0.0, 1.0),
            shadow: (0.0, 0.0),
        }
    }
}

impl Pose {
    /// The visual rectangle, scaled around its centre and moved vertically. Pointer and
    /// accessibility rectangles stay at their original positions.
    pub fn rect(self, r: Rect) -> Rect {
        let (dy, scale) = self.travel;
        if scale == 1.0 {
            return Rect::new(r.x, r.y + dy, r.w, r.h);
        }
        let (w, h) = (r.w * scale, r.h * scale);
        Rect::new(r.cx() - w / 2.0, r.cy() - h / 2.0 + dy, w, h)
    }

    /// The scale of text, icons and corner radii within the visual rectangle.
    pub fn scale(self) -> f32 {
        self.travel.1
    }
}

impl PressStyle {
    fn timing(self) -> (u64, Easing) {
        match self {
            Self::LiftAndSink => (140, Easing::bezier(0.2, 0.8, 0.2, 1.0)),
            Self::PressIn => (130, Easing::bezier(0.2, 0.9, 0.3, PRESS_BEZIER_Y2)),
            Self::ClearFade => (90, Easing::EASE),
            Self::None | Self::Faint => (0, Easing::Linear),
        }
    }

    /// The exact settled pose for a state. Primary actions use a slightly stronger wash.
    pub fn pose(self, state: State, motion: MotionStyle, primary: bool) -> Pose {
        use PressStyle::{ClearFade, Faint, LiftAndSink, PressIn};
        use State::{Hovered, Pressed};
        let (mut wash, (dy, scale)) = match (self, state) {
            (LiftAndSink, Hovered) => ((0.10, 0.0), (-1.0, 1.0)),
            (LiftAndSink, Pressed) => ((0.0, 0.20), (1.0, 0.98)),
            (PressIn, Hovered) | (ClearFade, Hovered) => ((0.13, 0.0), (0.0, 1.0)),
            (PressIn, Pressed) => ((0.0, 0.22), (0.0, 0.95)),
            (ClearFade, Pressed) => ((0.0, 0.22), (0.0, 1.0)),
            (Faint, Hovered) => ((0.07, 0.0), (0.0, 1.0)),
            (Faint, Pressed) => ((0.12, 0.0), (0.0, 1.0)),
            _ => return Pose::default(),
        };
        if primary && self != Faint {
            wash = if state == Hovered {
                (0.16, 0.0)
            } else {
                (0.0, 0.26)
            };
        }
        let travel = match motion {
            MotionStyle::None => (0.0, 1.0),
            MotionStyle::Subtle => (dy, scale),
            MotionStyle::Lively => (dy * MAX_LIFT, (2.0_f32 * scale - 1.0).max(MIN_PRESS_TARGET)),
        };
        let shadow = (
            f32::from(self == LiftAndSink && state == Hovered),
            f32::from(self == LiftAndSink && state == Pressed),
        );
        Pose {
            wash,
            travel,
            shadow,
        }
    }

    /// Samples the feedback for a stable control `id`. A first-seen control is already at
    /// rest in its state. The animator supplies the clock and schedules only moving frames.
    /// Reduced motion shows the wash and depth change immediately, with stationary content.
    pub fn animate(
        self,
        anim: &mut Animator,
        id: impl AsId,
        state: State,
        motion: MotionStyle,
        primary: bool,
    ) -> Pose {
        let id = Id::new(id).with("surface press");
        let motion = if anim.animates() {
            motion
        } else {
            MotionStyle::None
        };
        let target = self.pose(state, motion, primary);
        let (ms, curve) = self.timing();
        let ms = match motion {
            MotionStyle::None => 0,
            MotionStyle::Subtle => ms,
            MotionStyle::Lively => ms * 11 / 7,
        };
        let fade = Motion::tween_ms(ms, Easing::EASE);
        Pose {
            wash: anim.value(id.with("wash"), target.wash, fade),
            travel: anim.value(
                id.with("travel"),
                target.travel,
                Motion::tween_ms(ms, curve),
            ),
            shadow: anim.value(id.with("shadow"), target.shadow, fade),
        }
    }

    pub(crate) fn indicator_pose(
        self,
        pressed: bool,
        motion: MotionStyle,
        anim: Option<(&mut Animator, Id)>,
    ) -> Pose {
        if self != Self::PressIn || motion == MotionStyle::None {
            return Pose::default();
        }
        let target = if pressed { MIN_PRESS_TARGET } else { 1.0 };
        let (ms, ease) = self.timing();
        let ms = if motion == MotionStyle::Lively {
            ms * 11 / 7
        } else {
            ms
        };
        let scale = match anim {
            Some((anim, id)) if anim.animates() => anim.value(
                id.with("indicator press"),
                target,
                Motion::tween_ms(ms, ease),
            ),
            Some(_) => 1.0,
            None => target,
        };
        Pose {
            travel: (0.0, scale),
            ..Pose::default()
        }
    }
}

impl Depth {
    fn shade(self, over: f32, down: f32) -> Shade {
        let (rest, hover) = match self {
            Self::Control | Self::Selected => ((1.0, 2.0, 0x4d as f32 / 255.0), (6.0, 14.0, 0.40)),
            Self::Primary => ((3.0, 10.0, 0.45), (6.0, 16.0, 0.48)),
            Self::Card => ((8.0, 22.0, 0.32), (8.0, 22.0, 0.32)),
            Self::Popup => ((10.0, 28.0, 0.60), (10.0, 28.0, 0.60)),
            Self::Row => ((1.0, 2.0, 0.20), (5.0, 12.0, 0.35)),
        };
        let to = |a: f32, b: f32| (a + (b - a) * over) * (1.0 - down);
        Shade::new(
            0.0,
            to(rest.0, hover.0),
            to(rest.1, hover.1),
            to(rest.2, hover.2),
        )
    }

    pub(crate) fn top_alpha(self, dark: bool) -> f32 {
        let (dark_alpha, light_alpha): (u8, u8) = match self {
            Self::Selected => (0x4d, 0x80),
            Self::Control | Self::Primary => (0x1f, 0xe6),
            Self::Card | Self::Popup | Self::Row => (0x14, 0xcc),
        };
        f32::from(if dark { dark_alpha } else { light_alpha }) / 255.0
    }
}

impl Surface {
    /// Draws the face, its press wash, and any soft depth. Returns the visual rectangle for
    /// content. Use the original rectangle for hits. An invalid rectangle draws nothing.
    /// Surrounding space for a shadow must be left in the painter's clip and damage region.
    pub fn draw(self, p: &mut Painter, pal: &Palette, r: Rect, pose: Pose) -> Rect {
        self.draw_with_face_clip(p, pal, r, pose, None)
    }

    /// Clips the face independently of its shadow, which uses the caller's original clip.
    pub(crate) fn draw_with_face_clip(
        self,
        p: &mut Painter,
        pal: &Palette,
        r: Rect,
        pose: Pose,
        face_clip: Option<Rect>,
    ) -> Rect {
        let posed = pose.rect(r);
        if !super::sane(r) || !super::sane(posed) {
            return Rect::default();
        }
        let radius = radius_in(posed, self.radius * pose.scale());
        let (pointer, black) = pose.wash;
        let pointer_ink = if pal.dark { [255; 3] } else { [0; 3] };
        if self.fill.is_some() && self.finish == Finish::SoftDepth {
            let (over, down) = pose.shadow;
            let shade = self.depth.shade(over, down);
            let ink = if self.depth == Depth::Primary {
                pal.accent
            } else {
                [0; 3]
            };
            p.soft_shadow_tinted(posed, radius, &[shade], 1.0, ink);
        }
        let clip = face_clip.map(|clip| p.clip(clip));
        if let Some(fill) = self.fill {
            let wash = |c| mix(mix(c, pointer_ink, pointer), [0; 3], black);
            let fill = wash(fill);
            match self.edge {
                Some(edge) => p.frame(posed, radius, fill, wash(edge)),
                None => p.rbox(posed, radius, fill),
            }
            if self.finish == Finish::SoftDepth {
                let inset = if self.edge.is_some() { p.px() } else { 0.0 };
                top_light(
                    p,
                    posed.inset(inset),
                    radius - inset,
                    [255; 3],
                    self.depth.top_alpha(pal.dark),
                );
            }
        } else {
            p.rbox_a(posed, radius, pointer_ink, pointer);
            p.rbox_a(posed, radius, [0; 3], black);
        }
        if let Some(clip) = clip {
            p.restore(clip);
        }
        posed
    }

    /// A conservative damage rectangle covering all poses of this surface, including shadow.
    /// Invalid rectangles give an empty one. Add any space used by the caller's focus marks.
    pub fn damage(self, r: Rect) -> Rect {
        if !super::sane(r) {
            return Rect::default();
        }
        let expanded = Pose {
            travel: (0.0, 1.0 + SCALE_EXCESS),
            ..Pose::default()
        }
        .rect(r);
        let moved = Rect::new(
            expanded.x,
            expanded.y - MAX_LIFT,
            expanded.w,
            expanded.h + 2.0 * MAX_LIFT,
        );
        if !super::sane(moved) {
            return Rect::default();
        }
        if self.finish == Finish::Flat || self.fill.is_none() {
            moved.inset(-1.0)
        } else {
            // The shadow moves and blurs between its rest and hover values. Pressing
            // shrinks that reach, so the pair bounds every interpolated shadow.
            crate::gfx::soft_bounds(
                moved,
                &[self.depth.shade(0.0, 0.0), self.depth.shade(1.0, 0.0)],
            )
            .inset(-2.0)
        }
    }
}

fn radius_in(r: Rect, radius: f32) -> f32 {
    if radius.is_finite() {
        radius.clamp(0.0, r.w.min(r.h) / 2.0)
    } else {
        0.0
    }
}

/// Paints a one-logical-pixel light along the top and around its rounded corners.
/// The lower edge stays untouched. An empty or non-finite rectangle draws nothing.
pub fn top_light(p: &mut Painter, r: Rect, radius: f32, ink: Rgb, alpha: f32) {
    top_light_with_cache(p, r, radius, ink, alpha, false);
}

pub(crate) fn top_light_with_cache(
    p: &mut Painter,
    r: Rect,
    radius: f32,
    ink: Rgb,
    alpha: f32,
    settled_tick: bool,
) {
    if !super::sane(r) || r.h <= 1.0 || r.w <= 1.0 {
        return;
    }
    let r = r.inset(0.5);
    let radius = (radius_in(r, radius) - 0.5).max(0.0);
    if settled_tick {
        p.stroke_control_path(
            (ControlStroke::TickLight, radius),
            r,
            1.0,
            ink,
            alpha,
            |r| top_light_path(r, radius),
        );
    } else {
        p.stroke_path(&top_light_path(r, radius), 1.0, ink, alpha);
    }
}

fn top_light_path(r: Rect, radius: f32) -> Path {
    let x = r.x;
    let y = r.y;
    let right = r.right();
    let arc = radius * 0.552_284_8;
    Path::new()
        .move_to(x, y + radius)
        .curve_to((x, y + radius - arc), (x + radius - arc, y), x + radius, y)
        .line_to(right - radius, y)
        .curve_to(
            (right - radius + arc, y),
            (right, y + radius - arc),
            right,
            y + radius,
        )
}

#[cfg(test)]
#[path = "surface_tests.rs"]
mod tests;

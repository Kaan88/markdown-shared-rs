//! How a button, a chip, a tab and a row answer the pointer: the look of hover and press, as a
//! choice an application makes once and every control follows. Four kinds ([`PressFeedback`]):
//! lift and sink, press-in, clear fade and faint, and [`PressFeedback::Standard`], which is what
//! the controls have always drawn and is the default.
//!
//! The values are the ones of the design mockup this was made from (CSS, read for its exact
//! numbers), and the table below is the whole of it. A "wash" is a flat colour laid over the
//! control at an alpha; "up" is towards the top of the window.
//!
//! | Kind | Hover | Pressed | Time and curve |
//! |---|---|---|---|
//! | Lift and sink | wash 10%, up 1 px, a soft shadow `0 6px 14px` (40% black; on an accent-filled control `0 6px 16px` in the accent at 48%) | wash 20%, down 1 px, scale 0.98, no shadow | 140 ms, `cubic-bezier(.2,.8,.2,1)` |
//! | Press-in | wash 13% | wash 22%, scale 0.95 (a row 0.992) | 130 ms, `cubic-bezier(.2,.9,.3,1.35)`, which overshoots, so it springs back |
//! | Clear fade | wash 13% | wash 22% | 90 ms, `ease` |
//! | Faint | wash 7% | wash 12% | none: it snaps on and off |
//!
//! A row's washes are 0.55 of a button's, and a row lifts 1 px (shadow `0 5px 12px`, 35% black)
//! but does not sink: pressed it sits at rest. An accent-filled control (the primary button, the
//! picked chip or tab) is washed in the colour of its own label at 16% on hover and in black at
//! 26% pressed, in every kind but Faint, so it lightens or darkens away from the accent as its
//! label needs. A tab sits inside the bar's frame, so it has no shadow.
//!
//! **Colours.** A wash on a plain control is white over a dark page and black over a light one,
//! because a white wash is invisible on a light button. The pressed wash is black in every kind
//! but Faint (where it is the same colour as the hover wash, as Faint has no other). The wash
//! colour changes at once when the press starts and when it ends, as the mockup's does; only its
//! alpha is animated.
//!
//! **Motion.** Nothing here runs a clock. [`PressFeedback::feel`] asks the application's
//! [`Animator`] for four numbers from 0 to 1 (hover and press, each for the move and for the
//! wash), as [`Animator::toggle`] gives them: the move and the shadow follow the kind's curve
//! (an [`Easing::bezier`], the same curve as CSS), the wash follows `ease`, all over the kind's
//! time. That is what CSS does with `transition: transform 140ms cubic-bezier(...)` beside
//! `opacity 140ms ease`. With reduced motion, or for Faint, the numbers are 0 or 1 at once, and
//! a frame that is at rest asks for no more frames.
//!
//! The application owns the state (which control is hovered, which is held) and the [`Feel`]
//! each frame; a control's `draw_feedback` (for example
//! [`button::draw_feedback`](crate::controls::button::draw_feedback)) takes it. They share three
//! steps, which this module gives for a control of the application's own: [`PressFeedback::begin`]
//! draws the shadow and answers the rectangle the control is drawn in (moved and scaled), the
//! application draws the control in it at rest, and [`PressFeedback::finish`] lays the wash over.
//!
//! Deliberately not here: scaling a label (the box is scaled, the label keeps its size and is
//! centred in the scaled box: at 0.98 the difference is a fifth of a pixel, at 0.95 it is
//! about half a pixel on a label), a spring for anything but the curve's overshoot, a setting's
//! text (a name is given by [`PressFeedback::name`] and [`PressFeedback::from_name`]) and a
//! hover or press for what is not a button, chip, tab or row.

use crate::anim::{Animator, AsId, Easing, Id, Motion};
use crate::cover::luminance;
use crate::gfx::{LIGHT_SHADOW, Painter, Rect, Rgb, Shade};
use crate::theme::Palette;
use std::time::Duration;

/// How hover and press look. [`PressFeedback::Standard`] (the default) is what each control
/// drew before this existed: its own hover and press fills and no motion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PressFeedback {
    /// The control's own hover and press fills, with nothing moving. What every control drew
    /// before: a `draw_feedback` with this is the plain `draw`, pixel for pixel.
    #[default]
    Standard,
    /// Rises 1 px on hover with a shadow, sinks 1 px and shrinks to 0.98 when pressed.
    LiftSink,
    /// Clear washes, and the control dips to 0.95 when pressed and springs back.
    PressIn,
    /// Clear washes that fade in and out quickly; nothing moves.
    ClearFade,
    /// Faint washes that snap on and off; nothing moves.
    Faint,
}

/// What a feedback is for: the controls differ in the size of the washes and in what moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// A push button (primary, secondary, subtle, destructive).
    Button,
    /// A chip.
    Chip,
    /// One option of a segmented bar: no shadow, as it sits in the bar's frame.
    Tab,
    /// A row of a table or list: smaller washes, lifts but does not sink.
    Row,
}

/// The state of one control for one frame: what the pointer is doing and how far the motion has
/// got. Build it with [`PressFeedback::feel`] (animated) or [`Feel::settled`] (at rest in the
/// state, with no motion: a test, a picture, or an application with no animator).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feel {
    /// The pointer is over the control.
    pub hovered: bool,
    /// A press is held on it; only counted while it is hovered.
    pub pressed: bool,
    hover_move: f32,
    hover_wash: f32,
    press_move: f32,
    press_wash: f32,
}

impl Feel {
    /// Nothing under the pointer, nothing moving.
    pub const REST: Feel = Feel {
        hovered: false,
        pressed: false,
        hover_move: 0.0,
        hover_wash: 0.0,
        press_move: 0.0,
        press_wash: 0.0,
    };

    /// The control in the given state, all the way there: no motion is in flight. A press
    /// counts only while the control is hovered.
    pub fn settled(hovered: bool, pressed: bool) -> Feel {
        let pressed = pressed && hovered;
        let on = |b: bool| if b { 1.0 } else { 0.0 };
        Feel {
            hovered,
            pressed,
            hover_move: on(hovered),
            hover_wash: on(hovered),
            press_move: on(pressed),
            press_wash: on(pressed),
        }
    }

    /// Whether anything is shown: the pointer is over it or a motion has not finished.
    pub fn is_rest(&self) -> bool {
        !self.hovered
            && !self.pressed
            && [
                self.hover_move,
                self.hover_wash,
                self.press_move,
                self.press_wash,
            ]
            .iter()
            .all(|v| v.abs() < 1e-3)
    }
}

/// Where a control is drawn and how much of it: the offset and scale the moves give, for tests
/// and for an application that draws something besides the box (a label it scales itself).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// How far down it is moved, in logical px (negative is up).
    pub dy: f32,
    /// The scale of its box about its centre.
    pub scale: f32,
}

/// The wash laid over a control: a colour and an alpha from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wash {
    /// The colour of the wash.
    pub color: Rgb,
    /// How opaque it is.
    pub alpha: f32,
}

/// The shadow under a lifted control: one layer, its colour and its strength (0 to 1, the
/// layer's alpha already counted in the layer).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lift {
    /// The layer, `0 6px 14px` and its alpha.
    pub shade: Shade,
    /// Its colour: black, or the accent for an accent-filled control.
    pub tint: Rgb,
    /// How much of it shows now, 0 to 1.
    pub strength: f32,
}

/// The mockup's `ease`.
const EASE: Easing = Easing::EASE;

impl PressFeedback {
    /// Every kind, [`Standard`](PressFeedback::Standard) first, in the order a page lists them.
    pub const ALL: [PressFeedback; 5] = [
        PressFeedback::Standard,
        PressFeedback::LiftSink,
        PressFeedback::PressIn,
        PressFeedback::ClearFade,
        PressFeedback::Faint,
    ];

    /// The word saved for it: "standard", "lift", "press-in", "clear", "faint".
    pub fn name(self) -> &'static str {
        match self {
            PressFeedback::Standard => "standard",
            PressFeedback::LiftSink => "lift",
            PressFeedback::PressIn => "press-in",
            PressFeedback::ClearFade => "clear",
            PressFeedback::Faint => "faint",
        }
    }

    /// What a preferences page calls it.
    pub fn label(self) -> &'static str {
        match self {
            PressFeedback::Standard => "Standard",
            PressFeedback::LiftSink => "Lift and sink",
            PressFeedback::PressIn => "Press-in",
            PressFeedback::ClearFade => "Clear fade",
            PressFeedback::Faint => "Faint",
        }
    }

    /// The kind `name` names, in any case and with white space round it; `None` for other text.
    pub fn from_name(name: &str) -> Option<PressFeedback> {
        let name = name.trim();
        PressFeedback::ALL
            .into_iter()
            .find(|k| k.name().eq_ignore_ascii_case(name))
    }

    /// Whether this is [`PressFeedback::Standard`], the controls' own drawing.
    pub fn is_standard(self) -> bool {
        self == PressFeedback::Standard
    }

    /// How long the hover and press take: 140, 130, 90 ms, and nothing for Faint and Standard.
    pub fn duration(self) -> Duration {
        Duration::from_millis(match self {
            PressFeedback::LiftSink => 140,
            PressFeedback::PressIn => 130,
            PressFeedback::ClearFade => 90,
            PressFeedback::Faint | PressFeedback::Standard => 0,
        })
    }

    /// The curve of the move and the shadow: `cubic-bezier(.2,.8,.2,1)` for lift and sink,
    /// `cubic-bezier(.2,.9,.3,1.35)` (it overshoots) for press-in, `ease` for the rest.
    pub fn easing(self) -> Easing {
        match self {
            PressFeedback::LiftSink => Easing::bezier(0.2, 0.8, 0.2, 1.0),
            PressFeedback::PressIn => Easing::bezier(0.2, 0.9, 0.3, 1.35),
            _ => EASE,
        }
    }

    /// The motion of the move: [`duration`](Self::duration) along [`easing`](Self::easing),
    /// or no motion at all for Faint and Standard.
    pub fn move_motion(self) -> Motion {
        match self {
            PressFeedback::Faint | PressFeedback::Standard => Motion::SNAP,
            _ => Motion::tween(self.duration(), self.easing()),
        }
    }

    /// The motion of the wash and the shadow: the same time, along `ease`, as the mockup's
    /// `transition: opacity` beside its `transition: transform` has them.
    pub fn wash_motion(self) -> Motion {
        match self {
            PressFeedback::Faint | PressFeedback::Standard => Motion::SNAP,
            _ => Motion::tween(self.duration(), EASE),
        }
    }

    /// The wash alpha on hover for a plain control, and when pressed: 0.1 and 0.2, 0.13 and
    /// 0.22, 0.13 and 0.22, 0.07 and 0.12; 0 for Standard, which has no wash.
    pub fn alphas(self) -> (f32, f32) {
        match self {
            PressFeedback::Standard => (0.0, 0.0),
            PressFeedback::LiftSink => (0.10, 0.20),
            PressFeedback::PressIn | PressFeedback::ClearFade => (0.13, 0.22),
            PressFeedback::Faint => (0.07, 0.12),
        }
    }

    /// The four numbers a frame needs, from `anim`, for the control `id`: whether it is
    /// hovered and held now, and how far its move and its wash have got. `id` names this one
    /// control in `anim`; give each its own. With reduced motion, Faint and Standard they are
    /// at their targets at once. A press counts only while hovered.
    pub fn feel(self, anim: &mut Animator, id: impl AsId, hovered: bool, pressed: bool) -> Feel {
        let id = Id::new(id);
        let pressed = pressed && hovered;
        let (mv, wash) = (self.move_motion(), self.wash_motion());
        Feel {
            hovered,
            pressed,
            hover_move: anim.toggle(id.with("hover-move"), hovered, mv),
            hover_wash: anim.toggle(id.with("hover-wash"), hovered, wash),
            press_move: anim.toggle(id.with("press-move"), pressed, mv),
            press_wash: anim.toggle(id.with("press-wash"), pressed, wash),
        }
    }

    /// Where `part` is and how big, for `feel`: the rest pose moves toward the hover pose by
    /// the hover move, then toward the pressed pose by the press move.
    ///
    /// Lift and sink: hover `dy` -1, pressed `dy` +1 and scale 0.98 (a row is at rest pressed).
    /// Press-in: scale 0.95 pressed (a row 0.992). Clear fade, Faint and Standard never move, and
    /// neither does a [`Part::Tab`]: a tab is a fill inside the bar's frame, so it is washed only.
    /// A number that is not finite counts as 0.
    pub fn pose(self, part: Part, feel: Feel) -> Pose {
        if part == Part::Tab {
            return Pose {
                dy: 0.0,
                scale: 1.0,
            };
        }
        let (hover, press) = match (self, part) {
            (PressFeedback::LiftSink, Part::Row) => (
                Pose {
                    dy: -1.0,
                    scale: 1.0,
                },
                Pose {
                    dy: 0.0,
                    scale: 1.0,
                },
            ),
            (PressFeedback::LiftSink, _) => (
                Pose {
                    dy: -1.0,
                    scale: 1.0,
                },
                Pose {
                    dy: 1.0,
                    scale: 0.98,
                },
            ),
            (PressFeedback::PressIn, Part::Row) => (
                Pose {
                    dy: 0.0,
                    scale: 1.0,
                },
                Pose {
                    dy: 0.0,
                    scale: 0.992,
                },
            ),
            (PressFeedback::PressIn, _) => (
                Pose {
                    dy: 0.0,
                    scale: 1.0,
                },
                Pose {
                    dy: 0.0,
                    scale: 0.95,
                },
            ),
            _ => {
                return Pose {
                    dy: 0.0,
                    scale: 1.0,
                };
            }
        };
        let (h, q) = (finite(feel.hover_move), finite(feel.press_move));
        let dy = hover.dy * h;
        let scale = 1.0 + (hover.scale - 1.0) * h;
        Pose {
            dy: dy + (press.dy - dy) * q,
            scale: (scale + (press.scale - scale) * q).clamp(0.5, 1.5),
        }
    }

    /// The wash for `part` at `feel`, or `None` when there is none to draw: Standard, or an
    /// alpha under a thousandth. `accent_fill` says the control is filled with the accent (a
    /// primary button, a picked chip or tab), which is washed in its label's colour
    /// (`pal.on_accent`) on hover and black pressed, at 16% and 26%, in every kind but Faint.
    pub fn wash(self, pal: &Palette, part: Part, accent_fill: bool, feel: Feel) -> Option<Wash> {
        if self.is_standard() {
            return None;
        }
        let dark = is_dark(pal);
        let plain = if dark { [255, 255, 255] } else { [0, 0, 0] };
        let (hov, act) = self.alphas();
        let (hov, act, hover_color, press_color) = if accent_fill && self != PressFeedback::Faint {
            (0.16, 0.26, pal.on_accent, [0, 0, 0])
        } else if self == PressFeedback::Faint {
            (hov, act, plain, plain)
        } else {
            (hov, act, plain, [0, 0, 0])
        };
        let rows = if part == Part::Row { 0.55 } else { 1.0 };
        let (h, q) = (
            finite(feel.hover_wash).clamp(0.0, 1.0),
            finite(feel.press_wash).clamp(0.0, 1.0),
        );
        let alpha = ((hov * h + (act - hov) * q) * rows).clamp(0.0, 1.0);
        (alpha >= 0.001).then_some(Wash {
            color: if feel.pressed {
                press_color
            } else {
                hover_color
            },
            alpha,
        })
    }

    /// The shadow of a lifted `part` at `feel`: only in lift and sink, only for a button, chip
    /// or row (a tab sits in the bar's frame), and only while it is hovered and not pressed,
    /// fading in with the wash. `None` otherwise or when it is under a thousandth.
    pub fn lift(self, pal: &Palette, part: Part, accent_fill: bool, feel: Feel) -> Option<Lift> {
        if self != PressFeedback::LiftSink || part == Part::Tab {
            return None;
        }
        let (h, q) = (
            finite(feel.hover_wash).clamp(0.0, 1.0),
            finite(feel.press_wash).clamp(0.0, 1.0),
        );
        let strength = h * (1.0 - q);
        if strength < 0.001 {
            return None;
        }
        let (shade, tint) = match (part, accent_fill) {
            (Part::Row, _) => (Shade::new(0.0, 5.0, 12.0, 0.35), [0, 0, 0]),
            (_, true) => (Shade::new(0.0, 6.0, 16.0, 0.48), pal.accent),
            _ => (Shade::new(0.0, 6.0, 14.0, 0.40), [0, 0, 0]),
        };
        Some(Lift {
            shade,
            tint,
            strength,
        })
    }

    /// Draws the shadow of `part` under `r` (corners of `radius`) and answers the rectangle the
    /// control is to be drawn in: `r` moved and scaled by [`pose`](Self::pose), about its
    /// centre. Standard answers `r` and draws nothing. An empty or non-finite `r` is answered
    /// as it is and draws nothing.
    #[allow(clippy::too_many_arguments)] // the painter, palette, the control's box and its state
    pub fn begin(
        self,
        p: &mut Painter,
        pal: &Palette,
        r: Rect,
        radius: f32,
        part: Part,
        accent_fill: bool,
        feel: Feel,
    ) -> Rect {
        if self.is_standard() || !sane(r) {
            return r;
        }
        let pose = self.pose(part, feel);
        let moved = Rect::new(
            r.x + r.w * (1.0 - pose.scale) / 2.0,
            r.y + r.h * (1.0 - pose.scale) / 2.0 + pose.dy,
            r.w * pose.scale,
            r.h * pose.scale,
        );
        if let Some(lift) = self.lift(pal, part, accent_fill, feel) {
            // A black shadow shows more on a light page; a coloured one is the accent's own.
            let light = if lift.tint == [0, 0, 0] && !is_dark(pal) {
                LIGHT_SHADOW
            } else {
                1.0
            };
            p.soft_shadow_tinted(
                moved,
                radius,
                &[lift.shade],
                lift.strength * light,
                lift.tint,
            );
        }
        moved
    }

    /// Lays the wash for `feel` over `r`, the rectangle [`begin`](Self::begin) answered (corners
    /// of `radius`). It covers the whole control, the label too, as the mockup's overlay does.
    /// Standard and an empty `r` draw nothing.
    #[allow(clippy::too_many_arguments)] // the painter, palette, the control's box and its state
    pub fn finish(
        self,
        p: &mut Painter,
        pal: &Palette,
        r: Rect,
        radius: f32,
        part: Part,
        accent_fill: bool,
        feel: Feel,
    ) {
        if !sane(r) {
            return;
        }
        if let Some(w) = self.wash(pal, part, accent_fill, feel) {
            p.rbox_a(r, radius, w.color, w.alpha);
        }
    }
}

fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

fn sane(r: Rect) -> bool {
    [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) && r.w > 0.0 && r.h > 0.0
}

/// Whether the palette's page is dark: darker than the middle grey the two inks split at.
fn is_dark(pal: &Palette) -> bool {
    luminance(pal.page) < 0.179
}

#[cfg(test)]
#[path = "press_feedback_tests.rs"]
mod tests;

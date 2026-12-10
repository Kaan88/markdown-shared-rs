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
//! chosen tab; no chip is filled with the accent) is washed in the colour of its own label at
//! 16% on hover and in black at 26% pressed, in every kind but Faint. A tab sits inside the
//! bar's frame, so it has no shadow.
//!
//! **Readable.** A wash moves the ground a label is read on, so the label is kept at 4.5:1 or
//! more in every phase of every kind, or, where its unwashed ground already gives less, never
//! below what that ground gives (the dark palette's picked row reads at 3.23:1 on the toolkit's
//! selection colour, with or without a wash): a button and a tab draw their label after the wash, in
//! its own ink where that reads on the washed ground and in black or white where it does not
//! ([`legible_ink`]); a chip and a row, whose label is drawn first, in an ink that is theirs,
//! have the wash cut where it would take the label below that ([`capped`]). A control that is
//! open is not washed again over its pressed fill. The washes are therefore the mockup's
//! values only where the label allows them: a primary button on a mid-grey accent (`#878787`)
//! flips its label to white when it is pressed, and a row's wash on a picked row is cut.
//!
//! **Colours.** A wash on a plain control is white over a dark page and black over a light one,
//! because a white wash is invisible on a light button. The pressed wash is black in every kind
//! but Faint (where it is the same colour as the hover wash, as Faint has no other). The wash
//! colour goes from the hover one to the pressed one with the press, and back with its release
//! (the mockup flips it at once, which here would show as a flash while the wash is still 26%).
//!
//! **Motion.** Nothing here runs a clock. [`PressFeedback::feel`] asks the application's
//! [`Animator`] for four numbers from 0 to 1 (hover and press, each for the move and for the
//! wash), as [`Animator::toggle`] gives them: the move follows the kind's curve (an
//! [`Easing::bezier`], the same curve as CSS), the wash and the shadow follow `ease`, all over the
//! kind's time. That is what CSS does with `transition: transform 140ms cubic-bezier(...)`
//! beside `opacity 140ms ease`. The hover and the press are not added: the lift and the shadow
//! are the hover number less the press number (never below 0), so a control that goes from
//! idle to pressed, or is dragged off, shows no shadow or lift on the way that it does not
//! show at either end. When the kind changes the numbers start afresh at their targets.
//!
//! **Redraw.** A lift's shadow reaches 25, 20 or 30 px past the control: [`PressFeedback::bounds`]
//! is the rectangle that holds every pose, shadow and ring, to give `Cx::request_redraw` and
//! `Cx::animating` (or one's own damage list) instead of the control's rectangle. With reduced motion, or for Faint, the numbers are 0 or 1 at once, and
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
use crate::cover::{contrast, luminance};
use crate::gfx::{LIGHT_SHADOW, Painter, Rect, Rgb, Shade, mix, soft_bounds};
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
        self.settle_kind(anim, id);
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

    /// When the kind drawn for the control `id` is not the one its last frame drew (an
    /// application changed it, or it is the first frame since the control was drawn another
    /// way), forgets the control's four numbers, so each starts again where it is going: no
    /// half-run motion of the old kind goes on under the new one and a snap is not left
    /// waiting on a deadline. Answers whether it did. The kind is remembered in `anim`.
    pub(crate) fn settle_kind(self, anim: &mut Animator, id: Id) -> bool {
        let code = self as u8 as f32;
        let mark = id.with("kind");
        let changed = anim.get::<f32>(mark) != Some(code);
        // Asked for every frame, so the animator keeps it as long as the control is drawn.
        anim.value(mark, code, Motion::SNAP);
        if changed {
            for part in ["hover-move", "hover-wash", "press-move", "press-wash"] {
                anim.forget(id.with(part));
            }
        }
        changed
    }

    /// Forgets which kind the control `id` was last drawn with, for a control that is drawn
    /// another way for a while (its `Standard` drawing), so the next feedback frame starts
    /// afresh. Used by the controls that call [`feel`](Self::feel) themselves.
    pub(crate) fn forget_kind(anim: &mut Animator, id: Id) {
        anim.forget(id.with("kind"));
    }

    /// Where `part` is and how big, for `feel`: the rest pose, moved by the hover pose while
    /// the control is hovered and not (yet) held, and by the pressed pose as far as it is held.
    /// The hover share is the hover move less the press move, never below 0, so a control that
    /// goes from idle straight to pressed does not pass through a lift it never shows at either
    /// end.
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
        let w = (h - q).max(0.0);
        Pose {
            dy: hover.dy * w + press.dy * q,
            scale: (1.0 + (hover.scale - 1.0) * w + (press.scale - 1.0) * q).clamp(0.5, 1.5),
        }
    }

    /// The wash for `part` at `feel`, or `None` when there is none to draw: Standard, or an
    /// alpha under a thousandth. `accent_fill` says the control is filled with the accent (a
    /// primary button, a chosen tab), which is washed in its label's colour (`pal.on_accent`) on
    /// hover (the other way when that would take the label under 4.5:1) and black pressed, at
    /// 16% and 26%, in every kind but Faint.
    pub fn wash(self, pal: &Palette, part: Part, accent_fill: bool, feel: Feel) -> Option<Wash> {
        if self.is_standard() {
            return None;
        }
        let dark = is_dark(pal);
        let plain = if dark { [255, 255, 255] } else { [0, 0, 0] };
        let (hov, act) = self.alphas();
        let (hov, act, hover_color, press_color) = if accent_fill && self != PressFeedback::Faint {
            // The label's own colour, as the mockup has it, unless that takes the label under
            // 4.5:1 (a white label on a light palette's blue is lightened toward white): then the
            // wash goes the other way, as the plain hover fill of the control does.
            let toward = if contrast(pal.on_accent, mix(pal.accent, pal.on_accent, 0.16)) >= SAFE {
                pal.on_accent
            } else if luminance(pal.on_accent) > 0.179 {
                [0, 0, 0]
            } else {
                [255, 255, 255]
            };
            (0.16, 0.26, toward, [0, 0, 0])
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
        // The colour goes from the hover one to the pressed one as the press comes in and back
        // as it goes, with the alpha: it never flips while the wash is still showing.
        (alpha >= 0.001).then_some(Wash {
            color: mix(hover_color, press_color, q),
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
        // Hover less press, never below 0: from idle straight to pressed (or back, or dragged
        // off) both numbers move together and no shadow shows at either end, so none passes.
        let strength = (h - q).max(0.0);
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
        // The move is a whole number of device pixels, so a box that only moves is the same
        // box a pixel (or two) higher and its height does not change from one frame to the next.
        let px = p.px();
        let dy = (pose.dy / px).round() * px;
        let moved = Rect::new(
            r.x + r.w * (1.0 - pose.scale) / 2.0,
            r.y + r.h * (1.0 - pose.scale) / 2.0 + dy,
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

    /// The rectangle to lay a control's content out in, given `r` (its rest rectangle) and
    /// `moved` (what [`begin`](Self::begin) answered): `r`'s own size, centred where the moved
    /// box is. A box that is scaled does not re-lay its content out, so a label, a remove
    /// button or a table's cells keep their places and sizes and only move with the box.
    pub fn layout(r: Rect, moved: Rect) -> Rect {
        if !sane(r) || !sane(moved) {
            return r;
        }
        Rect::new(r.x, moved.cy() - r.h / 2.0, r.w, r.h)
    }

    /// Everything a control of `part` drawn with this kind can touch when its rest rectangle is
    /// `r` and it moves through any frame of its motion: the rest and moved boxes (a lift of 1
    /// px up, a sink of 1 px down, a scale that only shrinks, even at an overshoot's furthest),
    /// the shadow of the lifted box (`0 6px 14px`, `0 6px 16px` accented or `0 5px 12px`, from
    /// [`soft_bounds`]), and, for a button, the focus ring and the default mark, which reach
    /// 5 px outside it. Standard and a rectangle that is not sane answer `r`.
    ///
    /// An application that redraws only part of its window gives this rectangle, not `r`, to
    /// `Cx::request_redraw` when the control's state changes
    /// and to `Cx::animating` while it moves, or the shadow is
    /// cut off and a lifted edge leaves stale pixels.
    pub fn bounds(self, part: Part, accent_fill: bool, r: Rect) -> Rect {
        if self.is_standard() || !sane(r) {
            return r;
        }
        let mut out = r.inset(-1.0);
        if part == Part::Button {
            out = out.inset(-5.0);
        }
        if self == PressFeedback::LiftSink && part != Part::Tab {
            let shade = match (part, accent_fill) {
                (Part::Row, _) => Shade::new(0.0, 5.0, 12.0, 0.35),
                (_, true) => Shade::new(0.0, 6.0, 16.0, 0.48),
                _ => Shade::new(0.0, 6.0, 14.0, 0.40),
            };
            let lifted = Rect::new(r.x, r.y - 1.0, r.w, r.h);
            let shadow = soft_bounds(lifted, &[shade]);
            let (x0, y0) = (out.x.min(shadow.x), out.y.min(shadow.y));
            let (x1, y1) = (
                out.right().max(shadow.right()),
                out.bottom().max(shadow.bottom()),
            );
            out = Rect::new(x0, y0, x1 - x0, y1 - y0);
        }
        out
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

/// The least contrast a label keeps against what it is drawn on, in every phase of a feedback:
/// WCAG's 4.5:1 for text.
pub const READABLE: f32 = 4.5;

/// What the functions below aim for: [`READABLE`] and a little over, so that a pixel that is a
/// level off where the painter rounds still reads at 4.5:1.
const SAFE: f32 = 4.55;

/// `ground` with `wash` laid over it, as [`Painter::rbox_a`] lays it (no wash leaves it alone).
pub fn compose(ground: Rgb, wash: Option<Wash>) -> Rgb {
    match wash {
        Some(w) => mix(ground, w.color, w.alpha.clamp(0.0, 1.0)),
        None => ground,
    }
}

/// The ink a label is drawn in on `ground`: `preferred` while it reads there at [`READABLE`],
/// otherwise black or white, whichever reads better (one of them always does, 4.58:1 at the
/// worst), and aims a little over 4.5:1. A wash moves the ground the label sits on, so a control that is washed asks this
/// for the ground it ends up on, and draws its label after the wash.
pub fn legible_ink(preferred: Rgb, ground: Rgb) -> Rgb {
    if contrast(preferred, ground) >= SAFE {
        return preferred;
    }
    if contrast([0, 0, 0], ground) >= contrast([255, 255, 255], ground) {
        [0, 0, 0]
    } else {
        [255, 255, 255]
    }
}

/// `wash` with its alpha cut to the most that keeps `ink` reading on every ground in `under`
/// (pairs of a ground and the ink drawn on it): at [`READABLE`] (and a little over), or at what the ground gives
/// without the wash when that is already lower (a wash never makes a label read worse than it
/// did, and a ground that does not read at 4.5:1 is not the wash's fault). For a control whose
/// label is drawn by someone else in a fixed ink: a chip, whose label is drawn before the wash
/// and is washed with it (`ink_washed`), and a table row, whose cells are drawn after the fill
/// and its wash (not `ink_washed`).
pub fn capped(wash: Wash, under: &[(Rgb, Rgb)], ink_washed: bool) -> Option<Wash> {
    const STEPS: u32 = 40;
    let ok = |alpha: f32| {
        under.iter().all(|&(ground, ink)| {
            let ink_at = if ink_washed {
                mix(ink, wash.color, alpha)
            } else {
                ink
            };
            let at = contrast(ink_at, mix(ground, wash.color, alpha));
            at >= SAFE.min(contrast(ink, ground)) - 1e-3
        })
    };
    (0..=STEPS)
        .rev()
        .map(|i| wash.alpha * i as f32 / STEPS as f32)
        .find(|&a| ok(a))
        .filter(|&a| a >= 0.001)
        .map(|alpha| Wash { alpha, ..wash })
}

impl PressFeedback {
    /// The wash of a tab: the plain one and the accent-filled one, blended by how much of the
    /// tab the sliding accent fill covers right now (0 to 1), not by which tab is chosen, so a
    /// tab the fill is still on its way to, or on its way from, is washed as what it shows.
    pub(crate) fn tab_wash(self, pal: &Palette, feel: Feel, covered: f32) -> Option<Wash> {
        let covered = finite(covered).clamp(0.0, 1.0);
        let (plain, filled) = (
            self.wash(pal, Part::Tab, false, feel),
            self.wash(pal, Part::Tab, true, feel),
        );
        let (a, b) = (
            plain.unwrap_or(Wash {
                color: filled.map_or([0, 0, 0], |w| w.color),
                alpha: 0.0,
            }),
            filled.unwrap_or(Wash {
                color: plain.map_or([0, 0, 0], |w| w.color),
                alpha: 0.0,
            }),
        );
        let alpha = a.alpha + (b.alpha - a.alpha) * covered;
        (alpha >= 0.001).then_some(Wash {
            color: mix(a.color, b.color, covered),
            alpha,
        })
    }

    /// [`finish`](Self::finish) with the wash cut by [`capped`] to what keeps `under` (pairs of
    /// ground and label ink) reading: for a control whose label is already drawn
    /// (`ink_washed`: before the wash, so the wash lies over the label too) or is drawn by the
    /// caller after it.
    #[allow(clippy::too_many_arguments)] // the arguments of `finish` and what is under the wash
    pub fn finish_reading(
        self,
        p: &mut Painter,
        pal: &Palette,
        r: Rect,
        radius: f32,
        part: Part,
        accent_fill: bool,
        feel: Feel,
        under: &[(Rgb, Rgb)],
        ink_washed: bool,
    ) {
        if !sane(r) {
            return;
        }
        if let Some(w) = self
            .wash(pal, part, accent_fill, feel)
            .and_then(|w| capped(w, under, ink_washed))
        {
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

#[cfg(test)]
#[path = "press_feedback_review_tests.rs"]
mod review_tests;

#[cfg(test)]
#[path = "press_feedback_layout_tests.rs"]
mod layout_tests;

//! A tick box: on, off, and a quiet look for a tick that cannot be changed, with a focus mark
//! that has to know nothing of what is behind the box. Drawing only; the caller owns the value,
//! the hit and the keyboard.
//!
//! The third state, mixed (some of a set are ticked), is [`draw_tick_mixed`], and
//! [`draw_tick_state`] and [`draw_tick_state_animated`] choose between the three from a
//! [`State`](crate::controls::checkbox::State), the value type of the labelled check box, so a
//! caller has one type for a value whichever of the two it draws. [`Tick`] itself has no mixed
//! field: a public struct built with a literal cannot grow one. The mixed bar of these functions
//! is snapped to whole device pixels at any scale; the labelled
//! [`CheckBox`](crate::controls::checkbox::CheckBox) keeps its own, unsnapped bar.
//!
//! Deliberately not here: which state a set of rows is in, and what a click on the box does
//! (see [`State::toggled`](crate::controls::checkbox::State::toggled)).

use crate::anim::{Animator, fluent, pop};
use crate::control_shape::{ControlShape, ControlState, TickStyle, effective, paint_tick_box};
use crate::controls::checkbox::State;
use crate::gfx::{Painter, Rect, Rgb, mix};
use crate::glyph;
use crate::theme::Palette;

/// The side of a tick box at the size the editor's dialogs and its replace-in-files list use.
pub const TICK: f32 = 16.0;
const RADIUS: f32 = 4.0;
const CHECK: f32 = 11.0;

/// What a tick box shows: its value, whether a click could change it, and whether the keyboard is
/// on it. It holds no hit and nothing records one: a caller that draws a disabled box also keeps
/// it out of its own hits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Tick {
    /// Ticked.
    pub on: bool,
    /// A click changes it. Disabled, the box draws quiet whichever way it is set.
    pub enabled: bool,
    /// The keyboard is on it. The box marks that on its own edge, so it needs no room round it.
    pub focused: bool,
}

impl Default for Tick {
    fn default() -> Tick {
        Tick::new(false)
    }
}

impl Tick {
    /// A tick a click can change; `on` is its value.
    pub fn new(on: bool) -> Tick {
        Tick {
            on,
            enabled: true,
            focused: false,
        }
    }

    /// A tick that cannot be changed; `on` is what it keeps showing.
    pub fn disabled(on: bool) -> Tick {
        Tick {
            on,
            enabled: false,
            focused: false,
        }
    }

    /// The same tick with the keyboard on it. A disabled tick takes no keyboard, so this marks
    /// nothing there.
    pub fn with_focus(self) -> Tick {
        Tick {
            focused: true,
            ..self
        }
    }
}

/// The bar of a mixed box whose mark rectangle is `m`, in logical pixels: 0.48 of the box wide
/// and 2 tall, centred. The labelled check box draws it as it is; the tick's mixed box
/// ([`draw_tick_mixed`]) takes its size and snaps it to device pixels.
pub(crate) fn mixed_bar(m: Rect) -> Rect {
    let size = m.w * 0.72;
    Rect::new(m.cx() - size / 3.0, m.cy() - 1.0, size * 2.0 / 3.0, 2.0)
}

/// Draws a tick box in `r`. An on box is the accent fill with the check on it; an off box is the
/// field with an edge; a disabled box is quiet either way; with the keyboard on it the box's own
/// edge turns to the accent, or, for a box already filled with the accent, a lighter line runs
/// inside it. It draws nothing outside `r` and changes no state.
pub fn draw_tick(p: &mut Painter, pal: &Palette, r: Rect, tick: Tick) {
    if tick.on {
        let fill = if tick.enabled {
            pal.accent
        } else {
            mix(pal.field, pal.accent, 0.4)
        };
        p.rbox(r, RADIUS, fill);
        if tick.focused && tick.enabled {
            p.frame(r.inset(1.0), 3.0, fill, mix(pal.accent, pal.on_accent, 0.6));
        }
        draw_check_mark(
            p,
            r,
            if tick.enabled {
                pal.on_accent
            } else {
                pal.faint
            },
        );
    } else {
        let edge = if !tick.enabled {
            pal.line
        } else if tick.focused {
            pal.accent
        } else {
            mix(pal.line, pal.text, 0.3)
        };
        p.frame(r, RADIUS, pal.field, edge);
    }
}

/// Draws a mixed tick box in `r`: the accent fill of an on box (quiet when disabled) with a
/// bar across it in `on_accent` (the `faint` colour when disabled), so the state does not rest
/// on colour alone. The keyboard on an enabled box draws the same inner line as an on box. It
/// reads `tick.enabled` and `tick.focused` and never `tick.on`, and it draws nothing outside
/// `r`.
///
/// The bar is half the box wide and 2 logical pixels thick, snapped to whole device pixels at
/// any scale: 8 by 2 in the 16 box at 100%, 12 by 3 at 150%, 10 by 3 at 125% (2.5 rounds up),
/// centred with any odd pixel left to the bottom and the right. It is square-ended.
pub fn draw_tick_mixed(p: &mut Painter, pal: &Palette, r: Rect, tick: Tick) {
    let fill = if tick.enabled {
        pal.accent
    } else {
        mix(pal.field, pal.accent, 0.4)
    };
    p.rbox(r, RADIUS, fill);
    if tick.focused && tick.enabled {
        p.frame(r.inset(1.0), 3.0, fill, mix(pal.accent, pal.on_accent, 0.6));
    }
    let ink = if tick.enabled {
        pal.on_accent
    } else {
        pal.faint
    };
    draw_mixed_bar(p, r, ink);
}

/// The bar of a mixed box in `r`, in `ink`, snapped to whole device pixels as
/// [`draw_tick_mixed`] says.
fn draw_mixed_bar(p: &mut Painter, r: Rect, ink: Rgb) {
    let bar = mixed_bar(r);
    let (x0, y0, x1, y1) = p.dev_rect(r);
    let (dw, dh) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    if dw <= 0 || dh <= 0 {
        return;
    }
    let w = ((bar.w * p.scale).round() as i32).clamp(0, dw);
    let h = ((bar.h * p.scale).round() as i32).clamp(0, dh);
    if w == 0 || h == 0 {
        return;
    }
    let (bx, by) = (x0 + (dw - w) / 2, y0 + (dh - h) / 2);
    p.fill_dev(bx, by, bx + w, by + h, ink, 1.0);
}

/// [`draw_tick`] in a [`ControlShape`]: the box (fill, edge, focus ring) is the shape's; the tick
/// mark is the same check, in `on_accent` (`faint` when disabled). A rectangle with no area or
/// non-finite coordinates draws nothing. For a drawable rectangle Standard uses [`draw_tick`],
/// as does every shape under high contrast. A tick box has no hover look. The drawing responds
/// immediately to changes of state.
pub fn draw_tick_shaped(p: &mut Painter, pal: &Palette, r: Rect, tick: Tick, shape: ControlShape) {
    if !sane(r) {
        return;
    }
    let Some(style) = shaped_tick(pal, tick, tick.on, shape) else {
        return draw_tick(p, pal, r, tick);
    };
    paint_tick_box(p, r, &style);
    if tick.on {
        draw_check_mark(p, r, style.mark);
    }
}

/// Draws the check at its usual size, clipped to the tick box when the box is smaller.
fn draw_check_mark(p: &mut Painter, r: Rect, ink: Rgb) {
    let clip = p.clip(r);
    p.icon(glyph::CHECK, CHECK, r.cx(), r.cy(), ink);
    p.restore(clip);
}

/// [`draw_tick_mixed`] in a [`ControlShape`]: the shape's box of an on box, with the bar across
/// it as [`draw_tick_mixed`] draws it. Standard is [`draw_tick_mixed`], pixel for pixel.
pub fn draw_tick_mixed_shaped(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    tick: Tick,
    shape: ControlShape,
) {
    let Some(style) = shaped_tick(pal, tick, true, shape) else {
        return draw_tick_mixed(p, pal, r, tick);
    };
    paint_tick_box(p, r, &style);
    if sane(r) {
        draw_mixed_bar(p, r, style.mark);
    }
}

/// [`draw_tick_state`] in a [`ControlShape`]: [`draw_tick_shaped`] or [`draw_tick_mixed_shaped`].
pub fn draw_tick_state_shaped(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    state: State,
    tick: Tick,
    shape: ControlShape,
) {
    match state {
        State::Mixed => draw_tick_mixed_shaped(p, pal, r, tick, shape),
        State::Checked | State::Unchecked => draw_tick_shaped(
            p,
            pal,
            r,
            Tick {
                on: state == State::Checked,
                ..tick
            },
            shape,
        ),
    }
}

fn shaped_tick(pal: &Palette, tick: Tick, on: bool, shape: ControlShape) -> Option<TickStyle> {
    effective(shape, pal, false).tick_style(
        pal,
        on,
        ControlState {
            hovered: false,
            focused: tick.focused,
            disabled: !tick.enabled,
        },
    )
}

/// A rectangle that can be drawn: finite, with both sides positive.
fn sane(r: Rect) -> bool {
    [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) && r.w > 0.0 && r.h > 0.0
}

/// Draws a tick box in `r` for `state`: [`State::Checked`] and [`State::Unchecked`] are
/// [`draw_tick`] with `tick.on` set to match (so `tick.on` is ignored), [`State::Mixed`] is
/// [`draw_tick_mixed`]. `tick.enabled` and `tick.focused` apply to all three.
pub fn draw_tick_state(p: &mut Painter, pal: &Palette, r: Rect, state: State, tick: Tick) {
    match state {
        State::Mixed => draw_tick_mixed(p, pal, r, tick),
        State::Checked | State::Unchecked => draw_tick(
            p,
            pal,
            r,
            Tick {
                on: state == State::Checked,
                ..tick
            },
        ),
    }
}

/// [`draw_tick_state`] with motion. Checked and Unchecked are [`draw_tick_animated`]: they fade
/// as it does. Mixed is drawn at rest and makes `anim` forget `id`, so a change into or out of
/// mixed is immediate: Mixed to Checked never flashes empty, because the box seen again is first
/// seen, and a first-seen box is at rest. `tick.on` is ignored, as in [`draw_tick_state`].
pub fn draw_tick_state_animated(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl crate::anim::AsId,
    r: Rect,
    state: State,
    tick: Tick,
) {
    match state {
        State::Mixed => {
            anim.forget(id);
            draw_tick_mixed(p, pal, r, tick);
        }
        State::Checked | State::Unchecked => draw_tick_animated(
            p,
            pal,
            anim,
            id,
            r,
            Tick {
                on: state == State::Checked,
                ..tick
            },
        ),
    }
}

/// [`draw_tick`] with motion: the tick and its fill fade in over the empty box when the value
/// turns on, and out when it turns off. `id` names this box in `anim`. At rest, and on every
/// frame when the animator does not animate, it draws exactly what [`draw_tick`] draws; a box
/// first seen is at rest.
pub fn draw_tick_animated(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl crate::anim::AsId,
    r: Rect,
    tick: Tick,
) {
    let t = anim.toggle(id, tick.on, fluent::FADE);
    if t <= 0.0 || t >= 1.0 {
        return draw_tick(
            p,
            pal,
            r,
            Tick {
                on: t >= 1.0,
                ..tick
            },
        );
    }
    draw_tick(p, pal, r, Tick { on: false, ..tick });
    pop(p, r, t, (0.0, 0.0), |p| {
        draw_tick(p, pal, r, Tick { on: true, ..tick })
    });
}

#[cfg(test)]
#[path = "check_mixed_tests.rs"]
mod mixed_tests;

#[cfg(test)]
#[path = "check_state_motion_tests.rs"]
mod state_motion_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::Gfx;
    use crate::theme::{DARK, LIGHT};
    use mdshared_text::Bitmap;

    /// A tick box on a dialog's popup, as the editor draws it in its confirmation.
    fn drawn(pal: &Palette, tick: Tick) -> Bitmap {
        let mut bmp = Bitmap::new(40, 40);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.fill(Rect::new(0.0, 0.0, 40.0, 40.0), pal.popup);
            draw_tick(&mut p, pal, Rect::new(12.0, 12.0, TICK, TICK), tick);
        }
        bmp
    }

    #[test]
    fn the_animated_tick_at_rest_is_the_plain_one_and_fades_between() {
        use crate::anim::{Clock, ManualClock};
        let clock = ManualClock::new();
        let mut anim = Animator::new();
        let mut gfx = Gfx::new();
        let r = Rect::new(12.0, 12.0, TICK, TICK);
        let mut frame = |ms: u64, tick: Tick| {
            clock.advance_ms(ms);
            anim.begin_frame(clock.now());
            let mut bmp = Bitmap::new(40, 40);
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                p.fill(Rect::new(0.0, 0.0, 40.0, 40.0), LIGHT.popup);
                draw_tick_animated(&mut p, &LIGHT, &mut anim, "tick", r, tick);
            }
            (bmp, anim.end_frame().is_some())
        };
        // A corner of the fill, clear of the check mark.
        let look = |bmp: &Bitmap| {
            let o = (15 * 40 + 14) * 4;
            [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
        };
        let (off, on) = (
            drawn(&LIGHT, Tick::new(false)),
            drawn(&LIGHT, Tick::new(true)),
        );
        // First seen: at rest, whichever way it is set.
        let (first, more) = frame(0, Tick::new(false));
        assert!(!more && first.pixels == off.pixels);
        // Turned on: the off box still, then between the two, then exactly the on box.
        let (same, more) = frame(0, Tick::new(true));
        assert!(more && same.pixels == off.pixels);
        let (mid, more) = frame(40, Tick::new(true));
        assert!(more && look(&mid) != look(&off) && look(&mid) != look(&on));
        let (end, more) = frame(50, Tick::new(true));
        assert!(!more && end.pixels == on.pixels);
        // And back, with the focus mark and the disabled look passed through.
        frame(0, Tick::new(false).with_focus());
        frame(50, Tick::new(false).with_focus());
        let (end, _) = frame(50, Tick::new(false).with_focus());
        assert!(end.pixels == drawn(&LIGHT, Tick::new(false).with_focus()).pixels);
        let (quiet, _) = frame(50, Tick::disabled(false));
        assert!(quiet.pixels == drawn(&LIGHT, Tick::disabled(false)).pixels);
    }

    #[test]
    fn the_three_states_of_a_tick_box_draw_differently() {
        for pal in [&LIGHT, &DARK] {
            let off = drawn(pal, Tick::new(false)).pixels;
            let on = drawn(pal, Tick::new(true)).pixels;
            let quiet = drawn(pal, Tick::disabled(false)).pixels;
            let quiet_on = drawn(pal, Tick::disabled(true)).pixels;
            assert_ne!(off, on, "off and on look the same");
            assert_ne!(off, quiet, "a disabled box looks like an off one");
            assert_ne!(on, quiet_on, "a disabled tick looks like an enabled one");
            assert_ne!(quiet, quiet_on, "a disabled box hides its value");
            // A tick box changes only its own square and no more.
            let blank = {
                let mut bmp = Bitmap::new(40, 40);
                let mut gfx = Gfx::new();
                Painter::new(&mut bmp, &mut gfx, 1.0)
                    .fill(Rect::new(0.0, 0.0, 40.0, 40.0), pal.popup);
                bmp.pixels
            };
            for (name, px) in [("off", &off), ("on", &on), ("disabled", &quiet)] {
                let outside = (0..40).any(|y| {
                    (0..40).any(|x| {
                        let inside = (12..28).contains(&x) && (12..28).contains(&y);
                        !inside
                            && px[(y * 40 + x) * 4..(y * 40 + x) * 4 + 4]
                                != blank[(y * 40 + x) * 4..(y * 40 + x) * 4 + 4]
                    })
                });
                assert!(!outside, "a {name} box drew outside its rectangle");
            }
        }
    }

    #[test]
    fn the_keyboard_on_a_tick_box_shows_and_a_disabled_one_shows_nothing_of_it() {
        for pal in [&LIGHT, &DARK] {
            for on in [false, true] {
                let plain = drawn(pal, Tick::new(on)).pixels;
                let focused = drawn(pal, Tick::new(on).with_focus()).pixels;
                assert_ne!(plain, focused, "the keyboard leaves no mark, on {on}");
                let quiet = drawn(pal, Tick::disabled(on)).pixels;
                let quiet_focus = drawn(pal, Tick::disabled(on).with_focus()).pixels;
                assert_eq!(quiet, quiet_focus, "a disabled box took the keyboard");
            }
        }
    }

    /// `replace_ui::tick_box` as the editor draws it today, kept here as the shape this box must
    /// keep: adopting the shared one changes no pixel of the Replace-in-files screen.
    fn editor_tick(p: &mut Painter, pal: &Palette, r: Rect, on: bool) {
        if on {
            p.rbox(r, 4.0, pal.accent);
            p.icon(glyph::CHECK, 11.0, r.cx(), r.cy(), pal.on_accent);
        } else {
            p.frame(r, 4.0, pal.field, mix(pal.line, pal.text, 0.3));
        }
    }

    #[test]
    fn the_tick_box_draws_as_the_editor_draws_it_today() {
        for pal in [&LIGHT, &DARK] {
            for on in [false, true] {
                let mut before = Bitmap::new(40, 40);
                let mut gfx = Gfx::new();
                let mut p = Painter::new(&mut before, &mut gfx, 1.0);
                p.fill(Rect::new(0.0, 0.0, 40.0, 40.0), pal.popup);
                editor_tick(&mut p, pal, Rect::new(12.0, 12.0, TICK, TICK), on);
                assert_eq!(
                    before.pixels,
                    drawn(pal, Tick::new(on)).pixels,
                    "on {on}: the shared box draws elsewhere"
                );
            }
        }
    }
}

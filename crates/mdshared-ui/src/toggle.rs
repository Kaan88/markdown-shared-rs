//! A toggle switch on its own: the Windows 11 pill with a knob at the end that says on, the one
//! the settings dialog ([`settings::Form`](crate::settings::Form)) draws in its toggle rows, for
//! a window that is not a settings dialog.
//!
//! The model, [`Toggle`], holds the value and whether a press on the switch is under way. The
//! caller owns the rectangle (passed in to every call, so nothing goes stale after a resize), the
//! keyboard focus, the label beside the switch and what a change means. Events go in and come
//! back as plain answers: [`Toggle::key`] (Space turns it over), [`Toggle::press`] and
//! [`Toggle::release`] (a click turns it over when the button goes up on the switch it went down
//! on), [`Toggle::set`]. Drawing is [`draw_toggle`], and [`draw_toggle_animated`], whose knob
//! slides and whose fill fades in; at rest that is [`draw_toggle`] pixel for pixel.
//!
//! The pixels are the settings dialog's: both draw the switch with the same function, and a test
//! draws a form's toggle row and this switch over the same ground and compares every pixel.
//! That the dialogs still draw what they drew before the function was shared is tested against
//! frozen copies of the old code (`settings::unchanged` for the single-page form, a frozen copy
//! in this module's tests for the categorised one). The
//! focus ring is the exception: the dialog paints its own ring with the row's colour inside it,
//! and this switch uses [`focus::draw_ring`](crate::focus::draw_ring), which needs to know
//! nothing of what is behind it.
//!
//! Deliberately not here:
//! - the label and the "On"/"Off" text a Windows switch can show beside it, which the caller
//!   draws with the text it wants;
//! - Left and Right, and Enter: Space is the key of a switch, as on Windows;
//! - a focus model: the caller passes [`Look::focused`] (see [`focus`](crate::focus));
//! - dragging the knob across, which a Windows switch allows and a click covers;
//! - what a screen reader is told. The caller builds the node with `a11y::switch` (feature
//!   `a11y`): a toggle button, the state from [`Toggle::on`], and the name and
//!   the rectangle from the caller, which has the label and passes the rectangle to every call.
//!
//! ```text
//! // events
//! if toggle.key(&key, mods) { apply(toggle.on()) }
//! toggle.press(r, x, y);
//! if toggle.release(r, x, y) { apply(toggle.on()) }
//! // frame
//! let look = Look { hovered: toggle.hit(r, mx, my), pressed: toggle.pressed(), ..Look::default() };
//! draw_toggle_animated(&mut p, &pal, &mut anim, "wrap", r, &toggle, look);
//! ```

use crate::anim::{Animator, AsId, Id, fluent};
use crate::focus::draw_ring;
use crate::gfx::{Painter, Rect, mix};
use crate::keys::{KeyName, Mods};
use crate::theme::Palette;

/// The width of the switch, in logical px, as the settings dialog draws it.
pub const TOGGLE_W: f32 = 40.0;
/// The height of the switch, in logical px.
pub const TOGGLE_H: f32 = 20.0;

/// How much the disabled look washes the switch with the popup colour.
const WASH: f32 = 0.55;

/// A switch's value and the press under way on it. `Copy`: it is two flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Toggle {
    on: bool,
    pressed: bool,
}

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl crate::press::LetGo for Toggle {
    fn let_go(&mut self) -> bool {
        self.cancel()
    }
}

impl Toggle {
    /// A switch that is `on` or off, with no press under way.
    pub fn new(on: bool) -> Toggle {
        Toggle { on, pressed: false }
    }

    /// Whether the switch is on.
    pub fn on(&self) -> bool {
        self.on
    }

    /// Sets the value, for a change made elsewhere (the setting was changed in a menu). Returns
    /// true if the value changed.
    pub fn set(&mut self, on: bool) -> bool {
        let changed = self.on != on;
        self.on = on;
        changed
    }

    /// Whether a press went down on the switch and the button has not gone up yet: the caller
    /// draws [`Look::pressed`] from this while the pointer is still on it.
    pub fn pressed(&self) -> bool {
        self.pressed
    }

    /// Whether `(x, y)` is on the switch in `r`. A rectangle or a point that is not finite, and a
    /// rectangle with no area, is never hit.
    pub fn hit(&self, r: Rect, x: f32, y: f32) -> bool {
        usable(r) && x.is_finite() && y.is_finite() && r.contains(x, y)
    }

    /// A key while the keyboard is on the switch. Space, with no Ctrl or Alt, turns it over and
    /// returns true; every other key returns false and changes nothing, so the caller can give
    /// it to someone else (Tab to the focus model, say).
    pub fn key(&mut self, key: &KeyName, mods: Mods) -> bool {
        if *key == KeyName::Space && !mods.ctrl && !mods.alt && !mods.control {
            self.on = !self.on;
            self.pressed = false;
            return true;
        }
        false
    }

    /// The button went down at `(x, y)`. On the switch in `r`, the press is remembered and the
    /// answer is true (draw the pressed look); elsewhere any earlier press is dropped and the
    /// answer is false. The value does not change until [`release`](Self::release).
    pub fn press(&mut self, r: Rect, x: f32, y: f32) -> bool {
        self.pressed = self.hit(r, x, y);
        self.pressed
    }

    /// The button went up at `(x, y)`. If the press went down on the switch and the pointer is
    /// still on it, the switch turns over and the answer is true. Otherwise nothing changes and
    /// the answer is false. Either way the press is over.
    pub fn release(&mut self, r: Rect, x: f32, y: f32) -> bool {
        let was = std::mem::take(&mut self.pressed);
        if was && self.hit(r, x, y) {
            self.on = !self.on;
            return true;
        }
        false
    }

    /// Drops a press under way without changing the value (the window lost the pointer).
    /// Returns true if there was one.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) -> bool {
        std::mem::take(&mut self.pressed)
    }
}

/// How a switch is drawn just now, from the caller's own state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The pointer is over it: the knob grows and the colours lighten, as in the dialog.
    pub hovered: bool,
    /// The button is down on it: the knob grows a little more.
    pub pressed: bool,
    /// The keyboard is on it: the focus ring round the pill.
    pub focused: bool,
    /// It cannot be changed: drawn with no hover or press look and no ring, washed with the
    /// popup colour as the settings dialog draws a disabled row. That is right on a popup, a
    /// dialog or a card; on another ground the wash shows as a faint halo one px wide.
    pub disabled: bool,
}

/// Draws the switch in `r` (normally [`TOGGLE_W`] by [`TOGGLE_H`]): an accent pill with the
/// knob at the right when on, a field-coloured pill with an edge and the knob at the left when
/// off. It draws only inside `r`, but for the focus ring, which lies three px outside it, and
/// the disabled wash, one px outside. A rectangle that is not finite or has no area draws
/// nothing. It changes no state.
pub fn draw_toggle(p: &mut Painter, pal: &Palette, r: Rect, toggle: &Toggle, look: Look) {
    draw_at(p, pal, r, if toggle.on { 1.0 } else { 0.0 }, look);
}

/// [`draw_toggle`] with motion: when the value turns over, the knob slides to the other end
/// ([`fluent::MOVE`]) while the accent fill fades in or out under it and the knob's colour turns.
/// `id` names this switch in `anim`. At rest, and on every frame when the animator does not
/// animate, it draws exactly what [`draw_toggle`] draws; a switch first seen is at rest. The
/// hover and press looks change at once, as in the dialog.
pub fn draw_toggle_animated(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    r: Rect,
    toggle: &Toggle,
    look: Look,
) {
    let t = anim.toggle(Id::new(id).with("on"), toggle.on, fluent::MOVE);
    draw_at(p, pal, r, t, look);
}

/// An opt-in look for a switch. With `filled` off it draws the usual switch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToggleStyle {
    /// Use a filled track and a white knob with its own shadow.
    pub filled: bool,
    /// Soft depth lights the upper inside edge of the on track.
    pub finish: crate::controls::surface::Finish,
    /// The transition the knob takes.
    pub motion: crate::controls::surface::MotionStyle,
    /// Press-in shrinks the switch to 90%. The other press styles leave it still.
    pub press: crate::controls::surface::PressStyle,
    /// The palette is from a high-contrast theme. Use the toolkit's normal switch.
    pub high_contrast: bool,
}

/// Draws a switch in its usual box or with a filled track and sliding white knob. A first
/// draw and reduced motion show the knob at the selected end. The caller owns the input
/// and the geometry. Use [`TOGGLE_W`] and [`TOGGLE_H`] for the original hit rectangle.
pub fn draw_toggle_styled(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    toggle: &Toggle,
    look: Look,
    style: ToggleStyle,
    mut anim: Option<(&mut Animator, Id)>,
) {
    use crate::controls::{button, surface};
    if !style.filled || button::high_contrast(pal, style.high_contrast) {
        return match anim {
            Some((anim, id)) if style.motion != surface::MotionStyle::None => {
                let t = anim.toggle(id.with("on"), toggle.on, style.motion.transition());
                draw_at(p, pal, r, t, look);
            }
            _ => draw_toggle(p, pal, r, toggle, look),
        };
    }
    if !usable(r) {
        return;
    }
    let hit = r;
    let r = if look.disabled {
        r
    } else {
        style
            .press
            .indicator_pose(
                look.pressed && look.hovered,
                style.motion,
                anim.as_mut().map(|(anim, id)| (&mut **anim, *id)),
            )
            .rect(r)
    };
    let target: f32 = if toggle.on { 1.0 } else { 0.0 };
    let t = anim.map_or(target, |(anim, id)| {
        anim.value(id.with("filled switch"), target, style.motion.transition())
    });
    let coverage = t.clamp(0.0, 1.0);
    let radius = r.h / 2.0;
    let track = crate::gfx::mix(pal.hover, pal.accent, coverage);
    let track = if look.disabled {
        crate::gfx::mix(track, pal.popup, 0.6)
    } else {
        track
    };
    p.rbox(r, radius, track);
    if !look.disabled && style.finish == surface::Finish::SoftDepth {
        surface::top_light(
            p,
            r.inset(1.0),
            radius - 1.0,
            [255; 3],
            surface::Depth::Selected.top_alpha(pal.dark) * coverage,
        );
    }
    let clip = p.clip(r);
    let size = (r.h * 0.8).min(r.w * 0.8);
    let pad = (r.h * 0.1).min((r.w - size) / 2.0);
    let travel = r.w - 2.0 * pad - size;
    let x = r.x + (pad + travel * t).clamp(0.0, (r.w - size).max(0.0));
    let knob = Rect::new(x, r.cy() - size / 2.0, size, size);
    if !look.disabled {
        p.soft_shadow(
            knob,
            size / 2.0,
            &[crate::gfx::Shade::new(0.0, 1.0, 3.0, 0.40)],
            1.0,
        );
    }
    let ink = if look.disabled {
        crate::gfx::mix([255; 3], pal.popup, 0.6)
    } else {
        [255; 3]
    };
    p.rbox(knob, size / 2.0, ink);
    p.restore(clip);
    if !look.disabled && look.focused {
        draw_ring(p, pal, hit, hit.h / 2.0);
    }
}

/// The settings dialog's switch with the knob `t` of the way from off to on, for the motion of
/// `settings::Form::draw_animated`: [`draw_at`] with no ring and not disabled, the knob and its
/// room at the ends scaled by `k` as [`switch_scaled`] scales them (1 for the kit's switch).
pub(crate) fn switch_at_scaled(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    t: f32,
    hovered: bool,
    pressed: bool,
    k: f32,
) {
    let look = Look {
        hovered,
        pressed,
        ..Look::default()
    };
    draw_at_scaled(p, pal, r, t, look, k);
}

/// The switch with the knob `t` of the way from off (0) to on (1). At 0 and 1 this is exactly
/// the settings dialog's switch.
fn draw_at(p: &mut Painter, pal: &Palette, r: Rect, t: f32, look: Look) {
    draw_at_scaled(p, pal, r, t, look, 1.0);
}

/// [`draw_at`] with the knob and its room at the ends scaled by `k` ([`switch_scaled`]).
fn draw_at_scaled(p: &mut Painter, pal: &Palette, r: Rect, t: f32, look: Look, k: f32) {
    if !usable(r) {
        return;
    }
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    let live = !look.disabled;
    if look.focused && live {
        draw_ring(p, pal, r, r.h / 2.0);
    }
    let (hovered, pressed) = (look.hovered && live, look.pressed && live);
    if t <= 0.0 || t >= 1.0 {
        switch_scaled(p, pal, r, t >= 1.0, hovered, pressed, k);
    } else {
        let k = scale(k);
        let knob = knob_size(hovered, pressed) * k;
        let (off_fill, off_edge) = off_colours(pal, hovered);
        p.frame(r, r.h / 2.0, off_fill, off_edge);
        p.rbox_a(r, r.h / 2.0, on_fill(pal, hovered), t);
        let from = r.x + 4.0 * k;
        let to = r.right() - 4.0 * k - knob;
        p.rbox(
            Rect::new(from + (to - from) * t, r.cy() - knob / 2.0, knob, knob),
            knob / 2.0,
            mix(pal.muted, pal.on_accent, t),
        );
    }
    if !live {
        p.rbox_a(r.inset(-1.0), r.h / 2.0, pal.popup, WASH);
    }
}

fn knob_size(hovered: bool, pressed: bool) -> f32 {
    if pressed {
        14.0
    } else if hovered {
        13.0
    } else {
        12.0
    }
}

fn on_fill(pal: &Palette, hovered: bool) -> crate::gfx::Rgb {
    if hovered {
        mix(pal.accent, pal.popup, 0.1)
    } else {
        pal.accent
    }
}

/// The fill and the edge of the pill when off.
fn off_colours(pal: &Palette, hovered: bool) -> (crate::gfx::Rgb, crate::gfx::Rgb) {
    let edge = if hovered {
        mix(pal.muted, pal.popup, 0.2)
    } else {
        mix(pal.muted, pal.popup, 0.35)
    };
    let fill = if hovered {
        mix(pal.field, pal.text, 0.05)
    } else {
        pal.field
    };
    (fill, edge)
}

/// The Windows 11 switch: a pill, with the knob at the end that says on. The settings dialog's
/// toggle rows draw with this; it is the drawing that was `settings::draw_toggle`, moved here
/// unchanged so that both draw the same pixels.
pub(crate) fn switch(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    on: bool,
    hovered: bool,
    pressed: bool,
) {
    switch_scaled(p, pal, r, on, hovered, pressed, 1.0);
}

/// [`switch`] with the knob and its 4 px of room at the ends scaled by `k`, for a switch drawn
/// taller or shorter than 20 px (`settings::Style::switch_size`: `k` is the height over 20).
/// At 1 it is [`switch`], pixel for pixel; a `k` that is not a finite number above zero is 1.
pub(crate) fn switch_scaled(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    on: bool,
    hovered: bool,
    pressed: bool,
    k: f32,
) {
    let k = scale(k);
    let knob = knob_size(hovered, pressed) * k;
    let room = 4.0 * k;
    if on {
        p.rbox(r, r.h / 2.0, on_fill(pal, hovered));
        p.rbox(
            Rect::new(r.right() - room - knob, r.cy() - knob / 2.0, knob, knob),
            knob / 2.0,
            pal.on_accent,
        );
    } else {
        let (fill, edge) = off_colours(pal, hovered);
        p.frame(r, r.h / 2.0, fill, edge);
        p.rbox(
            Rect::new(r.x + room, r.cy() - knob / 2.0, knob, knob),
            knob / 2.0,
            pal.muted,
        );
    }
}

/// A knob scale as drawn: `k`, or 1 when it is not a finite number above zero.
fn scale(k: f32) -> f32 {
    if k.is_finite() && k > 0.0 { k } else { 1.0 }
}

/// A rectangle that can be drawn and hit: finite, with both sides positive.
fn usable(r: Rect) -> bool {
    [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) && r.w > 0.0 && r.h > 0.0
}

#[cfg(test)]
#[path = "toggle_tests.rs"]
mod tests;

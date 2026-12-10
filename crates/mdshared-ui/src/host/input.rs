//! winit's input reduced to the toolkit's: device positions to logical px, buttons, the wheel,
//! the click count and key presses. Pure, so tests can drive it without a window.

use winit::event::{MouseButton, MouseScrollDelta};
use winit::keyboard::Key;

use super::{Button, Event, KeyPress, WHEEL_LINE};
use crate::clicks::ClickCounter;
use crate::keys::Mods;

#[cfg(test)]
pub(super) use crate::clicks::MAX_CLICKS;
pub(super) use crate::clicks::click_slop;
pub(super) type Clicks = ClickCounter<Button>;

/// Counts a press of `button` at `at`. When `forget` is set (the application called
/// [`Cx::forget_click`](super::Cx::forget_click)) the presses before are forgotten first, so this
/// one is 1, and the flag is cleared.
pub(super) fn count_press(
    clicks: &mut Clicks,
    forget: &mut bool,
    now: std::time::Instant,
    at: (f32, f32),
    button: Button,
    interval: std::time::Duration,
    slop: (f32, f32),
) -> u32 {
    if std::mem::take(forget) {
        clicks.reset();
    }
    clicks.press(now, at, button, interval, slop)
}

/// Reduce an ordinary pressed key, whether or not an IME composition is open. On Windows
/// winit handles composition results separately. A key handled by the IME is `Named(Process)`
/// with no text; it does not become an edit or a shortcut.
///
/// The context-menu key (`NamedKey::ContextMenu`) is [`Event::MenuKey`], not a key without a name.
pub(super) fn key(logical: &Key, mods: Mods, text: Option<&str>, repeat: bool) -> Event {
    if crate::keys::is_menu_key(logical) {
        return Event::MenuKey { mods, repeat };
    }
    Event::Key(KeyPress {
        name: crate::keys::key_name(logical),
        mods,
        text: text.map(str::to_owned),
        repeat,
    })
}

/// A scale that is a positive number, else 1.
pub(super) fn clean_scale(s: f64) -> f32 {
    if s.is_finite() && s > 0.0 {
        s as f32
    } else {
        1.0
    }
}

/// A device position as logical px. A position that is not a number is 0.
pub(super) fn logical(x: f64, y: f64, scale: f32) -> (f32, f32) {
    let s = f64::from(clean_scale(f64::from(scale)));
    let c = |v: f64| if v.is_finite() { (v / s) as f32 } else { 0.0 };
    (c(x), c(y))
}

/// A move of the window to `position` (winit's outer position, physical screen px) as
/// [`Event::Moved`], in logical px at `scale` (a scale that is not a positive number counts as
/// 1). `None` while the window is `minimized`: Windows moves a minimized window to a parking
/// place far off the screen, which is no place to remember.
pub(super) fn moved(position: (i32, i32), scale: f32, minimized: bool) -> Option<Event> {
    if minimized {
        return None;
    }
    let (x, y) = logical(f64::from(position.0), f64::from(position.1), scale);
    Some(Event::Moved { x, y })
}

/// winit's button as the toolkit's, `None` for the others.
pub(super) fn button(b: MouseButton) -> Option<Button> {
    Some(match b {
        MouseButton::Left => Button::Left,
        MouseButton::Right => Button::Right,
        MouseButton::Middle => Button::Middle,
        MouseButton::Back => Button::Back,
        MouseButton::Forward => Button::Forward,
        MouseButton::Other(_) => return None,
    })
}

/// The buttons the application was told went down ([`Event::Press`]) and not yet up: what the
/// host tells it was lost ([`Event::PressLost`]) when the window loses the keyboard with a
/// button still held. winit 0.30 on Windows sends no release then (`WM_CAPTURECHANGED` only
/// resets a count), so without it a drag would stay held until the next release, wherever and
/// whenever that comes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Held(u8);

/// The order the buttons are told in, and their bits.
const BUTTONS: [Button; 5] = [
    Button::Left,
    Button::Right,
    Button::Middle,
    Button::Back,
    Button::Forward,
];

fn bit(b: Button) -> u8 {
    1 << BUTTONS.iter().position(|&k| k == b).unwrap_or(0)
}

impl Held {
    /// Whether any button is held.
    pub(super) fn any(&self) -> bool {
        self.0 != 0
    }

    /// Whether `b` is held.
    pub(super) fn has(&self, b: Button) -> bool {
        self.0 & bit(b) != 0
    }

    /// `b` went down (and the application was told).
    pub(super) fn press(&mut self, b: Button) {
        self.0 |= bit(b);
    }

    /// `b` went up. A release of a button not held (one that came after it was lost, or a
    /// press the application was not told of) changes nothing.
    pub(super) fn release(&mut self, b: Button) {
        self.0 &= !bit(b);
    }

    /// Takes the buttons held, left, right, middle, back, forward in that order, and holds
    /// none.
    pub(super) fn take(&mut self) -> Vec<Button> {
        let held = std::mem::take(&mut self.0);
        BUTTONS
            .into_iter()
            .filter(|&b| held & bit(b) != 0)
            .collect()
    }
}

/// A wheel's movement as [`Event::Wheel`]: notches times [`WHEEL_LINE`], or a touchpad's device
/// px as logical px; Shift turns a vertical wheel sideways. winit's sign is kept: positive moves
/// the content right or down (a wheel turned away from the user).
pub(super) fn wheel(delta: MouseScrollDelta, scale: f32, shift: bool) -> Event {
    let (x, y, precise) = match delta {
        // A precision touchpad on Windows reports fractions of a line; a wheel, whole notches.
        MouseScrollDelta::LineDelta(x, y) => (
            f64::from(x) * f64::from(WHEEL_LINE),
            f64::from(y) * f64::from(WHEEL_LINE),
            [x, y].iter().any(|v| v.is_finite() && v.fract() != 0.0),
        ),
        MouseScrollDelta::PixelDelta(p) => {
            let (x, y) = logical(p.x, p.y, scale);
            (f64::from(x), f64::from(y), true)
        }
    };
    let (dx, dy) = crate::viewport::wheel_delta(x, y, shift);
    Event::Wheel {
        dx: dx as f32,
        dy: dy as f32,
        precise,
    }
}

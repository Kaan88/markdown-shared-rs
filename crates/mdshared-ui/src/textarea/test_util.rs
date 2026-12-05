//! What the text area's tests share: a window's `Gfx`, an area, a clock moved by hand, a
//! clipboard in memory and a tiny pseudo-random generator.

use std::time::{Duration, Instant};

use super::{Area, Outcome, TextArea};
use crate::gfx::{Face, Gfx, Rect};
use crate::keys::{KeyName, Mods};
use crate::textfield::context::Clipboard;

pub(super) const SIZE: f32 = 14.0;

/// An area 400 by 300 at the window's top left, monospace, scale 1.
pub(super) fn area() -> Area {
    Area::new(Rect::new(0.0, 0.0, 400.0, 300.0), Face::Mono, SIZE, 1.0)
}

/// An area `w` wide and `h` tall.
pub(super) fn sized(w: f32, h: f32) -> Area {
    Area::new(Rect::new(0.0, 0.0, w, h), Face::Mono, SIZE, 1.0)
}

pub(super) fn gfx() -> Gfx {
    Gfx::new()
}

/// A clipboard in memory: what it holds, and how often it was read and written.
#[derive(Default)]
pub(super) struct Fake {
    pub text: Option<String>,
    pub writes: usize,
}

impl Clipboard for Fake {
    fn may_have_text(&mut self) -> bool {
        self.text.is_some()
    }

    fn read(&mut self, limit: usize) -> Option<String> {
        self.text.clone().filter(|t| t.len() <= limit)
    }

    fn read_first_line(&mut self, limit: usize, _secret: bool) -> Option<String> {
        self.read(limit)
            .map(|t| t.lines().next().unwrap_or("").to_owned())
    }

    fn write(&mut self, text: &str) -> bool {
        self.writes += 1;
        self.text = Some(text.to_owned());
        true
    }
}

pub(super) fn none() -> Mods {
    Mods::default()
}

pub(super) fn ctrl() -> Mods {
    Mods {
        ctrl: true,
        ..Mods::default()
    }
}

/// The modifier that makes Left, Right, Backspace and Delete go by word on this platform:
/// Option on a Mac (where [`ctrl`] is Command, which means other things; see
/// [`crate::keys::text_key`]), Ctrl elsewhere.
pub(super) fn word() -> Mods {
    Mods {
        ctrl: !crate::keys::MAC,
        alt: crate::keys::MAC,
        ..Mods::default()
    }
}

pub(super) fn shift() -> Mods {
    Mods {
        shift: true,
        ..Mods::default()
    }
}

pub(super) fn ctrl_shift() -> Mods {
    Mods {
        ctrl: true,
        shift: true,
        ..Mods::default()
    }
}

/// A clock that starts at one instant and is moved by hand.
pub(super) struct Clock(pub Instant);

impl Clock {
    pub fn new() -> Clock {
        Clock(Instant::now())
    }

    pub fn later(&mut self, ms: u64) -> Instant {
        self.0 += Duration::from_millis(ms);
        self.0
    }
}

/// A text area with `text`, a fixed double-click time and distance, and the things a test
/// drives it with.
pub(super) struct Rig {
    pub a: TextArea,
    pub gfx: Gfx,
    pub area: Area,
    pub clip: Fake,
    pub clock: Clock,
}

impl Rig {
    pub fn new(text: &str) -> Rig {
        Rig::with(TextArea::with_text(text))
    }

    pub fn with(a: TextArea) -> Rig {
        Rig {
            a: a.timing(Duration::from_millis(500), (4.0, 4.0)),
            gfx: gfx(),
            area: area(),
            clip: Fake::default(),
            clock: Clock::new(),
        }
    }

    pub fn key(&mut self, key: KeyName, mods: Mods) -> Outcome {
        self.a
            .key_with(&mut self.gfx, self.area, &key, mods, None, &mut self.clip)
    }

    pub fn typed(&mut self, text: &str) -> Outcome {
        let key = text
            .chars()
            .next()
            .map_or(KeyName::Space, |c| KeyName::Char(c.to_ascii_lowercase()));
        self.a.key_with(
            &mut self.gfx,
            self.area,
            &key,
            none(),
            Some(text),
            &mut self.clip,
        )
    }

    /// Types each char of `text` as its own key.
    pub fn type_each(&mut self, text: &str) {
        for c in text.chars() {
            let s = c.to_string();
            if c == '\n' {
                self.key(KeyName::Enter, none());
            } else {
                self.typed(&s);
            }
        }
    }

    pub fn caret(&self) -> usize {
        self.a.caret().0
    }

    /// The caret's rectangle at the current scroll.
    pub fn caret_rect(&mut self) -> Rect {
        self.a
            .caret_rect(&mut self.gfx, self.area)
            .expect("a valid area")
    }

    pub fn press(&mut self, at: (f32, f32), mods: Mods) -> Outcome {
        let now = self.clock.later(1000);
        self.a.press(&mut self.gfx, self.area, at, mods, now)
    }

    /// A press soon after the last one, at the same place: a double or triple press.
    pub fn press_again(&mut self, at: (f32, f32)) -> Outcome {
        let now = self.clock.later(50);
        self.a.press(&mut self.gfx, self.area, at, none(), now)
    }

    pub fn drag(&mut self, at: (f32, f32)) -> Outcome {
        let now = self.clock.later(5);
        self.a.pointer_move(&mut self.gfx, self.area, at, now)
    }

    pub fn release(&mut self, at: (f32, f32)) -> Outcome {
        let now = self.clock.later(5);
        self.a.release(&mut self.gfx, self.area, at, now)
    }
}

/// A small linear congruential generator with a fixed seed, for pseudo-random edits.
pub(super) struct Lcg(pub u64);

impl Lcg {
    pub fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

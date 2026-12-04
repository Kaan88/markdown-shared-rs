//! Acceptance 2, motion: [`draw_tick_state_animated`] on a clock moved by hand.
//! `cargo test -p mdshared-ui check::state_motion_tests`.

use super::*;
use crate::anim::{Clock, ManualClock};
use crate::gfx::Gfx;
use crate::theme::LIGHT;
use mdshared_text::Bitmap;

const R: Rect = Rect {
    x: 12.0,
    y: 12.0,
    w: TICK,
    h: TICK,
};

/// Two animators on one clock, one driven by `draw_tick_animated` and one by
/// `draw_tick_state_animated`, so every frame can be compared.
struct Pair {
    clock: ManualClock,
    plain: Animator,
    state: Animator,
    gfx: Gfx,
}

impl Pair {
    fn new() -> Pair {
        Pair {
            clock: ManualClock::new(),
            plain: Animator::new(),
            state: Animator::new(),
            gfx: Gfx::new(),
        }
    }

    fn render(
        &mut self,
        anim_of: fn(&mut Pair) -> &mut Animator,
        draw: impl FnOnce(&mut Painter, &mut Animator),
    ) -> (Bitmap, bool) {
        let now = self.clock.now();
        let mut bmp = Bitmap::new(40, 40);
        let mut gfx = std::mem::take(&mut self.gfx);
        let anim = anim_of(self);
        anim.begin_frame(now);
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.fill(Rect::new(0.0, 0.0, 40.0, 40.0), LIGHT.popup);
            draw(&mut p, anim);
        }
        let more = anim.end_frame().is_some();
        self.gfx = gfx;
        (bmp, more)
    }

    /// One frame `ms` later: (what `draw_tick_animated` drew, what the state one drew, whether
    /// the state animator wants another frame).
    fn frame(&mut self, ms: u64, state: State, tick: Tick) -> (Bitmap, Bitmap, bool) {
        self.clock.advance_ms(ms);
        let on = state == State::Checked;
        let (plain, _) = self.render(
            |s| &mut s.plain,
            |p, a| draw_tick_animated(p, &LIGHT, a, "box", R, Tick { on, ..tick }),
        );
        let (drawn, more) = self.render(
            |s| &mut s.state,
            |p, a| draw_tick_state_animated(p, &LIGHT, a, "box", R, state, tick),
        );
        (plain, drawn, more)
    }
}

fn rest(state: State, tick: Tick) -> Bitmap {
    let mut bmp = Bitmap::new(40, 40);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.fill(Rect::new(0.0, 0.0, 40.0, 40.0), LIGHT.popup);
    draw_tick_state(&mut p, &LIGHT, R, state, tick);
    bmp
}

#[test]
fn checked_and_unchecked_fade_exactly_as_draw_tick_animated_does() {
    let mut pair = Pair::new();
    let tick = Tick::new(false);
    for (ms, state) in [
        (0, State::Unchecked),
        (0, State::Checked),
        (20, State::Checked),
        (40, State::Checked),
        (60, State::Checked),
        (0, State::Unchecked),
        (30, State::Unchecked),
        (80, State::Unchecked),
    ] {
        let (plain, drawn, _) = pair.frame(ms, state, tick);
        assert_eq!(plain.pixels, drawn.pixels, "{state:?} after {ms} ms");
    }
    // And the fade really passes through frames that are neither end.
    let mut pair = Pair::new();
    pair.frame(0, State::Unchecked, tick);
    pair.frame(0, State::Checked, tick);
    let (_, mid, more) = pair.frame(40, State::Checked, tick);
    assert!(more);
    assert_ne!(mid.pixels, rest(State::Checked, tick).pixels);
    assert_ne!(mid.pixels, rest(State::Unchecked, tick).pixels);
}

#[test]
fn mixed_is_drawn_at_rest_at_once_and_asks_for_no_more_frames() {
    let mut pair = Pair::new();
    let tick = Tick::new(false);
    pair.frame(0, State::Unchecked, tick);
    let (_, mixed, more) = pair.frame(0, State::Mixed, tick);
    assert!(!more);
    assert_eq!(mixed.pixels, rest(State::Mixed, tick).pixels);
    // Out of mixed to unchecked is immediate as well, with no fade from the old look.
    let (_, off, more) = pair.frame(1, State::Unchecked, tick);
    assert!(!more);
    assert_eq!(off.pixels, rest(State::Unchecked, tick).pixels);
}

#[test]
fn mixed_then_checked_draws_checked_at_rest_on_the_next_frame_and_never_flashes_empty() {
    let mut pair = Pair::new();
    let tick = Tick::new(false);
    pair.frame(0, State::Mixed, tick);
    pair.frame(10, State::Mixed, tick);
    for ms in [0, 1, 16] {
        let (_, checked, more) = pair.frame(ms, State::Checked, tick);
        assert!(!more, "after {ms} ms");
        assert_eq!(checked.pixels, rest(State::Checked, tick).pixels);
    }
    // The same the other way: a tick that was checked turns mixed at once.
    let (_, mixed, more) = pair.frame(0, State::Mixed, tick);
    assert!(!more);
    assert_eq!(mixed.pixels, rest(State::Mixed, tick).pixels);
}

#[test]
fn the_focus_and_the_quiet_look_pass_through_the_animated_state() {
    for tick in [
        Tick::new(false).with_focus(),
        Tick::disabled(false),
        Tick::disabled(true).with_focus(),
    ] {
        for state in [State::Checked, State::Unchecked, State::Mixed] {
            let mut pair = Pair::new();
            let (_, first, _) = pair.frame(0, state, tick);
            assert_eq!(first.pixels, rest(state, tick).pixels, "{state:?} {tick:?}");
        }
    }
}

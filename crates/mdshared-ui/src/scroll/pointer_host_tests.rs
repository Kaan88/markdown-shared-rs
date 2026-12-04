//! The window host's side of the bar pointer's tests: events routed without a window.

use super::*;
use crate::host::{Button, Event};

fn press(x: f32, y: f32, button: Button) -> Event {
    Event::Press {
        x,
        y,
        button,
        clicks: 1,
    }
}

fn dragging() -> (Viewport, BarPointer, (f32, f32)) {
    let mut v = vp();
    let b = bars_of(&v);
    let (x, y) = mid(down(b).1);
    let mut p = BarPointer::new();
    let out = p.route(&mut v, b, t0(), &press(x, y, Button::Left));
    assert!(out.over);
    let bs = bars_of(&v);
    let out = p.route(&mut v, bs, t0(), &Event::PointerMove { x, y: y + 50.0 });
    assert!(out.scrolled);
    (v, p, (x, y))
}

#[test]
fn press_lost_ends_the_drag_and_the_next_move_scrolls_nothing() {
    for lost in [
        Event::PressLost {
            button: Button::Left,
        },
        Event::Focus(false),
        Event::Scale(1.5),
    ] {
        let (mut v, mut p, (x, y)) = dragging();
        let at = v.offset;
        let bs = bars_of(&v);
        let out = p.route(&mut v, bs, t0(), &lost);
        assert!(!out.over && out.changed, "{lost:?}");
        assert_eq!(p.held(), None);
        assert_eq!(v.offset, at);
        let bs = bars_of(&v);
        let out = p.route(&mut v, bs, t0(), &Event::PointerMove { x, y: y + 100.0 });
        assert!(!out.scrolled);
        assert_eq!(v.offset, at);
    }
}

#[test]
fn a_release_after_a_cancel_is_not_taken() {
    let (mut v, mut p, (x, y)) = dragging();
    let bs = bars_of(&v);
    let _ = p.route(&mut v, bs, t0(), &Event::Focus(false));
    let up = Event::Release {
        x,
        y,
        button: Button::Left,
    };
    let bs = bars_of(&v);
    let out = p.route(&mut v, bs, t0(), &up);
    assert_eq!(out, BarOutcome::default());
}

#[test]
fn the_timer_is_cancelled_when_nothing_is_held() {
    let mut v = vp();
    let b = bars_of(&v);
    let (track, _) = down(b);
    let (x, y) = (track.cx(), track.bottom() - 1.0);
    let now = t0();
    let mut p = BarPointer::new();
    let _ = p.route(&mut v, b, now, &press(x, y, Button::Left));
    assert_eq!(p.deadline(), Some(now + REPEAT_DELAY));
    let bs = bars_of(&v);
    let _ = p.route(
        &mut v,
        bs,
        now,
        &Event::PressLost {
            button: Button::Left,
        },
    );
    assert_eq!(p.deadline(), None);
    // The same for a release.
    let bs = bars_of(&v);
    let _ = p.route(&mut v, bs, now, &press(x, y, Button::Left));
    let up = Event::Release {
        x,
        y,
        button: Button::Left,
    };
    let bs = bars_of(&v);
    let _ = p.route(&mut v, bs, now, &up);
    assert_eq!(p.deadline(), None);
}

#[test]
fn other_buttons_on_the_bar_are_over_and_move_nothing_and_leaving_clears_the_hover() {
    let mut v = vp();
    v.offset = (50.0, 60.0);
    let b = bars_of(&v);
    let (x, y) = mid(down(b).1);
    let mut p = BarPointer::new();
    for button in [Button::Right, Button::Middle, Button::Back] {
        let out = p.route(&mut v, b, t0(), &press(x, y, button));
        assert!(out.over && !out.changed && !out.scrolled);
        let out = p.route(&mut v, b, t0(), &Event::Release { x, y, button });
        assert!(out.over && !out.scrolled);
        let out = p.route(&mut v, b, t0(), &press(5.0, 5.0, button));
        assert_eq!(out, BarOutcome::default());
    }
    assert_eq!(v.offset, (50.0, 60.0));
    assert_eq!(p.held(), None);
    let _ = p.route(&mut v, b, t0(), &Event::PointerMove { x, y });
    assert_eq!(p.hovered(), Some(Bar::Down));
    let out = p.route(&mut v, b, t0(), &Event::PointerLeave);
    assert!(!out.over && out.changed);
    assert_eq!(p.hovered(), None);
    // An event that is not about the pointer is nothing.
    assert_eq!(
        p.route(&mut v, b, t0(), &Event::Theme { dark: true }),
        BarOutcome::default()
    );
}

#[test]
fn a_scroll_area_routes_events_to_its_bars() {
    let card = Rect::new(0.0, 0.0, 300.0, 200.0);
    let mut a = area_of((1000.0, 2000.0), (300.0, 200.0));
    let (x, y) = mid(down(a.bars(card)).1);
    let now = t0();
    let out = a.route(card, now, &press(x, y, Button::Left));
    assert!(out.over);
    let out = a.route(card, now, &Event::PointerMove { x, y: y + 40.0 });
    assert!(out.scrolled && a.offset().1 > 0.0);
    let _ = a.route(card, now, &Event::Focus(false));
    assert_eq!(a.dragging(), None);
    assert_eq!(a.bar_timer(), BAR_TIMER);
}

#[test]
fn a_right_press_taken_on_the_bar_takes_its_release_wherever_it_lands() {
    let mut v = vp();
    let b = bars_of(&v);
    let (x, y) = mid(down(b).1);
    let mut p = BarPointer::new();
    for button in [Button::Right, Button::Middle] {
        let _ = p.route(&mut v, b, t0(), &press(x, y, button));
        let out = p.route(
            &mut v,
            b,
            t0(),
            &Event::Release {
                x: 5.0,
                y: 5.0,
                button,
            },
        );
        assert!(out.over, "{button:?}");
        // Taken once: the next release off the bar is not the bar's.
        let out = p.route(
            &mut v,
            b,
            t0(),
            &Event::Release {
                x: 5.0,
                y: 5.0,
                button,
            },
        );
        assert!(!out.over);
        // A press off the bar leaves its release to the row.
        let _ = p.route(&mut v, b, t0(), &press(5.0, 5.0, button));
        let out = p.route(
            &mut v,
            b,
            t0(),
            &Event::Release {
                x: 5.0,
                y: 5.0,
                button,
            },
        );
        assert!(!out.over);
    }
}

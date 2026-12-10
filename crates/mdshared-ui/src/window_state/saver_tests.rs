use super::super::{Monitor, MonitorId, restore_setting};
use super::*;
use crate::anim::{Clock, ManualClock};
use crate::gfx::Rect;

fn state(x: f32, maximized: bool) -> WindowState {
    WindowState {
        rect: Rect::new(x, 50.0, 1200.0, 800.0),
        maximized,
        scale: 1.0,
        monitor: MonitorId::new(Some("A".to_owned()), (0, 0), (1920, 1080)),
    }
}

fn screen(name: &str, at: (i32, i32), size: (u32, u32), scale: f32) -> Monitor {
    Monitor {
        name: Some(name.to_owned()),
        position: at,
        size,
        scale,
        work: Rect::new(0.0, 0.0, size.0 as f32 / scale, size.1 as f32 / scale),
    }
}

const MS: Duration = Duration::from_millis(1);

#[test]
fn a_new_saver_waits_for_nothing_and_asks_for_no_wake_up() {
    let clock = ManualClock::new();
    let mut saver = Saver::new();
    assert_eq!(saver.delay(), SAVE_DELAY);
    assert_eq!(saver.deadline(), None);
    assert_eq!(saver.saved(), None);
    assert!(!saver.due(clock.now()));
    assert_eq!(saver.settle(clock.now(), Some(&state(100.0, false))), None);
    assert_eq!(saver.saved(), None, "nothing was captured without a change");
}

#[test]
fn a_change_is_captured_once_the_window_has_been_still_for_the_delay() {
    let clock = ManualClock::new();
    let mut saver = Saver::new();
    let s = state(100.0, false);
    let at = saver.changed(clock.now());
    assert_eq!(at, clock.now() + SAVE_DELAY);
    assert_eq!(saver.deadline(), Some(at));

    clock.advance(SAVE_DELAY - MS);
    assert!(!saver.due(clock.now()));
    assert_eq!(saver.settle(clock.now(), Some(&s)), None);
    assert_eq!(saver.deadline(), Some(at), "the change goes on waiting");

    clock.advance(MS);
    assert!(saver.due(clock.now()));
    assert_eq!(saver.settle(clock.now(), Some(&s)), Some(s.to_setting()));
    assert_eq!(saver.deadline(), None);
    assert_eq!(saver.saved(), Some(s.to_setting().as_str()));
    // The wake-up coming twice hands nothing out again.
    assert_eq!(saver.settle(clock.now(), Some(&s)), None);
}

#[test]
fn every_change_during_a_drag_moves_the_capture_later() {
    let clock = ManualClock::new();
    let mut saver = Saver::new().with_delay(Duration::from_millis(300));
    let t0 = clock.now();
    let mut last = t0;
    // A drag: a move every 16 ms for two seconds. Nothing is captured on the way.
    for i in 0..125 {
        last = saver.changed(clock.now());
        assert_eq!(last, clock.now() + Duration::from_millis(300));
        assert_eq!(
            saver.settle(clock.now(), Some(&state(i as f32, false))),
            None,
            "step {i}"
        );
        clock.advance(Duration::from_millis(16));
    }
    assert!(!saver.due(clock.now()));
    clock.set(last - t0);
    let end = state(124.0, false);
    assert_eq!(
        saver.settle(clock.now(), Some(&end)),
        Some(end.to_setting())
    );
}

#[test]
fn a_value_that_is_already_saved_is_not_handed_out_again() {
    let clock = ManualClock::new();
    let s = state(100.0, false);
    let mut saver = Saver::new().with_saved(&s.to_setting());
    saver.changed(clock.now());
    clock.advance(SAVE_DELAY);
    assert_eq!(
        saver.settle(clock.now(), Some(&s)),
        None,
        "moved and put back"
    );
    assert_eq!(saver.deadline(), None, "but the wait is over");

    // Maximized is a different value.
    let max = state(100.0, true);
    saver.changed(clock.now());
    clock.advance(SAVE_DELAY);
    assert_eq!(
        saver.settle(clock.now(), Some(&max)),
        Some(max.to_setting())
    );
}

#[test]
fn a_window_that_cannot_be_measured_keeps_the_value_saved_before() {
    let clock = ManualClock::new();
    let s = state(100.0, false);
    let mut saver = Saver::new().with_saved(&s.to_setting());
    saver.changed(clock.now());
    clock.advance(SAVE_DELAY);
    // Minimized, or Wayland: no state.
    assert_eq!(saver.settle(clock.now(), None), None);
    assert_eq!(saver.deadline(), None);
    assert_eq!(saver.saved(), Some(s.to_setting().as_str()));
    assert_eq!(saver.flush(None), None);
    assert_eq!(saver.saved(), Some(s.to_setting().as_str()));
}

#[test]
fn closing_takes_a_change_that_was_still_waiting_and_one_nobody_told_of() {
    let clock = ManualClock::new();
    let a = state(100.0, false);
    let b = state(300.0, false);
    let mut saver = Saver::new().with_saved(&a.to_setting());
    saver.changed(clock.now());
    clock.advance(MS);
    assert_eq!(saver.flush(Some(&b)), Some(b.to_setting()));
    assert_eq!(saver.deadline(), None);
    // Nothing waiting, same place: nothing to write.
    assert_eq!(saver.flush(Some(&b)), None);
    // Nothing waiting, another place: still caught.
    assert_eq!(saver.flush(Some(&a)), Some(a.to_setting()));
}

#[test]
fn nonsense_delays_and_values_are_taken_without_panicking() {
    let clock = ManualClock::new();
    let now = clock.now();
    let mut zero = Saver::new().with_delay(Duration::ZERO);
    assert_eq!(zero.changed(now), now);
    assert!(zero.due(now));

    let mut huge = Saver::new().with_delay(Duration::MAX);
    assert_eq!(huge.delay(), Duration::from_secs(3600));
    assert_eq!(huge.changed(now), now + Duration::from_secs(3600));

    // A saved value that is not a window's place is only compared.
    let mut odd = Saver::new().with_saved("\u{0}; not a place =;;=");
    odd.changed(now);
    let s = WindowState {
        rect: Rect::new(f32::NAN, f32::INFINITY, -1.0, 0.0),
        maximized: false,
        scale: f32::NAN,
        monitor: MonitorId::new(None, (i32::MIN, i32::MAX), (0, u32::MAX)),
    };
    let value = odd.settle(now + SAVE_DELAY, Some(&s));
    assert_eq!(value, Some(s.to_setting()));
    // What was written for a nonsense state does not read back as a place.
    assert_eq!(
        restore_setting(&value.unwrap(), &[screen("A", (0, 0), (1920, 1080), 1.0)]),
        None
    );
}

#[test]
fn the_saver_agrees_with_a_plain_model_on_random_changes_and_wake_ups() {
    // The plain model: the instant of the last change, and the value last written.
    let clock = ManualClock::new();
    let delay = Duration::from_millis(200);
    let mut saver = Saver::new().with_delay(delay);
    let mut last_change: Option<Instant> = None;
    let mut written: Option<String> = None;
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = |n: u64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    for step in 0..4000 {
        clock.advance(Duration::from_millis(next(150)));
        let now = clock.now();
        let s = state(next(4) as f32 * 10.0, next(2) == 0);
        match next(4) {
            0 | 1 => {
                saver.changed(now);
                last_change = Some(now);
            }
            2 => {
                let want = match last_change {
                    Some(t) if t + delay <= now => {
                        last_change = None;
                        let v = s.to_setting();
                        (written.as_deref() != Some(v.as_str())).then(|| {
                            written = Some(v.clone());
                            v
                        })
                    }
                    _ => None,
                };
                assert_eq!(saver.settle(now, Some(&s)), want, "step {step}");
            }
            _ => {
                last_change = None;
                let v = s.to_setting();
                let want = (written.as_deref() != Some(v.as_str())).then(|| {
                    written = Some(v.clone());
                    v
                });
                assert_eq!(saver.flush(Some(&s)), want, "step {step}");
            }
        }
        assert_eq!(
            saver.deadline(),
            last_change.map(|t| t + delay),
            "step {step}"
        );
        assert_eq!(saver.saved(), written.as_deref(), "step {step}");
    }
}

#[test]
fn a_saved_place_off_every_screen_comes_back_onto_one() {
    // Saved on a monitor to the right that is gone, far outside what is left.
    let gone = screen("B", (1920, 0), (2560, 1440), 1.0);
    let s = WindowState {
        rect: Rect::new(2000.0, 900.0, 800.0, 600.0),
        maximized: true,
        scale: 1.0,
        monitor: gone.id(),
    };
    let only = [screen("A", (0, 0), (1920, 1080), 1.0)];
    let p = restore_setting(&s.to_setting(), &only).expect("a monitor exists");
    assert_eq!(p.monitor, 0);
    assert!(p.maximized);
    assert_eq!((p.rect.w, p.rect.h), (800, 600));
    assert!(p.rect.x >= 0 && p.rect.x + p.rect.w as i32 <= 1920);
    assert!(p.rect.y >= 0 && p.rect.y + p.rect.h as i32 <= 1080);

    // The same monitor, but coordinates far off it in every direction, and a size larger than it.
    for (x, y) in [
        (-900_000.0, -900_000.0),
        (900_000.0, 900_000.0),
        (-5000.0, 40.0),
    ] {
        let s = WindowState {
            rect: Rect::new(x, y, 5000.0, 3000.0),
            maximized: false,
            scale: 1.0,
            monitor: only[0].id(),
        };
        let p = restore_setting(&s.to_setting(), &only).expect("a monitor exists");
        assert_eq!(
            (p.rect.x, p.rect.y, p.rect.w, p.rect.h),
            (0, 0, 1920, 1080),
            "from ({x}, {y})"
        );
    }
}

#[test]
fn a_value_that_does_not_read_or_no_monitor_gives_no_placement() {
    let only = [screen("A", (0, 0), (1920, 1080), 1.0)];
    for value in [
        "",
        " ",
        ";;;",
        "x=1",
        "garbage",
        "x=NaN;y=0;w=10;h=10;max=0;scale=1;mon=;monx=0;mony=0;monw=10;monh=10",
        "x=0;y=0;w=inf;h=10;max=0;scale=1;mon=;monx=0;mony=0;monw=10;monh=10",
        "x=0;y=0;w=10;h=10;max=2;scale=1;mon=;monx=0;mony=0;monw=10;monh=10",
        "x=0;y=0;w=10;h=10;max=0;scale=0;mon=;monx=0;mony=0;monw=10;monh=10",
        "x=0;y=0;w=10;h=10;max=0;scale=1;mon=;monx=0;mony=0;monw=0;monh=10",
        "x=1e30;y=0;w=10;h=10;max=0;scale=1;mon=;monx=0;mony=0;monw=10;monh=10",
    ] {
        assert_eq!(restore_setting(value, &only), None, "{value:?}");
    }
    let long = "x=".repeat(10_000);
    assert_eq!(restore_setting(&long, &only), None);
    let good = state(100.0, false).to_setting();
    assert!(restore_setting(&good, &only).is_some());
    assert_eq!(restore_setting(&good, &[]), None, "no monitor at all");
}

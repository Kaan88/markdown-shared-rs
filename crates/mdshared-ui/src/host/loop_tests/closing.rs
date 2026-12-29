//! Closing, the last window, and what comes too late.

use super::*;

#[test]
fn an_application_that_stays_without_a_window_hears_messages_and_opens_one_again() {
    staying(|r| {
        r.log();
        let proxy = r.driver.host.proxy.clone();
        r.cx(ONE, |cx| cx.close_window(ONE));
        r.settle();
        assert_eq!(
            r.log(),
            [
                (WindowKey::NONE, Said::Closed(ONE)),
                (WindowKey::NONE, Said::NoneLeft),
            ]
        );
        assert!(!r.ended);
        // At rest, with nothing to be seen.
        assert_eq!(r.on(|_, el| el.control_flow()), ControlFlow::Wait);
        assert!(!system::titles().contains(&"one".to_string()));
        // One for a window that has closed goes nowhere; one for the application arrives.
        let sent = proxy.send_to(ONE, Job(Box::new(|app, cx| app.got(cx, 1))));
        assert!(sent);
        assert!(proxy.send(Job(Box::new(|app, cx| {
            app.got(cx, 2);
            assert_eq!(cx.windows(), Vec::new());
            // What is asked of no window does nothing: the one that stands in stays unseen.
            cx.show_window();
            cx.toggle_maximize();
            cx.minimize();
            cx.restore();
            assert!(!cx.restore_place("v1 10 10 200 200 0"));
            assert_eq!(cx.window().is_visible(), Some(false));
            cx.request_redraw_all();
            assert!(!cx.close_window(cx.window_key()));
            cx.open_window(titled("again")).unwrap();
        }))));
        r.settle();
        let two = WindowKey(2);
        let log = r.log();
        assert_eq!(log[0], (WindowKey::NONE, Said::Got(2)));
        assert!(log.contains(&(two, Said::Presented(true))), "{log:?}");
        assert!(log[1..].iter().all(|(k, _)| *k == two), "{log:?}");
        // From now on it stands for the application, and has messages of its own.
        proxy.send(Job(Box::new(|app, cx| app.got(cx, 3))));
        proxy.send_to(two, Job(Box::new(|app, cx| app.got(cx, 4))));
        proxy.send_to(ONE, Job(Box::new(|app, cx| app.got(cx, 5))));
        r.settle();
        assert_eq!(r.log(), [(two, Said::Got(3)), (two, Said::Got(4))]);
        // And the last one is told again.
        r.cx(two, move |cx| cx.close_window(two));
        assert_eq!(
            r.log(),
            [
                (WindowKey::NONE, Said::Closed(two)),
                (WindowKey::NONE, Said::NoneLeft),
            ]
        );
    });
}

impl Probe {
    fn got(&mut self, cx: &mut Cx<'_, Job>, n: u32) {
        self.log.push((cx.window_key(), Said::Got(n)));
    }
}

#[test]
fn a_window_closed_in_its_own_timer_gets_no_later_one_and_the_others_do() {
    let probe = || Probe {
        on_timer: Some(Box::new(|cx, name| {
            if name == "a" {
                cx.close_window(cx.window_key());
            }
        })),
        ..Probe::default()
    };
    real(titled("one"), probe, |r| {
        let two = r.open(titled("two"));
        r.log();
        r.cx(two, move |cx| {
            let now = Instant::now();
            for name in ["a", "b"] {
                cx.timer_at(name, now);
            }
            cx.with_window(ONE, |cx| cx.timer_at("c", now + Duration::from_millis(20)));
        });
        let c = (ONE, Said::Timer("c".into()));
        r.until("the other window's timer", |h| h.app.log.contains(&c));
        let timers: Vec<_> = r
            .log()
            .into_iter()
            .filter(|(_, s)| matches!(s, Said::Timer(_)))
            .collect();
        assert_eq!(timers, [(two, Said::Timer("a".into())), c]);
    });
}

#[test]
fn a_window_the_system_destroys_counts_as_closed() {
    plain(|r| {
        let two = r.open(titled("two"));
        let three = r.open(titled("three").modal_to(ONE));
        r.log();
        for key in [two, three] {
            let h = r.hwnd(key);
            system::destroy(h);
            r.settle();
            assert_eq!(count(&r.log_of(ONE), &Said::Closed(key)), 1);
        }
        assert_eq!(r.cx(ONE, |cx| cx.windows()), [ONE]);
        let one = r.hwnd(ONE);
        assert!(system::enabled(one));
        r.open(titled("four"));
    });
}

#[test]
fn a_hand_over_window_outlives_every_other() {
    staying(|r| {
        let h = r.cx(ONE, |cx| {
            crate::host::run::hwnd(cx.app_window().unwrap()).unwrap()
        });
        r.log();
        r.cx(ONE, |cx| cx.close_window(ONE));
        r.settle();
        assert!(system::exists(h) && !system::visible(h));
        assert_eq!(r.log().len(), 2);
        let two = r.on(|host, el| {
            let mut key = None;
            host.with_app(el, |t| {
                t.call(Instant::now(), |_, cx| {
                    let again = crate::host::run::hwnd(cx.app_window().unwrap());
                    key = Some((cx.open_window(titled("two")).unwrap(), again));
                });
            });
            key.unwrap()
        });
        assert_eq!(two, (WindowKey(2), Some(h)));
    });
}

#[test]
fn windows_that_open_windows_and_close_each_other_come_to_rest() {
    staying(|r| {
        // Thirty of them, each opened from the one before, every third a dialog of it.
        let mut last = ONE;
        for n in 0..30 {
            let config = match n % 3 {
                0 => titled("modal").modal_to(last),
                1 => titled("owned").owned_by(last),
                _ => titled("free"),
            };
            last = r.cx(last, move |cx| cx.open_window(config)).unwrap();
        }
        r.settle();
        assert_eq!(r.host().desk.book.len(), 31);
        assert_eq!(r.host().fonts.made(), 1);
        r.log();
        r.cx(last, |cx| {
            for key in cx.windows() {
                cx.close_window(key);
            }
        });
        r.settle();
        let log = r.log();
        let closed = |k: u64| {
            log.iter()
                .filter(|(_, s)| *s == Said::Closed(WindowKey(k)))
                .count()
        };
        assert!((1..=31).all(|k| closed(k) == 1), "{log:?}");
        assert_eq!(log.last().map(|(_, s)| s), Some(&Said::NoneLeft));
    });
}

#[test]
fn a_panic_caught_in_another_windows_call_leaves_that_window_open() {
    plain(|r| {
        let dialog = r.open(titled("two").modal_to(ONE));
        r.cx(ONE, move |cx| {
            let caught = catch_unwind(AssertUnwindSafe(|| {
                cx.with_window(dialog, |_| std::panic::resume_unwind(Box::new("stop")))
            }));
            assert!(caught.is_err());
            assert!(cx.is_open(dialog));
            assert!(cx.with_window(dialog, |_| ()).is_some(), "it is lost");
        });
        r.settle();
        r.cx(ONE, move |cx| cx.close_window(dialog));
        r.settle();
        let owner = r.hwnd(ONE);
        assert!(system::enabled(owner));
    });
}

#[test]
fn the_window_for_a_second_launch_is_made_once_also_from_another_windows_call() {
    staying(|r| {
        r.cx(ONE, |cx| cx.close_window(ONE));
        r.settle();
        let same = r.on(|host, el| {
            let mut same = false;
            host.with_app(el, |t| {
                t.call(Instant::now(), |_, cx| {
                    let h = crate::host::run::hwnd(cx.app_window().unwrap());
                    let two = cx.open_window(titled("two")).unwrap();
                    let again =
                        cx.with_window(two, |cx| crate::host::run::hwnd(cx.app_window().unwrap()));
                    same = again == Some(h);
                });
            });
            same
        });
        assert!(same, "a second one was made, and the first is gone");
    });
}

//! Which window has the keyboard after another one closed, was hidden or came back, and that
//! nothing the application hid or minimized comes back by it.

use super::*;

/// What a person does who presses "Yes" in the dialog `key`: `f`, in a call that came with it.
fn answer(r: &mut Real, key: WindowKey, f: impl FnOnce(&mut Cx<'_, Job>) + 'static) {
    assert_eq!(system::active(), r.hwnd(key), "the person works in it");
    r.cx(key, f);
    r.settle();
}

#[test]
fn a_dialog_that_closes_gives_the_keyboard_back_to_its_owner() {
    plain(|r| {
        let dialog = r.open(titled("two").modal_to(ONE));
        let owner = r.hwnd(ONE);
        answer(r, dialog, move |cx| {
            cx.close_window(dialog);
        });
        assert!(system::enabled(owner));
        assert_eq!(system::active(), owner);
    });
}

#[test]
fn an_owner_hidden_by_the_dialog_that_closes_stays_hidden() {
    plain(|r| {
        let dialog = r.open(titled("Keep running in the tray?").modal_to(ONE));
        let owner = r.hwnd(ONE);
        r.log();
        answer(r, dialog, move |cx| {
            cx.with_window(ONE, |cx| cx.hide_window());
            cx.close_window(dialog);
        });
        assert!(!system::visible(owner), "it came back");
        assert_ne!(system::active(), owner, "keys would go to a hidden window");
        assert!(r.cx(ONE, |cx| cx.hidden()));
        assert!(system::enabled(owner), "ready for when it is shown");
        assert_eq!(count(&r.log_of(ONE), &Said::Drew), 0);
        // Shown again by the application it is there, and takes input.
        r.cx(ONE, |cx| cx.show_window());
        r.settle();
        assert!(system::visible(owner));
        assert_eq!(system::active(), owner);
    });
}

#[test]
fn an_owner_minimized_while_its_dialog_closes_stays_minimized() {
    plain(|r| {
        let dialog = r.open(titled("two").modal_to(ONE));
        let owner = r.hwnd(ONE);
        answer(r, dialog, move |cx| {
            cx.with_window(ONE, |cx| cx.minimize());
            cx.close_window(dialog);
        });
        assert!(system::minimized(owner));
        assert!(system::enabled(owner));
        system::restore(owner);
        r.settle();
        assert!(!system::minimized(owner) && system::visible(owner));
    });
}

#[test]
fn a_dialog_closed_from_the_one_over_it_leaves_the_keyboard_to_the_owner_that_stays() {
    plain(|r| {
        let b = r.open(titled("B").modal_to(ONE));
        let c = r.open(titled("C").modal_to(b));
        let owner = r.hwnd(ONE);
        assert_eq!(system::active(), r.hwnd(c), "the person works in it");
        // Read when the host has done its part and before the two are destroyed, which winit does
        // by a message: the system then picks a window by itself, and may pick the right one.
        let given = r.on(move |host, el| {
            host.with(el, c, |t| {
                t.call(Instant::now(), |_, cx| {
                    cx.close_window(b);
                });
            });
            host.settle(el);
            system::active()
        });
        assert_eq!(given, owner, "the host gives it to the owner");
        r.settle();
        assert_eq!(r.cx(ONE, |cx| cx.windows()), [ONE]);
        assert!(system::enabled(owner));
        assert_eq!(system::active(), owner);
        // The same with the nearest owner that stays hidden: nothing comes back.
        let b = r.open(titled("B").modal_to(ONE));
        let c = r.open(titled("C").modal_to(b));
        answer(r, c, move |cx| {
            cx.with_window(ONE, |cx| cx.hide_window());
            cx.close_window(b);
        });
        assert!(!system::visible(owner));
    });
}

#[test]
fn a_dialog_that_closes_behind_another_window_takes_the_keyboard_from_nobody() {
    plain(|r| {
        let dialog = r.open(titled("two").modal_to(ONE));
        let free = r.open(titled("three"));
        let other = r.hwnd(free);
        assert_eq!(system::active(), other);
        r.cx(free, move |cx| cx.close_window(dialog));
        r.settle();
        assert_eq!(system::active(), other);
    });
}

#[test]
fn a_dialog_that_takes_the_place_of_another_has_the_keyboard() {
    plain(|r| {
        let first = r.open(titled("step 1").modal_to(ONE));
        r.log();
        answer(r, first, move |cx| {
            cx.open_window(titled("step 2").modal_to(ONE)).unwrap();
            cx.close_window(first);
        });
        let second = WindowKey(3);
        let (owner, h) = (r.hwnd(ONE), r.hwnd(second));
        assert!(system::visible(h) && !system::enabled(owner));
        assert_eq!(system::active(), h);
    });
}

#[test]
fn a_dialog_that_closes_beside_another_one_leaves_the_keyboard_to_that_one() {
    plain(|r| {
        let first = r.open(titled("first").modal_to(ONE));
        let second = r.open(titled("second").modal_to(ONE));
        r.log();
        answer(r, second, move |cx| {
            cx.close_window(second);
        });
        assert_eq!(system::active(), r.hwnd(first));
        let owner = r.hwnd(ONE);
        assert!(!system::enabled(owner));
        // Not by way of the owner, which would light up for a moment.
        let log = r.log_of(ONE);
        assert_eq!(count(&log, &Said::Told(Event::Focus(true))), 0, "{log:?}");
    });
}

#[test]
fn a_dialog_the_application_hides_gives_the_keyboard_to_its_owner() {
    plain(|r| {
        let dialog = r.open(titled("two").modal_to(ONE));
        let (owner, h) = (r.hwnd(ONE), r.hwnd(dialog));
        answer(r, dialog, |cx| cx.hide_window());
        assert!(system::enabled(owner) && !system::visible(h));
        assert_eq!(system::active(), owner);
        // Both hidden, in either order: neither comes back.
        r.cx(dialog, |cx| cx.show_window());
        r.settle();
        answer(r, dialog, |cx| {
            cx.hide_window();
            cx.with_window(ONE, |cx| cx.hide_window());
        });
        assert!(!system::visible(owner) && !system::visible(h));
    });
}

#[test]
fn a_window_that_comes_back_with_its_owner_leaves_the_keyboard_to_it() {
    plain(|r| {
        let tool = r.open(titled("tool").owned_by(ONE));
        let owner = r.hwnd(ONE);
        r.cx(ONE, |cx| cx.hide_window());
        r.settle();
        r.cx(ONE, |cx| cx.show_window());
        r.settle();
        let h = r.hwnd(tool);
        assert!(system::visible(owner) && system::visible(h));
        assert_eq!(system::active(), owner);
        // A dialog over it is the one to go on in.
        let dialog = r.open(titled("dialog").modal_to(ONE));
        r.cx(ONE, |cx| cx.hide_window());
        r.settle();
        r.cx(ONE, |cx| cx.show_window());
        r.settle();
        assert_eq!(system::active(), r.hwnd(dialog));
        assert!(!system::enabled(owner), "the dialog is still open");
    });
}

#[test]
fn an_owner_stays_disabled_whatever_is_done_to_it_until_its_dialog_goes() {
    plain(|r| {
        let owner = r.hwnd(ONE);
        type Act = fn(&mut Cx<'_, Job>);
        let hide: Act = |cx| cx.hide_window();
        let show: Act = |cx| cx.show_window();
        let toggle: Act = |cx| cx.toggle_maximize();
        let minimize: Act = |cx| cx.minimize();
        let restore: Act = |cx| cx.restore();
        let acts = [hide, show, toggle, toggle, minimize, restore];
        // However the dialog goes: closed, hidden first, or taken by the system.
        for end in 0..3 {
            let dialog = r.open(titled("dialog").modal_to(ONE));
            for (i, act) in acts.into_iter().enumerate() {
                r.cx(ONE, act);
                r.settle();
                assert!(!system::enabled(owner), "after act {i}");
                assert!(r.pane(ONE).st.blocked);
            }
            if end == 1 {
                r.cx(dialog, |cx| cx.hide_window());
                r.settle();
                assert!(system::enabled(owner), "free while it is hidden");
            }
            if end == 2 {
                system::destroy(r.hwnd(dialog));
            } else {
                r.cx(ONE, move |cx| cx.close_window(dialog));
            }
            r.settle();
            assert!(system::enabled(owner), "end {end}");
            // And it is not disabled again by the same acts.
            for (i, act) in acts.into_iter().enumerate() {
                r.cx(ONE, act);
                r.settle();
                assert!(system::enabled(owner), "after act {i}");
            }
        }
    });
}

#[test]
fn a_window_brought_forward_is_seen_with_its_owners_and_has_the_keyboard() {
    plain(|r| {
        let two = r.open(titled("two").owned_by(ONE));
        let (owner, h) = (r.hwnd(ONE), r.hwnd(two));
        for away in [(|cx| cx.hide_window()) as fn(&mut Cx<'_, Job>), |cx| {
            cx.minimize()
        }] {
            r.cx(ONE, away);
            r.settle();
            let free = r.open(titled("free"));
            r.cx(free, move |cx| assert!(cx.bring_forward(two)));
            r.settle();
            assert!(system::visible(owner) && !system::minimized(owner));
            assert!(system::visible(h));
            assert_eq!(system::active(), h);
            r.cx(ONE, move |cx| cx.close_window(free));
            r.settle();
        }
    });
}

#[test]
fn a_window_opened_over_a_minimized_owner_and_asked_forward_has_the_keyboard() {
    plain(|r| {
        let owner = r.hwnd(ONE);
        for config in [titled("two").owned_by(ONE), titled("two").modal_to(ONE)] {
            r.cx(ONE, |cx| cx.minimize());
            r.settle();
            let two = r.open(config);
            let h = r.hwnd(two);
            assert!(system::minimized(owner) && !system::visible(h), "it waits");
            r.cx(two, move |cx| assert!(cx.bring_forward(two)));
            r.settle();
            assert!(system::visible(h) && !system::minimized(owner));
            assert_eq!(system::active(), h);
            r.cx(ONE, move |cx| cx.close_window(two));
            r.settle();
            assert_eq!(system::active(), owner);
        }
    });
}

#[test]
fn a_minimized_owner_comes_back_with_its_dialog_when_the_person_restores_it() {
    plain(|r| {
        let owner = r.hwnd(ONE);
        let ways = [
            system::ask_to_restore as fn(isize),
            system::switch_to,
            system::restore,
        ];
        for (i, restore) in ways.into_iter().enumerate() {
            // The dialog was there when the owner was minimized, or opened after that.
            for late in [false, true] {
                let case = format!("way {i}, late {late}");
                let modal = || titled("two").modal_to(ONE);
                let early = (!late).then(|| r.open(modal()));
                r.cx(ONE, |cx| cx.minimize());
                r.settle();
                let dialog = early.unwrap_or_else(|| r.open(modal()));
                let h = r.hwnd(dialog);
                assert!(system::minimized(owner) && !system::visible(h), "{case}");
                assert!(!system::enabled(owner), "{case}");
                restore(owner);
                r.settle();
                assert!(!system::minimized(owner), "{case}: the owner is restored");
                assert!(system::visible(h), "{case}: and the dialog shown");
                assert!(!system::enabled(owner), "{case}");
                // What winit says of the owner on a desktop that is shown, where the restore gives
                // it the keyboard.
                r.event(ONE, WindowEvent::Focused(true));
                r.settle();
                assert_eq!(system::active(), h, "{case}");
                r.cx(ONE, move |cx| cx.close_window(dialog));
                r.settle();
                assert!(system::enabled(owner), "{case}");
                assert_eq!(system::active(), owner, "{case}");
            }
        }
    });
}

#[test]
fn a_window_hidden_after_it_was_asked_forward_stays_hidden() {
    plain(|r| {
        let two = r.open(titled("two"));
        r.cx(two, |cx| {
            cx.bring_forward(ONE);
            cx.with_window(ONE, |cx| cx.hide_window());
        });
        r.settle();
        let h = r.hwnd(ONE);
        assert!(!system::visible(h));
    });
}

#[test]
fn a_press_on_a_blocked_window_brings_its_dialog_and_shows_nothing_that_was_hidden() {
    plain(|r| {
        let dialog = r.open(titled("two").modal_to(ONE));
        let free = r.open(titled("three"));
        let (one, two) = (r.hwnd(ONE), r.hwnd(dialog));
        assert_eq!(system::active(), r.hwnd(free));
        r.event(ONE, press());
        r.settle();
        assert_eq!(system::active(), two);
        // The press and the hide in one turn: the application's word is the later one.
        r.on(move |host, el| {
            host.with(el, ONE, |t| {
                t.window_event(press());
                t.call(Instant::now(), |_, cx| cx.hide_window());
            });
        });
        r.settle();
        assert!(!system::visible(one));
        // One that was on its way when the application hid the window.
        r.event(ONE, press());
        r.settle();
        assert!(!system::visible(one) && !system::visible(two));
        assert!(r.cx(ONE, |cx| cx.hidden()));
    });
}

#[test]
fn a_dialog_shown_in_the_call_that_closes_another_is_the_one_to_go_on_in() {
    plain(|r| {
        let first = r.open(titled("first").modal_to(ONE).activate(false));
        r.cx(first, |cx| cx.hide_window());
        r.settle();
        let second = r.open(titled("second").modal_to(ONE));
        r.log();
        answer(r, second, move |cx| {
            cx.with_window(first, |cx| cx.show_window());
            cx.close_window(second);
        });
        let (owner, h) = (r.hwnd(ONE), r.hwnd(first));
        assert!(system::visible(h) && !system::enabled(owner));
        assert_eq!(system::active(), h);
        let log = r.log_of(ONE);
        assert_eq!(count(&log, &Said::Told(Event::Focus(true))), 0, "{log:?}");
    });
}

#[test]
fn a_window_opened_by_a_dialog_that_hides_has_the_keyboard() {
    plain(|r| {
        let dialog = r.open(titled("two").modal_to(ONE));
        answer(r, dialog, |cx| {
            cx.hide_window();
            cx.open_window(titled("three")).unwrap();
        });
        assert_eq!(system::active(), r.hwnd(WindowKey(3)));
    });
}

#[test]
fn a_dialog_shown_again_in_the_call_that_hid_it_still_blocks_its_owner() {
    plain(|r| {
        let dialog = r.open(titled("two").modal_to(ONE));
        let (owner, h) = (r.hwnd(ONE), r.hwnd(dialog));
        // From its own call, and from its owner's.
        for from in [dialog, ONE] {
            r.cx(from, move |cx| {
                cx.with_window(dialog, |cx| {
                    cx.hide_window();
                    cx.show_window();
                });
            });
            r.settle();
            assert!(system::visible(h) && !system::enabled(owner));
            assert!(r.pane(ONE).st.blocked);
            assert_eq!(system::active(), h);
        }
    });
}

#[test]
fn a_dialog_over_a_window_that_goes_with_its_own_owner_passes_the_keyboard_up() {
    plain(|r| {
        let list = r.open(titled("list").owned_by(ONE));
        let dialog = r.open(titled("dialog").modal_to(list));
        answer(r, dialog, move |cx| {
            cx.with_window(list, |cx| cx.hide_window());
        });
        let h = r.hwnd(dialog);
        assert!(!system::visible(h), "it went with its owner");
        assert_eq!(system::active(), r.hwnd(ONE));
    });
}

#[test]
fn an_open_that_fails_leaves_its_owner_enabled_and_with_the_keyboard() {
    plain(|r| {
        let owner = r.hwnd(ONE);
        for stage in [Stage::Window, Stage::Surface] {
            r.cx(ONE, move |cx| {
                FAIL_AT.set(Some(stage));
                assert!(cx.open_window(titled("broken").modal_to(ONE)).is_err());
            });
            r.settle();
            assert!(system::enabled(owner), "{stage:?}");
            assert_eq!(system::active(), owner, "{stage:?}");
        }
    });
}

#[test]
fn a_window_that_opens_by_itself_leaves_the_keyboard_where_it_is() {
    plain(|r| {
        let one = r.hwnd(ONE);
        for _ in 0..3 {
            let key = r.open(titled("file.zip").activate(false));
            let h = r.hwnd(key);
            assert!(system::visible(h));
            assert_eq!(system::active(), one);
            assert!(!r.pane(key).st.focused);
            // Closing it changes nothing either.
            r.cx(key, move |cx| cx.close_window(key));
            r.settle();
            assert_eq!(system::active(), one);
        }
    });
}

#[test]
fn a_window_that_opened_by_itself_has_the_keyboard_when_it_is_shown_again() {
    plain(|r| {
        let one = r.hwnd(ONE);
        let two = r.open(titled("file.zip").activate(false));
        let h = r.hwnd(two);
        assert_eq!(system::active(), one);
        for _ in 0..2 {
            r.cx(two, |cx| cx.hide_window());
            system::activate(one);
            r.settle();
            r.cx(ONE, move |cx| {
                cx.with_window(two, |cx| cx.show_window());
            });
            r.settle();
            assert!(system::visible(h));
            assert_eq!(system::active(), h);
        }
        // Hidden before it was ever seen: the later show is its first, and leaves the keyboard.
        system::activate(one);
        let three = r
            .cx(ONE, |cx| {
                let key = cx.open_window(titled("three").activate(false))?;
                cx.with_window(key, |cx| cx.hide_window());
                Ok::<_, OpenError>(key)
            })
            .unwrap();
        r.settle();
        r.cx(three, |cx| cx.show_window());
        r.settle();
        let h = r.hwnd(three);
        assert!(system::visible(h));
        assert_eq!(system::active(), one);
        // One in the background never takes it.
        let quiet = r.open(titled("four").activate(false).background(true));
        r.cx(quiet, |cx| cx.hide_window());
        r.settle();
        r.cx(quiet, |cx| cx.show_window());
        r.settle();
        let h = r.hwnd(quiet);
        assert!(system::visible(h));
        assert_eq!(system::active(), one);
    });
}

#[test]
fn a_window_made_without_the_keyboard_comes_back_with_its_owner_without_it() {
    plain(|r| {
        let tool = r.open(titled("tool").owned_by(ONE).activate(false));
        let owner = r.hwnd(ONE);
        r.cx(ONE, |cx| cx.hide_window());
        r.settle();
        // Not only in the end: at no moment, or the owner would lose it and get it back.
        let had = Rc::new(RefCell::new(Vec::new()));
        let to = had.clone();
        r.host().app.on_seen = Some(Box::new(move |cx, ()| {
            if cx.window_key() == tool {
                to.borrow_mut().push(system::active());
            }
        }));
        r.cx(ONE, |cx| cx.show_window());
        r.settle();
        let had = had.borrow();
        assert!(
            !had.is_empty() && had.iter().all(|h| *h == owner),
            "{had:?}"
        );
    });
}

#[test]
fn an_owned_window_minimized_and_then_asked_forward_is_seen() {
    plain(|r| {
        let two = r.open(titled("two").owned_by(ONE));
        let (owner, h) = (r.hwnd(ONE), r.hwnd(two));
        // The later word counts, whichever it is.
        r.cx(two, move |cx| {
            cx.minimize();
            cx.bring_forward(two);
        });
        r.settle();
        assert!(!system::minimized(owner) && system::visible(h));
        assert_eq!(system::active(), h);
        r.cx(two, move |cx| {
            cx.bring_forward(two);
            cx.minimize();
        });
        r.settle();
        assert!(system::minimized(owner));
    });
}

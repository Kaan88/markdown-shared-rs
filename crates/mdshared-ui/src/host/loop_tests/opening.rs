//! Opening a window: its first frame, its place, and the attempts that fail.

use super::*;

#[test]
fn a_window_opened_later_has_its_own_first_frame_before_it_is_seen() {
    plain(|r| {
        r.log();
        let two = r.cx(ONE, |cx| {
            let two = cx.open_window(titled("two").size(500.0, 100.0)).unwrap();
            assert_eq!(cx.windows(), [ONE, two]);
            // It exists, is not shown yet, and can be set up from here.
            let seen = cx.with_window(two, |cx| (cx.window().is_visible(), cx.size()));
            assert_eq!(seen, Some((Some(false), (500.0, 100.0))));
            two
        });
        r.settle();
        let log = r.log();
        assert!(!log.contains(&(ONE, Said::Drew)), "{log:?}");
        let two_said: Vec<Said> = log
            .into_iter()
            .filter_map(|(k, s)| (k == two).then_some(s))
            .collect();
        let at = |s: &Said| two_said.iter().position(|x| x == s).expect("said");
        assert!(at(&Said::Drew) < at(&Said::Presented(false)));
        assert!(at(&Said::Presented(false)) < at(&Said::Presented(true)));
        assert_eq!(count(&two_said, &Said::Started), 0);
        let h = r.hwnd(two);
        assert!(system::visible(h));
        assert_eq!(system::owner(h), 0, "independent");
        assert_eq!(r.pane(ONE).st.size, (300.0, 200.0));
        assert_eq!(r.pane(two).st.size, (500.0, 100.0));
        // The caches are there once.
        assert_eq!(r.host().fonts.made(), 1);
    });
}

#[test]
fn windows_can_be_opened_from_the_start_call_and_come_after_the_first() {
    let probe = || Probe {
        on_start: Some(Box::new(|cx| {
            cx.open_window(titled("two").owned_by(cx.window_key()))
                .unwrap();
        })),
        ..Probe::default()
    };
    real(titled("one"), probe, |r| {
        let log = r.log();
        let shown = |k: u64| {
            log.iter()
                .position(|e| *e == (WindowKey(k), Said::Presented(true)))
        };
        assert!(shown(1).unwrap() < shown(2).unwrap(), "{log:?}");
        let (one, two) = (r.hwnd(ONE), r.hwnd(WindowKey(2)));
        assert_eq!(system::owner(two), one);
    });
}

#[test]
fn an_open_that_fails_at_any_step_leaves_nothing_and_the_next_one_works() {
    // In the background, so that every step is taken.
    real(titled("one").background(true), Probe::default, |r| {
        for stage in [Stage::Window, Stage::Background, Stage::Surface] {
            r.log();
            let error = r.cx(ONE, move |cx| {
                FAIL_AT.set(Some(stage));
                let e = cx.open_window(titled("broken").modal_to(ONE)).unwrap_err();
                assert_eq!(FAIL_AT.get(), None, "the step was come to");
                assert_eq!(cx.windows(), [ONE]);
                assert!(!cx.blocked(), "no dialog stands over it");
                e
            });
            match stage {
                Stage::Window => assert!(matches!(error, OpenError::Window(_))),
                Stage::Background => assert_eq!(error, OpenError::Background),
                Stage::Surface => assert!(matches!(error, OpenError::Surface(_))),
            }
            r.settle();
            let titles = system::titles();
            assert!(!titles.contains(&"broken".to_string()), "{stage:?}");
            assert_eq!(r.log(), Vec::new(), "nobody was told of it: {stage:?}");
            // The others go on, and the next one opens.
            r.cx(ONE, |cx| cx.request_redraw_all());
            r.settle();
            assert_eq!(count(&r.log_of(ONE), &Said::Drew), 1);
            let next = r.open(titled("next"));
            assert!(system::titles().contains(&"next".to_string()));
            assert!(count(&r.log_of(next), &Said::Drew) > 0);
            r.cx(ONE, move |cx| cx.close_window(next));
            r.settle();
            assert!(!system::titles().contains(&"next".to_string()));
        }
    });
}

#[test]
fn a_first_window_that_cannot_be_made_ends_the_loop_and_the_application_is_not_started() {
    let probe = || {
        FAIL_AT.set(Some(Stage::Surface));
        Probe::default()
    };
    real(titled("one"), probe, |r| {
        assert!(r.ended);
        assert_eq!(r.log(), Vec::new());
    });
}

#[test]
fn a_window_is_refused_without_its_owner_in_a_draw_after_the_end_and_beside_gtk() {
    let probe = || Probe {
        on_draw: Some(Box::new(|cx, ()| {
            assert_eq!(cx.open_window(titled("no")), Err(OpenError::NotNow));
            // Nor through another window's `Cx`.
            for key in cx.windows() {
                let r = cx.with_window(key, |cx| cx.open_window(titled("no")));
                assert!(r.is_none_or(|r| r == Err(OpenError::NotNow)));
            }
        })),
        ..Probe::default()
    };
    real(titled("one"), probe, |r| {
        let two = r.open(titled("two"));
        r.cx(ONE, move |cx| {
            cx.close_window(two);
            let late = cx.open_window(titled("no").owned_by(two));
            assert_eq!(late, Err(OpenError::NoOwner));
            let never = cx.open_window(titled("no").modal_to(WindowKey::NONE));
            assert_eq!(never, Err(OpenError::NoOwner));
        });
        r.on(|host, el| {
            host.desk.one_window = true;
            host.with(el, ONE, |t| {
                t.call(Instant::now(), |_, cx| {
                    let r = cx.open_window(titled("no"));
                    assert_eq!(r, Err(OpenError::OneWindow));
                });
            });
            host.desk.one_window = false;
        });
        r.driver.steps.push(Box::new(|host, el| {
            host.with(el, ONE, |t| {
                t.call(Instant::now(), |_, cx| {
                    cx.exit();
                    let r = cx.open_window(titled("no"));
                    assert_eq!(r, Err(OpenError::NotNow));
                });
            });
        }));
        r.settle();
        assert!(r.ended);
    });
}

#[test]
fn a_window_opens_over_its_owner_and_a_fixed_one_cannot_be_sized() {
    plain(|r| {
        r.cx(ONE, |cx| {
            let to = winit::dpi::PhysicalPosition::new(200, 150);
            cx.window().set_outer_position(to);
        });
        r.settle();
        let dialog = r.open(
            titled("two")
                .size(120.0, 80.0)
                .owned_by(ONE)
                .resizable(false),
        );
        let middle = |r: &mut Real, key| {
            let c = r.cx(key, |cx| cx.content_rect()).expect("known on Windows");
            (c.x + c.w as i32 / 2, c.y + c.h as i32 / 2)
        };
        let (a, b) = (middle(r, ONE), middle(r, dialog));
        assert!(
            (a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1,
            "{a:?} {b:?}"
        );
        let (one, two) = (r.hwnd(ONE), r.hwnd(dialog));
        assert!(system::sizable(one) && !system::sizable(two));
        let before = system::rect(two);
        r.cx(dialog, |cx| {
            cx.toggle_maximize();
            cx.title_double_click();
        });
        r.settle();
        assert_eq!(system::rect(two), before);
        assert!(!r.pane(dialog).st.maximized);
        // Its edge is a place like any other.
        r.log();
        r.event(dialog, moved_to(1.0, 40.0));
        r.event(dialog, press());
        let pressed = |s: &Said| matches!(s, Said::Told(Event::Press { .. }));
        assert!(r.log_of(dialog).iter().any(pressed));
        // A place asked for is the place taken.
        let at = r.open(titled("three").open_at(OpenAt::At { x: 40, y: 60 }));
        let c = r.cx(at, |cx| cx.content_rect()).unwrap();
        assert_eq!((c.x, c.y), (40, 60));
    });
}

#[test]
fn a_small_window_opens_at_the_size_asked_for_without_a_least_size() {
    plain(|r| {
        let size = |r: &mut Real, config: Config| {
            let key = r.open(config);
            let size = r.pane(key).st.size;
            let c = r.cx(key, |cx| cx.content_rect()).expect("known on Windows");
            let scale = r.pane(key).st.scale;
            assert_eq!(size, (c.w as f32 / scale, c.h as f32 / scale));
            r.cx(ONE, move |cx| cx.close_window(key));
            size
        };
        let small = || Config::new("small").size(400.0, 180.0);
        assert_eq!(size(r, small().resizable(false)), (400.0, 180.0));
        assert_eq!(size(r, small()), (400.0, 180.0));
        let owned = small().owned_by(ONE);
        assert_eq!(size(r, owned.resizable(false)), (400.0, 180.0));
        assert_eq!(size(r, small().modal_to(ONE)), (400.0, 180.0));
        // One side below the usual least size, the other above it.
        let wide = Config::new("wide").size(700.0, 100.0);
        assert_eq!(size(r, wide), (700.0, 100.0));
        // A least size that is said is kept, also a larger one than the size.
        let said = small().min_size(450.0, 200.0);
        assert_eq!(size(r, said), (450.0, 200.0));
    });
}

#[test]
fn a_first_window_below_the_usual_least_size_opens_as_before_unless_its_size_is_fixed() {
    let small = || Config::new("one").size(400.0, 180.0);
    real(small(), Probe::default, |r| {
        assert_eq!(r.pane(ONE).st.size, (520.0, 360.0));
    });
    real(small().resizable(false), Probe::default, |r| {
        assert_eq!(r.pane(ONE).st.size, (400.0, 180.0));
    });
}

#[test]
fn a_dialog_opened_through_another_window_has_the_owner_that_was_asked_for() {
    plain(|r| {
        r.cx(ONE, |cx| {
            let to = winit::dpi::PhysicalPosition::new(200, 150);
            cx.window().set_outer_position(to);
        });
        r.settle();
        let free = r.open(titled("two").open_at(OpenAt::At { x: 0, y: 0 }));
        // In the first window's own call, by way of the other one.
        let dialog = r.cx(ONE, move |cx| {
            cx.with_window(free, |cx| {
                let config = titled("dialog").size(120.0, 80.0).modal_to(ONE);
                cx.open_window(config).unwrap()
            })
            .unwrap()
        });
        r.settle();
        let (one, h) = (r.hwnd(ONE), r.hwnd(dialog));
        assert_eq!(system::owner(h), one, "it stays above the window it blocks");
        assert!(!system::enabled(one));
        let middle = |r: &mut Real, key| {
            let c = r.cx(key, |cx| cx.content_rect()).expect("known on Windows");
            (c.x + c.w as i32 / 2, c.y + c.h as i32 / 2)
        };
        let (a, b) = (middle(r, ONE), middle(r, dialog));
        assert!(
            (a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1,
            "{a:?} {b:?}"
        );
    });
}

/// Closes the first window of an application that stays, does `then` in a message that comes
/// while no window is open, and answers the key it gives.
fn reopened(r: &mut Real, then: fn(&mut Cx<'_, Job>) -> WindowKey) -> WindowKey {
    r.cx(ONE, |cx| cx.close_window(ONE));
    r.settle();
    let key = r.on(move |host, el| {
        let mut key = None;
        host.with_app(el, |t| {
            t.call(Instant::now(), |_, cx| {
                assert_eq!(cx.window_key(), WindowKey::NONE);
                key = Some(then(cx));
            });
        });
        key.unwrap()
    });
    r.settle();
    key
}

fn stays() -> Probe {
    Probe {
        stays: true,
        ..Probe::default()
    }
}

#[test]
fn a_window_opened_while_none_is_open_has_the_first_ones_app_id() {
    real(titled("one").app_id("inbound"), stays, |r| {
        let two = reopened(r, |cx| cx.open_window(titled("two")).unwrap());
        assert_eq!(r.pane(two).config.app_id, "inbound");
        let other = titled("three").app_id("other");
        let three = r.cx(two, |cx| cx.open_window(other)).unwrap();
        assert_eq!(r.pane(three).config.app_id, "other", "its own is its own");
    });
    // Without one the title stands for it, the first window's.
    real(titled("one"), stays, |r| {
        let two = reopened(r, |cx| cx.open_window(titled("two")).unwrap());
        assert_eq!(r.pane(two).config.app_id, "one");
    });
}

#[test]
fn a_window_opened_while_none_is_open_has_the_dark_mode_in_force_and_keeps_it() {
    real(titled("one"), stays, |r| {
        // The hidden window that stands in is made before the mode changes.
        r.cx(ONE, |cx| {
            cx.app_window().unwrap();
            cx.set_dark(true);
        });
        let two = reopened(r, |cx| cx.open_window(titled("two")).unwrap());
        assert!(r.pane(two).st.dark);
        let h = r.hwnd(two);
        assert_eq!(platform::title_theme::kept(h), Some(true));
        // One that says its own mode has it.
        let light = titled("three").dark(false);
        let three = r.cx(two, |cx| cx.open_window(light)).unwrap();
        let h = r.hwnd(three);
        assert_eq!(platform::title_theme::kept(h), Some(false));
    });
}

#[test]
fn a_window_opened_from_one_whose_mode_was_set_later_keeps_that_mode_too() {
    plain(|r| {
        let two = r.open(titled("two"));
        let h = r.hwnd(two);
        assert_eq!(platform::title_theme::kept(h), None, "nobody chose one");
        r.cx(ONE, |cx| cx.set_dark(true));
        let three = r.open(titled("three"));
        let h = r.hwnd(three);
        assert_eq!(platform::title_theme::kept(h), Some(true));
    });
}

#[test]
fn a_window_opened_while_none_is_open_stays_in_the_background_with_the_first_one() {
    real(titled("one").background(true), stays, |r| {
        let two = reopened(r, |cx| {
            assert!(cx.background());
            cx.open_window(titled("two")).unwrap()
        });
        assert!(r.cx(two, |cx| cx.background()));
        let h = r.hwnd(two);
        assert!(system::visible(h));
        assert_ne!(system::active(), h, "it took the keyboard");
    });
}

#[test]
fn a_window_asked_for_past_the_edge_is_moved_onto_the_work_area() {
    plain(|r| {
        let work = r
            .cx(ONE, |cx| crate::place::work_area(cx.window()))
            .unwrap();
        let (x, y) = (work.x + work.w as i32 - 10, work.y + work.h as i32 - 10);
        let two = r.open(titled("two").open_at(OpenAt::At { x, y }));
        let c = r.cx(two, |cx| cx.content_rect()).unwrap();
        assert_eq!(c.x + c.w as i32, work.x + work.w as i32);
        assert_eq!(c.y + c.h as i32, work.y + work.h as i32);
        // The monitor's own work area is the window's.
        let same = r.cx(ONE, |cx| {
            let on = cx.window().current_monitor().unwrap();
            crate::place::work_area_of(&on)
        });
        assert_eq!(same, work);
    });
}

/// The settings value of a window at (40, 60) of 320 by 240 on the monitor the first one is on.
fn saved(r: &mut Real, maximized: bool) -> String {
    let now = r.cx(ONE, |cx| crate::window_state::capture(cx.window()));
    let mut state = now.expect("measured");
    state.rect = Rect::new(40.0, 60.0, 320.0, 240.0);
    state.maximized = maximized;
    state.to_setting()
}

#[test]
fn a_window_opens_at_its_saved_place_with_the_keyboard_only_when_it_is_to_have_it() {
    plain(|r| {
        let one = r.hwnd(ONE);
        let work = r
            .cx(ONE, |cx| crate::place::work_area(cx.window()))
            .unwrap();
        for maximized in [false, true] {
            let saved = saved(r, maximized);
            let plain = || titled("two").open_at(OpenAt::Saved(saved.clone()));
            for (config, takes) in [
                (plain(), true),
                (plain().activate(false), false),
                (plain().background(true), false),
            ] {
                let case = format!("maximized {maximized}, takes {takes}");
                let two = r.cx(ONE, move |cx| {
                    let two = cx.open_window(config).unwrap();
                    let seen = cx.with_window(two, |cx| cx.window().is_visible());
                    assert_eq!(seen, Some(Some(false)), "its first frame is not drawn");
                    if !takes {
                        assert_eq!(system::active(), one, "put there without the keyboard");
                    }
                    two
                });
                r.settle();
                let h = r.hwnd(two);
                assert!(system::visible(h), "{case}");
                assert_eq!(system::active(), if takes { h } else { one }, "{case}");
                assert_eq!(r.pane(two).st.maximized, maximized, "{case}");
                let c = r.cx(two, |cx| cx.content_rect()).unwrap();
                if maximized {
                    assert!(c.w >= work.w && c.h >= work.h, "{case} {c:?}");
                    // It goes back to the place that was saved.
                    r.cx(two, |cx| cx.toggle_maximize());
                    r.settle();
                }
                let scale = f64::from(r.pane(two).st.scale);
                let px = |v: f64| (v * scale).round() as i32;
                let c = r.cx(two, |cx| cx.content_rect()).unwrap();
                assert_eq!(
                    (c.x, c.y, c.w as i32, c.h as i32),
                    (px(40.0), px(60.0), px(320.0), px(240.0)),
                    "{case}"
                );
                r.cx(ONE, move |cx| cx.close_window(two));
                r.settle();
                system::activate(one);
                r.settle();
            }
        }
        // One that does not read is as none.
        let two = r.open(titled("two").open_at(OpenAt::Saved("x=1".into())));
        let h = r.hwnd(two);
        assert!(system::visible(h));
    });
}

#[test]
fn a_first_window_put_back_maximized_by_the_application_takes_no_keyboard_it_was_not_to_have() {
    plain(|r| {
        let one = r.hwnd(ONE);
        let saved = saved(r, true);
        // Before its first frame, as an application does that reads the place itself.
        let two = r.cx(ONE, move |cx| {
            let two = cx.open_window(titled("two").activate(false)).unwrap();
            let placed = cx.with_window(two, |cx| cx.restore_place(&saved));
            assert_eq!(placed, Some(true));
            assert_eq!(system::active(), one);
            two
        });
        r.settle();
        let h = r.hwnd(two);
        assert!(system::visible(h) && r.pane(two).st.maximized);
        assert_eq!(system::active(), one);
    });
}

#[test]
fn a_window_in_the_background_takes_the_keyboard_by_nothing_the_application_does_to_it() {
    plain(|r| {
        let one = r.hwnd(ONE);
        let two = r.open(titled("two").background(true));
        type Act = fn(&mut Cx<'_, Job>);
        let acts: [(&str, Act); 8] = [
            ("maximize", |cx| cx.toggle_maximize()),
            ("hide", |cx| cx.hide_window()),
            ("show", |cx| cx.show_window()),
            ("minimize", |cx| cx.minimize()),
            ("restore", |cx| cx.restore()),
            ("to its normal size", |cx| cx.toggle_maximize()),
            ("hide", |cx| cx.hide_window()),
            ("show", |cx| cx.show_window()),
        ];
        for (what, act) in acts {
            r.cx(two, act);
            r.settle();
            assert_eq!(system::active(), one, "{what}");
        }
        let h = r.hwnd(two);
        assert!(system::visible(h) && !r.pane(two).st.maximized);
    });
}

#[test]
fn a_window_of_a_fixed_size_has_the_place_asked_for_also_on_a_monitor_of_another_scale() {
    plain(|r| {
        for fixed in [false, true] {
            let two = r.open(titled("two").resizable(!fixed));
            let to = if r.pane(two).st.scale == 2.0 {
                1.0
            } else {
                2.0
            };
            let h = r.hwnd(two);
            let rect = mdshared_app::sister::Rect {
                x: 40,
                y: 60,
                w: 420,
                h: 260,
            };
            // The size asked for brings the window over to the other monitor, and winit then sizes
            // it once more by the new scale.
            system::change_dpi_when_sized(h, (96.0 * to) as u32);
            r.cx(two, move |cx| assert!(crate::place::set(cx.window(), rect)));
            r.settle();
            assert_eq!(r.pane(two).st.scale, to);
            // As `set` takes it: winit has the content of a fixed one lie a pixel lower.
            let now = r.cx(two, |cx| crate::place::outer(cx.window()));
            assert_eq!(now, Some(rect), "fixed {fixed}");
        }
    });
}

#[test]
fn a_host_that_keeps_to_one_window_opens_another_after_it_has_closed() {
    staying(|r| {
        r.host().desk.one_window = true;
        r.cx(ONE, |cx| {
            let beside = cx.open_window(titled("no"));
            assert_eq!(beside, Err(OpenError::OneWindow));
        });
        let two = reopened(r, |cx| cx.open_window(titled("two")).unwrap());
        let h = r.hwnd(two);
        assert!(system::visible(h));
        r.cx(two, |cx| {
            let beside = cx.open_window(titled("no"));
            assert_eq!(beside, Err(OpenError::OneWindow));
        });
        r.host().desk.one_window = false;
    });
}

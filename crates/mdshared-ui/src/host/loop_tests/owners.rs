//! Windows that own others: what a modal one takes from its owner, and what they do together.

use super::*;

#[test]
fn a_modal_window_takes_the_owners_input_until_it_closes() {
    plain(|r| {
        // The owner had a press under way, and the pointer over it.
        r.event(ONE, moved_to(50.0, 50.0));
        r.event(ONE, press());
        r.log();
        let dialog = r.open(titled("two").modal_to(ONE));
        let owner = r.hwnd(ONE);
        assert!(!system::enabled(owner));
        let ended = r.log_of(ONE);
        assert_eq!(
            ended
                .iter()
                .filter(|s| matches!(s, Said::Told(Event::PressLost { .. } | Event::PointerLeave)))
                .count(),
            2,
            "{ended:?}"
        );
        r.cx(ONE, |cx| assert!(cx.blocked()));
        r.cx(dialog, |cx| {
            assert!(!cx.blocked());
            assert_eq!(cx.owner(), Some(ONE));
        });
        r.log();
        // What a person does there is told to nobody.
        for event in [moved_to(60.0, 60.0), press(), WindowEvent::CloseRequested] {
            r.event(ONE, event);
        }
        let told = |s: &Said| matches!(s, Said::Told(e) if !matches!(e, Event::Focus(_)));
        assert!(!r.log_of(ONE).iter().any(told));
        // It still draws.
        r.cx(ONE, |cx| cx.request_redraw_all());
        r.settle();
        assert_eq!(count(&r.log_of(ONE), &Said::Drew), 1);
        // Escape asks the dialog to close, and only asks.
        r.tell(dialog, escape());
        assert_eq!(r.log_of(dialog), [Said::Told(Event::CloseRequested)]);
        r.cx(dialog, move |cx| assert!(cx.close_window(dialog)));
        r.settle();
        assert!(system::enabled(owner));
        assert_eq!(count(&r.log_of(ONE), &Said::Closed(dialog)), 1);
        r.event(ONE, press());
        let pressed = |s: &Said| matches!(s, Said::Told(Event::Press { .. }));
        assert!(r.log_of(ONE).iter().any(pressed));
        // Escape in a window that is no dialog is a key.
        r.tell(ONE, escape());
        assert_eq!(r.log_of(ONE), [Said::Told(escape())]);
    });
}

#[test]
fn a_dialog_the_application_hides_frees_its_owner_and_blocks_it_again_when_shown() {
    plain(|r| {
        let dialog = r.open(titled("two").modal_to(ONE));
        let owner = r.hwnd(ONE);
        r.cx(dialog, |cx| cx.hide_window());
        assert!(system::enabled(owner));
        r.cx(dialog, |cx| cx.show_window());
        assert!(!system::enabled(owner));
        // Two dialogs: the owner is free after the second.
        let other = r.open(titled("three").modal_to(ONE));
        r.cx(ONE, move |cx| cx.close_window(dialog));
        assert!(!system::enabled(owner));
        r.cx(ONE, move |cx| cx.close_window(other));
        assert!(system::enabled(owner));
    });
}

#[test]
fn a_window_closes_after_the_windows_it_owns_and_each_is_told_once() {
    staying(|r| {
        let two = r.open(titled("two").owned_by(ONE));
        let three = r.open(titled("three").modal_to(two));
        let four = r.open(titled("four"));
        let hwnds = [r.hwnd(two), r.hwnd(three)];
        r.log();
        r.cx(four, move |cx| {
            assert!(cx.close_window(two));
            assert_eq!(cx.windows(), [ONE, four]);
            assert!(cx.with_window(three, |_| ()).is_none());
        });
        r.settle();
        let closed: Vec<_> = r
            .log()
            .into_iter()
            .filter(|(_, s)| matches!(s, Said::Closed(_) | Said::NoneLeft))
            .collect();
        assert_eq!(
            closed,
            [(ONE, Said::Closed(three)), (ONE, Said::Closed(two))]
        );
        assert!(!hwnds.iter().any(|h| system::exists(*h)));
        assert_eq!(r.cx(ONE, |cx| cx.windows()), [ONE, four]);
    });
}

#[test]
fn nothing_is_drawn_in_an_owned_window_while_its_owner_is_minimized() {
    plain(|r| {
        let two = r.open(titled("two").owned_by(ONE));
        let three = r.open(titled("three").owned_by(two));
        let free = r.open(titled("four"));
        let owner = r.hwnd(ONE);
        system::minimize(owner);
        r.settle();
        r.log();
        for key in [two, three, free] {
            r.cx(key, |cx| {
                cx.request_redraw_all();
                cx.animating(Rect::new(0.0, 0.0, 5.0, 5.0));
            });
        }
        r.settle();
        let log = r.log();
        let drew = |key| log.iter().filter(|e| **e == (key, Said::Drew)).count();
        assert_eq!((drew(two), drew(three), drew(free)), (0, 0, 1));
        // Windows paints no hidden window. That the host does not even ask, and does not wake
        // for their motion, is its own doing.
        for key in [two, three] {
            assert!(!r.pane(key).requested && r.pane(key).st.vis.hidden());
        }
        system::restore(owner);
        r.settle();
        let log = r.log();
        for key in [two, three] {
            assert!(log.contains(&(key, Said::Drew)), "{key:?} {log:?}");
        }
    });
}

#[test]
fn an_owned_window_goes_and_comes_with_an_owner_the_application_hides() {
    plain(|r| {
        let two = r.open(titled("two").owned_by(ONE));
        let h = r.hwnd(two);
        r.cx(ONE, |cx| cx.hide_window());
        assert!(!system::visible(h));
        // One opened meanwhile waits, and one the application hides stays hidden.
        let three = r.open(titled("three").owned_by(ONE));
        let late = r.hwnd(three);
        assert!(!system::visible(late));
        r.cx(two, |cx| cx.hide_window());
        r.cx(ONE, |cx| cx.show_window());
        assert!(!system::visible(h) && system::visible(late));
        r.cx(two, |cx| cx.show_window());
        assert!(system::visible(h));
        // A window without a taskbar button minimizes the one that has it.
        r.cx(two, |cx| cx.minimize());
        r.settle();
        assert!(r.pane(ONE).st.vis.minimized());
        // Asked to come forward, it brings its owner back with it.
        r.cx(ONE, move |cx| assert!(cx.bring_forward(two)));
        r.settle();
        assert!(!r.pane(ONE).st.vis.minimized() && !r.pane(two).st.vis.gone());
        r.cx(ONE, |cx| assert!(!cx.bring_forward(WindowKey(99))));
    });
}

#[test]
fn a_dialog_ends_what_was_under_way_in_its_owner() {
    use winit::event::Ime;
    plain(|r| {
        r.cx(ONE, |cx| {
            cx.set_ime_focus(Some(Rect::new(5.0, 5.0, 1.0, 15.0)));
        });
        let file = std::path::PathBuf::from("a.zip");
        let preedit = |text: &str| WindowEvent::Ime(Ime::Preedit(text.into(), None));
        r.event(ONE, preedit("ka"));
        r.event(ONE, WindowEvent::HoveredFile(file.clone()));
        let dialog = r.open(titled("two").modal_to(ONE));
        r.log();
        // What ends a thing the window was told of is told still.
        r.event(ONE, WindowEvent::HoveredFileCancelled);
        r.event(ONE, preedit(""));
        r.event(ONE, WindowEvent::Ime(Ime::Commit("ka".into())));
        r.event(ONE, WindowEvent::Ime(Ime::Disabled));
        let told = |r: &mut Real| -> Vec<Event> {
            let of = |s| match s {
                Said::Told(e) if !matches!(e, Event::Focus(_)) => Some(e),
                _ => None,
            };
            r.log_of(ONE).into_iter().filter_map(of).collect()
        };
        assert_eq!(
            told(r),
            [
                Event::FileHoverCancelled,
                Event::Preedit(None),
                Event::Text("ka".into()),
                Event::ImeDisabled,
            ]
        );
        // What begins one is not.
        r.event(ONE, WindowEvent::HoveredFile(file.clone()));
        r.event(ONE, WindowEvent::DroppedFile(file.clone()));
        r.event(ONE, WindowEvent::Ime(Ime::Enabled));
        r.event(ONE, preedit("ka"));
        assert_eq!(told(r), []);
        // A drag that was over it before the dialog and drops now: the files are not taken, and
        // the highlight ends.
        r.cx(dialog, |cx| cx.hide_window());
        r.event(ONE, WindowEvent::HoveredFile(file.clone()));
        r.cx(dialog, |cx| cx.show_window());
        told(r);
        for _ in 0..2 {
            r.event(ONE, WindowEvent::DroppedFile(file.clone()));
        }
        assert_eq!(told(r), [Event::FileHoverCancelled]);
    });
}

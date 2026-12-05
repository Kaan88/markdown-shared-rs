//! A window host's events and the undo steps: what ends a typing run and what does not.

use super::super::test_util::{Rig, none};
use super::super::{Outcome, TextArea, UndoEvent};
use crate::host::{Button, Event};

fn route(r: &mut Rig, focused: bool, e: Event) -> (Outcome, bool) {
    let now = r.clock.later(10);
    r.a.route_for(false, &mut r.gfx, r.area, focused, none(), now, &e)
}

#[test]
fn focus_loss_through_on_event_does_not_seal() {
    for lost in [
        Event::Focus(false),
        Event::PressLost {
            button: Button::Left,
        },
        Event::Scale(2.0),
    ] {
        let mut r = Rig::with(TextArea::new().undo_reports(true));
        r.type_each("abc");
        let open = r.a.open_undo_step().expect("an open run");
        route(&mut r, true, lost);
        assert_eq!(r.a.open_undo_step(), Some(open), "nothing sealed it");
        let first = r.a.take_undo_events();
        assert_eq!(first.len(), 1, "only the Started of the run");
        assert_eq!(r.a.end_undo_step(), Some(open));
        assert_eq!(r.a.take_undo_events(), [UndoEvent::Sealed(open)]);
    }
}

#[test]
fn the_application_may_end_the_run_before_or_after_the_focus_event() {
    let mut r = Rig::with(TextArea::new().undo_reports(true));
    r.type_each("abc");
    r.a.end_undo_step();
    route(&mut r, true, Event::Focus(false));
    assert_eq!(r.a.take_undo_events().len(), 2, "Started and Sealed, once");
    route(&mut r, true, Event::Focus(true));
    r.type_each("d");
    assert_eq!(r.a.undo_steps(), 2);
}

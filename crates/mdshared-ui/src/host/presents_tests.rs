//! The frame counter and the present report without a window: the numbers, success, a failure
//! injected through the present's seam, a frame with nothing to present, a reveal's result, and
//! that the value the application is called with is the one `last` answers.

use std::cell::Cell;
use std::time::Instant;

use super::{Presents, Sent};
use crate::gfx::Rect;
use crate::host::children::Plan;
use crate::host::frame::{Damage, softbuffer_damage};
use crate::host::run::begin_damage;
use mdshared_text::Bitmap;

fn finish(p: &mut Presents, sent: Sent) -> super::Presented {
    let id = p.begin();
    p.finish(id, sent, None, true, false, Instant::now())
}

#[test]
fn frames_are_numbered_from_one_and_next_says_which_number_comes_next() {
    let mut p = Presents::default();
    assert_eq!(p.next(), 1);
    assert_eq!(p.drawn(), 0);
    assert!(p.last().is_none());
    for want in 1..=5u64 {
        assert_eq!(p.next(), want);
        assert_eq!(finish(&mut p, Sent::Done).frame, want);
    }
    assert_eq!(p.next(), 6);
    assert_eq!(p.drawn(), 5);
}

#[test]
fn a_taken_present_is_ok_and_attempted_with_no_error() {
    let mut p = Presents::default();
    let r = finish(&mut p, Sent::Done);
    assert!(r.ok && r.attempted && r.error.is_none());
    assert!(r.on_screen && !r.repeat);
}

#[test]
fn a_failed_present_is_attempted_not_ok_and_keeps_the_reason() {
    let mut p = Presents::default();
    let r = finish(&mut p, Sent::Failed("present: lost".into()));
    assert!(!r.ok && r.attempted);
    assert_eq!(r.error.as_deref(), Some("present: lost"));
    // The next frame is numbered all the same, and ok again.
    let r = finish(&mut p, Sent::Done);
    assert_eq!((r.frame, r.ok, r.error), (2, true, None));
}

#[test]
fn a_frame_that_presented_nothing_says_so_instead_of_claiming_a_present() {
    let mut p = Presents::default();
    let r = finish(&mut p, Sent::Nothing);
    assert!(!r.ok && !r.attempted && r.error.is_none());
    assert_eq!(
        r.frame, 1,
        "it still has its number, so a waiter is answered"
    );
}

#[test]
fn a_repeat_carries_the_last_frames_number_and_takes_no_new_one() {
    let mut p = Presents::default();
    finish(&mut p, Sent::Done);
    let id = p.drawn();
    let r = p.finish(id, Sent::Done, None, true, true, Instant::now());
    assert_eq!((r.frame, r.repeat), (1, true));
    assert_eq!(p.next(), 2);
}

/// This headless test exercises `begin_damage` and the repeat bookkeeping. The call site
/// in `Host::frame` that skips `presents.begin()` when the damage queue is empty is covered
/// by code inspection alone.
#[test]
fn an_expose_without_damage_only_repeats_the_previous_frame() {
    let mut p = Presents::default();
    let previous = finish(&mut p, Sent::Done);
    let mut damage = Damage::with_pieces(true);
    assert_eq!(begin_damage(&mut p, &damage.take()), None);
    assert_eq!(p.last(), Some(&previous));
    let repeat = p.finish(p.drawn(), Sent::Done, None, true, true, Instant::now());
    assert_eq!((repeat.frame, repeat.repeat, p.next()), (1, true, 2));

    damage.add(Rect::new(40.0, 40.0, 10.0, 10.0));
    let id = begin_damage(&mut p, &damage).unwrap();
    assert!(damage.device(1.0, 20, 20).is_none());
    let outside = p.finish(id, Sent::Nothing, None, true, false, Instant::now());
    assert_eq!(
        (outside.frame, outside.attempted, outside.repeat),
        (2, false, false)
    );
    damage.all();
    assert_eq!(begin_damage(&mut p, &damage), Some(3));
}

#[test]
fn the_reveals_result_is_carried_apart_from_the_presents() {
    let mut p = Presents::default();
    for reveal in [None, Some(true), Some(false)] {
        let id = p.begin();
        let r = p.finish(id, Sent::Done, reveal, false, false, Instant::now());
        assert_eq!(r.reveal_ok, reveal);
        assert!(r.ok, "a failed reveal does not make the present fail");
        assert!(!r.on_screen);
    }
}

#[test]
fn the_polled_value_and_the_value_the_callback_gets_are_the_same_report() {
    let mut p = Presents::default();
    let seen = Cell::new(None);
    for sent in [
        Sent::Done,
        Sent::Nothing,
        Sent::Failed("buffer: gone".into()),
    ] {
        let id = p.begin();
        let report = p.finish(id, sent, Some(true), true, false, Instant::now());
        // What `Host::report` does next: the callback is given this very value.
        seen.set(Some(report.clone()));
        assert_eq!(p.last(), seen.take().as_ref());
        assert_eq!(p.last(), Some(&report));
    }
}

#[test]
fn a_frames_present_answer_comes_out_of_draw_place_present_and_reveal_is_seen_beside_it() {
    let order = Cell::new(0);
    let reveal_seen = Cell::new(None);
    let mut bmp = Bitmap::new(4, 4);
    let sent = crate::host::run::draw_place_present(
        &mut (),
        &mut bmp,
        |_, _| {},
        |_| Plan::default(),
        |_, _, _| reveal_seen.set(Some(false)),
        |_, _| order.set(order.get() + 1),
        |_, _| Sent::Failed("present: injected".into()),
    );
    assert_eq!(sent, Sent::Failed("present: injected".into()));
    assert_eq!(order.get(), 1);
    assert_eq!(reveal_seen.get(), None, "no change, no reveal");
    // And the success path hands back the success.
    let sent = crate::host::run::draw_place_present(
        &mut (),
        &mut bmp,
        |_, _| {},
        |_| Plan::default(),
        |_, _, _| {},
        |_, _| {},
        |_, _| Sent::Done,
    );
    assert_eq!(sent, Sent::Done);
}

#[test]
fn damage_with_no_area_gives_no_softbuffer_rectangle_so_nothing_is_presented() {
    assert!(softbuffer_damage(&[]).is_empty());
    assert!(softbuffer_damage(&[(5, 5, 5, 9), (7, 2, 3, 8), (1, 1, 1, 1)]).is_empty());
    let d = softbuffer_damage(&[(0, 0, 0, 0), (2, 3, 10, 7)]);
    assert_eq!(d.len(), 1);
    assert_eq!((d[0].x, d[0].y), (2, 3));
    assert_eq!((d[0].width.get(), d[0].height.get()), (8, 4));
}

//! Step ids and undo reports of the text area: what the heads say, which actions seal a typing
//! run, and what the reports list for undo by key, by menu and by call.

use super::test_util::{Rig, ctrl, ctrl_shift, none, shift};
use super::*;
use crate::keys::KeyName;
use DropReason::*;
use UndoEvent::*;

fn id(n: u64) -> StepId {
    let mut a = TextArea::new();
    // Ids come from one history: make n steps and read the last.
    for _ in 0..n {
        a.insert("x");
    }
    a.undo_head().expect("a step")
}

fn reporting() -> Rig {
    Rig::with(TextArea::new().undo_reports(true))
}

#[test]
fn the_reports_are_off_by_default_and_the_ids_and_heads_work_without_them() {
    let mut r = Rig::new("");
    assert!(!r.a.reports_undo());
    r.type_each("ab cd");
    assert_eq!(r.a.take_undo_events(), []);
    assert_eq!(r.a.undo_head(), Some(id(2)));
    assert_eq!(r.a.open_undo_step(), Some(id(2)));
    r.a.undo();
    assert_eq!(r.a.redo_head(), Some(id(2)));
    assert_eq!(r.a.undo_head(), Some(id(1)));
    r.a.set_undo_reports(true);
    assert!(r.a.reports_undo());
    assert_eq!(r.a.take_undo_events(), [], "turning on does not backfill");
    r.a.redo();
    assert_eq!(r.a.take_undo_events(), [Redone(id(2))]);
    r.a.set_undo_reports(false);
    r.a.undo();
    r.a.set_undo_reports(true);
    assert_eq!(r.a.take_undo_events(), []);
}

#[test]
fn ctrl_z_and_the_menus_undo_report_the_head_they_reverted() {
    let mut r = reporting();
    r.type_each("hello world");
    assert_eq!(
        r.a.take_undo_events(),
        [Started(id(1)), Sealed(id(1)), Started(id(2))],
        "the word after the space ended the first run"
    );
    assert_eq!(r.a.undo_head(), Some(id(2)));
    r.key(KeyName::Char('z'), ctrl());
    assert_eq!(r.a.take_undo_events(), [Undone(id(2))]);
    assert_eq!(
        (r.a.undo_head(), r.a.redo_head()),
        (Some(id(1)), Some(id(2)))
    );
    assert!(r.a.apply_menu(MenuAction::Undo));
    assert_eq!(r.a.take_undo_events(), [Undone(id(1))]);
    assert_eq!(r.a.undo_head(), None);
    assert!(r.a.apply_menu(MenuAction::Redo));
    assert_eq!(r.a.take_undo_events(), [Redone(id(1))]);
    r.key(KeyName::Char('y'), ctrl());
    assert_eq!(r.a.take_undo_events(), [Redone(id(2))]);
    r.key(KeyName::Char('z'), ctrl());
    r.key(KeyName::Char('z'), ctrl_shift());
    assert_eq!(r.a.take_undo_events(), [Undone(id(2)), Redone(id(2))]);
    assert!(r.a.undo());
    assert!(r.a.redo());
    assert_eq!(r.a.take_undo_events(), [Undone(id(2)), Redone(id(2))]);
    assert!(!r.a.redo(), "nothing to redo");
    assert_eq!(r.a.take_undo_events(), [], "a refused redo reports nothing");
}

#[test]
fn a_new_edit_after_an_undo_reports_the_redo_ids_dropped() {
    let mut r = reporting();
    r.a.insert("a");
    r.a.insert("b");
    r.a.insert("c");
    r.a.undo();
    r.a.undo();
    r.a.take_undo_events();
    r.a.insert("d");
    assert_eq!(
        r.a.take_undo_events(),
        [
            Dropped(id(2), NewEdit),
            Dropped(id(3), NewEdit),
            Started(id(4))
        ]
    );
}

#[test]
fn a_right_press_with_no_selection_seals_the_typing_run_once_wherever_it_lands() {
    for at in [(1.0, 8.0), (390.0, 8.0), (10.0, 250.0)] {
        let mut r = reporting();
        r.type_each("abc");
        assert_eq!(r.a.take_undo_events(), [Started(id(1))]);
        r.a.secondary_press_with(&mut r.gfx, r.area, at, &mut r.clip);
        assert_eq!(r.a.take_undo_events(), [Sealed(id(1))], "at {at:?}");
        assert_eq!(r.a.open_undo_step(), None);
        r.a.secondary_press_with(&mut r.gfx, r.area, at, &mut r.clip);
        assert_eq!(r.a.take_undo_events(), [], "once");
        r.a.close_menu();
        r.type_each("d");
        assert_eq!(r.a.take_undo_events(), [Started(id(2))]);
    }
}

#[test]
fn a_right_press_inside_a_selection_gives_no_event() {
    let mut r = reporting();
    r.type_each("abc");
    r.a.select_range(0..3);
    r.a.take_undo_events();
    r.a.secondary_press_with(&mut r.gfx, r.area, (1.0, 8.0), &mut r.clip);
    assert_eq!(r.a.selection(), 0..3, "the selection stayed");
    assert_eq!(r.a.take_undo_events(), []);
}

#[test]
fn moving_the_caret_by_key_or_by_call_seals_the_run() {
    let mut r = reporting();
    r.type_each("abc");
    r.key(KeyName::Left, none());
    r.key(KeyName::Left, none());
    assert_eq!(
        r.a.take_undo_events(),
        [Started(id(1)), Sealed(id(1))],
        "the second move found nothing open"
    );
    r.key(KeyName::End, none());
    r.type_each("d");
    r.a.set_caret(0);
    r.a.take_undo_events();
    r.type_each("e");
    r.a.select_range(0..1);
    assert_eq!(r.a.take_undo_events(), [Started(id(3)), Sealed(id(3))]);
}

#[test]
fn end_undo_step_closes_the_run_once_and_the_next_typing_starts_a_new_id() {
    let mut r = reporting();
    assert_eq!(r.a.end_undo_step(), None, "nothing typed, nothing open");
    r.type_each("abc");
    assert_eq!(r.a.open_undo_step(), Some(id(1)));
    assert_eq!(r.a.end_undo_step(), Some(id(1)));
    assert_eq!(r.a.open_undo_step(), None);
    assert_eq!(r.a.end_undo_step(), None);
    assert_eq!(r.a.take_undo_events(), [Started(id(1)), Sealed(id(1))]);
    r.type_each("d");
    assert_eq!(r.a.take_undo_events(), [Started(id(2))]);
    assert_eq!(r.a.undo_steps(), 2);
    assert_eq!(r.a.text(), "abcd");
}

#[test]
fn a_paste_or_an_insert_or_enter_is_never_an_open_step_and_a_backspace_run_is() {
    let mut r = reporting();
    r.a.insert("one");
    assert_eq!(r.a.open_undo_step(), None);
    r.key(KeyName::Enter, none());
    assert_eq!(r.a.open_undo_step(), None);
    r.key(KeyName::Backspace, none());
    r.key(KeyName::Backspace, none());
    assert_eq!(r.a.open_undo_step(), r.a.undo_head());
    assert_eq!(r.a.undo_steps(), 3, "a run of Backspace is one step");
    assert_eq!(
        r.a.take_undo_events(),
        [Started(id(1)), Started(id(2)), Started(id(3))]
    );
}

#[test]
fn the_keyboard_menu_and_cancel_do_not_seal_so_the_application_ends_the_run() {
    let mut r = reporting();
    r.type_each("abc");
    r.key(KeyName::F(10), shift());
    assert!(r.a.menu_open());
    assert_eq!(
        r.a.open_undo_step(),
        Some(id(1)),
        "still open under the menu"
    );
    assert!(r.a.cancel());
    assert_eq!(
        r.a.open_undo_step(),
        Some(id(1)),
        "cancel does not seal either"
    );
    assert_eq!(r.a.take_undo_events(), [Started(id(1))]);
    assert_eq!(r.a.end_undo_step(), Some(id(1)));
    assert_eq!(r.a.take_undo_events(), [Sealed(id(1))]);
}

#[test]
fn a_read_only_area_has_no_heads_and_gets_them_back() {
    let mut r = reporting();
    r.type_each("ab cd");
    r.a.undo();
    assert_eq!(
        (r.a.undo_head(), r.a.redo_head()),
        (Some(id(1)), Some(id(2)))
    );
    r.a.set_read_only(true);
    assert_eq!((r.a.undo_head(), r.a.redo_head()), (None, None));
    assert_eq!(r.a.open_undo_step(), None);
    r.a.set_read_only(false);
    assert_eq!(
        (r.a.undo_head(), r.a.redo_head()),
        (Some(id(1)), Some(id(2)))
    );
}

#[test]
fn end_undo_step_still_closes_a_run_kept_open_under_read_only() {
    let mut r = reporting();
    r.type_each("ab");
    let open = r.a.open_undo_step().expect("a run is open");
    r.a.take_undo_events();
    r.a.set_read_only(true);
    assert_eq!(r.a.open_undo_step(), None);
    assert_eq!(r.a.end_undo_step(), Some(open));
    assert_eq!(r.a.take_undo_events(), [Sealed(open)]);
    r.a.set_read_only(false);
    assert_eq!(r.a.open_undo_step(), None);
}

#[test]
fn the_first_id_is_one_and_each_step_takes_one_number() {
    assert_eq!(id(1).get(), 1);
    assert_eq!(id(3).get(), 3);
}

#[test]
fn set_text_reports_cleared_and_the_ids_keep_counting() {
    let mut r = reporting();
    r.type_each("ab cd");
    r.a.undo();
    r.a.take_undo_events();
    r.a.set_text("fresh");
    assert_eq!(
        r.a.take_undo_events(),
        [Dropped(id(1), Cleared), Dropped(id(2), Cleared)]
    );
    assert_eq!((r.a.undo_head(), r.a.redo_head()), (None, None));
    r.type_each("x");
    assert_eq!(r.a.take_undo_events(), [Started(id(3))]);
    assert_eq!(r.a.undo_head().map(StepId::get), Some(3));
    r.a.set_text("");
    r.a.set_text("");
    assert_eq!(r.a.take_undo_events(), [Dropped(id(3), Cleared)]);
}

#[test]
fn the_step_cap_is_reported_with_the_area_keeping_its_old_depth() {
    let mut r = reporting();
    for _ in 0..MAX_UNDO_STEPS {
        r.a.insert("x");
    }
    r.a.take_undo_events();
    r.a.insert("x");
    assert_eq!(
        r.a.undo_steps(),
        MAX_UNDO_STEPS,
        "the depth is as it always was"
    );
    let ev = r.a.take_undo_events();
    assert_eq!(ev.len(), 2);
    assert_eq!(ev[1], Dropped(id(1), StepCap));
}

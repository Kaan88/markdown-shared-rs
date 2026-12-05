//! Step ids and undo reports of the single-line field ([`TextField::set_undo_reports`]).

use super::context::Clipboard;
use super::*;
use DropReason::*;
use UndoEvent::*;

struct NoClip;

impl Clipboard for NoClip {
    fn may_have_text(&mut self) -> bool {
        false
    }
    fn read(&mut self, _limit: usize) -> Option<String> {
        None
    }
    fn read_first_line(&mut self, _limit: usize, _secret: bool) -> Option<String> {
        None
    }
    fn write(&mut self, _text: &str) -> bool {
        true
    }
}

fn type_text(f: &mut TextField, text: &str) {
    for c in text.chars() {
        let s = c.to_string();
        f.handle_key(&KeyName::Char(c), Mods::default(), Some(&s), false);
    }
}

fn ctrl(f: &mut TextField, c: char) -> Option<bool> {
    let mods = Mods {
        ctrl: true,
        ..Mods::default()
    };
    f.handle_key_with(&KeyName::Char(c), mods, None, true, &mut NoClip)
}

fn field() -> TextField {
    let mut f = TextField::new();
    f.set_undo(true);
    f.set_undo_reports(true);
    f
}

/// The id a field gives to its `n`th step.
fn id(n: u64) -> StepId {
    let mut f = TextField::new();
    f.set_undo(true);
    for i in 0..n {
        f.insert(&i.to_string());
        f.key(EditKey::Home, false, false);
        f.key(EditKey::End, false, false);
    }
    f.undo_head().expect("a step")
}

#[test]
fn a_field_without_undo_or_reports_has_no_ids_and_no_events() {
    let mut f = TextField::new();
    type_text(&mut f, "abc");
    assert_eq!(
        (f.undo_head(), f.redo_head(), f.open_undo_step()),
        (None, None, None)
    );
    assert_eq!(f.end_undo_step(), None);
    assert!(!f.reports_undo());
    f.set_undo(true);
    type_text(&mut f, "abc");
    assert_eq!(f.undo_head(), Some(id(1)), "ids work with the reports off");
    assert_eq!(f.take_undo_events(), []);
}

#[test]
fn ctrl_z_reports_undone_and_ctrl_y_redone() {
    let mut f = field();
    type_text(&mut f, "ab cd");
    assert_eq!(
        f.take_undo_events(),
        [Started(id(1)), Sealed(id(1)), Started(id(2))]
    );
    assert_eq!(f.open_undo_step(), Some(id(2)));
    assert_eq!(ctrl(&mut f, 'z'), Some(true));
    assert_eq!(
        f.take_undo_events(),
        [Undone(id(2))],
        "no Sealed for the open run"
    );
    assert_eq!((f.undo_head(), f.redo_head()), (Some(id(1)), Some(id(2))));
    assert_eq!(f.open_undo_step(), None);
    assert!(f.undo());
    assert_eq!(f.undo_head(), None);
    assert_eq!(ctrl(&mut f, 'y'), Some(true));
    assert!(f.redo());
    assert_eq!(
        f.take_undo_events(),
        [Undone(id(1)), Redone(id(1)), Redone(id(2))]
    );
    assert_eq!(ctrl(&mut f, 'y'), Some(false));
    assert_eq!(f.take_undo_events(), []);
}

#[test]
fn a_move_of_the_caret_or_a_select_all_seals_and_a_key_that_moves_nothing_does_not() {
    let mut f = field();
    type_text(&mut f, "abc");
    f.key(EditKey::End, false, false);
    assert_eq!(
        f.take_undo_events(),
        [Started(id(1))],
        "the caret did not move"
    );
    assert_eq!(f.open_undo_step(), Some(id(1)));
    f.key(EditKey::Home, false, false);
    assert_eq!(f.take_undo_events(), [Sealed(id(1))]);
    f.key(EditKey::End, false, false);
    type_text(&mut f, "d");
    f.select_all();
    assert_eq!(f.take_undo_events(), [Started(id(2)), Sealed(id(2))]);
    f.key(EditKey::End, false, false);
    type_text(&mut f, "e");
    f.select_range(0..1);
    assert_eq!(f.take_undo_events(), [Started(id(3)), Sealed(id(3))]);
    f.key(EditKey::End, false, false);
    type_text(&mut f, "f");
    f.key(EditKey::Left, false, false);
    assert_eq!(f.take_undo_events(), [Started(id(4)), Sealed(id(4))]);
}

#[test]
fn the_first_id_is_one_and_each_step_takes_one_number() {
    assert_eq!(id(1).get(), 1);
    assert_eq!(id(3).get(), 3);
}

#[test]
fn end_undo_step_closes_the_run_once_and_the_next_typing_starts_a_new_id() {
    let mut f = field();
    type_text(&mut f, "abc");
    assert_eq!(f.end_undo_step(), Some(id(1)));
    assert_eq!(f.end_undo_step(), None);
    type_text(&mut f, "d");
    assert_eq!(
        f.take_undo_events(),
        [Started(id(1)), Sealed(id(1)), Started(id(2))]
    );
}

#[test]
fn set_text_and_clear_report_cleared_and_never_reuse_an_id() {
    let mut f = field();
    type_text(&mut f, "ab cd");
    f.undo();
    f.take_undo_events();
    f.set_text("new");
    assert_eq!(
        f.take_undo_events(),
        [Dropped(id(1), Cleared), Dropped(id(2), Cleared)],
        "a commit through set_text drops every id"
    );
    type_text(&mut f, "x");
    f.clear();
    type_text(&mut f, "y");
    assert_eq!(
        f.take_undo_events(),
        [Started(id(3)), Dropped(id(3), Cleared), Started(id(4))]
    );
}

#[test]
fn set_secret_and_set_undo_false_report_cleared_and_a_secret_field_has_no_head() {
    let mut f = field();
    type_text(&mut f, "ab cd");
    f.take_undo_events();
    f.set_secret(true);
    assert_eq!(
        f.take_undo_events(),
        [Dropped(id(1), Cleared), Dropped(id(2), Cleared)]
    );
    f.set_secret(true);
    assert_eq!(f.take_undo_events(), [], "already secret: nothing to drop");
    type_text(&mut f, "zz");
    assert_eq!(f.undo_head(), None);
    assert_eq!(f.open_undo_step(), None);
    assert_eq!(f.take_undo_events(), [], "a secret field records no step");
    f.set_secret(false);
    f.set_text("");
    type_text(&mut f, "q");
    assert_eq!(f.undo_head(), Some(id(3)));
    f.take_undo_events();
    f.set_undo(false);
    assert_eq!(f.take_undo_events(), [Dropped(id(3), Cleared)]);
    assert_eq!(f.undo_head(), None);
    f.set_undo(true);
    type_text(&mut f, "r");
    assert_eq!(f.take_undo_events(), [Started(id(4))]);
}

#[test]
fn turning_reports_off_empties_the_queue_and_turning_them_on_does_not_backfill() {
    let mut f = TextField::new();
    f.set_undo(true);
    type_text(&mut f, "abc");
    f.set_undo_reports(true);
    assert!(f.reports_undo());
    assert_eq!(f.take_undo_events(), []);
    f.key(EditKey::Home, false, false);
    f.set_undo_reports(false);
    assert_eq!(f.take_undo_events(), []);
    assert_eq!(f.undo_head(), Some(id(1)));
}

#[test]
fn a_clone_continues_the_same_ids_and_copies_the_waiting_events() {
    let mut f = field();
    type_text(&mut f, "a");
    let mut g = f.clone();
    f.set_text("");
    g.set_text("");
    type_text(&mut f, "x");
    type_text(&mut g, "y");
    assert_eq!(
        f.undo_head(),
        g.undo_head(),
        "ids belong to one value, not across clones"
    );
    let (ef, eg) = (f.take_undo_events(), g.take_undo_events());
    assert_eq!(ef, eg);
    assert_eq!(
        ef[0],
        Started(id(1)),
        "the copied queue starts with the first step"
    );
}

#[test]
fn a_moved_caret_is_not_an_open_undo_step() {
    let mut f = TextField::new();
    f.set_undo(true);
    type_text(&mut f, "abc");
    assert!(f.open_undo_step().is_some());
    f.caret = 1;
    assert_eq!(f.open_undo_step(), None);
}

#[test]
fn replacing_all_as_a_step_restores_the_prior_selection_on_undo() {
    let mut f = TextField::new();
    f.set_undo(true);
    type_text(&mut f, "son");
    assert!(f.replace_as_step("claude-sonnet-5-5"));
    assert!(f.undo());
    assert_eq!(f.text(), "son");
    assert_eq!(f.caret(), (3, 3));
    assert!(!f.has_selection());
}

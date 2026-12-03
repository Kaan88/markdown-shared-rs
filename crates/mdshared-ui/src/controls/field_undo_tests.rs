//! The undo reports a framed field can turn on ([`FramedField::with_undo_reports`]).

use super::*;
use crate::textfield::UndoEvent;

#[test]
fn with_undo_reports_turns_reports_on_in_the_inner_field_and_not_undo() {
    let plain = FramedField::new();
    assert!(!plain.field().reports_undo(), "off by default");
    let f = FramedField::new().with_undo_reports();
    assert!(f.field().reports_undo());
    assert!(!f.field().has_undo(), "undo itself is a separate choice");
    let both = FramedField::new().with_undo().with_undo_reports();
    assert!(both.field().has_undo() && both.field().reports_undo());
}

#[test]
fn a_framed_field_with_both_reports_the_steps_of_its_text() {
    let mut f = FramedField::new().with_undo().with_undo_reports();
    f.field_mut().insert("abc");
    let head = f.field().undo_head().expect("a step");
    assert_eq!(f.field_mut().take_undo_events(), [UndoEvent::Started(head)]);
    assert_eq!(
        f.field_mut().end_undo_step(),
        Some(head),
        "an insert is typing: open"
    );
    assert_eq!(f.field_mut().take_undo_events(), [UndoEvent::Sealed(head)]);
    assert!(f.field_mut().undo());
    assert_eq!(f.field_mut().take_undo_events(), [UndoEvent::Undone(head)]);
    assert!(f.clear() || f.is_empty());
    assert_eq!(f.field().undo_head(), None);
}

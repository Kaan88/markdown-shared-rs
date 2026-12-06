//! Inspect the bytes at the wipe site while the allocations are still live.

use super::*;
use crate::platform::secret_memory::audit::{Wipe, during};
use std::ops::Range;

fn secret(text: &str) -> TextField {
    let mut field = TextField::new();
    field.set_secret(true);
    field.set_text(text);
    field
}

fn saw(wipes: &[Wipe], address: usize, range: Range<usize>) -> bool {
    wipes
        .iter()
        .any(|w| w.address == address && w.range == range)
}

#[test]
fn deletion_and_shorter_replacement_erase_the_old_tail_at_the_same_address() {
    for (range, key, expected) in [
        (1..3, Some(EditKey::Delete), "a👑z"),
        (3..3, Some(EditKey::Backspace), "a👑z"),
        (3..3, Some(EditKey::Delete), "aéz"),
        (3..7, None, "aé!z"),
    ] {
        let mut field = secret("aé👑z");
        let address = field.text.as_ptr() as usize;
        let old_len = field.text.len();
        field.select_range(range);
        let (changed, wipes) = during(|| match key {
            Some(key) => field.key(key, false, false),
            None => field.insert("!"),
        });
        assert!(changed);
        assert_eq!(field.text(), expected);
        assert_eq!(field.text.as_ptr() as usize, address);
        assert!(saw(&wipes, address, expected.len()..old_len));
    }

    let mut field = secret("keep tail");
    let address = field.text.as_ptr() as usize;
    let end = field.text.len();
    field.select_all();
    let (changed, wipes) = during(|| field.delete_selection());
    assert!(changed && field.is_empty());
    assert!(saw(&wipes, address, 0..end));
}

#[test]
fn growth_wipes_the_previous_allocation_and_keeps_the_prefix_and_suffix() {
    let mut field = secret("aéz");
    field.select_range(1..3);
    let address = field.text.as_ptr() as usize;
    let capacity = field.text.capacity();
    let insert = "鍵".repeat(capacity);
    let (changed, wipes) = during(|| field.insert(&insert));
    assert!(changed);
    assert_eq!(field.text(), format!("a{insert}z"));
    assert_eq!(field.caret(), (1 + insert.len(), 1 + insert.len()));
    assert_ne!(field.text.as_ptr() as usize, address);
    assert!(saw(&wipes, address, 0..capacity));
    assert_eq!(wipes.len(), 2, "the old field and the cleaned input");
}

#[test]
fn insertion_and_equal_length_replacement_fit_without_moving_the_allocation() {
    let mut field = secret("a\0\0\0\0\0\0éz");
    let address = field.text.as_ptr() as usize;
    field.select_range(1..3);
    let (_, wipes) = during(|| assert!(field.insert("界")));
    assert_eq!(field.text(), "a界z");
    assert_eq!(field.text.as_ptr() as usize, address);
    assert_eq!(wipes.len(), 1, "only the cleaned input has been released");
    field.select_range(1..4);
    let (_, wipes) = during(|| assert!(field.insert("NEW")));
    assert_eq!(field.text(), "aNEWz");
    assert_eq!(field.text.as_ptr() as usize, address);
    assert_eq!(wipes.len(), 1);
}

#[test]
fn clear_set_text_replacing_as_a_step_and_dropping_each_erase_the_whole_buffer() {
    let actions: [fn(TextField) -> Option<TextField>; 4] = [
        |mut f: TextField| {
            f.clear();
            Some(f)
        },
        |mut f: TextField| {
            f.set_text("new");
            Some(f)
        },
        |mut f: TextField| {
            assert!(f.replace_as_step("new"));
            Some(f)
        },
        |_: TextField| None,
    ];
    for action in actions {
        let mut field = secret("old secret\0with spare");
        field.set_preedit(Preedit::new("composition".into(), None));
        let value = (field.text.as_ptr() as usize, field.text.capacity());
        let pre = &field.preedit().unwrap().text;
        let composition = (pre.as_ptr() as usize, pre.capacity());
        let (remaining, wipes) = during(|| action(field));
        for (address, capacity) in [value, composition] {
            assert!(saw(&wipes, address, 0..capacity));
        }
        assert_eq!(wipes.len(), 2);
        assert!(remaining.is_none_or(|f| f.preedit().is_none()));
    }
}

#[test]
fn replaced_cancelled_committed_and_cloned_preedit_storage_is_wiped() {
    let mut field = secret("keep");
    let preedit = || Preedit::new("入力".into(), Some((0, 3)));
    assert!(field.set_preedit(preedit()));
    let original = field.preedit().unwrap().text.as_ptr() as usize;
    let (_, wipes) = during(|| assert!(!field.set_preedit(preedit())));
    assert!(saw(&wipes, original, 0.."入力".len()));

    let clone = field.clone();
    let clone_value = clone.text.as_ptr() as usize;
    let clone_pre = clone.preedit().unwrap().text.as_ptr() as usize;
    let (_, wipes) = during(|| drop(clone));
    assert!(saw(&wipes, clone_value, 0.."keep".len()));
    assert!(saw(&wipes, clone_pre, 0.."入力".len()));
    assert_eq!(field.preedit(), preedit().as_ref());

    let pre_address = field.preedit().unwrap().text.as_ptr() as usize;
    let (_, wipes) = during(|| assert!(field.set_preedit(None)));
    assert!(saw(&wipes, pre_address, 0.."入力".len()));

    for (input, changed) in [("鍵\t", true), ("\0", false)] {
        field.set_preedit(preedit());
        let pre_address = field.preedit().unwrap().text.as_ptr() as usize;
        let (_, wipes) = during(|| assert_eq!(field.commit_ime(input), changed));
        assert!(saw(&wipes, pre_address, 0.."入力".len()));
        assert!(wipes.iter().any(|w| w.range == (0..input.len())));
        assert!(field.preedit().is_none());
    }
    assert_eq!(field.text(), "keep鍵 ");
}

#[test]
fn empty_preedit_with_spare_capacity_and_an_identical_replacement_are_wiped() {
    let mut field = secret("existing");
    let mut text = "stale".to_owned();
    let address = text.as_ptr() as usize;
    let capacity = text.capacity();
    text.clear();
    let (_, wipes) = during(|| assert!(!field.set_preedit(Some(Preedit { text, cursor: None }))));
    assert!(saw(&wipes, address, 0..capacity));

    let (_, wipes) = during(|| assert!(!field.replace_as_step("existing")));
    assert_eq!(wipes.len(), 1);
    assert_eq!(wipes[0].range, 0.."existing".len());
    assert_ne!(wipes[0].address, field.text.as_ptr() as usize);
}

#[test]
fn both_paste_routes_erase_the_clipboard_copy_and_the_cleaned_first_line() {
    let _clipboard = paste_fixture("x\0鍵\t\u{2028}\r\nsecond line");
    let prefix = "x\0鍵\t\u{2028}";
    for keyboard in [false, true] {
        let mut field = secret("long enough to reuse this buffer");
        field.select_all();
        let (_, wipes) = during(|| {
            if keyboard {
                let ctrl = Mods {
                    ctrl: true,
                    ..Mods::default()
                };
                assert_eq!(
                    field.handle_key(&KeyName::Char('v'), ctrl, None, true),
                    Some(true)
                );
            } else {
                assert!(field.apply_context_action(ContextAction::Paste));
            }
        });
        assert_eq!(field.text(), "x鍵 \u{2028}");
        assert_eq!(
            wipes
                .iter()
                .filter(|w| w.range == (0..prefix.len()))
                .count(),
            2
        );
        assert_eq!(wipes.len(), 3, "one field tail and two temporary buffers");
        assert_ne!(wipes[1].address, wipes[2].address);
    }
}

#[test]
fn enabling_secret_erases_resident_history_and_spare_and_disabling_keeps_wiping_storage() {
    let mut field = TextField::new();
    field.set_undo(true);
    field.insert("first");
    field.select_all();
    field.insert("next");
    assert!(field.undo());
    assert!(field.can_undo() && field.can_redo());
    field.text.reserve(32);
    let address = field.text.as_ptr() as usize;
    let capacity = field.text.capacity();
    let (_, wipes) = during(|| field.set_secret(true));
    assert!(saw(&wipes, address, "first".len()..capacity));
    // One inserted string on the undo stack, two strings on the redo stack.
    assert_eq!(wipes.iter().filter(|w| w.range == (0..5)).count(), 2);
    assert_eq!(wipes.iter().filter(|w| w.range == (0..4)).count(), 1);
    assert!(!field.can_undo() && !field.can_redo());
    assert_eq!(field.text(), "first");

    let (_, wipes) = during(|| {
        field.set_secret(false);
        drop(field);
    });
    assert!(saw(&wipes, address, 0..capacity));
}

#[test]
fn a_plain_field_still_uses_ordinary_edit_buffers() {
    let (_, wipes) = during(|| {
        let mut field = TextField::new();
        field.set_text("ordinary");
        field.set_undo(true);
        field.insert(" input");
        field.select_range(1..3);
        assert!(field.delete_selection());
        assert!(field.undo());
        assert_eq!(field.text(), "ordinary input");
        field.set_preedit(Preedit::new("line".into(), None));
        field.commit_ime("next");
        field.clear();
    });
    assert!(wipes.is_empty());
}

#[test]
fn turning_secret_off_keeps_edit_buffers_wiping_and_restores_undo() {
    let mut field = secret("sensitive text with space reserved for edits");
    field.set_undo(true);
    field.set_secret(false);
    field.select_all();
    let (_, wipes) = during(|| assert!(field.insert("typed")));
    assert!(wipes.iter().any(|w| w.range == (0..5)));
    assert!(field.can_undo());
    let (_, wipes) = during(|| assert!(field.commit_ime("IME")));
    assert!(wipes.iter().any(|w| w.range == (0..3)));
    let _clipboard = paste_fixture("one\r\ntwo");
    let (_, wipes) = during(|| assert!(field.apply_context_action(ContextAction::Paste)));
    assert_eq!(field.text(), "typedIMEone two");
    assert_eq!(wipes.iter().filter(|w| w.range.start == 0).count(), 2);
    field.select_all();
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    let (_, wipes) = during(|| {
        assert_eq!(
            field.handle_key(&KeyName::Char('v'), ctrl, None, true),
            Some(true)
        )
    });
    assert_eq!(field.text(), "one");
    assert_eq!(wipes.iter().filter(|w| w.range == (0..3)).count(), 2);
    assert!(field.undo());
    assert!(field.redo());
    let (_, wipes) = during(|| assert!(!field.replace_as_step("one")));
    assert_eq!(wipes.iter().filter(|w| w.range == (0..3)).count(), 1);
}

#[test]
fn replacing_a_previously_secret_value_restores_plain_undo_and_layout_for_the_new_value() {
    let mut field = secret("credential");
    field.set_undo(true);
    field.set_secret(false);
    field.set_text("credential");
    assert!(field.shows_protected_text());
    let old = field.text.as_ptr() as usize;
    let capacity = field.text.capacity();
    let (_, wipes) = during(|| field.set_text("public"));
    assert!(saw(&wipes, old, 0..capacity));
    assert!(!field.shows_protected_text());
    let (_, wipes) = during(|| assert!(field.insert("!")));
    assert!(wipes.is_empty());
    assert!(field.undo());
    assert_eq!(field.text(), "public");
}

#[test]
fn hiding_again_wipes_the_history_recorded_while_the_field_was_shown() {
    let mut field = secret("credential");
    field.set_undo(true);
    field.set_secret(false);
    field.select_all();
    field.insert("replacement");
    let (_, wipes) = during(|| field.set_secret(true));
    assert!(wipes.iter().any(|w| w.range == (0.."credential".len())));
    assert!(wipes.iter().any(|w| w.range == (0.."replacement".len())));
    field.set_secret(false);
    assert!(!field.can_undo());
}

#[test]
fn a_protected_fields_clear_replacement_and_drop_even_wipe_resident_undo_strings() {
    let actions: [fn(TextField); 3] = [
        |mut field| field.clear(),
        |mut field| field.set_text("public"),
        drop,
    ];
    for action in actions {
        let mut field = secret("text");
        field.set_secret(false);
        // Leave a step behind the protection guard to exercise cleanup itself.
        let removed = "residual edit".to_owned();
        let address = removed.as_ptr() as usize;
        let capacity = removed.capacity();
        field.history.record(
            Step::many(
                vec![Edit {
                    at: 0,
                    removed,
                    inserted: String::new(),
                }],
                (0, 0),
                (0, 0),
            ),
            Kind::Other,
        );
        let (_, wipes) = during(|| action(field));
        assert!(saw(&wipes, address, 0..capacity));
    }
}

#[test]
fn showing_an_empty_secret_keeps_typing_and_teardown_storage_protected() {
    for clear in [true, false] {
        let mut field = TextField::new();
        field.set_secret(true);
        field.set_secret(false);
        let (_, wipes) = during(|| assert!(field.insert("credential")));
        assert!(field.protects_storage());
        assert!(wipes.iter().any(|w| w.range == (0.."credential".len())));
        let address = field.text.as_ptr() as usize;
        let capacity = field.text.capacity();
        let (_, wipes) = during(|| {
            if clear {
                field.clear();
            } else {
                drop(field);
            }
        });
        assert!(saw(&wipes, address, 0..capacity));
    }
}

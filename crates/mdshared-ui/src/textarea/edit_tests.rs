//! Editing, undo and redo, the maximum length and a read-only area.

use super::test_util::{Lcg, Rig, ctrl, ctrl_shift, none, word};
use super::*;
use crate::keys::KeyName;

#[test]
fn typing_in_one_place_is_one_undo_step_and_a_new_word_after_a_space_starts_another() {
    let mut r = Rig::new("");
    r.type_each("hello world");
    assert_eq!(r.a.text(), "hello world");
    assert_eq!(r.a.undo_steps(), 2, "\"hello \" and \"world\"");
    assert_eq!(r.key(KeyName::Char('z'), ctrl()), Outcome::Edited);
    assert_eq!(r.a.text(), "hello ");
    assert_eq!(r.caret(), 6);
    r.key(KeyName::Char('z'), ctrl());
    assert_eq!(r.a.text(), "");
    assert_eq!(
        r.key(KeyName::Char('z'), ctrl()),
        Outcome::Taken,
        "nothing left"
    );
    r.key(KeyName::Char('y'), ctrl());
    assert_eq!(r.a.text(), "hello ");
    r.key(KeyName::Char('z'), ctrl_shift());
    assert_eq!(r.a.text(), "hello world");
    assert_eq!(r.caret(), 11);
}

#[test]
fn moving_the_caret_or_pressing_enter_ends_a_typing_step() {
    let mut r = Rig::new("");
    r.type_each("ab");
    r.key(KeyName::Left, none());
    r.type_each("c");
    assert_eq!(r.a.text(), "acb");
    assert_eq!(r.a.undo_steps(), 2);
    r.key(KeyName::End, none());
    r.type_each("d\ne");
    assert_eq!(r.a.text(), "acbd\ne");
    // "d", the line break, "e".
    assert_eq!(r.a.undo_steps(), 5);
    r.a.undo();
    assert_eq!(r.a.text(), "acbd\n");
    r.a.undo();
    assert_eq!(r.a.text(), "acbd");
}

#[test]
fn runs_of_backspace_and_of_delete_are_one_step_each() {
    let mut r = Rig::new("abcdef");
    r.a.set_caret(4);
    r.key(KeyName::Backspace, none());
    r.key(KeyName::Backspace, none());
    assert_eq!(r.a.text(), "abef");
    r.key(KeyName::Delete, none());
    r.key(KeyName::Delete, none());
    assert_eq!(r.a.text(), "ab");
    assert_eq!(r.a.undo_steps(), 2);
    r.a.undo();
    assert_eq!(r.a.text(), "abef");
    assert_eq!(r.a.caret(), (2, 2));
    r.a.undo();
    assert_eq!(r.a.text(), "abcdef");
    assert_eq!(
        r.a.caret(),
        (4, 4),
        "the caret comes back where the run began"
    );
}

#[test]
fn undo_brings_back_the_selection_that_typing_replaced() {
    let mut r = Rig::new("one two three");
    r.a.select_range(4..7);
    r.type_each("2");
    assert_eq!(r.a.text(), "one 2 three");
    r.a.undo();
    assert_eq!(r.a.text(), "one two three");
    assert_eq!(r.a.selection(), 4..7);
    assert_eq!(r.a.caret(), (7, 4));
    assert!(r.a.can_redo());
    r.type_each("x");
    assert!(!r.a.can_redo(), "a new edit empties redo");
}

#[test]
fn backspace_and_delete_take_whole_clusters_and_words() {
    let family = "👨\u{200d}👩\u{200d}👧";
    let text = format!("ae\u{301}{family}b");
    let mut r = Rig::new(&text);
    r.a.set_caret(text.len() - 1);
    r.key(KeyName::Backspace, none());
    assert_eq!(r.a.text(), "ae\u{301}b");
    r.key(KeyName::Backspace, none());
    assert_eq!(r.a.text(), "ab", "the accent goes with its letter");
    r.a.set_caret(0);
    r.key(KeyName::Delete, none());
    assert_eq!(r.a.text(), "b");
    let mut w = Rig::new("one two\nthree");
    w.a.set_caret(8);
    w.key(KeyName::Backspace, word());
    assert_eq!(
        w.a.text(),
        "one twothree",
        "the line break is a word of its own"
    );
    w.key(KeyName::Backspace, word());
    assert_eq!(w.a.text(), "one three");
    w.key(KeyName::Delete, word());
    assert_eq!(w.a.text(), "one ");
    assert_eq!(w.key(KeyName::Delete, word()), Outcome::Taken);
}

#[test]
fn paste_is_cleaned_and_one_step_and_cut_and_copy_use_the_clipboard() {
    let mut r = Rig::new("x");
    r.a.set_caret(1);
    r.clip.text = Some("a\r\nb\rc\u{0}".into());
    assert_eq!(r.key(KeyName::Char('v'), ctrl()), Outcome::Edited);
    assert_eq!(r.a.text(), "xa\nb\nc");
    assert_eq!(r.a.undo_steps(), 1);
    r.a.select_range(1..4);
    assert_eq!(r.key(KeyName::Char('c'), ctrl()), Outcome::Taken);
    assert_eq!(r.clip.text.as_deref(), Some("a\nb"));
    assert_eq!(r.key(KeyName::Char('x'), ctrl()), Outcome::Edited);
    assert_eq!(r.a.text(), "x\nc");
    assert_eq!(r.clip.writes, 2);
    // A clipboard text past the limit is not pasted at all.
    r.clip.text = Some("y".repeat(MAX_PASTE_BYTES + 1));
    assert_eq!(r.key(KeyName::Char('v'), ctrl()), Outcome::Taken);
    assert_eq!(r.a.text(), "x\nc");
    // Copy with nothing selected writes nothing.
    r.key(KeyName::Char('c'), ctrl());
    assert_eq!(r.clip.writes, 2);
}

#[test]
fn the_maximum_length_cuts_typing_and_pasting_on_a_cluster_boundary() {
    let mut r = Rig::with(TextArea::with_text("abc").max_chars(5));
    r.a.set_caret(3);
    r.clip.text = Some("de\u{301}f".into());
    r.key(KeyName::Char('v'), ctrl());
    assert_eq!(
        r.a.text(),
        "abcd",
        "e and its accent would pass the limit together"
    );
    r.type_each("z");
    assert_eq!(r.a.text(), "abcdz");
    assert_eq!(r.typed("q"), Outcome::Taken, "full");
    // Replacing a selection makes room.
    r.a.select_range(0..2);
    r.type_each("Q");
    assert_eq!(r.a.text(), "Qcdz");
    assert_eq!(r.a.char_count(), 4);
    // A text set longer than the limit stays, and only gets shorter.
    r.a.set_text("0123456789");
    r.a.set_caret(10);
    assert_eq!(r.typed("x"), Outcome::Taken);
    assert_eq!(r.key(KeyName::Backspace, none()), Outcome::Edited);
}

#[test]
fn a_read_only_area_moves_selects_and_copies_but_never_edits() {
    let mut r = Rig::with(TextArea::with_text("look\nonly").read_only(true));
    assert_eq!(r.typed("x"), Outcome::Taken);
    assert_eq!(r.key(KeyName::Backspace, none()), Outcome::Taken);
    assert_eq!(r.key(KeyName::Enter, none()), Outcome::Unused);
    assert_eq!(r.key(KeyName::Tab, none()), Outcome::Unused);
    r.clip.text = Some("pasted".into());
    assert_eq!(r.key(KeyName::Char('v'), ctrl()), Outcome::Taken);
    assert_eq!(r.key(KeyName::Char('a'), ctrl()), Outcome::Redraw);
    assert_eq!(r.key(KeyName::Char('x'), ctrl()), Outcome::Taken);
    assert_eq!(r.key(KeyName::Char('c'), ctrl()), Outcome::Taken);
    assert_eq!(r.clip.text.as_deref(), Some("look\nonly"));
    assert!(!r.a.insert("x") && !r.a.replace_range(0..1, "y") && !r.a.undo());
    assert!(!r.a.set_preedit(crate::textfield::Preedit::new("か".into(), None)));
    assert_eq!(r.a.text(), "look\nonly");
    assert_eq!(r.a.set_find("o", FindOptions::default()).total, 3);
    assert!(!r.a.replace("0"));
    assert_eq!(r.a.replace_all("0"), 0);
}

#[test]
fn replace_range_is_one_step_and_set_text_forgets_the_history() {
    let mut a = TextArea::with_text("Dear X,\n\n");
    assert!(a.replace_range(5..6, "Ada"));
    assert_eq!(a.text(), "Dear Ada,\n\n");
    assert_eq!(a.caret(), (8, 8));
    assert!(!a.replace_range(5..8, "Ada"), "the same text is no change");
    #[allow(clippy::reversed_empty_ranges)]
    let reversed = 9..2;
    assert!(a.replace_range(reversed, "!"));
    assert_eq!(a.text(), "Dear Ada,!\n\n");
    assert!(a.undo() && a.undo());
    assert_eq!(a.text(), "Dear X,\n\n");
    a.set_text("new\r\ntext");
    assert_eq!(a.text(), "new\ntext");
    assert!(!a.can_undo() && !a.can_redo());
    assert_eq!(a.paragraphs(), 2);
}

#[test]
fn the_history_keeps_only_the_newest_steps() {
    let mut a = TextArea::new();
    for i in 0..MAX_UNDO_STEPS + 20 {
        a.insert(&format!("{}", i % 10));
    }
    assert_eq!(a.undo_steps(), MAX_UNDO_STEPS);
    while a.undo() {}
    assert_eq!(
        a.text().len(),
        20,
        "the oldest twenty steps can no longer be undone"
    );
}

#[test]
fn undoing_every_pseudo_random_edit_gives_the_first_text_and_redoing_them_the_last() {
    let first = "alpha beta\ngamma\n\ndelta ğüş 日本 😀 e\u{301}";
    let mut r = Rig::new(first);
    let mut rng = Lcg(42);
    for _ in 0..300 {
        let len = r.a.text().len();
        let at = rng.below(len + 1);
        match rng.below(8) {
            0 => r.a.set_caret(at),
            1 => r.a.select_range(at..rng.below(len + 1)),
            2 => {
                r.typed(["x", "ü", " ", "日"][rng.below(4)]);
            }
            3 => {
                let m = if rng.below(2) == 0 { none() } else { word() };
                r.key(KeyName::Backspace, m);
            }
            4 => {
                let m = if rng.below(2) == 0 { none() } else { word() };
                r.key(KeyName::Delete, m);
            }
            5 => {
                r.key(KeyName::Enter, none());
            }
            6 => {
                r.a.insert("pasted\ntext");
            }
            _ => {
                r.a.undo();
            }
        }
        assert!(r.a.text().is_char_boundary(r.caret()));
    }
    let last = r.a.text().to_owned();
    while r.a.undo() {}
    assert_eq!(r.a.text(), first);
    while r.a.redo() {}
    assert_eq!(r.a.text(), last);
}

#[test]
fn an_empty_or_control_only_commit_keeps_the_selection() {
    for text in ["", "\u{1b}", "\u{7}\u{0}"] {
        let mut a = TextArea::with_text("hello world");
        a.select_range(0..5);
        assert!(!a.commit_ime(text), "{text:?}");
        assert_eq!(a.text_input(text), Outcome::Unused, "{text:?}");
        assert_eq!(a.text(), "hello world", "{text:?}");
        assert_eq!(a.selection(), 0..5, "{text:?}");
        assert_eq!(a.undo_steps(), 0, "{text:?}");
        // The composition it ends still goes, which is something to draw.
        a.set_preedit(crate::textfield::Preedit::new("か".into(), None));
        assert_eq!(a.text_input(text), Outcome::Redraw, "{text:?}");
        assert_eq!(a.preedit(), None);
        assert_eq!(a.text(), "hello world");
    }
    // `insert` is the explicit call: with a selection, nothing replaces it.
    let mut a = TextArea::with_text("hello world");
    a.select_range(0..5);
    assert!(a.insert(""));
    assert_eq!(a.text(), " world");
}

#[test]
fn a_paste_of_nothing_keeps_the_selection_by_key_and_by_menu() {
    for clipboard in [None, Some(""), Some("\u{1b}\u{7}")] {
        let mut r = Rig::new("hello world");
        r.a.select_range(0..5);
        r.clip.text = clipboard.map(str::to_owned);
        assert_eq!(
            r.key(KeyName::Char('v'), ctrl()),
            Outcome::Unused,
            "{clipboard:?}"
        );
        assert_eq!(r.a.text(), "hello world", "{clipboard:?}");
        assert_eq!(r.a.selection(), 0..5);
        assert_eq!(r.a.undo_steps(), 0);
    }
    // The menu's Paste is the third of its enabled items here. With text it pastes; with a
    // clipboard that cleans to nothing it only closes the menu.
    let cases = [
        ("Z", "Z world"),
        ("\u{1b}", "hello world"),
        ("", "hello world"),
    ];
    for (clipboard, left) in cases {
        let mut r = Rig::new("hello world");
        r.a.select_range(0..5);
        r.clip.text = Some(clipboard.to_owned());
        r.a.secondary_press_with(&mut r.gfx, r.area, (10.0, 8.0), &mut r.clip);
        for _ in 0..3 {
            r.key(KeyName::Down, none());
        }
        r.key(KeyName::Enter, none());
        assert!(!r.a.menu_open());
        assert_eq!(r.a.text(), left, "{clipboard:?}");
    }
}

/// With the history full a new step pushes the oldest out, so the count of steps does not
/// move, and a paste as long as the selection leaves the length alone too: the menu's Paste is
/// an edit all the same (it answered `Redraw`, and an application missed the change).
#[test]
fn a_menu_paste_as_long_as_its_selection_is_an_edit_even_with_the_history_full() {
    for steps in [10, MAX_UNDO_STEPS + 5] {
        let mut r = Rig::new("");
        for i in 0..steps {
            r.a.insert(if i % 2 == 0 { "ab" } else { "\n" });
        }
        r.a.select_range(0..2);
        r.clip.text = Some("XY".to_owned());
        r.a.secondary_press_with(&mut r.gfx, r.area, (5.0, 5.0), &mut r.clip);
        assert!(r.a.menu_open());
        // Undo, Cut, Copy, Paste: Redo is off and is stepped over.
        for _ in 0..4 {
            r.key(KeyName::Down, none());
        }
        assert_eq!(r.key(KeyName::Enter, none()), Outcome::Edited, "{steps}");
        assert!(r.a.text().starts_with("XY"));
        // Copy and Select all are chosen the same way and edit nothing.
        r.a.select_range(0..2);
        r.a.secondary_press_with(&mut r.gfx, r.area, (5.0, 5.0), &mut r.clip);
        for _ in 0..3 {
            r.key(KeyName::Down, none());
        }
        assert_eq!(r.key(KeyName::Enter, none()), Outcome::Redraw, "Copy");
    }
}

#[test]
fn text_that_cannot_fit_at_all_leaves_the_selection() {
    let family = "👨\u{200d}👩\u{200d}👧";
    // A full area whose one selected char cannot make room for a five-char cluster, and a text
    // already past its maximum.
    for (max, selected) in [(11, 0..1), (3, 0..5)] {
        let mut r = Rig::new("hello world");
        r.a.set_max_chars(Some(max));
        r.a.select_range(selected.clone());
        assert_eq!(r.typed(family), Outcome::Taken, "{max}");
        assert!(!r.a.commit_ime(family));
        assert_eq!(r.a.text_input(family), Outcome::Taken);
        assert!(!r.a.insert(family));
        r.clip.text = Some(family.to_owned());
        assert_eq!(r.key(KeyName::Char('v'), ctrl()), Outcome::Taken);
        assert_eq!(r.a.text(), "hello world", "{max}");
        assert_eq!(r.a.selection(), selected);
        assert_eq!(r.a.undo_steps(), 0);
    }
    // What fits in part still goes in, and the empty `insert` still deletes.
    let mut a = TextArea::with_text("hello world").max_chars(11);
    a.select_range(0..1);
    assert!(a.insert("JK"));
    assert_eq!(a.text(), "Jello world");
    a.set_max_chars(Some(0));
    a.select_range(0..5);
    assert!(a.insert(""));
    assert_eq!(a.text(), " world");
}

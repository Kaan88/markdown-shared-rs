//! Undo and redo in the single-line field ([`TextField::set_undo`]).

use super::context::Clipboard;
use super::*;

/// A clipboard in memory.
struct Clip(Option<String>);

impl Clipboard for Clip {
    fn may_have_text(&mut self) -> bool {
        self.0.is_some()
    }
    fn read(&mut self, _limit: usize) -> Option<String> {
        self.0.clone()
    }
    fn read_first_line(&mut self, _limit: usize, _secret: bool) -> Option<String> {
        self.0
            .as_deref()
            .map(|t| t.lines().next().unwrap_or("").to_owned())
    }
    fn write(&mut self, text: &str) -> bool {
        self.0 = Some(text.to_owned());
        true
    }
}

fn mods(ctrl: bool, shift: bool) -> Mods {
    Mods {
        ctrl,
        shift,
        ..Mods::default()
    }
}

fn type_text(f: &mut TextField, text: &str) {
    for c in text.chars() {
        let s = c.to_string();
        f.handle_key(&KeyName::Char(c), Mods::default(), Some(&s), false);
    }
}

fn press(f: &mut TextField, key: KeyName, ctrl: bool, shift: bool) -> Option<bool> {
    f.handle_key_with(&key, mods(ctrl, shift), None, true, &mut Clip(None))
}

fn field() -> TextField {
    let mut f = TextField::new();
    f.set_undo(true);
    f
}

#[test]
fn undo_is_off_by_default_and_ctrl_z_still_goes_to_the_application() {
    let mut f = TextField::new();
    assert!(!f.has_undo());
    type_text(&mut f, "hello");
    assert!(!f.can_undo());
    assert!(!f.undo());
    assert_eq!(press(&mut f, KeyName::Char('z'), true, false), None);
    assert_eq!(press(&mut f, KeyName::Char('y'), true, false), None);
    assert_eq!(press(&mut f, KeyName::Char('z'), true, true), None);
    assert_eq!(f.text(), "hello");
}

#[test]
fn typing_undoes_a_word_at_a_time_and_redoes_back() {
    let mut f = field();
    type_text(&mut f, "hello brave world");
    assert_eq!(press(&mut f, KeyName::Char('z'), true, false), Some(true));
    assert_eq!(f.text(), "hello brave ");
    assert_eq!(f.caret(), (12, 12));
    assert_eq!(press(&mut f, KeyName::Char('z'), true, false), Some(true));
    assert_eq!(f.text(), "hello ");
    assert_eq!(press(&mut f, KeyName::Char('y'), true, false), Some(true));
    assert_eq!(f.text(), "hello brave ");
    assert_eq!(press(&mut f, KeyName::Char('z'), true, true), Some(true));
    assert_eq!(f.text(), "hello brave world");
    assert_eq!(f.caret(), (17, 17));
    assert!(!f.can_redo());
    assert_eq!(press(&mut f, KeyName::Char('y'), true, false), Some(false));
}

#[test]
fn a_backspace_run_is_one_step_and_moving_the_caret_starts_a_new_one() {
    let mut f = field();
    type_text(&mut f, "abcdef");
    for _ in 0..3 {
        press(&mut f, KeyName::Backspace, false, false);
    }
    assert_eq!(f.text(), "abc");
    f.undo();
    assert_eq!(f.text(), "abcdef");
    assert_eq!(f.caret(), (6, 6));
    // Typing after a caret move is a step of its own, even with no space before it.
    f.key(EditKey::Home, false, false);
    type_text(&mut f, "X");
    f.key(EditKey::End, false, false);
    type_text(&mut f, "Y");
    assert_eq!(f.text(), "XabcdefY");
    f.undo();
    assert_eq!(f.text(), "Xabcdef");
    f.undo();
    assert_eq!(f.text(), "abcdef");
    // Delete runs forward are one step too.
    f.key(EditKey::Home, false, false);
    press(&mut f, KeyName::Delete, false, false);
    press(&mut f, KeyName::Delete, false, false);
    assert_eq!(f.text(), "cdef");
    f.undo();
    assert_eq!(f.text(), "abcdef");
    assert_eq!(f.caret(), (0, 0));
}

#[test]
fn paste_cut_and_typing_over_a_selection_are_steps_of_their_own_with_the_selection_back() {
    let mut f = field();
    type_text(&mut f, "one two");
    f.select_range(4..7);
    let mut clip = Clip(Some("three\nfour".into()));
    assert_eq!(
        f.handle_key_with(
            &KeyName::Char('v'),
            mods(true, false),
            None,
            true,
            &mut clip
        ),
        Some(true)
    );
    assert_eq!(f.text(), "one three");
    f.undo();
    assert_eq!(f.text(), "one two");
    assert_eq!(
        f.caret(),
        (7, 4),
        "the selection comes back (caret, anchor)"
    );
    // Cut.
    f.handle_key_with(
        &KeyName::Char('x'),
        mods(true, false),
        None,
        true,
        &mut clip,
    );
    assert_eq!(f.text(), "one ");
    assert_eq!(clip.0.as_deref(), Some("two"));
    f.undo();
    assert_eq!(f.text(), "one two");
    // Typing over a selection, then more typing: the replacement is undone first, whole.
    f.select_range(0..3);
    type_text(&mut f, "ab");
    assert_eq!(f.text(), "ab two");
    f.undo();
    assert_eq!(f.text(), "a two");
    f.undo();
    assert_eq!(f.text(), "one two");
    assert_eq!(f.caret(), (3, 0));
}

#[test]
fn a_new_edit_after_undo_drops_the_redo_and_set_text_forgets_everything() {
    let mut f = field();
    type_text(&mut f, "abc");
    f.undo();
    assert!(f.can_redo());
    type_text(&mut f, "x");
    assert!(!f.can_redo());
    f.set_text("fresh");
    assert!(!f.can_undo() && !f.can_redo());
    type_text(&mut f, "!");
    f.clear();
    assert!(!f.can_undo());
    f.set_text("again");
    type_text(&mut f, "?");
    f.set_undo(false);
    assert!(!f.can_undo());
    f.set_undo(true);
    assert!(!f.can_undo(), "turning undo off forgot the history");
}

#[test]
fn a_secret_field_records_nothing() {
    let mut f = field();
    f.set_secret(true);
    type_text(&mut f, "hunter2");
    press(&mut f, KeyName::Backspace, false, false);
    assert!(!f.can_undo());
    assert_eq!(press(&mut f, KeyName::Char('z'), true, false), Some(false));
    assert_eq!(f.text(), "hunter");
}

#[test]
fn undo_and_redo_keep_multibyte_text_whole() {
    let mut f = field();
    type_text(&mut f, "çağ üö");
    press(&mut f, KeyName::Backspace, true, false);
    assert_eq!(f.text(), "çağ ");
    f.undo();
    assert_eq!(f.text(), "çağ üö");
    while f.undo() {}
    assert_eq!(f.text(), "");
    while f.redo() {}
    assert_eq!(f.text(), "çağ ", "the word deleted again, the last step");
    assert!(f.text().is_char_boundary(f.caret().0));
}

#[test]
fn random_edits_undone_all_the_way_give_the_start_and_redone_give_the_end() {
    // A small LCG drives typing, deleting, moving, selecting and pasting.
    let mut seed: u32 = 0x1234_5678;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) % n
    };
    let mut f = field();
    f.set_text("start");
    let mut clip = Clip(Some("pasté".into()));
    for _ in 0..400 {
        match next(7) {
            0 | 1 => type_text(&mut f, ["a", " ", "ü", "xy"][next(4) as usize]),
            2 => {
                press(&mut f, KeyName::Backspace, next(2) == 0, false);
            }
            3 => {
                press(&mut f, KeyName::Delete, false, false);
            }
            4 => {
                let k = [EditKey::Left, EditKey::Right, EditKey::Home, EditKey::End];
                f.key(k[next(4) as usize], next(2) == 0, next(3) == 0);
            }
            5 => {
                f.handle_key_with(
                    &KeyName::Char('v'),
                    mods(true, false),
                    None,
                    true,
                    &mut clip,
                );
            }
            _ => {
                f.handle_key_with(
                    &KeyName::Char('x'),
                    mods(true, false),
                    None,
                    true,
                    &mut clip,
                );
            }
        }
    }
    let end = f.text().to_owned();
    while f.undo() {}
    assert_eq!(f.text(), "start");
    while f.redo() {}
    assert_eq!(f.text(), end);
}

#[test]
fn making_a_field_secret_forgets_the_undo_and_redo_steps_recorded_before() {
    let mut f = field();
    type_text(&mut f, "abc");
    assert!(f.can_undo());
    f.set_secret(true);
    assert!(!f.can_undo() && !f.can_redo());
    f.select_all();
    type_text(&mut f, "xyz");
    assert!(!press(&mut f, KeyName::Char('z'), true, false).unwrap_or(false));
    assert_eq!(f.text(), "xyz", "undo does not touch a secret's text");
    // The redo stack is forgotten too.
    let mut g = field();
    type_text(&mut g, "abc");
    assert!(g.undo());
    assert!(g.can_redo());
    g.set_secret(true);
    assert!(!g.can_redo());
    assert!(!g.redo());
    assert_eq!(g.text(), "");
}

#[test]
fn a_secret_field_never_replays_a_step_even_one_left_in_its_history() {
    // mdmail's case: Show, type, Hide, type, Ctrl+Z. `set_secret(true)` forgets the steps; this
    // checks the second guard, with a step left in the history behind the setter's back.
    let mut f = field();
    type_text(&mut f, "hunter2");
    f.secret = true;
    type_text(&mut f, "!");
    assert!(!f.can_undo() && !f.can_redo());
    assert!(!f.undo());
    assert!(!press(&mut f, KeyName::Char('z'), true, false).unwrap_or(false));
    assert_eq!(
        f.text(),
        "hunter2!",
        "nothing changes unseen behind the dots"
    );
    f.secret = false;
    assert!(
        f.undo(),
        "the step is still there once the field shows its text again"
    );
    assert_eq!(
        f.text(),
        "!",
        "the shown step comes out; the secret \"!\" was never recorded"
    );
}

#[test]
fn moving_the_caret_away_and_back_ends_the_typing_step() {
    let mut f = field();
    type_text(&mut f, "a");
    press(&mut f, KeyName::Left, false, false);
    press(&mut f, KeyName::Right, false, false);
    type_text(&mut f, "b");
    assert_eq!(f.text(), "ab");
    assert!(f.undo());
    assert_eq!(f.text(), "a", "only the b goes");
    assert!(f.undo());
    assert_eq!(f.text(), "");
    // The same for a selection that is made and given up, and for Home then End.
    let mut f = field();
    type_text(&mut f, "xy");
    f.select_all();
    f.select_range(2..2);
    type_text(&mut f, "z");
    assert!(f.undo());
    assert_eq!(f.text(), "xy");
    // Typing with no move between stays one step.
    let mut f = field();
    type_text(&mut f, "abc");
    assert!(f.undo());
    assert_eq!(f.text(), "");
}

#[test]
fn text_removed_is_copied_only_while_a_step_is_recorded() {
    let copies = || REMOVED_COPIES.with(|n| n.get());
    let run = |f: &mut TextField| {
        type_text(f, "hello");
        f.select_all();
        f.insert("x");
        f.select_all();
        f.delete_selection();
        type_text(f, "abc");
        f.key(EditKey::Backspace, false, false);
        f.key(EditKey::Delete, false, false);
    };
    let before = copies();
    let mut off = TextField::new();
    run(&mut off);
    let mut secret = field();
    secret.set_secret(true);
    run(&mut secret);
    assert_eq!(copies(), before, "undo off, or secret: nothing copied");
    let mut on = field();
    run(&mut on);
    assert!(copies() > before, "undo on: the removed text is kept");
    assert!(on.undo());
}

#[test]
fn undo_returns_when_secret_mode_is_disabled_and_hide_forgets_it() {
    let mut f = field();
    f.set_secret(true);
    f.insert("password");
    f.set_secret(false);
    f.insert("!");
    assert!(f.can_undo());
    assert!(f.undo());
    assert_eq!(f.text(), "password");
    assert!(f.redo());
    f.set_secret(true);
    f.set_secret(false);
    assert!(!f.can_undo());
    assert!(!f.can_redo());
    assert!(f.replace_as_step("new"));
    assert!(f.undo());
    assert_eq!(f.text(), "password!");
}

#[test]
fn empty_fields_release_protection_and_record_undo_after_secret_mode() {
    for clear_first in [false, true] {
        let mut f = field();
        f.set_secret(true);
        if clear_first {
            f.clear();
        }
        f.set_secret(false);
        if clear_first {
            f.set_text("");
        }
        assert!(!f.protects_storage());
        f.insert("plain");
        assert!(f.can_undo());
        assert!(f.undo());
        assert_eq!(f.text(), "");
    }
}

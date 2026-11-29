//! The keys that move the caret and the ones that edit, on shaped text.

use super::test_util::{Rig, ctrl, ctrl_shift, none, shift, sized, word};
use super::*;
use crate::gfx::{Face, Rect};
use crate::keys::KeyName;

/// A paragraph long enough to wrap several times in a narrow area.
const LONG: &str = "The quick brown fox jumps over the lazy dog and keeps running far away \
                    until the end of this rather long paragraph of plain words.";

fn narrow(text: &str) -> Rig {
    let mut r = Rig::new(text);
    r.area = sized(160.0, 300.0);
    r
}

#[test]
fn home_and_end_go_to_the_ends_of_the_visual_line() {
    let mut r = narrow(LONG);
    let first_y = r.caret_rect().y;
    assert_eq!(r.key(KeyName::End, none()), Outcome::Redraw);
    let end = r.caret();
    assert!(
        end > 0 && end < LONG.len(),
        "the end of the first visual line, not the text"
    );
    let rect = r.caret_rect();
    assert_eq!(
        rect.y, first_y,
        "drawn at the end of the first line, not the start of the next"
    );
    assert!(rect.x > 60.0);
    assert_eq!(
        r.key(KeyName::End, none()),
        Outcome::Taken,
        "End again stays"
    );
    r.key(KeyName::Right, none());
    assert!(r.caret_rect().y > first_y, "one step on is the next line");
    r.key(KeyName::Home, none());
    assert_eq!(r.caret(), end, "the next line starts where the first ended");
    assert!(r.caret_rect().y > first_y);
    r.key(KeyName::End, ctrl());
    assert_eq!(r.caret(), LONG.len());
    r.key(KeyName::Home, ctrl());
    assert_eq!(r.caret(), 0);
}

#[test]
fn up_and_down_move_a_visual_line_and_keep_the_goal_across_a_short_line() {
    let text = "a long first line of text\nab\nanother long line of text";
    let mut r = Rig::new(text);
    r.a.set_caret(20);
    let x0 = r.caret_rect().x;
    r.key(KeyName::Down, none());
    assert_eq!(r.caret(), 28, "the end of the short line");
    r.key(KeyName::Down, none());
    let x2 = r.caret_rect().x;
    assert!(
        (x2 - x0).abs() < 8.0,
        "the goal x came back: {x0} then {x2}"
    );
    assert_eq!(r.a.caret().0 - 29, 20, "same column in a monospace face");
    r.key(KeyName::Up, none());
    r.key(KeyName::Up, none());
    assert_eq!(r.caret(), 20);
    r.key(KeyName::Up, none());
    assert_eq!(r.caret(), 0, "up from the first line goes to the start");
    r.key(KeyName::End, ctrl());
    r.key(KeyName::Left, none());
    r.key(KeyName::Down, none());
    assert_eq!(
        r.caret(),
        text.len(),
        "down from the last line goes to the end"
    );
}

#[test]
fn down_walks_every_visual_line_of_a_wrapped_paragraph() {
    let mut r = narrow(LONG);
    let mut ys = vec![r.caret_rect().y];
    while r.caret() < LONG.len() {
        r.key(KeyName::Down, none());
        ys.push(r.caret_rect().y);
        assert!(ys.len() < 50);
    }
    // Each step went one line down (the last to the end of the last line).
    let pitch = super::layout::LINE * super::test_util::SIZE;
    for w in ys.windows(2).take(ys.len() - 2) {
        assert!((w[1] - w[0] - pitch).abs() < 1.5, "{ys:?}");
    }
    assert!(ys.len() > 4, "the paragraph wrapped: {ys:?}");
}

#[test]
fn shift_extends_and_a_plain_arrow_drops_the_selection_at_its_end() {
    let mut r = Rig::new("one\ntwo\nthree");
    r.key(KeyName::Down, shift());
    r.key(KeyName::Right, shift());
    assert_eq!(r.a.selected_text(), "one\nt");
    r.key(KeyName::Right, none());
    assert_eq!(r.a.caret(), (5, 5));
    r.key(KeyName::End, ctrl_shift());
    assert_eq!(r.a.selected_text(), "wo\nthree");
    r.key(KeyName::Left, none());
    assert_eq!(r.a.caret(), (5, 5));
    assert_eq!(r.key(KeyName::Char('a'), ctrl()), Outcome::Redraw);
    assert_eq!(r.a.selected_text(), "one\ntwo\nthree");
}

#[test]
fn left_and_right_never_stop_inside_a_cluster_and_the_word_key_steps_words() {
    let text = "e\u{301}x 👨\u{200d}👩\u{200d}👧 🇹🇷 word\nnext";
    let mut r = Rig::new(text);
    let mut seen = vec![0];
    while r.caret() < text.len() {
        assert_eq!(r.key(KeyName::Right, none()), Outcome::Redraw);
        seen.push(r.caret());
    }
    assert_eq!(seen[1], 3, "e and its accent are one step");
    for at in &seen {
        assert!(text.is_char_boundary(*at));
    }
    assert!(
        seen.len() < text.chars().count(),
        "clusters were stepped whole"
    );
    r.key(KeyName::Left, word());
    assert_eq!(r.caret(), text.len() - 4);
    r.key(KeyName::Left, word());
    assert_eq!(r.caret(), text.len() - 5, "the line break alone");
    assert_eq!(r.key(KeyName::Right, word()), Outcome::Redraw);
    assert_eq!(r.caret(), text.len() - 4);
}

#[test]
fn page_down_moves_the_caret_and_the_view_by_the_view() {
    let text: String = (0..200).map(|i| format!("line {i}\n")).collect();
    let mut r = Rig::new(&text);
    let pitch = super::layout::LINE * super::test_util::SIZE;
    let per_page = ((r.area.rect.h - pitch) / pitch) as usize;
    assert_eq!(r.key(KeyName::PageDown, none()), Outcome::Redraw);
    let line = r.a.text()[..r.caret()].matches('\n').count();
    assert!(
        line.abs_diff(per_page) <= 1,
        "{line} lines down for a page of {per_page}"
    );
    let rect = r.caret_rect();
    assert!(rect.y >= 0.0 && rect.bottom() <= r.area.rect.h, "{rect:?}");
    r.key(KeyName::PageDown, none());
    r.key(KeyName::PageUp, none());
    let back = r.a.text()[..r.caret()].matches('\n').count();
    assert!(back.abs_diff(per_page) <= 1);
    r.key(KeyName::PageUp, none());
    r.key(KeyName::PageUp, none());
    assert_eq!(r.a.text()[..r.caret()].matches('\n').count(), 0);
}

/// Off the Mac. On a Mac the same `Mods` are Command, whose Up and Down are the text's ends:
/// the test after this one.
#[test]
fn ctrl_up_and_down_scroll_a_line_and_leave_the_caret() {
    if crate::keys::MAC {
        return;
    }
    let text: String = (0..100).map(|i| format!("{i}\n")).collect();
    let mut r = Rig::new(&text);
    let y0 = r.caret_rect().y;
    assert_eq!(r.key(KeyName::Down, ctrl()), Outcome::Redraw);
    assert_eq!(r.caret(), 0);
    let pitch = super::layout::LINE * super::test_util::SIZE;
    assert!((y0 - r.caret_rect().y - pitch).abs() < 0.5);
    assert_eq!(r.key(KeyName::Up, ctrl()), Outcome::Redraw);
    assert_eq!(
        r.key(KeyName::Up, ctrl()),
        Outcome::Taken,
        "already at the top"
    );
}

#[test]
fn on_a_mac_command_arrows_go_to_the_ends_of_the_line_and_of_the_text() {
    if !crate::keys::MAC {
        return;
    }
    let mut r = Rig::new(
        "one two
three four
five",
    );
    r.a.set_caret(12);
    r.key(KeyName::Left, ctrl());
    assert_eq!(r.caret(), 8, "the line's start, not a word back");
    r.key(KeyName::Right, ctrl());
    assert_eq!(r.caret(), 18, "the line's end");
    r.key(KeyName::Up, ctrl());
    assert_eq!(r.caret(), 0);
    r.key(KeyName::Down, ctrl());
    assert_eq!(r.caret(), r.a.text().len());
    r.key(KeyName::Up, ctrl_shift());
    assert_eq!(r.a.selected_text(), r.a.text());
}

#[test]
fn the_caret_is_revealed_after_a_jump_and_after_typing_out_of_view() {
    let text: String = (0..500).map(|i| format!("paragraph {i}\n")).collect();
    let mut r = Rig::new(&text);
    r.key(KeyName::End, ctrl());
    let rect = r.caret_rect();
    assert!(rect.y >= 0.0 && rect.bottom() <= 300.0 + 0.5, "{rect:?}");
    r.a.set_caret(0);
    r.a.insert("x");
    let rect = r.caret_rect();
    assert!(rect.y >= 0.0 && rect.y < 30.0, "{rect:?}");
}

#[test]
fn tab_inserts_a_tab_or_spaces_or_is_left_to_the_caller() {
    let mut r = Rig::new("");
    assert_eq!(r.key(KeyName::Tab, none()), Outcome::Edited);
    assert_eq!(r.a.text(), "\t");
    assert_eq!(
        r.key(KeyName::Tab, shift()),
        Outcome::Unused,
        "Shift+Tab moves focus back"
    );
    assert_eq!(r.key(KeyName::Tab, ctrl()), Outcome::Unused);
    let mut s = Rig::with(
        TextArea::with_text("ab")
            .tab_key(TabKey::Spaces)
            .tab_width(4),
    );
    s.a.set_caret(2);
    s.key(KeyName::Tab, none());
    assert_eq!(s.a.text(), "ab  ");
    s.a.set_text("\tx");
    s.a.set_caret(2);
    s.key(KeyName::Tab, none());
    assert_eq!(s.a.text(), "\tx   ", "the tab counts as four columns");
    let mut m = Rig::with(TextArea::new().tab_key(TabKey::MoveFocus));
    assert_eq!(m.key(KeyName::Tab, none()), Outcome::Unused);
    assert!(m.a.is_empty());
}

#[test]
fn a_tab_is_drawn_to_the_next_stop() {
    let mut r = Rig::new("\tx\nabcd\tx\nabcdefgh");
    r.a.set_caret(1);
    let after_tab = r.caret_rect().x;
    r.a.set_caret(8);
    let after_second = r.caret_rect().x;
    r.a.set_caret(r.a.text().len());
    let eight = r.caret_rect().x;
    assert!(
        (after_second - eight).abs() < 1.0,
        "abcd + tab reaches column 8"
    );
    assert!(
        (after_tab * 2.0 - eight).abs() < 1.0,
        "a tab alone reaches column 4"
    );
}

#[test]
fn enter_breaks_the_line_and_ctrl_enter_and_escape_are_the_callers() {
    let mut r = Rig::new("ab");
    r.a.set_caret(1);
    assert_eq!(r.key(KeyName::Enter, none()), Outcome::Edited);
    assert_eq!(r.a.text(), "a\nb");
    assert_eq!(r.key(KeyName::Enter, shift()), Outcome::Edited);
    assert_eq!(r.key(KeyName::Enter, ctrl()), Outcome::Unused);
    assert_eq!(r.key(KeyName::Escape, none()), Outcome::Unused);
    assert_eq!(
        r.key(KeyName::Char('k'), ctrl()),
        Outcome::Unused,
        "a shortcut"
    );
    assert_eq!(r.key(KeyName::F(5), none()), Outcome::Unused);
}

#[test]
fn enter_and_escape_belong_to_a_composing_input_method() {
    let mut r = Rig::new("ab");
    r.a.set_preedit(crate::textfield::Preedit::new("か".into(), None));
    assert_eq!(r.key(KeyName::Enter, none()), Outcome::Taken);
    assert_eq!(r.key(KeyName::Escape, none()), Outcome::Taken);
    assert_eq!(r.a.text(), "ab");
    assert!(r.a.preedit().is_some());
}

#[test]
fn keys_on_an_area_that_cannot_show_text_do_not_panic() {
    for rect in [
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(f32::NAN, 0.0, 100.0, 100.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 100.0),
        Rect::new(0.0, 0.0, 5.0, -3.0),
    ] {
        let mut r = Rig::new("some\ntext");
        r.area = Area::new(rect, Face::Ui, 14.0, 1.0);
        for k in [
            KeyName::Down,
            KeyName::Up,
            KeyName::End,
            KeyName::PageDown,
            KeyName::Left,
        ] {
            assert!(r.key(k, none()).taken());
        }
        assert_eq!(r.key(KeyName::Backspace, none()), Outcome::Taken);
        assert_eq!(r.a.caret_rect(&mut r.gfx, r.area), None);
    }
    let mut z = Rig::new("x");
    z.area = Area::new(Rect::new(0.0, 0.0, 100.0, 100.0), Face::Ui, f32::NAN, 1.0);
    assert!(z.key(KeyName::Down, none()).taken());
    z.area = Area::new(Rect::new(0.0, 0.0, 100.0, 100.0), Face::Ui, 14.0, 0.0);
    assert!(z.key(KeyName::End, none()).taken());
}

#[test]
fn an_empty_text_takes_every_key_without_moving() {
    let mut r = Rig::new("");
    for k in [
        KeyName::Up,
        KeyName::Down,
        KeyName::Left,
        KeyName::Right,
        KeyName::Home,
        KeyName::End,
        KeyName::PageUp,
        KeyName::PageDown,
        KeyName::Backspace,
        KeyName::Delete,
    ] {
        assert_eq!(r.key(k.clone(), none()), Outcome::Taken, "{k:?}");
    }
    assert_eq!(r.caret_rect().x, 0.0);
}

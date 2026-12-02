//! The mouse: clicks, drags, the edge scroll, the menu, the wheel and the scrollbars.

use super::test_util::{Rig, none, shift};
use super::*;
use crate::cursor::Cursor;
use crate::keys::KeyName;

fn lines(n: usize) -> String {
    (0..n).map(|i| format!("line number {i}\n")).collect()
}

/// The middle of the caret's rectangle when the caret is at `at`.
fn point_of(r: &mut Rig, at: usize) -> (f32, f32) {
    let keep = r.a.caret();
    r.a.set_caret(at);
    let c = r.caret_rect();
    r.a.select_range(keep.1..keep.0);
    (c.x, c.y + c.h / 2.0)
}

#[test]
fn a_press_puts_the_caret_where_the_caret_of_that_byte_is_drawn() {
    let text = "first line\nsecond ğüş line\n\nfourth";
    let mut r = Rig::new(text);
    for at in [0, 3, 10, 11, 18, 27, 28, 29, text.len()] {
        let p = point_of(&mut r, at);
        assert_eq!(r.press(p, none()), Outcome::Focus);
        r.release(p);
        assert_eq!(r.caret(), at, "a press at {p:?}");
        assert!(!r.a.has_selection());
    }
    // Right of a line's end is its end; below the text is the end of the text.
    let y = point_of(&mut r, 0).1;
    r.press((390.0, y), none());
    assert_eq!(r.caret(), 10);
    r.press((5.0, 290.0), none());
    assert_eq!(r.caret(), text.len());
}

#[test]
fn double_and_triple_presses_select_a_word_and_a_paragraph_and_shift_extends() {
    let mut r = Rig::new("alpha beta gamma\nnext");
    let p = point_of(&mut r, 8);
    r.press(p, none());
    r.release(p);
    r.press_again(p);
    assert_eq!(r.a.selected_text(), "beta");
    r.release(p);
    r.press_again(p);
    assert_eq!(r.a.selected_text(), "alpha beta gamma");
    r.release(p);
    let q = point_of(&mut r, 2);
    r.press(q, none());
    r.release(q);
    let s = point_of(&mut r, 19);
    r.press(s, shift());
    assert_eq!(r.a.selection(), 2..19);
    assert_eq!(r.a.caret(), (19, 2));
}

#[test]
fn dragging_after_a_double_press_keeps_the_word() {
    let mut r = Rig::new("one two three four");
    let p = point_of(&mut r, 9);
    r.press(p, none());
    r.release(p);
    r.press_again(p);
    assert_eq!(r.a.selected_text(), "three");
    let q = point_of(&mut r, 5);
    r.drag(q);
    assert_eq!(r.a.selection(), 5..13, "back to \"two\" and the word kept");
    let end = point_of(&mut r, 16);
    r.drag(end);
    assert_eq!(r.a.selection(), 8..16);
    assert_eq!(r.release(end), Outcome::Taken);
}

#[test]
fn a_drag_selects_and_held_past_the_bottom_scrolls_on_its_deadline() {
    let text = lines(100);
    let mut r = Rig::new(&text);
    let p = point_of(&mut r, 2);
    r.press(p, none());
    assert!(r.a.is_dragging());
    assert_eq!(r.drag((p.0, 150.0)), Outcome::Redraw);
    assert!(r.a.has_selection());
    assert_eq!(r.a.deadline(), None, "inside the view nothing is due");
    assert_eq!(
        r.drag((p.0, 340.0)),
        Outcome::Redraw,
        "past the bottom it scrolls"
    );
    let due = r.a.deadline().expect("the edge scroll is due again");
    let before = r.caret();
    let early = due - std::time::Duration::from_millis(1);
    assert_eq!(r.a.tick(&mut r.gfx, r.area, early), Outcome::Unused);
    assert_eq!(r.a.tick(&mut r.gfx, r.area, due), Outcome::Redraw);
    assert!(r.caret() > before, "the selection grew with the scroll");
    for _ in 0..2000 {
        match r.a.deadline() {
            Some(d) => {
                r.a.tick(&mut r.gfx, r.area, d);
            }
            None => break,
        }
    }
    assert_eq!(r.a.deadline(), None, "at the end the scroll stops asking");
    assert_eq!(r.caret(), text.len());
    r.release((p.0, 340.0));
    assert!(!r.a.is_dragging());
    assert_eq!(r.a.selection(), 2..text.len());
}

#[test]
fn a_press_outside_ends_a_drag_and_is_not_taken() {
    let mut r = Rig::new("abc");
    r.press((5.0, 5.0), none());
    assert!(r.a.is_dragging());
    assert_eq!(r.press((500.0, 5.0), none()), Outcome::Unused);
    assert!(!r.a.is_dragging());
    assert_eq!(r.drag((5.0, 5.0)), Outcome::Unused);
    assert_eq!(r.release((5.0, 5.0)), Outcome::Unused);
    assert_eq!(r.press((f32::NAN, 5.0), none()), Outcome::Unused);
}

#[test]
fn the_wheel_scrolls_and_at_an_end_is_left_for_a_parent() {
    let mut r = Rig::new(&lines(100));
    let inside = (50.0, 50.0);
    assert_eq!(
        r.a.wheel(&mut r.gfx, r.area, inside, (0.0, 40.0)),
        Outcome::Unused,
        "already at the top"
    );
    assert_eq!(
        r.a.wheel(&mut r.gfx, r.area, inside, (0.0, -60.0)),
        Outcome::Redraw
    );
    let y = r.caret_rect().y;
    assert!(
        (y + 60.0).abs() < 0.5,
        "the caret's line moved up 60 px: {y}"
    );
    assert_eq!(
        r.a.wheel(&mut r.gfx, r.area, (900.0, 50.0), (0.0, -60.0)),
        Outcome::Unused,
        "not over the area"
    );
    for _ in 0..200 {
        r.a.wheel(&mut r.gfx, r.area, inside, (0.0, -100.0));
    }
    assert_eq!(
        r.a.wheel(&mut r.gfx, r.area, inside, (0.0, -100.0)),
        Outcome::Unused
    );
    r.a.set_caret(r.a.text().len());
    let end = r.caret_rect();
    assert!(
        end.bottom() <= 300.5 && end.bottom() > 250.0,
        "the end sits at the bottom: {end:?}"
    );
    assert_eq!(
        r.a.wheel(&mut r.gfx, r.area, inside, (f32::NAN, f32::INFINITY)),
        Outcome::Unused
    );
}

#[test]
fn the_vertical_thumb_drags_the_view_and_its_track_pages() {
    let mut r = Rig::new(&lines(300));
    let (down, across) = r.a.bars(&mut r.gfx, r.area);
    assert!(across.is_none(), "wrapped text needs no horizontal bar");
    let (track, thumb) = down.expect("a long text has a vertical bar");
    let grab = (thumb.x + thumb.w / 2.0, thumb.y + 2.0);
    assert_eq!(r.press(grab, none()), Outcome::Redraw);
    assert_eq!(
        r.a.cursor_at(&mut r.gfx, r.area, grab),
        Some(Cursor::Text),
        "held"
    );
    r.drag((grab.0, track.bottom()));
    r.release((grab.0, track.bottom()));
    let thumb = r.a.bars(&mut r.gfx, r.area).0.unwrap().1;
    assert!(
        (thumb.bottom() - track.bottom()).abs() < 1.0,
        "at the end: {thumb:?}"
    );
    assert_eq!(r.caret(), 0, "the thumb moves the view, not the caret");
    // A press on the track above the thumb pages up.
    let above = (thumb.x + 3.0, track.y + 5.0);
    assert_eq!(
        r.a.cursor_at(&mut r.gfx, r.area, above),
        Some(Cursor::Default)
    );
    r.press(above, none());
    r.release(above);
    let paged = r.a.bars(&mut r.gfx, r.area).0.unwrap().1;
    assert!(paged.y < thumb.y);
}

#[test]
fn without_wrapping_a_long_line_scrolls_across() {
    let long = "x".repeat(300);
    let mut r = Rig::with(TextArea::with_text(&format!("{long}\nshort")).wrap(false));
    r.key(KeyName::End, none());
    let c = r.caret_rect();
    assert!(c.x > 0.0 && c.x < 400.0, "the caret is in view: {c:?}");
    let (_, across) = r.a.bars(&mut r.gfx, r.area);
    let (track, thumb) = across.expect("a horizontal bar");
    assert!(thumb.x > track.x, "scrolled to the right");
    r.key(KeyName::Home, none());
    assert_eq!(r.caret_rect().x, 0.0);
    assert_eq!(
        r.a.wheel(&mut r.gfx, r.area, (50.0, 50.0), (-80.0, 0.0)),
        Outcome::Redraw
    );
    assert!((r.caret_rect().x + 80.0).abs() < 0.5);
}

#[test]
fn a_right_press_moves_the_caret_unless_on_the_selection_and_opens_the_menu() {
    let mut r = Rig::new("one two three");
    r.a.select_range(4..7);
    let on = point_of(&mut r, 5);
    let out =
        r.a.secondary_press_with(&mut r.gfx, r.area, on, &mut r.clip);
    assert_eq!(out, Outcome::Focus);
    assert_eq!(r.a.selection(), 4..7, "a press on the selection keeps it");
    assert!(r.a.menu_open());
    let labels: Vec<_> =
        r.a.context_menu()
            .into_iter()
            .map(|i| (i.id, i.enabled))
            .collect();
    assert_eq!(labels[0], (MenuAction::Undo, false));
    assert_eq!(labels[2], (MenuAction::Cut, true));
    // Escape closes the menu, and the key goes no further.
    assert_eq!(r.key(KeyName::Escape, none()), Outcome::Redraw);
    assert!(!r.a.menu_open());
    let elsewhere = point_of(&mut r, 11);
    r.a.secondary_press_with(&mut r.gfx, r.area, elsewhere, &mut r.clip);
    assert_eq!(r.a.caret(), (11, 11));
    assert_eq!(
        r.a.cursor_at(&mut r.gfx, r.area, (5.0, 5.0)),
        Some(Cursor::Default)
    );
    // A right press outside closes it and goes no further.
    let out =
        r.a.secondary_press_with(&mut r.gfx, r.area, (900.0, 5.0), &mut r.clip);
    assert_eq!(out, Outcome::Redraw);
    assert_eq!(
        r.a.secondary_press_with(&mut r.gfx, r.area, (900.0, 5.0), &mut r.clip),
        Outcome::Unused
    );
    assert!(!r.a.cancel());
}

#[test]
fn the_menu_is_worded_by_the_application_and_its_items_apply() {
    let labels = crate::textfield::EditLabels::new("Kes", "Kopyala", "Yapıştır", "Tümünü seç");
    let mut a = TextArea::with_text("metin")
        .labels(labels)
        .undo_labels("Geri al", "Yinele");
    let words: Vec<_> = a.context_menu().into_iter().map(|i| i.label).collect();
    assert_eq!(
        words,
        [
            "Geri al",
            "Yinele",
            "Kes",
            "Kopyala",
            "Yapıştır",
            "Tümünü seç"
        ]
    );
    assert!(a.apply_menu(MenuAction::SelectAll));
    assert_eq!(a.selected_text(), "metin");
    assert!(!TextArea::new().apply_menu(MenuAction::SelectAll));
    a.insert("x");
    assert!(a.apply_menu(MenuAction::Undo));
    assert_eq!(a.text(), "metin");
    assert!(a.apply_menu(MenuAction::Redo));
    assert_eq!(a.text(), "x");
}

#[test]
fn shift_f10_opens_the_menu_at_the_caret() {
    let mut r = Rig::new("abc\ndef");
    r.a.set_caret(5);
    assert_eq!(r.key(KeyName::F(10), shift()), Outcome::Redraw);
    assert!(r.a.menu_open());
    assert_eq!(r.a.edit_menu_bounds(), None, "not placed until drawn");
    assert!(r.a.close_menu());
    assert!(!r.a.close_menu());
}

#[test]
fn the_cursor_is_the_i_beam_over_the_text_and_the_callers_elsewhere() {
    let mut r = Rig::new("text");
    assert_eq!(
        r.a.cursor_at(&mut r.gfx, r.area, (10.0, 10.0)),
        Some(Cursor::Text)
    );
    assert_eq!(r.a.cursor_at(&mut r.gfx, r.area, (410.0, 10.0)), None);
    assert_eq!(r.a.cursor_at(&mut r.gfx, r.area, (f32::NAN, 10.0)), None);
}

#[test]
fn a_text_changed_under_a_held_double_or_triple_press_ends_the_drag() {
    type Change = fn(&mut TextArea);
    let changes: [(&str, Change); 4] = [
        ("set_text", |a| a.set_text("x")),
        ("replace_range", |a| {
            a.replace_range(0..a.text().len(), "x");
        }),
        ("insert", |a| {
            a.select_all();
            a.insert("x");
        }),
        ("undo", |a| {
            a.undo();
        }),
    ];
    for presses in [2, 3] {
        for (name, change) in changes {
            let mut r = Rig::new("");
            // One undo step that leaves a short text when it is undone.
            r.a.insert("hello world\nsecond line\nthird");
            let at = (60.0, 8.0);
            r.press(at, none());
            for _ in 1..presses {
                r.release(at);
                r.press_again(at);
            }
            assert!(r.a.has_selection() && r.a.is_dragging());
            change(&mut r.a);
            assert!(!r.a.is_dragging(), "{name}");
            let after = r.a.caret();
            r.drag((200.0, 8.0));
            r.release((200.0, 400.0));
            assert_eq!(r.a.caret(), after, "{name}");
            let _ = r.a.selected_text();
        }
    }
}

#[test]
fn setting_the_text_closes_the_edit_menu() {
    let mut r = Rig::new("hello");
    r.a.select_all();
    r.a.secondary_press_with(&mut r.gfx, r.area, (10.0, 8.0), &mut r.clip);
    assert!(r.a.menu_open());
    // Its Cut and Copy were enabled for a selection that the new text does not have.
    r.a.set_text("other");
    assert!(!r.a.menu_open());
}

#[test]
fn the_open_menu_can_be_reached_and_drawn_by_the_caller_as_draw_menu_draws_it() {
    use crate::gfx::Painter;
    let mut r = Rig::new("one two three");
    assert!(r.a.menu().is_none() && r.a.menu_mut().is_none());
    let on = point_of(&mut r, 5);
    r.a.secondary_press_with(&mut r.gfx, r.area, on, &mut r.clip);
    assert!(r.a.menu().is_some());
    let window = Rect::new(0.0, 0.0, 600.0, 400.0);
    for (pal, scale) in [(crate::theme::LIGHT, 1.0), (crate::theme::DARK, 1.5)] {
        let mut ours = mdshared_text::Bitmap::new(900, 600);
        let mut theirs = mdshared_text::Bitmap::new(900, 600);
        {
            let mut p = Painter::new(&mut ours, &mut r.gfx, scale);
            r.a.draw_menu(&mut p, &pal, window);
        }
        let by_draw_menu = r.a.edit_menu_bounds().expect("placed");
        {
            let mut p = Painter::new(&mut theirs, &mut r.gfx, scale);
            r.a.menu_mut().expect("open").draw_in(&mut p, &pal, window);
        }
        assert_eq!(
            ours.pixels, theirs.pixels,
            "the caller's drawing is the area's"
        );
        assert_eq!(r.a.menu().expect("open").presence_bounds(), by_draw_menu);
    }
    // The area still routes keys to the menu the caller drew.
    assert_eq!(r.key(KeyName::Escape, none()), Outcome::Redraw);
    assert!(r.a.menu().is_none());
}

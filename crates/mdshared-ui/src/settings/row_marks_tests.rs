//! The four row marks ([`super::row_marks`]): a note, a disabled row with its reason, a
//! read-only value and a forced drop-down. Drawing is tested by pixels, the keyboard and the
//! pointer through the form's own events, and the first tests are the pin: a form that sets no
//! mark, or sets them on rows it does not have, is the form it was.
//!
//! The sheet: `cargo test -p mdshared-ui settings_row_marks_sheet -- --ignored`, then open
//! target/specimen/settings-row-marks-{light,dark}[-150].png.

use super::{Form, Outcome, Row, Value};
use crate::gfx::{Gfx, Painter, Rect, Rgb};
use crate::keys::{KeyName, Mods};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

const NONE: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
    control: false,
};
const SHIFT: Mods = Mods {
    ctrl: false,
    shift: true,
    alt: false,
    control: false,
};
const PAGE: Rect = Rect {
    x: 20.0,
    y: 10.0,
    w: 640.0,
    h: 520.0,
};

const WRAP: u32 = 1;
const SIZE: u32 = 2;
const MODE: u32 = 3;
const NAME: u32 = 4;
const THEME: u32 = 5;
const RESET: u32 = 6;
const KEY: u32 = 7;
const HELPED: u32 = 8;

fn rows() -> Vec<Row> {
    vec![
        Row::header("Group"),
        Row::toggle(WRAP, "Wrap", true),
        Row::number(SIZE, "Size", 14, 8, 32).unit("px"),
        Row::choice(MODE, "Mode", &["Aa", "Bb", "Cc"], 1),
        Row::text(NAME, "Name", "abc"),
        Row::choice(
            THEME,
            "Theme",
            &["One", "Two", "Three", "Four", "Five", "Six"],
            2,
        ),
        Row::action(RESET, "Reset", "Reset"),
        Row::text(KEY, "Key", "hunter2").secret(),
        Row::toggle(HELPED, "Helped", false).help("The help line"),
    ]
}

fn page() -> Form {
    Form::new("", rows()).inline(560.0)
}

fn drawn(f: &mut Form, pal: &Palette, scale: f32) -> Bitmap {
    let (w, h) = (
        ((PAGE.right() + 20.0) * scale) as u32,
        ((PAGE.bottom() + 20.0) * scale) as u32,
    );
    let mut bmp = Bitmap::new(w, h);
    bmp.clear(pal.page);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        f.draw(&mut p, pal, PAGE, false);
    }
    bmp
}

fn at(b: &Bitmap, x: u32, y: u32) -> Rgb {
    let i = (y as usize * b.width as usize + x as usize) * 4;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

/// Whether every pixel of `r` (scale 1) is `c`.
fn all_of(b: &Bitmap, r: Rect, c: Rgb) -> bool {
    (r.y as u32..r.bottom() as u32)
        .all(|y| (r.x as u32..r.right() as u32).all(|x| at(b, x, y) == c))
}

/// Whether `a` and `b` differ anywhere in `r` (scale 1).
fn differ(a: &Bitmap, b: &Bitmap, r: Rect) -> bool {
    (r.y as u32..r.bottom() as u32)
        .any(|y| (r.x as u32..r.right() as u32).any(|x| at(a, x, y) != at(b, x, y)))
}

fn row_of(f: &Form, id: u32) -> usize {
    f.rows().iter().position(|r| r.id() == Some(id)).unwrap()
}

fn click(f: &mut Form, r: Rect) -> (Outcome, Outcome) {
    let (x, y) = (r.cx(), r.cy());
    (f.press(x, y, NONE, 1), f.release(x, y))
}

/// The ids the keyboard visits with Tab (or Shift+Tab) from the start, each once.
fn walk(f: &mut Form, shift: bool) -> Vec<u32> {
    let mods = if shift { SHIFT } else { NONE };
    if shift {
        // From the end: the first Shift+Tab with the keyboard nowhere goes to the last stop.
        f.focus = None;
    }
    let mut seen = Vec::new();
    for _ in 0..30 {
        if f.key(&KeyName::Tab, mods, None) == Outcome::Unused {
            break;
        }
        if let Some(id) = f.focus_id()
            && !seen.contains(&id)
        {
            seen.push(id);
        }
    }
    seen
}

// ---- the pin ------------------------------------------------------------------------------------

#[test]
fn a_form_with_no_mark_in_use_draws_the_pixels_it_drew_without_them() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let plain = drawn(&mut page(), pal, scale).pixels;
            // Marks on ids the form lacks, on rows of the wrong kind, and an enabled row.
            let mut f = page();
            assert!(!f.show_as_note(99));
            assert!(!f.show_as_value(98));
            assert!(!f.show_as_dropdown(97));
            assert!(!f.set_disabled(96, Some("No".into())));
            assert!(f.set_disabled(WRAP, None));
            assert!(f.set_disabled(SIZE, Some(String::new())));
            assert!(!f.show_as_dropdown(WRAP));
            assert!(!f.show_as_value(WRAP));
            assert!(!f.show_as_value(RESET));
            assert!(!f.show_as_value(KEY));
            // The check box, code and status marks of settings/check_status.rs.
            assert!(!f.set_row_code(95, "x"));
            assert!(!f.set_row_code(SIZE, "x"));
            assert!(f.set_row_code(WRAP, ""));
            assert!(!f.set_status(94, None));
            assert!(f.set_status(SIZE, None));
            assert!(f.show_as_switch(WRAP));
            assert!(drawn(&mut f, pal, scale).pixels == plain);
            // A mark put on and taken off again.
            let mut g = page();
            g.set_disabled(SIZE, Some("Off".into()));
            drawn(&mut g, pal, scale);
            g.set_disabled(SIZE, None);
            assert!(drawn(&mut g, pal, scale).pixels == plain);
        }
    }
}

#[test]
fn a_form_with_no_mark_walks_the_keyboard_and_hits_as_it_did() {
    let mut f = page();
    drawn(&mut f, &LIGHT, 1.0);
    assert_eq!(
        walk(&mut f, false),
        vec![WRAP, SIZE, MODE, NAME, THEME, RESET, KEY, HELPED]
    );
    let seg = f.segment_rect(row_of(&f, MODE), 2);
    assert_eq!(
        click(&mut f, seg).1,
        Outcome::Changed {
            id: MODE,
            value: Value::Choice(2)
        }
    );
}

// ---- a note ---------------------------------------------------------------------------------------

#[test]
fn a_note_row_draws_no_control_and_is_one_line_tall() {
    for pal in [&LIGHT, &DARK] {
        let mut plain = page();
        let before = drawn(&mut plain, pal, 1.0);
        let i = row_of(&plain, WRAP);
        let toggle = plain.control_rect(i);
        let fill = plain.card_colour(pal);
        let row = plain.rect_of_row(i);
        let spot = Rect::new(toggle.x - 1.0, row.y + 2.0, toggle.w + 2.0, row.h - 4.0);
        assert!(!all_of(&before, spot, fill), "the toggle is there to start");

        let mut f = page();
        assert!(f.show_as_note(WRAP));
        let after = drawn(&mut f, pal, 1.0);
        let j = row_of(&f, WRAP);
        let now = f.rect_of_row(j);
        let spot = Rect::new(spot.x, now.y + 2.0, spot.w, now.h - 4.0);
        assert!(all_of(&after, spot, fill), "no control pixels");
        assert_eq!(f.control_rect(j), Rect::default());
        // 2 * 9 of padding and a line of 18.
        assert_eq!(now.h, 36.0);
        // Its label is there.
        let label = Rect::new(now.x + 14.0, now.y + 2.0, 80.0, now.h - 4.0);
        assert!(!all_of(&after, label, fill));
    }
}

#[test]
fn a_note_is_not_a_stop_ignores_the_pointer_and_reports_nothing() {
    let mut f = page();
    assert!(f.show_as_note(WRAP));
    drawn(&mut f, &LIGHT, 1.0);
    // Form::new put the keyboard on the first row; marking took it off.
    assert_eq!(f.focus_id(), None);
    let fwd = walk(&mut f, false);
    assert!(!fwd.contains(&WRAP) && fwd.first() == Some(&SIZE));
    let mut g = page();
    g.show_as_note(WRAP);
    drawn(&mut g, &LIGHT, 1.0);
    let back = walk(&mut g, true);
    assert!(!back.contains(&WRAP) && back.len() == 7);
    assert!(!f.focus_row(WRAP));
    // The row's whole width: a press, a move, a release, a double click.
    let kept = f.focus_id();
    let r = f.rect_of_row(row_of(&f, WRAP));
    for x in [r.x + 20.0, r.cx(), r.right() - 30.0, r.right() - 14.0] {
        assert_eq!(f.press(x, r.cy(), NONE, 1), Outcome::None);
        assert_eq!(f.pointer(x, r.cy()), Outcome::None);
        assert_eq!(f.release(x, r.cy()), Outcome::None);
        assert_eq!(f.press(x, r.cy(), NONE, 2), Outcome::None);
        f.release(x, r.cy());
    }
    assert_eq!(f.value(WRAP), Some(Value::Bool(true)));
    assert_eq!(f.focus_id(), kept);
}

#[test]
fn any_kind_of_row_with_an_id_can_be_a_note_and_its_help_is_not_shown() {
    for id in [WRAP, SIZE, MODE, NAME, THEME, RESET, KEY, HELPED] {
        let mut f = page();
        assert!(f.show_as_note(id), "{id}");
        drawn(&mut f, &LIGHT, 1.0);
        assert_eq!(f.control_rect(row_of(&f, id)), Rect::default());
        assert_eq!(f.rect_of_row(row_of(&f, id)).h, 36.0);
    }
    let mut f = page();
    drawn(&mut f, &LIGHT, 1.0);
    assert_eq!(f.rect_of_row(row_of(&f, HELPED)).h, 52.0);
}

// ---- a disabled row -------------------------------------------------------------------------------

#[test]
fn a_disabled_row_is_skipped_by_tab_and_shift_tab_and_the_arrows() {
    let mut f = page();
    assert!(f.set_disabled(MODE, Some("Needs wrap".into())));
    assert!(f.set_disabled(NAME, Some("Locked".into())));
    drawn(&mut f, &LIGHT, 1.0);
    let fwd = walk(&mut f, false);
    assert_eq!(fwd, vec![WRAP, SIZE, THEME, RESET, KEY, HELPED]);
    let mut g = page();
    g.set_disabled(MODE, Some("Needs wrap".into()));
    drawn(&mut g, &LIGHT, 1.0);
    let back = walk(&mut g, true);
    assert!(!back.contains(&MODE) && back.len() == 7);
    // The arrows walk the same stops.
    let mut h = page();
    h.set_disabled(SIZE, Some("Off".into()));
    drawn(&mut h, &LIGHT, 1.0);
    h.focus_row(WRAP);
    h.key(&KeyName::Down, NONE, None);
    assert_eq!(h.focus_id(), Some(MODE));
    h.key(&KeyName::Up, NONE, None);
    assert_eq!(h.focus_id(), Some(WRAP));
}

#[test]
fn a_disabled_row_ignores_presses_drags_and_keys_and_the_keyboard_cannot_enter_it() {
    let ids = [MODE, SIZE, WRAP, NAME, THEME, RESET];
    let mut f = page();
    for id in ids {
        f.set_disabled(id, Some("Fixed".into()));
    }
    drawn(&mut f, &LIGHT, 1.0);
    for id in ids {
        let i = row_of(&f, id);
        assert!(!f.focus_row(id));
        let c = f.control_rect(i);
        assert!(c.w > 0.0, "the control is still laid out");
        for x in [c.x + 3.0, c.cx(), c.right() - 3.0] {
            assert_eq!(f.press(x, c.cy(), NONE, 1), Outcome::None);
            assert_eq!(f.pointer(x + 5.0, c.cy()), Outcome::None);
            assert_eq!(f.release(x + 5.0, c.cy()), Outcome::None);
        }
        // A key with the keyboard put there by hand goes nowhere.
        f.focus = Some(i);
        for k in [
            KeyName::Space,
            KeyName::Enter,
            KeyName::Left,
            KeyName::Right,
            KeyName::Home,
            KeyName::End,
            KeyName::PageUp,
        ] {
            let o = f.key(&k, NONE, None);
            assert!(matches!(o, Outcome::Unused | Outcome::None), "{k:?}: {o:?}");
        }
        assert_eq!(f.focus_id(), None);
    }
    assert_eq!(f.value(MODE), Some(Value::Choice(1)));
    assert_eq!(f.value(SIZE), Some(Value::Number(14)));
    assert_eq!(f.value(WRAP), Some(Value::Bool(true)));
    assert_eq!(f.value(NAME), Some(Value::Text("abc".into())));
    assert!(f.menu.is_none());
    // The wheel over it is the page's, as over any row, and changes no value.
    let r = f.control_rect(row_of(&f, MODE));
    f.wheel(r.cx(), r.cy(), 10.0);
    assert_eq!(f.value(MODE), Some(Value::Choice(1)));
}

#[test]
fn the_application_can_still_set_a_disabled_rows_value_and_it_shows() {
    let mut f = page();
    f.set_disabled(SIZE, Some("Fixed".into()));
    let before = drawn(&mut f, &LIGHT, 1.0).pixels;
    assert!(f.set_value(SIZE, Value::Number(30)));
    assert_eq!(f.value(SIZE), Some(Value::Number(30)));
    assert!(drawn(&mut f, &LIGHT, 1.0).pixels != before);
}

#[test]
fn a_disabled_rows_reason_is_drawn_in_the_help_line_and_its_own_help_is_not() {
    let form = |help: &str, reason: Option<&str>| {
        let mut f = Form::new(
            "",
            vec![
                Row::header("G"),
                Row::toggle(1, "Wrap", true).help(help),
                Row::toggle(2, "Other", true),
            ],
        )
        .inline(560.0);
        f.set_disabled(1, reason.map(String::from));
        f
    };
    for pal in [&LIGHT, &DARK] {
        let mut f = form("Own help", Some("Needs the switch above"));
        let off = drawn(&mut f, pal, 1.0);
        let reason_plain = drawn(&mut form("Needs the switch above", None), pal, 1.0);
        let own_plain = drawn(&mut form("Own help", None), pal, 1.0);
        let r = f.rect_of_row(1);
        // The help line's place, left of the control.
        let line = Rect::new(r.x + 14.0, r.cy() + 3.0, 200.0, r.h / 2.0 - 6.0);
        assert!(
            !differ(&off, &reason_plain, line),
            "the reason is where help goes"
        );
        assert!(differ(&off, &own_plain, line), "the row's own help is gone");
        // The label is faint and the control faded: the row differs from the enabled one.
        let label = Rect::new(r.x + 14.0, r.y + 4.0, 60.0, r.h / 2.0 - 6.0);
        assert!(differ(&off, &reason_plain, label));
        assert!(differ(&off, &reason_plain, f.control_rect(1)));
    }
}

#[test]
fn a_reason_makes_the_row_as_tall_as_a_row_with_help_and_none_or_empty_enables_it() {
    let mut f = page();
    drawn(&mut f, &LIGHT, 1.0);
    let plain = f.rect_of_row(row_of(&f, WRAP)).h;
    assert!(f.set_disabled(WRAP, Some("Why".into())));
    assert_eq!(f.disabled_reason(WRAP), Some("Why"));
    drawn(&mut f, &LIGHT, 1.0);
    assert_eq!(f.rect_of_row(row_of(&f, WRAP)).h, 52.0);
    assert!(f.set_disabled(WRAP, Some(String::new())));
    assert_eq!(f.disabled_reason(WRAP), None);
    drawn(&mut f, &LIGHT, 1.0);
    assert_eq!(f.rect_of_row(row_of(&f, WRAP)).h, plain);
    f.set_disabled(WRAP, Some("Again".into()));
    f.set_disabled(WRAP, Some("Changed".into()));
    assert_eq!(f.disabled_reason(WRAP), Some("Changed"));
    f.set_disabled(WRAP, None);
    assert_eq!(f.disabled_reason(WRAP), None);
    // The row's own help comes back.
    f.set_disabled(HELPED, Some("Off".into()));
    f.set_disabled(HELPED, None);
    assert_eq!(f.help_of(row_of(&f, HELPED)), "The help line");
    assert_eq!(f.disabled_reason(99), None);
    assert_eq!(f.disabled_reason(0), None);
}

#[test]
fn disabling_the_row_the_keyboard_is_on_or_whose_menu_is_open_lets_go_of_both() {
    let mut f = page();
    drawn(&mut f, &LIGHT, 1.0);
    f.focus_row(THEME);
    f.key(&KeyName::Enter, NONE, None);
    assert!(f.menu.is_some());
    f.set_disabled(THEME, Some("Off".into()));
    assert!(f.menu.is_none());
    assert_eq!(f.focus_id(), None);
    // The next Tab starts from the top.
    f.key(&KeyName::Tab, NONE, None);
    assert_eq!(f.focus_id(), Some(WRAP));
}

// ---- a value row ----------------------------------------------------------------------------------

#[test]
fn a_value_row_shows_the_value_as_text_and_no_field_frame() {
    for pal in [&LIGHT, &DARK] {
        for id in [SIZE, NAME, MODE] {
            let mut plain = page();
            let before = drawn(&mut plain, pal, 1.0);
            let i = row_of(&plain, id);
            let ctrl = plain.control_rect(i);
            let fill = plain.card_colour(pal);
            let mut f = page();
            assert!(f.show_as_value(id));
            let after = drawn(&mut f, pal, 1.0);
            // The frame's edge and the left of the control are card fill.
            let left = Rect::new(ctrl.x - 2.0, ctrl.y - 2.0, ctrl.w - 70.0, ctrl.h + 4.0);
            assert!(!all_of(&before, left, fill), "{id}: a control to start");
            assert!(all_of(&after, left, fill), "{id}: no frame");
            // The value's words are at the right edge.
            let words = Rect::new(ctrl.right() - 60.0, ctrl.y, 60.0, ctrl.h);
            assert!(!all_of(&after, words, fill), "{id}: text");
            // Nothing is closer to the edge than a control's 14 px.
            let gutter = Rect::new(ctrl.right() + 1.0, ctrl.y, 12.0, ctrl.h);
            assert!(all_of(&after, gutter, fill), "{id}: gutter");
            assert_eq!(f.control_rect(i), Rect::default());
            // As tall as a row with a control.
            assert_eq!(f.rect_of_row(i).h, plain.rect_of_row(i).h);
        }
    }
}

#[test]
fn a_value_row_follows_the_value_the_application_sets() {
    let mut f = page();
    for id in [SIZE, NAME, MODE] {
        f.show_as_value(id);
    }
    let a = drawn(&mut f, &LIGHT, 1.0).pixels;
    f.set_value(SIZE, Value::Number(20));
    let b = drawn(&mut f, &LIGHT, 1.0).pixels;
    f.set_value(NAME, Value::Text("a longer name".into()));
    let c = drawn(&mut f, &LIGHT, 1.0).pixels;
    f.set_value(MODE, Value::Choice(0));
    let d = drawn(&mut f, &LIGHT, 1.0).pixels;
    assert!(a != b && b != c && c != d);
}

#[test]
fn a_value_row_is_not_a_stop_and_ignores_the_pointer() {
    let mut f = page();
    f.show_as_value(SIZE);
    f.show_as_value(MODE);
    f.show_as_value(NAME);
    drawn(&mut f, &LIGHT, 1.0);
    assert_eq!(walk(&mut f, false), vec![WRAP, THEME, RESET, KEY, HELPED]);
    assert!(!f.focus_row(NAME));
    for id in [SIZE, MODE, NAME] {
        let r = f.rect_of_row(row_of(&f, id));
        for x in [r.x + 20.0, r.cx(), r.right() - 20.0, r.right() - 5.0] {
            assert_eq!(f.press(x, r.cy(), NONE, 1), Outcome::None);
            assert_eq!(f.release(x, r.cy()), Outcome::None);
        }
    }
    assert_eq!(f.value(SIZE), Some(Value::Number(14)));
    assert_eq!(f.value(NAME), Some(Value::Text("abc".into())));
}

#[test]
fn a_value_row_is_refused_for_a_secret_text_row_a_toggle_an_action_and_an_unknown_id() {
    let mut f = page();
    let plain = drawn(&mut page(), &LIGHT, 1.0).pixels;
    for id in [KEY, WRAP, RESET, HELPED, 0, 55, u32::MAX] {
        assert!(!f.show_as_value(id), "{id}");
    }
    assert!(drawn(&mut f, &LIGHT, 1.0).pixels == plain);
    // A secret row's text is never drawn as a value, even when the mark was set before the row
    // became secret.
    let mut g = Form::new("", vec![Row::text(1, "Key", "hunter2")]).inline(400.0);
    assert!(g.show_as_value(1));
    g.set_rows(vec![Row::text(1, "Key", "hunter2").secret()]);
    // The same steps without the mark are the same drawing, but for the keyboard: the mark took
    // it off the row while it was a value, and it stays off.
    let mut open = Form::new("", vec![Row::text(1, "Key", "hunter2")]).inline(400.0);
    open.focus = None;
    open.set_rows(vec![Row::text(1, "Key", "hunter2").secret()]);
    let (a, b) = (drawn(&mut g, &LIGHT, 1.0), drawn(&mut open, &LIGHT, 1.0));
    let first = a.pixels.iter().zip(&b.pixels).position(|(x, y)| x != y);
    assert!(first.is_none(), "first difference at byte {first:?}");
}

#[test]
fn a_note_and_a_value_mark_on_one_row_take_the_later_call() {
    let mut f = page();
    f.show_as_note(SIZE);
    f.show_as_value(SIZE);
    drawn(&mut f, &LIGHT, 1.0);
    let i = row_of(&f, SIZE);
    assert_eq!(f.rect_of_row(i).h, 46.0);
    f.show_as_note(SIZE);
    drawn(&mut f, &LIGHT, 1.0);
    assert_eq!(f.rect_of_row(i).h, 36.0);
}

#[test]
fn a_disabled_value_row_draws_faint_with_its_reason() {
    let mut f = page();
    f.show_as_value(SIZE);
    let plain = drawn(&mut f, &LIGHT, 1.0);
    f.set_disabled(SIZE, Some("Set by policy".into()));
    let off = drawn(&mut f, &LIGHT, 1.0);
    assert!(plain.pixels != off.pixels);
    assert_eq!(f.rect_of_row(row_of(&f, SIZE)).h, 52.0);
    assert!(!walk(&mut f, false).contains(&SIZE));
}

// ---- a forced drop-down ---------------------------------------------------------------------------

#[test]
fn a_forced_dropdown_opens_a_menu_where_segments_would_have_been() {
    let mut f = page();
    drawn(&mut f, &LIGHT, 1.0);
    let i = row_of(&f, MODE);
    assert!(f.is_segmented(i));
    assert!(f.show_as_dropdown(MODE));
    drawn(&mut f, &LIGHT, 1.0);
    assert!(!f.is_segmented(i));
    let c = f.control_rect(i);
    assert_eq!(click(&mut f, c).1, Outcome::Redraw);
    let (row, menu) = f.menu.as_ref().expect("a menu is open");
    assert_eq!((*row, menu.items.len()), (i, 3));
    assert!(menu.items[1].checked);
    // The keyboard opens it too.
    f.key(&KeyName::Escape, NONE, None);
    assert!(f.menu.is_none());
    f.focus_row(MODE);
    assert_eq!(f.key(&KeyName::Enter, NONE, None), Outcome::Redraw);
    assert!(f.menu.is_some());
}

#[test]
fn the_dropdown_and_segments_marks_each_take_the_other_off() {
    let mut f = page();
    drawn(&mut f, &LIGHT, 1.0);
    let (a, b) = (row_of(&f, MODE), row_of(&f, THEME));
    f.show_as_dropdown(MODE);
    f.show_as_segments(MODE);
    drawn(&mut f, &LIGHT, 1.0);
    assert!(f.is_segmented(a));
    f.show_as_dropdown(MODE);
    drawn(&mut f, &LIGHT, 1.0);
    assert!(!f.is_segmented(a));
    // Six options are segments only when asked, and a later dropdown takes that back.
    assert!(!f.is_segmented(b));
    f.show_as_segments(THEME);
    drawn(&mut f, &LIGHT, 1.0);
    assert!(f.is_segmented(b));
    f.show_as_dropdown(THEME);
    drawn(&mut f, &LIGHT, 1.0);
    assert!(!f.is_segmented(b));
}

#[test]
fn a_forced_dropdown_leaves_a_picture_row_as_pictures() {
    let mut f = Form::new("", vec![Row::choice(1, "Look", &["A", "B"], 0)]).inline(500.0);
    f.show_as_swatches(1, vec![[200, 30, 30], [30, 30, 200]]);
    drawn(&mut f, &LIGHT, 1.0);
    let before = f.control_rect(0);
    f.show_as_dropdown(1);
    drawn(&mut f, &LIGHT, 1.0);
    assert_eq!(f.control_rect(0), before);
}

// ---- kept through set_rows, other kinds of form, nonsense -----------------------------------------

#[test]
fn set_rows_keeps_every_mark_by_id() {
    let mut f = page();
    f.show_as_note(RESET);
    f.show_as_value(SIZE);
    f.show_as_dropdown(MODE);
    f.set_disabled(NAME, Some("Because".into()));
    let before = drawn(&mut f, &LIGHT, 1.0).pixels;
    let same = f.rows().to_vec();
    f.set_rows(same);
    assert!(drawn(&mut f, &LIGHT, 1.0).pixels == before);
    assert_eq!(f.disabled_reason(NAME), Some("Because"));
    // New rows with the same ids, in another order, carry them.
    let mut shuffled = rows();
    shuffled.reverse();
    f.set_rows(shuffled);
    drawn(&mut f, &LIGHT, 1.0);
    assert_eq!(f.control_rect(row_of(&f, RESET)), Rect::default());
    assert_eq!(f.control_rect(row_of(&f, SIZE)), Rect::default());
    assert!(!f.is_segmented(row_of(&f, MODE)));
    assert_eq!(f.disabled_reason(NAME), Some("Because"));
    // A mark whose row is gone is kept for it to come back, and answers None meanwhile.
    f.set_rows(vec![Row::toggle(WRAP, "Wrap", true)]);
    assert_eq!(f.disabled_reason(NAME), None);
    f.set_rows(rows());
    assert_eq!(f.disabled_reason(NAME), Some("Because"));
}

#[test]
fn set_rows_takes_the_keyboard_off_a_row_that_came_back_marked() {
    let mut f = page();
    drawn(&mut f, &LIGHT, 1.0);
    f.focus_row(SIZE);
    f.set_disabled(SIZE, Some("x".into()));
    f.set_rows(rows());
    assert_eq!(f.focus_id(), None);
}

#[test]
fn the_marks_work_in_the_dialog_form_too() {
    let mut f = Form::new("Settings", rows());
    f.show_as_note(WRAP);
    f.set_disabled(MODE, Some("Needs wrap".into()));
    f.show_as_value(SIZE);
    f.show_as_dropdown(NAME);
    let win = Rect::new(0.0, 0.0, 900.0, 700.0);
    for pal in [&LIGHT, &DARK] {
        let mut bmp = Bitmap::new(900, 700);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        f.draw(&mut p, pal, win, false);
    }
    assert_eq!(f.control_rect(row_of(&f, WRAP)), Rect::default());
    let seen = walk(&mut f, false);
    assert!(!seen.contains(&WRAP) && !seen.contains(&MODE) && !seen.contains(&SIZE));
    assert!(seen.contains(&THEME));
    let r = f.rect_of_row(row_of(&f, MODE));
    assert_eq!(f.press(r.cx(), r.cy(), NONE, 1), Outcome::None);
}

#[test]
fn nonsense_input_does_not_panic() {
    // Empty and header-only forms, and ids no row has.
    for rows in [vec![], vec![Row::header("")]] {
        let mut f = Form::new("", rows).inline(300.0);
        for id in [0, 1, u32::MAX] {
            assert!(!f.show_as_note(id));
            assert!(!f.show_as_value(id));
            assert!(!f.show_as_dropdown(id));
            assert!(!f.set_disabled(id, Some("x".repeat(5000))));
            assert_eq!(f.disabled_reason(id), None);
        }
        for size in [0.0, 1.0, 40.0, f32::NAN] {
            let mut bmp = Bitmap::new(60, 60);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            f.draw(&mut p, &LIGHT, Rect::new(0.0, 0.0, size, size), true);
        }
        f.key(&KeyName::Tab, NONE, None);
        f.press(1.0, 1.0, NONE, 1);
    }
    // Every row marked every way, a reason as long as a page, at sizes too small for it.
    let mut f = page();
    for id in 0..12 {
        f.show_as_note(id);
        f.show_as_value(id);
        f.show_as_dropdown(id);
        f.set_disabled(id, Some("a reason ".repeat(500)));
    }
    for (w, h) in [(0.0, 0.0), (5.0, 5.0), (60.0, 30.0), (640.0, 400.0)] {
        let mut bmp = Bitmap::new(700, 500);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        f.draw(&mut p, &DARK, Rect::new(0.0, 0.0, w, h), true);
        assert_eq!(walk(&mut f, false), Vec::<u32>::new());
    }
    // A pseudo-random walk of marks and events keeps the invariant: after an event the keyboard
    // is never on a row that is no control.
    let mut seed = 0x2545_f491_u32;
    let mut next = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        seed >> 8
    };
    let mut f = page();
    drawn(&mut f, &LIGHT, 1.0);
    for _ in 0..400 {
        let id = next() % 10;
        match next() % 8 {
            0 => drop(f.show_as_note(id)),
            1 => drop(f.show_as_value(id)),
            2 => drop(f.show_as_dropdown(id)),
            3 => drop(f.show_as_segments(id)),
            4 => drop(f.set_disabled(id, (next() % 2 == 0).then(|| "r".to_string()))),
            5 => drop(f.key(&KeyName::Tab, NONE, None)),
            6 => drop(f.key(&KeyName::Space, NONE, None)),
            _ => {
                let r = f.rect_of_row((next() % 9) as usize);
                f.press(r.cx(), r.cy(), NONE, 1);
                f.release(r.cx(), r.cy());
            }
        }
        drawn(&mut f, &LIGHT, 1.0);
        f.key(&KeyName::Down, NONE, None);
        if let Some(i) = f.focus
            && i < f.rows().len()
        {
            assert!(!f.is_inert(i));
        }
    }
}

// ---- the sheet ------------------------------------------------------------------------------------

/// A form using all four marks beside ordinary rows, for a person to look at.
#[test]
#[ignore]
fn settings_row_marks_sheet() {
    for (scale, tag) in [(1.0, ""), (1.5, "-150")] {
        for pal in [&LIGHT, &DARK] {
            let (w, h) = (640.0, 860.0);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            bmp.clear(pal.page);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            let mut f = Form::new(
                "",
                vec![
                    Row::header("Ordinary rows"),
                    Row::toggle(1, "Check mail in the background", true).help("Every five minutes"),
                    Row::number(2, "Page size", 50, 10, 200).unit("messages"),
                    Row::choice(3, "Density", &["Compact", "Regular", "Roomy"], 1),
                    Row::text(4, "Display name", "Robin"),
                    Row::header("Marked rows"),
                    Row::choice(5, "Reading pane", &["Right", "Bottom", "Off"], 0),
                    Row::choice(6, "Sort by", &["Date", "Sender", "Subject"], 0),
                    Row::text(7, "Account", "robin@example.org"),
                    Row::number(8, "Storage used", 412, 0, 1000).unit("MB"),
                    Row::choice(9, "Sync", &["Every minute", "Hourly", "Never"], 1),
                    Row::toggle(10, "Encrypt local copies", false).help("Own help, hidden"),
                    Row::toggle(11, "Delete after sync", false),
                    Row::text(12, "Nothing to recover", ""),
                    Row::action(13, "Sign out", "Sign out"),
                    Row::choice(14, "Folder", &["Inbox", "Sent"], 0),
                    Row::number(15, "Retention", 30, 1, 365).unit("days"),
                ],
            )
            .inline(580.0);
            f.show_as_dropdown(5);
            f.show_as_value(7);
            f.show_as_value(8);
            f.show_as_value(9);
            f.set_disabled(10, Some("Needs the account key.".into()));
            f.set_disabled(11, Some("Turned off by your administrator.".into()));
            f.show_as_note(12);
            f.set_disabled(13, Some("Not signed in.".into()));
            f.set_disabled(14, Some("One folder only.".into()));
            f.set_disabled(6, Some("Sorted by date while syncing.".into()));
            f.set_disabled(15, Some("Kept by policy.".into()));
            f.draw(
                &mut p,
                pal,
                Rect::new(20.0, 10.0, w - 40.0, h - 20.0),
                false,
            );
            let theme = if pal.dark { "dark" } else { "light" };
            let out =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
            std::fs::create_dir_all(&out).unwrap();
            bmp.write_png(&out.join(format!("settings-row-marks-{theme}{tag}.png")))
                .unwrap();
        }
    }
}

#[test]
fn disabling_a_row_during_a_slider_or_number_drag_freezes_the_value() {
    for slider in [true, false] {
        let mut f = Form::new("", rows()).inline(560.0);
        f.make_draggable(SIZE);
        if slider {
            f.show_as_slider(SIZE);
        }
        drawn(&mut f, &LIGHT, 1.0);
        let i = row_of(&f, SIZE);
        let (x, y) = if slider {
            let s = f.slider_rect(i);
            (s.x + 1.0, s.cy())
        } else {
            let v = f.stepper_parts(i).1;
            (v.cx(), v.cy())
        };
        f.press(x, y, NONE, 1);
        assert!(f.pointer_move(x + 40.0, y), "slider={slider}: it moved");
        let moved = f.value(SIZE);
        assert_ne!(moved, Some(Value::Number(14)));
        f.set_disabled(SIZE, Some("Fixed".into()));
        f.pointer_move(x + 120.0, y);
        f.pointer_move(x - 120.0, y);
        assert_eq!(f.value(SIZE), moved, "slider={slider}: frozen");
        assert_eq!(
            f.release(x - 120.0, y),
            Outcome::Changed {
                id: SIZE,
                value: moved.clone().unwrap()
            },
            "slider={slider}: the release reports the earlier change"
        );
        assert_eq!(f.value(SIZE), moved);
    }
}

#[test]
fn escape_after_disabling_a_dragged_number_puts_nothing_back() {
    let mut f = Form::new("", rows()).inline(560.0);
    f.make_draggable(SIZE);
    drawn(&mut f, &LIGHT, 1.0);
    let v = f.stepper_parts(row_of(&f, SIZE)).1;
    f.press(v.cx(), v.cy(), NONE, 1);
    f.pointer_move(v.cx() + 40.0, v.cy());
    let moved = f.value(SIZE);
    f.set_disabled(SIZE, Some("Fixed".into()));
    f.key(&KeyName::Escape, NONE, None);
    assert_eq!(f.value(SIZE), moved, "no rollback");
    assert_eq!(f.release(v.cx(), v.cy()), Outcome::None, "the drag is over");
}

const PARA: u32 = 20;
const AFTER: u32 = 21;
const LONG: &str = "Clear deletes every saved snapshot; scans you make later are kept again if history is on.\nLeft alone: 2 snapshot files in C:\\Users\\Example\\AppData\\Local\\Sprawl\\snapshots\\0123456789abcdef0123456789abcdef, a folder History can't tell the scanned folder of.";

fn with_paragraph(paragraph: bool) -> Form {
    let mut f = Form::new(
        "",
        vec![
            Row::header("Group"),
            Row::action(RESET, "History on disk", "Clear"),
            Row::toggle(PARA, LONG, false),
            Row::toggle(AFTER, "After", false),
        ],
    )
    .inline(420.0);
    if paragraph {
        assert!(f.show_as_paragraph(PARA));
    } else {
        assert!(f.show_as_note(PARA));
    }
    f
}

/// A paragraph wraps its words into lines that fit its column, starts a line at each `\n`,
/// breaks a path too long for a line after a backslash, and is as tall as its lines: the row
/// after it starts below it.
#[test]
fn a_paragraph_wraps_into_its_column_and_is_as_tall_as_its_lines() {
    let mut f = with_paragraph(true);
    drawn(&mut f, &LIGHT, 1.0);
    let lines = f.paragraph_lines(PARA).expect("laid out").to_vec();
    assert!(lines.len() >= 5, "{lines:?}");
    // Where and how often the first sentence wraps depends on the font (Linux has other
    // metrics); that it wraps, and that its last line ends at the `\n`, does not.
    let end = lines
        .iter()
        .position(|l| l.ends_with("if history is on."))
        .unwrap_or_else(|| panic!("the first sentence ends a line: {lines:?}"));
    assert!(end >= 1, "the first sentence wraps: {lines:?}");
    assert!(
        lines[0].starts_with("Clear deletes every saved snapshot;")
            && lines
                .get(end + 1)
                .is_some_and(|l| l.starts_with("Left alone:")),
        "a new line at the \\n: {lines:?}"
    );
    assert!(
        lines.iter().any(|l| l.ends_with('\\')),
        "the path breaks after a backslash: {lines:?}"
    );
    assert_eq!(
        lines.join(" ").split_whitespace().collect::<String>(),
        LONG.split_whitespace().collect::<String>(),
        "every word, in order"
    );
    let r = f.rect_of_row(row_of(&f, PARA));
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let room = r.w - 14.0 - 14.0;
    for l in &lines {
        assert!(
            p.measure(crate::gfx::Face::Ui, 13.0, l) <= room + 0.01,
            "{l:?} is wider than {room}"
        );
    }
    assert_eq!(r.h, 2.0 * 8.0 + lines.len() as f32 * 18.0);
    assert_eq!(f.rect_of_row(row_of(&f, AFTER)).y, r.bottom());
    // as a note it was one line, cut
    let mut note = with_paragraph(false);
    drawn(&mut note, &LIGHT, 1.0);
    assert!(note.paragraph_lines(PARA).is_none());
    assert!(note.rect_of_row(row_of(&note, PARA)).h < r.h);
}

/// No line is drawn above a paragraph or inside it; a note has the line above it.
#[test]
fn no_line_is_drawn_above_or_inside_a_paragraph() {
    for pal in [&LIGHT, &DARK] {
        let mut note = with_paragraph(false);
        let b = drawn(&mut note, pal, 1.0);
        let r = note.rect_of_row(row_of(&note, PARA));
        let x = (r.right() - 4.0) as u32;
        assert_eq!(
            at(&b, x, r.y as u32 - 1),
            pal.line,
            "a note has the line above it"
        );
        let mut para = with_paragraph(true);
        let b = drawn(&mut para, pal, 1.0);
        let r = para.rect_of_row(row_of(&para, PARA));
        let x = (r.right() - 4.0) as u32;
        let fill = at(&b, x, (r.y + 4.0) as u32);
        assert_ne!(fill, pal.line);
        for y in r.y as u32 - 1..r.bottom() as u32 - 1 {
            assert_eq!(
                at(&b, x, y),
                fill,
                "no line at y {y} above or inside the paragraph"
            );
        }
        assert_eq!(
            at(&b, x, r.bottom() as u32 - 1),
            pal.line,
            "the row after it has its line"
        );
    }
}

/// In the dialog form a paragraph is a note; a later value mark takes it back; it is kept
/// through new rows and survives sizes too small for it.
#[test]
fn a_paragraph_in_the_dialog_or_taken_back_is_a_note_or_a_value() {
    let mut f = Form::new(
        "Settings",
        vec![
            Row::header("G"),
            Row::toggle(PARA, LONG, false),
            Row::text(NAME, "Name", "abc"),
        ],
    );
    assert!(f.show_as_paragraph(PARA));
    let mut bmp = Bitmap::new(900, 700);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    f.draw(&mut p, &LIGHT, Rect::new(0.0, 0.0, 900.0, 700.0), false);
    assert!(f.paragraph_lines(PARA).is_none(), "a note in the dialog");
    let mut f = Form::new("", vec![Row::header("G"), Row::text(NAME, "Name", "abc")]).inline(400.0);
    assert!(f.show_as_paragraph(NAME));
    assert!(f.show_as_value(NAME));
    f.draw(&mut p, &LIGHT, Rect::new(0.0, 0.0, 400.0, 300.0), false);
    assert!(f.paragraph_lines(NAME).is_none(), "a value now");
    let mut f = with_paragraph(true);
    f.set_rows(f.rows().to_vec());
    for (w, h) in [
        (0.0, 0.0),
        (5.0, 5.0),
        (60.0, 30.0),
        (f32::NAN, 10.0),
        (640.0, 400.0),
    ] {
        f.draw(&mut p, &DARK, Rect::new(0.0, 0.0, w, h), true);
    }
    assert!(
        f.paragraph_lines(PARA).is_some_and(|l| !l.is_empty()),
        "kept through set_rows"
    );
}

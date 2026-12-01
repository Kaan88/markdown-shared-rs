//! The action row with several controls ([`super::trailing`]): where each control is and that
//! the columns stay put when one is missing, the pointer, the keyboard's stops, the overflow
//! menu, what is reported, and the pixels.

use super::{
    ControlPress, Form, Outcome, Row, RowControls, Slot, Style, TRAILING_GAP, TRAILING_MORE_W,
};
use crate::gfx::{Gfx, Painter, Rect, Rgb};
use crate::keys::{KeyName, Mods};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

const PAGE: Rect = Rect {
    x: 10.0,
    y: 10.0,
    w: 620.0,
    h: 600.0,
};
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

const FULL: u32 = 1;
const NO_PILL: u32 = 2;
const BUTTON_ONLY: u32 = 3;
const MORE_ONLY: u32 = 4;
const NOTHING: u32 = 5;
const PLAIN: u32 = 6;

fn full() -> RowControls {
    RowControls::new()
        .pill("Primary")
        .button("Edit")
        .more(&["Make primary", "Remove"])
}

fn page_with(column: f32) -> Form {
    let mut f = Form::new(
        "",
        vec![
            Row::header("Addresses"),
            Row::action(FULL, "alex@example.com", ""),
            Row::action(NO_PILL, "alex@work.example", ""),
            Row::action(BUTTON_ONLY, "sales@work.example", ""),
            Row::action(MORE_ONLY, "spare@work.example", ""),
            Row::action(NOTHING, "none@work.example", ""),
            Row::action(PLAIN, "Reset", "Reset"),
        ],
    )
    .inline(column);
    for id in [FULL, NO_PILL, BUTTON_ONLY, MORE_ONLY] {
        f.describe_action(id, "A line of help");
    }
    f.show_with_controls(FULL, full());
    f.show_with_controls(
        NO_PILL,
        RowControls::new()
            .button("Edit")
            .more(&["Make primary", "Remove"]),
    );
    f.show_with_controls(BUTTON_ONLY, RowControls::new().button("Edit"));
    f.show_with_controls(MORE_ONLY, RowControls::new().more(&["Make primary"]));
    f.show_with_controls(NOTHING, RowControls::new().pill("Info"));
    f
}

struct T {
    f: Form,
    gfx: Gfx,
    bmp: Bitmap,
}

impl T {
    fn new() -> T {
        T::with(page_with(560.0))
    }
    fn with(f: Form) -> T {
        let mut t = T {
            f,
            gfx: Gfx::new(),
            bmp: Bitmap::new(640, 620),
        };
        t.draw(&LIGHT, 1.0);
        t
    }
    fn draw(&mut self, pal: &Palette, scale: f32) {
        self.bmp = Bitmap::new((640.0 * scale) as u32, (620.0 * scale) as u32);
        self.bmp.clear(pal.page);
        let mut p = Painter::new(&mut self.bmp, &mut self.gfx, scale);
        self.f.draw(&mut p, pal, PAGE, false);
    }
    fn row(&self, id: u32) -> usize {
        self.f
            .rows()
            .iter()
            .position(|r| r.id() == Some(id))
            .unwrap()
    }
    fn slot(&self, id: u32, slot: Slot) -> Rect {
        self.f.slot_rect(self.row(id), slot)
    }
    fn click(&mut self, r: Rect) -> Outcome {
        let a = self.f.press(r.cx(), r.cy(), NONE, 1);
        match self.f.release(r.cx(), r.cy()) {
            Outcome::None => a,
            o => o,
        }
    }
    fn key(&mut self, k: KeyName) -> Outcome {
        self.f.key(&k, NONE, None)
    }
    fn tab(&mut self, shift: bool) -> Outcome {
        self.f
            .key(&KeyName::Tab, if shift { SHIFT } else { NONE }, None)
    }
}

fn px(b: &Bitmap, x: f32, y: f32, scale: f32) -> Rgb {
    let i = ((y * scale) as usize * b.width as usize + (x * scale) as usize) * 4;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

// ---- the controls' places -----------------------------------------------------------------------

#[test]
fn each_control_has_a_rectangle_at_the_rows_right_and_none_are_empty_when_present() {
    let t = T::new();
    let row = t.f.rect_of_row(t.row(FULL));
    let more = t.slot(FULL, Slot::More);
    let button = t.slot(FULL, Slot::Button);
    let pill = t.slot(FULL, Slot::Pill);
    assert_eq!((more.w, more.h), (TRAILING_MORE_W, 28.0));
    assert_eq!(more.right(), row.right() - 14.0);
    assert_eq!(button.right(), more.x - TRAILING_GAP);
    assert!(button.w > 40.0 && button.h == 28.0);
    // Centred in the row, and the pill after the label's text and before the controls.
    assert_eq!(more.cy(), row.cy());
    assert!(pill.w > 30.0 && pill.h == 18.0);
    assert!(pill.x > row.x + 14.0 + 60.0 && pill.right() < button.x - 4.0);
    // The pill's centre is on the label's line (the row has a help line).
    assert_eq!(pill.cy(), row.cy() - 7.5);
    for r in [more, button, pill] {
        assert!(r.y >= row.y && r.bottom() <= row.bottom());
    }
    // A control a row lacks has no rectangle.
    assert_eq!(t.slot(NO_PILL, Slot::Pill), Rect::default());
    assert_eq!(t.slot(BUTTON_ONLY, Slot::More), Rect::default());
    assert_eq!(t.slot(MORE_ONLY, Slot::Button), Rect::default());
    // And a row that is not one, a header, or a row out of range.
    assert_eq!(t.slot(PLAIN, Slot::More), Rect::default());
    assert_eq!(t.f.slot_rect(0, Slot::Button), Rect::default());
    assert_eq!(t.f.slot_rect(99, Slot::Button), Rect::default());
}

#[test]
fn the_slots_stay_in_their_columns_when_a_control_is_missing() {
    let t = T::new();
    // The overflow button is at the same place in every row that has one, and the button is at
    // the same place in every row that has one, whether or not the overflow is there.
    let more_x = t.slot(FULL, Slot::More).x;
    assert_eq!(t.slot(NO_PILL, Slot::More).x, more_x);
    assert_eq!(t.slot(MORE_ONLY, Slot::More).x, more_x);
    let button_x = t.slot(FULL, Slot::Button).x;
    assert_eq!(t.slot(NO_PILL, Slot::Button).x, button_x);
    assert_eq!(
        t.slot(BUTTON_ONLY, Slot::Button).x,
        button_x,
        "no overflow button: the Edit button does not move over"
    );
    // The control rectangle (what the label gives way to) spans what is there.
    let c = t.f.control_rect(t.row(FULL));
    assert_eq!(c.x, button_x);
    let c = t.f.control_rect(t.row(MORE_ONLY));
    assert_eq!(c.x, more_x);
    let c = t.f.control_rect(t.row(NOTHING));
    assert_eq!(c.w, 0.0);
}

#[test]
fn the_slots_are_the_same_pixels_whether_or_not_the_pill_is_there() {
    for (pal, scale) in [(&LIGHT, 1.0), (&DARK, 1.0), (&LIGHT, 1.5), (&DARK, 1.5)] {
        let mut t = T::new();
        t.draw(pal, scale);
        // The control columns of two rows of the same height, one with a pill and one without.
        let (a, b) = (t.row(FULL), t.row(NO_PILL));
        let (ra, rb) = (t.f.rect_of_row(a), t.f.rect_of_row(b));
        assert_eq!(ra.h, rb.h);
        let from = t.slot(FULL, Slot::Button).x;
        let to = ra.right() - 2.0;
        let mut same = 0;
        let mut y = 2.0;
        while y < ra.h - 2.0 {
            let mut x = from;
            while x < to {
                assert_eq!(
                    px(&t.bmp, x, ra.y + y, scale),
                    px(&t.bmp, x, rb.y + y, scale),
                    "({x}, {y}) dark {} at {scale}",
                    pal.dark
                );
                same += 1;
                x += 1.0;
            }
            y += 1.0;
        }
        assert!(same > 1000);
    }
}

#[test]
fn a_pill_that_does_not_fit_beside_the_label_is_not_drawn() {
    let mut f = page_with(560.0);
    f.show_with_controls(
        FULL,
        full().pill("A pill far too long to fit beside this label and the buttons ".repeat(8)),
    );
    let t = T::with(f);
    assert_eq!(t.slot(FULL, Slot::Pill), Rect::default());
    // Its place is not a stop or a hit; the others are as they were.
    assert!(t.slot(FULL, Slot::More).w > 0.0);
    // A narrow column too.
    let t = T::with(page_with(300.0));
    let pill = t.slot(FULL, Slot::Pill);
    assert!(pill.w == 0.0 || pill.right() < t.slot(FULL, Slot::Button).x);
}

#[test]
fn a_form_not_laid_out_has_no_rectangles() {
    let f = page_with(560.0);
    assert_eq!(f.slot_rect(1, Slot::More), Rect::default());
}

// ---- the pointer --------------------------------------------------------------------------------

#[test]
fn a_click_on_the_button_is_an_action_and_says_which_control() {
    let mut t = T::new();
    let r = t.slot(FULL, Slot::Button);
    assert_eq!(t.click(r), Outcome::Action(FULL));
    assert_eq!(
        t.f.take_control_press(),
        Some(ControlPress {
            id: FULL,
            slot: Slot::Button,
            item: None
        })
    );
    assert_eq!(t.f.take_control_press(), None, "once");
    assert_eq!(t.f.focus_id(), Some(FULL));
    assert_eq!(t.f.focus_slot(), Some((FULL, Slot::Button)));
    // Another row's button is that row's.
    let r = t.slot(BUTTON_ONLY, Slot::Button);
    assert_eq!(t.click(r), Outcome::Action(BUTTON_ONLY));
    assert_eq!(t.f.take_control_press().unwrap().id, BUTTON_ONLY);
}

#[test]
fn a_press_that_leaves_the_control_before_the_button_comes_up_does_nothing() {
    let mut t = T::new();
    let (b, m) = (t.slot(FULL, Slot::Button), t.slot(FULL, Slot::More));
    t.f.press(b.cx(), b.cy(), NONE, 1);
    assert_eq!(t.f.release(m.cx(), m.cy()), Outcome::None);
    assert_eq!(t.f.take_control_press(), None);
    assert!(!t.f.popup_open());
    // A press the window lost does not act either.
    t.f.press(b.cx(), b.cy(), NONE, 1);
    assert_eq!(t.f.cancel(), Outcome::Redraw);
    assert_eq!(t.f.release(b.cx(), b.cy()), Outcome::None);
    assert_eq!(t.f.take_control_press(), None);
}

#[test]
fn the_overflow_button_opens_its_menu_and_a_choice_is_reported_with_its_item() {
    let mut t = T::new();
    let m = t.slot(FULL, Slot::More);
    assert_eq!(t.click(m), Outcome::Redraw);
    assert!(t.f.popup_open());
    assert_eq!(t.f.take_control_press(), None, "opening is not a press");
    t.draw(&LIGHT, 1.0);
    let item = t.f.menu.as_ref().unwrap().1.row_rect(1);
    assert!(item.y > m.bottom(), "under the button");
    t.f.press(item.cx(), item.cy(), NONE, 1);
    assert_eq!(t.f.release(item.cx(), item.cy()), Outcome::Action(FULL));
    assert!(!t.f.popup_open());
    assert_eq!(
        t.f.take_control_press(),
        Some(ControlPress {
            id: FULL,
            slot: Slot::More,
            item: Some(1)
        })
    );
    // A press outside the menu closes it and chooses nothing.
    t.click(m);
    assert!(t.f.popup_open());
    t.f.press(5.0, 5.0, NONE, 1);
    assert!(!t.f.popup_open());
    assert_eq!(t.f.take_control_press(), None);
}

#[test]
fn a_plain_pill_is_a_statement_and_a_pressable_one_is_a_control() {
    let mut t = T::new();
    let pill = t.slot(FULL, Slot::Pill);
    let o = t.click(pill);
    assert!(!matches!(o, Outcome::Action(_)), "{o:?}");
    assert_eq!(t.f.take_control_press(), None);
    assert_eq!(
        t.f.focus_slot(),
        Some((FULL, Slot::Button)),
        "the keyboard skips it"
    );
    // Made pressable it is.
    let mut f = page_with(560.0);
    f.show_with_controls(FULL, full().pill_pressable(true));
    let mut t = T::with(f);
    let pill = t.slot(FULL, Slot::Pill);
    assert_eq!(t.click(pill), Outcome::Action(FULL));
    assert_eq!(
        t.f.take_control_press(),
        Some(ControlPress {
            id: FULL,
            slot: Slot::Pill,
            item: None
        })
    );
}

#[test]
fn a_press_on_the_rest_of_the_row_is_not_a_control() {
    let mut t = T::new();
    let row = t.f.rect_of_row(t.row(FULL));
    let o = t.click(Rect::new(row.x + 20.0, row.y + 10.0, 4.0, 4.0));
    assert!(!matches!(o, Outcome::Action(_)));
    assert_eq!(t.f.take_control_press(), None);
    // The empty slot of the row that lacks the overflow button takes no press either.
    let hole = t.slot(FULL, Slot::More);
    let row = t.f.rect_of_row(t.row(BUTTON_ONLY));
    let o = t.click(Rect::new(hole.x, row.cy() - 2.0, 4.0, 4.0));
    assert!(!matches!(o, Outcome::Action(_)));
    assert!(!t.f.popup_open());
}

// ---- the keyboard -------------------------------------------------------------------------------

#[test]
fn tab_steps_through_each_rows_controls_then_on_to_the_next_row() {
    let mut t = T::new();
    t.f.focus_row(FULL);
    assert_eq!(t.f.focus_slot(), Some((FULL, Slot::Button)));
    // The first Tab only shows where the focus is.
    t.tab(false);
    assert_eq!(t.f.focus_slot(), Some((FULL, Slot::Button)));
    let mut seen = vec![];
    for _ in 0..6 {
        t.tab(false);
        seen.push(t.f.focus_slot());
    }
    assert_eq!(
        seen,
        [
            Some((FULL, Slot::More)),
            Some((NO_PILL, Slot::Button)),
            Some((NO_PILL, Slot::More)),
            Some((BUTTON_ONLY, Slot::Button)),
            Some((MORE_ONLY, Slot::More)),
            // The row with no control to stop on is skipped; the plain action row has its button.
            None,
        ]
    );
    assert_eq!(t.f.focus_id(), Some(PLAIN));
    // Shift+Tab goes back through them, entering a row at its last control.
    t.tab(true);
    assert_eq!(t.f.focus_slot(), Some((MORE_ONLY, Slot::More)));
    t.tab(true);
    assert_eq!(t.f.focus_slot(), Some((BUTTON_ONLY, Slot::Button)));
    t.tab(true);
    assert_eq!(t.f.focus_slot(), Some((NO_PILL, Slot::More)));
    t.tab(true);
    assert_eq!(t.f.focus_slot(), Some((NO_PILL, Slot::Button)));
    t.tab(true);
    assert_eq!(t.f.focus_slot(), Some((FULL, Slot::More)));
    t.tab(true);
    assert_eq!(t.f.focus_slot(), Some((FULL, Slot::Button)));
}

#[test]
fn a_pressable_pill_is_the_first_stop_of_its_row() {
    let mut f = page_with(560.0);
    f.show_with_controls(FULL, full().pill_pressable(true));
    let mut t = T::with(f);
    t.f.focus_row(FULL);
    t.tab(false);
    assert_eq!(t.f.focus_slot(), Some((FULL, Slot::Pill)));
    t.tab(false);
    assert_eq!(t.f.focus_slot(), Some((FULL, Slot::Button)));
    t.tab(false);
    assert_eq!(t.f.focus_slot(), Some((FULL, Slot::More)));
    t.key(KeyName::Enter);
    assert!(t.f.popup_open());
}

#[test]
fn enter_and_space_press_the_button_and_open_the_overflow_menu() {
    let mut t = T::new();
    t.f.focus_row(FULL);
    t.tab(false);
    for key in [KeyName::Enter, KeyName::Space] {
        assert_eq!(t.key(key), Outcome::Action(FULL));
        assert_eq!(t.f.take_control_press().unwrap().slot, Slot::Button);
    }
    t.tab(false);
    assert_eq!(t.key(KeyName::Space), Outcome::Redraw);
    assert!(t.f.popup_open());
    // The menu takes the keys: Down and Enter choose the second item.
    t.draw(&LIGHT, 1.0);
    t.key(KeyName::Down);
    assert_eq!(t.key(KeyName::Enter), Outcome::Action(FULL));
    assert_eq!(
        t.f.take_control_press(),
        Some(ControlPress {
            id: FULL,
            slot: Slot::More,
            item: Some(1)
        })
    );
    // Escape closes an open menu and chooses nothing.
    t.key(KeyName::Enter);
    assert!(t.f.popup_open());
    assert_eq!(t.key(KeyName::Escape), Outcome::Redraw);
    assert!(!t.f.popup_open());
    assert_eq!(t.f.take_control_press(), None);
    // Enter on a row with controls but none to stop on does nothing.
    t.f.focus_row(NOTHING);
    assert_eq!(t.key(KeyName::Enter), Outcome::None);
}

#[test]
fn the_page_is_left_by_tab_past_the_last_control_and_not_before() {
    let mut f = Form::new(
        "",
        vec![Row::header("A"), Row::action(1, "alex@example.com", "")],
    )
    .inline(500.0);
    f.show_with_controls(1, RowControls::new().button("Edit").more(&["Remove"]));
    let mut t = T::with(f);
    t.f.focus_row(1);
    t.tab(false);
    assert_eq!(t.tab(false), Outcome::Redraw);
    assert_eq!(t.f.focus_slot(), Some((1, Slot::More)));
    assert_eq!(t.tab(false), Outcome::Unused, "past the last control");
    assert_eq!(t.tab(true), Outcome::Redraw);
    assert_eq!(t.f.focus_slot(), Some((1, Slot::Button)));
    assert_eq!(t.tab(true), Outcome::Unused, "before the first");
}

#[test]
fn the_overflow_menu_can_be_opened_for_a_row_by_the_application() {
    let mut t = T::new();
    assert!(t.f.open_more(FULL));
    assert!(t.f.popup_open());
    assert_eq!(t.f.focus_slot(), Some((FULL, Slot::More)));
    t.key(KeyName::Escape);
    assert!(!t.f.open_more(BUTTON_ONLY), "no overflow button");
    assert!(!t.f.open_more(PLAIN));
    assert!(!t.f.open_more(99));
    assert!(!page_with(560.0).open_more(FULL), "not laid out");
}

// ---- the marks ----------------------------------------------------------------------------------

#[test]
fn a_mark_is_kept_through_new_rows_replaced_by_another_and_refused_on_other_rows() {
    let mut t = T::new();
    let rows = t.f.rows().to_vec();
    t.f.set_rows(rows);
    t.draw(&LIGHT, 1.0);
    assert!(t.slot(FULL, Slot::More).w > 0.0);
    assert!(t.f.show_with_controls(FULL, RowControls::new().button("Open")));
    t.draw(&LIGHT, 1.0);
    assert_eq!(t.slot(FULL, Slot::More), Rect::default());
    assert!(t.slot(FULL, Slot::Button).w > 0.0);
    assert!(!t.f.show_with_controls(99, full()));
    // A toggle is not an action row.
    let mut f = Form::new("", vec![Row::toggle(1, "t", false)]).inline(300.0);
    assert!(!f.show_with_controls(1, full()));
}

#[test]
fn the_builder_keeps_what_it_is_given_and_drops_what_is_empty() {
    let c = RowControls::new();
    assert_eq!(
        (c.pill_text(), c.button_text(), c.more_items().len()),
        (None, None, 0)
    );
    assert!(!c.is_pill_pressable());
    let c = full().pill_pressable(true);
    assert_eq!(c.pill_text(), Some("Primary"));
    assert_eq!(c.button_text(), Some("Edit"));
    assert_eq!(c.more_items(), ["Make primary", "Remove"]);
    assert!(c.is_pill_pressable());
    let c = c.pill("").button("").more(&[]);
    assert_eq!(
        (c.pill_text(), c.button_text(), c.more_items().len()),
        (None, None, 0)
    );
    assert_eq!(RowControls::default(), RowControls::new());
}

// ---- the pixels ---------------------------------------------------------------------------------

#[test]
fn the_pill_is_an_outline_in_the_line_colour_and_the_overflow_button_has_its_dots() {
    for pal in [&LIGHT, &DARK] {
        let mut t = T::new();
        t.draw(pal, 1.0);
        let pill = t.slot(FULL, Slot::Pill);
        let fill = if pal.dark { pal.bar } else { pal.field };
        // The middle of the pill's top edge is the line, its inside the card.
        let edge = (-1..=2)
            .map(|d| px(&t.bmp, pill.cx(), pill.y + d as f32, 1.0))
            .any(|c| c == pal.line);
        assert!(edge, "dark {}", pal.dark);
        assert_eq!(px(&t.bmp, pill.x + 4.0, pill.cy(), 1.0), fill);
        // The three dots of the overflow button: ink in its middle, none at its corner.
        let m = t.slot(FULL, Slot::More);
        let ink = (m.x as usize..m.right() as usize)
            .filter(|&x| px(&t.bmp, x as f32, m.cy(), 1.0) != fill)
            .count();
        assert!(ink >= 3, "{ink}");
        // The Edit button has an edge: not the card's colour at its top edge.
        let b = t.slot(FULL, Slot::Button);
        assert_ne!(px(&t.bmp, b.cx(), b.y + 1.0, 1.0), fill);
    }
}

#[test]
fn the_keyboards_ring_is_drawn_round_the_control_it_is_on_and_only_with_the_keyboard() {
    for pal in [&LIGHT, &DARK] {
        let mut t = T::new();
        t.f.focus_row(FULL);
        t.draw(pal, 1.0);
        let b = t.slot(FULL, Slot::Button);
        let before = px(&t.bmp, b.x - 2.0, b.cy(), 1.0);
        assert_ne!(before, pal.accent, "no ring until a key");
        t.tab(false);
        t.draw(pal, 1.0);
        let ring = (1..=3)
            .map(|d| px(&t.bmp, b.x - d as f32, b.cy(), 1.0))
            .any(|c| c == pal.accent);
        assert!(ring, "dark {}", pal.dark);
        // On the overflow button after another Tab, no longer on the first.
        t.tab(false);
        t.draw(pal, 1.0);
        let m = t.slot(FULL, Slot::More);
        let on_more = (1..=3)
            .map(|d| px(&t.bmp, m.x - d as f32, m.y + 3.0, 1.0))
            .any(|c| c == pal.accent);
        let on_button = (1..=3)
            .map(|d| px(&t.bmp, b.x - d as f32, b.cy(), 1.0))
            .any(|c| c == pal.accent);
        assert!(on_more && !on_button);
    }
}

#[test]
fn a_hovered_button_is_drawn_differently_and_a_row_without_controls_draws_none() {
    let mut t = T::new();
    let b = t.slot(FULL, Slot::Button);
    t.draw(&LIGHT, 1.0);
    let rest = px(&t.bmp, b.x + 4.0, b.y + 4.0, 1.0);
    assert!(t.f.pointer_move(b.cx(), b.cy()));
    t.draw(&LIGHT, 1.0);
    assert_ne!(px(&t.bmp, b.x + 4.0, b.y + 4.0, 1.0), rest);
    // The row with no controls has nothing at its right.
    let row = t.f.rect_of_row(t.row(NOTHING));
    let card = if LIGHT.dark { LIGHT.bar } else { LIGHT.field };
    for x in (row.right() - 120.0) as usize..(row.right() - 16.0) as usize {
        assert_eq!(px(&t.bmp, x as f32, row.cy(), 1.0), card, "{x}");
    }
}

#[test]
fn the_dialog_draws_the_same_row_and_a_style_does_not_move_the_slots() {
    // In the dialog the row is 40 px (with help) and the controls are still at its right.
    let mut f = Form::new(
        "T",
        vec![Row::header("A"), Row::action(1, "alex@example.com", "")],
    );
    f.describe_action(1, "help");
    f.show_with_controls(1, full());
    let mut t = T::with(f);
    let row = t.f.rect_of_row(1);
    assert_eq!(row.h, 40.0);
    assert_eq!(t.slot(1, Slot::More).right(), row.right() - 14.0);
    assert!(t.click(t.slot(1, Slot::Button)) == Outcome::Action(1));
    // Taller rows (the style's pad) keep the controls centred.
    let mut s = Style::CLASSIC;
    s.row_pad_y_help = Some(10.0);
    let mut f = page_with(560.0);
    f.set_style(s);
    let t = T::with(f);
    let row = t.f.rect_of_row(t.row(FULL));
    assert_eq!(row.h, 54.0);
    assert_eq!(t.slot(FULL, Slot::More).cy(), row.cy());
}

#[test]
fn the_keyboards_control_does_not_follow_the_focus_to_another_row() {
    let mut f = page_with(560.0);
    f.show_with_controls(NO_PILL, full().pill_pressable(true));
    let mut t = T::with(f);
    // The overflow button of the first row clicked, then the focus put on another row.
    let m = t.slot(FULL, Slot::More);
    t.click(m);
    t.key(KeyName::Escape);
    assert_eq!(t.f.focus_slot(), Some((FULL, Slot::More)));
    assert!(t.f.focus_row(NO_PILL));
    assert_eq!(
        t.f.focus_slot(),
        Some((NO_PILL, Slot::Pill)),
        "its first stop"
    );
    // New rows drop it too.
    let rows = t.f.rows().to_vec();
    t.f.set_rows(rows);
    assert_eq!(t.f.focus_slot(), Some((NO_PILL, Slot::Pill)));
}

#[test]
fn empty_controls_take_the_mark_away_and_the_row_is_a_plain_action_row_again() {
    let mut t = T::new();
    assert!(t.f.show_with_controls(FULL, RowControls::new()));
    t.draw(&LIGHT, 1.0);
    assert_eq!(t.slot(FULL, Slot::More), Rect::default());
    let b = t.f.control_rect(t.row(FULL));
    assert_eq!(b.w, 80.0_f32.max(b.w), "its own button");
    assert_eq!(t.click(b), Outcome::Action(FULL));
    assert_eq!(t.f.take_control_press(), None);
}

#[test]
fn a_click_in_the_empty_slot_does_not_take_the_focus() {
    let mut t = T::new();
    t.f.focus_row(FULL);
    let hole = t.slot(FULL, Slot::More);
    let row = t.f.rect_of_row(t.row(BUTTON_ONLY));
    t.click(Rect::new(hole.x + 8.0, row.cy() - 2.0, 4.0, 4.0));
    assert_eq!(t.f.focus_id(), Some(FULL));
}

#[test]
fn a_pending_press_does_not_survive_new_rows() {
    let mut t = T::new();
    let b = t.slot(FULL, Slot::Button);
    t.click(b);
    let rows = t.f.rows().to_vec();
    t.f.set_rows(rows);
    assert_eq!(t.f.take_control_press(), None);
}

#[test]
fn replacing_the_rows_keeps_the_control_the_keyboard_was_on_in_the_row_that_stays() {
    let mut t = T::new();
    t.f.focus_row(FULL);
    t.tab(false);
    t.tab(false);
    assert_eq!(t.f.focus_slot(), Some((FULL, Slot::More)));
    // An action ("Make primary") makes the application hand the rows back: the focus stays on
    // the overflow button, and does not jump to the row's first control.
    let rows = t.f.rows().to_vec();
    t.f.set_rows(rows);
    assert_eq!(t.f.focus_slot(), Some((FULL, Slot::More)));
    // The row has moved down one place: the control goes with it, by id.
    let mut rows = t.f.rows().to_vec();
    rows.insert(1, Row::action(99, "new@example.com", ""));
    t.f.set_rows(rows);
    assert_eq!(t.f.focus_slot(), Some((FULL, Slot::More)));
    // Gone rows leave no control behind.
    let rows: Vec<Row> =
        t.f.rows()
            .iter()
            .filter(|r| r.id() != Some(FULL))
            .cloned()
            .collect();
    t.f.set_rows(rows);
    assert_eq!(t.f.focus_slot(), None);
}

#[test]
fn the_keyboard_does_not_open_the_overflow_menu_of_a_form_not_yet_laid_out() {
    let mut f = page_with(560.0);
    let i = f.rows().iter().position(|r| r.id() == Some(FULL)).unwrap();
    assert_eq!(f.activate_slot(i, Slot::More, true), Outcome::None);
    assert!(!f.popup_open(), "no menu hung at the corner of the window");
}

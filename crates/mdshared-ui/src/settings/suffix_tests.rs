//! The Show/Hide word and the button on a text row ([`super::suffix`]): where they are, that
//! the box keeps its size, the pointer, the keyboard's stops, what is reported, what a shown
//! secret still refuses, and the pixels. Positions are tested as relations between rectangles,
//! never as the width of a font's text.

use super::{FieldSuffix, Form, Outcome, Row, Slot, TEXT_W, TRAILING_GAP, Value};
use crate::cursor::Cursor;
use crate::gfx::{Gfx, Painter, Rect};
use crate::keys::{KeyName, Mods};
use crate::textfield::ContextAction::{Copy, Cut, Paste, SelectAll};
use crate::theme::{DARK, LIGHT, Palette};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;
use std::time::Instant;

const WINDOW: Rect = Rect::new(0.0, 0.0, 800.0, 520.0);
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

const KEY: u32 = 1;
const MODEL: u32 = 2;
const TOGGLE: u32 = 3;
const ACTION: u32 = 4;
const NOTE: u32 = 5;
const TWIN: u32 = 6;
const TOKEN: u32 = 7;
const SECRET: &str = "sk-ключ-1234";

fn suffix() -> FieldSuffix {
    FieldSuffix::new()
        .show_secret("Show", "Hide")
        .button("Test connection")
}

fn rows() -> Vec<Row> {
    vec![
        Row::header("AI"),
        Row::text(KEY, "API key", SECRET).secret(),
        Row::text(MODEL, "Model", "gpt"),
        Row::Toggle {
            id: TOGGLE,
            label: "Stream".into(),
            help: String::new(),
            value: true,
        },
        Row::action(ACTION, "Reset", "Reset"),
        Row::text(NOTE, "A note", "not editable"),
        // The same row as KEY, with no mark: the twin to compare with.
        Row::text(TWIN, "API key", SECRET).secret(),
        Row::text(TOKEN, "Token", "abc"),
    ]
}

fn marked() -> Form {
    let mut f = Form::new("S", rows());
    assert!(f.show_with_suffix(KEY, suffix()));
    f
}

struct T {
    f: Form,
    gfx: Gfx,
}

impl T {
    fn new() -> T {
        T::with(marked())
    }
    fn with(f: Form) -> T {
        let mut t = T { f, gfx: Gfx::new() };
        t.draw(&LIGHT, 1.0);
        t
    }
    fn draw(&mut self, pal: &Palette, scale: f32) -> Vec<u8> {
        let mut bmp = Bitmap::new((WINDOW.w * scale) as u32, (WINDOW.h * scale) as u32);
        let mut p = Painter::new(&mut bmp, &mut self.gfx, scale);
        p.fill(WINDOW, pal.page);
        self.f.draw(&mut p, pal, WINDOW, false);
        bmp.pixels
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
    fn typed(&mut self, c: char) -> Outcome {
        let s = c.to_string();
        self.f.key(&KeyName::Char(c), NONE, Some(&s))
    }
    fn tab(&mut self, shift: bool) -> Outcome {
        self.f
            .key(&KeyName::Tab, if shift { SHIFT } else { NONE }, None)
    }
    /// Focuses row `id`, in its box, with the keyboard's ring showing.
    fn focus(&mut self, id: u32) {
        assert!(self.f.focus_row(id));
        self.f.focus_visible = true;
        assert_eq!(self.f.focus_id(), Some(id));
    }
}

// ---- the mark -----------------------------------------------------------------------------------

#[test]
fn the_mark_is_kept_for_a_text_row_only_and_an_empty_suffix_takes_it_away() {
    let mut f = Form::new("S", rows());
    assert!(f.show_with_suffix(KEY, suffix()));
    assert!(f.show_with_suffix(MODEL, FieldSuffix::new().button("Go")));
    assert!(!f.show_with_suffix(TOGGLE, suffix()));
    assert!(!f.show_with_suffix(ACTION, suffix()));
    assert!(!f.show_with_suffix(999, suffix()));
    // Kept through set_rows, whatever the new rows' values.
    let mut next = rows();
    next[1] = Row::text(KEY, "API key", "other").secret();
    f.set_rows(next);
    let mut t = T::with(f);
    assert!(t.slot(KEY, Slot::Button).w > 0.0);
    assert!(t.slot(KEY, Slot::ShowSecret).w > 0.0);
    // A second call replaces the first; the default takes it away.
    assert!(t.f.show_with_suffix(KEY, FieldSuffix::new().button("Only")));
    t.draw(&LIGHT, 1.0);
    assert!(t.slot(KEY, Slot::Button).w > 0.0);
    assert_eq!(t.slot(KEY, Slot::ShowSecret).w, 0.0);
    assert!(t.f.show_with_suffix(KEY, FieldSuffix::default()));
    t.draw(&LIGHT, 1.0);
    for slot in [Slot::Button, Slot::ShowSecret, Slot::Field] {
        assert_eq!(t.slot(KEY, slot).w, 0.0, "{slot:?}");
    }
}

#[test]
fn the_words_are_given_back_and_an_empty_word_is_no_part() {
    let s = suffix();
    assert_eq!(s.button_text(), Some("Test connection"));
    assert_eq!(s.show_secret_words(), Some(("Show", "Hide")));
    let s = FieldSuffix::new().button("").show_secret("Show", "");
    assert_eq!(s.button_text(), None);
    assert_eq!(s.show_secret_words(), None);
    assert_eq!(s, FieldSuffix::default());
    assert_eq!(
        FieldSuffix::new()
            .show_secret("", "Hide")
            .show_secret_words(),
        None
    );
}

// ---- where the parts are ------------------------------------------------------------------------

#[test]
fn the_box_keeps_its_size_and_the_button_sits_after_it_where_the_unmarked_box_ended() {
    let t = T::new();
    let (k, twin) = (t.row(KEY), t.row(TWIN));
    let boxr = t.f.control_rect(k);
    let twin_box = t.f.control_rect(twin);
    let button = t.slot(KEY, Slot::Button);
    assert_eq!(boxr.w, TEXT_W);
    assert_eq!(twin_box.w, TEXT_W);
    assert_eq!(boxr.right() + TRAILING_GAP, button.x);
    assert_eq!(button.right(), twin_box.right());
    assert_eq!(button.y, boxr.y);
    assert_eq!(button.h, boxr.h);
    assert_eq!(t.slot(KEY, Slot::Field), boxr);
    // The twin row has nothing.
    for slot in [Slot::Button, Slot::ShowSecret, Slot::Field] {
        assert_eq!(t.slot(TWIN, slot).w, 0.0);
    }
}

#[test]
fn the_show_word_lies_inside_the_box_and_the_text_stops_before_it() {
    let t = T::new();
    let k = t.row(KEY);
    let boxr = t.f.control_rect(k);
    let show = t.slot(KEY, Slot::ShowSecret);
    assert!(show.w > 0.0 && show.h > 0.0);
    assert!(show.x > boxr.x && show.right() < boxr.right());
    assert!(show.y > boxr.y && show.bottom() < boxr.bottom());
    assert_eq!(boxr.right() - show.right(), boxr.bottom() - show.bottom());
    assert!(t.f.text_area(k).right() <= show.x);
    // The row with no Show word keeps the whole width.
    assert_eq!(t.f.text_area(t.row(TWIN)).w, TEXT_W - 20.0);
    assert!(t.f.text_area(k).w < TEXT_W - 20.0);
}

#[test]
fn the_boxes_width_does_not_change_when_the_word_does() {
    let mut t = T::new();
    let before = (t.slot(KEY, Slot::ShowSecret), t.f.text_area(t.row(KEY)));
    assert!(t.f.set_secret_shown(KEY, true));
    t.draw(&LIGHT, 1.0);
    assert_eq!(
        before,
        (t.slot(KEY, Slot::ShowSecret), t.f.text_area(t.row(KEY)))
    );
}

#[test]
fn a_show_only_mark_leaves_the_box_where_it_was_and_has_two_stops() {
    let mut f = Form::new("S", rows());
    f.show_with_suffix(KEY, FieldSuffix::new().show_secret("Show", "Hide"));
    let t = T::with(f);
    let twin = t.f.control_rect(t.row(TWIN));
    let own = t.f.control_rect(t.row(KEY));
    assert_eq!((own.x, own.w, own.h), (twin.x, twin.w, twin.h));
    assert_eq!(t.slot(KEY, Slot::Button).w, 0.0);
    assert!(t.slot(KEY, Slot::ShowSecret).w > 0.0);
    assert_eq!(
        t.f.focusable_slots(t.row(KEY)),
        [Slot::Field, Slot::ShowSecret]
    );
}

#[test]
fn the_parts_are_centred_on_the_box_of_a_row_with_a_help_line() {
    let mut r = rows();
    r[1] = Row::text(KEY, "API key", SECRET)
        .secret()
        .help("Stored on this PC");
    let mut f = Form::new("S", r);
    f.show_with_suffix(KEY, suffix());
    let t = T::with(f);
    let boxr = t.f.control_rect(t.row(KEY));
    let row = t.f.rect_of_row(t.row(KEY));
    assert_eq!(t.slot(KEY, Slot::Button).cy(), boxr.cy());
    assert_eq!(t.slot(KEY, Slot::ShowSecret).cy(), boxr.cy());
    assert!(t.slot(KEY, Slot::Button).bottom() <= row.bottom());
    assert!(t.slot(KEY, Slot::Button).y >= row.y);
}

#[test]
fn rects_are_empty_before_a_layout_and_after_the_rows_changed() {
    let f = marked();
    for slot in [Slot::Button, Slot::ShowSecret, Slot::Field] {
        assert_eq!(f.slot_rect(1, slot).w, 0.0);
    }
    let mut t = T::new();
    t.f.set_rows(rows());
    assert_eq!(t.slot(KEY, Slot::Button).w, 0.0);
    // The keyboard still knows the stops, as for the controls of an action row.
    assert_eq!(t.f.focusable_slots(1).len(), 3);
}

#[test]
fn an_overlong_word_gives_finite_rectangles_and_does_not_panic() {
    let long = "w".repeat(300);
    let mut f = Form::new("S", rows());
    f.show_with_suffix(
        KEY,
        FieldSuffix::new()
            .button(long.clone())
            .show_secret(long.clone(), long),
    );
    let mut t = T::with(f);
    for slot in [Slot::Button, Slot::ShowSecret, Slot::Field] {
        let r = t.slot(KEY, slot);
        assert!(r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite());
    }
    let r = t.slot(KEY, Slot::Button);
    assert_eq!(t.f.control_rect(t.row(KEY)).w, TEXT_W);
    t.click(r);
    t.draw(&DARK, 1.5);
    // A slot that is not a suffix part, and a row that is not a row.
    assert_eq!(t.f.slot_rect(t.row(KEY), Slot::More).w, 0.0);
    assert_eq!(t.f.slot_rect(999, Slot::Button).w, 0.0);
    assert_eq!(t.f.slot_rect(0, Slot::Field).w, 0.0);
}

// ---- what is not marked is not changed ----------------------------------------------------------

#[test]
fn a_form_with_no_mark_or_a_mark_that_does_not_count_draws_as_the_plain_form() {
    for (pal, scale) in [(LIGHT, 1.0), (DARK, 1.0), (LIGHT, 1.5), (DARK, 1.5)] {
        let plain = T::with(Form::new("S", rows())).draw(&pal, scale);
        // A mark on an action row and a toggle row and a missing id.
        let mut f = Form::new("S", rows());
        assert!(!f.show_with_suffix(ACTION, suffix()));
        assert!(!f.show_with_suffix(TOGGLE, suffix()));
        assert!(!f.show_with_suffix(404, suffix()));
        assert_eq!(T::with(f).draw(&pal, scale), plain);
        // A mark that was taken away.
        let mut f = marked();
        f.show_with_suffix(KEY, FieldSuffix::default());
        assert_eq!(T::with(f).draw(&pal, scale), plain);
        // A show word on a row that is not secret has nothing to draw.
        let mut f = Form::new("S", rows());
        f.show_with_suffix(MODEL, FieldSuffix::new().show_secret("Show", "Hide"));
        assert_eq!(T::with(f).draw(&pal, scale), plain);
    }
}

#[test]
fn a_marked_form_draws_something_else_in_every_theme() {
    for pal in [LIGHT, DARK, HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK] {
        let plain = T::with(Form::new("S", rows())).draw(&pal, 1.0);
        assert_ne!(T::new().draw(&pal, 1.0), plain);
    }
}

#[test]
fn only_the_marked_row_changes_in_the_drawing() {
    for (pal, scale) in [(LIGHT, 1.0), (DARK, 1.5), (HIGH_CONTRAST_DARK, 1.0)] {
        let mut t = T::new();
        let marked_px = t.draw(&pal, scale);
        let mut u = T::with(Form::new("S", rows()));
        let plain_px = u.draw(&pal, scale);
        let w = (WINDOW.w * scale) as usize;
        for id in [MODEL, TWIN, TOKEN, NOTE] {
            let r = t.f.rect_of_row(t.row(id));
            let (a, b) = ((r.y * scale) as usize, (r.bottom() * scale).ceil() as usize);
            assert_eq!(
                marked_px[a * w * 4..b * w * 4],
                plain_px[a * w * 4..b * w * 4],
                "row {id}"
            );
        }
        let b = t.slot(KEY, Slot::Button);
        let at = ((b.cy() * scale) as usize * w + (b.x * scale) as usize + 2) * 4;
        assert_ne!(marked_px[at..at + 4], plain_px[at..at + 4]);
    }
}

#[test]
fn plain_value_colour_and_combo_rows_have_no_parts() {
    let mut f = Form::new("S", rows());
    f.show_with_suffix(KEY, suffix());
    f.show_with_suffix(NOTE, suffix());
    f.show_with_suffix(TOKEN, FieldSuffix::new().button("Go"));
    f.show_with_suffix(MODEL, FieldSuffix::new().button("Go"));
    f.show_as_note(NOTE);
    f.show_as_value(TOKEN);
    f.show_as_colour(MODEL);
    let t = T::with(f);
    for id in [NOTE, TOKEN, MODEL] {
        for slot in [Slot::Button, Slot::ShowSecret, Slot::Field] {
            assert_eq!(t.slot(id, slot).w, 0.0, "row {id} {slot:?}");
        }
        assert!(t.f.focusable_slots(t.row(id)).is_empty());
    }
    // The colour row is the size it is with no mark.
    let mut g = Form::new("S", rows());
    g.show_as_colour(MODEL);
    let u = T::with(g);
    assert_eq!(
        t.f.control_rect(t.row(MODEL)),
        u.f.control_rect(u.row(MODEL))
    );
    // A combo row has no suffix either.
    let mut f = Form::new("S", rows());
    f.show_as_combo(MODEL, [("a", "A"), ("b", "B")]);
    f.show_with_suffix(MODEL, FieldSuffix::new().button("Go"));
    let t = T::with(f);
    assert_eq!(t.slot(MODEL, Slot::Button).w, 0.0);
}

#[test]
fn a_show_word_on_a_row_that_is_not_secret_has_no_rect_and_no_stop_until_it_is_secret() {
    let mut f = Form::new("S", rows());
    f.show_with_suffix(MODEL, FieldSuffix::new().show_secret("Show", "Hide"));
    let mut t = T::with(f);
    assert_eq!(t.slot(MODEL, Slot::ShowSecret).w, 0.0);
    assert!(t.f.focusable_slots(t.row(MODEL)).is_empty());
    assert!(!t.f.set_secret_shown(MODEL, true));
    let mut r = rows();
    r[2] = Row::text(MODEL, "Model", "gpt").secret();
    t.f.set_rows(r);
    t.draw(&LIGHT, 1.0);
    assert!(t.slot(MODEL, Slot::ShowSecret).w > 0.0);
    assert_eq!(
        t.f.focusable_slots(t.row(MODEL)),
        [Slot::Field, Slot::ShowSecret]
    );
}

// ---- the pointer --------------------------------------------------------------------------------

#[test]
fn a_press_and_release_on_the_button_is_an_action_and_is_told_once() {
    let mut t = T::new();
    let b = t.slot(KEY, Slot::Button);
    assert_eq!(t.click(b), Outcome::Action(KEY));
    let press = t.f.take_control_press().unwrap();
    assert_eq!(
        (press.id, press.slot, press.item),
        (KEY, Slot::Button, None)
    );
    assert_eq!(t.f.take_control_press(), None);
    assert_eq!(t.f.focus_slot(), Some((KEY, Slot::Button)));
}

#[test]
fn a_press_that_is_cancelled_or_released_elsewhere_is_no_action() {
    let mut t = T::new();
    let b = t.slot(KEY, Slot::Button);
    t.f.press(b.cx(), b.cy(), NONE, 1);
    assert_eq!(t.f.cancel(), Outcome::Redraw);
    assert_eq!(t.f.release(b.cx(), b.cy()), Outcome::None);
    assert_eq!(t.f.take_control_press(), None);
    t.f.press(b.cx(), b.cy(), NONE, 1);
    let away = t.slot(KEY, Slot::Field);
    assert_eq!(t.f.release(away.x + 5.0, away.cy()), Outcome::None);
    assert_eq!(t.f.take_control_press(), None);
}

#[test]
fn a_press_on_the_show_word_shows_the_text_and_changes_nothing_else() {
    let mut t = T::new();
    let boxr = t.f.control_rect(t.row(KEY));
    t.f.press(boxr.x + 4.0, boxr.cy(), NONE, 1);
    t.f.release(boxr.x + 4.0, boxr.cy());
    let k = t.row(KEY);
    let (caret, text) = (t.f.fields[k].caret(), t.f.fields[k].text().to_owned());
    assert!(!t.f.is_secret_shown(KEY));
    let s = t.slot(KEY, Slot::ShowSecret);
    assert_eq!(t.click(s), Outcome::Redraw);
    assert!(t.f.is_secret_shown(KEY));
    assert_eq!(t.f.value(KEY), Some(Value::Text(SECRET.into())));
    assert_eq!(
        (t.f.fields[k].caret(), t.f.fields[k].text()),
        (caret, text.as_str())
    );
    assert_eq!(t.f.take_control_press(), None);
    // The keyboard stays in the box, so typing goes on after the click.
    assert_eq!(t.f.focus_slot(), Some((KEY, Slot::Field)));
    assert_eq!(t.f.focused_text_id(), Some(KEY));
    assert_eq!(t.click(s), Outcome::Redraw);
    assert!(!t.f.is_secret_shown(KEY));
    t.draw(&DARK, 1.5);
}

#[test]
fn showing_draws_the_text_and_hiding_again_draws_the_dots_as_before() {
    let mut t = T::new();
    let hidden = t.draw(&LIGHT, 1.0);
    t.f.set_secret_shown(KEY, true);
    let shown = t.draw(&LIGHT, 1.0);
    assert_ne!(hidden, shown);
    t.f.set_secret_shown(KEY, false);
    assert_eq!(t.draw(&LIGHT, 1.0), hidden);
}

#[test]
fn the_shaped_route_over_a_part_starts_no_text_drag_no_i_beam_and_no_edit_menu() {
    let mut t = T::new();
    let now = Instant::now();
    for slot in [Slot::ShowSecret, Slot::Button] {
        let r = t.slot(KEY, slot);
        let at = (r.cx(), r.cy());
        assert_ne!(t.f.pointer_cursor_at(at.0, at.1), Some(Cursor::Text));
        assert!(t.f.context_menu(Some(at)).is_none());
        assert!(t.f.edit_menu(Some(at)).is_none());
        let o = t.f.pointer_press(at, NONE, 1, now, &mut t.gfx, 1.0);
        assert_eq!(o, Outcome::Redraw);
        assert!(!t.f.text_pointer.held);
        t.f.pointer_release(at, now, &mut t.gfx);
        t.f.take_control_press();
    }
    // The box itself still is text.
    let area = t.f.text_area(t.row(KEY));
    let at = (area.x + 3.0, area.cy());
    assert_eq!(t.f.pointer_cursor_at(at.0, at.1), Some(Cursor::Text));
    assert!(t.f.context_menu(Some(at)).is_some());
}

#[test]
fn a_selection_drag_does_not_light_the_button_it_passes_over() {
    let mut t = T::new();
    let now = Instant::now();
    let area = t.f.text_area(t.row(KEY));
    t.f.pointer_press((area.x + 3.0, area.cy()), NONE, 1, now, &mut t.gfx, 1.0);
    let b = t.slot(KEY, Slot::Button);
    t.f.pointer_motion((b.cx(), b.cy()), NONE, now, &mut t.gfx);
    t.f.hover = Some(super::Target::Control(t.row(KEY), Slot::Button));
    let dragging = t.draw(&LIGHT, 1.0);
    t.f.pointer_release((b.cx(), b.cy()), now, &mut t.gfx);
    assert_eq!(t.f.take_control_press(), None);
    // The same hover with no drag does light it.
    t.f.hover = Some(super::Target::Control(t.row(KEY), Slot::Button));
    assert_ne!(t.draw(&LIGHT, 1.0), dragging);
}

// ---- the keyboard -------------------------------------------------------------------------------

#[test]
fn tab_goes_field_show_word_button_then_the_next_row_and_shift_tab_goes_back() {
    let mut t = T::new();
    t.focus(KEY);
    assert_eq!(t.f.focus_slot(), Some((KEY, Slot::Field)));
    t.tab(false);
    assert_eq!(t.f.focus_slot(), Some((KEY, Slot::ShowSecret)));
    t.tab(false);
    assert_eq!(t.f.focus_slot(), Some((KEY, Slot::Button)));
    t.tab(false);
    assert_eq!(t.f.focus_id(), Some(MODEL));
    t.tab(true);
    assert_eq!(t.f.focus_slot(), Some((KEY, Slot::Button)));
    t.tab(true);
    assert_eq!(t.f.focus_slot(), Some((KEY, Slot::ShowSecret)));
    t.tab(true);
    assert_eq!(t.f.focus_slot(), Some((KEY, Slot::Field)));
    t.tab(true);
    assert_ne!(t.f.focus_id(), Some(KEY));
}

#[test]
fn the_first_tab_only_shows_the_ring_and_stays_in_the_field() {
    let mut t = T::new();
    assert!(t.f.focus_row(KEY));
    assert_eq!(t.tab(false), Outcome::Redraw);
    assert_eq!(t.f.focus_slot(), Some((KEY, Slot::Field)));
}

#[test]
fn enter_and_space_on_the_button_act_and_on_the_show_word_toggle() {
    let mut t = T::new();
    t.focus(KEY);
    t.tab(false);
    assert_eq!(t.key(KeyName::Space), Outcome::Redraw);
    assert!(t.f.is_secret_shown(KEY));
    assert_eq!(t.key(KeyName::Enter), Outcome::Redraw);
    assert!(!t.f.is_secret_shown(KEY));
    t.tab(false);
    assert_eq!(t.key(KeyName::Enter), Outcome::Action(KEY));
    let press = t.f.take_control_press().unwrap();
    assert_eq!((press.id, press.slot), (KEY, Slot::Button));
    assert_eq!(t.key(KeyName::Space), Outcome::Action(KEY));
    assert_eq!(t.f.take_control_press().unwrap().slot, Slot::Button);
}

#[test]
fn while_a_part_has_the_keyboard_the_field_has_not() {
    let mut t = T::new();
    t.focus(KEY);
    t.tab(false);
    t.tab(false);
    assert_eq!(t.f.focus_slot(), Some((KEY, Slot::Button)));
    assert_eq!(t.f.focused_text_id(), None);
    assert_eq!(t.typed('a'), Outcome::Unused);
    assert_eq!(t.key(KeyName::Backspace), Outcome::Unused);
    assert_eq!(t.f.value(KEY), Some(Value::Text(SECRET.into())));
    let pre = crate::textfield::Preedit::new("あ".into(), None).unwrap();
    assert!(!t.f.set_preedit(Some(pre)));
    assert!(t.f.fields[t.row(KEY)].preedit().is_none());
    assert!(t.f.edit_menu(None).is_none());
    assert!(t.f.context_menu(None).is_none());
    assert_eq!(t.f.apply_context_action(SelectAll), Outcome::None);
    // Up and Down leave the row.
    assert_eq!(t.key(KeyName::Down), Outcome::Redraw);
    assert_eq!(t.f.focus_id(), Some(MODEL));
    t.focus(KEY);
    t.tab(false);
    t.tab(false);
    assert_eq!(t.key(KeyName::Up), Outcome::Redraw);
    assert_ne!(t.f.focus_id(), Some(KEY));
}

#[test]
fn the_field_has_the_keyboard_when_the_row_is_focused_and_typing_reaches_it() {
    let mut t = T::new();
    t.focus(KEY);
    assert_eq!(t.f.focused_text_id(), Some(KEY));
    assert!(matches!(t.typed('x'), Outcome::Changed { id: KEY, .. }));
    assert_eq!(t.f.focused_text_id(), Some(KEY));
    t.f.focus_row(MODEL);
    assert_eq!(t.f.focused_text_id(), Some(MODEL));
    t.f.focus_row(ACTION);
    assert_eq!(t.f.focused_text_id(), None);
}

#[test]
fn a_click_in_the_text_after_a_tab_to_the_button_puts_typing_back_in_the_field() {
    let mut t = T::new();
    t.focus(KEY);
    t.tab(false);
    t.tab(false);
    let area = t.f.text_area(t.row(KEY));
    t.f.press(area.x + 3.0, area.cy(), NONE, 1);
    t.f.release(area.x + 3.0, area.cy());
    assert_eq!(t.f.focus_slot(), Some((KEY, Slot::Field)));
    assert!(matches!(t.typed('z'), Outcome::Changed { id: KEY, .. }));
    // So do focus_row, the edit menu and the shaped route.
    t.tab(false);
    t.tab(false);
    assert!(t.f.focus_row(KEY));
    assert_eq!(t.f.focus_slot(), Some((KEY, Slot::Field)));
    t.tab(false);
    assert!(t.f.context_menu(Some((area.x + 3.0, area.cy()))).is_some());
    assert_eq!(t.f.focus_slot(), Some((KEY, Slot::Field)));
    t.tab(false);
    let at = (area.x + 3.0, area.cy());
    t.f.pointer_press(at, NONE, 1, Instant::now(), &mut t.gfx, 1.0);
    assert_eq!(t.f.focus_slot(), Some((KEY, Slot::Field)));
}

#[test]
fn the_keyboards_ring_is_drawn_on_the_part_that_has_it() {
    let mut t = T::new();
    t.focus(KEY);
    let on_field = t.draw(&LIGHT, 1.0);
    t.tab(false);
    let on_show = t.draw(&LIGHT, 1.0);
    t.tab(false);
    let on_button = t.draw(&LIGHT, 1.0);
    assert_ne!(on_field, on_show);
    assert_ne!(on_show, on_button);
    assert_ne!(on_field, on_button);
}

#[test]
fn a_row_with_no_part_to_stop_on_is_walked_as_before() {
    let mut f = Form::new("S", rows());
    f.show_with_suffix(MODEL, FieldSuffix::new().show_secret("Show", "Hide"));
    let mut t = T::with(f);
    t.focus(MODEL);
    t.tab(false);
    assert_eq!(t.f.focus_id(), Some(TOGGLE));
}

// ---- disabled -----------------------------------------------------------------------------------

#[test]
fn a_disabled_row_has_deaf_parts_and_no_stops_and_a_disabled_focus_is_dropped() {
    let mut t = T::new();
    t.focus(KEY);
    t.tab(false);
    t.tab(false);
    assert_eq!(t.f.focus_slot(), Some((KEY, Slot::Button)));
    let enabled = t.draw(&LIGHT, 1.0);
    assert!(t.f.set_disabled(KEY, Some("Offline".into())));
    t.f.key(&KeyName::Home, NONE, None);
    assert_eq!(t.f.focus_id(), None);
    assert_eq!(t.f.focus_slot(), None);
    t.draw(&LIGHT, 1.0);
    assert!(t.f.focusable_slots(t.row(KEY)).is_empty());
    for slot in [Slot::Button, Slot::ShowSecret] {
        let r = t.slot(KEY, slot);
        assert_eq!(t.click(r), Outcome::None);
    }
    assert!(!t.f.is_secret_shown(KEY));
    assert_eq!(t.f.take_control_press(), None);
    assert_ne!(t.draw(&LIGHT, 1.0), enabled);
    assert!(t.f.set_disabled(KEY, None));
    t.draw(&LIGHT, 1.0);
    let b = t.slot(KEY, Slot::Button);
    assert_eq!(t.click(b), Outcome::Action(KEY));
}

// ---- the shown state ----------------------------------------------------------------------------

#[test]
fn the_shown_state_is_kept_by_id_through_set_rows_even_when_the_text_changed() {
    let mut t = T::new();
    assert!(t.f.set_secret_shown(KEY, true));
    t.f.set_rows(rows());
    assert!(t.f.is_secret_shown(KEY));
    assert_eq!(t.f.fields[t.row(KEY)].display(), SECRET);
    let mut next = rows();
    next[1] = Row::text(KEY, "API key", "new-ключ").secret();
    t.f.set_rows(next);
    assert!(t.f.is_secret_shown(KEY));
    assert_eq!(t.f.fields[t.row(KEY)].display(), "new-ключ");
    // Hidden again, it stays hidden through a rebuild.
    assert!(t.f.set_secret_shown(KEY, false));
    t.f.set_rows(rows());
    assert!(!t.f.is_secret_shown(KEY));
    assert!(t.f.fields[t.row(KEY)].display().chars().all(|c| c == '•'));
}

#[test]
fn set_secret_shown_works_without_a_show_part_and_refuses_what_is_not_a_secret_row() {
    let mut t = T::with(Form::new("S", rows()));
    assert!(t.f.set_secret_shown(TWIN, true));
    assert!(t.f.is_secret_shown(TWIN));
    assert!(!t.f.is_secret_shown(KEY));
    assert!(!t.f.set_secret_shown(MODEL, true));
    assert!(!t.f.set_secret_shown(TOGGLE, true));
    assert!(!t.f.set_secret_shown(404, true));
    assert!(!t.f.is_secret_shown(MODEL) && !t.f.is_secret_shown(404));
    // A row that stops being secret is not shown, and is again when it is secret again.
    let mut r = rows();
    r[6] = Row::text(TWIN, "API key", SECRET);
    t.f.set_rows(r);
    assert!(!t.f.is_secret_shown(TWIN));
    assert_eq!(t.f.fields[t.row(TWIN)].display(), SECRET);
}

#[test]
fn a_shown_key_still_refuses_copy_and_cut_and_has_no_undo() {
    // Paste is enabled only when the clipboard holds text; CI's macOS clipboard is empty.
    let _clipboard = crate::textfield::paste_fixture("new token");
    let mut t = T::new();
    t.f.set_undo(true);
    t.f.set_secret_shown(KEY, true);
    t.focus(KEY);
    assert_eq!(t.f.apply_context_action(SelectAll), Outcome::Redraw);
    for action in [Cut, Copy] {
        assert_eq!(t.f.apply_context_action(action), Outcome::None);
    }
    assert_eq!(t.f.value(KEY), Some(Value::Text(SECRET.into())));
    let menu = t.f.context_menu(None).unwrap();
    for item in &menu {
        if matches!(item.id, Cut | Copy) {
            assert!(!item.enabled);
        }
        if item.id == Paste || item.id == SelectAll {
            assert!(item.enabled);
        }
    }
    let edit = t.f.edit_menu(None).unwrap();
    let history = |i: &crate::menu::Item<crate::textarea::MenuAction>| {
        matches!(
            i.id,
            crate::textarea::MenuAction::Undo | crate::textarea::MenuAction::Redo
        )
    };
    assert_eq!(edit.iter().filter(|i| history(i)).count(), 2);
    for item in edit.iter().filter(|i| history(i)) {
        assert!(!item.enabled, "{}", item.label);
    }
    // Typing records no history: Ctrl+Z does not take it back.
    t.typed('a');
    t.typed('b');
    let typed = t.f.value(KEY);
    let ctrl = Mods { ctrl: true, ..NONE };
    t.f.key(&KeyName::Char('z'), ctrl, None);
    assert_eq!(t.f.value(KEY), typed);
    assert!(!t.f.fields[t.row(KEY)].can_undo());
    assert!(!t.f.fields[t.row(KEY)].can_redo());
    assert!(!format!("{:?}", t.f.fields[t.row(KEY)]).contains("ключ"));
}

// ---- scales, contrast, nonsense -----------------------------------------------------------------

#[test]
fn rectangles_keep_their_relations_at_every_scale_and_in_high_contrast() {
    for (pal, scale) in [
        (LIGHT, 1.0),
        (LIGHT, 1.5),
        (HIGH_CONTRAST_LIGHT, 1.0),
        (HIGH_CONTRAST_DARK, 1.5),
    ] {
        let mut t = T::new();
        let before = t.draw(&pal, scale);
        let boxr = t.f.control_rect(t.row(KEY));
        let button = t.slot(KEY, Slot::Button);
        let show = t.slot(KEY, Slot::ShowSecret);
        assert_eq!(boxr.right() + TRAILING_GAP, button.x);
        assert!(show.x >= boxr.x && show.right() <= boxr.right());
        // Hovering the word changes the pixels.
        t.f.pointer(show.cx(), show.cy());
        assert_ne!(t.draw(&pal, scale), before);
        t.f.set_secret_shown(KEY, true);
        t.draw(&pal, scale);
    }
}

#[test]
fn nonsense_input_does_not_panic() {
    let mut t = T::new();
    for (x, y) in [
        (f32::NAN, 3.0),
        (f32::INFINITY, f32::NEG_INFINITY),
        (-1.0e9, 1.0e9),
    ] {
        t.f.press(x, y, NONE, 1);
        t.f.release(x, y);
        t.f.pointer(x, y);
        t.f.pointer_cursor_at(x, y);
        t.f.context_menu(Some((x, y)));
    }
    t.f.cancel();
    // A little input from a fixed generator, keys and clicks mixed.
    let mut s = 0x2545_f491_u32;
    let keys = [
        KeyName::Tab,
        KeyName::Enter,
        KeyName::Space,
        KeyName::Up,
        KeyName::Down,
        KeyName::Backspace,
        KeyName::Char('q'),
    ];
    for _ in 0..400 {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        match (s >> 16) % 5 {
            0 | 1 => {
                let k = &keys[((s >> 8) as usize) % keys.len()];
                t.f.key(k, if s & 1 == 0 { NONE } else { SHIFT }, None);
            }
            2 => {
                let slot = [Slot::Button, Slot::ShowSecret, Slot::Field][(s as usize >> 4) % 3];
                let r = t.slot(KEY, slot);
                t.click(r);
            }
            3 => {
                t.f.set_secret_shown(KEY, s & 2 == 0);
            }
            _ => t.f.set_rows(rows()),
        }
        t.f.take_control_press();
        t.draw(&LIGHT, 1.0);
        // The keyboard is on a part that exists, or in the box.
        if let (Some((_, slot)), Some(i)) = (t.f.focus_slot(), t.f.focus)
            && i < t.f.rows().len()
        {
            assert!(t.f.focusable_slots(i).contains(&slot));
        }
    }
}

#[test]
fn an_inline_form_lays_the_suffix_out_the_same_way() {
    let mut f = Form::new("S", rows()).inline(560.0);
    f.show_with_suffix(KEY, suffix());
    let t = T::with(f);
    let boxr = t.f.control_rect(t.row(KEY));
    let button = t.slot(KEY, Slot::Button);
    assert_eq!(boxr.right() + TRAILING_GAP, button.x);
    assert!(t.slot(KEY, Slot::ShowSecret).right() < boxr.right());
}

// ---- the sheet ----------------------------------------------------------------------------------

/// Writes the specimens a person looks at: an API-key row with the Show word and a Test button
/// among plain rows, in five states one under the other (at rest, shown, the keyboard on the
/// Show word, on the button, hover and a disabled row). Into the folder in `SPECIMEN_DIR`,
/// else `target/specimen/`: `cargo test -p mdshared-ui settings_field_suffix_sheet -- --ignored`.
#[test]
#[ignore = "writes PNGs for a person to look at"]
fn settings_field_suffix_sheet() {
    let dir = std::env::var("SPECIMEN_DIR").map_or_else(
        |_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen"),
        std::path::PathBuf::from,
    );
    std::fs::create_dir_all(&dir).unwrap();
    let themes: [(&str, Palette); 4] = [
        ("light", LIGHT),
        ("dark", DARK),
        ("hc-light", HIGH_CONTRAST_LIGHT),
        ("hc-dark", HIGH_CONTRAST_DARK),
    ];
    for (name, pal) in themes {
        for (scale, tag) in [(1.0, ""), (1.5, "-150")] {
            let bmp = sheet(&pal, scale);
            let file = format!("settings-field-suffix-{name}{tag}.png");
            bmp.write_png(&dir.join(file)).unwrap();
        }
    }
}

const STATES: usize = 5;

fn sheet(pal: &Palette, scale: f32) -> Bitmap {
    let page = Rect::new(0.0, 0.0, 640.0, 380.0);
    let (w, h) = ((page.w * scale) as u32, (page.h * scale) as u32);
    let mut out = Bitmap::new(w, h * STATES as u32);
    let mut gfx = Gfx::new();
    for n in 0..STATES {
        let mut f = Form::new(
            "Settings",
            vec![
                Row::header("AI assistant"),
                Row::text(KEY, "API key", "sk-ant-api03-ключ-1234567890").secret(),
                Row::text(MODEL, "Model", "claude-sonnet"),
                Row::text(TWIN, "Backup key", "sk-backup").secret(),
                Row::text(TOKEN, "Endpoint", "https://api.example.com/v1")
                    .help("Test connection checks this address"),
            ],
        );
        f.show_with_suffix(KEY, suffix());
        f.show_with_suffix(
            TWIN,
            FieldSuffix::new()
                .show_secret("Show", "Hide")
                .button("Test"),
        );
        f.show_with_suffix(TOKEN, FieldSuffix::new().button("Test connection"));
        let mut bmp = Bitmap::new(w, h);
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            f.layout(&mut p, page);
        }
        let place = |f: &Form, id: u32, slot: Slot| {
            let i = f.rows().iter().position(|r| r.id() == Some(id)).unwrap();
            f.slot_rect(i, slot)
        };
        match n {
            1 => {
                f.set_secret_shown(KEY, true);
                f.set_secret_shown(TWIN, true);
            }
            2 | 3 => {
                f.focus_row(KEY);
                for _ in 0..n {
                    f.key(&KeyName::Tab, NONE, None);
                }
            }
            4 => {
                f.set_disabled(TWIN, Some("Needs the main key".into()));
                let b = place(&f, KEY, Slot::Button);
                f.pointer(b.cx(), b.cy());
            }
            _ => {}
        }
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            p.fill(page, pal.page);
            f.draw(&mut p, pal, page, true);
        }
        let len = bmp.pixels.len();
        out.pixels[n * len..(n + 1) * len].copy_from_slice(&bmp.pixels);
    }
    out
}

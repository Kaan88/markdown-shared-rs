//! A text row shown as a combo box ([`super::combo_row`]): opening, filtering, choosing,
//! free text, Escape and Tab, the check, the flip above, high contrast and undo, through the
//! form's own events. None reads a font's widths: the arrow, the rows and the text are hit at
//! rectangles the form gives, and drawing is compared by the palette's colours or against the
//! form drawn without the mark.
//!
//! The sheet: `cargo test -p mdshared-ui settings_combo_sheet -- --ignored` writes
//! `target/specimen/m3a-combo-form-*.png`.

use super::{Form, Outcome, Row, Value};
use crate::gfx::{Gfx, Painter, Rect, Rgb};
use crate::keys::{KeyName, Mods};
use crate::theme::{DARK, LIGHT, Palette};
use crate::tokens::Tokens;
use mdshared_text::Bitmap;

const NONE: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
    control: false,
};
const ALT: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: true,
    control: false,
};
const CTRL: Mods = Mods {
    ctrl: true,
    shift: false,
    alt: false,
    control: false,
};
const PAGE: Rect = Rect {
    x: 20.0,
    y: 10.0,
    w: 600.0,
    h: 520.0,
};

const WRAP: u32 = 1;
const MODEL: u32 = 2;
const NAME: u32 = 3;
const KEY: u32 = 4;
const MODE: u32 = 5;

fn models() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Fable 5.1", "claude-fable-5-1"),
        ("Opus 5.5", "claude-opus-5-5"),
        ("Sonnet 5.5", "claude-sonnet-5-5"),
        ("Haiku 5.5", "claude-haiku-5-5"),
        ("Claude Code default", "default"),
    ]
}

fn rows() -> Vec<Row> {
    vec![
        Row::header("AI"),
        Row::toggle(WRAP, "Wrap", true),
        Row::text(MODEL, "Claude Code model", "claude-sonnet-5-5"),
        Row::text(NAME, "Name", "abc"),
        Row::text(KEY, "Key", "hunter2").secret(),
        Row::choice(MODE, "Mode", &["Aa", "Bb", "Cc"], 1),
    ]
}

fn plain() -> Form {
    Form::new("", rows()).inline(560.0)
}

fn combo() -> Form {
    let mut f = plain();
    assert!(f.show_as_combo(MODEL, models()));
    f
}

fn draw_at(f: &mut Form, pal: &Palette, scale: f32, page: Rect) -> Bitmap {
    let mut bmp = Bitmap::new(
        ((page.right() + 20.0) * scale) as u32,
        ((page.bottom() + 20.0) * scale) as u32,
    );
    bmp.clear(pal.page);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        f.draw(&mut p, pal, page, false);
    }
    bmp
}

fn draw(f: &mut Form) -> Bitmap {
    draw_at(f, &LIGHT, 1.0, PAGE)
}

/// A combo form that has been drawn once, so that its rows have places.
fn ready() -> Form {
    let mut f = combo();
    draw(&mut f);
    f
}

fn row_of(f: &Form, id: u32) -> usize {
    f.rows().iter().position(|r| r.id() == Some(id)).unwrap()
}

fn centre(r: Rect) -> (f32, f32) {
    (r.cx(), r.cy())
}

fn click(f: &mut Form, (x, y): (f32, f32)) -> (Outcome, Outcome) {
    let a = f.press(x, y, NONE, 1);
    let b = f.release(x, y);
    (a, b)
}

fn arrow(f: &Form) -> (f32, f32) {
    centre(f.combo_arrow(row_of(f, MODEL)))
}

fn open(f: &mut Form) {
    draw(f);
    let a = arrow(f);
    click(f, a);
    draw(f);
    assert!(f.combo_open(MODEL));
}

fn typed(f: &mut Form, text: &str) -> Outcome {
    let mut last = Outcome::None;
    for c in text.chars() {
        let s = c.to_string();
        last = f.key(&KeyName::Char(c), NONE, Some(&s));
    }
    last
}

fn rows_shown(f: &Form) -> usize {
    f.menu.as_ref().map_or(0, |(_, m)| m.items.len())
}

fn pixel(b: &Bitmap, x: f32, y: f32) -> Rgb {
    let i = (y as usize * b.width as usize + x as usize) * 4;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

fn text_of(f: &Form, id: u32) -> String {
    match f.value(id) {
        Some(Value::Text(t)) => t,
        other => panic!("not text: {:?}", other.is_some()),
    }
}

fn focus_model(f: &mut Form) {
    assert!(f.focus_row(MODEL));
}

// ---- declaring -------------------------------------------------------------------------------

#[test]
fn show_as_combo_marks_a_text_row_only() {
    let mut f = plain();
    assert!(f.show_as_combo(MODEL, models()));
    assert!(f.show_as_combo(NAME, models()));
    assert!(!f.show_as_combo(99, models()), "no such row");
    assert!(!f.show_as_combo(WRAP, models()), "not a text row");
    assert!(
        !f.show_as_combo(KEY, models()),
        "a secret row stays a text row"
    );
    assert!(!f.is_combo(row_of(&f, WRAP)));
    assert!(!f.is_combo(row_of(&f, KEY)));
}

#[test]
fn a_form_told_of_no_combo_or_of_one_it_lacks_is_the_form_it_was() {
    let mut a = plain();
    let mut b = plain();
    b.show_as_combo(99, models());
    b.show_as_combo(WRAP, models());
    for pal in [&LIGHT, &DARK] {
        let x = draw_at(&mut a, pal, 1.0, PAGE);
        let y = draw_at(&mut b, pal, 1.0, PAGE);
        assert!(x.pixels == y.pixels);
    }
}

#[test]
fn the_row_keeps_its_value_set_value_and_set_rows_and_the_mark_outlasts_set_rows() {
    let mut f = ready();
    assert_eq!(text_of(&f, MODEL), "claude-sonnet-5-5");
    assert!(f.set_value(MODEL, Value::Text("x".into())));
    assert_eq!(text_of(&f, MODEL), "x");
    f.set_rows(rows());
    assert!(f.is_combo(row_of(&f, MODEL)));
}

#[test]
fn the_field_shows_an_arrow_and_the_text_stops_short_of_it() {
    let f = ready();
    let i = row_of(&f, MODEL);
    let (c, a, t) = (f.control_rect(i), f.combo_arrow(i), f.text_area(i));
    assert_eq!(a.right(), c.right());
    assert!(t.right() <= a.x, "the text does not run under the arrow");
    let plain = {
        let mut p = plain();
        draw(&mut p);
        p.text_area(i)
    };
    assert!(t.w < plain.w);
}

// ---- open, filter, choose --------------------------------------------------------------------

#[test]
fn the_arrow_opens_the_list_on_every_suggestion_with_the_current_value_lit_and_checked() {
    let mut f = ready();
    let a = arrow(&f);
    assert_eq!(f.press(a.0, a.1, NONE, 1), Outcome::Redraw);
    assert!(f.combo_open(MODEL));
    assert_eq!(rows_shown(&f), 5);
    let (_, menu) = f.menu.as_ref().unwrap();
    assert_eq!(menu.hover, Some(2), "the current value is lit");
    assert!(menu.items[2].checked && !menu.items[1].checked);
    assert!(menu.items.iter().all(|i| i.checkable));
    assert_eq!(
        f.release(a.0, a.1),
        Outcome::None,
        "the release does nothing"
    );
    assert!(f.combo_open(MODEL));
}

#[test]
fn the_list_stands_under_the_field_left_aligned_and_at_least_as_wide() {
    let mut f = ready();
    open(&mut f);
    let c = f.control_rect(row_of(&f, MODEL));
    let (_, menu) = f.menu.as_ref().unwrap();
    assert_eq!(menu.rect().x, c.x);
    assert!(menu.rect().w >= c.w);
    assert!(menu.rect().y >= c.bottom());
    assert!(!menu.opened_above());
    // Titles and the muted detail of each row.
    assert_eq!(menu.items[2].label, "Sonnet 5.5");
    assert_eq!(menu.items[2].hint, "claude-sonnet-5-5");
}

#[test]
fn down_alt_down_and_f4_open_the_list_from_the_keyboard_and_up_leaves_the_box() {
    for (key, mods) in [
        (KeyName::Down, NONE),
        (KeyName::Down, ALT),
        (KeyName::F(4), NONE),
    ] {
        let mut f = ready();
        focus_model(&mut f);
        assert_eq!(f.key(&key, mods, None), Outcome::Redraw, "{key:?}");
        assert!(f.combo_open(MODEL));
    }
    let mut f = ready();
    focus_model(&mut f);
    f.key(&KeyName::Up, NONE, None);
    assert_ne!(f.focus_id(), Some(MODEL));
    assert!(!f.popup_open());
}

#[test]
fn typing_filters_by_title_and_by_the_secondary_value_and_reports_each_edit() {
    let mut f = ready();
    focus_model(&mut f);
    f.set_value(MODEL, Value::Text(String::new()));
    let o = typed(&mut f, "opus");
    assert_eq!(
        o,
        Outcome::Changed {
            id: MODEL,
            value: Value::Text("opus".into())
        }
    );
    assert!(f.combo_open(MODEL));
    assert_eq!(rows_shown(&f), 1);
    f.set_value(MODEL, Value::Text(String::new()));
    typed(&mut f, "5-5");
    assert_eq!(rows_shown(&f), 3, "the id only");
    typed(&mut f, "x");
    assert!(!f.combo_open(MODEL), "nothing matches: closed");
    assert_eq!(text_of(&f, MODEL), "5-5x", "the text is kept");
}

#[test]
fn a_click_on_a_row_puts_the_secondary_value_in_the_field_and_reports_it() {
    let mut f = ready();
    open(&mut f);
    let at = centre(f.menu.as_ref().unwrap().1.row_rect(1));
    let (a, b) = click(&mut f, at);
    assert_eq!(a, Outcome::Redraw);
    assert_eq!(
        b,
        Outcome::Changed {
            id: MODEL,
            value: Value::Text("claude-opus-5-5".into())
        }
    );
    assert!(!f.combo_open(MODEL));
    assert_eq!(f.focus_id(), Some(MODEL));
    assert_eq!(text_of(&f, MODEL), "claude-opus-5-5");
}

#[test]
fn clicking_the_current_row_closes_the_list_and_reports_no_change() {
    let mut f = ready();
    open(&mut f);
    let at = centre(f.menu.as_ref().unwrap().1.row_rect(2));
    let (_, b) = click(&mut f, at);
    assert_eq!(b, Outcome::Redraw);
    assert!(!f.combo_open(MODEL));
}

#[test]
fn up_down_and_enter_choose_and_the_ends_hold() {
    let mut f = ready();
    focus_model(&mut f);
    f.key(&KeyName::Down, NONE, None);
    // Lit on the current row, 2. Down twice more stops at the last row; Up moves back.
    for _ in 0..4 {
        f.key(&KeyName::Down, NONE, None);
    }
    assert_eq!(f.menu.as_ref().unwrap().1.hover, Some(4));
    assert_eq!(f.key(&KeyName::Down, NONE, None), Outcome::None);
    assert_eq!(f.key(&KeyName::Up, NONE, None), Outcome::Redraw);
    assert_eq!(
        f.key(&KeyName::Enter, NONE, None),
        Outcome::Changed {
            id: MODEL,
            value: Value::Text("claude-haiku-5-5".into())
        }
    );
    assert!(!f.combo_open(MODEL));
}

#[test]
fn alt_down_and_f4_on_an_open_list_choose_the_lit_row() {
    for (key, mods) in [
        (KeyName::Down, ALT),
        (KeyName::Up, ALT),
        (KeyName::F(4), NONE),
    ] {
        let mut f = ready();
        focus_model(&mut f);
        f.set_value(MODEL, Value::Text(String::new()));
        typed(&mut f, "o");
        f.key(&KeyName::Down, NONE, None);
        assert!(matches!(f.key(&key, mods, None), Outcome::Changed { .. }));
        assert_eq!(text_of(&f, MODEL), "claude-opus-5-5");
    }
}

#[test]
fn enter_with_nothing_lit_closes_the_list_and_keeps_the_typed_text() {
    let mut f = ready();
    focus_model(&mut f);
    f.set_value(MODEL, Value::Text(String::new()));
    typed(&mut f, "son");
    assert!(f.combo_open(MODEL));
    assert_eq!(f.key(&KeyName::Enter, NONE, None), Outcome::Redraw);
    assert!(!f.combo_open(MODEL));
    assert_eq!(text_of(&f, MODEL), "son");
}

#[test]
fn free_text_that_is_no_suggestion_is_kept_and_reported() {
    let mut f = ready();
    focus_model(&mut f);
    f.set_value(MODEL, Value::Text(String::new()));
    let o = typed(&mut f, "my-own-model");
    assert_eq!(
        o,
        Outcome::Changed {
            id: MODEL,
            value: Value::Text("my-own-model".into())
        }
    );
    assert!(!f.combo_open(MODEL));
    assert_eq!(text_of(&f, MODEL), "my-own-model");
}

#[test]
fn typing_in_a_space_is_text_and_not_a_choice() {
    let mut f = ready();
    focus_model(&mut f);
    f.key(&KeyName::Down, NONE, None);
    f.set_value(MODEL, Value::Text("a".into()));
    f.key(&KeyName::Down, NONE, None);
    let o = f.key(&KeyName::Space, NONE, Some(" "));
    assert!(matches!(o, Outcome::Changed { .. }));
    assert_eq!(text_of(&f, MODEL), "a ");
}

// ---- Escape, Tab, presses --------------------------------------------------------------------

#[test]
fn escape_closes_the_list_keeps_the_typed_text_and_the_next_escape_is_the_forms() {
    let mut f = ready();
    focus_model(&mut f);
    f.set_value(MODEL, Value::Text(String::new()));
    typed(&mut f, "son");
    assert!(f.combo_open(MODEL));
    assert_eq!(f.key(&KeyName::Escape, NONE, None), Outcome::Redraw);
    assert!(!f.combo_open(MODEL));
    assert_eq!(text_of(&f, MODEL), "son");
    // The dialog's Escape: an inline form leaves it to the application.
    assert_eq!(f.key(&KeyName::Escape, NONE, None), Outcome::Unused);
}

#[test]
fn escape_in_a_dialog_form_closes_the_list_first_and_then_the_dialog() {
    let mut f = Form::new("Settings", rows());
    f.show_as_combo(MODEL, models());
    let mut bmp = Bitmap::new(800, 600);
    let mut gfx = Gfx::new();
    f.draw(
        &mut Painter::new(&mut bmp, &mut gfx, 1.0),
        &LIGHT,
        Rect::new(0.0, 0.0, 800.0, 600.0),
        false,
    );
    focus_model(&mut f);
    f.key(&KeyName::Down, NONE, None);
    assert!(f.combo_open(MODEL));
    assert_eq!(f.key(&KeyName::Escape, NONE, None), Outcome::Redraw);
    assert_eq!(f.key(&KeyName::Escape, NONE, None), Outcome::Closed);
}

#[test]
fn tab_closes_the_list_and_moves_the_focus_on() {
    let mut f = ready();
    focus_model(&mut f);
    f.key(&KeyName::Tab, NONE, None);
    f.key(&KeyName::Down, NONE, None);
    assert!(f.combo_open(MODEL));
    f.key(&KeyName::Tab, NONE, None);
    assert!(!f.combo_open(MODEL));
    assert_ne!(f.focus_id(), Some(MODEL), "the focus moved on");
}

#[test]
fn a_press_on_the_arrow_of_an_open_list_closes_it_and_a_press_outside_closes_it() {
    let mut f = ready();
    open(&mut f);
    let a = arrow(&f);
    assert_eq!(f.press(a.0, a.1, NONE, 1), Outcome::Redraw);
    assert!(!f.combo_open(MODEL));
    f.release(a.0, a.1);
    open(&mut f);
    assert_eq!(f.press(5.0, 5.0, NONE, 1), Outcome::Redraw);
    assert!(!f.combo_open(MODEL));
}

#[test]
fn a_press_on_the_text_of_an_open_list_closes_it_and_puts_the_caret_there() {
    let mut f = ready();
    open(&mut f);
    let i = row_of(&f, MODEL);
    let t = f.text_area(i);
    let at = (t.x + 2.0, t.cy());
    assert_eq!(f.press(at.0, at.1, NONE, 1), Outcome::Redraw);
    assert!(!f.combo_open(MODEL));
    assert_eq!(f.focus_id(), Some(MODEL));
    assert_eq!(f.fields[i].caret(), (0, 0));
}

#[test]
fn the_shaped_press_on_the_text_of_an_open_list_does_the_same() {
    let mut f = ready();
    open(&mut f);
    let i = row_of(&f, MODEL);
    let t = f.text_area(i);
    let mut gfx = Gfx::new();
    let o = f.pointer_press(
        (t.x + 2.0, t.cy()),
        NONE,
        1,
        std::time::Instant::now(),
        &mut gfx,
        1.0,
    );
    assert_eq!(o, Outcome::Redraw);
    assert!(!f.combo_open(MODEL));
    assert_eq!(f.fields[i].caret(), (0, 0));
}

#[test]
fn set_value_set_rows_and_close_combo_close_an_open_list() {
    let mut f = ready();
    open(&mut f);
    f.set_value(MODEL, Value::Text("q".into()));
    assert!(!f.combo_open(MODEL));
    open(&mut f);
    f.set_rows(rows());
    assert!(!f.combo_open(MODEL));
    open(&mut f);
    assert!(f.close_combo());
    assert!(!f.close_combo());
}

#[test]
fn show_as_combo_again_replaces_the_suggestions_and_closes_an_open_list() {
    let mut f = ready();
    open(&mut f);
    f.show_as_combo(MODEL, [("One", "id-1")]);
    assert!(!f.combo_open(MODEL));
    draw(&mut f);
    let a = arrow(&f);
    click(&mut f, a);
    assert_eq!(rows_shown(&f), 1);
}

#[test]
fn a_combo_with_no_suggestions_opens_nothing() {
    let mut f = plain();
    f.show_as_combo(MODEL, std::iter::empty::<(&str, &str)>());
    draw(&mut f);
    focus_model(&mut f);
    f.key(&KeyName::Down, NONE, None);
    assert!(!f.combo_open(MODEL));
    let a = arrow(&f);
    click(&mut f, a);
    assert!(!f.combo_open(MODEL));
}

#[test]
fn another_row_is_not_a_combo_and_keeps_every_key_it_had() {
    let mut f = ready();
    assert!(f.focus_row(NAME));
    f.key(&KeyName::Down, NONE, None);
    assert!(!f.popup_open());
    assert_ne!(f.focus_id(), Some(NAME), "Down still leaves a text row");
}

// ---- undo ------------------------------------------------------------------------------------

#[test]
fn with_undo_a_choice_is_one_step_and_undo_brings_back_what_was_typed() {
    let mut f = ready();
    f.set_undo(true);
    focus_model(&mut f);
    f.set_value(MODEL, Value::Text(String::new()));
    typed(&mut f, "son");
    f.key(&KeyName::Down, NONE, None);
    f.key(&KeyName::Enter, NONE, None);
    assert_eq!(text_of(&f, MODEL), "claude-sonnet-5-5");
    let undone = f.key(&KeyName::Char('z'), CTRL, None);
    assert_eq!(
        undone,
        Outcome::Changed {
            id: MODEL,
            value: Value::Text("son".into())
        }
    );
}

// ---- high contrast and the flip --------------------------------------------------------------

#[test]
fn under_high_contrast_the_lit_row_is_the_accent_and_otherwise_it_is_not() {
    let pal = Tokens::high_contrast(true).palette;
    let lit = |hc: bool| {
        let mut f = ready();
        f.set_high_contrast(hc);
        open(&mut f);
        let bmp = draw_at(&mut f, &pal, 1.0, PAGE);
        let row = f.menu.as_ref().unwrap().1.row_rect(2);
        pixel(&bmp, row.x + 3.0, row.cy())
    };
    assert_eq!(lit(true), pal.accent);
    assert_ne!(lit(false), pal.accent);
}

#[test]
fn the_list_flips_above_the_field_when_there_is_no_room_below() {
    let mut f = Form::new(
        "",
        (100..=107)
            .map(|i| Row::toggle(i, "Option", false))
            .chain([Row::text(MODEL, "Model", "x")])
            .collect(),
    )
    .inline(560.0);
    f.show_as_combo(MODEL, models());
    draw(&mut f);
    let c = f.control_rect(row_of(&f, MODEL));
    // Click the arrow, then draw in a window that ends just under the field.
    let a = centre(f.combo_arrow(row_of(&f, MODEL)));
    click(&mut f, a);
    let short = Rect::new(PAGE.x, PAGE.y, PAGE.w, c.bottom() + 40.0 - PAGE.y);
    draw_at(&mut f, &LIGHT, 1.0, short);
    let (_, menu) = f.menu.as_ref().unwrap();
    assert!(menu.opened_above());
    assert!(menu.rect().bottom() <= c.y);
    assert_eq!(menu.rect().x, c.x);
}

// ---- the sheet -------------------------------------------------------------------------------

#[test]
#[ignore]
fn settings_combo_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    let pals = [
        ("light", LIGHT, false),
        ("dark", DARK, false),
        ("hc-light", Tokens::high_contrast(false).palette, true),
        ("hc-dark", Tokens::high_contrast(true).palette, true),
    ];
    for (name, pal, hc) in &pals {
        for (scale, tag) in [(1.0, "100"), (1.5, "150")] {
            let mut f = Form::new("", rows()).inline(560.0);
            f.show_as_combo(MODEL, models());
            f.set_high_contrast(*hc);
            let page = Rect::new(20.0, 10.0, 600.0, 330.0);
            draw_at(&mut f, pal, scale, page);
            let a = centre(f.combo_arrow(row_of(&f, MODEL)));
            click(&mut f, a);
            let bmp = draw_at(&mut f, pal, scale, page);
            bmp.write_png(&out.join(format!("m3a-combo-form-{name}-{tag}.png")))
                .unwrap();
        }
    }
}

#[test]
fn repeated_escape_after_closing_a_combo_is_consumed() {
    let mut f = ready();
    focus_model(&mut f);
    open(&mut f);
    assert!(matches!(
        f.key_with_repeat(&KeyName::Escape, NONE, None, false),
        Outcome::Redraw
    ));
    assert!(matches!(
        f.key_with_repeat(&KeyName::Escape, NONE, None, true),
        Outcome::None
    ));
    assert!(matches!(
        f.key_with_repeat(&KeyName::Escape, NONE, None, false),
        Outcome::Unused
    ));
}

#[test]
fn undoing_a_combo_choice_restores_the_caret_without_selection() {
    let mut f = ready();
    f.set_undo(true);
    let i = row_of(&f, MODEL);
    f.fields[i].set_text("son");
    f.combo_chosen(i, 0);
    assert!(f.fields[i].undo());
    assert_eq!(f.fields[i].text(), "son");
    assert_eq!(f.fields[i].caret(), (3, 3));
    assert!(!f.fields[i].has_selection());
}

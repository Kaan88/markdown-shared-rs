//! Tests for [`crate::combo`]: filtering, the keys open and closed, the pointer on the arrow,
//! the rows and the text, a lost focus, nonsense rectangles, and the drawing in light and dark.
//!
//! The sheet: `cargo test -p mdshared-ui combo_sheet -- --ignored` writes
//! `target/specimen/combo.png` and `combo-150.png`.

use super::*;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const R: Rect = Rect::new(10.0, 10.0, 220.0, HEIGHT);
const NONE: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
    control: false,
};

fn fonts() -> ComboBox {
    ComboBox::new([
        "Segoe UI",
        "Consolas",
        "Cascadia Code",
        "Arial",
        "",
        "Segoe Print",
    ])
}

fn key(c: &mut ComboBox, k: KeyName) -> Outcome {
    c.key(R, &k, NONE, None, false)
}

fn type_char(c: &mut ComboBox, ch: char) -> Outcome {
    let s = ch.to_string();
    c.key(R, &KeyName::Char(ch), NONE, Some(&s), false)
}

/// Places the open list as a frame would, so that its rows have rectangles.
fn place(c: &mut ComboBox) {
    let mut bmp = Bitmap::new(400, 400);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    draw_combo_menu(&mut p, &LIGHT, c, Rect::new(0.0, 0.0, 400.0, 400.0));
}

#[test]
fn empty_suggestions_are_dropped_and_an_empty_text_matches_all() {
    let c = fonts();
    assert_eq!(c.suggestions().len(), 5);
    assert_eq!(c.matches(""), vec![0, 1, 2, 3, 4]);
    assert!(ComboBox::default().matches("").is_empty());
}

#[test]
fn matches_ignore_case_and_put_beginnings_first() {
    let c = fonts();
    // "co": Consolas begins with it; Cascadia Code contains it.
    assert_eq!(c.matches("co"), vec![1, 2]);
    assert_eq!(c.matches("SEGOE"), vec![0, 4]);
    assert_eq!(c.matches("a"), vec![3, 1, 2]);
    assert!(c.matches("zzz").is_empty());
    let many = ComboBox::new((0..500).map(|i| format!("item {i}")));
    assert_eq!(many.matches("item").len(), MAX_ROWS);
}

#[test]
fn typing_filters_and_opens_the_list_and_closes_it_when_nothing_matches() {
    let mut c = fonts();
    assert_eq!(type_char(&mut c, 's'), Outcome::Edited(true));
    assert!(c.is_open());
    assert_eq!(c.shown(), &[0, 4, 1, 2]);
    assert_eq!(c.highlighted(), None, "typing highlights nothing");
    type_char(&mut c, 'e');
    assert_eq!(c.shown(), &[0, 4]);
    type_char(&mut c, 'x');
    assert!(!c.is_open());
    assert_eq!(key(&mut c, KeyName::Backspace), Outcome::Edited(true));
    assert!(c.is_open());
    assert_eq!(key(&mut c, KeyName::Left), Outcome::Edited(false));
}

#[test]
fn arrows_choose_and_stop_at_the_ends_and_enter_commits_the_highlight() {
    let mut c = fonts();
    assert_eq!(key(&mut c, KeyName::Down), Outcome::Opened);
    assert_eq!(c.highlighted(), None);
    assert_eq!(key(&mut c, KeyName::Down), Outcome::Redraw);
    assert_eq!(c.highlighted(), Some(0));
    assert_eq!(
        key(&mut c, KeyName::Up),
        Outcome::None,
        "stops at the first"
    );
    for _ in 0..10 {
        key(&mut c, KeyName::Down);
    }
    assert_eq!(c.highlighted(), Some(4), "stops at the last");
    assert_eq!(c.text(), "", "the highlight does not change the text");
    assert_eq!(key(&mut c, KeyName::Enter), Outcome::Committed);
    assert_eq!(c.text(), "Segoe Print");
    assert!(!c.is_open());
}

#[test]
fn enter_commits_typed_text_and_escape_closes_without_changing_it() {
    let mut c = fonts();
    for ch in "cons".chars() {
        type_char(&mut c, ch);
    }
    assert!(c.is_open());
    assert_eq!(key(&mut c, KeyName::Escape), Outcome::Closed);
    assert_eq!(c.text(), "cons");
    assert_eq!(
        key(&mut c, KeyName::Escape),
        Outcome::Unused,
        "closed: the caller's"
    );
    type_char(&mut c, 'x');
    assert_eq!(key(&mut c, KeyName::Enter), Outcome::Committed);
    assert_eq!(c.text(), "consx");
    type_char(&mut c, 'q');
    assert_eq!(key(&mut c, KeyName::Tab), Outcome::Unused);
}

#[test]
fn opening_on_a_suggestion_shows_all_with_it_highlighted() {
    let mut c = fonts().with_text("Arial");
    assert_eq!(
        c.key(R, &KeyName::Down, Mods { alt: true, ..NONE }, None, false),
        Outcome::Opened
    );
    assert_eq!(c.shown().len(), 5);
    assert_eq!(c.highlighted(), Some(3));
    assert_eq!(key(&mut c, KeyName::F(4)), Outcome::Committed);
    assert_eq!(c.text(), "Arial");
    assert_eq!(key(&mut c, KeyName::F(4)), Outcome::Opened);
    assert!(c.focus_lost());
    assert!(!c.is_open());
    assert!(!c.focus_lost());
}

#[test]
fn the_arrow_button_opens_and_closes_and_a_row_click_commits() {
    let mut c = fonts();
    let a = c.arrow_rect(R);
    assert_eq!(c.hit(R, a.cx(), a.cy()), Hit::Arrow);
    assert_eq!(c.hit(R, R.x + 5.0, R.cy()), Hit::Text);
    assert_eq!(c.hit(R, 0.0, 0.0), Hit::Outside);
    assert_eq!(c.press(R, a.cx(), a.cy()), Outcome::Opened);
    assert!(c.arrow_held());
    assert_eq!(c.release(a.cx(), a.cy()), Outcome::Redraw);
    place(&mut c);
    let row = c.menu().unwrap().row_rect(2);
    assert!(row.y >= R.bottom(), "the list hangs under the field");
    assert_eq!(c.press(R, row.cx(), row.cy()), Outcome::Redraw);
    assert_eq!(c.release(row.cx(), row.cy()), Outcome::Committed);
    assert_eq!(c.text(), "Cascadia Code");
    // Open again with the arrow, close with the arrow.
    c.press(R, a.cx(), a.cy());
    assert!(c.is_open());
    assert_eq!(c.press(R, a.cx(), a.cy()), Outcome::Closed);
    // A press on the text keeps the list and is the caller's; one outside closes it.
    c.press(R, a.cx(), a.cy());
    assert_eq!(c.press(R, R.x + 5.0, R.cy()), Outcome::Unused);
    assert!(c.is_open());
    assert_eq!(c.press(R, 390.0, 390.0), Outcome::Closed);
    assert_eq!(c.press(R, 390.0, 390.0), Outcome::Unused);
}

#[test]
fn a_release_off_the_pressed_row_commits_nothing_and_cancel_drops_the_press() {
    let mut c = fonts();
    c.open(R);
    place(&mut c);
    let (r0, r1) = (c.menu().unwrap().row_rect(0), c.menu().unwrap().row_rect(1));
    c.press(R, r0.cx(), r0.cy());
    assert_eq!(c.release(r1.cx(), r1.cy()), Outcome::None);
    assert!(c.is_open());
    c.press(R, r0.cx(), r0.cy());
    assert!(c.cancel());
    assert!(!c.cancel());
    assert_eq!(c.release(r0.cx(), r0.cy()), Outcome::Unused);
    assert!(c.pointer(r1.cx(), r1.cy()));
    assert_eq!(c.highlighted(), Some(1));
    assert!(!c.pointer(f32::NAN, 0.0));
}

#[test]
fn edits_from_outside_and_new_suggestions_refilter_the_list() {
    let mut c = fonts();
    c.field_mut().set_text("seg");
    assert_eq!(c.edited(R), Outcome::Opened);
    assert_eq!(c.shown(), &[0, 4]);
    c.field_mut().set_text("segoe u");
    assert_eq!(c.edited(R), Outcome::Redraw);
    assert_eq!(c.shown(), &[0]);
    c.set_suggestions(["Segoe UI Variable", "Segoe UI"]);
    assert_eq!(c.shown(), &[0, 1]);
    c.set_suggestions(["Arial"]);
    assert!(!c.is_open());
    c.field_mut().set_text("q");
    assert_eq!(c.edited(R), Outcome::None);
    c.set_text("Arial");
    assert_eq!(c.text(), "Arial");
}

#[test]
fn nonsense_rectangles_open_nothing_and_draw_nothing() {
    let mut c = fonts();
    let bad = Rect::new(f32::NAN, 0.0, 10.0, 10.0);
    assert_eq!(c.open(bad), Outcome::None);
    assert!(!c.is_open());
    assert_eq!(c.open(Rect::new(0.0, 0.0, 0.0, 10.0)), Outcome::None);
    assert_eq!(c.hit(bad, 1.0, 1.0), Hit::Outside);
    assert_eq!(c.damage_rect(bad), None);
    assert!(!c.input_area(bad, 1.0).contains((1.0, 1.0)));
    c.set_field(bad);
    assert!(!c.wheel(1.0, 1.0, f32::NAN));
    let mut bmp = Bitmap::new(40, 40);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    draw_combo(&mut p, &LIGHT, bad, &mut c, Look::default(), true);
    assert!(bmp.pixels.iter().all(|&b| b == 0));
}

#[test]
fn an_open_list_follows_its_field() {
    let mut c = fonts();
    c.open(R);
    place(&mut c);
    let before = c.menu().unwrap().rect();
    let moved = Rect::new(R.x, R.y + 40.0, R.w, R.h);
    c.set_field(moved);
    place(&mut c);
    assert_eq!(c.menu().unwrap().rect().y, before.y + 40.0);
    // A new text rebuilds the list by the field the key names.
    c.key(moved, &KeyName::Char('a'), NONE, Some("a"), false);
    place(&mut c);
    assert!(c.menu().unwrap().rect().y >= moved.bottom());
}

#[test]
fn the_input_area_leaves_out_the_arrow_and_errors_add_a_band() {
    let mut c = fonts();
    let a = c.input_area(R, 1.0);
    assert_eq!(a.text().area, c.text_rect(R));
    assert!(!a.contains((c.arrow_rect(R).cx(), R.cy())));
    assert_eq!(c.height(), HEIGHT);
    c.set_error("No such font");
    assert_eq!(c.error(), Some("No such font"));
    assert_eq!(c.height(), HEIGHT + ERROR_H);
    assert_eq!(c.damage_rect(R).unwrap().h, R.h + ERROR_H);
    c.clear_error();
    assert_eq!(c.height(), HEIGHT);
}

fn paint(pal: &Palette, c: &mut ComboBox, look: Look) -> Bitmap {
    let mut bmp = Bitmap::new(260, 60);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.fill(Rect::new(0.0, 0.0, 260.0, 60.0), pal.page);
    draw_combo(&mut p, pal, R, c, look, true);
    bmp
}

fn at(bmp: &Bitmap, x: f32, y: f32) -> [u8; 3] {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

#[test]
fn the_field_shows_focus_hover_and_disabled_in_light_and_dark() {
    for pal in [&LIGHT, &DARK] {
        let mut c = fonts();
        let rest = paint(pal, &mut c, Look::default());
        assert_eq!(at(&rest, R.x + 40.0, R.y + 5.0), pal.field);
        assert_eq!(at(&rest, 2.0, 2.0), pal.page);
        let focus = paint(
            pal,
            &mut c,
            Look {
                focused: true,
                ..Look::default()
            },
        );
        assert_eq!(at(&focus, R.cx(), R.bottom() - 2.0), pal.accent);
        let a = c.arrow_rect(R);
        let hover = paint(
            pal,
            &mut c,
            Look {
                hovered_arrow: true,
                ..Look::default()
            },
        );
        assert_eq!(at(&hover, a.x + 5.0, a.y + 5.0), pal.hover);
        let off = paint(
            pal,
            &mut c,
            Look {
                disabled: true,
                hovered_arrow: true,
                focused: true,
                high_contrast: false,
            },
        );
        assert_ne!(at(&off, a.x + 5.0, a.y + 5.0), pal.hover);
        assert_ne!(at(&off, R.cx(), R.bottom() - 2.0), pal.accent);
    }
}

#[test]
fn the_blinking_draw_is_the_plain_draw_with_the_caret_shown() {
    let mut c = fonts().with_text("Arial");
    let look = Look {
        focused: true,
        ..Look::default()
    };
    let plain = paint(&LIGHT, &mut c, look);
    let mut anim = Animator::new();
    anim.set_system_reduced(false);
    anim.begin_frame(std::time::Instant::now());
    let mut bmp = Bitmap::new(260, 60);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.fill(Rect::new(0.0, 0.0, 260.0, 60.0), LIGHT.page);
    draw_combo_blinking(
        &mut p,
        &LIGHT,
        &mut anim,
        "c",
        Some(Duration::from_millis(530)),
        R,
        &mut c,
        look,
    );
    assert_eq!(bmp.pixels, plain.pixels);
}

#[test]
#[ignore]
fn combo_sheet() {
    let (w, h) = (560.0, 260.0);
    for (scale, file) in [(1.0, "combo.png"), (1.5, "combo-150.png")] {
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (panel, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            let ox = panel as f32 * (w / 2.0);
            let half = Rect::new(ox, 0.0, w / 2.0, h);
            p.fill(half, pal.page);
            let f1 = Rect::new(ox + 10.0, 10.0, 200.0, HEIGHT);
            let mut a = fonts().with_placeholder("Font");
            draw_combo(&mut p, pal, f1, &mut a, Look::default(), false);
            let f2 = Rect::new(ox + 10.0, 56.0, 200.0, HEIGHT);
            let mut b = fonts();
            for ch in "se".chars() {
                let s = ch.to_string();
                b.key(f2, &KeyName::Char(ch), NONE, Some(&s), false);
            }
            b.key(f2, &KeyName::Down, NONE, None, false);
            let look = Look {
                focused: true,
                ..Look::default()
            };
            draw_combo(&mut p, pal, f2, &mut b, look, true);
            let f3 = Rect::new(ox + 10.0, 190.0, 200.0, HEIGHT);
            let mut c = fonts().with_text("Comic");
            c.set_error("No such font");
            draw_combo(&mut p, pal, f3, &mut c, Look::default(), false);
            draw_combo_menu(&mut p, pal, &mut b, half);
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}

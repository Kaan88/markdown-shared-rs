//! Tests for [`crate::combo`]: filtering, the keys open and closed, the pointer on the arrow,
//! the rows and the text, a lost focus, nonsense rectangles, and the drawing in light and dark.
//!
//! The sheet: `cargo test -p mdshared-ui combo_sheet -- --ignored` writes
//! `target/specimen/combo.png` and `combo-150.png`.

use super::*;
use crate::controls::field::error_ink;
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
        // The glow just inside the bottom edge is a quarter of the accent over the field: not
        // the field, not the accent, and no straight bar of the full accent.
        let glow = at(&focus, R.cx(), R.bottom() - 2.0);
        assert_ne!(glow, pal.accent);
        assert_ne!(glow, pal.field);
        assert_eq!(
            at(&focus, R.cx(), R.y),
            pal.accent,
            "the border is the accent"
        );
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

#[test]
fn new_suggestions_keep_an_all_list_and_its_highlight() {
    let mut c = fonts().with_text("Arial");
    c.open(R);
    key(&mut c, KeyName::Down);
    assert_eq!(c.highlighted(), Some(4));
    c.set_suggestions([
        "Bahnschrift",
        "Segoe UI",
        "Consolas",
        "Cascadia Code",
        "Arial",
        "Segoe Print",
    ]);
    assert_eq!(c.shown().len(), 6);
    assert_eq!(c.suggestions()[c.highlighted().unwrap()], "Segoe Print");
}

#[test]
fn the_arrow_opens_every_suggestion_on_unmatched_or_differently_cased_text() {
    let mut c = fonts().with_text("zzz");
    let a = c.arrow_rect(R);
    assert_eq!(c.press(R, a.cx(), a.cy()), Outcome::Opened);
    assert_eq!(c.shown().len(), 5);
    assert_eq!(c.highlighted(), None);
    c.set_text("arial");
    assert_eq!(c.open(R), Outcome::Opened);
    assert_eq!(c.highlighted(), Some(3));
    let mut many = ComboBox::new((0..300).map(|i| format!("n{i}"))).with_text("n250");
    many.open(R);
    assert_eq!(many.highlighted(), Some(250));
    assert_eq!(ComboBox::default().open(R), Outcome::None);
}

#[test]
fn a_pointer_that_leaves_the_list_drops_the_highlight_so_enter_commits_the_text() {
    let mut c = fonts();
    type_char(&mut c, 's');
    place(&mut c);
    let r0 = c.menu().unwrap().row_rect(0);
    assert!(c.pointer(r0.cx(), r0.cy()));
    assert!(c.highlighted().is_some());
    assert!(c.pointer(390.0, 390.0));
    assert_eq!(c.highlighted(), None);
    assert_eq!(key(&mut c, KeyName::Enter), Outcome::Committed);
    assert_eq!(c.text(), "s");
}

#[test]
fn keys_with_the_list_open_tab_home_and_modifiers() {
    let mut c = fonts();
    type_char(&mut c, 's');
    assert_eq!(key(&mut c, KeyName::Home), Outcome::Edited(false));
    assert!(c.is_open(), "Home moves the caret and keeps the list");
    let shift = Mods {
        shift: true,
        ..NONE
    };
    assert_eq!(
        c.key(R, &KeyName::Escape, shift, None, false),
        Outcome::Unused
    );
    assert!(c.is_open());
    assert_eq!(key(&mut c, KeyName::Tab), Outcome::Unused);
    assert!(!c.is_open());
}

#[test]
fn the_wheel_scrolls_a_long_open_list_and_high_contrast_survives_a_rebuild() {
    let mut c = ComboBox::new((0..100).map(|i| format!("row {i}")));
    c.set_high_contrast(true);
    c.open(R);
    place(&mut c);
    let m = c.menu().unwrap().rect();
    assert!(c.wheel(m.cx(), m.cy(), 60.0));
    assert!(!c.wheel(390.0, 5.0, 60.0) || !c.menu().unwrap().contains(390.0, 5.0));
    type_char(&mut c, '1');
    assert!(c.menu_mut().is_some());
    assert!(c.field().text() == "1");
}

#[test]
fn a_held_arrow_an_open_chevron_and_the_error_band_are_drawn() {
    for pal in [&LIGHT, &DARK] {
        let mut c = fonts();
        let a = c.arrow_rect(R);
        c.press(R, a.cx(), a.cy());
        let held = paint(pal, &mut c, Look::default());
        assert_eq!(at(&held, a.x + 5.0, a.y + 5.0), pal.press);
        c.release(a.cx(), a.cy());
        let open = paint(pal, &mut c, Look::default());
        c.close();
        let closed = paint(pal, &mut c, Look::default());
        assert_ne!(open.pixels, closed.pixels, "the chevron turns");
        c.set_error("No such font");
        let mut bmp = Bitmap::new(260, 80);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 260.0, 80.0), pal.page);
        draw_combo(&mut p, pal, R, &mut c, Look::default(), false);
        let ink = error_ink(pal, false);
        let band = (R.bottom() as usize..(R.bottom() + ERROR_H) as usize)
            .any(|y| (10..40).any(|x| at(&bmp, x as f32, y as f32) == ink));
        assert!(band);
    }
}

#[test]
fn the_list_agrees_with_shown_under_pseudo_random_events() {
    let mut c = fonts();
    let mut seed: u64 = 7;
    let mut next = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as u32
    };
    let fields = [
        R,
        Rect::new(f32::NAN, 0.0, 9.0, 9.0),
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(30.0, 200.0, 150.0, HEIGHT),
    ];
    for _ in 0..3000 {
        let r = next();
        let f = fields[(r / 11 % 4) as usize];
        let (x, y) = ((r / 7 % 400) as f32, (r / 13 % 400) as f32);
        match r % 10 {
            0 => {
                c.key(
                    f,
                    &[
                        KeyName::Up,
                        KeyName::Down,
                        KeyName::Enter,
                        KeyName::Escape,
                        KeyName::F(4),
                        KeyName::Backspace,
                    ][(r / 3 % 6) as usize],
                    NONE,
                    None,
                    false,
                );
            }
            1 => {
                let ch = ['s', 'a', 'c', 'z'][(r / 3 % 4) as usize];
                let t = ch.to_string();
                c.key(f, &KeyName::Char(ch), NONE, Some(&t), false);
            }
            2 => {
                c.press(f, x, y);
            }
            3 => {
                c.release(x, y);
            }
            4 => {
                c.pointer(x, y);
            }
            5 => {
                if r % 3 == 0 {
                    c.set_suggestions(["Arial", "Segoe UI"]);
                } else {
                    c.set_suggestions(["Segoe UI", "Consolas", "Cascadia Code", "Arial"]);
                }
            }
            6 => {
                c.edited(f);
            }
            7 => {
                c.set_field(f);
            }
            8 => place(&mut c),
            _ => {
                c.open(f);
            }
        }
        match c.menu() {
            None => {
                assert!(c.shown().is_empty());
                assert_eq!(c.highlighted(), None);
            }
            Some(m) => {
                let ids: Vec<usize> = m.items.iter().map(|i| i.id).collect();
                assert_eq!(ids, c.shown());
                if let Some(h) = c.highlighted() {
                    assert!(c.shown().contains(&h));
                }
            }
        }
    }
}

/// The frame, the focus glow and the error under the box are the framed field's, pixel for
/// pixel: the combo box's drawing was written beside `controls::field::draw`, not through it,
/// so this holds the two together. Only the arrow's own square (its fill and chevron, 3 px
/// inside the button) is left out.
#[test]
fn the_frame_is_the_framed_fields_pixel_for_pixel() {
    use crate::controls::field::{self, FramedField};
    use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
    for pal in [LIGHT, DARK, HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK] {
        for scale in [1.0f32, 1.5] {
            for (focused, disabled, error, high_contrast) in [
                (false, false, false, false),
                (true, false, false, false),
                (false, true, false, false),
                (true, true, false, false),
                (false, false, true, false),
                (true, false, true, false),
                (false, false, false, true),
                (true, false, false, true),
                (false, false, true, true),
            ] {
                let (w, h) = ((240.0 * scale) as u32, (80.0 * scale) as u32);
                let mut gfx = Gfx::new();
                let (mut a, mut b) = (Bitmap::new(w, h), Bitmap::new(w, h));
                a.clear(pal.page);
                b.clear(pal.page);
                let mut combo = ComboBox::new(["one", "two"]);
                let mut plain = FramedField::new();
                if error {
                    combo.set_error("Not a font");
                    plain.set_error("Not a font");
                }
                draw_combo(
                    &mut Painter::new(&mut a, &mut gfx, scale),
                    &pal,
                    R,
                    &mut combo,
                    Look {
                        focused,
                        disabled,
                        hovered_arrow: false,
                        high_contrast,
                    },
                    false,
                );
                field::draw(
                    &mut Painter::new(&mut b, &mut gfx, scale),
                    &pal,
                    R,
                    &mut plain,
                    field::Look {
                        focused,
                        disabled,
                        high_contrast,
                        ..field::Look::default()
                    },
                    false,
                );
                let arrow = combo.arrow_rect(R);
                let (x0, x1) = (
                    ((arrow.x + 3.0) * scale).floor() as u32,
                    ((arrow.right() - 3.0) * scale).ceil() as u32,
                );
                let (y0, y1) = (
                    ((arrow.y + 3.0) * scale).floor() as u32,
                    ((arrow.bottom() - 3.0) * scale).ceil() as u32,
                );
                for y in 0..h {
                    for x in 0..w {
                        if (x0..x1).contains(&x) && (y0..y1).contains(&y) {
                            continue;
                        }
                        let i = 4 * (y * w + x) as usize;
                        assert_eq!(
                            a.pixels[i..i + 4],
                            b.pixels[i..i + 4],
                            "({x}, {y}) at {scale}: focused {focused}, disabled {disabled}, \
                             error {error}, high contrast {high_contrast}, dark {}",
                            pal.dark
                        );
                    }
                }
                // The test asks something: the field drew its box.
                assert!(b.pixels.chunks(4).any(|c| [c[2], c[1], c[0]] == pal.field));
            }
        }
    }
}

#[test]
fn the_scrollbar_of_an_open_list_is_the_bars_and_commits_no_row() {
    let many: Vec<String> = (0..60).map(|i| format!("Font {i}")).collect();
    let mut c = ComboBox::new(many);
    c.open(R);
    place(&mut c);
    let (track, thumb) = c.menu().unwrap().scrollbar().expect("60 rows scroll");
    let (x, y) = (thumb.cx(), thumb.cy());
    assert_eq!(c.press(R, x, y), Outcome::Redraw);
    assert!(c.menu().unwrap().bar_held());
    assert!(c.pointer(x - 100.0, y + 60.0));
    assert!(c.menu().unwrap().scroll() > 0.0);
    assert_eq!(c.release(x - 100.0, y + 60.0), Outcome::Redraw);
    assert!(c.is_open() && !c.menu().unwrap().bar_held());
    // The track pages; losing the mouse while it is held drops it.
    let before = c.menu().unwrap().scroll();
    assert_eq!(
        c.press(R, track.cx(), track.bottom() - 3.0),
        Outcome::Redraw
    );
    assert!(c.menu().unwrap().scroll() > before);
    assert!(c.cancel());
    assert!(!c.menu().unwrap().bar_held());
}

#[test]
fn after_the_bar_the_arrow_keys_go_on_where_the_list_is() {
    let names = |from: usize, to: usize| (from..to).map(|i| (format!("Font {i}"), String::new()));
    let plain = || ComboBox::new((0..60).map(|i| format!("Font {i}")));
    let grouped = || {
        ComboBox::default().with_groups([
            ("One", names(0, 30).collect::<Vec<_>>()),
            ("Two", names(30, 60).collect::<Vec<_>>()),
        ])
    };
    for (what, make) in [
        ("plain", &plain as &dyn Fn() -> ComboBox),
        ("grouped", &grouped),
    ] {
        for k in [KeyName::Down, KeyName::Up] {
            let mut c = make();
            c.open(R);
            place(&mut c);
            let (_, thumb) = c.menu().unwrap().scrollbar().unwrap();
            let (x, y) = (thumb.cx(), thumb.cy());
            c.press(R, x, y);
            c.pointer(x, y + 60.0);
            c.release(x, y + 60.0);
            c.pointer(2.0, 2.0);
            let menu = c.menu().unwrap();
            let (view, at) = (menu.option_viewport(), menu.scroll());
            let first = (0..60).find(|&i| menu.row_rect(i).y >= view.y).unwrap();
            assert!(first > 0 && menu.hover.is_none());
            assert_eq!(key(&mut c, k.clone()), Outcome::Redraw);
            place(&mut c);
            let menu = c.menu().unwrap();
            assert_eq!(menu.hover, Some(first), "{what} {k:?}");
            assert_eq!(menu.scroll(), at, "{what} {k:?}: the list does not jump");
        }
        // The row of the text in the field, while it is in view.
        let mut c = make();
        c.set_text("font 3");
        c.open(R);
        place(&mut c);
        let (_, thumb) = c.menu().unwrap().scrollbar().unwrap();
        c.pointer(thumb.cx(), thumb.cy());
        assert_eq!(c.highlighted(), None);
        key(&mut c, KeyName::Down);
        assert_eq!(c.highlighted(), Some(3), "{what}");
    }
}

#[test]
fn up_after_the_pointer_only_crossed_the_bar_goes_on_where_the_list_is() {
    let cross = |text: &str| {
        let mut c = ComboBox::new((0..60).map(|i| format!("Font {i}")));
        c.set_text(text);
        c.open(R);
        place(&mut c);
        let (_, thumb) = c.menu().unwrap().scrollbar().unwrap();
        c.pointer(thumb.cx(), thumb.cy());
        c.pointer(2.0, 2.0);
        assert_eq!((c.highlighted(), c.menu().unwrap().scroll()), (None, 0.0));
        assert_eq!(key(&mut c, KeyName::Up), Outcome::Redraw);
        c.highlighted()
    };
    assert_eq!(cross("Font 3"), Some(3), "the row of the text");
    assert_eq!(
        cross(""),
        Some(0),
        "the first in view, not the last of the list"
    );
}

#[test]
fn a_combo_wired_through_menu_route_pointer_drags_the_thumb_and_holds_over_off_the_list() {
    let many: Vec<String> = (0..60).map(|i| format!("Font {i}")).collect();
    let mut c = ComboBox::new(many);
    c.open(R);
    place(&mut c);
    let (_, thumb) = c.menu().unwrap().scrollbar().expect("60 rows scroll");
    let (x, y) = (thumb.cx(), thumb.cy());
    // Hovering the bar through `menu_mut().route_pointer` lights no row under it.
    let hover = c.menu_mut().unwrap().route_pointer(x, y);
    assert!(hover.over && hover.changed);
    assert_eq!(c.menu().unwrap().hover, None);
    // Pressing the thumb through `ComboBox::press`, then dragging through `Menu::route_pointer`.
    assert_eq!(c.press(R, x, y), Outcome::Redraw);
    let dragged = c.menu_mut().unwrap().route_pointer(x, y + 60.0);
    assert!(dragged.over && dragged.changed);
    let scrolled = c.menu().unwrap().scroll();
    assert!(scrolled > 0.0, "thumb drag scrolled the list");
    assert_eq!(c.menu().unwrap().hover, None);
    // Off the menu while held: `over` stays true and dragging keeps scrolling.
    let off = c.menu_mut().unwrap().route_pointer(2.0, y + 100.0);
    assert!(off.over && off.changed);
    assert!(c.menu().unwrap().scroll() > scrolled);
    assert_eq!(c.menu().unwrap().hover, None);
    assert_eq!(c.release(2.0, y + 100.0), Outcome::Redraw);
    assert!(!c.menu().unwrap().bar_held());
}

#[test]
fn typing_while_the_bar_is_held_keeps_the_press_the_bars_across_rebuild_and_close() {
    for typed in ["f", "zzz"] {
        let many: Vec<String> = (0..60).map(|i| format!("Font {i}")).collect();
        let mut c = ComboBox::new(many);
        c.open(R);
        place(&mut c);
        let (_, thumb) = c.menu().unwrap().scrollbar().unwrap();
        let (x, y) = (thumb.cx(), thumb.cy());
        assert_eq!(c.press(R, x, y), Outcome::Redraw);
        assert!(c.pointer(x, y + 40.0));
        // Typing rebuilds ("f") or closes ("zzz") the list while the left button is still down.
        let ch = typed.chars().next().unwrap();
        assert_eq!(
            c.key(R, &KeyName::Char(ch), Mods::default(), Some(typed), false),
            Outcome::Edited(true)
        );
        if c.is_open() {
            place(&mut c);
            let row = c.menu().unwrap().row_rect(2);
            c.pointer(row.cx(), row.cy());
            assert_eq!(c.menu().unwrap().hover, None, "no row lights ({typed})");
            let off = c.menu_mut().unwrap().route_pointer(2.0, 2.0);
            assert!(off.over, "press still belongs to the bar ({typed})");
        }
        // Release is still consumed by the bar (never `Unused`) and commits nothing.
        let rel = c.release(2.0, 2.0);
        assert_ne!(rel, Outcome::Unused, "release stays the bar's ({typed})");
        assert_ne!(rel, Outcome::Committed, "nothing committed ({typed})");
        assert_eq!(c.text(), typed);
        // A second release is no longer the bar's.
        assert_eq!(c.release(2.0, 2.0), Outcome::Unused);
    }
}

#[test]
fn enter_brings_a_suggestion_the_wheel_took_out_of_view_back_before_it_chooses_it() {
    for (key, mods) in [(KeyName::Enter, NONE), (KeyName::F(4), NONE)] {
        let mut c = ComboBox::new((0..60).map(|i| format!("Font {i}")).collect::<Vec<_>>());
        c.open(R);
        place(&mut c);
        c.key(R, &KeyName::Down, NONE, None, false);
        place(&mut c);
        let rect = c.menu().unwrap().rect();
        assert!(c.wheel(rect.cx(), rect.cy(), 400.0));
        assert_eq!(c.menu().unwrap().hover, Some(0));
        assert_eq!(c.key(R, &key, mods, None, false), Outcome::Redraw);
        assert!(c.is_open() && c.text().is_empty(), "{key:?}");
        place(&mut c);
        assert_eq!(c.menu().unwrap().scroll(), 0.0);
        assert_eq!(c.key(R, &key, mods, None, false), Outcome::Committed);
        assert_eq!(c.text(), "Font 0");
    }
}

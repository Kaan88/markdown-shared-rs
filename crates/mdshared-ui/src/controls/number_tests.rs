//! Tests for [`crate::controls::number`]: nonsense made sane, decimals, reading typed text,
//! commits and reverts, steps on the grid checked against whole-number arithmetic and a
//! pseudo-random run, the keys, the wheel, the buttons, and the drawing in light and dark.
//!
//! The sheet: `cargo test -p mdshared-ui number_sheet -- --ignored` writes
//! `target/specimen/number.png` and `number-150.png`.

use super::*;
use crate::controls::button::high_contrast;
use crate::controls::field::error_ink;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const R: Rect = Rect::new(10.0, 10.0, 160.0, HEIGHT);
const NONE: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
    control: false,
};

fn key(f: &mut NumberField, k: KeyName) -> Outcome {
    f.key(&k, NONE, None, false, false)
}

fn typed(f: &mut NumberField, text: &str) {
    f.field_mut().set_text(text);
}

#[test]
fn nonsense_in_the_constructor_is_made_sane() {
    let f = NumberField::new(f64::NAN, f64::INFINITY, -1.0, f64::NAN);
    assert_eq!(
        (f.min(), f.max(), f.step(), f.value()),
        (0.0, f64::MAX, 1.0, 0.0)
    );
    let f = NumberField::new(10.0, 0.0, 0.0, 50.0);
    assert_eq!(
        (f.min(), f.max(), f.step(), f.value()),
        (0.0, 10.0, 1.0, 10.0)
    );
    assert_eq!(f.text(), "10");
    let f = NumberField::new(0.0, 1.0, 0.25, 0.3);
    assert_eq!(f.decimal_places(), 2);
    assert_eq!(f.text(), "0.30");
    let mut f = NumberField::new(0.0, 1.0, 1e-9, 0.0);
    assert_eq!(f.decimal_places(), MAX_DECIMALS);
    assert_eq!(
        f.step_by(Step::More),
        Outcome::Changed(1e-6),
        "the finest step shows"
    );
    assert_eq!(f.field().text(), "0.000001");
    let f = NumberField::new(-5.0, 5.0, 1.0, -0.2);
    assert_eq!(f.text(), "0", "no minus before a rounded zero");
    let f = NumberField::new(0.0, 10.0, 1.0, 3.0)
        .decimals(200)
        .page_steps(0);
    assert_eq!(f.decimal_places(), MAX_DECIMALS);
    assert_eq!(f.text(), "3.000000");
}

#[test]
fn whole_number_fields_round_and_decimal_fields_keep_their_places() {
    let mut f = NumberField::new(0.0, 100.0, 1.0, 0.0);
    typed(&mut f, "41.6");
    assert_eq!(f.commit(), Outcome::Changed(42.0));
    assert_eq!(f.text(), "42");
    let mut g = NumberField::new(0.0, 1.0, 0.1, 0.0);
    typed(&mut g, "0.25");
    assert_eq!(g.commit(), Outcome::Changed(0.3));
    assert_eq!(g.text(), "0.3");
    assert!(!g.set_value(f64::NAN));
    assert!(g.set_value(7.0));
    assert_eq!((g.value(), g.text()), (1.0, "1.0"));
}

#[test]
fn typed_text_is_read_with_signs_spaces_and_a_comma_point() {
    let f = NumberField::new(-100.0, 100.0, 0.5, 0.0);
    assert_eq!(f.parse(" 12.5 "), Some(12.5));
    assert_eq!(f.parse("+3"), Some(3.0));
    assert_eq!(f.parse("\u{2212}4"), Some(-4.0));
    assert_eq!(f.parse("2,5"), Some(2.5));
    assert_eq!(f.parse("1e1"), Some(10.0));
    assert_eq!(f.parse("1e9"), Some(100.0), "clamped");
    for bad in [
        "+-5", "++5", "", " ", "abc", "1.2.3", "inf", "NaN", "infinity", "-", "1,000.5x", "1e999",
    ] {
        assert_eq!(f.parse(bad), None, "{bad:?}");
    }
}

#[test]
fn invalid_text_reverts_on_enter_and_on_blur() {
    let mut f = NumberField::new(0.0, 10.0, 1.0, 4.0);
    typed(&mut f, "four");
    assert_eq!(key(&mut f, KeyName::Enter), Outcome::Reverted);
    assert_eq!((f.value(), f.text()), (4.0, "4"));
    typed(&mut f, "");
    assert_eq!(f.commit(), Outcome::Reverted);
    assert_eq!(f.text(), "4");
    assert_eq!(
        f.commit(),
        Outcome::Same,
        "nothing typed, nothing to commit"
    );
    typed(&mut f, "04");
    assert_eq!(f.commit(), Outcome::Same, "the same value in another form");
    assert_eq!(f.text(), "4");
}

#[test]
fn escape_puts_typed_text_back_and_is_the_callers_otherwise() {
    let mut f = NumberField::new(0.0, 10.0, 1.0, 4.0);
    assert_eq!(key(&mut f, KeyName::Escape), Outcome::Unused);
    typed(&mut f, "9");
    assert_eq!(
        f.key(&KeyName::Escape, NONE, None, false, true),
        Outcome::Unused,
        "a held Escape does not act"
    );
    assert_eq!(key(&mut f, KeyName::Escape), Outcome::Reverted);
    assert_eq!((f.value(), f.text()), (4.0, "4"));
    assert_eq!(f.revert(), Outcome::Same);
}

#[test]
fn arrows_and_pages_step_and_stop_at_the_ends() {
    let mut f = NumberField::new(0.0, 25.0, 1.0, 5.0).page_steps(10);
    assert_eq!(key(&mut f, KeyName::Up), Outcome::Changed(6.0));
    assert_eq!(key(&mut f, KeyName::Down), Outcome::Changed(5.0));
    assert_eq!(key(&mut f, KeyName::PageUp), Outcome::Changed(15.0));
    assert_eq!(key(&mut f, KeyName::PageUp), Outcome::Changed(25.0));
    assert_eq!(key(&mut f, KeyName::Up), Outcome::Same);
    assert_eq!(key(&mut f, KeyName::PageDown), Outcome::Changed(15.0));
    assert_eq!(f.step_by(Step::Min), Outcome::Changed(0.0));
    assert_eq!(key(&mut f, KeyName::Down), Outcome::Same);
    assert_eq!(f.step_by(Step::Max), Outcome::Changed(25.0));
    // With Ctrl, Alt or the Mac's Control the arrows are the caller's.
    let ctrl = Mods { ctrl: true, ..NONE };
    assert_eq!(
        f.key(&KeyName::Down, ctrl, None, false, false),
        Outcome::Unused
    );
    assert_eq!(
        f.key(&KeyName::Tab, NONE, None, false, false),
        Outcome::Unused
    );
    // A held arrow keeps stepping.
    assert_eq!(
        f.key(&KeyName::Down, NONE, None, false, true),
        Outcome::Changed(24.0)
    );
}

#[test]
fn a_step_starts_from_typed_text_and_lands_on_the_grid() {
    let mut f = NumberField::new(0.0, 100.0, 5.0, 0.0);
    typed(&mut f, "7");
    assert_eq!(key(&mut f, KeyName::Up), Outcome::Changed(10.0));
    typed(&mut f, "7");
    assert_eq!(key(&mut f, KeyName::Down), Outcome::Changed(5.0));
    typed(&mut f, "nonsense");
    assert_eq!(
        key(&mut f, KeyName::Up),
        Outcome::Changed(10.0),
        "from the value"
    );
    // Float noise: 0.1 steps reach 0.3 exactly and keep their text short.
    let mut g = NumberField::new(0.0, 1.0, 0.1, 0.0);
    for _ in 0..3 {
        key(&mut g, KeyName::Up);
    }
    assert_eq!((g.value(), g.text()), (0.3, "0.3"));
}

#[test]
fn steps_agree_with_whole_number_arithmetic_under_pseudo_random_input() {
    // Values are hundredths: min -300, max 700, step 25 (0.25), page 4 steps.
    let mut f = NumberField::new(-3.0, 7.0, 0.25, 0.0).page_steps(4);
    let mut model: i64 = 0;
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    for _ in 0..4000 {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let r = (seed >> 33) as u32;
        let (step, d): (Step, i64) = match r % 6 {
            0 => (Step::More, 25),
            1 => (Step::Less, -25),
            2 => (Step::PageMore, 100),
            3 => (Step::PageLess, -100),
            4 => {
                // Typed text off the grid; the next step snaps to the grid in its direction.
                let t = (r / 7 % 1100) as i64 - 350;
                f.field_mut().set_text(&format!("{}", t as f64 / 100.0));
                model = t.clamp(-300, 700);
                continue;
            }
            _ => (Step::More, 25),
        };
        let snapped = if d > 0 {
            (model + 300).div_euclid(25) * 25 - 300 + d
        } else {
            -((-(model + 300)).div_euclid(25) * 25) - 300 + d
        };
        model = snapped.clamp(-300, 700);
        f.step_by(step);
        assert_eq!((f.value() * 100.0).round() as i64, model);
        assert_eq!(f.text(), f.format(model as f64 / 100.0));
    }
}

#[test]
fn the_wheel_steps_at_least_once_a_notch() {
    let mut f = NumberField::new(0.0, 10.0, 1.0, 5.0);
    assert_eq!(f.wheel(0.3), Outcome::Changed(6.0));
    assert_eq!(f.wheel(-2.0), Outcome::Changed(4.0));
    for n in [0.0, f32::NAN, f32::INFINITY] {
        assert_eq!(f.wheel(n), Outcome::Unused);
    }
    assert_eq!(f.wheel(100.0), Outcome::Changed(10.0));
    assert_eq!(f.wheel(1.0), Outcome::Same);
}

#[test]
fn editing_keys_go_to_the_text_and_wait_for_a_commit() {
    let mut f = NumberField::new(0.0, 100.0, 1.0, 5.0);
    assert_eq!(
        f.key(&KeyName::Char('7'), NONE, Some("7"), false, false),
        Outcome::Edited(true)
    );
    assert_eq!(f.text(), "57");
    assert_eq!(f.value(), 5.0);
    assert!(!f.is_committed());
    assert_eq!(key(&mut f, KeyName::Left), Outcome::Edited(false));
    assert_eq!(key(&mut f, KeyName::Enter), Outcome::Changed(57.0));
    assert!(f.is_committed());
    assert_eq!(
        f.key(&KeyName::Enter, NONE, None, false, true),
        Outcome::Unused,
        "nothing typed: Enter is the caller's"
    );
    f.field_mut().set_text("9");
    assert_eq!(
        f.key(&KeyName::Enter, NONE, None, false, true),
        Outcome::Unused,
        "a held Enter does not act"
    );
}

#[test]
fn the_button_column_splits_in_two_and_presses_step_and_hold() {
    let mut f = NumberField::new(0.0, 10.0, 1.0, 5.0);
    let col = f.buttons_rect(R);
    assert_eq!(col, Rect::new(R.right() - BUTTONS_W, R.y, BUTTONS_W, R.h));
    let (up, down) = (f.up_rect(R), f.down_rect(R));
    assert_eq!(up.h + down.h, R.h);
    assert_eq!(up.bottom(), down.y);
    assert!(f.text_rect(R).right() <= col.x);
    assert_eq!(f.hit(R, up.cx(), up.cy()), Hit::Up);
    assert_eq!(f.hit(R, down.cx(), down.cy()), Hit::Down);
    assert_eq!(f.hit(R, R.x + 20.0, R.cy()), Hit::Text);
    assert_eq!(f.hit(R, 0.0, 0.0), Hit::Outside);
    assert_eq!(
        f.hit(Rect::new(f32::NAN, 0.0, 9.0, 9.0), 1.0, 1.0),
        Hit::Outside
    );
    assert_eq!(
        f.press(R, up.cx(), up.cy()),
        (Hit::Up, Outcome::Changed(6.0))
    );
    assert_eq!(f.held(), Hit::Up);
    assert!(f.release());
    assert!(!f.release());
    assert_eq!(
        f.press(R, down.cx(), down.cy()),
        (Hit::Down, Outcome::Changed(5.0))
    );
    assert!(f.cancel_press());
    assert_eq!(f.held(), Hit::Outside);
    assert_eq!(f.press(R, R.x + 20.0, R.cy()), (Hit::Text, Outcome::Unused));
    assert_eq!(f.held(), Hit::Outside);
    // A zero-size or narrow rectangle gives empty, not negative, parts.
    let tiny = Rect::new(0.0, 0.0, 10.0, 0.0);
    assert!(f.buttons_rect(tiny).w <= 10.0 && f.text_rect(tiny).w == 0.0);
}

#[test]
fn the_input_area_leaves_out_the_buttons() {
    let f = NumberField::new(0.0, 10.0, 1.0, 5.0);
    let a = f.input_area(R, 1.5);
    assert_eq!(a.text().area, f.text_rect(R));
    assert_eq!(a.frame().right(), f.buttons_rect(R).x);
    assert!(!a.contains((f.up_rect(R).cx(), f.up_rect(R).cy())));
    assert!(a.contains((R.x + 2.0, R.cy())));
    assert!(
        !f.input_area(Rect::new(f32::NAN, 0.0, 9.0, 9.0), 1.0)
            .contains((1.0, 1.0))
    );
}

#[test]
fn an_error_adds_its_band() {
    let mut f = NumberField::new(0.0, 10.0, 1.0, 5.0);
    assert_eq!(f.height(), HEIGHT);
    assert_eq!(f.damage_rect(R), Some(R));
    f.set_error("Too many");
    assert_eq!(f.error(), Some("Too many"));
    assert_eq!(f.height(), HEIGHT + ERROR_H);
    assert_eq!(f.damage_rect(R).unwrap().h, R.h + ERROR_H);
    f.clear_error();
    assert_eq!(f.height(), HEIGHT);
    assert_eq!(f.damage_rect(Rect::new(0.0, 0.0, 0.0, 5.0)), None);
}

fn paint(pal: &Palette, f: &mut NumberField, look: Look, scale: f32) -> Bitmap {
    let mut bmp = Bitmap::new((200.0 * scale) as u32, (70.0 * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.fill(Rect::new(0.0, 0.0, 200.0, 70.0), pal.page);
    draw(&mut p, pal, R, f, look, true);
    bmp
}

fn at(bmp: &Bitmap, x: f32, y: f32, scale: f32) -> [u8; 3] {
    let (x, y) = ((x * scale) as usize, (y * scale) as usize);
    let o = (y * bmp.width as usize + x) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

fn has(bmp: &Bitmap, c: [u8; 3], area: Rect, scale: f32) -> bool {
    let mut y = area.y;
    while y < area.bottom() {
        let mut x = area.x;
        while x < area.right() {
            if at(bmp, x, y, scale) == c {
                return true;
            }
            x += 1.0 / scale;
        }
        y += 1.0 / scale;
    }
    false
}

#[test]
fn the_frame_shows_focus_error_and_rest_in_light_and_dark() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let mut f = NumberField::new(0.0, 10.0, 1.0, 5.0);
            let rest = paint(pal, &mut f, Look::default(), scale);
            assert_eq!(at(&rest, R.x + 40.0, R.y + 4.0, scale), pal.field);
            assert_eq!(
                at(&rest, 2.0, 2.0, scale),
                pal.page,
                "nothing outside the box"
            );
            let focus = paint(
                pal,
                &mut f,
                Look {
                    focused: true,
                    ..Look::default()
                },
                scale,
            );
            // The glow inside the bottom edge is a quarter of the accent: not the field, and
            // not the accent either (the straight bar is gone).
            let glow = at(&focus, R.cx(), R.bottom() - 2.0, scale);
            assert_ne!(glow, pal.accent);
            assert_ne!(glow, pal.field);
            assert_eq!(at(&rest, R.cx(), R.bottom() - 2.0, scale), pal.field);
            f.set_error("Too many");
            let err = paint(pal, &mut f, Look::default(), scale);
            let ink = error_ink(pal, high_contrast(pal, false));
            assert!(has(&err, ink, Rect::new(R.x, R.y, R.w, 2.0), scale), "edge");
            assert!(
                has(
                    &err,
                    ink,
                    Rect::new(R.x, R.bottom() + 2.0, 40.0, 14.0),
                    scale
                ),
                "message"
            );
        }
    }
}

#[test]
fn the_buttons_show_hover_and_hold_and_go_faint_at_their_end() {
    for pal in [&LIGHT, &DARK] {
        let mut f = NumberField::new(0.0, 10.0, 1.0, 5.0);
        let up = f.up_rect(R);
        let probe = Rect::new(up.x + 4.0, up.y + 4.0, 3.0, 3.0);
        let rest = paint(pal, &mut f, Look::default(), 1.0);
        assert!(!has(&rest, pal.hover, probe, 1.0));
        let hover = paint(
            pal,
            &mut f,
            Look {
                hovered: Hit::Up,
                ..Look::default()
            },
            1.0,
        );
        assert!(has(&hover, pal.hover, probe, 1.0));
        f.press(R, up.cx(), up.cy());
        let held = paint(pal, &mut f, Look::default(), 1.0);
        assert!(has(&held, pal.press, probe, 1.0));
        f.release();
        // At the greatest the up chevron is faint and takes no hover.
        f.step_by(Step::Max);
        let end = paint(
            pal,
            &mut f,
            Look {
                hovered: Hit::Up,
                ..Look::default()
            },
            1.0,
        );
        assert!(!has(&end, pal.hover, probe, 1.0));
        let ink = |b: &Bitmap, c| has(b, c, up, 1.0);
        assert!(!ink(&end, pal.text) && !ink(&end, pal.muted));
        // Disabled: no focus line, both chevrons faint.
        f.set_value(5.0);
        let off = paint(
            pal,
            &mut f,
            Look {
                disabled: true,
                focused: true,
                hovered: Hit::Down,
                high_contrast: false,
            },
            1.0,
        );
        assert_ne!(at(&off, R.cx(), R.bottom() - 2.0, 1.0), pal.accent);
        let down = f.down_rect(R);
        let probe = Rect::new(down.x + 4.0, down.bottom() - 6.0, 3.0, 3.0);
        assert!(!has(&off, pal.hover, probe, 1.0));
    }
}

#[test]
fn drawing_into_nonsense_paints_nothing() {
    let mut f = NumberField::new(0.0, 10.0, 1.0, 5.0);
    let mut bmp = Bitmap::new(40, 40);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    for r in [
        Rect::new(0.0, 0.0, 0.0, 10.0),
        Rect::new(f32::NAN, 0.0, 10.0, 10.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 10.0),
    ] {
        draw(&mut p, &LIGHT, r, &mut f, Look::default(), true);
    }
    assert!(bmp.pixels.iter().all(|&b| b == 0));
}

#[test]
fn the_blinking_draw_is_the_plain_draw_with_the_caret_shown() {
    let mut f = NumberField::new(0.0, 10.0, 1.0, 5.0);
    let look = Look {
        focused: true,
        ..Look::default()
    };
    let plain = paint(&LIGHT, &mut f, look, 1.0);
    let mut anim = Animator::new();
    anim.set_system_reduced(false);
    anim.begin_frame(std::time::Instant::now());
    let mut bmp = Bitmap::new(200, 70);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.fill(Rect::new(0.0, 0.0, 200.0, 70.0), LIGHT.page);
    draw_blinking(
        &mut p,
        &LIGHT,
        &mut anim,
        "n",
        Some(Duration::from_millis(530)),
        R,
        &mut f,
        look,
    );
    assert_eq!(bmp.pixels, plain.pixels);
}

#[test]
#[ignore]
fn number_sheet() {
    let (w, h) = (420.0, 200.0);
    for (scale, file) in [(1.0, "number.png"), (1.5, "number-150.png")] {
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (panel, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            let ox = panel as f32 * (w / 2.0);
            p.fill(Rect::new(ox, 0.0, w / 2.0, h), pal.page);
            let row = |i: usize| Rect::new(ox + 10.0, 10.0 + 46.0 * i as f32, 180.0, HEIGHT);
            let mut a = NumberField::new(0.0, 100.0, 1.0, 42.0);
            draw(&mut p, pal, row(0), &mut a, Look::default(), false);
            let mut b = NumberField::new(0.0, 1.0, 0.05, 0.35);
            let look = Look {
                focused: true,
                hovered: Hit::Up,
                ..Look::default()
            };
            draw(&mut p, pal, row(1), &mut b, look, true);
            let mut c = NumberField::new(0.0, 10.0, 1.0, 10.0);
            c.set_error("Ten at most");
            draw(&mut p, pal, row(2), &mut c, Look::default(), false);
            let mut d = NumberField::new(0.0, 10.0, 1.0, 3.0);
            let look = Look {
                disabled: true,
                ..Look::default()
            };
            draw(&mut p, pal, row(3), &mut d, look, false);
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}

#[test]
fn decimals_never_hide_a_step_and_round_the_asked_value_afresh() {
    let mut f = NumberField::new(0.0, 10.0, 0.5, 2.0).decimals(0);
    assert_eq!(f.decimal_places(), 1);
    assert_eq!(f.step_by(Step::Less), Outcome::Changed(1.5));
    let mut g = NumberField::new(0.0, 10.0, 0.25, 0.0).decimals(0);
    assert_eq!(g.step_by(Step::More), Outcome::Changed(0.25));
    let mut h = NumberField::new(0.5, 10.0, 1.0, 3.0);
    assert_eq!(h.decimal_places(), 1);
    assert_eq!(h.step_by(Step::Less), Outcome::Changed(2.5));
    let k = NumberField::new(0.0, 100.0, 1.0, 37.5).decimals(1);
    assert_eq!(k.text(), "37.5");
}

#[test]
fn large_values_still_step_and_an_open_end_has_no_limit() {
    let mut f = NumberField::new(0.0, 1e10, 0.01, 4999996.85);
    assert_eq!(f.step_by(Step::More), Outcome::Changed(4999996.86));
    f.set_value(9999993.7);
    assert_eq!(f.step_by(Step::More), Outcome::Changed(9999993.71));
    let mut g = NumberField::new(0.0, f64::INFINITY, 1.0, 5.0);
    assert_eq!(g.max(), f64::MAX);
    assert_eq!(g.step_by(Step::More), Outcome::Changed(6.0));
    let mut h = NumberField::new(f64::MIN, f64::MAX, 1.0, 5.0);
    assert_eq!(h.step_by(Step::More), Outcome::Changed(6.0));
    assert_eq!(h.step_by(Step::Less), Outcome::Changed(5.0));
    assert!(format!("{h:?}").contains("value: 5.0"));
}

#[test]
fn high_contrast_draws_the_resting_edge_in_the_line() {
    let mut f = NumberField::new(0.0, 10.0, 1.0, 5.0);
    for pal in [&LIGHT, &DARK] {
        let look = Look {
            high_contrast: true,
            ..Look::default()
        };
        let bmp = paint(pal, &mut f, look, 1.0);
        assert!(has(
            &bmp,
            pal.line,
            Rect::new(R.x + 20.0, R.y, 40.0, 2.0),
            1.0
        ));
    }
}

/// The frame, the focus line and the error under the box are the framed field's, pixel for
/// pixel: this drawing was written beside `controls::field::draw`, not through it, so this
/// holds the two together. The button column inside the frame (the divider, the fills and the
/// chevrons) is left out, and the text is empty in both.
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
                let (w, h) = ((180.0 * scale) as u32, (80.0 * scale) as u32);
                let mut gfx = Gfx::new();
                let (mut a, mut b) = (Bitmap::new(w, h), Bitmap::new(w, h));
                a.clear(pal.page);
                b.clear(pal.page);
                let mut number = NumberField::new(0.0, 10.0, 1.0, 5.0);
                typed(&mut number, "");
                let mut plain = FramedField::new();
                if error {
                    number.set_error("Out of range");
                    plain.set_error("Out of range");
                }
                draw(
                    &mut Painter::new(&mut a, &mut gfx, scale),
                    &pal,
                    R,
                    &mut number,
                    Look {
                        focused,
                        disabled,
                        hovered: Hit::Outside,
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
                let col = number.buttons_rect(R);
                let (x0, x1) = (
                    (col.x * scale).floor() as u32,
                    ((col.right() - 3.0) * scale).ceil() as u32,
                );
                let (y0, y1) = (
                    ((col.y + 3.0) * scale).floor() as u32,
                    ((col.bottom() - 3.0) * scale).ceil() as u32,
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

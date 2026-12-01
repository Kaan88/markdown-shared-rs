//! Tests of the token field. The sheet is `cargo test -p mdshared-ui tokenfield_sheet --
//! --ignored`, which writes `target/specimen/tokenfield.png` and `tokenfield-150.png`.

use super::*;
use crate::gfx::{Gfx, Rgb};
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const NO: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
    control: false,
};
const SHIFT: Mods = Mods { shift: true, ..NO };
const CTRL: Mods = Mods { ctrl: true, ..NO };
const PALETTES: [Palette; 4] = [LIGHT, DARK, HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK];
const FRAME: Rect = Rect::new(10.0, 10.0, 300.0, 32.0);

fn sample() -> TokenField {
    let mut tf = TokenField::new();
    for l in ["Ivo Petrak", "Ada Fernwood", "Hana Ito"] {
        assert!(tf.push(l));
    }
    tf
}

fn labels(tf: &TokenField) -> Vec<&str> {
    tf.tokens().collect()
}

fn typed(tf: &mut TokenField, s: &str) {
    for c in s.chars() {
        let t = c.to_string();
        tf.key(&KeyName::Char(c), NO, Some(&t), false);
    }
}

fn pixel(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let i = 4 * (y * bmp.width as usize + x);
    [bmp.pixels[i + 2], bmp.pixels[i + 1], bmp.pixels[i]]
}

/// Within a step of antialiasing: an edge pixel on a curve may blend a little.
fn near(a: Rgb, b: Rgb) -> bool {
    a.into_iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 4)
}

#[test]
fn backspace_at_the_start_selects_the_last_token_and_a_second_backspace_removes_it() {
    let mut tf = sample();
    assert_eq!(tf.key(&KeyName::Backspace, NO, None, false), Outcome::Moved);
    assert_eq!(tf.focused_token(), Some(2));
    assert_eq!(
        tf.key(&KeyName::Backspace, NO, None, false),
        Outcome::Removed(2, "Hana Ito".into())
    );
    assert_eq!(labels(&tf), ["Ivo Petrak", "Ada Fernwood"]);
    assert_eq!(tf.focused_token(), None);
    // With text, Backspace deletes text until the caret reaches the start.
    typed(&mut tf, "ha");
    assert_eq!(
        tf.key(&KeyName::Backspace, NO, None, false),
        Outcome::Edited(true)
    );
    assert_eq!(
        tf.key(&KeyName::Backspace, NO, None, false),
        Outcome::Edited(true)
    );
    assert_eq!(tf.key(&KeyName::Backspace, NO, None, false), Outcome::Moved);
    assert_eq!(tf.focused_token(), Some(1));
}

#[test]
fn left_and_right_walk_the_tokens_and_the_caret_in_order() {
    let mut tf = sample();
    typed(&mut tf, "x");
    // The caret is after "x": Left first moves it in the text.
    assert_eq!(
        tf.key(&KeyName::Left, NO, None, false),
        Outcome::Edited(false)
    );
    assert_eq!(tf.focused_token(), None);
    for want in [2, 1, 0] {
        assert_eq!(tf.key(&KeyName::Left, NO, None, false), Outcome::Moved);
        assert_eq!(tf.focused_token(), Some(want));
    }
    assert_eq!(
        tf.key(&KeyName::Left, NO, None, false),
        Outcome::Edited(false)
    );
    assert_eq!(tf.focused_token(), Some(0));
    for want in [Some(1), Some(2), None] {
        assert_eq!(tf.key(&KeyName::Right, NO, None, false), Outcome::Moved);
        assert_eq!(tf.focused_token(), want);
    }
    assert_eq!(tf.field().caret(), (0, 0), "back at the start of the text");
    // Shift+Left at the start selects nothing and stays in the text.
    tf.key(&KeyName::Left, SHIFT, None, false);
    assert_eq!(tf.focused_token(), None);
    // Home and End on a token.
    tf.key(&KeyName::Left, NO, None, false);
    tf.key(&KeyName::Home, NO, None, false);
    assert_eq!(tf.focused_token(), Some(0));
    tf.key(&KeyName::End, NO, None, false);
    assert_eq!(tf.focused_token(), None);
    assert_eq!(tf.field().caret(), (1, 1));
}

#[test]
fn delete_removes_the_focused_token_and_typing_returns_to_the_text() {
    let mut tf = sample();
    tf.focus_token(1);
    assert_eq!(
        tf.key(&KeyName::Delete, NO, None, false),
        Outcome::Removed(1, "Ada Fernwood".into())
    );
    assert_eq!(labels(&tf), ["Ivo Petrak", "Hana Ito"]);
    assert_eq!(tf.focused_token(), None);
    tf.focus_token(0);
    assert_eq!(
        tf.key(&KeyName::Char('q'), NO, Some("q"), false),
        Outcome::Edited(true)
    );
    assert_eq!((tf.focused_token(), tf.text()), (None, "q"));
    tf.focus_token(0);
    assert_eq!(tf.key(&KeyName::Escape, NO, None, false), Outcome::Moved);
    assert_eq!(tf.focused_token(), None);
    tf.focus_token(0);
    for k in [KeyName::Tab, KeyName::Enter, KeyName::Down, KeyName::F(4)] {
        assert_eq!(tf.key(&k, NO, None, false), Outcome::Unused);
        assert_eq!(tf.focused_token(), Some(0));
    }
    // An application shortcut on a token is the caller's and changes nothing.
    assert_eq!(
        tf.key(&KeyName::Char('s'), CTRL, None, false),
        Outcome::Unused
    );
    assert_eq!((tf.focused_token(), tf.field().caret()), (Some(0), (1, 1)));
    // Ctrl+Delete on a token removes it, as Delete does.
    assert_eq!(
        tf.key(&KeyName::Delete, CTRL, None, false),
        Outcome::Removed(0, "Ivo Petrak".into())
    );
    assert_eq!(tf.tokens().len(), 1);
}

#[test]
fn input_method_text_on_a_token_goes_to_the_end_of_the_text() {
    let mut tf = sample();
    typed(&mut tf, "ab");
    tf.focus_token(1);
    assert!(tf.set_preedit(crate::textfield::Preedit::new("k".into(), None)));
    assert_eq!(tf.focused_token(), None);
    assert_eq!(
        tf.key(&KeyName::Enter, NO, None, false),
        Outcome::Unused,
        "not while composing"
    );
    tf.set_preedit(None);
    tf.focus_token(0);
    assert!(tf.commit_ime("c"));
    assert_eq!((tf.focused_token(), tf.text()), (None, "abc"));
    // Backspace now deletes the committed text, not a token.
    assert_eq!(
        tf.key(&KeyName::Backspace, NO, None, false),
        Outcome::Edited(true)
    );
    assert_eq!(tf.tokens().len(), 3);
}

#[test]
fn enter_submits_text_and_commit_makes_it_a_token() {
    let mut tf = TokenField::new();
    assert_eq!(tf.key(&KeyName::Enter, NO, None, false), Outcome::Unused);
    typed(&mut tf, "   ");
    assert_eq!(tf.key(&KeyName::Enter, NO, None, false), Outcome::Unused);
    assert!(!tf.commit());
    typed(&mut tf, "ivo@example.com ");
    assert_eq!(tf.key(&KeyName::Enter, NO, None, false), Outcome::Submit);
    assert!(tf.commit());
    assert_eq!(labels(&tf), ["ivo@example.com"]);
    assert_eq!(tf.text(), "");
    assert!(!tf.push(""));
    assert!(tf.push(" a "));
    assert_eq!(labels(&tf), ["ivo@example.com", "a"]);
    // Keys on an empty field do nothing odd.
    let mut empty = TokenField::new();
    for k in [
        KeyName::Left,
        KeyName::Backspace,
        KeyName::Right,
        KeyName::Delete,
    ] {
        empty.key(&k, NO, None, false);
        assert_eq!(empty.focused_token(), None);
    }
}

#[test]
fn remove_and_focus_keep_the_keyboard_on_a_token_that_exists() {
    let mut tf = sample();
    assert!(!tf.focus_token(3));
    assert!(tf.focus_token(2));
    assert_eq!(tf.remove(0).as_deref(), Some("Ivo Petrak"));
    assert_eq!(tf.focused_token(), Some(1));
    assert_eq!(tf.remove(5), None);
    assert_eq!(tf.remove(1).as_deref(), Some("Hana Ito"));
    assert_eq!(tf.focused_token(), None);
    tf.focus_text();
    assert_eq!(tf.focused_token(), None);
}

#[test]
fn random_keys_never_leave_the_keyboard_on_a_missing_token() {
    let keys = [
        KeyName::Left,
        KeyName::Right,
        KeyName::Home,
        KeyName::End,
        KeyName::Backspace,
        KeyName::Delete,
        KeyName::Escape,
        KeyName::Enter,
        KeyName::Char('a'),
    ];
    let mut seed: u64 = 0x5eed;
    let mut tf = sample();
    for _ in 0..4000 {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let k = &keys[(seed >> 33) as usize % keys.len()];
        let before = tf.tokens().len();
        match tf.key(k, NO, Some("a"), false) {
            Outcome::Submit => {
                assert!(tf.commit());
            }
            Outcome::Removed(i, _) => assert!(i < before),
            _ => {}
        }
        if let Some(i) = tf.focused_token() {
            assert!(i < tf.tokens().len());
        }
        if tf.tokens().len() > 12 {
            tf = sample();
        }
    }
}

#[test]
fn layout_wraps_tokens_and_gives_the_text_the_rest_of_the_last_row() {
    // One row: three tokens and the text after them.
    let l = layout_widths(&[80.0, 90.0, 40.0], FRAME);
    assert_eq!(l.height, field::HEIGHT);
    assert_eq!(l.tokens[0], Rect::new(18.0, 14.0, 80.0, TOKEN_H));
    assert_eq!(l.tokens[1].x, 18.0 + 80.0 + GAP);
    assert_eq!(l.text.x, l.tokens[2].right() + GAP);
    assert_eq!(l.text.right(), FRAME.right() - PAD_X);
    // Checked against a second way: count the rows by summing widths row by row.
    let mut seed: u64 = 7;
    for _ in 0..300 {
        let n = (seed % 9) as usize;
        let widths: Vec<f32> = (0..n)
            .map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                20.0 + (seed >> 40) as f32 % 200.0
            })
            .collect();
        let l = layout_widths(&widths, FRAME);
        let room = FRAME.w - 2.0 * PAD_X;
        let (mut rows, mut used) = (0usize, 0.0f32);
        for &w in &widths {
            let w = w.min(room);
            if used > 0.0 && used + w > room {
                rows += 1;
                used = 0.0;
            }
            used += w + GAP;
        }
        if used > 0.0 && room - used < MIN_TEXT {
            rows += 1;
        }
        assert_eq!(
            l.height,
            2.0 * PAD_Y + (rows + 1) as f32 * TOKEN_H + rows as f32 * GAP
        );
        for (a, b) in l.tokens.iter().zip(l.tokens.iter().skip(1)) {
            assert!(b.y > a.y || b.x >= a.right() + GAP);
        }
        for t in &l.tokens {
            assert!(t.x >= FRAME.x + PAD_X && t.right() <= FRAME.right() - PAD_X + 0.01);
        }
        assert!(l.text.w >= MIN_TEXT || l.text.x == FRAME.x + PAD_X);
        assert_eq!(l.text.bottom() + PAD_Y, FRAME.y + l.height);
    }
}

#[test]
fn layout_takes_nonsense_without_panicking() {
    assert_eq!(
        layout_widths(&[], Rect::new(f32::NAN, 0.0, 10.0, 10.0)),
        Layout::default()
    );
    let l = layout_widths(&[f32::NAN, f32::INFINITY, -5.0], FRAME);
    assert!(l.tokens.iter().all(|t| t.w == 0.0));
    let l = layout_widths(&[50.0], Rect::new(0.0, 0.0, 0.0, 0.0));
    assert_eq!(l.tokens[0].w, 0.0);
    assert_eq!(l.text.w, 0.0);
    let tf = sample();
    assert_eq!(l.hit(&tf, FRAME, f32::NAN, f32::NAN), Hit::Nothing);
}

#[test]
fn the_pointer_focuses_a_token_and_removes_one_by_its_button() {
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(1, 1);
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let mut tf = sample().removable();
    assert!(tf.push("Lu"));
    let l = tf.layout(&mut p, Rect::new(10.0, 10.0, 600.0, 32.0));
    let frame = Rect::new(10.0, 10.0, 600.0, l.height);
    let t1 = l.tokens[1];
    assert_eq!(tf.press(&l, frame, t1.x + 4.0, t1.cy()), Hit::Token(1));
    assert_eq!(tf.focused_token(), Some(1));
    assert_eq!(tf.press(&l, frame, l.text.cx(), l.text.cy()), Hit::Text);
    assert_eq!(tf.focused_token(), None);
    assert_eq!(tf.press(&l, frame, 0.0, 0.0), Hit::Nothing);
    let b = Chip::new("x").removable().remove_rect(l.tokens[3]).unwrap();
    assert_eq!(tf.press(&l, frame, b.cx(), b.cy()), Hit::Remove(3));
    assert!(tf.remove_held(3));
    assert!(tf.cancel_press());
    assert_eq!(tf.release(&l, b.cx(), b.cy()), Outcome::Unused);
    tf.press(&l, frame, b.cx(), b.cy());
    assert_eq!(tf.release(&l, 0.0, 0.0), Outcome::Unused);
    tf.press(&l, frame, b.cx(), b.cy());
    assert_eq!(
        tf.release(&l, b.cx(), b.cy()),
        Outcome::Removed(3, "Lu".into())
    );
    assert_eq!(tf.tokens().len(), 3);
    // A plain field has no remove buttons; the same point is the token's body.
    let plain = sample();
    let l = plain.layout(&mut p, frame);
    let r = l.tokens[0];
    assert_eq!(l.hit(&plain, frame, r.right() - 3.0, r.cy()), Hit::Token(0));
    assert_eq!(
        l.input_area(Rect::new(f32::NAN, 0.0, 1.0, 1.0), 1.0)
            .frame(),
        Rect::default()
    );
    let mut stale = sample().removable();
    assert_eq!(
        stale.press(&Layout::default(), frame, f32::NAN, 1.0),
        Hit::Nothing
    );
    assert_eq!(stale.release(&Layout::default(), 1.0, 1.0), Outcome::Unused);
    let area = l.input_area(frame, 1.0);
    assert_eq!(area.frame(), frame);
    assert_eq!(area.text().area, l.text);
    // Widths: a removable token is wider by the chip's remove button.
    let rem = sample().removable();
    let lr = rem.layout(&mut p, frame);
    assert_eq!(lr.tokens[0].w - l.tokens[0].w, chip::REMOVE_W);
}

fn render(pal: &Palette, tf: &mut TokenField, look: Look, scale: f32) -> (Bitmap, Layout) {
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new((330.0 * scale) as u32, (60.0 * scale) as u32);
    bmp.clear(pal.page);
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    let l = tf.layout(&mut p, FRAME);
    let frame = Rect::new(FRAME.x, FRAME.y, FRAME.w, l.height);
    draw(&mut p, pal, frame, tf, &l, look, true);
    (bmp, l)
}

#[test]
fn the_focused_token_takes_the_on_fill_and_an_accent_edge_and_the_others_the_hover_fill() {
    for pal in PALETTES {
        let mut tf = TokenField::new();
        tf.push("A");
        tf.push("B");
        tf.focus_token(1);
        let focused = Look {
            focused: true,
            ..Look::default()
        };
        let (bmp, l) = render(&pal, &mut tf, focused, 1.0);
        let (a, b) = (l.tokens[0], l.tokens[1]);
        assert_eq!(
            pixel(&bmp, (a.x + a.h / 2.0) as usize, a.y as usize + 3),
            pal.hover
        );
        assert_eq!(
            pixel(&bmp, (b.x + b.h / 2.0) as usize, b.y as usize + 3),
            pal.on
        );
        assert!(near(pixel(&bmp, b.cx() as usize, b.y as usize), pal.accent));
        assert!(near(pixel(&bmp, a.cx() as usize, a.y as usize), pal.line));
        // Without the field's focus, or disabled, no token is drawn selected.
        for look in [
            Look::default(),
            Look {
                focused: true,
                disabled: true,
                ..Look::default()
            },
        ] {
            let (bmp, _) = render(&pal, &mut tf, look, 1.0);
            assert_eq!(
                pixel(&bmp, (b.x + b.h / 2.0) as usize, b.y as usize + 3),
                pal.hover
            );
        }
        // The frame is the field's; bare drops it and leaves the page.
        let (framed, _) = render(&pal, &mut tf, Look::default(), 1.0);
        assert_eq!(pixel(&framed, 200, 25), pal.field);
        let bare = Look {
            bare: true,
            ..Look::default()
        };
        let (bmp, _) = render(&pal, &mut tf, bare, 1.0);
        assert_eq!(pixel(&bmp, 200, 25), pal.page);
        assert_eq!(pixel(&bmp, 10, 25), pal.page);
    }
}

#[test]
fn the_placeholder_shows_only_without_tokens_and_a_bad_rectangle_draws_nothing() {
    let pal = LIGHT;
    let mut empty = TokenField::new().with_placeholder("To");
    assert_eq!(empty.placeholder(), "To");
    let (with_ph, _) = render(&pal, &mut empty, Look::default(), 1.0);
    let mut none = TokenField::new();
    let (without, _) = render(&pal, &mut none, Look::default(), 1.0);
    assert_ne!(with_ph.pixels, without.pixels);
    let mut one = TokenField::new().with_placeholder("To");
    one.push("A");
    let mut one_plain = TokenField::new();
    one_plain.push("A");
    assert_eq!(
        render(&pal, &mut one, Look::default(), 1.0).0.pixels,
        render(&pal, &mut one_plain, Look::default(), 1.0).0.pixels
    );
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(40, 40);
    bmp.clear(pal.page);
    let before = bmp.pixels.clone();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let l = one.layout(&mut p, FRAME);
    for r in [
        Rect::new(f32::NAN, 0.0, 10.0, 10.0),
        Rect::new(0.0, 0.0, 0.0, 10.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 10.0),
    ] {
        draw(&mut p, &pal, r, &mut one, &l, Look::default(), true);
    }
    assert_eq!(bmp.pixels, before);
}

/// The sheet: an address field with a token selected, one being typed, a removable field that
/// wraps with a hovered remove button, a bare one and an empty one with its placeholder, light
/// above dark, at scale 1 and 1.5. Writes `target/specimen/tokenfield.png` and
/// `tokenfield-150.png`.
#[test]
#[ignore]
fn tokenfield_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    for (scale, file) in [(1.0, "tokenfield.png"), (1.5, "tokenfield-150.png")] {
        let (w, h) = (420.0, 560.0);
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (k, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            let oy = k as f32 * h / 2.0;
            p.fill(Rect::new(0.0, oy, w, h / 2.0), pal.page);
            let mut y = oy + 12.0;
            let mut row = |p: &mut Painter, tf: &mut TokenField, look: Look| {
                let l = tf.layout(p, Rect::new(12.0, y, w - 24.0, 0.0));
                let frame = Rect::new(12.0, y, w - 24.0, l.height);
                draw(p, pal, frame, tf, &l, look, true);
                y += l.height + 12.0;
                l
            };
            let mut a = sample();
            a.focus_token(1);
            let focused = Look {
                focused: true,
                ..Look::default()
            };
            row(&mut p, &mut a, focused);
            let mut b = sample();
            typed(&mut b, "han");
            row(&mut p, &mut b, focused);
            let mut c = sample().removable();
            for l in ["Delia Marsh", "Team Handover", "robin@example.com"] {
                c.push(l);
            }
            row(
                &mut p,
                &mut c,
                Look {
                    hovered_remove: Some(4),
                    ..Look::default()
                },
            );
            let mut d = sample();
            row(
                &mut p,
                &mut d,
                Look {
                    bare: true,
                    ..Look::default()
                },
            );
            let mut e = TokenField::new().with_placeholder("Add recipients");
            row(&mut p, &mut e, Look::default());
        }
        bmp.write_png(&out.join(file)).unwrap();
    }
}

//! A secret that is shown for a moment ([`TextField::set_secret_shown`]): it draws and takes
//! the pointer as a plain field does, and still lets nothing of the value leave the field.

use super::*;
use crate::gfx::Gfx;
use crate::textfield::{ContextAction, EditLabels, FieldColors, FieldHit, Pointer};
use mdshared_text::Bitmap;
use std::time::Instant;

const KEY: &str = "ключ-ğü-key";

fn pair(text: &str) -> (TextField, TextField) {
    let mut plain = TextField::new();
    plain.set_text(text);
    let mut shown = TextField::new();
    shown.set_text(text);
    shown.set_secret(true);
    shown.set_secret_shown(true);
    (plain, shown)
}

/// Puts the selection from char `a` to char `c`.
fn select(f: &mut TextField, a: usize, c: usize) {
    let byte = |n: usize| {
        f.text
            .char_indices()
            .nth(n)
            .map_or(f.text.len(), |(b, _)| b)
    };
    let (a, c) = (byte(a), byte(c));
    f.anchor = a;
    f.caret = c;
}

fn colours() -> FieldColors {
    FieldColors {
        text: [20, 20, 20],
        placeholder: [150; 3],
        selection: [0, 100, 255],
        caret: [0; 3],
    }
}

fn pixels(f: &mut TextField, gfx: &mut Gfx, scale: f32) -> Vec<u8> {
    let mut bmp = Bitmap::new((300.0 * scale) as u32, (50.0 * scale) as u32);
    let mut p = Painter::new(&mut bmp, gfx, scale);
    p.fill(Rect::new(0.0, 0.0, 300.0, 50.0), [255; 3]);
    f.draw(
        &mut p,
        Rect::new(10.0, 8.0, 240.0, 28.0),
        Face::Ui,
        13.0,
        &colours(),
        "",
        true,
        true,
    );
    bmp.pixels
}

fn fixed_gfx() -> Gfx {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mdshared-text/testdata/fonts/fixed-regular.ttf");
    let fonts = mdshared_text::fixed_fonts(&[&file]).expect("the test font loads");
    Gfx::with_fonts(&fonts)
}

#[test]
fn a_shown_secret_draws_as_a_plain_field_with_the_same_text_caret_and_selection() {
    let mut gfx = Gfx::new();
    for scale in [1.0, 1.5] {
        let (mut plain, mut shown) = pair(KEY);
        for (a, c) in [(0, 0), (0, 4), (6, 12), (3, 3)] {
            select(&mut plain, a, c);
            select(&mut shown, a, c);
            assert_eq!(
                pixels(&mut plain, &mut gfx, scale),
                pixels(&mut shown, &mut gfx, scale),
                "selection {a}..{c} at {scale}"
            );
        }
    }
}

#[test]
fn a_hidden_secret_draws_dots_and_a_shown_one_does_not() {
    let mut gfx = Gfx::new();
    let (mut plain, mut shown) = pair(KEY);
    let shown_px = pixels(&mut shown, &mut gfx, 1.0);
    shown.set_secret_shown(false);
    let hidden_px = pixels(&mut shown, &mut gfx, 1.0);
    assert_ne!(shown_px, hidden_px);
    assert_eq!(shown_px, pixels(&mut plain, &mut gfx, 1.0));
    assert_eq!(shown.display().chars().count(), KEY.chars().count());
    assert!(shown.display().chars().all(|c| c == MASK));
}

#[test]
fn shown_composition_matches_plain_pixels_and_releases_its_temporary_text() {
    let mut gfx = fixed_gfx();
    let key = "Axé-key";
    let composition = "Bé";
    for scale in [1.0, 1.5] {
        let (mut plain, mut shown) = pair(key);
        select(&mut plain, 2, 4);
        select(&mut shown, 2, 4);
        let at_rest = pixels(&mut plain, &mut gfx, scale);
        let preedit = || Preedit::new(composition.into(), Some((0, 1)));
        plain.set_preedit(preedit());
        shown.set_preedit(preedit());
        let before = gfx.cached_layouts();
        let (shown_pixels, wipes) =
            crate::platform::secret_memory::audit::during(|| pixels(&mut shown, &mut gfx, scale));
        assert_eq!(gfx.cached_layouts(), before);
        assert_eq!(wipes.len(), 1);
        assert_eq!(wipes[0].range, 0..key.len() + composition.len());
        assert_eq!(shown_pixels, pixels(&mut plain, &mut gfx, scale));
        assert_ne!(shown_pixels, at_rest);

        let before = gfx.cached_layouts();
        let mut pointer = Pointer::new(Duration::from_millis(500), (2.0, 3.0));
        let at = (40.0, hit().area.cy());
        let now = Instant::now();
        assert!(pointer.press(&mut shown, &mut gfx, hit(), at, Mods::default(), now));
        assert_eq!(gfx.cached_layouts(), before);
    }
}

#[test]
fn masked_composition_and_selection_match_the_pixels_of_the_literal_mask() {
    let mut gfx = fixed_gfx();
    let key = "Axé-key";
    let (mut plain, mut secret) = pair(key);
    secret.set_secret_shown(false);
    let mask = MASK.to_string().repeat(key.chars().count());
    for scale in [1.0, 1.5] {
        plain.set_text(key);
        select(&mut plain, 2, 5);
        let revealed = pixels(&mut plain, &mut gfx, scale);
        plain.set_text(&mask);
        select(&mut plain, 2, 5);
        select(&mut secret, 2, 5);
        secret.set_preedit(Preedit::new("Bé".into(), Some((0, 1))));
        let masked = pixels(&mut secret, &mut gfx, scale);
        assert_eq!(masked, pixels(&mut plain, &mut gfx, scale));
        assert_ne!(masked, revealed);
    }
}

fn hit() -> FieldHit {
    FieldHit {
        area: Rect::new(12.0, 8.0, 240.0, 28.0),
        face: Face::Ui,
        size: 13.0,
        scale: 1.5,
    }
}

fn click_at(f: &mut TextField, gfx: &mut Gfx, x: f32, clicks: u32, shift: bool) {
    let mut pointer = Pointer::new(Duration::from_millis(500), (2.0, 3.0));
    let now = Instant::now();
    let at = (x, hit().area.cy());
    for _ in 0..clicks {
        pointer.press(
            f,
            gfx,
            hit(),
            at,
            Mods {
                shift,
                ..Mods::default()
            },
            now,
        );
        pointer.release();
    }
}

#[test]
fn a_shaped_click_and_a_double_click_on_a_shown_secret_land_as_on_a_plain_field() {
    let mut gfx = Gfx::new();
    if hit().line(KEY, &mut gfx, false).width <= 0.0 {
        return;
    }
    for x in [14.0, 40.0, 75.0, 120.0, 400.0] {
        for clicks in [1, 2] {
            let (mut plain, mut shown) = pair("ключ-ğü key one");
            click_at(&mut plain, &mut gfx, x, clicks, false);
            click_at(&mut shown, &mut gfx, x, clicks, false);
            assert_eq!(plain.caret(), shown.caret(), "x {x}, clicks {clicks}");
            assert_eq!(plain.selected_text(), shown.selected_text());
        }
    }
    // Hidden, the double click takes everything and the caret is on a dot.
    let (_, mut shown) = pair("ключ-ğü key one");
    shown.set_secret_shown(false);
    click_at(&mut shown, &mut gfx, 40.0, 2, false);
    assert_eq!(shown.selected_text(), "ключ-ğü key one");
}

#[test]
fn a_shown_secret_still_refuses_copy_and_cut_export_and_undo() {
    let (_, mut f) = pair(KEY);
    f.set_undo(true);
    f.select_all();
    assert_eq!(f.selection_for_export(), None);
    assert!(!f.apply_context_action(ContextAction::Copy));
    assert!(!f.apply_context_action(ContextAction::Cut));
    assert_eq!(f.text(), KEY);
    let menu = f.context_menu_labelled(&EditLabels::default());
    for item in &menu {
        if matches!(item.id, ContextAction::Cut | ContextAction::Copy) {
            assert!(!item.enabled);
        }
    }
    f.insert("x");
    f.insert("y");
    assert!(!f.can_undo() && !f.can_redo());
    assert!(f.replace_as_step("another"));
    assert_eq!(f.text(), "another");
    assert!(!f.can_undo());
    assert!(!format!("{f:?}").contains("another"));
}

#[test]
fn showing_and_hiding_leave_the_text_caret_and_selection_alone() {
    let (_, mut f) = pair(KEY);
    select(&mut f, 2, 6);
    let before = (f.text().to_owned(), f.caret());
    f.set_secret_shown(false);
    assert_eq!((f.text().to_owned(), f.caret()), before);
    f.set_secret_shown(true);
    assert_eq!((f.text().to_owned(), f.caret()), before);
    assert!(f.secret_shown() && f.is_secret());
    // Not secret any more: nothing is shown or hidden.
    f.set_secret(false);
    assert!(!f.secret_shown());
    assert_eq!(f.display(), KEY);
}

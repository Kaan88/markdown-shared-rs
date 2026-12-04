//! Tests of the combo box's suggestions with a muted secondary value, the check on the current
//! row, the flip above the field, high contrast, `choose` and the undoable commit. None reads a
//! font's widths; drawing is compared with the drop-down's own list, pixel for pixel, or by
//! the palette's colours at a row's edge.
//!
//! The sheet: `cargo test -p mdshared-ui combo_details_sheet -- --ignored` writes
//! `target/specimen/m3a-combo-*.png`.

use super::*;
use crate::dropdown::Dropdown;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use crate::tokens::Tokens;
use mdshared_text::Bitmap;

const FIELD: Rect = Rect::new(20.0, 20.0, 230.0, HEIGHT);
const AREA: Rect = Rect::new(0.0, 0.0, 420.0, 300.0);
const NONE: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
    control: false,
};

fn models() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Fable 5.1", "claude-fable-5-1"),
        ("Opus 5.5", "claude-opus-5-5"),
        ("Sonnet 5.5", "claude-sonnet-5-5"),
        ("Haiku 5.5", "claude-haiku-5-5"),
        ("Claude Code default", "default"),
    ]
}

fn combo() -> ComboBox {
    ComboBox::default().with_details(models()).with_check(true)
}

fn typed(c: &mut ComboBox, text: &str) {
    for ch in text.chars() {
        let s = ch.to_string();
        c.key(FIELD, &KeyName::Char(ch), NONE, Some(&s), false);
    }
}

fn draw_list(c: &mut ComboBox, pal: &Palette, scale: f32, area: Rect) -> Bitmap {
    let mut bmp = Bitmap::new((area.w * scale) as u32, (area.h * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.fill(area, pal.page);
    draw_combo_menu(&mut p, pal, c, area);
    bmp
}

fn same(a: &Bitmap, b: &Bitmap) -> bool {
    (a.width, a.height) == (b.width, b.height) && a.pixels == b.pixels
}

fn pixel(b: &Bitmap, x: f32, y: f32) -> [u8; 3] {
    let i = (y as usize * b.width as usize + x as usize) * 4;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

#[test]
fn titles_and_details_are_kept_apart_and_a_plain_combo_has_no_details() {
    let c = combo();
    assert_eq!(c.suggestions()[2], "Sonnet 5.5");
    assert_eq!(c.detail(2), "claude-sonnet-5-5");
    assert_eq!(c.value(2), Some("claude-sonnet-5-5"));
    assert_eq!(c.value(4), Some("default"));
    assert_eq!(c.value(9), None);
    assert_eq!(c.detail(9), "");
    let plain = ComboBox::new(["A", "B"]);
    assert_eq!((plain.detail(0), plain.value(1)), ("", Some("B")));
    let mut c = combo();
    c.set_suggestions(["x", "y"]);
    assert_eq!(
        (c.detail(0), c.value(0)),
        ("", Some("x")),
        "details go with the old list"
    );
}

#[test]
fn a_pair_with_an_empty_title_is_left_out_and_an_empty_detail_is_a_title_only_row() {
    let c = ComboBox::default().with_details([("", "orphan"), ("Auto", ""), ("Model", "id-1")]);
    assert_eq!(c.suggestions(), &["Auto".to_owned(), "Model".to_owned()]);
    assert_eq!(
        c.value(0),
        Some("Auto"),
        "no detail: the title is the value"
    );
    assert_eq!(c.value(1), Some("id-1"));
}

#[test]
fn the_text_is_matched_against_the_title_and_the_detail() {
    let c = combo();
    assert_eq!(c.matches("sonnet"), vec![2], "the title, or the detail");
    assert_eq!(c.matches("5-5"), vec![1, 2, 3], "only in the details");
    assert_eq!(
        c.matches("CLAUDE"),
        vec![0, 1, 2, 3, 4],
        "'Claude Code default' in the title"
    );
    assert_eq!(c.matches("claude-o"), vec![1]);
    assert!(c.matches("gpt").is_empty());
    // A row whose title or detail begins with the text comes before one that only contains it.
    assert_eq!(c.matches("claude-s"), vec![2]);
    assert_eq!(
        c.matches("defa"),
        vec![4],
        "the detail 'default' begins with it"
    );
    let two = ComboBox::default().with_details([("Alpha", "x-beta"), ("Beta", "x-alpha")]);
    assert_eq!(
        two.matches("beta"),
        vec![1, 0],
        "the title that begins with it first"
    );
}

#[test]
fn typing_filters_by_both_and_opens_the_list_on_the_matches() {
    let mut c = combo();
    typed(&mut c, "opus");
    assert_eq!(c.shown(), &[1]);
    let mut c = combo();
    typed(&mut c, "haiku-5");
    assert_eq!(c.shown(), &[3]);
}

#[test]
fn choosing_puts_the_detail_in_the_field_and_a_row_without_one_its_title() {
    let mut c = combo();
    assert_eq!(c.choose(2), Outcome::Committed);
    assert_eq!(c.text(), "claude-sonnet-5-5");
    let mut c = ComboBox::default().with_details([("Auto", ""), ("Model", "id-1")]);
    c.choose(0);
    assert_eq!(c.text(), "Auto");
}

#[test]
fn enter_on_a_lit_row_puts_its_detail_in_the_field() {
    let mut c = combo();
    c.open(FIELD);
    c.key(FIELD, &KeyName::Down, NONE, None, false);
    c.key(FIELD, &KeyName::Down, NONE, None, false);
    assert_eq!(
        c.key(FIELD, &KeyName::Enter, NONE, None, false),
        Outcome::Committed
    );
    assert_eq!(c.text(), "claude-opus-5-5");
    assert_eq!(c.take_chosen(), Some(1));
    assert_eq!(c.take_chosen(), None, "taken once");
}

#[test]
fn choose_works_closed_open_and_for_a_row_the_filter_hides_and_refuses_one_out_of_range() {
    let mut c = combo();
    assert_eq!(c.choose(0), Outcome::Committed);
    assert_eq!(c.text(), "claude-fable-5-1");
    typed(&mut c, "-");
    c.set_text("opus");
    c.open(FIELD);
    assert!(c.is_open());
    assert!(!c.shown().contains(&3));
    assert_eq!(c.choose(3), Outcome::Committed);
    assert_eq!(c.text(), "claude-haiku-5-5");
    assert!(!c.is_open(), "choosing closes the list");
    let before = c.text().to_owned();
    assert_eq!(c.choose(99), Outcome::None);
    assert_eq!(c.text(), before);
    assert_eq!(ComboBox::default().choose(0), Outcome::None);
}

#[test]
fn opening_on_a_text_that_is_a_value_shows_every_row_with_that_one_lit() {
    let mut c = combo();
    c.set_text("claude-opus-5-5");
    c.open(FIELD);
    assert_eq!(c.shown().len(), 5);
    assert_eq!(c.highlighted(), Some(1));
}

#[test]
fn only_the_row_whose_value_is_the_text_carries_the_check_and_every_row_has_room_for_it() {
    let mut c = combo();
    c.set_text("claude-sonnet-5-5");
    c.open(FIELD);
    let menu = c.menu().unwrap();
    let checked: Vec<bool> = menu.items.iter().map(|i| i.checked).collect();
    assert_eq!(checked, [false, false, true, false, false]);
    assert!(menu.items.iter().all(|i| i.checkable));
    assert_eq!(menu.items[2].hint, "claude-sonnet-5-5");
    assert_eq!(menu.items[2].label, "Sonnet 5.5");
}

#[test]
fn a_typed_title_is_not_the_value_so_no_row_is_checked() {
    let mut c = combo();
    c.set_text("Sonnet 5.5");
    c.open(FIELD);
    assert!(c.menu().unwrap().items.iter().all(|i| !i.checked));
}

#[test]
fn the_check_follows_the_text_as_it_is_edited_and_a_combo_without_it_marks_nothing() {
    let mut c = combo();
    c.set_text("default");
    typed(&mut c, "");
    c.open(FIELD);
    assert!(c.menu().unwrap().items[4].checked);
    let mut plain = ComboBox::default().with_details(models());
    plain.set_text("default");
    plain.open(FIELD);
    assert!(
        plain
            .menu()
            .unwrap()
            .items
            .iter()
            .all(|i| !i.checked && !i.checkable)
    );
}

#[test]
fn turning_the_check_on_for_an_open_list_builds_it_again_with_the_highlight_kept() {
    let mut c = ComboBox::default().with_details(models());
    c.set_text("default");
    c.open(FIELD);
    assert_eq!(c.highlighted(), Some(4));
    c.set_check(true);
    assert!(c.menu().unwrap().items[4].checked);
    assert_eq!(c.highlighted(), Some(4));
}

#[test]
fn the_list_is_the_drop_downs_list_pixel_for_pixel_with_the_check_on_the_same_row() {
    let labels = ["English", "German", "French", "Spanish"];
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let mut d = Dropdown::new(labels.iter().map(|s| (s.to_string(), *s)), 1);
            d.open_menu(FIELD);
            let mut bmp = Bitmap::new((AREA.w * scale) as u32, (AREA.h * scale) as u32);
            let mut gfx = Gfx::new();
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                p.fill(AREA, pal.page);
                crate::dropdown::draw_dropdown_menu(&mut p, pal, &mut d, AREA);
            }
            let mut c = ComboBox::new(labels).with_check(true);
            c.set_text("German");
            c.open(FIELD);
            let mine = draw_list(&mut c, pal, scale, AREA);
            assert!(same(&bmp, &mine), "scale {scale}");
        }
    }
}

#[test]
fn a_combo_without_the_check_draws_its_list_as_it_always_did() {
    // The old build: items made by `Item::new(k, label)` alone.
    let labels = ["English", "German", "French"];
    let mut c = ComboBox::new(labels);
    c.open(FIELD);
    let mine = draw_list(&mut c, &LIGHT, 1.0, AREA);
    let mut menu = Menu::new(
        labels
            .iter()
            .enumerate()
            .map(|(k, s)| Item::new(k, *s))
            .collect(),
        FIELD.x,
        FIELD.bottom(),
        false,
    )
    .min_width(FIELD.w);
    menu.set_around(Around::Clear(anchor(FIELD)));
    let mut bmp = Bitmap::new(AREA.w as u32, AREA.h as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.fill(AREA, LIGHT.page);
    menu.draw_in(&mut p, &LIGHT, AREA);
    assert!(same(&bmp, &mine));
}

#[test]
fn the_list_stands_under_the_field_left_aligned_and_at_least_as_wide() {
    let mut c = combo();
    c.open(FIELD);
    draw_list(&mut c, &LIGHT, 1.0, AREA);
    let menu = c.menu().unwrap();
    assert!(!menu.opened_above());
    assert_eq!(menu.rect().x, FIELD.x);
    assert!(menu.rect().w >= FIELD.w);
    assert!(menu.rect().y >= FIELD.bottom());
}

#[test]
fn the_list_flips_above_the_field_when_there_is_no_room_below() {
    let low = Rect::new(20.0, AREA.bottom() - 40.0, 230.0, HEIGHT);
    let mut c = combo();
    c.open(low);
    draw_list(&mut c, &LIGHT, 1.0, AREA);
    let menu = c.menu().unwrap();
    assert!(menu.opened_above());
    assert_eq!(menu.rect().bottom(), low.y - MENU_GAP);
    assert_eq!(menu.rect().x, low.x);
    // It follows the field when the field moves (a scroll), and flips back.
    c.set_field(FIELD);
    draw_list(&mut c, &LIGHT, 1.0, AREA);
    assert!(!c.menu().unwrap().opened_above());
}

#[test]
fn high_contrast_lights_the_row_in_the_accent_as_the_drop_downs_list_does() {
    let pal = Tokens::high_contrast(true).palette;
    let mut off = combo();
    off.set_text("claude-opus-5-5");
    off.open(FIELD);
    let mut on = combo();
    on.set_high_contrast(true);
    on.set_text("claude-opus-5-5");
    on.open(FIELD);
    let a = draw_list(&mut off, &pal, 1.0, AREA);
    let b = draw_list(&mut on, &pal, 1.0, AREA);
    let row = on.menu().unwrap().row_rect(1);
    let (x, y) = (row.x + 3.0, row.cy());
    let accent = pal.accent;
    assert_eq!(pixel(&b, x, y), accent, "the lit row is the accent");
    assert_ne!(pixel(&a, x, y), accent, "off, it is the hover fill");
    // A rebuild (typing) keeps it, and so does a list opened later.
    on.set_text("");
    typed(&mut on, "c");
    assert!(on.menu().is_some());
    on.menu_mut().unwrap().highlight(0);
    let c = draw_list(&mut on, &pal, 1.0, AREA);
    let row = on.menu().unwrap().row_rect(0);
    assert_eq!(pixel(&c, row.x + 3.0, row.cy()), accent);
}

#[test]
fn a_nonsense_field_opens_nothing_and_choose_still_works() {
    let mut c = combo();
    assert_eq!(c.open(Rect::default()), Outcome::None);
    assert_eq!(c.open(Rect::new(f32::NAN, 0.0, 10.0, 10.0)), Outcome::None);
    assert!(!c.is_open());
    assert_eq!(c.choose(1), Outcome::Committed);
}

#[test]
fn set_suggestions_with_details_keeps_the_lit_value_of_an_open_list() {
    let mut c = combo();
    c.set_text("claude-opus-5-5");
    c.open(FIELD);
    assert_eq!(c.highlighted(), Some(1));
    c.set_suggestions_with_details([("New", "n-1"), ("Opus", "claude-opus-5-5")]);
    assert!(c.is_open());
    assert_eq!(c.highlighted(), Some(1));
}

// ---- undo and choose, without the host -------------------------------------------------------

#[test]
fn with_undo_makes_the_commit_one_step_and_set_undo_false_turns_the_fields_undo_off() {
    let mut c = ComboBox::default().with_details(models()).with_undo();
    typed(&mut c, "son");
    c.choose(2);
    assert_eq!(c.text(), "claude-sonnet-5-5");
    assert!(c.field_mut().undo());
    assert_eq!(c.text(), "son");
    assert!(c.field_mut().redo());
    assert_eq!(c.text(), "claude-sonnet-5-5");
    c.set_undo(false);
    assert!(!c.field().has_undo());
}

#[test]
fn replace_as_step_keeps_the_history_and_is_one_step() {
    let mut f = TextField::new();
    f.set_undo(true);
    f.insert("abc");
    assert!(f.replace_as_step("xyz"));
    assert!(!f.replace_as_step("xyz"), "the same text is no step");
    assert_eq!(f.caret(), (3, 3));
    assert!(f.undo());
    assert_eq!(f.text(), "abc");
    assert!(f.undo());
    assert_eq!(f.text(), "");
    // Off, or secret: the text is replaced and nothing is recorded.
    let mut off = TextField::new();
    assert!(off.replace_as_step("q"));
    assert_eq!(off.text(), "q");
    assert!(!off.can_undo());
    let mut secret = TextField::new();
    secret.set_undo(true);
    secret.set_secret(true);
    secret.replace_as_step("key");
    assert_eq!(secret.text(), "key");
    assert!(!secret.can_undo());
    // A control character is cleaned as `set_text` cleans it.
    let mut f = TextField::new();
    f.replace_as_step("a\nb");
    assert!(!f.text().contains('\n'));
}

// ---- the specimens ---------------------------------------------------------------------------

#[test]
#[ignore]
fn combo_details_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    let pals = [
        ("light", LIGHT),
        ("dark", DARK),
        ("hc-light", Tokens::high_contrast(false).palette),
        ("hc-dark", Tokens::high_contrast(true).palette),
    ];
    let (w, h) = (300.0, 250.0);
    for (name, pal) in &pals {
        let hc = name.starts_with("hc");
        for (scale, tag) in [(1.0, "100"), (1.5, "150")] {
            let mut bmp = Bitmap::new((2.0 * w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            p.fill(Rect::new(0.0, 0.0, 2.0 * w, h), pal.page);
            // Below the field, with a check; the second panel is the flip above.
            for panel in 0..2 {
                let ox = panel as f32 * w;
                let area = Rect::new(ox, 0.0, w, h);
                let field = if panel == 0 {
                    Rect::new(ox + 16.0, 16.0, 230.0, HEIGHT)
                } else {
                    Rect::new(ox + 16.0, h - 16.0 - HEIGHT, 230.0, HEIGHT)
                };
                let mut c = combo();
                c.set_high_contrast(hc);
                c.set_text("claude-sonnet-5-5");
                c.open(field);
                let look = Look {
                    focused: true,
                    high_contrast: hc,
                    ..Look::default()
                };
                draw_combo(&mut p, pal, field, &mut c, look, true);
                draw_combo_menu(&mut p, pal, &mut c, area);
            }
            bmp.write_png(&out.join(format!("m3a-combo-{name}-{tag}.png")))
                .unwrap();
        }
    }
}

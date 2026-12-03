//! Undo and redo in the text rows of both settings forms ([`Form::set_undo`]): the keys, what
//! they report, the edit menu's Undo and Redo rows, applying them, secret rows, and that a form
//! that did not ask is as it was (same keys, same menu, same pixels). The clipboard is the
//! fixture's. Nothing opens a window.
//!
//! The sheet: `cargo test -p mdshared-ui undo_specimen -- --ignored`, then open
//! target/specimen/q3-form-undo-*.png.

use super::*;
use crate::{
    anim::{Clock, ManualClock},
    gfx::{Gfx, Painter},
    keys::KeyName,
    settings::pages,
    textarea::MenuAction,
    textfield::{ContextAction, EditLabels},
    theme::{DARK, LIGHT},
};
use mdshared_text::Bitmap;

const NO: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
    control: false,
};
const CTRL: Mods = Mods {
    ctrl: true,
    shift: false,
    alt: false,
    control: false,
};
const WINDOW: Rect = Rect::new(0.0, 0.0, 800.0, 480.0);

fn rows() -> Vec<Row> {
    vec![
        Row::text(1, "Name", "one"),
        Row::text(2, "Token", "secret").secret(),
    ]
}

fn page_form() -> pages::Form {
    pages::Form::new(
        "Settings",
        vec![pages::Page::new(
            "General",
            vec![
                Row::text(1, "Name", "one").into(),
                Row::text(2, "Token", "secret").secret().into(),
            ],
        )],
    )
}

fn laid(form: &mut Form) -> Gfx {
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(800, 480);
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    form.draw(&mut p, &LIGHT, WINDOW, false);
    gfx
}

fn laid_pages(form: &mut pages::Form) {
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(800, 480);
    form.layout(&mut Painter::new(&mut bmp, &mut gfx, 1.0), WINDOW);
}

fn flat_at(form: &Form, i: usize) -> (f32, f32) {
    let a = form.text_area(i);
    (a.x + 4.0, a.cy())
}

fn page_at(form: &pages::Form, id: u32) -> (f32, f32) {
    let r = form.control_rect(id);
    (r.cx(), r.cy())
}

fn type_x(form: &mut Form) -> Outcome {
    form.key(&KeyName::Char('x'), NO, Some("x"))
}

fn page_type_x(form: &mut pages::Form) -> Outcome {
    form.key(&KeyName::Char('x'), NO, Some("x"))
}

fn z(form: &mut Form) -> Outcome {
    form.key(&KeyName::Char('z'), CTRL, None)
}

fn y(form: &mut Form) -> Outcome {
    form.key(&KeyName::Char('y'), CTRL, None)
}

fn changed(id: u32, text: &str) -> Outcome {
    Outcome::Changed {
        id,
        value: Value::Text(text.into()),
    }
}

fn ids(menu: &[Item<MenuAction>]) -> Vec<MenuAction> {
    menu.iter().map(|i| i.id).collect()
}

fn old_rows(menu: &[Item<ContextAction>]) -> Vec<(String, bool, bool)> {
    menu.iter()
        .map(|i| (i.label.clone(), i.enabled, i.separator_before))
        .collect()
}

fn new_rows(menu: &[Item<MenuAction>]) -> Vec<(String, bool, bool)> {
    menu.iter()
        .map(|i| (i.label.clone(), i.enabled, i.separator_before))
        .collect()
}

use MenuAction::{Copy, Cut, Paste, Redo, SelectAll, Undo};

// ---- the flat form -----------------------------------------------------------------------------

#[test]
fn a_flat_form_has_no_undo_by_default_and_ctrl_z_is_the_applications() {
    let mut form = Form::new("Settings", rows());
    laid(&mut form);
    assert!(!form.has_undo());
    form.context_menu(Some(flat_at(&form, 0))).unwrap();
    assert_eq!(type_x(&mut form), changed(1, "onex"));
    assert_eq!(z(&mut form), Outcome::Unused);
    assert_eq!(y(&mut form), Outcome::Unused);
    assert_eq!(form.value(1), Some(Value::Text("onex".into())));
}

#[test]
fn a_flat_form_undoes_and_redoes_by_key_and_reports_it_as_typing_is_reported() {
    let mut form = Form::new("Settings", rows()).undo(true);
    laid(&mut form);
    assert!(form.has_undo());
    form.context_menu(Some(flat_at(&form, 0))).unwrap();
    assert_eq!(type_x(&mut form), changed(1, "onex"));
    assert_eq!(z(&mut form), changed(1, "one"));
    assert_eq!(form.value(1), Some(Value::Text("one".into())));
    assert_eq!(y(&mut form), changed(1, "onex"));
    assert_eq!(form.value(1), Some(Value::Text("onex".into())));
    let shift = Mods {
        shift: true,
        ..CTRL
    };
    assert_eq!(z(&mut form), changed(1, "one"));
    assert_eq!(
        form.key(&KeyName::Char('z'), shift, None),
        changed(1, "onex")
    );
    assert_eq!(z(&mut form), changed(1, "one"));
    // Nothing left to undo: a redraw, as any key that changes no text.
    assert_eq!(z(&mut form), Outcome::Redraw);
    assert_eq!(form.value(1), Some(Value::Text("one".into())));
}

#[test]
fn a_flat_forms_edit_menu_has_undo_and_redo_rows_and_applying_undo_reports_the_change() {
    let mut form = Form::new("Settings", rows());
    form.set_undo(true);
    laid(&mut form);
    let at = flat_at(&form, 0);
    form.context_menu(Some(at)).unwrap();
    type_x(&mut form);
    let menu = form.edit_menu(Some(at)).unwrap();
    assert_eq!(ids(&menu), [Undo, Redo, Cut, Copy, Paste, SelectAll]);
    assert!(menu[0].enabled && !menu[1].enabled);
    assert_eq!(form.focus_id(), Some(1));
    assert_eq!(form.apply_edit_action(Undo), changed(1, "one"));
    let menu = form.edit_menu(None).unwrap();
    assert!(!menu[0].enabled && menu[1].enabled);
    assert_eq!(form.apply_edit_action(Undo), Outcome::None);
    assert_eq!(form.apply_edit_action(Redo), changed(1, "onex"));
    assert_eq!(form.apply_edit_action(Redo), Outcome::None);
    // The four old actions are `apply_context_action`.
    assert_eq!(form.apply_edit_action(SelectAll), Outcome::Redraw);
    assert_eq!(form.apply_edit_action(Copy), Outcome::None);
}

#[test]
fn a_flat_forms_edit_menu_follows_its_words_and_the_old_menu_is_unchanged_by_undo() {
    let mut form = Form::new("Settings", rows());
    laid(&mut form);
    form.set_edit_labels(EditLabels::ENGLISH.undo_words("Geri al", "Yinele"));
    let at = flat_at(&form, 0);
    let before = old_rows(&form.context_menu(Some(at)).unwrap());
    form.set_undo(true);
    type_x(&mut form);
    // `context_menu` is the closed four rows whatever the switch says.
    let after = old_rows(&form.context_menu(Some(at)).unwrap());
    assert_eq!(before.len(), 4);
    assert_eq!(after.len(), 4);
    assert_eq!(
        after.iter().map(|r| r.2).collect::<Vec<_>>(),
        [false; 4],
        "no separators in the old menu"
    );
    let menu = form.edit_menu(Some(at)).unwrap();
    assert_eq!(menu[0].label, "Geri al");
    assert_eq!(menu[1].label, "Yinele");
}

#[test]
fn a_flat_forms_edit_menu_without_undo_is_the_old_four_rows() {
    let mut form = Form::new("Settings", rows());
    laid(&mut form);
    let at = flat_at(&form, 0);
    let old = old_rows(&form.context_menu(Some(at)).unwrap());
    let new = form.edit_menu(Some(at)).unwrap();
    assert_eq!(ids(&new), [Cut, Copy, Paste, SelectAll]);
    assert_eq!(new_rows(&new), old);
    // Undo and Redo are refused when called directly.
    assert_eq!(form.apply_edit_action(Undo), Outcome::None);
    assert_eq!(form.apply_edit_action(Redo), Outcome::None);
}

#[test]
fn a_flat_secret_row_keeps_no_history_and_its_undo_rows_are_disabled() {
    let mut form = Form::new("Settings", rows()).undo(true);
    laid(&mut form);
    let at = flat_at(&form, 1);
    form.context_menu(Some(at)).unwrap();
    assert_eq!(type_x(&mut form), changed(2, "secretx"));
    assert_eq!(z(&mut form), Outcome::Redraw);
    assert_eq!(form.value(2), Some(Value::Text("secretx".into())));
    assert_eq!(y(&mut form), Outcome::Redraw);
    let menu = form.edit_menu(Some(at)).unwrap();
    assert_eq!(ids(&menu), [Undo, Redo, Cut, Copy, Paste, SelectAll]);
    assert!(!menu[0].enabled && !menu[1].enabled);
    assert!(!menu[2].enabled && !menu[3].enabled, "no Cut or Copy");
    assert_eq!(form.apply_edit_action(Undo), Outcome::None);
    assert_eq!(form.apply_edit_action(Redo), Outcome::None);
    assert_eq!(form.value(2), Some(Value::Text("secretx".into())));
}

#[test]
fn rows_set_later_keep_the_switch_and_a_changed_value_starts_the_history_afresh() {
    let mut form = Form::new("Settings", rows()).undo(true);
    laid(&mut form);
    form.context_menu(Some(flat_at(&form, 0))).unwrap();
    type_x(&mut form);
    // The same value: the field, and its history, stay.
    form.set_rows(vec![
        Row::text(1, "Name", "onex"),
        Row::text(3, "Other", ""),
    ]);
    assert!(form.fields.iter().all(TextField::has_undo));
    assert!(form.fields[0].can_undo());
    // A value the application changed: a new field with undo on and no history.
    form.set_rows(vec![Row::text(1, "Name", "other")]);
    assert!(form.fields[0].has_undo() && !form.fields[0].can_undo());
    assert!(form.set_value(1, Value::Text("third".into())));
    assert!(!form.fields[0].can_undo());
    form.set_undo(false);
    assert!(!form.has_undo() && !form.fields[0].has_undo());
}

#[test]
fn the_flat_form_draws_the_same_pixels_with_the_switch_off_on_or_never_touched() {
    let shot = |touch: Option<bool>| {
        let mut form = Form::new("Settings", rows());
        if let Some(on) = touch {
            form.set_undo(true);
            form.set_undo(on);
        }
        let mut gfx = Gfx::new();
        let mut bmp = Bitmap::new(800, 480);
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(WINDOW, LIGHT.page);
        form.draw(&mut p, &LIGHT, WINDOW, false);
        bmp.pixels
    };
    let never = shot(None);
    assert!(shot(Some(false)) == never);
    assert!(shot(Some(true)) == never, "undo has no look of its own");
}

#[test]
fn a_flat_forms_hex_field_menu_through_edit_menu_is_the_four_rows() {
    let mut form = Form::new("Settings", vec![Row::text(1, "Colour", "#336699")]);
    form.show_as_colour(1);
    form.set_undo(true);
    laid(&mut form);
    let at = flat_at(&form, 0);
    form.context_menu(Some(at)).unwrap();
    // With a picker open its hex field answers, with the four rows, no Undo.
    let swatch = form.swatch_rect(0);
    let now = ManualClock::new().now();
    let mut gfx = Gfx::new();
    form.pointer_press((swatch.cx(), swatch.cy()), NO, 1, now, &mut gfx, 1.0);
    if form.popup_open() {
        let menu = form.edit_menu(None);
        if let Some(menu) = menu {
            assert_eq!(ids(&menu), [Cut, Copy, Paste, SelectAll]);
        }
        assert_eq!(form.apply_edit_action(Undo), Outcome::None);
    }
}

// ---- the paged form ----------------------------------------------------------------------------

#[test]
fn a_paged_form_has_no_undo_by_default_and_ctrl_z_is_the_applications() {
    let mut form = page_form();
    laid_pages(&mut form);
    assert!(!form.has_undo());
    form.context_menu(Some(page_at(&form, 1))).unwrap();
    assert_eq!(page_type_x(&mut form), changed(1, "onex"));
    assert_eq!(form.key(&KeyName::Char('z'), CTRL, None), Outcome::Unused);
    assert_eq!(form.value(1), Some(Value::Text("onex".into())));
}

#[test]
fn a_paged_form_undoes_redoes_by_key_and_through_its_edit_menu() {
    let mut form = page_form().undo(true);
    laid_pages(&mut form);
    assert!(form.has_undo());
    let at = page_at(&form, 1);
    form.context_menu(Some(at)).unwrap();
    assert_eq!(page_type_x(&mut form), changed(1, "onex"));
    assert_eq!(form.key(&KeyName::Char('z'), CTRL, None), changed(1, "one"));
    assert_eq!(
        form.key(&KeyName::Char('y'), CTRL, None),
        changed(1, "onex")
    );
    let menu = form.edit_menu(Some(at)).unwrap();
    assert_eq!(ids(&menu), [Undo, Redo, Cut, Copy, Paste, SelectAll]);
    assert!(menu[0].enabled && !menu[1].enabled);
    assert_eq!(form.apply_edit_action(Undo), changed(1, "one"));
    assert_eq!(form.value(1), Some(Value::Text("one".into())));
    assert_eq!(form.apply_edit_action(Undo), Outcome::None);
    assert_eq!(form.apply_edit_action(Redo), changed(1, "onex"));
    assert_eq!(form.apply_edit_action(SelectAll), Outcome::Redraw);
}

#[test]
fn a_paged_forms_menu_without_undo_is_the_old_four_rows_and_a_secret_row_has_no_history() {
    let mut form = page_form();
    laid_pages(&mut form);
    let at = page_at(&form, 1);
    let old = old_rows(&form.context_menu(Some(at)).unwrap());
    assert_eq!(new_rows(&form.edit_menu(Some(at)).unwrap()), old);
    assert_eq!(form.apply_edit_action(Undo), Outcome::None);
    form.set_undo(true);
    let at = page_at(&form, 2);
    form.context_menu(Some(at)).unwrap();
    assert_eq!(page_type_x(&mut form), changed(2, "secretx"));
    assert_eq!(form.key(&KeyName::Char('z'), CTRL, None), Outcome::Redraw);
    assert_eq!(form.value(2), Some(Value::Text("secretx".into())));
    let menu = form.edit_menu(Some(at)).unwrap();
    assert!(!menu[0].enabled && !menu[1].enabled);
    assert_eq!(form.apply_edit_action(Undo), Outcome::None);
    assert_eq!(form.value(2), Some(Value::Text("secretx".into())));
}

#[test]
fn pages_set_later_keep_the_switch_and_the_paged_form_draws_the_same_pixels_off_or_on() {
    let mut form = page_form().undo(true);
    laid_pages(&mut form);
    form.set_pages(vec![pages::Page::new(
        "General",
        vec![Row::text(1, "Name", "new").into()],
    )]);
    laid_pages(&mut form);
    form.context_menu(Some(page_at(&form, 1))).unwrap();
    assert_eq!(page_type_x(&mut form), changed(1, "newx"));
    assert_eq!(form.key(&KeyName::Char('z'), CTRL, None), changed(1, "new"));
    let shot = |touch: Option<bool>| {
        let mut form = page_form();
        if let Some(on) = touch {
            form.set_undo(true);
            form.set_undo(on);
        }
        let mut gfx = Gfx::new();
        let mut bmp = Bitmap::new(800, 480);
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(WINDOW, LIGHT.page);
        form.layout(&mut p, WINDOW);
        form.draw(&mut p, &LIGHT, WINDOW, false);
        bmp.pixels
    };
    let never = shot(None);
    assert!(shot(Some(false)) == never);
    assert!(shot(Some(true)) == never);
}

// ---- the specimen --------------------------------------------------------------------------------

/// A form text row's menu with Undo and Redo, light and dark, at scale 1 and 1.5, written to
/// `target/specimen/q3-form-undo-<theme>-<scale>.png`. The host would draw the menu; the sheet
/// draws it as an application does, a [`Menu`] of the rows at the pointer.
#[test]
#[ignore = "writes PNGs for a person to look at"]
fn undo_specimen() {
    for (name, pal) in [("light", &LIGHT), ("dark", &DARK)] {
        for scale in [1.0f32, 1.5] {
            let mut form = Form::new("Settings", rows());
            form.set_undo(true);
            let mut gfx = Gfx::new();
            let (w, h) = ((WINDOW.w * scale) as u32, (WINDOW.h * scale) as u32);
            let mut bmp = Bitmap::new(w, h);
            let at;
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                p.fill(WINDOW, pal.page);
                form.draw(&mut p, pal, WINDOW, false);
                let a = form.text_area(0);
                at = (a.x + 40.0, a.cy());
            }
            form.context_menu(Some(at)).unwrap();
            // Three steps (a word, a space, a word), one undone: Undo and Redo both enabled.
            type_x(&mut form);
            form.key(&KeyName::Space, NO, Some(" "));
            form.key(&KeyName::Char('y'), NO, Some("y"));
            z(&mut form);
            let items = form.edit_menu(Some(at)).unwrap();
            let nodes = items.into_iter().map(Into::into).collect();
            let mut menu = crate::submenu::Cascade::at(nodes, at.0, at.1 + 8.0);
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            p.fill(WINDOW, pal.page);
            form.draw(&mut p, pal, WINDOW, false);
            menu.draw_in(&mut p, pal, WINDOW);
            let dir =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
            std::fs::create_dir_all(&dir).unwrap();
            bmp.write_png(&dir.join(format!("q3-form-undo-{name}-{scale}.png")))
                .unwrap();
        }
    }
}

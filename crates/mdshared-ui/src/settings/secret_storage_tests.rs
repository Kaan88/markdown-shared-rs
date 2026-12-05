//! Release tests for the full legacy layout, keyboard and edit-menu paths.

use super::*;
use crate::gfx::Gfx;
use crate::platform::secret_memory::allocator::releases_containing;
use crate::textfield::{ContextAction, paste_fixture};
use mdshared_text::Bitmap;

const KEY: &str = "TK26-Synthetic-Settings-Credential";
const ID: u32 = 1;

fn row(value: &str) -> Row {
    Row::text(ID, "Credential", value).secret()
}

fn form() -> Form {
    Form::new("Settings", vec![row(KEY)])
}

fn checked<R>(action: impl FnOnce() -> R) -> R {
    let (result, releases) = releases_containing(KEY, action);
    assert_eq!(releases, 0, "a toolkit buffer released the credential");
    result
}

#[test]
fn shown_caret_stops_do_not_leave_plaintext_behind_when_hidden() {
    let mut form = form();
    let area = Rect::new(0.0, 0.0, 680.0, 400.0);
    let mut bmp = Bitmap::new(680, 400);
    let mut gfx = Gfx::new();
    form.layout(&mut Painter::new(&mut bmp, &mut gfx, 1.0), area);
    let cached = gfx.cached_layouts();
    assert!(form.set_secret_shown(ID, true));
    form.layout(&mut Painter::new(&mut bmp, &mut gfx, 1.0), area);
    let shown_cache = gfx.cached_layouts();
    assert_eq!(form.stops[0].len(), KEY.len() + 1);
    checked(|| {
        assert!(form.set_secret_shown(ID, false));
        form.layout(&mut Painter::new(&mut bmp, &mut gfx, 1.0), area);
    });
    assert_eq!(shown_cache, cached, "the shown layout should be uncached");
}

#[test]
fn editing_a_rows_value_and_rebuilding_the_form_release_only_wiped_buffers() {
    let mut form = form();
    let suffix = "x".repeat(3 * KEY.len());
    let outcome = checked(|| form.key(&KeyName::Char('x'), Mods::default(), Some(&suffix)));
    let Outcome::Changed {
        id: ID,
        value: Value::Text(app_copy),
    } = outcome
    else {
        panic!("typing should return the application's copy");
    };
    assert_eq!(app_copy, format!("{KEY}{suffix}"));
    checked(|| form.set_rows(vec![row("other")]));
    assert_eq!(form.value(ID), Some(Value::Text("other".into())));
}

#[test]
fn setting_a_secret_value_wipes_the_input_and_the_previous_row_and_dropping_wipes_the_new_row() {
    let mut form = form();
    checked(|| assert!(form.set_value(ID, Value::Text(KEY.to_owned()))));
    checked(|| drop(form));
}

#[test]
fn both_settings_paste_menus_wipe_the_replaced_row_value() {
    let _clipboard = paste_fixture("new value");
    for edit_menu in [false, true] {
        let mut form = form();
        form.fields[0].select_all();
        let outcome = checked(|| {
            if edit_menu {
                form.apply_edit_action(ContextAction::Paste.into())
            } else {
                form.apply_context_action(ContextAction::Paste)
            }
        });
        assert_eq!(
            outcome,
            Outcome::Changed {
                id: ID,
                value: Value::Text("new value".into())
            }
        );
    }
}

#[test]
fn paged_forms_wipe_row_values_on_growth_and_page_replacement() {
    use super::pages::{Form as Paged, Page};

    let page = |value| Page::new("Page", vec![row(value).into()]);
    let mut form = Paged::new("Settings", vec![page(KEY)]);
    assert!(form.focus_row(ID));
    let suffix = "x".repeat(3 * KEY.len());
    let outcome = checked(|| form.key(&KeyName::Char('x'), Mods::default(), Some(&suffix)));
    assert!(matches!(outcome, Outcome::Changed { id: ID, .. }));
    checked(|| form.set_pages(vec![page(KEY)]));
    checked(|| drop(form));
}

#[test]
fn marks_that_copy_text_wait_until_the_form_has_a_new_public_value() {
    type Mark = (fn(&mut Form), fn(&Form, usize) -> bool);
    let marks: [Mark; 3] = [
        (
            |form| {
                form.show_as_colour(ID);
            },
            Form::is_colour,
        ),
        (
            |form| {
                form.show_as_combo(ID, [("pick", "detail")]);
            },
            Form::is_combo,
        ),
        (
            |form| {
                form.show_as_value(ID);
            },
            Form::is_value,
        ),
    ];
    for (mark, active) in marks {
        let mut form = Form::new("Settings", vec![Row::text(ID, "Credential", "public")]);
        mark(&mut form);
        assert!(active(&form, 0));
        form.set_rows(vec![row(KEY)]);
        form.set_rows(vec![Row::text(ID, "Credential", KEY)]);
        assert!(!active(&form, 0));
        checked(|| assert!(form.set_value(ID, Value::Text("new public value".into()))));
        assert!(active(&form, 0));
    }
}

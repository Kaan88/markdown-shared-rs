//! Drive both popup paths through TextArea's input and drawing calls.

use super::context::{Choice, Popup};
use super::test_util::{Rig, ctrl, none, shift};
use super::{ContextMenu, ContextSection, MenuAction, Outcome, TextArea};
use crate::anim::{Clock, ManualClock};
use crate::gfx::{Painter, Rect};
use crate::keys::KeyName;
use crate::menu::{Item, Look, Menu};
use crate::submenu::{Cascade, DELAY, Node};
use crate::textfield::EditLabels;
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

#[path = "context_input_tests.rs"]
mod context_input_tests;

const WINDOW: Rect = Rect::new(0.0, 0.0, 620.0, 560.0);
const ACTIONS: [MenuAction; 6] = [
    MenuAction::Undo,
    MenuAction::Redo,
    MenuAction::Cut,
    MenuAction::Copy,
    MenuAction::Paste,
    MenuAction::SelectAll,
];
const EDIT_HINTS: [&str; 6] = if cfg!(target_os = "macos") {
    ["⌘Z", "⇧⌘Z", "⌘X", "⌘C", "⌘V", "⌘A"]
} else {
    ["Ctrl+Z", "Ctrl+Y", "Ctrl+X", "Ctrl+C", "Ctrl+V", "Ctrl+A"]
};
const WRITING: [&str; 7] = [
    "Imp&rove writing",
    "Fix spelling",
    "Make shorter",
    "More formal",
    "Friendlier",
    "Translate…",
    "More…",
];

fn spelling(count: u32) -> ContextSection {
    let mut section = ContextSection::new();
    for i in 0..count {
        section = section.item(Item::new(100 + i, format!("Suggestion {}", i + 1)));
    }
    section
        .item(Item::new(6, "&Add to dictionary").hint("Ctrl+Alt+D"))
        .item(Item::new(7, "&Ignore"))
}

fn writing(hint: &str) -> ContextSection {
    ContextSection::new().submenu(
        Item::new(8, "AI &writing help").hint(hint),
        WRITING
            .into_iter()
            .zip(9..)
            .map(|(label, id)| Item::new(id, label))
            .collect(),
    )
}

fn configure(r: &mut Rig, before: Vec<ContextSection>, after: Vec<ContextSection>) {
    r.a.set_context_menu(Some(ContextMenu::new(before, after)));
}

fn show(r: &mut Rig, pal: &Palette, scale: f32) -> Bitmap {
    let mut bmp = Bitmap::new((WINDOW.w * scale) as u32, (WINDOW.h * scale) as u32);
    let mut p = Painter::new(&mut bmp, &mut r.gfx, scale);
    p.fill(WINDOW, pal.page);
    r.a.draw_menu(&mut p, pal, WINDOW);
    bmp
}

fn root(r: &Rig) -> &Menu<Choice> {
    match r.a.menu.as_ref().expect("popup") {
        Popup::Flat(menu) => menu,
        Popup::Tree(cascade) => cascade.menu(0).expect("root"),
        Popup::Stock(_) => panic!("configured popup expected"),
    }
}

fn child(r: &Rig) -> Option<&Menu<Choice>> {
    match r.a.menu.as_ref()? {
        Popup::Tree(cascade) => cascade.menu(1),
        _ => None,
    }
}

fn center(r: Rect) -> (f32, f32) {
    (r.cx(), r.cy())
}

fn right_press(r: &mut Rig, at: (f32, f32)) -> Outcome {
    r.a.secondary_press_with(&mut r.gfx, r.area, at, &mut r.clip)
}

#[test]
fn spelling_and_writing_surround_the_six_edit_rows_in_each_opening() {
    let mut r = Rig::with(
        TextArea::with_text("abc")
            .undo_labels("Geri al", "Yinele")
            .labels(EditLabels::new("Kes", "Kopyala", "Yapıştır", "Tümünü seç")),
    );
    let missing = ContextSection::new().submenu(Item::new(42, "Empty"), vec![]);
    for (count, ai) in [
        (Some(6), true),
        (None, true),
        (Some(1), false),
        (None, false),
    ] {
        let mut before = vec![missing.clone()];
        if let Some(n) = count {
            before.push(spelling(n));
        }
        let mut after = vec![ContextSection::new()];
        if ai {
            after.push(writing("Alt+W"));
        }
        configure(&mut r, before, after);
        assert_eq!(r.key(KeyName::F(10), shift()), Outcome::Redraw);
        let spell_len = count.map_or(0, |n| n as usize + 2);
        let rows = &root(&r).items;
        assert_eq!(rows.len(), spell_len + 6 + usize::from(ai));
        if spell_len > 0 {
            assert_eq!(rows[0].label, "Suggestion 1");
            assert_eq!(rows[spell_len - 2].label, "&Add to dictionary");
            assert_eq!(
                rows[spell_len - 2].hint,
                crate::keys::label_owned("Ctrl+Alt+D")
            );
            assert_eq!(rows[spell_len - 1].label, "&Ignore");
        }
        assert_eq!(
            rows[spell_len..spell_len + 6]
                .iter()
                .map(|r| (r.id, r.label.as_str(), r.enabled))
                .collect::<Vec<_>>(),
            [
                (Choice::Edit(MenuAction::Undo), "Geri al", false),
                (Choice::Edit(MenuAction::Redo), "Yinele", false),
                (Choice::Edit(MenuAction::Cut), "Kes", false),
                (Choice::Edit(MenuAction::Copy), "Kopyala", false),
                (Choice::Edit(MenuAction::Paste), "Yapıştır", false),
                (Choice::Edit(MenuAction::SelectAll), "Tümünü seç", true),
            ]
        );
        let expected_separators: Vec<_> = [spell_len, spell_len + 2, spell_len + 5]
            .into_iter()
            .filter(|&i| i != 0)
            .chain(ai.then_some(spell_len + 6))
            .collect();
        assert_eq!(
            rows.iter()
                .enumerate()
                .filter_map(|(i, row)| row.separator_before.then_some(i))
                .collect::<Vec<_>>(),
            expected_separators,
        );
        if ai {
            let parent = &rows[spell_len + 6];
            assert_eq!(parent.label, "AI &writing help");
            assert_eq!(parent.hint, crate::keys::label_owned("Alt+W"));
            assert_eq!(r.key(KeyName::Char('w'), none()), Outcome::Redraw);
            let sub = child(&r).unwrap();
            assert_eq!(
                sub.items
                    .iter()
                    .map(|i| i.label.as_str())
                    .collect::<Vec<_>>(),
                WRITING
            );
            assert!((0..7).all(|i| !sub.opens_submenu(i)));
        }
        assert!(r.a.close_menu());
    }
}

#[test]
fn sections_skip_empty_groups_and_preserve_only_interior_separators() {
    let mut r = Rig::new("");
    let group = ContextSection::new()
        .item(
            Item::new(1, "First")
                .icon(crate::glyph::COPY)
                .checked(true)
                .sep(),
        )
        .item(Item::new(2, "Second").sep());
    configure(
        &mut r,
        vec![
            group,
            ContextSection::new(),
            ContextSection::new().item(Item::new(3, "Third")),
        ],
        vec![ContextSection::new().item(Item::new(4, "Last"))],
    );
    r.a.open_context_menu_at((20.0, 24.0));
    let rows = &root(&r).items;
    assert!(!rows[0].separator_before);
    assert!(rows[0].icon.is_empty() && !rows[0].checkable && !rows[0].checked);
    assert_eq!(
        rows.iter()
            .enumerate()
            .filter_map(|(i, row)| row.separator_before.then_some(i))
            .collect::<Vec<_>>(),
        [1, 2, 3, 5, 8, 9],
    );
}

#[test]
fn the_opening_keeps_its_rows_and_ids_until_it_closes() {
    let mut r = Rig::new("some text");
    r.a.select_range(0..4);
    configure(
        &mut r,
        vec![ContextSection::new().item(Item::new(0, "&Modify"))],
        vec![],
    );
    assert_eq!(r.a.open_context_menu_at((50.0, 35.0)), Outcome::Redraw);
    assert!(r.a.menu().is_none() && r.a.menu_mut().is_none());
    r.a.set_context_menu(Some(ContextMenu::new(
        vec![ContextSection::new().item(Item::new(u32::MAX, "&Modify"))],
        vec![],
    )));
    show(&mut r, &LIGHT, 1.0);
    let point = center(root(&r).row_rect(0));
    assert_eq!(r.press(point, none()), Outcome::Taken);
    assert_eq!(r.a.text(), "some text");
    assert_eq!(r.release((600.0, 550.0)), Outcome::Taken);
    assert!(r.a.menu_open());
    assert_eq!(r.press(point, none()), Outcome::Taken);
    let out = r.release(point);
    assert_eq!(out, Outcome::AppMenu(0));
    assert!(out.redraw() && out.taken());
    assert_eq!(r.release(point), Outcome::Unused);
    assert_eq!(r.a.selection(), 0..4);
    assert!(!r.a.can_undo());
    assert_eq!(r.clip.writes, 0);

    r.a.open_context_menu_at((50.0, 35.0));
    r.a.set_context_menu(None);
    assert_eq!(
        r.key(KeyName::Char('M'), none()),
        Outcome::AppMenu(u32::MAX)
    );
    r.a.open_context_menu_at((50.0, 35.0));
    assert!(r.a.menu().is_some());
}

#[test]
fn every_built_in_can_report_with_its_own_enablement_and_leaves_text_to_the_caller() {
    let mut r = Rig::new("abc");
    r.a.select_range(0..2);
    r.clip.text = Some("clip".into());
    let app_id = |i| 50 + i as u32;
    for enabled_index in 0..ACTIONS.len() {
        let config = ACTIONS
            .into_iter()
            .enumerate()
            .fold(ContextMenu::new(vec![], vec![]), |menu, (i, action)| {
                menu.report_edit(action, app_id(i), Some(i == enabled_index))
            });
        r.a.set_context_menu(Some(config));
        r.key(KeyName::F(10), shift());
        assert_eq!(
            root(&r).items.iter().map(|r| r.enabled).collect::<Vec<_>>(),
            (0..6).map(|i| i == enabled_index).collect::<Vec<_>>()
        );
        assert_eq!(r.key(KeyName::Down, none()), Outcome::Redraw);
        let key = if enabled_index % 2 == 0 {
            KeyName::Space
        } else {
            KeyName::Enter
        };
        assert_eq!(r.key(key, none()), Outcome::AppMenu(app_id(enabled_index)));
        assert!(!r.a.menu_open());
        assert_eq!(r.a.text(), "abc");
        assert_eq!(r.a.selection(), 0..2);
        assert!(!r.a.can_undo());
        assert_eq!(r.clip.writes, 0);
        assert_eq!(r.clip.text.as_deref(), Some("clip"));
    }

    r.a.set_context_menu(Some(
        ContextMenu::new(vec![], vec![])
            .report_edit(MenuAction::Undo, 1, Some(true))
            .report_edit(MenuAction::Undo, 2, None)
            .report_edit(MenuAction::Copy, 3, None),
    ));
    r.key(KeyName::F(10), shift());
    assert!(!root(&r).items[0].enabled);
    assert_eq!(root(&r).items[0].id, Choice::App(2));
    assert!(root(&r).items[3].enabled);
}

fn choose_edit(r: &mut Rig, index: usize) -> Outcome {
    assert_eq!(r.key(KeyName::F(10), shift()), Outcome::Redraw);
    assert!(root(r).items[index].enabled);
    let steps = root(r).items[..=index].iter().filter(|i| i.enabled).count();
    for _ in 0..steps {
        r.key(KeyName::Down, none());
    }
    r.key(KeyName::Enter, none())
}

#[test]
fn native_menu_edits_report_edited_and_copy_and_select_all_report_redraw() {
    let mut r = Rig::new("abc");
    // Use the tree as well as the flat form on the configured command path.
    for after in [vec![], vec![writing("")]] {
        configure(&mut r, vec![], after);
        r.a.set_text("abc");
        r.a.select_range(1..3);
        assert_eq!(choose_edit(&mut r, 3), Outcome::Redraw);
        assert_eq!(r.clip.text.as_deref(), Some("bc"));
        assert_eq!(choose_edit(&mut r, 2), Outcome::Edited);
        assert_eq!(r.a.text(), "a");
        assert_eq!(choose_edit(&mut r, 0), Outcome::Edited);
        assert_eq!(r.a.text(), "abc");
        assert_eq!(choose_edit(&mut r, 1), Outcome::Edited);
        assert_eq!(r.a.text(), "a");
        assert_eq!(choose_edit(&mut r, 4), Outcome::Edited);
        assert_eq!(r.a.text(), "abc");
        assert_eq!(choose_edit(&mut r, 5), Outcome::Redraw);
        assert_eq!(r.a.selection(), 0..3);
    }
}

#[test]
fn disabled_items_and_parents_stay_visible_and_never_activate() {
    let mut r = Rig::new("");
    let section = ContextSection::new()
        .item(Item::new(1, "&Examine").enabled(false))
        .submenu(
            Item::new(2, "&Parent").enabled(false),
            vec![Item::new(3, "Child")],
        )
        .submenu(
            Item::new(4, "&Tools"),
            vec![Item::new(5, "&Blocked").enabled(false)],
        );
    configure(&mut r, vec![section], vec![]);
    r.a.open_context_menu_at_with((40.0, 25.0), &mut r.clip);
    show(&mut r, &LIGHT, 1.0);
    for (i, ch) in [(0, 'e'), (1, 'p')] {
        let point = center(root(&r).row_rect(i));
        assert_eq!(r.key(KeyName::Char(ch), none()), Outcome::Taken);
        r.drag(point);
        assert_eq!(r.a.deadline(), None);
        assert_eq!(r.press(point, none()), Outcome::Taken);
        assert_eq!(r.release(point), Outcome::Taken);
        assert!(child(&r).is_none());
    }
    let point = center(root(&r).row_rect(2));
    assert_eq!(r.press(point, none()), Outcome::Taken);
    assert!(child(&r).is_none());
    assert_eq!(r.release(point), Outcome::Redraw);
    show(&mut r, &LIGHT, 1.0);
    let blocked = center(child(&r).unwrap().row_rect(0));
    assert_eq!(r.release(blocked), Outcome::Taken);
    r.key(KeyName::Char('t'), none());
    assert_eq!(r.key(KeyName::Char('b'), none()), Outcome::Taken);
    assert_eq!(r.key(KeyName::Enter, none()), Outcome::Taken);
    assert!(r.a.menu_open());
    assert_eq!(r.key(KeyName::Tab, none()), Outcome::Redraw);
}

#[test]
fn mnemonics_open_the_child_and_choose_its_item_on_the_key_down() {
    let mut r = Rig::new("abc");
    configure(&mut r, vec![], vec![writing("")]);
    r.key(KeyName::F(10), shift());
    assert_eq!(r.key(KeyName::Char('w'), ctrl()), Outcome::Taken);
    assert!(child(&r).is_none());
    assert_eq!(r.key(KeyName::Char('w'), none()), Outcome::Redraw);
    assert!(child(&r).is_some());
    assert_eq!(r.key(KeyName::Char('r'), none()), Outcome::AppMenu(9));
    assert!(!r.a.menu_open());
}

#[test]
fn the_configured_openers_use_the_body_origin_or_the_press_and_seal_the_undo_step() {
    let mut r = Rig::new("abc");
    r.area.rect.x = 30.0;
    r.area.rect.y = 35.0;
    configure(&mut r, vec![], vec![]);
    r.typed("x");
    assert!(r.a.open_undo_step().is_some());
    assert_eq!(r.key(KeyName::F(10), shift()), Outcome::Redraw);
    show(&mut r, &LIGHT, 1.0);
    assert_eq!((root(&r).rect().x, root(&r).rect().y), (46.0, 51.0));
    assert_eq!(r.a.open_undo_step(), None);
    r.a.close_menu();
    r.a.set_caret(r.a.text().len());
    r.typed("y");
    assert!(r.a.open_undo_step().is_some());
    let at = (r.area.rect.x + 1.0, r.area.rect.y + 1.0);
    assert_eq!(right_press(&mut r, at), Outcome::Focus);
    assert_eq!(r.a.caret(), (0, 0));
    assert_eq!(r.a.open_undo_step(), None);
    show(&mut r, &LIGHT, 1.0);
    assert_eq!((root(&r).rect().x, root(&r).rect().y), at);
    let on = center(root(&r).row_rect(0));
    assert_eq!(right_press(&mut r, on), Outcome::Taken);
    assert!(r.a.menu_open());
    let second = (r.area.rect.x + 160.0, r.area.rect.y);
    assert_eq!(right_press(&mut r, second), Outcome::Focus);
    let end = r.a.text().len();
    assert_eq!(r.a.caret(), (end, end));
    show(&mut r, &LIGHT, 1.0);
    assert_eq!((root(&r).rect().x, root(&r).rect().y), second);
    assert_eq!(right_press(&mut r, (590.0, 500.0)), Outcome::Unused);
    assert!(!r.a.menu_open());
    r.a.select_range(0..2);
    assert_eq!(
        r.a.open_context_menu_at((f32::NAN, f32::INFINITY)),
        Outcome::Redraw
    );
    assert_eq!(r.a.selection(), 0..2);
    show(&mut r, &LIGHT, 1.0);
    assert_eq!(r.press((590.0, 500.0), none()), Outcome::Redraw);
    assert!(!r.a.menu_open());
}

#[test]
fn hovering_opens_a_child_only_at_the_deadline_and_escape_cancels_a_pending_close() {
    let mut r = Rig::new("abc");
    configure(&mut r, vec![spelling(1)], vec![writing("")]);
    r.a.open_context_menu_at((30.0, 30.0));
    show(&mut r, &LIGHT, 1.0);
    let clock = ManualClock::new();
    let parent = center(root(&r).row_rect(root(&r).items.len() - 1));
    r.a.pointer_move(&mut r.gfx, r.area, parent, clock.now());
    assert_eq!(r.a.deadline(), Some(clock.now() + DELAY));
    clock.advance(DELAY - std::time::Duration::from_millis(1));
    assert_eq!(r.a.tick(&mut r.gfx, r.area, clock.now()), Outcome::Unused);
    assert!(child(&r).is_none());
    clock.advance_ms(1);
    assert_eq!(r.a.tick(&mut r.gfx, r.area, clock.now()), Outcome::Redraw);
    assert!(child(&r).is_some());
    assert_eq!(r.a.edit_menu_bounds(), None, "the child needs placement");
    show(&mut r, &LIGHT, 1.0);
    let child_row = center(child(&r).unwrap().row_rect(0));
    r.a.pointer_move(&mut r.gfx, r.area, child_row, clock.now());
    assert!(child(&r).is_some());
    let elsewhere = center(root(&r).row_rect(0));
    r.a.pointer_move(&mut r.gfx, r.area, elsewhere, clock.now());
    assert!(r.a.deadline().is_some());
    assert_eq!(r.key(KeyName::Escape, none()), Outcome::Redraw);
    assert!(r.a.menu_open() && child(&r).is_none());
    assert_eq!(r.a.deadline(), None);
    assert_eq!(r.key(KeyName::Escape, none()), Outcome::Redraw);
    assert!(!r.a.menu_open());
}

#[test]
fn the_configured_wheel_scrolls_an_overflowing_menu_in_the_mdmail_direction() {
    for after in [vec![], vec![writing("")]] {
        let mut r = Rig::new("");
        configure(&mut r, vec![spelling(30)], after);
        r.a.open_context_menu_at((45.0, 45.0));
        show(&mut r, &LIGHT, 1.0);
        let point = center(root(&r).rect());
        assert!(root(&r).scrolls());
        assert_eq!(
            r.a.wheel(&mut r.gfx, r.area, point, (0.0, -52.0)),
            Outcome::Redraw
        );
        assert_eq!(root(&r).scroll(), 52.0);
        assert_eq!(
            r.a.wheel(&mut r.gfx, r.area, point, (0.0, 52.0)),
            Outcome::Redraw
        );
        assert_eq!(root(&r).scroll(), 0.0);
    }
}

#[test]
fn wheel_down_reveals_later_rows_in_an_overflowing_stock_menu() {
    let mut r = Rig::new("abc");
    let window = Rect::new(0.0, 0.0, 300.0, 100.0);
    r.area.rect = window;
    r.a.open_context_menu_at_with((10.0, 10.0), &mut r.clip);
    let mut bmp = Bitmap::new(300, 100);
    let mut painter = Painter::new(&mut bmp, &mut r.gfx, 1.0);
    r.a.draw_menu(&mut painter, &LIGHT, window);

    let menu = r.a.menu().unwrap().menu(0).unwrap();
    let menu_rect = menu.rect();
    let point = center(menu_rect);
    let last_row = |r: &Rig| r.a.menu().unwrap().menu(0).unwrap().row_rect(5);
    assert!(menu.scrolls());
    let initial_y = last_row(&r).y;
    assert!(initial_y >= menu_rect.bottom());
    let wheel = last_row(&r).bottom() - menu_rect.y;
    assert_eq!(
        r.a.wheel(&mut r.gfx, r.area, point, (0.0, -wheel)),
        Outcome::Redraw
    );
    assert!(last_row(&r).bottom() <= menu_rect.bottom());
    assert_eq!(
        r.a.wheel(&mut r.gfx, r.area, point, (0.0, wheel)),
        Outcome::Redraw
    );
    assert_eq!(last_row(&r).y, initial_y);
}

#[test]
fn the_stock_menu_matches_the_old_rows_geometry_pixels_and_click_outcomes() {
    for restored in [false, true] {
        for keyboard in [false, true] {
            for (pal, scale) in [(&LIGHT, 1.0), (&DARK, 1.5)] {
                let mut r = Rig::with(
                    TextArea::with_text("abc")
                        .undo_labels("Arrière &undo", "Redo")
                        .labels(EditLabels::new("Cu&t", "C&&opy", "Paste", "Select all"))
                        .menu_look(Look::FLAT),
                );
                r.area.scale = scale;
                r.area.rect = Rect::new(285.0, 285.0, 330.0, 265.0);
                r.a.select_range(0..2);
                r.clip.text = Some("anything".into());
                if restored {
                    configure(&mut r, vec![spelling(1)], vec![]);
                    r.a.set_context_menu(None);
                }
                let readonly = scale > 1.0;
                r.a.set_read_only(readonly);
                let at = if keyboard {
                    let caret = r.caret_rect();
                    assert_eq!(r.key(KeyName::F(10), shift()), Outcome::Redraw);
                    (caret.x, caret.bottom())
                } else {
                    let at = (r.area.rect.right() - 3.0, r.area.rect.bottom() - 5.0);
                    assert_eq!(right_press(&mut r, at), Outcome::Focus);
                    at
                };
                let selected = keyboard;
                let rows = vec![
                    Item::new(MenuAction::Undo, "Arrière &undo").enabled(false),
                    Item::new(MenuAction::Redo, "Redo").enabled(false),
                    Item::new(MenuAction::Cut, "Cu&t")
                        .sep()
                        .enabled(!readonly && selected),
                    Item::new(MenuAction::Copy, "C&&opy").enabled(selected),
                    Item::new(MenuAction::Paste, "Paste").enabled(!readonly),
                    Item::new(MenuAction::SelectAll, "Select all").sep(),
                ];
                let mut old = Cascade::at(rows.into_iter().map(Node::new).collect(), at.0, at.1)
                    .with_look(Look::FLAT);
                old.key(&KeyName::Down);
                assert_eq!(r.key(KeyName::Down, none()), Outcome::Redraw);
                let ours = show(&mut r, pal, scale);
                let mut expected = Bitmap::new(ours.width, ours.height);
                let mut painter = Painter::new(&mut expected, &mut r.gfx, scale);
                painter.fill(WINDOW, pal.page);
                old.draw_in(&mut painter, pal, WINDOW);
                assert_eq!(ours.pixels, expected.pixels);
                assert_eq!(r.a.edit_menu_bounds(), Some(old.presence_bounds()));
                let stock: &Cascade<MenuAction> = r.a.menu().unwrap();
                let ours = stock.menu(0).unwrap();
                let expected = old.menu(0).unwrap();
                assert_eq!(ours.rect(), expected.rect());
                for i in 0..6 {
                    assert_eq!(ours.row_rect(i), expected.row_rect(i));
                }
                assert_eq!(r.a.menu_mut().unwrap().depth(), 1);
                assert_eq!(r.key(KeyName::Tab, none()), Outcome::Taken);
                let select_all = center(expected.row_rect(5));
                assert_eq!(r.press(select_all, none()), Outcome::Redraw);
                assert_eq!(r.a.selection(), 0..3);
                assert_eq!(r.release(select_all), Outcome::Unused);
            }
        }
    }
}

#[test]
fn configured_flat_and_tree_menus_match_the_clamped_cascade_placement() {
    let at = (WINDOW.right() - 5.0, WINDOW.bottom() - 5.0);
    for tree in [false, true] {
        for (pal, scale) in [(&LIGHT, 1.0), (&DARK, 1.5)] {
            let mut r = Rig::new("");
            configure(
                &mut r,
                vec![],
                if tree { vec![writing("")] } else { vec![] },
            );
            r.a.open_context_menu_at_with(at, &mut r.clip);
            let items = ["&Undo", "&Redo", "Cu&t", "&Copy", "&Paste", "Select &all"]
                .into_iter()
                .zip(EDIT_HINTS)
                .enumerate()
                .map(|(i, (label, hint))| {
                    let mut item = Item::new(i as u32, label).enabled(false);
                    item.hint = hint.to_owned();
                    item.separator_before = matches!(i, 2 | 5);
                    Node::new(item)
                });
            let mut nodes: Vec<_> = items.collect();
            let bmp = show(&mut r, pal, scale);
            let mut expected = Bitmap::new(bmp.width, bmp.height);
            let mut p = Painter::new(&mut expected, &mut r.gfx, scale);
            p.fill(WINDOW, pal.page);
            if tree {
                nodes.push(Node::submenu(
                    Item::new(8, "AI &writing help").sep(),
                    WRITING
                        .into_iter()
                        .zip(9..)
                        .map(|(label, id)| Node::new(Item::new(id, label)))
                        .collect(),
                ));
            }
            let mut menu = Cascade::at(nodes, at.0, at.1)
                .access_keys(true)
                .slide_to_fit();
            menu.draw_in(&mut p, pal, WINDOW);
            assert_eq!(root(&r).rect(), menu.menu(0).unwrap().rect());
            assert_eq!(bmp.pixels, expected.pixels);
        }
    }
}

#[test]
fn a_parent_hint_has_room_before_the_arrow_and_the_whole_row_opens_the_child() {
    let mut r = Rig::new("");
    let at = (40.0, 35.0);
    for pal in [&LIGHT, &DARK] {
        configure(&mut r, vec![], vec![writing("")]);
        r.a.open_context_menu_at(at);
        show(&mut r, pal, 1.0);
        let narrow = root(&r).rect().w;

        configure(&mut r, vec![], vec![writing("Ctrl+Shift+Alt+W")]);
        r.a.open_context_menu_at(at);
        let hinted = show(&mut r, pal, 1.0);
        let row = root(&r).row_rect(6);
        let wide = root(&r).rect().w;
        assert!(wide > narrow);

        configure(&mut r, vec![], vec![writing("")]);
        r.a.open_context_menu_at(at);
        let Some(Popup::Tree(tree)) = r.a.menu.take() else {
            panic!("tree")
        };
        r.a.menu = Some(Popup::Tree(tree.min_width(wide)));
        let no_hint = show(&mut r, pal, 1.0);
        assert_eq!(root(&r).row_rect(6), row);
        let pixel = |b: &Bitmap, x: usize, y: usize| {
            let at = (y * b.width as usize + x) * 4;
            <[u8; 4]>::try_from(&b.pixels[at..at + 4]).unwrap()
        };
        let mut hint_diff = false;
        let mut arrow_drawn = false;
        for y in (row.y + 2.0) as usize..(row.bottom() - 2.0) as usize {
            for x in (row.right() - 108.0) as usize..(row.right() - 27.0) as usize {
                hint_diff |= pixel(&hinted, x, y) != pixel(&no_hint, x, y);
            }
            for x in (row.right() - 20.0) as usize..(row.right() - 5.0) as usize {
                let ink = pixel(&hinted, x, y);
                assert_eq!(ink, pixel(&no_hint, x, y));
                arrow_drawn |= ink != pixel(&hinted, (row.right() - 23.0) as usize, y);
            }
        }
        assert!(hint_diff && arrow_drawn);

        configure(&mut r, vec![], vec![writing("Ctrl+Shift+Alt+W")]);
        r.a.open_context_menu_at(at);
        show(&mut r, pal, 1.0);
        let at_hint = (row.right() - 48.0, row.cy());
        assert_eq!(r.press(at_hint, none()), Outcome::Taken);
        assert_eq!(r.release(at_hint), Outcome::Redraw);
        show(&mut r, pal, 1.0);
        let point = center(child(&r).unwrap().row_rect(0));
        assert_eq!(r.press(point, none()), Outcome::Taken);
        assert_eq!(r.release(point), Outcome::AppMenu(9));
    }
}

/// The specimen puts the flat spelling menu and the writing submenu side by side.
/// Run with `cargo test -p mdshared-ui textarea_context_menu_sheet -- --ignored`.
#[test]
#[ignore]
fn textarea_context_menu_sheet() {
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"),
        std::path::PathBuf::from,
    );
    let out = target.join("specimen");
    std::fs::create_dir_all(&out).unwrap();
    let window = Rect::new(0.0, 0.0, 730.0, 510.0);
    for (scale, suffix) in [(1.0, "100"), (1.5, "150")] {
        for (pal, name) in [(&LIGHT, "light"), (&DARK, "dark")] {
            let mut bitmap = Bitmap::new((window.w * scale) as u32, (window.h * scale) as u32);
            let mut r = Rig::new("Somthing in a draft");
            r.a.select_range(0..8);
            configure(&mut r, vec![spelling(3)], vec![]);
            r.a.open_context_menu_at((35.0, 38.0));
            {
                let mut p = Painter::new(&mut bitmap, &mut r.gfx, scale);
                p.fill(window, pal.page);
                r.a.draw_menu(&mut p, pal, window);
            }
            configure(&mut r, vec![spelling(2)], vec![writing("Alt+W")]);
            r.a.open_context_menu_at((300.0, 38.0));
            r.key(KeyName::Char('w'), none());
            let mut p = Painter::new(&mut bitmap, &mut r.gfx, scale);
            r.a.draw_menu(&mut p, pal, window);
            bitmap
                .write_png(&out.join(format!("textarea-app-menu-{name}-{suffix}.png")))
                .unwrap();
        }
    }
}

#[cfg(feature = "host")]
#[test]
fn hosted_menu_key_repeat_focus_and_outside_press_route_with_popup_damage() {
    use super::hosted::Damage;
    use crate::host::{Button, Event, KeyPress};

    fn route(r: &mut Rig, event: Event, focused: bool) -> (Outcome, bool) {
        let now = r.clock.later(10);
        r.a.route(&mut r.gfx, r.area, focused, none(), now, &event)
    }

    let mut r = Rig::new("abc");
    r.area.rect = Rect::new(35.0, 45.0, 140.0, 100.0);
    configure(&mut r, vec![], vec![writing("")]);
    r.a.set_caret(3);
    let menu_key = Event::MenuKey {
        mods: none(),
        repeat: false,
    };
    assert_eq!(
        route(&mut r, menu_key.clone(), false),
        (Outcome::Unused, false)
    );
    assert_eq!(route(&mut r, menu_key, true), (Outcome::Redraw, false));
    show(&mut r, &LIGHT, 1.0);
    let (x, y) = (root(&r).rect().x, root(&r).rect().y);
    assert_eq!((x, y), (51.0, 61.0));
    assert_eq!(r.a.caret(), (3, 3));

    let key = |ch, repeat| {
        Event::Key(KeyPress {
            name: Some(KeyName::Char(ch)),
            mods: none(),
            text: Some(ch.to_string()),
            repeat,
        })
    };
    let before = r.a.edit_menu_bounds();
    assert_eq!(route(&mut r, key('w', true), true), (Outcome::Taken, false));
    assert!(child(&r).is_none());
    assert_eq!(
        route(&mut r, key('w', false), true),
        (Outcome::Redraw, false)
    );
    assert_eq!(r.a.damage(r.area.rect, before, true), Damage::All);
    show(&mut r, &LIGHT, 1.0);
    let with_child = r.a.edit_menu_bounds().unwrap();
    assert!(with_child.right() > before.unwrap().right());
    assert!(with_child.right() > r.area.rect.right());
    assert_eq!(
        route(&mut r, Event::Text("typing".into()), true),
        (Outcome::Taken, false)
    );
    assert_eq!(route(&mut r, key('r', true), true), (Outcome::Taken, false));
    assert_eq!(r.a.text(), "abc");
    assert_eq!(
        route(&mut r, key('r', false), true),
        (Outcome::AppMenu(9), false)
    );
    assert_eq!(route(&mut r, key('r', true), true), (Outcome::Taken, false));
    assert_eq!(r.a.text(), "abc");
    assert_eq!(
        r.a.damage(r.area.rect, Some(with_child), true),
        Damage::Rects([Some(r.area.rect), Some(with_child), None]),
    );
    assert_eq!(r.a.deadline(), None);

    r.a.open_context_menu_at((x, y));
    show(&mut r, &LIGHT, 1.0);
    let shown = r.a.edit_menu_bounds().unwrap();
    let off = Event::Press {
        x: 600.0,
        y: 545.0,
        button: Button::Right,
        clicks: 1,
    };
    let (outcome, redraw) = route(&mut r, off, true);
    assert_eq!((outcome, redraw), (Outcome::Unused, true));
    assert_eq!(
        r.a.damage(r.area.rect, Some(shown), redraw),
        Damage::Rects([Some(r.area.rect), Some(shown), None]),
    );

    r.a.open_context_menu_at((x, y));
    assert_eq!(
        route(&mut r, Event::Focus(false), false),
        (Outcome::Unused, true)
    );
    assert!(!r.a.menu_open());
    assert_eq!(r.a.deadline(), None);
}

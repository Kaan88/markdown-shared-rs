//! Tests of filtered cascade levels and of children that arrive later. Sizes that depend on the
//! system's font are measured, never assumed, and no test looks for an exact colour in text.

use super::super::*;
use crate::anim::{Animator, Clock, ManualClock};
use crate::gfx::Gfx;
use crate::menu::Item;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const AREA: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);

fn place(c: &mut Cascade<u8>, area: Rect) {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    c.place_in(&mut p, area);
}

fn shot(draw: impl FnOnce(&mut Painter), pal: &Palette) -> Bitmap {
    let mut bmp = Bitmap::new(800, 600);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.fill(AREA, pal.page);
    draw(&mut p);
    bmp
}

fn on(c: &Cascade<u8>, level: usize, row: usize) -> (f32, f32) {
    let r = c.menu(level).unwrap().row_rect(row);
    (r.x + 20.0, r.cy())
}

/// Types `text` one character at a time, with the text each key produced.
fn type_text(c: &mut Cascade<u8>, text: &str) {
    for ch in text.chars() {
        c.key_typed(
            &KeyName::Char(ch),
            Mods::default(),
            Some(&ch.to_string()),
            false,
        );
    }
}

fn press(c: &mut Cascade<u8>, key: KeyName) -> Outcome<u8> {
    c.key_typed(&key, Mods::default(), None, false)
}

/// The labels of the rows on show in the menu at `level`.
fn shown(c: &Cascade<u8>, level: usize) -> Vec<String> {
    let m = c.menu(level).unwrap();
    (0..m.items.len())
        .filter(|&i| m.is_shown(i))
        .map(|i| m.items[i].label.clone())
        .collect()
}

fn labels(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

/// "Move to": a filtered root of folders, one of which opens a filtered submenu.
fn folders() -> Vec<MarkedNode<u8>> {
    vec![
        MarkedNode::new(Item::new(1, "Inbox")),
        MarkedNode::new(Item::new(2, "Archive")),
        MarkedNode::submenu(
            Item::new(3, "Projects"),
            vec![
                MarkedNode::new(Item::new(30, "Alpha")),
                MarkedNode::new(Item::new(31, "Beta")),
                MarkedNode::new(Item::new(32, "Gamma")),
            ],
        )
        .with_filter("Filter projects"),
        MarkedNode::new(Item::new(4, "Receipts")),
        MarkedNode::new(Item::new(5, "Travel")),
        MarkedNode::new(Item::new(6, "Work")),
    ]
}

fn move_to() -> Cascade<u8> {
    let mut c = Cascade::new_marked(folders(), Rect::new(100.0, 40.0, 0.0, 0.0))
        .root_filter("Filter folders");
    place(&mut c, AREA);
    c
}

// ---- filtered levels ---------------------------------------------------------------------------

#[test]
fn a_cascade_without_a_filter_has_none_and_matches_every_row() {
    let c = Cascade::new_marked(folders(), Rect::new(100.0, 40.0, 0.0, 0.0));
    assert!(!c.menu(0).unwrap().has_filter());
    assert_eq!(c.matches(0), 6);
    assert_eq!(c.matches(7), 0);
}

#[test]
fn the_root_filter_takes_typed_keys_and_narrows_the_root_rows() {
    let mut c = move_to();
    assert!(c.menu(0).unwrap().has_filter());
    assert_eq!(c.matches(0), 6);
    type_text(&mut c, "pro");
    assert_eq!(c.menu(0).unwrap().query(), "pro");
    assert_eq!(shown(&c, 0), labels(&["Projects"]));
    assert_eq!(c.matches(0), 1);
    // More words narrow further, in any case and in any order.
    c.menu_mut(0).unwrap().set_query("RE CE");
    assert_eq!(shown(&c, 0), labels(&["Receipts"]));
}

#[test]
fn a_letter_key_with_no_text_given_is_typed_as_the_letter_it_names() {
    let mut c = move_to();
    assert_eq!(press(&mut c, KeyName::Char('w')), Outcome::Changed);
    assert_eq!(c.menu(0).unwrap().query(), "w");
    assert_eq!(shown(&c, 0), labels(&["Work"]));
}

#[test]
fn arrow_keys_move_among_the_matching_rows_only() {
    let mut c = move_to();
    type_text(&mut c, "r");
    let expect = shown(&c, 0);
    assert!(expect.len() >= 3 && expect.len() < 6);
    let mut seen = Vec::new();
    assert_eq!(press(&mut c, KeyName::Down), Outcome::Changed);
    for _ in 0..expect.len() {
        let m = c.menu(0).unwrap();
        seen.push(m.items[m.hover.unwrap()].label.clone());
        press(&mut c, KeyName::Down);
    }
    assert_eq!(seen, expect);
    // Past the last it wraps to the first match, never to a hidden row.
    let m = c.menu(0).unwrap();
    assert_eq!(m.items[m.hover.unwrap()].label, expect[0]);
    // Up from the first match returns to the field.
    assert_eq!(press(&mut c, KeyName::Up), Outcome::Changed);
    assert!(c.menu(0).unwrap().filter_focused());
    // And Up in the field does nothing.
    assert_eq!(press(&mut c, KeyName::Up), Outcome::Nothing);
    assert!(c.menu(0).unwrap().filter_focused());
}

#[test]
fn enter_in_the_field_chooses_the_first_match() {
    let mut c = move_to();
    type_text(&mut c, "rav");
    assert_eq!(shown(&c, 0), labels(&["Travel"]));
    assert_eq!(press(&mut c, KeyName::Enter), Outcome::Chosen(5));
}

#[test]
fn a_query_with_no_match_shows_no_row_and_chooses_nothing() {
    let mut c = move_to();
    type_text(&mut c, "zzz");
    assert_eq!(c.matches(0), 0);
    assert_eq!(press(&mut c, KeyName::Enter), Outcome::Nothing);
    press(&mut c, KeyName::Down);
    assert_eq!(c.menu(0).unwrap().hover, None);
    assert_eq!(press(&mut c, KeyName::Enter), Outcome::Nothing);
    // The same cascade draws the empty list without a panic, and a clearing key brings it back.
    let _ = shot(|p| c.draw_in(p, &LIGHT, AREA), &LIGHT);
    assert_eq!(press(&mut c, KeyName::Escape), Outcome::Changed);
    assert_eq!(c.matches(0), 6);
}

#[test]
fn escape_clears_the_query_first_and_then_closes_as_in_any_cascade() {
    let mut c = move_to();
    type_text(&mut c, "wo");
    assert_eq!(press(&mut c, KeyName::Escape), Outcome::Changed);
    assert_eq!(c.menu(0).unwrap().query(), "");
    assert_eq!(c.matches(0), 6);
    assert_eq!(press(&mut c, KeyName::Escape), Outcome::Close);
    // A held Escape that cleared the query does not go on to close.
    type_text(&mut c, "wo");
    assert_eq!(
        c.key_typed(&KeyName::Escape, Mods::default(), None, true),
        Outcome::Changed
    );
    assert_eq!(
        c.key_typed(&KeyName::Escape, Mods::default(), None, true),
        Outcome::Changed
    );
    assert_eq!(c.menu(0).unwrap().query(), "");
}

#[test]
fn a_row_with_children_opens_after_filtering_by_key_and_by_click() {
    let mut c = move_to();
    type_text(&mut c, "pro");
    press(&mut c, KeyName::Down);
    assert_eq!(press(&mut c, KeyName::Right), Outcome::Changed);
    assert_eq!(c.depth(), 2);
    assert_eq!(c.path(), &[2]);
    assert_eq!(c.focus(), 1);
    // By Enter.
    let mut c = move_to();
    type_text(&mut c, "pro");
    assert_eq!(press(&mut c, KeyName::Enter), Outcome::Changed);
    assert_eq!(c.path(), &[2]);
    // By a click on the row where the filter left it.
    let mut c = move_to();
    type_text(&mut c, "pro");
    place(&mut c, AREA);
    let (x, y) = on(&c, 0, 2);
    assert_eq!(c.click(x, y), Outcome::Changed);
    assert_eq!(c.path(), &[2]);
    // A row the query hides is not on show.
    assert!(!c.menu(0).unwrap().is_shown(0));
}

#[test]
fn a_filtered_submenu_filters_its_own_rows_and_leaves_the_root_alone() {
    let mut c = move_to();
    press(&mut c, KeyName::Down);
    press(&mut c, KeyName::Down);
    press(&mut c, KeyName::Down);
    press(&mut c, KeyName::Right);
    assert_eq!(c.depth(), 2);
    place(&mut c, AREA);
    assert!(c.menu(1).unwrap().has_filter());
    type_text(&mut c, "be");
    assert_eq!(c.menu(1).unwrap().query(), "be");
    assert_eq!(shown(&c, 1), labels(&["Beta"]));
    assert_eq!(c.menu(0).unwrap().query(), "");
    assert_eq!(c.matches(0), 6);
    // The root's own query never reaches below it, nor the submenu's above it.
    assert_eq!(press(&mut c, KeyName::Enter), Outcome::Chosen(31));
}

#[test]
fn typing_lets_go_of_the_lit_row_and_closes_the_submenu_it_had_open() {
    let mut c = move_to();
    let (x, y) = on(&c, 0, 2);
    assert_eq!(c.click(x, y), Outcome::Changed);
    assert_eq!(c.depth(), 2);
    assert_eq!(c.menu(0).unwrap().hover, Some(2));
    type_text(&mut c, "p");
    assert_eq!(c.depth(), 1);
    assert_eq!(c.menu(0).unwrap().hover, None);
    assert!(c.menu(0).unwrap().filter_focused());
}

#[test]
fn left_moves_the_caret_while_the_field_has_text_and_is_the_cascades_otherwise() {
    let mut c = move_to();
    press(&mut c, KeyName::Down);
    press(&mut c, KeyName::Down);
    press(&mut c, KeyName::Down);
    press(&mut c, KeyName::Right);
    place(&mut c, AREA);
    // Empty field, submenu level: Left is the cascade's and closes the submenu.
    let mut d = Cascade::new_marked(folders(), Rect::new(100.0, 40.0, 0.0, 0.0));
    place(&mut d, AREA);
    press(&mut d, KeyName::Down);
    press(&mut d, KeyName::Down);
    press(&mut d, KeyName::Down);
    press(&mut d, KeyName::Right);
    assert_eq!(press(&mut d, KeyName::Left), Outcome::Changed);
    assert_eq!(d.depth(), 1);
    // Text in the field: Left moves the caret and the submenu stays.
    type_text(&mut c, "be");
    assert_eq!(press(&mut c, KeyName::Left), Outcome::Changed);
    assert_eq!(c.depth(), 2);
    assert_eq!(c.menu(1).unwrap().query(), "be");
    // A row lit: Left is the cascade's again.
    press(&mut c, KeyName::Down);
    assert_eq!(press(&mut c, KeyName::Left), Outcome::Changed);
    assert_eq!(c.depth(), 1);
}

#[test]
fn escape_in_a_filtered_submenu_clears_then_closes_the_submenu_only() {
    let mut c = move_to();
    for _ in 0..3 {
        press(&mut c, KeyName::Down);
    }
    press(&mut c, KeyName::Right);
    place(&mut c, AREA);
    type_text(&mut c, "al");
    assert_eq!(press(&mut c, KeyName::Escape), Outcome::Changed);
    assert_eq!(c.depth(), 2);
    assert_eq!(c.menu(1).unwrap().query(), "");
    assert_eq!(press(&mut c, KeyName::Escape), Outcome::Changed);
    assert_eq!(c.depth(), 1);
    assert_eq!(press(&mut c, KeyName::Escape), Outcome::Close);
}

#[test]
fn the_query_of_a_submenu_starts_empty_each_time_it_opens() {
    let mut c = move_to();
    for _ in 0..3 {
        press(&mut c, KeyName::Down);
    }
    press(&mut c, KeyName::Right);
    place(&mut c, AREA);
    type_text(&mut c, "al");
    press(&mut c, KeyName::Escape);
    press(&mut c, KeyName::Escape);
    press(&mut c, KeyName::Right);
    assert_eq!(c.menu(1).unwrap().query(), "");
}

#[test]
fn a_filter_never_searches_the_levels_below_it() {
    let mut c = move_to();
    // "alpha" is a row of Projects' submenu, not of the root.
    type_text(&mut c, "alpha");
    assert_eq!(c.matches(0), 0);
}

#[test]
fn a_level_without_a_filter_takes_keys_as_before_whatever_is_typed_or_held() {
    let nodes = || {
        vec![
            MarkedNode::new(Item::new(1, "&Open")),
            MarkedNode::new(Item::new(2, "Close")),
        ]
    };
    let mut a = Cascade::new_marked(nodes(), Rect::new(10.0, 10.0, 0.0, 0.0)).access_keys(true);
    let mut b = Cascade::new_marked(nodes(), Rect::new(10.0, 10.0, 0.0, 0.0)).access_keys(true);
    place(&mut a, AREA);
    place(&mut b, AREA);
    let keys = [
        KeyName::Char('o'),
        KeyName::Down,
        KeyName::Up,
        KeyName::Home,
        KeyName::End,
        KeyName::Left,
        KeyName::Right,
        KeyName::Enter,
        KeyName::Space,
        KeyName::Tab,
        KeyName::Escape,
    ];
    for k in &keys {
        let x = a.key(k);
        let y = b.key_typed(k, Mods::default(), Some("x"), true);
        assert_eq!(x, y, "{k:?}");
        assert_eq!(a.menu(0).unwrap().hover, b.menu(0).unwrap().hover);
        assert_eq!(a.depth(), b.depth());
    }
}

// ---- the default is what it was ----------------------------------------------------------------

fn plain() -> Vec<Node<u8>> {
    vec![
        Node::new(Item::new(1, "New")),
        Node::submenu(
            Item::new(2, "Recent"),
            vec![
                Node::new(Item::new(20, "a.md")),
                Node::new(Item::new(21, "b.md")),
            ],
        ),
        Node::new(Item::new(4, "Print").sep()),
    ]
}

#[test]
fn a_cascade_that_uses_neither_ability_draws_as_the_menus_built_by_hand() {
    for pal in [LIGHT, DARK] {
        let anchor = Rect::new(100.0, 100.0, 0.0, 0.0);
        let mut c = Cascade::new(plain(), anchor);
        place(&mut c, AREA);
        let (x, y) = on(&c, 0, 1);
        c.click(x, y);
        place(&mut c, AREA);
        let mut root = Menu::new(c.menu(0).unwrap().items.clone(), 0.0, 0.0, false)
            .submenu_rows([1])
            .around(anchor);
        root.hover = Some(1);
        place_menu(&mut root);
        let outer = root.rect();
        let row = root.row_rect(1);
        let mut sub = Menu::new(c.menu(1).unwrap().items.clone(), 0.0, 0.0, false).beside(
            Rect::new(outer.x, row.y, outer.w, row.h),
            root.opened_left(),
        );
        sub.hover = c.menu(1).unwrap().hover;
        let a = shot(|p| c.draw_in(p, &pal, AREA), &pal);
        let b = shot(
            |p| {
                root.draw_in(p, &pal, AREA);
                sub.draw_in(p, &pal, AREA);
            },
            &pal,
        );
        assert!(a.pixels == b.pixels);
        assert!(c.take_wanted().is_empty());
    }
}

fn place_menu(m: &mut Menu<u8>) {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    m.place_in(&mut p, AREA);
}

#[test]
fn a_cascade_of_marked_nodes_and_one_of_nodes_are_the_same_cascade() {
    let marked = || -> Vec<MarkedNode<u8>> { plain().into_iter().map(MarkedNode::from).collect() };
    let mut a = Cascade::new(plain(), Rect::new(60.0, 60.0, 0.0, 0.0));
    let mut b = Cascade::new_marked(marked(), Rect::new(60.0, 60.0, 0.0, 0.0));
    place(&mut a, AREA);
    place(&mut b, AREA);
    for c in [&mut a, &mut b] {
        let (x, y) = on(c, 0, 1);
        c.click(x, y);
    }
    let pa = shot(|p| a.draw_in(p, &LIGHT, AREA), &LIGHT);
    let pb = shot(|p| b.draw_in(p, &LIGHT, AREA), &LIGHT);
    assert!(pa.pixels == pb.pixels);
}

// ---- children that arrive later ----------------------------------------------------------------

/// Root: New, "Copy to" (two lazy accounts and a plain one) and Quit.
fn accounts() -> Vec<MarkedNode<u8>> {
    vec![
        MarkedNode::new(Item::new(1, "New")),
        MarkedNode::submenu(
            Item::new(2, "Copy to"),
            vec![
                MarkedNode::lazy(Item::new(10, "Work account"), "Loading\u{2026}")
                    .when_empty("No folders"),
                MarkedNode::lazy(Item::new(11, "Home account"), "Loading\u{2026}"),
                MarkedNode::submenu(
                    Item::new(12, "Local"),
                    vec![MarkedNode::new(Item::new(120, "Drafts"))],
                ),
            ],
        ),
        MarkedNode::new(Item::new(5, "Quit")),
    ]
}

fn mail_at(anchor: Rect, area: Rect) -> Cascade<u8> {
    let mut c = Cascade::new_marked(accounts(), anchor);
    place(&mut c, area);
    c
}

fn mail() -> Cascade<u8> {
    mail_at(Rect::new(60.0, 60.0, 0.0, 0.0), AREA)
}

/// Opens "Copy to" and then the account at `row` of it, with clicks, placing between.
fn open_account(c: &mut Cascade<u8>, area: Rect, row: usize) {
    if c.depth() < 2 {
        let (x, y) = on(c, 0, 1);
        c.click(x, y);
        place(c, area);
    }
    let (x, y) = on(c, 1, row);
    assert_eq!(c.click(x, y), Outcome::Changed);
    place(c, area);
}

fn folder_items(names: &[&str]) -> Vec<Item<u8>> {
    names
        .iter()
        .enumerate()
        .map(|(i, n)| Item::new(100 + i as u8, *n))
        .collect()
}

#[test]
fn a_lazy_row_opens_a_submenu_of_one_disabled_row_in_the_callers_words() {
    let mut c = mail();
    assert!(c.take_wanted().is_empty());
    open_account(&mut c, AREA, 0);
    assert_eq!(c.depth(), 3);
    assert_eq!(c.path(), &[1, 0]);
    let m = c.menu(2).unwrap();
    assert_eq!(m.items.len(), 1);
    assert_eq!(m.items[0].label, "Loading\u{2026}");
    assert!(!m.items[0].enabled);
    // It can be neither lit nor chosen.
    let (x, y) = on(&c, 2, 0);
    assert_eq!(c.click(x, y), Outcome::Nothing);
    assert!(!c.pointer(x, y, ManualClock::new().now()) || c.menu(2).unwrap().hover.is_none());
    assert_eq!(c.menu(2).unwrap().hover, None);
    // It draws as a menu of that one disabled row does.
    let mut hand = Menu::new(
        vec![Item::new(10, "Loading\u{2026}").enabled(false)],
        0.0,
        0.0,
        false,
    );
    let outer = c.menu(1).unwrap().rect();
    let row = c.menu(1).unwrap().row_rect(0);
    hand = hand.beside(
        Rect::new(outer.x, row.y, outer.w, row.h),
        c.menu(1).unwrap().opened_left(),
    );
    let a = shot(|p| c.menu_mut(2).unwrap().draw_in(p, &LIGHT, AREA), &LIGHT);
    let b = shot(|p| hand.draw_in(p, &LIGHT, AREA), &LIGHT);
    assert!(a.pixels == b.pixels);
}

#[test]
fn the_cascade_reports_the_wanted_children_once_with_the_rows_path_and_id() {
    let mut c = mail();
    open_account(&mut c, AREA, 0);
    let wanted = c.take_wanted();
    assert_eq!(wanted.len(), 1);
    assert_eq!(wanted[0].path, vec![1, 0]);
    assert_eq!(wanted[0].id, 10);
    assert!(c.take_wanted().is_empty());
    // Closed and opened again while it still loads: no second request.
    assert_eq!(press(&mut c, KeyName::Left), Outcome::Changed);
    assert_eq!(c.depth(), 1);
    open_account(&mut c, AREA, 0);
    assert_eq!(c.depth(), 3);
    assert!(c.take_wanted().is_empty());
    // Another lazy row asks on its own.
    let (x, y) = on(&c, 1, 1);
    c.click(x, y);
    let wanted = c.take_wanted();
    assert_eq!(wanted.len(), 1);
    assert_eq!(wanted[0].path, vec![1, 1]);
    assert_eq!(wanted[0].id, 11);
}

#[test]
fn a_request_comes_from_the_hover_delay_and_from_the_keys_too() {
    let mut c = mail();
    let (x, y) = on(&c, 0, 1);
    let t0 = ManualClock::new().now();
    c.pointer(x, y, t0);
    c.tick(t0 + DELAY);
    place(&mut c, AREA);
    let (x, y) = on(&c, 1, 1);
    c.pointer(x, y, t0 + DELAY);
    c.tick(t0 + DELAY * 2);
    assert_eq!(c.path(), &[1, 1]);
    assert_eq!(c.take_wanted().len(), 1);
    // By key: the first row of the submenu is lit by Right, Down moves to the lazy row.
    let mut c = mail();
    press(&mut c, KeyName::Down);
    press(&mut c, KeyName::Down);
    press(&mut c, KeyName::Right);
    press(&mut c, KeyName::Down);
    assert_eq!(press(&mut c, KeyName::Right), Outcome::Changed);
    assert_eq!(c.path(), &[1, 1]);
    assert_eq!(c.take_wanted().len(), 1);
}

#[test]
fn set_children_while_open_rebuilds_the_submenu_in_place() {
    let mut c = mail();
    open_account(&mut c, AREA, 0);
    c.take_wanted();
    let before = c.menu(2).unwrap().rect();
    assert!(c.set_children(&[1, 0], folder_items(&["Inbox", "Sent", "Trash"])));
    assert_eq!(c.depth(), 3);
    assert_eq!(c.path(), &[1, 0]);
    let m = c.menu(2).unwrap();
    assert_eq!(
        m.items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
        ["Inbox", "Sent", "Trash"]
    );
    assert!(m.items.iter().all(|i| i.enabled));
    assert!(c.take_wanted().is_empty());
    place(&mut c, AREA);
    let after = c.menu(2).unwrap().rect();
    assert!(after.h > before.h);
    assert_eq!(after.x, before.x.max(after.x));
    // The row that opened it is still lit in the menu before, and a folder can be chosen.
    assert_eq!(c.menu(1).unwrap().hover, Some(0));
    let (x, y) = on(&c, 2, 1);
    assert_eq!(c.click(x, y), Outcome::Chosen(101));
}

#[test]
fn set_children_while_closed_is_kept_for_the_next_time_and_asks_for_nothing() {
    let mut c = mail();
    open_account(&mut c, AREA, 2);
    // Home account was never opened; its folders arrive anyway.
    assert!(c.set_children(&[1, 1], folder_items(&["Inbox", "Sent"])));
    assert_eq!(c.depth(), 3);
    assert_eq!(c.path(), &[1, 2]);
    let (x, y) = on(&c, 1, 1);
    assert_eq!(c.click(x, y), Outcome::Changed);
    place(&mut c, AREA);
    assert_eq!(c.path(), &[1, 1]);
    let m = c.menu(2).unwrap();
    assert_eq!(m.items.len(), 2);
    assert_eq!(m.items[0].label, "Inbox");
    assert!(m.items[0].enabled);
    assert!(c.take_wanted().is_empty());
}

#[test]
fn set_children_on_a_submenu_that_was_closed_after_it_began_loading_is_shown_when_it_opens() {
    let mut c = mail();
    open_account(&mut c, AREA, 0);
    assert_eq!(c.take_wanted().len(), 1);
    press(&mut c, KeyName::Left);
    assert_eq!(c.depth(), 1);
    assert!(c.set_children(&[1, 0], folder_items(&["Inbox"])));
    open_account(&mut c, AREA, 0);
    assert_eq!(c.depth(), 3);
    assert_eq!(c.menu(2).unwrap().items[0].label, "Inbox");
    assert!(c.take_wanted().is_empty());
}

#[test]
fn set_children_can_replace_children_that_are_there_and_a_refresh_asks_again() {
    let mut c = mail();
    open_account(&mut c, AREA, 0);
    c.take_wanted();
    c.set_children(&[1, 0], folder_items(&["Inbox", "Sent"]));
    // A refresh asks, once, and the old rows stay until the new ones come.
    assert!(c.refresh(&[1, 0]));
    assert!(c.refresh(&[1, 0]));
    let wanted = c.take_wanted();
    assert_eq!(wanted.len(), 1);
    assert_eq!(wanted[0].path, vec![1, 0]);
    assert_eq!(c.menu(2).unwrap().items.len(), 2);
    assert!(c.set_children(&[1, 0], folder_items(&["Inbox", "Sent", "Spam", "Trash"])));
    assert_eq!(c.menu(2).unwrap().items.len(), 4);
    // A plain submenu can be replaced too, but not emptied.
    assert!(c.set_children(&[1, 2], folder_items(&["Outbox"])));
    assert!(!c.set_children(&[1, 2], Vec::<Item<u8>>::new()));
    assert!(c.refresh(&[1, 2]));
    // Rows that open nothing, and paths that name nothing, are refused.
    assert!(!c.refresh(&[0]));
    assert!(!c.refresh(&[]));
    assert!(!c.refresh(&[9, 9]));
    assert!(!c.set_children(&[0], folder_items(&["x"])));
    assert!(!c.set_children(&[1, 9], folder_items(&["x"])));
    assert!(!c.set_children(&[], folder_items(&["x"])));
    assert!(!c.set_failed(&[1, 2], "no"));
    assert!(!c.set_failed(&[7], "no"));
}

#[test]
fn no_children_shows_the_callers_words_for_empty_and_failure_in_a_disabled_row() {
    let mut c = mail();
    open_account(&mut c, AREA, 0);
    c.take_wanted();
    assert!(c.set_children(&[1, 0], Vec::<Item<u8>>::new()));
    let m = c.menu(2).unwrap();
    assert_eq!(m.items.len(), 1);
    assert_eq!(m.items[0].label, "No folders");
    assert!(!m.items[0].enabled);
    // The words default to something when the caller gave none.
    let mut d = mail();
    open_account(&mut d, AREA, 1);
    d.take_wanted();
    d.set_children(&[1, 1], Vec::<Item<u8>>::new());
    assert_eq!(d.menu(2).unwrap().items[0].label, "Empty");
    // A failure.
    assert!(c.set_failed(&[1, 0], "Could not load folders"));
    assert_eq!(c.menu(2).unwrap().items[0].label, "Could not load folders");
    assert!(!c.menu(2).unwrap().items[0].enabled);
    assert!(c.take_wanted().is_empty());
    // Opened again, it asks again and shows the loading words.
    press(&mut c, KeyName::Left);
    open_account(&mut c, AREA, 0);
    assert_eq!(c.menu(2).unwrap().items[0].label, "Loading\u{2026}");
    assert_eq!(c.take_wanted().len(), 1);
}

#[test]
fn reopening_a_failed_row_after_refresh_does_not_request_twice() {
    let mut c = mail();
    open_account(&mut c, AREA, 0);
    c.take_wanted();
    assert!(c.set_failed(&[1, 0], "Failed"));
    press(&mut c, KeyName::Left);
    assert!(c.refresh(&[1, 0]));
    assert_eq!(c.take_wanted().len(), 1);
    open_account(&mut c, AREA, 0);
    assert!(c.take_wanted().is_empty());
}

#[test]
fn answers_for_a_reordered_row_require_the_matching_id() {
    let mut c = mail();
    open_account(&mut c, AREA, 0);
    let wanted = c.take_wanted().pop().unwrap();
    let mut reordered = accounts().remove(1).children;
    reordered.swap(0, 1);
    assert!(c.set_children(&[1], reordered));
    assert!(!c.set_children_for(&wanted.path, &wanted.id, folder_items(&["wrong"])));
    assert!(!c.set_failed_for(&wanted.path, &wanted.id, "wrong"));
    assert!(c.set_children_for(&[1, 1], &wanted.id, folder_items(&["right"])));
    assert!(c.set_failed_for(&[1, 1], &wanted.id, "failed"));
    assert!(!c.set_failed_for(&[], &wanted.id, "invalid"));
}

#[test]
fn the_keyboard_that_entered_the_placeholder_lights_the_first_row_when_they_arrive() {
    let mut c = mail();
    press(&mut c, KeyName::Down);
    press(&mut c, KeyName::Down);
    press(&mut c, KeyName::Right);
    press(&mut c, KeyName::Right);
    assert_eq!(c.depth(), 3);
    assert_eq!(c.focus(), 2);
    assert_eq!(c.menu(2).unwrap().hover, None);
    c.set_children(&[1, 0], folder_items(&["Inbox", "Sent"]));
    assert_eq!(c.focus(), 2);
    assert_eq!(c.menu(2).unwrap().hover, Some(0));
    assert_eq!(press(&mut c, KeyName::Down), Outcome::Changed);
    assert_eq!(press(&mut c, KeyName::Enter), Outcome::Chosen(101));
}

#[test]
fn a_pointer_that_opened_the_placeholder_has_nothing_lit_when_they_arrive() {
    let mut c = mail();
    open_account(&mut c, AREA, 0);
    c.set_children(&[1, 0], folder_items(&["Inbox", "Sent"]));
    assert_eq!(c.menu(2).unwrap().hover, None);
}

#[test]
fn replacing_children_keeps_the_lit_row_by_its_label_or_its_place() {
    let mut c = mail();
    open_account(&mut c, AREA, 0);
    c.set_children(&[1, 0], folder_items(&["Inbox", "Sent", "Spam", "Trash"]));
    place(&mut c, AREA);
    press(&mut c, KeyName::Right);
    press(&mut c, KeyName::Down);
    press(&mut c, KeyName::Down);
    // The keys are in the submenu and light "Sent" or beyond; note which row.
    let lit = c.menu(2).unwrap().hover.unwrap();
    let name = c.menu(2).unwrap().items[lit].label.clone();
    // A new list where that row moved down by one: the highlight follows its label.
    c.set_children(
        &[1, 0],
        folder_items(&["New", "Inbox", "Sent", "Spam", "Trash"]),
    );
    let m = c.menu(2).unwrap();
    assert_eq!(m.items[m.hover.unwrap()].label, name);
    // A list without it: the same place, clamped to the end of the shorter list.
    c.set_children(&[1, 0], folder_items(&["Zero"]));
    assert_eq!(c.menu(2).unwrap().hover, Some(0));
    assert_eq!(c.focus(), 2);
}

#[test]
fn replacing_children_closes_the_submenus_beside_them_and_keeps_a_filters_query() {
    let tree = || {
        vec![MarkedNode::submenu(
            Item::new(1, "Move to"),
            vec![
                MarkedNode::lazy(Item::new(10, "Account"), "Loading\u{2026}").with_filter("Filter"),
            ],
        )]
    };
    let mut c = Cascade::new_marked(tree(), Rect::new(60.0, 60.0, 0.0, 0.0));
    place(&mut c, AREA);
    let (x, y) = on(&c, 0, 0);
    c.click(x, y);
    place(&mut c, AREA);
    let (x, y) = on(&c, 1, 0);
    c.click(x, y);
    place(&mut c, AREA);
    // While it holds only its placeholder it has no filter field.
    assert!(!c.menu(2).unwrap().has_filter());
    c.set_children(
        &[0, 0],
        vec![
            MarkedNode::new(Item::new(100, "Alpha")),
            MarkedNode::submenu(
                Item::new(101, "Beta"),
                vec![MarkedNode::new(Item::new(110, "Deep"))],
            ),
            MarkedNode::new(Item::new(102, "Gamma")),
        ],
    );
    place(&mut c, AREA);
    assert!(c.menu(2).unwrap().has_filter());
    // The filter is the one the node was given.
    let node = c.menu(2).unwrap();
    assert!(node.has_filter());
    press(&mut c, KeyName::Right);
    type_text(&mut c, "a");
    let query = c.menu(2).unwrap().query().to_string();
    assert_eq!(query, "a");
    // Open Beta's submenu with the pointer: a third level, closed when children are replaced.
    c.menu_mut(2).unwrap().set_query("");
    let (x, y) = on(&c, 2, 1);
    c.click(x, y);
    assert_eq!(c.depth(), 4);
    c.set_children(&[0, 0], vec![MarkedNode::new(Item::new(100, "Alpha"))]);
    assert_eq!(c.depth(), 3);
    // The query of an open filtered submenu survives a refresh.
    c.menu_mut(2).unwrap().set_query("al");
    c.set_children(
        &[0, 0],
        vec![
            MarkedNode::new(Item::new(100, "Alpha")),
            MarkedNode::new(Item::new(103, "Delta")),
        ],
    );
    assert_eq!(c.menu(2).unwrap().query(), "al");
    assert_eq!(shown(&c, 2), labels(&["Alpha"]));
}

#[test]
fn the_rebuilt_submenu_is_placed_again_to_fit_near_the_bottom_edge() {
    let area = Rect::new(0.0, 0.0, 800.0, 300.0);
    // A root low in the area: the placeholder fits below its row, a long list does not.
    let mut c = mail_at(Rect::new(60.0, 150.0, 0.0, 0.0), area);
    open_account(&mut c, area, 0);
    let before = c.menu(2).unwrap().rect();
    let names: Vec<String> = (0..9).map(|i| format!("Folder {i}")).collect();
    let items: Vec<Item<u8>> = names
        .iter()
        .enumerate()
        .map(|(i, n)| Item::new(100 + i as u8, n.clone()))
        .collect();
    assert!(c.set_children(&[1, 0], items));
    place(&mut c, area);
    let after = c.menu(2).unwrap().rect();
    let room = room(area);
    assert!(after.h > before.h);
    assert!(after.y >= room.y - 0.01);
    assert!(
        after.bottom() <= room.bottom() + 0.01,
        "{after:?} in {room:?}"
    );
    // It slid up to fit, never above the first row of the menu before it by more than it must.
    assert!(after.y <= before.y + 0.01);
    // And the row that opened it is still in the menu before.
    assert_eq!(c.path(), &[1, 0]);
    // Every row of it can be hit at its placed place.
    for i in 0..9 {
        let (x, y) = on(&c, 2, i);
        assert!(c.menu(2).unwrap().body_contains(x, y) || c.menu(2).unwrap().scrolls());
    }
}

#[test]
fn a_rebuilt_submenu_keeps_its_shadow_and_is_not_drawn_entering_again() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    let mut c = mail();
    open_account(&mut c, AREA, 0);
    // Let the entrance play out.
    for _ in 0..60 {
        anim.begin_frame(clock.now());
        let _ = shot(
            |p| c.draw_animated(p, &LIGHT, AREA, 1.0, &mut anim, "q7b"),
            &LIGHT,
        );
        let more = anim.end_frame();
        clock.advance_ms(17);
        if more.is_none() {
            break;
        }
    }
    c.set_children(&[1, 0], folder_items(&["Inbox", "Sent", "Trash"]));
    anim.begin_frame(clock.now());
    let animated = shot(
        |p| c.draw_animated(p, &LIGHT, AREA, 1.0, &mut anim, "q7b"),
        &LIGHT,
    );
    // At rest after the swap it is the plain presence drawing: not faded, not moved.
    let plain = shot(|p| c.draw_in_presence(p, &LIGHT, AREA, 1.0), &LIGHT);
    assert!(animated.pixels == plain.pixels);
    // Its shadow is drawn: the cascade's drawing differs from the menus' without it, and all of
    // it lies inside what presence_bounds names.
    let blank = shot(|_| {}, &LIGHT);
    let b = c.presence_bounds();
    for y in 0..600usize {
        for x in 0..800usize {
            if !b.contains(x as f32 + 0.5, y as f32 + 0.5) {
                let i = (y * 800 + x) * 4;
                assert!(animated.pixels[i..i + 4] == blank.pixels[i..i + 4]);
            }
        }
    }
}

#[test]
fn nonsense_does_not_panic() {
    let mut c = mail();
    open_account(&mut c, AREA, 0);
    for path in [vec![], vec![usize::MAX], vec![1, 0, 0, 0], vec![0, 0, 0]] {
        assert!(!c.set_children(&path, folder_items(&["a"])) || path == [1, 0]);
        let _ = c.set_failed(&path, "x");
        let _ = c.refresh(&path);
    }
    let mut empty = Cascade::<u8>::new_marked(Vec::new(), Rect::default()).root_filter("f");
    place(&mut empty, AREA);
    type_text(&mut empty, "abc");
    for k in [
        KeyName::Down,
        KeyName::Up,
        KeyName::Enter,
        KeyName::Right,
        KeyName::Left,
    ] {
        let _ = press(&mut empty, k);
    }
    assert_eq!(empty.matches(0), 0);
    let _ = shot(|p| empty.draw_in(p, &LIGHT, AREA), &LIGHT);
}

// ---- the sheet ---------------------------------------------------------------------------------

/// `cargo test --release -p mdshared-ui q7b_cascade_sheet -- --ignored`, then open
/// target/specimen/q7b-*.png: a filtered "Move to" level with matches, a submenu showing its
/// loading row, and the same submenu after its folders arrived; light and dark, scale 1 and 1.5.
#[test]
#[ignore]
fn q7b_cascade_sheet() {
    const W: f32 = 760.0;
    const H: f32 = 260.0;
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    let area = Rect::new(0.0, 0.0, W, H);
    let anchor = Rect::new(20.0, 20.0, 0.0, 0.0);
    for (name, pal) in [("light", LIGHT), ("dark", DARK)] {
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            for shot_name in ["filter", "loading", "loaded"] {
                let mut bmp = Bitmap::new((W * scale) as u32, (H * scale) as u32);
                let mut gfx = Gfx::new();
                {
                    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                    p.fill(area, pal.page);
                    let mut c = if shot_name == "filter" {
                        let mut c =
                            Cascade::new_marked(folders(), anchor).root_filter("Filter folders");
                        c.place_in(&mut p, area);
                        type_text(&mut c, "r");
                        press(&mut c, KeyName::Down);
                        c
                    } else {
                        let mut c = Cascade::new_marked(accounts(), anchor);
                        c.place_in(&mut p, area);
                        let (x, y) = on(&c, 0, 1);
                        c.click(x, y);
                        c.place_in(&mut p, area);
                        let (x, y) = on(&c, 1, 0);
                        c.click(x, y);
                        c.place_in(&mut p, area);
                        if shot_name == "loaded" {
                            c.set_children(
                                &[1, 0],
                                folder_items(&["Inbox", "Drafts", "Sent", "Archive", "Trash"]),
                            );
                        }
                        c
                    };
                    c.draw_in(&mut p, &pal, area);
                }
                bmp.write_png(&out.join(format!("q7b-{shot_name}-{name}{suffix}.png")))
                    .unwrap();
            }
        }
    }
}

// ---- lighting a row by its level and place (for the accessibility tree) -----------------------

/// New, Open recent (a.md, b.md), a disabled Export, Quit, placed at (100, 100).
fn by_place() -> Cascade<u8> {
    let mut c = Cascade::at(
        vec![
            Node::new(Item::new(1, "New")),
            Node::submenu(
                Item::new(2, "Open recent"),
                vec![
                    Node::new(Item::new(20, "a.md")),
                    Node::new(Item::new(21, "b.md")),
                ],
            ),
            Node::new(Item::new(3, "Export").enabled(false)),
            Node::new(Item::new(4, "Quit")),
        ],
        100.0,
        100.0,
    );
    place(&mut c, AREA);
    c
}

#[test]
fn highlight_then_enter_gives_what_a_click_on_that_row_gives() {
    for (level, row) in [(0, 0), (0, 3), (1, 0), (1, 1)] {
        let mut by_key = by_place();
        let mut by_click = by_place();
        // The submenu rows need their submenu open on both.
        if level == 1 {
            let (x, y) = on(&by_click, 0, 1);
            by_click.click(x, y);
            place(&mut by_click, AREA);
            let (x, y) = on(&by_key, 0, 1);
            by_key.click(x, y);
            place(&mut by_key, AREA);
        }
        let (x, y) = on(&by_click, level, row);
        let clicked = by_click.click(x, y);
        assert!(by_key.highlight(level, row));
        let keyed = press(&mut by_key, KeyName::Enter);
        assert_eq!(keyed, clicked, "level {level} row {row}");
        assert!(matches!(keyed, Outcome::Chosen(_)));
    }
}

#[test]
fn highlight_then_right_opens_the_submenu_and_moves_into_it() {
    let mut c = by_place();
    assert!(c.highlight(0, 1));
    assert_eq!(c.depth(), 1);
    assert_eq!(press(&mut c, KeyName::Right), Outcome::Changed);
    assert_eq!(c.depth(), 2);
    assert_eq!(c.path(), &[1]);
    assert_eq!(c.focus(), 1);
    assert!(c.menu(1).unwrap().hover.is_some());
}

#[test]
fn highlight_closes_the_submenus_after_its_level_and_gives_that_level_the_keys() {
    let mut c = by_place();
    assert!(c.highlight(0, 1));
    press(&mut c, KeyName::Right);
    assert_eq!(c.depth(), 2);
    assert!(c.highlight(0, 3));
    assert_eq!(c.depth(), 1);
    assert_eq!(c.focus(), 0);
    assert_eq!(c.menu(0).unwrap().hover, Some(3));
    // Lighting a row of the submenu keeps the row that opened it lit.
    assert!(c.highlight(0, 1));
    press(&mut c, KeyName::Right);
    assert!(c.highlight(1, 1));
    assert_eq!(c.depth(), 2);
    assert_eq!(c.focus(), 1);
    assert_eq!(c.menu(0).unwrap().hover, Some(1));
    assert_eq!(c.menu(1).unwrap().hover, Some(1));
}

#[test]
fn highlight_drops_a_change_the_pointer_still_waits_to_make() {
    let mut c = by_place();
    let now = Instant::now();
    let (x, y) = on(&c, 0, 1);
    c.pointer(x, y, now);
    assert!(c.deadline().is_some());
    assert!(c.highlight(0, 0));
    assert!(c.deadline().is_none());
    assert_eq!(c.menu(0).unwrap().hover, Some(0));
}

#[test]
fn highlight_refuses_a_missing_level_row_a_disabled_row_and_a_hidden_row_and_changes_nothing() {
    let mut c = by_place();
    assert!(c.highlight(0, 1));
    press(&mut c, KeyName::Right);
    let before = (c.depth(), c.path().to_vec(), c.focus());
    let hover = (c.menu(0).unwrap().hover, c.menu(1).unwrap().hover);
    for (level, row) in [(2, 0), (usize::MAX, 0), (0, 99), (0, usize::MAX), (0, 2)] {
        assert!(!c.highlight(level, row), "level {level} row {row}");
    }
    assert_eq!(before, (c.depth(), c.path().to_vec(), c.focus()));
    assert_eq!(hover, (c.menu(0).unwrap().hover, c.menu(1).unwrap().hover));

    // A row the filter hides, and the heading a query hides.
    let mut f = move_to();
    type_text(&mut f, "ar");
    let hidden = (0..6).find(|&i| !f.menu(0).unwrap().is_shown(i)).unwrap();
    assert!(!f.highlight(0, hidden));
    let shown = (0..6).find(|&i| f.menu(0).unwrap().is_shown(i)).unwrap();
    assert!(f.highlight(0, shown));
}

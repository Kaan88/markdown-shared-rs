//! Tests of the search's nodes: `cargo test -p mdshared-ui --features a11y a11y`. They assert
//! relations (a row's bounds against its rectangle, names, roles, ids, positions), never a font's
//! widths or a pixel position.

use super::super::*;
use super::*;
use crate::gfx::Rect;
use crate::search::{Action as SearchAction, Empty, Footer, Found, Search};

const WIN: Rect = Rect::new(0.0, 0.0, 900.0, 600.0);
const FIELD: Rect = Rect::new(250.0, 6.0, 400.0, 28.0);

fn get(u: &TreeUpdate, n: NodeId) -> &accesskit::Node {
    &u.nodes
        .iter()
        .find(|(i, _)| *i == n)
        .unwrap_or_else(|| panic!("node {n:?} not in the update"))
        .1
}

fn has(u: &TreeUpdate, n: NodeId) -> bool {
    u.nodes.iter().any(|(i, _)| *i == n)
}

fn rows(n: u32) -> Vec<Found> {
    (0..n)
        .map(|i| {
            Found::new(10 + i, (i / 2) as u8, format!("Result {i}"))
                .action(SearchAction::new(1, "Open"))
                .action(SearchAction::new(2, "Show"))
        })
        .collect()
}

fn open(results: Vec<Found>) -> Search {
    let mut s = Search::default();
    s.set_groups(vec![(0, "Programs".into()), (1, "History".into())]);
    s.set_results(results);
    s.set_footer(Some(Footer::new().key("Enter", "run").note("Asks first")));
    s.open(FIELD, WIN);
    let mut gfx = crate::gfx::Gfx::new();
    s.layout(&mut gfx, FIELD, WIN, 1.0);
    s
}

fn describe(f: &Found) -> String {
    format!("{} actions", f.actions.len())
}

/// A frame holding the field node, the list and a page button, as an application builds it.
fn frame(s: &Search) -> (TreeUpdate, Option<PopupNodes>) {
    let mut t = Tree::new(id("Root"));
    t.begin();
    let field_id = id("Search");
    let mut field = search_field(s, "Search", "Search", FIELD);
    let list = search_list(&mut t, s, "Search results", "Results", &mut describe);
    let mut kids = vec![field_id];
    if let Some(l) = &list {
        field.set_controls(vec![l.popup]);
        match l.active {
            Some(a) => field.set_active_descendant(a),
            None => field.clear_active_descendant(),
        }
        kids.push(l.popup);
    }
    t.add(field_id, field);
    t.add(t.root(), window("App", 1.0, kids));
    let u = t.end(field_id);
    (u, list)
}

#[test]
fn the_field_is_an_editable_combo_box_with_the_text_and_the_expanded_state() {
    let mut s = open(rows(2));
    let n = search_field(&s, "Search", "Search", FIELD);
    assert_eq!(n.role(), Role::EditableComboBox);
    assert_eq!(n.value(), Some(""));
    assert_eq!(n.is_expanded(), Some(true));
    s.close();
    assert_eq!(
        search_field(&s, "Search", "Search", FIELD).is_expanded(),
        Some(false)
    );
}

#[test]
fn the_list_has_groups_options_with_places_and_the_field_controls_it() {
    let s = open(rows(4));
    let (u, list) = frame(&s);
    let list = list.unwrap();
    assert!(has(&u, list.popup));
    let card = get(&u, list.popup);
    assert_eq!(card.role(), Role::Group);
    let results_id = id("ResultsResults");
    let results = get(&u, results_id);
    assert_eq!(results.role(), Role::ListBox);
    assert_eq!(results.size_of_set(), Some(4));
    // Two labelled groups of two, as Group children carrying the labels.
    let groups = results.children();
    assert_eq!(groups.len(), 2);
    assert_eq!(get(&u, groups[0]).role(), Role::Group);
    assert_eq!(get(&u, groups[0]).label(), Some("Programs"));
    assert_eq!(get(&u, groups[1]).label(), Some("History"));
    assert_eq!(get(&u, groups[0]).children().len(), 2);
    // An option is named by its title, described by the caller's words, placed among all of them.
    let first = search_option_id("Results", 10);
    let n = get(&u, first);
    assert_eq!(n.role(), Role::ListBoxOption);
    assert_eq!(n.label(), Some("Result 0"));
    assert_eq!(n.description(), Some("2 actions"));
    assert_eq!(n.position_in_set(), Some(0));
    assert_eq!(n.size_of_set(), Some(4));
    assert!(n.supports_action(Action::Click));
    let last = get(&u, search_option_id("Results", 13));
    assert_eq!(last.position_in_set(), Some(3));
    // The field controls the card and the current option is its active descendant.
    let field = get(&u, id("Search"));
    assert_eq!(field.controls(), &[list.popup]);
    assert_eq!(field.active_descendant(), Some(first));
    assert_eq!(list.active, Some(first));
    // The footer's words are text in the card.
    assert!(has(&u, id("ResultsFooter")));
    assert!(card.children().contains(&id("ResultsFooter")));
}

#[test]
fn the_active_descendant_follows_the_current_row() {
    let mut s = open(rows(4));
    let mut gfx = crate::gfx::Gfx::new();
    for step in 0..6u32 {
        let (u, list) = frame(&s);
        let want = search_option_id("Results", 10 + s.current_index().unwrap() as u32);
        assert_eq!(list.unwrap().active, Some(want), "step {step}");
        assert_eq!(get(&u, id("Search")).active_descendant(), Some(want));
        s.key(&crate::keys::KeyName::Down, crate::keys::Mods::default());
        s.layout(&mut gfx, FIELD, WIN, 1.0);
    }
}

#[test]
fn an_action_is_a_button_child_named_by_its_label_and_a_disabled_row_is_disabled() {
    let mut r = rows(2);
    r[1] = Found::new(11, 0, "Protected")
        .action(SearchAction::new(1, "Open"))
        .disabled("Protected");
    let s = open(r);
    let (u, _) = frame(&s);
    let opt = get(&u, search_option_id("Results", 10));
    assert_eq!(opt.children().len(), 2);
    let b0 = get(&u, opt.children()[0]);
    assert_eq!(b0.role(), Role::Button);
    assert_eq!(b0.label(), Some("Open"));
    assert!(b0.supports_action(Action::Click));
    assert_eq!(get(&u, opt.children()[1]).label(), Some("Show"));
    // The current row's buttons have places; the disabled row's are disabled and unplaced.
    assert!(b0.bounds().is_some());
    let dis = get(&u, search_option_id("Results", 11));
    assert!(dis.is_disabled());
    assert!(!dis.supports_action(Action::Click));
    // With no words from the caller, the reason is the description.
    let mut t = Tree::new(id("Root"));
    t.begin();
    let _ = search_list(&mut t, &s, "Search results", "Results", &mut |_| {
        String::new()
    });
    t.add(t.root(), window("App", 1.0, vec![id("Results")]));
    let quiet = t.end(id("Results"));
    assert_eq!(
        get(&quiet, search_option_id("Results", 11)).description(),
        Some("Protected")
    );
    assert_eq!(
        get(&quiet, search_option_id("Results", 10)).description(),
        None
    );
    let db = get(&u, dis.children()[0]);
    assert!(db.is_disabled());
}

#[test]
fn action_column_nodes_follow_screen_order_and_keep_their_action_indices() {
    let mut s = open(rows(2)).with_action_column(true);
    let mut gfx = crate::gfx::Gfx::new();
    s.layout(&mut gfx, FIELD, WIN, 1.0);
    let (u, _) = frame(&s);
    let option = search_option_id("Results", 10);
    let children = get(&u, option).children();
    assert_eq!(children, &[item_id(option, 1), item_id(option, 0)]);
    assert_eq!(get(&u, children[0]).label(), Some("Show"));
    assert!(get(&u, children[0]).bounds().unwrap().x0 < get(&u, children[1]).bounds().unwrap().x0);
    assert_eq!(
        search_entry("Results", &s, children[0]),
        Some((10, Some(1)))
    );
    assert_eq!(
        search_entry("Results", &s, children[1]),
        Some((10, Some(0)))
    );
}

#[test]
fn the_rows_are_bounded_to_the_list_and_ids_stay_with_the_result_not_its_place() {
    let s = open(rows(60));
    let (u, list) = frame(&s);
    let l = s.list_rect();
    let n = get(&u, search_option_id("Results", 10));
    let b = n.bounds().unwrap();
    assert!(b.y0 >= f64::from(l.y) - 0.01 && b.y1 <= f64::from(l.bottom()) + 0.01);
    // A row far below is not in view: no bounds.
    let far = get(&u, search_option_id("Results", 10 + 55));
    assert!(far.bounds().is_none());
    assert_eq!(list.unwrap().field, None);
    // The same results in another order keep their ids.
    let mut r = rows(60);
    r.reverse();
    let mut s2 = open(r);
    s2.set_footer(None);
    let (u2, _) = frame(&s2);
    assert!(has(&u2, search_option_id("Results", 10)));
    assert_eq!(
        get(&u2, search_option_id("Results", 10)).position_in_set(),
        Some(59)
    );
}

#[test]
fn a_request_for_a_node_maps_back_to_the_result_and_its_action() {
    let s = open(rows(3));
    let opt = search_option_id("Results", 11);
    assert_eq!(search_entry("Results", &s, opt), Some((11, None)));
    assert_eq!(
        search_entry("Results", &s, item_id(opt, 1)),
        Some((11, Some(1)))
    );
    assert_eq!(search_entry("Results", &s, id("Search")), None);
    assert_eq!(search_entry("Other", &s, opt), None);
}

#[test]
fn the_empty_state_is_text_and_buttons_and_a_closed_or_empty_search_has_no_list() {
    let mut s = Search::default();
    s.set_empty(Some(Empty::new("Nothing matches").button(1, "Clear")));
    s.open(FIELD, WIN);
    let mut gfx = crate::gfx::Gfx::new();
    s.layout(&mut gfx, FIELD, WIN, 1.0);
    let (u, list) = frame(&s);
    let list = list.unwrap();
    assert_eq!(list.active, None);
    let kids = get(&u, list.popup).children().to_vec();
    assert_eq!(kids.len(), 2);
    assert_eq!(get(&u, kids[0]).value(), Some("Nothing matches"));
    assert_eq!(get(&u, kids[1]).label(), Some("Clear"));
    assert_eq!(get(&u, kids[1]).role(), Role::Button);
    assert!(get(&u, kids[1]).bounds().is_some());
    // Closed: no list.
    s.close();
    assert!(frame(&s).1.is_none());
    // Open with nothing to show: none.
    let mut empty = Search::default();
    empty.open(FIELD, WIN);
    empty.layout(&mut gfx, FIELD, WIN, 1.0);
    assert!(frame(&empty).1.is_none());
}

#[test]
fn nothing_is_hidden_behind_the_list() {
    let s = open(rows(2));
    let mut t = Tree::new(id("Root"));
    t.begin();
    let l = search_list(&mut t, &s, "Search results", "Results", &mut describe).unwrap();
    let page = id("Page");
    t.add(page, button("Page", "Page", FIELD, false));
    t.add(t.root(), window("App", 1.0, vec![page, l.popup]));
    let u = t.end(page);
    assert!(
        t.accepts(page),
        "the page stays usable behind a non-modal list"
    );
    assert!(!get(&u, page).is_hidden());
}

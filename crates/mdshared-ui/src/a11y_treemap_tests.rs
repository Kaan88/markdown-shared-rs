//! Tests of `tile_list`: `cargo test -p mdshared-ui --features a11y treemap`.

use super::*;
use crate::a11y::{Request, RowIndex, request, window};
use crate::treemap::{Layout, Options, REST_KEY, layout};

const AREA: Rect = Rect::new(10.0, 20.0, 400.0, 300.0);

fn frame(tree: &mut Tree, area: Rect) -> (accesskit::TreeUpdate, Vec<usize>) {
    let list: Vec<(usize, f64)> = vec![(10, 50.0), (11, 30.0), (12, 4.0), (13, 3.0), (14, 2.0)];
    let tiles = layout(
        area,
        &list,
        &Options::new()
            .layout(Layout::Balanced { flip: 1.7 })
            .group_below(0.06)
            .gap(3.0),
    );
    tree.begin();
    let mut keys = Vec::new();
    let rows: Vec<_> = tiles
        .iter()
        .map(|t| {
            let key = t.key.unwrap_or(REST_KEY);
            keys.push(key);
            let name = match t.key {
                Some(k) => format!("Program {k}"),
                None => format!("{} smaller programs", t.count()),
            };
            TileRow::new(key, name)
                .value(format!("{} MB", t.weight))
                .description("expected leftovers")
                .bounds(t.has_room().then_some(t.rect))
                .selected(key == 11)
        })
        .collect();
    let list_id = tile_list(tree, "Disk footprint", "Footprint", area, rows);
    let root = id("Root");
    tree.add(root, window("Purge", 1.0, vec![list_id]));
    (tree.end(root), keys)
}

fn find(u: &accesskit::TreeUpdate, node: NodeId) -> &Node {
    &u.nodes.iter().find(|(i, _)| *i == node).unwrap().1
}

#[test]
fn a_tile_list_has_a_list_box_with_one_option_for_each_tile() {
    let mut tree = Tree::new(id("Root"));
    let (u, keys) = frame(&mut tree, AREA);
    let list = find(&u, id("Footprint"));
    assert_eq!(list.role(), Role::ListBox);
    assert_eq!(list.label(), Some("Disk footprint"));
    assert_eq!(list.size_of_set(), Some(keys.len()));
    assert_eq!(list.children().len(), keys.len());
    assert_eq!(list.bounds(), Some(bounds(AREA)));
    for (i, k) in keys.iter().enumerate() {
        let n = find(&u, item_id(id("Footprint"), *k));
        assert_eq!(n.role(), Role::ListBoxOption);
        assert_eq!(n.position_in_set(), Some(i));
        assert!(n.value().is_some_and(|v| v.ends_with(" MB")));
        assert_eq!(n.description(), Some("expected leftovers"));
        assert_eq!(n.is_selected(), Some(*k == 11));
        assert!(n.supports_action(Action::Click) && n.supports_action(Action::Focus));
        assert!(!n.supports_action(Action::ScrollIntoView));
    }
    assert_eq!(keys.last(), Some(&REST_KEY));
    let rest = find(&u, item_id(id("Footprint"), REST_KEY));
    assert_eq!(rest.label(), Some("3 smaller programs"));
}

#[test]
fn each_option_carries_the_rectangle_of_its_tile() {
    let mut tree = Tree::new(id("Root"));
    let (u, keys) = frame(&mut tree, AREA);
    let tiles = layout(
        AREA,
        &[(10, 50.0), (11, 30.0), (12, 4.0), (13, 3.0), (14, 2.0)],
        &Options::new()
            .layout(Layout::Balanced { flip: 1.7 })
            .group_below(0.06)
            .gap(3.0),
    );
    for (t, k) in tiles.iter().zip(&keys) {
        let n = find(&u, item_id(id("Footprint"), *k));
        assert_eq!(n.bounds(), Some(bounds(t.rect)));
    }
}

#[test]
fn a_tile_with_no_room_has_no_bounds_so_it_takes_no_click() {
    let mut tree = Tree::new(id("Root"));
    tree.begin();
    let rows = vec![
        TileRow::new(1, "Has room").bounds(Some(Rect::new(0.0, 0.0, 10.0, 10.0))),
        TileRow::new(2, "Empty").bounds(Some(Rect::new(0.0, 0.0, 0.0, 10.0))),
        TileRow::new(3, "None"),
    ];
    let list = tile_list(&mut tree, "L", "L", AREA, rows);
    let root = id("Root");
    tree.add(root, window("W", 1.0, vec![list]));
    let u = tree.end(root);
    assert!(find(&u, item_id(list, 1)).bounds().is_some());
    assert!(find(&u, item_id(list, 2)).bounds().is_none());
    assert!(find(&u, item_id(list, 3)).bounds().is_none());
}

#[test]
fn the_ids_stay_the_same_when_the_area_changes_and_only_bounds_change() {
    let mut tree = Tree::new(id("Root"));
    let (first, keys) = frame(&mut tree, AREA);
    let ids: Vec<_> = keys.iter().map(|k| item_id(id("Footprint"), *k)).collect();
    for i in &ids {
        assert!(first.nodes.iter().any(|(n, _)| n == i));
    }
    let (second, keys2) = frame(&mut tree, Rect::new(0.0, 0.0, 700.0, 200.0));
    assert_eq!(keys, keys2);
    // The update has the same ids (the options moved, so each changed), and no new one.
    for (n, _) in &second.nodes {
        assert!(ids.contains(n) || *n == id("Footprint"), "{n:?}");
    }
    // Same frame again: nothing changed, nothing sent.
    let (third, _) = frame(&mut tree, Rect::new(0.0, 0.0, 700.0, 200.0));
    assert!(third.nodes.is_empty());
}

#[test]
fn a_click_request_maps_back_to_the_key_through_the_row_index() {
    let mut tree = Tree::new(id("Root"));
    let (_, keys) = frame(&mut tree, AREA);
    let index = RowIndex::new("Footprint", keys.iter().copied());
    for k in &keys {
        let node = item_id(id("Footprint"), *k);
        let req = request(accesskit::ActionRequest {
            action: Action::Click,
            target_tree: accesskit::TreeId::ROOT,
            target_node: node,
            data: None,
        });
        assert_eq!(req, Request::Click(node));
        assert_eq!(index.key(req.node()), Some(*k));
    }
    assert_eq!(index.key(id("Other")), None);
}

#[test]
fn an_empty_list_is_a_list_of_nothing_and_a_row_without_extras_has_none() {
    let mut tree = Tree::new(id("Root"));
    tree.begin();
    let list = tile_list(&mut tree, "L", "L", AREA, Vec::new());
    let root = id("Root");
    tree.add(root, window("W", 1.0, vec![list]));
    let u = tree.end(root);
    assert_eq!(find(&u, list).size_of_set(), Some(0));
    tree.begin();
    let list = tile_list(
        &mut tree,
        "L",
        "L",
        AREA,
        [TileRow::new(5, "Plain").author("Tile5")],
    );
    tree.add(root, window("W", 1.0, vec![list]));
    let u = tree.end(root);
    let n = find(&u, item_id(list, 5));
    assert_eq!(n.value(), None);
    assert_eq!(n.description(), None);
    assert_eq!(n.author_id(), Some("Tile5"));
    assert_eq!(n.is_selected(), Some(false));
}

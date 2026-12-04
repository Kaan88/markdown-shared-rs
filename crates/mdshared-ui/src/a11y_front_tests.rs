//! Tests of [`Tree::hide_behind`], [`Tree::accepts`] and [`Request::node`]:
//! `cargo test -p mdshared-ui --features a11y a11y`.

use super::*;

const R: Rect = Rect::new(0.0, 0.0, 100.0, 30.0);

/// A window of a button, a list of one row, and (with `with_popup`) a popup of one row. `front`
/// hides the rest behind the popup.
fn build(tree: &mut Tree, front: bool, with_popup: bool) -> TreeUpdate {
    tree.begin();
    let button_id = id("Button");
    tree.add(button_id, button("Button", "Button", R, false));
    let list_id = id("List");
    let row = item_id(list_id, 0);
    tree.add(row, button("Row", "", R, false));
    let mut l = Node::new(Role::List);
    l.set_children(vec![row]);
    tree.add(list_id, l);
    let mut kids = vec![button_id, list_id];
    if with_popup {
        let popup = id("Popup");
        let item = item_id(popup, 0);
        tree.add(item, button("Item", "", R, false));
        let mut m = Node::new(Role::Menu);
        m.set_children(vec![item]);
        tree.add(popup, m);
        kids.push(popup);
        if front {
            tree.hide_behind(popup);
        }
    }
    tree.add(tree.root(), window("App", 1.0, kids));
    tree.end(button_id)
}

fn ids(u: &TreeUpdate) -> Vec<NodeId> {
    let mut v: Vec<NodeId> = u.nodes.iter().map(|(i, _)| *i).collect();
    v.sort_by_key(|n| n.0);
    v
}

#[test]
fn hide_behind_hides_every_top_level_node_but_the_popup_and_sends_only_those() {
    let mut t = Tree::new(id("Root"));
    build(&mut t, false, true);
    let u = build(&mut t, true, true);
    let mut want = vec![id("Button"), id("List")];
    want.sort_by_key(|n| n.0);
    assert_eq!(ids(&u), want);
    for (i, n) in &u.nodes {
        assert!(n.is_hidden(), "{i:?}");
    }
    let full = t.full(id("Button"));
    let hidden = |n: NodeId| {
        full.nodes
            .iter()
            .find(|(i, _)| *i == n)
            .unwrap()
            .1
            .is_hidden()
    };
    assert!(hidden(id("Button")));
    assert!(hidden(id("List")));
    assert!(!hidden(id("Popup")));
    assert!(!hidden(item_id(id("Popup"), 0)));
}

#[test]
fn a_front_that_is_not_a_child_of_the_root_hides_nothing() {
    let mut t = Tree::new(id("Root"));
    t.begin();
    let b = id("Button");
    t.add(b, button("Button", "Button", R, false));
    t.hide_behind(id("Nowhere"));
    t.add(t.root(), window("App", 1.0, vec![b]));
    let u = t.end(b);
    assert!(u.nodes.iter().all(|(_, n)| !n.is_hidden()));
    assert!(t.accepts(b));
}

#[test]
fn hide_behind_is_forgotten_by_the_next_frame() {
    let mut t = Tree::new(id("Root"));
    build(&mut t, true, true);
    let u = build(&mut t, false, true);
    assert!(u.nodes.iter().all(|(_, n)| !n.is_hidden()));
}

#[test]
fn accepts_refuses_a_hidden_node_a_node_under_one_and_a_node_of_an_older_frame() {
    let mut t = Tree::new(id("Root"));
    assert!(!t.accepts(id("Button")), "nothing before the first frame");
    build(&mut t, false, true);
    assert!(t.accepts(id("Button")));
    assert!(t.accepts(t.root()));
    assert!(!t.accepts(id("Unknown")));

    build(&mut t, true, true);
    assert!(!t.accepts(id("Button")));
    assert!(!t.accepts(id("List")));
    assert!(!t.accepts(item_id(id("List"), 0)), "under a hidden node");
    assert!(t.accepts(id("Popup")));
    assert!(t.accepts(item_id(id("Popup"), 0)));
    assert!(t.accepts(t.root()));

    // A node of the frame before: the popup is gone from the next one.
    build(&mut t, false, false);
    assert!(!t.accepts(id("Popup")));
    assert!(!t.accepts(item_id(id("Popup"), 0)));
}

#[test]
fn a_node_the_application_hid_itself_is_refused_too() {
    let mut t = Tree::new(id("Root"));
    t.begin();
    let b = id("Button");
    let mut n = button("Button", "Button", R, false);
    n.set_hidden();
    t.add(b, n);
    t.add(t.root(), window("App", 1.0, vec![b]));
    t.end(t.root());
    assert!(!t.accepts(b));
}

#[test]
fn accepts_is_true_after_the_popup_closes() {
    let mut t = Tree::new(id("Root"));
    build(&mut t, true, true);
    assert!(!t.accepts(id("Button")));
    build(&mut t, false, false);
    assert!(t.accepts(id("Button")));
    assert!(t.accepts(item_id(id("List"), 0)));
}

#[test]
fn a_request_names_its_node_whatever_its_kind() {
    let n = id("N");
    for r in [
        Request::Click(n),
        Request::Focus(n),
        Request::ScrollIntoView(n),
        Request::Expand(n),
        Request::Collapse(n),
        Request::SetValue(n, "x".into()),
        Request::SetNumber(n, 1.0),
    ] {
        assert_eq!(r.node(), n);
    }
    let other = ActionRequest {
        action: Action::ShowContextMenu,
        target_tree: TreeId::ROOT,
        target_node: n,
        data: None,
    };
    assert_eq!(request(other).node(), n);
}

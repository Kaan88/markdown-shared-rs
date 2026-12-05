//! Accessibility nodes for the title-row [`Search`] (roadmap TK-23, on TK-5's popup nodes): the
//! field as an editable combo box that controls the result list, and the list as a `ListBox` of
//! `ListBoxOption`s grouped under their headings, each with a `Button` for each of its actions.
//! The list is not modal, so nothing is hidden behind it ([`Tree::hide_behind`] is for the
//! palette): connect the field to it with [`set_controls`](super::set_controls) and to the current option with
//! [`set_active_descendant`], and keep the field the focus.
//!
//! Deliberately not here: the field's edit menu, the keys (the model has them), and the words of
//! a result's description: the application gives them in the `describe` closure, in its own
//! language ("3 actions").

use accesskit::{Action, Node, NodeId, Role};

use super::{
    PopupNodes, Tree, bounds, clip, editable_combo_box, id, item_id, labelled, named, text,
};
use crate::gfx::Rect;
use crate::search::{Found, Search};

/// The node of the search's field: an editable combo box whose value is the text and whose
/// expanded state is whether the list is open ([`editable_combo_box`] with the model's own
/// state). `label` names it, `author` is its author id, `field` is its rectangle.
pub fn search_field(s: &Search, label: &str, author: &str, field: Rect) -> Node {
    editable_combo_box(label, author, field, s.text(), s.is_open())
}

/// The id of the list's option for the result `found` (its id, not its index), as
/// [`search_list`] adds it under the author id `author`.
pub fn search_option_id(author: &str, found: u32) -> NodeId {
    item_id(id(&format!("{author}Results")), found as usize)
}

/// Adds the open list of `s` to `tree`, or `None` while it is closed or shows nothing: a card
/// (a `Group` named `label`, author id `author`) holding the results (a `ListBox`,
/// `"{author}Results"`, counting every result), and the footer's words as text. The results are
/// `ListBoxOption`s keyed by the result's id, named by its title, described by `describe(found)`
/// (the disabled reason when that is empty), carrying their place among all the results; the
/// rows of a labelled group are children of a `Group` named for it (`"{author}Group{n}"`); an
/// action is a `Button` child named by its label (`"{author}Action{id}_{k}"`), with the place the
/// row gives it while it is current. Action children follow left-to-right order; their ids still
/// identify the original action indices. A disabled result is disabled, so Click on it does nothing.
/// With no results the card holds the empty state: its text and its buttons.
///
/// [`PopupNodes::popup`] is the card, to put among the window's children and to hand to
/// [`set_controls`](super::set_controls); [`PopupNodes::active`] is the current result's option. Rows are bounded to
/// the list.
pub fn search_list(
    tree: &mut Tree,
    s: &Search,
    label: &str,
    author: &str,
    describe: &mut dyn FnMut(&Found) -> String,
) -> Option<PopupNodes> {
    if !s.is_open() || s.card().w <= 0.0 {
        return None;
    }
    let card_id = id(author);
    let results_id = id(&format!("{author}Results"));
    let list = s.list_rect();
    let mut kids: Vec<NodeId> = Vec::new();
    let mut active = None;
    if s.results().is_empty() {
        if let Some(e) = s.empty() {
            let body = s.card();
            let t_author = format!("{author}Empty");
            let tid = id(&t_author);
            tree.add(tid, text(&e.text, &t_author, body));
            kids.push(tid);
            for (k, (_, words)) in e.buttons.iter().enumerate() {
                let b_author = format!("{author}Button{k}");
                let bid = id(&b_author);
                let mut b = super::button(words, &b_author, Rect::default(), false);
                match s.button_rect(k) {
                    Some(r) => b.set_bounds(bounds(r)),
                    None => b.clear_bounds(),
                }
                tree.add(bid, b);
                kids.push(bid);
            }
        }
    } else {
        let mut results: Vec<NodeId> = Vec::new();
        let mut group: Option<(u8, NodeId, Vec<NodeId>, Rect)> = None;
        let mut seen: Vec<u8> = Vec::new();
        let n = s.results().len();
        let finish =
            |tree: &mut Tree, g: Option<(u8, NodeId, Vec<NodeId>, Rect)>, out: &mut Vec<NodeId>| {
                if let Some((number, gid, rows, area)) = g {
                    let mut node = labelled(Role::Group, s.group_label(number).unwrap_or(""), "");
                    if let Some(r) = clip(area, list) {
                        node.set_bounds(bounds(r));
                    }
                    node.set_children(rows);
                    tree.add(gid, node);
                    out.push(gid);
                }
            };
        for (i, f) in s.results().iter().enumerate() {
            let row = s.row_rect(i);
            let labelled_group = s.group_label(f.group).is_some();
            let same = group.as_ref().is_some_and(|g| g.0 == f.group);
            if !same {
                finish(tree, group.take(), &mut results);
                if labelled_group {
                    let count = seen.iter().filter(|g| **g == f.group).count();
                    seen.push(f.group);
                    let suffix = if count == 0 {
                        String::new()
                    } else {
                        format!("_{count}")
                    };
                    let gid = id(&format!("{author}Group{}{suffix}", f.group));
                    group = Some((f.group, gid, Vec::new(), row.unwrap_or_default()));
                }
            }
            let oid = item_id(results_id, f.id as usize);
            let mut node = labelled(Role::ListBoxOption, &f.title, "");
            if let Some(r) = row.and_then(|r| clip(r, list)) {
                node.set_bounds(bounds(r));
            }
            let mut words = describe(f);
            if words.is_empty()
                && let Some(reason) = &f.disabled
            {
                words = reason.clone();
            }
            if !words.is_empty() {
                node.set_description(words);
            }
            node.set_position_in_set(i);
            node.set_size_of_set(n);
            if f.disabled.is_none() {
                node.add_action(Action::Click);
                node.add_action(Action::ScrollIntoView);
                node.add_action(Action::Focus);
            } else {
                node.set_disabled();
            }
            let mut buttons = Vec::new();
            for (k, a) in f.actions.iter().enumerate() {
                let b_author = format!("{author}Action{}_{k}", f.id);
                let bid = item_id(oid, k);
                let mut b =
                    super::button(&a.label, &b_author, Rect::default(), f.disabled.is_some());
                match s.action_rect_any(i, k).and_then(|r| clip(r, list)) {
                    Some(r) => b.set_bounds(bounds(r)),
                    None => b.clear_bounds(),
                }
                tree.add(bid, b);
                buttons.push(bid);
            }
            if s.action_column() {
                buttons.reverse();
            }
            node.set_children(buttons);
            if s.current_index() == Some(i) {
                active = Some(oid);
            }
            tree.add(oid, node);
            match group.as_mut() {
                Some(g) => {
                    g.2.push(oid);
                    if let Some(r) = row {
                        g.3 = union(g.3, r);
                    }
                }
                None => results.push(oid),
            }
        }
        finish(tree, group.take(), &mut results);
        let mut node = named(Role::ListBox, label, &format!("{author}Results"), list);
        node.set_size_of_set(n);
        node.set_children(results);
        tree.add(results_id, node);
        kids.push(results_id);
    }
    if let Some(f) = s.footer() {
        let mut words: Vec<String> = f.keys.iter().map(|(k, w)| format!("{k} {w}")).collect();
        if !f.note.is_empty() {
            words.push(f.note.clone());
        }
        if !words.is_empty() {
            let f_author = format!("{author}Footer");
            let fid = id(&f_author);
            tree.add(fid, text(&words.join(". "), &f_author, s.footer_rect()));
            kids.push(fid);
        }
    }
    let mut card = named(Role::Group, label, author, s.card());
    card.set_children(kids);
    tree.add(card_id, card);
    Some(PopupNodes {
        popup: card_id,
        active,
        field: None,
    })
}

/// The result and action a [`Request`](super::Request)'s `node` stands for, under the author id
/// `author` the list was added with: `(found id, None)` for an option, `(found id, Some(k))` for
/// its action `k`. `None` for any other node.
pub fn search_entry(author: &str, s: &Search, node: NodeId) -> Option<(u32, Option<usize>)> {
    let results_id = id(&format!("{author}Results"));
    s.results().iter().find_map(|f| {
        let oid = item_id(results_id, f.id as usize);
        if oid == node {
            return Some((f.id, None));
        }
        (0..f.actions.len())
            .find(|&k| item_id(oid, k) == node)
            .map(|k| (f.id, Some(k)))
    })
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x0, y0) = (a.x.min(b.x), a.y.min(b.y));
    let (x1, y1) = (a.right().max(b.right()), a.bottom().max(b.bottom()));
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

#[cfg(test)]
#[path = "a11y_search_tests.rs"]
mod tests;

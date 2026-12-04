//! The timeline's accessibility nodes (feature `a11y`): a group holding the Earlier button, a
//! horizontal list of the points and the Later button.
//!
//! The list is a `ListBox` whose options are the points, each named by [`Point::spoken_name`],
//! with its place ("3 of 20", from the position and the list's size) and whether it is
//! selected. Every point has a node, in view or not, as a list's rows do
//! ([`crate::a11y::list`]); only the ones the strip shows have bounds, cut to the strip, so a
//! point scrolled away cannot take a click meant for what is drawn there. Each option's id is
//! made from the hash of the point's key, so it follows the point when the list changes. The
//! two buttons are `Button` nodes named as [`Timeline::button_names`] says, disabled when the
//! strip cannot move that way: a disabled button stays in the tree.
//!
//! Ids: the group is `author`, the list `"{author}List"`, the buttons `"{author}Earlier"` and
//! `"{author}Later"`. A request names a node; [`Timeline::a11y_target`] says which point or
//! button it is, and the caller acts on it: `Click` on a point is a click on it
//! ([`Timeline::select`]), `Click` on a button is [`Timeline::earlier`] or [`Timeline::later`],
//! `ScrollIntoView` and `Focus` on a point select it too (the selection is the list's current
//! item). Paging never moves the accessible focus.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use accesskit::{Action, Node, NodeId, Orientation, Role};

use super::{Hit, Layout, Timeline};
use crate::a11y::{self, Tree};

/// The key an option's id is made from: the hash of the point's key.
fn key_of<K: Hash>(key: &K) -> usize {
    let mut h = DefaultHasher::new();
    key.hash(&mut h);
    h.finish() as usize
}

impl<K: Clone + Eq + Hash> Timeline<K> {
    /// Adds the timeline's nodes to `tree` and returns the group's id, for its parent's
    /// children. `label` is what a reader calls the list ("Cleanup points") and `author` the
    /// group's author id, which the other ids come from (see the module). Call it every frame
    /// the timeline changes, with the layout it was drawn from.
    pub fn a11y(&self, tree: &mut Tree, layout: &Layout, label: &str, author: &str) -> NodeId {
        let list_author = format!("{author}List");
        let list_id = a11y::id(&list_author);
        let mut options = Vec::with_capacity(self.points.len());
        for (i, point) in self.points.iter().enumerate() {
            let id = a11y::item_id(list_id, key_of(&point.key));
            let mut n = Node::new(Role::ListBoxOption);
            n.set_label(point.spoken_name());
            if let Some(b) = a11y::clip(layout.parts(i).column, layout.strip) {
                n.set_bounds(a11y::bounds(b));
            }
            n.set_position_in_set(i);
            n.set_selected(self.selected == Some(i));
            n.add_action(Action::Click);
            n.add_action(Action::ScrollIntoView);
            n.add_action(Action::Focus);
            tree.add(id, n);
            options.push(id);
        }
        let mut list = Node::new(Role::ListBox);
        list.set_label(label);
        list.set_author_id(list_author);
        list.set_bounds(a11y::bounds(layout.strip));
        list.set_orientation(Orientation::Horizontal);
        list.set_size_of_set(options.len());
        list.add_action(Action::Focus);
        list.set_children(options);
        tree.add(list_id, list);

        let (earlier, later) = self.buttons();
        let earlier_author = format!("{author}Earlier");
        let later_author = format!("{author}Later");
        tree.add(
            a11y::id(&earlier_author),
            a11y::button(
                earlier.name(),
                &earlier_author,
                layout.earlier,
                !layout.can_earlier,
            ),
        );
        tree.add(
            a11y::id(&later_author),
            a11y::button(later.name(), &later_author, layout.later, !layout.can_later),
        );
        let group = a11y::group(
            "",
            author,
            layout.area,
            vec![a11y::id(&earlier_author), list_id, a11y::id(&later_author)],
        );
        let id = a11y::id(author);
        tree.add(id, group);
        id
    }

    /// What the node of a request is: the point (as [`Hit::Point`]), or [`Hit::Earlier`] or
    /// [`Hit::Later`], for a timeline built with the same `author`; `None` for any other node.
    pub fn a11y_target(&self, author: &str, node: NodeId) -> Option<Hit> {
        if node == a11y::id(&format!("{author}Earlier")) {
            return Some(Hit::Earlier);
        }
        if node == a11y::id(&format!("{author}Later")) {
            return Some(Hit::Later);
        }
        let list_id = a11y::id(&format!("{author}List"));
        self.points
            .iter()
            .position(|p| a11y::item_id(list_id, key_of(&p.key)) == node)
            .map(Hit::Point)
    }
}

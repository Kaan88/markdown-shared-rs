//! The accessibility list of a treemap (roadmap TK-11): [`tile_list`] adds a list whose items
//! are the tiles, each with the rectangle it is drawn in. [`list`](super::list) cannot do it:
//! it stacks rows of one height and works the bounds out from that, and a tile's place is a
//! rectangle of its own. The caller builds the rows from the [`Tile`](crate::treemap::Tile)s of a
//! layout, in size order (the order of [`crate::treemap::nav`]'s `Next`), and maps a request's
//! node back to a key with [`RowIndex`](super::RowIndex) over the same keys, as for a list.

use accesskit::{Action, Node, NodeId, Role};

use super::{Tree, bounds, id, item_id, labelled, named};
use crate::gfx::Rect;

/// One tile of a [`tile_list`]. Build it with [`TileRow::new`] and the builder methods; the
/// type is non-exhaustive so that more can be added.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct TileRow {
    key: usize,
    label: String,
    author: String,
    value: String,
    description: String,
    bounds: Option<Rect>,
    selected: bool,
}

impl TileRow {
    /// A tile for the item `key` named `label` (what a reader says: Purge's is
    /// "name, size, expected leftovers ..."). The key is the same in every frame and gives the
    /// tile's node id ([`item_id`] of the list and the key); use
    /// [`REST_KEY`](crate::treemap::REST_KEY) for the Rest tile. It has no bounds, no value,
    /// no description and is not selected.
    pub fn new(key: usize, label: impl Into<String>) -> TileRow {
        TileRow {
            key,
            label: label.into(),
            author: String::new(),
            value: String::new(),
            description: String::new(),
            bounds: None,
            selected: false,
        }
    }

    /// The tile's author id (UIA AutomationId); none by default.
    pub fn author(mut self, author: impl Into<String>) -> TileRow {
        self.author = author.into();
        self
    }

    /// The tile's value, such as its size; none when empty.
    pub fn value(mut self, value: impl Into<String>) -> TileRow {
        self.value = value.into();
        self
    }

    /// The longer description a reader says after the name; none when empty.
    pub fn description(mut self, description: impl Into<String>) -> TileRow {
        self.description = description.into();
        self
    }

    /// Where the tile is drawn, in logical px, or `None` for a tile with no room. A tile with
    /// no width or no height has no bounds either, so a click is not taken by it.
    pub fn bounds(mut self, bounds: Option<Rect>) -> TileRow {
        self.bounds = bounds;
        self
    }

    /// Whether the tile is the selected one.
    pub fn selected(mut self, selected: bool) -> TileRow {
        self.selected = selected;
        self
    }
}

/// Adds a list named `label`, with the author id `author` (the root of its items' ids), over
/// `area`, and one item for each of `items`, and returns the list's id for its parent's
/// children. The list is a `ListBox` that knows how many tiles it has; each tile is a
/// `ListBoxOption` with the id [`item_id`]`(list, key)`, so that the ids stay the same when the
/// window is resized and the tiles move, its place in the list (the size order, 0 for the
/// first), its value and description when it has them, its rectangle as bounds, and the
/// requests Click (select it) and Focus (put the cursor on it). There is no ScrollIntoView:
/// a treemap does not scroll.
///
/// The keys of one list must differ. The list's own bounds are `area`.
pub fn tile_list(
    tree: &mut Tree,
    label: &str,
    author: &str,
    area: Rect,
    items: impl IntoIterator<Item = TileRow>,
) -> NodeId {
    let list_id = id(author);
    let mut ids = Vec::new();
    for (i, row) in items.into_iter().enumerate() {
        let rid = item_id(list_id, row.key);
        let mut n = labelled(Role::ListBoxOption, &row.label, &row.author);
        if !row.value.is_empty() {
            n.set_value(row.value);
        }
        if !row.description.is_empty() {
            n.set_description(row.description);
        }
        if let Some(b) = row.bounds.filter(|b| b.w > 0.0 && b.h > 0.0) {
            n.set_bounds(bounds(b));
        }
        n.set_position_in_set(i);
        n.set_selected(row.selected);
        n.add_action(Action::Click);
        n.add_action(Action::Focus);
        tree.add(rid, n);
        ids.push(rid);
    }
    let mut n: Node = named(Role::ListBox, label, author, area);
    n.set_size_of_set(ids.len());
    n.add_action(Action::Focus);
    n.set_children(ids);
    tree.add(list_id, n);
    list_id
}

#[cfg(test)]
#[path = "a11y_treemap_tests.rs"]
mod tests;

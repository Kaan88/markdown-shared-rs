//! A tree of the caller's own nodes, flattened to the rows a side pane shows: accounts, then
//! their folders, then the folders inside those. Which node is under which and in what order,
//! which nodes are open, which one is selected, where the keys of a tree view move the
//! selection, and what happens to all of that when the tree changes. A model only, as
//! [`rows`](crate::rows) and [`tree`](crate::tree) are: the application draws each row inside
//! the rectangle [`Outline::rect`] names, indented by the row's depth, with
//! [`glyph::draw_disclosure_animated`](crate::glyph::draw_disclosure_animated) for the chevron
//! of a row that has children.
//!
//! The caller owns the nodes' meaning. A node here is only an id of the caller's type `K` (a
//! folder's number, a path, an enum of account and folder): its label, icon and unread count
//! stay in the caller's own table under the same id. The caller also owns the events, the
//! scroll offset and the row height: it passes a key to [`Outline::key`], asks
//! [`Outline::row_at`] which row a press fell in and then calls [`Outline::select`] or
//! [`Outline::toggle`], and gives the area on every call, so nothing here remembers a layout.
//!
//! Children may be supplied late. A node made with [`Node::branch`] claims children before
//! any are known (a mail folder that has not been listed yet): it has a chevron and can be
//! opened, and while it is open, on screen and still without its children it is one of
//! [`Outline::wanted`], which the caller reads after any call that may have opened something
//! and answers, when the listing arrives, with [`Outline::set_children`].
//!
//! The tree is always a forest: every change that would make a node its own ancestor, name a
//! node that is not there or put one id in two places is refused and changes nothing, so no
//! walk here can loop. The walks keep their own stack, so a chain of nodes a hundred thousand
//! deep is slow to build but does not overflow.
//!
//! Deliberately not here: the labels and their drawing, a selection of several rows
//! ([`select::Selection`](crate::select::Selection) over the row indices does that), sorting
//! (the caller supplies siblings in the order it wants), type-ahead search (the caller has the
//! labels; [`Outline::select`] takes its answer), dragging nodes about ([`dnd`](crate::dnd)
//! decides the drop and [`Outline::move_to`] carries it out), and files on disk (that is
//! [`tree::FileTree`](crate::tree::FileTree)).

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::gfx::Rect;
use crate::rows::{Nav, Rows};

/// A node as the caller supplies it: its id, and whether it claims children that have not
/// been supplied yet.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Node<K> {
    id: K,
    claims: bool,
}

impl<K> Node<K> {
    /// A node that has no children unless some are supplied: no chevron until then.
    pub fn leaf(id: K) -> Node<K> {
        Node { id, claims: false }
    }

    /// A node that has, or may have, children the caller has not supplied yet: it has a
    /// chevron and can be opened at once, and opening it puts it among
    /// [`Outline::wanted`]. Once [`Outline::set_children`] has answered, the node has the
    /// children it was given, which may be none.
    pub fn branch(id: K) -> Node<K> {
        Node { id, claims: true }
    }

    /// The node's id.
    pub fn id(&self) -> &K {
        &self.id
    }

    /// Whether the node was made with [`branch`](Node::branch).
    pub fn claims_children(&self) -> bool {
        self.claims
    }
}

/// One row of the flattened tree: a node every ancestor of which is open.
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub struct Row<K> {
    /// The node's id.
    pub id: K,
    /// How many ancestors the node has: 0 for a root. The caller indents by it.
    pub depth: usize,
    /// Whether the row gets a chevron: the node has children, or claims some that have not
    /// been supplied.
    pub has_children: bool,
    /// Whether the node is open, so that its children are the rows after it. Never true
    /// without `has_children`.
    pub expanded: bool,
    /// Whether the node is the last of its siblings: for a caller that draws the lines of a
    /// tree, the row where the line from the parent ends.
    pub is_last: bool,
    /// Whether the node is open and still waiting for its children: the row a caller may
    /// mark as loading. These rows are [`Outline::wanted`].
    pub loading: bool,
}

/// A key of a tree view, as Windows tree views take them. The caller turns its key event
/// into one of these; a page is the caller's (see [`Outline::key`]).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    /// To the row above.
    Up,
    /// To the row below.
    Down,
    /// To the first row.
    Home,
    /// To the last row.
    End,
    /// A page of rows up.
    PageUp,
    /// A page of rows down.
    PageDown,
    /// Closes the selected node if it is open; otherwise moves to its parent.
    Left,
    /// Opens the selected node if it is closed and has children; if it is open, moves to
    /// its first child.
    Right,
    /// The `*` of the number pad: opens the selected node and everything under it.
    ExpandAll,
}

/// What the tree keeps for one node.
#[derive(Clone, Debug)]
struct Entry<K> {
    parent: Option<K>,
    children: Vec<K>,
    /// The node was supplied as a [`Node::branch`].
    claims: bool,
    /// [`Outline::set_children`] has answered for this node.
    loaded: bool,
}

impl<K> Entry<K> {
    fn pending(&self) -> bool {
        self.claims && !self.loaded
    }

    fn has_children(&self) -> bool {
        !self.children.is_empty() || self.pending()
    }
}

/// A tree of nodes named by ids of type `K`, the set of open nodes, the selected node, and
/// the rows that follow from them.
#[derive(Clone, Debug)]
pub struct Outline<K> {
    nodes: HashMap<K, Entry<K>>,
    roots: Vec<K>,
    expanded: HashSet<K>,
    selected: Option<K>,
    /// The flattened tree, rebuilt after every change.
    rows: Vec<Row<K>>,
    /// Where each row's node is in `rows`.
    index: HashMap<K, usize>,
}

impl<K: Clone + Eq + Hash> Default for Outline<K> {
    fn default() -> Outline<K> {
        Outline::new()
    }
}

impl<K: Clone + Eq + Hash> Outline<K> {
    /// A tree with no nodes: no rows, nothing selected.
    pub fn new() -> Outline<K> {
        Outline {
            nodes: HashMap::new(),
            roots: Vec::new(),
            expanded: HashSet::new(),
            selected: None,
            rows: Vec::new(),
            index: HashMap::new(),
        }
    }

    /// Builds loaded nodes in preorder with all branches open, then flattens the tree once.
    /// The caller supplies unique ids and puts every parent before its children.
    pub(crate) fn from_expanded_preorder(rows: impl IntoIterator<Item = (K, Option<K>)>) -> Self {
        let mut tree = Self::new();
        for (id, parent) in rows {
            if let Some(parent) = &parent {
                tree.nodes
                    .get_mut(parent)
                    .expect("parent precedes child")
                    .children
                    .push(id.clone());
                tree.expanded.insert(parent.clone());
            } else {
                tree.roots.push(id.clone());
            }
            tree.nodes.insert(
                id,
                Entry {
                    parent,
                    children: Vec::new(),
                    claims: false,
                    loaded: true,
                },
            );
        }
        tree.rebuild();
        tree
    }

    /// Forgets every node, what was open and what was selected.
    pub fn clear(&mut self) {
        *self = Outline::new();
    }

    // ---- What is in the tree ----

    /// How many nodes the tree holds, shown or not.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the tree holds no node.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Whether `id` is a node of the tree.
    pub fn contains(&self, id: &K) -> bool {
        self.nodes.contains_key(id)
    }

    /// The parent of `id`: `None` for a root and for an id the tree does not hold.
    pub fn parent(&self, id: &K) -> Option<&K> {
        self.nodes.get(id)?.parent.as_ref()
    }

    /// The children supplied for `parent`, in their order; the roots for `None`. Empty for a
    /// node without children, one still waiting for them, and an id the tree does not hold.
    pub fn children(&self, parent: Option<&K>) -> &[K] {
        match parent {
            None => &self.roots,
            Some(id) => self.nodes.get(id).map_or(&[][..], |e| &e.children[..]),
        }
    }

    /// Whether `id` gets a chevron: it has children, or claims some that have not been
    /// supplied. False for an id the tree does not hold.
    pub fn has_children(&self, id: &K) -> bool {
        self.nodes.get(id).is_some_and(Entry::has_children)
    }

    /// Whether `id` claims children that [`set_children`](Self::set_children) has not
    /// supplied yet, open or not. False for an id the tree does not hold.
    pub fn awaits_children(&self, id: &K) -> bool {
        self.nodes.get(id).is_some_and(Entry::pending)
    }

    /// Whether `id` is `ancestor` or lies under it. False when either is not in the tree.
    pub fn is_within(&self, id: &K, ancestor: &K) -> bool {
        if !self.contains(ancestor) {
            return false;
        }
        let mut at = self.nodes.get_key_value(id).map(|(k, _)| k);
        while let Some(k) = at {
            if k == ancestor {
                return true;
            }
            at = self.parent(k);
        }
        false
    }

    // ---- The rows ----

    /// The rows, top to bottom: every node all of whose ancestors are open, each parent
    /// followed by its children in their order. The same slice until the next change.
    pub fn visible(&self) -> &[Row<K>] {
        &self.rows
    }

    /// The row index of `id`, or `None` when it is not a row: it is under a closed node, or
    /// not in the tree.
    pub fn index_of(&self, id: &K) -> Option<usize> {
        self.index.get(id).copied()
    }

    /// The open nodes that are rows and still wait for their children, top to bottom: the
    /// listings the caller should fetch, to be answered with
    /// [`set_children`](Self::set_children). It is a question, not a queue: a node stays in
    /// it until it is answered, closed or hidden, so the caller keeps its own note of what it
    /// has already asked for (it needs one anyway, to know which fetch failed). A node that
    /// was opened under a closed parent is not wanted until the parent opens.
    pub fn wanted(&self) -> Vec<K> {
        let loading = self.rows.iter().filter(|r| r.loading);
        loading.map(|r| r.id.clone()).collect()
    }

    // ---- Open and closed ----

    /// Whether `id` is open and has children to show (or to wait for). A node that was
    /// opened and then lost all its children is not open, but is remembered: it shows as
    /// open again when it is given children.
    pub fn is_expanded(&self, id: &K) -> bool {
        self.expanded.contains(id) && self.has_children(id)
    }

    /// Every open node, each parent before its children: what a caller saves to open the
    /// same nodes next time, by calling [`expand`](Self::expand) for each once the node is
    /// there again.
    pub fn expanded(&self) -> Vec<K> {
        let mut out = Vec::new();
        let mut stack: Vec<&K> = self.roots.iter().rev().collect();
        while let Some(id) = stack.pop() {
            if self.is_expanded(id) {
                out.push(id.clone());
            }
            stack.extend(self.children(Some(id)).iter().rev());
        }
        out
    }

    /// Opens `id`. Returns whether it was closed and is open now; false for a node that has
    /// no children and claims none, one that is open already, and an id the tree does not
    /// hold. A node that waits for its children opens with none under it and is then among
    /// [`wanted`](Self::wanted). Opening a node under a closed one is kept for when that one
    /// opens.
    pub fn expand(&mut self, id: &K) -> bool {
        if !self.has_children(id) || self.is_expanded(id) {
            return false;
        }
        self.expanded.insert(id.clone());
        self.rebuild();
        true
    }

    /// Closes `id`. Returns whether it was open. What was open under it stays open for when
    /// it opens again; a selection under it moves to `id` itself, as a tree view does.
    pub fn collapse(&mut self, id: &K) -> bool {
        if !self.is_expanded(id) {
            return false;
        }
        self.expanded.remove(id);
        self.settle();
        true
    }

    /// Opens `id` if it is closed and closes it if it is open: a click on the chevron, a
    /// double click on the row. Returns whether anything changed.
    pub fn toggle(&mut self, id: &K) -> bool {
        if self.is_expanded(id) {
            self.collapse(id)
        } else {
            self.expand(id)
        }
    }

    /// Opens `id` and every node under it that has children or claims some. Returns whether
    /// any node was opened. Only nodes the tree already holds are opened: children that
    /// arrive later arrive closed.
    pub fn expand_all(&mut self, id: &K) -> bool {
        let Some((start, _)) = self.nodes.get_key_value(id) else {
            return false;
        };
        let mut open = Vec::new();
        let mut stack = vec![start];
        while let Some(k) = stack.pop() {
            if self.has_children(k) && !self.expanded.contains(k) {
                open.push(k.clone());
            }
            stack.extend(self.children(Some(k)));
        }
        if open.is_empty() {
            return false;
        }
        self.expanded.extend(open);
        self.rebuild();
        true
    }

    /// Opens every ancestor of `id`, so that it is a row, and gives its row index: for
    /// showing the folder a message is in. `None`, with nothing changed, for an id the tree
    /// does not hold. The caller scrolls to it with
    /// [`rows`](Self::rows)`(..).reveal(index)`.
    pub fn reveal(&mut self, id: &K) -> Option<usize> {
        if !self.contains(id) {
            return None;
        }
        let mut open = Vec::new();
        let mut at = self.parent(id);
        while let Some(p) = at {
            if !self.expanded.contains(p) {
                open.push(p.clone());
            }
            at = self.parent(p);
        }
        if !open.is_empty() {
            self.expanded.extend(open);
            self.rebuild();
        }
        self.index_of(id)
    }

    // ---- The selection ----

    /// The selected node, if one is. It is always a row.
    pub fn selected(&self) -> Option<&K> {
        self.selected.as_ref()
    }

    /// The selected node's row index.
    pub fn selected_index(&self) -> Option<usize> {
        self.index_of(self.selected.as_ref()?)
    }

    /// Selects `id`, opening its ancestors if it was not a row (the selection is always on
    /// screen or a scroll away), and gives its row index. `None`, with the selection as it
    /// was, for an id the tree does not hold.
    pub fn select(&mut self, id: &K) -> Option<usize> {
        let i = self.reveal(id)?;
        self.selected = Some(id.clone());
        Some(i)
    }

    /// Selects nothing. Returns whether a node was selected.
    pub fn deselect(&mut self) -> bool {
        self.selected.take().is_some()
    }

    /// A key of a tree view. `page` is how many rows a page key moves
    /// ([`rows`](Self::rows)`(..).page()`; less than one counts as one). Returns whether the
    /// selection or what is open changed: the caller redraws, scrolls the selection into
    /// view and reads [`wanted`](Self::wanted).
    ///
    /// Up, Down, Home, End and the page keys move through the rows as
    /// [`Rows::nav`] says, and with nothing selected start at the first row (the forward
    /// keys) or the last. Right opens a closed node that has children, moves to the first
    /// child of an open one, and does nothing on a node without children or on one that is
    /// open and still waiting for them. Left closes an open node; on a closed one or one
    /// without children it moves to the parent, and does nothing on a root. `ExpandAll` is
    /// [`expand_all`](Self::expand_all) of the selected node. Left, Right and `ExpandAll`
    /// do nothing with nothing selected.
    pub fn key(&mut self, key: Key, page: usize) -> bool {
        let nav = match key {
            Key::Up => Nav::Up,
            Key::Down => Nav::Down,
            Key::Home => Nav::Home,
            Key::End => Nav::End,
            Key::PageUp => Nav::PageUp,
            Key::PageDown => Nav::PageDown,
            Key::Left | Key::Right | Key::ExpandAll => return self.branch_key(key),
        };
        // A list of rows 1 tall in a viewport `page` tall has pages of `page` rows.
        let rows = Rows::new(1.0, page.max(1) as f32, self.rows.len());
        let at = self.selected_index();
        let Some(to) = rows.nav(at, nav) else {
            return false;
        };
        if at == Some(to) {
            return false;
        }
        self.selected = Some(self.rows[to].id.clone());
        true
    }

    /// Left, Right and `ExpandAll`.
    fn branch_key(&mut self, key: Key) -> bool {
        let Some(id) = self.selected.clone() else {
            return false;
        };
        match key {
            Key::Right if self.is_expanded(&id) => {
                let Some(first) = self.children(Some(&id)).first().cloned() else {
                    return false;
                };
                self.selected = Some(first);
                true
            }
            Key::Right => self.expand(&id),
            Key::Left if self.is_expanded(&id) => self.collapse(&id),
            Key::Left => {
                let Some(parent) = self.parent(&id).cloned() else {
                    return false;
                };
                self.selected = Some(parent);
                true
            }
            _ => self.expand_all(&id),
        }
    }

    // ---- Changing the tree ----

    /// Makes `children` the children of `parent`, in that order, or the roots for `None`:
    /// the first filling of the tree, the answer to [`wanted`](Self::wanted), and a listing
    /// read again. `parent` then no longer waits for children; with an empty list it has
    /// none and loses its chevron.
    ///
    /// A child the tree already holds keeps everything it has: its own children, whether it
    /// is open, whether it has been answered. One that was elsewhere in the tree is moved
    /// here with all under it. A child of `parent` that is not in the new list is removed
    /// with all under it, as [`remove`](Self::remove) does. Skipped, one by one: `parent`
    /// itself and its ancestors (they cannot be under it), and an id given twice (the first
    /// stands).
    ///
    /// Returns false, with nothing changed, when `parent` is not in the tree. The selection
    /// and what is open survive by id; a selection that was removed goes where
    /// [`remove`](Self::remove) says.
    pub fn set_children(
        &mut self,
        parent: Option<&K>,
        children: impl IntoIterator<Item = Node<K>>,
    ) -> bool {
        if let Some(p) = parent
            && !self.contains(p)
        {
            return false;
        }
        let mut seen = HashSet::new();
        let mut list = Vec::new();
        for node in children {
            let above = parent.is_some_and(|p| self.is_within(p, &node.id));
            if !above && seen.insert(node.id.clone()) {
                list.push(node);
            }
        }
        // Take the ones that stay or arrive out of wherever they are; what is then left
        // under the parent is what the new list dropped.
        for node in &list {
            if self.contains(&node.id) {
                self.detach(&node.id);
            }
        }
        for dropped in self.children(parent).to_vec() {
            self.forget(&dropped);
        }
        let ids: Vec<K> = list.iter().map(|n| n.id.clone()).collect();
        for node in list {
            let entry = self.nodes.entry(node.id).or_insert(Entry {
                parent: None,
                children: Vec::new(),
                claims: false,
                loaded: false,
            });
            entry.parent = parent.cloned();
            entry.claims = node.claims;
        }
        match parent {
            None => self.roots = ids,
            Some(p) => {
                if let Some(entry) = self.nodes.get_mut(p) {
                    entry.children = ids;
                    entry.loaded = true;
                }
            }
        }
        self.settle();
        true
    }

    /// Adds one new node under `parent` (among the roots for `None`) as its child number
    /// `index`, or as the last when `index` is past the end: a folder the user just made.
    /// Whether `parent` still waits for its listing is not changed. Returns false, with
    /// nothing changed, when `parent` is not in the tree or the node's id already is.
    pub fn insert(&mut self, parent: Option<&K>, index: usize, node: Node<K>) -> bool {
        if self.contains(&node.id) || parent.is_some_and(|p| !self.contains(p)) {
            return false;
        }
        self.attach(parent, index, node.id.clone());
        self.nodes.insert(
            node.id,
            Entry {
                parent: parent.cloned(),
                children: Vec::new(),
                claims: node.claims,
                loaded: false,
            },
        );
        self.settle();
        true
    }

    /// Removes `id` and everything under it. Returns false for an id the tree does not hold.
    /// A selection that was removed moves to the row above the removed ones (the parent,
    /// when the first child goes); when they were the first rows, to the row that is first
    /// now; and to nothing when no row is left.
    pub fn remove(&mut self, id: &K) -> bool {
        if !self.contains(id) {
            return false;
        }
        self.detach(id);
        self.forget(id);
        self.settle();
        true
    }

    /// Gives the node `id` the new id `to`, in place: its parent, its position, its
    /// children, whether it is open and whether it is selected all stay. For a caller whose
    /// ids say where a node is or what it is called (a folder's path), so that a rename
    /// changes the id; a caller with ids that never change only renames in its own table.
    /// Returns false, with nothing changed, when `id` is not in the tree or `to` already is
    /// (which includes `to` equal to `id`).
    pub fn rename(&mut self, id: &K, to: K) -> bool {
        if self.contains(&to) {
            return false;
        }
        let Some(entry) = self.nodes.remove(id) else {
            return false;
        };
        let siblings = match &entry.parent {
            None => Some(&mut self.roots),
            Some(p) => self.nodes.get_mut(p).map(|e| &mut e.children),
        };
        if let Some(slot) = siblings.and_then(|s| s.iter_mut().find(|k| **k == *id)) {
            *slot = to.clone();
        }
        for child in &entry.children {
            if let Some(e) = self.nodes.get_mut(child) {
                e.parent = Some(to.clone());
            }
        }
        self.nodes.insert(to.clone(), entry);
        if self.expanded.remove(id) {
            self.expanded.insert(to.clone());
        }
        if self.selected.as_ref() == Some(id) {
            self.selected = Some(to);
        }
        self.rebuild();
        true
    }

    /// Moves `id`, with everything under it, to be child number `index` of `parent` (a root
    /// for `None`), counted among the siblings it will have, itself not included; past the
    /// end is the last. Moving within one parent reorders. Returns false, with nothing
    /// changed, when `id` or `parent` is not in the tree, and when `parent` is `id` itself
    /// or lies under it: a node cannot be moved into itself. A selection that the move hid
    /// under a closed node moves to that node.
    pub fn move_to(&mut self, id: &K, parent: Option<&K>, index: usize) -> bool {
        if !self.contains(id) {
            return false;
        }
        if let Some(p) = parent
            && (!self.contains(p) || self.is_within(p, id))
        {
            return false;
        }
        self.detach(id);
        self.attach(parent, index, id.clone());
        if let Some(entry) = self.nodes.get_mut(id) {
            entry.parent = parent.cloned();
        }
        self.settle();
        true
    }

    // ---- Where the rows are ----

    /// The rows as a [`Rows`] of height `row_h` in a viewport `view` tall, scrolled by
    /// `scroll`: the visible range to draw, the scrollbar's thumb, the size of a page, the
    /// offset that brings a row into view and the rubber band all come from it. A size or
    /// offset that is not a number counts as 0.
    pub fn rows(&self, row_h: f32, view: f32, scroll: f32) -> Rows {
        let clean = |v: f32| if v.is_finite() { v } else { 0.0 };
        Rows {
            scroll: clean(scroll),
            ..Rows::new(clean(row_h), clean(view), self.rows.len())
        }
    }

    /// Which row a point falls in, as an index into [`visible`](Self::visible), with the
    /// list in `area` and scrolled by `scroll`: [`Rows::row_at`]. `None` outside the area,
    /// below the last row, and for sizes that are not numbers.
    pub fn row_at(&self, area: Rect, row_h: f32, scroll: f32, x: f32, y: f32) -> Option<usize> {
        if !row_h.is_finite() || !scroll.is_finite() {
            return None;
        }
        self.rows(row_h, area.h, scroll).row_at(area, x, y)
    }

    /// Where row `index` is in `area` with the list scrolled by `scroll`, on screen or not:
    /// [`Rows::rect`]. The caller indents the row's content by its depth inside it. `None`
    /// for an index past the last row and for sizes that are not numbers.
    pub fn rect(&self, area: Rect, row_h: f32, scroll: f32, index: usize) -> Option<Rect> {
        if index >= self.rows.len() || !row_h.is_finite() || !scroll.is_finite() {
            return None;
        }
        Some(self.rows(row_h, area.h, scroll).rect(area, index))
    }

    // ---- Inside ----

    /// Takes `id` out of its parent's list of children (or the roots). Its entry stays.
    fn detach(&mut self, id: &K) {
        let parent = self.nodes.get(id).and_then(|e| e.parent.clone());
        let siblings = match &parent {
            None => Some(&mut self.roots),
            Some(p) => self.nodes.get_mut(p).map(|e| &mut e.children),
        };
        if let Some(siblings) = siblings {
            siblings.retain(|k| k != id);
        }
    }

    /// Puts `id` into the children of `parent` (or the roots) at `index`, or at the end.
    fn attach(&mut self, parent: Option<&K>, index: usize, id: K) {
        let siblings = match parent {
            None => Some(&mut self.roots),
            Some(p) => self.nodes.get_mut(p).map(|e| &mut e.children),
        };
        if let Some(siblings) = siblings {
            siblings.insert(index.min(siblings.len()), id);
        }
    }

    /// Drops the entries of `id` and of everything under it, and what was open among them.
    /// The caller has detached `id` (or is about to replace the list it is in).
    fn forget(&mut self, id: &K) {
        let mut stack = vec![id.clone()];
        while let Some(k) = stack.pop() {
            self.expanded.remove(&k);
            if let Some(entry) = self.nodes.remove(&k) {
                stack.extend(entry.children);
            }
        }
    }

    /// Flattens the tree into the rows again.
    fn rebuild(&mut self) {
        let mut rows = Vec::new();
        let mut index = HashMap::new();
        // Each waiting node with its depth and whether it is the last of its siblings.
        let mut stack: Vec<(&K, usize, bool)> = Vec::new();
        push_siblings(&mut stack, &self.roots, 0);
        while let Some((id, depth, is_last)) = stack.pop() {
            let Some(entry) = self.nodes.get(id) else {
                continue;
            };
            let has_children = entry.has_children();
            let expanded = has_children && self.expanded.contains(id);
            index.insert(id.clone(), rows.len());
            rows.push(Row {
                id: id.clone(),
                depth,
                has_children,
                expanded,
                is_last,
                loading: expanded && entry.pending(),
            });
            if expanded {
                push_siblings(&mut stack, &entry.children, depth + 1);
            }
        }
        self.rows = rows;
        self.index = index;
    }

    /// Rebuilds the rows after a change that may have removed or hidden the selection, and
    /// moves the selection to a row: a removed one to the nearest row above it that is
    /// still there (or the first row), a hidden one to the closed node that hides it.
    fn settle(&mut self) {
        let old = std::mem::take(&mut self.rows);
        let was = self.selected_index_in_old();
        self.rebuild();
        let Some(sel) = self.selected.clone() else {
            return;
        };
        if !self.contains(&sel) {
            let above = old[..was.unwrap_or(0).min(old.len())].iter().rev();
            let kept = above.map(|r| &r.id).find(|id| self.index.contains_key(*id));
            self.selected = kept.or(self.rows.first().map(|r| &r.id)).cloned();
        } else if !self.index.contains_key(&sel) {
            // The highest closed ancestor is the row that stands for everything under it.
            let mut hides = None;
            let mut at = self.parent(&sel);
            while let Some(p) = at {
                if !self.expanded.contains(p) {
                    hides = Some(p);
                }
                at = self.parent(p);
            }
            if let Some(p) = hides.cloned() {
                self.selected = Some(p);
            }
        }
    }

    /// The selection's row in the index as it was before a change: `settle` reads it before
    /// it rebuilds.
    fn selected_index_in_old(&self) -> Option<usize> {
        self.index.get(self.selected.as_ref()?).copied()
    }
}

/// Puts siblings at `depth` on the stack of a flattening, each with whether it is the last of
/// them, backwards, so that the first sibling is taken off first.
fn push_siblings<'a, K>(stack: &mut Vec<(&'a K, usize, bool)>, ids: &'a [K], depth: usize) {
    let last = ids.len().saturating_sub(1);
    for (i, id) in ids.iter().enumerate().rev() {
        stack.push((id, depth, i == last));
    }
}

#[cfg(test)]
mod tests;

//! Two opt-in abilities of a [`Cascade`]'s levels: a filter field at the top of a level, and
//! children that are loaded after the cascade is open. Both were asked for by mdmail: "Move to"
//! as a cascade whose list of folders narrows as the user types, and "Copy to account" whose
//! accounts' folders arrive from a worker thread.
//!
//! # Filtered levels
//!
//! [`Cascade::root_filter`] gives the root a filter field and [`MarkedNode::with_filter`] gives
//! the submenu a node opens one. A level's menu is a [`Menu`], so the field is
//! [`Menu::with_filter`]'s, with the same rules: a row stays when its label has every word of
//! the query, case aside; headings and separators go while a query is typed; the keyboard is in
//! the field while no row is lit. The application passes keys to [`Cascade::key_typed`] (which
//! gives the level's filter the key first) and presses on the field to
//! [`Cascade::menu_mut`]`(level)` and [`Menu::filter_field_mut`], as it does for a plain
//! filtered menu.
//!
//! **A filter searches its own level only**, never the levels below it. Rows keep their places
//! in the tree when the query hides them, so a row that opens a submenu is still openable once
//! it is shown (a click, Right, Enter, the hover delay), and `path()` still names rows by their
//! place in the level. A submenu's filter starts empty each time the submenu opens; the root's
//! query lasts as long as the cascade does.
//!
//! # Children that arrive later
//!
//! [`MarkedNode::lazy`] makes a row whose children are to be loaded. When its submenu opens it
//! shows one disabled row with the caller's words ("Loading...") and the cascade queues one
//! [`ChildrenWanted`] for the row, once. The application polls [`Cascade::take_wanted`] after
//! the events it passes in, starts the load, and when the items arrive calls
//! [`Cascade::set_children`] with the row's path (the same row indices as [`Cascade::path`]:
//! the root's row, then the row in that submenu, and so on). [`Cascade::set_failed`] shows the
//! caller's words for a load that failed, and a lazy row with no children shows its
//! [`when_empty`](MarkedNode::when_empty) words. A submenu that is open is rebuilt in place and
//! is placed again at the next draw, so it fits at the bottom edge with its new height; it keeps
//! its shadow and, under [`Cascade::draw_animated`], does not enter again (its animation is
//! asked of the same id as before). Children set while the submenu is closed are stored in the
//! tree and shown the next time it opens, with no request.
//!
//! Deliberately not here: a request that carries a result (the application owns the worker and
//! the channel), a timeout on a load (the application calls `set_failed`), a filter that
//! descends into submenus, a filter on a submenu while it holds only its placeholder, and a
//! placement of the rebuilt menu before the next draw (the cascade owns no painter).

use super::{Cascade, MarkedNode, Outcome};
use crate::keys::{KeyName, Mods};
use crate::menu::{FilterKey, Item, MarkedItem, Menu};

/// What a lazy row shows and has done, kept in its [`MarkedNode`].
#[derive(Clone, Debug)]
pub(super) struct Lazy {
    state: State,
    loading: String,
    empty: String,
    /// A request for the children was queued and not answered, so none is queued again.
    requested: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Loading,
    Failed(String),
    Loaded,
}

/// A row whose children the application is asked to load ([`Cascade::take_wanted`]).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ChildrenWanted<T> {
    /// The row, as the rows that lead to it from the root: the root's row first. Pass it to
    /// [`Cascade::set_children`] with the items.
    pub path: Vec<usize>,
    /// The id of the row's item, so the application knows what to load ("account 3").
    pub id: T,
}

impl<T> MarkedNode<T> {
    /// The same node with a filter field at the top of the submenu it opens
    /// ([`Menu::with_filter`]; `placeholder` shows while the field is empty). The filter
    /// narrows that submenu's rows only. A node that opens nothing ignores it, and so does a lazy
    /// node's submenu while it holds only its placeholder: the field comes with the children.
    pub fn with_filter(mut self, placeholder: impl Into<String>) -> Self {
        self.filter = Some(placeholder.into());
        self
    }

    /// A row that opens a submenu whose children are loaded later. Opening it shows one disabled
    /// row that reads `loading` and queues a [`ChildrenWanted`] ([`Cascade::take_wanted`]);
    /// [`Cascade::set_children`] fills it in. With `item` of any kind, as [`MarkedNode::new`].
    pub fn lazy(item: impl Into<MarkedItem<T>>, loading: impl Into<String>) -> Self {
        let mut node = Self::new(item);
        node.lazy = Some(Lazy {
            state: State::Loading,
            loading: loading.into(),
            empty: "Empty".to_string(),
            requested: false,
        });
        node
    }

    /// The words of the disabled row a lazy node shows when [`Cascade::set_children`] gave it no
    /// children (default "Empty"). Ignored by a node that is not lazy.
    pub fn when_empty(mut self, text: impl Into<String>) -> Self {
        if let Some(lazy) = self.lazy.as_mut() {
            lazy.empty = text.into();
        }
        self
    }
}

impl<T: Clone> Cascade<T> {
    /// Gives the root menu a filter field ([`Menu::with_filter`]); off by default. See the
    /// module's notes and [`key_typed`](Self::key_typed). Called on a cascade that is open, it
    /// closes its submenus.
    pub fn root_filter(mut self, placeholder: impl Into<String>) -> Self {
        self.root_filter = Some(placeholder.into());
        self.reset();
        self
    }

    /// How many rows of the menu at `level` the query leaves on show (every row, with no
    /// filter or no query); 0 past the last open level.
    pub fn matches(&self, level: usize) -> usize {
        self.menus.get(level).map_or(0, |m| match &m.picker {
            Some(picker) => picker.count(),
            None => (0..m.items.len()).filter(|&i| m.is_shown(i)).count(),
        })
    }

    /// Lights row `row` of the menu at `level` and gives that level the keys, as an
    /// assistive technology's request for the row needs (the accessibility tree, feature
    /// `a11y`, names rows by their level and place). The submenus after `level` close, the rows
    /// that opened the submenus up to `level` are lit again, the row is brought into view at the
    /// next placement, and a change the pointer asked for that still waits is dropped. Then the
    /// application acts as it would for the keyboard: [`key`](Self::key) with Enter chooses the
    /// row, or opens its submenu and moves into it; Right opens the submenu only.
    ///
    /// Returns false, and changes nothing, for a level that is not open, a row past the last
    /// one, a disabled row (a heading, a lazy row's placeholder) and a row a filter hides.
    pub fn highlight(&mut self, level: usize, row: usize) -> bool {
        let Some(menu) = self.menus.get(level) else {
            return false;
        };
        if !menu.items.get(row).is_some_and(|i| i.enabled) || !menu.is_shown(row) {
            return false;
        }
        self.pending = None;
        self.close_after(level);
        self.hold_path(level);
        self.focus = level;
        self.by_key = true;
        if self.menus[level].picker.is_some() {
            self.picker_select(level, row)
        } else {
            self.menus[level].highlight(row)
        }
    }

    /// The node of the row at the end of `path`.
    fn node_at(&self, path: &[usize]) -> Option<&MarkedNode<T>> {
        let (&last, parents) = path.split_last()?;
        self.nodes_at(parents).get(last)
    }

    fn node_at_mut(&mut self, path: &[usize]) -> Option<&mut MarkedNode<T>> {
        let (&last, parents) = path.split_last()?;
        let mut nodes = &mut self.nodes;
        for &i in parents {
            nodes = &mut nodes.get_mut(i)?.children;
        }
        nodes.get_mut(last)
    }

    /// The menu of the submenu the node at `path` opens: its children, or the one disabled row
    /// of a lazy node that has none, in the words of what it is waiting for.
    pub(super) fn submenu_at(&self, path: &[usize]) -> Menu<T> {
        let node = self.node_at(path);
        if let Some(n) = node
            && let Some(picker) = &n.picker
        {
            return self.picker_menu(picker, n.item.id().clone());
        }
        if let Some(n) = node
            && n.children.is_empty()
            && let Some(lazy) = &n.lazy
        {
            let text = match &lazy.state {
                State::Loading => &lazy.loading,
                State::Failed(words) => words,
                State::Loaded => &lazy.empty,
            };
            let row = Item::new(n.item.id().clone(), text.clone()).enabled(false);
            return self.build([row.into()], [], None);
        }
        let filter = node.and_then(|n| n.filter.as_deref());
        self.menu_of(self.nodes_at(path), filter)
    }

    /// Called as the submenu of `path` opens: a lazy row still waiting for its children, or one
    /// whose load failed (a retry), queues its request, once.
    pub(super) fn on_open(&mut self, path: &[usize]) {
        let Some(node) = self.node_at_mut(path) else {
            return;
        };
        let Some(lazy) = node.lazy.as_mut() else {
            return;
        };
        if matches!(lazy.state, State::Failed(_)) {
            lazy.state = State::Loading;
        }
        if lazy.state != State::Loading || lazy.requested {
            return;
        }
        lazy.requested = true;
        let id = node.item.id().clone();
        self.queue(path, id);
    }

    fn queue(&mut self, path: &[usize], id: T) {
        if !self.wanted.iter().any(|w| w.path == path) {
            self.wanted.push(ChildrenWanted {
                path: path.to_vec(),
                id,
            });
        }
    }

    /// The rows whose children are wanted, in the order they were asked for, and forgets them:
    /// each is reported once. Poll it after every event passed to the cascade (the submenu
    /// opens on a pointer's [`tick`](Self::tick), a click or a key), and start the load for
    /// each. Empty when nothing was asked.
    pub fn take_wanted(&mut self) -> Vec<ChildrenWanted<T>> {
        std::mem::take(&mut self.wanted)
    }

    /// Sets the children of the row at `path` (the rows that lead to it from the root, as
    /// [`path`](Self::path) names them), replacing any it had: the arrival of what a lazy row
    /// waited for, or a refresh of children that were there. Returns false, and changes
    /// nothing, when `path` names no row that opens a submenu, or when it names a row that is not
    /// lazy and `children` is empty (a plain submenu cannot be emptied, as [`MarkedNode::submenu`]
    /// of no children is a leaf).
    /// For a delayed answer, [`set_children_for`](Self::set_children_for) also checks the id.
    ///
    /// The children are stored in the tree whether the submenu is open or not: closed, they show
    /// the next time it opens, with no request. Open, the submenu is rebuilt in place: submenus
    /// open beside it close; its query (if it has a filter) is kept; the lit row stays on the row
    /// with the same label, or on the same place, or the first row; when the keys had just moved
    /// into the placeholder (Right, Enter) the first row is lit; and the menu is placed again at
    /// the next draw, so it fits the area at its new size. The scroll starts at the top unless a
    /// row is lit. Hit-testing waits for that draw: pass pointer events after it. For damage, mark
    /// [`presence_bounds`](Self::presence_bounds) from before the call and after the next draw.
    pub fn set_children<N: Into<MarkedNode<T>>>(
        &mut self,
        path: &[usize],
        children: impl IntoIterator<Item = N>,
    ) -> bool {
        let children: Vec<MarkedNode<T>> = children.into_iter().map(Into::into).collect();
        let Some(node) = self.node_at_mut(path) else {
            return false;
        };
        if node.picker.is_some() || !node.opens() || (children.is_empty() && node.lazy.is_none()) {
            return false;
        }
        node.children = children;
        if let Some(lazy) = node.lazy.as_mut() {
            lazy.state = State::Loaded;
            lazy.requested = true;
        }
        self.wanted.retain(|w| w.path != path);
        self.rebuild(path);
        true
    }

    /// Sets children only if the row at `path` still has `id`. This is safer than
    /// [`set_children`](Self::set_children) when rows can be reordered during a load. Returns
    /// false without changing anything on an id mismatch or invalid path.
    pub fn set_children_for<N: Into<MarkedNode<T>>>(
        &mut self,
        path: &[usize],
        id: &T,
        children: impl IntoIterator<Item = N>,
    ) -> bool
    where
        T: PartialEq,
    {
        if !self.node_at(path).is_some_and(|node| node.item.id() == id) {
            return false;
        }
        self.set_children(path, children)
    }

    /// Shows a failure only if the row at `path` still has `id`. This is safer than
    /// [`set_failed`](Self::set_failed) when rows can be reordered during a load. Returns
    /// false without changing anything on an id mismatch or invalid path.
    pub fn set_failed_for(&mut self, path: &[usize], id: &T, words: impl Into<String>) -> bool
    where
        T: PartialEq,
    {
        if !self.node_at(path).is_some_and(|node| node.item.id() == id) {
            return false;
        }
        self.set_failed(path, words)
    }

    /// Shows `words` in the disabled row of the lazy row at `path`, for a load that failed:
    /// its children are dropped. The next time the submenu opens it is asked for again. False
    /// when `path` names no lazy row. An open submenu is rebuilt as in
    /// [`set_children`](Self::set_children). For a delayed answer,
    /// [`set_failed_for`](Self::set_failed_for) also checks the id.
    pub fn set_failed(&mut self, path: &[usize], words: impl Into<String>) -> bool {
        let Some(node) = self.node_at_mut(path) else {
            return false;
        };
        let Some(lazy) = node.lazy.as_mut() else {
            return false;
        };
        lazy.state = State::Failed(words.into());
        lazy.requested = false;
        node.children.clear();
        self.wanted.retain(|w| w.path != path);
        self.rebuild(path);
        true
    }

    /// Asks for the children of the row at `path` again, to refresh them: queues a
    /// [`ChildrenWanted`] (once, until taken) and changes nothing that is shown, so the old rows
    /// stay until [`set_children`](Self::set_children) replaces them. False when `path` names no
    /// row that opens a submenu.
    pub fn refresh(&mut self, path: &[usize]) -> bool {
        let Some(node) = self.node_at_mut(path) else {
            return false;
        };
        if node.picker.is_some() || !node.opens() {
            return false;
        }
        if let Some(lazy) = node.lazy.as_mut() {
            lazy.requested = true;
        }
        let id = node.item.id().clone();
        self.queue(path, id);
        true
    }

    /// Replaces the open menu of the submenu at `path` with one made from the tree now, if that
    /// submenu is open.
    fn rebuild(&mut self, path: &[usize]) {
        let level = path.len();
        if self.path.len() < level || self.path[..level] != *path || self.menus.len() <= level {
            return;
        }
        self.close_after(level);
        let Some(mut old) = self.menus.pop() else {
            return;
        };
        old.follow_query();
        let mut menu = self.submenu_at(path);
        menu.around = old.around;
        if old.has_filter() && menu.has_filter() {
            menu.set_query(old.query());
        }
        match old.hover {
            Some(row) => {
                let same = old.items.get(row).and_then(|item| {
                    menu.items
                        .iter()
                        .position(|i| i.label == item.label && i.enabled)
                });
                let n = menu.items.len().max(1);
                if !menu.highlight(same.unwrap_or_else(|| row.min(n - 1))) {
                    menu.step(true);
                }
            }
            None if self.by_key && self.focus == level && !menu.has_filter() => menu.step(true),
            None => {}
        }
        // Rows that arrive while the thumb is held do not end the drag or jump back to the top.
        menu.keep_held_bar(&old);
        self.menus.push(menu);
    }

    /// The key as the filter of the level that has the keys takes it; `None` when the level has
    /// none or the key is the cascade's own (see [`key_typed`](Self::key_typed)).
    pub(super) fn filter_key(
        &mut self,
        k: usize,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        repeat: bool,
    ) -> Option<Outcome<T>> {
        if !self.menus[k].has_filter() {
            return None;
        }
        self.menus[k].follow_query_for_key();
        if *key == KeyName::Left && self.menus[k].query().is_empty() {
            return None;
        }
        if matches!(key, KeyName::Enter | KeyName::Space) && self.menus[k].lit_out_of_view() {
            // The row of an open submenu may be out of view: the submenu itself is not.
            let opener = self.path.get(k) == self.menus[k].hover.as_ref();
            return (!opener).then_some(Outcome::Nothing);
        }
        let letter;
        let typed = match (typed, key) {
            (None, KeyName::Char(c)) if !mods.ctrl && !mods.alt && !mods.control => {
                letter = c.to_string();
                Some(letter.as_str())
            }
            _ => typed,
        };
        match self.menus[k].filter_key(key, mods, typed, repeat) {
            FilterKey::Unused if *key == KeyName::Up && self.menus[k].hover.is_none() => {
                Some(Outcome::Nothing)
            }
            FilterKey::Unused => None,
            _ => {
                // The row that opened a submenu is no longer lit, or the rows changed.
                self.close_after(k);
                Some(Outcome::Changed)
            }
        }
    }
}

#[cfg(test)]
#[path = "submenu_levels_tests.rs"]
mod tests;

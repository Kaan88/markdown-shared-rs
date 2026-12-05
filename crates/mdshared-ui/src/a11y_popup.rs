//! Accessibility nodes for the popups the toolkit draws: an open [`Menu`], a [`Cascade`] with its
//! open submenus, a [`Dropdown`]'s list, a [`ComboBox`]'s suggestions and the [`Palette`]
//! (roadmap TK-5). Each builder reads the model that draws and adds the popup's nodes to the
//! [`Tree`]; none draws or changes anything. What each gives, the ids, how the shortcut reaches a
//! reader and how an application answers a request are in the "Popups" section of the
//! [`a11y`](super) module's documentation; this file is the code.
//!
//! Deliberately not here: the popups' own pointer and key handling (the models have it); the
//! query box's private edit menu in the palette; a menu bar; a popup that is a window of its own
//! (roadmap K2); and any change to [`combo_box`](super::combo_box), [`menu_button`](super::menu_button)
//! or the other builders.

use accesskit::{Action, HasPopup, Node, NodeId, Role, Toggled};

use super::{Tree, bounds, clip, dialog, id, item_id, labelled, named, text, text_input};
use crate::combo::ComboBox;
use crate::dropdown::Dropdown;
use crate::gfx::Rect;
use crate::menu::Menu;
use crate::palette::{Palette, Row};
use crate::submenu::Cascade;

/// The nodes a popup builder added, by id, for the application to connect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PopupNodes {
    /// The popup's node: a child of the window (or of whatever the application puts it in), and
    /// what [`Tree::hide_behind`] and [`set_controls`] take.
    pub popup: NodeId,
    /// The row that is current: the menu's highlight, the list's highlight, the palette's
    /// selection. `None` when no row is.
    pub active: Option<NodeId>,
    /// The popup's own text field: a filtered menu's, the palette's query box.
    pub field: Option<NodeId>,
}

/// The text field of a combo box, with the list its suggestions open (UIA ExpandCollapse and
/// Value, settable): a combo box that takes typed text, beside [`combo_box`](super::combo_box),
/// which only picks. `text` is what the field holds and `open` whether the list is shown. Connect
/// the list with [`set_controls`] and its current row with [`set_active_descendant`].
pub fn editable_combo_box(label: &str, author: &str, r: Rect, text: &str, open: bool) -> Node {
    let mut n = named(Role::EditableComboBox, label, author, r);
    n.set_value(text);
    n.set_expanded(open);
    n.add_action(Action::Expand);
    n.add_action(Action::Collapse);
    n.add_action(Action::Focus);
    n.add_action(Action::SetValue);
    n
}

/// Makes `item` the row `owner` has as its current one (UIA's reader says that row while the
/// keyboard stays in the owner), or none for `None`. `owner` must have been added to `tree`
/// since [`Tree::begin`]; returns false, and does nothing, when it was not.
pub fn set_active_descendant(tree: &mut Tree, owner: NodeId, item: Option<NodeId>) -> bool {
    let Some(node) = tree.get_mut(owner) else {
        return false;
    };
    match item {
        Some(item) => node.set_active_descendant(item),
        None => node.clear_active_descendant(),
    }
    true
}

/// Says that `owner` controls the popup `popup` (a field and its list). `owner` must have been
/// added to `tree` since [`Tree::begin`]; returns false, and does nothing, when it was not.
pub fn set_controls(tree: &mut Tree, owner: NodeId, popup: NodeId) -> bool {
    let Some(node) = tree.get_mut(owner) else {
        return false;
    };
    node.set_controls(vec![popup]);
    true
}

// ---- menus --------------------------------------------------------------------------------------

/// One menu of a [`menu`] or a [`cascade`]: how it is named and which row has its submenu open.
struct Level<'a> {
    label: &'a str,
    /// The author id of the menu node, "" for none.
    author: &'a str,
    id: NodeId,
    /// The row whose submenu is open, and that submenu's node.
    open: Option<(usize, NodeId)>,
}

/// A row that is not a heading and not disabled: what a reader counts ("2 of 5").
fn actionable<T: Clone>(m: &Menu<T>, i: usize) -> bool {
    m.is_shown(i) && !m.is_heading(i) && m.items[i].enabled
}

/// The description of a menu row: its detail line and its hint, once each, joined with ", ".
fn description<T: Clone>(m: &Menu<T>, i: usize) -> Option<String> {
    let hint = m.items[i].hint.as_str();
    let detail = m.rich(i).and_then(|r| r.detail.as_deref()).unwrap_or("");
    let text = match (detail.is_empty(), hint.is_empty()) {
        (true, true) => return None,
        (false, true) => detail.to_string(),
        (true, false) => hint.to_string(),
        (false, false) if detail.contains(hint) => detail.to_string(),
        (false, false) => format!("{detail}, {hint}"),
    };
    Some(text)
}

/// The node of row `i` of `m`, which is shown. `pos` is its place among the actionable rows,
/// and `submenu` the node of the submenu it has open.
fn menu_row<T: Clone>(
    m: &Menu<T>,
    i: usize,
    body: Rect,
    pos: Option<usize>,
    submenu: Option<NodeId>,
) -> Node {
    let item = &m.items[i];
    let (name, key) = m.shown(&item.label);
    let mut n = if m.is_heading(i) {
        // A heading is read as text: as `text` does, the label and the value are the words.
        let mut n = Node::new(Role::Label);
        n.set_value(&*name);
        n
    } else if m.is_radio(i) {
        Node::new(Role::MenuItemRadio)
    } else if item.checkable {
        Node::new(Role::MenuItemCheckBox)
    } else {
        Node::new(Role::MenuItem)
    };
    n.set_label(&*name);
    if let Some(b) = clip(m.row_rect(i), body) {
        n.set_bounds(bounds(b));
    }
    if m.is_heading(i) {
        return n;
    }
    if m.is_radio(i) || item.checkable {
        n.set_toggled(if item.checked {
            Toggled::True
        } else {
            Toggled::False
        });
    }
    if let Some(key) = key {
        n.set_access_key(&name[key]);
    }
    if !item.hint.is_empty() {
        n.set_keyboard_shortcut(item.hint.as_str());
    }
    if let Some(d) = description(m, i) {
        n.set_description(d);
    }
    if !item.enabled {
        n.set_disabled();
        return n;
    }
    if let Some(p) = pos {
        n.set_position_in_set(p);
    }
    if m.opens_submenu(i) {
        n.set_has_popup(HasPopup::Menu);
        n.set_expanded(submenu.is_some());
        n.add_action(Action::Expand);
        n.add_action(Action::Collapse);
        if let Some(sub) = submenu {
            n.set_children(vec![sub]);
        }
    } else {
        n.add_action(Action::Click);
    }
    n.add_action(Action::Focus);
    n.add_action(Action::ScrollIntoView);
    n
}

/// Adds the menu `m` and its rows to `tree`; the id of its filter field, if it has one.
fn add_menu<T: Clone>(tree: &mut Tree, m: &Menu<T>, level: &Level) -> Option<NodeId> {
    let body = m.body_rect();
    let total = (0..m.items.len()).filter(|&i| actionable(m, i)).count();
    let mut kids = Vec::with_capacity(m.items.len() + 1);
    let mut filter = None;
    if m.has_filter() {
        let author = format!("{}Filter", level.author);
        let hint = m.filter_hint();
        let name = if hint.is_empty() { level.label } else { hint };
        let fid = id(&author);
        tree.add(
            fid,
            text_input(name, &author, m.filter_rect(), m.query(), false),
        );
        kids.push(fid);
        filter = Some(fid);
    }
    let mut pos = 0;
    for i in (0..m.items.len()).filter(|&i| m.is_shown(i)) {
        let counted = actionable(m, i);
        let submenu = level.open.filter(|(row, _)| *row == i).map(|(_, sub)| sub);
        let node = menu_row(m, i, body, counted.then_some(pos), submenu);
        pos += usize::from(counted);
        let rid = item_id(level.id, i);
        tree.add(rid, node);
        kids.push(rid);
    }
    let mut n = named(Role::Menu, level.label, level.author, m.rect());
    n.set_size_of_set(total);
    n.set_children(kids);
    tree.add(level.id, n);
    filter
}

/// The row of `m` that is lit, as a node of the menu `menu_id`.
fn lit_row<T: Clone>(m: &Menu<T>, menu_id: NodeId) -> Option<NodeId> {
    m.hover
        .filter(|&i| m.is_shown(i))
        .map(|i| item_id(menu_id, i))
}

/// Adds an open menu `m` and its rows to `tree`: a `Menu` node named `label` (its AutomationId
/// is `author`) with a child for each row the filter leaves, as the module says; a menu with a
/// filter field has the field first, named by the filter's hint, and gives it as
/// [`PopupNodes::field`] (`SetValue` on it is [`Menu::set_query`]). The row the menu lights is
/// [`PopupNodes::active`]. An unplaced menu and one with a NaN rectangle give rows without
/// bounds. Put [`PopupNodes::popup`] among the window's children (for a menu with an owner, in a
/// [`group`](super::group) with the owner, which is what [`Tree::hide_behind`] takes, so that the
/// owner's `Collapse` is still accepted), and give [`PopupNodes::active`] to [`Tree::end`] as the
/// focus.
pub fn menu<T: Clone>(tree: &mut Tree, m: &Menu<T>, label: &str, author: &str) -> PopupNodes {
    let menu_id = id(author);
    let level = Level {
        label,
        author,
        id: menu_id,
        open: None,
    };
    let field = add_menu(tree, m, &level);
    PopupNodes {
        popup: menu_id,
        active: lit_row(m, menu_id),
        field,
    }
}

/// The ids of the menus a cascade has open, the root first.
fn level_ids<T: Clone>(author: &str, c: &Cascade<T>) -> Vec<NodeId> {
    let mut ids = vec![id(author)];
    for &row in c.path().iter().take(c.depth().saturating_sub(1)) {
        let from = *ids.last().unwrap_or(&id(author));
        ids.push(item_id(item_id(from, row), usize::MAX));
    }
    ids
}

/// Adds a cascade's open menus to `tree`: the root as [`menu`] adds a menu, and the submenu a row
/// has open as that row's only child, which is itself a `Menu` node with its rows, and so on
/// down the open path. The row that opened it is expanded; a row whose submenu is closed is
/// collapsed and has no children (its items are not nodes until it opens). A lazy row's
/// placeholder ("Loading...") is a disabled row. [`PopupNodes::active`] is the lit row of the
/// level that has the keys ([`Cascade::focus`]), and [`PopupNodes::field`] that level's filter
/// field, if it has one. A [`FieldInput::menu`](crate::textfield::FieldInput::menu) and a
/// [`TextArea::menu`](crate::textarea::TextArea::menu) are cascades. Put [`PopupNodes::popup`]
/// among the window's children; with an owner, in a [`group`](super::group) with it, which is
/// what [`Tree::hide_behind`] takes (see [`menu`]).
pub fn cascade<T: Clone>(tree: &mut Tree, c: &Cascade<T>, label: &str, author: &str) -> PopupNodes {
    let ids = level_ids(author, c);
    let focus = c.focus().min(ids.len() - 1);
    let mut nodes = PopupNodes {
        popup: ids[0],
        active: None,
        field: None,
    };
    let mut name = label.to_string();
    let mut authors = author.to_string();
    for (k, menu_id) in ids.iter().enumerate() {
        let Some(m) = c.menu(k) else { break };
        if k > 0 {
            // The submenu is named as the row that opened it, as drawn.
            let parent = c.menu(k - 1);
            name = parent
                .and_then(|p| {
                    let row = p.items.get(c.path()[k - 1])?;
                    Some(p.shown(&row.label).0.into_owned())
                })
                .unwrap_or_default();
            authors = format!("{author}Level{k}");
        }
        let open = ids.get(k + 1).map(|sub| (c.path()[k], *sub));
        let level = Level {
            label: &name,
            author: &authors,
            id: *menu_id,
            open,
        };
        let filter = add_menu(tree, m, &level);
        if k == focus {
            nodes.active = lit_row(m, *menu_id);
            nodes.field = filter;
        }
    }
    nodes
}

/// The level and row of the cascade's row that `node` is, for a [`Request`](super::Request) on
/// it: the root is level 0. `None` for a node that is no row of a menu the cascade has open (a
/// menu, a filter field, a row of a submenu that has since closed).
pub fn cascade_row<T: Clone>(author: &str, c: &Cascade<T>, node: NodeId) -> Option<(usize, usize)> {
    let ids = level_ids(author, c);
    ids.iter().enumerate().find_map(|(level, menu_id)| {
        let m = c.menu(level)?;
        let row = (0..m.items.len()).find(|&i| item_id(*menu_id, i) == node)?;
        Some((level, row))
    })
}

// ---- lists --------------------------------------------------------------------------------------

/// Adds the list a menu of options is as a `ListBox` and its `ListBoxOption`s. The key of a row
/// is the id of its item; `selected(key)` says whether the option is the chosen one.
fn list_popup(
    tree: &mut Tree,
    m: &Menu<usize>,
    label: &str,
    author: &str,
    selected: impl Fn(usize) -> bool,
) -> PopupNodes {
    let list_id = id(author);
    let body = m.option_viewport();
    let mut kids = Vec::with_capacity(m.items.len());
    for (row, item) in m.items.iter().enumerate().filter(|(i, _)| m.is_shown(*i)) {
        let rid = item_id(list_id, item.id);
        let mut n = labelled(Role::ListBoxOption, &m.shown(&item.label).0, "");
        if let Some(b) = clip(m.row_rect(row), body) {
            n.set_bounds(bounds(b));
        }
        n.set_position_in_set(row);
        n.set_selected(selected(item.id));
        if item.enabled {
            n.add_action(Action::Click);
            n.add_action(Action::ScrollIntoView);
            n.add_action(Action::Focus);
        } else {
            n.set_disabled();
        }
        tree.add(rid, n);
        kids.push(rid);
    }
    let mut n = named(Role::ListBox, label, author, m.rect());
    n.set_size_of_set(kids.len());
    n.set_children(kids);
    tree.add(list_id, n);
    let active = m
        .hover
        .filter(|&i| m.is_shown(i))
        .and_then(|i| m.items.get(i))
        .map(|item| item_id(list_id, item.id));
    PopupNodes {
        popup: list_id,
        active,
        field: None,
    }
}

/// Adds the open list of a [`Dropdown`] to `tree`: a `ListBox` named `label` with a
/// `ListBoxOption` for each option, the chosen one selected, and `None` while the list is closed.
/// A row's key is its option's index ([`key_of`] with [`Dropdown::len`] maps a request's node
/// back). [`PopupNodes::active`] is the highlighted option. The page stays usable behind the
/// list, so do not [`hide_behind`](Tree::hide_behind) it; connect it to the closed control's node
/// with [`set_controls`] and [`set_active_descendant`], and keep that node the focus.
pub fn dropdown_list<T>(
    tree: &mut Tree,
    d: &Dropdown<T>,
    label: &str,
    author: &str,
) -> Option<PopupNodes> {
    let m = d.menu()?;
    let chosen: Vec<bool> = m.items.iter().map(|i| i.checked).collect();
    Some(list_popup(tree, m, label, author, |k| {
        chosen.get(k).copied().unwrap_or(false)
    }))
}

/// Adds the open suggestion list of a [`ComboBox`] to `tree`, as [`dropdown_list`] does a
/// drop-down's, and `None` while it is closed. A row's key is the index of its suggestion in
/// [`ComboBox::suggestions`], so the ids of the rows a longer text leaves are the ones they had
/// ([`key_of`] with `suggestions().len()` maps a request's node back, and the row's position is
/// its place in [`ComboBox::shown`]). A row is selected when its suggestion is the field's text.
/// [`PopupNodes::active`] is the highlighted row. The owner is an
/// [`editable_combo_box`].
pub fn combo_list(tree: &mut Tree, c: &ComboBox, label: &str, author: &str) -> Option<PopupNodes> {
    let m = c.menu()?;
    let typed = c.text();
    Some(list_popup(tree, m, label, author, |k| {
        c.suggestions().get(k).is_some_and(|s| s == typed)
    }))
}

// ---- the palette --------------------------------------------------------------------------------

/// The node a heading or a note of the palette is: text with no actions.
fn plain_row(label: &str, r: Option<Rect>) -> Node {
    let mut n = Node::new(Role::Label);
    n.set_label(label);
    n.set_value(label);
    if let Some(r) = r {
        n.set_bounds(bounds(r));
    }
    n
}

/// Adds the command palette to `tree`: a modal `Dialog` named `label`, the card, with the query
/// box (a text input, value the query, `"{author}Query"`, given as [`PopupNodes::field`]), the
/// message row if the palette has one (a button, `"{author}Message"`, which takes `Click` only
/// while no entry is selected, as only then does Enter submit), the results (a `ListBox`,
/// `"{author}Results"`, counting every entry) and the footer's text. The results' rows are
/// `ListBoxOption`s keyed by the entry's `id`, none of them `selected` (the highlight is not a
/// selection, and a selected row cannot be invoked, so every enabled row takes `Click`; the
/// highlighted one is [`PopupNodes::active`]), described by the hint
/// the entry shows; a heading or a note is a label with no actions; a disabled entry is
/// disabled. While group headers are drawn (an empty query and named groups) the rows of each
/// group are children of a `Group` named for it, `"{author}Group{g}"`. Rows are bounded to the
/// list. [`PopupNodes::active`] is the selected row. Put [`PopupNodes::popup`] among the window's
/// children and [`hide_behind`](Tree::hide_behind) it. The query box keeps the keyboard: end the
/// frame with [`PopupNodes::field`] as the focus and give it [`set_active_descendant`].
/// The query box's edit menu is not exposed.
pub fn palette(tree: &mut Tree, p: &Palette, label: &str, author: &str) -> PopupNodes {
    let card_id = id(author);
    let list_area = p.list_rect();
    let results_id = id(&format!("{author}Results"));
    let selected = p.selected_index();
    let mut active = None;

    let mut results: Vec<NodeId> = Vec::new();
    let mut open: Option<OpenGroup> = None;
    let mut seen: Vec<u8> = Vec::new();
    for i in 0..p.len() {
        let Some(e) = p.listed(i) else { break };
        let rect = p.row_rect(i);
        let r = clip(rect, list_area);
        if let Some(header) = p.header_rect(i) {
            finish_group(tree, p, open.take(), list_area, &mut results);
            // A group shown twice (its entries not together) gets a suffix on the second.
            let n = seen.iter().filter(|g| **g == e.group).count();
            seen.push(e.group);
            let suffix = if n == 0 {
                String::new()
            } else {
                format!("_{n}")
            };
            let author = format!("{author}Group{}{suffix}", e.group);
            open = Some(OpenGroup {
                number: e.group,
                id: id(&author),
                author,
                kids: Vec::new(),
                area: header,
            });
        } else if open.as_ref().is_some_and(|g| g.number != e.group) {
            finish_group(tree, p, open.take(), list_area, &mut results);
        }
        let rid = item_id(results_id, e.id as usize);
        let node = if e.row != Row::Normal {
            plain_row(&e.label, r)
        } else {
            let mut n = labelled(Role::ListBoxOption, &e.label, "");
            if let Some(r) = r {
                n.set_bounds(bounds(r));
            }
            if !e.hint.is_empty() {
                n.set_description(e.hint.as_str());
            }
            n.set_position_in_set(i);
            // The highlight is not the selection: a row that is `selected` is not invocable and
            // Select on it sends nothing, so the current row would be the one a client could not
            // choose. [`PopupNodes::active`] and `active_descendant` say which row is current.
            if e.enabled {
                n.add_action(Action::Click);
                n.add_action(Action::ScrollIntoView);
                n.add_action(Action::Focus);
            } else {
                n.set_disabled();
            }
            n
        };
        if selected == Some(i) {
            active = Some(rid);
        }
        tree.add(rid, node);
        match open.as_mut() {
            Some(g) => {
                g.kids.push(rid);
                g.area = union(g.area, rect);
            }
            None => results.push(rid),
        }
    }
    finish_group(tree, p, open.take(), list_area, &mut results);

    let mut list = named(Role::ListBox, label, &format!("{author}Results"), list_area);
    list.set_size_of_set(p.len());
    list.set_children(results);
    tree.add(results_id, list);

    let query_author = format!("{author}Query");
    let query_id = id(&query_author);
    let hint = p.hint_text();
    tree.add(
        query_id,
        text_input(
            if hint.is_empty() { label } else { hint },
            &query_author,
            p.field_rect(),
            p.query(),
            false,
        ),
    );

    let mut kids = vec![query_id];
    if let Some((words, rect)) = p.message_row() {
        let message_author = format!("{author}Message");
        let mut b = super::button(&words, &message_author, Rect::default(), selected.is_some());
        match clip(rect, list_area) {
            Some(r) => b.set_bounds(bounds(r)),
            None => b.clear_bounds(),
        }
        let mid = id(&message_author);
        tree.add(mid, b);
        kids.push(mid);
    }
    kids.push(results_id);
    let (words, rect) = p.footer_row();
    if !words.is_empty() {
        let footer_author = format!("{author}Footer");
        let fid = id(&footer_author);
        tree.add(fid, text(&words, &footer_author, rect));
        kids.push(fid);
    }
    tree.add(card_id, dialog(label, author, p.rect(), true, kids));
    PopupNodes {
        popup: card_id,
        active,
        field: Some(query_id),
    }
}

/// A group of the palette's results being filled: its header's place and its rows so far.
struct OpenGroup {
    number: u8,
    id: NodeId,
    author: String,
    kids: Vec<NodeId>,
    /// The header and the rows so far, joined.
    area: Rect,
}

/// Adds the group `g` (if there is one) to `tree` and to the results' children.
fn finish_group(
    tree: &mut Tree,
    p: &Palette,
    g: Option<OpenGroup>,
    list_area: Rect,
    results: &mut Vec<NodeId>,
) {
    let Some(g) = g else { return };
    let mut n = labelled(
        Role::Group,
        p.group_label(g.number).unwrap_or(""),
        &g.author,
    );
    if let Some(r) = clip(g.area, list_area) {
        n.set_bounds(bounds(r));
    }
    n.set_children(g.kids);
    tree.add(g.id, n);
    results.push(g.id);
}

/// The smallest rectangle holding `a` and `b`.
fn union(a: Rect, b: Rect) -> Rect {
    let (x0, y0) = (a.x.min(b.x), a.y.min(b.y));
    let (x1, y1) = (a.right().max(b.right()), a.bottom().max(b.bottom()));
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// The id of the entry of `p` whose row `node` is, for a [`Request`](super::Request) on it; its
/// position in [`Palette::listed_ids`] is the argument of [`Palette::select`]. `None` for a
/// node that is not a row of the palette's list (the query box, a group, the message).
pub fn palette_entry(author: &str, p: &Palette, node: NodeId) -> Option<u32> {
    let results_id = id(&format!("{author}Results"));
    p.listed_ids()
        .into_iter()
        .find(|&e| item_id(results_id, e as usize) == node)
}

#[cfg(test)]
#[path = "a11y_popup_tests.rs"]
mod tests;

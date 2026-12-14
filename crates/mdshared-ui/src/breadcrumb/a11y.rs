//! Accessibility nodes for [`PathBar`] (feature `a11y`), following the toolkit's conventions
//! (`crate::a11y`):
//!
//! - Container: a `Group` with author id `author` and label `label`, bounded to
//!   [`Layout::used_rect`].
//! - Children are emitted in visual left-to-right order (L3): optional Up button, optional
//!   leading scroll indicator, segments/chevrons with `"…"` overflow placed at its visual
//!   collapsed position, optional trailing scroll indicator, and optional Star button.
//! - In edit mode: `EditableComboBox` (`"{author}Field"`) and optional polite live message
//!   (`"{author}Message"`).
//! - Active popup: an open [`FieldInput`] context menu (`"{author}EditMenu"` via
//!   [`a11y::cascade`]) takes precedence over the completion dropdown (M7); otherwise an open
//!   chevron, overflow or completion menu (`"{author}Menu"` via [`a11y::menu`]) is exposed when
//!   its anchor still exists in `layout` (M4).

use accesskit::{NodeId, Toggled};

use crate::a11y::{self, PopupNodes, Tree};

use super::layout::Layout;
use super::model::PathBar;
use super::popup::OpenPopup;
use super::{Event, FocusTarget, Outcome};

/// The AccessKit nodes added for a [`PathBar`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PathBarNodes {
    /// The bar's container group node (place among the window's children).
    pub bar: NodeId,
    /// The node that should receive accessible focus when the path bar has keyboard focus
    /// (the active edit-menu row, the text field in edit mode, the active menu row when a
    /// chevron/overflow menu is open, or the reconciled focused breadcrumb button).
    pub focus: NodeId,
    /// The active popup's nodes (field edit menu cascade, chevron menu, overflow menu, or
    /// completion list), if any.
    pub popup: Option<PopupNodes>,
}

/// Which control of a [`PathBar`] an incoming [`a11y::Request`] targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum A11yTarget {
    /// The optional Up button.
    Up,
    /// The leading scroll button in [`Overflow::Scroll`](super::Overflow::Scroll) mode.
    ScrollLeft,
    /// The trailing scroll button in [`Overflow::Scroll`](super::Overflow::Scroll) mode.
    ScrollRight,
    /// The `"…"` overflow button.
    Overflow,
    /// Breadcrumb segment `usize`.
    Segment(usize),
    /// Clickable chevron button for segment `usize`.
    Chevron(usize),
    /// The optional Star toggle button.
    Star,
    /// The inline edit text field.
    Field,
    /// Row `usize` of the currently open chevron, overflow, or completion menu.
    MenuRow(usize),
    /// Row `(level, row)` of the open [`FieldInput`] context menu cascade (M7).
    EditMenuRow { level: usize, row: usize },
}

impl<K: Clone + PartialEq, M: Clone> PathBar<K, M> {
    /// Adds the path bar's nodes (and any active popup's nodes) to `tree`.
    ///
    /// `label` names the path bar container (e.g. `"Path"` or `"Address bar"`) and `author` is
    /// its stable author id (e.g. `"PathBar"`). Put [`PathBarNodes::bar`] (and
    /// [`PathBarNodes::popup`]'s `popup` when `Some`) among the window's children.
    pub fn a11y(
        &self,
        tree: &mut Tree,
        layout: &Layout,
        label: &str,
        author: &str,
    ) -> PathBarNodes {
        let bar_id = a11y::id(author);
        let mut kids: Vec<NodeId> = Vec::new();
        let mut focus = bar_id;
        let effective_focus = self.effective_focus(layout);

        if let Some(up) = layout.up_rect {
            let up_author = format!("{author}Up");
            let up_id = a11y::id(&up_author);
            tree.add(
                up_id,
                a11y::button(&self.labels.up, &up_author, up, !self.up_enabled),
            );
            kids.push(up_id);
            if effective_focus == Some(FocusTarget::Up) {
                focus = up_id;
            }
        }

        let mut field_id = None;
        if self.editing {
            let f_author = format!("{author}Field");
            let fid = a11y::id(&f_author);
            let mut node = a11y::editable_combo_box(
                &self.labels.field,
                &f_author,
                layout.field_rect,
                self.field.text(),
                self.is_completion_open() && !self.field_input.menu_open(),
            );
            if !self.placeholder.is_empty() {
                node.set_placeholder(self.placeholder.as_str());
            }
            tree.add(fid, node);
            kids.push(fid);
            field_id = Some(fid);
            focus = fid;

            if let (Some(msg_rect), Some((msg, _))) = (layout.message_rect, self.message()) {
                let m_author = format!("{author}Message");
                let mid = a11y::id(&m_author);
                tree.add(mid, a11y::live_text(msg, &m_author, msg_rect));
                kids.push(mid);
            }
        } else {
            if let Some(sl) = layout.scroll_left_rect {
                let sl_author = format!("{author}ScrollLeft");
                let sl_id = a11y::id(&sl_author);
                tree.add(
                    sl_id,
                    a11y::button(&self.labels.scroll_left, &sl_author, sl, false),
                );
                kids.push(sl_id);
                if effective_focus == Some(FocusTarget::ScrollLeft) {
                    focus = sl_id;
                }
            }

            // L3: Emit Overflow in visual left-to-right order (matching `focus_order`), right
            // before the first visible segment with `index >= layout.hidden.start`.
            let mut overflow_added = false;
            let ov_start = layout.hidden.start;
            let push_overflow = |tree: &mut Tree, kids: &mut Vec<NodeId>, focus: &mut NodeId| {
                if let Some(ov) = layout.overflow_rect {
                    let ov_author = format!("{author}Overflow");
                    let ov_id = a11y::id(&ov_author);
                    tree.add(
                        ov_id,
                        a11y::menu_button(
                            &self.labels.overflow,
                            &ov_author,
                            ov,
                            self.is_overflow_open(),
                            false,
                        ),
                    );
                    kids.push(ov_id);
                    if effective_focus == Some(FocusTarget::Overflow) {
                        *focus = ov_id;
                    }
                }
            };

            for seg_l in layout.visible_segments() {
                if !overflow_added && layout.overflow_rect.is_some() && seg_l.index >= ov_start {
                    push_overflow(tree, &mut kids, &mut focus);
                    overflow_added = true;
                }
                let Some(seg) = self.segments.get(seg_l.index) else {
                    continue;
                };
                let i = seg_l.index;
                let s_author = format!("{author}Segment{i}");
                let sid = a11y::id(&s_author);
                tree.add(
                    sid,
                    a11y::button(seg.spoken_name(), &s_author, seg_l.rect, false),
                );
                kids.push(sid);
                if effective_focus == Some(FocusTarget::Segment(i)) {
                    focus = sid;
                }

                if let Some(ch) = seg_l.chevron_rect {
                    let c_author = format!("{author}Chevron{i}");
                    let cid = a11y::id(&c_author);
                    let ch_name = format!("{}: {}", seg.spoken_name(), self.labels.chevron);
                    tree.add(
                        cid,
                        a11y::menu_button(
                            &ch_name,
                            &c_author,
                            ch,
                            self.open_chevron_index() == Some(i),
                            false,
                        ),
                    );
                    kids.push(cid);
                }
            }
            if !overflow_added && layout.overflow_rect.is_some() {
                push_overflow(tree, &mut kids, &mut focus);
            }

            if let Some(sr) = layout.scroll_right_rect {
                let sr_author = format!("{author}ScrollRight");
                let sr_id = a11y::id(&sr_author);
                tree.add(
                    sr_id,
                    a11y::button(&self.labels.scroll_right, &sr_author, sr, false),
                );
                kids.push(sr_id);
                if effective_focus == Some(FocusTarget::ScrollRight) {
                    focus = sr_id;
                }
            }
        }

        if let Some(star) = layout.star_rect {
            let st_author = format!("{author}Star");
            let st_id = a11y::id(&st_author);
            let name = if self.starred {
                &self.labels.starred
            } else {
                &self.labels.star
            };
            let mut n = a11y::button(name, &st_author, star, false);
            n.set_toggled(if self.starred {
                Toggled::True
            } else {
                Toggled::False
            });
            tree.add(st_id, n);
            kids.push(st_id);
            if effective_focus == Some(FocusTarget::Star) {
                focus = st_id;
            }
        }

        if focus == bar_id
            && let Some(&first_kid) = kids.first()
        {
            focus = first_kid;
        }

        tree.add(bar_id, a11y::group(label, author, layout.used_rect, kids));

        // M7: An open FieldInput edit menu cascade takes precedence over the completion popup.
        let edit_menu_author = format!("{author}EditMenu");
        let popup = if self.editing && self.field_input.menu_open() {
            let nodes = if let Some(c) = self.field_input.menu() {
                Some(a11y::cascade(
                    tree,
                    c,
                    &self.labels.field,
                    &edit_menu_author,
                ))
            } else {
                self.field_input
                    .edit_menu()
                    .map(|c| a11y::cascade(tree, c, &self.labels.field, &edit_menu_author))
            };
            if let Some(n) = nodes {
                focus = n.active.unwrap_or(n.popup);
            }
            nodes
        } else {
            let menu_author = format!("{author}Menu");
            match &self.popup {
                // M4: Omit chevron/overflow popups whose anchor disappeared from `layout`.
                Some(OpenPopup::Chevron {
                    segment_index,
                    menu,
                    ..
                }) if !self.editing && layout.chevron_rect(*segment_index).is_some() => {
                    let name = self
                        .segments
                        .get(*segment_index)
                        .map(|s| format!("{}: {}", s.spoken_name(), self.labels.chevron))
                        .unwrap_or_else(|| self.labels.chevron.clone());
                    let nodes = a11y::menu(tree, menu, &name, &menu_author);
                    if let Some(active) = nodes.active {
                        focus = active;
                    }
                    Some(nodes)
                }
                Some(OpenPopup::Overflow { hidden, menu })
                    if !self.editing
                        && layout.overflow_rect.is_some()
                        && layout.hidden_segments() == *hidden =>
                {
                    let nodes = a11y::menu(tree, menu, &self.labels.overflow, &menu_author);
                    if let Some(active) = nodes.active {
                        focus = active;
                    }
                    Some(nodes)
                }
                Some(OpenPopup::Completions { menu }) if self.editing => {
                    let nodes = a11y::menu(tree, menu, &self.labels.field, &menu_author);
                    if let Some(fid) = field_id {
                        a11y::set_controls(tree, fid, nodes.popup);
                        a11y::set_active_descendant(tree, fid, nodes.active);
                    }
                    Some(nodes)
                }
                _ => None,
            }
        };

        PathBarNodes {
            bar: bar_id,
            focus,
            popup,
        }
    }

    /// Maps an AccessKit `NodeId` from an incoming [`a11y::Request`] back to the [`A11yTarget`]
    /// inside this path bar, for a tree built with the same `author`.
    pub fn a11y_target(&self, layout: &Layout, author: &str, node: NodeId) -> Option<A11yTarget> {
        if layout.up_rect.is_some() && node == a11y::id(&format!("{author}Up")) {
            return Some(A11yTarget::Up);
        }
        if layout.star_rect.is_some() && node == a11y::id(&format!("{author}Star")) {
            return Some(A11yTarget::Star);
        }
        if self.editing {
            if node == a11y::id(&format!("{author}Field")) {
                return Some(A11yTarget::Field);
            }
            if self.field_input.menu_open() {
                let edit_menu_author = format!("{author}EditMenu");
                if let Some(c) = self.field_input.menu()
                    && let Some((level, row)) = a11y::cascade_row(&edit_menu_author, c, node)
                {
                    return Some(A11yTarget::EditMenuRow { level, row });
                }
                if let Some(c) = self.field_input.edit_menu()
                    && let Some((level, row)) = a11y::cascade_row(&edit_menu_author, c, node)
                {
                    return Some(A11yTarget::EditMenuRow { level, row });
                }
                return None;
            }
        } else {
            if layout.scroll_left_rect.is_some() && node == a11y::id(&format!("{author}ScrollLeft"))
            {
                return Some(A11yTarget::ScrollLeft);
            }
            if layout.scroll_right_rect.is_some()
                && node == a11y::id(&format!("{author}ScrollRight"))
            {
                return Some(A11yTarget::ScrollRight);
            }
            if layout.overflow_rect.is_some() && node == a11y::id(&format!("{author}Overflow")) {
                return Some(A11yTarget::Overflow);
            }
            for seg_l in layout.visible_segments() {
                let i = seg_l.index;
                if node == a11y::id(&format!("{author}Segment{i}")) {
                    return Some(A11yTarget::Segment(i));
                }
                if seg_l.chevron_rect.is_some() && node == a11y::id(&format!("{author}Chevron{i}"))
                {
                    return Some(A11yTarget::Chevron(i));
                }
            }
        }
        if let Some(len) = self.active_menu_item_count(layout) {
            let menu_author = format!("{author}Menu");
            if let Some(row) = a11y::key_of(&menu_author, len, node) {
                return Some(A11yTarget::MenuRow(row));
            }
        }
        None
    }

    /// Activates an [`A11yTarget`] resolved by [`Self::a11y_target`] (e.g. from an incoming
    /// `a11y::Request::Click`) with full validation against `layout`, popup state, bounds, and
    /// enabled state, returning the normal [`Outcome`] (M4).
    ///
    /// Supports every target, including breadcrumb buttons, scroll indicators, chevron/overflow
    /// triggers, open `MenuRow` items (chevron, overflow, completion, extra row), and open
    /// [`FieldInput`](crate::textfield::FieldInput) `EditMenuRow` items.
    pub fn activate_a11y(&mut self, layout: &Layout, target: A11yTarget) -> Outcome<K, M> {
        self.reconcile(layout);
        match target {
            A11yTarget::Up => {
                if self.show_up && self.up_enabled && layout.up_rect.is_some() {
                    if self.editing {
                        self.end_edit();
                    }
                    self.focused_item = Some(FocusTarget::Up);
                    Outcome::Event(Event::UpPressed)
                } else {
                    Outcome::Unused
                }
            }
            A11yTarget::ScrollLeft => {
                if !self.editing && layout.scroll_left_rect.is_some() {
                    self.focused_item = Some(FocusTarget::ScrollLeft);
                    self.pan_scroll(layout, false)
                } else {
                    Outcome::Unused
                }
            }
            A11yTarget::ScrollRight => {
                if !self.editing && layout.scroll_right_rect.is_some() {
                    self.focused_item = Some(FocusTarget::ScrollRight);
                    self.pan_scroll(layout, true)
                } else {
                    Outcome::Unused
                }
            }
            A11yTarget::Overflow => {
                if !self.editing && layout.overflow_rect.is_some() {
                    self.focused_item = Some(FocusTarget::Overflow);
                    self.open_overflow(layout)
                } else {
                    Outcome::Unused
                }
            }
            A11yTarget::Segment(i) => {
                if !self.editing
                    && layout.segment_rect(i).is_some()
                    && let Some(key) = self.segments.get(i).map(|s| s.key.clone())
                {
                    self.close_popup();
                    self.focused_item = Some(FocusTarget::Segment(i));
                    Outcome::Event(Event::SegmentActivated(key))
                } else {
                    Outcome::Unused
                }
            }
            A11yTarget::Chevron(i) => {
                if !self.editing && layout.chevron_rect(i).is_some() {
                    self.focused_item = Some(FocusTarget::Segment(i));
                    self.open_chevron(layout, i)
                } else {
                    Outcome::Unused
                }
            }
            A11yTarget::Star => {
                if self.show_star && layout.star_rect.is_some() {
                    self.focused_item = Some(FocusTarget::Star);
                    self.starred = !self.starred;
                    Outcome::Event(Event::StarToggled)
                } else {
                    Outcome::Unused
                }
            }
            A11yTarget::Field => self.begin_edit(),
            A11yTarget::MenuRow(row) => {
                if self.editing && self.field_input.menu_open() {
                    return Outcome::Unused;
                }
                let valid = match &self.popup {
                    Some(OpenPopup::Chevron {
                        segment_index,
                        menu,
                        ..
                    }) => {
                        !self.editing
                            && layout.chevron_rect(*segment_index).is_some()
                            && menu.items.get(row).is_some_and(|it| it.enabled)
                    }
                    Some(OpenPopup::Overflow { hidden, menu }) => {
                        !self.editing
                            && layout.overflow_rect.is_some()
                            && layout.hidden_segments() == *hidden
                            && menu.items.get(row).is_some_and(|it| it.enabled)
                    }
                    Some(OpenPopup::Completions { menu }) => {
                        self.editing && menu.items.get(row).is_some_and(|it| it.enabled)
                    }
                    None => false,
                };
                if valid {
                    self.activate_popup_row(row)
                } else {
                    Outcome::Unused
                }
            }
            A11yTarget::EditMenuRow { level, row } => {
                if !self.editing || !self.field_input.menu_open() {
                    return Outcome::Unused;
                }
                if let Some(action) = self
                    .field_input
                    .menu()
                    .and_then(|c| c.menu(level))
                    .and_then(|m| m.items.get(row))
                    .filter(|it| it.enabled)
                    .map(|it| it.id)
                {
                    let before = self.field.text().to_string();
                    self.field_input.close_menu();
                    let _ = self.field.apply_context_action(action);
                    if self.field.text() != before {
                        return self.on_text_edited();
                    }
                    self.reopen_completions_if_fresh();
                    return Outcome::Redraw;
                }
                if let Some(action) = self
                    .field_input
                    .edit_menu()
                    .and_then(|c| c.menu(level))
                    .and_then(|m| m.items.get(row))
                    .filter(|it| it.enabled)
                    .map(|it| it.id)
                {
                    let before = self.field.text().to_string();
                    self.field_input.close_menu();
                    let _ = self.field.apply_edit_action(action);
                    if self.field.text() != before {
                        return self.on_text_edited();
                    }
                    self.reopen_completions_if_fresh();
                    return Outcome::Redraw;
                }
                Outcome::Unused
            }
        }
    }

    fn active_menu_item_count(&self, layout: &Layout) -> Option<usize> {
        match &self.popup {
            Some(OpenPopup::Chevron {
                segment_index,
                menu,
                ..
            }) if !self.editing && layout.chevron_rect(*segment_index).is_some() => {
                Some(menu.items.len())
            }
            Some(OpenPopup::Overflow { hidden, menu })
                if !self.editing
                    && layout.overflow_rect.is_some()
                    && layout.hidden_segments() == *hidden =>
            {
                Some(menu.items.len())
            }
            Some(OpenPopup::Completions { menu })
                if self.editing && !self.field_input.menu_open() =>
            {
                Some(menu.items.len())
            }
            _ => None,
        }
    }
}

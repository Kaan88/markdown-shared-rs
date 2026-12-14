//! Accessibility nodes for [`PathBar`] (feature `a11y`), following the toolkit's conventions
//! (`crate::a11y`):
//!
//! - Container: a `Group` with author id `author` and label `label`.
//! - Optional Up button: `Button`, `"{author}Up"`, disabled when `!bar.up_enabled()`.
//! - In breadcrumb mode:
//!   - Optional `"…"` overflow button: menu button (`HasPopup::Menu`), `"{author}Overflow"`.
//!   - Each visible segment `i`: `Button` named by [`Segment::spoken_name`], `"{author}Segment{i}"`.
//!   - Each visible chevron `i`: menu button (`HasPopup::Menu`) named `"{segment}: {chevron}"`,
//!     `"{author}Chevron{i}"`.
//! - In edit mode:
//!   - Text field: `EditableComboBox` (`a11y::editable_combo_box`), `"{author}Field"`, carrying
//!     the current text and connected via `set_controls` / `set_active_descendant` when the
//!     completion list is open.
//!   - Message line (when set): polite live text (`a11y::live_text`), `"{author}Message"`.
//! - Optional Star toggle: `Button` with `Toggled` state, `"{author}Star"`.
//! - Open popup (chevron menu, overflow menu or completion list): built through `a11y::menu`,
//!   author id `"{author}Menu"`.

use accesskit::{NodeId, Toggled};

use crate::a11y::{self, PopupNodes, Tree};

use super::{FocusTarget, Layout, OpenPopup, PathBar};

/// The AccessKit nodes added for a [`PathBar`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PathBarNodes {
    /// The bar's container group node (place among the window's children).
    pub bar: NodeId,
    /// The node that should receive accessible focus when the path bar has keyboard focus
    /// (the text field in edit mode, the active menu row when a chevron/overflow menu is open,
    /// or the currently focused breadcrumb button).
    pub focus: NodeId,
    /// The open popup's nodes (chevron menu, overflow menu or completion list), if any.
    pub popup: Option<PopupNodes>,
}

/// Which control of a [`PathBar`] an incoming [`a11y::Request`] targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum A11yTarget {
    /// The optional Up button.
    Up,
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
    /// Row `usize` of the currently open popup menu (chevron, overflow or completion list).
    MenuRow(usize),
}

impl<K: Clone + PartialEq, M: Clone> PathBar<K, M> {
    /// Adds the path bar's nodes (and any open popup's nodes) to `tree`.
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

        if let Some(up) = layout.up_rect {
            let up_author = format!("{author}Up");
            let up_id = a11y::id(&up_author);
            tree.add(
                up_id,
                a11y::button(&self.labels.up, &up_author, up, !self.up_enabled),
            );
            kids.push(up_id);
            if !self.editing && self.focused_item == Some(FocusTarget::Up) {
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
                self.is_completion_open(),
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
                if self.focused_item == Some(FocusTarget::Overflow) {
                    focus = ov_id;
                }
            }

            for seg_l in layout.visible_segments() {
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
                if self.focused_item == Some(FocusTarget::Segment(i)) {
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
            if !self.editing && self.focused_item == Some(FocusTarget::Star) {
                focus = st_id;
            }
        }

        if focus == bar_id
            && let Some(&first_kid) = kids.first()
        {
            focus = first_kid;
        }

        tree.add(bar_id, a11y::group(label, author, layout.area, kids));

        let menu_author = format!("{author}Menu");
        let popup = match &self.popup {
            Some(OpenPopup::Chevron {
                segment_index,
                menu,
                ..
            }) => {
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
            Some(OpenPopup::Overflow { menu }) => {
                let nodes = a11y::menu(tree, menu, &self.labels.overflow, &menu_author);
                if let Some(active) = nodes.active {
                    focus = active;
                }
                Some(nodes)
            }
            Some(OpenPopup::Completions { menu }) => {
                let nodes = a11y::menu(tree, menu, &self.labels.field, &menu_author);
                if let Some(fid) = field_id {
                    a11y::set_controls(tree, fid, nodes.popup);
                    a11y::set_active_descendant(tree, fid, nodes.active);
                }
                Some(nodes)
            }
            None => None,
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
        if self.editing && node == a11y::id(&format!("{author}Field")) {
            return Some(A11yTarget::Field);
        }
        if !self.editing {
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
        if let Some(len) = self.popup_item_count() {
            let menu_author = format!("{author}Menu");
            if let Some(row) = a11y::key_of(&menu_author, len, node) {
                return Some(A11yTarget::MenuRow(row));
            }
        }
        None
    }

    fn popup_item_count(&self) -> Option<usize> {
        match &self.popup {
            Some(OpenPopup::Chevron { menu, .. }) => Some(menu.items.len()),
            Some(OpenPopup::Overflow { menu }) => Some(menu.items.len()),
            Some(OpenPopup::Completions { menu }) => Some(menu.items.len()),
            None => None,
        }
    }
}

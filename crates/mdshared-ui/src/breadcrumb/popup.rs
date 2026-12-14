//! Popup menus owned by [`PathBar`]: asynchronous chevron menus (with [`RequestId`] generation
//! tracking), collapsed `"…"` overflow menu, and inline edit completion dropdown + extra row.

use std::ops::Range;

use crate::menu::{self, Around, Item, Menu};
use crate::popup::PointerOutcome;

use super::layout::{Layout, sane};
use super::model::PathBar;
use super::{Completion, Event, ExtraRow, Outcome, RequestId};

#[derive(Clone)]
pub(crate) enum ChevronChoice<M> {
    Item(M),
    Placeholder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CompletionChoice {
    Suggestion(usize),
    Extra,
}

pub(crate) enum OpenPopup<K, M> {
    Chevron {
        key: K,
        segment_index: usize,
        request: RequestId,
        pending: bool,
        menu: Menu<ChevronChoice<M>>,
    },
    Overflow {
        hidden: Range<usize>,
        menu: Menu<usize>,
    },
    Completions {
        menu: Menu<CompletionChoice>,
    },
}

/// Internal uniform wrapper over the three typed [`Menu`] variants so routing stays one path.
pub(crate) enum MenuRefMut<'a, M> {
    Chevron(&'a mut Menu<ChevronChoice<M>>),
    Overflow(&'a mut Menu<usize>),
    Completions(&'a mut Menu<CompletionChoice>),
}

impl<M: Clone> MenuRefMut<'_, M> {
    pub(crate) fn set_look(&mut self, look: menu::Look) {
        match self {
            MenuRefMut::Chevron(m) => m.set_look(look),
            MenuRefMut::Overflow(m) => m.set_look(look),
            MenuRefMut::Completions(m) => m.set_look(look),
        }
    }

    pub(crate) fn set_high_contrast(&mut self, on: bool) {
        match self {
            MenuRefMut::Chevron(m) => m.set_high_contrast(on),
            MenuRefMut::Overflow(m) => m.set_high_contrast(on),
            MenuRefMut::Completions(m) => m.set_high_contrast(on),
        }
    }

    pub(crate) fn pointer(&mut self, x: f32, y: f32) -> bool {
        match self {
            MenuRefMut::Chevron(m) => m.pointer(x, y),
            MenuRefMut::Overflow(m) => m.pointer(x, y),
            MenuRefMut::Completions(m) => m.pointer(x, y),
        }
    }

    pub(crate) fn route_pointer(&mut self, x: f32, y: f32) -> PointerOutcome {
        match self {
            MenuRefMut::Chevron(m) => m.route_pointer(x, y),
            MenuRefMut::Overflow(m) => m.route_pointer(x, y),
            MenuRefMut::Completions(m) => m.route_pointer(x, y),
        }
    }

    /// Routes wheel `dy` in winit/host logical-px sign (positive up, negative down) by negating
    /// for [`Menu::route_wheel`] / [`Menu::scroll_by`] (positive scrolls down the list) (M1).
    pub(crate) fn route_wheel(&mut self, x: f32, y: f32, dy: f32) -> PointerOutcome {
        match self {
            MenuRefMut::Chevron(m) => m.route_wheel(x, y, -dy),
            MenuRefMut::Overflow(m) => m.route_wheel(x, y, -dy),
            MenuRefMut::Completions(m) => m.route_wheel(x, y, -dy),
        }
    }

    pub(crate) fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        fn hit_in<T: Clone>(m: &Menu<T>, x: f32, y: f32) -> Option<usize> {
            if !m.contains(x, y) {
                return None;
            }
            (0..m.items.len()).find(|&i| m.items[i].enabled && m.row_rect(i).contains(x, y))
        }
        match self {
            MenuRefMut::Chevron(m) => hit_in(m, x, y),
            MenuRefMut::Overflow(m) => hit_in(m, x, y),
            MenuRefMut::Completions(m) => hit_in(m, x, y),
        }
    }
}

impl<K: Clone + PartialEq, M: Clone> PathBar<K, M> {
    // ---- async chevron menus & completions ------------------------------------------------------

    /// Generation token of the currently pending chevron menu request, if any (M2).
    pub fn pending_menu_request(&self) -> Option<RequestId> {
        match &self.popup {
            Some(OpenPopup::Chevron {
                request,
                pending: true,
                ..
            }) => Some(*request),
            _ => None,
        }
    }

    /// Populates a pending chevron menu matching `request` with `items`, reconciling against
    /// `layout` first (M1 / M2).
    ///
    /// Returns `false` if the chevron's anchor disappeared from `layout`, the menu was closed or
    /// reopened with a newer [`RequestId`], or it was already completed (`pending == false`),
    /// preventing stale, vanished-anchor, or duplicate async responses from resurfacing later.
    /// An empty `items` list displays a disabled [`Labels::empty`] row.
    pub fn set_menu_items(
        &mut self,
        layout: &Layout,
        request: RequestId,
        items: Vec<Item<M>>,
    ) -> bool {
        self.reconcile(layout);
        let Some(OpenPopup::Chevron {
            request: open_req,
            pending,
            menu,
            ..
        }) = &mut self.popup
        else {
            return false;
        };
        if !*pending || *open_req != request {
            return false;
        }
        let around = menu.around;
        let mapped: Vec<Item<ChevronChoice<M>>> = if items.is_empty() {
            vec![Item::new(ChevronChoice::Placeholder, self.labels.empty.clone()).enabled(false)]
        } else {
            items
                .into_iter()
                .map(|it| map_item(it, ChevronChoice::Item))
                .collect()
        };
        let mut next = Menu::new(mapped, 0.0, 0.0, false).with_look(self.menu_look);
        next.set_high_contrast(self.high_contrast);
        if let Some(a) = around {
            next.set_around(a);
        }
        *menu = next;
        *pending = false;
        self.popup_pressed = None;
        true
    }

    /// Replaces a pending chevron menu matching `request` with a disabled error message row,
    /// reconciling against `layout` first (M1 / M2). Returns `false` if no matching pending
    /// request is open for `layout`.
    pub fn set_menu_failed(
        &mut self,
        layout: &Layout,
        request: RequestId,
        message: impl Into<String>,
    ) -> bool {
        self.reconcile(layout);
        let Some(OpenPopup::Chevron {
            request: open_req,
            pending,
            menu,
            ..
        }) = &mut self.popup
        else {
            return false;
        };
        if !*pending || *open_req != request {
            return false;
        }
        let around = menu.around;
        let msg = message.into();
        let label = if msg.is_empty() {
            self.labels.empty.clone()
        } else {
            msg
        };
        let mut next = Menu::new(
            vec![Item::new(ChevronChoice::Placeholder, label).enabled(false)],
            0.0,
            0.0,
            false,
        )
        .with_look(self.menu_look);
        next.set_high_contrast(self.high_contrast);
        if let Some(a) = around {
            next.set_around(a);
        }
        *menu = next;
        *pending = false;
        self.popup_pressed = None;
        true
    }

    /// Generation token of the current pending completion request while editing, or `None` when
    /// not editing or already fulfilled (M2). Read this after [`Event::EditBegan`] or
    /// [`Event::TextChanged`] and pass it back to [`Self::set_completions`].
    ///
    /// `RequestId` values are local to this [`PathBar`] instance; multi-pane applications should
    /// correlate worker replies by `(pane_id, RequestId)`.
    pub fn completion_request(&self) -> Option<RequestId> {
        if self.editing && self.completion_pending {
            self.completion_request.as_ref().map(|(id, _)| *id)
        } else {
            None
        }
    }

    /// Supplies asynchronous completion suggestions for `request` (H1 / H2 / M2).
    ///
    /// Returns `false` if the bar is not editing, `request` does not match the active pending
    /// request, the field's text changed since `request` was allocated (including direct edits
    /// via [`Self::field_mut`]), or `request` was already answered. If the field's right-click
    /// edit menu is currently open, results are stored without opening the completion popup until
    /// that menu closes (M2). Typing is never blocked.
    pub fn set_completions(&mut self, request: RequestId, items: Vec<Completion>) -> bool {
        if !self.editing || !self.completion_pending {
            return false;
        }
        let Some((req_id, query)) = &self.completion_request else {
            return false;
        };
        if *req_id != request || query != self.field.text() {
            return false;
        }
        self.completion_pending = false;
        self.completions = items;
        self.completions_for = Some((request, self.field.text().to_string()));
        self.rebuild_completion_menu();
        true
    }

    /// Replaces the completion suggestions synchronously for the current edit text. Returns
    /// `false` when not editing.
    pub fn replace_completions(&mut self, items: Vec<Completion>) -> bool {
        if !self.editing {
            return false;
        }
        let text = self.field.text().to_string();
        let req = match &self.completion_request {
            Some((id, q)) if *q == text => *id,
            _ => self.alloc_request(),
        };
        self.completion_request = Some((req, text.clone()));
        self.completion_pending = false;
        self.completions = items;
        self.completions_for = Some((req, text));
        self.rebuild_completion_menu();
        true
    }

    /// Current completion suggestions (always empty until populated for the current text).
    pub fn completions(&self) -> &[Completion] {
        &self.completions
    }

    /// Whether `self.completions` belong to the current edit text and request generation (H1 / H2).
    pub(crate) fn has_fresh_completions(&self) -> bool {
        !self.completions.is_empty()
            && self
                .completions_for
                .as_ref()
                .zip(self.completion_request.as_ref())
                .is_some_and(|((c_req, c_text), (r_req, r_text))| {
                    c_req == r_req && c_text == r_text && c_text == self.field.text()
                })
    }

    /// Sets or clears the explicit extra row shown at the bottom of the completion popup
    /// (for example `"Search for '…'"`). Cleared automatically on the next text change (H2).
    pub fn set_extra_row(&mut self, row: Option<ExtraRow>) {
        self.extra_row = row;
        if self.editing {
            self.rebuild_completion_menu();
        }
    }

    /// The configured extra row, if any.
    pub fn extra_row(&self) -> Option<&ExtraRow> {
        self.extra_row.as_ref()
    }

    // ---- popup queries --------------------------------------------------------------------------

    /// Whether any popup (chevron menu, overflow menu, completion list or edit menu) is open.
    pub fn is_popup_open(&self) -> bool {
        self.popup.is_some() || self.field_input.menu_open()
    }

    /// Whether a chevron menu is open and still waiting for [`Self::set_menu_items`].
    pub fn is_menu_pending(&self) -> bool {
        matches!(self.popup, Some(OpenPopup::Chevron { pending: true, .. }))
    }

    /// The key of the segment whose chevron menu is currently open, if any.
    pub fn open_chevron_key(&self) -> Option<&K> {
        match &self.popup {
            Some(OpenPopup::Chevron { key, .. }) => Some(key),
            _ => None,
        }
    }

    /// The index of the segment whose chevron menu is currently open, if any.
    pub fn open_chevron_index(&self) -> Option<usize> {
        match &self.popup {
            Some(OpenPopup::Chevron { segment_index, .. }) => Some(*segment_index),
            _ => None,
        }
    }

    /// Whether the `"…"` overflow menu is currently open.
    pub fn is_overflow_open(&self) -> bool {
        matches!(self.popup, Some(OpenPopup::Overflow { .. }))
    }

    /// Whether the completion dropdown is currently open.
    pub fn is_completion_open(&self) -> bool {
        matches!(self.popup, Some(OpenPopup::Completions { .. }))
    }

    /// Closes any open chevron, overflow or completion popup. Returns `true` if one was open.
    pub fn close_popup(&mut self) -> bool {
        self.completions_suspended = false;
        self.popup_pressed = None;
        self.popup.take().is_some()
    }

    // ---- internal popup builders & helpers ------------------------------------------------------

    pub(crate) fn open_chevron(&mut self, layout: &Layout, index: usize) -> Outcome<K, M> {
        let Some(seg) = self.segments.get(index) else {
            return Outcome::Unused;
        };
        let Some(anchor) = layout.chevron_rect(index) else {
            return Outcome::Unused;
        };
        let key = seg.key.clone();
        let request = self.alloc_request();
        let items =
            vec![Item::new(ChevronChoice::Placeholder, self.labels.loading.clone()).enabled(false)];
        let mut menu = Menu::new(items, anchor.x, anchor.bottom(), false)
            .around(anchor)
            .with_look(self.menu_look);
        menu.set_high_contrast(self.high_contrast);
        self.popup_pressed = None;
        self.popup = Some(OpenPopup::Chevron {
            key: key.clone(),
            segment_index: index,
            request,
            pending: true,
            menu,
        });
        Outcome::Event(Event::ChevronOpened(key, request))
    }

    pub(crate) fn open_overflow(&mut self, layout: &Layout) -> Outcome<K, M> {
        let hidden = layout.hidden_segments();
        if hidden.is_empty() {
            return Outcome::Taken;
        }
        let Some(anchor) = layout.overflow_rect else {
            return Outcome::Taken;
        };
        let items: Vec<Item<usize>> = hidden
            .clone()
            .filter_map(|i| {
                let seg = self.segments.get(i)?;
                let mut item = Item::new(i, seg.label.clone());
                if let Some(icon) = seg.icon {
                    item = item.icon(icon);
                }
                Some(item)
            })
            .collect();
        let mut menu = Menu::new(items, anchor.x, anchor.bottom(), false)
            .around(anchor)
            .with_look(self.menu_look);
        menu.set_high_contrast(self.high_contrast);
        self.popup_pressed = None;
        self.popup = Some(OpenPopup::Overflow { hidden, menu });
        Outcome::Event(Event::OverflowOpened)
    }

    pub(crate) fn rebuild_completion_menu(&mut self) {
        // M2: Never open the completion dropdown underneath an active FieldInput edit menu.
        if self.field_input.menu_open() {
            if matches!(self.popup, Some(OpenPopup::Completions { .. })) {
                self.popup = None;
                self.popup_pressed = None;
            }
            return;
        }
        let fresh = self.has_fresh_completions();
        let count = if fresh { self.completions.len() } else { 0 };
        if count == 0 && self.extra_row.is_none() {
            if matches!(self.popup, Some(OpenPopup::Completions { .. })) {
                self.popup = None;
                self.popup_pressed = None;
            }
            return;
        }
        let mut items: Vec<Item<CompletionChoice>> =
            Vec::with_capacity(count + usize::from(self.extra_row.is_some()));
        if fresh {
            for (i, c) in self.completions.iter().enumerate() {
                let mut item = Item::new(CompletionChoice::Suggestion(i), c.label.clone());
                item.hint = c.detail.clone();
                if !c.icon.is_empty() {
                    item = item.icon(c.icon);
                }
                items.push(item);
            }
        }
        if let Some(extra) = &self.extra_row {
            let mut item = Item::new(CompletionChoice::Extra, extra.label.clone());
            item.hint = extra.hint.clone();
            if !extra.icon.is_empty() {
                item = item.icon(extra.icon);
            }
            if count > 0 {
                item = item.sep();
            }
            items.push(item);
        }
        let mut menu = Menu::new(items, 0.0, 0.0, false).with_look(self.menu_look);
        menu.set_high_contrast(self.high_contrast);
        self.popup_pressed = None;
        self.popup = Some(OpenPopup::Completions { menu });
    }

    pub(crate) fn commit_completion_choice(&mut self, choice: CompletionChoice) -> Outcome<K, M> {
        self.close_popup();
        match choice {
            CompletionChoice::Suggestion(i) => {
                if self.has_fresh_completions()
                    && let Some(c) = self.completions.get(i)
                {
                    let val = c.value.clone();
                    self.field.set_text(&val);
                    self.invalidate_completions();
                    return Outcome::Event(Event::Submitted(val));
                }
                Outcome::Redraw
            }
            CompletionChoice::Extra => {
                let payload = self
                    .extra_row
                    .as_ref()
                    .filter(|e| !e.value.is_empty())
                    .map(|e| e.value.clone())
                    .unwrap_or_else(|| self.field.text().to_string());
                Outcome::Event(Event::ExtraRowActivated(payload))
            }
        }
    }

    /// Clears stale completions, query-dependent extra row, and any open completion popup,
    /// allocating a fresh [`RequestId`] for the next async lookup (H2 / M2).
    pub(crate) fn invalidate_completions(&mut self) {
        self.completions.clear();
        self.completions_for = None;
        self.completions_suspended = false;
        self.extra_row = None;
        if matches!(self.popup, Some(OpenPopup::Completions { .. })) {
            self.popup = None;
            self.popup_pressed = None;
        }
        let req = self.alloc_request();
        self.completion_request = Some((req, self.field.text().to_string()));
        self.completion_pending = true;
    }

    pub(crate) fn activate_popup_row(&mut self, row: usize) -> Outcome<K, M> {
        let popup = self.popup.take();
        self.popup_pressed = None;
        match popup {
            Some(OpenPopup::Chevron {
                key,
                segment_index,
                request,
                pending,
                menu,
            }) => {
                let item = menu.items.get(row).filter(|it| it.enabled);
                match item.map(|it| &it.id) {
                    Some(ChevronChoice::Item(id)) => {
                        Outcome::Event(Event::MenuItemChosen(key, id.clone()))
                    }
                    _ => {
                        self.popup = Some(OpenPopup::Chevron {
                            key,
                            segment_index,
                            request,
                            pending,
                            menu,
                        });
                        Outcome::Taken
                    }
                }
            }
            Some(OpenPopup::Overflow { menu, .. }) => {
                if let Some(item) = menu.items.get(row).filter(|it| it.enabled)
                    && let Some(seg) = self.segments.get(item.id)
                {
                    return Outcome::Event(Event::SegmentActivated(seg.key.clone()));
                }
                Outcome::Redraw
            }
            Some(OpenPopup::Completions { menu }) => {
                if let Some(item) = menu.items.get(row).filter(|it| it.enabled) {
                    let choice = item.id;
                    return self.commit_completion_choice(choice);
                }
                Outcome::Redraw
            }
            None => Outcome::Unused,
        }
    }

    pub(crate) fn popup_contains(&self, x: f32, y: f32) -> bool {
        match &self.popup {
            Some(OpenPopup::Chevron { menu, .. }) => menu.contains(x, y),
            Some(OpenPopup::Overflow { menu, .. }) => menu.contains(x, y),
            Some(OpenPopup::Completions { menu }) => menu.contains(x, y),
            None => false,
        }
    }

    pub(crate) fn open_menu_hover(&self) -> Option<usize> {
        match &self.popup {
            Some(OpenPopup::Chevron { menu, .. }) => menu.hover,
            Some(OpenPopup::Overflow { menu, .. }) => menu.hover,
            Some(OpenPopup::Completions { menu }) => menu.hover,
            None => None,
        }
    }

    pub(crate) fn step_open_menu(&mut self, forward: bool) -> bool {
        let before = self.open_menu_hover();
        match &mut self.popup {
            Some(OpenPopup::Chevron { menu, .. }) => menu.step(forward),
            Some(OpenPopup::Overflow { menu, .. }) => menu.step(forward),
            Some(OpenPopup::Completions { menu }) => menu.step(forward),
            None => return false,
        }
        self.open_menu_hover() != before
    }

    pub(crate) fn jump_open_menu(&mut self, first: bool) -> bool {
        let before = self.open_menu_hover();
        let target = match &self.popup {
            Some(OpenPopup::Chevron { menu, .. }) => find_enabled(&menu.items, first),
            Some(OpenPopup::Overflow { menu, .. }) => find_enabled(&menu.items, first),
            Some(OpenPopup::Completions { menu }) => find_enabled(&menu.items, first),
            None => None,
        };
        if let Some(idx) = target {
            match &mut self.popup {
                Some(OpenPopup::Chevron { menu, .. }) => {
                    menu.highlight(idx);
                }
                Some(OpenPopup::Overflow { menu, .. }) => {
                    menu.highlight(idx);
                }
                Some(OpenPopup::Completions { menu }) => {
                    menu.highlight(idx);
                }
                None => {}
            }
        }
        self.open_menu_hover() != before
    }

    /// Re-anchors a still-valid open popup to `layout` for drawing without mutating semantic
    /// model state (`self.popup`, `self.focused_item`, `self.popup_pressed`) (M6).
    /// Returns `true` if the popup is valid for `layout` and should be drawn.
    pub(crate) fn sync_popup_anchor(&mut self, layout: &Layout) -> bool {
        match &mut self.popup {
            Some(OpenPopup::Chevron {
                segment_index,
                menu,
                ..
            }) => {
                if !self.editing
                    && let Some(anchor) = layout.chevron_rect(*segment_index)
                    && sane(anchor)
                {
                    menu.set_around(Around::Below(anchor));
                    return true;
                }
                false
            }
            Some(OpenPopup::Overflow { hidden, menu }) => {
                if !self.editing
                    && layout.hidden_segments() == *hidden
                    && let Some(anchor) = layout.overflow_rect
                    && sane(anchor)
                {
                    menu.set_around(Around::Below(anchor));
                    return true;
                }
                false
            }
            Some(OpenPopup::Completions { menu }) => {
                if self.editing && !self.field_input.menu_open() && sane(layout.field_rect) {
                    menu.set_around(Around::Clear(layout.completion_anchor()));
                    menu.set_min_width(layout.field_rect.w);
                    return true;
                }
                false
            }
            None => false,
        }
    }

    pub(crate) fn open_menu_mut(&mut self) -> Option<MenuRefMut<'_, M>> {
        match &mut self.popup {
            Some(OpenPopup::Chevron { menu, .. }) => Some(MenuRefMut::Chevron(menu)),
            Some(OpenPopup::Overflow { menu, .. }) => Some(MenuRefMut::Overflow(menu)),
            Some(OpenPopup::Completions { menu }) => Some(MenuRefMut::Completions(menu)),
            None => None,
        }
    }
}

fn find_enabled<T>(items: &[Item<T>], first: bool) -> Option<usize> {
    if first {
        items.iter().position(|it| it.enabled)
    } else {
        items.iter().rposition(|it| it.enabled)
    }
}

fn map_item<A, B>(item: Item<A>, f: impl FnOnce(A) -> B) -> Item<B> {
    Item {
        id: f(item.id),
        label: item.label,
        hint: item.hint,
        icon: item.icon,
        enabled: item.enabled,
        checked: item.checked,
        checkable: item.checkable,
        separator_before: item.separator_before,
    }
}

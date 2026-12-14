//! Pointer, wheel, keyboard, menu-key, IME and shaped [`FieldInput`] event routing for
//! [`PathBar`].

use std::time::Instant;

use crate::gfx::Gfx;
use crate::keys::{KeyName, Mods};
use crate::textfield::{FieldOutcome, Preedit};

use super::layout::{Hit, Layout, ScrollAnchor, has_chevron};
use super::model::{PathBar, PressTarget};
use super::popup::{CompletionChoice, OpenPopup};
use super::{Event, FocusTarget, Outcome, Overflow};

/// Minimum pan step when clicking a scroll indicator button in [`Overflow::Scroll`] mode.
const SCROLL_CLICK_MIN: f32 = 48.0;

impl<K: Clone + PartialEq, M: Clone> PathBar<K, M> {
    /// Clears hover state when the pointer leaves the window. Returns `true` if hover changed.
    pub fn pointer_leave(&mut self) -> bool {
        let mut changed = self.hover != Hit::Outside;
        self.hover = Hit::Outside;
        if let Some(mut m) = self.open_menu_mut() {
            changed |= m.pointer(f32::NAN, f32::NAN);
        }
        changed
    }

    /// Updates hover state and open-menu pointer tracking for `(x, y)`.
    pub fn pointer_move(&mut self, layout: &Layout, x: f32, y: f32) -> Outcome<K, M> {
        if !(x.is_finite() && y.is_finite()) {
            return Outcome::Unused;
        }
        self.reconcile(layout);
        if self.editing && self.field_input.menu_open() {
            self.hover = Hit::Popup;
            return Outcome::Taken;
        }
        if let Some(mut m) = self.open_menu_mut() {
            let r = m.route_pointer(x, y);
            if r.over {
                let hover_changed = self.hover != Hit::Popup;
                self.hover = Hit::Popup;
                return if r.changed || hover_changed {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                };
            }
            if !matches!(self.popup, Some(OpenPopup::Completions { .. })) {
                let hover_changed = self.hover != Hit::Outside;
                self.hover = Hit::Outside;
                return if r.changed || hover_changed {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                };
            }
            if r.changed {
                self.hover = layout.hit(x, y);
                return Outcome::Redraw;
            }
        }
        let next = layout.hit(x, y);
        if next != self.hover {
            self.hover = next;
            Outcome::Redraw
        } else if next != Hit::Outside {
            Outcome::Taken
        } else {
            Outcome::Unused
        }
    }

    /// Handles a primary mouse button press at `(x, y)` (headless-safe; no `Gfx` needed).
    ///
    /// For full shaped text-selection, double/triple clicks and drag scrolling in edit mode,
    /// call [`Self::edit_press`] instead.
    pub fn press(&mut self, layout: &Layout, x: f32, y: f32) -> Outcome<K, M> {
        if !(x.is_finite() && y.is_finite()) {
            return Outcome::Unused;
        }
        self.reconcile(layout);
        if self.editing && self.field_input.menu_open() {
            self.field_input.close_menu();
            self.reopen_completions_if_fresh();
            return Outcome::Redraw;
        }
        if let Some(outcome) = self.press_open_popup(layout, x, y) {
            return outcome;
        }
        if self.editing {
            return match layout.hit(x, y) {
                Hit::Field => Outcome::Taken,
                Hit::Star => {
                    self.armed.press(PressTarget::Star);
                    Outcome::Redraw
                }
                Hit::Up if self.up_enabled => {
                    self.end_edit();
                    self.armed.press(PressTarget::Up);
                    Outcome::Event(Event::Cancelled)
                }
                _ => self.cancel_edit(),
            };
        }
        match layout.hit(x, y) {
            Hit::Outside | Hit::Popup => Outcome::Unused,
            Hit::Up => {
                if self.up_enabled {
                    self.armed.press(PressTarget::Up);
                    self.focused_item = Some(FocusTarget::Up);
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                }
            }
            Hit::ScrollLeft => {
                self.armed.press(PressTarget::ScrollLeft);
                Outcome::Redraw
            }
            Hit::ScrollRight => {
                self.armed.press(PressTarget::ScrollRight);
                Outcome::Redraw
            }
            Hit::Star => {
                self.armed.press(PressTarget::Star);
                self.focused_item = Some(FocusTarget::Star);
                Outcome::Redraw
            }
            Hit::Segment(i) => {
                self.armed.press(PressTarget::Segment(i));
                self.focused_item = Some(FocusTarget::Segment(i));
                Outcome::Redraw
            }
            Hit::Chevron(i) => {
                self.armed.cancel();
                self.focused_item = Some(FocusTarget::Segment(i));
                self.open_chevron(layout, i)
            }
            Hit::Overflow => {
                self.armed.cancel();
                self.focused_item = Some(FocusTarget::Overflow);
                self.open_overflow(layout)
            }
            Hit::Empty => {
                self.armed.cancel();
                self.begin_edit()
            }
            Hit::Field => Outcome::Taken,
        }
    }

    /// Handles a primary mouse button release at `(x, y)`.
    pub fn release(&mut self, layout: &Layout, x: f32, y: f32) -> Outcome<K, M> {
        self.reconcile(layout);
        if self.editing && self.field_input.menu_open() {
            return Outcome::Taken;
        }
        if !(x.is_finite() && y.is_finite()) {
            self.popup_pressed = None;
            return if self.armed.cancel() {
                Outcome::Redraw
            } else {
                Outcome::Unused
            };
        }
        if let Some(pressed_row) = self.popup_pressed.take() {
            let over_same = self
                .open_menu_mut()
                .and_then(|m| m.row_at(x, y))
                .is_some_and(|r| r == pressed_row);
            if over_same {
                return self.activate_popup_row(pressed_row);
            }
            return Outcome::Redraw;
        }
        if !self.armed.is_armed() {
            return Outcome::Unused;
        }
        let over = match layout.hit(x, y) {
            Hit::Up if self.up_enabled => Some(PressTarget::Up),
            Hit::ScrollLeft => Some(PressTarget::ScrollLeft),
            Hit::ScrollRight => Some(PressTarget::ScrollRight),
            Hit::Segment(i) => Some(PressTarget::Segment(i)),
            Hit::Star => Some(PressTarget::Star),
            _ => None,
        };
        match self.armed.release(over.as_ref()) {
            Some(PressTarget::Up) => self.activate_control(layout, FocusTarget::Up),
            Some(PressTarget::ScrollLeft) => self.activate_control(layout, FocusTarget::ScrollLeft),
            Some(PressTarget::ScrollRight) => {
                self.activate_control(layout, FocusTarget::ScrollRight)
            }
            Some(PressTarget::Segment(i)) => self.activate_control(layout, FocusTarget::Segment(i)),
            Some(PressTarget::Star) => self.activate_control(layout, FocusTarget::Star),
            None => Outcome::Redraw,
        }
    }

    /// Handles a secondary (right) mouse button press at `(x, y)` (headless-safe).
    ///
    /// Closes an open popup or field edit menu first (M6); on the optional Star button emits
    /// [`Event::StarMenuRequested`]. For opening the text field's Cut/Copy/Paste context menu in
    /// edit mode, call [`Self::edit_secondary_press`].
    pub fn secondary_press(&mut self, layout: &Layout, x: f32, y: f32) -> Outcome<K, M> {
        if !(x.is_finite() && y.is_finite()) {
            return Outcome::Unused;
        }
        self.reconcile(layout);
        if self.editing && self.field_input.menu_open() {
            self.field_input.close_menu();
            self.reopen_completions_if_fresh();
            return Outcome::Redraw;
        }
        if self.popup.is_some() && !matches!(self.popup, Some(OpenPopup::Completions { .. })) {
            self.close_popup();
            return Outcome::Redraw;
        }
        if layout.hit(x, y) == Hit::Star {
            self.armed.cancel();
            self.focused_item = Some(FocusTarget::Star);
            return Outcome::Event(Event::StarMenuRequested);
        }
        Outcome::Unused
    }

    /// Handles a mouse wheel turn `(dx, dy)` in **logical px** (matching `host::Event::Wheel` /
    /// winit sign: positive `dy` scrolls up, negative `dy` scrolls down; positive `dx` moves
    /// content right / toward scroll 0, negative `dx` moves content left / toward end) (M1).
    ///
    /// Routes to an open field edit menu first (M6), then any open chevron/overflow/completion
    /// popup, then horizontally scrolls the breadcrumb strip in [`Overflow::Scroll`] mode.
    pub fn wheel(&mut self, layout: &Layout, x: f32, y: f32, dx: f32, dy: f32) -> Outcome<K, M> {
        if !(x.is_finite() && y.is_finite() && dx.is_finite() && dy.is_finite()) {
            return Outcome::Unused;
        }
        self.reconcile(layout);
        // M6: Open FieldInput context menu gets first refusal on wheel.
        if self.editing && self.field_input.menu_open() {
            let o = self.field_input.wheel((x, y), dy);
            return self.map_field_outcome(o);
        }
        // Open chevron / overflow / completion popup (sign normalized inside MenuRefMut::route_wheel).
        if let Some(mut m) = self.open_menu_mut() {
            let r = m.route_wheel(x, y, dy);
            if r.over {
                return if r.changed {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                };
            }
        }
        // Horizontal breadcrumb scroll in logical px directly (no 48x re-multiplication, M1).
        if !self.editing
            && self.overflow == Overflow::Scroll
            && layout.max_scroll > 0.0
            && layout.strip_rect.contains(x, y)
        {
            let delta = if dx.abs() > dy.abs() { -dx } else { -dy };
            let next = (layout.scroll + delta).clamp(0.0, layout.max_scroll);
            if (next - layout.scroll).abs() > 0.01 {
                self.scroll_anchor = ScrollAnchor::Offset(next);
                return Outcome::Redraw;
            }
            return Outcome::Taken;
        }
        Outcome::Unused
    }

    /// Handles a key press while the path bar (or its edit field / open popup) has the keyboard.
    pub fn key(
        &mut self,
        layout: &Layout,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clipboard: bool,
    ) -> Outcome<K, M> {
        self.reconcile(layout);
        if self.editing {
            return self.key_editing_headless(key, mods, typed, clipboard);
        }
        if self.popup.is_some() {
            return self.key_breadcrumb_popup(layout, key, mods);
        }
        self.key_breadcrumbs(layout, key, mods)
    }

    /// Handles the keyboard's Menu / Apps key (`host::Event::MenuKey`) without a `Gfx` (M7):
    /// when focused on Star in breadcrumb mode (and not repeating or modified), emits
    /// [`Event::StarMenuRequested`]. In edit mode call [`Self::edit_menu_key`] to open the field's
    /// context menu at the caret.
    pub fn menu_key(&mut self, layout: &Layout, mods: Mods, repeat: bool) -> Outcome<K, M> {
        self.reconcile(layout);
        if self.editing && self.field_input.menu_open() {
            return Outcome::Taken;
        }
        if repeat || mods.ctrl || mods.alt || mods.control {
            return Outcome::Unused;
        }
        if !self.editing && self.focused_item == Some(FocusTarget::Star) {
            return Outcome::Event(Event::StarMenuRequested);
        }
        Outcome::Unused
    }

    /// Handles the keyboard's Menu / Apps key (`host::Event::MenuKey`) with shaped field context
    /// (M7): in edit mode opens the field's Cut/Copy/Paste context menu at the caret (closing any
    /// completion popup first); in breadcrumb mode delegates to [`Self::menu_key`].
    pub fn edit_menu_key(
        &mut self,
        layout: &Layout,
        gfx: &mut Gfx,
        scale: f32,
        mods: Mods,
        repeat: bool,
    ) -> Outcome<K, M> {
        self.reconcile(layout);
        if !self.editing {
            return self.menu_key(layout, mods, repeat);
        }
        if self.field_input.menu_open() {
            return Outcome::Taken;
        }
        if repeat || mods.ctrl || mods.alt || mods.control {
            return Outcome::Unused;
        }
        self.close_popup();
        let area = self.field_area(layout, scale);
        let shift = Mods {
            shift: true,
            ..Default::default()
        };
        let o = self
            .field_input
            .key(&mut self.field, gfx, area, &KeyName::F(10), shift, None);
        self.map_field_outcome(o)
    }

    /// Applies an input-method preedit update while in edit mode.
    pub fn preedit(&mut self, preedit: Option<Preedit>) -> Outcome<K, M> {
        if !self.editing {
            return Outcome::Unused;
        }
        let o = self.field_input.preedit(&mut self.field, preedit);
        self.map_field_outcome(o)
    }

    /// Commits text from an input method while in edit mode.
    pub fn commit_text(&mut self, text: &str) -> Outcome<K, M> {
        if !self.editing {
            return Outcome::Unused;
        }
        let o = self.field_input.text(&mut self.field, text);
        self.map_field_outcome(o)
    }

    // ---- shaped FieldInput routes for real apps -------------------------------------------------

    /// Handles a key press with shaped field context (`&mut Gfx`, `scale`), giving an open
    /// [`FieldInput`] context menu first refusal, handling IME preedits (H3), routing Shift+F10
    /// and editing keys through [`FieldInput`] (M6) while honouring `clipboard`, and delegating
    /// breadcrumb keys to [`Self::key`].
    #[allow(clippy::too_many_arguments)]
    pub fn edit_key(
        &mut self,
        layout: &Layout,
        gfx: &mut Gfx,
        scale: f32,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clipboard: bool,
    ) -> Outcome<K, M> {
        self.reconcile(layout);
        if !self.editing {
            return self.key(layout, key, mods, typed, clipboard);
        }
        let area = self.field_area(layout, scale);
        // 1. Open FieldInput edit menu gets absolute first refusal.
        if self.field_input.menu_open() {
            let o = self
                .field_input
                .key(&mut self.field, gfx, area, key, mods, typed);
            let out = self.map_field_outcome(o);
            if !self.field_input.menu_open()
                && !matches!(out, Outcome::Event(Event::TextChanged(_)))
            {
                self.reopen_completions_if_fresh();
            }
            return out;
        }
        // 2. Shift+F10 opens the field edit menu at the caret (closing any completion popup).
        let shift_f10 =
            *key == KeyName::F(10) && mods.shift && !mods.ctrl && !mods.control && !mods.alt;
        if shift_f10 {
            self.close_popup();
            let o = self
                .field_input
                .key(&mut self.field, gfx, area, key, mods, typed);
            return self.map_field_outcome(o);
        }
        // 3. PathBar's own edit-mode keys (IME preedit guard H3, Escape, Tab, Up/Down, Enter).
        if let Some(outcome) = self.own_edit_key(key, mods) {
            return outcome;
        }
        // 4. Editing keys routed through FieldInput (terminates active drags, M6) while
        //    preserving the caller's `clipboard` policy.
        if clipboard {
            let o = self
                .field_input
                .key(&mut self.field, gfx, area, key, mods, typed);
            self.map_field_outcome(o)
        } else {
            if self.field_input.is_dragging() {
                self.field_input.cancel();
            }
            match self.field.handle_key(key, mods, typed, false) {
                Some(true) => self.on_text_edited(),
                Some(false) => Outcome::Redraw,
                None => Outcome::Unused,
            }
        }
    }

    /// Primary press with shaped text hit-testing (`&mut Gfx`, `scale`, `now`) for edit mode.
    /// In breadcrumb mode or on popups/Star/outside, behaves identically to [`Self::press`].
    pub fn edit_press(
        &mut self,
        layout: &Layout,
        gfx: &mut Gfx,
        scale: f32,
        at: (f32, f32),
        mods: Mods,
        now: Instant,
    ) -> Outcome<K, M> {
        if !(at.0.is_finite() && at.1.is_finite()) {
            return Outcome::Unused;
        }
        self.reconcile(layout);
        if self.editing && self.field_input.menu_open() {
            let area = self.field_area(layout, scale);
            let o = self
                .field_input
                .press(&mut self.field, gfx, area, at, mods, now);
            let out = self.map_field_outcome(o);
            if !self.field_input.menu_open()
                && !matches!(out, Outcome::Event(Event::TextChanged(_)))
            {
                self.reopen_completions_if_fresh();
            }
            return out;
        }
        if !self.editing {
            return self.press(layout, at.0, at.1);
        }
        if let Some(outcome) = self.press_open_popup(layout, at.0, at.1) {
            return outcome;
        }
        match layout.hit(at.0, at.1) {
            Hit::Field => {
                let area = self.field_area(layout, scale);
                let o = self
                    .field_input
                    .press(&mut self.field, gfx, area, at, mods, now);
                self.map_field_outcome(o)
            }
            Hit::Star => {
                self.armed.press(PressTarget::Star);
                Outcome::Redraw
            }
            Hit::Up if self.up_enabled => {
                self.end_edit();
                self.armed.press(PressTarget::Up);
                Outcome::Event(Event::Cancelled)
            }
            _ => self.cancel_edit(),
        }
    }

    /// Pointer move with shaped drag selection and edge scrolling for edit mode.
    pub fn edit_move(
        &mut self,
        layout: &Layout,
        gfx: &mut Gfx,
        scale: f32,
        at: (f32, f32),
        now: Instant,
    ) -> Outcome<K, M> {
        self.reconcile(layout);
        if self.editing && (self.field_input.menu_open() || self.field_input.is_dragging()) {
            let area = self.field_area(layout, scale);
            let o = self
                .field_input
                .pointer_move(&mut self.field, gfx, area, at, now);
            return self.map_field_outcome(o);
        }
        self.pointer_move(layout, at.0, at.1)
    }

    /// Primary release paired with [`Self::edit_press`], giving an open [`FieldInput`] context
    /// menu first refusal (M6).
    pub fn edit_release(
        &mut self,
        layout: &Layout,
        gfx: &mut Gfx,
        scale: f32,
        at: (f32, f32),
        now: Instant,
    ) -> Outcome<K, M> {
        self.reconcile(layout);
        if self.editing && (self.field_input.menu_open() || self.field_input.is_dragging()) {
            let area = self.field_area(layout, scale);
            let o = self
                .field_input
                .release(&mut self.field, gfx, area, at, now);
            return self.map_field_outcome(o);
        }
        self.release(layout, at.0, at.1)
    }

    /// Secondary (right) press with the text field's Cut/Copy/Paste edit menu in edit mode.
    /// When the edit menu is already open, a right press anywhere outside closes it (M6).
    pub fn edit_secondary_press(
        &mut self,
        layout: &Layout,
        gfx: &mut Gfx,
        scale: f32,
        at: (f32, f32),
        now: Instant,
    ) -> Outcome<K, M> {
        if !(at.0.is_finite() && at.1.is_finite()) {
            return Outcome::Unused;
        }
        self.reconcile(layout);
        if self.editing && (self.field_input.menu_open() || layout.hit(at.0, at.1) == Hit::Field) {
            let was_open = self.field_input.menu_open();
            if layout.hit(at.0, at.1) == Hit::Field {
                self.close_popup();
            }
            let area = self.field_area(layout, scale);
            let o = self
                .field_input
                .secondary_press(&mut self.field, gfx, area, at, now);
            let out = self.map_field_outcome(o);
            if was_open && !self.field_input.menu_open() {
                self.reopen_completions_if_fresh();
            }
            return out;
        }
        self.secondary_press(layout, at.0, at.1)
    }

    /// Next timer deadline needed by the inline edit field (edge scrolling during a drag, or
    /// submenu delay in the edit menu). `None` when idle.
    pub fn deadline(&self) -> Option<Instant> {
        self.editing.then(|| self.field_input.deadline()).flatten()
    }

    /// Advances the inline edit field's timer at `now`.
    pub fn tick(
        &mut self,
        layout: &Layout,
        gfx: &mut Gfx,
        scale: f32,
        now: Instant,
    ) -> Outcome<K, M> {
        if !self.editing {
            return Outcome::Unused;
        }
        let area = self.field_area(layout, scale);
        let o = self.field_input.tick(&mut self.field, gfx, area, now);
        self.map_field_outcome(o)
    }

    // ---- internal input helpers -----------------------------------------------------------------

    fn map_field_outcome(&mut self, o: FieldOutcome) -> Outcome<K, M> {
        match o {
            FieldOutcome::Edited => self.on_text_edited(),
            FieldOutcome::Redraw | FieldOutcome::Focus => Outcome::Redraw,
            FieldOutcome::Taken => Outcome::Taken,
            FieldOutcome::Unused => Outcome::Unused,
        }
    }

    pub(crate) fn on_text_edited(&mut self) -> Outcome<K, M> {
        self.message = None;
        self.invalidate_completions();
        Outcome::Event(Event::TextChanged(self.field.text().to_string()))
    }

    pub(crate) fn reopen_completions_if_fresh(&mut self) {
        if self.editing
            && !self.field_input.menu_open()
            && (self.has_fresh_completions() || self.extra_row.is_some())
        {
            self.rebuild_completion_menu();
        }
    }

    /// Single checked semantic-activation helper shared by pointer release, keyboard activation,
    /// and `a11y` activation so popup precedence and validation are identical everywhere (M2 / L1).
    pub(crate) fn activate_control(
        &mut self,
        layout: &Layout,
        target: FocusTarget,
    ) -> Outcome<K, M> {
        // 1. An open FieldInput edit menu takes precedence over every bar control: dismiss it
        //    without triggering Up/Star/segments.
        if self.editing && self.field_input.menu_open() {
            self.field_input.close_menu();
            self.reopen_completions_if_fresh();
            return Outcome::Redraw;
        }
        // 2. An open chevron or overflow popup takes precedence over unrelated bar controls
        //    (Up, Star, segments, scroll buttons): dismiss it just like an outside pointer press.
        if matches!(
            self.popup,
            Some(OpenPopup::Chevron { .. } | OpenPopup::Overflow { .. })
        ) {
            if target == FocusTarget::Overflow {
                if self.is_overflow_open() {
                    self.close_popup();
                    return Outcome::Redraw;
                }
                self.close_popup();
                self.focused_item = Some(FocusTarget::Overflow);
                return self.open_overflow(layout);
            }
            self.close_popup();
            return Outcome::Redraw;
        }
        match target {
            FocusTarget::Up => {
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
            FocusTarget::ScrollLeft => {
                if !self.editing && layout.scroll_left_rect.is_some() {
                    self.focused_item = Some(FocusTarget::ScrollLeft);
                    self.pan_scroll(layout, false)
                } else {
                    Outcome::Unused
                }
            }
            FocusTarget::ScrollRight => {
                if !self.editing && layout.scroll_right_rect.is_some() {
                    self.focused_item = Some(FocusTarget::ScrollRight);
                    self.pan_scroll(layout, true)
                } else {
                    Outcome::Unused
                }
            }
            FocusTarget::Overflow => {
                if !self.editing && layout.overflow_rect.is_some() {
                    self.focused_item = Some(FocusTarget::Overflow);
                    self.open_overflow(layout)
                } else {
                    Outcome::Unused
                }
            }
            FocusTarget::Segment(i) => {
                if !self.editing
                    && layout.segment_rect(i).is_some()
                    && let Some(key) = self.segments.get(i).map(|s| s.key.clone())
                {
                    self.focused_item = Some(FocusTarget::Segment(i));
                    Outcome::Event(Event::SegmentActivated(key))
                } else {
                    Outcome::Unused
                }
            }
            FocusTarget::Star => {
                if self.show_star && layout.star_rect.is_some() {
                    self.focused_item = Some(FocusTarget::Star);
                    self.starred = !self.starred;
                    Outcome::Event(Event::StarToggled)
                } else {
                    Outcome::Unused
                }
            }
        }
    }

    pub(crate) fn pan_scroll(&mut self, layout: &Layout, right: bool) -> Outcome<K, M> {
        let step = (layout.scroll_view_rect.w * 0.6).max(SCROLL_CLICK_MIN);
        let target = if right {
            layout.scroll + step
        } else {
            layout.scroll - step
        };
        let next = target.clamp(0.0, layout.max_scroll);
        self.scroll_anchor = ScrollAnchor::Offset(next);
        Outcome::Redraw
    }

    /// Keys handled by [`PathBar`] itself while editing (IME preedit guard H3, Escape, Tab,
    /// Up/Down, Enter). Returns `None` when the key belongs to text editing.
    fn own_edit_key(&mut self, key: &KeyName, mods: Mods) -> Option<Outcome<K, M>> {
        let plain = !mods.ctrl && !mods.alt && !mods.control && !mods.shift;
        if !plain {
            return None;
        }
        // H3: While an IME preedit is active, follow `rename.rs`: Enter is consumed, first Escape
        // clears the preedit without leaving edit mode, and completion keys do not interfere.
        if self.field.preedit().is_some() {
            return match key {
                KeyName::Enter | KeyName::Tab | KeyName::Up | KeyName::Down => Some(Outcome::Taken),
                KeyName::Escape => {
                    self.field.set_preedit(None);
                    Some(Outcome::Redraw)
                }
                _ => None,
            };
        }

        match key {
            KeyName::Escape => Some(self.cancel_edit()),
            KeyName::Tab if self.has_fresh_completions() => {
                let idx = match &self.popup {
                    Some(OpenPopup::Completions { menu }) => menu
                        .hover
                        .and_then(|r| menu.items.get(r))
                        .and_then(|it| match it.id {
                            CompletionChoice::Suggestion(i) => Some(i),
                            CompletionChoice::Extra => None,
                        })
                        .unwrap_or(0),
                    _ => 0,
                };
                if let Some(c) = self.completions.get(idx) {
                    let val = c.value.clone();
                    self.field.set_text(&val);
                    return Some(self.on_text_edited());
                }
                Some(Outcome::Taken)
            }
            KeyName::Down => {
                if let Some(OpenPopup::Completions { menu }) = &mut self.popup {
                    let n = menu.items.len();
                    if n > 0 {
                        let next = match menu.hover {
                            None => 0,
                            Some(k) => (k + 1).min(n - 1),
                        };
                        return Some(if menu.hover != Some(next) && menu.highlight(next) {
                            Outcome::Redraw
                        } else {
                            Outcome::Taken
                        });
                    }
                }
                Some(Outcome::Taken)
            }
            KeyName::Up => {
                if let Some(OpenPopup::Completions { menu }) = &mut self.popup {
                    let n = menu.items.len();
                    if n > 0 {
                        let next = match menu.hover {
                            None => n - 1,
                            Some(k) => k.saturating_sub(1),
                        };
                        return Some(if menu.hover != Some(next) && menu.highlight(next) {
                            Outcome::Redraw
                        } else {
                            Outcome::Taken
                        });
                    }
                }
                Some(Outcome::Taken)
            }
            KeyName::Enter => {
                if let Some(OpenPopup::Completions { menu }) = &self.popup
                    && let Some(row) = menu.hover
                    && let Some(choice) = menu.items.get(row).map(|it| it.id)
                {
                    return Some(self.commit_completion_choice(choice));
                }
                self.close_popup();
                Some(Outcome::Event(Event::Submitted(
                    self.field.text().to_string(),
                )))
            }
            _ => None,
        }
    }

    fn key_editing_headless(
        &mut self,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clipboard: bool,
    ) -> Outcome<K, M> {
        if self.field_input.menu_open() {
            if *key == KeyName::Escape {
                self.field_input.close_menu();
                self.reopen_completions_if_fresh();
                return Outcome::Redraw;
            }
            return Outcome::Taken;
        }
        if let Some(outcome) = self.own_edit_key(key, mods) {
            return outcome;
        }
        if self.field_input.is_dragging() {
            self.field_input.cancel();
        }
        match self.field.handle_key(key, mods, typed, clipboard) {
            Some(true) => self.on_text_edited(),
            Some(false) => Outcome::Redraw,
            None => Outcome::Unused,
        }
    }

    fn key_breadcrumb_popup(
        &mut self,
        layout: &Layout,
        key: &KeyName,
        mods: Mods,
    ) -> Outcome<K, M> {
        let plain = !mods.ctrl && !mods.alt && !mods.control && !mods.shift;
        match key {
            KeyName::Escape if plain => {
                self.close_popup();
                Outcome::Redraw
            }
            KeyName::Down if plain => {
                if self.step_open_menu(true) {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                }
            }
            KeyName::Up if plain => {
                if self.step_open_menu(false) {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                }
            }
            KeyName::Home if plain => {
                if self.jump_open_menu(true) {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                }
            }
            KeyName::End if plain => {
                if self.jump_open_menu(false) {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                }
            }
            KeyName::Enter | KeyName::Space if plain => match self.open_menu_hover() {
                Some(r) => self.activate_popup_row(r),
                None => Outcome::Taken,
            },
            KeyName::Left | KeyName::Right if plain => {
                self.close_popup();
                self.move_focus_horizontal(layout, *key == KeyName::Right)
            }
            _ => Outcome::Taken,
        }
    }

    fn key_breadcrumbs(&mut self, layout: &Layout, key: &KeyName, mods: Mods) -> Outcome<K, M> {
        let plain = !mods.ctrl && !mods.alt && !mods.control && !mods.shift;
        let alt_down = mods.alt && !mods.ctrl && !mods.control && *key == KeyName::Down;

        let shift_f10 =
            *key == KeyName::F(10) && mods.shift && !mods.ctrl && !mods.control && !mods.alt;
        if shift_f10 && self.focused_item == Some(FocusTarget::Star) {
            return Outcome::Event(Event::StarMenuRequested);
        }

        match key {
            KeyName::Left | KeyName::Right if plain => {
                self.move_focus_horizontal(layout, *key == KeyName::Right)
            }
            KeyName::Home if plain => {
                let order = self.focus_order(layout);
                if let Some(&first) = order.first() {
                    self.set_focus_and_reveal(first, layout)
                } else {
                    Outcome::Taken
                }
            }
            KeyName::End if plain => {
                let order = self.focus_order(layout);
                if let Some(&last) = order.last() {
                    self.set_focus_and_reveal(last, layout)
                } else {
                    Outcome::Taken
                }
            }
            KeyName::Enter | KeyName::Space if plain => match self.focused_item {
                Some(target) => self.activate_control(layout, target),
                None => Outcome::Unused,
            },
            KeyName::Down if plain || alt_down => match self.focused_item {
                Some(FocusTarget::Segment(i))
                    if has_chevron(
                        self.separator,
                        self.trailing_chevron,
                        i,
                        self.segments.len(),
                    ) =>
                {
                    self.open_chevron(layout, i)
                }
                Some(FocusTarget::Overflow) => self.open_overflow(layout),
                _ => Outcome::Unused,
            },
            _ => Outcome::Unused,
        }
    }

    fn move_focus_horizontal(&mut self, layout: &Layout, forward: bool) -> Outcome<K, M> {
        let order = self.focus_order(layout);
        if order.is_empty() {
            return Outcome::Unused;
        }
        let next = match self
            .focused_item
            .and_then(|f| order.iter().position(|x| *x == f))
        {
            Some(pos) => {
                if forward {
                    order[(pos + 1).min(order.len() - 1)]
                } else {
                    order[pos.saturating_sub(1)]
                }
            }
            None => {
                if forward {
                    order[0]
                } else {
                    order[order.len() - 1]
                }
            }
        };
        self.set_focus_and_reveal(next, layout)
    }

    fn set_focus_and_reveal(&mut self, target: FocusTarget, layout: &Layout) -> Outcome<K, M> {
        let changed = self.focused_item != Some(target);
        self.focused_item = Some(target);
        if self.overflow == Overflow::Scroll
            && let FocusTarget::Segment(index) = target
        {
            self.scroll_anchor = ScrollAnchor::Reveal {
                base: layout.scroll,
                index,
            };
            return Outcome::Redraw;
        }
        if changed {
            Outcome::Redraw
        } else {
            Outcome::Taken
        }
    }

    fn press_open_popup(&mut self, layout: &Layout, x: f32, y: f32) -> Option<Outcome<K, M>> {
        let popup_kind = match self.popup.as_ref()? {
            OpenPopup::Chevron { segment_index, .. } => (0u8, *segment_index),
            OpenPopup::Overflow { .. } => (1u8, 0),
            OpenPopup::Completions { .. } => (2u8, 0),
        };
        if self.popup_contains(x, y) {
            let row = self.open_menu_mut().and_then(|m| m.row_at(x, y));
            self.popup_pressed = row;
            return Some(Outcome::Redraw);
        }
        match popup_kind {
            (0, open_idx) => match layout.hit(x, y) {
                Hit::Chevron(i) if i == open_idx => {
                    self.close_popup();
                    Some(Outcome::Redraw)
                }
                Hit::Chevron(i) => {
                    self.close_popup();
                    self.focused_item = Some(FocusTarget::Segment(i));
                    Some(self.open_chevron(layout, i))
                }
                Hit::Overflow => {
                    self.close_popup();
                    self.focused_item = Some(FocusTarget::Overflow);
                    Some(self.open_overflow(layout))
                }
                _ => {
                    self.close_popup();
                    Some(Outcome::Redraw)
                }
            },
            (1, _) => match layout.hit(x, y) {
                Hit::Overflow => {
                    self.close_popup();
                    Some(Outcome::Redraw)
                }
                Hit::Chevron(i) => {
                    self.close_popup();
                    self.focused_item = Some(FocusTarget::Segment(i));
                    Some(self.open_chevron(layout, i))
                }
                _ => {
                    self.close_popup();
                    Some(Outcome::Redraw)
                }
            },
            _ => None,
        }
    }
}

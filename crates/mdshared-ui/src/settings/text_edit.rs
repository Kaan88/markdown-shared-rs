//! Shared shaped pointer and edit menu routing for the two settings forms.
//! The forms supply their own hit testing and row storage. The host owns the edit popup,
//! pointer capture, clock and wake-ups.

use super::{Drag, Form, Outcome, Row, Target, Value};
use crate::cursor::Cursor;
use crate::gfx::{Face, Gfx, Rect};
use crate::keys::Mods;
use crate::menu::Item;
use crate::platform::secret_memory::{EditBuffer, update_string, wipe_string};
use crate::textarea::MenuAction;
use crate::textfield::{ContextAction, EditLabels, FieldHit, Pointer, TextField};
use std::time::Instant;

#[derive(Default)]
pub(super) struct TextPointer {
    /// Keep the click sequence on release, but never carry it to another row or scale.
    last: Option<(usize, f32, Pointer)>,
    pub(super) held: bool,
}

impl TextPointer {
    pub(super) fn start(&mut self, i: usize, scale: f32) -> &mut Pointer {
        if !matches!(self.last, Some((row, s, _)) if row == i && s == scale) {
            self.last = Some((i, scale, Pointer::system(scale)));
        }
        self.held = true;
        &mut self.last.as_mut().unwrap().2
    }

    pub(super) fn active(&self) -> Option<(usize, f32, &Pointer)> {
        let (i, scale, pointer) = self.last.as_ref()?;
        self.held.then_some((*i, *scale, pointer))
    }

    pub(super) fn pointer(&mut self) -> &mut Pointer {
        &mut self.last.as_mut().unwrap().2
    }
}

/// Use the same inset, face and size for both the hit and the drawing.
pub(super) fn hit(area: Rect, scale: f32) -> FieldHit {
    FieldHit {
        area,
        face: Face::Ui,
        size: 13.0,
        scale,
    }
}

/// The form owns the value inside a row while the row is installed. `Row` stays movable
/// so callers can continue to take strings out of it by matching its public variants.
pub(super) fn wipe_row_value(row: &mut Row, field: &TextField) {
    if let Row::Text { value, secret, .. } = row
        && (*secret || field.protects_storage())
    {
        wipe_string(value);
    }
}

pub(super) fn set_value(value: &mut String, field: &mut TextField, input: String) {
    let protected = field.protects_storage();
    let input = EditBuffer::new(input, protected);
    field.set_text(&input.text);
    if protected {
        update_string(value, field.text());
    } else {
        *value = field.text().to_owned();
    }
}

/// Synchronizes the form's copy and passes a new owned value to its caller. The two plain
/// edit routes keep their existing allocation behavior. The keyboard reuses the row's
/// buffer and a menu edit replaces it.
pub(super) fn report_edit(row: &mut Row, field: &TextField, keyboard: bool) -> Outcome {
    let Row::Text {
        id, value, secret, ..
    } = row
    else {
        return Outcome::Redraw;
    };
    let text = if *secret || field.protects_storage() {
        update_string(value, field.text());
        value.clone()
    } else if keyboard {
        let text = field.text().to_owned();
        value.clone_from(&text);
        text
    } else {
        *value = field.text().to_owned();
        value.clone()
    };
    Outcome::Changed {
        id: *id,
        value: Value::Text(text),
    }
}

pub(super) fn apply(row: &mut Row, field: &mut TextField, action: ContextAction) -> Outcome {
    let Row::Text { value, .. } = row else {
        return Outcome::None;
    };
    if !field.apply_context_action(action) {
        return Outcome::None;
    }
    match action {
        ContextAction::Copy => return Outcome::None,
        ContextAction::SelectAll => return Outcome::Redraw,
        _ if value == field.text() => return Outcome::Redraw,
        _ => {}
    }
    report_edit(row, field, false)
}

/// [`apply`] for an item of the edit menu with Undo and Redo ([`MenuAction`]). The reporting is
/// the same: `Changed` for a new text value (an undo that brought the text back to what the row
/// holds is `Redraw`), nothing when the field refused (undo off, a secret, no step).
pub(super) fn apply_edit(row: &mut Row, field: &mut TextField, action: MenuAction) -> Outcome {
    let Row::Text { value, .. } = row else {
        return Outcome::None;
    };
    if !field.apply_edit_action(action) {
        return Outcome::None;
    }
    match action {
        MenuAction::Copy => return Outcome::None,
        MenuAction::SelectAll => return Outcome::Redraw,
        _ if value == field.text() => return Outcome::Redraw,
        _ => {}
    }
    report_edit(row, field, false)
}

/// The same items under [`MenuAction`], for a menu whose rows are the closed four.
pub(super) fn as_edit_items(items: Vec<Item<ContextAction>>) -> Vec<Item<MenuAction>> {
    items
        .into_iter()
        .map(|i| Item {
            id: i.id.into(),
            label: i.label,
            hint: i.hint,
            icon: i.icon,
            enabled: i.enabled,
            checked: i.checked,
            checkable: i.checkable,
            separator_before: i.separator_before,
        })
        .collect()
}

// Generate the same inherent API for both forms without exposing their private row indices.
macro_rules! text_edit_methods {
    () => {
        /// Routes a primary press after layout. Use instead of `press` for shaped text hits,
        /// Shift+click and multiple clicks. Pass the drawing scale and the event's time; the
        /// form counts text clicks, while `clicks` is forwarded to other controls. End native
        /// input method composition before forwarding a press in a text field. With a colour
        /// row's picker open, the press is the picker's, and its hex field takes it as a text
        /// row does (padding, double and triple click, Shift).
        pub fn pointer_press(
            &mut self,
            at: (f32, f32),
            mods: Mods,
            clicks: u8,
            now: Instant,
            gfx: &mut Gfx,
            scale: f32,
        ) -> Outcome {
            self.menu_bar.clear_for_new_press();
            if let Some(o) = self.popup_text_press(at, mods, clicks, now, gfx, scale) {
                return o;
            }
            if let Some(i) = self.text_at(at) {
                let hit = hit(self.text_area(i), scale);
                if hit.cursor(at).is_some() {
                    self.focus_text(i);
                    let (state, field) = self.text_parts(i);
                    state.start(i, scale).press(field, gfx, hit, at, mods, now);
                    return Outcome::Redraw;
                }
            }
            self.press_when(at.0, at.1, mods, clicks, now)
        }

        /// Routes a move after `pointer_press`, even outside the form while the button is held.
        /// Reports a redraw for selection and hover, or a value change for other dragged controls.
        pub fn pointer_motion(
            &mut self,
            at: (f32, f32),
            mods: Mods,
            now: Instant,
            gfx: &mut Gfx,
        ) -> Outcome {
            if let Some(o) = self.popup_text_motion(at, now, gfx) {
                return o;
            }
            if let Some((i, hit)) = self.active_text_hit() {
                let (state, field) = self.text_parts(i);
                if state.pointer().pointer_move(field, gfx, hit, at, now) {
                    return Outcome::Redraw;
                }
                return Outcome::None;
            }
            self.cancel_if_inactive();
            self.other_motion(at, mods)
        }

        /// Ends the drag, using the release position even if no move was delivered there.
        /// Route this instead of `release` when using `pointer_press`.
        pub fn pointer_release(&mut self, at: (f32, f32), now: Instant, gfx: &mut Gfx) -> Outcome {
            if let Some(o) = self.popup_text_release(at, now, gfx) {
                return o;
            }
            if let Some((i, hit)) = self.active_text_hit() {
                let (state, field) = self.text_parts(i);
                let changed = state.pointer().pointer_move(field, gfx, hit, at, now);
                state.pointer().release();
                state.held = false;
                return if changed {
                    Outcome::Redraw
                } else {
                    Outcome::None
                };
            }
            self.cancel_if_inactive();
            self.release(at.0, at.1)
        }

        /// The next wake-up for scrolling under a held press, if any: a text selection dragged
        /// past its box, or the held scrollbar track of an open list, which pages again.
        /// Recheck after routing input or a tick; an idle form does not need a timer.
        pub fn text_scroll_deadline(&self) -> Option<Instant> {
            if let Some(at) = self.menu.as_ref().and_then(|(_, m)| m.bar_deadline()) {
                return Some(at);
            }
            if let Some(at) = self.popup_text_deadline() {
                return Some(at);
            }
            self.active_text_hit()?;
            self.text_pointer.active()?.2.deadline()
        }

        /// Advances edge scrolling, or pages an open list whose scrollbar track is held, at
        /// its deadline. Returns whether to redraw.
        pub fn tick_text_scroll(&mut self, now: Instant, gfx: &mut Gfx) -> bool {
            if let Some((_, menu)) = &mut self.menu
                && menu.bar_deadline().is_some()
            {
                return menu.bar_tick(now).redraw();
            }
            if let Some(redraw) = self.popup_text_tick(now, gfx) {
                return redraw;
            }
            let Some((i, hit)) = self.active_text_hit() else {
                self.cancel_if_inactive();
                return false;
            };
            let (state, field) = self.text_parts(i);
            state.pointer().tick(field, gfx, hit, now)
        }

        /// Stops the drag and breaks the click sequence. Call on lost window focus or capture,
        /// or when the drawing scale changes. Does not clear the selection.
        pub fn cancel_text_pointer(&mut self) {
            self.text_pointer = Default::default();
            self.popup_text_cancel();
        }

        /// Requests an I-beam over an editable text area or a cursor for another control.
        /// An open form popup takes input first, so underlying text never requests an I-beam;
        /// a colour picker's hex field does. `None` leaves the choice to the host (normally
        /// the arrow).
        pub fn pointer_cursor_at(&self, x: f32, y: f32) -> Option<Cursor> {
            if self.popup_open() {
                return self.popup_text_cursor(x, y);
            }
            self.text_at((x, y))
                .map(|_| Cursor::Text)
                .or_else(|| self.other_cursor(x, y))
        }

        /// Builds an edit menu for the enabled field at `at`, or the focused field for `None`.
        /// A successful call focuses that field without moving its caret or selection. While a
        /// form popup is open, returns `None`, except on an open colour picker's hex field (or
        /// for `None` while it has the keyboard): its menu, and the field takes the keyboard.
        /// The host draws the menu, routes input to it first and dismisses it if the form's
        /// focus or rows change.
        pub fn context_menu(&mut self, at: Option<(f32, f32)>) -> Option<Vec<Item<ContextAction>>> {
            self.cancel_text_pointer();
            if let Some(items) = self.popup_text_menu(at) {
                return Some(self.word_edit_menu(items));
            }
            if self.popup_open() {
                return None;
            }
            let i = match at {
                Some(at) => self.text_at(at),
                None => self.focused_text(),
            }?;
            self.focus_text(i);
            let items = self.text_parts(i).1.context_menu();
            Some(self.word_edit_menu(items))
        }

        /// Applies a menu action to the focused text field, unless a form popup is open.
        /// Reports `Changed` only for a new text value, or `Redraw` if just the selection may
        /// have changed. Copy has no visible effect. Secret fields accept Paste and refuse
        /// Cut and Copy even if called directly. With a colour picker open, it goes to the
        /// picker's hex field when that has the keyboard: a colour pasted is reported as one
        /// typed (staged, as `Redraw`, in a picker with Apply and Cancel).
        pub fn apply_context_action(&mut self, action: ContextAction) -> Outcome {
            self.cancel_text_pointer();
            if let Some(o) = self.popup_text_action(action) {
                return o;
            }
            if self.popup_open() {
                return Outcome::None;
            }
            match self.focused_text() {
                Some(i) => self.apply_text(i, action),
                None => Outcome::None,
            }
        }

        /// [`context_menu`](Self::context_menu) with Undo and Redo, typed on
        /// [`MenuAction`](crate::textarea::MenuAction) because the closed [`ContextAction`]
        /// has no Undo: the same field, focus and popup rules, `None` in the same cases.
        /// With [`set_undo`](Self::set_undo) on, the field's menu is Undo and Redo, then Cut,
        /// Copy, Paste and Select all, grouped as a text area's menu is (see
        /// [`TextField::edit_menu_labelled`]); Undo and Redo are disabled while there is
        /// nothing to undo or redo and in a secret row, which keeps no history. With undo off
        /// it is the four rows `context_menu` gives, the same words and enabling. The form
        /// does not draw or route a popup for it: the host draws the menu and passes the
        /// chosen item to [`apply_edit_action`](Self::apply_edit_action), as for
        /// `context_menu`. A colour picker's hex field has the four rows, no Undo.
        pub fn edit_menu(&mut self, at: Option<(f32, f32)>) -> Option<Vec<Item<MenuAction>>> {
            self.cancel_text_pointer();
            if let Some(items) = self.popup_text_menu(at) {
                return Some(as_edit_items(self.word_edit_menu(items)));
            }
            if self.popup_open() {
                return None;
            }
            let i = match at {
                Some(at) => self.text_at(at),
                None => self.focused_text(),
            }?;
            self.focus_text(i);
            let labels = self.edit_words();
            Some(self.text_parts(i).1.edit_menu_labelled(&labels))
        }

        /// [`apply_context_action`](Self::apply_context_action) for an item of
        /// [`edit_menu`](Self::edit_menu). Cut, Copy, Paste and Select all are
        /// `apply_context_action` exactly. Undo and Redo go to the focused text row's field
        /// and report as typing does: `Changed` with the row's new text when it changed,
        /// `Redraw` when only the selection moved, `None` when there was nothing to undo or
        /// redo, undo is off or the row is secret. Nothing happens while a form popup is open
        /// (a colour picker's hex field has no undo).
        pub fn apply_edit_action(&mut self, action: MenuAction) -> Outcome {
            if let Some(action) = action.context() {
                return self.apply_context_action(action);
            }
            self.cancel_text_pointer();
            if self.popup_open() {
                return Outcome::None;
            }
            match self.focused_text() {
                Some(i) => self.apply_edit_text(i, action),
                None => Outcome::None,
            }
        }

        fn active_text_hit(&self) -> Option<(usize, FieldHit)> {
            let (i, scale, _) = self.text_pointer.active()?;
            (!self.popup_open() && self.focused_text() == Some(i))
                .then(|| (i, hit(self.text_area(i), scale)))
        }

        fn cancel_if_inactive(&mut self) {
            if self.text_pointer.held {
                self.cancel_text_pointer();
            }
        }
    };
}

pub(super) use text_edit_methods;

impl Form {
    text_edit_methods!();

    /// Words the edit menu of every text field the form owns by `labels`, from the next
    /// [`context_menu`](Self::context_menu) on (English until then): each text row's field, an
    /// open colour picker's hex field, and the fields of rows that come later with
    /// [`set_rows`](Self::set_rows), since the words are the form's, not a field's. The items,
    /// their order and which are enabled are the same; only the words differ. A menu already
    /// built keeps the words it was built with.
    pub fn set_edit_labels(&mut self, labels: EditLabels) {
        self.edit_labels = labels;
    }

    /// The words of the form's edit menus.
    fn edit_words(&self) -> EditLabels {
        self.edit_labels.clone()
    }

    fn apply_edit_text(&mut self, i: usize, action: MenuAction) -> Outcome {
        let o = apply_edit(&mut self.rows[i], &mut self.fields[i], action);
        if matches!(o, Outcome::Changed { .. }) {
            self.combo_follow(i);
        }
        o
    }

    /// Turns undo and redo on or off in every text row of the form, off by default. On,
    /// Ctrl+Z undoes and Ctrl+Y or Ctrl+Shift+Z redoes in a focused text row through
    /// [`key`](Self::key), and the change is reported as a typed edit is
    /// ([`Outcome::Changed`] with the row's new text); [`edit_menu`](Self::edit_menu) then
    /// offers Undo and Redo. Rows that come later with [`set_rows`](Self::set_rows) get it
    /// too. A row's history belongs to its field: [`set_value`](Self::set_value), and a row
    /// the application replaces with another value, start it afresh; a secret row never has
    /// any. Off, the keys go on to the application as they always did and the history is
    /// forgotten.
    pub fn set_undo(&mut self, on: bool) {
        self.undo = on;
        for f in &mut self.fields {
            f.set_undo(on);
        }
    }

    /// [`set_undo`](Self::set_undo) as a builder.
    pub fn undo(mut self, on: bool) -> Form {
        self.set_undo(on);
        self
    }

    /// Whether the text rows have undo ([`set_undo`](Self::set_undo)).
    pub fn has_undo(&self) -> bool {
        self.undo
    }

    /// An edit menu built by a field (in English) worded by the form's labels.
    fn word_edit_menu(&self, mut items: Vec<Item<ContextAction>>) -> Vec<Item<ContextAction>> {
        for item in &mut items {
            self.edit_labels.label(item.id).clone_into(&mut item.label);
        }
        items
    }

    /// Whether a dropdown or colour picker is taking input, even before it is drawn.
    pub fn popup_open(&self) -> bool {
        self.menu.is_some() || self.colour_open_row().is_some()
    }

    fn text_at(&self, at: (f32, f32)) -> Option<usize> {
        // An open combo list lets a press on its own field through (the press closes it).
        let own = self.combo_list_row();
        let blocked = match own {
            Some(_) => {
                self.colour_open_row().is_some()
                    || self
                        .menu
                        .as_ref()
                        .is_some_and(|(_, m)| m.contains(at.0, at.1))
            }
            None => self.popup_open(),
        };
        if blocked || self.bar().is_some_and(|(r, _)| r.contains(at.0, at.1)) {
            return None;
        }
        match self.target_at(at.0, at.1) {
            Some(Target::Text(i))
                if (own.is_none() || own == Some(i))
                    && hit(self.text_area(i), 1.0).cursor(at).is_some() =>
            {
                Some(i)
            }
            _ => None,
        }
    }

    pub(super) fn focused_text(&self) -> Option<usize> {
        self.focus
            .filter(|&i| matches!(self.rows.get(i), Some(Row::Text { .. })))
            .filter(|&i| self.field_has_keyboard(i))
    }

    fn focus_text(&mut self, i: usize) {
        self.close_combo_of(i);
        self.focus = Some(i);
        self.slot_focus = None;
        self.focus_visible = false;
        self.drag = Drag::None;
        self.pressed = None;
        self.menu_pressed = None;
    }

    fn text_parts(&mut self, i: usize) -> (&mut TextPointer, &mut TextField) {
        (&mut self.text_pointer, &mut self.fields[i])
    }

    fn apply_text(&mut self, i: usize, action: ContextAction) -> Outcome {
        let o = apply(&mut self.rows[i], &mut self.fields[i], action);
        if matches!(o, Outcome::Changed { .. }) {
            self.combo_follow(i);
        }
        o
    }

    fn other_motion(&mut self, at: (f32, f32), mods: Mods) -> Outcome {
        self.pointer_with(at.0, at.1, mods)
    }

    fn other_cursor(&self, x: f32, y: f32) -> Option<Cursor> {
        self.cursor_at(x, y)
    }
}

#[cfg(test)]
#[path = "text_edit_tests.rs"]
mod tests;

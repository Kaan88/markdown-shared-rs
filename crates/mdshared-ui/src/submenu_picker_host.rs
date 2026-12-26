//! Hosted input for a folder-picker cascade. The companion owns field gestures and timers.
//! The application owns the cascade's lifetime, focus IDs and destination action.

use std::sync::Arc;
use std::time::Instant;

use super::{PickerKey, outcome, picker_key, refilter};
use crate::focus::Focus;
use crate::gfx::{Gfx, Painter, Rect};
use crate::host::{Button, Cx, Event};
use crate::keys::{KeyName, Mods, types_text};
use crate::submenu::{Cascade, Outcome};
use crate::textfield::FieldInput;
use crate::theme::Palette;

struct RowPress {
    version: Arc<()>,
    source: usize,
    rect: Rect,
    disclosure: bool,
}

impl RowPress {
    fn agrees(&self, hit: &Self) -> bool {
        Arc::ptr_eq(&self.version, &hit.version)
            && self.source == hit.source
            && self.rect == hit.rect
            && self.disclosure == hit.disclosure
    }
}

struct InputFrame<'a> {
    gfx: &'a mut Gfx,
    now: Instant,
    scale: f32,
    mods: Mods,
}

/// The field input, pending press and dwell timer for one open cascade. The app draws the
/// cascade normally, then calls [Self::after_draw] for the edit menu and IME caret.
pub struct FolderPickerInput {
    field: FieldInput,
    timer: &'static str,
    pointer: Option<(f32, f32)>,
    row_press: Option<RowPress>,
    dismiss_button: Option<Button>,
    /// A press on a scrollbar of the cascade is down. Kept here too, as the cascade may be
    /// dropped or replaced meanwhile.
    bar_press: bool,
    /// The cascade was dismissed during such a press: its release is still to be used up.
    bar_release_due: bool,
    cascade_session: Option<Arc<()>>,
    opening: Option<Arc<()>>,
    owns_ime: bool,
    dismissed: bool,
}

impl FolderPickerInput {
    /// Uses the supplied field input's menu words, undo rows and timer. Give the cascade a
    /// different timer name from the field and from other controls in the window.
    pub fn new(field_input: FieldInput, cascade_timer: &'static str) -> Self {
        Self {
            field: field_input,
            timer: cascade_timer,
            pointer: None,
            row_press: None,
            dismiss_button: None,
            bar_press: false,
            bar_release_due: false,
            cascade_session: None,
            opening: None,
            owns_ime: false,
            dismissed: false,
        }
    }

    /// Routes an event before what lies behind the cascade. Act on [Outcome::Chosen],
    /// [Outcome::Close] or [Outcome::Outside] and drop the cascade, except when a choice
    /// says [Cascade::keeps_open]. After an outside press, keep this input through the
    /// paired release and call [Self::take_dismiss_release].
    /// The next cascade can use the same companion, even before its picker level opens.
    /// A fresh Tab or Shift+Tab in the picker leaves traversal to the application. Send its
    /// repeats here as long as the cascade remains open, even if the picker level closed.
    /// Focus loss closes the cascade. Resize and scale changes invalidate row hits until placement.
    ///
    /// A left press on the scrollbar of a level is the bar's until its release: the thumb is
    /// dragged, the track pages and repeats on the cascade's timer, and no folder is chosen or
    /// lit under the pointer. When the cascade closes before that release, by a key or from the
    /// application, keep this input through it too ([Self::take_dismiss_release]).
    pub fn on_event<T: Clone, M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        cascade: &mut Cascade<T>,
        event: &Event,
    ) -> Outcome<T> {
        let before = cascade.presence_bounds();
        let edit_before = self.field.edit_menu_bounds();
        let edit_was_open = self.field.menu_open();
        let opening = self.opening.clone();
        let rows = cascade.picker_rows_version();
        let path = cascade.path().to_vec();
        let (now, mods, scale) = (cx.now(), cx.mods(), cx.scale());
        let Some(gfx) = cx.gfx() else {
            return Outcome::Ignored;
        };
        let mut frame = InputFrame {
            gfx,
            now,
            scale,
            mods,
        };
        let out = self.route(cascade, &mut frame, event);
        if matches!(out, Outcome::Outside) {
            cx.forget_click();
        }
        if let Event::PointerMove { x, y } = *event
            && !cascade.bar_held()
            && let Some(k) = cascade.folder_picker_level()
        {
            let r = cascade.menus[k].filter_rect();
            let field = cascade.menus[k]
                .filter_field_mut()
                .expect("folder picker field");
            if let Some(cursor) = self.field.cursor_at(field.input_area(r, scale), (x, y)) {
                cx.set_cursor(cursor);
            }
        }
        self.sync_host(cx, cascade, opening.as_ref(), edit_was_open);
        if matches!(
            out,
            Outcome::Changed | Outcome::Close | Outcome::Outside | Outcome::Chosen(_)
        ) {
            cx.request_redraw(before);
            cx.request_redraw(cascade.presence_bounds());
            if let Some(edit) = edit_before {
                cx.request_redraw(edit);
            }
            if let Some(edit) = self.field.edit_menu_bounds() {
                cx.request_redraw(edit);
            }
            if path != cascade.path()
                || !same_opening(rows.as_ref(), cascade.picker_rows_version().as_ref())
                || !edit_was_open && self.field.menu_open()
                || matches!(event, Event::Resize { .. } | Event::Scale(_))
            {
                // A changed card or edit menu can extend beyond the last placed bounds.
                cx.request_redraw_all();
            }
        }
        out
    }

    /// Passes the named timers to the cascade and the field independently. The cascade timer
    /// can open the picker before the next draw. An unrelated name is ignored.
    pub fn on_timer<T: Clone, M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        cascade: &mut Cascade<T>,
        name: &str,
    ) -> Outcome<T> {
        let opening = self.opening.clone();
        let edit_was_open = self.field.menu_open();
        let before = cascade.presence_bounds();
        let (now, scale) = (cx.now(), cx.scale());
        let out = if name == self.timer {
            self.adopt(cascade);
            self.dwell(cascade, now)
        } else if name == self.field.timer() {
            let Some(gfx) = cx.gfx() else {
                return Outcome::Ignored;
            };
            self.field_timer(cascade, gfx, name, now, scale)
        } else {
            return Outcome::Ignored;
        };
        self.sync_host(cx, cascade, opening.as_ref(), edit_was_open);
        if matches!(out, Outcome::Changed) {
            cx.request_redraw(before);
            cx.request_redraw(cascade.presence_bounds());
            if name == self.timer {
                cx.request_redraw_all();
            }
        }
        out
    }

    /// Declares the field as the picker scope's only Tab stop when the opener is itself a
    /// declared Tab stop. Call after event and timer routing, and during focus registration
    /// before [Focus::end_frame]. Pass no opener to keep a single outer cascade scope.
    /// Closing the nested scope returns to its opener.
    pub fn sync_focus<T: Clone, K: Copy + Eq>(
        &self,
        cascade: &Cascade<T>,
        focus: &mut Focus<K>,
        scope: K,
        field: K,
        opener: Option<K>,
    ) {
        if self.is_dismissed(cascade) || cascade.folder_picker_level().is_none() {
            crate::flyout::close_scope(focus, scope);
        } else if focus.scope() == Some(scope) {
            focus.add_in(scope, field);
        } else if !focus.scope_is_covered(scope)
            && let Some(anchor) = opener.filter(|&id| focus.is_tab_stop(id))
        {
            focus.add_in(scope, field);
            crate::flyout::open_scope_returning(focus, scope, anchor, Some(field));
        }
    }

    /// Draws the edit menu above every cascade level, or draws nothing while it is closed.
    pub fn draw_edit_menu(&mut self, p: &mut Painter, pal: &Palette, area: Rect) {
        self.field.draw_menu(p, pal, area);
    }

    /// After drawing the cascade, draws the edit menu and updates the host's IME target
    /// from the caret at the field's drawn horizontal scroll and scale.
    pub fn after_draw<T: Clone, M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        cascade: &Cascade<T>,
        p: &mut Painter,
        pal: &Palette,
        area: Rect,
    ) {
        self.draw_edit_menu(p, pal, area);
        self.update_ime(cx, cascade);
    }

    /// Consumes the release paired with an outside dismiss press, or with a press on a scrollbar
    /// of a cascade that closed meanwhile, or forgets it on capture loss. The cascade can already
    /// have been dropped when this is called.
    pub fn take_dismiss_release(&mut self, event: &Event) -> bool {
        if self.bar_release_due {
            match *event {
                Event::Release {
                    button: Button::Left,
                    ..
                } => {
                    self.bar_release_due = false;
                    return true;
                }
                Event::PressLost {
                    button: Button::Left,
                }
                | Event::Press {
                    button: Button::Left,
                    ..
                }
                | Event::Focus(false) => self.bar_release_due = false,
                _ => {}
            }
        }
        let Some(held) = self.dismiss_button else {
            return false;
        };
        match *event {
            Event::Release { button, .. } if button == held => {
                self.dismiss_button = None;
                true
            }
            Event::PressLost { button } | Event::Press { button, .. } if button == held => {
                self.dismiss_button = None;
                false
            }
            Event::Focus(false) => {
                self.dismiss_button = None;
                false
            }
            _ => false,
        }
    }

    /// Drops gestures, the edit menu and timers when the app dismisses the cascade
    /// programmatically. Drop the cascade too, to discard its field and local preedit. Give
    /// the host the enclosing editor's IME caret afterwards if focus returns to that editor.
    pub fn cancel<M: 'static>(&mut self, cx: &mut Cx<'_, M>) {
        if let Some(bounds) = self.field.edit_menu_bounds() {
            cx.request_redraw(bounds);
        }
        self.dismiss();
        self.opening = None;
        self.pointer = None;
        cx.cancel_timer(self.timer);
        cx.cancel_timer(self.field.timer());
        if std::mem::take(&mut self.owns_ime) {
            cx.cancel_ime_composition();
            cx.set_ime_focus(None);
        }
    }

    fn route<T: Clone>(
        &mut self,
        cascade: &mut Cascade<T>,
        frame: &mut InputFrame<'_>,
        event: &Event,
    ) -> Outcome<T> {
        if self.take_dismiss_release(event) {
            return Outcome::Nothing;
        }
        self.adopt(cascade);
        if self.dismissed {
            return Outcome::Ignored;
        }
        if matches!(event, Event::Key(key) if !key.repeat)
            || matches!(event, Event::MenuKey { repeat: false, .. })
        {
            cascade.picker_tab_forwarded = false;
        }
        match *event {
            Event::PointerMove { x, y }
            | Event::Press { x, y, .. }
            | Event::Release { x, y, .. } => {
                self.pointer = Some((x, y));
            }
            Event::PointerLeave => self.pointer = None,
            Event::Focus(false) => {
                cascade.picker_preedit(None);
                cascade.cancel_wait();
                self.let_go(cascade);
                self.dismiss();
                return Outcome::Close;
            }
            Event::Resize { .. } | Event::Scale(_) => {
                self.let_go(cascade);
                if let Some(k) = cascade.folder_picker_level() {
                    cascade.menus[k].invalidate_picker_position();
                }
                return Outcome::Changed;
            }
            Event::PressLost {
                button: Button::Left,
            } => {
                self.let_go(cascade);
                return Outcome::Changed;
            }
            _ => {}
        }
        // A new press says that the release of the last one never came here.
        let lost = matches!(
            event,
            Event::Press {
                button: Button::Left,
                ..
            }
        ) && (self.bar_press || cascade.bar_held());
        if lost {
            self.bar_press = false;
            cascade.bar_cancel();
        }
        // The moves and the release of a press on a scrollbar are the bar's, before the filter
        // field and an edit menu opened since.
        let bars = cascade.bar_held()
            && matches!(
                event,
                Event::PointerMove { .. }
                    | Event::PointerLeave
                    | Event::Release {
                        button: Button::Left,
                        ..
                    }
            );
        let out = match cascade.folder_picker_level() {
            Some(k) if !bars => self.picker_event(cascade, k, frame, event),
            _ => Outcome::Ignored,
        };
        let out = if matches!(out, Outcome::Ignored) {
            self.cascade_event(cascade, event, frame.now)
        } else {
            out
        };
        if matches!(out, Outcome::Outside | Outcome::Close)
            || matches!(out, Outcome::Chosen(_)) && !cascade.keeps_open()
        {
            cascade.picker_preedit(None);
            self.dismiss();
        }
        self.adopt(cascade);
        if lost && matches!(out, Outcome::Nothing) {
            return Outcome::Changed;
        }
        out
    }

    fn picker_event<T: Clone>(
        &mut self,
        cascade: &mut Cascade<T>,
        k: usize,
        frame: &mut InputFrame<'_>,
        event: &Event,
    ) -> Outcome<T> {
        let menu = &mut cascade.menus[k];
        let rect = menu.filter_rect();
        let field = menu.filter_field_mut().expect("folder picker field");
        let captured = self.field.is_dragging() || field.clear_held();
        if self.field.menu_open() {
            let out = self.field_event(cascade, k, frame, event);
            return if matches!(out, Outcome::Ignored) {
                Outcome::Nothing
            } else {
                out
            };
        }
        let pointer_event = matches!(
            event,
            Event::PointerMove { .. }
                | Event::Press { .. }
                | Event::Release { .. }
                | Event::Wheel { .. }
        );
        if pointer_event && (captured || self.pointer.is_some_and(|(x, y)| rect.contains(x, y))) {
            let restored = cascade.cancel_wait();
            let hover = !captured
                && matches!(event, Event::PointerMove { .. })
                && self
                    .pointer
                    .is_some_and(|(x, y)| cascade.pointer_with_bar(x, y, frame.now));
            let out = self.field_event(cascade, k, frame, event);
            if captured || !matches!(out, Outcome::Ignored) {
                if matches!(
                    event,
                    Event::Press { .. }
                        | Event::Release {
                            button: Button::Left,
                            ..
                        }
                ) {
                    self.row_press = None;
                }
                return if matches!(out, Outcome::Ignored | Outcome::Nothing) {
                    outcome(restored || hover)
                } else {
                    out
                };
            }
            if restored || hover {
                return Outcome::Changed;
            }
        }
        match event {
            Event::Key(key) => {
                let restored = cascade.cancel_wait();
                let out = match &key.name {
                    Some(name) => {
                        match picker_key(&mut cascade.menus[k], name, key.mods, key.repeat) {
                            PickerKey::Field => self.field_event(cascade, k, frame, event),
                            action => cascade.picker_action(k, action),
                        }
                    }
                    None => {
                        match key.text.as_deref().filter(|t| {
                            types_text(key.mods)
                                && !t.is_empty()
                                && !t.chars().any(char::is_control)
                        }) {
                            Some(t)
                                if cascade.menus[k]
                                    .filter_field_mut()
                                    .is_some_and(|f| f.field().preedit().is_none()) =>
                            {
                                cascade.picker_commit(t)
                            }
                            _ => Outcome::Nothing,
                        }
                    }
                };
                match out {
                    Outcome::Ignored if key.name == Some(KeyName::Tab) => Outcome::Ignored,
                    Outcome::Ignored | Outcome::Nothing => outcome(restored),
                    _ => out,
                }
            }
            Event::MenuKey { repeat: false, .. } => self.field_event(cascade, k, frame, event),
            Event::MenuKey { .. } => Outcome::Nothing,
            Event::Text(text) => cascade.picker_commit(text),
            Event::Preedit(preedit) => cascade.picker_preedit(preedit.clone()),
            Event::ImeDisabled => cascade.picker_preedit(None),
            _ => Outcome::Ignored,
        }
    }

    fn field_event<T: Clone>(
        &mut self,
        cascade: &mut Cascade<T>,
        k: usize,
        frame: &mut InputFrame<'_>,
        event: &Event,
    ) -> Outcome<T> {
        if self.field.menu_open()
            && matches!(
                event,
                Event::Text(_) | Event::Preedit(_) | Event::ImeEnabled | Event::ImeDisabled
            )
        {
            return Outcome::Nothing;
        }
        let menu = &mut cascade.menus[k];
        let rect = menu.filter_rect();
        let field = menu.filter_field_mut().expect("folder picker field");
        let (fired, redraw) = field.route(
            &mut self.field,
            frame.gfx,
            rect,
            frame.scale,
            true,
            frame.mods,
            frame.now,
            event,
        );
        let cleared = self.field.menu_open() && field.field_mut().set_preedit(None);
        let edited = fired.taken() && refilter(menu);
        if cleared || redraw || fired.redraw() || edited {
            Outcome::Changed
        } else if fired.taken() {
            Outcome::Nothing
        } else {
            Outcome::Ignored
        }
    }

    fn cascade_event<T: Clone>(
        &mut self,
        cascade: &mut Cascade<T>,
        event: &Event,
        now: Instant,
    ) -> Outcome<T> {
        match *event {
            Event::PointerMove { x, y } => {
                let bar = cascade.bar_pointer(x, y);
                if bar.over {
                    return outcome(bar.redraw());
                }
                let routed = cascade.route_pointer(x, y, now);
                let changed = routed.changed || bar.redraw();
                if changed || routed.over {
                    outcome(changed)
                } else {
                    Outcome::Ignored
                }
            }
            Event::PointerLeave => {
                let bar = cascade.bar_leave();
                outcome(cascade.pointer(f32::NAN, f32::NAN, now) | bar)
            }
            Event::Wheel { dy, .. } => {
                let Some((x, y)) = self.pointer else {
                    return Outcome::Ignored;
                };
                let routed = cascade.route_wheel(x, y, -dy);
                if routed.over {
                    outcome(routed.changed)
                } else {
                    Outcome::Ignored
                }
            }
            Event::Press { x, y, button, .. } => {
                self.row_press = None;
                if button == Button::Left {
                    let bar = cascade.bar_press(x, y, now);
                    self.bar_press = bar.over;
                    if bar.over {
                        return outcome(bar.redraw());
                    }
                }
                if !cascade.contains(x, y) {
                    self.dismiss_button = Some(button);
                    return Outcome::Outside;
                }
                if button != Button::Left {
                    return Outcome::Nothing;
                }
                if let Some(k) = cascade
                    .folder_picker_level()
                    .filter(|&k| cascade.level_at(x, y) == Some(k))
                {
                    let restored = cascade.cancel_wait();
                    self.row_press = row_press(cascade, k, x, y);
                    outcome(restored)
                } else {
                    cascade.click(x, y)
                }
            }
            Event::Release {
                x,
                y,
                button: Button::Left,
            } => {
                let bar = cascade.bar_release(x, y);
                self.bar_press = false;
                if bar.over {
                    self.row_press = None;
                    return outcome(bar.redraw());
                }
                let press = self.row_press.take();
                if let Some(k) = cascade.folder_picker_level()
                    && cascade.level_at(x, y) == Some(k)
                {
                    let hit = row_press(cascade, k, x, y);
                    if let (Some(press), Some(hit)) = (&press, hit)
                        && press.agrees(&hit)
                    {
                        return cascade.click(x, y);
                    }
                    return Outcome::Nothing;
                }
                if press.is_some() || cascade.contains(x, y) {
                    Outcome::Nothing
                } else {
                    Outcome::Ignored
                }
            }
            Event::Key(ref k) if cascade.folder_picker_level().is_none() => {
                k.name.as_ref().map_or(Outcome::Ignored, |key| {
                    cascade.key_typed(key, k.mods, k.text.as_deref(), k.repeat)
                })
            }
            _ => Outcome::Ignored,
        }
    }

    fn adopt<T: Clone>(&mut self, cascade: &mut Cascade<T>) {
        // The cascade can receive input before it opens the picker. Its identity therefore
        // lives on the root cascade and lasts through the picker level closing and reopening.
        let session = cascade
            .hosted_picker_session
            .get_or_insert_with(Arc::default);
        let fresh = !same_opening(self.cascade_session.as_ref(), Some(session));
        if fresh {
            // A cascade that comes during the press neither lights a row under the pointer nor
            // takes the release for a click.
            self.bar_press |= std::mem::take(&mut self.bar_release_due);
            cascade.bar_down |= self.bar_press;
            self.cascade_session = Some(session.clone());
            self.pointer = None;
            self.row_press = None;
            self.dismissed = false;
        }
        let next = cascade.picker_opening();
        if fresh || !same_opening(self.opening.as_ref(), next.as_ref()) {
            self.field.cancel();
            self.opening = next;
        }
    }

    fn is_dismissed<T>(&self, cascade: &Cascade<T>) -> bool {
        self.dismissed
            && same_opening(
                self.cascade_session.as_ref(),
                cascade.hosted_picker_session.as_ref(),
            )
    }

    fn let_go<T: Clone>(&mut self, cascade: &mut Cascade<T>) {
        self.field.cancel();
        self.row_press = None;
        self.bar_press = false;
        cascade.bar_cancel();
        if let Some(k) = cascade.folder_picker_level() {
            cascade.menus[k]
                .filter_field_mut()
                .expect("folder picker field")
                .cancel_press();
        }
    }

    fn dwell<T: Clone>(&mut self, cascade: &mut Cascade<T>, now: Instant) -> Outcome<T> {
        if self.dismissed || self.field.menu_open() {
            return Outcome::Ignored;
        }
        let changed = cascade.tick(now);
        self.adopt(cascade);
        outcome(changed)
    }

    fn field_timer<T: Clone>(
        &mut self,
        cascade: &mut Cascade<T>,
        gfx: &mut Gfx,
        name: &str,
        now: Instant,
        scale: f32,
    ) -> Outcome<T> {
        self.adopt(cascade);
        if self.dismissed {
            return Outcome::Ignored;
        }
        let Some(k) = cascade.folder_picker_level() else {
            return Outcome::Ignored;
        };
        let menu = &mut cascade.menus[k];
        let rect = menu.filter_rect();
        let field = menu.filter_field_mut().expect("folder picker field");
        let area = field.input_area(rect, scale);
        outcome(
            self.field
                .fire_named(field.field_mut(), gfx, area, name, now)
                .redraw(),
        )
    }

    fn dismiss(&mut self) {
        self.field.cancel();
        self.row_press = None;
        self.bar_release_due |= std::mem::take(&mut self.bar_press);
        self.dismissed = true;
    }

    fn sync_host<T: Clone, M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        cascade: &Cascade<T>,
        previous: Option<&Arc<()>>,
        edit_was_open: bool,
    ) {
        if let Some(at) = cascade
            .deadline()
            .filter(|_| !self.dismissed && !self.field.menu_open())
        {
            cx.timer_at(self.timer, at);
        } else {
            cx.cancel_timer(self.timer);
        }
        self.field.apply_timer(cx);
        if self.owns_ime
            && (self.dismissed
                || !same_opening(previous, self.opening.as_ref())
                || self.field.menu_open() && !edit_was_open)
        {
            cx.cancel_ime_composition();
        }
        self.update_ime(cx, cascade);
    }

    fn update_ime<T: Clone, M: 'static>(&mut self, cx: &mut Cx<'_, M>, cascade: &Cascade<T>) {
        if let Some(k) = cascade
            .folder_picker_level()
            .filter(|_| !self.is_dismissed(cascade) && !self.field.menu_open())
        {
            let menu = &cascade.menus[k];
            let caret = menu
                .picker
                .as_ref()
                .and_then(|level| level.caret)
                .filter(|r| menu.filter_rect().contains(r.cx(), r.cy()));
            cx.set_ime_focus(Some(caret.unwrap_or(Rect::new(0.0, 0.0, -1.0, -1.0))));
            self.owns_ime = true;
        } else if std::mem::take(&mut self.owns_ime) {
            cx.set_ime_focus(None);
        }
    }
}

fn same_opening(a: Option<&Arc<()>>, b: Option<&Arc<()>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

impl<T: Clone> Cascade<T> {
    fn picker_opening(&self) -> Option<Arc<()>> {
        let menu = self.menu(self.folder_picker_level()?)?;
        Some(menu.picker.as_ref()?.opening.clone())
    }

    fn picker_rows_version(&self) -> Option<Arc<()>> {
        let menu = self.menu(self.folder_picker_level()?)?;
        Some(menu.picker.as_ref()?.rows_version.clone())
    }
}

fn row_press<T: Clone>(cascade: &Cascade<T>, k: usize, x: f32, y: f32) -> Option<RowPress> {
    let row = cascade.row_at(k, x, y)?;
    let menu = &cascade.menus[k];
    let level = menu.picker.as_ref()?;
    let rect = menu.row_rect(row);
    Some(RowPress {
        version: level.rows_version.clone(),
        source: level.source(row)?,
        rect,
        disclosure: level
            .disclosure(row, rect)
            .is_some_and(|r| r.contains(x, y)),
    })
}

#[cfg(test)]
#[path = "submenu_picker_host_tests.rs"]
mod tests;

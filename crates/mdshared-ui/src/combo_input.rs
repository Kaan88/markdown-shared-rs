//! One-call host routing for [`ComboBox`]: [`ComboBox::on_event`] takes a window event and says
//! what happened, so an application writes one `match` arm instead of wiring the field's
//! [`FieldInput`], the arrow button, the list's rows, wheel and keys, and the damage by hand. It
//! is the editable counterpart of [`Dropdown::input_event`](crate::dropdown::Dropdown::input_event)
//! and of [`FramedField::on_event`](crate::controls::field::FramedField::on_event), and answers
//! with its own [`InputOutcome`]: a combo box's text half (typed, entered) means nothing to a
//! drop-down, so it is a type of its own and not new variants of the drop-down's.
//!
//! The caller still owns the field's rectangle (given to every call), the keyboard focus, the
//! [`FieldInput`] (one per field; the combo box's field is its own), and what a choice or
//! Enter means. See [`ComboBox::on_event`] for the order events are tried in.
//!
//! Deliberately not here: the screen reader's node (`a11y::editable_combo_box` and
//! `a11y::combo_list` describe it from [`ComboBox::text`], [`ComboBox::is_open`] and
//! [`ComboBox::highlighted`]), moving the application's focus (call [`ComboBox::focus_lost`] when
//! it leaves the combo box), and a twin that takes a `Gfx` instead of the window.

use super::{ComboBox, Hit, Outcome};
use crate::gfx::{Gfx, Rect};
use crate::host::{Button, Cx, Event};
use crate::keys::{KeyName, Mods};
use crate::textfield::{FieldInput, FieldOutcome};
use std::time::Instant;

/// What a window event did to a [`ComboBox`]. Match it with a `_` arm: more may be added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum InputOutcome {
    /// The event was not the combo box's: a press elsewhere with the list closed, a key it does
    /// not edit or open with, an Escape with the list closed. The caller handles it as it would
    /// without the combo box.
    Unused,
    /// Taken, and nothing it draws changed. Do not pass it on.
    Taken,
    /// Taken, and what it draws changed (the list opened, closed or moved its highlight, the
    /// caret moved, a press began): draw again.
    Redraw,
    /// A press landed on the combo box: give it the keyboard, and draw again.
    Focus,
    /// The text changed (typed, deleted, pasted, composed, undone): the list followed it. Act
    /// on the new text as after typing.
    Edited,
    /// A suggestion was chosen, by click, by Enter or by Alt+arrow: the index is into
    /// [`ComboBox::suggestions`], not the row of the filtered list. The text is now
    /// [`ComboBox::value`] of it; the list is closed and the keyboard stays.
    Chosen(usize),
    /// Enter on the typed text, with the list closed or with no row lit: the answer a caller
    /// that wants "run it" waits for (translate, search). A chosen row is [`Chosen`](Self::Chosen)
    /// instead, so Enter that picks a row does not also run it; a second Enter does.
    Entered,
}

impl InputOutcome {
    /// Whether the combo box took the event, so the caller does not pass it on.
    pub fn taken(&self) -> bool {
        !matches!(self, InputOutcome::Unused)
    }

    /// Whether the combo box needs drawing again.
    pub fn redraw(&self) -> bool {
        matches!(
            self,
            InputOutcome::Redraw
                | InputOutcome::Focus
                | InputOutcome::Edited
                | InputOutcome::Chosen(_)
                | InputOutcome::Entered
        )
    }

    /// The suggestion's index, when this is [`Chosen`](Self::Chosen).
    pub fn chosen(&self) -> Option<usize> {
        match self {
            InputOutcome::Chosen(i) => Some(*i),
            _ => None,
        }
    }
}

/// What a hosted combo box asks the host to draw again.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Damage {
    /// Nothing it draws changed.
    Nothing,
    /// These rectangles: the field's, the list's before and after, the edit menu's before and
    /// after.
    Rects([Option<Rect>; 5]),
    /// The whole window: a list or an edit menu that opened or was rebuilt and is placed only
    /// when it is drawn, or a field that changed with no rectangle to ask for.
    All,
}

impl Damage {
    fn ask<M: 'static>(self, cx: &mut Cx<'_, M>) {
        match self {
            Damage::Nothing => {}
            Damage::Rects(rects) => {
                for r in rects.into_iter().flatten() {
                    cx.request_redraw(r);
                }
            }
            Damage::All => cx.request_redraw_all(),
        }
    }
}

/// What was drawn before an event, to tell what the event changed.
#[derive(Clone, Copy)]
pub(crate) struct Before {
    edit_menu: Option<Rect>,
    list: Option<Rect>,
    builds: u32,
}

impl ComboBox {
    fn before(&self, input: &FieldInput) -> Before {
        Before {
            edit_menu: input.edit_menu_bounds(),
            list: self.menu().map(|m| m.drawn_bounds()),
            builds: self.builds(),
        }
    }

    /// Routes a host event through the combo box and says what it did, in one call, and asks
    /// the window for what to draw again. Call it for each event while the combo box is
    /// enabled, stopping when it takes the event ([`InputOutcome::taken`]). `field` is where
    /// the field is now (pass [`Rect::default`] before the first draw: typing still edits and
    /// the list does not open); `focused` is the combo box's own keyboard focus; `input` is the
    /// field's [`FieldInput`] and must be the same one every time. During a draw, where the
    /// host lends no `Gfx`, it does nothing and answers [`InputOutcome::Unused`].
    ///
    /// The order, which is the order of what is on top:
    ///
    /// 1. **The edit menu** (right click, Shift+F10) is on top: while it is open every event
    ///    goes to the input first, and the list is closed by then.
    /// 2. **The wheel** over an open list scrolls it ([`Redraw`](InputOutcome::Redraw), or
    ///    [`Taken`](InputOutcome::Taken) at the end).
    /// 3. **The pointer** over the open list moves its highlight; off the list it goes on to
    ///    the input (a text drag), with a redraw when the highlight let go.
    /// 4. **A left press**: on a row it begins a click; on the arrow it opens or closes the
    ///    list ([`Focus`](InputOutcome::Focus) when `focused` is false); outside it with the
    ///    list open it closes the list and is taken, so it does not reach what is under it;
    ///    on the text the list stays open and the input places the caret; outside with the
    ///    list closed it is [`Unused`](InputOutcome::Unused).
    /// 5. **Another button's press** with the list open closes it and is taken, except a right
    ///    press on the text, which closes it and opens the edit menu.
    /// 6. **The release** of a row click is [`Chosen`](InputOutcome::Chosen).
    /// 7. **Keys**, while `focused` or the list is open: plain Up and Down, Alt+Up and
    ///    Alt+Down, F4, Enter, and, with the list open, Escape, Tab, Page Up and Page Down are
    ///    the list's ([`ComboBox::key`]). Plain Home and End also go to an open grouped list.
    ///    Enter chooses the lit row
    ///    ([`Chosen`](InputOutcome::Chosen)) or, with none lit, enters the typed text
    ///    ([`Entered`](InputOutcome::Entered)). Escape closes the list and keeps the text;
    ///    with the list closed it is [`Unused`](InputOutcome::Unused), as is Tab, and Up or
    ///    Down with no suggestions. A held Enter, F4 or Alt+arrow does not repeat; Space is
    ///    text and is not counted. Typed text never goes through the list's key: it goes to
    ///    the input, so the input method, the blink and the click count see it.
    /// 8. **The context-menu key** and Shift+F10 with the list open close it, then go to the
    ///    input, which opens the edit menu.
    /// 9. **Everything else** (other keys, committed text, composition) goes to the input. A
    ///    change of the text is [`Edited`](InputOutcome::Edited) and the list has followed it.
    /// 10. **Losing hold**: `Focus(false)` closes the list, `PressLost` of the left button
    ///     drops a press and leaves the list open; both are
    ///     [`Unused`](InputOutcome::Unused) with the redraw asked for.
    ///
    /// **Focus.** When the application moves its own focus away (Tab, a click elsewhere that
    /// this call did not see), call [`ComboBox::focus_lost`]. An Escape that closed the list is
    /// taken, so an application that closes a dialog on Escape must route to the combo box
    /// first, or check [`ComboBox::is_open`] before it.
    ///
    /// **Drawing.** [`draw_combo`](super::draw_combo) and, last, [`draw_combo_menu`](super::draw_combo_menu);
    /// [`FieldInput::draw_menu`] for the edit menu.
    pub fn on_event<M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        input: &mut FieldInput,
        field: Rect,
        focused: bool,
        event: &Event,
    ) -> InputOutcome {
        let (scale, mods, now, managed) = (cx.scale(), cx.mods(), cx.now(), cx.ime_managed());
        let Some(gfx) = cx.gfx() else {
            return InputOutcome::Unused;
        };
        let before = self.before(input);
        let (outcome, redraw) =
            self.route(input, gfx, field, scale, managed, focused, mods, now, event);
        input.apply_timer(cx);
        self.apply_bar_timer(cx);
        self.damage(input, field, before, redraw || outcome.redraw())
            .ask(cx);
        outcome
    }

    /// Passes on [`App::timer_fired`](crate::host::App::timer_fired) to the input of the
    /// field, and to the open list's scrollbar, whose held track pages again. The timers are
    /// the input's ([`FieldInput::timer_name`]) and [`BAR_TIMER`](crate::menu::BAR_TIMER);
    /// [`InputOutcome::Unused`] for any other name, and during a draw.
    pub fn on_timer<M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        input: &mut FieldInput,
        field: Rect,
        name: &str,
    ) -> InputOutcome {
        let (scale, now) = (cx.scale(), cx.now());
        let own = self.bar_hold.owns_fired(cx.named_timers());
        let Some(gfx) = cx.gfx() else {
            return InputOutcome::Unused;
        };
        let before = self.before(input);
        if name == crate::menu::BAR_TIMER && own && self.bar_deadline().is_some() {
            let redraw = self.bar_tick(now);
            self.apply_bar_timer(cx);
            self.damage(input, field, before, redraw).ask(cx);
            return if redraw {
                InputOutcome::Redraw
            } else {
                InputOutcome::Taken
            };
        }
        let area = self.input_area(field, scale);
        let fired = input.fire_named(&mut self.field, gfx, area, name, now);
        let outcome = self.map_text(fired, field);
        if fired.taken() {
            input.apply_timer(cx);
        }
        self.apply_bar_timer(cx);
        self.damage(input, field, before, outcome.redraw()).ask(cx);
        outcome
    }

    fn apply_bar_timer<M: 'static>(&mut self, cx: &mut Cx<'_, M>) {
        self.bar_hold.apply_timer(cx, self.menu.as_ref());
    }

    #[cfg(test)]
    pub(super) fn sync_bar_timer(&mut self, timers: &mut crate::host::NamedTimers) {
        self.bar_hold.sync_timer(timers, self.menu.as_ref());
    }

    /// The route without a window; the flag is a redraw for an event that was not taken (a
    /// dropped hold, a closed list).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn route(
        &mut self,
        input: &mut FieldInput,
        gfx: &mut Gfx,
        field: Rect,
        scale: f32,
        managed: bool,
        focused: bool,
        mods: Mods,
        now: Instant,
        event: &Event,
    ) -> (InputOutcome, bool) {
        let open = self.is_open();
        match event {
            Event::Key(k) if k.repeat && k.name == Some(KeyName::Escape) && self.swallow_escape => {
                return (InputOutcome::Taken, false);
            }
            Event::Key(k) if !k.repeat => self.swallow_escape = false,
            Event::Press { button, .. } => {
                if self.swallow_release == Some(*button) {
                    self.swallow_release = None;
                }
                if *button == Button::Left {
                    self.bar_hold.clear_for_new_press();
                }
                self.swallow_escape = false;
            }
            Event::Release { button, .. } if self.swallow_release == Some(*button) => {
                self.swallow_release = None;
                return (InputOutcome::Taken, false);
            }
            Event::PressLost { button } if self.swallow_release == Some(*button) => {
                self.swallow_release = None
            }
            Event::Focus(false) => {
                self.swallow_release = None;
                self.swallow_escape = false;
            }
            _ => {}
        }
        // The same arguments reach the input from several places below.
        macro_rules! text {
            ($extra:expr) => {{
                let (o, r) =
                    self.text_route(input, gfx, field, scale, managed, focused, mods, now, event);
                (o, r || $extra)
            }};
        }
        // A press on the list's scrollbar is the bar's until its release, whatever opened since.
        let bars = self.bar_press_down()
            && matches!(
                event,
                Event::PointerMove { .. }
                    | Event::Focus(false)
                    | Event::Release {
                        button: Button::Left,
                        ..
                    }
                    | Event::PressLost {
                        button: Button::Left,
                    }
            );
        // 1. The edit menu is on top of everything; the list is closed while it is open.
        if input.menu_open() && !bars {
            return text!(false);
        }
        match event {
            // 2. The wheel over the open list.
            Event::Wheel { dy, .. } if open => {
                let r = self.menu().map(|m| m.rect()).unwrap_or_default();
                // The event's `dy` is positive upwards; the list's is positive towards the end.
                let moved = self.wheel(r.cx(), r.cy(), -*dy);
                (
                    if moved {
                        InputOutcome::Redraw
                    } else {
                        InputOutcome::Taken
                    },
                    false,
                )
            }
            // 3. The pointer over the open list (or while a scrollbar press is down) moves the
            //    highlight; off it, a text drag.
            Event::PointerMove { x, y } if open || self.bar_press_down() => {
                let out = self.route_pointer(*x, *y);
                if out.over {
                    (
                        if out.changed {
                            InputOutcome::Redraw
                        } else {
                            InputOutcome::Taken
                        },
                        false,
                    )
                } else {
                    text!(out.changed)
                }
            }
            // 4. A left press.
            Event::Press {
                x,
                y,
                button: Button::Left,
                ..
            } => {
                let hit = self.hit(field, *x, *y);
                if open && hit == Hit::Outside && self.menu().is_none_or(|m| !m.contains(*x, *y)) {
                    self.swallow_release = Some(Button::Left);
                }
                match self.press_at(field, *x, *y, now) {
                    Outcome::Unused => text!(false),
                    _ if hit == Hit::Arrow && !focused => (InputOutcome::Focus, false),
                    _ => (InputOutcome::Redraw, false),
                }
            }
            // 5. Another button with the list open.
            Event::Press { x, y, button, .. } if open => {
                if *button == Button::Right && self.hit(field, *x, *y) == Hit::Text {
                    self.close();
                    text!(true)
                } else {
                    self.close();
                    self.swallow_release = Some(*button);
                    (InputOutcome::Redraw, false)
                }
            }
            // 6. The release of a click on a row, or of the arrow.
            Event::Release {
                button: Button::Left,
                x,
                y,
            } => {
                let _ = self.take_chosen();
                match self.release(*x, *y) {
                    Outcome::Committed => (
                        self.take_chosen()
                            .map_or(InputOutcome::Redraw, InputOutcome::Chosen),
                        false,
                    ),
                    Outcome::Redraw => (InputOutcome::Redraw, false),
                    Outcome::Unused => text!(false),
                    _ => (InputOutcome::Taken, false),
                }
            }
            // 8. Shift+F10 and the context-menu key close the list, then open the edit menu.
            Event::MenuKey { .. } if open => {
                self.close();
                text!(true)
            }
            Event::Key(k)
                if open
                    && k.name == Some(KeyName::F(10))
                    && k.mods.shift
                    && !k.mods.ctrl
                    && !k.mods.alt =>
            {
                self.close();
                text!(true)
            }
            // 7. The list's keys.
            Event::Key(k)
                if (focused || open) && self.is_list_key(k.name.as_ref(), k.mods, open) =>
            {
                let name = k.name.clone().unwrap_or(KeyName::Enter);
                let one_shot = matches!(name, KeyName::Enter | KeyName::F(4) | KeyName::Escape)
                    || (k.mods.alt && matches!(name, KeyName::Up | KeyName::Down));
                if k.repeat && one_shot {
                    return (InputOutcome::Taken, false);
                }
                if name == KeyName::Escape && open {
                    self.swallow_escape = true;
                }
                let _ = self.take_chosen();
                match self.key(field, &name, k.mods, None, false) {
                    Outcome::Committed => (
                        self.take_chosen()
                            .map_or(InputOutcome::Entered, InputOutcome::Chosen),
                        false,
                    ),
                    Outcome::Unused => (InputOutcome::Unused, open && !self.is_open()),
                    Outcome::None if !open => (InputOutcome::Unused, false),
                    Outcome::None => (InputOutcome::Taken, false),
                    _ => (InputOutcome::Redraw, false),
                }
            }
            // 10. Losing hold.
            Event::Focus(false) => {
                let r = self.focus_lost();
                text!(r)
            }
            Event::PressLost {
                button: Button::Left,
            } => {
                let r = self.cancel();
                text!(r)
            }
            // The pointer left the window: the list's bar is no longer hovered.
            Event::PointerLeave if open => {
                let r = self.menu.as_mut().is_some_and(|m| m.bar_leave());
                text!(r)
            }
            // 9. Everything else is the field's.
            _ => text!(false),
        }
    }

    /// Whether a key is one the list acts on, as [`ComboBox::key`] decides it. Typed text is
    /// never one: it goes to the input.
    fn is_list_key(&self, name: Option<&KeyName>, mods: Mods, open: bool) -> bool {
        let Some(name) = name else {
            return false;
        };
        let plain = !mods.ctrl && !mods.alt && !mods.control && !mods.shift;
        let alt = mods.alt && !mods.ctrl && !mods.control;
        match name {
            KeyName::Up | KeyName::Down => plain || alt,
            KeyName::F(4) => !mods.alt && !mods.ctrl && !mods.control,
            KeyName::Enter => plain,
            KeyName::Escape => plain && open,
            KeyName::PageUp | KeyName::PageDown | KeyName::Tab => open,
            KeyName::Home | KeyName::End => plain && open && !self.groups.is_empty(),
            _ => false,
        }
    }

    /// The event to the field's input with the field's own area, and its answer in ours.
    #[allow(clippy::too_many_arguments)]
    fn text_route(
        &mut self,
        input: &mut FieldInput,
        gfx: &mut Gfx,
        field: Rect,
        scale: f32,
        managed: bool,
        focused: bool,
        mods: Mods,
        now: Instant,
        event: &Event,
    ) -> (InputOutcome, bool) {
        let area = self.input_area(field, scale);
        let (outcome, redraw) = input.route_for(
            managed,
            &mut self.field,
            gfx,
            area,
            focused,
            mods,
            now,
            event,
        );
        (self.map_text(outcome, field), redraw)
    }

    /// The input's answer in ours; an edit makes the list follow the text.
    fn map_text(&mut self, outcome: FieldOutcome, field: Rect) -> InputOutcome {
        match outcome {
            FieldOutcome::Taken => InputOutcome::Taken,
            FieldOutcome::Redraw => InputOutcome::Redraw,
            FieldOutcome::Focus => InputOutcome::Focus,
            FieldOutcome::Edited => {
                self.edited(field);
                InputOutcome::Edited
            }
            _ => InputOutcome::Unused,
        }
    }

    /// What to draw again after an event, given what was drawn before it.
    pub(crate) fn damage(
        &self,
        input: &FieldInput,
        field: Rect,
        before: Before,
        changed: bool,
    ) -> Damage {
        let after_edit = input.edit_menu_bounds();
        if input.menu_open() && after_edit.is_none() {
            // Opened and not placed yet: it is placed where the application draws it.
            return Damage::All;
        }
        let rebuilt = self.builds() != before.builds;
        if !changed && !rebuilt && before.edit_menu == after_edit {
            return Damage::Nothing;
        }
        if self.is_open() && rebuilt {
            // A list that opened or was built again is placed only when it is drawn.
            return Damage::All;
        }
        let Some(rect) = self.damage_rect(field) else {
            return if changed || rebuilt {
                Damage::All
            } else {
                Damage::Rects([None, None, None, before.edit_menu, after_edit])
            };
        };
        let after_list = self.menu().map(|m| m.drawn_bounds());
        let before_list = before.list.filter(|b| Some(*b) != after_list);
        Damage::Rects([
            Some(rect),
            before_list,
            after_list,
            before.edit_menu,
            after_edit,
        ])
    }
}

#[cfg(test)]
#[path = "combo_input_tests.rs"]
mod host;

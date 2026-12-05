//! A text area in a window of [`crate::host`]: every event in one call, measured with the
//! window's own `Gfx`, the named timer, and a redraw of only what the area draws.

use std::time::Instant;

use super::context::Popup;
use super::{Area, InputArea, Outcome, TextArea};
use crate::gfx::{Gfx, Rect};
use crate::host::{Button, Cx, Event};
use crate::keys::{KeyName, Mods};

impl TextArea {
    /// Routes one event of a [`crate::host`] window: pointer moves, presses and releases of
    /// every button, the wheel (where the pointer last was), and, when `focused` (the area has
    /// the keyboard), keys, committed text and preedits. It cancels a drag and closes the menu
    /// on [`Event::Focus`]`(false)`, [`Event::PressLost`] and [`Event::Scale`], which still come
    /// back [`Outcome::Unused`] for the application. It sets or cancels its timer
    /// ([`timer_name`](Self::timer_name)), whose firing goes to [`on_timer`](Self::on_timer).
    ///
    /// **What it redraws.** Only the area's rectangle and the edit menu where it was before the
    /// event and where it is after (local damage, as
    /// [`FramedField::on_event`](crate::controls::FramedField::on_event)); the whole window
    /// once when a menu has just opened and is not placed yet. What the application changes in
    /// answer (a counter of words, a title with a star) is its own to redraw.
    ///
    /// With [`Cx::set_ime_focus`] in use, a preedit is dropped on [`Event::ImeDisabled`], when
    /// the area is not `focused` and when the menu opens; a key that comes with text but no
    /// name (an emoji panel's) is typed. The application sets the input method's focus itself,
    /// from [`draw`](Self::draw)'s caret rectangle.
    ///
    /// Give it every event, before the application's own handling, and stop when the outcome is
    /// [`taken`](Outcome::taken). Outside an event (during a draw, where the host lends no
    /// `Gfx`) it does nothing and answers [`Outcome::Unused`].
    pub fn on_event<M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        area: Area,
        focused: bool,
        event: &Event,
    ) -> Outcome {
        self.on_event_in(cx, area.unclipped(), focused, event)
    }

    /// Routes a hosted event with the current pane. Pass all pointer motion here, including
    /// a replay of the current pointer when the pane moves under a held press. The caller
    /// keeps keyboard and IME focus and invalidates the old and new pane positions.
    pub fn on_event_in<M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        input: InputArea,
        focused: bool,
        event: &Event,
    ) -> Outcome {
        let (managed, mods, now) = (cx.ime_managed(), cx.mods(), cx.now());
        let before = self.edit_menu_bounds();
        let Some(gfx) = cx.gfx() else {
            return Outcome::Unused;
        };
        let (outcome, redraw) =
            self.route_for_input(managed, gfx, input, focused, mods, now, event);
        self.apply_timer(cx);
        self.damage(input.layout.rect, before, redraw || outcome.redraw())
            .ask(cx);
        outcome
    }

    /// Passes on [`App::timer_fired`](crate::host::App::timer_fired): when `name` is this
    /// area's timer, does what was due ([`tick`](Self::tick)), sets the timer again if more is
    /// due, redraws the area (and the menu) if something moved, and answers
    /// [`Outcome::Redraw`] or [`Outcome::Taken`]. Any other name, and a call during a draw,
    /// answers [`Outcome::Unused`].
    pub fn on_timer<M: 'static>(&mut self, cx: &mut Cx<'_, M>, area: Area, name: &str) -> Outcome {
        self.on_timer_in(cx, area.unclipped(), name)
    }

    /// Runs this area's hosted timer with the layout and pane at the time of firing. Other
    /// names and calls outside an event are unused, as in [`on_timer`](Self::on_timer).
    pub fn on_timer_in<M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        input: InputArea,
        name: &str,
    ) -> Outcome {
        if name != self.timer {
            return Outcome::Unused;
        }
        let now = cx.now();
        let before = self.edit_menu_bounds();
        let Some(gfx) = cx.gfx() else {
            return Outcome::Unused;
        };
        self.armed = false;
        let outcome = match self.tick_in(gfx, input, now) {
            Outcome::Unused => Outcome::Taken,
            moved => moved,
        };
        self.apply_timer(cx);
        self.damage(input.layout.rect, before, outcome.redraw())
            .ask(cx);
        outcome
    }

    /// [`on_event`](Self::on_event)'s routing without a window, with the caller's `Gfx`, clock
    /// and modifiers, as for a host that does not manage the input method: for tests, and for an
    /// application that keeps a `Gfx` of its own. Returns the outcome and whether the area must
    /// be drawn again although the event is still the caller's (a focus loss closed the menu).
    /// The caller sets the timer from [`deadline`](Self::deadline) and redraws when either
    /// asks for it.
    #[allow(clippy::too_many_arguments)]
    pub fn route(
        &mut self,
        gfx: &mut Gfx,
        area: Area,
        focused: bool,
        mods: Mods,
        now: Instant,
        event: &Event,
    ) -> (Outcome, bool) {
        self.route_for(false, gfx, area, focused, mods, now, event)
    }

    /// The clipped host event route without a window. Supply the current pane for each call,
    /// including positionless wheel events. The caller sets timers from the area's deadline.
    #[allow(clippy::too_many_arguments)]
    pub fn route_in(
        &mut self,
        gfx: &mut Gfx,
        input: InputArea,
        focused: bool,
        mods: Mods,
        now: Instant,
        event: &Event,
    ) -> (Outcome, bool) {
        self.route_for_input(false, gfx, input, focused, mods, now, event)
    }

    /// The managed (host input method) or plain route of one event, and whether a menu or a
    /// preedit went away on an event that is still the application's.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn route_for(
        &mut self,
        managed: bool,
        gfx: &mut Gfx,
        area: Area,
        focused: bool,
        mods: Mods,
        now: Instant,
        event: &Event,
    ) -> (Outcome, bool) {
        self.route_for_input(managed, gfx, area.unclipped(), focused, mods, now, event)
    }

    #[allow(clippy::too_many_arguments)]
    fn route_for_input(
        &mut self,
        managed: bool,
        gfx: &mut Gfx,
        input: InputArea,
        focused: bool,
        mods: Mods,
        now: Instant,
        event: &Event,
    ) -> (Outcome, bool) {
        let menu = self.menu.is_some();
        let (outcome, mut redraw) = match event {
            Event::ImeEnabled | Event::ImeDisabled if managed => (Outcome::Unused, false),
            Event::Text(_) | Event::Preedit(_) if menu => (Outcome::Taken, false),
            Event::Key(k) if k.name.is_none() && (focused || menu) => {
                if !k.repeat {
                    self.menu_choice_key = None;
                }
                let outcome = if menu {
                    Outcome::Taken
                } else {
                    k.text
                        .as_deref()
                        .filter(|t| {
                            !t.is_empty()
                                && crate::keys::types_text(k.mods)
                                && !t.chars().any(char::is_control)
                        })
                        .map_or(Outcome::Unused, |t| self.text_input(t))
                };
                (outcome, false)
            }
            _ => self.route_plain(gfx, input, focused, mods, now, event),
        };
        if managed && (!focused || self.menu.is_some() || matches!(event, Event::ImeDisabled)) {
            redraw |= self.set_preedit(None);
        }
        (outcome, redraw)
    }

    #[allow(clippy::too_many_arguments)]
    fn route_plain(
        &mut self,
        gfx: &mut Gfx,
        input: InputArea,
        focused: bool,
        mods: Mods,
        now: Instant,
        event: &Event,
    ) -> (Outcome, bool) {
        let outcome = match event {
            Event::PointerMove { x, y } => self.pointer_move_in(gfx, input, (*x, *y), now),
            Event::Press { x, y, button, .. } => match button {
                Button::Left => self.press_in(gfx, input, (*x, *y), mods, now),
                Button::Right => {
                    let configured = self.menu.as_ref().is_some_and(Popup::configured);
                    let outcome = self.secondary_press_in(gfx, input, (*x, *y));
                    return (outcome, configured && !outcome.taken());
                }
                _ => self.other_press((*x, *y)),
            },
            Event::Release {
                x,
                y,
                button: Button::Left,
            } => self.release_in(gfx, input, (*x, *y), now),
            Event::Wheel { dx, dy, .. } => match self.pointer.last_at {
                Some(at) => self.wheel_in(gfx, input, at, (*dx, *dy)),
                None => Outcome::Unused,
            },
            Event::Key(k) if focused || self.menu.is_some() => match &k.name {
                Some(name) => {
                    self.key_with_repeat_in(gfx, input, name, k.mods, k.text.as_deref(), k.repeat)
                }
                None => Outcome::Unused,
            },
            // The Menu key follows Shift+F10, including the configured menu's anchor.
            Event::MenuKey { repeat, .. } if focused || self.menu.is_some() => {
                let shift = Mods {
                    shift: true,
                    ..Mods::default()
                };
                self.key_with_repeat_in(gfx, input, &KeyName::F(10), shift, None, *repeat)
            }
            Event::Text(t) if focused => self.text_input(t),
            Event::Preedit(p) if focused => self.preedit_input(p.clone()),
            Event::Focus(false) | Event::PressLost { .. } | Event::Scale(_) => {
                return (Outcome::Unused, self.cancel());
            }
            _ => Outcome::Unused,
        };
        (outcome, false)
    }

    fn apply_timer<M: 'static>(&mut self, cx: &mut Cx<'_, M>) {
        match self.deadline() {
            Some(at) => {
                self.armed = true;
                cx.timer_at(self.timer, at);
            }
            None if self.armed => {
                self.armed = false;
                cx.cancel_timer(self.timer);
            }
            None => {}
        }
    }

    /// What to draw again after an event: the area and the menu before and after it, or the
    /// whole window for a menu not placed yet.
    pub(crate) fn damage(&self, r: Rect, before: Option<Rect>, changed: bool) -> Damage {
        let after = self.edit_menu_bounds();
        if self.menu.is_some() && after.is_none() {
            return Damage::All;
        }
        if !changed && before == after {
            return Damage::Nothing;
        }
        // An area with no rectangle to name (not laid out yet, or nonsense) still took the
        // edit: ask for the whole window, since a rectangle of no size asks for nothing.
        let sized = [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) && r.w > 0.0 && r.h > 0.0;
        if changed && !sized {
            return Damage::All;
        }
        Damage::Rects([Some(r), before, after])
    }
}

/// What a hosted area asks the host to draw again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Damage {
    Nothing,
    Rects([Option<Rect>; 3]),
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

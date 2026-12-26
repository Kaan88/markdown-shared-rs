//! One-call host routing for [`Dropdown`]: [`Dropdown::input_event`] takes a window event and
//! says what happened, so an application writes one `match` arm instead of wiring `press`,
//! `release`, `pointer`, `wheel`, `key`, `cancel` and `close` by hand. It is the drop-down's
//! counterpart of [`FramedField::input_event`](crate::controls::field::FramedField::input_event)
//! and answers with the same kind of outcome, [`InputOutcome`]. [`MenuButton`] has its own
//! ([`MenuButton::input_event`](crate::controls::menu_button::MenuButton::input_event)), which
//! answers with the same type.
//!
//! The caller still owns the field's rectangle (given to every call), the keyboard focus and what
//! a change means; this only reports them. The ring and the node for a screen reader are not
//! new: see [`Dropdown::input_event`] for which existing functions draw and describe the
//! control.
//!
//! The one timer is the repeat of a held scrollbar track in a long list
//! ([`BAR_TIMER`](crate::menu::BAR_TIMER)): [`Dropdown::on_timer`] answers it.
//!
//! Deliberately not here: the label beside the field, text input into the field (that is
//! [`combo`](crate::combo)), and the wheel turning the choice of a closed field.

use super::{Dropdown, Outcome};
use std::time::Instant;

use crate::gfx::Rect;
use crate::host::{Button, Cx, Event};

/// What a window event did to a control that opens a list: a [`Dropdown`] or a
/// [`MenuButton`](crate::controls::menu_button::MenuButton). Match it with a `_` arm: more may be
/// added.
///
/// `T` is what a choice is: the index of the chosen option for a drop-down, the chosen item's id
/// for a menu button.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum InputOutcome<T> {
    /// The event was not this control's: a press elsewhere with the list closed, a key it does
    /// not use, a move with nothing open. The caller handles it as it would without the control.
    Unused,
    /// The control took the event and nothing it draws changed. Do not pass it on.
    Taken,
    /// The control took the event and what it draws changed (the list opened or closed, a
    /// highlight moved, a press began or ended): draw again.
    Redraw,
    /// A press landed on the control: give it the keyboard, and draw again.
    Focus,
    /// An option or an item was chosen and the list closed (a menu button's list stays open for
    /// an item that keeps it open): draw again and act on it. For a drop-down the choice is
    /// different from the one before (choosing the chosen option again is only a
    /// [`Redraw`](Self::Redraw), unless the drop-down was built with
    /// [`reselect(true)`](super::Dropdown::reselect), which reports it as `Chosen` too). The keyboard stays on the control.
    Chosen(T),
}

impl<T> InputOutcome<T> {
    /// Whether the control took the event, so the caller does not pass it on.
    pub fn taken(&self) -> bool {
        !matches!(self, InputOutcome::Unused)
    }

    /// Whether the control needs drawing again.
    pub fn redraw(&self) -> bool {
        matches!(
            self,
            InputOutcome::Redraw | InputOutcome::Focus | InputOutcome::Chosen(_)
        )
    }

    /// The choice, when this is [`Chosen`](Self::Chosen).
    pub fn chosen(&self) -> Option<&T> {
        match self {
            InputOutcome::Chosen(t) => Some(t),
            _ => None,
        }
    }
}

impl<T> Dropdown<T> {
    /// Routes a host event through the drop-down and says what it did, in one call: the field's
    /// press and release, the open list's hover, rows, wheel and keys, the keys of the closed
    /// field, a press outside, and the window losing the keyboard or a held press.
    ///
    /// Call for each event while the control is enabled, stopping when it takes the event
    /// ([`InputOutcome::taken`]). `field` is where the field is now; `focused` is the control's
    /// own keyboard focus, not merely the window's. The call asks the window for a redraw when
    /// the outcome says to ([`InputOutcome::redraw`]), so the caller need not.
    ///
    /// - **Pointer.** A left press on the field is [`Focus`](InputOutcome::Focus); the release on
    ///   it opens the list ([`Redraw`](InputOutcome::Redraw)). In the open list a press and the
    ///   release on the same row chooses it: [`Chosen`](InputOutcome::Chosen) with the new
    ///   index, or `Redraw` when it is the option already chosen (`Chosen` again with
    ///   [`reselect(true)`](Dropdown::reselect), and for any row while nothing is chosen yet). A press anywhere else, the
    ///   field and a press of another button included, closes the list with no change and is
    ///   taken, so it does not reach what is under it or open the list again. A move or a wheel
    ///   turn over the open list is taken, and nothing under it should light up. A press on the
    ///   scrollbar of a long list is the bar's: the thumb is dragged, also off the list, and the
    ///   track pages. A held track pages again on the timer [`BAR_TIMER`](crate::menu::BAR_TIMER):
    ///   pass the host's timers to [`on_timer`](Self::on_timer), or it pages once a press.
    /// - **Wheel.** While the list is open the wheel scrolls it wherever the pointer is: the
    ///   event has no position, and the open list is the only thing that takes the wheel.
    /// - **Keys.** Those of [`key`](Self::key), while `focused` (or while the list is open, which
    ///   takes every key): Space, Enter, F4 and Alt+Down open; Up, Down and the rest change the
    ///   choice with the list closed (`Chosen`), without opening it; in the list they move the
    ///   highlight, Enter, Space, F4 and Alt+Up or Alt+Down choose it, Escape and Tab close with
    ///   no change. A held Enter, Space or F4 does not repeat. An event with no key name is
    ///   taken only by an open list. While the list is open, the context-menu key
    ///   ([`Event::MenuKey`]) and typed or composed text ([`Event::Text`], [`Event::Preedit`])
    ///   are taken too ([`Taken`](InputOutcome::Taken)), so an editor under the list gets none of
    ///   them; with the list closed they are [`Unused`](InputOutcome::Unused).
    /// - **Losing hold.** `Focus(false)` closes the list and drops a press; `PressLost` of the
    ///   left button drops a press and leaves the list open. Neither is taken
    ///   ([`Unused`](InputOutcome::Unused)), so other controls get them too, but the redraw is
    ///   asked for.
    ///
    /// **Focus.** The outcome says when to give the control the keyboard (`Focus`, on the press).
    /// Choosing, Escape and closing never take it away: nothing here moves the focus.
    ///
    /// **Drawing.** Draw the field with [`draw_dropdown`](super::draw_dropdown) or
    /// [`draw_dropdown_animated`](super::draw_dropdown_animated) and
    /// `Look { focused, hovered, .. }`: with `focused` they draw the keyboard ring
    /// ([`focus::draw_ring`](crate::focus::draw_ring)), and the open list is drawn last with
    /// [`draw_dropdown_menu`](super::draw_dropdown_menu) (or the `_animated` one). Give an open
    /// list's field to [`set_field`](Self::set_field) when it moved.
    ///
    /// **Accessibility** (feature `a11y`). [`a11y::combo_box`](crate::a11y::combo_box) is the
    /// node: `combo_box(label, author, field, d.selected_label(), d.is_open())`, so its value is
    /// the chosen label and its expanded state follows this call.
    pub fn input_event<M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        field: Rect,
        focused: bool,
        event: &Event,
    ) -> InputOutcome<usize> {
        let (outcome, redraw) = self.route(field, focused, cx.now(), event);
        self.apply_bar_timer(cx);
        if redraw || outcome.redraw() {
            cx.request_redraw_all();
        }
        outcome
    }

    /// Passes on [`App::timer_fired`](crate::host::App::timer_fired), for the repeat of a held
    /// scrollbar track in the open list: pages again when it is due and sets the next one.
    /// [`InputOutcome::Unused`] for a timer of another name and when no track of this list is
    /// held, so several drop-downs in a window may each be asked.
    pub fn on_timer<M: 'static>(&mut self, cx: &mut Cx<'_, M>, name: &str) -> InputOutcome<usize> {
        if name == crate::menu::BAR_TIMER && !self.bar_hold.owns_fired(cx.named_timers()) {
            return InputOutcome::Unused;
        }
        let outcome = self.route_timer(name, cx.now());
        if outcome.taken() {
            self.apply_bar_timer(cx);
        }
        if outcome.redraw() {
            cx.request_redraw_all();
        }
        outcome
    }

    /// [`on_timer`](Self::on_timer) without a window.
    pub(crate) fn route_timer(&mut self, name: &str, now: Instant) -> InputOutcome<usize> {
        if name != crate::menu::BAR_TIMER || self.bar_deadline().is_none() {
            InputOutcome::Unused
        } else if self.bar_tick(now) {
            InputOutcome::Redraw
        } else {
            InputOutcome::Taken
        }
    }

    pub(super) fn apply_bar_timer<M: 'static>(&mut self, cx: &mut Cx<'_, M>) {
        self.bar_hold.apply_timer(cx, self.menu.as_ref());
    }

    #[cfg(test)]
    pub(super) fn sync_bar_timer(&mut self, timers: &mut crate::host::NamedTimers) {
        self.bar_hold.sync_timer(timers, self.menu.as_ref());
    }

    /// The route without a window, at the event's time `now`. The flag is a redraw for an event that was not taken (a
    /// dropped press or a closed list).
    pub(crate) fn route(
        &mut self,
        field: Rect,
        focused: bool,
        now: Instant,
        event: &Event,
    ) -> (InputOutcome<usize>, bool) {
        let open = self.is_open();
        match event {
            Event::PointerMove { x, y } if open || self.bar_press_down() => {
                let o = self.route_pointer(*x, *y);
                (
                    if o.changed {
                        InputOutcome::Redraw
                    } else if o.over {
                        InputOutcome::Taken
                    } else {
                        InputOutcome::Unused
                    },
                    false,
                )
            }
            Event::Press {
                x,
                y,
                button: Button::Left,
                ..
            } => match self.press_at(field, *x, *y, now) {
                Outcome::Unused => (InputOutcome::Unused, false),
                Outcome::Redraw if !open => (InputOutcome::Focus, false),
                _ => (InputOutcome::Redraw, false),
            },
            Event::Press { .. } if open => {
                self.close();
                (InputOutcome::Redraw, false)
            }
            Event::Press { .. } => (InputOutcome::Unused, self.drop_press()),
            Event::Release {
                x,
                y,
                button: Button::Left,
            } => {
                let before = self.menu().map(|m| m.hover);
                let moved = |d: &Dropdown<T>| d.menu().map(|m| m.hover) != before;
                let out = match self.release(field, *x, *y) {
                    Outcome::Unused => InputOutcome::Unused,
                    // The highlight followed the pointer to another row: a frame is due.
                    Outcome::None if moved(self) => InputOutcome::Redraw,
                    Outcome::None => InputOutcome::Taken,
                    Outcome::Changed(i) => InputOutcome::Chosen(i),
                    _ => InputOutcome::Redraw,
                };
                (out, false)
            }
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
            Event::Key(k) if focused || open => {
                let Some(name) = &k.name else {
                    return (
                        if open {
                            InputOutcome::Taken
                        } else {
                            InputOutcome::Unused
                        },
                        false,
                    );
                };
                // Whether the key opens or chooses is decided before its repeat is dropped: a
                // key the closed field does not act on (Ctrl+Enter) stays unused when held.
                if k.repeat && self.suppresses_activation_repeat(name, k.mods) {
                    return (InputOutcome::Taken, false);
                }
                (key_outcome(self.key(field, name, k.mods)), false)
            }
            // The open list takes the context-menu key and typed or composed text, so an editor
            // under it neither opens a second menu nor receives them.
            Event::MenuKey { .. } | Event::Text(_) | Event::Preedit(_) if open => {
                (InputOutcome::Taken, false)
            }
            Event::Focus(false) => (InputOutcome::Unused, self.close() | self.cancel()),
            Event::PressLost {
                button: Button::Left,
            } => (InputOutcome::Unused, self.cancel()),
            // The pointer left the window: the list's bar is no longer hovered. A held one stays.
            Event::PointerLeave => (
                InputOutcome::Unused,
                self.menu.as_mut().is_some_and(|m| m.bar_leave()),
            ),
            _ => (InputOutcome::Unused, false),
        }
    }
}

/// Translates a model key outcome for either host route.
pub(super) fn key_outcome(outcome: Outcome) -> InputOutcome<usize> {
    match outcome {
        Outcome::Unused => InputOutcome::Unused,
        Outcome::None => InputOutcome::Taken,
        Outcome::Changed(i) => InputOutcome::Chosen(i),
        _ => InputOutcome::Redraw,
    }
}

#[cfg(test)]
#[path = "dropdown_input_tests.rs"]
mod tests;

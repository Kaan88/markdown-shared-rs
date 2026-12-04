//! One-call host routing for [`Search`]: [`Search::input_event`] takes a window event and says
//! what happened, so an application writes one `match` arm instead of wiring `press`, `release`,
//! `route_pointer`, `route_wheel`, `key`, `cancel` and the field's input by hand. It is the
//! search's counterpart of [`FramedField::input_event`](crate::controls::field::FramedField) and
//! [`Dropdown::input_event`](crate::dropdown::Dropdown::input_event).
//!
//! The order inside: the field's edit menu first, while it is open (it floats over the list and
//! takes every press and key); then the open card's pointer, wheel and keys; then the field's
//! own route ([`FramedField::on_event`](crate::controls::field::FramedField::on_event)'s, with
//! the caret, the double click and the clear button). A press on the field is therefore never
//! [`Outcome::Outside`]; a press anywhere else while the list is open is.
//!
//! The caller still owns the [`FieldInput`], the field's rectangle (given to every call), the
//! keyboard focus and what an outcome means. Deliberately not here: moving the focus
//! ([`Outcome::Focus`], [`Outcome::Leave`]), the window drag, and drawing the field's edit menu
//! (draw it last with [`FieldInput::draw_menu`](crate::textfield::FieldInput::draw_menu)).

use super::{Outcome, Search};
use crate::gfx::{Gfx, Rect};
use crate::host::{Button, Cx, Event};
use crate::keys::{KeyName, Mods};
use crate::textfield::{FieldInput, FieldOutcome};
use std::time::Instant;

impl Search {
    /// The field's outcome as the search's: an edit opens the list and is
    /// [`Outcome::Edited`].
    fn outcome_of(&mut self, o: FieldOutcome) -> Outcome {
        match o {
            FieldOutcome::Unused => Outcome::Unused,
            FieldOutcome::Taken => Outcome::Taken,
            FieldOutcome::Redraw => Outcome::Redraw,
            FieldOutcome::Focus => Outcome::Focus,
            FieldOutcome::Edited => self.edited(),
        }
    }

    /// Routes a host event through the search, its field and the field's input, in one call. Call
    /// it for each event while the search is enabled, stopping when it takes the event
    /// ([`Outcome::taken`]); the call asks the window for a redraw when the outcome says to. `field`
    /// is where the field is now, `focused` is the field's own keyboard focus, not merely the
    /// window's. The list is laid out from the area given to the last [`open`](Self::open) or
    /// draw.
    ///
    /// - **Pointer.** In the card a move lights a row, and a press and the release on the same
    ///   row, action or button choose it ([`Outcome::Run`], [`Outcome::Button`]); a press on the
    ///   field is [`Outcome::Focus`] and goes to the field's input; a press anywhere else closes
    ///   the list and is [`Outcome::Outside`]: **the press is not given to anything else here**;
    ///   see the [module](super) for who decides. Any button counts. The wheel scrolls the list
    ///   while the pointer is over it.
    /// - **Keys** while `focused`: [`Search::key`]'s, then the field's own editing keys (an edit
    ///   is [`Outcome::Edited`]). A held Enter runs once.
    /// - **Losing hold.** `Focus(false)` closes the list and drops a press and the edit menu;
    ///   `PressLost` drops a press and leaves the list open; `Scale` is passed to the input.
    ///   None of them is taken ([`Outcome::Unused`]) but the redraw is asked for.
    pub fn input_event<M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        input: &mut FieldInput,
        field: Rect,
        focused: bool,
        event: &Event,
    ) -> Outcome {
        let (scale, mods, now) = (cx.scale(), cx.mods(), cx.now());
        let Some(gfx) = cx.gfx() else {
            return Outcome::Unused;
        };
        let menu = (input.menu_open(), input.edit_menu_bounds());
        let (outcome, redraw) = self.route(input, gfx, field, scale, focused, mods, now, event);
        input.apply_timer(cx);
        if redraw || outcome.redraw() || menu != (input.menu_open(), input.edit_menu_bounds()) {
            cx.request_redraw_all();
        }
        outcome
    }

    /// Passes on [`App::timer_fired`](crate::host::App::timer_fired) to the field's input with
    /// the field's own area: the timer is the input's
    /// ([`FieldInput::timer_name`]). [`Outcome::Unused`] for any other timer's name, and during a
    /// draw. An edge scroll that moved the text is [`Outcome::Redraw`]; the field redraws only
    /// what it draws.
    pub fn on_timer<M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        input: &mut FieldInput,
        field: Rect,
        name: &str,
    ) -> Outcome {
        let o = self.field.on_timer(cx, input, field, name);
        self.outcome_of(o)
    }

    /// The route without a window, with the caller's clock, scale and modifiers. The flag is a
    /// redraw for an event that was not taken (a dropped press, a closed list).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn route(
        &mut self,
        input: &mut FieldInput,
        gfx: &mut Gfx,
        field: Rect,
        scale: f32,
        focused: bool,
        mods: Mods,
        now: Instant,
        event: &Event,
    ) -> (Outcome, bool) {
        let area = self.area;
        self.layout(gfx, field, area, scale);
        let mut redraw = false;
        // The field's edit menu floats over the list: while it is open it has the event first.
        if input.menu_open() {
            let (o, r) = self
                .field
                .route(input, gfx, field, scale, focused, mods, now, event);
            if o.taken() {
                return (self.outcome_of(o), r);
            }
            redraw |= r;
        }
        let mut forced = Outcome::Unused;
        match event {
            Event::PointerMove { x, y } => {
                self.pointer = Some((*x, *y));
                if self.open && !input.is_dragging() {
                    let o = self.route_pointer(*x, *y);
                    if o.over {
                        return (
                            if o.changed {
                                Outcome::Redraw
                            } else {
                                Outcome::Taken
                            },
                            redraw,
                        );
                    }
                    redraw |= o.changed;
                }
            }
            Event::Press {
                x,
                y,
                button: Button::Left,
                ..
            } => {
                self.pointer = Some((*x, *y));
                match self.press(field, *x, *y) {
                    Outcome::Focus => forced = Outcome::Focus,
                    Outcome::Unused => {}
                    o => return (o, redraw),
                }
            }
            Event::Press { x, y, .. } if self.open => {
                if self.results.is_empty() && self.empty.is_none() && !field.contains(*x, *y) {
                    self.close();
                } else if field.contains(*x, *y) {
                    // The field's own: a right press opens its edit menu, with the list open.
                } else if self.card.contains(*x, *y) {
                    return (Outcome::Taken, redraw);
                } else {
                    self.close();
                    return (Outcome::Outside, redraw);
                }
            }
            Event::Release {
                x,
                y,
                button: Button::Left,
            } => match self.release(*x, *y) {
                Outcome::Unused => {}
                o => return (o, redraw),
            },
            Event::Wheel { dy, .. } if self.open => {
                if let Some((x, y)) = self.pointer
                    && self.card.contains(x, y)
                {
                    let o = self.route_wheel(x, y, -*dy);
                    return (
                        if o.changed {
                            Outcome::Redraw
                        } else {
                            Outcome::Taken
                        },
                        redraw,
                    );
                }
            }
            Event::Key(k) if focused => {
                if let Some(name) = &k.name {
                    // A held Enter runs once, and nothing the list does repeats into a second
                    // run.
                    if k.repeat
                        && *name == KeyName::Enter
                        && self.open
                        && self.field.field().preedit().is_none()
                    {
                        return (Outcome::Taken, redraw);
                    }
                    let o = self.key(name, k.mods);
                    if o != Outcome::Unused {
                        return (o, redraw);
                    }
                }
            }
            Event::Focus(false) => redraw |= self.focus_lost(),
            Event::PressLost {
                button: Button::Left,
            } => redraw |= self.cancel(),
            _ => {}
        }
        let (o, r) = self
            .field
            .route(input, gfx, field, scale, focused, mods, now, event);
        let o = self.outcome_of(o);
        let o = if o == Outcome::Unused { forced } else { o };
        (o, r | redraw)
    }
}

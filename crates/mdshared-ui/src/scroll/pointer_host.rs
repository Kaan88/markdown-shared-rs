//! The window host's side of [`BarPointer`]: the events and the repeat's timer, in two calls.

use std::time::Instant;

use super::{BarOutcome, BarPointer, Bars};
use crate::host::{Button, Cx, Event};
use crate::viewport::Viewport;

impl BarPointer {
    /// Takes one event of the window and does everything [`press`](Self::press),
    /// [`pointer_move`](Self::pointer_move), [`release`](Self::release), [`leave`](Self::leave)
    /// and [`cancel`](Self::cancel) do, with the repeat's timer.
    ///
    /// A press of the left button, a move and a release go to the model; a press or release of
    /// another button is [`other_press`](Self::other_press); [`Event::PointerLeave`] is `leave`;
    /// [`Event::Focus`] with `false`, [`Event::PressLost`] and [`Event::Scale`] are `cancel`; any
    /// other event is nothing. The repeat's deadline is given to the host as the timer named by
    /// [`timer`](Self::timer) and cancelled when nothing is due; answer the timer with
    /// [`on_timer`](Self::on_timer). The window is redrawn when the outcome says to.
    ///
    /// Give every event to this first, and pass on only those whose outcome is not `over`.
    pub fn input_event<M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        vp: &mut Viewport,
        bars: Bars,
        event: &Event,
    ) -> BarOutcome {
        let out = self.route(vp, bars, cx.now(), event);
        self.apply_timer(cx);
        if out.redraw() {
            cx.request_redraw_all();
        }
        out
    }

    /// Answers the host's timer: when `name` is this pointer's timer, runs [`tick`](Self::tick)
    /// and sets the next one; any other name is nothing.
    pub fn on_timer<M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        vp: &mut Viewport,
        bars: Bars,
        name: &str,
    ) -> BarOutcome {
        if name != self.timer {
            return BarOutcome::default();
        }
        let out = self.tick(vp, bars, cx.now());
        self.apply_timer(cx);
        if out.redraw() {
            cx.request_redraw_all();
        }
        out
    }

    /// The route without a window: the clock is given.
    pub(crate) fn route(
        &mut self,
        vp: &mut Viewport,
        bars: Bars,
        now: Instant,
        event: &Event,
    ) -> BarOutcome {
        match event {
            Event::Press { x, y, button, .. } if *button == Button::Left => {
                self.press(vp, bars, *x, *y, now)
            }
            Event::Release { x, y, button } if *button == Button::Left => {
                self.release(bars, *x, *y)
            }
            // A right or middle press is the bar's when it is on it, and so is its release,
            // wherever that lands.
            Event::Press { x, y, .. } => self.other_press_taken(bars, *x, *y),
            Event::Release { x, y, .. } => self.other_release(bars, *x, *y),
            Event::PointerMove { x, y } => self.pointer_move(vp, bars, *x, *y),
            Event::PointerLeave => BarOutcome::new(false, self.leave(), false),
            Event::Focus(false) | Event::PressLost { .. } | Event::Scale(_) => {
                BarOutcome::new(false, self.cancel(), false)
            }
            _ => BarOutcome::default(),
        }
    }

    pub(crate) fn apply_timer<M: 'static>(&mut self, cx: &mut Cx<'_, M>) {
        match self.deadline {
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
}

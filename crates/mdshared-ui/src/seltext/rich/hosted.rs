//! A [`RichView`] in a window of [`crate::host`]: every event in one call, the view's timer, and
//! a redraw of only what the row draws.

use super::{Flow, Outcome, RichView, Timer};
use crate::controls::field::Damage;
use crate::gfx::Rect;
use crate::host::{Button, Cx, Event};
use crate::keys::{KeyName, Mods};
use std::time::Instant;

/// How far past a piece's rectangle the row draws: a focus ring, which stands 3 px out.
const REACH: f32 = 4.0;

impl RichView {
    /// Routes one event of a [`crate::host`] window to the row: a move, the press and the
    /// release of the left button, the pointer leaving, and a key. Everything else is
    /// [`Outcome::Unused`] for the application, which still gets the events it should see:
    ///
    /// - [`Event::Focus`] with `false`, [`Event::PressLost`] and [`Event::Scale`] cancel a press
    ///   that will never be released ([`cancel`](Self::cancel)), keep the selection, and come
    ///   back [`Outcome::Unused`] as the text area's do.
    /// - **[`Event::Wheel`] is not handled here**: the row does not know where the pointer is
    ///   when only the turn is given, and a turn it does not use belongs to whatever holds the
    ///   row. Call [`wheel`](Self::wheel) with the point you hit-tested and use the `rest` it
    ///   gives back.
    /// - A press or release of another button is the application's (a context menu: see
    ///   [`context_menu_items`](Self::context_menu_items)), and so is text from an input method.
    /// - A held Enter or Space does not activate again: an auto-repeat of those two is
    ///   [`Outcome::Taken`] while a target has the keyboard.
    ///
    /// It arms and cancels the view's timer ([`timer_name`](Self::timer_name)) from
    /// [`deadline`](Self::deadline), whose firing goes to [`on_timer`](Self::on_timer), and asks
    /// the host to redraw the union of the row's pieces and scrollers (a little past them, for a
    /// ring) when something the row draws changed. A view whose own timer was not set neither
    /// cancels it nor answers to it, so a transcript may keep one view for each row.
    ///
    /// Give it each event, with the flow of that row as it was last drawn, before the
    /// application's own handling, and stop when the outcome is [`taken`](Outcome::taken). It
    /// changes no flow: a caller that changes the pieces between events draws them itself.
    pub fn on_event<M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        flow: &Flow,
        event: &Event,
    ) -> Outcome {
        let (mods, now) = (cx.mods(), cx.now());
        let (outcome, changed) = self.route(flow, mods, now, event);
        self.apply_timer(cx);
        if changed {
            self.damage(flow).ask(cx);
        }
        outcome
    }

    /// Passes on [`App::timer_fired`](crate::host::App::timer_fired): when `name` is this
    /// view's timer and the view set it, does what was due ([`tick`](Self::tick)), sets the timer
    /// again if more is due, redraws the row if something moved, and answers
    /// [`Outcome::Redraw`] or [`Outcome::Taken`]. Any other name, and a view that did not arm the
    /// timer, answer [`Outcome::Unused`].
    pub fn on_timer<M: 'static>(&mut self, cx: &mut Cx<'_, M>, flow: &Flow, name: &str) -> Outcome {
        if !self.answers(name) {
            return Outcome::Unused;
        }
        let before = self.clone();
        self.armed.0 = false;
        let outcome = match self.tick(flow, cx.now()) {
            Outcome::Unused => Outcome::Taken,
            moved => moved,
        };
        let changed = outcome.redraw() || *self != before;
        self.apply_timer(cx);
        if changed {
            self.damage(flow).ask(cx);
        }
        outcome
    }

    /// Whether a timer called `name` is this view's to answer: it is the view's timer name and
    /// the view armed it and has not been told it fired.
    pub(crate) fn answers(&self, name: &str) -> bool {
        self.armed.0 && name == self.timer
    }

    /// [`on_event`](Self::on_event)'s routing without a window, with the caller's modifiers and
    /// clock: for tests, and for a caller that runs its own loop. Returns the outcome and whether
    /// the row must be drawn again (the outcome says so, or what the view holds changed). The
    /// caller sets the timer from [`deadline`](Self::deadline).
    pub(crate) fn route(
        &mut self,
        flow: &Flow,
        mods: Mods,
        now: Instant,
        event: &Event,
    ) -> (Outcome, bool) {
        let before = self.clone();
        let outcome = match event {
            Event::PointerMove { x, y } => self.pointer_move(flow, *x, *y, now),
            Event::Press {
                x,
                y,
                button: Button::Left,
                clicks,
            } => self.press(flow, *x, *y, mods, *clicks, now),
            Event::Release {
                x,
                y,
                button: Button::Left,
            } => self.release(flow, *x, *y),
            Event::PointerLeave => {
                self.leave();
                Outcome::Unused
            }
            Event::Key(k) => match &k.name {
                Some(KeyName::Enter | KeyName::Space) if k.repeat => {
                    if self.focused().is_some() && flow.usable() {
                        Outcome::Taken
                    } else {
                        Outcome::Unused
                    }
                }
                Some(name) => self.key(flow, name, k.mods),
                None => Outcome::Unused,
            },
            Event::Focus(false) | Event::PressLost { .. } | Event::Scale(_) => {
                self.cancel();
                Outcome::Unused
            }
            _ => Outcome::Unused,
        };
        let changed = outcome.redraw() || *self != before;
        (outcome, changed)
    }

    /// What the timer needs after an event: set at the deadline, cancelled once when the last
    /// deadline went away, or left alone.
    pub(super) fn timer_plan(&mut self) -> Timer {
        match self.deadline() {
            Some(at) => {
                self.armed.0 = true;
                Timer::Set(at)
            }
            None if self.armed.0 => {
                self.armed.0 = false;
                Timer::Cancel
            }
            None => Timer::Keep,
        }
    }

    fn apply_timer<M: 'static>(&mut self, cx: &mut Cx<'_, M>) {
        match self.timer_plan() {
            Timer::Set(at) => cx.timer_at(self.timer, at),
            Timer::Cancel => {
                cx.cancel_timer(self.timer);
            }
            Timer::Keep => {}
        }
    }

    /// What to draw again: the union of the row's pieces (those outside scrollers; the others are
    /// inside their scroller's rectangle) and scrollers, a little larger. The whole window when
    /// the row has nothing to name.
    pub(crate) fn damage(&self, flow: &Flow) -> Damage {
        let rects = flow
            .pieces
            .iter()
            .filter(|p| p.scroller.is_none())
            .map(|p| p.rect)
            .chain(flow.scrollers.iter().map(|s| s.rect))
            .filter(|r| [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()))
            .collect::<Vec<Rect>>();
        match super::flow::union(&rects) {
            Some(u) if u.w > 0.0 && u.h > 0.0 => Damage::Rects([Some(u.inset(-REACH)), None, None]),
            _ => Damage::All,
        }
    }
}

//! Whose the left press is, for a widget that owns a menu and may close it or build it again
//! while the button is down: a [`Dropdown`](crate::dropdown::Dropdown), a
//! [`ComboBox`](crate::combo::ComboBox) and the settings forms.
//!
//! A menu knows by itself that its scrollbar has the press, but a menu that is dropped forgets
//! it. The widget therefore keeps a [`MenuBarHold`] beside its menu. From the press on the bar
//! until its release or cancel the press is the bar's, whatever became of the list: no row
//! lights up under the pointer, and the release goes nowhere else. It also keeps the instant the
//! widget set on the host's timer for a held track, so that it takes back its own wake-up and
//! never one that another list set under the same name.
//!
//! Deliberately not here: what the bar does ([`Menu::bar_press`] and the rest), and a cascade,
//! which keeps the press itself.

use std::time::Instant;

use super::Menu;

/// The press on the scrollbar of a menu the widget owns.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct MenuBarHold {
    /// A left press went down on the scrollbar and was neither released nor cancelled.
    down: bool,
    /// What the host's timer [`BAR_TIMER`](super::BAR_TIMER) was last set to by this widget.
    #[cfg(feature = "host")]
    armed: Option<Instant>,
}

impl MenuBarHold {
    /// A new left press: one whose release never came has ended.
    pub(crate) fn clear_for_new_press(&mut self) {
        self.down = false;
    }

    /// Offers a left press on `menu` to its scrollbar; true when the bar took it.
    pub(crate) fn press<T: Clone>(
        &mut self,
        menu: &mut Menu<T>,
        x: f32,
        y: f32,
        now: Instant,
    ) -> bool {
        self.down = menu.bar_press(x, y, now).over;
        self.down
    }

    /// The menu `next` opens in place of `old`, or after one that closed: a press that is still
    /// down stays the bar's in it, though it scrolls no more. Its bar takes the mouse in
    /// [`Menu::route_pointer`].
    pub(crate) fn adopt<T: Clone>(&mut self, old: Option<&Menu<T>>, next: &mut Menu<T>) {
        self.note_closing(old);
        next.bar_mouse = true;
        if self.down {
            next.carry_ended_bar_press();
        }
    }

    /// Remembers the press of a menu that is about to go.
    pub(crate) fn note_closing<T: Clone>(&mut self, old: Option<&Menu<T>>) {
        self.down = self.is_down(old);
    }

    /// Whether the left press that is down is the scrollbar's, also when `menu` has gone.
    pub(crate) fn is_down<T: Clone>(&self, menu: Option<&Menu<T>>) -> bool {
        self.down || menu.is_some_and(Menu::bar_press_down)
    }

    /// The left button went up. `None` when the press was not the bar's; otherwise the release
    /// is used up, and the answer is whether there is something to draw.
    pub(crate) fn release<T: Clone>(
        &mut self,
        menu: Option<&mut Menu<T>>,
        x: f32,
        y: f32,
    ) -> Option<bool> {
        let down = std::mem::take(&mut self.down);
        let live = menu.is_some_and(|m| m.bar_release(x, y).over);
        (down || live).then_some(live)
    }

    /// Lets go of the press (the window lost it). True when there was one, or a hover to drop.
    pub(crate) fn cancel<T: Clone>(&mut self, menu: Option<&mut Menu<T>>) -> bool {
        let down = std::mem::take(&mut self.down);
        menu.is_some_and(Menu::bar_cancel) || down
    }

    /// Sets the host's timer for the held track of `menu`, or takes back the one this widget
    /// set when nothing is due any more: the press ended, or the menu closed or was replaced.
    #[cfg(feature = "host")]
    pub(crate) fn apply_timer<T: Clone, M: 'static>(
        &mut self,
        cx: &mut crate::host::Cx<'_, M>,
        menu: Option<&Menu<T>>,
    ) {
        self.sync_timer(cx.named_timers(), menu);
    }

    /// Whether the timer that fired is the one this widget set, not one that another list has
    /// since set under the same name. True when none fired: the application calls by itself.
    #[cfg(feature = "host")]
    pub(crate) fn owns_fired(&self, timers: &crate::host::NamedTimers) -> bool {
        timers
            .fired_at(super::BAR_TIMER)
            .is_none_or(|at| self.armed == Some(at))
    }

    /// [`apply_timer`](Self::apply_timer) without a window.
    #[cfg(feature = "host")]
    pub(crate) fn sync_timer<T: Clone>(
        &mut self,
        timers: &mut crate::host::NamedTimers,
        menu: Option<&Menu<T>>,
    ) {
        let due = menu.and_then(Menu::bar_deadline);
        // Set once for each repeat: a list that lies covered with its track held does not take
        // the timer back from the list over it.
        if due == self.armed {
            return;
        }
        let was = std::mem::replace(&mut self.armed, due);
        match (due, was) {
            (Some(at), _) => timers.set(super::BAR_TIMER, at),
            (None, Some(at)) => {
                timers.cancel_at(super::BAR_TIMER, at);
            }
            (None, None) => {}
        }
    }
}

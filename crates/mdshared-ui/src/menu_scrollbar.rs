//! The mouse on a menu's scrollbar: the thumb of a menu taller than its room is dragged and the
//! track beside it pages, as on any other list ([`scroll::BarPointer`]).
//!
//! A menu has always drawn that bar, over the right edge of its rows, but taken nothing on it: a
//! press there chose the row underneath, and the thumb could not be held. This is the opt-in that
//! makes the bar the bar's. The application gives the menu (or a
//! [`Cascade`](crate::submenu::Cascade), which forwards to the menu that has the pointer) the
//! pointer events it already has, bar first:
//!
//! - [`bar_press`](Menu::bar_press) before the press is a click: when it is `over`, the press was
//!   the bar's, so do not click. The thumb is taken where it was pressed and nothing moves; the
//!   track pages once towards the press and, held, repeats ([`bar_deadline`](Menu::bar_deadline)
//!   and [`bar_tick`](Menu::bar_tick) when the application wakes then).
//! - [`bar_pointer`](Menu::bar_pointer) on every move: `over` while the thumb is held (also off
//!   the bar and out of the menu) and while the pointer is on the bar, so the row under it is not
//!   lit.
//! - [`bar_release`](Menu::bar_release) on the left release, `over` when the bar held the press.
//! - [`bar_cancel`](Menu::bar_cancel) when the window loses the mouse in the middle of a drag
//!   (winit sends no release then): the hold is dropped and the menu stays where it is.
//!
//! The bar is drawn wide while it is hovered or held. A menu that is given none of these calls
//! behaves as before: the bar is drawn thin and taken by nobody. Nothing here changes the wheel
//! ([`Menu::scroll_by`]).

use std::time::Instant;

use super::Menu;
use crate::gfx::Rect;
use crate::scroll::{self, BarOutcome};
use crate::viewport::Viewport;

impl<T: Clone> Menu<T> {
    /// The track and thumb of the menu's scrollbar as drawn, or `None` when the rows fit. The bar
    /// is below the filter field, if the menu has one, and at the right edge of the menu.
    pub fn scrollbar(&self) -> Option<(Rect, Rect)> {
        let head = self.header_h();
        let body = Rect::new(
            self.rect.x,
            self.rect.y + head,
            self.rect.w,
            (self.rect.h - head).max(0.0),
        );
        scroll::scrollbar(body, self.content - head, body.h, self.scroll)
    }

    /// The rows as a viewport for the bar pointer: the content below the header, the room it has,
    /// and where it is scrolled to.
    fn bar_viewport(&self) -> Viewport {
        let head = self.header_h();
        let content = f64::from((self.content - head).max(0.0));
        let view = f64::from((self.rect.h - head).max(0.0));
        let mut vp = Viewport::new((0.0, content), (0.0, view));
        vp.offset.1 = f64::from(self.scroll);
        vp
    }

    /// Moves the rows to where the bar pointer put the viewport.
    fn bar_follow(&mut self, vp: &Viewport) {
        let by = vp.offset.1 as f32 - self.scroll;
        if by != 0.0 {
            self.scroll_by(by);
        }
    }

    /// Runs `call` on the bar pointer with the bar and viewport as they are now, in the menu's
    /// own coordinates, and moves the rows to where it scrolled them.
    fn with_bar(
        &mut self,
        x: f32,
        y: f32,
        call: impl FnOnce(&mut scroll::BarPointer, &mut Viewport, scroll::Bars, f32, f32) -> BarOutcome,
    ) -> BarOutcome {
        let Some((x, y)) = self.pointer_position(x, y) else {
            return BarOutcome::default();
        };
        if !(x.is_finite() && y.is_finite()) {
            return BarOutcome::default();
        }
        let bars = (self.scrollbar(), None);
        let mut vp = self.bar_viewport();
        let mut bar = self.bar;
        let out = call(&mut bar, &mut vp, bars, x, y);
        self.bar = bar;
        self.bar_follow(&vp);
        out
    }

    /// A press of the left button at `x`, `y`. On the bar it is `over`: the thumb is taken where
    /// it was pressed and nothing moves, or the track pages once towards the press and starts to
    /// repeat. Anywhere else it is not `over`, and the press is the application's (a click).
    pub fn bar_press(&mut self, x: f32, y: f32, now: Instant) -> BarOutcome {
        self.with_bar(x, y, |bar, vp, bars, x, y| bar.press(vp, bars, x, y, now))
    }

    /// The pointer moved to `x`, `y`. With the thumb held the rows follow it, wherever it is;
    /// otherwise the bar's hover follows the pointer. `over` while the bar has the pointer.
    pub fn bar_pointer(&mut self, x: f32, y: f32) -> BarOutcome {
        self.with_bar(x, y, |bar, vp, bars, x, y| bar.pointer_move(vp, bars, x, y))
    }

    /// The left button went up at `x`, `y`: lets go of the thumb or the track, and is `over` when
    /// the bar held the press (wherever it went up). Not `over` when it did not.
    pub fn bar_release(&mut self, x: f32, y: f32) -> BarOutcome {
        self.with_bar(x, y, |bar, _, bars, x, y| bar.release(bars, x, y))
    }

    /// The pointer left the menu: the bar's hover goes. A held thumb stays held. True if that
    /// changed what is drawn.
    pub fn bar_leave(&mut self) -> bool {
        self.bar.leave()
    }

    /// Lets go of a press the window lost: the thumb or track is dropped, the rows stay where
    /// they are, and a release that comes later is ignored. True if something was held or lit.
    pub fn bar_cancel(&mut self) -> bool {
        self.bar.cancel()
    }

    /// Whether the thumb or the track is held.
    pub fn bar_held(&self) -> bool {
        self.bar.held().is_some()
    }

    /// When a held track pages again, or `None`: the application wakes then and calls
    /// [`bar_tick`](Self::bar_tick).
    pub fn bar_deadline(&self) -> Option<Instant> {
        self.bar.deadline()
    }

    /// Pages again if the held track's repeat is due at `now`.
    pub fn bar_tick(&mut self, now: Instant) -> BarOutcome {
        let bars = (self.scrollbar(), None);
        let mut vp = self.bar_viewport();
        let mut bar = self.bar;
        let out = bar.tick(&mut vp, bars, now);
        self.bar = bar;
        self.bar_follow(&vp);
        out
    }

    /// Whether the bar is drawn wide: hovered or held.
    pub(super) fn bar_active(&self) -> bool {
        self.bar.active().0
    }
}

#[cfg(test)]
#[path = "menu_scrollbar_tests.rs"]
mod tests;

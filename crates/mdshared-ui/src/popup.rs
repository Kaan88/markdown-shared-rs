//! Routing the pointer between a popup and what lies under it, so a list does not light up
//! under an open menu.
//!
//! A popup (a menu, a cascade of submenus, a drop-down's list, a flyout) is drawn over content
//! that still has hovers, presses and a wheel of its own. The popup's older `pointer` methods
//! answer only "did the highlight change", which does not say whether the point was the
//! popup's. The `route_*` methods here answer both, as a [`PointerOutcome`].
//!
//! # The rule
//!
//! 1. While a popup is open, give it every pointer event **first**.
//! 2. When it says [`over`](PointerOutcome::over), do not pass the event on. For a move,
//!    [`underneath`](PointerOutcome::underneath) does that: it turns the hit on what is below
//!    into `None`, which also clears a hover that was there.
//! 3. When the popup **opens**, clear the hover of what is underneath: the pointer may not move
//!    again before the next frame.
//! 4. A release whose press the popup took is not passed on either.
//!
//! ```text
//! // opening, on a right press
//! self.menu = Some(Menu::new(items, x, y, false));
//! self.hover_row = None;
//! // a move
//! let out = match &mut self.menu {
//!     Some(menu) => menu.route_pointer(x, y),
//!     None => PointerOutcome::default(), // closed: over nothing
//! };
//! let row = out.underneath(rows.row_at(view, x, y));
//! if out.changed || row != self.hover_row { redraw(); }
//! self.hover_row = row;
//! // a press while the menu is open
//! if let Some(menu) = &mut self.menu {
//!     match menu.click(x, y) {
//!         submenu::Outcome::Chosen(id) => { self.menu = None; act(id); }
//!         submenu::Outcome::Outside => self.menu = None, // and the press goes no further
//!         _ => {}
//!     }
//!     return;
//! }
//! ```
//!
//! # The press that dismisses
//!
//! Windows closes a menu on a press outside it and does **not** give that press to what is
//! under it. The toolkit's own menus do the same: [`FieldInput`](crate::textfield::FieldInput)'s
//! edit menu, [`Dropdown::press`](crate::dropdown::Dropdown::press) (`Closed`, the press used
//! up) and the command [`palette`](crate::palette). Do the same for a [`Menu`] or a
//! [`Cascade`]: on [`submenu::Outcome::Outside`](crate::submenu::Outcome::Outside) close it and
//! stop. The application still decides, and one that has always passed that press on may go on
//! doing so. A [`Flyout`] is not a menu and keeps its own rule
//! ([`flyout::Outcome`](crate::flyout::Outcome)): a press outside may go on, a press on the
//! anchor must not.
//! A light-dismiss popover consumes it by default: [`flyout::popover`](crate::flyout::popover).
//!
//! # Outside the popup
//!
//! `over: false` leaves the event to the application. Windows goes further while a menu is
//! open and lights nothing underneath anywhere; an application that wants that passes `None`
//! as the hover for as long as the menu is open, and drops the wheel.
//!
//! The title-row [`search`](crate::search) is a popup of its own kind: a list anchored under a field
//! that the page stays alive behind. It routes its own pointer ([`Search::route_pointer`](crate::search::Search::route_pointer),
//! [`route_wheel`](crate::search::Search::route_wheel)), which answers with this module's
//! [`PointerOutcome`], and a press outside it closes it and comes back
//! [`Outcome::Outside`](crate::search::Outcome::Outside): whether that press is used up (the
//! menu rule above) or goes on to a control with an action under it is the application's choice.
//!
//! Popups whose events are already all theirs while open need nothing here: a field's edit
//! menu ([`FieldInput`](crate::textfield::FieldInput), whose outcomes say `taken`), the command
//! palette and the settings dialogs.
//!
//! Deliberately not here: which popups are open and in what order (the application's: ask the
//! topmost first), closing anything (the application drops its menu), and the shadow round a
//! popup, which is not part of it: a point on the shadow is outside, as a press there is.

use std::time::Instant;

use crate::combo::ComboBox;
use crate::dropdown::Dropdown;
use crate::flyout::Flyout;
use crate::gfx::Rect;
use crate::menu::Menu;
use crate::submenu::{Cascade, Outcome};

/// What a pointer event meant to a popup. See the [module](self) for the routing rule.
///
/// The default is a closed popup's answer: not over, nothing changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
#[must_use = "when `over` is true the event must not reach what is under the popup"]
pub struct PointerOutcome {
    /// The point is the popup's: do not pass the event on to what is under it.
    pub over: bool,
    /// What the popup draws changed: draw again.
    pub changed: bool,
}

impl PointerOutcome {
    pub(crate) fn new(over: bool, changed: bool) -> PointerOutcome {
        PointerOutcome { over, changed }
    }

    /// What the pointer is on underneath the popup: `hit` when the popup does not have the
    /// point, `None` when it does. Store the answer as the hover of what is below, and its
    /// highlight goes out as the pointer comes onto the popup.
    pub fn underneath<K>(self, hit: Option<K>) -> Option<K> {
        if self.over { None } else { hit }
    }
}

fn finite(x: f32, y: f32) -> bool {
    x.is_finite() && y.is_finite()
}

/// Whether `x`, `y` is in the strip between two menus that stand side by side with a gap, over
/// the height they share. A menu not yet placed (no size) has no such strip.
fn between(a: Rect, b: Rect, x: f32, y: f32) -> bool {
    if !(a.w > 0.0 && a.h > 0.0 && b.w > 0.0 && b.h > 0.0) {
        return false;
    }
    let (left, right) = if a.x <= b.x { (a, b) } else { (b, a) };
    x >= left.right()
        && x < right.x
        && y >= left.y.max(right.y)
        && y < left.bottom().min(right.bottom())
}

impl<T: Clone> Menu<T> {
    /// [`pointer`](Self::pointer), also saying whether the point is on the menu (as last
    /// placed), its padding, separators and disabled rows included: see
    /// [`popup`](crate::popup). For a menu whose scrollbar takes the mouse (built by `Dropdown`,
    /// `ComboBox` or a settings form, or while a bar press is down), routes through
    /// [`pointer_with_bar`](Self::pointer_with_bar) and stays `over` while the press belongs to
    /// the bar. A plain `Menu::new` with no bar press behaves as before. A point that is not a
    /// number changes nothing and is over nothing (unless a bar press is down).
    pub fn route_pointer(&mut self, x: f32, y: f32) -> PointerOutcome {
        if self.bar_mouse || self.bar_press_down() {
            if !finite(x, y) {
                return PointerOutcome::new(self.bar_press_down(), false);
            }
            let changed = self.pointer_with_bar(x, y);
            return PointerOutcome::new(self.contains(x, y) || self.bar_press_down(), changed);
        }
        if !finite(x, y) {
            return PointerOutcome::default();
        }
        let changed = self.pointer(x, y);
        PointerOutcome::new(self.contains(x, y), changed)
    }

    /// The wheel turned by `dy` logical px over `x`, `y`: over the menu it scrolls
    /// ([`scroll_by`](Self::scroll_by)) and the turn is the menu's, whether or not it could
    /// move. Elsewhere nothing happens and `over` is false.
    pub fn route_wheel(&mut self, x: f32, y: f32, dy: f32) -> PointerOutcome {
        if !finite(x, y) || !self.contains(x, y) {
            return PointerOutcome::default();
        }
        let changed = dy.is_finite() && self.scroll_by(dy);
        PointerOutcome::new(true, changed)
    }

    /// A click at `x`, `y` (on the button's release, or its press, as the application's other
    /// menus do), answered as [`Cascade::click`](crate::submenu::Cascade::click) answers:
    /// [`Outcome::Chosen`] on an enabled row; [`Outcome::Outside`] off the menu, where the
    /// application closes it and, as Windows does, keeps the press from what is under it;
    /// [`Outcome::Changed`] or [`Outcome::Nothing`] for the rest of the menu (a disabled row,
    /// a separator, the padding), which takes the click and stays open. A point that is not a
    /// number is [`Outcome::Nothing`]. A fully transparent theme-motion menu treats every
    /// finite click as outside. A row made by [`Item::multi_check`](crate::menu::Item::multi_check)
    /// turns its mark over before it is chosen; leave the menu open when
    /// [`keeps_open`](Self::keeps_open) is true.
    pub fn click(&mut self, x: f32, y: f32) -> Outcome<T> {
        if !finite(x, y) {
            return Outcome::Nothing;
        }
        if self.theme_hidden() {
            return Outcome::Outside;
        }
        let changed = self.pointer(x, y);
        if !self.contains(x, y) {
            return Outcome::Outside;
        }
        // A multi-check row turns its mark over; `keeps_open` then says to leave the menu open.
        match self.activate() {
            Some((id, _)) => Outcome::Chosen(id),
            None if changed => Outcome::Changed,
            None => Outcome::Nothing,
        }
    }
}

impl<T: Clone> Cascade<T> {
    /// Whether the point is the cascade's: in an open menu, or in the gap between a menu and
    /// its submenu.
    fn covers(&self, x: f32, y: f32) -> bool {
        self.contains(x, y)
            || (1..self.depth()).any(|k| match (self.menu(k - 1), self.menu(k)) {
                (Some(a), Some(b)) => between(a.pointer_rect(), b.pointer_rect(), x, y),
                _ => false,
            })
    }

    /// [`pointer`](Self::pointer), also saying whether the point is the cascade's: in any open
    /// menu (as last placed), or in the gap between a menu and its submenu. See
    /// [`popup`](crate::popup). The highlight and the submenu delay are exactly
    /// [`pointer`](Self::pointer)'s. A point that is not a number changes nothing and is over
    /// nothing.
    pub fn route_pointer(&mut self, x: f32, y: f32, now: Instant) -> PointerOutcome {
        if self.bar_held() {
            if !finite(x, y) {
                return PointerOutcome::new(true, false);
            }
            let changed = self.pointer_with_bar(x, y, now);
            return PointerOutcome::new(true, changed);
        }
        if !finite(x, y) {
            return PointerOutcome::default();
        }
        let changed = self.pointer(x, y, now);
        PointerOutcome::new(self.covers(x, y), changed)
    }

    /// [`wheel`](Self::wheel), also saying whether the turn was the cascade's, by the same
    /// area as [`route_pointer`](Self::route_pointer).
    pub fn route_wheel(&mut self, x: f32, y: f32, dy: f32) -> PointerOutcome {
        if !finite(x, y) {
            return PointerOutcome::default();
        }
        let over = self.covers(x, y);
        let changed = self.wheel(x, y, dy);
        PointerOutcome::new(over, changed)
    }
}

impl<T> Dropdown<T> {
    /// Whether the point is on the open list.
    fn list_has(&self, x: f32, y: f32) -> bool {
        finite(x, y) && self.menu().is_some_and(|m| m.contains(x, y))
    }

    /// [`pointer`](Self::pointer), also saying whether the point is on the open list: see
    /// [`popup`](crate::popup). A closed drop-down is over nothing (its field's hover is the
    /// application's, [`hit`](Self::hit)). Presses need no new method:
    /// [`press`](Self::press) is `Unused` only when the press may go elsewhere.
    pub fn route_pointer(&mut self, x: f32, y: f32) -> PointerOutcome {
        let changed = self.pointer(x, y);
        // A scrollbar press belongs to the bar until release or cancel, wherever the pointer is.
        PointerOutcome::new(self.list_has(x, y) || self.bar_press_down(), changed)
    }

    /// [`wheel`](Self::wheel), also saying whether the turn was over the open list, which
    /// takes it whether or not it could move.
    pub fn route_wheel(&mut self, x: f32, y: f32, dy: f32) -> PointerOutcome {
        let over = self.list_has(x, y);
        let changed = self.wheel(x, y, dy);
        PointerOutcome::new(over, changed)
    }
}

impl ComboBox {
    /// Whether the point is on the open list.
    fn list_has(&self, x: f32, y: f32) -> bool {
        finite(x, y) && self.menu().is_some_and(|m| m.contains(x, y))
    }

    /// [`pointer`](Self::pointer), also saying whether the point is on the open list (or a
    /// scrollbar press is still down): see [`popup`](crate::popup). A closed combo box is over
    /// nothing unless a press that began on its list's scrollbar has not been released or
    /// cancelled yet (its field's hover is the application's, [`hit`](Self::hit)).
    pub fn route_pointer(&mut self, x: f32, y: f32) -> PointerOutcome {
        let changed = self.pointer(x, y);
        PointerOutcome::new(self.list_has(x, y) || self.bar_press_down(), changed)
    }

    /// [`wheel`](Self::wheel), also saying whether the turn was over the open list, which
    /// takes it whether or not it could move.
    pub fn route_wheel(&mut self, x: f32, y: f32, dy: f32) -> PointerOutcome {
        let over = self.list_has(x, y);
        let changed = self.wheel(x, y, dy);
        PointerOutcome::new(over, changed)
    }
}

impl Flyout {
    /// Whether a move or a wheel turn at `x`, `y` is the card's (as last placed): see
    /// [`popup`](crate::popup). `changed` is always false: the card has no highlight, and its
    /// content's hover is the application's. A press goes to
    /// [`pointer_down`](Self::pointer_down).
    pub fn route_pointer(&self, x: f32, y: f32) -> PointerOutcome {
        PointerOutcome::new(finite(x, y) && self.contains(x, y), false)
    }
}

#[cfg(test)]
#[path = "popup_tests.rs"]
mod tests;

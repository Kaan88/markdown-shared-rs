//! The mouse on the scrollbars of a [`Cascade`]: each call goes to the menu under the point, or
//! to the menu whose bar is held, wherever the pointer is. What the bar does is
//! [`Menu::bar_press`]'s; what is here is what a cascade adds:
//!
//! - **The submenus stand still while the pointer is on a bar.** A submenu that waits to open or
//!   to close does neither: the bar is at the edge the pointer crosses on its way to a submenu,
//!   and a menu that closed in the middle of a drag would take the thumb with it.
//! - **The press is the bar's to its end**, also when its menu closes (Escape) or is built again
//!   during it: the release is still not a click on what is under it.
//!
//! The order for an application, bar first:
//!
//! ```ignore
//! // The left press (and the release, for an application that clicks on it):
//! if cascade.bar_press(x, y, now).over { return redraw }
//! // Every move, in place of `pointer`:
//! let changed = cascade.pointer_with_bar(x, y, now);
//! // Every left release:
//! if cascade.bar_release(x, y).over { return redraw }
//! // `Focus(false)`, a lost press and a change of scale:
//! cascade.let_go();
//! ```
//!
//! [`Cascade::deadline`] and [`Cascade::tick`] page a held track again with nothing more to do.

use std::time::Instant;

use super::Cascade;
use crate::menu::Menu;
use crate::menu::scrollbar::BarUse;
use crate::press::LetGo;
use crate::scroll::BarOutcome;

/// Lets go of a scrollbar press the window lost: [`bar_cancel`](Cascade::bar_cancel). A cascade
/// holds no other press.
impl<T: Clone> LetGo for Cascade<T> {
    fn let_go(&mut self) -> bool {
        self.bar_cancel()
    }
}

/// `b` added to `a`: over, changed or scrolled when either is.
fn merge(a: &mut BarOutcome, b: BarOutcome) {
    a.over |= b.over;
    a.changed |= b.changed;
    a.scrolled |= b.scrolled;
}

impl<T: Clone> Cascade<T> {
    /// A press of the left button. On the scrollbar of the menu under the point it is `over`:
    /// the bar holds it, so do not [`click`](Self::click). Anywhere else the press is the
    /// application's. Give every left release to [`bar_release`](Self::bar_release).
    pub fn bar_press(&mut self, x: f32, y: f32, now: Instant) -> BarOutcome {
        let under = self.level_at(x, y);
        let mut out = BarOutcome::default();
        for (k, menu) in self.menus.iter_mut().enumerate() {
            if Some(k) == under {
                merge(&mut out, menu.bar_press_only(x, y, now));
            } else {
                // A hold whose release never came ends with the next press.
                out.changed |= menu.bar_cancel();
            }
        }
        self.bar_down = out.over;
        if out.over {
            out.changed |= self.rest_on_bar(under, (x, y), BarUse::Used);
        }
        out
    }

    /// The pointer moved: the held thumb follows it, else the bar under it is hovered and the
    /// bars of the other menus are not. `over` while a bar has the pointer; do not pass the move
    /// on to [`pointer`](Self::pointer) then.
    pub fn bar_pointer(&mut self, x: f32, y: f32) -> BarOutcome {
        let held = self.menus.iter().position(Menu::bar_held);
        if self.bar_down && held.is_none() {
            // The menu whose bar was pressed closed, or shows other rows: until the release no
            // bar is hovered and no row lights up.
            self.pending = None;
            let mut out = BarOutcome {
                over: true,
                ..BarOutcome::default()
            };
            for menu in &mut self.menus {
                out.changed |= menu.bar_leave();
            }
            return out;
        }
        let under = held.or_else(|| self.level_at(x, y));
        let mut out = BarOutcome::default();
        for (k, menu) in self.menus.iter_mut().enumerate() {
            if Some(k) == under {
                merge(&mut out, menu.bar_pointer_only(x, y));
            } else {
                out.changed |= menu.bar_leave();
            }
        }
        out.over |= self.bar_down;
        if out.over {
            let how = under.map_or(BarUse::Crossed, |k| self.menus[k].bar_use_of(out));
            out.changed |= self.rest_on_bar(under, (x, y), how);
        }
        out
    }

    /// The pointer moved, the scrollbars first: [`bar_pointer`](Self::bar_pointer), and
    /// [`pointer`](Self::pointer) when no bar has it. Returns true when there is something to
    /// draw. For an application that gives the cascade its presses through
    /// [`bar_press`](Self::bar_press) too.
    pub fn pointer_with_bar(&mut self, x: f32, y: f32, now: Instant) -> bool {
        let bar = self.bar_pointer(x, y);
        if bar.over {
            return bar.redraw();
        }
        self.pointer(x, y, now) | bar.redraw()
    }

    /// The left button went up: lets go of the thumb or track held. `over` when the press was a
    /// bar's, also if its menu has closed since.
    pub fn bar_release(&mut self, x: f32, y: f32) -> BarOutcome {
        let mut out = BarOutcome::default();
        for menu in &mut self.menus {
            merge(&mut out, menu.bar_release(x, y));
        }
        out.over |= std::mem::take(&mut self.bar_down);
        out
    }

    /// Lets go of every bar press, for a window that lost the mouse in the middle of a drag
    /// (winit sends no release then). The menus stay where they are. True if something was held
    /// or hovered.
    pub fn bar_cancel(&mut self) -> bool {
        let down = std::mem::take(&mut self.bar_down);
        self.menus
            .iter_mut()
            .fold(down, |had, menu| menu.bar_cancel() | had)
    }

    /// The pointer left every menu: no bar is hovered. A held thumb stays held.
    pub fn bar_leave(&mut self) -> bool {
        self.menus
            .iter_mut()
            .fold(false, |had, menu| menu.bar_leave() | had)
    }

    /// Whether a press on a scrollbar is held.
    pub fn bar_held(&self) -> bool {
        self.bar_down
    }

    /// When a held track pages again, or `None`. [`deadline`](Self::deadline) includes it.
    pub fn bar_deadline(&self) -> Option<Instant> {
        self.menus.iter().filter_map(Menu::bar_deadline).min()
    }

    /// Pages the held track again if its repeat is due at `now`. [`tick`](Self::tick) does it
    /// too.
    pub fn bar_tick(&mut self, now: Instant) -> BarOutcome {
        let mut out = BarOutcome::default();
        for k in 0..self.menus.len() {
            let paged = self.menus[k].bar_tick_only(now);
            merge(&mut out, paged);
            // A row the keys lit meanwhile is let go of, one whose submenu is open is not.
            if paged.scrolled && !self.menus[k].bar_used() {
                out.changed |= self.rest_on_bar(Some(k), (f32::NAN, f32::NAN), BarUse::Used);
            }
        }
        out
    }

    /// The pointer is a bar's, of the menu at `level`: what waited to open or close does not, and
    /// of the rows only those whose submenus are open stay lit, so a row lit in a submenu is let
    /// go of. The keys go to that menu (or to an open folder picker, which always has them), and
    /// the aim at a submenu starts from here. True if that changed what is drawn.
    fn rest_on_bar(&mut self, level: Option<usize>, at: (f32, f32), how: BarUse) -> bool {
        self.pending = None;
        if at.0.is_finite() && at.1.is_finite() {
            self.last = Some(at);
            self.apex = Some(at);
        }
        let Some(k) = level else {
            return false;
        };
        let before = self.lit();
        let mut picker = false;
        let last = self.menus.len() - 1;
        if last > k {
            match &mut self.menus[last].picker {
                Some(leaf) => picker = leaf.pointer.take().is_some(),
                None => {
                    self.menus[last].set_pointer_hover(None);
                }
            }
        }
        let open = self.path.get(k).copied();
        picker |= self.menus[k].leave_rows(open, how);
        self.focus = self.folder_picker_level().unwrap_or(k);
        self.hold_path(k);
        // The menus between: their submenus stay open, and the pointer may have crossed other rows.
        for j in (k + 1)..last.min(self.path.len()) {
            self.menus[j].hover = Some(self.path[j]);
        }
        picker || before != self.lit()
    }
}

#[cfg(test)]
#[path = "submenu_scrollbar_tests.rs"]
mod tests;

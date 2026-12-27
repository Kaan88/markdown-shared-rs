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
//! - [`bar_release`](Menu::bar_release) on **every** left release, also of a press that was not
//!   the bar's; `over` when the bar held the press.
//! - [`bar_cancel`](Menu::bar_cancel) when the window loses the mouse in the middle of a drag
//!   (winit sends no release then): the hold is dropped and the menu stays where it is. It is
//!   the menu's [`press::LetGo`](crate::press::LetGo).
//!
//! [`pointer_with_bar`](Menu::pointer_with_bar) is the move of both in one call. A cascade's
//! [`deadline`](crate::submenu::Cascade::deadline) and
//! [`tick`](crate::submenu::Cascade::tick) include its bars' repeat; a menu has no other
//! deadline than [`bar_deadline`](Menu::bar_deadline).
//!
//! From the press on the bar until its release or cancel that press is the bar's, whatever
//! becomes of the rows or of the bar itself: a move lights no row, one given to
//! [`pointer`](Menu::pointer) or [`route_pointer`](Menu::route_pointer) included, and the release
//! is `over`. A widget that drops or replaces its menu meanwhile keeps that in a `MenuBarHold`.
//!
//! While the bar has the pointer no row is lit by it, so Enter does not choose the row the
//! pointer came from. In a menu with a filter field, where Enter with no row lit chooses the
//! first, it chooses nothing once the bar was pressed or scrolled the rows, until the pointer or
//! the keys light a row again: the first row may be far out of view. A pointer that only crosses
//! the bar leaves Enter as it was, as long as the row it means is in view. A row that is lit all
//! the same (a folder picker's selection, or one the application keeps in [`Menu::hover`]) is
//! chosen by Enter or Space only while it is in view. That goes for the first match of a typed
//! query too. A query that changes takes the list to its top, where the first match is seen, the
//! bar's use is forgotten and a held press no longer scrolls.
//!
//! That is [`filter_key`](Menu::filter_key)'s and a cascade's work. A menu without a filter whose
//! application calls [`chosen`](Menu::chosen) or [`activate`](Menu::activate) on Enter is not
//! gated: they answer with the lit row wherever it is.
//!
//! The bar is drawn wide while it is hovered or held. A menu that is given none of these calls
//! behaves as before: the bar is drawn thin and taken by nobody. Nothing here changes the wheel
//! ([`Menu::scroll_by`]).

use std::time::Instant;

use super::{HEADING_H, Menu};
use crate::gfx::Rect;
use crate::press::LetGo;
use crate::scroll::{self, BarOutcome, BarPointer, Bars};
use crate::viewport::Viewport;

/// The name of the host timer a [`Dropdown`](crate::dropdown::Dropdown) and a
/// [`ComboBox`](crate::combo::ComboBox) set for the repeat of their list's held scrollbar track.
/// One list is open at a time, so they share it. It is not
/// [`scroll::BAR_TIMER`], which the page under the list may be using.
pub const BAR_TIMER: &str = "mdshared-ui.menu.bar";

/// What the scrollbar did since the keyboard last lit a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum BarUse {
    /// Nothing.
    No,
    /// It had the pointer, which took the light off the rows.
    Crossed,
    /// It was pressed, or it scrolled the rows.
    Used,
}

/// Lets go of a scrollbar press the window lost: [`bar_cancel`](Menu::bar_cancel). A menu holds
/// no other press.
impl<T: Clone> LetGo for Menu<T> {
    fn let_go(&mut self) -> bool {
        self.bar_cancel()
    }
}

/// Whether at least half of `row` is within `view` from top to bottom, or, in a view lower than
/// the row, the row takes at least half of it.
fn half_shown(view: Rect, row: Rect) -> bool {
    let shown = row.bottom().min(view.bottom()) - row.y.max(view.y);
    shown > 0.0 && 2.0 * shown + 0.01 >= row.h.min(view.h)
}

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
        let view = f64::from((self.rect.h - self.header_h()).max(0.0));
        // The furthest the rows really go: they stop at a whole pixel, and a bar that asked for
        // the fraction after it would never see the end.
        let max = (self.content - self.rect.h).max(0.0);
        let content = view + f64::from(self.clamped_scroll(max, max));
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

    /// How much of the view a page keeps: nothing, except in a list with named blocks, whose
    /// pinned heading and padding cover rows a whole view would skip.
    fn bar_overlap(&self) -> f64 {
        if self.option_groups.iter().any(|(_, name)| name.is_some()) {
            f64::from(HEADING_H + 2.0 * self.look.pad)
        } else {
            0.0
        }
    }

    /// Runs `call` on the bar pointer with the bar and viewport as they are now, and moves the
    /// rows to where it scrolled them.
    fn with_bar(
        &mut self,
        call: impl FnOnce(&mut BarPointer, &mut Viewport, Bars) -> BarOutcome,
    ) -> BarOutcome {
        let bars = (self.scrollbar(), None);
        let mut vp = self.bar_viewport();
        let mut bar = self.bar.overlap(self.bar_overlap());
        let out = call(&mut bar, &mut vp, bars);
        self.bar = bar;
        self.bar_follow(&vp);
        out
    }

    /// The point in the menu's own coordinates. While theme motion hides the menu it is on
    /// nothing (not a number), which the bar pointer takes: a release still lets go.
    fn bar_point(&self, x: f32, y: f32) -> (f32, f32) {
        self.pointer_position(x, y).unwrap_or((f32::NAN, f32::NAN))
    }

    /// The pointer is on the bar, not on a row: lights `to` (the row whose submenu is open, or
    /// none) and says whether that changed what is drawn. A folder picker's selection is not
    /// the pointer's, so there only the hover goes.
    pub(crate) fn leave_rows(&mut self, to: Option<usize>, how: BarUse) -> bool {
        self.bar_use = self.bar_use.max(how);
        if let Some(level) = &mut self.picker {
            return level.pointer.take().is_some();
        }
        if how == BarUse::Used {
            // The keyboard's row is not parked for Enter: the bar may take it out of view.
            self.forget_key_row();
        } else if to != self.hover {
            self.pointer_moved(self.hover, to);
        }
        self.set_pointer_hover(to)
    }

    /// Whether the left press that is down is the scrollbar's: held, or held until the rows were
    /// replaced or the bar went, and in either case neither released nor cancelled yet.
    pub(crate) fn bar_press_down(&self) -> bool {
        self.bar.press_down()
    }

    /// Whether [`route_pointer`](Self::route_pointer) asks the scrollbar first.
    pub(crate) fn bar_routes(&self) -> bool {
        self.bar_mouse || self.bar_press_down()
    }

    /// Takes over a press that began on the scrollbar of the menu this one replaces: it scrolls
    /// nothing here, and is the bar's until its release.
    pub(super) fn carry_ended_bar_press(&mut self) {
        self.bar.carry_ended_press();
    }

    /// What a move of the pointer that the bar took did to it.
    pub(crate) fn bar_use_of(&self, out: BarOutcome) -> BarUse {
        if out.scrolled || self.bar_held() {
            BarUse::Used
        } else if self.bar_press_down() {
            // The press scrolls these rows no more, and says nothing about them.
            BarUse::No
        } else {
            BarUse::Crossed
        }
    }

    /// Whether the scrollbar had the pointer since the keyboard last lit a row.
    pub(crate) fn bar_had_pointer(&self) -> bool {
        self.bar_use != BarUse::No
    }

    /// Whether the scrollbar was pressed or scrolled the rows since the keyboard last lit one.
    pub(crate) fn bar_used(&self) -> bool {
        self.bar_use == BarUse::Used
    }

    /// Whether Enter in the filter field may choose `row`, which is not lit: while it is in view,
    /// and not once the bar was used, until a row is lit again or another query takes the list
    /// to its top.
    pub(super) fn enter_may_choose(&self, row: usize) -> bool {
        self.bar_use != BarUse::Used && !self.out_of_view(row)
    }

    /// Whether row `index` is on show and in view, as last placed: at least half of it is between
    /// the filter field or a pinned heading and the bottom of the menu, or in a menu lower than
    /// a row at least half of the menu is that row's.
    pub(super) fn row_in_view(&self, index: usize) -> bool {
        let (view, row) = (self.option_viewport(), self.row_rect(index));
        self.is_shown(index) && half_shown(view, row)
    }

    /// Whether row `index` cannot be seen in the menu as last placed, nor will be brought into
    /// view by the next placement. The row's place is worked out from the rows and the query of
    /// now: a query or rows that changed since that placement have not moved the drawn ones yet.
    fn out_of_view(&self, index: usize) -> bool {
        if self.rect.h <= 0.0 || self.reveal == Some(index) {
            return false;
        }
        if !self.is_shown(index) {
            return true;
        }
        let (off, h) = self.span(index, &self.look);
        let max = (self.content - self.rect.h).max(0.0);
        let top = self.body_rect().y + off - self.clamped_scroll(self.scroll, max);
        let row = Rect::new(self.rect.x, top, self.rect.w, h);
        !half_shown(self.option_viewport(), row)
    }

    /// [`follow_query`](Self::follow_query) before a key acts: a lit row that the changed query
    /// leaves out of view is let go of now, not only at the next placement.
    pub(crate) fn follow_query_for_key(&mut self) {
        if self.follow_query() && self.picker.is_none() && self.lit_out_of_view() {
            self.unlight();
        }
    }

    /// Whether the lit row cannot be seen, where Enter does not choose it.
    pub(crate) fn lit_out_of_view(&self) -> bool {
        self.hover.is_some_and(|row| self.out_of_view(row))
    }

    /// For Enter in a list whose keys its widget handles: true when the lit row cannot be seen.
    /// It is brought back into view then, and the widget chooses nothing.
    pub(crate) fn enter_brings_back(&mut self) -> bool {
        match self.hover {
            Some(row) if self.lit_out_of_view() => self.highlight(row),
            _ => false,
        }
    }

    /// [`step`](Self::step) in a list of options, of which the checked one is chosen: with no row
    /// lit because the scrollbar had the pointer it goes on where the list is.
    pub(crate) fn step_options(&mut self, forward: bool) {
        let chosen = self.items.iter().position(|item| item.checked);
        match self.row_after_bar(chosen) {
            Some(row) if self.hover.is_none() && self.highlight(row) => {}
            _ => self.step(forward),
        }
    }

    /// Where the arrow keys go on in a list that has no row lit because the scrollbar had the
    /// pointer: `chosen` while it is enabled and in view, else the first enabled row in view, one
    /// that is not cut off at the top if there is one. With none in view it is the next enabled
    /// row below. `None` when the bar had not been used, or nothing below can be lit.
    pub(crate) fn row_after_bar(&self, chosen: Option<usize>) -> Option<usize> {
        if self.bar_use == BarUse::No {
            return None;
        }
        let top = self.option_viewport().y;
        let below = |row: usize| self.row_rect(row).y >= top;
        let enabled = |row: &usize| self.is_shown(*row) && self.items[*row].enabled;
        let rows = || (0..self.items.len()).filter(enabled);
        let seen = || rows().filter(|&row| self.row_in_view(row));
        chosen
            .filter(|row| enabled(row) && self.row_in_view(*row))
            .or_else(|| seen().find(|&row| below(row)))
            .or_else(|| seen().next())
            .or_else(|| rows().find(|&row| below(row)))
    }

    /// Shows other rows from their top: what the scrollbar did to the old ones is forgotten, and
    /// a press it holds scrolls no more, though its release is still the bar's.
    pub(super) fn back_to_top(&mut self) {
        // By how far they are really scrolled: `scroll_to` may have asked for another place, as
        // far down as there is, which no placement has made yet.
        for row in &mut self.rows {
            row.y += self.laid_at;
        }
        self.laid_at = 0.0;
        self.scroll = 0.0;
        self.bar.end_hold();
        self.bar_use = BarUse::No;
    }

    /// Takes over the held bar of the menu this one replaces, with the place it was scrolled
    /// to, so rows that arrive during a drag neither end it nor jump. Nothing without a hold.
    pub(crate) fn keep_held_bar(&mut self, old: &Menu<T>) {
        if old.bar_held() {
            self.bar = old.bar;
            self.bar_use = old.bar_use;
            self.scroll = old.scroll;
            self.content = old.content;
            self.rect = old.rect;
            self.reveal = None;
        }
    }

    /// A press of the left button at `x`, `y`. On the bar it is `over`: the thumb is taken where
    /// it was pressed and nothing moves, or the track pages once towards the press and starts to
    /// repeat. Anywhere else it is not `over`, and the press is the application's (a click).
    /// Give the release of either to [`bar_release`](Self::bar_release).
    pub fn bar_press(&mut self, x: f32, y: f32, now: Instant) -> BarOutcome {
        let mut out = self.bar_press_only(x, y, now);
        if out.over {
            out.changed |= self.leave_rows(None, BarUse::Used);
        }
        out
    }

    /// [`bar_press`](Self::bar_press) without the lit row, which a cascade minds itself.
    pub(crate) fn bar_press_only(&mut self, x: f32, y: f32, now: Instant) -> BarOutcome {
        let (x, y) = self.bar_point(x, y);
        self.with_bar(|bar, vp, bars| bar.press(vp, bars, x, y, now))
    }

    /// The pointer moved to `x`, `y`. With the thumb held the rows follow it, wherever it is;
    /// otherwise the bar's hover follows the pointer. `over` while the bar has the pointer or
    /// still owns the press awaiting its release; the row that was lit is let go of then, so do
    /// not pass the move on to [`pointer`](Self::pointer).
    pub fn bar_pointer(&mut self, x: f32, y: f32) -> BarOutcome {
        let mut out = self.bar_pointer_only(x, y);
        if out.over {
            out.changed |= self.leave_rows(None, self.bar_use_of(out));
        }
        out
    }

    /// [`bar_pointer`](Self::bar_pointer) without the lit row, which a cascade minds itself.
    pub(crate) fn bar_pointer_only(&mut self, x: f32, y: f32) -> BarOutcome {
        let (x, y) = self.bar_point(x, y);
        let mut out = self.with_bar(|bar, vp, bars| bar.pointer_move(vp, bars, x, y));
        // Also when the bar went or the rows were replaced: the press is still the bar's.
        out.over |= self.bar.press_down();
        out
    }

    /// The pointer moved, the scrollbar first: [`bar_pointer`](Self::bar_pointer), and
    /// [`pointer`](Self::pointer) when the bar does not have it. Returns true when there is
    /// something to draw. For an application that gives the menu its presses through
    /// [`bar_press`](Self::bar_press) too.
    pub fn pointer_with_bar(&mut self, x: f32, y: f32) -> bool {
        let bar = self.bar_pointer(x, y);
        if bar.over {
            return bar.redraw();
        }
        self.pointer(x, y) | bar.redraw()
    }

    /// The left button went up at `x`, `y`: lets go of the thumb or the track, and is `over` when
    /// the bar held the press (wherever it went up, a point that is not a number included). Not
    /// `over` when it did not.
    pub fn bar_release(&mut self, x: f32, y: f32) -> BarOutcome {
        let (x, y) = self.bar_point(x, y);
        self.with_bar(|bar, _, bars| bar.release(bars, x, y))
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

    /// Pages again if the held track's repeat is due at `now`. A row the keys lit meanwhile is let
    /// go of.
    pub fn bar_tick(&mut self, now: Instant) -> BarOutcome {
        let mut out = self.bar_tick_only(now);
        if out.scrolled && !self.bar_used() {
            out.changed |= self.leave_rows(None, BarUse::Used);
        }
        out
    }

    /// [`bar_tick`](Self::bar_tick) without the lit row, which a cascade minds itself.
    pub(crate) fn bar_tick_only(&mut self, now: Instant) -> BarOutcome {
        self.with_bar(|bar, vp, bars| bar.tick(vp, bars, now))
    }

    /// Whether the bar is drawn wide: hovered or held.
    pub(super) fn bar_active(&self) -> bool {
        self.bar.active().0
    }
}

#[cfg(test)]
#[path = "menu_scrollbar_tests.rs"]
mod tests;

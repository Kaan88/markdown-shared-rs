//! Columns the user arranges: which of a [`Table`]'s columns are shown, in what order, the
//! header's menu that ticks them on and off, a title dragged to another place, and both kept
//! in the table's settings line. All of it is opt-in: a table that calls nothing here is laid
//! out, hit, drawn and saved as it always was.
//!
//! **A column keeps its name.** Everything still names a column by its index in
//! [`Table::columns`], the declared order: [`Table::cell`]`(row, k)` is the cell of the same
//! column wherever the user put it, with no width while it is hidden, so the code that draws
//! a row does not change. Draw the cells of [`Table::shown`] (or skip those for which
//! [`Table::is_shown`] is false) so that nothing is drawn into a hidden column's empty cell.
//!
//! **Who owns what.** The caller owns the events and the menu. For the menu it asks
//! [`Table::column_menu`] for the rows, opens a [`menu::Menu`](crate::menu::Menu) with them on
//! a secondary press in the header, and gives the chosen row to [`Table::apply_choice`]. For
//! the pointer it calls [`Table::press_movable`] in place of [`Table::press`],
//! [`Table::drag_to`] in place of [`Table::drag`] and [`Table::release_at`] in place of
//! [`Table::release`], and acts on the [`HeaderRelease`] it gets; Escape and a lost press go
//! to [`Table::cancel`]. After each change it saves [`Table::to_setting`].
//!
//! **Three things a press in the header can become**, and how they are told apart:
//! a press within [`EDGE_GRIP`](super::EDGE_GRIP) of the right edge of a column that can be
//! resized takes hold of that edge, as it always did, and can become nothing else; a press on
//! a title that is let go before the pointer has gone more than [`MOVE_THRESHOLD`] across or
//! down is a click ([`HeaderRelease::Click`], which the caller answers with
//! [`Table::toggle_sort`]); and once the pointer has gone further, the title is on its way to
//! another place, and its release moves it or leaves it but never sorts.
//!
//! **A pinned column** ([`Table::with_pinned`]: the name column of a file list, the column
//! that holds a tree's outline) can be neither hidden nor moved, and keeps its place: no other
//! column can be moved across it.
//!
//! Deliberately not here: the menu itself and where it opens; a keyboard way to pick a title
//! up and carry it ([`Table::step_column`] moves a column one place, for a caller that binds
//! keys or adds "Move left" and "Move right" rows to its menu; nothing here knows which title
//! has the keyboard); a view that scrolls sideways while a title is held at its edge
//! ([`dnd::AutoScroll`](crate::dnd::AutoScroll) is the caller's to add); columns that slide
//! aside under the dragged title; and putting the widths back, which "Reset columns" does not
//! do.

use super::{Align, CELL_PAD, HeaderHit, TITLE_TEXT, Table};
use crate::dnd;
use crate::gfx::{Face, Painter, Rect, mix};
use crate::menu::Item;
use crate::theme::Palette;

/// How far the pointer goes across or down from a press on a title before the title is being
/// moved and is no longer a click: the threshold of [`dnd`], 4 px.
pub const MOVE_THRESHOLD: f32 = dnd::THRESHOLD;

/// What a row of the header's menu ([`Table::column_menu`]) does.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum ColumnChoice {
    /// Shows the column with this index if it is hidden, hides it if it is shown.
    Toggle(usize),
    /// Every column shown, in the declared order.
    Reset,
}

/// What the release of the pointer ended ([`Table::release_at`]). The number is the column's
/// index, as in [`Table::columns`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum HeaderRelease {
    /// Nothing was in hand, or a title was pressed and let go somewhere else without having
    /// been moved.
    Nothing,
    /// The edge of this column was in hand: the moment to save the widths.
    Resized(usize),
    /// This title was pressed and let go on itself without the pointer passing
    /// [`MOVE_THRESHOLD`]: a click, which sorts ([`Table::toggle_sort`]).
    Click(usize),
    /// This column was dragged to another place and is there now: redraw, and save the order.
    Moved(usize),
    /// This column was being dragged and was let go where it would not move (its own place, or
    /// nowhere it may go): redraw to take the drag's picture away. Not a click.
    Unmoved(usize),
}

/// A title on its way to another place, for the drawing ([`Table::moving`]). Both positions are
/// from the table's left edge, like a [`Span`](super::Span).
#[derive(Clone, Copy, PartialEq, Debug)]
#[non_exhaustive]
pub struct TitleMove {
    /// The index of the column being moved.
    pub column: usize,
    /// The left edge of the picture of the title that follows the pointer: the pointer keeps
    /// the place in the title it took hold of, and the picture stays within the table.
    pub ghost_x: f32,
    /// Where the column would be put if the pointer were let go now: the line between two
    /// columns (or at either end) to mark. `None` when letting go would move nothing.
    pub mark_x: Option<f32>,
}

/// A title held by the pointer.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct TitleDrag {
    column: usize,
    /// Where the pointer was at the press.
    press: (f32, f32),
    /// How far right of the column's left edge the press was.
    grab: f32,
    /// Whether the column may be moved at all: a pinned one can only be clicked.
    movable: bool,
    /// Whether the pointer has passed the threshold.
    moving: bool,
    /// The pointer, from the table's left edge.
    at: f32,
    /// The column the title would be put before (`Some(None)`: after the last), when there is
    /// a place it may go.
    before: Option<Option<usize>>,
}

impl TitleDrag {
    /// The column, once it is on its way.
    pub(super) fn moving_column(&self) -> Option<usize> {
        (self.moving && self.movable).then_some(self.column)
    }
}

impl Table {
    /// The same table with the columns of these ids pinned: a pinned column can be neither
    /// hidden nor moved, it has no row in [`column_menu`](Self::column_menu), and no other
    /// column can be moved across it, so it stays where it was declared. An id the table does
    /// not have is skipped. A pinned column that a settings line hid or moved is shown and put
    /// back, whether the line is applied before this call or after it.
    pub fn with_pinned(mut self, ids: &[u32]) -> Table {
        for id in ids {
            if let Some(k) = self.index_of(*id) {
                self.pinned[k] = true;
            }
        }
        self.settle();
        self.layout(self.view_w);
        self
    }

    /// Whether column `k` is pinned ([`with_pinned`](Self::with_pinned)); false for a column
    /// that does not exist.
    pub fn is_pinned(&self, k: usize) -> bool {
        self.pinned.get(k).copied().unwrap_or(false)
    }

    /// Whether column `k` is shown; false for a column that does not exist.
    pub fn is_shown(&self, k: usize) -> bool {
        self.hidden.get(k).is_some_and(|h| !h)
    }

    /// The indices of the shown columns, from left to right: the columns to draw cells for.
    /// In a table whose columns were never arranged these are `0..columns().len()`.
    pub fn shown(&self) -> impl Iterator<Item = usize> + '_ {
        self.order.iter().copied().filter(|&k| !self.hidden[k])
    }

    /// Every column's index in the order the columns stand in, the hidden ones among them
    /// (a hidden column keeps its place, and comes back to it).
    pub fn order(&self) -> &[usize] {
        &self.order
    }

    /// Whether column `k` can be hidden now: it exists, is shown and is not pinned, and it is
    /// not the only shown column that is not pinned (the last such column stays, so the menu
    /// never leaves a table of nothing, or of pinned columns only).
    pub fn can_hide(&self, k: usize) -> bool {
        self.is_shown(k) && !self.pinned[k] && self.shown().filter(|&j| !self.pinned[j]).count() > 1
    }

    /// Shows column `k` (`on`) or hides it, and lays the table out again. Returns whether
    /// anything changed: false for a column that does not exist or is already so, and false
    /// (nothing changes) for hiding one that [`can_hide`](Self::can_hide) refuses.
    ///
    /// A hidden column keeps its own width, its place in the order and its flex, and has them
    /// again when it is shown. The width it leaves goes to the shown columns with a
    /// [`flex`](super::Column::flex); with none of those the table is narrower and the view is
    /// empty on the right. Hiding a column with a flex gives its share to the others that have
    /// one.
    ///
    /// The sort is not touched: rows sorted by a column stay sorted by it while it is hidden
    /// ([`sort`](Self::sort) still names it), no title carries the sort mark meanwhile, and the
    /// mark is back when the column is. A title in the pointer's hand is let go of.
    pub fn set_shown(&mut self, k: usize, on: bool) -> bool {
        let allowed = if on {
            self.hidden.get(k).copied().unwrap_or(false)
        } else {
            self.can_hide(k)
        };
        if !allowed {
            return false;
        }
        self.hidden[k] = !on;
        self.arranged = true;
        self.settle();
        self.layout(self.view_w);
        true
    }

    /// The order with column `k` put just before column `before` (`None`: after the last), or
    /// `None` when that may not be done: a column that does not exist, a pinned `k`, or a move
    /// that would carry `k` across a pinned column.
    fn order_after(&self, k: usize, before: Option<usize>) -> Option<Vec<usize>> {
        let n = self.columns.len();
        if k >= n || before.is_some_and(|b| b >= n) || self.pinned[k] {
            return None;
        }
        if before == Some(k) {
            return Some(self.order.clone());
        }
        let mut order: Vec<usize> = self.order.iter().copied().filter(|&j| j != k).collect();
        let at = match before {
            Some(b) => order.iter().position(|&j| j == b)?,
            None => order.len(),
        };
        order.insert(at, k);
        // A pinned column stands where it stood, or the move went across it.
        let kept = (order.iter().zip(&self.order)).all(|(a, b)| a == b || !self.pinned[*b]);
        kept.then_some(order)
    }

    /// Whether [`move_before`](Self::move_before) with these would change the order.
    pub fn can_move_before(&self, k: usize, before: Option<usize>) -> bool {
        self.order_after(k, before).is_some_and(|o| o != self.order)
    }

    /// Puts column `k` just before column `before` (both indices as in
    /// [`columns`](Self::columns)), or after the last column for `None`, and lays the table
    /// out again. Returns whether the order changed: false, and nothing changes, for a column
    /// that does not exist, a pinned `k`, a move that would carry `k` across a pinned column,
    /// and a column that is already there. Hidden columns have places too, so `before` may be
    /// one. A title in the pointer's hand is let go of.
    pub fn move_before(&mut self, k: usize, before: Option<usize>) -> bool {
        match self.order_after(k, before) {
            Some(order) if order != self.order => {
                self.order = order;
                self.arranged = true;
                self.settle();
                self.layout(self.view_w);
                true
            }
            _ => false,
        }
    }

    /// Moves the shown column `k` one place among the shown columns, to the right when
    /// `forward`: what a key or a "Move right" row does. Returns whether it moved: false at
    /// the end it is moving towards, for a hidden or pinned column, and when a pinned column
    /// is in the way.
    pub fn step_column(&mut self, k: usize, forward: bool) -> bool {
        let shown: Vec<usize> = self.shown().collect();
        let Some(at) = shown.iter().position(|&j| j == k) else {
            return false;
        };
        let before = if forward {
            if at + 1 >= shown.len() {
                return false;
            }
            shown.get(at + 2).copied()
        } else {
            if at == 0 {
                return false;
            }
            Some(shown[at - 1])
        };
        self.move_before(k, before)
    }

    /// Whether every column is shown and in the declared order.
    pub fn is_declared_arrangement(&self) -> bool {
        self.hidden.iter().all(|h| !h) && self.order.iter().enumerate().all(|(i, &k)| i == k)
    }

    /// Shows every column and puts them in the declared order, and lays the table out again.
    /// Returns whether anything changed. Widths, flexes and the sort stay as they are.
    pub fn reset_columns(&mut self) -> bool {
        if self.is_declared_arrangement() {
            return false;
        }
        self.order = (0..self.columns.len()).collect();
        self.hidden.iter_mut().for_each(|h| *h = false);
        self.arranged = true;
        self.settle();
        self.layout(self.view_w);
        true
    }

    /// Makes the arrangement one the rules allow, whatever it was made from: a pinned column
    /// is shown and stands at its declared place, the others stay between the same pins and
    /// keep their order there, and one column that could be hidden is shown if there is any.
    /// Lets go of a title, and of the edge of a column that is now hidden.
    fn settle(&mut self) {
        let n = self.columns.len();
        for k in 0..n {
            if self.pinned[k] {
                self.hidden[k] = false;
            }
        }
        if self.pinned.iter().any(|p| *p) {
            // The pins cut the declared places into stretches. Each unpinned column goes
            // back to the stretch it was declared in, in the order it had, so no column
            // ends up across a pin whatever order it was given.
            let stretch = |k: usize| self.pinned[..k].iter().filter(|p| **p).count();
            let mut order = Vec::with_capacity(n);
            for i in 0..n {
                if self.pinned[i] {
                    order.push(i);
                    continue;
                }
                if i > 0 && !self.pinned[i - 1] {
                    continue;
                }
                let s = stretch(i);
                order.extend(
                    (self.order.iter().copied()).filter(|&k| !self.pinned[k] && stretch(k) == s),
                );
            }
            self.order = order;
        }
        let mut free = (self.order.iter().copied()).filter(|&k| !self.pinned[k]);
        if let Some(first) = free.clone().next()
            && !free.any(|k| !self.hidden[k])
        {
            self.hidden[first] = false;
        }
        self.title = None;
        if self.drag.is_some_and(|d| self.hidden[d.column]) {
            self.drag = None;
        }
    }

    /// The rows of the header's menu, for a [`menu::Menu`](crate::menu::Menu) the caller
    /// opens: one ticked row for each column that is not pinned and has a title, in the
    /// declared order (so the rows do not move when the columns do), ticked when the column is
    /// shown, and after a separator a row labelled `reset` ("Reset columns", in the user's
    /// language). The row of the last column that could be hidden is ticked and disabled, and
    /// the reset row is disabled while there is nothing to reset.
    ///
    /// `id` makes the caller's own row id from a [`ColumnChoice`], for a menu that has other
    /// rows too; pass `|c| c` for a menu of only these. Give the chosen row's choice to
    /// [`apply_choice`](Self::apply_choice). A column with no title (a column of ticks or
    /// icons) has no row: pin it, or offer it under a name of your own with
    /// [`ColumnChoice::Toggle`]. A title is the label as it is, so in a menu with access keys
    /// an `&` in a title needs [`menu::escape_access`](crate::menu::escape_access).
    pub fn column_menu<T>(&self, reset: &str, id: impl Fn(ColumnChoice) -> T) -> Vec<Item<T>> {
        let mut items: Vec<Item<T>> = Vec::new();
        for (k, c) in self.columns.iter().enumerate() {
            if self.pinned[k] || c.title.is_empty() {
                continue;
            }
            let shown = !self.hidden[k];
            items.push(
                Item::new(id(ColumnChoice::Toggle(k)), c.title.clone())
                    .checked(shown)
                    .enabled(!shown || self.can_hide(k)),
            );
        }
        let mut last =
            Item::new(id(ColumnChoice::Reset), reset).enabled(!self.is_declared_arrangement());
        last.separator_before = !items.is_empty();
        items.push(last);
        items
    }

    /// Does what a row of the header's menu says: shows or hides the column
    /// ([`set_shown`](Self::set_shown)), or [`reset_columns`](Self::reset_columns). Returns
    /// whether anything changed: the moment to redraw and to save
    /// [`to_setting`](Self::to_setting).
    pub fn apply_choice(&mut self, choice: ColumnChoice) -> bool {
        match choice {
            ColumnChoice::Toggle(k) => {
                let hidden = self.hidden.get(k).copied().unwrap_or(false);
                self.set_shown(k, hidden)
            }
            ColumnChoice::Reset => self.reset_columns(),
        }
    }

    /// [`press`](Self::press) for a header whose titles can be dragged to another place: the
    /// same answer, an edge is taken hold of in the same way, and a press on a title is
    /// remembered, so that [`drag_to`](Self::drag_to) can start moving it and
    /// [`release_at`](Self::release_at) can say what the press became. A pinned column's
    /// title is remembered too, for the click, and never moves.
    pub fn press_movable(&mut self, header: Rect, x: f32, y: f32) -> Option<HeaderHit> {
        self.title = None;
        let hit = self.press(header, x, y)?;
        if let HeaderHit::Title(k) = hit {
            let at = x - header.x;
            self.title = Some(TitleDrag {
                column: k,
                press: (x, y),
                grab: at - self.spans[k].x,
                movable: !self.pinned[k],
                moving: false,
                at,
                before: None,
            });
        }
        Some(hit)
    }

    /// The pointer moved to `(x, y)` with the button down; `header` is where the header is
    /// drawn, as for [`hit`](Self::hit). With an edge in hand this is [`drag`](Self::drag).
    /// With a title pressed, nothing happens until the pointer is more than
    /// [`MOVE_THRESHOLD`] across or down from the press; from then on the title is being
    /// moved, and each call finds the place it would be put: of the lines between shown
    /// columns (and the two ends) that the column may go to, the one nearest the pointer's
    /// `x`. A place across a pinned column is not one of them. Returns whether there is
    /// something to redraw; false with nothing in hand and for a point that is not a number.
    pub fn drag_to(&mut self, header: Rect, x: f32, y: f32) -> bool {
        if self.drag.is_some() {
            return self.drag(x);
        }
        let Some(mut t) = self.title else {
            return false;
        };
        if !(x.is_finite() && y.is_finite() && header.x.is_finite()) {
            return false;
        }
        if !t.moving {
            let (dx, dy) = (x - t.press.0, y - t.press.1);
            if dx.abs() <= MOVE_THRESHOLD && dy.abs() <= MOVE_THRESHOLD {
                return false;
            }
            t.moving = true;
        }
        if !t.movable {
            // A pinned title is not moved, but once the pointer has passed the threshold
            // the gesture is no longer a click: remember that, and draw nothing.
            self.title = Some(t);
            return false;
        }
        t.at = x - header.x;
        t.before = self.slot(t.column, t.at);
        let changed = self.title != Some(t);
        self.title = Some(t);
        changed
    }

    /// The place nearest `at` (from the table's left edge) that column `k` may be put: the
    /// column it would stand before, `Some(None)` for after the last.
    fn slot(&self, k: usize, at: f32) -> Option<Option<usize>> {
        let ends = self.shown().map(Some).chain([None]);
        ends.filter(|b| self.order_after(k, *b).is_some())
            .map(|b| (b, (at - self.slot_x(b)).abs()))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(b, _)| b)
    }

    /// Where the line before column `before` is, from the table's left edge.
    fn slot_x(&self, before: Option<usize>) -> f32 {
        before.map_or(self.table_w, |b| self.spans[b].x)
    }

    /// Whether putting `k` before `before` would change what is shown.
    fn moves_shown(&self, k: usize, before: Option<usize>) -> bool {
        self.order_after(k, before).is_some_and(|order| {
            let after = order.into_iter().filter(|&j| !self.hidden[j]);
            !after.eq(self.shown())
        })
    }

    /// The pointer was let go at `(x, y)`: ends whatever [`press_movable`](Self::press_movable)
    /// began and says what it was. An edge in hand is let go ([`HeaderRelease::Resized`]). A
    /// title that was never moved is a click when the release is on the same title
    /// ([`HeaderRelease::Click`]), and nothing otherwise; "on the same title" means anywhere
    /// over that column in the header, its edge grip included, so a title press let go on its
    /// own column's edge is still a click. A pinned title the pointer took past
    /// [`MOVE_THRESHOLD`] is not a click: its release is [`HeaderRelease::Nothing`]. A title that was being moved goes to
    /// the place last marked by [`drag_to`](Self::drag_to) and the table is laid out again
    /// ([`HeaderRelease::Moved`]), or stays ([`HeaderRelease::Unmoved`]); the release's own
    /// point is not used for it, so the column lands where the mark was drawn.
    pub fn release_at(&mut self, header: Rect, x: f32, y: f32) -> HeaderRelease {
        let title = self.title.take();
        if let Some(d) = self.drag.take() {
            return HeaderRelease::Resized(d.column);
        }
        let Some(t) = title else {
            return HeaderRelease::Nothing;
        };
        if t.moving && !t.movable {
            return HeaderRelease::Nothing;
        }
        if !t.moving {
            let on =
                y >= header.y && y < header.bottom() && self.column_at(header, x) == Some(t.column);
            return match on {
                true => HeaderRelease::Click(t.column),
                false => HeaderRelease::Nothing,
            };
        }
        match t.before {
            Some(before) if self.moves_shown(t.column, before) => {
                self.move_before(t.column, before);
                HeaderRelease::Moved(t.column)
            }
            _ => HeaderRelease::Unmoved(t.column),
        }
    }

    /// Lets go of whatever the pointer holds without moving a column: for Escape, and for a
    /// press the window lost ([`host::Event::PressLost`](crate::host::Event::PressLost)). A
    /// title goes back to being where it was and its release will not sort. An edge in hand is
    /// let go too, and its column keeps the width it was dragged to, as with
    /// [`release`](Self::release). Returns whether there is something to redraw (a title was
    /// being moved, or an edge was in hand).
    pub fn cancel(&mut self) -> bool {
        let moving = self.title.take().is_some_and(|t| t.moving && t.movable);
        let edge = self.drag.take().is_some();
        moving || edge
    }

    /// The title that is being moved, for the drawing: `None` until the pointer has passed
    /// [`MOVE_THRESHOLD`], and after the release or a cancel.
    pub fn moving(&self) -> Option<TitleMove> {
        let t = self.title.filter(|t| t.moving && t.movable)?;
        let w = self.spans.get(t.column)?.w;
        let ghost_x = (t.at - t.grab).min(self.table_w - w).max(0.0);
        let mark_x = (t.before)
            .filter(|b| self.moves_shown(t.column, *b))
            .map(|b| self.slot_x(b));
        Some(TitleMove {
            column: t.column,
            ghost_x,
            mark_x,
        })
    }

    /// Appends the order and the hidden set to a settings line, when they were ever set.
    pub(super) fn arrangement_to_setting(&self, out: &mut String) {
        if !self.arranged {
            return;
        }
        let ids = |ks: &mut dyn Iterator<Item = usize>| -> String {
            let ids: Vec<String> = ks.map(|k| self.columns[k].id.to_string()).collect();
            ids.join(",")
        };
        out.push_str(";order=");
        out.push_str(&ids(&mut self.order.iter().copied()));
        out.push_str(";hidden=");
        out.push_str(&ids(
            &mut (0..self.columns.len()).filter(|&k| self.hidden[k])
        ));
    }

    /// Takes the order and the hidden set from the parts of a settings line after its widths.
    ///
    /// `order=` lists ids in the order shown. Ids the table does not have, and a second
    /// mention of one, are skipped. A column the line does not name (one a newer version of
    /// the application added) is put just after the column declared before it, or first when
    /// it is the first declared. `hidden=` lists the ids of the hidden columns: a column
    /// either part names is hidden if `hidden=` names it and shown if not, and a column
    /// neither names keeps what the application set. Then the rules hold whatever the line
    /// said: pinned columns are shown and in their places, and one column that could be hidden
    /// is shown.
    pub(super) fn arrangement_from_setting(&mut self, rest: &str) {
        let n = self.columns.len();
        let indices = |list: &str| -> Vec<usize> {
            let mut out: Vec<usize> = Vec::new();
            for id in list.split(',') {
                let k = id
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .and_then(|id| self.index_of(id));
                if let Some(k) = k.filter(|k| !out.contains(k)) {
                    out.push(k);
                }
            }
            out
        };
        let (mut order, mut hidden) = (None, None);
        for part in rest.split(';') {
            let part = part.trim();
            if let Some(list) = part.strip_prefix("order=") {
                order = Some(indices(list));
            } else if let Some(list) = part.strip_prefix("hidden=") {
                hidden = Some(indices(list));
            }
        }
        if order.is_none() && hidden.is_none() {
            return;
        }
        if let Some(hidden) = &hidden {
            for (k, is_hidden) in self.hidden.iter_mut().enumerate() {
                let named = match &order {
                    Some(order) => order.contains(&k) || hidden.contains(&k),
                    None => true,
                };
                if named {
                    *is_hidden = hidden.contains(&k);
                }
            }
        }
        if let Some(mut order) = order {
            for k in 0..n {
                if !order.contains(&k) {
                    // The column declared before it is there by now: it was named, or it was
                    // put in a moment ago.
                    let after = k
                        .checked_sub(1)
                        .and_then(|j| order.iter().position(|&o| o == j));
                    order.insert(after.map_or(0, |at| at + 1), k);
                }
            }
            self.order = order;
        }
        self.arranged = true;
        self.settle();
    }
}

/// Draws a title on its way to another place, over a header already drawn by
/// [`draw_header`](super::draw_header) (or the styled one) in the same `header`: the column's
/// own title is dimmed, a picture of the title follows the pointer
/// (opaque, so that the titles it passes over do not show through its own), and an accent line [`dnd::place::LINE`] wide over the
/// header's height marks where the column would be put. Nothing is drawn while no title is
/// being moved ([`Table::moving`] is `None`), so it can be called on every frame. Clip to the
/// view first when the table is wider than it. To carry the mark down through the rows, draw
/// a line of your own at [`TitleMove::mark_x`].
pub fn draw_header_move(p: &mut Painter, pal: &Palette, table: &Table, header: Rect) {
    let Some(m) = table.moving() else {
        return;
    };
    let Some(c) = table.columns().get(m.column) else {
        return;
    };
    let px = p.px();
    let cell = table.cell(header, m.column);
    // The title left behind, dimmed; the line under the header stays.
    p.fill_a(
        Rect::new(cell.x, cell.y, cell.w, (cell.h - px).max(0.0)),
        pal.bar,
        0.6,
    );
    let ghost = Rect::new(header.x + m.ghost_x, header.y, cell.w, header.h);
    p.fill(ghost, mix(pal.bar, pal.text, 0.14));
    p.outline(ghost, 0.0, pal.line);
    let old = p.clip(ghost);
    let room = (ghost.w - 2.0 * CELL_PAD).max(0.0);
    let text_w = p.measure(Face::Ui, TITLE_TEXT, &c.title).min(room);
    let x = match c.align {
        Align::Left => ghost.x + CELL_PAD,
        Align::Center => ghost.x + (ghost.w - text_w) / 2.0,
        Align::Right => ghost.right() - CELL_PAD - text_w,
    };
    p.text(
        Face::Ui,
        TITLE_TEXT,
        x,
        ghost.cy(),
        &c.title,
        pal.text,
        room,
    );
    p.restore(old);
    if let Some(mark) = m.mark_x {
        let line = dnd::place::LINE;
        // Centred on the line between the columns, and whole inside the table at its ends.
        let left = (mark - line / 2.0).min(table.width() - line).max(0.0);
        p.fill(
            Rect::new(header.x + left, header.y, line, header.h),
            pal.accent,
        );
    }
}

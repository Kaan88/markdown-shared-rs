//! A label and value grid, the properties panel of a file or a message: a column of labels on
//! the left, as wide as the widest label, and each label's value beside it. Rows can be put in
//! groups under headings. A value that is too long for its column either wraps onto more lines
//! ([`Overflow::Wrap`], the default) or is cut with an ellipsis ([`Overflow::Ellipsis`]). The
//! values can be selected and copied: each is a [`SelectableText`], and the grid routes the
//! pointer and the keys to the one the user last pressed.
//!
//! # Who owns what
//!
//! The grid holds the labels, the values and which value has the selection. The caller owns the
//! events, the focus, the clipboard and the rectangle. [`PropGrid::layout`] places the rows from
//! numbers alone (the widths of the labels and a height for each value at a width), so it is
//! tested without a painter; [`measure`] measures with a [`Painter`] and calls it, and is what an
//! application normally uses. Nothing remembers the layout: measure again after a resize or a
//! change of text. The label column is cut by [`layout::Flex`](crate::layout::Flex), and a
//! label wider than the column (see [`MAX_LABEL_SHARE`]) is elided as
//! [`table::draw_cell_text`](crate::table::draw_cell_text) elides a cell.
//!
//! # Selecting
//!
//! A press on a value goes to that value's [`SelectableText`] (one click places the caret and
//! starts a drag, two select a word, three a line), and the selection of any other value is
//! dropped, so at most one value shows a selection. A press on a label selects its whole value,
//! as does any press on an ellipsized value: the text on screen is not the whole text there, so
//! a part of it cannot be picked out, and Ctrl+C copies the whole value. Ctrl+A selects the
//! value that has the selection, not the grid. The caller asks for the pressed value's lines
//! with [`value_lines`] after [`Layout::hit`], as for a lone [`SelectableText`].
//!
//! Deliberately not here: editing a value (a settings form is `settings::pages`), sorting or
//! collapsing groups, scrolling (put the grid in a `scrollarea`), a selection across several
//! values, icons or controls in a value cell, and keyboard moves between rows; the grid is one
//! Tab stop of the caller's `focus`.
//!
//! The sheet is `cargo test -p mdshared-ui propgrid_sheet -- --ignored`, which writes
//! `target/specimen/propgrid.png` and `propgrid-150.png`, light above dark.

use crate::gfx::{Face, Line, Painter, Rect, Wrap};
use crate::keys::{KeyName, Mods};
use crate::layout::{Flex, Item};
use crate::seltext::{self, Action, SelectableText};
use crate::theme::Palette;

/// The text size of labels, values and headings, in logical px.
pub const TEXT: f32 = 13.0;
/// The space between the label column and the value column.
pub const COLUMN_GAP: f32 = 16.0;
/// The space between two rows.
pub const ROW_GAP: f32 = 6.0;
/// The space above a heading that follows other rows, and below every heading.
pub const HEADING_GAP: f32 = 12.0;
/// The most of the grid's width the label column takes, so a very long label cannot push the
/// values out; a label wider than that is elided.
pub const MAX_LABEL_SHARE: f32 = 0.45;

/// What a value too long for its column does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Overflow {
    /// Wraps onto more lines, breaking inside a long word (a path) when it must; the row grows.
    #[default]
    Wrap,
    /// Stays on one line, cut with an ellipsis; a press selects the whole value.
    Ellipsis,
}

#[derive(Clone, Debug, PartialEq)]
struct Entry {
    heading: bool,
    label: String,
    value: SelectableText,
}

/// The rows and headings of a grid, and which value has the selection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PropGrid {
    entries: Vec<Entry>,
    overflow: Overflow,
    active: Option<usize>,
    /// A fixed label column's width and the gap after it, when set.
    columns: Option<(f32, f32)>,
    /// The distance from one row's top to the next row's, when set.
    pitch: Option<f32>,
}

/// Where one entry of the grid is. For a heading `label` is the heading's line across the
/// grid and `value` is empty.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// The entry's index in the grid.
    pub entry: usize,
    /// The whole row, the band a press anywhere in hits the row.
    pub row: Rect,
    /// The label's cell, or the heading's line.
    pub label: Rect,
    /// The value's cell; its height is the value's height.
    pub value: Rect,
}

/// Where every entry of a grid is, from [`PropGrid::layout`] or [`measure`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// The width of the label column.
    pub label_w: f32,
    /// The height of the whole grid, from the top of the first row to the bottom of the last.
    pub height: f32,
    /// One place per entry, in order.
    pub places: Vec<Place>,
}

impl Layout {
    /// The entry whose row band contains `(x, y)`, heading or not; `None` outside every row,
    /// in a gap between rows, and for NaN.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.places
            .iter()
            .find(|p| p.row.contains(x, y))
            .map(|p| p.entry)
    }

    /// The place of `entry`, found by its [`Place::entry`] (so a caller may drop places it
    /// does not show), or `None` when there is none.
    pub fn place(&self, entry: usize) -> Option<&Place> {
        self.places.iter().find(|p| p.entry == entry)
    }
}

fn finite(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

impl PropGrid {
    /// An empty grid whose values wrap.
    pub fn new() -> PropGrid {
        PropGrid::default()
    }

    /// The grid with long values handled by `overflow`.
    pub fn with_overflow(mut self, overflow: Overflow) -> PropGrid {
        self.overflow = overflow;
        self
    }

    /// A label column of a fixed `label_w` logical px and `gap` px between it and the value
    /// column, in place of a column as wide as the widest label with [`COLUMN_GAP`] after it
    /// (a file manager's property panel wants 96 and 12, so that its labels line up whatever
    /// the file). A label wider than the column is elided; the column is never wider than the
    /// grid. A width or gap that is negative or not a number is 0.
    pub fn with_columns(mut self, label_w: f32, gap: f32) -> PropGrid {
        self.columns = Some((finite(label_w), finite(gap)));
        self
    }

    /// The fixed label column's width and gap from [`with_columns`](Self::with_columns), or
    /// `None` for the column that follows the labels.
    pub fn columns(&self) -> Option<(f32, f32)> {
        self.columns
    }

    /// Rows `pitch` logical px apart, top to top, in place of [`ROW_GAP`] between them: the gap
    /// is the pitch less one line of text (never below 0), so a one-line row is exactly `pitch`
    /// from the next and a row of wrapped lines keeps the same gap below it. A pitch that is
    /// negative or not a number is 0.
    pub fn with_row_pitch(mut self, pitch: f32) -> PropGrid {
        self.pitch = Some(finite(pitch));
        self
    }

    /// The pitch from [`with_row_pitch`](Self::with_row_pitch), or `None` for [`ROW_GAP`].
    pub fn row_pitch(&self) -> Option<f32> {
        self.pitch
    }

    /// What a long value does.
    pub fn overflow(&self) -> Overflow {
        self.overflow
    }

    /// Adds a heading for the rows that follow, and returns its index.
    pub fn heading(&mut self, text: &str) -> usize {
        self.push(true, text, "")
    }

    /// Adds a row of `label` and `value`, and returns its index.
    pub fn row(&mut self, label: &str, value: &str) -> usize {
        self.push(false, label, value)
    }

    fn push(&mut self, heading: bool, label: &str, value: &str) -> usize {
        let mut text = SelectableText::new().with_wrap(Wrap::Anywhere);
        text.set_text(value);
        self.entries.push(Entry {
            heading,
            label: label.to_string(),
            value: text,
        });
        self.entries.len() - 1
    }

    /// The number of entries, headings included.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the grid has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether `entry` is a heading; `false` past the end.
    pub fn is_heading(&self, entry: usize) -> bool {
        self.entries.get(entry).is_some_and(|e| e.heading)
    }

    /// The label of a row or the text of a heading; empty past the end.
    pub fn label(&self, entry: usize) -> &str {
        self.entries.get(entry).map_or("", |e| e.label.as_str())
    }

    /// The value of a row; empty for a heading and past the end.
    pub fn value(&self, entry: usize) -> &str {
        self.entries.get(entry).map_or("", |e| e.value.text())
    }

    /// Replaces the value of a row, dropping its selection. A heading or an index past the end
    /// is left alone.
    pub fn set_value(&mut self, entry: usize, value: &str) {
        if let Some(e) = self.entries.get_mut(entry).filter(|e| !e.heading) {
            e.value.set_text(value);
        }
    }

    /// The value's model of a row, for a caller that reads its selection or caret; `None` for a
    /// heading and past the end.
    pub fn text(&self, entry: usize) -> Option<&SelectableText> {
        self.entries
            .get(entry)
            .filter(|e| !e.heading)
            .map(|e| &e.value)
    }

    /// Gives a row's value its wrapped lines again ([`value_lines`]) after a resize, so its keys
    /// move over the new wrapping. A heading or an index past the end is left alone.
    pub fn set_lines(&mut self, entry: usize, lines: &[Line]) {
        if let Some(e) = self.entries.get_mut(entry).filter(|e| !e.heading) {
            e.value.set_lines(lines);
        }
    }

    /// The row the last press went to, whose value takes the keys; `None` before any.
    pub fn active(&self) -> Option<usize> {
        self.active
    }

    /// The selected part of the active value; empty when nothing is selected.
    pub fn selected_text(&self) -> &str {
        self.active
            .and_then(|i| self.entries.get(i))
            .map_or("", |e| e.value.selected_text())
    }

    /// Drops the selection and the active row.
    pub fn clear_selection(&mut self) {
        if let Some(e) = self.active.and_then(|i| self.entries.get_mut(i)) {
            e.value.clear_selection();
        }
        self.active = None;
    }

    /// Places the entries in a grid whose top left is `(x, y)` and that is `width` wide, from
    /// numbers alone. `label_widths` holds the measured width of each entry's label (a heading's
    /// is ignored; a missing, negative or NaN width counts as zero); `line_h` is the height of
    /// one line of text; `value_h(entry, w)` is the height of a row's value wrapped at `w`, asked
    /// only when the values wrap (an ellipsized value is one line). A row is as tall as its
    /// value, and never less than one line.
    ///
    /// The label column is the widest label, but no more than [`MAX_LABEL_SHARE`] of `width`
    /// (or the fixed column of [`with_columns`](Self::with_columns), and the rows' gap that of
    /// [`with_row_pitch`](Self::with_row_pitch), when set).
    /// A zero, negative, infinite or NaN width gives zero-width cells, never a panic.
    pub fn layout(
        &self,
        x: f32,
        y: f32,
        width: f32,
        label_widths: &[f32],
        line_h: f32,
        mut value_h: impl FnMut(usize, f32) -> f32,
    ) -> Layout {
        let (x, y, width, line_h) = (finite_pos(x), finite_pos(y), finite(width), finite(line_h));
        let widest = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.heading)
            .map(|(i, _)| finite(label_widths.get(i).copied().unwrap_or(0.0)))
            .fold(0.0, f32::max);
        let (label_w, gap) = match self.columns {
            Some((w, gap)) => (w.min(width), gap),
            None => (widest.min(width * MAX_LABEL_SHARE).ceil(), COLUMN_GAP),
        };
        let row_gap = self
            .pitch
            .map_or(ROW_GAP, |pitch| (pitch - line_h).max(0.0));
        let columns = Flex::row().gap(gap);
        let items = [Item::fixed(label_w), Item::flex(1.0)];
        let mut places = Vec::with_capacity(self.entries.len());
        let mut top = y;
        for (i, e) in self.entries.iter().enumerate() {
            if e.heading {
                if i > 0 {
                    top += (HEADING_GAP - row_gap).max(0.0);
                }
                let line = Rect::new(x, top, width, line_h);
                places.push(Place {
                    entry: i,
                    row: line,
                    label: line,
                    value: Rect::new(x, top, 0.0, 0.0),
                });
                top += line_h + HEADING_GAP;
                continue;
            }
            let cells = columns.layout(Rect::new(x, top, width, line_h), &items);
            let (label, value) = (cells[0], cells[1]);
            let h = match self.overflow {
                Overflow::Wrap => finite(value_h(i, value.w)).max(line_h),
                Overflow::Ellipsis => line_h,
            };
            places.push(Place {
                entry: i,
                row: Rect::new(x, top, width, h),
                label: Rect::new(label.x, top, label.w, line_h),
                value: Rect::new(value.x, top, value.w, h),
            });
            top += h + row_gap;
        }
        let height = places.last().map_or(0.0, |p| p.row.bottom() - y);
        Layout {
            label_w,
            height,
            places,
        }
    }

    /// A pointer press at `(x, y)`. `lines` are the [`value_lines`] of the row
    /// [`Layout::hit`] gives for the same point (ignored when the values are ellipsized or the
    /// press is on a label). A press on a value goes to its [`SelectableText`] with `mods` and
    /// `clicks`; a press anywhere else in the row's band (the label, the gap, the label column
    /// beside a tall value) or on an ellipsized value selects the whole value. The
    /// selection of any other value is dropped. A press outside every row, or on a heading,
    /// drops the selection and returns `false`; otherwise `true`.
    pub fn press(
        &mut self,
        layout: &Layout,
        lines: &[Line],
        x: f32,
        y: f32,
        mods: Mods,
        clicks: u8,
    ) -> bool {
        let hit = layout
            .hit(x, y)
            .filter(|&i| !self.is_heading(i) && i < self.entries.len());
        if hit != self.active {
            if let Some(e) = self.active.and_then(|i| self.entries.get_mut(i)) {
                e.value.release();
            }
            self.clear_selection();
        }
        let Some(i) = hit else {
            return false;
        };
        let Some(&place) = layout.place(i) else {
            return false;
        };
        self.active = Some(i);
        let whole = self.overflow == Overflow::Ellipsis || !place.value.contains(x, y);
        let value = &mut self.entries[i].value;
        if whole {
            value.set_lines(lines);
            value.select_all();
        } else {
            value.press(lines, x - place.value.x, y - place.value.y, mods, clicks);
        }
        true
    }

    /// A pointer drag to `(x, y)` with the active row's [`value_lines`]: extends the selection
    /// a press on a value started. Does nothing without one, and when values are ellipsized.
    pub fn drag(&mut self, layout: &Layout, lines: &[Line], x: f32, y: f32) {
        if self.overflow == Overflow::Ellipsis {
            return;
        }
        let Some(i) = self.active else { return };
        let (Some(place), Some(e)) = (layout.place(i), self.entries.get_mut(i)) else {
            return;
        };
        e.value.drag(lines, x - place.value.x, y - place.value.y);
    }

    /// Ends the drag a press started.
    pub fn release(&mut self) {
        if let Some(e) = self.active.and_then(|i| self.entries.get_mut(i)) {
            e.value.release();
        }
    }

    /// A key for the grid while it has the keyboard, given to the active value (see
    /// [`SelectableText::key`]): Ctrl+C gives [`Action::Copy`] of its selection, Ctrl+A selects
    /// all of it, the arrows move its caret. With no active value every key is `None`.
    /// With ellipsized values only Ctrl+C and Ctrl+A are taken: the caret cannot be shown in a
    /// cut text, so the arrows would pick out a part no one sees.
    pub fn key(&mut self, key: &KeyName, mods: Mods) -> Option<Action> {
        let i = self.active?;
        if self.overflow == Overflow::Ellipsis
            && !(mods.ctrl && matches!(key, KeyName::Char('a' | 'c')))
        {
            return None;
        }
        self.entries.get_mut(i)?.value.key(key, mods)
    }
}

fn finite_pos(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

/// The height of one line of the grid's text.
pub fn line_height(p: &mut Painter) -> f32 {
    p.paragraph_height(Face::Ui, TEXT, 1000.0, "Ag")
}

/// Lays `grid` out at `(x, y)`, `width` wide, measuring its labels and values with the
/// painter's fonts: [`PropGrid::layout`] with what it needs. Labels are in [`Face::Ui`] and
/// values wrap as [`draw`] draws them.
pub fn measure(
    p: &mut Painter,
    pal: &Palette,
    grid: &PropGrid,
    x: f32,
    y: f32,
    width: f32,
) -> Layout {
    let widths: Vec<f32> = grid
        .entries
        .iter()
        .map(|e| {
            if e.heading {
                0.0
            } else {
                p.measure(Face::Ui, TEXT, &e.label)
            }
        })
        .collect();
    let line_h = line_height(p);
    grid.layout(x, y, width, &widths, line_h, |i, w| {
        seltext::lines(p, pal, w, Face::Ui, TEXT, &grid.entries[i].value)
            .last()
            .map_or(0.0, |l| l.y + l.height)
    })
}

/// The wrapped lines of a row's value as [`draw`] draws them, for [`PropGrid::press`] and
/// [`PropGrid::drag`]. Empty for a heading, an entry past the end, and ellipsized values.
pub fn value_lines(
    p: &mut Painter,
    pal: &Palette,
    grid: &PropGrid,
    layout: &Layout,
    entry: usize,
) -> Vec<Line> {
    if grid.overflow == Overflow::Ellipsis {
        return Vec::new();
    }
    match (grid.text(entry), layout.place(entry)) {
        (Some(text), Some(place)) => seltext::lines(p, pal, place.value.w, Face::Ui, TEXT, text),
        _ => Vec::new(),
    }
}

/// Draws the grid as `layout` places it: headings in [`Face::Semibold`] with a rule under them,
/// labels in `pal.muted`, values in `pal.text`. The active value's selection shows only while
/// `focused` (the grid has the keyboard). An ellipsized value whose whole text is selected is
/// highlighted across the drawn text. A layout of another grid draws only the entries both
/// have.
pub fn draw(p: &mut Painter, pal: &Palette, grid: &PropGrid, layout: &Layout, focused: bool) {
    let px = 1.0 / p.scale.max(1.0);
    for place in &layout.places {
        let Some(e) = grid.entries.get(place.entry) else {
            continue;
        };
        let r = place.label;
        if e.heading {
            p.text(Face::Semibold, TEXT, r.x, r.cy(), &e.label, pal.text, r.w);
            p.fill(
                Rect::new(r.x, r.bottom() + HEADING_GAP / 2.0 - px, r.w, px),
                pal.line,
            );
            continue;
        }
        let label = e.label.lines().next().unwrap_or("");
        p.text(Face::Ui, TEXT, r.x, r.cy(), label, pal.muted, r.w);
        let v = place.value;
        let shows = focused && grid.active == Some(place.entry);
        match grid.overflow {
            Overflow::Wrap => seltext::draw(p, pal, v, Face::Ui, TEXT, &e.value, shows),
            Overflow::Ellipsis => {
                let first = e.value.text().lines().next().unwrap_or("");
                let text = p.elide(Face::Ui, TEXT, first, v.w);
                if shows && e.value.has_selection() {
                    let w = p.measure(Face::Ui, TEXT, &text).min(v.w);
                    p.fill_a(Rect::new(v.x, v.y, w, v.h), pal.selection, 0.35);
                }
                p.text(Face::Ui, TEXT, v.x, v.cy(), &text, pal.text, v.w);
            }
        }
    }
}

#[cfg(test)]
#[path = "propgrid_tests.rs"]
mod tests;

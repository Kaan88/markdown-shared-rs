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
//! # Link values
//!
//! A row can be marked as a link ([`PropGrid::set_link`], [`PropGrid::link_row`]): a sender's
//! address, a URL, "3 attachments". Its value is then drawn as [`link::draw_link`] draws a link,
//! in `pal.accent` with an underline while the pointer is over it (and while a press that began
//! on it is held, with the accent mixed a little towards the text colour, as a pressed link is),
//! and it can be activated. Rows are not links unless marked, and a grid with none draws and
//! behaves exactly as before.
//!
//! The grid does not open anything; the caller learns of an activation by asking. The pointer
//! is told to [`PropGrid::hover`] on every move (it says whether to redraw), and
//! [`PropGrid::link_at`] says whether to show [`link::cursor`]. A press and a release on the
//! same link value, with no selection dragged out between them, is a click, and so is Enter or
//! Space on the active link row; either way [`PropGrid::take_link_click`] then gives the row
//! once. [`PropGrid::key`] still returns only an [`Action`], so a key that activates a link
//! returns `None` and the caller asks `take_link_click` after every key. Selecting by dragging
//! across a link value still works; it is not a click. A double or triple click, or a press with
//! Shift held, selects as for any value and arms no click. The grid has no accessible nodes
//! of its own, so a caller that builds them reads the flag from [`PropGrid::is_link`] (role
//! hyperlink, `a11y::link`).
//!
//! # Row parts
//!
//! A row can carry three more parts, each opt in and each off for every row until set (a contact
//! card: a mail icon, "Email", the address, "work", a copy button):
//!
//! - a **lead icon** ([`PropGrid::set_lead_icon`]): a [`LEAD_ICON`] px glyph, muted, in front of
//!   the label. The label column is [`LEAD_W`] wider for a row that has one when the column
//!   follows the labels; with a fixed column ([`PropGrid::with_columns`]) the label gives up
//!   that much of the column's width, so the values still line up.
//! - a **note** ([`PropGrid::set_note`]): a short muted text at the right end of the row, right
//!   aligned, first line only. It is as wide as its text, but at most [`NOTE_SHARE`] of the value
//!   column, and elided past that.
//! - a **trailing button** ([`PropGrid::set_button`]): a small
//!   [`icon_button`](crate::controls::icon_button) ([`BUTTON_SIZE`] px square, centred on the
//!   row's first line, at the row's right edge) with a name that is its tooltip and its
//!   accessible name.
//!
//! The parts are carved out of the right of the value column, so **the value gives way first**:
//! its cell is narrower by the note and the button (and a gap before each), wraps or is elided
//! at that width, and may be left with no width at all in a grid too narrow for everything. The
//! note is capped as above and so never reaches into the value; when even the button does not
//! fit in what the value left, the parts shrink to what there is (the note first). The parts
//! never overlap the value, each other or the label. [`PropGrid::parts`] gives their rectangles.
//!
//! The button follows the link's way of reporting: [`PropGrid::hover`] tracks the pointer
//! ([`PropGrid::button_at`] answers for the cursor, the hand of [`link::cursor`]), a press on it
//! and a release on it is a press of the button, and [`PropGrid::take_button_press`] gives the
//! row once. A press on the button does not move the selection, so a copy button leaves the
//! selected value alone. Enter or Space on the active row presses its button when the row is not
//! a link (a link row keeps them for the link), and Ctrl+Enter presses it on any row; either way
//! the key returns `None` and the caller asks `take_button_press` after every key. The button has
//! no focus ring of its own: the grid is one Tab stop and the keys go to the active row. The
//! tooltip is [`PropGrid::button_over`]; the grid has no accessible nodes, so a caller reads the
//! name from [`PropGrid::button_name`] (role button, `a11y::button`).
//!
//! A grid with no row parts is laid out, drawn and handled as before, pixel for pixel.
//!
//! Deliberately not here: editing a value (a settings form is `settings::pages`), sorting or
//! collapsing groups, scrolling (put the grid in a `scrollarea`), a selection across several
//! values, icons or controls in a value cell, and keyboard moves between rows; the grid is one
//! Tab stop of the caller's `focus`.
//!
//! The sheet is `cargo test -p mdshared-ui propgrid_sheet -- --ignored`, which writes
//! `target/specimen/propgrid.png` and `propgrid-150.png`, light above dark; the link values' is
//! `propgrid_link_sheet`, which writes `propgrid-link.png` and `propgrid-link-150.png`.

use crate::controls::button::{self, Look};
use crate::controls::icon_button::{self, IconButton};
use crate::gfx::{Face, Line, Painter, Rect, Rgb, Wrap, mix};
use crate::keys::{KeyName, Mods};
use crate::layout::{Flex, Item};
use crate::link;
use crate::seltext::{self, Action, SelectableText};
use crate::theme::Palette;
use crate::tooltip::Over;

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

/// The side of a lead icon's glyph, in logical px.
pub const LEAD_ICON: f32 = 16.0;
/// The room a lead icon takes before the label: the glyph and the gap after it.
pub const LEAD_W: f32 = 24.0;
/// The side of a trailing button, in logical px (smaller than the toolbar's
/// [`icon_button::SIZE`]; a row is a line of text high).
pub const BUTTON_SIZE: f32 = 20.0;
/// The space between the value, a note and a trailing button.
pub const PART_GAP: f32 = 8.0;
/// The most of the value column a note takes (before the value gives way); longer is elided.
pub const NOTE_SHARE: f32 = 0.4;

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
    /// The value is drawn and answers as a link.
    link: bool,
    /// The glyph before the label, if any.
    lead: Option<&'static str>,
    /// The muted text at the row's right, empty for none.
    note: String,
    /// The trailing button, if any.
    button: Option<IconButton>,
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
    /// The link row the pointer is over, from [`PropGrid::hover`].
    hover: Option<usize>,
    /// The link row a press began on and that may still become a click.
    armed: Option<usize>,
    /// A click or an activating key not yet taken by [`PropGrid::take_link_click`].
    clicked: Option<usize>,
    /// The row whose trailing button the pointer is over.
    btn_hover: Option<usize>,
    /// The row whose trailing button a press began on and that may still become a press.
    btn_armed: Option<usize>,
    /// A button press not yet taken by [`PropGrid::take_button_press`].
    btn_pressed: Option<usize>,
}

/// The rectangles of a row's parts, from [`PropGrid::parts`]. Each is `None` for a part the row
/// does not have.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RowParts {
    /// The lead icon's square ([`LEAD_ICON`] on each side).
    pub lead: Option<Rect>,
    /// The note's cell: the note is drawn right aligned in it and elided to its width.
    pub note: Option<Rect>,
    /// The trailing button's square.
    pub button: Option<Rect>,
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
            link: false,
            lead: None,
            note: String::new(),
            button: None,
        });
        self.entries.len() - 1
    }

    /// Adds a row of `label` and `value` whose value is a link, and returns its index: `row`
    /// followed by `set_link(index, true)`.
    pub fn link_row(&mut self, label: &str, value: &str) -> usize {
        let i = self.push(false, label, value);
        self.entries[i].link = true;
        i
    }

    /// The grid with row `entry`'s link flag set to `on`: [`set_link`](Self::set_link) as a
    /// builder.
    pub fn with_link(mut self, entry: usize, on: bool) -> PropGrid {
        self.set_link(entry, on);
        self
    }

    /// Makes row `entry`'s value a link (drawn in the accent, underlined under the pointer,
    /// activated by a click or Enter) or an ordinary value again. A heading or an index past the
    /// end is left alone. Switching a row off drops its hover and any click begun on it or
    /// waiting to be taken. [`set_value`](Self::set_value) keeps the flag: a link whose text
    /// changes is still a link.
    pub fn set_link(&mut self, entry: usize, on: bool) {
        let Some(e) = self.entries.get_mut(entry).filter(|e| !e.heading) else {
            return;
        };
        e.link = on;
        if !on {
            for slot in [&mut self.hover, &mut self.armed, &mut self.clicked] {
                if *slot == Some(entry) {
                    *slot = None;
                }
            }
        }
    }

    /// Whether row `entry`'s value is a link; `false` for a heading and past the end.
    pub fn is_link(&self, entry: usize) -> bool {
        self.entries.get(entry).is_some_and(|e| e.link)
    }

    /// The link row whose value cell contains `(x, y)`, for the cursor ([`link::cursor`]) and
    /// for the caller's own hit test; `None` over anything else, a link row's label included,
    /// and for NaN. As with [`link::hit`] the whole cell answers, not the text's own pixels. A
    /// row with an empty value is no target.
    pub fn link_at(&self, layout: &Layout, x: f32, y: f32) -> Option<usize> {
        let i = layout.hit(x, y)?;
        let e = self.entries.get(i)?;
        if !e.link || e.value.text().is_empty() {
            return None;
        }
        layout.place(i)?.value.contains(x, y).then_some(i)
    }

    /// Tells the grid the pointer is at `(x, y)`: the link under it, if any, is the one drawn
    /// underlined. Returns `true` when that changed, so the caller redraws only then. Call it on
    /// every pointer move; a point over no link (or NaN) clears the hover.
    pub fn hover(&mut self, layout: &Layout, x: f32, y: f32) -> bool {
        let at = self.link_at(layout, x, y);
        let mut changed = std::mem::replace(&mut self.hover, at) != at;
        let on = self.button_at(layout, x, y);
        changed |= std::mem::replace(&mut self.btn_hover, on) != on;
        if self.btn_armed.is_some() && self.btn_armed != on {
            self.btn_armed = None;
            changed = true;
        }
        changed
    }

    /// The pointer left the grid: drops the hover and returns whether that changed anything.
    pub fn clear_hover(&mut self) -> bool {
        let a = self.hover.take().is_some();
        let b = self.btn_hover.take().is_some();
        let c = self.btn_armed.take().is_some();
        a | b | c
    }

    /// The link click or activating key waiting, once: `Some(row)` the first time after a click
    /// or a key, `None` after, and `None` when there is none. Ask after every
    /// [`release`](Self::release) and every [`key`](Self::key).
    pub fn take_link_click(&mut self) -> Option<usize> {
        self.clicked.take()
    }

    /// Row `entry` with a lead icon: [`set_lead_icon`](Self::set_lead_icon) as a builder.
    pub fn with_lead_icon(mut self, entry: usize, icon: &'static str) -> PropGrid {
        self.set_lead_icon(entry, Some(icon));
        self
    }

    /// Gives row `entry` a muted lead icon (`Some`, a path from [`crate::glyph`] or the
    /// caller's own) before its label, or takes it away (`None`). A heading or an index past the
    /// end is left alone. Lay the grid out again after a change.
    pub fn set_lead_icon(&mut self, entry: usize, icon: Option<&'static str>) {
        if let Some(e) = self.entries.get_mut(entry).filter(|e| !e.heading) {
            e.lead = icon;
        }
    }

    /// The lead icon of row `entry`; `None` for none, a heading and past the end.
    pub fn lead_icon(&self, entry: usize) -> Option<&'static str> {
        self.entries.get(entry).and_then(|e| e.lead)
    }

    /// Row `entry` with a note: [`set_note`](Self::set_note) as a builder.
    pub fn with_note(mut self, entry: usize, note: &str) -> PropGrid {
        self.set_note(entry, note);
        self
    }

    /// Gives row `entry` a short muted note at the row's right ("work"); empty text takes it
    /// away. Only the first line is shown. A heading or an index past the end is left alone.
    /// Lay the grid out again after a change.
    pub fn set_note(&mut self, entry: usize, note: &str) {
        if let Some(e) = self.entries.get_mut(entry).filter(|e| !e.heading) {
            e.note = note.to_string();
        }
    }

    /// The note of row `entry`; empty for none, a heading and past the end.
    pub fn note(&self, entry: usize) -> &str {
        self.entries.get(entry).map_or("", |e| e.note.as_str())
    }

    /// Row `entry` with a trailing button: [`set_button`](Self::set_button) as a builder.
    pub fn with_button(mut self, entry: usize, button: IconButton) -> PropGrid {
        self.set_button(entry, Some(button));
        self
    }

    /// Gives row `entry` a trailing icon button (`Some`; its name is the tooltip and the
    /// accessible name) or takes it away (`None`, which also drops its hover and any press begun
    /// on it or waiting to be taken). A heading or an index past the end is left alone. Lay the
    /// grid out again after a change.
    pub fn set_button(&mut self, entry: usize, button: Option<IconButton>) {
        let Some(e) = self.entries.get_mut(entry).filter(|e| !e.heading) else {
            return;
        };
        let off = button.is_none();
        e.button = button;
        if off {
            for slot in [
                &mut self.btn_hover,
                &mut self.btn_armed,
                &mut self.btn_pressed,
            ] {
                if *slot == Some(entry) {
                    *slot = None;
                }
            }
        }
    }

    /// The name of row `entry`'s trailing button (its tooltip and its accessible name); `None`
    /// for a row without one.
    pub fn button_name(&self, entry: usize) -> Option<&str> {
        self.entries
            .get(entry)
            .and_then(|e| e.button.as_ref())
            .map(IconButton::name)
    }

    /// The rectangles of row `entry`'s parts in `layout`. A part the row lacks is `None`; so is
    /// everything for a heading and an entry `layout` does not hold. See the module's "Row parts"
    /// for who gives way.
    pub fn parts(&self, layout: &Layout, entry: usize) -> RowParts {
        let (Some(e), Some(&place)) = (self.entries.get(entry), layout.place(entry)) else {
            return RowParts::default();
        };
        if e.heading {
            return RowParts::default();
        }
        let line = place.label;
        let mut out = RowParts::default();
        if e.lead.is_some() {
            out.lead = Some(Rect::new(
                line.x - LEAD_W,
                line.cy() - LEAD_ICON / 2.0,
                LEAD_ICON,
                LEAD_ICON,
            ));
        }
        let end = place.row.right();
        // In a grid narrower than its columns the value cell can start past the row's end.
        let v_end = place.value.right().min(end);
        let mut right = end;
        if e.button.is_some() {
            let w = BUTTON_SIZE.min((end - v_end).max(0.0));
            let x = end - w;
            out.button = Some(Rect::new(x, line.cy() - BUTTON_SIZE / 2.0, w, BUTTON_SIZE));
            right = (x - PART_GAP).max(v_end);
        }
        if has_note(e) {
            let x = (v_end + PART_GAP).min(right);
            out.note = Some(Rect::new(x, line.y, (right - x).max(0.0), line.h));
        }
        out
    }

    /// The row whose trailing button contains `(x, y)`, for the cursor (the hand of
    /// [`link::cursor`]) and the caller's own hit test; `None` anywhere else and for NaN.
    pub fn button_at(&self, layout: &Layout, x: f32, y: f32) -> Option<usize> {
        layout
            .places
            .iter()
            .filter(|p| {
                self.entries
                    .get(p.entry)
                    .is_some_and(|e| e.button.is_some())
            })
            .find(|p| {
                self.parts(layout, p.entry)
                    .button
                    .is_some_and(|b| b.w > 0.0 && b.contains(x, y))
            })
            .map(|p| p.entry)
    }

    /// The tooltip for row `entry`'s trailing button while the pointer rests on it: `key` is the
    /// caller's, the text is the button's name and the anchor its square, as
    /// [`IconButton::over`] builds it. `None` for a row without a button.
    pub fn button_over<K>(&self, layout: &Layout, entry: usize, key: K) -> Option<Over<K>> {
        let b = self.entries.get(entry)?.button.as_ref()?;
        Some(b.over(key, self.parts(layout, entry).button?))
    }

    /// The button press waiting, once: `Some(row)` the first time after a click on a trailing
    /// button or an activating key, `None` after, and `None` when there is none. Ask after every
    /// [`release`](Self::release) and every [`key`](Self::key).
    pub fn take_button_press(&mut self) -> Option<usize> {
        self.btn_pressed.take()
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

    /// Replaces the value of a row, dropping its selection (and a click begun on it, or waiting to be
    /// taken: it was a click on the old text). The row
    /// keeps its link flag. A heading or an index past the end is left alone.
    pub fn set_value(&mut self, entry: usize, value: &str) {
        if let Some(e) = self.entries.get_mut(entry).filter(|e| !e.heading) {
            e.value.set_text(value);
            for slot in [&mut self.armed, &mut self.clicked] {
                if *slot == Some(entry) {
                    *slot = None;
                }
            }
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
        value_h: impl FnMut(usize, f32) -> f32,
    ) -> Layout {
        self.layout_parts(x, y, width, label_widths, &[], line_h, value_h)
    }

    /// [`layout`](Self::layout) for a grid with row parts (see the module's "Row parts"):
    /// `note_widths` holds the measured width of each row's note (a missing, negative or NaN width
    /// counts as zero; a row with no note ignores it). A lead icon widens the label column by
    /// [`LEAD_W`] (a fixed column keeps its width) and moves the label's cell right by as much; a
    /// note and a button narrow the value's cell (the value gives way first), and `value_h` is
    /// asked at that narrower width. With no row parts it is `layout`, whatever `note_widths`
    /// holds.
    #[allow(clippy::too_many_arguments)]
    pub fn layout_parts(
        &self,
        x: f32,
        y: f32,
        width: f32,
        label_widths: &[f32],
        note_widths: &[f32],
        line_h: f32,
        mut value_h: impl FnMut(usize, f32) -> f32,
    ) -> Layout {
        let (x, y, width, line_h) = (finite_pos(x), finite_pos(y), finite(width), finite(line_h));
        let widest = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.heading)
            .map(|(i, e)| {
                let lead = if e.lead.is_some() { LEAD_W } else { 0.0 };
                finite(label_widths.get(i).copied().unwrap_or(0.0)) + lead
            })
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
            let (mut label, mut value) = (cells[0], cells[1]);
            if e.lead.is_some() {
                let lead = LEAD_W.min(label.w);
                label.x += lead;
                label.w -= lead;
            }
            let note_w = if has_note(e) {
                finite(note_widths.get(i).copied().unwrap_or(0.0)).min(value.w * NOTE_SHARE)
            } else {
                0.0
            };
            let mut reserve = 0.0;
            if has_note(e) {
                reserve += PART_GAP + note_w.ceil();
            }
            if e.button.is_some() {
                reserve += PART_GAP + BUTTON_SIZE;
            }
            value.w -= reserve.min(value.w);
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
        self.armed = None;
        self.btn_armed = None;
        if let Some(i) = self.button_at(layout, x, y) {
            // A press on a trailing button leaves the selection as it is.
            self.btn_armed = Some(i);
            return true;
        }
        let link = self.link_at(layout, x, y);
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
        if link == Some(i) && clicks == 1 && !mods.shift {
            self.armed = Some(i);
        }
        true
    }

    /// A pointer drag to `(x, y)` with the active row's [`value_lines`]: extends the selection
    /// a press on a value started. Does nothing without one, and when values are ellipsized.
    ///
    /// A drag that leaves a link value, or that leaves some of it selected, is no longer a
    /// click: the release after it reports nothing.
    pub fn drag(&mut self, layout: &Layout, lines: &[Line], x: f32, y: f32) {
        if self.btn_armed.is_some() {
            if self.btn_armed != self.button_at(layout, x, y) {
                self.btn_armed = None;
            }
            return;
        }
        if self.armed.is_some() && self.armed != self.link_at(layout, x, y) {
            self.armed = None;
        }
        if self.overflow == Overflow::Ellipsis {
            return;
        }
        let Some(i) = self.active else { return };
        let (Some(place), Some(e)) = (layout.place(i), self.entries.get_mut(i)) else {
            return;
        };
        e.value.drag(lines, x - place.value.x, y - place.value.y);
        if e.value.has_selection() && self.armed == Some(i) {
            self.armed = None;
        }
    }

    /// Ends the drag a press started. When the press was on a link value and the pointer has
    /// not been dragged off it or a selection out of it, that is a click:
    /// [`take_link_click`](Self::take_link_click) gives the row.
    pub fn release(&mut self) {
        if let Some(i) = self.btn_armed.take() {
            self.btn_pressed = Some(i);
            return;
        }
        if let Some(i) = self.armed.take() {
            self.clicked = Some(i);
        }
        if let Some(e) = self.active.and_then(|i| self.entries.get_mut(i)) {
            e.value.release();
        }
    }

    /// A key for the grid while it has the keyboard, given to the active value (see
    /// [`SelectableText::key`]): Ctrl+C gives [`Action::Copy`] of its selection, Ctrl+A selects
    /// all of it, the arrows move its caret. With no active value every key is `None`.
    /// With ellipsized values only Ctrl+C and Ctrl+A are taken: the caret cannot be shown in a
    /// cut text, so the arrows would pick out a part no one sees.
    ///
    /// When the active row has a trailing button, Enter and Space press it (unless the row is a
    /// link) and Ctrl+Enter presses it on any row; the key returns `None` and
    /// [`take_button_press`](Self::take_button_press) gives the row.
    ///
    /// When the active row is a link with text, Enter and Space (see [`link::key`]) activate it: the key
    /// returns `None` and [`take_link_click`](Self::take_link_click) gives the row.
    pub fn key(&mut self, key: &KeyName, mods: Mods) -> Option<Action> {
        let i = self.active?;
        let has_button = self.entries.get(i).is_some_and(|e| e.button.is_some());
        if has_button {
            let ctrl_enter = mods.ctrl && !mods.alt && !mods.control && *key == KeyName::Enter;
            if ctrl_enter || (!self.is_link(i) && button::key(key, mods)) {
                self.btn_pressed = Some(i);
                return None;
            }
        }
        if self.is_link(i) && link::key(key, mods) {
            // As for a click ([`link_at`](Self::link_at)): a link with no text is nothing to
            // activate.
            if self
                .entries
                .get(i)
                .is_some_and(|e| !e.value.text().is_empty())
            {
                self.clicked = Some(i);
            }
            return None;
        }
        if self.overflow == Overflow::Ellipsis
            && !(mods.ctrl && matches!(key, KeyName::Char('a' | 'c')))
        {
            return None;
        }
        self.entries.get_mut(i)?.value.key(key, mods)
    }
}

/// Whether the row has a note to show.
fn has_note(e: &Entry) -> bool {
    !e.note.is_empty()
}

/// The first line of a note, the part that is shown and measured.
fn note_line(e: &Entry) -> &str {
    e.note.lines().next().unwrap_or("")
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
    let notes: Vec<f32> = grid
        .entries
        .iter()
        .map(|e| {
            if has_note(e) {
                p.measure(Face::Ui, TEXT, note_line(e))
            } else {
                0.0
            }
        })
        .collect();
    let line_h = line_height(p);
    grid.layout_parts(x, y, width, &widths, &notes, line_h, |i, w| {
        let pal = &ink(pal, grid.entries[i].link, false);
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
        (Some(text), Some(place)) => {
            let pal = &ink(pal, grid.is_link(entry), false);
            seltext::lines(p, pal, place.value.w, Face::Ui, TEXT, text)
        }
        _ => Vec::new(),
    }
}

/// The palette a value is shaped and drawn with: `pal` itself, or for a link a copy whose text
/// colour is the link's, the accent as [`link::draw_link`] has it (mixed towards the text
/// colour while `pressed`).
fn ink(pal: &Palette, is_link: bool, pressed: bool) -> Palette {
    let mut out = *pal;
    if is_link {
        out.text = if pressed {
            mix(pal.accent, pal.text, link::PRESS)
        } else {
            pal.accent
        };
    }
    out
}

/// Underlines the shown text of a link value: each wrapped line of `lines` in `area` (with
/// the paragraph's top left at `area`), without its line break.
fn underline_lines(p: &mut Painter, area: Rect, text: &str, lines: &[Line], c: Rgb) {
    let old = p.clip(area);
    for line in lines {
        let Some(piece) = text.get(line.range.clone()) else {
            continue;
        };
        let piece = piece.trim_end_matches(['\r', '\n']);
        let cy = area.y + line.y + line.height / 2.0;
        p.underline_range(Face::Ui, TEXT, area.x, cy, piece, 0..piece.len(), c);
    }
    p.restore(old);
}

/// Draws the grid as `layout` places it: headings in [`Face::Semibold`] with a rule under them,
/// labels in `pal.muted`, values in `pal.text`. The active value's selection shows only while
/// `focused` (the grid has the keyboard). An ellipsized value whose whole text is selected is
/// highlighted across the drawn text. A layout of another grid draws only the entries both
/// have.
///
/// A link row (see [`PropGrid::set_link`]) has its value in `pal.accent`, as [`link::draw_link`]
/// draws a link, underlined (every wrapped line, or the elided text) while the pointer is over
/// it ([`PropGrid::hover`]) or a press that began on it is held, and then in the accent mixed
/// towards the text colour. Nothing else about a link row differs, and a grid with no link
/// rows is drawn exactly as it always was.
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
            Overflow::Wrap => {
                let pressed = e.link && grid.armed == Some(place.entry);
                let pal = &ink(pal, e.link, pressed);
                seltext::draw(p, pal, v, Face::Ui, TEXT, &e.value, shows);
                if e.link && (pressed || grid.hover == Some(place.entry)) {
                    let lines = seltext::lines(p, pal, v.w, Face::Ui, TEXT, &e.value);
                    underline_lines(p, v, e.value.text(), &lines, pal.text);
                }
            }
            Overflow::Ellipsis => {
                let first = e.value.text().lines().next().unwrap_or("");
                let text = p.elide(Face::Ui, TEXT, first, v.w);
                if shows && e.value.has_selection() {
                    let w = p.measure(Face::Ui, TEXT, &text).min(v.w);
                    p.fill_a(Rect::new(v.x, v.y, w, v.h), pal.selection, 0.35);
                }
                if e.link {
                    let pressed = grid.armed == Some(place.entry);
                    let c = ink(pal, true, pressed).text;
                    p.text(Face::Ui, TEXT, v.x, v.cy(), &text, c, v.w);
                    if pressed || grid.hover == Some(place.entry) {
                        let old = p.clip(v);
                        let all = 0..text.len();
                        p.underline_range(Face::Ui, TEXT, v.x, v.cy(), &text, all, c);
                        p.restore(old);
                    }
                } else {
                    p.text(Face::Ui, TEXT, v.x, v.cy(), &text, pal.text, v.w);
                }
            }
        }
        draw_parts(p, pal, grid, layout, place.entry);
    }
}

/// Draws the row parts of `entry` (a row without any draws nothing here): the lead icon and the
/// note in `pal.muted`, the note right aligned and elided to its cell, and the button as
/// [`icon_button::draw`] draws it, hovered while the pointer is over it and pressed while a press
/// that began on it is held.
fn draw_parts(p: &mut Painter, pal: &Palette, grid: &PropGrid, layout: &Layout, entry: usize) {
    let Some(e) = grid.entries.get(entry) else {
        return;
    };
    let parts = grid.parts(layout, entry);
    if let (Some(glyph), Some(r)) = (e.lead, parts.lead) {
        p.icon(glyph, LEAD_ICON, r.cx(), r.cy(), pal.muted);
    }
    if let Some(r) = parts.note.filter(|r| r.w > 0.0) {
        let text = p.elide(Face::Ui, TEXT, note_line(e), r.w);
        let w = p.measure(Face::Ui, TEXT, &text).min(r.w);
        p.text(Face::Ui, TEXT, r.right() - w, r.cy(), &text, pal.muted, r.w);
    }
    if let (Some(b), Some(r)) = (&e.button, parts.button.filter(|r| r.w > 0.0)) {
        let hovered = grid.btn_hover == Some(entry);
        let look = Look {
            hovered,
            pressed: hovered && grid.btn_armed == Some(entry),
            ..Look::default()
        };
        icon_button::draw(p, pal, r, b.icon(), look);
    }
}

#[cfg(test)]
#[path = "propgrid_tests.rs"]
mod tests;

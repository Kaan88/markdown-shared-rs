//! The form drawn inline, as a page of an application's own window instead of a dialog
//! ([`Form::inline`]): the rows in a column of the width the caller asks for, at the left of the
//! rectangle given to [`Form::draw`], with no card, backdrop, title, Close button or footer, and
//! no height cap: the rectangle is the viewport and the column scrolls in it, its scrollbar at
//! the rectangle's right edge. An open dropdown is placed in the whole rectangle, so it may leave
//! the column.
//!
//! Each group ([`Row::Header`]) is drawn as its heading (14 px semibold, with an optional line of
//! 12 px muted description, [`Form::describe_group`]) above a card that holds its rows: the
//! palette's field colour on a light palette and its bar colour on a dark one, a 1 px edge in the
//! line colour, corners of [`INLINE_CARD_RADIUS`]. Groups are [`INLINE_GROUP_GAP`] apart, the heading
//! [`INLINE_HEADING_GAP`] above its card. A row has 9 px of room above and below and 14 at each side,
//! the label at 13.5 px and the help line at 11.5 px muted, a 1 px line between rows, and is at
//! least 34 px high (40 with a help line). A row marked with [`Form::show_as_child`] has its label
//! 30 px in, under the row it belongs to. Rows before the first heading are a card with no
//! heading.
//!
//! With [`Form::with_two_columns`], the given width covers both columns. The groups stay in
//! order, down the left and then down the right, and the columns scroll together. The form
//! measures the groups at the current column width, then breaks between the two groups that
//! leave the column heights closest. A narrow page uses the usual single column. Both columns
//! share one scroll offset: the taller column sets its range, so the shorter one scrolls out
//! of view before the taller one ends.
//!
//! Two columns are a little denser than the single column: groups 14 px apart instead of 16, a
//! gutter of 22 px between the columns, rows with 4 px of room above and below and at least 38
//! px high, headings at 13.5 px and their descriptions at 11.5 px, both 2 px further in. A
//! choice is drawn as segments only when they leave its label at least 120 px of the column
//! (a 420 px column takes segments up to 254 px wide), else as a drop-down. When the page has
//! room for two columns but fewer than two groups hold rows (a search that leaves one), the
//! rows keep one column's width and these sizes at the left of the page, so the cards do not
//! double in width while the user filters.
//!
//! Everything else is the form's: the same rows, keys, values and outcomes; only the geometry
//! and the drawing are the page's. Escape closes an open dropdown and is otherwise
//! [`Outcome::Unused`], a press outside the rectangle is nothing, and the keyboard's stops are
//! the controls alone: a page has nothing to close.
//!
//! The caller fills the page's background (the form draws none), and puts its own title above
//! the rectangle it passes.
//!
//! Deliberately not here:
//! - a hover fill on the rows (the page's cards have none; the controls show their own hover);
//! - the category list (an application with a page has its own list of pages);
//! - a page width chosen by the form: the caller's width is held to the rectangle;
//! - bottom padding: the caller's rectangle sets where the page ends;
//! - a scroll offset for each column: the columns scroll together;
//! - a split chosen by the caller: the form picks it from the heights it measures.

use super::{Form, Row};
use crate::gfx::{Face, Painter, Rect, Rgb};
use crate::theme::Palette as Colors;

/// The column's width when [`Form::inline`] is given one that is not a positive number.
pub const INLINE_COLUMN_W: f32 = 820.0;
/// The corners of a group's card.
pub const INLINE_CARD_RADIUS: f32 = 8.0;
/// The room between one group's card and the next group's heading.
pub const INLINE_GROUP_GAP: f32 = 16.0;
/// The room between a heading (or its description) and its card.
pub const INLINE_HEADING_GAP: f32 = 6.0;
/// How far a child row's label is from the card's inner edge ([`Form::show_as_child`]).
pub const INLINE_CHILD_INDENT: f32 = 30.0;
/// The room at each side of a row, inside its card.
pub const INLINE_ROW_PAD_X: f32 = 14.0;
/// The room above and below a row's label (or its control, if that is taller).
pub const INLINE_ROW_PAD_Y: f32 = 9.0;
/// The least available width for two inline columns (two 420 px columns and a 22 px gap).
pub const INLINE_TWO_COLUMNS_MIN_W: f32 = 862.0;

const COLUMN_GAP: f32 = 22.0;
const TWO_COLUMN_GROUP_GAP: f32 = 14.0;
const TWO_COLUMN_ROW_PAD_Y: f32 = 4.0;
const TWO_COLUMN_ROW_H: f32 = 38.0;
/// The least room a label keeps beside a segmented control in two columns.
const TWO_COLUMN_LABEL_ROOM: f32 = 120.0;
/// How much of a column a segmented control may not take in two columns: the card's edges
/// (2), the row's sides (2 * 14), the segments' frame (4), the gap after the label (12) and the
/// label's room. A 420 px column leaves 254 px of segments, a 510 px column the usual 330.
pub(super) const TWO_COLUMN_SEGMENTS_SPARE: f32 =
    2.0 + 2.0 * INLINE_ROW_PAD_X + 4.0 + 12.0 + TWO_COLUMN_LABEL_ROOM;

/// The line of the heading, and that of its description.
const HEADING_LINE: f32 = 19.0;
const DESCRIPTION_LINE: f32 = 18.0;
/// The label's line, and the label with its help line under it.
const LABEL_LINE: f32 = 18.0;
const LABEL_HELP_LINES: f32 = 34.0;

/// The fill of a group's card: the field colour on a light palette, the bar colour on a dark one
/// (the kit's `--card-fill`).
fn card_fill(pal: &Colors) -> Rgb {
    if pal.dark { pal.bar } else { pal.field }
}

impl Form {
    /// The fill of the cards: the style's [`card_fill`](super::Style::card_fill), else the
    /// kit's.
    pub(super) fn card_colour(&self, pal: &Colors) -> Rgb {
        self.style.card_fill.unwrap_or_else(|| card_fill(pal))
    }

    /// Makes this form a page drawn inline (see the [module](self)) in a column `column_w`
    /// logical px wide; [`INLINE_COLUMN_W`] when it is not a finite number above zero. The
    /// column is held to the rectangle given to [`draw`](Self::draw), so a narrow window gets a
    /// narrow column. A form not made inline is the dialog it has always been.
    pub fn inline(mut self, column_w: f32) -> Form {
        let w = if column_w.is_finite() && column_w > 0.0 {
            column_w
        } else {
            INLINE_COLUMN_W
        };
        self.inline = Some(w);
        self.laid = false;
        self
    }

    /// Fits an [inline form](Self::inline) into two equal columns. Pass the combined width
    /// including the 22 logical px gutter to `inline`. The viewport can reduce it on every layout.
    /// Below [`INLINE_TWO_COLUMNS_MIN_W`] the form uses its usual single column. With fewer than
    /// two groups containing rows on a page wide enough, the rows stand in the left column alone,
    /// at one column's width. Rows before the first heading count as a group.
    ///
    /// A group stays together. The split minimizes the difference in column heights, including
    /// the headings and the space between cards. On a tie the left column takes fewer groups.
    /// Both columns share one scroll offset, and Tab follows the order the rows were given in.
    /// This option has no effect on a dialog.
    pub fn with_two_columns(mut self) -> Self {
        self.inline_two_columns = true;
        self.laid = false;
        self
    }

    /// Whether the form is drawn inline ([`inline`](Self::inline)).
    pub fn is_inline(&self) -> bool {
        self.inline.is_some()
    }

    /// The first column of an inline form as last laid out, as tall as its viewport. This is
    /// the left column when there are two. Empty for a dialog.
    pub fn column_rect(&self) -> Rect {
        self.column
    }

    /// Both columns of an inline form as last laid out, each as tall as its viewport: the left
    /// one (the same as [`column_rect`](Self::column_rect)) and the right one, `None` when the
    /// rows were not split (a form without [`with_two_columns`](Self::with_two_columns), a page
    /// narrower than [`INLINE_TWO_COLUMNS_MIN_W`], fewer than two groups with rows). An
    /// application that clips or hit-tests by column uses this; [`body_rect`](Self::body_rect)
    /// is the whole viewport. Both empty for a dialog.
    pub fn column_rects(&self) -> (Rect, Option<Rect>) {
        let right = self.inline_split.map(|split| self.inline_column_of(split));
        (self.column, right)
    }

    /// One column's width when the next layout has two columns' room: an inline form with
    /// [`with_two_columns`](Self::with_two_columns) whose page (the last window given) is at
    /// least [`INLINE_TWO_COLUMNS_MIN_W`] wide. `None` otherwise.
    pub(super) fn two_column_w(&self) -> Option<f32> {
        let window = self.window;
        if !self.inline_two_columns || !window.w.is_finite() {
            return None;
        }
        let w = self.inline?.min(window.w);
        (w >= INLINE_TWO_COLUMNS_MIN_W).then(|| (w - COLUMN_GAP) / 2.0)
    }

    /// Gives the group headed `heading` ([`Row::Header`] with that text) a line of description
    /// under its heading, drawn only inline; an empty `text` takes it away. Kept by the heading's
    /// text through [`set_rows`](Self::set_rows). Returns whether the form has such a heading
    /// now.
    pub fn describe_group(&mut self, heading: &str, text: impl Into<String>) -> bool {
        let text = text.into();
        self.group_help.retain(|(h, _)| h != heading);
        if !text.is_empty() {
            self.group_help.push((heading.to_string(), text));
        }
        if self.inline.is_some() {
            self.laid = false;
        }
        self.rows
            .iter()
            .any(|r| matches!(r, Row::Header(h) if h == heading))
    }

    /// Draws the row `id` as a child of the row above it: its label [`INLINE_CHILD_INDENT`] in, drawn
    /// only inline. Kept by id through [`set_rows`](Self::set_rows). Returns whether the form
    /// has a row with that id now.
    pub fn show_as_child(&mut self, id: u32) -> bool {
        if !self.children.contains(&id) {
            self.children.push(id);
        }
        self.rows.iter().any(|r| r.id() == Some(id))
    }

    /// The (first) card of group `c` (the `c`th [`Row::Header`]; rows before the first heading
    /// are not a group here; a group cut by theme cards has a card before and after them) as last laid out, scrolling included. Empty for a dialog, a group with no
    /// rows, or no such group.
    pub fn group_rect(&self, c: usize) -> Rect {
        if self.inline.is_none() || !self.geometry_ready() {
            return Rect::default();
        }
        let Some(&h) = self.header_rows().get(c) else {
            return Rect::default();
        };
        self.inline_cards
            .iter()
            .find(|k| {
                k.0 > h
                    && !self.rows[h + 1..k.0]
                        .iter()
                        .any(|r| matches!(r, Row::Header(_)))
            })
            .map_or(Rect::default(), |k| self.card_rect(k))
    }

    fn card_rect(&self, k: &(usize, usize)) -> Rect {
        let (first, last) = *k;
        let top = self.offs[first].0 - 1.0;
        let bottom = self.offs[last].0 + self.offs[last].1 + 1.0;
        Rect::new(
            self.inline_column_of(first).x,
            self.body.y + top - self.scroll,
            self.column.w,
            bottom - top,
        )
    }

    pub(super) fn description(&self, i: usize) -> &str {
        match self.rows.get(i) {
            Some(Row::Header(h)) => self
                .group_help
                .iter()
                .find(|(k, _)| k == h)
                .map_or("", |(_, t)| t.as_str()),
            _ => "",
        }
    }

    pub(super) fn is_child(&self, i: usize) -> bool {
        self.rows
            .get(i)
            .and_then(Row::id)
            .is_some_and(|id| self.children.contains(&id))
    }

    /// Row `i`'s height on the page: its heading block, or its label and control with the room
    /// around them, at least the dialog's row height.
    fn inline_height(&self, i: usize, two_columns: bool) -> f32 {
        let row = &self.rows[i];
        if let Some(h) = self.picker_height(i) {
            return h;
        }
        if let Row::Header(_) = row {
            let d = if self.description(i).is_empty() {
                0.0
            } else {
                DESCRIPTION_LINE
            };
            return HEADING_LINE + d + INLINE_HEADING_GAP;
        }
        let help = !self.help_of(i).is_empty();
        let text = if help { LABEL_HELP_LINES } else { LABEL_LINE };
        // The style's sizes (K-set): a switch's height, the controls' height. A check box
        // keeps the switch's classic 20, as it always has.
        let control = match row {
            _ if self.is_note(i) => 0.0,
            Row::Toggle { .. } if self.is_checkbox(i) => super::TOGGLE_H,
            Row::Toggle { .. } => self.switch_wh().1,
            _ => self.control_h(),
        };
        let least = if help {
            super::ROW_HELP_H
        } else {
            super::ROW_H
        };
        let (pad, least) = if two_columns {
            (TWO_COLUMN_ROW_PAD_Y, least.max(TWO_COLUMN_ROW_H))
        } else {
            (INLINE_ROW_PAD_Y, least)
        };
        let h = (2.0 * self.row_pad(help, pad) + text.max(control)).max(least);
        match self.row_min() {
            Some(min) if self.has_control(i) => h.max(min),
            _ => h,
        }
    }

    /// Whether row `i` has a control that [`Style::row_min_h`](super::Style::row_min_h) holds
    /// the row's height up for: a toggle, a choice, a number or a text row that is not a note or
    /// a read-only value, or an action row with a button or trailing buttons. Pictures are
    /// measured before this is asked.
    fn has_control(&self, i: usize) -> bool {
        if self.is_plain(i) {
            return false;
        }
        match self.rows.get(i) {
            Some(
                Row::Toggle { .. } | Row::Choice { .. } | Row::Number { .. } | Row::Text { .. },
            ) => true,
            Some(Row::Action { .. }) => match self.looks.get(i) {
                Some(super::Look::Button(_)) => true,
                Some(super::Look::Trailing(..)) => self.has_trailing_buttons(i),
                _ => false,
            },
            _ => false,
        }
    }

    /// Finds boundaries that leave at least one group's rows on each side. A heading with no
    /// rows still takes up its usual space, but is never the only content in a column.
    fn inline_split_candidates(&self) -> Vec<usize> {
        let is_row = |r: &Row| !matches!(r, Row::Header(_));
        let Some(first) = self.rows.iter().position(is_row) else {
            return Vec::new();
        };
        let last = self.rows.iter().rposition(is_row).unwrap_or(first);
        (first + 1..=last)
            .filter(|&i| matches!(self.rows[i], Row::Header(_)))
            .collect()
    }

    /// Places the inline page in the current viewport.
    pub(super) fn layout_inline(&mut self, mut window: Rect) -> Rect {
        if self.inline_two_columns
            && (![
                window.x,
                window.y,
                window.w,
                window.h,
                window.right(),
                window.bottom(),
            ]
            .into_iter()
            .all(f32::is_finite)
                || window.w <= 0.0
                || window.h <= 0.0)
        {
            window = Rect::default();
        }
        let w = self
            .inline
            .unwrap_or(INLINE_COLUMN_W)
            .min(window.w)
            .max(0.0);
        // With room for two columns the page keeps one column's width and the compact rows
        // even when fewer than two groups have rows (a search that leaves one), so the cards
        // do not double in width while the user filters.
        let two_columns = self.inline_two_columns && w >= INLINE_TWO_COLUMNS_MIN_W;
        let candidates = if two_columns {
            self.inline_split_candidates()
        } else {
            Vec::new()
        };
        let before = (self.laid, self.inline_split, self.inline_compact);
        let (w, group_gap) = if two_columns {
            ((w - COLUMN_GAP) / 2.0, TWO_COLUMN_GROUP_GAP)
        } else {
            (w, INLINE_GROUP_GAP)
        };
        self.column = Rect::new(window.x, window.y, w, window.h);
        self.card = window;
        self.body = window;
        self.footer = Rect::default();
        self.close = Rect::default();
        self.nav = None;
        self.offs.clear();
        self.inline_cards.clear();
        let mut y = 0.0;
        // The first row of the card that is open, if one is.
        let mut open: Option<usize> = None;
        // The row before stood on the page outside a card (theme cards).
        let mut after_bare = false;
        for i in 0..self.rows.len() {
            let h = self.inline_height(i, two_columns);
            let header = matches!(self.rows[i], Row::Header(_));
            let bare = self.is_bare(i);
            if header || bare {
                if let Some(first) = open.take() {
                    self.inline_cards.push((first, i - 1));
                    y += 1.0;
                    if bare {
                        y += super::PICKER_GAP;
                    }
                } else if bare && after_bare {
                    y += super::PICKER_GAP;
                }
                if header && i > 0 {
                    y += group_gap;
                }
            } else if open.is_none() {
                open = Some(i);
                if after_bare {
                    y += super::PICKER_GAP;
                }
                y += 1.0;
            }
            after_bare = bare;
            self.offs.push((y, h));
            y += h;
        }
        if let Some(first) = open {
            self.inline_cards.push((first, self.rows.len() - 1));
            y += 1.0;
        }
        self.inline_compact = two_columns;
        self.inline_split = closest_split(&self.offs, y, group_gap, &candidates);
        self.content = if let Some(i) = self.inline_split {
            let start = self.offs[i].0;
            for (top, _) in &mut self.offs[i..] {
                *top -= start;
            }
            (start - group_gap).max(y - start)
        } else {
            y
        };
        self.laid = true;
        self.scroll = self.scroll.clamp(0.0, self.max_scroll()).round();
        // A new split (or none) moves the rows between the columns and up or down; the focused
        // row is brought back into view, as a key would.
        if self.inline_two_columns
            && self.focus_visible
            && before.0
            && (before.1, before.2) != (self.inline_split, self.inline_compact)
        {
            self.reveal_focus();
        }
        if let Some(c) = self.pending_jump.take() {
            self.jump_to_category(c);
        }
        self.card
    }

    /// The viewport of the column that contains row `i`.
    pub(super) fn inline_column_of(&self, i: usize) -> Rect {
        let mut column = self.column;
        if self.inline_split.is_some_and(|split| i >= split) {
            column.x += column.w + COLUMN_GAP;
        }
        column
    }

    /// Row `i` on the page: a heading across the column, any other row inside its card's edge.
    pub(super) fn inline_row_rect(&self, i: usize) -> Rect {
        let (y, h) = self.offs.get(i).copied().unwrap_or_default();
        let y = self.body.y + y - self.scroll;
        let column = self.inline_column_of(i);
        match self.rows.get(i) {
            Some(Row::Header(_)) => Rect::new(column.x, y, column.w, h),
            _ if self.is_bare(i) => Rect::new(column.x, y, column.w, h),
            _ => Rect::new(column.x + 1.0, y, (column.w - 2.0).max(0.0), h),
        }
    }

    /// Where row `i`'s label starts.
    pub(super) fn inline_label_x(&self, i: usize, row: Rect) -> f32 {
        row.x
            + if self.is_child(i) {
                INLINE_CHILD_INDENT
            } else {
                INLINE_ROW_PAD_X
            }
    }

    /// Draws the cards behind the rows, then the headings; the rows are drawn by the caller.
    pub(super) fn draw_inline_cards(&self, p: &mut Painter, pal: &Colors) {
        let fill = self.card_colour(pal);
        for k in &self.inline_cards {
            let r = self.card_rect(k);
            if r.bottom() < self.body.y || r.y > self.body.bottom() {
                continue;
            }
            p.frame(r, INLINE_CARD_RADIUS, fill, pal.line);
            // The lines between the rows.
            let px = p.px().max(1.0);
            for i in k.0 + 1..=k.1 {
                let row = self.inline_row_rect(i);
                p.fill(Rect::new(row.x, row.y - px, row.w, px), pal.line);
            }
        }
    }

    /// A group's heading and its description, at the top of row `i`'s block.
    pub(super) fn draw_inline_heading(&self, p: &mut Painter, pal: &Colors, i: usize, row: Rect) {
        let Some(Row::Header(text)) = self.rows.get(i) else {
            return;
        };
        let (size, inset, description_size) = if self.inline_compact {
            (13.5, self.heading_inset() + 2.0, 11.5)
        } else {
            (14.0, self.heading_inset(), 12.0)
        };
        p.text(
            Face::Semibold,
            size,
            row.x + inset,
            row.y + HEADING_LINE / 2.0,
            text,
            pal.text,
            row.w - inset,
        );
        let d = self.description(i);
        if !d.is_empty() {
            p.text(
                Face::Ui,
                description_size,
                row.x + inset,
                row.y + HEADING_LINE + DESCRIPTION_LINE / 2.0,
                d,
                pal.muted,
                row.w - inset,
            );
        }
    }
}

/// Tries each boundary in row order. In the measured run the gap before the right column's
/// first heading belongs to neither column, so remove it from the left height.
fn closest_split(offs: &[(f32, f32)], total: f32, gap: f32, candidates: &[usize]) -> Option<usize> {
    candidates.iter().copied().min_by(|&a, &b| {
        let difference = |i: usize| {
            let top = offs[i].0;
            ((top - gap) - (total - top)).abs()
        };
        difference(a).total_cmp(&difference(b))
    })
}

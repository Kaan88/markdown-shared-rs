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
//! - a width chosen by the form: the column is the caller's, held to the rectangle;
//! - bottom padding: the caller's rectangle sets where the page ends.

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

    /// Whether the form is drawn inline ([`inline`](Self::inline)).
    pub fn is_inline(&self) -> bool {
        self.inline.is_some()
    }

    /// The column of an inline form as last laid out: the left part of the rectangle, as tall as
    /// it. Empty for a dialog.
    pub fn column_rect(&self) -> Rect {
        self.column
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
            self.column.x,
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
    fn inline_height(&self, i: usize) -> f32 {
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
        let control = match row {
            _ if self.is_note(i) => 0.0,
            Row::Toggle { .. } => super::TOGGLE_H,
            _ => super::CONTROL_H,
        };
        let least = if help {
            super::ROW_HELP_H
        } else {
            super::ROW_H
        };
        (2.0 * self.row_pad(help) + text.max(control)).max(least)
    }

    /// The inline form's layout: the page is `window`, the column its left part.
    pub(super) fn layout_inline(&mut self, window: Rect) -> Rect {
        let w = self
            .inline
            .unwrap_or(INLINE_COLUMN_W)
            .min(window.w)
            .max(0.0);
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
            let h = self.inline_height(i);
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
                    y += INLINE_GROUP_GAP;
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
        self.content = y;
        self.laid = true;
        self.scroll = self.scroll.clamp(0.0, self.max_scroll()).round();
        if let Some(c) = self.pending_jump.take() {
            self.jump_to_category(c);
        }
        self.card
    }

    /// Row `i` on the page: a heading across the column, any other row inside its card's edge.
    pub(super) fn inline_row_rect(&self, i: usize) -> Rect {
        let (y, h) = self.offs.get(i).copied().unwrap_or_default();
        let y = self.body.y + y - self.scroll;
        match self.rows.get(i) {
            Some(Row::Header(_)) => Rect::new(self.column.x, y, self.column.w, h),
            _ if self.is_bare(i) => Rect::new(self.column.x, y, self.column.w, h),
            _ => Rect::new(self.column.x + 1.0, y, (self.column.w - 2.0).max(0.0), h),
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
        let inset = self.heading_inset();
        p.text(
            Face::Semibold,
            14.0,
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
                12.0,
                row.x + inset,
                row.y + HEADING_LINE + DESCRIPTION_LINE / 2.0,
                d,
                pal.muted,
                row.w - inset,
            );
        }
    }
}

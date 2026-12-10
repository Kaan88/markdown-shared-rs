//! Where everything of the strip is for one frame: [`Layout`], made by
//! [`Timeline::layout`](super::Timeline::layout), and the rectangles of one column, [`Parts`].
//! Pure geometry: no state, no painter. Deliberately not here: the scroll and the selection
//! (the [`Timeline`](super::Timeline)'s) and the drawing (`draw`).

use std::ops::Range;

use super::{CHIP_H, DATE_H, HEIGHT, Hit, MARKER, ROW_GAP, SIDE, TITLE_H, TITLE_MAX, TOP};
use crate::gfx::Rect;
use crate::rows::Rows;

/// The rectangles of one column, with the scroll applied, and whether its title was elided.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Parts {
    /// The whole column: [`HEIGHT`] tall, as wide as the columns are.
    pub column: Rect,
    /// The row of the date, as wide as the column.
    pub date: Rect,
    /// The marker's square, [`MARKER`] on a side, centred in the column.
    pub marker: Rect,
    /// The row of the title: as wide as [`TITLE_MAX`] allows, centred.
    pub title: Rect,
    /// The row for the chip, [`CHIP_H`] tall and a little narrower than the column: the caller
    /// centres its chip in it.
    pub chip: Rect,
    /// Whether the title was shortened with an ellipsis by [`draw_timeline_with`].
    /// Geometry from [`Layout::parts`] and the [`draw_timeline`] callback report `false`.
    pub title_cut: bool,
}

/// Where everything of the strip is for one frame. Made by [`Timeline::layout`]; every question
/// about the screen is asked of it, so a hit test and a drawing agree.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Layout {
    /// The rectangle given to [`Timeline::layout`].
    pub area: Rect,
    /// Where the columns scroll: between the buttons, [`HEIGHT`] tall.
    pub strip: Rect,
    /// The Earlier button.
    pub earlier: Rect,
    /// The Later button.
    pub later: Rect,
    /// The width of one column.
    pub column_w: f32,
    /// Earlier would move the strip: the first column is not wholly in view.
    pub can_earlier: bool,
    /// Later would move the strip: the last column is not wholly in view.
    pub can_later: bool,
    /// How many columns there are.
    pub count: usize,
    /// How far the strip is scrolled, from the left end of the first column.
    pub offset: f32,
    /// How far it can be scrolled.
    pub max_offset: f32,
    /// The offset the columns are placed by: [`offset`](Self::offset), unless
    /// [`Timeline::glided`] set it to a value on the way there.
    pub shown: f32,
}

impl Layout {
    /// The columns that touch the strip, as a range of indices; empty with no points or no room.
    pub fn visible(&self) -> Range<usize> {
        self.rows().visible()
    }

    /// The rectangle of column `i` and its parts, wherever the scroll puts it (on screen or
    /// not).
    pub fn parts(&self, i: usize) -> Parts {
        let w = self.column_w;
        let column = Rect::new(
            self.strip.x + i as f32 * w - self.shown,
            self.strip.y,
            w,
            HEIGHT,
        );
        let title_w = TITLE_MAX.min(w - 2.0 * SIDE).max(0.0);
        let marker_y = column.y + TOP + DATE_H + ROW_GAP;
        let title_y = marker_y + MARKER + ROW_GAP;
        Parts {
            title_cut: false,
            column,
            date: Rect::new(column.x, column.y + TOP, w, DATE_H),
            marker: Rect::new(column.cx() - MARKER / 2.0, marker_y, MARKER, MARKER),
            title: Rect::new(column.cx() - title_w / 2.0, title_y, title_w, TITLE_H),
            chip: Rect::new(
                column.x + SIDE,
                title_y + TITLE_H + ROW_GAP,
                (w - 2.0 * SIDE).max(0.0),
                CHIP_H,
            ),
        }
    }

    /// What is at `x, y`: a button (enabled or not), the column of a point, the bare strip, or
    /// nothing. A point that is not a number is nothing.
    pub fn hit(&self, x: f32, y: f32) -> Hit {
        if self.earlier.contains(x, y) {
            Hit::Earlier
        } else if self.later.contains(x, y) {
            Hit::Later
        } else if self.strip.contains(x, y) {
            let at = (x - self.strip.x + self.shown) / self.column_w;
            if at.is_finite() && at >= 0.0 && (at as usize) < self.count {
                Hit::Point(at as usize)
            } else {
                Hit::Strip
            }
        } else {
            Hit::Nothing
        }
    }

    pub(super) fn rows(&self) -> Rows {
        Rows {
            row_h: self.column_w,
            view: self.strip.w,
            count: self.count,
            scroll: self.shown,
        }
    }
}

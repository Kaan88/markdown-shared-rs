//! Where a drop would land in a list or a grid: before an entry (between two rows, or two
//! cells), or onto one when the target takes things "into" it (a folder). Pure arithmetic on
//! the list models, in the same frame and scroll as their own answers; the application asks
//! again on every pointer move and every auto-scroll step, and keeps nothing of it.
//!
//! Whether an entry takes things into it is the application's: one whose entries differ (a
//! sidebar of folders and separators) asks which entry the point is in first
//! ([`Rows::row_at`], [`Sections::entry_at`], [`Grid::cell_at`]) and passes `into` for that
//! one.

use crate::gfx::Rect;
use crate::grid::Grid;
use crate::rows::Rows;
use crate::sections::{Entry, Sections};

/// The thickness of an insert line, logical px.
pub const LINE: f32 = 2.0;

/// How a drop would land, in the indices of the list or grid it is over.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Place {
    /// Before entry `i`: between it and the one before it. `i` may be the count, after the
    /// last. In a [`Sections`] list, before a heading is at the end of the group before it.
    Before(usize),
    /// Onto entry `i`: into it, for a target that takes things into it.
    Onto(usize),
}

impl Place {
    /// Where an entry at `from` ends up when it is moved to this place within the same list,
    /// counted after the move (the entries after `from` move up one when it leaves); `None`
    /// when it would not move (before itself or before the one after it) or the place is
    /// [`Place::Onto`].
    pub fn moves(self, from: usize) -> Option<usize> {
        match self {
            Place::Onto(_) => None,
            Place::Before(to) if to == from || to == from.saturating_add(1) => None,
            Place::Before(to) if to > from => Some(to - 1),
            Place::Before(to) => Some(to),
        }
    }

    /// The index the place names.
    pub fn index(self) -> usize {
        match self {
            Place::Before(i) | Place::Onto(i) => i,
        }
    }
}

/// A place and what to draw for it: for [`Place::Before`] the insert line ([`LINE`] thick,
/// centred on the boundary, as wide as the list or as tall as the cell); for [`Place::Onto`]
/// the rectangle of the entry to light up. In the frame and scroll it was asked in.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spot {
    pub place: Place,
    pub mark: Rect,
}

/// The part of an entry's depth `frac` (0 at its start, 1 at its end) falls in: before it,
/// after it, or onto it (the middle half, when `into`).
fn side(frac: f32, into: bool) -> Option<bool> {
    if into {
        if frac < 0.25 {
            Some(false)
        } else if frac >= 0.75 {
            Some(true)
        } else {
            None
        }
    } else {
        Some(frac >= 0.5)
    }
}

fn hline(area: Rect, y: f32) -> Rect {
    Rect::new(area.x, y - LINE / 2.0, area.w, LINE)
}

fn vline(cell: Rect, x: f32) -> Rect {
    Rect::new(x - LINE / 2.0, cell.y, LINE, cell.h)
}

/// Where a drop at `(x, y)` lands in `rows` drawn in `area`: before the row when the point is
/// in its top half, before the next in its bottom half, and with `into` onto it in its middle
/// half (its quarters go before and after). Below the last row is before the count; an empty
/// list is before 0. `None` outside `area`, for a row height of 0 or less, and for a point
/// that is not a number.
pub fn in_rows(rows: &Rows, area: Rect, x: f32, y: f32, into: bool) -> Option<Spot> {
    if !area.contains(x, y) || !rows.row_h.is_finite() || rows.row_h <= 0.0 {
        return None;
    }
    let at = (y - area.y + rows.scroll) / rows.row_h;
    if !at.is_finite() || at < 0.0 {
        return None;
    }
    let i = at.floor() as usize;
    let place = if i >= rows.count {
        Place::Before(rows.count)
    } else {
        match side(at - i as f32, into) {
            Some(false) => Place::Before(i),
            Some(true) => Place::Before(i + 1),
            None => Place::Onto(i),
        }
    };
    let mark = match place {
        Place::Before(k) => hline(area, rows.rect(area, k).y),
        Place::Onto(k) => rows.rect(area, k),
    };
    Some(Spot { place, mark })
}

/// Where a drop at `(x, y)` lands in `sections` drawn in `area`, in its entry indices. A row
/// is as in [`in_rows`]. A heading (the sticky one too) gives the start of its group (before
/// its first row, even a collapsed group's), or with `into` onto the heading: a drop onto a
/// group. Below the last entry is before the count. `None` outside `area` and for a point that
/// is not a number.
pub fn in_sections(sections: &Sections, area: Rect, x: f32, y: f32, into: bool) -> Option<Spot> {
    if !area.contains(x, y) {
        return None;
    }
    let len = sections.len();
    let Some(i) = sections.entry_at(area, x, y) else {
        let s = sections.clamp_scroll(sections.scroll);
        let end = area.y + (sections.content() - s) as f32;
        return Some(Spot {
            place: Place::Before(len),
            mark: hline(area, end),
        });
    };
    // The heading as drawn: the sticky one where it sticks.
    let drawn = match sections.sticky(area) {
        Some((h, r)) if h == i => r,
        _ => sections.rect(area, i),
    };
    if let Some(Entry::Heading(_)) = sections.entry(i) {
        return Some(if into {
            Spot {
                place: Place::Onto(i),
                mark: drawn,
            }
        } else {
            Spot {
                place: Place::Before(i + 1),
                mark: hline(area, drawn.bottom()),
            }
        });
    }
    let frac = if drawn.h > 0.0 {
        (y - drawn.y) / drawn.h
    } else {
        0.0
    };
    Some(match side(frac, into) {
        Some(false) => Spot {
            place: Place::Before(i),
            mark: hline(area, drawn.y),
        },
        Some(true) => Spot {
            place: Place::Before(i + 1),
            mark: hline(area, drawn.bottom()),
        },
        None => Spot {
            place: Place::Onto(i),
            mark: drawn,
        },
    })
}

/// Where a drop at `(x, y)` lands in `grid` drawn in `area`: before the cell when the point is
/// in its left half, before the next in its right half (the line is drawn on the cell's own
/// edge, so at the end of a row it stays on that row), and with `into` onto it in its middle
/// half across. Right of the last column counts as the right of that column; past the last
/// cell is before the count. `None` outside `area`, for a cell of no size, and for a point that
/// is not a number.
pub fn in_grid(grid: &Grid, area: Rect, x: f32, y: f32, into: bool) -> Option<Spot> {
    let w = grid.pitch_w();
    let h = grid.cell_h;
    if !area.contains(x, y) || !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
        return None;
    }
    let (col, row) = ((x - area.x) / w, (y - area.y + grid.scroll) / h);
    if !col.is_finite() || !row.is_finite() || col < 0.0 || row < 0.0 {
        return None;
    }
    let cols = grid.columns();
    let (mut c, r) = (col.floor() as usize, row.floor() as usize);
    let mut frac = col - c as f32;
    if c >= cols {
        c = cols - 1;
        frac = 1.0;
    }
    let i = r.checked_mul(cols).and_then(|i| i.checked_add(c));
    let Some(i) = i.filter(|&i| i < grid.count) else {
        // Past the last cell: after it, on its right edge.
        let place = Place::Before(grid.count);
        let mark = match grid.count.checked_sub(1) {
            Some(last) => {
                let cell = grid.rect(area, last);
                vline(cell, cell.right())
            }
            None => {
                let cell = grid.rect(area, 0);
                vline(cell, cell.x)
            }
        };
        return Some(Spot { place, mark });
    };
    let cell = grid.rect(area, i);
    Some(match side(frac, into) {
        Some(false) => Spot {
            place: Place::Before(i),
            mark: vline(cell, cell.x),
        },
        Some(true) => Spot {
            place: Place::Before(i + 1),
            mark: vline(cell, cell.right()),
        },
        None => Spot {
            place: Place::Onto(i),
            mark: cell,
        },
    })
}

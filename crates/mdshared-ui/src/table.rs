//! The columns of a table: how wide each is in a given width, which one a point in the header
//! falls in and whether it is on an edge that resizes, the drag of such an edge, which column
//! the rows are sorted by, the rectangle of a cell, and the header's drawing. The rows
//! themselves are a [`rows::Rows`](crate::rows::Rows) the caller keeps beside it: this module
//! knows columns and nothing of what is in them.
//!
//! The model ([`Table`]) holds state and answers questions; [`draw_header`] draws from it and
//! changes nothing. The caller owns the events: it asks [`Table::hit`] where the pointer is
//! (to pick the resize cursor), passes a press to [`Table::press`], moves to
//! [`Table::drag`], the release to [`Table::release`], and calls
//! [`Table::toggle_sort`] itself when a press and its release were on the same title. Sorting
//! the rows is the caller's too: the table only says by which column and which way.
//!
//! The rows' backgrounds are [`draw_row_fill`], with the selected look the caller chooses
//! ([`Selection::Fill`], the text-selection colour, or [`Selection::Marked`], the selected
//! row's fill with an accent mark at the left edge), and a column of check boxes is
//! [`check_column`] with [`draw_check`] and [`check_hit`]. Both are helpers the caller calls;
//! the header draws as it did, and which rows are selected or ticked is the caller's.
//!
//! The header's own box for "all rows" is [`draw_header_check`] and [`header_check_hit`]: it
//! takes a [`State`](crate::controls::checkbox::State), so it can show some rows ticked, and
//! which state that is, is the caller's.
//!
//! Columns the user can hide, show and put in another order are opt-in (the file
//! `table/chooser.rs`): [`Table::with_pinned`], [`Table::set_shown`], [`Table::move_before`],
//! the header's menu ([`Table::column_menu`]), a title dragged to another place
//! ([`Table::press_movable`]) and both kept in the settings line. Through all of it a column is still named by its index in
//! [`Table::columns`], so the code that draws cell `k` does not change; a table that never
//! calls any of these is laid out, drawn and saved exactly as before.
//!
//! Deliberately not here: which rows are ticked (so which state the header's box shows), the selection
//! itself (which rows, Shift and Ctrl clicks), a keyboard way to move a title (the pieces are
//! there, [`Table::step_column`]; the keys and the focus are the caller's),
//! a column that shrinks below its minimum, cells that span columns, and a header taller than one line. A
//! table too wide for its view is wider than its view: the caller scrolls it sideways (it gives
//! the header and the rows a rectangle whose left edge is moved by the scroll) or clips it.

mod chooser;
mod resize;
mod rows;

pub use chooser::{ColumnChoice, HeaderRelease, MOVE_THRESHOLD, TitleMove, draw_header_move};
pub use rows::{
    CHECK_COLUMN_W, MARK_INSET, MARK_W, RowState, Selection, check_box, check_column, check_hit,
    draw_check, draw_check_in_row, draw_header_check, draw_row_fill, draw_row_fill_rounded,
    header_check_hit, mark_rect,
};

use crate::gfx::{Face, Painter, Rect, mix};
use crate::glyph;
use crate::theme::Palette;

/// The height a header wants.
pub const HEADER_H: f32 = 30.0;
/// What a cell keeps free on each side of its text.
pub const CELL_PAD: f32 = 10.0;
/// How far on either side of a column's right edge a press takes hold of the edge.
pub const EDGE_GRIP: f32 = 4.0;
/// The size of a header's title and of the text [`draw_cell_text`] draws.
const TITLE_TEXT: f32 = 12.5;
const SORT_ICON: f32 = 12.0;

/// Where the content of a column sits in its cells.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    /// For numbers: sizes, counts, lengths of time.
    Right,
}

/// One column. `id` is the caller's name for it, which the saved widths and the sort are kept
/// by, so the columns can be listed in another order, or one can be added, without the saved
/// line meaning something else.
#[derive(Clone, PartialEq, Debug)]
pub struct Column {
    pub id: u32,
    pub title: String,
    /// The width the column has before any spare width is shared out. A drag of its edge
    /// changes this.
    pub width: f32,
    /// The least a drag or a saved line can make it.
    pub min: f32,
    /// Its share of the width the columns do not use: 0 takes none, and of two columns with 1
    /// and 2 the second takes twice as much. A table with no such column leaves the spare
    /// width empty on the right.
    pub flex: f32,
    pub align: Align,
    /// Whether a click on its title sorts by it.
    pub sortable: bool,
    /// Whether its right edge can be dragged.
    pub resizable: bool,
}

impl Column {
    /// A left-aligned column `width` wide that can be sorted by and resized, no narrower than
    /// 40 px, taking no spare width.
    pub fn new(id: u32, title: impl Into<String>, width: f32) -> Column {
        Column {
            id,
            title: title.into(),
            width,
            min: 40.0,
            flex: 0.0,
            align: Align::Left,
            sortable: true,
            resizable: true,
        }
    }

    pub fn min(mut self, min: f32) -> Column {
        self.min = min;
        self
    }

    pub fn flex(mut self, flex: f32) -> Column {
        self.flex = flex;
        self
    }

    pub fn align(mut self, align: Align) -> Column {
        self.align = align;
        self
    }

    /// A column whose title does nothing when clicked (an icon column, say).
    pub fn unsortable(mut self) -> Column {
        self.sortable = false;
        self
    }

    /// A column whose edge cannot be dragged.
    pub fn fixed(mut self) -> Column {
        self.resizable = false;
        self
    }
}

/// Where a column is across the table: from the table's own left edge, whatever the view shows
/// of it.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Span {
    pub x: f32,
    pub w: f32,
}

/// Which column the rows are sorted by, and which way.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Sort {
    /// A [`Column::id`].
    pub column: u32,
    pub descending: bool,
}

/// What a point in the header is on. The number is the column's index, as in
/// [`Table::columns`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum HeaderHit {
    /// The title of a column: a click sorts by it, if it is [`sortable`](Column::sortable).
    Title(usize),
    /// The right edge of a column that can be resized: a drag changes its width, and the
    /// pointer over it is the east-west resize cursor.
    Edge(usize),
}

/// An edge held by the pointer.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Drag {
    column: usize,
    /// Where the pointer was when it took hold, and the column's width then.
    from_x: f32,
    from_w: f32,
}

/// The columns of one table, their widths as last laid out, the sort and an edge in hand.
#[derive(Clone, PartialEq, Debug)]
pub struct Table {
    columns: Vec<Column>,
    spans: Vec<Span>,
    /// The width [`layout`](Table::layout) was last asked for.
    view_w: f32,
    sort: Option<Sort>,
    drag: Option<Drag>,
    /// Every column's index, in the order the columns are shown in (hidden ones included, so
    /// one that comes back comes back where it was). The declared order until a column moves.
    order: Vec<usize>,
    /// By column index: the column is not shown.
    hidden: Vec<bool>,
    /// By column index: the column can be neither hidden nor moved.
    pinned: Vec<bool>,
    /// The table's width as last laid out.
    table_w: f32,
    /// Whether the order or the hidden set was ever set, by a call or by a settings line: only
    /// then does [`to_setting`](Table::to_setting) write them.
    arranged: bool,
    /// A title held by the pointer ([`Table::press_movable`]).
    title: Option<chooser::TitleDrag>,
    resize: resize::Policy,
}

impl Table {
    /// A table of these columns, not sorted, laid out for no width yet: call
    /// [`layout`](Self::layout) before asking where anything is.
    pub fn new(columns: Vec<Column>) -> Table {
        let n = columns.len();
        let mut t = Table {
            columns,
            spans: Vec::new(),
            view_w: 0.0,
            sort: None,
            drag: None,
            order: (0..n).collect(),
            hidden: vec![false; n],
            pinned: vec![false; n],
            table_w: 0.0,
            arranged: false,
            title: None,
            resize: resize::Policy::Immediate,
        };
        t.layout(0.0);
        t
    }

    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// The index of the column with this id.
    pub fn index_of(&self, id: u32) -> Option<usize> {
        self.columns.iter().position(|c| c.id == id)
    }

    /// Lays the columns out for a view `view_w` wide and returns the width of the table. Call
    /// it whenever the view's width may have changed; every other answer is from the last
    /// call.
    ///
    /// Each column gets its width, never less than its minimum. Width left over is shared
    /// among the columns with a [`flex`](Column::flex), by their shares. When the columns are
    /// wider than the view, those with a flex give up what is missing, by their shares and
    /// down to their minimums; what is still missing makes the table wider than the view (the
    /// returned width says by how much). Edges land on whole pixels, so the hairlines between
    /// columns do not blur.
    ///
    /// Only the columns that are shown ([`shown`](Self::shown)) take part, in the order they
    /// are shown in: a hidden column has an empty span at the table's right edge and keeps its
    /// own width for when it comes back, and the width it leaves goes to the shown columns
    /// with a flex (or stays empty on the right when none of them has one).
    pub fn layout(&mut self, view_w: f32) -> f32 {
        self.view_w = view_w;
        let shown: Vec<usize> = self.shown().collect();
        if matches!(self.resize, resize::Policy::Last { .. }) {
            for (k, column) in self.columns.iter_mut().enumerate() {
                column.flex = if Some(&k) == shown.last() { 1.0 } else { 0.0 };
            }
        }
        let cols: Vec<&Column> = shown.iter().map(|&k| &self.columns[k]).collect();
        let mut widths: Vec<f32> = cols
            .iter()
            .map(|c| clean(c.width).max(clean(c.min)))
            .collect();
        let spare = view_w - widths.iter().sum::<f32>();
        if spare > 0.0 {
            let shares: f32 = cols.iter().map(|c| clean(c.flex)).sum();
            if shares > 0.0 {
                for (w, c) in widths.iter_mut().zip(&cols) {
                    *w += spare * clean(c.flex) / shares;
                }
            }
        } else if spare < 0.0
            && !matches!(self.resize, resize::Policy::Last { floor: Some(k) } if shown.last() == Some(&k))
        {
            // Taken in rounds: a column that reaches its minimum drops out and the others
            // give more.
            let mut missing = -spare;
            for _ in 0..cols.len() {
                let shares: f32 = (cols.iter().zip(&widths))
                    .filter(|(c, w)| **w > clean(c.min))
                    .map(|(c, _)| clean(c.flex))
                    .sum();
                if shares <= 0.0 || missing <= 0.01 {
                    break;
                }
                let round = missing;
                for (w, c) in widths.iter_mut().zip(&cols) {
                    let room = *w - clean(c.min);
                    if room > 0.0 {
                        let take = (round * clean(c.flex) / shares).min(room);
                        *w -= take;
                        missing -= take;
                    }
                }
            }
        }
        // Whole-pixel edges; the rounding error of one column goes to the next.
        let mut spans = vec![Span::default(); self.columns.len()];
        let mut x = 0.0f32;
        let mut edge = 0.0f32;
        for (w, &k) in widths.into_iter().zip(&shown) {
            edge += w;
            let right = edge.round().max(x);
            spans[k] = Span { x, w: right - x };
            x = right;
        }
        for (k, s) in spans.iter_mut().enumerate() {
            if self.hidden[k] {
                *s = Span { x, w: 0.0 };
            }
        }
        self.spans = spans;
        self.table_w = x;
        x
    }

    /// Where each column is, as last laid out, by the column's index in
    /// [`columns`](Self::columns). Once a column has been moved the spans no longer run from
    /// left to right in this order, and a hidden column's span is empty.
    pub fn spans(&self) -> &[Span] {
        &self.spans
    }

    /// The width of the table as last laid out.
    pub fn width(&self) -> f32 {
        self.table_w
    }

    /// The rectangle of column `k` in `row`: a row of the list, or the header. `row.x` is
    /// where the table's left edge is (the view's left edge, less the sideways scroll); the
    /// row's width is not used. A column that does not exist gets an empty rectangle at the
    /// table's right edge.
    pub fn cell(&self, row: Rect, k: usize) -> Rect {
        match self.spans.get(k) {
            Some(s) => Rect::new(row.x + s.x, row.y, s.w, row.h),
            None => Rect::new(row.x + self.width(), row.y, 0.0, row.h),
        }
    }

    /// The column a point's `x` falls in, in a row or header whose table starts at `row.x`.
    pub fn column_at(&self, row: Rect, x: f32) -> Option<usize> {
        let at = x - row.x;
        self.spans.iter().position(|s| at >= s.x && at < s.x + s.w)
    }

    /// What the point is on in the header drawn at `header` (`header.x` is the table's left
    /// edge, as for [`cell`](Self::cell)): an edge that can be dragged, within
    /// [`EDGE_GRIP`] of it on either side (3.5 px with the opt-in last-column policy),
    /// before a title; `None` outside the header's height
    /// or past the last column. While an edge is in hand the answer is that edge wherever the
    /// pointer is, so the cursor does not flicker during a drag.
    pub fn hit(&self, header: Rect, x: f32, y: f32) -> Option<HeaderHit> {
        if let Some(d) = self.drag {
            return Some(HeaderHit::Edge(d.column));
        }
        // A title on its way to another place: it is that title wherever the pointer is.
        if let Some(k) = self.title.as_ref().and_then(|t| t.moving_column()) {
            return Some(HeaderHit::Title(k));
        }
        if y < header.y || y >= header.bottom() {
            return None;
        }
        let at = x - header.x;
        // The nearest edge wins, so a narrow column between two edges keeps both reachable.
        let edge = (self.spans.iter().enumerate())
            .filter(|(k, _)| self.columns[*k].resizable && !self.hidden[*k])
            .map(|(k, s)| (k, (at - (s.x + s.w)).abs()))
            .filter(|(_, d)| *d <= self.resize.grip())
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((k, _)) = edge {
            return Some(HeaderHit::Edge(k));
        }
        self.column_at(header, x).map(HeaderHit::Title)
    }

    /// A press of the primary button in the header. On an edge it takes hold of it (and
    /// returns that edge); on a title it changes nothing and returns the title, for the caller
    /// to remember until the release.
    ///
    /// Unless [`with_deferred_resize`](Self::with_deferred_resize) is set, taking hold
    /// of an edge makes every column's own width what it is laid out at just now,
    /// and takes the flex from the column whose edge it is: from here on that column is as
    /// wide as the user made it, and the spare width goes to the others.
    pub fn press(&mut self, header: Rect, x: f32, y: f32) -> Option<HeaderHit> {
        let hit = self.hit(header, x, y)?;
        if let HeaderHit::Edge(k) = hit {
            if self.resize != resize::Policy::Immediate {
                self.drag = Some(Drag {
                    column: k,
                    from_x: x,
                    from_w: self.spans[k].w,
                });
                return Some(hit);
            }
            // A hidden column keeps the width it had, for when it comes back.
            for ((c, s), hidden) in self.columns.iter_mut().zip(&self.spans).zip(&self.hidden) {
                if !hidden {
                    c.width = s.w;
                }
            }
            self.columns[k].flex = 0.0;
            self.drag = Some(Drag {
                column: k,
                from_x: x,
                from_w: self.columns[k].width,
            });
        }
        Some(hit)
    }

    /// The pointer moved to `x` with an edge in hand: the column is as much wider as the
    /// pointer has gone right since the press, never narrower than its minimum. The table is
    /// laid out again. Returns whether a width changed (the caller redraws); false with no edge
    /// in hand.
    pub fn drag(&mut self, x: f32) -> bool {
        let Some(d) = self.drag else {
            return false;
        };
        // No pointer position is no move (NaN would otherwise give the minimum).
        if !x.is_finite() {
            return false;
        }
        if self.resize != resize::Policy::Immediate {
            return self.resize_to(d.column, d.from_w + (x - d.from_x));
        }
        let c = &mut self.columns[d.column];
        let w = (d.from_w + (x - d.from_x)).round().max(clean(c.min));
        if !w.is_finite() || w == c.width {
            return false;
        }
        c.width = w;
        let before = self.spans.clone();
        self.layout(self.view_w);
        before != self.spans
    }

    /// Lets go of the edge. Returns whether one was in hand: the moment to save the widths.
    ///
    /// For a press the window lost, call this by hand in the application's one let-go function,
    /// beside [`press::let_go_all`](crate::press::let_go_all): it is not a
    /// [`press::LetGo`](crate::press::LetGo), because its answer is the moment to save the widths.
    pub fn release(&mut self) -> bool {
        self.drag.take().is_some()
    }

    /// The index of the column whose edge is in hand.
    pub fn dragging(&self) -> Option<usize> {
        self.drag.map(|d| d.column)
    }

    /// Makes column `k` exactly `width` wide (its minimum at least) and takes its flex: for a
    /// double click on its edge, with the width of its widest content as the caller measured
    /// it. The table is laid out again.
    pub fn set_width(&mut self, k: usize, width: f32) {
        if let Some(c) = self.columns.get_mut(k) {
            if width.is_finite() {
                c.width = width.round().max(clean(c.min));
                c.flex = 0.0;
            }
            self.layout(self.view_w);
        }
    }

    /// The sort, if the rows are sorted by a column.
    pub fn sort(&self) -> Option<Sort> {
        self.sort
    }

    /// Sets the sort as it is: for the application's default, and for a saved one.
    pub fn set_sort(&mut self, sort: Option<Sort>) {
        self.sort = sort.filter(|s| self.index_of(s.column).is_some());
    }

    /// A click on the title of column `k`: sorted by another column or not at all, the rows
    /// are now sorted by this one, ascending; sorted by this one, the direction turns round.
    /// Returns the new sort for the caller to sort by, or `None` (and nothing changes) for a
    /// column that is not [`sortable`](Column::sortable) or does not exist.
    pub fn toggle_sort(&mut self, k: usize) -> Option<Sort> {
        let c = self.columns.get(k).filter(|c| c.sortable)?;
        let descending = matches!(self.sort, Some(s) if s.column == c.id && !s.descending);
        self.sort = Some(Sort {
            column: c.id,
            descending,
        });
        self.sort
    }

    /// The widths and the sort as the value of one settings line:
    /// `"1:240,2:90,3:120;sort=2:desc"`. Each column is `id:width` in whole px; the part after
    /// the `;` is there only when the table is sorted, and ends in `asc` or `desc`. The key of
    /// the line is the caller's (`files.columns`, say), written with
    /// [`mdshared_app::settings::Writer::line`].
    ///
    /// A table whose columns were ever hidden, shown or moved (by a call or by a line it was
    /// given) writes two more parts, `;order=1,3,2;hidden=3`: every column's id in the order
    /// shown, and the ids of the hidden ones (`hidden=` with nothing after it when none is).
    /// A table that never was writes the line as it always did.
    pub fn to_setting(&self) -> String {
        let mut out = String::new();
        for c in &self.columns {
            if !out.is_empty() {
                out.push(',');
            }
            out.push_str(&format!("{}:{}", c.id, clean(c.width).round() as i64));
        }
        if let Some(s) = self.sort {
            let way = if s.descending { "desc" } else { "asc" };
            out.push_str(&format!(";sort={}:{way}", s.column));
        }
        self.arrangement_to_setting(&mut out);
        out
    }

    /// Takes the widths and the sort from a line [`to_setting`](Self::to_setting) wrote, and
    /// lays the table out again. The line may be old or edited by hand, so everything in it is
    /// optional: a column it does not name keeps its width, an id the table does not have is
    /// skipped, a width that is not a number or is not finite is skipped, one below the
    /// column's minimum becomes the minimum, and a sort by a column that is gone, or that
    /// cannot be sorted by, is no sort. A line without a `sort=` part leaves the sort as it
    /// is. A column that takes spare width still takes it: its saved width is what it starts
    /// from.
    ///
    /// The `order=` and `hidden=` parts are optional in the same way: a line without them
    /// leaves the order and the hidden set as they are (in a table just built: all shown, in
    /// the declared order, or what the application set as its own default). See
    /// [`set_shown`](Self::set_shown) for what a pinned column and the last column that could
    /// be hidden do to a line that says otherwise.
    pub fn apply_setting(&mut self, value: &str) {
        let (widths, rest) = value.split_once(';').unwrap_or((value, ""));
        for part in widths.split(',') {
            let Some((id, w)) = part.split_once(':') else {
                continue;
            };
            let (Ok(id), Ok(w)) = (id.trim().parse::<u32>(), w.trim().parse::<f32>()) else {
                continue;
            };
            if !w.is_finite() {
                continue;
            }
            if let Some(c) = self.columns.iter_mut().find(|c| c.id == id) {
                // A width no screen has is a damaged line, not a wish.
                // `max` last: a minimum above the cap wins over it.
                c.width = w.round().min(100_000.0).max(clean(c.min));
            }
        }
        for part in rest.split(';') {
            let Some(sort) = part.trim().strip_prefix("sort=") else {
                continue;
            };
            let (id, way) = sort.split_once(':').unwrap_or((sort, "asc"));
            self.sort = id.trim().parse::<u32>().ok().and_then(|id| {
                let c = self.columns.iter().find(|c| c.id == id && c.sortable)?;
                Some(Sort {
                    column: c.id,
                    descending: way.trim().eq_ignore_ascii_case("desc"),
                })
            });
        }
        self.arrangement_from_setting(rest);
        self.layout(self.view_w);
    }
}

/// A width or share as the arithmetic can use it: a number that is not one, or is negative, is
/// nothing.
fn clean(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// How far a header's column hairlines reach.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[non_exhaustive]
pub enum HeaderEdges {
    /// A short hairline, 7 px clear of the header's top and bottom: what [`draw_header`] draws.
    #[default]
    Inset,
    /// A hairline over the header's whole height, as a file list's header has.
    Full,
}

/// What a header draws to mark the column the rows are sorted by.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[non_exhaustive]
pub enum SortMark {
    /// The [`glyph::SORT`] (ascending) and [`glyph::SORT_DESC`] glyphs: what [`draw_header`]
    /// draws.
    #[default]
    Glyph,
    /// A 12 px chevron, [`glyph::UP`] for ascending and [`glyph::DOWN`] for descending.
    Chevron,
}

/// How [`draw_header_styled`] differs from [`draw_header`]. Every field is off by default, so
/// `HeaderStyle::new()` draws what [`draw_header`] draws. It is built with [`new`](Self::new)
/// and the methods below, so a field can be added later without breaking a caller.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[non_exhaustive]
pub struct HeaderStyle {
    /// How far the column hairlines reach.
    pub edges: HeaderEdges,
    /// The mark beside the sorted column's title.
    pub sort_mark: SortMark,
    /// Whether a column with no title draws no hairline at its right edge, as the columns of
    /// ticks and icons have none. A hairline under the pointer (an edge that would move) is still
    /// the accent.
    pub skip_untitled: bool,
}

impl HeaderStyle {
    /// The style of [`draw_header`]: inset hairlines and the sort glyphs.
    pub fn new() -> HeaderStyle {
        HeaderStyle::default()
    }

    /// The same style with the column hairlines `edges` long.
    pub fn edges(mut self, edges: HeaderEdges) -> HeaderStyle {
        self.edges = edges;
        self
    }

    /// The same style with no hairline after a column that has no title, when `on`.
    pub fn skip_untitled_edges(mut self, on: bool) -> HeaderStyle {
        self.skip_untitled = on;
        self
    }

    /// The same style with `mark` beside the sorted column's title.
    pub fn sort_mark(mut self, mark: SortMark) -> HeaderStyle {
        self.sort_mark = mark;
        self
    }
}

/// Draws the header of `table` in `header` (`header.x` is the table's left edge, `header.w`
/// the width to paint the bar over): the bar and the line under it, each title in its column
/// by the column's alignment, the sort mark beside the title of the column the rows are sorted
/// by ([`glyph::SORT`] ascending, [`glyph::SORT_DESC`] descending), a short hairline at each
/// edge, and the look of `hot`: a title under the pointer is filled quiet (darker while
/// `pressed`), an edge under the pointer or in hand is drawn in the accent. It records no hit
/// and changes no state; clip to the view first when the table is wider than it.
/// [`draw_header_styled`] with [`HeaderStyle::new`] is this, pixel for pixel.
pub fn draw_header(
    p: &mut Painter,
    pal: &Palette,
    table: &Table,
    header: Rect,
    hot: Option<HeaderHit>,
    pressed: bool,
) {
    draw_header_styled(p, pal, table, header, hot, pressed, HeaderStyle::new());
}

/// [`draw_header`] with the options of `style`: hairlines over the header's whole height
/// ([`HeaderEdges::Full`]; the one under the pointer is still the accent) and a chevron for the
/// sort mark ([`SortMark::Chevron`], 12 px like the glyphs, in the muted colour), and no
/// hairline after an untitled column ([`HeaderStyle::skip_untitled_edges`]). With
/// [`HeaderStyle::new`] it is [`draw_header`] exactly.
#[allow(clippy::too_many_arguments)]
pub fn draw_header_styled(
    p: &mut Painter,
    pal: &Palette,
    table: &Table,
    header: Rect,
    hot: Option<HeaderHit>,
    pressed: bool,
    style: HeaderStyle,
) {
    let px = p.px();
    p.fill(header, pal.bar);
    let sorted = table.sort();
    for (k, c) in table.columns().iter().enumerate() {
        let cell = table.cell(header, k);
        if cell.w <= 0.0 {
            continue;
        }
        if hot == Some(HeaderHit::Title(k)) && c.sortable {
            let fill = mix(pal.bar, pal.text, if pressed { 0.14 } else { 0.08 });
            p.fill(cell, fill);
        }
        let mark = sorted.filter(|s| s.column == c.id);
        let mark_w = if mark.is_some() { SORT_ICON + 6.0 } else { 0.0 };
        let old = p.clip(cell);
        let room = (cell.w - 2.0 * CELL_PAD - mark_w).max(0.0);
        let text_w = p.measure(Face::Ui, TITLE_TEXT, &c.title).min(room);
        let x = match c.align {
            Align::Left => cell.x + CELL_PAD,
            Align::Center => cell.x + (cell.w - text_w - mark_w) / 2.0,
            Align::Right => cell.right() - CELL_PAD - text_w - mark_w,
        };
        let colour = if mark.is_some() { pal.text } else { pal.muted };
        p.text(Face::Ui, TITLE_TEXT, x, cell.cy(), &c.title, colour, room);
        if let Some(s) = mark {
            let icon = match (style.sort_mark, s.descending) {
                (SortMark::Chevron, true) => glyph::DOWN,
                (SortMark::Chevron, false) => glyph::UP,
                (_, true) => glyph::SORT_DESC,
                (_, false) => glyph::SORT,
            };
            let at = x + text_w + 6.0 + SORT_ICON / 2.0;
            p.icon(icon, SORT_ICON, at, cell.cy(), pal.muted);
        }
        p.restore(old);
        // The edge: a hairline clear of the top and bottom (or over the whole height), or the
        // accent over the whole height when it is the one that would move.
        let edge = cell.right() - px;
        if hot == Some(HeaderHit::Edge(k)) {
            p.fill(
                Rect::new(edge - px, header.y, 3.0 * px, header.h),
                pal.accent,
            );
        } else if style.skip_untitled && c.title.is_empty() {
            // No hairline: the column of ticks or icons runs into its neighbour.
        } else if style.edges == HeaderEdges::Full {
            p.fill(Rect::new(edge, header.y, px, header.h), pal.line);
        } else {
            p.fill(
                Rect::new(edge, header.y + 7.0, px, (header.h - 14.0).max(0.0)),
                pal.line,
            );
        }
    }
    p.fill(
        Rect::new(header.x, header.bottom() - px, header.w, px),
        pal.line,
    );
}

/// Draws `text` in a cell by an alignment, [`CELL_PAD`] clear of its sides, elided to what
/// fits, in the interface face at the header's size: the plain cell most columns are. A cell
/// with an icon, a badge or two lines is the caller's own drawing in the same rectangle.
pub fn draw_cell_text(
    p: &mut Painter,
    cell: Rect,
    align: Align,
    text: &str,
    colour: crate::gfx::Rgb,
) {
    let room = cell.w - 2.0 * CELL_PAD;
    if room <= 0.0 {
        return;
    }
    let w = p.measure(Face::Ui, TITLE_TEXT, text).min(room);
    let x = match align {
        Align::Left => cell.x + CELL_PAD,
        Align::Center => cell.x + (cell.w - w) / 2.0,
        Align::Right => cell.right() - CELL_PAD - w,
    };
    p.text(Face::Ui, TITLE_TEXT, x, cell.cy(), text, colour, room);
}

#[cfg(test)]
#[path = "table_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "table/header_check_tests.rs"]
mod header_check_tests;

#[cfg(test)]
#[path = "table/header_check_hit_tests.rs"]
mod header_check_hit_tests;

#[cfg(test)]
#[path = "table/header_sections_tests.rs"]
mod header_sections_tests;

#[cfg(test)]
#[path = "table/skip_untitled_tests.rs"]
mod skip_untitled_tests;

#[cfg(test)]
#[path = "table/chooser_tests.rs"]
mod chooser_tests;

#[cfg(test)]
#[path = "table/chooser_drag_tests.rs"]
mod chooser_drag_tests;

#[cfg(test)]
#[path = "table/chooser_draw_tests.rs"]
mod chooser_draw_tests;

//! A timeline strip: a horizontal row of dated points on one line, one column to a point, with
//! an Earlier and a Later button at its two ends. It is the strip of Purge's History card:
//! each point has a date above, a marker on the line, a title below and a chip under that.
//!
//! [`Timeline`] is the model. It keeps the points (each with a key of the caller's own type),
//! which one is selected, the scroll along the strip, the pointer's hover and press, and a drag
//! that pans. [`Timeline::layout`] turns the card's rectangle into a [`Layout`] (the strip, the
//! two buttons, the column width, whether each button can move), and every question about the
//! screen is asked of that: [`Layout::hit`], [`Layout::parts`], [`Layout::visible`]. The caller
//! owns the events: it passes a press, a move, a release, a key and a wheel turn in and gets an
//! [`Outcome`] back, then acts on it (redraws, reads [`Timeline::selected_key`]).
//!
//! **Columns.** A column is as wide as the strip divided among the points, but never narrower
//! than [`MIN_COLUMN`]; so a few points spread over the strip and many scroll. [`Timeline::width_for`]
//! is the strip width (buttons included) that holds `n` columns at the least width: 780 for six.
//! The two buttons sit outside the scroll, at the strip's two ends, so they stay in view while
//! the columns move.
//!
//! **What the module draws and what it leaves.** [`draw_timeline`] draws the buttons, the
//! selected, hovered and pressed columns, the line through the markers, the halo round each
//! marker, the ring round the selected one, the date and the title. The tile in the marker's
//! square and the chip under the title are the caller's: [`draw_timeline`] calls a closure with
//! each visible column's [`Parts`], whose `marker` and `chip` are the rectangles to draw in.
//! [`draw_timeline_with`] also reports elided titles and shares the clip with the caller,
//! including when the caller draws its tiles after the timeline.
//!
//! **Selecting and panning.** A press and a release on the same point select it. A press that
//! moves more than [`dnd::THRESHOLD`](crate::dnd::THRESHOLD) (4 px) before it is released is a drag: it pans the strip
//! and never selects, wherever it ends. Earlier and Later move the strip by whole columns and
//! leave the selection alone; each is disabled when the column at its end is wholly in view.
//! The keys (Left, Right, Home, End, Page Up, Page Down) move the selection and bring it into
//! view. A point that goes away from [`Timeline::set_points`] takes the selection with it.
//! [`Timeline::snap_to_columns`] lets the strip settle on a column edge when a pan is released
//! or cancelled, or when the caller ends a wheel gesture with [`Timeline::finish_wheel`].
//!
//! **Motion.** The model jumps: every scroll is a new offset at once. [`Timeline::glided`]
//! turns a layout into the one to draw while the [`Animator`] carries the offset from where the
//! strip was to where it is for paging, revealing a point and snapping at the end of a gesture.
//! An active drag or wheel gesture follows the input. Under reduced motion the animator makes
//! the offset its target at once, so the same calls need no special case. A caller that wants
//! no motion draws and hit-tests the layout from [`Timeline::layout`].
//!
//! Deliberately not here: the tile and the chip (the caller's closure draws them); the
//! program or session the point stands for; focus between the two buttons and the strip (the
//! caller says [`Look::focused`] and routes Enter and Space on a button to
//! [`Timeline::earlier`] and [`Timeline::later`]); the tooltips (the buttons are
//! [`Timeline::buttons`], and [`IconButton::over`] makes the tooltip); a vertical timeline; and
//! a scroll bar. With feature `a11y`, [`Timeline::a11y`] builds the nodes for a screen reader.

use std::collections::HashMap;
use std::hash::Hash;
use std::ops::Range;

use crate::anim::{Animator, AsId, fluent};

use crate::controls::icon_button::{self, IconButton};
use crate::dnd::{Drag, Release, Step};

use crate::gfx::Rect;
use crate::glyph;
use crate::keys::{KeyName, Mods};
use crate::rows::{Nav, Rows};
use crate::scrollarea::ScrollArea;

mod draw;
mod snap;
pub use draw::{DrawLook, Drawn, draw_timeline, draw_timeline_with};
use snap::{SnapMotion, page_availability};

#[cfg(feature = "a11y")]
#[path = "timeline_a11y.rs"]
mod access;

/// The least width of a column, in logical px.
pub const MIN_COLUMN: f32 = 118.0;
/// The widest a title is drawn; a longer one is cut with an ellipsis.
pub const TITLE_MAX: f32 = 112.0;
/// The height of the date's row.
pub const DATE_H: f32 = 18.0;
/// The side of a marker's square: the program tile the caller draws in it.
pub const MARKER: f32 = 22.0;
/// The corner radius of the marker's square (23% of its side).
pub const MARKER_RADIUS: f32 = 5.0;
/// The width of the halo round a marker, in the card's colour, which cuts the line round it.
pub const HALO: f32 = 3.0;
/// The gap between the marker and the ring of the selected point.
pub const RING_GAP: f32 = 2.0;
/// The thickness of that ring.
pub const RING: f32 = 2.0;
/// The thickness of the line through the markers.
pub const LINE: f32 = 2.0;
/// The corner radius of a column's fill.
pub const COLUMN_RADIUS: f32 = 8.0;
/// The height of the chip's row.
pub const CHIP_H: f32 = 20.0;
/// The height of a column, and of the strip: 4 above the date, the date, 2, the marker, 2, the
/// title's row, 2, the chip and 6 below.
pub const HEIGHT: f32 = 94.0;
/// The gap between a button and the strip.
pub const BUTTON_GAP: f32 = 4.0;

/// The room over the date, under the column's top edge.
const TOP: f32 = 4.0;
/// The height of the title's row.
const TITLE_H: f32 = 18.0;
/// The gap between the rows of a column.
const ROW_GAP: f32 = 2.0;
/// The room beside a column's content.
const SIDE: f32 = 4.0;
/// An offset closer than this to an end counts as at it, in logical px.
const EPS: f32 = 0.5;
/// The source of a drag that began on the strip between or beyond the columns.
const NO_POINT: usize = usize::MAX;

const DATE_SIZE: f32 = 11.5;
const TITLE_SIZE: f32 = 12.5;

/// One dated point: the caller's `key` for it, the date shown above the marker, the title shown
/// below it, and optionally the sentence a screen reader says. `#[non_exhaustive]`: build it
/// with [`Point::new`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Point<K> {
    /// What the point stands for: a session id. The selection follows it when the points change.
    pub key: K,
    /// The date, as the strip shows it ("1 Dec").
    pub date: String,
    /// The title, as the strip shows it; longer than [`TITLE_MAX`] it is cut with an ellipsis.
    pub title: String,
    /// What a screen reader says, when it is not "date, title".
    pub spoken: Option<String>,
}

impl<K> Point<K> {
    /// A point with this key, date and title.
    pub fn new(key: K, date: impl Into<String>, title: impl Into<String>) -> Point<K> {
        Point {
            key,
            date: date.into(),
            title: title.into(),
            spoken: None,
        }
    }

    /// The same point, named for a screen reader as `spoken` ("1 December, Zoom Workplace,
    /// available").
    pub fn spoken(mut self, spoken: impl Into<String>) -> Point<K> {
        self.spoken = Some(spoken.into());
        self
    }

    /// What a screen reader says for this point: [`spoken`](Self::spoken), or the date and the
    /// title joined by a comma.
    pub fn spoken_name(&self) -> String {
        match &self.spoken {
            Some(s) => s.clone(),
            None if self.date.is_empty() => self.title.clone(),
            None if self.title.is_empty() => self.date.clone(),
            None => format!("{}, {}", self.date, self.title),
        }
    }
}

/// What is under a point of the strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Hit {
    /// The column of this point.
    Point(usize),
    /// The Earlier button, enabled or not.
    Earlier,
    /// The Later button, enabled or not.
    Later,
    /// The strip, where there is no column (beyond the last, when the points are few).
    Strip,
    /// Nothing of the timeline.
    Nothing,
}

/// What an event did, for the caller to act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    /// The event was not the timeline's: a key it does not use, a move with nothing held.
    Unused,
    /// The timeline took the event and nothing visible changed.
    Handled,
    /// Something visible changed (a hover, a press look); redraw.
    Redraw,
    /// The strip scrolled; redraw. The selection is as it was.
    Scrolled,
    /// The selection changed to another point ([`Timeline::selected`]); redraw. It may have
    /// scrolled too.
    Selected,
}

/// How the strip is drawn just now, from the caller's own state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The keyboard is on the strip: a focus ring round the selected column (the first one in
    /// view when nothing is selected).
    pub focused: bool,
    /// The palette is a high-contrast one the toolkit does not know by identity (the system's
    /// own contrast theme). [`HIGH_CONTRAST_LIGHT`] and [`HIGH_CONTRAST_DARK`] are known.
    pub high_contrast: bool,
}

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

    fn rows(&self) -> Rows {
        Rows {
            row_h: self.column_w,
            view: self.strip.w,
            count: self.count,
            scroll: self.shown,
        }
    }
}

/// A timeline's points and everything it remembers between events. `K` is the caller's own
/// type for what a point stands for.
#[derive(Clone, Debug)]
pub struct Timeline<K> {
    points: Vec<Point<K>>,
    selected: Option<usize>,
    hover: Hit,
    pressed: Hit,
    drag: Drag<usize, ()>,
    /// Where a pan began: the pointer's x and the offset then.
    pan: (f32, f64),
    scroll: ScrollArea,
    /// The next layout with room scrolls to the newest point.
    fresh: bool,
    /// The strip width of the last layout.
    seen_w: f32,
    /// The column width, based on the last view and, with snapping, the current point count.
    column_w: f32,
    /// The last scroll was a jump to glide over; direct input clears it.
    glide: bool,
    snap_to_columns: bool,
    snap_motion: SnapMotion,
    scrolled: bool,
    /// The offset before the first movement of a wheel gesture that is still in progress.
    wheel_start: Option<f64>,
    earlier_button: IconButton,
    later_button: IconButton,
}

impl<K: Clone + Eq + Hash> Default for Timeline<K> {
    fn default() -> Timeline<K> {
        Timeline::new()
    }
}

/// `v` as it is, or 0 when it is not a finite number.
fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

fn column_width(strip_w: f32, count: usize) -> f32 {
    (strip_w / count.max(1) as f32).max(MIN_COLUMN)
}

/// What counts as hovered for a hit: a disabled button and the bare strip do not.
fn hovering(layout: &Layout, hit: Hit) -> Hit {
    match hit {
        Hit::Earlier if !layout.can_earlier => Hit::Nothing,
        Hit::Later if !layout.can_later => Hit::Nothing,
        Hit::Strip => Hit::Nothing,
        hit => hit,
    }
}

impl<K> Timeline<K> {
    /// The points, in order: the first is the oldest, at the left.
    pub fn points(&self) -> &[Point<K>] {
        &self.points
    }

    /// The index of the selected point.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// The key of the selected point.
    pub fn selected_key(&self) -> Option<&K> {
        self.selected
            .and_then(|i| self.points.get(i))
            .map(|p| &p.key)
    }

    /// What the pointer is over, as [`hover`](Timeline::hover) last saw it. A disabled button is
    /// not hovered.
    pub fn hovered(&self) -> Hit {
        self.hover
    }

    /// What a held press began on, or [`Hit::Nothing`].
    pub fn pressed(&self) -> Hit {
        self.pressed
    }

    /// Whether a press has moved past the threshold and is panning the strip.
    pub fn panning(&self) -> bool {
        self.drag.is_dragging()
    }

    /// The scroll area that holds the offset along the strip (horizontal only), for what it
    /// reports: [`ScrollArea::offset`], [`ScrollArea::max`].
    pub fn scroll_area(&self) -> &ScrollArea {
        &self.scroll
    }

    /// The Earlier and the Later button: their glyphs, their names, and
    /// [`IconButton::over`] for the tooltip.
    pub fn buttons(&self) -> (&IconButton, &IconButton) {
        (&self.earlier_button, &self.later_button)
    }
}

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl<K: Clone + Eq + Hash> crate::press::LetGo for Timeline<K> {
    fn let_go(&mut self) -> bool {
        self.cancel()
    }
}

impl<K: Clone + Eq + Hash> Timeline<K> {
    /// A timeline with no points, whose buttons are named "Earlier" and "Later".
    pub fn new() -> Timeline<K> {
        Timeline {
            points: Vec::new(),
            selected: None,
            hover: Hit::Nothing,
            pressed: Hit::Nothing,
            drag: Drag::new(),
            pan: (0.0, 0.0),
            scroll: ScrollArea::new(),
            fresh: true,
            seen_w: 0.0,
            column_w: 0.0,
            glide: false,
            snap_to_columns: false,
            snap_motion: SnapMotion::default(),
            scrolled: false,
            wheel_start: None,
            earlier_button: IconButton::new(glyph::BACK, "Earlier"),
            later_button: IconButton::new(glyph::FORWARD, "Later"),
        }
    }

    /// The same, with the buttons named `earlier` and `later` (a tooltip's text and a screen
    /// reader's name), for an application in another language.
    pub fn button_names(
        mut self,
        earlier: impl Into<String>,
        later: impl Into<String>,
    ) -> Timeline<K> {
        self.earlier_button = IconButton::new(glyph::BACK, earlier);
        self.later_button = IconButton::new(glyph::FORWARD, later);
        self
    }

    /// Enables snapping at the end of a pan or a wheel gesture. The pan follows the pointer
    /// until [`release`](Self::release) or [`cancel`](Self::cancel). Wheel deltas scroll freely
    /// until the caller calls [`finish_wheel`](Self::finish_wheel). The strip settles at the
    /// nearest column's left edge or at the scroll limit, whichever is closer. The scroll
    /// limit is a resting place even when the strip's width leaves a partial column. Exactly
    /// halfway between two resting places, the strip settles towards the newer points. If the
    /// nearest place is where the wheel gesture started, a net movement of at least 8 logical
    /// pixels or a tenth of a column width, whichever is larger, advances to the next resting
    /// place in that direction.
    ///
    /// Snapping is off by default. [`glided`](Self::glided) animates the move with the same
    /// motion as a page. Without it, the strip moves to the edge at once.
    pub fn snap_to_columns(mut self, enabled: bool) -> Self {
        if enabled != self.snap_to_columns {
            self.snap_motion.reset_for_toggle();
            self.snap_to_columns = enabled;
            self.scrolled = false;
            self.wheel_start = None;
            if enabled {
                self.update_scroll_content();
            }
        }
        self
    }

    /// The width of a strip, the two buttons included, that shows `n` columns at the least
    /// width: `n * MIN_COLUMN` and the two buttons with their gaps. 780 for six.
    pub fn width_for(n: usize) -> f32 {
        n as f32 * MIN_COLUMN + 2.0 * (icon_button::SIZE + BUTTON_GAP)
    }

    /// Replaces the points. The selection follows its key to the point's new place; when the
    /// selected key is no longer there the selection is gone and the answer is `true` (there is
    /// no [`Outcome::Selected`] for it: the caller learns it here). `false` otherwise. A press
    /// or drag on a point that moved is cancelled as in [`Self::cancel`]. When points first
    /// fill an empty list, the next layout with room scrolls to the newest point again.
    /// With snapping on, use [`Self::take_scrolled`] to see whether this call moved the strip.
    pub fn set_points(&mut self, points: Vec<Point<K>>) -> bool {
        let before = self.scroll.offset().0;
        let mut index: HashMap<&K, usize> = HashMap::with_capacity(points.len());
        for (i, p) in points.iter().enumerate() {
            index.entry(&p.key).or_insert(i);
        }
        let mut lost = false;
        let selected = match self.selected_key() {
            Some(key) => {
                let found = index.get(key).copied();
                lost = found.is_none();
                found
            }
            None => None,
        };
        let same_source = |source: usize| {
            source == NO_POINT
                || (source < points.len()
                    && self.points.get(source).map(|p| &p.key) == Some(&points[source].key))
        };
        let keep_press = match self.pressed {
            Hit::Point(i) => same_source(i),
            _ => true,
        };
        if self.points.is_empty() && !points.is_empty() {
            self.fresh = true;
        }
        self.points = points;
        let wheel_start = if self.set_selected(selected) {
            self.wheel_start.take()
        } else {
            None
        };
        self.hover = Hit::Nothing;
        self.update_scroll_content();
        if !keep_press {
            self.cancel();
        }
        if let Some(start) = wheel_start {
            self.snap_scroll((!lost).then_some(start));
        }
        self.record_scroll(before);
        lost
    }

    fn update_scroll_content(&mut self) {
        let n = self.points.len();
        // Before the first layout the caller has yet to supply a view.
        if self.snap_to_columns && self.column_w > 0.0 {
            self.column_w = column_width(self.scroll.view().0 as f32, n);
        }
        if self
            .scroll
            .set_content((f64::from(n as f32 * self.column_w), f64::from(HEIGHT)))
        {
            self.snap_motion.end_wheel_glide(true);
            self.wheel_start = None;
        }
    }

    fn set_selected(&mut self, selected: Option<usize>) -> bool {
        let changed = self.selected != selected;
        self.selected = selected;
        changed
    }

    /// Selects point `i` and brings it into view (as far as the last layout knows the width).
    /// Returns whether the selection changed; `false` for an index past the last point.
    /// With snapping enabled, revealing a different point settles at a resting place that
    /// keeps it in view. Selecting the same point again uses the wheel's resting place if
    /// the point will fit there and reveals it otherwise. An unknown point ends a pending
    /// gesture as [`Self::finish_wheel`] does. With snapping on, use
    /// [`Self::take_scrolled`] to tell whether the call moved the strip.
    pub fn select(&mut self, i: usize) -> bool {
        let before = self.scroll.offset().0;
        let changed = if i < self.points.len() {
            self.select_with(self.current_rows(), i).0
        } else {
            self.finish_wheel();
            false
        };
        self.record_scroll(before);
        changed
    }

    /// Selects the point with `key` and brings it into view, for a list the application shows
    /// beside the strip, or a new list of the same points. Returns whether there is such a
    /// point; the key of the first one counts when keys repeat. Finishes a pending wheel
    /// gesture as [`Self::select`] does. When snapping is on, [`Self::take_scrolled`] reports
    /// whether the call moved the strip.
    pub fn select_key(&mut self, key: &K) -> bool {
        match self.points.iter().position(|p| &p.key == key) {
            Some(i) => {
                self.select(i);
                true
            }
            None => {
                let before = self.scroll.offset().0;
                self.finish_wheel();
                self.record_scroll(before);
                false
            }
        }
    }

    /// Lays out the strip in `area`: the buttons at its two ends, the strip between them,
    /// [`HEIGHT`] tall from the area's top. The first layout with room after the points arrive
    /// scrolls to the newest point (and then to the selected one, if there is one), once; a
    /// layout whose width changed brings the selected point into view; any other layout leaves
    /// the scroll where the person put it. A rectangle with a side that is not a number counts
    /// as 0 on that side.
    pub fn layout(&mut self, area: Rect) -> Layout {
        let area = Rect::new(
            finite(area.x),
            finite(area.y),
            finite(area.w).max(0.0),
            finite(area.h).max(0.0),
        );
        let n = self.points.len();
        let edge = icon_button::SIZE + BUTTON_GAP;
        let strip = Rect::new(
            area.x + edge,
            area.y,
            (area.w - 2.0 * edge).max(0.0),
            HEIGHT,
        );
        let column_w = column_width(strip.w, n);
        self.column_w = column_w;
        let clamped = self
            .scroll
            .set_view((f64::from(strip.w), f64::from(HEIGHT)));
        if self
            .scroll
            .set_content((f64::from(n as f32 * column_w), f64::from(HEIGHT)))
            || clamped
        {
            self.snap_motion.end_wheel_glide(true);
        }
        if self.fresh && n > 0 && strip.w > 0.0 {
            self.fresh = false;
            self.seen_w = strip.w;
            self.scroll.scroll_to((self.scroll.max().0, 0.0));
            if let Some(i) = self.selected {
                self.reveal(i);
            }
            self.glide = false;
            self.snap_motion = SnapMotion::default();
        } else if strip.w != self.seen_w {
            self.seen_w = strip.w;
            if let Some(i) = self.selected {
                self.reveal(i);
            }
        }
        let offset = self.scroll.offset().0 as f32;
        let max_offset = self.scroll.max().0 as f32;
        let (can_earlier, can_later) = page_availability(n, offset, max_offset);
        Layout {
            area,
            strip,
            earlier: icon_button::rect(area.x, area.y + (HEIGHT - icon_button::SIZE) / 2.0),
            later: icon_button::rect(
                area.right() - icon_button::SIZE,
                area.y + (HEIGHT - icon_button::SIZE) / 2.0,
            ),
            column_w,
            can_earlier,
            can_later,
            count: n,
            offset,
            max_offset,
            shown: offset,
        }
    }

    /// `layout` with the offset the columns are drawn at carried by `anim` under the name `id`:
    /// after paging, revealing a point or snapping, the offset glides to its new value
    /// ([`fluent::MOVE_LARGE`]). Under reduced motion the shown offset is always the target.
    /// Draw and hit-test the layout this returns. The caller keeps its animator's frames
    /// (`begin_frame`, `end_frame`) and asks for the next frame while it says so.
    /// With snapping enabled, wheel deltas move the strip directly during a glide while the
    /// remaining difference eases away on the original glide's timing.
    /// A new pan during a snap glide starts from the last shown offset and follows the pointer.
    pub fn glided(&self, layout: Layout, anim: &mut Animator, id: impl AsId) -> Layout {
        let id = id.as_id();
        let restart = self.snap_motion.take_restart();
        let shown = if self.glide {
            if let Some(restart) = restart {
                anim.set(id, restart);
            }
            if let Some(previous) = self.snap_motion.take_wheel_origin() {
                anim.value_with_shifted_target(id, previous, layout.offset, fluent::MOVE_LARGE)
            } else {
                anim.value(id, layout.offset, fluent::MOVE_LARGE)
            }
        } else {
            anim.set(id, layout.offset);
            layout.offset
        };
        let shown = finite(shown).clamp(0.0, layout.max_offset.max(0.0));
        if self.snap_to_columns {
            self.snap_motion.record(shown);
        }
        Layout { shown, ..layout }
    }

    /// What is at `x, y` in `layout`: [`Layout::hit`].
    pub fn hit(&self, layout: &Layout, x: f32, y: f32) -> Hit {
        layout.hit(x, y)
    }

    /// The pointer moved to `x, y` with no button held (a held one goes to
    /// [`move_to`](Self::move_to)): records what it is over. A disabled button is not hovered.
    /// Returns whether that changed, so the caller redraws only then.
    pub fn hover(&mut self, layout: &Layout, x: f32, y: f32) -> bool {
        self.set_hover(hovering(layout, layout.hit(x, y)))
    }

    /// The pointer left the window or the strip. Returns whether a hover was cleared.
    pub fn leave(&mut self) -> bool {
        self.set_hover(Hit::Nothing)
    }

    fn set_hover(&mut self, hit: Hit) -> bool {
        let changed = self.hover != hit;
        self.hover = hit;
        changed
    }

    /// The button went down at `x, y`. Remembers what it went down on and, on a column or the
    /// bare strip, arms a pan. Returns what was hit, for the caller to take the focus on; a
    /// press on a disabled button is still [`Hit::Earlier`] or [`Hit::Later`], and does nothing
    /// when it is released. With snapping on, a press received while a pan is still held
    /// ends it and returns [`Hit::Nothing`]. A press after release or cancellation arms as
    /// usual. [`Self::take_scrolled`] reports whether ending the pan moved the strip.
    pub fn press(&mut self, layout: &Layout, x: f32, y: f32) -> Hit {
        if self.snap_to_columns && self.panning() {
            self.cancel_replacement_press(layout, x, y);
            return Hit::Nothing;
        }
        self.cancel();
        let hit = layout.hit(x, y);
        match hit {
            Hit::Point(i) => {
                self.drag.press(x, y, i, layout.parts(i).column);
                self.pan = (x, f64::from(layout.offset));
                self.pressed = hit;
            }
            Hit::Strip => {
                self.drag.press(x, y, NO_POINT, layout.strip);
                self.pan = (x, f64::from(layout.offset));
                self.pressed = hit;
            }
            Hit::Earlier | Hit::Later => self.pressed = hit,
            _ => {}
        }
        self.hover = hovering(layout, hit);
        hit
    }

    /// The pointer moved to `x, y` with a button held. While a press on a column or the strip
    /// has passed the threshold, the strip follows the pointer ([`Outcome::Scrolled`]); the
    /// selection never changes. Before that, and for a press on a button, it keeps the hover
    /// ([`Outcome::Redraw`] when that changed, [`Outcome::Handled`] when not). With no press
    /// held (none was made, it was cancelled, or it was released) it is [`Outcome::Unused`]:
    /// the caller tracks a pointer with no button down with [`hover`](Self::hover).
    pub fn move_to(&mut self, layout: &Layout, x: f32, y: f32) -> Outcome {
        match self.drag.move_to(x, y) {
            step @ (Step::Started | Step::Moved) => {
                let shown = if step == Step::Started && self.snap_motion.active {
                    self.shown_while_gliding()
                } else {
                    None
                };
                self.snap_motion.end_wheel_glide(true);
                if let Some(shown) = shown {
                    self.pan.1 = shown;
                    self.snap_motion.restart_from(shown);
                }
                self.glide = false;
                self.snap_motion.active = false;
                self.wheel_start = None;
                self.hover = Hit::Nothing;
                let to = self.pan.1 - f64::from(x - self.pan.0);
                if self.scroll.set_offset((to, 0.0)) || shown.is_some() {
                    Outcome::Scrolled
                } else {
                    Outcome::Handled
                }
            }
            Step::Nothing => {
                if self.pressed == Hit::Nothing {
                    Outcome::Unused
                } else if self.hover(layout, x, y) {
                    Outcome::Redraw
                } else {
                    Outcome::Handled
                }
            }
        }
    }

    /// The button went up at `x, y`. A press that never passed the threshold and is released on
    /// the column it began on selects that point ([`Outcome::Selected`]); released on
    /// another column or off the strip, it selects nothing. A click on the same column ends a
    /// pending wheel gesture as [`Self::select`] does. When the point was already selected,
    /// the result is [`Outcome::Scrolled`] if the offset moved and [`Outcome::Handled`] otherwise.
    /// A pan keeps the selection and returns [`Outcome::Scrolled`] when the strip snaps to an
    /// edge. A press on Earlier or Later
    /// released on the same button pages the strip ([`Outcome::Scrolled`]), or
    /// [`Outcome::Handled`] when the button is disabled. With no press held it is
    /// [`Outcome::Unused`].
    pub fn release(&mut self, layout: &Layout, x: f32, y: f32) -> Outcome {
        let hit = layout.hit(x, y);
        let pressed = std::mem::replace(&mut self.pressed, Hit::Nothing);
        self.set_hover(hovering(layout, hit));
        match self.drag.release() {
            Release::Click(source) => {
                if source != NO_POINT && source < self.points.len() && hit == Hit::Point(source) {
                    let (changed, moved) = if self.wheel_start.is_some() {
                        self.select_with(self.current_rows(), source)
                    } else {
                        (self.set_selected(Some(source)), false)
                    };
                    match (changed, moved) {
                        (true, _) => Outcome::Selected,
                        (false, true) => Outcome::Scrolled,
                        (false, false) => Outcome::Handled,
                    }
                } else {
                    Outcome::Redraw
                }
            }
            Release::Drop { .. } | Release::Cancel(_) => {
                if self.snap_to_columns && self.snap_scroll(None) {
                    Outcome::Scrolled
                } else {
                    Outcome::Redraw
                }
            }
            Release::Nothing => match pressed {
                Hit::Earlier | Hit::Later if hit == pressed => {
                    let moved = if pressed == Hit::Earlier {
                        self.earlier(layout)
                    } else {
                        self.later(layout)
                    };
                    if moved {
                        Outcome::Scrolled
                    } else {
                        Outcome::Handled
                    }
                }
                Hit::Earlier | Hit::Later => Outcome::Redraw,
                _ => Outcome::Unused,
            },
        }
    }

    /// Drops a held press or a pan without selecting or paging: for Escape and for
    /// [`host::Event::PressLost`](crate::host::Event::PressLost). An active pan settles at a
    /// column edge when snapping is enabled. Returns whether a press or pan was held, so the
    /// caller redraws.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) -> bool {
        let snap = self.snap_to_columns && self.panning();
        let was = self.drag.cancel().is_some() || self.pressed != Hit::Nothing;
        self.pressed = Hit::Nothing;
        if snap {
            self.snap_scroll(None);
        }
        was
    }

    /// A key: Left and Right move the selection one point, Home and End to the first and the
    /// last, Page Up and Page Down by a viewful of columns, and the point is brought into view.
    /// With no selection the first of these selects the first or the last point as
    /// [`Rows::nav`] says. The selection stops at the ends ([`Outcome::Handled`]). A key with
    /// Ctrl, Alt or Control held, Up, Down and every other key are [`Outcome::Unused`], and so
    /// is every key with no points. A handled key ends a pending wheel gesture as
    /// [`Self::select`] does.
    pub fn key(&mut self, layout: &Layout, key: KeyName, mods: Mods) -> Outcome {
        if mods.ctrl || mods.alt || mods.control || self.points.is_empty() {
            return Outcome::Unused;
        }
        let nav = match key {
            KeyName::Left => Nav::Up,
            KeyName::Right => Nav::Down,
            KeyName::Home => Nav::Home,
            KeyName::End => Nav::End,
            KeyName::PageUp => Nav::PageUp,
            KeyName::PageDown => Nav::PageDown,
            _ => return Outcome::Unused,
        };
        let mut rows = layout.rows();
        rows.count = self.points.len();
        rows.scroll = self.scroll.offset().0 as f32;
        let Some(to) = rows.nav(self.selected, nav) else {
            return Outcome::Unused;
        };
        let (changed, moved) = self.select_with(rows, to);
        if changed {
            Outcome::Selected
        } else if moved {
            Outcome::Scrolled
        } else {
            Outcome::Handled
        }
    }

    /// A wheel turn, `(across, down)` as the host gives it: a notch down scrolls the strip
    /// along, as a sideways turn does. Returns whether the strip moved. With snapping enabled,
    /// pass all the deltas in a gesture here and then call [`finish_wheel`](Self::finish_wheel).
    /// During a glide, each delta moves the target and the shown offset together without
    /// restarting the ease. Call [`Self::finish_wheel`] immediately for a discrete notch
    /// to settle it at a resting place.
    pub fn wheel(&mut self, across: f64, down: f64) -> bool {
        let before = self.scroll.offset().0;
        let glide = self.snap_motion.follows_wheel() || self.shown_while_gliding().is_some();
        let moved = self.scroll.wheel(across, down, true);
        if moved {
            if glide {
                self.snap_motion.follow_wheel_from(before as f32);
            }
            self.glide = glide;
            self.snap_motion.active = glide;
            if self.snap_to_columns && !self.panning() {
                self.wheel_start.get_or_insert(before);
            }
        }
        moved
    }

    /// Ends a wheel gesture and returns whether snapping moved the strip. Call when the input
    /// source reports the end of scrolling, or after a short idle period measured by the
    /// caller, for example 120 ms after the last wheel event. The timeline receives only the
    /// deltas and keeps no timer. Hosts should call this immediately after each discrete
    /// notch. See [`snap_to_columns`](Self::snap_to_columns) for the minimum net movement that
    /// advances from the starting edge.
    ///
    /// Returns `false` if snapping did not move the offset. If the wheel already reached its
    /// resting place, any glide keeps its timing. A pan or another scroll such as a page
    /// supersedes pending wheel movement. Handled navigation,
    /// explicit selection and selection clicks end it as in [`Self::select`].
    pub fn finish_wheel(&mut self) -> bool {
        let Some(start) = self.wheel_start.take() else {
            self.snap_motion.end_wheel_glide(false);
            return false;
        };
        self.snap_scroll(Some(start))
    }

    /// Pages towards the oldest: the strip moves back by a viewful of columns less one (at
    /// least one column), to a column's left edge, so one column stays in view for context. The
    /// selection stays. Returns whether the strip moved; `false` when the first column is
    /// wholly in view already. For a click on the button and for Enter or Space on it.
    pub fn earlier(&mut self, layout: &Layout) -> bool {
        let w = f64::from(layout.column_w);
        let offset = self.scroll.offset().0;
        if w.is_nan() || w <= 0.0 || offset <= f64::from(EPS) {
            return false;
        }
        let step = self.step(layout);
        let edge = (offset / w - 1e-3).ceil();
        self.page_to(((edge - step).max(0.0)) * w)
    }

    /// Pages towards the newest, as [`earlier`](Self::earlier) pages towards the oldest.
    pub fn later(&mut self, layout: &Layout) -> bool {
        let w = f64::from(layout.column_w);
        let offset = self.scroll.offset().0;
        let max = self.scroll.max().0;
        if w.is_nan() || w <= 0.0 || offset >= max - f64::from(EPS) {
            return false;
        }
        let step = self.step(layout);
        let edge = (offset / w + 1e-3).floor();
        self.page_to(((edge + step) * w).min(max))
    }

    /// How many columns a page moves: a viewful less one, never fewer than one.
    fn step(&self, layout: &Layout) -> f64 {
        layout.rows().page().saturating_sub(1).max(1) as f64
    }

    fn page_to(&mut self, to: f64) -> bool {
        let moved = self.scroll.scroll_to((to, 0.0));
        if moved {
            self.snap_motion.end_wheel_glide(true);
            self.glide = true;
            self.snap_motion.active = false;
            self.wheel_start = None;
        }
        moved
    }
}

#[cfg(test)]
#[path = "timeline_tests.rs"]
mod tests;

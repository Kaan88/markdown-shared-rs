//! The mouse on a scrollbar: a thumb that is dragged and a track that pages. [`BarPointer`] is the
//! model; it works on any pair of bars, so a list built on [`rows::Rows`](crate::rows::Rows) or
//! [`sections::Sections`](crate::sections::Sections), a bare [`scrollbar`](super::scrollbar) and
//! a [`ScrollArea`](crate::scrollarea::ScrollArea) all use the same one.
//!
//! The caller owns the events, the bars and the offset. Every call is given the bars as they are
//! now (the pair [`scrollbars`](super::scrollbars), [`Viewport::bars`](crate::viewport::Viewport::bars)
//! and [`ScrollArea::bars`](crate::scrollarea::ScrollArea::bars) return, vertical first) and a
//! [`Viewport`] to scroll; nothing is stored about where the bars are, so a resize or a scroll
//! needs no telling. No clock is read: `now` comes in, and the one deadline (the next page of a
//! held track) is read back with [`BarPointer::deadline`].
//!
//! What a call answers is a [`BarOutcome`], in the style of the popups: `over` says the event is
//! the bar's and must not reach what is under it, `changed` says to draw again, `scrolled` says
//! the offset moved. [`BarOutcome::underneath`] clears the hover of the row under a bar.
//!
//! **The thumb.** A press on the thumb holds it at the point where it was taken, and moves
//! nothing: the content does not jump. Once the pointer has moved along the bar, the offset
//! follows it in proportion, and keeps following when the pointer leaves the bar and the window
//! (every move and the release are then `over`). The proportion is worked out in `f64` from the
//! bars the caller gives on that call, so content of a hundred million pixels drags exactly.
//!
//! **The track.** A press on the track beside the thumb pages once towards the press, by the
//! view less an overlap ([`BarPointer::overlap`], 0 unless set), and a held press repeats: after
//! [`REPEAT_DELAY`], then every [`REPEAT_INTERVAL`] ([`BarPointer::timing`] changes both). Those
//! are the classic Windows scroll bar's first delay and repeat rate (the values Wine's
//! `scroll.c` uses); the system's own setting is not read. The repeat stops for good when the
//! thumb reaches the pointer or the offset reaches the end: moving the pointer back past the
//! thumb does not start it again, only a new press does.
//!
//! **Lost presses.** [`BarPointer::cancel`] drops the hold and the deadline and keeps the
//! offset, for a window that lost the keyboard in the middle of a drag (winit sends no release
//! then). A release that arrives later is ignored, because nothing is held.
//!
//! With the feature `host`, [`BarPointer::input_event`] and [`BarPointer::on_timer`] take the
//! window's [`Cx`](crate::host::Cx) and do all of the above, timer included, in two calls.
//!
//! Recipe for a list that is not a `ScrollArea`: each event, build a `Viewport` from the list's
//! content length, view length and scroll, `Viewport::new((0.0, content), (0.0, view))` and
//! `offset.1 = scroll`, pass `(rows.thumb(area), None)` or
//! `scrollbars_inset(area, (0.0, content), (0.0, view), (0.0, scroll), corner_ends(12.0))` as the
//! bars (and draw the same pair with [`draw_pair`]), and write `vp.offset.1` back when the
//! outcome is `scrolled`. A caller with a [`SmoothScroll`](super::SmoothScroll) builds the
//! viewport from its `target_f64`, and when `scrolled` calls `jump_to` while
//! [`dragging`](BarPointer::dragging) is `Some` and `scroll_to` otherwise, so a page may glide.
//!
//! Deliberately not here: reading the system's repeat rate, momentum, the keyboard (a
//! [`ScrollArea`](crate::scrollarea::ScrollArea) has its keys), a rectangle remembered between
//! calls, and any change to the four scrollbars a text area, the palette, the settings form and
//! the plan list drive for themselves.

use std::time::{Duration, Instant};

use super::{draw_hscrollbar, draw_hscrollbar_animated, draw_scrollbar};
use super::{draw_scrollbar_animated, hscrollbar, scrollbar};
use crate::anim::{Animator, AsId};
use crate::gfx::{Painter, Rect};
use crate::theme::Palette;
use crate::viewport::Viewport;

/// How long a held track waits before it pages again: 200 ms, the first delay of the classic
/// Windows scroll bar (Wine's `scroll.c` has the same).
pub const REPEAT_DELAY: Duration = Duration::from_millis(200);

/// How often a held track pages once it repeats: 50 ms, the classic Windows scroll bar's rate.
pub const REPEAT_INTERVAL: Duration = Duration::from_millis(50);

/// The name of the timer [`BarPointer::input_event`] sets for the repeat. One pointer holds one
/// bar at a time, so several bars on a screen may share it; give each pointer its own with
/// [`BarPointer::timer_name`] when they must not.
pub const BAR_TIMER: &str = "mdshared-ui.scroll.bar";

/// A pair of bars as the geometry gives them: the vertical one first, then the horizontal one,
/// each its track and thumb or `None` when the content fits that way.
pub type Bars = (Option<(Rect, Rect)>, Option<(Rect, Rect)>);

/// Which bar: the one the content moves down along (vertical), or across (horizontal).
///
/// Exhaustive on purpose: a view has two axes and no more will come.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Bar {
    /// The vertical bar, at the right.
    Down,
    /// The horizontal bar, along the bottom.
    Across,
}

/// What a point is on: the thumb, or the track before or after it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum BarHit {
    /// The thumb of the bar.
    Thumb(Bar),
    /// The track above (vertical) or to the left of (horizontal) the thumb.
    Before(Bar),
    /// The track below or to the right of the thumb.
    After(Bar),
}

impl BarHit {
    /// The bar this is on.
    pub fn bar(self) -> Bar {
        match self {
            BarHit::Thumb(b) | BarHit::Before(b) | BarHit::After(b) => b,
        }
    }
}

/// What a pointer event meant to the bars. The default is "nothing": not over, nothing changed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[non_exhaustive]
#[must_use = "when `over` is true the event must not reach what is under the bar"]
pub struct BarOutcome {
    /// The event is the bar's (the point is on it, or the bar holds the pointer): do not pass it
    /// on to what is under it.
    pub over: bool,
    /// What the bars draw changed (the hover, a thumb taken or let go): draw again.
    pub changed: bool,
    /// The offset moved: draw the content again, and write it back if it is kept elsewhere.
    pub scrolled: bool,
}

impl BarOutcome {
    fn new(over: bool, changed: bool, scrolled: bool) -> BarOutcome {
        BarOutcome {
            over,
            changed,
            scrolled,
        }
    }

    /// What the pointer is on underneath the bar: `hit` when the bar does not have the point,
    /// `None` when it does. Store the answer as the hover of the row below, and its highlight
    /// goes out as the pointer comes onto the bar.
    pub fn underneath<K>(self, hit: Option<K>) -> Option<K> {
        if self.over { None } else { hit }
    }

    /// The same as `over`: the event must not be passed on.
    pub fn taken(self) -> bool {
        self.over
    }

    /// Whether to draw again: the bars changed or the offset moved.
    pub fn redraw(self) -> bool {
        self.changed || self.scrolled
    }
}

/// The track and thumb of `bar` in `bars`, if it shows.
fn pair(bars: Bars, bar: Bar) -> Option<(Rect, Rect)> {
    match bar {
        Bar::Down => bars.0,
        Bar::Across => bars.1,
    }
}

/// A rectangle's start and length along `bar`'s axis.
fn span(bar: Bar, r: Rect) -> (f32, f32) {
    match bar {
        Bar::Down => (r.y, r.h),
        Bar::Across => (r.x, r.w),
    }
}

/// The point's coordinate along `bar`'s axis.
fn coord(bar: Bar, x: f32, y: f32) -> f32 {
    match bar {
        Bar::Down => y,
        Bar::Across => x,
    }
}

fn finite(x: f32, y: f32) -> bool {
    x.is_finite() && y.is_finite()
}

/// What `(x, y)` is on in `bars`: the thumb, or the track before or after it, of the vertical
/// bar first. A hit is the track's rectangle containing the point, so the 12 px square where the
/// two bars would meet belongs to neither. A point that is not a number is on nothing.
pub fn bar_at(bars: Bars, x: f32, y: f32) -> Option<BarHit> {
    if !finite(x, y) {
        return None;
    }
    for bar in [Bar::Down, Bar::Across] {
        let Some((track, thumb)) = pair(bars, bar) else {
            continue;
        };
        if !track.contains(x, y) {
            continue;
        }
        return Some(if thumb.contains(x, y) {
            BarHit::Thumb(bar)
        } else if coord(bar, x, y) < span(bar, thumb).0 {
            BarHit::Before(bar)
        } else {
            BarHit::After(bar)
        });
    }
    None
}

/// `ends` as a length that fits: 0 for anything that is not a number or is negative.
fn clean(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// [`scrollbars`](super::scrollbars) with each track shortened by `ends` at both ends of its
/// length, so a bar in a card with rounded corners stops short of them. With `ends` 0 (or
/// nothing, negative or not a number) it is `scrollbars` exactly. An `ends` too large for the
/// bar is held at what leaves a track of the least length a bar has (20 px). Sizes and offsets
/// are `(across, down)`.
pub fn scrollbars_inset(
    area: Rect,
    content: (f32, f32),
    view: (f32, f32),
    offset: (f32, f32),
    ends: f32,
) -> Bars {
    let down = scrollbar(area, content.1, view.1, offset.1);
    let across = hscrollbar(area, content.0, view.0, offset.0);
    if down.is_none() && across.is_none() {
        return (None, None);
    }
    let both = down.is_some() && across.is_some();
    let corner = if both { 12.0 } else { 0.0 };
    let room = |len: f32| ((len - corner - 24.0) / 2.0).max(0.0);
    let ends = clean(ends);
    let down = down.and_then(|_| {
        let e = ends.min(room(area.h));
        scrollbar(
            Rect::new(area.x, area.y + e, area.w, area.h - corner - 2.0 * e),
            content.1,
            view.1,
            offset.1,
        )
    });
    let across = across.and_then(|_| {
        let e = ends.min(room(area.w));
        hscrollbar(
            Rect::new(area.x + e, area.y, area.w - corner - 2.0 * e, area.h),
            content.0,
            view.0,
            offset.0,
        )
    });
    (down, across)
}

/// The `ends` that keeps a bar wholly on the straight edge of a card with corners of `radius`:
/// the radius less the 2 px a track already stands in from the end of its area. 0 for a radius
/// that is smaller, negative or not a number.
pub fn corner_ends(radius: f32) -> f32 {
    if radius.is_finite() {
        (radius - 2.0).max(0.0)
    } else {
        0.0
    }
}

/// Draws both bars of `bars`, each wider with a faint track when its `active` flag is set (hovered
/// or held, as [`BarPointer::active`] says). At rest it draws what
/// [`draw_bars`](crate::scrollarea::draw_bars) draws.
pub fn draw_pair(p: &mut Painter, pal: &Palette, bars: Bars, active: (bool, bool)) {
    if let Some((track, thumb)) = bars.0 {
        draw_scrollbar(p, pal, track, thumb, active.0);
    }
    if let Some((track, thumb)) = bars.1 {
        draw_hscrollbar(p, pal, track, thumb, active.1);
    }
}

/// [`draw_pair`] with motion: each bar widens and fades over a few frames when it becomes
/// active. `id` names the pair in `anim`; the bars take `id` with `"down"` and `"across"`, as
/// [`draw_bars_animated`](crate::scrollarea::draw_bars_animated) does, so changing between the
/// two keeps the fade where it was.
pub fn draw_pair_animated(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    bars: Bars,
    active: (bool, bool),
) {
    let id = id.as_id();
    if let Some((track, thumb)) = bars.0 {
        draw_scrollbar_animated(p, pal, anim, id.with("down"), track, thumb, active.0);
    }
    if let Some((track, thumb)) = bars.1 {
        draw_hscrollbar_animated(p, pal, anim, id.with("across"), track, thumb, active.1);
    }
}

/// What a pointer holds.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Held {
    /// The thumb, taken `grab` px from its leading edge, at coordinate `start`; `moved` once the
    /// pointer has been anywhere else along the bar.
    Thumb {
        bar: Bar,
        grab: f64,
        start: f32,
        moved: bool,
    },
    /// The track on one side of the thumb (`after` is the far side), the pointer last seen at
    /// `at`. The repeat has ended for this press when the deadline is `None`.
    Track {
        bar: Bar,
        after: bool,
        at: (f32, f32),
    },
}

/// The pointer's part in a pair of scrollbars: which bar is hovered, which is held and how, and
/// the deadline of the next repeat. See the [module](self) for the rules.
///
/// It is plain state: `Copy`, no allocation, nothing about the bars' places.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BarPointer {
    held: Option<Held>,
    hovered: Option<Bar>,
    deadline: Option<Instant>,
    delay: Duration,
    interval: Duration,
    overlap: f64,
    /// The least a page moves, in px (1 unless `min_page` raised it).
    least: f64,
    timer: &'static str,
    /// Whether the host timer is set, so that it is cancelled once.
    armed: bool,
    /// A left press was taken elsewhere and is still down: the bars take no hover meanwhile.
    elsewhere: bool,
    /// A left press whose hold ended before its release: the thumb's bar disappeared, or
    /// [`end_hold`](Self::end_hold).
    vanished_down: bool,
    /// A right or middle press was taken on a bar and its release is still to come.
    other_down: bool,
}

impl Default for BarPointer {
    fn default() -> BarPointer {
        BarPointer::new()
    }
}

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl crate::press::LetGo for BarPointer {
    fn let_go(&mut self) -> bool {
        self.cancel()
    }
}

impl BarPointer {
    /// A pointer holding nothing, repeating after [`REPEAT_DELAY`] and then every
    /// [`REPEAT_INTERVAL`], paging by the whole view, on the timer [`BAR_TIMER`].
    pub const fn new() -> BarPointer {
        BarPointer {
            held: None,
            hovered: None,
            deadline: None,
            delay: REPEAT_DELAY,
            interval: REPEAT_INTERVAL,
            overlap: 0.0,
            least: 1.0,
            timer: BAR_TIMER,
            armed: false,
            elsewhere: false,
            vanished_down: false,
            other_down: false,
        }
    }

    /// The wait before a held track repeats, and the time between repeats after that.
    pub const fn timing(mut self, delay: Duration, interval: Duration) -> BarPointer {
        self.delay = delay;
        self.interval = interval;
        self
    }

    /// How much of the view a page keeps in view: a page is the view less `px` (at least 1 px,
    /// so a view smaller than the overlap still moves). Not a number or negative is 0.
    pub const fn overlap(mut self, px: f64) -> BarPointer {
        self.overlap = if px.is_finite() && px > 0.0 { px } else { 0.0 };
        self
    }

    /// The least a page moves, in px (at least 1): [`ScrollArea`](crate::scrollarea::ScrollArea)
    /// sets its line so that a track page is never less than Page Down.
    pub(crate) const fn min_page(mut self, px: f64) -> BarPointer {
        self.least = if px.is_finite() && px > 1.0 { px } else { 1.0 };
        self
    }

    /// The name of the host timer the repeat uses, for a screen with more than one pointer that
    /// must not share [`BAR_TIMER`].
    pub const fn timer_name(mut self, name: &'static str) -> BarPointer {
        self.timer = name;
        self
    }

    /// The name of the host timer ([`BAR_TIMER`] unless [`timer_name`](Self::timer_name) set
    /// another).
    pub const fn timer(&self) -> &'static str {
        self.timer
    }

    /// The overlap a page keeps, in the viewport's unit.
    pub const fn overlap_px(&self) -> f64 {
        self.overlap
    }

    /// The time the next repeat is due, or `None` when nothing repeats. Ask after every call
    /// that may have set it, and wake the loop then ([`tick`](Self::tick) at that time).
    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// What is held: the thumb, or the track before or after it.
    pub fn held(&self) -> Option<BarHit> {
        match self.held? {
            Held::Thumb { bar, .. } => Some(BarHit::Thumb(bar)),
            Held::Track {
                bar, after: false, ..
            } => Some(BarHit::Before(bar)),
            Held::Track {
                bar, after: true, ..
            } => Some(BarHit::After(bar)),
        }
    }

    /// The bar whose thumb is being dragged.
    pub fn dragging(&self) -> Option<Bar> {
        match self.held? {
            Held::Thumb { bar, .. } => Some(bar),
            Held::Track { .. } => None,
        }
    }

    /// The bar the pointer is over while nothing is held.
    pub fn hovered(&self) -> Option<Bar> {
        self.hovered
    }

    /// Which bars to draw active, `(vertical, horizontal)`: one that is hovered or held.
    pub fn active(&self) -> (bool, bool) {
        let held = self.held().map(BarHit::bar);
        let on = |bar: Bar| self.hovered == Some(bar) || held == Some(bar);
        (on(Bar::Down), on(Bar::Across))
    }

    /// A press of the left button at `(x, y)`.
    ///
    /// On a thumb it takes hold of it where it was pressed and moves nothing (`over` and
    /// `changed`). On the track it pages once towards the press and holds it, the repeat due
    /// after the delay (`over`, `changed`, and `scrolled` unless the offset was at that end). Anywhere
    /// else it lets go of what was held and answers nothing.
    /// Forward the matching release even when the bars did not take the press, or call
    /// [`cancel`](Self::cancel) on capture loss, so later hover works correctly.
    pub fn press(
        &mut self,
        vp: &mut Viewport,
        bars: Bars,
        x: f32,
        y: f32,
        now: Instant,
    ) -> BarOutcome {
        self.held = None;
        self.deadline = None;
        self.elsewhere = false;
        self.vanished_down = false;
        let Some(hit) = bar_at(bars, x, y) else {
            self.elsewhere = true;
            return BarOutcome::default();
        };
        let bar = hit.bar();
        self.hovered = Some(bar);
        match hit {
            BarHit::Thumb(_) => {
                let (_, thumb) = pair(bars, bar).expect("the hit was on this bar");
                self.held = Some(Held::Thumb {
                    bar,
                    grab: f64::from(coord(bar, x, y)) - f64::from(span(bar, thumb).0),
                    start: coord(bar, x, y),
                    moved: false,
                });
                BarOutcome::new(true, true, false)
            }
            BarHit::Before(_) | BarHit::After(_) => {
                let after = matches!(hit, BarHit::After(_));
                self.held = Some(Held::Track {
                    bar,
                    after,
                    at: (x, y),
                });
                self.deadline = now.checked_add(self.delay);
                let scrolled = self.page(vp, bar, after);
                BarOutcome::new(true, true, scrolled)
            }
        }
    }

    /// A press of any other button: `over` when it is on a bar, so a right or middle press on
    /// the bar never reaches the row under it, and nothing else happens.
    pub fn other_press(&self, bars: Bars, x: f32, y: f32) -> BarOutcome {
        BarOutcome::new(bar_at(bars, x, y).is_some(), false, false)
    }

    /// A press of another button, remembered: when it is on a bar, its release is the bar's
    /// wherever it lands ([`other_release`](Self::other_release)), so a row under the pointer
    /// does not act on a release whose press it never saw.
    pub fn other_press_taken(&mut self, bars: Bars, x: f32, y: f32) -> BarOutcome {
        let out = self.other_press(bars, x, y);
        self.other_down = out.over;
        out
    }

    /// The release of another button: `over` when its press was taken on a bar
    /// ([`other_press_taken`](Self::other_press_taken)) wherever it lands, or when it is on a
    /// bar now.
    pub fn other_release(&mut self, bars: Bars, x: f32, y: f32) -> BarOutcome {
        let taken = std::mem::take(&mut self.other_down);
        BarOutcome::new(taken || bar_at(bars, x, y).is_some(), false, false)
    }

    /// The pointer moved to `(x, y)`.
    ///
    /// With a thumb held it is always `over`, outside the bar and the window too. Until the
    /// pointer has been anywhere else along the bar than where it was pressed nothing moves; after
    /// that the offset is the thumb's place along the track as a share of the room it has, of the
    /// furthest offset, worked out in `f64` from `bars` as given now. A bar that is gone (the
    /// content now fits) ends the hold, but the press remains the bar's until release and bars
    /// do not hover meanwhile. With a track held the pointer is remembered for the
    /// repeat. With nothing held, the hover follows the pointer and `changed` says it changed.
    pub fn pointer_move(&mut self, vp: &mut Viewport, bars: Bars, x: f32, y: f32) -> BarOutcome {
        match self.held {
            Some(Held::Thumb {
                bar,
                grab,
                start,
                moved,
            }) => {
                let Some((track, thumb)) = pair(bars, bar) else {
                    self.held = None;
                    self.hovered = None;
                    self.vanished_down = true;
                    return BarOutcome::new(true, true, false);
                };
                if !finite(x, y) {
                    return BarOutcome::new(true, false, false);
                }
                let c = coord(bar, x, y);
                if !moved && c == start {
                    return BarOutcome::new(true, false, false);
                }
                self.held = Some(Held::Thumb {
                    bar,
                    grab,
                    start,
                    moved: true,
                });
                let (t0, tlen) = span(bar, track);
                let room = f64::from(tlen) - f64::from(span(bar, thumb).1);
                if room <= 0.0 {
                    return BarOutcome::new(true, false, false);
                }
                let share = ((f64::from(c) - grab - f64::from(t0)) / room).clamp(0.0, 1.0);
                let to = share * along(vp.max(), bar);
                let scrolled = set_along(vp, bar, to);
                BarOutcome::new(true, scrolled, scrolled)
            }
            Some(Held::Track { bar, after, at }) => {
                let at = if finite(x, y) { (x, y) } else { at };
                self.held = Some(Held::Track { bar, after, at });
                BarOutcome::new(true, false, false)
            }
            None if self.elsewhere || self.vanished_down => {
                // A press is still down, so the bars do not hover.
                let changed = self.hovered.take().is_some();
                BarOutcome::new(false, changed, false)
            }
            None => {
                let now = bar_at(bars, x, y).map(BarHit::bar);
                let changed = now != self.hovered;
                self.hovered = now;
                BarOutcome::new(now.is_some(), changed, false)
            }
        }
    }

    /// The left button went up at `(x, y)`. When something was held, it is let go of, the repeat
    /// ends, the hover is worked out again from the point, and the answer is `over` and
    /// `changed`. A vanished thumb's release is also the bars'. When the press was somewhere
    /// else, or [`cancel`](Self::cancel) dropped it, the answer is nothing.
    /// Forward every matching release, including one for a press outside the bars; call
    /// [`cancel`](Self::cancel) instead if capture is lost.
    pub fn release(&mut self, bars: Bars, x: f32, y: f32) -> BarOutcome {
        self.elsewhere = false;
        let vanished = std::mem::take(&mut self.vanished_down);
        if self.held.take().is_none() && !vanished {
            return BarOutcome::default();
        }
        self.deadline = None;
        self.hovered = bar_at(bars, x, y).map(BarHit::bar);
        BarOutcome::new(true, true, false)
    }

    /// The pointer left the window: the hover is cleared. Returns whether that changed anything.
    /// A held thumb stays held, as the drag continues outside the window.
    pub fn leave(&mut self) -> bool {
        self.hovered.take().is_some()
    }

    /// Drops what is held, the deadline and the hover, and keeps the offset where it is: the
    /// answer to a lost press or window focus. A release that comes later is ignored. Returns
    /// whether anything was dropped (draw again).
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) -> bool {
        let had = self.held.is_some() || self.hovered.is_some() || self.deadline.is_some();
        self.elsewhere = false;
        self.vanished_down = false;
        self.other_down = false;
        self.held = None;
        self.hovered = None;
        self.deadline = None;
        had
    }

    /// Ends a hold because what the bars scroll was replaced. The press remains the bars' until
    /// its release, as when the bar disappears. Nothing when nothing is held.
    pub(crate) fn end_hold(&mut self) {
        if self.held.take().is_some() {
            self.deadline = None;
            self.hovered = None;
            self.vanished_down = true;
        }
    }

    /// Whether the left press currently down belongs to the bars (held, or ended early because
    /// the bar disappeared or [`end_hold`](Self::end_hold) ran), awaiting its release or
    /// [`cancel`](Self::cancel).
    pub(crate) fn press_down(&self) -> bool {
        self.held.is_some() || self.vanished_down
    }

    /// Marks this pointer as awaiting the release of a press that began on an earlier menu's
    /// scrollbar before this menu replaced it.
    pub(crate) fn carry_ended_press(&mut self) {
        self.held = None;
        self.hovered = None;
        self.deadline = None;
        self.elsewhere = false;
        self.vanished_down = true;
    }

    /// Time has come to `now`: when the repeat is due, pages again and sets the next deadline
    /// one interval on. The repeat ends for good (no deadline) when the pointer, along the bar,
    /// is no longer beyond the thumb in the direction pressed, or the offset is at that end, or
    /// the bar is gone; moving the pointer back later does not start it again. The pointer's
    /// place across the bar does not matter.
    pub fn tick(&mut self, vp: &mut Viewport, bars: Bars, now: Instant) -> BarOutcome {
        let Some(due) = self.deadline else {
            return BarOutcome::default();
        };
        if now < due {
            return BarOutcome::default();
        }
        let Some(Held::Track { bar, after, at, .. }) = self.held else {
            self.deadline = None;
            return BarOutcome::default();
        };
        let beyond = pair(bars, bar).is_some_and(|(_, thumb)| {
            let (start, len) = span(bar, thumb);
            let c = coord(bar, at.0, at.1);
            if after { c >= start + len } else { c < start }
        });
        let (offset, max) = (along(vp.at(), bar), along(vp.max(), bar));
        let room = if after { offset < max } else { offset > 0.0 };
        if !(beyond && room) {
            self.deadline = None;
            return BarOutcome::new(true, false, false);
        }
        self.deadline = now.checked_add(self.interval);
        let scrolled = self.page(vp, bar, after);
        BarOutcome::new(true, scrolled, scrolled)
    }

    /// One page along `bar`, towards the end when `after`: the view less the overlap, at least
    /// 1 px. Returns whether the offset moved.
    fn page(&self, vp: &mut Viewport, bar: Bar, after: bool) -> bool {
        let view = along(vp.view, bar);
        let view = if view.is_finite() { view.max(0.0) } else { 0.0 };
        let step = (view - self.overlap).max(self.least);
        let to = along(vp.at(), bar) + if after { step } else { -step };
        set_along(vp, bar, to)
    }
}

/// The part of a pair `(across, down)` that is on `bar`'s axis.
fn along(v: (f64, f64), bar: Bar) -> f64 {
    match bar {
        Bar::Down => v.1,
        Bar::Across => v.0,
    }
}

/// Sets the offset on `bar`'s axis (clamped), the other axis as it is; whether it moved.
fn set_along(vp: &mut Viewport, bar: Bar, to: f64) -> bool {
    let (x, y) = vp.at();
    vp.scroll_to(match bar {
        Bar::Down => (x, to),
        Bar::Across => (to, y),
    })
}

#[cfg(feature = "host")]
#[path = "pointer_host.rs"]
mod host;

#[cfg(test)]
#[path = "pointer_tests.rs"]
mod tests;

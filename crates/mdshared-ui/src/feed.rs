//! A feed: a list of items of different heights that follows its end while the person is at the
//! end, and holds still while they are reading further up. It is the model of an assistant's
//! side panel or any log: items are appended, and any item may change height afterwards (the
//! last one while text streams in, an earlier one when a step folds open or a card is
//! answered). Nothing is drawn here.
//!
//! The caller owns the heights (it measures its own content and says each one with
//! [`Feed::push`] and [`Feed::set_height`]), the keyboard focus, every key, the wheel and the
//! scrollbar's drag. The feed owns the scroll offset, and keeps it right across every change.
//!
//! ```text
//! let mut feed = Feed::new(view_h).with_gap(12.0).with_padding(12.0, 12.0).with_stick_slop(120.0);
//! let i = feed.push(answer_height);           // follows the end if the person was there
//! feed.set_height(i, answer_height_now);      // the same, while the text streams in
//! if let host::Event::Wheel { .. } = event {
//!     // RichView returns the host wheel sign: up is positive.
//!     feed.scroll_by(-f64::from(rest.1));
//! }
//! for i in feed.visible() {
//!     draw_item(feed.rect(area, i), i);
//! }
//! if !feed.is_stuck() { /* show the "jump to latest" button; a click calls jump_to_latest */ }
//! ```
//!
//! # The rules
//!
//! The feed is **stuck** when it is within `slop` (and half a pixel) of its end:
//! `max_scroll() - scroll() <= slop + 0.5`. That is a pure question of the numbers, with no flag
//! stored by default, so it is the same after a shrink as after a scroll: a list that is made shorter and
//! so brought within the slop of its end is stuck again. An empty list, or one that fits in the
//! view, is stuck. With `with_stick_slop(120.0)` this is the rule of a chat log that keeps
//! following the end while the person is within 120 px of it.
//! With [`set_unstick_on_any_user_scroll`](Feed::set_unstick_on_any_user_scroll), an upward
//! scroll stops following until a scroll or a layout change brings the view to the end, within
//! half a pixel. The larger slop does not reattach it.
//!
//! Before every change of content ([`push`](Feed::push), [`set_height`](Feed::set_height),
//! [`pop`](Feed::pop), [`set_tail`](Feed::set_tail), [`set_view`](Feed::set_view), and a
//! builder applied to a list that has items) the feed takes whether it is stuck, the entry at
//! the top of the view and how far into it the view begins, and where on screen the focus item
//! is. After the change it sets the offset by the first of these that applies:
//!
//! 1. If the changed item is the focus item ([`set_focus_item`](Feed::set_focus_item)) and its
//!    top was inside the view, its top stays at the same place on screen. Its controls do not
//!    jump from under the keyboard or the pointer, and a focus item that grows past the slop
//!    stops the list following.
//! 2. Otherwise, if the feed was stuck, the offset is the end.
//! 3. Otherwise the entry at the top of the view keeps its top where it was, with the distance
//!    into it held to its new height (an item that shrinks under the view's top brings the
//!    next one to the top). Items above the view growing or shrinking, and items below it
//!    appearing, move nothing on screen.
//!
//! The result is kept within the list and written back every time, so a shrink followed by a
//! growth never brings a stale offset back. The scroll calls ([`scroll_by`](Feed::scroll_by),
//! [`scroll_to`](Feed::scroll_to), [`jump_to_latest`](Feed::jump_to_latest),
//! [`reveal`](Feed::reveal)) change the offset and, when the opt-in rule is enabled, the
//! following state.
//!
//! # Units and layout
//!
//! Heights, gaps and offsets are logical pixels; the offset and the extents are `f64` inside and
//! `f32` at the edges. The gap lies between items, not before the first nor after the last. The
//! top padding lies above the first item, the bottom padding below the last, and the tail (a
//! "..." row of the caller's, say) below that. Heights, views, gaps, paddings, tails and slops
//! that are NaN, infinite or negative are 0. A scroll that is NaN changes nothing.
//!
//! # Why a wrapper
//!
//! The feed holds a private [`Sections`], which does the work of prefix sums and hit tests. It
//! is not an extension of it because `Sections` has public `scroll` and `view` fields: whoever
//! could write them could skip the rules above, and its own `set_height` keeps a raw offset
//! that a later change can bring back. Here every write to the offset goes through the rules,
//! and `Sections` is never handed out.
//!
//! Deliberately not here: drawing (a jump-to-latest button is `controls::icon_button::draw`
//! with `glyph::DOWN`, shown with `anim::presence` while [`is_stuck`](Feed::is_stuck) is false,
//! and an unseen count is a `controls::display::draw_badge` of a number the application
//! keeps); keys and the wheel (the application maps them to [`scroll_by`](Feed::scroll_by);
//! infinity is End and Home, and `ScrollArea::key` is the fixed-step alternative); host input
//! routing; dragging the scrollbar (build a `scroll::Viewport` from [`content`](Feed::content),
//! [`view`](Feed::view) and [`scroll`](Feed::scroll), and write the result back with
//! [`scroll_to`](Feed::scroll_to)); screen-reader support (`Cx::announce` and
//! `a11y::Announcer` for a new message, roadmap K12); inserting in the middle; removing any item
//! but the last ([`pop`](Feed::pop)) or all ([`clear`](Feed::clear)); and estimated heights.

use std::ops::Range;

use crate::gfx::Rect;
use crate::sections::{Anchor, Sections};

/// How far past the slop, in pixels, still counts as stuck: it hides the rounding of a layout
/// done in `f32`.
const EPS: f64 = 0.5;

/// A bottom-anchored list of items of different heights. See the [module](self).
#[derive(Clone, Debug)]
pub struct Feed {
    /// Entry 0 is the top padding, entries `1..=n` are the items (each laid with its leading
    /// gap), entry `n + 1` is the bottom padding and the tail.
    list: Sections,
    /// Each item's own height, without its gap.
    heights: Vec<f32>,
    gap: f32,
    pad: (f32, f32),
    tail: f32,
    slop: f32,
    focus: Option<usize>,
    unstick_on_scroll: bool,
    detached: bool,
}

/// What is taken before a change of content.
struct Before {
    stuck: bool,
    anchor: Option<Anchor>,
    /// The focus item and where its top was on screen, when the change is to it.
    focus: Option<(usize, f64)>,
}

fn clean(h: f32) -> f32 {
    if h.is_finite() { h.max(0.0) } else { 0.0 }
}

fn moved(a: f64, b: f64) -> bool {
    (a - b).abs() > 1e-9
}

impl Feed {
    /// An empty feed whose view is `view` tall (0 for a view that is not a number or is
    /// negative). It is stuck, with no gap, padding, tail or slop.
    pub fn new(view: f32) -> Feed {
        let mut list = Sections::new(clean(view), 0.0);
        list.sticky_headings = false;
        list.add_group(0, Some(0.0));
        list.add_group(0, Some(0.0));
        Feed {
            list,
            heights: Vec::new(),
            gap: 0.0,
            pad: (0.0, 0.0),
            tail: 0.0,
            slop: 0.0,
            focus: None,
            unstick_on_scroll: false,
            detached: false,
        }
    }

    /// The space between items, not before the first or after the last. Applied to a feed that
    /// has items, it lays them again under the rules in the module doc.
    pub fn with_gap(mut self, px: f32) -> Feed {
        let before = self.before(None);
        self.gap = clean(px);
        self.lay_all();
        self.settle(before, Some);
        self
    }

    /// The space above the first item and below the last (before the tail). Applied to a feed
    /// that has items, it lays them again under the rules in the module doc.
    pub fn with_padding(mut self, top: f32, bottom: f32) -> Feed {
        let before = self.before(None);
        self.pad = (clean(top), clean(bottom));
        self.lay_all();
        self.settle(before, Some);
        self
    }

    /// How far from the end the feed still counts as at the end, in pixels; 0 by default (and
    /// half a pixel more). It moves nothing by itself.
    pub fn with_stick_slop(mut self, px: f32) -> Feed {
        self.slop = clean(px);
        self
    }

    /// When enabled, any scroll toward the top stops following until a scroll or layout change
    /// brings the view within half a pixel of the end. Off by default; disabling it restores
    /// the usual distance-based stickiness.
    pub fn set_unstick_on_any_user_scroll(&mut self, on: bool) {
        if self.unstick_on_scroll != on {
            self.unstick_on_scroll = on;
            self.detached = false;
        }
    }

    /// Adds an item `height` tall at the end and answers its index, which is the number of
    /// items before it. A feed that was stuck follows the end; one that was not keeps what is
    /// on screen. (Past [`Sections::MOST_ENTRIES`] items nothing is added and the answer is the
    /// number of items.)
    pub fn push(&mut self, height: f32) -> usize {
        let n = self.heights.len();
        let before = self.before(None);
        let added = self.list.append_rows(0, 1);
        if added.is_empty() {
            return n;
        }
        self.heights.push(clean(height));
        self.lay(n);
        self.settle(before, |e| Some(Sections::index_after(e, &added)));
        n
    }

    /// Says that item `i` is now `height` tall, whether it is new to the feed's knowledge or
    /// measured again. Answers whether the height changed: false for an item that is not there
    /// or a height it already had, which changes nothing, the offset included.
    pub fn set_height(&mut self, i: usize, height: f32) -> bool {
        let Some(&old) = self.heights.get(i) else {
            return false;
        };
        let height = clean(height);
        if !moved(f64::from(old), f64::from(height)) {
            return false;
        }
        let before = self.before(Some(i));
        self.heights[i] = height;
        self.lay(i);
        self.settle(before, Some);
        true
    }

    /// Removes the last item, answers whether there was one, and the next [`push`](Self::push)
    /// takes its index. The focus item is forgotten if it was this one.
    pub fn pop(&mut self) -> bool {
        let n = self.heights.len();
        if n == 0 {
            return false;
        }
        let before = self.before(None);
        let gone = self.list.remove_rows(0, n - 1..n);
        self.heights.pop();
        if self.focus.is_some_and(|f| f >= n - 1) {
            self.focus = None;
        }
        self.settle(before, |e| Sections::index_after_removal(e, &gone));
        true
    }

    /// Removes every item and goes to the top, stuck. The view, gap, padding, slop and tail stay
    /// as set; the focus item is forgotten and indices begin again at 0.
    pub fn clear(&mut self) {
        self.list.clear();
        // `Sections::clear` drops its groups, and rows added to a missing group are lost.
        self.list.add_group(0, Some(self.pad.0));
        self.list.add_group(0, Some(self.pad.1 + self.tail));
        self.heights.clear();
        self.focus = None;
        self.list.scroll = 0.0;
        self.detached = false;
    }

    /// Sets the view's height; answers whether it changed. A stuck feed stays at its end,
    /// otherwise the entry at the top of the view stays at the top.
    pub fn set_view(&mut self, h: f32) -> bool {
        let h = clean(h);
        if !moved(f64::from(h), f64::from(self.list.view)) {
            return false;
        }
        let before = self.before(None);
        self.list.view = h;
        self.settle(before, Some);
        true
    }

    /// Sets the extra extent after the bottom padding (a "..." row the caller draws at
    /// [`tail_rect`](Self::tail_rect)); answers whether it changed.
    pub fn set_tail(&mut self, h: f32) -> bool {
        let h = clean(h);
        if !moved(f64::from(h), f64::from(self.tail)) {
            return false;
        }
        let before = self.before(None);
        self.tail = h;
        self.lay_end();
        self.settle(before, Some);
        true
    }

    /// Names the item that holds the keyboard, or `None`. A change to its height keeps its top
    /// where it is on screen (rule 1 of the module doc). An index that is not an item is `None`.
    pub fn set_focus_item(&mut self, i: Option<usize>) {
        self.focus = i.filter(|&i| i < self.heights.len());
    }

    /// The item named by [`set_focus_item`](Self::set_focus_item), if it is still there.
    pub fn focus_item(&self) -> Option<usize> {
        self.focus
    }

    /// How many items there are.
    pub fn len(&self) -> usize {
        self.heights.len()
    }

    /// Whether there are no items.
    pub fn is_empty(&self) -> bool {
        self.heights.is_empty()
    }

    /// Item `i`'s own height, without its gap; 0 for one that is not there.
    pub fn height(&self, i: usize) -> f32 {
        self.heights.get(i).copied().unwrap_or(0.0)
    }

    /// The offset of item `i`'s own top from the top of the list: after the top padding and the
    /// gaps before it. For an index past the last item, where the next item would go.
    pub fn top(&self, i: usize) -> f64 {
        let j = i.min(self.heights.len());
        self.list.top(j + 1) + if j > 0 { f64::from(self.gap) } else { 0.0 }
    }

    /// The view's height.
    pub fn view(&self) -> f32 {
        self.list.view
    }

    /// The height of everything: padding, items, gaps and tail.
    pub fn content(&self) -> f64 {
        self.list.content()
    }

    /// The furthest the feed can be scrolled; 0 when it fits.
    pub fn max_scroll(&self) -> f64 {
        self.list.max_scroll()
    }

    /// The offset of the top of the view from the top of the list, within the list.
    pub fn scroll(&self) -> f64 {
        self.list.clamp_scroll(self.list.scroll)
    }

    /// Whether the feed follows its end. Normally this means it is within the slop plus half a
    /// pixel; with the opt-in any-upward-scroll rule it is also false while detached. False is
    /// the state in which an application shows a "jump to latest" button.
    pub fn is_stuck(&self) -> bool {
        !self.detached && self.max_scroll() - self.scroll() <= f64::from(self.slop) + EPS
    }

    /// The items the view touches, in order (their own rectangles, not their gaps, meet the
    /// view; an item with no height counts when its top is in the view). Empty for no items or
    /// a view of no height.
    pub fn visible(&self) -> Range<usize> {
        let s = self.scroll();
        let bottom = s + f64::from(self.view());
        let n = self.heights.len();
        if self.view() <= 0.0 {
            return 0..0;
        }
        let mut lo = 0;
        let mut hi = n;
        while lo < hi {
            let mid = (lo + hi) / 2;
            let end = self.top(mid) + f64::from(self.heights[mid]);
            if end < s || (end == s && self.heights[mid] > 0.0) {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let mut first = None;
        let mut last = 0;
        for i in lo..n {
            let top = self.top(i);
            if top >= bottom {
                break;
            }
            let end = top + f64::from(self.heights[i]);
            let inside = top < bottom && (end > s || (self.heights[i] <= 0.0 && top >= s));
            if inside {
                first.get_or_insert(i);
                last = i + 1;
            }
        }
        first.map_or(0..0, |f| f..last)
    }

    /// Where item `i` is in `area` at the current offset, without its gap: as wide as the area
    /// and as tall as the item, on screen or not. Ask [`visible`](Self::visible) first. An
    /// index that is not an item gives an empty rectangle where the next item would go.
    pub fn rect(&self, area: Rect, i: usize) -> Rect {
        Rect::new(
            area.x,
            area.y + (self.top(i) - self.scroll()) as f32,
            area.w,
            self.height(i),
        )
    }

    /// Where the tail is in `area`: below the bottom padding, [`set_tail`](Self::set_tail) tall
    /// (zero height with no tail), on screen or not.
    pub fn tail_rect(&self, area: Rect) -> Rect {
        let top = self.list.top(self.heights.len() + 1) + f64::from(self.pad.1);
        Rect::new(
            area.x,
            area.y + (top - self.scroll()) as f32,
            area.w,
            self.tail,
        )
    }

    /// Which item a point falls in, or `None` outside `area`, in a gap, in the padding or the
    /// tail, or in an item with no height.
    pub fn item_at(&self, area: Rect, x: f32, y: f32) -> Option<usize> {
        let e = self.list.entry_at(area, x, y)?;
        if e == 0 || e > self.heights.len() {
            return None;
        }
        let i = e - 1;
        let at = f64::from(y - area.y) + self.scroll();
        let top = self.top(i);
        (at >= top && at < top + f64::from(self.heights[i])).then_some(i)
    }

    /// The overlay scrollbar's track and thumb for `area`, or `None` when everything fits.
    pub fn thumb(&self, area: Rect) -> Option<(Rect, Rect)> {
        self.list.thumb(area)
    }

    /// Moves the view by `dy` toward the end (negative toward the top), within the list, and
    /// answers whether it moved. A RichView wheel remainder uses the opposite sign, so pass
    /// `-f64::from(rest.1)`. Positive infinity goes to the end and negative infinity
    /// to the top (End and Home); NaN changes nothing.
    pub fn scroll_by(&mut self, dy: f64) -> bool {
        if dy.is_nan() {
            return false;
        }
        self.scroll_to(self.scroll() + dy)
    }

    /// Puts the top of the view at `y`, within the list, and answers whether it moved. NaN
    /// changes nothing.
    pub fn scroll_to(&mut self, y: f64) -> bool {
        if y.is_nan() {
            return false;
        }
        let old = self.scroll();
        let to = self.list.clamp_scroll(y);
        self.list.scroll = to;
        if self.unstick_on_scroll {
            if old - to > 1e-9 && self.max_scroll() - to > EPS {
                self.detached = true;
            } else if self.max_scroll() - to <= EPS {
                self.detached = false;
            }
        }
        moved(old, to)
    }

    /// Goes to the end, where the feed is stuck; answers whether it moved.
    pub fn jump_to_latest(&mut self) -> bool {
        self.scroll_to(self.max_scroll())
    }

    /// Moves the view the least that shows item `i` whole (to its top when it is above or taller
    /// than the view, to its bottom when it is below), and answers whether it moved. False for
    /// an index that is not an item.
    pub fn reveal(&mut self, i: usize) -> bool {
        if i >= self.heights.len() {
            return false;
        }
        let s = self.scroll();
        let top = self.top(i);
        let bottom = top + f64::from(self.heights[i]);
        let to = if top < s {
            top
        } else if bottom > s + f64::from(self.view()) {
            bottom - f64::from(self.view())
        } else {
            s
        };
        self.scroll_to(to)
    }

    /// Item `i`'s laid-out height: its own and the gap before it.
    fn laid(&self, i: usize) -> f32 {
        self.heights[i] + if i > 0 { self.gap } else { 0.0 }
    }

    fn lay(&mut self, i: usize) {
        let h = self.laid(i);
        self.list.set_height(i + 1, h);
    }

    fn lay_end(&mut self) {
        let n = self.heights.len();
        self.list.set_height(n + 1, self.pad.1 + self.tail);
    }

    fn lay_all(&mut self) {
        self.list.set_height(0, self.pad.0);
        for i in 0..self.heights.len() {
            self.lay(i);
        }
        self.lay_end();
    }

    /// Takes what rule 1 to 3 need, before the content changes. `changed` is the item whose
    /// height is about to change, if any.
    fn before(&self, changed: Option<usize>) -> Before {
        let s = self.scroll();
        let focus = changed.filter(|&i| self.focus == Some(i)).and_then(|i| {
            let y = self.top(i) - s;
            (y >= 0.0 && y < f64::from(self.view())).then_some((i, y))
        });
        Before {
            stuck: self.is_stuck(),
            anchor: self.list.anchor(),
            focus,
        }
    }

    /// Sets the offset after a change, by the module doc's three rules. `map` says where the
    /// entry that was at the top of the view is now, or `None` when it is gone.
    fn settle(&mut self, before: Before, map: impl Fn(usize) -> Option<usize>) {
        let to = if let Some((i, y)) = before.focus.filter(|&(i, _)| i < self.heights.len()) {
            self.top(i) - y
        } else if before.stuck {
            self.list.max_scroll()
        } else if let Some(a) = before.anchor {
            match map(a.entry) {
                Some(e) => self.list.top(e) + a.offset.min(f64::from(self.list.height(e))),
                None => self.list.max_scroll(),
            }
        } else {
            self.list.scroll
        };
        self.list.scroll = self.list.clamp_scroll(to);
        if self.max_scroll() - self.scroll() <= EPS {
            self.detached = false;
        }
    }
}

#[cfg(test)]
#[path = "feed_tests.rs"]
mod tests;

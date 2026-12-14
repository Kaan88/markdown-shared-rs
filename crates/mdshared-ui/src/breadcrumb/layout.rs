//! Pure geometry for [`super::PathBar`]: turns a bounding rectangle and a text-measurement
//! function into per-segment hit rectangles, chevron rectangles, overflow collapse or scroll
//! indicators, empty-space hit area, and used/remaining space.
//!
//! Nothing here reads a clock, mutates the model or requires a [`Painter`](crate::gfx::Painter):
//! tests pass a plain width closure, and callers with a painter use [`super::PathBar::layout`].

use std::ops::Range;

use crate::controls::field;
use crate::gfx::Rect;

use super::scroll_layout::layout_scroll;
use super::{
    BAR_PAD, BUTTON_GAP, CHEVRON_W, ICON_GAP, MESSAGE_H, MIN_SEGMENT_W, OVERFLOW_W, Overflow,
    SEGMENT_ICON, SEGMENT_PAD, SEPARATOR_W, STAR_W, Segment, Separator, UP_W,
};

/// Where the horizontal scroll of [`Overflow::Scroll`] is anchored when laying out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ScrollAnchor {
    /// Keep an explicit horizontal offset (clamped to `[0, max_scroll]`).
    Offset(f32),
    /// Pin to the trailing (right) end so the current segment stays visible.
    End,
    /// Adjust from `base` by the least amount that brings segment `index` into view.
    Reveal { base: f32, index: usize },
}

/// What a point `(x, y)` inside a [`Layout`] is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Hit {
    /// Outside the path bar (including any unused [`Layout::remaining_rect`]).
    #[default]
    Outside,
    /// The optional Up button at the left.
    Up,
    /// The `"…"` overflow button representing collapsed middle segments.
    Overflow,
    /// The leading scroll indicator button in [`Overflow::Scroll`] mode.
    ScrollLeft,
    /// The trailing scroll indicator button in [`Overflow::Scroll`] mode.
    ScrollRight,
    /// Breadcrumb segment `usize` (index into [`super::PathBar::segments`]).
    Segment(usize),
    /// The clickable chevron button after segment `usize`.
    Chevron(usize),
    /// The optional Star (favourite) toggle button at the right.
    Star,
    /// Empty clickable space inside the path bar after the last segment (clicking enters edit).
    Empty,
    /// The inline text field while in edit mode.
    Field,
    /// Inside an open popup menu (chevron, overflow, completion, or field edit menu).
    Popup,
}

/// The laid-out geometry of one visible breadcrumb segment.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SegmentLayout {
    /// Index of this segment in [`super::PathBar::segments`].
    pub index: usize,
    /// Hit rectangle of the segment button (clipped to the visible scroll viewport in scroll mode).
    /// Also usable directly as a drag-and-drop target rectangle.
    pub rect: Rect,
    /// Full unclipped rectangle for drawing inside the strip's clip. Equal to `rect` unless
    /// partially scrolled out of view in [`Overflow::Scroll`].
    pub draw_rect: Rect,
    /// Hit rectangle of the clickable chevron button after this segment, if any.
    pub chevron_rect: Option<Rect>,
    /// Full unclipped chevron rectangle for drawing inside the strip's clip.
    pub chevron_draw_rect: Option<Rect>,
    /// Rectangle of the passive separator (`Slash`, `Backslash`, `Arrow`) after this segment.
    pub separator_rect: Option<Rect>,
    /// Whether this segment's label was narrower than its natural width and will be elided.
    pub elided: bool,
}

/// Pure, frame-local layout of a [`super::PathBar`] within a given rectangle.
///
/// Computed on demand by [`super::PathBar::layout`] or [`super::PathBar::layout_with`] and passed
/// to hit-testing, input, drawing and accessibility helpers. The model never caches this struct,
/// so resizes require no invalidation.
///
/// **Space contract:** [`Self::used_rect`] is always the exact painted footprint of the bar (Up
/// button + bar frame + Star). [`Self::remaining_rect`] is the genuinely unused area strictly to
/// the right of [`Self::used_rect`] and never intersects any painted frame or interactive control
/// (it is non-empty when [`super::PathBar::with_fit_content`] is enabled and the breadcrumbs are
/// narrower than `area`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub(crate) area: Rect,
    pub(crate) box_rect: Rect,
    pub(crate) strip_rect: Rect,
    pub(crate) scroll_view_rect: Rect,
    pub(crate) up_rect: Option<Rect>,
    pub(crate) overflow_rect: Option<Rect>,
    pub(crate) overflow_sep_rect: Option<Rect>,
    pub(crate) scroll_left_rect: Option<Rect>,
    pub(crate) scroll_right_rect: Option<Rect>,
    pub(crate) star_rect: Option<Rect>,
    pub(crate) empty_rect: Rect,
    pub(crate) field_rect: Rect,
    pub(crate) text_rect: Rect,
    pub(crate) message_rect: Option<Rect>,
    pub(crate) used_rect: Rect,
    pub(crate) remaining_rect: Rect,
    pub(crate) natural_width: f32,
    pub(crate) scroll: f32,
    pub(crate) max_scroll: f32,
    pub(crate) hidden: Range<usize>,
    pub(crate) visible: Vec<SegmentLayout>,
    pub(crate) editing: bool,
}

impl Layout {
    /// An empty layout for a degenerate (below 1 logical px, negative, NaN or infinite) area.
    pub(crate) fn empty(editing: bool) -> Layout {
        Layout {
            editing,
            ..Layout::default()
        }
    }

    /// The bounding rectangle given to layout (empty if degenerate).
    pub fn area(&self) -> Rect {
        self.area
    }

    /// The rounded bar frame rectangle (excluding the optional left Up button and any unused
    /// [`Self::remaining_rect`]).
    pub fn box_rect(&self) -> Rect {
        self.box_rect
    }

    /// The inner strip rectangle inside the bar frame (between padding and optional Star).
    pub fn strip_rect(&self) -> Rect {
        self.strip_rect
    }

    /// The visible viewport rectangle where breadcrumb segments are clipped (equals
    /// [`Self::strip_rect`] less any active scroll indicators in [`Overflow::Scroll`] mode).
    pub fn scroll_view_rect(&self) -> Rect {
        self.scroll_view_rect
    }

    /// The optional Up button's rectangle, or `None` when the Up button is disabled.
    pub fn up_rect(&self) -> Option<Rect> {
        self.up_rect
    }

    /// The `"…"` overflow button's rectangle, or `None` when nothing is collapsed (or in edit mode).
    pub fn overflow_rect(&self) -> Option<Rect> {
        self.overflow_rect
    }

    /// The leading scroll indicator button in [`Overflow::Scroll`] mode, or `None` when not
    /// scrolled off to the left (or in edit mode).
    pub fn scroll_left_rect(&self) -> Option<Rect> {
        self.scroll_left_rect
    }

    /// The trailing scroll indicator button in [`Overflow::Scroll`] mode, or `None` when not
    /// scrolled off to the right (or in edit mode).
    pub fn scroll_right_rect(&self) -> Option<Rect> {
        self.scroll_right_rect
    }

    /// The optional Star (favourite) button's rectangle, or `None` when the star is disabled.
    pub fn star_rect(&self) -> Option<Rect> {
        self.star_rect
    }

    /// The clickable empty space inside the bar frame after the last segment (empty in edit mode).
    pub fn empty_rect(&self) -> Rect {
        self.empty_rect
    }

    /// The inline text field's frame rectangle in edit mode.
    pub fn field_rect(&self) -> Rect {
        self.field_rect
    }

    /// The text drawing rectangle inside [`Self::field_rect`].
    pub fn text_rect(&self) -> Rect {
        self.text_rect
    }

    /// The message band directly under [`Self::field_rect`], or `None` when no message is set.
    pub fn message_rect(&self) -> Option<Rect> {
        self.message_rect
    }

    /// The exact portion of [`Self::area`] painted and used by the path bar (including Up and
    /// Star). Always disjoint from [`Self::remaining_rect`].
    pub fn used_rect(&self) -> Rect {
        self.used_rect
    }

    /// The genuinely unused portion of [`Self::area`] strictly to the right of [`Self::used_rect`].
    /// Never intersects the painted frame, Star, Up, segments, or any other bar control.
    pub fn remaining_rect(&self) -> Rect {
        self.remaining_rect
    }

    /// The unconstrained width the path bar would take to show every segment without collapsing
    /// or scrolling, in logical px. Still computed in edit mode for callers sizing the bar.
    pub fn natural_width(&self) -> f32 {
        self.natural_width
    }

    /// The effective horizontal scroll offset in [`Overflow::Scroll`] mode (always `0.0` in
    /// [`Overflow::CollapseMiddle`] or edit mode).
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// The maximum horizontal scroll offset in [`Overflow::Scroll`] mode.
    pub fn max_scroll(&self) -> f32 {
        self.max_scroll
    }

    /// Whether the scrollable strip has content scrolled off to the left.
    pub fn can_scroll_left(&self) -> bool {
        self.scroll > 0.5
    }

    /// Whether the scrollable strip has content scrolled off to the right.
    pub fn can_scroll_right(&self) -> bool {
        self.scroll + 0.5 < self.max_scroll
    }

    /// Every visible breadcrumb segment in left-to-right order (empty in edit mode).
    pub fn visible_segments(&self) -> &[SegmentLayout] {
        &self.visible
    }

    /// The range of segment indices collapsed into the `"…"` overflow menu (empty when nothing is
    /// collapsed, in [`Overflow::Scroll`], or in edit mode).
    pub fn hidden_segments(&self) -> Range<usize> {
        self.hidden.clone()
    }

    /// The hit (and drop-target) rectangle of segment `index`, or `None` if hidden in overflow,
    /// scrolled completely out of view, or in edit mode.
    pub fn segment_rect(&self, index: usize) -> Option<Rect> {
        self.visible
            .iter()
            .find(|s| s.index == index)
            .map(|s| s.rect)
    }

    /// The hit rectangle of segment `index`'s chevron button, or `None` if it has none, is not
    /// visible, or in edit mode.
    pub fn chevron_rect(&self, index: usize) -> Option<Rect> {
        self.visible
            .iter()
            .find(|s| s.index == index)
            .and_then(|s| s.chevron_rect)
    }

    /// The segment index under `(x, y)`, if any: convenience hit-test for drag-and-drop targets.
    /// Always returns `None` in edit mode or for non-finite coordinates.
    pub fn segment_at(&self, x: f32, y: f32) -> Option<usize> {
        match self.hit(x, y) {
            Hit::Segment(i) => Some(i),
            _ => None,
        }
    }

    /// What part of the path bar (excluding open popups) lies under `(x, y)`. Non-finite points
    /// and points inside [`Self::remaining_rect`] always return [`Hit::Outside`].
    pub fn hit(&self, x: f32, y: f32) -> Hit {
        if !(x.is_finite() && y.is_finite()) || !sane(self.area) {
            return Hit::Outside;
        }
        if let Some(up) = self.up_rect
            && up.contains(x, y)
        {
            return Hit::Up;
        }
        if !self.box_rect.contains(x, y) {
            return Hit::Outside;
        }
        if let Some(star) = self.star_rect
            && star.contains(x, y)
        {
            return Hit::Star;
        }
        if self.editing {
            return Hit::Field;
        }
        if let Some(sl) = self.scroll_left_rect
            && sl.contains(x, y)
        {
            return Hit::ScrollLeft;
        }
        if let Some(sr) = self.scroll_right_rect
            && sr.contains(x, y)
        {
            return Hit::ScrollRight;
        }
        if let Some(ov) = self.overflow_rect
            && ov.contains(x, y)
        {
            return Hit::Overflow;
        }
        for seg in &self.visible {
            if seg.rect.contains(x, y) {
                return Hit::Segment(seg.index);
            }
            if let Some(ch) = seg.chevron_rect
                && ch.contains(x, y)
            {
                return Hit::Chevron(seg.index);
            }
        }
        Hit::Empty
    }

    /// The anchor rectangle for a completion dropdown below the field (clearing the message band
    /// when one is shown).
    pub(crate) fn completion_anchor(&self) -> Rect {
        let extra = if self.message_rect.is_some() {
            MESSAGE_H
        } else {
            0.0
        };
        Rect::new(
            self.field_rect.x,
            self.field_rect.y - super::MENU_GAP,
            self.field_rect.w,
            self.field_rect.h + extra + 2.0 * super::MENU_GAP,
        )
    }

    /// Everything [`super::draw_pathbar`] can paint (`used_rect` plus optional message band), or
    /// `None` when the layout is empty.
    pub fn damage_rect(&self) -> Option<Rect> {
        if !sane(self.used_rect) {
            return None;
        }
        let extra = if self.message_rect.is_some() {
            MESSAGE_H
        } else {
            0.0
        };
        Some(Rect::new(
            self.used_rect.x,
            self.used_rect.y,
            self.used_rect.w,
            self.used_rect.h + extra,
        ))
    }
}

/// Parameters fed into [`compute_layout`] from the model.
pub(crate) struct LayoutParams {
    pub area: Rect,
    pub separator: Separator,
    pub trailing_chevron: bool,
    pub overflow: Overflow,
    pub show_up: bool,
    pub show_star: bool,
    pub fit_content: bool,
    pub editing: bool,
    pub has_message: bool,
    pub scroll_anchor: ScrollAnchor,
}

/// Pure natural width calculation (no bounding rectangle needed).
pub(crate) fn preferred_width<K>(
    segments: &[Segment<K>],
    separator: Separator,
    trailing_chevron: bool,
    show_up: bool,
    show_star: bool,
    mut measure: impl FnMut(usize, &str, bool) -> f32,
) -> f32 {
    let n = segments.len();
    let mut crumbs = 0.0f32;
    for (i, seg) in segments.iter().enumerate() {
        let is_last = i + 1 == n;
        crumbs += seg_natural_width(seg, measure(i, &seg.label, is_last));
        crumbs += sep_width(separator, trailing_chevron, i, n);
    }
    let up = if show_up { UP_W + BUTTON_GAP } else { 0.0 };
    let star = if show_star { 2.0 + STAR_W } else { BAR_PAD };
    up + BAR_PAD + crumbs + star
}

/// Computes a full [`Layout`] purely from `params`, `segments`, and `measure`.
pub(crate) fn compute_layout<K>(
    params: LayoutParams,
    segments: &[Segment<K>],
    mut measure: impl FnMut(usize, &str, bool) -> f32,
) -> Layout {
    let area = params.area;
    // H1: Reject sub-1 logical px rectangles so inner height clamping can never panic.
    if !sane(area) {
        return Layout::empty(params.editing);
    }

    let n = segments.len();
    let mut seg_widths = Vec::with_capacity(n);
    let mut sep_widths = Vec::with_capacity(n);
    let mut total_crumbs_w = 0.0f32;
    for (i, seg) in segments.iter().enumerate() {
        let is_last = i + 1 == n;
        let sw = seg_natural_width(seg, measure(i, &seg.label, is_last));
        let pw = sep_width(params.separator, params.trailing_chevron, i, n);
        seg_widths.push(sw);
        sep_widths.push(pw);
        total_crumbs_w += sw + pw;
    }

    let up_nat = if params.show_up {
        UP_W + BUTTON_GAP
    } else {
        0.0
    };
    let star_nat = if params.show_star {
        2.0 + STAR_W
    } else {
        BAR_PAD
    };
    let natural_width = up_nat + BAR_PAD + total_crumbs_w + star_nat;

    // H4: Single space contract. In fit_content breadcrumb mode, constrain the bar's own painted
    // footprint (including Up and Star) to `natural_width.min(area.w)`, so `remaining_rect` is
    // strictly adjacent and never overlaps any bar control or frame.
    let bar_w = if params.fit_content && !params.editing {
        natural_width.min(area.w).max(1.0)
    } else {
        area.w
    };
    let used_rect = Rect::new(area.x, area.y, bar_w, area.h);
    let remaining_rect = Rect::new(
        used_rect.right(),
        area.y,
        (area.right() - used_rect.right()).max(0.0),
        area.h,
    );

    let up_rect = params.show_up.then(|| {
        let w = UP_W.min(used_rect.w);
        Rect::new(used_rect.x, used_rect.y, w, used_rect.h)
    });
    let box_x = match up_rect {
        Some(u) => (u.right() + BUTTON_GAP).min(used_rect.right()),
        None => used_rect.x,
    };
    let box_w = (used_rect.right() - box_x).max(0.0);
    let box_rect = Rect::new(box_x, used_rect.y, box_w, used_rect.h);
    let field_rect = box_rect;

    let star_rect = (params.show_star && box_rect.w > 0.0).then(|| {
        let w = STAR_W.min(box_rect.w);
        Rect::new(box_rect.right() - w, box_rect.y, w, box_rect.h)
    });

    let text_left = field::PAD;
    let text_right = if star_rect.is_some() {
        STAR_W + 2.0
    } else {
        field::PAD
    };
    let text_rect = Rect::new(
        box_rect.x + text_left,
        box_rect.y,
        (box_rect.w - text_left - text_right).max(0.0),
        box_rect.h,
    );

    let message_rect = (params.has_message && box_rect.w > 0.0)
        .then(|| Rect::new(box_rect.x, box_rect.bottom(), box_rect.w, MESSAGE_H));

    let (strip_x, strip_w) = match star_rect {
        Some(s) => {
            let avail = (s.x - box_rect.x).max(0.0);
            let (pad_l, pad_r) = if avail >= BAR_PAD + 3.0 {
                (BAR_PAD, 2.0)
            } else {
                (0.0, 0.0)
            };
            (box_rect.x + pad_l, (avail - pad_l - pad_r).max(0.0))
        }
        None => {
            let pad = if box_rect.w >= BAR_PAD * 2.0 + 1.0 {
                BAR_PAD
            } else {
                0.0
            };
            (box_rect.x + pad, (box_rect.w - pad * 2.0).max(0.0))
        }
    };
    let strip_right = strip_x + strip_w;
    // Safe because `area.h >= 1.0`.
    let inner_h = (box_rect.h - 4.0).clamp(1.0, box_rect.h);
    let inner_y = box_rect.cy() - inner_h / 2.0;
    let strip_rect = Rect::new(strip_x, inner_y, strip_w, inner_h);

    // M5: Edit mode exposes no breadcrumb segments, chevrons, overflow or empty-bar rect.
    if params.editing {
        return Layout {
            area,
            box_rect,
            strip_rect,
            scroll_view_rect: strip_rect,
            up_rect,
            star_rect,
            field_rect,
            text_rect,
            message_rect,
            used_rect,
            remaining_rect,
            natural_width,
            ..Layout::empty(true)
        };
    }

    let mut visible = Vec::new();
    let mut hidden = 0..0;
    let mut overflow_rect = None;
    let mut overflow_sep_rect = None;
    let mut scroll_left_rect = None;
    let mut scroll_right_rect = None;
    let mut scroll_view_rect = strip_rect;
    let mut scroll = 0.0f32;
    let mut max_scroll = 0.0f32;
    let mut content_end_x = strip_x;

    if n > 0 && strip_w > 0.0 {
        match params.overflow {
            Overflow::Scroll => {
                let out = layout_scroll(
                    strip_rect,
                    &seg_widths,
                    &sep_widths,
                    total_crumbs_w,
                    params.separator,
                    params.trailing_chevron,
                    params.scroll_anchor,
                );
                visible = out.visible;
                hidden = out.hidden;
                overflow_rect = out.overflow_rect;
                scroll_left_rect = out.scroll_left_rect;
                scroll_right_rect = out.scroll_right_rect;
                scroll_view_rect = out.scroll_view_rect;
                scroll = out.scroll;
                max_scroll = out.max_scroll;
                content_end_x = out.content_end_x;
            }
            Overflow::CollapseMiddle => {
                if total_crumbs_w <= strip_w {
                    let mut x = strip_x;
                    for i in 0..n {
                        push_segment(
                            &mut visible,
                            i,
                            x,
                            inner_y,
                            seg_widths[i],
                            inner_h,
                            false,
                            params.separator,
                            params.trailing_chevron,
                            n,
                        );
                        x += seg_widths[i] + sep_widths[i];
                    }
                    content_end_x = x.min(strip_right);
                } else if n == 1 {
                    // L1: Single segment narrow fallback — keep the chevron when room allows,
                    // otherwise give all of `strip_w` to the elided segment so it never vanishes.
                    let sep_w = sep_widths[0];
                    if strip_w >= MIN_SEGMENT_W + sep_w {
                        let w = (strip_w - sep_w).min(seg_widths[0]);
                        let elided = w + 0.5 < seg_widths[0];
                        push_segment(
                            &mut visible,
                            0,
                            strip_x,
                            inner_y,
                            w,
                            inner_h,
                            elided,
                            params.separator,
                            params.trailing_chevron,
                            n,
                        );
                        content_end_x = (strip_x + w + sep_w).min(strip_right);
                    } else {
                        let w = strip_w.min(seg_widths[0]);
                        let elided = w + 0.5 < seg_widths[0];
                        let rect = Rect::new(strip_x, inner_y, w, inner_h);
                        visible.push(SegmentLayout {
                            index: 0,
                            rect,
                            draw_rect: rect,
                            chevron_rect: None,
                            chevron_draw_rect: None,
                            separator_rect: None,
                            elided,
                        });
                        content_end_x = (strip_x + w).min(strip_right);
                    }
                } else {
                    // n >= 2 and total_crumbs_w > strip_w: collapse middle into "…".
                    let ov_total = OVERFLOW_W + SEPARATOR_W;
                    let first_total = seg_widths[0] + sep_widths[0];
                    let last = n - 1;
                    let last_sep = sep_widths[last];
                    let last_full = seg_widths[last] + last_sep;

                    let keep_first_full_last =
                        n >= 3 && first_total + ov_total + last_full <= strip_w;
                    let keep_first_clamped_last = !keep_first_full_last
                        && n >= 3
                        && first_total + ov_total + MIN_SEGMENT_W + last_sep <= strip_w;
                    let overflow_and_last = !keep_first_full_last
                        && !keep_first_clamped_last
                        && ov_total + MIN_SEGMENT_W.min(seg_widths[last]) + last_sep <= strip_w;

                    if keep_first_full_last {
                        let mut tail_start = last;
                        let mut used = first_total + ov_total + last_full;
                        let mut k = last;
                        while k > 2 {
                            k -= 1;
                            let add = seg_widths[k] + sep_widths[k];
                            if used + add <= strip_w {
                                used += add;
                                tail_start = k;
                            } else {
                                break;
                            }
                        }
                        hidden = 1..tail_start;
                        let mut x = strip_x;
                        push_segment(
                            &mut visible,
                            0,
                            x,
                            inner_y,
                            seg_widths[0],
                            inner_h,
                            false,
                            params.separator,
                            params.trailing_chevron,
                            n,
                        );
                        x += first_total;
                        overflow_rect = Some(Rect::new(x, inner_y, OVERFLOW_W, inner_h));
                        overflow_sep_rect =
                            Some(Rect::new(x + OVERFLOW_W, inner_y, SEPARATOR_W, inner_h));
                        x += ov_total;
                        for i in tail_start..n {
                            push_segment(
                                &mut visible,
                                i,
                                x,
                                inner_y,
                                seg_widths[i],
                                inner_h,
                                false,
                                params.separator,
                                params.trailing_chevron,
                                n,
                            );
                            x += seg_widths[i] + sep_widths[i];
                        }
                        content_end_x = x.min(strip_right);
                    } else if keep_first_clamped_last {
                        hidden = 1..last;
                        let mut x = strip_x;
                        push_segment(
                            &mut visible,
                            0,
                            x,
                            inner_y,
                            seg_widths[0],
                            inner_h,
                            false,
                            params.separator,
                            params.trailing_chevron,
                            n,
                        );
                        x += first_total;
                        overflow_rect = Some(Rect::new(x, inner_y, OVERFLOW_W, inner_h));
                        overflow_sep_rect =
                            Some(Rect::new(x + OVERFLOW_W, inner_y, SEPARATOR_W, inner_h));
                        x += ov_total;
                        let rem = (strip_right - x - last_sep).max(0.0);
                        let w = seg_widths[last].min(rem);
                        let elided = w + 0.5 < seg_widths[last];
                        push_segment(
                            &mut visible,
                            last,
                            x,
                            inner_y,
                            w,
                            inner_h,
                            elided,
                            params.separator,
                            params.trailing_chevron,
                            n,
                        );
                        content_end_x = (x + w + last_sep).min(strip_right);
                    } else if overflow_and_last {
                        hidden = 0..last;
                        let mut x = strip_x;
                        overflow_rect = Some(Rect::new(x, inner_y, OVERFLOW_W, inner_h));
                        overflow_sep_rect =
                            Some(Rect::new(x + OVERFLOW_W, inner_y, SEPARATOR_W, inner_h));
                        x += ov_total;
                        let rem = (strip_right - x - last_sep).max(0.0);
                        let w = seg_widths[last].min(rem);
                        let elided = w + 0.5 < seg_widths[last];
                        push_segment(
                            &mut visible,
                            last,
                            x,
                            inner_y,
                            w,
                            inner_h,
                            elided,
                            params.separator,
                            params.trailing_chevron,
                            n,
                        );
                        content_end_x = (x + w + last_sep).min(strip_right);
                    } else {
                        // L1: Minimum-width fallback — overflow-only button listing ALL segments
                        // so every ancestor and the current location stay reachable even below
                        // `CHEVRON_W`.
                        hidden = 0..n;
                        let ov_w = OVERFLOW_W.min(strip_w);
                        overflow_rect = Some(Rect::new(strip_x, inner_y, ov_w, inner_h));
                        content_end_x = (strip_x + ov_w).min(strip_right);
                    }
                }
            }
        }
    }

    let empty_end = scroll_right_rect.map_or(strip_right, |r| r.x);
    let empty_rect = Rect::new(
        content_end_x,
        box_rect.y,
        (empty_end - content_end_x).max(0.0),
        box_rect.h,
    );

    Layout {
        area,
        box_rect,
        strip_rect,
        scroll_view_rect,
        up_rect,
        overflow_rect,
        overflow_sep_rect,
        scroll_left_rect,
        scroll_right_rect,
        star_rect,
        empty_rect,
        field_rect,
        text_rect,
        message_rect,
        used_rect,
        remaining_rect,
        natural_width,
        scroll,
        max_scroll,
        hidden,
        visible,
        editing: false,
    }
}

#[allow(clippy::too_many_arguments)]
fn push_segment(
    visible: &mut Vec<SegmentLayout>,
    index: usize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    elided: bool,
    separator: Separator,
    trailing_chevron: bool,
    total: usize,
) {
    let rect = Rect::new(x, y, w, h);
    let has_ch = has_chevron(separator, trailing_chevron, index, total);
    let has_ps = has_passive_sep(separator, index, total);
    let chevron_rect = has_ch.then(|| Rect::new(rect.right(), y, CHEVRON_W, h));
    let separator_rect = has_ps.then(|| Rect::new(rect.right(), y, SEPARATOR_W, h));
    visible.push(SegmentLayout {
        index,
        rect,
        draw_rect: rect,
        chevron_rect,
        chevron_draw_rect: chevron_rect,
        separator_rect,
        elided,
    });
}

fn seg_natural_width<K>(seg: &Segment<K>, measured_label: f32) -> f32 {
    let label_w = sanitize_non_neg(measured_label);
    let icon_w = if seg.icon.is_some() {
        SEGMENT_ICON + ICON_GAP
    } else {
        0.0
    };
    (label_w + icon_w + 2.0 * SEGMENT_PAD)
        .ceil()
        .max(MIN_SEGMENT_W)
}

pub(crate) fn has_chevron(
    separator: Separator,
    trailing_chevron: bool,
    index: usize,
    total: usize,
) -> bool {
    separator == Separator::Chevron && (index + 1 < total || trailing_chevron)
}

pub(crate) fn has_passive_sep(separator: Separator, index: usize, total: usize) -> bool {
    separator != Separator::Chevron && index + 1 < total
}

fn sep_width(separator: Separator, trailing_chevron: bool, index: usize, total: usize) -> f32 {
    if has_chevron(separator, trailing_chevron, index, total) {
        CHEVRON_W
    } else if has_passive_sep(separator, index, total) {
        SEPARATOR_W
    } else {
        0.0
    }
}

pub(crate) fn clip_x(r: Rect, bounds: Rect) -> Option<Rect> {
    let x0 = r.x.max(bounds.x);
    let x1 = r.right().min(bounds.right());
    (x1 > x0 && r.h > 0.0).then(|| Rect::new(x0, r.y, x1 - x0, r.h))
}

pub(crate) fn sanitize_non_neg(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

/// True when `r` is finite and at least 1×1 logical px (H1).
pub(crate) fn sane(r: Rect) -> bool {
    r.w >= 1.0
        && r.h >= 1.0
        && [r.x, r.y, r.w, r.h, r.right(), r.bottom()]
            .into_iter()
            .all(f32::is_finite)
}

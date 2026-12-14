//! Pure geometry for [`super::PathBar`]: turns a bounding rectangle and a text-measurement
//! function into per-segment hit rectangles, chevron rectangles, overflow collapse or scroll
//! state, empty-space hit area, and used/remaining space.
//!
//! Nothing here reads a clock, mutates the model or requires a [`Painter`](crate::gfx::Painter):
//! tests pass a plain width closure, and callers with a painter use [`super::PathBar::layout`].

use std::ops::Range;

use crate::controls::field;
use crate::gfx::Rect;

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
    /// Outside the path bar (and outside any open popup).
    #[default]
    Outside,
    /// The optional Up button at the left.
    Up,
    /// The `"…"` overflow button representing collapsed middle segments.
    Overflow,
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
    /// Hit rectangle of the segment button (clipped to the breadcrumb strip in scroll mode).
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
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub(crate) area: Rect,
    pub(crate) box_rect: Rect,
    pub(crate) strip_rect: Rect,
    pub(crate) up_rect: Option<Rect>,
    pub(crate) overflow_rect: Option<Rect>,
    pub(crate) overflow_sep_rect: Option<Rect>,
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
    /// An empty layout for a degenerate (zero, negative, NaN or infinite) bounding rectangle.
    pub(crate) fn empty(editing: bool) -> Layout {
        Layout {
            area: Rect::default(),
            box_rect: Rect::default(),
            strip_rect: Rect::default(),
            up_rect: None,
            overflow_rect: None,
            overflow_sep_rect: None,
            star_rect: None,
            empty_rect: Rect::default(),
            field_rect: Rect::default(),
            text_rect: Rect::default(),
            message_rect: None,
            used_rect: Rect::default(),
            remaining_rect: Rect::default(),
            natural_width: 0.0,
            scroll: 0.0,
            max_scroll: 0.0,
            hidden: 0..0,
            visible: Vec::new(),
            editing,
        }
    }

    /// The bounding rectangle given to layout.
    pub fn area(&self) -> Rect {
        self.area
    }

    /// The rounded bar frame rectangle (excluding the optional left Up button).
    pub fn box_rect(&self) -> Rect {
        self.box_rect
    }

    /// The inner strip rectangle in which breadcrumb segments are laid out and clipped.
    pub fn strip_rect(&self) -> Rect {
        self.strip_rect
    }

    /// The optional Up button's rectangle, or `None` when the Up button is disabled.
    pub fn up_rect(&self) -> Option<Rect> {
        self.up_rect
    }

    /// The `"…"` overflow button's rectangle, or `None` when nothing is collapsed.
    pub fn overflow_rect(&self) -> Option<Rect> {
        self.overflow_rect
    }

    /// The optional Star (favourite) button's rectangle, or `None` when the star is disabled.
    pub fn star_rect(&self) -> Option<Rect> {
        self.star_rect
    }

    /// The clickable empty space inside the bar after the last segment.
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

    /// The portion of [`Self::area`] actually used by the path bar's controls and visible
    /// segments. In edit mode this is the whole [`Self::area`]. Callers placing an inline control
    /// (such as a filter box) beside the path bar can inspect this or [`Self::remaining_rect`].
    pub fn used_rect(&self) -> Rect {
        self.used_rect
    }

    /// The unused portion of [`Self::area`] to the right of [`Self::used_rect`].
    pub fn remaining_rect(&self) -> Rect {
        self.remaining_rect
    }

    /// The unconstrained width the path bar would take to show every segment without collapsing
    /// or scrolling, in logical px.
    pub fn natural_width(&self) -> f32 {
        self.natural_width
    }

    /// The effective horizontal scroll offset in [`Overflow::Scroll`] mode (always `0.0` in
    /// [`Overflow::CollapseMiddle`]).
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

    /// Every visible breadcrumb segment in left-to-right order, with its hit rectangle and
    /// optional chevron rectangle.
    pub fn visible_segments(&self) -> &[SegmentLayout] {
        &self.visible
    }

    /// The range of segment indices collapsed into the `"…"` overflow menu (empty when nothing is
    /// collapsed or in [`Overflow::Scroll`]).
    pub fn hidden_segments(&self) -> Range<usize> {
        self.hidden.clone()
    }

    /// The hit (and drop-target) rectangle of segment `index`, or `None` if hidden in overflow or
    /// scrolled completely out of view.
    pub fn segment_rect(&self, index: usize) -> Option<Rect> {
        self.visible
            .iter()
            .find(|s| s.index == index)
            .map(|s| s.rect)
    }

    /// The hit rectangle of segment `index`'s chevron button, or `None` if it has none or is not
    /// visible.
    pub fn chevron_rect(&self, index: usize) -> Option<Rect> {
        self.visible
            .iter()
            .find(|s| s.index == index)
            .and_then(|s| s.chevron_rect)
    }

    /// The segment index under `(x, y)`, if any: convenience hit-test for drag-and-drop targets.
    /// Returns `None` in edit mode or for non-finite coordinates.
    pub fn segment_at(&self, x: f32, y: f32) -> Option<usize> {
        match self.hit(x, y) {
            Hit::Segment(i) => Some(i),
            _ => None,
        }
    }

    /// What part of the path bar (excluding open popups) lies under `(x, y)`. Non-finite points
    /// always return [`Hit::Outside`].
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
        // Any remaining point inside the box (padding, passive separators, or trailing space)
        // counts as empty bar space so clicking anywhere not on a button enters edit mode.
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

    /// Everything [`super::draw_pathbar`] can paint (bar plus optional message band), or `None`
    /// when the layout is empty.
    pub fn damage_rect(&self) -> Option<Rect> {
        if !sane(self.area) {
            return None;
        }
        let extra = if self.message_rect.is_some() {
            MESSAGE_H
        } else {
            0.0
        };
        Some(Rect::new(
            self.area.x,
            self.area.y,
            self.area.w,
            self.area.h + extra,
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
    if !sane(area) {
        return Layout::empty(params.editing);
    }

    let up_rect = params.show_up.then(|| {
        let w = UP_W.min(area.w);
        Rect::new(area.x, area.y, w, area.h)
    });
    let box_x = match up_rect {
        Some(u) => (u.right() + BUTTON_GAP).min(area.right()),
        None => area.x,
    };
    let box_w = (area.right() - box_x).max(0.0);
    let box_rect = Rect::new(box_x, area.y, box_w, area.h);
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

    let strip_x = (box_rect.x + BAR_PAD).min(box_rect.right());
    let strip_right = star_rect
        .map_or(box_rect.right() - BAR_PAD, |s| s.x - 2.0)
        .max(strip_x);
    let strip_w = (strip_right - strip_x).max(0.0);
    let inner_h = (box_rect.h - 4.0).clamp(1.0, box_rect.h);
    let inner_y = box_rect.cy() - inner_h / 2.0;
    let strip_rect = Rect::new(strip_x, inner_y, strip_w, inner_h);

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

    let mut visible = Vec::new();
    let mut hidden = 0..0;
    let mut overflow_rect = None;
    let mut overflow_sep_rect = None;
    let mut scroll = 0.0f32;
    let mut max_scroll = 0.0f32;
    let mut content_end_x = strip_x;

    if n > 0 && strip_w > 0.0 {
        match params.overflow {
            Overflow::Scroll => {
                max_scroll = (total_crumbs_w - strip_w).max(0.0);
                // Compute start x of each segment in content coordinates.
                let mut starts = Vec::with_capacity(n);
                let mut cx = 0.0f32;
                for i in 0..n {
                    starts.push(cx);
                    cx += seg_widths[i] + sep_widths[i];
                }
                scroll = match params.scroll_anchor {
                    ScrollAnchor::End => max_scroll,
                    ScrollAnchor::Offset(off) => sanitize_non_neg(off).clamp(0.0, max_scroll),
                    ScrollAnchor::Reveal { base, index } => {
                        let mut s = sanitize_non_neg(base).clamp(0.0, max_scroll);
                        if index < n {
                            let a = starts[index];
                            let b = a + seg_widths[index] + sep_widths[index];
                            if b > s + strip_w {
                                s = (b - strip_w).clamp(0.0, max_scroll);
                            }
                            if a < s {
                                s = a.clamp(0.0, max_scroll);
                            }
                        }
                        s
                    }
                };
                for i in 0..n {
                    let draw_x = strip_x + starts[i] - scroll;
                    let draw_r = Rect::new(draw_x, inner_y, seg_widths[i], inner_h);
                    let clipped = clip_x(draw_r, strip_rect);
                    let has_ch = has_chevron(params.separator, params.trailing_chevron, i, n);
                    let has_ps = has_passive_sep(params.separator, i, n);
                    let ch_draw =
                        has_ch.then(|| Rect::new(draw_r.right(), inner_y, sep_widths[i], inner_h));
                    let ch_clip = ch_draw.and_then(|r| clip_x(r, strip_rect));
                    let ps_clip = has_ps
                        .then(|| Rect::new(draw_r.right(), inner_y, sep_widths[i], inner_h))
                        .and_then(|r| clip_x(r, strip_rect));
                    if let Some(rect) = clipped {
                        visible.push(SegmentLayout {
                            index: i,
                            rect,
                            draw_rect: draw_r,
                            chevron_rect: ch_clip,
                            chevron_draw_rect: ch_draw,
                            separator_rect: ps_clip,
                            elided: false,
                        });
                    }
                }
                content_end_x = (strip_x + total_crumbs_w - scroll).clamp(strip_x, strip_right);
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
                    let sep_w = sep_widths[0];
                    let avail = (strip_w - sep_w).max(0.0);
                    let w = seg_widths[0].min(avail);
                    let elided = w + 0.5 < seg_widths[0];
                    if w > 0.0 {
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
                        // Greedily add trailing segments from right to left while keeping at least
                        // one middle segment (index 1) hidden.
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
                        // Extremely narrow strip: show only the current segment elided.
                        hidden = 0..last;
                        let avail = (strip_w - last_sep).max(0.0);
                        let w = seg_widths[last].min(avail);
                        let elided = w + 0.5 < seg_widths[last];
                        if w > 0.0 {
                            push_segment(
                                &mut visible,
                                last,
                                strip_x,
                                inner_y,
                                w,
                                inner_h,
                                elided,
                                params.separator,
                                params.trailing_chevron,
                                n,
                            );
                            content_end_x = (strip_x + w + last_sep).min(strip_right);
                        }
                    }
                }
            }
        }
    }

    let empty_rect = Rect::new(
        content_end_x,
        box_rect.y,
        (strip_right - content_end_x).max(0.0),
        box_rect.h,
    );

    let used_w = if params.editing {
        area.w
    } else {
        let crumbs_used = (content_end_x - strip_x).max(0.0);
        let up_used = up_rect.map_or(0.0, |u| u.w + BUTTON_GAP);
        let star_used = star_rect.map_or(BAR_PAD, |s| 2.0 + s.w);
        (up_used + BAR_PAD + crumbs_used + star_used).min(area.w)
    };
    let used_rect = Rect::new(area.x, area.y, used_w, area.h);
    let remaining_rect = Rect::new(
        used_rect.right(),
        area.y,
        (area.right() - used_rect.right()).max(0.0),
        area.h,
    );

    Layout {
        area,
        box_rect,
        strip_rect,
        up_rect,
        overflow_rect,
        overflow_sep_rect,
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
        editing: params.editing,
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

fn has_passive_sep(separator: Separator, index: usize, total: usize) -> bool {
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

fn clip_x(r: Rect, bounds: Rect) -> Option<Rect> {
    let x0 = r.x.max(bounds.x);
    let x1 = r.right().min(bounds.right());
    (x1 > x0 && r.h > 0.0).then(|| Rect::new(x0, r.y, x1 - x0, r.h))
}

fn sanitize_non_neg(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

pub(crate) fn sane(r: Rect) -> bool {
    r.w > 0.0
        && r.h > 0.0
        && [r.x, r.y, r.w, r.h, r.right(), r.bottom()]
            .into_iter()
            .all(f32::is_finite)
}

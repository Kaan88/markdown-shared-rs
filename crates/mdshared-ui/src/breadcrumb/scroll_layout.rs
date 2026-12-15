//! Horizontal scroll-strip layout calculation for [`Overflow::Scroll`](super::Overflow::Scroll).

use std::ops::Range;

use crate::gfx::Rect;

use super::layout::{
    ScrollAnchor, SegmentLayout, clip_x, has_chevron, has_passive_sep, sanitize_non_neg,
};
use super::{MIN_SEGMENT_W, OVERFLOW_W, SCROLL_BTN_W, Separator};

pub(crate) struct ScrollLayoutOut {
    pub visible: Vec<SegmentLayout>,
    pub hidden: Range<usize>,
    pub overflow_rect: Option<Rect>,
    pub scroll_left_rect: Option<Rect>,
    pub scroll_right_rect: Option<Rect>,
    pub scroll_view_rect: Rect,
    pub scroll: f32,
    pub max_scroll: f32,
    pub content_end_x: f32,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn layout_scroll(
    strip_rect: Rect,
    seg_widths: &[f32],
    sep_widths: &[f32],
    total_crumbs_w: f32,
    separator: Separator,
    trailing_chevron: bool,
    scroll_anchor: ScrollAnchor,
) -> ScrollLayoutOut {
    let n = seg_widths.len();
    let strip_x = strip_rect.x;
    let strip_w = strip_rect.w;
    let strip_right = strip_rect.right();
    let inner_y = strip_rect.y;
    let inner_h = strip_rect.h;

    let mut visible = Vec::new();
    let mut hidden = 0..0;
    let mut overflow_rect = None;
    let mut scroll_left_rect = None;
    let mut scroll_right_rect = None;
    let mut scroll_view_rect;
    let mut scroll = 0.0f32;
    let mut max_scroll = 0.0f32;
    let mut content_end_x = strip_x;

    let mut starts = Vec::with_capacity(n);
    let mut cx = 0.0f32;
    for i in 0..n {
        starts.push(cx);
        cx += seg_widths[i] + sep_widths[i];
    }

    let narrow_fallback = |visible: &mut Vec<SegmentLayout>,
                           overflow_rect: &mut Option<Rect>,
                           hidden: &mut Range<usize>,
                           content_end_x: &mut f32| {
        if n >= 2 {
            let ov_w = OVERFLOW_W.min(strip_w);
            *overflow_rect = Some(Rect::new(strip_x, inner_y, ov_w, inner_h));
            *hidden = 0..n;
            *content_end_x = (strip_x + ov_w).min(strip_right);
        } else {
            visible.push(SegmentLayout {
                index: 0,
                rect: strip_rect,
                draw_rect: strip_rect,
                chevron_rect: None,
                chevron_draw_rect: None,
                separator_rect: None,
                elided: true,
            });
            *content_end_x = strip_right;
        }
    };

    if total_crumbs_w <= strip_w {
        scroll = 0.0;
        max_scroll = 0.0;
        scroll_view_rect = strip_rect;
    } else if strip_w < MIN_SEGMENT_W + SCROLL_BTN_W {
        // M5: Too narrow for scroll buttons + a segment; fall back so viewport is never empty.
        scroll = 0.0;
        max_scroll = 0.0;
        scroll_view_rect = strip_rect;
        narrow_fallback(
            &mut visible,
            &mut overflow_rect,
            &mut hidden,
            &mut content_end_x,
        );
    } else {
        // M8 / L2: Reserve leading/trailing indicator slots; `End` rests on a whole segment.
        let hint_w = SCROLL_BTN_W.min((strip_w / 3.0).floor().max(0.0));
        let (mut left_w, mut right_w) = (hint_w, 0.0f32);
        for _ in 0..3 {
            let view_w = (strip_w - left_w - right_w).max(0.0);
            let end_scroll = resting_end_scroll(&starts, total_crumbs_w, view_w);
            max_scroll = (total_crumbs_w - view_w).max(0.0).max(end_scroll);
            scroll = resolve_scroll(
                scroll_anchor,
                &starts,
                seg_widths,
                sep_widths,
                view_w,
                max_scroll,
                end_scroll,
            );
            let nl = if scroll > 0.5 && hint_w > 0.0 {
                hint_w
            } else {
                0.0
            };
            let nr = if scroll + 0.5 < max_scroll && hint_w > 0.0 {
                hint_w
            } else {
                0.0
            };
            if (nl - left_w).abs() < 0.01 && (nr - right_w).abs() < 0.01 {
                break;
            }
            left_w = nl;
            right_w = nr;
        }
        let final_view_w = (strip_w - left_w - right_w).max(0.0);
        scroll_left_rect = (left_w > 0.0).then(|| Rect::new(strip_x, inner_y, left_w, inner_h));
        scroll_right_rect =
            (right_w > 0.0).then(|| Rect::new(strip_right - right_w, inner_y, right_w, inner_h));
        scroll_view_rect = Rect::new(strip_x + left_w, inner_y, final_view_w, inner_h);
    }

    if overflow_rect.is_none() && visible.is_empty() {
        // H1: Use one consistent geometry (`seg_widths[i]`) for starts, scroll limits, drawing
        // and hit-testing, clipping rendered rects to `scroll_view_rect`.
        for i in 0..n {
            let draw_x = scroll_view_rect.x + starts[i] - scroll;
            let draw_r = Rect::new(draw_x, inner_y, seg_widths[i], inner_h);
            let clipped = clip_x(draw_r, scroll_view_rect);
            let has_ch = has_chevron(separator, trailing_chevron, i, n);
            let has_ps = has_passive_sep(separator, i, n);
            let sep_x = draw_r.right();
            let ch_draw = has_ch.then(|| Rect::new(sep_x, inner_y, sep_widths[i], inner_h));
            let ch_clip = ch_draw.and_then(|r| clip_x(r, scroll_view_rect));
            let ps_clip = has_ps
                .then(|| Rect::new(sep_x, inner_y, sep_widths[i], inner_h))
                .and_then(|r| clip_x(r, scroll_view_rect));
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
        if visible.is_empty() {
            scroll_left_rect = None;
            scroll_right_rect = None;
            scroll_view_rect = strip_rect;
            scroll = 0.0;
            max_scroll = 0.0;
            narrow_fallback(
                &mut visible,
                &mut overflow_rect,
                &mut hidden,
                &mut content_end_x,
            );
        } else {
            content_end_x = (scroll_view_rect.x + total_crumbs_w - scroll)
                .clamp(scroll_view_rect.x, scroll_view_rect.right());
        }
    }

    ScrollLayoutOut {
        visible,
        hidden,
        overflow_rect,
        scroll_left_rect,
        scroll_right_rect,
        scroll_view_rect,
        scroll,
        max_scroll,
        content_end_x,
    }
}

fn resting_end_scroll(starts: &[f32], total_crumbs_w: f32, view_w: f32) -> f32 {
    if total_crumbs_w <= view_w || starts.is_empty() {
        return 0.0;
    }
    starts
        .iter()
        .copied()
        .find(|&s| total_crumbs_w - s <= view_w + 0.5)
        .unwrap_or_else(|| *starts.last().unwrap_or(&0.0))
}

fn resolve_scroll(
    anchor: ScrollAnchor,
    starts: &[f32],
    seg_widths: &[f32],
    sep_widths: &[f32],
    view_w: f32,
    max_scroll: f32,
    resting_end: f32,
) -> f32 {
    match anchor {
        ScrollAnchor::End => resting_end.clamp(0.0, max_scroll),
        ScrollAnchor::Offset(off) => sanitize_non_neg(off).clamp(0.0, max_scroll),
        ScrollAnchor::Reveal { base, index } => {
            let mut s = sanitize_non_neg(base).clamp(0.0, max_scroll);
            if index < starts.len() {
                let a = starts[index];
                let b = a + seg_widths[index] + sep_widths[index];
                if b > s + view_w {
                    s = (b - view_w).clamp(0.0, max_scroll);
                }
                if a < s {
                    s = a.clamp(0.0, max_scroll);
                }
            }
            s
        }
    }
}

//! Pure geometry and layout tests for [`PathBar`] (H1, H4, M5, M8, L1, L2, plus baseline).

use crate::gfx::Rect;
use crate::tokens::Sizes;

use super::{CHEVRON_W, HEIGHT, Hit, Layout, Overflow, PathBar, SCROLL_BTN_W, Segment, Separator};

fn approx_measure(_index: usize, label: &str, _is_last: bool) -> f32 {
    label.chars().count() as f32 * 8.0
}

fn local_bar() -> PathBar<String> {
    PathBar::new()
        .with_segments([
            Segment::new("C:\\", "C:\\".to_string()),
            Segment::new("Users", "C:\\Users".to_string()),
            Segment::new("kaan", "C:\\Users\\kaan".to_string()),
            Segment::new("Projects", "C:\\Users\\kaan\\Projects".to_string()),
            Segment::new("mdfile", "C:\\Users\\kaan\\Projects\\mdfile".to_string()),
        ])
        .with_edit_text("C:\\Users\\kaan\\Projects\\mdfile")
}

fn remote_bar() -> PathBar<String> {
    PathBar::new()
        .with_segments([
            Segment::new("sftp://prod", "sftp://prod/".to_string()),
            Segment::new("srv", "sftp://prod/srv".to_string()),
            Segment::new("www", "sftp://prod/srv/www".to_string()),
            Segment::new("releases", "sftp://prod/srv/www/releases".to_string()),
            Segment::new(
                "2026-04",
                "sftp://prod/srv/www/releases/2026-04".to_string(),
            ),
        ])
        .with_separator(Separator::Slash)
        .with_overflow(Overflow::Scroll)
        .with_up(true)
        .with_star(true)
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    if a.w <= 0.0 || a.h <= 0.0 || b.w <= 0.0 || b.h <= 0.0 {
        return false;
    }
    a.x < b.right() - 1e-4
        && b.x < a.right() - 1e-4
        && a.y < b.bottom() - 1e-4
        && b.y < a.bottom() - 1e-4
}

fn assert_remaining_is_disjoint_from_all_controls(layout: &Layout) {
    let rem = layout.remaining_rect();
    let controls: Vec<(&str, Rect)> = [
        ("used_rect", Some(layout.used_rect())),
        ("box_rect", Some(layout.box_rect())),
        ("strip_rect", Some(layout.strip_rect())),
        ("scroll_view_rect", Some(layout.scroll_view_rect())),
        ("field_rect", Some(layout.field_rect())),
        ("empty_rect", Some(layout.empty_rect())),
        ("up_rect", layout.up_rect()),
        ("star_rect", layout.star_rect()),
        ("overflow_rect", layout.overflow_rect()),
        ("scroll_left_rect", layout.scroll_left_rect()),
        ("scroll_right_rect", layout.scroll_right_rect()),
    ]
    .into_iter()
    .filter_map(|(name, r)| r.map(|rect| (name, rect)))
    .collect();

    for (name, r) in &controls {
        assert!(
            !rects_overlap(rem, *r),
            "remaining_rect {rem:?} overlapped {name} {r:?}"
        );
    }
    for seg in layout.visible_segments() {
        assert!(
            !rects_overlap(rem, seg.rect),
            "remaining_rect {rem:?} overlapped segment {} {:?}",
            seg.index,
            seg.rect
        );
        if let Some(ch) = seg.chevron_rect {
            assert!(
                !rects_overlap(rem, ch),
                "remaining_rect {rem:?} overlapped chevron {} {ch:?}",
                seg.index
            );
        }
    }
    if rem.w > 0.5 && rem.h > 0.5 {
        assert_eq!(layout.hit(rem.cx(), rem.cy()), Hit::Outside);
        assert_eq!(layout.hit(rem.x + 0.5, rem.cy()), Hit::Outside);
    }
}

#[test]
fn wide_layout_shows_all_segments_and_empty_tail_without_collapsing() {
    let bar = local_bar();
    let area = Rect::new(10.0, 20.0, 720.0, HEIGHT);
    let layout = bar.layout_with(area, approx_measure);

    assert_eq!(layout.visible_segments().len(), 5);
    assert!(layout.hidden_segments().is_empty());
    assert!(layout.overflow_rect().is_none());
    assert!(layout.up_rect().is_none());
    assert!(layout.star_rect().is_none());
    assert!(layout.empty_rect().w > 40.0);
    assert_eq!(layout.used_rect(), area);
    assert_eq!(layout.remaining_rect().w, 0.0);

    for i in 0..5 {
        let r = layout.segment_rect(i).expect("visible segment rect");
        assert_eq!(layout.hit(r.cx(), r.cy()), Hit::Segment(i));
        assert_eq!(layout.segment_at(r.cx(), r.cy()), Some(i));
        let ch = layout.chevron_rect(i).expect("chevron rect");
        assert_eq!(layout.hit(ch.cx(), ch.cy()), Hit::Chevron(i));
    }
    let e = layout.empty_rect();
    assert_eq!(layout.hit(e.cx(), e.cy()), Hit::Empty);
}

// H1: heights below 1 logical px must not panic; 1.0 produces a valid layout.
#[test]
fn sub_one_pixel_heights_return_empty_layout_without_panicking() {
    let bar = local_bar().with_up(true).with_star(true);
    for h in [0.0_f32, 0.1, 0.5, 0.999] {
        let layout = bar.layout_with(Rect::new(0.0, 0.0, 400.0, h), approx_measure);
        assert_eq!(layout.area(), Rect::default(), "height {h} should be empty");
        assert!(layout.visible_segments().is_empty());
        assert_eq!(layout.hit(10.0, 0.25), Hit::Outside);
    }
    for w in [0.0_f32, 0.1, 0.5, 0.999] {
        let layout = bar.layout_with(Rect::new(0.0, 0.0, w, HEIGHT), approx_measure);
        assert_eq!(layout.area(), Rect::default(), "width {w} should be empty");
    }

    let one = bar.layout_with(Rect::new(0.0, 0.0, 400.0, 1.0), approx_measure);
    assert_eq!(one.area().h, 1.0);
    assert!(one.box_rect().h.is_finite() && one.box_rect().h >= 1.0);
    for seg in one.visible_segments() {
        assert!(seg.rect.h.is_finite() && seg.rect.h > 0.0);
    }
}

#[test]
fn degenerate_and_non_finite_inputs_never_panic() {
    let bar = local_bar().with_up(true).with_star(true);
    for r in [
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(0.0, 0.0, -50.0, HEIGHT),
        Rect::new(f32::NAN, 0.0, 300.0, HEIGHT),
        Rect::new(0.0, f32::INFINITY, 300.0, HEIGHT),
    ] {
        let l = bar.layout_with(r, approx_measure);
        assert_eq!(l.hit(f32::NAN, 10.0), Hit::Outside);
        assert_eq!(l.hit(10.0, f32::INFINITY), Hit::Outside);
        assert!(l.segment_at(10.0, 10.0).is_none());
    }
    let l = bar.layout_with(Rect::new(0.0, 0.0, 300.0, HEIGHT), |_, _, _| f32::NAN);
    assert!(l.used_rect().w.is_finite());
}

// H4: remaining_rect never overlaps Star, the bar frame, or any control in either mode.
#[test]
fn remaining_rect_never_intersects_any_control_with_or_without_fit_content() {
    let area = Rect::new(12.0, 8.0, 760.0, HEIGHT);

    // Default (fit_content = false): bar fills area, remaining_rect is empty.
    for (up, star) in [(false, false), (true, false), (false, true), (true, true)] {
        let bar = local_bar().with_up(up).with_star(star);
        let l = bar.layout_with(area, approx_measure);
        assert_eq!(l.used_rect(), area);
        assert_eq!(l.remaining_rect().w, 0.0);
        assert_remaining_is_disjoint_from_all_controls(&l);
    }

    // fit_content = true: bar shrinks box_rect + Star to content; remaining_rect is genuinely
    // unused adjacent space strictly to the right of Star.
    for (up, star) in [(false, false), (true, false), (false, true), (true, true)] {
        let bar = local_bar()
            .with_up(up)
            .with_star(star)
            .with_fit_content(true);
        let l = bar.layout_with(area, approx_measure);
        assert!(l.remaining_rect().w > 100.0);
        assert!((l.used_rect().right() - l.remaining_rect().x).abs() < 1e-3);
        assert!((l.used_rect().w + l.remaining_rect().w - area.w).abs() < 1e-3);
        if let Some(sr) = l.star_rect() {
            assert!(
                sr.right() <= l.box_rect().right() + 1e-3,
                "Star must sit inside box_rect"
            );
            assert!(
                sr.right() <= l.remaining_rect().x + 1e-3,
                "Star must sit left of remaining_rect"
            );
        }
        assert_remaining_is_disjoint_from_all_controls(&l);
    }

    // fit_content = true in Scroll mode when narrower than content: fills area, remaining empty.
    let narrow = Rect::new(0.0, 0.0, 220.0, HEIGHT);
    let rbar = remote_bar().with_fit_content(true);
    let rl = rbar.layout_with(narrow, approx_measure);
    assert_eq!(rl.remaining_rect().w, 0.0);
    assert_remaining_is_disjoint_from_all_controls(&rl);
}

#[test]
fn preferred_width_matches_fit_content_used_width_when_unconstrained() {
    let bar = local_bar()
        .with_up(true)
        .with_star(true)
        .with_fit_content(true);
    let pref = bar.preferred_width_with(approx_measure);
    let layout = bar.layout_with(Rect::new(0.0, 0.0, pref + 200.0, HEIGHT), approx_measure);
    assert!((layout.natural_width() - pref).abs() < 0.5);
    assert!((layout.used_rect().w - pref).abs() < 0.5);
    assert!((layout.remaining_rect().w - 200.0).abs() < 0.5);
}

// M5: edit mode returns no visible segments, no overflow rect, and no drop-target hits,
// while preserving natural_width.
#[test]
fn edit_mode_exposes_no_segment_or_overflow_hit_rects() {
    let mut bar = local_bar()
        .with_up(true)
        .with_star(true)
        .with_fit_content(true);
    let area = Rect::new(0.0, 0.0, 320.0, HEIGHT);
    let before = bar.layout_with(area, approx_measure);
    assert!(!before.visible_segments().is_empty());

    bar.begin_edit();
    let during = bar.layout_with(area, approx_measure);

    assert!(during.visible_segments().is_empty());
    assert!(during.hidden_segments().is_empty());
    assert!(during.overflow_rect().is_none());
    assert!(during.scroll_left_rect().is_none());
    assert!(during.scroll_right_rect().is_none());
    assert_eq!(during.empty_rect(), Rect::default());
    assert!(during.natural_width() > 0.0);
    assert!((during.natural_width() - before.natural_width()).abs() < 0.5);
    for i in 0..bar.segments().len() {
        assert!(during.segment_rect(i).is_none());
        assert!(during.chevron_rect(i).is_none());
    }
    assert!(
        during
            .segment_at(during.field_rect().cx(), during.field_rect().cy())
            .is_none()
    );
    assert_eq!(
        during.hit(during.field_rect().cx(), during.field_rect().cy()),
        Hit::Field
    );
    // In edit mode, field fills the given area (no remaining_rect).
    assert_eq!(during.used_rect(), area);
    assert_eq!(during.remaining_rect().w, 0.0);
}

// L1: collapse transitions and narrow fallback (including below CHEVRON_W).
#[test]
fn narrow_collapse_folds_middle_and_falls_back_to_overflow_only_at_extreme_widths() {
    let bar = local_bar();

    // Moderately narrow: root (0) + "…" + trailing segments.
    let mid = bar.layout_with(Rect::new(0.0, 0.0, 260.0, HEIGHT), approx_measure);
    assert!(mid.overflow_rect().is_some());
    assert!(!mid.hidden_segments().is_empty());
    assert!(mid.segment_rect(0).is_some(), "root stays visible");
    assert!(
        mid.segment_rect(4).is_some(),
        "current segment stays visible"
    );
    let vis_indices: Vec<usize> = mid.visible_segments().iter().map(|s| s.index).collect();
    assert!(!vis_indices.contains(&1) || !vis_indices.contains(&2));

    // Sweep every width from 320 down to 8 px (including below CHEVRON_W = 18.0):
    // never drops hidden ancestors without an overflow button, and never produces empty bar.
    for w in [
        320.0_f32, 240.0, 180.0, 140.0, 110.0, 90.0, 70.0, 50.0, 40.0, 30.0, 24.0, 18.0, 16.0,
        12.0, 8.0,
    ] {
        let l = bar.layout_with(Rect::new(0.0, 0.0, w, HEIGHT), approx_measure);
        let vis_count = l.visible_segments().len();
        let hid_count = l.hidden_segments().len();
        assert_eq!(
            vis_count + hid_count,
            bar.segments().len(),
            "width {w}: every segment must be either visible or in hidden_segments"
        );
        if hid_count > 0 {
            assert!(
                l.overflow_rect().is_some(),
                "width {w}: hidden segments {:#?} without overflow_rect",
                l.hidden_segments()
            );
        }
        assert!(
            vis_count > 0 || l.overflow_rect().is_some(),
            "width {w}: neither visible segment nor overflow button"
        );
    }

    // Below CHEVRON_W (18.0): multi-segment bar falls back to overflow-only listing 0..n.
    let tiny = bar.layout_with(Rect::new(0.0, 0.0, CHEVRON_W - 2.0, HEIGHT), approx_measure);
    assert!(tiny.visible_segments().is_empty());
    assert_eq!(tiny.hidden_segments(), 0..5);
    let ov = tiny.overflow_rect().expect("overflow-only fallback button");
    assert!(ov.w > 0.0 && ov.right() <= tiny.box_rect().right() + 0.5);
    assert_eq!(tiny.hit(ov.cx(), ov.cy()), Hit::Overflow);

    // Single-segment bar below CHEVRON_W: still shows elided segment 0 without chevron.
    let single: PathBar<String> =
        PathBar::new().with_segments([Segment::new("VeryLongRootName", "root".to_string())]);
    let single_tiny =
        single.layout_with(Rect::new(0.0, 0.0, CHEVRON_W - 2.0, HEIGHT), approx_measure);
    assert_eq!(single_tiny.visible_segments().len(), 1);
    assert!(single_tiny.visible_segments()[0].elided);
    assert!(single_tiny.chevron_rect(0).is_none());
    assert!(single_tiny.overflow_rect().is_none());
}

// M8: Scroll mode reserves explicit leading/trailing indicator slots and clips segments inside
// scroll_view_rect so neither indicator is ever overlapped.
#[test]
fn scroll_mode_reserves_leading_and_trailing_overflow_indicators_without_overlap() {
    let mut bar = remote_bar();
    let area = Rect::new(0.0, 0.0, 260.0, HEIGHT);

    // At initial end-aligned scroll: can_scroll_left() is true, can_scroll_right() is false.
    let end_l = bar.layout_with(area, approx_measure);
    assert!(end_l.max_scroll() > 0.0);
    assert!(end_l.can_scroll_left());
    assert!(!end_l.can_scroll_right());
    let sl = end_l
        .scroll_left_rect()
        .expect("leading scroll indicator when scrolled right");
    assert!((sl.w - SCROLL_BTN_W).abs() < 1.0);
    assert!(end_l.scroll_right_rect().is_none());
    assert_eq!(end_l.hit(sl.cx(), sl.cy()), Hit::ScrollLeft);

    // Every visible segment hit rect stays strictly inside scroll_view_rect and disjoint from sl.
    let view = end_l.scroll_view_rect();
    assert!(sl.right() <= view.x + 1e-3);
    for seg in end_l.visible_segments() {
        assert!(seg.rect.x >= view.x - 1e-3);
        assert!(seg.rect.right() <= view.right() + 1e-3);
        assert!(!rects_overlap(seg.rect, sl));
    }

    // Pan slightly left (middle scroll): BOTH leading and trailing indicators appear.
    let mid_outcome = bar.wheel(&end_l, view.cx(), view.cy(), 0.0, 48.0);
    assert!(mid_outcome.redraw());
    let mid_l = bar.layout_with(area, approx_measure);
    assert!(mid_l.can_scroll_left());
    assert!(mid_l.can_scroll_right());
    let sl2 = mid_l
        .scroll_left_rect()
        .expect("leading indicator in middle");
    let sr2 = mid_l
        .scroll_right_rect()
        .expect("trailing indicator in middle");
    let view2 = mid_l.scroll_view_rect();
    assert!(sl2.right() <= view2.x + 1e-3);
    assert!(view2.right() <= sr2.x + 1e-3);
    assert_eq!(mid_l.hit(sl2.cx(), sl2.cy()), Hit::ScrollLeft);
    assert_eq!(mid_l.hit(sr2.cx(), sr2.cy()), Hit::ScrollRight);
    for seg in mid_l.visible_segments() {
        assert!(!rects_overlap(seg.rect, sl2));
        assert!(!rects_overlap(seg.rect, sr2));
    }

    // Scroll all the way to the start: only trailing indicator appears.
    let start_o = bar.wheel(&mid_l, view2.cx(), view2.cy(), 0.0, 5000.0);
    assert!(start_o.redraw());
    let start_l = bar.layout_with(area, approx_measure);
    assert!(!start_l.can_scroll_left());
    assert!(start_l.can_scroll_right());
    assert!(start_l.scroll_left_rect().is_none());
    assert!(start_l.scroll_right_rect().is_some());
}

// L2: PathBar::sizes controls measurement, field_area text size, and layout width uniformly.
#[test]
fn sizes_drives_text_size_field_area_and_painter_layout_uniformly() {
    use crate::gfx::{Gfx, Painter};
    use mdshared_text::Bitmap;

    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(600, 40);
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let area = Rect::new(0.0, 0.0, 600.0, HEIGHT);

    let default_bar = local_bar();
    let scaled_sizes = Sizes::DEFAULT.scaled(1.5);
    let large_bar = local_bar().with_sizes(scaled_sizes);

    assert_eq!(default_bar.text_size(), Sizes::DEFAULT.text);
    assert!((large_bar.text_size() - scaled_sizes.text).abs() < 1e-3);

    let w_default = default_bar.preferred_width(&mut p);
    let w_large = large_bar.preferred_width(&mut p);
    assert!(
        w_large > w_default + 20.0,
        "larger Sizes::text must increase measured layout width ({w_large} vs {w_default})"
    );

    let l_large = large_bar.layout(&mut p, area);
    let fa = large_bar.field_area(&l_large, 1.0);
    assert!((fa.text().size - large_bar.text_size()).abs() < 1e-3);

    // Non-finite / out-of-range Sizes::text falls back safely to default TEXT.
    let bad = local_bar().with_sizes(Sizes {
        text: f32::NAN,
        ..Sizes::DEFAULT
    });
    assert_eq!(bad.text_size(), super::TEXT);
}

// M5: Scroll mode at very narrow widths (including 32 px with trailing chevron) never leaves
// an empty viewport.
#[test]
fn narrow_scroll_mode_never_produces_empty_viewport_even_at_width_32_with_trailing_chevron() {
    let bar = PathBar::<String>::new()
        .with_segments([
            Segment::new("sftp://prod", "a".into()),
            Segment::new("releases", "b".into()),
            Segment::new("2026-04", "c".into()),
        ])
        .with_separator(Separator::Chevron)
        .with_trailing_chevron(true)
        .with_overflow(Overflow::Scroll);

    for w in [64.0_f32, 48.0, 36.0, 32.0, 24.0, 16.0, 8.0] {
        let l = bar.layout_with(Rect::new(0.0, 0.0, w, HEIGHT), approx_measure);
        assert!(
            !l.visible_segments().is_empty() || l.overflow_rect().is_some(),
            "width {w}: scroll mode must never leave an empty viewport"
        );
        if l.overflow_rect().is_some() {
            assert_eq!(l.hidden_segments(), 0..3);
        }
    }

    // Single-segment bar in Scroll mode at width 32 still shows elided segment 0.
    let single = PathBar::<String>::new()
        .with_segments([Segment::new("VeryLongRemoteShareName", "a".into())])
        .with_separator(Separator::Chevron)
        .with_trailing_chevron(true)
        .with_overflow(Overflow::Scroll);
    let sl = single.layout_with(Rect::new(0.0, 0.0, 32.0, HEIGHT), approx_measure);
    assert_eq!(sl.visible_segments().len(), 1);
    assert!(sl.visible_segments()[0].elided);
}

// Round 3 H1: Panning step by step through an oversized last segment in BOTH directions keeps
// one consistent geometry (no invisible gap, never flips to overflow-only, scroll controls stay valid).
#[test]
fn panning_through_oversized_last_segment_keeps_visible_targets_and_scroll_controls_in_both_directions()
 {
    // Exact repro from round-3 H1: Scroll mode, slash separators, no buttons, width 108,
    // segments of natural width 40 and 300.
    let mut bar = PathBar::<String>::new()
        .with_segments([
            Segment::new("root", "r".into()),
            Segment::new("oversized", "o".into()),
        ])
        .with_separator(Separator::Slash)
        .with_overflow(Overflow::Scroll);

    let measure = |i: usize, _label: &str, _is_last: bool| -> f32 {
        // seg_natural_width adds 2 * SEGMENT_PAD (16.0), so label widths 24 and 284 give 40 and 300.
        if i == 0 { 24.0 } else { 284.0 }
    };
    let area = Rect::new(0.0, 0.0, 108.0, HEIGHT);

    // Resting end starts at segment 1's boundary (scroll = 54) with both indicators active.
    let l0 = bar.layout_with(area, measure);
    assert!(l0.overflow_rect().is_none(), "must stay in scroll mode");
    assert!(l0.scroll_left_rect().is_some());
    assert!(l0.scroll_right_rect().is_some());
    assert!(l0.segment_rect(1).is_some());

    // Pan right step by step to max_scroll.
    let mut cur = l0;
    for step in 0..10 {
        let view = cur.scroll_view_rect();
        let o = bar.wheel(&cur, view.cx(), view.cy(), 0.0, -48.0);
        let next = bar.layout_with(area, measure);
        assert!(
            next.overflow_rect().is_none(),
            "right step {step}: must never flip to overflow-only"
        );
        assert!(
            !next.visible_segments().is_empty(),
            "right step {step}: visible segments must never vanish"
        );
        assert!(
            next.segment_rect(1).is_some(),
            "right step {step}: oversized segment 1 must stay visible"
        );
        assert!(next.scroll_left_rect().is_some());
        cur = next;
        if !o.redraw() {
            break;
        }
    }
    assert!(!cur.can_scroll_right(), "should reach the right end");
    assert!(cur.scroll_right_rect().is_none());

    // Pan left step by step all the way back to scroll = 0.
    for step in 0..12 {
        let view = cur.scroll_view_rect();
        let o = bar.wheel(&cur, view.cx(), view.cy(), 0.0, 48.0);
        let next = bar.layout_with(area, measure);
        assert!(
            next.overflow_rect().is_none(),
            "left step {step}: must never flip to overflow-only"
        );
        assert!(
            !next.visible_segments().is_empty(),
            "left step {step}: visible segments must never vanish"
        );
        assert!(next.scroll_right_rect().is_some());
        cur = next;
        if !o.redraw() {
            break;
        }
    }
    assert!(!cur.can_scroll_left(), "should reach the left end");
    assert!(cur.segment_rect(0).is_some(), "segment 0 visible at start");
}

// L2: Resting scroll aligns to a whole-segment boundary (no sliced prefix).
#[test]
fn scroll_resting_end_aligns_to_whole_segment_boundary() {
    let bar = remote_bar();
    let area = Rect::new(0.0, 0.0, 320.0, HEIGHT);
    let l = bar.layout_with(area, approx_measure);
    assert!(l.can_scroll_left());
    assert!(!l.can_scroll_right());
    let first = l.visible_segments().first().expect("at least one visible");
    assert!(
        (first.rect.x - first.draw_rect.x).abs() < 0.5,
        "resting scroll should align on a whole segment boundary (rect {:?} vs draw {:?})",
        first.rect,
        first.draw_rect
    );
}

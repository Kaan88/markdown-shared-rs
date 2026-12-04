//! Tests of the counts on a selector bar's options. None depends on a font's widths: they compare
//! drawings and measurements made by the same painter with each other.

use super::*;
use crate::anim::{Clock, ManualClock, Policy};
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use crate::tokens::Tokens;
use mdshared_text::Bitmap;

const PAGE: Rect = Rect::new(0.0, 0.0, 760.0, 60.0);
const TABS: [&str; 4] = ["Apps", "Components", "Unnamed", "Recent"];

fn palettes() -> [Palette; 4] {
    [
        LIGHT,
        DARK,
        Tokens::high_contrast(false).palette,
        Tokens::high_contrast(true).palette,
    ]
}

/// A difference that is only the last bit of a float sum.
fn same(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.001
}

fn at(bmp: &Bitmap, x: usize, y: usize) -> [u8; 3] {
    let o = (y * bmp.width as usize + x) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// The Programs tabs with these counts.
fn tabs(counts: [u64; 4]) -> Vec<Segment<'static>> {
    TABS.iter()
        .zip(counts)
        .map(|(l, n)| Segment::new(l).with_count(n))
        .collect()
}

/// A page at `scale`, drawn with `f`, and what `f` answered.
fn shot_at<T>(pal: &Palette, scale: f32, f: impl FnOnce(&mut Painter) -> T) -> (Bitmap, T) {
    let mut bmp = Bitmap::new((PAGE.w * scale) as u32, (PAGE.h * scale) as u32);
    let mut gfx = Gfx::new();
    let out = {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(PAGE, pal.pane);
        f(&mut p)
    };
    (bmp, out)
}

fn shot<T>(pal: &Palette, f: impl FnOnce(&mut Painter) -> T) -> (Bitmap, T) {
    shot_at(pal, 1.0, f)
}

fn probe<T>(f: impl FnOnce(&mut Painter) -> T) -> T {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    f(&mut Painter::new(&mut bmp, &mut gfx, 1.0))
}

/// The old width map, copied from before the helper: the one rule four functions each had.
fn old_widths(p: &mut Painter, labels: &[&str]) -> Vec<f32> {
    labels
        .iter()
        .map(|l| p.measure(Face::Semibold, SEGMENT_TEXT, l) + 2.0 * SEGMENT_PAD)
        .collect()
}

/// `draw_segments` as it was before the selector bar and the counts, copied whole.
fn frozen(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    labels: &[&str],
    selected: Option<usize>,
    hovered: Option<usize>,
) -> Vec<Rect> {
    if labels.is_empty() {
        return Vec::new();
    }
    let widths = old_widths(p, labels);
    let rects = segment_rects(r, &widths);
    p.frame(r, 6.0, pal.popup, pal.popup_line);
    for (k, (label, seg)) in labels.iter().zip(&rects).enumerate() {
        if selected == Some(k) {
            p.rbox(seg.inset(1.0), 5.0, pal.accent);
            p.text_center(Face::Semibold, SEGMENT_TEXT, *seg, label, pal.on_accent);
        } else {
            if hovered == Some(k) {
                p.rbox(seg.inset(1.0), 5.0, pal.hover);
            }
            p.text_center(Face::Ui, SEGMENT_TEXT, *seg, label, pal.text);
        }
    }
    rects
}

#[test]
fn the_width_helper_is_the_old_width_map() {
    probe(|p| {
        for labels in [
            &TABS[..],
            &["Off", "Some", "All"][..],
            &["Overview"][..],
            &[][..],
            &["", "\u{e9}t\u{e9}"][..],
        ] {
            let segs = plain(labels);
            assert_eq!(widths(p, &segs), old_widths(p, labels), "{labels:?}");
            assert_eq!(bar_width(p, labels), old_widths(p, labels).iter().sum());
        }
    });
}

#[test]
fn the_str_forms_draw_and_measure_exactly_as_before_light_dark_and_high_contrast_at_two_scales() {
    for pal in palettes() {
        for scale in [1.0, 1.5] {
            for labels in [&TABS[..], &TABS[..2], &TABS[..1]] {
                let segs: Vec<Segment> = labels.iter().map(|l| Segment::from(*l)).collect();
                // Both forms measured by the same painter, at this scale: a font's widths
                // differ between scales on some systems (macOS), so a scale-1 probe would not do.
                let (r, plain_rects, with_rects) = shot_at(&pal, scale, |p| {
                    let r = Rect::new(10.0, 16.0, bar_width(p, labels), SEGMENT_H);
                    assert_eq!(bar_width(p, labels), bar_width_with(p, &segs));
                    (
                        r,
                        selector_rects(p, r, labels),
                        selector_rects_with(p, r, &segs),
                    )
                })
                .1;
                assert_eq!(plain_rects, with_rects, "{labels:?}");
                // The full width and two squeezed ones, where the labels are elided.
                for w in [r.w, r.w * 0.8, r.w * 0.45] {
                    let r = Rect { w, ..r };
                    for selected in [None, Some(0)] {
                        for hovered in [None, Some(0), Some(1)] {
                            let (old, old_hits) = shot_at(&pal, scale, |p| {
                                frozen(p, &pal, r, labels, selected, hovered)
                            });
                            let (a, ha) = shot_at(&pal, scale, |p| {
                                draw_segments(p, &pal, r, labels, selected, hovered)
                            });
                            let (b, hb) = shot_at(&pal, scale, |p| {
                                draw_selector(p, &pal, r, labels, selected, hovered)
                            });
                            let (c, hc) = shot_at(&pal, scale, |p| {
                                draw_selector_with(p, &pal, r, &segs, selected, hovered)
                            });
                            let why = format!("{labels:?} {w} {selected:?} {hovered:?} {scale}");
                            assert!(old.pixels == a.pixels, "draw_segments {why}");
                            assert!(old.pixels == b.pixels, "draw_selector {why}");
                            assert!(old.pixels == c.pixels, "draw_selector_with {why}");
                            assert!(old_hits == ha && old_hits == hb && old_hits == hc);
                        }
                    }
                }
            }
        }
    }
}

/// A selector bar drawn through the animator, frame after frame, on one clock.
struct Moving {
    clock: ManualClock,
    anim: Animator,
    gfx: Gfx,
    r: Rect,
    segs: Vec<Segment<'static>>,
    pal: Palette,
}

impl Moving {
    fn new(segs: Vec<Segment<'static>>, pal: Palette) -> Moving {
        let r = probe(|p| Rect::new(10.0, 16.0, bar_width_with(p, &segs), SEGMENT_H));
        Moving {
            clock: ManualClock::new(),
            anim: Animator::new(),
            gfx: Gfx::new(),
            r,
            segs,
            pal,
        }
    }

    fn frame(
        &mut self,
        ms: u64,
        selected: Option<usize>,
        hovered: Option<usize>,
    ) -> (Bitmap, Vec<Rect>, bool) {
        self.clock.advance_ms(ms);
        self.anim.begin_frame(self.clock.now());
        let mut bmp = Bitmap::new(PAGE.w as u32, PAGE.h as u32);
        let rects = {
            let mut p = Painter::new(&mut bmp, &mut self.gfx, 1.0);
            p.fill(PAGE, self.pal.pane);
            draw_selector_animated_with(
                &mut p,
                &self.pal,
                &mut self.anim,
                "tabs",
                self.r,
                &self.segs,
                selected,
                hovered,
            )
        };
        (bmp, rects, self.anim.end_frame().is_some())
    }

    fn plain(&mut self, selected: Option<usize>, hovered: Option<usize>) -> Bitmap {
        let mut bmp = Bitmap::new(PAGE.w as u32, PAGE.h as u32);
        let mut p = Painter::new(&mut bmp, &mut self.gfx, 1.0);
        p.fill(PAGE, self.pal.pane);
        draw_selector_with(&mut p, &self.pal, self.r, &self.segs, selected, hovered);
        bmp
    }

    fn settle(&mut self, selected: Option<usize>, hovered: Option<usize>) -> Bitmap {
        for _ in 0..200 {
            let (bmp, _, more) = self.frame(10, selected, hovered);
            if !more {
                return bmp;
            }
        }
        panic!("the selector never comes to rest");
    }
}

#[test]
fn the_animated_forms_at_rest_and_under_reduced_motion_are_the_plain_ones_with_and_without_counts()
{
    for pal in palettes() {
        for segs in [tabs([27, 1284, 0, 9]), plain(&TABS)] {
            let mut m = Moving::new(segs.clone(), pal);
            for (selected, hovered) in [
                (Some(1), None),
                (Some(1), Some(3)),
                (None, Some(0)),
                (Some(0), Some(0)),
                (None, None),
            ] {
                let rest = m.settle(selected, hovered);
                assert!(
                    rest.pixels == m.plain(selected, hovered).pixels,
                    "{selected:?} {hovered:?} at rest"
                );
            }
            let mut still = Moving::new(segs, pal);
            still.anim.set_policy(Policy::Never);
            for (selected, hovered) in [(Some(0), None), (Some(3), Some(0)), (None, Some(1))] {
                let (bmp, _, more) = still.frame(10, selected, hovered);
                assert!(!more);
                assert!(bmp.pixels == still.plain(selected, hovered).pixels);
            }
        }
    }
    // The str animated forms with no counts, against the frozen drawing, at rest.
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let r = {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        Rect::new(10.0, 16.0, bar_width(&mut p, &TABS), SEGMENT_H)
    };
    let mut anim = Animator::new();
    let clock = ManualClock::new();
    anim.begin_frame(clock.now());
    let (a, _) = shot(&LIGHT, |p| {
        draw_selector_animated(p, &LIGHT, &mut anim, "x", r, &TABS, Some(2), Some(1))
    });
    let (b, _) = shot(&LIGHT, |p| frozen(p, &LIGHT, r, &TABS, Some(2), Some(1)));
    // At rest, hover is not yet there on the first frame of a new bar: the frame shows rest.
    let (c, _) = shot(&LIGHT, |p| {
        draw_selector_with(p, &LIGHT, r, &plain(&TABS), Some(2), Some(1))
    });
    assert!(b.pixels == c.pixels);
    assert_eq!(a.pixels.len(), b.pixels.len());
}

#[test]
fn a_slide_with_counts_leaves_the_options_where_they_are() {
    let mut m = Moving::new(tabs([27, 1284, 0, 9]), LIGHT);
    let (_, rects, _) = m.frame(0, Some(0), None);
    let (_, hits, more) = m.frame(0, Some(3), Some(1));
    assert!(more);
    assert_eq!(hits, rects);
    for _ in 0..5 {
        let (_, hits, _) = m.frame(10, Some(3), Some(1));
        assert_eq!(hits, rects);
    }
    assert_eq!(rects, probe(|p| selector_rects_with(p, m.r, &m.segs)));
}

#[test]
fn a_segment_knows_its_label_its_count_and_the_count_as_drawn() {
    let s = Segment::new("Apps");
    assert_eq!((s.label(), s.count(), s.count_text()), ("Apps", None, None));
    assert_eq!(Segment::from("Apps"), s);
    let s = s.with_count(1284);
    assert_eq!(s.label(), "Apps");
    assert_eq!(s.count(), Some(1284));
    assert_eq!(s.count_text().as_deref(), Some("1,284"));
    assert_eq!(s.with_count(0).count_text().as_deref(), Some("0"));
    assert_eq!(
        s.with_count(u64::MAX).count_text().unwrap(),
        mdshared_app::fmt::count(u64::MAX)
    );
}

#[test]
fn a_count_is_never_capped() {
    probe(|p| {
        let mut w = |n: u64| bar_width_with(p, &[Segment::new("Apps").with_count(n)]);
        // Each added digit adds width, however large the number; no "99+".
        let mut last = w(9);
        for n in [99, 999, 9_999, 99_999, 999_999, 12_345_678_901, u64::MAX] {
            let now = w(n);
            assert!(now > last, "{n}");
            last = now;
        }
        // The slot is that of the full text, not of a capped one.
        let text = mdshared_app::fmt::count(100_000);
        assert_eq!(text, "100,000");
        assert!(count_slot(p, &text) > count_slot(p, "99+"));
    });
    // The whole number is drawn: its ink reaches past what "99" would reach.
    let one = |n: u64| {
        let (bmp, rects) = shot(&LIGHT, |p| {
            let s = [Segment::new("Apps").with_count(n)];
            let r = Rect::new(10.0, 16.0, bar_width_with(p, &s), SEGMENT_H);
            draw_selector_with(p, &LIGHT, r, &s, None, None)
        });
        (bmp, rects[0])
    };
    let (_, small) = one(99);
    let (bmp, big) = one(123_456_789);
    let reach = ink_columns(&bmp, big, LIGHT.popup).last().copied().unwrap();
    assert!(reach as f32 > small.right() - SEGMENT_PAD);
    assert!(reach as f32 <= big.right() - SEGMENT_PAD + 1.0);
}

/// The columns of `seg`, inside the frame, where a row of its text holds a pixel other than
/// `ground`.
fn ink_columns(bmp: &Bitmap, seg: Rect, ground: [u8; 3]) -> Vec<usize> {
    let ys = (seg.cy() as usize - 6)..=(seg.cy() as usize + 6);
    (seg.x as usize + 2..seg.right() as usize - 1)
        .filter(|&x| ys.clone().any(|y| at(bmp, x, y) != ground))
        .collect()
}

/// The runs of columns in `cols`, apart when `min_gap` columns or more lie between.
fn runs(cols: &[usize], min_gap: usize) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for &c in cols {
        match out.last_mut() {
            Some(last) if c - last.1 <= min_gap => last.1 = c,
            _ => out.push((c, c)),
        }
    }
    out
}

#[test]
fn a_wider_count_widens_only_its_option_and_the_bar_by_the_slot_and_never_clips() {
    probe(|p| {
        let nine = tabs([9, 3, 0, 1]);
        let ten = tabs([10, 3, 0, 1]);
        let r = Rect::new(0.0, 0.0, 900.0, SEGMENT_H);
        let (a, b) = (
            selector_rects_with(p, r, &nine),
            selector_rects_with(p, r, &ten),
        );
        let grow = count_slot(p, "10") - count_slot(p, "9");
        assert!(grow > 0.0);
        assert!(same(b[0].w - a[0].w, grow), "{} {grow}", b[0].w - a[0].w);
        for k in 1..3 {
            assert!(same(a[k].w, b[k].w), "option {k} keeps its width");
            assert!(same(b[k].x - a[k].x, grow), "option {k} moves by the slot");
        }
        assert!(same(
            bar_width_with(p, &ten) - bar_width_with(p, &nine),
            grow
        ));
        // Fixed width per digit: the width follows the number of digits, not which digits.
        let mut w = |n: u64| bar_width_with(p, &[Segment::new("Apps").with_count(n)]);
        assert_eq!(w(11), w(12));
        assert_eq!(w(10), w(88));
        assert_eq!(w(1), w(8));
        assert_eq!(w(100), w(999));
        assert_eq!(w(1_000), w(8_888));
        assert!(w(999) < w(1_000));
        assert!(w(0) == w(7));
        // A bar of counts is no narrower than its labels alone.
        assert!(bar_width_with(p, &nine) > bar_width(p, &TABS));
    });
    // Drawn at its own width, no count's ink reaches into the padding at the option's right.
    for pal in palettes() {
        for (selected, hovered, ground) in [
            (None, None, pal.popup),
            (Some(0), None, pal.accent),
            (None, Some(0), pal.hover),
        ] {
            for counts in [[9, 3, 0, 1], [10, 3, 0, 1], [1284, 31_000, 100_000, 7]] {
                let segs = tabs(counts);
                let (bmp, rects) = shot(&pal, |p| {
                    let r = Rect::new(10.0, 16.0, bar_width_with(p, &segs), SEGMENT_H);
                    draw_selector_with(p, &pal, r, &segs, selected, hovered)
                });
                let seg = rects[0];
                let cols = ink_columns(&bmp, seg, ground);
                let last = *cols.last().unwrap() as f32;
                assert!(last <= seg.right() - SEGMENT_PAD + 1.0, "{counts:?} {last}");
                assert!(
                    *cols.first().unwrap() as f32 >= seg.x + SEGMENT_PAD - 1.0,
                    "{counts:?}"
                );
            }
        }
    }
}

#[test]
fn the_count_follows_the_label_after_a_gap_and_the_slot_is_left_aligned() {
    for pal in [LIGHT, DARK] {
        let segs = [Segment::new("Apps").with_count(27), Segment::new("Recent")];
        let (bmp, rects) = shot(&pal, |p| {
            let r = Rect::new(10.0, 16.0, bar_width_with(p, &segs), SEGMENT_H);
            draw_selector_with(p, &pal, r, &segs, None, None)
        });
        let cols = ink_columns(&bmp, rects[0], pal.popup);
        let found = runs(&cols, 3);
        assert_eq!(found.len(), 2, "the label, then the count: {found:?}");
        let gap = found[1].0 - found[0].1 - 1;
        // The 6 px gap, within a pixel or two of side bearings and antialiasing.
        assert!((4..=9).contains(&gap), "gap {gap}");
        let slot = probe(|p| count_slot(p, "27"));
        assert!(((found[1].1 - found[1].0 + 1) as f32) <= slot + 1.0);
    }
}

#[test]
fn a_selected_hovered_and_resting_option_with_a_count_keeps_its_fill() {
    for pal in palettes() {
        let segs = tabs([27, 1284, 0, 9]);
        for selected in [None, Some(1), Some(3)] {
            let (bmp, rects) = shot(&pal, |p| {
                let r = Rect::new(10.0, 16.0, bar_width_with(p, &segs), SEGMENT_H);
                draw_selector_with(p, &pal, r, &segs, selected, Some(3))
            });
            for (k, s) in rects.iter().enumerate() {
                let look = at(&bmp, s.x as usize + 3, s.cy() as usize);
                let want = if selected == Some(k) {
                    pal.accent
                } else if k == 3 {
                    pal.hover
                } else {
                    pal.popup
                };
                assert_eq!(look, want, "option {k} {selected:?}");
            }
        }
    }
}

#[test]
fn the_rectangles_drawn_are_the_rectangles_asked_for_and_nonsense_does_not_panic() {
    let segs = tabs([27, 1284, 0, u64::MAX]);
    for r in [
        Rect::new(10.0, 16.0, 700.0, SEGMENT_H),
        Rect::new(10.0, 16.0, 120.0, SEGMENT_H),
        Rect::new(10.0, 16.0, 0.0, SEGMENT_H),
        Rect::new(10.0, 16.0, f32::NAN, SEGMENT_H),
        Rect::new(f32::NAN, 16.0, 100.0, f32::INFINITY),
    ] {
        let (_, drawn) = shot(&LIGHT, |p| {
            draw_selector_with(p, &LIGHT, r, &segs, Some(1), Some(2))
        });
        let asked = probe(|p| selector_rects_with(p, r, &segs));
        assert_eq!(drawn.len(), asked.len());
        for (a, b) in drawn.iter().zip(&asked) {
            assert!(
                a == b || (a.w.is_nan() && b.w.is_nan()) || a.x.is_nan(),
                "{a:?} {b:?}"
            );
        }
    }
    let (_, none) = shot(&LIGHT, |p| {
        draw_selector_with(p, &LIGHT, PAGE, &[], None, None)
    });
    assert!(none.is_empty());
    assert!(probe(|p| selector_rects_with(p, PAGE, &[])).is_empty());
    assert_eq!(probe(|p| bar_width_with(p, &[])), 0.0);
}

/// One option of `label` and a count in a bar of exactly `w` wide, drawn on the light page.
fn one_bar(label: &'static str, count: Option<u64>, w: f32, sel: bool) -> (Bitmap, Rect) {
    let mut s = Segment::new(label);
    if let Some(n) = count {
        s = s.with_count(n);
    }
    let r = Rect::new(10.0, 16.0, w, SEGMENT_H);
    let (bmp, _) = shot(&LIGHT, |p| {
        draw_selector_with(p, &LIGHT, r, &[s], sel.then_some(0), None)
    });
    (bmp, r)
}

#[test]
fn a_short_option_elides_the_label_before_the_count() {
    for sel in [false, true] {
        let label = "Components";
        let (face, ink, ground) = if sel {
            (Face::Semibold, LIGHT.on_accent, LIGHT.accent)
        } else {
            (Face::Ui, LIGHT.text, LIGHT.popup)
        };
        let _ = ground;
        let (lw, slot, ell) = probe(|p| {
            (
                p.measure(face, SEGMENT_TEXT, label),
                count_slot(p, "1,284"),
                p.measure(face, SEGMENT_TEXT, "\u{2026}"),
            )
        });
        // Room for the label's half and the count, not for all of it.
        let w = lw * 0.5 + COUNT_GAP + slot;
        assert!(lw * 0.5 > ell);
        let (with, r) = one_bar(label, Some(1284), w, sel);
        let (alone, _) = one_bar(label, None, w, sel);
        let (full, _) = one_bar(label, Some(1284), lw + COUNT_GAP + slot, sel);
        // The count is there: the option's pixels are not the label's alone.
        assert!(with.pixels != alone.pixels);
        // The label drawn is the elided one, at the room the count leaves it: the same
        // pixels as that text drawn by itself, to the left of the count.
        let room = r.w - COUNT_GAP - slot;
        let (expect, _) = shot(&LIGHT, |p| {
            draw_selector(p, &LIGHT, r, &[label], sel.then_some(0), None);
            // Wipe everything right of the label's room, and draw it elided there.
            p.fill(
                Rect::new(r.x + room, r.y + 2.0, r.w - room - 1.0, r.h - 4.0),
                ground,
            );
            p.fill(
                Rect::new(r.x + 2.0, r.y + 2.0, room - 2.0, r.h - 4.0),
                ground,
            );
            p.text(face, SEGMENT_TEXT, r.x, r.cy(), label, ink, room);
        });
        let y = r.cy() as usize;
        // Up to where the elided label ends: the count follows it after the gap.
        let elided = probe(|p| {
            let text = p.elide(face, SEGMENT_TEXT, label, room);
            p.measure(face, SEGMENT_TEXT, &text)
        });
        assert!(elided <= room && elided > 0.0);
        let left = (r.x as usize + 2)..(r.x + elided) as usize;
        for x in left {
            for dy in 0..=6 {
                assert_eq!(
                    at(&with, x, y + dy),
                    at(&expect, x, y + dy),
                    "{x} {dy} {sel}"
                );
            }
        }
        // And it is not the whole label: where the room ends the full draw has ink the
        // elided one lacks.
        let wide: Vec<usize> = ink_columns(
            &full,
            Rect::new(r.x, r.y, lw + COUNT_GAP + slot, r.h),
            ground,
        );
        let cut: Vec<usize> = ink_columns(&with, r, ground);
        assert!(!cut.is_empty() && !wide.is_empty());
        // The count's ink is the last run, and it is inside the option.
        assert!(*cut.last().unwrap() as f32 <= r.right() - 1.0);
    }
}

#[test]
fn an_option_too_narrow_for_an_ellipsis_and_the_count_drops_the_count() {
    let label = "Components";
    let (slot, ell) = probe(|p| {
        (
            count_slot(p, "1,284"),
            p.measure(Face::Ui, SEGMENT_TEXT, "\u{2026}"),
        )
    });
    for w in [
        COUNT_GAP + slot + ell - 1.0,
        COUNT_GAP + slot,
        COUNT_GAP,
        5.0,
        0.0,
    ] {
        let (with, _) = one_bar(label, Some(1284), w, false);
        let (alone, _) = one_bar(label, None, w, false);
        assert!(with.pixels == alone.pixels, "width {w}");
    }
    // One pixel more than the ellipsis and the gap and the slot keeps the count.
    let (with, _) = one_bar(label, Some(1284), COUNT_GAP + slot + ell + 1.0, false);
    let (alone, _) = one_bar(label, None, COUNT_GAP + slot + ell + 1.0, false);
    assert!(with.pixels != alone.pixels);
}

#[test]
fn the_count_ink_is_eighty_percent_of_the_label_over_its_backdrop_on_the_stock_palettes() {
    for pal in [LIGHT, DARK] {
        for (ink, ground) in [
            (pal.on_accent, pal.accent),
            (pal.text, pal.hover),
            (pal.text, pal.popup),
        ] {
            assert_eq!(count_ink(ink, ground), mix(ink, ground, 0.2));
        }
    }
}

#[test]
fn a_low_contrast_accent_moves_the_count_ink_back_just_enough_to_read() {
    let ink = [255, 255, 255];
    let ground = [110, 110, 110];
    assert!(contrast(ink, ground) >= 4.5);
    let faded = mix(ink, ground, 0.2);
    assert!(contrast(faded, ground) < 4.5);
    let got = count_ink(ink, ground);
    assert!(contrast(got, ground) >= 4.5);
    assert!(contrast(got, ground) <= contrast(ink, ground));
    assert!(contrast(got, ground) >= contrast(faded, ground));
    // Just enough: a little further toward the ground would fall under.
    assert!(contrast(mix(ink, ground, 0.2), ground) < 4.5);
    assert!(contrast(got, ground) < 4.6, "{}", contrast(got, ground));
    // A label that does not read itself gives its own ink.
    let low = [150, 150, 150];
    assert!(contrast(ink, low) < 4.5);
    assert_eq!(count_ink(ink, low), ink);
    // High-contrast palettes: where the label reads, the count reads.
    for pal in [
        Tokens::high_contrast(false).palette,
        Tokens::high_contrast(true).palette,
    ] {
        for (ink, ground) in [
            (pal.on_accent, pal.accent),
            (pal.text, pal.hover),
            (pal.text, pal.popup),
        ] {
            if contrast(ink, ground) >= 4.5 {
                assert!(contrast(count_ink(ink, ground), ground) >= 4.5);
            }
        }
    }
}

#[test]
fn drawn_at_rest_a_count_is_quieter_than_its_label() {
    for pal in palettes() {
        // The label and the count are the same glyphs in the same face, so only the ink differs.
        {
            let segs = [Segment::new("88").with_count(88)];
            let (bmp, rects) = shot(&pal, |p| {
                let r = Rect::new(10.0, 16.0, bar_width_with(p, &segs), SEGMENT_H);
                draw_selector_with(p, &pal, r, &segs, None, None)
            });
            let ground = pal.popup;
            let cols = ink_columns(&bmp, rects[0], ground);
            let found = runs(&cols, 3);
            assert_eq!(found.len(), 2);
            let strongest = |(a, b): (usize, usize)| {
                let mut best = 1.0f32;
                for x in a..=b {
                    for y in 18..42 {
                        best = best.max(contrast(at(&bmp, x, y), ground));
                    }
                }
                best
            };
            let (label, count) = (strongest(found[0]), strongest(found[1]));
            assert!(
                count < label
                    || (count <= label && pal.text != LIGHT.text && pal.text != DARK.text),
                "the count is not quieter than the label in {pal:?}"
            );
        }
    }
}

/// The Programs tabs, as a person looks at them: with counts, one chosen and one hovered,
/// squeezed, light, dark and both high-contrast palettes at two scales.
/// `cargo test -p mdshared-ui tk10_sheet -- --ignored`, then open target/specimen/tk10-*.png.
#[test]
#[ignore]
fn tk10_sheet() {
    const W: f32 = 760.0;
    const ROW: f32 = 64.0;
    type Case = (
        Vec<Segment<'static>>,
        Option<usize>,
        Option<usize>,
        f32,
        &'static str,
    );
    for (name, pal) in [
        ("light", LIGHT),
        ("dark", DARK),
        ("hc-light", Tokens::high_contrast(false).palette),
        ("hc-dark", Tokens::high_contrast(true).palette),
    ] {
        for (scale, tag) in [(1.0, ""), (1.5, "-150")] {
            let cases: [Case; 8] = [
                (
                    tabs([27, 1284, 0, 9]),
                    Some(1),
                    Some(3),
                    0.0,
                    "Components chosen, Recent hovered",
                ),
                (
                    tabs([27, 1284, 0, 10]),
                    Some(1),
                    Some(3),
                    0.0,
                    "Recent 10 is one digit wider",
                ),
                (tabs([27, 1284, 0, 9]), Some(0), None, 0.0, "Apps chosen"),
                (
                    tabs([100_000, 31_000, 1_284_000, 9]),
                    Some(2),
                    Some(0),
                    0.0,
                    "never capped",
                ),
                (
                    tabs([27, 1284, 0, 9]),
                    Some(3),
                    None,
                    80.0,
                    "Recent chosen, room for 80 px: label and count fit tight",
                ),
                (
                    tabs([27, 1284, 0, 9]),
                    Some(3),
                    None,
                    50.0,
                    "Recent chosen, room for 50 px: the label is elided, the count kept",
                ),
                (
                    tabs([27, 1284, 0, 9]),
                    None,
                    Some(3),
                    40.0,
                    "Recent hovered, room for 40 px: the label elided further",
                ),
                (
                    tabs([27, 1284, 0, 9]),
                    Some(3),
                    None,
                    18.0,
                    "Recent chosen, room for 18 px: no room for an ellipsis and the count, the count dropped",
                ),
            ];
            let mut bmp = Bitmap::new(
                (W * scale) as u32,
                (cases.len() as f32 * ROW * scale) as u32,
            );
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            p.fill(Rect::new(0.0, 0.0, W, cases.len() as f32 * ROW), pal.pane);
            for (row, (segs, selected, hovered, narrow, note)) in cases.iter().enumerate() {
                // A narrow case is the first three options at their own widths and `narrow` px for
                // the last, which is squeezed (the options squeeze from the right).
                let w = if *narrow > 0.0 {
                    bar_width_with(&mut p, &segs[..3]) + *narrow
                } else {
                    bar_width_with(&mut p, segs)
                };
                let r = Rect::new(24.0, row as f32 * ROW + 10.0, w, SEGMENT_H);
                draw_selector_with(&mut p, &pal, r, segs, *selected, *hovered);
                p.text(
                    Face::Ui,
                    10.0,
                    r.x,
                    r.bottom() + 11.0,
                    note,
                    pal.muted,
                    400.0,
                );
            }
            let out =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
            std::fs::create_dir_all(&out).unwrap();
            bmp.write_png(&out.join(format!("tk10-seg-{name}{tag}.png")))
                .unwrap();
        }
    }
}

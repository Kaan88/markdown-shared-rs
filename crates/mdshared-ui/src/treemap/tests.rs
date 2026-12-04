//! Tests of the treemap model: `cargo test -p mdshared-ui treemap`. None of them depends on the
//! width of a font.

use super::*;
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};

const AREA: Rect = Rect::new(10.0, 20.0, 400.0, 300.0);

fn lcg(seed: u64) -> impl FnMut() -> u64 {
    let mut s = seed;
    move || {
        s = s
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        s >> 33
    }
}

/// `n` random weights, skewed so that a few are big, keyed 0..n.
fn random_items(seed: u64, n: usize) -> Vec<(usize, f64)> {
    let mut next = lcg(seed);
    (0..n)
        .map(|k| {
            let a = (next() % 1000) as f64 + 1.0;
            let b = (next() % 1000) as f64 + 1.0;
            (k, a * b / 1000.0 + 0.001)
        })
        .collect()
}

fn items(w: &[f64]) -> Vec<(usize, f64)> {
    w.iter().copied().enumerate().collect()
}

fn exact() -> Options {
    Options::new().snap(0.0)
}

fn balanced() -> Options {
    exact().layout(Layout::Balanced { flip: 1.7 })
}

fn both(base: Options) -> [Options; 2] {
    [
        base.layout(Layout::Squarified),
        base.layout(Layout::Balanced { flip: 1.7 }),
    ]
}

fn area_of(r: Rect) -> f64 {
    f64::from(r.w) * f64::from(r.h)
}

fn overlap(a: Rect, b: Rect) -> f32 {
    let w = a.right().min(b.right()) - a.x.max(b.x);
    let h = a.bottom().min(b.bottom()) - a.y.max(b.y);
    w.max(0.0) * h.max(0.0)
}

fn no_overlaps(tiles: &[Tile]) {
    for (i, a) in tiles.iter().enumerate() {
        for b in &tiles[i + 1..] {
            assert!(
                overlap(a.rect, b.rect) < 0.05,
                "{:?} overlaps {:?}",
                a.rect,
                b.rect
            );
        }
    }
}

fn inside(area: Rect, tiles: &[Tile]) {
    for t in tiles {
        let r = t.rect;
        assert!(r.x >= area.x - 1e-3 && r.y >= area.y - 1e-3, "{r:?}");
        assert!(r.right() <= area.right() + 1e-3, "{r:?}");
        assert!(r.bottom() <= area.bottom() + 1e-3, "{r:?}");
    }
}

#[test]
fn the_default_layout_is_squarified_and_the_default_options_are_plain() {
    assert_eq!(Layout::default(), Layout::Squarified);
    let o = Options::new();
    assert_eq!(o, Options::default());
    assert_eq!((o.gap, o.group_below, o.snap), (0.0, 0.0, 1.0));
    assert_eq!(o.layout, Layout::Squarified);
}

#[test]
fn areas_are_proportional_to_weights_and_the_tiles_tile_the_area_in_both_layouts() {
    for opts in both(exact()) {
        for (seed, n) in [(1, 1), (2, 2), (3, 7), (4, 40), (5, 300)] {
            let list = random_items(seed, n);
            let tiles = layout(AREA, &list, &opts);
            assert_eq!(tiles.len(), n);
            let total: f64 = list.iter().map(|i| i.1).sum();
            let sum: f64 = tiles.iter().map(|t| area_of(t.rect)).sum();
            let whole = area_of(AREA);
            assert!(((sum - whole) / whole).abs() < 1e-5, "{opts:?} n={n}");
            for t in &tiles {
                let want = t.weight / total * whole;
                let r = t.rect;
                let slack = f64::from(r.w + r.h) * 2e-4 + want * 1e-5;
                assert!((area_of(r) - want).abs() <= slack, "{opts:?} {t:?} {want}");
            }
            no_overlaps(&tiles);
            inside(AREA, &tiles);
        }
    }
}

#[test]
fn two_tiles_of_three_to_one_split_the_area_at_three_quarters() {
    // A plain second way of computing the answer: a cut across the longer side.
    for opts in both(exact()) {
        let tiles = layout(
            Rect::new(0.0, 0.0, 400.0, 300.0),
            &items(&[3.0, 1.0]),
            &opts,
        );
        let (a, b) = (tiles[0].rect, tiles[1].rect);
        assert!((area_of(a) - 90_000.0).abs() < 1.0, "{opts:?} {a:?}");
        assert!((area_of(b) - 30_000.0).abs() < 1.0, "{opts:?} {b:?}");
        assert!(
            (a.w - 300.0).abs() < 1e-3 && (a.h - 300.0).abs() < 1e-3,
            "{a:?}"
        );
    }
}

#[test]
fn tiles_come_largest_first_with_ties_in_input_order() {
    let list = items(&[2.0, 9.0, 2.0, 5.0, 2.0, 9.0]);
    let tiles = layout(AREA, &list, &Options::new());
    let keys: Vec<_> = tiles.iter().map(|t| t.key.unwrap()).collect();
    assert_eq!(keys, [1, 5, 3, 0, 2, 4]);
}

#[test]
fn equal_weights_keep_their_order_and_the_rest_its_members_in_every_shape_of_area() {
    let list = items(&[5.0, 5.0, 5.0, 3.0, 3.0, 1.0]);
    let shapes = [
        (400.0, 300.0),
        (401.0, 300.0),
        (300.0, 400.0),
        (1000.0, 80.0),
    ];
    for opts in both(Options::new().group_below(0.15)) {
        for (w, h) in shapes {
            let tiles = layout(Rect::new(0.0, 0.0, w, h), &list, &opts);
            let keys: Vec<_> = tiles.iter().filter_map(|t| t.key).collect();
            assert_eq!(keys, [0, 1, 2], "{opts:?} {w}x{h}");
            let rest = tiles.last().unwrap();
            assert!(rest.is_rest());
            assert_eq!(rest.members, [3, 4, 5], "{opts:?} {w}x{h}");
        }
    }
    // Without a Rest tile, all six, in input order within ties.
    for opts in both(Options::new()) {
        for (w, h) in shapes {
            let tiles = layout(Rect::new(0.0, 0.0, w, h), &list, &opts);
            let keys: Vec<_> = tiles.iter().map(|t| t.key.unwrap()).collect();
            assert_eq!(keys, [0, 1, 2, 3, 4, 5], "{opts:?} {w}x{h}");
        }
    }
}

#[test]
fn snapped_edges_are_multiples_of_the_step_and_within_a_step_of_the_exact_layout() {
    for opts in both(Options::new()) {
        for scale in [1.0_f32, 1.25, 1.5] {
            let step = 1.0 / scale;
            let list = random_items(9, 60);
            let area = Rect::new(8.0, 12.0, 640.0, 480.0);
            let snapped = layout(area, &list, &opts.snap(step));
            let plain = layout(area, &list, &opts.snap(0.0));
            let on_grid = |v: f32, outer: f32| {
                (v - outer).abs() < 1e-3 || ((v / step).round() * step - v).abs() < 2e-4
            };
            for (s, e) in snapped.iter().zip(&plain) {
                let (a, b) = (s.rect, e.rect);
                assert!(
                    on_grid(a.x, area.x) && on_grid(a.right(), area.right()),
                    "{a:?}"
                );
                assert!(
                    on_grid(a.y, area.y) && on_grid(a.bottom(), area.bottom()),
                    "{a:?}"
                );
                for (p, q) in [
                    (a.x, b.x),
                    (a.y, b.y),
                    (a.right(), b.right()),
                    (a.bottom(), b.bottom()),
                ] {
                    assert!((p - q).abs() <= step * 0.5 + 1e-3, "{opts:?} {a:?} {b:?}");
                }
            }
            no_overlaps(&snapped);
        }
    }
}

#[test]
fn neighbours_share_a_snapped_edge_so_the_snapped_tiles_still_tile_the_area() {
    for opts in both(Options::new()) {
        for step in [1.0, 1.0 / 1.5] {
            let tiles = layout(AREA, &random_items(11, 80), &opts.snap(step));
            let sum: f64 = tiles.iter().map(|t| area_of(t.rect)).sum();
            assert!((sum - area_of(AREA)).abs() < 0.5, "{opts:?} {step} {sum}");
        }
    }
}

#[test]
fn a_gap_keeps_tiles_apart_by_the_snapped_gap_and_inside_the_area() {
    for opts in both(Options::new()) {
        for (gap, step) in [
            (1.0, 1.0),
            (4.0, 1.0),
            (1.0, 1.0 / 1.5),
            (3.0, 1.0 / 1.5),
            (3.0, 0.0),
        ] {
            let o = opts.gap(gap).snap(step);
            let want = if step > 0.0 {
                (gap / step).round().max(1.0) * step
            } else {
                gap
            };
            let tiles = layout(AREA, &random_items(12, 40), &o);
            inside(AREA, &tiles);
            let live: Vec<_> = tiles.iter().filter(|t| t.has_room()).collect();
            assert!(live.len() > 20);
            for (i, a) in live.iter().enumerate() {
                for b in &live[i + 1..] {
                    let (a, b) = (a.rect, b.rect);
                    let dx = (b.x - a.right()).max(a.x - b.right());
                    let dy = (b.y - a.bottom()).max(a.y - b.bottom());
                    assert!(
                        dx.max(dy) >= want - 2e-3,
                        "{o:?} {a:?} {b:?} apart {} want {want}",
                        dx.max(dy)
                    );
                }
            }
        }
    }
}

#[test]
fn the_gap_leaves_the_outer_edges_of_the_area_flush() {
    for opts in both(Options::new().gap(4.0)) {
        let tiles = layout(AREA, &items(&[5.0, 4.0, 3.0, 2.0, 1.0]), &opts);
        let left = tiles.iter().map(|t| t.rect.x).fold(f32::MAX, f32::min);
        let top = tiles.iter().map(|t| t.rect.y).fold(f32::MAX, f32::min);
        let right = tiles.iter().map(|t| t.rect.right()).fold(0.0, f32::max);
        let bottom = tiles.iter().map(|t| t.rect.bottom()).fold(0.0, f32::max);
        assert_eq!((left, top), (AREA.x, AREA.y));
        assert!((right - AREA.right()).abs() < 1e-3 && (bottom - AREA.bottom()).abs() < 1e-3);
    }
}

#[test]
fn a_gap_is_cut_half_from_each_side_to_whole_steps() {
    // Two equal tiles side by side, cut at x = 200 of 0..400: a gap of 3 leaves 1 off the left
    // tile (the floor of half) and 2 off the right.
    let o = Options::new()
        .layout(Layout::Balanced { flip: 1.7 })
        .gap(3.0);
    let tiles = layout(Rect::new(0.0, 0.0, 400.0, 100.0), &items(&[1.0, 1.0]), &o);
    assert_eq!(tiles[0].rect, Rect::new(0.0, 0.0, 199.0, 100.0));
    assert_eq!(tiles[1].rect, Rect::new(202.0, 0.0, 198.0, 100.0));
}

#[test]
fn a_gap_below_one_step_is_one_step_and_a_nonsense_gap_is_none() {
    let two = items(&[1.0, 1.0]);
    let a = Rect::new(0.0, 0.0, 400.0, 100.0);
    let o = Options::new().layout(Layout::Balanced { flip: 1.7 });
    let tiny = layout(a, &two, &o.gap(0.1));
    assert_eq!(tiny[1].rect.x - tiny[0].rect.right(), 1.0);
    for bad in [f32::NAN, f32::INFINITY, -3.0, 0.0] {
        let t = layout(a, &two, &o.gap(bad));
        assert_eq!(t[0].rect.right(), t[1].rect.x, "{bad}");
    }
}

#[test]
fn a_tile_thinner_than_the_gap_collapses_to_an_empty_rectangle_and_is_never_hit() {
    let o = Options::new().gap(20.0);
    let tiles = layout(
        Rect::new(0.0, 0.0, 400.0, 400.0),
        &items(&[1000.0, 1000.0, 1.0]),
        &o,
    );
    assert_eq!(tiles.len(), 3);
    assert!(tiles.iter().any(|t| !t.has_room()), "{tiles:?}");
    for (i, t) in tiles.iter().enumerate() {
        if !t.has_room() {
            assert_eq!((t.rect.w, t.rect.h), (0.0, 0.0));
            assert_ne!(tile_at(&tiles, t.rect.x, t.rect.y), Some(i));
        }
    }
}

#[test]
fn weights_that_are_zero_negative_or_not_finite_are_dropped() {
    let list = vec![
        (0, 4.0),
        (1, 0.0),
        (2, -3.0),
        (3, f64::NAN),
        (4, f64::INFINITY),
        (5, f64::NEG_INFINITY),
        (6, 2.0),
    ];
    for opts in both(Options::new()) {
        let tiles = layout(AREA, &list, &opts);
        let keys: Vec<_> = tiles.iter().map(|t| t.key.unwrap()).collect();
        assert_eq!(keys, [0, 6]);
    }
    assert!(layout(AREA, &[(0, 0.0), (1, f64::NAN)], &Options::new()).is_empty());
}

#[test]
fn empty_input_gives_no_tiles_and_one_item_fills_the_area() {
    for opts in both(Options::new()) {
        assert!(layout(AREA, &[], &opts).is_empty());
        let one = layout(AREA, &[(7, 3.5)], &opts);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].rect, AREA);
        assert_eq!(one[0].key, Some(7));
        assert_eq!(one[0].weight, 3.5);
        assert_eq!((one[0].share_w, one[0].share_h), (1.0, 1.0));
    }
}

#[test]
fn an_empty_or_nonsense_area_keeps_every_tile_with_an_empty_rectangle() {
    let list = items(&[3.0, 2.0, 1.0]);
    let bad = [
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(0.0, 0.0, 100.0, 0.0),
        Rect::new(f32::NAN, 0.0, 100.0, 100.0),
        Rect::new(0.0, f32::INFINITY, 100.0, 100.0),
        Rect::new(0.0, 0.0, f32::NAN, 100.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 100.0),
        Rect::new(0.0, 0.0, -50.0, 100.0),
    ];
    for opts in both(Options::new().gap(2.0)) {
        for a in bad {
            let tiles = layout(a, &list, &opts);
            assert_eq!(tiles.len(), 3, "{a:?}");
            assert!(tiles.iter().all(|t| !t.has_room()), "{a:?} {tiles:?}");
            assert!(
                tiles
                    .iter()
                    .all(|t| t.rect.x.is_finite() && t.rect.y.is_finite())
            );
            assert_eq!(tile_at(&tiles, 0.0, 0.0), None);
            // The keyboard still lists them.
            assert_eq!(nav(&tiles, Some(0), Nav::Next), Some(1));
            assert_eq!(nav(&tiles, Some(0), Nav::Right), Some(0));
        }
    }
    // The same with a Rest tile.
    let tiles = layout(bad[0], &list, &Options::new().group_below(0.5));
    assert_eq!(tiles.len(), 2);
    assert!(tiles[1].is_rest() && !tiles[1].has_room());
}

#[test]
fn a_huge_area_is_laid_out_without_a_panic() {
    let tiles = layout(
        Rect::new(0.0, 0.0, 3.0e38, 3.0e38),
        &items(&[1.0, 2.0]),
        &exact(),
    );
    assert_eq!(tiles.len(), 2);
}

#[test]
fn huge_and_tiny_weights_are_scaled_before_use() {
    for opts in both(exact()) {
        let big = layout(AREA, &items(&[1e308, 1e308, 1e308]), &opts);
        let whole = area_of(AREA);
        for t in &big {
            assert!(
                (area_of(t.rect) - whole / 3.0).abs() < 1.0,
                "{opts:?} {t:?}"
            );
        }
        let tiny = layout(AREA, &items(&[1e-300, 1e-300]), &opts);
        for t in &tiny {
            assert!((area_of(t.rect) - whole / 2.0).abs() < 1.0);
        }
    }
}

#[test]
fn a_weight_lost_to_scaling_leaves_an_empty_tile_not_a_broken_layout() {
    for opts in both(exact()) {
        let tiles = layout(AREA, &items(&[1e300, 5e-324, 1e300]), &opts);
        assert_eq!(tiles.len(), 3);
        assert!(!tiles[2].has_room());
        let sum: f64 = tiles.iter().map(|t| area_of(t.rect)).sum();
        assert!((sum - area_of(AREA)).abs() < 1.0);
    }
}

#[test]
fn very_many_items_tile_the_area_in_both_layouts() {
    let list = random_items(21, 20_000);
    let area = Rect::new(0.0, 0.0, 2000.0, 1500.0);
    for opts in both(exact()) {
        let tiles = layout(area, &list, &opts);
        assert_eq!(tiles.len(), 20_000);
        let sum: f64 = tiles.iter().map(|t| area_of(t.rect)).sum();
        assert!(
            ((sum - area_of(area)) / area_of(area)).abs() < 1e-4,
            "{opts:?}"
        );
        for t in &tiles {
            assert!(t.rect.w >= 0.0 && t.rect.h >= 0.0);
        }
    }
}

#[test]
fn weights_that_halve_each_time_do_not_overflow_the_stack_of_the_split() {
    let list: Vec<_> = (0..1000).map(|i| (i, 0.5_f64.powi(i as i32))).collect();
    let tiles = layout(AREA, &list, &balanced());
    assert_eq!(tiles.len(), 1000);
    let sum: f64 = tiles.iter().map(|t| area_of(t.rect)).sum();
    assert!((sum - area_of(AREA)).abs() < 1.0);
}

/// The mockup's `divide`, written out as it is: recursion, percent units, `slice`.
fn mockup(a: &[f64], x: f64, y: f64, w: f64, h: f64, flip: f64, out: &mut Vec<[f64; 4]>) {
    if a.is_empty() {
        return;
    }
    if a.len() == 1 {
        out.push([x, y, w, h]);
        return;
    }
    let sum: f64 = a.iter().sum();
    let (mut k, mut part) = (1, a[0]);
    while k < a.len() - 1 && (part + a[k] - sum / 2.0).abs() < (part - sum / 2.0).abs() {
        part += a[k];
        k += 1;
    }
    let f = part / sum;
    if w * flip >= h {
        mockup(&a[..k], x, y, w * f, h, flip, out);
        mockup(&a[k..], x + w * f, y, w * (1.0 - f), h, flip, out);
    } else {
        mockup(&a[..k], x, y, w, h * f, flip, out);
        mockup(&a[k..], x, y + h * f, w, h * (1.0 - f), flip, out);
    }
}

#[test]
fn the_balanced_layout_is_the_mockups_split_in_any_area() {
    let mb = [
        6000.0, 3400.0, 1300.0, 812.0, 702.0, 412.0, 412.0, 410.0, 389.0, 364.0, 342.0, 318.0,
        312.0, 290.0, 268.0, 252.0, 205.0, 180.0, 112.0, 98.0, 96.0, 88.0, 74.0, 61.0, 16.0, 5.6,
    ];
    for (w, h) in [
        (100.0, 100.0),
        (500.0, 200.0),
        (200.0, 900.0),
        (1234.0, 77.0),
    ] {
        let area = Rect::new(0.0, 0.0, w, h);
        let tiles = layout(area, &items(&mb), &balanced());
        let mut want = Vec::new();
        mockup(&mb, 0.0, 0.0, 100.0, 100.0, 1.7, &mut want);
        assert_eq!(tiles.len(), want.len());
        for (t, e) in tiles.iter().zip(&want) {
            let r = t.rect;
            let got = [
                f64::from(r.x) / f64::from(w) * 100.0,
                f64::from(r.y) / f64::from(h) * 100.0,
                f64::from(r.w) / f64::from(w) * 100.0,
                f64::from(r.h) / f64::from(h) * 100.0,
            ];
            for (g, e) in got.iter().zip(e) {
                assert!((g - e).abs() < 2e-3, "{w}x{h} {got:?} vs {e:?}");
            }
        }
    }
}

#[test]
fn the_first_balanced_cut_is_side_by_side_whatever_the_shape_of_the_area() {
    for (w, h) in [(100.0, 1000.0), (1000.0, 100.0), (500.0, 500.0)] {
        let t = layout(Rect::new(0.0, 0.0, w, h), &items(&[1.0, 1.0]), &balanced());
        assert_eq!(t[0].rect.y, t[1].rect.y, "{w}x{h}");
        assert!((t[0].rect.w - w / 2.0).abs() < 1e-3);
    }
}

#[test]
fn the_flip_threshold_is_at_width_times_flip_equal_to_height() {
    // Four equal items. The first cut halves the width; a half is 0.5 wide and 1 tall in shares,
    // so it is stacked while 0.5 * flip < 1 and cut side by side from flip 2.
    let square = Rect::new(0.0, 0.0, 400.0, 400.0);
    let four = items(&[1.0, 1.0, 1.0, 1.0]);
    let at = |flip: f32| layout(square, &four, &exact().layout(Layout::Balanced { flip }));
    let cells = at(1.99);
    assert!(
        cells
            .iter()
            .all(|t| (t.rect.w - 200.0).abs() < 1e-3 && (t.rect.h - 200.0).abs() < 1e-3)
    );
    let strips = at(2.0);
    assert!(
        strips
            .iter()
            .all(|t| (t.rect.w - 100.0).abs() < 1e-3 && t.rect.h == 400.0)
    );
    // Zero fails the test at the first cut too, so everything is stacked.
    let rows = at(0.0);
    assert!(
        rows.iter()
            .all(|t| (t.rect.h - 100.0).abs() < 1e-3 && t.rect.w == 400.0)
    );
    // Not a number, negative or infinite is the mockup's 1.7.
    let mockups = at(1.7);
    for bad in [f32::NAN, -1.0, f32::INFINITY] {
        assert_eq!(at(bad), mockups, "{bad}");
    }
}

#[test]
fn the_balanced_part_grows_only_while_it_gets_strictly_nearer_to_half() {
    // 2, 2, 2, 2: the part is 2, adding 2 makes 4 = half exactly (nearer), a third makes 6.
    let a = Rect::new(0.0, 0.0, 800.0, 100.0);
    let t = layout(a, &items(&[2.0, 2.0, 2.0, 2.0]), &balanced());
    assert!((t[1].rect.right() - 400.0).abs() < 1e-3 || (t[0].rect.right() - 400.0).abs() < 1e-3);
    assert!(t.iter().all(|t| (area_of(t.rect) - 20_000.0).abs() < 1.0));
    // 4, 2, 2: half is 4. The part is 4; adding 2 makes 6, farther. The first tile is alone.
    let t = layout(a, &items(&[4.0, 2.0, 2.0]), &balanced());
    assert!((t[0].rect.w - 400.0).abs() < 1e-3 && t[0].rect.h == 100.0);
}

#[test]
fn the_squarified_layout_is_the_papers_example() {
    // Bruls et al.: 6, 6, 4, 3, 2, 2, 1 in 6 x 4 (scaled by 100).
    let w = [6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0];
    let tiles = layout(Rect::new(0.0, 0.0, 600.0, 400.0), &items(&w), &exact());
    assert_eq!(tiles.len(), 7);
    let r = |i: usize| tiles[i].rect;
    assert_eq!(r(0), Rect::new(0.0, 0.0, 300.0, 200.0));
    assert_eq!(r(1), Rect::new(0.0, 200.0, 300.0, 200.0));
    // Then a band along the top of the remaining 300 x 400: 4 and 3 in a band 7/3 tall.
    assert!((r(2).h - 700.0 / 3.0).abs() < 0.01 && (r(3).h - 700.0 / 3.0).abs() < 0.01);
    assert_eq!(r(2).y, 0.0);
    assert!((r(2).w - 300.0 * 4.0 / 7.0).abs() < 0.01);
}

#[test]
fn the_squarified_layout_keeps_tiles_near_square() {
    let list = random_items(33, 50);
    let tiles = layout(AREA, &list, &exact());
    let mean = tiles
        .iter()
        .map(|t| f64::from((t.rect.w / t.rect.h).max(t.rect.h / t.rect.w)))
        .sum::<f64>()
        / tiles.len() as f64;
    assert!(mean < 4.0, "{mean}");
}

#[test]
fn the_rest_tile_holds_exactly_the_items_under_the_share_and_comes_last() {
    // Total 100: a share of 0.05 takes weights under 5.
    let list = items(&[50.0, 30.0, 10.0, 4.0, 3.0, 2.0, 1.0]);
    for opts in both(Options::new().group_below(0.05)) {
        let tiles = layout(AREA, &list, &opts);
        assert_eq!(tiles.len(), 4);
        let rest = tiles.last().unwrap();
        assert!(rest.is_rest());
        assert_eq!(rest.key, None);
        assert_eq!(rest.members, [3, 4, 5, 6]);
        assert_eq!(rest.count(), 4);
        assert_eq!(rest.weight, 10.0);
        assert!(
            tiles[..3]
                .iter()
                .all(|t| t.members.is_empty() && t.count() == 1)
        );
        assert!(
            (area_of(rest.rect) - 0.1 * area_of(AREA)).abs() < 5.0,
            "{:?}",
            rest.rect
        );
    }
}

#[test]
fn one_qualifying_item_keeps_its_own_tile_and_the_boundary_is_exclusive() {
    let list = items(&[50.0, 30.0, 15.0, 4.0, 1.0]);
    // Only the 1 is under 2%.
    let one = layout(AREA, &list, &Options::new().group_below(0.02));
    assert_eq!(one.len(), 5);
    assert!(one.iter().all(|t| !t.is_rest()));
    // The 4 is exactly 4%: not under it.
    let two = layout(AREA, &list, &Options::new().group_below(0.04));
    assert!(two.iter().all(|t| !t.is_rest()), "4 of 100 is not under 4%");
    let three = layout(AREA, &list, &Options::new().group_below(0.0401));
    assert!(three.last().unwrap().is_rest());
}

#[test]
fn the_rest_tile_comes_last_even_when_it_outweighs_the_tiles_before_it() {
    // One item of 3 and ten of 1; a share of 0.2 of 13 is 2.6, so every 1 qualifies.
    let mut w = vec![3.0];
    w.extend([1.0; 10]);
    for opts in both(Options::new().group_below(0.2)) {
        let tiles = layout(AREA, &items(&w), &opts);
        assert_eq!(tiles.len(), 2);
        assert!(!tiles[0].is_rest() && tiles[1].is_rest());
        assert_eq!(tiles[1].weight, 10.0);
        assert_eq!(tiles[1].members, (1..=10).collect::<Vec<_>>());
    }
}

#[test]
fn a_share_above_one_is_one_and_puts_everything_in_the_rest_unless_there_is_one_item() {
    let all = layout(
        AREA,
        &items(&[3.0, 2.0, 1.0]),
        &Options::new().group_below(5.0),
    );
    assert_eq!(all.len(), 1);
    assert!(all[0].is_rest());
    assert_eq!(all[0].members, [0, 1, 2]);
    assert_eq!(all[0].rect, AREA);
    let lone = layout(AREA, &items(&[3.0]), &Options::new().group_below(1.0));
    assert!(!lone[0].is_rest());
}

#[test]
fn a_share_that_is_nan_zero_or_negative_makes_no_rest_tile() {
    for share in [f32::NAN, 0.0, -0.5] {
        let tiles = layout(
            AREA,
            &items(&[100.0, 1.0, 1.0]),
            &Options::new().group_below(share),
        );
        assert_eq!(tiles.len(), 3, "{share}");
        assert!(tiles.iter().all(|t| !t.is_rest()));
    }
}

#[test]
fn shares_of_the_area_are_those_of_the_exact_tile_before_the_gap() {
    let tiles = layout(
        Rect::new(0.0, 0.0, 400.0, 100.0),
        &items(&[1.0, 1.0]),
        &Options::new()
            .layout(Layout::Balanced { flip: 1.7 })
            .gap(10.0),
    );
    for t in &tiles {
        assert!((t.share_w - 0.5).abs() < 1e-6 && t.share_h == 1.0, "{t:?}");
    }
}

#[test]
fn tile_at_finds_the_tile_at_each_centre_and_nothing_in_a_gap_or_outside() {
    for opts in both(Options::new().gap(4.0)) {
        let tiles = layout(AREA, &random_items(41, 30), &opts);
        for (i, t) in tiles.iter().enumerate() {
            if t.has_room() {
                assert_eq!(
                    tile_at(&tiles, t.rect.cx(), t.rect.cy()),
                    Some(i),
                    "{opts:?}"
                );
                // Half-open: the top left corner is in, the bottom right is not.
                assert_eq!(tile_at(&tiles, t.rect.x, t.rect.y), Some(i));
                assert_ne!(tile_at(&tiles, t.rect.right(), t.rect.bottom()), Some(i));
            }
        }
        assert_eq!(tile_at(&tiles, AREA.x - 1.0, AREA.y), None);
        assert_eq!(tile_at(&tiles, f32::NAN, 30.0), None);
        assert_eq!(tile_at(&tiles, 30.0, f32::INFINITY), None);
    }
    assert_eq!(tile_at(&[], 1.0, 1.0), None);
    // A point in the gap between two tiles.
    let two = layout(
        Rect::new(0.0, 0.0, 400.0, 100.0),
        &items(&[1.0, 1.0]),
        &Options::new()
            .layout(Layout::Balanced { flip: 1.7 })
            .gap(10.0),
    );
    assert_eq!(tile_at(&two, 200.0, 50.0), None);
    assert_eq!(tile_at(&two, 194.0, 50.0), Some(0));
    assert_eq!(tile_at(&two, 206.0, 50.0), Some(1));
}

#[test]
fn tile_at_agrees_with_a_scan_of_every_rectangle_at_random_points() {
    let tiles = layout(AREA, &random_items(43, 200), &Options::new().gap(2.0));
    let mut next = lcg(5);
    for _ in 0..2000 {
        let x = AREA.x - 5.0 + (next() % 4200) as f32 / 10.0;
        let y = AREA.y - 5.0 + (next() % 3100) as f32 / 10.0;
        let hits: Vec<_> = tiles
            .iter()
            .enumerate()
            .filter(|(_, t)| t.has_room() && t.rect.contains(x, y))
            .map(|(i, _)| i)
            .collect();
        assert!(hits.len() <= 1);
        assert_eq!(tile_at(&tiles, x, y), hits.first().copied());
    }
}

/// A tile with a given rectangle, for building a fixture by hand.
fn hand(r: Rect) -> Tile {
    Tile {
        rect: r,
        key: Some(0),
        weight: 1.0,
        members: Vec::new(),
        share_w: 0.0,
        share_h: 0.0,
    }
}

/// Four cells of 100 x 100 with a gap of 10: 0 1 over 2 3.
fn quad() -> Vec<Tile> {
    [(0.0, 0.0), (110.0, 0.0), (0.0, 110.0), (110.0, 110.0)]
        .map(|(x, y)| hand(Rect::new(x, y, 100.0, 100.0)))
        .to_vec()
}

#[test]
fn the_arrows_move_to_the_neighbour_on_that_side_and_stay_at_an_edge() {
    let t = quad();
    assert_eq!(nav(&t, Some(0), Nav::Right), Some(1));
    assert_eq!(nav(&t, Some(0), Nav::Down), Some(2));
    assert_eq!(nav(&t, Some(3), Nav::Left), Some(2));
    assert_eq!(nav(&t, Some(3), Nav::Up), Some(1));
    assert_eq!(nav(&t, Some(0), Nav::Left), Some(0));
    assert_eq!(nav(&t, Some(0), Nav::Up), Some(0));
    assert_eq!(nav(&t, Some(3), Nav::Right), Some(3));
    assert_eq!(nav(&t, Some(3), Nav::Down), Some(3));
}

#[test]
fn the_arrows_prefer_a_touching_tile_then_the_nearer_edge_then_the_larger_overlap_then_the_nearer_centre()
 {
    // A tall tile on the left, two on its right: the upper overlaps 70 of its 100, the lower 30.
    let t = vec![
        hand(Rect::new(0.0, 0.0, 100.0, 100.0)),
        hand(Rect::new(100.0, 0.0, 100.0, 70.0)),
        hand(Rect::new(100.0, 70.0, 100.0, 30.0)),
    ];
    assert_eq!(nav(&t, Some(0), Nav::Right), Some(1));
    assert_eq!(nav(&t, Some(2), Nav::Left), Some(0));
    assert_eq!(nav(&t, Some(2), Nav::Up), Some(1));
    // Equal overlap: the nearer edge wins.
    let t = vec![
        hand(Rect::new(0.0, 0.0, 50.0, 100.0)),
        hand(Rect::new(200.0, 0.0, 50.0, 100.0)),
        hand(Rect::new(60.0, 0.0, 50.0, 100.0)),
    ];
    assert_eq!(nav(&t, Some(0), Nav::Right), Some(2));
    // Equal overlap and edge: the nearer centre on the other axis.
    let t = vec![
        hand(Rect::new(0.0, 40.0, 50.0, 20.0)),
        hand(Rect::new(60.0, 0.0, 50.0, 100.0)),
        hand(Rect::new(60.0, 0.0, 50.0, 100.0)),
    ];
    // Both overlap 20 and are equally near: the earlier in size order.
    assert_eq!(nav(&t, Some(0), Nav::Right), Some(1));
}

#[test]
fn the_size_order_keys_stop_at_the_ends_and_count_tiles_with_no_room() {
    let mut t = quad();
    t[2].rect = Rect::new(5.0, 5.0, 0.0, 0.0);
    assert_eq!(nav(&t, Some(1), Nav::Next), Some(2));
    assert_eq!(nav(&t, Some(3), Nav::Next), Some(3));
    assert_eq!(nav(&t, Some(0), Nav::Prev), Some(0));
    assert_eq!(nav(&t, Some(2), Nav::Prev), Some(1));
    assert_eq!(nav(&t, Some(2), Nav::Home), Some(0));
    assert_eq!(nav(&t, Some(1), Nav::End), Some(3));
    // The arrows skip a tile with no room: Down from 0 goes to the one below and aside.
    assert_eq!(nav(&t, Some(0), Nav::Down), Some(3));
}

#[test]
fn with_no_cursor_the_forward_keys_give_the_first_tile_and_the_others_the_last() {
    let t = quad();
    for k in [Nav::Right, Nav::Down, Nav::Home, Nav::Next] {
        assert_eq!(nav(&t, None, k), Some(0), "{k:?}");
    }
    for k in [Nav::Left, Nav::Up, Nav::End, Nav::Prev] {
        assert_eq!(nav(&t, None, k), Some(3), "{k:?}");
    }
    assert_eq!(nav(&t, Some(99), Nav::Next), Some(3));
    assert_eq!(nav(&t, Some(99), Nav::Left), Some(2));
    assert_eq!(nav(&[], None, Nav::Next), None);
    assert_eq!(nav(&[], Some(0), Nav::Left), None);
}

#[test]
fn next_from_no_cursor_visits_every_tile_once_in_size_order() {
    let tiles = layout(AREA, &random_items(51, 40), &Options::new().gap(2.0));
    let mut at = nav(&tiles, None, Nav::Next);
    let mut seen = vec![at.unwrap()];
    loop {
        let to = nav(&tiles, at, Nav::Next);
        if to == at {
            break;
        }
        at = to;
        seen.push(at.unwrap());
    }
    assert_eq!(seen, (0..40).collect::<Vec<_>>());
    let weights: Vec<_> = seen.iter().map(|i| tiles[*i].weight).collect();
    assert!(weights.windows(2).all(|w| w[0] >= w[1]));
}

/// Whether every tile with room is reachable from tile 0 by the four arrows.
fn reaches_all(tiles: &[Tile]) -> bool {
    let mut seen = vec![false; tiles.len()];
    let mut queue = vec![0];
    seen[0] = true;
    while let Some(i) = queue.pop() {
        for k in [Nav::Left, Nav::Right, Nav::Up, Nav::Down] {
            let j = nav(tiles, Some(i), k).unwrap();
            if !seen[j] {
                seen[j] = true;
                queue.push(j);
            }
        }
    }
    tiles.iter().zip(&seen).all(|(t, s)| *s || !t.has_room())
}

#[test]
fn the_arrows_reach_every_tile_from_the_first_on_fixtures_in_both_layouts() {
    let programs = [
        6000.0, 3400.0, 1300.0, 812.0, 702.0, 412.0, 412.0, 410.0, 389.0, 364.0, 342.0, 318.0,
        312.0, 290.0, 268.0, 252.0, 205.0, 180.0, 112.0, 98.0, 96.0, 88.0, 74.0, 61.0, 16.0, 5.6,
    ];
    for opts in both(Options::new().gap(3.0).snap(1.0 / 1.5)) {
        for (name, area, list) in [
            (
                "programs",
                Rect::new(0.0, 0.0, 900.0, 500.0),
                items(&programs),
            ),
            (
                "500 random",
                Rect::new(0.0, 0.0, 1600.0, 900.0),
                random_items(61, 500),
            ),
            (
                "strip",
                Rect::new(0.0, 0.0, 1000.0, 40.0),
                random_items(62, 40),
            ),
            (
                "tall strip",
                Rect::new(0.0, 0.0, 40.0, 1000.0),
                random_items(63, 40),
            ),
            (
                "equal",
                Rect::new(0.0, 0.0, 600.0, 400.0),
                items(&[1.0; 64]),
            ),
            ("two", Rect::new(0.0, 0.0, 600.0, 400.0), items(&[1.0, 1.0])),
        ] {
            let tiles = layout(area, &list, &opts);
            assert!(reaches_all(&tiles), "{name} {opts:?}");
        }
    }
}

#[test]
fn the_arrows_reach_every_tile_on_many_random_layouts() {
    let mut next = lcg(77);
    for round in 0..120 {
        let n = (next() % 120 + 2) as usize;
        let area = Rect::new(
            0.0,
            0.0,
            (next() % 1500 + 60) as f32,
            (next() % 900 + 60) as f32,
        );
        let list = random_items(1000 + round, n);
        for opts in both(Options::new().gap((next() % 4) as f32)) {
            let tiles = layout(area, &list, &opts);
            assert!(reaches_all(&tiles), "round {round} {area:?} {opts:?}");
        }
    }
}

#[test]
fn position_maps_a_key_to_its_tile_and_the_rest_key_to_the_rest_tile() {
    let tiles = layout(
        AREA,
        &items(&[50.0, 30.0, 4.0, 3.0]),
        &Options::new().group_below(0.1),
    );
    assert_eq!(position(&tiles, Some(1)), Some(1));
    assert_eq!(position(&tiles, Some(0)), Some(0));
    assert_eq!(position(&tiles, Some(REST_KEY)), Some(2));
    // A member of the Rest has no tile of its own; a stranger neither.
    assert_eq!(position(&tiles, Some(2)), None);
    assert_eq!(position(&tiles, Some(99)), None);
    assert_eq!(position(&tiles, None), None);
    assert_eq!(position(&[], Some(0)), None);
    let plain = layout(AREA, &items(&[1.0, 2.0]), &Options::new());
    assert_eq!(position(&plain, Some(REST_KEY)), None);
}

#[test]
fn ink_reads_on_every_tile_colour_in_both_palettes_as_well_as_one_colour_can() {
    const TILES: [u32; 10] = [
        0x0F6CBD, 0x8764B8, 0xC239B3, 0xCA5010, 0x498205, 0x038387, 0x986F0B, 0x4F6BED, 0x3B3B3B,
        0xC4314B,
    ];
    for pal in [&LIGHT, &DARK] {
        for c in TILES {
            let fill = tile_fill(pal, crate::gfx::rgb(c));
            for hatched in [false, true] {
                let g = draw::grounds_for_tests(fill, hatched);
                let ink = draw::ink_for_tests(pal, fill, hatched);
                for (k, ground) in g.iter().enumerate() {
                    // The fill is held to 4.5. Over the mockup's ten colours no single ink does
                    // better than 4.23 on the darkened band of the lightest fills, or than 3.78 on
                    // the stripes of a dark theme's tiles, so those are the least asked there.
                    let least = [4.5, 4.2, 3.5][k];
                    assert!(
                        contrast(ink, *ground) >= least,
                        "{c:06x} on {ground:?} gives {ink:?} at {}",
                        contrast(ink, *ground)
                    );
                }
            }
        }
    }
    // The contrast palettes draw the page colour with the text colour.
    for pal in [&HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
        assert!(contrast(pal.text, pal.page) >= 4.5);
    }
}

#[test]
fn ink_is_white_when_white_reads_and_otherwise_the_palettes_text_then_page_then_black() {
    assert_eq!(ink_on(&LIGHT, &[[20, 40, 90]]), [255, 255, 255]);
    assert_eq!(ink_on(&LIGHT, &[]), [255, 255, 255]);
    // A pale ground: white fails, the light palette's text is dark and reads.
    assert_eq!(ink_on(&LIGHT, &[[240, 240, 200]]), LIGHT.text);
    // Pale and dark grounds together: nothing reaches 4.5, so the better worst case of two.
    let ink = ink_on(&LIGHT, &[[255, 255, 255], [0, 0, 0]]);
    assert!(ink == [0, 0, 0] || ink == [255, 255, 255]);
    // Greys where neither black nor white reaches 4.5 on both: the one with the larger worst case.
    let grey = [[100, 100, 100], [150, 150, 150]];
    let ink = ink_on(&DARK, &grey);
    let worst = |c| {
        grey.iter()
            .map(|g| contrast(c, *g))
            .fold(f32::MAX, f32::min)
    };
    assert!(worst(ink) >= worst([0, 0, 0]).max(worst([255, 255, 255])) - 1e-6);
}

#[test]
fn random_layouts_keep_every_promise_at_once() {
    let mut next = lcg(2026);
    for round in 0..300 {
        let n = (next() % 70) as usize;
        let list: Vec<(usize, f64)> = (0..n)
            .map(|k| {
                let w = match next() % 12 {
                    0 => 0.0,
                    1 => -1.0,
                    2 => f64::NAN,
                    3 => 5.0,
                    _ => (next() % 400) as f64 / 7.0 + 0.01,
                };
                (k * 3 + 1, w)
            })
            .collect();
        let area = Rect::new(
            (next() % 50) as f32,
            (next() % 50) as f32,
            (next() % 1200 + 1) as f32,
            (next() % 800 + 1) as f32,
        );
        let opts = Options::new()
            .layout(if next().is_multiple_of(2) {
                Layout::Squarified
            } else {
                Layout::Balanced { flip: 1.7 }
            })
            .gap((next() % 5) as f32)
            .snap([0.0, 1.0, 1.0 / 1.25, 1.0 / 1.5][next() as usize % 4])
            .group_below([0.0, 0.01, 0.05][next() as usize % 3]);
        let tiles = layout(area, &list, &opts);
        // Which items should be there, in what order.
        let mut want: Vec<_> = list
            .iter()
            .copied()
            .filter(|(_, w)| w.is_finite() && *w > 0.0)
            .collect();
        want.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
        let mut got = Vec::new();
        for t in &tiles {
            match t.key {
                Some(k) => got.push(k),
                None => got.extend(&t.members),
            }
        }
        assert_eq!(
            got,
            want.iter().map(|w| w.0).collect::<Vec<_>>(),
            "round {round}"
        );
        assert!(
            tiles
                .iter()
                .enumerate()
                .all(|(i, t)| !t.is_rest() || i + 1 == tiles.len())
        );
        no_overlaps(&tiles);
        inside(area, &tiles);
        for (i, t) in tiles.iter().enumerate() {
            if t.has_room() {
                assert_eq!(
                    tile_at(&tiles, t.rect.cx(), t.rect.cy()),
                    Some(i),
                    "round {round}"
                );
            }
        }
    }
}

#[test]
fn a_resize_keeps_the_order_and_the_keys() {
    let list = random_items(81, 60);
    for opts in both(Options::new()) {
        let a: Vec<_> = layout(Rect::new(0.0, 0.0, 800.0, 600.0), &list, &opts)
            .iter()
            .map(|t| t.key)
            .collect();
        let b: Vec<_> = layout(Rect::new(0.0, 0.0, 333.0, 901.0), &list, &opts)
            .iter()
            .map(|t| t.key)
            .collect();
        assert_eq!(a, b);
    }
}

#[test]
#[ignore = "release measurement: run alone with --ignored --nocapture"]
fn treemap_speed_of_layout_of_500_items_is_under_a_millisecond() {
    let list = random_items(91, 500);
    let area = Rect::new(0.0, 0.0, 1600.0, 900.0);
    for opts in both(Options::new().gap(3.0).snap(1.0 / 1.5).group_below(0.002)) {
        let mut times = Vec::new();
        for _ in 0..100 {
            let t = std::time::Instant::now();
            let tiles = layout(area, &list, &opts);
            times.push(t.elapsed());
            assert!(!tiles.is_empty());
        }
        times.sort();
        let median = times[50];
        println!("treemap layout of 500 items, {opts:?}: median {median:?}");
        assert!(median < std::time::Duration::from_millis(1), "{median:?}");
    }
}

#[test]
fn snapped_inner_edges_stay_inside_the_area_and_preserve_in_range_edges() {
    let snap = Snapper::new(&Options::new().snap(1.0), [0.2, 0.2, 1.8, 1.8]);
    assert_eq!(snap.edge(0.3, false, 0.2, 1.8), 0.2);
    assert_eq!(snap.edge(1.7, true, 0.2, 1.8), 1.8);
    assert_eq!(snap.edge(1.1, true, 0.2, 1.8), 1.0);
    assert_eq!(snap.edge(1.1, false, 0.2, 1.8), 1.0);
}

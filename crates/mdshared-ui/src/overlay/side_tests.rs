use super::*;
use crate::gfx::Gfx;
use crate::overlay::Kind;
use crate::theme::{DARK, LIGHT, Palette};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const AREA: Rect = Rect::new(0.0, 0.0, 400.0, 300.0);
/// The area less the 8 px margin every test here asks for.
const ROOM: Rect = Rect::new(8.0, 8.0, 384.0, 284.0);
const ICON: Rect = Rect::new(100.0, 100.0, 32.0, 32.0);
const SIZE: (f32, f32) = (80.0, 26.0);
const SIDES: [Side; 4] = [Side::Right, Side::Left, Side::Above, Side::Below];

fn place(size: (f32, f32), anchor: Rect, side: Side) -> (Rect, Side) {
    let b = beside(size, anchor, AREA, side, 6.0, 8.0);
    (b.rect, b.side)
}

fn inside(r: Rect, outer: Rect) -> bool {
    r.x >= outer.x && r.y >= outer.y && r.right() <= outer.right() && r.bottom() <= outer.bottom()
}

#[test]
fn a_bubble_goes_on_each_side_a_gap_away_and_centred_on_the_anchor() {
    // The icon's centre is (116, 116); the bubble is 80 by 26 and the gap 6.
    assert_eq!(
        place(SIZE, ICON, Side::Right),
        (Rect::new(138.0, 103.0, 80.0, 26.0), Side::Right)
    );
    assert_eq!(
        place(SIZE, ICON, Side::Left),
        (Rect::new(14.0, 103.0, 80.0, 26.0), Side::Left)
    );
    assert_eq!(
        place(SIZE, ICON, Side::Above),
        (Rect::new(76.0, 68.0, 80.0, 26.0), Side::Above)
    );
    assert_eq!(
        place(SIZE, ICON, Side::Below),
        (Rect::new(76.0, 138.0, 80.0, 26.0), Side::Below)
    );
    assert_eq!(Side::default(), Side::Right);
}

#[test]
fn a_bubble_that_would_leave_the_area_goes_to_the_opposite_side() {
    for side in SIDES {
        assert_eq!(side.opposite().opposite(), side);
        assert_ne!(side.opposite(), side);
    }
    assert_eq!(Side::Right.opposite(), Side::Left);
    assert_eq!(Side::Above.opposite(), Side::Below);
    // At the right edge: 368 + 6 + 80 is past 392, so its right edge is 6 px left of the icon.
    let (r, side) = place(SIZE, Rect::new(330.0, 100.0, 32.0, 32.0), Side::Right);
    assert_eq!((r, side), (Rect::new(244.0, 103.0, 80.0, 26.0), Side::Left));
    let (r, side) = place(SIZE, Rect::new(40.0, 100.0, 32.0, 32.0), Side::Left);
    assert_eq!((r, side), (Rect::new(78.0, 103.0, 80.0, 26.0), Side::Right));
    let (r, side) = place(SIZE, Rect::new(100.0, 260.0, 32.0, 32.0), Side::Below);
    assert_eq!((r, side), (Rect::new(76.0, 228.0, 80.0, 26.0), Side::Above));
    let (r, side) = place(SIZE, Rect::new(100.0, 10.0, 32.0, 32.0), Side::Above);
    assert_eq!((r, side), (Rect::new(76.0, 48.0, 80.0, 26.0), Side::Below));
    // A bubble that just fits stays: its far edge on the margin.
    let (r, side) = place(SIZE, Rect::new(274.0, 100.0, 32.0, 32.0), Side::Right);
    assert_eq!((r.right(), side), (392.0, Side::Right));
    let (_, side) = place(SIZE, Rect::new(274.5, 100.0, 32.0, 32.0), Side::Right);
    assert_eq!(side, Side::Left);
}

#[test]
fn a_bubble_slides_along_its_anchor_to_stay_inside_the_area() {
    // Beside an icon at the top and at the bottom: no longer centred, its edge on the margin.
    let (r, side) = place(SIZE, Rect::new(100.0, 4.0, 32.0, 32.0), Side::Right);
    assert_eq!((r.x, r.y, side), (138.0, 8.0, Side::Right));
    let (r, side) = place(SIZE, Rect::new(100.0, 280.0, 32.0, 16.0), Side::Left);
    assert_eq!((r.x, r.bottom(), side), (14.0, 292.0, Side::Left));
    // Under an icon at the left and at the right.
    let (r, side) = place(SIZE, Rect::new(10.0, 100.0, 20.0, 20.0), Side::Below);
    assert_eq!((r.x, r.y, side), (8.0, 126.0, Side::Below));
    let (r, side) = place(SIZE, Rect::new(380.0, 100.0, 16.0, 16.0), Side::Above);
    assert_eq!((r.right(), r.bottom(), side), (392.0, 94.0, Side::Above));
}

#[test]
fn a_bubble_with_room_on_neither_side_goes_where_there_is_more_and_covers_the_anchor() {
    // 300 wide beside an anchor in the middle: 172 px on each side. The asked side's order
    // decides a tie as a submenu's does, to the right, pushed in.
    let anchor = Rect::new(180.0, 100.0, 40.0, 32.0);
    let (r, side) = place((300.0, 26.0), anchor, Side::Right);
    assert_eq!(
        (r, side),
        (Rect::new(92.0, 103.0, 300.0, 26.0), Side::Right)
    );
    // More room on the left: it goes there, whichever side was asked, and stays inside.
    let anchor = Rect::new(280.0, 100.0, 40.0, 32.0);
    for asked in [Side::Right, Side::Left] {
        let (r, side) = place((300.0, 26.0), anchor, asked);
        assert_eq!((r.x, side), (8.0, Side::Left), "{asked:?}");
    }
    // The same on its side: 200 high, more room above.
    let anchor = Rect::new(100.0, 200.0, 32.0, 32.0);
    for asked in [Side::Above, Side::Below] {
        let (r, side) = place((80.0, 200.0), anchor, asked);
        assert_eq!((r.y, r.h, side), (8.0, 200.0, Side::Above), "{asked:?}");
    }
}

#[test]
fn an_anchor_partly_or_wholly_outside_the_area_still_gets_a_bubble_inside_it() {
    // Half off the left edge: the bubble is still a gap to its right.
    let (r, side) = place(SIZE, Rect::new(-20.0, 100.0, 32.0, 32.0), Side::Right);
    assert_eq!((r, side), (Rect::new(18.0, 103.0, 80.0, 26.0), Side::Right));
    // Half above the top: slid down to the margin.
    let (r, _) = place(SIZE, Rect::new(100.0, -20.0, 32.0, 32.0), Side::Right);
    assert_eq!((r.x, r.y), (138.0, 8.0));
    // Wholly outside, on every side of the area: pushed in at the nearest edge.
    let (r, _) = place(SIZE, Rect::new(-100.0, 100.0, 32.0, 32.0), Side::Right);
    assert_eq!((r.x, r.y), (8.0, 103.0));
    let (r, _) = place(SIZE, Rect::new(500.0, 100.0, 32.0, 32.0), Side::Right);
    assert_eq!((r.right(), r.y), (392.0, 103.0));
    let (r, _) = place(SIZE, Rect::new(100.0, -90.0, 32.0, 32.0), Side::Below);
    assert_eq!((r.x, r.y), (76.0, 8.0));
    let (r, _) = place(SIZE, Rect::new(900.0, 900.0, 32.0, 32.0), Side::Above);
    assert_eq!((r.right(), r.bottom()), (392.0, 292.0));
    // An anchor larger than the area, around all of it.
    for side in SIDES {
        let (r, _) = place(SIZE, Rect::new(-50.0, -50.0, 500.0, 400.0), side);
        assert!(inside(r, ROOM) && (r.w, r.h) == SIZE, "{side:?}");
    }
}

#[test]
fn a_bubble_larger_than_the_area_is_cut_to_the_room_inside_its_margins() {
    for side in SIDES {
        for size in [
            (1000.0, 1000.0),
            (f32::INFINITY, f32::INFINITY),
            (f32::MAX, 1e30),
        ] {
            assert_eq!(place(size, ICON, side).0, ROOM, "{side:?} {size:?}");
        }
        // Too wide only: as wide as the room, its own height, still level with the anchor.
        let (r, _) = place((1000.0, 26.0), ICON, side);
        assert_eq!((r.x, r.w, r.h), (8.0, 384.0, 26.0), "{side:?}");
    }
    assert_eq!(place((1000.0, 26.0), ICON, Side::Right).0.y, 103.0);
}

#[test]
fn nonsense_sizes_gaps_margins_anchors_and_areas_give_nothing_and_no_panic() {
    let (nan, inf) = (f32::NAN, f32::INFINITY);
    // A size that is not a number, or negative, is none: an empty bubble where it would start.
    for size in [(nan, nan), (-5.0, -5.0), (0.0, 0.0)] {
        let (r, side) = place(size, ICON, Side::Right);
        assert_eq!((r, side), (Rect::new(138.0, 116.0, 0.0, 0.0), Side::Right));
    }
    // A gap or a margin that is not a number, or negative, is none.
    for bad in [nan, inf, -inf, -3.0] {
        let b = beside(SIZE, ICON, AREA, Side::Right, bad, 8.0);
        assert_eq!(b.rect, Rect::new(132.0, 103.0, 80.0, 26.0), "gap {bad}");
        let b = beside((1000.0, 1000.0), ICON, AREA, Side::Right, 6.0, bad);
        assert_eq!(b.rect, AREA, "margin {bad}");
    }
    // An anchor of a negative size is a point.
    let (r, _) = place(SIZE, Rect::new(100.0, 100.0, -32.0, -32.0), Side::Right);
    assert_eq!((r.x, r.y), (106.0, 87.0));
    // An anchor or an area that is not of numbers, an area of a negative size and one with no
    // room inside its margins: nothing, on the side asked for.
    let anchors = [
        Rect::new(nan, 0.0, 10.0, 10.0),
        Rect::new(0.0, inf, 10.0, 10.0),
        Rect::new(0.0, 0.0, nan, -inf),
    ];
    let areas = [
        Rect::new(nan, 0.0, 400.0, 300.0),
        Rect::new(0.0, 0.0, inf, 300.0),
        Rect::new(0.0, 0.0, 400.0, nan),
        Rect::new(0.0, 0.0, -400.0, 300.0),
        Rect::new(0.0, 0.0, 16.0, 300.0),
        Rect::new(0.0, 0.0, 400.0, 12.0),
        Rect::default(),
    ];
    for side in SIDES {
        for anchor in anchors {
            let b = beside(SIZE, anchor, AREA, side, 6.0, 8.0);
            assert_eq!((b.rect, b.side), (Rect::default(), side), "{anchor:?}");
        }
        for area in areas {
            let b = beside(SIZE, ICON, area, side, 6.0, 8.0);
            assert_eq!((b.rect, b.side), (Rect::default(), side), "{area:?}");
        }
        // Everything at once, and the largest numbers there are.
        for v in [nan, inf, -inf, f32::MAX, f32::MIN, -1.0, 0.0] {
            let r = Rect::new(v, v, v, v);
            let b = beside((v, v), r, r, side, v, v);
            assert!(b.rect.w >= 0.0 && b.rect.h >= 0.0, "{v}");
            let b = beside((v, v), ICON, AREA, side, v, v);
            assert!(inside(b.rect, AREA), "{v}: {:?}", b.rect);
        }
    }
}

/// The rules written out the plain way for one axis: the start of a bubble `len` long on the
/// asked side of an anchor from `a0` to `a1` inside `lo..hi`, and whether it went to the low
/// side; `None` where it fits on neither side.
fn main_axis(len: f32, a0: f32, a1: f32, lo: f32, hi: f32, low_first: bool) -> Option<(f32, bool)> {
    let high = a1 + 6.0;
    let low = a0 - 6.0 - len;
    let high_fits = high >= lo && high + len <= hi;
    let low_fits = low >= lo && low + len <= hi;
    match (low_first, low_fits, high_fits) {
        (true, true, _) | (false, true, false) => Some((low, true)),
        (false, _, true) | (true, false, true) => Some((high, false)),
        _ => None,
    }
}

#[test]
fn random_bubbles_land_where_the_rules_written_out_plainly_put_them() {
    let mut seed = 0x2545_f491u32;
    let mut next = |span: f32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1u32 << 24) as f32 * span
    };
    let mut flipped = 0;
    let mut covered = 0;
    for _ in 0..4000 {
        let anchor = Rect::new(
            next(500.0) - 50.0,
            next(400.0) - 50.0,
            next(60.0),
            next(60.0),
        );
        let (w, h) = (next(260.0), next(200.0));
        for side in SIDES {
            let (r, went) = place((w, h), anchor, side);
            assert!(inside(r, ROOM), "{side:?} {anchor:?} {w}x{h}: {r:?}");
            assert_eq!((r.w, r.h), (w, h));
            let across = matches!(side, Side::Right | Side::Left);
            let (start, low, cross, want_cross) = if across {
                let centred = (anchor.cy() - h / 2.0).min(292.0 - h).max(8.0);
                let main = main_axis(w, anchor.x, anchor.right(), 8.0, 392.0, side == Side::Left);
                (main, Side::Left, r.y, centred)
            } else {
                let centred = (anchor.cx() - w / 2.0).min(392.0 - w).max(8.0);
                let main = main_axis(
                    h,
                    anchor.y,
                    anchor.bottom(),
                    8.0,
                    292.0,
                    side == Side::Above,
                );
                (main, Side::Above, r.x, centred)
            };
            assert_eq!(cross, want_cross, "{side:?} {anchor:?} {w}x{h}");
            assert!(went == side || went == side.opposite());
            match start {
                Some((at, went_low)) => {
                    assert_eq!(if across { r.x } else { r.y }, at, "{side:?} {anchor:?}");
                    assert_eq!(went == low, went_low, "{side:?} {anchor:?} {w}x{h}");
                    flipped += usize::from(went != side);
                }
                None => covered += 1,
            }
        }
    }
    assert!(
        flipped > 200 && covered > 200,
        "{flipped} flips, {covered} covers"
    );
}

#[test]
fn above_and_below_are_left_and_right_with_the_axes_exchanged() {
    let turn = |r: Rect| Rect::new(r.y, r.x, r.h, r.w);
    for anchor in [
        ICON,
        Rect::new(370.0, 4.0, 20.0, 40.0),
        Rect::new(-10.0, 150.0, 30.0, 12.0),
    ] {
        for (flat, upright) in [(Side::Right, Side::Below), (Side::Left, Side::Above)] {
            let a = beside((70.0, 30.0), anchor, AREA, flat, 5.0, 8.0);
            let b = beside((30.0, 70.0), turn(anchor), turn(AREA), upright, 5.0, 8.0);
            assert_eq!(turn(a.rect), b.rect, "{anchor:?} {flat:?}");
            assert_eq!(a.side == flat, b.side == upright);
        }
    }
}

// ---- the tooltip -------------------------------------------------------------------------

const WINDOW: Rect = Rect::new(0.0, 0.0, 520.0, 400.0);
/// An icon in a 48 px rail at the window's left.
const RAIL_ICON: Rect = Rect::new(8.0, 100.0, 32.0, 32.0);
const LONG: &str = "Copies the selected messages into the archive and leaves the originals \
                    where they are, so nothing is lost if the archive is removed later.";

fn measure<T>(f: impl FnOnce(&mut Painter<'_>) -> T) -> T {
    measure_at(1.0, f)
}

/// [`measure`] on a painter of `scale`. A font may space its letters by the size it is shaped
/// at (the macOS system font does), so a text's width in logical px can differ from one scale to
/// another: a tip to be compared with a drawing is laid out at that drawing's scale.
fn measure_at<T>(scale: f32, f: impl FnOnce(&mut Painter<'_>) -> T) -> T {
    f(&mut Painter::new(
        &mut Bitmap::new(1, 1),
        &mut Gfx::new(),
        scale,
    ))
}

fn image(pal: &Palette, scale: f32, paint: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
    let mut bmp = Bitmap::new((520.0 * scale) as u32, (400.0 * scale) as u32);
    bmp.clear(pal.page);
    paint(&mut Painter::new(&mut bmp, &mut Gfx::new(), scale));
    bmp
}

fn tip(p: &mut Painter<'_>, anchor: Rect, side: Side) -> WrappedTip {
    Bubble::tip_beside(p, "Inbox", anchor, WINDOW, 340.0, side, 6.0)
}

#[test]
fn a_rail_icons_tip_is_to_its_right_level_with_it_and_as_wide_as_the_old_tip() {
    measure(|p| {
        let old = Bubble::tip(p, "Inbox", RAIL_ICON, 520.0, 400.0).rect;
        let r = tip(p, RAIL_ICON, Side::Right).rect();
        assert_eq!(r, Rect::new(46.0, 103.0, old.w, 26.0));
        let r = tip(p, RAIL_ICON, Side::Below).rect();
        assert_eq!((r.y, r.w, r.h), (138.0, old.w, 26.0));
        // Centred under the icon it would cross the left margin: slid to it.
        assert_eq!(r.x, 8.0);
        let mid = Rect::new(200.0, 100.0, 32.0, 32.0);
        let r = tip(p, mid, Side::Above).rect();
        assert_eq!((r.x, r.bottom()), ((216.0 - old.w / 2.0).round(), 94.0));
        let r = tip(p, mid, Side::Left).rect();
        assert_eq!((r.right(), r.y), (194.0, 103.0));
    });
}

#[test]
fn a_tip_at_the_windows_right_edge_goes_to_the_left_of_its_icon() {
    measure(|p| {
        let icon = Rect::new(480.0, 100.0, 32.0, 32.0);
        let r = tip(p, icon, Side::Right).rect();
        assert_eq!((r.right(), r.y), (474.0, 103.0));
        // At the bottom right corner: to the left, and slid up to the margin.
        let icon = Rect::new(480.0, 380.0, 32.0, 16.0);
        let r = tip(p, icon, Side::Right).rect();
        assert_eq!((r.right(), r.bottom()), (474.0, 392.0));
    });
}

#[test]
fn one_line_beside_draws_the_frame_and_text_of_the_old_tip_at_that_place() {
    for pal in [&LIGHT, &DARK, &HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
        for scale in [1.0, 1.5] {
            for side in SIDES {
                let anchor = Rect::new(200.3, 150.7, 31.4, 24.0);
                let (rect, wrapped) = measure_at(scale, |p| {
                    let t = tip(p, anchor, side);
                    (t.rect(), t.wrapped)
                });
                // One line of the old tip's height: `WrappedTip::draw` hands it to
                // `Bubble::draw`, the old tip's own drawing.
                assert_eq!((wrapped, rect.h), (false, 26.0), "{side:?} at {scale}");
                let old = image(pal, scale, |p| {
                    Bubble {
                        kind: Kind::Tip,
                        rect,
                        text: "Inbox".to_string(),
                    }
                    .draw(p, pal)
                });
                let new = image(pal, scale, |p| tip(p, anchor, side).draw(p, pal));
                assert!(old.pixels == new.pixels, "{side:?} at {scale}");
                let blank = image(pal, scale, |_| ());
                assert!(new.pixels != blank.pixels);
                let gone = image(pal, scale, |p| {
                    tip(p, anchor, side).draw_presence(p, pal, 0.0)
                });
                assert!(gone.pixels == blank.pixels);
                let there = image(pal, scale, |p| {
                    tip(p, anchor, side).draw_presence(p, pal, 1.0)
                });
                assert!(there.pixels == new.pixels);
            }
        }
    }
}

#[test]
fn a_tips_edges_are_whole_pixels_inside_the_areas_margin_wherever_the_anchor_is() {
    measure(|p| {
        let area = Rect::new(100.5, 50.25, 300.0, 200.0);
        let mut seed = 77u32;
        let mut next = |span: f32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * span
        };
        for i in 0..200 {
            let anchor = Rect::new(next(420.0) + 40.0, next(320.0), next(40.0), next(40.0));
            let text = if i % 3 == 0 { LONG } else { "Inbox" };
            for side in SIDES {
                let t = Bubble::tip_beside(p, text, anchor, area, 180.0, side, next(12.0));
                let r = t.rect();
                for v in [r.x, r.y, r.w, r.h] {
                    assert_eq!(v, v.round(), "{r:?}");
                }
                assert!(r.w > 0.0 && r.w <= 180.0 && r.h >= 26.0);
                assert!(
                    r.x >= 108.5 && r.y >= 58.25 && r.right() <= 392.5 && r.bottom() <= 242.25,
                    "{side:?} {anchor:?}: {r:?}"
                );
            }
        }
    });
}

#[test]
fn long_text_wraps_and_stays_centred_on_its_anchor() {
    measure(|p| {
        let t = Bubble::tip_beside(p, LONG, RAIL_ICON, WINDOW, 200.0, Side::Right, 6.0);
        let r = t.rect();
        let wrapped = Bubble::tip_wrapped(p, LONG, RAIL_ICON, 520.0, 400.0, 200.0).rect();
        assert_eq!((r.w, r.h), (wrapped.w, wrapped.h));
        assert!(r.w <= 200.0 && r.h > 26.0);
        assert_eq!((r.x, r.y), (46.0, (116.0 - r.h / 2.0).round()));
    });
    // It draws its text as the wrapped tip below the anchor does, moved to its own place.
    let (beside, under) = measure(|p| {
        (
            Bubble::tip_beside(p, LONG, RAIL_ICON, WINDOW, 200.0, Side::Right, 6.0).rect(),
            Bubble::tip_wrapped(p, LONG, RAIL_ICON, 520.0, 400.0, 200.0).rect(),
        )
    });
    let a = image(&LIGHT, 1.0, |p| {
        Bubble::tip_beside(p, LONG, RAIL_ICON, WINDOW, 200.0, Side::Right, 6.0).draw(p, &LIGHT)
    });
    let b = image(&LIGHT, 1.0, |p| {
        Bubble::tip_wrapped(p, LONG, RAIL_ICON, 520.0, 400.0, 200.0).draw(p, &LIGHT)
    });
    let at = |bmp: &Bitmap, x: f32, y: f32| {
        let o = (y as usize * bmp.width as usize + x as usize) * 4;
        [bmp.pixels[o], bmp.pixels[o + 1], bmp.pixels[o + 2]]
    };
    for dy in 0..beside.h as usize {
        for dx in 0..beside.w as usize {
            let (dx, dy) = (dx as f32, dy as f32);
            assert_eq!(
                at(&a, beside.x + dx, beside.y + dy),
                at(&b, under.x + dx, under.y + dy),
                "at {dx}, {dy}"
            );
        }
    }
}

#[test]
fn a_tip_given_nonsense_is_empty_draws_nothing_and_does_not_panic() {
    let (nan, inf) = (f32::NAN, f32::INFINITY);
    let blank = image(&LIGHT, 1.0, |_| ());
    let empty = |anchor: Rect, area: Rect, max_width: f32, why: &str| {
        let got = image(&LIGHT, 1.0, |p| {
            for side in SIDES {
                let t = Bubble::tip_beside(p, "Inbox", anchor, area, max_width, side, 6.0);
                assert_eq!(t.rect(), Rect::default(), "{why}");
                assert_eq!(t.bounds(), Rect::default(), "{why}");
                assert_eq!(t.presence_bounds(), Rect::default(), "{why}");
                t.draw(p, &LIGHT);
                t.draw_presence(p, &LIGHT, 0.5);
            }
        });
        assert!(got.pixels == blank.pixels, "{why}");
    };
    empty(Rect::new(nan, 0.0, 10.0, 10.0), WINDOW, 340.0, "anchor");
    empty(Rect::new(0.0, 0.0, 10.0, inf), WINDOW, 340.0, "anchor size");
    empty(RAIL_ICON, Rect::new(nan, 0.0, 520.0, 400.0), 340.0, "area");
    empty(RAIL_ICON, Rect::new(0.0, 0.0, inf, 400.0), 340.0, "wide");
    empty(RAIL_ICON, Rect::new(0.0, 0.0, 520.0, -400.0), 340.0, "tall");
    empty(RAIL_ICON, Rect::new(0.0, 0.0, 2e9, 400.0), 340.0, "huge");
    empty(RAIL_ICON, Rect::new(-2e9, 0.0, 520.0, 400.0), 340.0, "far");
    empty(RAIL_ICON, Rect::new(0.0, 0.0, 30.0, 400.0), 340.0, "narrow");
    empty(RAIL_ICON, Rect::new(0.0, 0.0, 520.0, 20.0), 340.0, "short");
    empty(RAIL_ICON, Rect::default(), 340.0, "no area");
    for bad in [nan, inf, -inf, -1.0, 0.0, 18.0] {
        empty(RAIL_ICON, WINDOW, bad, "width limit");
    }
    measure(|p| {
        // A gap that is not a number, or negative, is none; an empty text is a small tip.
        for bad in [nan, inf, -inf, -4.0] {
            let t = Bubble::tip_beside(p, "Inbox", RAIL_ICON, WINDOW, 340.0, Side::Right, bad);
            assert_eq!((t.rect().x, t.rect().y), (40.0, 103.0), "{bad}");
        }
        let t = Bubble::tip_beside(p, "", RAIL_ICON, WINDOW, 340.0, Side::Right, 6.0);
        assert_eq!(t.rect(), Rect::new(46.0, 103.0, 18.0, 26.0));
        // A huge gap: no room on either side, so over the anchor, inside the window.
        let t = Bubble::tip_beside(p, "Inbox", RAIL_ICON, WINDOW, 340.0, Side::Right, 1e30);
        let r = t.rect();
        assert!(r.x >= 8.0 && r.right() <= 512.0 && r.y == 103.0, "{r:?}");
    });
}

#[test]
#[ignore = "writes a picture to look at"]
fn tip_beside_specimen() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    for (pal, theme) in [(&LIGHT, "light"), (&DARK, "dark")] {
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            let picture = image(pal, scale, |p| {
                // A 48 px rail at the left, and icons at the other edges and in the middle.
                p.fill(Rect::new(0.0, 0.0, 48.0, 400.0), pal.pane);
                let icons = [
                    (Rect::new(8.0, 20.0, 32.0, 32.0), Side::Right, "Inbox"),
                    (Rect::new(8.0, 190.0, 32.0, 32.0), Side::Right, LONG),
                    (Rect::new(8.0, 364.0, 32.0, 32.0), Side::Right, "Settings"),
                    (
                        Rect::new(480.0, 20.0, 32.0, 32.0),
                        Side::Right,
                        "Flipped left",
                    ),
                    (Rect::new(250.0, 60.0, 32.0, 32.0), Side::Above, "Above"),
                    (Rect::new(250.0, 300.0, 32.0, 32.0), Side::Below, "Below"),
                    (Rect::new(400.0, 190.0, 32.0, 32.0), Side::Left, "Left"),
                ];
                for (icon, side, text) in icons {
                    p.rbox(icon, 4.0, pal.hover);
                    p.icon(crate::glyph::FOLDER, 20.0, icon.cx(), icon.cy(), pal.text);
                    Bubble::tip_beside(p, text, icon, WINDOW, 220.0, side, 6.0).draw(p, pal);
                }
            });
            picture
                .write_png(&out.join(format!("tip-beside-{theme}{suffix}.png")))
                .unwrap();
        }
    }
}

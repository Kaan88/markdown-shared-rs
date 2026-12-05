//! The stacked bar by pixels and by numbers: where the parts go at several scales, the least
//! width, the ends, the track, the hatch, high contrast, the legend and its wrapping. No test
//! depends on the width of a font's glyphs: text widths are measured with the painter that draws.
//!
//! The sheet: `cargo test --release -p mdshared-ui stackbar_sheet -- --ignored` writes
//! `stackbar_{light,dark,hc-light,hc-dark}_{100,150}.png` to `STACKBAR_SPECIMEN_DIR`, or to
//! `target/specimen/` when it is not set.

use super::*;
use crate::controls::tests::{PALETTES, pixel};
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const SAFE: Rgb = [20, 150, 60];
const LIKELY: Rgb = [200, 120, 0];
const WEAK: Rgb = [210, 40, 40];
const PROT: Rgb = [90, 90, 200];
const SCALES: [f32; 3] = [1.0, 1.25, 1.5];

fn canvas(w: u32, h: u32, scale: f32, pal: &Palette, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new(
        (w as f32 * scale).ceil() as u32,
        (h as f32 * scale).ceil() as u32,
    );
    bmp.clear(pal.page);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        draw(&mut p);
    }
    bmp
}

fn dev(v: f32, scale: f32) -> usize {
    (v * scale).round() as usize
}

fn px(bmp: &Bitmap, x: f32, y: f32, scale: f32) -> Rgb {
    pixel(bmp, dev(x, scale), dev(y, scale))
}

fn near(a: Rgb, b: Rgb) -> bool {
    a.iter().zip(b).all(|(&x, y)| x.abs_diff(y) <= 12)
}

fn bands() -> [Part<'static>; 4] {
    [
        Part::new(60.0, SAFE, "Safe", "6 GB"),
        Part::new(25.0, LIKELY, "Likely", "2.5 GB"),
        Part::new(10.0, WEAK, "Weak", "1 GB").hatched(),
        Part::new(5.0, PROT, "Protected", "0.5 GB"),
    ]
}

fn live(rects: &[Option<Rect>]) -> Vec<Rect> {
    rects.iter().flatten().copied().collect()
}

#[test]
fn a_part_of_zero_weight_has_no_rectangle_and_is_drawn_as_if_it_were_not_there() {
    let [a, _, _, b] = bands();
    let zero = Part::new(0.0, WEAK, "Zero", "0 B");
    let r = Rect::new(10.0, 10.0, 120.0, 8.0);
    let rects = bar_rects(r, &[a, zero, b], 1.0);
    assert!(rects[0].is_some() && rects[1].is_none() && rects[2].is_some());
    for pal in &PALETTES {
        let with = canvas(150, 40, 1.0, pal, |p| draw(p, pal, r, &[a, zero, b], false));
        let without = canvas(150, 40, 1.0, pal, |p| draw(p, pal, r, &[a, b], false));
        assert_eq!(with.pixels, without.pixels);
    }
    assert_eq!(
        bar_rects(r, &[a, zero, b], 1.0)[0],
        bar_rects(r, &[a, b], 1.0)[0]
    );
}

#[test]
fn a_part_of_zero_weight_keeps_its_place_in_the_legend_and_the_name() {
    let [a, _, _, b] = bands();
    let zero = Part::new(0.0, WEAK, "Zero", "0 B");
    let parts = [a, zero, b];
    let pal = &LIGHT;
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(600, 40);
    bmp.clear(pal.page);
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let lg = legend(&mut p, Rect::new(10.0, 10.0, 580.0, 0.0), None, &parts);
    assert_eq!(lg.items.len(), 3);
    let item = lg.items[1];
    assert!(item.w > 0.0);
    draw_legend(&mut p, pal, &lg, None, &parts, false);
    let text_x0 = (item.x + MARKER + MARKER_GAP) as usize;
    let differs = (text_x0..(item.right() as usize))
        .flat_map(|x| (item.y as usize..item.bottom() as usize).map(move |y| (x, y)))
        .any(|(x, y)| pixel(&bmp, x, y) != pal.page);
    assert!(differs, "the zero part's label and value are drawn");
    let name = describe(Some("Scan"), &parts);
    assert!(name.contains("Zero 0 B"), "{name}");
}

#[test]
fn every_live_part_is_seen_and_the_parts_tile_the_bar_at_three_scales() {
    let weights = [1e6, 1e-4, 1e6, 1e-4];
    let fills: [Rgb; 4] = [SAFE, LIKELY, WEAK, PROT];
    let parts: Vec<Part> = (0..4)
        .map(|i| Part::new(weights[i], fills[i], "", ""))
        .collect();
    let pal = &LIGHT;
    for scale in SCALES {
        for w in [40.5, 41.0, 60.0, 120.0, 320.0] {
            let r = Rect::new(4.0, 6.0, w, 8.0);
            let rects = live(&bar_rects(r, &parts, scale));
            assert_eq!(rects.len(), 4);
            let eps = 1e-3;
            assert!((rects[0].x - r.x).abs() < eps, "{scale} {w}");
            assert!(
                (rects[3].right() - r.right()).abs() < 2.0 / scale + eps,
                "{scale} {w}"
            );
            for pair in rects.windows(2) {
                let gap = (pair[1].x - pair[0].right()) * scale;
                assert!(
                    gap > 0.99 && gap < (GAP * scale).ceil() + 1.01,
                    "gap {gap} at {scale}"
                );
            }
            for rect in &rects {
                let device = (rect.w * scale).round();
                assert!(device >= 1.0, "{scale} {w}: {rect:?}");
                assert!(
                    rect.w + eps >= MIN_PART - 1.0 / scale,
                    "{scale} {w}: {rect:?}"
                );
            }
            let bmp = canvas(340, 30, scale, pal, |p| draw(p, pal, r, &parts, false));
            for (rect, fill) in rects.iter().zip(fills) {
                let (cx, cy) = (rect.x + rect.w / 2.0, r.y + r.h / 2.0);
                let got = px(&bmp, cx, cy, scale);
                // A part inside a round end is a pixel or so short of the full colour.
                assert!(near(got, fill), "{scale} {w} {rect:?}: {got:?}");
            }
        }
    }
}

#[test]
fn the_last_part_ends_at_the_bars_end_to_within_a_device_pixel() {
    for scale in SCALES {
        for w in [41.0, 77.7, 200.0] {
            let r = Rect::new(3.3, 0.0, w, 8.0);
            let rects = live(&bar_rects(r, &bands(), scale));
            let last = rects.last().unwrap();
            assert!((last.right() - r.right()).abs() <= 1.0 / scale + 1e-3);
        }
    }
}

#[test]
fn widths_follow_the_weights_to_within_a_device_pixel_when_no_part_is_held_at_its_least() {
    for scale in SCALES {
        for w in [120.0, 320.0, 333.3] {
            let parts: Vec<Part> = [30.0, 20.0, 10.0, 25.0]
                .iter()
                .map(|&v| Part::new(v, SAFE, "", ""))
                .collect();
            let r = Rect::new(0.0, 0.0, w, 8.0);
            let rects = live(&bar_rects(r, &parts, scale));
            let room = w - GAP * 3.0;
            let sum: f32 = parts.iter().map(|p| p.weight).sum();
            for (rect, part) in rects.iter().zip(&parts) {
                let plain = room * part.weight / sum;
                assert!((rect.w - plain).abs() <= 1.01 / scale + 1e-3, "{scale} {w}");
            }
        }
    }
}

#[test]
fn a_tiny_part_takes_the_least_width_from_the_others_and_the_total_stays_the_bar() {
    let parts = [
        Part::new(1e6, SAFE, "", ""),
        Part::new(1e-4, LIKELY, "", ""),
    ];
    let r = Rect::new(0.0, 0.0, 100.0, 8.0);
    let rects = live(&bar_rects(r, &parts, 1.0));
    assert_eq!(rects[1].w, MIN_PART);
    assert_eq!(rects[0].w, 100.0 - MIN_PART - GAP);
    assert_eq!(rects[1].right(), 100.0);
}

#[test]
fn more_parts_than_fit_at_the_least_width_are_cut_off_by_the_bars_end() {
    let parts: Vec<Part> = (0..12).map(|_| Part::new(1.0, SAFE, "", "")).collect();
    let r = Rect::new(0.0, 0.0, 40.0, 8.0);
    let rects = bar_rects(r, &parts, 1.0);
    assert_eq!(rects.len(), 12);
    for rect in rects.iter().flatten() {
        assert!(rect.x >= 0.0 && rect.right() <= 40.0, "{rect:?}");
    }
    let eight: Vec<Part> = parts[..8].to_vec();
    let fits = live(&bar_rects(Rect::new(0.0, 0.0, 40.0, 8.0), &eight, 1.0));
    assert!(fits.iter().all(|c| c.w >= MIN_PART));
    assert_eq!(fits[7].right(), 40.0);
}

#[test]
fn weights_that_are_not_numbers_negative_zero_or_huge_give_no_rectangle_or_a_sound_one() {
    let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0, -0.0];
    let r = Rect::new(0.0, 0.0, 100.0, 8.0);
    for w in bad {
        let parts = [Part::new(w, SAFE, "", ""), Part::new(1.0, LIKELY, "", "")];
        let rects = bar_rects(r, &parts, 1.0);
        assert_eq!(rects[0], None, "{w}");
        assert_eq!(
            (rects[1].unwrap().x, rects[1].unwrap().right()),
            (0.0, 100.0)
        );
    }
    let huge = [
        Part::new(f32::MAX, SAFE, "", ""),
        Part::new(f32::MAX, LIKELY, "", ""),
        Part::new(f32::MIN_POSITIVE, WEAK, "", ""),
    ];
    let rects = live(&bar_rects(r, &huge, 1.0));
    assert_eq!(rects.len(), 3);
    assert!((rects[0].w - rects[1].w).abs() <= 1.0);
    assert_eq!(rects[2].w, MIN_PART);
    assert_eq!(rects[2].right(), 100.0);
    for scale in [f32::NAN, 0.0, -2.0, f32::INFINITY] {
        let rects = live(&bar_rects(r, &huge, scale));
        assert_eq!(rects.len(), 3);
    }
}

#[test]
fn an_empty_list_a_list_of_zeros_and_a_rectangle_that_is_not_sane_have_no_rectangles() {
    let r = Rect::new(0.0, 0.0, 100.0, 8.0);
    assert!(bar_rects(r, &[], 1.0).is_empty());
    let zeros = [
        Part::new(0.0, SAFE, "", ""),
        Part::new(f32::NAN, SAFE, "", ""),
    ];
    assert_eq!(bar_rects(r, &zeros, 1.0), vec![None, None]);
    let one = [Part::new(1.0, SAFE, "", "")];
    for bad in [
        Rect::new(0.0, 0.0, 0.0, 8.0),
        Rect::new(0.0, 0.0, 100.0, -1.0),
        Rect::new(f32::NAN, 0.0, 100.0, 8.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 8.0),
    ] {
        assert_eq!(bar_rects(bad, &one, 1.0), vec![None]);
    }
}

#[test]
fn nothing_to_show_draws_the_track_alone_and_a_rectangle_that_is_not_sane_draws_nothing() {
    let r = Rect::new(10.0, 10.0, 100.0, 8.0);
    for pal in [&LIGHT, &DARK] {
        let track = mix(pal.line, pal.text, 0.18);
        for parts in [vec![], vec![Part::new(0.0, SAFE, "", "")]] {
            let bmp = canvas(130, 30, 1.0, pal, |p| draw(p, pal, r, &parts, false));
            assert_eq!(pixel(&bmp, 60, 14), track);
            assert_eq!(pixel(&bmp, 10, 10), pal.page, "the corner is round");
        }
        let blank = canvas(130, 30, 1.0, pal, |_| {});
        for bad in [
            Rect::new(10.0, 10.0, f32::NAN, 8.0),
            Rect::new(10.0, 10.0, 0.0, 8.0),
            Rect::new(10.0, 10.0, 100.0, -8.0),
        ] {
            let bmp = canvas(130, 30, 1.0, pal, |p| draw(p, pal, bad, &bands(), true));
            assert_eq!(bmp.pixels, blank.pixels);
        }
    }
}

#[test]
fn the_bars_outer_ends_are_round_and_the_edges_between_parts_are_square() {
    let r = Rect::new(10.0, 10.0, 100.0, 8.0);
    let parts = [Part::new(1.0, SAFE, "", ""), Part::new(1.0, LIKELY, "", "")];
    let rects = live(&bar_rects(r, &parts, 1.0));
    let pal = &LIGHT;
    let bmp = canvas(130, 30, 1.0, pal, |p| draw(p, pal, r, &parts, false));
    assert_eq!(pixel(&bmp, 10, 10), pal.page);
    assert_eq!(pixel(&bmp, 109, 17), pal.page);
    let a_right = rects[0].right() as usize;
    let b_left = rects[1].x as usize;
    for y in [10, 17] {
        assert_eq!(
            pixel(&bmp, a_right - 1, y),
            SAFE,
            "square top and bottom, row {y}"
        );
        assert_eq!(pixel(&bmp, b_left, y), LIKELY);
    }
    let track = mix(pal.line, pal.text, 0.18);
    assert_eq!(pixel(&bmp, a_right, 14), track, "the gap shows the track");
}

#[test]
fn a_four_dip_bar_has_that_height_in_its_pixels_and_part_rects_at_three_scales() {
    let r = Rect::new(10.0, 10.0, 60.0, 8.0);
    let parts = [Part::new(1.0, SAFE, "Safe", "")];
    const fn compact(look: StackLook) -> StackLook {
        look.height(4.0)
    }
    let look = compact(StackLook::default());
    for scale in [1.0, 1.5, 2.0] {
        let bmp = canvas(160, 60, scale, &LIGHT, |p| {
            draw_with(p, &LIGHT, r, &parts, &look)
        });
        let y = dev(r.y, scale);
        let x = dev(r.cx(), scale);
        let filled: Vec<_> = (y - 1..dev(r.bottom(), scale) + 1)
            .filter(|&row| pixel(&bmp, x, row) == SAFE)
            .collect();
        assert_eq!(filled, (y..y + dev(4.0, scale)).collect::<Vec<_>>());
        assert_eq!(
            bar_rects_with_look(r, &parts, scale, &look),
            vec![Some(Rect::new(10.0, 10.0, 60.0, 4.0))]
        );
    }
}

#[test]
fn a_height_override_cannot_draw_past_the_supplied_rectangle() {
    let r = Rect::new(10.0, 10.0, 60.0, 8.0);
    let parts = [Part::new(1.0, SAFE, "Safe", "")];
    let look = StackLook::default().height(12.0);
    for scale in [1.0, 1.5, 2.0] {
        let actual = canvas(160, 60, scale, &LIGHT, |p| {
            draw_with(p, &LIGHT, r, &parts, &look)
        });
        let expected = canvas(160, 60, scale, &LIGHT, |p| {
            draw(p, &LIGHT, r, &parts, false)
        });
        assert_eq!(actual.pixels, expected.pixels);
        assert_eq!(
            bar_rects_with_look(r, &parts, scale, &look),
            bar_rects(r, &parts, scale)
        );
    }
}

#[test]
fn a_height_override_still_draws_nothing_for_an_invalid_rectangle() {
    let parts = [Part::new(1.0, SAFE, "Safe", "")];
    let look = StackLook::default().height(4.0);
    let blank = canvas(160, 60, 1.5, &LIGHT, |_| {});
    for h in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let r = Rect::new(10.0, 10.0, 60.0, h);
        let actual = canvas(160, 60, 1.5, &LIGHT, |p| {
            draw_with(p, &LIGHT, r, &parts, &look)
        });
        assert_eq!(actual.pixels, blank.pixels, "height {h}");
        assert_eq!(bar_rects_with_look(r, &parts, 1.5, &look), vec![None]);
    }
}

#[test]
fn the_default_bar_draws_the_original_pill_at_the_supplied_height() {
    let parts = [Part::new(1.0, SAFE, "Safe", "")];
    for scale in [1.0, 1.5, 2.0] {
        for h in [8.0, 12.0] {
            let rect = Rect::new(10.0, 10.0, 60.0, h);
            let expected = canvas(160, 60, scale, &LIGHT, |p| {
                p.rbox(rect, h / 2.0, mix(LIGHT.line, LIGHT.text, 0.18));
                let clip = p.clip(rect);
                p.rbox(rect, h / 2.0, SAFE);
                p.restore(clip);
            });
            let render = |look| {
                canvas(160, 60, scale, &LIGHT, |p| {
                    draw_with(p, &LIGHT, rect, &parts, &look);
                })
            };
            assert_eq!(render(StackLook::default()).pixels, expected.pixels);
            let plain = canvas(160, 60, scale, &LIGHT, |p| {
                draw(p, &LIGHT, rect, &parts, false)
            });
            assert_eq!(plain.pixels, expected.pixels);
            for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY] {
                assert_eq!(
                    render(StackLook::default().height(4.0).height(invalid)).pixels,
                    expected.pixels
                );
            }
        }
    }
}

#[test]
fn a_single_part_fills_the_bar_with_round_ends() {
    let r = Rect::new(10.0, 10.0, 60.0, 8.0);
    let one = [Part::new(5.0, SAFE, "", "")];
    let pal = &DARK;
    let bmp = canvas(80, 30, 1.0, pal, |p| draw(p, pal, r, &one, false));
    assert_eq!(pixel(&bmp, 40, 14), SAFE);
    assert_eq!(pixel(&bmp, 10, 10), pal.page);
    assert_eq!(pixel(&bmp, 69, 10), pal.page);
    assert!(near(pixel(&bmp, 10, 14), SAFE));
    assert!(near(pixel(&bmp, 69, 14), SAFE));
}

#[test]
fn the_track_is_the_quiet_track_unless_the_caller_gives_one_and_the_page_under_high_contrast() {
    let r = Rect::new(10.0, 10.0, 100.0, 8.0);
    let parts = [Part::new(1.0, SAFE, "", ""), Part::new(1.0, LIKELY, "", "")];
    let gap_x = live(&bar_rects(r, &parts, 1.0))[0].right() as usize;
    for pal in [&LIGHT, &DARK] {
        let bmp = canvas(130, 30, 1.0, pal, |p| draw(p, pal, r, &parts, false));
        assert_eq!(pixel(&bmp, gap_x, 14), mix(pal.line, pal.text, 0.18));
        let own = canvas(130, 30, 1.0, pal, |p| {
            draw_with(p, pal, r, &parts, &StackLook::default().track(pal.hover));
        });
        assert_eq!(pixel(&own, gap_x, 14), pal.hover);
        assert_eq!(pixel(&own, 11, 10 + 3), SAFE);
        let hc = canvas(130, 30, 1.0, pal, |p| {
            draw_with(
                p,
                pal,
                r,
                &parts,
                &StackLook::default().track(pal.hover).high_contrast(true),
            );
        });
        assert_eq!(pixel(&hc, gap_x, 14), pal.page);
    }
    for pal in [&HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
        let bmp = canvas(130, 30, 1.0, pal, |p| {
            draw_with(p, pal, r, &parts, &StackLook::default().track(pal.hover));
        });
        assert_eq!(pixel(&bmp, gap_x, 14), pal.page, "recognised by identity");
    }
}

#[test]
fn a_bar_that_stands_for_more_than_its_parts_leaves_the_rest_as_bare_track() {
    let r = Rect::new(10.0, 10.0, 200.0, 8.0);
    let parts = [
        Part::new(22.0, SAFE, "", ""),
        Part::new(4.0, LIKELY, "", ""),
    ];
    let rects = live(&bar_rects_with(r, &parts, 1.0, Some(100.0)));
    assert!((rects[1].right() - (r.x + 200.0 * 0.26)).abs() <= 1.0);
    let pal = &LIGHT;
    let bmp = canvas(230, 30, 1.0, pal, |p| {
        draw_with(p, pal, r, &parts, &StackLook::default().whole(100.0));
    });
    let track = mix(pal.line, pal.text, 0.18);
    assert_eq!(pixel(&bmp, 150, 14), track);
    assert_eq!(pixel(&bmp, 208, 14), track);
    assert_eq!(pixel(&bmp, 11, 14), SAFE);
    // The last part's right end is square: the bar does not end there.
    let end = rects[1].right() as usize;
    assert_eq!(pixel(&bmp, end - 1, 10), LIKELY);
    for whole in [
        Some(f32::NAN),
        Some(-3.0),
        Some(0.0),
        Some(10.0),
        Some(f32::INFINITY),
        None,
    ] {
        let rects = live(&bar_rects_with(r, &parts, 1.0, whole));
        assert_eq!(rects[1].right(), r.right(), "{whole:?}");
    }
}

#[test]
fn a_hatched_part_shows_its_ink_and_the_track_inside_its_rectangle() {
    let r = Rect::new(10.0, 10.0, 200.0, 8.0);
    for scale in SCALES {
        for pal in [&LIGHT, &DARK] {
            let parts = bands();
            let rects = live(&bar_rects(r, &parts, scale));
            let weak = rects[2];
            let bmp = canvas(240, 40, scale, pal, |p| draw(p, pal, r, &parts, false));
            let track = mix(pal.line, pal.text, 0.18);
            let (x0, x1) = (dev(weak.x, scale) + 2, dev(weak.right(), scale) - 2);
            let (y0, y1) = (dev(r.y, scale) + 3, dev(r.bottom(), scale) - 3);
            let inside: Vec<Rgb> = (y0..y1)
                .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                .map(|(x, y)| pixel(&bmp, x, y))
                .collect();
            assert!(
                inside.contains(&WEAK),
                "{scale}: stripes in the part's colour"
            );
            assert!(
                inside.contains(&track),
                "{scale}: the track between the stripes"
            );
        }
    }
}

#[test]
fn under_high_contrast_every_part_has_an_edge_in_the_text_colour_and_the_stripes_are_text() {
    let r = Rect::new(10.0, 10.0, 200.0, 8.0);
    let flagged = [
        (&LIGHT, true),
        (&DARK, true),
        (&HIGH_CONTRAST_LIGHT, false),
        (&HIGH_CONTRAST_DARK, false),
    ];
    for (pal, flag) in flagged {
        for scale in SCALES {
            let parts = bands();
            let rects = live(&bar_rects(r, &parts, scale));
            let bmp = canvas(240, 40, scale, pal, |p| draw(p, pal, r, &parts, flag));
            let mid = dev(r.y + r.h / 2.0, scale);
            for (i, rect) in rects.iter().enumerate() {
                let (x0, x1) = (dev(rect.x, scale), dev(rect.right(), scale));
                if i < 3 {
                    let xm = (x0 + x1) / 2;
                    assert_eq!(pixel(&bmp, xm, dev(r.y, scale)), pal.text, "top edge {i}");
                    assert_eq!(pixel(&bmp, xm, dev(r.bottom(), scale) - 1), pal.text);
                    assert_eq!(pixel(&bmp, x1 - 1, mid), pal.text, "right edge {i}");
                }
                if i > 0 {
                    assert_eq!(pixel(&bmp, x0, mid), pal.text, "left edge {i}");
                }
            }
            let gap_x = dev(rects[0].right(), scale);
            assert_eq!(pixel(&bmp, gap_x, mid), pal.page);
            let weak = rects[2];
            let (x0, x1) = (dev(weak.x, scale) + 2, dev(weak.right(), scale) - 2);
            let inside: Vec<Rgb> = (dev(r.y, scale) + 2..dev(r.bottom(), scale) - 2)
                .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                .map(|(x, y)| pixel(&bmp, x, y))
                .collect();
            assert!(inside.contains(&pal.text) && inside.contains(&pal.page));
            assert!(
                !inside.contains(&WEAK),
                "the stripes are not the part's colour"
            );
        }
    }
}

#[test]
fn without_high_contrast_parts_have_no_edge() {
    let r = Rect::new(10.0, 10.0, 100.0, 8.0);
    let parts = [Part::new(1.0, SAFE, "", ""), Part::new(1.0, LIKELY, "", "")];
    let rects = live(&bar_rects(r, &parts, 1.0));
    let bmp = canvas(130, 30, 1.0, &LIGHT, |p| draw(p, &LIGHT, r, &parts, false));
    assert_eq!(pixel(&bmp, rects[1].x as usize, 14), LIKELY);
    assert_eq!(pixel(&bmp, rects[0].x as usize + 1, 14), SAFE);
}

#[test]
fn under_high_contrast_a_bar_with_a_remainder_is_enclosed_in_a_text_outline_at_three_to_one() {
    let r = Rect::new(10.0, 10.0, 200.0, 8.0);
    let parts = [
        Part::new(22.0, SAFE, "", ""),
        Part::new(4.0, LIKELY, "", ""),
    ];
    let ratio = |a: Rgb, b: Rgb| {
        let l = |c: Rgb| {
            let f = |v: u8| {
                let v = f64::from(v) / 255.0;
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
        };
        let (x, y) = (l(a), l(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    };
    for (pal, flag) in [
        (&HIGH_CONTRAST_LIGHT, false),
        (&HIGH_CONTRAST_DARK, false),
        (&LIGHT, true),
        (&DARK, true),
    ] {
        assert!(ratio(pal.text, pal.page) >= 3.0);
        let look = StackLook::default().high_contrast(flag).whole(100.0);
        let bmp = canvas(230, 30, 1.0, pal, |p| draw_with(p, pal, r, &parts, &look));
        // Far end of the whole bar: the top and bottom rows and the right end are the outline.
        assert_eq!(pixel(&bmp, 200, 10), pal.text, "top edge, remainder");
        assert_eq!(pixel(&bmp, 200, 17), pal.text, "bottom edge, remainder");
        assert!(near(pixel(&bmp, 209, 14), pal.text), "right end");
        assert_eq!(
            pixel(&bmp, 200, 14),
            pal.page,
            "the remainder itself stays the page"
        );
        // Without a remainder (whole not above the parts) there is no outline there.
        let full = StackLook::default().high_contrast(flag).whole(20.0);
        let bmp = canvas(230, 30, 1.0, pal, |p| draw_with(p, pal, r, &parts, &full));
        assert!(
            near(pixel(&bmp, 209, 14), pal.text),
            "the last part's own edge"
        );
        let none = canvas(230, 30, 1.0, pal, |p| draw(p, pal, r, &parts, flag));
        assert_eq!(
            bmp.pixels, none.pixels,
            "whole not above the sum changes nothing"
        );
    }
}

#[test]
fn outside_high_contrast_a_remainder_is_bare_track_with_no_outline() {
    let r = Rect::new(10.0, 10.0, 200.0, 8.0);
    let parts = [
        Part::new(22.0, SAFE, "", ""),
        Part::new(4.0, LIKELY, "", ""),
    ];
    for pal in [&LIGHT, &DARK] {
        let look = StackLook::default().whole(100.0);
        let bmp = canvas(230, 30, 1.0, pal, |p| draw_with(p, pal, r, &parts, &look));
        let track = mix(pal.line, pal.text, 0.18);
        assert_eq!(pixel(&bmp, 200, 10), track);
        assert_eq!(pixel(&bmp, 200, 17), track);
        assert_eq!(pixel(&bmp, 205, 14), track);
        let plain = canvas(230, 30, 1.0, pal, |p| {
            draw_with(p, pal, r, &parts, &look.high_contrast(false))
        });
        assert_eq!(bmp.pixels, plain.pixels);
    }
}

#[test]
fn an_empty_bar_under_high_contrast_is_an_outline() {
    let r = Rect::new(10.0, 10.0, 100.0, 8.0);
    let pal = &HIGH_CONTRAST_DARK;
    let bmp = canvas(130, 30, 1.0, pal, |p| draw(p, pal, r, &[], false));
    assert_eq!(pixel(&bmp, 60, 10), pal.text);
    assert_eq!(pixel(&bmp, 60, 17), pal.text);
    assert_eq!(pixel(&bmp, 60, 14), pal.page);
}

fn lay(area: Rect, caption: Option<&str>, parts: &[Part], scale: f32) -> Legend {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    legend(&mut p, area, caption, parts)
}

#[test]
fn the_legend_wraps_onto_more_lines_when_the_area_is_narrower_than_its_items() {
    let parts = bands();
    let wide = lay(
        Rect::new(10.0, 10.0, 10000.0, 0.0),
        Some("Whole scan"),
        &parts,
        1.0,
    );
    let ys: std::collections::BTreeSet<i32> = wide.items.iter().map(|c| c.y as i32).collect();
    assert_eq!(ys.len(), 1, "one line in a wide area");
    assert_eq!(wide.height, LEGEND_LINE);
    let natural: f32 = wide.items.iter().map(|c| c.w).sum::<f32>() + wide.caption.unwrap().w;
    for scale in SCALES {
        let half = lay(
            Rect::new(10.0, 10.0, natural / 2.0, 0.0),
            Some("Whole scan"),
            &parts,
            scale,
        );
        let ys: std::collections::BTreeSet<i32> = half.items.iter().map(|c| c.y as i32).collect();
        assert!(ys.len() >= 2, "{scale}");
        for c in half.items.iter().chain(&half.caption) {
            assert!(
                c.x >= 10.0 - 1e-3 && c.right() <= 10.0 + natural / 2.0 + 1e-3,
                "{c:?}"
            );
        }
        assert!(half.height > wide.height);
    }
}

#[test]
fn an_item_wider_than_the_area_has_a_line_of_its_own_and_its_marker_is_not_clipped() {
    let long = Part::new(
        1.0,
        SAFE,
        "A label that is far too long for the line it is on",
        "123 456 GB",
    );
    let short = Part::new(1.0, LIKELY, "B", "1");
    let parts = [short, long, short];
    let pal = &LIGHT;
    for scale in SCALES {
        let area = Rect::new(10.0, 10.0, 90.0, 0.0);
        let mut bmp = Bitmap::new(200, 120);
        bmp.clear(pal.page);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        let lg = legend(&mut p, area, None, &parts);
        let item = lg.items[1];
        assert!(item.w <= area.w + 1e-3, "{item:?}");
        for (i, other) in lg.items.iter().enumerate() {
            if i != 1 {
                assert!((other.y - item.y).abs() > 1.0, "alone on its line");
            }
        }
        assert!(lg.items.iter().all(|c| c.right() <= area.right() + 1e-3));
        draw_legend(&mut p, pal, &lg, None, &parts, false);
        let (cx, cy) = (item.x + MARKER / 2.0, item.cy());
        assert_eq!(px(&bmp, cx, cy, scale), SAFE);
    }
}

#[test]
fn the_legend_height_is_the_lines_and_the_gaps_between_them() {
    let parts = bands();
    let one = lay(Rect::new(0.0, 0.0, 10000.0, 0.0), None, &parts, 1.0);
    assert_eq!(one.height, LEGEND_LINE);
    let tight = lay(Rect::new(0.0, 0.0, 1.0, 0.0), None, &parts, 1.0);
    assert_eq!(tight.height, 4.0 * LEGEND_LINE + 3.0 * LEGEND_GAP_Y);
    assert_eq!(
        lay(Rect::new(0.0, 0.0, 100.0, 0.0), None, &[], 1.0).height,
        0.0
    );
    assert_eq!(
        lay(Rect::new(0.0, 0.0, 100.0, 0.0), Some(""), &[], 1.0).caption,
        None
    );
    let none = lay(Rect::new(0.0, 0.0, f32::NAN, 0.0), Some("c"), &parts, 1.0);
    assert_eq!((none.items.len(), none.height), (4, 0.0));
}

#[test]
fn a_hatched_part_has_an_open_marker_and_a_solid_one_a_filled_marker() {
    let parts = [
        Part::new(1.0, SAFE, "Solid", "1"),
        Part::new(1.0, WEAK, "Hatched", "2").hatched(),
    ];
    for pal in [&LIGHT, &DARK] {
        let mut bmp = Bitmap::new(400, 40);
        bmp.clear(pal.page);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let lg = legend(&mut p, Rect::new(10.0, 10.0, 380.0, 0.0), None, &parts);
        draw_legend(&mut p, pal, &lg, None, &parts, false);
        let (a, b) = (lg.items[0], lg.items[1]);
        assert_eq!(pixel(&bmp, (a.x + 4.0) as usize, a.cy() as usize), SAFE);
        assert_eq!(pixel(&bmp, (b.x + 4.0) as usize, b.cy() as usize), pal.page);
        let close = |c: Rgb| c.iter().zip(WEAK).all(|(&v, w)| v.abs_diff(w) < 40);
        let ring = (b.cy() as usize - 4..b.cy() as usize + 4)
            .flat_map(|y| (b.x as usize..b.x as usize + 8).map(move |x| (x, y)))
            .any(|(x, y)| close(pixel(&bmp, x, y)));
        assert!(ring, "the open marker's edge carries the fill");
    }
}

#[test]
fn under_high_contrast_the_markers_are_the_text_colour() {
    let parts = [Part::new(1.0, SAFE, "Solid", "1")];
    let pal = &HIGH_CONTRAST_LIGHT;
    let mut bmp = Bitmap::new(200, 40);
    bmp.clear(pal.page);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let lg = legend(&mut p, Rect::new(10.0, 10.0, 180.0, 0.0), None, &parts);
    draw_legend(&mut p, pal, &lg, None, &parts, false);
    let a = lg.items[0];
    assert_eq!(pixel(&bmp, (a.x + 4.0) as usize, a.cy() as usize), pal.text);
}

#[test]
fn a_caption_is_drawn_first_in_the_muted_colour_and_the_items_follow_it() {
    let parts = bands();
    let pal = &LIGHT;
    let mut bmp = Bitmap::new(700, 40);
    bmp.clear(pal.page);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let lg = legend(
        &mut p,
        Rect::new(10.0, 10.0, 680.0, 0.0),
        Some("Whole scan"),
        &parts,
    );
    let c = lg.caption.unwrap();
    assert!(c.w > 0.0 && lg.items[0].x >= c.right() + LEGEND_GAP_X - 1e-3);
    draw_legend(&mut p, pal, &lg, Some("Whole scan"), &parts, false);
    let drawn = (c.x as usize..c.right() as usize)
        .flat_map(|x| (c.y as usize..c.bottom() as usize).map(move |y| (x, y)))
        .any(|(x, y)| pixel(&bmp, x, y) != pal.page);
    assert!(drawn);
}

#[test]
fn drawing_a_legend_that_does_not_match_the_parts_or_has_no_width_does_not_panic() {
    let parts = bands();
    let pal = &DARK;
    let mut bmp = Bitmap::new(100, 40);
    bmp.clear(pal.page);
    let before = bmp.pixels.clone();
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let lg = legend(&mut p, Rect::new(0.0, 0.0, 0.0, 0.0), Some("x"), &parts);
    draw_legend(&mut p, pal, &lg, Some("x"), &parts, false);
    let short = Legend {
        caption: None,
        items: vec![Rect::new(5.0, 5.0, 60.0, 16.0)],
        height: 16.0,
    };
    draw_legend(&mut p, pal, &short, None, &parts, false);
    let nan = Legend {
        caption: None,
        items: vec![Rect::new(f32::NAN, 5.0, 60.0, 16.0)],
        height: 0.0,
    };
    draw_legend(&mut p, pal, &nan, None, &parts, false);
    assert_ne!(bmp.pixels, before, "the one good item is drawn");
}

#[test]
fn the_name_lists_the_caption_and_every_part_with_its_value_as_given() {
    let parts = [
        Part::new(1.0, SAFE, "Safe", "6 GB"),
        Part::new(0.0, LIKELY, "Likely", ""),
        Part::new(1.0, WEAK, "", "1 GB"),
        Part::new(1.0, PROT, "", ""),
    ];
    assert_eq!(
        describe(Some("Whole scan"), &parts),
        "Whole scan: Safe 6 GB, Likely, 1 GB"
    );
    assert_eq!(describe(None, &parts), "Safe 6 GB, Likely, 1 GB");
    assert_eq!(describe(Some(""), &parts[..1]), "Safe 6 GB");
    assert_eq!(describe(Some("Only"), &[]), "Only");
    assert_eq!(describe(None, &[]), "");
}

#[test]
fn a_part_is_built_with_a_constructor_and_hatched_changes_only_the_hatch() {
    let a = Part::new(2.0, SAFE, "L", "V");
    assert!(!a.hatch);
    let b = a.hatched();
    assert!(b.hatch);
    assert_eq!(Part { hatch: false, ..b }, a);
}

fn lcg(seed: &mut u64) -> u64 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *seed >> 33
}

#[test]
fn random_weights_always_tile_the_bar_without_overlap_at_every_scale() {
    let mut seed = 7;
    for _ in 0..300 {
        let n = 1 + lcg(&mut seed) % 8;
        let weights: Vec<f32> = (0..n)
            .map(|_| match lcg(&mut seed) % 5 {
                0 => 0.0,
                1 => 1e-3,
                2 => 1e5,
                _ => (lcg(&mut seed) % 1000) as f32 / 7.0,
            })
            .collect();
        let parts: Vec<Part> = weights
            .iter()
            .map(|&w| Part::new(w, SAFE, "", ""))
            .collect();
        let scale = SCALES[lcg(&mut seed) as usize % 3];
        let r = Rect::new(
            (lcg(&mut seed) % 20) as f32 * 0.37,
            0.0,
            41.0 + (lcg(&mut seed) % 300) as f32 * 0.9,
            8.0,
        );
        let rects = live(&bar_rects(r, &parts, scale));
        assert_eq!(rects.len(), weights.iter().filter(|&&w| w > 0.0).count());
        if rects.is_empty() {
            continue;
        }
        assert!((rects[0].x - r.x).abs() <= 0.5 / scale + 1e-3);
        assert!((rects.last().unwrap().right() - r.right()).abs() <= 1.0 / scale + 1e-3);
        for pair in rects.windows(2) {
            assert!(pair[1].x >= pair[0].right() + 0.99 / scale, "{pair:?}");
        }
        assert!(rects.iter().all(|c| c.w * scale >= 1.0));
    }
}

#[test]
#[ignore = "writes PNGs for a person to look at"]
fn stackbar_sheet() {
    let dir = std::env::var_os("STACKBAR_SPECIMEN_DIR").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen"),
        std::path::PathBuf::from,
    );
    std::fs::create_dir_all(&dir).unwrap();
    let sheets = [
        ("light", LIGHT, false),
        ("dark", DARK, false),
        ("hc-light", HIGH_CONTRAST_LIGHT, true),
        ("hc-dark", HIGH_CONTRAST_DARK, true),
    ];
    for (name, pal, hc) in sheets {
        for (tag, scale) in [("100", 1.0), ("150", 1.5)] {
            let (w, h) = (700.0f32, 560.0f32);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            bmp.clear(pal.page);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            let green = if pal.dark {
                [110, 200, 140]
            } else {
                [30, 130, 70]
            };
            let safe = Part::new(60.0, green, "Safe", "6 GB");
            let likely = Part::new(25.0, pal.warn, "Likely", "2.5 GB");
            let weak = Part::new(10.0, pal.warn, "Weak", "1 GB").hatched();
            let prot = Part::new(5.0, pal.faint, "Protected", "0.5 GB");
            let four = [safe, likely, weak, prot];
            let mut y = 12.0;
            let caption = |p: &mut Painter, y: f32, s: &str| {
                p.text(Face::Ui, 11.0, 12.0, y + 6.0, s, pal.muted, 600.0);
            };
            for width in [40.0, 120.0, 320.0] {
                caption(&mut p, y, &format!("four bands, {width} DIP"));
                draw(
                    &mut p,
                    &pal,
                    Rect::new(12.0, y + 16.0, width, 8.0),
                    &four,
                    hc,
                );
                y += 36.0;
            }
            caption(&mut p, y, "a part of weight 1e-4, and a zero part");
            let tiny = [
                safe,
                Part::new(1e-4, likely.fill, "Tiny", "0"),
                Part::new(0.0, weak.fill, "Zero", "0"),
                prot,
            ];
            draw(
                &mut p,
                &pal,
                Rect::new(12.0, y + 16.0, 320.0, 8.0),
                &tiny,
                hc,
            );
            y += 36.0;
            caption(&mut p, y, "a single part, then all zeros");
            draw(
                &mut p,
                &pal,
                Rect::new(12.0, y + 16.0, 150.0, 8.0),
                &[safe],
                hc,
            );
            draw(
                &mut p,
                &pal,
                Rect::new(180.0, y + 16.0, 150.0, 8.0),
                &[Part::new(0.0, green, "", "")],
                hc,
            );
            y += 36.0;
            caption(
                &mut p,
                y,
                "storage: 26% of the whole, the track is the free rest (the owner's hover track)",
            );
            let store = [
                Part::new(22.0, green, "Notes", "2.2 GB"),
                Part::new(4.0, pal.warn, "Cache", "0.4 GB"),
            ];
            draw_with(
                &mut p,
                &pal,
                Rect::new(12.0, y + 16.0, 320.0, 8.0),
                &store,
                &StackLook::default()
                    .high_contrast(hc)
                    .track(pal.hover)
                    .whole(100.0),
            );
            y += 36.0;
            for (width, cap) in [
                (200.0, "Whole scan - 14 items"),
                (600.0, "Whole scan - 14 items"),
            ] {
                let lg = legend(&mut p, Rect::new(12.0, y, width, 0.0), Some(cap), &four);
                draw_legend(&mut p, &pal, &lg, Some(cap), &four, hc);
                y += lg.height + 14.0;
            }
            bmp.write_png(&dir.join(format!("stackbar_{name}_{tag}.png")))
                .unwrap();
        }
    }
}

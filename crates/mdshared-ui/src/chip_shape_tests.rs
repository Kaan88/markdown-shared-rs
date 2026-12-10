//! Tests for [`crate::chip_shape`] and the shaped selector: the numbers of each shape (from the
//! mockup's CSS), the pixels each shape draws, the plain selector pinned against the
//! `Standard` shape, the labels' contrast, the thumb's motion, and a sheet.
//!
//! The sheet is `cargo test --release -p mdshared-ui chip_shape_sheet -- --ignored`, which
//! writes `target/specimen/chip-shape-{light,dark}-{100,150}.png`.

use super::*;
use crate::anim::{Animator, Clock, ManualClock, Policy};
use crate::control_shape::wash;
use crate::gfx::{Face, Gfx};
use crate::press_feedback::READABLE;
use crate::segments::{
    SEGMENT_PAD, Segment, bar_width, draw_selector, draw_selector_animated,
    draw_selector_animated_shaped, draw_selector_animated_shaped_with, draw_selector_animated_with,
    draw_selector_shaped, draw_selector_shaped_with, draw_selector_with, selector_rects,
};
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

/// The mockup's chip group.
const LABELS: [&str; 3] = ["Recommended", "Size", "Risk"];

/// The mockup's four, `Standard` left out (it is the plain drawing and is pinned separately).
const SHAPES: [ChipShape; 4] = [
    ChipShape::Pills,
    ChipShape::SoftPills,
    ChipShape::Segmented,
    ChipShape::Rectangles,
];

/// The page the tests draw on: 300 x 60, the palette's pane.
const PAGE: (u32, u32) = (300, 60);

/// The height a chips bar is drawn at: 28, the mockup's chip, or 34 for a segmented track (the
/// chip plus 3 px of padding each way).
const H: f32 = 34.0;

fn draw_page<T>(pal: &Palette, scale: f32, draw: impl FnOnce(&mut Painter) -> T) -> (Bitmap, T) {
    let mut bmp = Bitmap::new(
        (PAGE.0 as f32 * scale) as u32,
        (PAGE.1 as f32 * scale) as u32,
    );
    let mut gfx = Gfx::new();
    let out = {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, PAGE.0 as f32, PAGE.1 as f32), pal.pane);
        draw(&mut p)
    };
    (bmp, out)
}

fn pixel(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let i = 4 * (y * bmp.width as usize + x);
    [bmp.pixels[i + 2], bmp.pixels[i + 1], bmp.pixels[i]]
}

fn near(a: Rgb, b: Rgb, by: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= by)
}

/// `ink` laid over `base` at `a`.
fn over(base: Rgb, ink: Rgb, a: f32) -> Rgb {
    mix(base, ink, a)
}

/// The wash ink: white over a dark palette, black over a light one.
fn wash_ink(pal: &Palette) -> Rgb {
    if pal.dark { [255; 3] } else { [0; 3] }
}

/// The wash alphas of the mockup, by step: `--w06` to `--w55`, dark then light.
fn w(pal: &Palette, step: usize) -> f32 {
    let dark = [0x0f, 0x1a, 0x29, 0x4d, 0x8c];
    let light = [0x0d, 0x14, 0x24, 0x47, 0x80];
    (if pal.dark { dark } else { light })[step] as f32 / 255.0
}

/// The mockup's `--hi`, the thumb highlight's alpha, dark then light.
fn hi_a(pal: &Palette) -> f32 {
    if pal.dark {
        0x14 as f32 / 255.0
    } else {
        0xb3 as f32 / 255.0
    }
}

/// A bar of [`LABELS`] laid out at the width its labels want, at (10, 10), [`H`] tall.
fn bar_rect(p: &mut Painter) -> Rect {
    Rect::new(10.0, 10.0, bar_width(p, &LABELS), H)
}

/// The state a test asks for: picked, hovered, pressed, focused, disabled.
type St = (Option<usize>, Option<usize>, bool, Option<usize>, bool);

/// The rest state with the first option picked.
const REST: St = (Some(0), None, false, None, false);

/// A still shaped bar on the page; answers the bar's rectangle and the options' tiles.
fn shaped(pal: &Palette, shape: ChipShape, st: St) -> (Bitmap, Rect, Vec<Rect>) {
    let (sel, hov, prs, foc, dis) = st;
    let (bmp, (r, rects)) = draw_page(pal, 1.0, |p| {
        let r = bar_rect(p);
        let rects = draw_selector_shaped(p, pal, r, &LABELS, sel, hov, prs, foc, dis, shape);
        (r, rects)
    });
    (bmp, r, rects)
}

fn same(a: &Bitmap, b: &Bitmap, what: &str) {
    assert_eq!((a.width, a.height), (b.width, b.height), "{what}");
    assert!(a.pixels == b.pixels, "{what}: the pictures differ");
}

/// The first and last column of the rows around `y`, between `x0` and `x1`, that hold `c` to
/// within `by`.
fn run_of(bmp: &Bitmap, y: usize, c: Rgb, by: u8) -> Option<(usize, usize)> {
    run_in(bmp, y, 0, bmp.width as usize, c, by)
}

fn run_in(bmp: &Bitmap, y: usize, x0: usize, x1: usize, c: Rgb, by: u8) -> Option<(usize, usize)> {
    for y in [y.saturating_sub(1), y, (y + 1).min(bmp.height as usize - 1)] {
        let xs: Vec<usize> = (x0..x1.min(bmp.width as usize))
            .filter(|&x| near(pixel(bmp, x, y), c, by))
            .collect();
        if let (Some(&a), Some(&b)) = (xs.first(), xs.last())
            && b > a
        {
            return Some((a, b));
        }
    }
    None
}

// ---- the numbers -------------------------------------------------------------------------------

#[test]
fn names_round_trip_and_the_default_is_the_current_drawing() {
    assert_eq!(ChipShape::default(), ChipShape::Standard);
    for s in ChipShape::ALL {
        assert_eq!(ChipShape::from_name(s.name()), Some(s));
        assert_eq!(
            ChipShape::from_name(&format!("  {}  ", s.name().to_uppercase())),
            Some(s)
        );
        assert!(!s.label().is_empty());
    }
    assert_eq!(ChipShape::from_name("round"), None);
    assert!(ChipShape::Standard.is_standard());
    assert!(!ChipShape::Pills.is_standard());
    assert_eq!(ChipShape::ALL.len(), 5);
    assert_eq!(ChipShape::ALL[0], ChipShape::Standard);
}

#[test]
fn standard_has_no_style_and_no_track_and_the_others_do() {
    for pal in [&DARK, &LIGHT] {
        for (picked, st) in [
            (false, ChipState::default()),
            (true, ChipState::default()),
            (
                true,
                ChipState {
                    disabled: true,
                    ..ChipState::default()
                },
            ),
        ] {
            assert_eq!(ChipShape::Standard.style(pal, picked, st, pal.pane), None);
        }
        assert_eq!(ChipShape::Standard.track(pal), None);
        for s in SHAPES {
            assert!(
                s.style(pal, false, ChipState::default(), pal.pane)
                    .is_some()
            );
            assert_eq!(s.track(pal).is_some(), s == ChipShape::Segmented);
        }
    }
}

#[test]
fn the_rest_values_are_the_mockups() {
    for pal in [&DARK, &LIGHT] {
        let st = ChipState::default();
        let w06 = wash(pal, W::W06);
        let w10 = wash(pal, W::W10);
        let w16 = wash(pal, W::W16);
        // Rectangles: corners 4, fill wash 10%, edge 1 px wash 10%.
        let r = ChipShape::Rectangles
            .style(pal, false, st, pal.pane)
            .unwrap();
        assert_eq!(r.radius, 4.0);
        assert_eq!(r.fill, Some(w10));
        assert_eq!(
            r.edge,
            Some(Edge {
                color: w10.color,
                alpha: w10.alpha,
                width: 1.0,
            })
        );
        assert_eq!(r.ring, None);
        assert_eq!(r.ink, pal.text);
        assert!(!r.semibold);
        assert_eq!(r.ground, mix(pal.pane, w10.color, w10.alpha));
        // Pills: fully round, fill wash 6%, edge 1 px wash 10%.
        let p = ChipShape::Pills.style(pal, false, st, pal.pane).unwrap();
        assert_eq!(p.radius, 999.0);
        assert_eq!(p.fill, Some(w06));
        assert_eq!(
            p.edge,
            Some(Edge {
                color: w10.color,
                alpha: w10.alpha,
                width: 1.0,
            })
        );
        // Soft pills: no fill, edge 1 px wash 16%, fully round.
        let s = ChipShape::SoftPills
            .style(pal, false, st, pal.pane)
            .unwrap();
        assert_eq!(s.radius, 999.0);
        assert_eq!(s.fill, None);
        assert_eq!(
            s.edge,
            Some(Edge {
                color: w16.color,
                alpha: w16.alpha,
                width: 1.0,
            })
        );
        assert_eq!(s.ink, pal.text);
        // Segmented: the option draws nothing; the track is wash 10% with corners 7.
        let g = ChipShape::Segmented
            .style(pal, false, st, pal.pane)
            .unwrap();
        assert_eq!(g.fill, None);
        assert_eq!(g.edge, None);
        assert_eq!(g.ground, mix(pal.pane, w10.color, w10.alpha));
        let t = ChipShape::Segmented.track(pal).unwrap();
        assert_eq!(t.radius, 7.0);
        assert_eq!(t.fill, w10);
        // An option sits 3 px inside its tile on each side; the thumb 3 px inside the track
        // on the top and bottom, the tile's full width.
        let group = Rect::new(0.0, 0.0, 300.0, 34.0);
        let tile = Rect::new(50.0, 0.0, 80.0, 34.0);
        assert_eq!(chip_rect(group, tile), Rect::new(53.0, 0.0, 74.0, 34.0));
        assert_eq!(thumb_rect(group, tile), Rect::new(50.0, 3.0, 80.0, 28.0));
        // A tile too narrow for the pads gives nothing to draw.
        assert_eq!(chip_rect(group, Rect::new(50.0, 0.0, 4.0, 34.0)).w, 0.0);
        assert_eq!(thumb_rect(Rect::new(0.0, 0.0, 300.0, 4.0), tile).h, 0.0);
    }
}

#[test]
fn a_picked_chip_is_the_accent_and_semibold_only_where_the_mockup_sets_it() {
    for pal in [&DARK, &LIGHT] {
        let picked = ChipState::default();
        // Rectangles and Pills: the accent filling the box, no edge, the on-accent ink, the
        // semibold face.
        for s in [ChipShape::Rectangles, ChipShape::Pills] {
            let st = s.style(pal, true, picked, pal.pane).unwrap();
            assert_eq!(
                st.fill,
                Some(Paint {
                    color: pal.accent,
                    alpha: 1.0,
                })
            );
            assert_eq!(st.edge, None);
            assert_eq!(st.ink, pal.on_accent);
            assert_eq!(st.ground, pal.accent);
            assert!(st.semibold, "{s:?}");
        }
        // Soft pills: the accent at 24%, its edge at 62%, the accent as the ink, the regular
        // face.
        let s = ChipShape::SoftPills
            .style(pal, true, picked, pal.pane)
            .unwrap();
        assert_eq!(
            s.fill,
            Some(Paint {
                color: pal.accent,
                alpha: 0.24,
            })
        );
        assert_eq!(
            s.edge,
            Some(Edge {
                color: pal.accent,
                alpha: 0.62,
                width: 1.0,
            })
        );
        assert!(!s.semibold);
        assert_eq!(s.ground, mix(pal.pane, pal.accent, 0.24));
        assert!(contrast(s.ink, s.ground) >= READABLE, "the soft ink reads");
        // Segmented: the ink on the thumb, nothing drawn by the option itself.
        let g = ChipShape::Segmented
            .style(pal, true, picked, pal.pane)
            .unwrap();
        assert_eq!(g.fill, None);
        assert_eq!(g.ink, pal.text);
        assert_eq!(g.ground, pal.popup);
        assert!(!g.semibold);
        // Disabled picked: the quiet accent of the on tick box, the quiet ink, no semibold.
        let off = ChipState {
            disabled: true,
            ..ChipState::default()
        };
        let r = ChipShape::Rectangles
            .style(pal, true, off, pal.pane)
            .unwrap();
        assert_eq!(
            r.fill,
            Some(Paint {
                color: mix(pal.field, pal.accent, 0.4),
                alpha: 1.0,
            })
        );
        assert!(!r.semibold);
        assert!(contrast(r.ink, r.ground) >= READABLE);
        let s = ChipShape::SoftPills
            .style(pal, true, off, pal.pane)
            .unwrap();
        assert_eq!(s.edge.unwrap().alpha, 0.62, "the soft edge stays");
        assert!(contrast(s.ink, s.ground) >= READABLE);
    }
}

#[test]
fn hover_press_focus_and_disabled_take_the_choices_the_module_doc_tells() {
    for pal in [&DARK, &LIGHT] {
        // A hovered unpicked chip's label sits on the palette's hover fill; pressed, on press.
        let hot = ChipShape::Pills
            .style(
                pal,
                false,
                ChipState {
                    hovered: true,
                    ..ChipState::default()
                },
                pal.pane,
            )
            .unwrap();
        assert_eq!(hot.ground, pal.hover);
        let held = ChipShape::Pills
            .style(
                pal,
                false,
                ChipState {
                    hovered: true,
                    pressed: true,
                    ..ChipState::default()
                },
                pal.pane,
            )
            .unwrap();
        assert_eq!(held.ground, pal.press);
        // A picked chip takes neither wash, as the standard selector draws.
        let picked_hot = ChipShape::Pills
            .style(
                pal,
                true,
                ChipState {
                    hovered: true,
                    pressed: true,
                    ..ChipState::default()
                },
                pal.pane,
            )
            .unwrap();
        assert_eq!(picked_hot.ground, pal.accent);
        // The ring: the accent, solid, 2 px, outside the box.
        let ring = ChipShape::Rectangles
            .style(
                pal,
                false,
                ChipState {
                    focused: true,
                    ..ChipState::default()
                },
                pal.pane,
            )
            .unwrap()
            .ring
            .unwrap();
        assert_eq!(
            (ring.color, ring.alpha, ring.width),
            (pal.accent, 1.0, crate::focus::RING)
        );
        // Disabled drops all three; the ground is the rest fill's.
        let off = ChipState {
            hovered: true,
            pressed: true,
            focused: true,
            disabled: true,
        };
        let p = ChipShape::Pills.style(pal, false, off, pal.pane).unwrap();
        assert_eq!(p.ring, None);
        let w06 = wash(pal, W::W06);
        assert_eq!(p.ground, mix(pal.pane, w06.color, w06.alpha));
    }
}

// ---- the plain drawings, pixel for pixel -------------------------------------------------------

/// Rest, hovered, pressed, focused, and disabled with everything else on (which it must drop).
const STATES: [St; 5] = [
    REST,
    (Some(0), Some(1), false, None, false),
    (Some(0), Some(1), true, None, false),
    (Some(0), None, false, Some(1), false),
    (Some(0), Some(1), true, Some(1), true),
];

#[test]
fn standard_draws_the_selector_as_the_plain_functions_do() {
    for pal in [&DARK, &LIGHT, &HIGH_CONTRAST_DARK, &HIGH_CONTRAST_LIGHT] {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for st in STATES {
                let (sel, hov, prs, foc, dis) = st;
                let hover = if dis { None } else { hov };
                let (plain, _) = draw_page(pal, scale, |p| {
                    let r = bar_rect(p);
                    draw_selector(p, pal, r, &LABELS, sel, hover)
                });
                let (shaped, rects) = draw_page(pal, scale, |p| {
                    let r = bar_rect(p);
                    draw_selector_shaped(
                        p,
                        pal,
                        r,
                        &LABELS,
                        sel,
                        hov,
                        prs,
                        foc,
                        dis,
                        ChipShape::Standard,
                    )
                });
                same(&plain, &shaped, "selector");
                assert_eq!(rects.len(), LABELS.len(), "the hits are the options");
                let (plain_a, _) = draw_page(pal, scale, |p| {
                    let r = bar_rect(p);
                    let mut anim = Animator::new();
                    draw_selector_animated(p, pal, &mut anim, "s", r, &LABELS, sel, hover)
                });
                let (shaped_a, _) = draw_page(pal, scale, |p| {
                    let r = bar_rect(p);
                    let mut anim = Animator::new();
                    draw_selector_animated_shaped(
                        p,
                        pal,
                        &mut anim,
                        "s",
                        r,
                        &LABELS,
                        sel,
                        hov,
                        prs,
                        foc,
                        dis,
                        ChipShape::Standard,
                    )
                });
                same(&plain_a, &shaped_a, "animated selector");
            }
        }
    }
}

#[test]
fn standard_draws_the_count_forms_as_the_plain_ones_do() {
    let counts = [
        Segment::new("Apps").with_count(27),
        Segment::new("Files").with_count(3),
    ];
    for pal in [&DARK, &LIGHT] {
        let (plain, _) = draw_page(pal, 1.0, |p| {
            let r = bar_rect(p);
            draw_selector_with(p, pal, r, &counts, Some(0), None)
        });
        let (shaped, _) = draw_page(pal, 1.0, |p| {
            let r = bar_rect(p);
            draw_selector_shaped_with(
                p,
                pal,
                r,
                &counts,
                Some(0),
                None,
                false,
                None,
                false,
                ChipShape::Standard,
            )
        });
        same(&plain, &shaped, "counts");
        let (plain_a, _) = draw_page(pal, 1.0, |p| {
            let r = bar_rect(p);
            let mut anim = Animator::new();
            draw_selector_animated_with(p, pal, &mut anim, "s", r, &counts, Some(0), None)
        });
        let (shaped_a, _) = draw_page(pal, 1.0, |p| {
            let r = bar_rect(p);
            let mut anim = Animator::new();
            draw_selector_animated_shaped_with(
                p,
                pal,
                &mut anim,
                "s",
                r,
                &counts,
                Some(0),
                None,
                false,
                None,
                false,
                ChipShape::Standard,
            )
        });
        same(&plain_a, &shaped_a, "animated counts");
        // A count travels with the shaped looks too: the same labels with counts draw more
        // ink than without.
        let (with, _) = draw_page(pal, 1.0, |p| {
            let r = bar_rect(p);
            draw_selector_shaped_with(
                p,
                pal,
                r,
                &counts,
                None,
                None,
                false,
                None,
                false,
                ChipShape::Pills,
            )
        });
        let (without, _) = draw_page(pal, 1.0, |p| {
            let r = bar_rect(p);
            draw_selector_shaped(
                p,
                pal,
                r,
                &["Apps", "Files"],
                None,
                None,
                false,
                None,
                false,
                ChipShape::Pills,
            )
        });
        assert!(with.pixels != without.pixels, "the counts are drawn");
    }
}

#[test]
fn under_high_contrast_every_shape_draws_the_standard_look() {
    for pal in [&HIGH_CONTRAST_DARK, &HIGH_CONTRAST_LIGHT] {
        for s in SHAPES {
            let (plain, _) = draw_page(pal, 1.0, |p| {
                let r = bar_rect(p);
                draw_selector(p, pal, r, &LABELS, Some(0), Some(1))
            });
            let (shaped, _) = draw_page(pal, 1.0, |p| {
                let r = bar_rect(p);
                draw_selector_shaped(
                    p,
                    pal,
                    r,
                    &LABELS,
                    Some(0),
                    Some(1),
                    true,
                    Some(1),
                    false,
                    s,
                )
            });
            same(&plain, &shaped, &format!("{s:?} under high contrast"));
        }
    }
}

#[test]
fn nonsense_rectangles_draw_nothing_and_do_not_panic() {
    let pal = &DARK;
    let bad = [
        Rect::new(f32::NAN, 0.0, 20.0, 20.0),
        Rect::new(0.0, 0.0, 0.0, 20.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 20.0),
        Rect::new(5.0, 5.0, -4.0, 20.0),
    ];
    for s in SHAPES {
        for r in bad {
            let (got, rects) = draw_page(pal, 1.0, |p| {
                draw_selector_shaped(
                    p,
                    pal,
                    r,
                    &LABELS,
                    Some(0),
                    Some(1),
                    true,
                    Some(0),
                    false,
                    s,
                )
            });
            assert!(rects.is_empty(), "{s:?}: no rectangles for a bad bar");
            let blank = draw_page(pal, 1.0, |_| Vec::<Rect>::new()).0;
            same(&blank, &got, "a rectangle that cannot be drawn");
            let mut anim = Animator::new();
            anim.begin_frame(ManualClock::new().now());
            let (got, rects) = draw_page(pal, 1.0, |p| {
                draw_selector_animated_shaped(
                    p,
                    pal,
                    &mut anim,
                    "s",
                    r,
                    &LABELS,
                    Some(0),
                    Some(1),
                    true,
                    Some(0),
                    false,
                    s,
                )
            });
            assert!(rects.is_empty());
            same(&blank, &got, "an animated rectangle that cannot be drawn");
        }
        // A tiny bar, and a number that is not a number where one is asked, must not panic.
        let _ = draw_page(pal, 1.5, |p| {
            let r = Rect::new(2.0, 2.0, 30.0, 12.0);
            draw_selector_shaped(p, pal, r, &LABELS, Some(0), None, false, None, false, s);
            if let Some(t) = s.track(pal) {
                paint_chip_track(p, r, &t);
            }
            let st = s.style(pal, false, ChipState::default(), pal.pane).unwrap();
            paint_chip_box(p, Rect::new(f32::NAN, 0.0, 4.0, 4.0), &st);
            paint_chip_box(p, r, &st);
            paint_thumb(p, thumb_rect(r, r), pal, 0.5, r);
            paint_thumb(p, Rect::new(0.0, 0.0, f32::NAN, 4.0), pal, 1.0, r);
            Vec::<Rect>::new()
        });
    }
}

// ---- the pixels --------------------------------------------------------------------------------

#[test]
fn a_rectangle_chip_is_a_washed_box_with_a_stronger_edge_and_a_pill_is_round() {
    for pal in [&DARK, &LIGHT] {
        let a = w(pal, 1);
        let fill = over(pal.pane, wash_ink(pal), a);
        let edge = over(fill, wash_ink(pal), a);
        // Rectangles: the interior is the wash 10% fill, the edge a wash 10% over it.
        let (bmp, _, rects) = shaped(pal, ChipShape::Rectangles, REST);
        let t = rects[1];
        let mx = t.cx() as usize;
        let cy = t.cy() as usize;
        assert!(near(pixel(&bmp, mx, cy), fill, 2), "rect interior");
        assert!(near(pixel(&bmp, mx, t.y as usize), edge, 3), "rect edge");
        assert_eq!(pixel(&bmp, mx, t.y as usize - 1), pal.pane, "nothing above");
        // The box's corner is rounded away.
        let (bx, by) = ((t.x + 3.0) as usize, t.y as usize);
        assert!(near(pixel(&bmp, bx, by), pal.pane, 4), "rect corner");
        assert!(near(pixel(&bmp, bx + 4, by + 4), fill, 3), "rect corner in");
        // Pills: the fill is wash 6%, and the round ends leave the ground at the corners.
        let (bmp, _, rects) = shaped(pal, ChipShape::Pills, REST);
        let t = rects[1];
        let fill06 = over(pal.pane, wash_ink(pal), w(pal, 0));
        assert!(near(pixel(&bmp, mx, cy), fill06, 2), "pill fill");
        assert!(
            near(
                pixel(&bmp, (t.x + 4.0) as usize, (t.y + 4.0) as usize),
                pal.pane,
                4
            ),
            "pill corner round"
        );
        assert!(
            near(
                pixel(&bmp, (t.x + 9.0) as usize, (t.y + 9.0) as usize),
                fill06,
                4
            ),
            "pill corner in"
        );
    }
}

#[test]
fn a_picked_rectangle_is_accent_filled_and_sets_its_label_in_the_semibold_face() {
    for pal in [&DARK, &LIGHT] {
        let (bmp, _, rects) = shaped(pal, ChipShape::Rectangles, REST);
        let t = rects[0];
        // The fill is the accent, right up to where the label starts and to the box's top
        // (picked has no edge).
        assert_eq!(
            pixel(&bmp, (t.x + 8.0) as usize, t.cy() as usize),
            pal.accent
        );
        assert_eq!(pixel(&bmp, t.cx() as usize, t.y as usize), pal.accent);
        // The unpicked option next to it still reads the text ink on the wash.
        let t1 = rects[1];
        assert!(near(
            pixel(&bmp, t1.cx() as usize, t1.cy() as usize),
            over(pal.pane, wash_ink(pal), w(pal, 1)),
            2
        ));
        // The picked label is set in the semibold face: a bar of the one option, picked, is
        // pixel for pixel the accent box and the label drawn in the semibold face (and is
        // not the label drawn in the regular face, which measures differently).
        let wide = {
            let mut probe = Bitmap::new(8, 8);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut probe, &mut gfx, 1.0);
            p.measure(Face::Semibold, 13.0, "Recommended") + 2.0 * SEGMENT_PAD
        };
        let tile = Rect::new(10.0, 10.0, wide, 28.0);
        let (one, _) = draw_page(pal, 1.0, |p| {
            draw_selector_shaped(
                p,
                pal,
                tile,
                &["Recommended"],
                Some(0),
                None,
                false,
                None,
                false,
                ChipShape::Rectangles,
            )
        });
        let box_r = chip_rect(tile, tile);
        let semi = draw_page(pal, 1.0, |p| {
            p.rbox(box_r, 4.0, pal.accent);
            p.text_center(Face::Semibold, 13.0, tile, "Recommended", pal.on_accent);
        })
        .0;
        let ui = draw_page(pal, 1.0, |p| {
            p.rbox(box_r, 4.0, pal.accent);
            p.text_center(Face::Ui, 13.0, tile, "Recommended", pal.on_accent);
        })
        .0;
        same(&one, &semi, "the picked label is the semibold face");
        assert!(ui.pixels != semi.pixels, "the two faces differ");
        assert!(
            one.pixels != ui.pixels,
            "and the bar is not drawn in the regular face"
        );
    }
}

#[test]
fn a_soft_chip_is_transparent_with_an_edge_and_picked_the_accent_at_a_quarter() {
    for pal in [&DARK, &LIGHT] {
        // At rest: the ground through the middle, an edge of wash 16% along the top.
        let (bmp, _, rects) = shaped(pal, ChipShape::SoftPills, REST);
        let t = rects[1];
        let mx = t.cx() as usize;
        assert_eq!(pixel(&bmp, mx, t.cy() as usize), pal.pane, "no fill");
        assert!(
            near(
                pixel(&bmp, mx, t.y as usize),
                over(pal.pane, wash_ink(pal), w(pal, 2)),
                3
            ),
            "edge wash 16%"
        );
        // Picked: the accent at 24% over the ground, and its edge over that.
        let st = ChipShape::SoftPills
            .style(pal, true, ChipState::default(), pal.pane)
            .unwrap();
        let (bmp, _, rects) = shaped(pal, ChipShape::SoftPills, REST);
        let t = rects[0];
        let ground = mix(pal.pane, pal.accent, 0.24);
        assert!(near(
            pixel(&bmp, (t.x + 8.0) as usize, t.cy() as usize),
            ground,
            2
        ));
        assert!(
            near(
                pixel(&bmp, t.cx() as usize, t.y as usize),
                mix(ground, pal.accent, 0.62),
                4
            ),
            "picked edge accent 62%"
        );
        // The label is drawn in the ink the style names.
        let ink = st.ink;
        let mut hits = 0;
        for x in (t.x as usize + 4)..(t.right() as usize - 4) {
            for y in (t.y as usize + 4)..(t.bottom() as usize - 4) {
                if near(pixel(&bmp, x, y), ink, 2) {
                    hits += 1;
                }
            }
        }
        assert!(
            hits > 15,
            "the picked soft label is in its own ink ({hits})"
        );
    }
}

#[test]
fn a_segmented_bar_has_a_track_a_raised_thumb_a_shadow_and_a_top_highlight() {
    for pal in [&DARK, &LIGHT] {
        let track = over(pal.pane, wash_ink(pal), w(pal, 1));
        let (bmp, _, rects) = shaped(pal, ChipShape::Segmented, REST);
        // The track fills the whole bar: an unpicked option's middle is the track wash, and
        // so is the strip above the options, far from the thumb and its shadow.
        let t1 = rects[1];
        assert!(near(
            pixel(&bmp, t1.cx() as usize, t1.cy() as usize),
            track,
            2
        ));
        assert!(
            near(pixel(&bmp, rects[2].cx() as usize, 12), track, 3),
            "the track reaches the top"
        );
        // The thumb is the popup colour, under the picked option, 3 px inside the track.
        let t0 = rects[0];
        let thumb = thumb_rect(Rect::new(0.0, 10.0, 0.0, 34.0), t0);
        let ty = thumb.y as usize + 2;
        assert!(
            near(pixel(&bmp, thumb.cx() as usize, ty), pal.popup, 2),
            "the thumb at rest"
        );
        assert!(
            near(pixel(&bmp, t1.cx() as usize, ty), track, 2),
            "no thumb under the others"
        );
        // The highlight: the thumb's top row is the popup lightened by --hi.
        assert!(
            near(
                pixel(&bmp, thumb.cx() as usize, thumb.y as usize),
                mix(pal.popup, [255, 255, 255], hi_a(pal)),
                3
            ),
            "the top highlight"
        );
        // The shadow: below the thumb the track is darker than it is far from the thumb.
        let under = pixel(&bmp, thumb.cx() as usize, thumb.bottom() as usize + 2);
        let far = pixel(&bmp, rects[2].cx() as usize, thumb.bottom() as usize + 2);
        assert!(under != far, "a tight shadow under the thumb");
        assert!(near(under, track, 12), "and it does not reach far");
        // Hover: the hovered option's own area takes the hover fill.
        let (hot, hr, hrects) = shaped(
            pal,
            ChipShape::Segmented,
            (Some(0), Some(1), false, None, false),
        );
        let hov = thumb_rect(hr, hrects[1]);
        assert!(
            near(pixel(&hot, hov.cx() as usize, ty), pal.hover, 2),
            "hover fill"
        );
        // The thumb is still there, untouched.
        assert!(near(pixel(&hot, thumb.cx() as usize, ty), pal.popup, 2));
    }
}

#[test]
fn the_focus_ring_lies_just_outside_the_focused_options_box() {
    for pal in [&DARK, &LIGHT] {
        // Focused on the second option, unpicked: the ring is 1 to 3 px outside its box,
        // which is 3 px inside its tile: on the ground, never over a chip.
        let (bmp, _, rects) = shaped(
            pal,
            ChipShape::Rectangles,
            (Some(0), None, false, Some(1), false),
        );
        let t = rects[1];
        let cy = t.cy() as usize;
        // The box begins at tile.x + 3; the ring's stroke spans box.x - 2 .. box.x, so the
        // device pixel at floor(box.x) - 1 is the middle of it, all accent.
        let box_x = t.x + 3.0;
        let mid = (box_x - 1.0) as usize;
        assert!(near(pixel(&bmp, mid, cy), pal.accent, 3), "ring");
        assert!(
            pixel(&bmp, mid - 1, cy) != pal.pane,
            "the outer edge of the ring too"
        );
        assert_eq!(
            pixel(&bmp, mid - 3, cy),
            pal.pane,
            "and the ring is only 2 px wide"
        );
        // The box's own edge, not the ring, is on the box: the top edge row at the box's
        // middle (the box's top is a whole pixel; the ring lies outside it).
        let fill = over(pal.pane, wash_ink(pal), w(pal, 1));
        let bcx = (t.x + 3.0 + (t.w - 6.0) / 2.0) as usize;
        assert!(
            near(
                pixel(&bmp, bcx, 10),
                over(fill, wash_ink(pal), w(pal, 1)),
                4
            ),
            "not over the chip"
        );
        // The ring reads against the ground at 3:1 or better.
        assert!(contrast(pal.accent, pal.pane) >= 3.0, "the ring reads");
    }
}

#[test]
fn a_disabled_group_drops_the_hover_the_press_and_the_ring_and_quiets_the_ink() {
    for pal in [&DARK, &LIGHT] {
        // Disabled with everything on draws as disabled with everything off.
        let (all_on, _, _) = shaped(
            pal,
            ChipShape::Pills,
            (Some(0), Some(1), true, Some(1), true),
        );
        let (all_off, _, _) = shaped(pal, ChipShape::Pills, (Some(0), None, false, None, true));
        same(&all_on, &all_off, "disabled drops hover, press and ring");
        // The picked box is the quiet accent; the labels are faded from the text ink but not
        // below 4.5:1.
        let (bmp, _, rects) = shaped(
            pal,
            ChipShape::Rectangles,
            (Some(0), None, false, None, true),
        );
        let t = rects[0];
        assert!(
            near(
                pixel(&bmp, (t.x + 8.0) as usize, t.cy() as usize),
                mix(pal.field, pal.accent, 0.4),
                2
            ),
            "the quiet accent"
        );
        let st = ChipShape::Rectangles
            .style(
                pal,
                false,
                ChipState {
                    disabled: true,
                    ..ChipState::default()
                },
                pal.pane,
            )
            .unwrap();
        assert_ne!(st.ink, pal.text, "the ink is faded");
        assert!(
            contrast(st.ink, st.ground) >= READABLE,
            "but it still reads"
        );
    }
}

// ---- contrast ----------------------------------------------------------------------------------

#[test]
fn every_label_reads_at_451_on_its_ground_in_every_shape_state_and_palette() {
    for pal in [&DARK, &LIGHT] {
        for s in SHAPES {
            for picked in [false, true] {
                for st in [
                    ChipState::default(),
                    ChipState {
                        hovered: true,
                        ..ChipState::default()
                    },
                    ChipState {
                        hovered: true,
                        pressed: true,
                        ..ChipState::default()
                    },
                    ChipState {
                        disabled: true,
                        ..ChipState::default()
                    },
                ] {
                    let style = s
                        .style(pal, picked, st, pal.pane)
                        .expect("every shape but Standard has a style");
                    let ratio = contrast(style.ink, style.ground);
                    assert!(
                        ratio >= READABLE,
                        "{s:?} picked={picked} {st:?}: the ink reads {ratio:.2}:1"
                    );
                    // The count's ink too.
                    let count = crate::segments::count_ink(style.ink, style.ground);
                    assert!(
                        contrast(count, style.ground) >= READABLE,
                        "{s:?} picked={picked} {st:?}: the count reads"
                    );
                }
            }
        }
    }
}

// ---- motion ------------------------------------------------------------------------------------

/// A shaped bar drawn through the animator, frame after frame, on one clock.
struct Moving {
    clock: ManualClock,
    anim: Animator,
    gfx: Gfx,
    r: Rect,
    pal: &'static Palette,
}

impl Moving {
    fn new(pal: &'static Palette) -> Moving {
        let mut probe = Bitmap::new(8, 8);
        let mut gfx = Gfx::new();
        let r = {
            let mut p = Painter::new(&mut probe, &mut gfx, 1.0);
            bar_rect(&mut p)
        };
        Moving {
            clock: ManualClock::new(),
            anim: Animator::new(),
            gfx,
            r,
            pal,
        }
    }

    /// One frame `ms` later: the bitmap, the options' rectangles, and whether another frame is
    /// asked for.
    fn frame(&mut self, ms: u64, st: St, shape: ChipShape) -> (Bitmap, Vec<Rect>, bool) {
        let (sel, hov, prs, foc, dis) = st;
        self.clock.advance_ms(ms);
        self.anim.begin_frame(self.clock.now());
        let mut bmp = Bitmap::new(PAGE.0, PAGE.1);
        let rects = {
            let mut p = Painter::new(&mut bmp, &mut self.gfx, 1.0);
            p.fill(
                Rect::new(0.0, 0.0, PAGE.0 as f32, PAGE.1 as f32),
                self.pal.pane,
            );
            draw_selector_animated_shaped(
                &mut p,
                self.pal,
                &mut self.anim,
                "bar",
                self.r,
                &LABELS,
                sel,
                hov,
                prs,
                foc,
                dis,
                shape,
            )
        };
        (bmp, rects, self.anim.end_frame().is_some())
    }

    /// The options' tiles, measured with the harness's own painter.
    fn tiles(&mut self) -> Vec<Rect> {
        let mut probe = Bitmap::new(8, 8);
        let mut p = Painter::new(&mut probe, &mut self.gfx, 1.0);
        selector_rects(&mut p, self.r, &LABELS)
    }

    /// The same state as the still drawing gives it.
    fn still(&mut self, st: St, shape: ChipShape) -> Bitmap {
        let (bmp, _, _) = shaped(self.pal, shape, st);
        bmp
    }

    /// Frames of 10 ms until no further one is asked for; the last bitmap.
    fn settle(&mut self, st: St, shape: ChipShape) -> Bitmap {
        for _ in 0..200 {
            let (bmp, _, more) = self.frame(10, st, shape);
            if !more {
                return bmp;
            }
        }
        panic!("the bar never comes to rest");
    }
}

#[test]
fn the_animated_shaped_bar_at_rest_is_the_still_one() {
    for pal in [&DARK, &LIGHT] {
        for shape in SHAPES {
            for st in STATES {
                let mut m = Moving::new(pal);
                let at_rest = m.settle(st, shape);
                assert!(
                    at_rest.pixels == m.still(st, shape).pixels,
                    "{shape:?} {st:?}: at rest is the still drawing"
                );
                // The very first frame too.
                let mut fresh = Moving::new(pal);
                let (bmp, _, more) = fresh.frame(0, st, shape);
                assert!(!more);
                assert!(bmp.pixels == fresh.still(st, shape).pixels);
            }
        }
    }
}

#[test]
fn with_reduced_motion_the_animated_shaped_bar_is_the_still_one_on_every_frame() {
    for pal in [&DARK, &LIGHT] {
        let mut m = Moving::new(pal);
        m.anim.set_policy(Policy::Never);
        for st in [
            REST,
            (Some(2), Some(1), true, Some(0), false),
            (None, Some(1), false, None, false),
        ] {
            // First seen...
            let (bmp, _, more) = m.frame(0, st, ChipShape::Segmented);
            assert!(!more);
            assert!(bmp.pixels == m.still(st, ChipShape::Segmented).pixels);
            // ...and after a change, where a thumb would otherwise be on its way.
            let (bmp, _, more) = m.frame(10, st, ChipShape::Segmented);
            assert!(!more);
            assert!(bmp.pixels == m.still(st, ChipShape::Segmented).pixels);
        }
    }
}

#[test]
fn the_segmented_thumb_slides_to_the_new_choice_and_retargets_mid_motion() {
    let pal = &LIGHT;
    let shape = ChipShape::Segmented;
    let mut m = Moving::new(pal);
    let (_, rects, _) = m.frame(0, REST, shape);
    let thumb_y = rects[0].y as usize + 5;
    let thumb_left = |bmp: &Bitmap| run_of(bmp, thumb_y, pal.popup, 3).map(|(a, _)| a as f32);
    let want = thumb_rect(m.r, m.tiles()[0]);
    let (first, _, _) = m.frame(0, REST, shape);
    assert!(
        (thumb_left(&first).unwrap() - want.x).abs() <= 2.0,
        "the thumb starts under the picked option"
    );
    // The frame that brings the new choice still draws the old place, and asks for more.
    let goal = thumb_rect(m.r, m.tiles()[2]);
    let (bmp, _, more) = m.frame(0, (Some(2), None, false, None, false), shape);
    assert!(more);
    assert!(
        (thumb_left(&bmp).unwrap() - want.x).abs() <= 2.0,
        "still at the old place"
    );
    // On the way the thumb only moves right, and never past its end.
    let mut last = thumb_left(&bmp).unwrap();
    let mut between = 0;
    for _ in 0..60 {
        let (bmp, _, more) = m.frame(10, (Some(2), None, false, None, false), shape);
        let Some(left) = thumb_left(&bmp) else {
            break;
        };
        assert!(left >= last - 0.5, "only right, at {left}");
        assert!(left <= goal.x + 2.0, "never past its end");
        between += usize::from(left > want.x + 2.0 && left < goal.x - 2.0);
        last = left;
        if !more {
            break;
        }
    }
    assert!(between >= 3, "only {between} frames between the two places");
    assert!((last - goal.x).abs() <= 2.0, "the thumb arrives");
    assert!(
        m.settle((Some(2), None, false, None, false), shape).pixels
            == m.still((Some(2), None, false, None, false), shape).pixels
    );
    // A new choice mid-slide starts where the thumb has got to, not from the old rest.
    let mut n = Moving::new(pal);
    n.frame(0, REST, shape);
    n.frame(0, (Some(2), None, false, None, false), shape);
    n.frame(80, (Some(2), None, false, None, false), shape);
    let mid_tile = thumb_rect(n.r, n.tiles()[1]).x;
    let (bmp, _, more) = n.frame(0, (Some(1), None, false, None, false), shape);
    assert!(more, "the retargeted slide asks for more frames");
    let mid = thumb_left(&bmp).expect("a thumb is somewhere between");
    assert!(
        mid > want.x + 2.0 && mid < mid_tile + 2.0,
        "the thumb starts the new leg where it was ({mid}, bound {mid_tile})"
    );
    // A choice taken away: the thumb fades out where it was.
    let mut f = Moving::new(pal);
    f.frame(0, (Some(1), None, false, None, false), shape);
    let (bmp, _, more) = f.frame(0, (None, None, false, None, false), shape);
    assert!(more);
    assert!(thumb_left(&bmp).is_some(), "still showing where it was");
    let gone = f.settle((None, None, false, None, false), shape);
    assert!(gone.pixels == f.still((None, None, false, None, false), shape).pixels);
    assert!(
        run_of(&gone, thumb_y, pal.popup, 3).is_none(),
        "gone once it has faded"
    );
}

// ---- a sheet -----------------------------------------------------------------------------------

/// The five shapes (the standard first, for comparison) as columns; rest, hovered, pressed,
/// focused and disabled as rows; the mockup's own group ("Recommended | Size | Risk"), the
/// first option picked throughout. Light and dark, at scale 1 and 1.5.
/// `cargo test --release -p mdshared-ui chip_shape_sheet -- --ignored`, then open
/// `target/specimen/chip-shape-*.png`.
#[test]
#[ignore = "writes the specimen PNGs for visual review"]
fn chip_shape_sheet() {
    let (sheet_w, band, head, label_w, col) = (1426.0, 44.0, 50.0, 110.0, 260.0);
    let rows: [(&str, St); 5] = [
        ("rest", REST),
        ("hovered", (Some(0), Some(1), false, None, false)),
        ("pressed", (Some(0), Some(1), true, None, false)),
        ("focused", (Some(0), None, false, Some(1), false)),
        ("disabled", (Some(0), None, false, None, true)),
    ];
    let h = head + band * rows.len() as f32;
    let dir = std::env::var_os("SPECIMEN_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen")
        });
    for (name, pal) in [("light", LIGHT), ("dark", DARK)] {
        for (scale, tag) in [(1.0, "100"), (1.5, "150")] {
            let mut bmp = Bitmap::new((sheet_w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                p.fill(Rect::new(0.0, 0.0, sheet_w, h), pal.pane);
                for (c, s) in ChipShape::ALL.iter().enumerate() {
                    let x = label_w + c as f32 * col;
                    p.text(Face::Ui, 12.0, x, 22.0, s.label(), pal.text, col - 12.0);
                }
                let mut y = head;
                for (label, st) in rows {
                    p.text(Face::Ui, 12.0, 12.0, y + band / 2.0, label, pal.text, 90.0);
                    for (c, s) in ChipShape::ALL.iter().enumerate() {
                        let x = label_w + c as f32 * col;
                        let ch = if *s == ChipShape::Segmented {
                            34.0
                        } else {
                            28.0
                        };
                        let cy = y + band / 2.0;
                        let width = bar_width(&mut p, &LABELS).min(col - 28.0);
                        let r = Rect::new(x, cy - ch / 2.0, width, ch);
                        let (sel, hov, prs, foc, dis) = st;
                        draw_selector_shaped(&mut p, &pal, r, &LABELS, sel, hov, prs, foc, dis, *s);
                    }
                    y += band;
                }
            }
            bmp.write_png(&dir.join(format!("chip-shape-{name}-{tag}.png")))
                .unwrap();
        }
    }
}

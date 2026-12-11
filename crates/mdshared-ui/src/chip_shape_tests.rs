//! Tests for [`crate::chip_shape`] and the shaped selector: the numbers of each shape (from the
//! mockup's CSS), the pixels each shape draws, the plain selector pinned against the
//! `Standard` shape, the labels' contrast on the painted pixels, the focus ring and its gap,
//! the bounds a partial repaint needs, the thumb's motion and the hover fade, a group drawn
//! from the public parts, and a sheet.
//!
//! Pixels are sampled away from the labels (beside them in the box, or above them), so no
//! assertion depends on where a glyph lands.
//!
//! The sheet is `cargo test --release -p mdshared-ui chip_shape_sheet -- --ignored`, which
//! writes `target/specimen/chip-shape-{light,dark}-{100,150}.png`.

use super::*;
use crate::anim::{Animator, Clock, ManualClock, Policy, fluent};
use crate::control_shape::wash;
use crate::gfx::{Face, Gfx};
use crate::press_feedback::READABLE;
use crate::segments::{
    SEGMENT_PAD, Segment, SelectorLook, bar_width, bar_width_with, draw_selector,
    draw_selector_animated, draw_selector_animated_shaped, draw_selector_animated_shaped_with,
    draw_selector_animated_with, draw_selector_shaped, draw_selector_shaped_with,
    draw_selector_with, selector_rects, selector_rects_with,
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

/// The size the selector sets its labels at.
const TEXT: f32 = 13.0;

fn draw_page<T>(pal: &Palette, scale: f32, draw: impl FnOnce(&mut Painter) -> T) -> (Bitmap, T) {
    draw_on(pal, scale, PAGE, draw)
}

/// [`draw_page`] on a page of `size` logical px.
fn draw_on<T>(
    pal: &Palette,
    scale: f32,
    size: (u32, u32),
    draw: impl FnOnce(&mut Painter) -> T,
) -> (Bitmap, T) {
    let mut bmp = Bitmap::new(
        (size.0 as f32 * scale) as u32,
        (size.1 as f32 * scale) as u32,
    );
    let mut gfx = Gfx::new();
    let out = {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, size.0 as f32, size.1 as f32), pal.pane);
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

/// `ink` laid over `base` at `a`, as the painter lays a fill.
fn over(base: Rgb, ink: Rgb, a: f32) -> Rgb {
    painted(
        base,
        Paint {
            color: ink,
            alpha: a,
        },
    )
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

/// The mockup's `--sh`, the thumb shadow's alpha, dark then light.
fn sh_a(pal: &Palette) -> f32 {
    if pal.dark {
        0x73 as f32 / 255.0
    } else {
        0x29 as f32 / 255.0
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

/// The look of a state, high contrast off.
fn look(st: St) -> SelectorLook {
    let (_, _, pressed, focused, disabled) = st;
    SelectorLook {
        pressed,
        focused,
        disabled,
        high_contrast: false,
    }
}

/// A still shaped bar on the page; answers the bar's rectangle and the options' tiles.
fn shaped(pal: &Palette, shape: ChipShape, st: St) -> (Bitmap, Rect, Vec<Rect>) {
    let (sel, hov, ..) = st;
    let (bmp, (r, rects)) = draw_page(pal, 1.0, |p| {
        let r = bar_rect(p);
        let rects = draw_selector_shaped(p, pal, r, &LABELS, sel, hov, look(st), shape);
        (r, rects)
    });
    (bmp, r, rects)
}

fn same(a: &Bitmap, b: &Bitmap, what: &str) {
    assert_eq!((a.width, a.height), (b.width, b.height), "{what}");
    assert!(a.pixels == b.pixels, "{what}: the pictures differ");
}

/// The first and last column of the rows around `y` that hold `c` to within `by`.
fn run_of(bmp: &Bitmap, y: usize, c: Rgb, by: u8) -> Option<(usize, usize)> {
    for y in [y.saturating_sub(1), y, (y + 1).min(bmp.height as usize - 1)] {
        let xs: Vec<usize> = (0..bmp.width as usize)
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

/// The device pixels of `r` at `scale` as the painter rounds a rectangle (each edge to the
/// nearest pixel): first column, first row, end column, end row.
fn dev(r: Rect, scale: f32) -> (usize, usize, usize, usize) {
    let at = |v: f32| (v * scale).round().max(0.0) as usize;
    (at(r.x), at(r.y), at(r.right()), at(r.bottom()))
}

/// The track, every option's box at rest and the thumb under the picked option, from the
/// public parts: what the shaped selector paints under its labels and ring.
fn grounds_only(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    labels: &[&str],
    s: ChipShape,
    sel: Option<usize>,
) -> Vec<(Rect, ChipStyle)> {
    let tiles = selector_rects(p, r, labels);
    if let Some(t) = s.track(pal) {
        paint_chip_track(p, r, &t);
    }
    let mut out = Vec::new();
    for (k, tile) in tiles.iter().enumerate() {
        let style = s
            .style(pal, sel == Some(k), ChipState::default(), pal.pane)
            .unwrap();
        let b = s.option_box(r, *tile);
        paint_chip_box(p, b, &style);
        out.push((b, style));
    }
    if let (Some(th), Some(k)) = (s.thumb(pal), sel) {
        paint_chip_thumb(p, thumb_rect(r, tiles[k]), &th, 1.0, r);
    }
    out
}

/// A shaped bar drawn still twice, once whole and once as a partial repaint does it, clipped
/// with [`Painter::clip`] to [`ChipShape::bounds`] (the caller's own path: the clip rounds to
/// the nearest device pixel); the two must be the same picture.
#[allow(clippy::too_many_arguments)] // a page, a bar, a state and a name for the failure
fn repaint_holds(
    pal: &Palette,
    scale: f32,
    size: (u32, u32),
    r: Rect,
    labels: &[&str],
    st: St,
    s: ChipShape,
    what: &str,
) {
    let (sel, hov, ..) = st;
    let (full, _) = draw_on(pal, scale, size, |p| {
        draw_selector_shaped(p, pal, r, labels, sel, hov, look(st), s)
    });
    let (cut, _) = draw_on(pal, scale, size, |p| {
        let c = p.clip(s.bounds(r));
        draw_selector_shaped(p, pal, r, labels, sel, hov, look(st), s);
        p.restore(c);
    });
    same(&full, &cut, what);
}

/// Frames of a shaped bar drawn through two animators on one clock, one whole and one clipped
/// to [`ChipShape::bounds`] as [`repaint_holds`] clips; each frame is `ms` after the one
/// before, in the bar `r`, in the state `st`. Every frame must be the same picture.
fn repaint_holds_moving(
    pal: &Palette,
    scale: f32,
    size: (u32, u32),
    labels: &[&str],
    frames: &[(u64, Rect, St)],
    s: ChipShape,
    what: &str,
) {
    let mut full_anim = Animator::new();
    let mut clip_anim = Animator::new();
    let clock = ManualClock::new();
    for (n, &(ms, r, st)) in frames.iter().enumerate() {
        clock.advance_ms(ms);
        let (sel, hov, ..) = st;
        full_anim.begin_frame(clock.now());
        clip_anim.begin_frame(clock.now());
        let (full, _) = draw_on(pal, scale, size, |p| {
            draw_selector_animated_shaped(
                p,
                pal,
                &mut full_anim,
                "b",
                r,
                labels,
                sel,
                hov,
                look(st),
                s,
            )
        });
        let (cut, _) = draw_on(pal, scale, size, |p| {
            let c = p.clip(s.bounds(r));
            draw_selector_animated_shaped(
                p,
                pal,
                &mut clip_anim,
                "b",
                r,
                labels,
                sel,
                hov,
                look(st),
                s,
            );
            p.restore(c);
        });
        same(&full, &cut, &format!("{what}: frame {n} {st:?} in {r:?}"));
        full_anim.end_frame();
        clip_anim.end_frame();
    }
}

/// The middle row of a bar at (10, 10), [`H`] tall, as a pixel row.
const CY: usize = 27;

/// A row inside the thumb and the options' boxes, above the labels: 5 px into the bar.
const ABOVE_TEXT: usize = 15;

/// A row where the thumb's sides are straight (below its rounded corners) and no label reaches
/// yet: 9 px into the bar.
const THUMB_ROW: usize = 19;

// ---- the numbers -------------------------------------------------------------------------------

#[test]
fn names_round_trip_and_the_default_is_the_current_drawing() {
    assert_eq!(ChipShape::default(), ChipShape::Standard);
    // The order a page lists them in, their saved words and their labels, pinned.
    assert_eq!(
        ChipShape::ALL,
        [
            ChipShape::Standard,
            ChipShape::Pills,
            ChipShape::SoftPills,
            ChipShape::Segmented,
            ChipShape::Rectangles,
        ]
    );
    assert_eq!(
        ChipShape::ALL.map(ChipShape::name),
        ["standard", "pills", "soft", "segmented", "rectangles"]
    );
    assert_eq!(
        ChipShape::ALL.map(ChipShape::label),
        ["Standard", "Pills", "Soft pills", "Segmented", "Rectangles"]
    );
    for s in ChipShape::ALL {
        assert_eq!(ChipShape::from_name(s.name()), Some(s));
        assert_eq!(
            ChipShape::from_name(&format!("  {}  ", s.name().to_uppercase())),
            Some(s)
        );
    }
    assert_eq!(ChipShape::from_name("round"), None);
    assert!(ChipShape::Standard.is_standard());
    assert!(!ChipShape::Pills.is_standard());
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
        assert_eq!(ChipShape::Standard.thumb(pal), None);
        for s in SHAPES {
            assert!(
                s.style(pal, false, ChipState::default(), pal.pane)
                    .is_some()
            );
            assert_eq!(s.track(pal).is_some(), s == ChipShape::Segmented);
            assert_eq!(s.thumb(pal).is_some(), s == ChipShape::Segmented);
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
        assert_eq!((r.hover, r.press, r.gap, r.ring), (None, None, None, None));
        assert_eq!(r.ink, pal.text);
        assert!(!r.semibold);
        assert_eq!(r.ground, painted(pal.pane, w10));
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
        // Segmented: the option draws nothing; the track is wash 10% with corners 7; the thumb
        // is the popup colour with the mockup's shadow and highlight.
        let g = ChipShape::Segmented
            .style(pal, false, st, pal.pane)
            .unwrap();
        assert_eq!(g.fill, None);
        assert_eq!(g.edge, None);
        let t = ChipShape::Segmented.track(pal).unwrap();
        assert_eq!(t.radius, 7.0);
        assert_eq!(t.fill, w10);
        let th = ChipShape::Segmented.thumb(pal).unwrap();
        assert_eq!(th.radius, 4.0);
        assert_eq!(th.fill, pal.popup);
        assert_eq!(th.shadow, Shade::new(0.0, 1.0, 3.0, sh_a(pal)));
        assert_eq!(
            th.highlight,
            Paint {
                color: [255, 255, 255],
                alpha: hi_a(pal),
            }
        );
        // An option sits 3 px inside its tile on each side; a Segmented option 3 px inside the
        // track on the top and bottom, the tile's full width between two options and 3 px in
        // from the track's ends.
        let group = Rect::new(0.0, 0.0, 300.0, 34.0);
        let tile = Rect::new(50.0, 0.0, 80.0, 34.0);
        assert_eq!(chip_rect(group, tile), Rect::new(53.0, 0.0, 74.0, 34.0));
        assert_eq!(thumb_rect(group, tile), Rect::new(50.0, 3.0, 80.0, 28.0));
        let first = Rect::new(0.0, 0.0, 80.0, 34.0);
        let last = Rect::new(220.0, 0.0, 80.0, 34.0);
        assert_eq!(thumb_rect(group, first), Rect::new(3.0, 3.0, 77.0, 28.0));
        assert_eq!(thumb_rect(group, last), Rect::new(220.0, 3.0, 77.0, 28.0));
        assert_eq!(thumb_rect(group, group), Rect::new(3.0, 3.0, 294.0, 28.0));
        assert_eq!(
            ChipShape::Segmented.option_box(group, tile),
            thumb_rect(group, tile)
        );
        assert_eq!(
            ChipShape::Pills.option_box(group, tile),
            chip_rect(group, tile)
        );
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
        let soft = Paint {
            color: pal.accent,
            alpha: 0.24,
        };
        assert_eq!(s.fill, Some(soft));
        assert_eq!(
            s.edge,
            Some(Edge {
                color: pal.accent,
                alpha: 0.62,
                width: 1.0,
            })
        );
        assert!(!s.semibold);
        assert_eq!(s.ground, painted(pal.pane, soft));
        assert!(contrast(s.ink, s.ground) >= READABLE, "the soft ink reads");
        // Segmented: the ink on the thumb, nothing drawn by the option itself.
        let g = ChipShape::Segmented
            .style(pal, true, picked, pal.pane)
            .unwrap();
        assert_eq!(g.fill, None);
        assert_eq!(g.ink, pal.text);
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
        let hovered = ChipState {
            hovered: true,
            ..ChipState::default()
        };
        let held = ChipState {
            pressed: true,
            ..hovered
        };
        // A hovered unpicked chip takes a wash of 6% over its box; held, 10% more over that,
        // in every shape (Segmented over its track).
        let (w06, w10) = (wash(pal, W::W06), wash(pal, W::W10));
        for s in SHAPES {
            let hot = s.style(pal, false, hovered, pal.pane).unwrap();
            let down = s.style(pal, false, held, pal.pane).unwrap();
            assert_eq!((hot.hover, hot.press), (Some(w06), None), "{s:?}");
            assert_eq!((down.hover, down.press), (Some(w06), Some(w10)), "{s:?}");
        }
        let rest = ChipShape::Pills
            .style(pal, false, ChipState::default(), pal.pane)
            .unwrap();
        let hot = ChipShape::Pills
            .style(pal, false, hovered, pal.pane)
            .unwrap();
        let down = ChipShape::Pills.style(pal, false, held, pal.pane).unwrap();
        assert_eq!(hot.ground, painted(rest.ground, w06));
        assert_eq!(down.ground, painted(painted(rest.ground, w06), w10));
        // A picked chip takes neither, as the standard selector draws.
        for s in SHAPES {
            let picked_hot = s.style(pal, true, held, pal.pane).unwrap();
            assert_eq!((picked_hot.hover, picked_hot.press), (None, None), "{s:?}");
        }
        assert_eq!(
            ChipShape::Pills
                .style(pal, true, held, pal.pane)
                .unwrap()
                .ground,
            pal.accent
        );
        // The ring: the accent, solid, 2 px, outside a 1 px gap of the ground's colour.
        let focused = ChipState {
            focused: true,
            ..ChipState::default()
        };
        let f = ChipShape::Rectangles
            .style(pal, false, focused, pal.pane)
            .unwrap();
        let ring = f.ring.unwrap();
        assert_eq!(
            (ring.color, ring.alpha, ring.width),
            (pal.accent, 1.0, crate::focus::RING)
        );
        let gap = f.gap.unwrap();
        assert_eq!((gap.color, gap.alpha, gap.width), (pal.pane, 1.0, 1.0));
        let g = ChipShape::Segmented
            .style(pal, false, focused, pal.pane)
            .unwrap();
        assert_eq!(g.gap.unwrap().color, painted(pal.pane, w10), "the track");
        // Disabled drops all of them; the ground is the rest fill's.
        let off = ChipState {
            hovered: true,
            pressed: true,
            focused: true,
            disabled: true,
        };
        let p = ChipShape::Pills.style(pal, false, off, pal.pane).unwrap();
        assert_eq!((p.hover, p.press, p.gap, p.ring), (None, None, None, None));
        assert_eq!(p.ground, painted(pal.pane, w06));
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
                let (sel, hov, _, _, dis) = st;
                let hover = if dis { None } else { hov };
                let (plain, plain_rects) = draw_page(pal, scale, |p| {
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
                        look(st),
                        ChipShape::Standard,
                    )
                });
                same(&plain, &shaped, "selector");
                assert_eq!(rects, plain_rects, "the hits are the plain selector's");
                let (plain_a, plain_rects) = draw_page(pal, scale, |p| {
                    let r = bar_rect(p);
                    let mut anim = Animator::new();
                    draw_selector_animated(p, pal, &mut anim, "s", r, &LABELS, sel, hover)
                });
                let (shaped_a, rects) = draw_page(pal, scale, |p| {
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
                        look(st),
                        ChipShape::Standard,
                    )
                });
                same(&plain_a, &shaped_a, "animated selector");
                assert_eq!(rects, plain_rects, "the animated hits too");
            }
        }
    }
}

#[test]
fn every_shape_keeps_the_selectors_hit_rectangles() {
    let counts = [
        Segment::new("Apps").with_count(27),
        Segment::new("Files").with_count(3),
    ];
    for pal in [&DARK, &LIGHT] {
        for s in SHAPES {
            for st in STATES {
                let (sel, hov, ..) = st;
                let (_, (want, got)) = draw_page(pal, 1.25, |p| {
                    let r = bar_rect(p);
                    let want = selector_rects(p, r, &LABELS);
                    (
                        want,
                        draw_selector_shaped(p, pal, r, &LABELS, sel, hov, look(st), s),
                    )
                });
                assert_eq!(got, want, "{s:?} {st:?}");
            }
            let (_, (want, got)) = draw_page(pal, 1.0, |p| {
                let r = Rect::new(10.0, 10.0, bar_width_with(p, &counts), H);
                let want = selector_rects_with(p, r, &counts);
                (
                    want,
                    draw_selector_shaped_with(p, pal, r, &counts, Some(0), None, look(REST), s),
                )
            });
            assert_eq!(got, want, "{s:?} with counts");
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
                look(REST),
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
                look(REST),
                ChipShape::Standard,
            )
        });
        same(&plain_a, &shaped_a, "animated counts");
    }
}

#[test]
fn a_count_is_drawn_after_its_label_in_the_shapes_count_ink() {
    // Read at scale 2, where the figures' stems cover whole pixels: the strongest pixel of the
    // count is its ink. The count is looked for to the right of the label (past half the gap
    // between them), so no pixel of the label is read.
    let scale = 2.0;
    let segs = [
        Segment::new("Apps").with_count(27),
        Segment::new("Files").with_count(31),
    ];
    for pal in [&DARK, &LIGHT] {
        for s in SHAPES {
            for (k, picked) in [(0, true), (1, false)] {
                for disabled in [false, true] {
                    let st = (Some(0), None, false, None, disabled);
                    let (bmp, (r, rects, lw, count_w)) = draw_page(pal, scale, |p| {
                        let r = Rect::new(10.0, 10.0, bar_width_with(p, &segs), H);
                        let rects =
                            draw_selector_shaped_with(p, pal, r, &segs, Some(0), None, look(st), s);
                        let face = if picked
                            && !disabled
                            && matches!(s, ChipShape::Pills | ChipShape::Rectangles)
                        {
                            Face::Semibold
                        } else {
                            Face::Ui
                        };
                        let lw = p.measure(face, TEXT, segs[k].label());
                        let count_w = p.measure(Face::Ui, TEXT, &segs[k].count_text().unwrap());
                        (r, rects, lw, count_w)
                    });
                    let state = ChipState {
                        disabled,
                        ..ChipState::default()
                    };
                    let style = s.style(pal, picked, state, pal.pane).unwrap();
                    let b = s.option_box(r, rects[k]);
                    // The pair is centred in the box; the count's slot is at least its own width.
                    let pair = lw + 6.0 + count_w;
                    let from = b.x + (b.w - pair) / 2.0 + lw + 3.0;
                    let ground = pixel(
                        &bmp,
                        ((b.x + 6.0) * scale) as usize,
                        (CY as f32 * scale) as usize,
                    );
                    let (mut best, mut most, mut inked) = (ground, 0.0f32, 0);
                    // Rows round the middle and short of the box's end, inside a pill's round end.
                    for y in
                        ((CY as f32 - 8.0) * scale) as usize..((CY as f32 + 9.0) * scale) as usize
                    {
                        for x in (from * scale) as usize..((b.right() - 8.0) * scale) as usize {
                            let px = pixel(&bmp, x, y);
                            let c = contrast(px, ground);
                            inked += usize::from(c >= 1.5);
                            if c > most {
                                (best, most) = (px, c);
                            }
                        }
                    }
                    let what = format!("{s:?} picked={picked} disabled={disabled} {:?}", pal.dark);
                    assert!(inked >= 12, "{what}: the count is drawn ({inked} pixels)");
                    assert!(
                        near(best, style.count, 6),
                        "{what}: the count's ink is {:?}, not the style's {:?}",
                        best,
                        style.count
                    );
                    assert!(
                        contrast(style.count, ground) >= READABLE,
                        "{what}: and it reads on the painted ground"
                    );
                }
            }
        }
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
                    look((Some(0), Some(1), true, Some(1), false)),
                    s,
                )
            });
            same(&plain, &shaped, &format!("{s:?} under high contrast"));
        }
    }
}

#[test]
fn the_callers_high_contrast_flag_draws_the_standard_look_on_any_palette() {
    // A palette made from the system's colours is not one of the toolkit's two; the caller's
    // flag is what says high contrast is on.
    for pal in [&DARK, &LIGHT] {
        for s in SHAPES {
            let hc = SelectorLook {
                high_contrast: true,
                ..look((Some(0), Some(1), true, Some(1), false))
            };
            let (plain, _) = draw_page(pal, 1.0, |p| {
                let r = bar_rect(p);
                draw_selector(p, pal, r, &LABELS, Some(0), Some(1))
            });
            let (shaped, _) = draw_page(pal, 1.0, |p| {
                let r = bar_rect(p);
                draw_selector_shaped(p, pal, r, &LABELS, Some(0), Some(1), hc, s)
            });
            same(&plain, &shaped, &format!("{s:?} with the flag"));
            let (plain_a, _) = draw_page(pal, 1.0, |p| {
                let r = bar_rect(p);
                let mut anim = Animator::new();
                draw_selector_animated(p, pal, &mut anim, "s", r, &LABELS, Some(0), Some(1))
            });
            let (shaped_a, _) = draw_page(pal, 1.0, |p| {
                let r = bar_rect(p);
                let mut anim = Animator::new();
                draw_selector_animated_shaped(
                    p,
                    pal,
                    &mut anim,
                    "s",
                    r,
                    &LABELS,
                    Some(0),
                    Some(1),
                    hc,
                    s,
                )
            });
            same(
                &plain_a,
                &shaped_a,
                &format!("{s:?} animated, with the flag"),
            );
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
    let busy = look((Some(0), Some(1), true, Some(0), false));
    for s in SHAPES {
        for r in bad {
            let (got, rects) = draw_page(pal, 1.0, |p| {
                draw_selector_shaped(p, pal, r, &LABELS, Some(0), Some(1), busy, s)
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
                    busy,
                    s,
                )
            });
            assert!(rects.is_empty());
            same(&blank, &got, "an animated rectangle that cannot be drawn");
            let b = s.bounds(r);
            let bits = |r: Rect| (r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits());
            assert_eq!(bits(b), bits(r), "{s:?}: a bad bar bounds itself");
        }
        // A tiny bar, and a number that is not a number where one is asked, must not panic.
        let _ = draw_page(pal, 1.5, |p| {
            let r = Rect::new(2.0, 2.0, 30.0, 12.0);
            draw_selector_shaped(p, pal, r, &LABELS, Some(0), None, look(REST), s);
            if let Some(t) = s.track(pal) {
                paint_chip_track(p, r, &t);
            }
            let st = s
                .style(
                    pal,
                    false,
                    ChipState {
                        focused: true,
                        ..ChipState::default()
                    },
                    pal.pane,
                )
                .unwrap();
            paint_chip_box(p, Rect::new(f32::NAN, 0.0, 4.0, 4.0), &st);
            paint_chip_ring(p, Rect::new(0.0, f32::NAN, 4.0, 4.0), &st);
            paint_chip_box(p, r, &st);
            paint_chip_ring(p, r, &st);
            if let Some(th) = ChipShape::Segmented.thumb(pal) {
                paint_chip_thumb(p, thumb_rect(r, r), &th, 0.5, r);
                paint_chip_thumb(p, thumb_rect(r, r), &th, f32::NAN, r);
                paint_chip_thumb(p, Rect::new(0.0, 0.0, f32::NAN, 4.0), &th, 1.0, r);
            }
            Vec::<Rect>::new()
        });
    }
}

#[test]
fn a_segmented_tile_with_non_finite_columns_draws_no_thumb() {
    let bar = Rect::new(10.0, 10.0, 120.0, H);
    let thumb = ChipShape::Segmented.thumb(&LIGHT).unwrap();
    let (blank, ()) = draw_page(&LIGHT, 1.0, |_| ());
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for tile in [
            Rect::new(bad, bar.y, 40.0, bar.h),
            Rect::new(30.0, bar.y, bad, bar.h),
        ] {
            let (got, ()) = draw_page(&LIGHT, 1.0, |p| {
                paint_chip_thumb(p, thumb_rect(bar, tile), &thumb, 1.0, bar);
            });
            same(&blank, &got, &format!("non-finite tile {tile:?}"));
        }
    }
}

// ---- the pixels --------------------------------------------------------------------------------

#[test]
fn a_rectangle_chip_is_a_washed_box_with_a_stronger_edge_and_a_pill_is_round() {
    for pal in [&DARK, &LIGHT] {
        let a = w(pal, 1);
        let fill = over(pal.pane, wash_ink(pal), a);
        let edge = over(fill, wash_ink(pal), a);
        // Rectangles: the interior is the wash 10% fill (sampled beside the label), the edge a
        // wash 10% over it.
        let (bmp, b) = draw_page(pal, 1.0, |p| {
            let mut r = bar_rect(p);
            // Put the second box a sixteenth of a pixel past a column whatever the first label's
            // width. The painter rounds that edge back to the column.
            let left = r.x + bar_width(p, &LABELS[..1]) + SIDE_PAD;
            r.x += left.floor() + 0.0625 - left;
            let rects = draw_selector_shaped(
                p,
                pal,
                r,
                &LABELS,
                Some(0),
                None,
                look(REST),
                ChipShape::Rectangles,
            );
            chip_rect(r, rects[1])
        });
        let (bx, by, _, _) = dev(b, 1.0);
        let side = bx + 6;
        assert!(near(pixel(&bmp, side, CY), fill, 1), "rect interior");
        assert!(near(pixel(&bmp, side, by), edge, 2), "rect edge");
        assert_eq!(pixel(&bmp, side, by - 1), pal.pane, "nothing above");
        // The box's corner is rounded away.
        assert!(near(pixel(&bmp, bx, by), pal.pane, 4), "rect corner");
        assert!(near(pixel(&bmp, bx + 3, by + 3), fill, 3), "rect corner in");
        // Pills: the fill is wash 6%, and the round ends leave the ground at the corners.
        let (bmp, r, rects) = shaped(pal, ChipShape::Pills, REST);
        let b = chip_rect(r, rects[1]);
        let fill06 = over(pal.pane, wash_ink(pal), w(pal, 0));
        assert!(
            near(pixel(&bmp, (b.x + 6.0) as usize, CY), fill06, 1),
            "pill fill"
        );
        assert!(
            near(
                pixel(&bmp, (b.x + 1.0) as usize, (b.y + 1.0) as usize),
                pal.pane,
                4
            ),
            "pill corner round"
        );
        assert!(
            near(
                pixel(&bmp, (b.x + 11.0) as usize, (b.y + 11.0) as usize),
                fill06,
                3
            ),
            "pill corner in"
        );
    }
}

#[test]
fn a_picked_rectangle_is_accent_filled_and_sets_its_label_in_the_semibold_face() {
    for pal in [&DARK, &LIGHT] {
        let (bmp, r, rects) = shaped(pal, ChipShape::Rectangles, REST);
        let b = chip_rect(r, rects[0]);
        // The fill is the accent, beside the label and at the box's top (picked has no edge).
        assert_eq!(pixel(&bmp, (b.x + 6.0) as usize, CY), pal.accent);
        assert_eq!(pixel(&bmp, (b.x + 6.0) as usize, b.y as usize), pal.accent);
        // The unpicked option next to it still has the wash beside its label.
        let b1 = chip_rect(r, rects[1]);
        assert!(near(
            pixel(&bmp, (b1.x + 6.0) as usize, CY),
            over(pal.pane, wash_ink(pal), w(pal, 1)),
            1
        ));
        // The picked label is set in the semibold face: a bar of the one option, picked, is
        // pixel for pixel the accent box and the label drawn in the semibold face (and is
        // not the label drawn in the regular face, which measures differently).
        let wide = {
            let mut probe = Bitmap::new(8, 8);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut probe, &mut gfx, 1.0);
            p.measure(Face::Semibold, TEXT, "Recommended") + 2.0 * SEGMENT_PAD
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
                look(REST),
                ChipShape::Rectangles,
            )
        });
        let box_r = chip_rect(tile, tile);
        let semi = draw_page(pal, 1.0, |p| {
            p.rbox(box_r, 4.0, pal.accent);
            p.text_center(Face::Semibold, TEXT, box_r, "Recommended", pal.on_accent);
        })
        .0;
        let ui = draw_page(pal, 1.0, |p| {
            p.rbox(box_r, 4.0, pal.accent);
            p.text_center(Face::Ui, TEXT, box_r, "Recommended", pal.on_accent);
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
        // At rest: the ground beside the label, an edge of wash 16% along the top.
        let (bmp, r, rects) = shaped(pal, ChipShape::SoftPills, REST);
        let b = chip_rect(r, rects[1]);
        let side = (b.x + 6.0) as usize;
        assert_eq!(pixel(&bmp, side, CY), pal.pane, "no fill");
        let top = (b.cx() as usize, b.y as usize);
        assert!(
            near(
                pixel(&bmp, top.0, top.1),
                over(pal.pane, wash_ink(pal), w(pal, 2)),
                3
            ),
            "edge wash 16%"
        );
        // Picked: the accent at 24% over the ground, and its edge over that.
        let st = ChipShape::SoftPills
            .style(pal, true, ChipState::default(), pal.pane)
            .unwrap();
        let b = chip_rect(r, rects[0]);
        let ground = over(pal.pane, pal.accent, 0.24);
        assert_eq!(pixel(&bmp, (b.x + 6.0) as usize, CY), ground);
        assert_eq!(st.ground, ground, "the style's ground is the painted pixel");
        assert!(
            near(
                pixel(&bmp, b.cx() as usize, b.y as usize),
                mix(ground, pal.accent, 0.62),
                4
            ),
            "picked edge accent 62%"
        );
        // The label is drawn in the ink the style names.
        let ink = st.ink;
        let mut hits = 0;
        for x in (b.x as usize + 4)..(b.right() as usize - 4) {
            for y in (b.y as usize + 4)..(b.bottom() as usize - 4) {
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
        let (bmp, r, rects) = shaped(pal, ChipShape::Segmented, REST);
        // The track fills the whole bar: beside an unpicked option's label, and the strip
        // above the options, far from the thumb and its shadow.
        let b1 = thumb_rect(r, rects[1]);
        assert_eq!(pixel(&bmp, (b1.x + 6.0) as usize, CY), track);
        assert_eq!(
            pixel(&bmp, rects[2].cx() as usize, 11),
            track,
            "the track reaches the top"
        );
        // The thumb is the popup colour, under the picked option, 3 px inside the track.
        let thumb = thumb_rect(r, rects[0]);
        assert_eq!(
            pixel(&bmp, (thumb.x + 6.0) as usize, ABOVE_TEXT),
            pal.popup,
            "the thumb"
        );
        assert_eq!(
            pixel(&bmp, (b1.x + 6.0) as usize, ABOVE_TEXT),
            track,
            "no thumb under the others"
        );
        // The highlight: the thumb's top row is the popup lightened by --hi.
        assert!(
            near(
                pixel(&bmp, (thumb.x + 10.0) as usize, thumb.y as usize),
                over(pal.popup, [255, 255, 255], hi_a(pal)),
                1
            ),
            "the top highlight"
        );
        // The shadow, `0 1px 3px`: a Gaussian of deviation 1.5 under the box moved 1 px down,
        // so the row just under the thumb is about 63% shaded and the next about 37%, and
        // far from the thumb the track is untouched.
        let x = (thumb.x + 10.0) as usize;
        let row = thumb.bottom() as usize;
        for (y, k) in [(row, 0.63), (row + 1, 0.37)] {
            let got = pixel(&bmp, x, y)[0] as f32;
            let want = track[0] as f32 * (1.0 - sh_a(pal) * k);
            assert!(
                (got - want).abs() <= 3.0,
                "{:?}: the shadow {y} rows down is {got}, about {want}",
                pal.dark
            );
            assert_eq!(
                pixel(&bmp, (b1.x + 6.0) as usize, y),
                track,
                "and it is the thumb's"
            );
        }
        // Hover: the hovered option's box takes a wash of 6% over the track.
        let (hot, hr, hrects) = shaped(
            pal,
            ChipShape::Segmented,
            (Some(0), Some(1), false, None, false),
        );
        let hb = thumb_rect(hr, hrects[1]);
        assert_eq!(
            pixel(&hot, (hb.x + 6.0) as usize, CY),
            over(track, wash_ink(pal), w(pal, 0)),
            "hover wash"
        );
        assert!(
            contrast(pixel(&hot, (hb.x + 6.0) as usize, CY), track) > 1.1,
            "a hover that shows on the track"
        );
        // The thumb is still there, untouched.
        assert_eq!(pixel(&hot, (thumb.x + 6.0) as usize, ABOVE_TEXT), pal.popup);
    }
}

#[test]
fn the_segmented_end_options_keep_the_tracks_padding_and_their_hits() {
    for pal in [&DARK, &LIGHT] {
        let track = over(pal.pane, wash_ink(pal), w(pal, 1));
        for (pick, end) in [(0usize, true), (2, false)] {
            let (bmp, r, rects) = shaped(
                pal,
                ChipShape::Segmented,
                (Some(pick), None, false, None, false),
            );
            let t = thumb_rect(r, rects[pick]);
            // The track's last column at that end is the track (the thumb's shadow, 2 px and
            // more away, darkens it a few levels at most), and the thumb's first whole column
            // is 2 px further in, past a column it only partly covers.
            if end {
                assert_eq!(t.x, r.x + TRACK_PAD, "the first thumb starts 3 px in");
                let px = pixel(&bmp, r.x as usize, CY);
                assert!(near(px, track, 7), "the track's end: {px:?}");
                assert!(pixel(&bmp, r.x as usize + 2, CY) != pal.popup);
            } else {
                assert!(
                    (t.right() - (r.right() - TRACK_PAD)).abs() < 0.01,
                    "the last ends 3 px in"
                );
                let x = r.right().floor() as usize - 1;
                let px = pixel(&bmp, x, CY);
                assert!(near(px, track, 7), "the track's end: {px:?}");
                assert!(pixel(&bmp, x - 1, CY) != pal.popup);
            }
            assert_eq!(pixel(&bmp, (t.x + 3.0) as usize, ABOVE_TEXT), pal.popup);
            // The hits are the selector's, the ends included.
            let (_, want) = draw_page(pal, 1.0, |p| selector_rects(p, r, &LABELS));
            assert_eq!(rects, want);
            assert_eq!(rects[0].x, r.x);
            assert!((rects[2].right() - r.right()).abs() < 0.01);
        }
    }
}

#[test]
fn the_thumbs_highlight_follows_its_rounded_corners() {
    for pal in [&DARK, &LIGHT] {
        let style = ChipShape::Segmented.thumb(pal).unwrap();
        let bare = ThumbStyle {
            highlight: Paint {
                alpha: 0.0,
                ..style.highlight
            },
            ..style
        };
        let r = Rect::new(10.0, 10.0, 120.0, H);
        let t = thumb_rect(r, Rect::new(10.0, 10.0, 60.0, H));
        let draw = |s: &ThumbStyle| {
            draw_page(pal, 1.0, |p| {
                paint_chip_track(p, r, &ChipShape::Segmented.track(pal).unwrap());
                paint_chip_thumb(p, t, s, 1.0, r);
            })
            .0
        };
        let (lit, plain) = (draw(&style), draw(&bare));
        let (x0, y0, x1) = (t.x as usize, t.y as usize, t.right().ceil() as usize - 1);
        // The corner pixels lie outside the rounded outline: the highlight leaves them.
        for x in [x0, x1] {
            let (a, b) = (pixel(&lit, x, y0), pixel(&plain, x, y0));
            assert!(
                near(a, b, 2),
                "{:?} corner {x}: {a:?} against {b:?}",
                pal.dark
            );
        }
        // Along the top, it is there.
        let mid = t.cx() as usize;
        assert_eq!(
            pixel(&lit, mid, y0),
            over(pal.popup, [255, 255, 255], hi_a(pal)),
            "the highlight along the top"
        );
        // And only in the top row.
        assert_eq!(pixel(&lit, mid, y0 + 1), pal.popup);
        // At each corner it bends down with the outline: in the rows under the top one, in
        // the two columns at the thumb's side, it lights a pixel (a straight strip along the
        // top would not).
        let rad = RADIUS as usize;
        for xs in [[x0, x0 + 1], [x1 - 1, x1]] {
            let bent = (y0 + 1..=y0 + rad).any(|y| {
                xs.iter()
                    .any(|&x| !near(pixel(&lit, x, y), pixel(&plain, x, y), 2))
            });
            assert!(
                bent,
                "{:?}: the highlight follows the corner at {xs:?}",
                pal.dark
            );
        }
    }
}

#[test]
fn the_thumbs_highlight_lights_no_pixel_outside_its_fill_at_fractional_origins() {
    // The fill is snapped to device pixels as the painter snaps a box; the highlight is cut
    // from the same outline, so no pixel the fill leaves bare is lit, and the top is lit.
    for pal in [&DARK, &LIGHT] {
        let style = ChipShape::Segmented.thumb(pal).unwrap();
        let bare = ThumbStyle {
            highlight: Paint {
                alpha: 0.0,
                ..style.highlight
            },
            ..style
        };
        for scale in [1.0, 1.25, 1.5] {
            for (x, y) in [(10.3, 13.6), (10.6, 13.4), (10.5, 13.5), (10.0, 13.0)] {
                let t = Rect::new(x, y, 60.3, 28.0);
                let track = Rect::new(x - TRACK_PAD, y - TRACK_PAD, 80.0, 34.0);
                let draw = |s: &ThumbStyle| {
                    draw_page(pal, scale, |p| {
                        paint_chip_track(p, track, &ChipShape::Segmented.track(pal).unwrap());
                        paint_chip_thumb(p, t, s, 1.0, track);
                    })
                    .0
                };
                let (lit, plain) = (draw(&style), draw(&bare));
                // Where the fill lies: the same box painted white on black.
                let mut cover = Bitmap::new(lit.width, lit.height);
                {
                    let mut gfx = Gfx::new();
                    let mut p = Painter::new(&mut cover, &mut gfx, scale);
                    p.fill(Rect::new(0.0, 0.0, PAGE.0 as f32, PAGE.1 as f32), [0; 3]);
                    p.rbox(t, style.radius, [255; 3]);
                }
                let what = format!("x{scale} at ({x}, {y}) dark={}", pal.dark);
                for yy in 0..lit.height as usize {
                    for xx in 0..lit.width as usize {
                        if pixel(&cover, xx, yy) == [0; 3] {
                            assert_eq!(
                                pixel(&lit, xx, yy),
                                pixel(&plain, xx, yy),
                                "{what}: the highlight lights ({xx}, {yy}), outside the fill"
                            );
                        }
                    }
                }
                // The first row the fill covers wholly, in the middle, is lit: the highlight
                // whole over the thumb (over the light palette's white popup that is the popup
                // itself; over the dark one, a lighter grey).
                let mid = (t.cx() * scale) as usize;
                let top = (0..lit.height as usize)
                    .find(|&yy| pixel(&cover, mid, yy) == [255; 3])
                    .unwrap();
                let want = over(pixel(&plain, mid, top), [255; 3], hi_a(pal));
                assert!(
                    near(pixel(&lit, mid, top), want, 1),
                    "{what}: the top is lit: {:?}, not {want:?}",
                    pixel(&lit, mid, top)
                );
                if pal.dark {
                    assert!(!near(want, pal.popup, 2), "{what}: a highlight that shows");
                }
            }
        }
    }
}

#[test]
fn the_focus_ring_lies_outside_a_ground_coloured_gap_around_the_focused_options_box() {
    for pal in [&DARK, &LIGHT] {
        // Focused on the second option, unpicked: the gap is the 1 px just outside its box,
        // the ring the 2 px outside that.
        let (bmp, r, rects) = shaped(
            pal,
            ChipShape::Rectangles,
            (Some(0), None, false, Some(1), false),
        );
        let b = chip_rect(r, rects[1]);
        let ring_px = (b.x - 3.0).ceil() as usize;
        assert!(near(pixel(&bmp, ring_px, CY), pal.accent, 2), "ring");
        let gap_px = (b.x - 1.0).ceil() as usize;
        if b.x.fract() == 0.0 {
            assert_eq!(pixel(&bmp, gap_px, CY), pal.pane, "the gap");
        }
        assert_eq!(
            pixel(&bmp, (b.x - 4.0).floor() as usize, CY),
            pal.pane,
            "and the ring is only 2 px wide"
        );
        // The box's own edge, not the ring, is on the box.
        let fill = over(pal.pane, wash_ink(pal), w(pal, 1));
        assert!(
            near(
                pixel(&bmp, (b.x + 6.0) as usize, b.y as usize),
                over(fill, wash_ink(pal), w(pal, 1)),
                2
            ),
            "not over the chip"
        );
    }
}

#[test]
fn a_focused_picked_chip_shows_its_ring_apart_from_its_fill_in_every_shape() {
    // The first option is picked and focused; its box starts 3 px into the bar at x = 13, so
    // the ring is pixels 10 and 11, the gap pixel 12, and the box from 13.
    for pal in [&DARK, &LIGHT] {
        for s in SHAPES {
            let (bmp, r, rects) = shaped(pal, s, (Some(0), None, false, Some(0), false));
            let b = s.option_box(r, rects[0]);
            assert_eq!(b.x, 13.0, "{s:?}");
            let st = s
                .style(
                    pal,
                    true,
                    ChipState {
                        focused: true,
                        ..ChipState::default()
                    },
                    pal.pane,
                )
                .unwrap();
            let what = format!("{s:?} {}", if pal.dark { "dark" } else { "light" });
            let outside = pixel(&bmp, 9, CY);
            let ring = pixel(&bmp, 11, CY);
            let gap = pixel(&bmp, 12, CY);
            let fill = pixel(&bmp, 15, CY);
            assert_eq!(outside, pal.pane, "{what}: the pane outside the ring");
            assert!(near(ring, pal.accent, 2), "{what}: the ring {ring:?}");
            // (A pill's ring is round: its outer pixel is not quite whole.)
            let outer = pixel(&bmp, 10, CY);
            assert!(
                contrast(outer, pal.pane) >= 3.0,
                "{what}: 2 px of it, {outer:?}"
            );
            // (Round, a pill's ring and gap leave the gap pixel a few levels off.)
            assert!(
                near(gap, st.gap.unwrap().color, 12),
                "{what}: the gap is the ground's colour, {gap:?}"
            );
            assert!(
                contrast(ring, outside) >= 3.0,
                "{what}: the ring on the pane"
            );
            assert!(contrast(ring, gap) >= 3.0, "{what}: the ring on the gap");
            if matches!(s, ChipShape::Pills | ChipShape::Rectangles) {
                assert_eq!(fill, pal.accent, "{what}");
                assert!(
                    contrast(gap, fill) >= 3.0,
                    "{what}: the gap sets the ring apart from the accent fill"
                );
            } else {
                assert!(fill != ring, "{what}");
            }
        }
    }
}

#[test]
fn the_ring_is_painted_after_every_option_so_no_neighbour_covers_it() {
    // Segmented, focused on the middle option: its ring lies over its neighbours, the picked
    // first one (under the thumb) and the hovered last one (under its hover wash).
    for pal in [&DARK, &LIGHT] {
        let (bmp, r, rects) = shaped(
            pal,
            ChipShape::Segmented,
            (Some(0), Some(2), true, Some(1), false),
        );
        let b = thumb_rect(r, rects[1]);
        let left = (b.x - 3.0).ceil() as usize;
        let right = (b.right() + 1.0).ceil() as usize;
        for x in [left, right] {
            assert!(
                near(pixel(&bmp, x, CY), pal.accent, 2),
                "{:?}: the ring at {x} is {:?}",
                pal.dark,
                pixel(&bmp, x, CY)
            );
        }
        // Along the top too, over the track's padding.
        assert!(near(pixel(&bmp, b.cx() as usize, 11), pal.accent, 2));
    }
}

#[test]
fn a_disabled_group_drops_the_hover_the_press_and_the_ring_and_quiets_the_ink() {
    for pal in [&DARK, &LIGHT] {
        for s in SHAPES {
            // Disabled with everything on draws as disabled with everything off.
            let (all_on, _, _) = shaped(pal, s, (Some(0), Some(1), true, Some(1), true));
            let (all_off, _, _) = shaped(pal, s, (Some(0), None, false, None, true));
            same(&all_on, &all_off, "disabled drops hover, press and ring");
        }
        // The picked box is the quiet accent; the labels are faded from the text ink but not
        // below 4.5:1.
        let (bmp, r, rects) = shaped(
            pal,
            ChipShape::Rectangles,
            (Some(0), None, false, None, true),
        );
        let b = chip_rect(r, rects[0]);
        assert_eq!(
            pixel(&bmp, (b.x + 6.0) as usize, CY),
            mix(pal.field, pal.accent, 0.4),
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

#[test]
fn narrow_chips_keep_their_labels_inside_their_boxes() {
    // A bar of 60 px: the first option takes it all and its label is elided. The 3 px of
    // gutter at each side of its tile, outside its box, stay the pane.
    for pal in [&DARK, &LIGHT] {
        for s in [
            ChipShape::Pills,
            ChipShape::SoftPills,
            ChipShape::Rectangles,
        ] {
            for picked in [None, Some(0)] {
                let (bmp, (r, rects)) = draw_page(pal, 1.0, |p| {
                    let r = Rect::new(10.0, 10.0, 60.0, 28.0);
                    let rects =
                        draw_selector_shaped(p, pal, r, &LABELS, picked, None, look(REST), s);
                    (r, rects)
                });
                assert_eq!(rects[0], r, "the first tile takes the bar");
                for y in 10..38 {
                    for x in (10..13).chain(67..70) {
                        assert_eq!(
                            pixel(&bmp, x, y),
                            pal.pane,
                            "{s:?} picked={picked:?}: ink in the gutter at ({x}, {y})"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn an_option_narrower_than_an_ellipsis_keeps_its_ellipsis_inside_its_text_area() {
    // An ellipsis is drawn whole from the area's left even when it does not fit. Leave room
    // for half its measured advance after the shape's padding and check that the clip is used.
    for pal in [&DARK, &LIGHT] {
        for s in SHAPES {
            for scale in [1.0, 1.5] {
                let (_, (r, ellipsis)) = draw_page(pal, scale, |p| {
                    let ellipsis = p.measure(Face::Ui, TEXT, "\u{2026}");
                    let first_two = bar_width(p, &LABELS[..2]);
                    let tile = Rect::new(10.0 + first_two, 10.0, 12.0, H);
                    let bar = Rect::new(10.0, 10.0, first_two + tile.w, H);
                    let style = s.style(pal, false, ChipState::default(), pal.pane).unwrap();
                    let padding = tile.w - style.text_area(s.option_box(bar, tile)).w;
                    let r = Rect::new(bar.x, bar.y, first_two + padding + ellipsis / 2.0, H);
                    (r, ellipsis)
                });
                let (full, _) = draw_page(pal, scale, |p| {
                    draw_selector_shaped(p, pal, r, &LABELS, Some(0), None, look(REST), s)
                });
                let (bg, boxes) =
                    draw_page(pal, scale, |p| grounds_only(p, pal, r, &LABELS, s, Some(0)));
                let (b, style) = boxes[2];
                let area = style.text_area(b);
                let what = format!("{s:?} x{scale} dark={}", pal.dark);
                assert!(
                    area.w > 0.0 && area.w < ellipsis,
                    "{what}: an area of {} for an ellipsis of {ellipsis}",
                    area.w
                );
                let (x0, y0, x1, y1) = dev(area, scale);
                let (unclipped, _) = draw_page(pal, scale, |p| {
                    p.text(
                        Face::Ui,
                        TEXT,
                        area.x,
                        area.cy(),
                        "\u{2026}",
                        style.ink,
                        f32::INFINITY,
                    )
                });
                assert!(
                    (y0..y1).any(|y| (x1..unclipped.width as usize)
                        .any(|x| pixel(&unclipped, x, y) != pal.pane)),
                    "{what}: the unclipped ellipsis reaches past the text area"
                );
                // Scan from the end of the preceding label's clip, including the whole last
                // option and the pixels to its right.
                let (_, _, from, _) = dev(boxes[1].1.text_area(boxes[1].0), scale);
                let mut inked = 0;
                for y in 0..full.height as usize {
                    for x in from..full.width as usize {
                        if pixel(&full, x, y) != pixel(&bg, x, y) {
                            inked += 1;
                            assert!(
                                (x0..x1).contains(&x) && (y0..y1).contains(&y),
                                "{what}: ink at ({x}, {y}), outside the area {area:?}"
                            );
                        }
                    }
                }
                assert!(inked > 0, "{what}: some of the ellipsis shows");
            }
        }
    }
}

// ---- contrast ----------------------------------------------------------------------------------

/// An option's state, by itself: rest, hovered, pressed, disabled.
const OPTION_STATES: [ChipState; 4] = [
    ChipState {
        hovered: false,
        pressed: false,
        focused: false,
        disabled: false,
    },
    ChipState {
        hovered: true,
        pressed: false,
        focused: false,
        disabled: false,
    },
    ChipState {
        hovered: true,
        pressed: true,
        focused: false,
        disabled: false,
    },
    ChipState {
        hovered: false,
        pressed: false,
        focused: false,
        disabled: true,
    },
];

#[test]
fn every_label_and_count_reads_at_451_on_the_painted_pixel_in_every_shape_state_and_palette() {
    for pal in [&DARK, &LIGHT] {
        for s in SHAPES {
            for (k, picked) in [(0usize, true), (1, false)] {
                for state in OPTION_STATES {
                    let st = (
                        Some(0),
                        state.hovered.then_some(k),
                        state.pressed,
                        None,
                        state.disabled,
                    );
                    let (bmp, r, rects) = shaped(pal, s, st);
                    let style = s.style(pal, picked, state, pal.pane).unwrap();
                    let b = s.option_box(r, rects[k]);
                    let under = pixel(&bmp, (b.x + 6.0) as usize, CY);
                    let what = format!("{s:?} picked={picked} {state:?} dark={}", pal.dark);
                    if s != ChipShape::Segmented {
                        assert_eq!(
                            style.ground, under,
                            "{what}: the style's ground is the pixel"
                        );
                    }
                    let mut grounds = vec![under];
                    if s == ChipShape::Segmented {
                        // The thumb, the track, and the track in the thumb's shadow beside it.
                        let thumb = thumb_rect(r, rects[0]);
                        grounds.push(pixel(&bmp, (thumb.x + 6.0) as usize, CY));
                        grounds.push(pixel(&bmp, thumb.right().ceil() as usize, CY));
                        grounds.push(pixel(&bmp, (thumb_rect(r, rects[2]).x + 6.0) as usize, CY));
                    }
                    for g in grounds {
                        let (label, count) = (contrast(style.ink, g), contrast(style.count, g));
                        assert!(
                            label >= READABLE,
                            "{what}: the label reads {label:.4}:1 on {g:?}"
                        );
                        assert!(
                            count >= READABLE,
                            "{what}: the count reads {count:.4}:1 on {g:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_segmented_options_inks_are_the_same_picked_or_not_and_read_wherever_the_thumb_is() {
    // The thumb slides under the labels and fades in and out under them, so an option's inks
    // cannot depend on whether it is the picked one: they read on the track, the thumb, every
    // mix of the two, and the shadowed track.
    for pal in [&DARK, &LIGHT] {
        let s = ChipShape::Segmented;
        for state in OPTION_STATES {
            let picked = s.style(pal, true, state, pal.pane).unwrap();
            let not = s.style(pal, false, state, pal.pane).unwrap();
            if !state.hovered {
                assert_eq!(
                    (picked.ink, picked.count),
                    (not.ink, not.count),
                    "{state:?}"
                );
            }
            let mut track = painted(pal.pane, wash(pal, W::W10));
            if state.hovered && !state.disabled {
                track = painted(track, wash(pal, W::W06));
            }
            if state.pressed && !state.disabled {
                track = painted(track, wash(pal, W::W10));
            }
            let shaded = over(track, [0, 0, 0], sh_a(pal) / 2.0);
            for t in 0..=10 {
                let g = over(track, pal.popup, t as f32 / 10.0);
                // A picked option takes no hover or press: its track is the bare one.
                let bare = over(
                    painted(pal.pane, wash(pal, W::W10)),
                    pal.popup,
                    t as f32 / 10.0,
                );
                for (style, g) in [(&picked, bare), (&not, g)] {
                    assert!(contrast(style.ink, g) >= READABLE, "{state:?} {t}");
                    assert!(contrast(style.count, g) >= READABLE, "{state:?} {t}: count");
                }
            }
            assert!(
                contrast(not.count, shaded) >= READABLE,
                "{state:?}: in the shadow"
            );
        }
    }
}

#[test]
fn a_label_lies_on_its_boxs_own_fill_inside_the_edge_and_clear_of_the_round_ends() {
    // Bars narrow enough that the first label is elided to fit its box: its pixels may fall
    // only where the box's fill is plain (the style's ground), not on the box's edge (on a
    // picked Soft pill, the accent at 62%: 2:1 under the label's ink), its antialiased round
    // ends or the pane beside the box.
    for pal in [&DARK, &LIGHT] {
        for s in [
            ChipShape::Pills,
            ChipShape::SoftPills,
            ChipShape::Rectangles,
        ] {
            for sel in [None, Some(0)] {
                for scale in [1.0, 1.5] {
                    for w in [50.0, 60.0, 75.0] {
                        let r = Rect::new(10.0, 10.0, w, 28.0);
                        let st = (sel, None, false, None, false);
                        let (full, _) = draw_page(pal, scale, |p| {
                            draw_selector_shaped(p, pal, r, &LABELS, sel, None, look(st), s)
                        });
                        let (bg, boxes) =
                            draw_page(pal, scale, |p| grounds_only(p, pal, r, &LABELS, s, sel));
                        let what =
                            format!("{s:?} picked={sel:?} x{scale} {w} px dark={}", pal.dark);
                        let mut inked = 0;
                        for y in 0..full.height as usize {
                            for x in 0..full.width as usize {
                                if pixel(&full, x, y) == pixel(&bg, x, y) {
                                    continue;
                                }
                                inked += 1;
                                let lx = (x as f32 + 0.5) / scale;
                                let Some((_, style)) =
                                    boxes.iter().find(|(b, _)| lx >= b.x && lx < b.right())
                                else {
                                    panic!("{what}: ink outside every box at ({x}, {y})");
                                };
                                assert_eq!(
                                    pixel(&bg, x, y),
                                    style.ground,
                                    "{what}: label ink at ({x}, {y}) off the box's plain fill"
                                );
                            }
                        }
                        assert!(inked > 20, "{what}: a label is drawn");
                    }
                }
            }
        }
    }
}

#[test]
fn every_frame_of_a_resize_keeps_a_segmented_label_on_grounds_its_inks_read_on() {
    // Labels of a space draw no ink, so every pixel where a label would sit is its ground as
    // painted: the track, the thumb and the shadow round the thumb. The bar grows taller
    // and wider and shrinks back with the middle option selected. On each frame, the inks
    // of every option read at 4.5:1 across its box in the middle 14 px a label takes.
    let labels = [" "; 3];
    let s = ChipShape::Segmented;
    for pal in [&DARK, &LIGHT] {
        for scale in [1.0, 1.25] {
            for disabled in [false, true] {
                let st = (Some(1), None, false, None, disabled);
                let (_, natural) = draw_page(pal, scale, |p| bar_width(p, &labels));
                let sizes = [(natural, H), (natural + 80.0, 70.0), (natural, H)];
                let clock = ManualClock::new();
                let mut anim = Animator::new();
                for (w, h) in sizes {
                    let r = Rect::new(10.0, 10.0, w, h);
                    for step in 0..10 {
                        clock.advance_ms(if step == 0 { 0 } else { 20 });
                        anim.begin_frame(clock.now());
                        let (bmp, tiles) = draw_on(pal, scale, (300, 100), |p| {
                            draw_selector_animated_shaped(
                                p,
                                pal,
                                &mut anim,
                                "b",
                                r,
                                &labels,
                                st.0,
                                None,
                                look(st),
                                s,
                            )
                        });
                        anim.end_frame();
                        for (k, tile) in tiles.iter().enumerate() {
                            let state = ChipState {
                                disabled,
                                ..ChipState::default()
                            };
                            let style = s.style(pal, st.0 == Some(k), state, pal.pane).unwrap();
                            let b = s.option_box(r, *tile);
                            let (x0, x1) = (
                                (b.x * scale).ceil() as usize,
                                (b.right() * scale).floor() as usize,
                            );
                            let (y0, y1) = (
                                ((b.cy() - 7.0) * scale) as usize,
                                ((b.cy() + 7.0) * scale) as usize,
                            );
                            for y in y0..=y1 {
                                for x in x0..x1 {
                                    let g = pixel(&bmp, x, y);
                                    let what = format!(
                                        "x{scale} dark={} disabled={disabled} {r:?} step {step} \
                                         option {k} at ({x}, {y}) on {g:?}",
                                        pal.dark
                                    );
                                    let (ink, count) =
                                        (contrast(style.ink, g), contrast(style.count, g));
                                    assert!(ink >= READABLE, "{what}: the label reads {ink:.3}");
                                    assert!(count >= READABLE, "{what}: a count reads {count:.3}");
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_style_asked_on_a_ground_of_the_applications_own_reads_on_it() {
    // An application that lays the group on its own surface asks with that ground. The
    // shapes whose label sits on the box alone read on whatever it is; a Segmented label also
    // sits on the thumb, the palette's popup colour, so it reads on every surface of the
    // palette's own and, on a ground no ink reads on together with the thumb, takes black or
    // white, whichever reads better on the worse of the two.
    for pal in [&DARK, &LIGHT] {
        let grounds = [
            pal.pane,
            pal.page,
            pal.text,
            pal.accent,
            [0, 0, 0],
            [255, 255, 255],
            [128, 128, 128],
        ];
        for s in [
            ChipShape::Pills,
            ChipShape::SoftPills,
            ChipShape::Rectangles,
        ] {
            for g in grounds {
                for picked in [false, true] {
                    for state in OPTION_STATES {
                        let st = s.style(pal, picked, state, g).unwrap();
                        let what = format!("{s:?} on {g:?} picked={picked} {state:?}");
                        let (ink, count) =
                            (contrast(st.ink, st.ground), contrast(st.count, st.ground));
                        assert!(ink >= READABLE, "{what}: the label reads {ink:.3}");
                        assert!(count >= READABLE, "{what}: a count reads {count:.3}");
                    }
                }
            }
        }
        let s = ChipShape::Segmented;
        for g in [pal.pane, pal.page, pal.popup] {
            for picked in [false, true] {
                for state in OPTION_STATES {
                    let st = s.style(pal, picked, state, g).unwrap();
                    let track = painted(g, wash(pal, W::W10));
                    for under in [st.ground, track, pal.popup] {
                        assert!(contrast(st.ink, under) >= READABLE, "{g:?} {state:?}");
                        assert!(contrast(st.count, under) >= READABLE, "{g:?} {state:?}");
                    }
                }
            }
        }
        let far = if pal.dark { [255, 255, 255] } else { [0, 0, 0] };
        let st = s.style(pal, false, ChipState::default(), far).unwrap();
        assert!(
            st.ink == [0, 0, 0] || st.ink == [255, 255, 255],
            "dark={}: {:?}",
            pal.dark,
            st.ink
        );
        let worst =
            |ink: Rgb| contrast(ink, painted(far, wash(pal, W::W10))).min(contrast(ink, pal.popup));
        let other = if st.ink == [0, 0, 0] {
            [255; 3]
        } else {
            [0; 3]
        };
        assert!(worst(st.ink) >= worst(other), "dark={}", pal.dark);
    }
}

// ---- bounds ------------------------------------------------------------------------------------

#[test]
fn the_bounds_are_the_bar_the_rings_reach_and_a_pixel_for_their_edge() {
    let bar = Rect::new(20.0, 15.0, 150.0, 30.0);
    assert_eq!(ChipShape::Standard.bounds(bar), bar);
    assert_eq!(
        ChipShape::Segmented.bounds(bar),
        Rect::new(19.0, 14.0, 152.0, 32.0)
    );
    for s in [
        ChipShape::Pills,
        ChipShape::SoftPills,
        ChipShape::Rectangles,
    ] {
        assert_eq!(s.bounds(bar), Rect::new(19.0, 11.0, 152.0, 38.0), "{s:?}");
    }
}

/// Every state a partial repaint must hold: the rest, hover, press, and focus on the first, a
/// middle and the last option, picked and not.
const REPAINT: [St; 7] = [
    REST,
    (Some(0), Some(1), true, Some(1), false),
    (Some(0), None, false, Some(0), false),
    (Some(1), Some(2), false, Some(2), false),
    (None, Some(0), true, Some(2), false),
    (Some(2), None, false, Some(1), false),
    (Some(0), Some(1), true, Some(1), true),
];

#[test]
fn a_repaint_clipped_to_the_bounds_is_the_whole_drawing() {
    // The caller's own path: `Painter::clip(bounds)`, which rounds each edge to the nearest
    // device pixel, at fractional origins and scales where that rounds inward.
    for pal in [&DARK, &LIGHT] {
        for s in ChipShape::ALL {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                for (x, y) in [(10.0, 10.0), (10.3, 10.6), (10.75, 11.25)] {
                    // The bar at its labels' width, squeezed 40 px under it, and 1 px over it.
                    for extra in [0.0, -40.0, 1.0] {
                        let (_, r) = draw_page(pal, scale, |p| {
                            Rect::new(x, y, bar_width(p, &LABELS) + extra, H)
                        });
                        for st in REPAINT {
                            let what = format!("{s:?} x{scale} in {r:?} {st:?}");
                            repaint_holds(pal, scale, PAGE, r, &LABELS, st, s, &what);
                            // The bar alone is not enough where a ring reaches past it.
                            let (_, _, _, focus, disabled) = st;
                            if focus.is_some()
                                && !disabled
                                && matches!(
                                    s,
                                    ChipShape::Pills | ChipShape::SoftPills | ChipShape::Rectangles
                                )
                            {
                                let (sel, hov, ..) = st;
                                let (full, _) = draw_page(pal, scale, |p| {
                                    draw_selector_shaped(p, pal, r, &LABELS, sel, hov, look(st), s)
                                });
                                let (bar_only, _) = draw_page(pal, scale, |p| {
                                    let c = p.clip(r);
                                    draw_selector_shaped(p, pal, r, &LABELS, sel, hov, look(st), s);
                                    p.restore(c);
                                });
                                assert!(
                                    bar_only.pixels != full.pixels,
                                    "{what}: the ring is outside the bar"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn every_frame_of_a_slide_and_a_resize_stays_in_the_bounds() {
    let r = Rect::new(10.3, 10.6, 200.0, H);
    let wide = Rect::new(10.3, 10.6, 260.0, 40.0);
    let narrow = Rect::new(10.3, 10.6, 150.0, 30.0);
    let to_2 = (Some(2), None, false, Some(2), false);
    let to_1 = (Some(1), None, false, Some(1), false);
    let held = (Some(2), Some(0), true, Some(2), false);
    let frames = [
        (0, r, REST),
        (0, r, to_2),
        (30, r, to_2),
        (30, r, (None, Some(0), false, None, false)),
        (30, r, (Some(1), None, false, Some(0), false)),
        // The bar grows while the thumb is on its way, then shrinks under the old width.
        (10, wide, to_1),
        (30, wide, to_1),
        (10, narrow, held),
        (30, narrow, held),
        (200, narrow, held),
    ];
    for pal in [&DARK, &LIGHT] {
        for scale in [1.0, 1.25, 1.5] {
            for s in ChipShape::ALL {
                let what = format!("{s:?} x{scale} dark={}", pal.dark);
                repaint_holds_moving(pal, scale, PAGE, &LABELS, &frames, s, &what);
            }
        }
    }
}

#[test]
fn a_segmented_option_keeps_inside_the_tracks_padding_whatever_the_last_tile_is_left() {
    // The last tile takes what is left of the bar, here 0 to 3 px: the tile before it then
    // ends that close to the bar's end without being the last. Its box keeps the track's 3 px
    // there all the same, so its ring stays inside the bar, at rest and while the thumb slides.
    let s = ChipShape::Segmented;
    for pal in [&DARK, &LIGHT] {
        for n in [2usize, 3] {
            let labels = &LABELS[..n];
            for rem in [0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0] {
                for scale in [1.0, 1.25, 1.5] {
                    let (_, (r, tiles)) = draw_page(pal, scale, |p| {
                        let r = Rect::new(10.3, 10.6, bar_width(p, &labels[..n - 1]) + rem, H);
                        (r, selector_rects(p, r, labels))
                    });
                    let what = format!("{n} options, {rem} px left, x{scale}, dark={}", pal.dark);
                    for t in &tiles {
                        let b = s.option_box(r, *t);
                        if b.w > 0.0 {
                            assert!(
                                b.x >= r.x + TRACK_PAD - 1e-3
                                    && b.right() <= r.right() - TRACK_PAD + 1e-3,
                                "{what}: the box {b:?} in the bar {r:?}"
                            );
                        }
                    }
                    let k = n - 2;
                    for st in [
                        (Some(k), None, false, Some(k), false),
                        (Some(0), None, false, Some(k), false),
                        (None, None, false, Some(k), false),
                    ] {
                        repaint_holds(pal, scale, PAGE, r, labels, st, s, &what);
                    }
                    let from = (Some(n - 1), None, false, Some(k), false);
                    let to = (Some(k), None, false, Some(k), false);
                    let frames = [(0, r, from), (0, r, to), (40, r, to), (40, r, to)];
                    repaint_holds_moving(pal, scale, PAGE, labels, &frames, s, &what);
                }
            }
        }
    }
}

#[test]
fn a_shaped_standard_bar_keeps_to_its_bounds_where_the_plain_one_reaches_past_them() {
    let s = ChipShape::Standard;
    let none = (None, None, false, None, false);
    let last = (Some(2), None, false, None, false);
    for pal in [&DARK, &LIGHT] {
        for scale in [1.0, 1.25] {
            // An option narrower than an ellipsis, at the bar's end: the plain bar draws the
            // ellipsis past the end.
            let (_, r) = draw_page(pal, scale, |p| {
                Rect::new(10.0, 10.0, bar_width(p, &LABELS[..2]) + 4.0, H)
            });
            let plain = |clip: bool| {
                draw_page(pal, scale, |p| {
                    let c = p.clip(if clip {
                        r
                    } else {
                        Rect::new(0.0, 0.0, 999.0, 999.0)
                    });
                    draw_selector(p, pal, r, &LABELS, None, None);
                    p.restore(c);
                })
                .0
            };
            assert!(
                plain(false).pixels != plain(true).pixels,
                "the plain bar reaches past its end"
            );
            let what = format!("x{scale} dark={}", pal.dark);
            repaint_holds(pal, scale, PAGE, r, &LABELS, none, s, &what);
            // Inside the bar it is the plain one.
            let (shaped, _) = draw_page(pal, scale, |p| {
                draw_selector_shaped(p, pal, r, &LABELS, None, None, look(none), s)
            });
            same(&shaped, &plain(true), &what);
            // The frame that brings a narrower bar: the plain fill is still the old width.
            let (_, natural) = draw_page(pal, scale, |p| bar_width(p, &LABELS));
            let wide = Rect::new(10.0, 10.0, natural + 40.0, H);
            let narrow = Rect::new(10.0, 10.0, natural, H);
            let clock = ManualClock::new();
            let mut anim = Animator::new();
            let mut frame = |bar: Rect, clip: Option<Rect>| {
                anim.begin_frame(clock.now());
                let (bmp, _) = draw_page(pal, scale, |p| {
                    let c = p.clip(clip.unwrap_or(Rect::new(0.0, 0.0, 999.0, 999.0)));
                    draw_selector_animated(p, pal, &mut anim, "b", bar, &LABELS, Some(2), None);
                    p.restore(c);
                });
                anim.end_frame();
                bmp
            };
            frame(wide, None);
            let whole = frame(narrow, None);
            let mut again = Animator::new();
            again.begin_frame(clock.now());
            let _ = draw_page(pal, scale, |p| {
                draw_selector_animated(p, pal, &mut again, "b", wide, &LABELS, Some(2), None)
            });
            again.end_frame();
            again.begin_frame(clock.now());
            let (cut, _) = draw_page(pal, scale, |p| {
                let c = p.clip(narrow);
                draw_selector_animated(p, pal, &mut again, "b", narrow, &LABELS, Some(2), None);
                p.restore(c);
            });
            assert!(
                whole.pixels != cut.pixels,
                "the plain fill reaches past the narrower bar"
            );
            let frames = [(0, wide, last), (0, narrow, last), (30, narrow, last)];
            repaint_holds_moving(pal, scale, PAGE, &LABELS, &frames, s, &what);
        }
    }
}

// ---- a group of the application's own ----------------------------------------------------------

// The group drawn from the public parts alone, from outside the crate, is held equal to the
// shaped selector by the integration test `tests/chip_shape_parts.rs`: as an outside crate it
// fails to build when a part the recipe needs is not public.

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
        let (sel, hov, ..) = st;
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
                look(st),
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
        for shape in SHAPES {
            let mut m = Moving::new(pal);
            m.anim.set_policy(Policy::Never);
            for st in [
                REST,
                (Some(0), Some(1), false, None, false),
                (Some(2), Some(1), true, Some(0), false),
                (None, Some(1), false, None, false),
                (Some(1), None, false, None, false),
            ] {
                // First seen...
                let (bmp, _, more) = m.frame(0, st, shape);
                assert!(!more);
                assert!(bmp.pixels == m.still(st, shape).pixels, "{shape:?} {st:?}");
                // ...and after a change, where a thumb or a hover would otherwise be on its way.
                let (bmp, _, more) = m.frame(10, st, shape);
                assert!(!more);
                assert!(
                    bmp.pixels == m.still(st, shape).pixels,
                    "{shape:?} {st:?} later"
                );
            }
        }
    }
}

#[test]
fn the_hover_and_the_press_fade_in_and_out() {
    // The fade is linear over 83 ms: 40 ms in, the hover is 40/83 of the way.
    let part = 40.0 / 83.0;
    for pal in [&DARK, &LIGHT] {
        for shape in SHAPES {
            let mut m = Moving::new(pal);
            let (rest, rects, _) = m.frame(0, REST, shape);
            let b = shape.option_box(m.r, rects[1]);
            let at = ((b.x + 6.0) as usize, CY);
            let before = pixel(&rest, at.0, at.1);
            let hovered = (Some(0), Some(1), false, None, false);
            let (bmp, _, more) = m.frame(0, hovered, shape);
            assert!(more, "{shape:?}: the hover fades in");
            assert_eq!(pixel(&bmp, at.0, at.1), before, "{shape:?}: from nothing");
            let (bmp, _, _) = m.frame(40, hovered, shape);
            let paint = wash(pal, W::W06);
            let want = painted(
                before,
                Paint {
                    alpha: paint.alpha * part,
                    ..paint
                },
            );
            let got = pixel(&bmp, at.0, at.1);
            assert!(
                near(got, want, 1),
                "{shape:?}: half way {got:?}, not {want:?}"
            );
            let full = painted(before, paint);
            assert!(
                contrast(full, before) > 1.1,
                "{shape:?}: a hover that shows"
            );
            assert!(!near(got, full, 1), "{shape:?}: not at once");
            let settled = m.settle(hovered, shape);
            assert!(settled.pixels == m.still(hovered, shape).pixels);
            // A press held on it fades its wash in over the hover's, and out when let go.
            let held = (Some(0), Some(1), true, None, false);
            let hover_px = pixel(&settled, at.0, at.1);
            let press = wash(pal, W::W10);
            let pressed_px = painted(hover_px, press);
            let (bmp, _, more) = m.frame(0, held, shape);
            assert!(more, "{shape:?}: the press fades in");
            assert_eq!(
                pixel(&bmp, at.0, at.1),
                hover_px,
                "{shape:?}: the press from nothing"
            );
            let (bmp, _, _) = m.frame(40, held, shape);
            let want = painted(
                hover_px,
                Paint {
                    alpha: press.alpha * part,
                    ..press
                },
            );
            let got = pixel(&bmp, at.0, at.1);
            assert!(
                near(got, want, 1),
                "{shape:?}: the press half way {got:?}, not {want:?}"
            );
            assert!(
                !near(got, pressed_px, 1),
                "{shape:?}: the press not at once"
            );
            assert!(!near(got, hover_px, 1), "{shape:?}: the press under way");
            let held_still = m.settle(held, shape);
            assert!(held_still.pixels == m.still(held, shape).pixels);
            assert_eq!(
                pixel(&held_still, at.0, at.1),
                pressed_px,
                "{shape:?}: held"
            );
            let (bmp, _, more) = m.frame(0, hovered, shape);
            assert!(more, "{shape:?}: the press fades out");
            assert_eq!(pixel(&bmp, at.0, at.1), pressed_px, "{shape:?}: let go");
            let (bmp, _, _) = m.frame(40, hovered, shape);
            let want = painted(
                hover_px,
                Paint {
                    alpha: press.alpha * (1.0 - part),
                    ..press
                },
            );
            assert!(
                near(pixel(&bmp, at.0, at.1), want, 1),
                "{shape:?}: the press fading out"
            );
            m.settle(hovered, shape);
            // And out again.
            let (bmp, _, more) = m.frame(0, REST, shape);
            assert!(more);
            assert_eq!(pixel(&bmp, at.0, at.1), full, "{shape:?}: still there");
            let (bmp, _, _) = m.frame(40, REST, shape);
            let want = painted(
                before,
                Paint {
                    alpha: paint.alpha * (1.0 - part),
                    ..paint
                },
            );
            assert!(
                near(pixel(&bmp, at.0, at.1), want, 1),
                "{shape:?}: fading out"
            );
        }
    }
}

/// The left edge of the thumb in the row above the labels.
fn thumb_left(bmp: &Bitmap, pal: &Palette) -> Option<f32> {
    run_of(bmp, THUMB_ROW, pal.popup, 1).map(|(a, _)| a as f32)
}

#[test]
fn a_sliding_segmented_thumb_keeps_the_right_padding_when_the_bar_shrinks() {
    let shape = ChipShape::Segmented;
    let last = (Some(2), None, false, None, false);
    let mut m = Moving::new(&LIGHT);
    m.frame(0, REST, shape);
    m.frame(0, last, shape);
    m.frame(50, last, shape);
    let (before, _, moving) = m.frame(50, last, shape);
    assert!(moving, "the thumb is still sliding when the bar shrinks");

    m.r.w -= 12.0;
    let padded_end = (m.r.right() - TRACK_PAD).round() as usize;
    let (_, old_end) =
        run_of(&before, THUMB_ROW, LIGHT.popup, 0).expect("a thumb before shrinking");
    assert!(
        old_end >= padded_end,
        "the old thumb would enter the new padding"
    );

    let (after, _, _) = m.frame(0, last, shape);
    let (_, end) = run_of(&after, THUMB_ROW, LIGHT.popup, 0).expect("a thumb after shrinking");
    assert_eq!(
        end + 1,
        padded_end,
        "the thumb ends at the track's new padding"
    );
}

#[test]
fn the_segmented_thumb_slides_along_fluent_move_and_retargets_from_where_it_is() {
    let ease = |ms: f32| fluent::POINT_TO_POINT.at(ms / 167.0);
    for pal in [&DARK, &LIGHT] {
        let shape = ChipShape::Segmented;
        let pick = |k: usize| (Some(k), None, false, None, false);
        let mut m = Moving::new(pal);
        let tiles = m.tiles();
        let x = |k: usize| thumb_rect(m.r, tiles[k]).x;
        let (x0, x1, x2) = (x(0), x(1), x(2));
        // The edge pixel is partly covered (and, dark, the shadowed track beside it is within a
        // level of the thumb's colour): the first pixel of the thumb's colour is within a pixel
        // of the edge.
        let at = |bmp: &Bitmap, want: f32, what: &str| {
            let got = thumb_left(bmp, pal).expect("a thumb");
            assert!(
                (got - want).abs() <= 1.01,
                "{what}: the thumb's edge at {got}, the motion puts it at {want}"
            );
        };
        let (first, _, _) = m.frame(0, REST, shape);
        at(&first, x0, "at rest");
        // The frame that brings the new choice still draws the old place, and asks for more.
        let (bmp, _, more) = m.frame(0, pick(2), shape);
        assert!(more);
        at(&bmp, x0, "the first frame");
        let mut t = 0.0;
        for step in [10u64, 20, 30, 40] {
            t += step as f32;
            let (bmp, _, _) = m.frame(step, pick(2), shape);
            at(&bmp, x0 + (x2 - x0) * ease(t), &format!("{t} ms"));
        }
        assert!(m.settle(pick(2), shape).pixels == m.still(pick(2), shape).pixels);
        // A new choice mid-slide starts where the thumb has got to. A frame 80 ms on counts
        // as the animator's 50 ms step.
        let mut n = Moving::new(pal);
        n.frame(0, REST, shape);
        n.frame(0, pick(2), shape);
        let (bmp, _, _) = n.frame(80, pick(2), shape);
        let mid = x0 + (x2 - x0) * ease(50.0);
        at(&bmp, mid, "80 ms counted as 50");
        let (bmp, _, more) = n.frame(0, pick(1), shape);
        assert!(more, "the retargeted slide asks for more frames");
        at(&bmp, mid, "the new leg starts where it was");
        let (bmp, _, _) = n.frame(40, pick(1), shape);
        at(
            &bmp,
            mid + (x1 - mid) * ease(40.0),
            "40 ms into the new leg",
        );
    }
}

#[test]
fn a_choice_taken_away_fades_the_thumb_out_where_it_was() {
    for pal in [&DARK, &LIGHT] {
        let shape = ChipShape::Segmented;
        let mut f = Moving::new(pal);
        let (_, rects, _) = f.frame(0, (Some(1), None, false, None, false), shape);
        let t = thumb_rect(f.r, rects[1]);
        let none = (None, None, false, None, false);
        let (bmp, _, more) = f.frame(0, none, shape);
        assert!(more);
        let sample = ((t.x + 4.0) as usize, CY);
        assert_eq!(pixel(&bmp, sample.0, sample.1), pal.popup, "still whole");
        // 40 ms into the 83 ms linear fade: the thumb (and its shadow) at 1 - 40/83.
        let (bmp, _, _) = f.frame(40, none, shape);
        let reference = |there: f32| {
            draw_page(pal, 1.0, |p| {
                paint_chip_track(p, f.r, &shape.track(pal).unwrap());
                paint_chip_thumb(p, t, &shape.thumb(pal).unwrap(), there, f.r);
            })
            .0
        };
        let got = pixel(&bmp, sample.0, sample.1);
        let want = pixel(&reference(1.0 - 40.0 / 83.0), sample.0, sample.1);
        assert!(
            near(got, want, 1),
            "{:?}: half faded {got:?}, not {want:?}",
            pal.dark
        );
        assert!(!near(got, pal.popup, 2), "not whole");
        let track = over(pal.pane, wash_ink(pal), w(pal, 1));
        assert!(!near(got, track, 2), "not gone");
        let gone = f.settle(none, shape);
        assert!(gone.pixels == f.still(none, shape).pixels);
        assert!(thumb_left(&gone, pal).is_none(), "gone once it has faded");
    }
}

#[test]
fn a_hover_under_the_moving_thumb_does_not_cover_it() {
    for pal in [&DARK, &LIGHT] {
        let shape = ChipShape::Segmented;
        let mut m = Moving::new(pal);
        let tiles = m.tiles();
        let b1 = thumb_rect(m.r, tiles[1]);
        m.frame(0, (Some(0), Some(1), false, None, false), shape);
        let mut seen = false;
        for _ in 0..30 {
            let (bmp, _, _) = m.frame(10, (Some(2), Some(1), true, None, false), shape);
            let Some(left) = thumb_left(&bmp, pal) else {
                continue;
            };
            // A frame where the thumb's left part is over the hovered, held option.
            if left > b1.x + 1.0 && left + 8.0 < b1.right() {
                let x = (left + 4.0) as usize;
                assert_eq!(
                    pixel(&bmp, x, ABOVE_TEXT),
                    pal.popup,
                    "the thumb over the press"
                );
                seen = true;
                break;
            }
        }
        assert!(seen, "the thumb crossed the hovered option");
    }
}

#[test]
fn the_frame_that_brings_a_new_choice_is_the_old_still_picture() {
    // The thumb is still at the old option on that frame; the inks, which do not depend on
    // which option is picked, are the old picture's too. Disabled, with counts, where the inks
    // are faded to the least that reads.
    let segs = [
        Segment::new("Apps").with_count(27),
        Segment::new("Files").with_count(3),
        Segment::new("Risk").with_count(12),
    ];
    for pal in [&DARK, &LIGHT] {
        for disabled in [false, true] {
            let st = |k: usize| (Some(k), None, false, None, disabled);
            let draw = |anim: Option<&mut Animator>, k: usize| {
                draw_page(pal, 1.0, |p| {
                    let r = Rect::new(10.0, 10.0, bar_width_with(p, &segs), H);
                    let (sel, hov, ..) = st(k);
                    match anim {
                        Some(a) => draw_selector_animated_shaped_with(
                            p,
                            pal,
                            a,
                            "b",
                            r,
                            &segs,
                            sel,
                            hov,
                            look(st(k)),
                            ChipShape::Segmented,
                        ),
                        None => draw_selector_shaped_with(
                            p,
                            pal,
                            r,
                            &segs,
                            sel,
                            hov,
                            look(st(k)),
                            ChipShape::Segmented,
                        ),
                    }
                })
                .0
            };
            let clock = ManualClock::new();
            let mut anim = Animator::new();
            anim.begin_frame(clock.now());
            draw(Some(&mut anim), 0);
            anim.end_frame();
            anim.begin_frame(clock.now());
            let first = draw(Some(&mut anim), 2);
            same(&first, &draw(None, 0), &format!("disabled={disabled}"));
        }
    }
}

// ---- a sheet -----------------------------------------------------------------------------------

/// The five shapes (the standard first, for comparison) as columns; rest, hovered, pressed,
/// focused (unpicked and picked), disabled, and a frame of the slide from the first option to
/// the last (50 ms into it) as rows; the mockup's own group ("Recommended | Size | Risk").
/// Light and dark, at scale 1 and 1.5.
/// `cargo test --release -p mdshared-ui chip_shape_sheet -- --ignored`, then open
/// `target/specimen/chip-shape-*.png`.
#[test]
#[ignore = "writes the specimen PNGs for visual review"]
fn chip_shape_sheet() {
    let (sheet_w, band, head, label_w, col) = (1436.0, 44.0, 50.0, 120.0, 260.0);
    let rows: [(&str, St, bool); 7] = [
        ("rest", REST, false),
        ("hovered", (Some(0), Some(1), false, None, false), false),
        ("pressed", (Some(0), Some(1), true, None, false), false),
        ("focused", (Some(0), None, false, Some(1), false), false),
        (
            "focused, picked",
            (Some(0), None, false, Some(0), false),
            false,
        ),
        ("disabled", (Some(0), None, false, None, true), false),
        ("sliding 1 to 3", (Some(2), None, false, None, false), true),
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
                for (label, st, sliding) in rows {
                    p.text(Face::Ui, 12.0, 12.0, y + band / 2.0, label, pal.text, 104.0);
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
                        let (sel, hov, ..) = st;
                        if sliding {
                            // Two frames off the sheet (the first option at rest, then the new
                            // choice), the third 50 ms later on it.
                            let clock = ManualClock::new();
                            let mut anim = Animator::new();
                            let mut scratch = Bitmap::new(bmp_w(sheet_w, scale), bmp_w(h, scale));
                            let mut sg = Gfx::new();
                            for k in [Some(0), sel] {
                                anim.begin_frame(clock.now());
                                let mut q = Painter::new(&mut scratch, &mut sg, scale);
                                draw_selector_animated_shaped(
                                    &mut q,
                                    &pal,
                                    &mut anim,
                                    "b",
                                    r,
                                    &LABELS,
                                    k,
                                    hov,
                                    look(st),
                                    *s,
                                );
                                anim.end_frame();
                            }
                            clock.advance_ms(50);
                            anim.begin_frame(clock.now());
                            draw_selector_animated_shaped(
                                &mut p,
                                &pal,
                                &mut anim,
                                "b",
                                r,
                                &LABELS,
                                sel,
                                hov,
                                look(st),
                                *s,
                            );
                        } else {
                            draw_selector_shaped(&mut p, &pal, r, &LABELS, sel, hov, look(st), *s);
                        }
                    }
                    y += band;
                }
            }
            bmp.write_png(&dir.join(format!("chip-shape-{name}-{tag}.png")))
                .unwrap();
        }
    }
}

/// A length in logical px as whole device px at `scale`.
fn bmp_w(len: f32, scale: f32) -> u32 {
    (len * scale) as u32
}

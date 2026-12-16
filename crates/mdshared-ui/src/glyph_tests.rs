use super::*;
use crate::anim::{Clock, ManualClock, Policy};
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;
use std::time::Duration;

const SIZE: f32 = 12.0;

/// A bitmap filled with `ground`, with `f` drawn on it at `scale`.
fn drawn(scale: f32, ground: Rgb, f: impl FnOnce(&mut Painter)) -> Bitmap {
    let side = (32.0 * scale).ceil() as u32;
    let mut bmp = Bitmap::new(side, side);
    for px in bmp.pixels.chunks_mut(4) {
        px.copy_from_slice(&[ground[2], ground[1], ground[0], 255]);
    }
    let mut gfx = Gfx::new();
    f(&mut Painter::new(&mut bmp, &mut gfx, scale));
    bmp
}

/// The plain chevrons as the applications draw them today: `glyph::RIGHT` for a closed row,
/// `glyph::DOWN` for an open one, with `Painter::icon`.
fn plain(scale: f32, ground: Rgb, ink: Rgb, open: bool) -> Bitmap {
    let chevron = if open { DOWN } else { RIGHT };
    drawn(scale, ground, |p| p.icon(chevron, SIZE, 16.0, 15.5, ink))
}

fn disclosure(scale: f32, ground: Rgb, ink: Rgb, open: f32) -> Bitmap {
    drawn(scale, ground, |p| {
        draw_disclosure(p, 16.0, 15.5, SIZE, open, ink)
    })
}

#[test]
fn at_rest_the_disclosure_is_the_plain_right_or_down_chevron() {
    for scale in [1.0, 1.5] {
        for pal in [&LIGHT, &DARK] {
            let (ground, ink) = (pal.page, pal.muted);
            let right = plain(scale, ground, ink, false);
            let down = plain(scale, ground, ink, true);
            for open in [0.0, -0.0, -1.0, f32::NEG_INFINITY, f32::NAN] {
                assert!(
                    disclosure(scale, ground, ink, open).pixels == right.pixels,
                    "open {open} at scale {scale} is not the right chevron"
                );
            }
            for open in [1.0, 1.5, f32::INFINITY] {
                assert!(
                    disclosure(scale, ground, ink, open).pixels == down.pixels,
                    "open {open} at scale {scale} is not the down chevron"
                );
            }
        }
    }
}

#[test]
fn on_the_way_the_disclosure_is_the_right_chevron_turned_by_a_part_of_a_quarter() {
    for scale in [1.0, 1.5] {
        let (ground, ink) = (LIGHT.page, LIGHT.muted);
        let right = plain(scale, ground, ink, false);
        let down = plain(scale, ground, ink, true);
        for open in [0.01, 0.1, 0.3, 0.5, 0.7, 0.9, 0.99] {
            let bmp = disclosure(scale, ground, ink, open);
            assert!(
                bmp.pixels != right.pixels && bmp.pixels != down.pixels,
                "open {open} at scale {scale} is a resting chevron"
            );
            let turned = drawn(scale, ground, |p| {
                p.icon_rotated(RIGHT, SIZE, 16.0, 15.5, open * 90.0, ink)
            });
            assert!(
                bmp.pixels == turned.pixels,
                "open {open} at scale {scale} is not RIGHT turned {} degrees",
                open * 90.0
            );
        }
    }
}

/// Runs frames 16 ms apart, the disclosure asked for as `expanded` in each, and answers how
/// far it had turned and whether the animator asked for another frame.
fn frames(anim: &mut Animator, clock: &ManualClock, wants: &[bool]) -> Vec<(f32, bool)> {
    wants
        .iter()
        .map(|&expanded| {
            clock.advance(Duration::from_millis(16));
            anim.begin_frame(clock.now());
            let t = disclosure_turn(anim, "row", expanded);
            (t, anim.end_frame().is_some())
        })
        .collect()
}

#[test]
fn the_disclosure_turns_over_its_motion_and_then_rests() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_policy(Policy::Always);
    let rest = frames(&mut anim, &clock, &[false, false]);
    assert_eq!(rest, vec![(0.0, false), (0.0, false)], "a closed row asked");
    // The frame that asks for the new state still shows the old one; it moves from the next.
    let opening = frames(&mut anim, &clock, &[true; 16]);
    assert_eq!(opening[0], (0.0, true), "the turn did not wait a frame");
    let mut last = 0.0;
    let mut arrived = None;
    for (i, &(t, more)) in opening.iter().enumerate().skip(1) {
        assert!(t >= last, "frame {i}: the turn went back, {t} after {last}");
        last = t;
        if t == 1.0 && !more && arrived.is_none() {
            arrived = Some(i);
        }
        if arrived.is_none() {
            assert!(t < 1.0 && more, "frame {i}: {t}, more {more}");
        }
    }
    // 167 ms at 16 ms a frame: the eleventh frame after the one that asked is past it.
    let arrived = arrived.expect("the turn never ended");
    assert!((10..=12).contains(&arrived), "ended on frame {arrived}");
    assert!(opening[5].0 > 0.2 && opening[5].0 < 1.0, "{:?}", opening[5]);
    // And back, as long.
    let closing = frames(&mut anim, &clock, &[false; 16]);
    assert_eq!(closing[0], (1.0, true));
    assert!(closing[5].0 > 0.0 && closing[5].0 < 0.8, "{:?}", closing[5]);
    assert_eq!(closing[15], (0.0, false));
}

#[test]
fn a_row_first_seen_open_is_open_with_no_turn() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_policy(Policy::Always);
    assert_eq!(frames(&mut anim, &clock, &[true]), vec![(1.0, false)]);
}

#[test]
fn reduced_motion_and_never_turn_at_once() {
    let clock = ManualClock::new();
    let mut reduced = Animator::new();
    reduced.set_system_reduced(true);
    let mut never = Animator::new();
    never.set_policy(Policy::Never);
    for anim in [&mut reduced, &mut never] {
        let got = frames(anim, &clock, &[false, true, true, false]);
        assert_eq!(
            got,
            vec![(0.0, false), (1.0, false), (1.0, false), (0.0, false)]
        );
    }
}

#[test]
fn the_turn_lives_under_its_own_part_of_the_name() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_policy(Policy::Always);
    anim.begin_frame(clock.now());
    // The row's own name carries another value; the disclosure must not read or move it.
    let other: f32 = anim.value("row", 7.0_f32, crate::anim::fluent::FADE);
    assert_eq!(disclosure_turn(&mut anim, "row", true), 1.0);
    assert_eq!(other, 7.0);
    anim.end_frame();
    clock.advance(Duration::from_millis(16));
    anim.begin_frame(clock.now());
    assert_eq!(anim.value("row", 7.0_f32, crate::anim::fluent::FADE), 7.0);
    assert_eq!(disclosure_turn(&mut anim, "row", true), 1.0);
    assert!(anim.end_frame().is_none());
}

#[test]
fn the_animated_draw_is_the_plain_chevron_at_rest_and_turns_between() {
    for scale in [1.0, 1.5] {
        let (ground, ink) = (LIGHT.page, LIGHT.muted);
        let right = plain(scale, ground, ink, false);
        let down = plain(scale, ground, ink, true);
        let clock = ManualClock::new();
        let mut anim = Animator::new();
        anim.set_policy(Policy::Always);
        let mut frame = |expanded: bool| {
            clock.advance(Duration::from_millis(16));
            anim.begin_frame(clock.now());
            let bmp = drawn(scale, ground, |p| {
                draw_disclosure_animated(p, &mut anim, "row", 16.0, 15.5, SIZE, expanded, ink)
            });
            (bmp, anim.end_frame().is_some())
        };
        let (bmp, more) = frame(false);
        assert!(bmp.pixels == right.pixels && !more, "closed at rest");
        let (bmp, more) = frame(true);
        assert!(bmp.pixels == right.pixels && more, "the frame that asks");
        let (bmp, more) = frame(true);
        assert!(bmp.pixels != right.pixels && bmp.pixels != down.pixels && more);
        for _ in 0..12 {
            frame(true);
        }
        let (bmp, more) = frame(true);
        assert!(bmp.pixels == down.pixels && !more, "open at rest");
    }
}

/// The sheet a person looks at: the disclosure at eleven points of its turn, at three sizes, in
/// both themes. `cargo test -p mdshared-ui disclosure_sheet -- --ignored`, then open
/// target/specimen/disclosure.png and disclosure-150.png.
#[test]
#[ignore]
fn disclosure_sheet() {
    for (scale, file) in [(1.0, "disclosure.png"), (1.5, "disclosure-150.png")] {
        let (w, h) = (300.0, 160.0);
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            for (half, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
                let oy = half as f32 * h / 2.0;
                p.fill(crate::gfx::Rect::new(0.0, oy, w, h / 2.0), pal.page);
                for (row, size) in [10.0, 12.0, 16.0].into_iter().enumerate() {
                    for k in 0..=10 {
                        let open = k as f32 / 10.0;
                        let (cx, cy) = (16.0 + 26.0 * k as f32, oy + 16.0 + 24.0 * row as f32);
                        draw_disclosure(&mut p, cx, cy, size, open, pal.muted);
                    }
                }
            }
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        bmp.write_png(&out.join(file)).unwrap();
    }
}

/// The turn by another motion takes that motion's time, and with `DISCLOSURE_MOTION` is the
/// plain `disclosure_turn`.
#[test]
fn a_disclosure_turns_by_the_motion_it_is_given() {
    use crate::anim::{Animator, Clock, ManualClock, Motion};
    let run = |motion: Option<Motion>| {
        let clock = ManualClock::new();
        let mut anim = Animator::new();
        let mut frames = 0;
        for k in 0..40 {
            anim.begin_frame(clock.now());
            let t = match motion {
                Some(m) => disclosure_turn_with(&mut anim, "row", k > 0, m),
                None => disclosure_turn(&mut anim, "row", k > 0),
            };
            anim.end_frame();
            if t >= 1.0 {
                return (frames, t);
            }
            frames += 1;
            clock.advance_ms(16);
        }
        (frames, 0.0)
    };
    let plain = run(None);
    assert_eq!(run(Some(DISCLOSURE_MOTION)), plain);
    let quick = run(Some(Motion::tween_ms(83, crate::anim::fluent::DECELERATE)));
    let slow = run(Some(Motion::tween_ms(333, crate::anim::fluent::DECELERATE)));
    assert_eq!(quick.1, 1.0);
    assert_eq!(slow.1, 1.0);
    assert!(
        quick.0 < plain.0 && plain.0 < slow.0,
        "{quick:?} {plain:?} {slow:?}"
    );
}

// ---- MAIL, the envelope ------------------------------------------------------------------------

/// How much of black ink a pixel of `bmp` holds, 0 for the white ground and 1 for full ink; read
/// from the red channel, so no exact colour of an anti-aliased edge is asked for.
fn coverage(bmp: &Bitmap, x: usize, y: usize) -> f32 {
    let at = (y * bmp.width as usize + x) * 4;
    1.0 - f32::from(bmp.pixels[at + 2]) / 255.0
}

/// `MAIL` at 16 px on a white 32 px page, its grid's corner at 8, 8.
fn mail_at_16(scale: f32) -> Bitmap {
    drawn(scale, [255, 255, 255], |p| {
        p.icon(MAIL, 16.0, 16.0, 16.0, [0, 0, 0])
    })
}

#[test]
fn mail_is_in_the_list_of_icons_under_its_name() {
    assert!(ALL.contains(&("MAIL", MAIL)));
    assert_eq!(ALL.iter().filter(|(n, _)| *n == "MAIL").count(), 1);
    assert!(
        MAIL.bytes()
            .all(|b| b" .,-+0123456789MmLlHhVvAaZz".contains(&b)),
        "only the path commands the other icons use"
    );
}

#[test]
fn mail_stays_inside_the_frame_its_neighbours_use_and_is_the_same_left_and_right() {
    let bmp = mail_at_16(1.0);
    let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0, usize::MAX, 0);
    for y in 0..32 {
        for x in 0..32 {
            if coverage(&bmp, x, y) > 0.3 {
                (x0, x1) = (x0.min(x), x1.max(x));
                (y0, y1) = (y0.min(y), y1.max(y));
            }
        }
    }
    // The grid's corner is at 8, 8: the frame runs 1.5..14.5 across and 3.5..12.5 down, the
    // stroke 1.25 wide, so the ink is in columns 1..=14 and rows 3..=12 of the grid.
    assert_eq!((x0 - 8, x1 - 8, y0 - 8, y1 - 8), (1, 14, 3, 12));
    for y in 0..32 {
        for x in 0..16 {
            let (a, b) = (coverage(&bmp, 8 + x, y), coverage(&bmp, 8 + 15 - x, y));
            assert!(
                (a - b).abs() < 0.02,
                "row {y}: column {x} against its mirror"
            );
        }
    }
}

#[test]
fn mail_has_whole_pixel_edges_at_16_px_and_a_flap_that_meets_in_the_middle() {
    let bmp = mail_at_16(1.0);
    // The top and bottom edges sit on half units, so each is one dark row and nothing beside it.
    for (row, edge) in [
        (3usize, true),
        (12, true),
        (2, false),
        (13, false),
        (4, false),
        (11, false),
    ] {
        let c = coverage(&bmp, 8 + 4, 8 + row);
        if edge {
            assert!(c > 0.85, "row {row} is an edge: {c}");
        } else {
            assert!(c < 0.2, "row {row} is beside an edge: {c}");
        }
    }
    // The flap's point is inked at the middle column and its rows above are clear.
    assert!(coverage(&bmp, 8 + 7, 8 + 9) > 0.4);
    assert!(coverage(&bmp, 8 + 7, 8 + 6) < 0.05);
}

#[test]
fn mail_draws_at_the_sizes_and_scales_the_toolkit_uses_and_in_both_themes() {
    for scale in [1.0, 1.5, 2.0] {
        for size in [12.0, 16.0, 20.0] {
            for pal in [&LIGHT, &DARK] {
                let bmp = drawn(scale, pal.page, |p| {
                    p.icon(MAIL, size, 16.0, 16.0, pal.text)
                });
                let ground = [pal.page[2], pal.page[1], pal.page[0]];
                let inked = bmp.pixels.chunks(4).filter(|px| px[..3] != ground).count();
                assert!(
                    inked > 20,
                    "scale {scale}, size {size}: {inked} pixels of ink"
                );
            }
        }
    }
}

/// The sheet a person looks at: MAIL among six neighbours at 16 and 20 px, at scale 1 and 1.5,
/// light and dark. `cargo test -p mdshared-ui mail_sheet -- --ignored`, then open
/// target/specimen/mail.png and mail-150.png.
#[test]
#[ignore]
fn mail_sheet() {
    let names = [
        "MAIL",
        "COPY",
        "ANIMATION",
        "TABLE",
        "SEND",
        "KEYBOARD",
        "EDIT",
    ];
    let (w, h) = (7.0 * 44.0 + 8.0, 150.0);
    for (scale, file) in [(1.0, "mail.png"), (1.5, "mail-150.png")] {
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            for (half, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
                let oy = half as f32 * h / 2.0;
                p.fill(crate::gfx::Rect::new(0.0, oy, w, h / 2.0), pal.page);
                for (i, name) in names.iter().enumerate() {
                    let path = ALL.iter().find(|(n, _)| n == name).unwrap().1;
                    let cx = 30.0 + 44.0 * i as f32;
                    p.icon(path, 16.0, cx, oy + 20.0, pal.text);
                    p.icon(path, 20.0, cx, oy + 46.0, pal.text);
                    p.icon(path, 16.0, cx, oy + 68.0, pal.muted);
                }
            }
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        bmp.write_png(&out.join(file)).unwrap();
    }
}

// ---- the fourteen of TK-3 ----------------------------------------------------------------------

/// The names of the glyphs added for Purge's TK-3, in the order of the sheet.
const TK3: [&str; 14] = [
    "SPARK", "PAUSE", "CLOCK", "TREEMAP", "DRIVE", "KEY", "WINDOW", "HALF", "DIAMOND", "SHIELD",
    "LOCK", "FILTER", "BOX", "GEAR",
];

fn path_of(name: &str) -> &'static str {
    ALL.iter().find(|(n, _)| *n == name).unwrap().1
}

#[test]
fn each_tk3_glyph_is_in_the_list_once_under_its_name_with_the_path_commands_the_others_use() {
    for name in TK3 {
        assert_eq!(ALL.iter().filter(|(n, _)| *n == name).count(), 1, "{name}");
        assert!(
            path_of(name)
                .bytes()
                .all(|b| b" .,-+0123456789MmLlHhVvAaCcZz".contains(&b)),
            "{name}"
        );
    }
    let mut paths: Vec<&str> = ALL.iter().map(|(_, p)| *p).collect();
    paths.sort_unstable();
    paths.dedup();
    assert_eq!(paths.len(), ALL.len(), "no two icons share a drawing");
}

#[test]
fn each_tk3_glyph_inks_inside_the_grid_with_a_margin_and_is_not_lopsided() {
    for name in TK3 {
        let path = path_of(name);
        let bmp = drawn(1.0, [255, 255, 255], |p| {
            p.icon(path, 16.0, 16.0, 16.0, [0, 0, 0])
        });
        let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0, usize::MAX, 0);
        for y in 0..32 {
            for x in 0..32 {
                if coverage(&bmp, x, y) > 0.1 {
                    (x0, x1) = (x0.min(x), x1.max(x));
                    (y0, y1) = (y0.min(y), y1.max(y));
                }
            }
        }
        // `GEAR` is mdmail's cog, drawn out to the box (stroke included); the rest keep a margin.
        let margin = if name == "GEAR" { 0 } else { 1 };
        assert!(
            x0 >= 8 + margin && y0 >= 8 + margin && x1 <= 23 - margin && y1 <= 23 - margin,
            "{name} touches the edge"
        );
        // The ink's middle is within a pixel of the grid's middle.
        let (cx, cy) = ((x0 + x1) as f32 / 2.0 - 8.0, (y0 + y1) as f32 / 2.0 - 8.0);
        assert!(
            (cx - 7.5).abs() <= 1.0 && (cy - 7.5).abs() <= 1.0,
            "{name}: {cx}, {cy}"
        );
    }
}

#[test]
fn each_tk3_glyph_draws_at_the_sizes_and_scales_the_toolkit_uses_in_both_themes() {
    for name in TK3 {
        for scale in [1.0, 1.5, 2.0] {
            for size in [12.0, 14.0, 16.0, 20.0] {
                for pal in [&LIGHT, &DARK] {
                    let bmp = drawn(scale, pal.page, |p| {
                        p.icon(path_of(name), size, 16.0, 16.0, pal.text)
                    });
                    let ground = [pal.page[2], pal.page[1], pal.page[0]];
                    let inked = bmp.pixels.chunks(4).filter(|px| px[..3] != ground).count();
                    assert!(inked > 15, "{name} at {scale}x, {size}: {inked}");
                }
            }
        }
    }
}

#[test]
fn gear_renders_inside_its_box_with_an_open_bore() {
    for scale in [1.0, 1.5, 2.0] {
        for pal in [&LIGHT, &DARK] {
            let bmp = drawn(scale, pal.page, |p| {
                p.icon(path_of("GEAR"), 16.0, 16.0, 16.0, pal.text)
            });
            let ground = [pal.page[2], pal.page[1], pal.page[0]];
            let at = |gx: f32, gy: f32| {
                let (x, y) = (((8.0 + gx) * scale) as usize, ((8.0 + gy) * scale) as usize);
                let i = (y * bmp.width as usize + x) * 4;
                bmp.pixels[i..i + 3] != ground
            };
            // The bore at the middle is open ground; the body and a tooth are ink.
            assert!(!at(8.0, 8.0), "bore filled at {scale}x");
            assert!(at(8.0, 5.0), "body missing at {scale}x");
            assert!(at(8.0, 1.8), "top tooth missing at {scale}x");
            // Nothing is inked outside the 16 px box.
            let (w, h) = (bmp.width as usize, bmp.height as usize);
            let (lo, hi) = (
                (8.0 * scale) as usize,
                ((8.0 + 16.0) * scale).ceil() as usize,
            );
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) * 4;
                    if bmp.pixels[i..i + 3] != ground {
                        assert!(
                            x >= lo - 1 && x <= hi && y >= lo - 1 && y <= hi,
                            "ink outside at {x},{y} ({scale}x)"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn window_has_whole_pixel_edges_at_16_px() {
    let bmp = drawn(1.0, [255, 255, 255], |p| {
        p.icon(WINDOW, 16.0, 16.0, 16.0, [0, 0, 0])
    });
    for row in [3usize, 6, 12] {
        assert!(coverage(&bmp, 8 + 8, 8 + row) > 0.85, "row {row}");
    }
    for row in [2usize, 4, 5, 7, 13] {
        assert!(coverage(&bmp, 8 + 8, 8 + row) < 0.2, "row {row}");
    }
}

/// The sheet a person looks at: the fourteen glyphs of TK-3 and six existing ones, each at 12,
/// 14, 16 and 20 px (in the text colour) and at 16 px muted, at scale 1 and 1.5, light above and
/// dark below. `cargo test -p mdshared-ui tk3_sheet -- --ignored`, then open
/// target/specimen/tk3-glyphs.png and tk3-glyphs-150.png. The order is `TK3`, then the rest.
#[test]
#[ignore]
fn tk3_sheet() {
    let mut names: Vec<&str> = TK3.to_vec();
    names.extend(["RECENT", "INFO", "MAIL", "TABLE", "SEND", "MACRO"]);
    let step = 40.0;
    let (w, h) = (names.len() as f32 * step + 16.0, 300.0);
    for (scale, file) in [(1.0, "tk3-glyphs.png"), (1.5, "tk3-glyphs-150.png")] {
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            for (half, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
                let oy = half as f32 * h / 2.0;
                p.fill(crate::gfx::Rect::new(0.0, oy, w, h / 2.0), pal.page);
                for (i, name) in names.iter().enumerate() {
                    let path = path_of(name);
                    let cx = 28.0 + step * i as f32;
                    for (row, size) in [12.0, 14.0, 16.0, 20.0].into_iter().enumerate() {
                        p.icon(path, size, cx, oy + 20.0 + 26.0 * row as f32, pal.text);
                    }
                    p.icon(path, 16.0, cx, oy + 124.0, pal.muted);
                }
            }
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        bmp.write_png(&out.join(file)).unwrap();
    }
}

// ---- SPEAKER, the loudspeaker ------------------------------------------------------------------

#[test]
fn speaker_is_in_the_list_of_icons_under_its_name() {
    assert!(ALL.contains(&("SPEAKER", SPEAKER)));
    assert_eq!(ALL.iter().filter(|(n, _)| *n == "SPEAKER").count(), 1);
    assert!(
        SPEAKER
            .bytes()
            .all(|b| b" .,-+0123456789MmLlHhVvAaZz".contains(&b)),
        "only the path commands the other icons use"
    );
}

#[test]
fn speaker_stays_inside_the_grid_with_its_cone_on_the_left_and_waves_on_the_right() {
    let bmp = drawn(1.0, [255, 255, 255], |p| {
        p.icon(SPEAKER, 16.0, 16.0, 16.0, [0, 0, 0])
    });
    let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0, usize::MAX, 0);
    for y in 0..32 {
        for x in 0..32 {
            if coverage(&bmp, x, y) > 0.3 {
                (x0, x1) = (x0.min(x), x1.max(x));
                (y0, y1) = (y0.min(y), y1.max(y));
            }
        }
    }
    // The grid's corner is at 8, 8: the box starts at 2.5, the cone runs 3..13 down and the outer
    // wave reaches 12.5 + 3.25 across, so the ink stays in columns 1..=15 and rows 2..=13.
    assert!(x0 > 8 && x1 <= 8 + 15, "columns {x0}..={x1}");
    assert!(y0 >= 8 + 2 && y1 <= 8 + 13, "rows {y0}..={y1}");
    // Along the middle row: the cone's mouth (x 8.5) in column 8, the inner wave's crest (x 11.55)
    // in column 11, the outer one's (x 14.3) in column 14, and clear columns between them.
    let row = |x: usize| coverage(&bmp, 8 + x, 8 + 8);
    assert!(row(8) > 0.3, "the cone: {}", row(8));
    assert!(row(11) > 0.3, "the inner wave: {}", row(11));
    assert!(row(14) > 0.3, "the outer wave: {}", row(14));
    assert!(
        row(9) < 0.2 && row(12) < 0.2,
        "the gaps: {} {}",
        row(9),
        row(12)
    );
}

#[test]
fn speaker_draws_at_the_sizes_and_scales_the_toolkit_uses_and_in_both_themes() {
    for scale in [1.0, 1.5, 2.0] {
        for size in [12.0, 16.0, 20.0] {
            for pal in [&LIGHT, &DARK] {
                let bmp = drawn(scale, pal.page, |p| {
                    p.icon(SPEAKER, size, 16.0, 16.0, pal.text)
                });
                let ground = [pal.page[2], pal.page[1], pal.page[0]];
                let inked = bmp.pixels.chunks(4).filter(|px| px[..3] != ground).count();
                assert!(
                    inked > 20,
                    "scale {scale}, size {size}: {inked} pixels of ink"
                );
            }
        }
    }
}

// ---- the seven from mdmix ----------------------------------------------------------------------

/// The names of the glyphs moved here from mdmix, in the order of the sheet.
const MDMIX: [&str; 7] = ["MUTED", "MIC", "MIXER", "CHIP", "WAVE", "BULB", "CHAIN"];

/// The first and last columns and rows of the grid (0 to 15 inside it, less or more outside)
/// that `path` inks at 16 px and scale 1, where a pixel counts as ink above `least` coverage.
fn ink_box(path: &str, least: f32) -> (i32, i32, i32, i32) {
    let bmp = drawn(1.0, [255, 255, 255], |p| {
        p.icon(path, 16.0, 16.0, 16.0, [0, 0, 0])
    });
    let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0, usize::MAX, 0);
    for y in 0..32 {
        for x in 0..32 {
            if coverage(&bmp, x, y) > least {
                (x0, x1) = (x0.min(x), x1.max(x));
                (y0, y1) = (y0.min(y), y1.max(y));
            }
        }
    }
    let grid = |v: usize| v as i32 - 8;
    (grid(x0), grid(x1), grid(y0), grid(y1))
}

#[test]
fn each_mdmix_glyph_is_in_the_list_once_under_its_name_with_the_path_commands_the_others_use() {
    for name in MDMIX {
        assert_eq!(ALL.iter().filter(|(n, _)| *n == name).count(), 1, "{name}");
        assert!(
            path_of(name)
                .bytes()
                .all(|b| b" .,-+0123456789MmLlHhVvAaCcSsZz".contains(&b)),
            "{name}"
        );
    }
    let mut paths: Vec<&str> = ALL.iter().map(|(_, p)| *p).collect();
    paths.sort_unstable();
    paths.dedup();
    assert_eq!(paths.len(), ALL.len(), "no two icons share a drawing");
}

#[test]
fn each_mdmix_glyph_inks_inside_the_grid_and_is_not_lopsided() {
    for name in MDMIX {
        let (x0, x1, y0, y1) = ink_box(path_of(name), 0.1);
        // Inside the grid. Not the TK-3 margin of a clear pixel at every edge: mdmix's paths,
        // kept as they are, reach the edge pixels with their strokes' soft edges (`BULB`'s foot
        // at y 14.5 inks row 15, `CHAIN`'s first box at x 1.5 inks column 0).
        assert!(
            x0 >= 0 && y0 >= 0 && x1 <= 15 && y1 <= 15,
            "{name} leaves the grid: {x0}..={x1}, {y0}..={y1}"
        );
        // The ink's middle is within a pixel of the grid's middle, across and down; the muted
        // speaker is held to the speaker's own place instead (its cone is on the left).
        let (cx, cy) = ((x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0);
        if name != "MUTED" {
            assert!((cx - 7.5).abs() <= 1.0, "{name}: across {cx}");
        }
        assert!((cy - 7.5).abs() <= 1.0, "{name}: down {cy}");
    }
}

#[test]
fn each_mdmix_glyph_draws_at_the_sizes_and_scales_the_toolkit_uses_in_both_themes() {
    for name in MDMIX {
        for scale in [1.0, 1.5, 2.0] {
            for size in [12.0, 14.0, 16.0, 20.0] {
                for pal in [&LIGHT, &DARK] {
                    let bmp = drawn(scale, pal.page, |p| {
                        p.icon(path_of(name), size, 16.0, 16.0, pal.text)
                    });
                    let ground = [pal.page[2], pal.page[1], pal.page[0]];
                    let inked = bmp.pixels.chunks(4).filter(|px| px[..3] != ground).count();
                    assert!(inked > 15, "{name} at {scale}x, {size}: {inked}");
                }
            }
        }
    }
}

#[test]
fn muted_is_the_speakers_box_and_cone_with_a_cross_where_the_waves_were() {
    // The body is the same path, so the two swap with no jump.
    let body = |p: &'static str| &p[..p.find('z').unwrap() + 1];
    assert_eq!(body(MUTED), body(SPEAKER));
    // And the same pixels: up to the cone's mouth (columns 0 to 8 of the grid; column 9 holds
    // the mouth's soft edge and the cross's) the two are one drawing.
    let speaker = drawn(1.0, [255, 255, 255], |p| {
        p.icon(SPEAKER, 16.0, 16.0, 16.0, [0, 0, 0])
    });
    let muted = drawn(1.0, [255, 255, 255], |p| {
        p.icon(MUTED, 16.0, 16.0, 16.0, [0, 0, 0])
    });
    for y in 0..32 {
        for x in 0..8 + 9 {
            assert_eq!(coverage(&speaker, x, y), coverage(&muted, x, y), "{x}, {y}");
        }
    }
    // Right of it, a cross: its middle (12.25, 8) inked, its arms' ends too, and the point
    // between two arms on the middle row clear.
    let at = |x: usize, y: usize| coverage(&muted, 8 + x, 8 + y);
    assert!(at(12, 8) > 0.5, "the crossing: {}", at(12, 8));
    assert!(at(10, 6) > 0.3 && at(13, 6) > 0.3, "the top ends");
    assert!(at(10, 9) > 0.3 && at(13, 9) > 0.3, "the bottom ends");
    assert!(at(10, 8) < 0.2 && at(14, 8) < 0.2, "between the arms");
    // Its ink stays inside the speaker's own columns and rows, so the two sit in one place.
    let (sx0, sx1, sy0, sy1) = ink_box(SPEAKER, 0.3);
    let (mx0, mx1, my0, my1) = ink_box(MUTED, 0.3);
    assert!(mx0 == sx0 && mx1 <= sx1 && my0 >= sy0 && my1 <= sy1);
}

#[test]
fn mixer_has_three_faders_with_their_knobs_at_three_heights() {
    let bmp = drawn(1.0, [255, 255, 255], |p| {
        p.icon(MIXER, 16.0, 16.0, 16.0, [0, 0, 0])
    });
    // Each fader's knob is the one row where its line is crossed: wide ink beside the line.
    for (line, knob) in [(4usize, 5usize), (8, 10), (12, 6)] {
        let beside =
            |y: usize| coverage(&bmp, 8 + line - 1, 8 + y) + coverage(&bmp, 8 + line + 1, 8 + y);
        let row = (2..14)
            .max_by(|&a, &b| beside(a).total_cmp(&beside(b)))
            .unwrap();
        assert!(row.abs_diff(knob) <= 1, "fader at {line}: knob on {row}");
        assert!(
            coverage(&bmp, 8 + line, 8 + 12) > 0.3,
            "fader at {line} runs down"
        );
    }
}

/// The sheet a person looks at: the seven glyphs from mdmix and their neighbours (the speaker
/// beside its muted twin, the two lying sliders beside the mixer), each at 12, 14, 16 and 20 px
/// in the text colour and at 16 px muted, at scale 1 and 1.5, light above and dark below.
/// `cargo test -p mdshared-ui mdmix_glyph_sheet -- --ignored`, then open
/// target/specimen/mdmix-glyphs.png and mdmix-glyphs-150.png. The whole set is on the icon
/// sheet (`icon_sheet`).
#[test]
#[ignore]
fn mdmix_glyph_sheet() {
    let names = [
        "SPEAKER", "MUTED", "MIC", "SLIDERS", "MIXER", "CHIP", "WAVE", "BULB", "CHAIN", "GEAR",
        "SPARK",
    ];
    glyph_sheet(&names, "mdmix-glyphs");
}

fn glyph_sheet(names: &[&str], stem: &str) {
    let step = 40.0;
    let (w, h) = (names.len() as f32 * step + 16.0, 300.0);
    for (scale, file) in [
        (1.0, format!("{stem}.png")),
        (1.5, format!("{stem}-150.png")),
    ] {
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            for (half, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
                let oy = half as f32 * h / 2.0;
                p.fill(crate::gfx::Rect::new(0.0, oy, w, h / 2.0), pal.page);
                for (i, name) in names.iter().enumerate() {
                    let path = path_of(name);
                    let cx = 28.0 + step * i as f32;
                    for (row, size) in [12.0, 14.0, 16.0, 20.0].into_iter().enumerate() {
                        p.icon(path, size, cx, oy + 20.0 + 26.0 * row as f32, pal.text);
                    }
                    p.icon(path, 16.0, cx, oy + 124.0, pal.muted);
                }
            }
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}

#[test]
#[ignore]
fn mdfile_glyph_sheet() {
    glyph_sheet(
        &[
            "ARROW_UP",
            "HOME",
            "NEW_FOLDER",
            "USB",
            "OUTLINE",
            "GRID_VIEW",
            "TREE_VIEW",
            "TERMINAL",
        ],
        "mdfile-glyphs",
    );
}

#[test]
fn file_manager_icons_match_the_look_a_paths_pixel_for_pixel() {
    // Reference: mdfile docs/mockups/kit.js (G, lines 28 and 60–62) and kit.css
    // (.win, svg.g). Render directly, without the painter's cache, sizing or stroke defaults.
    let reference = [
        ("ARROW_UP", ARROW_UP, "M8 13V3M4 7l4-4 4 4"),
        ("HOME", HOME, "M2.5 7.5L8 2.5l5.5 5v6H10v-4H6v4H2.5z"),
        (
            "NEW_FOLDER",
            NEW_FOLDER,
            "M1.5 4a1 1 0 0 1 1-1h3.2l1.5 1.5h6.3a1 1 0 0 1 1 1V8M8 13H2.500a1 1 0 0 1-1-1V4M12 10.500v4M10 12.500h4",
        ),
        ("USB", USB, "M5.5 6h5v8h-5zM6.5 6V2.5h3V6"),
        (
            "OUTLINE",
            OUTLINE,
            "M5.5 4h8M5.5 8h8M5.5 12h8M2.275 4a.325 .325 0 1 0 .65 0a.325 .325 0 1 0-.65 0zM2.275 8a.325 .325 0 1 0 .65 0a.325 .325 0 1 0-.65 0zM2.275 12a.325 .325 0 1 0 .65 0a.325 .325 0 1 0-.65 0z",
        ),
        (
            "GRID_VIEW",
            GRID_VIEW,
            "M2.5 2.5h4.5v4.5H2.5zM9 2.5h4.5v4.5H9zM2.5 9h4.5v4.5H2.5zM9 9h4.5v4.5H9z",
        ),
        (
            "TREE_VIEW",
            TREE_VIEW,
            "M2.5 3.5h6M5.5 8h8M5.5 12.5h8M3.5 3.5v9h2M3.5 8h2",
        ),
        (
            "TERMINAL",
            TERMINAL,
            "M2 3h12a.5 .5 0 0 1 .5 .5v9a.5 .5 0 0 1-.5 .5H2a.5 .5 0 0 1-.5-.5v-9A.5 .5 0 0 1 2 3zM4.500 6.500L6.500 8.500 4.500 10.500M8 10.500h3.500",
        ),
    ];
    let mut stroke = zeno::Stroke::new(1.25);
    stroke.cap(zeno::Cap::Round).join(zeno::Join::Round);
    for (name, path, svg) in reference {
        assert_eq!(ALL.iter().filter(|(n, _)| *n == name).count(), 1, "{name}");
        assert_eq!(path_of(name), path, "{name}");
        assert_eq!(path, svg, "{name}");
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let side = (16.0 * scale) as u32;
            let (mask, _) = zeno::Mask::new(svg)
                .style(stroke)
                .transform(Some(zeno::Transform::scale(scale, scale)))
                .size(side, side)
                .render();
            let bmp = drawn(scale, [0; 3], |p| p.icon(path, 16.0, 16.0, 16.0, [255; 3]));
            assert!(mask.contains(&255), "{name} at {scale}x has no solid ink");
            for (i, px) in bmp.pixels.chunks(4).enumerate() {
                let x = i as u32 % bmp.width;
                let y = i as u32 / bmp.width;
                let inside = side / 2..side + side / 2;
                let a = if inside.contains(&x) && inside.contains(&y) {
                    mask[((y - side / 2) * side + x - side / 2) as usize]
                } else {
                    0
                };
                // The painter blends in 256ths: white on black rounds down by one
                // below half coverage, except where there is no ink.
                let gray = if (1..128).contains(&a) { a - 1 } else { a };
                assert_eq!(px, [gray, gray, gray, 255], "{name} at {scale}x ({x}, {y})");
            }
        }
    }
}

#[test]
fn star_and_arrow_up_glyphs_are_listed_centered_and_ink_in_both_themes() {
    for name in ["STAR", "ARROW_UP"] {
        assert_eq!(ALL.iter().filter(|(n, _)| *n == name).count(), 1, "{name}");
        let path = path_of(name);
        let (x0, x1, y0, y1) = ink_box(path, 0.1);
        assert!(
            x0 >= 0 && y0 >= 0 && x1 <= 15 && y1 <= 15,
            "{name} leaves the grid: {x0}..={x1}, {y0}..={y1}"
        );
        let (cx, cy) = ((x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0);
        assert!((cx - 7.5).abs() <= 1.0, "{name}: across {cx}");
        assert!((cy - 7.5).abs() <= 1.0, "{name}: down {cy}");
        for pal in [&LIGHT, &DARK] {
            let bmp = drawn(1.0, pal.page, |p| p.icon(path, 16.0, 16.0, 16.0, pal.text));
            let ground = [pal.page[2], pal.page[1], pal.page[0]];
            let inked = bmp.pixels.chunks(4).filter(|px| px[..3] != ground).count();
            assert!(inked > 15, "{name}: {inked} inked pixels");
        }
    }
}

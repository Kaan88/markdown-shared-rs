//! The badge's sizes: the normal one unchanged, the small one, and the corner of an icon.

use super::*;
use crate::{
    controls::tests::{PALETTES, pixel},
    gfx::Gfx,
};
use mdshared_text::Bitmap;

const SMALL: BadgeSize = BadgeSize::Small;

/// A page with `draw` on it at `scale`.
fn page(pal: &Palette, scale: f32, draw: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
    let mut bmp = Bitmap::new(120, 90);
    bmp.clear(pal.page);
    draw(&mut Painter::new(&mut bmp, &mut Gfx::new(), scale));
    bmp
}

fn width(badge: Badge<'_>, size: BadgeSize) -> f32 {
    width_at(1.0, badge, size)
}

/// [`width`] on a painter of `scale`: a font may space its letters by the size it is shaped at.
fn width_at(scale: f32, badge: Badge<'_>, size: BadgeSize) -> f32 {
    let mut out = 0.0;
    page(&PALETTES[0], scale, |p| {
        out = badge_width_sized(p, badge, size)
    });
    out
}

/// `badge_width` as it was before the sizes, copied whole.
fn width_before(p: &mut Painter, badge: Badge<'_>) -> f32 {
    (p.measure(Face::Semibold, 11.0, &badge.text()) + 2.0 * 8.0)
        .ceil()
        .max(22.0)
}

/// `draw_badge` as it was before the sizes, copied whole.
fn draw_before(p: &mut Painter, pal: &Palette, r: Rect, badge: Badge<'_>, emphasized: bool) {
    if !sane(r) {
        return;
    }
    let radius = r.h / 2.0;
    let ink = if emphasized {
        p.rbox(r, radius, pal.accent);
        pal.on_accent
    } else {
        p.frame(r, radius, pal.field, pal.line);
        pal.text
    };
    let clip = p.clip(r);
    p.text_center(Face::Semibold, 11.0, r, &badge.text(), ink);
    p.restore(clip);
}

#[test]
fn a_badge_of_the_normal_size_measures_and_draws_as_it_did_before_the_sizes() {
    assert_eq!(BadgeSize::default(), BadgeSize::Normal);
    assert_eq!(BadgeSize::Normal.height(), BADGE_H);
    let badges = [
        Badge::Count(0),
        Badge::Count(7),
        Badge::Count(100),
        Badge::Count(12_345),
        Badge::Count(u64::MAX),
        Badge::Label("New"),
        Badge::Label(""),
    ];
    let boxes = [
        Rect::new(10.0, 12.0, 68.0, BADGE_H),
        Rect::new(7.3, 9.65, 30.2, 17.5),
    ];
    for pal in PALETTES {
        for scale in [1.0, 1.5] {
            for badge in badges {
                for (emphasized, r) in [(false, boxes[0]), (true, boxes[0]), (true, boxes[1])] {
                    let was = page(&pal, scale, |p| {
                        let w = width_before(p, badge);
                        assert_eq!(badge_width(p, badge), w);
                        assert_eq!(badge_width_sized(p, badge, BadgeSize::Normal), w);
                        draw_before(p, &pal, r, badge, emphasized);
                    });
                    let now = page(&pal, scale, |p| {
                        draw_badge(p, &pal, r, badge, emphasized);
                    });
                    let sized = page(&pal, scale, |p| {
                        draw_badge_sized(p, &pal, r, badge, emphasized, BadgeSize::Normal);
                    });
                    assert!(was.pixels == now.pixels, "{badge:?} at {scale}");
                    assert!(was.pixels == sized.pixels, "{badge:?} at {scale}");
                }
            }
        }
    }
}

#[test]
fn a_small_badge_is_a_tighter_pill_and_says_99_plus_above_99() {
    assert_eq!(SMALL.height(), BADGE_SMALL_H);
    assert_eq!(BADGE_SMALL_H, 14.0);
    // One digit is a circle; two are a short pill; every count above 99 is as wide as "99+".
    // The widths beyond the circle's are the font's: only their order is fixed.
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for n in 0..10 {
            let w = width_at(scale, Badge::Count(n), SMALL);
            assert_eq!(w, BADGE_SMALL_H, "{n} at {scale}");
        }
        // So is any other single character, however wide, and nothing at all.
        for label in ["", "!", "W", "\u{4e00}"] {
            let w = width_at(scale, Badge::Label(label), SMALL);
            assert_eq!(w, BADGE_SMALL_H, "{label:?} at {scale}");
        }
        let capped = width_at(scale, Badge::Count(100), SMALL);
        for n in [10, 42, 99] {
            let w = width_at(scale, Badge::Count(n), SMALL);
            assert!(w >= BADGE_SMALL_H && w < capped, "{n} at {scale}: {w}");
        }
    }
    // The normal size has no such rule: it stays the measured width with a minimum.
    page(&PALETTES[0], 1.0, |p| {
        for n in 0..10 {
            let badge = Badge::Count(n);
            assert_eq!(badge_width(p, badge), width_before(p, badge), "{n}");
        }
    });
    let capped = width(Badge::Count(100), SMALL);
    assert!(capped > width(Badge::Count(99), SMALL));
    for n in [101, 1_000, 12_345, u64::MAX] {
        assert_eq!(width(Badge::Count(n), SMALL), capped, "{n}");
        assert_eq!(SMALL.text(Badge::Count(n)), "99+");
    }
    assert_eq!(width(Badge::Label("99+"), SMALL), capped);
    assert_eq!(SMALL.text(Badge::Count(99)), "99");
    assert_eq!(SMALL.text(Badge::Count(0)), "0");
    assert_eq!(SMALL.text(Badge::Label("New")), "New");
    // The normal size still shows the exact count, and is the wider of the two.
    assert_eq!(BadgeSize::Normal.text(Badge::Count(12_345)), "12,345");
    for badge in [
        Badge::Count(7),
        Badge::Count(42),
        Badge::Count(12_345),
        Badge::Label("New"),
    ] {
        assert!(
            width(badge, SMALL) < width(badge, BadgeSize::Normal),
            "{badge:?}"
        );
    }
}

#[test]
fn a_small_badge_draws_its_pill_in_the_palettes_colours_and_its_count_up_to_99() {
    for pal in PALETTES {
        for scale in [1.0, 1.5] {
            // As wide as "99+" at this scale, so that no font's text is cut short and the
            // comparisons below are between whole texts.
            let w = width_at(scale, Badge::Count(100), SMALL);
            let r = Rect::new(40.0, 20.0, w, BADGE_SMALL_H);
            let s = |logical: f32| (logical * scale).round() as usize;
            let draw = |badge: Badge<'_>, emphasized: bool| {
                page(&pal, scale, |p| {
                    draw_badge_sized(p, &pal, r, badge, emphasized, SMALL)
                })
            };
            let blank = page(&pal, scale, |_| ());
            let loud = draw(Badge::Count(1), true);
            let quiet = draw(Badge::Count(1), false);
            // The pill's fill beside the digit, and the page at the box's corner, outside
            // the round end.
            assert_eq!(pixel(&loud, s(42.0), s(27.0)), pal.accent);
            assert_eq!(pixel(&quiet, s(42.0), s(27.0)), pal.field);
            assert_eq!(pixel(&loud, s(40.0), s(20.0)), pal.page);
            assert_eq!(pixel(&quiet, s(40.0), s(20.0)), pal.page);
            // The digit is drawn, and differs with the count up to 99 and no further.
            assert!(loud.pixels != draw(Badge::Label(""), true).pixels);
            assert!(loud.pixels != draw(Badge::Count(8), true).pixels);
            let capped = draw(Badge::Count(100), true);
            assert!(capped.pixels != draw(Badge::Count(99), true).pixels);
            assert!(capped.pixels == draw(Badge::Count(54_321), true).pixels);
            assert!(capped.pixels == draw(Badge::Label("99+"), true).pixels);
            // Nothing is drawn outside the box, by a device pixel of snapping.
            let (x0, x1, y0, y1) = (s(40.0) - 1, s(r.right()) + 1, s(20.0) - 1, s(34.0) + 1);
            for y in 0..90 {
                for x in 0..120 {
                    if !(x0..x1).contains(&x) || !(y0..y1).contains(&y) {
                        for bmp in [&loud, &quiet, &capped] {
                            assert_eq!(pixel(bmp, x, y), pixel(&blank, x, y), "{x}, {y}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_small_badge_draws_ten_pixel_text_centred_in_its_pill_and_the_normal_one_eleven() {
    // Compared with the pill and the text drawn by hand, so nothing here depends on how high
    // or wide the font's digits are.
    let r = Rect::new(40.0, 20.0, 30.0, BADGE_SMALL_H);
    for pal in PALETTES {
        for scale in [1.0, 1.5] {
            let by_hand = |size: f32| {
                page(&pal, scale, |p| {
                    p.rbox(r, r.h / 2.0, pal.accent);
                    p.text_center(Face::Semibold, size, r, "8", pal.on_accent);
                })
            };
            let drawn = |size: BadgeSize| {
                page(&pal, scale, |p| {
                    draw_badge_sized(p, &pal, r, Badge::Count(8), true, size)
                })
            };
            assert!(drawn(SMALL).pixels == by_hand(10.0).pixels, "at {scale}");
            let normal = drawn(BadgeSize::Normal);
            assert!(normal.pixels == by_hand(11.0).pixels, "at {scale}");
            assert!(by_hand(10.0).pixels != by_hand(11.0).pixels, "at {scale}");
        }
    }
}

#[test]
fn a_corner_badge_overlaps_the_icons_top_right_corner_and_grows_to_the_left() {
    let icon = Rect::new(14.0, 30.0, 20.0, 20.0);
    // A circle: 6 px past the icon's top and right, 8 px over it.
    let r = badge_corner(icon, 14.0, SMALL);
    assert_eq!(r, Rect::new(26.0, 24.0, 14.0, 14.0));
    assert!(r.contains(icon.right(), icon.y), "it covers the corner");
    // A wider badge keeps its right edge and its top: inside a 48 px rail.
    let wide = badge_corner(icon, 23.0, SMALL);
    assert_eq!(wide, Rect::new(17.0, 24.0, 23.0, 14.0));
    assert!(wide.right() <= 48.0);
    // The normal size, the same way, by two fifths of its height.
    let r = badge_corner(icon, 30.0, BadgeSize::Normal);
    assert_eq!(r, Rect::new(13.0, 21.0, 30.0, 22.0));
    // A width out of reason is a circle; an icon of a negative size is a point; an icon
    // that is not of numbers gives nothing.
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -9.0, 0.0, 3.0] {
        assert_eq!(
            badge_corner(icon, bad, SMALL),
            Rect::new(26.0, 24.0, 14.0, 14.0),
            "{bad}"
        );
    }
    assert_eq!(
        badge_corner(Rect::new(14.0, 30.0, -20.0, -20.0), 14.0, SMALL),
        Rect::new(6.0, 24.0, 14.0, 14.0)
    );
    for bad in [f32::NAN, f32::INFINITY] {
        for icon in [
            Rect::new(bad, 30.0, 20.0, 20.0),
            Rect::new(14.0, bad, 20.0, 20.0),
            Rect::new(14.0, 30.0, bad, 20.0),
            Rect::new(14.0, 30.0, 20.0, bad),
        ] {
            assert_eq!(badge_corner(icon, 14.0, SMALL), Rect::default());
        }
    }
    // Drawn on an icon: the badge is over the icon's corner, the icon shows beside it.
    for pal in PALETTES {
        let bmp = page(&pal, 1.0, |p| {
            p.fill(icon, pal.text);
            let w = badge_width_sized(p, Badge::Count(3), SMALL);
            let r = badge_corner(icon, w, SMALL);
            draw_badge_sized(p, &pal, r, Badge::Count(3), true, SMALL);
        });
        // Near the circle's two ends, clear of the digit in any font.
        assert_eq!(pixel(&bmp, 27, 31), pal.accent, "over the icon");
        assert_eq!(pixel(&bmp, 38, 31), pal.accent, "past its right edge");
        assert_eq!(pixel(&bmp, 16, 45), pal.text, "the icon beside it");
    }
}

#[test]
fn a_sized_badge_in_a_rectangle_out_of_reason_draws_nothing() {
    let pal = PALETTES[0];
    let blank = page(&pal, 1.0, |_| ());
    let (nan, inf) = (f32::NAN, f32::INFINITY);
    let drawn = page(&pal, 1.0, |p| {
        for size in [BadgeSize::Normal, SMALL] {
            for r in [
                Rect::default(),
                Rect::new(nan, 10.0, 14.0, 14.0),
                Rect::new(10.0, 10.0, inf, 14.0),
                Rect::new(10.0, 10.0, 14.0, nan),
                Rect::new(10.0, 10.0, -14.0, 14.0),
                Rect::new(f32::MAX, 10.0, f32::MAX, 14.0),
                badge_corner(Rect::new(nan, nan, nan, nan), nan, size),
            ] {
                draw_badge_sized(p, &pal, r, Badge::Count(u64::MAX), true, size);
                draw_badge_sized(p, &pal, r, Badge::Label(""), false, size);
            }
        }
    });
    assert!(drawn.pixels == blank.pixels);
    // A box too small for its text clips it and does not panic.
    page(&pal, 1.5, |p| {
        let r = Rect::new(10.0, 10.0, 3.0, 2.0);
        draw_badge_sized(p, &pal, r, Badge::Count(1_000), true, SMALL);
    });
}

#[test]
#[ignore = "writes a picture to look at"]
fn small_badge_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    let names = ["light", "dark", "hc-light", "hc-dark"];
    for (pal, theme) in PALETTES.into_iter().zip(names) {
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            let mut bmp = Bitmap::new((220.0 * scale) as u32, (110.0 * scale) as u32);
            bmp.clear(pal.page);
            {
                let mut gfx = Gfx::new();
                let p = &mut Painter::new(&mut bmp, &mut gfx, scale);
                // A 48 px rail of icons with corner badges, a second column of quiet ones,
                // and the normal badge to compare.
                p.fill(Rect::new(0.0, 0.0, 48.0, 110.0), pal.pane);
                let counts = [
                    (1, true),
                    (42, true),
                    (100, true),
                    (7, false),
                    (64, false),
                    (1_234, false),
                ];
                for (i, (n, loud)) in counts.into_iter().enumerate() {
                    let x = 14.0 + 60.0 * (i / 3) as f32;
                    let icon = Rect::new(x, 12.0 + 32.0 * (i % 3) as f32, 20.0, 20.0);
                    p.icon(crate::glyph::FOLDER, 20.0, icon.cx(), icon.cy(), pal.text);
                    let w = badge_width_sized(p, Badge::Count(n), SMALL);
                    let r = badge_corner(icon, w, SMALL);
                    draw_badge_sized(p, &pal, r, Badge::Count(n), loud, SMALL);
                }
                for (i, n) in [7, 1_234].into_iter().enumerate() {
                    let w = badge_width(p, Badge::Count(n));
                    let r = Rect::new(130.0, 12.0 + 32.0 * i as f32, w, BADGE_H);
                    draw_badge(p, &pal, r, Badge::Count(n), i == 0);
                }
            }
            bmp.write_png(&out.join(format!("small-badge-{theme}{suffix}.png")))
                .unwrap();
        }
    }
}

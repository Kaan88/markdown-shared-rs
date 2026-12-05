//! The status chip: its width from its label and glyph, its colours from the palette, the high
//! contrast override, the contrast of its ink, and that the badge it sits beside is unchanged.
//! Nothing here depends on how wide a font draws: widths are compared with `Painter::measure`
//! and colours with pixels.

use super::*;
use crate::{
    controls::tests::{PALETTES, pixel},
    cover::contrast,
    gfx::{Gfx, mix},
    glyph,
    theme::{DARK, LIGHT},
    tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT, Tokens},
};
use mdshared_text::Bitmap;

const TONES: [StatusTone; 6] = [
    StatusTone::Neutral,
    StatusTone::Outline,
    StatusTone::Info,
    StatusTone::Success,
    StatusTone::Warning,
    StatusTone::Error,
];

/// A 160 by 60 page of `pal` with `draw` on it at `scale`.
fn page(pal: &Palette, scale: f32, draw: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
    let mut bmp = Bitmap::new((160.0 * scale) as u32, (60.0 * scale) as u32);
    bmp.clear(pal.page);
    draw(&mut Painter::new(&mut bmp, &mut Gfx::new(), scale));
    bmp
}

fn measured(scale: f32, badge: StatusBadge<'_>) -> (f32, f32) {
    let (mut w, mut text) = (0.0, 0.0);
    page(&LIGHT, scale, |p| {
        w = status_badge_width(p, badge);
        text = p.measure(Face::Ui, 11.5, badge.label());
    });
    (w, text)
}

#[test]
fn the_width_is_the_padding_the_glyph_and_the_label_rounded_up() {
    for scale in [1.0, 1.5] {
        let plain = StatusBadge::new("Likely", StatusTone::Warning);
        let (w, text) = measured(scale, plain);
        assert_eq!(w, (16.0 + text).ceil().max(STATUS_BADGE_H));
        let (w_glyph, _) = measured(scale, plain.glyph(glyph::WARN));
        assert_eq!(w_glyph, (16.0 + 12.0 + 4.0 + text).ceil());
        let (long, _) = measured(
            scale,
            StatusBadge::new("Signed by Mozilla Corporation", StatusTone::Success),
        );
        assert!(long > w);
    }
}

#[test]
fn a_leading_glyph_adds_its_width_and_gap_and_draws_before_the_label() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5, 2.0] {
            for with_glyph in [false, true] {
                let plain = StatusBadge::new("Likely", StatusTone::Warning);
                let badge = if with_glyph {
                    plain.glyph(glyph::WARN)
                } else {
                    plain
                };
                let lead = if with_glyph { 16.0 } else { 0.0 };
                let actual = page(pal, scale, |p| {
                    let width = status_badge_width(p, badge);
                    let r = Rect::new(12.0, 12.0, width, STATUS_BADGE_H);
                    draw_status_badge(p, pal, r, badge, false);
                });
                let expected = page(pal, scale, |p| {
                    let text = p.measure(Face::Ui, 11.5, "Likely");
                    let width = (16.0 + lead + text).ceil().max(20.0);
                    let r = Rect::new(12.0, 12.0, width, 20.0);
                    let colors = status_colors(pal, StatusTone::Warning, false);
                    let left = 20.0 + (width - 16.0 - lead - text) / 2.0;
                    p.frame(r, 10.0, colors.fill, colors.line);
                    if with_glyph {
                        p.icon(glyph::WARN, 12.0, left + 6.0, r.cy(), colors.ink);
                    }
                    let x = left + lead;
                    p.text(
                        Face::Ui,
                        11.5,
                        x,
                        r.cy(),
                        "Likely",
                        colors.ink,
                        r.right() - 8.0 - x,
                    );
                });
                assert_eq!(
                    actual.pixels, expected.pixels,
                    "glyph={with_glyph}, scale={scale}"
                );
            }
        }
    }
}

#[test]
fn an_empty_label_leaves_out_the_gap_and_with_no_glyph_the_chip_is_a_circle() {
    for scale in [1.0, 1.5] {
        let empty = StatusBadge::new("", StatusTone::Info);
        assert_eq!(measured(scale, empty).0, STATUS_BADGE_H);
        assert_eq!(measured(scale, empty.glyph(glyph::INFO)).0, 28.0);
    }
}

#[test]
fn the_getters_give_back_what_was_built() {
    let b = StatusBadge::new("Clean", StatusTone::Success).glyph(glyph::CHECK);
    assert_eq!(b.label(), "Clean");
    assert_eq!(b.tone(), StatusTone::Success);
}

#[test]
fn the_four_severities_are_the_info_bars_colours_on_light_and_dark() {
    for pal in [LIGHT, DARK] {
        for (tone, severity) in [
            (StatusTone::Info, Severity::Info),
            (StatusTone::Success, Severity::Success),
            (StatusTone::Warning, Severity::Warning),
            (StatusTone::Error, Severity::Error),
        ] {
            assert_eq!(
                status_colors(&pal, tone, false),
                severity_colors_in(severity, &pal, false),
                "{tone:?} on dark={}",
                pal.dark
            );
        }
    }
}

#[test]
fn neutral_and_outline_take_their_colours_from_the_palette() {
    for pal in [LIGHT, DARK] {
        let n = status_colors(&pal, StatusTone::Neutral, false);
        assert_eq!((n.fill, n.line), (pal.hover, pal.line));
        let o = status_colors(&pal, StatusTone::Outline, false);
        assert_eq!((o.fill, o.line), (pal.page, pal.popup_line));
        for c in [n, o] {
            assert!(contrast(c.ink, c.fill) >= ACCENT_CONTRAST);
        }
    }
}

#[test]
fn every_tone_reads_at_4_5_to_1_on_light_and_dark() {
    for pal in [LIGHT, DARK] {
        for tone in TONES {
            let c = status_colors(&pal, tone, false);
            assert!(contrast(c.ink, c.fill) >= ACCENT_CONTRAST, "{tone:?}");
        }
    }
}

/// The accents of the sweep: 36 hues at three lightness levels, by a plain HSL conversion.
fn accents() -> Vec<Rgb> {
    let mut out = Vec::new();
    for h in 0..36 {
        for l in [0.3_f32, 0.5, 0.7] {
            let (h, s) = (h as f32 * 10.0, 0.8_f32);
            let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
            let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
            let m = l - c / 2.0;
            let (r, g, b) = match (h / 60.0) as u32 {
                0 => (c, x, 0.0),
                1 => (x, c, 0.0),
                2 => (0.0, c, x),
                3 => (0.0, x, c),
                4 => (x, 0.0, c),
                _ => (c, 0.0, x),
            };
            out.push([r, g, b].map(|v| ((v + m) * 255.0).round() as u8));
        }
    }
    out
}

#[test]
fn every_tone_reads_for_any_accent_light_or_dark() {
    for dark in [false, true] {
        for accent in accents() {
            let pal = Tokens::new(dark).with_accent(accent).palette;
            for tone in TONES {
                let c = status_colors(&pal, tone, false);
                assert!(
                    contrast(c.ink, c.fill) >= ACCENT_CONTRAST,
                    "{tone:?} dark={dark} accent={accent:?}"
                );
            }
        }
    }
}

#[test]
fn every_tone_reads_when_the_surfaces_lean_towards_the_accent_as_purges_do() {
    // Purge mixes page, popup, hover and line towards the accent by up to 0.04 x 1.5.
    for dark in [false, true] {
        for accent in accents() {
            for lean in [0.03, 0.06] {
                let mut base = Tokens::new(dark).palette;
                for surface in [
                    &mut base.page,
                    &mut base.popup,
                    &mut base.hover,
                    &mut base.line,
                ] {
                    *surface = mix(*surface, accent, lean);
                }
                let pal = Tokens {
                    palette: base,
                    ..Tokens::new(dark)
                }
                .with_accent(accent)
                .palette;
                for tone in TONES {
                    let c = status_colors(&pal, tone, false);
                    assert!(
                        contrast(c.ink, c.fill) >= ACCENT_CONTRAST,
                        "{tone:?} dark={dark} accent={accent:?} lean={lean}"
                    );
                }
            }
        }
    }
}

#[test]
fn high_contrast_is_the_page_with_the_text_colour_for_line_and_ink() {
    for (pal, flag) in [
        (HIGH_CONTRAST_LIGHT, false),
        (HIGH_CONTRAST_DARK, false),
        (DARK, true),
        (LIGHT, true),
    ] {
        for tone in TONES {
            let c = status_colors(&pal, tone, flag);
            assert_eq!(
                (c.fill, c.line, c.ink),
                (pal.page, pal.text, pal.text),
                "{tone:?}"
            );
        }
    }
}

#[test]
fn a_chip_is_drawn_in_its_fill_and_line_and_nothing_falls_outside_it() {
    for pal in PALETTES {
        for scale in [1.0, 1.5] {
            for tone in TONES {
                let badge = StatusBadge::new("Likely", tone).glyph(glyph::WARN);
                let r = Rect::new(20.0, 20.0, 70.0, STATUS_BADGE_H);
                let bmp = page(&pal, scale, |p| draw_status_badge(p, &pal, r, badge, false));
                let c = status_colors(&pal, tone, false);
                let at = |x: f32, y: f32| pixel(&bmp, (x * scale) as usize, (y * scale) as usize);
                // Inside the left padding, on the middle row, is the fill; the top edge is the line.
                assert_eq!(at(r.x + 4.0, r.cy()), c.fill, "{tone:?}");
                assert_eq!(at(r.cx(), r.y), c.line, "{tone:?}");
                // Round the box, with a margin for antialiasing, is the page.
                let (x0, x1) = ((r.x * scale) as usize, (r.right() * scale).ceil() as usize);
                let (y0, y1) = ((r.y * scale) as usize, (r.bottom() * scale).ceil() as usize);
                for y in 0..bmp.height as usize {
                    for x in 0..bmp.width as usize {
                        let inside = (x0..x1).contains(&x) && (y0..y1).contains(&y);
                        if !inside {
                            assert_eq!(pixel(&bmp, x, y), pal.page, "({x},{y}) {tone:?}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_label_too_long_for_its_box_is_elided_short_of_the_padding() {
    for pal in [LIGHT, DARK] {
        for scale in [1.0, 1.5] {
            let badge = StatusBadge::new("Signed by Mozilla Corporation", StatusTone::Success);
            let mut full = 0.0;
            page(&pal, scale, |p| full = status_badge_width(p, badge));
            let r = Rect::new(10.0, 20.0, (full / 2.0).floor(), STATUS_BADGE_H);
            let bmp = page(&pal, scale, |p| draw_status_badge(p, &pal, r, badge, false));
            let c = status_colors(&pal, StatusTone::Success, false);
            let y = (r.cy() * scale) as usize;
            for x in ((r.right() - 7.0) * scale) as usize..((r.right() - 2.0) * scale) as usize {
                assert_eq!(pixel(&bmp, x, y), c.fill, "x {x} at {scale}");
            }
            let drawn = (((r.x + 8.0) * scale) as usize..((r.cx()) * scale) as usize).any(|x| {
                (0..bmp.height as usize).any(|y| {
                    pixel(&bmp, x, y) != c.fill
                        && pixel(&bmp, x, y) != pal.page
                        && pixel(&bmp, x, y) != c.line
                })
            });
            assert!(drawn, "no text in the left half at {scale}");
        }
    }
}

#[test]
fn a_glyph_alone_is_the_frame_and_the_icon_drawn_by_hand() {
    for pal in [LIGHT, DARK] {
        for scale in [1.0, 1.5] {
            for tone in TONES {
                let badge = StatusBadge::new("", tone).glyph(glyph::CHECK);
                let r = Rect::new(20.0, 20.0, 28.0, STATUS_BADGE_H);
                let c = status_colors(&pal, tone, false);
                let now = page(&pal, scale, |p| draw_status_badge(p, &pal, r, badge, false));
                let by_hand = page(&pal, scale, |p| {
                    p.frame(r, 10.0, c.fill, c.line);
                    p.icon(glyph::CHECK, 12.0, r.x + 8.0 + 6.0, r.cy(), c.ink);
                });
                assert!(now.pixels == by_hand.pixels, "{tone:?} at {scale}");
            }
        }
    }
}

#[test]
fn the_glyph_is_kept_under_high_contrast() {
    for pal in [HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK] {
        let r = Rect::new(20.0, 20.0, 28.0, STATUS_BADGE_H);
        let bmp = page(&pal, 1.0, |p| {
            draw_status_badge(
                p,
                &pal,
                r,
                StatusBadge::new("", StatusTone::Error).glyph(glyph::WARN),
                false,
            );
        });
        let inked = (28..40).any(|x| (24..36).any(|y| pixel(&bmp, x, y) != pal.page));
        assert!(inked);
    }
}

#[test]
fn nonsense_draws_nothing_and_does_not_panic() {
    let pal = LIGHT;
    let nan = f32::NAN;
    let blank = page(&pal, 1.0, |_| {});
    let drawn = page(&pal, 1.0, |p| {
        for r in [
            Rect::new(nan, nan, nan, nan),
            Rect::new(10.0, 10.0, -5.0, 20.0),
            Rect::new(10.0, 10.0, 50.0, nan),
            Rect::new(10.0, 10.0, f32::INFINITY, 20.0),
            Rect::new(10.0, 10.0, 0.0, 0.0),
        ] {
            for label in ["", "Clean"] {
                draw_status_badge(
                    p,
                    &pal,
                    r,
                    StatusBadge::new(label, StatusTone::Info).glyph(glyph::INFO),
                    false,
                );
            }
        }
        let _ = status_badge_width(p, StatusBadge::new("", StatusTone::Neutral));
    });
    assert!(drawn.pixels == blank.pixels);
    // A box too narrow for its glyph clips it, and an empty label is fine.
    page(&pal, 1.5, |p| {
        let r = Rect::new(10.0, 10.0, 3.0, 2.0);
        draw_status_badge(
            p,
            &pal,
            r,
            StatusBadge::new("Clean", StatusTone::Info).glyph(glyph::CHECK),
            true,
        );
    });
}

#[test]
fn the_badge_beside_it_draws_as_it_did() {
    // The same badges as the pin in badge_tests, drawn after a status chip on one painter, are
    // what they are alone: the chip changes no shared state.
    for pal in PALETTES {
        let r = Rect::new(10.0, 30.0, 40.0, BADGE_H);
        let alone = page(&pal, 1.0, |p| {
            draw_badge(p, &pal, r, Badge::Label("New"), true)
        });
        let after = page(&pal, 1.0, |p| {
            draw_status_badge(
                p,
                &pal,
                Rect::new(10.0, 5.0, 60.0, STATUS_BADGE_H),
                StatusBadge::new("x", StatusTone::Info),
                false,
            );
            draw_badge(p, &pal, r, Badge::Label("New"), true);
        });
        let (y0, y1) = (30, 52);
        for y in y0..y1 {
            for x in 0..160 {
                assert_eq!(pixel(&alone, x, y), pixel(&after, x, y));
            }
        }
    }
}

#[test]
#[ignore = "writes pictures to look at"]
fn status_badge_sheet() {
    let out = std::env::var("TK9_OUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen")
        });
    let names = ["light", "dark", "hc-light", "hc-dark"];
    let words = ["Neutral", "Outline", "Info", "Success", "Warning", "Error"];
    let glyphs = [
        glyph::UNDO,
        glyph::INFO,
        glyph::INFO,
        glyph::CHECK,
        glyph::WARN,
        glyph::WARN,
    ];
    for (pal, theme) in PALETTES.into_iter().zip(names) {
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            let mut bmp = Bitmap::new((300.0 * scale) as u32, (200.0 * scale) as u32);
            bmp.clear(pal.page);
            {
                let mut gfx = Gfx::new();
                let p = &mut Painter::new(&mut bmp, &mut gfx, scale);
                for (i, tone) in TONES.into_iter().enumerate() {
                    let y = 12.0 + 26.0 * i as f32;
                    let plain = StatusBadge::new(words[i], tone);
                    let w = status_badge_width(p, plain);
                    draw_status_badge(p, &pal, Rect::new(12.0, y, w, STATUS_BADGE_H), plain, false);
                    let with = plain.glyph(glyphs[i]);
                    let w = status_badge_width(p, with);
                    draw_status_badge(p, &pal, Rect::new(110.0, y, w, STATUS_BADGE_H), with, false);
                }
                let long = StatusBadge::new("Signed by Mozilla Corporation", StatusTone::Success)
                    .glyph(glyph::CHECK);
                draw_status_badge(
                    p,
                    &pal,
                    Rect::new(200.0, 12.0, 90.0, STATUS_BADGE_H),
                    long,
                    false,
                );
                let w = status_badge_width(p, long);
                draw_status_badge(
                    p,
                    &pal,
                    Rect::new(12.0, 12.0 + 26.0 * 6.0, w, STATUS_BADGE_H),
                    long,
                    false,
                );
            }
            bmp.write_png(&out.join(format!("status-badge-{theme}{suffix}.png")))
                .unwrap();
        }
    }
}

#[test]
fn fixed_info_fill_is_drawn_for_every_tone() {
    for pal in [LIGHT, DARK] {
        for tone in TONES {
            let r = Rect::new(20.0, 20.0, 70.0, STATUS_BADGE_H);
            let badge =
                StatusBadge::new("Available", tone).info_fill(crate::infobar::InfoFill::Fixed);
            let bmp = page(&pal, 1.0, |p| draw_status_badge(p, &pal, r, badge, false));
            let expected = if pal.dark {
                [0x1b, 0x2a, 0x33]
            } else {
                [0xee, 0xf5, 0xfc]
            };
            assert_eq!(pixel(&bmp, 24, 30), expected, "{tone:?}");
        }
    }
}

fn original_ink(pal: &Palette, tone: StatusTone) -> Rgb {
    match tone {
        StatusTone::Info => severity_colors_in(Severity::Info, pal, false).ink,
        StatusTone::Success => severity_colors_in(Severity::Success, pal, false).ink,
        StatusTone::Warning => severity_colors_in(Severity::Warning, pal, false).ink,
        StatusTone::Error => severity_colors_in(Severity::Error, pal, false).ink,
        _ => pal.muted,
    }
}

#[test]
fn fixed_fill_uses_the_original_ink_adjusted_once_for_that_fill() {
    let mut palettes = vec![LIGHT, DARK];
    for dark in [false, true] {
        for accent in accents() {
            palettes.push(Tokens::new(dark).with_accent(accent).palette);
        }
    }
    for pal in palettes {
        let fill = severity_colors_with(Severity::Info, &pal, false, InfoFill::Fixed).fill;
        for tone in TONES {
            let ink = legible(original_ink(&pal, tone), fill, ACCENT_CONTRAST);
            assert!(contrast(ink, fill) >= ACCENT_CONTRAST, "{tone:?}");
            let r = Rect::new(20.0, 20.0, 28.0, STATUS_BADGE_H);
            let badge = StatusBadge::new("", tone)
                .glyph(glyph::CHECK)
                .info_fill(InfoFill::Fixed);
            let actual = page(&pal, 1.0, |p| draw_status_badge(p, &pal, r, badge, false));
            let expected = page(&pal, 1.0, |p| {
                p.fill(r, fill);
                p.icon(glyph::CHECK, 12.0, r.x + 14.0, r.cy(), ink);
            });
            for y in 24..36 {
                for x in 28..40 {
                    assert_eq!(
                        pixel(&actual, x, y),
                        pixel(&expected, x, y),
                        "{tone:?} accent={:?} dark={}",
                        pal.accent,
                        pal.dark
                    );
                }
            }
        }
    }
}

#[test]
fn fixed_fill_line_mixes_the_drawn_fill_with_the_original_tone_ink() {
    for dark in [false, true] {
        for accent in [
            [0x91, 0x42, 0xd5],
            if dark { DARK.accent } else { LIGHT.accent },
        ] {
            let pal = Tokens::new(dark).with_accent(accent).palette;
            let info = severity_colors_with(Severity::Info, &pal, false, InfoFill::Fixed);
            for tone in TONES {
                let line = mix(info.fill, original_ink(&pal, tone), 0.45);
                if tone == StatusTone::Info {
                    assert_eq!(line, info.line);
                }
                let r = Rect::new(20.0, 20.0, 70.0, STATUS_BADGE_H);
                let badge = StatusBadge::new("Available", tone).info_fill(InfoFill::Fixed);
                let bmp = page(&pal, 1.0, |p| draw_status_badge(p, &pal, r, badge, false));
                assert_eq!(
                    pixel(&bmp, 55, 20),
                    line,
                    "{tone:?} accent={accent:?} dark={dark}"
                );
            }
        }
    }
}

// The status colour calculation before #282, kept independent of the extracted helper.
fn original_status_colors(pal: &Palette, tone: StatusTone, high_contrast: bool) -> SeverityColors {
    if button::high_contrast(pal, high_contrast) {
        return SeverityColors {
            ink: pal.text,
            fill: pal.page,
            line: pal.text,
        };
    }
    let severity = |s| severity_colors_in(s, pal, false);
    let SeverityColors { ink, fill, line } = match tone {
        StatusTone::Info => severity(Severity::Info),
        StatusTone::Success => severity(Severity::Success),
        StatusTone::Warning => severity(Severity::Warning),
        StatusTone::Error => severity(Severity::Error),
        StatusTone::Outline => SeverityColors {
            ink: pal.muted,
            fill: pal.page,
            line: pal.popup_line,
        },
        _ => SeverityColors {
            ink: pal.muted,
            fill: pal.hover,
            line: pal.line,
        },
    };
    SeverityColors {
        ink: legible(ink, fill, ACCENT_CONTRAST),
        fill,
        line,
    }
}

#[test]
fn default_badges_draw_as_before_for_every_tone() {
    for pal in PALETTES {
        for scale in [1.0, 1.5] {
            for tone in TONES {
                for hc in [false, true] {
                    let badge = StatusBadge::new("Available", tone).glyph(glyph::CHECK);
                    let r = Rect::new(20.0, 20.0, 100.0, STATUS_BADGE_H);
                    let now = page(&pal, scale, |p| draw_status_badge(p, &pal, r, badge, hc));
                    // The drawing before the fill option, kept here for comparison.
                    let before = page(&pal, scale, |p| {
                        let SeverityColors { ink, fill, line } =
                            original_status_colors(&pal, tone, hc);
                        p.frame(r, r.h / 2.0, fill, line);
                        let (lead, text) = status_group(p, badge);
                        let inner = Rect::new(
                            r.x + STATUS_PAD,
                            r.y,
                            (r.w - 2.0 * STATUS_PAD).max(0.0),
                            r.h,
                        );
                        let left = inner.x + ((inner.w - lead - text) / 2.0).max(0.0);
                        let clip = p.clip(r);
                        draw_status_parts(p, r, inner, left, lead, badge, ink);
                        p.restore(clip);
                    });
                    assert_eq!(
                        now.pixels, before.pixels,
                        "{tone:?}, scale={scale}, hc={hc}"
                    );
                    let accent = page(&pal, scale, |p| {
                        draw_status_badge(
                            p,
                            &pal,
                            r,
                            badge.info_fill(crate::infobar::InfoFill::Accent),
                            hc,
                        )
                    });
                    assert_eq!(accent.pixels, before.pixels);
                    if hc {
                        let fixed = page(&pal, scale, |p| {
                            draw_status_badge(
                                p,
                                &pal,
                                r,
                                badge.info_fill(crate::infobar::InfoFill::Fixed),
                                hc,
                            )
                        });
                        assert_eq!(fixed.pixels, before.pixels);
                    }
                }
            }
        }
    }
}

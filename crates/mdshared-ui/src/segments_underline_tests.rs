//! Headless drawing tests. Run `cargo test -p mdshared-ui underline_sheet -- --ignored` and
//! open `target/specimen/segments-underline-{light,dark}{,-150}.png` to see Sprawl's tabs.

use super::*;
use crate::anim::{Clock, ManualClock, Policy};
use crate::gfx::{Gfx, Rgb, mix, rgb};
use crate::glyph;
use crate::segments::{draw_selector_animated_with, draw_selector_with, selector_at};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const ROW: Rect = Rect::new(0.0, 8.0, 570.0, UNDERLINE_H);

fn tabs() -> [Segment<'static>; 5] {
    [
        Segment::new("Tree View"),
        Segment::new("File View"),
        Segment::new("Advisor").with_count(14),
        Segment::new("Cleaners").with_count(11),
        Segment::new("Search").with_icon(glyph::SEARCH),
    ]
}

fn mock_palette(dark: bool) -> Palette {
    if dark {
        Palette {
            pane: rgb(0x11131a),
            text: rgb(0xeef1f8),
            accent: rgb(0x93c5c9),
            on_accent: rgb(0x0b1a1c),
            popup_line: mix(rgb(0x11131a), [160, 180, 255], 0.22),
            hover: mix(rgb(0x11131a), [255, 255, 255], 0.08),
            ..DARK
        }
    } else {
        Palette {
            pane: rgb(0xe9ecf4),
            text: rgb(0x141824),
            accent: rgb(0x2c7c84),
            on_accent: rgb(0xffffff),
            popup_line: mix(rgb(0xe9ecf4), [27, 42, 96], 0.26),
            hover: mix(rgb(0xe9ecf4), [27, 42, 96], 0.07),
            ..LIGHT
        }
    }
}

fn shot<T>(
    gfx: &mut Gfx,
    pal: &Palette,
    scale: f32,
    f: impl FnOnce(&mut Painter) -> T,
) -> (Bitmap, T) {
    let mut bmp = Bitmap::new((ROW.w * scale) as u32, (58.0 * scale) as u32);
    let mut p = Painter::new(&mut bmp, gfx, scale);
    p.fill(Rect::new(0.0, 0.0, ROW.w, 58.0), pal.pane);
    let out = f(&mut p);
    (bmp, out)
}

fn pixel(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let o = 4 * (y * bmp.width as usize + x);
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

fn at(bmp: &Bitmap, scale: f32, x: f32, y: f32) -> Rgb {
    pixel(
        bmp,
        (x * scale).floor() as usize,
        (y * scale).floor() as usize,
    )
}

fn run(bmp: &Bitmap, scale: f32, y: f32, ink: Rgb) -> Option<(usize, usize)> {
    let y = (y * scale).floor() as usize;
    let mut columns = (0..bmp.width as usize).filter(|&x| pixel(bmp, x, y) == ink);
    let left = columns.next()?;
    Some((left, columns.next_back().unwrap_or(left) + 1))
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.001, "{a} versus {b}");
}

#[test]
fn a_pill_and_icon_take_their_own_room_and_the_pill_is_inside_the_hit() {
    let mut gfx = Gfx::new();
    for scale in [1.0, 1.5] {
        shot(&mut gfx, &LIGHT, scale, |p| {
            let tabs = tabs();
            let w = underline_width(p, &tabs);
            let r = Rect { w, ..ROW };
            let rects = underline_rects(p, r, &tabs);
            let plain = p.measure(Face::Ui, 14.0, "Advisor") + 28.0;
            let pill = p.measure(Face::Semibold, 11.0, "14") + 12.0;
            close(rects[2].w, plain + 7.0 + pill);
            close(
                rects[4].w,
                28.0 + 16.0 + 7.0 + p.measure(Face::Ui, 14.0, "Search"),
            );
            for pair in rects.windows(2) {
                close(pair[1].x - pair[0].right(), 4.0);
                assert_eq!(selector_at(&rects, pair[0].right() + 2.0, r.cy()), None);
            }
            close(rects[0].x, 20.0);
            close(r.right() - rects[4].right(), 20.0);
            close(rects[0].h, 34.2);
            close(rects[0].cy(), r.cy());
            assert_eq!(
                selector_at(&rects, rects[2].right() - 14.0 - pill / 2.0, r.cy()),
                Some(2)
            );
            assert_eq!(selector_at(&rects, rects[0].x - 1.0, r.cy()), None);
            let clipped = underline_rects(
                p,
                Rect {
                    w: 40.0 + rects[0].w + 9.0,
                    ..r
                },
                &tabs,
            );
            close(clipped[1].w, 5.0);
            assert!(clipped[2..].iter().all(|r| r.w == 0.0));
        });
    }
}

#[test]
fn the_line_and_pills_use_the_mockup_palette_and_stay_centred() {
    let mut gfx = Gfx::new();
    for pal in [mock_palette(false), mock_palette(true)] {
        for scale in [1.0, 1.5] {
            let (bmp, (rects, pill_widths)) = shot(&mut gfx, &pal, scale, |p| {
                let widths = ["14", "11"].map(|s| p.measure(Face::Semibold, 11.0, s) + 12.0);
                let rects = draw_segments_underline(
                    p,
                    &pal,
                    ROW,
                    &tabs(),
                    UnderlineState {
                        selected: Some(2),
                        ..UnderlineState::default()
                    },
                );
                assert_eq!(rects, underline_rects(p, ROW, &tabs()));
                (rects, widths)
            });
            let tab = rects[2];
            let line_y = tab.bottom() - 2.5;
            let (left, right) = run(&bmp, scale, line_y, pal.accent).unwrap();
            assert!((left as f32 - (tab.x + 14.0) * scale).abs() <= 2.0);
            assert!((right as f32 - (tab.right() - 14.0) * scale).abs() <= 2.0);
            assert!(((left + right) as f32 / 2.0 - tab.cx() * scale).abs() <= 1.0);
            let top = ((tab.bottom() - 4.0) * scale).round() as usize;
            let bottom = ((tab.bottom() - 1.0) * scale).round() as usize;
            let cx = (tab.cx() * scale).floor() as usize;
            for y in top..bottom {
                assert_eq!(pixel(&bmp, cx, y), pal.accent);
            }
            assert_eq!(pixel(&bmp, cx, top - 1), pal.pane);
            assert_eq!(pixel(&bmp, cx, bottom), pal.pane);
            for ((i, fill), pill_w) in [(2, pal.accent), (3, pal.popup_line)]
                .into_iter()
                .zip(pill_widths)
            {
                let tab = rects[i];
                let x = tab.right() - 14.0 - 3.0;
                assert_eq!(at(&bmp, scale, x, tab.cy()), fill);
                let left = tab.right() - 14.0 - pill_w;
                assert_eq!(at(&bmp, scale, left + 1.0, tab.cy() - 7.0), pal.pane);
            }
            assert_eq!(
                at(&bmp, scale, rects[0].right() - 8.0, rects[0].cy()),
                pal.pane
            );
        }
    }
}

#[test]
fn count_pill_ink_is_vertically_centred_within_one_device_pixel() {
    let mut gfx = Gfx::new();
    let tabs = tabs();
    for pal in [mock_palette(false), mock_palette(true)] {
        for scale in [1.0, 1.5] {
            let (bmp, pills) = shot(&mut gfx, &pal, scale, |p| {
                let rects = draw_segments_underline(
                    p,
                    &pal,
                    ROW,
                    &tabs,
                    UnderlineState {
                        selected: Some(2),
                        ..UnderlineState::default()
                    },
                );
                [(2, "14", pal.accent), (3, "11", pal.popup_line)].map(|(i, count, fill)| {
                    let tab = rects[i];
                    let w = p.measure(Face::Semibold, 11.0, count) + 12.0;
                    let rect = Rect::new(tab.right() - 14.0 - w, tab.cy() - 8.5, w, 17.0);
                    (rect, p.dev_rect(rect), fill)
                })
            });
            let (bodies, ()) = shot(&mut gfx, &pal, scale, |p| {
                for (rect, _, fill) in pills {
                    p.rbox(rect, 9.0, fill);
                }
            });
            for (_, (left, top, right, bottom), _) in pills {
                // Subtract a bare pill so the antialiased corners do not count as text.
                let mut rows = (top..bottom).filter(|&y| {
                    (left..right).any(|x| {
                        let body = pixel(&bodies, x as usize, y as usize);
                        let drawn = pixel(&bmp, x as usize, y as usize);
                        body.into_iter()
                            .zip(drawn)
                            .map(|(a, b)| u32::from(a.abs_diff(b)))
                            .sum::<u32>()
                            > 24
                    })
                });
                let first = rows.next().expect("pill text has visible ink");
                let last = rows.next_back().unwrap_or(first);
                let centre_error = (first + last + 1 - top - bottom).abs() as f32 / 2.0;
                assert!(
                    centre_error <= 1.0,
                    "ink is {centre_error} px off at {scale}"
                );
            }
        }
    }
}

#[test]
fn custom_pill_and_leading_icon_draw_at_their_measured_positions_alone_and_together() {
    let mut gfx = Gfx::new();
    let label = Segment::new("Files");
    let icon = label.with_icon(glyph::SEARCH);
    let pill = label.with_pill("New");
    for pal in [LIGHT, DARK] {
        for scale in [1.0, 1.5] {
            for (tab, has_icon, has_pill) in [
                (icon, true, false),
                (pill, false, true),
                (pill.with_icon(glyph::SEARCH), true, true),
            ] {
                let (actual, (label_w, pill_w)) = shot(&mut gfx, &pal, scale, |p| {
                    let label_w = p.measure(Face::Ui, 14.0, label.label());
                    let pill_w = p.measure(Face::Semibold, 11.0, "New") + 12.0;
                    let extra_icon = if has_icon { 23.0 } else { 0.0 };
                    let extra_pill = if has_pill { 7.0 + pill_w } else { 0.0 };
                    let width = 28.0 + label_w + extra_icon + extra_pill;
                    close(underline_width(p, &[tab]), 40.0 + width);
                    let hits =
                        draw_segments_underline(p, &pal, ROW, &[tab], UnderlineState::default());
                    assert_eq!(hits, underline_rects(p, ROW, &[tab]));
                    close(hits[0].w, width);
                    (label_w, pill_w)
                });
                let (expected, ()) = shot(&mut gfx, &pal, scale, |p| {
                    let mut x = ROW.x + 20.0 + 14.0;
                    if has_icon {
                        p.icon(glyph::SEARCH, 16.0, x + 8.0, ROW.cy(), pal.text);
                        x += 23.0;
                    }
                    p.text(
                        Face::Ui,
                        14.0,
                        x,
                        ROW.cy(),
                        label.label(),
                        pal.text,
                        label_w,
                    );
                    if has_pill {
                        let rect = Rect::new(x + label_w + 7.0, ROW.cy() - 8.5, pill_w, 17.0);
                        p.rbox(rect, 9.0, pal.popup_line);
                        p.text_ink_center(Face::Semibold, 11.0, rect, "New", pal.text);
                    }
                });
                assert!(
                    actual.pixels == expected.pixels,
                    "icon {has_icon}, pill {has_pill}, scale {scale}"
                );
            }
        }
    }
}

#[test]
fn hover_press_and_focus_use_the_palette_and_a_disabled_tab_ignores_them() {
    let mut gfx = Gfx::new();
    for pal in [LIGHT, DARK] {
        let mut tabs = tabs();
        tabs[4] = tabs[4].disabled(true);
        let (bmp, rects) = shot(&mut gfx, &pal, 1.5, |p| {
            draw_segments_underline(
                p,
                &pal,
                ROW,
                &tabs,
                UnderlineState {
                    hovered: Some(0),
                    pressed: Some(1),
                    focused: Some(2),
                    selected: Some(4),
                },
            )
        });
        for (i, ink) in [(0, pal.hover), (1, pal.press)] {
            assert_eq!(at(&bmp, 1.5, rects[i].x + 5.0, rects[i].cy()), ink);
        }
        assert_eq!(at(&bmp, 1.5, rects[2].cx(), rects[2].y + 1.0), pal.accent);
        let (disabled, _) = shot(&mut gfx, &pal, 1.5, |p| {
            draw_segments_underline(
                p,
                &pal,
                ROW,
                &tabs,
                UnderlineState {
                    hovered: Some(4),
                    pressed: Some(4),
                    focused: Some(4),
                    selected: Some(4),
                },
            )
        });
        let (plain, _) = shot(&mut gfx, &pal, 1.5, |p| {
            draw_segments_underline(p, &pal, ROW, &tabs, UnderlineState::default())
        });
        assert_eq!(disabled.pixels, plain.pixels);
        assert!(bmp.pixels != plain.pixels);
        assert!(tabs[4].is_disabled());
        assert!(!tabs[4].disabled(false).is_disabled());
    }
}

#[test]
fn a_slide_moves_both_edges_and_retargets_from_its_current_pixels() {
    let mut gfx = Gfx::new();
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    let tabs = tabs();
    let mut frame = |advance, selected, row| {
        clock.advance_ms(advance);
        anim.begin_frame(clock.now());
        let (bmp, hits) = shot(&mut gfx, &LIGHT, 1.5, |p| {
            draw_segments_underline_animated(
                p,
                &LIGHT,
                &mut anim,
                "tabs",
                row,
                &tabs,
                UnderlineState {
                    selected: Some(selected),
                    ..UnderlineState::default()
                },
            )
        });
        (bmp, hits, anim.end_frame().is_some())
    };
    let (fresh, rects, more) = frame(0, 0, ROW);
    assert!(!more);
    let line = |bmp: &Bitmap| run(bmp, 1.5, rects[0].bottom() - 2.5, LIGHT.accent).unwrap();
    let start = line(&fresh);
    let (bmp, hits, more) = frame(0, 2, ROW);
    assert!(more);
    assert_eq!(line(&bmp), start);
    assert_eq!(hits, rects);
    let middle = line(&frame(45, 2, ROW).0);
    assert!(middle.0 > start.0 && middle.1 - middle.0 > start.1 - start.0);
    let (bmp, _, more) = frame(0, 1, ROW);
    assert!(more);
    assert_eq!(line(&bmp), middle);
    let (end, _, more) = (0..5).map(|_| frame(40, 1, ROW)).last().unwrap();
    assert!(!more);
    let moved = Rect {
        x: 11.5,
        y: 5.25,
        ..ROW
    };
    let (_, hits, more) = frame(0, 1, moved);
    assert!(!more);
    close(hits[1].x - rects[1].x, 11.5);
    close(hits[1].y - rects[1].y, -2.75);
    let (none, _, more) = frame(0, usize::MAX, ROW);
    assert!(!more);
    assert!(run(&none, 1.5, rects[0].bottom() - 2.5, LIGHT.accent).is_none());
    let (back, _, more) = frame(0, 0, ROW);
    assert!(!more);
    assert!(back.pixels == fresh.pixels);
    let (still, _) = shot(&mut gfx, &LIGHT, 1.5, |p| {
        draw_segments_underline(
            p,
            &LIGHT,
            ROW,
            &tabs,
            UnderlineState {
                selected: Some(1),
                ..UnderlineState::default()
            },
        )
    });
    assert!(end.pixels == still.pixels);
}

#[test]
fn a_static_and_a_reduced_motion_row_match_pixel_for_pixel_at_both_scales() {
    let mut gfx = Gfx::new();
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_policy(Policy::Never);
    for pal in [LIGHT, DARK] {
        for scale in [1.0, 1.5] {
            for selected in [Some(0), Some(2), Some(usize::MAX), None, Some(3)] {
                let state = UnderlineState {
                    selected,
                    hovered: Some(0),
                    pressed: Some(1),
                    focused: Some(2),
                };
                let (plain, rects) = shot(&mut gfx, &pal, scale, |p| {
                    draw_segments_underline(p, &pal, ROW, &tabs(), state)
                });
                anim.begin_frame(clock.now());
                let (still, hits) = shot(&mut gfx, &pal, scale, |p| {
                    draw_segments_underline_animated(
                        p,
                        &pal,
                        &mut anim,
                        "tabs",
                        ROW,
                        &tabs(),
                        state,
                    )
                });
                assert_eq!(rects, hits);
                assert!(plain.pixels == still.pixels);
                assert!(anim.end_frame().is_none());
            }
        }
    }
}

#[test]
fn settled_slides_match_static_pixels_for_every_choice_in_both_palettes_and_scales() {
    let mut gfx = Gfx::new();
    let tabs = tabs();
    for pal in [LIGHT, DARK] {
        for scale in [1.0, 1.5] {
            let clock = ManualClock::new();
            let mut anim = Animator::new();
            let mut frame = |advance, state| {
                clock.advance_ms(advance);
                anim.begin_frame(clock.now());
                let (bmp, hits) = shot(&mut gfx, &pal, scale, |p| {
                    draw_segments_underline_animated(p, &pal, &mut anim, "tabs", ROW, &tabs, state)
                });
                (bmp, hits, anim.end_frame())
            };
            let state = UnderlineState {
                selected: Some(tabs.len() - 1),
                hovered: Some(0),
                pressed: Some(1),
                focused: Some(2),
            };
            assert!(frame(0, state).2.is_none());
            let mut static_gfx = Gfx::new();
            for i in 0..tabs.len() {
                let state = UnderlineState {
                    selected: Some(i),
                    ..state
                };
                let (expected, rects) = shot(&mut static_gfx, &pal, scale, |p| {
                    draw_segments_underline(p, &pal, ROW, &tabs, state)
                });
                assert!(frame(0, state).2.is_some());
                let (settled, hits, next) = (0..5).map(|_| frame(40, state)).last().unwrap();
                assert!(next.is_none());
                assert_eq!(hits, rects);
                assert!(
                    settled.pixels == expected.pixels,
                    "choice {i} at scale {scale}"
                );
            }
        }
    }
}

#[test]
fn growing_and_shrinking_the_list_retargets_an_in_flight_line_and_updates_hits() {
    let mut gfx = Gfx::new();
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    let tabs = tabs();
    let small = &tabs[..2];
    let grown = [tabs[2], tabs[0], tabs[1], tabs[3]];
    let scale = 1.5;
    let line = |bmp: &Bitmap| run(bmp, scale, ROW.cy() + 14.6, LIGHT.accent).unwrap();
    let mut frame = |advance, list: &[Segment], i| {
        clock.advance_ms(advance);
        anim.begin_frame(clock.now());
        let (bmp, hits) = shot(&mut gfx, &LIGHT, scale, |p| {
            let state = UnderlineState {
                selected: Some(i),
                ..UnderlineState::default()
            };
            let hits =
                draw_segments_underline_animated(p, &LIGHT, &mut anim, "tabs", ROW, list, state);
            assert_eq!(hits, underline_rects(p, ROW, list));
            hits
        });
        (bmp, hits, anim.end_frame().is_some())
    };
    let start = line(&frame(0, small, 0).0);
    assert!(frame(0, small, 1).2);
    let (bmp, small_hits, more) = frame(45, small, 1);
    let middle = line(&bmp);
    assert!(more && middle.0 > start.0);

    let (bmp, grown_hits, more) = frame(0, &grown, 2);
    assert_eq!(line(&bmp), middle);
    assert!(more && grown_hits.len() == 4 && grown_hits[2].x > small_hits[1].x);
    let (bmp, _, more) = frame(45, &grown, 2);
    let further = line(&bmp);
    assert!(more && further.0 > middle.0);

    let (bmp, hits, more) = frame(0, small, 1);
    assert_eq!(line(&bmp), further);
    assert_eq!(hits, small_hits);
    assert!(more);
    let (bmp, _, more) = (0..5).map(|_| frame(40, small, 1)).last().unwrap();
    assert!(!more);
    let (expected, _) = shot(&mut gfx, &LIGHT, scale, |p| {
        draw_segments_underline(
            p,
            &LIGHT,
            ROW,
            small,
            UnderlineState {
                selected: Some(1),
                ..UnderlineState::default()
            },
        )
    });
    assert!(bmp.pixels == expected.pixels);
}

#[test]
fn a_disabled_or_hidden_target_or_a_missing_row_clears_a_slide_and_stops_redraws() {
    let tabs = tabs();
    let normal = &tabs[..2];
    let disabled = [tabs[0], tabs[1].disabled(true)];
    let mut gfx = Gfx::new();
    let scale = 1.5;
    let (_, rects) = shot(&mut gfx, &LIGHT, scale, |p| underline_rects(p, ROW, normal));
    let line_y = rects[0].bottom() - 2.5;
    let cramped = Rect {
        w: rects[1].x + 20.0 + 20.0,
        ..ROW
    };
    for (reason, row, list) in [
        ("disabled", ROW, &disabled[..]),
        ("no room", cramped, normal),
        ("empty", ROW, &[]),
        ("invalid", Rect { w: f32::NAN, ..ROW }, normal),
    ] {
        let clock = ManualClock::new();
        let mut anim = Animator::new();
        let mut frame = |advance, row, list: &[Segment], selected| {
            clock.advance_ms(advance);
            anim.begin_frame(clock.now());
            let (bmp, hits) = shot(&mut gfx, &LIGHT, scale, |p| {
                let state = UnderlineState {
                    selected: Some(selected),
                    ..UnderlineState::default()
                };
                let hits = draw_segments_underline_animated(
                    p, &LIGHT, &mut anim, "tabs", row, list, state,
                );
                assert_eq!(hits, underline_rects(p, row, list));
                hits
            });
            (bmp, hits, anim.end_frame().is_some())
        };
        let start = frame(0, ROW, normal, 0).0;
        assert!(frame(0, ROW, normal, 1).2);
        let (middle, _, more) = frame(45, ROW, normal, 1);
        assert!(
            more && run(&middle, scale, line_y, LIGHT.accent).unwrap().0
                > run(&start, scale, line_y, LIGHT.accent).unwrap().0
        );
        let (cleared, _, more) = frame(0, row, list, 1);
        assert!(!more, "{reason} target still requests redraws");
        assert!(
            run(&cleared, scale, line_y, LIGHT.accent).is_none(),
            "{reason} target still draws a line"
        );
        let (restored, _, more) = frame(0, ROW, normal, 1);
        assert!(!more, "restoring after {reason} should start in place");
        assert!(
            run(&restored, scale, line_y, LIGHT.accent).unwrap().0
                > run(&middle, scale, line_y, LIGHT.accent).unwrap().0
        );
    }
}

#[test]
fn bad_rectangles_and_empty_lists_draw_nothing_and_large_counts_fit_or_drop() {
    let mut gfx = Gfx::new();
    let large = Segment::new("Files").with_count(u64::MAX);
    assert_eq!(
        large.pill_text().as_deref(),
        Some("18,446,744,073,709,551,615")
    );
    assert_eq!(large.with_pill("New").pill_text().as_deref(), Some("New"));
    assert_eq!(
        large.with_pill("New").with_pill("").pill_text(),
        large.pill_text()
    );
    let (blank, _) = shot(&mut gfx, &LIGHT, 1.0, |_| {});
    let state = UnderlineState {
        selected: Some(0),
        ..UnderlineState::default()
    };
    for r in [
        Rect::default(),
        Rect { w: f32::NAN, ..ROW },
        Rect {
            y: f32::INFINITY,
            ..ROW
        },
        Rect { h: -1.0, ..ROW },
    ] {
        let (bmp, hits) = shot(&mut gfx, &LIGHT, 1.0, |p| {
            assert!(underline_rects(p, r, &[large]).is_empty());
            draw_segments_underline(p, &LIGHT, r, &[large], state)
        });
        assert!(hits.is_empty() && bmp.pixels == blank.pixels);
    }
    let (bmp, hits) = shot(&mut gfx, &LIGHT, 1.0, |p| {
        assert_eq!(underline_width(p, &[]), 0.0);
        draw_segments_underline(p, &LIGHT, ROW, &[], state)
    });
    assert!(hits.is_empty() && bmp.pixels == blank.pixels);
    let narrow = Rect { w: 102.0, ..ROW };
    let (with_large, _) = shot(&mut gfx, &LIGHT, 1.0, |p| {
        draw_segments_underline(p, &LIGHT, narrow, &[large], state)
    });
    let (without, _) = shot(&mut gfx, &LIGHT, 1.0, |p| {
        draw_segments_underline(p, &LIGHT, narrow, &[Segment::new("Files")], state)
    });
    // The narrow tab still shows its label. The wide tab has room for the full pill.
    assert!(with_large.pixels != blank.pixels);
    let (wide, rects) = shot(&mut gfx, &LIGHT, 1.0, |p| {
        draw_segments_underline(p, &LIGHT, ROW, &[large], state)
    });
    assert_eq!(
        at(&wide, 1.0, rects[0].right() - 17.0, ROW.cy()),
        LIGHT.accent
    );
    assert_eq!(
        at(&with_large, 1.0, narrow.right() - 20.0 - 17.0, ROW.cy()),
        LIGHT.pane
    );
    // Compare the label band only, since the two tab widths leave different underline widths.
    let stride = with_large.width as usize * 4;
    for y in 18..40 {
        assert_eq!(
            &with_large.pixels[y * stride..(y + 1) * stride],
            &without.pixels[y * stride..(y + 1) * stride]
        );
    }
}

#[test]
fn a_very_long_pill_drops_when_it_cannot_fit_and_an_empty_label_can_show_a_pill() {
    let mut gfx = Gfx::new();
    let long = "W".repeat(4096);
    let state = UnderlineState::default();
    for scale in [1.0, 1.5] {
        for label in ["Files", ""] {
            let plain = Segment::new(label);
            let with_pill = plain.with_pill(&long);
            let (expected, (row, rects)) = shot(&mut gfx, &LIGHT, scale, |p| {
                let row = Rect {
                    w: underline_width(p, &[plain]),
                    ..ROW
                };
                assert!(underline_width(p, &[with_pill]) > ROW.w);
                let rects = draw_segments_underline(p, &LIGHT, row, &[plain], state);
                (row, rects)
            });
            let (clipped, hits) = shot(&mut gfx, &LIGHT, scale, |p| {
                draw_segments_underline(p, &LIGHT, row, &[with_pill], state)
            });
            assert_eq!(hits, rects);
            assert!(clipped.pixels == expected.pixels);
        }
        let (bmp, rects) = shot(&mut gfx, &LIGHT, scale, |p| {
            draw_segments_underline(p, &LIGHT, ROW, &[Segment::new("").with_pill("New")], state)
        });
        let tab = rects[0];
        assert_eq!(at(&bmp, scale, tab.x + 14.0, tab.cy()), LIGHT.pane);
        assert_eq!(
            at(&bmp, scale, tab.right() - 17.0, tab.cy()),
            LIGHT.popup_line
        );
    }
}

#[test]
fn underline_options_do_not_change_the_pixels_or_hits_of_the_filled_selectors() {
    let mut gfx = Gfx::new();
    let plain = [
        Segment::new("Tree View"),
        Segment::new("Advisor").with_count(14),
    ];
    let opt_in = [
        plain[0].with_icon(glyph::SEARCH).disabled(true),
        plain[1].with_pill("New"),
    ];
    let clock = ManualClock::new();
    for pal in [LIGHT, DARK] {
        for scale in [1.0, 1.5] {
            let (expected, rects) = shot(&mut gfx, &pal, scale, |p| {
                draw_selector_with(p, &pal, ROW, &plain, Some(0), Some(1))
            });
            let (bmp, hits) = shot(&mut gfx, &pal, scale, |p| {
                draw_selector_with(p, &pal, ROW, &opt_in, Some(0), Some(1))
            });
            assert_eq!(hits, rects);
            assert!(bmp.pixels == expected.pixels);
            // Compare both options from the same animation state. The system font can
            // give the selector different widths at each scale.
            let mut animated = |options: &[Segment<'_>]| {
                let mut anim = Animator::new();
                anim.begin_frame(clock.now());
                let frame = shot(&mut gfx, &pal, scale, |p| {
                    draw_selector_animated_with(
                        p,
                        &pal,
                        &mut anim,
                        "filled",
                        ROW,
                        options,
                        Some(0),
                        Some(1),
                    )
                });
                assert!(anim.end_frame().is_none());
                frame
            };
            let (expected, plain_hits) = animated(&plain);
            let (bmp, hits) = animated(&opt_in);
            assert_eq!(plain_hits, rects);
            assert_eq!(hits, rects);
            assert!(bmp.pixels == expected.pixels);
        }
    }
}

#[test]
#[ignore = "writes the light and dark Sprawl tab sheets at 100% and 150%"]
fn underline_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    let mut gfx = Gfx::new();
    for (theme, pal) in [("light", mock_palette(false)), ("dark", mock_palette(true))] {
        for (suffix, scale) in [("", 1.0), ("-150", 1.5)] {
            let mut bmp = Bitmap::new((ROW.w * scale) as u32, (158.0 * scale) as u32);
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            p.fill(Rect::new(0.0, 0.0, ROW.w, 158.0), pal.pane);
            draw_segments_underline(
                &mut p,
                &pal,
                ROW,
                &tabs(),
                UnderlineState {
                    selected: Some(0),
                    ..UnderlineState::default()
                },
            );
            draw_segments_underline(
                &mut p,
                &pal,
                Rect { y: 58.0, ..ROW },
                &tabs(),
                UnderlineState {
                    selected: Some(2),
                    ..UnderlineState::default()
                },
            );
            let mut disabled = tabs();
            disabled[3] = disabled[3].disabled(true);
            draw_segments_underline(
                &mut p,
                &pal,
                Rect { y: 108.0, ..ROW },
                &disabled,
                UnderlineState {
                    selected: Some(0),
                    hovered: Some(1),
                    pressed: Some(2),
                    focused: Some(4),
                },
            );
            bmp.write_png(&out.join(format!("segments-underline-{theme}{suffix}.png")))
                .unwrap();
        }
    }
}

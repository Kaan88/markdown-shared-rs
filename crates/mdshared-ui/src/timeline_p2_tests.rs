//! Checks the extended renderer using the original renderer, the painter and pixel comparisons.

use super::*;
use crate::controls::button;
use crate::focus::{draw_ring, rounded_rect};

// The Timeline renderer from before the P2 additions.
fn original_draw_timeline<K>(
    p: &mut Painter,
    pal: &Palette,
    tl: &Timeline<K>,
    layout: &Layout,
    card: Rgb,
    look: Look,
    mut draw_point: impl FnMut(&mut Painter, usize, &Parts),
) {
    let contrast = look.high_contrast || *pal == HIGH_CONTRAST_LIGHT || *pal == HIGH_CONTRAST_DARK;
    for (r, icon, hit, can) in [
        (
            layout.earlier,
            glyph::BACK,
            Hit::Earlier,
            layout.can_earlier,
        ),
        (layout.later, glyph::FORWARD, Hit::Later, layout.can_later),
    ] {
        let hovered = tl.hover == hit;
        icon_button::draw(
            p,
            pal,
            r,
            icon,
            button::Look {
                hovered,
                pressed: hovered && tl.pressed == hit,
                disabled: !can,
                ..button::Look::default()
            },
        );
    }
    let visible = layout.visible();
    if visible.is_empty() || layout.strip.w <= 0.0 {
        return;
    }
    // A little taller than the strip, so a focus ring is not cut at the top and the bottom.
    let clip = p.clip(Rect::new(
        layout.strip.x,
        layout.strip.y - 4.0,
        layout.strip.w,
        layout.strip.h + 8.0,
    ));
    let selected = tl.selected.filter(|&i| i < layout.count);
    let panning = tl.panning();
    // The fills, under the line.
    for i in visible.clone() {
        let column = layout.parts(i).column;
        if selected == Some(i) {
            if contrast {
                p.stroke_path(
                    &rounded_rect(column.inset(1.0), COLUMN_RADIUS - 1.0),
                    2.0,
                    pal.accent,
                    1.0,
                );
            } else {
                p.rbox(column, COLUMN_RADIUS, pal.on);
            }
        } else if !panning && tl.hover == Hit::Point(i) {
            let c = if tl.pressed == Hit::Point(i) {
                pal.press
            } else {
                pal.hover
            };
            p.rbox(column, COLUMN_RADIUS, c);
        }
    }
    // The line: one rectangle from the first marker's centre to the last one's, so no seam
    // shows where two columns meet at a fraction of a pixel.
    if layout.count >= 2 {
        let first = layout.parts(0).marker;
        let last = layout.parts(layout.count - 1).marker;
        let x0 = first.cx().max(layout.strip.x);
        let x1 = last.cx().min(layout.strip.right());
        if x1 > x0 {
            p.fill(
                Rect::new(x0, first.cy() - LINE / 2.0, x1 - x0, LINE),
                pal.line,
            );
        }
    }
    // The halos, and the ring of the selected point.
    for i in visible.clone() {
        let marker = layout.parts(i).marker;
        p.rbox(marker.inset(-HALO), MARKER_RADIUS + HALO, card);
        if selected == Some(i) {
            let ring = RING_GAP + RING;
            p.rbox(marker.inset(-ring), MARKER_RADIUS + ring, pal.accent);
            p.rbox(
                marker.inset(-RING_GAP),
                MARKER_RADIUS + RING_GAP,
                if contrast { card } else { pal.on },
            );
        }
    }
    if look.focused {
        let at = selected
            .filter(|i| visible.contains(i))
            .unwrap_or(visible.start);
        draw_ring(p, pal, layout.parts(at).column, COLUMN_RADIUS);
    }
    for i in visible {
        let parts = layout.parts(i);
        if let Some(point) = tl.points.get(i) {
            let max = (parts.column.w - 2.0 * SIDE).max(0.0);
            let w = p.measure(Face::Ui, DATE_SIZE, &point.date).min(max);
            p.text(
                Face::Ui,
                DATE_SIZE,
                parts.date.cx() - w / 2.0,
                parts.date.cy(),
                &point.date,
                pal.muted,
                max,
            );
            let max = parts.title.w;
            let w = p.measure(Face::Semibold, TITLE_SIZE, &point.title).min(max);
            p.text(
                Face::Semibold,
                TITLE_SIZE,
                parts.title.cx() - w / 2.0,
                parts.title.cy(),
                &point.title,
                pal.text,
                max,
            );
        }
        draw_point(p, i, &parts);
    }
    p.restore(clip);
}

fn frame_at(l: &Layout, scale: f32, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let w = l.area.right() + MARGIN;
    let h = l.area.bottom() + MARGIN;
    let mut bmp = Bitmap::new((w * scale).ceil() as u32, (h * scale).ceil() as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.fill(Rect::new(0.0, 0.0, w, h), LIGHT.page);
    draw(&mut p);
    bmp
}

#[test]
fn the_optional_selection_fill_colours_the_column_and_the_gap_round_its_marker() {
    let (mut tl, l) = laid(3, 3.0 * MIN_COLUMN);
    assert!(tl.select(1));
    let l = tl.layout(l.area);
    let selected = l.parts(1);
    let fill = [25, 70, 100];
    for scale in [1.0, 1.5] {
        let bmp = frame_at(&l, scale, |p| {
            draw_timeline_with(
                p,
                &LIGHT,
                &tl,
                &l,
                LIGHT.page,
                Look::default().selected_fill(Some(fill)),
                |_, _, _, _| {},
            );
        });
        let x = selected.column.x + 12.0;
        let y = selected.marker.bottom() + 6.0;
        assert_eq!(at(&bmp, scale, x, y), fill);
        assert_eq!(
            at(&bmp, scale, selected.marker.cx(), selected.marker.y - 1.0),
            fill
        );
        assert_eq!(at(&bmp, scale, l.parts(0).column.x + 12.0, y), LIGHT.page);
    }
}

#[test]
fn a_title_is_reported_cut_exactly_when_the_painter_draws_it_shortened() {
    let area = drawn_area(2.0 * MIN_COLUMN);
    let mut tl = Timeline::new();
    let title = "Cleanups";
    tl.set_points(vec![Point::new(0, "", title)]);
    let l = tl.layout(area);
    for scale in [1.0, 1.5] {
        for (adjust, cut) in [(-0.25, true), (0.25, false)] {
            // Put the limit a quarter logical pixel either side of the width at this scale.
            let frame = l;
            let mut l = l;
            let mut parts = l.parts(0);
            let mut shown = String::new();
            let timeline = frame_at(&frame, scale, |p| {
                let width = p.measure(Face::Semibold, TITLE_SIZE, title);
                l.column_w = width + 2.0 * SIDE + adjust;
                let drawn = draw_timeline_with(
                    p,
                    &LIGHT,
                    &tl,
                    &l,
                    LIGHT.page,
                    Look::default(),
                    |_, _, parts, _| assert_eq!(parts.title_cut, cut, "scale {scale}"),
                );
                parts = drawn.parts[0].1;
                assert_eq!(parts.title_cut, cut, "scale {scale}");
                assert!(!l.parts(0).title_cut, "layout supplies geometry");
                shown = p.elide(Face::Semibold, TITLE_SIZE, title, parts.title.w);
            });
            assert_eq!(shown != title, cut);
            let expected = frame_at(&l, scale, |p| {
                let width = p
                    .measure(Face::Semibold, TITLE_SIZE, title)
                    .min(parts.title.w);
                p.text(
                    Face::Semibold,
                    TITLE_SIZE,
                    parts.title.cx() - width / 2.0,
                    parts.title.cy(),
                    &shown,
                    LIGHT.text,
                    f32::INFINITY,
                );
            });
            let top = (parts.title.y * scale).ceil() as usize;
            let bottom = (parts.title.bottom() * scale).floor() as usize;
            let left = (l.strip.x * scale).round() as usize;
            let right = (l.strip.right() * scale).round() as usize;
            let stride = timeline.width as usize * 4;
            for row in top..bottom {
                let bytes = row * stride + left * 4..row * stride + right * 4;
                assert!(
                    timeline.pixels[bytes.clone()] == expected.pixels[bytes],
                    "scale {scale}, row {row}"
                );
            }
        }
    }
}

#[test]
fn deferred_content_uses_the_same_clip_and_parts_as_content_drawn_in_the_callback() {
    let (mut tl, l) = laid(8, 2.0 * MIN_COLUMN);
    tl.wheel(0.0, 48.0);
    let l = tl.layout(l.area);
    let last = l.visible().end - 1;
    let outer = Rect::new(
        0.0,
        l.strip.y + 4.0,
        l.strip.right() - 10.0,
        l.strip.h - 8.0,
    );
    let wash = Rect::new(0.0, 0.0, l.area.right() + MARGIN, l.area.bottom() + MARGIN);
    let ink = [23, 84, 132];

    for scale in [1.0, 1.25, 1.5] {
        let mut called = Vec::new();
        let mut in_callback = None;
        let immediate = frame_at(&l, scale, |p| {
            let before = p.clip(outer);
            let result = draw_timeline_with(
                p,
                &LIGHT,
                &tl,
                &l,
                LIGHT.page,
                Look::default(),
                |p, i, parts, clip| {
                    called.push((i, *parts, clip));
                    if i == last {
                        p.fill(wash, ink);
                    }
                },
            );
            p.restore(before);
            in_callback = Some(result);
        });
        let in_callback = in_callback.unwrap();
        assert_eq!(
            in_callback.clip,
            Rect::new(l.strip.x, l.strip.y - 4.0, l.strip.w, l.strip.h + 8.0)
        );
        for ((i, parts, clip), (index, drawn)) in called.iter().zip(&in_callback.parts) {
            assert_eq!((*i, *parts), (*index, *drawn));
            assert_eq!(*clip, in_callback.clip);
        }
        assert_eq!(
            in_callback
                .parts
                .iter()
                .map(|(i, _)| *i)
                .collect::<Vec<_>>(),
            l.visible().collect::<Vec<_>>(),
        );

        let deferred = frame_at(&l, scale, |p| {
            let before = p.clip(outer);
            let result = draw_timeline_with(
                p,
                &LIGHT,
                &tl,
                &l,
                LIGHT.page,
                Look::default(),
                |_, _, _, _| {},
            );
            assert_eq!(result, in_callback);
            let old = p.clip(result.clip);
            p.fill(wash, ink);
            p.restore(old);
            p.restore(before);
        });
        assert!(immediate.pixels == deferred.pixels, "scale {scale}");
        let y = l.strip.y + 20.0;
        assert_eq!(at(&deferred, scale, l.strip.x + 2.0, y), ink);
        assert_ne!(at(&deferred, scale, l.strip.x - 2.0, y), ink);
        assert_ne!(at(&deferred, scale, l.strip.right() - 2.0, y), ink);
        assert_ne!(at(&deferred, scale, l.strip.x + 2.0, l.strip.y + 1.0), ink);
    }
}

#[test]
fn a_strip_with_no_columns_returns_its_clip_and_visits_nothing() {
    let (tl, l) = laid(0, 220.0);
    frame_at(&l, 1.0, |p| {
        let result = draw_timeline_with(
            p,
            &LIGHT,
            &tl,
            &l,
            LIGHT.page,
            DrawLook::default(),
            |_, _, _, _| panic!("an empty strip has no columns to draw"),
        );
        assert!(result.parts.is_empty());
        assert_eq!(result.clip.x, l.strip.x);
        assert_eq!(result.clip.w, l.strip.w);
    });
}

#[test]
fn both_default_draw_paths_match_the_original_pixels_and_keep_the_legacy_callback_parts() {
    let mut tl = Timeline::new();
    tl.set_points(history(12));
    let area = drawn_area(3.0 * MIN_COLUMN);
    tl.select(7);
    let l = tl.layout(area);
    tl.scroll.scroll_to((750.0, 0.0));
    let l = tl.layout(l.area);
    let (x, y) = over(&l, 8);
    tl.hover(&l, x, y);

    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let look = Look {
                focused: true,
                high_contrast: false,
            };
            let original = frame_at(&l, scale, |p| {
                original_draw_timeline(p, pal, &tl, &l, pal.pane, look, |p, i, parts| {
                    stand_ins(p, pal, i, parts);
                });
            });
            let legacy = frame_at(&l, scale, |p| {
                draw_timeline(p, pal, &tl, &l, pal.pane, look, |p, i, parts| {
                    assert_eq!(*parts, l.parts(i));
                    stand_ins(p, pal, i, parts);
                });
            });
            let extended = frame_at(&l, scale, |p| {
                let drawn = draw_timeline_with(
                    p,
                    pal,
                    &tl,
                    &l,
                    pal.pane,
                    look.selected_fill(None),
                    |p, i, parts, _| stand_ins(p, pal, i, parts),
                );
                assert!(drawn.parts.iter().any(|(_, parts)| parts.title_cut));
            });
            assert!(legacy.pixels == original.pixels, "scale {scale}");
            assert!(extended.pixels == original.pixels, "scale {scale}");
        }
    }
}

#[test]
#[ignore = "writes PNGs for a person to look at"]
fn timeline_p2_sheet() {
    let root = std::env::var_os("CARGO_TARGET_DIR").map_or_else(
        || std::path::PathBuf::from("target"),
        std::path::PathBuf::from,
    );
    let out = root.join("specimen").join("timeline-p2");
    std::fs::create_dir_all(&out).unwrap();
    let mut tl = Timeline::new();
    tl.set_points(history(6));
    let area = drawn_area(3.0 * MIN_COLUMN);
    tl.select(3);
    let l = tl.layout(area);
    for (name, pal, fill) in [
        ("light", &LIGHT, [213, 228, 252]),
        ("dark", &DARK, [43, 57, 81]),
    ] {
        for (suffix, scale) in [("100", 1.0), ("150", 1.5)] {
            let bmp = frame_at(&l, scale, |p| {
                p.fill(l.area.inset(-4.0), pal.pane);
                let drawn = draw_timeline_with(
                    p,
                    pal,
                    &tl,
                    &l,
                    pal.pane,
                    Look::default().selected_fill(Some(fill)),
                    |_, _, _, _| {},
                );
                let clip = p.clip(drawn.clip);
                for (i, parts) in drawn.parts {
                    stand_ins(p, pal, i, &parts);
                }
                p.restore(clip);
            });
            bmp.write_png(&out.join(format!("{name}-{suffix}.png")))
                .unwrap();
        }
    }
}

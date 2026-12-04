//! Pixel tests of [`draw`]: what it paints is compared with what the painter's own calls paint
//! for the same layouts, and the pixels it adds (a selection, a ring, an underline) are checked
//! against the geometry they belong to. No test reads a glyph's width.

use super::tests::{Para, SCALES, at, drag, mid, now};
use super::*;
use crate::controls::button;
use crate::gfx::Brush;
use crate::gfx::{Gfx, Painter};
use crate::richtext;
use crate::richtext::parley::StyleProperty;
use crate::theme::{DARK, LIGHT, Palette};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const PALETTES: [Palette; 4] = [LIGHT, DARK, HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK];

pub(super) fn paint_with(
    scale: f32,
    pal: &Palette,
    size: (f32, f32),
    f: impl FnOnce(&mut Painter),
) -> Bitmap {
    let mut bmp = Bitmap::new((size.0 * scale) as u32, (size.1 * scale) as u32);
    bmp.clear(pal.page);
    let mut gfx = Gfx::new();
    f(&mut Painter::new(&mut bmp, &mut gfx, scale));
    bmp
}

const SIZE: (f32, f32) = (300.0, 200.0);

fn row(bmp: &Bitmap, x: u32, y: u32) -> [u8; 3] {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// The device pixels where two bitmaps differ.
fn differ(a: &Bitmap, b: &Bitmap) -> Vec<(u32, u32)> {
    assert_eq!(a.pixels.len(), b.pixels.len());
    let w = a.width as usize;
    (0..a.pixels.len() / 4)
        .filter(|i| a.pixels[i * 4..i * 4 + 4] != b.pixels[i * 4..i * 4 + 4])
        .map(|i| ((i % w) as u32, (i / w) as u32))
        .collect()
}

#[test]
fn draw_with_no_selection_hover_or_focus_equals_rich_text_plus_draw_decorations() {
    for scale in SCALES {
        for pal in PALETTES {
            let a = Para::styled("an underlined and struck line", None, scale, |b| {
                b.push(StyleProperty::Underline(true), 3..13);
                b.push(StyleProperty::Strikethrough(true), 18..24);
            });
            let b = Para::new("a plain second paragraph", None, scale);
            let pieces = [a.piece(1, 7.3, 6.1), b.piece(2, 7.3, 40.6)];
            let flow = Flow::new(scale, &pieces);
            let view = RichView::new();
            let got = paint_with(scale, &pal, SIZE, |p| {
                draw(p, &pal, &flow, &view, Look::default())
            });
            let want = paint_with(scale, &pal, SIZE, |p| {
                p.rich_text(&a.layout, 7.3, 6.1);
                richtext::draw_decorations(p, &a.layout, 7.3, 6.1);
                p.rich_text(&b.layout, 7.3, 40.6);
                richtext::draw_decorations(p, &b.layout, 7.3, 40.6);
            });
            assert!(got.pixels == want.pixels, "scale {scale}");
            assert!(!differ(&got, &paint_with(scale, &pal, SIZE, |_| {})).is_empty());
        }
    }
}

#[test]
fn selection_pixels_sit_inside_the_geometry_rects() {
    for scale in SCALES {
        let a = Para::new("first paragraph of the row", Some(130.0), scale);
        let b = Para::new("second one", None, scale);
        let pieces = [a.piece(1, 5.0, 5.0), b.piece(2, 5.0, 80.0)];
        let flow = Flow::new(scale, &pieces);
        let mut view = RichView::new();
        drag(
            &mut view,
            &flow,
            at(&a, (5.0, 5.0), 3),
            at(&b, (5.0, 80.0), 6),
        );
        assert!(view.has_selection());
        let off = paint_with(scale, &LIGHT, SIZE, |p| {
            draw(
                p,
                &LIGHT,
                &flow,
                &view,
                Look::default().show_selection(false),
            )
        });
        let on = paint_with(scale, &LIGHT, SIZE, |p| {
            draw(p, &LIGHT, &flow, &view, Look::default())
        });
        let changed = differ(&off, &on);
        assert!(!changed.is_empty());
        // The highlight's rectangles, from the layout's lines (a second way to find them): each
        // selected line from the first selected stop to the last, the full line height.
        let mut boxes: Vec<(f32, f32, f32, f32)> = Vec::new();
        for (k, range) in view.parts(&flow) {
            let (para, origin) = if k == 0 {
                (&a, (5.0, 5.0))
            } else {
                (&b, (5.0, 80.0))
            };
            for line in para.lines() {
                let (from, to) = (
                    range.start.max(line.range.start),
                    range.end.min(line.range.end),
                );
                if from >= to {
                    continue;
                }
                let stop = |at: usize| line.stops[para.text[line.range.start..at].chars().count()];
                boxes.push((
                    origin.0 + stop(from),
                    origin.1 + line.y,
                    origin.0 + stop(to),
                    origin.1 + line.y + line.height,
                ));
            }
        }
        assert!(boxes.len() >= 3, "three lines are touched: {boxes:?}");
        for (x, y) in &changed {
            let (fx, fy) = (*x as f32 / scale, *y as f32 / scale);
            assert!(
                boxes.iter().any(|&(x0, y0, x1, y1)| {
                    fx >= x0 - 1.5 && fx < x1 + 1.5 && fy >= y0 - 1.5 && fy < y1 + 1.5
                }),
                "pixel {x},{y} is outside every selected line: {boxes:?}"
            );
        }
        // A pixel that was bare page takes the selection colour at 0.35.
        let &(x, y) = changed
            .iter()
            .find(|&&(x, y)| row(&off, x, y) == LIGHT.page)
            .expect("a bare pixel");
        let got = row(&on, x, y);
        for c in 0..3 {
            let want = f32::from(LIGHT.page[c])
                + (f32::from(LIGHT.selection[c]) - f32::from(LIGHT.page[c])) * 0.35;
            assert!(
                (f32::from(got[c]) - want).abs() <= 2.0,
                "{got:?} against {want}"
            );
        }
    }
}

#[test]
fn a_scrolled_piece_is_clipped_to_the_scroller() {
    for scale in SCALES {
        let code = Para::new(
            "let a_very_long_line = some_function_with_a_long_name(argument_one, argument_two);",
            None,
            scale,
        );
        let rect = Rect::new(40.0, 30.0, 110.0, 36.0);
        let scrollers = [Scroller::across(1, rect, code.w)];
        let pieces = [code.piece(1, 0.0, 4.0).in_scroller(1)];
        let flow = Flow::new(scale, &pieces).scrollers(&scrollers);
        let mut view = RichView::new();
        view.set_offset(1, 60.0);
        let page = paint_with(scale, &LIGHT, SIZE, |_| {});
        let at_rest = paint_with(scale, &LIGHT, SIZE, |p| {
            draw(p, &LIGHT, &flow, &RichView::new(), Look::default())
        });
        let scrolled = paint_with(scale, &LIGHT, SIZE, |p| {
            draw(p, &LIGHT, &flow, &view, Look::default())
        });
        assert!(at_rest.pixels != scrolled.pixels, "the offset shows");
        let (x0, y0) = ((40.0 * scale) as u32, (30.0 * scale) as u32);
        let (x1, y1) = (
            ((40.0 + 110.0) * scale) as u32,
            ((30.0 + 36.0) * scale) as u32,
        );
        for shown in [&at_rest, &scrolled] {
            let outside = differ(shown, &page)
                .into_iter()
                .filter(|&(x, y)| x < x0 || x >= x1 || y < y0 || y >= y1)
                .count();
            assert_eq!(
                outside, 0,
                "scale {scale}: nothing is painted outside the window"
            );
            assert!(!differ(shown, &page).is_empty());
        }
        // The bar is in the band under the text: the text's clip stops above it.
        let band_top = ((30.0 + 36.0 - BAR_BAND) * scale) as u32;
        let ink_in_band = differ(&at_rest, &page)
            .into_iter()
            .filter(|&(_, y)| y >= band_top)
            .count();
        let bar_only = paint_with(scale, &LIGHT, SIZE, |p| {
            crate::scroll::draw_pair(p, &LIGHT, scrollers[0].bars(0.0), (false, false))
        });
        let bar_pixels = differ(&bar_only, &page).len();
        assert_eq!(ink_in_band, bar_pixels, "only the bar is in the band");
    }
}

/// The hovered link's fragments, found through the view.
fn hover_over(flow: &Flow, view: &mut RichView, target: Target) {
    let at = view
        .targets(flow)
        .into_iter()
        .find(|t| t.target == target)
        .expect("the target");
    let r = at.rects[0];
    view.pointer_move(flow, r.x + r.w / 2.0, r.y + r.h / 2.0, now());
    assert_eq!(view.hovered(), Some(target));
}

#[test]
fn a_hovered_link_gets_one_underline_row_unless_its_text_has_one() {
    for scale in SCALES {
        let plain = Para::new("see the docs page now", None, scale);
        let underlined = Para::styled("see the docs page now", None, scale, |b| {
            b.push(StyleProperty::Underline(true), 8..17);
        });
        let spans = [Span::new(8..17, 3)];
        for (para, expect_row) in [(&plain, true), (&underlined, false)] {
            let pieces = [para.piece(1, 6.0, 6.0).links(&spans)];
            let flow = Flow::new(scale, &pieces);
            let mut view = RichView::new();
            let rest = paint_with(scale, &LIGHT, SIZE, |p| {
                draw(p, &LIGHT, &flow, &view, Look::default())
            });
            hover_over(&flow, &mut view, Target::Link { piece: 1, id: 3 });
            let hovered = paint_with(scale, &LIGHT, SIZE, |p| {
                draw(p, &LIGHT, &flow, &view, Look::default())
            });
            let changed = differ(&rest, &hovered);
            if !expect_row {
                assert!(changed.is_empty(), "an underlined link has nothing to add");
                continue;
            }
            let mut rows: Vec<u32> = changed.iter().map(|c| c.1).collect();
            rows.dedup();
            rows.sort_unstable();
            rows.dedup();
            assert_eq!(rows.len(), 1, "one device row: {rows:?}");
            // The row of the decorations: two below the baseline.
            let baseline = para
                .layout
                .lines()
                .next()
                .expect("a line")
                .metrics()
                .baseline;
            let want = (6.0 * scale).round() as u32 + baseline.round() as u32 + 2;
            assert_eq!(rows[0], want);
            // Across the link's own columns only.
            let frag = &view.targets(&flow)[0].rects;
            let (lo, hi) = (frag[0].x * scale, frag[0].right() * scale);
            for &(x, _) in &changed {
                assert!(
                    (x as f32) >= lo - 1.0 && (x as f32) <= hi + 1.0,
                    "{x} not in {lo}..{hi}"
                );
            }
        }
    }
}

#[test]
fn focus_ring_only_with_rings_true() {
    for scale in SCALES {
        let a = Para::new("see the docs page now", Some(300.0), scale);
        let spans = [Span::new(8..17, 3)];
        let pieces = [
            a.piece(1, 20.0, 20.0).links(&spans),
            Piece::control(2, Rect::new(20.0, 80.0, 60.0, 24.0)),
        ];
        let flow = Flow::new(scale, &pieces);
        for target in [
            Target::Link { piece: 1, id: 3 },
            Target::Control { piece: 2 },
        ] {
            let mut view = RichView::new();
            view.set_focused(Some(target));
            let without = paint_with(scale, &LIGHT, SIZE, |p| {
                draw(p, &LIGHT, &flow, &view, Look::default())
            });
            let with = paint_with(scale, &LIGHT, SIZE, |p| {
                draw(p, &LIGHT, &flow, &view, Look::default().rings(true))
            });
            let bare = paint_with(scale, &LIGHT, SIZE, |p| {
                draw(
                    p,
                    &LIGHT,
                    &flow,
                    &RichView::new(),
                    Look::default().rings(true),
                )
            });
            assert!(without.pixels == bare.pixels, "no ring without the look");
            let ring = differ(&without, &with);
            assert!(!ring.is_empty(), "{target:?}: a ring");
            let at = view
                .targets(&flow)
                .into_iter()
                .find(|t| t.target == target)
                .expect("target");
            let r = at.bounds;
            for (x, y) in ring {
                let (fx, fy) = (x as f32 / scale, y as f32 / scale);
                assert!(
                    fx >= r.x - 5.0
                        && fx <= r.right() + 5.0
                        && fy >= r.y - 5.0
                        && fy <= r.bottom() + 5.0,
                    "{fx},{fy} is far from {r:?}"
                );
            }
        }
    }
}

#[test]
fn a_button_piece_is_drawn_as_button_draw_draws_it() {
    for scale in SCALES {
        for pal in PALETTES {
            let rect = Rect::new(30.0, 40.0, 80.0, 28.0);
            let pieces = [Piece::control(1, rect).button("Allow", button::Kind::Primary)];
            let flow = Flow::new(scale, &pieces);
            let mut view = RichView::new();
            let direct = |look: button::Look| {
                paint_with(scale, &pal, SIZE, |p| {
                    button::draw(p, &pal, rect, "Allow", button::Kind::Primary, look)
                })
            };
            let drawn = |view: &RichView, look: Look| {
                paint_with(scale, &pal, SIZE, |p| draw(p, &pal, &flow, view, look))
            };
            assert!(drawn(&view, Look::default()).pixels == direct(button::Look::default()).pixels);
            // Hovered, then pressed (armed and under the pointer), then focused with rings.
            view.pointer_move(&flow, 50.0, 50.0, now());
            let hovered = button::Look {
                hovered: true,
                ..button::Look::default()
            };
            assert!(drawn(&view, Look::default()).pixels == direct(hovered).pixels);
            view.press(&flow, 50.0, 50.0, Mods::default(), 1, now());
            let pressed = button::Look {
                hovered: true,
                pressed: true,
                ..button::Look::default()
            };
            assert!(drawn(&view, Look::default()).pixels == direct(pressed).pixels);
            let focused = button::Look {
                focused: true,
                ..pressed
            };
            assert!(drawn(&view, Look::default().rings(true)).pixels == direct(focused).pixels);
            // Disabled.
            let off = [Piece::control(1, rect)
                .button("Allow", button::Kind::Primary)
                .enabled(false)];
            let flow = Flow::new(scale, &off);
            let disabled = button::Look {
                disabled: true,
                ..button::Look::default()
            };
            let got = paint_with(scale, &pal, SIZE, |p| {
                draw(p, &pal, &flow, &RichView::new(), Look::default())
            });
            assert!(got.pixels == direct(disabled).pixels);
        }
    }
}

#[test]
fn the_bars_are_drawn_as_draw_pair_draws_them_and_wider_when_held() {
    for scale in SCALES {
        let rect = Rect::new(20.0, 20.0, 100.0, 60.0);
        let scrollers = [
            Scroller::across(1, rect, 400.0),
            Scroller::down(2, Rect::new(160.0, 20.0, 100.0, 60.0), 300.0),
        ];
        let flow = Flow::new(scale, &[]).scrollers(&scrollers);
        let mut view = RichView::new();
        view.set_offset(1, 70.0);
        let want = paint_with(scale, &LIGHT, SIZE, |p| {
            for (i, sc) in scrollers.iter().enumerate() {
                let off = if i == 0 { 70.0 } else { 0.0 };
                crate::scroll::draw_pair(p, &LIGHT, sc.bars(off), (false, false));
            }
        });
        let got = paint_with(scale, &LIGHT, SIZE, |p| {
            draw(p, &LIGHT, &flow, &view, Look::default())
        });
        assert!(got.pixels == want.pixels, "scale {scale}");
        // The pointer on the first bar: it is drawn active, the other is not.
        let bars = scrollers[0].bars(70.0);
        let track = bars.1.expect("a bar").0;
        view.pointer_move(&flow, track.x + 3.0, track.y + 6.0, now());
        let hot = paint_with(scale, &LIGHT, SIZE, |p| {
            draw(p, &LIGHT, &flow, &view, Look::default())
        });
        let want = paint_with(scale, &LIGHT, SIZE, |p| {
            crate::scroll::draw_pair(p, &LIGHT, scrollers[0].bars(70.0), (false, true));
            crate::scroll::draw_pair(p, &LIGHT, scrollers[1].bars(0.0), (false, false));
        });
        assert!(hot.pixels == want.pixels, "scale {scale}: active");
        assert!(hot.pixels != got.pixels);
    }
}

#[test]
fn a_flow_that_cannot_be_read_draws_nothing() {
    let a = Para::new("nothing", None, 1.0);
    let pieces = [a.piece(1, 5.0, 5.0)];
    let page = paint_with(1.0, &LIGHT, SIZE, |_| {});
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let flow = Flow::new(scale, &pieces);
        let got = paint_with(1.0, &LIGHT, SIZE, |p| {
            draw(p, &LIGHT, &flow, &RichView::new(), Look::default())
        });
        assert!(got.pixels == page.pixels, "scale {scale}");
    }
    // A selection of a piece that has no place draws no highlight and does not panic.
    let nan = [Piece::text(
        1,
        Rect::new(f32::NAN, 0.0, 10.0, 10.0),
        &a.layout,
        &a.text,
    )];
    let flow = Flow::new(1.0, &nan);
    let mut view = RichView::new();
    view.select_all(&flow);
    let got = paint_with(1.0, &LIGHT, SIZE, |p| {
        draw(p, &LIGHT, &flow, &view, Look::default())
    });
    assert!(got.pixels == page.pixels);
}

/// The specimen: a row of every kind of piece, in the four palettes at 100 % and 150 %, written
/// to the folder the owner looks in. `cargo test --release -p mdshared-ui rich_view_sheet --
/// --ignored`.
#[test]
#[ignore = "writes PNGs for a person to look at"]
fn rich_view_sheet() {
    let dir = std::path::PathBuf::from(
        std::env::var("RICH_VIEW_SHEET_DIR")
            .unwrap_or_else(|_| "target/specimen/rich_view".to_string()),
    );
    for (pname, pal) in [
        ("light", LIGHT),
        ("dark", DARK),
        ("hc-light", HIGH_CONTRAST_LIGHT),
        ("hc-dark", HIGH_CONTRAST_DARK),
    ] {
        for (sname, scale) in [("100", 1.0_f32), ("150", 1.5)] {
            let bmp = sheet(scale, &pal);
            let path = dir.join(format!("rich_view_{pname}_{sname}.png"));
            bmp.write_png(&path).expect("write the sheet");
        }
    }
}

fn sheet(scale: f32, pal: &Palette) -> Bitmap {
    let w = 460.0;
    // Colours come from the palette, as an application's layouts would take them.
    let ink = [pal.text[0], pal.text[1], pal.text[2], 255];
    let link = [pal.accent[0], pal.accent[1], pal.accent[2], 255];
    let faint = [pal.muted[0], pal.muted[1], pal.muted[2], 255];
    let shaped =
        |text: &str,
         wrap: Option<f32>,
         add: &dyn Fn(&mut crate::richtext::parley::RangedBuilder<'_, Brush>)| {
            Para::styled(text, wrap, scale, |b| {
                b.push(StyleProperty::Brush(ink), 0..text.len());
                add(b);
            })
        };
    let intro_text = "Run the checks, see the guide for the flags, then ship the old build.";
    let span = |needle: &str| {
        let at = intro_text.find(needle).expect("in the text");
        at..at + needle.len()
    };
    let guide = span("see the guide for");
    let flags = span("the flags, then ship");
    let old = span("old build.");
    let intro = shaped(intro_text, Some(420.0), &|b| {
        b.push(StyleProperty::Brush(link), guide.clone());
        b.push(StyleProperty::Brush(link), flags.clone());
        b.push(StyleProperty::Strikethrough(true), old.clone());
        b.push(StyleProperty::Brush(faint), old.clone());
    });
    let link_spans = [Span::new(guide, 1), Span::new(flags, 2)];
    let code_a = shaped(
        "fn main() { println!(\"a line of code that is a good deal wider than the row it sits in\", 1, 2, 3); }",
        None,
        &|_| {},
    );
    let code_b = shaped("let second = 2;", None, &|_| {});
    let cells = ["tool", "calls", "time"].map(|c| shaped(c, None, &|_| {}));
    let cell_x = [0.0, 120.0, 220.0];
    let details = shaped(
        "Command: rm -rf build\nWorking directory: C:\\work\nTimeout: 30 s\nEnvironment: CI=1\nAllowed: once\nNote: reads and writes the build folder",
        Some(380.0),
        &|_| {},
    );
    let reply = shaped("and the reply continues below the selection", None, &|_| {});
    let mut y = 8.0;
    let intro_y = y;
    y += intro.height() + 8.0;
    let fence = Rect::new(8.0, y, 444.0, code_a.height() + code_b.height() + 18.0);
    y = fence.bottom() + 8.0;
    let table_y = y;
    y += cells[0].height() + 10.0;
    let details_rect = Rect::new(8.0, y, 444.0, 64.0);
    y = details_rect.bottom() + 8.0;
    let reply_y = y;
    y += reply.height() + 8.0;
    let button_rect = Rect::new(8.0, y, 84.0, 28.0);
    let scrollers = [
        Scroller::across(1, fence, code_a.w + 16.0),
        Scroller::down(2, details_rect, details.height() + 8.0),
    ];
    let pieces = [
        intro.piece(10, 8.0, intro_y).links(&link_spans),
        code_a.piece(11, 4.0, 4.0).in_scroller(1),
        code_b.piece(12, 4.0, 4.0 + code_a.height()).in_scroller(1),
        cells[0].piece(13, 8.0 + cell_x[0], table_y),
        cells[1].piece(14, 8.0 + cell_x[1], table_y),
        cells[2].piece(15, 8.0 + cell_x[2], table_y),
        details.piece(16, 4.0, 4.0).in_scroller(2),
        reply.piece(17, 8.0, reply_y),
        Piece::control(18, button_rect).button("Allow once", button::Kind::Primary),
    ];
    let flow = Flow::new(scale, &pieces).scrollers(&scrollers);
    let mut view = RichView::new();
    view.set_offset(1, 60.0);
    view.set_offset(2, 24.0);
    // A selection from the middle of the intro to the start of the reply, across the pieces
    // outside the scrollers.
    drag(
        &mut view,
        &flow,
        mid(&intro, (8.0, intro_y), 2),
        mid(&reply, (8.0, reply_y), 12),
    );
    // The second link hovered, and the first focused with its ring.
    let second = view
        .targets(&flow)
        .into_iter()
        .find(|t| t.target == Target::Link { piece: 10, id: 2 })
        .expect("link");
    let r = second.rects[0];
    view.pointer_move(&flow, r.x + 3.0, r.y + r.h / 2.0, now());
    view.set_focused(Some(Target::Link { piece: 10, id: 1 }));
    paint_with(scale, pal, (w, y + button_rect.h + 12.0), |p| {
        // The cards the fence and the details sit on, as a transcript would give them.
        for card in [fence, details_rect] {
            p.rbox(card, 6.0, pal.pane);
        }
        draw(p, pal, &flow, &view, Look::default().rings(true));
    })
}

#[test]
fn clamping_scroller_offsets_keeps_in_range_pixels_and_clamps_stale_pixels() {
    for scale in SCALES {
        let text = Para::new("A long code line which overflows its window", None, scale);
        let pieces = [text.piece(1, 0.0, 0.0).in_scroller(9)];
        let scrollers = [Scroller::across(
            9,
            Rect::new(10.0, 10.0, 80.0, 40.0),
            180.0,
        )];
        let flow = Flow::new(scale, &pieces).scrollers(&scrollers);
        for offset in [40.0, 500.0] {
            let mut view = RichView::new();
            view.set_offset(9, offset);
            let before = paint_with(scale, &LIGHT, SIZE, |p| {
                draw(p, &LIGHT, &flow, &view, Look::default())
            });
            view.relayout(&flow);
            let after = paint_with(scale, &LIGHT, SIZE, |p| {
                draw(p, &LIGHT, &flow, &view, Look::default())
            });
            assert_eq!(before.pixels, after.pixels);
            assert_eq!(view.offset(9), offset.min(100.0));
        }
    }
}

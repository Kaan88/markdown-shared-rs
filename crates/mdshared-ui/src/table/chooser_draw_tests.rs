//! Pixel tests of the columns the user arranges: a table that never arranges draws as the old
//! code drew, an arranged one draws as a table declared that way, and the picture of a title on
//! its way ([`draw_header_move`]). The sheet for a person to look at is
//! `table_columns_sheet`: `cargo test -p mdshared-ui table_columns_sheet -- --ignored`.

use super::chooser_tests::{old_spans, six};
use super::*;
use crate::gfx::Gfx;
use crate::menu::Menu;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const HEADER: Rect = Rect::new(20.0, 20.0, 700.0, HEADER_H);
const W: f32 = 740.0;
const H: f32 = 80.0;

/// The header as it was drawn before columns could be hidden or moved, copied from that code
/// (the default style), over spans computed by the copy of the old layout.
fn old_draw_header(
    p: &mut Painter,
    pal: &Palette,
    columns: &[Column],
    sorted: Option<Sort>,
    header: Rect,
    (hot, pressed): (Option<HeaderHit>, bool),
    view_w: f32,
) {
    let spans = old_spans(columns, view_w);
    let px = p.px();
    p.fill(header, pal.bar);
    for (k, c) in columns.iter().enumerate() {
        let cell = Rect::new(header.x + spans[k].x, header.y, spans[k].w, header.h);
        if cell.w <= 0.0 {
            continue;
        }
        if hot == Some(HeaderHit::Title(k)) && c.sortable {
            let fill = mix(pal.bar, pal.text, if pressed { 0.14 } else { 0.08 });
            p.fill(cell, fill);
        }
        let mark = sorted.filter(|s| s.column == c.id);
        let mark_w = if mark.is_some() { SORT_ICON + 6.0 } else { 0.0 };
        let old = p.clip(cell);
        let room = (cell.w - 2.0 * CELL_PAD - mark_w).max(0.0);
        let text_w = p.measure(Face::Ui, TITLE_TEXT, &c.title).min(room);
        let x = match c.align {
            Align::Left => cell.x + CELL_PAD,
            Align::Center => cell.x + (cell.w - text_w - mark_w) / 2.0,
            Align::Right => cell.right() - CELL_PAD - text_w - mark_w,
        };
        let colour = if mark.is_some() { pal.text } else { pal.muted };
        p.text(Face::Ui, TITLE_TEXT, x, cell.cy(), &c.title, colour, room);
        if let Some(s) = mark {
            let icon = if s.descending {
                glyph::SORT_DESC
            } else {
                glyph::SORT
            };
            let at = x + text_w + 6.0 + SORT_ICON / 2.0;
            p.icon(icon, SORT_ICON, at, cell.cy(), pal.muted);
        }
        p.restore(old);
        let edge = cell.right() - px;
        if hot == Some(HeaderHit::Edge(k)) {
            p.fill(
                Rect::new(edge - px, header.y, 3.0 * px, header.h),
                pal.accent,
            );
        } else {
            p.fill(
                Rect::new(edge, header.y + 7.0, px, (header.h - 14.0).max(0.0)),
                pal.line,
            );
        }
    }
    p.fill(
        Rect::new(header.x, header.bottom() - px, header.w, px),
        pal.line,
    );
}

/// A bitmap of the test's size at `scale`, the page colour, with `draw` drawn on it.
fn shot(pal: &Palette, scale: f32, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new((W * scale) as u32, (H * scale) as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, W, H), pal.page);
        draw(&mut p);
    }
    bmp
}

fn at(bmp: &Bitmap, x: f32, y: f32) -> [u8; 3] {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// How many pixels of the rectangle differ between two bitmaps.
fn differing(a: &Bitmap, b: &Bitmap, r: Rect) -> usize {
    let mut n = 0;
    for y in r.y as usize..r.bottom() as usize {
        for x in r.x as usize..r.right() as usize {
            n += usize::from(at(a, x as f32, y as f32) != at(b, x as f32, y as f32));
        }
    }
    n
}

#[test]
fn a_table_that_never_arranges_its_columns_draws_exactly_as_before_pixel_for_pixel() {
    let columns = six().columns().to_vec();
    let sorts = [
        None,
        Some(Sort {
            column: 20,
            descending: true,
        }),
        Some(Sort {
            column: 50,
            descending: false,
        }),
    ];
    let hots = [
        (None, false),
        (Some(HeaderHit::Title(3)), false),
        (Some(HeaderHit::Title(0)), true),
        (Some(HeaderHit::Edge(1)), false),
    ];
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            for view in [700.0, 520.0, 300.0] {
                for (sort, (hot, pressed)) in sorts
                    .into_iter()
                    .flat_map(|s| hots.into_iter().map(move |h| (s, h)))
                {
                    let mut t = Table::new(columns.clone());
                    t.layout(view);
                    t.set_sort(sort);
                    // The new calls that only ask, and the new drawing with nothing moving,
                    // change no pixel either.
                    let new = shot(pal, scale, |p| {
                        draw_header(p, pal, &t, HEADER, hot, pressed);
                        draw_header_move(p, pal, &t, HEADER);
                    });
                    let old = shot(pal, scale, |p| {
                        old_draw_header(p, pal, &columns, sort, HEADER, (hot, pressed), view);
                    });
                    assert!(new.pixels == old.pixels, "{view} {sort:?} {hot:?} {scale}");
                }
            }
        }
    }
}

#[test]
fn an_arranged_table_draws_as_a_table_declared_with_those_columns_in_that_order() {
    for pal in [&LIGHT, &DARK] {
        let mut t = six();
        // Modified to just after Name, Allocated and Attributes hidden, sorted by Modified.
        assert!(t.move_before(4, Some(1)) && t.set_shown(2, false) && t.set_shown(5, false));
        t.set_sort(Some(Sort {
            column: 50,
            descending: true,
        }));
        let c = t.columns();
        let mut plain = Table::new(vec![c[0].clone(), c[4].clone(), c[1].clone(), c[3].clone()]);
        plain.layout(700.0);
        plain.set_sort(t.sort());
        // Hot titles and edges are named by the declared index in one and by place in the other.
        let pairs = [
            (None, None),
            (Some(HeaderHit::Title(4)), Some(HeaderHit::Title(1))),
            (Some(HeaderHit::Edge(1)), Some(HeaderHit::Edge(2))),
            (Some(HeaderHit::Title(3)), Some(HeaderHit::Title(3))),
        ];
        for (hot, plain_hot) in pairs {
            let a = shot(pal, 1.0, |p| draw_header(p, pal, &t, HEADER, hot, false));
            let b = shot(pal, 1.0, |p| {
                draw_header(p, pal, &plain, HEADER, plain_hot, false)
            });
            assert!(a.pixels == b.pixels, "{hot:?}");
        }
        // The sort mark is in Modified's cell, which is second from the left, and nowhere else.
        let unsorted = {
            let mut u = t.clone();
            u.set_sort(None);
            shot(pal, 1.0, |p| draw_header(p, pal, &u, HEADER, None, false))
        };
        let sorted = shot(pal, 1.0, |p| draw_header(p, pal, &t, HEADER, None, false));
        let cell = t.cell(HEADER, 4);
        assert_eq!(cell.x, HEADER.x + t.spans()[0].w);
        assert!(differing(&sorted, &unsorted, cell) > 20);
        let all = differing(&sorted, &unsorted, Rect::new(0.0, 0.0, W, H));
        assert_eq!(all, differing(&sorted, &unsorted, cell));
        // The sorted column hidden: no title carries the mark.
        assert!(t.set_shown(4, false));
        let mut u = t.clone();
        u.set_sort(None);
        let a = shot(pal, 1.0, |p| draw_header(p, pal, &t, HEADER, None, false));
        let b = shot(pal, 1.0, |p| draw_header(p, pal, &u, HEADER, None, false));
        assert!(a.pixels == b.pixels);
    }
}

#[test]
fn a_title_on_its_way_is_dimmed_follows_the_pointer_and_its_place_is_marked_in_the_accent() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0f32, 1.5] {
            let mut t = six();
            let rest = shot(pal, scale, |p| {
                draw_header(p, pal, &t, HEADER, None, false);
                draw_header_move(p, pal, &t, HEADER);
            });
            // Modified (550..660) taken 20 in, carried to x = 400: the line at 390 is nearest.
            t.press_movable(HEADER, HEADER.x + 570.0, 35.0);
            let pressed = shot(pal, scale, |p| {
                draw_header(p, pal, &t, HEADER, None, false);
                draw_header_move(p, pal, &t, HEADER);
            });
            assert!(pressed.pixels == rest.pixels, "a press alone draws nothing");
            assert!(t.drag_to(HEADER, HEADER.x + 400.0, 35.0));
            let m = t.moving().unwrap();
            assert_eq!((m.ghost_x, m.mark_x), (380.0, Some(390.0)));
            let moving = shot(pal, scale, |p| {
                draw_header(p, pal, &t, HEADER, None, false);
                draw_header_move(p, pal, &t, HEADER);
            });
            let dev = |r: Rect| Rect::new(r.x * scale, r.y * scale, r.w * scale, r.h * scale);
            // The mark: the accent, two px wide about the line, over the header's height.
            for y in [HEADER.y, HEADER.cy(), HEADER.bottom() - 1.0] {
                for x in [389.5, 390.5] {
                    let got = at(&moving, (HEADER.x + x) * scale, y * scale + 0.5);
                    assert_eq!(got, pal.accent, "{x} {y} {scale}");
                }
            }
            let accent = |r: Rect| -> usize {
                let r = dev(r);
                let mut n = 0;
                for y in r.y as usize..r.bottom() as usize {
                    for x in r.x as usize..r.right() as usize {
                        n += usize::from(at(&moving, x as f32, y as f32) == pal.accent);
                    }
                }
                n
            };
            let want = (2.0 * scale).round() as usize * (HEADER_H * scale).round() as usize;
            assert_eq!(
                accent(Rect::new(0.0, 0.0, W, H)),
                want,
                "and no accent elsewhere"
            );
            // The picture of the title: from 380, as wide as the column; the header there is
            // no longer what it was, and Modified's own cell is dimmed.
            let ghost = Rect::new(HEADER.x + 380.0, HEADER.y, 110.0, HEADER_H);
            assert!(differing(&moving, &rest, dev(ghost)) > 400);
            let own = t.cell(HEADER, 4);
            assert!(differing(&moving, &rest, dev(own)) > 20);
            // Nothing is drawn outside the header, or in the columns that are not involved.
            let outside = [
                Rect::new(0.0, 0.0, W, HEADER.y),
                Rect::new(0.0, HEADER.bottom(), W, H - HEADER.bottom()),
                Rect::new(0.0, 0.0, HEADER.x + 380.0, H),
                Rect::new(HEADER.x + 660.0, 0.0, 60.0, H),
            ];
            for r in outside {
                assert_eq!(differing(&moving, &rest, dev(r)), 0, "{r:?}");
            }
            // At either end the mark is whole inside the table.
            assert!(t.drag_to(HEADER, HEADER.x + 5000.0, 35.0));
            let end = shot(pal, scale, |p| {
                draw_header(p, pal, &t, HEADER, None, false);
                draw_header_move(p, pal, &t, HEADER);
            });
            let last = at(&end, (HEADER.x + 699.0) * scale, HEADER.cy() * scale);
            assert_eq!(last, pal.accent);
            assert_eq!(
                at(&end, (HEADER.x + 700.5) * scale, HEADER.cy() * scale),
                pal.page
            );
            // Cancelled, the header is at rest again.
            assert!(t.cancel());
            let after = shot(pal, scale, |p| {
                draw_header(p, pal, &t, HEADER, None, false);
                draw_header_move(p, pal, &t, HEADER);
            });
            assert!(after.pixels == rest.pixels);
        }
    }
}

#[test]
fn drawing_a_move_with_nonsense_draws_nothing_and_does_not_panic() {
    let mut t = six();
    t.press_movable(HEADER, HEADER.x + 570.0, 35.0);
    t.drag_to(HEADER, HEADER.x + 400.0, 35.0);
    let pal = &LIGHT;
    let blank = shot(pal, 1.0, |_| {});
    for header in [
        Rect::new(f32::NAN, 20.0, 700.0, HEADER_H),
        Rect::new(20.0, f32::INFINITY, 700.0, HEADER_H),
        Rect::new(20.0, 20.0, 0.0, 0.0),
        Rect::new(20.0, 20.0, -50.0, f32::NAN),
    ] {
        let drawn = shot(pal, 1.0, |p| draw_header_move(p, pal, &t, header));
        assert!(drawn.pixels == blank.pixels, "{header:?}");
    }
    t.layout(f32::NAN);
    t.layout(0.0);
    shot(pal, 1.0, |p| draw_header_move(p, pal, &t, HEADER));
    let empty = Table::new(vec![]);
    let a = shot(pal, 1.0, |p| draw_header_move(p, pal, &empty, HEADER));
    assert!(a.pixels == blank.pixels);
}

/// A sheet for a person to look at: a table of six columns as declared; the same with two
/// hidden and one moved; the header's menu open over it; and a title on its way with its drop
/// mark. Light and dark side by side, at scale 1 and 1.5. Writes
/// `target/specimen/table-columns.png` and `table-columns-150.png`. Run with
/// `cargo test -p mdshared-ui table_columns_sheet -- --ignored`.
#[test]
#[ignore = "writes table-columns*.png for a person to look at"]
fn table_columns_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    const ROW_H: f32 = 26.0;
    let data = [
        [
            "Windows",
            "31.4 GB",
            "31.9 GB",
            "214,880",
            "2026-12-01 09:14",
            "D",
        ],
        [
            "Program Files",
            "18.2 GB",
            "18.4 GB",
            "96,402",
            "2026-11-28 17:40",
            "RD",
        ],
        [
            "Users",
            "12.7 GB",
            "12.8 GB",
            "58,117",
            "2026-12-08 22:03",
            "D",
        ],
        [
            "pagefile.sys",
            "8.0 GB",
            "8.0 GB",
            "1",
            "2026-12-09 07:55",
            "HSA",
        ],
    ];
    let captions = [
        "Six columns, as declared; sorted by Size",
        "Allocated and Attributes hidden, Modified moved to just after Name",
        "The header's menu, opened by a secondary press on a title",
        "Files on its way to another place: its picture, and the mark where it would be put",
    ];
    let heights = [170.0f32, 170.0, 290.0, 184.0];
    let (table_w, pad, cap) = (700.0f32, 16.0f32, 22.0f32);
    let col_w = table_w + 2.0 * pad;
    let (w, h) = (2.0 * col_w, heights.iter().sum::<f32>());
    let sort = Some(Sort {
        column: 20,
        descending: true,
    });
    for (scale, file) in [(1.0, "table-columns.png"), (1.5, "table-columns-150.png")] {
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (side, pal) in [LIGHT, DARK].iter().enumerate() {
            let ox = side as f32 * col_w;
            p.fill(Rect::new(ox, 0.0, col_w, h), pal.page);
            let mut oy = 0.0;
            for (panel, caption) in captions.into_iter().enumerate() {
                let header = Rect::new(ox + pad, oy + pad + cap, table_w, HEADER_H);
                p.text(
                    Face::Ui,
                    12.0,
                    header.x,
                    oy + pad + cap / 2.0 - 2.0,
                    caption,
                    pal.muted,
                    table_w,
                );
                // Wide enough for every title and every cell: nothing on the sheet is elided.
                let mut t = Table::new(vec![
                    Column::new(10, "Name", 160.0).min(80.0).flex(1.0),
                    Column::new(20, "Size", 90.0).align(Align::Right),
                    Column::new(30, "Allocated", 90.0).align(Align::Right),
                    Column::new(40, "Files", 76.0).align(Align::Right),
                    Column::new(50, "Modified", 136.0),
                    Column::new(60, "Attributes", 86.0),
                ])
                .with_pinned(&[10]);
                t.layout(table_w);
                t.set_sort(sort);
                if panel >= 1 {
                    assert!(t.set_shown(2, false) && t.set_shown(5, false));
                    assert!(t.move_before(4, Some(1)));
                }
                let mut hot = None;
                if panel == 3 {
                    // Files taken 30 in, carried left to between Name and Modified.
                    let from = header.x + t.spans()[3].x + 30.0;
                    t.press_movable(header, from, header.cy());
                    assert!(t.drag_to(header, header.x + t.spans()[4].x + 24.0, header.cy() + 3.0));
                    assert!(t.moving().unwrap().mark_x.is_some());
                    hot = t.hit(header, 0.0, 0.0);
                }
                draw_header(&mut p, pal, &t, header, hot, panel == 3);
                for (n, row) in data.iter().enumerate() {
                    let r = Rect::new(header.x, header.bottom() + n as f32 * ROW_H, table_w, ROW_H);
                    for k in t.shown() {
                        let ink = if k == 0 { pal.text } else { pal.muted };
                        draw_cell_text(&mut p, t.cell(r, k), t.columns()[k].align, row[k], ink);
                    }
                }
                draw_header_move(&mut p, pal, &t, header);
                if panel == 2 {
                    let items = t.column_menu("Reset columns", |c| c);
                    let at = t.cell(header, 4);
                    let mut menu = Menu::new(items, at.x + 40.0, header.cy() + 4.0, false);
                    menu.draw_in(&mut p, pal, Rect::new(ox, oy, col_w, heights[panel]));
                }
                oy += heights[panel];
            }
        }
        bmp.write_png(&out.join(file)).unwrap();
    }
}

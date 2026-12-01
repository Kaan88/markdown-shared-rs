//! Tests of the table's columns, header and rows.

use super::*;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const NAME: u32 = 1;
const SIZE: u32 = 2;
const DATE: u32 = 3;
const ICON: u32 = 4;

/// Name (takes the spare width), Size (numbers), Modified.
fn files() -> Table {
    Table::new(vec![
        Column::new(NAME, "Name", 200.0).min(80.0).flex(1.0),
        Column::new(SIZE, "Size", 90.0).align(Align::Right),
        Column::new(DATE, "Modified", 140.0),
    ])
}

fn widths(t: &Table) -> Vec<f32> {
    t.spans().iter().map(|s| s.w).collect()
}

const HEADER: Rect = Rect::new(20.0, 50.0, 600.0, HEADER_H);

#[test]
fn spare_width_goes_to_the_columns_that_ask_for_it_and_too_little_comes_from_them() {
    let mut t = files();
    // Exactly what the columns want.
    assert_eq!(t.layout(430.0), 430.0);
    assert_eq!(widths(&t), vec![200.0, 90.0, 140.0]);
    // More: the flexible column takes it all.
    assert_eq!(t.layout(600.0), 600.0);
    assert_eq!(widths(&t), vec![370.0, 90.0, 140.0]);
    assert_eq!(t.spans()[2], Span { x: 460.0, w: 140.0 });
    assert_eq!((t.width(), t.columns().len()), (600.0, 3));
    // Less: it gives, down to its minimum, and then the table is wider than the view.
    assert_eq!(t.layout(400.0), 400.0);
    assert_eq!(widths(&t), vec![170.0, 90.0, 140.0]);
    assert_eq!(t.layout(250.0), 310.0);
    assert_eq!(widths(&t), vec![80.0, 90.0, 140.0]);
    // Two that share, one to two; with no such column the spare width stays empty.
    let mut two = Table::new(vec![
        Column::new(1, "A", 100.0).flex(1.0),
        Column::new(2, "B", 100.0).flex(2.0),
        Column::new(3, "C", 100.0),
    ]);
    two.layout(600.0);
    assert_eq!(widths(&two), vec![200.0, 300.0, 100.0]);
    two.layout(240.0);
    assert_eq!(
        widths(&two),
        vec![80.0, 60.0, 100.0],
        "the larger share gives more"
    );
    two.layout(150.0);
    assert_eq!(widths(&two), vec![40.0, 40.0, 100.0]);
    let mut none = Table::new(vec![Column::new(1, "A", 100.0), Column::new(2, "B", 50.0)]);
    assert_eq!(none.layout(400.0), 150.0);
    // Edges are whole pixels and the columns tile, whatever the shares.
    let mut thirds = Table::new(vec![
        Column::new(1, "A", 10.0).min(10.0).flex(1.0),
        Column::new(2, "B", 10.0).min(10.0).flex(1.0),
        Column::new(3, "C", 10.0).min(10.0).flex(1.0),
    ]);
    thirds.layout(100.0);
    assert_eq!(widths(&thirds), vec![33.0, 34.0, 33.0]);
    for pair in thirds.spans().windows(2) {
        assert_eq!(pair[0].x + pair[0].w, pair[1].x);
    }
    // No columns, and numbers that are not numbers.
    let mut empty = Table::new(vec![]);
    assert_eq!((empty.layout(300.0), empty.width()), (0.0, 0.0));
    assert_eq!(empty.hit(HEADER, 30.0, 60.0), None);
    let mut odd = Table::new(vec![
        Column::new(1, "A", f32::NAN).min(-5.0).flex(f32::INFINITY),
        Column::new(2, "B", 50.0),
    ]);
    assert_eq!(odd.layout(f32::NAN), 50.0);
    assert_eq!(widths(&odd), vec![0.0, 50.0]);
}

#[test]
fn cells_follow_the_columns_and_the_sideways_scroll() {
    let mut t = files();
    t.layout(600.0);
    let row = Rect::new(20.0, 100.0, 600.0, 24.0);
    assert_eq!(t.cell(row, 0), Rect::new(20.0, 100.0, 370.0, 24.0));
    assert_eq!(t.cell(row, 2), Rect::new(480.0, 100.0, 140.0, 24.0));
    assert_eq!(t.cell(row, 9), Rect::new(620.0, 100.0, 0.0, 24.0));
    assert_eq!(t.column_at(row, 20.0), Some(0));
    assert_eq!(t.column_at(row, 389.9), Some(0));
    assert_eq!(t.column_at(row, 390.0), Some(1));
    assert_eq!(t.column_at(row, 619.9), Some(2));
    assert_eq!(t.column_at(row, 620.0), None);
    assert_eq!(t.column_at(row, 19.9), None);
    // Scrolled 100 px to the right: the row's left edge is 100 px further left.
    let scrolled = Rect { x: -80.0, ..row };
    assert_eq!(t.cell(scrolled, 1).x, 290.0);
    assert_eq!(t.column_at(scrolled, 300.0), Some(1));
    assert_eq!((t.index_of(DATE), t.index_of(99)), (Some(2), None));
}

#[test]
fn a_point_in_the_header_is_on_a_title_or_on_an_edge() {
    let mut t = files();
    t.layout(600.0);
    let y = HEADER.cy();
    // Name ends at 370 (390 on screen), Size at 460 (480), Modified at 600 (620).
    assert_eq!(t.hit(HEADER, 100.0, y), Some(HeaderHit::Title(0)));
    assert_eq!(t.hit(HEADER, 385.9, y), Some(HeaderHit::Title(0)));
    assert_eq!(t.hit(HEADER, 386.0, y), Some(HeaderHit::Edge(0)));
    assert_eq!(t.hit(HEADER, 394.0, y), Some(HeaderHit::Edge(0)));
    assert_eq!(t.hit(HEADER, 394.1, y), Some(HeaderHit::Title(1)));
    assert_eq!(t.hit(HEADER, 478.0, y), Some(HeaderHit::Edge(1)));
    // The last edge is reachable from outside the last column too.
    assert_eq!(t.hit(HEADER, 622.0, y), Some(HeaderHit::Edge(2)));
    assert_eq!(t.hit(HEADER, 625.0, y), None);
    assert_eq!(t.hit(HEADER, 100.0, HEADER.y - 0.1), None);
    assert_eq!(t.hit(HEADER, 100.0, HEADER.bottom()), None);
    // An edge that cannot be dragged is its title.
    let mut fixed = Table::new(vec![
        Column::new(ICON, "", 28.0).min(28.0).fixed().unsortable(),
        Column::new(NAME, "Name", 100.0),
    ]);
    fixed.layout(128.0);
    assert_eq!(fixed.hit(HEADER, 47.0, y), Some(HeaderHit::Title(0)));
    assert_eq!(fixed.hit(HEADER, 49.0, y), Some(HeaderHit::Title(1)));
    assert_eq!(fixed.press(HEADER, 47.0, y), Some(HeaderHit::Title(0)));
    assert_eq!(fixed.dragging(), None);
    // Two edges 6 px apart: the nearer one.
    let mut narrow = Table::new(vec![
        Column::new(1, "A", 100.0),
        Column::new(2, "B", 6.0).min(6.0),
    ]);
    narrow.layout(106.0);
    assert_eq!(narrow.hit(HEADER, 122.0, y), Some(HeaderHit::Edge(0)));
    assert_eq!(narrow.hit(HEADER, 124.0, y), Some(HeaderHit::Edge(1)));
}

#[test]
fn dragging_an_edge_resizes_its_column_and_stops_at_the_minimum() {
    let mut t = files();
    t.layout(600.0);
    let y = HEADER.cy();
    assert!(!t.drag(300.0), "no edge in hand");
    assert!(!t.release());
    // The edge of Size, at 480 on screen.
    assert_eq!(t.press(HEADER, 479.0, y), Some(HeaderHit::Edge(1)));
    assert_eq!(t.dragging(), Some(1));
    // Wherever the pointer goes, it is still that edge.
    assert_eq!(t.hit(HEADER, 5.0, 900.0), Some(HeaderHit::Edge(1)));
    assert!(t.drag(509.0));
    assert_eq!(
        widths(&t),
        vec![340.0, 120.0, 140.0],
        "Name gives what Size takes"
    );
    assert!(!t.drag(509.0), "no change, no redraw");
    // A pointer at no place moves nothing, also away from the minimum.
    assert!(!t.drag(f32::NAN));
    assert!(!t.drag(f32::INFINITY));
    assert_eq!(widths(&t), vec![340.0, 120.0, 140.0]);
    // Far to the left: its minimum of 40, and Name takes the rest.
    assert!(t.drag(100.0));
    assert_eq!(widths(&t), vec![420.0, 40.0, 140.0]);
    assert!(!t.drag(f32::NAN));
    assert!(t.release());
    assert_eq!((t.dragging(), t.release()), (None, false));
    assert_eq!(t.hit(HEADER, 5.0, 900.0), None);

    // The edge of the flexible column itself: from then on it is as wide as it was made,
    // and with no other flexible column the spare width is empty.
    assert_eq!(t.press(HEADER, 440.0, y), Some(HeaderHit::Edge(0)));
    assert!(t.drag(340.0));
    t.release();
    assert_eq!(widths(&t), vec![320.0, 40.0, 140.0]);
    assert_eq!(t.columns()[0].flex, 0.0);
    assert_eq!(t.layout(900.0), 500.0);
    // A double click on an edge: the caller measured 73.4 px of content.
    t.set_width(1, 73.4);
    assert_eq!(widths(&t), vec![320.0, 73.0, 140.0]);
    t.set_width(1, 3.0);
    assert_eq!(widths(&t)[1], 40.0);
    t.set_width(9, 50.0);
    t.set_width(1, f32::NAN);
    assert_eq!(widths(&t)[1], 40.0);
}

#[test]
fn a_click_on_a_title_sorts_by_it_and_a_second_turns_it_round() {
    let mut t = Table::new(vec![
        Column::new(ICON, "", 28.0).unsortable(),
        Column::new(NAME, "Name", 200.0),
        Column::new(SIZE, "Size", 90.0),
    ]);
    assert_eq!(t.sort(), None);
    let asc = Sort {
        column: NAME,
        descending: false,
    };
    assert_eq!(t.toggle_sort(1), Some(asc));
    assert_eq!(
        t.toggle_sort(1),
        Some(Sort {
            descending: true,
            ..asc
        })
    );
    assert_eq!(t.toggle_sort(1), Some(asc));
    // Another column starts ascending, whichever way the last one was.
    t.toggle_sort(1);
    assert_eq!(
        t.toggle_sort(2),
        Some(Sort {
            column: SIZE,
            descending: false
        })
    );
    // A column that cannot be sorted by, or is not there: nothing changes.
    assert_eq!(t.toggle_sort(0), None);
    assert_eq!(t.toggle_sort(7), None);
    assert_eq!(t.sort().map(|s| s.column), Some(SIZE));
    t.set_sort(Some(Sort {
        column: 99,
        descending: true,
    }));
    assert_eq!(t.sort(), None);
    t.set_sort(Some(asc));
    assert_eq!(t.sort(), Some(asc));
}

#[test]
fn widths_and_sort_go_through_one_settings_line() {
    let mut t = files();
    t.layout(600.0);
    assert_eq!(t.to_setting(), "1:200,2:90,3:140");
    t.press(HEADER, 479.0, HEADER.cy());
    t.drag(509.0);
    t.release();
    t.toggle_sort(1);
    t.toggle_sort(1);
    let line = t.to_setting();
    // The widths saved are the columns' own; Name, which gives and takes, is laid out from
    // its 370.
    assert_eq!(line, "1:370,2:120,3:140;sort=2:desc");
    // Into a fresh table: the same columns, the same sort.
    let mut back = files();
    back.layout(600.0);
    back.apply_setting(&line);
    assert_eq!(widths(&back), widths(&t));
    assert_eq!(back.sort(), t.sort());
    assert_eq!(back.to_setting(), line);
    // Through the settings file's own writer and reader.
    let mut w = mdshared_app::settings::Writer::new("files");
    w.line("columns", &line);
    let text = w.finish();
    let (_, value) = mdshared_app::settings::pairs(&text)
        .find(|(k, _)| k.ends_with("columns"))
        .unwrap();
    assert_eq!(value, line);
}

#[test]
fn a_damaged_settings_line_changes_only_what_it_says_clearly() {
    let fresh = || {
        let mut t = files();
        t.layout(430.0);
        t
    };
    for junk in [
        "",
        ";",
        ",,,",
        "sort=",
        "1",
        "1:",
        ":200",
        "x:200",
        "1:wide",
        "1:NaN,2:inf",
        "99:500",
        "1:200:300",
        ";sort=99:desc",
        ";sort=x",
        ";;sort",
        "\u{0}\u{ffff}:\n",
    ] {
        let mut t = fresh();
        t.apply_setting(junk);
        assert_eq!(widths(&t), vec![200.0, 90.0, 140.0], "{junk:?}");
        assert_eq!(t.sort(), None, "{junk:?}");
    }
    let mut t = fresh();
    // One good part among bad ones; a width below the minimum; spaces; a sort with no way.
    t.apply_setting("7:1, 2 : 10 ,1:1e9,3:150.6;sort= 3 ");
    assert_eq!(t.columns()[1].width, 40.0);
    assert_eq!(t.columns()[0].width, 100_000.0);
    assert_eq!(t.columns()[2].width, 151.0);
    assert_eq!(
        t.sort(),
        Some(Sort {
            column: DATE,
            descending: false
        })
    );
    // No sort part: the sort stays. A sort by a column that cannot be sorted by: none.
    t.apply_setting("3:140");
    assert!(t.sort().is_some());
    let mut icons = Table::new(vec![Column::new(ICON, "", 28.0).unsortable()]);
    icons.apply_setting("4:28;sort=4:asc");
    assert_eq!(icons.sort(), None);
}

fn shot(pal: &Palette, t: &Table, hot: Option<HeaderHit>, pressed: bool) -> Bitmap {
    let mut bmp = Bitmap::new(660, 100);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 660.0, 100.0), pal.page);
        draw_header(&mut p, pal, t, HEADER, hot, pressed);
    }
    bmp
}

fn at(bmp: &Bitmap, x: f32, y: f32) -> [u8; 3] {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// How many pixels of the rectangle are not `c`.
fn ink(bmp: &Bitmap, r: Rect, c: [u8; 3]) -> usize {
    let mut n = 0;
    for y in r.y as usize..r.bottom() as usize {
        for x in r.x as usize..r.right() as usize {
            n += usize::from(at(bmp, x as f32, y as f32) != c);
        }
    }
    n
}

#[test]
fn the_header_draws_its_bar_titles_edges_and_the_sort_mark() {
    for pal in [&LIGHT, &DARK] {
        let mut t = files();
        t.layout(600.0);
        let plain = shot(pal, &t, None, false);
        // The bar, the line under it, and nothing outside the header.
        assert_eq!(at(&plain, 200.0, 53.0), pal.bar);
        assert_eq!(at(&plain, 200.0, 79.0), pal.line);
        assert_eq!(at(&plain, 200.0, 49.0), pal.page);
        assert_eq!(at(&plain, 200.0, 80.0), pal.page);
        assert_eq!(at(&plain, 19.0, 60.0), pal.page);
        // A hairline at each column's right edge, clear of the top.
        for edge in [389.0, 479.0, 619.0] {
            assert_eq!(at(&plain, edge, 65.0), pal.line, "edge at {edge}");
            assert_eq!(at(&plain, edge, 52.0), pal.bar);
        }
        // Titles: Name at the left of its column, Size at the right of its own.
        let name = t.cell(HEADER, 0);
        let size = t.cell(HEADER, 1);
        let left_half = |c: Rect| Rect::new(c.x + 2.0, c.y + 4.0, c.w / 2.0 - 4.0, c.h - 8.0);
        let right_half = |c: Rect| Rect::new(c.cx() + 2.0, c.y + 4.0, c.w / 2.0 - 6.0, c.h - 8.0);
        assert!(ink(&plain, left_half(name), pal.bar) > 20);
        assert_eq!(ink(&plain, right_half(name), pal.bar), 0);
        assert!(ink(&plain, right_half(size), pal.bar) > 20);
        assert_eq!(ink(&plain, left_half(size), pal.bar), 0);

        // Sorted by Name: a mark after the title, another one when turned round, and the
        // other columns as they were.
        t.toggle_sort(0);
        let asc = shot(pal, &t, None, false);
        t.toggle_sort(0);
        let desc = shot(pal, &t, None, false);
        assert!(asc.pixels != plain.pixels && desc.pixels != asc.pixels);
        for y in 50..80 {
            for x in 391..640 {
                let (x, y) = (x as f32, y as f32);
                assert_eq!(at(&asc, x, y), at(&plain, x, y));
                assert_eq!(at(&desc, x, y), at(&plain, x, y));
            }
        }
        // A title under the pointer is filled, darker while pressed; an edge is the accent
        // over the header's whole height.
        let hover = shot(pal, &t, Some(HeaderHit::Title(1)), false);
        let press = shot(pal, &t, Some(HeaderHit::Title(1)), true);
        let quiet = at(&hover, 420.0, 53.0);
        assert!(quiet != pal.bar && at(&press, 420.0, 53.0) != quiet);
        assert_eq!(at(&hover, 300.0, 53.0), pal.bar);
        let edge = shot(pal, &t, Some(HeaderHit::Edge(1)), false);
        for y in [50.0, 65.0, 78.0] {
            assert_eq!(at(&edge, 479.0, y), pal.accent);
        }
        assert_eq!(at(&edge, 389.0, 65.0), pal.line);
    }
    // A column that cannot be sorted by shows no hover.
    let mut icons = Table::new(vec![Column::new(ICON, "", 28.0).unsortable().fixed()]);
    icons.layout(28.0);
    let a = shot(&LIGHT, &icons, None, false);
    let b = shot(&LIGHT, &icons, Some(HeaderHit::Title(0)), true);
    assert!(a.pixels == b.pixels);
}

#[test]
fn cell_text_sits_by_its_alignment_and_stays_inside_the_cell() {
    let cell = Rect::new(100.0, 20.0, 200.0, 30.0);
    let draw = |align: Align, text: &str| {
        let mut bmp = Bitmap::new(400, 70);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.fill(Rect::new(0.0, 0.0, 400.0, 70.0), [255, 255, 255]);
            draw_cell_text(&mut p, cell, align, text, [0, 0, 0]);
        }
        let white = [255, 255, 255];
        let xs: Vec<usize> = (0..400)
            .filter(|&x| (0..70).any(|y| at(&bmp, x as f32, y as f32) != white))
            .collect();
        (*xs.first().unwrap() as f32, *xs.last().unwrap() as f32)
    };
    let (l0, l1) = draw(Align::Left, "12.3 MB");
    let (c0, c1) = draw(Align::Center, "12.3 MB");
    let (r0, r1) = draw(Align::Right, "12.3 MB");
    assert!((l0 - 110.0).abs() <= 2.0, "{l0}");
    assert!((r1 - 290.0).abs() <= 2.0, "{r1}");
    assert!(((c0 + c1) / 2.0 - 200.0).abs() <= 2.0, "{c0}..{c1}");
    assert!(l1 < r1 && l0 < c0 && c0 < r0);
    // Too long: elided, and still inside the padding.
    let long = "a very long file name that cannot possibly fit in two hundred pixels.flac";
    for align in [Align::Left, Align::Center, Align::Right] {
        let (x0, x1) = draw(align, long);
        assert!(x0 >= 108.0 && x1 <= 292.0, "{align:?}: {x0}..{x1}");
    }
    // No room at all: nothing drawn, nothing panics.
    let mut bmp = Bitmap::new(50, 50);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    draw_cell_text(
        &mut p,
        Rect::new(5.0, 5.0, 12.0, 20.0),
        Align::Right,
        "x",
        [9, 9, 9],
    );
    assert!(bmp.pixels.iter().all(|&b| b == 0));
}

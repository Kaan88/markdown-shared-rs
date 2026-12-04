//! [`HeaderStyle::skip_untitled_edges`]: no hairline after the tick and icon columns.
//! `cargo test -p mdshared-ui table::skip_untitled_tests`.

use super::*;
use crate::gfx::{Gfx, Rgb};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const HEADER: Rect = Rect::new(0.0, 0.0, 300.0, HEADER_H);

fn table() -> Table {
    let mut t = Table::new(vec![
        check_column(0),
        Column::new(1, "Name", 120.0).flex(1.0),
        Column::new(2, "", 40.0),
        Column::new(3, "Size", 90.0),
    ]);
    t.layout(300.0);
    t
}

fn render(
    pal: &Palette,
    scale: f32,
    style: HeaderStyle,
    hot: Option<HeaderHit>,
    full: bool,
) -> Bitmap {
    let style = if full {
        style.edges(HeaderEdges::Full)
    } else {
        style
    };
    let t = table();
    let mut bmp = Bitmap::new((300.0 * scale) as u32, (HEADER_H * scale) as u32);
    let mut gfx = Gfx::new();
    draw_header_styled(
        &mut Painter::new(&mut bmp, &mut gfx, scale),
        pal,
        &t,
        HEADER,
        hot,
        false,
        style,
    );
    bmp
}

fn at(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let i = 4 * (y * bmp.width as usize + x);
    [bmp.pixels[i + 2], bmp.pixels[i + 1], bmp.pixels[i]]
}

#[test]
fn an_untitled_columns_edge_is_the_bar_and_titled_columns_edges_are_the_line() {
    let t = table();
    for pal in [LIGHT, DARK] {
        for full in [false, true] {
            let bmp = render(
                &pal,
                1.0,
                HeaderStyle::new().skip_untitled_edges(true),
                None,
                full,
            );
            let y = (HEADER_H / 2.0) as usize;
            let edge = |k: usize| t.cell(HEADER, k).right() as usize - 1;
            assert_eq!(at(&bmp, edge(0), y), pal.bar, "after the tick column");
            assert_eq!(at(&bmp, edge(2), y), pal.bar, "after the untitled column");
            assert_eq!(at(&bmp, edge(1), y), pal.line, "after Name");
            assert_eq!(at(&bmp, edge(3), y), pal.line, "after Size");
        }
    }
}

#[test]
fn it_holds_at_a_scale_of_one_and_a_half() {
    let t = table();
    let bmp = render(
        &LIGHT,
        1.5,
        HeaderStyle::new().skip_untitled_edges(true),
        None,
        true,
    );
    let y = (HEADER_H * 1.5 / 2.0) as usize;
    let edge = |k: usize| (t.cell(HEADER, k).right() * 1.5).round() as usize - 1;
    assert_eq!(at(&bmp, edge(0), y), LIGHT.bar);
    assert_eq!(at(&bmp, edge(1), y), LIGHT.line);
}

#[test]
fn a_hot_edge_after_an_untitled_column_is_still_the_accent() {
    let t = table();
    let hot = Some(HeaderHit::Edge(2));
    let bmp = render(
        &LIGHT,
        1.0,
        HeaderStyle::new().skip_untitled_edges(true),
        hot,
        false,
    );
    let x = t.cell(HEADER, 2).right() as usize - 1;
    assert_eq!(at(&bmp, x, 15), LIGHT.accent);
}

#[test]
fn the_default_style_and_draw_header_are_unchanged() {
    for pal in [LIGHT, DARK] {
        for full in [false, true] {
            let default = render(&pal, 1.0, HeaderStyle::new(), None, full);
            let off = render(
                &pal,
                1.0,
                HeaderStyle::new().skip_untitled_edges(false),
                None,
                full,
            );
            assert_eq!(default.pixels, off.pixels);
            // With it off the untitled column has its hairline, as before.
            let t = table();
            assert_eq!(
                at(&default, t.cell(HEADER, 0).right() as usize - 1, 15),
                pal.line
            );
        }
        let t = table();
        let mut a = Bitmap::new(300, 30);
        let mut gfx = Gfx::new();
        draw_header(
            &mut Painter::new(&mut a, &mut gfx, 1.0),
            &pal,
            &t,
            HEADER,
            None,
            false,
        );
        assert_eq!(
            a.pixels,
            render(&pal, 1.0, HeaderStyle::new(), None, false).pixels
        );
    }
}

#[test]
fn only_the_hairline_changes_when_it_is_turned_on() {
    let t = table();
    let off = render(&LIGHT, 1.0, HeaderStyle::new(), None, true);
    let on = render(
        &LIGHT,
        1.0,
        HeaderStyle::new().skip_untitled_edges(true),
        None,
        true,
    );
    let gone: Vec<usize> = [0, 2]
        .into_iter()
        .map(|k| t.cell(HEADER, k).right() as usize - 1)
        .collect();
    for y in 0..30 {
        for x in 0..300 {
            if !gone.contains(&x) {
                assert_eq!(at(&off, x, y), at(&on, x, y), "{x},{y}");
            }
        }
    }
}

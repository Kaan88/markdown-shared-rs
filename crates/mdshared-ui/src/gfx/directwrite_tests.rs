//! TS6: DirectWrite's glyphs change pixels only. Every position, line, width, caret stop and
//! terminal cell is the same with the painter's DirectWrite switch on and off, and the ink of
//! each line or cell sits where it sat. Off Windows the switch stays off and these compare the
//! toolkit's drawing with itself.

use super::*;
use crate::theme::LIGHT;

const TEXT: &str = "Settings il1|O0 — the quick brown fox jumps over the lazy dog, 0123456789. \
    Ünïcödé façade (Wg) and a second sentence that wraps onto further lines.";

fn gfx(directwrite: bool) -> Gfx {
    let mut gfx = Gfx::new();
    gfx.set_directwrite(directwrite);
    assert_eq!(gfx.directwrite(), directwrite && cfg!(windows));
    gfx
}

/// The device columns `[first, last]` and the coverage-weighted centre row of the pixels in
/// rows `y0..y1` that differ from `ground`, or `None` for none.
fn ink(
    bmp: &Bitmap,
    (x0, y0, x1, y1): (i32, i32, i32, i32),
    ground: Rgb,
) -> Option<(i32, i32, f32)> {
    let (mut first, mut last) = (i32::MAX, i32::MIN);
    let (mut sum, mut sy) = (0.0f64, 0.0f64);
    for y in y0.max(0)..y1.min(bmp.height as i32) {
        for x in x0.max(0)..x1.min(bmp.width as i32) {
            let o = (y as usize * bmp.width as usize + x as usize) * 4;
            let d: i32 = (0..3)
                .map(|c| (i32::from(bmp.pixels[o + c]) - i32::from(ground[2 - c])).abs())
                .sum();
            if d > 24 {
                first = first.min(x);
                last = last.max(x);
            }
            sum += f64::from(d);
            sy += f64::from(d) * (f64::from(y) + 0.5);
        }
    }
    (first <= last).then(|| (first, last, (sy / sum) as f32))
}

#[test]
fn a_paragraph_lays_out_and_measures_the_same_with_directwrite_on_and_off() {
    for scale in [1.0, 1.25, 1.5] {
        let (mut on, mut off) = (gfx(true), gfx(false));
        let mut bmps = Vec::new();
        let mut all_lines = Vec::new();
        for g in [&mut on, &mut off] {
            let mut bmp = Bitmap::new((330.0 * scale) as u32, (200.0 * scale) as u32);
            let mut p = Painter::new(&mut bmp, g, scale);
            p.fill(Rect::new(0.0, 0.0, 330.0, 200.0), LIGHT.page);
            let h = p.paragraph(Face::Ui, 15.0, 10.0, 10.0, 300.0, TEXT, LIGHT.text);
            let lines = p.paragraph_lines(Face::Ui, 15.0, 300.0, TEXT, LIGHT.text);
            let measured = (
                h,
                p.paragraph_height(Face::Ui, 15.0, 300.0, TEXT),
                p.measure(Face::Ui, 13.0, "Show hidden files"),
                p.measure(Face::Semibold, 13.5, "Open recent…"),
                p.caret_stops(Face::Ui, 13.0, "il1|O0 Wg"),
                p.elide(Face::Ui, 13.0, TEXT, 120.0),
            );
            let w = p.text(
                Face::Mono,
                13.0,
                10.0,
                180.0,
                "fn main() { x != 0 }",
                LIGHT.text,
                300.0,
            );
            all_lines.push((lines, measured, w));
            bmps.push(bmp);
        }
        assert_eq!(all_lines[0], all_lines[1], "at {scale}");
        let lines = &all_lines[0].0;
        assert!(lines.len() >= 3);
        // Each line's ink spans the same columns within a pixel and centres on the same row.
        for line in lines {
            let y0 = ((10.0 + line.y) * scale).round() as i32;
            let y1 = ((10.0 + line.y + line.height) * scale).round() as i32;
            let band = (0, y0, bmps[0].width as i32, y1);
            let (a, b) = (
                ink(&bmps[0], band, LIGHT.page).unwrap(),
                ink(&bmps[1], band, LIGHT.page).unwrap(),
            );
            assert!(
                (a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1 && (a.2 - b.2).abs() < 0.75,
                "line {:?} at {scale}: {a:?} with DirectWrite, {b:?} without",
                line.range
            );
        }
    }
}

#[cfg(feature = "term")]
#[test]
fn a_terminal_grid_is_the_same_grid_with_directwrite_on_and_off() {
    use crate::termview::{CellFont, Scheme, View, draw_screen};
    use crate::theme::DARK;
    use mdshared_term::Screen;
    const LINES: [&str; 4] = [
        "┌─ cargo ──────┐",
        "│ il1|O0 0123 │",
        "└──────────────┘",
        "$ ls ~/il1|O0 &&",
    ];
    for scale in [1.0, 1.25, 1.5] {
        let mut out = Vec::new();
        for on in [true, false] {
            let mut font = CellFont::new();
            font.set_directwrite(on);
            assert_eq!(font.directwrite(), on && cfg!(windows));
            let metrics = font.metrics(13.0, scale);
            let mut g = gfx(on);
            let mut bmp = Bitmap::new((200.0 * scale) as u32, (100.0 * scale) as u32);
            let area = Rect::new(0.0, 0.0, 200.0, 100.0);
            let scheme = Scheme::from_palette(&DARK);
            let (cols, rows) = metrics.grid_size(area);
            let mut screen = Screen::new(cols, rows, 0);
            screen.feed(LINES.join("\r\n").as_bytes());
            let mut p = Painter::new(&mut bmp, &mut g, scale);
            let view = View::new().cursor_shown(false).focused(false);
            draw_screen(
                &mut p, &mut font, &scheme, &metrics, area, &screen, None, view,
            );
            out.push((metrics, bmp, scheme.background));
        }
        let (on, off) = (&out[0], &out[1]);
        assert_eq!(on.0, off.0, "the cells at {scale}");
        let (cw, ch) = on.0.cell_device();
        for (row, line) in LINES.iter().enumerate() {
            for (col, c) in line.chars().enumerate() {
                let cell = (
                    col as i32 * cw,
                    row as i32 * ch,
                    (col as i32 + 1) * cw,
                    (row as i32 + 1) * ch,
                );
                let (a, b) = (ink(&on.1, cell, on.2), ink(&off.1, cell, off.2));
                if crate::termview::is_box_char(c) {
                    // Box drawing is the grid's own shapes: the same pixels.
                    for y in cell.1..cell.3 {
                        let o = ((y as u32 * on.1.width + cell.0 as u32) * 4) as usize;
                        let n = (cw * 4) as usize;
                        assert_eq!(on.1.pixels[o..o + n], off.1.pixels[o..o + n], "{c:?}");
                    }
                    continue;
                }
                match (a, b) {
                    (None, None) => assert_eq!(c, ' '),
                    (Some(a), Some(b)) => assert!(
                        (a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1 && (a.2 - b.2).abs() < 1.0,
                        "{c:?} at {row},{col}, {scale}: {a:?} with DirectWrite, {b:?} without"
                    ),
                    _ => panic!("{c:?} at {row},{col}: ink {a:?} against {b:?}"),
                }
            }
        }
    }
}

//! Acceptance 1, the look of the header's box: [`draw_header_check`] by pixels.
//! `cargo test -p mdshared-ui table::header_check_tests`.

use super::*;
use crate::check::{self, Tick};
use crate::controls::checkbox::State;
use crate::gfx::{Gfx, Rgb};
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const CELL: Rect = Rect::new(4.0, 4.0, 38.0, 30.0);

fn drawn(pal: &Palette, scale: f32, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new((60.0 * scale) as u32, (44.0 * scale) as u32);
    let mut gfx = Gfx::new();
    bmp.clear(pal.bar);
    draw(&mut Painter::new(&mut bmp, &mut gfx, scale));
    bmp
}

fn at(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let i = 4 * (y * bmp.width as usize + x);
    [bmp.pixels[i + 2], bmp.pixels[i + 1], bmp.pixels[i]]
}

#[test]
fn the_header_box_of_checked_and_unchecked_is_draw_check_pixel_for_pixel() {
    for pal in [LIGHT, DARK, HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK] {
        for scale in [1.0, 1.5] {
            for tick in [
                Tick::new(false),
                Tick::disabled(false),
                Tick::new(false).with_focus(),
            ] {
                for (state, on) in [(State::Checked, true), (State::Unchecked, false)] {
                    let header = drawn(&pal, scale, |p| {
                        draw_header_check(p, &pal, CELL, state, tick)
                    });
                    let plain = drawn(&pal, scale, |p| {
                        draw_check(p, &pal, CELL, Tick { on, ..tick })
                    });
                    assert_eq!(header.pixels, plain.pixels);
                }
            }
        }
    }
}

#[test]
fn the_mixed_header_box_is_the_state_drawing_at_the_box_of_the_cell() {
    for pal in [LIGHT, DARK, HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK] {
        let tick = Tick::new(false).with_focus();
        let header = drawn(&pal, 1.0, |p| {
            draw_header_check(p, &pal, CELL, State::Mixed, tick)
        });
        let direct = drawn(&pal, 1.0, |p| {
            check::draw_tick_mixed(p, &pal, check_box(CELL), tick)
        });
        assert_eq!(header.pixels, direct.pixels);
        // The three states show three different boxes.
        let looks: Vec<Vec<u8>> = [State::Unchecked, State::Mixed, State::Checked]
            .into_iter()
            .map(|s| {
                drawn(&pal, 1.0, |p| {
                    draw_header_check(p, &pal, CELL, s, Tick::new(false))
                })
                .pixels
            })
            .collect();
        assert!(looks[0] != looks[1] && looks[1] != looks[2] && looks[0] != looks[2]);
        // The mixed box's bar is on_accent across the box's middle rows.
        let b = check_box(CELL);
        assert_eq!(
            at(
                &drawn(&pal, 1.0, |p| draw_header_check(
                    p,
                    &pal,
                    CELL,
                    State::Mixed,
                    Tick::new(false)
                )),
                b.cx() as usize,
                b.cy() as usize
            ),
            pal.on_accent
        );
    }
}

#[test]
fn the_header_box_draws_over_a_styled_header_without_touching_the_rest_of_it() {
    let mut t = Table::new(vec![
        check_column(0),
        Column::new(1, "Name", 120.0).flex(1.0),
    ]);
    t.layout(300.0);
    let header = Rect::new(0.0, 0.0, 300.0, HEADER_H);
    let style = HeaderStyle::new().skip_untitled_edges(true);
    for pal in [LIGHT, DARK, HIGH_CONTRAST_DARK] {
        let render = |tick: Option<State>| {
            let mut bmp = Bitmap::new(300, 30);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            draw_header_styled(&mut p, &pal, &t, header, None, false, style);
            if let Some(s) = tick {
                draw_header_check(&mut p, &pal, t.cell(header, 0), s, Tick::new(false));
            }
            bmp
        };
        let bare = render(None);
        let with = render(Some(State::Mixed));
        let cell = t.cell(header, 0);
        for y in 0..30 {
            for x in 0..300 {
                if !cell.contains(x as f32, y as f32) {
                    assert_eq!(
                        at(&bare, x, y),
                        at(&with, x, y),
                        "outside the cell at {x},{y}"
                    );
                }
            }
        }
        assert_ne!(bare.pixels, with.pixels);
    }
}

#[test]
fn nonsense_cells_draw_no_header_box() {
    let pal = LIGHT;
    let blank = drawn(&pal, 1.0, |_| {});
    for cell in [
        Rect::new(f32::NAN, 0.0, 38.0, 30.0),
        Rect::new(0.0, 0.0, 0.0, 30.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 30.0),
        Rect::new(0.0, 0.0, -38.0, 30.0),
    ] {
        for s in [State::Unchecked, State::Checked, State::Mixed] {
            let bmp = drawn(&pal, 1.0, |p| {
                draw_header_check(p, &pal, cell, s, Tick::new(false))
            });
            assert_eq!(bmp.pixels, blank.pixels);
        }
    }
}

/// The sheet: the header of a Programs-like table (a 38 px tick column, Name sorted with a
/// chevron, Size, Installed) over `bar`, with the tick off, mixed and on across, and at rest,
/// hovered and with the keyboard on it down, in light, dark and both high-contrast palettes, at
/// scale 1 and 1.5. The hover fill is the one a title takes (the caller draws it for the tick's
/// cell). Writes `target/specimen/tk7-header-tick.png` and `tk7-header-tick-150.png`. Run with
/// `cargo test -p mdshared-ui table_header_tick_sheet -- --ignored`.
#[test]
#[ignore]
fn table_header_tick_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    let (cw, ch, gap) = (330.0_f32, HEADER_H, 12.0_f32);
    let palettes = [LIGHT, DARK, HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK];
    let block = 3.0 * (ch + gap) + gap;
    let (w, h) = (3.0 * (cw + gap) + gap, palettes.len() as f32 * block);
    let mut t = Table::new(vec![
        Column {
            width: 38.0,
            min: 38.0,
            ..check_column(0)
        },
        Column::new(1, "Name", 100.0).flex(1.0),
        Column::new(2, "Size", 60.0).align(Align::Right),
        Column::new(3, "Installed", 80.0),
    ]);
    t.layout(cw - 12.0);
    t.set_sort(Some(Sort {
        column: 1,
        descending: false,
    }));
    let style = HeaderStyle::new()
        .edges(HeaderEdges::Full)
        .sort_mark(SortMark::Chevron)
        .skip_untitled_edges(true);
    for (scale, file) in [
        (1.0, "tk7-header-tick.png"),
        (1.5, "tk7-header-tick-150.png"),
    ] {
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (n, pal) in palettes.iter().enumerate() {
            let oy = n as f32 * block;
            p.fill(Rect::new(0.0, oy, w, block), pal.page);
            for (col, state) in [State::Unchecked, State::Mixed, State::Checked]
                .into_iter()
                .enumerate()
            {
                for (row, look) in ["rest", "hover", "focus"].into_iter().enumerate() {
                    let header = Rect::new(
                        gap + col as f32 * (cw + gap),
                        oy + gap + row as f32 * (ch + gap),
                        cw,
                        ch,
                    );
                    draw_header_styled(&mut p, pal, &t, header, None, false, style);
                    let cell = t.cell(header, 0);
                    if look == "hover" {
                        p.fill(cell, crate::gfx::mix(pal.bar, pal.text, 0.08));
                    }
                    let tick = if look == "focus" {
                        Tick::new(false).with_focus()
                    } else {
                        Tick::new(false)
                    };
                    draw_header_check(&mut p, pal, cell, state, tick);
                }
            }
        }
        bmp.write_png(&out.join(file)).unwrap();
    }
}

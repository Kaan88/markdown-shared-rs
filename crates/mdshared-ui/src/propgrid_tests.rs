//! Tests of the label and value grid. The sheet is `cargo test -p mdshared-ui propgrid_sheet --
//! --ignored`, which writes `target/specimen/propgrid.png` and `propgrid-150.png`.

use super::*;
use crate::controls::icon_button::IconButton;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const CTRL: Mods = Mods {
    ctrl: true,
    shift: false,
    alt: false,
    control: false,
};

fn sample() -> PropGrid {
    let mut g = PropGrid::new();
    g.heading("File");
    g.row("Name", "notes.md");
    g.row(
        "Location",
        "C:\\Users\\someone\\Documents\\a very long folder name\\notes",
    );
    g.heading("Dates");
    g.row("Modified", "2026-11-30 10:12");
    g
}

fn plain_layout(g: &PropGrid, width: f32) -> Layout {
    let widths = [0.0, 40.0, 60.0, 0.0, 55.0];
    g.layout(10.0, 20.0, width, &widths, 18.0, |i, _| {
        if i == 2 { 54.0 } else { 18.0 }
    })
}

#[test]
fn the_label_column_is_the_widest_label_and_headings_do_not_count() {
    let g = sample();
    let l = g.layout(
        0.0,
        0.0,
        400.0,
        &[500.0, 40.0, 60.0, 900.0, 55.0],
        18.0,
        |_, _| 18.0,
    );
    // The headings' widths (500 and 900) are ignored, but 400 * 0.45 = 180 caps nothing here.
    assert_eq!(l.label_w, 60.0);
    for i in [1, 2, 4] {
        let p = l.place(i).unwrap();
        assert_eq!(p.label.x, 0.0);
        assert_eq!(p.value.x, 60.0 + COLUMN_GAP, "row {i}");
        assert_eq!(p.value.right(), 400.0);
    }
}

#[test]
fn a_very_wide_label_is_capped_at_its_share_of_the_width() {
    let mut g = PropGrid::new();
    g.row("x", "y");
    let l = g.layout(0.0, 0.0, 200.0, &[1000.0], 18.0, |_, _| 18.0);
    assert_eq!(l.label_w, (200.0 * MAX_LABEL_SHARE).ceil());
}

#[test]
fn rows_stack_with_gaps_and_a_wrapped_value_makes_its_row_taller() {
    let g = sample();
    let l = plain_layout(&g, 300.0);
    // Computed a second way: heading, gap, row, gap, the tall row, gap, heading gap, heading...
    let mut y = 20.0;
    let mut want = Vec::new();
    want.push(y); // heading
    y += 18.0 + HEADING_GAP;
    want.push(y); // Name
    y += 18.0 + ROW_GAP;
    want.push(y); // Location, 54 tall
    y += 54.0 + ROW_GAP;
    y += HEADING_GAP - ROW_GAP;
    want.push(y); // heading
    y += 18.0 + HEADING_GAP;
    want.push(y); // Modified
    let got: Vec<f32> = l.places.iter().map(|p| p.row.y).collect();
    assert_eq!(got, want);
    assert_eq!(l.place(2).unwrap().row.h, 54.0);
    assert_eq!(l.height, y + 18.0 - 20.0);
}

#[test]
fn ellipsized_values_are_one_line_and_never_ask_for_a_height() {
    let g = sample().with_overflow(Overflow::Ellipsis);
    let l = g.layout(0.0, 0.0, 300.0, &[], 18.0, |_, _| {
        panic!("asked for a height")
    });
    assert!(l.places.iter().all(|p| p.row.h == 18.0));
}

#[test]
fn nonsense_sizes_give_empty_cells_and_no_panic() {
    let g = sample();
    for w in [0.0, -5.0, f32::NAN, f32::INFINITY] {
        let l = g.layout(
            f32::NAN,
            f32::NEG_INFINITY,
            w,
            &[f32::NAN, -3.0],
            f32::NAN,
            |_, _| f32::NAN,
        );
        assert_eq!(l.places.len(), g.len());
        for p in &l.places {
            assert!(p.row.x.is_finite() && p.row.y.is_finite() && p.row.w >= 0.0);
        }
        assert_eq!(l.hit(f32::NAN, 0.0), None);
    }
    let empty = PropGrid::new().layout(0.0, 0.0, 100.0, &[], 18.0, |_, _| 18.0);
    assert_eq!(empty.height, 0.0);
    assert!(PropGrid::new().is_empty());
}

#[test]
fn a_hit_finds_the_row_band_and_misses_the_gaps() {
    let g = sample();
    let l = plain_layout(&g, 300.0);
    let name = l.place(1).unwrap().row;
    assert_eq!(l.hit(name.x + 1.0, name.cy()), Some(1));
    assert_eq!(l.hit(name.right() - 1.0, name.cy()), Some(1));
    assert_eq!(l.hit(name.x + 1.0, name.bottom() + ROW_GAP / 2.0), None);
    assert_eq!(l.hit(name.x + 1.0, 0.0), None);
    assert_eq!(l.hit(name.x + 1.0, l.place(0).unwrap().row.cy()), Some(0));
}

#[test]
fn accessors_answer_for_rows_headings_and_indices_past_the_end() {
    let mut g = sample();
    assert!(g.is_heading(0) && !g.is_heading(1) && !g.is_heading(99));
    assert_eq!(g.label(1), "Name");
    assert_eq!(g.value(1), "notes.md");
    assert_eq!(g.value(0), "");
    assert_eq!(g.label(99), "");
    g.set_value(1, "other.md");
    g.set_value(0, "ignored");
    g.set_value(99, "ignored");
    assert_eq!(g.value(1), "other.md");
    assert_eq!(g.value(0), "");
    assert!(g.text(0).is_none() && g.text(1).is_some());
    assert_eq!(g.overflow(), Overflow::Wrap);
}

#[test]
fn a_press_on_a_label_selects_its_whole_value_and_ctrl_c_copies_it() {
    let mut g = sample();
    let l = plain_layout(&g, 300.0);
    let label = l.place(1).unwrap().label;
    assert!(g.press(&l, &[], label.x + 1.0, label.cy(), Mods::default(), 1));
    assert_eq!(g.active(), Some(1));
    assert_eq!(g.selected_text(), "notes.md");
    assert_eq!(
        g.key(&KeyName::Char('c'), CTRL),
        Some(Action::Copy("notes.md".into()))
    );
}

#[test]
fn a_press_on_another_row_drops_the_first_selection_and_outside_drops_all() {
    let mut g = sample();
    let l = plain_layout(&g, 300.0);
    let a = l.place(1).unwrap().label;
    let b = l.place(4).unwrap().label;
    g.press(&l, &[], a.x, a.cy(), Mods::default(), 1);
    g.press(&l, &[], b.x, b.cy(), Mods::default(), 1);
    assert_eq!(g.active(), Some(4));
    assert!(!g.text(1).unwrap().has_selection());
    assert_eq!(g.selected_text(), "2026-11-30 10:12");
    let h = l.place(0).unwrap().row;
    assert!(!g.press(&l, &[], h.x, h.cy(), Mods::default(), 1));
    assert_eq!(g.active(), None);
    assert!(!g.text(4).unwrap().has_selection());
    assert_eq!(g.key(&KeyName::Char('c'), CTRL), None);
}

#[test]
fn a_press_and_drag_on_a_value_selects_part_of_it() {
    let mut g = sample();
    let mut bmp = Bitmap::new(400, 200);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let l = measure(&mut p, &LIGHT, &g, 0.0, 0.0, 400.0);
    let v = l.place(1).unwrap().value;
    let lines = value_lines(&mut p, &LIGHT, &g, &l, 1);
    assert!(!lines.is_empty());
    g.press(&l, &lines, v.x, v.cy(), Mods::default(), 1);
    let five = lines[0].stops[5];
    g.drag(&l, &lines, v.x + five, v.cy());
    g.release();
    assert_eq!(g.selected_text(), "notes");
    // A drag after the release does nothing.
    g.drag(&l, &lines, v.right(), v.cy());
    assert_eq!(g.selected_text(), "notes");
    assert_eq!(g.key(&KeyName::Char('a'), CTRL), None);
    assert_eq!(g.selected_text(), "notes.md");
}

#[test]
fn an_ellipsized_value_is_selected_whole_on_any_press() {
    let mut g = sample().with_overflow(Overflow::Ellipsis);
    let l = g.layout(
        0.0,
        0.0,
        160.0,
        &[0.0, 40.0, 60.0, 0.0, 55.0],
        18.0,
        |_, _| 18.0,
    );
    let v = l.place(2).unwrap().value;
    g.press(&l, &[], v.x + 5.0, v.cy(), Mods::default(), 1);
    g.drag(&l, &[], v.x + 1.0, v.cy());
    assert_eq!(g.selected_text(), g.value(2));
}

#[test]
fn measuring_wraps_a_long_value_in_a_narrow_grid() {
    let g = sample();
    let mut bmp = Bitmap::new(10, 10);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let line = line_height(&mut p);
    let l = measure(&mut p, &LIGHT, &g, 0.0, 0.0, 220.0);
    assert!(l.place(2).unwrap().row.h > line * 1.5);
    let one = l.place(1).unwrap().row.h;
    assert!(one >= line && one < line * 1.5);
    let label = ["Name", "Location", "Modified"]
        .map(|t| p.measure(Face::Ui, TEXT, t))
        .into_iter()
        .fold(0.0, f32::max);
    assert_eq!(l.label_w, label.ceil());
    assert!(value_lines(&mut p, &LIGHT, &g, &l, 0).is_empty());
    assert!(value_lines(&mut p, &LIGHT, &g, &l, 99).is_empty());
}

fn drawn(pal: &Palette, g: &PropGrid, focused: bool, scale: f32) -> Bitmap {
    let (w, h) = (360.0, 200.0);
    let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
        let l = measure(&mut p, pal, g, 8.0, 8.0, w - 16.0);
        draw(&mut p, pal, g, &l, focused);
    }
    bmp
}

fn px(b: &Bitmap, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * b.width + x) * 4) as usize;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

#[test]
fn drawing_puts_ink_in_both_columns_and_a_rule_under_the_heading_in_both_palettes() {
    for pal in [&LIGHT, &DARK] {
        let g = sample();
        let b = drawn(pal, &g, false, 1.0);
        let page = pal.page;
        let mut gfx = Gfx::new();
        let mut scratch = Bitmap::new(1, 1);
        let mut p = Painter::new(&mut scratch, &mut gfx, 1.0);
        let l = measure(&mut p, pal, &g, 8.0, 8.0, 344.0);
        for i in [1, 2, 4] {
            let pl = l.place(i).unwrap();
            for r in [pl.label, pl.value] {
                let inked = (r.x as u32..r.right() as u32)
                    .any(|x| (r.y as u32..r.bottom() as u32).any(|y| px(&b, x, y) != page));
                assert!(inked, "row {i} has an empty cell");
            }
            // The gap between the columns stays clear.
            let gx = (pl.label.right() + COLUMN_GAP / 2.0) as u32;
            assert!((pl.row.y as u32..pl.row.bottom() as u32).all(|y| px(&b, gx, y) == page));
        }
        let h = l.place(0).unwrap().label;
        let below = h.bottom() as u32..(h.bottom() + HEADING_GAP) as u32;
        assert!(below.into_iter().any(|y| px(&b, 200, y) == pal.line));
    }
}

#[test]
fn a_selection_shows_only_while_the_grid_has_the_keyboard() {
    for pal in [&LIGHT, &DARK] {
        let mut g = sample();
        let rest = drawn(pal, &g, true, 1.0);
        let l = g.layout(8.0, 8.0, 344.0, &[0.0, 1.0, 1.0, 0.0, 1.0], 18.0, |_, _| {
            18.0
        });
        let label = l.place(1).unwrap().label;
        g.press(&l, &[], label.x, label.cy(), Mods::default(), 1);
        assert_eq!(drawn(pal, &g, false, 1.0).pixels, rest.pixels);
        assert_ne!(drawn(pal, &g, true, 1.0).pixels, rest.pixels);
        let e = sample().with_overflow(Overflow::Ellipsis);
        let mut sel = e.clone();
        sel.press(&l, &[], label.x, label.cy(), Mods::default(), 1);
        assert_ne!(
            drawn(pal, &sel, true, 1.0).pixels,
            drawn(pal, &e, true, 1.0).pixels
        );
    }
}

/// The sheet: the grid wrapped and ellipsized, a value selected, light above dark, at scale 1
/// and 1.5. Writes `target/specimen/propgrid.png` and `propgrid-150.png`.
#[test]
#[ignore]
fn propgrid_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    for (scale, file) in [(1.0, "propgrid.png"), (1.5, "propgrid-150.png")] {
        let (w, h) = (640.0, 440.0);
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (k, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            let oy = k as f32 * h / 2.0;
            p.fill(Rect::new(0.0, oy, w, h / 2.0), pal.page);
            for (c, overflow) in [Overflow::Wrap, Overflow::Ellipsis].into_iter().enumerate() {
                let mut g = sample().with_overflow(overflow);
                let x = 12.0 + c as f32 * w / 2.0;
                let l = measure(&mut p, pal, &g, x, oy + 12.0, w / 2.0 - 24.0);
                let r = l.place(1).unwrap().label;
                g.press(&l, &[], r.x, r.cy(), Mods::default(), 1);
                draw(&mut p, pal, &g, &l, true);
            }
        }
        bmp.write_png(&out.join(file)).unwrap();
    }
}

#[test]
fn a_layout_with_places_dropped_still_routes_by_entry_and_ellipsis_refuses_arrows() {
    let mut g = sample().with_overflow(Overflow::Ellipsis);
    let mut l = plain_layout(&g, 300.0);
    l.places.retain(|p| p.entry == 4);
    let r = l.place(4).unwrap().label;
    assert!(g.press(&l, &[], r.x, r.cy(), Mods::default(), 1));
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    assert_eq!(g.key(&KeyName::Left, shift), None);
    assert_eq!(g.selected_text(), g.value(4));
    g.set_lines(4, &[]);
    g.set_lines(0, &[]);
    g.clear_selection();
    assert_eq!(g.active(), None);
    assert!(!g.press(&l, &[], f32::NAN, f32::INFINITY, Mods::default(), 1));
}

// ---- Link values ----

fn linked() -> PropGrid {
    let mut g = PropGrid::new();
    g.heading("Message");
    g.row("From", "Robin");
    g.link_row("Address", "robin@example.org");
    g.link_row(
        "Page",
        "https://example.org/a/rather/long/address/that/has/to/wrap/onto/more/lines",
    );
    g
}

/// The old `draw`, frozen: values in `pal.text`, no link anywhere.
fn old_draw(p: &mut Painter, pal: &Palette, grid: &PropGrid, layout: &Layout, focused: bool) {
    let px = 1.0 / p.scale.max(1.0);
    for place in &layout.places {
        let Some(e) = grid.entries.get(place.entry) else {
            continue;
        };
        let r = place.label;
        if e.heading {
            p.text(Face::Semibold, TEXT, r.x, r.cy(), &e.label, pal.text, r.w);
            p.fill(
                Rect::new(r.x, r.bottom() + HEADING_GAP / 2.0 - px, r.w, px),
                pal.line,
            );
            continue;
        }
        let label = e.label.lines().next().unwrap_or("");
        p.text(Face::Ui, TEXT, r.x, r.cy(), label, pal.muted, r.w);
        let v = place.value;
        let shows = focused && grid.active == Some(place.entry);
        match grid.overflow {
            Overflow::Wrap => seltext::draw(p, pal, v, Face::Ui, TEXT, &e.value, shows),
            Overflow::Ellipsis => {
                let first = e.value.text().lines().next().unwrap_or("");
                let text = p.elide(Face::Ui, TEXT, first, v.w);
                if shows && e.value.has_selection() {
                    let w = p.measure(Face::Ui, TEXT, &text).min(v.w);
                    p.fill_a(Rect::new(v.x, v.y, w, v.h), pal.selection, 0.35);
                }
                p.text(Face::Ui, TEXT, v.x, v.cy(), &text, pal.text, v.w);
            }
        }
    }
}

const GRID_W: f32 = 240.0;

/// Draws `g` at (8, 8) in a `GRID_W` wide grid with `draw_fn`; returns the bitmap and layout.
fn render(
    pal: &Palette,
    g: &PropGrid,
    scale: f32,
    focused: bool,
    draw_fn: fn(&mut Painter, &Palette, &PropGrid, &Layout, bool),
) -> (Bitmap, Layout) {
    let (w, h) = (GRID_W + 16.0, 200.0);
    let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
    let mut gfx = Gfx::new();
    let layout;
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
        layout = measure(&mut p, pal, g, 8.0, 8.0, GRID_W);
        draw_fn(&mut p, pal, g, &layout, focused);
    }
    (bmp, layout)
}

fn cell_pixels(b: &Bitmap, r: Rect, scale: f32) -> Vec<u8> {
    let (x0, x1) = ((r.x * scale) as u32, (r.right() * scale) as u32);
    let (y0, y1) = ((r.y * scale) as u32, (r.bottom() * scale) as u32);
    let mut out = Vec::new();
    for y in y0..y1 {
        for x in x0..x1.min(b.width) {
            let i = ((y * b.width + x) * 4) as usize;
            out.extend_from_slice(&b.pixels[i..i + 4]);
        }
    }
    out
}

/// Where the two bitmaps differ, as device (x, y).
fn diff(a: &Bitmap, b: &Bitmap) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for y in 0..a.height {
        for x in 0..a.width {
            let i = ((y * a.width + x) * 4) as usize;
            if a.pixels[i..i + 4] != b.pixels[i..i + 4] {
                out.push((x, y));
            }
        }
    }
    out
}

/// A pointer press, release at the same place, on a grid laid out by `render`'s measure.
fn click(g: &mut PropGrid, pal: &Palette, x: f32, y: f32) {
    let mut bmp = Bitmap::new(10, 10);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let l = measure(&mut p, pal, g, 8.0, 8.0, GRID_W);
    let lines = l
        .hit(x, y)
        .map_or(Vec::new(), |i| value_lines(&mut p, pal, g, &l, i));
    g.press(&l, &lines, x, y, Mods::default(), 1);
    g.release();
}

#[test]
fn a_grid_with_no_link_rows_draws_pixel_for_pixel_as_it_did() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            for overflow in [Overflow::Wrap, Overflow::Ellipsis] {
                let mut g = sample().with_overflow(overflow);
                let (rest, l) = render(pal, &g, scale, true, draw);
                assert_eq!(rest.pixels, render(pal, &g, scale, true, old_draw).0.pixels);
                // A selection, hover calls and a link flag set and cleared change nothing.
                let label = l.place(1).unwrap().label;
                g.press(&l, &[], label.x, label.cy(), Mods::default(), 1);
                g.set_link(1, true);
                g.set_link(1, false);
                let v = l.place(2).unwrap().value;
                assert!(!g.hover(&l, v.x + 3.0, v.cy()));
                assert_eq!(
                    render(pal, &g, scale, true, draw).0.pixels,
                    render(pal, &g, scale, true, old_draw).0.pixels
                );
            }
        }
    }
}

#[test]
fn a_link_value_is_drawn_in_the_accent_in_both_palettes() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let g = linked();
            let (b, l) = render(pal, &g, scale, false, draw);
            let mut accent = *pal;
            accent.text = pal.accent;
            let (want, _) = render(&accent, &g, scale, false, old_draw);
            for i in [2, 3] {
                let v = l.place(i).unwrap().value;
                assert_eq!(cell_pixels(&b, v, scale), cell_pixels(&want, v, scale));
                let plain = render(pal, &PropGrid::new(), scale, false, draw).0;
                assert_ne!(cell_pixels(&b, v, scale), cell_pixels(&plain, v, scale));
            }
            // The ordinary row keeps the text colour, and the labels stay muted.
            let own = l.place(1).unwrap().value;
            let (old, _) = render(pal, &g, scale, false, old_draw);
            assert_eq!(cell_pixels(&b, own, scale), cell_pixels(&old, own, scale));
            let label = l.place(2).unwrap().label;
            assert_eq!(
                cell_pixels(&b, label, scale),
                cell_pixels(&old, label, scale)
            );
        }
    }
}

#[test]
fn hovering_a_link_underlines_exactly_its_text_in_the_accent() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let mut g = linked();
            let (rest, l) = render(pal, &g, scale, false, draw);
            let v = l.place(2).unwrap().value;
            assert!(g.hover(&l, v.x + 2.0, v.cy()));
            assert!(!g.hover(&l, v.x + 4.0, v.cy()), "same link: no redraw");
            let (hot, _) = render(pal, &g, scale, false, draw);
            let d = diff(&rest, &hot);
            assert!(!d.is_empty());
            // One line of device pixels, inside the value cell, in the accent.
            let y = d[0].1;
            assert!(d.iter().all(|&(x, yy)| {
                yy == y && x as f32 >= v.x * scale - 1.0 && (x as f32) < v.right() * scale
            }));
            let i = ((y * hot.width + d[0].0) * 4) as usize;
            let c = [hot.pixels[i + 2], hot.pixels[i + 1], hot.pixels[i]];
            assert_eq!(c, pal.accent);
            // The pointer leaves: back to the resting picture.
            assert!(g.hover(&l, 0.0, 0.0));
            assert_eq!(render(pal, &g, scale, false, draw).0.pixels, rest.pixels);
            assert!(!g.clear_hover());
            g.hover(&l, v.x + 2.0, v.cy());
            assert!(g.clear_hover());
        }
    }
}

#[test]
fn hover_over_a_plain_row_a_label_or_a_gap_changes_nothing() {
    let mut g = linked();
    let (_, l) = render(&LIGHT, &g, 1.0, false, draw);
    let own = l.place(1).unwrap();
    let link = l.place(2).unwrap();
    for (x, y) in [
        (own.value.x + 2.0, own.value.cy()),
        (link.label.x + 2.0, link.label.cy()),
        (link.value.x + 2.0, link.row.bottom() + ROW_GAP / 2.0),
        (f32::NAN, 5.0),
    ] {
        assert!(!g.hover(&l, x, y));
        assert_eq!(g.link_at(&l, x, y), None);
    }
    assert_eq!(g.link_at(&l, link.value.x + 2.0, link.value.cy()), Some(2));
}

#[test]
fn a_wrapped_link_is_underlined_on_every_line() {
    let mut g = linked();
    let (rest, l) = render(&LIGHT, &g, 1.0, false, draw);
    let v = l.place(3).unwrap().value;
    assert!(v.h > 2.0 * line_h_of(&LIGHT));
    g.hover(&l, v.x + 2.0, v.y + 2.0);
    let d = diff(&rest, &render(&LIGHT, &g, 1.0, false, draw).0);
    let mut ys: Vec<u32> = d.iter().map(|p| p.1).collect();
    ys.dedup();
    assert!(ys.len() >= 3, "{ys:?}");
}

fn line_h_of(_pal: &Palette) -> f32 {
    let mut bmp = Bitmap::new(10, 10);
    let mut gfx = Gfx::new();
    line_height(&mut Painter::new(&mut bmp, &mut gfx, 1.0))
}

#[test]
fn an_ellipsized_link_is_accent_coloured_underlined_and_clicks() {
    let mut g = linked().with_overflow(Overflow::Ellipsis);
    let (rest, l) = render(&LIGHT, &g, 1.0, false, draw);
    let v = l.place(3).unwrap().value;
    assert!(g.hover(&l, v.x + 2.0, v.cy()));
    let d = diff(&rest, &render(&LIGHT, &g, 1.0, false, draw).0);
    assert!(!d.is_empty() && d.iter().all(|p| p.1 == d[0].1));
    assert!(d.iter().all(|&(x, _)| (x as f32) < v.right()));
    click(&mut g, &LIGHT, v.x + 2.0, v.cy());
    assert_eq!(g.take_link_click(), Some(3));
}

#[test]
fn a_press_and_release_on_a_link_is_one_click_taken_once() {
    let mut g = linked();
    let (_, l) = render(&LIGHT, &g, 1.0, false, draw);
    let v = l.place(2).unwrap().value;
    assert_eq!(g.take_link_click(), None);
    click(&mut g, &LIGHT, v.x + 2.0, v.cy());
    assert_eq!(g.take_link_click(), Some(2));
    assert_eq!(g.take_link_click(), None);
    // A plain value and a link's label are no click.
    let own = l.place(1).unwrap().value;
    click(&mut g, &LIGHT, own.x + 2.0, own.cy());
    let label = l.place(2).unwrap().label;
    click(&mut g, &LIGHT, label.x + 1.0, label.cy());
    assert_eq!(g.take_link_click(), None);
    assert_eq!(g.selected_text(), "robin@example.org");
}

#[test]
fn a_drag_that_selects_is_not_a_click_and_the_selection_still_works() {
    let mut g = linked();
    let mut bmp = Bitmap::new(10, 10);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let l = measure(&mut p, &LIGHT, &g, 8.0, 8.0, GRID_W);
    let v = l.place(2).unwrap().value;
    let lines = value_lines(&mut p, &LIGHT, &g, &l, 2);
    g.press(&l, &lines, v.x, v.cy(), Mods::default(), 1);
    g.drag(&l, &lines, v.x + lines[0].stops[5], v.cy());
    g.release();
    assert_eq!(g.selected_text(), "robin");
    assert_eq!(g.take_link_click(), None);
    // A drag off the value and back is no click either, and neither is a drag that goes
    // away and releases elsewhere.
    g.press(&l, &lines, v.x, v.cy(), Mods::default(), 1);
    g.drag(&l, &lines, v.x, l.place(1).unwrap().value.cy());
    g.drag(&l, &lines, v.x, v.cy());
    g.release();
    assert_eq!(g.take_link_click(), None);
}

#[test]
fn double_clicks_and_shift_presses_select_and_do_not_click() {
    let mut g = linked();
    let mut bmp = Bitmap::new(10, 10);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let l = measure(&mut p, &LIGHT, &g, 8.0, 8.0, GRID_W);
    let v = l.place(2).unwrap().value;
    let lines = value_lines(&mut p, &LIGHT, &g, &l, 2);
    g.press(&l, &lines, v.x + 3.0, v.cy(), Mods::default(), 2);
    g.release();
    assert_eq!(g.take_link_click(), None);
    assert_eq!(g.selected_text(), "robin");
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    g.press(&l, &lines, v.x + 3.0, v.cy(), shift, 1);
    g.release();
    assert_eq!(g.take_link_click(), None);
}

#[test]
fn enter_and_space_activate_the_active_link_and_nothing_else_does() {
    let mut g = linked();
    let (_, l) = render(&LIGHT, &g, 1.0, false, draw);
    assert_eq!(g.key(&KeyName::Enter, Mods::default()), None);
    assert_eq!(g.take_link_click(), None, "no active row");
    let own = l.place(1).unwrap().label;
    g.press(&l, &[], own.x, own.cy(), Mods::default(), 1);
    g.key(&KeyName::Enter, Mods::default());
    assert_eq!(g.take_link_click(), None, "an ordinary row is not a link");
    let v = l.place(2).unwrap().value;
    g.press(&l, &[], v.x, v.cy(), Mods::default(), 1);
    g.release();
    g.take_link_click();
    assert_eq!(g.key(&KeyName::Enter, Mods::default()), None);
    assert_eq!(g.take_link_click(), Some(2));
    g.key(&KeyName::Space, Mods::default());
    assert_eq!(g.take_link_click(), Some(2));
    g.key(&KeyName::Enter, CTRL);
    assert_eq!(g.take_link_click(), None);
    // Copy still works on a link row.
    g.key(&KeyName::Char('a'), CTRL);
    assert_eq!(
        g.key(&KeyName::Char('c'), CTRL),
        Some(Action::Copy("robin@example.org".into()))
    );
    // Ellipsized values take Enter too.
    let mut e = linked().with_overflow(Overflow::Ellipsis);
    e.press(&l, &[], v.x, v.cy(), Mods::default(), 1);
    e.release();
    e.take_link_click();
    e.key(&KeyName::Enter, Mods::default());
    assert_eq!(e.take_link_click(), Some(2));
}

#[test]
fn a_pressed_link_is_underlined_and_deeper_until_it_is_released() {
    let mut g = linked();
    let mut bmp = Bitmap::new(10, 10);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let l = measure(&mut p, &LIGHT, &g, 8.0, 8.0, GRID_W);
    let v = l.place(2).unwrap().value;
    let (rest, _) = render(&LIGHT, &g, 1.0, false, draw);
    let lines = value_lines(&mut p, &LIGHT, &g, &l, 2);
    g.press(&l, &lines, v.x, v.cy(), Mods::default(), 1);
    let held = render(&LIGHT, &g, 1.0, false, draw).0;
    assert_ne!(held.pixels, rest.pixels);
    g.release();
    assert_eq!(render(&LIGHT, &g, 1.0, false, draw).0.pixels, rest.pixels);
}

#[test]
fn the_link_flag_survives_set_value_and_goes_with_set_link() {
    let mut g = linked();
    g.set_value(2, "someone@example.org");
    assert!(g.is_link(2));
    assert_eq!(g.value(2), "someone@example.org");
    let (_, l) = render(&LIGHT, &g, 1.0, false, draw);
    let v = l.place(2).unwrap().value;
    g.hover(&l, v.x + 1.0, v.cy());
    g.press(&l, &[], v.x + 1.0, v.cy(), Mods::default(), 1);
    g.set_value(2, "other@example.org");
    g.release();
    assert_eq!(
        g.take_link_click(),
        None,
        "the value changed under the press"
    );
    g.set_link(2, false);
    assert!(!g.is_link(2));
    assert_eq!(g.link_at(&l, v.x + 1.0, v.cy()), None);
    assert!(!g.clear_hover(), "switching off dropped the hover");
    let b = PropGrid::new().with_link(0, true);
    assert!(b.is_empty() && !b.is_link(0));
    let mut w = PropGrid::new();
    let r = w.row("From", "Robin");
    let w = w.with_link(r, true);
    assert!(w.is_link(r));
    assert!(!linked().is_link(0), "a heading is never a link");
}

#[test]
fn link_calls_take_nonsense_without_panicking() {
    let mut g = linked();
    g.set_link(0, true);
    g.set_link(99, true);
    assert!(!g.is_link(0) && !g.is_link(99));
    let empty = Layout::default();
    assert_eq!(g.link_at(&empty, 1.0, 1.0), None);
    assert!(!g.hover(&empty, f32::NAN, f32::INFINITY));
    let (_, l) = render(&LIGHT, &g, 1.0, false, draw);
    for (x, y) in [
        (f32::NAN, f32::NAN),
        (f32::INFINITY, 0.0),
        (-5.0, -5.0),
        (1e9, 1e9),
    ] {
        assert_eq!(g.link_at(&l, x, y), None);
        assert!(!g.hover(&l, x, y));
    }
    // An empty value is no link target.
    g.set_value(2, "");
    let v = l.place(2).unwrap().value;
    assert_eq!(g.link_at(&l, v.x + 1.0, v.cy()), None);
    // A layout of another grid draws what both have and does not panic.
    let other = PropGrid::new();
    render(&DARK, &g, 1.0, false, draw);
    let mut bmp = Bitmap::new(20, 20);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    draw(&mut p, &DARK, &other, &l, true);
    assert_eq!(g.take_link_click(), None);
}

/// The sheet of link values: a plain row, a link at rest, hovered and pressed, and a wrapped
/// and an ellipsized link, light above dark, at scale 1 and 1.5. Writes
/// `target/specimen/propgrid-link.png` and `propgrid-link-150.png`.
#[test]
#[ignore]
fn propgrid_link_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    for (scale, file) in [(1.0, "propgrid-link.png"), (1.5, "propgrid-link-150.png")] {
        let (w, h) = (640.0, 360.0);
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (k, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            let oy = k as f32 * h / 2.0;
            p.fill(Rect::new(0.0, oy, w, h / 2.0), pal.page);
            for (c, state) in ["at rest", "hovered"].into_iter().enumerate() {
                let mut g = linked();
                let x = 12.0 + c as f32 * w / 2.0;
                let l = measure(&mut p, pal, &g, x, oy + 12.0, w / 2.0 - 24.0);
                let v = l.place(2).unwrap().value;
                if state == "hovered" {
                    g.hover(&l, v.x + 2.0, v.cy());
                }
                draw(&mut p, pal, &g, &l, true);
            }
        }
        bmp.write_png(&out.join(file)).unwrap();
    }
}

#[test]
fn a_click_waiting_to_be_taken_goes_when_the_row_gets_a_new_value() {
    let mut g = linked();
    let (_, l) = render(&LIGHT, &g, 1.0, false, draw);
    let v = l.place(2).unwrap().value;
    click(&mut g, &LIGHT, v.x + 2.0, v.cy());
    g.set_value(2, "other@example.org");
    assert_eq!(g.take_link_click(), None, "a click on the old text");
    // A click on another row is not dropped by it.
    click(&mut g, &LIGHT, v.x + 2.0, v.cy());
    g.set_value(3, "elsewhere");
    assert_eq!(g.take_link_click(), Some(2));
}

#[test]
fn enter_on_a_link_with_no_text_activates_nothing() {
    let mut g = linked();
    let (_, l) = render(&LIGHT, &g, 1.0, false, draw);
    let v = l.place(2).unwrap().value;
    click(&mut g, &LIGHT, v.x + 2.0, v.cy());
    assert_eq!(g.take_link_click(), Some(2));
    g.key(&KeyName::Enter, Mods::default());
    assert_eq!(g.take_link_click(), Some(2), "with text, a key activates");
    g.set_value(2, "");
    g.key(&KeyName::Enter, Mods::default());
    g.key(&KeyName::Space, Mods::default());
    assert_eq!(g.take_link_click(), None);
}

// ---- Row parts: a lead icon, a note and a trailing button ----

const MAIL: &str = crate::glyph::MAIL;

/// A contact card: the email row has every part, the phone row only a note, the last row none.
fn card() -> PropGrid {
    let mut g = PropGrid::new();
    g.heading("Contact");
    let email = g.row("Email", "jane@example.com");
    g.set_lead_icon(email, Some(MAIL));
    g.set_note(email, "work");
    g.set_button(
        email,
        Some(IconButton::new(crate::glyph::COPY, "Copy address")),
    );
    let phone = g.row("Phone", "+90 555 000 00 00");
    g.set_note(phone, "mobile");
    g.row("City", "Ankara");
    g
}

/// `card()`'s layout from plain numbers: 40 px labels, 30 and 36 px notes, 18 px lines.
fn card_layout(g: &PropGrid, width: f32) -> Layout {
    g.layout_parts(
        10.0,
        20.0,
        width,
        &[0.0, 40.0, 40.0, 40.0],
        &[0.0, 30.0, 36.0, 0.0],
        18.0,
        |_, _| 18.0,
    )
}

fn only(part: usize) -> PropGrid {
    let mut g = PropGrid::new();
    let r = g.row("Email", "jane@example.com");
    match part {
        0 => g.set_lead_icon(r, Some(MAIL)),
        1 => g.set_note(r, "work"),
        _ => g.set_button(r, Some(IconButton::new(crate::glyph::COPY, "Copy"))),
    }
    g
}

fn plain_one() -> Layout {
    let mut g = PropGrid::new();
    g.row("Email", "jane@example.com");
    g.layout(10.0, 20.0, 300.0, &[40.0], 18.0, |_, _| 18.0)
}

fn one(g: &PropGrid) -> (Place, RowParts) {
    let l = g.layout_parts(10.0, 20.0, 300.0, &[40.0], &[30.0], 18.0, |_, _| 18.0);
    (*l.place(0).unwrap(), g.parts(&l, 0))
}

#[test]
fn a_lead_icon_alone_moves_the_label_right_and_widens_the_column() {
    let base = plain_one();
    let (place, parts) = one(&only(0));
    let b = base.place(0).unwrap();
    assert_eq!(place.label.x, b.label.x + LEAD_W);
    assert_eq!(place.label.w, b.label.w);
    assert_eq!(place.value.x, b.value.x + LEAD_W);
    assert_eq!(place.value.right(), b.value.right());
    let lead = parts.lead.unwrap();
    assert_eq!((lead.x, lead.w, lead.h), (10.0, LEAD_ICON, LEAD_ICON));
    assert!(lead.right() <= place.label.x);
    assert!(parts.note.is_none() && parts.button.is_none());
}

#[test]
fn a_narrow_label_column_keeps_the_lead_inside_the_row() {
    for (width, column, gap) in [(100.0, 10.0, 0.0), (6.0, 10.0, 0.0), (100.0, 0.0, 0.0)] {
        let g = only(0).with_columns(column, gap);
        let l = g.layout_parts(0.0, 0.0, width, &[40.0], &[0.0], 18.0, |_, _| 18.0);
        let place = l.place(0).unwrap();
        let lead = g.parts(&l, 0).lead.unwrap();
        assert!(lead.x >= place.row.x);
        assert!(lead.right() <= place.row.right());
        assert!(lead.right() <= place.value.x);
        assert_eq!(lead.w, lead.h);
    }
}

#[test]
fn a_narrow_lead_draws_no_pixels_in_the_value_column() {
    let g = only(0).with_columns(10.0, 0.0);
    let l = g.layout_parts(0.0, 0.0, 100.0, &[40.0], &[0.0], 18.0, |_, _| 18.0);
    let mut bitmap = Bitmap::new(100, 30);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bitmap, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 100.0, 30.0), LIGHT.page);
        draw_parts(&mut p, &LIGHT, &g, &l, 0);
    }
    assert!((0..10).any(|x| (0..30).any(|y| px(&bitmap, x, y) != LIGHT.page)));
    assert!((10..100).all(|x| (0..30).all(|y| px(&bitmap, x, y) == LIGHT.page)));
}

#[test]
fn metrics_constructors_keep_the_given_values() {
    let t = TextMetrics::new(18.0, 14.0);
    assert_eq!(
        t,
        TextMetrics {
            height: 18.0,
            baseline: 14.0
        }
    );
    assert_eq!(
        RowMetrics::new(t, t, t),
        RowMetrics {
            value: t,
            label: t,
            note: t
        }
    );
}

#[test]
fn a_wide_label_column_draws_the_lead_at_the_old_pixels() {
    for scale in [1.0, 1.5] {
        let g = only(0).with_columns(40.0, 4.0).with_lead_icon_size(13.7);
        let l = g.layout_parts(10.3, 20.0, 100.0, &[20.0], &[0.0], 18.0, |_, _| 18.0);
        let place = l.place(0).unwrap();
        let new = g.parts(&l, 0).lead.unwrap();
        let old = Rect::new(place.label.x - g.lead_width(), new.y, new.w, new.h);
        assert_ne!(old.x.to_bits(), place.row.x.to_bits());
        assert_eq!(new.x.to_bits(), old.x.to_bits());
        let mut a = Bitmap::new(200, 100);
        let mut b = Bitmap::new(200, 100);
        let mut ga = Gfx::new();
        let mut gb = Gfx::new();
        Painter::new(&mut a, &mut ga, scale).icon(MAIL, new.w, new.cx(), new.cy(), LIGHT.text);
        Painter::new(&mut b, &mut gb, scale).icon(MAIL, old.w, old.cx(), old.cy(), LIGHT.text);
        assert_eq!(a.pixels, b.pixels);
    }
}

#[test]
fn a_note_alone_narrows_the_value_by_its_width_and_a_gap() {
    let base = plain_one();
    let (place, parts) = one(&only(1));
    let b = base.place(0).unwrap();
    assert_eq!(place.label, b.label);
    assert_eq!(place.value.x, b.value.x);
    assert_eq!(place.value.w, b.value.w - (PART_GAP + 30.0));
    let note = parts.note.unwrap();
    assert_eq!(note.x, place.value.right() + PART_GAP);
    assert_eq!(note.right(), place.row.right());
    assert!(parts.button.is_none() && parts.lead.is_none());
}

#[test]
fn a_button_alone_sits_at_the_row_end_centred_on_the_first_line() {
    let base = plain_one();
    let (place, parts) = one(&only(2));
    let b = base.place(0).unwrap();
    assert_eq!(place.value.w, b.value.w - (PART_GAP + BUTTON_SIZE));
    let r = parts.button.unwrap();
    assert_eq!((r.w, r.h), (BUTTON_SIZE, BUTTON_SIZE));
    assert_eq!(r.right(), place.row.right());
    assert_eq!(r.cy(), place.label.cy());
    assert!(r.x >= place.value.right() + PART_GAP);
    assert!(parts.note.is_none());
}

#[test]
fn all_parts_together_sit_in_order_without_touching() {
    let g = card();
    let l = card_layout(&g, 320.0);
    let (place, parts) = (*l.place(1).unwrap(), g.parts(&l, 1));
    let (lead, note, btn) = (
        parts.lead.unwrap(),
        parts.note.unwrap(),
        parts.button.unwrap(),
    );
    assert!(lead.right() <= place.label.x);
    assert!(place.label.right() <= place.value.x);
    assert!(place.value.right() + PART_GAP <= note.x);
    assert!(note.right() + PART_GAP <= btn.x);
    assert_eq!(btn.right(), place.row.right());
    // The value gave up the note, the button and two gaps, and nothing else.
    assert_eq!(
        place.value.w,
        place.row.w - (place.value.x - place.row.x) - (2.0 * PART_GAP + 30.0 + BUTTON_SIZE)
    );
    // Rows without parts have none, and the phone row's note is its own.
    assert_eq!(g.parts(&l, 3), RowParts::default());
    assert!(g.parts(&l, 2).note.is_some() && g.parts(&l, 2).button.is_none());
    assert_eq!(g.parts(&l, 0), RowParts::default(), "a heading");
    assert_eq!(g.parts(&l, 99), RowParts::default());
}

#[test]
fn a_fixed_label_column_keeps_its_width_and_the_label_gives_up_the_lead() {
    let g = card().with_columns(96.0, 12.0);
    let l = card_layout(&g, 320.0);
    let (a, b) = (l.place(1).unwrap(), l.place(3).unwrap());
    assert_eq!(a.value.x, b.value.x, "values still line up");
    assert_eq!(a.label.w, b.label.w - LEAD_W);
}

#[test]
fn a_long_note_is_capped_to_its_share_of_the_value_column() {
    let mut g = PropGrid::new();
    let r = g.row("Email", "jane@example.com");
    g.set_note(r, "a very long note indeed");
    let l = g.layout_parts(0.0, 0.0, 300.0, &[40.0], &[500.0], 18.0, |_, _| 18.0);
    let p = l.place(0).unwrap();
    let plain = plain_one().place(0).unwrap().value.w + 10.0 - 0.0;
    let note = g.parts(&l, 0).note.unwrap();
    assert!(note.w <= NOTE_SHARE * (p.value.w + PART_GAP + note.w) + 1.0);
    assert!(p.value.w > 0.0 && p.value.w < plain);
}

#[test]
fn in_narrow_grids_the_value_gives_way_first_and_nothing_overlaps_or_panics() {
    let g = card();
    for width in [
        400.0,
        200.0,
        140.0,
        100.0,
        60.0,
        30.0,
        10.0,
        0.0,
        -5.0,
        f32::NAN,
        f32::INFINITY,
    ] {
        let l = card_layout(&g, width);
        for i in [1, 2, 3] {
            let p = *l.place(i).unwrap();
            let parts = g.parts(&l, i);
            assert!(p.value.w >= 0.0 && p.label.w >= 0.0, "width {width}");
            for r in [parts.lead, parts.note, parts.button].into_iter().flatten() {
                assert!(r.w >= 0.0 && r.h >= 0.0, "width {width}");
            }
            if let (Some(note), Some(btn)) = (parts.note, parts.button) {
                assert!(note.right() <= btn.x + 1e-3, "width {width}");
            }
            if let Some(note) = parts.note {
                assert!(
                    note.x >= p.value.right().min(p.row.right()) - 1e-3,
                    "width {width}"
                );
                assert!(note.right() <= p.row.right() + 1e-3, "width {width}");
            }
            if let Some(btn) = parts.button {
                assert!(
                    btn.x >= p.value.right().min(p.row.right()) - 1e-3,
                    "width {width}"
                );
                assert!(btn.right() <= p.row.right() + 1e-3, "width {width}");
            }
        }
    }
    let wide = card_layout(&g, 400.0).place(1).unwrap().value.w;
    let tight = card_layout(&g, 140.0).place(1).unwrap().value.w;
    assert!(tight < wide);
}

#[test]
fn a_wrapped_value_is_asked_for_its_height_at_the_narrower_width() {
    let g = card();
    let mut asked = Vec::new();
    let l = g.layout_parts(
        0.0,
        0.0,
        320.0,
        &[0.0, 40.0, 40.0, 40.0],
        &[0.0, 30.0, 36.0, 0.0],
        18.0,
        |i, w| {
            asked.push((i, w));
            18.0
        },
    );
    assert!(!asked.is_empty());
    for (i, w) in asked {
        assert_eq!(w, l.place(i).unwrap().value.w);
    }
}

#[test]
fn layout_with_no_parts_is_layout_whatever_notes_are_given() {
    let g = sample();
    let widths = [0.0, 40.0, 60.0, 0.0, 55.0];
    let a = plain_layout(&g, 200.0);
    let b = g.layout_parts(10.0, 20.0, 200.0, &widths, &[9.0; 5], 18.0, |i, _| {
        if i == 2 { 54.0 } else { 18.0 }
    });
    assert_eq!(a, b);
}

#[test]
fn rows_without_parts_draw_pixel_for_pixel_as_before_even_after_parts_came_and_went() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            for overflow in [Overflow::Wrap, Overflow::Ellipsis] {
                let mut g = sample().with_overflow(overflow);
                let want = render(pal, &g, scale, true, old_draw);
                assert_eq!(render(pal, &g, scale, true, draw).0.pixels, want.0.pixels);
                g.set_lead_icon(1, Some(MAIL));
                g.set_note(1, "x");
                g.set_button(1, Some(IconButton::new(crate::glyph::COPY, "Copy")));
                assert_ne!(render(pal, &g, scale, true, draw).0.pixels, want.0.pixels);
                g.set_lead_icon(1, None);
                g.set_note(1, "");
                g.set_button(1, None);
                let (again, l) = render(pal, &g, scale, true, draw);
                assert_eq!(again.pixels, want.0.pixels);
                assert_eq!(l, want.1);
            }
        }
    }
}

#[test]
fn a_row_with_parts_does_not_change_the_pixels_of_a_row_without() {
    let mut g = card();
    let (with, l) = render(&LIGHT, &g, 1.0, false, draw);
    g.set_note(2, "");
    let (without, l2) = render(&LIGHT, &g, 1.0, false, draw);
    // Each picture's own place for the row: where the system font is wider (Linux), the phone
    // value wraps beside its note and moves the rows under it down, which is layout, not ink.
    let (city, city2) = (l.place(3).unwrap().row, l2.place(3).unwrap().row);
    assert_eq!((city.w, city.h), (city2.w, city2.h));
    assert_eq!(city.y.fract(), city2.y.fract());
    assert_eq!(
        cell_pixels(&with, city, 1.0),
        cell_pixels(&without, city2, 1.0)
    );
}

#[test]
fn the_parts_are_drawn_and_the_gap_before_the_note_stays_empty() {
    for pal in [&LIGHT, &DARK] {
        let bg: [u8; 3] = pal.page;
        let mut g = card().with_overflow(Overflow::Ellipsis);
        g.set_value(
            1,
            "an extremely long address that has to be cut short@example.com",
        );
        let (b, l) = render(pal, &g, 1.0, false, draw);
        let place = *l.place(1).unwrap();
        let parts = g.parts(&l, 1);
        let inked = |r: Rect| {
            (r.x as u32..r.right() as u32)
                .any(|x| (r.y as u32..r.bottom() as u32).any(|y| px(&b, x, y) != bg))
        };
        assert!(inked(parts.lead.unwrap()), "lead icon");
        assert!(inked(parts.note.unwrap()), "note");
        let btn = parts.button.unwrap();
        assert!(
            inked(Rect::new(
                btn.x + 4.0,
                btn.y + 4.0,
                btn.w - 8.0,
                btn.h - 8.0
            )),
            "button glyph"
        );
        let gap = Rect::new(
            place.value.right() + 1.0,
            place.row.y,
            PART_GAP - 2.0,
            place.row.h,
        );
        assert!(!inked(gap), "nothing between the cut value and the note");
        // The note's ink is flush right in its cell.
        let n = parts.note.unwrap();
        let last = (n.x as u32..n.right() as u32 + 1)
            .rev()
            .find(|&x| (n.y as u32..n.bottom() as u32).any(|y| px(&b, x, y) != bg))
            .unwrap();
        assert!(n.right() - last as f32 <= 3.0);
    }
}

/// Draws `g` as it is now (its hover and press state kept) on `render`'s page.
fn render_now(pal: &Palette, g: &PropGrid) -> (Bitmap, Layout) {
    let (w, h) = (GRID_W + 16.0, 200.0);
    let mut bmp = Bitmap::new(w as u32, h as u32);
    let mut gfx = Gfx::new();
    let layout;
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
        layout = measure(&mut p, pal, g, 8.0, 8.0, GRID_W);
        draw(&mut p, pal, g, &layout, true);
    }
    (bmp, layout)
}

fn measured(g: &PropGrid) -> Layout {
    render_now(&LIGHT, g).1
}

#[test]
fn a_button_looks_three_ways_and_its_hover_goes_with_the_pointer() {
    let pal = &LIGHT;
    let mut g = card();
    let (rest, l) = render_now(pal, &g);
    let r = g.parts(&l, 1).button.unwrap();
    assert!(g.hover(&l, r.cx(), r.cy()), "entering is a change");
    assert!(!g.hover(&l, r.cx() + 1.0, r.cy()), "moving inside is not");
    let (hot, _) = render_now(pal, &g);
    assert_ne!(cell_pixels(&hot, r, 1.0), cell_pixels(&rest, r, 1.0));
    g.press(&l, &[], r.cx(), r.cy(), Mods::default(), 1);
    let (down, _) = render_now(pal, &g);
    assert_ne!(cell_pixels(&down, r, 1.0), cell_pixels(&hot, r, 1.0));
    assert!(g.hover(&l, r.x - 30.0, r.cy()), "leaving is a change");
    assert_eq!(
        cell_pixels(&render_now(pal, &g).0, r, 1.0),
        cell_pixels(&rest, r, 1.0)
    );
    assert!(!g.clear_hover());
}

#[test]
fn the_button_is_hit_by_its_own_square_only() {
    let g = card();
    let l = measured(&g);
    let r = g.parts(&l, 1).button.unwrap();
    for (x, y) in [
        (r.x, r.y),
        (r.cx(), r.cy()),
        (r.right() - 0.1, r.bottom() - 0.1),
    ] {
        assert_eq!(g.button_at(&l, x, y), Some(1));
    }
    for (x, y) in [
        (r.x - 0.5, r.cy()),
        (r.right() + 0.5, r.cy()),
        (r.cx(), r.y - 0.5),
        (r.cx(), r.bottom() + 0.5),
        (f32::NAN, r.cy()),
    ] {
        assert_eq!(g.button_at(&l, x, y), None);
    }
    // Rows without a button have none, even where it would be.
    let phone = l.place(2).unwrap();
    assert_eq!(g.button_at(&l, r.cx(), phone.row.cy()), None);
    let tip = g.button_over(&l, 1, 7u8).unwrap();
    assert_eq!(
        (tip.key, tip.text.as_str(), tip.anchor),
        (7, "Copy address", r)
    );
    assert!(g.button_over(&l, 2, 7u8).is_none());
    assert_eq!(g.button_name(1), Some("Copy address"));
    assert_eq!(g.button_name(2), None);
}

#[test]
fn a_press_and_release_on_the_button_is_one_report_and_the_selection_is_left_alone() {
    let mut g = card();
    let l = measured(&g);
    let p = l.place(1).unwrap();
    g.press(&l, &[], p.label.x + 1.0, p.row.cy(), Mods::default(), 1);
    assert_eq!(g.active(), Some(1));
    assert_eq!(g.selected_text(), "jane@example.com");
    let r = g.parts(&l, 1).button.unwrap();
    assert!(g.press(&l, &[], r.cx(), r.cy(), Mods::default(), 1));
    assert_eq!(g.take_button_press(), None, "not before the release");
    g.release();
    assert_eq!(g.take_button_press(), Some(1));
    assert_eq!(g.take_button_press(), None, "once");
    assert_eq!(g.active(), Some(1));
    assert_eq!(g.selected_text(), "jane@example.com");
}

#[test]
fn a_press_dragged_off_the_button_is_no_press() {
    let mut g = card();
    let l = measured(&g);
    let r = g.parts(&l, 1).button.unwrap();
    g.press(&l, &[], r.cx(), r.cy(), Mods::default(), 1);
    g.drag(&l, &[], r.cx() - 60.0, r.cy());
    g.release();
    assert_eq!(g.take_button_press(), None);
    // Moving the pointer off with hover alone does the same.
    g.press(&l, &[], r.cx(), r.cy(), Mods::default(), 1);
    g.hover(&l, r.cx() - 60.0, r.cy());
    g.release();
    assert_eq!(g.take_button_press(), None);
    // A press elsewhere forgets a button press begun earlier.
    g.press(&l, &[], r.cx(), r.cy(), Mods::default(), 1);
    g.press(
        &l,
        &[],
        9.0,
        l.place(3).unwrap().row.cy(),
        Mods::default(),
        1,
    );
    g.release();
    assert_eq!(g.take_button_press(), None);
}

#[test]
fn a_press_on_a_value_a_label_or_a_row_without_a_button_reports_no_button() {
    let mut g = card();
    let l = measured(&g);
    for entry in [1, 2, 3] {
        let p = l.place(entry).unwrap();
        for x in [p.label.x + 1.0, p.value.x + 1.0] {
            g.press(&l, &[], x, p.row.cy(), Mods::default(), 1);
            g.release();
            assert_eq!(g.take_button_press(), None);
        }
    }
}

#[test]
fn enter_space_and_ctrl_enter_press_the_active_rows_button() {
    let mut g = card();
    let l = measured(&g);
    assert_eq!(g.key(&KeyName::Enter, Mods::default()), None);
    assert_eq!(g.take_button_press(), None, "no active row");
    let ctrl_enter = Mods {
        ctrl: true,
        ..Mods::default()
    };
    for (key, mods) in [
        (KeyName::Enter, Mods::default()),
        (KeyName::Space, Mods::default()),
        (KeyName::Enter, ctrl_enter),
    ] {
        let p = l.place(1).unwrap();
        g.press(&l, &[], p.label.x + 1.0, p.row.cy(), Mods::default(), 1);
        assert_eq!(g.key(&key, mods), None);
        assert_eq!(g.take_button_press(), Some(1), "{key:?}");
    }
    // Other keys, and a row without a button, press nothing.
    g.key(&KeyName::Char('x'), Mods::default());
    assert_eq!(g.take_button_press(), None);
    let p = l.place(3).unwrap();
    g.press(&l, &[], p.label.x + 1.0, p.row.cy(), Mods::default(), 1);
    g.key(&KeyName::Enter, Mods::default());
    assert_eq!(g.take_button_press(), None);
    // Ctrl+C still copies on the row with a button.
    let p = l.place(1).unwrap();
    g.press(&l, &[], p.label.x + 1.0, p.row.cy(), Mods::default(), 1);
    assert!(
        matches!(g.key(&KeyName::Char('c'), CTRL), Some(Action::Copy(s)) if s == "jane@example.com")
    );
}

#[test]
fn on_a_link_row_enter_follows_the_link_and_only_ctrl_enter_presses_the_button() {
    let mut g = card();
    g.set_link(1, true);
    let l = measured(&g);
    let p = l.place(1).unwrap();
    g.press(&l, &[], p.label.x + 1.0, p.row.cy(), Mods::default(), 1);
    g.key(&KeyName::Enter, Mods::default());
    assert_eq!(
        (g.take_link_click(), g.take_button_press()),
        (Some(1), None)
    );
    g.key(
        &KeyName::Enter,
        Mods {
            ctrl: true,
            ..Mods::default()
        },
    );
    assert_eq!(
        (g.take_link_click(), g.take_button_press()),
        (None, Some(1))
    );
}

#[test]
fn taking_a_button_away_drops_its_hover_and_a_press_waiting() {
    let mut g = card();
    let l = measured(&g);
    let r = g.parts(&l, 1).button.unwrap();
    g.hover(&l, r.cx(), r.cy());
    g.press(&l, &[], r.cx(), r.cy(), Mods::default(), 1);
    g.release();
    g.set_button(1, None);
    assert_eq!(g.take_button_press(), None);
    assert!(!g.clear_hover());
    assert_eq!(g.button_name(1), None);
}

#[test]
fn row_part_calls_take_nonsense_without_panicking() {
    let mut g = card();
    for entry in [0, 99, usize::MAX] {
        g.set_lead_icon(entry, Some(MAIL));
        g.set_note(entry, "x");
        g.set_button(entry, Some(IconButton::new(MAIL, "x")));
    }
    assert_eq!(g.lead_icon(0), None, "a heading takes no parts");
    assert_eq!(g.note(99), "");
    assert_eq!(g.button_name(0), None);
    let l = measured(&g);
    for (x, y) in [(f32::NAN, f32::NAN), (f32::INFINITY, 0.0), (-1.0, -1.0)] {
        assert_eq!(g.button_at(&l, x, y), None);
    }
    assert_eq!(g.parts(&Layout::default(), 1), RowParts::default());
    let built = g
        .clone()
        .with_lead_icon(3, MAIL)
        .with_note(3, "a\nb")
        .with_button(3, IconButton::new(MAIL, ""));
    assert_eq!(built.note(3), "a\nb");
    assert_eq!(g.note(1), "work");
    assert_eq!(g.lead_icon(1), Some(MAIL));
}

/// The specimen's contact card.
fn contact() -> PropGrid {
    let mut g = PropGrid::new().with_overflow(Overflow::Ellipsis);
    g.heading("Jane Doe");
    let rows = [
        ("Email", "jane.doe@example.com", "work"),
        ("Email", "jane@personal-mail.example.org", "home"),
        ("Phone", "+90 555 000 00 00", "mobile"),
    ];
    for (label, value, note) in rows {
        let r = g.row(label, value);
        g.set_lead_icon(r, Some(MAIL));
        g.set_note(r, note);
        g.set_button(r, Some(IconButton::new(crate::glyph::COPY, "Copy")));
    }
    g.row("City", "Ankara");
    g
}

#[test]
#[ignore]
fn propgrid_parts_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    for (scale, file) in [(1.0, "propgrid-parts.png"), (1.5, "propgrid-parts-150.png")] {
        let (w, h) = (790.0, 280.0);
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (k, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            let oy = k as f32 * h / 2.0;
            p.fill(Rect::new(0.0, oy, w, h / 2.0), pal.page);
            // At rest and wide; the button hovered and wide; narrow, the button pressed.
            for (c, (state, x, width)) in [
                ("rest", 10.0, 330.0),
                ("hover", 360.0, 230.0),
                ("narrow", 600.0, 170.0),
            ]
            .into_iter()
            .enumerate()
            {
                let _ = c;
                let mut g = contact();
                let l = measure(&mut p, pal, &g, x, oy + 10.0, width);
                let r = g.parts(&l, 1).button.unwrap();
                if state != "rest" {
                    g.hover(&l, r.cx(), r.cy());
                }
                if state == "narrow" {
                    g.press(&l, &[], r.cx(), r.cy(), Mods::default(), 1);
                }
                draw(&mut p, pal, &g, &l, true);
            }
        }
        bmp.write_png(&out.join(file)).unwrap();
    }
}

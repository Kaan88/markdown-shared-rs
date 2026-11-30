//! Tests of the label and value grid. The sheet is `cargo test -p mdshared-ui propgrid_sheet --
//! --ignored`, which writes `target/specimen/propgrid.png` and `propgrid-150.png`.

use super::*;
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

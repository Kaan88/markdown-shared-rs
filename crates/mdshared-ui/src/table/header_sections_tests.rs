//! Acceptance 4, the recipe: a table header over a [`Sections`](crate::sections::Sections) body
//! keeps its columns aligned with the rows while groups collapse and the list scrolls.
//! `cargo test -p mdshared-ui table::header_sections_tests`.

use super::*;
use crate::sections::{Entry, Sections};

/// The overlay scrollbar's width, which the recipe keeps clear of the columns.
const GUTTER: f32 = 12.0;

fn programs(area: Rect) -> (Table, Sections) {
    let mut t = Table::new(vec![
        check_column(0),
        Column::new(1, "Name", 160.0).flex(1.0),
        Column::new(2, "Size", 90.0).align(Align::Right),
        Column::new(3, "Installed", 108.0),
    ]);
    // One layout for the header and every row, short of the scrollbar's gutter.
    t.layout(area.w - GUTTER);
    let mut s = Sections::new(area.h, 30.0);
    for rows in [8, 12, 6] {
        s.add_group(rows, Some(26.0));
    }
    (t, s)
}

fn assert_aligned(t: &Table, s: &Sections, area: Rect) {
    let header = Rect::new(area.x, area.y - HEADER_H, area.w, HEADER_H);
    let visible = s.visible();
    assert!(!visible.is_empty());
    for i in visible {
        let row = s.rect(area, i);
        for k in 0..t.columns().len() {
            let (a, h) = (t.cell(row, k), t.cell(header, k));
            assert_eq!((a.x, a.w), (h.x, h.w), "entry {i} column {k}");
        }
        // A group's heading spans the row; its rectangle is the row's.
        if matches!(s.entry(i), Some(Entry::Heading(_))) {
            assert_eq!((row.x, row.w), (area.x, area.w));
        }
    }
}

#[test]
fn columns_stay_aligned_at_every_scroll_offset() {
    let area = Rect::new(20.0, 100.0, 500.0, 260.0);
    let (t, mut s) = programs(area);
    assert_aligned(&t, &s, area);
    let mut offset = 0.0;
    while offset <= s.max_scroll() + 40.0 {
        s.scroll = offset;
        assert_aligned(&t, &s, area);
        offset += 37.0;
    }
}

#[test]
fn columns_stay_aligned_after_a_group_collapses_and_opens_again() {
    let area = Rect::new(20.0, 100.0, 500.0, 260.0);
    let (t, mut s) = programs(area);
    s.scroll = 120.0;
    assert!(s.set_collapsed(0, true));
    assert_aligned(&t, &s, area);
    s.scroll = s.max_scroll();
    assert_aligned(&t, &s, area);
    assert!(s.set_collapsed(1, true));
    s.scroll = 0.0;
    assert_aligned(&t, &s, area);
    assert!(s.set_collapsed(0, false) && s.set_collapsed(1, false));
    assert_aligned(&t, &s, area);
}

#[test]
fn a_sideways_offset_moves_the_header_and_the_rows_equally() {
    let (t, mut s) = programs(Rect::new(0.0, 100.0, 500.0, 260.0));
    s.scroll = 90.0;
    let base = Rect::new(20.0, 100.0, 500.0, 260.0);
    for dx in [0.0, -13.0, -40.0, 25.0] {
        let area = Rect::new(base.x + dx, base.y, base.w, base.h);
        assert_aligned(&t, &s, area);
        let header = Rect::new(area.x, area.y - HEADER_H, area.w, HEADER_H);
        let row = s.rect(area, s.visible()[0]);
        for k in 0..t.columns().len() {
            let at_base = t.cell(Rect::new(base.x, 0.0, 0.0, 0.0), k);
            // Each cell is where it was, shifted by exactly the offset.
            assert_eq!(t.cell(header, k).x, at_base.x + dx);
            assert_eq!(t.cell(row, k).x, at_base.x + dx);
        }
    }
}

#[test]
fn the_scrollbar_track_lies_in_the_gutter_clear_of_the_columns() {
    for (x, w) in [(20.0, 500.0), (0.0, 640.0), (-30.0, 420.0)] {
        let area = Rect::new(x, 100.0, w, 260.0);
        let (t, mut s) = programs(area);
        assert_eq!(t.width(), area.w - GUTTER);
        for scroll in [0.0, 60.0, s.max_scroll()] {
            s.scroll = scroll;
            let (track, _thumb) = s.thumb(area).expect("the list is taller than its view");
            assert!(
                track.x >= area.x + t.width(),
                "track at {} over the columns",
                track.x
            );
            assert_eq!(track.right(), area.right());
        }
    }
}

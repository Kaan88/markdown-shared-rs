//! Acceptance 1, the hit: [`header_check_hit`] never answers where a press would resize, and a
//! press where it is true sorts and resizes nothing.
//! `cargo test -p mdshared-ui table::header_check_hit_tests`.

use super::*;

const HEADER: Rect = Rect::new(20.0, 50.0, 400.0, HEADER_H);

/// Purge's shape: the check column first, 38 wide, then titles.
fn purge() -> Table {
    let mut t = Table::new(vec![
        Column {
            width: 38.0,
            min: 38.0,
            ..check_column(0)
        },
        Column::new(1, "Name", 160.0).flex(1.0),
        Column::new(2, "Size", 90.0),
    ]);
    t.layout(400.0);
    t
}

/// A check column after a resizable one.
fn after_a_resizable_column() -> Table {
    let mut t = Table::new(vec![
        Column::new(1, "Name", 120.0),
        check_column(0),
        Column::new(2, "Size", 90.0),
    ]);
    t.layout(400.0);
    t
}

#[test]
fn the_hit_is_true_at_the_centre_and_the_right_edge_of_a_check_column_at_index_0() {
    let t = purge();
    let cell = t.cell(HEADER, 0);
    assert_eq!(cell.w, 38.0);
    assert!(header_check_hit(&t, HEADER, 0, cell.cx(), cell.cy()));
    assert!(header_check_hit(&t, HEADER, 0, cell.x, cell.y));
    // The last pixel of the cell; the check column cannot be resized, so no grip is there.
    assert!(header_check_hit(
        &t,
        HEADER,
        0,
        cell.right() - 0.5,
        cell.cy()
    ));
    // The next column's title is not the box.
    assert!(!header_check_hit(
        &t,
        HEADER,
        0,
        cell.right() + 0.5,
        cell.cy()
    ));
    assert!(!header_check_hit(&t, HEADER, 1, cell.cx(), cell.cy()));
}

#[test]
fn the_hit_is_false_within_the_grip_of_a_resizable_left_neighbour() {
    let t = after_a_resizable_column();
    let cell = t.cell(HEADER, 1);
    assert!(header_check_hit(&t, HEADER, 1, cell.cx(), cell.cy()));
    // The grip reaches EDGE_GRIP into the cell; the press there is an edge's, not the box's.
    for dx in [0.0, 1.0, EDGE_GRIP] {
        let x = cell.x + dx;
        assert_eq!(t.hit(HEADER, x, cell.cy()), Some(HeaderHit::Edge(0)));
        assert!(!header_check_hit(&t, HEADER, 1, x, cell.cy()), "{dx} in");
    }
    // Just clear of the grip it is the box again.
    assert!(header_check_hit(
        &t,
        HEADER,
        1,
        cell.x + EDGE_GRIP + 0.5,
        cell.cy()
    ));
}

#[test]
fn the_hit_is_false_outside_the_header_and_for_nonsense() {
    let t = purge();
    let cell = t.cell(HEADER, 0);
    assert!(!header_check_hit(&t, HEADER, 0, cell.cx(), HEADER.y - 0.5));
    assert!(!header_check_hit(&t, HEADER, 0, cell.cx(), HEADER.bottom()));
    assert!(!header_check_hit(&t, HEADER, 0, f32::NAN, cell.cy()));
    assert!(!header_check_hit(&t, HEADER, 0, cell.cx(), f32::NAN));
    assert!(!header_check_hit(&t, HEADER, 0, f32::INFINITY, cell.cy()));
    assert!(!header_check_hit(&t, HEADER, 9, cell.cx(), cell.cy()));
    let bad = Rect::new(f32::NAN, 0.0, 400.0, HEADER_H);
    assert!(!header_check_hit(&t, bad, 0, 10.0, 10.0));
    assert!(!header_check_hit(
        &Table::new(vec![]),
        HEADER,
        0,
        30.0,
        60.0
    ));
}

#[test]
fn the_hit_is_false_while_an_edge_is_in_hand_wherever_the_pointer_is() {
    let mut t = after_a_resizable_column();
    let edge = t.cell(HEADER, 0).right();
    assert_eq!(t.press(HEADER, edge, 60.0), Some(HeaderHit::Edge(0)));
    assert_eq!(t.dragging(), Some(0));
    let cell = t.cell(HEADER, 1);
    assert!(!header_check_hit(&t, HEADER, 1, cell.cx(), cell.cy()));
    assert!(t.release());
    let cell = t.cell(HEADER, 1);
    assert!(header_check_hit(&t, HEADER, 1, cell.cx(), cell.cy()));
}

#[test]
fn a_press_where_the_hit_is_true_changes_neither_the_sort_nor_the_widths() {
    for mut t in [purge(), after_a_resizable_column()] {
        t.set_sort(Some(Sort {
            column: 2,
            descending: true,
        }));
        let k = t.columns().iter().position(|c| c.id == 0).unwrap();
        let cell = t.cell(HEADER, k);
        let (sort, setting, spans) = (t.sort(), t.to_setting(), t.spans().to_vec());
        for (x, y) in [
            (cell.cx(), cell.cy()),
            (cell.right() - 0.5, cell.y + 1.0),
            (cell.x + EDGE_GRIP + 0.5, cell.bottom() - 0.5),
        ] {
            assert!(header_check_hit(&t, HEADER, k, x, y), "at {x},{y}");
            // Passing it on anyway: a title press that changes nothing, and no sort for an
            // unsortable column.
            assert_eq!(t.press(HEADER, x, y), Some(HeaderHit::Title(k)));
            assert!(!t.release());
            assert_eq!(t.toggle_sort(k), None);
            assert_eq!(t.sort(), sort);
            assert_eq!(t.to_setting(), setting);
            assert_eq!(t.spans(), &spans[..]);
        }
    }
}

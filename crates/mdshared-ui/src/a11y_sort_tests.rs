//! Acceptance 3: [`set_sort`] gives a node a sort direction, on a column header and on the
//! button a header that sorts is. `cargo test -p mdshared-ui --features a11y a11y::sort_tests`.

use super::*;

const R: Rect = Rect {
    x: 0.0,
    y: 0.0,
    w: 90.0,
    h: 30.0,
};

#[test]
fn set_sort_gives_ascending_descending_and_none_on_a_column_header_and_on_a_button() {
    let nodes: [fn() -> Node; 2] = [
        || column_header("Size", "SizeColumn", R),
        || button("Sort by Size", "SortSize", R, false),
    ];
    for make in nodes {
        let mut n = make();
        assert_eq!(n.sort_direction(), None);
        set_sort(&mut n, Some(false));
        assert_eq!(n.sort_direction(), Some(SortDirection::Ascending));
        set_sort(&mut n, Some(true));
        assert_eq!(n.sort_direction(), Some(SortDirection::Descending));
        set_sort(&mut n, Some(false));
        assert_eq!(n.sort_direction(), Some(SortDirection::Ascending));
        set_sort(&mut n, None);
        assert_eq!(n.sort_direction(), None);
        // Clearing a header that was never sorted is harmless.
        set_sort(&mut n, None);
        assert_eq!(n.sort_direction(), None);
    }
}

#[test]
fn set_sort_changes_nothing_else_of_the_node() {
    let mut b = button("Sort by Size", "SortSize", R, false);
    let before = (b.role(), b.label().map(str::to_owned), b.bounds());
    assert!(b.supports_action(Action::Click));
    set_sort(&mut b, Some(true));
    assert_eq!((b.role(), b.label().map(str::to_owned), b.bounds()), before);
    assert!(b.supports_action(Action::Click));
    // The header tick next to it is a mixed check box, and a sort direction is not its business.
    let tick = check_box("Select all in this list", "SelectAll", R, None, false);
    assert_eq!(
        (tick.role(), tick.toggled()),
        (Role::CheckBox, Some(Toggled::Mixed))
    );
    assert_eq!(tick.sort_direction(), None);
}

#[test]
fn the_sense_of_the_bool_is_that_of_a_tables_sort() {
    let sort = crate::table::Sort {
        column: 2,
        descending: true,
    };
    let mut n = column_header("Size", "SizeColumn", R);
    set_sort(&mut n, Some(sort.descending));
    assert_eq!(n.sort_direction(), Some(SortDirection::Descending));
}

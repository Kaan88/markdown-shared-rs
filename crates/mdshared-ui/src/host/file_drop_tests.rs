use super::*;
use std::path::PathBuf;

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

#[test]
fn a_batch_gives_all_its_files_in_order_as_one_drop_and_is_then_empty() {
    let mut b = DropBatch::default();
    b.push(p("a"), || Some((1.0, 2.0)));
    b.push(p("b"), || panic!("only the first file reads the point"));
    b.push(p("c"), || panic!("only the first file reads the point"));
    let d = b.take().unwrap();
    assert_eq!(d.paths, vec![p("a"), p("b"), p("c")]);
    assert_eq!(d.at, Some((1.0, 2.0)));
    assert_eq!(b.take(), None);
}

#[test]
fn an_empty_batch_gives_no_drop() {
    assert_eq!(DropBatch::default().take(), None);
}

#[test]
fn two_drops_in_separate_turns_give_two_drops_each_with_its_own_point() {
    let mut b = DropBatch::default();
    b.push(p("a"), || Some((5.0, 6.0)));
    let first = b.take().unwrap();
    b.push(p("b"), || None);
    b.push(p("c"), || Some((9.0, 9.0)));
    let second = b.take().unwrap();
    assert_eq!((first.paths, first.at), (vec![p("a")], Some((5.0, 6.0))));
    assert_eq!((second.paths, second.at), (vec![p("b"), p("c")], None));
}

#[test]
fn a_point_in_device_px_becomes_logical_px_by_the_scale() {
    assert_eq!(
        client_point((150, 90), (800, 600), 1.5),
        Some((100.0, 60.0))
    );
    assert_eq!(client_point((0, 0), (800, 600), 1.0), Some((0.0, 0.0)));
    assert_eq!(
        client_point((799, 599), (800, 600), 2.0),
        Some((399.5, 299.5))
    );
}

#[test]
fn a_point_outside_the_client_area_is_none() {
    for c in [(-1, 10), (10, -1), (800, 10), (10, 600), (900, 700)] {
        assert_eq!(client_point(c, (800, 600), 1.0), None, "{c:?}");
    }
}

#[test]
fn nonsense_sizes_and_scales_give_none() {
    assert_eq!(client_point((0, 0), (0, 0), 1.0), None);
    for s in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(client_point((1, 1), (10, 10), s), None);
    }
}

#[cfg(not(windows))]
#[test]
fn off_windows_the_point_is_not_read() {
    assert_eq!(read_point(Some(1), 1.0), None);
    assert_eq!(read_point(None, 1.0), None);
}

#[cfg(windows)]
#[test]
fn on_windows_no_window_handle_gives_no_point() {
    assert_eq!(read_point(None, 1.0), None);
}

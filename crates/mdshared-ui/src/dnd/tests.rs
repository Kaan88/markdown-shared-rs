use super::place::{LINE, in_grid, in_rows, in_sections};
use super::*;
use crate::anim::{Clock, ManualClock, Policy};
use crate::gfx::{Gfx, Rgb};
use crate::grid::Grid;
use crate::rows::Rows;
use crate::sections::Sections;
use crate::theme::LIGHT;
use mdshared_text::Bitmap;

/// A small LCG with a fixed seed: the same "random" input every run.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

const ROW: Rect = Rect::new(0.0, 20.0, 200.0, 20.0);

fn dragging() -> Drag<usize, &'static str> {
    let mut d = Drag::new();
    d.press(10.0, 30.0, 1, ROW);
    assert_eq!(d.move_to(30.0, 30.0), Step::Started);
    d
}

// ---- the drag ----

#[test]
fn a_drag_starts_only_once_the_pointer_is_more_than_the_threshold_across_or_down() {
    let mut d: Drag<usize, ()> = Drag::new();
    d.press(10.0, 10.0, 7, ROW);
    assert!(d.is_pressed() && !d.is_dragging());
    assert_eq!(d.move_to(13.0, 12.0), Step::Nothing);
    // Exactly the threshold is still a click: the system's square, not a circle.
    assert_eq!(d.move_to(14.0, 14.0), Step::Nothing);
    assert_eq!(d.move_to(6.0, 6.0), Step::Nothing);
    assert!(!d.is_dragging());
    assert_eq!(d.source(), None);
    assert_eq!(d.move_to(10.0, 14.5), Step::Started);
    assert!(d.is_dragging());
    assert_eq!(d.source(), Some(&7));
    assert_eq!(
        d.move_to(10.0, 10.0),
        Step::Moved,
        "back inside goes on dragging"
    );
    assert_eq!(d.pointer(), Some((10.0, 10.0)));
}

#[test]
fn a_press_released_within_the_threshold_is_a_click_on_its_source() {
    let mut d: Drag<usize, ()> = Drag::new();
    d.press(10.0, 10.0, 3, ROW);
    d.move_to(12.0, 11.0);
    assert_eq!(d.release(), Release::Click(3));
    assert!(!d.is_pressed());
    assert_eq!(d.release(), Release::Nothing, "the press is gone");
}

#[test]
fn a_release_on_a_target_drops_onto_it() {
    let mut d = dragging();
    assert!(d.set_target(Some("folder")));
    assert_eq!(
        d.release(),
        Release::Drop {
            source: 1,
            target: "folder"
        }
    );
    assert!(!d.is_dragging());
}

#[test]
fn a_release_outside_every_target_cancels() {
    let mut d = dragging();
    assert_eq!(d.release(), Release::Cancel(1));
    // A target the pointer left no longer counts.
    let mut d = dragging();
    d.set_target(Some("folder"));
    assert!(d.set_target(None));
    assert_eq!(d.release(), Release::Cancel(1));
}

#[test]
fn escape_cancels_a_drag_and_the_release_after_it_does_nothing() {
    let mut d = dragging();
    d.set_target(Some("folder"));
    assert_eq!(d.cancel(), Some(1));
    assert!(!d.is_dragging() && !d.is_pressed());
    assert_eq!(d.target(), None);
    assert_eq!(d.image(), None);
    assert_eq!(d.release(), Release::Nothing);
    assert_eq!(d.cancel(), None, "nothing left to cancel");
    // A press not yet a drag is cancelled the same way, and no click comes of it.
    let mut d: Drag<usize, ()> = Drag::new();
    d.press(0.0, 0.0, 4, ROW);
    assert_eq!(d.cancel(), Some(4));
    assert_eq!(d.release(), Release::Nothing);
}

#[test]
fn the_lit_target_changes_only_when_a_different_one_is_set() {
    let mut d = dragging();
    assert!(!d.set_target(None), "no target was none already");
    assert!(d.set_target(Some("inbox")));
    assert!(
        !d.set_target(Some("inbox")),
        "the same target again changes nothing"
    );
    assert!(d.is_target(&"inbox") && !d.is_target(&"sent"));
    assert!(d.set_target(Some("sent")));
    assert!(d.is_target(&"sent") && !d.is_target(&"inbox"));
    assert_eq!(d.target(), Some(&"sent"));
}

#[test]
fn a_target_set_before_the_drag_started_is_ignored() {
    let mut d: Drag<usize, &str> = Drag::new();
    assert!(!d.set_target(Some("inbox")));
    d.press(0.0, 0.0, 0, ROW);
    assert!(!d.set_target(Some("inbox")));
    assert_eq!(d.target(), None);
    d.move_to(20.0, 0.0);
    assert_eq!(d.target(), None, "the drag starts with no target");
}

#[test]
fn the_image_follows_the_pointer_from_where_the_source_was_pressed() {
    let mut d = dragging();
    // Pressed at (10, 30) on ROW at (0, 20); now at (30, 30).
    let img = d.image().unwrap();
    assert_eq!(img.rect, Rect::new(20.0, 20.0, 200.0, 20.0));
    assert_eq!(img.opacity, IMAGE_OPACITY_NO_TARGET);
    d.move_to(15.0, 100.0);
    d.set_target(Some("inbox"));
    let img = d.image().unwrap();
    assert_eq!(img.rect, Rect::new(5.0, 90.0, 200.0, 20.0));
    assert_eq!(img.opacity, IMAGE_OPACITY);
    let mut idle: Drag<usize, ()> = Drag::new();
    assert_eq!(idle.image(), None);
    idle.press(0.0, 0.0, 0, ROW);
    assert_eq!(idle.image(), None, "no image before the drag starts");
}

#[test]
fn the_threshold_can_be_set_and_nonsense_gives_a_sensible_one() {
    assert_eq!(Drag::<(), ()>::new().threshold(), THRESHOLD);
    assert_eq!(Drag::<(), ()>::default().threshold(), THRESHOLD);
    assert_eq!(Drag::<(), ()>::new().with_threshold(8.0).threshold(), 8.0);
    assert_eq!(Drag::<(), ()>::new().with_threshold(-3.0).threshold(), 0.0);
    assert_eq!(
        Drag::<(), ()>::new().with_threshold(f32::NAN).threshold(),
        THRESHOLD
    );
    let mut d: Drag<(), ()> = Drag::new().with_threshold(0.0);
    d.press(5.0, 5.0, (), ROW);
    assert_eq!(d.move_to(5.0, 5.0), Step::Nothing, "no movement is no drag");
    assert_eq!(d.move_to(5.1, 5.0), Step::Started);
    let mut d: Drag<(), ()> = Drag::new().with_threshold(f32::INFINITY);
    d.press(5.0, 5.0, (), ROW);
    assert_eq!(d.move_to(1e30, 1e30), Step::Nothing);
}

#[test]
fn points_and_rectangles_that_are_not_numbers_do_not_start_or_move_a_drag() {
    let mut d: Drag<usize, ()> = Drag::new();
    d.press(f32::NAN, 0.0, 1, ROW);
    assert!(!d.is_pressed());
    d.press(0.0, f32::INFINITY, 1, ROW);
    assert!(!d.is_pressed());
    d.press(0.0, 0.0, 1, ROW);
    assert_eq!(d.move_to(f32::NAN, 50.0), Step::Nothing);
    assert_eq!(d.move_to(50.0, f32::NEG_INFINITY), Step::Nothing);
    assert!(!d.is_dragging());
    d.move_to(50.0, 0.0);
    assert_eq!(d.move_to(f32::NAN, f32::NAN), Step::Nothing);
    assert_eq!(
        d.pointer(),
        Some((50.0, 0.0)),
        "the last real point is kept"
    );
    // A source rectangle that is not finite gives an image of no size at the pointer.
    let mut d: Drag<usize, ()> = Drag::new();
    d.press(10.0, 10.0, 1, Rect::new(f32::NAN, 0.0, f32::INFINITY, 5.0));
    d.move_to(30.0, 10.0);
    assert_eq!(d.image().unwrap().rect, Rect::new(30.0, 10.0, 0.0, 0.0));
    // A negative size is none.
    let mut d: Drag<usize, ()> = Drag::new();
    d.press(0.0, 0.0, 1, Rect::new(0.0, 0.0, -5.0, -5.0));
    d.move_to(10.0, 0.0);
    assert_eq!(d.image().unwrap().rect, Rect::new(10.0, 0.0, 0.0, 0.0));
}

#[test]
fn a_new_press_replaces_a_drag_left_behind() {
    let mut d = dragging();
    d.set_target(Some("inbox"));
    d.press(0.0, 0.0, 9, ROW);
    assert!(!d.is_dragging());
    assert_eq!(d.release(), Release::Click(9));
}

#[test]
fn the_drag_agrees_with_a_plain_account_of_random_presses_moves_and_releases() {
    // The account: idle, armed at a point, or dragging with a target or none.
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Plain {
        Idle,
        Armed(u64, (f32, f32)),
        Dragging(u64, Option<u64>),
    }
    let mut rng = Lcg(42);
    let mut d: Drag<u64, u64> = Drag::new();
    let mut plain = Plain::Idle;
    for _ in 0..5000 {
        match rng.below(5) {
            0 => {
                let (x, y, s) = (rng.below(100) as f32, rng.below(100) as f32, rng.below(9));
                d.press(x, y, s, ROW);
                plain = Plain::Armed(s, (x, y));
            }
            1 => {
                let (x, y) = (rng.below(100) as f32, rng.below(100) as f32);
                let step = d.move_to(x, y);
                let want = match plain {
                    Plain::Idle => Step::Nothing,
                    Plain::Armed(s, from) => {
                        if (x - from.0).abs() > THRESHOLD || (y - from.1).abs() > THRESHOLD {
                            plain = Plain::Dragging(s, None);
                            Step::Started
                        } else {
                            Step::Nothing
                        }
                    }
                    Plain::Dragging(..) => Step::Moved,
                };
                assert_eq!(step, want);
            }
            2 => {
                let t = rng.below(4);
                let t = (t < 3).then_some(t);
                let changed = d.set_target(t);
                let want = match &mut plain {
                    Plain::Dragging(_, old) => {
                        let c = *old != t;
                        *old = t;
                        c
                    }
                    _ => false,
                };
                assert_eq!(changed, want);
            }
            3 => {
                let want = match plain {
                    Plain::Idle => Release::Nothing,
                    Plain::Armed(s, _) => Release::Click(s),
                    Plain::Dragging(s, Some(t)) => Release::Drop {
                        source: s,
                        target: t,
                    },
                    Plain::Dragging(s, None) => Release::Cancel(s),
                };
                assert_eq!(d.release(), want);
                plain = Plain::Idle;
            }
            _ => {
                let want = match plain {
                    Plain::Idle => None,
                    Plain::Armed(s, _) | Plain::Dragging(s, _) => Some(s),
                };
                assert_eq!(d.cancel(), want);
                plain = Plain::Idle;
            }
        }
        assert_eq!(d.is_dragging(), matches!(plain, Plain::Dragging(..)));
        assert_eq!(d.is_pressed(), plain != Plain::Idle);
    }
}

// ---- places in rows ----

const AREA: Rect = Rect::new(0.0, 0.0, 200.0, 100.0);

#[test]
fn in_rows_the_top_half_of_a_row_is_before_it_and_the_bottom_half_before_the_next() {
    let rows = Rows::new(20.0, 100.0, 5);
    let at = |y| in_rows(&rows, AREA, 50.0, y, false).unwrap();
    assert_eq!(at(25.0).place, Place::Before(1));
    assert_eq!(at(29.9).place, Place::Before(1));
    assert_eq!(at(30.0).place, Place::Before(2));
    assert_eq!(at(39.0).place, Place::Before(2));
    // The insert line is centred on the boundary and as wide as the list.
    assert_eq!(
        at(35.0).mark,
        Rect::new(0.0, 40.0 - LINE / 2.0, 200.0, LINE)
    );
    assert_eq!(at(2.0).mark, Rect::new(0.0, -LINE / 2.0, 200.0, LINE));
}

#[test]
fn in_rows_a_target_that_takes_things_into_it_has_its_middle_half_onto_it() {
    let rows = Rows::new(20.0, 100.0, 5);
    let at = |y| in_rows(&rows, AREA, 50.0, y, true).unwrap();
    assert_eq!(at(20.0).place, Place::Before(1));
    assert_eq!(at(24.9).place, Place::Before(1));
    assert_eq!(at(25.0).place, Place::Onto(1));
    assert_eq!(at(34.9).place, Place::Onto(1));
    assert_eq!(at(35.0).place, Place::Before(2));
    // Onto lights the row itself.
    assert_eq!(at(30.0).mark, rows.rect(AREA, 1));
}

#[test]
fn in_rows_below_the_last_row_is_after_it_and_an_empty_list_takes_a_first_row() {
    let rows = Rows::new(20.0, 100.0, 3);
    let s = in_rows(&rows, AREA, 50.0, 90.0, true).unwrap();
    assert_eq!(s.place, Place::Before(3));
    assert_eq!(s.mark, Rect::new(0.0, 60.0 - LINE / 2.0, 200.0, LINE));
    let empty = Rows::new(20.0, 100.0, 0);
    assert_eq!(
        in_rows(&empty, AREA, 50.0, 50.0, true).unwrap().place,
        Place::Before(0)
    );
}

#[test]
fn in_rows_the_scroll_is_taken_into_account() {
    let mut rows = Rows::new(20.0, 100.0, 50);
    rows.scroll = 30.0;
    // y 5 is content 35: row 1's bottom half.
    let s = in_rows(&rows, AREA, 50.0, 5.0, false).unwrap();
    assert_eq!(s.place, Place::Before(2));
    assert_eq!(s.mark.y, 40.0 - 30.0 - LINE / 2.0);
}

#[test]
fn in_rows_agrees_with_row_at_for_random_points() {
    let mut rng = Lcg(3);
    for _ in 0..2000 {
        let mut rows = Rows::new(1.0 + rng.below(40) as f32, 100.0, rng.below(30) as usize);
        rows.scroll = rng.below(200) as f32;
        let (x, y) = (rng.below(220) as f32, rng.below(120) as f32 - 10.0);
        let got = in_rows(&rows, AREA, x, y, false);
        if !AREA.contains(x, y) {
            assert_eq!(got, None);
            continue;
        }
        let got = got.unwrap().place;
        match rows.row_at(AREA, x, y) {
            Some(i) => assert!(got == Place::Before(i) || got == Place::Before(i + 1)),
            None => assert_eq!(got, Place::Before(rows.count)),
        }
    }
}

#[test]
fn in_rows_answers_nothing_outside_the_area_or_for_nonsense() {
    let rows = Rows::new(20.0, 100.0, 5);
    assert_eq!(in_rows(&rows, AREA, 250.0, 10.0, false), None);
    assert_eq!(in_rows(&rows, AREA, 10.0, -1.0, false), None);
    assert_eq!(in_rows(&rows, AREA, f32::NAN, 10.0, false), None);
    assert_eq!(in_rows(&rows, AREA, 10.0, f32::INFINITY, false), None);
    for h in [0.0, -5.0, f32::NAN, f32::INFINITY] {
        let rows = Rows::new(h, 100.0, 5);
        assert_eq!(in_rows(&rows, AREA, 10.0, 10.0, true), None);
    }
    let zero = Rect::new(0.0, 0.0, 0.0, 0.0);
    assert_eq!(in_rows(&rows, zero, 0.0, 0.0, false), None);
    let mut rows = Rows::new(20.0, 100.0, 5);
    rows.scroll = f32::NAN;
    assert_eq!(in_rows(&rows, AREA, 10.0, 10.0, false), None);
}

// ---- places in sections ----

/// Two groups, each a heading 30 tall and two rows 20 tall: entries 0 (heading, 0..30), 1
/// (30..50), 2 (50..70), 3 (heading, 70..100), 4 (100..120), 5 (120..140).
fn two_groups() -> Sections {
    let mut s = Sections::new(200.0, 20.0);
    s.sticky_headings = true;
    s.add_group(2, Some(30.0));
    s.add_group(2, Some(30.0));
    s
}

const TALL: Rect = Rect::new(0.0, 0.0, 200.0, 200.0);

#[test]
fn in_sections_rows_split_into_before_and_after_like_rows() {
    let s = two_groups();
    let at = |y| in_sections(&s, TALL, 10.0, y, false).unwrap();
    assert_eq!(at(35.0).place, Place::Before(1));
    assert_eq!(
        at(35.0).mark,
        Rect::new(0.0, 30.0 - LINE / 2.0, 200.0, LINE)
    );
    assert_eq!(at(45.0).place, Place::Before(2));
    // The last row's bottom half is before the next heading: the end of the first group.
    let end = at(65.0);
    assert_eq!(end.place, Place::Before(3));
    assert_eq!(end.mark, Rect::new(0.0, 70.0 - LINE / 2.0, 200.0, LINE));
}

#[test]
fn in_sections_a_row_that_takes_things_into_it_has_its_middle_onto_it() {
    let s = two_groups();
    let at = |y| in_sections(&s, TALL, 10.0, y, true).unwrap();
    assert_eq!(at(34.0).place, Place::Before(1));
    assert_eq!(at(40.0).place, Place::Onto(1));
    assert_eq!(at(40.0).mark, s.rect(TALL, 1));
    assert_eq!(at(46.0).place, Place::Before(2));
}

#[test]
fn in_sections_a_heading_is_the_start_of_its_group_or_onto_the_group() {
    let s = two_groups();
    let start = in_sections(&s, TALL, 10.0, 80.0, false).unwrap();
    assert_eq!(start.place, Place::Before(4));
    assert_eq!(start.mark, Rect::new(0.0, 100.0 - LINE / 2.0, 200.0, LINE));
    let onto = in_sections(&s, TALL, 10.0, 72.0, true).unwrap();
    assert_eq!(onto.place, Place::Onto(3));
    assert_eq!(onto.mark, s.rect(TALL, 3));
}

#[test]
fn in_sections_a_collapsed_groups_heading_still_takes_a_first_row() {
    let mut s = two_groups();
    s.set_collapsed(0, true);
    // Heading 0 at 0..30, heading 3 at 30..60.
    assert_eq!(
        in_sections(&s, TALL, 10.0, 10.0, false).unwrap().place,
        Place::Before(1)
    );
    assert_eq!(
        in_sections(&s, TALL, 10.0, 40.0, false).unwrap().place,
        Place::Before(4)
    );
}

#[test]
fn in_sections_below_the_last_entry_is_after_it_and_an_empty_list_takes_a_first() {
    let s = two_groups();
    let end = in_sections(&s, TALL, 10.0, 170.0, true).unwrap();
    assert_eq!(end.place, Place::Before(6));
    assert_eq!(end.mark, Rect::new(0.0, 140.0 - LINE / 2.0, 200.0, LINE));
    let empty = Sections::new(200.0, 20.0);
    let s = in_sections(&empty, TALL, 10.0, 10.0, true).unwrap();
    assert_eq!(s.place, Place::Before(0));
    assert_eq!(s.mark.y, -LINE / 2.0);
}

#[test]
fn in_sections_the_sticky_heading_is_its_group_where_it_is_drawn() {
    let mut s = two_groups();
    s.view = 60.0;
    s.scroll = 40.0;
    let area = Rect::new(0.0, 0.0, 200.0, 60.0);
    // Heading 0 sticks at the top (0..30); row 1 is under it.
    let (h, r) = s.sticky(area).unwrap();
    assert_eq!((h, r.y), (0, 0.0));
    let onto = in_sections(&s, area, 10.0, 10.0, true).unwrap();
    assert_eq!(onto.place, Place::Onto(0));
    assert_eq!(onto.mark, r);
    let start = in_sections(&s, area, 10.0, 10.0, false).unwrap();
    assert_eq!(start.place, Place::Before(1));
    assert_eq!(start.mark.y, r.bottom() - LINE / 2.0);
}

#[test]
fn in_sections_answers_nothing_outside_the_area_or_for_nonsense() {
    let s = two_groups();
    assert_eq!(in_sections(&s, TALL, -1.0, 10.0, false), None);
    assert_eq!(in_sections(&s, TALL, f32::NAN, 10.0, false), None);
    assert_eq!(in_sections(&s, TALL, 10.0, f32::INFINITY, false), None);
    let zero = Rect::new(0.0, 0.0, 0.0, 0.0);
    assert_eq!(in_sections(&s, zero, 0.0, 0.0, false), None);
    let mut s = two_groups();
    s.scroll = f64::NAN;
    let _ = in_sections(&s, TALL, 10.0, 10.0, true);
    s.view = f32::NAN;
    let _ = in_sections(&s, TALL, 10.0, 10.0, false);
}

// ---- places in a grid ----

/// Four columns of 50 by 40, ten cells: rows of 4, 4 and 2.
fn grid() -> Grid {
    Grid::new(50.0, 40.0, 200.0, 120.0, 10)
}

const GRID: Rect = Rect::new(0.0, 0.0, 200.0, 120.0);

#[test]
fn in_a_grid_the_left_half_of_a_cell_is_before_it_and_the_right_half_before_the_next() {
    let g = grid();
    let at = |x, y| in_grid(&g, GRID, x, y, false).unwrap();
    let left = at(60.0, 50.0);
    assert_eq!(left.place, Place::Before(5));
    assert_eq!(left.mark, Rect::new(50.0 - LINE / 2.0, 40.0, LINE, 40.0));
    let right = at(90.0, 50.0);
    assert_eq!(right.place, Place::Before(6));
    assert_eq!(right.mark, Rect::new(100.0 - LINE / 2.0, 40.0, LINE, 40.0));
}

#[test]
fn in_a_grid_the_end_of_a_row_keeps_its_line_on_that_row() {
    let g = grid();
    let s = in_grid(&g, GRID, 190.0, 10.0, false).unwrap();
    assert_eq!(s.place, Place::Before(4));
    assert_eq!(s.mark, Rect::new(200.0 - LINE / 2.0, 0.0, LINE, 40.0));
    // The start of the next row is the same place, drawn on its own row.
    let s = in_grid(&g, GRID, 10.0, 50.0, false).unwrap();
    assert_eq!(s.place, Place::Before(4));
    assert_eq!(s.mark, Rect::new(-LINE / 2.0, 40.0, LINE, 40.0));
    // Right of the last column of a grid narrower than its area counts as that column's right.
    let wide = Rect::new(0.0, 0.0, 230.0, 120.0);
    let g = Grid::new(50.0, 40.0, 230.0, 120.0, 10);
    assert_eq!(
        in_grid(&g, wide, 220.0, 10.0, true).unwrap().place,
        Place::Before(4)
    );
}

#[test]
fn in_a_grid_a_cell_that_takes_things_into_it_has_its_middle_onto_it() {
    let g = grid();
    let at = |x| in_grid(&g, GRID, x, 10.0, true).unwrap();
    assert_eq!(at(10.0).place, Place::Before(0));
    assert_eq!(at(12.5).place, Place::Onto(0));
    assert_eq!(at(37.0).place, Place::Onto(0));
    assert_eq!(at(37.5).place, Place::Before(1));
    assert_eq!(at(25.0).mark, g.rect(GRID, 0));
}

#[test]
fn in_a_grid_past_the_last_cell_is_after_it() {
    let g = grid();
    let s = in_grid(&g, GRID, 150.0, 90.0, true).unwrap();
    assert_eq!(s.place, Place::Before(10));
    assert_eq!(s.mark, Rect::new(100.0 - LINE / 2.0, 80.0, LINE, 40.0));
    let empty = Grid::new(50.0, 40.0, 200.0, 120.0, 0);
    let s = in_grid(&empty, GRID, 150.0, 90.0, true).unwrap();
    assert_eq!(s.place, Place::Before(0));
    assert_eq!(s.mark, Rect::new(-LINE / 2.0, 0.0, LINE, 40.0));
}

#[test]
fn in_a_grid_the_scroll_and_the_stretch_are_taken_into_account() {
    let mut g = Grid::new(50.0, 40.0, 230.0, 80.0, 30).stretched();
    g.scroll = 40.0;
    let area = Rect::new(0.0, 0.0, 230.0, 80.0);
    // Columns of 57.5; y 10 is content 50, the second row.
    let s = in_grid(&g, area, 60.0, 10.0, false).unwrap();
    assert_eq!(s.place, Place::Before(5));
    assert_eq!(s.mark.x, 57.5 - LINE / 2.0);
    assert_eq!(s.mark.y, 0.0);
}

#[test]
fn in_a_grid_agrees_with_cell_at_for_random_points() {
    let mut rng = Lcg(11);
    for _ in 0..2000 {
        let mut g = Grid::new(
            10.0 + rng.below(60) as f32,
            10.0 + rng.below(60) as f32,
            200.0,
            120.0,
            rng.below(40) as usize,
        );
        g.scroll = rng.below(100) as f32;
        let (x, y) = (rng.below(200) as f32, rng.below(120) as f32);
        let got = in_grid(&g, GRID, x, y, false).unwrap().place;
        if let Some(i) = g.cell_at(GRID, x, y) {
            assert!(got == Place::Before(i) || got == Place::Before(i + 1));
        }
    }
}

#[test]
fn in_a_grid_answers_nothing_outside_the_area_or_for_nonsense() {
    let g = grid();
    assert_eq!(in_grid(&g, GRID, 201.0, 10.0, false), None);
    assert_eq!(in_grid(&g, GRID, f32::NAN, 10.0, false), None);
    for (w, h) in [
        (0.0, 40.0),
        (50.0, 0.0),
        (f32::NAN, 40.0),
        (50.0, f32::INFINITY),
    ] {
        let g = Grid::new(w, h, 200.0, 120.0, 10);
        assert_eq!(in_grid(&g, GRID, 10.0, 10.0, true), None);
    }
    let mut g = grid();
    g.scroll = f32::NAN;
    assert_eq!(in_grid(&g, GRID, 10.0, 10.0, true), None);
    let g = Grid::new(50.0, 40.0, f32::NAN, 120.0, 10);
    let _ = in_grid(&g, GRID, 10.0, 10.0, true);
}

// ---- moving within a list ----

#[test]
fn a_move_to_a_place_lands_where_the_entries_after_the_source_close_up() {
    assert_eq!(Place::Before(0).moves(3), Some(0));
    assert_eq!(Place::Before(2).moves(3), Some(2));
    assert_eq!(Place::Before(3).moves(3), None, "before itself");
    assert_eq!(Place::Before(4).moves(3), None, "before the one after it");
    assert_eq!(Place::Before(5).moves(3), Some(4));
    assert_eq!(Place::Before(10).moves(3), Some(9));
    assert_eq!(Place::Onto(5).moves(3), None);
    assert_eq!(Place::Before(usize::MAX).moves(usize::MAX), None);
    assert_eq!(Place::Onto(5).index(), 5);
    assert_eq!(Place::Before(2).index(), 2);
}

#[test]
fn a_move_agrees_with_removing_and_inserting_in_a_vec() {
    for n in 1..8usize {
        for from in 0..n {
            for to in 0..=n {
                let mut v: Vec<usize> = (0..n).collect();
                let item = v.remove(from);
                let at = if to > from { to - 1 } else { to };
                v.insert(at, item);
                let moved = v != (0..n).collect::<Vec<_>>();
                match Place::Before(to).moves(from) {
                    Some(i) => {
                        assert!(moved);
                        assert_eq!(v[i], from);
                    }
                    None => assert!(!moved, "{from} to {to}"),
                }
            }
        }
    }
}

// ---- auto-scroll ----

#[test]
fn auto_scroll_is_still_away_from_the_edges_and_faster_nearer_them() {
    let a = AutoScroll::new();
    assert_eq!(a.speed(0.0, 400.0, 200.0), 0.0);
    assert_eq!(
        a.speed(0.0, 400.0, a.edge),
        0.0,
        "the band's inner edge is still"
    );
    let near: Vec<f32> = [35.0, 25.0, 10.0, 1.0]
        .iter()
        .map(|&y| a.speed(0.0, 400.0, y))
        .collect();
    assert!(near.iter().all(|v| *v < 0.0), "toward the top is negative");
    assert!(
        near.windows(2).all(|w| w[1] < w[0]),
        "faster nearer: {near:?}"
    );
    assert_eq!(a.speed(0.0, 400.0, 0.0), -a.max_speed);
    assert_eq!(a.speed(0.0, 400.0, -50.0), -a.max_speed, "past the edge");
    assert_eq!(a.speed(0.0, 400.0, 400.0), a.max_speed);
    assert_eq!(a.speed(0.0, 400.0, 900.0), a.max_speed);
    assert!(a.speed(0.0, 400.0, 380.0) > 0.0);
}

#[test]
fn auto_scroll_speed_is_the_square_of_the_depth_into_the_band() {
    let a = AutoScroll::new();
    for i in 0..=40 {
        let y = i as f32;
        let depth: f32 = (40.0 - y) / 40.0;
        let want = -a.max_speed * depth * depth;
        assert!((a.speed(100.0, 500.0, 100.0 + y) - want).abs() < 1e-3);
        assert!((a.speed(100.0, 500.0, 500.0 - y) + want).abs() < 1e-3);
    }
}

#[test]
fn auto_scroll_in_a_short_view_shares_it_between_the_two_bands() {
    let a = AutoScroll::new();
    // 30 tall: bands of 15; the middle is still.
    assert_eq!(a.speed(0.0, 30.0, 15.0), 0.0);
    assert!(a.speed(0.0, 30.0, 14.0) < 0.0);
    assert!(a.speed(0.0, 30.0, 16.0) > 0.0);
}

#[test]
fn auto_scroll_steps_by_the_time_between_ticks_and_stops_at_the_ends() {
    let clock = ManualClock::new();
    let mut a = AutoScroll::new();
    // The first tick only starts the clock.
    assert_eq!(a.tick(clock.now(), 1000.0, 100.0, 500.0), Some(100.0));
    assert!(a.is_running());
    clock.advance_ms(16);
    let s = a.tick(clock.now(), 1000.0, 100.0, 500.0).unwrap();
    assert!((s - 116.0).abs() < 1e-3, "{s}");
    // A stalled loop moves no more than MAX_STEP's worth.
    clock.advance_ms(2000);
    let s2 = a.tick(clock.now(), 1000.0, s, 500.0).unwrap();
    assert!((s2 - s - 50.0).abs() < 1e-3, "{s2}");
    // Kept within the list; then at the end nothing moves and the clock stops.
    clock.advance_ms(16);
    assert_eq!(a.tick(clock.now(), 1e9, 499.0, 500.0), Some(500.0));
    clock.advance_ms(16);
    assert_eq!(a.tick(clock.now(), 1000.0, 500.0, 500.0), None);
    assert!(!a.is_running());
    // Up from the top is stuck too, and back down moves again from a fresh start.
    assert_eq!(a.tick(clock.now(), -1000.0, 0.0, 500.0), None);
    assert_eq!(a.tick(clock.now(), 1000.0, 0.0, 500.0), Some(0.0));
}

#[test]
fn auto_scroll_stops_when_the_pointer_leaves_the_band() {
    let clock = ManualClock::new();
    let mut a = AutoScroll::new();
    let v = a.speed(0.0, 400.0, 390.0);
    assert!(a.tick(clock.now(), v, 0.0, 1000.0).is_some());
    clock.advance_ms(16);
    assert!(a.tick(clock.now(), v, 0.0, 1000.0).unwrap() > 0.0);
    let v = a.speed(0.0, 400.0, 200.0);
    clock.advance_ms(16);
    assert_eq!(a.tick(clock.now(), v, 10.0, 1000.0), None);
    assert!(!a.is_running());
    a.tick(clock.now(), 5.0, 10.0, 1000.0);
    a.stop();
    assert!(!a.is_running());
}

#[test]
fn auto_scroll_takes_nonsense_without_moving() {
    let clock = ManualClock::new();
    let mut a = AutoScroll::default();
    assert_eq!(a.speed(0.0, 0.0, 0.0), 0.0, "a view of no size");
    assert_eq!(a.speed(10.0, 0.0, 5.0), 0.0, "a view upside down");
    assert_eq!(a.speed(0.0, 400.0, f32::NAN), 0.0);
    assert_eq!(a.speed(f32::NEG_INFINITY, 400.0, 0.0), 0.0);
    let mut none = AutoScroll::new();
    none.edge = 0.0;
    assert_eq!(none.speed(0.0, 400.0, 0.0), 0.0);
    none.edge = f32::NAN;
    assert_eq!(none.speed(0.0, 400.0, 0.0), 0.0);
    assert_eq!(a.tick(clock.now(), f32::NAN, 10.0, 100.0), None);
    assert_eq!(a.tick(clock.now(), 100.0, f32::NAN, 100.0), None);
    assert_eq!(a.tick(clock.now(), 100.0, 10.0, f32::INFINITY), None);
    assert_eq!(a.tick(clock.now(), 0.0, 10.0, 100.0), None);
    // A list that does not scroll at all.
    assert_eq!(a.tick(clock.now(), 100.0, 0.0, 0.0), None);
    assert_eq!(a.tick(clock.now(), 100.0, 0.0, -5.0), None);
}

// ---- files from the system ----

#[test]
fn file_hover_keeps_the_files_over_the_window_until_they_leave_or_drop() {
    let mut f = FileHover::new();
    assert!(!f.is_hovering());
    assert!(f.hover(Path::new("a.txt")), "the first lights the window");
    assert!(!f.hover(Path::new("b.txt")), "the second is the same hover");
    assert!(f.is_hovering());
    assert_eq!(f.paths(), [PathBuf::from("a.txt"), PathBuf::from("b.txt")]);
    assert!(f.end());
    assert!(!f.is_hovering() && f.paths().is_empty());
    assert!(!f.end(), "a second end changes nothing");
    // A new hover after a drop starts a new set.
    assert!(f.hover(Path::new("c.txt")));
    assert_eq!(f.paths(), [PathBuf::from("c.txt")]);
}

// ---- drawing ----

fn pixel(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let o = (y * bmp.width as usize + x) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

fn shot(draw: &dyn Fn(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new(100, 60);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 100.0, 60.0), LIGHT.page);
        draw(&mut p);
    }
    bmp
}

#[test]
fn a_lit_target_is_tinted_with_the_accent_by_how_lit_it_is() {
    let blank = shot(&|_| {});
    let r = Rect::new(10.0, 10.0, 80.0, 40.0);
    let half = shot(&|p| draw_lit(p, &LIGHT, r, 0.5));
    let full = shot(&|p| draw_lit(p, &LIGHT, r, 1.0));
    let over = shot(&|p| draw_lit(p, &LIGHT, r, 7.0));
    let want = crate::gfx::mix(LIGHT.page, LIGHT.accent, 0.25);
    let got = pixel(&full, 50, 30);
    for c in 0..3 {
        assert!(
            (got[c] as i32 - want[c] as i32).abs() <= 2,
            "{got:?} {want:?}"
        );
    }
    assert!(half.pixels != blank.pixels && half.pixels != full.pixels);
    assert!(
        over.pixels == full.pixels,
        "more than fully lit is fully lit"
    );
    assert_eq!(pixel(&full, 5, 5), LIGHT.page, "nothing outside the target");
    for nothing in [0.0, -1.0, f32::NAN] {
        assert!(shot(&|p| draw_lit(p, &LIGHT, r, nothing)).pixels == blank.pixels);
    }
}

#[test]
fn a_spot_draws_the_insert_line_in_the_accent_or_lights_the_entry() {
    let blank = shot(&|_| {});
    let line = Spot {
        place: Place::Before(1),
        mark: Rect::new(0.0, 20.0 - LINE / 2.0, 100.0, LINE),
    };
    let drawn = shot(&|p| draw_spot(p, &LIGHT, &line, 0.0));
    assert_eq!(pixel(&drawn, 50, 20), LIGHT.accent);
    assert_eq!(pixel(&drawn, 50, 24), LIGHT.page);
    let onto = Spot {
        place: Place::Onto(1),
        mark: Rect::new(10.0, 10.0, 80.0, 40.0),
    };
    let lit_one = shot(&|p| draw_spot(p, &LIGHT, &onto, 1.0));
    let same = shot(&|p| draw_lit(p, &LIGHT, onto.mark, 1.0));
    assert!(lit_one.pixels == same.pixels);
    assert!(shot(&|p| draw_spot(p, &LIGHT, &onto, 0.0)).pixels == blank.pixels);
}

#[test]
fn the_drag_image_is_what_was_drawn_faded_to_its_opacity() {
    let image = Image {
        rect: Rect::new(10.0, 10.0, 40.0, 20.0),
        opacity: 0.5,
    };
    let bmp = shot(&|p| {
        let under = begin_image(p, &image);
        p.fill(image.rect, LIGHT.text);
        end_image(p, &under, &image);
    });
    let want = crate::gfx::mix(LIGHT.page, LIGHT.text, 0.5);
    let got = pixel(&bmp, 30, 20);
    for c in 0..3 {
        assert!(
            (got[c] as i32 - want[c] as i32).abs() <= 2,
            "{got:?} {want:?}"
        );
    }
    assert_eq!(pixel(&bmp, 5, 5), LIGHT.page);
    let solid = Image {
        opacity: 1.0,
        ..image
    };
    let bmp = shot(&|p| {
        let under = begin_image(p, &solid);
        p.fill(solid.rect, LIGHT.text);
        end_image(p, &under, &solid);
    });
    assert_eq!(pixel(&bmp, 30, 20), LIGHT.text);
}

#[test]
fn a_target_fades_in_and_under_reduced_motion_is_lit_at_once() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.begin_frame(clock.now());
    assert_eq!(lit(&mut anim, "inbox", false), 0.0);
    anim.end_frame();
    clock.advance_ms(16);
    anim.begin_frame(clock.now());
    let first = lit(&mut anim, "inbox", true);
    assert!(anim.end_frame().is_some(), "a fade asks for frames");
    clock.advance_ms(40);
    anim.begin_frame(clock.now());
    let later = lit(&mut anim, "inbox", true);
    anim.end_frame();
    assert!(first < later && later < 1.0, "{first} {later}");
    clock.advance_ms(200);
    anim.begin_frame(clock.now());
    assert_eq!(lit(&mut anim, "inbox", true), 1.0);
    anim.end_frame();

    for reduce in [true, false] {
        let mut anim = Animator::new();
        if reduce {
            anim.set_system_reduced(true);
        } else {
            anim.set_policy(Policy::Never);
        }
        anim.begin_frame(clock.now());
        assert_eq!(lit(&mut anim, "sent", false), 0.0);
        anim.end_frame();
        clock.advance_ms(16);
        anim.begin_frame(clock.now());
        assert_eq!(lit(&mut anim, "sent", true), 1.0);
        assert_eq!(anim.end_frame(), None, "nothing to animate");
    }
}

// ---- a card of the application's own ----

#[test]
fn a_card_image_sits_beside_the_pointer_with_the_images_opacity() {
    let area = Rect::new(0.0, 0.0, 800.0, 600.0);
    let idle: Drag<usize, &str> = Drag::new();
    assert_eq!(idle.card_image(120.0, 40.0, area), None, "no drag, no card");
    let mut d = dragging();
    let card = d.card_image(120.0, 40.0, area).unwrap();
    let (px, py) = d.pointer().unwrap();
    assert_eq!(
        card.rect,
        Rect::new(px + CARD_OFFSET.0, py + CARD_OFFSET.1, 120.0, 40.0)
    );
    assert_eq!(card.opacity, d.image().unwrap().opacity);
    assert_eq!(card.opacity, IMAGE_OPACITY_NO_TARGET);
    d.set_target(Some("folder"));
    assert_eq!(
        d.card_image(120.0, 40.0, area).unwrap().opacity,
        IMAGE_OPACITY
    );
    // It follows the pointer, not the pressed row.
    d.move_to(300.0, 200.0);
    let card = d.card_image(120.0, 40.0, area).unwrap();
    assert_eq!((card.rect.x, card.rect.y), (312.0, 216.0));
}

#[test]
fn a_card_image_flips_at_the_right_and_bottom_edges_and_stays_inside_the_area() {
    let area = Rect::new(0.0, 0.0, 400.0, 300.0);
    let mut d = dragging();
    d.move_to(390.0, 290.0);
    let card = d.card_image(120.0, 40.0, area).unwrap();
    assert_eq!(
        card.rect.right(),
        390.0 - CARD_OFFSET.0,
        "left of the pointer"
    );
    assert_eq!(
        card.rect.bottom(),
        290.0 - CARD_OFFSET.1,
        "above the pointer"
    );
    for (x, y) in [
        (5.0, 5.0),
        (200.0, 150.0),
        (399.0, 1.0),
        (1.0, 299.0),
        (-50.0, 900.0),
    ] {
        d.move_to(x, y);
        let r = d.card_image(120.0, 40.0, area).unwrap().rect;
        assert!(
            r.x >= area.x
                && r.right() <= area.right()
                && r.y >= area.y
                && r.bottom() <= area.bottom(),
            "inside at {x},{y}: {r:?}"
        );
    }
    // A card larger than the area cannot fit: it is not held, and nothing panics.
    let big = d.card_image(900.0, 900.0, area).unwrap();
    assert_eq!((big.rect.w, big.rect.h), (900.0, 900.0));
}

#[test]
fn a_card_image_takes_nonsense_sizes_and_areas() {
    let d = dragging();
    for (w, h) in [(f32::NAN, 10.0), (-5.0, f32::INFINITY), (0.0, 0.0)] {
        let r = d
            .card_image(w, h, Rect::new(0.0, 0.0, 400.0, 300.0))
            .unwrap()
            .rect;
        assert!(r.w >= 0.0 && r.h >= 0.0 && r.w.is_finite() && r.h.is_finite());
    }
    let r = d
        .card_image(100.0, 30.0, Rect::new(f32::NAN, 0.0, f32::INFINITY, -1.0))
        .unwrap()
        .rect;
    assert!(r.w == 100.0 && r.h == 30.0);
}

#[test]
fn a_card_image_as_wide_as_an_area_with_a_fractional_origin_does_not_panic() {
    let mut d = dragging();
    for k in 0..200 {
        let ox = 0.2 + k as f32 * 0.137;
        for (aw, cw) in [
            (120.0, 120.0),
            (120.0, 119.99999),
            (120.0, 120.00001),
            (333.3, 333.3),
        ] {
            let area = Rect::new(ox, ox * 0.7 + 0.1, aw, aw);
            for (x, y) in [(5.0, 5.0), (ox + aw - 1.0, ox + aw - 1.0), (900.0, 900.0)] {
                d.move_to(x, y);
                let r = d.card_image(cw, cw, area).unwrap().rect;
                assert!(r.x.is_finite() && r.y.is_finite());
                if cw <= aw - 0.001 {
                    assert!(r.x >= area.x && r.y >= area.y);
                }
            }
        }
    }
}

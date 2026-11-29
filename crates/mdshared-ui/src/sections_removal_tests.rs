//! The tests of removing rows and groups.

use super::tests::{AREA, is_consistent, library};
use super::*;

/// What the screen shows: each visible entry's index as it was before `gone` went, and where
/// it is drawn.
fn screen_after(s: &Sections, gone: &Range<usize>) -> Vec<(usize, f32)> {
    s.visible()
        .into_iter()
        .map(|i| {
            let old = if i >= gone.start { i + gone.len() } else { i };
            (old, s.rect(AREA, i).y)
        })
        .collect()
}

fn screen(s: &Sections) -> Vec<(usize, f32)> {
    screen_after(s, &(0..0))
}

#[test]
fn rows_go_from_the_top_the_middle_and_the_end_of_a_group() {
    for (rows, gone) in [(0..2, 8..10), (10..13, 18..21), (28..30, 36..38)] {
        let mut s = library();
        s.set_height(7 + 5, 44.0);
        assert_eq!(s.remove_rows(2, rows), gone);
        assert_eq!(s.len(), 38 - gone.len());
        assert_eq!(s.rows_of(2), 8..38 - gone.len());
        let kept = Sections::index_after_removal(12, &gone).unwrap();
        assert_eq!(s.height(kept), 44.0);
        assert!(s.is_measured(kept));
        is_consistent(&s);
    }
    // From a group before others, which move down.
    let mut s = library();
    s.set_height(9, 31.0);
    let gone = s.remove_rows(0, 1..3);
    assert_eq!(gone, 2..4);
    assert_eq!(s.index(Entry::Heading(2)), Some(5));
    assert_eq!(s.height(7), 31.0);
    is_consistent(&s);
}

#[test]
fn the_top_entry_stays_where_it_is_when_it_survives() {
    let (mut above, mut below) = (0, 0);
    for step in 0..40 {
        for (group, rows) in [(0, 0..2), (0, 2..3), (0, 0..5), (2, 0..3), (2, 27..30)] {
            let mut s = library();
            s.set_height(2, 37.0);
            s.scroll = (f64::from(step) * 17.0).min(s.max_scroll());
            let top = s.anchor().unwrap();
            let (before, old_scroll) = (screen(&s), s.scroll);
            let gone = s.remove_rows(group, rows.clone());
            is_consistent(&s);
            let Some(kept) = Sections::index_after_removal(top.entry, &gone) else {
                continue;
            };
            let wanted = s.top(kept) + top.offset;
            assert_eq!(s.scroll, s.clamp_scroll(wanted), "{rows:?} at step {step}");
            if top.entry >= gone.end {
                above += 1;
                // The list still reaches the bottom of the view: nothing on screen moved.
                assert_eq!(screen_after(&s, &gone), before, "{rows:?} at step {step}");
            } else if wanted <= s.max_scroll() {
                below += 1;
                assert_eq!(s.scroll, old_scroll);
            }
        }
    }
    assert!(above > 40 && below > 40);
}

#[test]
fn a_removed_top_entry_gives_its_place_to_the_next_one_under_the_sticky_heading() {
    let mut s = library();
    // Rows 10 to 12 of the last group are entries 18 to 20; the view starts inside the first.
    s.scroll = s.top(18) + 5.0;
    let gone = s.remove_rows(2, 10..13);
    assert_eq!(gone, 18..21);
    // The row after them, now entry 18, is just below the stuck heading.
    let (h, heading) = s.sticky(AREA).unwrap();
    assert_eq!(h, 7);
    assert_eq!(s.rect(AREA, 18).y, heading.bottom());
    assert_eq!(s.entry(18), Some(Entry::Row { group: 2, row: 10 }));
    is_consistent(&s);
    // With headings that do not stick it takes the very top.
    let mut s = library();
    s.sticky_headings = false;
    s.scroll = s.top(18) + 5.0;
    s.remove_rows(2, 10..13);
    assert_eq!(s.rect(AREA, 18).y, AREA.y);
}

#[test]
fn removing_the_first_row_at_the_top_leaves_the_heading_in_its_place() {
    let mut s = library();
    s.scroll = 30.0;
    s.remove_rows(0, 0..1);
    assert_eq!(s.scroll, 0.0);
    assert_eq!(s.sticky(AREA), None);
}

#[test]
fn the_rest_of_a_group_removed_brings_the_next_heading_to_the_top() {
    let mut s = Sections::new(100.0, 20.0);
    s.add_group(10, Some(24.0));
    s.add_group(10, Some(24.0));
    s.scroll = 100.0;
    // The view starts in the fourth row; it and all after it go.
    s.remove_rows(0, 3..10);
    let next = s.index(Entry::Heading(1)).unwrap();
    assert_eq!(s.scroll, s.top(next));
    assert_eq!(s.rect(AREA, next).y, AREA.y);
}

#[test]
fn with_nothing_after_the_removed_rows_the_view_shows_the_entry_before_them() {
    let mut s = library();
    s.scroll = s.top(30) + 3.0;
    let gone = s.remove_rows(2, 10..30);
    assert_eq!(s.scroll, s.max_scroll());
    assert_eq!(s.visible().last(), Some(&(gone.start - 1)));
    is_consistent(&s);
    // A last entry taller than the view shows its end.
    let mut tall = Sections::new(100.0, 20.0);
    tall.add_group(3, None);
    tall.set_height(1, 300.0);
    tall.scroll = 320.0;
    tall.remove_rows(0, 2..3);
    assert_eq!(tall.scroll, 220.0);
    // And everything removed leaves the offset at nothing.
    tall.remove_rows(0, 0..2);
    assert_eq!((tall.len(), tall.scroll, tall.content()), (0, 0.0, 0.0));
    assert!(tall.visible().is_empty());
    assert_eq!(tall.append_rows(0, 2), 0..2);
    is_consistent(&tall);
}

#[test]
fn rows_of_a_collapsed_group_go_without_moving_the_screen() {
    let mut s = library();
    s.set_height(3, 31.0);
    s.set_collapsed(0, true);
    s.scroll = 200.0;
    let before = screen(&s);
    let content = s.content();
    let gone = s.remove_rows(0, 0..2);
    assert_eq!(gone, 1..3);
    assert_eq!((s.scroll, s.content()), (200.0, content));
    assert_eq!(screen_after(&s, &gone), before);
    s.set_collapsed(0, false);
    assert_eq!(s.height(1), 31.0);
    is_consistent(&s);
}

#[test]
fn an_emptied_group_keeps_its_heading_its_number_and_whether_it_is_closed() {
    let mut s = library();
    s.set_collapsed(0, true);
    assert_eq!(s.remove_rows(0, 0..5), 1..6);
    assert_eq!(s.groups(), 3);
    assert!(s.is_collapsed(0));
    assert_eq!(s.entry(0), Some(Entry::Heading(0)));
    assert_eq!(s.entry(1), Some(Entry::Heading(1)));
    assert!(s.rows_of(0).is_empty());
    assert_eq!(s.nav(None, Nav::Down), Some(3));
    is_consistent(&s);
    assert_eq!(s.append_rows(0, 2), 1..3);
    is_consistent(&s);
    // With no heading it has no entry, and the heading before it still sticks and answers.
    let mut s = library();
    let g = s.add_group(2, None);
    s.add_group(20, Some(24.0));
    s.remove_rows(g, 0..2);
    assert_eq!(s.groups(), 5);
    assert_eq!(s.entry(38), Some(Entry::Heading(4)));
    assert!(s.rows_of(g).is_empty());
    s.scroll = s.top(37);
    assert_eq!(s.sticky(AREA).map(|t| t.0), Some(7));
    is_consistent(&s);
    assert_eq!(s.remove_group(g), Some(38..38));
    assert_eq!(s.groups(), 4);
    is_consistent(&s);
}

#[test]
fn a_removed_group_takes_its_heading_and_later_groups_numbers_go_down() {
    let mut s = library();
    s.set_height(9, 44.0);
    s.scroll = 300.0;
    let before = screen(&s);
    assert_eq!(s.remove_group(1), Some(6..7));
    assert_eq!(s.groups(), 2);
    assert_eq!(s.entry(6), Some(Entry::Heading(1)));
    assert_eq!(s.height(8), 44.0);
    // It was above the view, so the screen stayed.
    assert_eq!(screen_after(&s, &(6..7)), before);
    is_consistent(&s);
    // The group in view goes: the view moves to what is left.
    assert_eq!(s.remove_group(1), Some(6..37));
    assert_eq!(s.len(), 6);
    assert_eq!(s.scroll, 0.0);
    is_consistent(&s);
    assert_eq!(s.remove_group(0), Some(0..6));
    assert!(s.is_empty());
    assert_eq!((s.groups(), s.add_group(1, None)), (0, 0));
    // A group removed while its heading sticks gives the top to the next heading.
    let mut s = library();
    s.add_group(20, Some(24.0));
    s.scroll = 300.0;
    let gone = s.remove_group(2).unwrap();
    assert_eq!(s.scroll, s.top(gone.start).min(s.max_scroll()));
    assert_eq!(s.entry(gone.start), Some(Entry::Heading(2)));
}

#[test]
fn a_selection_loses_the_removed_rows_and_follows_the_rest() {
    use crate::keys::Mods;
    use crate::select::Selection;
    let mut s = library();
    let mut sel = Selection::new();
    sel.click(4, Mods::default());
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    sel.click(10, shift);
    // Entry 4 is row 3 of group 0, where the removal is; the cursor is on row 2 of group 2.
    let gone = s.remove_rows(0, 2..4);
    assert_eq!(gone, 3..5);
    sel.remap(|i| Sections::index_after_removal(i, &gone));
    assert_eq!(sel.ranges(), std::slice::from_ref(&(3..9)));
    assert_eq!((sel.anchor(), sel.cursor()), (None, Some(8)));
    assert_eq!(s.entry(8), Some(Entry::Row { group: 2, row: 2 }));
}

#[test]
fn an_index_moves_down_past_a_removal_and_is_gone_inside_it() {
    assert_eq!(Sections::index_after_removal(4, &(5..8)), Some(4));
    assert_eq!(Sections::index_after_removal(5, &(5..8)), None);
    assert_eq!(Sections::index_after_removal(7, &(5..8)), None);
    assert_eq!(Sections::index_after_removal(8, &(5..8)), Some(5));
    assert_eq!(Sections::index_after_removal(9, &(5..5)), Some(9));
    let reversed = Range { start: 8, end: 5 };
    assert_eq!(Sections::index_after_removal(6, &reversed), Some(6));
    assert_eq!(
        Sections::index_after_removal(usize::MAX, &(0..3)),
        Some(usize::MAX - 3)
    );
}

#[test]
fn nonsense_removes_nothing() {
    let mut s = library();
    s.scroll = 1e9;
    let reversed = Range { start: 3, end: 1 };
    for gone in [
        s.remove_rows(3, 0..1),
        s.remove_rows(usize::MAX, 0..1),
        s.remove_rows(0, 2..2),
        s.remove_rows(0, reversed),
        s.remove_rows(0, 4..6),
        s.remove_rows(0, 5..6),
        s.remove_rows(0, 0..usize::MAX),
        s.remove_rows(1, 0..1),
        Sections::new(100.0, 10.0).remove_rows(0, 0..1),
    ] {
        assert!(gone.is_empty());
    }
    assert_eq!(s.remove_group(3), None);
    assert_eq!(s.remove_group(usize::MAX), None);
    assert_eq!(Sections::new(100.0, 10.0).remove_group(0), None);
    assert_eq!((s.len(), s.scroll), (38, 1e9));
    is_consistent(&s);
    let mut odd = Sections::new(f32::NAN, 10.0);
    odd.add_group(3, None);
    odd.scroll = f64::NAN;
    assert_eq!(odd.remove_rows(0, 0..2), 0..2);
    assert_eq!(odd.scroll, 0.0);
    is_consistent(&odd);
}

#[test]
fn a_list_grown_and_shrunk_at_random_keeps_what_each_entry_measured() {
    let mut seed = 11u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % n.max(1)
    };
    let mut s = library();
    // The plain list: each entry's own height and whether it was measured.
    let own = |s: &Sections| -> Vec<(f32, bool)> {
        s.heights
            .iter()
            .copied()
            .zip(s.measured.iter().copied())
            .collect()
    };
    let mut plain = own(&s);
    for _ in 0..600 {
        if s.groups() == 0 {
            s.add_group(3, Some(24.0));
            plain = own(&s);
        }
        let g = next(s.groups());
        let n = s.rows_of(g).len();
        match next(6) {
            0 => {
                let row = next(n + 1);
                let new = s.insert_rows(g, row, next(5));
                for i in new {
                    plain.insert(i, (20.0, false));
                }
            }
            1 => {
                let from = next(n + 1);
                let gone = s.remove_rows(g, from..from + next(n - from + 1));
                plain.drain(gone);
            }
            2 => {
                if next(4) == 0 {
                    let gone = s.remove_group(g).unwrap();
                    plain.drain(gone);
                }
            }
            3 => {
                if !s.is_empty() {
                    let i = next(s.len());
                    let h = next(60) as f32;
                    s.set_height(i, h);
                    plain[i] = (h, true);
                }
            }
            4 => {
                s.toggle(g);
            }
            _ => s.scroll = next(1000) as f64,
        }
        assert_eq!(own(&s), plain);
        is_consistent(&s);
    }
}

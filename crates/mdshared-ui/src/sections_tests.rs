use super::*;

pub(super) const AREA: Rect = Rect::new(0.0, 100.0, 300.0, 200.0);

/// Three groups with 24 px headings: 5 rows, 0 rows, 30 rows, rows 20 px.
pub(super) fn library() -> Sections {
    let mut s = Sections::new(200.0, 20.0);
    s.add_group(5, Some(24.0));
    s.add_group(0, Some(24.0));
    s.add_group(30, Some(24.0));
    s
}

#[test]
fn the_fenwick_tree_agrees_with_plain_sums() {
    let values: Vec<f64> = (0..37)
        .map(|i| f64::from((i * 7 % 5) as u8) * 3.0)
        .collect();
    let mut f = Fenwick::default();
    for &v in &values {
        f.push(v);
    }
    for i in 0..=values.len() {
        assert_eq!(f.prefix(i), values[..i].iter().sum::<f64>(), "prefix {i}");
    }
    f.add(10, 4.5);
    assert_eq!(f.prefix(11), values[..11].iter().sum::<f64>() + 4.5);
    // Every offset finds the entry whose span holds it, passing over empty ones.
    let mut values = values;
    values[10] += 4.5;
    let total: f64 = values.iter().sum();
    let mut y = 0.0;
    while y < total {
        let i = f.search(y);
        let top: f64 = values[..i].iter().sum();
        assert!(top <= y && y < top + values[i], "offset {y} found {i}");
        y += 0.5;
    }
    assert_eq!(f.search(total), values.len());
}

#[test]
fn headings_and_rows_share_one_index_space() {
    let s = library();
    assert_eq!(s.len(), 1 + 5 + 1 + 1 + 30);
    assert_eq!(s.groups(), 3);
    assert_eq!(s.entry(0), Some(Entry::Heading(0)));
    assert_eq!(s.entry(1), Some(Entry::Row { group: 0, row: 0 }));
    assert_eq!(s.entry(6), Some(Entry::Heading(1)));
    assert_eq!(s.entry(7), Some(Entry::Heading(2)));
    assert_eq!(s.entry(8), Some(Entry::Row { group: 2, row: 0 }));
    assert_eq!(s.entry(38), None);
    for i in 0..s.len() {
        assert_eq!(s.index(s.entry(i).unwrap()), Some(i));
    }
    assert_eq!(s.index(Entry::Row { group: 1, row: 0 }), None);
    assert_eq!(s.rows_of(2), 8..38);
    let mut plain = Sections::new(100.0, 10.0);
    plain.add_group(3, None);
    assert_eq!(plain.entry(0), Some(Entry::Row { group: 0, row: 0 }));
    assert_eq!(plain.index(Entry::Heading(0)), None);
}

#[test]
fn rows_are_laid_out_at_the_estimate_until_measured() {
    let mut s = library();
    assert_eq!(s.top(1), 24.0);
    assert_eq!(s.top(7), 24.0 + 100.0 + 24.0);
    assert_eq!(s.content(), 3.0 * 24.0 + 35.0 * 20.0);
    assert!(!s.is_measured(1) && s.is_measured(0));
    assert!(s.set_height(1, 50.0));
    assert!(s.is_measured(1));
    assert!(!s.set_height(1, 50.0));
    assert_eq!(s.top(2), 74.0);
    assert_eq!(s.content(), 3.0 * 24.0 + 34.0 * 20.0 + 50.0);
    assert!(!s.set_height(999, 5.0));
    // Nonsense is no height.
    s.set_height(2, f32::NAN);
    assert_eq!(s.height(2), 0.0);
}

#[test]
fn a_row_measured_above_the_view_keeps_the_view_still() {
    let mut s = library();
    s.scroll = 300.0;
    let before = s.visible();
    let first = before[0];
    let at = s.rect(AREA, first).y;
    // Row 1 lies wholly above: the offset moves with it.
    s.set_height(1, 60.0);
    assert_eq!(s.scroll, 340.0);
    assert_eq!(s.visible(), before);
    assert_eq!(s.rect(AREA, first).y, at);
    // A row on screen does not move the offset.
    let on_screen = before[2];
    s.set_height(on_screen, 30.0);
    assert_eq!(s.scroll, 340.0);
}

#[test]
fn the_visible_entries_skip_a_collapsed_groups_rows() {
    let mut s = library();
    assert_eq!(s.visible(), (0..10).collect::<Vec<_>>());
    s.set_collapsed(0, true);
    assert!(s.is_collapsed(0));
    // Heading 0, heading 1, heading 2 and the rows that fit after them.
    let v = s.visible();
    assert_eq!(&v[..4], &[0, 6, 7, 8]);
    assert!(v.iter().all(|&i| s.is_shown(i)));
    assert_eq!(s.height(3), 0.0);
    assert!(!s.set_collapsed(0, true));
    assert!(s.toggle(0));
    assert_eq!(s.visible(), (0..10).collect::<Vec<_>>());
}

#[test]
fn a_collapsed_row_keeps_its_measured_height_for_when_it_opens() {
    let mut s = library();
    s.set_collapsed(2, true);
    assert!(!s.set_height(9, 44.0));
    assert_eq!(s.height(9), 0.0);
    s.set_collapsed(2, false);
    assert_eq!(s.height(9), 44.0);
}

#[test]
fn collapsing_the_sticky_group_scrolls_back_to_its_heading() {
    let mut s = library();
    s.scroll = 300.0;
    let (h, _) = s.sticky(AREA).unwrap();
    assert_eq!(s.entry(h), Some(Entry::Heading(2)));
    s.set_collapsed(2, true);
    assert_eq!(s.scroll, s.clamp_scroll(s.top(7)));
}

#[test]
fn the_heading_sticks_at_the_top_and_the_next_one_pushes_it_up() {
    let mut s = Sections::new(100.0, 20.0);
    s.add_group(10, Some(24.0));
    s.add_group(10, Some(24.0));
    // In place at the top: nothing sticks.
    assert_eq!(s.sticky(AREA), None);
    s.scroll = 50.0;
    assert_eq!(
        s.sticky(AREA),
        Some((0, Rect::new(0.0, 100.0, 300.0, 24.0)))
    );
    // The second heading is at 224; at 210 it is 14 px below the top and pushes the first up.
    s.scroll = 210.0;
    assert_eq!(s.sticky(AREA), Some((0, Rect::new(0.0, 90.0, 300.0, 24.0))));
    s.scroll = 230.0;
    assert_eq!(s.sticky(AREA).map(|t| t.0), Some(11));
    s.sticky_headings = false;
    assert_eq!(s.sticky(AREA), None);
    let mut plain = Sections::new(100.0, 20.0);
    plain.add_group(50, None);
    plain.scroll = 300.0;
    assert_eq!(plain.sticky(AREA), None);
}

#[test]
fn a_point_finds_the_entry_drawn_there_and_the_sticky_heading_first() {
    let mut s = library();
    assert_eq!(s.entry_at(AREA, 10.0, 105.0), Some(0));
    assert_eq!(s.entry_at(AREA, 10.0, 125.0), Some(1));
    assert_eq!(s.entry_at(AREA, 10.0, 90.0), None);
    assert_eq!(s.entry_at(AREA, 400.0, 125.0), None);
    s.scroll = 300.0;
    let (h, r) = s.sticky(AREA).unwrap();
    assert_eq!(s.entry_at(AREA, 10.0, r.y + 2.0), Some(h));
    let under = s.entry_at(AREA, 10.0, r.bottom() + 1.0).unwrap();
    assert!(matches!(s.entry(under), Some(Entry::Row { group: 2, .. })));
    let mut short = Sections::new(500.0, 20.0);
    short.add_group(2, None);
    assert_eq!(
        short.entry_at(Rect::new(0.0, 0.0, 100.0, 500.0), 5.0, 45.0),
        None
    );
}

#[test]
fn rects_follow_the_offset() {
    let mut s = library();
    assert_eq!(s.rect(AREA, 1), Rect::new(0.0, 124.0, 300.0, 20.0));
    s.scroll = 30.0;
    assert_eq!(s.rect(AREA, 1).y, 94.0);
    s.scroll = 1e9;
    assert_eq!(s.clamp_scroll(s.scroll), s.max_scroll());
    s.scroll = f64::NAN;
    assert_eq!(s.clamp_scroll(s.scroll), 0.0);
    assert!(s.thumb(AREA).is_some());
    let mut fits = Sections::new(1000.0, 20.0);
    fits.add_group(3, Some(24.0));
    assert!(fits.thumb(AREA).is_none());
    assert_eq!(fits.max_scroll(), 0.0);
}

#[test]
fn the_arrows_go_from_row_to_row_over_headings_and_closed_groups() {
    let mut s = library();
    assert_eq!(s.nav(None, Nav::Down), Some(1));
    assert_eq!(s.nav(None, Nav::Up), Some(37));
    assert_eq!(s.nav(Some(5), Nav::Down), Some(8));
    assert_eq!(s.nav(Some(8), Nav::Up), Some(5));
    assert_eq!(s.nav(Some(1), Nav::Up), Some(1));
    assert_eq!(s.nav(Some(37), Nav::Down), Some(37));
    assert_eq!(s.nav(Some(3), Nav::Home), Some(1));
    assert_eq!(s.nav(Some(3), Nav::End), Some(37));
    s.set_collapsed(2, true);
    assert_eq!(s.nav(Some(5), Nav::Down), Some(5));
    assert_eq!(s.nav(None, Nav::End), Some(5));
    s.headings_take_cursor = true;
    assert_eq!(s.nav(Some(5), Nav::Down), Some(6));
    assert_eq!(s.nav(Some(6), Nav::Down), Some(7));
    assert_eq!(s.nav(Some(7), Nav::Down), Some(7));
    assert_eq!(s.nav(None, Nav::Home), Some(0));
    assert_eq!(s.nav(Some(8), Nav::Up), Some(7));
    assert_eq!(Sections::new(100.0, 10.0).nav(None, Nav::Down), None);
}

#[test]
fn a_page_moves_by_the_viewports_height() {
    let mut s = Sections::new(100.0, 20.0);
    s.add_group(50, Some(24.0));
    // 100 px is five rows of 20.
    assert_eq!(s.nav(Some(1), Nav::PageDown), Some(6));
    assert_eq!(s.nav(Some(6), Nav::PageUp), Some(1));
    assert_eq!(s.nav(Some(48), Nav::PageDown), Some(50));
    assert_eq!(s.nav(Some(3), Nav::PageUp), Some(1));
    // A row taller than the page still moves on by one.
    s.set_height(10, 500.0);
    assert_eq!(s.nav(Some(10), Nav::PageDown), Some(11));
}

#[test]
fn reveal_keeps_a_row_out_from_under_its_sticky_heading() {
    let mut s = library();
    s.scroll = 400.0;
    let row = 15;
    let top = s.top(row);
    assert!(top < 400.0);
    assert_eq!(s.reveal(row), top - 24.0);
    s.sticky_headings = false;
    assert_eq!(s.reveal(row), top);
    // One below goes to the bottom; one on screen leaves the offset.
    s.scroll = 0.0;
    assert_eq!(s.reveal(12), s.top(12) + 20.0 - 200.0);
    assert_eq!(s.reveal(2), 0.0);
    assert_eq!(s.reveal(999), 0.0);
}

#[test]
fn an_anchor_brings_the_same_entry_back_to_the_top() {
    let mut s = library();
    s.scroll = 333.0;
    let a = s.anchor().unwrap();
    for h in &mut s.heights[1..6] {
        *h = 80.0;
    }
    s.laid = Fenwick::default();
    for i in 0..s.len() {
        s.laid.push(f64::from(s.height(i)));
    }
    let to = s.restore(a);
    assert_eq!(to, s.top(a.entry) + a.offset);
    assert_eq!(s.anchor(), Some(a));
}

#[test]
fn a_list_of_a_million_rows_is_exact_at_its_end() {
    let mut s = Sections::new(600.0, 17.0);
    s.add_group(1_000_000, None);
    assert_eq!(s.content(), 17_000_000.0);
    s.scroll = s.max_scroll();
    let v = s.visible();
    assert_eq!(*v.last().unwrap(), 999_999);
    assert_eq!(s.rect(AREA, 999_999).bottom(), AREA.y + 600.0);
    s.set_height(500_000, 1.0);
    assert_eq!(s.top(999_999), 17.0 * 999_999.0 - 16.0);
}

#[test]
fn clearing_leaves_an_empty_list() {
    let mut s = library();
    s.scroll = 50.0;
    s.clear();
    assert!(s.is_empty());
    assert_eq!(s.groups(), 0);
    assert!(s.visible().is_empty());
    assert_eq!(s.content(), 0.0);
    assert_eq!(s.anchor(), None);
    s.add_group(2, Some(10.0));
    assert_eq!(s.content(), 50.0);
}

/// Every entry's kind and top, and the sum, against a list worked out the plain way.
pub(super) fn is_consistent(s: &Sections) {
    let mut top = 0.0;
    let mut i = 0;
    for gi in 0..s.groups() {
        if let Some(h) = s.index(Entry::Heading(gi)) {
            assert_eq!(h, i, "heading of group {gi}");
            assert_eq!(s.top(i), top);
            top += f64::from(s.height(i));
            i += 1;
        }
        let rows = s.rows_of(gi);
        assert_eq!(rows.start, i, "rows of group {gi}");
        for (row, at) in rows.enumerate() {
            assert_eq!(s.entry(at), Some(Entry::Row { group: gi, row }));
            assert_eq!(s.top(at), top, "top of {at}");
            top += f64::from(s.height(at));
            i += 1;
        }
    }
    assert_eq!(i, s.len());
    assert_eq!(s.content(), top);
}

/// What the screen shows: each visible entry's index as it was before `new` went in (none for
/// a new one) and where it is drawn.
fn screen(s: &Sections, new: &Range<usize>) -> Vec<(Option<usize>, f32)> {
    s.visible()
        .into_iter()
        .map(|i| {
            let old = if new.contains(&i) {
                None
            } else if i >= new.end {
                Some(i - new.len())
            } else {
                Some(i)
            };
            (old, s.rect(AREA, i).y)
        })
        .collect()
}

#[test]
fn rows_appended_to_the_last_group_move_nothing() {
    let mut s = library();
    s.set_height(9, 44.0);
    s.scroll = 120.0;
    let before = screen(&s, &(0..0));
    let new = s.append_rows(2, 10);
    assert_eq!(new, 38..48);
    assert_eq!(s.len(), 48);
    assert_eq!(s.rows_of(2), 8..48);
    assert_eq!(s.height(9), 44.0);
    assert!(s.is_measured(9));
    assert!(
        new.clone()
            .all(|i| !s.is_measured(i) && s.height(i) == 20.0)
    );
    assert_eq!(s.scroll, 120.0);
    assert_eq!(screen(&s, &new), before);
    assert!((0..38).all(|i| Sections::index_after(i, &new) == i));
    is_consistent(&s);
}

#[test]
fn rows_appended_to_a_middle_group_move_the_later_indices_and_keep_their_heights() {
    let mut s = library();
    s.set_height(3, 31.0);
    s.set_height(9, 44.0);
    s.set_collapsed(0, true);
    let new = s.append_rows(1, 4);
    assert_eq!(new, 7..11);
    assert_eq!(s.rows_of(1), 7..11);
    assert_eq!(s.index(Entry::Heading(2)), Some(11));
    assert_eq!(s.height(Sections::index_after(9, &new)), 44.0);
    assert!(s.is_measured(13) && !s.is_measured(9));
    assert!(s.is_collapsed(0) && !s.is_collapsed(1));
    is_consistent(&s);
    s.set_collapsed(0, false);
    assert_eq!(s.height(3), 31.0);
    is_consistent(&s);
}

#[test]
fn rows_appended_to_a_collapsed_group_have_no_height_until_it_opens() {
    let mut s = library();
    s.set_collapsed(0, true);
    s.scroll = 200.0;
    let (content, before) = (s.content(), screen(&s, &(0..0)));
    let new = s.append_rows(0, 3);
    assert_eq!(new, 6..9);
    assert_eq!(s.content(), content);
    assert_eq!(s.scroll, 200.0);
    assert_eq!(screen(&s, &new), before);
    assert!(new.clone().all(|i| !s.is_shown(i)));
    s.set_collapsed(0, false);
    assert!(new.clone().all(|i| s.height(i) == 20.0));
    is_consistent(&s);
}

#[test]
fn the_top_entry_stays_at_the_top_when_rows_go_in_anywhere() {
    // At many offsets, into every group, at the top, middle and end of it.
    let mut above = 0;
    for step in 0..40 {
        for (group, row) in [(0, 0), (0, 2), (0, 5), (1, 0), (2, 0), (2, 30)] {
            let mut s = library();
            s.set_height(2, 37.0);
            s.scroll = (f64::from(step) * 17.0).min(s.max_scroll());
            let top = s.anchor().unwrap();
            let before = screen(&s, &(0..0));
            let new = s.insert_rows(group, row, 3);
            assert_eq!(new.len(), 3);
            is_consistent(&s);
            let now = s.anchor().unwrap();
            assert_eq!(now.entry, Sections::index_after(top.entry, &new));
            assert_eq!(now.offset, top.offset, "{group}/{row} at step {step}");
            // Rows that went in above the view leave the whole screen as it was.
            if top.entry >= new.start {
                above += 1;
                assert_eq!(screen(&s, &new), before, "{group}/{row} at step {step}");
            }
        }
    }
    assert!(above > 40);
}

#[test]
fn rows_measured_after_going_in_above_keep_the_screen_still() {
    let mut s = library();
    s.scroll = 300.0;
    let before = screen(&s, &(0..0));
    let new = s.append_rows(0, 5);
    assert_eq!(s.scroll, 400.0);
    for i in new.clone() {
        s.set_height(i, 33.0);
    }
    assert_eq!(s.scroll, 465.0);
    assert_eq!(screen(&s, &new), before);
}

#[test]
fn rows_put_before_the_entry_at_offset_zero_are_above_the_view() {
    let mut plain = Sections::new(100.0, 20.0);
    plain.add_group(10, None);
    let new = plain.insert_rows(0, 0, 3);
    assert_eq!(new, 0..3);
    assert_eq!(plain.scroll, 60.0);
    // Under a heading the heading is the top entry, so they show.
    let mut s = library();
    s.insert_rows(0, 0, 3);
    assert_eq!(s.scroll, 0.0);
    assert_eq!(&s.visible()[..4], &[0, 1, 2, 3]);
}

#[test]
fn an_offset_past_the_end_is_brought_within_the_list_before_rows_go_in() {
    let mut s = library();
    s.scroll = 1e9;
    let end = s.max_scroll();
    s.append_rows(2, 50);
    assert_eq!(s.scroll, end);
    // A list that fits the view and then does not stays within itself.
    let mut short = Sections::new(100.0, 20.0);
    short.add_group(4, None);
    short.insert_rows(0, 0, 2);
    assert_eq!(short.scroll, 20.0);
}

#[test]
fn a_selection_is_moved_with_the_rows_it_holds() {
    use crate::keys::Mods;
    use crate::select::Selection;
    let mut s = library();
    let mut sel = Selection::new();
    sel.click(4, Mods::default());
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    sel.click(9, shift);
    // Rows 3 and 4 of group 0, the two later headings and two rows of group 2.
    assert_eq!(sel.ranges(), std::slice::from_ref(&(4..10)));
    let held: Vec<_> = sel.iter().map(|i| s.entry(i)).collect();
    let new = s.append_rows(0, 3);
    sel.remap(|i| Some(Sections::index_after(i, &new)));
    assert_eq!(sel.iter().map(|i| s.entry(i)).collect::<Vec<_>>(), held);
    assert_eq!(sel.ranges(), &[4..6, 9..13]);
    assert_eq!((sel.anchor(), sel.cursor()), (Some(4), Some(12)));
}

#[test]
fn an_index_is_moved_only_from_the_first_new_row_on() {
    assert_eq!(Sections::index_after(4, &(5..8)), 4);
    assert_eq!(Sections::index_after(5, &(5..8)), 8);
    assert_eq!(Sections::index_after(9, &(5..8)), 12);
    assert_eq!(Sections::index_after(9, &(0..0)), 9);
    assert_eq!(Sections::index_after(usize::MAX, &(0..3)), usize::MAX);
}

#[test]
fn a_group_added_to_a_list_in_use_leaves_the_rest_as_it_was() {
    let mut s = library();
    s.set_height(9, 44.0);
    s.set_collapsed(0, true);
    s.scroll = 150.0;
    let before = screen(&s, &(0..0));
    let content = s.content();
    assert_eq!(s.add_group(3, Some(24.0)), 3);
    assert_eq!(s.scroll, 150.0);
    assert_eq!(screen(&s, &(38..42)), before);
    assert_eq!(s.height(9), 44.0);
    assert!(s.is_collapsed(0));
    assert_eq!(s.content(), content + 84.0);
    assert_eq!(s.index(Entry::Heading(3)), Some(38));
    assert_eq!(s.nav(Some(37), Nav::Down), Some(39));
    is_consistent(&s);
    // Rows can be appended to it, and to one added empty with no heading.
    assert_eq!(s.append_rows(3, 2), 42..44);
    let g = s.add_group(0, None);
    s.add_group(1, Some(24.0));
    assert_eq!(s.append_rows(g, 2), 44..46);
    assert_eq!(s.entry(44), Some(Entry::Row { group: g, row: 0 }));
    assert_eq!(s.index(Entry::Heading(g + 1)), Some(46));
    is_consistent(&s);
}

#[test]
fn the_heading_sticks_and_is_pushed_by_where_the_next_one_is_after_an_append() {
    let mut s = Sections::new(100.0, 20.0);
    s.add_group(10, Some(24.0));
    s.add_group(10, Some(24.0));
    // The second heading, at 224, is pushing the first up.
    s.scroll = 210.0;
    assert_eq!(s.sticky(AREA).unwrap().1.y, 90.0);
    // Five more rows put it at 324: the first heading is back in its place.
    s.append_rows(0, 5);
    assert_eq!(s.scroll, 210.0);
    assert_eq!(
        s.sticky(AREA),
        Some((0, Rect::new(0.0, 100.0, 300.0, 24.0)))
    );
    s.scroll = 310.0;
    assert_eq!(s.sticky(AREA).unwrap().1.y, 90.0);
    s.scroll = 330.0;
    assert_eq!(s.sticky(AREA).map(|t| t.0), s.index(Entry::Heading(1)));
    // In the second group, rows appended to the first leave the second's heading stuck.
    let new = s.append_rows(0, 5);
    assert_eq!(new, 16..21);
    assert_eq!(s.scroll, 430.0);
    assert_eq!(
        s.sticky(AREA),
        Some((21, Rect::new(0.0, 100.0, 300.0, 24.0)))
    );
}

#[test]
fn keys_reveal_and_points_cross_the_new_rows() {
    let mut s = library();
    let new = s.append_rows(0, 3);
    assert_eq!(new, 6..9);
    assert_eq!(s.nav(Some(5), Nav::Down), Some(6));
    // Over the two headings that moved to 9 and 10.
    assert_eq!(s.nav(Some(8), Nav::Down), Some(11));
    assert_eq!(s.nav(Some(11), Nav::Up), Some(8));
    // The new rows are at 124 to 184 down the list.
    assert_eq!(s.entry_at(AREA, 10.0, 100.0 + 125.0), Some(6));
    assert_eq!(s.entry_at(AREA, 10.0, 100.0 + 183.0), Some(8));
    assert_eq!(s.entry_at(AREA, 10.0, 100.0 + 185.0), Some(9));
    assert_eq!(s.reveal(8), 0.0);
    assert_eq!(s.reveal(11), s.top(11) + 20.0 - 200.0);
    s.scroll = 300.0;
    assert_eq!(s.reveal(7), s.top(7) - 24.0);
}

#[test]
fn a_page_appended_to_a_long_list_walks_only_the_new_rows_and_those_after() {
    let mut s = Sections::new(600.0, 20.0);
    s.add_group(200_000, Some(24.0));
    s.add_group(100, Some(24.0));
    s.add_group(200_000, Some(24.0));
    let work = |s: &mut Sections, group: usize| {
        PUSHES.with(|n| n.set(0));
        assert_eq!(s.append_rows(group, 10_000).len(), 10_000);
        PUSHES.with(std::cell::Cell::get)
    };
    // At the end of the list, the new rows alone, where a rebuild walks 410,103 entries.
    assert_eq!(work(&mut s, 2), 10_000);
    // At the end of the middle group: the new rows, and the last group and its heading.
    assert_eq!(work(&mut s, 1), 10_000 + 210_001);
    let rows: usize = (0..s.groups()).map(|g| s.rows_of(g).len()).sum();
    assert_eq!(rows, 420_100);
    assert_eq!(s.content(), rows as f64 * 20.0 + 3.0 * 24.0);
    assert_eq!(s.top(s.len() - 1), s.content() - 20.0);
}

#[test]
fn nonsense_adds_no_rows() {
    let mut s = library();
    s.scroll = 1e9;
    for new in [
        s.append_rows(3, 5),
        s.append_rows(usize::MAX, 5),
        s.append_rows(0, 0),
        s.append_rows(0, usize::MAX),
        s.append_rows(0, Sections::MOST_ENTRIES),
        s.insert_rows(0, 6, 1),
        s.insert_rows(0, usize::MAX, 1),
        s.insert_rows(1, 1, 1),
        Sections::new(100.0, 10.0).append_rows(0, 1),
    ] {
        assert!(new.is_empty());
    }
    assert_eq!(s.len(), 38);
    assert_eq!(s.scroll, 1e9);
    is_consistent(&s);
    // A view and an offset that are not numbers, and an estimate of no height.
    let mut odd = Sections::new(f32::NAN, f32::INFINITY);
    odd.add_group(1, Some(f32::NAN));
    odd.scroll = f64::NAN;
    assert_eq!(odd.append_rows(0, 3), 2..5);
    assert_eq!((odd.scroll, odd.content()), (0.0, 0.0));
    is_consistent(&odd);
}

#[test]
fn a_list_grown_at_random_agrees_with_plain_sums() {
    let mut seed = 7u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % n
    };
    let mut s = library();
    for _ in 0..300 {
        match next(5) {
            0 => {
                let heading = (next(2) == 0).then_some(24.0);
                s.add_group(next(3), heading);
            }
            1 => {
                let g = next(s.groups());
                let row = next(s.rows_of(g).len() + 1);
                s.insert_rows(g, row, next(4));
            }
            2 => {
                let i = next(s.len());
                s.set_height(i, next(60) as f32);
            }
            3 => {
                let g = next(s.groups());
                s.toggle(g);
            }
            _ => s.scroll = next(2000) as f64,
        }
        is_consistent(&s);
    }
}

// ---- rows of their own heights (batch K-mail) ----------------------------------------------------

/// A mail list: rows of 76 px, and of 78 with a chip line, every third.
fn mail_heights() -> Vec<f32> {
    (0..40)
        .map(|i| if i % 3 == 0 { 78.0 } else { 76.0 })
        .collect()
}

#[test]
fn a_list_made_from_heights_counts_each_row_at_its_own() {
    let heights = mail_heights();
    let s = Sections::from_heights(300.0, heights.clone());
    assert_eq!((s.len(), s.groups(), s.scroll), (40, 1, 0.0));
    assert_eq!(
        s.content(),
        heights.iter().map(|&h| f64::from(h)).sum::<f64>()
    );
    for i in 0..40 {
        let above: f64 = heights[..i].iter().map(|&h| f64::from(h)).sum();
        assert_eq!(
            (s.top(i), s.height(i), s.is_measured(i)),
            (above, heights[i], true)
        );
        assert_eq!(s.rect(AREA, i).h, heights[i]);
    }
    // Nonsense heights are 0, and an empty list is an empty list.
    let odd = Sections::from_heights(100.0, [f32::NAN, -5.0, f32::INFINITY, 40.0]);
    assert_eq!((odd.len(), odd.content()), (4, 40.0));
    assert!(Sections::from_heights(100.0, []).is_empty());
}

#[test]
fn the_hit_test_the_viewport_and_the_scrollbar_follow_the_rows_heights() {
    let heights = mail_heights();
    let mut s = Sections::from_heights(200.0, heights.clone());
    let tops: Vec<f32> = (0..40).map(|i| s.top(i) as f32).collect();
    for scroll in [0.0, 1.0, 77.0, 78.0, 154.5, 700.25, 99_999.0] {
        s.scroll = scroll;
        let at = s.clamp_scroll(scroll) as f32;
        for y in (0..200).map(|y| y as f32 + 0.5) {
            // The plain way: the row whose span holds the offset under the pointer.
            let off = y + at;
            let plain = (0..40).find(|&i| tops[i] <= off && off < tops[i] + heights[i]);
            let got = s.entry_at(Rect::new(0.0, 0.0, 300.0, 200.0), 5.0, y);
            assert_eq!(got, plain, "scroll {scroll}, y {y}");
        }
        let shown: Vec<usize> = (0..40)
            .filter(|&i| tops[i] < at + 200.0 && tops[i] + heights[i] > at)
            .collect();
        assert_eq!(s.visible(), shown, "scroll {scroll}");
    }
    assert_eq!(s.entry_at(AREA, 5.0, AREA.y - 1.0), None);
    let (track, thumb) = s.thumb(AREA).unwrap();
    assert!(thumb.h < track.h && thumb.h > 0.0);
    // A list twice as long has a thumb half as long: the scrollbar counts the whole content.
    let tall = Sections::from_heights(1000.0, mail_heights());
    let twice = Sections::from_heights(1000.0, mail_heights().repeat(2));
    let (_, one) = tall.thumb(AREA).unwrap();
    let (_, half) = twice.thumb(AREA).unwrap();
    assert!((half.h * 2.0 - one.h).abs() < 2.0, "{} {}", half.h, one.h);
    assert!(
        Sections::from_heights(5000.0, mail_heights())
            .thumb(AREA)
            .is_none()
    );
}

#[test]
fn the_keys_and_reveal_move_by_whole_rows_of_their_own_heights() {
    let mut s = Sections::from_heights(200.0, mail_heights());
    assert_eq!(s.nav(None, Nav::Down), Some(0));
    assert_eq!(s.nav(Some(0), Nav::Down), Some(1));
    assert_eq!(s.nav(Some(39), Nav::Down), Some(39));
    assert_eq!(s.nav(Some(5), Nav::Home), Some(0));
    assert_eq!(s.nav(Some(5), Nav::End), Some(39));
    // A page of 200 px from row 0 lands on the row that holds offset 200: row 2 (152 to 228).
    assert_eq!(s.nav(Some(0), Nav::PageDown), Some(2));
    // Revealing a row below the view puts its bottom at the view's bottom, whatever its height.
    let area = Rect::new(0.0, 0.0, 300.0, 200.0);
    for i in [2, 3, 9, 20, 39] {
        s.scroll = 0.0;
        let to = s.reveal(i);
        s.scroll = to;
        let r = s.rect(area, i);
        assert!(r.y >= -0.01 && r.bottom() <= 200.01, "row {i}: {r:?}");
        assert_eq!(
            s.reveal(i),
            to,
            "a row that is whole does not move the list"
        );
    }
}

#[test]
fn rows_added_with_their_heights_keep_the_screen_and_index_after_moves_what_the_caller_keeps() {
    let mut s = Sections::from_heights(200.0, mail_heights());
    s.scroll = 400.0;
    let kept_top = s.top(10);
    let kept = s.anchor().unwrap();
    // Two rows go in before row 3; they are measured at 78 and 76.
    let new = s.insert_rows(0, 3, 2);
    assert_eq!(new, 3..5);
    s.set_height(3, 78.0);
    s.set_height(4, 76.0);
    assert_eq!(Sections::index_after(10, &new), 12);
    assert_eq!(s.top(12), kept_top + 154.0, "row 10 is 154 px lower");
    assert_eq!(s.height(12), mail_heights()[10]);
    let still = s.anchor().unwrap();
    assert_eq!(
        (still.entry, still.offset),
        (Sections::index_after(kept.entry, &new), kept.offset)
    );
    assert_eq!(s.scroll, 400.0 + 154.0, "the screen stays where it was");
}

#[test]
fn heights_set_by_a_function_leave_the_headings_alone() {
    let mut s = Sections::new(200.0, 20.0);
    s.add_group(3, Some(24.0));
    s.add_group(2, None);
    s.set_heights_by(|i| 70.0 + i as f32);
    let got: Vec<f32> = (0..s.len()).map(|i| s.height(i)).collect();
    assert_eq!(got, [24.0, 71.0, 72.0, 73.0, 74.0, 75.0]);
    // A row above the top that grows moves the offset with it, as set_height does.
    s.scroll = 100.0;
    s.set_heights_by(|_| 80.0);
    assert!(s.scroll > 100.0);
    s.clear();
    s.set_heights_by(|_| 1.0);
    assert!(s.is_empty());
}

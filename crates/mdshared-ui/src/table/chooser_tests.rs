//! Tests of the columns the user arranges ([`chooser`](super::chooser)), without a painter:
//! the order and the hidden set, the menu's rows and the settings line. A title's drag is in
//! `chooser_drag_tests.rs` and the pixels are in `chooser_draw_tests.rs`.

use super::*;

const NAME: u32 = 10;
const SIZE: u32 = 20;
const ALLOC: u32 = 30;
const FILES: u32 = 40;
const DATE: u32 = 50;
const ATTR: u32 = 60;

/// Six columns, as a disk viewer's tree has: Name (pinned, takes the spare width), Size,
/// Allocated, Files, Modified, Attributes. Laid out 700 wide: Name is 300.
pub(super) fn six() -> Table {
    let mut t = Table::new(vec![
        Column::new(NAME, "Name", 200.0).min(80.0).flex(1.0),
        Column::new(SIZE, "Size", 90.0).align(Align::Right),
        Column::new(ALLOC, "Allocated", 90.0).align(Align::Right),
        Column::new(FILES, "Files", 70.0).align(Align::Right),
        Column::new(DATE, "Modified", 110.0),
        Column::new(ATTR, "Attributes", 40.0),
    ])
    .with_pinned(&[NAME]);
    t.layout(700.0);
    t
}

pub(super) const HEADER: Rect = Rect::new(20.0, 50.0, 700.0, HEADER_H);
pub(super) const MID: f32 = 65.0;

pub(super) fn shown(t: &Table) -> Vec<usize> {
    t.shown().collect()
}

/// A small linear congruential generator: the same numbers on every run.
pub(super) struct Lcg(pub(super) u64);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = (self.0)
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
    pub(super) fn below(&mut self, n: u32) -> u32 {
        self.next() % n.max(1)
    }
    pub(super) fn unit(&mut self) -> f32 {
        self.below(10_000) as f32 / 10_000.0
    }
}

/// The layout as it was before columns could be hidden or moved, copied from that code: the
/// spans of `columns` in a view `view_w` wide.
pub(super) fn old_spans(columns: &[Column], view_w: f32) -> Vec<Span> {
    let mut widths: Vec<f32> = columns
        .iter()
        .map(|c| clean(c.width).max(clean(c.min)))
        .collect();
    let spare = view_w - widths.iter().sum::<f32>();
    if spare > 0.0 {
        let shares: f32 = columns.iter().map(|c| clean(c.flex)).sum();
        if shares > 0.0 {
            for (w, c) in widths.iter_mut().zip(columns) {
                *w += spare * clean(c.flex) / shares;
            }
        }
    } else if spare < 0.0 {
        let mut missing = -spare;
        for _ in 0..columns.len() {
            let shares: f32 = (columns.iter().zip(&widths))
                .filter(|(c, w)| **w > clean(c.min))
                .map(|(c, _)| clean(c.flex))
                .sum();
            if shares <= 0.0 || missing <= 0.01 {
                break;
            }
            let round = missing;
            for (w, c) in widths.iter_mut().zip(columns) {
                let room = *w - clean(c.min);
                if room > 0.0 {
                    let take = (round * clean(c.flex) / shares).min(room);
                    *w -= take;
                    missing -= take;
                }
            }
        }
    }
    let mut spans = Vec::new();
    let mut x = 0.0f32;
    let mut edge = 0.0f32;
    for w in widths {
        edge += w;
        let right = edge.round().max(x);
        spans.push(Span { x, w: right - x });
        x = right;
    }
    spans
}

fn random_columns(rng: &mut Lcg) -> Vec<Column> {
    (0..rng.below(7))
        .map(|i| {
            let mut c = Column::new(i + 1, format!("C{i}"), 20.0 + 200.0 * rng.unit())
                .min(60.0 * rng.unit());
            if rng.below(3) == 0 {
                c = c.flex(0.5 + 2.0 * rng.unit());
            }
            if rng.below(5) == 0 {
                c = c.fixed();
            }
            c
        })
        .collect()
}

#[test]
fn a_table_whose_columns_were_never_arranged_is_laid_out_hit_and_saved_as_the_old_code_did() {
    let mut rng = Lcg(7);
    for _ in 0..400 {
        let columns = random_columns(&mut rng);
        let mut t = Table::new(columns.clone());
        let view = 900.0 * rng.unit();
        let w = t.layout(view);
        let old = old_spans(&columns, view);
        assert_eq!(t.spans(), &old[..]);
        assert_eq!(w, old.last().map_or(0.0, |s| s.x + s.w));
        assert_eq!(t.width(), w);
        assert_eq!(shown(&t), (0..columns.len()).collect::<Vec<_>>());
        assert!(t.is_declared_arrangement());
        // The old hit test, written out: the nearest edge that can be dragged, then the span.
        for _ in 0..20 {
            let x = HEADER.x - 10.0 + (w + 20.0) * rng.unit();
            let at = x - HEADER.x;
            let edge = (old.iter().enumerate())
                .filter(|(k, _)| columns[*k].resizable)
                .map(|(k, s)| (k, (at - (s.x + s.w)).abs()))
                .filter(|(_, d)| *d <= EDGE_GRIP)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(k, _)| HeaderHit::Edge(k));
            let title = (old.iter())
                .position(|s| at >= s.x && at < s.x + s.w)
                .map(HeaderHit::Title);
            assert_eq!(t.hit(HEADER, x, MID), edge.or(title));
        }
        // The line has the widths, and the sort when there is one, and nothing else. This
        // checks that no new part is written, not that the line is byte for byte the old
        // writer's: the code that writes the old parts did not change.
        if let Some(c) = columns.first() {
            t.set_sort(Some(Sort {
                column: c.id,
                descending: true,
            }));
        }
        let line = t.to_setting();
        assert!(
            !line.contains("order") && !line.contains("hidden"),
            "{line}"
        );
        assert_eq!(line.matches(';').count(), usize::from(!columns.is_empty()));
        // Reading a line of the old form does not make the table write the new parts.
        t.apply_setting(&line);
        let again = t.to_setting();
        assert!(
            !again.contains("order") && !again.contains("hidden"),
            "{again}"
        );
        assert!(t.is_declared_arrangement());
    }
}

/// The spans a table with only the shown columns, declared in the shown order, would have: the
/// plain second way of laying an arranged table out.
fn spans_of_a_table_declared_that_way(t: &Table, view: f32) -> Vec<(usize, Span)> {
    let ks = shown(t);
    let columns: Vec<Column> = ks.iter().map(|&k| t.columns()[k].clone()).collect();
    ks.into_iter().zip(old_spans(&columns, view)).collect()
}

#[test]
fn hidden_and_moved_columns_follow_a_plain_list_and_lay_out_like_a_table_declared_that_way() {
    let mut rng = Lcg(2026);
    for round in 0..60 {
        let columns = random_columns(&mut rng);
        let n = columns.len();
        let pinned: Vec<bool> = (0..n).map(|k| k == 0 && round % 2 == 0).collect();
        let ids: Vec<u32> = (columns.iter().zip(&pinned))
            .filter(|(_, p)| **p)
            .map(|(c, _)| c.id)
            .collect();
        let mut t = Table::new(columns).with_pinned(&ids);
        // The plain model: the columns in their order, and which are hidden.
        let mut order: Vec<usize> = (0..n).collect();
        let mut hidden = vec![false; n];
        let view = 100.0 + 800.0 * rng.unit();
        t.layout(view);
        for _ in 0..80 {
            let k = rng.below(n as u32 + 1) as usize;
            match rng.below(5) {
                0 => {
                    // Hide: not a pinned one, not the last one that could be hidden.
                    let free = (0..n).filter(|&j| !pinned[j] && !hidden[j]).count();
                    let ok = k < n && !pinned[k] && !hidden[k] && free > 1;
                    assert_eq!(t.can_hide(k), ok);
                    assert_eq!(t.set_shown(k, false), ok);
                    if ok {
                        hidden[k] = true;
                    }
                }
                1 => {
                    let ok = k < n && hidden[k];
                    assert_eq!(t.set_shown(k, true), ok);
                    if ok {
                        hidden[k] = false;
                    }
                }
                2 => {
                    // Move before another column (sometimes one that is not there), or to the
                    // end.
                    let b = rng.below(n as u32 + 1) as usize;
                    let before = (rng.below(4) != 0).then_some(b);
                    let mut after = order.clone();
                    let mut ok = k < n && before.is_none_or(|b| b < n) && !pinned[k];
                    if ok && before != Some(k) {
                        after.retain(|&j| j != k);
                        let at = before
                            .map_or(after.len(), |b| after.iter().position(|&j| j == b).unwrap());
                        after.insert(at, k);
                    }
                    // Nothing may pass a pinned column: each one is where it was.
                    ok = ok && (0..n).all(|i| !pinned[order[i]] || after[i] == order[i]);
                    ok = ok && after != order;
                    assert_eq!(t.can_move_before(k, before), ok);
                    assert_eq!(t.move_before(k, before), ok, "{k} before {before:?}");
                    if ok {
                        order = after;
                    }
                }
                3 => {
                    // One place along, among the shown ones.
                    let forward = rng.below(2) == 0;
                    let vis: Vec<usize> = order.iter().copied().filter(|&j| !hidden[j]).collect();
                    let mut want = vis.clone();
                    if let Some(at) = vis.iter().position(|&j| j == k) {
                        let to = if forward { at + 1 } else { at.wrapping_sub(1) };
                        if to < vis.len() && !pinned[k] && !pinned[vis[to]] {
                            want.swap(at, to);
                        }
                    }
                    assert_eq!(t.step_column(k, forward), want != vis);
                    if want != vis {
                        // Only what is shown is checked; the hidden ones keep some place.
                        order = t.order().to_vec();
                        assert_eq!(shown(&t), want);
                    }
                }
                _ => {
                    if rng.below(6) == 0 {
                        let declared: Vec<usize> = (0..n).collect();
                        let changed = hidden.iter().any(|h| *h) || order != declared;
                        assert_eq!(t.reset_columns(), changed);
                        order = declared;
                        hidden = vec![false; n];
                    }
                }
            }
            assert_eq!(t.order(), &order[..]);
            let vis: Vec<usize> = order.iter().copied().filter(|&j| !hidden[j]).collect();
            assert_eq!(shown(&t), vis);
            for k in 0..n {
                assert_eq!(t.is_shown(k), !hidden[k]);
                assert_eq!(t.is_pinned(k), pinned[k]);
                if pinned[k] {
                    assert_eq!(order[k], k, "a pinned column stays where it was declared");
                }
            }
            // Laid out like a table that was declared with just these columns in this order.
            let plain = spans_of_a_table_declared_that_way(&t, view);
            let mut right = 0.0;
            for (k, span) in plain {
                assert_eq!(t.spans()[k], span);
                assert_eq!(t.cell(HEADER, k).x, HEADER.x + span.x);
                right = span.x + span.w;
            }
            assert_eq!(t.width(), right);
            for k in (0..n).filter(|&k| hidden[k]) {
                assert_eq!(t.spans()[k], Span { x: right, w: 0.0 });
                assert_eq!(t.cell(HEADER, k).w, 0.0);
            }
        }
    }
}

#[test]
fn a_pinned_column_the_last_one_that_could_go_and_a_column_that_is_not_there_are_refused() {
    let mut t = six();
    assert!(t.is_pinned(0) && !t.is_pinned(1) && !t.is_pinned(99));
    assert!(!t.can_hide(0) && !t.set_shown(0, false), "pinned");
    assert!(!t.set_shown(99, false) && !t.set_shown(99, true) && !t.is_shown(99));
    assert!(!t.set_shown(1, true), "already shown");
    for k in 1..5 {
        assert!(t.set_shown(k, false));
    }
    assert_eq!(shown(&t), vec![0, 5]);
    assert!(
        !t.can_hide(5) && !t.set_shown(5, false),
        "the last one stays"
    );
    assert!(t.set_shown(3, true) && t.can_hide(5));
    // Moves: the pinned column does not move, and nothing goes in front of it.
    assert!(!t.move_before(0, None) && !t.move_before(3, Some(0)));
    assert!(
        !t.move_before(3, Some(3)) && !t.move_before(3, Some(4)),
        "already there"
    );
    assert!(!t.move_before(99, None) && !t.move_before(3, Some(99)));
    assert!(
        !t.step_column(0, true) && !t.step_column(1, false),
        "pinned, hidden"
    );
    assert!(!t.step_column(3, false), "the pinned column is in the way");
    assert!(
        t.step_column(3, true) && !t.step_column(3, true),
        "then it is last"
    );
    assert_eq!(shown(&t), vec![0, 5, 3]);
    // With no pinned column the last shown column still stays.
    let mut two = Table::new(vec![Column::new(1, "A", 50.0), Column::new(2, "B", 50.0)]);
    assert!(two.set_shown(0, false) && !two.set_shown(1, false));
    assert!(two.move_before(1, Some(0)));
    assert_eq!(two.order(), &[1, 0]);
    // No columns at all.
    let mut none = Table::new(vec![]).with_pinned(&[5]);
    assert!(!none.set_shown(0, false) && !none.reset_columns() && !none.step_column(0, true));
    assert_eq!(none.column_menu("Reset", |c| c).len(), 1);
    assert_eq!(none.release_at(HEADER, 0.0, 0.0), HeaderRelease::Nothing);
    assert_eq!((none.moving(), none.cancel()), (None, false));
}

#[test]
fn a_hidden_column_keeps_its_width_and_the_width_it_leaves_goes_to_the_column_that_stretches() {
    let mut t = six();
    let w = |t: &Table| t.spans().iter().map(|s| s.w).collect::<Vec<_>>();
    assert_eq!(w(&t), vec![300.0, 90.0, 90.0, 70.0, 110.0, 40.0]);
    assert!(t.set_shown(2, false) && t.set_shown(4, false));
    // Name stretches over what Allocated and Modified left; the table still fills the view.
    assert_eq!(w(&t), vec![500.0, 90.0, 0.0, 70.0, 0.0, 40.0]);
    assert_eq!(t.width(), 700.0);
    assert_eq!((t.columns()[2].width, t.columns()[4].width), (90.0, 110.0));
    // An edge drag meanwhile fixes the shown columns' widths and leaves the hidden ones alone.
    let edge = HEADER.x + 500.0 + 90.0;
    assert_eq!(t.press(HEADER, edge, MID), Some(HeaderHit::Edge(1)));
    assert!(t.drag(edge + 30.0) && t.release());
    assert_eq!((t.columns()[2].width, t.columns()[4].width), (90.0, 110.0));
    assert_eq!(t.columns()[1].width, 120.0);
    assert!(t.set_shown(2, true) && t.set_shown(4, true));
    assert_eq!(w(&t)[1..], [120.0, 90.0, 70.0, 110.0, 40.0]);
    // With no column that stretches, the table is narrower and the view is empty on the right.
    let mut plain = Table::new(vec![
        Column::new(1, "A", 100.0),
        Column::new(2, "B", 60.0),
        Column::new(3, "C", 80.0),
    ]);
    plain.layout(400.0);
    assert!(plain.set_shown(1, false));
    assert_eq!(
        (plain.width(), plain.cell(HEADER, 2).x),
        (180.0, HEADER.x + 100.0)
    );
    // Hiding a column that stretches gives its share to another that does, or to nobody.
    let mut both = Table::new(vec![
        Column::new(1, "A", 100.0).flex(1.0),
        Column::new(2, "B", 100.0).flex(1.0),
        Column::new(3, "C", 100.0),
    ]);
    both.layout(500.0);
    assert_eq!(w(&both), vec![200.0, 200.0, 100.0]);
    assert!(both.set_shown(0, false));
    assert_eq!(w(&both), vec![0.0, 400.0, 100.0]);
    assert!(both.set_shown(1, false));
    assert_eq!((w(&both), both.width()), (vec![0.0, 0.0, 100.0], 100.0));
    assert!(both.set_shown(0, true));
    assert_eq!(w(&both), vec![400.0, 0.0, 100.0]);
}

#[test]
fn the_sort_stays_on_its_column_when_columns_move_and_while_it_is_hidden() {
    let mut t = six();
    assert_eq!(
        t.toggle_sort(1),
        Some(Sort {
            column: SIZE,
            descending: false
        })
    );
    // Size moves to the end: a click on the title that is now where Size was sorts by that one.
    assert!(t.move_before(1, None));
    assert_eq!(shown(&t), vec![0, 2, 3, 4, 5, 1]);
    assert_eq!(t.sort().unwrap().column, SIZE);
    let where_size_was = HEADER.x + 300.0 + 10.0;
    assert_eq!(
        t.hit(HEADER, where_size_was, MID),
        Some(HeaderHit::Title(2))
    );
    assert_eq!(t.toggle_sort(2).unwrap().column, ALLOC);
    // Hidden, the sorted column is still what the rows are sorted by, and it is again shown
    // sorted when it comes back.
    assert!(t.set_shown(2, false));
    let sort = Sort {
        column: ALLOC,
        descending: false,
    };
    assert_eq!(t.sort(), Some(sort));
    assert!(t.to_setting().contains(";sort=30:asc"));
    assert!(t.set_shown(2, true));
    assert_eq!(t.sort(), Some(sort));
    assert!(t.reset_columns());
    assert_eq!(t.sort(), Some(sort));
}

#[test]
fn edges_resize_the_column_they_belong_to_wherever_it_stands_and_a_hidden_one_has_no_edge() {
    let mut t = six();
    // Modified (4) to just after Name; Files (3) hidden. Shown: Name Modified Size Allocated
    // Attributes, and Name stretched by the 70 that Files left.
    assert!(t.move_before(4, Some(1)) && t.set_shown(3, false));
    assert_eq!(shown(&t), vec![0, 4, 1, 2, 5]);
    let edge = HEADER.x + 370.0 + 110.0;
    assert_eq!(t.hit(HEADER, edge - 2.0, MID), Some(HeaderHit::Edge(4)));
    assert_eq!(t.hit(HEADER, edge - 30.0, MID), Some(HeaderHit::Title(4)));
    assert_eq!(t.column_at(HEADER, edge + 30.0), Some(1));
    assert_eq!(t.press(HEADER, edge, MID), Some(HeaderHit::Edge(4)));
    assert!(t.drag(edge + 25.0));
    assert_eq!(t.dragging(), Some(4));
    assert!(t.release());
    // Modified is 25 wider, and Name, which stretches, gave them: as in a table declared so.
    assert_eq!(t.columns()[4].width, 135.0);
    assert_eq!(t.spans()[4], Span { x: 345.0, w: 135.0 });
    assert_eq!(t.spans()[1], Span { x: 480.0, w: 90.0 });
    assert_eq!(
        t.columns()[3].width,
        70.0,
        "the hidden column's width is not the 0 it shows"
    );
    // The hidden column's empty span is at the right end; no press there takes its edge.
    let end = HEADER.x + t.width();
    assert_eq!(
        t.spans()[3],
        Span {
            x: t.width(),
            w: 0.0
        }
    );
    assert_eq!(t.hit(HEADER, end - 1.0, MID), Some(HeaderHit::Edge(5)));
    assert_eq!(t.hit(HEADER, end + 2.0, MID), Some(HeaderHit::Edge(5)));
    assert_eq!(t.hit(HEADER, end + 8.0, MID), None);
    // Hiding the column whose edge is in hand lets go of the edge.
    assert_eq!(t.press(HEADER, end, MID), Some(HeaderHit::Edge(5)));
    assert!(t.set_shown(5, false));
    assert_eq!(t.dragging(), None);
    // A double click's width goes to the right column too, shown or not.
    t.set_width(3, 55.0);
    t.set_width(1, 77.0);
    assert_eq!(
        (t.columns()[3].width, t.spans()[1].w, t.spans()[3].w),
        (55.0, 77.0, 0.0)
    );
}

#[test]
fn the_menu_has_a_ticked_row_for_each_column_that_can_go_and_a_reset_row() {
    let mut t = six();
    let rows = |t: &Table| -> Vec<(ColumnChoice, String, bool, bool, bool)> {
        t.column_menu("Reset columns", |c| c)
            .into_iter()
            .map(|i| (i.id, i.label, i.checked, i.enabled, i.separator_before))
            .collect()
    };
    let r = rows(&t);
    // The pinned Name has no row; the others in declared order, ticked; nothing to reset.
    assert_eq!(r.len(), 6);
    let titles = ["Size", "Allocated", "Files", "Modified", "Attributes"];
    for (n, title) in titles.into_iter().enumerate() {
        let row = (
            ColumnChoice::Toggle(n + 1),
            title.to_string(),
            true,
            true,
            false,
        );
        assert_eq!(r[n], row);
    }
    let reset = (
        ColumnChoice::Reset,
        "Reset columns".to_string(),
        false,
        false,
        true,
    );
    assert_eq!(r[5], reset);
    assert!(
        t.column_menu("x", |c| c)
            .iter()
            .take(5)
            .all(|i| i.checkable)
    );
    // Choosing rows: hide two, move one. The rows keep their declared order.
    assert!(t.apply_choice(ColumnChoice::Toggle(2)) && t.apply_choice(ColumnChoice::Toggle(4)));
    assert!(t.move_before(5, Some(1)));
    let r = rows(&t);
    let ticks: Vec<bool> = r.iter().take(5).map(|row| row.2).collect();
    assert_eq!(ticks, vec![true, false, true, false, true]);
    assert_eq!(r[1].0, ColumnChoice::Toggle(2));
    assert!(r[5].3, "there is something to reset");
    // Down to one: its row is ticked and cannot be chosen; a hidden one's can.
    assert!(t.apply_choice(ColumnChoice::Toggle(1)) && t.apply_choice(ColumnChoice::Toggle(3)));
    let r = rows(&t);
    assert_eq!((r[4].2, r[4].3), (true, false));
    assert_eq!((r[0].2, r[0].3), (false, true));
    assert!(!t.apply_choice(ColumnChoice::Toggle(5)), "refused");
    assert!(!t.apply_choice(ColumnChoice::Toggle(0)) && !t.apply_choice(ColumnChoice::Toggle(99)));
    assert!(t.apply_choice(ColumnChoice::Toggle(1)));
    assert!(t.is_shown(1));
    assert!(t.apply_choice(ColumnChoice::Reset) && !t.apply_choice(ColumnChoice::Reset));
    assert_eq!(shown(&t), vec![0, 1, 2, 3, 4, 5]);
    // The caller's own ids, and a column with no title has no row.
    let icons = Table::new(vec![
        Column::new(1, "", 28.0).unsortable(),
        Column::new(2, "Name", 100.0),
    ]);
    let ids: Vec<i32> = icons
        .column_menu("Reset", |c| match c {
            ColumnChoice::Toggle(k) => k as i32,
            ColumnChoice::Reset => -1,
        })
        .into_iter()
        .map(|i| i.id)
        .collect();
    assert_eq!(ids, vec![1, -1]);
}

#[test]
fn the_settings_line_carries_the_order_and_the_hidden_columns_there_and_back() {
    let mut t = six();
    assert_eq!(t.to_setting(), "10:200,20:90,30:90,40:70,50:110,60:40");
    assert!(t.set_shown(2, false) && t.set_shown(4, false) && t.move_before(5, Some(1)));
    t.toggle_sort(3);
    let line = t.to_setting();
    assert_eq!(
        line,
        "10:200,20:90,30:90,40:70,50:110,60:40;sort=40:asc;order=10,60,20,30,40,50;hidden=30,50"
    );
    let mut back = six();
    back.apply_setting(&line);
    assert_eq!(back, t);
    assert_eq!(back.to_setting(), line);
    // Everything shown again is written as such, so a restart does not bring back a default.
    assert!(t.reset_columns());
    assert!(t.to_setting().ends_with(";order=10,20,30,40,50,60;hidden="));
    let mut hides_by_default = six();
    hides_by_default.set_shown(5, false);
    hides_by_default.apply_setting(&t.to_setting());
    assert_eq!(shown(&hides_by_default), vec![0, 1, 2, 3, 4, 5]);
    // A seeded run: whatever was arranged comes back in a fresh table.
    let mut rng = Lcg(99);
    for _ in 0..200 {
        let mut t = six();
        for _ in 0..rng.below(12) {
            let k = rng.below(6) as usize;
            match rng.below(3) {
                0 => t.set_shown(k, rng.below(2) == 0),
                1 => t.move_before(k, Some(rng.below(6) as usize)),
                _ => t.step_column(k, rng.below(2) == 0),
            };
        }
        let mut back = six();
        back.apply_setting(&t.to_setting());
        assert_eq!((back.order(), shown(&back)), (t.order(), shown(&t)));
        assert_eq!(back.spans(), t.spans());
    }
}

#[test]
fn an_older_line_leaves_every_column_shown_in_the_declared_order() {
    let mut t = six();
    t.apply_setting("10:240,20:100,30:90,40:70,50:110,60:40;sort=20:desc");
    assert_eq!(shown(&t), vec![0, 1, 2, 3, 4, 5]);
    assert!(t.is_declared_arrangement());
    assert_eq!(t.columns()[0].width, 240.0);
    assert_eq!(t.sort().unwrap().column, SIZE);
    // And what the application hid as its own default stays hidden under such a line.
    let mut t = six();
    t.set_shown(5, false);
    t.apply_setting("10:240");
    assert_eq!(shown(&t), vec![0, 1, 2, 3, 4]);
}

#[test]
fn a_line_from_another_version_of_the_application_places_new_columns_and_skips_gone_ones() {
    // Saved by a version that had Name, Size, Files, Modified and a column 70 that is gone,
    // with Modified first after Name and Files hidden.
    let old = "10:200,20:90,40:70,50:110,70:33;order=10,50,70,20,40;hidden=40,70";
    let mut t = six();
    t.apply_setting(old);
    // Allocated (new, declared after Size) stands after Size; Attributes (new, declared after
    // Modified) after Modified; both shown, as the application declares them.
    assert_eq!(t.order(), &[0, 4, 5, 1, 2, 3]);
    assert_eq!(shown(&t), vec![0, 4, 5, 1, 2]);
    // A new column the application hides by default stays hidden; one the line names does not.
    let mut t = six();
    t.set_shown(5, false);
    t.set_shown(1, false);
    t.apply_setting(old);
    assert_eq!(shown(&t), vec![0, 4, 1, 2]);
    // A new first column goes first, and a new one declared after B stands after B.
    let mut t = Table::new(vec![
        Column::new(5, "New", 50.0),
        Column::new(1, "A", 50.0),
        Column::new(2, "B", 50.0),
        Column::new(6, "Newer", 50.0),
    ]);
    t.apply_setting("1:50,2:50;order=2,1;hidden=");
    assert_eq!(t.order(), &[0, 2, 3, 1]);
}

#[test]
fn a_damaged_line_never_panics_and_never_breaks_the_rules() {
    let rules = |t: &Table| {
        let n = t.columns().len();
        let mut seen = t.order().to_vec();
        seen.sort_unstable();
        assert_eq!(seen, (0..n).collect::<Vec<_>>(), "every column once");
        assert!(
            t.is_shown(0) && t.order()[0] == 0,
            "the pinned column is shown and first"
        );
        assert!(
            t.shown().count() >= 2,
            "and one that could be hidden is shown"
        );
        assert!(t.width().is_finite());
    };
    let cases = [
        // Everything hidden, the pinned one too, and the order turned round: Name is shown
        // and first, and so is the first of the others.
        (
            ";order=60,50,40,30,20,10;hidden=10,20,30,40,50,60",
            vec![0, 5],
        ),
        // Without the widths' `;` the first part is taken for widths, and is none.
        (
            "order=60,50,40,30,20,10;hidden=10,20,30,40,50,60",
            vec![0, 1],
        ),
        // The pinned column moved: it is put back, and the rest keep their order.
        (";order=20,10,30;hidden=", vec![0, 1, 2, 3, 4, 5]),
        // Twice, not numbers, ids that are not there, blanks.
        (
            ";order= 50 ,50,x,,-3,999,20,4294967296;hidden=,,zz, 30 ,30",
            vec![0, 4, 5, 1, 3],
        ),
        // Only a hidden part: it is the whole hidden set.
        (";hidden=20,40", vec![0, 2, 4, 5]),
        // Only an order: nothing is hidden by it.
        (";order=10,60,20", vec![0, 5, 1, 2, 3, 4]),
        // The last of several parts counts; the wrong case is not a part.
        (
            ";order=10,30;ORDER=60;order=10,40,20;hidden=20;hidden=",
            vec![0, 3, 4, 5, 1, 2],
        ),
        (";;order;hidden;order==;hidden=;=", vec![0, 1, 2, 3, 4, 5]),
    ];
    for (line, want) in cases {
        let mut t = six();
        t.apply_setting(line);
        rules(&t);
        assert_eq!(shown(&t), want, "{line}");
    }
    // Pinning after the line was read puts things right as well.
    let mut late = Table::new(six().columns().to_vec());
    late.apply_setting(";order=20,10,30,40,50,60;hidden=10");
    assert_eq!(shown(&late), vec![1, 2, 3, 4, 5]);
    let late = late.with_pinned(&[NAME, 12345]);
    assert_eq!(shown(&late), vec![0, 1, 2, 3, 4, 5]);
    // Random lines from the characters such a line is made of.
    let mut rng = Lcg(5);
    let alphabet: Vec<char> = "0123456789,,;;==:order hidden sort asc desc -.eNa\u{e9}"
        .chars()
        .collect();
    for _ in 0..3000 {
        let line: String = (0..rng.below(60))
            .map(|_| alphabet[rng.below(alphabet.len() as u32) as usize])
            .collect();
        let mut t = six();
        t.apply_setting(&line);
        rules(&t);
        t.layout(f32::NAN);
        let again = t.to_setting();
        let mut back = six();
        back.apply_setting(&again);
        assert_eq!(
            (back.order(), shown(&back)),
            (t.order(), shown(&t)),
            "{line}"
        );
    }
}

/// Columns with ids 10, 20, .. (ten times the index plus ten), all 50 wide.
fn plain(n: usize) -> Table {
    let columns = (0..n)
        .map(|k| Column::new(10 * (k as u32 + 1), "C", 50.0))
        .collect();
    let mut t = Table::new(columns);
    t.layout(600.0);
    t
}

#[test]
fn a_settings_line_never_puts_a_column_across_a_pin_and_keeps_its_order_on_each_side() {
    // A pin in the middle: the line asks for 30, 20, 10; 30 cannot cross 20.
    let mut t = plain(3).with_pinned(&[20]);
    t.apply_setting(";order=30,20,10;hidden=");
    assert_eq!(t.order(), &[0, 1, 2]);
    // A pin in the middle of five: each side keeps the order the line gave it.
    let mut t = plain(5).with_pinned(&[30]);
    t.apply_setting(";order=50,20,30,10,40;hidden=");
    assert_eq!(t.order(), &[1, 0, 2, 4, 3]);
    assert!(t.move_before(0, Some(1)), "the user can still undo it");
    assert_eq!(t.order(), &[0, 1, 2, 4, 3]);
    // Two pins: three stretches, each in the line's order.
    let mut t = plain(7).with_pinned(&[30, 50]);
    t.apply_setting(";order=70,20,10,60,40,30,50;hidden=20");
    assert_eq!(t.order(), &[1, 0, 2, 3, 4, 6, 5]);
    assert!(!t.is_shown(1) && t.is_shown(2) && t.is_shown(4));
    // Pinning after an arrangement that crossed the place: back on its declared side.
    let mut t = plain(4);
    assert!(t.move_before(3, Some(0)));
    assert!(t.move_before(1, None));
    assert_eq!(t.order(), &[3, 0, 2, 1]);
    let t = t.with_pinned(&[30]);
    assert_eq!(t.order(), &[0, 1, 2, 3]);
    let mut t = plain(5);
    assert!(t.move_before(4, Some(0)) && t.move_before(1, Some(0)));
    assert_eq!(t.order(), &[4, 1, 0, 2, 3]);
    let t = t.with_pinned(&[30]);
    assert_eq!(t.order(), &[1, 0, 2, 4, 3]);
}

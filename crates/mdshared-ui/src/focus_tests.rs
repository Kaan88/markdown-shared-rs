use super::*;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

#[test]
fn duplicate_ids_keep_the_first_scope_and_options() {
    for mut f in [Focus::new(), Focus::new_indexed()] {
        f.begin_frame();
        f.add_with(1, Options::no_tab_stop());
        f.add_in(9, 1);
        f.add(2);
        f.add(1);
        f.end_frame();
        assert_eq!(f.declared.len(), 2);
        assert_eq!(f.declared[0].scope, None);
        assert!(!f.declared[0].tab_stop);
        assert!(f.tab(false));
        assert_eq!(f.focused(), Some(2));
    }
}

#[test]
fn indexed_ids_compare_equal_even_when_their_hashes_collide() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Id(u32);
    impl std::hash::Hash for Id {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            0_u8.hash(state);
        }
    }
    let mut f = Focus::new_indexed();
    f.add(Id(1));
    f.add(Id(2));
    f.add(Id(1));
    assert_eq!(f.declared.len(), 2);
    assert_eq!(f.slot(Id(1)), Some(0));
    assert_eq!(f.slot(Id(2)), Some(1));
    f.end_frame();
    assert_eq!(f.last_slot(Id(1)), Some(0));
    assert_eq!(f.last_slot(Id(2)), Some(1));
    f.focus(Id(1));
    f.begin_frame();
    assert_eq!(f.slot(Id(1)), None);
    f.add(Id(2));
    f.end_frame();
    assert_eq!(f.focused(), Some(Id(2)));
}

#[test]
fn indexed_focus_matches_the_original_for_scopes_groups_and_tab() {
    let mut linear = Focus::new();
    let mut indexed = Focus::new_indexed();
    for f in [&mut linear, &mut indexed] {
        f.begin_frame();
        f.add_in_group(50, 1);
        f.add_in_group(51, 2);
        f.add_with(3, Options::no_tab_stop());
        f.add(4);
        f.end_frame();
    }
    for shift in [false, false, true, true] {
        assert_eq!(linear.tab(shift), indexed.tab(shift));
        assert_eq!(linear.focused(), indexed.focused());
    }
    assert_eq!(linear.next_group(false), indexed.next_group(false));
    assert_eq!(linear.focused(), indexed.focused());
    for f in [&mut linear, &mut indexed] {
        f.push_scope_on(90, 11);
        f.begin_frame();
        f.add_in_group(50, 1);
        f.add_in_group(51, 2);
        f.add_in(90, 10);
        f.add_in(90, 11);
        f.end_frame();
    }
    assert_eq!(linear.focused(), indexed.focused());
    assert_eq!(linear.tab(true), indexed.tab(true));
    assert_eq!(linear.focused(), indexed.focused());
    assert_eq!(linear.pop_scope(), indexed.pop_scope());
    assert_eq!(linear.focused(), indexed.focused());
}

#[test]
fn indexed_registration_uses_few_equality_checks_for_three_thousand_ids() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COMPARISONS: AtomicUsize = AtomicUsize::new(0);
    #[derive(Clone, Copy, Debug)]
    struct Id(u32);
    impl std::hash::Hash for Id {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            self.0.hash(state);
        }
    }
    impl PartialEq for Id {
        fn eq(&self, other: &Self) -> bool {
            COMPARISONS.fetch_add(1, Ordering::Relaxed);
            self.0 == other.0
        }
    }
    impl Eq for Id {}
    let mut f = Focus::new_indexed();
    COMPARISONS.store(0, Ordering::Relaxed);
    for id in 0..3_000 {
        f.add(Id(id));
    }
    assert!(COMPARISONS.load(Ordering::Relaxed) < 30_000);
    let mut linear = Focus::new();
    COMPARISONS.store(0, Ordering::Relaxed);
    for id in 0..3_000 {
        linear.add(Id(id));
    }
    assert!(COMPARISONS.load(Ordering::Relaxed) > 4_000_000);
}

#[test]
#[ignore = "release timing experiment"]
fn registration_time_for_large_frames() {
    use std::hint::black_box;
    use std::time::Instant;

    for count in [3_000, 10_000] {
        for (label, mut focus) in [("linear", Focus::new()), ("indexed", Focus::new_indexed())] {
            for id in 0..count {
                focus.add(id);
            }
            let start = Instant::now();
            for _ in 0..10 {
                focus.begin_frame();
                for id in 0..count {
                    focus.add(black_box(id));
                }
                black_box(&focus);
            }
            eprintln!(
                "focus {label} {count}: {:?} per frame",
                start.elapsed() / 10
            );
        }
    }
}

/// Declares `ids` in the base scope and ends the frame.
fn frame(f: &mut Focus<u32>, ids: &[u32]) {
    f.begin_frame();
    for &id in ids {
        f.add(id);
    }
    f.end_frame();
}

/// Declares the base's `ids` and the widgets of one open scope, and ends the frame.
fn scoped_frame(f: &mut Focus<u32>, base: &[u32], scope: u32, inside: &[u32]) {
    f.begin_frame();
    for &id in base {
        f.add(id);
    }
    for &id in inside {
        f.add_in(scope, id);
    }
    f.end_frame();
}

#[test]
fn tab_visits_the_widgets_in_the_order_they_were_declared_and_wraps_round() {
    let mut f = Focus::<u32>::new();
    frame(&mut f, &[1, 2, 3]);
    assert_eq!(f.focused(), None);
    assert!(f.tab(false) && f.focused() == Some(1));
    assert!(f.tab(false) && f.focused() == Some(2));
    assert!(f.tab(false) && f.focused() == Some(3));
    assert!(
        f.tab(false) && f.focused() == Some(1),
        "Tab wraps to the first"
    );
    assert!(f.ring_visible(1), "a Tab shows the ring");
}

#[test]
fn a_widget_that_is_no_tab_stop_before_the_gone_one_does_not_shift_its_place() {
    let mut f = Focus::<u32>::new();
    let declare = |f: &mut Focus<u32>, ids: &[u32]| {
        f.begin_frame();
        f.add_with(0, Options::no_tab_stop());
        for &id in ids {
            f.add(id);
        }
        f.end_frame();
    };
    declare(&mut f, &[1, 2, 3, 4]);
    f.tab(false);
    f.tab(false);
    assert_eq!(f.focused(), Some(2));
    declare(&mut f, &[1, 3, 4]);
    assert_eq!(
        f.focused(),
        Some(3),
        "the stop that took its place, not the one after"
    );
    declare(&mut f, &[1]);
    assert_eq!(f.focused(), Some(1), "past the end: the last stop");
}

#[test]
fn shift_tab_walks_backwards_and_wraps_from_the_first_to_the_last() {
    let mut f = Focus::<u32>::new();
    frame(&mut f, &[1, 2, 3]);
    assert!(
        f.tab(true) && f.focused() == Some(3),
        "Shift+Tab starts at the end"
    );
    assert!(f.tab(true) && f.focused() == Some(2));
    assert!(f.tab(true) && f.focused() == Some(1));
    assert!(
        f.tab(true) && f.focused() == Some(3),
        "Shift+Tab wraps to the last"
    );
}

#[test]
fn a_focused_widget_that_disappears_hands_the_focus_to_the_one_that_took_its_place() {
    let mut f = Focus::<u32>::new();
    frame(&mut f, &[1, 2, 3]);
    f.tab(false);
    f.tab(false);
    assert_eq!(f.focused(), Some(2));
    frame(&mut f, &[1, 3]);
    assert_eq!(f.focused(), Some(3), "the next widget in the order");
    frame(&mut f, &[1, 2]);
    assert_eq!(f.focused(), Some(2), "the last one gone: the one before it");
    frame(&mut f, &[]);
    assert_eq!(f.focused(), None, "nothing left to focus");
}

#[test]
fn an_empty_frame_takes_the_focus_off_the_only_widget() {
    let mut f = Focus::<u32>::new();
    frame(&mut f, &[1]);
    f.tab(false);
    assert!(f.is_focused(1));
    frame(&mut f, &[]);
    assert_eq!(f.focused(), None);
    assert!(!f.is_focused(1));
    assert!(!f.tab(false), "there is nothing to tab to");
}

#[test]
fn tab_skips_a_widget_that_is_not_a_tab_stop_but_a_press_still_focuses_it() {
    let mut f = Focus::<u32>::new();
    f.begin_frame();
    f.add(1);
    f.add_with(2, Options::no_tab_stop());
    f.add(3);
    f.end_frame();
    f.tab(false);
    assert_eq!(f.focused(), Some(1));
    f.tab(false);
    assert_eq!(
        f.focused(),
        Some(3),
        "Tab passes over the widget without a stop"
    );
    f.tab(false);
    assert_eq!(f.focused(), Some(1));
    assert!(f.focus(2), "a press can put the focus on it");
    assert!(f.is_focused(2));
    assert!(!f.ring_visible(2), "the press hides the ring");
    f.tab(false);
    assert_eq!(
        f.focused(),
        Some(3),
        "Tab continues after the widget pressed"
    );
}

#[test]
fn tab_with_no_tab_stop_in_the_scope_stays_put_and_answers_false() {
    let mut f = Focus::<u32>::new();
    f.begin_frame();
    f.add_with(7, Options::no_tab_stop());
    f.end_frame();
    assert!(!f.tab(false));
    assert_eq!(f.focused(), None);
    f.focus(7);
    assert!(!f.tab(false));
    assert_eq!(f.focused(), Some(7));
}

#[test]
fn a_scope_skips_its_own_widgets_without_a_tab_stop_but_a_press_still_focuses_them() {
    let mut f = Focus::<u32>::new();
    frame(&mut f, &[1]);
    f.push_scope(10);
    f.begin_frame();
    f.add(1);
    f.add_in(10, 20);
    f.add_in_with(10, 21, Options::no_tab_stop());
    f.add_in(10, 22);
    f.end_frame();
    assert_eq!(f.focused(), Some(20));
    f.tab(false);
    assert_eq!(
        f.focused(),
        Some(22),
        "Tab passes over the scope's own skip"
    );
    f.tab(false);
    assert_eq!(f.focused(), Some(20));
    assert!(f.focus(21));
    assert!(f.is_focused(21), "a press reaches it inside the scope");
    f.tab(false);
    assert_eq!(f.focused(), Some(22), "and Tab carries on after it");
}

#[test]
fn a_widget_declared_twice_in_one_frame_is_declared_once_with_its_first_options() {
    let mut f = Focus::<u32>::new();
    f.begin_frame();
    f.add(1);
    f.add_with(1, Options::no_tab_stop());
    f.add_in(9, 1);
    f.add(2);
    f.end_frame();
    f.tab(false);
    assert_eq!(
        f.focused(),
        Some(1),
        "the first declaration's Tab stop stands"
    );
    f.tab(false);
    assert_eq!(f.focused(), Some(2), "and the id is in the order only once");
}

#[test]
fn the_ring_shows_for_the_keyboard_and_hides_for_the_pointer_until_the_next_key() {
    let mut f = Focus::<u32>::new();
    frame(&mut f, &[1, 2]);
    assert!(f.focus(1));
    assert!(!f.ring_visible(1), "a click focuses without a ring");
    f.key_used();
    assert!(f.ring_visible(1), "a key shows it");
    f.pointer_used();
    assert!(!f.ring_visible(1), "the pointer hides it again");
    f.tab(false);
    assert!(f.ring_visible(2));
    assert!(!f.ring_visible(1), "no ring where the focus is not");
    assert!(!f.ring_visible(9));
    assert!(!f.focus(2), "a press on the focused widget changes nothing");
    assert!(!f.ring_visible(2), "and still hides the ring");
}

#[test]
fn blur_takes_the_focus_and_the_ring_off_every_widget() {
    let mut f = Focus::<u32>::new();
    frame(&mut f, &[1]);
    f.focus(1);
    f.key_used();
    assert!(f.ring_visible(1));
    f.blur();
    assert_eq!(f.focused(), None);
    assert!(!f.ring_visible(1));
}

#[test]
fn a_scope_takes_the_focus_keeps_tab_inside_and_gives_the_focus_back_when_it_closes() {
    let mut f = Focus::<u32>::new();
    frame(&mut f, &[1, 2, 3]);
    f.tab(false);
    f.tab(false);
    assert_eq!(f.focused(), Some(2));
    f.push_scope(10);
    assert_eq!(f.scope(), Some(10));
    scoped_frame(&mut f, &[1, 2, 3], 10, &[20, 21]);
    assert_eq!(f.focused(), Some(20), "the scope's first widget");
    f.tab(false);
    assert_eq!(f.focused(), Some(21));
    f.tab(false);
    assert_eq!(f.focused(), Some(20), "Tab stays inside the scope");
    f.tab(true);
    assert_eq!(f.focused(), Some(21), "Shift+Tab too");
    assert!(f.pop_scope());
    assert_eq!(f.focused(), Some(2), "the widget that had the focus before");
    assert_eq!(f.scope(), None);
    f.tab(false);
    assert_eq!(f.focused(), Some(3), "Tab is back on the base widgets");
    assert!(!f.pop_scope(), "nothing left to close");
}

#[test]
fn a_scope_can_open_on_the_widget_the_caller_names() {
    let mut f = Focus::<u32>::new();
    frame(&mut f, &[1, 2]);
    f.push_scope_on(10, 22);
    scoped_frame(&mut f, &[1, 2], 10, &[20, 21, 22]);
    assert_eq!(f.focused(), Some(22), "the named widget, not the first");
    f.tab(false);
    assert_eq!(f.focused(), Some(20), "the scope wraps as usual");

    let mut g = Focus::<u32>::new();
    frame(&mut g, &[1]);
    g.push_scope_on(10, 99);
    scoped_frame(&mut g, &[1], 10, &[20, 21]);
    assert_eq!(
        g.focused(),
        Some(20),
        "a name it does not declare is the first"
    );
}

#[test]
fn nested_scopes_stack_and_each_pop_returns_to_its_own_widget() {
    let mut f = Focus::<u32>::new();
    frame(&mut f, &[1, 2]);
    f.tab(false);
    assert_eq!(f.focused(), Some(1));
    f.push_scope(10);
    scoped_frame(&mut f, &[1, 2], 10, &[20, 21]);
    assert_eq!(f.focused(), Some(20));
    f.tab(false);
    assert_eq!(f.focused(), Some(21));
    f.push_scope(11);
    assert_eq!(f.scope(), Some(11));
    f.begin_frame();
    f.add(1);
    f.add(2);
    f.add_in(10, 20);
    f.add_in(10, 21);
    f.add_in(11, 30);
    f.add_in(11, 31);
    f.end_frame();
    assert_eq!(f.focused(), Some(30), "the inner scope's first widget");
    f.tab(false);
    assert_eq!(f.focused(), Some(31));
    f.tab(false);
    assert_eq!(f.focused(), Some(30), "the inner scope wraps inside itself");
    assert!(f.pop_scope());
    assert_eq!(f.focused(), Some(21), "back into the dialog");
    assert_eq!(f.scope(), Some(10));
    f.tab(false);
    assert_eq!(f.focused(), Some(20), "the dialog's own order");
    assert!(f.pop_scope());
    assert_eq!(f.focused(), Some(1), "and back to the base");
    assert_eq!(f.scope(), None);
}

#[test]
fn a_scope_that_closes_after_its_remembered_widget_left_gives_the_focus_to_its_neighbour() {
    let mut f = Focus::<u32>::new();
    frame(&mut f, &[1, 2, 3]);
    f.tab(false);
    f.tab(false);
    assert_eq!(f.focused(), Some(2));
    f.push_scope(10);
    scoped_frame(&mut f, &[1, 3], 10, &[20]);
    assert_eq!(f.focused(), Some(20));
    assert!(f.pop_scope());
    assert_eq!(
        f.focused(),
        Some(3),
        "the stop that followed the one remembered"
    );

    let mut g = Focus::<u32>::new();
    frame(&mut g, &[1, 2, 3]);
    g.tab(false);
    g.tab(false);
    g.push_scope(10);
    scoped_frame(&mut g, &[1], 10, &[20]);
    assert!(g.pop_scope());
    assert_eq!(
        g.focused(),
        Some(1),
        "the neighbour left too: the first stop left"
    );

    let mut h = Focus::<u32>::new();
    frame(&mut h, &[1, 2]);
    h.tab(false);
    h.tab(false);
    h.push_scope(10);
    scoped_frame(&mut h, &[], 10, &[20]);
    assert!(h.pop_scope());
    assert_eq!(h.focused(), None, "nothing is left to return to");
}

#[test]
fn a_scope_that_declares_no_widget_has_no_focus_and_takes_the_first_one_that_appears() {
    let mut f = Focus::<u32>::new();
    frame(&mut f, &[1, 2]);
    f.tab(false);
    assert_eq!(f.focused(), Some(1));
    f.push_scope(10);
    frame(&mut f, &[1, 2]);
    assert_eq!(f.scope(), Some(10));
    assert_eq!(f.focused(), None, "the open scope has no widgets to focus");
    assert!(!f.tab(false), "and Tab has nowhere to go inside it");
    assert_eq!(f.focused(), None);
    scoped_frame(&mut f, &[1, 2], 10, &[20, 21]);
    assert_eq!(
        f.focused(),
        Some(20),
        "the first widget that appears takes it"
    );
}

#[test]
fn a_new_model_is_empty_and_the_options_default_to_a_tab_stop() {
    assert_eq!(Options::default(), Options::new());
    assert!(Options::new().tab_stop);
    assert!(!Options::no_tab_stop().tab_stop);
    let a = Focus::<u32>::new();
    let b = Focus::<u32>::default();
    assert_eq!(a.focused(), None);
    assert_eq!(a.focused(), b.focused());
    assert_eq!(a.scope(), None);
}

const SIDEBAR: u32 = 100;
const LIST: u32 = 200;
const READER: u32 = 300;

/// Declares, in the base scope, each group's widgets in turn, and ends the frame.
fn grouped(f: &mut Focus<u32>, groups: &[(u32, &[u32])]) {
    f.begin_frame();
    for &(group, ids) in groups {
        for &id in ids {
            f.add_in_group(group, id);
        }
    }
    f.end_frame();
}

/// The three panes of a mail client: a sidebar, a message list and a reader.
fn mail(f: &mut Focus<u32>) {
    grouped(f, &[(SIDEBAR, &[1, 2]), (LIST, &[3, 4]), (READER, &[5])]);
}

#[test]
fn f6_moves_to_each_group_in_declaration_order_and_wraps_round_both_ways() {
    let mut f = Focus::<u32>::new();
    mail(&mut f);
    assert!(
        f.next_group(false) && f.focused() == Some(1),
        "nothing focused: the first"
    );
    assert_eq!(f.focused_group(), Some(SIDEBAR));
    assert!(f.next_group(false) && f.focused() == Some(3));
    assert_eq!(f.focused_group(), Some(LIST));
    assert!(f.next_group(false) && f.focused() == Some(5));
    assert!(
        f.next_group(false) && f.focused() == Some(1),
        "F6 wraps to the first group"
    );
    assert!(
        f.next_group(true) && f.focused() == Some(5),
        "Shift+F6 wraps to the last group"
    );
    assert!(f.next_group(true) && f.focused() == Some(3));
    assert!(f.next_group(true) && f.focused() == Some(1));

    let mut g = Focus::<u32>::new();
    mail(&mut g);
    assert!(
        g.next_group(true) && g.focused() == Some(5),
        "nothing focused: Shift+F6 starts at the last"
    );
}

#[test]
fn f6_lands_on_the_widget_that_last_had_the_focus_in_each_group() {
    let mut f = Focus::<u32>::new();
    mail(&mut f);
    f.next_group(false);
    f.tab(false);
    assert_eq!(f.focused(), Some(2));
    mail(&mut f);
    f.next_group(false);
    f.tab(false);
    assert_eq!(f.focused(), Some(4));
    mail(&mut f);
    f.next_group(false);
    assert_eq!(f.focused(), Some(5));
    mail(&mut f);
    assert!(f.next_group(false));
    assert_eq!(
        f.focused(),
        Some(2),
        "the sidebar's last focus, not its first"
    );
    assert!(f.next_group(false));
    assert_eq!(
        f.focused(),
        Some(4),
        "and the list's, with no frame between"
    );
    f.focus(1);
    assert!(f.next_group(false) && f.focused() == Some(4));
    assert!(f.next_group(false) && f.focused() == Some(5));
    assert!(f.next_group(false));
    assert_eq!(f.focused(), Some(1), "a press counts as the last focus too");
}

#[test]
fn a_remembered_widget_that_is_removed_gives_way_to_the_groups_first_tab_stop() {
    let declare = |f: &mut Focus<u32>, sidebar: &[u32]| {
        f.begin_frame();
        f.add_in_group_with(SIDEBAR, 0, Options::no_tab_stop());
        for &id in sidebar {
            f.add_in_group(SIDEBAR, id);
        }
        f.add_in_group(LIST, 3);
        f.end_frame();
    };
    let mut f = Focus::<u32>::new();
    declare(&mut f, &[1, 2, 8]);
    f.next_group(false);
    f.tab(false);
    assert_eq!(f.focused(), Some(2));
    f.next_group(false);
    assert_eq!(f.focused(), Some(3));
    declare(&mut f, &[1, 8]);
    assert!(f.next_group(false));
    assert_eq!(
        f.focused(),
        Some(1),
        "the first Tab stop: not the widget without one, not the gone one's neighbour"
    );
    f.tab(false);
    assert_eq!(f.focused(), Some(8));
    f.next_group(false);
    assert_eq!(f.focused(), Some(3));
    declare(&mut f, &[1]);
    declare(&mut f, &[1, 8]);
    assert!(f.next_group(false));
    assert_eq!(
        f.focused(),
        Some(1),
        "a widget that went away and came back is not remembered"
    );
}

#[test]
fn a_group_with_no_tab_stop_is_passed_over_both_ways() {
    let mut f = Focus::<u32>::new();
    let declare = |f: &mut Focus<u32>| {
        f.begin_frame();
        f.add_in_group(SIDEBAR, 1);
        f.add_in_group_with(LIST, 3, Options::no_tab_stop());
        f.add_in_group(READER, 5);
        f.end_frame();
    };
    declare(&mut f);
    f.next_group(false);
    assert_eq!(f.focused(), Some(1));
    assert!(
        f.next_group(false) && f.focused() == Some(5),
        "the list is skipped"
    );
    assert!(f.next_group(true) && f.focused() == Some(1), "Shift+F6 too");
    f.focus(3);
    assert_eq!(f.focused_group(), Some(LIST));
    assert!(
        f.next_group(false) && f.focused() == Some(5),
        "from inside it, the group after it"
    );
    f.focus(3);
    assert!(
        f.next_group(true) && f.focused() == Some(1),
        "and the group before it"
    );
}

#[test]
fn a_widget_a_press_focused_is_where_its_group_returns_even_with_no_tab_stop() {
    let mut f = Focus::<u32>::new();
    f.begin_frame();
    f.add_in_group(SIDEBAR, 1);
    f.add_in_group_with(SIDEBAR, 2, Options::no_tab_stop());
    f.add_in_group(LIST, 3);
    f.end_frame();
    f.focus(2);
    assert!(f.next_group(false) && f.focused() == Some(3));
    assert!(f.next_group(false) && f.focused() == Some(2));
}

#[test]
fn a_group_that_disappears_is_forgotten_and_starts_on_its_first_stop_when_it_returns() {
    let mut f = Focus::<u32>::new();
    grouped(&mut f, &[(SIDEBAR, &[1, 2]), (LIST, &[3, 4])]);
    f.next_group(false);
    f.next_group(false);
    f.tab(false);
    assert_eq!(f.focused(), Some(4));
    f.next_group(false);
    assert_eq!(f.focused(), Some(1));
    grouped(&mut f, &[(SIDEBAR, &[1, 2])]);
    assert!(
        f.next_group(false) && f.focused() == Some(1),
        "one group: F6 stays where the focus was in it"
    );
    grouped(&mut f, &[(SIDEBAR, &[1, 2]), (LIST, &[3, 4])]);
    assert!(f.next_group(false));
    assert_eq!(
        f.focused(),
        Some(3),
        "the list came back new: its first stop"
    );
}

#[test]
fn f6_does_nothing_while_a_scope_is_open_and_works_again_once_it_closes() {
    let declare = |f: &mut Focus<u32>, dialog: bool| {
        f.begin_frame();
        f.add_in_group(SIDEBAR, 1);
        f.add_in_group(LIST, 3);
        if dialog {
            f.add_in(10, 20);
            f.add_in(10, 21);
        }
        f.end_frame();
    };
    let mut f = Focus::<u32>::new();
    declare(&mut f, false);
    f.next_group(false);
    assert_eq!(f.focused(), Some(1));
    f.push_scope(10);
    declare(&mut f, true);
    assert_eq!(f.focused(), Some(20));
    assert_eq!(f.focused_group(), None, "the dialog's widget is in no pane");
    f.pointer_used();
    assert!(!f.next_group(false), "F6 does nothing in a dialog");
    assert_eq!(f.focused(), Some(20), "the focus stays in it");
    assert!(f.ring_visible(20), "the key still shows the ring");
    assert!(!f.next_group(true));
    assert_eq!(f.focused(), Some(20));
    assert!(f.pop_scope());
    assert_eq!(f.focused(), Some(1), "the scope gives back what it took");
    declare(&mut f, false);
    assert!(
        f.next_group(false) && f.focused() == Some(3),
        "and F6 works again"
    );
}

#[test]
fn tab_walks_the_whole_order_across_groups_and_groups_need_not_be_contiguous() {
    let mut f = Focus::<u32>::new();
    f.begin_frame();
    f.add(0);
    f.add_in_group(SIDEBAR, 1);
    f.add_in_group(LIST, 3);
    f.add_in_group(SIDEBAR, 2);
    f.add(9);
    f.end_frame();
    for want in [0, 1, 3, 2, 9, 0] {
        assert!(f.tab(false));
        assert_eq!(f.focused(), Some(want), "Tab forward");
    }
    for want in [9, 2, 3, 1, 0] {
        assert!(f.tab(true));
        assert_eq!(f.focused(), Some(want), "Shift+Tab");
    }
    f.blur();
    assert!(f.next_group(false) && f.focused() == Some(1));
    f.tab(false);
    f.tab(false);
    assert_eq!(
        f.focused(),
        Some(2),
        "Tab left the list for the sidebar again"
    );
    assert_eq!(f.focused_group(), Some(SIDEBAR));
    assert!(
        f.next_group(false) && f.focused() == Some(3),
        "the list follows"
    );
    assert!(
        f.next_group(false) && f.focused() == Some(2),
        "the sidebar's last focus, declared after the list"
    );
}

#[test]
fn f6_from_a_widget_in_no_group_goes_to_the_group_after_it_or_before_it() {
    let mut f = Focus::<u32>::new();
    f.begin_frame();
    f.add(0);
    f.add_in_group(SIDEBAR, 1);
    f.add(6);
    f.add_in_group(LIST, 3);
    f.add(9);
    f.end_frame();
    f.focus(0);
    assert!(f.next_group(false) && f.focused() == Some(1));
    f.focus(6);
    assert!(f.next_group(false) && f.focused() == Some(3));
    f.focus(6);
    assert!(f.next_group(true) && f.focused() == Some(1));
    f.focus(0);
    assert!(
        f.next_group(true) && f.focused() == Some(3),
        "before the first group: Shift+F6 wraps to the last"
    );
    f.focus(9);
    assert!(
        f.next_group(false) && f.focused() == Some(1),
        "after the last group: F6 wraps to the first"
    );
    f.focus(77);
    assert!(
        f.next_group(false) && f.focused() == Some(1),
        "an undeclared focus counts as none"
    );
}

#[test]
fn f6_with_no_group_or_on_an_empty_frame_answers_false_and_moves_nothing() {
    let mut f = Focus::<u32>::new();
    assert!(!f.next_group(false), "a new model has no group");
    assert!(!f.next_group(true));
    frame(&mut f, &[1, 2]);
    f.tab(false);
    f.pointer_used();
    assert!(!f.next_group(false));
    assert_eq!(f.focused(), Some(1), "the focus stays");
    assert!(f.ring_visible(1), "and the key shows its ring");

    let mut g = Focus::<u32>::new();
    mail(&mut g);
    g.next_group(false);
    frame(&mut g, &[]);
    assert_eq!(g.focused(), None);
    assert!(!g.next_group(false));
    assert!(!g.next_group(true));
    assert_eq!(g.focused(), None);
    assert_eq!(g.focused_group(), None);
    assert_eq!(g.group_of(1), None);
    mail(&mut g);
    assert!(
        g.next_group(false) && g.focused() == Some(1),
        "the panes came back new"
    );
}

#[test]
fn f6_shows_the_ring_as_a_key_does() {
    let mut f = Focus::<u32>::new();
    mail(&mut f);
    f.focus(1);
    assert!(!f.ring_visible(1), "a click shows no ring");
    f.next_group(false);
    assert!(f.ring_visible(3), "F6 does");
}

#[test]
fn group_of_answers_the_group_of_the_first_declaration_in_the_base() {
    let mut f = Focus::<u32>::new();
    f.begin_frame();
    f.add_in_group(SIDEBAR, 1);
    f.add_in_group(LIST, 1);
    f.add(4);
    f.add_in_group(LIST, 4);
    f.add_in_group(LIST, 3);
    f.add_in(10, 20);
    f.end_frame();
    assert_eq!(f.group_of(1), Some(SIDEBAR), "the first declaration stands");
    assert_eq!(f.group_of(4), None, "first declared in no group");
    assert_eq!(f.group_of(3), Some(LIST));
    assert_eq!(f.group_of(20), None, "a scope's widget is in no group");
    assert_eq!(f.group_of(77), None, "nor is an undeclared one");
    assert_eq!(f.focused_group(), None, "nothing has the focus");
    f.focus(3);
    assert_eq!(f.focused_group(), Some(LIST));
    f.focus(4);
    assert_eq!(f.focused_group(), None);
}

fn at(bmp: &Bitmap, x: usize, y: usize) -> [u8; 3] {
    let o = (y * 60 + x) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// A 60 x 60 popup with a 20 x 20 widget on it and, when asked, its focus ring.
fn ringed(pal: &Palette, ring: bool, radius: f32) -> Bitmap {
    let mut bmp = Bitmap::new(60, 60);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 60.0, 60.0), pal.popup);
        if ring {
            draw_ring(&mut p, pal, Rect::new(20.0, 20.0, 20.0, 20.0), radius);
        }
    }
    bmp
}

#[test]
fn the_focus_ring_is_two_px_of_accent_just_outside_the_widget_and_leaves_it_untouched() {
    for pal in [&LIGHT, &DARK] {
        let plain = ringed(pal, false, 4.0);
        let ring = ringed(pal, true, 4.0);
        assert_ne!(plain.pixels, ring.pixels, "the ring drew nothing");
        for (x, y) in [(18, 30), (41, 30), (30, 18), (30, 41)] {
            assert_eq!(at(&ring, x, y), pal.accent, "the ring at {x},{y}");
        }
        // The widget's own square is what it was, pixel for pixel, along both middles; the
        // four square corners are outside its rounded corners and outside the ring's.
        for x in 20..40 {
            for y in [24, 27, 30, 33, 36] {
                assert_eq!(at(&ring, x, y), at(&plain, x, y), "changed {x},{y}");
            }
        }
        for y in 20..40 {
            for x in [24, 27, 30, 33, 36] {
                assert_eq!(at(&ring, x, y), at(&plain, x, y), "changed {x},{y}");
            }
        }
        // And nothing past the ring, which reaches three px outside.
        for (x, y) in [(15, 30), (44, 30), (30, 15), (30, 44)] {
            assert_eq!(at(&ring, x, y), at(&plain, x, y), "reached {x},{y}");
        }
    }
}

#[test]
fn a_ring_around_nothing_draws_nothing_and_a_bad_radius_is_a_square_ring() {
    for r in [
        Rect::new(20.0, 20.0, 0.0, 20.0),
        Rect::new(20.0, 20.0, 20.0, -3.0),
        Rect::new(f32::NAN, 20.0, 20.0, 20.0),
        Rect::new(20.0, f32::INFINITY, 20.0, 20.0),
    ] {
        let plain = ringed(&LIGHT, false, 4.0);
        let mut bmp = plain.clone();
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            draw_ring(&mut p, &LIGHT, r, 4.0);
        }
        assert_eq!(bmp.pixels, plain.pixels, "drew {r:?}");
    }
    let square = ringed(&LIGHT, true, f32::NAN);
    assert_eq!(
        at(&square, 18, 30),
        LIGHT.accent,
        "a square ring, still outside"
    );
}

/// The sheet a person looks at: the ring round a button, a tick box and a field, light and
/// dark at two scales. `cargo test -p mdshared-ui focus_sheet -- --ignored`, then open
/// target/specimen/focus-ring.png and focus-ring-150.png.
#[test]
#[ignore]
fn focus_sheet() {
    let (w, h) = (240.0, 300.0);
    for (scale, file) in [(1.0, "focus-ring.png"), (1.5, "focus-ring-150.png")] {
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (half, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            let oy = half as f32 * (h / 2.0);
            p.fill(Rect::new(0.0, oy, w, h / 2.0), pal.page);
            let o = p.offset(0.0, oy);
            let button = Rect::new(60.0, 24.0, 120.0, 30.0);
            draw_ring(&mut p, pal, button, 6.0);
            p.rbox(button, 6.0, pal.bar);
            let tick = Rect::new(112.0, 76.0, 16.0, 16.0);
            draw_ring(&mut p, pal, tick, 4.0);
            p.frame(tick, 4.0, pal.field, pal.accent);
            let field = Rect::new(40.0, 116.0, 160.0, 26.0);
            draw_ring(&mut p, pal, field, 5.0);
            p.frame(field, 5.0, pal.field, pal.line);
            p.restore_offset(o);
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}

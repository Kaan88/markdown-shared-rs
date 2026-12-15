//! Popup lifecycle, pointer click-and-release, reconciliation, precedence, and completion-collapse
//! regression tests for [`PathBar`].

use std::time::Instant;

use mdshared_text::Bitmap;

use crate::gfx::{Gfx, Painter, Rect};
use crate::keys::{KeyName, Mods};
use crate::menu::Item;
use crate::theme;

use super::{
    Completion, Event, ExtraRow, FocusTarget, HEIGHT, Outcome, PathBar, Segment, draw_pathbar_popup,
};

fn approx_measure(_index: usize, label: &str, _is_last: bool) -> f32 {
    label.chars().count() as f32 * 8.0
}

fn local_bar() -> PathBar<String> {
    PathBar::new()
        .with_segments([
            Segment::new("C:\\", "C:\\".to_string()),
            Segment::new("Users", "C:\\Users".to_string()),
            Segment::new("kaan", "C:\\Users\\kaan".to_string()),
            Segment::new("Projects", "C:\\Users\\kaan\\Projects".to_string()),
            Segment::new("mdfile", "C:\\Users\\kaan\\Projects\\mdfile".to_string()),
        ])
        .with_edit_text("C:\\Users\\kaan\\Projects\\mdfile")
}

fn place_popup_for_test<K: Clone + PartialEq, M: Clone>(
    bar: &mut PathBar<K, M>,
    layout: &super::Layout,
    win: Rect,
) {
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(win.w as u32, win.h as u32);
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    draw_pathbar_popup(&mut p, &theme::LIGHT, layout, bar, win);
}

// Round 2 M1 + M6: Resizing closes an open overflow menu when its hidden range changes, and
// draw_pathbar_popup never mutates semantic popup or focus state.
#[test]
fn overflow_menu_closes_when_hidden_range_changes_and_draw_popup_does_not_mutate_state() {
    let mut bar = local_bar();
    let l1 = bar.layout_with(Rect::new(0.0, 0.0, 290.0, HEIGHT), approx_measure);
    let l2 = bar.layout_with(Rect::new(0.0, 0.0, 170.0, HEIGHT), approx_measure);
    assert_ne!(
        l1.hidden_segments(),
        l2.hidden_segments(),
        "narrower layout must widen hidden range"
    );

    let ov = l1.overflow_rect().unwrap();
    assert_eq!(
        bar.press(&l1, ov.cx(), ov.cy()),
        Outcome::Event(Event::OverflowOpened)
    );
    assert!(bar.is_overflow_open());

    // M6: Calling draw_pathbar_popup with the resized layout must NOT mutate model state.
    place_popup_for_test(&mut bar, &l2, Rect::new(0.0, 0.0, 400.0, 200.0));
    assert!(
        bar.is_overflow_open(),
        "draw_pathbar_popup must not mutate semantic popup state"
    );

    // Explicit reconcile closes the stale overflow menu.
    assert!(bar.reconcile(&l2));
    assert!(!bar.is_overflow_open());
}

// Round 2 M2 + L3: End-to-end pointer click-and-release in placed chevron menus, completion
// suggestions, extra row, release outside pressed row, and delayed completions while edit menu open.
#[test]
fn pointer_popup_clicks_work_end_to_end_and_delayed_completions_wait_for_edit_menu() {
    let mut gfx = Gfx::new();
    let mut bar = local_bar();
    let win = Rect::new(0.0, 0.0, 640.0, 320.0);
    let area = Rect::new(10.0, 10.0, 560.0, HEIGHT);
    let layout = bar.layout_with(area, approx_measure);

    // 1. Placed chevron menu: press row 0, release outside -> no activation; press+release row 0 -> MenuItemChosen.
    let ch0 = layout.chevron_rect(0).unwrap();
    let req = match bar.press(&layout, ch0.cx(), ch0.cy()) {
        Outcome::Event(Event::ChevronOpened(_, r)) => r,
        other => panic!("expected ChevronOpened, got {other:?}"),
    };
    assert!(bar.set_menu_items(
        &layout,
        req,
        vec![
            Item::new("Users".into(), "Users"),
            Item::new("Windows".into(), "Windows"),
        ],
    ));
    place_popup_for_test(&mut bar, &layout, win);
    let row0 = (ch0.x + 20.0, ch0.bottom() + 20.0);
    assert!(bar.popup_contains(row0.0, row0.1));
    assert_eq!(bar.press(&layout, row0.0, row0.1), Outcome::Redraw);
    assert_eq!(bar.release(&layout, 600.0, 300.0), Outcome::Redraw);
    assert!(bar.is_popup_open());
    assert_eq!(bar.press(&layout, row0.0, row0.1), Outcome::Redraw);
    assert_eq!(
        bar.release(&layout, row0.0, row0.1),
        Outcome::Event(Event::MenuItemChosen("C:\\".into(), "Users".into()))
    );

    // 2. Placed completion popup: click suggestion row -> Submitted; click extra row -> ExtraRowActivated.
    bar.begin_edit_with("C:\\Pr");
    let edit_l = bar.layout_with(area, approx_measure);
    let c_req = bar.completion_request().unwrap();
    assert!(bar.set_completions(c_req, vec![Completion::new("C:\\Projects")]));
    bar.set_extra_row(Some(ExtraRow::new("Search for 'Pr'").with_value("Pr")));
    place_popup_for_test(&mut bar, &edit_l, win);
    let comp_row0 = (
        edit_l.field_rect().x + 30.0,
        edit_l.field_rect().bottom() + 20.0,
    );
    assert!(bar.popup_contains(comp_row0.0, comp_row0.1));
    assert_eq!(
        bar.press(&edit_l, comp_row0.0, comp_row0.1),
        Outcome::Redraw
    );
    assert_eq!(
        bar.release(&edit_l, comp_row0.0, comp_row0.1),
        Outcome::Event(Event::Submitted("C:\\Projects".into()))
    );

    bar.begin_edit_with("query");
    bar.set_extra_row(Some(
        ExtraRow::new("Search for 'query'").with_value("query"),
    ));
    place_popup_for_test(&mut bar, &edit_l, win);
    assert_eq!(
        bar.press(&edit_l, comp_row0.0, comp_row0.1),
        Outcome::Redraw
    );
    assert_eq!(
        bar.release(&edit_l, comp_row0.0, comp_row0.1),
        Outcome::Event(Event::ExtraRowActivated("query".into()))
    );

    // 3. M2: Delayed completion reply arrives while FieldInput edit menu is open.
    bar.begin_edit_with("C:\\U");
    let delayed_req = bar.completion_request().unwrap();
    let now = Instant::now();
    let inside = (edit_l.field_rect().x + 20.0, edit_l.field_rect().cy());
    assert_eq!(
        bar.edit_secondary_press(&edit_l, &mut gfx, 1.0, inside, now),
        Outcome::Redraw
    );
    assert!(bar.field_input().menu_open());

    assert!(bar.set_completions(delayed_req, vec![Completion::new("C:\\Users")]));
    assert_eq!(bar.completions().len(), 1);
    assert!(
        !bar.is_completion_open(),
        "completion popup must NOT open underneath an active edit context menu"
    );

    assert_eq!(
        bar.edit_key(
            &edit_l,
            &mut gfx,
            1.0,
            &KeyName::Escape,
            Mods::default(),
            None,
            true
        ),
        Outcome::Redraw
    );
    assert!(!bar.field_input().menu_open());
    assert!(
        bar.is_completion_open(),
        "fresh completions should reopen once edit menu closes"
    );
}

// Round 3 M1: Even if caller forgets reconcile() after resize, set_menu_items(&narrow, R, ..)
// reconciles first and rejects the vanished chevron so widening later never resurrects it;
// layout_with_mut reconciles automatically in one call.
#[test]
fn set_menu_items_reconciles_against_layout_so_vanished_chevron_never_resurrects() {
    let mut bar = local_bar();
    let wide = bar.layout_with(Rect::new(0.0, 0.0, 680.0, HEIGHT), approx_measure);
    let ch2 = wide.chevron_rect(2).unwrap();
    let req = match bar.press(&wide, ch2.cx(), ch2.cy()) {
        Outcome::Event(Event::ChevronOpened(_, r)) => r,
        other => panic!("expected ChevronOpened, got {other:?}"),
    };

    let narrow = bar.layout_with(Rect::new(0.0, 0.0, 240.0, HEIGHT), approx_measure);
    assert!(narrow.hidden_segments().contains(&2));
    place_popup_for_test(&mut bar, &narrow, Rect::new(0.0, 0.0, 400.0, 200.0));

    assert!(!bar.set_menu_items(&narrow, req, vec![Item::new("sub".into(), "sub")]));
    assert!(!bar.is_popup_open());
    let wide_again = bar.layout_with_mut(Rect::new(0.0, 0.0, 680.0, HEIGHT), approx_measure);
    assert!(!bar.is_popup_open());
    assert!(wide_again.chevron_rect(2).is_some());
}

// Round 3 M2: Star and Up activation with an open chevron menu OR open FieldInput edit menu
// always suppresses the underlying Star/Up action across pointer and keyboard routes.
#[test]
fn star_and_up_respect_open_chevron_and_edit_menu_precedence_for_pointer_and_keyboard() {
    let mut gfx = Gfx::new();
    let mut bar = local_bar().with_up(true).with_star(true);
    let area = Rect::new(0.0, 0.0, 680.0, HEIGHT);
    let layout = bar.layout_with(area, approx_measure);
    let ch0 = layout.chevron_rect(0).unwrap();
    let star = layout.star_rect().unwrap();
    let up = layout.up_rect().unwrap();
    let plain = Mods::default();

    assert!(matches!(
        bar.press(&layout, ch0.cx(), ch0.cy()),
        Outcome::Event(Event::ChevronOpened(_, _))
    ));
    assert_eq!(bar.press(&layout, star.cx(), star.cy()), Outcome::Redraw);
    assert!(!bar.is_popup_open());
    assert!(!bar.is_starred());

    assert!(matches!(
        bar.press(&layout, ch0.cx(), ch0.cy()),
        Outcome::Event(Event::ChevronOpened(_, _))
    ));
    assert_eq!(bar.press(&layout, up.cx(), up.cy()), Outcome::Redraw);
    assert!(!bar.is_popup_open());

    assert!(matches!(
        bar.press(&layout, ch0.cx(), ch0.cy()),
        Outcome::Event(Event::ChevronOpened(_, _))
    ));
    bar.set_focused_item(Some(FocusTarget::Star));
    assert_eq!(
        bar.key(&layout, &KeyName::Enter, plain, None, false),
        Outcome::Taken
    );
    assert!(!bar.is_starred());
    assert!(bar.close_popup());

    bar.begin_edit();
    let edit_l = bar.layout_with(area, approx_measure);
    let now = Instant::now();
    let inside = (edit_l.field_rect().x + 20.0, edit_l.field_rect().cy());
    assert_eq!(
        bar.edit_secondary_press(&edit_l, &mut gfx, 1.0, inside, now),
        Outcome::Redraw
    );
    assert!(bar.field_input().menu_open());
    assert_eq!(bar.press(&edit_l, star.cx(), star.cy()), Outcome::Redraw);
    assert!(!bar.field_input().menu_open());
    assert!(!bar.is_starred());

    assert_eq!(
        bar.edit_secondary_press(&edit_l, &mut gfx, 1.0, inside, now),
        Outcome::Redraw
    );
    assert_eq!(bar.press(&edit_l, up.cx(), up.cy()), Outcome::Redraw);
    assert!(!bar.field_input().menu_open());
    assert!(
        bar.is_editing(),
        "dismissing edit menu on Up must not cancel edit or emit UpPressed"
    );
}

// Round 4 M1: Collapsing the edit field (width 32 with Up enabled -> empty field_rect) closes
// the completion popup so clicking where a row used to be never submits an invisible suggestion
// and a11y omits the list; widening again automatically reopens the popup while data is fresh.
#[test]
fn collapsing_edit_field_closes_completion_popup_blocks_stale_clicks_and_reopens_on_widen() {
    let mut bar = local_bar().with_up(true);
    let win = Rect::new(0.0, 0.0, 640.0, 320.0);
    let wide_area = Rect::new(10.0, 10.0, 560.0, HEIGHT);

    bar.begin_edit_with("C:\\Pr");
    let wide = bar.layout_with_mut(wide_area, approx_measure);
    let req = bar.completion_request().unwrap();
    assert!(bar.set_completions(
        req,
        vec![
            Completion::new("C:\\Projects"),
            Completion::new("C:\\Presentations"),
        ],
    ));
    assert!(bar.is_completion_open());
    place_popup_for_test(&mut bar, &wide, win);
    let old_row = (
        wide.field_rect().x + 30.0,
        wide.field_rect().bottom() + 20.0,
    );
    assert!(bar.popup_contains(old_row.0, old_row.1));

    // Resize to width 32 with Up enabled (UP_W 28 + BUTTON_GAP 4 = 32 -> field_rect.w == 0).
    let collapsed = bar.layout_with_mut(Rect::new(10.0, 10.0, 32.0, HEIGHT), approx_measure);
    assert_eq!(collapsed.field_rect().w, 0.0);
    assert!(
        !bar.is_completion_open(),
        "completion popup must close when field_rect collapses"
    );
    assert_eq!(bar.completions().len(), 2, "fresh suggestion data kept");

    #[cfg(feature = "a11y")]
    {
        let mut tree = crate::a11y::Tree::new(crate::a11y::id("Root"));
        tree.begin();
        let nodes = bar.a11y(&mut tree, &collapsed, "Path", "Path");
        assert!(
            nodes.popup.is_none(),
            "collapsed field must not expose completion list in a11y"
        );
    }

    // Clicking where the old completion row was must NOT submit an invisible suggestion.
    let p_out = bar.press(&collapsed, old_row.0, old_row.1);
    let r_out = bar.release(&collapsed, old_row.0, old_row.1);
    assert!(!matches!(p_out, Outcome::Event(Event::Submitted(_))));
    assert!(!matches!(r_out, Outcome::Event(Event::Submitted(_))));

    // Re-enter edit with fresh completions, collapse, then widen back -> popup reopens!
    bar.begin_edit_with("C:\\Pr");
    let wide2 = bar.layout_with_mut(wide_area, approx_measure);
    let req2 = bar.completion_request().unwrap();
    assert!(bar.set_completions(req2, vec![Completion::new("C:\\Projects")]));
    assert!(bar.is_completion_open());
    let _collapsed2 = bar.layout_with_mut(Rect::new(10.0, 10.0, 32.0, HEIGHT), approx_measure);
    assert!(!bar.is_completion_open());
    let _widened = bar.layout_with_mut(wide_area, approx_measure);
    assert!(
        bar.is_completion_open(),
        "completion popup must reopen when field becomes visible again with fresh data"
    );
    let _ = wide2;
}

// Final M1 + L1: Explicit dismissal (close_popup, cancel, Enter-submit) followed by an unchanged
// layout_with_mut must NEVER reopen the completion popup; and a11y combo box expanded state
// requires sane(layout.field_rect).
#[test]
fn explicitly_dismissed_completion_popup_stays_closed_across_reconcile() {
    let mut bar = local_bar().with_up(true);
    let wide_area = Rect::new(10.0, 10.0, 560.0, HEIGHT);
    let plain = Mods::default();

    // 1. close_popup() -> layout_with_mut() stays closed.
    bar.begin_edit_with("C:\\Pr");
    let _ = bar.layout_with_mut(wide_area, approx_measure);
    let r1 = bar.completion_request().unwrap();
    assert!(bar.set_completions(r1, vec![Completion::new("C:\\Projects")]));
    assert!(bar.is_completion_open());
    assert!(bar.close_popup());
    let _ = bar.layout_with_mut(wide_area, approx_measure);
    assert!(
        !bar.is_completion_open(),
        "close_popup must not reopen on next layout_with_mut"
    );

    // 2. cancel() (e.g. focus loss) -> layout_with_mut() stays closed.
    bar.begin_edit_with("C:\\Pr");
    let _ = bar.layout_with_mut(wide_area, approx_measure);
    let r2 = bar.completion_request().unwrap();
    assert!(bar.set_completions(r2, vec![Completion::new("C:\\Projects")]));
    assert!(bar.is_completion_open());
    assert!(bar.cancel());
    let _ = bar.layout_with_mut(wide_area, approx_measure);
    assert!(
        !bar.is_completion_open(),
        "cancel() must not reopen completion popup on next layout_with_mut"
    );

    // 3. Enter submitting typed text (no row highlighted) -> layout_with_mut() stays closed.
    bar.begin_edit_with("C:\\Pr");
    let wide = bar.layout_with_mut(wide_area, approx_measure);
    let r3 = bar.completion_request().unwrap();
    assert!(bar.set_completions(r3, vec![Completion::new("C:\\Projects")]));
    assert!(bar.is_completion_open());
    assert_eq!(
        bar.key(&wide, &KeyName::Enter, plain, None, false),
        Outcome::Event(Event::Submitted("C:\\Pr".into()))
    );
    assert!(!bar.is_completion_open());
    let _ = bar.layout_with_mut(wide_area, approx_measure);
    assert!(
        !bar.is_completion_open(),
        "Enter submit must not reopen completion popup on next layout_with_mut"
    );

    // 4. L1: Collapsed field_rect must report expanded=false on the a11y EditableComboBox even
    //    before reconcile() runs.
    #[cfg(feature = "a11y")]
    {
        bar.begin_edit_with("C:\\Pr");
        let r4 = bar.completion_request().unwrap();
        assert!(bar.set_completions(r4, vec![Completion::new("C:\\Projects")]));
        let collapsed = bar.layout_with(Rect::new(10.0, 10.0, 32.0, HEIGHT), approx_measure);
        assert_eq!(collapsed.field_rect().w, 0.0);
        let mut tree = crate::a11y::Tree::new(crate::a11y::id("Root"));
        tree.begin();
        let nodes = bar.a11y(&mut tree, &collapsed, "Path", "Path");
        tree.add(tree.root(), crate::a11y::window("T", 1.0, vec![nodes.bar]));
        let update = tree.end(nodes.focus);
        let field_node = update
            .nodes
            .iter()
            .find(|(id, _)| *id == crate::a11y::id("PathField"))
            .map(|(_, n)| n)
            .expect("field node");
        assert_eq!(
            field_node.is_expanded(),
            Some(false),
            "collapsed field must not advertise expanded=true in a11y"
        );
    }
}

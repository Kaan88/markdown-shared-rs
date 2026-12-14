//! Event-sequence, keyboard, pointer, wheel, async generation, IME and `FieldInput` routing tests
//! for [`PathBar`] (H2, H3, M1, M2, M3, M4, M6, M7, plus baseline interactions).

use std::time::Instant;

use crate::gfx::{Gfx, Painter, Rect};
use crate::keys::{KeyName, Mods};
use crate::menu::Item;
use crate::textfield::Preedit;
use crate::theme;
use mdshared_text::Bitmap;

use super::{
    Completion, Event, ExtraRow, FocusTarget, HEIGHT, Outcome, Overflow, PathBar, Segment,
    Separator, draw_pathbar_popup, edit_text_from_path, segments_from_path,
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

fn remote_bar() -> PathBar<String> {
    PathBar::new()
        .with_segments([
            Segment::new("sftp://prod", "sftp://prod/".to_string()),
            Segment::new("srv", "sftp://prod/srv".to_string()),
            Segment::new("www", "sftp://prod/srv/www".to_string()),
            Segment::new("releases", "sftp://prod/srv/www/releases".to_string()),
            Segment::new(
                "2026-04",
                "sftp://prod/srv/www/releases/2026-04".to_string(),
            ),
        ])
        .with_separator(Separator::Slash)
        .with_overflow(Overflow::Scroll)
        .with_up(true)
        .with_star(true)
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

// H2: Typing invalidates stale completions, popup and extra row; Tab/Down/Enter never accept stale
// suggestions from an earlier query.
#[test]
fn typing_invalidates_stale_completions_and_extra_row_before_new_reply() {
    let mut bar = local_bar();
    let area = Rect::new(0.0, 0.0, 640.0, HEIGHT);
    let layout = bar.layout_with(area, approx_measure);
    let plain = Mods::default();

    // Start editing with "C:\Pr"
    assert_eq!(
        bar.begin_edit_with("C:\\Pr"),
        Outcome::Event(Event::EditBegan)
    );
    let req1 = bar
        .completion_request()
        .expect("initial completion request");

    // Populate completions + query-dependent extra row for "C:\Pr"
    assert!(bar.set_completions(
        req1,
        vec![
            Completion::new("C:\\Projects"),
            Completion::new("C:\\Program Files")
        ],
    ));
    bar.set_extra_row(Some(
        ExtraRow::new("Search for 'C:\\Pr'").with_value("C:\\Pr"),
    ));
    assert!(bar.is_completion_open());
    assert_eq!(bar.completions().len(), 2);

    // User types "ivate" -> text becomes "C:\Private" BEFORE any new async reply arrives.
    let o = bar.key(&layout, &KeyName::Char('i'), plain, Some("ivate"), false);
    // Notice initial text was selected whole, so let's instead move to end first in a realistic sequence.
    assert!(matches!(o, Outcome::Event(Event::TextChanged(_))));

    // Realistic exact sequence from review H2:
    assert_eq!(bar.begin_edit_with("C:\\Pr"), Outcome::Redraw);
    let req2 = bar.completion_request().expect("req2");
    assert!(bar.set_completions(req2, vec![Completion::new("C:\\Projects")]));
    bar.set_extra_row(Some(
        ExtraRow::new("Search for 'C:\\Pr'").with_value("C:\\Pr"),
    ));
    // Deselect by moving caret to end without modifying text.
    bar.key(&layout, &KeyName::End, plain, None, false);
    assert!(bar.is_completion_open());

    // Type "ivate" -> "C:\Private"
    let o = bar.key(&layout, &KeyName::Char('i'), plain, Some("ivate"), false);
    assert_eq!(o, Outcome::Event(Event::TextChanged("C:\\Private".into())));
    assert!(
        bar.completions().is_empty(),
        "stale completions must be cleared"
    );
    assert!(
        bar.extra_row().is_none(),
        "query-dependent extra row must be cleared"
    );
    assert!(
        !bar.is_completion_open(),
        "stale completion popup must close"
    );

    // Pressing Tab before new reply must NOT accept "C:\Projects"
    let tab_o = bar.key(&layout, &KeyName::Tab, plain, None, false);
    assert_eq!(tab_o, Outcome::Unused);
    assert_eq!(bar.text(), "C:\\Private");

    // Pressing Down + Enter must NOT accept stale suggestion or stale extra row; submits current text.
    let _ = bar.key(&layout, &KeyName::Down, plain, None, false);
    let enter_o = bar.key(&layout, &KeyName::Enter, plain, None, false);
    assert_eq!(
        enter_o,
        Outcome::Event(Event::Submitted("C:\\Private".into()))
    );
}

// H3: Active IME preedit consumes Enter/Tab/Up/Down, first Escape clears preedit without leaving
// edit mode, second Escape cancels edit mode.
#[test]
fn ime_preedit_blocks_submit_and_completion_keys_and_first_escape_clears_preedit() {
    let mut bar = local_bar();
    let area = Rect::new(0.0, 0.0, 640.0, HEIGHT);
    let layout = bar.layout_with(area, approx_measure);
    let plain = Mods::default();

    bar.begin_edit_with("C:\\");
    let req = bar.completion_request().unwrap();
    assert!(bar.set_completions(req, vec![Completion::new("C:\\Users")]));
    assert!(bar.is_completion_open());

    // Start IME composition
    assert_eq!(
        bar.preedit(Some(Preedit {
            text: "にほん".into(),
            cursor: Some((0, 9)),
        })),
        Outcome::Redraw
    );
    assert!(bar.field().preedit().is_some());

    // Enter must be consumed without submitting
    assert_eq!(
        bar.key(&layout, &KeyName::Enter, plain, None, false),
        Outcome::Taken
    );
    assert!(bar.is_editing());

    // Tab, Down, Up must be consumed without accepting or moving completions
    assert_eq!(
        bar.key(&layout, &KeyName::Tab, plain, None, false),
        Outcome::Taken
    );
    assert_eq!(
        bar.key(&layout, &KeyName::Down, plain, None, false),
        Outcome::Taken
    );
    assert_eq!(
        bar.key(&layout, &KeyName::Up, plain, None, false),
        Outcome::Taken
    );
    assert_eq!(bar.text(), "C:\\");

    // First Escape clears the preedit and stays in edit mode
    assert_eq!(
        bar.key(&layout, &KeyName::Escape, plain, None, false),
        Outcome::Redraw
    );
    assert!(bar.is_editing());
    assert!(bar.field().preedit().is_none());

    // Second Escape cancels edit mode
    assert_eq!(
        bar.key(&layout, &KeyName::Escape, plain, None, false),
        Outcome::Event(Event::Cancelled)
    );
    assert!(!bar.is_editing());
}

// M1: Wheel deltas are logical px (no 48x re-multiplication) and popup wheel sign scrolls in the
// expected direction (negative dy scrolls down the list, positive dy scrolls back up).
#[test]
fn wheel_pans_strip_in_logical_px_and_scrolls_popups_with_normalized_sign() {
    // 1. Horizontal strip panning with both notch (48.0) and precision (12.5) deltas.
    let mut rbar = remote_bar();
    let area = Rect::new(0.0, 0.0, 220.0, HEIGHT);
    let l0 = rbar.layout_with(area, approx_measure);
    let start_scroll = l0.scroll();
    assert!(start_scroll > 80.0, "strip must have enough scroll range");
    let view = l0.scroll_view_rect();

    // Precision delta +12.5 logical px (moves content right -> scroll decreases by exactly 12.5).
    assert_eq!(
        rbar.wheel(&l0, view.cx(), view.cy(), 0.0, 12.5),
        Outcome::Redraw
    );
    let l1 = rbar.layout_with(area, approx_measure);
    assert!(
        ((start_scroll - l1.scroll()) - 12.5).abs() < 0.5,
        "expected 12.5 px pan, got {}",
        start_scroll - l1.scroll()
    );

    // One notch +48.0 logical px (NOT 48*48 = 2304!).
    let before_notch = l1.scroll();
    assert_eq!(
        rbar.wheel(&l1, view.cx(), view.cy(), 0.0, 48.0),
        Outcome::Redraw
    );
    let l2 = rbar.layout_with(area, approx_measure);
    assert!(
        ((before_notch - l2.scroll()) - 48.0).abs() < 0.5,
        "expected 48.0 px pan per notch, got {}",
        before_notch - l2.scroll()
    );

    // Horizontal precision delta dx = -15.0 (scrolls right / increases scroll by 15.0).
    let before_dx = l2.scroll();
    assert_eq!(
        rbar.wheel(&l2, view.cx(), view.cy(), -15.0, 0.0),
        Outcome::Redraw
    );
    let l3 = rbar.layout_with(area, approx_measure);
    assert!(
        ((l3.scroll() - before_dx) - 15.0).abs() < 0.5,
        "expected +15.0 px pan on dx=-15, got {}",
        l3.scroll() - before_dx
    );

    // 2. Overflowing chevron menu popup wheel sign: dy = -48.0 scrolls DOWN (row 0 moves up /
    // menu scroll increases), dy = +48.0 scrolls back UP.
    let mut bar = local_bar();
    let bar_area = Rect::new(10.0, 10.0, 500.0, HEIGHT);
    let bl = bar.layout_with(bar_area, approx_measure);
    let ch0 = bl.chevron_rect(0).unwrap();
    let req = match bar.press(&bl, ch0.cx(), ch0.cy()) {
        Outcome::Event(Event::ChevronOpened(_, r)) => r,
        other => panic!("expected ChevronOpened, got {other:?}"),
    };
    let many: Vec<Item<String>> = (0..30)
        .map(|i| Item::new(format!("dir-{i}"), format!("Folder {i}")))
        .collect();
    assert!(bar.set_menu_items(&bl, req, many));

    // Place inside a short window (180 px tall) so the 30-item menu overflows and can scroll.
    let short_win = Rect::new(0.0, 0.0, 520.0, 180.0);
    place_popup_for_test(&mut bar, &bl, short_win);

    // Read the menu's placed rect via popup_contains probe below ch0.
    let px = ch0.x + 12.0;
    let py = ch0.bottom() + 24.0;
    assert!(
        bar.popup_contains(px, py),
        "probe must lie inside placed menu"
    );

    // Wheel down (winit dy = -48.0) must move the menu (scroll down toward later items).
    assert_eq!(bar.wheel(&bl, px, py, 0.0, -48.0), Outcome::Redraw);
    // Wheel up (winit dy = +48.0) must scroll back up to top.
    assert_eq!(bar.wheel(&bl, px, py, 0.0, 48.0), Outcome::Redraw);
    // At top again, another wheel up (+48.0) cannot scroll further (Taken, not Redraw).
    assert_eq!(bar.wheel(&bl, px, py, 0.0, 48.0), Outcome::Taken);
}

// M2: RequestId generation tracking rejects stale/reordered/duplicate replies for both chevron
// menus and A -> B -> A completions.
#[test]
fn async_request_ids_reject_stale_reordered_and_duplicate_replies() {
    let mut bar = local_bar();
    let area = Rect::new(0.0, 0.0, 640.0, HEIGHT);
    let layout = bar.layout_with(area, approx_measure);
    let ch0 = layout.chevron_rect(0).unwrap();

    // Open chevron 0 (req1), close it, reopen chevron 0 (req2).
    let req1 = match bar.press(&layout, ch0.cx(), ch0.cy()) {
        Outcome::Event(Event::ChevronOpened(k, r)) => {
            assert_eq!(k, "C:\\");
            r
        }
        other => panic!("expected ChevronOpened, got {other:?}"),
    };
    assert_eq!(bar.pending_menu_request(), Some(req1));
    assert!(bar.close_popup());
    let req2 = match bar.press(&layout, ch0.cx(), ch0.cy()) {
        Outcome::Event(Event::ChevronOpened(_, r)) => r,
        other => panic!("expected ChevronOpened, got {other:?}"),
    };
    assert_ne!(req1, req2);

    // Second request succeeds first.
    assert!(bar.set_menu_items(&layout, req2, vec![Item::new("Users".into(), "Users")]));
    assert!(!bar.is_menu_pending());
    assert!(bar.pending_menu_request().is_none());

    // First request arrives late and fails -> MUST be rejected and NOT overwrite the good menu.
    assert!(!bar.set_menu_failed(&layout, req1, "timed out"));
    // Duplicate reply for req2 after pending became false -> MUST also be rejected.
    assert!(!bar.set_menu_failed(&layout, req2, "duplicate error"));
    assert!(!bar.set_menu_items(&layout, req2, vec![Item::new("Other".into(), "Other")]));

    // Verify the good menu item ("Users") is still intact and activatable.
    let plain = Mods::default();
    assert_eq!(
        bar.key(&layout, &KeyName::Down, plain, None, false),
        Outcome::Redraw
    );
    assert_eq!(
        bar.key(&layout, &KeyName::Enter, plain, None, false),
        Outcome::Event(Event::MenuItemChosen("C:\\".into(), "Users".into()))
    );

    // Completions A -> B -> A: late reply for first A must be rejected.
    bar.begin_edit_with("A");
    let c_req1 = bar.completion_request().unwrap();
    bar.key(&layout, &KeyName::End, plain, None, false);
    bar.key(&layout, &KeyName::Backspace, plain, None, false);
    bar.key(&layout, &KeyName::Char('B'), plain, Some("B"), false);
    let c_req2 = bar.completion_request().unwrap();
    bar.key(&layout, &KeyName::Backspace, plain, None, false);
    bar.key(&layout, &KeyName::Char('A'), plain, Some("A"), false);
    let c_req3 = bar.completion_request().unwrap();
    assert_ne!(c_req1, c_req2);
    assert_ne!(c_req2, c_req3);
    assert_ne!(c_req1, c_req3);
    assert_eq!(bar.text(), "A");

    // Late reply for c_req1 (same text "A", old generation) MUST be rejected.
    assert!(!bar.set_completions(c_req1, vec![Completion::new("A_old")]));
    assert!(bar.completions().is_empty());

    // Fresh reply for c_req3 succeeds; duplicate reply for c_req3 is rejected.
    assert!(bar.set_completions(c_req3, vec![Completion::new("A_fresh")]));
    assert_eq!(bar.completions()[0].label, "A_fresh");
    assert!(!bar.set_completions(c_req3, vec![Completion::new("A_dup")]));
    assert_eq!(bar.completions()[0].label, "A_fresh");
}

// M3: Repeated begin_edit while already editing preserves the draft and selects all;
// begin_edit_with replaces the draft.
#[test]
fn repeated_begin_edit_selects_draft_without_replacing_it() {
    let mut bar = local_bar();
    let area = Rect::new(0.0, 0.0, 640.0, HEIGHT);
    let layout = bar.layout_with(area, approx_measure);
    let plain = Mods::default();

    assert_eq!(bar.begin_edit(), Outcome::Event(Event::EditBegan));
    assert_eq!(bar.text(), "C:\\Users\\kaan\\Projects\\mdfile");
    bar.key(
        &layout,
        &KeyName::Char('D'),
        plain,
        Some("D:\\draft"),
        false,
    );
    assert_eq!(bar.text(), "D:\\draft");
    assert!(!bar.field().has_selection());

    // Repeated Ctrl+L (begin_edit) preserves "D:\draft" and selects it whole.
    assert_eq!(bar.begin_edit(), Outcome::Redraw);
    assert_eq!(bar.text(), "D:\\draft");
    assert!(bar.field().has_selection());
    assert_eq!(bar.field().selected_text(), "D:\\draft");

    // begin_edit_with explicitly replaces the draft.
    assert_eq!(bar.begin_edit_with("E:\\other"), Outcome::Redraw);
    assert_eq!(bar.text(), "E:\\other");
    assert_eq!(bar.field().selected_text(), "E:\\other");
}

// M4: Focus & popup reconciliation across resize/collapse and switching between open chevrons.
#[test]
fn focus_and_popups_reconcile_on_collapse_and_chevron_switch_updates_focus() {
    let mut bar = local_bar();
    let wide = bar.layout_with(Rect::new(0.0, 0.0, 680.0, HEIGHT), approx_measure);
    let narrow = bar.layout_with(Rect::new(0.0, 0.0, 240.0, HEIGHT), approx_measure);
    assert!(
        narrow.hidden_segments().contains(&2),
        "segment 2 must collapse"
    );
    let plain = Mods::default();

    // 1. Focus segment 2 in wide layout, then resize to narrow: pressing Enter reconciles focus
    //    to Overflow and opens the overflow menu instead of activating hidden segment 2.
    bar.set_focused_item(Some(FocusTarget::Segment(2)));
    assert_eq!(
        bar.key(&narrow, &KeyName::Enter, plain, None, false),
        Outcome::Event(Event::OverflowOpened)
    );
    assert_eq!(bar.focused_item(), Some(FocusTarget::Overflow));
    assert!(bar.close_popup());

    // 2. Open chevron 2 in wide layout, then resize to narrow: reconcile closes the vanished
    //    chevron menu and late async items for req are rejected.
    let ch2 = wide.chevron_rect(2).unwrap();
    let req2 = match bar.press(&wide, ch2.cx(), ch2.cy()) {
        Outcome::Event(Event::ChevronOpened(_, r)) => r,
        other => panic!("expected ChevronOpened, got {other:?}"),
    };
    assert!(bar.is_menu_pending());
    assert!(bar.reconcile(&narrow));
    assert!(!bar.is_popup_open());
    assert!(!bar.set_menu_items(&narrow, req2, vec![Item::new("x".into(), "x")]));

    // 3. Switching directly from open chevron 0 to chevron 1 updates focused_item to Segment(1).
    let ch0 = wide.chevron_rect(0).unwrap();
    let ch1 = wide.chevron_rect(1).unwrap();
    assert!(matches!(
        bar.press(&wide, ch0.cx(), ch0.cy()),
        Outcome::Event(Event::ChevronOpened(_, _))
    ));
    assert_eq!(bar.focused_item(), Some(FocusTarget::Segment(0)));
    assert!(matches!(
        bar.press(&wide, ch1.cx(), ch1.cy()),
        Outcome::Event(Event::ChevronOpened(_, _))
    ));
    assert_eq!(bar.focused_item(), Some(FocusTarget::Segment(1)));
    assert_eq!(bar.open_chevron_index(), Some(1));
}

// M6: Open FieldInput context menu gets first refusal on wheel, release, secondary press outside,
// and ordinary edit_key terminates active drags even when clipboard=false.
#[test]
fn field_input_menu_gets_first_refusal_and_edit_key_terminates_drag() {
    let mut gfx = Gfx::new();
    let mut bar = local_bar();
    let area = Rect::new(0.0, 0.0, 500.0, HEIGHT);
    let now = Instant::now();

    bar.begin_edit();
    let layout = bar.layout_with(area, approx_measure);
    let inside = (layout.field_rect().x + 20.0, layout.field_rect().cy());
    let outside = (
        layout.field_rect().right() + 40.0,
        layout.field_rect().bottom() + 40.0,
    );

    // Open FieldInput edit menu via secondary press on field.
    assert_eq!(
        bar.edit_secondary_press(&layout, &mut gfx, 1.0, inside, now),
        Outcome::Redraw
    );
    assert!(bar.field_input().menu_open());
    assert!(bar.is_popup_open());

    // Place the edit menu so its rect is known.
    place_popup_for_test(&mut bar, &layout, Rect::new(0.0, 0.0, 600.0, 300.0));

    // Wheel is routed to FieldInput (consumed as Taken/Redraw, never Unused).
    assert!(bar.wheel(&layout, inside.0, inside.1, 0.0, -48.0).taken());

    // edit_release is consumed while edit menu is open (Taken, never Unused).
    assert_eq!(
        bar.edit_release(&layout, &mut gfx, 1.0, inside, now),
        Outcome::Taken
    );
    assert!(bar.field_input().menu_open());

    // Secondary press outside closes the open edit menu (Redraw).
    assert_eq!(
        bar.edit_secondary_press(&layout, &mut gfx, 1.0, outside, now),
        Outcome::Redraw
    );
    assert!(!bar.field_input().menu_open());

    // Start a drag on the field, then type a key with clipboard=false -> drag terminates cleanly.
    assert_eq!(
        bar.edit_press(&layout, &mut gfx, 1.0, inside, Mods::default(), now),
        Outcome::Redraw
    );
    assert!(bar.field_input().is_dragging());
    let ko = bar.edit_key(
        &layout,
        &mut gfx,
        1.0,
        &KeyName::Char('a'),
        Mods::default(),
        Some("a"),
        false,
    );
    assert!(matches!(ko, Outcome::Event(Event::TextChanged(_))));
    assert!(!bar.field_input().is_dragging());
}

// M7: Dedicated Menu key entry points for Star (menu_key) and edit field (edit_menu_key).
#[test]
fn menu_key_requests_star_menu_and_edit_menu_key_opens_field_context_menu() {
    let mut gfx = Gfx::new();
    let mut bar = remote_bar();
    let area = Rect::new(0.0, 0.0, 600.0, HEIGHT);
    let layout = bar.layout_with(area, approx_measure);
    let plain = Mods::default();

    // Focused on Star: Menu key emits StarMenuRequested, ignores repeat and Ctrl.
    bar.set_focused_item(Some(FocusTarget::Star));
    assert_eq!(
        bar.menu_key(&layout, plain, true),
        Outcome::Unused,
        "repeat Menu key must be ignored"
    );
    assert_eq!(
        bar.menu_key(
            &layout,
            Mods {
                ctrl: true,
                ..plain
            },
            false
        ),
        Outcome::Unused
    );
    assert_eq!(
        bar.menu_key(&layout, plain, false),
        Outcome::Event(Event::StarMenuRequested)
    );

    // In edit mode: edit_menu_key closes any completion popup and opens FieldInput context menu.
    bar.begin_edit_with("sftp://prod/");
    let edit_layout = bar.layout_with(area, approx_measure);
    let req = bar.completion_request().unwrap();
    assert!(bar.set_completions(req, vec![Completion::new("sftp://prod/srv")]));
    assert!(bar.is_completion_open());

    assert_eq!(
        bar.edit_menu_key(&edit_layout, &mut gfx, 1.0, plain, false),
        Outcome::Redraw
    );
    assert!(
        !bar.is_completion_open(),
        "completion popup closes for edit menu"
    );
    assert!(
        bar.field_input().menu_open(),
        "FieldInput context menu opens"
    );
}

#[test]
fn up_and_star_are_off_by_default_and_emit_expected_events_when_enabled() {
    let bare = local_bar();
    assert!(!bare.has_up());
    assert!(!bare.has_star());

    let mut bar = remote_bar();
    let area = Rect::new(0.0, 0.0, 640.0, HEIGHT);
    let layout = bar.layout_with(area, approx_measure);

    let up = layout.up_rect().unwrap();
    assert_eq!(bar.press(&layout, up.cx(), up.cy()), Outcome::Redraw);
    assert_eq!(
        bar.release(&layout, up.cx(), up.cy()),
        Outcome::Event(Event::UpPressed)
    );

    let star = layout.star_rect().unwrap();
    assert!(!bar.is_starred());
    assert_eq!(bar.press(&layout, star.cx(), star.cy()), Outcome::Redraw);
    assert_eq!(
        bar.release(&layout, star.cx(), star.cy()),
        Outcome::Event(Event::StarToggled)
    );
    assert!(bar.is_starred());

    // Right-click Star emits StarMenuRequested
    assert_eq!(
        bar.secondary_press(&layout, star.cx(), star.cy()),
        Outcome::Event(Event::StarMenuRequested)
    );

    // Shift+F10 on focused Star emits StarMenuRequested
    bar.set_focused_item(Some(FocusTarget::Star));
    let shift = Mods {
        shift: true,
        ..Default::default()
    };
    assert_eq!(
        bar.key(&layout, &KeyName::F(10), shift, None, false),
        Outcome::Event(Event::StarMenuRequested)
    );
}

#[test]
fn clicking_scroll_buttons_pans_the_breadcrumb_strip() {
    let mut bar = remote_bar();
    let area = Rect::new(0.0, 0.0, 220.0, HEIGHT);
    let l0 = bar.layout_with(area, approx_measure);
    let sl = l0.scroll_left_rect().expect("leading scroll button");
    let before = l0.scroll();

    assert_eq!(bar.press(&l0, sl.cx(), sl.cy()), Outcome::Redraw);
    assert_eq!(bar.release(&l0, sl.cx(), sl.cy()), Outcome::Redraw);
    let l1 = bar.layout_with(area, approx_measure);
    assert!(l1.scroll() < before, "clicking ScrollLeft must pan left");

    let sr = l1.scroll_right_rect().expect("trailing scroll button");
    let mid = l1.scroll();
    assert_eq!(bar.press(&l1, sr.cx(), sr.cy()), Outcome::Redraw);
    assert_eq!(bar.release(&l1, sr.cx(), sr.cy()), Outcome::Redraw);
    let l2 = bar.layout_with(area, approx_measure);
    assert!(l2.scroll() > mid, "clicking ScrollRight must pan right");
}

#[test]
fn keyboard_navigation_walks_segments_activates_and_opens_chevrons_and_overflow() {
    let mut bar = local_bar();
    let area = Rect::new(0.0, 0.0, 680.0, HEIGHT);
    let layout = bar.layout_with(area, approx_measure);
    let plain = Mods::default();
    let alt = Mods {
        alt: true,
        ..Default::default()
    };

    assert_eq!(
        bar.key(&layout, &KeyName::Right, plain, None, false),
        Outcome::Redraw
    );
    assert_eq!(bar.focused_item(), Some(FocusTarget::Segment(0)));
    assert_eq!(
        bar.key(&layout, &KeyName::Right, plain, None, false),
        Outcome::Redraw
    );
    assert_eq!(bar.focused_item(), Some(FocusTarget::Segment(1)));

    // Space activates focused segment
    assert_eq!(
        bar.key(&layout, &KeyName::Space, plain, None, false),
        Outcome::Event(Event::SegmentActivated("C:\\Users".into()))
    );

    // Alt+Down opens focused segment's chevron menu
    assert!(matches!(
        bar.key(&layout, &KeyName::Down, alt, None, false),
        Outcome::Event(Event::ChevronOpened(ref k, _)) if k == "C:\\Users"
    ));
    assert_eq!(
        bar.key(&layout, &KeyName::Escape, plain, None, false),
        Outcome::Redraw
    );
    assert!(!bar.is_popup_open());

    // Overflow activation via keyboard
    let narrow = bar.layout_with(Rect::new(0.0, 0.0, 240.0, HEIGHT), approx_measure);
    bar.set_focused_item(Some(FocusTarget::Overflow));
    assert_eq!(
        bar.key(&narrow, &KeyName::Enter, plain, None, false),
        Outcome::Event(Event::OverflowOpened)
    );
    assert_eq!(
        bar.key(&narrow, &KeyName::Down, plain, None, false),
        Outcome::Redraw
    );
    assert!(matches!(
        bar.key(&narrow, &KeyName::Enter, plain, None, false),
        Outcome::Event(Event::SegmentActivated(_))
    ));
}

#[test]
fn generic_non_filesystem_keys_and_local_path_helpers_work() {
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct S3Key {
        bucket: &'static str,
        prefix: &'static str,
    }

    let mut bar: PathBar<S3Key, u32> = PathBar::new()
        .with_segments([
            Segment::new(
                "s3://assets",
                S3Key {
                    bucket: "assets",
                    prefix: "",
                },
            ),
            Segment::new(
                "icons",
                S3Key {
                    bucket: "assets",
                    prefix: "icons/",
                },
            ),
        ])
        .with_separator(Separator::Slash);
    let layout = bar.layout_with(Rect::new(0.0, 0.0, 400.0, HEIGHT), approx_measure);
    let r1 = layout.segment_rect(1).unwrap();
    bar.press(&layout, r1.cx(), r1.cy());
    assert_eq!(
        bar.release(&layout, r1.cx(), r1.cy()),
        Outcome::Event(Event::SegmentActivated(S3Key {
            bucket: "assets",
            prefix: "icons/"
        }))
    );

    #[cfg(windows)]
    {
        let p = std::path::Path::new(r"\\?\C:\Users\kaan\Projects");
        let segs = segments_from_path(p);
        let labels: Vec<&str> = segs.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, vec!["C:\\", "Users", "kaan", "Projects"]);
        assert_eq!(edit_text_from_path(p), r"C:\Users\kaan\Projects");
    }
    #[cfg(not(windows))]
    {
        let p = std::path::Path::new("/usr/local/bin");
        let segs = segments_from_path(p);
        let labels: Vec<&str> = segs.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, vec!["/", "usr", "local", "bin"]);
        assert_eq!(edit_text_from_path(p), "/usr/local/bin");
    }
}

// Round 2 H1: Direct mutation through field_mut() cannot smuggle stale completions;
// set_field_text() invalidates completions and allocates a fresh RequestId.
#[test]
fn direct_field_mut_cannot_smuggle_stale_completions_and_set_field_text_invalidates_cleanly() {
    let mut bar = local_bar();
    bar.begin_edit_with("C:\\Pr");
    let req = bar.completion_request().expect("req for C:\\Pr");

    // Direct mutation behind PathBar's back: reply for old query must be rejected.
    bar.field_mut().set_text("C:\\Private");
    assert!(
        !bar.set_completions(req, vec![Completion::new("C:\\Projects")]),
        "set_completions must reject reply whose recorded query != current field text"
    );
    assert!(bar.completions().is_empty());

    // Supported API: set_field_text invalidates, emits TextChanged, and allocates a fresh request.
    assert_eq!(
        bar.set_field_text("C:\\Private"),
        Outcome::Event(Event::TextChanged("C:\\Private".into()))
    );
    let req2 = bar.completion_request().expect("fresh req2");
    assert_ne!(req, req2);
    assert!(bar.set_completions(req2, vec![Completion::new("C:\\Private\\Docs")]));
    assert_eq!(bar.completions()[0].label, "C:\\Private\\Docs");
}

// Round 2 H2 + M3: Scroll mode reconciles focus after manual panning so Enter never activates
// an invisible segment, and ScrollLeft/ScrollRight buttons are keyboard-reachable.
#[test]
fn scroll_mode_reconciles_panned_out_focus_and_supports_keyboard_scroll_buttons() {
    let mut bar = remote_bar();
    let area = Rect::new(0.0, 0.0, 220.0, HEIGHT);
    let l_end = bar.layout_with(area, approx_measure);
    let plain = Mods::default();

    // Focus the last segment (index 4), then pan all the way left until segment 4 is invisible.
    bar.set_focused_item(Some(FocusTarget::Segment(4)));
    let view = l_end.scroll_view_rect();
    bar.wheel(&l_end, view.cx(), view.cy(), 0.0, 5000.0);
    let l_start = bar.layout_with(area, approx_measure);
    assert!(
        l_start.segment_rect(4).is_none(),
        "segment 4 must be scrolled out"
    );

    // Enter must activate the reconciled visible segment, NEVER the invisible segment 4.
    let activated = bar.key(&l_start, &KeyName::Enter, plain, None, false);
    match activated {
        Outcome::Event(Event::SegmentActivated(k)) => {
            assert_ne!(k, "sftp://prod/srv/www/releases/2026-04");
        }
        other => panic!("expected visible SegmentActivated, got {other:?}"),
    }
    assert!(matches!(
        bar.focused_item(),
        Some(FocusTarget::Segment(i)) if l_start.segment_rect(i).is_some()
    ));

    // ScrollRight is keyboard-reachable and Space pans right; reaching the right end reconciles
    // focus off the vanished ScrollRight button onto a visible segment.
    assert!(l_start.scroll_right_rect().is_some());
    bar.set_focused_item(Some(FocusTarget::ScrollRight));
    assert_eq!(
        bar.key(&l_start, &KeyName::Space, plain, None, false),
        Outcome::Redraw
    );
    let l_after = bar.layout_with(area, approx_measure);
    assert!(l_after.scroll() > l_start.scroll());

    // Pan all the way right so ScrollRight disappears; reconcile moves focus to a visible segment.
    bar.wheel(
        &l_after,
        l_after.scroll_view_rect().cx(),
        l_after.scroll_view_rect().cy(),
        0.0,
        -5000.0,
    );
    let l_right_end = bar.layout_with(area, approx_measure);
    assert!(l_right_end.scroll_right_rect().is_none());
    assert!(bar.reconcile(&l_right_end));
    assert!(matches!(
        bar.focused_item(),
        Some(FocusTarget::Segment(i)) if l_right_end.segment_rect(i).is_some()
    ));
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
    // Release outside the pressed row -> does not emit MenuItemChosen.
    assert_eq!(bar.release(&layout, 600.0, 300.0), Outcome::Redraw);
    assert!(bar.is_popup_open());
    // Press + release on row 0 -> activates.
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

    // Extra row click (only extra row present so row 0 is Extra).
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

    // Delayed reply arrives while edit menu is open: accepted and stored, but completion popup stays closed.
    assert!(bar.set_completions(delayed_req, vec![Completion::new("C:\\Users")]));
    assert_eq!(bar.completions().len(), 1);
    assert!(
        !bar.is_completion_open(),
        "completion popup must NOT open underneath an active edit context menu"
    );

    // Close the edit menu with Escape -> stored fresh completions reopen automatically!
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

    // Resize so segment 2 collapses; caller uses layout_with + draw WITHOUT calling reconcile().
    let narrow = bar.layout_with(Rect::new(0.0, 0.0, 240.0, HEIGHT), approx_measure);
    assert!(narrow.hidden_segments().contains(&2));
    place_popup_for_test(&mut bar, &narrow, Rect::new(0.0, 0.0, 400.0, 200.0));

    // Async reply arrives against `narrow`: set_menu_items reconciles first, closes the vanished
    // popup, and returns false. Widening later must NOT resurrect the old menu.
    assert!(!bar.set_menu_items(&narrow, req, vec![Item::new("sub".into(), "sub")]));
    assert!(!bar.is_popup_open());
    let wide_again = bar.layout_with_mut(Rect::new(0.0, 0.0, 680.0, HEIGHT), approx_measure);
    assert!(!bar.is_popup_open());
    assert!(wide_again.chevron_rect(2).is_some());
}

// Round 3 M2: Star and Up activation with an open chevron menu OR open FieldInput edit menu
// follows identical popup precedence (dismiss popup, do not toggle Star or emit UpPressed)
// across pointer and keyboard routes (a11y route tested alongside in draw_tests).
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

    // 1. Open chevron menu + pointer click on Star -> dismisses menu, does NOT toggle Star.
    assert!(matches!(
        bar.press(&layout, ch0.cx(), ch0.cy()),
        Outcome::Event(Event::ChevronOpened(_, _))
    ));
    assert_eq!(bar.press(&layout, star.cx(), star.cy()), Outcome::Redraw);
    assert!(!bar.is_popup_open());
    assert!(!bar.is_starred());

    // 2. Open chevron menu + pointer click on Up -> dismisses menu, does NOT emit UpPressed.
    assert!(matches!(
        bar.press(&layout, ch0.cx(), ch0.cy()),
        Outcome::Event(Event::ChevronOpened(_, _))
    ));
    assert_eq!(bar.press(&layout, up.cx(), up.cy()), Outcome::Redraw);
    assert!(!bar.is_popup_open());

    // 3. Open chevron menu + keyboard Enter -> does NOT toggle Star or emit UpPressed.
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

    // 4. Open FieldInput edit menu + pointer click on Star / Up -> dismisses edit menu only.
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

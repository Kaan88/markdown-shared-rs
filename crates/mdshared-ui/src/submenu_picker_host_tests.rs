//! Drives the hosted route with the host's reduced events, a painter and a manual clock.

use super::*;
use crate::anim::{Clock, ManualClock};
use crate::host::KeyPress;
use crate::menu::Item;
use crate::submenu::{DELAY, FolderPicker, FolderRow, MarkedNode};
use crate::textfield::Preedit;
use crate::theme::LIGHT;
use mdshared_text::Bitmap;
use std::time::Duration;

const AREA: Rect = Rect::new(0.0, 0.0, 720.0, 310.0);
const DWELL: &str = "picker.dwell";
const FIELD: &str = "picker.field";

struct Test {
    c: Cascade<usize>,
    input: FolderPickerInput,
    gfx: Gfx,
    clock: ManualClock,
}

impl Test {
    fn new() -> Self {
        Self::with_last_row(Item::new(91, "Another command").into())
    }

    fn with_last_row(last: MarkedNode<usize>) -> Self {
        let rows = [
            FolderRow::new(1, "Alpha", 0),
            FolderRow::new(2, "Child", 1),
            FolderRow::new(3, "Beta", 0),
            FolderRow::new(4, "Other 🪻", 0),
        ]
        .into_iter()
        .chain((5..40).map(|i| FolderRow::new(i, format!("Archive {i}"), 0)));
        let picker = FolderPicker::new(rows, None, "Find a folder");
        let mut t = Self {
            c: Cascade::new_marked(
                vec![
                    MarkedNode::folder_picker(Item::new(90, "Move to folder"), picker),
                    last,
                ],
                Rect::new(30.0, 30.0, 0.0, 0.0),
            ),
            input: FolderPickerInput::new(
                FieldInput::new()
                    .undo_rows(true)
                    .timer_name(FIELD)
                    .timing(Duration::from_millis(400), (3.0, 3.0)),
                DWELL,
            ),
            gfx: Gfx::new(),
            clock: ManualClock::new(),
        };
        t.draw();
        t
    }

    fn event(&mut self, event: Event) -> Outcome<usize> {
        self.input.route(
            &mut self.c,
            &mut InputFrame {
                gfx: &mut self.gfx,
                now: self.clock.now(),
                scale: 1.0,
                mods: Mods::default(),
            },
            &event,
        )
    }

    fn draw(&mut self) {
        let mut bmp = Bitmap::new(AREA.w as u32, AREA.h as u32);
        let mut p = Painter::new(&mut bmp, &mut self.gfx, 1.0);
        self.c.draw_in(&mut p, &LIGHT, AREA);
        self.input.draw_edit_menu(&mut p, &LIGHT, AREA);
    }

    fn row(&self, level: usize, index: usize) -> Rect {
        self.c.menu(level).unwrap().row_rect(index)
    }

    fn key(&mut self, key: KeyName) -> Outcome<usize> {
        self.key_event(Some(key), None, false)
    }

    fn key_event(
        &mut self,
        name: Option<KeyName>,
        text: Option<&str>,
        repeat: bool,
    ) -> Outcome<usize> {
        self.event(Event::Key(KeyPress {
            name,
            mods: Mods::default(),
            text: text.map(str::to_owned),
            repeat,
        }))
    }

    fn press(&mut self, r: Rect, button: Button) -> Outcome<usize> {
        self.event(Event::Press {
            x: r.cx(),
            y: r.cy(),
            button,
            clicks: 1,
        })
    }

    fn release(&mut self, r: Rect) -> Outcome<usize> {
        self.event(Event::Release {
            x: r.cx(),
            y: r.cy(),
            button: Button::Left,
        })
    }

    fn point(&mut self, r: Rect) -> Outcome<usize> {
        self.event(Event::PointerMove {
            x: r.cx(),
            y: r.cy(),
        })
    }

    fn open(&mut self) {
        self.key(KeyName::Down);
        assert_eq!(self.key(KeyName::Right), Outcome::Changed);
        assert_eq!(self.c.folder_picker_level(), Some(1));
    }

    fn query(&self) -> &str {
        self.c.menu(1).unwrap().query()
    }

    fn field(&mut self) -> &mut crate::textfield::TextField {
        self.c
            .menu_mut(1)
            .unwrap()
            .filter_field_mut()
            .unwrap()
            .field_mut()
    }
}

#[test]
fn a_press_opens_and_typing_before_draw_still_reaches_the_field_once() {
    let mut t = Test::new();
    let opener = t.row(0, 0);
    t.point(opener);
    assert!(t.c.deadline().is_some());
    assert_eq!(t.press(opener, Button::Left), Outcome::Changed);
    assert_eq!(t.c.focus(), 1);
    assert_eq!(t.release(opener), Outcome::Nothing);
    assert_eq!(
        t.key_event(Some(KeyName::Char('A')), Some("a"), false),
        Outcome::Changed
    );
    assert_eq!(t.query(), "a");
    assert_eq!(t.c.matches(1), 37);
    assert_eq!(t.key_event(None, Some("🪻"), false), Outcome::Changed);
    assert_eq!(t.query(), "a🪻");
    assert_eq!(t.c.matches(1), 0);
    assert_eq!(t.key(KeyName::Escape), Outcome::Changed);
    assert_eq!(t.key_event(None, Some("🪻"), false), Outcome::Changed);
    assert_eq!(t.c.matches(1), 1);
    assert_eq!(t.key(KeyName::Enter), Outcome::Chosen(4));
}

#[test]
fn a_single_click_chooses_on_release_after_the_same_row_and_part_were_pressed() {
    let mut t = Test::new();
    t.open();
    t.draw();
    let row = t.row(1, 0);
    assert_eq!(t.press(row, Button::Left), Outcome::Nothing);
    assert_eq!(t.release(row), Outcome::Chosen(1));
}

#[test]
fn a_keep_open_choice_leaves_hosted_input_available_for_the_same_cascade() {
    let mut t = Test::with_last_row(MarkedNode::new(
        Item::new(91, "Toggle option").multi_check(false),
    ));
    t.open();
    t.draw();
    let toggle = t.row(0, 1);
    assert_eq!(t.press(toggle, Button::Left), Outcome::Chosen(91));
    assert!(t.c.keeps_open());
    assert!(t.c.menu(0).unwrap().items[1].checked);
    assert_eq!(t.c.folder_picker_level(), None);

    assert_eq!(t.key(KeyName::Up), Outcome::Changed);
    assert_eq!(t.key(KeyName::Right), Outcome::Changed);
    assert_eq!(t.event(Event::Text("Beta".into())), Outcome::Changed);
    assert_eq!(t.key(KeyName::Enter), Outcome::Chosen(3));
    assert!(!t.c.keeps_open());
    assert_eq!(t.key(KeyName::Down), Outcome::Ignored);
}

#[test]
fn held_tab_leaves_focus_to_the_caller_once_with_or_without_an_opener_scope() {
    for opener in [None, Some(1)] {
        for shift in [false, true] {
            let mut t = Test::new();
            t.open();
            let mut focus = Focus::new();
            focus.begin_frame();
            for id in [1, 2, 3] {
                focus.add(id);
            }
            focus.end_frame();
            focus.focus(1);
            t.input.sync_focus(&t.c, &mut focus, 10, 11, opener);
            focus.end_frame();
            assert_eq!(focus.focused(), Some(if opener.is_some() { 11 } else { 1 }));

            let tab = |repeat| {
                Event::Key(KeyPress {
                    name: Some(KeyName::Tab),
                    mods: Mods {
                        shift,
                        ..Mods::default()
                    },
                    text: None,
                    repeat,
                })
            };
            assert_eq!(t.event(tab(false)), Outcome::Ignored);
            assert_eq!(t.event(tab(true)), Outcome::Nothing);
            t.c.close_after(0);
            t.input.sync_focus(&t.c, &mut focus, 10, 11, opener);
            assert!(focus.tab(shift));
            assert_eq!(focus.focused(), Some(if shift { 3 } else { 2 }));
            assert_eq!(t.event(tab(true)), Outcome::Nothing);
            assert_eq!(focus.focused(), Some(if shift { 3 } else { 2 }));
        }
    }
}

#[test]
fn the_same_input_routes_a_new_cascade_after_outside_dismissal() {
    let mut t = Test::new();
    t.open();
    t.draw();
    let outside = Rect::new(700.0, 300.0, 2.0, 2.0);
    assert_eq!(t.press(outside, Button::Left), Outcome::Outside);
    assert_eq!(t.key(KeyName::Down), Outcome::Ignored);

    t.c = Test::new().c;
    assert_eq!(t.key(KeyName::Down), Outcome::Changed);
    assert_eq!(t.key(KeyName::Right), Outcome::Changed);
    assert_eq!(t.c.folder_picker_level(), Some(1));
    assert_eq!(t.release(outside), Outcome::Nothing);
    assert_eq!(t.event(Event::Text("Beta".into())), Outcome::Changed);
    assert_eq!(t.key(KeyName::Enter), Outcome::Chosen(3));
}

#[test]
fn dwell_opens_with_the_field_owning_keys_and_the_returning_scope_is_a_single_tab_stop() {
    let mut t = Test::new();
    let mut focus = Focus::new();
    focus.begin_frame();
    focus.add(8);
    focus.add(9);
    focus.end_frame();
    focus.focus(8);
    let opener = t.row(0, 0);
    t.point(opener);
    assert_eq!(t.c.deadline(), Some(t.clock.now() + DELAY));
    assert!(t.input.field.deadline().is_none());
    assert_eq!(t.input.dwell(&mut t.c, t.clock.now()), Outcome::Nothing);
    t.clock.advance(DELAY);
    assert_eq!(t.input.dwell(&mut t.c, t.clock.now()), Outcome::Changed);
    assert!(t.c.deadline().is_none());
    assert_eq!(t.c.focus(), 1);

    focus.begin_frame();
    focus.add(8);
    focus.add(9);
    t.input.sync_focus(&t.c, &mut focus, 10, 11, Some(9));
    focus.end_frame();
    assert_eq!(focus.scope(), Some(10));
    assert_eq!(focus.focused(), Some(11));
    focus.tab(false);
    focus.tab(true);
    assert_eq!(focus.focused(), Some(11));
    assert_eq!(
        t.key_event(Some(KeyName::Char('B')), Some("B"), false),
        Outcome::Changed
    );
    assert_eq!(t.query(), "B");
    t.key(KeyName::Escape);
    t.key(KeyName::Escape);
    t.input.sync_focus(&t.c, &mut focus, 10, 11, Some(9));
    assert_eq!(focus.scope(), None);
    assert_eq!(focus.focused(), Some(9));
    assert_eq!(t.c.focus(), 0);
    assert!(t.input.field.deadline().is_none());
}

#[test]
fn without_an_opener_focus_id_the_outer_scope_stays_and_waiting_hover_cannot_steal_keys() {
    let mut t = Test::new();
    let mut focus = Focus::new();
    focus.push_scope_on(8, 9);
    focus.begin_frame();
    focus.add_in(8, 9);
    focus.end_frame();
    t.open();
    t.draw();
    t.input.sync_focus(&t.c, &mut focus, 10, 11, None);
    assert_eq!(focus.scope(), Some(8));
    let other = t.row(0, 1);
    t.point(other);
    assert!(t.c.deadline().is_some());
    assert_eq!(
        t.key_event(Some(KeyName::Char('B')), Some("B"), false),
        Outcome::Changed
    );
    assert!(t.c.deadline().is_none());
    assert_eq!(t.query(), "B");
    t.key(KeyName::Escape);
    t.key(KeyName::Escape);
    t.input.sync_focus(&t.c, &mut focus, 10, 11, None);
    assert_eq!(focus.scope(), Some(8));
    assert_eq!(focus.focused(), Some(9));
    assert_eq!(t.c.focus(), 0);
}

#[test]
fn the_edit_menu_has_first_refusal_on_escape_and_captures_the_click_behind_it() {
    let mut t = Test::new();
    t.open();
    t.event(Event::Text("Alpha".into()));
    t.draw();
    let field = t.c.menu(1).unwrap().filter_rect();
    assert_eq!(t.press(field, Button::Right), Outcome::Changed);
    assert!(t.input.field.edit_menu().is_some());
    t.draw();
    assert!(t.input.field.edit_menu_bounds().is_some());
    assert_eq!(t.key(KeyName::Escape), Outcome::Changed);
    assert!(!t.input.field.menu_open());
    assert_eq!(t.query(), "Alpha");
    t.event(Event::MenuKey {
        mods: Mods::default(),
        repeat: false,
    });
    assert!(t.input.field.menu_open());
    t.draw();
    let outside = Rect::new(700.0, 300.0, 2.0, 2.0);
    assert_eq!(t.press(outside, Button::Left), Outcome::Changed);
    assert_eq!(t.c.folder_picker_level(), Some(1));
    assert_eq!(t.query(), "Alpha");
    assert!(!t.input.field.menu_open());
}

#[test]
fn composition_keys_leave_results_alone_and_the_commit_replaces_the_selection_once() {
    let mut t = Test::new();
    t.open();
    t.event(Event::Text("Alpha".into()));
    t.field().select_all();
    let pre = Preedit::new("temporary".into(), Some((0, 0)));
    assert_eq!(t.event(Event::Preedit(pre.clone())), Outcome::Changed);
    t.draw();
    assert!(t.c.menus[1].picker.as_ref().unwrap().caret.is_some());
    for key in [KeyName::Down, KeyName::Enter, KeyName::Escape] {
        assert_eq!(t.key(key), Outcome::Nothing);
    }
    assert_eq!(t.query(), "Alpha");
    assert_eq!(t.c.matches(1), 1);
    assert_eq!(t.event(Event::ImeDisabled), Outcome::Changed);
    assert!(t.field().preedit().is_none());
    assert_eq!(t.event(Event::Preedit(pre)), Outcome::Changed);
    assert_eq!(t.event(Event::Text("Beta".into())), Outcome::Changed);
    assert_eq!(t.query(), "Beta");
    assert!(t.field().preedit().is_none());
    assert_eq!(t.key(KeyName::Enter), Outcome::Chosen(3));
}

#[test]
fn held_escape_can_neither_clear_another_query_nor_close_the_parent() {
    let mut t = Test::new();
    t.open();
    t.event(Event::Text(" ".into()));
    assert_eq!(t.key(KeyName::Escape), Outcome::Changed);
    assert_eq!(
        t.key_event(Some(KeyName::Escape), None, true),
        Outcome::Nothing
    );
    assert_eq!(t.c.folder_picker_level(), Some(1));
    assert_eq!(t.key(KeyName::Escape), Outcome::Changed);
    assert_eq!(t.c.folder_picker_level(), None);
    assert_eq!(t.c.menu(0).unwrap().hover, Some(0));
    assert_eq!(
        t.key_event(Some(KeyName::Escape), None, true),
        Outcome::Nothing
    );
    assert_eq!(t.key(KeyName::Escape), Outcome::Close);
}

#[test]
fn field_drag_and_its_deadline_stay_with_the_field_when_the_pointer_moves_over_results() {
    let mut t = Test::new();
    t.open();
    t.event(Event::Text("long query ".repeat(80)));
    t.draw();
    let rect = t.c.menu(1).unwrap().filter_rect();
    let field_text =
        t.c.menu_mut(1)
            .unwrap()
            .filter_field_mut()
            .unwrap()
            .text_rect(rect);
    t.press(field_text, Button::Left);
    assert!(t.input.field.is_dragging());
    let beyond = Rect::new(rect.x - 60.0, t.row(1, 0).cy(), 2.0, 2.0);
    t.point(beyond);
    assert!(t.input.field.is_dragging());
    assert!(t.field().has_selection());
    let due = t
        .input
        .field
        .deadline()
        .expect("a field drag beyond a long line");
    assert!(t.c.deadline().is_none());
    t.clock.advance(due - t.clock.now());
    assert!(!matches!(
        t.input
            .field_timer(&mut t.c, &mut t.gfx, FIELD, t.clock.now(), 1.0),
        Outcome::Ignored
    ));
    assert!(!matches!(
        t.release(beyond),
        Outcome::Chosen(_) | Outcome::Outside
    ));
    assert!(!t.input.field.is_dragging());
    assert!(t.input.field.deadline().is_none());
    assert!(t.c.deadline().is_none());
}

#[test]
fn the_clear_button_owns_its_press_and_refilters_on_its_release() {
    let mut t = Test::new();
    t.open();
    t.event(Event::Text("Beta".into()));
    t.draw();
    let rect = t.c.menu(1).unwrap().filter_rect();
    let clear =
        t.c.menu_mut(1)
            .unwrap()
            .filter_field_mut()
            .unwrap()
            .clear_rect(rect)
            .unwrap();
    t.press(clear, Button::Left);
    assert_eq!(t.query(), "Beta");
    assert_eq!(t.release(clear), Outcome::Changed);
    assert_eq!(t.query(), "");
    assert_eq!(t.c.matches(1), 39);
}

#[test]
fn refilter_fold_resize_and_replacement_all_invalidate_a_held_result_press() {
    for cause in 0..4 {
        let mut t = Test::new();
        t.open();
        t.draw();
        let row = t.row(1, 1);
        t.press(row, Button::Left);
        assert!(t.input.row_press.is_some());
        match cause {
            0 => {
                t.event(Event::Text("Beta".into()));
            }
            1 => {
                t.key(KeyName::Left);
            }
            2 => {
                t.event(Event::Resize {
                    w: AREA.w,
                    h: AREA.h,
                });
                assert_eq!(t.row(1, 1), Rect::default());
            }
            _ => {
                t.key(KeyName::Escape);
                let reopen = t.row(0, 0);
                t.press(reopen, Button::Left);
            }
        }
        t.draw();
        assert!(!matches!(t.release(row), Outcome::Chosen(_)));
    }
}

#[test]
fn a_committed_edit_invalidates_a_press_even_if_the_same_row_stays_under_it() {
    let mut t = Test::new();
    t.open();
    t.event(Event::Text("Alpha".into()));
    t.draw();
    let row = t.row(1, 0);
    t.press(row, Button::Left);
    assert_eq!(t.event(Event::Text(" ".into())), Outcome::Changed);
    t.draw();
    assert_eq!(t.query(), "Alpha ");
    assert_eq!(t.row(1, 0), row);
    assert_eq!(t.release(row), Outcome::Nothing);
    assert_eq!(t.key(KeyName::Enter), Outcome::Chosen(1));
}

#[test]
fn a_dismiss_press_consumes_its_paired_release_and_focus_loss_cancels_preedit_and_capture() {
    let mut t = Test::new();
    t.open();
    t.draw();
    let outside = Rect::new(700.0, 300.0, 2.0, 2.0);
    assert_eq!(t.press(outside, Button::Left), Outcome::Outside);
    assert!(t.input.take_dismiss_release(&Event::Release {
        x: outside.cx(),
        y: outside.cy(),
        button: Button::Left,
    }));
    assert!(!t.input.take_dismiss_release(&Event::Release {
        x: outside.cx(),
        y: outside.cy(),
        button: Button::Left,
    }));

    let mut t = Test::new();
    t.open();
    t.draw();
    let row = t.row(1, 0);
    t.press(row, Button::Left);
    t.event(Event::PressLost {
        button: Button::Left,
    });
    assert_eq!(t.release(row), Outcome::Nothing);
    t.event(Event::Preedit(Preedit::new("temporary".into(), None)));
    assert!(t.field().preedit().is_some());
    assert_eq!(t.event(Event::Focus(false)), Outcome::Close);
    assert!(t.field().preedit().is_none());
    assert!(t.input.field.deadline().is_none());
    assert!(t.c.deadline().is_none());
}

#[test]
fn wheel_uses_the_latest_logical_pointer_and_the_host_vertical_sign() {
    let mut t = Test::new();
    t.open();
    t.draw();
    t.point(t.row(1, 0));
    let wheel = |dy| Event::Wheel {
        dx: 0.0,
        dy,
        precise: true,
    };
    assert_eq!(t.event(wheel(-70.0)), Outcome::Changed);
    assert!(t.c.menu(1).unwrap().scroll() > 0.0);
    assert_eq!(t.event(wheel(70.0)), Outcome::Changed);
    assert_eq!(t.c.menu(1).unwrap().scroll(), 0.0);
    t.event(Event::PointerLeave);
    assert_eq!(t.event(wheel(-70.0)), Outcome::Ignored);
}

#[test]
fn the_scrollbar_in_hosted_folder_picker_drags_pages_and_cancels_without_choosing_a_folder() {
    let mut t = Test::new();
    t.open();
    t.draw();
    let (track, thumb) =
        t.c.menu(1)
            .unwrap()
            .scrollbar()
            .expect("picker has a scrollbar");
    // Pressing and releasing on the thumb must never choose a folder underneath.
    assert_eq!(t.press(thumb, Button::Left), Outcome::Changed);
    assert!(t.c.bar_held());
    let to = Rect::new(thumb.x, thumb.y + 60.0, thumb.w, thumb.h);
    assert_eq!(t.point(to), Outcome::Changed);
    let scrolled = t.c.menu(1).unwrap().scroll();
    assert!(scrolled > 0.0, "thumb drag scrolled the picker");
    assert_eq!(t.release(to), Outcome::Changed);
    assert!(!t.c.bar_held());
    // Pressing the track pages and repeats through the cascade's dwell timer.
    let below = Rect::new(track.x, track.bottom() - 3.0, track.w, 2.0);
    assert_eq!(t.press(below, Button::Left), Outcome::Changed);
    let paged = t.c.menu(1).unwrap().scroll();
    assert!(paged > scrolled);
    let due = t.c.deadline().expect("held track repeats");
    t.clock
        .advance(due.saturating_duration_since(t.clock.now()));
    assert_eq!(t.input.dwell(&mut t.c, t.clock.now()), Outcome::Changed);
    assert!(t.c.menu(1).unwrap().scroll() > paged);
    // PressLost cancels the hold.
    assert_eq!(
        t.event(Event::PressLost {
            button: Button::Left,
        }),
        Outcome::Changed
    );
    assert!(!t.c.bar_held());
    assert_eq!(t.c.deadline(), None);
    // Hovering the bar widens it and PointerLeave clears the hover without dropping a held thumb.
    let (_, thumb) = t.c.menu(1).unwrap().scrollbar().unwrap();
    assert_eq!(t.point(thumb), Outcome::Changed);
    assert_eq!(t.event(Event::PointerLeave), Outcome::Changed);
    // Dragging the thumb across the filter field does not pass moves or release to the field.
    assert_eq!(t.press(thumb, Button::Left), Outcome::Changed);
    let filter = t.c.menu(1).unwrap().filter_rect();
    let _ = t.point(filter);
    assert!(t.c.bar_held());
    assert_eq!(t.event(Event::PointerLeave), Outcome::Changed);
    assert!(t.c.bar_held(), "PointerLeave keeps a held thumb held");
    assert_eq!(t.release(filter), Outcome::Changed);
    assert!(!t.c.bar_held());
}

/// An open picker with its thumb pressed, and the thumb.
fn held_picker() -> (Test, Rect) {
    let mut t = Test::new();
    t.open();
    t.draw();
    let (_, thumb) = t.c.menu(1).unwrap().scrollbar().expect("it scrolls");
    assert_eq!(t.press(thumb, Button::Left), Outcome::Changed);
    (t, thumb)
}

#[test]
fn an_edit_menu_opened_during_a_bar_press_leaves_the_release_to_the_bar() {
    let (mut t, thumb) = held_picker();
    t.event(Event::MenuKey {
        mods: Mods::default(),
        repeat: false,
    });
    assert!(t.input.field.menu_open());
    t.draw();
    let to = Rect::new(thumb.x, thumb.y + 60.0, thumb.w, thumb.h);
    assert_eq!(t.point(to), Outcome::Changed);
    assert!(t.c.menu(1).unwrap().scroll() > 0.0);
    assert_eq!(t.release(to), Outcome::Changed);
    assert!(!t.c.bar_held() && t.input.field.menu_open());
}

#[test]
fn a_picker_dismissed_during_a_bar_press_still_uses_up_the_release_once() {
    let left = |r: Rect| Event::Release {
        x: r.cx(),
        y: r.cy(),
        button: Button::Left,
    };
    // By Escape, by Enter on the folder in view, and by a press of another button outside.
    for how in 0..3 {
        let (mut t, thumb) = held_picker();
        let far = Rect::new(700.0, 300.0, 2.0, 2.0);
        match how {
            0 => {
                assert_eq!(t.key(KeyName::Escape), Outcome::Changed);
                assert_eq!(
                    t.key_event(Some(KeyName::Escape), None, false),
                    Outcome::Close
                );
            }
            1 => assert!(matches!(t.key(KeyName::Enter), Outcome::Chosen(_))),
            _ => assert_eq!(t.press(far, Button::Right), Outcome::Outside),
        }
        assert!(t.input.take_dismiss_release(&left(thumb)), "way {how}");
        assert!(!t.input.take_dismiss_release(&left(thumb)), "way {how}");
        // Not after the window lost the press.
        let (mut t, thumb) = held_picker();
        t.press(far, Button::Right);
        assert!(!t.input.take_dismiss_release(&Event::Focus(false)));
        assert!(!t.input.take_dismiss_release(&left(thumb)));
    }
}

#[test]
fn a_cascade_that_replaces_one_during_a_bar_press_lights_no_row_until_the_release() {
    for dismissed in [false, true] {
        let (mut t, thumb) = held_picker();
        if dismissed {
            t.press(Rect::new(700.0, 300.0, 2.0, 2.0), Button::Right);
        }
        t.c = Test::new().c;
        let row = t.row(0, 1);
        assert_eq!(t.point(row), Outcome::Nothing, "dismissed {dismissed}");
        assert_eq!(t.c.menu(0).unwrap().hover, None);
        assert_ne!(t.release(thumb), Outcome::Ignored);
        assert_eq!(t.point(row), Outcome::Changed);
        assert_eq!(t.c.menu(0).unwrap().hover, Some(1));
    }
}

#[test]
fn a_press_in_the_filter_field_after_a_lost_release_is_the_fields() {
    let (mut t, thumb) = held_picker();
    let filter = t.c.menu(1).unwrap().filter_rect();
    let scrolled = t.c.menu(1).unwrap().scroll();
    t.press(filter, Button::Left);
    assert!(!t.c.bar_held());
    t.point(Rect::new(thumb.x, thumb.y + 60.0, thumb.w, thumb.h));
    assert_eq!(t.c.menu(1).unwrap().scroll(), scrolled);
    t.release(filter);
    assert!(!t.input.field.is_dragging(), "the field got its release");
}

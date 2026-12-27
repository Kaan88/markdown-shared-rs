//! Tests of the combo box's host routing ([`ComboBox::route`]) with synthetic events and a clock
//! moved by hand. None reads a font's widths: rows and the arrow are hit at their rectangles'
//! centres, the text at its left edge, and the outcomes are compared, not caret pixels.

use super::*;
use crate::anim::{Clock, ManualClock};
use crate::combo::{MAX_ROWS, draw_combo_menu};
use crate::gfx::Painter;
use crate::host::KeyPress;
use crate::textarea::history::UndoEvent;
use mdshared_text::Bitmap;

#[path = "combo_groups_host_tests.rs"]
mod grouped;

const FIELD: Rect = Rect::new(10.0, 10.0, 220.0, crate::combo::HEIGHT);
const WINDOW: Rect = Rect::new(0.0, 0.0, 400.0, 400.0);

fn langs() -> Vec<&'static str> {
    vec!["English", "German", "French", "Spanish", "Italian"]
}

struct Rig {
    combo: ComboBox,
    input: FieldInput,
    gfx: Gfx,
    clock: ManualClock,
    focused: bool,
}

impl Rig {
    fn new() -> Rig {
        Rig::with(ComboBox::new(langs()))
    }

    fn with(combo: ComboBox) -> Rig {
        Rig {
            combo,
            input: FieldInput::new(),
            gfx: Gfx::new(),
            clock: ManualClock::new(),
            focused: true,
        }
    }

    fn route_at(&mut self, field: Rect, managed: bool, event: Event) -> (InputOutcome, bool) {
        self.combo.route(
            &mut self.input,
            &mut self.gfx,
            field,
            1.0,
            managed,
            self.focused,
            Mods::default(),
            self.clock.now(),
            &event,
        )
    }

    fn route(&mut self, event: Event) -> (InputOutcome, bool) {
        self.route_at(FIELD, false, event)
    }

    fn send(&mut self, event: Event) -> InputOutcome {
        self.route(event).0
    }

    fn key_with(&mut self, name: KeyName, mods: Mods, repeat: bool) -> InputOutcome {
        self.send(Event::Key(KeyPress {
            name: Some(name),
            mods,
            text: None,
            repeat,
        }))
    }

    fn key(&mut self, name: KeyName) -> InputOutcome {
        self.key_with(name, Mods::default(), false)
    }

    fn typ(&mut self, text: &str) -> InputOutcome {
        let mut last = InputOutcome::Unused;
        for c in text.chars() {
            last = self.send(Event::Key(KeyPress {
                name: Some(KeyName::Char(c)),
                mods: Mods::default(),
                text: Some(c.to_string()),
                repeat: false,
            }));
        }
        last
    }

    fn place(&mut self) {
        let mut bmp = Bitmap::new(400, 400);
        let mut p = Painter::new(&mut bmp, &mut self.gfx, 1.0);
        draw_combo_menu(&mut p, &crate::theme::LIGHT, &mut self.combo, WINDOW);
    }

    fn row_at(&self, row: usize) -> (f32, f32) {
        let r = self.combo.menu().expect("open").row_rect(row);
        (r.cx(), r.cy())
    }

    fn arrow_at(&self) -> (f32, f32) {
        let r = self.combo.arrow_rect(FIELD);
        (r.cx(), r.cy())
    }

    fn text_at(&self) -> (f32, f32) {
        (self.combo.text_rect(FIELD).x + 1.0, FIELD.cy())
    }

    fn press(&mut self, (x, y): (f32, f32), button: Button) -> InputOutcome {
        self.send(Event::Press {
            x,
            y,
            button,
            clicks: 1,
        })
    }

    fn left(&mut self, at: (f32, f32)) -> InputOutcome {
        self.press(at, Button::Left)
    }

    fn release(&mut self, (x, y): (f32, f32)) -> InputOutcome {
        self.send(Event::Release {
            x,
            y,
            button: Button::Left,
        })
    }
}

fn alt() -> Mods {
    Mods {
        alt: true,
        ..Mods::default()
    }
}

#[test]
fn typing_filters_the_list_and_reports_the_edit() {
    let mut r = Rig::new();
    assert_eq!(r.typ("ger"), InputOutcome::Edited);
    assert!(r.combo.is_open());
    assert_eq!(r.combo.shown(), &[1]);
    assert_eq!(r.combo.text(), "ger");
}

#[test]
fn a_committed_input_method_text_edits_and_filters_when_the_host_manages_the_ime() {
    let mut r = Rig::new();
    let (o, _) = r.route_at(FIELD, true, Event::Text("fre".into()));
    assert_eq!(o, InputOutcome::Edited);
    assert_eq!(r.combo.text(), "fre");
    assert_eq!(r.combo.shown(), &[2]);
}

#[test]
fn down_then_enter_chooses_by_suggestion_index_and_a_second_enter_enters() {
    let mut r = Rig::new();
    r.typ("an");
    // German, Spanish and Italian contain it, in the given order.
    assert_eq!(r.combo.shown(), &[1, 3, 4]);
    assert_eq!(r.key(KeyName::Down), InputOutcome::Redraw);
    assert_eq!(r.key(KeyName::Down), InputOutcome::Redraw);
    // The second row of the filtered list is suggestion 3, not index 1.
    assert_eq!(r.key(KeyName::Enter), InputOutcome::Chosen(3));
    assert_eq!(r.combo.text(), "Spanish");
    assert!(!r.combo.is_open());
    assert_eq!(r.key(KeyName::Enter), InputOutcome::Entered);
}

#[test]
fn enter_with_the_list_open_and_nothing_lit_enters_the_typed_text_and_closes() {
    let mut r = Rig::new();
    r.typ("ger");
    assert!(r.combo.is_open());
    assert_eq!(r.key(KeyName::Enter), InputOutcome::Entered);
    assert!(!r.combo.is_open());
    assert_eq!(r.combo.text(), "ger");
}

#[test]
fn a_held_enter_does_not_repeat_and_a_held_down_moves_the_highlight() {
    let mut r = Rig::new();
    r.typ("e");
    assert_eq!(
        r.key_with(KeyName::Enter, Mods::default(), true),
        InputOutcome::Taken
    );
    assert!(r.combo.is_open(), "the repeat did nothing");
    assert_eq!(r.key(KeyName::Down), InputOutcome::Redraw);
    assert_eq!(
        r.key_with(KeyName::Down, Mods::default(), true),
        InputOutcome::Redraw
    );
    assert!(r.combo.highlighted().is_some());
    assert_eq!(
        r.key_with(KeyName::F(4), Mods::default(), true),
        InputOutcome::Taken
    );
    assert_eq!(r.key_with(KeyName::Down, alt(), true), InputOutcome::Taken);
}

#[test]
fn escape_closes_an_open_list_keeping_the_text_and_is_unused_when_closed() {
    let mut r = Rig::new();
    r.typ("ger");
    assert_eq!(r.key(KeyName::Escape), InputOutcome::Redraw);
    assert!(!r.combo.is_open());
    assert_eq!(r.combo.text(), "ger");
    assert_eq!(r.key(KeyName::Escape), InputOutcome::Unused);
}

#[test]
fn up_and_down_with_no_suggestions_are_unused() {
    let mut r = Rig::with(ComboBox::default());
    assert_eq!(r.key(KeyName::Down), InputOutcome::Unused);
    assert_eq!(r.key(KeyName::Up), InputOutcome::Unused);
}

#[test]
fn tab_with_the_list_open_is_unused_and_closes_it() {
    let mut r = Rig::new();
    r.typ("e");
    let (o, redraw) = r.route(Event::Key(KeyPress {
        name: Some(KeyName::Tab),
        mods: Mods::default(),
        text: None,
        repeat: false,
    }));
    assert_eq!(o, InputOutcome::Unused);
    assert!(redraw, "the list closed");
    assert!(!r.combo.is_open());
}

#[test]
fn the_arrow_opens_with_focus_when_unfocused_its_release_redraws_and_a_second_press_closes() {
    let mut r = Rig::new();
    r.focused = false;
    let arrow = r.arrow_at();
    assert_eq!(r.left(arrow), InputOutcome::Focus);
    assert!(r.combo.is_open());
    assert_eq!(r.release(arrow), InputOutcome::Redraw);
    r.focused = true;
    assert_eq!(r.left(arrow), InputOutcome::Redraw);
    assert!(!r.combo.is_open());
}

#[test]
fn a_click_on_a_row_chooses_that_suggestion() {
    let mut r = Rig::new();
    r.left(r.arrow_at());
    r.release(r.arrow_at());
    r.place();
    let row = r.row_at(2);
    assert_eq!(r.left(row), InputOutcome::Redraw);
    assert_eq!(r.release(row), InputOutcome::Chosen(2));
    assert_eq!(r.combo.text(), "French");
    assert!(!r.combo.is_open());
}

#[test]
fn a_left_press_outside_is_taken_when_the_list_is_open_and_unused_when_closed() {
    let mut r = Rig::new();
    let outside = (390.0, 390.0);
    assert_eq!(r.left(outside), InputOutcome::Unused);
    r.typ("e");
    assert_eq!(r.left(outside), InputOutcome::Redraw);
    assert!(!r.combo.is_open());
}

#[test]
fn a_left_press_on_the_text_keeps_the_list_open_and_places_the_caret() {
    let mut r = Rig::new();
    r.typ("ger");
    assert!(r.combo.is_open());
    let at = r.text_at();
    let o = r.left(at);
    assert!(
        matches!(o, InputOutcome::Focus | InputOutcome::Redraw),
        "{o:?}"
    );
    assert!(r.combo.is_open());
    assert_eq!(
        r.combo.field().caret(),
        (0, 0),
        "no selection, the caret at the start"
    );
}

#[test]
fn a_right_press_on_the_text_closes_the_list_and_opens_the_edit_menu() {
    let mut r = Rig::new();
    r.typ("ger");
    let at = r.text_at();
    r.press(at, Button::Right);
    assert!(!r.combo.is_open());
    assert!(r.input.menu_open());
}

#[test]
fn a_right_press_outside_closes_the_list_is_taken_and_opens_no_edit_menu() {
    let mut r = Rig::new();
    r.typ("ger");
    assert_eq!(r.press((390.0, 390.0), Button::Right), InputOutcome::Redraw);
    assert!(!r.combo.is_open());
    assert!(!r.input.menu_open());
    r.combo.set_text("");
    r.typ("e");
    assert!(r.combo.is_open());
    assert_eq!(
        r.press((390.0, 390.0), Button::Middle),
        InputOutcome::Redraw
    );
    assert!(!r.combo.is_open());
}

#[test]
fn the_menu_key_closes_the_list_for_the_edit_menu_which_then_takes_the_arrows() {
    let mut r = Rig::new();
    r.typ("e");
    r.send(Event::MenuKey {
        mods: Mods::default(),
        repeat: false,
    });
    assert!(!r.combo.is_open());
    assert!(r.input.menu_open());
    // The edit menu is on top: Down belongs to it and the list stays closed.
    assert!(r.key(KeyName::Down).taken());
    assert!(!r.combo.is_open());
    assert!(r.input.menu_open());
}

#[test]
fn shift_f10_closes_the_list_for_the_edit_menu() {
    let mut r = Rig::new();
    r.typ("e");
    r.key_with(
        KeyName::F(10),
        Mods {
            shift: true,
            ..Mods::default()
        },
        false,
    );
    assert!(!r.combo.is_open());
    assert!(r.input.menu_open());
}

#[test]
fn the_wheel_over_an_open_list_scrolls_it_towards_the_end() {
    let mut r = Rig::with(ComboBox::new((0..40).map(|i| format!("item {i}"))));
    r.key(KeyName::Down);
    r.place();
    assert!(r.combo.menu().unwrap().scrolls());
    let o = r.send(Event::Wheel {
        dx: 0.0,
        dy: -60.0,
        precise: false,
    });
    assert_eq!(o, InputOutcome::Redraw);
    assert!(r.combo.menu().unwrap().scroll() > 0.0);
    let o = r.send(Event::Wheel {
        dx: 0.0,
        dy: 60.0,
        precise: false,
    });
    assert_eq!(o, InputOutcome::Redraw, "and back towards the start");
    assert_eq!(r.combo.menu().unwrap().scroll(), 0.0);
    assert_eq!(
        r.send(Event::Wheel {
            dx: 0.0,
            dy: 60.0,
            precise: false
        }),
        InputOutcome::Taken,
        "at the start it only takes the wheel"
    );
}

#[test]
fn losing_the_keyboard_closes_the_list_and_a_lost_press_leaves_it_open() {
    let mut r = Rig::new();
    r.typ("e");
    let (o, redraw) = r.route(Event::Focus(false));
    assert_eq!((o, redraw), (InputOutcome::Unused, true));
    assert!(!r.combo.is_open());

    r.combo.set_text("");
    r.typ("e");
    r.place();
    let row = r.row_at(0);
    r.left(row);
    let (o, redraw) = r.route(Event::PressLost {
        button: Button::Left,
    });
    assert_eq!((o, redraw), (InputOutcome::Unused, true));
    assert!(r.combo.is_open(), "the list stays");
    // The press is gone: its release chooses nothing.
    assert_ne!(r.release(row).chosen(), Some(0));
    assert_eq!(r.combo.text(), "e");
}

#[test]
fn a_field_with_no_rectangle_still_edits_but_opens_no_list_and_finds_no_pointer() {
    let mut r = Rig::new();
    let none = Rect::default();
    let key = |c: char| {
        Event::Key(KeyPress {
            name: Some(KeyName::Char(c)),
            mods: Mods::default(),
            text: Some(c.to_string()),
            repeat: false,
        })
    };
    assert_eq!(r.route_at(none, false, key('g')).0, InputOutcome::Edited);
    assert_eq!(r.combo.text(), "g");
    assert!(!r.combo.is_open());
    assert_eq!(
        r.route_at(none, false, Event::PointerMove { x: 5.0, y: 5.0 })
            .0,
        InputOutcome::Unused
    );
    let press = Event::Press {
        x: 5.0,
        y: 5.0,
        button: Button::Left,
        clicks: 1,
    };
    assert_eq!(r.route_at(none, false, press).0, InputOutcome::Unused);
}

#[test]
fn only_the_inputs_own_timer_name_reaches_the_input() {
    let mut r = Rig::new();
    let area = r.combo.input_area(FIELD, 1.0);
    let other = r.input.fire_named(
        &mut r.combo.field,
        &mut r.gfx,
        area,
        "someone else's timer",
        r.clock.now(),
    );
    assert_eq!(r.combo.map_text(other, FIELD), InputOutcome::Unused);
    let own = r.input.timer();
    let fired = r
        .input
        .fire_named(&mut r.combo.field, &mut r.gfx, area, own, r.clock.now());
    assert!(r.combo.map_text(fired, FIELD).taken());
}

#[test]
fn every_outcome_says_whether_it_is_taken_and_whether_it_redraws() {
    use InputOutcome::*;
    for (o, taken, redraw) in [
        (Unused, false, false),
        (Taken, true, false),
        (Redraw, true, true),
        (Focus, true, true),
        (Edited, true, true),
        (Chosen(2), true, true),
        (Entered, true, true),
    ] {
        assert_eq!((o.taken(), o.redraw()), (taken, redraw), "{o:?}");
    }
    assert_eq!(Chosen(7).chosen(), Some(7));
    assert_eq!(Entered.chosen(), None);
}

#[test]
fn alt_down_opens_and_alt_down_again_chooses_the_lit_row() {
    let mut r = Rig::new();
    r.combo.set_text("German");
    assert_eq!(
        r.key_with(KeyName::Down, alt(), false),
        InputOutcome::Redraw
    );
    assert!(r.combo.is_open());
    assert_eq!(r.combo.highlighted(), Some(1), "the current value is lit");
    assert_eq!(
        r.key_with(KeyName::Down, alt(), false),
        InputOutcome::Chosen(1)
    );
}

#[test]
fn a_list_longer_than_the_most_rows_still_chooses_by_suggestion_index() {
    let mut r = Rig::with(ComboBox::new(
        (0..MAX_ROWS + 20).map(|i| format!("item {i}")),
    ));
    r.typ("item 2");
    r.key(KeyName::Down);
    let shown_first = r.combo.shown()[0];
    assert_eq!(r.key(KeyName::Enter), InputOutcome::Chosen(shown_first));
}

// ---- undo ------------------------------------------------------------------------------------

fn undoable() -> Rig {
    Rig::with(ComboBox::new(langs()).with_undo())
}

#[test]
fn choosing_with_undo_is_one_step_undo_gives_what_was_typed_and_redo_the_choice() {
    let mut r = undoable();
    r.typ("ger");
    r.key(KeyName::Down);
    assert_eq!(r.key(KeyName::Enter), InputOutcome::Chosen(1));
    assert_eq!(r.combo.text(), "German");
    assert!(r.combo.field_mut().undo());
    assert_eq!(r.combo.text(), "ger");
    assert!(!r.combo.field().has_selection());
    assert_eq!(r.combo.field().caret(), (3, 3));
    assert!(r.combo.field_mut().redo());
    assert_eq!(r.combo.text(), "German");
}

#[test]
fn a_choice_into_an_empty_field_does_not_merge_with_the_typing_after_it() {
    let mut r = undoable();
    assert_eq!(r.combo.choose(1), Outcome::Committed);
    r.typ("x");
    assert_eq!(r.combo.text(), "Germanx");
    assert!(r.combo.field_mut().undo());
    assert_eq!(r.combo.text(), "German");
    assert!(r.combo.field_mut().undo());
    assert_eq!(r.combo.text(), "");
    assert!(!r.combo.field().can_undo());
}

#[test]
fn choosing_the_text_the_field_already_holds_records_no_step() {
    let mut r = undoable();
    r.combo.choose(1);
    r.combo.choose(1);
    assert!(r.combo.field_mut().undo());
    assert_eq!(r.combo.text(), "", "one step, not two");
    assert!(!r.combo.field().can_undo());
}

#[test]
fn without_with_undo_turning_the_fields_undo_on_still_forgets_the_history_on_a_choice() {
    let mut c = ComboBox::new(langs());
    c.field_mut().set_undo(true);
    c.field_mut().insert("ger");
    assert!(c.field().can_undo());
    c.choose(1);
    assert_eq!(c.text(), "German");
    assert!(!c.field().can_undo(), "the old commit is set_text");
}

#[test]
fn a_commit_adds_exactly_one_step_id_and_seals_the_typing_run_before_it() {
    let mut r = undoable();
    r.combo.field_mut().set_undo_reports(true);
    r.typ("ger");
    let typing = r.combo.field().open_undo_step().expect("an open run");
    let started = r.combo.field_mut().take_undo_events();
    assert_eq!(started, vec![UndoEvent::Started(typing)]);
    r.combo.choose(1);
    let head = r.combo.field().undo_head().expect("a step");
    assert_ne!(head, typing);
    assert_eq!(
        r.combo.field_mut().take_undo_events(),
        vec![UndoEvent::Sealed(typing), UndoEvent::Started(head)]
    );
}

#[test]
fn a_commit_after_an_undo_reports_the_redo_steps_dropped_first() {
    let mut r = undoable();
    r.combo.field_mut().set_undo_reports(true);
    r.typ("ger");
    r.combo.field_mut().end_undo_step();
    assert!(r.combo.field_mut().undo());
    let _ = r.combo.field_mut().take_undo_events();
    let redo = r.combo.field().redo_head().expect("a step to redo");
    r.combo.choose(1);
    let events = r.combo.field_mut().take_undo_events();
    assert_eq!(
        events.first(),
        Some(&UndoEvent::Dropped(
            redo,
            crate::textfield::DropReason::NewEdit
        ))
    );
    assert!(matches!(events.last(), Some(UndoEvent::Started(_))));
}

#[test]
fn without_with_undo_a_commit_reports_every_step_dropped_as_cleared() {
    let mut c = ComboBox::new(langs());
    c.field_mut().set_undo(true);
    c.field_mut().set_undo_reports(true);
    c.field_mut().insert("ger");
    let id = c.field().open_undo_step().expect("a step");
    let _ = c.field_mut().take_undo_events();
    c.choose(1);
    let events = c.field_mut().take_undo_events();
    assert!(
        events.contains(&UndoEvent::Dropped(
            id,
            crate::textfield::DropReason::Cleared
        )),
        "{events:?}"
    );
}

// ---- damage ----------------------------------------------------------------------------------

fn damage_of(r: &mut Rig, event: Event) -> Damage {
    let before = r.combo.before(&r.input);
    let (o, redraw) = r.route(event);
    r.combo
        .damage(&r.input, FIELD, before, redraw || o.redraw())
}

#[test]
fn a_highlight_move_damages_the_field_and_the_list_not_the_window() {
    let mut r = Rig::new();
    r.key(KeyName::Down);
    r.place();
    let list = r.combo.menu().unwrap().drawn_bounds();
    let key = Event::Key(KeyPress {
        name: Some(KeyName::Down),
        mods: Mods::default(),
        text: None,
        repeat: false,
    });
    let d = damage_of(&mut r, key);
    match d {
        Damage::Rects(rects) => {
            let rects: Vec<Rect> = rects.into_iter().flatten().collect();
            assert!(rects.contains(&FIELD), "the field: {rects:?}");
            assert!(rects.contains(&list), "the list: {rects:?}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn opening_or_typing_while_open_damages_the_whole_window_as_the_list_is_placed_when_drawn() {
    let mut r = Rig::new();
    let arrow = r.arrow_at();
    let press = Event::Press {
        x: arrow.0,
        y: arrow.1,
        button: Button::Left,
        clicks: 1,
    };
    assert_eq!(damage_of(&mut r, press), Damage::All);
    r.place();
    let key = Event::Key(KeyPress {
        name: Some(KeyName::Char('e')),
        mods: Mods::default(),
        text: Some("e".into()),
        repeat: false,
    });
    assert_eq!(damage_of(&mut r, key), Damage::All);
}

#[test]
fn an_edit_with_the_list_closed_before_and_after_damages_the_field_only() {
    let mut r = Rig::new();
    let key = Event::Key(KeyPress {
        name: Some(KeyName::Char('z')),
        mods: Mods::default(),
        text: Some("z".into()),
        repeat: false,
    });
    assert_eq!(
        damage_of(&mut r, key),
        Damage::Rects([Some(FIELD), None, None, None, None])
    );
    assert!(!r.combo.is_open());
}

#[test]
fn closing_the_list_damages_the_field_and_where_the_list_was() {
    let mut r = Rig::new();
    r.key(KeyName::Down);
    r.place();
    let list = r.combo.menu().unwrap().drawn_bounds();
    let esc = Event::Key(KeyPress {
        name: Some(KeyName::Escape),
        mods: Mods::default(),
        text: None,
        repeat: false,
    });
    let d = damage_of(&mut r, esc);
    assert_eq!(
        d,
        Damage::Rects([Some(FIELD), Some(list), None, None, None])
    );
}

#[test]
fn an_event_that_changes_nothing_damages_nothing() {
    let mut r = Rig::new();
    let wheel = Event::Wheel {
        dx: 0.0,
        dy: 5.0,
        precise: false,
    };
    assert_eq!(damage_of(&mut r, wheel), Damage::Nothing);
}

#[test]
fn nonsense_in_nothing_out() {
    let mut r = Rig::new();
    for f in [
        Rect::new(f32::NAN, 0.0, 10.0, 10.0),
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(f32::INFINITY, 0.0, f32::INFINITY, 10.0),
    ] {
        r.route_at(
            f,
            false,
            Event::PointerMove {
                x: f32::NAN,
                y: 1.0,
            },
        );
        r.route_at(
            f,
            false,
            Event::Wheel {
                dx: f32::NAN,
                dy: f32::INFINITY,
                precise: false,
            },
        );
        r.route_at(
            f,
            false,
            Event::Press {
                x: 3.0,
                y: 3.0,
                button: Button::Left,
                clicks: 1,
            },
        );
    }
    assert!(!r.combo.is_open());
}

#[test]
fn held_escape_is_taken_until_a_fresh_key() {
    let mut r = Rig::new();
    r.combo.open(FIELD);
    assert_eq!(r.key(KeyName::Escape), InputOutcome::Redraw);
    assert_eq!(
        r.key_with(KeyName::Escape, Mods::default(), true),
        InputOutcome::Taken
    );
    assert_eq!(r.key(KeyName::Escape), InputOutcome::Unused);
}
#[test]
fn outside_dismissal_takes_the_matching_release_for_each_button() {
    for button in [Button::Left, Button::Middle, Button::Right] {
        let mut r = Rig::new();
        r.combo.open(FIELD);
        assert_eq!(r.press((350.0, 350.0), button), InputOutcome::Redraw);
        assert_eq!(
            r.send(Event::Release {
                x: 350.0,
                y: 350.0,
                button
            }),
            InputOutcome::Taken
        );
        assert_eq!(
            r.send(Event::Release {
                x: 350.0,
                y: 350.0,
                button
            }),
            InputOutcome::Unused
        );
    }
}

#[test]
fn review_minor_a_different_press_keeps_the_dismissal_release() {
    let mut r = Rig::new();
    r.combo.open(FIELD);
    assert_eq!(r.press((350.0, 350.0), Button::Left), InputOutcome::Redraw);
    assert_eq!(r.press((350.0, 350.0), Button::Right), InputOutcome::Unused);
    assert_eq!(
        r.send(Event::Release {
            x: 350.0,
            y: 350.0,
            button: Button::Right
        }),
        InputOutcome::Unused
    );
    assert_eq!(r.release((350.0, 350.0)), InputOutcome::Taken);
    assert_eq!(r.release((350.0, 350.0)), InputOutcome::Unused);
    let mut r = Rig::new();
    r.combo.open(FIELD);
    r.press((350.0, 350.0), Button::Left);
    r.press((350.0, 350.0), Button::Left);
    assert_eq!(r.release((350.0, 350.0)), InputOutcome::Unused);
}

#[test]
fn a_scale_change_keeps_the_held_row_press_so_the_application_lets_it_go_by_hand() {
    // The router passes `Scale` to the field's input and keeps its own press on a row: only
    // `Focus(false)` and `PressLost` let that go, or the application's let-go list.
    let mut r = Rig::new();
    r.typ("e");
    r.place();
    let row = r.row_at(0);
    r.left(row);
    let _ = r.route(Event::Scale(1.5));
    assert!(r.combo.is_open());
    let (o, redraw) = r.route(Event::PressLost {
        button: Button::Left,
    });
    assert_eq!(
        (o, redraw),
        (InputOutcome::Unused, true),
        "the press was still held after the scale change"
    );
}

#[test]
fn the_thumb_of_a_long_list_is_dragged_and_a_held_track_repeats() {
    let mut rig = Rig::with(ComboBox::new(
        (0..60).map(|i| format!("Font {i}")).collect::<Vec<_>>(),
    ));
    let arrow = rig.arrow_at();
    rig.left(arrow);
    rig.release(arrow);
    rig.place();
    let (track, thumb) = rig.combo.menu().unwrap().scrollbar().expect("it scrolls");
    let (x, y) = (thumb.cx(), thumb.cy());
    assert_eq!(rig.left((x, y)), InputOutcome::Redraw);
    // Over the field's text, where a move with nothing held would be the text's.
    let text = rig.text_at();
    let out = rig.send(Event::PointerMove {
        x: text.0,
        y: y + 40.0,
    });
    assert_eq!(out, InputOutcome::Redraw);
    let at = rig.combo.menu().unwrap().scroll();
    assert!(at > 0.0);
    let lost = Event::PressLost {
        button: Button::Left,
    };
    assert!(rig.route(lost).1);
    assert!(rig.combo.is_open() && !rig.combo.menu().unwrap().bar_held());
    // The track, on the clock the events carry.
    let end = (track.cx(), track.bottom() - 2.0);
    let now = rig.clock.now();
    assert_eq!(rig.left(end), InputOutcome::Redraw);
    let first = rig.combo.menu().unwrap().scroll();
    let due = rig.combo.bar_deadline().expect("it repeats");
    assert_eq!(due, now + crate::scroll::REPEAT_DELAY);
    assert!(rig.combo.bar_tick(due));
    assert!(rig.combo.menu().unwrap().scroll() > first);
    assert_eq!(rig.release(end), InputOutcome::Redraw);
    assert_eq!(rig.combo.bar_deadline(), None);
    assert_eq!(rig.combo.text(), "");
}

#[test]
fn typing_while_the_bar_is_held_swallows_moves_and_release_across_rebuild_and_close() {
    for typed in ["f", "zzz"] {
        let mut rig = Rig::with(ComboBox::new(
            (0..60).map(|i| format!("Font {i}")).collect::<Vec<_>>(),
        ));
        let arrow = rig.arrow_at();
        rig.left(arrow);
        rig.release(arrow);
        rig.place();
        let (_, thumb) = rig.combo.menu().unwrap().scrollbar().expect("it scrolls");
        let (x, y) = (thumb.cx(), thumb.cy());
        assert_eq!(rig.left((x, y)), InputOutcome::Redraw);
        let _ = rig.send(Event::PointerMove { x, y: y + 40.0 });
        assert_eq!(rig.typ(typed), InputOutcome::Edited);
        if rig.combo.is_open() {
            rig.place();
            let row = rig.row_at(2);
            let moved = rig.send(Event::PointerMove { x: row.0, y: row.1 });
            assert!(moved.taken(), "move over rebuilt row is taken ({typed})");
            assert_eq!(rig.combo.menu().unwrap().hover, None, "{typed}");
        }
        // Moving outside must still be taken (not Unused, no text drag).
        let outside = rig.send(Event::PointerMove { x: 2.0, y: 2.0 });
        assert!(outside.taken(), "move outside stays taken ({typed})");
        // Release must be taken (not Unused) and commit nothing.
        let rel = rig.release((2.0, 2.0));
        assert!(rel.taken(), "release stays taken ({typed})");
        assert!(rel.chosen().is_none(), "{typed}");
        // Next release is unused.
        assert_eq!(rig.release((2.0, 2.0)), InputOutcome::Unused);
    }
}

#[test]
fn rebuilding_or_closing_a_combo_list_while_its_track_is_held_cancels_the_bar_timer() {
    let bar = crate::menu::BAR_TIMER;
    for typed in ["f", "zzz"] {
        let mut timers = crate::host::NamedTimers::default();
        let mut rig = Rig::with(ComboBox::new(
            (0..60).map(|i| format!("Font {i}")).collect::<Vec<_>>(),
        ));
        let arrow = rig.arrow_at();
        rig.left(arrow);
        rig.release(arrow);
        rig.place();
        let (track, _) = rig.combo.menu().unwrap().scrollbar().expect("it scrolls");
        let end = (track.cx(), track.bottom() - 2.0);
        assert_eq!(rig.left(end), InputOutcome::Redraw);
        rig.combo.sync_bar_timer(&mut timers);
        assert!(
            timers.at(bar).is_some(),
            "track press armed BAR_TIMER ({typed})"
        );
        assert_eq!(rig.typ(typed), InputOutcome::Edited);
        rig.combo.sync_bar_timer(&mut timers);
        assert_eq!(
            timers.at(bar),
            None,
            "rebuild/close cancelled BAR_TIMER ({typed})"
        );
    }
}

#[test]
fn an_edit_menu_opened_during_a_bar_press_gets_neither_its_moves_nor_its_release() {
    for lost in [false, true] {
        let mut rig = Rig::with(ComboBox::new(
            (0..60).map(|i| format!("Font {i}")).collect::<Vec<_>>(),
        ));
        let arrow = rig.arrow_at();
        rig.left(arrow);
        rig.release(arrow);
        rig.place();
        let (_, thumb) = rig.combo.menu().unwrap().scrollbar().expect("it scrolls");
        let at = (thumb.cx(), thumb.cy());
        assert_eq!(rig.left(at), InputOutcome::Redraw);
        rig.send(Event::MenuKey {
            mods: Mods::default(),
            repeat: false,
        });
        assert!(!rig.combo.is_open() && rig.input.menu_open());
        let to = Event::PointerMove { x: at.0, y: at.1 };
        assert_eq!(rig.send(to), InputOutcome::Taken);
        if lost {
            rig.send(Event::Focus(false));
            assert!(!rig.combo.bar_press_down());
        } else {
            assert_eq!(rig.release(at), InputOutcome::Taken);
            assert!(rig.input.menu_open(), "the edit menu saw no click");
        }
        assert!(!rig.combo.bar_press_down());
    }
}

//! Tests of [`Armed`], [`let_go_all`] and the widgets' [`LetGo`]: a press that was let go never
//! fires, whatever comes after it.

use super::*;
use crate::controls::checkbox::{CheckBox, State};
use crate::controls::radio::{OptionItem, ROW_H, RadioGroup};
use crate::dnd::{Drag, Release};
use crate::dropdown::Dropdown;
use crate::gfx::Rect;
use crate::toggle::{TOGGLE_H, TOGGLE_W, Toggle};

/// A small LCG with a fixed seed: the same "random" input every run.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
}

#[test]
fn a_press_and_a_release_on_the_same_button_fire_it_once() {
    let mut armed = Armed::new();
    assert!(!armed.is_armed());
    assert_eq!(armed.held(), None);
    assert_eq!(armed.release(Some(&'a')), None, "nothing was armed");

    assert!(armed.press('a'));
    assert!(!armed.press('a'), "the same button again changes nothing");
    assert!(armed.is(&'a') && !armed.is(&'b'));
    assert_eq!(armed.held(), Some(&'a'));
    assert_eq!(armed.release(Some(&'a')), Some('a'));
    assert!(!armed.is_armed());
    assert_eq!(
        armed.release(Some(&'a')),
        None,
        "a second release fires nothing"
    );
}

#[test]
fn a_press_that_slid_off_its_button_fires_nothing_and_shows_it_at_rest() {
    let mut armed = Armed::new();
    armed.press(1);
    assert!(armed.shows_pressed(&1, Some(&1)));
    assert!(
        !armed.shows_pressed(&1, Some(&2)),
        "the pointer is on another"
    );
    assert!(!armed.shows_pressed(&1, None), "the pointer is on none");
    assert!(!armed.shows_pressed(&2, Some(&2)), "the other is not armed");
    assert_eq!(armed.release(Some(&2)), None);
    assert!(!armed.is_armed(), "the press ended all the same");

    armed.press(1);
    assert_eq!(armed.release(None), None);
    // A second press before the release replaces the first.
    armed.press(1);
    assert!(armed.press(2));
    assert_eq!(armed.release(Some(&1)), None);
}

#[test]
fn a_press_that_was_let_go_never_fires() {
    let mut armed = Armed::new();
    armed.press("close");
    assert!(armed.let_go());
    assert!(!armed.let_go(), "nothing is held the second time");
    assert_eq!(armed.release(Some(&"close")), None);

    armed.press("close");
    assert!(armed.cancel());
    assert!(!armed.shows_pressed(&"close", Some(&"close")));
    assert_eq!(armed.release(Some(&"close")), None);
    assert_eq!(Armed::<u8>::default(), Armed::new());
}

#[test]
fn the_armed_button_agrees_with_a_plain_model_on_random_presses_cancels_and_releases() {
    // The plain model: the key of the press that is still live, and how often each key fired.
    let mut rng = Lcg(0x9e37_79b9_7f4a_7c15);
    let mut armed: Armed<u64> = Armed::new();
    let mut live: Option<u64> = None;
    // Whether the press under way was cancelled: it must never fire, whatever follows.
    let mut cancelled_since_press = false;
    let mut fired = [0u32; 4];
    let mut want_fired = [0u32; 4];
    for step in 0..20_000 {
        let over = match rng.below(5) {
            4 => None,
            k => Some(k),
        };
        match rng.below(4) {
            0 => {
                let key = rng.below(4);
                assert_eq!(armed.press(key), live != Some(key), "step {step}");
                live = Some(key);
                cancelled_since_press = false;
            }
            1 => {
                assert_eq!(armed.let_go(), live.is_some(), "step {step}");
                live = None;
                cancelled_since_press = true;
            }
            _ => {
                let got = armed.release(over.as_ref());
                let want = live.take().filter(|k| over == Some(*k));
                assert_eq!(got, want, "step {step}");
                if let Some(k) = got {
                    assert!(
                        !cancelled_since_press,
                        "a cancelled press fired at step {step}"
                    );
                    fired[k as usize] += 1;
                }
                if let Some(k) = want {
                    want_fired[k as usize] += 1;
                }
            }
        }
        assert_eq!(armed.held().copied(), live, "step {step}");
        for k in 0..4 {
            assert_eq!(
                armed.shows_pressed(&k, over.as_ref()),
                live == Some(k) && over == Some(k),
                "step {step}"
            );
        }
    }
    assert_eq!(fired, want_fired);
    assert!(fired.iter().all(|&n| n > 100), "every key fired: {fired:?}");
}

/// A holder that counts its calls and answers what it is told to.
struct Counted {
    calls: u32,
    held: bool,
}

impl LetGo for Counted {
    fn let_go(&mut self) -> bool {
        self.calls += 1;
        std::mem::take(&mut self.held)
    }
}

#[test]
fn one_call_lets_go_of_every_holder_also_after_one_answered_true() {
    assert!(!let_go_all(&mut []));
    let held = |held| Counted { calls: 0, held };
    let (mut a, mut b, mut c) = (held(true), held(false), held(true));
    assert!(let_go_all(&mut [&mut a, &mut b, &mut c]));
    assert_eq!((a.calls, b.calls, c.calls), (1, 1, 1));
    assert!(!a.held && !c.held);
    // Nothing is held now: false, and every one was still asked.
    assert!(!let_go_all(&mut [&mut a, &mut b, &mut c]));
    assert_eq!((a.calls, b.calls, c.calls), (2, 2, 2));
}

#[test]
fn a_missing_holder_a_list_and_a_box_let_go_as_their_contents_do() {
    let mut none: Option<Counted> = None;
    assert!(!none.let_go());
    let mut some = Some(Counted {
        calls: 0,
        held: true,
    });
    assert!(some.let_go());
    assert!(!some.let_go());

    let mut list: Vec<Armed<u8>> = vec![Armed::new(); 3];
    assert!(!list.let_go());
    list[1].press(7);
    list[2].press(9);
    assert!(list.let_go());
    assert!(list.iter().all(|a| !a.is_armed()));
    let mut empty: Vec<Armed<u8>> = Vec::new();
    assert!(!empty.let_go());
    assert!(!empty.as_mut_slice().let_go());

    let mut boxed: Box<dyn LetGo> = Box::new(Counted {
        calls: 0,
        held: true,
    });
    assert!(boxed.let_go());
    let mut armed = Armed::new();
    armed.press(1u8);
    let mut by_ref = &mut armed;
    assert!(LetGo::let_go(&mut by_ref));
    assert!(!armed.is_armed());
}

const SWITCH: Rect = Rect::new(20.0, 14.0, TOGGLE_W, TOGGLE_H);
const BOX: Rect = Rect::new(100.0, 14.0, 20.0, 20.0);
const RADIOS: Rect = Rect::new(8.0, 60.0, 120.0, 3.0 * ROW_H);
const ITEMS: [OptionItem<'static>; 3] = [
    OptionItem {
        label: "One",
        disabled: false,
    },
    OptionItem {
        label: "Two",
        disabled: false,
    },
    OptionItem {
        label: "Three",
        disabled: false,
    },
];

#[test]
fn a_widget_let_go_by_the_one_call_does_not_act_on_the_release_that_follows() {
    let (sx, sy) = (SWITCH.x + 4.0, SWITCH.y + 4.0);
    let (bx, by) = (BOX.x + 4.0, BOX.y + 4.0);
    let (rx, ry) = (RADIOS.x + 12.0, RADIOS.y + 2.5 * ROW_H);
    let field = Rect::new(200.0, 14.0, 160.0, 32.0);

    let mut toggle = Toggle::new(false);
    let mut check = CheckBox::new(State::Unchecked);
    let mut radio = RadioGroup::new(Some(0));
    let mut drop = Dropdown::new([(1, "One"), (2, "Two")], 0);
    let mut drag: Drag<u8, u8> = Drag::new();

    // Without a cancel each of them acts on its release: the test's presses do land.
    assert!(toggle.press(SWITCH, sx, sy) && toggle.release(SWITCH, sx, sy));
    assert!(check.press(BOX, bx, by) && check.release(BOX, bx, by));
    radio.press(RADIOS, &ITEMS, rx, ry);
    assert_eq!(radio.release(RADIOS, &ITEMS, rx, ry), Some(2));
    drag.press(5.0, 5.0, 3, Rect::new(0.0, 0.0, 10.0, 10.0));
    assert_eq!(drag.release(), Release::Click(3));
    assert!(toggle.on() && check.state() == State::Checked);

    // Pressed again, all of them, and the window loses the press.
    toggle.press(SWITCH, sx, sy);
    check.press(BOX, bx, by);
    radio.press(RADIOS, &ITEMS, RADIOS.x + 12.0, RADIOS.y + 0.5 * ROW_H);
    drop.press(field, field.x + 5.0, field.y + 5.0);
    drag.press(5.0, 5.0, 3, Rect::new(0.0, 0.0, 10.0, 10.0));
    assert!(drop.pressed());
    let mut all: [&mut dyn LetGo; 5] = [&mut toggle, &mut check, &mut radio, &mut drop, &mut drag];
    assert!(let_go_all(&mut all));
    assert!(!let_go_all(&mut all), "nothing is held any more");

    // The release that comes anyway, on the very same spot, does nothing.
    assert!(!toggle.release(SWITCH, sx, sy));
    assert!(toggle.on());
    assert!(!check.release(BOX, bx, by));
    assert_eq!(check.state(), State::Checked);
    assert_eq!(
        radio.release(RADIOS, &ITEMS, RADIOS.x + 12.0, RADIOS.y + 0.5 * ROW_H),
        None
    );
    assert_eq!(radio.selected(), Some(2));
    assert!(!drop.pressed());
    drop.release(field, field.x + 5.0, field.y + 5.0);
    assert!(
        !drop.is_open(),
        "the field's lost press does not open the list"
    );
    assert_eq!(drag.release(), Release::Nothing);
}

#[test]
fn widgets_under_random_presses_lost_presses_and_releases_change_only_on_a_live_release() {
    // A switch and a check box side by side; the plain model is two booleans and which of the
    // two holds a press that is still live.
    let mut rng = Lcg(0x5851_f42d_4c95_7f2d);
    let mut toggle = Toggle::new(false);
    let mut check = CheckBox::new(State::Unchecked);
    let (mut on, mut checked) = (false, false);
    let mut live: [bool; 2] = [false, false];
    let points = [
        (SWITCH.x + 4.0, SWITCH.y + 4.0),
        (BOX.x + 4.0, BOX.y + 4.0),
        (400.0, 300.0),
    ];
    let mut lost = 0;
    for step in 0..10_000 {
        let which = rng.below(3) as usize;
        let (x, y) = points[which];
        match rng.below(5) {
            0 | 1 => {
                // One mouse button: a press ends up on at most one of them, and a press
                // elsewhere takes the place of the one before.
                toggle.press(SWITCH, x, y);
                check.press(BOX, x, y);
                live = [which == 0, which == 1];
            }
            2 => {
                let held = live[0] || live[1];
                lost += u32::from(held);
                assert_eq!(
                    let_go_all(&mut [&mut toggle, &mut check]),
                    held,
                    "step {step}"
                );
                live = [false, false];
            }
            _ => {
                let t = toggle.release(SWITCH, x, y);
                let c = check.release(BOX, x, y);
                assert_eq!(t, live[0] && which == 0, "step {step}");
                assert_eq!(c, live[1] && which == 1, "step {step}");
                on ^= t;
                checked ^= c;
                live = [false, false];
            }
        }
        assert_eq!(toggle.on(), on, "step {step}");
        assert_eq!(check.state() == State::Checked, checked, "step {step}");
        assert_eq!(toggle.pressed(), live[0], "step {step}");
        assert_eq!(check.is_held(), live[1], "step {step}");
    }
    assert!(lost > 500, "presses were lost often: {lost}");
}

/// Every model of the crate that is let go by the one call. A model that loses its
/// implementation stops this from compiling.
#[test]
fn every_press_holding_model_with_a_plain_cancel_is_a_holder() {
    fn holder<T: LetGo + ?Sized>() {}
    holder::<Armed<u32>>();
    holder::<crate::colour_picker::Picker>();
    holder::<crate::combo::ComboBox>();
    holder::<CheckBox>();
    holder::<crate::controls::chip::Chip>();
    holder::<crate::controls::field::FramedField>();
    holder::<crate::controls::number::NumberField>();
    holder::<RadioGroup>();
    holder::<crate::datepicker::DatePicker>();
    holder::<Drag<u8, u8>>();
    holder::<Dropdown<u8>>();
    holder::<crate::flyout::popover::Popover>();
    holder::<crate::menu::Menu<u8>>();
    holder::<crate::submenu::Cascade<u8>>();
    holder::<crate::overlay::Sheet<u8>>();
    holder::<crate::palette::Palette>();
    holder::<crate::plan::PlanScreen>();
    holder::<crate::rail::Rail>();
    holder::<crate::scroll::BarPointer>();
    holder::<crate::scrollarea::ScrollArea>();
    holder::<crate::search::Search>();
    holder::<crate::seltext::RichView>();
    holder::<crate::settings::pages::Form>();
    holder::<crate::textarea::TextArea>();
    holder::<crate::textfield::FieldInput>();
    holder::<crate::textfield::Pointer>();
    holder::<crate::timeline::Timeline<u8>>();
    holder::<Toggle>();
    holder::<crate::tokenfield::TokenField>();
    holder::<Option<Vec<Box<dyn LetGo>>>>();
}

#[cfg(feature = "host")]
#[test]
fn a_lost_press_a_lost_keyboard_and_a_change_of_scale_are_the_three_moments() {
    use crate::host::{Button, Event};
    for button in [
        Button::Left,
        Button::Right,
        Button::Middle,
        Button::Back,
        Button::Forward,
    ] {
        assert!(is_lost(&Event::PressLost { button }));
    }
    assert!(is_lost(&Event::Focus(false)));
    assert!(is_lost(&Event::Scale(1.5)));
    assert!(is_lost(&Event::Scale(f32::NAN)));
    for event in [
        Event::Focus(true),
        Event::PointerLeave,
        Event::PointerMove { x: 1.0, y: 1.0 },
        Event::Release {
            x: 1.0,
            y: 1.0,
            button: Button::Left,
        },
        Event::Resize { w: 10.0, h: 10.0 },
        Event::Moved { x: 0.0, y: 0.0 },
        Event::CloseRequested,
        Event::ChildFocus(None),
    ] {
        assert!(!is_lost(&event), "{event:?}");
    }
}

/// The adapters the behaviour tests above do not press, as each comes from its constructor:
/// nothing held, so `let_go` answers false, again and again (the "safe to call on every
/// `PressLost`, `Focus(false)` and `Scale`" of the trait's doc). The popover is also held and
/// let go: its latched release is then not swallowed.
#[test]
fn every_adapter_with_nothing_held_answers_false_and_a_held_popover_is_let_go() {
    use std::time::Duration;
    fn twice(name: &str, h: &mut dyn LetGo) {
        assert!(!h.let_go(), "{name}");
        assert!(!h.let_go(), "{name}, again");
    }
    twice(
        "Picker",
        &mut crate::colour_picker::Picker::new(
            [10, 20, 30],
            crate::colour_picker::HexForm::DEFAULT,
        ),
    );
    twice("ComboBox", &mut crate::combo::ComboBox::default());
    twice("Chip", &mut crate::controls::chip::Chip::new("tag"));
    twice(
        "FramedField",
        &mut crate::controls::field::FramedField::new(),
    );
    twice(
        "NumberField",
        &mut crate::controls::number::NumberField::new(0.0, 10.0, 1.0, 5.0),
    );
    twice("DatePicker", &mut crate::datepicker::DatePicker::new(None));
    twice("Palette", &mut crate::palette::Palette::new());
    twice("Rail", &mut crate::rail::Rail::new(Vec::new()));
    twice("BarPointer", &mut crate::scroll::BarPointer::new());
    twice("ScrollArea", &mut crate::scrollarea::ScrollArea::new());
    twice("Search", &mut crate::search::Search::default());
    twice("RichView", &mut crate::seltext::RichView::new());
    twice(
        "pages::Form",
        &mut crate::settings::pages::Form::new("Settings", Vec::new()),
    );
    twice("TextArea", &mut crate::textarea::TextArea::new());
    twice("FieldInput", &mut crate::textfield::FieldInput::new());
    twice(
        "Pointer",
        &mut crate::textfield::Pointer::new(Duration::from_millis(500), (4.0, 4.0)),
    );
    twice("Timeline", &mut crate::timeline::Timeline::<u8>::new());
    twice("TokenField", &mut crate::tokenfield::TokenField::new());

    use crate::flyout::popover::{Outcome, Popover};
    let mut p = Popover::new(crate::flyout::Flyout::new(
        Rect::new(100.0, 100.0, 80.0, 30.0),
        (200.0, 100.0),
    ));
    p.flyout_mut().place_in(Rect::new(0.0, 0.0, 800.0, 600.0));
    twice("Popover", &mut p);
    p.open();
    assert!(matches!(p.press(700.0, 500.0), Outcome::Closed { .. }));
    assert!(p.let_go(), "the dismissing press's release was latched");
    assert!(!p.let_go());
    assert_eq!(p.release(), Outcome::Unused, "and is no longer swallowed");
}

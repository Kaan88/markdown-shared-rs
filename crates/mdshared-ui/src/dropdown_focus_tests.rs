use super::*;
use crate::flyout;
use crate::focus::Options;

pub(super) const FIELD: Rect = Rect::new(40.0, 30.0, 160.0, 32.0);
pub(super) const BEFORE: &str = "before";
pub(super) const BUTTON: &str = "button";
pub(super) const AFTER: &str = "after";
pub(super) const DIALOG: &str = "dialog";
pub(super) const LIST: &str = "list";
pub(super) const ROW: &str = "row";

pub(super) fn choices() -> Dropdown<char> {
    Dropdown::new([('a', "Alpha"), ('b', "Beta"), ('c', "Charlie")], 1)
}

pub(super) fn shift() -> Mods {
    Mods {
        shift: true,
        ..Mods::default()
    }
}

fn declare_dialog(focus: &mut Focus<&str>, button: Option<Options>, row: bool) {
    focus.begin_frame();
    focus.add("page");
    focus.add_in(DIALOG, BEFORE);
    if let Some(options) = button {
        focus.add_in_with(DIALOG, BUTTON, options);
    }
    focus.add_in(DIALOG, AFTER);
    focus.add_in(DIALOG, "last");
    if row {
        focus.add_in(LIST, ROW);
    }
    focus.end_frame();
}

pub(super) fn dialog_focus() -> Focus<&'static str> {
    let mut focus = Focus::new();
    focus.push_scope(DIALOG);
    declare_dialog(&mut focus, Some(Options::new()), false);
    focus.focus(BUTTON);
    focus
}

pub(super) fn list_scope(focus: &mut Focus<&str>) {
    flyout::open_scope_returning(focus, LIST, BUTTON, Some(ROW));
    declare_dialog(focus, Some(Options::new()), true);
    assert_eq!(focus.focused(), Some(ROW));
}

#[test]
fn dismissal_keeps_the_committed_choice_or_placeholder_and_follows_the_key() {
    for (key, mods, after, target) in [
        (KeyName::Tab, Mods::default(), FocusAfter::Next, AFTER),
        (KeyName::Tab, shift(), FocusAfter::Previous, BEFORE),
        (KeyName::Escape, Mods::default(), FocusAfter::Button, BUTTON),
    ] {
        for (placeholder, reselect) in [(false, false), (true, false), (false, true), (true, true)]
        {
            let mut d = choices().reselect(reselect);
            if placeholder {
                d = d.with_placeholder("Pick one");
            }
            let mut focus = dialog_focus();
            let menu = d.open_menu(FIELD).unwrap();
            menu.highlight(2);
            assert_eq!(menu.hover, Some(2));
            let result = d.key_with_repeat(FIELD, &key, mods, false);
            assert_eq!(
                result,
                FocusKeyOutcome {
                    outcome: Outcome::Closed,
                    after
                }
            );
            assert!(!d.is_open());
            assert_eq!(d.selected(), if placeholder { None } else { Some(1) });
            assert_eq!(
                d.selected_value().copied(),
                if placeholder { None } else { Some('b') }
            );
            assert!(result.after.apply(&mut focus, BUTTON, None));
            assert_eq!(focus.scope(), Some(DIALOG));
            assert!(focus.ring_visible(target));
        }
    }
}

#[test]
fn closed_and_empty_dropdowns_leave_unused_keys_to_the_form() {
    for mut d in [choices(), Dropdown::new([] as [(char, &str); 0], 0)] {
        for key in [KeyName::Tab, KeyName::Escape] {
            for repeat in [false, true] {
                assert_eq!(
                    d.key_with_repeat(FIELD, &key, Mods::default(), repeat),
                    FocusKeyOutcome {
                        outcome: Outcome::Unused,
                        after: FocusAfter::Stay,
                    }
                );
            }
        }
    }
    let mut empty = Dropdown::<char>::new([] as [(char, &str); 0], 0);
    assert_eq!(
        empty
            .key_with_repeat(FIELD, &KeyName::Enter, Mods::default(), true)
            .outcome,
        Outcome::Unused
    );
    let mut d = choices();
    for bad_field in [
        Rect::default(),
        Rect::new(f32::NAN, f32::INFINITY, 1.0, 1.0),
    ] {
        assert_eq!(
            d.key_with_repeat(bad_field, &KeyName::Enter, Mods::default(), false)
                .outcome,
            Outcome::None
        );
        assert!(!d.is_open());
    }
}

#[test]
fn modified_dismissal_chords_keep_the_old_key_result_without_a_focus_instruction() {
    let mods = [
        Mods {
            ctrl: true,
            ..Mods::default()
        },
        Mods {
            control: true,
            ..Mods::default()
        },
        Mods {
            alt: true,
            ..Mods::default()
        },
    ];
    let mut d = choices();
    for (key, mods) in [KeyName::Tab, KeyName::Escape]
        .into_iter()
        .flat_map(|key| mods.map(move |mods| (key.clone(), mods)))
        .chain([(KeyName::Escape, shift())])
    {
        let mut old = choices();
        d.open_menu(FIELD).unwrap();
        old.open_menu(FIELD).unwrap();
        assert_eq!(
            d.key_with_repeat(FIELD, &key, mods, false),
            FocusKeyOutcome {
                outcome: old.key(FIELD, &key, mods),
                after: FocusAfter::Stay,
            }
        );
        assert!(!d.is_open());
        assert_eq!(d.selected(), old.selected());
    }
}

#[test]
fn repeated_dismissals_wait_for_a_fresh_key_and_the_caller_can_reset_on_blur() {
    for (key, mods) in [
        (KeyName::Tab, Mods::default()),
        (KeyName::Tab, shift()),
        (KeyName::Escape, Mods::default()),
    ] {
        let mut d = choices();
        let swallowed = FocusKeyOutcome {
            outcome: Outcome::None,
            after: FocusAfter::Stay,
        };
        d.open_menu(FIELD).unwrap();
        assert!(!d.has_pending_dismissal());
        assert_eq!(d.key_with_repeat(FIELD, &key, mods, true), swallowed);
        assert!(d.is_open());
        assert!(!d.has_pending_dismissal());
        assert_eq!(
            d.key_with_repeat(FIELD, &key, mods, false).outcome,
            Outcome::Closed
        );
        assert!(d.has_pending_dismissal());
        assert_eq!(
            d.key_with_repeat(FIELD, &key, Mods::default(), true),
            swallowed
        );
        assert!(!d.is_open());
        d.key_with_repeat(FIELD, &KeyName::Char('z'), Mods::default(), false);
        assert!(!d.has_pending_dismissal());
        assert_eq!(
            d.key_with_repeat(FIELD, &key, mods, true).outcome,
            Outcome::Unused
        );
        d.open_menu(FIELD).unwrap();
        d.key_with_repeat(FIELD, &key, mods, false);
        assert!(d.has_pending_dismissal());
        d.reset_key_repeat();
        assert!(!d.has_pending_dismissal());
        assert_eq!(
            d.key_with_repeat(FIELD, &key, mods, true).outcome,
            Outcome::Unused
        );
    }
}

#[test]
fn navigation_and_letter_search_repeat_but_activation_does_not() {
    let mut d = choices();
    let plain = Mods::default();
    let alt = Mods { alt: true, ..plain };
    let activations = [
        (KeyName::Enter, plain),
        (KeyName::Space, plain),
        (KeyName::F(4), plain),
        (KeyName::Up, alt),
        (KeyName::Down, alt),
    ];
    for (key, mods) in &activations {
        assert_eq!(
            d.key_with_repeat(FIELD, key, *mods, true).outcome,
            Outcome::None
        );
        assert!(!d.is_open());
    }
    let ctrl = Mods {
        ctrl: true,
        ..plain
    };
    assert_eq!(
        d.key_with_repeat(FIELD, &KeyName::Enter, ctrl, true)
            .outcome,
        Outcome::Unused
    );
    d.open_menu(FIELD).unwrap();
    for (key, row) in [
        (KeyName::Up, 0),
        (KeyName::Down, 1),
        (KeyName::Char('c'), 2),
    ] {
        assert_eq!(
            d.key_with_repeat(FIELD, &key, plain, true),
            FocusKeyOutcome {
                outcome: Outcome::Redraw,
                after: FocusAfter::Stay
            }
        );
        assert_eq!(d.menu().unwrap().hover, Some(row));
    }
    for (key, mods) in &activations {
        assert_eq!(
            d.key_with_repeat(FIELD, key, *mods, true).outcome,
            Outcome::None
        );
        assert!(d.is_open());
        assert_eq!(d.selected(), Some(1));
    }
    assert_eq!(
        d.key_with_repeat(FIELD, &KeyName::Enter, plain, false),
        FocusKeyOutcome {
            outcome: Outcome::Changed(2),
            after: FocusAfter::Stay
        }
    );
}

#[test]
fn traversal_uses_the_declared_order_wraps_and_handles_a_single_stop() {
    let mut focus = Focus::new();
    for id in [AFTER, BUTTON, BEFORE] {
        focus.add(id);
    }
    focus.end_frame();
    assert!(FocusAfter::Next.apply(&mut focus, BUTTON, None));
    assert!(focus.ring_visible(BEFORE));
    assert!(FocusAfter::Previous.apply(&mut focus, BUTTON, None));
    assert!(focus.ring_visible(AFTER));
    assert!(FocusAfter::Previous.apply(&mut focus, AFTER, None));
    assert!(focus.ring_visible(BEFORE));
    assert!(FocusAfter::Next.apply(&mut focus, BEFORE, None));
    assert!(focus.ring_visible(AFTER));

    focus.begin_frame();
    focus.add(BUTTON);
    focus.end_frame();
    assert!(FocusAfter::Next.apply(&mut focus, BUTTON, None));
    assert!(focus.ring_visible(BUTTON));
    assert!(!FocusAfter::Stay.apply(&mut focus, BUTTON, None));
}

#[test]
fn tab_from_an_unscoped_button_that_lost_its_tab_stop_moves_in_the_requested_direction() {
    for (after, target) in [(FocusAfter::Next, AFTER), (FocusAfter::Previous, BEFORE)] {
        let mut d = choices();
        d.open_menu(FIELD).unwrap();
        let mut focus = Focus::new();
        focus.add(BEFORE);
        focus.add_with(BUTTON, Options::no_tab_stop());
        focus.add(AFTER);
        focus.end_frame();
        focus.focus(BUTTON);
        let mods = if after == FocusAfter::Previous {
            shift()
        } else {
            Mods::default()
        };
        let dismissal = d.key_with_repeat(FIELD, &KeyName::Tab, mods, false);
        assert_eq!(dismissal.outcome, Outcome::Closed);
        assert!(dismissal.after.apply(&mut focus, BUTTON, None));
        assert!(focus.ring_visible(target));
    }
}

#[test]
fn only_the_own_returning_scope_is_popped_and_its_fallback_is_kept() {
    let mut focus = dialog_focus();
    list_scope(&mut focus);
    focus.push_scope("nested");
    assert!(!FocusAfter::Next.apply(&mut focus, BUTTON, Some(LIST)));
    assert_eq!(focus.scope(), Some("nested"));
    assert_eq!(focus.focused(), Some(ROW));

    assert!(focus.pop_scope());
    assert!(!FocusAfter::Next.apply(&mut focus, BEFORE, Some(LIST)));
    assert_eq!(focus.scope(), Some(LIST));
    assert!(FocusAfter::Next.apply(&mut focus, BUTTON, Some(LIST)));
    assert_eq!(focus.scope(), Some(DIALOG));
    assert!(focus.ring_visible(AFTER));
    assert!(!FocusAfter::Button.apply(&mut focus, BUTTON, Some(DIALOG)));
    assert_eq!(focus.scope(), Some(DIALOG));
    assert!(focus.ring_visible(AFTER));
}

#[test]
fn a_returning_list_with_an_unavailable_button_preserves_traversal_direction() {
    for unavailable in [None, Some(Options::no_tab_stop())] {
        for (after, target) in [
            (FocusAfter::Previous, BEFORE),
            (FocusAfter::Next, AFTER),
            (FocusAfter::Button, AFTER),
        ] {
            let mut focus = dialog_focus();
            list_scope(&mut focus);
            declare_dialog(&mut focus, unavailable, true);
            assert!(after.apply(&mut focus, BUTTON, Some(LIST)));
            assert_eq!(focus.scope(), Some(DIALOG));
            assert!(focus.ring_visible(target));
        }
    }
}

#[test]
fn model_tab_leaves_a_covered_list_open_until_the_nested_scope_closes() {
    let mut d = choices();
    d.open_menu(FIELD).unwrap();
    let mut focus = dialog_focus();
    list_scope(&mut focus);
    focus.push_scope("nested");

    assert_eq!(
        d.key_with_focus(
            FIELD,
            &KeyName::Tab,
            Mods::default(),
            false,
            &mut focus,
            BUTTON,
            Some(LIST)
        ),
        Outcome::Unused
    );
    assert!(d.is_open());
    assert_eq!(focus.scope(), Some("nested"));
    assert!(focus.is_focused(ROW));

    assert!(focus.pop_scope());
    assert_eq!(
        d.key_with_focus(
            FIELD,
            &KeyName::Tab,
            Mods::default(),
            false,
            &mut focus,
            BUTTON,
            Some(LIST)
        ),
        Outcome::Closed
    );
    assert!(!d.is_open());
    assert_eq!(focus.scope(), Some(DIALOG));
    assert!(focus.ring_visible(AFTER));
    assert_eq!(d.selected(), Some(1));
}

fn scoped_key(d: &mut Dropdown<char>, focus: &mut Focus<&str>, key: KeyName) -> Outcome {
    d.key_with_focus(
        FIELD,
        &key,
        Mods::default(),
        false,
        focus,
        BUTTON,
        Some(LIST),
    )
}

#[test]
fn model_tab_before_the_scope_is_pushed_dismisses_and_moves_focus_from_the_button() {
    let mut d = choices();
    d.open_menu(FIELD).unwrap();
    let mut focus = dialog_focus();

    assert_eq!(
        scoped_key(&mut d, &mut focus, KeyName::Tab),
        Outcome::Closed
    );
    assert!(!d.is_open());
    assert!(d.has_pending_dismissal());
    assert_eq!(d.selected(), Some(1));
    assert_eq!(focus.scope(), Some(DIALOG));
    assert!(focus.ring_visible(AFTER));
}

#[test]
fn model_escape_after_a_seen_scope_disappears_takes_the_key_and_its_repeats_without_moving_focus() {
    let mut d = choices();
    d.open_menu(FIELD).unwrap();
    let mut focus = dialog_focus();
    list_scope(&mut focus);
    assert_eq!(scoped_key(&mut d, &mut focus, KeyName::F(1)), Outcome::None);
    assert!(d.is_open());
    assert!(focus.pop_scope());
    assert!(focus.focus(AFTER));

    assert_eq!(
        scoped_key(&mut d, &mut focus, KeyName::Escape),
        Outcome::Redraw
    );
    assert!(!d.is_open());
    for (repeat, expected) in [
        (true, Outcome::None),
        (false, Outcome::Unused),
        (true, Outcome::Unused),
    ] {
        assert_eq!(
            d.key_with_focus(
                FIELD,
                &KeyName::Escape,
                Mods::default(),
                repeat,
                &mut focus,
                BUTTON,
                Some(LIST)
            ),
            expected
        );
        assert_eq!(d.has_pending_dismissal(), expected == Outcome::None);
    }
    assert_eq!(d.selected(), Some(1));
    assert_eq!(focus.scope(), Some(DIALOG));
    assert!(focus.is_focused(AFTER));
}

#[test]
fn a_list_closes_after_its_scope_was_first_seen_covered_and_then_disappeared() {
    let mut d = choices();
    d.open_menu(FIELD).unwrap();
    let mut focus = dialog_focus();
    list_scope(&mut focus);
    focus.push_scope("nested");

    assert_eq!(
        scoped_key(&mut d, &mut focus, KeyName::F(1)),
        Outcome::Unused
    );
    assert!(d.is_open());
    assert!(focus.pop_scope());
    assert!(focus.pop_scope());

    assert_eq!(
        scoped_key(&mut d, &mut focus, KeyName::F(1)),
        Outcome::Redraw
    );
    assert!(!d.is_open());
    assert_eq!(d.selected(), Some(1));
    assert_eq!(focus.scope(), Some(DIALOG));
    assert!(focus.is_focused(BUTTON));
}

#[test]
fn opening_a_list_again_forgets_the_held_key_that_dismissed_it() {
    let mut d = choices();
    d.open_menu(FIELD).unwrap();
    assert_eq!(
        d.key_with_repeat(FIELD, &KeyName::Escape, Mods::default(), false)
            .outcome,
        Outcome::Closed
    );
    assert!(d.has_pending_dismissal());

    d.open_menu(FIELD).unwrap();
    assert!(d.is_open());
    assert!(!d.has_pending_dismissal());
}

#[test]
fn reopening_an_open_list_lets_it_wait_for_its_scope_again() {
    let mut d = choices();
    d.open_menu(FIELD).unwrap();
    let mut focus = dialog_focus();
    list_scope(&mut focus);
    assert_eq!(scoped_key(&mut d, &mut focus, KeyName::F(1)), Outcome::None);
    assert!(focus.pop_scope());
    assert!(d.is_open());
    d.open_menu(FIELD).unwrap();

    assert_eq!(scoped_key(&mut d, &mut focus, KeyName::F(1)), Outcome::None);
    assert!(d.is_open());
    assert_eq!(focus.scope(), Some(DIALOG));
    list_scope(&mut focus);
    assert_eq!(
        scoped_key(&mut d, &mut focus, KeyName::Escape),
        Outcome::Closed
    );
    assert!(!d.is_open());
    assert_eq!(focus.scope(), Some(DIALOG));
    assert!(focus.ring_visible(BUTTON));
}

#[test]
fn without_a_list_scope_tab_uses_the_first_or_last_stop_when_the_button_disappeared() {
    for (mods, target) in [(Mods::default(), BEFORE), (shift(), "last")] {
        let mut d = choices();
        d.open_menu(FIELD).unwrap();
        let mut focus = dialog_focus();
        declare_dialog(&mut focus, None, false);

        assert_eq!(
            d.key_with_focus(FIELD, &KeyName::Tab, mods, false, &mut focus, BUTTON, None),
            Outcome::Closed
        );
        assert!(!d.is_open());
        assert_eq!(focus.scope(), Some(DIALOG));
        assert!(focus.ring_visible(target));
        assert_eq!(d.selected(), Some(1));
    }
}

#[test]
fn closing_before_the_first_list_frame_cancels_the_pending_focus() {
    for (after, target) in [(FocusAfter::Next, AFTER), (FocusAfter::Button, BUTTON)] {
        let mut focus = dialog_focus();
        flyout::open_scope_returning(&mut focus, LIST, BUTTON, Some(ROW));
        assert!(after.apply(&mut focus, BUTTON, Some(LIST)));
        assert_eq!(focus.scope(), Some(DIALOG));
        declare_dialog(&mut focus, Some(Options::new()), true);
        assert!(focus.ring_visible(target));
    }
}

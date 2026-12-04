//! Tests of the popover model, the flyout's alignment and the returning focus scope. Nothing
//! here depends on a font's widths: the numbers are rectangles and the pixels are card colours.

use super::*;
use crate::anim::{Animator, Clock, ManualClock, Transient, document::MENU};
use crate::flyout::{PADDING, Side, close_scope, draw_card_animated, open_scope_returning};
use crate::focus::{Focus, Options};
use crate::gfx::{Face, Gfx, Painter, Rect, Rgb};
use crate::submenu::{MARGIN, RootAlign, around};
use crate::theme::{DARK, LIGHT, Palette};
use crate::tokens::Tokens;
use mdshared_text::Bitmap;

const AREA: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);
const ANCHOR: Rect = Rect::new(100.0, 100.0, 80.0, 30.0);
/// Content 200 by 100: a card 232 by 132, placed at (100, 134) below the anchor.
const CONTENT: (f32, f32) = (200.0, 100.0);
const INSIDE: (f32, f32) = (150.0, 200.0);
const OUTSIDE: (f32, f32) = (700.0, 500.0);
const ON_ANCHOR: (f32, f32) = (110.0, 110.0);

fn popover() -> Popover {
    let mut p = Popover::new(Flyout::new(ANCHOR, CONTENT));
    p.flyout_mut().place_in(AREA);
    p
}

fn closed_by(mut p: Popover, at: (f32, f32)) -> (Popover, Outcome) {
    let out = p.press(at.0, at.1);
    (p, out)
}

fn closed(why: Dismiss, pass_on: bool) -> Outcome {
    Outcome::Closed { why, pass_on }
}

// ---- opening and closing ------------------------------------------------------------------

#[test]
fn a_new_popover_is_open_and_close_and_open_toggle_it() {
    let mut p = popover();
    assert!(p.is_open());
    assert!(p.close(), "it was open");
    assert!(!p.is_open());
    assert!(!p.close(), "and is not any more");
    p.open();
    assert!(p.is_open());
    assert_eq!(p.flyout().rect(), Rect::new(100.0, 134.0, 232.0, 132.0));
}

#[test]
fn a_press_outside_closes_it_is_consumed_and_its_release_is_swallowed_once() {
    let (mut p, out) = closed_by(popover(), OUTSIDE);
    assert_eq!(out, closed(Dismiss::Outside, false));
    assert!(!p.is_open());
    assert_eq!(p.release(), Outcome::Swallowed);
    assert_eq!(p.release(), Outcome::Unused, "only the one release");
}

#[test]
fn with_pass_through_an_outside_press_goes_on_and_its_release_is_not_kept_back() {
    let mut p = popover().pass_through_outside(true);
    assert_eq!(
        p.press(OUTSIDE.0, OUTSIDE.1),
        closed(Dismiss::Outside, true)
    );
    assert_eq!(p.release(), Outcome::Unused);
    // And off again.
    let p = popover()
        .pass_through_outside(true)
        .pass_through_outside(false);
    let (_, out) = closed_by(p, OUTSIDE);
    assert_eq!(out, closed(Dismiss::Outside, false));
}

#[test]
fn a_press_on_the_anchor_closes_and_is_consumed_even_with_pass_through() {
    for through in [false, true] {
        let mut p = popover().pass_through_outside(through);
        assert_eq!(
            p.press(ON_ANCHOR.0, ON_ANCHOR.1),
            closed(Dismiss::Anchor, false)
        );
        assert_eq!(p.release(), Outcome::Swallowed, "through = {through}");
    }
}

#[test]
fn a_press_on_the_card_is_the_contents_and_the_popover_stays_open() {
    let mut p = popover();
    assert_eq!(p.press(INSIDE.0, INSIDE.1), Outcome::Inside);
    assert!(p.is_open());
    assert_eq!(p.release(), Outcome::Unused);
    assert_eq!(p.press(INSIDE.0, INSIDE.1), Outcome::Inside);
    assert!(p.is_open());
}

#[test]
fn a_press_that_is_not_a_number_is_unused_and_the_popover_stays_open() {
    let mut p = popover();
    for (x, y) in [
        (f32::NAN, 5.0),
        (5.0, f32::NAN),
        (f32::INFINITY, 0.0),
        (0.0, f32::NEG_INFINITY),
    ] {
        assert_eq!(p.press(x, y), Outcome::Unused);
        assert!(p.is_open());
    }
    assert_eq!(p.release(), Outcome::Unused);
}

#[test]
fn a_press_before_the_first_placement_is_outside_or_on_the_anchor() {
    let fresh = || Popover::new(Flyout::new(ANCHOR, CONTENT));
    let (_, out) = closed_by(fresh(), ON_ANCHOR);
    assert_eq!(out, closed(Dismiss::Anchor, false));
    let (_, out) = closed_by(fresh(), INSIDE);
    assert_eq!(
        out,
        closed(Dismiss::Outside, false),
        "the card has no place yet"
    );
}

#[test]
fn opening_again_forgets_what_was_still_to_be_swallowed() {
    let (mut p, _) = closed_by(popover(), OUTSIDE);
    p.open();
    assert_eq!(p.release(), Outcome::Unused);
    let mut p = popover();
    assert_eq!(
        p.key(&KeyName::Escape, false, false),
        closed(Dismiss::Escape, false)
    );
    p.open();
    p.close();
    assert_eq!(p.key(&KeyName::Escape, true, false), Outcome::Unused);
}

#[test]
fn a_lost_press_drops_the_release_it_was_waiting_for() {
    let (mut p, _) = closed_by(popover(), OUTSIDE);
    assert!(p.cancel());
    assert_eq!(p.release(), Outcome::Unused);
    assert!(!p.cancel(), "nothing held");
    let mut p = popover();
    assert!(!p.cancel());
    assert!(p.is_open());
}

// ---- keys, focus lost ---------------------------------------------------------------------

#[test]
fn escape_closes_it_and_the_repeats_of_that_escape_are_swallowed_until_another_key() {
    let mut p = popover();
    assert_eq!(
        p.key(&KeyName::Escape, false, false),
        closed(Dismiss::Escape, false)
    );
    assert!(!p.is_open());
    assert_eq!(p.key(&KeyName::Escape, true, false), Outcome::Swallowed);
    assert_eq!(p.key(&KeyName::Escape, true, false), Outcome::Swallowed);
    assert_eq!(
        p.key(&KeyName::Tab, true, false),
        Outcome::Unused,
        "a repeat of another key"
    );
    assert_eq!(p.key(&KeyName::Escape, true, false), Outcome::Swallowed);
    assert_eq!(p.key(&KeyName::Char('a'), false, false), Outcome::Unused);
    assert_eq!(
        p.key(&KeyName::Escape, true, false),
        Outcome::Unused,
        "the key ended it"
    );
    // A press ends it too.
    let mut p = popover();
    let _ = p.key(&KeyName::Escape, false, false);
    assert_eq!(p.press(1.0, 1.0), Outcome::Unused);
    assert_eq!(p.key(&KeyName::Escape, true, false), Outcome::Unused);
}

#[test]
fn escape_while_something_inside_is_open_is_unused_and_the_next_escape_closes() {
    let mut p = popover();
    // The combo's list is open: this Escape is the list's.
    assert_eq!(p.key(&KeyName::Escape, false, true), Outcome::Unused);
    assert!(p.is_open());
    // The list closed; the application computed inner_open before routing the event.
    assert_eq!(
        p.key(&KeyName::Escape, false, false),
        closed(Dismiss::Escape, false)
    );
    assert!(!p.is_open());
}

#[test]
fn a_repeated_escape_does_not_close_it() {
    let mut p = popover();
    assert_eq!(p.key(&KeyName::Escape, true, false), Outcome::Unused);
    assert!(p.is_open());
}

#[test]
fn tab_and_every_other_key_are_unused() {
    let mut p = popover();
    for key in [
        KeyName::Tab,
        KeyName::Enter,
        KeyName::Space,
        KeyName::Char('x'),
        KeyName::F(6),
        KeyName::Down,
    ] {
        for (repeat, inner) in [(false, false), (true, false), (false, true)] {
            assert_eq!(p.key(&key, repeat, inner), Outcome::Unused, "{key:?}");
        }
    }
    assert!(p.is_open());
}

#[test]
fn losing_the_window_or_a_native_child_taking_the_keyboard_closes_it_once() {
    let mut p = popover();
    assert_eq!(p.focus_lost(), closed(Dismiss::FocusLost, false));
    assert_eq!(p.focus_lost(), Outcome::Unused, "closed already");
    assert_eq!(p.child_focus(), Outcome::Unused);
    assert_eq!(p.release(), Outcome::Unused, "nothing was consumed");
    let mut p = popover();
    assert_eq!(p.child_focus(), closed(Dismiss::ChildFocus, false));
    assert_eq!(p.child_focus(), Outcome::Unused);
}

// ---- closed, during its exit --------------------------------------------------------------

#[test]
fn a_closed_popover_leaves_presses_and_keys_alone_and_is_over_nothing() {
    let mut p = popover();
    assert!(p.route_pointer(INSIDE.0, INSIDE.1).over);
    p.close();
    for at in [INSIDE, OUTSIDE, ON_ANCHOR] {
        assert_eq!(p.press(at.0, at.1), Outcome::Unused);
        assert!(!p.route_pointer(at.0, at.1).over);
    }
    assert_eq!(p.key(&KeyName::Escape, false, false), Outcome::Unused);
    assert_eq!(p.key(&KeyName::Tab, false, false), Outcome::Unused);
    assert_eq!(p.release(), Outcome::Unused);
}

#[test]
fn the_pointer_is_over_the_popover_only_on_its_card() {
    let p = popover();
    let card = p.flyout().rect();
    for (x, y, over) in [
        (INSIDE.0, INSIDE.1, true),
        (card.x, card.y, true),
        (card.x - 1.0, card.y, false),
        (card.right(), card.cy(), false),
        (ON_ANCHOR.0, ON_ANCHOR.1, false),
        (OUTSIDE.0, OUTSIDE.1, false),
        (f32::NAN, 1.0, false),
    ] {
        let out = p.route_pointer(x, y);
        assert_eq!(out.over, over, "{x} {y}");
        assert!(!out.changed);
    }
    let under = |at: (f32, f32)| p.route_pointer(at.0, at.1).underneath(Some(1u8));
    assert_eq!(under(INSIDE), None, "nothing underneath is hit there");
    assert_eq!(under(OUTSIDE), Some(1));
}

// ---- a seeded sequence against a plain model ----------------------------------------------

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

/// The rules written as a table of what each event does to three facts.
#[derive(Default)]
struct Model {
    open: bool,
    owes_release: bool,
    owes_escape: bool,
}

#[test]
fn a_seeded_random_sequence_of_events_agrees_with_a_plain_model() {
    let mut rng = Lcg(0x4d3d);
    let points = [INSIDE, OUTSIDE, ON_ANCHOR, (f32::NAN, 0.0)];
    let keys = [
        KeyName::Escape,
        KeyName::Tab,
        KeyName::Escape,
        KeyName::Enter,
    ];
    for pass_through in [false, true] {
        let mut p = popover().pass_through_outside(pass_through);
        let mut m = Model {
            open: true,
            ..Model::default()
        };
        for step in 0..4000 {
            let pick = rng.below(12);
            let (got, want) = match pick {
                0..=3 => {
                    let kind = rng.below(4) as usize;
                    let (x, y) = points[kind];
                    let got = p.press(x, y);
                    m.owes_release = false;
                    let want = if !m.open {
                        m.owes_escape = false;
                        Outcome::Unused
                    } else {
                        match kind {
                            0 => {
                                m.owes_escape = false;
                                Outcome::Inside
                            }
                            1 => {
                                m.open = false;
                                m.owes_escape = false;
                                m.owes_release = !pass_through;
                                closed(Dismiss::Outside, pass_through)
                            }
                            2 => {
                                m.open = false;
                                m.owes_escape = false;
                                m.owes_release = true;
                                closed(Dismiss::Anchor, false)
                            }
                            _ => Outcome::Unused,
                        }
                    };
                    (got, want)
                }
                4 | 5 => {
                    let got = p.release();
                    let want = if std::mem::take(&mut m.owes_release) {
                        Outcome::Swallowed
                    } else {
                        Outcome::Unused
                    };
                    (got, want)
                }
                6..=8 => {
                    let key = &keys[rng.below(4) as usize];
                    let repeat = rng.below(2) == 0;
                    let inner = rng.below(3) == 0;
                    let got = p.key(key, repeat, inner);
                    let esc = *key == KeyName::Escape;
                    let want = if m.open {
                        if esc && !repeat && !inner {
                            m.open = false;
                            m.owes_escape = true;
                            closed(Dismiss::Escape, false)
                        } else {
                            Outcome::Unused
                        }
                    } else if m.owes_escape && repeat && esc {
                        Outcome::Swallowed
                    } else {
                        if !repeat {
                            m.owes_escape = false;
                        }
                        Outcome::Unused
                    };
                    (got, want)
                }
                9 => {
                    let lost = rng.below(2) == 0;
                    let got = if lost {
                        p.focus_lost()
                    } else {
                        p.child_focus()
                    };
                    let why = if lost {
                        Dismiss::FocusLost
                    } else {
                        Dismiss::ChildFocus
                    };
                    let want = if std::mem::replace(&mut m.open, false) {
                        closed(why, false)
                    } else {
                        Outcome::Unused
                    };
                    (got, want)
                }
                10 => {
                    let held = p.cancel();
                    assert_eq!(held, m.owes_release, "step {step}");
                    m.owes_release = false;
                    continue;
                }
                _ => {
                    if rng.below(2) == 0 {
                        p.open();
                        m = Model {
                            open: true,
                            ..Model::default()
                        };
                    } else {
                        assert_eq!(p.close(), m.open, "step {step}");
                        m.open = false;
                    }
                    continue;
                }
            };
            assert_eq!(got, want, "step {step}, event {pick}");
            assert_eq!(p.is_open(), m.open, "step {step}");
        }
    }
}

// ---- the focus: a scope that gives the keyboard back to the anchor ------------------------

const EDITOR: u32 = 1;
const BUTTON: u32 = 2;
const OTHER: u32 = 3;
const SCOPE: u32 = 10;
const FIRST: u32 = 11;
const SECOND: u32 = 12;
const LAST: u32 = 13;

fn frame(focus: &mut Focus<u32>, open: bool) {
    focus.begin_frame();
    focus.add(EDITOR);
    focus.add(BUTTON);
    focus.add(OTHER);
    if open {
        focus.add_in_with(SCOPE, 14, Options::no_tab_stop());
        focus.add_in(SCOPE, FIRST);
        focus.add_in(SCOPE, SECOND);
        focus.add_in(SCOPE, LAST);
    }
    focus.end_frame();
}

#[test]
fn opened_from_the_keyboard_the_first_stop_has_the_focus_tab_wraps_and_escape_gives_it_back() {
    let mut focus = Focus::new();
    frame(&mut focus, false);
    focus.tab(false);
    focus.tab(false);
    assert_eq!(focus.focused(), Some(BUTTON));
    assert!(focus.ring_visible(BUTTON));

    let mut p = popover();
    open_scope_returning(&mut focus, SCOPE, BUTTON, None);
    frame(&mut focus, true);
    assert_eq!(
        focus.focused(),
        Some(FIRST),
        "the first Tab stop, not the stop-less widget"
    );
    assert!(focus.ring_visible(FIRST), "a key opened it: the ring shows");

    let mut seen = Vec::new();
    for shift in [false, false, false, false, true, true, true, true] {
        assert_eq!(p.key(&KeyName::Tab, false, false), Outcome::Unused);
        assert!(focus.tab(shift));
        seen.push(focus.focused().unwrap());
    }
    assert_eq!(
        seen,
        [SECOND, LAST, FIRST, SECOND, FIRST, LAST, SECOND, FIRST]
    );

    assert_eq!(
        p.key(&KeyName::Escape, false, false),
        closed(Dismiss::Escape, false)
    );
    assert!(close_scope(&mut focus, SCOPE));
    assert_eq!(focus.focused(), Some(BUTTON), "back to the opener");
    frame(&mut focus, false);
    assert_eq!(focus.focused(), Some(BUTTON));
    assert!(focus.ring_visible(BUTTON), "the ring is as it was");
}

#[test]
fn it_names_the_widget_to_start_on_and_gives_the_anchor_not_the_editor_back() {
    let mut focus = Focus::new();
    frame(&mut focus, false);
    focus.focus(EDITOR);
    // The editor had the keyboard when a shortcut opened it; the popover belongs to the button.
    open_scope_returning(&mut focus, SCOPE, BUTTON, Some(LAST));
    assert_eq!(
        focus.focused(),
        Some(EDITOR),
        "nothing moves until the frame"
    );
    frame(&mut focus, true);
    assert_eq!(focus.focused(), Some(LAST));
    assert!(!focus.ring_visible(LAST), "a click had hidden the ring");
    assert!(close_scope(&mut focus, SCOPE));
    assert_eq!(focus.focused(), Some(BUTTON));
    assert!(!focus.ring_visible(BUTTON), "still no ring");

    // A name that is not in the card is the first stop.
    let mut other = Focus::new();
    frame(&mut other, false);
    open_scope_returning(&mut other, SCOPE, BUTTON, Some(OTHER));
    frame(&mut other, true);
    assert_eq!(other.focused(), Some(FIRST));
}

#[test]
fn an_anchor_that_is_gone_or_no_tab_stop_hands_the_focus_to_the_next_stop_else_the_one_before() {
    // Undeclared when it closes: the stop after it.
    let mut focus = Focus::new();
    frame(&mut focus, false);
    open_scope_returning(&mut focus, SCOPE, BUTTON, None);
    frame(&mut focus, true);
    focus.begin_frame();
    focus.add(EDITOR);
    focus.add(OTHER);
    focus.add_in(SCOPE, FIRST);
    focus.end_frame();
    assert!(close_scope(&mut focus, SCOPE));
    assert_eq!(focus.focused(), Some(OTHER));

    // The anchor was the last stop: the one before it.
    let mut focus = Focus::new();
    focus.begin_frame();
    focus.add(EDITOR);
    focus.add(BUTTON);
    focus.end_frame();
    open_scope_returning(&mut focus, SCOPE, BUTTON, None);
    focus.begin_frame();
    focus.add(EDITOR);
    focus.add_in(SCOPE, FIRST);
    focus.end_frame();
    assert!(close_scope(&mut focus, SCOPE));
    assert_eq!(focus.focused(), Some(EDITOR));

    // Declared, but no longer a Tab stop (disabled): the stop after it.
    let mut focus = Focus::new();
    frame(&mut focus, false);
    open_scope_returning(&mut focus, SCOPE, BUTTON, None);
    focus.begin_frame();
    focus.add(EDITOR);
    focus.add_with(BUTTON, Options::no_tab_stop());
    focus.add(OTHER);
    focus.add_in(SCOPE, FIRST);
    focus.end_frame();
    assert!(close_scope(&mut focus, SCOPE));
    assert_eq!(focus.focused(), Some(OTHER));
}

#[test]
fn an_anchor_that_vanishes_in_the_frame_after_the_close_gives_the_focus_to_its_neighbour() {
    let base: Vec<u32> = (1..=9).collect();
    let run = |returning: bool| {
        let mut focus = Focus::new();
        focus.begin_frame();
        for &id in &base {
            focus.add(id);
        }
        focus.end_frame();
        focus.focus(2);
        if returning {
            open_scope_returning(&mut focus, 100, 2, None);
        } else {
            focus.push_scope(100);
        }
        focus.begin_frame();
        for &id in &base {
            focus.add(id);
        }
        for id in [20, 21, 22] {
            focus.add_in(100, id);
        }
        focus.end_frame();
        assert!(close_scope(&mut focus, 100));
        assert_eq!(focus.focused(), Some(2));
        focus.begin_frame();
        for id in [1, 3, 4, 5, 6, 7, 8, 9] {
            focus.add(id);
        }
        focus.end_frame();
        focus.focused()
    };
    assert_eq!(run(true), Some(3), "the stop that followed it");
    // A plain scope keeps its old answer: a place in the closed scope's order.
    assert_eq!(run(false), Some(5));
}

#[test]
fn closing_then_focusing_what_was_clicked_keeps_the_click() {
    let mut focus = Focus::new();
    frame(&mut focus, false);
    open_scope_returning(&mut focus, SCOPE, BUTTON, None);
    frame(&mut focus, true);
    // A pass-through press: close the scope first, then the click focuses its target.
    assert!(close_scope(&mut focus, SCOPE));
    focus.focus(OTHER);
    frame(&mut focus, false);
    assert_eq!(focus.focused(), Some(OTHER));
}

#[test]
fn a_returning_scope_with_nothing_declared_waits_for_its_first_widget() {
    let mut focus = Focus::new();
    frame(&mut focus, false);
    focus.focus(EDITOR);
    open_scope_returning(&mut focus, SCOPE, BUTTON, None);
    frame(&mut focus, false);
    assert_eq!(focus.focused(), None, "an empty scope has no focus");
    frame(&mut focus, true);
    assert_eq!(focus.focused(), Some(FIRST));
    assert!(!close_scope(&mut focus, 999), "not the open scope");
    assert!(close_scope(&mut focus, SCOPE));
    assert_eq!(focus.focused(), Some(BUTTON));
}

// ---- placement and alignment --------------------------------------------------------------

fn placed(anchor: Rect, align: RootAlign, side: Side) -> Flyout {
    let mut f = Flyout::new(anchor, CONTENT).align(align).side(side);
    f.place_in(AREA);
    f
}

#[test]
fn right_alignment_puts_the_cards_right_edge_at_the_anchors() {
    let anchor = Rect::new(700.0, 16.0, 60.0, 28.0);
    let f = placed(anchor, RootAlign::Right, Side::Below);
    assert_eq!(f.rect().right(), anchor.right());
    assert_eq!(f.rect().w, 232.0);
    assert!(f.opened_left());
    assert_eq!(f.rect().y, anchor.bottom() + 4.0);
}

#[test]
fn right_alignment_falls_back_to_level_left_edges_where_there_is_no_room_on_the_left() {
    let anchor = Rect::new(20.0, 16.0, 60.0, 28.0);
    let f = placed(anchor, RootAlign::Right, Side::Below);
    assert_eq!(f.rect().x, anchor.x);
    assert!(!f.opened_left());
}

#[test]
fn right_alignment_above_is_the_same_horizontally_and_flipped_vertically() {
    let anchor = Rect::new(700.0, 500.0, 60.0, 28.0);
    let f = placed(anchor, RootAlign::Right, Side::Above);
    assert_eq!(f.rect().right(), anchor.right());
    assert!(f.opened_above());
    assert_eq!(f.rect().bottom(), anchor.y - 4.0);
    // Near the top the preferred side gives way, the alignment does not.
    let near_top = placed(
        Rect::new(700.0, 10.0, 60.0, 28.0),
        RootAlign::Right,
        Side::Above,
    );
    assert!(!near_top.opened_above());
    assert_eq!(near_top.rect().right(), 760.0);
}

#[test]
fn the_default_alignment_places_exactly_as_the_menu_geometry_does() {
    let mut rng = Lcg(77);
    for _ in 0..3000 {
        let anchor = Rect::new(
            rng.below(900) as f32 - 50.0,
            rng.below(700) as f32 - 50.0,
            rng.below(120) as f32,
            rng.below(60) as f32,
        );
        let area = Rect::new(
            rng.below(40) as f32,
            rng.below(40) as f32,
            200.0 + rng.below(700) as f32,
            150.0 + rng.below(500) as f32,
        );
        let content = (rng.below(400) as f32, rng.below(300) as f32);
        let mut f = Flyout::new(anchor, content);
        let mut g = Flyout::new(anchor, content).align(RootAlign::Left);
        assert_eq!(f.place_in(area), g.place_in(area));
        // Below: what submenu::around gives for the anchor grown by the gap, edges rounded.
        let (w, h) = f.card_size();
        let grown = Rect::new(anchor.x, anchor.y - 4.0, anchor.w, anchor.h + 8.0);
        let by = around(w, h, grown, area);
        let (x0, x1) = (by.rect.x.round(), by.rect.right().round());
        let (y0, y1) = (by.rect.y.round(), by.rect.bottom().round());
        assert_eq!(
            f.rect(),
            Rect::new(x0, y0, x1 - x0, y1 - y0),
            "{anchor:?} {area:?}"
        );
        assert_eq!((f.opened_left(), f.opened_above()), (by.left, by.above));
    }
}

#[test]
fn at_every_corner_and_edge_the_card_stays_inside_the_area_whatever_the_alignment() {
    let room = AREA.inset(MARGIN);
    for align in [RootAlign::Left, RootAlign::Right] {
        for side in [Side::Below, Side::Above] {
            for ax in [0.0, 300.0, 740.0, 790.0] {
                for ay in [0.0, 280.0, 560.0, 595.0] {
                    let anchor = Rect::new(ax, ay, 40.0, 24.0);
                    let r = placed(anchor, align, side).rect();
                    let inside = r.x >= room.x
                        && r.y >= room.y
                        && r.right() <= room.right()
                        && r.bottom() <= room.bottom();
                    assert!(inside, "{align:?} {side:?} {anchor:?} -> {r:?}");
                }
            }
        }
    }
}

#[test]
fn nonsense_in_gives_nothing_out_and_no_panic() {
    let mut p = Popover::new(
        Flyout::new(
            Rect::new(f32::NAN, 0.0, 1.0, 1.0),
            (f32::INFINITY, f32::NAN),
        )
        .align(RootAlign::Right),
    );
    p.flyout_mut()
        .place_in(Rect::new(f32::NAN, 0.0, 10.0, 10.0));
    for (x, y) in [(f32::NAN, f32::NAN), (1e30, -1e30), (0.0, 0.0)] {
        let _ = p.route_pointer(x, y);
        let _ = p.press(x, y);
        p.open();
    }
    let mut p = Popover::new(Flyout::new(Rect::default(), (0.0, 0.0)));
    let out = p.press(0.0, 0.0);
    assert!(matches!(out, Outcome::Closed { .. } | Outcome::Inside));
}

// ---- drawing: presence, reduced motion, palettes, scales ----------------------------------

fn palettes() -> [(&'static str, Palette); 4] {
    [
        ("light", LIGHT),
        ("dark", DARK),
        ("hc-light", Tokens::high_contrast(false).palette),
        ("hc-dark", Tokens::high_contrast(true).palette),
    ]
}

fn pixel(bmp: &Bitmap, x: u32, y: u32) -> Rgb {
    let o = ((y * bmp.width + x) * 4) as usize;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

fn drawn(pal: &Palette, scale: f32, t: f32, p: &Popover) -> Bitmap {
    let mut bmp = Bitmap::new((320.0 * scale) as u32, (240.0 * scale) as u32);
    let mut gfx = Gfx::new();
    {
        let mut painter = Painter::new(&mut bmp, &mut gfx, scale);
        painter.fill(Rect::new(0.0, 0.0, 320.0, 240.0), pal.page);
        draw_card_animated(&mut painter, pal, p.flyout(), t, |painter, r| {
            painter.fill(r, pal.accent);
        });
    }
    bmp
}

fn small() -> Popover {
    let mut p = Popover::new(Flyout::new(
        Rect::new(40.0, 10.0, 60.0, 30.0),
        (160.0, 60.0),
    ));
    p.flyout_mut().place_in(Rect::new(0.0, 0.0, 320.0, 240.0));
    p
}

#[test]
fn the_card_is_drawn_in_every_palette_at_both_scales_with_the_popup_colours() {
    let p = small();
    let card = p.flyout().rect();
    let c = p.flyout().content_rect();
    for (name, pal) in palettes() {
        for scale in [1.0_f32, 1.5] {
            let bmp = drawn(&pal, scale, 1.0, &p);
            let dev = |v: f32| (v * scale).round() as u32;
            assert_eq!(
                pixel(&bmp, dev(card.x + 4.0), dev(card.y + 4.0)),
                pal.popup,
                "{name} {scale}: the padding"
            );
            assert_eq!(
                pixel(&bmp, dev(c.x + c.w / 2.0), dev(c.y + c.h / 2.0)),
                pal.accent,
                "{name} {scale}: the content"
            );
            assert_eq!(
                pixel(&bmp, dev(card.x + card.w / 2.0), dev(card.y)),
                pal.popup_line,
                "{name} {scale}: the border"
            );
            assert_eq!(pixel(&bmp, 2, bmp.height - 2), pal.page, "{name} {scale}");
        }
    }
}

#[test]
fn the_card_enters_in_about_117_ms_leaves_in_about_167_and_a_reduced_motion_one_does_neither() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_frame_interval(std::time::Duration::from_millis(10));
    let mut slot = MENU.transient::<Popover>();
    slot.show(popover());
    let at = |anim: &mut Animator, slot: &mut Transient<Popover>, ms: u64| {
        clock.advance_ms(ms);
        anim.begin_frame(clock.now());
        let t = slot.frame(anim, "k-pop").map(|(_, t)| t);
        anim.end_frame();
        t
    };
    assert_eq!(at(&mut anim, &mut slot, 0), Some(0.0), "it starts gone");
    // Frames 10 ms apart, as a window's redraws come while it animates.
    let mut ms = 0;
    let mut last = 0.0;
    while last < 1.0 {
        let t = at(&mut anim, &mut slot, 10).unwrap();
        assert!(t >= last, "it only comes in");
        last = t;
        ms += 10;
        assert!(ms <= 200, "it never arrived");
    }
    assert!((100..=140).contains(&ms), "in by about 117 ms: {ms}");
    assert!(slot.current().is_some());

    // Closed: not current any more, and still drawn while it leaves.
    slot.hide();
    assert!(slot.current().is_none());
    assert_eq!(
        at(&mut anim, &mut slot, 0),
        Some(1.0),
        "the exit starts here"
    );
    let mut ms = 0;
    let mut last = 1.0;
    while let Some(t) = at(&mut anim, &mut slot, 10) {
        assert!(t <= last && t > 0.0, "it only goes out: {t}");
        last = t;
        ms += 10;
        assert!(ms <= 300, "it never left");
    }
    assert!((150..=190).contains(&ms), "gone after about 167 ms: {ms}");

    // Reduced motion: there at once, and gone at once.
    let mut anim = Animator::new();
    anim.set_system_reduced(true);
    let clock = ManualClock::new();
    let mut slot = MENU.transient::<Popover>();
    slot.show(popover());
    anim.begin_frame(clock.now());
    assert_eq!(slot.frame(&mut anim, "k-pop").map(|(_, t)| t), Some(1.0));
    anim.end_frame();
    slot.hide();
    clock.advance_ms(1);
    anim.begin_frame(clock.now());
    assert!(slot.frame(&mut anim, "k-pop").is_none());
}

#[test]
fn half_way_through_its_entrance_the_card_is_faded_and_gone_it_draws_nothing() {
    let p = small();
    for (name, pal) in palettes() {
        let blank = drawn(&pal, 1.0, 0.0, &p);
        let rest = drawn(&pal, 1.0, 1.0, &p);
        let half = drawn(&pal, 1.0, 0.5, &p);
        assert!(blank.pixels != rest.pixels, "{name}");
        assert!(
            half.pixels != rest.pixels && half.pixels != blank.pixels,
            "{name}"
        );
    }
}

// ---- the reader ---------------------------------------------------------------------------

#[cfg(feature = "a11y")]
#[test]
fn a11y_the_card_is_a_dialog_that_is_not_modal_and_the_anchor_says_it_has_one_open() {
    use crate::a11y::accesskit::{HasPopup, Role};
    use crate::a11y::{button, dialog};
    let mut p = popover();
    let mut anchor = button("AI", "mdmail", ANCHOR, false);
    anchor.set_expanded(p.is_open());
    anchor.set_has_popup(HasPopup::Dialog);
    assert_eq!(anchor.is_expanded(), Some(true));
    assert_eq!(anchor.has_popup(), Some(HasPopup::Dialog));
    let card = dialog(
        "Writing help",
        "mdmail",
        p.flyout().rect(),
        false,
        Vec::new(),
    );
    assert_eq!(card.role(), Role::Dialog);
    assert!(!card.is_modal(), "the window behind it still works");
    p.close();
    anchor.set_expanded(p.is_open());
    assert_eq!(anchor.is_expanded(), Some(false));
}

// ---- the sheet ----------------------------------------------------------------------------

/// A small form as an application would draw it in the card: a heading, a field, a check and
/// two buttons, the first with the focus ring.
fn form(p: &mut Painter, pal: &Palette, r: Rect) {
    use crate::check::{Tick, draw_tick};
    use crate::focus::draw_ring;
    use crate::overlay::draw_dialog_button;
    p.text(
        Face::Semibold,
        14.0,
        r.x,
        r.y + 9.0,
        "Writing help",
        pal.text,
        r.w,
    );
    let field = Rect::new(r.x, r.y + 28.0, r.w, 30.0);
    p.frame(field, 4.0, pal.field, pal.line);
    p.text(
        Face::Ui,
        13.0,
        field.x + 8.0,
        field.cy(),
        "Make it shorter",
        pal.text,
        field.w - 16.0,
    );
    let tick = Rect::new(r.x, r.y + 70.0, 18.0, 18.0);
    draw_tick(p, pal, tick, Tick::new(true));
    p.text(
        Face::Ui,
        13.0,
        tick.right() + 8.0,
        tick.cy(),
        "Keep the tone",
        pal.text,
        r.w - 26.0,
    );
    let go = Rect::new(r.right() - 190.0, r.bottom() - 32.0, 90.0, 32.0);
    let cancel = Rect::new(r.right() - 90.0, r.bottom() - 32.0, 90.0, 32.0);
    draw_dialog_button(p, pal, go, "Rewrite", true, false, false);
    draw_dialog_button(p, pal, cancel, "Cancel", false, false, false);
    draw_ring(p, pal, go, 4.0);
}

/// `M3D_SPECIMEN_DIR=<dir> cargo test -p mdshared-ui popover_sheet -- --ignored`: a popover
/// anchored to a button, in the four palettes at 100 % and 150 %.
#[test]
#[ignore]
fn popover_sheet() {
    let out = std::env::var_os("M3D_SPECIMEN_DIR").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen"),
        std::path::PathBuf::from,
    );
    std::fs::create_dir_all(&out).unwrap();
    for (name, pal) in palettes() {
        for (scale, tag) in [(1.0_f32, "100"), (1.5, "150")] {
            let (w, h) = (520.0_f32, 320.0_f32);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            {
                let mut painter = Painter::new(&mut bmp, &mut gfx, scale);
                painter.fill(Rect::new(0.0, 0.0, w, h), pal.page);
                painter.text(
                    Face::Ui,
                    13.0,
                    24.0,
                    24.0,
                    "The message the popover belongs to",
                    pal.muted,
                    300.0,
                );
                let anchor = Rect::new(w - 140.0, 16.0, 120.0, 32.0);
                painter.rbox(anchor, 5.0, pal.hover);
                painter.text_center(Face::Ui, 13.0, anchor, "Writing help", pal.text);
                let mut f = Flyout::new(anchor, (304.0, 132.0))
                    .align(RootAlign::Right)
                    .gap(5.0)
                    .padding(PADDING);
                f.place_in(Rect::new(0.0, 0.0, w, h).inset(4.0));
                crate::flyout::draw_card(&mut painter, &pal, f.rect());
                form(&mut painter, &pal, f.content_rect());
            }
            bmp.write_png(&out.join(format!("m3d-popover-{name}-{tag}.png")))
                .unwrap();
        }
    }
}

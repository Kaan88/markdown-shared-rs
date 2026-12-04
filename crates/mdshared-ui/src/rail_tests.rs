//! Tests of the navigation rail. None of them depends on a font's widths or on where a glyph's
//! pixels fall: they read the fills (a row's colour at a point inside it, away from its text) and
//! compare one drawing with another. The sheets are `cargo test -p mdshared-ui rail_sheet --
//! --ignored`, which write `target/specimen/rail-*.png`.

use super::*;
use crate::anim::{Clock, ManualClock, Policy};
use crate::cover::contrast;
use crate::gfx::{Gfx, mix, rgb};
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT, SystemColors, Tokens};
use mdshared_text::Bitmap;

const HOME: u32 = 1;
const PROGRAMS: u32 = 2;
const HISTORY: u32 = 3;
const SETTINGS: u32 = 4;
const HELP: u32 = 5;

fn look() -> Look {
    Look::default()
}

fn area(w: f32) -> Rect {
    Rect::new(0.0, 0.0, w, 400.0)
}

fn sample() -> Rail {
    Rail::new(vec![
        Item::new(HOME, glyph::FOLDER, "Home").shortcut("Ctrl+1"),
        Item::new(PROGRAMS, glyph::DOC, "Programs").badge(Badge::muted(27)),
        Item::new(HISTORY, glyph::RECENT, "History").badge(Badge::accent(3)),
        Item::new(HELP, glyph::INFO, "Help").at_foot(),
        Item::new(SETTINGS, glyph::SYSTEM, "Settings").at_foot(),
    ])
    .collapse_row("Collapse", "Expand")
}

/// Every row's id in layout order.
fn order(r: &Rail) -> Vec<u32> {
    (0..r.rows()).filter_map(|k| r.id_at(k)).collect()
}

fn px(b: &Bitmap, x: f32, y: f32) -> [u8; 3] {
    let i = ((y as u32 * b.width + x as u32) * 4) as usize;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

fn drawn(r: &Rail, pal: &Palette, a: Rect, look: &Look, scale: f32) -> Bitmap {
    let mut bmp = Bitmap::new((a.w * scale) as u32, (a.h * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.fill(a, pal.pane);
    r.draw(&mut p, pal, a, look);
    bmp
}

/// A point inside row `id` that no icon or label reaches: near its right edge. Use it on rows
/// with no count, whose badge sits there.
fn quiet(r: &Rail, a: Rect, id: u32) -> (f32, f32) {
    let row = r.layout(a, &look())[r.index_of(id).unwrap()];
    (row.right() - 4.0, row.cy())
}

fn arrows(r: &mut Rail, key: KeyName, times: usize) {
    for _ in 0..times {
        r.key(&key);
    }
}

// ---- the model ----

#[test]
fn rows_are_the_head_then_the_foot_then_the_collapse_row_each_in_the_order_given() {
    let r = sample();
    assert_eq!(
        order(&r),
        [HOME, PROGRAMS, HISTORY, HELP, SETTINGS, COLLAPSE]
    );
    assert_eq!(r.rows(), 6);
    assert_eq!(r.items().len(), 5);
    assert_eq!(r.id_at(6), None);
    for (k, id) in order(&r).into_iter().enumerate() {
        assert_eq!(r.index_of(id), Some(k));
    }
    assert_eq!(r.index_of(99), None);
    assert!(!r.collapsed());
    assert_eq!(r.selected(), None);
    assert_eq!(r.focused(), None);
}

#[test]
fn a_rail_with_no_collapse_row_has_none_and_a_repeated_or_reserved_id_is_left_out() {
    let r = Rail::new(vec![
        Item::new(1, glyph::SIDEBAR, "One"),
        Item::new(1, glyph::SIDEBAR, "Again"),
        Item::new(COLLAPSE, glyph::SIDEBAR, "Reserved"),
        Item::new(2, glyph::SIDEBAR, "Two"),
    ]);
    assert_eq!(order(&r), [1, 2]);
    assert_eq!(r.items()[0].label(), "One");
    assert_eq!(r.index_of(COLLAPSE), None);
    assert_eq!(r.items()[0].id(), 1);
    assert_eq!(r.items()[0].badge_of(), None);
}

#[test]
fn set_selected_takes_an_item_and_refuses_anything_else() {
    let mut r = sample();
    assert!(r.set_selected(PROGRAMS));
    assert_eq!(r.selected(), Some(PROGRAMS));
    assert!(!r.set_selected(99));
    assert!(!r.set_selected(COLLAPSE));
    assert_eq!(r.selected(), Some(PROGRAMS));
}

#[test]
fn set_badge_puts_a_count_on_an_item_and_takes_it_off() {
    let mut r = sample();
    assert!(r.set_badge(HOME, Some(Badge::accent(2))));
    assert_eq!(r.items()[0].badge_of(), Some(Badge::accent(2)));
    assert!(r.set_badge(HOME, None));
    assert_eq!(r.items()[0].badge_of(), None);
    assert!(!r.set_badge(99, None));
    assert_eq!(
        Badge::muted(4),
        Badge {
            count: 4,
            filled: false
        }
    );
    assert_eq!(
        Badge::accent(4),
        Badge {
            count: 4,
            filled: true
        }
    );
}

#[test]
fn focus_names_a_row_and_an_unknown_id_is_none() {
    let mut r = sample();
    r.focus(Some(HELP));
    assert_eq!(r.focused(), Some(HELP));
    r.focus(Some(COLLAPSE));
    assert_eq!(r.focused(), Some(COLLAPSE));
    r.focus(Some(99));
    assert_eq!(r.focused(), None);
    let mut bare = Rail::new(vec![]);
    bare.focus(Some(COLLAPSE));
    assert_eq!(bare.focused(), None);
}

#[test]
fn the_look_defaults_are_the_shells_and_unusable_numbers_fall_back_to_them() {
    let d = Look::default();
    assert_eq!(
        (d.wide, d.narrow, d.row_h, d.radius),
        (200.0, 64.0, 36.0, 6.0)
    );
    assert_eq!(d.rule, 3.0);
    // The mockup's rail: a 30 high muted fold row, no count on a collapsed icon, a muted count
    // as plain text.
    assert_eq!((d.fold_h, d.fold_muted), (30.0, true));
    assert!(!d.collapsed_badges && !d.count_pill);
    let bad = Look {
        wide: f32::NAN,
        narrow: -1.0,
        row_h: 0.0,
        radius: f32::INFINITY,
        pad: f32::NEG_INFINITY,
        gap: f32::NAN,
        icon: 0.0,
        text: f32::NAN,
        rule: -3.0,
        background: Background::None,
        high_contrast: false,
        fold_h: f32::NAN,
        fold_muted: true,
        collapsed_badges: false,
        count_pill: false,
        ..Look::default()
    };
    assert_eq!(bad.clean(), d);
    let r = sample();
    assert_eq!(r.rest_width(&bad), 200.0);
}

// ---- layout and hit ----

#[test]
fn the_head_stacks_down_from_the_top_and_the_foot_up_from_the_bottom() {
    let r = sample();
    let a = area(200.0);
    let l = look();
    let rects = r.layout(a, &l);
    assert_eq!(rects.len(), 6);
    // The collapse row, last, is the fold row's height; the others are rows.
    assert_eq!(rects[5].h, 30.0);
    for rc in &rects[..5] {
        assert_eq!(rc.h, 36.0);
        assert_eq!(rc.x, l.pad);
        assert_eq!(rc.w, 200.0 - 2.0 * l.pad);
    }
    assert_eq!(rects[0].y, l.pad);
    assert_eq!(rects[1].y, rects[0].y + 36.0 + l.gap);
    // The collapse row ends `pad` above the bottom, and the foot rows sit just above it.
    assert_eq!(rects[5].bottom(), 400.0 - l.pad);
    assert_eq!(rects[4].bottom() + l.gap, rects[5].y);
    assert_eq!(rects[3].bottom() + l.gap, rects[4].y);
    assert!(rects[2].bottom() < rects[3].y);
}

#[test]
fn a_rail_that_is_not_a_finite_rectangle_has_rows_no_point_is_in() {
    let r = sample();
    for a in [
        Rect::new(f32::NAN, 0.0, 200.0, 400.0),
        Rect::new(0.0, f32::INFINITY, 200.0, 400.0),
        Rect::new(0.0, 0.0, f32::NAN, 400.0),
    ] {
        let rects = r.layout(a, &look());
        assert_eq!(rects.len(), 6);
        assert!(rects.iter().all(|rc| *rc == Rect::default()));
        assert_eq!(r.hit(a, &look(), 10.0, 10.0), None);
    }
    let zero = Rect::new(0.0, 0.0, 0.0, 0.0);
    assert_eq!(r.hit(zero, &look(), 0.0, 0.0), None);
    assert!(Rail::new(vec![]).layout(area(64.0), &look()).is_empty());
}

#[test]
fn hit_finds_each_row_by_its_middle_and_nothing_between_rows_or_outside() {
    let r = sample();
    let a = area(200.0);
    let rects = r.layout(a, &look());
    for (k, rc) in rects.iter().enumerate() {
        assert_eq!(r.hit(a, &look(), rc.cx(), rc.cy()), r.id_at(k));
    }
    // The gap between two rows, the padding, and a point outside the rail.
    assert_eq!(r.hit(a, &look(), 100.0, rects[0].bottom() + 1.0), None);
    assert_eq!(r.hit(a, &look(), 2.0, rects[0].cy()), None);
    assert_eq!(r.hit(a, &look(), 300.0, rects[0].cy()), None);
    assert_eq!(r.hit(a, &look(), f32::NAN, f32::NAN), None);
}

#[test]
fn hit_agrees_with_testing_every_rectangle_in_both_widths() {
    let r = sample();
    for w in [200.0, 64.0] {
        let a = area(w);
        let rects = r.layout(a, &look());
        for y in (0..400).step_by(3) {
            for x in (0..w as i32).step_by(5) {
                let want = rects
                    .iter()
                    .rposition(|rc| rc.contains(x as f32, y as f32))
                    .and_then(|k| r.id_at(k));
                assert_eq!(
                    r.hit(a, &look(), x as f32, y as f32),
                    want,
                    "{x},{y} in {w}"
                );
            }
        }
    }
}

// ---- pointer ----

#[test]
fn a_click_selects_the_row_it_started_and_ended_on() {
    let mut r = sample();
    let a = area(200.0);
    let row = r.layout(a, &look())[1];
    assert!(r.press(a, &look(), row.cx(), row.cy()));
    assert_eq!(r.pressed(), Some(PROGRAMS));
    assert_eq!(
        r.release(a, &look(), row.cx(), row.cy()),
        Outcome::Chose(PROGRAMS)
    );
    assert_eq!(r.selected(), Some(PROGRAMS));
    assert_eq!(r.pressed(), None);
}

#[test]
fn a_release_on_another_row_or_with_no_press_does_nothing() {
    let mut r = sample();
    let a = area(200.0);
    let rects = r.layout(a, &look());
    assert!(r.press(a, &look(), rects[0].cx(), rects[0].cy()));
    assert_eq!(
        r.release(a, &look(), rects[1].cx(), rects[1].cy()),
        Outcome::Ignored
    );
    assert_eq!(r.selected(), None);
    assert_eq!(r.pressed(), None);
    assert_eq!(
        r.release(a, &look(), rects[0].cx(), rects[0].cy()),
        Outcome::Ignored
    );
    assert!(!r.press(a, &look(), 300.0, 5.0));
    assert_eq!(r.pressed(), None);
}

#[test]
fn a_press_lost_in_the_middle_of_a_click_leaves_no_row_pressed_and_nothing_chosen() {
    let mut r = sample();
    let a = area(200.0);
    let row = r.layout(a, &look())[2];
    r.press(a, &look(), row.cx(), row.cy());
    assert!(r.cancel());
    assert_eq!(r.pressed(), None);
    assert!(!r.cancel());
    // The release that follows the loss is not a click.
    assert_eq!(r.release(a, &look(), row.cx(), row.cy()), Outcome::Ignored);
    assert_eq!(r.selected(), None);
    // And the drawing is the drawing of a rail nothing was pressed on.
    let mut held = sample();
    held.press(a, &look(), row.cx(), row.cy());
    let during = drawn(&held, &LIGHT, a, &look(), 1.0);
    held.cancel();
    let after = drawn(&held, &LIGHT, a, &look(), 1.0);
    assert_ne!(during.pixels, after.pixels);
    assert_eq!(
        after.pixels,
        drawn(&sample(), &LIGHT, a, &look(), 1.0).pixels
    );
}

#[test]
fn the_collapse_row_toggles_by_click_and_by_key() {
    let mut r = sample();
    let a = area(200.0);
    let row = r.layout(a, &look())[5];
    r.press(a, &look(), row.cx(), row.cy());
    assert_eq!(
        r.release(a, &look(), row.cx(), row.cy()),
        Outcome::Collapsed(true)
    );
    assert!(r.collapsed());
    r.focus(Some(COLLAPSE));
    assert_eq!(r.key(&KeyName::Enter), Outcome::Collapsed(false));
    assert!(!r.collapsed());
    assert_eq!(r.selected(), None);
    // A rail with no collapse row has nothing to toggle.
    let mut bare = Rail::new(vec![Item::new(1, glyph::SIDEBAR, "One")]);
    assert_eq!(bare.take(COLLAPSE), Outcome::Ignored);
    assert_eq!(bare.take(77), Outcome::Ignored);
}

#[test]
fn hover_remembers_the_row_and_says_when_it_changed() {
    let mut r = sample();
    let a = area(200.0);
    let rects = r.layout(a, &look());
    assert!(r.hover(a, &look(), rects[0].cx(), rects[0].cy()));
    assert_eq!(r.hovered(), Some(HOME));
    assert!(!r.hover(a, &look(), rects[0].cx() + 1.0, rects[0].cy()));
    assert!(r.hover(a, &look(), 300.0, 10.0));
    assert_eq!(r.hovered(), None);
    r.hover(a, &look(), rects[1].cx(), rects[1].cy());
    assert!(r.leave());
    assert!(!r.leave());
}

// ---- keys ----

#[test]
fn every_row_is_reachable_by_the_arrow_keys_in_both_states() {
    for collapsed in [false, true] {
        let mut r = sample();
        r.set_collapsed(collapsed);
        let mut seen = vec![];
        for _ in 0..r.rows() {
            assert_eq!(r.key(&KeyName::Down), Outcome::Moved);
            seen.push(r.focused().unwrap());
        }
        assert_eq!(seen, order(&r), "collapsed: {collapsed}");
        // Down at the end stays on the last row; the keys do not wrap.
        r.key(&KeyName::Down);
        assert_eq!(r.focused(), Some(COLLAPSE));
        let mut back = vec![];
        for _ in 0..r.rows() {
            back.push(r.focused().unwrap());
            r.key(&KeyName::Up);
        }
        back.reverse();
        assert_eq!(back, order(&r));
        assert_eq!(r.focused(), Some(HOME));
    }
}

#[test]
fn home_and_end_go_to_the_ends_and_a_first_up_or_down_starts_at_the_nearer_end() {
    let mut r = sample();
    r.key(&KeyName::End);
    assert_eq!(r.focused(), Some(COLLAPSE));
    r.key(&KeyName::Home);
    assert_eq!(r.focused(), Some(HOME));
    r.focus(None);
    r.key(&KeyName::Up);
    assert_eq!(r.focused(), Some(COLLAPSE));
    r.focus(None);
    r.key(&KeyName::Down);
    assert_eq!(r.focused(), Some(HOME));
    arrows(&mut r, KeyName::Down, 2);
    assert_eq!(r.focused(), Some(HISTORY));
}

#[test]
fn arrows_move_the_keyboard_but_not_the_selection_and_enter_and_space_take_the_row() {
    let mut r = sample();
    r.set_selected(HOME);
    arrows(&mut r, KeyName::Down, 2);
    assert_eq!(r.focused(), Some(PROGRAMS));
    assert_eq!(r.selected(), Some(HOME));
    assert_eq!(r.key(&KeyName::Enter), Outcome::Chose(PROGRAMS));
    assert_eq!(r.selected(), Some(PROGRAMS));
    r.key(&KeyName::Down);
    assert_eq!(r.key(&KeyName::Space), Outcome::Chose(HISTORY));
    assert_eq!(r.selected(), Some(HISTORY));
    assert_eq!(r.key(&KeyName::Tab), Outcome::Ignored);
    r.focus(None);
    assert_eq!(r.key(&KeyName::Enter), Outcome::Ignored);
    assert_eq!(r.key(&KeyName::Space), Outcome::Ignored);
}

#[test]
fn a_rail_with_no_rows_ignores_every_key_and_nothing_is_focused() {
    let mut r = Rail::new(vec![]);
    for k in [
        KeyName::Up,
        KeyName::Down,
        KeyName::Home,
        KeyName::End,
        KeyName::Enter,
    ] {
        assert_eq!(r.key(&k), Outcome::Ignored);
    }
    assert_eq!(r.focused(), None);
}

// ---- collapsing ----

#[test]
fn collapsing_and_expanding_keep_the_selection_and_the_focus() {
    let mut r = sample();
    r.set_selected(PROGRAMS);
    r.focus(Some(HISTORY));
    for collapsed in [true, false, true] {
        r.set_collapsed(collapsed);
        assert_eq!(r.collapsed(), collapsed);
        assert_eq!(r.selected(), Some(PROGRAMS));
        assert_eq!(r.focused(), Some(HISTORY));
    }
    // The same through the collapse row, by key, which moves the keyboard to nothing else.
    r.focus(Some(COLLAPSE));
    assert_eq!(r.key(&KeyName::Enter), Outcome::Collapsed(false));
    assert_eq!(r.selected(), Some(PROGRAMS));
    assert_eq!(r.focused(), Some(COLLAPSE));
}

#[test]
fn the_rows_are_in_the_same_places_down_the_rail_in_both_states() {
    let r = sample();
    let wide = r.layout(area(200.0), &look());
    let narrow = r.layout(area(64.0), &look());
    for (a, b) in wide.iter().zip(&narrow) {
        assert_eq!((a.y, a.h), (b.y, b.h));
    }
}

/// A frame of `anim` at `clock`'s time.
fn frame(anim: &mut Animator, clock: &ManualClock) {
    anim.end_frame();
    anim.begin_frame(clock.now());
}

#[test]
fn the_width_is_the_wide_measure_expanded_and_the_narrow_one_collapsed_at_rest() {
    let mut r = sample();
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.begin_frame(clock.now());
    assert_eq!(r.width(&mut anim, &look()), 200.0);
    assert_eq!(r.rest_width(&look()), 200.0);
    r.set_collapsed(true);
    assert_eq!(r.rest_width(&look()), 64.0);
}

#[test]
fn the_width_moves_between_the_measures_and_arrives_when_animations_are_on() {
    let mut r = sample();
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.begin_frame(clock.now());
    assert_eq!(r.width(&mut anim, &look()), 200.0);
    r.set_collapsed(true);
    let mut last = 200.0;
    let mut between = 0;
    for _ in 0..40 {
        clock.advance_ms(16);
        frame(&mut anim, &clock);
        let w = r.width(&mut anim, &look());
        assert!((64.0..=200.0).contains(&w), "{w}");
        assert!(w <= last + 0.001, "the width only narrows on its way");
        if w > 64.5 && w < 199.5 {
            between += 1;
        }
        last = w;
    }
    assert!(
        between >= 2,
        "it was seen between the measures on {between} frames"
    );
    assert_eq!(last, 64.0);
    // And back out again.
    r.set_collapsed(false);
    // The frame that sees the change still has the old width; the next one is on its way.
    clock.advance_ms(16);
    frame(&mut anim, &clock);
    assert_eq!(r.width(&mut anim, &look()), 64.0);
    clock.advance_ms(48);
    frame(&mut anim, &clock);
    let w = r.width(&mut anim, &look());
    assert!(w > 64.0 && w < 200.0, "{w}");
    for _ in 0..40 {
        clock.advance_ms(16);
        frame(&mut anim, &clock);
    }
    assert_eq!(r.width(&mut anim, &look()), 200.0);
}

#[test]
fn the_width_jumps_with_animations_off_by_the_system_or_by_the_policy() {
    for off in 0..2 {
        let mut r = sample();
        let clock = ManualClock::new();
        let mut anim = Animator::new();
        if off == 0 {
            anim.set_system_reduced(true);
        } else {
            anim.set_policy(Policy::Never);
        }
        anim.begin_frame(clock.now());
        assert_eq!(r.width(&mut anim, &look()), 200.0);
        r.set_collapsed(true);
        clock.advance_ms(16);
        frame(&mut anim, &clock);
        assert_eq!(r.width(&mut anim, &look()), 64.0, "case {off}");
        assert!(anim.end_frame().is_none(), "nothing asks for a frame");
        r.set_collapsed(false);
        clock.advance_ms(16);
        frame(&mut anim, &clock);
        assert_eq!(r.width(&mut anim, &look()), 200.0);
    }
}

#[test]
fn two_rails_on_one_animator_move_on_their_own_names() {
    let mut a = sample().with_id("left");
    let b = sample().with_id("right");
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.begin_frame(clock.now());
    assert_eq!(a.width(&mut anim, &look()), 200.0);
    assert_eq!(b.width(&mut anim, &look()), 200.0);
    a.set_collapsed(true);
    clock.advance_ms(16);
    frame(&mut anim, &clock);
    assert_eq!(a.width(&mut anim, &look()), 200.0);
    clock.advance_ms(48);
    frame(&mut anim, &clock);
    assert!(a.width(&mut anim, &look()) < 200.0);
    assert_eq!(b.width(&mut anim, &look()), 200.0);
}

// ---- tips ----

#[test]
fn an_expanded_rail_has_no_tip_and_a_collapsed_one_names_the_row_with_label_and_shortcut() {
    let mut r = sample();
    let a = area(64.0);
    assert_eq!(r.tip(a, &look(), HOME), None);
    r.set_collapsed(true);
    let tip = r.tip(a, &look(), HOME).unwrap();
    assert_eq!(tip.id, HOME);
    assert_eq!(tip.label, "Home");
    assert_eq!(tip.shortcut, "Ctrl+1");
    let row = r.layout(a, &look())[0];
    assert_eq!(
        (tip.anchor.y, tip.anchor.h, tip.anchor.x),
        (row.y, row.h, row.x)
    );
    assert!(
        tip.anchor.right() >= a.right(),
        "the anchor reaches the rail's edge"
    );
    assert_eq!(r.tip(a, &look(), PROGRAMS).unwrap().shortcut, "");
    // A collapsed row draws no count, so its tip carries it, as the accessible name does.
    assert_eq!(r.tip(a, &look(), PROGRAMS).unwrap().label, "Programs, 27");
    assert_eq!(r.tip(a, &look(), HISTORY).unwrap().label, "History, 3");
    assert_eq!(r.tip(a, &look(), 99), None);
}

#[test]
fn the_collapse_row_names_what_it_will_do() {
    let mut r = sample();
    assert_eq!(r.label_of(COLLAPSE), Some("Collapse"));
    r.set_collapsed(true);
    assert_eq!(
        r.tip(area(64.0), &look(), COLLAPSE).unwrap().label,
        "Expand"
    );
    assert_eq!(Rail::new(vec![]).label_of(COLLAPSE), None);
}

#[test]
fn a_collapsed_rail_shows_a_tip_on_hover_and_on_keyboard_focus_and_hover_wins() {
    let mut r = sample();
    r.set_collapsed(true);
    let a = area(64.0);
    assert_eq!(r.tip_shown(a, &look()), None);
    r.key(&KeyName::Down);
    r.key(&KeyName::Down);
    assert_eq!(r.tip_shown(a, &look()).unwrap().id, PROGRAMS);
    let rects = r.layout(a, &look());
    r.hover(a, &look(), rects[2].cx(), rects[2].cy());
    assert_eq!(r.tip_shown(a, &look()).unwrap().id, HISTORY);
    r.leave();
    assert_eq!(r.tip_shown(a, &look()).unwrap().id, PROGRAMS);
    r.focus(None);
    assert_eq!(r.tip_shown(a, &look()), None);
    // Every row has one by keyboard.
    for _ in 0..r.rows() {
        r.key(&KeyName::Down);
        assert!(r.tip_shown(a, &look()).is_some());
    }
    r.set_collapsed(false);
    assert_eq!(r.tip_shown(a, &look()), None);
}

#[test]
fn a_tip_is_placed_beside_the_rail_and_a_hopeless_window_gives_none() {
    let mut r = sample();
    r.set_collapsed(true);
    let a = area(64.0);
    let tip = r.tip(a, &look(), HISTORY).unwrap();
    let mut bmp = Bitmap::new(400, 400);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let placed = tip.place(&mut p, 400.0, 400.0);
    let rc = placed.rect();
    assert!(rc.x >= a.right(), "the bubble clears the rail");
    assert!(rc.w > 0.0);
    let none = tip.place(&mut p, f32::NAN, 400.0);
    assert_eq!(none.rect().w, 0.0);
}

// ---- drawing ----

#[test]
fn the_selected_row_has_the_on_fill_and_the_accent_rule_and_others_have_the_pane() {
    for pal in [&LIGHT, &DARK] {
        let mut r = sample();
        r.set_selected(HELP);
        let a = area(200.0);
        let bmp = drawn(&r, pal, a, &look(), 1.0);
        let (x, y) = quiet(&r, a, HELP);
        assert_eq!(px(&bmp, x, y), pal.on);
        let row = r.layout(a, &look())[r.index_of(HELP).unwrap()];
        assert_eq!(px(&bmp, row.x + 1.0, row.cy()), pal.accent, "the rule");
        let (x, y) = quiet(&r, a, SETTINGS);
        assert_eq!(px(&bmp, x, y), pal.pane);
    }
}

#[test]
fn under_a_high_contrast_palette_the_selected_row_uses_the_selected_pair() {
    for pal in [&HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
        let (fill, ink) = tokens::selected(pal, false);
        assert_eq!(fill, pal.accent);
        let mut r = sample();
        r.set_selected(HELP);
        let a = area(200.0);
        let bmp = drawn(&r, pal, a, &look(), 1.0);
        let (x, y) = quiet(&r, a, HELP);
        assert_eq!(px(&bmp, x, y), fill);
        assert_ne!(px(&bmp, x, y), pal.on);
        // The rule would vanish in the accent, so it is the ink.
        let row = r.layout(a, &look())[r.index_of(HELP).unwrap()];
        assert_eq!(px(&bmp, row.x + 5.0, row.cy()), ink);
        assert!(contrast(ink, fill) >= 4.5);
    }
}

#[test]
fn text_and_icons_keep_their_contrast_in_all_four_palettes_on_their_fills() {
    for pal in [&LIGHT, &DARK, &HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
        let (fill, ink) = tokens::selected(pal, false);
        assert!(
            contrast(ink, fill) >= 4.5,
            "selected row, dark: {}",
            pal.dark
        );
        for under in [pal.pane, pal.hover, pal.press] {
            assert!(contrast(pal.text, under) >= 4.5);
        }
    }
}

#[test]
fn over_a_wash_the_text_and_icon_colours_read_on_every_row_at_4_5_and_3() {
    for pal in [&LIGHT, &DARK, &HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
        let wash = Background::Wash {
            top: pal.title,
            bottom: pal.page,
        };
        let l = Look {
            background: wash,
            ..look()
        };
        let mut r = sample();
        r.set_selected(PROGRAMS);
        let a = area(200.0);
        let bmp = drawn(&r, pal, a, &l, 1.0);
        let rects = r.layout(a, &l);
        for (k, row) in rects.iter().enumerate() {
            let id = r.id_at(k).unwrap();
            // What is behind the row's text is read from the picture, left of the rows where
            // nothing but the wash is drawn.
            let (bg, ink) = if r.selected() == Some(id) {
                tokens::selected(pal, false)
            } else {
                (px(&bmp, 3.0, row.cy()), pal.text)
            };
            assert!(
                contrast(ink, bg) >= 4.5,
                "text of row {k}, dark: {}",
                pal.dark
            );
            assert!(contrast(ink, bg) >= 3.0, "icon of row {k}");
        }
        // The wash is a wash: the top and the bottom differ unless the palette's two are alike.
        if pal.title != pal.page {
            assert_ne!(px(&bmp, 3.0, 1.0), px(&bmp, 3.0, 398.0));
        }
    }
}

#[test]
fn the_wash_is_drawn_as_the_painters_gradient_and_flat_is_one_colour() {
    let a = area(200.0);
    let (top, bottom) = ([200, 220, 255], [20, 30, 60]);
    let r = Rail::new(vec![]);
    let l = Look {
        background: Background::Wash { top, bottom },
        ..look()
    };
    let got = drawn(&r, &LIGHT, a, &l, 1.0);
    let mut want = Bitmap::new(200, 400);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut want, &mut gfx, 1.0);
    p.gradient(a, 0.0, top, bottom, Along::Y, 1.0);
    assert_eq!(got.pixels, want.pixels);

    let flat = Look {
        background: Background::Flat([9, 8, 7]),
        ..look()
    };
    let got = drawn(&r, &LIGHT, a, &flat, 1.0);
    assert!(
        got.pixels
            .chunks(4)
            .all(|c| [c[2], c[1], c[0]] == [9, 8, 7])
    );

    let none = drawn(&r, &LIGHT, a, &look(), 1.0);
    assert!(
        none.pixels
            .chunks(4)
            .all(|c| [c[2], c[1], c[0]] == LIGHT.pane)
    );
}

#[test]
fn hover_and_press_fills_are_the_palettes_and_the_selected_row_keeps_its_own() {
    for pal in [&LIGHT, &DARK, &HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
        let a = area(200.0);
        let rects = sample().layout(a, &look());
        let mut r = sample();
        r.hover(a, &look(), rects[0].cx(), rects[0].cy());
        let (x, y) = quiet(&r, a, HOME);
        assert_eq!(px(&drawn(&r, pal, a, &look(), 1.0), x, y), pal.hover);
        r.press(a, &look(), rects[0].cx(), rects[0].cy());
        assert_eq!(px(&drawn(&r, pal, a, &look(), 1.0), x, y), pal.press);
        r.cancel();
        r.set_selected(HOME);
        let (fill, _) = tokens::selected(pal, false);
        assert_eq!(px(&drawn(&r, pal, a, &look(), 1.0), x, y), fill);
    }
}

#[test]
fn a_collapsed_rail_draws_no_labels_and_an_expanded_one_does() {
    let a = area(64.0);
    let mut r = Rail::new(vec![Item::new(1, glyph::SIDEBAR, "Programs")]);
    r.set_collapsed(true);
    let bmp = drawn(&r, &LIGHT, a, &look(), 1.0);
    // Right of the icon, where the label would start, the row is only the pane.
    let row = r.layout(a, &look())[0];
    for x in (row.x + 36.0) as u32..(row.right() - 1.0) as u32 {
        assert_eq!(px(&bmp, x as f32, row.cy()), LIGHT.pane, "x = {x}");
    }
    // Wide, the same row has some pixel of text.
    r.set_collapsed(false);
    let wide = drawn(&r, &LIGHT, area(200.0), &look(), 1.0);
    let row = r.layout(area(200.0), &look())[0];
    let inked = (row.x as u32 + 36..row.right() as u32 - 10)
        .flat_map(|x| (row.y as u32..row.bottom() as u32).map(move |y| (x, y)))
        .any(|(x, y)| px(&wide, x as f32, y as f32) != LIGHT.pane);
    assert!(inked);
}

#[test]
fn a_rail_on_its_way_hides_its_labels_past_half_and_keeps_the_icons_where_they_are() {
    let mut r = sample();
    r.set_collapsed(true);
    let l = look();
    let half = (l.wide + l.narrow) / 2.0;
    let labelled = drawn(&r, &LIGHT, area(half + 5.0), &l, 1.0);
    let bare = drawn(&r, &LIGHT, area(half - 5.0), &l, 1.0);
    let row = r.layout(area(half), &l)[0];
    let label_x = (row.x + 36.0) as u32;
    let any_ink = |b: &Bitmap| {
        (label_x..label_x + 20).any(|x| {
            (row.y as u32..row.bottom() as u32).any(|y| px(b, x as f32, y as f32) != LIGHT.pane)
        })
    };
    assert!(any_ink(&labelled));
    assert!(!any_ink(&bare));
    // The icon's columns are the same in both.
    let icon_cols = |b: &Bitmap| -> Vec<[u8; 3]> {
        (row.x as u32..row.x as u32 + 34)
            .map(|x| px(b, x as f32, row.cy()))
            .collect()
    };
    assert_eq!(icon_cols(&labelled), icon_cols(&bare));
}

/// How many pixels of `bmp` inside `rc` are exactly `c`.
fn count_in(bmp: &Bitmap, rc: Rect, c: [u8; 3]) -> usize {
    (rc.x as u32..rc.right() as u32)
        .flat_map(|x| (rc.y as u32..rc.bottom() as u32).map(move |y| (x, y)))
        .filter(|&(x, y)| px(bmp, x as f32, y as f32) == c)
        .count()
}

#[test]
fn an_accent_count_is_a_filled_pill_beside_an_expanded_label_and_no_count_shows_on_a_collapsed_icon()
 {
    let mut r = Rail::new(vec![
        Item::new(1, glyph::SIDEBAR, "Programs"),
        Item::new(2, glyph::SIDEBAR, "Programs").badge(Badge::accent(7)),
    ]);
    let a = area(200.0);
    let bmp = drawn(&r, &LIGHT, a, &look(), 1.0);
    let rects = r.layout(a, &look());
    assert_eq!(count_in(&bmp, rects[0], LIGHT.accent), 0);
    assert!(count_in(&bmp, rects[1], LIGHT.accent) > 0);
    let muted = Rail::new(vec![
        Item::new(2, glyph::SIDEBAR, "Programs").badge(Badge::muted(7)),
    ]);
    assert_ne!(
        drawn(&muted, &LIGHT, a, &look(), 1.0).pixels,
        drawn(&r, &LIGHT, a, &look(), 1.0).pixels
    );
    // Collapsed, by default, nothing is drawn for the count: the row with a count and the row
    // without are the same drawing, whatever the count's kind and size.
    r.set_collapsed(true);
    let a = area(64.0);
    let rects = r.layout(a, &look());
    let bmp = drawn(&r, &LIGHT, a, &look(), 1.0);
    assert_eq!(count_in(&bmp, rects[1], LIGHT.accent), 0);
    for count in [7, 27, 12_345] {
        let mut c = Rail::new(vec![
            Item::new(1, glyph::SIDEBAR, "Programs").badge(Badge::accent(count)),
        ]);
        c.set_collapsed(true);
        let bare = Rail::new(vec![Item::new(1, glyph::SIDEBAR, "Programs")]);
        let mut bare = bare;
        bare.set_collapsed(true);
        assert_eq!(
            drawn(&c, &LIGHT, a, &look(), 1.0).pixels,
            drawn(&bare, &LIGHT, a, &look(), 1.0).pixels,
            "count {count}"
        );
    }
}

#[test]
fn the_corner_badge_on_a_collapsed_icon_is_an_option() {
    let mut r = Rail::new(vec![
        Item::new(1, glyph::SIDEBAR, "Programs"),
        Item::new(2, glyph::SIDEBAR, "Programs").badge(Badge::accent(27)),
    ]);
    r.set_collapsed(true);
    let a = area(64.0);
    let on = Look {
        collapsed_badges: true,
        ..look()
    };
    let rects = r.layout(a, &on);
    let bmp = drawn(&r, &LIGHT, a, &on, 1.0);
    assert_eq!(count_in(&bmp, rects[0], LIGHT.accent), 0);
    assert!(
        count_in(&bmp, rects[1], LIGHT.accent) > 0,
        "the corner badge is accent"
    );
    assert_ne!(bmp.pixels, drawn(&r, &LIGHT, a, &look(), 1.0).pixels);
    // The same badge is what the toolkit's corner badge puts over the icon.
    let icon_cx = rects[1].x + (on.narrow - 2.0 * on.pad) / 2.0;
    let row_cy = rects[1].cy();
    let with = |l: &Look| drawn(&r, &LIGHT, a, l, 1.0);
    let (b_on, b_off) = (with(&on), with(&look()));
    let differs = (-10..12).any(|d| {
        px(&b_on, icon_cx + d as f32, row_cy - 6.0) != px(&b_off, icon_cx + d as f32, row_cy - 6.0)
    });
    assert!(differs, "the badge reaches the icon's neighbourhood");
}

/// The pixels in the right-hand part of an expanded row that are not the row's own fill.
fn inked_right(bmp: &Bitmap, rc: Rect, fill: [u8; 3]) -> usize {
    let part = Rect::new(rc.right() - 40.0, rc.y, 40.0, rc.h);
    (part.x as u32..part.right() as u32)
        .flat_map(|x| (part.y as u32..part.bottom() as u32).map(move |y| (x, y)))
        .filter(|&(x, y)| px(bmp, x as f32, y as f32) != fill)
        .count()
}

#[test]
fn a_muted_count_is_plain_text_with_no_fill_or_frame_and_the_pill_is_an_option() {
    let r = Rail::new(vec![
        Item::new(1, glyph::SIDEBAR, "Programs").badge(Badge::muted(27)),
    ]);
    let a = area(200.0);
    let row = r.layout(a, &look())[0];
    let bmp = drawn(&r, &LIGHT, a, &look(), 1.0);
    assert_ne!(LIGHT.field, LIGHT.pane);
    assert!(inked_right(&bmp, row, LIGHT.pane) > 0, "the count is drawn");
    // Opted in, the framed pill is back.
    let pill = Look {
        count_pill: true,
        ..look()
    };
    let old = drawn(&r, &LIGHT, a, &pill, 1.0);
    let (fill, frame) = (
        count_in(&old, row, LIGHT.field),
        count_in(&old, row, LIGHT.line),
    );
    assert!(fill > 0, "the pill's fill");
    assert!(frame > 0, "the pill's frame");
    // Plain text: no pill fill and no frame. An edge pixel of the digits can land on either
    // colour by chance (one did on macOS's font), so the test is against the pill's own count,
    // not zero: a fill or frame puts dozens of such pixels in the row.
    assert!(count_in(&bmp, row, LIGHT.field) * 4 < fill, "no pill fill");
    assert!(count_in(&bmp, row, LIGHT.line) * 4 < frame, "no frame");
    // An accent count is a filled pill by default and the option changes nothing for it.
    let accent = Rail::new(vec![
        Item::new(1, glyph::SIDEBAR, "Programs").badge(Badge::accent(27)),
    ]);
    assert!(count_in(&drawn(&accent, &LIGHT, a, &look(), 1.0), row, LIGHT.accent) > 0);
    assert_eq!(
        drawn(&accent, &LIGHT, a, &look(), 1.0).pixels,
        drawn(&accent, &LIGHT, a, &pill, 1.0).pixels
    );
}

#[test]
fn muted_counts_of_different_lengths_end_on_one_right_edge() {
    let r = Rail::new(vec![
        Item::new(1, glyph::SIDEBAR, "A").badge(Badge::muted(7)),
        Item::new(2, glyph::SIDEBAR, "B").badge(Badge::muted(12_345)),
    ]);
    let a = area(200.0);
    let bmp = drawn(&r, &LIGHT, a, &look(), 1.0);
    let rects = r.layout(a, &look());
    // The right-most column with any ink in each row's count area, scanning in from the row's
    // right edge, is the same to a pixel or two (antialiasing and side bearings).
    let edge = |rc: Rect| {
        (rc.x as u32 + 60..rc.right() as u32)
            .rev()
            .find(|&x| {
                (rc.y as u32..rc.bottom() as u32)
                    .any(|y| px(&bmp, x as f32, y as f32) != LIGHT.pane)
            })
            .unwrap()
    };
    let (e0, e1) = (edge(rects[0]), edge(rects[1]));
    assert!(e0.abs_diff(e1) <= 2, "{e0} vs {e1}");
    assert!(e0 as f32 <= rects[0].right() - 10.0);
}

#[test]
fn the_collapse_row_is_the_folds_height_and_muted_and_the_old_row_is_an_option() {
    let r = sample();
    let a = area(200.0);
    let l = look();
    let rects = r.layout(a, &l);
    let fold = rects[5];
    assert_eq!(fold.h, 30.0);
    assert_eq!(fold.bottom(), 400.0 - l.pad);
    // Hits and keys are the same rows: the fold row is found by its own middle only.
    assert_eq!(r.hit(a, &l, fold.cx(), fold.cy()), Some(COLLAPSE));
    assert_eq!(r.hit(a, &l, fold.cx(), fold.y - 1.0 - 4.0), Some(SETTINGS));
    // Its ink is the muted one, and the text ink with the option off.
    let ink_of = |l: &Look| {
        let bmp = drawn(&r, &LIGHT, a, l, 1.0);
        let icon_cx = fold.x + (l.narrow - 2.0 * l.pad) / 2.0;
        (-8..9)
            .flat_map(|dx| (-8..9).map(move |dy| (dx, dy)))
            .map(|(dx, dy)| px(&bmp, icon_cx + dx as f32, fold.cy() + dy as f32))
            .min_by_key(|c| c.iter().map(|&v| u32::from(v)).sum::<u32>())
            .unwrap()
    };
    let muted = ink_of(&l);
    let plain = ink_of(&Look {
        fold_muted: false,
        ..l
    });
    assert_ne!(muted, plain);
    assert!(contrast(muted, LIGHT.pane) < contrast(plain, LIGHT.pane));
    // The old row: 36 high, in text.
    let old = Look {
        fold_h: 36.0,
        fold_muted: false,
        ..l
    };
    assert_eq!(r.layout(a, &old)[5].h, 36.0);
    // A taller fold row moves the foot rows up and a collapsed rail has the same rows.
    assert_eq!(
        r.layout(a, &old)[4].bottom() + old.gap,
        r.layout(a, &old)[5].y
    );
}

#[test]
fn the_keyboards_row_has_a_ring_and_the_others_do_not() {
    let a = area(200.0);
    let plain = drawn(&sample(), &LIGHT, a, &look(), 1.0);
    let mut r = sample();
    r.focus(Some(HELP));
    let ringed = drawn(&r, &LIGHT, a, &look(), 1.0);
    assert_ne!(plain.pixels, ringed.pixels);
    let away = r.layout(a, &look())[0];
    // The first row is untouched by the ring on the fourth.
    for y in away.y as u32..away.bottom() as u32 {
        for x in 0..200u32 {
            assert_eq!(
                px(&plain, x as f32, y as f32),
                px(&ringed, x as f32, y as f32)
            );
        }
    }
}

#[test]
fn the_row_height_and_radius_come_from_the_look() {
    let a = area(200.0);
    let mut r = sample();
    r.set_selected(HOME);
    let tall = Look {
        row_h: 50.0,
        ..look()
    };
    let bmp = drawn(&r, &LIGHT, a, &tall, 1.0);
    let row = r.layout(a, &tall)[0];
    assert_eq!(row.h, 50.0);
    assert_eq!(px(&bmp, row.right() - 4.0, row.y + 6.0), LIGHT.on);
    // A square row fills its corner and a round one does not.
    let square = Look {
        radius: 0.0,
        ..look()
    };
    let round = Look {
        radius: 18.0,
        ..look()
    };
    let corner = |l: &Look| {
        let row = r.layout(a, l)[0];
        px(
            &drawn(&r, &LIGHT, a, l, 1.0),
            row.right() - 1.0,
            row.y + 0.5,
        )
    };
    assert_eq!(corner(&square), LIGHT.on);
    assert_eq!(corner(&round), LIGHT.pane);
}

#[test]
fn drawing_at_a_scale_of_one_and_a_half_puts_the_same_fills_in_the_same_places() {
    let mut r = sample();
    r.set_selected(HOME);
    let a = area(200.0);
    let bmp = drawn(&r, &DARK, a, &look(), 1.5);
    let (x, y) = quiet(&r, a, HOME);
    assert_eq!(px(&bmp, x * 1.5, y * 1.5), DARK.on);
}

#[test]
fn nonsense_draws_nothing_and_does_not_panic() {
    let r = sample();
    for a in [
        Rect::new(f32::NAN, 0.0, 200.0, 400.0),
        Rect::new(0.0, 0.0, 0.0, 400.0),
        Rect::new(0.0, 0.0, 200.0, -5.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 400.0),
    ] {
        let mut bmp = Bitmap::new(200, 400);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        r.draw(&mut p, &LIGHT, a, &look());
        assert!(bmp.pixels.iter().all(|&b| b == bmp.pixels[0]), "{a:?}");
    }
    // A look full of nonsense draws as the default does.
    let l = Look {
        wide: f32::NAN,
        row_h: f32::NAN,
        ..look()
    };
    let a = area(200.0);
    assert_eq!(
        drawn(&r, &LIGHT, a, &l, 1.0).pixels,
        drawn(&r, &LIGHT, a, &look(), 1.0).pixels
    );
    // A rail too short for its rows still draws, clipped to its area.
    let _ = drawn(&r, &LIGHT, Rect::new(0.0, 0.0, 200.0, 60.0), &look(), 1.0);
}

#[test]
fn drawing_stays_inside_the_area_it_is_given() {
    let mut r = sample();
    r.set_selected(HOME);
    let a = Rect::new(20.0, 10.0, 200.0, 120.0);
    let mut bmp = Bitmap::new(300, 200);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.fill(Rect::new(0.0, 0.0, 300.0, 200.0), [1, 2, 3]);
    r.draw(&mut p, &LIGHT, a, &look());
    for y in 0..200u32 {
        for x in 0..300u32 {
            if !a.contains(x as f32 + 0.5, y as f32 + 0.5) {
                assert_eq!(px(&bmp, x as f32, y as f32), [1, 2, 3], "{x},{y}");
            }
        }
    }
}

/// Windows 11's Desert, a light contrast theme: its palette is not one of the toolkit's two.
fn desert() -> Palette {
    Tokens::from_system_colors(&SystemColors {
        window: rgb(0xfffaef),
        window_text: rgb(0x3d3d3d),
        highlight: rgb(0x903909),
        highlight_text: rgb(0xfff5e3),
        hot_light: rgb(0x1c5e75),
        gray_text: rgb(0x676767),
        button_face: rgb(0xfffaef),
        button_text: rgb(0x202020),
    })
    .palette
}

#[test]
fn a_system_contrast_palette_with_the_flag_selects_in_the_highlight_pair_and_without_it_does_not() {
    let pal = desert();
    assert_ne!(pal, HIGH_CONTRAST_LIGHT);
    let mut r = sample();
    r.set_selected(HELP);
    let a = area(200.0);
    let on = Look {
        high_contrast: true,
        ..look()
    };
    let (fill, ink) = tokens::selected(&pal, true);
    assert_eq!(fill, rgb(0x903909), "the system's Highlight");
    let row = r.layout(a, &on)[r.index_of(HELP).unwrap()];
    let bmp = drawn(&r, &pal, a, &on, 1.0);
    let (x, y) = quiet(&r, a, HELP);
    assert_eq!(px(&bmp, x, y), fill);
    assert_eq!(px(&bmp, row.x + 5.0, row.cy()), ink, "the rule is the ink");
    // Left off, the same palette gets the `on` fill, as before.
    let bmp = drawn(&r, &pal, a, &look(), 1.0);
    assert_eq!(px(&bmp, x, y), pal.on);
    assert_eq!(px(&bmp, row.x + 1.0, row.cy()), pal.accent);
}

#[test]
fn an_accent_count_on_a_row_selected_in_the_accent_is_drawn_inverted_so_its_pill_shows() {
    let pal = desert();
    let l = Look {
        high_contrast: true,
        ..look()
    };
    let a = area(200.0);
    let (fill, ink) = tokens::selected(&pal, true);
    let mut r = Rail::new(vec![
        Item::new(1, glyph::SIDEBAR, "Uninstall").badge(Badge::accent(7)),
        Item::new(2, glyph::SIDEBAR, "Other"),
    ]);
    r.set_selected(1);
    let bmp = drawn(&r, &pal, a, &l, 1.0);
    let row = r.layout(a, &l)[0];
    // The pill's right end, inside its first pixels, is the ink; the row's fill is beside it.
    let right = row.right() - 10.0;
    let inked = |bmp: &Bitmap| px(bmp, right - 3.0, row.cy());
    assert_eq!(inked(&bmp), ink, "the pill is filled with the ink");
    assert_eq!(px(&bmp, right + 4.0, row.cy()), fill);
    // Not selected, the same count is the accent's pill.
    r.set_selected(2);
    let bmp = drawn(&r, &pal, a, &l, 1.0);
    assert_eq!(inked(&bmp), pal.accent);
}

#[test]
fn an_expanding_rail_hides_its_labels_and_pills_until_past_half_like_a_collapsing_one() {
    let l = look();
    let half = (l.wide + l.narrow) / 2.0;
    for collapsed in [true, false] {
        let mut r = sample();
        r.set_collapsed(collapsed);
        let labelled = drawn(&r, &LIGHT, area(half + 5.0), &l, 1.0);
        let bare = drawn(&r, &LIGHT, area(half - 5.0), &l, 1.0);
        let at_rest = {
            let mut c = sample();
            c.set_collapsed(true);
            drawn(&c, &LIGHT, area(half - 5.0), &l, 1.0)
        };
        // Below half way the drawing is the collapsed rail's, whichever way it is going, so a
        // count is the corner badge and no pill covers an icon.
        assert_eq!(bare.pixels, at_rest.pixels, "collapsed = {collapsed}");
        assert_ne!(labelled.pixels, bare.pixels);
    }
}

#[test]
fn drawn_ink_reads_on_a_wash_at_4_5_on_every_row_in_the_designs_bold_wash_too() {
    for pal in [&LIGHT, &DARK, &HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
        let washes = [
            (pal.title, pal.page),
            (mix(pal.title, pal.accent, 0.22), pal.title),
        ];
        for (top, bottom) in washes {
            let l = Look {
                background: Background::Wash { top, bottom },
                ..look()
            };
            let mut r = sample();
            r.set_selected(PROGRAMS);
            let a = area(200.0);
            let bmp = drawn(&r, pal, a, &l, 1.0);
            for (k, row) in r.layout(a, &l).iter().enumerate() {
                let selected = r.selected() == r.id_at(k);
                let bg = if selected {
                    tokens::selected(pal, false).0
                } else {
                    px(&bmp, 3.0, row.cy())
                };
                // The most contrasting pixel of the icon's box and of the label's span, read
                // from the drawing: what was drawn, not what the palette says.
                let cx = row.x + (l.narrow - 2.0 * l.pad) / 2.0;
                let best = |x0: f32, x1: f32| {
                    (x0 as u32..x1 as u32)
                        .flat_map(|x| {
                            (row.y as u32 + 2..row.bottom() as u32 - 2).map(move |y| (x, y))
                        })
                        .map(|(x, y)| contrast(px(&bmp, x as f32, y as f32), bg))
                        .fold(0.0_f32, f32::max)
                };
                let icon = best(cx - 7.0, cx + 7.0);
                let label = best(cx + 19.0, row.right() - 40.0);
                assert!(icon >= 4.5, "icon of row {k}, dark {}: {icon}", pal.dark);
                assert!(label >= 4.5, "label of row {k}, dark {}: {label}", pal.dark);
            }
        }
    }
}

#[test]
fn tab_into_the_rail_lands_on_the_selected_row_else_the_first_and_tab_out_lets_go_in_both_states() {
    for collapsed in [false, true] {
        let mut r = sample();
        r.set_collapsed(collapsed);
        assert_eq!(r.key(&KeyName::Enter), Outcome::Ignored, "no keyboard yet");
        r.enter();
        assert_eq!(r.focused(), Some(HOME), "no selection: the first row");
        r.focus(None);
        r.set_selected(HISTORY);
        r.enter();
        assert_eq!(r.focused(), Some(HISTORY));
        assert_eq!(r.key(&KeyName::Enter), Outcome::Chose(HISTORY));
        r.focus(None);
        assert_eq!(r.focused(), None);
        let mut empty = Rail::new(vec![]);
        empty.enter();
        assert_eq!(empty.focused(), None);
    }
}

#[test]
fn a_collapse_leaves_the_hover_for_the_caller_to_ask_again_at_the_new_width() {
    let mut r = sample();
    let l = look();
    let a = area(200.0);
    let row = r.layout(a, &l)[r.index_of(COLLAPSE).unwrap()];
    r.hover(a, &l, row.cx(), row.cy());
    r.press(a, &l, row.cx(), row.cy());
    assert_eq!(
        r.release(a, &l, row.cx(), row.cy()),
        Outcome::Collapsed(true)
    );
    // The caller asks again with the same point at the narrow width: the pointer is off the rail.
    let narrow = area(64.0);
    r.hover(narrow, &l, row.cx(), row.cy());
    assert_eq!(r.hovered(), None);
}

// ---- accessibility ----

#[cfg(feature = "a11y")]
mod a11y_tests {
    use super::*;
    use crate::a11y::{Tree, window};
    use accesskit::Role;

    fn built(r: &Rail) -> (accesskit::TreeUpdate, RailNodes) {
        let root = crate::a11y::id("Window");
        let mut tree = Tree::new(root);
        tree.begin();
        let nodes = r.a11y(&mut tree, "Navigation", "Rail", area(200.0), &look());
        let mut kids = vec![nodes.list];
        kids.extend(nodes.collapse);
        tree.add(root, window("Purge", 1.0, kids));
        (tree.end(root), nodes)
    }

    fn node(u: &accesskit::TreeUpdate, id: accesskit::NodeId) -> &accesskit::Node {
        &u.nodes.iter().find(|(i, _)| *i == id).expect("the node").1
    }

    #[test]
    fn the_rail_is_a_tab_list_of_tabs_named_with_their_counts() {
        let mut r = sample();
        r.set_selected(PROGRAMS);
        let (u, nodes) = built(&r);
        let list = node(&u, nodes.list);
        assert_eq!(list.role(), Role::TabList);
        assert_eq!(list.label(), Some("Navigation"));
        let tabs: Vec<_> = list.children().iter().map(|&c| node(&u, c)).collect();
        assert_eq!(tabs.len(), 5);
        assert!(tabs.iter().all(|t| t.role() == Role::Tab));
        let names: Vec<_> = tabs.iter().map(|t| t.label().unwrap()).collect();
        assert_eq!(
            names,
            ["Home", "Programs, 27", "History, 3", "Help", "Settings"]
        );
        let chosen: Vec<_> = tabs.iter().map(|t| t.is_selected() == Some(true)).collect();
        assert_eq!(chosen, [false, true, false, false, false]);
    }

    #[test]
    fn a_big_count_is_read_with_its_separators_and_the_collapse_row_is_a_button_by_what_it_does() {
        let mut r = sample();
        r.set_badge(HOME, Some(Badge::muted(12_345)));
        let (u, nodes) = built(&r);
        let first = node(&u, node(&u, nodes.list).children()[0]);
        assert!(first.label().unwrap().starts_with("Home, 12"));
        let c = node(&u, nodes.collapse.unwrap());
        assert_eq!(c.role(), Role::Button);
        assert_eq!(c.label(), Some("Collapse"));
        r.set_collapsed(true);
        let (u, nodes) = built(&r);
        assert_eq!(node(&u, nodes.collapse.unwrap()).label(), Some("Expand"));
        let (u, nodes) = built(&Rail::new(vec![Item::new(1, glyph::SIDEBAR, "One")]));
        assert_eq!(nodes.collapse, None);
        assert_eq!(node(&u, nodes.list).children().len(), 1);
    }

    #[test]
    fn the_focused_row_has_a_node_in_the_tree_that_maps_back_to_its_id() {
        let mut r = sample();
        r.set_selected(PROGRAMS);
        assert_eq!(built(&r).1.focus, None, "no keyboard, no focus node");
        for id in [HOME, HELP, COLLAPSE] {
            r.focus(Some(id));
            let root = crate::a11y::id("Window");
            let mut tree = Tree::new(root);
            tree.begin();
            let nodes = r.a11y(&mut tree, "Navigation", "Rail", area(200.0), &look());
            let mut kids = vec![nodes.list];
            kids.extend(nodes.collapse);
            tree.add(root, window("Purge", 1.0, kids));
            let focus = nodes.focus.expect("the focused row's node");
            let u = tree.end(focus);
            assert_eq!(u.focus, focus);
            assert!(u.nodes.iter().any(|(i, _)| *i == focus));
            assert_eq!(r.a11y_node("Rail", id), Some(focus));
            assert_eq!(r.a11y_row("Rail", focus), Some(id));
        }
        assert_eq!(r.a11y_node("Rail", 99), None);
        assert_eq!(r.a11y_row("Rail", crate::a11y::id("elsewhere")), None);
        // A tab's id is the list's item id, so the toolkit's own mapping finds the row too.
        let tab = r.a11y_node("Rail", PROGRAMS).unwrap();
        assert_eq!(
            tab,
            crate::a11y::item_id(crate::a11y::id("Rail"), PROGRAMS as usize)
        );
        let no_collapse = Rail::new(vec![Item::new(1, glyph::SIDEBAR, "One")]);
        assert_eq!(no_collapse.a11y_node("Rail", COLLAPSE), None);
    }

    #[test]
    fn the_collapse_button_says_whether_the_rail_is_expanded() {
        let mut r = sample();
        let (u, nodes) = built(&r);
        assert_eq!(node(&u, nodes.collapse.unwrap()).is_expanded(), Some(true));
        r.set_collapsed(true);
        let (u, nodes) = built(&r);
        assert_eq!(node(&u, nodes.collapse.unwrap()).is_expanded(), Some(false));
    }

    #[test]
    fn an_empty_rail_gives_an_empty_tab_list() {
        let (u, nodes) = built(&Rail::new(vec![]));
        assert!(node(&u, nodes.list).children().is_empty());
    }
}

// ---- the sheets ----

/// One panel of a sheet: the rail at `(ox, oy)` on a page, with a few lines beside it, and the
/// collapsed rail's tip when a row is hovered or on the keyboard.
fn sheet_panel(
    p: &mut Painter,
    pal: &Palette,
    r: &mut Rail,
    (ox, oy): (f32, f32),
    l: &Look,
    hover: Option<u32>,
) {
    let w = r.rest_width(l);
    let page = Rect::new(ox, oy, 330.0, 300.0);
    p.fill(page, pal.page);
    let a = Rect::new(ox, oy, w, 300.0);
    if let Some(id) = hover {
        let row = r.layout(a, l)[r.index_of(id).unwrap()];
        r.hover(a, l, row.cx(), row.cy());
    }
    r.draw(p, pal, a, l);
    let x = ox + w + 20.0;
    p.text(
        Face::Semibold,
        15.0,
        x,
        oy + 30.0,
        "Programs",
        pal.text,
        200.0,
    );
    p.text(
        Face::Ui,
        12.5,
        x,
        oy + 56.0,
        "27 installed",
        pal.muted,
        200.0,
    );
    if let Some(tip) = r.tip_shown(a, l) {
        tip.place(p, page.right(), page.bottom()).draw(p, pal);
    }
}

/// The sheets: for each palette (light, dark, both high-contrast), an expanded rail and a
/// collapsed one on a flat background and on a wash, with counts, a foot row, one row selected
/// and one hovered or on the keyboard; at scale 1 and 1.5. Writes
/// `target/specimen/rail-<palette>.png` and `rail-<palette>-150.png`.
#[test]
#[ignore]
fn rail_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    let pals = [
        ("light", LIGHT),
        ("dark", DARK),
        ("hc-light", HIGH_CONTRAST_LIGHT),
        ("hc-dark", HIGH_CONTRAST_DARK),
    ];
    for (name, pal) in pals {
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            let (w, h) = (680.0, 620.0);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            p.fill(Rect::new(0.0, 0.0, w, h), pal.line);
            let wash = Background::Wash {
                top: pal.title,
                bottom: pal.page,
            };
            for (row, background) in [Background::Flat(pal.bar), wash].into_iter().enumerate() {
                for (col, collapsed) in [false, true].into_iter().enumerate() {
                    let mut r = sample();
                    r.set_collapsed(collapsed);
                    r.set_selected(PROGRAMS);
                    r.focus(collapsed.then_some(HISTORY));
                    let l = Look {
                        background,
                        ..look()
                    };
                    let at = (col as f32 * 340.0, row as f32 * 310.0);
                    sheet_panel(
                        &mut p,
                        &pal,
                        &mut r,
                        at,
                        &l,
                        (!collapsed).then_some(HISTORY),
                    );
                }
            }
            bmp.write_png(&out.join(format!("rail-{name}{suffix}.png")))
                .unwrap();
        }
    }
}

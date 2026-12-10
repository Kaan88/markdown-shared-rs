//! Tests of the in-window menu bar's pointer and of the rest of its model: presses, moves,
//! the wheel, the submenu delay, closing, replacing menus, and a long run of random input.
//! The shared menus and helpers are in `menu_strip_tests.rs`.

use super::tests::*;
use super::*;
use crate::anim::{Clock, ManualClock};
use crate::gfx::Gfx;
use crate::menu::Item;
use crate::submenu::{FolderPicker, FolderRow};
use crate::theme::DARK;
use mdshared_text::Bitmap;
use std::time::Duration;

// ---------------------------------------------------------------- the pointer

#[test]
fn a_press_on_a_title_opens_its_menu_with_no_row_lit_and_a_press_on_it_again_closes_it() {
    let mut s = strip();
    let at = title(&s, 1);
    assert_eq!(press(&mut s, at), Outcome::Changed);
    assert_eq!((s.open(), s.hover()), (Some(1), Some(1)));
    assert_eq!(lit_row(&s, 0), None);
    assert!(!s.access_visible());
    assert_eq!(press(&mut s, at), Outcome::Left);
    assert!(!s.is_active() && s.cascade().is_none());
    assert_eq!(s.hover(), Some(1), "the pointer is still there");
}

#[test]
fn the_open_menu_hangs_from_its_title_at_the_bars_lower_edge() {
    let mut s = strip();
    for i in 0..3 {
        let at = title(&s, i);
        s.close();
        press(&mut s, at);
        let r = s.cascade().unwrap().menu(0).unwrap().rect();
        assert_eq!((r.x, r.y), (s.title_rect(i).x, BAR.bottom()), "menu {i}");
    }
}

#[test]
fn once_a_menu_is_open_moving_onto_another_title_opens_that_one_without_a_click() {
    let clock = ManualClock::new();
    let now = clock.now();
    let mut s = strip();
    // Idle, a move only lights the title.
    let h = title(&s, 2);
    let out = s.route_pointer(h.0, h.1, now);
    assert!(out.over && out.changed);
    assert_eq!((s.hover(), s.open()), (Some(2), None));
    // Open File, then move to Help.
    let f = title(&s, 0);
    press(&mut s, f);
    let out = s.route_pointer(h.0, h.1, now);
    place(&mut s);
    assert!(out.over && out.changed);
    assert_eq!(s.open(), Some(2));
    assert_eq!(lit_row(&s, 0), None, "the pointer opened it");
    // The gap between two titles keeps the open one.
    let gap = s.title_rect(1).right() + 1.0;
    let out = s.route_pointer(gap, h.1, now);
    assert!(out.over && out.changed, "the hover went out");
    assert_eq!((s.open(), s.hover()), (Some(2), None));
    // Moving within a title changes nothing.
    let _ = s.route_pointer(h.0, h.1, now);
    let out = s.route_pointer(h.0 + 1.0, h.1, now);
    assert!(out.over && !out.changed);
}

#[test]
fn a_lit_title_does_not_follow_the_pointer_while_no_menu_is_open() {
    let clock = ManualClock::new();
    let mut s = strip();
    tap_alt(&mut s);
    let h = title(&s, 2);
    let _ = s.route_pointer(h.0, h.1, clock.now());
    assert_eq!((s.lit(), s.hover(), s.open()), (Some(0), Some(2), None));
    // A press there opens it.
    assert_eq!(press(&mut s, h), Outcome::Changed);
    assert_eq!(s.open(), Some(2));
}

#[test]
fn a_press_on_an_item_chooses_it_and_on_a_greyed_one_or_the_padding_does_nothing() {
    let mut s = strip();
    let at = title(&s, 1);
    press(&mut s, at);
    let greyed = on(&s, 0, ROW_RESTART);
    assert_eq!(press(&mut s, greyed), Outcome::Nothing);
    let r = s.cascade().unwrap().menu(0).unwrap().rect();
    assert_eq!(press(&mut s, (r.x + 1.0, r.y + 1.0)), Outcome::Nothing);
    assert_eq!(s.open(), Some(1));
    let scan = on(&s, 0, ROW_SCAN);
    assert_eq!(press(&mut s, scan), Outcome::Chosen(SCAN));
    assert!(!s.is_active() && s.cascade().is_none());
}

#[test]
fn a_press_on_a_row_with_a_submenu_opens_it_and_resting_there_opens_it_after_the_delay() {
    let clock = ManualClock::new();
    let mut s = strip();
    let at = title(&s, 1);
    press(&mut s, at);
    let show = on(&s, 0, ROW_SHOW);
    assert_eq!(press(&mut s, show), Outcome::Changed);
    assert_eq!(depth(&s), 2);
    assert_eq!(press(&mut s, show), Outcome::Nothing, "open already");

    // Resting on Map: lit at once, open when the delay has passed.
    let map = on(&s, 0, ROW_MAP);
    let out = s.route_pointer(map.0, map.1, clock.now());
    assert!(out.over && out.changed);
    assert_eq!(lit_row(&s, 0), Some(ROW_MAP));
    let due = s.deadline().expect("a change waits");
    assert_eq!(due, clock.now() + submenu::DELAY);
    clock.advance(Duration::from_millis(399));
    assert!(!s.tick(clock.now()));
    clock.advance(Duration::from_millis(1));
    assert!(s.tick(clock.now()));
    place(&mut s);
    assert_eq!(s.deadline(), None);
    assert_eq!(s.cascade().unwrap().path(), &[ROW_MAP]);
    // An item of the submenu is chosen by a press.
    let three_d = on(&s, 1, 0);
    assert_eq!(press(&mut s, three_d), Outcome::Chosen(MAP_3D));
}

#[test]
fn escape_right_after_the_pointer_left_a_submenus_row_closes_the_submenu_only() {
    let clock = ManualClock::new();
    let mut s = strip();
    let at = title(&s, 1);
    press(&mut s, at);
    let show = on(&s, 0, ROW_SHOW);
    press(&mut s, show);
    // The pointer moves onto another row: the close waits.
    let scan = on(&s, 0, ROW_SCAN);
    let _ = s.route_pointer(scan.0, scan.1, clock.now());
    assert!(s.deadline().is_some());
    assert_eq!(key(&mut s, KeyName::Escape), Outcome::Changed);
    assert_eq!(
        (s.open(), depth(&s)),
        (Some(1), 1),
        "the menu is still open"
    );
    assert_eq!(lit_row(&s, 0), Some(ROW_SHOW));
}

#[test]
fn a_press_outside_closes_everything_and_an_idle_strip_ignores_it() {
    let mut s = strip();
    assert_eq!(press(&mut s, (600.0, 400.0)), Outcome::Ignored);
    let at = title(&s, 0);
    press(&mut s, at);
    assert_eq!(press(&mut s, (600.0, 400.0)), Outcome::Outside);
    assert!(!s.is_active() && s.cascade().is_none());
    // On the bar beside the titles too, and with only a title lit.
    press(&mut s, at);
    assert_eq!(press(&mut s, (650.0, BAR.cy())), Outcome::Outside);
    tap_alt(&mut s);
    assert_eq!(press(&mut s, (600.0, 400.0)), Outcome::Outside);
    assert!(!s.is_active() && !s.access_visible());
}

#[test]
fn the_strip_says_which_points_are_its_own() {
    let clock = ManualClock::new();
    let mut s = strip();
    assert!(s.contains(650.0, BAR.cy()), "the bar, beside the titles");
    assert!(!s.contains(300.0, 300.0));
    let at = title(&s, 1);
    press(&mut s, at);
    let r = s.cascade().unwrap().menu(0).unwrap().rect();
    assert!(s.contains(r.cx(), r.cy()));
    assert!(s.route_pointer(r.cx(), r.cy(), clock.now()).over);
    assert!(
        !s.route_pointer(r.right() + 80.0, r.bottom() + 40.0, clock.now())
            .over
    );
    assert!(s.route_wheel(r.cx(), r.cy(), 30.0).over);
    assert!(!s.route_wheel(r.cx(), r.cy(), 30.0).changed, "it fits");
}

#[test]
fn the_wheel_scrolls_an_open_menu_that_is_taller_than_its_area() {
    let mut s = strip();
    let at = title(&s, 1);
    s.press(at.0, at.1);
    let short = Rect::new(0.0, 0.0, 700.0, 240.0);
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    s.cascade_mut().unwrap().place_in(&mut p, short);
    let r = s.cascade().unwrap().menu(0).unwrap().rect();
    assert!(s.cascade().unwrap().menu(0).unwrap().scrolls());
    let out = s.route_wheel(r.cx(), r.cy(), 40.0);
    assert!(out.over && out.changed);
    assert!(!s.route_wheel(600.0, 200.0, 40.0).changed);
}

#[test]
fn the_pointer_leaving_puts_the_hover_out_and_keeps_the_menu() {
    let clock = ManualClock::new();
    let mut s = strip();
    assert!(!s.pointer_left());
    let at = title(&s, 1);
    press(&mut s, at);
    let _ = s.route_pointer(at.0, at.1, clock.now());
    assert!(s.pointer_left());
    assert_eq!((s.hover(), s.open()), (None, Some(1)));
}

// ---------------------------------------------------------------- the rest of the model

#[test]
fn closing_goes_idle_and_forgets_a_half_made_alt_press() {
    let mut s = strip();
    assert!(!s.close(), "idle already");
    s.open_menu(1);
    assert!(s.close());
    assert!(!s.is_active() && s.cascade().is_none() && !s.access_visible());
    // Alt+Tab: Alt goes down, the window loses the keyboard, the release never comes.
    s.modifiers(alt());
    assert_eq!(s.close(), !MAC, "the underlines go");
    assert_eq!(s.modifiers(none()), Outcome::Ignored);
    assert!(!s.is_active());
    // The next Alt press is a whole one again.
    assert_eq!(tap_alt(&mut s), Outcome::Changed);
    assert_eq!(s.lit(), Some(0));
}

#[test]
fn opening_by_a_command_lights_the_first_row_and_refuses_a_menu_that_is_not_there() {
    let mut s = strip();
    assert!(!s.open_menu(3));
    assert!(!s.is_active());
    assert!(s.open_menu(2));
    place(&mut s);
    assert_eq!((s.open(), lit_row(&s, 0)), (Some(2), Some(0)));
    assert_eq!(s.access_visible(), !MAC);
}

#[test]
fn a_row_that_keeps_its_menu_open_is_chosen_and_the_strip_stays_active() {
    let mut s = MenuStrip::new(vec![TopMenu::new_marked(
        "&View",
        vec![
            MarkedNode::new(Item::new(1u16, "&Names").multi_check(false)),
            MarkedNode::new(Item::new(2u16, "&Close")),
        ],
    )]);
    place(&mut s);
    s.open_menu(0);
    place(&mut s);
    assert_eq!(key(&mut s, KeyName::Enter), Outcome::Chosen(1));
    assert_eq!(s.open(), Some(0), "the menu stays");
    assert!(s.cascade().unwrap().menu(0).unwrap().items[0].checked);
    let at = on(&s, 0, 0);
    assert_eq!(press(&mut s, at), Outcome::Chosen(1));
    assert!(s.is_active());
    assert!(!s.cascade().unwrap().menu(0).unwrap().items[0].checked);
    assert_eq!(key(&mut s, KeyName::Char('c')), Outcome::Chosen(2));
    assert!(!s.is_active());
}

#[test]
fn a_menu_is_replaced_whole_and_an_open_one_is_made_again_from_the_new_items() {
    let mut s = strip();
    assert!(!s.set_menu(3, help()));
    s.open_menu(1);
    place(&mut s);
    key(&mut s, KeyName::Char('m'));
    assert_eq!(depth(&s), 2);
    // Restart is no longer greyed.
    assert!(s.set_menu(1, TopMenu::new("&Options", options_nodes(false))));
    place(&mut s);
    assert_eq!((s.open(), depth(&s), lit_row(&s, 0)), (Some(1), 1, None));
    assert_eq!(key(&mut s, KeyName::Char('r')), Outcome::Chosen(RESTART));
    // A closed menu is only replaced; an open one that loses its items closes to its title.
    assert!(s.set_menu(0, TopMenu::new("&Scan", Vec::new())));
    assert!(s.menu(0).unwrap().is_empty());
    s.open_menu(2);
    assert!(s.set_menu(2, TopMenu::new("&Help", Vec::new())));
    assert_eq!((s.open(), s.lit()), (None, Some(2)));
    assert!(s.cascade().is_none());
}

#[test]
fn a_title_with_no_items_is_lit_and_opens_nothing() {
    let mut s = MenuStrip::new(vec![TopMenu::<u16>::new("&Empty", Vec::new()), help()]);
    place(&mut s);
    let at = title(&s, 0);
    assert_eq!(press(&mut s, at), Outcome::Changed);
    assert_eq!((s.lit(), s.open()), (Some(0), None));
    key(&mut s, KeyName::Tab);
    assert_eq!(key(&mut s, KeyName::Down), Outcome::Nothing);
    assert_eq!(key(&mut s, KeyName::Enter), Outcome::Nothing);
    assert_eq!(s.open(), None);
    // From Help's open menu, Left lands on it, lit.
    key(&mut s, KeyName::Right);
    key(&mut s, KeyName::Down);
    assert_eq!(s.open(), Some(1));
    assert_eq!(key(&mut s, KeyName::Left), Outcome::Changed);
    assert_eq!((s.lit(), s.open()), (Some(0), None));
    assert!(s.open_menu(0));
    assert_eq!(s.open(), None);
}

#[test]
fn a_strip_of_no_menus_takes_nothing() {
    let clock = ManualClock::new();
    let mut s = MenuStrip::<u16>::new(Vec::new());
    place(&mut s);
    assert!(s.is_empty());
    assert_eq!(tap_alt(&mut s), Outcome::Ignored);
    assert_eq!(key(&mut s, KeyName::F(10)), Outcome::Ignored);
    assert_eq!(s.key(&KeyName::Char('f'), alt()), Outcome::Ignored);
    assert_eq!(s.press(20.0, 60.0), Outcome::Ignored);
    assert!(!s.route_pointer(20.0, 60.0, clock.now()).changed);
    assert!(!s.is_active() && !s.open_menu(0) && !s.close());
    assert_eq!(s.deadline(), None);
    assert!(!s.tick(clock.now()));
}

#[test]
fn nonsense_points_and_rectangles_change_nothing() {
    let clock = ManualClock::new();
    let mut s = strip();
    let at = title(&s, 1);
    press(&mut s, at);
    for (x, y) in [
        (f32::NAN, 60.0),
        (30.0, f32::NAN),
        (f32::INFINITY, 60.0),
        (30.0, f32::NEG_INFINITY),
    ] {
        assert_eq!(
            s.route_pointer(x, y, clock.now()),
            PointerOutcome::default()
        );
        assert_eq!(s.route_wheel(x, y, 10.0), PointerOutcome::default());
        assert_eq!(s.press(x, y), Outcome::Ignored);
        assert_eq!(s.title_at(x, y), None);
        assert!(!s.contains(x, y));
    }
    assert!(!s.route_wheel(at.0, 200.0, f32::NAN).changed);
    assert_eq!(s.open(), Some(1), "none of that closed the menu");

    // A rectangle that is no rectangle lays nothing out and draws nothing.
    for bar in [
        Rect::new(f32::NAN, 40.0, 700.0, 40.0),
        Rect::new(0.0, 40.0, f32::INFINITY, 40.0),
        Rect::new(0.0, 40.0, 0.0, 40.0),
        Rect::new(0.0, 40.0, 700.0, -5.0),
    ] {
        let mut s = bare(true);
        let mut bmp = Bitmap::new(64, 64);
        bmp.pixels.fill(7);
        let before = bmp.pixels.clone();
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        s.layout(&mut p, bar);
        assert_eq!(s.bar(), Rect::default());
        assert_eq!(s.title_rect(0), Rect::default());
        assert_eq!(s.title_at(20.0, 60.0), None);
        draw_bar(&mut p, &DARK, &s);
        // The keys still work, and a menu opened with no layout is drawn without a panic,
        // in an area that is none either.
        assert_eq!(s.key(&KeyName::Char('o'), alt()), Outcome::Changed);
        draw_bar(&mut p, &DARK, &s);
        assert!(bmp.pixels == before, "the bar drew nothing");
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        draw_menus(&mut p, &DARK, &mut s, Rect::new(0.0, 0.0, 64.0, 64.0));
        draw_menus(&mut p, &DARK, &mut s, Rect::new(0.0, 0.0, 0.0, f32::NAN));
    }
}

/// A small LCG with a fixed seed.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> usize {
        (self.next() % n) as usize
    }
    fn flag(&mut self) -> bool {
        self.next().is_multiple_of(2)
    }
}

/// Every id an enabled item with no submenu has, in the strip of the random run.
fn leaves() -> Vec<u16> {
    let mut ids = vec![NEW, OPEN, EXIT, SETTINGS, SCAN, ALWAYS, EXPLORER, WIZARD];
    ids.extend([110, 111, 120, 121, 140, 141, ABOUT, UPDATES]);
    ids.extend(MAP_3D..MAP_AA);
    ids.extend([1370, 1371]);
    ids
}

#[test]
fn random_keys_presses_and_moves_keep_the_strip_whole() {
    const KEYS: [KeyName; 20] = [
        KeyName::Left,
        KeyName::Right,
        KeyName::Up,
        KeyName::Down,
        KeyName::Enter,
        KeyName::Space,
        KeyName::Escape,
        KeyName::Home,
        KeyName::End,
        KeyName::Tab,
        KeyName::F(10),
        KeyName::F(5),
        KeyName::Char('f'),
        KeyName::Char('o'),
        KeyName::Char('h'),
        KeyName::Char('m'),
        KeyName::Char('s'),
        KeyName::Char('l'),
        KeyName::Char('3'),
        KeyName::Char('q'),
    ];
    let leaves = leaves();
    let mut rng = Lcg(0x5EED_2026);
    let clock = ManualClock::new();
    let mut s = strip();
    let mut bar = BAR;
    let (mut chosen, mut opened, mut cascaded) = (0, 0, 0);
    for step in 0..30_000 {
        let was_active = s.is_active();
        let mut out = None;
        let mut mods_out = None;
        match rng.below(12) {
            0..=3 => {
                let mods = Mods {
                    alt: rng.below(4) == 0,
                    ctrl: rng.below(12) == 0,
                    shift: rng.below(12) == 0,
                    control: false,
                };
                out = Some(s.key(&KEYS[rng.below(KEYS.len() as u64)], mods));
            }
            4 => {
                let mods = Mods {
                    alt: rng.flag(),
                    ctrl: rng.below(8) == 0,
                    shift: rng.below(8) == 0,
                    control: false,
                };
                mods_out = Some(s.modifiers(mods));
            }
            5..=9 => {
                // A point on a title, on a row of an open menu, or anywhere.
                let (x, y) = match (rng.below(3), s.cascade()) {
                    (0, _) => {
                        let r = s.title_rect(rng.below(3));
                        (r.cx(), r.cy())
                    }
                    (1, Some(c)) => {
                        let menu = c.menu(rng.below(c.depth() as u64)).unwrap();
                        let r = menu.row_rect(rng.below(menu.items.len() as u64));
                        (r.x + 20.0, r.cy())
                    }
                    _ => (rng.below(700) as f32, rng.below(520) as f32),
                };
                if rng.flag() {
                    out = Some(s.press(x, y));
                } else {
                    let _ = s.route_pointer(x, y, clock.now());
                }
            }
            10 => {
                clock.advance(Duration::from_millis(rng.below(500) as u64));
                s.tick(clock.now());
            }
            _ => match rng.below(6) {
                0 => {
                    s.close();
                }
                1 => {
                    s.pointer_left();
                }
                2 => {
                    bar = Rect::new(
                        rng.below(40) as f32,
                        40.0 + rng.below(30) as f32,
                        600.0,
                        40.0,
                    );
                }
                3 => {
                    let _ = s.route_wheel(rng.below(700) as f32, rng.below(520) as f32, 30.0);
                }
                _ => {}
            },
        }
        place_in(&mut s, bar);

        let n = s.len();
        assert_eq!(s.open().is_some(), s.cascade().is_some(), "step {step}");
        assert_eq!(s.is_active(), s.lit().is_some(), "step {step}");
        assert!(s.lit().is_none_or(|i| i < n), "step {step}");
        assert!(s.hover().is_none_or(|i| i < n), "step {step}");
        assert!(s.open().is_none_or(|i| s.lit() == Some(i)), "step {step}");
        if !s.is_active() {
            assert_eq!(s.deadline(), None, "step {step}");
        }
        if let Some(c) = s.cascade() {
            // The menu hangs from its title wherever the bar went.
            let r = c.menu(0).unwrap().rect();
            let t = s.title_rect(s.open().unwrap());
            assert_eq!((r.x, r.y), (t.x, bar.bottom()), "step {step}");
            cascaded += usize::from(c.depth() > 1);
            opened += 1;
        }
        match out {
            Some(Outcome::Left | Outcome::Outside) => {
                assert!(was_active && !s.is_active(), "step {step}");
            }
            Some(Outcome::Ignored) => {
                assert!(!was_active && !s.is_active(), "step {step}");
            }
            Some(Outcome::Chosen(id)) => {
                assert!(leaves.contains(&id), "step {step}: {id}");
                assert!(was_active && !s.is_active(), "step {step}");
                chosen += 1;
            }
            Some(Outcome::Nothing) => assert!(was_active, "step {step}"),
            Some(Outcome::Changed) | None => {}
        }
        match mods_out {
            Some(Outcome::Left) => assert!(was_active && !s.is_active(), "step {step}"),
            Some(Outcome::Nothing) => assert!(was_active, "step {step}"),
            Some(Outcome::Chosen(_) | Outcome::Outside) => panic!("step {step}: from Alt"),
            _ => {}
        }
    }
    // The run reached what it is there to shake.
    assert!(chosen > 100, "{chosen} items chosen");
    assert!(opened > 3_000, "{opened} steps with a menu open");
    assert!(cascaded > 300, "{cascaded} steps with a submenu open");
}

// ---------------------------------------------------------------- the pointer, more

#[test]
fn the_pointer_leaving_drops_a_submenu_that_waits_to_open() {
    let clock = ManualClock::new();
    let mut s = strip();
    let at = title(&s, 1);
    press(&mut s, at);
    let map = on(&s, 0, ROW_MAP);
    let _ = s.route_pointer(map.0, map.1, clock.now());
    assert!(s.deadline().is_some());
    assert!(s.pointer_left());
    assert_eq!(s.deadline(), None);
    clock.advance(submenu::DELAY * 2);
    assert!(!s.tick(clock.now()));
    assert_eq!((s.open(), depth(&s)), (Some(1), 1), "nothing opened");
}

#[test]
fn the_pointer_leaving_drops_a_submenu_that_waits_to_close_and_keeps_it_open() {
    let clock = ManualClock::new();
    let mut s = strip();
    let at = title(&s, 1);
    press(&mut s, at);
    let show = on(&s, 0, ROW_SHOW);
    press(&mut s, show);
    assert_eq!(depth(&s), 2);
    let scan = on(&s, 0, ROW_SCAN);
    let _ = s.route_pointer(scan.0, scan.1, clock.now());
    assert!(s.deadline().is_some(), "the close waits");
    assert!(s.pointer_left());
    assert_eq!(s.deadline(), None);
    clock.advance(submenu::DELAY * 2);
    assert!(!s.tick(clock.now()));
    assert_eq!(
        (s.open(), depth(&s)),
        (Some(1), 2),
        "the submenu stays open"
    );
    assert_eq!(s.cascade().unwrap().path(), &[ROW_SHOW]);
    assert_eq!(lit_row(&s, 0), Some(ROW_SHOW), "its row is lit again");
}

#[test]
fn moving_onto_another_title_with_a_submenu_open_opens_that_root_alone_and_nothing_waits() {
    let clock = ManualClock::new();
    let mut s = strip();
    let at = title(&s, 1);
    press(&mut s, at);
    let show = on(&s, 0, ROW_SHOW);
    press(&mut s, show);
    let scan = on(&s, 0, ROW_SCAN);
    let _ = s.route_pointer(scan.0, scan.1, clock.now());
    assert!(depth(&s) == 2 && s.deadline().is_some());
    let help = title(&s, 2);
    let out = s.route_pointer(help.0, help.1, clock.now());
    place(&mut s);
    assert!(out.over && out.changed);
    assert_eq!((s.open(), depth(&s)), (Some(2), 1));
    assert!(s.cascade().unwrap().path().is_empty());
    assert_eq!(s.deadline(), None, "no old deadline is left");
    clock.advance(submenu::DELAY * 2);
    assert!(!s.tick(clock.now()));
    assert_eq!((s.open(), depth(&s)), (Some(2), 1));
}

#[test]
fn a_press_outside_a_deep_cascade_closes_every_level() {
    let mut s = strip();
    s.open_menu(1);
    place(&mut s);
    key(&mut s, KeyName::Char('m'));
    key(&mut s, KeyName::Char('l'));
    assert_eq!(depth(&s), 3);
    let out = (690.0, 510.0);
    assert!(!s.contains(out.0, out.1));
    assert_eq!(press(&mut s, out), Outcome::Outside);
    assert!(!s.is_active() && s.cascade().is_none());
    assert_eq!(s.deadline(), None);
}

#[test]
fn an_open_folder_picker_follows_its_row_when_the_bar_moves() {
    let rows = [(1u16, "Documents", 0), (2, "Music", 0), (3, "Pictures", 0)];
    let picker = FolderPicker::new(
        rows.iter().map(|&(id, n, d)| FolderRow::new(id, n, d)),
        None,
        "Find a folder",
    );
    let mut s = MenuStrip::new(vec![
        file(),
        TopMenu::new_marked(
            "&Move",
            vec![MarkedNode::folder_picker(
                Item::new(60u16, "Move to folder"),
                picker,
            )],
        ),
    ]);
    place(&mut s);
    s.open_menu(1);
    place(&mut s);
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Changed);
    assert_eq!(s.cascade().unwrap().folder_picker_level(), Some(1));
    let root = s.cascade().unwrap().menu(0).unwrap().rect();
    let before = s.cascade().unwrap().menu(1).unwrap().rect();
    place_in(&mut s, Rect::new(40.0, 70.0, 660.0, HEIGHT));
    let moved = s.cascade().unwrap().menu(0).unwrap().rect();
    let after = s.cascade().unwrap().menu(1).unwrap().rect();
    let (dx, dy) = (moved.x - root.x, moved.y - root.y);
    assert!(dx > 0.0 && dy > 0.0, "the root moved by {dx}, {dy}");
    assert_eq!((after.x - before.x, after.y - before.y), (dx, dy));
    // The same bar again leaves the picker where it is.
    place_in(&mut s, Rect::new(40.0, 70.0, 660.0, HEIGHT));
    assert_eq!(s.cascade().unwrap().menu(1).unwrap().rect(), after);
}

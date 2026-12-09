//! Tests of the in-window menu bar: the state machine against keys and the pointer, the
//! drawing by pixels, and the picture of the Sprawl mock-up's "Options menu" state.
//!
//! The sheet: `cargo test -p mdshared-ui menu_strip_sheet -- --ignored`, then open
//! `target/specimen/menu-strip.png` and `menu-strip-150.png` in the workspace.

use super::*;
use crate::anim::{Clock, ManualClock};
use crate::gfx::{Gfx, Rgb, mix, rgb};
use crate::menu::Item;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;
use std::time::Duration;

/// The window the tests lay the bar out in: a title row of 40 px, then the bar.
const AREA: Rect = Rect::new(0.0, 0.0, 700.0, 520.0);
const BAR: Rect = Rect::new(0.0, 40.0, 700.0, HEIGHT);

const NEW: u16 = 1;
const OPEN: u16 = 2;
const EXIT: u16 = 3;
const SETTINGS: u16 = 10;
const SHOW: u16 = 11;
const SIZES: u16 = 12;
const MAP: u16 = 13;
const SORT: u16 = 14;
const SCAN: u16 = 15;
const RESTART: u16 = 16;
const ALWAYS: u16 = 17;
const EXPLORER: u16 = 18;
const WIZARD: u16 = 19;
const ABOUT: u16 = 30;
const UPDATES: u16 = 31;
const MAP_3D: u16 = 130;
const MAP_AA: u16 = 137;

/// The rows of Options in the tests, by their place in the menu.
const ROW_SETTINGS: usize = 0;
const ROW_SHOW: usize = 1;
const ROW_MAP: usize = 3;
const ROW_SCAN: usize = 5;
const ROW_RESTART: usize = 6;

fn file() -> TopMenu<u16> {
    TopMenu::new(
        "&File",
        vec![
            Item::new(NEW, "&New Scan").hint("Ctrl+N").into(),
            Item::new(OPEN, "&Open...").hint("Ctrl+O").into(),
            Item::new(EXIT, "E&xit").sep().into(),
        ],
    )
}

/// The Map submenu of the mock-up.
fn map() -> Vec<Node<u16>> {
    let tick = |id: u16, label: &str, on: bool| Node::new(Item::new(id, label).checked(on));
    vec![
        Node::new(Item::new(MAP_3D, "&3D").hint("Ctrl+Shift+T").checked(true)),
        Node::new(
            Item::new(131, "Folder and File &Names")
                .hint("Ctrl+Shift+N")
                .checked(true),
        ),
        tick(132, "&Allocated Size", false),
        tick(133, "&Cushion Shading", true),
        tick(134, "&Free Space", false),
        tick(135, "&Mirror Floor", true),
        tick(136, "Live Change &Pulses", true),
        Node::submenu(
            Item::new(MAP_AA, "3D Antia&liasing").checked(false),
            vec![Item::new(1370, "Off").into(), Item::new(1371, "4x").into()],
        ),
    ]
}

/// The Options menu of the mock-up; `elevated` greys Restart as Administrator, which the
/// mock-up does not.
fn options_nodes(elevated: bool) -> Vec<Node<u16>> {
    let plain = |id: u16, label: &str| Item::new(id, label).checked(false);
    let sub = |id: u16, label: &str| {
        Node::submenu(
            plain(id, label),
            vec![
                Item::new(id * 10, "One").into(),
                Item::new(id * 10 + 1, "Two").into(),
            ],
        )
    };
    vec![
        Node::new(plain(SETTINGS, "&Settings...").hint("Ctrl+Shift+S")),
        Node::submenu(plain(SHOW, "S&how").sep(), {
            vec![
                Item::new(110, "Folders").into(),
                Item::new(111, "Files").into(),
            ]
        }),
        sub(SIZES, "Si&zes in"),
        Node::submenu(plain(MAP, "&Map"), map()),
        sub(SORT, "Sort &by"),
        Node::new(Item::new(SCAN, "Scan as Soon as a &Drive Is Picked").checked(true)),
        Node::new(
            plain(RESTART, "&Restart as Administrator")
                .sep()
                .enabled(!elevated),
        ),
        Node::new(plain(ALWAYS, "&Always Run as Administrator")),
        Node::new(Item::new(EXPLORER, "Add \"Scan with Sprawl\" to &Explorer").checked(true)),
        Node::new(plain(WIZARD, "Setup &Wizard...").sep()),
    ]
}

fn help() -> TopMenu<u16> {
    TopMenu::new(
        "&Help",
        vec![
            Item::new(ABOUT, "&About Sprawl").into(),
            Item::new(UPDATES, "Check for &Updates").into(),
        ],
    )
}

fn bare(elevated: bool) -> MenuStrip<u16> {
    MenuStrip::new(vec![
        file(),
        TopMenu::new("&Options", options_nodes(elevated)),
        help(),
    ])
}

/// Lays the strip out in `bar` and places its open menu, with a painter that draws nowhere.
fn place_in(s: &mut MenuStrip<u16>, bar: Rect) {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    s.layout(&mut p, bar);
    if let Some(c) = s.cascade_mut() {
        c.place_in(&mut p, AREA);
    }
}

fn place(s: &mut MenuStrip<u16>) {
    place_in(s, BAR);
}

/// File, Options (Restart greyed) and Help, laid out.
fn strip() -> MenuStrip<u16> {
    let mut s = bare(true);
    place(&mut s);
    s
}

fn none() -> Mods {
    Mods::default()
}

fn alt() -> Mods {
    Mods {
        alt: true,
        ..Mods::default()
    }
}

fn key(s: &mut MenuStrip<u16>, k: KeyName) -> Outcome<u16> {
    let out = s.key(&k, none());
    place(s);
    out
}

/// Alt pressed and let go.
fn tap_alt(s: &mut MenuStrip<u16>) -> Outcome<u16> {
    s.modifiers(alt());
    s.modifiers(none())
}

/// The middle of the title `i`.
fn title(s: &MenuStrip<u16>, i: usize) -> (f32, f32) {
    let r = s.title_rect(i);
    (r.cx(), r.cy())
}

/// A point 20 px into row `row` of the open menu at `level`.
fn on(s: &MenuStrip<u16>, level: usize, row: usize) -> (f32, f32) {
    let r = s.cascade().unwrap().menu(level).unwrap().row_rect(row);
    (r.x + 20.0, r.cy())
}

fn press(s: &mut MenuStrip<u16>, at: (f32, f32)) -> Outcome<u16> {
    let out = s.press(at.0, at.1);
    place(s);
    out
}

/// The lit row of the open menu at `level`.
fn lit_row(s: &MenuStrip<u16>, level: usize) -> Option<usize> {
    s.cascade()
        .and_then(|c| c.menu(level))
        .and_then(|m| m.hover)
}

fn depth(s: &MenuStrip<u16>) -> usize {
    s.cascade().map_or(0, Cascade::depth)
}

// ---------------------------------------------------------------- layout

#[test]
fn the_titles_stand_in_a_row_from_the_inset_each_as_wide_as_its_text_and_padding() {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let mut s = bare(true);
    s.layout(&mut p, BAR);
    let look = StripLook::DEFAULT;
    // The same sum, made plainly: the marking `&` is not measured.
    let mut x = BAR.x + look.inset;
    for (i, text) in ["File", "Options", "Help"].into_iter().enumerate() {
        let w = (p.measure(Face::Ui, look.text, text) + 2.0 * look.pad).ceil();
        assert_eq!(
            w,
            w.round(),
            "whole px, so a menu's left side is its title's"
        );
        assert_eq!(s.title_rect(i), Rect::new(x, 46.0, w, 28.0), "title {i}");
        x += w + look.gap;
    }
    assert_eq!(s.title_rect(3), Rect::default());
    assert_eq!(s.bar(), BAR);
    assert_eq!((s.len(), s.is_empty()), (3, false));
    assert_eq!(s.menu(1).map(TopMenu::title), Some("&Options"));
    assert!(s.menu(3).is_none());
}

#[test]
fn a_title_is_hit_over_the_whole_height_of_the_bar_and_not_between_titles_or_off_the_bar() {
    let s = strip();
    let (f, o) = (s.title_rect(0), s.title_rect(1));
    assert_eq!(s.title_at(f.cx(), BAR.y), Some(0));
    assert_eq!(s.title_at(f.cx(), BAR.bottom() - 0.5), Some(0));
    assert_eq!(s.title_at(o.x, f.cy()), Some(1));
    assert_eq!(s.title_at(f.right() + 1.0, f.cy()), None, "the gap");
    assert_eq!(s.title_at(BAR.x + 2.0, f.cy()), None, "the inset");
    assert_eq!(s.title_at(f.cx(), BAR.y - 1.0), None);
    assert_eq!(s.title_at(f.cx(), BAR.bottom()), None);
    // Against a plain search of every point of the bar's middle line.
    for px in 0..700 {
        let x = px as f32 + 0.5;
        let want = (0..3).find(|&i| {
            let r = s.title_rect(i);
            x >= r.x && x < r.right()
        });
        assert_eq!(s.title_at(x, BAR.cy()), want, "x {x}");
    }
}

#[test]
fn a_bar_narrower_than_its_titles_gives_no_hit_past_its_edge() {
    let mut s = bare(true);
    let narrow = Rect::new(0.0, 40.0, 90.0, HEIGHT);
    place_in(&mut s, narrow);
    let o = s.title_rect(1);
    assert!(o.right() > narrow.right(), "Options crosses the edge");
    assert_eq!(s.title_at(narrow.right() - 1.0, 60.0), Some(1));
    assert_eq!(s.title_at(narrow.right() + 1.0, 60.0), None);
    assert_eq!(s.title_at(s.title_rect(2).cx(), 60.0), None);
}

#[test]
fn a_look_out_of_reason_is_the_default_look() {
    let wild = StripLook {
        inset: f32::NAN,
        gap: -3.0,
        pad: f32::INFINITY,
        fill: 0.0,
        radius: 9999.0,
        text: 2.0,
    };
    assert_eq!(wild.sane(), StripLook::DEFAULT);
    assert_eq!(StripLook::default(), StripLook::DEFAULT);
    let mut own = StripLook::DEFAULT;
    own.gap = 0.0;
    own.text = 13.0;
    assert_eq!(own.sane(), own);
    let s = bare(true).with_look(wild);
    assert_eq!(s.look(), StripLook::DEFAULT);
}

// ---------------------------------------------------------------- Alt and F10

#[test]
fn alt_let_go_lights_the_first_title_with_the_underlines_and_alt_again_leaves() {
    let mut s = strip();
    assert!(!s.is_active() && !s.access_visible());
    assert_eq!(s.modifiers(alt()), underlines_came());
    assert!(!s.is_active(), "nothing is lit while Alt is only held");
    assert_eq!(s.modifiers(none()), Outcome::Changed);
    assert_eq!((s.lit(), s.open()), (Some(0), None));
    assert!(s.is_active());
    assert_eq!(s.access_visible(), !MAC);
    assert_eq!(s.modifiers(alt()), Outcome::Nothing);
    assert_eq!(s.modifiers(none()), Outcome::Left);
    assert!(!s.is_active() && !s.access_visible());
}

/// What Alt going down answers: the underlines came, except on a Mac, which has none.
fn underlines_came() -> Outcome<u16> {
    if MAC {
        Outcome::Ignored
    } else {
        Outcome::Changed
    }
}

#[test]
fn the_same_modifiers_twice_change_nothing() {
    let mut s = strip();
    s.modifiers(alt());
    assert_eq!(s.modifiers(alt()), Outcome::Ignored);
    s.modifiers(none());
    assert_eq!(s.modifiers(none()), Outcome::Ignored);
    assert_eq!(s.lit(), Some(0));
}

#[test]
fn a_key_or_a_press_while_alt_is_held_keeps_its_release_from_lighting_the_bar() {
    let mut s = strip();
    s.modifiers(alt());
    assert_eq!(s.key(&KeyName::Tab, alt()), Outcome::Ignored);
    assert_eq!(s.modifiers(none()), underlines_went());
    assert!(!s.is_active() && !s.access_visible());

    s.modifiers(alt());
    assert_eq!(s.press(600.0, 400.0), Outcome::Ignored);
    s.modifiers(none());
    assert!(!s.is_active());
}

fn underlines_went() -> Outcome<u16> {
    underlines_came()
}

#[test]
fn alt_with_control_or_shift_is_not_the_menus() {
    // AltGr on Windows: Control and Alt together.
    let mut s = strip();
    let altgr = Mods {
        alt: true,
        ctrl: true,
        ..Mods::default()
    };
    assert_eq!(s.modifiers(altgr), Outcome::Ignored);
    assert!(!s.access_visible());
    assert_eq!(s.modifiers(none()), Outcome::Ignored);
    assert!(!s.is_active());
    // Alt, then Shift (the layout switch), then both let go.
    s.modifiers(alt());
    s.modifiers(Mods {
        alt: true,
        shift: true,
        ..Mods::default()
    });
    s.modifiers(alt());
    s.modifiers(none());
    assert!(!s.is_active() && !s.access_visible());
}

#[test]
fn f10_lights_the_first_title_and_leaves_and_shift_f10_is_not_taken() {
    let mut s = strip();
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    assert_eq!(s.key(&KeyName::F(10), shift), Outcome::Ignored);
    assert_eq!(key(&mut s, KeyName::F(10)), Outcome::Changed);
    assert_eq!(s.lit(), Some(0));
    assert_eq!(s.access_visible(), !MAC);
    assert_eq!(key(&mut s, KeyName::F(10)), Outcome::Left);
    assert!(!s.is_active());
    // With a menu open it closes everything.
    key(&mut s, KeyName::F(10));
    key(&mut s, KeyName::Down);
    assert_eq!(s.open(), Some(0));
    assert_eq!(key(&mut s, KeyName::F(10)), Outcome::Left);
    assert!(!s.is_active() && s.cascade().is_none());
}

#[test]
fn alt_and_a_titles_letter_open_its_menu_with_the_first_row_lit() {
    let mut s = strip();
    s.modifiers(alt());
    assert_eq!(s.key(&KeyName::Char('o'), alt()), Outcome::Changed);
    place(&mut s);
    assert_eq!((s.lit(), s.open()), (Some(1), Some(1)));
    assert_eq!(lit_row(&s, 0), Some(ROW_SETTINGS));
    assert_eq!(s.access_visible(), !MAC);
    // Letting Alt go afterwards changes nothing.
    assert_eq!(s.modifiers(none()), Outcome::Ignored);
    assert_eq!(s.open(), Some(1));
    // The letter of no title is the application's.
    let mut s = strip();
    assert_eq!(s.key(&KeyName::Char('q'), alt()), Outcome::Ignored);
    assert_eq!(s.key(&KeyName::Char('o'), none()), Outcome::Ignored);
    let ctrl_alt = Mods {
        alt: true,
        ctrl: true,
        ..Mods::default()
    };
    assert_eq!(s.key(&KeyName::Char('o'), ctrl_alt), Outcome::Ignored);
    assert!(!s.is_active());
}

#[test]
fn alt_with_a_menu_open_closes_everything_and_its_release_does_nothing() {
    let mut s = strip();
    s.open_menu(1);
    place(&mut s);
    assert_eq!(s.modifiers(alt()), Outcome::Left);
    assert!(!s.is_active() && s.cascade().is_none() && !s.access_visible());
    assert_eq!(s.modifiers(none()), Outcome::Ignored);
    assert!(!s.is_active());
}

// ---------------------------------------------------------------- the keys in the bar

#[test]
fn left_and_right_move_between_lit_titles_round_the_ends() {
    let mut s = strip();
    tap_alt(&mut s);
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Changed);
    assert_eq!(s.lit(), Some(1));
    key(&mut s, KeyName::Right);
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Changed);
    assert_eq!(s.lit(), Some(0), "round the right end");
    assert_eq!(key(&mut s, KeyName::Left), Outcome::Changed);
    assert_eq!(s.lit(), Some(2), "round the left end");
    assert_eq!(key(&mut s, KeyName::Home), Outcome::Changed);
    assert_eq!(s.lit(), Some(0));
    assert_eq!(key(&mut s, KeyName::Home), Outcome::Nothing);
    assert_eq!(key(&mut s, KeyName::End), Outcome::Changed);
    assert_eq!(s.lit(), Some(2));
    assert_eq!(s.open(), None, "moving opens nothing");
}

#[test]
fn down_enter_and_space_open_the_lit_title_and_up_opens_it_at_its_last_row() {
    for k in [KeyName::Down, KeyName::Enter, KeyName::Space] {
        let mut s = strip();
        tap_alt(&mut s);
        key(&mut s, KeyName::Right);
        assert_eq!(key(&mut s, k), Outcome::Changed);
        assert_eq!(s.open(), Some(1));
        assert_eq!(lit_row(&s, 0), Some(ROW_SETTINGS));
    }
    let mut s = strip();
    tap_alt(&mut s);
    assert_eq!(key(&mut s, KeyName::Up), Outcome::Changed);
    assert_eq!(s.open(), Some(0));
    assert_eq!(lit_row(&s, 0), Some(2), "Exit");
}

#[test]
fn a_letter_on_a_lit_title_opens_that_titles_menu_and_another_letter_is_swallowed() {
    let mut s = strip();
    tap_alt(&mut s);
    assert_eq!(key(&mut s, KeyName::Char('z')), Outcome::Nothing);
    assert_eq!(key(&mut s, KeyName::Tab), Outcome::Nothing);
    assert_eq!(s.lit(), Some(0));
    assert_eq!(key(&mut s, KeyName::Char('h')), Outcome::Changed);
    assert_eq!(s.open(), Some(2));
    assert_eq!(lit_row(&s, 0), Some(0));
}

#[test]
fn with_a_menu_open_left_and_right_open_the_neighbours_menu() {
    let mut s = strip();
    s.open_menu(0);
    place(&mut s);
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Changed);
    assert_eq!(s.open(), Some(1));
    assert_eq!(lit_row(&s, 0), Some(ROW_SETTINGS), "its first row is lit");
    assert_eq!(key(&mut s, KeyName::Left), Outcome::Changed);
    assert_eq!(key(&mut s, KeyName::Left), Outcome::Changed);
    assert_eq!(s.open(), Some(2), "round the left end");
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Changed);
    assert_eq!(s.open(), Some(0));
}

#[test]
fn right_on_a_row_with_a_submenu_opens_it_and_left_closes_it_without_leaving_the_menu() {
    let mut s = strip();
    s.open_menu(1);
    place(&mut s);
    for _ in 0..ROW_MAP {
        key(&mut s, KeyName::Down);
    }
    assert_eq!(lit_row(&s, 0), Some(ROW_MAP));
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Changed);
    assert_eq!((s.open(), depth(&s)), (Some(1), 2));
    assert_eq!(lit_row(&s, 1), Some(0), "3D");
    // Left closes the submenu; the menu and its title stay.
    assert_eq!(key(&mut s, KeyName::Left), Outcome::Changed);
    assert_eq!((s.open(), depth(&s)), (Some(1), 1));
    assert_eq!(lit_row(&s, 0), Some(ROW_MAP));
    // Left again, in the menu itself, goes to File.
    assert_eq!(key(&mut s, KeyName::Left), Outcome::Changed);
    assert_eq!(s.open(), Some(0));
}

#[test]
fn right_on_a_row_without_a_submenu_goes_to_the_next_title_from_a_submenu_too() {
    let mut s = strip();
    s.open_menu(1);
    place(&mut s);
    for _ in 0..ROW_MAP {
        key(&mut s, KeyName::Down);
    }
    key(&mut s, KeyName::Right);
    assert_eq!(depth(&s), 2);
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Changed);
    assert_eq!((s.open(), depth(&s)), (Some(2), 1), "Help, from 3D");
}

#[test]
fn up_and_down_move_in_the_open_menu_past_the_disabled_row() {
    let mut s = strip();
    s.open_menu(1);
    place(&mut s);
    for _ in 0..ROW_SCAN {
        key(&mut s, KeyName::Down);
    }
    assert_eq!(lit_row(&s, 0), Some(ROW_SCAN));
    assert_eq!(key(&mut s, KeyName::Down), Outcome::Changed);
    assert_eq!(lit_row(&s, 0), Some(ROW_RESTART + 1), "Restart is greyed");
    assert_eq!(key(&mut s, KeyName::Up), Outcome::Changed);
    assert_eq!(lit_row(&s, 0), Some(ROW_SCAN));
    assert_eq!(key(&mut s, KeyName::End), Outcome::Changed);
    assert_eq!(lit_row(&s, 0), Some(9));
    assert_eq!(key(&mut s, KeyName::Home), Outcome::Changed);
    assert_eq!(lit_row(&s, 0), Some(0));
}

#[test]
fn enter_and_space_choose_the_lit_row_and_the_strip_goes_idle() {
    for k in [KeyName::Enter, KeyName::Space] {
        let mut s = strip();
        s.modifiers(alt());
        s.key(&KeyName::Char('f'), alt());
        s.modifiers(none());
        place(&mut s);
        key(&mut s, KeyName::Down);
        assert_eq!(key(&mut s, k), Outcome::Chosen(OPEN));
        assert!(!s.is_active() && s.cascade().is_none() && !s.access_visible());
    }
}

#[test]
fn an_access_key_in_the_open_menu_chooses_its_item_or_opens_its_submenu() {
    let mut s = strip();
    s.open_menu(1);
    place(&mut s);
    // M is Map, which opens; 3 is 3D in it.
    assert_eq!(key(&mut s, KeyName::Char('m')), Outcome::Changed);
    assert_eq!(depth(&s), 2);
    assert_eq!(key(&mut s, KeyName::Char('3')), Outcome::Chosen(MAP_3D));
    assert!(!s.is_active());
    // A greyed item's key and a key of no item are swallowed.
    s.open_menu(1);
    place(&mut s);
    assert_eq!(key(&mut s, KeyName::Char('r')), Outcome::Nothing);
    assert_eq!(key(&mut s, KeyName::Char('q')), Outcome::Nothing);
    assert_eq!(s.open(), Some(1));
    assert_eq!(key(&mut s, KeyName::Char('w')), Outcome::Chosen(WIZARD));
}

#[test]
fn alt_and_another_titles_letter_move_an_open_menu_when_the_menu_has_no_such_key() {
    let mut s = strip();
    s.open_menu(0);
    place(&mut s);
    // H is no access key of File's items.
    assert_eq!(s.key(&KeyName::Char('h'), alt()), Outcome::Changed);
    assert_eq!(s.open(), Some(2));
    // Without Alt the letter is only the menu's.
    assert_eq!(s.key(&KeyName::Char('f'), none()), Outcome::Nothing);
    assert_eq!(s.open(), Some(2));
}

#[test]
fn escape_closes_one_level_at_a_time_and_then_leaves_the_bar() {
    let mut s = strip();
    s.open_menu(1);
    place(&mut s);
    key(&mut s, KeyName::Char('m'));
    key(&mut s, KeyName::Char('l'));
    assert_eq!(depth(&s), 3, "Options, Map, 3D Antialiasing");
    assert_eq!(key(&mut s, KeyName::Escape), Outcome::Changed);
    assert_eq!(depth(&s), 2);
    assert_eq!(key(&mut s, KeyName::Escape), Outcome::Changed);
    assert_eq!((depth(&s), s.open()), (1, Some(1)));
    assert_eq!(key(&mut s, KeyName::Escape), Outcome::Changed);
    assert_eq!((s.open(), s.lit()), (None, Some(1)), "the title stays lit");
    assert!(s.cascade().is_none());
    assert_eq!(key(&mut s, KeyName::Escape), Outcome::Left);
    assert!(!s.is_active());
    assert_eq!(key(&mut s, KeyName::Escape), Outcome::Ignored);
}

#[test]
fn a_key_in_a_menu_the_pointer_opened_brings_the_underlines() {
    let mut s = strip();
    let at = title(&s, 1);
    press(&mut s, at);
    assert!(!s.access_visible(), "opened by the pointer");
    let out = key(&mut s, KeyName::Tab);
    if MAC {
        assert_eq!(out, Outcome::Nothing);
    } else {
        assert_eq!(out, Outcome::Changed, "the underlines came");
        assert!(s.access_visible());
    }
}

#[test]
fn underlines_that_always_show_are_there_when_idle_and_never_on_a_mac() {
    let mut s = strip();
    s.set_access_always(true);
    assert_eq!(s.access_visible(), !MAC);
    assert_eq!(s.modifiers(alt()), Outcome::Ignored, "nothing to bring");
    assert_eq!(s.modifiers(none()), Outcome::Changed);
    key(&mut s, KeyName::Escape);
    assert_eq!(s.access_visible(), !MAC);
    s.set_access_always(false);
    assert!(!s.access_visible());
}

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

// ---------------------------------------------------------------- drawing

/// A bitmap of `AREA` at `scale`, filled with `ground`, drawn on by `f`.
fn drawn(scale: f32, ground: Rgb, f: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new((AREA.w * scale) as u32, (AREA.h * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.fill(AREA, ground);
    f(&mut p);
    bmp
}

/// The colour at the logical point `x`, `y` of a bitmap drawn at `scale`.
fn at(bmp: &Bitmap, scale: f32, x: f32, y: f32) -> Rgb {
    dev(bmp, (x * scale) as usize, (y * scale) as usize)
}

/// The colour of the device pixel `x`, `y`.
fn dev(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let o = (y * bmp.width as usize + x) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// The device pixels of `a` that differ from `b`.
fn differing(a: &Bitmap, b: &Bitmap) -> Vec<(usize, usize)> {
    let w = a.width as usize;
    (0..a.pixels.len() / 4)
        .filter(|&i| a.pixels[i * 4..i * 4 + 4] != b.pixels[i * 4..i * 4 + 4])
        .map(|i| (i % w, i / w))
        .collect()
}

/// A point in the padding of title `i`'s fill: inside the fill, clear of its text and corners.
fn pad_point(s: &MenuStrip<u16>, i: usize) -> (f32, f32) {
    let r = s.title_rect(i);
    (r.x + 5.0, r.cy())
}

#[test]
fn an_idle_bar_draws_its_titles_text_and_no_fill_and_nothing_outside_the_bar() {
    for pal in [&DARK, &LIGHT] {
        let s = strip();
        let bmp = drawn(1.0, pal.page, |p| draw_bar(p, pal, &s));
        let empty = drawn(1.0, pal.page, |_| {});
        let changed = differing(&bmp, &empty);
        assert!(!changed.is_empty(), "the titles are drawn");
        for i in 0..3 {
            let r = s.title_rect(i);
            let (x, y) = pad_point(&s, i);
            assert_eq!(at(&bmp, 1.0, x, y), pal.page, "no fill behind title {i}");
            let ink = changed
                .iter()
                .filter(|&&(x, y)| r.contains(x as f32, y as f32) && x as f32 >= r.x + 12.0);
            assert!(ink.count() > 20, "title {i} has text");
        }
        // Every drawn pixel is inside some title's fill: text only, no background.
        for (x, y) in changed {
            let inside = (0..3).any(|i| s.title_rect(i).contains(x as f32, y as f32));
            assert!(inside, "({x}, {y}) is outside every title");
        }
    }
}

#[test]
fn the_hovered_the_lit_and_the_open_title_stand_on_the_hover_fill() {
    let clock = ManualClock::new();
    for pal in [&DARK, &LIGHT] {
        for scale in [1.0, 1.5] {
            // Hovered: Help. Lit by Alt: File.
            let mut s = strip();
            tap_alt(&mut s);
            let h = title(&s, 2);
            let _ = s.route_pointer(h.0, h.1, clock.now());
            let bmp = drawn(scale, pal.page, |p| {
                s.layout(p, BAR);
                draw_bar(p, pal, &s);
            });
            let fill = |i: usize| {
                let (x, y) = pad_point(&s, i);
                at(&bmp, scale, x, y)
            };
            assert_eq!(fill(0), pal.hover, "lit, scale {scale}");
            assert_eq!(fill(1), pal.page, "at rest, scale {scale}");
            assert_eq!(fill(2), pal.hover, "hovered, scale {scale}");
            // The fill is 28 px high in a bar of 40, with rounded corners.
            let r = s.title_rect(0);
            assert_eq!(at(&bmp, scale, r.cx(), r.y - 2.0), pal.page);
            assert_eq!(at(&bmp, scale, r.cx(), r.y + 1.0), pal.hover);
            assert_eq!(at(&bmp, scale, r.cx(), r.bottom() - 1.0), pal.hover);
            assert_eq!(at(&bmp, scale, r.cx(), r.bottom() + 2.0), pal.page);
            assert_ne!(
                dev(&bmp, (r.x * scale) as usize, (r.y * scale) as usize),
                pal.hover
            );

            // Open: Options, by a press.
            let mut s = strip();
            let o = title(&s, 1);
            s.press(o.0, o.1);
            let _ = s.pointer_left();
            let bmp = drawn(scale, pal.page, |p| {
                s.layout(p, BAR);
                draw_bar(p, pal, &s);
            });
            let (x, y) = pad_point(&s, 1);
            assert_eq!(at(&bmp, scale, x, y), pal.hover, "open, scale {scale}");
            let (x, y) = pad_point(&s, 0);
            assert_eq!(at(&bmp, scale, x, y), pal.page);
        }
    }
}

#[test]
fn a_square_look_fills_the_titles_corner() {
    let mut look = StripLook::DEFAULT;
    look.radius = 0.0;
    let mut s = bare(true).with_look(look);
    place(&mut s);
    tap_alt(&mut s);
    let bmp = drawn(1.0, DARK.page, |p| draw_bar(p, &DARK, &s));
    let r = s.title_rect(0);
    assert_eq!(dev(&bmp, r.x as usize, r.y as usize), DARK.hover);
}

#[test]
fn under_high_contrast_the_lit_title_is_filled_with_the_accent_and_a_hovered_one_is_not() {
    let clock = ManualClock::new();
    let mut s = strip();
    s.set_high_contrast(true);
    tap_alt(&mut s);
    let h = title(&s, 2);
    let _ = s.route_pointer(h.0, h.1, clock.now());
    let bmp = drawn(1.0, DARK.page, |p| draw_bar(p, &DARK, &s));
    let (x, y) = pad_point(&s, 0);
    assert_eq!(at(&bmp, 1.0, x, y), DARK.accent);
    let (x, y) = pad_point(&s, 2);
    assert_eq!(at(&bmp, 1.0, x, y), DARK.hover);
    // The open menu's lit row is filled the same way.
    key(&mut s, KeyName::Down);
    let bmp = drawn(1.0, DARK.page, |p| draw_menus(p, &DARK, &mut s, AREA));
    let row = s.cascade().unwrap().menu(0).unwrap().row_rect(0);
    assert_eq!(at(&bmp, 1.0, row.x + 3.0, row.cy()), DARK.accent);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn the_underline_is_one_line_under_the_marked_letter_of_each_title_and_nothing_else() {
    for (scale, pal) in [(1.0, &DARK), (1.5, &LIGHT)] {
        let mut s = strip();
        let plain = drawn(scale, pal.page, |p| {
            s.layout(p, BAR);
            draw_bar(p, pal, &s);
        });
        s.set_access_always(true);
        let mut widths = Vec::new();
        let marked = drawn(scale, pal.page, |p| {
            draw_bar(p, pal, &s);
            for letter in ["F", "O", "H"] {
                widths.push(p.measure(Face::Ui, s.look().text, letter));
            }
        });
        let lines = differing(&marked, &plain);
        assert!(!lines.is_empty());
        for (i, w) in widths.into_iter().enumerate() {
            let r = s.title_rect(i);
            // The marked letter is each title's first: the line starts at the text's left.
            let x0 = (r.x + s.look().pad) * scale;
            let mine: Vec<_> = lines
                .iter()
                .filter(|&&(x, _)| x as f32 >= r.x * scale && (x as f32) < r.right() * scale)
                .collect();
            assert!(!mine.is_empty(), "title {i} has a line");
            let (left, right) = (
                mine.iter().map(|p| p.0).min().unwrap() as f32,
                mine.iter().map(|p| p.0).max().unwrap() as f32,
            );
            assert!(
                (left - x0).abs() <= 1.5,
                "title {i}: starts at {left}, text at {x0}"
            );
            let end = x0 + w * scale;
            assert!(
                (right + 1.0 - end).abs() <= 2.0,
                "title {i}: ends at {right}, letter at {end}"
            );
            // One device row, under the middle of the text and inside the fill.
            let (top, bottom) = (
                mine.iter().map(|p| p.1).min().unwrap(),
                mine.iter().map(|p| p.1).max().unwrap(),
            );
            assert_eq!(top, bottom, "title {i}: one row");
            assert!(top as f32 > r.cy() * scale && (top as f32) < r.bottom() * scale);
        }
        // And every changed pixel is one of those lines.
        let count = |i: usize| {
            let r = s.title_rect(i);
            lines
                .iter()
                .filter(|&&(x, _)| x as f32 >= r.x * scale && (x as f32) < r.right() * scale)
                .count()
        };
        assert_eq!(count(0) + count(1) + count(2), lines.len());
    }
}

#[test]
fn titles_past_the_bars_right_edge_are_cut_off_there() {
    let mut s = bare(true);
    let narrow = Rect::new(0.0, 40.0, 90.0, HEIGHT);
    let bmp = drawn(1.0, DARK.page, |p| {
        s.layout(p, narrow);
        s.open_menu(1);
        draw_bar(p, &DARK, &s);
    });
    let empty = drawn(1.0, DARK.page, |_| {});
    let changed = differing(&bmp, &empty);
    assert!(
        changed.iter().any(|&(x, _)| x >= 80),
        "Options is drawn up to the edge"
    );
    assert!(changed.iter().all(|&(x, _)| x < 90), "and not past it");
}

#[test]
fn the_open_menu_is_drawn_as_a_cascade_made_by_hand_draws_pixel_for_pixel() {
    for (pal, scale) in [(&DARK, 1.0), (&LIGHT, 1.5)] {
        let mut s = strip();
        let o = title(&s, 1);
        s.press(o.0, o.1);
        let mine = drawn(scale, pal.page, |p| {
            s.layout(p, BAR);
            draw_menus(p, pal, &mut s, AREA);
        });
        let t = s.title_rect(1);
        let nodes = options_nodes(true)
            .into_iter()
            .map(MarkedNode::from)
            .collect();
        let mut by_hand = Cascade::new_marked(nodes, Rect::new(t.x, BAR.y, t.w, BAR.h))
            .access_keys(true)
            .keys_cancel_wait(true);
        by_hand.set_access_visible(false);
        let theirs = drawn(scale, pal.page, |p| by_hand.draw_in(p, pal, AREA));
        assert!(mine.pixels == theirs.pixels, "scale {scale}");
        let empty = drawn(scale, pal.page, |_| {});
        assert!(mine.pixels != empty.pixels, "something was drawn");
    }
}

#[test]
fn a_closed_strip_draws_no_menu() {
    let mut s = strip();
    let bmp = drawn(1.0, DARK.page, |p| draw_menus(p, &DARK, &mut s, AREA));
    let empty = drawn(1.0, DARK.page, |_| {});
    assert!(bmp.pixels == empty.pixels);
}

#[test]
fn the_open_menu_follows_its_title_when_the_bar_moves() {
    let mut s = strip();
    s.open_menu(1);
    place(&mut s);
    key(&mut s, KeyName::Down);
    let moved = Rect::new(120.0, 90.0, 500.0, HEIGHT);
    place_in(&mut s, moved);
    let r = s.cascade().unwrap().menu(0).unwrap().rect();
    assert_eq!((r.x, r.y), (s.title_rect(1).x, moved.bottom()));
    assert_eq!(lit_row(&s, 0), Some(1), "what was lit stays lit");
}

#[test]
fn the_menus_take_the_look_they_are_given() {
    let mut s = bare(true).with_menu_look(menu::Look::FLAT);
    place(&mut s);
    s.open_menu(0);
    place(&mut s);
    let c = s.cascade().unwrap();
    assert_eq!(c.menu(0).unwrap().look(), menu::Look::FLAT);
    assert_eq!(c.menu(0).unwrap().row_rect(0).h, 26.0);
}

// ---------------------------------------------------------------- the mock-up's picture

/// The colours of the Sprawl mock-up's window (`mock.css`, `.win`), as two palettes: one for
/// the bar, whose hover is the mock-up's 8 % (7 % light) wash over the window's ground, and
/// one for the menus, whose hover is the same wash over the popup's fill.
fn mock_palettes(dark: bool) -> (Palette, Palette) {
    let (base, ground, pop, t1, t2, t3, line, wash, k, acc) = if dark {
        (
            DARK,
            rgb(0x11131A),
            rgb(0x1E2230),
            rgb(0xEEF1F8),
            rgb(0xB9C2D6),
            rgb(0x8791A8),
            rgb(0xA0B4FF),
            rgb(0xFFFFFF),
            0.08,
            rgb(0x93C5C9),
        )
    } else {
        (
            LIGHT,
            rgb(0xE9ECF4),
            rgb(0xFFFFFF),
            rgb(0x141824),
            rgb(0x3A4258),
            rgb(0x5B647A),
            rgb(0x1B2A60),
            rgb(0x1B2A60),
            0.07,
            rgb(0x2C7C84),
        )
    };
    let line_k = if dark { 0.22 } else { 0.26 };
    let bar = Palette {
        page: ground,
        text: t1,
        muted: t2,
        faint: t3,
        hover: mix(ground, wash, k),
        accent: acc,
        popup: pop,
        popup_line: mix(pop, line, line_k),
        ..base
    };
    let menus = Palette {
        hover: mix(pop, wash, k),
        ..bar
    };
    (bar, menus)
}

/// The menus' look in the mock-up: 4 px of padding round the rows, 4 px corners on the lit
/// row, 8 px on the menu, the soft shadow.
fn mock_look() -> menu::Look {
    let mut look = menu::Look::ROUNDED;
    look.pad = 4.0;
    look.inset = 4.0;
    look.hover_radius = 4.0;
    look.soft_shadow = true;
    look
}

/// The mock-up's `t1`, state `menu`: the title row, the bar with Options open by the pointer,
/// and the Map submenu open beside its lit row. Drawn with its top-left at `origin`; the strip
/// comes back for the assertions. `by_keys` draws the keyboard's version instead: opened with
/// Alt+O, the underlines showing, Restart greyed.
fn mock_scene(p: &mut Painter, dark: bool, origin: (f32, f32), by_keys: bool) -> MenuStrip<u16> {
    let (bar_pal, menu_pal) = mock_palettes(dark);
    let (ox, oy) = origin;
    let area = Rect::new(ox, oy, AREA.w, AREA.h);
    let bar = Rect::new(ox, oy + 40.0, AREA.w, HEIGHT);
    p.fill(area, bar_pal.page);
    // The title row: Sprawl's logo block and the window's title.
    p.rbox(
        Rect::new(ox + 14.0, oy + 11.0, 18.0, 18.0),
        4.0,
        rgb(0xE8457A),
    );
    p.text(
        Face::Ui,
        12.0,
        ox + 42.0,
        oy + 20.0,
        "[C:\\] - Sprawl",
        bar_pal.muted,
        300.0,
    );
    let mut s = bare(by_keys).with_menu_look(mock_look());
    s.layout(p, bar);
    let clock = ManualClock::new();
    if by_keys {
        s.modifiers(alt());
        s.key(&KeyName::Char('o'), alt());
        s.modifiers(none());
        for _ in 0..ROW_MAP {
            s.key(&KeyName::Down, none());
        }
        s.key(&KeyName::Right, none());
    } else {
        let o = s.title_rect(1);
        s.press(o.cx(), o.cy());
        s.cascade_mut().unwrap().place_in(p, area);
        let row = s.cascade().unwrap().menu(0).unwrap().row_rect(ROW_MAP);
        let _ = s.route_pointer(row.x + 60.0, row.cy(), clock.now());
        clock.advance(submenu::DELAY);
        s.tick(clock.now());
    }
    draw_bar(p, &bar_pal, &s);
    draw_menus(p, &menu_pal, &mut s, area);
    s
}

/// The rightmost device column in the band of `row` that is not `ground`, left of `limit`.
fn rightmost_ink(bmp: &Bitmap, scale: f32, row: Rect, ground: Rgb, limit: f32) -> usize {
    let (y0, y1) = (
        ((row.y + 6.0) * scale) as usize,
        ((row.bottom() - 6.0) * scale) as usize,
    );
    let (x0, x1) = ((row.x * scale) as usize, (limit * scale) as usize);
    (x0..x1)
        .rev()
        .find(|&x| (y0..y1).any(|y| is_ink(dev(bmp, x, y), ground)))
        .unwrap_or(x0)
}

/// Whether `c` is something drawn on `ground` and not `ground` under a shadow's tint: a
/// channel differs by more than 40.
fn is_ink(c: Rgb, ground: Rgb) -> bool {
    (0..3).any(|i| c[i].abs_diff(ground[i]) > 40)
}

/// Whether anything but `ground` is drawn in the check column of `row`.
fn has_mark(bmp: &Bitmap, scale: f32, row: Rect, ground: Rgb) -> bool {
    let (x0, x1) = (
        ((row.x + 10.0) * scale) as usize,
        ((row.x + 26.0) * scale) as usize,
    );
    let (y0, y1) = (
        ((row.y + 8.0) * scale) as usize,
        ((row.bottom() - 8.0) * scale) as usize,
    );
    (x0..x1).any(|x| (y0..y1).any(|y| is_ink(dev(bmp, x, y), ground)))
}

#[test]
fn the_mockups_options_menu_is_drawn_with_its_title_filled_its_columns_in_line_and_no_text_cut() {
    for dark in [true, false] {
        for scale in [1.0, 1.5] {
            let (bar_pal, menu_pal) = mock_palettes(dark);
            let mut strip = None;
            let mut widths = Vec::new();
            let bmp = drawn(scale, bar_pal.page, |p| {
                let s = mock_scene(p, dark, (0.0, 0.0), false);
                for menu in [options_nodes(false), map()] {
                    let widest = menu
                        .iter()
                        .map(|n| p.measure(Face::Ui, menu::TEXT, &parse_access(&n.item.label).text))
                        .fold(0.0, f32::max);
                    widths.push(widest);
                }
                strip = Some(s);
            });
            let s = strip.unwrap();
            let what = format!("dark {dark}, scale {scale}");

            // The bar: Options on the hover fill, File and Help on the ground.
            let (x, y) = pad_point(&s, 1);
            assert_eq!(at(&bmp, scale, x, y), bar_pal.hover, "{what}");
            for i in [0, 2] {
                // The ground, but for the tint of the menu's soft shadow, which reaches up
                // over the bar.
                let (x, y) = pad_point(&s, i);
                let c = at(&bmp, scale, x, y);
                let off = (0..3)
                    .map(|k| c[k].abs_diff(bar_pal.page[k]))
                    .max()
                    .unwrap();
                assert!(off <= 4, "{what}: title {i} is {c:?}");
            }
            assert!(!s.access_visible(), "opened by the pointer: no underlines");

            // The menu: under its title, at the bar's lower edge, in the popup's colour.
            let c = s.cascade().unwrap();
            assert_eq!(c.depth(), 2, "{what}");
            let (root, sub) = (c.menu(0).unwrap(), c.menu(1).unwrap());
            let r = root.rect();
            assert_eq!((r.x, r.y), (s.title_rect(1).x, 80.0), "{what}");
            assert_eq!(at(&bmp, scale, r.cx(), r.y + 2.5), menu_pal.popup, "{what}");
            assert_eq!(
                at(&bmp, scale, r.cx(), r.y + 0.2),
                menu_pal.popup_line,
                "{what}"
            );

            // The Map row is lit and its submenu stands beside it, level with it.
            let map_row = root.row_rect(ROW_MAP);
            assert_eq!(
                at(&bmp, scale, map_row.x + 3.0, map_row.cy()),
                menu_pal.hover,
                "{what}"
            );
            let show_row = root.row_rect(ROW_SHOW);
            assert_eq!(
                at(&bmp, scale, show_row.x + 3.0, show_row.cy()),
                menu_pal.popup
            );
            let sr = sub.rect();
            assert_eq!(sr.x, r.right() + mock_look().gap, "{what}");
            assert_eq!(sub.row_rect(0).y, map_row.y, "{what}");
            assert_eq!(lit_row(&s, 1), None, "nothing is lit in the submenu");

            // Rows of 32 px, 4 px from the menu's sides; 9 px more before a separator.
            assert_eq!(
                root.row_rect(0),
                Rect::new(r.x + 4.0, r.y + 4.0, r.w - 8.0, 32.0)
            );
            assert_eq!(root.row_rect(1).y, root.row_rect(0).bottom() + 9.0);
            assert_eq!(root.row_rect(2).y, root.row_rect(1).bottom());

            // No label is cut: each menu is wide enough for its widest label after the
            // 36 px of the check column, and under the width where labels are elided.
            for (menu, widest) in [(root, widths[0]), (sub, widths[1])] {
                let row = menu.row_rect(0);
                assert!(
                    row.w >= 36.0 + widest + 8.0,
                    "{what}: {} for {widest}",
                    row.w
                );
                assert!(menu.rect().w < menu::MAX_WIDTH, "{what}");
            }

            // The shortcut texts end in one column, 10 px from the row's right.
            let (a, b) = (sub.row_rect(0), sub.row_rect(1));
            let ends =
                [a, b].map(|row| rightmost_ink(&bmp, scale, row, menu_pal.popup, row.right()));
            assert!(ends[0].abs_diff(ends[1]) <= 1, "{what}: {ends:?}");
            let want = (a.right() - 10.0) * scale;
            assert!(
                (ends[0] as f32 + 1.0 - want).abs() <= 2.0,
                "{what}: {} for {want}",
                ends[0]
            );
            // And a shortcut is clear of its label: Settings' label ends well before it.
            let settings = root.row_rect(ROW_SETTINGS);
            let label_end = settings.x + 36.0 + widths[0];
            let hint_w = settings.right() - 10.0 - label_end;
            assert!(hint_w > 0.0, "{what}");

            // The ticks: on the rows the mock-up ticks, and on no other.
            for (i, on) in [
                false, false, false, false, false, true, false, false, true, false,
            ]
            .into_iter()
            .enumerate()
            {
                let ground = if i == ROW_MAP {
                    menu_pal.hover
                } else {
                    menu_pal.popup
                };
                assert_eq!(
                    has_mark(&bmp, scale, root.row_rect(i), ground),
                    on,
                    "{what}: row {i}"
                );
            }
            for (i, on) in [true, true, false, true, false, true, true, false]
                .into_iter()
                .enumerate()
            {
                assert_eq!(
                    has_mark(&bmp, scale, sub.row_rect(i), menu_pal.popup),
                    on,
                    "{what}: sub {i}"
                );
            }

            // The arrows of the rows that open a submenu, at the row's right.
            for i in [ROW_SHOW, 2, 4] {
                let row = root.row_rect(i);
                let end = rightmost_ink(&bmp, scale, row, menu_pal.popup, row.right());
                assert!(end as f32 > (row.right() - 18.0) * scale, "{what}: row {i}");
                assert!(
                    (end as f32) < (row.right() - 6.0) * scale,
                    "{what}: row {i}"
                );
            }
        }
    }
}

/// `cargo test -p mdshared-ui menu_strip_sheet -- --ignored`, then open
/// target/specimen/menu-strip.png and menu-strip-150.png: the mock-up's Options menu as the
/// pointer opens it (left) and as the keyboard does (right), light over dark.
#[test]
#[ignore = "writes target/specimen/menu-strip*.png for a person to look at"]
fn menu_strip_sheet() {
    for (scale, file) in [(1.0, "menu-strip.png"), (1.5, "menu-strip-150.png")] {
        let (w, h) = (2.0 * AREA.w, 2.0 * AREA.h);
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (row, dark) in [false, true].into_iter().enumerate() {
            for (col, by_keys) in [false, true].into_iter().enumerate() {
                let origin = (col as f32 * AREA.w, row as f32 * AREA.h);
                let old = p.clip(Rect::new(origin.0, origin.1, AREA.w, AREA.h));
                mock_scene(&mut p, dark, origin, by_keys);
                p.restore(old);
            }
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}

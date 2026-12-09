//! Tests of the in-window menu bar's keys and layout: the shared menus and helpers the
//! sibling files use (`menu_strip_pointer_tests.rs`, `menu_strip_draw_tests.rs`), the layout,
//! Alt and F10, and the keys in the bar and in an open menu.

use super::*;
use crate::gfx::Gfx;
use crate::menu::Item;
use mdshared_text::Bitmap;

/// The window the tests lay the bar out in: a title row of 40 px, then the bar.
pub(super) const AREA: Rect = Rect::new(0.0, 0.0, 700.0, 520.0);
pub(super) const BAR: Rect = Rect::new(0.0, 40.0, 700.0, HEIGHT);

pub(super) const NEW: u16 = 1;
pub(super) const OPEN: u16 = 2;
pub(super) const EXIT: u16 = 3;
pub(super) const SETTINGS: u16 = 10;
pub(super) const SHOW: u16 = 11;
pub(super) const SIZES: u16 = 12;
pub(super) const MAP: u16 = 13;
pub(super) const SORT: u16 = 14;
pub(super) const SCAN: u16 = 15;
pub(super) const RESTART: u16 = 16;
pub(super) const ALWAYS: u16 = 17;
pub(super) const EXPLORER: u16 = 18;
pub(super) const WIZARD: u16 = 19;
pub(super) const ABOUT: u16 = 30;
pub(super) const UPDATES: u16 = 31;
pub(super) const MAP_3D: u16 = 130;
pub(super) const MAP_AA: u16 = 137;

/// The rows of Options in the tests, by their place in the menu.
pub(super) const ROW_SETTINGS: usize = 0;
pub(super) const ROW_SHOW: usize = 1;
pub(super) const ROW_MAP: usize = 3;
pub(super) const ROW_SCAN: usize = 5;
pub(super) const ROW_RESTART: usize = 6;

pub(super) fn file() -> TopMenu<u16> {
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
pub(super) fn map() -> Vec<Node<u16>> {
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
pub(super) fn options_nodes(elevated: bool) -> Vec<Node<u16>> {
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

pub(super) fn help() -> TopMenu<u16> {
    TopMenu::new(
        "&Help",
        vec![
            Item::new(ABOUT, "&About Sprawl").into(),
            Item::new(UPDATES, "Check for &Updates").into(),
        ],
    )
}

pub(super) fn bare(elevated: bool) -> MenuStrip<u16> {
    MenuStrip::new(vec![
        file(),
        TopMenu::new("&Options", options_nodes(elevated)),
        help(),
    ])
}

/// Lays the strip out in `bar` and places its open menu, with a painter that draws nowhere.
pub(super) fn place_in(s: &mut MenuStrip<u16>, bar: Rect) {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    s.layout(&mut p, bar);
    if let Some(c) = s.cascade_mut() {
        c.place_in(&mut p, AREA);
    }
}

pub(super) fn place(s: &mut MenuStrip<u16>) {
    place_in(s, BAR);
}

/// File, Options (Restart greyed) and Help, laid out.
pub(super) fn strip() -> MenuStrip<u16> {
    let mut s = bare(true);
    place(&mut s);
    s
}

pub(super) fn none() -> Mods {
    Mods::default()
}

pub(super) fn alt() -> Mods {
    Mods {
        alt: true,
        ..Mods::default()
    }
}

pub(super) fn key(s: &mut MenuStrip<u16>, k: KeyName) -> Outcome<u16> {
    let out = s.key(&k, none());
    place(s);
    out
}

/// Alt pressed and let go.
pub(super) fn tap_alt(s: &mut MenuStrip<u16>) -> Outcome<u16> {
    s.modifiers(alt());
    s.modifiers(none())
}

/// The middle of the title `i`.
pub(super) fn title(s: &MenuStrip<u16>, i: usize) -> (f32, f32) {
    let r = s.title_rect(i);
    (r.cx(), r.cy())
}

/// A point 20 px into row `row` of the open menu at `level`.
pub(super) fn on(s: &MenuStrip<u16>, level: usize, row: usize) -> (f32, f32) {
    let r = s.cascade().unwrap().menu(level).unwrap().row_rect(row);
    (r.x + 20.0, r.cy())
}

pub(super) fn press(s: &mut MenuStrip<u16>, at: (f32, f32)) -> Outcome<u16> {
    let out = s.press(at.0, at.1);
    place(s);
    out
}

/// The lit row of the open menu at `level`.
pub(super) fn lit_row(s: &MenuStrip<u16>, level: usize) -> Option<usize> {
    s.cascade()
        .and_then(|c| c.menu(level))
        .and_then(|m| m.hover)
}

pub(super) fn depth(s: &MenuStrip<u16>) -> usize {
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

// ---------------------------------------------------------------- modified letters

fn ctrl() -> Mods {
    Mods {
        ctrl: true,
        ..Mods::default()
    }
}

/// AltGr, as Windows reports it: Control and Alt.
fn altgr() -> Mods {
    Mods {
        ctrl: true,
        alt: true,
        ..Mods::default()
    }
}

/// The Mac's Control key, which is not its primary modifier.
fn mac_control() -> Mods {
    Mods {
        control: true,
        ..Mods::default()
    }
}

fn shift() -> Mods {
    Mods {
        shift: true,
        ..Mods::default()
    }
}

#[test]
fn control_or_altgr_with_a_matching_letter_chooses_and_opens_nothing_in_an_open_menu() {
    for mods in [ctrl(), altgr(), mac_control()] {
        let mut s = strip();
        s.open_menu(1);
        place(&mut s);
        // W is Setup Wizard and M opens Map, both in the root.
        assert_eq!(
            s.key(&KeyName::Char('w'), mods),
            Outcome::Nothing,
            "{mods:?}"
        );
        assert_eq!(
            s.key(&KeyName::Char('m'), mods),
            Outcome::Nothing,
            "{mods:?}"
        );
        assert_eq!((s.open(), depth(&s)), (Some(1), 1), "{mods:?}");
        assert_eq!(lit_row(&s, 0), Some(ROW_SETTINGS), "{mods:?}");
        // In the Map submenu, 3 is 3D and L opens 3D Antialiasing.
        key(&mut s, KeyName::Char('m'));
        assert_eq!(depth(&s), 2);
        assert_eq!(
            s.key(&KeyName::Char('3'), mods),
            Outcome::Nothing,
            "{mods:?}"
        );
        assert_eq!(
            s.key(&KeyName::Char('l'), mods),
            Outcome::Nothing,
            "{mods:?}"
        );
        assert_eq!((s.open(), depth(&s)), (Some(1), 2), "{mods:?}");
        // Without the modifier the same letter is the menu's.
        assert_eq!(key(&mut s, KeyName::Char('3')), Outcome::Chosen(MAP_3D));
    }
}

#[test]
fn control_or_altgr_with_a_letter_opens_no_title_from_a_lit_title_or_when_idle() {
    for mods in [ctrl(), altgr(), mac_control()] {
        let mut s = strip();
        assert_eq!(
            s.key(&KeyName::Char('f'), mods),
            Outcome::Ignored,
            "{mods:?}"
        );
        assert!(!s.is_active());
        key(&mut s, KeyName::F(10));
        assert_eq!(
            s.key(&KeyName::Char('h'), mods),
            Outcome::Nothing,
            "{mods:?}"
        );
        assert_eq!((s.lit(), s.open()), (Some(0), None), "{mods:?}");
    }
}

#[test]
fn shift_with_a_letter_is_the_letter_in_an_open_menu() {
    let mut s = strip();
    s.open_menu(1);
    place(&mut s);
    assert_eq!(s.key(&KeyName::Char('W'), shift()), Outcome::Chosen(WIZARD));
}

#[test]
fn with_alt_keys_off_neither_alt_nor_alt_and_a_letter_reaches_the_bar() {
    let mut s = strip();
    s.set_alt_keys(false);
    assert_eq!(s.modifiers(alt()), Outcome::Ignored);
    assert!(!s.access_visible());
    assert_eq!(s.modifiers(none()), Outcome::Ignored);
    assert!(!s.is_active(), "Alt let go lights nothing");
    assert_eq!(s.key(&KeyName::Char('f'), alt()), Outcome::Ignored);
    assert!(!s.is_active());
    // F10 still works; in an open menu Alt+letter is the letter alone.
    assert_eq!(key(&mut s, KeyName::F(10)), Outcome::Changed);
    key(&mut s, KeyName::Down);
    assert_eq!(s.open(), Some(0));
    // H is no key of File's items: with Alt it would move to Help.
    assert_eq!(s.key(&KeyName::Char('h'), alt()), Outcome::Nothing);
    assert_eq!(s.open(), Some(0));
    assert_eq!(
        s.modifiers(alt()),
        Outcome::Ignored,
        "Alt does not close it"
    );
    assert_eq!(s.open(), Some(0));
    // Turned on again, Alt is the bar's.
    s.modifiers(none());
    s.close();
    s.set_alt_keys(true);
    tap_alt(&mut s);
    assert_eq!(s.lit(), Some(0));
}

#[test]
fn turning_alt_keys_off_forgets_a_half_made_alt_press() {
    let mut s = strip();
    s.modifiers(alt());
    assert_eq!(s.access_visible(), !MAC);
    s.set_alt_keys(false);
    assert!(!s.access_visible());
    s.set_alt_keys(true);
    assert_eq!(s.modifiers(none()), Outcome::Ignored);
    assert!(!s.is_active());
}

// ---------------------------------------------------------------- odd menus

#[test]
fn of_two_titles_with_one_access_key_the_first_opens_and_a_title_with_none_is_reached_by_arrows() {
    let mut s = MenuStrip::new(vec![
        file(),
        TopMenu::new("&Fonts", vec![Item::new(40u16, "&Bigger").into()]),
        TopMenu::new("Plain", vec![Item::new(41u16, "&Thing").into()]),
    ]);
    place(&mut s);
    assert_eq!(s.key(&KeyName::Char('f'), alt()), Outcome::Changed);
    assert_eq!(s.open(), Some(0), "the first title that marks F");
    s.close();
    // P marks nothing: Plain has no access key.
    assert_eq!(s.key(&KeyName::Char('p'), alt()), Outcome::Ignored);
    key(&mut s, KeyName::F(10));
    assert_eq!(key(&mut s, KeyName::Char('p')), Outcome::Nothing);
    assert_eq!(key(&mut s, KeyName::Char('f')), Outcome::Changed);
    assert_eq!(s.open(), Some(0));
    key(&mut s, KeyName::Escape);
    key(&mut s, KeyName::Left);
    assert_eq!(s.lit(), Some(2));
    key(&mut s, KeyName::Down);
    assert_eq!(s.open(), Some(2));
    assert_eq!(key(&mut s, KeyName::Char('t')), Outcome::Chosen(41));
}

#[test]
fn a_menu_whose_rows_are_all_disabled_opens_lights_nothing_and_chooses_nothing() {
    let mut s = MenuStrip::new(vec![
        file(),
        TopMenu::new(
            "&Greyed",
            vec![
                Item::new(50u16, "&One").enabled(false).into(),
                Item::new(51u16, "&Two").enabled(false).into(),
            ],
        ),
    ]);
    place(&mut s);
    assert_eq!(s.key(&KeyName::Char('g'), alt()), Outcome::Changed);
    place(&mut s);
    assert_eq!(s.open(), Some(1));
    assert_eq!(lit_row(&s, 0), None);
    for k in [
        KeyName::Down,
        KeyName::Up,
        KeyName::End,
        KeyName::Enter,
        KeyName::Space,
        KeyName::Char('o'),
        KeyName::Char('t'),
    ] {
        let out = key(&mut s, k.clone());
        assert!(!matches!(out, Outcome::Chosen(_)), "{k:?}: {out:?}");
        assert_eq!((s.open(), lit_row(&s, 0)), (Some(1), None), "{k:?}");
    }
    let row = on(&s, 0, 0);
    assert_eq!(press(&mut s, row), Outcome::Nothing);
    assert_eq!(s.open(), Some(1));
    assert_eq!(key(&mut s, KeyName::Right), Outcome::Changed);
    assert_eq!(s.open(), Some(0), "Right still moves to the next title");
}

//! Tests of the menu bar's joined mode, by pixels: off by default, the four steps as a caller
//! does them by hand, unjoined when the menu cannot hang flush, following the pointer and the
//! keys, the underlines, and the frosted tab. The shared menus are in `menu_strip_tests.rs`;
//! the frosted menus' own tests and sheet are in `menu_glass_tests.rs`.
//!
//! The sheet: `cargo test --release -p mdshared-ui menu_strip_joined_sheet -- --ignored`, then
//! open `target/specimen/menu-strip-joined.png` and `menu-strip-joined-150.png`.

use super::tests::*;
use super::*;
use crate::gfx::{Gfx, Rgb, rgb};
use crate::menu::{Glass, Item, Look, join_over, join_under, joins};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

/// A bitmap of `AREA` at `scale`: the page, the bar in the palette's `bar`, then `f`.
fn drawn(scale: f32, pal: &Palette, f: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new((AREA.w * scale) as u32, (AREA.h * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    ground(&mut p, pal);
    f(&mut p);
    bmp
}

/// What is under the bar and the menus: the page, the bar, and a block of colour under where
/// the menus open.
fn ground(p: &mut Painter, pal: &Palette) {
    p.fill(AREA, pal.page);
    p.fill(BAR, pal.bar);
    p.fill(Rect::new(60.0, 100.0, 200.0, 200.0), BLOCK);
}

/// The block of colour under the menus, and a second one that reaches under the bar.
const BLOCK: Rgb = [220, 60, 110];

fn at(bmp: &Bitmap, scale: f32, x: f32, y: f32) -> Rgb {
    dev(bmp, (x * scale) as usize, (y * scale) as usize)
}

/// The colour of the device pixel `x`, `y`.
fn dev(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let o = (y * bmp.width as usize + x) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// The strip of the tests with Options open by a press, joined or not, in `look`.
fn open(look: Look, joined: bool) -> MenuStrip<u16> {
    let mut s = bare(true).with_menu_look(look).joined(joined);
    place(&mut s);
    let o = title(&s, 1);
    s.press(o.0, o.1);
    place(&mut s);
    s
}

fn soft() -> Look {
    let mut look = Look::ROUNDED;
    look.soft_shadow = true;
    look
}

fn frosted() -> Look {
    let mut look = Look::ROUNDED;
    look.glass = Some(Glass::DEFAULT);
    look
}

/// The whole of a strip's drawing.
fn draw(p: &mut Painter, pal: &Palette, s: &mut MenuStrip<u16>) {
    s.layout(p, BAR);
    draw_bar(p, pal, s);
    draw_menus(p, pal, s, AREA);
}

#[test]
fn a_strip_is_not_joined_until_it_is_asked_to_be() {
    let mut s = bare(true);
    assert!(!s.is_joined());
    s.set_joined(true);
    assert!(s.is_joined());
    assert!(!bare(true).joined(true).joined(false).is_joined());
    // Asked or not, off draws what a strip has always drawn.
    for pal in [&DARK, &LIGHT] {
        let (mut a, mut b) = (open(Look::ROUNDED, false), bare(true));
        place(&mut b);
        let o = title(&b, 1);
        b.press(o.0, o.1);
        b.set_joined(true);
        b.set_joined(false);
        let (a, b) = (
            drawn(1.0, pal, |p| draw(p, pal, &mut a)),
            drawn(1.0, pal, |p| draw(p, pal, &mut b)),
        );
        assert!(a.pixels == b.pixels);
    }
}

#[test]
fn the_tab_is_the_titles_fill_carried_down_to_the_bars_foot() {
    let s = strip();
    for i in 0..3 {
        let (t, tab) = (s.title_rect(i), s.tab_rect(i));
        assert_eq!((tab.x, tab.y, tab.w), (t.x, t.y, t.w));
        assert_eq!(tab.bottom(), BAR.bottom());
    }
    assert_eq!(s.tab_rect(3), Rect::default(), "past the last title");
    assert_eq!(bare(true).tab_rect(0), Rect::default(), "not laid out");
    let mut bad = bare(true);
    place_in(&mut bad, Rect::new(0.0, f32::NAN, 500.0, HEIGHT));
    assert_eq!(bad.tab_rect(0), Rect::default());
}

#[test]
fn with_nothing_open_a_joined_strip_draws_as_an_unjoined_one() {
    for pal in [&DARK, &LIGHT] {
        let states: [fn(&mut MenuStrip<u16>); 3] = [
            |_| {},
            |s| {
                tap_alt(s);
            },
            |s| {
                let t = title(s, 2);
                let _ = s.route_pointer(t.0, t.1, std::time::Instant::now());
            },
        ];
        for set in states {
            let (mut a, mut b) = (strip().joined(true), strip());
            set(&mut a);
            set(&mut b);
            let (a, b) = (
                drawn(1.0, pal, |p| draw(p, pal, &mut a)),
                drawn(1.0, pal, |p| draw(p, pal, &mut b)),
            );
            assert!(a.pixels == b.pixels);
        }
    }
}

/// What an application drew by hand before the strip could: the bar with nothing lit, the
/// tab's shadow, the menus, the tab, and the title's text again with its underline.
fn by_hand(p: &mut Painter, pal: &Palette, s: &mut MenuStrip<u16>, look: &Look) {
    let mut idle = bare(true);
    idle.set_access_always(s.access_visible());
    idle.layout(p, BAR);
    draw_bar(p, pal, &idle);
    s.layout(p, BAR);
    let i = s.open().unwrap();
    let fill = s.title_rect(i);
    let tab = Rect::new(fill.x, fill.y, fill.w, BAR.bottom() - fill.y);
    s.cascade_mut().unwrap().place_in(p, AREA);
    let menu = s.cascade().unwrap().menu(0).unwrap().rect();
    assert!(joins(tab, menu));
    join_under(p, pal, look, tab);
    draw_menus(p, pal, s, AREA);
    assert!(join_over(p, pal, look, tab, menu));
    let parsed = parse_access(s.menu(i).unwrap().title());
    let (x, size) = (fill.x + s.look().pad, s.look().text);
    p.text(
        Face::Ui,
        size,
        x,
        fill.cy(),
        &parsed.text,
        pal.text,
        f32::INFINITY,
    );
    if let Some(key) = parsed.key.filter(|_| s.access_visible()) {
        p.underline_range(Face::Ui, size, x, fill.cy(), &parsed.text, key, pal.text);
    }
}

#[test]
fn a_joined_strip_draws_the_four_steps_as_a_caller_did_them_by_hand_pixel_for_pixel() {
    for pal in [&DARK, &LIGHT] {
        for scale in [1.0f32, 1.5] {
            for look in [Look::ROUNDED, soft(), Look::FLAT] {
                for by_keys in [false, true] {
                    let make = |joined: bool| {
                        let mut s = open(look, joined);
                        if by_keys {
                            // Alt+O: the menu opens with the underlines showing.
                            s.close();
                            s.modifiers(alt());
                            s.key(&KeyName::Char('o'), alt());
                            s.modifiers(none());
                            assert!(s.access_visible() || MAC);
                        }
                        s
                    };
                    let (mut mine, mut theirs) = (make(true), make(false));
                    let a = drawn(scale, pal, |p| draw(p, pal, &mut mine));
                    let b = drawn(scale, pal, |p| by_hand(p, pal, &mut theirs, &look));
                    assert!(a.pixels == b.pixels, "{scale} {look:?} keys {by_keys}");
                }
            }
        }
    }
}

#[test]
fn the_tab_is_the_menus_fill_with_no_line_between_them_and_the_text_on_it() {
    for pal in [&DARK, &LIGHT] {
        for scale in [1.0f32, 1.5] {
            let mut s = open(Look::ROUNDED, true);
            let bmp = drawn(scale, pal, |p| draw(p, pal, &mut s));
            let (tab, menu) = (s.tab_rect(1), s.cascade().unwrap().menu(0).unwrap().rect());
            assert!(joins(tab, menu));
            // The padding of the tab, the seam under it, and the menu below: one fill.
            for (x, y) in [
                (tab.x + 5.0, tab.y + 3.0),
                (tab.x + 5.0, menu.y + 0.2),
                (tab.x + 5.0, menu.y - 0.8),
                (tab.x + 5.0, menu.y + 2.0),
            ] {
                assert_eq!(at(&bmp, scale, x, y), pal.popup, "({x}, {y})");
            }
            // The line runs over the tab's top and down its left side.
            let d = |v: f32| (v * scale).round() as usize;
            assert_eq!(dev(&bmp, d(tab.cx()), d(tab.y)), pal.popup_line);
            assert_eq!(dev(&bmp, d(tab.x), d(tab.cy())), pal.popup_line);
            // The title's text is on the tab: ink between the paddings.
            let ink = (0..(tab.w * scale) as usize)
                .filter(|dx| {
                    let x = tab.x + *dx as f32 / scale;
                    at(&bmp, scale, x, tab.y + (s.title_rect(1).h / 2.0)) != pal.popup
                })
                .count();
            assert!(ink > 8, "{ink}");
            // The other titles are plain: no fill behind File, only the tab's shadow.
            let file = s.title_rect(0);
            let c = at(&bmp, scale, file.x + 3.0, file.y + 3.0);
            assert!(c != pal.hover && c != pal.popup, "{c:?}");
        }
    }
}

#[test]
fn a_menu_that_cannot_hang_flush_under_its_title_is_drawn_unjoined() {
    for pal in [&DARK, &LIGHT] {
        // The bar at the foot of the area: the menu opens above it.
        let low = Rect::new(0.0, AREA.h - HEIGHT - 8.0, AREA.w, HEIGHT);
        let frame = |joined: bool| {
            let mut s = open(Look::ROUNDED, joined);
            let bmp = drawn(1.0, pal, |p| {
                s.layout(p, low);
                draw_bar(p, pal, &s);
                draw_menus(p, pal, &mut s, AREA);
            });
            let menu = s.cascade().unwrap().menu(0).unwrap();
            assert!(menu.opened_above());
            assert!(!joins(s.tab_rect(1), menu.rect()));
            bmp
        };
        let (a, b) = (frame(true), frame(false));
        assert!(a.pixels == b.pixels);
        // A title cut off by the bar's right edge is no tab either.
        let short = Rect::new(0.0, 40.0, 120.0, HEIGHT);
        let frame = |joined: bool| {
            let mut s = open(Look::ROUNDED, joined);
            drawn(1.0, pal, |p| {
                s.layout(p, short);
                assert!(s.title_rect(1).right() > short.right());
                draw_bar(p, pal, &s);
                draw_menus(p, pal, &mut s, AREA);
            })
        };
        let (a, b) = (frame(true), frame(false));
        assert!(a.pixels == b.pixels);
    }
}

#[test]
fn the_tab_follows_the_open_menu_along_the_bar_by_the_pointer_and_by_the_keys() {
    let pal = &DARK;
    let mut s = open(Look::ROUNDED, true);
    let shows_tab = |s: &mut MenuStrip<u16>, i: usize| {
        let bmp = drawn(1.0, pal, |p| draw(p, pal, s));
        for k in 0..3 {
            let t = s.title_rect(k);
            // The tab is the menu's fill; no other title is (the one the pointer rests on
            // has the bar's highlight).
            let c = at(&bmp, 1.0, t.x + 5.0, t.y + 3.0);
            assert_eq!(c == pal.popup, k == i, "title {k}, open {i}: {c:?}");
        }
        let (tab, menu) = (s.tab_rect(i), s.cascade().unwrap().menu(0).unwrap().rect());
        assert!(joins(tab, menu));
        assert_eq!(
            at(&bmp, 1.0, tab.x + 5.0, menu.y + 0.2),
            pal.popup,
            "the seam"
        );
    };
    shows_tab(&mut s, 1);
    // The pointer comes onto Help with the menu open: Help's opens, and has the tab.
    let h = title(&s, 2);
    let _ = s.route_pointer(h.0, h.1, std::time::Instant::now());
    place(&mut s);
    assert_eq!(s.open(), Some(2));
    shows_tab(&mut s, 2);
    // Left by the keys: back to Options; again: File; again: round to Help.
    for want in [1, 0, 2] {
        key(&mut s, KeyName::Left);
        assert_eq!(s.open(), Some(want));
        shows_tab(&mut s, want);
    }
}

#[test]
fn under_high_contrast_the_tab_keeps_the_menus_colours() {
    let pal = &DARK;
    let mut s = open(Look::ROUNDED, true);
    s.set_high_contrast(true);
    place(&mut s);
    let bmp = drawn(1.0, pal, |p| draw(p, pal, &mut s));
    let tab = s.tab_rect(1);
    assert_eq!(at(&bmp, 1.0, tab.x + 5.0, tab.y + 3.0), pal.popup);
}

#[test]
fn the_menu_joins_in_an_area_from_the_bar_down_and_not_in_one_from_the_bars_foot() {
    let pal = &LIGHT;
    // The window from the bar's top down, as an application that keeps its menus off the
    // title row gives: joined, and the tab's shadow is not cut at the area's top.
    let from_bar = Rect::new(0.0, BAR.y, AREA.w, AREA.h - BAR.y);
    let mut s = open(Look::ROUNDED, true);
    let bmp = drawn(1.0, pal, |p| {
        s.layout(p, BAR);
        draw_bar(p, pal, &s);
        draw_menus(p, pal, &mut s, from_bar);
    });
    let (tab, menu) = (s.tab_rect(1), s.cascade().unwrap().menu(0).unwrap().rect());
    assert!(joins(tab, menu));
    assert_eq!(at(&bmp, 1.0, tab.x + 5.0, tab.y + 3.0), pal.popup);
    assert_eq!(at(&bmp, 1.0, tab.x + 5.0, menu.y + 0.2), pal.popup);
    assert_ne!(
        at(&bmp, 1.0, tab.cx(), BAR.y - 1.0),
        pal.page,
        "the shadow above the bar"
    );
    // From the bar's foot down the menu is placed a few px inside the area, off the bar:
    // unjoined, as an unjoined strip draws it.
    let below = Rect::new(0.0, BAR.bottom(), AREA.w, AREA.h - BAR.bottom());
    let frame = |joined: bool| {
        let mut s = open(Look::ROUNDED, joined);
        let bmp = drawn(1.0, pal, |p| {
            s.layout(p, BAR);
            draw_bar(p, pal, &s);
            draw_menus(p, pal, &mut s, below);
        });
        let menu = s.cascade().unwrap().menu(0).unwrap().rect();
        assert!(!joins(s.tab_rect(1), menu));
        bmp
    };
    let (a, b) = (frame(true), frame(false));
    assert!(a.pixels == b.pixels);
}

#[test]
fn a_frosted_joined_strip_frosts_tab_and_menu_as_one_surface_from_one_copy() {
    for pal in [&DARK, &LIGHT] {
        for scale in [1.0f32, 1.5] {
            let mut s = open(frosted(), true);
            let mut bmp = Bitmap::new((AREA.w * scale) as u32, (AREA.h * scale) as u32);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            let taken = |s: &MenuStrip<u16>| s.cascade().unwrap().menu(0).unwrap().glass_taken();
            let under = |p: &mut Painter, block: Rgb| {
                ground(p, pal);
                p.fill(Rect::new(60.0, 44.0, 200.0, 200.0), block);
            };
            for _ in 0..3 {
                under(&mut p, BLOCK);
                draw(&mut p, pal, &mut s);
            }
            assert_eq!(taken(&s), 1);
            let (tab, menu) = (s.tab_rect(1), s.cascade().unwrap().menu(0).unwrap().rect());
            // The tab stands over the block of colour: its fill shows it, as the menu's does.
            let (in_tab, in_menu) = (
                at(p.bmp, scale, tab.x + 5.0, tab.y + 3.0),
                at(p.bmp, scale, tab.x + 5.0, menu.y + 3.0),
            );
            for c in [in_tab, in_menu] {
                assert_ne!(c, pal.popup);
                assert!(c[0] as i32 - c[1] as i32 >= 6, "{c:?} shows the block");
            }
            // Down the tab's padding across the seam: no line and no step.
            let x = tab.x + 5.0;
            let mut y = tab.y + 3.0;
            let mut last = at(p.bmp, scale, x, y);
            while y < menu.y + 3.0 {
                y += 1.0 / scale;
                let c = at(p.bmp, scale, x, y);
                assert_ne!(c, pal.popup_line, "a line at {y}");
                for k in 0..3 {
                    assert!((c[k] as i32 - last[k] as i32).abs() <= 3, "a seam at {y}");
                }
                last = c;
            }
            // The content under the menu changed, and the application said so.
            s.under_changed();
            under(&mut p, [40, 200, 90]);
            draw(&mut p, pal, &mut s);
            assert_eq!(taken(&s), 2);
            let now = at(p.bmp, scale, tab.x + 5.0, menu.y + 3.0);
            assert!(
                now[1] as i32 - now[0] as i32 >= 6,
                "{now:?} shows the new block"
            );
        }
    }
    // Telling a strip with nothing open, or one that is not frosted, does nothing.
    let mut s = strip();
    s.under_changed();
    let mut s = open(Look::ROUNDED, true);
    s.under_changed();
    assert_eq!(s.cascade().unwrap().menu(0).unwrap().glass_taken(), 0);
}

#[test]
fn a_frosted_strip_that_is_not_joined_frosts_its_menus_and_leaves_the_bar_as_it_was() {
    let pal = &DARK;
    let (mut glass, mut flat) = (open(frosted(), false), open(Look::ROUNDED, false));
    let (a, b) = (
        drawn(1.0, pal, |p| draw(p, pal, &mut glass)),
        drawn(1.0, pal, |p| draw(p, pal, &mut flat)),
    );
    let menu = glass.cascade().unwrap().menu(0).unwrap().rect();
    let w = a.width as usize;
    let (pa, pb) = (a.pixels.as_chunks::<4>().0, b.pixels.as_chunks::<4>().0);
    let mut differing = 0;
    for (i, (x, y)) in pa.iter().zip(pb).enumerate() {
        if x != y {
            assert!(menu.contains((i % w) as f32, (i / w) as f32));
            differing += 1;
        }
    }
    assert!(differing > 1000);
}

/// One scene of the sheet with its top-left at `ox`, `oy`, 460 x 440: a window's bar over
/// rows of text and coloured blocks, Options open by the keyboard with its Map submenu, the
/// open title joined to its menu; opaque, or frosted.
fn sheet_scene(p: &mut Painter, pal: &Palette, ox: f32, oy: f32, glass: bool) {
    let area = Rect::new(ox, oy, 460.0, 440.0);
    let bar = Rect::new(ox, oy, 460.0, HEIGHT);
    p.fill(area, pal.page);
    p.fill(bar, pal.bar);
    let rows = [
        "Windows",
        "Program Files",
        "Users\\Public\\Videos",
        "Users\\Public\\Documents",
        "ProgramData",
        "Recovery",
        "pagefile.sys",
        "hiberfil.sys",
        "Intel",
        "PerfLogs",
        "System Volume Information",
        "Temp",
    ];
    for (i, name) in rows.iter().enumerate() {
        let y = oy + 66.0 + 26.0 * i as f32;
        p.text(Face::Ui, 13.5, ox + 20.0, y, name, pal.text, 200.0);
        p.fill(Rect::new(ox + 20.0, y + 12.0, 200.0, p.px()), pal.line);
    }
    let blocks = [
        (0.0, 0.0, 110.0, 130.0, 0xE8457A),
        (114.0, 0.0, 86.0, 76.0, 0x2C7C84),
        (114.0, 80.0, 86.0, 50.0, 0xF2B134),
        (0.0, 134.0, 70.0, 100.0, 0x4A7BE0),
        (74.0, 134.0, 126.0, 60.0, 0x7C4DD6),
        (74.0, 198.0, 126.0, 36.0, 0x38A860),
    ];
    for (x, y, w, h, c) in blocks {
        p.rbox(Rect::new(ox + 240.0 + x, oy + 60.0 + y, w, h), 3.0, rgb(c));
    }
    let mut look = if glass { frosted() } else { Look::ROUNDED };
    look.soft_shadow = true;
    let mut s = bare(false).with_menu_look(look).joined(true);
    s.layout(p, bar);
    s.modifiers(alt());
    s.key(&KeyName::Char('o'), alt());
    s.modifiers(none());
    for _ in 0..ROW_MAP {
        s.key(&KeyName::Down, none());
    }
    s.key(&KeyName::Right, none());
    draw_bar(p, pal, &s);
    draw_menus(p, pal, &mut s, area);
}

/// `cargo test --release -p mdshared-ui menu_strip_joined_sheet -- --ignored`, then open
/// target/specimen/menu-strip-joined.png and menu-strip-joined-150.png: the joined strip
/// opaque (left) and frosted (right), light over dark.
#[test]
#[ignore = "writes target/specimen/menu-strip-joined*.png for a person to look at"]
fn menu_strip_joined_sheet() {
    for (scale, file) in [
        (1.0, "menu-strip-joined.png"),
        (1.5, "menu-strip-joined-150.png"),
    ] {
        let (w, h) = (460.0, 440.0);
        let mut bmp = Bitmap::new((2.0 * w * scale) as u32, (2.0 * h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (row, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            for (col, glass) in [false, true].into_iter().enumerate() {
                let (ox, oy) = (col as f32 * w, row as f32 * h);
                let old = p.clip(Rect::new(ox, oy, w, h));
                sheet_scene(&mut p, pal, ox, oy, glass);
                p.restore(old);
            }
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}

/// A strip whose Options menu has a submenu of thirty rows, open by the keys, in an area so
/// narrow and low that the submenu stands over its parent from the area's top: over the bar
/// and the open title.
fn tall(look: Look, joined: bool) -> (MenuStrip<u16>, Rect) {
    let many = (0..30u16)
        .map(|i| Node::new(Item::new(500 + i, format!("Row {i}"))))
        .collect();
    let nodes = vec![
        Node::submenu(Item::new(400, "&Columns"), many),
        Node::new(Item::new(401, "&Settings...")),
        Node::new(Item::new(402, "&Reset")),
    ];
    let menus = vec![file(), TopMenu::new("&Options", nodes)];
    let mut s = MenuStrip::new(menus).with_menu_look(look).joined(joined);
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    s.layout(&mut p, BAR);
    s.open_menu(1);
    s.key(&KeyName::Right, none());
    s.cascade_mut().unwrap().place_in(&mut p, AREA);
    let root = s.cascade().unwrap().menu(0).unwrap().rect();
    let area = Rect::new(0.0, 0.0, root.right() + 6.0, AREA.h);
    s.cascade_mut().unwrap().place_in(&mut p, area);
    let c = s.cascade().unwrap();
    assert_eq!(c.depth(), 2);
    let (root, sub, tab) = (
        c.menu(0).unwrap().rect(),
        c.menu(1).unwrap().rect(),
        s.tab_rect(1),
    );
    assert!(joins(tab, root), "{tab:?} {root:?}");
    assert!(
        sub.contains(tab.cx(), tab.cy()) && sub.y < tab.y,
        "{sub:?} {tab:?}"
    );
    (s, area)
}

#[test]
fn a_submenu_that_stands_over_the_tab_is_drawn_over_it() {
    for pal in [&DARK, &LIGHT] {
        for scale in [1.0f32, 1.5] {
            let frame = |joined: bool| {
                let (mut s, area) = tall(Look::ROUNDED, joined);
                let bmp = drawn(scale, pal, |p| {
                    s.layout(p, BAR);
                    draw_bar(p, pal, &s);
                    draw_menus(p, pal, &mut s, area);
                });
                (bmp, s.cascade().unwrap().menu(1).unwrap().rect())
            };
            let ((a, sub), (b, _)) = (frame(true), frame(false));
            // Inside the submenu a joined strip shows what an unjoined one shows: the
            // submenu, and nothing of the tab or the title's text under it.
            let inner = sub.inset(1.0);
            let w = a.width as usize;
            let (pa, pb) = (a.pixels.as_chunks::<4>().0, b.pixels.as_chunks::<4>().0);
            for (i, (x, y)) in pa.iter().zip(pb).enumerate() {
                let at = ((i % w) as f32 / scale, (i / w) as f32 / scale);
                if inner.contains(at.0, at.1) && inner.contains(at.0 + 1.0, at.1 + 1.0) {
                    assert_eq!(x, y, "at {at:?}, scale {scale}");
                }
            }
        }
    }
}

#[test]
fn a_frosted_submenu_over_the_tab_frosts_the_finished_tab() {
    let pal = &DARK;
    let (mut s, area) = tall(frosted(), true);
    let bmp = drawn(1.0, pal, |p| {
        s.layout(p, BAR);
        draw_bar(p, pal, &s);
        draw_menus(p, pal, &mut s, area);
    });
    let (tab, sub) = (s.tab_rect(1), s.cascade().unwrap().menu(1).unwrap().rect());
    // No sharp line of the tab and no sharp letter of the title shows inside the submenu:
    // along the tab's top edge the pixels change slowly.
    let y = tab.y;
    let mut last = at(&bmp, 1.0, sub.x + 12.0, y);
    let mut x = sub.x + 13.0;
    while x < sub.right() - 12.0 {
        let c = at(&bmp, 1.0, x, y);
        for k in 0..3 {
            assert!((c[k] as i32 - last[k] as i32).abs() <= 6, "an edge at {x}");
        }
        last = c;
        x += 1.0;
    }
}

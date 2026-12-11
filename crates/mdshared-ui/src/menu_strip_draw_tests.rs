//! Tests of the in-window menu bar's drawing, by pixels, and the picture of the Sprawl
//! mock-up's "Options menu" state. The shared menus and helpers are in `menu_strip_tests.rs`.
//!
//! The sheet: `cargo test -p mdshared-ui menu_strip_sheet -- --ignored`, then open
//! `target/specimen/menu-strip.png` and `menu-strip-150.png` in the workspace.

use super::tests::*;
use super::*;
use crate::anim::{Clock, ManualClock};
use crate::gfx::{Gfx, Rgb, mix, rgb};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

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

            // The shortcut advances end in one column, 10 px from the row's right.
            // The visible ink may end sooner by a different amount for each last glyph.
            let rows = [sub.row_rect(0), sub.row_rect(1)];
            let shortcuts = drawn(scale, menu_pal.popup, |p| {
                for (row, node) in rows.into_iter().zip(map()) {
                    let hint = &node.item.hint;
                    let width = p.measure(Face::Ui, 12.0, hint);
                    p.text(
                        Face::Ui,
                        12.0,
                        row.right() - 10.0 - width,
                        row.cy(),
                        hint,
                        menu_pal.faint,
                        f32::INFINITY,
                    );
                }
            });
            for (i, row) in rows.into_iter().enumerate() {
                let end = |image| rightmost_ink(image, scale, row, menu_pal.popup, row.right());
                let expected = end(&shortcuts);
                assert!(
                    (expected as f32) > row.cx() * scale,
                    "{what}: visible shortcut {i}"
                );
                assert_eq!(end(&bmp), expected, "{what}: shortcut {i}");
            }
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

#[test]
fn the_menus_draw_nothing_outside_their_area_and_the_same_inside_it() {
    for (pal, scale) in [(&DARK, 1.0), (&LIGHT, 1.5)] {
        let mut s = strip();
        let o = title(&s, 1);
        s.press(o.0, o.1);
        place(&mut s);
        let r = s.cascade().unwrap().menu(0).unwrap().rect();
        // An area that ends a few px past the menu's right and lower edges, where the shadow
        // still reaches.
        let area = Rect::new(0.0, 0.0, r.right() + 4.0, r.bottom() + 4.0);
        let clipped = drawn(scale, pal.page, |p| {
            s.layout(p, BAR);
            draw_menus(p, pal, &mut s, area);
        });
        let free = drawn(scale, pal.page, |p| {
            s.layout(p, BAR);
            s.cascade_mut().unwrap().draw_in(p, pal, area);
        });
        let diff = differing(&clipped, &free);
        assert!(
            !diff.is_empty(),
            "scale {scale}: the shadow reaches past the area"
        );
        let (right, bottom) = (area.right() * scale, area.bottom() * scale);
        for &(x, y) in &diff {
            assert!(
                x as f32 >= right.floor() || y as f32 >= bottom.floor(),
                "scale {scale}: {x}, {y} differs inside the area"
            );
            assert_eq!(dev(&clipped, x, y), pal.page, "scale {scale}: {x}, {y}");
        }
    }
}

#[test]
fn menus_drawn_in_an_area_of_no_size_or_not_finite_draw_as_the_cascade_draws() {
    for area in [
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(f32::NAN, 0.0, 700.0, 520.0),
    ] {
        let mut s = strip();
        let o = title(&s, 1);
        s.press(o.0, o.1);
        let mine = drawn(1.0, DARK.page, |p| {
            s.layout(p, BAR);
            draw_menus(p, &DARK, &mut s, area);
        });
        let theirs = drawn(1.0, DARK.page, |p| {
            s.layout(p, BAR);
            s.cascade_mut().unwrap().draw_in(p, &DARK, area);
        });
        assert!(mine.pixels == theirs.pixels, "{area:?}");
    }
}

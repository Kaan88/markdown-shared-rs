//! More tests of frosted menus, from the review of the first version: a submenu's copy
//! follows everything its parents draw, the inks the floor holds, and the lit row.

use super::tests::*;
use super::*;
use crate::cover::contrast;
use crate::gfx::Gfx;
use crate::glyph;
use crate::keys::KeyName;
use crate::menu::Item;
use crate::submenu::{Cascade, Node};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

/// A glass whose blur is made at full size, so a copy's pixels do not depend on where its
/// rectangle starts and two frames can be compared exactly.
fn sharp() -> Look {
    let mut look = Look::ROUNDED;
    look.glass = Some(Glass::new(2.0, 0.72));
    look
}

/// A cascade whose rows carry icons and whose first row's submenu is open, by the keys; with
/// `deep`, the submenu's first row has opened a third menu. `filter` gives the root a filter
/// field holding a query every row matches.
fn nested(look: Look, deep: bool, filter: bool) -> Cascade<u8> {
    let last = vec![
        Node::new(Item::new(30u8, "Ascending").checked(true)),
        Node::new(Item::new(31, "Descending").checked(false)),
    ];
    let name = Item::new(20u8, "By Name").checked(true);
    let sub = vec![
        if deep {
            Node::submenu(name, last)
        } else {
            Node::new(name)
        },
        Node::new(Item::new(21, "By Size").checked(false)),
        Node::new(Item::new(22, "By Date Modified").checked(false)),
        Node::new(Item::new(23, "Folders First").checked(true).sep()),
    ];
    let nodes = vec![
        Node::submenu(Item::new(1, "Sort By").icon(glyph::OUTLINE), sub),
        Node::new(Item::new(2, "Open").icon(glyph::OPEN).hint("Enter")),
        Node::new(Item::new(3, "Open in Explorer").icon(glyph::FOLDER_OPEN)),
        Node::new(Item::new(4, "Rescan Folder").icon(glyph::RELOAD).hint("F5")),
        Node::new(Item::new(5, "Properties").icon(glyph::DOC).sep()),
    ];
    let mut c = Cascade::at(nodes, 20.0, 60.0).with_look(look);
    if filter {
        let root = c.menu_mut(0).unwrap();
        *root = root.clone().with_filter("Find");
        root.set_query("o");
    }
    c.key(&KeyName::Down);
    c.key(&KeyName::Right);
    if deep {
        c.key(&KeyName::Right);
    }
    assert_eq!(c.depth(), if deep { 3 } else { 2 });
    c
}

/// An area so narrow that the submenu of `c` stands over its parent, icons and all.
fn narrow(c: &mut Cascade<u8>) -> Rect {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    c.place_in(&mut p, AREA);
    let root = c.menu(0).unwrap().rect();
    let area = Rect::new(0.0, 0.0, root.right() + 6.0, H);
    c.place_in(&mut p, area);
    let (root, sub) = (c.menu(0).unwrap().rect(), c.menu(1).unwrap().rect());
    assert!(sub.x < root.x && sub.right() > root.x + 60.0, "{sub:?}");
    area
}

/// One frame: the content, then the cascade.
fn frame(p: &mut Painter, c: &mut Cascade<u8>, area: Rect) {
    content(p, &DARK, 0.0, 0.0);
    c.draw_in(p, &DARK, area);
}

/// A frame drawn once by a cascade made by `make`: what any cascade in that state shows.
fn fresh(make: impl FnOnce() -> Cascade<u8>) -> Vec<u8> {
    let mut c = make();
    let area = narrow(&mut c);
    scene(1.0, &DARK, |p| c.draw_in(p, &DARK, area)).pixels
}

fn taken(c: &Cascade<u8>) -> Vec<u32> {
    (0..c.depth())
        .map(|k| c.menu(k).unwrap().glass_taken())
        .collect()
}

#[test]
fn a_submenu_takes_a_new_copy_when_an_icon_of_its_parent_changes() {
    let mut c = nested(sharp(), false, false);
    let area = narrow(&mut c);
    let mut bmp = Bitmap::new(W as u32, H as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    frame(&mut p, &mut c, area);
    frame(&mut p, &mut c, area);
    assert_eq!(taken(&c), [1, 1]);
    // Another icon of the same size: the row's words, ticks and place are as they were.
    c.menu_mut(0).unwrap().items[1].icon = glyph::RECENT;
    frame(&mut p, &mut c, area);
    assert_eq!(taken(&c), [1, 2]);
    let want = fresh(|| {
        let mut c = nested(sharp(), false, false);
        c.menu_mut(0).unwrap().items[1].icon = glyph::RECENT;
        c
    });
    assert!(p.bmp.pixels == want, "the frame is a new cascade's");
    // And the copy is kept again.
    frame(&mut p, &mut c, area);
    assert_eq!(taken(&c), [1, 2]);
}

#[test]
fn a_submenu_takes_a_new_copy_when_only_its_parents_glass_changes() {
    let mut other = sharp();
    other.glass = Some(Glass::new(2.0, 0.93));
    let mut c = nested(sharp(), false, false);
    let area = narrow(&mut c);
    let mut bmp = Bitmap::new(W as u32, H as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    frame(&mut p, &mut c, area);
    assert_eq!(taken(&c), [1, 1]);
    c.menu_mut(0).unwrap().set_look(other);
    frame(&mut p, &mut c, area);
    assert_eq!(taken(&c), [2, 2]);
    let want = fresh(|| {
        let mut c = nested(sharp(), false, false);
        c.menu_mut(0).unwrap().set_look(other);
        c
    });
    assert!(p.bmp.pixels == want);
}

#[test]
fn a_submenu_takes_a_new_copy_when_the_text_in_its_parents_filter_changes() {
    // The read region must reach the filter above the first row even when the system
    // font changes the submenu's size and placement.
    let mut look = sharp();
    look.glass = Some(Glass::new(32.0, 0.72));
    let mut c = nested(look, false, true);
    let area = narrow(&mut c);
    let mut bmp = Bitmap::new(W as u32, H as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    frame(&mut p, &mut c, area);
    frame(&mut p, &mut c, area);
    assert_eq!(taken(&c), [1, 1]);
    let rects = (c.menu(0).unwrap().rect(), c.menu(1).unwrap().rect());
    let before = p.bmp.pixels.clone();
    // The query's letter in the other case: the same rows match, the field's drawing changes.
    let field = c.menu_mut(0).unwrap().filter_field_mut().unwrap();
    field.field_mut().set_text("O");
    frame(&mut p, &mut c, area);
    assert_eq!(
        rects,
        (c.menu(0).unwrap().rect(), c.menu(1).unwrap().rect())
    );
    assert!(p.bmp.pixels != before, "the letter is drawn");
    assert_eq!(taken(&c), [1, 2]);
}

#[test]
fn every_level_over_a_changed_menu_takes_a_new_copy() {
    let mut c = nested(sharp(), true, false);
    let area = narrow(&mut c);
    let mut bmp = Bitmap::new(W as u32, H as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    frame(&mut p, &mut c, area);
    frame(&mut p, &mut c, area);
    assert_eq!(taken(&c), [1, 1, 1]);
    c.menu_mut(0).unwrap().items[1].icon = glyph::RECENT;
    frame(&mut p, &mut c, area);
    assert_eq!(taken(&c), [1, 2, 2]);
    frame(&mut p, &mut c, area);
    assert_eq!(taken(&c), [1, 2, 2]);
}

#[test]
fn after_an_entrance_a_submenu_shows_its_parent_where_it_came_to_rest() {
    let mut c = nested(sharp(), false, false);
    let area = narrow(&mut c);
    let mut bmp = Bitmap::new(W as u32, H as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    // The cascade enters as one: on the way its menus are drawn a few px off their places.
    for t in [0.3, 0.6, 1.0, 1.0] {
        content(&mut p, &DARK, 0.0, 0.0);
        c.draw_in_presence(&mut p, &DARK, area, t);
    }
    let want = fresh(|| nested(sharp(), false, false));
    assert!(p.bmp.pixels == want, "at rest the frame is a new cascade's");
    assert_eq!(c.menu(0).unwrap().glass_taken(), 1);
}

/// The two ends of what a frosted fill of `pal` can be at `tint`: over white and over black.
fn ends(pal: &Palette, tint: f32) -> [Rgb; 2] {
    [[255u8; 3], [0u8; 3]].map(|end| mix(end, pal.popup, tint))
}

#[test]
fn inks_on_either_side_of_the_fill_are_each_held_over_white_and_over_black() {
    // The text lighter than the fill and the quiet ink darker: the worst content for one is
    // the best for the other.
    for (text, popup, muted) in [(255u8, 90u8, 0u8), (0, 140, 255), (255, 100, 0)] {
        let pal = Palette {
            text: [text; 3],
            popup: [popup; 3],
            muted: [muted; 3],
            ..DARK
        };
        let tint = Glass::DEFAULT.tint_on(&pal);
        for fill in ends(&pal, tint) {
            assert!(
                contrast(pal.text, fill) >= TEXT_CONTRAST,
                "text {text} on {fill:?} at {tint}"
            );
            assert!(
                contrast(pal.muted, fill) >= HINT_CONTRAST,
                "muted {muted} on {fill:?} at {tint}"
            );
        }
    }
    // Colours from a small generator, measured at both ends.
    let mut seed = 0x9E37_79B9u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    };
    let mut frosted = 0;
    for _ in 0..3000 {
        let pal = Palette {
            text: [next(), next(), next()],
            muted: [next(), next(), next()],
            popup: [next(), next(), next()],
            ..LIGHT
        };
        let tint = Glass::DEFAULT.tint_on(&pal);
        if tint < 1.0 {
            frosted += 1;
        }
        for fill in ends(&pal, tint) {
            for (ink, goal) in [
                (pal.text, TEXT_CONTRAST),
                (pal.muted, HINT_CONTRAST),
                (pal.accent, HINT_CONTRAST),
            ] {
                assert!(
                    contrast(ink, fill) >= goal.min(contrast(ink, pal.popup)),
                    "{pal:?}"
                );
            }
        }
    }
    assert!(frosted > 20, "{frosted}");
}

/// The strongest contrast any pixel of `band` has against `fill`.
pub(super) fn strongest(bmp: &Bitmap, scale: f32, band: Rect, fill: Rgb) -> f32 {
    let mut most = 1.0f32;
    for (i, d) in bmp.pixels.as_chunks::<4>().0.iter().enumerate() {
        if inside(bmp, scale, i, band) {
            most = most.max(contrast([d[2], d[1], d[0]], fill));
        }
    }
    most
}

#[test]
fn enabled_row_inks_keep_their_contrast_on_plain_and_lit_glass() {
    let scale = 3.0;
    let mut failures = Vec::new();
    for pal in [&LIGHT, &DARK] {
        for ground in [[0; 3], [255; 3]] {
            for lit in [false, true] {
                let rows = vec![
                    Item::new(1u8, "").hint("HHHH").into(),
                    Item::new(2, "").two_line("HHHH"),
                    Item::new(3, "").icon(glyph::RECENT).checked(true).into(),
                ];
                let mut m = Menu::new_marked(rows, 60.0, 60.0, false)
                    .min_width(240.0)
                    .submenu_rows([2])
                    .with_look(frosted());
                let mut bmp = Bitmap::new((W * scale) as u32, (H * scale) as u32);
                let mut gfx = Gfx::new();
                for index in 0..3 {
                    if lit {
                        m.highlight(index);
                    }
                    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                    p.fill(AREA, ground);
                    m.draw_in(&mut p, pal, AREA);
                    let row = m.row_rect(index);
                    let fill = at(p.bmp, scale, row.cx(), row.cy());
                    let band = |dx, w| Rect::new(row.x + dx, row.y + 3.0, w, row.h - 6.0);
                    let parts = match index {
                        0 => vec![("shortcut", band(row.w - 75.0, 70.0), TEXT_CONTRAST)],
                        1 => vec![("detail", band(35.0, 75.0), TEXT_CONTRAST)],
                        _ => vec![
                            ("check", band(8.0, 20.0), HINT_CONTRAST),
                            ("icon", band(30.0, 20.0), HINT_CONTRAST),
                            ("arrow", band(row.w - 20.0, 17.0), HINT_CONTRAST),
                        ],
                    };
                    for (part, band, goal) in parts {
                        let actual = strongest(p.bmp, scale, band, fill);
                        if actual < goal {
                            failures.push(format!(
                                "{part}: {actual} < {goal}, dark {}, backdrop {ground:?}, lit {lit}",
                                pal.dark,
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_disabled_shortcut_on_glass_keeps_the_palettes_faint_ink() {
    for (pal, ground) in [(&DARK, [255u8; 3]), (&LIGHT, [0u8; 3])] {
        let scale = 2.0;
        let rows = vec![Item::new(1u8, "").hint("HHHH"); 3];
        let mut m = Menu::new(rows, 60.0, 60.0, false).with_look(frosted());
        let mut bmp = Bitmap::new((W * scale) as u32, (H * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(AREA, ground);
        m.draw_in(&mut p, pal, AREA);
        let row = m.row_rect(1);
        let fill = at(p.bmp, scale, row.x + 30.0, row.cy());
        let band = Rect::new(row.right() - 70.0, row.y + 4.0, 66.0, row.h - 8.0);
        // A greyed row's shortcut stays the palette's faint ink.
        let mut off = Menu::new(
            vec![Item::new(1u8, "").hint("HHHH").enabled(false); 3],
            60.0,
            60.0,
            false,
        )
        .with_look(frosted());
        p.fill(AREA, ground);
        off.draw_in(&mut p, pal, AREA);
        let faint = contrast(pal.faint, fill);
        let most = strongest(p.bmp, scale, band, fill);
        assert!(most <= faint * 1.05 + 0.05, "{most} against {faint}");
    }
}

#[test]
fn the_text_on_a_lit_row_keeps_its_contrast_over_the_worst_content() {
    for pal in [&DARK, &LIGHT] {
        // By arithmetic: the highlight over either end of the fill.
        let tint = Glass::DEFAULT.tint_on(pal);
        for fill in ends(pal, tint) {
            let lit = mix(fill, pal.hover, LIT);
            assert!(contrast(pal.text, lit) >= TEXT_CONTRAST, "{lit:?}");
        }
        // By pixels: every pixel of a lit row with no words on it.
        for ground in [[255u8; 3], [0u8; 3]] {
            let blank = vec![Item::new(1u8, ""); 4];
            let mut m = Menu::new(blank, 60.0, 60.0, false).with_look(frosted());
            m.highlight(1);
            let bmp = scene(1.0, pal, |p| {
                p.fill(AREA, ground);
                m.draw_in(p, pal, AREA);
            });
            let row = m.row_rect(1);
            let mut seen = 0;
            for (i, d) in bmp.pixels.as_chunks::<4>().0.iter().enumerate() {
                if inside(&bmp, 1.0, i, row) {
                    let c = [d[2], d[1], d[0]];
                    assert!(contrast(pal.text, c) >= TEXT_CONTRAST, "{c:?}");
                    seen += 1;
                }
            }
            assert!(seen > 1000);
        }
    }
}

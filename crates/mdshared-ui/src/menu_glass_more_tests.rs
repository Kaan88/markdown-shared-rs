//! More tests of frosted menus, from the review of the first version: a submenu's copy
//! follows everything its parents draw, the inks the floor holds, the lit row, and the
//! comparison sheet of the lighter floor.
//!
//! The sheet: `cargo test --release -p mdshared-ui frosted_floor_sheet -- --ignored
//! --nocapture`, then open `target/specimen/menu-frosted-floor.png` and
//! `menu-frosted-floor-150.png`.

use super::tests::*;
use super::*;
use crate::gfx::{Face, Gfx};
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
    let mut c = nested(sharp(), false, true);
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
            for fill in ends(&pal, tint) {
                assert!(contrast(pal.text, fill) >= TEXT_CONTRAST, "{pal:?}");
                assert!(contrast(pal.muted, fill) >= HINT_CONTRAST, "{pal:?}");
            }
        }
    }
    assert!(frosted > 20, "{frosted}");
}

/// The strongest contrast any pixel of `band` has against `fill`.
fn strongest(bmp: &Bitmap, scale: f32, band: Rect, fill: Rgb) -> f32 {
    let mut most = 1.0f32;
    for (i, d) in bmp.pixels.as_chunks::<4>().0.iter().enumerate() {
        if inside(bmp, scale, i, band) {
            most = most.max(contrast([d[2], d[1], d[0]], fill));
        }
    }
    most
}

#[test]
fn a_shortcut_text_on_glass_keeps_the_hints_contrast_over_the_worst_content() {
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
        let most = strongest(p.bmp, scale, band, fill);
        // The stems of the letters are whole pixels of the ink at this scale.
        assert!(most >= HINT_CONTRAST * 0.93, "{most} on {}", pal.dark);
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

#[test]
fn a_glass_that_holds_its_tint_for_the_text_alone_makes_the_quiet_inks_stronger() {
    for (pal, least) in [(&LIGHT, 0.527f32), (&DARK, 0.727)] {
        let glass = Glass::new(16.0, 0.0).with_floor(Floor::Text);
        let tint = glass.tint_on(pal);
        assert!((tint - least).abs() < 0.004, "{tint}");
        assert!(tint < Glass::least_tint(pal));
        let [a, b] = Glass::fill_range(pal, tint);
        for fill in [a, b] {
            assert!(contrast(pal.text, fill) >= TEXT_CONTRAST);
            for quiet in [pal.faint, pal.muted] {
                let ink = glass.held_ink(pal, quiet);
                assert!(contrast(ink, fill) >= HINT_CONTRAST, "{ink:?} on {fill:?}");
            }
        }
        // As built, `muted` is already held and stays itself; the shortcuts' ink is new.
        assert_eq!(Glass::DEFAULT.held_ink(pal, pal.muted), pal.muted);
        assert_ne!(Glass::DEFAULT.held_ink(pal, pal.faint), pal.faint);
        // With no floor nothing is raised and nothing is changed.
        let off = Glass::new(16.0, 0.4).with_floor(Floor::Off);
        assert_eq!(off.tint_on(pal), 0.4);
        assert_eq!(off.held_ink(pal, pal.faint), pal.faint);
    }
}

/// The size of one panel of the floor sheet, in logical px.
const PW: f32 = 340.0;
const PH: f32 = 372.0;

/// A file list as a search page shows one, filling the panel at `ox`, `oy`: rows of a name, a
/// folder, a size and a date.
fn file_list(p: &mut Painter, pal: &Palette, ox: f32, oy: f32) {
    p.fill(Rect::new(ox, oy, PW, PH), pal.page);
    let names = [
        ("setup-2026.exe", "C:\\Users\\Public\\Downloads", "412 MB"),
        ("holiday.mp4", "D:\\Video\\2025", "3.1 GB"),
        ("report-final.docx", "C:\\Users\\Public\\Documents", "84 KB"),
        ("backup.7z", "E:\\Archive", "18.2 GB"),
        ("pagefile.sys", "C:\\", "2.4 GB"),
        ("notes.txt", "C:\\Users\\Public\\Desktop", "2 KB"),
        ("drivers.cab", "C:\\Windows\\System32", "96 MB"),
    ];
    let mut y = oy + 46.0;
    let mut i = 0;
    while y < oy + PH - 8.0 {
        let (name, folder, size) = names[i % names.len()];
        if i % 2 == 1 {
            p.fill(Rect::new(ox, y - 11.0, PW, 22.0), pal.pane);
        }
        p.rbox(Rect::new(ox + 10.0, y - 6.0, 12.0, 12.0), 2.0, pal.folder);
        p.text(Face::Ui, 13.0, ox + 30.0, y, name, pal.text, 120.0);
        p.text(Face::Ui, 12.0, ox + 150.0, y, folder, pal.muted, 125.0);
        p.text_right(Face::Ui, 12.0, ox + PW - 10.0, y, size, pal.text);
        y += 22.0;
        i += 1;
    }
}

/// Saturated blocks filling the panel at `ox`, `oy`.
fn blocks(p: &mut Painter, pal: &Palette, ox: f32, oy: f32) {
    p.fill(Rect::new(ox, oy, PW, PH), pal.page);
    let all = [
        (10.0, 46.0, 150.0, 130.0, 0xE8457A),
        (164.0, 46.0, 90.0, 80.0, 0x2C7C84),
        (258.0, 46.0, 72.0, 80.0, 0xFFFFFF),
        (164.0, 130.0, 166.0, 46.0, 0xF2B134),
        (10.0, 180.0, 96.0, 180.0, 0x4A7BE0),
        (110.0, 180.0, 130.0, 90.0, 0x7C4DD6),
        (244.0, 180.0, 86.0, 90.0, 0x101010),
        (110.0, 274.0, 220.0, 86.0, 0x38A860),
    ];
    for (x, y, w, h, c) in all {
        p.rbox(Rect::new(ox + x, oy + y, w, h), 3.0, crate::gfx::rgb(c));
    }
}

/// `cargo test --release -p mdshared-ui frosted_floor_sheet -- --ignored --nocapture`, then
/// open target/specimen/menu-frosted-floor.png and menu-frosted-floor-150.png. Three glasses
/// side by side, each over a file list and over saturated blocks (six panels a row), light
/// over dark: the default; the same glass holding its tint for the text alone, asked for a
/// tint of 0.40; and a tint of 0.40 with no floor. Each panel's heading names the tint it is
/// drawn with. It prints, per panel, the least contrast the text and the shortcuts' ink have
/// from the fill as drawn there.
#[test]
#[ignore = "writes target/specimen/menu-frosted-floor*.png for a person to look at"]
fn frosted_floor_sheet() {
    let glasses = [
        ("DEFAULT", Glass::DEFAULT),
        ("text floor", Glass::new(16.0, 0.4).with_floor(Floor::Text)),
        ("no floor", Glass::new(16.0, 0.4).with_floor(Floor::Off)),
    ];
    for (scale, file) in [
        (1.0, "menu-frosted-floor.png"),
        (1.5, "menu-frosted-floor-150.png"),
    ] {
        let size = ((6.0 * PW * scale) as u32, (2.0 * PH * scale) as u32);
        let mut bmp = Bitmap::new(size.0, size.1);
        let mut scratch = Bitmap::new(size.0, size.1);
        let mut gfx = Gfx::new();
        let mut gfx2 = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (row, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            for col in 0..6 {
                let (name, glass) = glasses[col / 2];
                let (ox, oy) = (col as f32 * PW, row as f32 * PH);
                let panel = Rect::new(ox, oy, PW, PH);
                let old = p.clip(panel);
                if col % 2 == 0 {
                    file_list(&mut p, pal, ox, oy);
                } else {
                    blocks(&mut p, pal, ox, oy);
                }
                let mut look = Look::ROUNDED;
                look.glass = Some(glass);
                let mut m = Menu::new(items(), ox + 52.0, oy + 64.0, false)
                    .with_look(look)
                    .access_keys(true);
                m.highlight(1);
                m.draw_in(&mut p, pal, panel);
                let tint = glass.tint_on(pal);
                let head = format!("{name}: tint {tint:.2}");
                p.fill(Rect::new(ox, oy, PW, 30.0), pal.bar);
                p.text(
                    Face::Semibold,
                    13.0,
                    ox + 10.0,
                    oy + 15.0,
                    &head,
                    pal.text,
                    PW,
                );
                p.restore(old);
                // The fill as drawn here, laid down alone, and the inks against it.
                let mut q = Painter::new(&mut scratch, &mut gfx2, scale);
                let inner = m.rect().inset(10.0);
                q.blurred(m.held_glass().unwrap(), inner, 0.0);
                let hint = m.hint_ink(pal);
                let (mut text_least, mut hint_least) = (f32::MAX, f32::MAX);
                for (i, d) in scratch.pixels.as_chunks::<4>().0.iter().enumerate() {
                    if inside(&scratch, scale, i, inner) {
                        let c = [d[2], d[1], d[0]];
                        text_least = text_least.min(contrast(pal.text, c));
                        hint_least = hint_least.min(contrast(hint, c));
                    }
                }
                if scale == 1.0 {
                    println!(
                        "{} {name:10} over {}: tint {tint:.3}, text at least {text_least:.2}, \
                         shortcuts ({hint:?}) at least {hint_least:.2}",
                        if pal.dark { "dark " } else { "light" },
                        if col % 2 == 0 {
                            "a file list"
                        } else {
                            "blocks     "
                        },
                    );
                }
            }
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}

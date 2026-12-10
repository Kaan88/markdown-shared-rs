//! Tests of the tint a frosted menu measures from the content under it: the least asked for
//! over content of its own colour, the floor for any content over the worst, a tint that
//! rises with what lies under the menu, every protected ink held over random content and
//! palettes (read from the drawn pixels), submenus, a tint kept while the copy is, and a
//! glass held for any content.
//!
//! The sheet: `cargo test --release -p mdshared-ui frosted_adaptive_sheet -- --ignored
//! --nocapture`, then open `target/specimen/menu-frosted-adaptive.png` and
//! `menu-frosted-adaptive-150.png`.

use super::tests::*;
use super::*;
use crate::cover::contrast;
use crate::gfx::{Face, Gfx, rgb};
use crate::keys::KeyName;
use crate::menu::Item;
use crate::submenu::{Cascade, Node};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

/// A small generator of numbers with a fixed seed.
struct Lcg(u32);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 >> 8
    }
    fn byte(&mut self) -> u8 {
        (self.next() >> 8) as u8
    }
    fn rgb(&mut self) -> Rgb {
        [self.byte(), self.byte(), self.byte()]
    }
    /// A number from 0 to `n`, `n` left out.
    fn below(&mut self, n: u32) -> u32 {
        self.next() % n.max(1)
    }
    fn unit(&mut self) -> f32 {
        self.below(1 << 16) as f32 / 65536.0
    }
}

/// The rounded look with `glass`.
fn glassy(glass: Glass) -> Look {
    let mut look = Look::ROUNDED;
    look.glass = Some(glass);
    look
}

/// A frosted menu of the tests' items drawn over a frame that `under` drew, at `scale`: the
/// menu, which holds the tint it measured.
fn measured(pal: &Palette, scale: f32, glass: Glass, under: impl FnOnce(&mut Painter)) -> Menu<u8> {
    let mut m = menu(glassy(glass));
    scene(scale, pal, |p| {
        under(p);
        m.draw_in(p, pal, AREA);
    });
    m
}

#[test]
fn over_content_of_the_menus_own_colour_the_tint_is_the_least_asked_for() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0f32, 1.5] {
            for least in [Glass::DEFAULT.tint, 0.25, 0.0] {
                let glass = Glass::new(16.0, least);
                let m = measured(pal, scale, glass, |p| p.fill(AREA, pal.popup));
                assert_eq!(m.glass_tint(), Some(least), "{} {scale}", pal.dark);
            }
        }
    }
    assert!((Glass::DEFAULT.tint - 0.40).abs() < 1e-6);
}

#[test]
fn over_the_worst_content_the_tint_is_the_floor_for_any_content() {
    // White under a dark menu and black under a light one: what the floor was worked out for.
    for (pal, worst, best) in [(&DARK, [255u8; 3], [0u8; 3]), (&LIGHT, [0; 3], [255; 3])] {
        for scale in [1.0f32, 1.5] {
            let m = measured(pal, scale, Glass::DEFAULT, |p| p.fill(AREA, worst));
            assert_eq!(m.glass_tint(), Some(Glass::least_tint(pal)), "{}", pal.dark);
            assert_eq!(m.glass_tint(), Some(Glass::DEFAULT.tint_on(pal)));
            // The other end only helps the text: the least asked for.
            let m = measured(pal, scale, Glass::DEFAULT, |p| p.fill(AREA, best));
            assert_eq!(m.glass_tint(), Some(Glass::DEFAULT.tint), "{}", pal.dark);
        }
    }
}

#[test]
fn a_bright_block_under_a_dark_menu_raises_its_tint_and_a_bigger_one_more() {
    let pal = &DARK;
    let page = |p: &mut Painter| p.fill(AREA, pal.page);
    let plain = measured(pal, 1.0, Glass::DEFAULT, page);
    assert_eq!(plain.glass_tint(), Some(Glass::DEFAULT.tint));
    let r = plain.rect();
    let with_block = |side: f32| {
        measured(pal, 1.0, Glass::DEFAULT, |p| {
            p.fill(AREA, pal.page);
            p.fill(Rect::new(r.x + 40.0, r.y + 60.0, side, side), [255; 3]);
        })
        .glass_tint()
        .unwrap()
    };
    let (small, big) = (with_block(30.0), with_block(70.0));
    assert!(small > Glass::DEFAULT.tint, "{small}");
    assert!(big > small, "{big} {small}");
    assert!(big <= Glass::least_tint(pal), "{big}");
    // A block beyond the blur's reach of the copy changes nothing.
    let far = measured(pal, 1.0, Glass::DEFAULT, |p| {
        p.fill(AREA, pal.page);
        p.fill(Rect::new(r.right() + 60.0, r.y, 40.0, 40.0), [255; 3]);
    });
    assert_eq!(far.glass_tint(), Some(Glass::DEFAULT.tint));
}

/// Draws random content over `area`: a page, blocks, thin lines as text makes, sometimes a
/// gradient, sometimes pure white or black.
fn random_content(p: &mut Painter, rng: &mut Lcg, area: Rect) {
    p.fill(area, rng.rgb());
    for _ in 0..rng.below(10) {
        let (x, y) = (rng.unit() * area.w, rng.unit() * area.h);
        let (w, h) = (8.0 + rng.unit() * 160.0, 8.0 + rng.unit() * 160.0);
        let c = match rng.below(5) {
            0 => [255; 3],
            1 => [0; 3],
            _ => rng.rgb(),
        };
        p.rbox(Rect::new(area.x + x, area.y + y, w, h), 3.0, c);
    }
    if rng.below(3) == 0 {
        let (a, b) = (rng.rgb(), rng.rgb());
        let top = rng.unit() * area.h;
        for k in 0..40 {
            let band = Rect::new(area.x, area.y + top + 3.0 * k as f32, area.w, 3.0);
            p.fill(band, mix(a, b, k as f32 / 40.0));
        }
    }
    let ink = rng.rgb();
    for k in 0..rng.below(20) {
        let y = area.y + 14.0 * k as f32 + rng.unit() * 6.0;
        let w = 40.0 + rng.unit() * 200.0;
        p.fill(Rect::new(area.x + rng.unit() * 120.0, y, w, 1.5), ink);
    }
}

#[test]
fn every_protected_ink_keeps_its_floor_over_random_content_and_palettes() {
    // Read each pixel of the fill and of the lit row against every protected ink.
    let mut rng = Lcg(0x5EED_1234);
    let (mut frosted, mut lowered, mut raised, mut opaque) = (0, 0, 0, 0);
    for trial in 0..120 {
        let scale = [1.0f32, 1.5][trial % 2];
        let radius = [2.0f32, 6.0, 16.0, 30.0][(trial / 2) % 4];
        let least = rng.unit() * 0.6;
        let base = if rng.below(2) == 0 { LIGHT } else { DARK };
        let pal = Palette {
            text: rng.rgb(),
            muted: rng.rgb(),
            faint: rng.rgb(),
            accent: rng.rgb(),
            hover: rng.rgb(),
            popup: rng.rgb(),
            ..base
        };
        // Some palettes from the stock ones, as applications use them.
        let pal = if trial % 5 == 0 { base } else { pal };
        let blank = vec![Item::new(1u8, "").hint(""); 7];
        let mut m = Menu::new(
            blank,
            40.0 + rng.unit() * 120.0,
            30.0 + rng.unit() * 80.0,
            false,
        )
        .with_look(glassy(Glass::new(radius, least)));
        m.highlight(2);
        let mut seed = Lcg(rng.next());
        let bmp = scene(scale, &pal, |p| {
            random_content(p, &mut seed, AREA);
            m.draw_in(p, &pal, AREA);
        });
        let tint = m.glass_tint().unwrap();
        if tint >= 1.0 {
            opaque += 1;
        } else {
            frosted += 1;
        }
        if tint < Glass::new(radius, least).tint_on(&pal) {
            lowered += 1;
        }
        if tint > least + 0.01 {
            raised += 1;
        }
        let inks = [
            (pal.text, pal.text, TEXT_CONTRAST),
            (m.hint_ink(&pal), pal.faint, TEXT_CONTRAST),
            (m.detail_ink(&pal), pal.muted, TEXT_CONTRAST),
            (pal.muted, pal.muted, HINT_CONTRAST),
            (pal.accent, pal.accent, HINT_CONTRAST),
        ];
        let fill = m.rect().inset(10.0);
        let row = m.row_rect(2);
        // Clear of the rounded corners, blended edge and the fallback mark at the bottom.
        let lit = Rect::new(row.x + 8.0, row.y + 2.0, row.w - 16.0, row.h - 6.0);
        let near_lit = row.inset(-1.0);
        let mut seen = 0;
        for (i, d) in bmp.pixels.as_chunks::<4>().0.iter().enumerate() {
            if !inside(&bmp, scale, i, fill) {
                continue;
            }
            let c = [d[2], d[1], d[0]];
            if inside(&bmp, scale, i, lit) || !inside(&bmp, scale, i, near_lit) {
                for (ink, original, goal) in inks {
                    let need = goal.min(contrast(original, pal.popup));
                    let actual = contrast(ink, c);
                    assert!(
                        actual >= need,
                        "trial {trial}: {ink:?} on {c:?}: {actual} < {need}"
                    );
                }
            }
            seen += 1;
        }
        assert!(seen > 3_000, "{seen}");
    }
    assert!(
        frosted > 20 && lowered > 15 && raised > 15,
        "{frosted} {lowered} {raised}"
    );
    assert!(opaque > 5, "{opaque}");
}

/// A cascade whose second row's submenu is open, over its parent in `narrow`.
fn over_parent(look: Look) -> Cascade<u8> {
    let sub = vec![
        Node::new(Item::new(20u8, "By Name").checked(true)),
        Node::new(Item::new(21, "By Size")),
        Node::new(Item::new(22, "By Date Modified")),
    ];
    let nodes = vec![
        Node::new(Item::new(1, "Open").hint("Enter")),
        Node::submenu(Item::new(2, "Sort By"), sub),
        Node::new(Item::new(3, "Rescan Folder").hint("F5")),
        Node::new(Item::new(4, "Properties").hint("Alt+Enter")),
    ];
    let mut c = Cascade::at(nodes, 20.0, 60.0).with_look(look);
    c.key(&KeyName::Down);
    c.key(&KeyName::Down);
    c.key(&KeyName::Right);
    assert_eq!(c.depth(), 2);
    c
}

#[test]
fn a_submenu_measures_its_own_copy_with_its_parent_as_drawn_in_it() {
    let narrow = Rect::new(0.0, 0.0, 300.0, H);
    for pal in [&LIGHT, &DARK] {
        // Content of the menus' own colour, and one bright or dark block under the submenu
        // alone: the submenu's tint rises.
        let block = if pal.dark { [255u8; 3] } else { [0; 3] };
        let mut c = over_parent(frosted());
        let mut probe = over_parent(frosted());
        let sub = scene(1.0, pal, |p| {
            probe.place_in(p, narrow);
        });
        drop(sub);
        let sub_rect = probe.menu(1).unwrap().rect();
        let root_rect = probe.menu(0).unwrap().rect();
        assert!(
            sub_rect.x < root_rect.right() - 20.0,
            "it stands over its parent"
        );
        let under = |p: &mut Painter| {
            p.fill(AREA, pal.popup);
            p.fill(
                Rect::new(
                    sub_rect.right() - 100.0,
                    sub_rect.bottom() - 60.0,
                    90.0,
                    50.0,
                ),
                block,
            );
        };
        let drawn = scene(1.0, pal, |p| {
            under(p);
            c.draw_in(p, pal, narrow);
        });
        let (root, child) = (c.menu(0).unwrap(), c.menu(1).unwrap());
        // The block lies partly under the parent too, so the parent's tint may rise as well.
        assert!(root.glass_tint().unwrap() >= Glass::DEFAULT.tint);
        let tint = child.glass_tint().unwrap();
        assert!(tint > Glass::DEFAULT.tint, "{tint}");
        // The same submenu measured over the same frame, its parent drawn by hand first: the
        // same tint, so what it measured was the parent as drawn and the content.
        let mut alone = over_parent(frosted());
        let by_hand = scene(1.0, pal, |p| {
            under(p);
            alone.place_in(p, narrow);
            alone.menu_mut(0).unwrap().draw_in(p, pal, narrow);
            alone.menu_mut(1).unwrap().draw_in(p, pal, narrow);
        });
        assert_eq!(alone.menu(1).unwrap().glass_tint(), Some(tint));
        assert!(drawn.pixels == by_hand.pixels);
    }
}

#[test]
fn the_tint_is_kept_on_frames_that_reuse_the_copy_and_measured_again_with_a_new_one() {
    let pal = &DARK;
    let mut m = menu(frosted());
    let mut bmp = Bitmap::new(W as u32, H as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.fill(AREA, pal.popup);
    m.draw_in(&mut p, pal, AREA);
    let first = m.glass_tint();
    assert_eq!(first, Some(Glass::DEFAULT.tint));
    // The highlight moves; then white is drawn under the menu with no word to it.
    for row in [0, 1, 4] {
        m.highlight(row);
        p.fill(AREA, pal.popup);
        m.draw_in(&mut p, pal, AREA);
        assert_eq!(m.glass_tint(), first);
    }
    p.fill(AREA, [255; 3]);
    m.draw_in(&mut p, pal, AREA);
    assert_eq!((m.glass_tint(), m.glass_taken()), (first, 1));
    // Told: a new copy, measured anew.
    m.under_changed();
    p.fill(AREA, [255; 3]);
    m.draw_in(&mut p, pal, AREA);
    assert_eq!(m.glass_taken(), 2);
    assert_eq!(m.glass_tint(), Some(Glass::least_tint(pal)));
    // A palette whose inks differ, its `popup` the same: a new copy for the new inks.
    let other = Palette {
        text: [200; 3],
        ..*pal
    };
    m.draw_in(&mut p, &other, AREA);
    assert_eq!(m.glass_taken(), 3);
    m.draw_in(&mut p, &other, AREA);
    assert_eq!(m.glass_taken(), 3);
}

#[test]
fn a_glass_held_for_any_content_keeps_the_floor_whatever_is_under_it() {
    for pal in [&LIGHT, &DARK] {
        let glass = Glass::DEFAULT.any_content();
        assert_ne!(glass, Glass::DEFAULT);
        assert_eq!(glass.sane(), glass);
        for ground in [pal.popup, [255; 3], [0; 3]] {
            let m = measured(pal, 1.0, glass, |p| p.fill(AREA, ground));
            assert_eq!(m.glass_tint(), Some(glass.tint_on(pal)), "{}", pal.dark);
        }
        assert_eq!(glass.tint_on(pal), Glass::least_tint(pal));
        // A tint asked for above the floor is kept.
        let strong = Glass::new(16.0, 0.95).any_content();
        let m = measured(pal, 1.0, strong, |p| p.fill(AREA, pal.popup));
        assert_eq!(m.glass_tint(), Some(0.95));
    }
}

#[test]
fn a_low_contrast_palette_keeps_its_opaque_fill_contrast_without_requiring_opacity() {
    let pal = Palette {
        text: [0; 3],
        muted: [0; 3],
        faint: [0; 3],
        accent: [0; 3],
        popup: [0x50; 3],
        hover: [255; 3],
        ..LIGHT
    };
    let glass = Glass::DEFAULT;
    let goal = contrast(pal.text, pal.popup);
    assert!(goal < TEXT_CONTRAST);
    // The grey backdrop gives more contrast than the opaque fill and less than 4.5:1.
    for (ground, expected) in [([255; 3], glass.tint), ([96; 3], glass.tint), ([0; 3], 1.0)] {
        let mut m = menu(glassy(glass));
        let bmp = scene(1.0, &pal, |p| {
            p.fill(AREA, ground);
            m.draw_in(p, &pal, AREA);
        });
        let row = m.row_rect(0);
        let fill = at(&bmp, 1.0, row.right() - 6.0, row.cy());
        let actual = contrast(pal.text, fill);
        assert!(actual >= goal, "{fill:?} over {ground:?}");
        if ground == [96; 3] {
            assert!(actual < TEXT_CONTRAST, "{fill:?} over {ground:?}");
        }
        assert_eq!(m.glass_tint(), Some(expected), "over {ground:?}");
    }
}

#[test]
fn a_capture_over_the_measurement_limit_uses_the_any_content_tint() {
    let pal = &DARK;
    let glass = Glass::new(0.0, 0.4);
    let size = 640;
    let area = Rect::new(0.0, 0.0, size as f32, size as f32);
    let mut bmp = Bitmap::new(size, size);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.fill(area, pal.popup);
    let mut m = Menu::new(vec![Item::new(1u8, "Menu"); 32], 0.0, 0.0, false)
        .max_width(800.0)
        .min_width(600.0)
        .with_look(glassy(glass));
    m.draw_in(&mut p, pal, area);
    assert_eq!(m.glass_tint(), Some(glass.tint_on(pal)));
}

/// The size of one panel of the sheet, in logical px.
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

/// Saturated blocks filling the panel at `ox`, `oy`, as a treemap draws them.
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
        p.rbox(Rect::new(ox + x, oy + y, w, h), 3.0, rgb(c));
    }
}

/// A mixed page filling the panel at `ox`, `oy`: a picture (a sky going into a sunset) across
/// the top, a selected row in the accent, rows of text with coloured tags, a chart's bars.
fn mixed(p: &mut Painter, pal: &Palette, ox: f32, oy: f32) {
    p.fill(Rect::new(ox, oy, PW, PH), pal.page);
    let (sky, sun) = (rgb(0x3D6FB6), rgb(0xF0A050));
    for k in 0..48 {
        let band = Rect::new(ox + 10.0, oy + 40.0 + 2.0 * k as f32, PW - 20.0, 2.0);
        p.fill(band, mix(sky, sun, k as f32 / 47.0));
    }
    p.rbox(
        Rect::new(ox + 210.0, oy + 100.0, 60.0, 30.0),
        15.0,
        rgb(0xFFF2C0),
    );
    let rows = [
        ("Quarterly report", 0xD64545),
        ("Holiday photos", 0x3A9A5B),
        ("Invoices 2026", 0x8A5CD0),
        ("Backups", 0x2C7C84),
        ("Recordings", 0xE0A020),
    ];
    for (i, (name, tag)) in rows.iter().enumerate() {
        let y = oy + 160.0 + 26.0 * i as f32;
        if i == 1 {
            p.fill(Rect::new(ox, y - 12.0, PW, 24.0), pal.accent);
        }
        let ink = if i == 1 { pal.on_accent } else { pal.text };
        p.rbox(Rect::new(ox + 12.0, y - 6.0, 30.0, 12.0), 6.0, rgb(*tag));
        p.text(Face::Ui, 13.0, ox + 52.0, y, name, ink, 160.0);
        p.text_right(Face::Ui, 12.0, ox + PW - 12.0, y, "2.4 GB", ink);
    }
    for (k, h) in [40.0f32, 70.0, 25.0, 55.0, 85.0, 35.0, 60.0]
        .iter()
        .enumerate()
    {
        let x = ox + 20.0 + 44.0 * k as f32;
        p.fill(Rect::new(x, oy + PH - 12.0 - h, 30.0, *h), pal.accent);
    }
}

/// `cargo test --release -p mdshared-ui frosted_adaptive_sheet -- --ignored --nocapture`,
/// then open target/specimen/menu-frosted-adaptive.png and menu-frosted-adaptive-150.png.
/// Light over dark; three pairs of panels, over a file list, over saturated blocks and over
/// a mixed page: in each pair the glass held for any content (the floor before the tint
/// followed the content: 0.69 light and 0.81 dark, the old default having been 0.72 and 0.82) and then the default glass, which measures
/// the content. Each panel's heading names the tint it is drawn with. It prints, per panel,
/// the least contrast the text and the shortcuts' ink have from the fill as drawn.
#[test]
#[ignore = "writes target/specimen/menu-frosted-adaptive*.png for a person to look at"]
fn frosted_adaptive_sheet() {
    type Under = fn(&mut Painter, &Palette, f32, f32);
    let unders: [(&str, Under); 3] = [
        ("file list", file_list),
        ("blocks", blocks),
        ("mixed page", mixed),
    ];
    let glasses = [
        ("any content", Glass::DEFAULT.any_content()),
        ("measured", Glass::DEFAULT),
    ];
    for (scale, file) in [
        (1.0, "menu-frosted-adaptive.png"),
        (1.5, "menu-frosted-adaptive-150.png"),
    ] {
        let size = ((6.0 * PW * scale) as u32, (2.0 * PH * scale) as u32);
        let mut bmp = Bitmap::new(size.0, size.1);
        let mut scratch = Bitmap::new(size.0, size.1);
        let mut gfx = Gfx::new();
        let mut gfx2 = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (row, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            for col in 0..6 {
                let (under_name, under) = unders[col / 2];
                let (name, glass) = glasses[col % 2];
                let (ox, oy) = (col as f32 * PW, row as f32 * PH);
                let panel = Rect::new(ox, oy, PW, PH);
                let old = p.clip(panel);
                under(&mut p, pal, ox, oy);
                let mut m = Menu::new(items(), ox + 52.0, oy + 64.0, false)
                    .with_look(glassy(glass))
                    .access_keys(true);
                m.highlight(1);
                m.draw_in(&mut p, pal, panel);
                let tint = m.glass_tint().unwrap();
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
                println!(
                    "scale {scale} {} {name:11} over {under_name:10}: tint {tint:.3}, text at \
                     least {text_least:.2}, shortcuts ({hint:?}) at least {hint_least:.2}",
                    if pal.dark { "dark " } else { "light" },
                );
            }
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}

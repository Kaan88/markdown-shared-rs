//! Tests of frosted menus, by pixels: off is the opaque menu, the copy is taken once and kept,
//! the application says when the content changed, the text's contrast, submenus, the joined
//! tab, and the sheet.
//!
//! The sheet: `cargo test --release -p mdshared-ui frosted_menus_sheet -- --ignored`, then
//! open `target/specimen/menu-frosted.png` and `menu-frosted-150.png`.

use super::*;
use crate::cover::contrast;
use crate::gfx::{Face, Gfx, rgb};
use crate::keys::KeyName;
use crate::menu::{Entrance, Item, join_over, join_under};
use crate::submenu::{Cascade, Node};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

/// The size of one scene, in logical px.
pub(super) const W: f32 = 430.0;
pub(super) const H: f32 = 400.0;

/// The rounded look, frosted.
pub(super) fn frosted() -> Look {
    let mut look = Look::ROUNDED;
    look.glass = Some(Glass::DEFAULT);
    look
}

/// Busy content with its top-left at `ox`, `oy`: a heading, rows of text, a mosaic of
/// coloured blocks and a strip of colour, on the palette's page.
pub(super) fn content(p: &mut Painter, pal: &Palette, ox: f32, oy: f32) {
    p.fill(Rect::new(ox, oy, W, H), pal.page);
    let head = "Largest folders";
    p.text(
        Face::Semibold,
        17.0,
        ox + 20.0,
        oy + 70.0,
        head,
        pal.text,
        300.0,
    );
    let rows = [
        ("Windows", "31.4 GB"),
        ("Program Files", "24.9 GB"),
        ("Users\\Public\\Videos", "18.2 GB"),
        ("Users\\Public\\Documents", "9.7 GB"),
        ("ProgramData", "6.1 GB"),
        ("Recovery", "2.8 GB"),
        ("pagefile.sys", "2.4 GB"),
        ("hiberfil.sys", "1.6 GB"),
        ("Intel", "0.9 GB"),
        ("PerfLogs", "0.1 GB"),
    ];
    for (i, (name, size)) in rows.iter().enumerate() {
        let y = oy + 104.0 + 26.0 * i as f32;
        p.text(Face::Ui, 13.5, ox + 20.0, y, name, pal.text, 180.0);
        p.text_right(Face::Ui, 13.0, ox + 250.0, y, size, pal.muted);
        p.fill(Rect::new(ox + 20.0, y + 12.0, 230.0, p.px()), pal.line);
    }
    let blocks = [
        (0.0, 0.0, 92.0, 120.0, 0xE8457A),
        (96.0, 0.0, 56.0, 70.0, 0x2C7C84),
        (96.0, 74.0, 56.0, 46.0, 0xF2B134),
        (0.0, 124.0, 60.0, 90.0, 0x4A7BE0),
        (64.0, 124.0, 88.0, 54.0, 0x7C4DD6),
        (64.0, 182.0, 88.0, 32.0, 0x38A860),
    ];
    for (x, y, w, h, c) in blocks {
        p.rbox(Rect::new(ox + 262.0 + x, oy + 92.0 + y, w, h), 3.0, rgb(c));
    }
    let strip = Rect::new(ox + 20.0, oy + 372.0, W - 40.0, 14.0);
    p.rbox(strip, 7.0, pal.accent);
}

/// A frame of one scene at `scale`, the content drawn, then `f`.
pub(super) fn scene(scale: f32, pal: &Palette, f: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new((W * scale) as u32, (H * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    content(&mut p, pal, 0.0, 0.0);
    f(&mut p);
    bmp
}

pub(super) const AREA: Rect = Rect::new(0.0, 0.0, W, H);

/// A context menu's items.
pub(super) fn items() -> Vec<Item<u8>> {
    vec![
        Item::new(1, "&Open").hint("Enter"),
        Item::new(2, "Open in &Explorer").hint("Ctrl+E"),
        Item::new(3, "&Copy Path").hint("Ctrl+Shift+C").sep(),
        Item::new(4, "Show &Hidden Files").checked(true),
        Item::new(5, "&Rescan Folder").hint("F5"),
        Item::new(6, "Move to Recycle &Bin").hint("Del").sep(),
        Item::new(7, "&Delete Permanently")
            .hint("Shift+Del")
            .enabled(false),
        Item::new(8, "P&roperties").hint("Alt+Enter").sep(),
    ]
}

/// The menu of the tests: over the text rows and the coloured blocks.
pub(super) fn menu(look: Look) -> Menu<u8> {
    Menu::new(items(), 150.0, 96.0, false)
        .with_look(look)
        .access_keys(true)
}

pub(super) fn at(bmp: &Bitmap, scale: f32, x: f32, y: f32) -> Rgb {
    dev(bmp, (x * scale) as usize, (y * scale) as usize)
}

/// The colour of the device pixel `x`, `y`.
pub(super) fn dev(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let o = (y * bmp.width as usize + x) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// Whether the device pixel `i` of a frame at `scale` lies inside `r`.
pub(super) fn inside(bmp: &Bitmap, scale: f32, i: usize, r: Rect) -> bool {
    let w = bmp.width as usize;
    let (x, y) = ((i % w) as f32, (i / w) as f32);
    x >= r.x * scale && x < r.right() * scale && y >= r.y * scale && y < r.bottom() * scale
}

#[test]
fn the_looks_have_no_glass_and_a_glass_out_of_reason_is_made_sane() {
    assert_eq!(Look::ROUNDED.glass, None);
    assert_eq!(Look::FLAT.glass, None);
    assert_eq!(Look::default().sane().glass, None);
    let d = Glass::DEFAULT;
    assert_eq!(d.sane(), d);
    assert_eq!(Glass::new(8.0, 0.5).sane(), Glass::new(8.0, 0.5));
    assert_eq!(Glass::new(0.0, 0.0).sane(), Glass::new(0.0, 0.0));
    for bad in [f32::NAN, f32::INFINITY, -1.0, 65.0, 1.0e9] {
        assert_eq!(Glass::new(bad, 0.5).sane().radius, d.radius, "{bad}");
    }
    assert_eq!(Glass::new(8.0, f32::NAN).sane().tint, d.tint);
    assert_eq!(Glass::new(8.0, -3.0).sane().tint, 0.0);
    assert_eq!(Glass::new(8.0, f32::INFINITY).sane().tint, 1.0);
    // The look makes its glass sane with the rest.
    let mut look = Look::ROUNDED;
    look.glass = Some(Glass::new(f32::NAN, 9.0));
    assert_eq!(look.sane().glass, Some(Glass::new(d.radius, 1.0)));
    let m = menu(look);
    assert_eq!(m.glass(), Some(Glass::new(d.radius, 1.0)));
    assert_eq!(menu(Look::ROUNDED).glass(), None);
}

#[test]
fn the_tint_is_raised_until_the_text_reads_over_the_worst_content() {
    for pal in [&LIGHT, &DARK] {
        let least = Glass::least_tint(pal);
        assert!((0.3..1.0).contains(&least), "{least}");
        // The least tint holds every ink. One step down fails at least one guard.
        let fill = Glass::worst_fill(pal, least);
        assert!(contrast(pal.text, fill) >= TEXT_CONTRAST);
        let fit = Fit::new(pal, None);
        assert!(fit.holds(&Spread::any(), strength(least)));
        assert!(!fit.holds(&Spread::any(), strength(least) - 1));
        // A weaker tint is raised to it; a stronger one is kept.
        assert_eq!(Glass::new(16.0, 0.0).tint_on(pal), least);
        assert_eq!(Glass::new(16.0, 0.95).tint_on(pal), 0.95);
        assert_eq!(
            Glass::new(16.0, f32::NAN).tint_on(pal),
            least.max(Glass::DEFAULT.tint)
        );
    }
    // A palette that just meets its capped contrast on its own popup may need the opaque
    // fill when the content can be anything.
    let grey = Palette {
        text: [120; 3],
        popup: [128; 3],
        ..LIGHT
    };
    assert_eq!(Glass::least_tint(&grey), 1.0);
    // Colours from a small generator: the contrasts hold at the tint used, whenever the
    // palette's own colours reach them on its popup.
    let mut seed = 0x2545_F491u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    };
    let mut held = 0;
    for _ in 0..2000 {
        let pal = Palette {
            text: [next(), next(), next()],
            muted: [next(), next(), next()],
            popup: [next(), next(), next()],
            ..LIGHT
        };
        let tint = Glass::DEFAULT.tint_on(&pal);
        let fill = Glass::worst_fill(&pal, tint);
        for (ink, goal) in [(pal.text, TEXT_CONTRAST), (pal.muted, HINT_CONTRAST)] {
            assert!(
                contrast(ink, fill) >= goal.min(contrast(ink, pal.popup)),
                "{pal:?}"
            );
        }
        held += usize::from(tint < 1.0);
    }
    assert!(held > 20, "some palettes can be frosted: {held}");
}

#[test]
fn over_the_worst_content_every_pixel_of_the_fill_keeps_the_texts_contrast() {
    for (pal, ground) in [(&DARK, [255u8; 3]), (&LIGHT, [0u8; 3])] {
        for scale in [1.0f32, 1.5] {
            let blank = vec![Item::new(1u8, ""); 6];
            let mut m = Menu::new(blank, 60.0, 60.0, false).with_look(frosted());
            let bmp = scene(scale, pal, |p| {
                p.fill(AREA, ground);
                m.draw_in(p, pal, AREA);
            });
            // Clear of the line and of the rounded corners.
            let fill = m.rect().inset(10.0);
            let (mut seen, mut least) = (0, f32::MAX);
            for (i, d) in bmp.pixels.as_chunks::<4>().0.iter().enumerate() {
                if inside(&bmp, scale, i, fill) {
                    least = least.min(contrast(pal.text, [d[2], d[1], d[0]]));
                    seen += 1;
                }
            }
            assert!(seen > 10_000);
            assert!(least >= TEXT_CONTRAST, "{least} on {}", pal.dark);
        }
    }
}

#[test]
fn a_glass_of_tint_1_with_only_plain_labels_matches_the_opaque_menu_when_unlit() {
    // The copy is then the palette's fill alone, so the card, its corners, its line, its
    // shadow and the rows on it are the opaque menu's, both shadows, both scales. Only the
    // lit row differs, which on any glass is the highlight at `LIT` over the fill.
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0f32, 1.5] {
            for soft in [false, true] {
                let mut plain = Look::ROUNDED;
                plain.soft_shadow = soft;
                let mut glass = plain;
                glass.glass = Some(Glass::new(16.0, 1.0));
                let labels = || items().into_iter().map(|item| item.hint("")).collect();
                let draw = |look: Look| {
                    let mut m = Menu::new(labels(), 150.0, 96.0, false)
                        .with_look(look)
                        .min_width(240.0);
                    scene(scale, pal, |p| m.draw_in(p, pal, AREA)).pixels
                };
                assert!(draw(glass) == draw(plain), "{} {scale} {soft}", pal.dark);
                let lit = |look: Look| {
                    let mut m = Menu::new(labels(), 150.0, 96.0, false)
                        .with_look(look)
                        .min_width(240.0);
                    m.highlight(1);
                    let bmp = scene(scale, pal, |p| m.draw_in(p, pal, AREA));
                    let row = m.row_rect(1);
                    at(&bmp, scale, row.right() - 96.0, row.y + 3.0)
                };
                let want = mix(pal.popup, pal.hover, LIT);
                for (got, want) in lit(glass).iter().zip(want) {
                    assert!((*got as i32 - want as i32).abs() <= 1, "the lit row");
                }
                assert_eq!(lit(plain), pal.hover);
            }
        }
    }
}

#[test]
fn under_high_contrast_a_frosted_look_draws_the_opaque_menu() {
    for pal in [&LIGHT, &DARK] {
        let draw = |look: Look| {
            let mut m = menu(look);
            m.set_high_contrast(true);
            m.hover = Some(1);
            assert_eq!(m.glass(), None);
            let bmp = scene(1.0, pal, |p| m.draw_in(p, pal, AREA));
            assert_eq!(m.glass_taken(), 0);
            bmp.pixels
        };
        assert!(draw(frosted()) == draw(Look::ROUNDED));
    }
}

#[test]
fn a_frosted_menu_shows_the_content_under_it_in_its_fill_and_is_the_opaque_one_outside() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0f32, 1.5] {
            let (mut a, mut b) = (menu(frosted()), menu(Look::ROUNDED));
            let glass = scene(scale, pal, |p| a.draw_in(p, pal, AREA));
            let flat = scene(scale, pal, |p| b.draw_in(p, pal, AREA));
            let r = a.rect();
            assert_eq!(r, b.rect());
            // Outside the menu's rectangle (its shadow, the content) nothing differs.
            let mut differing = 0;
            let both = glass.pixels.as_chunks::<4>().0.iter();
            for (i, (g, f)) in both.zip(flat.pixels.as_chunks::<4>().0).enumerate() {
                if g != f {
                    assert!(inside(&glass, scale, i, r), "pixel {i} outside the menu");
                    differing += 1;
                }
            }
            assert!(differing > 5_000, "the fill differs");
            // The line round it is the palette's, at the middle of each side.
            let d = |v: f32| (v * scale).round() as usize;
            for (x, y) in [
                (d(r.x), d(r.cy())),
                (d(r.right()) - 1, d(r.cy())),
                (d(r.cx()), d(r.y)),
                (d(r.cx()), d(r.bottom()) - 1),
            ] {
                assert_eq!(dev(&glass, x, y), pal.popup_line);
            }
            // Over the pink block the fill is pinker than the palette's, yet mostly the tint.
            assert!(r.x < 290.0 && r.right() > 310.0 && r.y < 110.0);
            let over_block = at(&glass, scale, 300.0, r.y + 3.0);
            let red = over_block[0] as i32 - over_block[1] as i32;
            assert!(red >= 6, "{over_block:?} shows the block");
            let tint = a.glass_tint().unwrap();
            assert!(tint >= Glass::DEFAULT.tint && tint <= Glass::DEFAULT.tint_on(pal));
            for (got, popup) in over_block.iter().zip(pal.popup) {
                let far = (*got as f32 - popup as f32).abs();
                assert!(far <= 255.0 * (1.0 - tint) + 1.0, "{over_block:?}");
            }
            // The corner outside the rounding is the content with the shadow, as opaque.
            assert_eq!(dev(&glass, d(r.x), d(r.y)), dev(&flat, d(r.x), d(r.y)));
        }
    }
}

#[test]
fn the_copy_is_taken_once_and_kept_while_only_the_highlight_moves() {
    let pal = &DARK;
    let mut m = menu(frosted());
    assert_eq!(m.glass_taken(), 0);
    let mut bmp = Bitmap::new(W as u32, H as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    content(&mut p, pal, 0.0, 0.0);
    m.draw_in(&mut p, pal, AREA);
    assert_eq!(m.glass_taken(), 1);
    let r = m.rect();
    let probe = (r.right() - 40.0, r.y + 3.0);
    let first = at(p.bmp, 1.0, probe.0, probe.1);
    // Frames on which the highlight moves: the content drawn again, the same copy laid down.
    for row in [0, 1, 4, 2] {
        m.highlight(row);
        content(&mut p, pal, 0.0, 0.0);
        m.draw_in(&mut p, pal, AREA);
        assert_eq!(m.glass_taken(), 1);
        assert_eq!(at(p.bmp, 1.0, probe.0, probe.1), first);
    }
    // The frame is not even read: other content under the menu, and no word from the
    // application, leaves the menu as it was.
    p.fill(AREA, [0, 200, 0]);
    m.draw_in(&mut p, pal, AREA);
    assert_eq!(m.glass_taken(), 1);
    assert_eq!(at(p.bmp, 1.0, probe.0, probe.1), first);
    // The application says the content changed: a new copy, of the new content.
    m.under_changed();
    p.fill(AREA, [0, 200, 0]);
    m.draw_in(&mut p, pal, AREA);
    assert_eq!(m.glass_taken(), 2);
    let green = at(p.bmp, 1.0, probe.0, probe.1);
    assert!(
        green[1] > first[1] + 10 && green[1] > green[0] + 10,
        "{green:?}"
    );
    // And once more only when told again.
    m.draw_in(&mut p, pal, AREA);
    assert_eq!(m.glass_taken(), 2);
}

#[test]
fn a_new_copy_is_taken_when_the_palette_the_glass_the_scale_or_the_place_changes() {
    // Keep enough room for the move even when the system font makes the labels wide.
    let mut m = menu(frosted()).max_width(240.0);
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(W as u32, H as u32);
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        content(&mut p, &DARK, 0.0, 0.0);
        m.draw_in(&mut p, &DARK, AREA);
        m.draw_in(&mut p, &DARK, AREA);
        assert_eq!(m.glass_taken(), 1);
        // The theme switched.
        content(&mut p, &LIGHT, 0.0, 0.0);
        m.draw_in(&mut p, &LIGHT, AREA);
        assert_eq!(m.glass_taken(), 2);
        // Another glass.
        let mut look = frosted();
        look.glass = Some(Glass::new(8.0, 0.9));
        m.set_look(look);
        content(&mut p, &LIGHT, 0.0, 0.0);
        m.draw_in(&mut p, &LIGHT, AREA);
        assert_eq!(m.glass_taken(), 3);
        // Drawn a few px off, as an entrance draws it: the copy reaches that far.
        for dy in [-6.0, -3.0, 0.0] {
            let origin = p.offset(0.0, dy);
            m.draw_in(&mut p, &LIGHT, AREA);
            p.restore_offset(origin);
            assert_eq!(m.glass_taken(), 3, "{dy}");
        }
        // Further than it reaches.
        let origin = p.offset(-30.0, 0.0);
        m.draw_in(&mut p, &LIGHT, AREA);
        p.restore_offset(origin);
        assert_eq!(m.glass_taken(), 4);
    }
    // A frame of another size and scale.
    let mut big = Bitmap::new((W * 1.5) as u32, (H * 1.5) as u32);
    let mut p = Painter::new(&mut big, &mut gfx, 1.5);
    content(&mut p, &LIGHT, 0.0, 0.0);
    m.draw_in(&mut p, &LIGHT, AREA);
    assert_eq!(m.glass_taken(), 5);
    // Glass taken off: the copy is let go and the menu is the opaque one.
    m.set_look(Look::ROUNDED);
    m.draw_in(&mut p, &LIGHT, AREA);
    assert_eq!(m.glass_taken(), 5);
    assert!(m.held_glass().is_none());
}

#[test]
fn a_menu_that_fades_in_takes_one_copy_for_the_whole_entrance() {
    for how in [
        Entrance::Drop,
        Entrance::Unfold,
        Entrance::Fade,
        Entrance::Side { leftward: false },
        Entrance::Side { leftward: true },
    ] {
        let pal = &LIGHT;
        let mut m = menu(frosted());
        let mut bmp = Bitmap::new(W as u32, H as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        for t in [0.05, 0.2, 0.5, 0.8, 0.97, 1.0, 1.0] {
            content(&mut p, pal, 0.0, 0.0);
            m.draw_in_entering(&mut p, pal, AREA, t, how);
        }
        assert_eq!(m.glass_taken(), 1, "{how:?}");
    }
}

#[test]
fn the_lit_row_lets_the_glass_through() {
    for pal in [&LIGHT, &DARK] {
        let mut m = menu(frosted());
        m.highlight(1);
        let bmp = scene(1.0, pal, |p| m.draw_in(p, pal, AREA));
        let row = m.row_rect(1);
        // Clear of the label and the hint, over the coloured blocks.
        let probe = (row.right() - 96.0, row.y + 3.0);
        let lit = at(&bmp, 1.0, probe.0, probe.1);
        assert_ne!(lit, pal.hover, "not the flat highlight");
        // It is the highlight mixed over the frosted fill there.
        let mut plain = menu(frosted());
        let unlit = scene(1.0, pal, |p| plain.draw_in(p, pal, AREA));
        let under = at(&unlit, 1.0, probe.0, probe.1);
        for c in 0..3 {
            let want = pal.hover[c] as f32 * LIT + under[c] as f32 * (1.0 - LIT);
            assert!((lit[c] as f32 - want).abs() <= 2.0, "{lit:?} {under:?}");
        }
    }
}

/// A cascade whose third row's submenu is open, by the keys, the submenu's first row lit.
fn cascade(look: Look, x: f32, y: f32) -> Cascade<u8> {
    let sub = vec![
        Node::new(Item::new(20u8, "By &Name").checked(true)),
        Node::new(Item::new(21, "By &Size").checked(false)),
        Node::new(Item::new(22, "By &Date Modified").checked(false)),
        Node::new(Item::new(23, "&Folders First").checked(true).sep()),
    ];
    let nodes = vec![
        Node::new(Item::new(1, "&Open").hint("Enter")),
        Node::new(Item::new(2, "Open in &Explorer").hint("Ctrl+E")),
        Node::submenu(Item::new(3, "&Sort By").sep(), sub),
        Node::new(Item::new(4, "&Rescan Folder").hint("F5")),
        Node::new(Item::new(5, "P&roperties").hint("Alt+Enter").sep()),
    ];
    let mut c = Cascade::at(nodes, x, y).with_look(look).access_keys(true);
    for _ in 0..3 {
        c.key(&KeyName::Down);
    }
    c.key(&KeyName::Right);
    assert_eq!(c.depth(), 2);
    c
}

#[test]
fn a_submenu_frosts_its_parent_as_drawn_and_takes_a_new_copy_when_the_parent_changes() {
    let pal = &DARK;
    // In an area too narrow for the submenu to stand beside its menu, it stands over it.
    let narrow = Rect::new(0.0, 0.0, 300.0, H);
    let mut c = cascade(frosted(), 20.0, 60.0);
    let mut bmp = Bitmap::new(W as u32, H as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    content(&mut p, pal, 0.0, 0.0);
    c.draw_in(&mut p, pal, narrow);
    let (root, sub) = (c.menu(0).unwrap().rect(), c.menu(1).unwrap().rect());
    assert!(
        sub.x < root.right() - 20.0,
        "the submenu overlaps: {sub:?} {root:?}"
    );
    assert_eq!(c.menu(0).unwrap().glass_taken(), 1);
    assert_eq!(c.menu(1).unwrap().glass_taken(), 1);
    // Where it overlaps its parent it shows the parent blurred (its rows' words, its lit
    // row), which the same submenu drawn over the bare content does not.
    let mut alone = cascade(frosted(), 20.0, 60.0);
    let bare = scene(1.0, pal, |p| {
        alone.place_in(p, narrow);
        alone.menu_mut(1).unwrap().draw_in(p, pal, narrow);
    });
    let both = p.bmp.pixels.as_chunks::<4>().0.iter();
    let differing = both
        .zip(bare.pixels.as_chunks::<4>().0)
        .enumerate()
        .filter(|(i, (a, b))| a != b && inside(&bare, 1.0, *i, sub.inset(2.0)))
        .count();
    assert!(differing > 2_000, "{differing}");
    // Frames on which only the submenu's highlight moves: no new copy anywhere.
    for key in [KeyName::Down, KeyName::Down, KeyName::Up] {
        c.key(&key);
        content(&mut p, pal, 0.0, 0.0);
        c.draw_in(&mut p, pal, narrow);
        assert_eq!(c.menu(0).unwrap().glass_taken(), 1);
        assert_eq!(c.menu(1).unwrap().glass_taken(), 1);
    }
    // The parent's lit row moves (the pointer went back onto it): the submenu's copy is over
    // the parent as it was drawn, so it takes another; the parent keeps its own.
    c.menu_mut(0).unwrap().highlight(0);
    content(&mut p, pal, 0.0, 0.0);
    c.draw_in(&mut p, pal, narrow);
    assert_eq!(c.menu(0).unwrap().glass_taken(), 1);
    assert_eq!(c.menu(1).unwrap().glass_taken(), 2);
    // The content changed: both.
    c.under_changed();
    content(&mut p, pal, 0.0, 0.0);
    c.draw_in(&mut p, pal, narrow);
    assert_eq!(c.menu(0).unwrap().glass_taken(), 2);
    assert_eq!(c.menu(1).unwrap().glass_taken(), 3);
    // The whole cascade drawn at presence 1 by either animated draw: no more copies.
    let mut anim = crate::anim::Animator::new();
    for _ in 0..2 {
        content(&mut p, pal, 0.0, 0.0);
        c.draw_in_presence(&mut p, pal, narrow, 1.0);
        content(&mut p, pal, 0.0, 0.0);
        c.draw_animated(&mut p, pal, narrow, 1.0, &mut anim, "menu");
    }
    assert_eq!(c.menu(0).unwrap().glass_taken(), 2);
    assert_eq!(c.menu(1).unwrap().glass_taken(), 3);
}

#[test]
fn a_cascade_that_is_not_frosted_holds_nothing_and_draws_as_ever() {
    let pal = &LIGHT;
    let mut c = cascade(Look::ROUNDED, 20.0, 60.0);
    let a = scene(1.0, pal, |p| c.draw_in(p, pal, AREA));
    c.under_changed();
    let b = scene(1.0, pal, |p| c.draw_in(p, pal, AREA));
    assert!(a.pixels == b.pixels);
    for k in 0..2 {
        assert_eq!(c.menu(k).unwrap().glass_taken(), 0);
        assert!(c.menu(k).unwrap().held_glass().is_none());
    }
}

/// A menu hanging under a tab, as a bar's title or a toolbar's button.
fn hung(look: Look) -> (Menu<u8>, Rect) {
    let tab = Rect::new(60.0, 60.0, 74.0, 30.0);
    let m = Menu::new(items(), 0.0, 0.0, false).with_look(look);
    (m.access_keys(true).around(tab), tab)
}

#[test]
fn the_join_of_an_opaque_menu_is_the_free_functions_pixel_for_pixel() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0f32, 1.5] {
            for soft in [false, true] {
                let mut look = Look::ROUNDED;
                look.soft_shadow = soft;
                let (mut m, tab) = hung(look);
                let by_method = scene(scale, pal, |p| {
                    m.place_in(p, AREA);
                    assert!(m.draw_join_under(p, pal, tab));
                    m.draw_in(p, pal, AREA);
                    assert!(m.draw_join_over(p, pal, tab));
                });
                let (mut m, _) = hung(look);
                let by_hand = scene(scale, pal, |p| {
                    m.place_in(p, AREA);
                    join_under(p, pal, &look, tab);
                    m.draw_in(p, pal, AREA);
                    assert!(join_over(p, pal, &look, tab, m.rect()));
                });
                assert!(by_method.pixels == by_hand.pixels, "{scale} {soft}");
                assert_eq!(m.glass_taken(), 0);
            }
        }
    }
}

#[test]
fn a_menu_that_does_not_join_its_tab_draws_no_join_frosted_or_not() {
    for look in [Look::ROUNDED, frosted()] {
        let (mut m, tab) = hung(look);
        let apart = Rect::new(tab.x, tab.y - 20.0, tab.w, tab.h);
        let with = scene(1.0, &DARK, |p| {
            m.place_in(p, AREA);
            assert!(!m.draw_join_under(p, &DARK, apart));
            m.draw_in(p, &DARK, AREA);
            assert!(!m.draw_join_over(p, &DARK, apart));
        });
        let (mut m, _) = hung(look);
        let without = scene(1.0, &DARK, |p| m.draw_in(p, &DARK, AREA));
        assert!(with.pixels == without.pixels);
    }
}

#[test]
fn a_frosted_tab_and_its_menu_are_one_surface_with_no_seam_and_one_copy() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0f32, 1.5] {
            let (mut m, tab) = hung(frosted());
            let bmp = scene(scale, pal, |p| {
                for _ in 0..2 {
                    content(p, pal, 0.0, 0.0);
                    m.place_in(p, AREA);
                    assert!(m.draw_join_under(p, pal, tab));
                    m.draw_in(p, pal, AREA);
                    assert!(m.draw_join_over(p, pal, tab));
                }
            });
            assert_eq!(m.glass_taken(), 1, "one copy for tab and menu, kept");
            let r = m.rect();
            // Down the middle of the tab, from inside it across the menu's top into the
            // menu: no pixel of the line, and no jump between neighbours.
            let x = (tab.cx() * scale) as usize;
            let (y0, y1) = (
                ((tab.y + 4.0) * scale) as usize,
                ((r.y + 4.0) * scale) as usize,
            );
            let px = |y: usize| {
                let o = (y * bmp.width as usize + x) * 4;
                [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
            };
            for y in y0 + 1..y1 {
                assert_ne!(px(y), pal.popup_line, "a line at {y}");
                for c in 0..3 {
                    let step = (px(y)[c] as i32 - px(y - 1)[c] as i32).abs();
                    assert!(step <= 3, "a seam at {y}: {:?} {:?}", px(y - 1), px(y));
                }
            }
            // The tab's top line is the palette's.
            let top = (tab.y * scale).round() as usize;
            assert_eq!(dev(&bmp, x, top), pal.popup_line);
            // With the tint alone the frosted join has the same shape, corner, curve and
            // seam. Leave out shortcut text, which uses a different ink on glass.
            let mut flat = Look::ROUNDED;
            flat.glass = Some(Glass::new(16.0, 1.0));
            let draw = |look: Look| {
                let (mut m, tab) = hung(look);
                for item in &mut m.items {
                    item.hint.clear();
                }
                let bmp = scene(scale, pal, |p| {
                    m.place_in(p, AREA);
                    m.draw_join_under(p, pal, tab);
                    m.draw_in(p, pal, AREA);
                    m.draw_join_over(p, pal, tab);
                });
                bmp.pixels
            };
            assert!(draw(flat) == draw(Look::ROUNDED), "{scale}");
        }
    }
}

/// One scene of the sheet with its top-left at `ox`, `oy`: a frosted menu over the content,
/// or (`submenu`) a frosted submenu standing over its parent.
fn sheet_scene(p: &mut Painter, pal: &Palette, ox: f32, oy: f32, submenu: bool) {
    content(p, pal, ox, oy);
    if submenu {
        // Too narrow for the submenu to stand beside: it stands over its parent's right side.
        let narrow = Rect::new(ox, oy, 340.0, H);
        let mut c = cascade(frosted(), ox + 20.0, oy + 84.0);
        c.key(&KeyName::Down);
        c.draw_in(p, pal, narrow);
    } else {
        let mut m = menu(frosted());
        m.highlight(1);
        let origin = p.offset(ox, oy);
        m.draw_in(p, pal, AREA);
        p.restore_offset(origin);
    }
}

/// `cargo test --release -p mdshared-ui frosted_menus_sheet -- --ignored`, then open
/// target/specimen/menu-frosted.png and menu-frosted-150.png. Left: a frosted menu over text
/// rows and coloured blocks, its second row lit. Right: a frosted submenu standing over its
/// parent. Light over dark. The joined strip, opaque and frosted, is `menu_strip_joined_sheet`.
#[test]
#[ignore = "writes target/specimen/menu-frosted*.png for a person to look at"]
fn frosted_menus_sheet() {
    for (scale, file) in [(1.0, "menu-frosted.png"), (1.5, "menu-frosted-150.png")] {
        let mut bmp = Bitmap::new((2.0 * W * scale) as u32, (2.0 * H * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (row, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            for (col, submenu) in [false, true].into_iter().enumerate() {
                let (ox, oy) = (col as f32 * W, row as f32 * H);
                let old = p.clip(Rect::new(ox, oy, W, H));
                sheet_scene(&mut p, pal, ox, oy, submenu);
                p.restore(old);
            }
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}

/// What a frosted menu costs beside an opaque one, for the feature note:
/// `cargo test --release -p mdshared-ui frosted_menu_cost -- --ignored --nocapture`, alone. A
/// menu of 21 rows, 320 x 682 logical px, over busy content in a 1280 x 800 window, at scale
/// 1 and 1.5, on the calling thread: the draw that opens it (the labels already shaped by an
/// earlier menu, so the copy is what differs) and the draws after, on which the lit row
/// moves; the least and the middle of 200.
#[test]
#[ignore = "prints timings for a person to read"]
fn frosted_menu_cost() {
    use std::time::Instant;
    let pal = &DARK;
    let area = Rect::new(0.0, 0.0, 1280.0, 800.0);
    for scale in [1.0f32, 1.5] {
        let mut bmp = Bitmap::new((1280.0 * scale) as u32, (800.0 * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        let under = |p: &mut Painter| {
            p.fill(area, pal.page);
            for k in 0..3 {
                content(p, pal, 60.0 + 400.0 * k as f32, 120.0 * k as f32);
            }
        };
        for look in [Look::ROUNDED, frosted()] {
            let make = || {
                let rows =
                    (0..21u16).map(|i| Item::new(i, format!("Row number {i}")).hint("Ctrl+K"));
                Menu::new(rows.collect(), 400.0, 40.0, false)
                    .with_look(look)
                    .min_width(320.0)
            };
            under(&mut p);
            make().draw_in(&mut p, pal, area);
            let mut opens: Vec<_> = (0..50)
                .map(|_| {
                    under(&mut p);
                    let mut m = make();
                    let t = Instant::now();
                    m.draw_in(&mut p, pal, area);
                    t.elapsed()
                })
                .collect();
            opens.sort();
            let mut m = make();
            under(&mut p);
            m.draw_in(&mut p, pal, area);
            let mut later: Vec<_> = (0..200)
                .map(|i| {
                    m.highlight(i % 21);
                    let t = Instant::now();
                    m.draw_in(&mut p, pal, area);
                    t.elapsed()
                })
                .collect();
            later.sort();
            println!(
                "scale {scale} {} {:?}: opening draw {:?} / {:?}, later draws {:?} / {:?}, copies {}",
                if look.glass.is_some() {
                    "frosted"
                } else {
                    "opaque "
                },
                (m.rect().w, m.rect().h),
                opens[0],
                opens[25],
                later[0],
                later[100],
                m.glass_taken(),
            );
        }
    }
}

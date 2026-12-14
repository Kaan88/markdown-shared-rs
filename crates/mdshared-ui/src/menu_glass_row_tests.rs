//! Renders frosted rows over controlled backgrounds to check their inks and selection.

use super::more_tests::strongest;
use super::tests::{AREA, H, W, at, dev, frosted};
use super::*;
use crate::anim::{Animator, Clock, ManualClock};
use crate::cover::contrast;
use crate::gfx::Gfx;
use crate::keys::KeyName;
use crate::menu::{Item, MarkedItem};
use crate::submenu::{Cascade, MarkedNode, Outcome};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;
use std::time::Duration;

const SCALE: f32 = 3.0;

fn rows(items: Vec<MarkedItem<u8>>, glass: Option<Glass>) -> Menu<u8> {
    let mut look = frosted();
    look.glass = glass;
    Menu::new_marked(items, 60.0, 60.0, false)
        .min_width(240.0)
        .with_look(look)
}

fn frame(scale: f32, ground: Rgb, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new((W * scale) as u32, (H * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.fill(AREA, ground);
    draw(&mut p);
    bmp
}

fn cue_pixels(bmp: &Bitmap, scale: f32, row: Rect) -> [Rgb; 2] {
    let x = (row.cx() * scale).round() as usize;
    let bottom = (row.bottom() * scale).round() as usize;
    [dev(bmp, x, bottom - 3), dev(bmp, x, bottom - 2)]
}

#[test]
fn pointer_hover_can_fade_without_strokes_while_the_default_still_draws_them() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let menu = |glass| rows(vec![Item::new(1, "").into()], Some(glass));
            let mut legacy = menu(Glass::DEFAULT);
            let mut pointer = menu(Glass::DEFAULT.with_pointer_hover_fill_only());
            let mut keyboard = pointer.clone();
            let mut animators = std::array::from_fn::<_, 3, _>(|_| Animator::new());
            let clock = ManualClock::new();
            let mut draw = |mut menus: [&mut Menu<u8>; 3]| {
                std::array::from_fn::<_, 3, _>(|i| {
                    let anim = &mut animators[i];
                    anim.begin_frame(clock.now());
                    let bmp = frame(scale, pal.page, |p| {
                        menus[i].draw_in_animated(p, pal, AREA, anim, "menu");
                    });
                    anim.end_frame();
                    bmp
                })
            };
            let [idle, _, _] = draw([&mut legacy, &mut pointer, &mut keyboard]);
            let row = pointer.row_rect(0);
            legacy.pointer(row.cx(), row.cy());
            pointer.pointer(row.cx(), row.cy());
            keyboard.step(true);

            let fill = |bmp: &Bitmap| at(bmp, scale, row.cx(), row.cy());
            let mut saw_cue = false;
            let mut fills = Vec::new();
            for _ in 0..18 {
                let [old, plain, keyed] = draw([&mut legacy, &mut pointer, &mut keyboard]);
                assert_eq!(
                    old.pixels, keyed.pixels,
                    "the keyboard keeps the old drawing"
                );
                let cue = [[0; 3], [255; 3]];
                assert_ne!(cue_pixels(&plain, scale, row), cue);
                assert_eq!(fill(&old), fill(&plain), "the cue does not affect the fill");
                saw_cue |= cue_pixels(&old, scale, row) == cue;
                fills.push(fill(&plain));
                clock.advance(Duration::from_millis(8));
            }
            assert!(saw_cue, "the original fade drew the low-contrast cue");
            let rest = *fills.last().unwrap();
            assert_ne!(rest, fill(&idle));
            assert!(fills.iter().any(|&c| c != fill(&idle) && c != rest));
        }
    }
}

#[test]
fn pointer_hover_fill_only_preserves_opaque_highlights_and_keyboard_handoff() {
    let pal = LIGHT;
    let glass = Glass::new(0.0, 0.0).with_pointer_hover_fill_only();
    let mut menu = rows(vec![Item::new(1, "").into()], Some(glass));
    let draw = |menu: &mut Menu<u8>| frame(1.0, pal.hover, |p| menu.draw_in(p, &pal, AREA));
    let idle = draw(&mut menu);
    let row = menu.row_rect(0);
    assert!(menu.pointer(row.cx(), row.cy()));
    assert_eq!(draw(&mut menu).pixels, idle.pixels);
    assert!(menu.highlight(0));
    assert_eq!(cue_pixels(&draw(&mut menu), 1.0, row), [[0; 3], [255; 3]]);
    assert!(
        menu.pointer(row.cx(), row.cy()),
        "same row, different input"
    );
    assert_eq!(draw(&mut menu).pixels, idle.pixels);

    for high_contrast in [false, true] {
        let mut old = rows(vec![Item::new(1, "").into()], None);
        old.set_high_contrast(high_contrast);
        let mut chosen = menu.clone();
        chosen.set_high_contrast(high_contrast);
        if !high_contrast {
            let mut look = chosen.look();
            look.glass = None; // An opaque menu, for example with reduced transparency.
            chosen.set_look(look);
        }
        draw(&mut old);
        old.pointer(row.cx(), row.cy());
        let actual = draw(&mut chosen);
        assert_eq!(actual.pixels, draw(&mut old).pixels);
        assert_eq!(
            at(&actual, 1.0, row.cx(), row.cy()),
            if high_contrast { pal.accent } else { pal.hover }
        );
    }
}

#[test]
fn a_frosted_cascade_tracks_pointer_and_keyboard_highlights() {
    let mut look = frosted();
    look.glass = Some(Glass::new(0.0, 0.0).with_pointer_hover_fill_only());
    let mut cascade = Cascade::new_marked(
        vec![MarkedNode::new(Item::new(1, ""))],
        Rect::new(60.0, 60.0, 0.0, 0.0),
    )
    .with_look(look);
    let idle = frame(1.0, LIGHT.hover, |p| cascade.draw_in(p, &LIGHT, AREA));
    let row = cascade.menu(0).unwrap().row_rect(0);
    let clock = ManualClock::new();
    assert!(cascade.pointer(row.cx(), row.cy(), clock.now()));
    let pointer = frame(1.0, LIGHT.hover, |p| cascade.draw_in(p, &LIGHT, AREA));
    assert_eq!(pointer.pixels, idle.pixels);
    assert_eq!(cascade.key(&KeyName::Down), Outcome::Changed);
    let keyed = frame(1.0, LIGHT.hover, |p| cascade.draw_in(p, &LIGHT, AREA));
    assert_eq!(cue_pixels(&keyed, 1.0, row), [[0; 3], [255; 3]]);
    assert!(cascade.pointer(row.cx(), row.cy(), clock.now()));
}

/// Shows the original pointer cue on the left and the fill-only style on the right.
#[test]
#[ignore = "writes specimens for a person to look at"]
fn frosted_pointer_hover_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
        let (w, h) = (284.0, 112.0);
        let mut bmp = Bitmap::new((2.0 * w * scale) as u32, (2.0 * h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (i, pal) in [LIGHT, DARK].iter().enumerate() {
            for (j, glass) in [
                Glass::DEFAULT,
                Glass::DEFAULT.with_pointer_hover_fill_only(),
            ]
            .into_iter()
            .enumerate()
            {
                let area = Rect::new(j as f32 * w, i as f32 * h, w, h);
                let mut look = frosted();
                look.glass = Some(glass);
                let mut menu = Menu::new(
                    vec![Item::new(1, "Shorten"), Item::new(2, "Tidy headings")],
                    area.x + 20.0,
                    area.y + 16.0,
                    false,
                )
                .min_width(244.0)
                .with_look(look);
                let clip = p.clip(area);
                menu.place_in(&mut p, area);
                let row = menu.row_rect(0);
                let clock = ManualClock::new();
                let mut anim = Animator::new();
                for (phase, ms) in [0, 0, 17].into_iter().enumerate() {
                    if phase == 1 {
                        menu.pointer(row.cx(), row.cy());
                    }
                    clock.advance(Duration::from_millis(ms));
                    anim.begin_frame(clock.now());
                    p.fill(area, pal.page);
                    menu.draw_in_animated(&mut p, pal, area, &mut anim, "menu");
                    anim.end_frame();
                }
                p.restore(clip);
            }
        }
        bmp.write_png(&out.join(format!("menu-frosted-pointer-hover{suffix}.png")))
            .unwrap();
    }
}

#[test]
fn danger_labels_and_icons_keep_their_contrast_on_plain_and_lit_glass() {
    let mut failures = Vec::new();
    for pal in [&LIGHT, &DARK] {
        let error = crate::controls::field::error_ink(pal, false);
        for backdrop in [[0; 3], [255; 3]] {
            for lit in [false, true] {
                let item = Item::new(1, "HHHH").icon(crate::glyph::RECENT).danger();
                let mut menu = rows(vec![item], Some(Glass::DEFAULT));
                if lit {
                    menu.step(true);
                }
                let bmp = frame(SCALE, backdrop, |p| menu.draw_in(p, pal, AREA));
                let row = menu.row_rect(0);
                let fill = at(&bmp, SCALE, row.cx(), row.cy());
                let band = |x, w| Rect::new(row.x + x, row.y + 3.0, w, row.h - 6.0);
                for (part, region, goal) in [
                    ("label", band(34.0, 70.0), TEXT_CONTRAST),
                    ("icon", band(8.0, 20.0), HINT_CONTRAST),
                ] {
                    let need = goal.min(contrast(error, pal.popup));
                    let actual = strongest(&bmp, SCALE, region, fill);
                    if actual < need {
                        failures.push(format!(
                            "{part}: {actual} < {need}, {backdrop:?}, lit {lit}, dark {}",
                            pal.dark
                        ));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_keyboard_selection_is_visible_when_the_highlight_fill_has_zero_alpha() {
    let pal = Palette {
        text: [0; 3],
        muted: [0; 3],
        faint: [0; 3],
        accent: [0; 3],
        popup: [80; 3],
        hover: [0; 3],
        ..LIGHT
    };
    let mut menu = rows(vec![Item::new(1, "").into(); 2], Some(Glass::DEFAULT));
    let before = frame(1.5, pal.popup, |p| menu.draw_in(p, &pal, AREA));
    menu.step(true);
    let first = frame(1.5, pal.popup, |p| menu.draw_in(p, &pal, AREA));
    menu.step(true);
    let second = frame(1.5, pal.popup, |p| menu.draw_in(p, &pal, AREA));
    assert_eq!(menu.lit_alpha(), 0.0);
    assert!(first.pixels != before.pixels, "the first row is marked");
    assert!(first.pixels != second.pixels, "the mark follows the keys");
}

#[test]
fn a_nonzero_highlight_that_rounds_to_the_fill_still_marks_the_selected_row() {
    let pal = Palette {
        text: [0; 3],
        muted: [0; 3],
        faint: [0; 3],
        accent: [0x84; 3],
        popup: [0x50; 3],
        hover: [0x70; 3],
        ..LIGHT
    };
    let mut menu = rows(vec![Item::new(1, "").into(); 2], Some(Glass::DEFAULT));
    let idle = frame(1.0, pal.popup, |p| menu.draw_in(p, &pal, AREA));
    menu.step(true);
    let first = frame(1.0, pal.popup, |p| menu.draw_in(p, &pal, AREA));
    let a = menu.row_rect(0);
    assert_eq!(menu.lit_alpha(), 7.0 / 256.0);
    assert_eq!(at(&first, 1.0, a.cx(), a.cy()), pal.popup);
    menu.step(true);
    let second = frame(1.0, pal.popup, |p| menu.draw_in(p, &pal, AREA));
    let b = menu.row_rect(1);
    let cue_y = |row: Rect| row.bottom() - 2.0;
    assert_ne!(
        at(&first, 1.0, a.cx(), cue_y(a)),
        at(&idle, 1.0, a.cx(), cue_y(a))
    );
    assert_eq!(
        at(&second, 1.0, a.cx(), cue_y(a)),
        at(&idle, 1.0, a.cx(), cue_y(a))
    );
    assert_ne!(
        at(&second, 1.0, b.cx(), cue_y(b)),
        at(&idle, 1.0, b.cx(), cue_y(b))
    );
}

#[test]
fn the_mark_uses_the_captured_color_when_it_matches_the_hover_ink() {
    let pal = LIGHT;
    let mut menu = rows(vec![Item::new(1, "").into()], Some(Glass::new(0.0, 0.0)));
    let idle = frame(1.0, pal.hover, |p| menu.draw_in(p, &pal, AREA));
    menu.step(true);
    let lit = frame(1.0, pal.hover, |p| menu.draw_in(p, &pal, AREA));
    let row = menu.row_rect(0);
    assert_eq!(menu.glass_tint(), Some(0.0));
    assert!(menu.lit_alpha() > 0.5);
    assert_eq!(at(&lit, 1.0, row.cx(), row.cy()), pal.hover);
    let y = row.bottom() - 2.0;
    assert_ne!(at(&idle, 1.0, row.cx(), y), at(&lit, 1.0, row.cx(), y));
}

#[test]
fn the_selection_mark_fits_short_and_narrow_rows_without_touching_other_pixels() {
    for scale in [1.0, 1.5] {
        for (w, h) in [(50.0, 1.0), (12.0, 16.0), (1.0, 1.0)] {
            let row = Rect::new(24.0, 24.0, w, h);
            let mut bounds = (0, 0, 0, 0);
            let surface = [0x50; 3];
            let bmp = frame(scale, surface, |p| {
                bounds = p.dev_rect(row);
                draw_row_cue(p, row, surface);
            });
            let (x0, y0, x1, y1) = bounds;
            let mut seen = 0;
            for (i, pixel) in bmp.pixels.as_chunks::<4>().0.iter().enumerate() {
                if pixel == &[surface[2], surface[1], surface[0], 255] {
                    continue;
                }
                let (x, y) = ((i as u32 % bmp.width) as i32, (i as u32 / bmp.width) as i32);
                assert!(
                    (x0..x1).contains(&x) && (y0..y1).contains(&y),
                    "{w}×{h} at {scale}: ({x}, {y})"
                );
                seen += 1;
            }
            assert!(seen > 0, "visible mark in {w}×{h} at {scale}");
        }
    }
}

#[test]
fn secondary_text_with_a_stronger_opaque_ink_keeps_its_own_floor() {
    let pal = Palette {
        text: [80; 3],
        muted: [100; 3],
        accent: [80; 3],
        faint: [80; 3],
        popup: [0; 3],
        hover: [0; 3],
        ..DARK
    };
    let mut menu = rows(
        vec![Item::new(1, "").two_line("HHHH")],
        Some(Glass::DEFAULT),
    );
    let bmp = frame(SCALE, pal.popup, |p| menu.draw_in(p, &pal, AREA));
    let row = menu.row_rect(0);
    let fill = at(&bmp, SCALE, row.cx(), row.cy());
    let band = Rect::new(row.x + 50.0, row.cy(), 65.0, row.h / 2.0 - 3.0);
    let actual = strongest(&bmp, SCALE, band, fill);
    let need = TEXT_CONTRAST.min(contrast(pal.muted, pal.popup));
    assert!(actual >= need, "{actual} < {need}");
}

#[test]
fn a_dark_shortcut_pill_keeps_at_least_the_contrast_of_the_solid_pill() {
    let draw = |glass| {
        let mut menu = rows(vec![Item::new(1, "").hint("HHHH").hint_pill()], glass);
        let mut pill_width = 0.0;
        let bmp = frame(SCALE, DARK.popup, |p| {
            pill_width = menu.pill_width(p, "HHHH");
            menu.draw_in(p, &DARK, AREA);
        });
        let row = menu.row_rect(0);
        let left = row.right() - 10.0 - pill_width;
        let fill = mix(DARK.popup, DARK.text, 0.14);
        let band = Rect::new(left + 6.0, row.cy() - 4.5, pill_width - 12.0, 9.0);
        strongest(&bmp, SCALE, band, fill)
    };
    let opaque = draw(None);
    let frosted = draw(Some(Glass::new(16.0, 1.0)));
    assert!(
        opaque > 3.0 && frosted >= opaque,
        "frosted {frosted}, opaque {opaque}"
    );
}

#[test]
fn a_current_row_keeps_its_fill_and_contrast_while_hover_fades_out() {
    let pal = Palette {
        text: [255; 3],
        muted: [255; 3],
        faint: [255; 3],
        accent: [255; 3],
        popup: [0; 3],
        hover: [150; 3],
        ..DARK
    };
    let items = vec![Item::new(1, "HHHH").current(), Item::new(2, "").into()];
    let mut menu = rows(items, Some(Glass::DEFAULT));
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    let mut draw = |menu: &mut Menu<u8>, clock: &ManualClock| {
        anim.begin_frame(clock.now());
        let bmp = frame(1.0, [255; 3], |p| {
            menu.draw_in_animated(p, &pal, AREA, &mut anim, "menu");
        });
        anim.end_frame();
        bmp
    };
    menu.highlight(0);
    let lit = draw(&mut menu, &clock);
    let row = menu.row_rect(0);
    let fill = |bmp| at(bmp, 1.0, row.cx(), row.cy());
    assert!(contrast(pal.text, fill(&lit)) >= TEXT_CONTRAST);
    menu.highlight(1);
    draw(&mut menu, &clock);
    clock.advance(Duration::from_millis(40));
    let fading = draw(&mut menu, &clock);
    let actual = contrast(pal.text, fill(&fading));
    assert!(actual >= TEXT_CONTRAST, "mid-fade contrast {actual}");
    assert_eq!(fill(&fading), fill(&lit));
}

fn current_row_frames(scale: f32) -> (Bitmap, Bitmap, Rect) {
    let mut look = frosted();
    look.glass = Some(Glass::new(16.0, 1.0));
    let mut cascade = Cascade::new_marked(
        vec![
            MarkedNode::new(Item::new(1, "Current folder").current()),
            MarkedNode::new(Item::new(2, "Other folder")),
        ],
        Rect::new(60.0, 60.0, 0.0, 0.0),
    )
    .min_width(240.0)
    .with_look(look);
    let before = frame(scale, LIGHT.page, |p| cascade.draw_in(p, &LIGHT, AREA));
    let row = cascade.menu(0).unwrap().row_rect(0);
    assert_eq!(cascade.key(&KeyName::Down), Outcome::Changed);
    let after = frame(scale, LIGHT.page, |p| cascade.draw_in(p, &LIGHT, AREA));
    (before, after, row)
}

#[test]
fn down_marks_a_current_frosted_row_whose_fill_stays_the_same() {
    let marks = [1.0, 1.5].map(|scale| {
        let (before, after, row) = current_row_frames(scale);
        let fill = at(&before, scale, row.cx(), row.cy());
        assert!(contrast(fill, LIGHT.popup) >= 1.10);
        assert_eq!(at(&after, scale, row.cx(), row.cy()), fill);
        let x = (row.cx() * scale) as usize;
        let bottom = (row.bottom() * scale).round() as usize;
        let mark = |bmp| [dev(bmp, x, bottom - 3), dev(bmp, x, bottom - 2)];
        assert_ne!(mark(&before), [[0; 3], [255; 3]]);
        mark(&after)
    });
    assert_eq!(marks, [[[0; 3], [255; 3]]; 2]);
}

/// The current row before (left) and after (right) Down selects it on glass.
#[test]
#[ignore = "writes specimens for a person to look at"]
fn frosted_current_row_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
        let (before, after, _) = current_row_frames(scale);
        let mut bmp = Bitmap::new(2 * before.width, before.height);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        let (w, h) = (before.width as i32, before.height as i32);
        p.blit(&before, 0, h, 0, 0);
        p.blit(&after, 0, h, w, 0);
        bmp.write_png(&out.join(format!("menu-frosted-current{suffix}.png")))
            .unwrap();
    }
}

/// Renders solid, high-contrast and frosted rows at both specimen scales. The last
/// column shows the selection mark with a palette that cannot use a hover fill.
#[test]
#[ignore = "writes specimens for a person to look at"]
fn frosted_row_fixes_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    let (w, h) = (286.0, 160.0);
    for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
        let mut bmp = Bitmap::new((4.0 * w * scale) as u32, (2.0 * h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (row, stock) in [LIGHT, DARK].into_iter().enumerate() {
            for col in 0..4 {
                let area = Rect::new(col as f32 * w, row as f32 * h, w, h);
                let pal = if col == 3 {
                    Palette {
                        text: [0; 3],
                        muted: [0; 3],
                        faint: [0; 3],
                        accent: [0; 3],
                        popup: if stock.dark { [100; 3] } else { [80; 3] },
                        hover: [0; 3],
                        ..stock
                    }
                } else {
                    stock
                };
                let ground = if col == 3 {
                    pal.popup
                } else {
                    Glass::worst(&pal)
                };
                let items = vec![
                    Item::new(1, "Delete").icon(crate::glyph::RECENT).danger(),
                    Item::new(2, "Pinned").hint("Ctrl+P").hint_pill().current(),
                    Item::new(3, "Sync").two_line("All files"),
                ];
                let mut look = frosted();
                look.glass = (col > 0).then_some(Glass::DEFAULT);
                let mut menu = Menu::new_marked(items, area.x + 12.0, area.y + 10.0, false)
                    .min_width(240.0)
                    .with_look(look);
                menu.set_high_contrast(col == 1);
                menu.highlight(2);
                let clip = p.clip(area);
                p.fill(area, ground);
                menu.draw_in(&mut p, &pal, area);
                p.restore(clip);
            }
        }
        bmp.write_png(&out.join(format!("menu-frosted-rows{suffix}.png")))
            .unwrap();
    }
}

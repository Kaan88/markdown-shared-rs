//! Renders frosted rows over controlled backgrounds to check their inks and selection.

use super::more_tests::strongest;
use super::tests::{AREA, H, W, at, frosted};
use super::*;
use crate::anim::{Animator, Clock, ManualClock};
use crate::cover::contrast;
use crate::gfx::Gfx;
use crate::menu::{Item, MarkedItem};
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

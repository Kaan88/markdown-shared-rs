//! The pin of batch K-mail: every knob the batch added is off until it is set, so a scene that
//! sets none of them (a menu of plain, marked and rich rows, the buttons, a split button, a
//! dialog card) draws the pixels it drew before the batch. The scene has no text in it (every
//! label is empty), so what it draws is shapes alone, the same on every system. The hashes were
//! taken on 4ce4041, the commit before the batch, light and dark, at 1 and 1.5.

use crate::controls::button::{self, Kind};
use crate::controls::menu_button::{self, SplitLook};
use crate::gfx::{Gfx, Painter, Rect};
use crate::menu::{Item, Lead, Look, Menu};
use crate::overlay;
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

fn plain() -> Menu<u8> {
    let mut m = Menu::new(
        vec![
            Item::new(0, ""),
            Item::new(1, "").icon(crate::glyph::FOLDER).checked(true),
            Item::new(2, "").icon(crate::glyph::CLOSE).sep(),
            Item::new(3, "").enabled(false),
            Item::new(4, "").checked(false),
        ],
        10.0,
        10.0,
        false,
    );
    m.hover = Some(1);
    m
}

fn rich() -> Menu<u8> {
    let tile = |t: &str| Lead::Tile {
        text: t.into(),
        fill: [0x0f, 0x6c, 0xbd],
    };
    let mut m = Menu::new_marked(
        vec![
            Item::new(0, "").heading(),
            Item::new(1, "").two_line("").lead(tile("")),
            Item::new(2, "").two_line("").lead(Lead::Round {
                text: String::new(),
                fill: [0xc2, 0x39, 0xb3],
            }),
            Item::new(3, "").sep().heading(),
            Item::new(4, "").multi_check(true),
            Item::new(5, "").radio(true),
            Item::new(6, "").icon(crate::glyph::CLOSE).sep().danger(),
        ],
        250.0,
        10.0,
        false,
    );
    m.hover = Some(2);
    m
}

fn scene(pal: &Palette, scale: f32) -> Bitmap {
    let mut bmp = Bitmap::new((720.0 * scale) as u32, (560.0 * scale) as u32);
    bmp.clear([128; 3]);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        let area = Rect::new(0.0, 0.0, 720.0, 330.0);
        plain().draw_in(&mut p, pal, area);
        rich().draw_in(&mut p, pal, area);
        let mut flat = Menu::new(
            (0..9).map(|i| Item::new(i, "").checked(i == 2)).collect(),
            500.0,
            10.0,
            false,
        )
        .with_look(Look::FLAT);
        flat.hover = Some(3);
        flat.draw_in(&mut p, pal, Rect::new(0.0, 0.0, 720.0, 150.0));
        let hover = button::Look {
            hovered: true,
            ..button::Look::default()
        };
        for (i, kind) in Kind::ALL.into_iter().enumerate() {
            let x = 10.0 + 110.0 * i as f32;
            let look = if i == 1 {
                hover
            } else {
                button::Look::default()
            };
            button::draw(
                &mut p,
                pal,
                Rect::new(x, 340.0, 100.0, 32.0),
                "",
                kind,
                look,
            );
            button::draw_with_icon(
                &mut p,
                pal,
                Rect::new(x, 380.0, 100.0, 32.0),
                Some(crate::glyph::CLOSE),
                "",
                kind,
                look,
            );
            menu_button::draw_split(
                &mut p,
                pal,
                Rect::new(x, 420.0, 100.0, 32.0),
                "",
                kind,
                SplitLook {
                    chevron: look,
                    ..SplitLook::default()
                },
            );
        }
        let card = Rect::new(460.0, 340.0, 240.0, 200.0);
        overlay::draw_dialog_card(&mut p, pal, card);
        overlay::draw_dialog_card_with(
            &mut p,
            pal,
            Rect::new(20.0, 460.0, 200.0, 90.0),
            14.0,
            Some(1.0),
        );
    }
    bmp
}

fn fnv(bmp: &Bitmap) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in &bmp.pixels {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[test]
fn a_scene_that_sets_no_k_mail_knob_draws_the_pixels_it_drew_before_the_batch() {
    let pinned = [
        (&LIGHT, 1.0, 0xf191_8a41_5e33_7dd4u64),
        (&LIGHT, 1.5, 0xc3dd_225d_08c6_fd91),
        (&DARK, 1.0, 0x2455_ac54_11dd_10d4),
        (&DARK, 1.5, 0x6779_c4ed_ab9c_51ca),
    ];
    for (pal, scale, hash) in pinned {
        let got = fnv(&scene(pal, scale));
        assert_eq!(got, hash, "dark={} scale={scale}: {got:#018x}", pal.dark);
    }
}

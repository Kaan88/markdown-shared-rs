//! The pin of batches K-files and K-shadow: every knob they added is off until it is set, so a
//! scene that sets none of them (a Files table header and its rows, a property grid, subtle
//! buttons with icons, and a menu, a dialog card, a toast, a tip and a flyout card with their
//! shadows) draws the pixels it drew before the batches. The scene has no text in it (every
//! label and title is empty), so what it draws is shapes alone, the same on every system. The
//! hashes were taken on d838cf6, the commit before the batches, light and dark, at 1 and 1.5.
//!
//! The module is not built on macOS: the scene draws slightly different pixels there (CI's
//! macOS job got 0x6a3a654656405120 for light at 1), so the hashes, taken on Windows, hold for
//! Windows and Linux. The knobs' own tests, which compare a knob left at its default with the
//! old call, run on every system.

use crate::controls::button::{self, Kind};
use crate::controls::icon_button;
use crate::gfx::{Gfx, Painter, Rect};
use crate::menu::{Item, Look, Menu};
use crate::overlay::{self, Bubble};
use crate::propgrid::{self, PropGrid};
use crate::table::{self, Align, Column, HeaderHit, RowState, Selection, Sort, Table};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

fn files() -> Table {
    let mut t = Table::new(vec![
        Column::new(1, "", 220.0).flex(1.0),
        Column::new(2, "", 90.0).align(Align::Right),
        Column::new(3, "", 140.0),
    ]);
    t.layout(520.0);
    t.set_sort(Some(Sort {
        column: 2,
        descending: false,
    }));
    t
}

fn scene(pal: &Palette, scale: f32) -> Bitmap {
    let mut bmp = Bitmap::new((720.0 * scale) as u32, (640.0 * scale) as u32);
    bmp.clear([128; 3]);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        // A Files table: header with a sort mark and a hot edge, then four rows.
        let mut t = files();
        let header = Rect::new(10.0, 10.0, 520.0, table::HEADER_H);
        table::draw_header(&mut p, pal, &t, header, Some(HeaderHit::Edge(0)), false);
        let below = Rect::new(10.0, 50.0, 520.0, table::HEADER_H);
        table::draw_header(&mut p, pal, &t, below, Some(HeaderHit::Title(1)), true);
        t.set_sort(Some(Sort {
            column: 1,
            descending: true,
        }));
        table::draw_header(
            &mut p,
            pal,
            &t,
            Rect::new(10.0, 90.0, 520.0, 30.0),
            None,
            false,
        );
        for (i, (sel, hov, press)) in [
            (false, false, false),
            (true, false, false),
            (false, true, false),
            (false, true, true),
        ]
        .into_iter()
        .enumerate()
        {
            let st = RowState {
                selected: sel,
                hovered: hov,
                pressed: press,
                high_contrast: false,
            };
            let y = 130.0 + 30.0 * i as f32;
            table::draw_row_fill(
                &mut p,
                pal,
                Rect::new(10.0, y, 250.0, 28.0),
                st,
                Selection::Fill,
            );
            table::draw_row_fill(
                &mut p,
                pal,
                Rect::new(270.0, y, 250.0, 28.0),
                st,
                Selection::Marked,
            );
        }
        // A property grid with empty labels and values.
        let mut g = PropGrid::new();
        g.heading("");
        g.row("", "");
        g.row("", "");
        g.heading("");
        g.row("", "");
        let lay = g.layout(10.0, 260.0, 300.0, &[40.0; 5], 16.0, |_, _| 16.0);
        propgrid::draw(&mut p, pal, &g, &lay, true);
        // Subtle buttons and icon buttons.
        for (i, hovered) in [false, true].into_iter().enumerate() {
            let look = button::Look {
                hovered,
                ..button::Look::default()
            };
            let x = 330.0 + 120.0 * i as f32;
            button::draw_with_icon(
                &mut p,
                pal,
                Rect::new(x, 260.0, 110.0, 32.0),
                Some(crate::glyph::CLOSE),
                "",
                Kind::Subtle,
                look,
            );
            icon_button::draw(
                &mut p,
                pal,
                icon_button::rect(x, 300.0),
                crate::glyph::CLOSE,
                look,
            );
        }
        // Shadows: a menu, a soft menu, a dialog card, a soft card, a toast, a tip, a flyout.
        let area = Rect::new(0.0, 340.0, 720.0, 300.0);
        let mut m = Menu::new(
            vec![Item::new(0, ""), Item::new(1, "").sep(), Item::new(2, "")],
            20.0,
            350.0,
            false,
        );
        m.hover = Some(0);
        m.draw_in(&mut p, pal, area);
        let soft = Look {
            soft_shadow: true,
            ..Look::ROUNDED
        };
        let mut s = Menu::new(
            vec![Item::new(0, ""), Item::new(1, "")],
            160.0,
            350.0,
            false,
        )
        .with_look(soft);
        s.hover = Some(1);
        s.draw_in(&mut p, pal, area);
        overlay::draw_dialog_card(&mut p, pal, Rect::new(300.0, 350.0, 200.0, 120.0));
        overlay::draw_dialog_card_with(
            &mut p,
            pal,
            Rect::new(510.0, 350.0, 190.0, 120.0),
            14.0,
            Some(1.0),
        );
        let page = Rect::new(0.0, 480.0, 720.0, 160.0);
        Bubble::toast(&mut p, "", page).draw(&mut p, pal);
        let anchor = Rect::new(40.0, 500.0, 40.0, 24.0);
        Bubble::tip(&mut p, "", anchor, 720.0, 640.0).draw(&mut p, pal);
        crate::flyout::draw_card(&mut p, pal, Rect::new(560.0, 490.0, 130.0, 100.0));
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
fn a_scene_that_sets_no_k_files_or_k_shadow_knob_draws_the_pixels_it_drew_before_the_batches() {
    let pinned = [
        (&LIGHT, 1.0, 0x272d_8a1e_dc68_8147u64),
        (&LIGHT, 1.5, 0x912a_ca8e_1194_a418),
        (&DARK, 1.0, 0xaada_fc8c_a6a0_22b2),
        (&DARK, 1.5, 0x1b14_200d_96e1_1a24),
    ];
    for (pal, scale, hash) in pinned {
        let got = fnv(&scene(pal, scale));
        assert_eq!(got, hash, "dark={} scale={scale}: {got:#018x}", pal.dark);
    }
}

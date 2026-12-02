//! Tests of batches K-files and K-shadow: the Files table's header edges and sort chevron, the
//! rounded row fill, the property grid's fixed columns and row pitch, the muted icon of a subtle
//! button, and the one shadow scale that every shadow honours. The pin that none of it changes
//! what is drawn until it is asked for is `kfiles_pin_tests`. The sheets:
//! `cargo test -p mdshared-ui kfiles_sheets -- --ignored`, writing `kfiles-*.png` to
//! `target/specimen` (or to the directory in the environment variable `KFILES_SPECIMENS`).

use crate::controls::button::{self, IconTint, Kind};
use crate::controls::icon_button;
use crate::gfx::{Face, Gfx, Painter, Rect, Rgb, set_shadow_scale, shadow_scale};
use crate::menu::{Item, Menu};
use crate::overlay::{self, Bubble};
use crate::propgrid::{self, PropGrid};
use crate::table::{
    self, Align, Column, HeaderEdges, HeaderHit, HeaderStyle, RowState, Selection, Sort, SortMark,
    Table,
};
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

fn canvas(w: f32, h: f32, scale: f32, ground: Rgb) -> (Bitmap, Gfx) {
    let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
    bmp.clear(ground);
    (bmp, Gfx::new())
}

fn px(b: &Bitmap, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * b.width + x) * 4) as usize;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

fn files() -> Table {
    let mut t = Table::new(vec![
        Column::new(1, "Name", 200.0).flex(1.0),
        Column::new(2, "Size", 90.0).align(Align::Right),
        Column::new(3, "Modified", 120.0),
    ]);
    t.layout(410.0);
    t
}

const HEADER: Rect = Rect::new(10.0, 10.0, 410.0, table::HEADER_H);

fn header(pal: &Palette, t: &Table, hot: Option<HeaderHit>, style: Option<HeaderStyle>) -> Bitmap {
    let (mut bmp, mut gfx) = canvas(440.0, 50.0, 1.0, pal.page);
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        match style {
            Some(s) => table::draw_header_styled(&mut p, pal, t, HEADER, hot, false, s),
            None => table::draw_header(&mut p, pal, t, HEADER, hot, false),
        }
    }
    bmp
}

// ---- K-files: the header --------------------------------------------------------------------

#[test]
fn a_header_styled_with_the_defaults_is_the_plain_header_pixel_for_pixel() {
    for pal in [&LIGHT, &DARK] {
        let mut t = files();
        for sort in [
            None,
            Some(Sort {
                column: 2,
                descending: false,
            }),
            Some(Sort {
                column: 1,
                descending: true,
            }),
        ] {
            t.set_sort(sort);
            for hot in [None, Some(HeaderHit::Edge(0)), Some(HeaderHit::Title(1))] {
                assert_eq!(
                    header(pal, &t, hot, None).pixels,
                    header(pal, &t, hot, Some(HeaderStyle::new())).pixels
                );
            }
        }
    }
}

#[test]
fn the_style_builders_set_their_field_and_the_default_is_inset_glyphs() {
    let d = HeaderStyle::new();
    assert_eq!(
        (d.edges, d.sort_mark),
        (HeaderEdges::Inset, SortMark::Glyph)
    );
    assert_eq!(HeaderEdges::default(), HeaderEdges::Inset);
    assert_eq!(SortMark::default(), SortMark::Glyph);
    let s = d.edges(HeaderEdges::Full).sort_mark(SortMark::Chevron);
    assert_eq!(
        (s.edges, s.sort_mark),
        (HeaderEdges::Full, SortMark::Chevron)
    );
    assert_eq!(s.edges(HeaderEdges::Inset).edges, HeaderEdges::Inset);
}

#[test]
fn full_hairlines_run_the_whole_header_where_inset_ones_stop_seven_px_short() {
    for pal in [&LIGHT, &DARK] {
        let t = files();
        let edge_x = (HEADER.x + t.spans()[0].w) as u32 - 1;
        let inset = header(pal, &t, None, None);
        let full = header(
            pal,
            &t,
            None,
            Some(HeaderStyle::new().edges(HeaderEdges::Full)),
        );
        let (top, middle) = (HEADER.y as u32 + 2, HEADER.y as u32 + 15);
        assert_eq!(px(&inset, edge_x, top), pal.bar, "inset: clear at the top");
        assert_eq!(px(&inset, edge_x, middle), pal.line);
        assert_eq!(
            px(&full, edge_x, top),
            pal.line,
            "full: the line to the top"
        );
        assert_eq!(px(&full, edge_x, middle), pal.line);
        // Only the hairlines differ: every pixel that changed is on an edge column.
        let w = inset.width as usize;
        let edges: Vec<usize> = t
            .spans()
            .iter()
            .map(|s| (HEADER.x + s.x + s.w) as usize - 1)
            .collect();
        for (i, (a, b)) in inset
            .pixels
            .chunks(4)
            .zip(full.pixels.chunks(4))
            .enumerate()
        {
            if a != b {
                assert!(edges.contains(&(i % w)), "pixel {i} is off the edges");
            }
        }
        // The hot edge is the accent either way.
        let hot = Some(HeaderHit::Edge(0));
        let style = HeaderStyle::new().edges(HeaderEdges::Full);
        for b in [
            header(pal, &t, hot, None),
            header(pal, &t, hot, Some(style)),
        ] {
            assert_eq!(px(&b, edge_x, top), pal.accent);
            assert_eq!(px(&b, edge_x - 1, middle), pal.accent);
        }
    }
}

#[test]
fn a_chevron_sort_mark_is_the_up_and_down_chevron_at_twelve_px_beside_the_title() {
    for pal in [&LIGHT, &DARK] {
        let mut t = files();
        let style = HeaderStyle::new().sort_mark(SortMark::Chevron);
        t.set_sort(Some(Sort {
            column: 1,
            descending: false,
        }));
        let up = header(pal, &t, None, Some(style));
        let glyph = header(pal, &t, None, None);
        assert_ne!(up.pixels, glyph.pixels, "the chevron is not the glyph");
        t.set_sort(Some(Sort {
            column: 1,
            descending: true,
        }));
        let down = header(pal, &t, None, Some(style));
        assert_ne!(up.pixels, down.pixels, "up and down differ");
        // A table not sorted draws no mark whatever the style.
        t.set_sort(None);
        assert_eq!(
            header(pal, &t, None, Some(style)).pixels,
            header(pal, &t, None, None).pixels
        );
    }
}

// ---- K-files: the row fill ------------------------------------------------------------------

fn fill(pal: &Palette, scale: f32, state: RowState, sel: Selection, radius: Option<f32>) -> Bitmap {
    let (mut bmp, mut gfx) = canvas(120.0, 40.0, scale, [90, 90, 90]);
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        let row = Rect::new(10.0, 6.0, 100.0, 28.0);
        match radius {
            Some(r) => table::draw_row_fill_rounded(&mut p, pal, row, state, sel, r),
            None => table::draw_row_fill(&mut p, pal, row, state, sel),
        }
    }
    bmp
}

fn states() -> Vec<RowState> {
    let mut v = Vec::new();
    for selected in [false, true] {
        for hovered in [false, true] {
            for pressed in [false, true] {
                v.push(RowState {
                    selected,
                    hovered,
                    pressed,
                    high_contrast: false,
                });
            }
        }
    }
    v
}

#[test]
fn a_row_fill_with_no_radius_or_nonsense_for_one_is_the_square_fill_pixel_for_pixel() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            for state in states() {
                for sel in [Selection::Fill, Selection::Marked] {
                    let plain = fill(pal, scale, state, sel, None).pixels;
                    for r in [0.0, -3.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                        assert_eq!(plain, fill(pal, scale, state, sel, Some(r)).pixels, "{r}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_rounded_row_fill_leaves_its_corners_and_fills_its_middle() {
    for pal in [&LIGHT, &DARK] {
        let state = RowState {
            selected: true,
            ..RowState::default()
        };
        let sq = fill(pal, 1.0, state, Selection::Fill, None);
        let rd = fill(pal, 1.0, state, Selection::Fill, Some(5.0));
        let ground = [90, 90, 90];
        assert_eq!(
            px(&sq, 10, 6),
            px(&sq, 60, 20),
            "square: the corner is filled"
        );
        assert_eq!(
            px(&rd, 10, 6),
            ground,
            "rounded: the corner pixel is the ground"
        );
        assert_eq!(px(&rd, 109, 33), ground);
        assert_eq!(px(&rd, 60, 20), px(&sq, 60, 20), "the middle is the same");
        assert_eq!(
            px(&rd, 60, 6),
            px(&sq, 60, 6),
            "the straight edge is the same"
        );
        // Nothing outside the row changes, and a hover rounds as a selection does.
        let hot = RowState {
            hovered: true,
            ..RowState::default()
        };
        let h = fill(pal, 1.0, hot, Selection::Fill, Some(5.0));
        assert_eq!(px(&h, 10, 6), ground);
        assert_eq!(px(&h, 60, 20), pal.hover);
        let pressed = RowState {
            pressed: true,
            ..hot
        };
        assert_eq!(
            px(&fill(pal, 1.0, pressed, Selection::Fill, Some(5.0)), 60, 20),
            pal.press
        );
        // At rest nothing is drawn.
        let rest = fill(pal, 1.0, RowState::default(), Selection::Marked, Some(5.0));
        assert_eq!(px(&rest, 60, 20), ground);
    }
}

#[test]
fn a_rounded_marked_row_keeps_its_accent_mark_and_a_huge_radius_is_held_to_the_row() {
    let pal = &LIGHT;
    let state = RowState {
        selected: true,
        ..RowState::default()
    };
    let rd = fill(pal, 1.0, state, Selection::Marked, Some(5.0));
    assert_eq!(px(&rd, 11, 20), pal.accent, "the mark at the left edge");
    let huge = fill(pal, 1.0, state, Selection::Fill, Some(1.0e9));
    assert_eq!(px(&huge, 60, 20), pal.selection);
    // A degenerate rectangle draws nothing and does not panic.
    let (mut bmp, mut gfx) = canvas(40.0, 40.0, 1.0, [1, 2, 3]);
    let before = bmp.pixels.clone();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        for r in [
            Rect::new(f32::NAN, 0.0, 10.0, 10.0),
            Rect::new(0.0, 0.0, 0.0, 10.0),
            Rect::new(0.0, 0.0, -5.0, 10.0),
        ] {
            table::draw_row_fill_rounded(&mut p, pal, r, state, Selection::Fill, 5.0);
        }
    }
    assert_eq!(bmp.pixels, before);
}

// ---- K-files: the property grid -------------------------------------------------------------

fn grid() -> PropGrid {
    let mut g = PropGrid::new();
    g.row("Name", "report.pdf");
    g.row("A much longer label than the others", "12 KB");
    g.heading("Dates");
    g.row("Modified", "today");
    g
}

fn lay(g: &PropGrid, width: f32) -> propgrid::Layout {
    g.layout(5.0, 7.0, width, &[40.0, 150.0, 0.0, 60.0], 16.0, |_, _| {
        16.0
    })
}

#[test]
fn a_grid_without_the_new_builders_lays_out_as_it_did() {
    let g = grid();
    assert_eq!((g.columns(), g.row_pitch()), (None, None));
    let l = lay(&g, 300.0);
    assert_eq!(l.label_w, 135.0, "the widest label held to its share");
    assert_eq!(l.places[0].value.x - l.places[0].label.right(), 16.0);
    assert_eq!(l.places[1].row.y - l.places[0].row.bottom(), 6.0);
}

#[test]
fn fixed_columns_give_a_label_column_of_that_width_and_a_gap_of_that_size() {
    let g = grid().with_columns(96.0, 12.0);
    assert_eq!(g.columns(), Some((96.0, 12.0)));
    for width in [300.0, 500.0] {
        let l = lay(&g, width);
        assert_eq!(l.label_w, 96.0);
        for pl in l.places.iter().filter(|pl| pl.value.w > 0.0) {
            assert_eq!(pl.label.x, 5.0);
            assert_eq!(pl.label.w, 96.0);
            assert_eq!(pl.value.x, 5.0 + 96.0 + 12.0);
            assert_eq!(pl.value.right(), 5.0 + width, "the value takes the rest");
        }
    }
    // A column wider than the grid is held to the grid; nonsense is 0.
    assert_eq!(lay(&grid().with_columns(96.0, 12.0), 50.0).label_w, 50.0);
    for bad in [-4.0, f32::NAN, f32::INFINITY] {
        let l = lay(&grid().with_columns(bad, bad), 300.0);
        assert_eq!(l.label_w, 0.0);
        assert_eq!(l.places[0].value.x, 5.0);
    }
}

#[test]
fn a_row_pitch_puts_one_line_rows_that_far_apart_top_to_top() {
    let g = grid().with_row_pitch(24.0);
    assert_eq!(g.row_pitch(), Some(24.0));
    let l = lay(&g, 300.0);
    assert_eq!(l.places[1].row.y - l.places[0].row.y, 24.0);
    // The heading keeps its own spacing: 12 below the row before it.
    assert_eq!(l.places[2].row.y - l.places[1].row.bottom(), 12.0);
    assert_eq!(l.places[3].row.y - l.places[2].row.y, 16.0 + 12.0);
    // A taller row keeps the same gap below it.
    let tall = grid()
        .with_row_pitch(24.0)
        .layout(0.0, 0.0, 300.0, &[40.0; 4], 16.0, |i, _| {
            if i == 0 { 48.0 } else { 16.0 }
        });
    assert_eq!(tall.places[1].row.y - tall.places[0].row.bottom(), 8.0);
    // A pitch below the line's height is no gap; nonsense is no gap.
    for pitch in [0.0, 10.0, -5.0, f32::NAN] {
        let l = lay(&grid().with_row_pitch(pitch), 300.0);
        assert_eq!(l.places[1].row.y, l.places[0].row.bottom(), "{pitch}");
    }
    // Together, as the Files panel asks for them.
    let both = lay(&grid().with_columns(96.0, 12.0).with_row_pitch(24.0), 300.0);
    assert_eq!(
        (both.label_w, both.places[1].row.y - both.places[0].row.y),
        (96.0, 24.0)
    );
}

#[test]
fn a_grid_with_fixed_columns_draws_its_labels_in_the_column_and_elides_the_long_one() {
    let pal = &LIGHT;
    let mut g = grid().with_columns(96.0, 12.0).with_row_pitch(24.0);
    g.set_value(0, "x");
    let (mut bmp, mut gfx) = canvas(400.0, 140.0, 1.0, pal.page);
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let l = propgrid::measure(&mut p, pal, &g, 10.0, 10.0, 380.0);
        assert_eq!(l.label_w, 96.0);
        propgrid::draw(&mut p, pal, &g, &l, false);
    }
    let row = (10.0 + 24.0) as u32;
    let right_of_label =
        (10 + 96..10 + 96 + 12).any(|x| (row..row + 16).any(|y| px(&bmp, x, y) != pal.page));
    assert!(
        !right_of_label,
        "the gap stays empty: the long label is elided"
    );
    let in_label = (10..10 + 96).any(|x| (row..row + 16).any(|y| px(&bmp, x, y) != pal.page));
    assert!(in_label, "and it draws in its column");
}

// ---- K-files: the muted icon ----------------------------------------------------------------

fn subtle(
    pal: &Palette,
    kind: Kind,
    look: button::Look,
    label: &str,
    tint: Option<IconTint>,
) -> Bitmap {
    let (mut bmp, mut gfx) = canvas(140.0, 44.0, 1.0, pal.page);
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let r = Rect::new(4.0, 6.0, 130.0, 32.0);
        let icon = Some(crate::glyph::FOLDER);
        match tint {
            Some(t) => button::draw_with_icon_tint(&mut p, pal, r, icon, label, kind, look, t),
            None => button::draw_with_icon(&mut p, pal, r, icon, label, kind, look),
        }
    }
    bmp
}

fn distance(b: &Bitmap, area: (u32, u32, u32, u32), to: Rgb) -> u32 {
    let mut sum = 0;
    for y in area.1..area.3 {
        for x in area.0..area.2 {
            let c = px(b, x, y);
            sum += (0..3).map(|i| u32::from(c[i].abs_diff(to[i]))).sum::<u32>();
        }
    }
    sum
}

#[test]
fn an_ink_tint_is_the_plain_icon_button_for_every_kind_and_state() {
    let looks = [
        button::Look::default(),
        button::Look {
            hovered: true,
            ..Default::default()
        },
        button::Look {
            pressed: true,
            hovered: true,
            ..Default::default()
        },
        button::Look {
            disabled: true,
            ..Default::default()
        },
    ];
    for pal in [&LIGHT, &DARK] {
        for kind in Kind::ALL {
            for look in looks {
                for label in ["", "Open"] {
                    let plain = subtle(pal, kind, look, label, None).pixels;
                    assert_eq!(
                        plain,
                        subtle(pal, kind, look, label, Some(IconTint::Ink)).pixels
                    );
                    if kind != Kind::Subtle || look.disabled {
                        assert_eq!(
                            plain,
                            subtle(pal, kind, look, label, Some(IconTint::Muted)).pixels,
                            "muted changes only a live subtle button: {kind:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_muted_subtle_button_draws_its_icon_in_the_muted_colour_and_its_label_as_before() {
    for pal in [&LIGHT, &DARK] {
        for look in [
            button::Look::default(),
            button::Look {
                hovered: true,
                ..Default::default()
            },
        ] {
            let plain = subtle(pal, Kind::Subtle, look, "Open", None);
            let muted = subtle(pal, Kind::Subtle, look, "Open", Some(IconTint::Muted));
            assert_ne!(plain.pixels, muted.pixels);
            // The group (icon, gap, label) is centred in the button; the icon is at its left.
            let text_w = {
                let (mut b, mut g) = canvas(10.0, 10.0, 1.0, [0; 3]);
                Painter::new(&mut b, &mut g, 1.0).measure(Face::Ui, button::TEXT, "Open")
            };
            let group = button::LEADING_ICON + button::LEADING_GAP + text_w;
            let left = 4.0 + (130.0 - group) / 2.0;
            let icon = (
                left.floor() as u32,
                6,
                (left + button::LEADING_ICON).ceil() as u32,
                38,
            );
            let outside_icon = |b: &Bitmap, c: u32| {
                (0..b.width).any(|x| {
                    !(icon.0..icon.2).contains(&x)
                        && (0..b.height).any(|y| px(b, x, y) != px(&plain, x, y) && c == 0)
                })
            };
            assert!(!outside_icon(&muted, 0), "only the icon's square changed");
            assert!(
                distance(&muted, icon, pal.muted) < distance(&plain, icon, pal.muted),
                "the icon is nearer the muted colour"
            );
        }
    }
}

#[test]
fn a_muted_icon_button_is_the_icon_in_the_muted_colour_and_a_disabled_one_stays_faint() {
    for pal in [&LIGHT, &DARK] {
        let draw = |look: button::Look, tint: Option<IconTint>| {
            let (mut bmp, mut gfx) = canvas(48.0, 48.0, 1.0, pal.page);
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                let r = icon_button::rect(8.0, 8.0);
                match tint {
                    Some(t) => {
                        icon_button::draw_tinted(&mut p, pal, r, crate::glyph::FOLDER, look, t)
                    }
                    None => icon_button::draw(&mut p, pal, r, crate::glyph::FOLDER, look),
                }
            }
            bmp
        };
        let rest = button::Look::default();
        let off = button::Look {
            disabled: true,
            ..rest
        };
        let plain = draw(rest, None);
        assert_eq!(plain.pixels, draw(rest, Some(IconTint::Ink)).pixels);
        let muted = draw(rest, Some(IconTint::Muted));
        let icon = (16, 16, 32, 32);
        assert!(distance(&muted, icon, pal.muted) < distance(&plain, icon, pal.muted));
        assert_eq!(
            draw(off, None).pixels,
            draw(off, Some(IconTint::Muted)).pixels
        );
        // Not a rectangle: nothing drawn, no panic.
        let (mut bmp, mut gfx) = canvas(8.0, 8.0, 1.0, [3; 3]);
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        icon_button::draw_tinted(
            &mut p,
            pal,
            Rect::new(f32::NAN, 0.0, 8.0, 8.0),
            crate::glyph::FOLDER,
            rest,
            IconTint::Muted,
        );
    }
}

// ---- K-shadow -------------------------------------------------------------------------------

const GROUND: Rgb = [200, 200, 200];

/// What each widget draws on a grey ground, with its own rectangle (shadow not included).
fn widgets(pal: &Palette) -> Vec<(&'static str, Bitmap, Rect)> {
    let mut out = Vec::new();
    let mut shoot = |name: &'static str, f: &dyn Fn(&mut Painter) -> Rect| {
        let (mut bmp, mut gfx) = canvas(260.0, 200.0, 1.0, GROUND);
        let r = {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            f(&mut p)
        };
        out.push((name, bmp, r));
    };
    let page = Rect::new(0.0, 0.0, 260.0, 200.0);
    shoot("menu", &|p| {
        let mut m = Menu::new(
            vec![Item::new(0, "One"), Item::new(1, "Two")],
            70.0,
            60.0,
            false,
        );
        m.draw_in(p, pal, page);
        m.rect()
    });
    shoot("soft menu", &|p| {
        let look = crate::menu::Look {
            soft_shadow: true,
            ..crate::menu::Look::ROUNDED
        };
        let mut m = Menu::new(
            vec![Item::new(0, "One"), Item::new(1, "Two")],
            70.0,
            60.0,
            false,
        )
        .with_look(look);
        m.draw_in(p, pal, page);
        m.rect()
    });
    shoot("dialog", &|p| {
        let r = Rect::new(60.0, 50.0, 140.0, 100.0);
        overlay::draw_dialog_card(p, pal, r);
        r
    });
    shoot("soft dialog", &|p| {
        let r = Rect::new(60.0, 50.0, 140.0, 100.0);
        overlay::draw_dialog_card_with(p, pal, r, 10.0, Some(1.0));
        r
    });
    shoot("toast", &|p| {
        let b = Bubble::toast(p, "Saved", page);
        b.draw(p, pal);
        b.rect
    });
    shoot("tip", &|p| {
        let b = Bubble::tip(p, "Open", Rect::new(100.0, 40.0, 40.0, 24.0), 260.0, 200.0);
        b.draw(p, pal);
        b.rect
    });
    shoot("flyout", &|p| {
        let r = Rect::new(60.0, 50.0, 140.0, 100.0);
        crate::flyout::draw_card(p, pal, r);
        r
    });
    out
}

/// How much darker than the ground the pixels outside `r` (and its border) are, summed.
fn shade_outside(b: &Bitmap, r: Rect) -> u64 {
    let mut sum = 0u64;
    for y in 0..b.height {
        for x in 0..b.width {
            let (fx, fy) = (x as f32, y as f32);
            if fx >= r.x - 1.0 && fx <= r.right() + 1.0 && fy >= r.y - 1.0 && fy <= r.bottom() + 1.0
            {
                continue;
            }
            let c = px(b, x, y);
            sum += (0..3)
                .map(|i| u64::from(GROUND[i].saturating_sub(c[i])))
                .sum::<u64>();
        }
    }
    sum
}

#[test]
fn every_toolkit_shadow_gets_lighter_with_the_scale_and_is_gone_at_zero() {
    for pal in [&LIGHT, &DARK] {
        set_shadow_scale(1.0);
        let full = widgets(pal);
        set_shadow_scale(0.5);
        let half = widgets(pal);
        set_shadow_scale(0.0);
        let none = widgets(pal);
        set_shadow_scale(1.0);
        for i in 0..full.len() {
            let name = full[i].0;
            let (a, b, c) = (
                shade_outside(&full[i].1, full[i].2),
                shade_outside(&half[i].1, half[i].2),
                shade_outside(&none[i].1, none[i].2),
            );
            assert!(a > 0, "{name} casts a shadow at 1 (dark={})", pal.dark);
            assert!(b > 0 && b < a, "{name}: half is lighter ({b} < {a})");
            assert_eq!(c, 0, "{name}: no shadow at 0");
        }
    }
}

#[test]
fn a_scale_of_one_is_the_default_and_leaves_every_widget_as_it_was() {
    assert_eq!(shadow_scale(), 1.0);
    for pal in [&LIGHT, &DARK] {
        let before = widgets(pal);
        set_shadow_scale(1.0);
        let after = widgets(pal);
        for (a, b) in before.iter().zip(&after) {
            assert_eq!(a.1.pixels, b.1.pixels, "{}", a.0);
        }
    }
}

// The scale acts on the shadow a Look's strength draws, not on the strength: the menu's shadow
// at strength 2 stays the old ten blends at 2 at the scale 1, and the scale a half takes that
// shadow halfway to the ground. So the scale a half at strength 1 is no longer the strength a
// half at the scale 1 (the old blends at a half lose levels to rounding unevenly).
#[test]
fn the_scale_acts_on_top_of_a_looks_own_strength() {
    let pal = &DARK;
    let dark_at = |strength: f32, scale: f32| {
        set_shadow_scale(scale);
        let look = crate::menu::Look {
            shadow_strength: strength,
            ..crate::menu::Look::ROUNDED
        };
        let (mut bmp, mut gfx) = canvas(260.0, 200.0, 1.0, GROUND);
        let r = {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            let mut m = Menu::new(vec![Item::new(0, "One")], 70.0, 60.0, false).with_look(look);
            m.draw_in(&mut p, pal, Rect::new(0.0, 0.0, 260.0, 200.0));
            m.rect()
        };
        set_shadow_scale(1.0);
        shade_outside(&bmp, r)
    };
    for k in [0.5f32, 1.0, 2.0] {
        let (full, half) = (dark_at(k, 1.0) as f64, dark_at(k, 0.5) as f64);
        assert!(full > 0.0);
        // Half of this strength's own shadow, to within the rounding of a level of 255: at
        // strength a half most of the menu's faint edge is one level below the ground, and half
        // a level rounds back to it, so up to 5% of the half is lost.
        assert!(
            (half - full / 2.0).abs() <= 0.05 * full / 2.0,
            "strength {k}: {half} against {full}"
        );
    }
    assert!(dark_at(2.0, 0.5) > dark_at(1.0, 0.5));
}

// ---- the sheets -----------------------------------------------------------------------------

fn dir() -> std::path::PathBuf {
    let d = std::env::var_os("KFILES_SPECIMENS").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen"),
        std::path::PathBuf::from,
    );
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Writes `draw`'s page, `w` x `h` logical px, as `kfiles-{name}-{light,dark}-{100,150}.png`.
fn sheet(name: &str, (w, h): (f32, f32), draw: impl Fn(&mut Painter, &Palette, Rect)) {
    for (pal, theme) in [(&LIGHT, "light"), (&DARK, "dark")] {
        for (scale, tag) in [(1.0, "100"), (1.5, "150")] {
            let (mut bmp, mut gfx) = canvas(w, h, scale, pal.page);
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                draw(&mut p, pal, Rect::new(0.0, 0.0, w, h));
            }
            bmp.write_png(&dir().join(format!("kfiles-{name}-{theme}-{tag}.png")))
                .unwrap();
        }
    }
}

const FILES: [(&str, &str, &str); 5] = [
    ("Documents", "", "Today 09:14"),
    ("report-final.pdf", "1.2 MB", "Yesterday"),
    ("holiday.jpg", "4.8 MB", "Mon 17 Nov"),
    ("notes.md", "3 KB", "12 Nov"),
    ("archive.zip", "220 MB", "2 Nov"),
];

/// A Files table, as the file manager draws it: a header with full hairlines and a chevron, rows
/// as pills with a selected, a hovered and a pressed one; `old` draws the same with no option.
fn files_table(p: &mut Painter, pal: &Palette, area: Rect, old: bool) {
    let mut t = Table::new(vec![
        Column::new(1, "Name", 220.0).flex(1.0),
        Column::new(2, "Size", 90.0).align(Align::Right),
        Column::new(3, "Modified", 120.0),
    ]);
    t.layout(area.w - 20.0);
    t.set_sort(Some(Sort {
        column: 1,
        descending: false,
    }));
    let header = Rect::new(area.x + 10.0, area.y + 10.0, area.w - 20.0, table::HEADER_H);
    if old {
        table::draw_header(p, pal, &t, header, None, false);
    } else {
        let style = HeaderStyle::new()
            .edges(HeaderEdges::Full)
            .sort_mark(SortMark::Chevron);
        table::draw_header_styled(p, pal, &t, header, Some(HeaderHit::Title(1)), false, style);
    }
    for (i, (name, size, date)) in FILES.iter().enumerate() {
        let row = Rect::new(
            header.x,
            header.bottom() + 4.0 + 32.0 * i as f32,
            header.w,
            32.0,
        );
        let state = RowState {
            selected: i == 1,
            hovered: i == 2 || i == 3,
            pressed: i == 3,
            high_contrast: false,
        };
        if old {
            table::draw_row_fill(p, pal, row, state, Selection::Marked);
        } else {
            table::draw_row_fill_rounded(p, pal, row, state, Selection::Fill, 5.0);
        }
        let inset = Rect::new(row.x, row.y, row.w, row.h);
        table::draw_cell_text(p, t.cell(inset, 0), Align::Left, name, pal.text);
        table::draw_cell_text(p, t.cell(inset, 1), Align::Right, size, pal.muted);
        table::draw_cell_text(p, t.cell(inset, 2), Align::Left, date, pal.muted);
    }
}

/// A grid of file tiles: a rounded fill behind the selected and the hovered one.
fn files_grid(p: &mut Painter, pal: &Palette, area: Rect) {
    for (i, (name, _, _)) in FILES.iter().enumerate() {
        let tile = Rect::new(area.x + 12.0 + 104.0 * i as f32, area.y + 12.0, 96.0, 96.0);
        let state = RowState {
            selected: i == 1,
            hovered: i == 2,
            ..RowState::default()
        };
        table::draw_row_fill_rounded(p, pal, tile, state, Selection::Fill, 5.0);
        p.icon(
            if i == 0 {
                crate::glyph::FOLDER
            } else {
                crate::glyph::DOC
            },
            32.0,
            tile.cx(),
            tile.y + 34.0,
            pal.muted,
        );
        p.text_center(
            Face::Ui,
            12.0,
            Rect::new(tile.x, tile.y + 62.0, tile.w, 24.0),
            name,
            pal.text,
        );
    }
}

fn prop_panel(p: &mut Painter, pal: &Palette, area: Rect) {
    let mut g = PropGrid::new()
        .with_columns(96.0, 12.0)
        .with_row_pitch(24.0)
        .with_overflow(propgrid::Overflow::Ellipsis);
    g.heading("General");
    g.row("Name", "report-final.pdf");
    g.row("Size", "1.2 MB (1 234 567 bytes)");
    g.row("Location", "C:\\Users\\kaan\\Documents\\Reports");
    g.row("A very long label indeed", "elided at the column");
    g.heading("Dates");
    g.row("Modified", "Yesterday 16:40");
    g.row("Created", "2 November 2026");
    let lay = propgrid::measure(p, pal, &g, area.x + 16.0, area.y + 12.0, area.w - 32.0);
    propgrid::draw(p, pal, &g, &lay, false);
}

fn subtle_buttons(p: &mut Painter, pal: &Palette, area: Rect) {
    let looks = [
        ("rest", button::Look::default()),
        (
            "hover",
            button::Look {
                hovered: true,
                ..Default::default()
            },
        ),
        (
            "pressed",
            button::Look {
                hovered: true,
                pressed: true,
                ..Default::default()
            },
        ),
        (
            "disabled",
            button::Look {
                disabled: true,
                ..Default::default()
            },
        ),
    ];
    for (row, tint) in [IconTint::Ink, IconTint::Muted].into_iter().enumerate() {
        let y = area.y + 14.0 + 96.0 * row as f32;
        for (i, (_, look)) in looks.iter().enumerate() {
            let x = area.x + 14.0 + 128.0 * i as f32;
            button::draw_with_icon_tint(
                p,
                pal,
                Rect::new(x, y, 118.0, 32.0),
                Some(crate::glyph::FOLDER),
                "Open",
                Kind::Subtle,
                *look,
                tint,
            );
        }
        for (i, (_, look)) in looks.iter().enumerate() {
            let x = area.x + 14.0 + 40.0 * i as f32;
            icon_button::draw_tinted(
                p,
                pal,
                icon_button::rect(x, y + 44.0),
                crate::glyph::SEARCH,
                *look,
                tint,
            );
        }
    }
}

/// A toast, a menu and a dialog card on a page, at the shadow scale `k`.
fn shadows(k: f32) -> impl Fn(&mut Painter, &Palette, Rect) {
    move |p, pal, area| {
        set_shadow_scale(k);
        p.text(
            Face::Ui,
            12.0,
            12.0,
            14.0,
            &format!("shadow scale {k}"),
            pal.muted,
            200.0,
        );
        let mut m = Menu::new(
            vec![
                Item::new(0, "Open"),
                Item::new(1, "Rename").sep(),
                Item::new(2, "Delete"),
            ],
            20.0,
            40.0,
            false,
        );
        m.hover = Some(1);
        m.draw_in(p, pal, area);
        let card = Rect::new(210.0, 40.0, 220.0, 150.0);
        let footer = overlay::draw_dialog_card(p, pal, card);
        p.text(
            Face::Semibold,
            14.0,
            card.x + 18.0,
            card.y + 28.0,
            "Delete file?",
            pal.text,
            180.0,
        );
        button::draw(
            p,
            pal,
            Rect::new(footer.right() - 90.0, footer.y + 16.0, 76.0, 32.0),
            "Delete",
            Kind::Primary,
            button::Look::default(),
        );
        Bubble::toast(p, "Moved to the bin", Rect::new(0.0, 0.0, area.w, area.h)).draw(p, pal);
        let tip = Bubble::tip(
            p,
            "Open",
            Rect::new(130.0, 160.0, 40.0, 24.0),
            area.w,
            area.h,
        );
        tip.draw(p, pal);
        set_shadow_scale(1.0);
    }
}

/// `cargo test -p mdshared-ui kfiles_sheets -- --ignored`.
#[test]
#[ignore = "writes kfiles-*.png for a person to look at"]
fn kfiles_sheets() {
    sheet("table-before", (560.0, 260.0), |p, pal, a| {
        files_table(p, pal, a, true)
    });
    sheet("table", (560.0, 260.0), |p, pal, a| {
        files_table(p, pal, a, false)
    });
    sheet("grid", (560.0, 130.0), files_grid);
    sheet("propgrid", (420.0, 230.0), prop_panel);
    sheet("buttons", (540.0, 220.0), subtle_buttons);
    sheet("shadow-100", (450.0, 300.0), shadows(1.0));
    sheet("shadow-050", (450.0, 300.0), shadows(0.5));
    sheet("shadow-000", (450.0, 300.0), shadows(0.0));
}

//! Tests of the rail's opt-ins ([`Look::icon_inset`], [`Look::pad_top`],
//! [`Look::translucent_hover`], [`Look::muted_floor`], [`Look::rule_inset`], [`Look::pill_h`],
//! [`Look::count_text`], [`Look::fold_icon`] and [`Look::tips_expanded`]). As in `rail_tests`,
//! none depends on a font's widths: they read fills and compare one drawing with another, and an
//! icon is compared with the same glyph drawn alone. The sheet is `cargo test -p mdshared-ui
//! rail_looks_sheet -- --ignored`.

use super::*;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const HOME: u32 = 1;
const PROGRAMS: u32 = 2;
const HISTORY: u32 = 3;
const SETTINGS: u32 = 4;
const HELP: u32 = 5;
const PLAIN: u32 = 6;

// ---- the drawing, the places and the tips as they were before the opt-ins, copied ----

fn old_draw(r: &Rail, p: &mut Painter, pal: &Palette, area: Rect, look: &Look) {
    if ![area.x, area.y, area.w, area.h]
        .into_iter()
        .all(f32::is_finite)
        || area.w <= 0.0
        || area.h <= 0.0
    {
        return;
    }
    let look = look.clean();
    match look.background {
        Background::Flat(c) => p.fill(area, c),
        Background::Wash { top, bottom } => p.gradient(area, 0.0, top, bottom, Along::Y, 1.0),
        Background::None => {}
    }
    let clip = p.clip(area);
    let (fill, ink) = tokens::selected(pal, look.high_contrast);
    let strong = fill != pal.on || ink != pal.text;
    // On an accent fill an accent-filled count would lose its pill, so it is drawn inverted.
    let inverted = Palette {
        field: ink,
        line: ink,
        text: fill,
        ..*pal
    };
    let labels = area.w > (look.wide + look.narrow) / 2.0;
    for (k, row) in old_layout(r, area, &look).into_iter().enumerate() {
        let Some(id) = r.id_at(k) else { break };
        let selected = r.selected == Some(id);
        let (face, colour) = if selected {
            (Face::Semibold, ink)
        } else if id == COLLAPSE && look.fold_muted {
            (Face::Ui, pal.muted)
        } else {
            (Face::Ui, pal.text)
        };
        if selected {
            p.rbox(row, look.radius, fill);
            // On an accent fill (a high-contrast palette) the rule is the ink, which the
            // accent would not show against, and it is set inside the row: at the edge
            // it would stand out of the fill against the window's own colour.
            let (x, c) = if strong {
                (row.x + look.radius.min(4.0), ink)
            } else {
                (row.x, pal.accent)
            };
            let rule = Rect::new(x, row.cy() - 8.0, look.rule, 16.0);
            p.rbox(rule, look.rule / 2.0, c);
        } else if r.pressed == Some(id) {
            p.rbox(row, look.radius, pal.press);
        } else if r.hovered == Some(id) {
            p.rbox(row, look.radius, pal.hover);
        }
        // The icon's centre is the same in both states: half the collapsed row's width.
        let cx = row.x + (look.narrow - 2.0 * look.pad).max(0.0) / 2.0;
        let glyph = match r.items.get(k) {
            Some(it) => it.glyph,
            None => glyph::SIDEBAR,
        };
        p.icon(glyph, look.icon, cx, row.cy(), colour);
        let badge = r.items.get(k).and_then(|it| it.badge);
        let invert = selected && strong && badge.is_some_and(|b| b.filled);
        let (bpal, bfilled) = if invert {
            (&inverted, false)
        } else {
            (pal, badge.is_some_and(|b| b.filled))
        };
        if labels {
            let x = cx + look.icon / 2.0 + 12.0;
            let mut right = row.right() - 10.0;
            if let Some(b) = badge {
                if b.filled || look.count_pill {
                    let size = BadgeSize::Normal;
                    let count = Pill::Count(b.count);
                    let w = badge_width_sized(p, count, size);
                    let pill =
                        Rect::new(right - w, row.cy() - size.height() / 2.0, w, size.height());
                    draw_badge_sized(p, bpal, pill, count, bfilled, size);
                    right = pill.x - 8.0;
                } else {
                    // The mockup's muted count: plain text whose right edge is on the
                    // row's padding, so counts of any width end on one line.
                    let text = mdshared_app::fmt::count(b.count);
                    let size = look.text - 1.5;
                    let w = p.measure(Face::Ui, size, &text);
                    let tone = if selected && strong { ink } else { pal.muted };
                    let edge = row.right() - 12.0;
                    p.text(Face::Ui, size, edge - w, row.cy(), &text, tone, w + 2.0);
                    right = edge - w - 8.0;
                }
            }
            if let Some(label) = r.label_of(id) {
                p.text(
                    face,
                    look.text,
                    x,
                    row.cy(),
                    label,
                    colour,
                    (right - x).max(0.0),
                );
            }
        } else if let Some(b) = badge.filter(|_| look.collapsed_badges) {
            let size = BadgeSize::Small;
            let count = Pill::Count(b.count);
            let icon = Rect::new(
                cx - look.icon / 2.0,
                row.cy() - look.icon / 2.0,
                look.icon,
                look.icon,
            );
            let w = badge_width_sized(p, count, size);
            draw_badge_sized(p, bpal, badge_corner(icon, w, size), count, bfilled, size);
        }
        if r.focused == Some(id) {
            draw_ring(p, pal, row, look.radius);
        }
    }
    p.restore(clip);
}

fn old_layout(r: &Rail, area: Rect, look: &Look) -> Vec<Rect> {
    let n = r.rows();
    if ![area.x, area.y, area.w, area.h]
        .into_iter()
        .all(f32::is_finite)
    {
        return vec![Rect::default(); n];
    }
    let look = look.clean();
    let head = r.items.iter().filter(|it| !it.foot).count();
    let w = (area.w - 2.0 * look.pad).max(0.0);
    let x = area.x + look.pad;
    let mut rects = vec![Rect::default(); n];
    let mut y = area.y + look.pad;
    for r in rects.iter_mut().take(head) {
        *r = Rect::new(x, y, w, look.row_h);
        y += look.row_h + look.gap;
    }
    // The foot's rows stack up from the bottom, the collapse row (shorter) lowest.
    let mut bottom = area.bottom() - look.pad;
    for k in (head..n).rev() {
        let h = if k >= r.items.len() {
            look.fold_h
        } else {
            look.row_h
        };
        rects[k] = Rect::new(x, bottom - h, w, h);
        bottom -= h + look.gap;
    }
    rects
}

fn old_tip(r: &Rail, area: Rect, look: &Look, id: u32) -> Option<Tip> {
    if !r.collapsed {
        return None;
    }
    let k = r.index_of(id)?;
    let row = old_layout(r, area, look)[k];
    let shortcut = r
        .items
        .get(k)
        .map_or_else(String::new, |it| it.shortcut.clone());
    // A collapsed row draws no count by default, so the tip says it: "Programs, 27".
    let label = match r.items.get(k).and_then(|it| it.badge) {
        Some(b) => format!("{}, {}", r.label_of(id)?, mdshared_app::fmt::count(b.count)),
        None => r.label_of(id)?.to_owned(),
    };
    Some(Tip {
        id,
        label,
        shortcut,
        anchor: Rect::new(row.x, row.y, (area.right() - row.x).max(row.w), row.h),
    })
}

fn palettes() -> [(&'static str, Palette); 4] {
    [
        ("light", LIGHT),
        ("dark", DARK),
        ("hc-light", HIGH_CONTRAST_LIGHT),
        ("hc-dark", HIGH_CONTRAST_DARK),
    ]
}

fn sample() -> Rail {
    Rail::new(vec![
        Item::new(HOME, glyph::FOLDER, "Home").shortcut("Ctrl+1"),
        Item::new(PROGRAMS, glyph::DOC, "Programs")
            .badge(Badge::muted(27))
            .shortcut("Ctrl+2"),
        Item::new(HISTORY, glyph::RECENT, "History").badge(Badge::accent(3)),
        Item::new(PLAIN, glyph::INFO, "").shortcut("Ctrl+9"),
        Item::new(HELP, glyph::INFO, "Help").at_foot(),
        Item::new(SETTINGS, glyph::SYSTEM, "Settings").at_foot(),
    ])
    .collapse_row("Collapse", "Expand")
}

fn area(w: f32) -> Rect {
    Rect::new(0.0, 0.0, w, 400.0)
}

fn px(b: &Bitmap, x: f32, y: f32) -> [u8; 3] {
    let i = ((y as u32 * b.width + x as u32) * 4) as usize;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

fn render(
    pal: &Palette,
    a: Rect,
    scale: f32,
    draw: impl FnOnce(&mut Painter, &Palette, Rect),
) -> Bitmap {
    let mut bmp = Bitmap::new((a.w * scale) as u32, (a.h * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.fill(a, pal.pane);
    draw(&mut p, pal, a);
    bmp
}

fn drawn(r: &Rail, pal: &Palette, a: Rect, look: &Look, scale: f32) -> Bitmap {
    render(pal, a, scale, |p, pal, a| r.draw(p, pal, a, look))
}

fn same(a: &Bitmap, b: &Bitmap) -> bool {
    a.width == b.width && a.height == b.height && a.pixels == b.pixels
}

/// How far two colours are apart in their worst channel.
fn off(a: [u8; 3], b: [u8; 3]) -> u8 {
    (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap()
}

fn row_of(r: &Rail, a: Rect, look: &Look, id: u32) -> Rect {
    r.layout(a, look)[r.index_of(id).unwrap()]
}

/// The rail in one of four states that between them show every kind of row: one selected, and
/// then nothing else, one hovered, one held with the keyboard elsewhere, or the selected row
/// hovered with the keyboard on the collapse row.
fn states(r: &mut Rail, a: Rect, look: &Look, which: usize) {
    r.set_selected(PROGRAMS);
    let at = |r: &Rail, id: u32| row_of(r, a, look, id);
    match which {
        0 => {}
        1 => {
            let row = at(r, HISTORY);
            r.hover(a, look, row.cx(), row.cy());
        }
        2 => {
            let row = at(r, HOME);
            r.press(a, look, row.cx(), row.cy());
            r.hover(a, look, row.cx(), row.cy());
            r.focus(Some(SETTINGS));
        }
        _ => {
            let row = at(r, PROGRAMS);
            r.hover(a, look, row.cx(), row.cy());
            r.focus(Some(COLLAPSE));
        }
    }
}

/// Purge's values: the mockup's rail (rev 4, `.rail`) with 16 px icons and 13.5 px labels.
fn purge(hc: bool) -> Look {
    Look {
        icon: 16.0,
        text: 13.5,
        high_contrast: hc,
        ..Look::default()
    }
    .with_icon_inset(12.0)
    .with_pad_top(4.0)
    .with_translucent_hover()
    .with_muted_floor(4.5)
    .with_rule_inset(9.0)
    .with_pill_h(16.0)
    .with_count_text(11.5)
    .with_fold_icon(15.0)
    .with_tips_expanded()
}

// ---- nothing changes without the opt-ins ----

#[test]
fn the_default_look_has_every_opt_in_off() {
    let d = Look::default();
    assert_eq!(d.icon_inset, None);
    assert_eq!(d.pad_top, None);
    assert!(!d.translucent_hover);
    assert_eq!(d.muted_floor, None);
    assert_eq!(d.rule_inset, None);
    assert_eq!(d.pill_h, None);
    assert_eq!(d.count_text, None);
    assert_eq!(d.fold_icon, None);
    assert!(!d.tips_expanded);
}

#[test]
fn the_builders_turn_one_opt_in_on_each() {
    let l = purge(false);
    assert_eq!(l.icon_inset, Some(12.0));
    assert_eq!(l.pad_top, Some(4.0));
    assert!(l.translucent_hover);
    assert_eq!(l.muted_floor, Some(4.5));
    assert_eq!(l.rule_inset, Some(9.0));
    assert_eq!(l.pill_h, Some(16.0));
    assert_eq!(l.count_text, Some(11.5));
    assert_eq!(l.fold_icon, Some(15.0));
    assert!(l.tips_expanded);
    assert_eq!(l.clean(), l, "all of them are usable numbers");
}

#[test]
fn without_the_opt_ins_the_rail_draws_pixel_for_pixel_as_it_did() {
    let mut compared = 0;
    for (name, pal) in palettes() {
        let backgrounds = [
            Background::None,
            Background::Flat(pal.bar),
            Background::Wash {
                top: pal.title,
                bottom: pal.page,
            },
        ];
        for scale in [1.0, 1.5] {
            for collapsed in [false, true] {
                for background in backgrounds {
                    for hc in [false, true] {
                        for which in 0..4 {
                            let l = Look {
                                background,
                                high_contrast: hc,
                                icon: 16.0,
                                text: 13.5,
                                ..Look::default()
                            };
                            let mut r = sample();
                            r.set_collapsed(collapsed);
                            let a = area(r.rest_width(&l));
                            states(&mut r, a, &l, which);
                            let new = drawn(&r, &pal, a, &l, scale);
                            let was =
                                render(&pal, a, scale, |p, pal, a| old_draw(&r, p, pal, a, &l));
                            assert!(
                                same(&new, &was),
                                "{name} x{scale} collapsed={collapsed} {background:?} hc={hc} state {which}"
                            );
                            compared += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(compared, 4 * 2 * 2 * 3 * 2 * 4);
}

#[test]
fn without_the_opt_ins_the_places_and_the_tips_are_what_they_were() {
    for collapsed in [false, true] {
        let mut r = sample();
        r.set_collapsed(collapsed);
        let l = Look::default();
        for a in [
            area(200.0),
            area(64.0),
            Rect::new(10.0, 20.0, 130.0, 90.0),
            Rect::new(0.0, 0.0, 0.0, 0.0),
            Rect::new(f32::NAN, 0.0, 200.0, 400.0),
        ] {
            let was = old_layout(&r, a, &l);
            let now = r.layout(a, &l);
            assert_eq!(now.len(), was.len());
            for (n, w) in now.iter().zip(&was) {
                let eq = |x: f32, y: f32| x == y || (x.is_nan() && y.is_nan());
                assert!(
                    eq(n.x, w.x) && eq(n.y, w.y) && eq(n.w, w.w) && eq(n.h, w.h),
                    "{n:?} {w:?}"
                );
            }
            for id in [HOME, PROGRAMS, HISTORY, PLAIN, HELP, SETTINGS, COLLAPSE, 77] {
                match (r.tip(a, &l, id), old_tip(&r, a, &l, id)) {
                    (None, None) => {}
                    (Some(n), Some(w)) => {
                        assert_eq!((&n.label, &n.shortcut, n.id), (&w.label, &w.shortcut, w.id));
                        let (x, y) = (n.anchor, w.anchor);
                        let eq = |x: f32, y: f32| x == y || (x.is_nan() && y.is_nan());
                        assert!(
                            eq(x.x, y.x) && eq(x.y, y.y) && eq(x.w, y.w) && eq(x.h, y.h),
                            "{x:?} {y:?}"
                        );
                    }
                    other => panic!("{other:?}"),
                }
            }
        }
    }
}

#[test]
fn turning_on_the_expanded_tips_changes_no_drawing_and_no_collapsed_tip() {
    for (name, pal) in palettes() {
        for collapsed in [false, true] {
            let mut r = sample();
            r.set_collapsed(collapsed);
            let (plain, tips) = (Look::default(), Look::default().with_tips_expanded());
            let a = area(r.rest_width(&plain));
            states(&mut r, a, &plain, 1);
            assert!(same(
                &drawn(&r, &pal, a, &plain, 1.0),
                &drawn(&r, &pal, a, &tips, 1.0)
            ));
            if collapsed {
                for id in [HOME, PROGRAMS, HISTORY, PLAIN, COLLAPSE] {
                    assert_eq!(r.tip(a, &plain, id), r.tip(a, &tips, id), "{name}");
                }
            }
        }
    }
}

// ---- the leading inset of the icon ----

/// Whether the square around (`cx`, `cy`) is the same in `got` and in a bitmap that holds only
/// the glyph drawn there in `ink`.
#[allow(clippy::too_many_arguments)] // a bitmap, a glyph, its place and its colour
fn icon_is_at(
    got: &Bitmap,
    pal: &Palette,
    scale: f32,
    g: &str,
    size: f32,
    (cx, cy): (f32, f32),
    ink: Rgb,
) -> bool {
    let a = Rect::new(
        0.0,
        0.0,
        got.width as f32 / scale,
        got.height as f32 / scale,
    );
    let alone = render(pal, a, scale, |p, _, _| p.icon(g, size, cx, cy, ink));
    let (x0, x1) = (
        ((cx - size / 2.0 - 1.0) * scale) as u32,
        ((cx + size / 2.0 + 1.0) * scale) as u32,
    );
    let (y0, y1) = (
        ((cy - size / 2.0 - 1.0) * scale) as u32,
        ((cy + size / 2.0 + 1.0) * scale) as u32,
    );
    (y0..y1).all(|y| {
        (x0..x1).all(|x| {
            let i = ((y * got.width + x) * 4) as usize;
            got.pixels[i..i + 3] == alone.pixels[i..i + 3]
        })
    })
}

#[test]
fn the_icon_inset_puts_an_expanded_icon_that_far_in_and_the_label_12_after_it() {
    let pal = LIGHT;
    for scale in [1.0, 1.5] {
        let r = sample();
        let a = area(200.0);
        let (d, l) = (Look::default(), Look::default().with_icon_inset(12.0));
        let row = row_of(&r, a, &l, HOME);
        let (with, without) = (drawn(&r, &pal, a, &l, scale), drawn(&r, &pal, a, &d, scale));
        let at = |x: f32| (x, row.cy());
        let folder =
            |b: &Bitmap, x: f32| icon_is_at(b, &pal, scale, glyph::FOLDER, 14.0, at(x), pal.text);
        assert!(folder(&with, row.x + 12.0 + 7.0), "x{scale}");
        assert!(!folder(&with, row.x + 24.0));
        // Without it the centre is the collapsed row's: 24 in.
        assert!(folder(&without, row.x + 24.0));
        // The label moved with the icon: 24 + 7 + 12 against 12 + 14 + 12, 5 earlier.
        let first_ink = |b: &Bitmap, from: f32| {
            let x0 = ((row.x + from) * scale) as u32;
            let x1 = ((row.right() - 4.0) * scale) as u32;
            let (y0, y1) = (
                ((row.y + 4.0) * scale) as u32,
                ((row.bottom() - 4.0) * scale) as u32,
            );
            let pane = [pal.pane[2], pal.pane[1], pal.pane[0]];
            (x0..x1)
                .find(|&x| {
                    (y0..y1).any(|y| b.pixels[((y * b.width + x) * 4) as usize..][..3] != pane)
                })
                .unwrap()
        };
        // (after the icon: it ends 26 in with the inset and 31 in without)
        let (a1, a0) = (first_ink(&with, 28.0), first_ink(&without, 33.0));
        assert!(a1 + (4.0 * scale) as u32 <= a0, "{a1} {a0}");
    }
}

#[test]
fn a_collapsed_rail_and_one_below_half_way_ignore_the_icon_inset() {
    for (name, p) in palettes() {
        for w in [64.0, 70.0, 132.0] {
            let mut r = sample();
            r.set_collapsed(w < 100.0);
            r.set_selected(PROGRAMS);
            let a = area(w);
            let (d, l) = (Look::default(), Look::default().with_icon_inset(12.0));
            assert!(
                same(&drawn(&r, &p, a, &d, 1.0), &drawn(&r, &p, a, &l, 1.0)),
                "{name} {w}"
            );
        }
    }
}

#[test]
fn the_collapse_glyph_has_its_own_size_and_its_label_follows_it() {
    let pal = LIGHT;
    for scale in [1.0, 1.5] {
        let r = sample();
        let a = area(200.0);
        let l = Look::default().with_icon_inset(12.0).with_fold_icon(15.0);
        let row = row_of(&r, a, &l, COLLAPSE);
        let got = drawn(&r, &pal, a, &l, scale);
        assert!(icon_is_at(
            &got,
            &pal,
            scale,
            glyph::SIDEBAR,
            15.0,
            (row.x + 12.0 + 7.5, row.cy()),
            pal.muted
        ));
        // Another size is another drawing.
        let other = Look::default().with_icon_inset(12.0).with_fold_icon(10.0);
        assert!(!same(&got, &drawn(&r, &pal, a, &other, scale)));
        // Without it the collapse glyph is the rows' icon size.
        let plain = drawn(&r, &pal, a, &Look::default(), scale);
        assert!(icon_is_at(
            &plain,
            &pal,
            scale,
            glyph::SIDEBAR,
            14.0,
            (row.x + 24.0, row.cy()),
            pal.muted
        ));
    }
}

// ---- the top pad ----

#[test]
fn the_top_pad_moves_the_head_rows_up_and_leaves_the_sides_and_the_foot() {
    let r = sample();
    let a = area(200.0);
    let (d, l) = (Look::default(), Look::default().with_pad_top(4.0));
    let (was, now) = (r.layout(a, &d), r.layout(a, &l));
    let head = r.items().iter().filter(|it| !it.foot).count();
    for k in 0..r.rows() {
        assert_eq!(
            (now[k].x, now[k].w, now[k].h),
            (was[k].x, was[k].w, was[k].h)
        );
        if k < head {
            assert_eq!(now[k].y, was[k].y - 4.0, "head row {k}");
        } else {
            assert_eq!(now[k].y, was[k].y, "foot row {k}");
        }
    }
    assert_eq!(now[0].y, 4.0);
    // Hits follow: a point in the strip the first row gained is on it.
    assert_eq!(r.hit(a, &l, 100.0, 5.0), Some(HOME));
    assert_eq!(r.hit(a, &d, 100.0, 5.0), None);
    // Zero is a pad of none; nonsense is the pad.
    assert_eq!(r.layout(a, &Look::default().with_pad_top(0.0))[0].y, 0.0);
    for bad in [f32::NAN, f32::INFINITY, -3.0] {
        assert_eq!(r.layout(a, &Look::default().with_pad_top(bad)), was);
    }
}

// ---- the translucent hover ----

#[test]
fn a_translucent_hover_is_the_text_colour_laid_over_what_is_beneath() {
    for pal in [LIGHT, DARK] {
        for background in [
            Background::None,
            Background::Flat(pal.bar),
            Background::Wash {
                top: pal.title,
                bottom: pal.page,
            },
        ] {
            let l = Look {
                background,
                ..Look::default()
            }
            .with_translucent_hover();
            let a = area(200.0);
            let mut r = sample();
            r.set_selected(PROGRAMS);
            let row = row_of(&r, a, &l, HOME);
            let at = (row.right() - 4.0, row.cy());
            let ground = px(&drawn(&r, &pal, a, &l, 1.0), at.0, at.1);
            for (held, share) in [(false, 0.06), (true, 0.10)] {
                let mut r = sample();
                r.set_selected(PROGRAMS);
                r.hover(a, &l, row.cx(), row.cy());
                if held {
                    r.press(a, &l, row.cx(), row.cy());
                }
                let got = px(&drawn(&r, &pal, a, &l, 1.0), at.0, at.1);
                let want = mix(ground, pal.text, share);
                assert!(
                    off(got, want) <= 1,
                    "{background:?} held={held}: {got:?} {want:?}"
                );
                assert_ne!(got, ground);
                // It is not the palette's opaque fill, which is what it was without the opt-in.
                let opaque = Look {
                    translucent_hover: false,
                    ..l
                };
                let o = px(&drawn(&r, &pal, a, &opaque, 1.0), at.0, at.1);
                assert_eq!(o, if held { pal.press } else { pal.hover });
            }
        }
    }
}

#[test]
fn over_a_wash_a_translucent_hover_follows_the_wash_down_the_row() {
    let pal = DARK;
    let l = Look {
        background: Background::Wash {
            top: [0x80, 0x30, 0x30],
            bottom: [0x10, 0x10, 0x60],
        },
        ..Look::default()
    }
    .with_translucent_hover();
    let a = area(200.0);
    let mut r = sample();
    let row = row_of(&r, a, &l, HOME);
    let rest = drawn(&r, &pal, a, &l, 1.0);
    r.hover(a, &l, row.cx(), row.cy());
    let hot = drawn(&r, &pal, a, &l, 1.0);
    for y in [row.y + 2.0, row.cy(), row.bottom() - 3.0] {
        let x = row.right() - 4.0;
        let want = mix(px(&rest, x, y), pal.text, 0.06);
        assert!(off(px(&hot, x, y), want) <= 1, "y {y}");
    }
}

#[test]
fn under_a_contrast_palette_a_translucent_hover_is_an_outline_in_the_accent_and_no_fill() {
    let cases = [
        ("hc-light", HIGH_CONTRAST_LIGHT, false),
        ("hc-dark", HIGH_CONTRAST_DARK, false),
        ("system flag on light", LIGHT, true),
    ];
    for (name, pal, flag) in cases {
        let l = Look {
            high_contrast: flag,
            ..Look::default()
        }
        .with_translucent_hover();
        let a = area(200.0);
        let mut r = sample();
        let row = row_of(&r, a, &l, HOME);
        let rest = drawn(&r, &pal, a, &l, 1.0);
        r.hover(a, &l, row.cx(), row.cy());
        let hot = drawn(&r, &pal, a, &l, 1.0);
        let inside = (row.right() - 6.0, row.cy());
        assert_eq!(
            px(&hot, inside.0, inside.1),
            px(&rest, inside.0, inside.1),
            "{name}: no fill"
        );
        let edge = px(&hot, row.cx(), row.y);
        assert!(off(edge, pal.accent) <= 2, "{name}: top edge {edge:?}");
        let side = px(&hot, row.x, row.cy());
        assert!(off(side, pal.accent) <= 2, "{name}: side {side:?}");
        // Held is the same outline.
        r.press(a, &l, row.cx(), row.cy());
        assert!(same(&drawn(&r, &pal, a, &l, 1.0), &hot), "{name}");
        // Without the opt-in the existing behaviour: the palette's opaque fill.
        let was = Look {
            translucent_hover: false,
            ..l
        };
        assert_eq!(
            px(&drawn(&r, &pal, a, &was, 1.0), inside.0, inside.1),
            pal.press,
            "{name}"
        );
    }
}

#[test]
fn a_selected_row_keeps_its_own_fill_under_a_translucent_hover() {
    for (_, pal) in palettes() {
        let l = Look::default().with_translucent_hover();
        let a = area(200.0);
        let mut r = sample();
        r.set_selected(PROGRAMS);
        let rest = drawn(&r, &pal, a, &l, 1.0);
        let row = row_of(&r, a, &l, PROGRAMS);
        r.hover(a, &l, row.cx(), row.cy());
        assert!(same(&rest, &drawn(&r, &pal, a, &l, 1.0)));
    }
}

// ---- the contrast floor ----

/// A palette whose muted ink is too faint on its own rail.
fn faint(base: Palette) -> Palette {
    Palette {
        muted: mix(base.title, base.text, 0.30),
        ..base
    }
}

#[test]
fn lifted_text_reads_at_the_floor_only_as_far_as_it_needs_and_is_left_when_it_reads() {
    for (name, base) in palettes() {
        for pal in [base, faint(base)] {
            let grounds = [
                pal.title, pal.pane, pal.page, pal.hover, pal.press, pal.on, pal.bar,
            ];
            for g in grounds {
                for floor in [3.0, 4.5, 7.0] {
                    let c = lifted(pal.muted, pal.text, [g, g], Some(floor));
                    if contrast(pal.muted, g) >= floor {
                        assert_eq!(c, pal.muted, "{name}: it already reads");
                    } else if contrast(pal.text, g) >= floor {
                        assert!(contrast(c, g) >= floor, "{name}: {floor}");
                        // One step less would not have read.
                        let step = (0..=20)
                            .position(|i| mix(pal.muted, pal.text, i as f32 / 20.0) == c)
                            .unwrap();
                        assert!(step > 0);
                        let less = mix(pal.muted, pal.text, (step - 1) as f32 / 20.0);
                        assert!(contrast(less, g) < floor);
                    } else {
                        assert_eq!(c, pal.text, "{name}: the text is as far as it goes");
                    }
                }
                assert_eq!(lifted(pal.muted, pal.text, [g, g], None), pal.muted);
            }
        }
    }
}

#[test]
fn the_grounds_of_a_row_are_what_is_painted_behind_it() {
    let pal = DARK;
    let a = area(200.0);
    for background in [
        Background::None,
        Background::Flat(pal.bar),
        Background::Wash {
            top: [0x90, 0x20, 0x20],
            bottom: [0x10, 0x20, 0x90],
        },
    ] {
        for translucent in [false, true] {
            let l = Look {
                background,
                translucent_hover: translucent,
                ..Look::default()
            };
            let (fill, _) = tokens::selected(&pal, false);
            let row = row_of(&sample(), a, &l, HOME);
            for (hot, selected) in [
                (None, false),
                (Some(false), false),
                (Some(true), false),
                (None, true),
            ] {
                let want = row_grounds(&pal, &l, a, row, fill, selected, hot, false);
                // Paint the row's state and read the pixels near its top and bottom edges,
                // where the ground is what the text there lies on (away from the text).
                let mut r = sample();
                if selected {
                    r.set_selected(HOME);
                }
                match hot {
                    Some(false) => {
                        r.hover(a, &l, row.cx(), row.cy());
                    }
                    Some(true) => {
                        r.press(a, &l, row.cx(), row.cy());
                    }
                    None => {}
                }
                let got = render(&pal, a, 1.0, |p, pal, a| {
                    p.fill(a, pal.title);
                    r.draw(p, pal, a, &l);
                });
                for (g, y) in want.iter().zip([row.y + 1.0, row.bottom() - 2.0]) {
                    let have = px(&got, row.right() - 4.0, y);
                    assert!(
                        off(have, *g) <= 4,
                        "{background:?} t={translucent} hot={hot:?} sel={selected}: {have:?} {g:?}"
                    );
                }
            }
        }
    }
}

/// The most that any pixel of `rc` stands out from `ground`.
fn best(b: &Bitmap, rc: Rect, ground: Rgb) -> f32 {
    let mut best: f32 = 1.0;
    for y in rc.y as u32..rc.bottom() as u32 {
        for x in rc.x as u32..rc.right() as u32 {
            best = best.max(contrast(px(b, x as f32, y as f32), ground));
        }
    }
    best
}

#[test]
fn faint_muted_text_is_drawn_lifted_with_the_floor_and_as_it_was_without() {
    let pal = faint(DARK);
    let a = area(200.0);
    let plain = Look {
        background: Background::Wash {
            top: pal.title,
            bottom: pal.page,
        },
        ..Look::default()
    };
    let floor = plain.with_muted_floor(4.5);
    let mut r = sample();
    r.set_selected(HOME);
    let prog = row_of(&r, a, &plain, PROGRAMS);
    let fold = row_of(&r, a, &plain, COLLAPSE);
    let (without, with) = (
        drawn(&r, &pal, a, &plain, 1.0),
        drawn(&r, &pal, a, &floor, 1.0),
    );
    for (name, rc) in [
        (
            "count",
            Rect::new(prog.right() - 40.0, prog.y + 8.0, 28.0, prog.h - 16.0),
        ),
        (
            "fold label",
            Rect::new(fold.x + 40.0, fold.y + 6.0, 60.0, fold.h - 12.0),
        ),
    ] {
        let ground = px(&without, rc.x + rc.w - 1.0, rc.y);
        let (was, now) = (best(&without, rc, ground), best(&with, rc, ground));
        assert!(now > was + 0.5, "{name}: {was:.2} then {now:.2}");
    }
    // A floor the muted ink already meets draws what there was.
    let reads = Look::default().with_muted_floor(1.1);
    assert!(same(
        &drawn(&r, &DARK, a, &Look::default(), 1.0),
        &drawn(&r, &DARK, a, &reads, 1.0)
    ));
}

#[test]
fn the_floor_holds_in_every_palette_over_the_wash_and_on_every_row_state() {
    for (name, base) in palettes() {
        for pal in [base, faint(base)] {
            let wash = Background::Wash {
                top: mix(pal.title, pal.accent, 0.22),
                bottom: pal.title,
            };
            for translucent in [false, true] {
                let l = Look {
                    background: wash,
                    translucent_hover: translucent,
                    ..Look::default()
                };
                let a = area(200.0);
                let r = sample();
                let (fill, _) = tokens::selected(&pal, false);
                let strong = fill != pal.on;
                for (k, row) in r.layout(a, &l).into_iter().enumerate() {
                    for (hot, sel) in [
                        (None, false),
                        (Some(false), false),
                        (Some(true), false),
                        (None, true),
                    ] {
                        let gs = row_grounds(&pal, &l, a, row, fill, sel, hot, strong);
                        let c = lifted(pal.muted, pal.text, gs, Some(4.5));
                        for g in gs {
                            // Unless even the body text does not reach it.
                            assert!(
                                contrast(c, g) >= 4.5 || contrast(pal.text, g) < 4.5,
                                "{name} row {k} hot {hot:?} sel {sel}: {:.2}",
                                contrast(c, g)
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn an_unusable_floor_leaves_the_muted_ink_alone() {
    let pal = faint(DARK);
    let a = area(200.0);
    let mut r = sample();
    r.set_selected(HOME);
    let was = drawn(&r, &pal, a, &Look::default(), 1.0);
    for bad in [f32::NAN, f32::NEG_INFINITY, 0.0, -4.5] {
        let got = drawn(&r, &pal, a, &Look::default().with_muted_floor(bad), 1.0);
        assert!(same(&got, &was), "{bad}");
    }
}

// ---- the rule, the pill and the count ----

#[test]
fn the_rules_inset_sets_how_far_it_stops_short_of_the_rows_ends() {
    let pal = LIGHT;
    let a = area(200.0);
    let mut r = sample();
    r.set_selected(HOME);
    let row = row_of(&r, a, &Look::default(), HOME);
    // The rule is 3 wide at the row's edge: its middle column is 1 in, and the pixels of it
    // that are exactly the accent (its rounded ends are not) run from `top` to `bottom`.
    let col = |l: &Look| {
        let b = drawn(&r, &pal, a, l, 1.0);
        let ys: Vec<u32> = (row.y as u32..row.bottom() as u32)
            .filter(|&y| px(&b, row.x + 1.0, y as f32) == pal.accent)
            .collect();
        Some((*ys.first()?, *ys.last()?))
    };
    // The rounded ends take the same share of both, so compare with the 16 high default.
    let (t0, b0) = col(&Look::default()).unwrap();
    assert!(
        b0 - t0 >= 12 && b0 - t0 <= 15,
        "16 high with its ends: {t0} {b0}"
    );
    let end = t0 as f32 - (row.cy() - 8.0);
    assert_eq!(b0 as f32, row.cy() + 8.0 - 1.0 - end, "centred");
    for (inset, high) in [(9.0, 18.0), (4.0, 28.0), (10.0, 16.0)] {
        let (t, b) = col(&Look::default().with_rule_inset(inset)).unwrap();
        assert_eq!(t as f32, row.y + inset + end, "inset {inset}");
        assert_eq!((b - t + 1) as f32 + 2.0 * end, high, "inset {inset}");
    }
    // No room: no rule, and no panic.
    assert_eq!(col(&Look::default().with_rule_inset(100.0)), None);
    assert_eq!(
        col(&Look::default().with_rule_inset(f32::NAN)),
        col(&Look::default())
    );
}

/// The top row, the bottom row and the right-most column, among the pixels right of the label
/// that are not the pane, of a row with nothing else there than its accent pill.
fn pill_box(b: &Bitmap, row: Rect, pal: &Palette) -> (u32, u32, u32) {
    let (x0, x1) = ((row.right() - 70.0) as u32, (row.right() - 6.0) as u32);
    let (mut top, mut bottom, mut right) = (u32::MAX, 0, 0);
    for y in row.y as u32..row.bottom() as u32 {
        for x in x0..x1 {
            if px(b, x as f32, y as f32) != pal.pane {
                top = top.min(y);
                bottom = bottom.max(y);
                right = right.max(x);
            }
        }
    }
    (top, bottom, right)
}

#[test]
fn the_pill_is_as_high_as_asked_round_and_12_in_from_the_edge() {
    let pal = LIGHT;
    let a = area(200.0);
    let r = sample();
    let row = row_of(&r, a, &Look::default(), HISTORY);
    let (t, b, right) = pill_box(&drawn(&r, &pal, a, &Look::default(), 1.0), row, &pal);
    assert_eq!(
        b - t + 1,
        BadgeSize::Normal.height() as u32,
        "the toolkit's badge by default"
    );
    assert_eq!(right as f32, row.right() - 11.0, "10 in by default");
    for h in [16.0, 20.0] {
        let l = Look::default().with_pill_h(h);
        let (t, b, right) = pill_box(&drawn(&r, &pal, a, &l, 1.0), row, &pal);
        assert_eq!(b - t + 1, h as u32, "h {h}");
        assert_eq!(
            right as f32,
            row.right() - 13.0,
            "12 in; the round end's last column"
        );
    }
    // Its fill is the accent, along the top.
    let got = drawn(&r, &pal, a, &Look::default().with_pill_h(16.0), 1.0);
    let (t, _, _) = pill_box(&got, row, &pal);
    let along = (row.right() as u32 - 40..row.right() as u32 - 14)
        .filter(|&x| px(&got, x as f32, (t + 1) as f32) == pal.accent)
        .count();
    assert!(along > 0, "accent fill");
}

#[test]
fn a_pill_on_an_accent_row_is_still_drawn_inverted_so_it_shows() {
    let pal = HIGH_CONTRAST_DARK;
    let a = area(200.0);
    let mut r = sample();
    r.set_selected(HISTORY);
    let l = Look::default().with_pill_h(16.0);
    let row = row_of(&r, a, &l, HISTORY);
    let (fill, ink) = tokens::selected(&pal, false);
    let got = drawn(&r, &pal, a, &l, 1.0);
    let (t, b, _) = pill_box(&got, row, &Palette { pane: fill, ..pal });
    assert_eq!(b - t + 1, 16);
    let edge = (row.right() as u32 - 40..row.right() as u32 - 14)
        .filter(|&x| px(&got, x as f32, t as f32) == ink)
        .count();
    assert!(
        edge > 0,
        "the pill's edge is the ink, not the fill it stands on"
    );
}

#[test]
fn the_count_text_size_changes_a_muted_count_but_not_where_it_ends() {
    let pal = LIGHT;
    let a = area(200.0);
    let r = sample();
    let row = row_of(&r, a, &Look::default(), PROGRAMS);
    let ink = |l: &Look| {
        let b = drawn(&r, &pal, a, l, 1.0);
        let (mut lo, mut hi) = (u32::MAX, 0);
        for x in (row.right() - 40.0) as u32..row.right() as u32 {
            for y in (row.y + 4.0) as u32..(row.bottom() - 4.0) as u32 {
                if px(&b, x as f32, y as f32) != pal.pane {
                    lo = lo.min(x);
                    hi = hi.max(x);
                }
            }
        }
        (lo, hi)
    };
    let (dl, dr) = ink(&Look::default());
    let (bl, br) = ink(&Look::default().with_count_text(20.0));
    assert!(br - bl > dr - dl, "a larger count is wider");
    assert!(
        br.abs_diff(dr) <= 3,
        "the right edge is 12 in either way: {br} {dr}"
    );
    let (sl, sr) = ink(&Look::default().with_count_text(6.0));
    assert!(sr - sl < dr - dl);
}

// ---- the tip on a labelled row ----

#[test]
fn an_expanded_rail_gives_no_tip_unless_asked() {
    let r = sample();
    let a = area(200.0);
    for id in [HOME, PROGRAMS, HISTORY, PLAIN, COLLAPSE] {
        assert_eq!(r.tip(a, &Look::default(), id), None);
    }
}

#[test]
fn an_expanded_tip_is_the_label_and_the_shortcut_anchored_on_the_row() {
    let r = sample();
    let a = area(200.0);
    let l = Look::default().with_tips_expanded();
    let tip = r.tip(a, &l, HOME).unwrap();
    assert_eq!(
        (tip.id, tip.label.as_str(), tip.shortcut.as_str()),
        (HOME, "Home", "Ctrl+1")
    );
    // A count is on the row, so the tip does not repeat it.
    let tip = r.tip(a, &l, PROGRAMS).unwrap();
    assert_eq!(
        (tip.label.as_str(), tip.shortcut.as_str()),
        ("Programs", "Ctrl+2")
    );
    // A row with no shortcut has the label alone.
    assert_eq!(r.tip(a, &l, HISTORY).unwrap().shortcut, "");
    // The anchor is the row stretched to the rail's right edge, as a collapsed row's is.
    let row = row_of(&r, a, &l, PROGRAMS);
    assert_eq!(
        tip.anchor,
        Rect::new(row.x, row.y, a.right() - row.x, row.h)
    );
}

#[test]
fn an_expanded_tip_is_placed_right_of_the_rail_and_follows_hover_then_the_keyboard() {
    let mut r = sample();
    let a = area(200.0);
    let l = Look::default().with_tips_expanded();
    assert_eq!(
        r.tip_shown(a, &l),
        None,
        "nothing under the pointer or on the keyboard"
    );
    r.focus(Some(PROGRAMS));
    assert_eq!(r.tip_shown(a, &l).unwrap().id, PROGRAMS);
    let home = row_of(&r, a, &l, HOME);
    r.hover(a, &l, home.cx(), home.cy());
    let tip = r.tip_shown(a, &l).unwrap();
    assert_eq!(tip.id, HOME, "hover wins");
    let mut bmp = Bitmap::new(500, 400);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let rc = tip.place(&mut p, 500.0, 400.0).rect();
    assert!(rc.x >= a.right(), "clear of the rail: {rc:?}");
    assert!(
        rc.w > 0.0 && rc.cy() >= home.y && rc.cy() <= home.bottom(),
        "level with the row"
    );
    // The pointer leaves; the keyboard's row speaks.
    r.leave();
    assert_eq!(r.tip_shown(a, &l).unwrap().id, PROGRAMS);
    // The same rail collapsed gives the collapsed tip, count and all.
    r.set_collapsed(true);
    assert_eq!(r.tip_shown(area(64.0), &l).unwrap().label, "Programs, 27");
}

#[test]
fn an_expanded_tip_is_only_for_a_labelled_row() {
    let r = sample();
    let a = area(200.0);
    let l = Look::default().with_tips_expanded();
    assert_eq!(r.tip(a, &l, PLAIN), None, "an item with no label");
    assert_eq!(
        r.tip(a, &l, COLLAPSE),
        None,
        "the collapse row's words are on it"
    );
    assert_eq!(r.tip(a, &l, 99), None, "no such row");
    let blank = Rail::new(vec![Item::new(1, glyph::FOLDER, "  ").shortcut("Ctrl+1")]);
    assert_eq!(blank.tip(a, &l, 1), None, "a label of spaces");
    let empty = Rail::new(vec![]);
    assert_eq!(empty.tip(a, &l, COLLAPSE), None);
    assert_eq!(empty.tip_shown(a, &l), None);
}

#[test]
fn an_expanded_tip_survives_nonsense_areas() {
    let r = sample();
    let mut bmp = Bitmap::new(100, 100);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    for a in [
        Rect::new(f32::NAN, 0.0, 200.0, 400.0),
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(0.0, 0.0, -5.0, f32::INFINITY),
    ] {
        if let Some(t) = r.tip(a, &Look::default().with_tips_expanded(), HOME) {
            let _ = t.place(&mut p, 100.0, 100.0);
        }
    }
}

// ---- nonsense ----

#[test]
fn unusable_numbers_in_every_opt_in_draw_as_the_defaults_do() {
    let pal = LIGHT;
    let a = area(200.0);
    let mut r = sample();
    r.set_selected(HISTORY);
    let was = drawn(&r, &pal, a, &Look::default(), 1.0);
    let rows = r.layout(a, &Look::default());
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
        let l = Look {
            icon_inset: Some(bad),
            pad_top: Some(bad),
            rule_inset: Some(bad),
            pill_h: Some(bad),
            count_text: Some(bad),
            fold_icon: Some(bad),
            muted_floor: Some(bad),
            ..Look::default()
        };
        assert!(same(&drawn(&r, &pal, a, &l, 1.0), &was), "{bad}");
        assert_eq!(r.layout(a, &l), rows, "{bad}");
    }
    // Huge but finite numbers draw something, without a panic.
    let huge = Look {
        icon_inset: Some(1e9),
        pad_top: Some(1e9),
        rule_inset: Some(1e9),
        pill_h: Some(1e9),
        count_text: Some(300.0),
        fold_icon: Some(300.0),
        muted_floor: Some(1e9),
        translucent_hover: true,
        tips_expanded: true,
        ..Look::default()
    };
    let _ = drawn(&r, &pal, a, &huge, 1.0);
    let _ = r.tip(a, &huge, HOME);
    // And every opt-in together on nonsense areas.
    for a in [
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(f32::NAN, 0.0, 200.0, 400.0),
        Rect::new(0.0, 0.0, 1.0, 1.0),
    ] {
        let mut bmp = Bitmap::new(8, 8);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        r.draw(&mut p, &pal, a, &purge(true));
    }
}

#[test]
fn every_opt_in_together_draws_inside_the_area_in_every_palette_and_scale() {
    for (name, pal) in palettes() {
        for scale in [1.0, 1.5] {
            for collapsed in [false, true] {
                let l = purge(false);
                let mut r = sample();
                r.set_collapsed(collapsed);
                let a = Rect::new(20.0, 10.0, r.rest_width(&l), 300.0);
                states(&mut r, a, &l, 1);
                let (w, h) = (a.w + 40.0, a.h + 20.0);
                let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
                let mut gfx = Gfx::new();
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                let fill = [1, 2, 3];
                p.fill(Rect::new(0.0, 0.0, w, h), fill);
                r.draw(&mut p, &pal, a, &l);
                for y in 0..bmp.height {
                    for x in 0..bmp.width {
                        let (lx, ly) = (x as f32 / scale, y as f32 / scale);
                        let inside = lx >= a.x - 0.5
                            && lx < a.right() + 0.5
                            && ly >= a.y - 0.5
                            && ly < a.bottom() + 0.5;
                        if !inside {
                            assert_eq!(px(&bmp, x as f32, y as f32), fill, "{name} {x},{y}");
                        }
                    }
                }
            }
        }
    }
}

// ---- the sheet ----

/// The default look beside Purge's values, in every palette: `target/specimen/rail-looks-*.png`,
/// or the folder in the environment variable `RAIL_LOOKS_OUT`.
#[test]
#[ignore]
fn rail_looks_sheet() {
    let out = std::env::var("RAIL_LOOKS_OUT").map_or_else(
        |_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen"),
        std::path::PathBuf::from,
    );
    std::fs::create_dir_all(&out).unwrap();
    for (name, pal) in palettes() {
        let hc = name.starts_with("hc");
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            let (w, h) = (860.0, 720.0);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            p.fill(Rect::new(0.0, 0.0, w, h), pal.line);
            let wash = Background::Wash {
                top: mix(pal.title, pal.accent, 0.22),
                bottom: pal.title,
            };
            // Rows: the default and Purge's values; columns: expanded on the flat title colour,
            // expanded on the wash, collapsed. A row is hovered and the keyboard is on another.
            let mut at_y = 0.0;
            for (what, purge_values) in [("default", false), ("purge", true)] {
                let mut at_x = 0.0;
                for (background, collapsed) in [
                    (Background::Flat(pal.title), false),
                    (wash, false),
                    (Background::Flat(pal.title), true),
                ] {
                    let base = if purge_values {
                        purge(hc)
                    } else {
                        Look::default()
                    };
                    let l = Look { background, ..base };
                    let mut r = sample();
                    r.set_collapsed(collapsed);
                    r.set_selected(PROGRAMS);
                    let a = Rect::new(at_x, at_y, r.rest_width(&l), 340.0);
                    let page = Rect::new(at_x, at_y, 280.0, 340.0);
                    p.fill(page, pal.page);
                    let row = row_of(&r, a, &l, HISTORY);
                    r.hover(a, &l, row.cx(), row.cy());
                    r.focus(collapsed.then_some(HOME));
                    r.draw(&mut p, &pal, a, &l);
                    p.text(
                        Face::Ui,
                        11.0,
                        at_x + a.w + 8.0,
                        at_y + 330.0,
                        what,
                        pal.muted,
                        120.0,
                    );
                    if let Some(tip) = r.tip_shown(a, &l) {
                        tip.place(&mut p, page.right(), page.bottom())
                            .draw(&mut p, &pal);
                    }
                    at_x += 290.0;
                }
                at_y += 360.0;
            }
            bmp.write_png(&out.join(format!("rail-looks-{name}{suffix}.png")))
                .unwrap();
        }
    }
}

//! The layered painter where draws lie on one another, and where they cross a slot's edge, by
//! pixels. The references here are worked out in the test, not by the layered painter: draws
//! stacked over a slot against straight alpha compositing in floating point, and a slot under
//! half of a scene against the same scene with its slot elsewhere.

use mdshared_text::Bitmap;

use super::super::{DevRect, keyed, paint_slot};
use super::picture::blit;
use crate::gfx::{Face, Gfx, Painter, Rect, Rgb};
use crate::menu::{Item, Menu};
use crate::overlay::{self, Bubble};
use crate::theme::{DARK, LIGHT, Palette};

/// The slot's block `d` of `bmp` as the layers show it: lifted off `ground` as the host
/// uploads it ([`keyed`]) and laid over the content, `content` at each device pixel of the
/// block, as the system's compositor lays a premultiplied surface. Opaque.
fn shown_over(bmp: &mut Bitmap, d: DevRect, ground: Rgb, content: impl Fn(usize, usize) -> Rgb) {
    let mut block = Vec::new();
    assert!(keyed(bmp, d, ground, &mut block), "the block");
    let (w, sw) = (bmp.width as usize, (d.2 - d.0) as usize);
    for (i, k) in block.iter().enumerate() {
        let (x, y) = (i % sw, i / sw);
        let c = content(x, y);
        let a = k >> 24;
        let ch = |shift: u32, under: u8| {
            (((k >> shift) & 0xff) + (u32::from(under) * (255 - a) + 127) / 255).min(255) as u8
        };
        let o = ((d.1 as usize + y) * w + d.0 as usize + x) * 4;
        bmp.pixels[o..o + 4].copy_from_slice(&[ch(0, c[2]), ch(8, c[1]), ch(16, c[0]), 255]);
    }
}

// ---- draws stacked over a slot, against straight alpha compositing ----------------------------

const SW: f32 = 200.0;
const SH: f32 = 110.0;

/// One draw of a stack.
#[derive(Clone, Copy)]
enum Step {
    /// `fill_a`.
    Fill(Rect, Rgb, f32),
    /// `rbox_a` with a corner radius of 6, a hover or pressed state.
    Hover(Rect, Rgb, f32),
    /// `shadow` (the ten boxes) of a rectangle with corners of 8, on a dark palette or not.
    Shadow(Rect, bool),
    /// `text` in the UI face at 14 px, left at `x` and centred on `cy`.
    Text(f32, f32, &'static str, Rgb),
}

impl Step {
    fn draw(self, p: &mut Painter) {
        match self {
            Step::Fill(r, c, a) => p.fill_a(r, c, a),
            Step::Hover(r, c, a) => p.rbox_a(r, 6.0, c, a),
            Step::Shadow(r, dark) => p.shadow(r, 8.0, dark),
            Step::Text(x, cy, s, c) => {
                p.text(Face::Ui, 14.0, x, cy, s, c, 150.0);
            }
        }
    }
}

fn area() -> Rect {
    Rect::new(10.0, 10.0, 180.0, 90.0)
}

/// Inside every box of the shadow of `Step::Shadow(shadow_box(), _)`.
fn shadow_box() -> Rect {
    Rect::new(16.0, 14.0, 168.0, 76.0)
}

/// The stacks, and the logical rectangle in which every draw of a stack covers each pixel
/// completely (the fills, the hover's rounded box and all ten boxes of the shadow), so that
/// the reference needs no edge coverage. Text is the one draw with partial coverage there.
fn stacks() -> Vec<(&'static str, Vec<Step>, Rect)> {
    let inner = Rect::new(30.0, 30.0, 140.0, 54.0);
    vec![
        (
            "four black fills at 25/256",
            vec![Step::Fill(area(), [0, 0, 0], 25.0 / 256.0); 4],
            area().inset(1.0),
        ),
        (
            "fill, fill, shadow, text, hover",
            vec![
                Step::Fill(area(), [128, 128, 128], 0.45),
                Step::Fill(area(), [200, 60, 40], 0.3),
                Step::Shadow(shadow_box(), true),
                Step::Text(36.0, 56.0, "Text over them all", [240, 240, 240]),
                Step::Hover(area().inset(4.0), [60, 120, 220], 0.15),
            ],
            inner,
        ),
        (
            "a scrim, a menu's fill, a hover and a pressed state",
            vec![
                Step::Fill(Rect::new(0.0, 0.0, SW, SH), [0, 0, 0], 0.28),
                Step::Fill(area(), [43, 43, 43], 0.9),
                Step::Hover(area().inset(4.0), [255, 255, 255], 0.06),
                Step::Hover(area().inset(4.0), [255, 255, 255], 0.1),
            ],
            inner,
        ),
        (
            "a light shadow, text in dark ink and a hover",
            vec![
                Step::Shadow(shadow_box(), false),
                Step::Shadow(shadow_box(), false),
                Step::Text(36.0, 56.0, "Dark ink, light page", [27, 27, 27]),
                Step::Hover(area().inset(4.0), [0, 95, 184], 0.12),
            ],
            inner,
        ),
    ]
}

/// The whole bitmap at `scale` as a slot of `ground` ([`paint_slot`]), with `steps` drawn over
/// it by the painter that placed it.
fn drawn(gfx: &mut Gfx, ground: Rgb, scale: f32, steps: &[Step]) -> (Bitmap, DevRect) {
    let (w, h) = ((SW * scale).ceil() as u32, (SH * scale).ceil() as u32);
    let mut bmp = Bitmap::new(w, h);
    bmp.clear([90, 20, 120]);
    let d = {
        let mut p = Painter::new(&mut bmp, gfx, scale);
        let all = (0, 0, w as i32, h as i32);
        let d = paint_slot(&mut p, all, Rect::new(0.0, 0.0, SW, SH), ground).expect("a slot");
        for s in steps {
            s.draw(&mut p);
        }
        d
    };
    let d = (d.0 as u32, d.1 as u32, d.2 as u32, d.3 as u32);
    (bmp, d)
}

/// What one step lays at a device pixel, as plain numbers: its colour and its alpha. A text
/// step's alpha is its coverage there, read from `mask` (the text alone over an empty slot of
/// black, whose fourth byte is the glyphs' coverage and nothing else).
fn laid(step: Step, mask: Option<&Bitmap>, x: usize, y: usize) -> ([f32; 3], f32) {
    let f = |c: Rgb| c.map(f32::from);
    match step {
        Step::Fill(_, c, a) | Step::Hover(_, c, a) => (f(c), a),
        Step::Shadow(_, dark) => {
            let each: f32 = if dark { 0.024 } else { 0.010 };
            ([0.0; 3], 1.0 - (1.0 - each).powi(10))
        }
        Step::Text(_, _, _, c) => {
            let mask = mask.expect("the text's coverage");
            let o = (y * mask.width as usize + x) * 4 + 3;
            (f(c), f32::from(mask.pixels[o]) / 255.0)
        }
    }
}

#[test]
fn stacked_draws_over_a_slot_are_what_straight_alpha_compositing_gives() {
    // Each stack is drawn over a slot by the layered painter and compared, pixel by pixel in
    // the region every draw covers, with the same blends composited in floating point: the
    // toolkit's own light `l` (premultiplied) and its alpha `a`, `l = c a + l (1 - a)` and
    // `a = a' + a (1 - a')` for each draw in order. The frame's colour over the ground must be
    // `l + (1 - a) ground` and its fourth byte `a`, each to within a level and three quarters
    // (every draw of the stack rounds both to the nearest level once, and the reference is
    // not rounded; 1.5 was measured). The slot as the layers show it, lifted by the host's
    // own code, must be `l + (1 - a) content` over content of any colour to within two levels
    // and a half (the lift and the compositor round once more each), and over content of the
    // ground's own colour it must be the frame's pixel to within a level: colour and alpha
    // have not drifted apart, which the lift would cut off (`lifted` holds the light to 0 and
    // to the alpha). Four fills by a painter that cut the colour down and rounded the alpha
    // were 2.8 levels from the reference in colour and the lift lost 3 levels over white.
    let grounds: [Rgb; 5] = [
        [255, 255, 255],
        [0, 0, 0],
        [0x14, 0x1a, 0x24],
        [0xf5, 0xf1, 0xe6],
        [128, 128, 128],
    ];
    let contents: [f32; 5] = [0.0, 40.0, 128.0, 217.0, 255.0];
    let mut gfx = Gfx::new();
    let mut wrong = Vec::new();
    let mut worst = [0f32; 4];
    for scale in [1.0f32, 1.5] {
        for (name, steps, inside) in stacks() {
            let mask = steps.iter().find_map(|s| match s {
                Step::Text(..) => Some(drawn(&mut gfx, [0, 0, 0], scale, &[*s]).0),
                _ => None,
            });
            let (x0, y0) = ((inside.x * scale).ceil(), (inside.y * scale).ceil());
            let (x1, y1) = (
                (inside.right() * scale).floor(),
                (inside.bottom() * scale).floor(),
            );
            for ground in grounds {
                let (frame, d) = drawn(&mut gfx, ground, scale, &steps);
                let w = frame.width as usize;
                let mut own = frame.clone();
                shown_over(&mut own, d, ground, |_, _| ground);
                let mut over = Vec::new();
                for content in contents {
                    let mut b = frame.clone();
                    shown_over(&mut b, d, ground, |_, _| [content as u8; 3]);
                    over.push(b);
                }
                let mut bad = 0;
                for y in y0 as usize..y1 as usize {
                    for x in x0 as usize..x1 as usize {
                        let (mut l, mut a) = ([0f32; 3], 0f32);
                        for s in &steps {
                            let (c, k) = laid(*s, mask.as_ref(), x, y);
                            for (l, c) in l.iter_mut().zip(c) {
                                *l = c * k + *l * (1.0 - k);
                            }
                            a = k + a * (1.0 - k);
                        }
                        let px = &frame.pixels[(y * w + x) * 4..(y * w + x) * 4 + 4];
                        let mut off = [0f32; 4];
                        off[1] = (f32::from(px[3]) - 255.0 * a).abs();
                        for c in 0..3 {
                            let o = (y * w + x) * 4 + c;
                            off[3] = off[3].max(f32::from(own.pixels[o].abs_diff(frame.pixels[o])));
                        }
                        for c in 0..3 {
                            let want = l[c] + (1.0 - a) * f32::from(ground[c]);
                            off[0] = off[0].max((f32::from(px[2 - c]) - want).abs());
                            for (b, content) in over.iter().zip(contents) {
                                let have = b.pixels[(y * w + x) * 4 + 2 - c];
                                let want = l[c] + (1.0 - a) * content;
                                off[2] = off[2].max((f32::from(have) - want).abs());
                            }
                        }
                        for i in 0..4 {
                            worst[i] = worst[i].max(off[i]);
                        }
                        let over = off[0] > 1.75 || off[1] > 1.75 || off[2] > 2.5 || off[3] > 1.0;
                        if over && bad < 3 {
                            bad += 1;
                            wrong.push(format!(
                                "{name} at scale {scale} over {ground:?}, pixel {x},{y}: \
                                 frame {:?} alpha {}, reference light {l:?} alpha {:.1}; off \
                                 by {:.2} in colour, {:.2} in alpha, {:.2} shown over content, \
                                 {} shown over the ground against the frame",
                                [px[2], px[1], px[0]],
                                px[3],
                                255.0 * a,
                                off[0],
                                off[1],
                                off[2],
                                off[3]
                            ));
                        }
                    }
                }
            }
        }
    }
    println!(
        "STACK worst: colour {:.2}, alpha {:.2}, shown over content {:.2}, shown over the \
         ground against the frame {}",
        worst[0], worst[1], worst[2], worst[3]
    );
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

// ---- across a slot's edge -------------------------------------------------------------------

const CW: f32 = 300.0;
const CH: f32 = 270.0;

/// How the scene of [`edge_scene`] is drawn.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Edge {
    /// By a painter that knows of no layer: what every window without layers shows.
    Plain,
    /// By a layered painter whose slot is a corner far from the scene.
    Beside,
    /// By a layered painter whose slot is the right half, under half of the scene, shown as
    /// the layers show it over content of the ground's own colour.
    Across,
}

/// The menu of the scene, placed with its left edge at 70.
fn edge_menu() -> Menu<u32> {
    let items = vec![
        Item::new(0u32, "Reply").hint("Ctrl+R"),
        Item::new(1, "Reply all"),
        Item::new(2, "Forward").sep(),
        Item::new(3, "Delete").hint("Del"),
    ];
    Menu::new(items, 70.0, 24.0, false)
}

/// The band of three translucent fills laid on one another.
fn band() -> Rect {
    Rect::new(90.0, 230.0, 120.0, 26.0)
}

/// A menu with its shadow, a tooltip, and three translucent fills laid on one another, all of
/// them lying across the middle of a pane of one colour, `ground`.
fn edge_scene(gfx: &mut Gfx, pal: &Palette, ground: Rgb, scale: f32, how: Edge) -> Bitmap {
    let (w, h) = ((CW * scale).ceil() as u32, (CH * scale).ceil() as u32);
    let mut bmp = Bitmap::new(w, h);
    bmp.clear(ground);
    let slot = match how {
        Edge::Plain => None,
        Edge::Beside => Some(Rect::new(0.0, CH - 2.0, 2.0, 2.0)),
        Edge::Across => Some(Rect::new(CW / 2.0, 0.0, CW / 2.0, CH)),
    };
    let mut d = None;
    {
        let mut p = Painter::new(&mut bmp, gfx, scale);
        if let Some(slot) = slot {
            d = paint_slot(&mut p, (0, 0, w as i32, h as i32), slot, ground);
        }
        edge_menu().draw_in(&mut p, pal, Rect::new(0.0, 0.0, CW, CH));
        let tip = Bubble::tip(
            &mut p,
            "Across the edge",
            Rect::new(120.0, 176.0, 60.0, 16.0),
            CW,
            CH,
        );
        tip.draw(&mut p, pal);
        let band = band();
        p.fill_a(band, [0, 0, 0], 0.18);
        p.fill_a(band, pal.accent, 0.22);
        p.fill_a(band.inset(4.0), pal.text, 0.12);
    }
    if let (Some(d), Edge::Across) = (d, how) {
        let d = (d.0 as u32, d.1 as u32, d.2 as u32, d.3 as u32);
        shown_over(&mut bmp, d, ground, |_, _| ground);
    }
    bmp
}

/// The largest difference of a colour channel between two pictures of one size inside the
/// logical rectangle `r` (all of them for `None`), where it is, and how many pixels differ by
/// more than a level.
fn apart(a: &Bitmap, b: &Bitmap, r: Option<Rect>, scale: f32) -> (u8, (usize, usize), usize) {
    let w = a.width as usize;
    let (mut worst, mut at, mut many) = (0u8, (0, 0), 0);
    for (i, (p, q)) in a
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.pixels.as_chunks::<4>().0)
        .enumerate()
    {
        let (x, y) = (i % w, i / w);
        if let Some(r) = r {
            let (lx, ly) = (x as f32 / scale, y as f32 / scale);
            if lx < r.x || lx >= r.right() || ly < r.y || ly >= r.bottom() {
                continue;
            }
        }
        let d = (0..3).map(|c| p[c].abs_diff(q[c])).max().unwrap_or(0);
        if d > worst {
            (worst, at) = (d, (x, y));
        }
        many += usize::from(d > 1);
    }
    (worst, at, many)
}

/// The palettes and grounds the edge is looked at on: each palette's own pane, and a ground
/// further out (a darker blue-grey, a warm paper).
const EDGES: [(&str, &Palette, Rgb); 4] = [
    ("light", &LIGHT, [0xf3, 0xf3, 0xf3]),
    ("paper", &LIGHT, [0xf5, 0xf1, 0xe6]),
    ("dark", &DARK, [0x26, 0x26, 0x26]),
    ("night", &DARK, [0x14, 0x1a, 0x24]),
];

/// Where the menu's shadow lies alone: below the menu's body, across the edge.
fn under_menu(gfx: &mut Gfx) -> Rect {
    let mut menu = edge_menu();
    let mut scratch = Bitmap::new(CW as u32, CH as u32);
    menu.place_in(
        &mut Painter::new(&mut scratch, gfx, 1.0),
        Rect::new(0.0, 0.0, CW, CH),
    );
    let body = menu.rect();
    Rect::new(body.x - 16.0, body.bottom(), body.w + 32.0, 18.0)
}

#[test]
fn a_shadow_and_stacked_fills_cross_a_slot_s_edge_without_a_step() {
    // The scene with a slot under its right half, shown over content of the ground's colour,
    // is the scene drawn by the same painter with its slot elsewhere: the same on both sides
    // of the edge, so nothing steps along it.
    let mut gfx = Gfx::new();
    let shadow = under_menu(&mut gfx);
    assert!(
        shadow.x < CW / 2.0 && shadow.right() > CW / 2.0,
        "the menu's shadow lies across the edge: {shadow:?}"
    );
    let mut wrong = Vec::new();
    for (name, pal, ground) in EDGES {
        for scale in [1.0f32, 1.5] {
            let beside = edge_scene(&mut gfx, pal, ground, scale, Edge::Beside);
            let across = edge_scene(&mut gfx, pal, ground, scale, Edge::Across);
            for (what, r) in [
                ("everywhere", None),
                ("the menu's shadow", Some(shadow)),
                ("the band", Some(band().inset(-2.0))),
            ] {
                let (worst, at, many) = apart(&beside, &across, r, scale);
                if worst > 1 || many > 0 {
                    wrong.push(format!(
                        "{name} at scale {scale}, {what}: off by {worst} at {at:?}, {many} \
                         pixels by more than a level"
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Writes `target/specimen/layers-edge-{light,paper,dark,night}-s{1,15}.png` (three pictures
/// side by side at their own size: a painter without layers, a layered painter with its slot
/// elsewhere, and the slot under the right half shown over content of the ground's colour)
/// and `...-x4.png` (the middle of each across the edge, four times enlarged, and a fourth
/// panel: how far the third is from the second, times 16), and prints how
/// far the three are apart: for a person to see whether anything steps along the slot's edge
/// at x = 150, and how the shadow of a window with layers differs from one without.
#[test]
#[ignore = "writes pictures to look at"]
fn layers_edge_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).expect("the specimen folder");
    let mut gfx = Gfx::new();
    let shadow = under_menu(&mut gfx);
    for (name, pal, ground) in EDGES {
        for (tag, scale) in [("s1", 1.0f32), ("s15", 1.5)] {
            let shots = [Edge::Plain, Edge::Beside, Edge::Across]
                .map(|how| edge_scene(&mut gfx, pal, ground, scale, how));
            let (w, h) = (shots[0].width as usize, shots[0].height as usize);
            let step = |r| apart(&shots[1], &shots[2], r, scale);
            let (s_all, s_shadow, s_band) = (
                step(None),
                step(Some(shadow)),
                step(Some(band().inset(-2.0))),
            );
            let (weight, weight_at, _) = apart(&shots[0], &shots[1], None, scale);
            println!(
                "EDGE {name} {tag}: step at the slot's edge (slot under half against slot \
                 elsewhere): anywhere {} at {:?}, the menu's shadow {}, the band {} | a window \
                 without layers against one with: worst {weight} at {weight_at:?}",
                s_all.0, s_all.1, s_shadow.0, s_band.0,
            );
            let mut sheet = Bitmap::new((w * 3 + 16) as u32, h as u32);
            sheet.clear([128, 0, 128]);
            for (i, s) in shots.iter().enumerate() {
                blit(&mut sheet, s, i * (w + 8), 0);
            }
            sheet
                .write_png(&out.join(format!("layers-edge-{name}-{tag}.png")))
                .expect("the sheet");
            // 120 logical px across the edge, from the menu's foot to the band.
            let (cx0, cx1) = ((90.0 * scale) as usize, (210.0 * scale) as usize);
            let (cy0, cy1) = (
                ((shadow.y - 12.0) * scale) as usize,
                ((band().bottom() + 6.0) * scale) as usize,
            );
            let (cw, chh) = (cx1 - cx0, cy1 - cy0);
            // A fourth panel: how far the slot under half is from the slot elsewhere, times 16.
            let mut diff = Bitmap::new(w as u32, h as u32);
            for (o, (p, q)) in diff.pixels.as_chunks_mut::<4>().0.iter_mut().zip(
                shots[1]
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(shots[2].pixels.as_chunks::<4>().0),
            ) {
                let d = (0..3).map(|c| p[c].abs_diff(q[c])).max().unwrap_or(0);
                let v = d.saturating_mul(16);
                *o = [v, v, v, 255];
            }
            let panels = [&shots[0], &shots[1], &shots[2], &diff];
            let mut big = Bitmap::new(((cw * 4 + 12) * 4) as u32, (chh * 4) as u32);
            big.clear([128, 0, 128]);
            for (i, s) in panels.iter().enumerate() {
                for y in 0..chh * 4 {
                    for x in 0..cw * 4 {
                        let from = ((cy0 + y / 4) * w + cx0 + x / 4) * 4;
                        let to = (y * big.width as usize + i * (cw + 4) * 4 + x) * 4;
                        big.pixels[to..to + 4].copy_from_slice(&s.pixels[from..from + 4]);
                    }
                }
            }
            big.write_png(&out.join(format!("layers-edge-{name}-{tag}-x4.png")))
                .expect("the crop");
        }
    }
}

// ---- the shadow's weight in a window with layers ---------------------------------------------

/// A menu, a tooltip and a dialog's card on a pane of `ground`, by a painter without layers or
/// by a layered painter whose slot lies in a corner, away from them all.
fn weight_scene(gfx: &mut Gfx, pal: &Palette, ground: Rgb, scale: f32, layered: bool) -> Bitmap {
    let (w, h) = ((520.0 * scale).ceil() as u32, (260.0 * scale).ceil() as u32);
    let mut bmp = Bitmap::new(w, h);
    bmp.clear(ground);
    {
        let mut p = Painter::new(&mut bmp, gfx, scale);
        if layered {
            let corner = Rect::new(0.0, 258.0, 2.0, 2.0);
            paint_slot(&mut p, (0, 0, w as i32, h as i32), corner, ground).expect("a slot");
        }
        edge_menu().draw_in(&mut p, pal, Rect::new(0.0, 0.0, 260.0, 260.0));
        Bubble::tip(
            &mut p,
            "A tooltip's shadow",
            Rect::new(40.0, 200.0, 60.0, 16.0),
            250.0,
            260.0,
        )
        .draw(&mut p, pal);
        let card = Rect::new(280.0, 30.0, 210.0, 180.0);
        overlay::draw_dialog_card(&mut p, pal, card);
    }
    bmp
}

/// How much the pixels of `bmp` are darker than `ground` in all, and at most, in the logical
/// rectangle `r`: the shadow's weight there.
fn darkening(bmp: &Bitmap, ground: Rgb, r: Rect, scale: f32) -> (u64, u8) {
    let w = bmp.width as usize;
    let (mut sum, mut most) = (0u64, 0u8);
    for y in (r.y * scale) as usize..(r.bottom() * scale) as usize {
        for x in (r.x * scale) as usize..(r.right() * scale) as usize {
            let o = (y * w + x) * 4;
            for c in 0..3 {
                let v = ground[2 - c].saturating_sub(bmp.pixels[o + c]);
                sum += u64::from(v);
                most = most.max(v);
            }
        }
    }
    (sum, most)
}

/// Writes `target/specimen/layers-weight-{light,dark,night}-s{1,15}.png`: a menu, a tooltip and
/// a dialog's card on a pane, drawn by a painter without layers (above) and by a layered one
/// (below), and prints how heavy the shadow is in each below the menu, below the tooltip and
/// beside the card: for a person to judge whether the shadow of a window with layers is the
/// shadow of a window without.
#[test]
#[ignore = "writes pictures to look at"]
fn layers_weight_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).expect("the specimen folder");
    let mut gfx = Gfx::new();
    let menu = {
        let mut m = edge_menu();
        let mut scratch = Bitmap::new(300, 260);
        m.place_in(
            &mut Painter::new(&mut scratch, &mut gfx, 1.0),
            Rect::new(0.0, 0.0, 260.0, 260.0),
        );
        m.rect()
    };
    let regions = [
        (
            "below the menu",
            Rect::new(menu.x, menu.bottom(), menu.w, 16.0),
        ),
        (
            "right of the menu",
            Rect::new(menu.right(), menu.y + 20.0, 16.0, 60.0),
        ),
        ("right of the card", Rect::new(490.0, 60.0, 18.0, 120.0)),
        ("below the card", Rect::new(300.0, 210.0, 170.0, 18.0)),
    ];
    for (name, pal, ground) in [EDGES[0], EDGES[2], EDGES[3]] {
        for (tag, scale) in [("s1", 1.0f32), ("s15", 1.5)] {
            let plain = weight_scene(&mut gfx, pal, ground, scale, false);
            let layered = weight_scene(&mut gfx, pal, ground, scale, true);
            for (what, r) in regions {
                let (p, l) = (
                    darkening(&plain, ground, r, scale),
                    darkening(&layered, ground, r, scale),
                );
                println!(
                    "WEIGHT {name} {tag} {what}: without layers {} in all, at most {} | with \
                     layers {} in all, at most {} | with layers {:.0}% of without",
                    p.0,
                    p.1,
                    l.0,
                    l.1,
                    l.0 as f64 * 100.0 / p.0.max(1) as f64
                );
            }
            let (w, h) = (plain.width as usize, plain.height as usize);
            let mut sheet = Bitmap::new(w as u32, (h * 2 + 8) as u32);
            sheet.clear([128, 0, 128]);
            blit(&mut sheet, &plain, 0, 0);
            blit(&mut sheet, &layered, 0, h + 8);
            sheet
                .write_png(&out.join(format!("layers-weight-{name}-{tag}.png")))
                .expect("the sheet");
        }
    }
}

//! The overlay as the layers show it against a reference, by pixels. The reference is the
//! overlay drawn straight over the slot's content in one bitmap, by a painter that draws as
//! it does over a slot (a shadow as one blend of its boxes' joint cover, text on the open
//! content with one coverage for the three channels). The other picture is what the layers
//! show: the slot painted with its ground ([`paint_slot`]), the same overlay drawn over it,
//! the slot's block lifted off the ground ([`keyed`]) and laid over the content as the
//! system's compositor lays a premultiplied surface. The two must agree to within two levels
//! whatever the content is.

use mdshared_text::Bitmap;

use super::super::{DevRect, keyed, paint_slot};
use crate::gfx::{Face, Gfx, Painter, Rect, Rgb};
use crate::menu::{Item, Menu};
use crate::overlay::{self, Bubble};
use crate::theme::{DARK, LIGHT, Palette};

const CW: f32 = 300.0;
const CH: f32 = 250.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Case {
    /// A menu with its shadow, a tooltip and text straight on the ground.
    Menu,
    /// A dialog's scrim over everything and its card with its shadow.
    Dialog,
    /// The blended kinds one by one: a shadow alone, a translucent mid-grey fill, shapes with
    /// antialiased edges, an icon and text, each straight on the open ground.
    Kinds,
}

/// What the slot's content shows at a device pixel of a `w` x `h` slot.
#[derive(Clone, Copy, Debug)]
enum Content {
    Flat(Rgb),
    Gradient,
}

impl Content {
    fn at(self, x: usize, y: usize, w: usize, h: usize) -> Rgb {
        match self {
            Content::Flat(c) => c,
            Content::Gradient => {
                let (fx, fy) = (x as f32 / w.max(1) as f32, y as f32 / h.max(1) as f32);
                let wave = (fx * 21.0).sin() * (fy * 12.5).cos();
                [
                    (40.0 + 200.0 * fx) as u8,
                    (220.0 - 160.0 * fy) as u8,
                    (128.0 + 100.0 * wave) as u8,
                ]
            }
        }
    }
}

fn slot() -> Rect {
    Rect::new(24.0, 24.0, CW - 48.0, CH - 48.0)
}

fn overlay(p: &mut Painter, pal: &Palette, case: Case) {
    match case {
        Case::Menu => {
            let items = vec![
                Item::new(0u32, "Reply").hint("Ctrl+R"),
                Item::new(1, "Reply all"),
                Item::new(2, "Forward").sep(),
                Item::new(3, "Move to folder"),
                Item::new(4, "Delete").hint("Del"),
            ];
            let mut menu = Menu::new(items, 10.0, 40.0, false);
            menu.draw_in(p, pal, Rect::new(0.0, 0.0, CW, CH));
            let tip = Bubble::tip(
                p,
                "Reply to all",
                Rect::new(190.0, 40.0, 40.0, 20.0),
                CW,
                CH,
            );
            tip.draw(p, pal);
            let label = Rect::new(150.0, 196.0, 120.0, 20.0);
            p.text(
                Face::Ui,
                13.0,
                label.x,
                label.cy(),
                "Text on ground",
                pal.text,
                label.w,
            );
        }
        Case::Kinds => {
            p.shadow(Rect::new(40.0, 40.0, 70.0, 40.0), 8.0, pal.dark);
            p.shadow_with(Rect::new(150.0, 40.0, 70.0, 40.0), 8.0, pal.dark, 2.5);
            p.fill_a(Rect::new(40.0, 100.0, 80.0, 40.0), [128, 128, 128], 0.6);
            p.rbox_a(Rect::new(140.0, 100.0, 90.0, 40.0), 14.0, pal.accent, 0.8);
            p.rbox(Rect::new(244.0, 100.0, 24.0, 40.0), 9.0, pal.accent);
            p.ring(70.0, 175.0, 16.0, 3.0, pal.text, 1.0);
            p.fill_path(
                &crate::gfx::Path::polygon(&[(110.0, 160.0), (150.0, 168.0), (122.0, 196.0)]),
                [200, 60, 40],
                0.7,
            );
            p.icon(crate::glyph::BOOKMARK, 24.0, 180.0, 176.0, pal.text);
            p.text(
                Face::Ui,
                13.0,
                40.0,
                215.0,
                "Text on the open ground",
                pal.text,
                220.0,
            );
            p.text(
                Face::Semibold,
                11.0,
                200.0,
                176.0,
                "small",
                pal.accent,
                60.0,
            );
        }
        Case::Dialog => {
            p.fill_a(Rect::new(0.0, 0.0, CW, CH), [0, 0, 0], 0.28);
            let card = overlay::dialog_card(210.0, 160.0, CW, CH);
            overlay::draw_dialog_card(p, pal, card);
            p.text(
                Face::Semibold,
                14.0,
                card.x + 16.0,
                card.y + 26.0,
                "Discard draft?",
                pal.text,
                card.w - 32.0,
            );
        }
    }
}

struct Pictures {
    reference: Bitmap,
    keyed: Bitmap,
    slot: DevRect,
}

fn render(
    gfx: &mut Gfx,
    pal: &Palette,
    case: Case,
    content: Content,
    ground: Rgb,
    scale: f32,
) -> Pictures {
    let (w, h) = ((CW * scale).ceil() as u32, (CH * scale).ceil() as u32);
    let stride = w as usize;
    let mut reference = Bitmap::new(w, h);
    reference.clear(pal.pane);
    let d = Painter::new(&mut reference, gfx, scale).dev_rect(slot());
    let d = (d.0 as u32, d.1 as u32, d.2 as u32, d.3 as u32);
    let (sw, sh) = ((d.2 - d.0) as usize, (d.3 - d.1) as usize);
    for y in 0..sh {
        for x in 0..sw {
            let c = content.at(x, y, sw, sh);
            let o = ((d.1 as usize + y) * stride + d.0 as usize + x) * 4;
            // Alpha 0, as a slot's open ground has: the painter then draws there as over a slot.
            reference.pixels[o..o + 4].copy_from_slice(&[c[2], c[1], c[0], 0]);
        }
    }
    {
        let mut p = Painter::new(&mut reference, gfx, scale);
        p.set_layered();
        overlay(&mut p, pal, case);
    }

    let mut drawn = Bitmap::new(w, h);
    drawn.clear(pal.pane);
    {
        let mut p = Painter::new(&mut drawn, gfx, scale);
        let all = (0, 0, w as i32, h as i32);
        paint_slot(&mut p, all, slot(), ground).expect("a slot with area");
        overlay(&mut p, pal, case);
    }
    let mut block = Vec::new();
    keyed(&drawn, d, ground, &mut block);
    let div255 = |n: u32| (n + 127) / 255;
    for y in 0..sh {
        for x in 0..sw {
            let k = block[y * sw + x];
            let a = k >> 24;
            let c = content.at(x, y, sw, sh);
            let ch = |shift: u32, under: u8| {
                (((k >> shift) & 0xff) + div255(u32::from(under) * (255 - a))).min(255) as u8
            };
            let o = ((d.1 as usize + y) * stride + d.0 as usize + x) * 4;
            drawn.pixels[o..o + 4].copy_from_slice(&[ch(0, c[2]), ch(8, c[1]), ch(16, c[0]), 255]);
        }
    }
    Pictures {
        reference,
        keyed: drawn,
        slot: d,
    }
}

/// The largest difference of a colour channel between the two pictures, and how many
/// channels differ at all.
fn difference(p: &Pictures) -> (u8, usize) {
    let mut worst = 0u8;
    let mut count = 0usize;
    for (a, b) in p
        .reference
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(p.keyed.pixels.as_chunks::<4>().0)
    {
        for c in 0..3 {
            let d = a[c].abs_diff(b[c]);
            worst = worst.max(d);
            count += usize::from(d != 0);
        }
    }
    (worst, count)
}

#[test]
fn over_content_of_the_ground_s_colour_the_keyed_overlay_is_the_reference() {
    let mut gfx = Gfx::new();
    // Each palette with a page of its own lightness, as a mail reader would pass it.
    let pairs: [(&Palette, Rgb); 4] = [
        (&LIGHT, [0xff, 0xff, 0xff]),
        (&LIGHT, [0xf5, 0xf1, 0xe6]),
        (&DARK, [0x1e, 0x1e, 0x1e]),
        (&DARK, [0x10, 0x18, 0x24]),
    ];
    for scale in [1.0f32, 1.5] {
        for (pal, ground) in pairs {
            for case in [Case::Menu, Case::Dialog] {
                let p = render(&mut gfx, pal, case, Content::Flat(ground), ground, scale);
                let (worst, count) = difference(&p);
                // Taking the ground out and laying the rest back over the same colour rounds
                // twice: a channel may come back one level off, and no more.
                assert!(
                    worst <= 1,
                    "{case:?} dark {} ground {ground:?} scale {scale}: off by {worst} in \
                     {count} channels",
                    pal.dark
                );
            }
        }
    }
}

/// Content far from the ground, both ways, and content that changes from pixel to pixel.
const FAR: [(&Palette, Rgb, Content); 6] = [
    // Bright and saturated under a dark ground.
    (&DARK, [0x14, 0x1a, 0x24], Content::Flat([217, 83, 79])),
    (&DARK, [0x14, 0x1a, 0x24], Content::Flat([255, 255, 255])),
    (&DARK, [0x1e, 0x1e, 0x1e], Content::Gradient),
    // Dark under a light ground.
    (&LIGHT, [0xff, 0xff, 0xff], Content::Flat([12, 16, 40])),
    (&LIGHT, [0xf5, 0xf1, 0xe6], Content::Flat([0, 0, 0])),
    (&LIGHT, [0xff, 0xff, 0xff], Content::Gradient),
];

#[test]
fn over_content_far_from_the_ground_the_layers_show_what_drawing_over_the_content_would() {
    let mut gfx = Gfx::new();
    for scale in [1.0f32, 1.5] {
        for (pal, ground, content) in FAR {
            for case in [Case::Kinds, Case::Menu, Case::Dialog] {
                let p = render(&mut gfx, pal, case, content, ground, scale);
                let (worst, count) = difference(&p);
                // The ground is taken out with an alpha of 8 bits and the rest laid over the
                // content: each rounds, and no more than that may be lost.
                assert!(
                    worst <= 2,
                    "{case:?} dark {} ground {ground:?} over {content:?} scale {scale}: off by                      {worst} in {count} channels",
                    pal.dark
                );
            }
        }
    }
}

#[test]
fn outside_the_slot_and_under_opaque_overlays_the_two_pictures_are_the_same_whatever_the_content() {
    let mut gfx = Gfx::new();
    for (pal, ground) in [(&LIGHT, [0x1e, 0x1e, 0x1e]), (&DARK, [0xf5, 0xf5, 0xf5])] {
        let p = render(&mut gfx, pal, Case::Menu, Content::Gradient, ground, 1.0);
        let w = p.reference.width as usize;
        let same = |x: usize, y: usize| {
            let o = (y * w + x) * 4;
            p.reference.pixels[o..o + 3] == p.keyed.pixels[o..o + 3]
        };
        // The pane round the slot.
        for (x, y) in [(2, 2), (w - 3, 2), (2, p.reference.height as usize - 3)] {
            assert!(same(x, y), "pane at {x},{y}");
        }
        assert!(p.slot.0 > 2 && p.slot.1 > 2);
        // The menu's body: an opaque fill, well inside it.
        let mut menu = Menu::new(vec![Item::new(0u32, "Reply")], 10.0, 40.0, false);
        let mut scratch = Bitmap::new(300, 250);
        menu.place_in(
            &mut Painter::new(&mut scratch, &mut gfx, 1.0),
            Rect::new(0.0, 0.0, CW, CH),
        );
        let body = menu.rect();
        let (x, y) = ((body.x + 40.0) as usize, (body.y + body.h - 6.0) as usize);
        assert!(
            x >= p.slot.0 as usize && y >= p.slot.1 as usize,
            "the probe is in the slot"
        );
        assert!(same(x, y), "menu body at {x},{y}");
        // And where nothing lies over the content, the content shows untouched.
        let (x, y) = (p.slot.2 as usize - 4, p.slot.3 as usize - 4);
        assert!(same(x, y), "open content at {x},{y}");
    }
}

pub(super) fn blit(sheet: &mut Bitmap, src: &Bitmap, x0: usize, y0: usize) {
    let (sw, w) = (sheet.width as usize, src.width as usize);
    for y in 0..src.height as usize {
        let from = &src.pixels[y * w * 4..(y + 1) * w * 4];
        let o = ((y0 + y) * sw + x0) * 4;
        sheet.pixels[o..o + w * 4].copy_from_slice(from);
    }
}

/// Writes `target/specimen/layers-key-{light,dark}-s{1,15}.png`. Each has the menu and the
/// dialog side by side, each as three columns (reference, keyed, their difference times
/// eight), in three rows: content of the ground's colour (must look the same), content far
/// from the ground (white under a dark ground in the light palette and the other way round in
/// the dark one), and a gradient under a mid-grey ground.
#[test]
#[ignore = "writes pictures to look at"]
fn layers_sheet() {
    let mut gfx = Gfx::new();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).expect("the specimen folder");
    const GAP: usize = 8;
    for (pal, name) in [(&LIGHT, "light"), (&DARK, "dark")] {
        let own: Rgb = if pal.dark {
            [0x1e, 0x1e, 0x1e]
        } else {
            [0xff, 0xff, 0xff]
        };
        let far: Rgb = if pal.dark {
            [0xff, 0xff, 0xff]
        } else {
            [0x1e, 0x1e, 0x1e]
        };
        let rows: [(Content, Rgb); 3] = [
            (Content::Flat(own), own),
            (Content::Flat(own), far),
            (Content::Gradient, [0x80, 0x80, 0x80]),
        ];
        for (scale, tag) in [(1.0f32, "1"), (1.5, "15")] {
            let (w, h) = ((CW * scale).ceil() as usize, (CH * scale).ceil() as usize);
            let mut sheet = Bitmap::new((w * 6 + GAP * 7) as u32, (h * 3 + GAP * 4) as u32);
            sheet.clear([70, 70, 90]);
            for (row, (content, ground)) in rows.iter().enumerate() {
                for (col, case) in [Case::Menu, Case::Dialog].into_iter().enumerate() {
                    let p = render(&mut gfx, pal, case, *content, *ground, scale);
                    let mut diff = Bitmap::new(w as u32, h as u32);
                    for ((a, b), d) in p
                        .reference
                        .pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(p.keyed.pixels.as_chunks::<4>().0)
                        .zip(diff.pixels.as_chunks_mut::<4>().0)
                    {
                        for c in 0..3 {
                            d[c] = (u32::from(a[c].abs_diff(b[c])) * 8).min(255) as u8;
                        }
                        d[3] = 255;
                    }
                    let (worst, count) = difference(&p);
                    println!(
                        "{name} s{tag} {case:?} content {content:?} ground {ground:?}: worst \
                         {worst}, channels off {count}"
                    );
                    let x = GAP + col * 3 * (w + GAP);
                    let y = GAP + row * (h + GAP);
                    blit(&mut sheet, &p.reference, x, y);
                    blit(&mut sheet, &p.keyed, x + w + GAP, y);
                    blit(&mut sheet, &diff, x + 2 * (w + GAP), y);
                }
            }
            let path = out.join(format!("layers-key-{name}-s{tag}.png"));
            sheet.write_png(&path).expect("the sheet");
            println!("{}", path.display());
        }
    }
}

/// Ink on one side: weight, pixels touched, coloured pixels.
type Ink = (u64, u32, u32);

/// The same two lines of text drawn beside a slot of `ground` and on its open ground, the
/// slot then shown over content of the ground's colour: the picture, and for each side the
/// ink's weight (how far its pixels are from the ground, summed), how many pixels it touches
/// and how many of those are coloured (a subpixel fringe) rather than grey.
fn text_sides(gfx: &mut Gfx, pal: &Palette, ground: Rgb, scale: f32) -> (Bitmap, Ink, Ink) {
    let (w, h) = ((360.0 * scale) as u32, (64.0 * scale) as u32);
    let mut bmp = Bitmap::new(w, h);
    bmp.clear(ground);
    let half = Rect::new(180.0, 0.0, 180.0, 64.0);
    let d = {
        let mut p = Painter::new(&mut bmp, gfx, scale);
        let d =
            paint_slot(&mut p, (0, 0, w as i32, h as i32), half, ground).expect("a slot with area");
        for x in [10.0, 190.0] {
            p.text(
                Face::Ui,
                13.0,
                x,
                20.0,
                "Reply to all, Forward",
                pal.text,
                170.0,
            );
            p.text(
                Face::Semibold,
                11.0,
                x,
                44.0,
                "small text 0123",
                pal.text,
                170.0,
            );
        }
        (d.0 as u32, d.1 as u32, d.2 as u32, d.3 as u32)
    };
    // The slot as the layers show it over content of the ground's colour.
    let mut block = Vec::new();
    keyed(&bmp, d, ground, &mut block);
    let sw = (d.2 - d.0) as usize;
    for (i, k) in block.iter().enumerate() {
        let a = k >> 24;
        let ch = |shift: u32, under: u8| {
            (((k >> shift) & 0xff) + (u32::from(under) * (255 - a) + 127) / 255).min(255) as u8
        };
        let o = ((d.1 as usize + i / sw) * w as usize + d.0 as usize + i % sw) * 4;
        bmp.pixels[o..o + 4].copy_from_slice(&[
            ch(0, ground[2]),
            ch(8, ground[1]),
            ch(16, ground[0]),
            255,
        ]);
    }
    // The ink on each side: how far the pixels are from the ground in all, and how
    // many of them are coloured (a subpixel fringe) rather than grey.
    let measure = |x0: u32, x1: u32| {
        let (mut weight, mut coloured, mut inked) = (0u64, 0u32, 0u32);
        for y in 0..h {
            for x in x0..x1 {
                let o = ((y * w + x) * 4) as usize;
                let px = &bmp.pixels[o..o + 3];
                let off: Vec<i32> = (0..3)
                    .map(|c| i32::from(px[c]) - i32::from(ground[2 - c]))
                    .collect();
                let sum: i32 = off.iter().map(|v| v.abs()).sum();
                weight += sum as u64;
                inked += u32::from(sum > 0);
                let spread = off.iter().max().unwrap_or(&0) - off.iter().min().unwrap_or(&0);
                coloured += u32::from(spread > 12);
            }
        }
        (weight, inked, coloured)
    };
    let (beside, on) = (measure(0, d.0), measure(d.0, w));
    (bmp, beside, on)
}

/// Writes `target/specimen/layers-text-{light,dark}-s{1,15}.png` and prints what it measures:
/// the same two lines of text drawn beside a slot (the painter's ordinary ink, with the
/// system's subpixel masks) and on the slot's open ground (one coverage for the three
/// channels, as the front surface needs), the slot then shown over content of its ground's
/// colour. Four times enlarged. For a person to judge whether the text changes weight or
/// colour at the slot's edge.
#[test]
#[ignore = "writes pictures to look at"]
fn layers_text_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).expect("the specimen folder");
    let mut gfx = Gfx::new();
    for (name, pal, ground) in [
        ("light", &LIGHT, [0xffu8, 0xff, 0xff]),
        ("dark", &DARK, [0x1e, 0x1e, 0x1e]),
    ] {
        for (tag, scale) in [("s1", 1.0f32), ("s15", 1.5)] {
            let (bmp, beside, on) = text_sides(&mut gfx, pal, ground, scale);
            let (w, h) = (bmp.width, bmp.height);
            println!(
                "TEXT {name} {tag}: beside the slot weight {} over {} px, {} coloured | on the \
                 slot weight {} over {} px, {} coloured | weight on the slot is {:.1}% of beside",
                beside.0,
                beside.1,
                beside.2,
                on.0,
                on.1,
                on.2,
                on.0 as f64 * 100.0 / beside.0.max(1) as f64
            );
            let mut big = Bitmap::new(w * 4, h * 4);
            for y in 0..h * 4 {
                for x in 0..w * 4 {
                    let s = (((y / 4) * w + x / 4) * 4) as usize;
                    let o = ((y * w * 4 + x) * 4) as usize;
                    big.pixels[o..o + 4].copy_from_slice(&bmp.pixels[s..s + 4]);
                }
            }
            big.write_png(&out.join(format!("layers-text-{name}-{tag}.png")))
                .expect("the picture");
        }
    }
}

#[test]
fn text_on_a_slot_s_open_ground_weighs_what_it_weighs_beside_the_slot() {
    // The grey coverage laid on a slot's open ground is the mean of the subpixel mask, so the
    // ink is as heavy as the same text beside the slot (measured 100.0 to 100.1%), and none
    // of it is coloured there.
    let mut gfx = Gfx::new();
    for (pal, ground) in [(&LIGHT, [0xffu8, 0xff, 0xff]), (&DARK, [0x1e, 0x1e, 0x1e])] {
        for scale in [1.0f32, 1.5] {
            let (_, beside, on) = text_sides(&mut gfx, pal, ground, scale);
            let ratio = on.0 as f64 / beside.0.max(1) as f64;
            assert!(
                (0.98..=1.02).contains(&ratio),
                "dark {} scale {scale}: weight on the slot {:.1}% of beside",
                pal.dark,
                ratio * 100.0
            );
            assert_eq!(on.2, 0, "no coloured pixel on the slot");
        }
    }
}

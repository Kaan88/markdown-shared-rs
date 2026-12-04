#![allow(clippy::single_range_in_vec_init)] // the API takes a slice of ranges
//! The sheets a person looks at: `cargo test --release -p mdshared-ui rich_block_sheet --
//! --ignored`, then open `target/specimen/rich-block-*.png`. They use the system's fonts (`Gfx::new`),
//! not the test fonts, because the point is to judge how it looks.

use super::*;
use crate::gfx::{Gfx, Painter, Rect, Rgb};
use crate::theme::{DARK, LIGHT, Palette};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

/// The byte range of the first `needle` in `text`.
fn find(text: &str, needle: &str) -> Range<usize> {
    let i = text.find(needle).expect("the needle is in the text");
    i..i + needle.len()
}

fn outline(p: &mut Painter<'_>, r: Rect, c: Rgb) {
    let px = p.px();
    p.fill(Rect::new(r.x, r.y, r.w, px), c);
    p.fill(Rect::new(r.x, r.bottom() - px, r.w, px), c);
    p.fill(Rect::new(r.x, r.y, px, r.h), c);
    p.fill(Rect::new(r.right() - px, r.y, px, r.h), c);
}

fn sheet(g: &mut Gfx, pal: &Palette, scale: f32) -> Bitmap {
    let (w, h) = (540.0f32, 600.0f32);
    let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
    let mut p = Painter::new(&mut bmp, g, scale);
    p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
    let colors = BlockColors::from_palette(pal);
    let style = BlockStyle::new(15.0, pal.text, pal.accent);
    let mut layouts = RichLayouts::new();
    let faint = pal.line;

    // Mixed styles.
    let mixed = "Plain, bold, italic, underline, strike, large, small, mono, a link, red, marked.";
    let dark_ink = Ink::Rgb([20, 20, 20]);
    let spans = [
        Span::new(find(mixed, "bold"), RunStyle::default().bold()),
        Span::new(find(mixed, "italic"), RunStyle::default().italic()),
        Span::new(find(mixed, "underline"), RunStyle::default().underline()),
        Span::new(find(mixed, "strike"), RunStyle::default().strike()),
        Span::new(find(mixed, "large"), RunStyle::default().size(24.0)),
        Span::new(find(mixed, "small"), RunStyle::default().size(10.0)),
        Span::new(find(mixed, "mono"), RunStyle::default().mono()),
        Span::new(
            find(mixed, "a link"),
            RunStyle::default().link(1).ink(Ink::Link),
        ),
        Span::new(
            find(mixed, "red"),
            RunStyle::default().ink(Ink::Rgb([214, 60, 60])),
        ),
        Span::new(
            find(mixed, "marked"),
            RunStyle::default().highlight([255, 226, 110]).ink(dark_ink),
        ),
    ];
    let t = BlockText::new(mixed, style).spans(&spans);
    let b = layouts.layout(&mut *p.gfx, 1, 1, 240.0, scale, &t);
    outline(
        &mut p,
        Rect::new(11.5, 11.5, 241.0, b.height() + 1.0),
        faint,
    );
    draw(&mut p, &b, 12.0, 12.0, &colors, &[], None);

    // Boxes drawn between the text and the caret, and the box selected.
    let boxed = "An image \u{FFFC} in the line, and another \u{FFFC} near the end of it.";
    let (b0, b1) = (
        boxed.find('\u{FFFC}').unwrap(),
        boxed.rfind('\u{FFFC}').unwrap(),
    );
    let boxes = [
        InlineBox::new(1, b0, 36.0, 24.0),
        InlineBox::new(2, b1, 22.0, 30.0).baseline(24.0),
    ];
    let hl = [Span::new(
        0..8,
        RunStyle::default().highlight([255, 226, 110]).ink(dark_ink),
    )];
    let t = BlockText::new(boxed, style).spans(&hl).boxes(&boxes);
    let b = layouts.layout(&mut *p.gfx, 2, 1, 240.0, scale, &t);
    let top = 12.0 + 130.0;
    let sel = [b0 - 3..b0 + 3 + 6];
    draw_back(&mut p, &b, 12.0, top, &colors, &sel);
    draw_text(&mut p, &b, 12.0, top);
    for pb in b.boxes() {
        let r = Rect::new(12.0 + pb.rect.x, top + pb.rect.y, pb.rect.w, pb.rect.h);
        p.fill(r, [150, 150, 150]);
        outline(&mut p, r, [90, 90, 90]);
    }
    draw_box_selection(&mut p, &b, 12.0, top, &colors, &sel);
    draw_caret(&mut p, &b, 12.0, top, Caret::at(b1 + 3), &colors, true);

    // A selection wrapped over lines, and a caret.
    let long = "A selection that wraps across three lines of text, to see the bands tile \
                with no gap between them and no darker rows where two lines meet.";
    let t = BlockText::new(long, style);
    let b = layouts.layout(&mut *p.gfx, 3, 1, 240.0, scale, &t);
    let top = 12.0 + 220.0;
    draw(
        &mut p,
        &b,
        12.0,
        top,
        &colors,
        &[20..long.len() - 24],
        Some((Caret::at(7), true)),
    );

    // The four alignments, justified with a box in it.
    let para = "Alignment is per block. This paragraph is long enough to wrap onto several lines.";
    let mut y = 12.0;
    for (k, align) in [Align::Start, Align::Center, Align::End, Align::Justify]
        .into_iter()
        .enumerate()
    {
        let (text, boxes): (String, Vec<InlineBox>) = if align == Align::Justify {
            let s = format!("Justified with a box \u{FFFC} in it: {para}");
            let at = s.find('\u{FFFC}').unwrap();
            (s, vec![InlineBox::new(9, at, 20.0, 14.0)])
        } else {
            (para.to_string(), Vec::new())
        };
        let t = BlockText::new(&text, style.align(align)).boxes(&boxes);
        let b = layouts.layout(&mut *p.gfx, 10 + k as u64, 1, 240.0, scale, &t);
        outline(
            &mut p,
            Rect::new(279.5, y - 0.5, 241.0, b.height() + 1.0),
            faint,
        );
        draw_back(&mut p, &b, 280.0, y, &colors, &[]);
        draw_text(&mut p, &b, 280.0, y);
        for pb in b.boxes() {
            let r = Rect::new(280.0 + pb.rect.x, y + pb.rect.y, pb.rect.w, pb.rect.h);
            p.fill(r, [150, 150, 150]);
        }
        y += b.height() + 16.0;
    }

    // A caret in small and large text on one line, at both sides of the change.
    let sizes = "small BIG small";
    let sp = [Span::new(
        find(sizes, "BIG"),
        RunStyle::default().size(30.0),
    )];
    let t = BlockText::new(sizes, style).spans(&sp);
    let b = layouts.layout(&mut *p.gfx, 20, 1, f32::INFINITY, scale, &t);
    let top = 12.0 + 330.0;
    draw_text(&mut p, &b, 12.0, top);
    for c in [Caret::at(2), Caret::at(7), Caret::at(13)] {
        draw_caret(&mut p, &b, 12.0, top, c, &colors, true);
    }
    bmp
}

#[test]
#[ignore = "writes sheets for a person to look at"]
fn rich_block_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    let mut g = Gfx::new();
    for (name, pal) in [
        ("light", LIGHT),
        ("dark", DARK),
        ("hc-light", HIGH_CONTRAST_LIGHT),
        ("hc-dark", HIGH_CONTRAST_DARK),
    ] {
        for (scale, tail) in [(1.0f32, ""), (1.5, "-150")] {
            let bmp = sheet(&mut g, &pal, scale);
            bmp.write_png(&out.join(format!("rich-block-{name}{tail}.png")))
                .unwrap();
        }
    }
}

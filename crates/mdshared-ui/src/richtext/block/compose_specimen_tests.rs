#![allow(clippy::single_range_in_vec_init)] // the API takes a slice of ranges
//! The sheet for a person to look at: `cargo test --release -p mdshared-ui rich_block_acceptance_sheet --
//! --ignored`. It writes `krich-d-{light,dark,hc-light,hc-dark}[-150].png` to the directory in
//! `KRICH_D_OUT`, or under `target/specimen`. System fonts (`Gfx::new`), not the test fonts: the
//! point is to judge how it looks. Each sheet is the acceptance sheet of the piece: mixed styles,
//! two inline boxes, a selection over wrapped lines, a composing frame with a clause, a composing
//! frame with a preedit that wraps, the frame after a commit and the frame after a cancel, all
//! from the composer's own answers to scripted events.

use super::*;
use crate::gfx::{Gfx, Painter, Rect};
use crate::richtext::ime::{Composer, ImeOutcome, candidate_area};
use crate::textfield::Preedit;
use crate::theme::{DARK, LIGHT, Palette};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const BASE: &str = "Dear Aiko, the \u{FFFC} sketch is attached, and the second one \u{FFFC} follows. \
                    Please read the bold part first, the link after it, then tell me what you think";

fn outline(p: &mut Painter<'_>, r: Rect, c: crate::gfx::Rgb) {
    let px = p.px();
    p.fill(Rect::new(r.x, r.y, r.w, px), c);
    p.fill(Rect::new(r.x, r.bottom() - px, r.w, px), c);
    p.fill(Rect::new(r.x, r.y, px, r.h), c);
    p.fill(Rect::new(r.right() - px, r.y, px, r.h), c);
}

fn find(text: &str, needle: &str) -> Range<usize> {
    let i = text.find(needle).expect("in the text");
    i..i + needle.len()
}

/// One frame of the composer: the page title, the block as the state says, and the candidate
/// area the application would hand the host (outlined in the accent colour, and a mock candidate
/// list under it).
#[allow(clippy::too_many_arguments)]
fn frame(
    p: &mut Painter<'_>,
    pal: &Palette,
    layouts: &mut RichLayouts,
    text: &str,
    composer: &Composer,
    revision: u64,
    caret: usize,
    selection: &[Range<usize>],
    top: f32,
    label: &str,
) -> f32 {
    let scale = p.scale;
    let colors = BlockColors::from_palette(pal);
    let style = BlockStyle::new(15.0, pal.text, pal.accent);
    let spans = [
        Span::new(find(text, "bold part"), RunStyle::default().bold()),
        Span::new(
            find(text, "the link"),
            RunStyle::default().link(1).ink(Ink::Link),
        ),
        Span::new(find(text, "sketch"), RunStyle::default().italic()),
    ];
    let boxes: Vec<InlineBox> = text
        .match_indices('\u{FFFC}')
        .enumerate()
        .map(|(k, (i, _))| InlineBox::new(k as u64 + 1, i, 34.0, 22.0))
        .collect();
    let t = BlockText::new(text, style).spans(&spans).boxes(&boxes);
    let width = 330.0;
    let block = match composer.composition() {
        Some(c) => layouts.compose(&mut *p.gfx, 1, revision, width, scale, &t, c),
        None => layouts.layout(&mut *p.gfx, 1, revision, width, scale, &t),
    };
    p.text(
        crate::gfx::Face::Ui,
        11.0,
        12.0,
        top,
        label,
        pal.muted,
        400.0,
    );
    let y = top + 18.0;
    outline(
        p,
        Rect::new(11.5, y - 0.5, width + 1.0, block.height() + 1.0),
        pal.line,
    );
    draw_back(p, &block, 12.0, y, &colors, selection);
    draw_text(p, &block, 12.0, y);
    draw_composition(p, &block, 12.0, y, &colors);
    for pb in block.boxes() {
        let r = Rect::new(12.0 + pb.rect.x, y + pb.rect.y, pb.rect.w, pb.rect.h);
        p.fill(r, pal.field);
        outline(p, r, pal.muted);
    }
    draw_box_selection(p, &block, 12.0, y, &colors, selection);
    let c = draw_caret(p, &block, 12.0, y, Caret::at(caret), &colors, true);
    if let Some(a) = block.ime_area() {
        let a = Rect::new(12.0 + a.x, y + a.y, a.w, a.h);
        let view = Rect::new(0.0, 0.0, 420.0, 700.0);
        if let Some(area) = candidate_area(a, view) {
            // ticks just outside the area the host is given (a box would hide the underline)
            let px = p.px();
            p.fill(Rect::new(area.x - 3.0, area.y, px, area.h), pal.accent);
            p.fill(
                Rect::new(area.right() + 2.0, area.y, px, area.h),
                pal.accent,
            );
            // a mock candidate list under the area, as the system draws it beside the composition
            let list = Rect::new(area.x, area.bottom() + 2.0, 120.0, 54.0);
            p.fill(list, pal.field);
            outline(p, list, pal.line);
        }
    } else {
        let _ = c;
    }
    y + block.height() + 62.0
}

fn sheet(g: &mut Gfx, pal: &Palette, scale: f32) -> Bitmap {
    let (w, h) = (420.0f32, 880.0f32);
    let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
    let mut p = Painter::new(&mut bmp, g, scale);
    p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
    let mut layouts = RichLayouts::new();
    let mut composer = Composer::new();
    let at = BASE.find("Please").unwrap();

    // 1. A selection over wrapped lines, mixed styles, two boxes.
    let sel = [find(
        BASE,
        "attached, and the second one \u{FFFC} follows. Please",
    )];
    let mut y = frame(
        &mut p,
        pal,
        &mut layouts,
        BASE,
        &composer,
        1,
        at,
        &sel,
        8.0,
        "selection over wrapped lines",
    );

    // 2. Composing, a clause in the preedit, text after it pushed along.
    let kana = Preedit::new("にほんご".into(), Some((3, 9))).unwrap();
    assert_eq!(
        composer.preedit(Some(kana), (1, at..at)),
        ImeOutcome::Composing
    );
    y = frame(
        &mut p,
        pal,
        &mut layouts,
        BASE,
        &composer,
        1,
        at,
        &[],
        y,
        "composing: thin underline, thick clause",
    );

    // 3. A longer preedit that wraps.
    let long = Preedit::new(
        "ひらがなのぶんしょうをながくかいているところ".into(),
        Some((0, 18)),
    )
    .unwrap();
    composer.preedit(Some(long), (1, at..at));
    y = frame(
        &mut p,
        pal,
        &mut layouts,
        BASE,
        &composer,
        1,
        at,
        &[],
        y,
        "composing, a preedit that wraps",
    );

    // 4. Committed: the document has the text.
    let ImeOutcome::Committed { replace, text, .. } = composer.commit("日本語", (1, at..at))
    else {
        panic!("a commit");
    };
    layouts.end_composition();
    let mut doc = BASE.to_string();
    doc.replace_range(replace, &text);
    y = frame(
        &mut p,
        pal,
        &mut layouts,
        &doc,
        &composer,
        2,
        at + text.len(),
        &[],
        y,
        "after the commit",
    );

    // 5. Cancelled: the document is as it was.
    composer.preedit(Preedit::new("かな".into(), None), (1, at..at));
    assert!(matches!(
        composer.preedit(None, (1, at..at)),
        ImeOutcome::Ended { .. }
    ));
    layouts.end_composition();
    frame(
        &mut p,
        pal,
        &mut layouts,
        BASE,
        &composer,
        1,
        at,
        &[],
        y,
        "after a cancel",
    );
    bmp
}

#[test]
#[ignore = "writes sheets for a person to look at"]
fn rich_block_acceptance_sheet() {
    let out = match std::env::var_os("KRICH_D_OUT") {
        Some(dir) => std::path::PathBuf::from(dir),
        None => std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen"),
    };
    std::fs::create_dir_all(&out).unwrap();
    let mut g = Gfx::new();
    for (name, pal) in [
        ("light", LIGHT),
        ("dark", DARK),
        ("hc-light", HIGH_CONTRAST_LIGHT),
        ("hc-dark", HIGH_CONTRAST_DARK),
    ] {
        for (scale, tail) in [(1.0f32, ""), (1.5, "-150")] {
            sheet(&mut g, &pal, scale)
                .write_png(&out.join(format!("krich-d-{name}{tail}.png")))
                .unwrap();
        }
    }
}

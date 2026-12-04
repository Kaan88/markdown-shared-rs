//! What the tests of the high-contrast selection share: the palettes it is tried under, a pixel
//! reader, and the check that a selection is drawn the Windows way. Nothing here depends on a
//! font's pixel widths: a selection is found by drawing the same thing with and without it.

use crate::cover::contrast;
use crate::gfx::Rgb;
use crate::theme::Palette;
use crate::tokens::{
    HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT, HighlightPair, SystemColors, Tokens, highlight_pair,
};
use mdshared_text::Bitmap;

/// The ratio selected text must reach against the highlight.
pub(crate) const READABLE: f32 = 4.5;

pub(crate) fn px(bmp: &Bitmap, x: i32, y: i32) -> Rgb {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// The two contrast palettes of the toolkit and three the system's themes could give (a black
/// one, a white one and a coloured one), each with the flag a caller passes for it.
pub(crate) fn contrast_palettes() -> Vec<(&'static str, Palette, bool)> {
    let system = |window: Rgb, text: Rgb, highlight: Rgb, highlight_text: Rgb| {
        Tokens::from_system_colors(&SystemColors {
            window,
            window_text: text,
            highlight,
            highlight_text,
            hot_light: [255, 255, 0],
            gray_text: [0, 255, 0],
            button_face: window,
            button_text: text,
        })
        .palette
    };
    vec![
        ("hc-light", HIGH_CONTRAST_LIGHT, false),
        ("hc-dark", HIGH_CONTRAST_DARK, false),
        (
            "system-black",
            system([0; 3], [255; 3], [26, 235, 255], [0; 3]),
            true,
        ),
        (
            "system-white",
            system([255; 3], [0; 3], [55, 0, 110], [255; 3]),
            true,
        ),
        (
            "system-night",
            system([0, 0, 64], [255, 255, 255], [255, 255, 0], [0, 0, 64]),
            true,
        ),
    ]
}

/// The pair under `pal`, which must be there.
pub(crate) fn pair(pal: &Palette, flag: bool) -> HighlightPair {
    highlight_pair(pal, flag).expect("a contrast palette gives a pair")
}

/// What `selected` and `plain`, the same drawing with and without the selection, say about a
/// selection drawn in `hl`: that something differs, that every pixel that does lies between the
/// fill and the text colour on each channel (the fill is opaque, the glyphs are the highlight
/// text over it, and nothing of the old ink or of the ground shows through), that the fill is
/// there in plenty, and that the strongest glyph pixel reads against the fill at 4.5:1.
/// Returns the pixels that differ.
pub(crate) fn check_selection(
    selected: &Bitmap,
    plain: &Bitmap,
    hl: HighlightPair,
    what: &str,
) -> Vec<(i32, i32)> {
    assert_eq!(
        (selected.width, selected.height),
        (plain.width, plain.height)
    );
    let mut diff = Vec::new();
    for y in 0..selected.height as i32 {
        for x in 0..selected.width as i32 {
            if px(selected, x, y) != px(plain, x, y) {
                diff.push((x, y));
            }
        }
    }
    assert!(!diff.is_empty(), "{what}: the selection drew nothing");
    let mut fill_pixels = 0;
    let mut strongest = (hl.fill, 0.0f32);
    for &(x, y) in &diff {
        let c = px(selected, x, y);
        for i in 0..3 {
            // The glyph blend may land a step or two beyond the fill at the faintest edge.
            let (lo, hi) = (
                hl.fill[i].min(hl.text[i]).saturating_sub(3),
                hl.fill[i].max(hl.text[i]).saturating_add(3),
            );
            assert!(
                (lo..=hi).contains(&c[i]),
                "{what}: pixel {x},{y} is {c:?}, outside fill {:?} to text {:?}",
                hl.fill,
                hl.text
            );
        }
        if c.iter().zip(hl.fill).all(|(a, b)| a.abs_diff(b) <= 3) {
            fill_pixels += 1;
        }
        let d = contrast(c, hl.fill);
        if d > strongest.1 {
            strongest = (c, d);
        }
    }
    assert!(
        fill_pixels * 3 > diff.len(),
        "{what}: only {fill_pixels} of {} changed pixels are the fill",
        diff.len()
    );
    assert!(
        strongest.1 >= READABLE,
        "{what}: the strongest glyph pixel {:?} reads at {:.2}:1 against {:?}",
        strongest.0,
        strongest.1,
        hl.fill
    );
    diff
}

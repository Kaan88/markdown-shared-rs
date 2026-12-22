//! Pixel tests of characters drawn with what joined them, and their sheet.

use super::*;
use crate::gfx::{Gfx, Painter, Rect, Rgb};
use crate::theme::{DARK, LIGHT};
use mdshared_term::Screen;
use mdshared_text::Bitmap;

const COLS: usize = 6;

/// The picture of `text` on a row of six cells.
fn drawn(font: &mut CellFont, text: &str) -> Bitmap {
    let m = Metrics::fixed(14.0, 1.0, 9.0, 18.0);
    let mut s = Screen::new(COLS, 1, 0);
    s.feed(text.as_bytes());
    let (mut bmp, mut gfx) = (Bitmap::new(54, 18), Gfx::new());
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    draw_screen(
        &mut p,
        font,
        &Scheme::from_palette(&LIGHT),
        &m,
        Rect::new(0.0, 0.0, 54.0, 18.0),
        &s,
        None,
        View::new().focused(false).cursor_shown(false),
    );
    bmp
}

/// The columns of cells with ink in them.
fn inked(b: &Bitmap) -> Vec<usize> {
    let back = Scheme::from_palette(&LIGHT).background;
    let px = |x: usize, y: usize| -> Rgb {
        let o = (y * b.width as usize + x) * 4;
        [b.pixels[o + 2], b.pixels[o + 1], b.pixels[o]]
    };
    (0..COLS)
        .filter(|c| (c * 9..c * 9 + 9).any(|x| (0..18).any(|y| px(x, y) != back)))
        .collect()
}

#[test]
fn a_mark_is_drawn_on_its_character_and_nowhere_else() {
    let mut font = CellFont::new();
    let (plain, marked) = (drawn(&mut font, "e"), drawn(&mut font, "e\u{301}"));
    assert_ne!(plain.pixels, marked.pixels);
    assert_eq!(inked(&marked), [0]);
    // The letter after it is where it would be without the mark.
    assert_eq!(inked(&drawn(&mut font, "e\u{301} x")), [0, 2]);
    // Bold is another shape than regular, and the plain letter is still the plain letter.
    let bold = drawn(&mut font, "\x1b[1me\u{301}");
    assert_ne!(bold.pixels, marked.pixels);
    assert_eq!(drawn(&mut font, "e").pixels, plain.pixels);
}

#[test]
fn joined_emoji_stay_in_their_two_cells_whether_the_fonts_have_the_picture_or_not() {
    let mut font = CellFont::new();
    for text in [
        "\u{1f44d}\u{1f3fd}",
        "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
        // No font has a picture for this one.
        "\u{1f697}\u{200d}\u{1f34e}\u{200d}\u{1f697}\u{200d}\u{1f34e}",
    ] {
        let b = drawn(&mut font, &format!("  {text}"));
        let cells = inked(&b);
        assert!(
            cells.iter().all(|c| (1..=4).contains(c)),
            "{text:?} in {cells:?}"
        );
    }
}

#[test]
fn a_letter_with_a_sign_beside_it_is_drawn_smaller_and_not_over_its_neighbours() {
    let mut font = CellFont::new();
    // Tamil and Bengali `kaa`, two and nearly three cells wide, in the third cell of nine pixels.
    for text in ["\u{b95}\u{bbe}", "\u{995}\u{9be}"] {
        let b = drawn(&mut font, &format!("  {text}"));
        let back = drawn(&mut font, "");
        let columns: Vec<usize> = (0..54)
            .filter(|x| {
                (0..18).any(|y| {
                    let o = (y * 54 + x) * 4;
                    b.pixels[o..o + 3] != back.pixels[o..o + 3]
                })
            })
            .collect();
        assert!(!columns.is_empty());
        // Not half a cell over on either side.
        assert!(
            columns.iter().all(|x| (18 - 4..27 + 4).contains(x)),
            "{text:?} in {columns:?}"
        );
    }
}

#[test]
fn a_mark_that_takes_no_room_does_not_make_a_wide_letter_smaller() {
    let mut font = CellFont::new();
    let height = |b: &Bitmap, from: usize| {
        let ink = |y: usize| {
            (from * 9..54).any(|x| {
                let o = (y * 54 + x) * 4;
                b.pixels[o..o + 3] != b.pixels[(17 * 54 + 53) * 4..][..3]
            })
        };
        (0..18).filter(|y| ink(*y)).count()
    };
    // Malayalam and Tamil `nna` with the sign that takes the vowel away, above the letter; and
    // a letter that ends in a joiner.
    for (letter, mark) in [
        ("\u{d23}", "\u{d4d}"),
        ("\u{ba3}", "\u{bcd}"),
        ("\u{dc1}", "\u{dca}\u{200d}"),
    ] {
        let plain = height(&drawn(&mut font, &format!("  {letter}")), 0);
        let marked = height(&drawn(&mut font, &format!("  {letter}{mark}")), 0);
        assert!(marked >= plain, "{letter:?}: {marked} against {plain}");
    }
}

#[test]
fn characters_with_marks_are_shaped_once_and_counted() {
    let mut font = CellFont::new();
    let before = font.shaped_len();
    let first = drawn(&mut font, "e\u{301}e\u{301}");
    let n = font.shaped_len();
    assert_eq!(n, before + 1);
    assert_eq!(drawn(&mut font, "e\u{301}e\u{301}").pixels, first.pixels);
    assert_eq!(font.shaped_len(), n);
}

/// The sheet: accents, scripts whose signs join, and emoji, light and dark, each line with a bar
/// that must stand in one column. `cargo test -p mdshared-ui --features term cluster_sheet --
/// --ignored`, then open the PNGs under `target/specimen`.
#[test]
#[ignore]
fn cluster_sheet() {
    // Each is filled up to 24 cells.
    let lines = [
        "cafe\u{301} n\u{303} o\u{308} a\u{323}\u{302}",
        "\u{e01}\u{e34}\u{e19}\u{e02}\u{e49}\u{e32}\u{e27} \u{995}\u{9c1} \u{915}\u{94d}\u{937}",
        "\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af} \u{d55c}\u{ae00}",
        "\u{1f44d}\u{1f44d}\u{1f3fd}\u{1f44d}\u{1f3ff}",
        "\u{2764} \u{2764}\u{fe0f} \u{1f5a5} \u{1f5a5}\u{fe0f} 1\u{fe0f}\u{20e3}",
        "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} \u{2764}\u{fe0f}\u{200d}\u{1f525} \u{1f469}\u{1f3fd}\u{200d}\u{1f4bb}",
        "\u{1f937}\u{200d}\u{2642}\u{fe0f}\u{1f468}\u{200d}\u{2695}\u{fe0f}\u{1f3f4}\u{200d}\u{2620}\u{fe0f}\u{1f3f3}\u{fe0f}\u{200d}\u{26a7}\u{fe0f}\u{1f441}\u{fe0f}\u{200d}\u{1f5e8}\u{fe0f}",
        "a\u{1ab0}b a\u{20dd}b \u{995}\u{9be} \u{b95}\u{bbe} \u{995}\u{995} \u{b95}\u{b95}",
        "\u{dbd}\u{d9a}\u{dca}\u{200d}\u{dc2}\u{dca}\u{200d}\u{dba}\u{dba} \u{dc1}\u{dca}\u{200d}\u{dbb}\u{dd3} \u{915}\u{94d}\u{200d}\u{937} \u{d23}\u{d4d}\u{d23} \u{ba3}\u{bcd}\u{ba3}",
    ];
    for (scale, file) in [(1.0, "clusters.png"), (1.5, "clusters-150.png")] {
        let mut font = CellFont::new();
        let m = font.metrics(16.0, scale);
        let (w, h) = (26.0 * m.cell_w(), lines.len() as f32 * m.cell_h());
        let mut bmp = Bitmap::new((w * scale).ceil() as u32, (2.0 * h * scale).ceil() as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (i, pal) in [LIGHT, DARK].iter().enumerate() {
            let mut s = Screen::new(26, lines.len(), 0);
            for (row, text) in lines.iter().enumerate() {
                s.feed(format!("\x1b[{};1H{text}", row + 1).as_bytes());
                let pad = 24 - s.cursor().col;
                s.feed(format!("{}|", " ".repeat(pad)).as_bytes());
            }
            draw_screen(
                &mut p,
                &mut font,
                &Scheme::from_palette(pal),
                &m,
                Rect::new(0.0, i as f32 * h, w, h),
                &s,
                None,
                View::new().cursor_shown(false),
            );
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}

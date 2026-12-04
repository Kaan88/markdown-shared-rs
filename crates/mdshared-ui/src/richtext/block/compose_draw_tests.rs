#![allow(clippy::single_range_in_vec_init)] // the API takes a slice of ranges
//! The marks of a preedit on a drawn page: where the thin and the thick underline are, how many
//! device pixels thick, and that nothing is drawn for a block that is not composed.

use super::support::*;
use super::*;
use crate::gfx::{Gfx, Painter, Rgb};
use crate::textfield::Preedit;
use mdshared_text::Bitmap;
use std::rc::Rc;

const MAGENTA: Rgb = [255, 0, 255];
const SEL: Rgb = [220, 30, 30];
const TEXT: &str = "hello world, a line";

fn colors() -> BlockColors {
    BlockColors::new(SEL, [0, 0, 255]).with_preedit(MAGENTA)
}

fn at(bmp: &Bitmap, x: i32, y: i32) -> Rgb {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

fn render(g: &mut Gfx, block: &RichBlock, scale: f32, sel: &[Range<usize>]) -> Bitmap {
    let mut bmp = Bitmap::new((300.0 * scale) as u32, (100.0 * scale) as u32);
    bmp.pixels.fill(255);
    let mut p = Painter::new(&mut bmp, g, scale);
    draw(&mut p, block, 10.0, 10.0, &colors(), sel, None);
    bmp
}

fn magenta_rows(bmp: &Bitmap, x: i32) -> Vec<i32> {
    (0..bmp.height as i32)
        .filter(|&y| at(bmp, x, y) == MAGENTA)
        .collect()
}

fn compose(
    g: &mut Gfx,
    cursor: Option<(usize, usize)>,
    scale: f32,
) -> (Rc<RichBlock>, RichLayouts) {
    let mut l = RichLayouts::new();
    let comp = Composition::new(1, 5..5, Preedit::new("abc".into(), cursor).unwrap());
    let b = l.compose(g, 1, 1, 280.0, scale, &BlockText::new(TEXT, style()), &comp);
    (b, l)
}

#[test]
fn the_thin_underline_spans_the_preedit_and_the_clause_has_a_thick_one() {
    let mut g = gfx();
    for scale in [1.0f32, 1.5] {
        let thin = (scale.round() as i32).max(1);
        let thick = ((2.0 * scale).round() as i32).max(thin + 1);
        let (whole, _) = compose(&mut g, None, scale);
        let (clause, _) = compose(&mut g, Some((1, 3)), scale);
        let (w, c) = (whole.ime_area().unwrap(), clause.ime_area().unwrap());
        let bmp = render(&mut g, &clause, scale, &[]);
        let dev = |v: f32| ((10.0 + v) * scale).round() as i32;
        // every magenta pixel is under the preedit, below the baseline, inside the line
        let line = &clause.lines()[0];
        let mut xs = Vec::new();
        for y in 0..bmp.height as i32 {
            for x in 0..bmp.width as i32 {
                if at(&bmp, x, y) == MAGENTA {
                    xs.push(x);
                    assert!(y > dev(line.baseline), "{y} is under the baseline");
                    assert!(y < dev(line.top + line.height) + 1);
                }
            }
        }
        assert!(!xs.is_empty(), "scale {scale}: nothing drawn");
        let (lo, hi) = (*xs.iter().min().unwrap(), *xs.iter().max().unwrap());
        assert!(
            (lo - dev(w.x)).abs() <= 1,
            "starts with the preedit: {lo} {}",
            dev(w.x)
        );
        assert!(
            (hi + 1 - dev(w.right())).abs() <= 1,
            "ends with it: {hi} {}",
            dev(w.right())
        );
        // a column over the clause is thick, one over the rest of the preedit is thin
        let in_clause = dev(c.x + c.w / 2.0);
        let outside = dev(w.x + (c.x - w.x) / 2.0);
        assert_eq!(
            magenta_rows(&bmp, in_clause).len() as i32,
            thick,
            "scale {scale}"
        );
        assert_eq!(
            magenta_rows(&bmp, outside).len() as i32,
            thin,
            "scale {scale}"
        );
        // and they start on the same row: the thick one grows downward
        assert_eq!(
            magenta_rows(&bmp, in_clause)[0],
            magenta_rows(&bmp, outside)[0]
        );
        // a caret only (no clause) is thin all along
        let (caret_only, _) = compose(&mut g, Some((2, 2)), scale);
        let bmp = render(&mut g, &caret_only, scale, &[]);
        assert_eq!(magenta_rows(&bmp, in_clause).len() as i32, thin);
    }
}

#[test]
fn a_block_that_is_not_composed_draws_no_marks_and_the_selection_is_in_the_documents_offsets() {
    let mut g = gfx();
    let plain = shaped(&mut g, TEXT, 280.0);
    let bmp = render(&mut g, &plain, 1.0, &[]);
    assert!((0..300).all(|x| magenta_rows(&bmp, x).is_empty()));
    // a selection of the document's first five bytes tints nothing of the preedit that follows
    let (c, _) = compose(&mut g, None, 1.0);
    let bmp = render(&mut g, &c, 1.0, &[0..5]);
    let area = c.ime_area().unwrap();
    let probe_y = (10.0f32 + c.lines()[0].top).round() as i32 + 1;
    let inside_selection = (10.0f32 + c.caret_rect(Caret::at(2)).x).round() as i32;
    let over_preedit = (10.0f32 + area.x + area.w / 2.0).round() as i32;
    assert_ne!(
        at(&bmp, inside_selection, probe_y),
        [255, 255, 255],
        "the selection tints"
    );
    assert_eq!(
        at(&bmp, over_preedit, probe_y),
        [255, 255, 255],
        "and stops before the preedit"
    );
    // a selection that covers the replaced place and the text after it covers the preedit too
    let bmp = render(&mut g, &c, 1.0, &[0..TEXT.len()]);
    assert_ne!(at(&bmp, over_preedit, probe_y), [255, 255, 255]);
    // a painter at another scale draws nothing (the block was shaped for 1)
    let bmp = render(&mut g, &c, 1.0, &[]);
    let mut other = Bitmap::new(450, 150);
    other.pixels.fill(255);
    let mut p = Painter::new(&mut other, &mut g, 1.5);
    draw_composition(&mut p, &c, 10.0, 10.0, &colors());
    assert!((0..450).all(|x| magenta_rows(&other, x).is_empty()));
    drop(bmp);
}

#[test]
fn high_contrast_draw_keeps_the_composition_after_selected_text() {
    let mut g = gfx();
    let (block, _) = compose(&mut g, Some((1, 3)), 1.0);
    let colors = colors().high_contrast(&crate::theme::LIGHT, true);
    let selection = [0..TEXT.len()];
    let mut actual = Bitmap::new(300, 100);
    let mut expected = Bitmap::new(300, 100);
    actual.pixels.fill(255);
    expected.pixels.fill(255);
    draw(
        &mut Painter::new(&mut actual, &mut g, 1.0),
        &block,
        10.0,
        10.0,
        &colors,
        &selection,
        None,
    );
    let mut p = Painter::new(&mut expected, &mut g, 1.0);
    draw_back(&mut p, &block, 10.0, 10.0, &colors, &selection);
    draw_text_selected(&mut p, &block, 10.0, 10.0, &colors, &selection);
    draw_composition(&mut p, &block, 10.0, 10.0, &colors);
    assert_eq!(actual.pixels, expected.pixels);
    assert!((0..300).any(|x| !magenta_rows(&actual, x).is_empty()));
}

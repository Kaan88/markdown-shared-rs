//! Tests for [`lines`], [`draw_decorations`] and [`inline_boxes`]. Nothing here reads a glyph's
//! width: every place comes from the layout's own metrics, and the pixels are compared with
//! other pixels of the same layout.

use super::*;
use crate::gfx::{Gfx, Painter};
use mdshared_text::Bitmap;
use parley::{
    Alignment, AlignmentOptions, FontFamily, InlineBox, InlineBoxKind, LayoutContext, StyleProperty,
};

const INK: Brush = [190, 20, 40, 255];
const PAGE: [u8; 3] = [250, 250, 250];
const FAMILY: &str = "Segoe UI, Noto Sans, DejaVu Sans, sans-serif";

/// A layout of `text` at `size` logical px for a painter of `scale`, in one colour, with
/// whatever `add` pushes (decorations, boxes), wrapped at `wrap` logical px if given.
fn layout(
    text: &str,
    size: f32,
    scale: f32,
    wrap: Option<f32>,
    add: impl FnOnce(&mut parley::RangedBuilder<'_, Brush>),
) -> Layout<Brush> {
    let mut fonts = mdshared_text::shared_fonts();
    let mut cx = LayoutContext::<Brush>::new();
    let mut b = cx.ranged_builder(&mut fonts, text, 1.0, true);
    b.push_default(StyleProperty::FontFamily(FontFamily::from(FAMILY)));
    b.push_default(StyleProperty::FontSize(size * scale));
    b.push_default(StyleProperty::Brush(INK));
    add(&mut b);
    let mut layout = b.build(text);
    layout.break_all_lines(wrap.map(|w| w * scale));
    layout.align(Alignment::Start, AlignmentOptions::default());
    layout
}

fn plain(text: &str, scale: f32) -> Layout<Brush> {
    layout(text, 16.0, scale, None, |_| {})
}

struct Rig {
    bmp: Bitmap,
    gfx: Gfx,
    scale: f32,
}

impl Rig {
    fn new(scale: f32) -> Rig {
        let mut bmp = Bitmap::new((320.0 * scale) as u32, (80.0 * scale) as u32);
        bmp.clear(PAGE);
        Rig {
            bmp,
            gfx: Gfx::new(),
            scale,
        }
    }

    fn painter(&mut self) -> Painter<'_> {
        Painter::new(&mut self.bmp, &mut self.gfx, self.scale)
    }

    fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let o = (y as usize * self.bmp.width as usize + x as usize) * 4;
        let p = &self.bmp.pixels[o..o + 4];
        [p[2], p[1], p[0]]
    }
}

/// The pixels of `layout` drawn at `(x, y)` with `rich_text`, then (when `decorate`) its
/// decorations, on a page of `PAGE`.
fn drawn(layout: &Layout<Brush>, scale: f32, at: (f32, f32), decorate: bool) -> Rig {
    let mut rig = Rig::new(scale);
    let mut p = rig.painter();
    p.rich_text(layout, at.0, at.1);
    if decorate {
        draw_decorations(&mut p, layout, at.0, at.1);
    }
    rig
}

/// The rows (device px) where `a` and `b` differ, and the columns of the differences.
fn differing(a: &Rig, b: &Rig) -> (Vec<u32>, Vec<u32>) {
    let (mut rows, mut cols) = (Vec::new(), Vec::new());
    for y in 0..a.bmp.height() {
        for x in 0..a.bmp.width {
            if a.pixel(x, y) != b.pixel(x, y) {
                if !rows.contains(&y) {
                    rows.push(y);
                }
                if !cols.contains(&x) {
                    cols.push(x);
                }
            }
        }
    }
    (rows, cols)
}

trait Height {
    fn height(&self) -> u32;
}

impl Height for Bitmap {
    fn height(&self) -> u32 {
        (self.pixels.len() / 4 / self.width as usize) as u32
    }
}

fn baseline(layout: &Layout<Brush>) -> f32 {
    layout.lines().next().expect("a line").metrics().baseline
}

#[test]
fn lines_equals_layout_lines_for_the_same_layout() {
    for scale in [1.0, 1.5] {
        let text = "a wrapped paragraph of several words, long enough to take more than one line";
        let l = layout(text, 15.0, scale, Some(120.0), |_| {});
        let got = lines(&l, text, scale);
        assert!(got.len() > 1, "the paragraph wraps: {}", got.len());
        assert_eq!(got, layout_lines(&l, text, scale));
        assert_eq!(got.first().map(|l| l.range.start), Some(0));
        assert_eq!(got.last().map(|l| l.range.end), Some(text.len()));
    }
}

#[test]
fn lines_of_nonsense_are_empty_or_fit_the_text() {
    let l = plain("hello", 1.0);
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(lines(&l, "hello", scale).is_empty(), "scale {scale}");
    }
    // Another text: no panic, and whatever comes back lies in that text.
    let got = lines(&l, "hé", 1.0);
    for line in &got {
        assert!(
            "hé".get(line.range.clone()).is_some(),
            "{:?} is not in the text",
            line.range
        );
    }
    assert!(lines(&l, "", 1.0).len() <= 1);
}

#[test]
fn rich_text_draws_no_decoration_of_its_own() {
    for scale in [1.0, 1.5] {
        let text = "underlined and struck";
        let with = layout(text, 16.0, scale, None, |b| {
            b.push(StyleProperty::Underline(true), 0..10);
            b.push(StyleProperty::Strikethrough(true), 11..text.len());
        });
        let without = plain(text, scale);
        let (a, b) = (
            drawn(&with, scale, (3.0, 4.0), false),
            drawn(&without, scale, (3.0, 4.0), false),
        );
        assert!(a.bmp.pixels == b.bmp.pixels, "scale {scale}");
    }
}

#[test]
fn draw_decorations_puts_a_one_device_px_underline_at_baseline_plus_two_in_the_run_colour() {
    for scale in [1.0, 1.5] {
        let text = "underlined";
        let with = layout(text, 16.0, scale, None, |b| {
            b.push(StyleProperty::Underline(true), 0..text.len());
        });
        let without = plain(text, scale);
        let at = (3.3, 5.7);
        let a = drawn(&with, scale, at, true);
        let b = drawn(&without, scale, at, true);
        let (rows, cols) = differing(&a, &b);
        let top = (at.1 * scale).round() as u32;
        let want = top + baseline(&with).round() as u32 + 2;
        assert_eq!(rows, vec![want], "scale {scale}: one row, baseline + 2");
        // The run's colour, whole, on every pixel of the line.
        for &x in &cols {
            assert_eq!(a.pixel(x, want), [INK[0], INK[1], INK[2]], "x {x}");
        }
        // As long as the run's advance: no gaps along it.
        let (first, last) = (cols[0], *cols.last().expect("a column"));
        assert_eq!(cols.len() as u32, last - first + 1, "one unbroken line");
        let run_advance: f32 = with
            .lines()
            .flat_map(|l| l.items())
            .filter_map(|i| match i {
                PositionedLayoutItem::GlyphRun(r) => Some(r.advance()),
                _ => None,
            })
            .sum();
        assert!(
            ((last - first + 1) as f32 - run_advance).abs() <= 1.5,
            "{} against {run_advance}",
            last - first + 1
        );
    }
}

#[test]
fn draw_decorations_strikes_at_three_tenths_of_the_size_above_the_baseline() {
    for scale in [1.0, 1.5] {
        let text = "struck out";
        let with = layout(text, 16.0, scale, None, |b| {
            b.push(StyleProperty::Strikethrough(true), 0..text.len());
        });
        let without = plain(text, scale);
        let a = drawn(&with, scale, (2.0, 6.0), true);
        let b = drawn(&without, scale, (2.0, 6.0), true);
        let (rows, _) = differing(&a, &b);
        let top = (6.0 * scale).round();
        let size = 16.0 * scale;
        let want = top + (baseline(&with).round() - 0.3 * size).round();
        assert_eq!(rows, vec![want as u32], "scale {scale}");
        assert!((want as u32) < top as u32 + baseline(&with).round() as u32 + 2);
    }
}

#[test]
fn a_decoration_keeps_to_its_run_and_its_own_colour() {
    let text = "plain struck plain";
    let blue: Brush = [20, 60, 220, 255];
    let l = layout(text, 16.0, 1.0, None, |b| {
        b.push(StyleProperty::Brush(blue), 6..12);
        b.push(StyleProperty::Strikethrough(true), 6..12);
    });
    let rig = drawn(&l, 1.0, (0.0, 4.0), true);
    let plain_rig = drawn(&l, 1.0, (0.0, 4.0), false);
    let (rows, cols) = differing(&rig, &plain_rig);
    assert_eq!(rows.len(), 1);
    for &x in &cols {
        assert_eq!(rig.pixel(x, rows[0]), [20, 60, 220], "x {x}");
    }
    // Neither the text before the run nor the text after it is struck.
    let runs = super::super::runs(&l);
    let struck = runs.iter().find(|r| r.range.start == 6).expect("the run");
    assert!(cols[0] as f32 >= struck.rect.x - 1.5);
    assert!((*cols.last().expect("a column") as f32) <= struck.rect.right() + 1.5);
}

#[test]
fn a_layout_without_decorations_draws_nothing_with_draw_decorations() {
    let l = plain("nothing is underlined here", 1.0);
    let mut rig = Rig::new(1.0);
    let before = rig.bmp.pixels.clone();
    draw_decorations(&mut rig.painter(), &l, 3.0, 3.0);
    assert!(rig.bmp.pixels == before);
}

#[test]
fn draw_decorations_obeys_the_clip_the_offset_and_nonsense_places() {
    let text = "clipped line";
    let l = layout(text, 16.0, 1.0, None, |b| {
        b.push(StyleProperty::Underline(true), 0..text.len());
    });
    let full = drawn(&l, 1.0, (4.0, 4.0), true);
    let page = drawn(&l, 1.0, (4.0, 4.0), false);
    let (rows, cols) = differing(&full, &page);
    let (row, mid) = (rows[0], cols[cols.len() / 2]);
    // Clipped to a window that leaves the underline's row out: nothing of it.
    let mut rig = Rig::new(1.0);
    {
        let mut p = rig.painter();
        p.clip(Rect::new(0.0, 0.0, 320.0, row as f32));
        p.rich_text(&l, 4.0, 4.0);
        draw_decorations(&mut p, &l, 4.0, 4.0);
    }
    assert_eq!(rig.pixel(mid, row), PAGE);
    // Clipped to a window of the first columns only: cut at its edge.
    let mut rig = Rig::new(1.0);
    {
        let mut p = rig.painter();
        p.clip(Rect::new(0.0, 0.0, mid as f32, 80.0));
        draw_decorations(&mut p, &l, 4.0, 4.0);
    }
    assert_eq!(rig.pixel(mid - 1, row), [INK[0], INK[1], INK[2]]);
    assert_eq!(rig.pixel(mid, row), PAGE);
    // Moved by the painter's offset: the same line, ten px lower.
    let mut rig = Rig::new(1.0);
    {
        let mut p = rig.painter();
        p.offset(0.0, 10.0);
        draw_decorations(&mut p, &l, 4.0, 4.0);
    }
    assert_eq!(rig.pixel(mid, row + 10), [INK[0], INK[1], INK[2]]);
    assert_eq!(rig.pixel(mid, row), PAGE);
    // Places that are not numbers draw nothing.
    for (x, y) in [
        (f32::NAN, 1.0),
        (1.0, f32::INFINITY),
        (f32::NEG_INFINITY, 0.0),
    ] {
        let mut rig = Rig::new(1.0);
        let before = rig.bmp.pixels.clone();
        draw_decorations(&mut rig.painter(), &l, x, y);
        assert!(rig.bmp.pixels == before, "{x} {y}");
    }
}

#[test]
fn a_raised_run_takes_its_decoration_with_it() {
    let text = "base raised";
    let raised: Brush = [INK[0], INK[1], INK[2], mdshared_text::text::RAISED];
    let l = layout(text, 16.0, 1.0, None, |b| {
        b.push(StyleProperty::Brush(raised), 5..text.len());
        b.push(StyleProperty::Underline(true), 5..text.len());
    });
    let flat = layout(text, 16.0, 1.0, None, |b| {
        b.push(StyleProperty::Underline(true), 5..text.len());
    });
    let (a, b) = (
        drawn(&l, 1.0, (0.0, 4.0), true),
        drawn(&flat, 1.0, (0.0, 4.0), true),
    );
    let row_of = |rig: &Rig, base: &Rig| differing(rig, base).0;
    let none = drawn(&l, 1.0, (0.0, 4.0), false);
    let none_flat = drawn(&flat, 1.0, (0.0, 4.0), false);
    let (ra, rb) = (row_of(&a, &none), row_of(&b, &none_flat));
    assert_eq!((ra.len(), rb.len()), (1, 1));
    // 0.4 of the size, rounded, higher.
    assert_eq!(rb[0] - ra[0], (0.4_f32 * 16.0).round() as u32);
}

#[test]
fn inline_boxes_report_each_box_in_logical_px_at_scale_1_5() {
    let scale = 1.5;
    let text = "ab cd";
    let l = layout(text, 16.0, scale, None, |b| {
        b.push_inline_box(InlineBox {
            id: 7,
            kind: InlineBoxKind::InFlow,
            index: 2,
            width: 20.0 * scale,
            height: 12.0 * scale,
            baseline: None,
            vertical_align: Default::default(),
        });
        b.push_inline_box(InlineBox {
            id: 9,
            kind: InlineBoxKind::InFlow,
            index: 5,
            width: 8.0 * scale,
            height: 8.0 * scale,
            baseline: None,
            vertical_align: Default::default(),
        });
    });
    let boxes = inline_boxes(&l, scale);
    assert_eq!(boxes.iter().map(|b| b.id).collect::<Vec<_>>(), vec![7, 9]);
    assert!((boxes[0].rect.w - 20.0).abs() < 0.01 && (boxes[0].rect.h - 12.0).abs() < 0.01);
    assert!((boxes[1].rect.w - 8.0).abs() < 0.01 && (boxes[1].rect.h - 8.0).abs() < 0.01);
    assert!(boxes[1].rect.x > boxes[0].rect.right(), "{boxes:?}");
    // The same layout read at scale 1 gives numbers 1.5 times as large: divided, not guessed.
    let raw = inline_boxes(&l, 1.0);
    assert!((raw[0].rect.w - 30.0).abs() < 0.01);
    for scale in [0.0, f32::NAN, -2.0] {
        assert!(inline_boxes(&l, scale).is_empty());
    }
}

#[test]
fn a_box_in_the_middle_of_a_run_keeps_the_stops_after_it_past_the_box() {
    let text = "abcd";
    let l = layout(text, 16.0, 1.0, None, |b| {
        b.push_inline_box(InlineBox {
            id: 1,
            kind: InlineBoxKind::InFlow,
            index: 2,
            width: 40.0,
            height: 10.0,
            baseline: None,
            vertical_align: Default::default(),
        });
    });
    let boxes = inline_boxes(&l, 1.0);
    let got = lines(&l, text, 1.0);
    assert_eq!(got.len(), 1);
    let stops = &got[0].stops;
    assert_eq!(stops.len(), 5);
    assert!(stops.windows(2).all(|w| w[0] <= w[1]), "{stops:?}");
    let right = boxes[0].rect.right();
    assert!(
        stops[3] >= right - 0.01,
        "{stops:?} against the box {boxes:?}"
    );
    assert!(stops[4] >= stops[3]);
    assert!(stops[2] <= boxes[0].rect.x + 0.01 || stops[2] >= right - 0.01);
}

#[test]
fn a_line_holding_only_a_box_gives_lines_without_panicking() {
    for text in ["", "x"] {
        let l = layout(text, 16.0, 1.0, None, |b| {
            b.push_inline_box(InlineBox {
                id: 3,
                kind: InlineBoxKind::InFlow,
                index: 0,
                width: 30.0,
                height: 14.0,
                baseline: None,
                vertical_align: Default::default(),
            });
        });
        let got = lines(&l, text, 1.0);
        for line in &got {
            assert_eq!(
                line.stops.len(),
                text[line.range.clone()].chars().count() + 1
            );
        }
        assert_eq!(inline_boxes(&l, 1.0).len(), 1);
    }
}

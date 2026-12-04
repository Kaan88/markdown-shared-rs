#![allow(clippy::reversed_empty_ranges, clippy::type_complexity)] // reversed and huge ranges are what is tested
//! A block with an input method's preedit in it: the text after the caret moves along, every
//! answer is in the document's offsets, and the composition's area holds the caret. Positions
//! are compared with each other, never with a font's own widths.

use super::support::*;
use super::*;
use crate::gfx::Gfx;
use crate::textfield::Preedit;
use std::rc::Rc;

const TEXT: &str = "hello brave world";

fn pre(text: &str, cursor: Option<(usize, usize)>) -> Preedit {
    Preedit::new(text.into(), cursor).expect("a preedit")
}

fn plain(g: &mut Gfx, text: &str, width: f32, scale: f32) -> Rc<RichBlock> {
    RichLayouts::new().layout(g, 1, 1, width, scale, &BlockText::new(text, style()))
}

fn composed(
    g: &mut Gfx,
    text: &str,
    replace: Range<usize>,
    p: Preedit,
    width: f32,
    scale: f32,
) -> Rc<RichBlock> {
    RichLayouts::new().compose(
        g,
        1,
        1,
        width,
        scale,
        &BlockText::new(text, style()),
        &Composition::new(1, replace, p),
    )
}

fn x_of(b: &RichBlock, offset: usize) -> f32 {
    b.caret_rect(Caret::at(offset)).x
}

#[test]
fn text_before_the_preedit_stays_and_text_after_it_moves_along_by_the_same_amount() {
    let mut g = gfx();
    for scale in [1.0, 1.5] {
        let a = plain(&mut g, TEXT, 1000.0, scale);
        let c = composed(&mut g, TEXT, 5..5, pre("XYZ", None), 1000.0, scale);
        assert!(c.is_composed() && !a.is_composed());
        for o in 0..=5 {
            if o < 5 {
                assert!(near(x_of(&a, o), x_of(&c, o)), "{o} before is unchanged");
            }
        }
        let shift = x_of(&c, 6) - x_of(&a, 6);
        assert!(shift > 1.0, "the text after the caret is pushed right");
        for o in 6..=TEXT.len() {
            assert!(
                near(x_of(&c, o) - x_of(&a, o), shift),
                "{o} after moves by the preedit's width"
            );
        }
        // the document's length is the document's, the shaped one is longer
        assert_eq!(c.text_len(), TEXT.len());
        assert!(near(c.height(), a.height()));
    }
}

#[test]
fn a_replaced_range_is_gone_from_the_shaped_text_and_its_offsets_answer_the_start() {
    let mut g = gfx();
    let c = composed(&mut g, TEXT, 6..11, pre("ab", None), 1000.0, 1.0);
    // the shaped text is the document with the preedit typed over the range
    let typed = plain(&mut g, "hello ab world", 1000.0, 1.0);
    for o in 12..=TEXT.len() {
        assert!(
            near(x_of(&c, o), x_of(&typed, o - 5 + 2)),
            "{o} stands where it does in the typed text"
        );
    }
    // an offset inside the replaced range is the caret at the input method's caret
    let at_caret = x_of(&c, 6);
    assert!(near(at_caret, x_of(&typed, 8)), "at the end of the preedit");
    for o in 7..=11 {
        assert!(near(x_of(&c, o), at_caret), "inside {o}");
    }
    // movement, word and grapheme answers are in the document
    assert_eq!(c.floor(8), 6);
    assert_eq!(c.grapheme_after(11), 12);
    assert_eq!(c.grapheme_before(12), 11);
    assert_eq!(c.grapheme_before(11), 6, "the replaced range is one step");
    assert_eq!(c.line_end(Caret::at(0)).offset, TEXT.len());
    assert_eq!(c.line_start(Caret::at(15)).offset, 0);
    assert_eq!(c.word_after(11), Step::To(Caret::at(TEXT.len())));
}

#[test]
fn the_caret_is_where_the_input_method_puts_its_own_in_the_preedit() {
    let mut g = gfx();
    let xs: Vec<f32> = [(0, 0), (2, 2), (4, 4)]
        .into_iter()
        .map(|cur| {
            let c = composed(&mut g, TEXT, 5..5, pre("abcd", Some(cur)), 1000.0, 1.0);
            x_of(&c, 5)
        })
        .collect();
    assert!(xs[0] < xs[1] && xs[1] < xs[2], "{xs:?}");
    let none = composed(&mut g, TEXT, 5..5, pre("abcd", None), 1000.0, 1.0);
    assert!(near(x_of(&none, 5), xs[2]), "no caret is the end");
    // a clause (a, b) puts the caret at its end
    let clause = composed(&mut g, TEXT, 5..5, pre("abcd", Some((1, 3))), 1000.0, 1.0);
    let x = x_of(&clause, 5);
    assert!(xs[1] + 0.5 < x && x < xs[2] - 0.5, "{x} in {xs:?}");
}

#[test]
fn a_hit_in_the_preedit_is_the_start_and_a_hit_after_it_is_in_the_document() {
    let mut g = gfx();
    let a = plain(&mut g, TEXT, 1000.0, 1.0);
    let c = composed(&mut g, TEXT, 5..5, pre("XYZ", None), 1000.0, 1.0);
    let area = c.ime_area().expect("composed");
    let mid = c.hit_test(area.x + area.w / 2.0, area.y + area.h / 2.0);
    assert_eq!(mid.offset, 5);
    let r = c.caret_rect(Caret::at(8));
    assert_eq!(c.hit_test(r.x + 0.1, r.y + r.h / 2.0).offset, 8);
    assert_eq!(a.hit_test(x_of(&a, 8) + 0.1, 5.0).offset, 8);
    match c.hit_exact(area.x + 1.0, area.y + area.h / 2.0) {
        Some(Inside::Text { offset, .. }) => assert_eq!(offset, 5),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_area_holds_the_caret_and_lies_inside_its_line_for_the_whole_preedit_and_a_clause() {
    let mut g = gfx();
    for scale in [1.0, 1.5] {
        for cursor in [None, Some((0, 0)), Some((1, 4)), Some((2, 2)), Some((0, 6))] {
            let c = composed(&mut g, TEXT, 5..5, pre("abcdef", cursor), 1000.0, scale);
            let area = c.ime_area().expect("composed");
            let caret = c.caret_rect(Caret::at(5));
            let line = &c.lines()[0];
            assert!(
                area.x <= caret.x + 0.01 && caret.x <= area.right() + 0.01,
                "{cursor:?}: caret {caret:?} in {area:?}"
            );
            assert!(area.y >= line.top - 0.01 && area.bottom() <= line.top + line.height + 0.01);
            assert!(area.w > 0.0);
            let whole = composed(&mut g, TEXT, 5..5, pre("abcdef", None), 1000.0, scale)
                .ime_area()
                .unwrap();
            if cursor == Some((1, 4)) {
                assert!(area.w < whole.w - 0.5, "a clause is a part of the preedit");
            }
        }
    }
    assert!(plain(&mut g, TEXT, 1000.0, 1.0).ime_area().is_none());
}

#[test]
fn a_preedit_that_wraps_has_its_area_on_the_line_of_the_input_methods_caret() {
    let mut g = gfx();
    let long = "w ".repeat(40);
    let c = composed(&mut g, TEXT, 5..5, pre(&long, None), 120.0, 1.0);
    assert!(c.lines().len() > 2, "the preedit wraps");
    let area = c.ime_area().unwrap();
    let caret = c.caret_rect(Caret::at(5));
    let k = c.line_of(Caret {
        offset: 5,
        affinity: Affinity::Upstream,
    });
    // the caret is at the end of the preedit, which is on a later line than the start
    assert!(near(area.y, c.lines()[k].top) || area.y >= c.lines()[0].top);
    assert!(caret.y >= area.y - 0.01 && caret.bottom() <= area.bottom() + 0.01);
    // the document's lines tile the document
    let lines = c.lines();
    assert_eq!(lines[0].range.start, 0);
    assert_eq!(lines.last().unwrap().range.end, TEXT.len());
    for w in lines.windows(2) {
        assert_eq!(w[0].range.end, w[1].range.start);
        assert!(w[0].range.start <= w[0].range.end);
    }
}

#[test]
fn the_preedit_takes_the_style_of_the_run_before_the_caret() {
    let mut g = gfx();
    let text = "aa big bb";
    let spans = [Span::new(3..6, RunStyle::default().size(34.0))];
    let layout = |g: &mut Gfx, at: usize| {
        RichLayouts::new().compose(
            g,
            1,
            1,
            1000.0,
            1.0,
            &BlockText::new(text, style()).spans(&spans),
            &Composition::new(1, at..at, pre("xy", None)),
        )
    };
    let inside = layout(&mut g, 4).ime_area().unwrap();
    let end_of_run = layout(&mut g, 6).ime_area().unwrap();
    let start_of_run = layout(&mut g, 3).ime_area().unwrap();
    let outside = layout(&mut g, 8).ime_area().unwrap();
    assert!(
        near(inside.w, end_of_run.w),
        "in the run, and at its end: the run's"
    );
    assert!(inside.w > outside.w * 1.5, "large text is wider");
    assert!(
        near(start_of_run.w, outside.w),
        "at its start the run before (none) takes it"
    );
}

#[test]
fn an_inline_box_beside_the_preedit_moves_along_and_one_inside_the_replaced_range_goes() {
    let mut g = gfx();
    let text = "ab \u{FFFC} cd \u{FFFC} ef";
    let (b0, b1) = (
        text.find('\u{FFFC}').unwrap(),
        text.rfind('\u{FFFC}').unwrap(),
    );
    let boxes = [
        InlineBox::new(7, b0, 20.0, 12.0),
        InlineBox::new(8, b1, 20.0, 12.0),
    ];
    let t = BlockText::new(text, style()).boxes(&boxes);
    let mut layouts = RichLayouts::new();
    let a = layouts.layout(&mut g, 1, 1, 1000.0, 1.0, &t);
    // a preedit before both boxes
    let before = layouts.compose(
        &mut g,
        1,
        1,
        1000.0,
        1.0,
        &t,
        &Composition::new(1, 1..1, pre("QQ", None)),
    );
    assert_eq!(before.boxes().len(), 2);
    for (x, y) in before.boxes().iter().zip(a.boxes()) {
        assert_eq!(x.at, y.at, "the boxes keep the document's offsets");
        assert_eq!(x.id, y.id);
        assert!(x.rect.x > y.rect.x + 1.0, "and are pushed right");
        assert!(near(x.rect.w, y.rect.w));
    }
    // between them: the first stays, the second moves
    let between = layouts.compose(
        &mut g,
        1,
        1,
        1000.0,
        1.0,
        &t,
        &Composition::new(1, 6..6, pre("QQ", None)),
    );
    assert!(near(between.boxes()[0].rect.x, a.boxes()[0].rect.x));
    assert!(between.boxes()[1].rect.x > a.boxes()[1].rect.x + 1.0);
    // a replaced range over the first box drops it, and the second is still the second
    let over = layouts.compose(
        &mut g,
        1,
        1,
        1000.0,
        1.0,
        &t,
        &Composition::new(1, 2..b0 + 3, pre("QQ", None)),
    );
    assert_eq!(over.boxes().len(), 1);
    assert_eq!(over.boxes()[0].id, 8);
    assert_eq!(over.boxes()[0].at, b1);
    // the caret next to the box in the document is still at the box's edge
    let r = between.caret_rect(Caret::at(b1));
    assert!(near(r.x, between.boxes()[1].rect.x));
}

#[test]
fn the_cache_keeps_one_composed_block_and_gives_it_again_for_the_same_composition() {
    let mut g = gfx();
    let mut c = RichLayouts::new();
    let t = BlockText::new(TEXT, style());
    let comp = Composition::new(1, 5..5, pre("ab", None));
    let base = c.layout(&mut g, 1, 1, 200.0, 1.0, &t);
    let one = c.compose(&mut g, 1, 1, 200.0, 1.0, &t, &comp);
    let two = c.compose(&mut g, 1, 1, 200.0, 1.0, &t, &comp);
    assert!(Rc::ptr_eq(&one, &two));
    assert_eq!(c.shapes(), 2, "the plain block and the composed one");
    let three = c.compose(
        &mut g,
        1,
        1,
        200.0,
        1.0,
        &t,
        &Composition::new(1, 5..5, pre("abc", None)),
    );
    assert!(!Rc::ptr_eq(&one, &three));
    assert_eq!(c.shapes(), 3);
    // the plain block is still there for the end of the composition
    assert!(Rc::ptr_eq(&base, &c.layout(&mut g, 1, 1, 200.0, 1.0, &t)));
    c.end_composition();
    c.compose(
        &mut g,
        1,
        1,
        200.0,
        1.0,
        &t,
        &Composition::new(1, 5..5, pre("abc", None)),
    );
    assert_eq!(c.shapes(), 4);
    // another scale or revision is another block
    c.compose(
        &mut g,
        1,
        1,
        200.0,
        1.5,
        &t,
        &Composition::new(1, 5..5, pre("abc", None)),
    );
    assert_eq!(c.shapes(), 5);
    // a composition of another block is ignored
    let other = c.compose(&mut g, 2, 1, 200.0, 1.0, &t, &comp);
    assert!(!other.is_composed());
    c.forget(1);
    c.clear();
}

#[test]
fn nonsense_in_makes_a_block_and_not_a_panic() {
    let mut g = gfx();
    let text = "añb日本c";
    let cases: [(Range<usize>, Option<(usize, usize)>); 8] = [
        (0..0, None),
        (3..3, Some((1, 1))), // inside the two bytes of ñ
        (100..200, Some((0, 99))),
        (4..2, Some((3, 1))),
        (usize::MAX - 1..usize::MAX, None),
        (0..text.len(), Some((0, 0))),
        (2..8, Some((0, 2))),
        (text.len()..text.len(), Some((usize::MAX, usize::MAX))),
    ];
    for (replace, cursor) in cases {
        for p in [
            Preedit {
                text: "か漢".into(),
                cursor,
            },
            Preedit {
                text: String::new(),
                cursor,
            },
            Preedit {
                text: "x\ny\u{FFFC}".into(),
                cursor: None,
            },
        ] {
            let c = composed(&mut g, text, replace.clone(), p, 100.0, 1.0);
            assert!(c.height() > 0.0);
            assert_eq!(c.text_len(), text.len());
            let _ = (
                c.ime_area(),
                c.lines().len(),
                c.hit_test(1.0, 1.0),
                c.range_rects(&[0..99, 5..2]),
            );
            for o in [0, 1, 2, 3, 5, 9, 99, usize::MAX] {
                let _ = (
                    c.caret_rect(Caret::at(o)),
                    c.word_at(o),
                    c.floor(o),
                    c.left(Caret::at(o)),
                    c.right(Caret::at(o)),
                );
            }
        }
    }
    // a width or a scale that cannot be shaped
    for (w, s) in [
        (f32::NAN, 1.0),
        (100.0, f32::NAN),
        (0.0, 1.0),
        (100.0, -1.0),
    ] {
        let c = composed(&mut g, TEXT, 0..0, pre("a", None), w, s);
        assert_eq!(c.height(), 0.0);
        assert!(c.ime_area().is_none());
    }
}

#[test]
fn a_plain_block_answers_as_before_and_a_composition_with_an_empty_preedit_changes_no_position() {
    let mut g = gfx();
    let a = plain(&mut g, TEXT, 90.0, 1.0);
    let c = composed(
        &mut g,
        TEXT,
        3..3,
        Preedit {
            text: String::new(),
            cursor: None,
        },
        90.0,
        1.0,
    );
    assert_eq!(a.lines().len(), c.lines().len());
    for o in 0..=TEXT.len() {
        assert!(near(x_of(&a, o), x_of(&c, o)), "{o}");
        assert_eq!(a.line_of(Caret::at(o)), c.line_of(Caret::at(o)));
    }
}

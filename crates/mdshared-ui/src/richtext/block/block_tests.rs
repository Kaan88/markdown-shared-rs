#![allow(clippy::single_range_in_vec_init, clippy::reversed_empty_ranges)] // the API takes a slice of ranges, and empty and reversed ones are what is tested

use super::shape::{resolve, valid_boxes, valid_spans};
use super::support::*;
use super::*;
use parley::Cluster;

const BLACK: Rgb = [0, 0, 0];
const BLUE: Rgb = [0, 0, 255];

#[test]
fn a_style_with_a_size_that_is_not_a_number_takes_the_default_size() {
    for bad in [f32::NAN, 0.0, -3.0, f32::INFINITY] {
        assert_eq!(BlockStyle::new(bad, BLACK, BLUE).get_size(), DEFAULT_SIZE);
    }
    assert_eq!(BlockStyle::new(18.5, BLACK, BLUE).get_size(), 18.5);
    assert_eq!(BlockStyle::default().get_size(), DEFAULT_SIZE);
}

#[test]
fn the_weight_and_line_height_are_held_to_their_ranges_and_nan_changes_nothing() {
    let base = BlockStyle::new(14.0, BLACK, BLUE);
    assert_eq!(base.weight(5000.0), base.weight(1000.0));
    assert_eq!(base.weight(-4.0), base.weight(1.0));
    assert_eq!(base.weight(f32::NAN), base);
    assert_eq!(base.line_height(9.0), base.line_height(3.0));
    assert_eq!(base.line_height(0.2), base.line_height(1.0));
    assert_eq!(base.line_height(f32::NAN), base);
}

#[test]
fn two_styles_have_one_digest_only_when_every_part_is_equal() {
    let base = BlockStyle::new(14.0, BLACK, BLUE);
    assert_eq!(base.digest(), BlockStyle::new(14.0, BLACK, BLUE).digest());
    let others = [
        BlockStyle::new(15.0, BLACK, BLUE),
        BlockStyle::new(14.0, [1, 0, 0], BLUE),
        BlockStyle::new(14.0, BLACK, [0, 0, 254]),
        base.weight(700.0),
        base.line_height(1.5),
        base.mono(),
        base.align(Align::Center),
        base.align(Align::End),
        base.align(Align::Justify),
    ];
    for (i, a) in others.iter().enumerate() {
        assert_ne!(a.digest(), base.digest(), "style {i}");
        for b in &others[..i] {
            assert_ne!(a.digest(), b.digest());
        }
    }
}

#[test]
fn a_style_reports_its_alignment_and_colours() {
    let s = BlockStyle::new(14.0, BLACK, BLUE).align(Align::Justify);
    assert_eq!(s.get_align(), Align::Justify);
    assert_eq!(s.colours(), (BLACK, BLUE));
    assert_eq!(Align::default(), Align::Start);
}

#[test]
fn a_run_style_remembers_what_it_was_asked_for_and_defaults_to_the_blocks() {
    let none = RunStyle::default();
    assert_eq!(none.get_weight(), None);
    assert_eq!(none.get_size(), None);
    assert_eq!(none.get_ink(), Ink::Text);
    assert_eq!(none.get_highlight(), None);
    assert_eq!(none.get_link(), None);
    assert!(!none.is_italic() && !none.is_underlined() && !none.is_struck() && !none.is_mono());

    let all = RunStyle::default()
        .bold()
        .italic()
        .underline()
        .strike()
        .size(20.0)
        .mono()
        .ink(Ink::Rgb([1, 2, 3]))
        .highlight([4, 5, 6])
        .link(9);
    assert_eq!(all.get_weight(), Some(700.0));
    assert!(all.is_italic() && all.is_underlined() && all.is_struck() && all.is_mono());
    assert_eq!(all.get_size(), Some(20.0));
    assert_eq!(all.get_ink(), Ink::Rgb([1, 2, 3]));
    assert_eq!(all.get_highlight(), Some([4, 5, 6]));
    assert_eq!(all.get_link(), Some(9));
}

#[test]
fn a_run_style_ignores_a_size_that_is_not_a_number_and_holds_the_weight_in_range() {
    for bad in [f32::NAN, 0.0, -1.0, f32::INFINITY] {
        assert_eq!(RunStyle::default().size(bad).get_size(), None);
    }
    assert_eq!(RunStyle::default().weight(f32::NAN).get_weight(), None);
    assert_eq!(RunStyle::default().weight(0.0).get_weight(), Some(1.0));
    assert_eq!(
        RunStyle::default().weight(9999.0).get_weight(),
        Some(1000.0)
    );
}

#[test]
fn a_role_ink_follows_the_blocks_colours_and_an_explicit_one_does_not() {
    let light = BlockStyle::new(14.0, [20, 20, 20], [0, 0, 200]);
    let dark = BlockStyle::new(14.0, [230, 230, 230], [120, 160, 255]);
    assert_eq!(resolve(Ink::Text, &light), [20, 20, 20]);
    assert_eq!(resolve(Ink::Text, &dark), [230, 230, 230]);
    assert_eq!(resolve(Ink::Link, &light), [0, 0, 200]);
    assert_eq!(resolve(Ink::Link, &dark), [120, 160, 255]);
    let red = Ink::Rgb([200, 0, 0]);
    assert_eq!(resolve(red, &light), [200, 0, 0]);
    assert_eq!(resolve(red, &dark), [200, 0, 0]);
}

#[test]
fn the_shaped_runs_carry_the_resolved_colour_of_their_span() {
    let mut g = gfx();
    let text = "plain link red gap";
    let spans = [
        Span::new(6..10, RunStyle::default().ink(Ink::Link)),
        Span::new(11..14, RunStyle::default().ink(Ink::Rgb([200, 1, 2]))),
    ];
    let b = styled(&mut g, text, &spans, &[], 400.0);
    let brush = |at: usize| {
        Cluster::from_byte_index(&b.layout, at)
            .unwrap()
            .style()
            .brush
    };
    let (ink, link) = style().colours();
    assert_eq!(brush(0), [ink[0], ink[1], ink[2], 255]);
    assert_eq!(brush(7), [link[0], link[1], link[2], 255]);
    assert_eq!(brush(12), [200, 1, 2, 255]);
    assert_eq!(brush(16), [ink[0], ink[1], ink[2], 255]);
}

#[test]
fn spans_out_of_the_text_inside_a_character_overlapping_or_empty_are_dropped() {
    let text = "aé bcd"; // é is bytes 1..3
    let good = |r: Range<usize>| Span::new(r, RunStyle::default().bold());
    let spans = [
        good(0..1),
        good(2..4),                                  // inside é
        good(1..3),                                  // overlaps nothing so far: kept
        good(2..5),                                  // overlaps the one before
        good(5..5),                                  // empty
        Span::new(6..4, RunStyle::default().bold()), // reversed
        good(4..99),                                 // past the end
        good(3..6), // starts before the end of an earlier span's end? 3 >= 3: kept
    ];
    let kept: Vec<_> = valid_spans(text, &spans)
        .iter()
        .map(|s| s.range.clone())
        .collect();
    assert_eq!(kept, vec![0..1, 1..3, 3..6]);
}

#[test]
fn boxes_not_on_an_object_character_or_without_a_size_or_twice_at_one_place_are_dropped() {
    let text = "a\u{FFFC}b\u{FFFC}c\u{FFFC}d";
    let ok = |id: u64, at: usize| InlineBox::new(id, at, 10.0, 8.0);
    let boxes = [
        ok(1, 9), // the third U+FFFC, listed first: kept, then sorted
        ok(2, 1),
        ok(3, 0),  // an 'a'
        ok(4, 2),  // inside the character
        ok(5, 99), // past the end
        InlineBox::new(6, 5, 0.0, 8.0),
        InlineBox::new(7, 5, 10.0, f32::NAN),
        InlineBox::new(8, 5, -1.0, 8.0),
        InlineBox::new(9, 5, f32::INFINITY, 8.0),
        ok(10, 1), // the same character as box 2
        InlineBox::new(11, 5, 12.0, 8.0).baseline(f32::NAN),
    ];
    let kept = valid_boxes(text, &boxes);
    let at: Vec<_> = kept.iter().map(|b| (b.id, b.at)).collect();
    assert_eq!(at, vec![(2, 1), (11, 5), (1, 9)]);
    assert_eq!(
        kept[1].baseline, None,
        "a baseline that is not a number is dropped"
    );
}

#[test]
fn block_text_and_the_span_and_box_builders_keep_what_they_are_given() {
    let spans = [Span::new(0..2, RunStyle::default().italic())];
    let boxes = [InlineBox::new(5, 0, 4.0, 6.0).baseline(5.0)];
    let t = BlockText::new("ab", style()).spans(&spans).boxes(&boxes);
    assert_eq!(t.text(), "ab");
    assert_eq!(*t.style(), style());
    assert_eq!(spans[0].range, 0..2);
    assert!(spans[0].style.is_italic());
    assert_eq!(
        (boxes[0].id, boxes[0].at, boxes[0].baseline),
        (5, 0, Some(5.0))
    );
}

#[test]
fn a_bold_span_is_wider_and_a_larger_span_is_taller_than_the_same_text_plain() {
    let mut g = gfx();
    let text = "aaa bbb ccc";
    let plain = styled(&mut g, text, &[], &[], f32::INFINITY);
    let bold = styled(
        &mut g,
        text,
        &[Span::new(0..11, RunStyle::default().bold())],
        &[],
        f32::INFINITY,
    );
    assert!(
        bold.width() > plain.width() + 1.0,
        "the semibold test file is wider"
    );
    let big = styled(
        &mut g,
        text,
        &[Span::new(4..7, RunStyle::default().size(40.0))],
        &[],
        f32::INFINITY,
    );
    assert!(big.height() > plain.height() + 10.0);
    assert!(big.width() > plain.width());
}

#[test]
fn spans_and_boxes_that_cannot_be_used_change_nothing() {
    let mut g = gfx();
    let text = "aé bcd efg";
    let plain = styled(&mut g, text, &[], &[], 40.0);
    let bad_spans = [
        Span::new(2..4, RunStyle::default().bold()),
        Span::new(5..5, RunStyle::default().bold()),
        Span::new(0..999, RunStyle::default().bold()),
    ];
    let bad_boxes = [
        InlineBox::new(1, 0, 10.0, 10.0),
        InlineBox::new(2, 999, 10.0, 10.0),
        InlineBox::new(3, 1, f32::NAN, 10.0),
    ];
    let same = styled(&mut g, text, &bad_spans, &bad_boxes, 40.0);
    assert_eq!(same.lines(), plain.lines());
    assert_eq!(same.height(), plain.height());
    assert!(same.boxes().is_empty());
}

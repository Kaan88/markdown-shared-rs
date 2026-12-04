#![allow(clippy::single_range_in_vec_init, clippy::reversed_empty_ranges)] // the API takes a slice of ranges, and empty and reversed ones are what is tested

use super::support::*;
use super::*;
use std::rc::Rc;

const TEXT: &str = "ab\u{FFFC}cd";

fn with_box(g: &mut crate::gfx::Gfx, b: InlineBox, width: f32) -> Rc<RichBlock> {
    styled(g, TEXT, &[], &[b], width)
}

#[test]
fn a_box_is_one_stop_pair_at_its_edges_with_nothing_between() {
    let mut g = gfx();
    let block = with_box(&mut g, InlineBox::new(9, 2, 20.0, 12.0), f32::INFINITY);
    assert_eq!(block.boxes().len(), 1);
    let b = &block.boxes()[0];
    assert_eq!((b.id, b.at), (9, 2));
    assert!(near(b.rect.w, 20.0) && near(b.rect.h, 12.0));
    let before = block.caret_rect(Caret::at(2));
    let after = block.caret_rect(Caret {
        offset: 5,
        affinity: Affinity::Upstream,
    });
    assert!(near(before.x, b.rect.x), "{before:?} {b:?}");
    assert!(near(after.x, b.rect.x + b.rect.w), "{after:?} {b:?}");
    // The three bytes of the object character are never a stop of their own.
    for (_, c) in stops(&block) {
        assert!(![3, 4].contains(&c.offset), "{c:?}");
    }
    // A caret a caller puts inside them is at the box's left edge.
    assert!(near(block.caret_rect(Caret::at(3)).x, b.rect.x));
    every_stop_round_trips(&block, true);
}

#[test]
fn the_placeholder_takes_no_width_and_the_box_takes_its_own() {
    let mut g = gfx();
    let plain = styled(&mut g, "abcd", &[], &[], f32::INFINITY);
    for w in [1.0, 20.0, 133.0] {
        let b = with_box(&mut g, InlineBox::new(1, 2, w, 10.0), f32::INFINITY);
        assert!(
            near(b.width() - plain.width(), w),
            "box {w}: {} against {}",
            b.width(),
            plain.width()
        );
    }
    // Text after the box moves right by exactly the box's width.
    let b = with_box(&mut g, InlineBox::new(1, 2, 20.0, 10.0), f32::INFINITY);
    let moved = b.caret_rect(Caret::at(5)).x - plain.caret_rect(Caret::at(2)).x;
    assert!(near(moved, 20.0), "{moved}");
}

#[test]
fn a_hit_on_a_boxs_left_half_is_before_it_and_on_its_right_half_after_it() {
    let mut g = gfx();
    let block = with_box(&mut g, InlineBox::new(9, 2, 20.0, 12.0), f32::INFINITY);
    let r = block.boxes()[0].rect;
    let y = r.y + r.h / 2.0;
    assert_eq!(block.hit_test(r.x + 3.0, y).offset, 2);
    assert_eq!(block.hit_test(r.x + 17.0, y).offset, 5);
    assert_eq!(block.hit_exact(r.x + 3.0, y), Some(Inside::Box(9)));
    assert_eq!(block.hit_exact(r.x + 17.0, y), Some(Inside::Box(9)));
    let c = block.caret_rect(Caret::at(5)).x + 0.01;
    assert_eq!(
        block.hit_exact(c, y),
        Some(Inside::Text {
            offset: 5,
            link: None
        })
    );
    assert_eq!(
        block.hit_exact(r.x - 0.5, y),
        Some(Inside::Text {
            offset: 1,
            link: None
        })
    );
}

#[test]
fn a_caret_beside_a_box_is_as_tall_as_the_box_and_elsewhere_as_tall_as_the_text() {
    let mut g = gfx();
    let block = with_box(&mut g, InlineBox::new(9, 2, 20.0, 30.0), f32::INFINITY);
    let line = &block.lines()[0];
    assert!(line.height >= 30.0, "the line grows to hold the box");
    let b = block.boxes()[0].rect;
    for c in [
        Caret::at(2),
        Caret {
            offset: 5,
            affinity: Affinity::Upstream,
        },
    ] {
        let r = block.caret_rect(c);
        assert!(
            near(r.y, b.y) && near(r.h, b.h),
            "{c:?}: {r:?} against {b:?}"
        );
    }
    let text = block.caret_rect(Caret::at(0));
    assert!(text.h < 20.0, "{text:?}");
    every_stop_round_trips(&block, true);
}

#[test]
fn a_box_stands_on_the_baseline_unless_it_has_a_baseline_of_its_own() {
    let mut g = gfx();
    let low = with_box(&mut g, InlineBox::new(1, 2, 10.0, 24.0), 400.0);
    let (b, line) = (low.boxes()[0].rect, &low.lines()[0]);
    assert!(
        near(b.y + b.h, line.baseline),
        "bottom on the baseline: {b:?} {line:?}"
    );
    let shifted = with_box(
        &mut g,
        InlineBox::new(1, 2, 10.0, 24.0).baseline(6.0),
        400.0,
    );
    let (s, line) = (shifted.boxes()[0].rect, &shifted.lines()[0]);
    assert!(
        near(s.y + 6.0, line.baseline),
        "6 px down from the top is the baseline: {s:?} {line:?}"
    );
}

#[test]
fn a_range_over_a_box_covers_its_width_and_the_whole_line_is_text_plus_box() {
    let mut g = gfx();
    let block = with_box(&mut g, InlineBox::new(9, 2, 20.0, 12.0), f32::INFINITY);
    let over = &block.range_rects(&[2..5])[0];
    assert_eq!(over.len(), 1);
    assert!(near(over[0].rect.w, 20.0));
    assert!(near(over[0].rect.x, block.boxes()[0].rect.x));
    // A range ending inside the object character still covers the box, whole.
    let inside = &block.range_rects(&[3..4])[0];
    assert_eq!(inside.len(), 1);
    assert!(near(inside[0].rect.w, 20.0));
    let all = &block.range_rects(&[0..7])[0];
    assert_eq!(all.len(), 1);
    assert!(near(all[0].rect.w, block.lines()[0].width));
}

#[test]
fn boxes_come_back_in_text_order_whatever_order_they_were_given_in() {
    let mut g = gfx();
    let text = "\u{FFFC}a\u{FFFC}b\u{FFFC}";
    let boxes = [
        InlineBox::new(30, 8, 5.0, 5.0),
        InlineBox::new(10, 0, 5.0, 5.0),
        InlineBox::new(20, 4, 5.0, 5.0),
    ];
    let block = styled(&mut g, text, &[], &boxes, 400.0);
    let got: Vec<_> = block.boxes().iter().map(|b| (b.id, b.at)).collect();
    assert_eq!(got, vec![(10, 0), (20, 4), (30, 8)]);
    let xs: Vec<f32> = block.boxes().iter().map(|b| b.rect.x).collect();
    assert!(xs.windows(2).all(|w| w[0] < w[1]));
    every_stop_round_trips(&block, true);
    // Two boxes in a row are two atoms, with a stop between.
    let pair = styled(
        &mut g,
        "\u{FFFC}\u{FFFC}",
        &[],
        &[
            InlineBox::new(1, 0, 10.0, 8.0),
            InlineBox::new(2, 3, 10.0, 8.0),
        ],
        400.0,
    );
    assert!(stops(&pair).iter().any(|(_, c)| c.offset == 3));
    assert!(near(pair.caret_rect(Caret::at(3)).x, 10.0));
    assert!(near(
        pair.caret_rect(Caret {
            offset: 6,
            affinity: Affinity::Upstream
        })
        .x,
        20.0
    ));
}

#[test]
fn a_box_with_nothing_else_in_the_block_has_a_line_and_a_caret() {
    let mut g = gfx();
    let block = styled(
        &mut g,
        "\u{FFFC}",
        &[],
        &[InlineBox::new(1, 0, 40.0, 40.0)],
        400.0,
    );
    assert_eq!(block.lines().len(), 1);
    assert!(block.height() >= 40.0);
    assert_eq!(block.hit_test(1e6, 5.0).offset, 3);
    assert_eq!(block.hit_test(-1e6, 5.0).offset, 0);
    every_stop_round_trips(&block, true);
}

#[test]
fn a_box_wider_than_the_room_left_goes_whole_to_the_next_line() {
    let mut g = gfx();
    let text = "aaaa \u{FFFC} bbbb";
    let width = 100.0;
    let wide = styled(
        &mut g,
        text,
        &[],
        &[InlineBox::new(1, 5, 90.0, 10.0)],
        width,
    );
    assert!(wide.lines().len() >= 2, "{:?}", wide.lines());
    assert_eq!(
        wide.lines()[0].range.end,
        5,
        "the text before the box is alone on the first line"
    );
    assert_eq!(wide.line_of(Caret::at(5)), 1);
    let b = wide.boxes()[0].rect;
    assert!(
        near(b.x, wide.lines()[1].left),
        "at the start of the second line: {b:?}"
    );
    assert!(b.y >= wide.lines()[1].top - 0.01 && b.y + b.h <= wide.height() + 0.01);
    assert!(
        b.x + b.w <= width + 0.01,
        "inside the width, not across its edge"
    );
    // The text before it stays on the first line.
    assert!(wide.lines()[0].range.end <= 5 + 3);
    // A narrow one stays on the line.
    let narrow = styled(
        &mut g,
        text,
        &[],
        &[InlineBox::new(1, 5, 10.0, 10.0)],
        width,
    );
    assert_eq!(narrow.lines().len(), 1);
    every_stop_round_trips(&wide, true);
}

#[test]
fn boxes_that_fill_a_line_wrap_two_by_two_and_each_is_whole_inside_the_width() {
    let mut g = gfx();
    let boxes: Vec<_> = (0..4)
        .map(|i| InlineBox::new(i as u64, i * 3, 40.0, 10.0))
        .collect();
    let block = styled(
        &mut g,
        "\u{FFFC}\u{FFFC}\u{FFFC}\u{FFFC}",
        &[],
        &boxes,
        100.0,
    );
    assert_eq!(block.lines().len(), 2);
    let placed = block.boxes();
    assert!(near(placed[0].rect.y, placed[1].rect.y) && near(placed[2].rect.y, placed[3].rect.y));
    assert!(placed[2].rect.y > placed[1].rect.y);
    assert!(near(placed[2].rect.x, 0.0) && near(placed[3].rect.x, 40.0));
    assert!(placed.iter().all(|b| b.rect.x + b.rect.w <= 100.01));
    // The wrap between them: upstream at the end of the first line, downstream at the start of
    // the second, both at offset 6.
    let end = block.hit_test(1e6, 3.0);
    assert_eq!(
        end,
        Caret {
            offset: 6,
            affinity: Affinity::Upstream
        }
    );
    assert_eq!(block.line_of(end), 0);
    assert_eq!(block.line_of(Caret::at(6)), 1);
    every_stop_round_trips(&block, true);
}

#[test]
fn a_box_in_right_to_left_text_has_its_stops_at_its_edges_the_other_way_round() {
    let mut g = gfx();
    let text = "\u{5d0}\u{5d1}\u{FFFC}\u{5d2}\u{5d3}"; // alef bet [box] gimel dalet
    let block = styled(
        &mut g,
        text,
        &[],
        &[InlineBox::new(1, 4, 20.0, 12.0)],
        400.0,
    );
    let b = block.boxes()[0].rect;
    let before = block.caret_rect(Caret::at(4));
    let after = block.caret_rect(Caret {
        offset: 7,
        affinity: Affinity::Upstream,
    });
    assert!(
        near(before.x, b.x + b.w),
        "reading from the right, 'before' is the box's right edge"
    );
    assert!(near(after.x, b.x));
    every_stop_round_trips(&block, false);
    let over = &block.range_rects(&[4..7])[0];
    assert_eq!(over.len(), 1);
    assert!(near(over[0].rect.w, 20.0));
}

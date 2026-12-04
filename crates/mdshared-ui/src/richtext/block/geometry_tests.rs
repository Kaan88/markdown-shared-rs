#![allow(clippy::single_range_in_vec_init, clippy::reversed_empty_ranges)] // the API takes a slice of ranges, and empty and reversed ones are what is tested

use super::support::*;
use super::*;

const WIDTHS: [f32; 4] = [36.0, 90.0, 400.0, f32::INFINITY];

/// Texts in one direction: short, wrapping, with line breaks, with accents and characters the
/// fonts do not have.
const TEXTS: [&str; 6] = [
    "hello world",
    "a b c d e f g h i j k l m n o p q r s t",
    "one\ntwo three four five six\n\nseven",
    "h\u{e9}llo w\u{f6}rld \u{2713} \u{65e5}\u{672c} \u{fc}n\u{ef}",
    "trailing break\n",
    "x",
];

#[test]
fn hitting_the_middle_of_a_stops_own_rectangle_gives_that_stop_back() {
    let mut g = gfx();
    for text in TEXTS {
        for width in WIDTHS {
            let block = shaped(&mut g, text, width);
            assert!(!stops(&block).is_empty() || text.is_empty());
            every_stop_round_trips(&block, true);
        }
    }
}

#[test]
fn each_caret_rectangle_lies_inside_its_line_box_and_its_lines_extent() {
    let mut g = gfx();
    for text in TEXTS {
        for width in WIDTHS {
            let block = shaped(&mut g, text, width);
            for (_, c) in stops(&block) {
                let r = block.caret_rect(c);
                let line = &block.lines()[block.line_of(c)];
                let msg = format!("{text:?} at {width}: {c:?} {r:?} in {line:?}");
                assert!(r.y >= line.top - 0.01, "{msg}");
                assert!(r.y + r.h <= line.top + line.height + 0.01, "{msg}");
                assert!(r.h > 0.0 && r.w > 0.0, "{msg}");
                assert!(r.x >= line.left - 0.01, "{msg}");
                assert!(r.x <= line.left + line.width + 0.01, "{msg}");
            }
        }
    }
}

#[test]
fn every_offset_a_hit_gives_or_a_stop_holds_is_on_a_character_boundary() {
    let mut g = gfx();
    let text = TEXTS[3];
    let block = shaped(&mut g, text, 60.0);
    for (_, c) in stops(&block) {
        assert!(text.is_char_boundary(c.offset), "{c:?}");
    }
    let (w, h) = (block.width() + 20.0, block.height() + 20.0);
    for i in 0..60 {
        for j in 0..30 {
            let hit = block.hit_test(i as f32 * w / 60.0 - 10.0, j as f32 * h / 30.0 - 10.0);
            assert!(text.is_char_boundary(hit.offset), "{hit:?}");
            assert!(hit.offset <= text.len());
        }
    }
}

#[test]
fn a_point_above_hits_the_first_line_below_hits_the_last_and_beyond_a_line_its_ends() {
    let mut g = gfx();
    let block = shaped(&mut g, "aaaa bbbb cccc dddd eeee", 50.0);
    let n = block.lines().len();
    assert!(n >= 3);
    assert_eq!(block.hit_test(-50.0, -50.0), Caret::at(0));
    let last = block.hit_test(1e6, 1e6);
    assert_eq!(last.offset, block.text_len());
    let first_line_end = block.hit_test(1e6, 1.0);
    assert_eq!(first_line_end.offset, block.lines()[0].range.end);
    let second_line_start = block.hit_test(-1e6, block.lines()[1].top + 1.0);
    assert_eq!(second_line_start.offset, block.lines()[1].range.start);
    assert_eq!(block.line_of(last), n - 1);
}

#[test]
fn the_end_of_a_wrapped_line_is_upstream_and_the_start_of_the_next_is_downstream() {
    let mut g = gfx();
    let block = shaped(&mut g, "aaaa bbbb cccc dddd eeee ffff", 50.0);
    let n = block.lines().len();
    assert!(n >= 3);
    for k in 0..n - 1 {
        let (a, b) = (&block.lines()[k], &block.lines()[k + 1]);
        assert_eq!(a.range.end, b.range.start, "the lines are contiguous");
        let end = block.hit_test(1e6, a.top + a.height / 2.0);
        let start = block.hit_test(-1e6, b.top + b.height / 2.0);
        assert_eq!(
            end,
            Caret {
                offset: a.range.end,
                affinity: Affinity::Upstream
            }
        );
        assert_eq!(
            start,
            Caret {
                offset: b.range.start,
                affinity: Affinity::Downstream
            }
        );
        // One offset, two places: the side says which line, and the rectangle follows it.
        assert_eq!(block.line_of(end), k);
        assert_eq!(block.line_of(start), k + 1);
        let (re, rs) = (block.caret_rect(end), block.caret_rect(start));
        assert!(re.y < rs.y, "the upstream caret is on the earlier line");
        assert!(
            re.x > rs.x,
            "and at its far end, the downstream one at the near start"
        );
        assert!(block.caret_line_box(end).y < block.caret_line_box(start).y);
    }
}

#[test]
fn lines_stack_from_zero_and_their_ranges_are_contiguous_and_cover_the_text() {
    let mut g = gfx();
    for text in TEXTS {
        let block = shaped(&mut g, text, 70.0);
        let lines = block.lines();
        assert_eq!(lines[0].top, 0.0);
        assert_eq!(lines[0].range.start, 0);
        assert_eq!(lines.last().unwrap().range.end, text.len());
        let mut bottom = 0.0;
        for (k, l) in lines.iter().enumerate() {
            assert!(
                near(l.top, bottom),
                "{text:?} line {k}: {l:?} after {bottom}"
            );
            assert!(l.height > 0.0);
            assert!(l.baseline > l.top && l.baseline < l.top + l.height + 0.01);
            assert!(l.ascent > 0.0 && l.descent >= 0.0);
            assert!(l.content_end <= l.range.end && l.content_end >= l.range.start);
            if k > 0 {
                assert_eq!(l.range.start, lines[k - 1].range.end);
            }
            bottom = l.top + l.height;
        }
        assert!(near(block.height(), bottom));
        assert!(block.width() >= lines.iter().map(|l| l.left + l.width).fold(0.0, f32::max) - 0.01);
    }
}

#[test]
fn a_line_with_larger_text_is_taller_and_a_caret_in_small_text_is_shorter_than_one_in_large() {
    let mut g = gfx();
    let text = "small BIG small";
    let plain = styled(&mut g, text, &[], &[], f32::INFINITY);
    let spans = [Span::new(6..9, RunStyle::default().size(40.0))];
    let mixed = styled(&mut g, text, &spans, &[], f32::INFINITY);
    assert_eq!(mixed.lines().len(), 1);
    assert!(mixed.lines()[0].height > plain.lines()[0].height + 8.0);
    assert!(mixed.lines()[0].ascent > plain.lines()[0].ascent + 8.0);
    let small = mixed.caret_rect(Caret::at(2));
    let large = mixed.caret_rect(Caret::at(7));
    assert!(small.h < large.h - 8.0, "{small:?} against {large:?}");
    let line = &mixed.lines()[0];
    for r in [small, large] {
        assert!(r.y >= line.top - 0.01 && r.y + r.h <= line.top + line.height + 0.01);
    }
    // Both stand on the one baseline: the small caret ends no lower than the large one.
    assert!(small.y + small.h <= large.y + large.h + 0.01);
    // The plain block's caret is as tall as the small text of the mixed one.
    assert!(near(plain.caret_rect(Caret::at(2)).h, small.h));
    // After the large run, an upstream caret takes the large text's height, a downstream one the
    // small text's.
    let after = Caret {
        offset: 9,
        affinity: Affinity::Upstream,
    };
    assert!(near(mixed.caret_rect(after).h, large.h));
    assert!(near(mixed.caret_rect(Caret::at(9)).h, small.h));
}

#[test]
fn the_caret_of_an_empty_block_is_one_lines_height_and_hits_land_on_it() {
    let mut g = gfx();
    let block = shaped(&mut g, "", 100.0);
    assert_eq!(block.lines().len(), 1);
    assert_eq!(block.lines()[0].range, 0..0);
    assert!(block.height() > 0.0);
    assert!(near(block.height(), block.lines()[0].height));
    let r = block.caret_rect(Caret::at(0));
    assert!(r.h > 0.0 && r.y >= 0.0 && r.y + r.h <= block.height() + 0.01);
    assert_eq!(block.hit_test(50.0, 5.0), Caret::at(0));
    assert_eq!(block.hit_test(f32::NAN, f32::NAN), Caret::at(0));
    assert_eq!(block.hit_exact(0.0, 1.0), None);
    assert!(block.range_rects(&[0..0, 0..9])[1].is_empty());
    // It is as tall as one line of text of the same style.
    let one = shaped(&mut g, "x", 100.0);
    assert!(near(block.height(), one.height()));
}

#[test]
fn a_line_break_makes_a_line_and_a_final_one_makes_an_empty_line_after_it() {
    let mut g = gfx();
    let block = shaped(&mut g, "ab\ncd", 400.0);
    assert_eq!(block.lines().len(), 2);
    assert_eq!(block.lines()[0].range, 0..3);
    assert_eq!(block.lines()[0].content_end, 2);
    // Past the end of the first line the caret is before the break, not after it.
    assert_eq!(block.hit_test(1e6, 1.0), Caret::at(2));
    assert!(block.caret_rect(Caret::at(3)).y >= block.lines()[1].top - 0.01);
    assert_eq!(block.line_of(Caret::at(2)), 0);
    assert_eq!(block.line_of(Caret::at(3)), 1);
    // A selected break has no rectangle of its own.
    assert!(block.range_rects(&[2..3])[0].is_empty());

    let ends = shaped(&mut g, "ab\n", 400.0);
    assert_eq!(ends.lines().len(), 2);
    assert_eq!(ends.lines()[1].range, 3..3);
    assert!(near(ends.lines()[1].top, ends.lines()[0].height));
    assert!(near(ends.height(), 2.0 * ends.lines()[0].height));
    assert_eq!(ends.hit_test(10.0, ends.height() - 1.0), Caret::at(3));
    let r = ends.caret_rect(Caret::at(3));
    assert!(r.y >= ends.lines()[1].top - 0.01 && r.h > 0.0);

    let only = shaped(&mut g, "\n", 400.0);
    assert_eq!(only.lines().len(), 2);
    assert_eq!(only.hit_test(0.0, 0.0), Caret::at(0));
    assert_eq!(only.hit_test(0.0, only.height()), Caret::at(1));

    let blank = shaped(&mut g, "a\n\nb", 400.0);
    assert_eq!(blank.lines().len(), 3);
    assert_eq!(blank.lines()[1].range, 2..3);
    assert_eq!(
        blank.hit_test(30.0, blank.lines()[1].top + 2.0),
        Caret::at(2)
    );
    assert_eq!(blank.line_of(Caret::at(2)), 1);
}

#[test]
fn either_affinity_after_a_hard_break_places_the_caret_on_the_next_line() {
    let mut g = gfx();
    for text in ["ab\ncd", "ab\r\ncd", "ab\n"] {
        let block = shaped(&mut g, text, 400.0);
        let at = text.find('\n').unwrap() + 1;
        let upstream = Caret {
            offset: at,
            affinity: Affinity::Upstream,
        };
        assert_eq!(block.line_of(upstream), 1, "{text:?}");
        assert_eq!(
            block.caret_line_box(upstream),
            block.caret_line_box(Caret::at(at))
        );
    }
}

#[test]
fn a_trailing_empty_line_from_parley_aligns_in_the_blocks_base_direction_and_width() {
    let mut g = gfx();
    for (prefix, rtl) in [("abc", false), ("\u{5d0}\u{5d1}\u{5d2}", true)] {
        let text = format!("{prefix}\n");
        for width in [400.0, f32::INFINITY] {
            for align in [Align::Start, Align::Center, Align::End, Align::Justify] {
                let src = BlockText::new(&text, style().align(align));
                let block = RichLayouts::new().layout(&mut g, 1, 1, width, 1.5, &src);
                assert_eq!(block.base_rtl(), rtl);
                assert_eq!(block.layout.len(), 2);
                assert_eq!(block.lines().len(), block.layout.len());
                let mut uncached = RichLayouts::new();
                let natural = uncached.layout(
                    &mut g,
                    1,
                    1,
                    f32::INFINITY,
                    1.5,
                    &BlockText::new(prefix, style()),
                );
                let span = if width.is_finite() {
                    width
                } else {
                    natural.lines()[0].width
                };
                let expected = match (align, rtl) {
                    (Align::Center, _) => span / 2.0,
                    (Align::End, false) | (Align::Start | Align::Justify, true) => span,
                    _ => 0.0,
                };
                let blank = &block.lines()[1];
                assert_eq!(blank.range, text.len()..text.len());
                assert!(
                    near(blank.left, expected),
                    "{align:?}, RTL {rtl}, width {width}: {blank:?}, expected x {expected}"
                );
                assert!(near(block.caret_rect(Caret::at(text.len())).x, expected));
            }
        }
    }
}

#[test]
fn parley_hard_breaks_are_excluded_from_line_content() {
    let mut g = gfx();
    for separator in ["\n", "\r\n", "\r", "\u{2028}", "\u{2029}"] {
        let after = 2 + separator.len();
        let text = format!("ab{separator}cd");
        let block = shaped(&mut g, &text, f32::INFINITY);
        assert_eq!(block.lines().len(), 2, "{separator:?}");
        assert_eq!(block.lines()[0].range, 0..after, "{separator:?}");
        assert_eq!(block.lines()[0].content_end, 2, "{separator:?}");
        assert!(
            block.range_rects(&[2..after])[0].is_empty(),
            "{separator:?}"
        );

        let trailing = shaped(&mut g, &text[..after], f32::INFINITY);
        assert_eq!(trailing.lines().len(), 2, "{separator:?}");
        assert_eq!(trailing.lines()[1].range, after..after, "{separator:?}");
    }
}

#[test]
fn nel_vertical_tab_and_form_feed_do_not_force_a_line_break() {
    let mut g = gfx();
    for separator in ['\u{85}', '\u{b}', '\u{c}'] {
        let text = format!("ab{separator}cd");
        let block = shaped(&mut g, &text, f32::INFINITY);
        assert_eq!(block.lines().len(), 1, "{separator:?}");
        assert_eq!(block.lines()[0].content_end, text.len(), "{separator:?}");
    }
}

#[test]
fn hit_exact_says_what_is_under_the_point_and_whether_it_is_a_link() {
    let mut g = gfx();
    let text = "see this link now";
    let spans = [Span::new(9..13, RunStyle::default().ink(Ink::Link).link(7))];
    let block = styled(&mut g, text, &spans, &[], 400.0);
    let line = &block.lines()[0];
    let y = line.top + line.height / 2.0;
    let x_of = |offset: usize| block.caret_rect(Caret::at(offset)).x;
    let inside = (x_of(10) + x_of(11)) / 2.0;
    assert_eq!(
        block.hit_exact(inside, y),
        Some(Inside::Text {
            offset: 10,
            link: Some(7)
        })
    );
    let before = (x_of(1) + x_of(2)) / 2.0;
    assert_eq!(
        block.hit_exact(before, y),
        Some(Inside::Text {
            offset: 1,
            link: None
        })
    );
    let after = (x_of(14) + x_of(15)) / 2.0;
    assert_eq!(
        block.hit_exact(after, y),
        Some(Inside::Text {
            offset: 14,
            link: None
        })
    );
    // Outside: right of the text, above, below, left of the block, not a number.
    assert_eq!(block.hit_exact(block.width() + 5.0, y), None);
    assert_eq!(block.hit_exact(inside, -1.0), None);
    assert_eq!(block.hit_exact(inside, block.height() + 1.0), None);
    assert_eq!(block.hit_exact(-1.0, y), None);
    assert_eq!(block.hit_exact(f32::NAN, y), None);
    assert_eq!(block.hit_exact(inside, f32::NAN), None);
    // hit_test never says None: the same point beyond the text is the end.
    assert_eq!(block.hit_test(block.width() + 5.0, y).offset, text.len());
}

#[test]
fn batched_range_rects_equal_the_rects_asked_for_one_at_a_time() {
    let mut g = gfx();
    for text in TEXTS {
        let block = shaped(&mut g, text, 60.0);
        let n = text.len();
        let ranges = [
            0..n,
            0..1,
            2..n.min(9),
            3..3,
            7..2,
            n..n + 4,
            0..n + 100,
            1..n.saturating_sub(1),
        ];
        let batch = block.range_rects(&ranges);
        assert_eq!(batch.len(), ranges.len());
        for (r, got) in ranges.iter().zip(&batch) {
            assert_eq!(
                got,
                &block.range_rects(std::slice::from_ref(r))[0],
                "{text:?} {r:?}"
            );
        }
    }
    let block = shaped(&mut g, "x", 60.0);
    assert!(block.range_rects(&[]).is_empty());
}

#[test]
fn a_range_on_one_line_is_one_rectangle_between_the_carets_at_its_ends() {
    let mut g = gfx();
    let block = shaped(&mut g, "hello wide world", 400.0);
    let rects = &block.range_rects(&[2..7])[0];
    assert_eq!(rects.len(), 1);
    let line = &block.lines()[0];
    let r = &rects[0];
    assert_eq!(r.line, 0);
    assert!(near(r.rect.y, line.top) && near(r.rect.h, line.height));
    let from = block.caret_rect(Caret::at(2)).x;
    let to = block
        .caret_rect(Caret {
            offset: 7,
            affinity: Affinity::Upstream,
        })
        .x;
    assert!(
        near(r.rect.x, from) && near(r.rect.x + r.rect.w, to),
        "{r:?} against {from}..{to}"
    );
}

#[test]
fn a_range_over_wrapped_lines_is_a_rectangle_for_each_line_it_touches_and_widths_add_up() {
    let mut g = gfx();
    let text = "aaaa bbbb cccc dddd eeee ffff";
    let block = shaped(&mut g, text, 50.0);
    let all = &block.range_rects(&[0..text.len()])[0];
    assert_eq!(all.len(), block.lines().len());
    for (k, r) in all.iter().enumerate() {
        let line = &block.lines()[k];
        assert_eq!(r.line, k);
        assert!(near(r.rect.y, line.top) && near(r.rect.h, line.height));
        assert!(near(r.rect.x, line.left) && near(r.rect.x + r.rect.w, line.left + line.width));
    }
    // A range that starts and ends inside the text touches the lines between whole.
    let part = &block.range_rects(&[3..text.len() - 3])[0];
    assert_eq!(part.len(), all.len());
    assert!(part[0].rect.x > all[0].rect.x);
    assert!(part.last().unwrap().rect.w < all.last().unwrap().rect.w);
    for mid in &part[1..part.len() - 1] {
        assert_eq!(mid.rect.w, all[mid.line].rect.w);
    }
}

#[test]
fn splitting_a_range_at_any_boundary_splits_its_area_without_loss() {
    let mut g = gfx();
    let text = "ab cd\nef gh ij";
    for width in [30.0, 400.0] {
        let block = shaped(&mut g, text, width);
        let area = |r: Range<usize>| -> f32 {
            block.range_rects(&[r])[0]
                .iter()
                .map(|q| q.rect.w * q.rect.h)
                .sum()
        };
        let cuts = boundaries(text);
        for &a in &cuts {
            for &c in &cuts {
                for &b in cuts.iter().filter(|&&b| a <= b && b <= c) {
                    let whole = area(a..c);
                    let parts = area(a..b) + area(b..c);
                    assert!(
                        (whole - parts).abs() < 0.05,
                        "{a}..{b}..{c} at {width}: {whole} {parts}"
                    );
                }
            }
        }
    }
}

#[test]
fn ranges_that_are_empty_reversed_or_past_the_text_are_empty_or_cut_to_it() {
    let mut g = gfx();
    let block = shaped(&mut g, "abcdef", 400.0);
    let got = block.range_rects(&[
        3..3,
        5..2,
        9..12,
        usize::MAX..usize::MAX,
        4..usize::MAX,
        0..6,
    ]);
    assert!(got[0].is_empty() && got[1].is_empty() && got[2].is_empty() && got[3].is_empty());
    assert_eq!(got[4], block.range_rects(&[4..6])[0]);
    assert_eq!(got[5], block.range_rects(&[0..usize::MAX])[0]);
}

#[test]
fn start_centre_and_end_alignment_put_the_line_at_that_edge_of_the_width() {
    let mut g = gfx();
    let width = 300.0;
    let mut at = |align: Align| {
        let t = BlockText::new("ab cd", style().align(align));
        RichLayouts::new().layout(&mut g, 1, 1, width, 1.0, &t)
    };
    let (start, centre, end) = (at(Align::Start), at(Align::Center), at(Align::End));
    let w = start.lines()[0].width;
    assert!(w > 1.0 && w < width / 2.0);
    assert!(near(start.lines()[0].left, 0.0));
    assert!(near(centre.lines()[0].left, (width - w) / 2.0));
    assert!(near(end.lines()[0].left + end.lines()[0].width, width));
    assert!(near(centre.lines()[0].width, w) && near(end.lines()[0].width, w));
    // The caret and a hit follow the line.
    for b in [&start, &centre, &end] {
        let first = b.caret_rect(Caret::at(0));
        assert!(near(first.x, b.lines()[0].left));
        assert_eq!(b.hit_test(first.x + 0.01, 3.0).offset, 0);
        assert_eq!(b.hit_test(1e6, 3.0).offset, 5);
        let last = b.caret_rect(Caret {
            offset: 5,
            affinity: Affinity::Upstream,
        });
        assert!(near(last.x, b.lines()[0].left + b.lines()[0].width));
    }
    // Before the start of an aligned line, `hit_exact` finds nothing.
    assert_eq!(end.hit_exact(5.0, 3.0), None);
    assert!(end.hit_exact(end.lines()[0].left + 2.0, 3.0).is_some());
}

#[test]
fn justify_spreads_every_line_but_the_last_of_a_paragraph_to_the_width() {
    let mut g = gfx();
    let text = "aaa bbb ccc ddd eee fff ggg hhh";
    let width = 45.0;
    let mut at = |align: Align| {
        let t = BlockText::new(text, style().align(align));
        RichLayouts::new().layout(&mut g, 1, 1, width, 1.0, &t)
    };
    let (start, justified) = (at(Align::Start), at(Align::Justify));
    assert_eq!(start.lines().len(), justified.lines().len());
    let n = start.lines().len();
    assert!(n >= 3);
    for k in 0..n - 1 {
        let (a, j) = (&start.lines()[k], &justified.lines()[k]);
        assert_eq!(a.range, j.range, "justifying breaks the same lines");
        assert!(
            j.width > a.width + 0.5,
            "line {k} is spread: {} against {}",
            j.width,
            a.width
        );
        assert!(near(j.left, 0.0));
    }
    let (a, j) = (&start.lines()[n - 1], &justified.lines()[n - 1]);
    assert!(near(a.width, j.width), "the last line stays at the start");
    // Every stop still round-trips on the spread lines.
    every_stop_round_trips(&justified, true);
}

#[test]
fn an_empty_blocks_caret_follows_its_alignment() {
    let mut g = gfx();
    let mut x = |align: Align| {
        let t = BlockText::new("", style().align(align));
        let b = RichLayouts::new().layout(&mut g, 1, 1, 200.0, 1.0, &t);
        b.caret_rect(Caret::at(0)).x
    };
    assert!(near(x(Align::Start), 0.0));
    assert!(near(x(Align::Justify), 0.0));
    assert!(near(x(Align::Center), 100.0));
    assert!(near(x(Align::End), 200.0));
}

#[test]
fn a_larger_scale_shapes_the_same_logical_geometry_to_within_rounding() {
    let mut g = gfx();
    let text = "one two three four five six";
    let mut at = |scale: f32| {
        RichLayouts::new().layout(&mut g, 1, 1, 120.0, scale, &BlockText::new(text, style()))
    };
    let (a, b) = (at(1.0), at(2.0));
    assert_eq!(a.lines().len(), b.lines().len());
    assert!((a.height() - b.height()).abs() < a.height() * 0.1);
    assert!(
        near(b.caret_rect(Caret::at(0)).w, 0.5),
        "one device pixel is half a logical one"
    );
    assert!(near(a.caret_rect(Caret::at(0)).w, 1.0));
    every_stop_round_trips(&b, true);
}

#[test]
fn nonsense_points_carets_and_ranges_never_panic() {
    let mut g = gfx();
    let block = shaped(&mut g, "hello\nworld wide web", 60.0);
    let odd = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -0.0,
        1e30,
        -1e30,
    ];
    for &x in &odd {
        for &y in &odd {
            let hit = block.hit_test(x, y);
            assert!(hit.offset <= block.text_len());
            let _ = block.hit_exact(x, y);
        }
    }
    for offset in [0, 3, 6, 11, 20, 21, 1000, usize::MAX] {
        for affinity in [Affinity::Downstream, Affinity::Upstream] {
            let c = Caret { offset, affinity };
            let r = block.caret_rect(c);
            assert!(
                r.x.is_finite() && r.y.is_finite() && r.h >= 0.0,
                "{c:?} {r:?}"
            );
            let _ = block.caret_line_box(c);
            assert!(block.line_of(c) < block.lines().len());
        }
    }
    assert!(Caret::default() == Caret::at(0) && Affinity::default() == Affinity::Downstream);
}

#[test]
fn range_rects_cover_the_same_width_on_each_line_as_parleys_own_selection_geometry() {
    use parley::{Cursor, Selection};
    let mut g = gfx();
    let text = "aaaa bbbb cccc dddd eeee";
    let block = shaped(&mut g, text, 50.0);
    assert!(block.lines().len() >= 3);
    for r in [0..24, 3..11, 6..20, 5..9, 1..2] {
        let selection = Selection::new(
            Cursor::from_byte_index(&block.layout, r.start, parley::Affinity::Downstream),
            Cursor::from_byte_index(&block.layout, r.end, parley::Affinity::Upstream),
        );
        let mut theirs = vec![0.0f32; block.lines().len()];
        selection.geometry_with(&block.layout, |span, line| {
            theirs[line] += (span.x1 - span.x0) as f32;
        });
        let mut ours = vec![0.0f32; block.lines().len()];
        for q in &block.range_rects(std::slice::from_ref(&r))[0] {
            ours[q.line] += q.rect.w;
        }
        for (k, (a, b)) in ours.iter().zip(&theirs).enumerate() {
            assert!(
                (a - b).abs() < 0.05,
                "{r:?} line {k}: {a} against parley's {b}"
            );
        }
    }
}

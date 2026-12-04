//! Mixed-direction text. The test fonts have no Hebrew, so those characters draw as the fonts'
//! missing-glyph box with a fixed advance; their direction comes from the characters, which is
//! all these tests need.

#![allow(clippy::single_range_in_vec_init, clippy::reversed_empty_ranges)] // the API takes a slice of ranges, and empty and reversed ones are what is tested

use super::support::*;
use super::*;

const ALEF: &str = "\u{5d0}";
const BET: &str = "\u{5d1}";
const GIMEL: &str = "\u{5d2}";

fn texts() -> Vec<String> {
    vec![
        format!("{ALEF}{BET}{GIMEL}"),
        format!("abc {ALEF}{BET}{GIMEL} def"),
        format!("{ALEF}{BET} abc {GIMEL}"),
        format!("{ALEF} 123 {BET}"),
        format!("abc {ALEF}{BET}{GIMEL} {ALEF}{BET}{GIMEL} def ghi"),
        format!("{ALEF}{BET}{GIMEL} abc {ALEF}{BET}{GIMEL} def ghi {ALEF}"),
    ]
}

#[test]
fn every_stop_of_mixed_direction_text_is_hit_back_to_the_same_place() {
    let mut g = gfx();
    for text in texts() {
        for width in [30.0, 60.0, 400.0] {
            let block = shaped(&mut g, &text, width);
            assert!(!stops(&block).is_empty());
            every_stop_round_trips(&block, false);
        }
    }
}

#[test]
fn hits_and_stops_in_mixed_direction_text_stay_on_boundaries_inside_the_line() {
    let mut g = gfx();
    for text in texts() {
        let block = shaped(&mut g, &text, 60.0);
        for (_, c) in stops(&block) {
            assert!(text.is_char_boundary(c.offset), "{text:?} {c:?}");
        }
        let (w, h) = (block.width() + 30.0, block.height() + 30.0);
        for i in 0..50 {
            for j in 0..20 {
                let hit = block.hit_test(i as f32 * w / 50.0 - 15.0, j as f32 * h / 20.0 - 15.0);
                assert!(text.is_char_boundary(hit.offset), "{text:?} {hit:?}");
                let line = &block.lines()[block.line_of(hit)];
                let r = block.caret_rect(hit);
                assert!(r.x >= line.left - 0.01 && r.x <= line.left + line.width + 0.01);
            }
        }
    }
}

#[test]
fn right_to_left_text_runs_from_the_right_and_a_hit_at_each_end_is_its_far_offset() {
    let mut g = gfx();
    let text = format!("{ALEF}{BET}{GIMEL}");
    let block = shaped(&mut g, &text, 400.0);
    let first = block.caret_rect(Caret::at(0));
    let last = block.caret_rect(Caret {
        offset: text.len(),
        affinity: Affinity::Upstream,
    });
    assert!(
        first.x > last.x + 1.0,
        "the start of the text is at the right: {first:?} {last:?}"
    );
    assert_eq!(block.hit_test(1e6, 3.0).offset, 0);
    assert_eq!(block.hit_test(-1e6, 3.0).offset, text.len());
    // "Start" is the right edge for text that reads from the right.
    let line = &block.lines()[0];
    assert!(near(line.left + line.width, 400.0), "{line:?}");
    let rects = &block.range_rects(&[0..text.len()])[0];
    assert_eq!(rects.len(), 1);
    assert!(near(rects[0].rect.w, line.width));
}

#[test]
fn a_right_to_left_run_inside_left_to_right_text_is_one_rectangle_and_reversed() {
    let mut g = gfx();
    let text = format!("abc {ALEF}{BET}{GIMEL} def");
    let block = shaped(&mut g, &text, 400.0);
    let run = 4..4 + 6;
    let rects = &block.range_rects(std::slice::from_ref(&run))[0];
    assert_eq!(rects.len(), 1, "one visual stretch");
    let (start, end) = (
        block.caret_rect(Caret::at(run.start)),
        block.caret_rect(Caret {
            offset: run.end,
            affinity: Affinity::Upstream,
        }),
    );
    assert!(
        start.x > end.x,
        "the run's first character is at its right end"
    );
    assert!(near(rects[0].rect.x, end.x) && near(rects[0].rect.x + rects[0].rect.w, start.x));
    // A range that crosses from the left-to-right text into the run is two stretches.
    let across = &block.range_rects(&[2..6])[0];
    assert_eq!(across.len(), 2, "{across:?}");
    assert!(across.iter().all(|r| r.line == 0));
    assert!(across[0].rect.x + across[0].rect.w < across[1].rect.x);
}

#[test]
fn splitting_a_range_at_any_boundary_of_mixed_text_splits_its_area_without_loss() {
    let mut g = gfx();
    let text = format!("ab {ALEF}{BET} c{GIMEL}d");
    for width in [24.0, 400.0] {
        let block = shaped(&mut g, &text, width);
        let area = |r: Range<usize>| -> f32 {
            block.range_rects(&[r])[0]
                .iter()
                .map(|q| q.rect.w * q.rect.h)
                .sum()
        };
        let cuts = boundaries(&text);
        for &a in &cuts {
            for &c in &cuts {
                for &b in cuts.iter().filter(|&&b| a <= b && b <= c) {
                    let (whole, parts) = (area(a..c), area(a..b) + area(b..c));
                    assert!((whole - parts).abs() < 0.05, "{a}..{b}..{c} at {width}");
                }
            }
        }
    }
}

#[test]
fn a_wrapped_right_to_left_paragraph_ends_each_line_upstream_at_the_left() {
    let mut g = gfx();
    let text = format!(
        "{ALEF}{BET}{GIMEL} {ALEF}{BET}{GIMEL} {ALEF}{BET}{GIMEL} {ALEF}{BET}{GIMEL} {ALEF}"
    );
    let block = shaped(&mut g, &text, 50.0);
    let n = block.lines().len();
    assert!(n >= 2);
    for k in 0..n - 1 {
        let (a, b) = (&block.lines()[k], &block.lines()[k + 1]);
        let end = block.hit_test(-1e6, a.top + a.height / 2.0);
        assert_eq!(end.offset, a.range.end, "line {k}");
        assert_eq!(end.affinity, Affinity::Upstream);
        let start = block.hit_test(1e6, b.top + b.height / 2.0);
        assert_eq!(
            start,
            Caret {
                offset: b.range.start,
                affinity: Affinity::Downstream
            }
        );
    }
    every_stop_round_trips(&block, false);
}

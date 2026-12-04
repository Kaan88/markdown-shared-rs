//! Mixed-direction text. The test fonts have no Hebrew, so those characters draw as the fonts'
//! missing-glyph box with a fixed advance; their direction comes from the characters, which is
//! all these tests need.

#![allow(clippy::single_range_in_vec_init, clippy::reversed_empty_ranges)] // the API takes a slice of ranges, and empty and reversed ones are what is tested

use super::support::*;
use super::*;

const ALEF: &str = "\u{5d0}";
const BET: &str = "\u{5d1}";
const GIMEL: &str = "\u{5d2}";

#[test]
fn line_start_and_end_use_logical_offsets_in_both_base_directions() {
    let mut g = gfx();
    for (text, rtl) in [
        (format!("abc {ALEF}{BET}{GIMEL}"), false),
        (format!("{ALEF}{BET}{GIMEL} 123"), true),
        (format!("123 {ALEF}{BET}{GIMEL}"), true),
    ] {
        let block = shaped(&mut g, &text, 400.0);
        assert_eq!(block.base_rtl(), rtl);
        assert_eq!(block.line_start(Caret::at(4)), Caret::at(0), "{text:?}");
        assert_eq!(
            block.line_end(Caret::at(4)),
            Caret::at(text.len()),
            "{text:?}"
        );
    }
}

#[test]
fn the_visual_walk_reaches_every_offset_on_both_sides_of_bidi_seams() {
    let mut g = gfx();
    for text in [
        format!("abc {ALEF}{BET}{GIMEL}"),
        // The LTR space and digits meet visually, but are at different bidi levels.
        format!("abc {ALEF}{BET}{GIMEL} 123"),
    ] {
        let block = shaped(&mut g, &text, 400.0);
        assert!(!block.base_rtl());
        let mut caret = Caret::at(0);
        let mut offsets = vec![caret.offset];
        while let Step::To(next) = block.right(caret) {
            assert!(block.caret_rect(next).x > block.caret_rect(caret).x);
            assert_eq!(block.left(next), Step::To(caret));
            offsets.push(next.offset);
            caret = next;
        }
        offsets.sort_unstable();
        assert_eq!(offsets, boundaries(&text), "{text:?}");
    }
}

#[test]
fn a_box_alone_on_a_right_to_left_line_has_its_start_at_the_right_edge() {
    let mut g = gfx();
    let text = format!("{ALEF}{BET}{GIMEL}\u{fffc}x");
    let at = ALEF.len() + BET.len() + GIMEL.len();
    let block = styled(
        &mut g,
        &text,
        &[],
        &[InlineBox::new(1, at, 100.0, 20.0)],
        40.0,
    );
    assert!(block.base_rtl());
    let k = block.line_of(Caret::at(at));
    let line = &block.lines()[k];
    assert_eq!(line.range, at..at + 3);
    assert!(
        !block
            .layout
            .get(k)
            .unwrap()
            .runs()
            .any(|r| r.text_range().contains(&at))
    );
    let rect = block.boxes()[0].rect;
    let y = line.top + line.height / 2.0;
    assert_eq!(block.hit_test(rect.x + rect.w * 0.75, y), Caret::at(at));
    assert_eq!(
        block.hit_test(rect.x + rect.w * 0.25, y),
        Caret {
            offset: at + 3,
            affinity: Affinity::Upstream,
        }
    );
}

#[test]
fn a_wrapped_box_keeps_its_left_to_right_run_direction_in_a_right_to_left_block() {
    let mut g = gfx();
    let text = format!("{ALEF}{BET}{GIMEL} x\u{fffc}y");
    let at = text.find('\u{fffc}').unwrap();
    let block = styled(
        &mut g,
        &text,
        &[],
        &[InlineBox::new(1, at, 100.0, 20.0)],
        40.0,
    );
    assert!(block.base_rtl());
    let k = block.line_of(Caret::at(at));
    let line = &block.lines()[k];
    assert_eq!(line.range, at..at + 3);
    assert!(
        !block
            .layout
            .get(k)
            .unwrap()
            .runs()
            .any(|run| run.text_range().contains(&at))
    );
    assert!(
        block
            .layout
            .lines()
            .flat_map(|line| line.runs())
            .any(|run| { run.text_range().contains(&at) && !run.is_rtl() })
    );

    let rect = block.boxes()[0].rect;
    let y = line.top + line.height / 2.0;
    assert_eq!(block.hit_test(rect.x + rect.w * 0.25, y), Caret::at(at));
    assert_eq!(
        block.hit_test(rect.x + rect.w * 0.75, y),
        Caret {
            offset: at + 3,
            affinity: Affinity::Upstream
        }
    );
}

#[test]
fn a_hit_on_the_text_side_of_a_hard_break_keeps_its_upstream_affinity() {
    let mut g = gfx();
    let text = format!("{ALEF}{BET}{GIMEL} 123\n");
    let block = shaped(&mut g, &text, 400.0);
    let end = text.len() - 1;
    let digit = block.range_rects(&[end - 1..end])[0][0].rect;
    let hit = block.hit_test(digit.x + digit.w * 0.75, digit.y + digit.h / 2.0);
    assert_eq!(
        hit,
        Caret {
            offset: end,
            affinity: Affinity::Upstream
        }
    );
    assert!(near(block.caret_rect(hit).x, digit.x + digit.w));
    assert!(!near(
        block.caret_rect(hit).x,
        block.caret_rect(Caret::at(end)).x
    ));
}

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

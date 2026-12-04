//! Movement. Seeded generators make texts of mixed scripts, spaces, combining marks, inline boxes
//! and line breaks, wrapped at several widths and aligned left or justified, and the walk of the
//! arrow keys, up and down, the ends of a line and the steps by word and grapheme are checked
//! against second ways of getting the same answer (a brute-force search over every stop, the
//! text field's word rule, the segmenter) and against each other (left is the reverse of right).
//! The test fonts have no Hebrew, so those characters draw as the missing-glyph box; their
//! direction, which is all that is needed, comes from the characters.

#![allow(clippy::single_range_in_vec_init, clippy::reversed_empty_ranges)] // empty and reversed ranges are what is tested

use super::support::*;
use super::*;
use crate::gfx::Gfx;
use crate::textfield::{next_word, prev_word};
use std::rc::Rc;
use unicode_segmentation::UnicodeSegmentation;

const ALEF: &str = "\u{5d0}";
const BET: &str = "\u{5d1}";
const OBJ: &str = "\u{FFFC}";

/// A small deterministic generator (a 64-bit linear congruential one).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n
    }
}

/// A text of up to `pieces` pieces from Latin letters, spaces, digits, Arabic-Indic digits, Hebrew
/// letters, a combining mark, a line break and (with `boxes`) a box character.
fn generate(seed: u64, pieces: usize, boxes: bool) -> String {
    let mut g = Lcg(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x1234_5678);
    let mut out = String::new();
    if seed.is_multiple_of(4) {
        out.push_str(ALEF);
    }
    for _ in 0..1 + g.next(pieces) {
        let word = match g.next(if boxes { 12 } else { 11 }) {
            0..=3 => ["abc", "d", "ef", "ghij"][g.next(4)],
            4 | 5 => " ",
            6 => "42",
            7 => "\u{663}\u{664}",
            8 => [ALEF, BET, "\u{5d2}\u{5d3}"][g.next(3)],
            9 => "e\u{301}",
            10 => {
                if g.next(3) == 0 {
                    "\n"
                } else {
                    "x"
                }
            }
            _ => OBJ,
        };
        out.push_str(word);
    }
    out
}

fn boxes_of(text: &str) -> Vec<InlineBox> {
    text.match_indices(OBJ)
        .enumerate()
        .map(|(i, (at, _))| InlineBox::new(i as u64, at, 11.0, 9.0))
        .collect()
}

fn shaped_as(g: &mut Gfx, text: &str, width: f32, align: Align) -> Rc<RichBlock> {
    let boxes = boxes_of(text);
    let t = BlockText::new(text, style().align(align)).boxes(&boxes);
    RichLayouts::new().layout(g, 1, 1, width, 1.0, &t)
}

/// Every block the generators make: `seeds` texts at four widths and two alignments.
fn blocks(g: &mut Gfx, seeds: u64, with_boxes: bool) -> Vec<(String, Rc<RichBlock>)> {
    let mut out = Vec::new();
    for seed in 0..seeds {
        let text = generate(seed, 22, with_boxes);
        for width in [24.0, 70.0, 150.0, f32::INFINITY] {
            for align in [Align::Start, Align::Justify] {
                out.push((text.clone(), shaped_as(g, &text, width, align)));
            }
        }
    }
    out
}

fn x_of(block: &RichBlock, c: Caret) -> f32 {
    block.caret_rect(c).x
}

/// The carets the right arrow visits from the first stop, until it leaves the block.
fn walk(block: &RichBlock) -> Vec<Caret> {
    let n = block.lines().len();
    let rtl = block.base_rtl();
    let mut c = block.caret_on_line(if rtl { n - 1 } else { 0 }, -1e9);
    let mut out = Vec::new();
    for _ in 0..4 * block.text_len() + 16 {
        out.push(c);
        match block.right(c) {
            Step::To(next) => c = next,
            Step::After if !rtl => return out,
            Step::Before if rtl => return out,
            other => panic!("right left the block the wrong way ({other:?}), rtl {rtl}: {out:?}"),
        }
    }
    panic!(
        "the walk did not end: {:?} {:?} {:?}",
        block.lines(),
        (0..block.lines().len())
            .map(|k| block.stops_of(k))
            .collect::<Vec<_>>(),
        &out[..40.min(out.len())]
    );
}

#[test]
fn right_visits_every_stop_once_by_growing_x_and_left_reverses_it_exactly() {
    let mut g = gfx();
    let (mut walked, mut rtl_blocks, mut wrapped, mut mixed, mut with_boxes) = (0, 0, 0, 0, 0);
    for (text, block) in blocks(&mut g, 60, true) {
        let visited = walk(&block);
        rtl_blocks += usize::from(block.base_rtl());
        wrapped += usize::from(block.lines().len() > 2);
        mixed += usize::from(text.contains(ALEF) && text.contains('a'));
        with_boxes += usize::from(!block.boxes().is_empty());
        walked += visited.len();
        let (rtl, n) = (block.base_rtl(), block.lines().len());
        let mut seen: Vec<(usize, i64)> = Vec::new();
        for (i, c) in visited.iter().enumerate() {
            assert!(text.is_char_boundary(c.offset), "{text:?} {c:?}");
            let (k, x) = (block.line_of(*c), x_of(&block, *c));
            let key = (k, (x * 100.0).round() as i64);
            assert!(!seen.contains(&key), "{text:?}: {c:?} visited twice");
            seen.push(key);
            if let Some(prev) = i.checked_sub(1).map(|j| visited[j]) {
                let pk = block.line_of(prev);
                if pk == k {
                    assert!(
                        x > x_of(&block, prev),
                        "{text:?}: {prev:?} to {c:?} did not grow"
                    );
                } else {
                    let want = if rtl { pk.wrapping_sub(1) } else { pk + 1 };
                    assert_eq!(k, want, "{text:?}: lines {pk} to {k} of {n}");
                }
            }
        }
        // Left goes back through the same carets, to the start.
        let mut c = *visited.last().unwrap();
        for want in visited.iter().rev().skip(1) {
            assert_eq!(block.left(c), Step::To(*want), "{text:?} left of {c:?}");
            c = *want;
        }
        assert_eq!(block.left(c), if rtl { Step::After } else { Step::Before });
        // Every place a stop is at on a line is visited, except the start of a wrapped line that
        // stands at the offset the line before ended at, which is the same stop as that one.
        for (k, c) in stops(&block) {
            let line = &block.lines()[k];
            if c.offset > line.content_end {
                continue;
            }
            let x = x_of(&block, c);
            let found = visited
                .iter()
                .any(|v| block.line_of(*v) == k && near(x_of(&block, *v), x));
            let n = block.lines().len();
            let shared = (k > 0
                && c.offset == line.range.start
                && block.lines()[k - 1].range.end == c.offset)
                || (k + 1 < n
                    && c.offset == line.range.end
                    && block.lines()[k + 1].range.start == c.offset);
            assert!(
                found || shared,
                "{text:?}: stop {c:?} on line {k} is never visited: {:?} {:?}",
                block.lines(),
                (0..block.lines().len())
                    .map(|k| block.stops_of(k))
                    .collect::<Vec<_>>()
            );
        }
    }
    assert!(walked > 5000, "{walked}");
    // The generator reaches what it is meant to: right-to-left blocks, wrapped ones, mixed
    // scripts and boxes.
    assert!(
        rtl_blocks > 40 && wrapped > 100 && mixed > 40 && with_boxes > 100,
        "{rtl_blocks} {wrapped} {mixed} {with_boxes}"
    );
}

#[test]
fn the_two_sides_of_a_wrap_are_one_step_and_the_affinity_is_the_side() {
    let mut g = gfx();
    let block = shaped(&mut g, "aaaa bbbb cccc dddd", 30.0);
    let n = block.lines().len();
    assert!(n >= 3, "{n}");
    for k in 0..n - 1 {
        let line = &block.lines()[k];
        assert_eq!(line.range.end, block.lines()[k + 1].range.start);
        let end = block.line_end(Caret::at(line.range.start));
        assert_eq!(
            end,
            Caret {
                offset: line.range.end,
                affinity: Affinity::Upstream
            }
        );
        assert_eq!(block.line_of(end), k);
        let start = block.line_start(Caret::at(block.lines()[k + 1].range.start));
        assert_eq!(
            start,
            Caret {
                offset: line.range.end,
                affinity: Affinity::Downstream
            }
        );
        assert_eq!(block.line_of(start), k + 1);
        assert!(x_of(&block, end) > x_of(&block, start));
        // Right from the end of the line goes into the next one and past the shared offset.
        match block.right(end) {
            Step::To(c) => {
                assert_eq!(block.line_of(c), k + 1);
                assert!(c.offset > line.range.end, "{c:?}");
            }
            other => panic!("{other:?}"),
        }
        // And left from the start of the next line goes up and past it too.
        match block.left(start) {
            Step::To(c) => {
                assert_eq!(block.line_of(c), k);
                assert!(c.offset < line.range.end, "{c:?}");
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn up_and_down_land_on_the_stop_nearest_the_goal_and_the_first_and_last_line_leave() {
    let mut g = gfx();
    let mut rng = Lcg(77);
    let mut checks = 0;
    for (text, block) in blocks(&mut g, 40, true) {
        let n = block.lines().len();
        let width = block.width().max(10.0);
        for c in walk(&block) {
            let k = block.line_of(c);
            let goals = [
                x_of(&block, c),
                -7.0,
                1e6,
                f32::NAN,
                rng.next(1000) as f32 * width / 1000.0,
            ];
            for goal in goals {
                let g0 = if goal.is_nan() { 0.0 } else { goal };
                for (target, step) in [
                    (k.checked_sub(1), block.line_up(c, goal)),
                    (Some(k + 1).filter(|&t| t < n), block.line_down(c, goal)),
                ] {
                    let Some(t) = target else {
                        let want = if step == block.line_up(c, goal) && k == 0 {
                            Step::Before
                        } else {
                            Step::After
                        };
                        assert_eq!(step, want, "{text:?} {c:?} on line {k} of {n}");
                        continue;
                    };
                    let Step::To(r) = step else {
                        panic!("{text:?} {c:?}: {step:?}")
                    };
                    assert_eq!(block.line_of(r), t, "{text:?} {c:?} goal {goal}");
                    let best = stops(&block)
                        .into_iter()
                        .filter(|(l, s)| *l == t && s.offset <= block.lines()[t].content_end)
                        .map(|(_, s)| (x_of(&block, s) - g0).abs())
                        .fold(f32::INFINITY, f32::min);
                    let got = (x_of(&block, r) - g0).abs();
                    assert!(
                        best.is_infinite() || got <= best + 0.02,
                        "{text:?}: from {c:?} to line {t} at {goal}: {r:?} is {got} away, best {best}"
                    );
                    assert_eq!(block.caret_on_line(t, goal), r);
                    checks += 1;
                }
            }
        }
    }
    assert!(checks > 20000, "{checks}");
}

#[test]
fn the_ends_of_a_line_are_its_extreme_stops_in_the_direction_of_the_text_and_stop_before_a_break() {
    let mut g = gfx();
    for (text, block) in blocks(&mut g, 60, true) {
        let rtl = block.base_rtl();
        for (k, line) in block.lines().iter().enumerate() {
            let xs: Vec<f32> = stops(&block)
                .into_iter()
                .filter(|(l, s)| *l == k && s.offset <= line.content_end)
                .map(|(_, s)| x_of(&block, s))
                .collect();
            let probe = Caret::at(line.range.start);
            let probe = if block.line_of(probe) == k {
                probe
            } else {
                Caret {
                    offset: line.range.start,
                    affinity: Affinity::Downstream,
                }
            };
            let (s, e) = (block.line_start(probe), block.line_end(probe));
            let info = || {
                format!(
                    "{text:?} line {k} probe {probe:?} s {s:?} e {e:?}: {:?} {:?}",
                    block.lines(),
                    block.stops_of(k)
                )
            };
            assert_eq!(block.line_of(s), k, "{}", info());
            assert_eq!(block.line_of(e), k, "{}", info());
            // Whichever caret of the line it is asked from, the answer is the same.
            assert_eq!(block.line_start(e), s);
            assert_eq!(block.line_end(s), e);
            assert!(e.offset <= line.content_end);
            if line.content_end < line.range.end {
                assert_eq!(&text[line.content_end..line.range.end], "\n");
                if !xs.is_empty() {
                    let c = if rtl { s } else { e };
                    let _ = c;
                }
            }
            if xs.is_empty() {
                continue;
            }
            let (lo, hi) = (
                xs.iter().cloned().fold(f32::INFINITY, f32::min),
                xs.iter().cloned().fold(f32::NEG_INFINITY, f32::max),
            );
            let (sx, ex) = (x_of(&block, s), x_of(&block, e));
            if rtl {
                assert!(
                    near(sx, hi) && near(ex, lo),
                    "{text:?} line {k}: {sx} {ex} of {lo}..{hi}"
                );
            } else {
                assert!(
                    near(sx, lo) && near(ex, hi),
                    "{text:?} line {k}: {sx} {ex} of {lo}..{hi}"
                );
            }
        }
    }
}

#[test]
fn the_end_of_a_line_before_a_break_is_the_offset_of_the_break() {
    let mut g = gfx();
    let block = shaped(&mut g, "ab\ncd\n\nef\n", 400.0);
    let ends: Vec<usize> = (0..block.lines().len())
        .map(|k| {
            block
                .line_end(Caret::at(block.lines()[k].range.start))
                .offset
        })
        .collect();
    assert_eq!(ends, [2, 5, 6, 9, 10]);
    assert_eq!(block.lines().len(), 5);
    // The end of the text after its last break is on its own, empty, last line.
    assert_eq!(block.line_of(block.line_end(Caret::at(10))), 4);
}

#[test]
fn the_word_steps_are_the_text_fields_rule_on_the_same_text() {
    let mut g = gfx();
    let mut steps = 0;
    for (text, block) in blocks(&mut g, 60, false).into_iter().step_by(2) {
        for i in boundaries(&text) {
            let before = block.word_before(i);
            let after = block.word_after(i);
            if i == 0 {
                assert_eq!(before, Step::Before);
            } else {
                let Step::To(c) = before else {
                    panic!("{before:?}")
                };
                assert_eq!(c.offset, prev_word(&text, i), "{text:?} before {i}");
            }
            if i == text.len() {
                assert_eq!(after, Step::After);
            } else {
                let Step::To(c) = after else {
                    panic!("{after:?}")
                };
                assert_eq!(c.offset, next_word(&text, i), "{text:?} after {i}");
            }
            steps += 1;
        }
    }
    assert!(steps > 1000);
}

#[test]
fn a_box_is_a_word_of_its_own_for_the_word_steps_and_a_double_click() {
    let mut g = gfx();
    let text = format!("ab {OBJ}{OBJ} cd!{OBJ}ef");
    let block = shaped_as(&mut g, &text, 400.0, Align::Start);
    let word = |s: Step| match s {
        Step::To(c) => c.offset,
        other => panic!("{other:?}"),
    };
    let at = |needle: usize| text.match_indices(OBJ).nth(needle).unwrap().0;
    assert_eq!(word(block.word_after(0)), 2);
    assert_eq!(word(block.word_after(2)), at(0) + 3);
    assert_eq!(word(block.word_after(at(0) + 3)), at(1) + 3);
    assert_eq!(word(block.word_after(at(1) + 3)), at(1) + 3 + 3);
    assert_eq!(
        word(block.word_after(at(1) + 4)),
        at(2) - 1,
        "the word stops before a box that follows it"
    );
    assert_eq!(word(block.word_before(at(1) + 3)), at(1));
    assert_eq!(word(block.word_before(at(1))), at(0));
    assert_eq!(word(block.word_before(at(0))), 0);
    assert_eq!(word(block.word_before(at(2) + 3)), at(2));
    assert_eq!(block.word_at(at(0)), at(0)..at(0) + 3);
    assert_eq!(
        block.word_at(at(1) + 3),
        at(1) + 3..at(1) + 4,
        "a space after a box"
    );
    assert_eq!(block.word_at(0), 0..2);
    assert_eq!(block.word_at(2), 2..3);
    assert_eq!(block.word_at(text.len()), text.len() - 2..text.len());
}

#[test]
fn a_word_at_a_place_is_the_run_of_its_kind_and_never_crosses_a_break() {
    let mut g = gfx();
    let block = shaped(&mut g, "hello, wor_ld\n  x", 400.0);
    assert_eq!(block.word_at(0), 0..5);
    assert_eq!(block.word_at(3), 0..5);
    assert_eq!(block.word_at(5), 5..6);
    assert_eq!(block.word_at(6), 6..7);
    assert_eq!(block.word_at(8), 7..13);
    assert_eq!(block.word_at(13), 7..13, "at a break it is the word before");
    assert_eq!(block.word_at(14), 14..16);
    assert_eq!(block.word_at(17), 16..17);
    assert_eq!(block.word_at(99), 16..17);
    let empty = shaped(&mut g, "", 100.0);
    assert_eq!(empty.word_at(0), 0..0);
    let breaks = shaped(&mut g, "\n\n", 100.0);
    assert_eq!(breaks.word_at(0), 0..0);
    assert_eq!(breaks.word_at(1), 1..1);
}

#[test]
fn the_grapheme_steps_are_the_segmenters_boundaries() {
    let mut g = gfx();
    let mut texts: Vec<String> = (0..80).map(|s| generate(s, 30, true)).collect();
    texts.push("e\u{301}\u{301}x\u{1F468}\u{200D}\u{1F469}y\u{1F1E9}\u{1F1EA}".into());
    for text in texts {
        let block = shaped_as(&mut g, &text, 400.0, Align::Start);
        let bounds: Vec<usize> = text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain([text.len()])
            .collect();
        for i in boundaries(&text) {
            let floor = *bounds.iter().rev().find(|&&b| b <= i).unwrap();
            assert_eq!(block.floor(i), floor, "{text:?} floor {i}");
            let before = bounds.iter().rev().find(|&&b| b < i).copied().unwrap_or(0);
            let after = bounds
                .iter()
                .find(|&&b| b > i)
                .copied()
                .unwrap_or(text.len());
            assert_eq!(block.grapheme_before(i), before, "{text:?} before {i}");
            assert_eq!(block.grapheme_after(i), after, "{text:?} after {i}");
        }
    }
}

#[test]
fn text_that_reads_from_the_right_walks_from_its_right_and_leaves_the_other_way() {
    let mut g = gfx();
    let text = format!("{ALEF}{BET}{ALEF}");
    let block = shaped(&mut g, &text, 400.0);
    assert!(block.base_rtl());
    assert!(!shaped(&mut g, "abc", 400.0).base_rtl());
    let start = block.line_start(Caret::at(0));
    assert_eq!(start.offset, 0);
    assert!(x_of(&block, start) > x_of(&block, block.line_end(Caret::at(0))));
    // Right goes toward the start of the text, and off the right end is the block before.
    assert_eq!(block.right(start), Step::Before);
    let end = block.line_end(Caret::at(0));
    assert_eq!(end.offset, text.len());
    assert_eq!(block.left(end), Step::After);
    match block.right(end) {
        Step::To(c) => assert_eq!(c.offset, text.len() - 2),
        other => panic!("{other:?}"),
    }
    assert_eq!(walk(&block).len(), 4);
    // In left-to-right text the same keys leave the other way.
    let latin = shaped(&mut g, "abc", 400.0);
    assert_eq!(latin.right(latin.line_end(Caret::at(0))), Step::After);
    assert_eq!(latin.left(Caret::at(0)), Step::Before);
}

#[test]
fn a_hebrew_run_in_left_to_right_text_is_walked_by_what_is_shown() {
    let mut g = gfx();
    let text = format!("ab {ALEF}{BET}{ALEF} cd");
    let block = shaped(&mut g, &text, 400.0);
    let visited = walk(&block);
    let xs: Vec<f32> = visited.iter().map(|c| x_of(&block, *c)).collect();
    assert!(xs.windows(2).all(|w| w[1] > w[0]));
    // The offsets go up, then down through the run, then up: the run is entered at its logical
    // end, which is its left side.
    let offsets: Vec<usize> = visited.iter().map(|c| c.offset).collect();
    let alef = text.find(ALEF).unwrap();
    let last = text.rfind(ALEF).unwrap();
    // Left to right: after "ab ", then the letters' starts from the last back to the first.
    assert_eq!(&offsets[3..7], [alef, last, alef + 2, alef], "{offsets:?}");
}

#[test]
fn nonsense_in_moves_nowhere_and_never_panics() {
    let mut g = gfx();
    let text = format!("a{OBJ}\u{5d0}e\u{301}\n");
    let boxes = boxes_of(&text);
    let blocks = [
        shaped_as(&mut g, &text, 50.0, Align::Start),
        shaped(&mut g, "", 100.0),
        shaped(&mut g, "\n", 100.0),
        RichLayouts::new().layout(&mut g, 1, 1, f32::NAN, 1.0, &BlockText::new("abc", style())),
        RichLayouts::new().layout(
            &mut g,
            1,
            1,
            100.0,
            0.0,
            &BlockText::new("abc", style()).boxes(&boxes),
        ),
    ];
    for block in blocks {
        for offset in [0, 1, 2, 3, 4, 5, 6, 7, 99, usize::MAX] {
            for affinity in [Affinity::Downstream, Affinity::Upstream] {
                let c = Caret { offset, affinity };
                for step in [
                    block.left(c),
                    block.right(c),
                    block.line_up(c, f32::NAN),
                    block.line_down(c, f32::INFINITY),
                    block.line_up(c, -3.0),
                ] {
                    if let Step::To(r) = step {
                        assert!(r.offset <= block.text_len());
                    }
                }
                let (s, e) = (block.line_start(c), block.line_end(c));
                assert!(s.offset <= block.text_len() && e.offset <= block.text_len());
            }
            for step in [block.word_before(offset), block.word_after(offset)] {
                if let Step::To(r) = step {
                    assert!(r.offset <= block.text_len());
                }
            }
            let w = block.word_at(offset);
            assert!(w.start <= w.end && w.end <= block.text_len());
            assert!(block.grapheme_before(offset) <= block.text_len());
            assert!(block.grapheme_after(offset) <= block.text_len());
            assert!(block.floor(offset) <= block.text_len());
        }
        assert!(block.caret_on_line(usize::MAX, f32::NAN).offset <= block.text_len());
        assert!(block.caret_on_line(0, f32::NEG_INFINITY).offset <= block.text_len());
    }
    let none =
        RichLayouts::new().layout(&mut g, 1, 1, f32::NAN, 1.0, &BlockText::new("abc", style()));
    assert_eq!(none.right(Caret::at(0)), Step::After);
    assert_eq!(none.left(Caret::at(0)), Step::Before);
    assert_eq!(none.line_down(Caret::at(0), 0.0), Step::After);
    assert_eq!(none.line_up(Caret::at(0), 0.0), Step::Before);
}

#[test]
fn an_empty_line_is_one_stop_and_the_walk_passes_through_it() {
    let mut g = gfx();
    let block = shaped(&mut g, "a\n\nb", 400.0);
    let offsets: Vec<usize> = walk(&block).iter().map(|c| c.offset).collect();
    assert_eq!(offsets, [0, 1, 2, 3, 4]);
    let c = Caret::at(2);
    assert_eq!(block.line_of(c), 1);
    assert_eq!(block.line_down(c, 1.0), Step::To(Caret::at(3)));
    assert_eq!(
        block.line_up(c, 5.0).clone(),
        Step::To(block.caret_on_line(0, 5.0))
    );
}

#[test]
fn lines_tile_the_text_even_when_a_line_holds_only_a_box() {
    let mut g = gfx();
    for text in [
        format!("ab {OBJ}{OBJ} cd{OBJ}"),
        format!("{OBJ}{OBJ}{OBJ}"),
        format!(
            "x{OBJ}
{OBJ}y"
        ),
    ] {
        for width in [8.0, 24.0, 60.0, 400.0] {
            let block = shaped_as(&mut g, &text, width, Align::Start);
            let mut end = 0;
            for (k, line) in block.lines().iter().enumerate() {
                assert_eq!(
                    line.range.start,
                    end,
                    "{text:?} at {width}: line {k} {:?}",
                    block.lines()
                );
                assert!(line.range.start <= line.content_end && line.content_end <= line.range.end);
                end = line.range.end;
            }
            assert_eq!(end, text.len(), "{text:?} at {width}");
            for b in block.boxes() {
                let k = block.line_of(Caret::at(b.at));
                assert!(
                    block.lines()[k].range.contains(&b.at),
                    "{text:?} at {width}: box {b:?}"
                );
            }
            // The walk visits both edges of every box.
            let visited: Vec<usize> = walk(&block).iter().map(|c| c.offset).collect();
            for b in block.boxes() {
                assert!(
                    visited.contains(&b.at) && visited.contains(&(b.at + 3)),
                    "{text:?} {visited:?}"
                );
            }
        }
    }
}

//! `visible_range` and `range_rects_many`: what shows, and many ranges asked about at once.
//! Nothing here depends on a font's widths: the expectations come from the layout itself, or
//! from the single-range call.

use std::ops::Range;

use super::layout::SHAPED;
use super::test_util::{Rig, ctrl, sized};
use super::*;
use crate::gfx::Rect;
use crate::keys::KeyName;

fn shaped() -> usize {
    SHAPED.with(|n| n.get())
}

fn paragraphs(n: usize) -> String {
    (0..n)
        .map(|i| format!("paragraph {i} has enough words to wrap in a narrow view of text\n"))
        .collect()
}

fn multibyte(n: usize) -> String {
    (0..n)
        .map(|i| {
            format!(
                "é{i} 日本語のテキスト 😀 e\u{301}e\u{301} naïve\tcafé wörds and more to wrap\n"
            )
        })
        .collect()
}

/// A text area scrolled `wheels` notches down (negative: to the end of the text).
fn scrolled(text: &str, wrap: bool, wheels: i32) -> Rig {
    let mut r = Rig::with(TextArea::with_text(text).wrap(wrap));
    r.area = sized(180.0, 120.0);
    if wheels < 0 {
        r.key(KeyName::End, ctrl());
    }
    for _ in 0..wheels.max(0) {
        r.a.wheel(&mut r.gfx, r.area, (5.0, 5.0), (0.0, -50.0));
    }
    r
}

/// The rectangles of the whole text that touch the view: what a range that covers exactly the
/// visible lines must give.
fn shown_rects(r: &mut Rig, text: &str) -> Vec<Rect> {
    let bottom = r.area.rect.bottom();
    r.a.range_rects(&mut r.gfx, r.area, 0..text.len())
        .into_iter()
        .filter(|q| q.y + q.h > r.area.rect.y && q.y < bottom)
        .collect()
}

#[test]
fn an_empty_text_or_an_area_that_cannot_show_text_has_an_empty_visible_range() {
    let mut r = Rig::new("");
    assert_eq!(r.a.visible_range(&mut r.gfx, r.area), 0..0);
    let mut r = Rig::new("some text");
    r.area = sized(0.0, 0.0);
    assert_eq!(r.a.visible_range(&mut r.gfx, r.area), 0..0);
    r.area = sized(f32::NAN, 100.0);
    assert_eq!(r.a.visible_range(&mut r.gfx, r.area), 0..0);
}

#[test]
fn a_short_text_is_visible_whole() {
    let text = "one\ntwo\n\nfour";
    for wrap in [true, false] {
        let mut r = Rig::with(TextArea::with_text(text).wrap(wrap));
        assert_eq!(r.a.visible_range(&mut r.gfx, r.area), 0..text.len());
    }
}

#[test]
fn the_visible_range_follows_the_scroll_and_covers_exactly_the_lines_in_view() {
    let text = paragraphs(300);
    for wrap in [true, false] {
        let mut ranges = Vec::new();
        for wheels in [0, 10, 40, -1] {
            let mut r = scrolled(&text, wrap, wheels);
            let v = r.a.visible_range(&mut r.gfx, r.area);
            assert!(v.start < v.end && v.end <= text.len(), "{v:?}");
            assert!(text.is_char_boundary(v.start) && text.is_char_boundary(v.end));
            // The rectangles of that range are those of the lines in view, no more, no less.
            let inside = r.a.range_rects(&mut r.gfx, r.area, v.clone());
            let expected = shown_rects(&mut r, &text);
            assert_eq!(inside, expected, "wrap {wrap}, {wheels} notches");
            assert!(!inside.is_empty());
            ranges.push(v);
        }
        assert_eq!(ranges[0].start, 0, "at the top");
        assert!(ranges[1].start > ranges[0].start && ranges[2].start > ranges[1].start);
        assert_eq!(
            ranges[3].end,
            text.len(),
            "at the bottom: the empty line after the last break"
        );
        assert!(ranges[3].start > ranges[2].start);
    }
}

#[test]
fn a_long_wrapped_paragraph_is_visible_by_its_lines() {
    let text = "a long paragraph of words that goes on and on ".repeat(120);
    let mut r = scrolled(&text, true, 20);
    let v = r.a.visible_range(&mut r.gfx, r.area);
    assert!(v.start > 0 && v.end < text.len(), "{v:?}");
    assert!(text.is_char_boundary(v.start) && text.is_char_boundary(v.end));
    let inside = r.a.range_rects(&mut r.gfx, r.area, v);
    assert_eq!(inside, shown_rects(&mut r, &text));
}

#[test]
fn the_visible_range_of_multibyte_text_is_on_character_boundaries() {
    let text = multibyte(120);
    for wrap in [true, false] {
        for width in [90.0, 180.0, 330.0] {
            for wheels in [0, 17, 60, -1] {
                let mut r = scrolled(&text, wrap, wheels);
                r.area = sized(width, 120.0);
                let v = r.a.visible_range(&mut r.gfx, r.area);
                assert!(text.is_char_boundary(v.start), "{v:?} at {width}");
                assert!(text.is_char_boundary(v.end), "{v:?} at {width}");
                assert!(v.start <= v.end);
                let inside = r.a.range_rects(&mut r.gfx, r.area, v);
                assert_eq!(inside, shown_rects(&mut r, &text));
            }
        }
    }
}

#[test]
fn a_horizontal_scroll_does_not_change_the_visible_range() {
    let text = paragraphs(50);
    let mut r = scrolled(&text, false, 3);
    let before = r.a.visible_range(&mut r.gfx, r.area);
    r.a.wheel(&mut r.gfx, r.area, (5.0, 5.0), (-3.0, 0.0));
    assert_eq!(r.a.visible_range(&mut r.gfx, r.area), before);
}

/// Words, empty ranges, ranges over lines and paragraphs, and nonsense.
fn many_ranges(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    for w in text.split(' ') {
        out.push(at..at + w.len());
        at += w.len() + 1;
    }
    let n = text.len();
    out.extend([
        0..0,
        5..5,
        n..n,
        0..n,
        0..n / 2,
        n / 3..n / 3 * 2,
        n - 3..n,
        // Inverted on purpose: the single call gives nothing for it, and so must the batch.
        Range { start: 10, end: 3 },
        n + 5..n + 9,
        n - 2..n + 100,
        0..usize::MAX,
        usize::MAX..usize::MAX,
        usize::MAX - 1..usize::MAX,
    ]);
    // Inside a character, when the text has one that is wide.
    for (i, c) in text
        .char_indices()
        .filter(|(_, c)| c.len_utf8() > 1)
        .take(6)
    {
        out.push(i + 1..i + c.len_utf8() + 4);
        out.push(i.saturating_sub(2)..i + 1);
    }
    out.push(15..15 + 40);
    out
}

fn assert_many_equals_single(r: &mut Rig, ranges: &[Range<usize>]) {
    let many = r.a.range_rects_many(&mut r.gfx, r.area, ranges);
    assert_eq!(many.len(), ranges.len());
    for (range, got) in ranges.iter().zip(&many) {
        let one = r.a.range_rects(&mut r.gfx, r.area, range.clone());
        assert_eq!(got, &one, "range {range:?}");
    }
}

#[test]
fn many_ranges_give_what_each_single_range_gives() {
    for text in [
        paragraphs(60),
        multibyte(40),
        "no break ".repeat(300),
        String::new(),
    ] {
        for wrap in [true, false] {
            for wheels in [0, 25, -1] {
                let mut r = scrolled(&text, wrap, wheels);
                let ranges = many_ranges(&text);
                if text.is_empty() {
                    let many = r.a.range_rects_many(&mut r.gfx, r.area, &[0..0, 0..5]);
                    assert_eq!(many, vec![Vec::<Rect>::new(), Vec::new()]);
                    continue;
                }
                assert_many_equals_single(&mut r, &ranges);
                let all = r.a.range_rects_many(&mut r.gfx, r.area, &ranges);
                assert!(
                    !(wrap || text.contains('\n')) || all.iter().any(|v| v.len() > 1),
                    "a range over several lines"
                );
            }
        }
    }
}

#[test]
fn many_ranges_in_any_order_and_repeated_give_the_same_each() {
    let text = paragraphs(20);
    let mut r = scrolled(&text, true, 2);
    let a = many_ranges(&text);
    let mut b = a.clone();
    b.reverse();
    b.extend(a.iter().cloned());
    let fwd = r.a.range_rects_many(&mut r.gfx, r.area, &a);
    let back = r.a.range_rects_many(&mut r.gfx, r.area, &b);
    for (i, got) in back.iter().enumerate() {
        let j = if i < a.len() {
            a.len() - 1 - i
        } else {
            i - a.len()
        };
        assert_eq!(got, &fwd[j]);
    }
    assert!(r.a.range_rects_many(&mut r.gfx, r.area, &[]).is_empty());
}

#[test]
fn many_ranges_in_an_area_that_cannot_show_text_are_all_empty() {
    let mut r = Rig::new("some text here");
    r.area = sized(0.0, 0.0);
    let many =
        r.a.range_rects_many(&mut r.gfx, r.area, &[0..4, 2..2, 0..99]);
    assert_eq!(many, vec![Vec::<Rect>::new(); 3]);
}

#[test]
fn a_change_of_text_width_or_scale_is_seen_by_the_next_call() {
    let text = paragraphs(30);
    let mut r = scrolled(&text, true, 0);
    let ranges = many_ranges(&text);
    let before = r.a.range_rects_many(&mut r.gfx, r.area, &ranges[..10]);
    let before_range = r.a.visible_range(&mut r.gfx, r.area);

    // An edit: what is asked is what a fresh area with the same text answers.
    r.a.set_caret(0);
    r.a.insert("XXXXXXXXXXXXXXXXXX ");
    let edited = r.a.text().to_owned();
    let ranges = many_ranges(&edited);
    let got = r.a.range_rects_many(&mut r.gfx, r.area, &ranges);
    let mut fresh = Rig::with(TextArea::with_text(&edited));
    fresh.area = r.area;
    fresh.a.set_caret(0);
    let want = fresh
        .a
        .range_rects_many(&mut fresh.gfx, fresh.area, &ranges);
    assert_eq!(got, want, "after an edit");
    assert_ne!(got[..10], before[..], "the text moved");
    assert_many_equals_single(&mut r, &ranges);

    // A new width and a new scale.
    for area in [sized(120.0, 120.0), sized(300.0, 120.0)] {
        r.area = area;
        let got = r.a.range_rects_many(&mut r.gfx, r.area, &ranges);
        let mut fresh = Rig::with(TextArea::with_text(&edited));
        fresh.area = area;
        fresh.a.set_caret(0);
        assert_eq!(got, fresh.a.range_rects_many(&mut fresh.gfx, area, &ranges));
        assert_many_equals_single(&mut r, &ranges);
    }
    r.area.scale = 1.5;
    assert_many_equals_single(&mut r, &ranges);
    let at_scale = r.a.range_rects_many(&mut r.gfx, r.area, &ranges);
    r.area.scale = 1.0;
    let at_one = r.a.range_rects_many(&mut r.gfx, r.area, &ranges);
    let v = r.a.visible_range(&mut r.gfx, r.area);
    assert!(v.end > v.start && v.start <= before_range.start + edited.len());
    // The same text at another scale is laid out again, not read from before.
    let mut fresh = Rig::with(TextArea::with_text(&edited));
    fresh.area = r.area;
    fresh.area.scale = 1.5;
    fresh.a.set_caret(0);
    assert_eq!(
        at_scale,
        fresh
            .a
            .range_rects_many(&mut fresh.gfx, fresh.area, &ranges)
    );
    assert_eq!(at_one, r.a.range_rects_many(&mut r.gfx, r.area, &ranges));
}

#[test]
fn many_ranges_lay_out_each_paragraph_once() {
    let text = format!(
        "{}\n{}",
        "wrapped words in a long paragraph ".repeat(100),
        paragraphs(3)
    );
    let mut r = Rig::new(&text);
    r.area = sized(200.0, 300.0);
    let words: Vec<Range<usize>> = {
        let mut at = 0;
        text.split(' ')
            .take(500)
            .map(|w| {
                let range = at..at + w.len();
                at += w.len() + 1;
                range
            })
            .collect()
    };
    assert!(words.len() >= 400);
    // The first call settles the view; count the next ones.
    r.a.range_rects(&mut r.gfx, r.area, 0..1);
    let start = shaped();
    r.a.range_rects(&mut r.gfx, r.area, 0..5);
    let one_call = shaped() - start;
    assert!(one_call >= 1);

    let start = shaped();
    let many = r.a.range_rects_many(&mut r.gfx, r.area, &words);
    let batched = shaped() - start;
    assert_eq!(
        batched, one_call,
        "the whole batch shapes what one call does"
    );

    let start = shaped();
    for (w, want) in words.iter().zip(&many) {
        assert_eq!(&r.a.range_rects(&mut r.gfx, r.area, w.clone()), want);
    }
    let single = shaped() - start;
    assert_eq!(
        single,
        one_call * words.len(),
        "one at a time shapes it for each word"
    );
}

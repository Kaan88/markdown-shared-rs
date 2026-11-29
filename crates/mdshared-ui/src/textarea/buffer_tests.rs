//! The text, its paragraph index, and the rules that need no layout.

use super::buffer::{Buffer, clean, fit};
use super::test_util::Lcg;

fn buf(text: &str) -> Buffer {
    let mut b = Buffer::default();
    b.set(clean(text));
    b
}

/// The paragraph starts counted again from the text, the plain way.
fn starts(text: &str) -> Vec<usize> {
    let mut v = vec![0];
    for (i, c) in text.char_indices() {
        if c == '\n' {
            v.push(i + 1);
        }
    }
    v
}

fn check_index(b: &Buffer) {
    let want = starts(b.text());
    assert_eq!(b.paras(), want.len());
    for (i, &s) in want.iter().enumerate() {
        assert_eq!(b.para(i).start, s, "paragraph {i} of {:?}", b.text());
        let end = want.get(i + 1).map_or(b.text().len(), |n| n - 1);
        assert_eq!(b.para(i).end, end);
    }
    assert_eq!(b.chars(), b.text().chars().count());
    for at in 0..=b.text().len() {
        let p = b.para_of(at);
        assert!(want[p] <= at, "byte {at} is not before its paragraph");
        assert!(want.get(p + 1).is_none_or(|&n| at < n));
    }
}

#[test]
fn every_line_break_becomes_a_newline_and_control_characters_but_the_tab_go() {
    assert_eq!(
        clean("a\r\nb\rc\nd\u{2028}e\u{2029}f\u{85}g"),
        "a\nb\nc\nd\ne\nf\ng"
    );
    assert_eq!(clean("x\ty\u{0}\u{7}\u{1b}[0mz\u{7f}"), "x\ty[0mz");
    assert_eq!(clean("\r\r\n"), "\n\n");
    assert_eq!(clean(""), "");
}

#[test]
fn an_empty_text_is_one_empty_paragraph() {
    let b = Buffer::default();
    assert_eq!(b.paras(), 1);
    assert_eq!(b.para(0), 0..0);
    assert_eq!(b.para_of(0), 0);
    assert_eq!(b.para_of(99), 0);
    assert_eq!(b.para(7), 0..0, "past the last paragraph is the end");
    assert_eq!(b.prev_grapheme(0), 0);
    assert_eq!(b.next_grapheme(0), 0);
    assert_eq!(b.word_at(0), 0..0);
}

#[test]
fn the_paragraph_index_agrees_with_a_count_after_pseudo_random_edits() {
    let mut b = buf("first\nsecond line\n\nfourth");
    let pieces = ["", "x", "\n", "ab\ncd", "\n\n", "ğü", "日本\n語", "😀"];
    let mut rng = Lcg(7);
    for _ in 0..400 {
        let len = b.text().len();
        let mut a = b.floor(rng.below(len + 1));
        let mut e = b.floor(rng.below(len + 1));
        if a > e {
            std::mem::swap(&mut a, &mut e);
        }
        let with = pieces[rng.below(pieces.len())];
        b.replace(a..e, with);
        check_index(&b);
    }
}

#[test]
fn grapheme_steps_keep_accents_joined_emoji_and_flags_whole() {
    // e + combining acute, a family joined with zero-width joiners, a flag, a line break.
    let family = "👨\u{200d}👩\u{200d}👧";
    let text = format!("e\u{301}{family}🇹🇷\nz");
    let b = buf(&text);
    let mut stops = vec![0];
    while *stops.last().unwrap() < b.len() {
        stops.push(b.next_grapheme(*stops.last().unwrap()));
    }
    let e = "e\u{301}".len();
    let f = e + family.len();
    let flag = f + "🇹🇷".len();
    assert_eq!(stops, [0, e, f, flag, flag + 1, flag + 2]);
    let mut back = vec![b.len()];
    while *back.last().unwrap() > 0 {
        back.push(b.prev_grapheme(*back.last().unwrap()));
    }
    back.reverse();
    assert_eq!(back, stops);
    // Inside a cluster is brought back to its start.
    assert_eq!(b.grapheme_floor(1), 0);
    assert_eq!(b.grapheme_floor(e + 4), e);
    assert_eq!(b.grapheme_floor(9999), b.len());
}

#[test]
fn a_line_break_is_a_word_step_of_its_own() {
    let b = buf("one two\n  three");
    assert_eq!(b.next_word(0), 3);
    assert_eq!(b.next_word(3), 7);
    assert_eq!(b.next_word(7), 8, "over the line break alone");
    assert_eq!(b.next_word(8), 15);
    assert_eq!(b.prev_word(15), 10);
    assert_eq!(
        b.prev_word(10),
        8,
        "the spaces before a word are skipped to the line's start"
    );
    assert_eq!(b.prev_word(8), 7);
    assert_eq!(b.prev_word(7), 4);
    assert_eq!(b.prev_word(0), 0);
    assert_eq!(b.next_word(15), 15);
}

#[test]
fn a_word_is_a_run_of_one_class_inside_its_paragraph() {
    let b = buf("foo_1  bar..baz\nqux");
    assert_eq!(b.word_at(1), 0..5);
    assert_eq!(b.word_at(5), 5..7);
    assert_eq!(b.word_at(10), 10..12);
    assert_eq!(
        b.word_at(15),
        12..15,
        "at the end of a paragraph, the word before it"
    );
    assert_eq!(b.word_at(16), 16..19);
    assert_eq!(
        buf("a\n\nb").word_at(2),
        2..2,
        "an empty paragraph has no word"
    );
}

#[test]
fn an_insert_cut_short_ends_on_a_cluster_boundary() {
    assert_eq!(fit("abc", 5), "abc");
    assert_eq!(fit("abc", 2), "ab");
    assert_eq!(fit("abc", 0), "");
    // Two chars of "e" + accent would split the cluster: it is left out whole.
    assert_eq!(fit("xe\u{301}y", 2), "x");
    assert_eq!(fit("xe\u{301}y", 3), "xe\u{301}");
}

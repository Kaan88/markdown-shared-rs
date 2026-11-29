//! Pseudo-random edits, selections, undo, redo, replace and find over text that is awkward to
//! fold and to cut, checked after every step against a whole new count and search.

use super::test_util::Lcg;
use super::*;

const PIECES: [&str; 17] = [
    "a", "A", "ab", "\n", "ß", "İ", "i̇", "é", "e\u{301}", "😀", "\t", " ", "x y", "\r\n", "ǅ", "ﬃ",
    "K",
];
const QUERIES: [&str; 9] = ["a", "ab", "i̇", "i", "ß", "ss", "İ", "k", "é"];
const START: &str = "abc\nİ ab ß\n\nA b";

/// A byte on a char boundary of `text`, its end included.
fn pick(g: &mut Lcg, text: &str) -> usize {
    text.floor_char_boundary(g.below(text.len() + 1))
}

#[test]
fn pseudo_random_editing_keeps_the_index_the_matches_and_undo_right() {
    for seed in 0..300u64 {
        let mut g = Lcg(seed * 7919 + 1);
        let mut a = TextArea::with_text(START);
        let opts = FindOptions {
            match_case: g.below(2) == 0,
            whole_word: g.below(2) == 0,
        };
        let query = QUERIES[g.below(QUERIES.len())];
        a.set_find(query, opts);
        for step in 0..60 {
            let piece = PIECES[g.below(PIECES.len())];
            let (x, y) = (pick(&mut g, a.text()), pick(&mut g, a.text()));
            let op = g.below(11);
            match op {
                0 | 1 => {
                    a.insert(piece);
                }
                2 => a.select_range(x.min(y)..x.max(y)),
                3 => {
                    a.erase(g.below(2) == 0, g.below(2) == 0);
                }
                4 => {
                    a.undo();
                }
                5 => {
                    a.redo();
                }
                6 => {
                    a.replace_all(piece);
                }
                7 => {
                    a.replace(piece);
                }
                8 => {
                    a.find_next();
                }
                9 => {
                    a.replace_range(x..y, piece);
                }
                _ => {
                    a.find_previous();
                }
            }
            let at = format!("seed {seed} step {step} op {op} text {:?}", a.text());
            let mut fresh = TextArea::with_text(a.text());
            fresh.set_find(query, opts);
            assert_eq!(a.matches(), fresh.matches(), "{at}");
            let (caret, anchor) = a.caret();
            assert!(a.text().is_char_boundary(caret), "{at}");
            assert!(a.text().is_char_boundary(anchor), "{at}");
            assert_eq!(a.char_count(), a.text().chars().count(), "{at}");
            assert_eq!(a.paragraphs(), a.text().split('\n').count(), "{at}");
            assert!(!a.text().contains('\r'), "{at}");
        }
        while a.undo() {}
        assert_eq!(a.text(), START, "undo all, seed {seed}");
    }
}

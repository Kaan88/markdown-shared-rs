//! Find and replace.

use std::ops::Range;

use super::test_util::{Lcg, Rig, ctrl, none, shift};
use super::*;
use crate::keys::KeyName;

const CASE: FindOptions = FindOptions {
    match_case: true,
    whole_word: false,
};
const WORD: FindOptions = FindOptions {
    match_case: false,
    whole_word: true,
};

/// Every match found the plain way: at each char boundary, compare the lower-cased chars.
fn plain(text: &str, query: &str, opts: FindOptions) -> Vec<Range<usize>> {
    let lower = |s: &str| -> Vec<char> {
        if opts.match_case {
            s.chars().collect()
        } else {
            s.chars().flat_map(char::to_lowercase).collect()
        }
    };
    let q = lower(query);
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let mut found = None;
        let mut j = i;
        let mut got = Vec::new();
        for c in text[i..].chars() {
            got.extend(lower(&c.to_string()));
            j += c.len_utf8();
            if got.len() >= q.len() {
                if got == q {
                    found = Some(j);
                }
                break;
            }
        }
        if let Some(end) = found.filter(|_| !q.is_empty() && !text[i..j].contains('\n')) {
            let word = |c: char| c.is_alphanumeric() || c == '_';
            let before = text[..i].chars().next_back();
            let after = text[end..].chars().next();
            let first = text[i..end].chars().next().unwrap();
            let last = text[i..end].chars().next_back().unwrap();
            let ok = !opts.whole_word
                || (!(word(first) && before.is_some_and(word))
                    && !(word(last) && after.is_some_and(word)));
            if ok {
                out.push(i..end);
                i = end;
                continue;
            }
        }
        i += text[i..].chars().next().unwrap().len_utf8();
    }
    out
}

#[test]
fn every_match_is_counted_and_next_and_previous_wrap_around() {
    let mut a = TextArea::with_text("cat Cat\ncatalog\nCAT");
    let s = a.set_find("cat", FindOptions::default());
    assert_eq!(
        s,
        FindStatus {
            current: None,
            total: 4
        }
    );
    assert_eq!(
        a.find_next(),
        Some(FindStatus {
            current: Some(0),
            total: 4
        })
    );
    assert_eq!(a.selection(), 0..3);
    assert_eq!(a.find_next().unwrap().current, Some(1));
    assert_eq!(a.find_next().unwrap().current, Some(2));
    assert_eq!(a.find_next().unwrap().current, Some(3));
    assert_eq!(
        a.find_next().unwrap().current,
        Some(0),
        "past the last, the first"
    );
    assert_eq!(
        a.find_previous().unwrap().current,
        Some(3),
        "before the first, the last"
    );
    assert_eq!(a.find_previous().unwrap().current, Some(2));
    assert_eq!(a.selected_text(), "cat");
    // From a caret in the middle, the next match after it.
    a.set_caret(9);
    assert_eq!(a.find_next().unwrap().current, Some(3));
    a.set_caret(9);
    assert_eq!(a.find_previous().unwrap().current, Some(1));
    assert_eq!(a.set_find("cat", CASE).total, 2);
    assert_eq!(a.set_find("cat", WORD).total, 3, "not inside \"catalog\"");
}

#[test]
fn an_empty_query_or_a_query_past_a_line_break_finds_what_it_can() {
    let mut a = TextArea::with_text("one\ntwo");
    assert_eq!(a.set_find("", FindOptions::default()).total, 0);
    assert_eq!(a.find_next(), None);
    assert_eq!(a.selection(), 0..0, "no match leaves the selection alone");
    assert_eq!(a.set_find("one\ntwo", FindOptions::default()).total, 1);
    assert_eq!(a.find_query(), "one");
    a.clear_find();
    assert_eq!(a.find_status(), FindStatus::default());
    assert!(a.matches().is_empty());
}

#[test]
fn case_blind_find_compares_each_char_in_lower_case() {
    let text = "İstanbul ISTANBUL ıstanbul Straße STRASSE ÇAY çay";
    let mut a = TextArea::with_text(text);
    for (q, n) in [
        ("çay", 2),
        ("ÇAY", 2),
        ("straße", 1),
        ("strasse", 1),
        ("istanbul", 1),
    ] {
        let got = a.set_find(q, FindOptions::default()).total;
        assert_eq!(got, n, "{q}");
        assert_eq!(a.matches(), plain(text, q, FindOptions::default()), "{q}");
    }
    assert_eq!(
        a.set_find("i̇stanbul", FindOptions::default()).total,
        1,
        "İ folds to i and a dot"
    );
}

#[test]
fn matches_found_after_pseudo_random_edits_are_those_of_a_whole_new_search() {
    let mut r = Rig::new("the cat sat\non the mat\nthe end");
    let mut rng = Lcg(11);
    let pieces = ["the", "e", " ", "\n", "THE", "ğ", "th", "", "the_"];
    for opts in [FindOptions::default(), CASE, WORD] {
        r.a.set_find("the", opts);
        for _ in 0..200 {
            let len = r.a.text().len();
            let at = rng.below(len + 1);
            let to = rng.below(len + 1);
            r.a.replace_range(at.min(to)..at.max(to), pieces[rng.below(pieces.len())]);
            if rng.below(5) == 0 {
                r.a.undo();
            }
            assert_eq!(
                r.a.matches(),
                plain(r.a.text(), "the", opts),
                "{:?}",
                r.a.text()
            );
        }
    }
}

#[test]
fn replace_takes_the_selected_match_and_moves_on_as_one_undo_step() {
    let mut a = TextArea::with_text("a b a b a");
    a.set_find("a", FindOptions::default());
    assert!(!a.replace("x"), "not on a match: it only selects the first");
    assert_eq!(a.selection(), 0..1);
    assert!(a.replace("xy"));
    assert_eq!(a.text(), "xy b a b a");
    assert_eq!(
        a.find_status(),
        FindStatus {
            current: Some(0),
            total: 2
        }
    );
    assert_eq!(a.selection(), 5..6);
    assert!(a.undo());
    assert_eq!(a.text(), "a b a b a");
    assert_eq!(a.find_status().total, 3);
}

#[test]
fn replace_all_is_one_pass_one_step_and_leaves_the_caret_after_the_last() {
    let mut a = TextArea::with_text("cat\ncat cat\ndog");
    a.set_find("cat", FindOptions::default());
    assert_eq!(a.replace_all("kitten"), 3);
    assert_eq!(a.text(), "kitten\nkitten kitten\ndog");
    assert_eq!(a.caret(), (20, 20));
    assert_eq!(a.find_status().total, 0);
    assert_eq!(a.paragraphs(), 3);
    assert_eq!(a.undo_steps(), 1);
    assert!(a.undo());
    assert_eq!(a.text(), "cat\ncat cat\ndog");
    assert_eq!(
        a.find_status().total,
        3,
        "the matches come back with the text"
    );
    assert!(a.redo());
    assert_eq!(a.text(), "kitten\nkitten kitten\ndog");
    // A replacement with a line break splits the paragraphs, and the index follows.
    a.set_find("kitten", CASE);
    assert_eq!(a.replace_all("a\nb"), 3);
    assert_eq!(a.paragraphs(), 6);
    assert_eq!(a.replace_all("z"), 0);
}

#[test]
fn ctrl_f_asks_for_the_bar_and_f3_steps_through_the_matches() {
    let mut r = Rig::new("one two one");
    r.a.select_range(4..7);
    assert_eq!(r.key(KeyName::Char('f'), ctrl()), Outcome::Find);
    assert_eq!(r.a.find_seed(), Some("two"));
    assert_eq!(
        r.key(KeyName::F(3), none()),
        Outcome::Unused,
        "no query yet"
    );
    r.a.set_find("one", FindOptions::default());
    assert_eq!(r.key(KeyName::F(3), none()), Outcome::Redraw);
    assert_eq!(r.a.selection(), 8..11);
    assert_eq!(r.key(KeyName::F(3), shift()), Outcome::Redraw);
    assert_eq!(r.a.selection(), 0..3);
    assert_eq!(
        r.key(KeyName::Escape, none()),
        Outcome::Unused,
        "Escape is the caller's"
    );
    r.a.select_range(0..8);
    r.a.insert("a\nb");
    r.a.select_range(0..3);
    assert_eq!(
        r.a.find_seed(),
        None,
        "a selection over a line break seeds nothing"
    );
}

#[test]
fn a_replacement_past_the_maximum_length_is_refused_whole() {
    let mut a = TextArea::with_text("ab ab ab").max_chars(10);
    a.set_find("ab", FindOptions::default());
    // Three more chars each: one fits in the two to spare only if it grows by at most two.
    a.find_next();
    let sel = a.selection();
    assert!(!a.replace("abcde"));
    assert_eq!(a.text(), "ab ab ab");
    assert_eq!(a.selection(), sel, "the refused match stays selected");
    // Two chars each would be six more in all: none is made, not only the first.
    assert_eq!(a.replace_all("abcd"), 0);
    assert_eq!(a.text(), "ab ab ab");
    assert_eq!(a.undo_steps(), 0);
    // Exactly to the maximum is allowed.
    assert!(a.replace("abcd"));
    assert_eq!(a.char_count(), 10);
    a.undo();
    // A text already longer takes replacements that do not make it longer.
    a.set_max_chars(Some(3));
    assert_eq!(a.replace_all("abc"), 0);
    assert_eq!(a.replace_all("cd"), 3);
    assert_eq!(a.text(), "cd cd cd");
    a.set_find("cd", FindOptions::default());
    assert_eq!(a.replace_all(""), 3);
    assert_eq!(a.text(), "  ");
}

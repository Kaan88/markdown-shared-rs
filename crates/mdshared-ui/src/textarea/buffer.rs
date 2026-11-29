//! The text of a text area and its paragraph index: where each hard line starts, kept up to date
//! by every edit, so finding the paragraph of a byte is a binary search and not a scan of the
//! text. Also the text rules that need no layout: what typed and pasted text is cleaned to,
//! grapheme steps, and the word and paragraph around a byte.

use std::ops::Range;
use unicode_segmentation::GraphemeCursor;

use crate::textfield::{Class, class};

/// The text, the start of every paragraph, and the number of chars.
#[derive(Clone, Debug)]
pub(super) struct Buffer {
    text: String,
    /// The byte offset where each paragraph starts: `starts[0]` is 0, and each later one is one
    /// past a `\n`. Never empty: an empty text is one empty paragraph.
    starts: Vec<usize>,
    /// The number of chars in `text`, for the maximum length.
    chars: usize,
}

impl Default for Buffer {
    fn default() -> Buffer {
        Buffer {
            text: String::new(),
            starts: vec![0],
            chars: 0,
        }
    }
}

impl Buffer {
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    pub(super) fn len(&self) -> usize {
        self.text.len()
    }

    pub(super) fn chars(&self) -> usize {
        self.chars
    }

    /// The number of paragraphs: one more than the number of `\n`.
    pub(super) fn paras(&self) -> usize {
        self.starts.len()
    }

    /// The paragraph that holds byte `at` (a `\n` belongs to the paragraph it ends). A byte past
    /// the end is in the last paragraph.
    pub(super) fn para_of(&self, at: usize) -> usize {
        self.starts.partition_point(|&s| s <= at).saturating_sub(1)
    }

    /// The bytes of paragraph `i`, without its `\n`. Past the last paragraph, an empty range at
    /// the end of the text.
    pub(super) fn para(&self, i: usize) -> Range<usize> {
        let Some(&start) = self.starts.get(i) else {
            return self.text.len()..self.text.len();
        };
        let end = self
            .starts
            .get(i + 1)
            .map_or(self.text.len(), |&next| next - 1);
        start..end
    }

    /// Replaces the bytes `range` (char boundaries, already checked) with `with` (clean text),
    /// keeping the paragraph index and the char count. Linear in the length of the text past the
    /// edit (the bytes move) and in the number of paragraphs after it (their starts move), which
    /// for a megabyte is tens of microseconds.
    pub(super) fn replace(&mut self, range: Range<usize>, with: &str) {
        let (a, b) = (range.start, range.end);
        self.chars = self.chars - self.text[a..b].chars().count() + with.chars().count();
        self.text.replace_range(a..b, with);
        // The paragraphs that started inside the replaced bytes are gone; those after them move.
        let first = self.starts.partition_point(|&s| s <= a);
        let after = self.starts.partition_point(|&s| s <= b);
        let delta = with.len() as isize - (b - a) as isize;
        let new: Vec<usize> = with.match_indices('\n').map(|(i, _)| a + i + 1).collect();
        self.starts.splice(first..after, new);
        let from = first + with.matches('\n').count();
        for s in &mut self.starts[from..] {
            *s = (*s as isize + delta) as usize;
        }
    }

    /// Replaces the whole text with `text` (clean) and indexes it again.
    pub(super) fn set(&mut self, text: String) {
        self.text = text;
        self.rebuild();
    }

    fn rebuild(&mut self) {
        self.starts.clear();
        self.starts.push(0);
        self.starts
            .extend(self.text.match_indices('\n').map(|(i, _)| i + 1));
        self.chars = self.text.chars().count();
    }

    /// `at` brought into the text and back to the start of the char it falls in.
    pub(super) fn floor(&self, at: usize) -> usize {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        at
    }

    /// The grapheme boundary before `at`: inside a paragraph the start of the cluster before it,
    /// at the start of a paragraph the `\n` before it. 0 stays 0.
    pub(super) fn prev_grapheme(&self, at: usize) -> usize {
        let p = self.para(self.para_of(at));
        if at <= p.start {
            return at.saturating_sub(1).min(p.start.saturating_sub(1));
        }
        let piece = &self.text[p.clone()];
        let mut cur = GraphemeCursor::new(at - p.start, piece.len(), true);
        match cur.prev_boundary(piece, 0) {
            Ok(Some(b)) => p.start + b,
            _ => self.floor(at - 1),
        }
    }

    /// The grapheme boundary after `at`: inside a paragraph the end of the cluster after it, at
    /// the end of a paragraph past its `\n`. The end of the text stays.
    pub(super) fn next_grapheme(&self, at: usize) -> usize {
        let p = self.para(self.para_of(at));
        if at >= p.end {
            return (at + 1).min(self.text.len());
        }
        let piece = &self.text[p.clone()];
        let mut cur = GraphemeCursor::new(at - p.start, piece.len(), true);
        match cur.next_boundary(piece, 0) {
            Ok(Some(b)) => p.start + b,
            _ => p.end,
        }
    }

    /// `at` moved back to the grapheme boundary at or before it, so a caret given from outside
    /// never stands inside a cluster.
    pub(super) fn grapheme_floor(&self, at: usize) -> usize {
        let at = self.floor(at);
        let p = self.para(self.para_of(at));
        if at <= p.start || at >= p.end {
            return at;
        }
        let piece = &self.text[p.clone()];
        let mut cur = GraphemeCursor::new(at - p.start, piece.len(), true);
        match cur.is_boundary(piece, 0) {
            Ok(true) => at,
            _ => match cur.prev_boundary(piece, 0) {
                Ok(Some(b)) => p.start + b,
                _ => at,
            },
        }
    }

    /// The start of the word before `at`, by [`crate::textfield`]'s rule (skip spaces, then one
    /// run of letters and digits or of other symbols), inside the paragraph; at a paragraph's
    /// start, the end of the paragraph before (a line break is a word step of its own).
    pub(super) fn prev_word(&self, at: usize) -> usize {
        let p = self.para(self.para_of(at));
        if at <= p.start {
            return at.saturating_sub(1);
        }
        p.start + crate::textfield::prev_word(&self.text[p.clone()], at - p.start)
    }

    /// The end of the word after `at`, by the same rule; at a paragraph's end, the start of the
    /// next paragraph.
    pub(super) fn next_word(&self, at: usize) -> usize {
        let p = self.para(self.para_of(at));
        if at >= p.end {
            return (at + 1).min(self.text.len());
        }
        p.start + crate::textfield::next_word(&self.text[p.clone()], at - p.start)
    }

    /// The word (or run of spaces, or of symbols) around `at`, inside its paragraph: what a
    /// double click selects. The char at `at` decides the class; at a paragraph's end, the char
    /// before it. An empty paragraph gives an empty range.
    pub(super) fn word_at(&self, at: usize) -> Range<usize> {
        let p = self.para(self.para_of(at));
        let piece = &self.text[p.clone()];
        if piece.is_empty() {
            return p.start..p.start;
        }
        let at = (at - p.start).min(piece.len());
        let (start, c) = if at < piece.len() {
            (at, piece[at..].chars().next().unwrap_or(' '))
        } else {
            piece.char_indices().next_back().unwrap_or((0, ' '))
        };
        let k = class(c);
        let mut a = start;
        for (i, ch) in piece[..start].char_indices().rev() {
            if class(ch) != k {
                break;
            }
            a = i;
        }
        let mut b = start;
        for ch in piece[start..].chars() {
            if class(ch) != k {
                break;
            }
            b += ch.len_utf8();
        }
        p.start + a..p.start + b
    }
}

/// Whether `c` is a word character by [`crate::textfield`]'s classes, for whole-word find.
pub(super) fn is_word(c: char) -> bool {
    class(c) == Class::Word
}

/// Typed or pasted text as the text area keeps it: every line break (`\r\n`, `\r`, U+2028,
/// U+2029, U+0085) becomes `\n`, a tab stays, and every other control character is dropped.
pub(super) fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                chars.next_if_eq(&'\n');
                out.push('\n');
            }
            '\n' | '\u{2028}' | '\u{2029}' | '\u{85}' => out.push('\n'),
            '\t' => out.push('\t'),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// The longest start of `text` that has at most `room` chars and ends on a grapheme boundary,
/// for an insert that the maximum length cuts short.
pub(super) fn fit(text: &str, room: usize) -> &str {
    let Some((end, _)) = text.char_indices().nth(room) else {
        return text;
    };
    let mut cur = GraphemeCursor::new(end, text.len(), true);
    let end = match cur.is_boundary(text, 0) {
        Ok(true) => end,
        _ => cur.prev_boundary(text, 0).ok().flatten().unwrap_or(0),
    };
    &text[..end]
}

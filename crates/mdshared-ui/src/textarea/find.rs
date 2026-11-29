//! Find and replace in a text area: the query and its options, every match kept up to date as
//! the text changes (only the paragraphs an edit touched are searched again), next and previous
//! with wrapping, the "3 of 17" count, and replace and replace all as one undo step each.

use std::ops::Range;

use super::TextArea;
use super::buffer::{self, is_word};
use super::history::{Edit, Kind};

/// How a find query matches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FindOptions {
    /// Letters match only in the same case. Off: each char is compared in lower case (Unicode's
    /// lower-case mapping, char by char, so "STRASSE" does not find "straße").
    pub match_case: bool,
    /// A match must not start or end in the middle of a word: the char before a match that
    /// starts with a letter, a digit or `_` is not one of those, and the same after its end.
    pub whole_word: bool,
}

/// Where find stands: `total` matches, and `current`, the index among them (0 for the first)
/// of the match the selection is exactly on, if it is on one. "3 of 17" is
/// `current + 1` of `total`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindStatus {
    pub current: Option<usize>,
    pub total: usize,
}

/// The query and its matches, sorted, never overlapping, each inside one paragraph.
#[derive(Clone, Debug, Default)]
pub(super) struct Finder {
    query: String,
    options: FindOptions,
    /// The query in lower case, char by char, when matching ignores case.
    folded: Vec<char>,
    matches: Vec<Range<usize>>,
}

impl Finder {
    fn active(&self) -> bool {
        !self.query.is_empty()
    }

    /// Searches the whole text again.
    pub(super) fn rescan(&mut self, text: &str) {
        self.matches.clear();
        if self.active() {
            self.matches = self.scan(text, 0..text.len());
        }
    }

    /// The bytes `lo..old_hi` became `lo..new_hi` (whole paragraphs; the rest moved by
    /// `delta`): their matches are found again, and the later ones moved.
    pub(super) fn edited(
        &mut self,
        text: &str,
        lo: usize,
        old_hi: usize,
        new_hi: usize,
        delta: isize,
    ) {
        if !self.active() {
            return;
        }
        let first = self.matches.partition_point(|m| m.start < lo);
        let after = self.matches.partition_point(|m| m.start <= old_hi);
        let found = self.scan(text, lo..new_hi);
        let n = found.len();
        self.matches.splice(first..after, found);
        for m in &mut self.matches[first + n..] {
            m.start = (m.start as isize + delta) as usize;
            m.end = (m.end as isize + delta) as usize;
        }
    }

    /// Every match whose start is in `range` of `text`.
    fn scan(&self, text: &str, range: Range<usize>) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let range = range.start.min(text.len())..range.end.min(text.len());
        if range.is_empty() {
            return out;
        }
        let ok = |m: &Range<usize>| !self.options.whole_word || whole_word(text, m);
        if self.options.match_case {
            let hay = &text[range.clone()];
            let mut from = 0;
            while let Some(i) = hay[from..].find(&self.query) {
                let m = range.start + from + i..range.start + from + i + self.query.len();
                if ok(&m) {
                    from = m.end - range.start;
                    out.push(m);
                } else {
                    from += i + hay[from + i..].chars().next().map_or(1, char::len_utf8);
                }
            }
            return out;
        }
        let ascii = self.query.is_ascii() && text[range.clone()].is_ascii();
        let mut i = range.start;
        while i < range.end {
            let end = if ascii {
                ascii_at(text.as_bytes(), i, range.end, self.query.as_bytes())
            } else {
                folded_at(text, i, range.end, &self.folded)
            };
            if let Some(end) = end {
                let m = i..end;
                if ok(&m) {
                    out.push(m);
                    i = end;
                    continue;
                }
            }
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
        out
    }
}

/// The end of a case-blind match of the ASCII `query` at byte `i` of the ASCII `hay`.
fn ascii_at(hay: &[u8], i: usize, limit: usize, query: &[u8]) -> Option<usize> {
    let end = i + query.len();
    (end <= limit && hay[i..end].eq_ignore_ascii_case(query)).then_some(end)
}

/// The end of a case-blind match at byte `i`: the text's chars, each in lower case, are the
/// query's folded chars, and the match ends on a char boundary.
fn folded_at(text: &str, i: usize, limit: usize, query: &[char]) -> Option<usize> {
    let mut k = 0;
    let mut j = i;
    for c in text[i..limit].chars() {
        for l in c.to_lowercase() {
            if query.get(k) != Some(&l) {
                return None;
            }
            k += 1;
        }
        j += c.len_utf8();
        if k == query.len() {
            return Some(j);
        }
    }
    None
}

/// Whether the match `m` starts and ends at word edges.
fn whole_word(text: &str, m: &Range<usize>) -> bool {
    let piece = &text[m.clone()];
    let (Some(first), Some(last)) = (piece.chars().next(), piece.chars().next_back()) else {
        return false;
    };
    let before = text[..m.start].chars().next_back();
    let after = text[m.end..].chars().next();
    !(is_word(first) && before.is_some_and(is_word))
        && !(is_word(last) && after.is_some_and(is_word))
}

impl TextArea {
    /// Sets the find query and its options, and finds every match; the selection does not move
    /// (call [`find_next`](Self::find_next) for that). The query is cut at its first line
    /// break; an empty query finds nothing. Returns where find stands.
    pub fn set_find(&mut self, query: &str, options: FindOptions) -> FindStatus {
        let query = buffer::clean(query);
        let query = query.split('\n').next().unwrap_or("").to_owned();
        let f = &mut self.finder;
        if f.query != query || f.options != options {
            f.folded = query.chars().flat_map(char::to_lowercase).collect();
            f.query = query;
            f.options = options;
            f.rescan(self.buf.text());
        }
        self.find_status()
    }

    /// The find query, empty when there is none.
    pub fn find_query(&self) -> &str {
        &self.finder.query
    }

    pub fn find_options(&self) -> FindOptions {
        self.finder.options
    }

    /// Forgets the query and its matches: nothing is highlighted any more. The selection stays.
    pub fn clear_find(&mut self) {
        self.finder = super::find::Finder::default();
    }

    /// Every match of the query, byte ranges in order.
    pub fn matches(&self) -> &[Range<usize>] {
        &self.finder.matches
    }

    /// How many matches there are, and which one is selected.
    pub fn find_status(&self) -> FindStatus {
        let sel = self.selection();
        let m = &self.finder.matches;
        let i = m.partition_point(|r| r.start < sel.start);
        let current = (m.get(i) == Some(&sel) && !sel.is_empty()).then_some(i);
        FindStatus {
            current,
            total: m.len(),
        }
    }

    /// Selects the first match that starts at or after the end of the selection (the caret
    /// when nothing is selected), or the first of all when there is none after it, and brings
    /// it into view at the next draw. Returns where find stands, or `None` when there is no
    /// match (the selection is left alone).
    pub fn find_next(&mut self) -> Option<FindStatus> {
        let m = &self.finder.matches;
        if m.is_empty() {
            return None;
        }
        let from = self.selection().end;
        let i = m.partition_point(|r| r.start < from);
        // Standing exactly on a match (no selection, caret at its start) finds that one.
        let r = m.get(i).unwrap_or(&m[0]).clone();
        self.select_found(r);
        Some(self.find_status())
    }

    /// Selects the last match that ends at or before the start of the selection, or the last of
    /// all when there is none before it. As [`find_next`](Self::find_next) otherwise.
    pub fn find_previous(&mut self) -> Option<FindStatus> {
        let m = &self.finder.matches;
        if m.is_empty() {
            return None;
        }
        let to = self.selection().start;
        let i = m.partition_point(|r| r.end <= to);
        let r = if i == 0 {
            m[m.len() - 1].clone()
        } else {
            m[i - 1].clone()
        };
        self.select_found(r);
        Some(self.find_status())
    }

    fn select_found(&mut self, r: Range<usize>) {
        self.set_selection(r.start, r.end);
        self.reveal = true;
    }

    /// Replaces the selected match with `with` and selects the next match, as Replace in a
    /// find bar does; when the selection is not on a match, only selects the next one. The
    /// replacement is one undo step. True when the text changed (never in a read-only area).
    ///
    /// A replacement that would take the text past the maximum length
    /// ([`set_max_chars`](Self::set_max_chars)) is refused, not cut: nothing changes, the match
    /// stays selected and the answer is false. In a text already longer than the maximum, a
    /// replacement that does not make it longer is made.
    pub fn replace(&mut self, with: &str) -> bool {
        if self.read_only {
            return false;
        }
        let changed = match self.find_status().current {
            Some(i) => {
                let r = self.finder.matches[i].clone();
                let clean = buffer::clean(with);
                let removed = self.buf.text()[r.clone()].chars().count();
                if self.grows_past_max(removed, clean.chars().count()) {
                    return false;
                }
                let end = r.start + clean.len();
                let edit = Edit {
                    at: r.start,
                    removed: self.buf.text()[r].to_owned(),
                    inserted: clean,
                };
                self.apply(vec![edit], (end, end), Kind::Other)
            }
            None => false,
        };
        self.find_next();
        changed
    }

    /// Replaces every match with `with`, in one pass over the text and as one undo step, and
    /// leaves the caret after the last replacement. Returns how many were replaced (0 in a
    /// read-only area, and when nothing matched).
    ///
    /// All or none: when the text with every match replaced would be past the maximum length
    /// and longer than it is, none is replaced and the answer is 0 (as
    /// [`replace`](Self::replace) refuses one).
    pub fn replace_all(&mut self, with: &str) -> usize {
        if self.read_only || self.finder.matches.is_empty() {
            return 0;
        }
        let clean = buffer::clean(with);
        let text = self.buf.text();
        let matches = &self.finder.matches;
        let removed = matches
            .iter()
            .map(|r| text[r.clone()].chars().count())
            .sum();
        let added = clean.chars().count().saturating_mul(matches.len());
        if self.grows_past_max(removed, added) {
            return 0;
        }
        let edits: Vec<Edit> = self
            .finder
            .matches
            .iter()
            .map(|r| Edit {
                at: r.start,
                removed: text[r.clone()].to_owned(),
                inserted: clean.clone(),
            })
            .collect();
        let n = edits.len();
        let grow = clean.len() as isize;
        let last = &edits[n - 1];
        let shift: isize = edits[..n - 1]
            .iter()
            .map(|e| grow - e.removed.len() as isize)
            .sum();
        let end = (last.at as isize + shift) as usize + clean.len();
        self.apply(edits, (end, end), Kind::Other);
        n
    }

    /// Whether taking `removed` chars out of the text and putting `added` in would make it
    /// longer and leave it past the maximum length.
    fn grows_past_max(&self, removed: usize, added: usize) -> bool {
        self.max_chars.is_some_and(|max| {
            added > removed && (self.buf.chars() - removed).saturating_add(added) > max
        })
    }
}

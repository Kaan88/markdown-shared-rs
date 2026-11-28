//! The words of a heading, and how they compare and appear in a note.

use super::{HeadingFault, MAX_HEADING_BYTES, MAX_HEADING_CHARS};
use std::collections::HashSet;

fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}' | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
            | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

fn edge_marks(s: &str) -> &str {
    s.trim_matches(|c: char| c == '#' || c.is_whitespace())
}

pub(super) fn clean(raw: &str) -> Result<String, HeadingFault> {
    let prefix = raw
        .get(..raw.floor_char_boundary(MAX_HEADING_BYTES))
        .unwrap_or_default();
    let folded = one_line(prefix, MAX_HEADING_BYTES);
    let short: String = edge_marks(&folded)
        .chars()
        .take(MAX_HEADING_CHARS)
        .collect();
    let words = edge_marks(&short);
    if words.contains("://") || words.contains('@') || words.to_ascii_lowercase().contains("www.") {
        return Err(HeadingFault::Address);
    }
    if !words.chars().any(char::is_alphanumeric) {
        return Err(HeadingFault::NoWords);
    }
    Ok(words.to_owned())
}

pub(super) fn one_line(raw: &str, max: usize) -> String {
    // Collapse before cutting, so one run of blanks takes the space of just one character.
    let mut count = 0;
    let mut out = String::new();
    let mut space = false;
    for c in raw.chars() {
        if invisible(c) {
            continue;
        }
        if c.is_control() || c.is_whitespace() {
            space = !out.is_empty();
        } else {
            if count + usize::from(space) >= max {
                break;
            }
            if space {
                out.push(' ');
                count += 1;
                space = false;
            }
            out.push(c);
            count += 1;
        }
    }
    out
}

pub(super) fn line(level: u8, words: &str) -> String {
    let mut out = "#".repeat(usize::from(level));
    out.push(' ');
    // Escaping both colons splits a potential shortcode into separate Markdown text
    // events, so the renderer's shortcode expansion never sees it whole.
    let mut close = None;
    for (i, c) in words.char_indices() {
        match c {
            '\\' | '`' | '*' | '_' | '[' | ']' | '!' | '#' | '~' | '|' | '$' => {
                out.push('\\');
                out.push(c);
            }
            ':' => {
                let rest = words.get(i + 1..).unwrap_or_default().as_bytes();
                let name = rest
                    .iter()
                    .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
                    .count();
                let opens = name > 0 && rest.get(name) == Some(&b':');
                if close == Some(i) || opens {
                    out.push('\\');
                }
                if opens {
                    close = Some(i + 1 + name);
                }
                out.push(':');
            }
            '<' => out.push_str("&lt;"),
            '&' => out.push_str("&amp;"),
            c => out.push(c),
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Key(Vec<Vec<String>>);

pub(super) fn key(words: &str) -> Key {
    let mut tokens = Vec::new();
    for raw in words.split_whitespace() {
        let word: String = raw
            .chars()
            .filter(|c| c.is_alphanumeric() && !invisible(*c))
            .flat_map(|c| {
                // Keep the original Turkish vowels until after checking vowel harmony.
                match c {
                    'I' => 'ı',
                    'İ' => 'i',
                    _ => c,
                }
                .to_lowercase()
            })
            .collect();
        if word.is_empty() {
            continue;
        }
        let mut stems = vec![word.replace('ı', "i")];
        let mut add = |stem: &str, tail: &str| {
            if stem.chars().filter(|c| c.is_alphabetic()).take(3).count() + tail.len() >= 3 {
                let stem = stem.replace('ı', "i") + tail;
                if !stems.contains(&stem) {
                    stems.push(stem);
                }
            }
        };
        if let Some(s) = word.strip_suffix('s').filter(|s| !s.ends_with('s')) {
            add(s, "");
        }
        if let Some(s) = word.strip_suffix("es").filter(|s| {
            ["s", "x", "z", "ch", "sh", "o"]
                .iter()
                .any(|end| s.ends_with(end))
        }) {
            add(s, "");
        }
        if let Some(s) = word.strip_suffix("ies") {
            add(s, "y");
        }
        for (suffix, vowels) in [("lar", "aıou"), ("ler", "eiöü")] {
            if let Some(s) = word.strip_suffix(suffix)
                && s.chars()
                    .rev()
                    .find(|&c| "aıoueiöü".contains(c))
                    .is_some_and(|c| vowels.contains(c))
            {
                add(s, "");
            }
        }
        tokens.push(stems);
    }
    Key(tokens)
}

// Intersect the sets of possible whole-heading spellings without expanding the Cartesian
// products of the words. A position identifies a token, a candidate in that token, and
// a byte offset in that candidate. Ignoring spaces still lets "quick-dinner" match
// "quick dinners"; short literal words can match themselves, but are not made by stemming.
type Pos = (usize, usize, usize);

impl Key {
    fn rest(&self, (word, candidate, offset): Pos) -> Option<&str> {
        self.0.get(word)?.get(candidate)?.get(offset..)
    }

    fn choices(&self, word: usize) -> impl Iterator<Item = Pos> + '_ {
        let n = self.0.get(word).map_or(1, Vec::len);
        (0..n).map(move |candidate| (word, candidate, 0))
    }

    pub(super) fn matches(&self, other: &Self) -> bool {
        if self.0.is_empty() || other.0.is_empty() {
            return false;
        }
        if self.0.len() == other.0.len()
            && self
                .0
                .iter()
                .zip(&other.0)
                .all(|(a, b)| a.iter().any(|candidate| b.contains(candidate)))
        {
            return true;
        }
        if self.0.len() == 1 && other.0.len() == 1 {
            return false;
        }
        let mut seen = HashSet::new();
        let mut pending = Vec::new();
        for a in self.choices(0) {
            pending.extend(other.choices(0).map(|b| (a, b)));
        }
        while let Some((a, b)) = pending.pop() {
            if !seen.insert((a, b)) {
                continue;
            }
            match (self.rest(a), other.rest(b)) {
                (None, None) => return true,
                (Some(s), Some(t)) if s == t => {
                    for next_a in self.choices(a.0 + 1) {
                        pending.extend(other.choices(b.0 + 1).map(|next_b| (next_a, next_b)));
                    }
                }
                (Some(s), Some(t)) if s.starts_with(t) => {
                    pending.extend(
                        other
                            .choices(b.0 + 1)
                            .map(|next_b| ((a.0, a.1, a.2 + t.len()), next_b)),
                    );
                }
                (Some(s), Some(t)) if t.starts_with(s) => {
                    pending.extend(
                        self.choices(a.0 + 1)
                            .map(|next_a| (next_a, (b.0, b.1, b.2 + s.len()))),
                    );
                }
                _ => {}
            }
        }
        false
    }
}

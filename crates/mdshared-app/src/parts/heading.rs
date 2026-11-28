//! The words of a heading, and how they compare and appear in a note.

use super::{HeadingFault, MAX_HEADING_BYTES, MAX_HEADING_CHARS};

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
    for c in words.chars() {
        match c {
            '\\' | '`' | '*' | '_' | '[' | ']' | '!' | '#' | '~' | '|' | '$' => {
                out.push('\\');
                out.push(c);
            }
            '<' => out.push_str("&lt;"),
            '&' => out.push_str("&amp;"),
            c => out.push(c),
        }
    }
    out
}

pub(super) fn key(words: &str) -> String {
    let mut key = String::new();
    for raw in words.split_whitespace() {
        let word: String = raw
            .chars()
            .filter(|c| c.is_alphanumeric() && !invisible(*c))
            .flat_map(|c| {
                if matches!(c, 'ı' | 'İ') {
                    'i'.to_lowercase()
                } else {
                    c.to_lowercase()
                }
            })
            .collect();
        // English -es after the endings that take it. Otherwise drop just the s:
        // "sauces" is "sauce" + "s", not "sauc" + "es". This is not a dictionary.
        let stem = word
            .strip_suffix("lar")
            .or_else(|| word.strip_suffix("ler"))
            .or_else(|| {
                word.strip_suffix("es").filter(|s| {
                    ["s", "x", "z", "ch", "sh", "o"]
                        .iter()
                        .any(|end| s.ends_with(end))
                })
            })
            .or_else(|| word.strip_suffix('s'))
            .filter(|s| !s.is_empty())
            .unwrap_or(&word);
        key.push_str(stem);
    }
    key
}

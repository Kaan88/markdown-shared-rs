//! Filing-specific boundaries. Like the split's fence scan, this works on document lines,
//! not a Markdown tree. Raw block delimiters at the document margin end at their closing
//! marker, not at a blank line. Neither their contents nor front matter supply headings.

use super::Snapshot;
use crate::split::{Fence, Heading};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Open {
    Fence(usize),
    Html(usize),
}

impl Open {
    pub(super) fn line(self) -> usize {
        match self {
            Self::Fence(line) | Self::Html(line) => line,
        }
    }
}

pub(super) struct Scan {
    pub(super) front_end: usize,
    pub(super) html: Vec<Range<usize>>,
    pub(super) headings: Vec<Heading>,
    pub(super) open: Option<Open>,
}

pub(super) fn scan(doc: &Snapshot, headings: &[Heading]) -> Scan {
    let front_end = front_matter(doc);
    let mut result = Scan {
        front_end,
        html: Vec::new(),
        headings: Vec::new(),
        open: None,
    };
    let mut fence = Fence::default();
    let mut raw: Option<(usize, &str)> = None;
    let mut heads = headings.to_vec();
    heads.sort_by_key(|h| h.line);
    heads.dedup_by_key(|h| h.line);
    let mut heads = heads.into_iter().filter(|h| h.line >= front_end).peekable();
    let total = doc.total();
    for i in front_end..total {
        let line = doc.line(i).unwrap_or_default();
        let head = heads.next_if(|h| h.line == i);
        if fence.open.is_none() {
            if raw.is_none() {
                raw = html_start(line).map(|end| (i, end));
            }
            if let Some((start, end)) = raw {
                if line.contains(end) {
                    result.html.push(start..i + 1);
                    raw = None;
                }
                continue;
            }
        }
        let was_open = fence.open.is_some();
        if fence.line(line) {
            if !was_open {
                result.open = Some(Open::Fence(i));
            } else if fence.open.is_none() {
                result.open = None;
            }
        } else if let Some(head) = head.filter(|h| (1..=6).contains(&h.level)) {
            result.headings.push(head);
        }
    }
    if let Some((start, _)) = raw {
        result.html.push(start..total);
        result.open = Some(Open::Html(start));
    }
    result
}

fn html_start(line: &str) -> Option<&'static str> {
    let text = line.trim_start_matches(' ');
    if line.len() - text.len() > 3 {
        return None;
    }
    for (prefix, end) in [("<!--", "-->"), ("<?", "?>"), ("<![CDATA[", "]]>")] {
        if text.starts_with(prefix) {
            return Some(end);
        }
    }
    if text
        .strip_prefix("<!")
        .and_then(|s| s.as_bytes().first())
        .is_some_and(u8::is_ascii_alphabetic)
    {
        return Some(">");
    }
    for (tag, end) in [
        (b"<pre".as_slice(), "</pre>"),
        (b"<script", "</script>"),
        (b"<style", "</style>"),
        (b"<textarea", "</textarea>"),
    ] {
        let bytes = text.as_bytes();
        if bytes
            .get(..tag.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(tag))
            && matches!(
                bytes.get(tag.len()),
                None | Some(b' ' | b'\t' | b'\x0b' | b'\x0c' | b'>')
            )
        {
            // The toolkit's Markdown parser matches opening tags without case, but
            // looks for the literal lower-case closing marker. Don't file after a
            // block that the renderer would still consider open.
            return Some(end);
        }
    }
    None
}

fn front_matter(doc: &Snapshot) -> usize {
    if doc.line(0) != Some("---") {
        return 0;
    }
    let mut yaml = None;
    for i in 1..doc.total() {
        let line = doc.line(i).unwrap_or_default();
        if matches!(line, "---" | "...") {
            return if yaml == Some(true) { i + 1 } else { 0 };
        }
        let line = line.trim_end();
        if yaml.is_none() && !line.is_empty() && !line.starts_with('#') {
            // As in the renderer, don't mistake a rule followed by a setext heading
            // for metadata. Also reserve YAML collections even if not rendered as a table.
            yaml = Some(
                line.trim_start().starts_with(['[', '{'])
                    || line.trim_start().starts_with("- ")
                    || line.split_once(':').is_some_and(|(key, value)| {
                        !key.is_empty()
                            && key
                                .chars()
                                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
                            && (value.is_empty() || value.starts_with(' '))
                    }),
            );
            if yaml == Some(false) {
                return 0;
            }
        }
    }
    0
}

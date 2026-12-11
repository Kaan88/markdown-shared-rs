//! Filing-specific boundaries. This line scan follows explicit quote markers and list
//! indentation, without building a Markdown tree. Fences and raw blocks end at their
//! closing marker or the end of their container, not a blank line. Neither opaque blocks
//! nor front matter supply headings.

use super::Snapshot;
use crate::split::{Fence, Heading};
use std::ops::{Range, RangeInclusive};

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
    pub(super) fences: Vec<Range<usize>>,
    /// Blocks stopped only by leaving their list or quote, without a closing marker.
    pub(super) nested_open: Vec<NestedOpen>,
    pub(super) headings: Vec<Heading>,
    pub(super) open: Option<Open>,
}

#[derive(Debug)]
pub(super) struct NestedOpen {
    pub(super) opening: Open,
    /// The first line outside the container. An insertion before it is still at risk.
    pub(super) end: usize,
}

enum Block {
    Html(&'static str),
    Fence(Fence),
}

impl Block {
    fn opening(&self, line: usize) -> Open {
        match self {
            Self::Html(_) => Open::Html(line),
            Self::Fence(_) => Open::Fence(line),
        }
    }

    fn closes(&mut self, body: &str) -> bool {
        match self {
            Self::Html(end) => body.contains(*end),
            Self::Fence(fence) => {
                fence.line(body);
                fence.open.is_none()
            }
        }
    }

    fn record(&self, scan: &mut Scan, lines: Range<usize>) {
        match self {
            Self::Html(_) => scan.html.push(lines),
            Self::Fence(_) => scan.fences.push(lines),
        }
    }
}

#[derive(Clone, Copy)]
enum Prefix {
    Quote,
    List(usize),
}

pub(super) fn scan(doc: &Snapshot, headings: &[Heading]) -> Scan {
    let front_end = front_matter(doc);
    let mut result = Scan {
        front_end,
        html: Vec::new(),
        fences: Vec::new(),
        nested_open: Vec::new(),
        headings: Vec::new(),
        open: None,
    };
    let mut scope = Vec::new();
    let mut quotes = Vec::new();
    let mut active: Option<(usize, Block)> = None;
    let mut heads = headings.to_vec();
    heads.sort_by_key(|h| h.line);
    heads.dedup_by_key(|h| h.line);
    let mut heads = heads.into_iter().filter(|h| h.line >= front_end).peekable();
    let total = doc.total();
    for i in front_end..total {
        let line = doc.line(i).unwrap_or_default();
        let head = heads.next_if(|h| h.line == i);
        let (mut body, depth) = follow(line, &scope, &quotes);
        if let Some((start, mut block)) = active.take() {
            if depth == scope.len() {
                if block.closes(body) {
                    block.record(&mut result, start..i + 1);
                } else {
                    active = Some((start, block));
                }
                continue;
            }
            block.record(&mut result, start..i);
            // A line inserted before the first line outside the container could
            // still extend it (e.g. an indented list continuation).
            result.nested_open.push(NestedOpen {
                opening: block.opening(start),
                end: i,
            });
        }
        scope.truncate(depth);
        quotes.truncate(quotes.partition_point(|&quote| quote < depth));
        let rule = thematic_suffixes(body);
        while let Some((prefix, rest)) = enter(body, rule.as_ref()) {
            if matches!(prefix, Prefix::Quote) {
                quotes.push(scope.len());
            }
            scope.push(prefix);
            body = rest;
        }
        if let Some(end) = html_start(body) {
            let mut block = Block::Html(end);
            if block.closes(body) {
                block.record(&mut result, i..i + 1);
            } else {
                active = Some((i, block));
            }
        } else {
            let mut fence = Fence::default();
            if fence.line(body) {
                active = Some((i, Block::Fence(fence)));
            } else if let Some(head) = head.filter(|h| (1..=6).contains(&h.level)) {
                result.headings.push(head);
            }
        }
    }
    if let Some((start, block)) = active {
        block.record(&mut result, start..total);
        result.open = Some(block.opening(start));
    }
    result
}

fn margin(line: &str) -> Option<(usize, &str)> {
    let rest = line.trim_start_matches(' ');
    let columns = line.len() - rest.len();
    (columns < 4).then_some((columns, rest))
}

fn quote(line: &str) -> Option<&str> {
    let (_, body) = margin(line)?;
    let rest = body.strip_prefix('>')?;
    Some(rest.strip_prefix([' ', '\t']).unwrap_or(rest))
}

fn tab_or_space(column: usize, byte: u8) -> Option<usize> {
    match byte {
        b' ' => Some(column.saturating_add(1)),
        b'\t' => Some(column.saturating_add(4 - column % 4)),
        _ => None,
    }
}

fn list_body(line: &str, need: usize) -> Option<&str> {
    let mut column = 0;
    for (i, byte) in line.bytes().enumerate() {
        column = tab_or_space(column, byte)?;
        if column >= need {
            return line.get(i + 1..);
        }
    }
    Some("") // A blank line may stay in its list without the usual indent.
}

fn follow<'a>(mut line: &'a str, scope: &[Prefix], quotes: &[usize]) -> (&'a str, usize) {
    for (i, prefix) in scope.iter().enumerate() {
        if line.is_empty() {
            // A blank can stay in every enclosing list at once, but cannot supply
            // a quote marker. Don't revisit a deep list stack for every empty line.
            let next = quotes.partition_point(|&quote| quote < i);
            return (line, quotes.get(next).copied().unwrap_or(scope.len()));
        }
        let rest = match *prefix {
            Prefix::Quote => quote(line),
            Prefix::List(need) => list_body(line, need),
        };
        let Some(rest) = rest else { return (line, i) };
        line = rest;
    }
    (line, scope.len())
}

// The lengths of suffixes that start on the marks of a thematic break. Compute once
// per line: rescanning each suffix of a deeply nested list could be quadratic.
fn thematic_suffixes(line: &str) -> Option<RangeInclusive<usize>> {
    let mut marks = line
        .bytes()
        .enumerate()
        .rev()
        .filter(|&(_, b)| !matches!(b, b' ' | b'\t'));
    let (_, mark) = marks.next()?;
    if !matches!(mark, b'-' | b'*' | b'_') || marks.next()?.1 != mark {
        return None;
    }
    let (third, c) = marks.next()?;
    if c != mark {
        return None;
    }
    let first = marks
        .take_while(|&(_, b)| b == mark)
        .last()
        .map_or(third, |(i, _)| i);
    Some(line.len() - third..=line.len() - first)
}

fn enter<'a>(line: &'a str, rule: Option<&RangeInclusive<usize>>) -> Option<(Prefix, &'a str)> {
    if let Some(rest) = quote(line) {
        return Some((Prefix::Quote, rest));
    }
    let (_, rest, column) = list_item_parts(line, rule)?;
    Some((Prefix::List(column), rest))
}

/// The list item [`enter`] would step into on a top-level line, as the filing scanner
/// reads one: its mark and the column its content starts at. This is also what a new
/// note's tight-list join ([`super::new`]) reads a part's first and last line as, so the
/// two never disagree about what a list item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ListItem {
    /// The marker itself: a bullet `-`, `*` or `+`, or an ordered delimiter `.` or `)`.
    /// Two items of one kind of list share it.
    pub(super) mark: char,
    /// The column the item's content starts at, tab stops included. Two items at one
    /// level of one list share it; a deeper item's is greater.
    pub(super) column: usize,
}

/// The list item on `line`, read on its own: none when a quote marker or four or more
/// spaces of indent hide the line's body, or when the line is a thematic break (`***`,
/// `---`, `___`), which wins over a competing bullet marker as it does in [`enter`].
pub(super) fn list_item(line: &str) -> Option<ListItem> {
    let (mark, _, column) = list_item_parts(line, thematic_suffixes(line).as_ref())?;
    Some(ListItem { mark, column })
}

/// The mark, the body after the marker and the content column of the list item `enter`
/// steps into on `line`, under the line's own thematic-break suffixes `rule`.
fn list_item_parts<'a>(
    line: &'a str,
    rule: Option<&RangeInclusive<usize>>,
) -> Option<(char, &'a str, usize)> {
    let (indent, body) = margin(line)?;
    if rule.is_some_and(|lengths| lengths.contains(&body.len())) {
        return None; // A thematic break wins over a competing bullet marker.
    }
    let (mark, marker) = if let Some(mark) = body
        .chars()
        .next()
        .filter(|c| matches!(*c, '-' | '+' | '*'))
    {
        (mark, 1)
    } else {
        let digits = body.bytes().take_while(u8::is_ascii_digit).count();
        let mark = body.as_bytes().get(digits).copied()?;
        if !(1..=9).contains(&digits) || !matches!(mark, b'.' | b')') {
            return None;
        }
        (mark as char, digits + 1)
    };
    let rest = body.get(marker..)?;
    let after_marker = indent + marker;
    if rest.bytes().all(|b| matches!(b, b' ' | b'\t')) {
        return Some((mark, "", after_marker + 1));
    }
    let mut column = after_marker;
    let mut padding = 0;
    let mut first = None;
    for byte in rest.bytes() {
        let Some(next) = tab_or_space(column, byte) else {
            break;
        };
        first.get_or_insert(next);
        if next - after_marker > 4 {
            // Five or more spaces leave indented code inside the list rather than
            // becoming all part of the list marker.
            return Some((mark, rest.get(1..)?, first?));
        }
        column = next;
        padding += 1;
    }
    (padding > 0).then(|| (mark, rest.get(padding..).unwrap_or_default(), column))
}

fn html_start(line: &str) -> Option<&'static str> {
    let (_, text) = margin(line)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_item_gives_its_mark_and_the_column_its_content_starts_at() {
        let item = |line| list_item(line).map(|i| (i.mark, i.column));
        assert_eq!(item("- a"), Some(('-', 2)));
        assert_eq!(item("* a"), Some(('*', 2)));
        assert_eq!(item("+ a"), Some(('+', 2)));
        assert_eq!(item("  * a"), Some(('*', 4)), "two spaces of indent");
        assert_eq!(item("   * a"), Some(('*', 5)), "three spaces of indent");
        assert_eq!(item("1. a"), Some(('.', 3)));
        assert_eq!(item("12) a"), Some((')', 4)));
        assert_eq!(item("-"), Some(('-', 2)), "an item with no text");
        assert_eq!(item("- "), Some(('-', 2)));
        assert_eq!(item(" -  deep text"), Some(('-', 4)));
        assert_eq!(item("7.  spaced"), Some(('.', 4)));
    }

    #[test]
    fn a_line_that_hides_its_body_or_breaks_a_list_is_no_item() {
        let item = |line| list_item(line).map(|i| (i.mark, i.column));
        assert_eq!(item("text"), None);
        assert_eq!(item("-a"), None, "no space after the marker");
        assert_eq!(item("--"), None, "a setext underline");
        assert_eq!(item("---"), None, "a thematic break");
        assert_eq!(item("- - -"), None, "a thematic break of dashes");
        assert_eq!(item("* * *"), None);
        assert_eq!(item("1234567890. a"), None, "ten digits are no marker");
        assert_eq!(item("    - a"), None, "four spaces are code");
        assert_eq!(item("\t+ a"), None, "a tab is four columns");
        assert_eq!(item("> - a"), None, "a quote is not a top-level item");
        assert_eq!(item(""), None);
    }

    /// The reading of a line is `enter`'s own, the one the filing boundaries use:
    /// wherever `enter` steps into a list, `list_item` reads the same column, and there
    /// is no other pair of answers.
    #[test]
    fn list_item_agrees_with_enter_wherever_enter_steps_into_a_list() {
        let atoms = [
            "", " ", "  ", "   ", "\t", "-", "--", "*", "+", ".", ")", "1", "12", "a", "> ", "* *",
        ];
        let mut seed = 0x5e_ed_1a_u64;
        let mut line = String::new();
        for _ in 0..4000 {
            line.clear();
            for _ in 0..1 + (seed >> 33) as usize % 5 {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                line.push_str(atoms[(seed >> 33) as usize % atoms.len()]);
            }
            let rule = thematic_suffixes(&line);
            let (item, enter) = (list_item(&line), enter(&line, rule.as_ref()));
            match (enter, item) {
                (Some((Prefix::List(column), _)), Some(read)) => {
                    assert_eq!(read.column, column, "{line:?}");
                }
                (Some((Prefix::List(..), _)), None) => {
                    panic!("{line:?}: enter steps into a list, list_item does not")
                }
                (Some((Prefix::Quote, _)), None) | (None, None) => {}
                (Some((Prefix::Quote, _)), Some(_)) | (None, Some(_)) => {
                    panic!("{line:?}: list_item sees an item enter does not step into")
                }
            }
        }
    }
}

//! Lines over the language's limit, coloured in pieces under [`LineHighlighter::long_lines`]:
//! the suggested sizes, where a line is cut, how a piece's spans join the line's, and how the
//! spans of long lines and the work of a call stopped by its deadline are kept. The rest of
//! the line-by-line highlighter is in [`super`].
//!
//! Deliberately not here: anything a line within the limit goes through. Such a line is run as
//! before the opt-in existed, so an application that does not opt in gets the same spans.

use super::{Engine, LineHighlighter, Run, Span};
#[cfg(doc)]
use super::{Limits, foreground};
use std::ops::Range;

/// The suggested argument of [`LineHighlighter::long_lines`]: the first 50,000 characters of a
/// long line are coloured, the rest stays plain. Measured on a release build (Windows, a busy
/// machine; `long_line_timing` in the tests of `incremental`), a line this long costs about 125 to
/// 220 ms of Rust or minified JavaScript, 65 to 80 ms of dense Markdown markup and 25 to 30 ms
/// of Markdown prose: about 2.5 to 4.5 µs a character for Rust and minified JavaScript, 0.1 to
/// 1.6 µs for Markdown. It is paid the first time its spans are asked for, and again only
/// after an edit reaches the line or the theme changes; a longer line costs no more.
pub const LONG_LINE_CHARS: usize = 50_000;

/// The most characters of a long line parsed as one piece under [`LineHighlighter::long_lines`].
///
/// Why this size: every cut can show (a `//` comment's colour stops at it), so pieces are long;
/// and syntect stays linear at this length (the figures are on [`LONG_LINE_CHARS`]), where one
/// line of random Markdown markup parsed
/// whole stays near 1.2 µs a character up to 16,000 characters and passes 2.5 µs by 64,000. The
/// limits of [`Limits`] are lower because a line within them is parsed on every pass, not only
/// when its spans are asked for, and because the first line of a Markdown paragraph can cost a
/// fixed 10 to 20 ms once it passes about 150 characters (one of the grammar's lookaheads),
/// which a piece carried on from the piece before it does not pay again.
pub const LONG_LINE_PIECE_CHARS: usize = 10_000;

/// Under [`LineHighlighter::long_lines`], the spans of long lines kept for reuse are cut back to
/// about this many (12 bytes each, so about 3 MiB) after each call of `spans`, dropping the
/// line farthest from the latest call's range first. The lines of the last two different ranges
/// asked for are always kept, so a call retried after its deadline never loses them, and an
/// editor's view and its minimap, asked for in turn, do not drop each other's lines.
pub(super) const LONG_LINE_CACHE_SPANS: usize = 1 << 18;

/// Where the piece of `line` that starts at byte `start` ends, and whether that end is inside
/// double quotes. The end is a char boundary after `start`, at most `max_chars` characters on,
/// `line.len()` when the rest fits. `quoted` says whether `start` is inside double quotes; the
/// quotes are followed through the piece, a backslash inside them escaping the next character.
///
/// The cut is looked for in the second half of the piece, the last of the best kind found:
/// first, outside double quotes, after a space before a letter (so the next piece starts with a
/// word, not with `#`, `-`, `>`, a digit or an indent that a grammar would read as the start of
/// a block); then, outside double quotes, after a space or a closing `;` `,` `)` `}` `]`; then
/// the same two inside double quotes; then the plain character count. Outside quotes comes
/// first because many grammars (JSON, JavaScript, C, Python) end a string where a line ends,
/// and syntect's `$` matches at the end of a piece, so a cut inside such a string ends it early
/// and turns the colours after the cut inside out. Every piece but the last holds more than
/// `max_chars / 2` characters, so a line is cut into at most `2 * chars / max_chars + 1`
/// pieces. `start` past the end or not on a char boundary gives `line.len()`.
pub(super) fn cut_piece(line: &str, start: usize, max_chars: usize, quoted: bool) -> (usize, bool) {
    let Some(rest) = line.get(start..) else {
        return (line.len(), quoted);
    };
    let max_chars = max_chars.max(2);
    let Some((hard, _)) = rest.char_indices().nth(max_chars) else {
        return (line.len(), quoted);
    };
    let half = rest
        .char_indices()
        .nth(max_chars / 2)
        .map_or(hard, |(i, _)| i);
    let mut quoted = quoted;
    let mut escaped = false;
    // The last cut of each kind, best kind first, with whether it is inside quotes.
    let mut best: [Option<(usize, bool)>; 4] = [None; 4];
    for (i, c) in rest[..hard].char_indices() {
        if quoted {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                quoted = false;
            }
        } else if c == '"' {
            quoted = true;
        }
        let cut = i + c.len_utf8();
        if cut <= half {
            continue;
        }
        let before_word =
            c.is_whitespace() && rest[cut..].chars().next().is_some_and(char::is_alphabetic);
        let soft = c.is_whitespace() || matches!(c, ';' | ',' | ')' | '}' | ']');
        let kind = match (quoted, before_word, soft) {
            (false, true, _) => 0,
            (false, false, true) => 1,
            (true, true, _) => 2,
            (true, false, true) => 3,
            _ => continue,
        };
        best[kind] = Some((cut, quoted));
    }
    let (cut, quoted) = best.into_iter().flatten().next().unwrap_or((hard, quoted));
    (start + cut, quoted)
}

/// Appends `start..stop` in `color` to the spans of a line being built left to right, first
/// filling any gap since the last span (or since 0) with `foreground`, and merging with the last
/// span when the colour is the same. A range that starts before the last span's end is clipped
/// to it, and an empty one only fills the gap, so the result stays sorted, contiguous and free of
/// empty spans whatever it is given.
fn push_covering(
    out: &mut Vec<Span>,
    start: usize,
    stop: usize,
    color: [u8; 3],
    foreground: [u8; 3],
) {
    let push = |out: &mut Vec<Span>, start: usize, stop: usize, color: [u8; 3]| {
        if start >= stop {
            return;
        }
        match out.last_mut() {
            Some(last) if last.color == color && last.end as usize == start => {
                last.end = stop as u32;
            }
            _ => out.push(Span {
                start: start as u32,
                end: stop as u32,
                color,
            }),
        }
    };
    let at = out.last().map_or(0, |last| last.end as usize);
    push(out, at, start, foreground);
    push(out, start.max(at), stop, color);
}

/// Where a `spans` call stopped at its deadline: the lines it asked for, the next line to run,
/// the state at its start and the spans made so far.
pub(super) struct Resume {
    pub(super) lines: Range<usize>,
    pub(super) pos: usize,
    pub(super) run: Run,
    pub(super) result: Vec<Vec<Span>>,
}

impl Engine {
    /// The line is over the limit and coloured by [`step_long`](Self::step_long) when its
    /// spans are asked for.
    pub(super) fn colours_long(&self, line: &str) -> bool {
        self.long_line_chars > 0 && self.over_limit(line)
    }

    /// Colours a line over the limit into `out` and leaves `run` as it was. The first
    /// `long_line_chars` characters are cut into pieces by [`cut_piece`]; each piece is run as a
    /// line of its own, from the state the piece before it left (a fresh copy of `run` for the
    /// first). To syntect a cut is therefore the end of a line. Leaving out the line break after
    /// a piece does not change that, since `$` matches at the end of the text given (tried: the
    /// colours were the same), so a piece is given one, as a line is. What crosses a cut goes on
    /// only where the grammar lets it run across lines: a block comment, a Rust string. A JSON,
    /// JavaScript, C or Python string ends at a cut, which is why [`cut_piece`] cuts outside
    /// double quotes where it can. A piece syntect fails on, and the text past
    /// `long_line_chars`, are drawn in the foreground. The spans cover the line and fall on char
    /// boundaries, since every cut does.
    pub(super) fn step_long(&self, run: &Run, buf: &str, out: &mut Vec<Span>) {
        let colored = buf
            .char_indices()
            .nth(self.long_line_chars)
            .map_or(buf.len(), |(i, _)| i);
        let text = &buf[..colored];
        let mut piece_run = run.clone();
        let mut piece = String::new();
        let mut piece_spans = Vec::new();
        let mut start = 0;
        let mut quoted = false;
        while start < text.len() {
            let (end, quoted_at_end) = cut_piece(text, start, LONG_LINE_PIECE_CHARS, quoted);
            quoted = quoted_at_end;
            // `cut_piece` always moves on; this keeps a mistake there from looping forever.
            let end = if end > start { end } else { text.len() };
            piece.clear();
            piece.push_str(&text[start..end]);
            piece_spans.clear();
            self.step_piece(&mut piece_run, &mut piece, Some(&mut piece_spans));
            for span in &piece_spans {
                let from = (span.start as usize).min(piece.len());
                let to = (span.end as usize).min(piece.len());
                push_covering(out, start + from, start + to, span.color, self.foreground);
            }
            push_covering(out, end, end, self.foreground, self.foreground);
            start = end;
        }
        push_covering(out, buf.len(), buf.len(), self.foreground, self.foreground);
    }
}

impl LineHighlighter {
    /// Forgets the spans kept for long lines and any stopped call's work.
    pub(super) fn forget_long_work(&mut self) {
        self.long_spans.clear();
        self.long_spans_count = 0;
        self.resume = None;
    }

    /// Cuts the kept spans of long lines back to [`LONG_LINE_CACHE_SPANS`], keeping the lines of
    /// the `recent` ranges and dropping the line farthest from the latest of them first (the
    /// earlier line of two as far).
    pub(super) fn trim_long_spans(&mut self) {
        let recent = self.recent.clone();
        let latest = recent[0].clone().unwrap_or(0..0);
        let kept = |line: usize| recent.iter().flatten().any(|r| r.contains(&line));
        let distance = |line: usize| {
            if line < latest.start {
                latest.start - line
            } else {
                (line + 1).saturating_sub(latest.end)
            }
        };
        while self.long_spans_count > LONG_LINE_CACHE_SPANS {
            let victim = self
                .long_spans
                .keys()
                .copied()
                .filter(|&line| !kept(line))
                .max_by_key(|&line| (distance(line), std::cmp::Reverse(line)));
            let Some(victim) = victim else {
                break;
            };
            if let Some(gone) = self.long_spans.remove(&victim) {
                self.long_spans_count -= gone.len();
            }
        }
    }

    /// Opt-in: colours lines over the language's [`Limits::max_line_chars`] instead of leaving
    /// them plain, up to `max_chars` characters of each line; the rest of such a line is drawn in
    /// [`foreground`]. [`LONG_LINE_CHARS`] (50,000) is the suggested value; 0, the default, keeps
    /// every line over the limit plain, as before.
    ///
    /// Such a line is parsed in pieces of at most [`LONG_LINE_PIECE_CHARS`] characters, each run
    /// from the state the piece before it ended in. A cut is looked for outside double quotes,
    /// after a space before a letter, so a word, a string or a span is rarely split and a piece
    /// rarely starts on a character a grammar reads as the start of a block; failing that, after
    /// a space or a closing bracket, then inside quotes, then anywhere. Quotes are followed from
    /// the start of the line, so one double quote that opens no string (`'"'`, a quote in a
    /// comment or a regular expression, a line that starts inside a multi-line string) turns
    /// the preference around for the rest of the line. A cut can still show: a colour that runs
    /// to the end of a line (a `//` comment, a string longer than half a piece in a language
    /// whose strings end with the line) stops at it, and in TOML a piece starts as a line does,
    /// so a value cut from its key is coloured as a key, and a piece that starts with `[` as a
    /// table header. The parse state after the line is the state before it, exactly as
    /// without the opt-in, so every other line's spans are the same with it and without it, and
    /// so are the spans of the lines within the limit.
    ///
    /// The cost is linear in the coloured length: about 2.5 to 4.5 µs a character for Rust and
    /// minified JavaScript, 0.1 to 1.6 µs for Markdown ([`LONG_LINE_CHARS`] has the figures). It
    /// is paid only when [`spans`](Self::spans) are asked for the line, never by
    /// [`advance`](Self::advance), and once: the spans of each long line are kept, by line, and
    /// handed out again until [`invalidate_from`](Self::invalidate_from) reaches the line or
    /// [`set_dark`](Self::set_dark) changes the theme. After each call of `spans` they are cut
    /// back to about 3 MiB, the line farthest from that call's lines first, never a line of the
    /// last two different ranges asked for (a view and a minimap). A call of `spans` that stops
    /// at its deadline keeps its work too, so the same call made again goes on from where it
    /// stopped: an application that asks again after `None` always gets its answer, whatever
    /// its deadlines, and nothing is made twice.
    ///
    /// An edit costs more below it: `invalidate_from` drops the spans of every long line at or
    /// after the edited line, since the state they were made from may have changed, so each
    /// long line from there on that is shown again (in the view or a minimap) is made again,
    /// at the cost above. While someone types above long lines, their colours below the caret
    /// settle a moment after typing pauses, the more so the more long lines are on screen.
    ///
    /// Call it when the highlighter is made. Calling it again forgets the kept spans.
    pub fn long_lines(mut self, max_chars: usize) -> Self {
        self.engine.long_line_chars = max_chars;
        self.forget_long_work();
        self
    }

    /// The characters of a long line that are coloured, from [`long_lines`](Self::long_lines);
    /// 0 when long lines stay plain.
    pub fn long_line_chars(&self) -> usize {
        self.engine.long_line_chars
    }
}

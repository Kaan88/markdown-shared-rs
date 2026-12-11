//! Line-by-line highlighting for an editor, alongside the viewer's whole-block [`crate::tokens`].
//! It uses the same syntax set, the same two themes and the same language names, and changes
//! nothing the viewer calls.
//!
//! The parse state (syntect's `ParseState` and the `ScopeStack`, not the `HighlightState`) is
//! stored at the start of every K-th line, K = [`checkpoint_spacing`]; colours for any lines are
//! made by running forward from the checkpoint at or before them. Work is cut into time-boxed
//! calls that stop after the line during which the deadline passes. Numbers and limits come from
//! the editor's spike "highlight" (`markdown-editor-rs/spikes/highlight/RESULTS.md`).
//!
//! A line longer than its language's [`Limits::max_line_chars`] is plain by default. An editor
//! that wants such lines coloured opts in with [`LineHighlighter::long_lines`]: the line is then
//! parsed in pieces of at most [`LONG_LINE_PIECE_CHARS`] characters, mostly cut where a word
//! starts outside quotes, up to a total the caller chooses ([`LONG_LINE_CHARS`] is the suggested
//! one), and the rest of the line stays plain. The parse state after such a line is the one
//! before it, as without the opt-in, so the lines below are coloured the same either way. The
//! spans of long lines are kept until an edit reaches them or the theme changes, and a call
//! stopped by its deadline is taken up again by the next call for the same lines.
//!
//! No threads and no text type: the text is read through [`Lines`], so this module needs no rope.

use super::{scope_color, syntax, syntaxes, theme};
use crate::scan::{self, Lang};
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;
use std::time::Instant;
use syntect::highlighting::{HighlightIterator, HighlightState, Highlighter};
use syntect::parsing::{ParseState, ScopeStack, SyntaxReference};

/// What a file is highlighted as.
#[derive(Clone, Copy)]
pub enum Language {
    /// A syntax from the bundled set.
    Syntax(&'static SyntaxReference),
    /// TOML, which the bundled set lacks: a line-wise version of the viewer's TOML scanner, its
    /// state being the multi-line string still open.
    Toml,
    /// Kotlin, Swift, PowerShell or Dockerfile, which the bundled set lacks: a line scanner from
    /// [`scan`](crate::scan), its state being what it carries from line to line.
    Scan(Lang),
}

/// A syntax worth highlighting with: not hidden, and not the plain-text one.
fn usable(syntax: Option<&'static SyntaxReference>) -> Option<Language> {
    syntax
        .filter(|s| !s.hidden && s.name != "Plain Text")
        .map(Language::Syntax)
}

impl Language {
    /// By file name and extension (`Cargo.toml`, `main.rs`, `Makefile`, `.ts` by the TypeScript
    /// scanner as the viewer does), then by the first line (`#!/bin/sh`, `<?xml`). `None` is
    /// plain text.
    pub fn for_path(path: &Path, first_line: &str) -> Option<Language> {
        let set = syntaxes();
        let name = path.file_name().and_then(|n| n.to_str());
        let extension = path.extension().and_then(|e| e.to_str());
        if extension.is_some_and(|e| e.eq_ignore_ascii_case("toml")) || name == Some("Cargo.lock") {
            return Some(Language::Toml);
        }
        if let Some(lang) = Lang::from_path(name, extension) {
            return Some(Language::Scan(lang));
        }
        if let Some(found) = extension.and_then(|e| usable(syntax(set, e))) {
            return Some(found);
        }
        if let Some(found) = name.and_then(|n| usable(set.find_syntax_by_extension(n))) {
            return Some(found);
        }
        if let Some(lang) = Lang::from_first_line(first_line) {
            return Some(Language::Scan(lang));
        }
        usable(set.find_syntax_by_first_line(first_line))
    }

    /// By a fence-style name ("rust", "ts", "toml"), with the viewer's aliases.
    pub fn by_token(token: &str) -> Option<Language> {
        if token.trim().eq_ignore_ascii_case("toml") {
            return Some(Language::Toml);
        }
        if let Some(lang) = Lang::from_token(token) {
            return Some(Language::Scan(lang));
        }
        usable(syntax(syntaxes(), token))
    }

    /// The name for the status area: the syntax's own name ("Rust", "Markdown", "JavaScript"),
    /// or "TOML".
    pub fn name(self) -> &'static str {
        match self {
            Language::Syntax(syntax) => syntax.name.as_str(),
            Language::Toml => "TOML",
            Language::Scan(lang) => lang.name(),
        }
    }

    /// What starts a comment that runs to the end of the line ("//", "#"), for an editor's
    /// toggle-comment command. `None` for a language that has only block comments (HTML, CSS,
    /// Markdown), none at all (JSON), or is not in the table.
    pub fn line_comment(self) -> Option<&'static str> {
        let name = match self {
            Language::Toml => return Some("#"),
            Language::Scan(
                Lang::Kotlin
                | Lang::Swift
                | Lang::TypeScript
                | Lang::Dart
                | Lang::Zig
                | Lang::Scss
                | Lang::Less,
            ) => return Some("//"),
            Language::Scan(Lang::PowerShell | Lang::Dockerfile | Lang::Ini | Lang::CMake) => {
                return Some("#");
            }
            Language::Scan(Lang::Vue | Lang::Svelte) => return None,
            Language::Syntax(syntax) => syntax.name.as_str(),
        };
        Some(match name {
            "Rust" | "C" | "C++" | "C#" | "Java" | "JavaScript" | "Go" | "D" | "Objective-C"
            | "Objective-C++" | "Scala" | "PHP" | "Groovy" | "ActionScript" | "Pascal"
            | "Graphviz (DOT)" => "//",
            "Python"
            | "Ruby"
            | "Bourne Again Shell (bash)"
            | "Perl"
            | "R"
            | "YAML"
            | "Makefile"
            | "Tcl" => "#",
            "SQL" | "Lua" | "Haskell" => "--",
            "Lisp" | "Clojure" => ";",
            "LaTeX" | "TeX" | "Erlang" | "MATLAB" => "%",
            "Batch File" => "REM",
            _ => return None,
        })
    }

    pub fn limits(self) -> Limits {
        match self {
            Language::Syntax(syntax) if syntax.name == "Markdown" => Limits::MARKDOWN,
            _ => Limits::CODE,
        }
    }
}

impl PartialEq for Language {
    fn eq(&self, other: &Language) -> bool {
        match (self, other) {
            (Language::Syntax(a), Language::Syntax(b)) => std::ptr::eq(*a, *b),
            (Language::Toml, Language::Toml) => true,
            (Language::Scan(a), Language::Scan(b)) => a == b,
            _ => false,
        }
    }
}

impl std::fmt::Debug for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Sizes over which text stays plain (the default foreground), from the spike's numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// A longer line is not parsed: it gets no spans and the parse state passes over it
    /// unchanged. [`LineHighlighter::long_lines`] colours such lines in pieces instead; the
    /// state still passes over them unchanged.
    pub max_line_chars: usize,
    /// A larger file is not highlighted at all.
    pub max_file_bytes: usize,
}

impl Limits {
    /// Code syntaxes: 1,000 characters a line, 2 MiB a file.
    pub const CODE: Limits = Limits {
        max_line_chars: 1_000,
        max_file_bytes: 2 << 20,
    };
    /// Markdown, whose syntect grammar is about eight times slower: 200 characters, 300 KiB.
    pub const MARKDOWN: Limits = Limits {
        max_line_chars: 200,
        max_file_bytes: 300 << 10,
    };

    pub fn allows_file(self, bytes: usize) -> bool {
        bytes <= self.max_file_bytes
    }
}

/// The suggested argument of [`LineHighlighter::long_lines`]: the first 50,000 characters of a
/// long line are coloured, the rest stays plain. Measured on a release build (Windows, a busy
/// machine; `long_line_timing` in this module's tests), a line this long costs about 125 to
/// 150 ms of Rust or minified JavaScript, 65 to 70 ms of dense Markdown markup and 25 ms of
/// Markdown prose, each time its spans are asked for; a longer line costs no more.
pub const LONG_LINE_CHARS: usize = 50_000;

/// The most characters of a long line parsed as one piece under [`LineHighlighter::long_lines`].
///
/// Why this size: every cut can show (a `//` comment's colour stops at it), so pieces are long;
/// and syntect stays linear at this length: Rust and JavaScript about 2.5 to 3 µs a character
/// in pieces of 10,000, Markdown 0.5 to 1.4 µs, where one line of random Markdown markup parsed
/// whole stays near 1.2 µs a character up to 16,000 characters and passes 2.5 µs by 64,000. The
/// limits of [`Limits`] are lower because a line within them is parsed on every pass, not only
/// when its spans are asked for, and because the first line of a Markdown paragraph can cost a
/// fixed 10 to 20 ms once it passes about 150 characters (one of the grammar's lookaheads),
/// which a piece carried on from the piece before it does not pay again.
pub const LONG_LINE_PIECE_CHARS: usize = 10_000;

/// Under [`LineHighlighter::long_lines`], the spans of long lines kept for reuse are cut back to
/// about this many (12 bytes each, so about 3 MiB) after each call of `spans`, dropping lines
/// outside the call's range first, farthest first. The lines of the range asked for are always
/// kept, so a call retried after its deadline never loses them.
const LONG_LINE_CACHE_SPANS: usize = 1 << 18;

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
fn cut_piece(line: &str, start: usize, max_chars: usize, quoted: bool) -> (usize, bool) {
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

/// A coloured run of one line, in byte offsets of the line's text (line break excluded).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub color: [u8; 3],
}

/// The text being highlighted, read one line at a time.
pub trait Lines {
    fn len_lines(&self) -> usize;
    /// Replaces `out` with line `index`'s text, without its line break. The highlighter adds the
    /// `\n` the syntax set expects.
    fn line(&self, index: usize, out: &mut String);
}

/// The theme's plain text colour, for lines that are not (or not yet) coloured, so text does not
/// change colour when its spans arrive.
pub fn foreground(dark: bool) -> [u8; 3] {
    // The same fallback as `tokens`.
    theme(dark)
        .settings
        .foreground
        .map_or([40, 40, 40], |c| [c.r, c.g, c.b])
}

/// K: a checkpoint every 16 lines, more widely spaced in long files so that checkpoints stay
/// under about 4 MiB (K = max(16, lines / 3000)).
pub fn checkpoint_spacing(lines: usize) -> usize {
    (lines / 3000).max(16)
}

/// Colours of the line-wise TOML scanner, taken from the theme as the viewer's scanner does.
#[derive(Clone, Copy)]
struct TomlColors {
    plain: [u8; 3],
    comment: [u8; 3],
    string: [u8; 3],
    constant: [u8; 3],
    key: [u8; 3],
    table: [u8; 3],
}

impl TomlColors {
    fn new(dark: bool) -> TomlColors {
        let theme = theme(dark);
        TomlColors {
            plain: scope_color(theme, "source"),
            comment: scope_color(theme, "comment.line"),
            string: scope_color(theme, "string.quoted"),
            constant: scope_color(theme, "constant.numeric"),
            key: scope_color(theme, "entity.name.tag"),
            table: scope_color(theme, "keyword.control"),
        }
    }
}

/// One line of TOML. The colours of the line's bytes equal what the viewer's whole-text scanner
/// gives them; `open` is the multi-line string delimiter still open at the start of the line, and
/// at the end of it.
fn toml_line(
    colors: &TomlColors,
    line: &str,
    open: &mut Option<&'static str>,
    out: &mut Vec<Span>,
) {
    let end = line.len();
    let bytes = line.as_bytes();
    let mut push = |start: usize, stop: usize, color: [u8; 3]| {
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
    let mut value = false;
    if open.is_none() {
        if line.trim_start().starts_with('[') {
            // A table header, up to a trailing comment.
            let stop = line.find('#').unwrap_or(end);
            push(0, stop, colors.table);
            push(stop, end, colors.comment);
            return;
        }
    } else {
        value = true;
    }
    let mut at = 0;
    while at < end {
        if let Some(delimiter) = *open {
            match line[at..end].find(delimiter) {
                Some(i) => {
                    push(at, at + i + delimiter.len(), colors.string);
                    at += i + delimiter.len();
                    *open = None;
                }
                None => {
                    push(at, end, colors.string);
                    at = end;
                }
            }
            continue;
        }
        let c = bytes[at];
        if c == b'#' {
            push(at, end, colors.comment);
            break;
        }
        if c == b'"' || c == b'\'' {
            let triple: &'static str = if c == b'"' { "\"\"\"" } else { "'''" };
            if line[at..end].starts_with(triple) {
                push(at, at + 3, colors.string);
                at += 3;
                *open = Some(triple);
                continue;
            }
            // To the closing quote on this line; a basic string may escape one.
            let mut stop = at + 1;
            while stop < end && bytes[stop] != c {
                stop += if c == b'"' && bytes[stop] == b'\\' {
                    2
                } else {
                    1
                };
            }
            let stop = (stop + 1).min(end);
            push(at, stop, if value { colors.string } else { colors.key });
            at = stop;
            continue;
        }
        if c == b'=' && !value {
            value = true;
            push(at, at + 1, colors.plain);
            at += 1;
            continue;
        }
        let word =
            |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+' | b'.' | b':');
        if word(c) {
            let mut stop = at;
            while stop < end && word(bytes[stop]) {
                stop += 1;
            }
            let text = &line[at..stop];
            let color = if !value {
                colors.key
            } else if matches!(text, "true" | "false" | "inf" | "nan")
                || text.as_bytes()[0].is_ascii_digit()
                || matches!(text.as_bytes()[0], b'+' | b'-')
            {
                colors.constant
            } else {
                colors.plain
            };
            push(at, stop, color);
            at = stop;
            continue;
        }
        // Punctuation and spaces, one character at a time so UTF-8 stays whole.
        let len = line[at..end].chars().next().map_or(1, char::len_utf8);
        push(at, at + len, colors.plain);
        at += len;
    }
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

/// The parse state at the start of a line. A stored checkpoint is this without `hl`.
#[derive(Clone)]
enum Run {
    Syntax {
        parse: ParseState,
        scopes: ScopeStack,
        /// The highlight state for `scopes`, when it is known to match them. It is rebuilt from
        /// `scopes` when absent, and dropped by lines run only to advance the parse.
        hl: Option<HighlightState>,
    },
    Toml {
        open: Option<&'static str>,
    },
    Scan(scan::State),
}

impl Run {
    fn initial(language: Language) -> Run {
        match language {
            Language::Syntax(syntax) => Run::Syntax {
                parse: ParseState::new(syntax),
                scopes: ScopeStack::new(),
                hl: None,
            },
            Language::Toml => Run::Toml { open: None },
            Language::Scan(_) => Run::Scan(scan::State::default()),
        }
    }

    /// What a checkpoint stores.
    fn snapshot(&self) -> Run {
        match self {
            Run::Syntax { parse, scopes, .. } => Run::Syntax {
                parse: parse.clone(),
                scopes: scopes.clone(),
                hl: None,
            },
            Run::Toml { open } => Run::Toml { open: *open },
            Run::Scan(state) => Run::Scan(state.clone()),
        }
    }

    fn forget_colors(&mut self) {
        if let Run::Syntax { hl, .. } = self {
            *hl = None;
        }
    }
}

/// Everything that decides how a line is run but is not state of the text.
struct Engine {
    language: Language,
    dark: bool,
    max_line_chars: usize,
    /// How many characters of a line over `max_line_chars` are coloured; 0 leaves such a line
    /// plain ([`LineHighlighter::long_lines`]).
    long_line_chars: usize,
    highlighter: Highlighter<'static>,
    toml: TomlColors,
    scan: scan::Colors,
    foreground: [u8; 3],
}

impl Engine {
    fn new(language: Language, dark: bool) -> Engine {
        Engine {
            language,
            dark,
            max_line_chars: language.limits().max_line_chars,
            long_line_chars: 0,
            highlighter: Highlighter::new(theme(dark)),
            toml: TomlColors::new(dark),
            scan: scan::Colors::new(theme(dark)),
            foreground: foreground(dark),
        }
    }

    fn set_dark(&mut self, dark: bool) {
        self.dark = dark;
        self.highlighter = Highlighter::new(theme(dark));
        self.toml = TomlColors::new(dark);
        self.scan = scan::Colors::new(theme(dark));
        self.foreground = foreground(dark);
    }

    /// Runs one line, whose text is in `buf` without its break. Spans are made when `out` is
    /// given. A line over the limit leaves `run` as it was, and so does one syntect fails on;
    /// both come out plain, except that with `long_line_chars` set a line over the limit is
    /// coloured by [`step_long`](Self::step_long) when spans are asked for.
    fn step(&self, run: &mut Run, buf: &mut String, out: Option<&mut Vec<Span>>) {
        if self.over_limit(buf) {
            if let Some(out) = out
                && self.long_line_chars > 0
            {
                self.step_long(run, buf, out);
            }
            return;
        }
        self.step_piece(run, buf, out);
    }

    /// The line is longer than `max_line_chars` characters.
    fn over_limit(&self, line: &str) -> bool {
        line.len() > self.max_line_chars && line.chars().count() > self.max_line_chars
    }

    /// The line is over the limit and coloured by [`step_long`](Self::step_long) when its
    /// spans are asked for.
    fn colours_long(&self, line: &str) -> bool {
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
    fn step_long(&self, run: &Run, buf: &str, out: &mut Vec<Span>) {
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

    /// Runs one line, or one piece of a long line, with no length check: the body of
    /// [`step`](Self::step).
    fn step_piece(&self, run: &mut Run, buf: &mut String, out: Option<&mut Vec<Span>>) {
        let len = buf.len();
        match run {
            Run::Toml { open } => {
                let mut scratch = Vec::new();
                toml_line(&self.toml, buf, open, out.unwrap_or(&mut scratch));
            }
            Run::Scan(state) => {
                let Language::Scan(lang) = self.language else {
                    return;
                };
                let mut scratch = Vec::new();
                scan::scan_line(lang, &self.scan, buf, state, out.unwrap_or(&mut scratch));
            }
            Run::Syntax { parse, scopes, hl } => {
                let backup = parse.clone();
                buf.push('\n');
                let ops = match parse.parse_line(buf, syntaxes()) {
                    Ok(ops) => ops,
                    Err(_) => {
                        *parse = backup;
                        buf.truncate(len);
                        return;
                    }
                };
                if let Some(out) = out {
                    let state = hl.get_or_insert_with(|| {
                        HighlightState::new(&self.highlighter, scopes.clone())
                    });
                    let mut pos = 0;
                    let mut push = |start: usize, stop: usize, color: [u8; 3]| {
                        if start >= stop {
                            return;
                        }
                        match out.last_mut() {
                            Some(last) if last.color == color => last.end = stop as u32,
                            _ => out.push(Span {
                                start: start as u32,
                                end: stop as u32,
                                color,
                            }),
                        }
                    };
                    for (style, piece) in
                        HighlightIterator::new(state, &ops, buf, &self.highlighter)
                    {
                        let start = pos;
                        pos += piece.len();
                        let stop = pos.min(len);
                        let c = style.foreground;
                        push(start, stop, [c.r, c.g, c.b]);
                    }
                    // A parser that leaves a gap at the end keeps the text readable.
                    push(pos.min(len), len, self.foreground);
                } else {
                    *hl = None;
                }
                for (_, op) in &ops {
                    let _ = scopes.apply(op);
                }
                buf.truncate(len);
            }
        }
    }
}

/// The highlighting state of one text.
pub struct LineHighlighter {
    engine: Engine,
    plain: bool,
    total_lines: usize,
    /// K, fixed when the highlighter is made.
    spacing: usize,
    /// The state at the start of line `i * spacing`, for every such line up to the frontier.
    checkpoints: Vec<Run>,
    /// The state has reached the start of this line.
    frontier: usize,
    /// The state at `frontier`; `None` only while a call is running, or when plain.
    run: Option<Run>,
    buf: String,
    /// Under the opt-in: the spans of lines over the limit, by line, made from the text and the
    /// theme as they are now. Dropped from a line on by `invalidate_from`, wholly by `set_dark`.
    long_spans: BTreeMap<usize, Vec<Span>>,
    /// The number of spans in `long_spans`.
    long_spans_count: usize,
    /// Under the opt-in: the work of a `spans` call that stopped at its deadline, which the next
    /// call for the same lines goes on from.
    resume: Option<Resume>,
    /// Lines coloured by `step_long`, not taken from `long_spans`, for the tests.
    #[cfg(test)]
    long_runs: usize,
}

/// Where a `spans` call stopped at its deadline: the lines it asked for, the next line to run,
/// the state at its start and the spans made so far.
struct Resume {
    lines: Range<usize>,
    pos: usize,
    run: Run,
    result: Vec<Vec<Span>>,
}

impl LineHighlighter {
    /// `total_lines` and `total_bytes` describe the text; a text over the language's
    /// `max_file_bytes` is plain from the start ([`is_plain`](Self::is_plain)).
    pub fn new(
        language: Language,
        dark: bool,
        total_lines: usize,
        total_bytes: usize,
    ) -> LineHighlighter {
        let plain = !language.limits().allows_file(total_bytes);
        let (checkpoints, run) = if plain {
            (Vec::new(), None)
        } else {
            let run = Run::initial(language);
            (vec![run.snapshot()], Some(run))
        };
        LineHighlighter {
            engine: Engine::new(language, dark),
            plain,
            total_lines,
            spacing: checkpoint_spacing(total_lines),
            checkpoints,
            frontier: 0,
            run,
            buf: String::new(),
            long_spans: BTreeMap::new(),
            long_spans_count: 0,
            resume: None,
            #[cfg(test)]
            long_runs: 0,
        }
    }

    /// Forgets the spans kept for long lines and any stopped call's work.
    fn forget_long_work(&mut self) {
        self.long_spans.clear();
        self.long_spans_count = 0;
        self.resume = None;
    }

    /// Cuts the kept spans of long lines back to [`LONG_LINE_CACHE_SPANS`], keeping `keep`'s
    /// lines and dropping the line farthest from them first.
    fn trim_long_spans(&mut self, keep: Range<usize>) {
        while self.long_spans_count > LONG_LINE_CACHE_SPANS {
            let before = self
                .long_spans
                .keys()
                .next()
                .copied()
                .filter(|&k| k < keep.start);
            let after = self
                .long_spans
                .keys()
                .next_back()
                .copied()
                .filter(|&k| k >= keep.end);
            let victim = match (before, after) {
                (Some(a), Some(b)) if keep.start - a >= b + 1 - keep.end => a,
                (_, Some(b)) => b,
                (Some(a), None) => a,
                (None, None) => break,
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
    /// a space or a closing bracket, then inside quotes, then anywhere. A cut can still show: a
    /// colour that runs to the end of a line (a `//` comment, a string longer than a piece in a
    /// language whose strings end with the line) stops at it, and in TOML a piece starts as a
    /// line does, so a value cut from its key is coloured as a key, and a piece that starts with
    /// `[` as a table header. The parse state after the line is the state before it, exactly as
    /// without the opt-in, so every other line's spans are the same with it and without it, and
    /// so are the spans of the lines within the limit.
    ///
    /// The cost is linear in the coloured length: about 2.5 to 3 µs a character for Rust and
    /// minified JavaScript, 0.5 to 1.5 µs for Markdown ([`LONG_LINE_CHARS`] has the figures). It
    /// is paid only when [`spans`](Self::spans) are asked for the line, never by
    /// [`advance`](Self::advance), and once: the spans of each long line are kept, by line, and
    /// handed out again until [`invalidate_from`](Self::invalidate_from) reaches the line or
    /// [`set_dark`](Self::set_dark) changes the theme (about 3 MiB of them at most beyond the
    /// lines of the latest call, the farthest lines dropped first). A call of `spans` that stops
    /// at its deadline keeps its work too, so the same call made again goes on from where it
    /// stopped: an application that asks again after `None` always gets its answer, whatever
    /// its deadlines, and nothing is made twice.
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

    pub fn language(&self) -> Language {
        self.engine.language
    }

    pub fn dark(&self) -> bool {
        self.engine.dark
    }

    /// The file is over its limit: nothing will be coloured, and the calls below return at once.
    pub fn is_plain(&self) -> bool {
        self.plain
    }

    /// Switches the theme. Checkpoints are kept (they hold no colours); spans made from now on
    /// use the new theme.
    pub fn set_dark(&mut self, dark: bool) {
        if self.engine.dark == dark {
            return;
        }
        self.engine.set_dark(dark);
        if let Some(run) = &mut self.run {
            run.forget_colors();
        }
        self.forget_long_work();
    }

    /// The parse has reached the start of this line: spans can be made for any range starting at
    /// or before it without running lines above.
    pub fn frontier(&self) -> usize {
        if self.plain {
            self.total_lines
        } else {
            self.frontier
        }
    }

    /// The parse has reached the end of the text.
    pub fn done(&self) -> bool {
        self.plain || self.frontier >= self.total_lines
    }

    /// The number of stored checkpoints (one per K lines passed).
    pub fn checkpoint_count(&self) -> usize {
        self.checkpoints.len()
    }

    /// K, the lines between checkpoints.
    pub fn spacing(&self) -> usize {
        self.spacing
    }

    /// Runs line `pos` with `run`, which is the state at its start. When `lead`, the state is the
    /// frontier's, so the frontier moves on and a checkpoint is stored at a multiple of K.
    fn run_line<L: Lines + ?Sized>(
        &mut self,
        src: &L,
        run: &mut Run,
        pos: usize,
        lead: bool,
        out: Option<&mut Vec<Span>>,
    ) {
        src.line(pos, &mut self.buf);
        match out {
            Some(out) if self.engine.colours_long(&self.buf) => {
                // The state passes over a long line unchanged, so its spans depend only on its
                // text, the state at its start and the theme: kept until one of them changes.
                if let Some(kept) = self.long_spans.get(&pos) {
                    out.extend_from_slice(kept);
                } else {
                    let mut spans = Vec::new();
                    self.engine.step_long(run, &self.buf, &mut spans);
                    out.extend_from_slice(&spans);
                    self.long_spans_count += spans.len();
                    self.long_spans.insert(pos, spans);
                    #[cfg(test)]
                    {
                        self.long_runs += 1;
                    }
                }
            }
            out => self.engine.step(run, &mut self.buf, out),
        }
        if lead {
            let next = pos + 1;
            self.frontier = next;
            if next < self.total_lines
                && next.is_multiple_of(self.spacing)
                && next / self.spacing == self.checkpoints.len()
            {
                self.checkpoints.push(run.snapshot());
            }
        }
    }

    /// Runs the parse forward from the frontier, storing checkpoints, until the end of the text
    /// or until a line finishes after `deadline`. True while there is more to do.
    pub fn advance<L: Lines + ?Sized>(&mut self, src: &L, deadline: Instant) -> bool {
        if self.done() {
            return false;
        }
        let mut run = self
            .run
            .take()
            .expect("a highlighter that is not plain has a state");
        while self.frontier < self.total_lines {
            let pos = self.frontier;
            self.run_line(src, &mut run, pos, true, None);
            if Instant::now() >= deadline {
                break;
            }
        }
        self.run = Some(run);
        !self.done()
    }

    /// Spans for each line of `lines` (clamped to the text). `None` when `lines.start` is past
    /// the frontier, or when `deadline` passed first (checkpoints made on the way are kept, so the
    /// next call starts further on). A line's spans are sorted, do not overlap and cover its text
    /// from 0 to its length; an empty `Vec` is a plain line (over the line limit, or no colour
    /// change), drawn in [`foreground`]. A line over the limit has spans too under
    /// [`long_lines`](Self::long_lines), and can take far longer than a line within it: the
    /// deadline is looked at between lines only, after at least one line. Under that opt-in the
    /// spans of long lines are kept for later calls, and a call that stops at its deadline
    /// keeps the lines it made, so the next call for the same `lines` goes on after them; any
    /// other call, `invalidate_from` and `set_dark` drop that stopped work (see
    /// [`long_lines`](Self::long_lines)). Without the opt-in a stopped call's work is lost, as
    /// before.
    pub fn spans<L: Lines + ?Sized>(
        &mut self,
        src: &L,
        lines: Range<usize>,
        deadline: Instant,
    ) -> Option<Vec<Vec<Span>>> {
        let start = lines.start.min(self.total_lines);
        let end = lines.end.min(self.total_lines).max(start);
        if self.plain {
            return Some(vec![Vec::new(); end - start]);
        }
        if start > self.frontier {
            return None;
        }
        if start == end {
            return Some(Vec::new());
        }
        let resumed = self.resume.take().filter(|r| r.lines == (start..end));
        let (mut pos, mut run, mut lead, mut result) = if let Some(r) = resumed {
            // The state is the one at `r.pos`; the frontier is at or past it, so `lead` turns on
            // in the loop if the two meet.
            (r.pos, r.run, false, r.result)
        } else if start == self.frontier {
            let run = self
                .run
                .take()
                .expect("a highlighter that is not plain has a state");
            (start, run, true, Vec::with_capacity(end - start))
        } else {
            // The nearest checkpoint at or before `start`. One is always there (line 0's); a
            // missing later one costs running more lines, never a wrong state.
            let at = (start / self.spacing).min(self.checkpoints.len().saturating_sub(1));
            let from = self.checkpoints.get(at).cloned()?;
            (
                at * self.spacing,
                from,
                false,
                Vec::with_capacity(end - start),
            )
        };
        let mut finished = true;
        while pos < end {
            if pos == self.frontier {
                lead = true;
            }
            if pos >= start {
                let mut line = Vec::new();
                self.run_line(src, &mut run, pos, lead, Some(&mut line));
                result.push(line);
            } else {
                self.run_line(src, &mut run, pos, lead, None);
            }
            pos += 1;
            if pos < end && Instant::now() >= deadline {
                finished = false;
                break;
            }
        }
        let answer = if finished {
            Some(result)
        } else {
            if self.engine.long_line_chars > 0 {
                self.resume = Some(Resume {
                    lines: start..end,
                    pos,
                    run: run.clone(),
                    result,
                });
            }
            None
        };
        if lead {
            self.run = Some(run);
        }
        if self.engine.long_line_chars > 0 {
            self.trim_long_spans(start..end);
        }
        answer
    }

    /// The text changed from `line` on and now has `total_lines` lines (`line_delta` more than
    /// before, negative for fewer). Checkpoints after `line` are dropped, and the frontier moves
    /// back to the last one kept. Used by editing (phase 2); tested from phase 1.
    ///
    /// Checkpoints are not shifted: lines after the change are run again, which keeps the stored
    /// states exact. Comparing with shifted old states to stop early is left for phase 2.
    pub fn invalidate_from(&mut self, line: usize, total_lines: usize, line_delta: isize) {
        let _ = line_delta;
        self.total_lines = total_lines;
        let gone = self.long_spans.split_off(&line);
        self.long_spans_count -= gone.values().map(Vec::len).sum::<usize>();
        self.resume = None;
        if self.plain {
            return;
        }
        // Also when the frontier is at `line`: a parse that reached the old end stored no
        // checkpoint there (none is stored at the end of the text), and lines added after it
        // need one, or every later checkpoint would be missing and `spans` would index past them.
        if self.frontier >= line {
            // The state at the start of `line` is still right, so a checkpoint at `line` stays.
            let keep = (line / self.spacing + 1).min(self.checkpoints.len());
            self.checkpoints.truncate(keep);
            let last = self.checkpoints.len() - 1;
            self.frontier = last * self.spacing;
            self.run = Some(self.checkpoints[last].clone());
        }
        if self.frontier > total_lines {
            // The text became shorter than the state's position (a checkpoint past its end).
            let keep = (total_lines / self.spacing + 1).min(self.checkpoints.len());
            self.checkpoints.truncate(keep);
            let last = self.checkpoints.len() - 1;
            self.frontier = last * self.spacing;
            self.run = Some(self.checkpoints[last].clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens;
    use std::time::Duration;

    struct Text(Vec<String>);

    impl Text {
        fn new(source: &str) -> Text {
            Text(source.split('\n').map(str::to_owned).collect())
        }
    }

    impl Lines for Text {
        fn len_lines(&self) -> usize {
            self.0.len()
        }
        fn line(&self, index: usize, out: &mut String) {
            out.clear();
            out.push_str(&self.0[index]);
        }
    }

    fn far() -> Instant {
        Instant::now() + Duration::from_secs(120)
    }

    fn rust() -> Language {
        Language::by_token("rust").unwrap()
    }

    fn highlighter(language: Language, dark: bool, text: &Text) -> LineHighlighter {
        let bytes = text.0.iter().map(|l| l.len() + 1).sum();
        LineHighlighter::new(language, dark, text.len_lines(), bytes)
    }

    fn all_spans(language: Language, dark: bool, text: &Text) -> Vec<Vec<Span>> {
        let mut h = highlighter(language, dark, text);
        h.spans(text, 0..text.len_lines(), far()).unwrap()
    }

    /// The colour of each byte of a line, the foreground where there are no spans.
    fn byte_colors(spans: &[Span], len: usize, fg: [u8; 3]) -> Vec<[u8; 3]> {
        let mut out = vec![fg; len];
        let mut at = 0;
        for span in spans {
            assert_eq!(span.start as usize, at, "contiguous: {spans:?}");
            assert!(span.end > span.start, "not empty: {spans:?}");
            out[span.start as usize..span.end as usize].fill(span.color);
            at = span.end as usize;
        }
        if !spans.is_empty() {
            assert_eq!(at, len, "covers the line: {spans:?}");
        }
        out
    }

    /// Every byte of the text must get the colour `tokens` gives it.
    fn assert_matches_tokens(source: &str, name: &str, dark: bool) {
        let language = Language::by_token(name).unwrap();
        let text = Text::new(source);
        let spans = all_spans(language, dark, &text);
        let expected = tokens(source, Some(name), dark).unwrap();
        let mut offset = 0;
        for (index, line) in text.0.iter().enumerate() {
            let got = byte_colors(&spans[index], line.len(), foreground(dark));
            for (i, color) in got.iter().enumerate() {
                let at = offset + i;
                let token = expected.iter().find(|t| t.range.contains(&at)).unwrap();
                assert_eq!(
                    *color, token.color,
                    "{name} dark={dark} line {index} byte {i} of {line:?}"
                );
            }
            offset += line.len() + 1;
        }
    }

    #[test]
    fn line_comments_by_language() {
        let of =
            |file: &str| Language::for_path(Path::new(file), "").and_then(Language::line_comment);
        assert_eq!(of("a.rs"), Some("//"));
        assert_eq!(of("a.c"), Some("//"));
        assert_eq!(of("a.js"), Some("//"));
        assert_eq!(of("a.ts"), Some("//"));
        assert_eq!(of("a.py"), Some("#"));
        assert_eq!(of("a.sh"), Some("#"));
        assert_eq!(of("a.yaml"), Some("#"));
        assert_eq!(of("Cargo.toml"), Some("#"));
        assert_eq!(of("Makefile"), Some("#"));
        assert_eq!(of("a.sql"), Some("--"));
        assert_eq!(of("a.lua"), Some("--"));
        assert_eq!(of("a.bat"), Some("REM"));
        assert_eq!(of("a.tex"), Some("%"));
        // Block comments only, or none.
        assert_eq!(of("a.html"), None);
        assert_eq!(of("a.css"), None);
        assert_eq!(of("a.md"), None);
        assert_eq!(of("a.json"), None);
        // Every name in the table is a syntax of the bundled set.
        for token in [
            "Rust",
            "C",
            "C++",
            "C#",
            "Java",
            "JavaScript",
            "Go",
            "D",
            "Objective-C",
            "Objective-C++",
            "Scala",
            "PHP",
            "Groovy",
            "ActionScript",
            "Pascal",
            "Graphviz (DOT)",
            "Python",
            "Ruby",
            "Bourne Again Shell (bash)",
            "Perl",
            "R",
            "YAML",
            "Makefile",
            "Tcl",
            "SQL",
            "Lua",
            "Haskell",
            "Lisp",
            "Clojure",
            "LaTeX",
            "TeX",
            "Erlang",
            "MATLAB",
            "Batch File",
        ] {
            let found = syntaxes().find_syntax_by_name(token).map(Language::Syntax);
            assert!(
                found.and_then(Language::line_comment).is_some(),
                "{token} is not a bundled syntax"
            );
        }
    }

    const RUST: &str = "//! doc\nuse std::fmt;\n\n/* block\n   comment */\nstruct P<'a> { x: &'a str, n: u32 }\n\nimpl P<'_> {\n    fn go(&self) -> String {\n        let s = r#\"raw \"quoted\" text\"#;\n        let t = \"a\\\"b\";\n        println!(\"{} {}\", s, self.n + 0x1f);\n        format!(\"{t}\") // tail\n    }\n}\n";
    const MARKDOWN: &str = "# Title\n\nSome *emphasis*, **bold**, `code` and a [link](http://x.y).\n\n- one\n- two\n  - nested\n\n> quote\n\n```rust\nfn main() { let x = 1; }\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```json\n{\"k\": [1, true, null]}\n```\n\nEnd.\n";
    const JSON: &str = "{\n  \"name\": \"x\",\n  \"list\": [1, 2.5, true, null],\n  \"nested\": {\n    \"a\": \"b\\n\"\n  }\n}\n";
    const PYTHON: &str = "import os\n\n@decorator\ndef f(a, b=2):\n    \"\"\"Doc\n    string.\"\"\"\n    x = [i for i in range(10) if i % 2]\n    return f'{a}' + \"s\"  # note\n\nclass C(object):\n    pass\n";

    #[test]
    fn a_line_by_line_pass_gives_the_viewers_colours() {
        for dark in [false, true] {
            assert_matches_tokens(RUST, "rust", dark);
            assert_matches_tokens(MARKDOWN, "markdown", dark);
            assert_matches_tokens(JSON, "json", dark);
            assert_matches_tokens(PYTHON, "python", dark);
        }
    }

    fn generated_rust(lines: usize) -> String {
        let mut s = String::new();
        let mut count = 0;
        let mut n = 0;
        while count < lines {
            let piece = match n % 7 {
                0 => format!("/// Doc for item {n}\n"),
                1 => format!("pub fn item_{n}(a: u32, b: &str) -> u32 {{\n"),
                2 => format!("    let text = \"value {n}\"; // note\n"),
                3 => "    /* a\n       block */\n".to_string(),
                4 => format!("    if a > {n} {{ return a * 2 + b.len() as u32; }}\n"),
                5 => "    let raw = r#\"x \"y\" z\"#;\n    a\n}\n".to_string(),
                _ => format!("struct S{n} {{ field: Vec<u8> }}\n\n"),
            };
            count += piece.matches('\n').count();
            s.push_str(&piece);
            n += 1;
        }
        s
    }

    #[test]
    fn a_checkpoint_resume_equals_one_pass() {
        let source = generated_rust(5000);
        let text = Text::new(&source);
        for dark in [false, true] {
            let mut h = highlighter(rust(), dark, &text);
            while h.advance(&text, far()) {}
            assert!(h.done());
            let resumed = h.spans(&text, 3000..3060, far()).unwrap();
            let mut fresh = highlighter(rust(), dark, &text);
            let whole = fresh.spans(&text, 0..3060, far()).unwrap();
            assert_eq!(resumed.len(), 60);
            assert_eq!(resumed[..], whole[3000..]);
            assert!(resumed.iter().any(|l| l.len() > 1));
            // A start that is not a multiple of K.
            let odd = h.spans(&text, 3001..3002, far()).unwrap();
            assert_eq!(odd[0], whole[3001]);
        }
        assert_eq!(checkpoint_spacing(5000), 16);
        assert_eq!(checkpoint_spacing(300_000), 100);
        assert_eq!(checkpoint_spacing(10), 16);
        let h = highlighter(rust(), false, &text);
        assert_eq!(h.spacing(), 16);
    }

    #[test]
    fn checkpoints_are_stored_at_multiples_of_k() {
        let source = generated_rust(200);
        let text = Text::new(&source);
        let mut h = highlighter(rust(), false, &text);
        assert_eq!(h.checkpoint_count(), 1);
        while h.advance(&text, far()) {}
        assert_eq!(h.checkpoint_count(), (text.len_lines() - 1) / 16 + 1);
    }

    #[test]
    fn a_line_over_the_limit_is_plain_and_leaves_the_state() {
        let long = format!("    let v = {};", "1 + ".repeat(300) + "1");
        assert!(long.chars().count() > 1000);
        let with = Text(vec![
            "fn main() {".into(),
            long,
            "    let y = \"s\"; // c".into(),
            "}".into(),
        ]);
        let without = Text(vec![
            "fn main() {".into(),
            "    let y = \"s\"; // c".into(),
            "}".into(),
        ]);
        let a = all_spans(rust(), false, &with);
        let b = all_spans(rust(), false, &without);
        assert!(a[1].is_empty());
        assert!(!b[1].is_empty());
        assert_eq!(a[0], b[0]);
        assert_eq!(a[2], b[1]);
        assert_eq!(a[3], b[2]);
        // Characters are counted, not bytes: 600 two-byte characters are within the limit.
        let wide = Text(vec![format!("// {}", "é".repeat(600))]);
        assert!(wide.0[0].len() > 1000);
        assert!(!all_spans(rust(), false, &wide)[0].is_empty());
    }

    #[test]
    fn a_file_over_the_limit_is_plain() {
        let mut h = LineHighlighter::new(rust(), false, 10, Limits::CODE.max_file_bytes + 1);
        assert!(h.is_plain());
        assert!(h.done());
        let text = Text::new(&"a\n".repeat(9));
        assert!(!h.advance(&text, far()));
        let spans = h.spans(&text, 2..7, far()).unwrap();
        assert_eq!(spans, vec![Vec::<Span>::new(); 5]);
        assert_eq!(h.frontier(), 10);
        let md = Language::by_token("markdown").unwrap();
        assert!(!LineHighlighter::new(md, false, 10, 300 << 10).is_plain());
        assert!(LineHighlighter::new(md, false, 10, (300 << 10) + 1).is_plain());
    }

    #[test]
    fn set_dark_changes_colours_and_keeps_the_frontier() {
        let source = generated_rust(100);
        let text = Text::new(&source);
        let mut h = highlighter(rust(), false, &text);
        let light = h.spans(&text, 0..40, far()).unwrap();
        let frontier = h.frontier();
        assert_eq!(frontier, 40);
        h.set_dark(true);
        assert!(h.dark());
        assert_eq!(h.frontier(), frontier);
        let dark = h.spans(&text, 0..40, far()).unwrap();
        assert_ne!(light, dark);
        let fresh = all_spans(rust(), true, &text);
        assert_eq!(dark[..], fresh[..40]);
        // From the frontier itself, whose running state held the light theme's styles.
        let mut h = highlighter(rust(), false, &text);
        h.spans(&text, 0..40, far()).unwrap();
        h.set_dark(true);
        let next = h.spans(&text, 40..60, far()).unwrap();
        assert_eq!(next[..], fresh[40..60]);
    }

    type Edit = Box<dyn Fn(&mut Vec<String>)>;

    #[test]
    fn invalidate_then_rerun_equals_a_fresh_highlighter() {
        let source = generated_rust(400);
        let old = Text::new(&source);
        let cases: Vec<(usize, Edit, isize)> = vec![
            (100, Box::new(|v| v[100] = "    let q = \"open".into()), 0),
            (
                100,
                Box::new(|v| {
                    v[100] = "/* start".into();
                    v.insert(101, "more".into());
                }),
                1,
            ),
            (
                37,
                Box::new(|v| {
                    v.drain(37..40);
                }),
                -3,
            ),
            (16, Box::new(|v| v[16] = "fn x() {".into()), 0),
            (5, Box::new(|v| v.insert(5, "\"\"\"".into())), 1),
            (399, Box::new(|v| v.push("tail".into())), 1),
        ];
        for (line, edit, delta) in cases {
            let mut h = highlighter(rust(), false, &old);
            while h.advance(&old, far()) {}
            let mut lines = old.0.clone();
            edit(&mut lines);
            let new = Text(lines);
            assert_eq!(new.0.len() as isize - old.0.len() as isize, delta);
            h.invalidate_from(line, new.len_lines(), delta);
            assert!(h.frontier() <= line);
            assert_eq!(h.frontier() % 16, 0);
            let rerun = h.spans(&new, 0..new.len_lines(), far()).unwrap();
            assert_eq!(rerun, all_spans(rust(), false, &new), "edit at {line}");
            assert!(h.done());
        }
        // A partly run highlighter keeps what it has.
        let mut h = highlighter(rust(), false, &old);
        h.spans(&old, 0..50, far()).unwrap();
        h.invalidate_from(200, old.len_lines(), 0);
        assert_eq!(h.frontier(), 50);
    }

    #[test]
    fn lines_added_after_a_text_that_ends_on_a_checkpoint_line_get_their_checkpoints() {
        // 32 lines with K = 16: the parse reaches the end, where no checkpoint is stored.
        let line = |i: usize| format!("let x{i} = \"{i}\"; // {i}");
        let old = Text((0..32).map(line).collect());
        let mut h = highlighter(rust(), false, &old);
        while h.advance(&old, far()) {}
        assert_eq!(h.spacing(), 16);
        assert_eq!(h.checkpoint_count(), 2);
        let new = Text((0..64).map(line).collect());
        h.invalidate_from(32, 64, 32);
        while h.advance(&new, far()) {}
        assert_eq!(h.checkpoint_count(), 4, "checkpoints at 0, 16, 32 and 48");
        let fresh = all_spans(rust(), false, &new);
        assert_eq!(h.spans(&new, 33..34, far()).unwrap(), fresh[33..34]);
        assert_eq!(h.spans(&new, 50..64, far()).unwrap(), fresh[50..64]);
    }

    #[test]
    fn deadlines_stop_after_one_line_and_keep_progress() {
        let source = generated_rust(300);
        let text = Text::new(&source);
        let mut h = highlighter(rust(), false, &text);
        let past = Instant::now();
        assert!(h.advance(&text, past));
        assert_eq!(h.frontier(), 1);
        assert!(h.spans(&text, 0..10, past).is_none());
        // Run from a checkpoint behind the frontier: nothing new is learnt.
        assert_eq!(h.frontier(), 1);
        // Past the frontier: nothing runs.
        assert!(h.spans(&text, 5..10, past).is_none());
        assert_eq!(h.frontier(), 1);
        // Each call from the frontier moves one line on and then stops.
        for _ in 0..3 {
            let f = h.frontier();
            assert!(h.spans(&text, f..f + 3, past).is_none());
            assert_eq!(h.frontier(), f + 1);
        }
        let f = h.frontier();
        assert_eq!(h.spans(&text, f..f + 1, past).unwrap().len(), 1);
        assert_eq!(h.frontier(), f + 1);
        let fresh = all_spans(rust(), false, &text);
        let f = h.frontier();
        assert_eq!(
            h.spans(&text, f - 3..f, far()).unwrap()[..],
            fresh[f - 3..f]
        );
    }

    const TOML: &str = "# comment\n[package]\nname = \"mdview\" # trailing\nedition = 2024\ntext = \"\"\"\nmany # not a comment\n\"\"\"\n\u{f6}n = true\n";
    const TOML_MULTI: &str = "title = 'TOML'\nliteral = '''\nline # one \"q\"\n  [not.a.table]\nend''' # after\nbasic = \"\"\"\nhas \\\"escape\\\" and \"\"quotes\"\" \"\"\" \nrest = [1, 2.5e3, -4, +5, 0x1F, 1979-05-27T07:32:00Z]\nlist = [\n  \"a\", 'b', # inner\n]\n[[arr.of.tables]] # trailing\n  key.sub = { x = true, y = \"s\\\\\" }\nbad = \"unterminated\\\nkey with space = inf\n\u{fc}ml = \"\u{e7}\u{15f}\" # t\u{fc}rk\u{e7}e\n\n";

    #[test]
    fn toml_line_wise_equals_the_viewers_scanner() {
        for source in [TOML, TOML_MULTI] {
            for dark in [false, true] {
                let text = Text::new(source);
                let spans = all_spans(Language::Toml, dark, &text);
                let expected = tokens(source, Some("toml"), dark).unwrap();
                let mut offset = 0;
                for (index, line) in text.0.iter().enumerate() {
                    let got = byte_colors(&spans[index], line.len(), [0; 3]);
                    for (i, color) in got.iter().enumerate() {
                        let token = expected
                            .iter()
                            .find(|t| t.range.contains(&(offset + i)))
                            .unwrap();
                        assert_eq!(*color, token.color, "line {index} byte {i} of {line:?}");
                    }
                    offset += line.len() + 1;
                }
            }
        }
        // And from a checkpoint inside a multi-line string.
        let text = Text::new(&TOML_MULTI.repeat(20));
        let mut h = highlighter(Language::Toml, false, &text);
        while h.advance(&text, far()) {}
        let all = all_spans(Language::Toml, false, &text);
        for start in [17, 33, 49] {
            let got = h.spans(&text, start..start + 6, far()).unwrap();
            assert_eq!(got[..], all[start..start + 6]);
        }
    }

    #[test]
    fn languages_are_found_by_path_and_first_line() {
        let find = |p: &str, first: &str| Language::for_path(Path::new(p), first);
        assert_eq!(find("main.rs", ""), Language::by_token("rust"));
        assert_eq!(find("src/main.rs", "").unwrap().name(), "Rust");
        assert_eq!(find("README.md", "").unwrap().name(), "Markdown");
        assert_eq!(find("Cargo.toml", ""), Some(Language::Toml));
        assert_eq!(find("Cargo.lock", ""), Some(Language::Toml));
        assert_eq!(find("a.TOML", ""), Some(Language::Toml));
        for js in ["x.jsx", "x.mjs", "x.cjs", "x.js"] {
            assert_eq!(find(js, "").unwrap().name(), "JavaScript", "{js}");
        }
        for ts in ["x.ts", "x.tsx"] {
            assert_eq!(find(ts, "").unwrap().name(), "TypeScript", "{ts}");
        }
        assert_eq!(find("script.py", "").unwrap().name(), "Python");
        let bash = find("deploy", "#!/bin/bash").unwrap();
        assert!(
            bash.name().to_lowercase().contains("bash"),
            "{}",
            bash.name()
        );
        assert_eq!(find("notes.txt", ""), None);
        assert_eq!(find("notes.txt", "just text"), None);
        assert_eq!(find("plain", "hello"), None);
        assert_eq!(find("Makefile", "").unwrap().name(), "Makefile");
        assert_eq!(Language::Toml.name(), "TOML");
        assert_eq!(Language::Toml.limits(), Limits::CODE);
        assert_eq!(find("a.md", "").unwrap().limits(), Limits::MARKDOWN);
        assert_eq!(find("a.rs", "").unwrap().limits(), Limits::CODE);
        assert_eq!(Language::by_token("ts").unwrap().name(), "TypeScript");
        assert_eq!(Language::by_token("jsx"), Language::by_token("js"));
        assert_eq!(Language::by_token("TOML"), Some(Language::Toml));
        assert_eq!(Language::by_token("nope"), None);
        assert_eq!(Language::by_token("text"), None);
    }

    #[test]
    fn foregrounds_are_the_themes_and_differ() {
        assert_ne!(foreground(false), foreground(true));
    }

    #[test]
    fn spans_are_contiguous_and_on_char_boundaries_for_turkish_and_cjk() {
        let source = "let ad = \"\u{130}stanbul'da \u{e7}ok g\u{fc}zel \u{15f}ehir \u{131}\u{11f}\u{15f}\"; // t\u{fc}rk\u{e7}e yorum\nlet \u{540d}\u{524d} = \"\u{65e5}\u{672c}\u{8a9e}\u{306e}\u{30c6}\u{30ad}\u{30b9}\u{30c8}\u{3001}\u{6f22}\u{5b57}\"; // \u{30b3}\u{30e1}\u{30f3}\u{30c8} \u{4e2d}\u{6587}\nfn \u{95a2}\u{6570}() -> u8 { '\u{fc}' as u8 }\n\"\u{1c5}\" + \"\u{1f600} emoji\"\n";
        let text = Text::new(source);
        for language in [
            rust(),
            Language::by_token("python").unwrap(),
            Language::Toml,
        ] {
            let spans = all_spans(language, false, &text);
            for (line, spans) in text.0.iter().zip(&spans) {
                let mut at = 0;
                for span in spans {
                    assert_eq!(span.start as usize, at);
                    assert!(span.end > span.start);
                    assert!(
                        line.is_char_boundary(span.start as usize),
                        "{line:?} {span:?}"
                    );
                    assert!(
                        line.is_char_boundary(span.end as usize),
                        "{line:?} {span:?}"
                    );
                    at = span.end as usize;
                }
                if !line.is_empty() {
                    assert_eq!(at, line.len(), "{language:?} {line:?}");
                }
            }
        }
    }

    #[test]
    fn empty_and_one_line_texts_work() {
        let text = Text::new("");
        let mut h = highlighter(rust(), false, &text);
        assert_eq!(
            h.spans(&text, 0..5, far()).unwrap(),
            vec![Vec::<Span>::new()]
        );
        assert!(h.done());
        assert!(!h.advance(&text, far()));
        assert_eq!(h.spans(&text, 7..9, far()), Some(Vec::new()));
    }
}

#[cfg(test)]
#[path = "incremental_scan_tests.rs"]
mod scan_tests;

#[cfg(test)]
#[path = "incremental_long_tests.rs"]
mod long_tests;

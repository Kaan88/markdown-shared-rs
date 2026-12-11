//! Lines over the language's limit under [`LineHighlighter::long_lines`], and [`cut_piece`].

use super::long::{LONG_LINE_CACHE_SPANS, cut_piece};
use super::*;
use crate::tokens;
use std::time::Duration;

struct Text(Vec<String>);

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

fn markdown() -> Language {
    Language::by_token("markdown").unwrap()
}

/// Spans of every line, with `long` passed to `long_lines` (0: the default).
fn all_spans(language: Language, long: usize, text: &Text) -> Vec<Vec<Span>> {
    let bytes = text.0.iter().map(|l| l.len() + 1).sum();
    let mut h = LineHighlighter::new(language, false, text.len_lines(), bytes).long_lines(long);
    h.spans(text, 0..text.len_lines(), far()).unwrap()
}

/// `unit` repeated to at least `chars` characters, cut to exactly `chars`.
fn repeated(unit: &str, chars: usize) -> String {
    unit.chars().cycle().take(chars).collect()
}

/// Dense inline Markdown: bold, emphasis, code, a link, strike-through.
const DENSE: &str = "**bold** *em* `code` [link](http://x.y) ~~s~~ ";

/// The colour of each byte of `line`, checking that the spans are sorted, contiguous, not
/// empty, on char boundaries and cover the line.
fn byte_colors(line: &str, spans: &[Span]) -> Vec<[u8; 3]> {
    assert!(!spans.is_empty(), "coloured");
    let mut out = vec![[0; 3]; line.len()];
    let mut at = 0;
    for span in spans {
        let (start, end) = (span.start as usize, span.end as usize);
        assert_eq!(start, at, "contiguous");
        assert!(end > start, "not empty");
        assert!(line.is_char_boundary(start) && line.is_char_boundary(end));
        out[start..end].fill(span.color);
        at = end;
    }
    assert_eq!(at, line.len(), "covers the line");
    out
}

#[test]
fn an_over_limit_markdown_or_rust_line_is_plain_by_default_and_coloured_with_long_lines() {
    let md = repeated(DENSE, 25_000);
    let rs = format!(
        "    let v = {};",
        repeated("foo(1, \"s\") + 0x1f + ", 25_000)
    );
    for (language, line, limit) in [(markdown(), md, 200), (rust(), rs, 1_000)] {
        let text = Text(vec![line.clone()]);
        assert!(line.chars().count() > LONG_LINE_PIECE_CHARS * 2);
        // The default is unchanged: the whole line is plain.
        assert!(all_spans(language, 0, &text)[0].is_empty(), "{language:?}");
        let spans = &all_spans(language, LONG_LINE_CHARS, &text)[0];
        let colors = byte_colors(&line, spans);
        let fg = foreground(false);
        // Coloured past the old limit, and past two pieces (of at most LONG_LINE_PIECE_CHARS).
        for from in [limit, LONG_LINE_PIECE_CHARS * 2 + 100] {
            let mut seen = colors[from..from + 200].to_vec();
            seen.sort();
            seen.dedup();
            assert!(seen.len() >= 3, "{language:?} at {from}: {seen:?}");
            assert!(seen.iter().any(|c| *c != fg), "{language:?} at {from}");
        }
    }
}

#[test]
fn a_long_line_in_one_piece_gets_the_viewers_colours() {
    // Under LONG_LINE_PIECE_CHARS the line is parsed whole, as the viewer's `tokens` parses it.
    let md = repeated(DENSE, 5_000);
    let rs = format!("let v = {};", repeated("foo(1, \"s\") + 0x1f + ", 5_000));
    for (language, name, line) in [(markdown(), "markdown", md), (rust(), "rust", rs)] {
        let text = Text(vec![line.clone()]);
        let colors = byte_colors(&line, &all_spans(language, LONG_LINE_CHARS, &text)[0]);
        let expected = tokens(&line, Some(name), false).unwrap();
        for (i, color) in colors.iter().enumerate() {
            let token = expected.iter().find(|t| t.range.contains(&i)).unwrap();
            assert_eq!(*color, token.color, "{name} byte {i}");
        }
    }
}

/// Every byte of `line`, coloured under the opt-in, against the viewer's `tokens`, which parses
/// it whole. Returns the colours and the first cut.
fn assert_as_the_viewer(name: &str, line: &str) -> (Vec<[u8; 3]>, usize) {
    let language = Language::by_token(name).unwrap();
    let text = Text(vec![line.to_owned()]);
    let colors = byte_colors(line, &all_spans(language, LONG_LINE_CHARS, &text)[0]);
    let expected = tokens(line, Some(name), false).unwrap();
    let cut = cut_piece(line, 0, LONG_LINE_PIECE_CHARS, false).0;
    assert!(cut < line.len(), "{name}: one piece");
    for (i, color) in colors.iter().enumerate() {
        let token = expected.iter().find(|t| t.range.contains(&i)).unwrap();
        assert_eq!(*color, token.color, "{name} byte {i} (first cut at {cut})");
    }
    (colors, cut)
}

#[test]
fn minified_json_and_javascript_are_cut_outside_their_strings() {
    // Strings with spaces in them, so a cut before a word would fall inside one; and JSON and
    // JavaScript strings end at the end of a line, which a cut is to syntect.
    let json = format!(
        "[{}{{}}]",
        repeated(
            "{\"name\":\"some words in it\",\"n\":12,\"ok\":true},",
            25_000
        )
    );
    assert_as_the_viewer("json", &json);
    let js = repeated(
        "var a=\"some words in it\";function f(b){return b+1}",
        25_000,
    );
    assert_as_the_viewer("js", &js);
}

#[test]
fn a_string_or_comment_across_a_cut_is_carried_into_the_next_piece() {
    let words = repeated("words in a quoted run ", 12_000);
    // A Rust string runs across lines, so a cut inside it is safe when the state is carried;
    // so is a block comment.
    for (line, from) in [
        (
            format!("let v = 1; let s = \"{words}\"; let w = 0x1f;"),
            "\"words",
        ),
        (format!("let v = 1; /* {words} */ let w = \"s\";"), "/*"),
    ] {
        let (colors, cut) = assert_as_the_viewer("rust", &line);
        let inside = line.find(from).unwrap() + 1;
        assert!(inside < cut, "the cut is inside the run");
        assert!(
            colors[inside..cut + 20]
                .iter()
                .all(|c| *c == colors[inside]),
            "one colour from {inside} to past the cut at {cut}"
        );
    }
}

#[test]
fn past_long_line_chars_the_line_is_plain() {
    let line = format!("let v = {};", repeated("foo(1, \"s\") + 0x1f + ", 5_000));
    let text = Text(vec![line.clone()]);
    let spans = &all_spans(rust(), 1_500, &text)[0];
    let colors = byte_colors(&line, spans);
    let fg = foreground(false);
    // ASCII, so characters are bytes.
    assert!(colors[1_500..].iter().all(|c| *c == fg));
    assert!(colors[1_000..1_500].iter().any(|c| *c != fg));
    let last = spans.last().unwrap();
    assert_eq!((last.end as usize, last.color), (line.len(), fg));
}

#[test]
fn the_lines_after_a_long_line_are_the_same_with_and_without_long_lines() {
    // Each long line, parsed whole, would leave a state that colours the next lines differently:
    // a block comment left open in Rust, an HTML comment left open in Markdown.
    let rs_long = format!("    let v = {} /* open", repeated("1 + ", 1_200));
    let md_long = format!("{} <!-- open", repeated(DENSE, 600));
    let cases = [
        (
            rust(),
            vec!["fn main() {", "RUST", "    let y = \"s\"; // c", "}"],
            rs_long,
        ),
        (
            markdown(),
            vec!["# Title", "MD", "Some *emphasis* and `code`.", "", "- item"],
            md_long,
        ),
    ];
    for (language, lines, long) in cases {
        let with: Vec<String> = lines
            .iter()
            .map(|l| {
                if *l == "RUST" || *l == "MD" {
                    long.clone()
                } else {
                    (*l).to_owned()
                }
            })
            .collect();
        let without: Vec<String> = with.iter().filter(|l| **l != long).cloned().collect();
        let (with, without) = (Text(with), Text(without));
        let off = all_spans(language, 0, &with);
        let on = all_spans(language, LONG_LINE_CHARS, &with);
        let none = all_spans(language, 0, &without);
        assert!(off[1].is_empty());
        assert!(!on[1].is_empty());
        for i in [0, 2, 3] {
            assert_eq!(on[i], off[i], "{language:?} line {i}");
        }
        assert_eq!(on[0], none[0]);
        assert_eq!(on[2..], none[1..], "{language:?}");
        // From a checkpoint past the long line, after `advance` ran over it.
        let many = Text((0..40).flat_map(|_| with.0.clone()).collect());
        let bytes = many.0.iter().map(|l| l.len() + 1).sum();
        let mut h = LineHighlighter::new(language, false, many.len_lines(), bytes)
            .long_lines(LONG_LINE_CHARS);
        while h.advance(&many, far()) {}
        let tail = h.spans(&many, 100..120, far()).unwrap();
        assert_eq!(
            tail[..],
            all_spans(language, LONG_LINE_CHARS, &many)[100..120]
        );
    }
}

#[test]
fn lines_within_the_limit_are_the_same_with_and_without_long_lines() {
    let source = "# Title\n\nSome *emphasis*, **bold**, `code` and a [link](http://x.y).\n\n```rust\nfn main() { let x = \"s\"; /* c */ }\n```\n\n> quote\n";
    let rust_source = "//! doc\nuse std::fmt;\n/* block\n   comment */\nfn go(&self) -> String { format!(\"{t}\") } // tail\n";
    for (language, source) in [
        (markdown(), source),
        (rust(), rust_source),
        (Language::Toml, "[a]\nb = \"\"\"\nc\n\"\"\"\n"),
        (
            Language::by_token("kotlin").unwrap(),
            "val s = \"x\" // c\n",
        ),
    ] {
        let text = Text(source.split('\n').map(str::to_owned).collect());
        assert_eq!(
            all_spans(language, LONG_LINE_CHARS, &text),
            all_spans(language, 0, &text),
            "{language:?}"
        );
    }
}

#[test]
fn long_lines_of_multi_byte_text_are_cut_on_char_boundaries_in_every_language() {
    let turkish = repeated(
        "\u{130}stanbul'da \u{e7}ok g\u{fc}zel \u{15f}ehir \u{131}\u{11f}\u{15f} `kod` **kal\u{131}n** ",
        12_000,
    );
    // No space at all: every cut is a plain character count, between three-byte characters.
    let cjk = repeated(
        "\u{65e5}\u{672c}\u{8a9e}\u{306e}\u{30c6}\u{30ad}\u{30b9}\u{30c8}\u{1f600}",
        12_000,
    );
    let mixed = repeated(
        "\"\u{e9}t\u{e9}\" + '\u{fc}' + /* \u{e7} */ x\u{1c5} ; ",
        12_000,
    );
    for language in [
        markdown(),
        rust(),
        Language::by_token("python").unwrap(),
        Language::Toml,
        Language::by_token("kotlin").unwrap(),
        Language::by_token("ts").unwrap(),
    ] {
        for line in [&turkish, &cjk, &mixed] {
            let text = Text(vec![line.clone(), "x".into()]);
            let spans = all_spans(language, LONG_LINE_CHARS, &text);
            byte_colors(line, &spans[0]);
            // A cap that falls inside a character's bytes is a character count, not a byte one.
            let capped = all_spans(language, 10_007, &text);
            byte_colors(line, &capped[0]);
        }
    }
}

#[test]
fn cut_piece_cuts_before_a_word_on_char_boundaries_and_always_moves_on() {
    // A cut after a space and before a letter wins over a later cut after a space, which is
    // before '#' here.
    assert_eq!(cut_piece("aaaa bbbb cccc #ddd", 0, 15, false).0, 10);
    // Not before '#', '-', '>' or a digit, which would start a block: after a space or `;`.
    assert_eq!(cut_piece("aaaaaaa #bb", 0, 10, false).0, 8);
    assert_eq!(cut_piece("aaaaaa;-bbbb", 0, 10, false).0, 7);
    // Outside double quotes first: after the space before the quote, not inside the string,
    // though the cuts inside it come later and before a word.
    assert_eq!(cut_piece("aaaaaaa; \"b c d\"x", 0, 16, false), (9, false));
    // The quotes are followed from the state given, and the state at the cut is returned.
    assert_eq!(cut_piece("bb cc\" dd ee", 0, 10, true), (10, false));
    assert_eq!(cut_piece("bb cc\" dd ee", 0, 10, false), (10, true));
    // An escaped quote does not close the string.
    assert!(cut_piece("a\\\" b c d e", 0, 10, true).1);
    // No such place in the second half: the character count.
    assert_eq!(cut_piece("a bbbbbbbbbbbbbb", 0, 10, false).0, 10);
    // The rest fits.
    assert_eq!(cut_piece("short", 0, 10, false).0, 5);
    assert_eq!(cut_piece("short", 2, 3, false).0, 5);
    // Nonsense in: past the end, inside a character, a zero size.
    assert_eq!(cut_piece("short", 9, 3, false).0, 5);
    assert_eq!(cut_piece("\u{e9}t\u{e9}", 1, 1, false).0, 5);
    assert_eq!(cut_piece("abcdef", 0, 0, false).0, 2);
    // Every piece of every text: on a char boundary, moving on, at most `max` characters, and
    // more than half of `max` but for the last.
    let texts = [
        repeated("\u{130}stanbul'da \u{e7}ok g\u{fc}zel ", 3_000),
        repeated("\u{65e5}\u{672c}\u{8a9e}\u{1f600}", 3_000),
        repeated("a;b,c)d}e]f -g #h ", 3_000),
        repeated("\"q \\\" r\", s ", 3_000),
        repeated("x", 3_000),
    ];
    for text in &texts {
        for max in [2, 3, 7, 64, 1_000] {
            let mut start = 0;
            let mut pieces = 0;
            let mut quoted = false;
            while start < text.len() {
                let (end, quoted_at_end) = cut_piece(text, start, max, quoted);
                quoted = quoted_at_end;
                assert!(end > start && text.is_char_boundary(end), "{max} {start}");
                let chars = text[start..end].chars().count();
                assert!(chars <= max, "{max}: {chars}");
                if end < text.len() {
                    assert!(chars > max / 2, "{max}: {chars}");
                }
                start = end;
                pieces += 1;
            }
            assert!(pieces <= 2 * text.chars().count() / max + 1);
        }
    }
}

/// `lines` lines of Rust, every third (1, 4, 7, ...) over the limit at 20,000 characters.
fn mixed_rust(lines: usize) -> Text {
    Text(
        (0..lines)
            .map(|i| {
                if i % 3 == 1 {
                    format!("let v{i} = {};", repeated("foo(1, \"s\") + ", 20_000))
                } else {
                    format!("let x{i} = \"{i}\"; // {i}")
                }
            })
            .collect(),
    )
}

fn long_highlighter(dark: bool, text: &Text) -> LineHighlighter {
    let bytes = text.0.iter().map(|l| l.len() + 1).sum();
    LineHighlighter::new(rust(), dark, text.len_lines(), bytes).long_lines(LONG_LINE_CHARS)
}

#[test]
fn a_deadline_too_short_for_a_long_line_still_finishes_when_the_call_is_repeated() {
    // As mdedit's worker does: the same lines asked for again after each `None`. Each call runs
    // at least one line before it looks at the deadline, and the next call goes on from there.
    let text = mixed_rust(40);
    let fresh = all_spans(rust(), LONG_LINE_CHARS, &text);
    for (range, behind) in [(0..40, false), (20..35, true)] {
        let mut h = long_highlighter(false, &text);
        if behind {
            // The frontier past the range: the calls start from a checkpoint.
            while h.advance(&text, far()) {}
        }
        let mut calls = 0;
        let got = loop {
            calls += 1;
            assert!(calls <= range.end + 1, "{range:?}: no progress");
            if let Some(got) = h.spans(&text, range.clone(), Instant::now()) {
                break got;
            }
        };
        assert!(calls > 1);
        assert_eq!(got[..], fresh[range.clone()], "{range:?}");
        // Nothing was made twice.
        assert_eq!(h.long_runs, range.filter(|i| i % 3 == 1).count());
    }
}

/// Asks for `range` with a deadline already passed until it is answered.
fn spans_by_retries(h: &mut LineHighlighter, text: &Text, range: Range<usize>) -> Vec<Vec<Span>> {
    for _ in 0..=range.end {
        if let Some(got) = h.spans(text, range.clone(), Instant::now()) {
            return got;
        }
    }
    panic!("{range:?}: no progress");
}

#[test]
fn the_work_of_a_stopped_call_is_used_only_for_the_same_lines_of_the_same_text() {
    let text = mixed_rust(40);
    let fresh = all_spans(rust(), LONG_LINE_CHARS, &text);
    // A call for other lines, starting elsewhere, does not take it up.
    let mut h = long_highlighter(false, &text);
    for _ in 0..3 {
        assert!(h.spans(&text, 0..10, Instant::now()).is_none());
    }
    assert_eq!(h.spans(&text, 3..8, far()).unwrap()[..], fresh[3..8]);
    // Nor a call after an edit: line 0 changes, and a stale line 0 would be handed out.
    let mut h = long_highlighter(false, &text);
    for _ in 0..3 {
        assert!(h.spans(&text, 0..10, Instant::now()).is_none());
    }
    let mut edited = Text(text.0.clone());
    edited.0[0] = "/* now a comment".into();
    h.invalidate_from(0, 40, 0);
    let after = h.spans(&edited, 0..10, far()).unwrap();
    assert_eq!(after, all_spans(rust(), LONG_LINE_CHARS, &edited)[0..10]);
    assert_ne!(after[0], fresh[0]);
}

#[test]
fn a_resumed_call_leaves_the_frontier_checkpoints_and_state_right() {
    let text = mixed_rust(40);
    let fresh = all_spans(rust(), LONG_LINE_CHARS, &text);
    // From the frontier: the state it leaves at line 20 is the one the next call starts from.
    let mut h = long_highlighter(false, &text);
    assert_eq!(spans_by_retries(&mut h, &text, 0..20)[..], fresh[0..20]);
    assert_eq!(h.frontier(), 20);
    assert_eq!(h.checkpoint_count(), 2);
    assert_eq!(h.spans(&text, 20..40, far()).unwrap()[..], fresh[20..40]);
    assert!(h.done());
    assert_eq!(h.checkpoint_count(), 3);
    assert_eq!(h.spans(&text, 33..37, far()).unwrap()[..], fresh[33..37]);
    // With `advance` run to the end between the stopped call and its retries.
    let mut h = long_highlighter(false, &text);
    assert!(h.spans(&text, 0..20, Instant::now()).is_none());
    while h.advance(&text, far()) {}
    assert_eq!(spans_by_retries(&mut h, &text, 0..20)[..], fresh[0..20]);
    assert!(h.done());
    assert_eq!(h.checkpoint_count(), 3);
    assert_eq!(h.spans(&text, 17..40, far()).unwrap()[..], fresh[17..40]);
}

#[test]
fn long_lines_are_made_once_until_an_edit_or_the_theme_changes_them() {
    let mut text = mixed_rust(40);
    let mut h = long_highlighter(false, &text);
    let all = h.spans(&text, 0..40, far()).unwrap();
    let long = (0..40).filter(|i| i % 3 == 1).count();
    assert_eq!(h.long_runs, long);
    // Other ranges over the same lines take them as they were made.
    assert_eq!(h.spans(&text, 5..30, far()).unwrap()[..], all[5..30]);
    assert_eq!(h.spans(&text, 1..2, far()).unwrap()[..], all[1..2]);
    assert_eq!(h.long_runs, long);
    assert_eq!(h.recent, [Some(1..2), Some(5..30)]);
    // An edit of line 22, a long line: the long lines from 22 on are made again, from the new
    // text; those before it are kept.
    text.0[22] = format!("let changed = {};", repeated("\"t\" + 2 + ", 20_000));
    h.invalidate_from(22, 40, 0);
    let edited = h.spans(&text, 0..40, far()).unwrap();
    assert_eq!(edited, all_spans(rust(), LONG_LINE_CHARS, &text));
    assert_ne!(edited[22], all[22]);
    assert_eq!(h.long_runs, long + (22..40).filter(|i| i % 3 == 1).count());
    // The theme: every long line is made again, in the dark theme's colours.
    let before = h.long_runs;
    h.set_dark(true);
    let dark = h.spans(&text, 0..40, far()).unwrap();
    let mut fresh = long_highlighter(true, &text);
    assert_eq!(dark, fresh.spans(&text, 0..40, far()).unwrap());
    assert_eq!(h.long_runs, before + long);
}

#[test]
fn the_kept_long_lines_are_cut_back_outside_the_lines_asked_for() {
    let mut h = LineHighlighter::new(rust(), false, 100, 10).long_lines(LONG_LINE_CHARS);
    let span = Span {
        start: 0,
        end: 1,
        color: [0; 3],
    };
    let big = LONG_LINE_CACHE_SPANS / 3 + 1;
    let keep = |h: &mut LineHighlighter, line: usize| {
        h.long_spans.insert(line, vec![span; big]);
        h.long_spans_count += big;
    };
    for line in [0, 5, 10, 15] {
        keep(&mut h, line);
    }
    h.recent = [Some(5..6), None];
    h.trim_long_spans();
    // Farthest first: 15, ten lines away; then 0 and 10, five away each, the earlier first.
    assert_eq!(
        h.long_spans.keys().copied().collect::<Vec<_>>(),
        vec![5, 10]
    );
    assert_eq!(h.long_spans_count, 2 * big);
    // The lines of the last two ranges are kept even over the bound: a view and a minimap
    // asked for in turn.
    for line in [20, 21] {
        keep(&mut h, line);
    }
    h.recent = [Some(20..22), Some(0..11)];
    h.trim_long_spans();
    assert_eq!(h.long_spans.len(), 4);
    keep(&mut h, 60);
    h.trim_long_spans();
    assert_eq!(
        h.long_spans.keys().copied().collect::<Vec<_>>(),
        vec![5, 10, 20, 21]
    );
    assert_eq!(h.long_spans_count, 4 * big);
}

#[test]
fn long_lines_is_off_by_default_and_a_plain_file_stays_plain() {
    let h = LineHighlighter::new(rust(), false, 1, 10);
    assert_eq!(h.long_line_chars(), 0);
    assert_eq!(
        h.long_lines(LONG_LINE_CHARS).long_line_chars(),
        LONG_LINE_CHARS
    );
    let line = repeated("let x = 1; ", 2_000);
    let text = Text(vec![line]);
    let mut h = LineHighlighter::new(rust(), false, 1, Limits::CODE.max_file_bytes + 1)
        .long_lines(LONG_LINE_CHARS);
    assert!(h.is_plain());
    assert_eq!(h.spans(&text, 0..1, far()).unwrap(), vec![Vec::new()]);
}

/// The cost of long lines under the opt-in, to read by eye: `cargo test --release -p
/// mdshared-highlight long_line_timing -- --ignored --nocapture`. Each length is timed three
/// times and the best kept; the cost per character should stay about flat as the line grows
/// (linear), and lines past `LONG_LINE_CHARS` cost what `LONG_LINE_CHARS` does.
#[test]
#[ignore]
fn long_line_timing() {
    let js = Language::by_token("js").unwrap();
    let kinds = [
        ("Markdown, dense inline markup", markdown(), "", DENSE),
        ("Markdown, backticks left open", markdown(), "", "`a "),
        ("Markdown, only [", markdown(), "", "["),
        ("Markdown, only *", markdown(), "", "*"),
        ("Markdown, only <", markdown(), "", "<"),
        ("Markdown, only backticks", markdown(), "", "`"),
        (
            "Markdown, prose",
            markdown(),
            "",
            "plain prose words with no markup ",
        ),
        (
            "Rust statements",
            rust(),
            "",
            "let x = foo(1, \"s\") + bar::<u8>(2); ",
        ),
        (
            "Rust, a string left open",
            rust(),
            "let s = \"",
            "words in a string ",
        ),
        (
            "minified JavaScript",
            js,
            "",
            "function(a,b){return a+b*2;}var q=\"s\";",
        ),
    ];
    // Warm up: syntect compiles each grammar's regular expressions on first use.
    for (_, language, _, unit) in kinds {
        all_spans(
            language,
            LONG_LINE_CHARS,
            &Text(vec![repeated(unit, 2_000)]),
        );
    }
    for (name, language, prefix, unit) in kinds {
        let mut first = None;
        for chars in [5_000, 20_000, 50_000, 100_000, 250_000] {
            let line = format!("{prefix}{}", repeated(unit, chars - prefix.len()));
            let text = Text(vec![line]);
            let mut best = Duration::MAX;
            for _ in 0..3 {
                let start = Instant::now();
                let spans = all_spans(language, LONG_LINE_CHARS, &text);
                best = best.min(start.elapsed());
                assert!(!spans[0].is_empty());
            }
            let per = best.as_secs_f64() * 1e6 / chars.min(LONG_LINE_CHARS) as f64;
            let base = *first.get_or_insert(per);
            eprintln!(
                "{name}, {chars} chars: {:.1} ms, {per:.2} us a coloured char ({:.2}x the 5,000's)",
                best.as_secs_f64() * 1e3,
                per / base
            );
        }
    }
}

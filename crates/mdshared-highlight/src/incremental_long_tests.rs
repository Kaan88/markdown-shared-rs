//! Lines over the language's limit under [`LineHighlighter::long_lines`], and [`piece_end`].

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
fn piece_end_cuts_before_a_word_on_char_boundaries_and_always_moves_on() {
    // A cut after a space and before a letter wins over a later cut after a space, which is
    // before '#' here.
    assert_eq!(piece_end("aaaa bbbb cccc #ddd", 0, 15), 10);
    // Not before '#', '-', '>' or a digit, which would start a block: after a space or `;`.
    assert_eq!(piece_end("aaaaaaa #bb", 0, 10), 8);
    assert_eq!(piece_end("aaaaaa;-bbbb", 0, 10), 7);
    // No such place in the second half: the character count.
    assert_eq!(piece_end("a bbbbbbbbbbbbbb", 0, 10), 10);
    // The rest fits.
    assert_eq!(piece_end("short", 0, 10), 5);
    assert_eq!(piece_end("short", 2, 3), 5);
    // Nonsense in: past the end, inside a character, a zero size.
    assert_eq!(piece_end("short", 9, 3), 5);
    assert_eq!(piece_end("\u{e9}t\u{e9}", 1, 1), 5);
    assert_eq!(piece_end("abcdef", 0, 0), 2);
    // Every piece of every text: on a char boundary, moving on, at most `max` characters, and
    // more than half of `max` but for the last.
    let texts = [
        repeated("\u{130}stanbul'da \u{e7}ok g\u{fc}zel ", 3_000),
        repeated("\u{65e5}\u{672c}\u{8a9e}\u{1f600}", 3_000),
        repeated("a;b,c)d}e]f -g #h ", 3_000),
        repeated("x", 3_000),
    ];
    for text in &texts {
        for max in [2, 3, 7, 64, 1_000] {
            let mut start = 0;
            let mut pieces = 0;
            while start < text.len() {
                let end = piece_end(text, start, max);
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

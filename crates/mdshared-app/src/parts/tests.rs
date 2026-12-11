use super::*;
use crate::runs::esc;
use std::{fmt::Write as _, hint::black_box, time::Instant};

#[path = "new_tests.rs"]
mod new_notes;
#[path = "review_tests.rs"]
mod review;

fn note(text: &str) -> Note<'_> {
    Note {
        name: "note.md",
        text,
        headings: &[],
    }
}

fn headed<'a>(text: &'a str, headings: &'a [Heading]) -> Note<'a> {
    Note {
        headings,
        ..note(text)
    }
}

fn head(line: usize, level: u8) -> Heading {
    Heading {
        line: line - 1,
        level,
    }
}

fn entry(from: usize, to: usize, note: usize, extra: &str) -> String {
    format!(r#"{{"from":{from},"to":{to},"note":{note},"confidence":0.9{extra}}}"#)
}

fn new_heading(words: &str) -> String {
    format!(r#","heading":"{}""#, esc(words))
}

fn answer(entries: &[String]) -> String {
    format!(r#"{{"parts":[{}]}}"#, entries.join(","))
}

fn plan(source: Note<'_>, notes: &[Note<'_>], entries: &[String]) -> Plan {
    parse(answer(entries).as_bytes(), source, notes).expect("readable fixture")
}

fn text(plan: &Plan, i: usize) -> String {
    plan.compose_note(i).unwrap().unwrap().text
}

fn receipt(plan: &Plan, i: usize) -> PlacedParts {
    plan.compose_note(i).unwrap().unwrap().placed
}

#[test]
fn the_request_sends_numbered_source_lines_and_only_destination_openings_and_headings() {
    let title = format!("## {}FULL", "a".repeat(220));
    let dest = format!(
        "{title}\n{}NOT SENT\nhidden continuation\n\nsecond opening",
        "ş".repeat(40)
    );
    let req = request(
        "by dish",
        Note {
            name: r"D:\private\inbox.md",
            ..note("\u{feff}  whole\n \t\n  third\n")
        },
        &[Note {
            name: "/other/private/sauces.md",
            ..headed(&dest, &[head(1, 2)])
        }],
    )
    .unwrap();
    assert_eq!(
        req,
        Request {
            prompt: format!(
                "<instruction>by dish</instruction>\n<source name=\"inbox.md\" lines=\"3\">\n\
                         1   whole\n3   third\n</source>\n<note number=\"0\" name=\"sauces.md\" lines=\"5\">\n\
                         1 {title}\n2 {}\n5 second opening\n</note>\n",
                "ş".repeat(40)
            ),
            headings_only: false,
            omitted_notes: 0,
        }
    );
    assert!(SYSTEM.contains("\"heading\""));
    assert!(SYSTEM.contains("Do not return any note text"));
}

#[test]
fn a_large_group_drops_every_paragraph_start_or_refuses_with_both_byte_counts() {
    let paragraphs = "a destination paragraph\n\n".repeat(4_000);
    let first = format!("# Quick\n\n{paragraphs}");
    let second = format!("# Slow\n\n{paragraphs}");
    let heads = [head(1, 1)];
    let notes = [
        headed(&first, &heads),
        headed(&second, &heads),
        note("unique headingless paragraph"),
    ];
    let req = request("by dish", note("full source"), &notes).unwrap();
    assert!(req.headings_only);
    assert!(req.prompt.contains("1 full source\n</source>"));
    assert!(req.prompt.contains("1 # Quick"));
    assert!(req.prompt.contains("1 # Slow"));
    assert!(!req.prompt.contains("paragraph"));
    assert!(req.prompt.contains("number=\"2\""));

    let full = "s".repeat(answer::OUTLINE_MAX);
    let error = request("by dish", note(&full), &notes).unwrap_err();
    assert_eq!(error.limit, 200_000);
    assert_eq!(
        error.needed,
        req.prompt.len() - "full source".len() + full.len()
    );
    let too_many = vec![note(""); MAX_NOTES + 1];
    let req = request("", note("one"), &too_many).unwrap();
    assert_eq!(req.omitted_notes, 1);
    assert!(req.prompt.contains("number=\"199\""));
    assert!(!req.prompt.contains("number=\"200\""));
    let p = plan(note("one"), &too_many, &[entry(1, 1, 200, "")]);
    assert_eq!(p.parts()[0].checks, [Check::UnknownNote]);
}

#[test]
fn only_the_first_balanced_object_counts_and_read_faults_are_distinct() {
    let p = |a: &str| parse(a.as_bytes(), note("one"), &[note("")]);
    assert_eq!(p("No object {").unwrap_err(), Fault::NoObject);
    assert_eq!(
        p(r#"before {not JSON} {"parts":[]}"#).unwrap_err(),
        Fault::NotJson
    );
    assert_eq!(
        p(r#"{"version":2,"parts":[]}"#).unwrap_err(),
        Fault::Version
    );
    assert_eq!(
        p(r#"{"version":null,"parts":[]}"#).unwrap_err(),
        Fault::Version
    );
    assert_eq!(p(r#"{"parts":{}}"#).unwrap_err(), Fault::NoParts);
    assert_eq!(p("{}").unwrap_err(), Fault::NoParts);
    assert_eq!(
        p(r#"```json
             {"version":1,"parts":[{"from":1,"to":1,"note":0,"why":"a } and \"{", "confidence":1}]}
             ``` {bad}"#)
        .unwrap()
        .parts()[0]
            .why,
        "a } and \"{"
    );
    assert!(p(r#"{"parts":[]}"#).unwrap().parts().is_empty());
    assert_eq!(
        p(&format!(
            r#"{{"parts":{}0{}}}"#,
            "[".repeat(40),
            "]".repeat(40)
        ))
        .unwrap_err(),
        Fault::NotJson
    );
    assert_eq!(parse(&[0xff], note(""), &[]).unwrap_err(), Fault::NotJson);
    for fault in [
        Fault::NoObject,
        Fault::NotJson,
        Fault::Version,
        Fault::NoParts,
    ] {
        assert!(
            retry_prompt("question", fault)
                .unwrap()
                .contains(fault.text())
        );
    }
    let limit = answer::OUTLINE_MAX;
    let suffix = retry_prompt("", Fault::NoParts).unwrap();
    assert_eq!(
        retry_prompt(&"x".repeat(limit), Fault::NoParts),
        Err(TooLong {
            needed: limit + suffix.len(),
            limit
        }),
    );
}

#[test]
fn the_part_cap_counts_excess_and_rejects_instead_of_repairing_invalid_numbers() {
    let mut entries = vec![
        r#"{"from":0,"to":1,"note":0}"#.into(),
        r#"{"from":1,"to":4,"note":0}"#.into(),
        r#"{"from":3,"to":1,"note":0}"#.into(),
        r#"{"from":1.25,"to":2,"note":0}"#.into(),
        r#"{"from":1,"to":1e300,"note":0}"#.into(),
        r#"{"from":"1","to":2,"note":0}"#.into(),
        r#"{"from":1,"note":0}"#.into(),
        "false".into(),
        entry(3, 3, 0, ""),
    ];
    entries.resize(MAX_PARTS, "null".into());
    entries.push(entry(1, 1, 0, ""));
    let p = plan(note("first\n\nthird"), &[note("")], &entries);
    assert_eq!(
        p.counts(),
        Counts {
            asked: 201,
            over: 1,
            invalid_range: 199,
            ..Counts::default()
        }
    );
    assert_eq!(p.parts()[0].answer_index, 8);
    assert_eq!(text(&p, 0), "third");
}

#[test]
fn the_shared_range_checker_snaps_both_ends_and_resolves_overlap_in_source_order() {
    let doc = Text::new("```\ncode\n```\n\na | b\n--- | ---\nx | y\n\npara\nline\nlast\n\nloose");
    let r = |a, b| (Some(a), Some(b));
    let checked = answer::check_ranges(
        &doc,
        &[],
        &[
            r(9.0, 13.0),
            r(1.0, 2.0),
            r(2.0, 6.0),
            r(10.0, 11.0),
            r(4.0, 4.0),
            r(f64::NAN, 1.0),
            r(1.0, f64::INFINITY),
        ],
    );
    use answer::RangeCheck::{Empty, Invalid, Kept};
    assert_eq!(
        checked,
        [
            Kept {
                range: 8..13,
                start_fix: None,
                end_fix: None,
                overlapped: false,
                trimmed: false
            },
            Kept {
                range: 0..3,
                start_fix: None,
                end_fix: Some(Fix::CodeBlock),
                overlapped: false,
                trimmed: false
            },
            Kept {
                range: 4..7,
                start_fix: Some(Fix::CodeBlock),
                end_fix: Some(Fix::Table),
                overlapped: false,
                trimmed: true
            },
            Empty,
            Empty,
            Invalid,
            Invalid,
        ]
    );
    let doc = Text::new("first\n\nsecond\nline\nlast\n\nthird\n\nfourth");
    let checked = answer::check_ranges(&doc, &[], &[r(4.0, 7.0), r(1.0, 4.0), r(2.0, 2.0)]);
    assert_eq!(
        checked,
        [
            Kept {
                range: 6..7,
                start_fix: Some(Fix::Paragraph),
                end_fix: None,
                overlapped: true,
                trimmed: true
            },
            Kept {
                range: 0..5,
                start_fix: None,
                end_fix: Some(Fix::Paragraph),
                overlapped: false,
                trimmed: false
            },
            Empty,
        ]
    );
    let table = Text::new("a|b\n-|-\nx|y\n\nlast");
    assert!(matches!(
        answer::check_ranges(&table, &[], &[r(2.0, 5.0)]).first(),
        Some(Kept { range, start_fix: Some(Fix::Table), .. }) if *range == (4..5)
    ));
}

#[test]
fn bad_destinations_stay_and_bad_under_and_low_confidence_start_unticked() {
    let mut p = plan(
        note("a\n\nb\n\nc\n\nd\n\ne\n\nf"),
        &[headed("# Main\nhas text", &[head(1, 1)])],
        &[
            entry(1, 1, 4, ""),
            r#"{"from":3,"to":3,"note":0.1}"#.into(),
            entry(5, 5, 0, r#","under":2"#),
            r#"{"from":7,"to":7,"note":0,"confidence":0.59999}"#.into(),
            r#"{"from":9,"to":9,"note":0}"#.into(),
            format!(
                r#"{{"from":11,"to":11,"note":0,"confidence":0.6,"why":"a\n\t\u2029{}"}}"#,
                "b".repeat(210)
            ),
        ],
    );
    assert_eq!(
        p.parts().iter().map(|p| p.ticked).collect::<Vec<_>>(),
        [false, false, false, false, false, true]
    );
    assert_eq!(p.parts()[0].checks, [Check::UnknownNote]);
    assert_eq!(p.parts()[1].checks, [Check::UnknownNote]);
    assert_eq!(p.parts()[2].checks, [Check::InvalidUnder(Some(2.0))]);
    assert_eq!(p.parts()[3].checks, [Check::NotSure]);
    assert_eq!(p.parts()[4].checks, [Check::NotSure]);
    assert_eq!(p.parts()[5].why, format!("a {}", "b".repeat(198)));
    assert!(!p.set_part_ticked(0, true));
    assert!(!p.set_part_ticked(usize::MAX, false));
    assert!(p.set_part_ticked(2, true));
    assert_eq!(p.stays(), [0..4, 5..10]);
    assert_eq!(text(&p, 0), "# Main\nhas text\n\nc\n\nf");
}

#[test]
fn an_open_fence_blocks_its_section_and_the_note_end_but_not_a_closed_section() {
    let heads = [head(1, 2), head(4, 2), head(7, 2)];
    let n = headed(
        "## First\nbody\n\n## Last\n````rust\n```\n## Not a heading\n ",
        &heads,
    );
    let mut p = plan(
        note("a\n\nb\n\nc\n\nd"),
        &[n],
        &[
            entry(1, 1, 0, r#","under":1"#),
            entry(3, 3, 0, r#","under":4,"heading":"A subsection""#),
            entry(5, 5, 0, r#","under":7"#),
            entry(7, 7, 0, ""),
        ],
    );
    assert_eq!(p.parts()[0].checks, []);
    assert!(p.parts()[1].checks.contains(&Check::OpenFence));
    assert!(
        p.parts()[2]
            .checks
            .contains(&Check::InvalidUnder(Some(7.0)))
    );
    assert!(p.parts()[2].checks.contains(&Check::OpenFence));
    assert!(p.parts()[3].checks.contains(&Check::OpenFence));
    assert!(!p.set_part_ticked(1, true));
    assert_eq!(
        text(&p, 0),
        "## First\nbody\n\na\n\n## Last\n````rust\n```\n## Not a heading\n "
    );
    let p = plan(
        note("```\nnot closed"),
        &[note("settled")],
        &[entry(1, 2, 0, "")],
    );
    assert_eq!(p.parts()[0].checks, [Check::OpenSourceFence]);
    assert_eq!(p.compose_note(0).unwrap(), None);
}

/// "```ls -la``` lists files." is a paragraph with a code span (CommonMark 4.5: no backtick
/// after an opening run of backticks), not a fence left open to the end of the note.
#[test]
fn a_code_span_of_three_backticks_at_the_start_of_a_line_opens_no_fence() {
    let p = plan(
        note("```ls -la``` lists files.\nmore"),
        &[note("settled")],
        &[entry(1, 2, 0, "")],
    );
    assert_eq!(p.parts()[0].checks, []);
    assert!(p.compose_note(0).unwrap().is_some());
    let p = plan(
        note("part"),
        &[note("```ls -la``` lists files.\nsettled")],
        &[entry(1, 1, 0, "")],
    );
    assert_eq!(p.parts()[0].checks, []);
}

#[test]
fn an_invalid_parent_cannot_silently_redirect_a_heading_proposal() {
    let mut p = plan(
        note("part"),
        &[headed("## Old\nbody\n\n## Last", &[head(1, 2), head(4, 2)])],
        &[entry(1, 1, 0, r#","under":2,"heading":"Old""#)],
    );
    assert_eq!(
        p.parts()[0].checks,
        [
            Check::InvalidUnder(Some(2.0)),
            Check::NoHeading(HeadingFault::InvalidParent),
        ]
    );
    assert!(p.headings().next().is_none());
    assert!(!p.parts()[0].ticked);
    assert!(p.set_part_ticked(0, true));
    assert_eq!(text(&p, 0), "## Old\nbody\n\n## Last\n\npart");
}

#[test]
fn check_outcomes_keep_their_answer_entry_even_when_ranges_are_reordered_or_dropped() {
    let p = plan(
        note("a\n\nb\n\nc"),
        &[note("old")],
        &[entry(3, 5, 0, ""), entry(2, 2, 0, ""), entry(1, 3, 17, "")],
    );
    assert_eq!(p.counts().empty_range, 1);
    assert_eq!(p.parts()[0].answer_index, 2);
    assert_eq!(p.parts()[0].range, 0..3);
    assert_eq!(p.parts()[0].checks, [Check::UnknownNote]);
    assert_eq!(p.parts()[1].answer_index, 0);
    assert_eq!(p.parts()[1].range, 4..5);
    assert_eq!(p.parts()[1].checks, [Check::Overlap, Check::Trimmed]);
    assert_eq!(
        p.compose_source(true, &[receipt(&p, 0)])
            .unwrap()
            .as_deref(),
        Some("a\n\nb")
    );
}

#[test]
fn sections_end_after_their_last_nonblank_and_parts_at_one_place_keep_source_order() {
    let p = plan(
        note("first\n\nsecond\n\nthird\n\nlast"),
        &[
            headed(
                "# Title\n\n## Old\nbody\n\n### Child\nchild text\n\n## Next\nNext text",
                &[head(1, 1), head(3, 2), head(6, 3), head(9, 2)],
            ),
            note("plain"),
        ],
        &[
            entry(5, 5, 0, r#","under":3"#),
            entry(3, 3, 1, ""),
            entry(1, 1, 0, r#","under":3"#),
            entry(7, 7, 0, ""),
        ],
    );
    assert_eq!(
        text(&p, 0),
        "# Title\n\n## Old\nbody\n\n### Child\nchild text\n\nfirst\n\nthird\n\n## Next\nNext text\n\nlast"
    );
    assert_eq!(text(&p, 1), "plain\n\nsecond");
}

#[test]
fn an_exact_duplicate_is_not_written_again_but_a_changed_word_is() {
    let dest = "another\nsame line   \r\nline two\t\r\n";
    let p = plan(
        note("same line\nline two\n\nsame line\nline three"),
        &[note(dest)],
        &[
            entry(1, 2, 0, &new_heading("Unused heading")),
            entry(4, 5, 0, ""),
        ],
    );
    assert_eq!(p.parts()[0].checks, [Check::AlreadyThere]);
    assert!(p.parts()[0].ticked);
    assert!(!p.parts()[1].checks.contains(&Check::AlreadyThere));
    let edit = p.compose_note(0).unwrap().unwrap();
    assert!(edit.heading_lines.is_empty());
    assert_eq!(
        edit.text,
        "another\nsame line   \r\nline two\t\r\n\nsame line\nline three\n"
    );
    let p = plan(note("same line"), &[note(dest)], &[entry(1, 1, 0, "")]);
    assert_eq!(text(&p, 0), dest);
    assert_eq!(
        p.compose_source(true, &[receipt(&p, 0)])
            .unwrap()
            .as_deref(),
        Some("")
    );

    let p = plan(
        note("a\nb"),
        &[note("a\nother\nb"), note("x\na\na\nb")],
        &[entry(1, 2, 0, "")],
    );
    assert!(!p.parts()[0].duplicate());
    let p = plan(
        note("a\na\nb"),
        &[note("a\na\na\nb")],
        &[entry(1, 3, 0, "")],
    );
    assert!(p.parts()[0].duplicate());
}

#[test]
fn only_successful_ticked_parts_leave_and_crlf_bom_and_a_missing_last_break_survive() {
    let source = "\u{feff}A\r\n \r\n\r\npart one \t\r\n\r\n \r\nmiddle\r\n\r\npart two";
    let mut p = plan(
        note(source),
        &[note("\u{feff}Before\r\nlast"), note("Other\n")],
        &[entry(4, 4, 0, ""), entry(9, 9, 1, "")],
    );
    assert_eq!(text(&p, 0), "\u{feff}Before\r\nlast\r\n\r\npart one \t");
    assert_eq!(text(&p, 1), "Other\n\npart two\n");
    let first = receipt(&p, 0);
    let both = [first.clone(), receipt(&p, 1)];
    assert_eq!(p.compose_source(false, &both).unwrap(), None);
    assert_eq!(p.compose_source(true, &[]).unwrap(), None);
    assert_eq!(
        p.compose_source(true, &[first.clone(), first.clone()])
            .unwrap()
            .as_deref(),
        Some("\u{feff}A\r\n \r\nmiddle\r\n\r\npart two")
    );
    assert_eq!(
        p.compose_source(true, &both).unwrap().as_deref(),
        Some("\u{feff}A\r\n \r\nmiddle")
    );
    assert!(p.set_part_ticked(0, false));
    assert_eq!(p.compose_note(0).unwrap(), None);
    assert_eq!(
        p.compose_source(true, &[first]).unwrap().as_deref(),
        Some("\u{feff}A\r\n \r\nmiddle\r\n\r\npart two")
    );
    assert_eq!(p.compose_note(2), Err(ProofError::UnknownNote));
    assert_eq!(p.prove_note(2, ""), Err(ProofError::UnknownNote));
}

#[test]
fn inserted_breaks_do_not_merge_with_a_bare_carriage_return_of_the_original() {
    let p = plan(note("part"), &[note("one\nlast\r")], &[entry(1, 1, 0, "")]);
    assert_eq!(text(&p, 0), "one\nlast\r\r\npart\r\n");
    let p = plan(note("part"), &[note("one\rlast\n")], &[entry(1, 1, 0, "")]);
    assert_eq!(text(&p, 0), "one\rlast\n\r\npart\r\n");
    let p = plan(
        note("part\nsecond"),
        &[note("one\rlast\r")],
        &[entry(1, 2, 0, "")],
    );
    assert_eq!(text(&p, 0), "one\rlast\r\rpart\rsecond\r");
}

#[test]
fn changed_original_source_heading_and_structural_bytes_each_fail_the_proof() {
    let mut p = plan(
        note("your unmodified words"),
        &[note("its original text\n")],
        &[entry(1, 1, 0, &new_heading("New heading"))],
    );
    let orig = text(&p, 0);
    assert_eq!(p.prove_note(0, &orig), Ok(()));
    for (from, to) in [
        ("its original", "Its original"),
        ("your unmodified", "Your unmodified"),
        ("## New heading", "# New heading"),
        ("## New heading", "## new heading"),
        ("\n\n", "\n "),
    ] {
        assert_eq!(
            p.prove_note(0, &orig.replacen(from, to, 1)),
            Err(ProofError::DifferentText),
            "{from}"
        );
    }
    assert_eq!(
        p.prove_note(0, &format!("{orig}x")),
        Err(ProofError::DifferentText)
    );
    let placed = [receipt(&p, 0)];
    assert_eq!(p.prove_source(&placed, ""), Ok(()));
    assert_eq!(p.prove_source(&placed, "x"), Err(ProofError::DifferentText));
    assert_eq!(
        p.prove_source(&[], "your unmodified wordS"),
        Err(ProofError::DifferentText)
    );
    assert!(p.set_heading_ticked(0, false));
    assert_eq!(p.prove_note(0, &orig), Err(ProofError::DifferentText));
    assert_eq!(text(&p, 0), "its original text\n\nyour unmodified words\n");
}

#[test]
fn heading_words_are_one_plain_short_line_at_character_boundaries() {
    let third = "界".repeat(500);
    let ascii = "x".repeat(500);
    let boundary = format!("{}界M", "\u{200b}".repeat(170));
    for (from, expected) in [
        ("## x ##", "x".to_owned()),
        ("# # x # #", "x".to_owned()),
        (
            "  one\n\ttwo\u{2028}three\u{2029}four\u{200b}!\u{202e}\u{2066}  ",
            "one two three four!".to_owned(),
        ),
        (&ascii, "x".repeat(80)),
        (&third, "界".repeat(80)),
        (&format!("{}#and more", "x".repeat(79)), "x".repeat(79)),
        ("42", "42".to_owned()),
    ] {
        assert_eq!(heading::clean(from), Ok(expected.clone()), "{from}");
        assert_eq!(heading::clean(&expected), Ok(expected));
    }
    assert_eq!(heading::clean(&boundary), Err(HeadingFault::NoWords));
    assert_eq!(
        heading::clean(&format!("{}a", " ".repeat(512))),
        Err(HeadingFault::NoWords)
    );
}

#[test]
fn non_string_empty_mark_only_and_address_names_fall_back_without_a_heading() {
    for (raw, why) in [
        ("12", HeadingFault::NotString),
        ("[]", HeadingFault::NotString),
        ("{}", HeadingFault::NotString),
        ("null", HeadingFault::NotString),
        (r#""""#, HeadingFault::NoWords),
        (r#""  `!*# ""#, HeadingFault::NoWords),
        (r#""go https://a""#, HeadingFault::Address),
        (r#""WWW.example.org""#, HeadingFault::Address),
        (r#""hi @ there""#, HeadingFault::Address),
    ] {
        let p = plan(
            note("your line"),
            &[note("old")],
            &[entry(1, 1, 0, &format!(r#","heading":{raw}"#))],
        );
        assert_eq!(p.parts()[0].checks, [Check::NoHeading(why)], "{raw}");
        assert!(p.headings().next().is_none());
        assert_eq!(text(&p, 0), "old\n\nyour line");
    }
}

#[test]
fn the_preview_marks_only_the_escaped_new_heading_line() {
    let p = plan(
        headed("# Part\nbody", &[head(1, 1)]),
        &[headed(
            "# Title\n\n### Old\nbody\n",
            &[head(1, 1), head(3, 3)],
        )],
        &[entry(
            1,
            2,
            0,
            &new_heading("[x](y) ![x](y) <b> *x* `x` $x$ _x_ | ~ C# & \\"),
        )],
    );
    let title = r"### \[x\](y) \!\[x\](y) &lt;b> \*x\* \`x\` \$x\$ \_x\_ \| \~ C\# &amp; \\";
    assert_eq!(p.headings().next().unwrap().1.line(), title);
    let edit = p.compose_note(0).unwrap().unwrap();
    assert_eq!(edit.heading_lines, [6]);
    assert_eq!(
        edit.text,
        format!("# Title\n\n### Old\nbody\n\n{title}\n\n# Part\nbody\n")
    );
}

#[test]
fn levels_follow_subsections_titles_skips_and_setext_instead_of_the_answer_or_a_fixed_level() {
    for (dest, levels, under, expected) in [
        (
            "## P\n\n#### A\n\n### B",
            vec![head(1, 2), head(3, 4), head(5, 3)],
            Some(1),
            Some(3),
        ),
        ("## P\nbody", vec![head(1, 2)], Some(1), Some(3)),
        ("###### P\nbody", vec![head(1, 6)], Some(1), None),
        ("###### P\nbody", vec![head(1, 6)], None, None),
        (
            "# Title\n\n### Section",
            vec![head(1, 1), head(3, 3)],
            None,
            Some(3),
        ),
        ("# Title\nbody", vec![head(1, 1)], None, Some(2)),
        (
            "### One\n\n### Two",
            vec![head(1, 3), head(3, 3)],
            None,
            Some(3),
        ),
        ("plain", vec![], None, Some(2)),
        (
            "## Parent\n\n##### Skipped",
            vec![head(1, 2), head(3, 5)],
            Some(1),
            Some(5),
        ),
        (
            "Title\n=====\n\nSection\n-----\n\nBody",
            vec![head(1, 1), head(4, 2)],
            None,
            Some(2),
        ),
        (
            "Title\n=====\n\nSection\n-----\n\nBody",
            vec![head(1, 1), head(4, 2)],
            Some(4),
            Some(3),
        ),
        (
            "Intro\n\n# Not an opening title",
            vec![head(3, 1)],
            None,
            Some(1),
        ),
    ] {
        let mut extra = new_heading("Idea");
        if let Some(under) = under {
            write!(&mut extra, r#","under":{under}"#).unwrap();
        }
        extra.push_str(r#","level":1"#);
        let p = plan(
            note("content"),
            &[headed(dest, &levels)],
            &[entry(1, 1, 0, &extra)],
        );
        assert_eq!(
            p.headings().next().map(|(_, h)| h.level),
            expected,
            "{dest:?} {under:?}"
        );
        if expected.is_none() {
            assert_eq!(
                p.parts()[0].checks,
                [Check::NoHeading(HeadingFault::TooDeep)]
            );
        }
        if under == Some(4) && dest.starts_with("Title\n") {
            assert!(text(&p, 0).ends_with("Body\n\n### Idea\n\ncontent"));
        }
    }
}

#[test]
fn a_same_heading_matches_english_and_turkish_plurals_and_prefers_the_named_section() {
    let heads = [
        head(1, 2),
        head(3, 1),
        head(5, 3),
        head(7, 3),
        head(9, 3),
        head(11, 3),
    ];
    let n = headed(
        "## Sauces\n\n# Parent\n\n### Sauces\n\n### Tarifler!\n\n### Işıklar\n\n### Boxes",
        &heads,
    );
    for (words, parent, expected) in [
        ("Sauces!", "", Some(1)),
        ("sauce", "", Some(1)),
        ("SAUCES", r#","under":3"#, Some(5)),
        ("tarif", "", Some(7)),
        ("İŞİK", "", Some(9)),
        ("box", "", Some(11)),
        ("Sauce pans", "", None),
    ] {
        let p = plan(
            note("some content"),
            &[n],
            &[entry(1, 1, 0, &(new_heading(words) + parent))],
        );
        assert_eq!(p.parts()[0].under, expected, "{words}");
        assert_eq!(p.headings().count(), usize::from(expected.is_none()));
        if let Some(expected) = expected {
            assert!(
                matches!(p.parts()[0].checks.as_slice(), [Check::ExistingHeading { line, proposed, .. }] if *line == expected && proposed == words)
            );
        }
    }
}

#[test]
fn a_shared_new_heading_is_written_once_per_parent_after_its_plain_parts() {
    let heads = [head(1, 2), head(4, 2)];
    let n = headed("## One\nbody\n\n## Two\nbody", &heads);
    let mut p = plan(
        note("first\n\nsecond\n\nthird\n\nfourth\n\nlast"),
        &[n],
        &[
            entry(1, 1, 0, r#","under":1,"heading":"Quick dinners!""#),
            entry(3, 3, 0, r#","under":1,"heading":"quick dinner""#),
            entry(5, 5, 0, r#","under":4,"heading":"Quick dinner""#),
            entry(7, 7, 0, r#","under":1"#),
            entry(9, 9, 0, ""),
        ],
    );
    assert_eq!(p.headings().count(), 2);
    assert_eq!(
        text(&p, 0),
        "## One\nbody\n\nfourth\n\n### Quick dinners\\!\n\nfirst\n\nsecond\n\n## Two\nbody\n\nlast\n\n### Quick dinner\n\nthird"
    );
    assert!(p.set_heading_ticked(0, false));
    assert!(p.parts()[0].ticked && p.parts()[1].ticked);
    assert!(text(&p, 0).starts_with("## One\nbody\n\nfirst\n\nsecond\n\nfourth\n\n## Two"));
    assert!(p.set_heading_ticked(0, true));
    p.set_part_ticked(0, false);
    p.set_part_ticked(1, false);
    assert!(!text(&p, 0).contains("dinners"));
    assert!(!p.set_heading_ticked(99, true));
}

#[test]
fn only_the_first_fifty_distinct_new_headings_are_kept_and_others_keep_their_parts() {
    let mut source = String::new();
    let mut entries = Vec::new();
    for i in 0..52 {
        writeln!(source, "part {i}\n").unwrap();
        let name = format!("Topic {}", i.min(50));
        entries.push(entry(2 * i + 1, 2 * i + 1, 0, &new_heading(&name)));
    }
    let p = plan(note(&source), &[note("")], &entries);
    assert_eq!(p.counts().over_headings, 1);
    assert_eq!(p.headings().count(), 50);
    for part in &p.parts()[50..] {
        assert!(part.ticked);
        assert_eq!(part.checks, [Check::NoHeading(HeadingFault::Limit)]);
    }
    let t = text(&p, 0);
    assert!(t.starts_with("part 50\n\npart 51\n\n## Topic 0"));
    assert!(!t.contains("## Topic 50"));
}

#[test]
fn rename_cleans_and_merges_or_routes_to_an_existing_heading_without_changing_part_ticks() {
    let mut p = plan(
        note("first\n\nsecond"),
        &[headed("## Old\n\n## Other", &[head(1, 2), head(3, 2)])],
        &[
            entry(1, 1, 0, &new_heading("First topic")),
            entry(3, 3, 0, &new_heading("Second topic")),
        ],
    );
    assert_eq!(
        p.rename_heading(99, "thing"),
        Err(HeadingFault::UnknownHeading)
    );
    assert_eq!(
        p.rename_heading(0, "www.example.org"),
        Err(HeadingFault::Address)
    );
    assert_eq!(p.headings().next().unwrap().1.words, "First topic");
    assert_eq!(p.rename_heading(0, "## Clean\n topic ##"), Ok(Some(0)));
    assert!(p.set_heading_ticked(0, false));
    assert_eq!(p.rename_heading(1, "clean topics"), Ok(Some(0)));
    assert_eq!(p.headings().count(), 1);
    assert!(!p.set_heading_ticked(1, true));
    let new = p.headings().next().unwrap().1;
    assert_eq!(new.words, "Clean topic");
    assert!(!new.ticked);
    assert_eq!(p.rename_heading(0, "OLD!"), Ok(None));
    assert!(p.headings().next().is_none());
    assert!(
        p.parts()
            .iter()
            .all(|p| p.ticked && p.under == Some(1) && p.heading.is_none())
    );
    assert_eq!(text(&p, 0), "## Old\n\nfirst\n\nsecond\n\n## Other");
}

fn step(seed: &mut u64) -> u32 {
    *seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    (*seed >> 32) as u32
}

#[test]
fn four_hundred_random_answers_and_byte_strings_do_not_panic_or_make_multiline_headings() {
    let mut seed = 0x89ab_cdef;
    let atoms = [
        "null", "1e300", "0", "1", "2", "-3", "3.5", "{}", "[]", "\"1\"", "true",
    ];
    let mut composed = 0;
    let mut renamed = 0;
    let mut ticked_heading = 0;
    for i in 0..400 {
        let mut sample = String::from("word ");
        let len = step(&mut seed) % 700;
        for _ in 0..len {
            let n = step(&mut seed);
            let c = match n % 5 {
                0 => '\u{2028}',
                1 => '\u{202e}',
                2 => '\n',
                _ => char::from_u32(n % 0x110000).unwrap_or('!'),
            };
            sample.push(c);
        }
        let source = format!(
            "first {i}\n\nsecond {i}\n\nthird {i}\n\n{}",
            random_file_tail(&mut seed, &sample)
        );
        let a = format!(
            "## Event handler {i}\n\n### Expenses {i}\n\n{}",
            random_file_tail(&mut seed, &sample)
        );
        let b = format!("## Budget {i}\n\n{}", random_file_tail(&mut seed, &sample));
        let a_heads = [head(1, 2), head(3, 3)];
        let b_heads = [head(1, 2)];
        let source = note(&source);
        let notes = [headed(&a, &a_heads), headed(&b, &b_heads)];
        let target = format!("Event handlers {i}");
        let mut rows = vec![
            entry(1, 1, 0, &new_heading(&target)),
            entry(
                3,
                3,
                0,
                &(new_heading(&format!("Expense {i}")) + r#","under":1"#),
            ),
            entry(
                5,
                5,
                1,
                &new_heading(&format!("subject {}", heading::one_line(&sample, 65))),
            ),
        ];
        for _ in 0..step(&mut seed) % 40 {
            let mut atom = || atoms[step(&mut seed) as usize % atoms.len()];
            rows.push(format!(
                r#"{{"from":{},"to":{},"note":{},"under":{},"confidence":{},"why":"{}"}}"#,
                atom(),
                atom(),
                atom(),
                atom(),
                atom(),
                esc(&sample),
            ));
        }
        let mut json = answer(&rows).into_bytes();
        if i % 5 == 0 {
            json.truncate(step(&mut seed) as usize % json.len());
        }
        if let Ok(mut p) = parse(&json, source, &notes) {
            assert!(p.parts().iter().any(|part| {
                part.answer_index == 0
                    && part
                        .checks
                        .iter()
                        .any(|c| matches!(c, Check::ExistingHeading { line: 1, .. }))
            }));
            assert!(p.parts().iter().any(|part| {
                part.answer_index == 1
                    && part
                        .checks
                        .iter()
                        .any(|c| matches!(c, Check::ExistingHeading { line: 3, .. }))
            }));
            for (_, heading) in p.headings() {
                assert_eq!(heading::clean(&heading.words), Ok(heading.words.clone()));
                assert!(
                    !heading
                        .line()
                        .contains(['\n', '\r', '\u{2028}', '\u{2029}'])
                );
            }
            for _ in 0..10 {
                let id = step(&mut seed) as usize % (p.parts().len() + 1);
                let ticked = step(&mut seed).is_multiple_of(2);
                let expected = p.parts().get(id).is_some_and(|p| !ticked || p.can_tick());
                assert_eq!(p.set_part_ticked(id, ticked), expected);
                let rows: Vec<_> = p.headings().map(|(id, _)| id).collect();
                let row = rows
                    .get(step(&mut seed) as usize % (rows.len() + 1))
                    .copied()
                    .unwrap_or(usize::MAX);
                if step(&mut seed).is_multiple_of(2) {
                    if p.set_heading_ticked(row, ticked) {
                        ticked_heading += 1;
                    }
                } else {
                    let name = if step(&mut seed).is_multiple_of(2) {
                        &target
                    } else {
                        &sample
                    };
                    if p.rename_heading(row, name).is_ok() {
                        renamed += 1;
                    }
                }
            }
            let mut written = Vec::new();
            for n in 0..2 {
                if let Some(edit) = p.compose_note(n).unwrap() {
                    p.prove_note(n, &edit.text).unwrap();
                    composed += 1;
                    if step(&mut seed).is_multiple_of(2) {
                        written.push(edit.placed);
                    }
                }
            }
            let before = p.compose_source(true, &written).unwrap();
            let _ = p.set_part_ticked(0, step(&mut seed).is_multiple_of(2));
            assert_eq!(p.compose_source(true, &written).unwrap(), before);
            if let Some(text) = before {
                p.prove_source(&written, &text).unwrap();
            }
        }
        let bytes: Vec<_> = (0..len).map(|_| step(&mut seed) as u8).collect();
        let _ = parse(&bytes, source, &notes);
        // Also reach the JSON reader with random valid UTF-8 (some raw bytes are not UTF-8).
        let junk = format!("{{{}}}", String::from_utf8_lossy(&bytes));
        let _ = parse(junk.as_bytes(), source, &notes);
    }
    assert!(
        composed >= 100 && renamed >= 50 && ticked_heading >= 50,
        "{composed} {renamed} {ticked_heading}"
    );
}

fn random_file_tail(seed: &mut u64, sample: &str) -> String {
    let lines = [
        "",
        " ",
        "```rust",
        "```",
        "~~~",
        "<!-- hidden",
        "-->",
        "<PRE>",
        "</pre>",
        "normal words",
        "---",
        "a|b",
        "--|--",
    ];
    let mut text = String::new();
    for _ in 0..(step(seed) % 12) {
        let n = step(seed) as usize % (lines.len() + 1);
        text.push_str(lines.get(n).copied().unwrap_or(sample));
        text.push_str(match step(seed) % 3 {
            1 => "\r\n",
            2 => "\r",
            _ => "\n",
        });
    }
    text
}

#[test]
#[ignore = "release measurement: run alone with --ignored --nocapture"]
fn measure_two_hundred_parts_and_fifty_headings_on_a_two_hundred_kilobyte_source() {
    let mut source = String::new();
    let mut rows = Vec::new();
    for i in 0..200 {
        let prefix = format!("source line {i:03}: ");
        writeln!(source, "{prefix}{}\n", "x".repeat(998 - prefix.len())).unwrap();
        rows.push(entry(
            2 * i + 1,
            2 * i + 1,
            i % 5,
            &new_heading(&format!("Topic {}", i % 50)),
        ));
    }
    assert_eq!(source.len(), 200_000);
    let dest = format!(
        "# Title\n\n## Existing\n\n{}",
        "An existing paragraph of text.\n\n".repeat(120)
    );
    let heads = [head(1, 1), head(3, 2)];
    let notes = [headed(&dest, &heads); 5];
    let response = answer(&rows);
    let mut checks = Vec::new();
    let mut compose = Vec::new();
    for trial in 0..110 {
        let start = Instant::now();
        let p = parse(black_box(response.as_bytes()), note(&source), &notes).unwrap();
        let checked = Instant::now();
        let placed: Vec<_> = (0..notes.len())
            .map(|i| black_box(p.compose_note(i).unwrap().unwrap()).placed)
            .collect();
        black_box(p.compose_source(true, &placed).unwrap().unwrap());
        let done = Instant::now();
        assert_eq!(p.parts().len(), 200);
        assert_eq!(p.headings().count(), 50);
        if trial >= 10 {
            checks.push(checked - start);
            compose.push(done - checked);
        }
    }
    checks.sort_unstable();
    compose.sort_unstable();
    println!(
        "checks median {:?}, p95 {:?}; composer + proof median {:?}, p95 {:?}",
        checks[50], checks[94], compose[50], compose[94]
    );
}

/// A tight list is one item per block, not one paragraph: a range on some of its items keeps
/// to them, and a range ending inside an item's continuation lines or deeper items moves to the
/// item's edge. The split's checker still takes the whole run as one paragraph.
#[test]
fn a_tight_list_is_filed_item_by_item() {
    let source = "# dump

intro line
- one
- two
  more of two
  - inner
- three
1. four
2) five
";
    let entries = [
        entry(4, 4, 1, ""),
        entry(5, 6, 2, ""),
        entry(8, 8, 1, ""),
        entry(9, 10, 2, ""),
    ];
    let p = plan(note(source), &[note("# a"), note("# b")], &entries);
    let ranges: Vec<_> = p.parts().iter().map(|part| part.range.clone()).collect();
    assert_eq!(ranges, [3..4, 4..7, 7..8, 8..10]);
    assert_eq!(p.counts().empty_range, 0);

    let doc = Text::new(source);
    let whole = answer::check_ranges(&doc, &[], &[(Some(3.0), Some(9.0))]);
    assert!(
        matches!(&whole[..], [answer::RangeCheck::Kept { range, .. }] if *range == (2..10)),
        "the split keeps its paragraph rule: {whole:?}"
    );
}

/// The marker rule: bullets and ordered markers with a space or nothing after them, not a
/// thematic break, not a dash that starts a word.
#[test]
fn list_item_columns() {
    use answer::list_item_column as col;
    assert_eq!(col("- a"), Some(0));
    assert_eq!(col("  * a"), Some(2));
    assert_eq!(col("	+ a"), Some(4));
    assert_eq!(col("12. a"), Some(0));
    assert_eq!(col("3) a"), Some(0));
    assert_eq!(col("-"), Some(0));
    assert_eq!(col("* * *"), None);
    assert_eq!(col("- - -"), None);
    assert_eq!(col("---"), None);
    assert_eq!(col("-a"), None);
    assert_eq!(col("1234567890. a"), None);
    assert_eq!(col("text"), None);
}

/// A list item that would start a new list must be able to interrupt a paragraph: an ordered one
/// numbered other than 1, or one with no text, is a continuation line, as CommonMark reads it.
/// Another bullet, or an ordered item numbered 1, still starts a block.
#[test]
fn an_item_that_cannot_interrupt_a_paragraph_stays_in_it() {
    let doc = Text::new(
        "born in
1984. He left

- a
1984. lazy
- b
1. c
2) d
-
",
    );
    let r = |a: f64, b: f64| (Some(a), Some(b));
    let ranges: Vec<_> = answer::check_ranges_with_opaque(
        &doc,
        &[],
        &[r(1.0, 1.0), r(4.0, 4.0), r(6.0, 6.0), r(7.0, 8.0)],
        &[],
        true,
    )
    .into_iter()
    .map(|check| match check {
        answer::RangeCheck::Kept { range, .. } => range,
        other => panic!("every range is kept: {other:?}"),
    })
    .collect();
    assert_eq!(ranges, [0..2, 3..5, 5..6, 6..9]);
}

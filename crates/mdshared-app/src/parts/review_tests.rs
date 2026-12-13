use super::*;

#[test]
fn selecting_only_the_opening_of_a_closed_comment_is_refused() {
    let p = plan(
        note("Keep\n\n<!-- private\n\nnote\n-->\n\nTail"),
        &[headed(
            "## A\ntext\n\n## B\nmore",
            &[head(1, 2), head(4, 2)],
        )],
        &[entry(3, 3, 0, r#","under":1"#)],
    );
    assert_eq!(p.counts().split_html_range, 1);
    assert!(p.parts().is_empty());
    assert_eq!(p.compose_note(0).unwrap(), None);
}

#[test]
fn selecting_the_end_of_a_closed_comment_cannot_leave_its_opener_in_the_source() {
    let p = plan(
        note("Keep\n\n<!-- private\n\nnote\n-->\n\nTail"),
        &[headed(
            "## A\ntext\n\n## B\nmore",
            &[head(1, 2), head(4, 2)],
        )],
        &[entry(5, 6, 0, r#","under":1"#)],
    );
    assert_eq!(p.counts().split_html_range, 1);
    assert!(p.parts().is_empty());
    assert_eq!(p.compose_source(true, &[]).unwrap(), None);
}

#[test]
fn an_unclosed_comment_blocks_its_destination_section_and_the_note_end() {
    let mut p = plan(
        note("one\n\ntwo\n\nthree\n\nfour"),
        &[headed(
            "## A\ntext\n\n## B\n<!-- private\n\n## Hidden",
            &[head(1, 2), head(4, 2), head(7, 2)],
        )],
        &[
            entry(1, 1, 0, r#","under":1"#),
            entry(3, 3, 0, r#","under":4"#),
            entry(5, 5, 0, ""),
            entry(7, 7, 0, r#","under":7"#),
        ],
    );
    assert!(p.parts()[0].ticked);
    assert_eq!(p.parts()[1].checks, [Check::OpenHtml]);
    assert_eq!(p.parts()[2].checks, [Check::OpenHtml]);
    assert_eq!(
        p.parts()[3].checks,
        [Check::InvalidUnder(Some(7.0)), Check::OpenHtml]
    );
    assert!(!p.set_part_ticked(1, true));
    assert_eq!(
        text(&p, 0),
        "## A\ntext\n\none\n\n## B\n<!-- private\n\n## Hidden"
    );
}

#[test]
fn each_raw_html_kind_runs_to_its_marker_and_can_only_move_whole() {
    let mut failures = Vec::new();
    for (open, end) in [
        ("<!-- comment", "-->"),
        ("  <PRE class=x>", "</pre>"),
        ("<script", "</script>"),
        ("<Style>", "</style>"),
        ("<textarea>", "</textarea>"),
        ("<?instruction", "?>"),
        ("<!DOCTYPE", ">"),
        ("<![CDATA[", "]]>"),
    ] {
        let src = format!("{open}\n\n```\n{end}\n\nNext");
        let partial = plan(note(&src), &[note("")], &[entry(1, 1, 0, "")]);
        let whole = plan(
            note(&src),
            &[note("")],
            &[entry(1, 4, 0, ""), entry(6, 6, 0, "")],
        );
        let expected = format!("{open}\n\n```\n{end}\n\nNext");
        let actual = whole.compose_note(0).ok().flatten().map(|e| e.text);
        if partial.counts().split_html_range != 1 || actual.as_deref() != Some(expected.as_str()) {
            failures.push((open, actual));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn moving_a_whole_but_unclosed_raw_html_block_is_blocked() {
    let mut p = plan(
        note("<!-- open\n\nstuff"),
        &[note("Safe")],
        &[entry(1, 3, 0, "")],
    );
    assert_eq!(p.parts()[0].checks, [Check::OpenSourceHtml]);
    assert!(!p.set_part_ticked(0, true));
    assert_eq!(p.compose_note(0).unwrap(), None);
}

#[test]
fn an_uppercase_end_tag_does_not_close_the_toolkit_parsers_raw_block() {
    let p = plan(
        note("part"),
        &[note("<PRE>\nraw\n</PRE>\n")],
        &[entry(1, 1, 0, "")],
    );
    assert_eq!(p.parts()[0].checks, [Check::OpenHtml]);
    assert_eq!(p.compose_note(0).unwrap(), None);
}

#[test]
fn same_heading_matches_candidate_sets_without_collapsing_unrelated_words() {
    let mut failures = Vec::new();
    for (a, b, matches) in [
        ("Event handler", "Event handlers", true),
        ("Dollar", "Dollars", true),
        ("Controller", "Controllers", true),
        ("Handler", "Hands", false),
        ("Expense", "Expenses", true),
        ("Course", "Courses", true),
        ("Case", "Cases", true),
        ("Glass", "Glasses", true),
        ("Sauce pans", "Sauces", false),
        ("Sauces!", "sauce", true),
        ("sauce", "SAUCES", true),
        ("Sauces!", "SAUCES", true),
        ("Tarifler", "Tarif", true),
        ("Işıklar", "İŞİK", true),
        ("ı", "İ", true),
        ("party", "parties", true),
        ("ax", "axes", false),
        ("Quick-dinner", "Quick dinners", true),
    ] {
        for (existing, proposed) in [(a, b), (b, a)] {
            let dest = format!("## {existing}\nold");
            let p = plan(
                note("new"),
                &[headed(&dest, &[head(1, 2)])],
                &[entry(1, 1, 0, &new_heading(proposed))],
            );
            if (p.parts()[0].under == Some(1)) != matches {
                failures.push((existing, proposed, matches));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn groups_with_the_same_byte_offset_keep_the_deepest_section_first() {
    for (dest, heads) in [
        (
            "# Parent\n\n## Child\nbody\n\n# Next",
            vec![head(1, 1), head(3, 2), head(6, 1)],
        ),
        ("# Title\n\n## Last\nbody", vec![head(1, 1), head(3, 2)]),
    ] {
        let outer = if dest.contains("Next") {
            r#","under":1,"heading":"Outer addition""#
        } else {
            r#","heading":"Outer addition""#
        };
        let p = plan(
            note("outer part\n\ninner part"),
            &[headed(dest, &heads)],
            &[
                entry(1, 1, 0, outer),
                entry(3, 3, 0, r#","under":3,"heading":"Inner addition""#),
            ],
        );
        let t = text(&p, 0);
        assert!(
            t.contains("\n### Inner addition\n\ninner part\n\n## Outer addition\n\nouter part"),
            "{t}"
        );
    }
}

#[test]
fn parse_reports_both_fence_and_table_snaps_on_a_part() {
    let p = plan(
        note("```\nkeep\n```\n\nleft|right\n---|---\na|b"),
        &[note("")],
        &[entry(2, 6, 0, "")],
    );
    assert_eq!(p.parts()[0].range, 4..7);
    assert_eq!(
        p.parts()[0].checks,
        [
            Check::Snapped {
                start: Some(Fix::CodeBlock),
                end: Some(Fix::Table)
            },
            Check::Trimmed,
        ]
    );
}

#[test]
fn a_confidence_number_above_one_does_not_tick_the_part() {
    let p = plan(
        note("part"),
        &[note("old")],
        &[r#"{"from":1,"to":1,"note":0,"confidence":2}"#.into()],
    );
    assert_eq!(p.parts()[0].confidence, None);
    assert_eq!(p.parts()[0].checks, [Check::NotSure]);
    assert!(!p.parts()[0].ticked);
}

#[test]
fn an_unclosed_source_fence_that_is_already_there_needs_no_insertion() {
    let dest = "```\nnot closed\n```\n";
    let p = plan(
        note("```\nnot closed"),
        &[note(dest)],
        &[entry(1, 2, 0, "")],
    );
    assert_eq!(p.parts()[0].checks, [Check::AlreadyThere]);
    assert!(p.parts()[0].ticked);
    let edit = p.compose_note(0).unwrap().unwrap();
    assert_eq!(edit.text, dest);
    assert_eq!(edit.placed.parts(), [0]);
    assert_eq!(
        p.compose_source(true, &[edit.placed]).unwrap().as_deref(),
        Some("")
    );
}

#[test]
fn renaming_can_route_into_a_fence_blocked_section_and_untick_the_part() {
    let mut p = plan(
        note("part"),
        &[headed(
            "## Safe\nbody\n\n## Blocked\n```\ninside",
            &[head(1, 2), head(4, 2)],
        )],
        &[entry(1, 1, 0, r#","under":1,"heading":"Other location""#)],
    );
    assert!(p.parts()[0].ticked);
    assert_eq!(p.rename_heading(0, "Blocked"), Ok(None));
    assert_eq!(p.parts()[0].under, Some(4));
    assert!(p.parts()[0].checks.contains(&Check::OpenFence));
    assert!(!p.parts()[0].ticked);
    assert_eq!(p.compose_note(0).unwrap(), None);
}

#[test]
fn a_level_six_parent_keeps_the_plain_part_in_its_section() {
    let p = plan(
        note("part"),
        &[headed(
            "###### Parent\nbody\n\n## Proposed\nother",
            &[head(1, 6), head(4, 2)],
        )],
        &[entry(1, 1, 0, r#","under":1,"heading":"Proposed""#)],
    );
    assert_eq!(
        p.parts()[0].checks,
        [Check::NoHeading(HeadingFault::TooDeep)]
    );
    assert_eq!(p.parts()[0].under, Some(1));
    assert_eq!(
        text(&p, 0),
        "###### Parent\nbody\n\npart\n\n## Proposed\nother"
    );
}

#[test]
fn null_under_is_identical_to_an_omitted_under_even_with_a_heading_proposal() {
    let extra = new_heading("Topic");
    let omitted = plan(note("part"), &[note("old")], &[entry(1, 1, 0, &extra)]);
    let explicit = plan(
        note("part"),
        &[note("old")],
        &[entry(1, 1, 0, &(extra + r#","under":null"#))],
    );
    assert_eq!(explicit.parts(), omitted.parts());
    assert_eq!(text(&explicit, 0), text(&omitted, 0));
}

#[test]
fn inserting_at_the_trimmed_end_keeps_the_original_suffix_byte_for_byte() {
    for (prefix, inserted, suffix) in [
        ("Plain\n", "\npart\n", "\n\n"),
        ("\u{feff}Plain\r\n", "\r\npart\r\n", " \t\r\n\t"),
    ] {
        let old = format!("{prefix}{suffix}");
        let p = plan(note("part"), &[note(&old)], &[entry(1, 1, 0, "")]);
        assert_eq!(
            p.prove_note(0, &format!("{prefix}{inserted}")),
            Err(ProofError::DifferentText)
        );
        let out = text(&p, 0);
        assert_eq!(out, format!("{prefix}{inserted}{suffix}"));
        assert_eq!(out.replacen(inserted, "", 1), old);
        assert_eq!(p.prove_note(0, &out), Ok(()));
        assert_eq!(
            p.prove_note(
                0,
                out.strip_suffix('\n')
                    .or_else(|| out.strip_suffix('\t'))
                    .unwrap()
            ),
            Err(ProofError::DifferentText)
        );
    }
}

#[test]
fn removing_the_last_part_keeps_one_final_break_and_no_trailing_blank_line() {
    for (source, expected) in [
        ("rest\n\npart\n", "rest\n"),
        ("rest\r\n \r\npart\r\n\r\n", "rest\r\n"),
    ] {
        let p = plan(note(source), &[note("old")], &[entry(3, 3, 0, "")]);
        let written = [receipt(&p, 0)];
        assert_eq!(
            p.compose_source(true, &written).unwrap().as_deref(),
            Some(expected)
        );
        assert_eq!(p.prove_source(&written, expected), Ok(()));
        assert_eq!(
            p.prove_source(&written, "changed"),
            Err(ProofError::DifferentText)
        );
    }
}

#[test]
fn unclosed_html_in_a_list_blocks_that_section_but_not_the_next() {
    for (dest, second) in [
        ("## A\n- <!-- todo\n\n## B", 4),
        ("## A\n1. Item\n   <textarea>\n\n## B", 5),
    ] {
        let heads = [head(1, 2), head(second, 2)];
        let mut p = plan(
            note("  indented text\n\nnext text"),
            &[headed(dest, &heads)],
            &[
                entry(1, 1, 0, r#","under":1"#),
                entry(3, 3, 0, &format!(r#","under":{second}"#)),
            ],
        );
        assert_eq!(p.parts()[0].checks, [Check::OpenHtml], "{dest}");
        assert!(!p.parts()[0].ticked);
        assert!(!p.set_part_ticked(0, true));
        assert_eq!(text(&p, 0), format!("{dest}\n\nnext text"));
    }
}

#[test]
fn unclosed_list_fences_block_the_placement_but_not_the_next_section() {
    for (dest, second) in [
        ("## A\n- ```\n  code\n\n## B\nmore", 5),
        ("## A\n- ```\n  code\n## B\nmore", 4),
    ] {
        let heads = [head(1, 2), head(second, 2)];
        let mut p = plan(
            note("  indented text\n\nnext text"),
            &[headed(dest, &heads)],
            &[
                entry(1, 1, 0, r#","under":1"#),
                entry(3, 3, 0, &format!(r#","under":{second}"#)),
            ],
        );
        assert_eq!(p.parts()[0].checks, [Check::OpenFence], "{dest}");
        assert!(!p.parts()[0].ticked);
        assert!(!p.set_part_ticked(0, true));
        let edit = p.compose_note(0).unwrap().unwrap();
        assert_eq!(edit.text, format!("{dest}\n\nnext text"));
        assert_eq!(edit.placed.parts(), [1]);
        assert_eq!(
            p.compose_source(true, &[edit.placed]).unwrap().as_deref(),
            Some("  indented text")
        );
    }

    let dest = "## A\n- ```\n  code\n  ```\n\n## B\nmore";
    let p = plan(
        note("  indented text"),
        &[headed(dest, &[head(1, 2), head(6, 2)])],
        &[entry(1, 1, 0, r#","under":1"#)],
    );
    assert!(p.parts()[0].checks.is_empty());
    assert_eq!(
        text(&p, 0),
        "## A\n- ```\n  code\n  ```\n\n  indented text\n\n## B\nmore"
    );
}

#[test]
fn thematic_breaks_do_not_turn_indented_code_into_raw_blocks_in_lists() {
    for (rule, code) in [
        ("* * *", "    <!-- code"),
        ("- - -", "    <!-- code"),
        ("- * * *", "      <!-- code"),
    ] {
        let dest = format!("## A\n{rule}\n{code}\n\n## B");
        let p = plan(
            note("file me"),
            &[headed(&dest, &[head(1, 2), head(5, 2)])],
            &[entry(1, 1, 0, r#","under":1"#)],
        );
        assert!(p.parts()[0].checks.is_empty(), "{dest}");
        assert_eq!(
            text(&p, 0),
            format!("## A\n{rule}\n{code}\n\nfile me\n\n## B")
        );
    }
}

#[test]
fn an_unclosed_raw_block_in_a_quote_blocks_the_boundary_until_it_has_a_closer() {
    for (dest, blocked) in [
        ("## A\n> <?todo\n\n## B", true),
        ("## A\n> <?todo ?>\n\n## B", false),
    ] {
        let p = plan(
            note("> more text"),
            &[headed(dest, &[head(1, 2), head(4, 2)])],
            &[entry(1, 1, 0, r#","under":1"#)],
        );
        assert_eq!(p.parts()[0].checks.contains(&Check::OpenHtml), blocked);
        assert_eq!(p.parts()[0].ticked, !blocked);
        assert_eq!(p.compose_note(0).unwrap().is_none(), blocked);
    }
}

#[test]
fn a_closed_comment_or_raw_html_block_does_not_prove_a_copy_of_its_contents() {
    for old in ["<!-- old\nmy line\n-->", "<pre>\nmy line\n</pre>"] {
        let p = plan(note("my line"), &[note(old)], &[entry(1, 1, 0, "")]);
        assert!(!p.parts()[0].checks.contains(&Check::AlreadyThere), "{old}");
        assert_eq!(text(&p, 0), format!("{old}\n\nmy line"));
    }
}

#[test]
fn a_fenced_copy_does_not_prove_that_the_part_is_already_there() {
    for old in ["```text\nmy line\n```", "- ```text\n  my line\n  ```"] {
        // The part in the second fixture includes the same literal leading spaces.
        let source = if old.starts_with('-') {
            "  my line"
        } else {
            "my line"
        };
        let p = plan(note(source), &[note(old)], &[entry(1, 1, 0, "")]);
        assert!(!p.parts()[0].checks.contains(&Check::AlreadyThere), "{old}");
        assert_eq!(text(&p, 0), format!("{old}\n\n{source}"));
    }
}

#[test]
fn searching_past_a_hidden_match_still_finds_a_visible_copy() {
    let old = "<!-- old\nfirst\nsecond\n-->\n\nfirst\nsecond";
    let p = plan(note("first\nsecond"), &[note(old)], &[entry(1, 2, 0, "")]);
    assert_eq!(p.parts()[0].checks, [Check::AlreadyThere]);
    assert_eq!(text(&p, 0), old);
}

#[test]
fn exact_duplicate_proof_ignores_line_endings_and_reports_only_a_visible_exact_match() {
    let source = note("first  \r\nsecond\t\r\n");
    let answer = br#"{"parts":[{"from":1,"to":2,"note":0,"confidence":1}]}"#;
    let near = "<!-- old\nfirst  \nsecond\t\n-->\n\nfirst\nsecond";
    let notes = [note(near)];
    let legacy = parse(answer, source, &notes).unwrap();
    assert_eq!(legacy.parts()[0].checks, [Check::AlreadyThere]);
    let exact = parse_exact(answer, source, &notes).unwrap();
    assert!(!exact.parts()[0].checks.contains(&Check::AlreadyThere));
    assert!(text(&exact, 0).ends_with("first  \nsecond\t"));
    let old = format!("{near}\n\nfirst  \nsecond\t");
    let mut exact =
        parse_new_exact(answer, source, &[note(&old), note(near)], &[] as &[&str]).unwrap();
    assert_eq!(exact.parts()[0].exact_duplicate_lines(), Some(8..10));
    assert_eq!(text(&exact, 0), old);
    exact.put_part(0, Target::Note(1)).unwrap();
    assert_eq!(exact.parts()[0].exact_duplicate_lines(), None);
    assert!(!exact.parts()[0].checks.contains(&Check::AlreadyThere));
}

#[test]
fn a_part_ticked_after_the_destination_was_written_cannot_leave_the_source() {
    let mut p = plan(
        note("file this\n\nkeep this"),
        &[note("old")],
        &[
            entry(1, 1, 0, ""),
            r#"{"from":3,"to":3,"note":0,"confidence":0}"#.into(),
        ],
    );
    let edit = p.compose_note(0).unwrap().unwrap();
    assert_eq!(edit.text, "old\n\nfile this");
    assert_eq!(edit.placed.note(), 0);
    assert_eq!(edit.placed.parts(), [0]);
    assert!(p.set_part_ticked(1, true));
    let written = [edit.placed];
    assert_eq!(
        p.compose_source(true, &written).unwrap().as_deref(),
        Some("\nkeep this")
    );
    assert_eq!(p.prove_source(&written, ""), Err(ProofError::DifferentText));
    assert!(p.set_part_ticked(0, false));
    assert_eq!(
        p.compose_source(true, &written).unwrap().as_deref(),
        Some("\nkeep this")
    );
}

#[test]
fn receipts_from_another_plan_or_conflicting_edits_of_one_note_are_rejected() {
    let build = || {
        plan(
            note("first\n\nsecond"),
            &[note("old")],
            &[entry(1, 1, 0, ""), entry(3, 3, 0, "")],
        )
    };
    let mut p = build();
    let other = build();
    assert_eq!(
        p.compose_source(true, &[receipt(&other, 0)]),
        Err(ProofError::InvalidReceipt)
    );
    let first = receipt(&p, 0);
    assert!(p.set_part_ticked(1, false));
    let second = receipt(&p, 0);
    assert_eq!(
        p.compose_source(true, &[first, second]),
        Err(ProofError::InvalidReceipt)
    );
}

#[test]
fn source_front_matter_is_refused_even_when_the_range_also_contains_body_lines() {
    let p = plan(
        headed(
            "\u{feff}---\r\n# fake\r\nauthor: xyz\r\n...\r\n# Real\r\nbody",
            &[head(2, 1), head(5, 1)],
        ),
        &[note("old")],
        &[entry(1, 4, 0, ""), entry(4, 6, 0, ""), entry(5, 6, 0, "")],
    );
    assert_eq!(p.counts().front_matter_range, 2);
    assert_eq!(p.parts()[0].range, 4..6);
    assert_eq!(
        p.compose_source(true, &[receipt(&p, 0)])
            .unwrap()
            .as_deref(),
        Some("\u{feff}---\r\n# fake\r\nauthor: xyz\r\n...")
    );
}

#[test]
fn a_title_right_after_front_matter_gives_the_new_heading_its_section_level() {
    let p = plan(
        note("part"),
        &[headed(
            "---\n# fake\nauthor: xyz\n---\n# Title\nbody",
            &[head(2, 1), head(5, 1)],
        )],
        &[entry(1, 1, 0, &new_heading("Subject"))],
    );
    assert_eq!(p.headings().next().unwrap().1.level, 2);
    assert_eq!(
        text(&p, 0),
        "---\n# fake\nauthor: xyz\n---\n# Title\nbody\n\n## Subject\n\npart"
    );
}

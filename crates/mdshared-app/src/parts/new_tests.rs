//! New notes ([`parse_new`]): checks 1 to 8 of the plan, the review's ticks and renames, the
//! source's removal, and hostile answers.

use super::*;

const DUMP: &str = "# Wiki dump\n\n- cargo builds\n- pasta with garlic\n- clippy lints\n- clippy config\n- roses in spring\n";

fn dump() -> Note<'static> {
    Note {
        name: "wiki-dump.md",
        text: DUMP,
        headings: &[Heading { line: 0, level: 1 }],
    }
}

fn pasta() -> Note<'static> {
    Note {
        name: "pasta.md",
        text: "# Pasta\n\n- carbonara\n",
        headings: &[Heading { line: 0, level: 1 }],
    }
}

fn fresh(from: usize, to: usize, words: &str) -> String {
    format!(
        r#"{{"from":{from},"to":{to},"new":"{}","confidence":0.9}}"#,
        esc(words)
    )
}

fn plan_new(source: Note<'_>, notes: &[Note<'_>], folder: &[&str], entries: &[String]) -> Plan {
    parse_new(answer(entries).as_bytes(), source, notes, folder).expect("readable fixture")
}

fn made(plan: &Plan, row: usize) -> NewNoteEdit {
    plan.compose_new_note(row).unwrap().unwrap()
}

fn new_checks(plan: &Plan, answer_index: usize) -> Vec<NewCheck> {
    plan.parts()
        .iter()
        .find(|p| p.answer_index == answer_index)
        .map(|p| p.new_checks().to_vec())
        .unwrap_or_default()
}

fn the_wiki_dump() -> Plan {
    plan_new(
        dump(),
        &[pasta()],
        &["wiki-dump.md", "pasta.md"],
        &[
            fresh(3, 3, "Rust tooling"),
            entry(4, 4, 0, ""),
            fresh(5, 6, "rust  Tooling"),
            fresh(7, 7, "Gardening"),
        ],
    )
}

#[test]
fn the_wiki_dump_files_its_bullets_into_a_sent_note_and_two_new_notes_one_per_topic() {
    let p = the_wiki_dump();
    let rows: Vec<_> = p.new_notes().map(|(i, n)| (i, n.clone())).collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0].1.words, "Rust tooling",
        "the first spelling is kept"
    );
    assert_eq!(rows[0].1.file_name, "rust-tooling.md");
    assert_eq!(rows[0].1.line(), "# Rust tooling");
    assert!(rows[0].1.ticked && !rows[0].1.taken);
    assert_eq!(rows[1].1.file_name, "gardening.md");
    let rust = made(&p, 0);
    assert_eq!(
        rust.text, "# Rust tooling\n\n- cargo builds\n- clippy lints\n- clippy config\n",
        "the tight source list stays one tight list across the two parts"
    );
    assert!(rust.title_added);
    assert_eq!(rust.file_name, "rust-tooling.md");
    assert_eq!(rust.placed.new_note(), Some(0));
    assert_eq!(rust.placed.parts(), &[0, 2]);
    assert_eq!(made(&p, 1).text, "# Gardening\n\n- roses in spring\n");
    let pasta = p.compose_note(0).unwrap().unwrap();
    assert_eq!(
        pasta.text,
        "# Pasta\n\n- carbonara\n\n- pasta with garlic\n"
    );
    assert_eq!(pasta.placed.new_note(), None);
    let receipts = [pasta.placed, rust.placed, made(&p, 1).placed];
    assert_eq!(
        p.compose_source(true, &receipts).unwrap().unwrap(),
        "# Wiki dump\n"
    );
    assert!(p.stays().iter().all(|r| r.end <= 2));
}

#[test]
fn an_answer_with_no_new_part_gives_the_plan_parse_gives_to_the_byte() {
    let src = "# Inbox\n\nfirst\n\nsecond\n\nthird\n\nfourth\n";
    let heads = [head(1, 1)];
    let source = headed(src, &heads);
    let dest = "# Sauces\n\nold\n\n## Red\n\ntomato\n";
    let dest_heads = [head(1, 1), head(5, 2)];
    let notes = [headed(dest, &dest_heads), note("plain")];
    let answers = [
        answer(&[
            entry(3, 3, 0, r#","under":5"#),
            entry(5, 5, 0, &new_heading("Green")),
            entry(7, 7, 1, ""),
            entry(9, 9, 7, ""),
            r#"{"from":9,"to":9,"note":1,"confidence":0.2}"#.into(),
        ]),
        answer(&[entry(1, 9, 0, r#","new":null"#)]),
        r#"{"version":2,"parts":[]}"#.into(),
        "no json".into(),
    ];
    for json in answers {
        let old = parse(json.as_bytes(), source, &notes);
        let new = parse_new(json.as_bytes(), source, &notes, &["inbox.md", "x.md"]);
        let (old, new) = match (old, new) {
            (Err(a), Err(b)) => {
                assert_eq!(a, b);
                continue;
            }
            (Ok(a), Ok(b)) => (a, b),
            other => panic!("{other:?}"),
        };
        assert_eq!(old.parts(), new.parts());
        assert!(old.headings().eq(new.headings()));
        assert_eq!(old.counts(), new.counts());
        assert_eq!(old.stays(), new.stays());
        assert_eq!(new.new_notes().count(), 0);
        let mut receipts = (Vec::new(), Vec::new());
        for i in 0..notes.len() {
            let a = old.compose_note(i).unwrap();
            let b = new.compose_note(i).unwrap();
            assert_eq!(a.as_ref().map(|e| &e.text), b.as_ref().map(|e| &e.text));
            receipts.0.extend(a.map(|e| e.placed));
            receipts.1.extend(b.map(|e| e.placed));
        }
        assert_eq!(
            old.compose_source(true, &receipts.0),
            new.compose_source(true, &receipts.1)
        );
    }
}

#[test]
fn parse_does_not_read_new_so_an_application_that_did_not_opt_in_sees_what_it_saw() {
    let json = answer(&[fresh(3, 3, "Rust tooling"), entry(4, 4, 0, r#","new":"X""#)]);
    let p = parse(json.as_bytes(), dump(), &[pasta()]).unwrap();
    assert_eq!(p.parts()[0].note, None);
    assert_eq!(p.parts()[0].checks, vec![Check::UnknownNote]);
    assert!(p.parts().iter().all(|p| p.new_checks().is_empty()));
    assert!(p.parts().iter().all(|p| p.new_note().is_none()));
    assert_eq!(p.new_notes().count(), 0);
    assert!(SYSTEM_NEW.contains("\"new\""));
    assert!(!SYSTEM.contains("\"new\""));
}

#[test]
fn check_1_words_that_cannot_be_a_title_leave_the_part_in_the_source_and_say_why() {
    let p = plan_new(
        dump(),
        &[],
        &[],
        &[
            r#"{"from":3,"to":3,"new":7,"confidence":0.9}"#.into(),
            fresh(4, 4, "## \u{200b} ##"),
            fresh(5, 5, "see https://example.com"),
            fresh(6, 6, "mail me@example.com"),
            fresh(7, 7, &format!("#  Line\none\u{0}{} ", "x".repeat(600))),
        ],
    );
    assert_eq!(
        new_checks(&p, 0),
        [NewCheck::NoTitle(TitleFault::NotString)]
    );
    assert_eq!(new_checks(&p, 1), [NewCheck::NoTitle(TitleFault::NoWords)]);
    assert_eq!(new_checks(&p, 2), [NewCheck::NoTitle(TitleFault::Address)]);
    assert_eq!(new_checks(&p, 3), [NewCheck::NoTitle(TitleFault::Address)]);
    for part in &p.parts()[..4] {
        assert_eq!((part.note, part.new_note()), (None, None));
        assert!(!part.ticked && !part.can_tick());
    }
    // Cleaned: one line, controls out, edge `#`s off, 80 characters.
    let (_, row) = p.new_notes().next().unwrap();
    assert_eq!(row.words.chars().count(), 80);
    assert!(row.words.starts_with("Line one"));
    assert!(!row.words.contains(['\n', '\0', '#']));
    assert_eq!(p.stays(), vec![0..6]);
}

#[test]
fn check_2_the_file_name_is_the_split_s_slug_made_safe_for_a_file_system() {
    let name = |w: &str| new_note_file_name(w);
    assert_eq!(name("Rust tooling").as_deref(), Some("rust-tooling.md"));
    assert_eq!(name("Pasta Notes").as_deref(), Some("pasta-notes.md"));
    assert_eq!(name("a/b\\c: d?").as_deref(), Some("a_b_c_-d_.md"));
    assert_eq!(name("CON").as_deref(), Some("con_.md"));
    assert_eq!(name("...hidden").as_deref(), Some("hidden.md"));
    assert_eq!(name("Notes.md").as_deref(), Some("notes.md"));
    assert_eq!(name("Notes.markdown").as_deref(), Some("notes.md"));
    assert_eq!(name(&"é".repeat(90)).unwrap().chars().count(), 64 + 3);
    assert_eq!(name(""), None);
    assert_eq!(name(" . . "), None);
    assert_eq!(name(".md").as_deref(), Some("md.md"));
    // Through the answer: a path is never a path.
    let p = plan_new(dump(), &[], &[], &[fresh(3, 3, r"..\..\Windows\x/y")]);
    let (_, row) = p.new_notes().next().unwrap();
    assert!(!row.file_name.contains(['/', '\\']), "{}", row.file_name);
    assert_eq!(new_note_file_name(&row.words).unwrap(), row.file_name);
}

/// Review of mdedit #51, finding 17: 64 characters of four bytes each would be a name of 259
/// bytes; the name is cut to 255 with `.md`, at a character's edge, and never ends in a space
/// or a dot the cut left. Names of fewer bytes keep their 64 characters.
#[test]
fn check_2_a_file_name_is_at_most_255_bytes_cut_at_a_character() {
    let name = |w: &str| new_note_file_name(w).unwrap();
    let four = name(&"\u{20000}".repeat(80));
    assert!(four.len() <= 255, "{} bytes", four.len());
    assert_eq!(four, format!("{}.md", "\u{20000}".repeat(63)));
    // Three-byte letters: 64 of them are 192 bytes, and stay.
    assert_eq!(name(&"\u{4E00}".repeat(80)).chars().count(), 64 + 3);
    // A cut that lands after a dot or a space takes them off too.
    let dotted = format!("{}.{}", "\u{20000}".repeat(62), "\u{20000}".repeat(10));
    let cut = name(&dotted);
    assert!(
        cut.len() <= 255 && !cut.trim_end_matches(".md").ends_with('.'),
        "{cut}"
    );
    // Every name made from long words fits, whatever the mix of widths.
    let mut seed = 7u32;
    for _ in 0..200 {
        let words: String = (0..80)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                ['a', 'é', '\u{4E00}', '\u{20000}', '.', ' '][(seed >> 16) as usize % 6]
            })
            .collect();
        if let Some(file) = new_note_file_name(&words) {
            assert!(
                file.len() <= 255 && file.ends_with(".md"),
                "{words:?}: {file}"
            );
            assert_eq!(new_note_file_name(&words), Some(file));
        }
    }
}

#[test]
fn check_3_a_title_that_names_a_sent_note_files_the_part_at_its_end() {
    let sauces = Note {
        name: r"D:\notes\red-things.md",
        text: "# Sauces\n\n## Tomato\n\nold\n",
        headings: &[Heading { line: 0, level: 1 }, Heading { line: 2, level: 2 }],
    };
    let p = plan_new(
        dump(),
        &[pasta(), sauces],
        &[],
        &[
            fresh(3, 3, "PASTA"),
            r#"{"from":4,"to":4,"new":"Sauce","under":3,"heading":"Mild","confidence":0.9}"#
                .to_string(),
            fresh(5, 5, "red things"),
        ],
    );
    assert_eq!(p.new_notes().count(), 0);
    let to = |i: usize| {
        let part = &p.parts()[i];
        (part.note, part.under, part.heading, part.ticked)
    };
    assert_eq!(to(0), (Some(0), None, None, true));
    assert_eq!(
        to(1),
        (Some(1), None, None, true),
        "under and heading are not read"
    );
    assert_eq!(to(2), (Some(1), None, None, true));
    assert_eq!(
        new_checks(&p, 0),
        [NewCheck::SentNote {
            note: 0,
            proposed: "PASTA".into()
        }]
    );
    assert_eq!(
        new_checks(&p, 1),
        [NewCheck::SentNote {
            note: 1,
            proposed: "Sauce".into()
        }]
    );
    assert_eq!(
        p.compose_note(1).unwrap().unwrap().text,
        "# Sauces\n\n## Tomato\n\nold\n\n- pasta with garlic\n\n- clippy lints\n"
    );
}

#[test]
fn check_4_parts_with_one_title_share_one_note_in_source_order() {
    let p = plan_new(
        dump(),
        &[],
        &[],
        &[
            fresh(7, 7, "Rust Toolings"),
            fresh(3, 3, "rust tooling"),
            fresh(5, 5, "Rust-tooling"),
            fresh(4, 4, "Food"),
        ],
    );
    let rows: Vec<_> = p.new_notes().map(|(_, n)| n.words.clone()).collect();
    assert_eq!(rows, ["rust tooling", "Food"], "rows in source order");
    let rust = made(&p, 0);
    assert_eq!(
        rust.text, "# rust tooling\n\n- cargo builds\n- clippy lints\n- roses in spring\n",
        "three parts of one tight source list come out as one tight list"
    );
    assert_eq!(
        p.parts().iter().map(Part::new_note).collect::<Vec<_>>(),
        [Some(0), Some(1), Some(0), Some(0)]
    );
}

#[test]
fn check_5_a_name_the_folder_has_gives_a_row_that_cannot_be_ticked() {
    let mut p = plan_new(
        dump(),
        &[],
        &["Gardening.MD", "notes/other.md"],
        &[
            fresh(7, 7, "gardening"),
            fresh(3, 3, "Wiki dump"),
            fresh(4, 4, "other"),
        ],
    );
    let rows: Vec<_> = p.new_notes().map(|(_, n)| (n.taken, n.ticked)).collect();
    assert_eq!(
        rows,
        [(true, false); 3],
        "any case; the source's own name; a path in the listing names its file"
    );
    // Rows are in source order: wiki dump (3), other (4), gardening (7).
    let garden = p
        .new_notes()
        .find(|(_, n)| n.file_name == "gardening.md")
        .unwrap()
        .0;
    assert!(!p.set_new_note_ticked(garden, true));
    assert_eq!(p.compose_new_note(garden), Ok(None));
    assert!(p.stays().iter().any(|r| r.contains(&6)));
    assert!(p.parts()[2].ticked, "the part keeps its own tick");
    assert!(!p.part_moves(2));
    assert_eq!(
        p.rename_new_note(garden, "wiki dump"),
        Err(TitleFault::Taken)
    );
    assert_eq!(p.rename_new_note(garden, "Roses"), Ok(Renamed::Row(garden)));
    let row = p.new_notes().find(|&(i, _)| i == garden).unwrap().1;
    assert_eq!(
        (row.file_name.as_str(), row.taken, row.ticked),
        ("roses.md", false, true)
    );
    assert_eq!(made(&p, garden).text, "# Roses\n\n- roses in spring\n");
}

#[test]
fn check_6_at_most_fifty_new_notes_and_the_rest_stay_and_are_counted() {
    let mut src = String::new();
    for i in 0..60 {
        src.push_str(&format!("- item {i}\n"));
    }
    let source = Note {
        name: "list.md",
        text: &src,
        headings: &[],
    };
    let mut entries: Vec<String> = (0..MAX_NEW_NOTES)
        .map(|i| fresh(i + 1, i + 1, &format!("topic {i}")))
        .collect();
    entries.push(fresh(51, 51, "late one"));
    entries.push(fresh(52, 52, "Late ones"));
    entries.push(fresh(53, 53, "later"));
    entries.push(fresh(54, 54, "topic 3"));
    let p = plan_new(source, &[], &[], &entries);
    assert_eq!(p.new_notes().count(), MAX_NEW_NOTES);
    assert_eq!(p.over_new_notes(), 2, "two titles, three parts");
    for i in 50..53 {
        assert_eq!(new_checks(&p, i), [NewCheck::Limit]);
        assert_eq!(p.parts()[i].new_note(), None);
    }
    assert_eq!(
        p.parts()[53].new_note(),
        Some(3),
        "a known title still has room"
    );
}

#[test]
fn check_7_a_first_part_that_starts_with_a_level_one_heading_is_its_own_title() {
    let src = "intro\r\n\r\n# Cargo\r\nbuild * fast\r\n\r\nclippy\r\n";
    let heads = [head(3, 1)];
    let source = Note {
        name: "in.md",
        text: src,
        headings: &heads,
    };
    let p = plan_new(
        source,
        &[],
        &[],
        &[fresh(3, 4, "Rust *tools*"), fresh(6, 6, "Rust *tools*")],
    );
    let edit = made(&p, 0);
    assert!(!edit.title_added);
    assert_eq!(edit.file_name, "rust-*tools*.md".replace('*', "_"));
    assert_eq!(edit.text, "# Cargo\r\nbuild * fast\r\n\r\nclippy\r\n");
    let p = plan_new(source, &[], &[], &[fresh(6, 6, "Rust *tools*")]);
    let edit = made(&p, 0);
    assert!(edit.title_added);
    assert_eq!(edit.text, "# Rust \\*tools\\*\r\n\r\nclippy\r\n");
}

/// Check 7's tight join, the owner's case: items that were one tight list in the source
/// are written with no blank line between their parts, whether the seam was adjacent in
/// the source or another part's items were filed in between.
#[test]
fn check_7_items_of_one_tight_source_list_join_without_a_blank_line() {
    let src = "# dump\n\n- alpha\n- beta\n- gamma\n- delta\n- epsilon\n- zeta\n";
    let p = plan_new(
        note(src),
        &[],
        &[],
        &[
            fresh(3, 3, "One"), // alpha
            fresh(8, 8, "One"), // zeta: the lines between go elsewhere or stay
            fresh(4, 5, "Two"), // beta, gamma
            fresh(6, 6, "Two"), // delta, adjacent to gamma in the source
        ],
    );
    // The seam is not adjacent (beta is filed between alpha and zeta): the list around it
    // is tight and nothing is blank, so the two parts come out as one list.
    assert_eq!(made(&p, 0).text, "# One\n\n- alpha\n- zeta\n");
    // gamma and delta were adjacent items: the join copies the source's own adjacency.
    assert_eq!(made(&p, 1).text, "# Two\n\n- beta\n- gamma\n- delta\n");
}

/// Check 7's guard: a blank line in the source's list stays a blank line in the note,
/// whether it sat on the seam or inside one of the parts.
#[test]
fn check_7_a_blank_in_the_source_s_list_keeps_the_blank_line() {
    // A blank directly before the later part's first line was a blank between two items
    // of the source's list, which is what makes a list loose.
    let src = "# dump\n\n- alpha\n\n- beta\n- gamma\n";
    let p = plan_new(
        note(src),
        &[],
        &[],
        &[fresh(3, 3, "One"), fresh(5, 6, "One")],
    );
    assert_eq!(made(&p, 0).text, "# One\n\n- alpha\n\n- beta\n- gamma\n");
    // A blank inside the first part: its own list is loose, whatever the seam looks like.
    let src = "# dump\n\n- alpha\n\n- beta\n- gamma\n- delta\n";
    let p = plan_new(
        note(src),
        &[],
        &[],
        &[fresh(3, 5, "One"), fresh(7, 7, "One")],
    );
    assert_eq!(made(&p, 0).text, "# One\n\n- alpha\n\n- beta\n\n- delta\n");
}

/// Check 7's kind rule: a seam between two different lists keeps the blank line, so the
/// note never reads as one list what the source held as two.
#[test]
fn check_7_two_different_lists_at_the_seam_keep_the_blank_line() {
    // A bullet, then an ordered item: different kinds.
    let src = "# dump\n\n- alpha\n1. beta\n";
    let p = plan_new(
        note(src),
        &[],
        &[],
        &[fresh(3, 3, "One"), fresh(4, 4, "One")],
    );
    assert_eq!(made(&p, 0).text, "# One\n\n- alpha\n\n1. beta\n");
    // Two bullets of different markers are two lists too.
    let src = "# dump\n\n- alpha\n* beta\n";
    let p = plan_new(
        note(src),
        &[],
        &[],
        &[fresh(3, 3, "One"), fresh(4, 4, "One")],
    );
    assert_eq!(made(&p, 0).text, "# One\n\n- alpha\n\n* beta\n");
}

/// Check 7's level rule: a nested item at the seam is a different column, so the join is
/// refused and the blank line stays.
#[test]
fn check_7_a_nested_item_at_the_seam_keeps_the_blank_line() {
    let src = "# dump\n\n- alpha\n  - inner\n- beta\n";
    let p = plan_new(
        note(src),
        &[],
        &[],
        &[fresh(3, 4, "One"), fresh(5, 5, "One")],
    );
    assert_eq!(made(&p, 0).text, "# One\n\n- alpha\n  - inner\n\n- beta\n");
}

/// Check 7's item rule: a part that ends in a paragraph is no list item, so the blank
/// line between it and a list part stays.
#[test]
fn check_7_a_part_that_is_a_paragraph_then_a_list_item_keeps_the_blank_line() {
    let src = "# dump\n\nintro\n- alpha\n- beta\n";
    let p = plan_new(
        note(src),
        &[],
        &[],
        &[fresh(3, 3, "One"), fresh(4, 5, "One")],
    );
    assert_eq!(made(&p, 0).text, "# One\n\nintro\n\n- alpha\n- beta\n");
}

/// Check 7 with CRLF parts: a tight join takes the source's own line break, once.
#[test]
fn check_7_crlf_parts_join_tight_with_the_source_s_own_breaks() {
    let src = "# dump\r\n\r\n- alpha\r\n- beta\r\n- gamma\r\n";
    let p = plan_new(
        note(src),
        &[],
        &[],
        &[fresh(3, 3, "One"), fresh(5, 5, "One")],
    );
    assert_eq!(made(&p, 0).text, "# One\r\n\r\n- alpha\r\n- gamma\r\n");
}

/// Check 8 on a tight join: the composed text is proved whole, one changed byte fails it,
/// and the blank line the join left out fails it too.
#[test]
fn check_8_the_proof_refuses_a_changed_byte_and_a_regained_blank_in_a_tight_join() {
    let src = "# dump\n\n- alpha\n- beta\n- gamma\n";
    let p = plan_new(
        note(src),
        &[],
        &[],
        &[fresh(3, 3, "One"), fresh(5, 5, "One")],
    );
    let edit = made(&p, 0);
    assert_eq!(edit.text, "# One\n\n- alpha\n- gamma\n");
    assert_eq!(p.prove_new_note(0, &edit.file_name, &edit.text), Ok(()));
    let bytes = edit.text.as_bytes();
    for i in 0..bytes.len() {
        let mut changed = bytes.to_vec();
        changed[i] ^= 0x01;
        let Ok(changed) = String::from_utf8(changed) else {
            continue;
        };
        assert_eq!(
            p.prove_new_note(0, &edit.file_name, &changed),
            Err(ProofError::DifferentText),
            "byte {i}"
        );
    }
    let loose = edit.text.replace("- alpha\n- gamma", "- alpha\n\n- gamma");
    assert_eq!(
        p.prove_new_note(0, &edit.file_name, &loose),
        Err(ProofError::DifferentText)
    );
}

#[test]
fn check_8_the_proof_fails_on_any_changed_byte_a_foreign_title_or_another_name() {
    let p = the_wiki_dump();
    let edit = made(&p, 0);
    assert_eq!(p.prove_new_note(0, &edit.file_name, &edit.text), Ok(()));
    let bytes = edit.text.as_bytes();
    for i in 0..bytes.len() {
        let mut changed = bytes.to_vec();
        changed[i] ^= 0x01;
        let Ok(changed) = String::from_utf8(changed) else {
            continue;
        };
        assert_eq!(
            p.prove_new_note(0, &edit.file_name, &changed),
            Err(ProofError::DifferentText),
            "byte {i}"
        );
    }
    for wrong in [
        edit.text.replace("# Rust tooling", "# Rust tooling!"),
        edit.text.replace("# Rust tooling\n\n", ""),
        format!("{}x", edit.text),
        edit.text.trim_end().to_owned(),
        // The tight join must not gain its blank line back either.
        edit.text
            .replace("- cargo builds\n- clippy", "- cargo builds\n\n- clippy"),
    ] {
        assert!(
            p.prove_new_note(0, &edit.file_name, &wrong).is_err(),
            "{wrong:?}"
        );
    }
    assert_eq!(
        p.prove_new_note(0, "rust-tooling-2.md", &edit.text),
        Err(ProofError::DifferentText)
    );
    assert_eq!(
        p.prove_new_note(9, &edit.file_name, &edit.text),
        Err(ProofError::UnknownNote)
    );
}

#[test]
fn an_unticked_new_note_keeps_its_lines_in_the_source_and_ticking_it_brings_them_back() {
    let mut p = the_wiki_dump();
    let pasta = p.compose_note(0).unwrap().unwrap().placed;
    assert!(p.set_new_note_ticked(0, false));
    assert_eq!(p.compose_new_note(0), Ok(None));
    assert!(p.parts()[0].ticked && p.parts()[2].ticked);
    assert!(!p.part_moves(0) && !p.part_moves(2));
    assert_eq!(p.stays(), vec![0..3, 4..6]);
    let garden = made(&p, 1).placed;
    let source = p.compose_source(true, &[pasta.clone(), garden.clone()]);
    assert_eq!(
        source.unwrap().unwrap(),
        "# Wiki dump\n\n- cargo builds\n- clippy lints\n- clippy config\n"
    );
    assert!(p.set_new_note_ticked(0, true));
    assert!(p.part_moves(0) && p.part_moves(2));
    p.untick_new_notes();
    assert!(p.new_notes().all(|(_, n)| !n.ticked));
    assert_eq!(p.compose_new_note(1), Ok(None));
}

#[test]
fn a_note_that_failed_keeps_its_lines_and_receipts_are_checked_against_their_rows() {
    let mut p = the_wiki_dump();
    let pasta = p.compose_note(0).unwrap().unwrap().placed;
    let rust = made(&p, 0).placed;
    let garden = made(&p, 1).placed;
    // Gardening was not made: only the receipts of what was written are passed.
    assert_eq!(
        p.compose_source(true, &[pasta.clone(), rust.clone()])
            .unwrap()
            .unwrap(),
        "# Wiki dump\n\n- roses in spring\n"
    );
    // A merge retires a row: its old receipt no longer matches its parts.
    assert_eq!(p.rename_new_note(1, "rust tooling"), Ok(Renamed::Row(0)));
    assert_eq!(
        p.compose_source(true, &[garden]),
        Err(ProofError::InvalidReceipt)
    );
    assert_eq!(p.new_notes().count(), 1);
    assert_eq!(
        made(&p, 0).text,
        "# Rust tooling\n\n- cargo builds\n- clippy lints\n- clippy config\n- roses in spring\n",
        "the merged row's three parts are one tight list"
    );
    assert_eq!(p.compose_new_note(1), Err(ProofError::UnknownNote));
    assert_eq!(p.rename_new_note(1, "x"), Err(TitleFault::UnknownRow));
}

/// Review of mdedit #51, finding 5: renamed, a row can match one row by its key (`Cats`) and
/// another by its file name (`Cat.md` is `cat.md`). Both are merged into the earliest row, so no
/// two live rows share a file name, and every part of the three is in the one that is left.
#[test]
fn a_rename_that_matches_two_rows_merges_all_of_them_and_no_file_name_is_left_twice() {
    let mut p = plan_new(
        dump(),
        &[],
        &[],
        &[
            fresh(3, 3, "Fruit"),
            fresh(4, 4, "Cats"),
            fresh(5, 5, "Cat.md"),
        ],
    );
    let names = |p: &Plan| -> Vec<(usize, String)> {
        p.new_notes()
            .map(|(i, n)| (i, n.file_name.clone()))
            .collect()
    };
    assert_eq!(
        names(&p),
        [
            (0, "fruit.md".to_string()),
            (1, "cats.md".to_string()),
            (2, "cat.md".to_string())
        ]
    );
    assert_eq!(p.rename_new_note(0, "Cat"), Ok(Renamed::Row(0)));
    assert_eq!(names(&p), [(0, "cat.md".to_string())]);
    assert_eq!(
        p.parts().iter().map(Part::new_note).collect::<Vec<_>>(),
        [Some(0), Some(0), Some(0)]
    );
    // The three parts were one tight list in the source, and stay one (the tight join).
    assert_eq!(
        made(&p, 0).text,
        "# Cat\n\n- cargo builds\n- pasta with garlic\n- clippy lints\n"
    );
    // The same from the last row: the earliest of the three keeps its spelling.
    let mut p = plan_new(
        dump(),
        &[],
        &[],
        &[
            fresh(3, 3, "Cats"),
            fresh(4, 4, "Cat.md"),
            fresh(5, 5, "Fruit"),
        ],
    );
    assert_eq!(p.rename_new_note(2, "Cat"), Ok(Renamed::Row(0)));
    assert_eq!(names(&p), [(0, "cats.md".to_string())]);
}

#[test]
fn a_rename_to_a_sent_note_s_name_files_the_parts_there_and_bad_words_change_nothing() {
    let mut p = the_wiki_dump();
    for (words, fault) in [
        ("", TitleFault::NoWords),
        ("www.example.com", TitleFault::Address),
        ("wiki-dump", TitleFault::Taken),
    ] {
        assert_eq!(p.rename_new_note(1, words), Err(fault));
    }
    assert_eq!(p.new_notes().nth(1).unwrap().1.words, "Gardening");
    assert_eq!(p.rename_new_note(1, "Pastas"), Ok(Renamed::Note(0)));
    assert_eq!(p.new_notes().count(), 1);
    let part = &p.parts()[3];
    assert_eq!(
        (part.note, part.new_note(), part.ticked),
        (Some(0), None, true)
    );
    assert_eq!(
        part.new_checks(),
        [NewCheck::SentNote {
            note: 0,
            proposed: "Pastas".into()
        }]
    );
    assert_eq!(
        p.compose_note(0).unwrap().unwrap().text,
        "# Pasta\n\n- carbonara\n\n- pasta with garlic\n\n- roses in spring\n"
    );
}

#[test]
fn note_wins_over_new_and_says_so() {
    let p = plan_new(
        dump(),
        &[pasta()],
        &[],
        &[entry(3, 3, 0, r#","new":"Rust\ntooling""#)],
    );
    assert_eq!(p.parts()[0].note, Some(0));
    assert_eq!(p.parts()[0].new_note(), None);
    assert_eq!(
        new_checks(&p, 0),
        [NewCheck::NoteWon {
            proposed: "Rust tooling".into()
        }]
    );
    assert_eq!(p.new_notes().count(), 0);
}

#[test]
fn with_no_note_sent_only_the_source_goes_and_every_part_can_go_to_a_new_note() {
    let req = request("by topic", dump(), &[]).unwrap();
    assert!(!req.prompt.contains("<note"));
    assert!(req.prompt.contains("3 - cargo builds"));
    let p = plan_new(
        dump(),
        &[],
        &["wiki-dump.md"],
        &[fresh(3, 3, "Rust"), fresh(4, 4, "Food"), entry(5, 5, 0, "")],
    );
    assert_eq!(p.new_notes().count(), 2);
    assert_eq!(p.parts()[2].checks, vec![Check::UnknownNote]);
    let receipts: Vec<_> = (0..2).map(|i| made(&p, i).placed).collect();
    assert_eq!(
        p.compose_source(true, &receipts).unwrap().unwrap(),
        "# Wiki dump\n\n- clippy lints\n- clippy config\n- roses in spring\n"
    );
}

#[test]
fn a_part_with_an_unclosed_fence_or_low_confidence_cannot_or_does_not_start_ticked() {
    let src = "one\n\n```\ncode";
    let p = plan_new(
        note(src),
        &[],
        &[],
        &[
            r#"{"from":1,"to":1,"new":"A","confidence":0.3}"#.to_string(),
            fresh(3, 4, "B"),
        ],
    );
    assert!(!p.parts()[0].ticked && p.parts()[0].can_tick());
    assert!(p.parts()[0].checks.contains(&Check::NotSure));
    assert!(!p.parts()[1].can_tick());
    assert!(p.parts()[1].checks.contains(&Check::OpenSourceFence));
    assert_eq!(p.compose_new_note(0), Ok(None));
    assert_eq!(p.compose_new_note(1), Ok(None));
}

/// Answers that each break one check, named by the check they trip.
#[test]
fn every_check_is_tripped_by_an_answer_that_breaks_it() {
    let sent = [pasta()];
    type Case = (&'static str, String, fn(&Plan) -> bool);
    let cases: [Case; 8] = [
        (
            "1 not a string",
            fresh(3, 3, "").replace("\"\"", "[1]"),
            |p| new_checks(p, 0) == [NewCheck::NoTitle(TitleFault::NotString)],
        ),
        ("1 no words", fresh(3, 3, "#\u{feff}#"), |p| {
            new_checks(p, 0) == [NewCheck::NoTitle(TitleFault::NoWords)]
        }),
        ("1 an address", fresh(3, 3, "a www.b.c"), |p| {
            new_checks(p, 0) == [NewCheck::NoTitle(TitleFault::Address)]
        }),
        ("3 a sent note", fresh(3, 3, "pasta"), |p| {
            matches!(
                new_checks(p, 0).as_slice(),
                [NewCheck::SentNote { note: 0, .. }]
            )
        }),
        ("5 a taken name", fresh(3, 3, "Taken"), |p| {
            p.new_notes()
                .next()
                .is_some_and(|(_, n)| n.taken && !n.ticked)
        }),
        ("both note and new", entry(3, 3, 0, r#","new":"X""#), |p| {
            matches!(new_checks(p, 0).as_slice(), [NewCheck::NoteWon { .. }])
        }),
        (
            "an unknown note with new",
            entry(3, 3, 9, r#","new":"X""#),
            |p| p.parts()[0].checks == [Check::UnknownNote] && p.new_notes().count() == 0,
        ),
        (
            "a null new is no new",
            fresh(3, 3, "").replace("\"\"", "null"),
            |p| p.parts()[0].checks == [Check::UnknownNote] && new_checks(p, 0).is_empty(),
        ),
    ];
    for (name, entry, tripped) in cases {
        let p = plan_new(dump(), &sent, &["taken.md"], &[entry]);
        assert!(tripped(&p), "{name}: {:?}", p.parts());
    }
}

fn step(seed: &mut u64) -> u32 {
    *seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    (*seed >> 32) as u32
}

#[test]
fn five_hundred_hostile_answers_do_not_panic_and_every_note_made_is_proved_and_whole() {
    let mut seed = 0x005e_ed0f_ae11;
    let words = [
        "Rust",
        "rust",
        "Rusts",
        "pasta",
        "CON",
        "../../x",
        "a\nb",
        "\u{202e}evil\u{200b}",
        "https://x.y",
        "",
        "#",
        "名前",
        "İstanbul",
        "ıstanbul",
        "a*b_c`d[e]",
        "taken",
        "wiki dump",
        ".md",
        "x.md",
    ];
    let atoms = [
        "null", "1e300", "0", "1", "-3", "3.5", "{}", "[]", "\"1\"", "true",
    ];
    let mut made_notes = 0;
    let mut sent_routes = 0;
    for round in 0..500 {
        let mut src = String::new();
        let lines = 3 + step(&mut seed) % 30;
        for i in 0..lines {
            match step(&mut seed) % 6 {
                0 => src.push('\n'),
                1 => src.push_str(&format!("- item {i}\r\n")),
                2 => src.push_str(&format!("# Head {i}\n")),
                3 => src.push_str("```\n"),
                _ => src.push_str(&format!("line {i} \u{1F600}\n")),
            }
        }
        let heads: Vec<Heading> = src
            .lines()
            .enumerate()
            .filter(|(_, l)| l.starts_with("# "))
            .map(|(line, _)| Heading { line, level: 1 })
            .collect();
        let source = Note {
            name: "wiki-dump.md",
            text: &src,
            headings: &heads,
        };
        let mut entries = Vec::new();
        for _ in 0..step(&mut seed) % 70 {
            let from = step(&mut seed) % (lines + 2);
            let to = from + step(&mut seed) % 4;
            let new = match step(&mut seed) % 6 {
                0 => atoms[step(&mut seed) as usize % atoms.len()].to_owned(),
                1 => format!(
                    "\"{} {}\"",
                    esc(words[step(&mut seed) as usize % words.len()]),
                    step(&mut seed) % 60
                ),
                _ => format!("\"{}\"", esc(words[step(&mut seed) as usize % words.len()])),
            };
            let note = match step(&mut seed) % 5 {
                0 => r#","note":0"#,
                1 => r#","note":null"#,
                _ => "",
            };
            entries.push(format!(
                r#"{{"from":{from},"to":{to},"new":{new}{note},"confidence":{}}}"#,
                if step(&mut seed).is_multiple_of(4) {
                    atoms[step(&mut seed) as usize % atoms.len()]
                } else {
                    "0.9"
                }
            ));
        }
        let mut json = answer(&entries).into_bytes();
        if round % 7 == 0 {
            json.truncate(step(&mut seed) as usize % json.len().max(1));
        }
        let Ok(mut p) = parse_new(&json, source, &[pasta()], &["taken.md"]) else {
            continue;
        };
        for _ in 0..step(&mut seed) % 4 {
            let row = step(&mut seed) as usize % (p.new_notes().count() + 1);
            let _ = p.rename_new_note(row, words[step(&mut seed) as usize % words.len()]);
            let _ = p.set_new_note_ticked(row, step(&mut seed).is_multiple_of(2));
        }
        assert!(p.new_notes().count() <= MAX_NEW_NOTES);
        let mut receipts = Vec::new();
        if let Ok(Some(edit)) = p.compose_note(0) {
            receipts.push(edit.placed);
        }
        sent_routes += p
            .parts()
            .iter()
            .filter(|part| {
                part.new_checks()
                    .iter()
                    .any(|c| matches!(c, NewCheck::SentNote { .. }))
            })
            .count();
        let rows: Vec<(usize, NewNote)> = p.new_notes().map(|(i, n)| (i, n.clone())).collect();
        // Every live row has a file name of its own, whatever the renames did (finding 5).
        let mut names: Vec<String> = rows
            .iter()
            .map(|(_, n)| n.file_name.to_lowercase())
            .collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), rows.len(), "{rows:?}");
        for (row, note) in rows {
            assert_eq!(
                new_note_file_name(&note.words).as_ref(),
                Some(&note.file_name)
            );
            assert!(!note.file_name.contains(['/', '\\', ':', '\n']));
            assert!(!note.line().contains(['\n', '\r']));
            let Some(edit) = p.compose_new_note(row).expect("a ticked row composes") else {
                continue;
            };
            made_notes += 1;
            // Every line of the note but the title is a moved source line, in order.
            let expected: Vec<&str> = edit
                .placed
                .parts()
                .iter()
                .flat_map(|&i| p.parts()[i].range.clone())
                .map(|line| p.source.line(line).unwrap())
                .collect();
            let body = if edit.title_added {
                let (title, rest) = edit.text.split_once(['\r', '\n']).unwrap();
                assert_eq!(title, note.line());
                rest
            } else {
                &edit.text
            };
            let got: Vec<&str> = body.split(['\r', '\n']).filter(|l| !l.is_empty()).collect();
            let want: Vec<&str> = expected.into_iter().filter(|l| !l.is_empty()).collect();
            assert_eq!(got, want);
            let mut changed = edit.text.clone().into_bytes();
            let at = step(&mut seed) as usize % changed.len();
            changed[at] = if changed[at] == b'Z' { b'Y' } else { b'Z' };
            if let Ok(changed) = String::from_utf8(changed) {
                assert!(p.prove_new_note(row, &edit.file_name, &changed).is_err());
            }
            receipts.push(edit.placed);
        }
        if let Ok(Some(after)) = p.compose_source(true, &receipts) {
            assert!(after.len() < src.len() || receipts.is_empty());
        }
    }
    assert!(made_notes > 300, "{made_notes}");
    assert!(sent_routes > 50, "{sent_routes}");
}

#[test]
fn keeping_a_part_still_proves_its_destination_and_excludes_it_from_source_cuts() {
    let mut p = the_wiki_dump();
    assert!(p.set_part_kept(0, true));
    assert!(p.set_part_kept(1, true));
    assert!(p.part_moves(0) && p.part_moves(1));
    let pasta = p.compose_note(0).unwrap().unwrap();
    let rust = made(&p, 0);
    assert!(pasta.text.contains("- pasta with garlic\n"));
    assert!(rust.text.contains("- cargo builds\n"));
    assert_eq!(
        p.prove_note(0, &pasta.text.replace("garlic", "onions")),
        Err(ProofError::DifferentText)
    );
    assert_eq!(
        p.prove_new_note(0, &rust.file_name, &rust.text.replace("cargo", "make")),
        Err(ProofError::DifferentText)
    );
    assert_eq!(
        p.compose_source(true, std::slice::from_ref(&pasta.placed))
            .unwrap(),
        None
    );
    let receipts = [pasta.placed, rust.placed, made(&p, 1).placed];
    let kept = "# Wiki dump\n\n- cargo builds\n- pasta with garlic\n";
    assert_eq!(
        p.compose_source(true, &receipts).unwrap().as_deref(),
        Some(kept)
    );
    assert_eq!(
        p.prove_source(&receipts, "# Wiki dump\n"),
        Err(ProofError::DifferentText)
    );
    assert_eq!(p.compose_source(false, &receipts).unwrap(), None);
    assert!(p.set_part_kept(0, false));
    assert_eq!(
        p.compose_source(true, &receipts).unwrap().as_deref(),
        Some("# Wiki dump\n\n- pasta with garlic\n")
    );
}

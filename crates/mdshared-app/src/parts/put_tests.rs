//! "Put in…" ([`Plan::put_part`]): a part sent to another sent note, a new note in the plan or
//! a new note named in review; what is refused and why; the rows a move retires; and the proofs,
//! which hold over the edited plan as over the answer's.

use super::super::*;
use crate::runs::esc;
use crate::split::Heading;

const SOURCE: &str =
    "# Inbox\n\nSimmer the tomatoes.\n\nFeed the starter.\n\nAglio e olio.\n\nCacio e pepe.\n";

fn source() -> Note<'static> {
    Note {
        name: "inbox.md",
        text: SOURCE,
        headings: &[Heading { line: 0, level: 1 }],
    }
}

fn pasta() -> Note<'static> {
    Note {
        name: "pasta.md",
        text: "# Pasta\n\n## Sauces\n\nReduce it.\n",
        headings: &[Heading { line: 0, level: 1 }, Heading { line: 2, level: 2 }],
    }
}

fn bread() -> Note<'static> {
    Note {
        name: "bread.md",
        text: "# Bread\n\nRest the dough.\n",
        headings: &[Heading { line: 0, level: 1 }],
    }
}

fn to_note(from: usize, note: usize, extra: &str) -> String {
    format!(r#"{{"from":{from},"to":{from},"note":{note},"confidence":0.9{extra}}}"#)
}

fn to_new(from: usize, words: &str) -> String {
    format!(
        r#"{{"from":{from},"to":{from},"new":"{}","confidence":0.9}}"#,
        esc(words)
    )
}

fn plan_of(entries: &[String], folder: &[&str]) -> Plan {
    let json = format!(r#"{{"parts":[{}]}}"#, entries.join(","));
    parse_new(json.as_bytes(), source(), &[pasta(), bread()], folder).expect("readable fixture")
}

/// Line 3 under a new heading in pasta.md, line 5 into bread.md, lines 7 and 9 into one new
/// note "Quick dinners"; the folder has a `shopping.md`.
fn kitchen() -> Plan {
    plan_of(
        &[
            to_note(3, 0, r#","under":3,"heading":"Tomato bases""#),
            to_note(5, 1, ""),
            to_new(7, "Quick dinners"),
            to_new(9, "Quick dinner"),
        ],
        &["inbox.md", "pasta.md", "bread.md", "shopping.md"],
    )
}

fn row_of(p: &Plan, file: &str) -> Option<usize> {
    p.new_notes()
        .find_map(|(k, n)| (n.file_name == file).then_some(k))
}

/// The source with every ticked part's receipt, as the writer composes it.
fn source_after(p: &Plan) -> String {
    let mut written = Vec::new();
    for i in 0..2 {
        if let Some(edit) = p.compose_note(i).unwrap() {
            written.push(edit.placed);
        }
    }
    let rows: Vec<usize> = p.new_notes().map(|(k, _)| k).collect();
    for k in rows {
        if let Some(edit) = p.compose_new_note(k).unwrap() {
            written.push(edit.placed);
        }
    }
    p.compose_source(true, &written).unwrap().unwrap()
}

#[test]
fn a_part_put_in_another_sent_note_goes_to_its_end_ticked_and_leaves_its_old_note() {
    let mut p = kitchen();
    assert!(!p.parts()[0].by_hand());
    assert_eq!(p.can_put(0, Target::Note(1)), Ok(Renamed::Note(1)));
    assert_eq!(p.put_part(0, Target::Note(1)), Ok(Renamed::Note(1)));
    let part = &p.parts()[0];
    assert_eq!((part.note, part.under, part.heading), (Some(1), None, None));
    assert!(part.ticked && part.by_hand());
    assert_eq!(
        p.compose_note(1).unwrap().unwrap().text,
        "# Bread\n\nRest the dough.\n\nSimmer the tomatoes.\n\nFeed the starter.\n"
    );
    assert_eq!(
        p.compose_note(0).unwrap(),
        None,
        "pasta.md gets nothing now"
    );
    // Its new heading had no other part: the row is retired, not left behind with a tick.
    assert_eq!(p.headings().count(), 0);
    let edit = p.compose_note(1).unwrap().unwrap();
    assert_eq!(p.prove_note(1, &edit.text), Ok(()));
    assert_eq!(
        source_after(&p),
        "# Inbox\n",
        "every part leaves: two to bread.md, two to the new note"
    );
}

#[test]
fn a_part_put_in_a_new_note_joins_its_parts_in_source_order_and_a_note_left_empty_is_retired() {
    let mut p = kitchen();
    let quick = row_of(&p, "quick-dinners.md").unwrap();
    assert_eq!(
        p.put_part(1, Target::NewNote(quick)),
        Ok(Renamed::Row(quick))
    );
    let edit = p.compose_new_note(quick).unwrap().unwrap();
    assert_eq!(
        edit.text,
        "# Quick dinners\n\nFeed the starter.\n\nAglio e olio.\n\nCacio e pepe.\n"
    );
    assert_eq!(edit.placed.parts(), [1, 2, 3]);
    assert_eq!(p.compose_note(1).unwrap(), None);
    // Both of its parts go back to pasta.md: the new note's row is gone.
    assert_eq!(p.put_part(2, Target::Note(0)), Ok(Renamed::Note(0)));
    assert!(row_of(&p, "quick-dinners.md").is_some());
    assert_eq!(p.put_part(3, Target::Note(0)), Ok(Renamed::Note(0)));
    assert_eq!(p.put_part(1, Target::Note(0)), Ok(Renamed::Note(0)));
    assert_eq!(row_of(&p, "quick-dinners.md"), None);
    assert_eq!(
        p.compose_new_note(quick),
        Err(ProofError::UnknownNote),
        "a retired row composes nothing"
    );
    assert_eq!(
        p.put_part(0, Target::NewNote(quick)),
        Err(PutFault::UnknownNote)
    );
}

#[test]
fn a_name_given_in_review_follows_the_rules_of_a_new_notes_title() {
    let mut p = kitchen();
    // A new name: a ticked row at the end, made from the source's lines under its title.
    let before = p.new_notes().count();
    let Ok(Renamed::Row(k)) = p.put_part(0, Target::Named("  Tomato  sauces ")) else {
        panic!("a free name makes a row");
    };
    let n = p.new_notes().find(|(i, _)| *i == k).unwrap().1.clone();
    assert_eq!(
        (n.words.as_str(), n.file_name.as_str()),
        ("Tomato sauces", "tomato-sauces.md")
    );
    assert!(n.ticked && !n.taken);
    assert_eq!(p.new_notes().count(), before + 1);
    assert_eq!(
        p.compose_new_note(k).unwrap().unwrap().text,
        "# Tomato sauces\n\nSimmer the tomatoes.\n"
    );
    // Words another new note has: into that note.
    let quick = row_of(&p, "quick-dinners.md").unwrap();
    assert_eq!(
        p.put_part(1, Target::Named("quick dinner")),
        Ok(Renamed::Row(quick))
    );
    // A sent note's name, by its file name or its first heading: into that note.
    assert_eq!(p.put_part(1, Target::Named("Bread")), Ok(Renamed::Note(1)));
    assert_eq!(p.can_put(1, Target::Named("pasta")), Ok(Renamed::Note(0)));
    // A name the folder has, words that are no title, a link: refused, nothing changed.
    let parts = p.parts().to_vec();
    for (words, fault) in [
        ("Shopping", TitleFault::Taken),
        ("Inbox", TitleFault::Taken),
        ("  ## ", TitleFault::NoWords),
        ("see www.example.com", TitleFault::Address),
    ] {
        assert_eq!(
            p.put_part(1, Target::Named(words)),
            Err(PutFault::Title(fault)),
            "{words}"
        );
    }
    assert_eq!(p.parts(), parts.as_slice());
}

#[test]
fn a_note_that_is_not_made_is_refused_and_so_is_a_name_past_the_limit() {
    let mut p = plan_of(
        &[
            to_note(3, 0, ""),
            to_new(5, "Shopping"),
            to_new(7, "Dinners"),
        ],
        &["shopping.md"],
    );
    let shopping = row_of(&p, "shopping.md").unwrap();
    let dinners = row_of(&p, "dinners.md").unwrap();
    assert_eq!(
        p.put_part(0, Target::NewNote(shopping)),
        Err(PutFault::NotMade)
    );
    assert!(p.set_new_note_ticked(dinners, false));
    assert_eq!(
        p.put_part(0, Target::NewNote(dinners)),
        Err(PutFault::NotMade)
    );
    assert_eq!(
        p.put_part(0, Target::Named("dinners")),
        Err(PutFault::NotMade)
    );
    assert_eq!(p.parts()[0].note, Some(0), "a refusal changes nothing");
    // The limit counts the live rows.
    let mut i = 0;
    while p.new_notes().count() < MAX_NEW_NOTES {
        let name = format!("Topic {i}");
        p.new.push_row(NewNote::named(
            name.clone(),
            new_note_file_name(&name).unwrap(),
            heading::key(&name),
        ));
        i += 1;
    }
    assert_eq!(
        p.put_part(0, Target::Named("One more")),
        Err(PutFault::Limit)
    );
    assert!(p.put_part(0, Target::Named("topic 3")).is_ok());
}

#[test]
fn a_part_is_not_put_where_it_could_not_be_ticked() {
    // bread.md ends inside a fence: nothing can go at its end.
    let fenced = Note {
        name: "bread.md",
        text: "# Bread\n\n```\nopen\n",
        headings: &[Heading { line: 0, level: 1 }],
    };
    let json = format!(r#"{{"parts":[{}]}}"#, to_note(3, 0, ""));
    let mut p = parse_new(
        json.as_bytes(),
        source(),
        &[pasta(), fenced],
        &[] as &[&str],
    )
    .unwrap();
    assert_eq!(
        p.put_part(0, Target::Note(1)),
        Err(PutFault::Blocked(Check::OpenFence))
    );
    // A part holding an unclosed fence can go nowhere.
    let open = Note {
        name: "inbox.md",
        text: "# Inbox\n\n```\nnot closed\n",
        headings: &[Heading { line: 0, level: 1 }],
    };
    let json = r#"{"parts":[{"from":3,"to":4,"note":0,"confidence":0.9}]}"#;
    let mut p = parse_new(json.as_bytes(), open, &[pasta(), bread()], &[] as &[&str]).unwrap();
    assert_eq!(
        p.put_part(0, Target::Note(1)),
        Err(PutFault::Blocked(Check::OpenSourceFence))
    );
    assert_eq!(
        p.put_part(0, Target::Named("Code")),
        Err(PutFault::Blocked(Check::OpenSourceFence))
    );
    assert_eq!(p.new_notes().count(), 0, "a refused name makes no row");
}

#[test]
fn a_plan_with_no_new_notes_puts_only_into_sent_notes() {
    let json = format!(r#"{{"parts":[{}]}}"#, to_note(3, 0, ""));
    let mut p = parse(json.as_bytes(), source(), &[pasta(), bread()]).unwrap();
    assert_eq!(
        p.put_part(0, Target::Named("Soups")),
        Err(PutFault::NoNewNotes)
    );
    assert_eq!(p.put_part(0, Target::NewNote(0)), Err(PutFault::NoNewNotes));
    assert_eq!(p.put_part(0, Target::Note(2)), Err(PutFault::UnknownNote));
    assert_eq!(p.put_part(9, Target::Note(1)), Err(PutFault::UnknownPart));
    assert_eq!(p.put_part(0, Target::Note(1)), Ok(Renamed::Note(1)));
}

#[test]
fn a_part_the_answer_could_not_place_can_be_put_and_its_old_checks_go() {
    let mut p = plan_of(
        &[
            to_note(3, 7, ""),
            r#"{"from":5,"to":5,"new":"www.x.com","confidence":0.9}"#.into(),
            to_note(7, 0, r#","under":40"#),
        ],
        &[],
    );
    assert_eq!(p.parts()[0].checks, [Check::UnknownNote]);
    assert!(!p.parts()[1].new_checks().is_empty());
    assert!(!p.parts()[2].ticked);
    for i in 0..3 {
        assert_eq!(p.put_part(i, Target::Note(1)), Ok(Renamed::Note(1)));
        assert!(p.parts()[i].ticked, "part {i}");
        assert_eq!(p.parts()[i].checks, []);
        assert!(p.parts()[i].new_checks().is_empty());
    }
    assert_eq!(
        p.compose_note(1).unwrap().unwrap().text,
        "# Bread\n\nRest the dough.\n\nSimmer the tomatoes.\n\nFeed the starter.\n\nAglio e olio.\n"
    );
}

#[test]
fn the_proofs_over_an_edited_plan_are_as_strict_as_over_the_answers() {
    let mut p = kitchen();
    assert!(p.put_part(2, Target::Note(1)).is_ok());
    let edit = p.compose_note(1).unwrap().unwrap();
    // One byte of the model's, or a line out of place, is refused in the moved part.
    let tampered = edit.text.replace("Aglio e olio.", "Aglio e olio!");
    assert_eq!(p.prove_note(1, &tampered), Err(ProofError::DifferentText));
    assert_eq!(
        p.prove_note(1, &format!("{}extra\n", edit.text)),
        Err(ProofError::DifferentText)
    );
    // A receipt from before the move no longer accounts for the part that left.
    let mut q = kitchen();
    let quick = row_of(&q, "quick-dinners.md").unwrap();
    let old = q.compose_new_note(quick).unwrap().unwrap().placed;
    assert!(q.put_part(2, Target::Note(1)).is_ok());
    assert_eq!(
        q.compose_source(true, &[old]),
        Err(ProofError::InvalidReceipt)
    );
    let quick_new = q.compose_new_note(quick).unwrap().unwrap();
    assert_eq!(quick_new.text, "# Quick dinners\n\nCacio e pepe.\n");
    assert_eq!(
        q.prove_new_note(
            quick,
            &quick_new.file_name,
            "# Quick dinners\n\nAglio e olio.\n"
        ),
        Err(ProofError::DifferentText)
    );
}

#[test]
fn a_part_put_in_a_note_that_already_has_its_lines_adds_nothing_there_and_still_leaves_the_source()
{
    let has_it = Note {
        name: "bread.md",
        text: "# Bread\n\nFeed the starter.\n",
        headings: &[Heading { line: 0, level: 1 }],
    };
    let json = format!(r#"{{"parts":[{}]}}"#, to_note(5, 0, ""));
    let mut p = parse_new(
        json.as_bytes(),
        source(),
        &[pasta(), has_it],
        &[] as &[&str],
    )
    .unwrap();
    assert_eq!(p.put_part(0, Target::Note(1)), Ok(Renamed::Note(1)));
    assert!(p.parts()[0].checks.contains(&Check::AlreadyThere));
    let edit = p.compose_note(1).unwrap().unwrap();
    assert_eq!(edit.text, "# Bread\n\nFeed the starter.\n", "nothing added");
    assert_eq!(
        p.compose_source(true, &[edit.placed]).unwrap().unwrap(),
        "# Inbox\n\nSimmer the tomatoes.\n\nAglio e olio.\n\nCacio e pepe.\n"
    );
}

#[test]
fn whether_a_part_can_go_into_a_note_named_here_is_known_before_the_words() {
    let p = kitchen();
    assert_eq!(p.can_name(0), Ok(()));
    assert_eq!(p.can_name(9), Err(PutFault::UnknownPart));
    let json = format!(r#"{{"parts":[{}]}}"#, to_note(3, 0, ""));
    let sent_only = parse(json.as_bytes(), source(), &[pasta(), bread()]).unwrap();
    assert_eq!(sent_only.can_name(0), Err(PutFault::NoNewNotes));
    let open = Note {
        name: "inbox.md",
        text: "# Inbox\n\n```\nnot closed\n",
        headings: &[Heading { line: 0, level: 1 }],
    };
    let json = r#"{"parts":[{"from":3,"to":4,"note":0,"confidence":0.9}]}"#;
    let fenced = parse_new(json.as_bytes(), open, &[pasta(), bread()], &[] as &[&str]).unwrap();
    assert_eq!(
        fenced.can_name(0),
        Err(PutFault::Blocked(Check::OpenSourceFence))
    );
    let mut full = kitchen();
    let mut i = 0;
    while full.new_notes().count() < MAX_NEW_NOTES {
        let name = format!("Topic {i}");
        full.new.push_row(NewNote::named(
            name.clone(),
            new_note_file_name(&name).unwrap(),
            heading::key(&name),
        ));
        i += 1;
    }
    assert_eq!(full.can_name(0), Err(PutFault::Limit));
}

#[test]
fn a_note_named_here_is_marked_as_named_by_hand_and_keeps_the_mark_through_a_rename() {
    let mut p = kitchen();
    let quick = row_of(&p, "quick-dinners.md").unwrap();
    assert!(!p.new_notes().any(|(_, n)| n.by_hand()));
    let Ok(Renamed::Row(k)) = p.put_part(0, Target::Named("Tomato sauces")) else {
        panic!("a free name makes a row");
    };
    let mark = |p: &Plan, row: usize| p.new_notes().find(|(i, _)| *i == row).unwrap().1.by_hand();
    assert!(mark(&p, k));
    assert!(!mark(&p, quick), "the answer's note is not");
    assert!(p.rename_new_note(k, "Red sauces").is_ok());
    assert!(mark(&p, k));
}

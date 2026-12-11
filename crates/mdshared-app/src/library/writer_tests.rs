//! The library file writers' promises from the review of mdedit #53: each untouched line keeps its
//! own line ending and an unended last line stays so (F8); a section is found by the heading
//! written as the path names it, not by the first one that matches in another case (F6).

use super::*;

fn at(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| (*s).to_string()).collect()
}

/// The line endings of `text`, one per line, the last one empty when the file does not end in
/// one.
fn endings(text: &str) -> Vec<&str> {
    text.split_inclusive('\n')
        .map(|piece| {
            if piece.ends_with("\r\n") {
                "\r\n"
            } else if piece.ends_with('\n') {
                "\n"
            } else {
                ""
            }
        })
        .collect()
}

/// A file with both line endings in it, and no line ending after its last line.
const MIXED: &str = "# Notes\r\n\
                     \n\
                     - [One](one.md)\r\n\
                     - [Two](two.md)\n\
                     \r\n\
                     ## A\n\
                     \n\
                     - [Three](three.md)";

#[test]
fn every_writer_keeps_each_untouched_lines_ending_and_an_unended_last_line_unended() {
    // Line by line, the text and the ending; a writer may change only the lines it writes.
    let before: Vec<(&str, &str)> = MIXED.lines().zip(endings(MIXED)).collect();
    assert_eq!(before.last(), Some(&("- [Three](three.md)", "")));

    let renamed = rename_note(MIXED, 3, "Uno").unwrap();
    assert_eq!(
        renamed, "# Notes\r\n\n- [Uno](one.md)\r\n- [Two](two.md)\n\r\n## A\n\n- [Three](three.md)",
        "a rewritten line keeps its own ending, and the others theirs"
    );

    let removed = remove_note(MIXED, 4).unwrap();
    assert_eq!(
        removed,
        "# Notes\r\n\n- [One](one.md)\r\n\r\n## A\n\n- [Three](three.md)"
    );

    let removed_last = remove_note(MIXED, 8).unwrap();
    assert_eq!(
        removed_last, "# Notes\r\n\n- [One](one.md)\r\n- [Two](two.md)\n\r\n## A\n",
        "the line that is now last is the one with no ending"
    );

    let moved = move_note_before(MIXED, 4, 3).unwrap();
    assert_eq!(
        moved, "# Notes\r\n\n- [Two](two.md)\n- [One](one.md)\r\n\r\n## A\n\n- [Three](three.md)",
        "a moved line takes its ending with it"
    );

    // A line added after the last: the old last line takes an ending, and the new line is
    // written with the file's CRLF, ended as an added line always was
    // (`add_note_writes_exactly_what_it_wrote_before`).
    let added = add_note(MIXED, &at(&["A"]), "Four", Path::new("four.md"));
    assert_eq!(
        added,
        "# Notes\r\n\n- [One](one.md)\r\n- [Two](two.md)\n\r\n## A\n\n- [Three](three.md)\r\n- [Four](four.md)\r\n"
    );
    let added = add_note_in_group(MIXED, &[], "Four", Path::new("four.md"));
    assert_eq!(
        added,
        "# Notes\r\n\n- [One](one.md)\r\n- [Two](two.md)\n- [Four](four.md)\r\n\r\n## A\n\n- [Three](three.md)"
    );
    let added = add_note_before(MIXED, 4, "Four", Path::new("four.md")).unwrap();
    assert_eq!(
        added,
        "# Notes\r\n\n- [One](one.md)\r\n- [Four](four.md)\r\n- [Two](two.md)\n\r\n## A\n\n- [Three](three.md)"
    );

    let section = add_section(MIXED, &[], "B").unwrap();
    assert_eq!(
        section,
        "# Notes\r\n\n- [One](one.md)\r\n- [Two](two.md)\n\r\n## B\r\n\r\n## A\n\n- [Three](three.md)"
    );
    let gone = remove_section(MIXED, 6).unwrap();
    assert_eq!(gone, "# Notes\r\n\n- [One](one.md)\r\n- [Two](two.md)");
    let named = rename_section(MIXED, 6, "Alpha").unwrap();
    assert_eq!(
        named,
        "# Notes\r\n\n- [One](one.md)\r\n- [Two](two.md)\n\r\n## Alpha\n\n- [Three](three.md)"
    );
    let grouped = set_group_name(MIXED, "Home").unwrap();
    assert!(grouped.starts_with("# Home\r\n\n- [One]") && grouped.ends_with("(three.md)"));
    let home = set_group_home(MIXED, Path::new("D:/notes")).unwrap();
    assert_eq!(
        home,
        "# Notes\r\nhome: D:/notes\r\n\n- [One](one.md)\r\n- [Two](two.md)\n\r\n## A\n\n- [Three](three.md)"
    );
    assert_eq!(
        clear_group_home(&home).unwrap(),
        MIXED,
        "and back, byte for byte"
    );
    let pathed = set_note_path(MIXED, 8, Path::new("3.md")).unwrap();
    assert_eq!(
        pathed,
        "# Notes\r\n\n- [One](one.md)\r\n- [Two](two.md)\n\r\n## A\n\n- [Three](3.md)"
    );

    // A move between sections, and into the group's own notes.
    let moved = move_note(MIXED, 3, &at(&["A"])).unwrap();
    assert_eq!(
        moved,
        "# Notes\r\n\n- [Two](two.md)\n\r\n## A\n\n- [Three](three.md)\r\n- [One](one.md)\r\n"
    );
    let moved = move_note_in_group(MIXED, 8).unwrap();
    assert_eq!(
        moved,
        "# Notes\r\n\n- [One](one.md)\r\n- [Two](two.md)\n- [Three](three.md)\r\n\r\n## A\n"
    );
}

#[test]
fn a_file_that_ends_in_a_line_ending_still_does_and_an_empty_one_takes_one() {
    let lf = "# Notes\n\n- [One](one.md)\n";
    assert_eq!(
        add_note(lf, &[], "Two", Path::new("two.md")),
        "# Notes\n\n- [One](one.md)\n- [Two](two.md)\n"
    );
    assert_eq!(
        add_note("", &[], "One", Path::new("one.md")),
        "- [One](one.md)\n",
        "a new file's lines end as before"
    );
    // A line ending on its own is one empty line, as `str::lines` reads it.
    assert_eq!(
        add_note("\n", &[], "One", Path::new("one.md")),
        "\n- [One](one.md)\n"
    );
}

/// Two sections whose names differ only in case: two sections to the reader, so two to a writer.
const CASES: &str = "# Notes\n\n## Money\n\n- [a](a.md)\n\n## money\n\n- [b](b.md)\n";

#[test]
fn a_section_is_found_by_the_heading_written_as_its_path_names_it_before_one_in_another_case() {
    let read = parse(CASES, Path::new("/lib"));
    assert_eq!(read.sections, [at(&["Money"]), at(&["money"])]);
    let lower = at(&["money"]);
    let n = Path::new("n.md");
    // The end of `## money`'s own notes, after `b`: not after `a`, under `## Money`.
    let expected = "# Notes\n\n## Money\n\n- [a](a.md)\n\n## money\n\n- [b](b.md)\n- [N](n.md)\n";
    assert_eq!(add_note(CASES, &lower, "N", n), expected);
    assert_eq!(add_note_in_group(CASES, &lower, "N", n), expected);
    let moved = move_note(CASES, 5, &lower).unwrap();
    assert_eq!(
        moved,
        "# Notes\n\n## Money\n\n\n## money\n\n- [b](b.md)\n- [a](a.md)\n"
    );
    let entry = parse(&moved, Path::new("/lib"))
        .entries
        .into_iter()
        .find(|e| e.title == "a")
        .unwrap();
    assert_eq!(entry.sections, lower, "and reads back in that section");
    assert_eq!(section_line(CASES, &lower), Some(7));
    assert_eq!(section_line(CASES, &at(&["Money"])), Some(3));
    assert_eq!(
        add_section(CASES, &lower, "Sub").unwrap(),
        "# Notes\n\n## Money\n\n- [a](a.md)\n\n## money\n\n- [b](b.md)\n\n### Sub\n"
    );

    // A path written in no case but another still finds its heading, as before.
    assert_eq!(section_line(CASES, &at(&["MONEY"])), Some(3));
    assert_eq!(
        add_note("# Notes\n\n## Money\n", &lower, "N", n),
        "# Notes\n\n## Money\n- [N](n.md)\n"
    );
}

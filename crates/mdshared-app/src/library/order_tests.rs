use super::*;
use crate::library::times::FileTimes;
use crate::library::{self, Entry, Group, parse, tree};
use std::collections::HashSet;
use std::time::{Duration, UNIX_EPOCH};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mdshared-order-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

/// A group of the library in `D:/lib`, from its file's text.
fn group(file: &str, text: &str) -> Group {
    let parsed = parse(text, Path::new("D:/lib"));
    Group {
        name: parsed.name.unwrap_or_default(),
        home: None,
        file: PathBuf::from(format!("D:/lib/{file}")),
        stamp: crate::files::FileStamp::Missing,
        sections: parsed.sections,
        entries: parsed.entries,
    }
}

/// Three groups, in file-name order as [`library::read`] gives them.
fn library() -> Library {
    Library {
        dir: PathBuf::from("D:/lib"),
        groups: vec![
            group(
                "a-personal.md",
                "# Personal\n\n- [taxes 10](t10.md)\n- [Inbox](in.md)\n- [taxes 9](t9.md)\n\n## Trips\n\n- [Rome](rome.md)\n- [Japan](japan.md)\n",
            ),
            group(
                "b-work.md",
                "# Work\n\n- [Plan](plan.md)\n- [Budget](budget.md)\n",
            ),
            group("c-empty.md", "# Archive\n"),
        ],
        omitted: 0,
    }
}

fn names(library: &Library) -> Vec<&str> {
    library.groups.iter().map(|g| g.name.as_str()).collect()
}

/// Each group's notes, by title, in the order a tree lists them.
fn listed(library: &Library) -> Vec<Vec<String>> {
    let rows = tree::rows(library, &HashSet::new());
    let mut out: Vec<Vec<String>> = Vec::new();
    for row in rows {
        match row.kind {
            tree::Kind::Group => out.push(Vec::new()),
            tree::Kind::Note { .. } => out.last_mut().unwrap().push(row.label),
            _ => {}
        }
    }
    out
}

fn titles(text: &str) -> Vec<(String, Vec<String>)> {
    parse(text, Path::new("D:/lib"))
        .entries
        .into_iter()
        .map(|e| (e.title, e.sections))
        .collect()
}

fn t(title: &str, sections: &[&str]) -> (String, Vec<String>) {
    (
        title.to_string(),
        sections.iter().map(|s| (*s).to_string()).collect(),
    )
}

#[test]
fn each_sort_is_kept_by_its_word_and_read_back_in_any_case() {
    for sort in Sort::ALL {
        assert_eq!(Sort::from_key(sort.key()), Some(sort));
        assert_eq!(
            Sort::from_key(&format!("  {}\t", sort.key().to_uppercase())),
            Some(sort)
        );
        assert!(!sort.label().is_empty());
    }
    let words: HashSet<&str> = Sort::ALL.iter().map(|s| s.key()).collect();
    assert_eq!(words.len(), Sort::ALL.len());
    for nonsense in ["", "size", "manual sort", "\0"] {
        assert_eq!(Sort::from_key(nonsense), None, "{nonsense:?}");
    }
    assert_eq!(Sort::default(), Sort::Manual);
    assert_eq!(Sort::Changed.label(), "Last changed");
}

#[test]
fn a_library_with_no_order_file_reads_as_it_always_did() {
    let lib = library();
    let order = Order::default();
    assert_eq!(order.manual(&lib), [0, 1, 2]);
    assert_eq!(arranged(&lib, &order, &Times::default()), lib);
    let dir = scratch("none");
    assert_eq!(Order::read(&dir), Order::default());
    assert_eq!(Order::read(&dir.join("not there")), Order::default());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_order_file_is_written_and_read_back_whole() {
    let dir = scratch("file");
    let lib = library();
    let mut order = Order {
        sort: Sort::Opened,
        ..Order::default()
    };
    assert!(order.move_group(
        &lib,
        Path::new("D:/lib/c-empty.md"),
        Some(Path::new("D:/lib/a-personal.md"))
    ));
    order.write(&dir).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join(FILE)).unwrap(),
        "[library]\nsort=opened\ngroup=c-empty.md\ngroup=a-personal.md\ngroup=b-work.md\n"
    );
    assert_eq!(Order::read(&dir), order);
    // A file far larger than any written here is no order at all.
    std::fs::write(dir.join(FILE), "group=x.md\n".repeat(FILE_BYTES / 8)).unwrap();
    assert_eq!(Order::read(&dir), Order::default());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_order_file_with_lines_it_does_not_know_reads_without_them() {
    let order = Order::parse(
        "[library]\n\
         sort=size\n\
         sort= Changed \n\
         sort=name\n\
         group=b-work.md\n\
         group=sub/a-personal.md\n\
         group=B-WORK.md\n\
         group=\n\
         group=odd%25name=.md\n\
         just prose\n\
         other=c.md\n",
    );
    assert_eq!(order.sort, Sort::Changed, "the first sort it knows");
    let mut want = vec![PathBuf::from("b-work.md")];
    if !paths::NAMES_IGNORE_CASE {
        want.push(PathBuf::from("B-WORK.md"));
    }
    want.push(PathBuf::from("odd%name=.md"));
    assert_eq!(order.groups(), want.as_slice());
    assert_eq!(Order::parse(&order.to_text()), order);
    for nonsense in ["", "=", "sort", "group=..", "group=/", "\u{feff}sort=name"] {
        let o = Order::parse(nonsense);
        assert!(o.groups().is_empty(), "{nonsense:?}");
    }
    // A sort word with a byte-order mark before its key is not a key this file knows.
    assert_eq!(Order::parse("\u{feff}sort=name").sort, Sort::Manual);
    assert_eq!(Order::parse("sort=name").sort, Sort::Name);
}

#[test]
fn groups_named_in_the_order_come_first_and_one_added_later_comes_at_the_end() {
    let lib = library();
    let order = Order::parse("group=c-empty.md\ngroup=gone.md\ngroup=a-personal.md\n");
    assert_eq!(
        order.manual(&lib),
        [2, 0, 1],
        "work is not named: after the named ones"
    );
    let order =
        Order::parse("group=c-empty.md\ngroup=gone.md\ngroup=a-personal.md\ngroup=b-work.md\n");
    assert_eq!(order.manual(&lib), [2, 0, 1]);
    assert_eq!(
        names(&arranged(&lib, &order, &Times::default())),
        ["Archive", "Personal", "Work"]
    );
    // A new group file, in name order among the files, is listed after the ordered ones.
    let mut grown = lib.clone();
    grown.groups.insert(0, group("0-new.md", "# New\n"));
    assert_eq!(
        names(&arranged(&grown, &order, &Times::default())),
        ["Archive", "Personal", "Work", "New"]
    );
    let empty = Library::default();
    assert!(order.manual(&empty).is_empty());
    assert_eq!(arranged(&empty, &order, &Times::default()), empty);
}

#[test]
fn a_group_moves_before_another_or_to_the_end_and_a_move_to_where_it_is_changes_nothing() {
    let lib = library();
    let file = |name: &str| PathBuf::from(format!("D:/lib/{name}"));
    let mut order = Order::default();
    assert!(order.move_group(&lib, &file("a-personal.md"), None));
    assert_eq!(
        names(&arranged(&lib, &order, &Times::default())),
        ["Work", "Archive", "Personal"]
    );
    assert!(order.move_group(&lib, &file("c-empty.md"), Some(&file("b-work.md"))));
    assert_eq!(
        names(&arranged(&lib, &order, &Times::default())),
        ["Archive", "Work", "Personal"]
    );
    assert!(order.move_group(&lib, &file("a-personal.md"), Some(&file("c-empty.md"))));
    assert_eq!(
        names(&arranged(&lib, &order, &Times::default())),
        ["Personal", "Archive", "Work"]
    );
    let kept = order.clone();
    for (moved, before) in [
        ("a-personal.md", Some("a-personal.md")),
        ("a-personal.md", Some("c-empty.md")),
        ("b-work.md", None),
        ("gone.md", None),
        ("a-personal.md", Some("gone.md")),
    ] {
        let before = before.map(file);
        assert!(
            !order.move_group(&lib, &file(moved), before.as_deref()),
            "{moved} {before:?}"
        );
        assert_eq!(order, kept);
    }
    if paths::NAMES_IGNORE_CASE {
        assert!(order.move_group(&lib, &file("B-WORK.MD"), Some(&file("A-PERSONAL.md"))));
        assert_eq!(
            names(&arranged(&lib, &order, &Times::default())),
            ["Work", "Personal", "Archive"]
        );
    }
}

#[test]
fn moving_groups_at_random_keeps_every_group_once_and_puts_the_moved_one_where_it_was_dropped() {
    // Against a plain list moved by hand, with pseudo-random moves from a fixed seed.
    let mut lib = Library::default();
    for i in 0..7 {
        lib.groups
            .push(group(&format!("{i}.md"), &format!("# G{i}\n")));
    }
    let mut order = Order::default();
    let mut plain: Vec<usize> = (0..7).collect();
    let mut seed = 99u64;
    let mut next = |n: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % n
    };
    for _ in 0..300 {
        let moved = next(7);
        let before = next(8);
        let (file, to) = (
            lib.groups[moved].file.clone(),
            (before < 7).then(|| lib.groups[before].file.clone()),
        );
        let changed = order.move_group(&lib, &file, to.as_deref());
        let from = plain.iter().position(|&g| g == moved).unwrap();
        let mut expected = plain.clone();
        let g = expected.remove(from);
        let at = match before {
            7 => expected.len(),
            b => expected.iter().position(|&x| x == b).unwrap_or(from),
        };
        if before == moved {
            expected = plain.clone();
        } else {
            expected.insert(at, g);
        }
        assert_eq!(changed, expected != plain);
        plain = expected;
        assert_eq!(order.manual(&lib), plain);
    }
}

#[test]
fn the_name_sort_orders_groups_and_each_sections_notes_as_names_are_read() {
    let lib = library();
    let order = Order {
        sort: Sort::Name,
        ..Order::default()
    };
    let sorted = arranged(&lib, &order, &Times::default());
    assert_eq!(names(&sorted), ["Archive", "Personal", "Work"]);
    assert_eq!(
        listed(&sorted),
        [
            vec![],
            vec!["Inbox", "taxes 9", "taxes 10", "Japan", "Rome"],
            vec!["Budget", "Plan"],
        ]
    );
    // The sections are where they were written, and every note keeps its file line.
    let personal = &sorted.groups[1];
    assert_eq!(personal.sections, lib.groups[0].sections);
    let mut lines: Vec<usize> = personal.entries.iter().map(|e| e.line).collect();
    lines.sort_unstable();
    let mut before: Vec<usize> = lib.groups[0].entries.iter().map(|e| e.line).collect();
    before.sort_unstable();
    assert_eq!(lines, before);
}

/// Times for the notes of [`library`]: what each sort should find.
fn times() -> Times {
    let one = |changed: Option<u64>, created: Option<u64>, opened: Option<u64>| FileTimes {
        changed: changed.map(at),
        created: created.map(at),
        opened: opened.map(at),
    };
    let p = |name: &str| PathBuf::from(format!("D:/lib/{name}"));
    let mut notes = vec![
        (p("t10.md"), one(Some(500), Some(100), None)),
        (p("in.md"), one(Some(900), Some(300), Some(50))),
        (p("t9.md"), one(Some(700), Some(200), Some(70))),
        (p("rome.md"), one(None, None, None)),
        (p("japan.md"), one(Some(800), Some(400), Some(60))),
        (p("plan.md"), one(Some(950), Some(10), None)),
        (p("budget.md"), one(Some(100), Some(20), None)),
    ];
    if cfg!(windows) {
        for (path, _) in &mut notes {
            *path = PathBuf::from(path.to_string_lossy().replace('/', "\\"));
        }
    }
    Times::of(notes)
}

#[test]
fn the_time_sorts_put_the_newest_first_and_what_has_no_time_last() {
    let lib = library();
    let sort = |sort| {
        arranged(
            &lib,
            &Order {
                sort,
                ..Order::default()
            },
            &times(),
        )
    };
    let changed = sort(Sort::Changed);
    assert_eq!(
        names(&changed),
        ["Work", "Personal", "Archive"],
        "plan 950, inbox 900"
    );
    assert_eq!(
        listed(&changed),
        [
            vec!["Plan", "Budget"],
            vec!["Inbox", "taxes 9", "taxes 10", "Japan", "Rome"],
            vec![],
        ]
    );
    let created = sort(Sort::Created);
    assert_eq!(
        names(&created),
        ["Personal", "Work", "Archive"],
        "japan 400, budget 20"
    );
    assert_eq!(
        listed(&created),
        [
            vec!["Inbox", "taxes 9", "taxes 10", "Japan", "Rome"],
            vec!["Budget", "Plan"],
            vec![],
        ]
    );
    let opened = sort(Sort::Opened);
    assert_eq!(
        names(&opened),
        ["Personal", "Work", "Archive"],
        "nothing of Work was opened: it keeps its manual place after Personal"
    );
    assert_eq!(
        listed(&opened),
        [
            vec!["taxes 9", "Inbox", "taxes 10", "Japan", "Rome"],
            vec!["Plan", "Budget"],
            vec![],
        ],
        "never opened: after the others, in the order written"
    );
    // With no times at all the time sorts keep the manual order.
    for s in [Sort::Changed, Sort::Opened, Sort::Created] {
        let o = Order {
            sort: s,
            ..Order::default()
        };
        assert_eq!(arranged(&lib, &o, &Times::default()), lib, "{s:?}");
    }
}

#[test]
fn a_time_sort_that_ties_keeps_the_manual_order_of_the_groups() {
    let lib = library();
    let mut order = Order {
        sort: Sort::Changed,
        ..Order::default()
    };
    order.move_group(
        &lib,
        Path::new("D:/lib/c-empty.md"),
        Some(Path::new("D:/lib/b-work.md")),
    );
    // Archive has no notes and so no time: last, whatever its manual place.
    assert_eq!(
        names(&arranged(&lib, &order, &times())),
        ["Work", "Personal", "Archive"]
    );
    order.sort = Sort::Manual;
    assert_eq!(
        names(&arranged(&lib, &order, &times())),
        ["Personal", "Archive", "Work"]
    );
}

#[test]
fn a_note_moves_above_another_and_takes_its_section() {
    let text =
        "# Personal\n\n- [A](a.md)\n- [B](b.md)\n- [C](c.md)\n\n## Trips\n\n- [Rome](rome.md)\n";
    // C above A.
    let moved = move_note_before(text, 5, 3).unwrap();
    assert_eq!(
        titles(&moved),
        [t("C", &[]), t("A", &[]), t("B", &[]), t("Rome", &["Trips"])]
    );
    // A above Rome, into Trips; the line exactly as written.
    let moved = move_note_before(text, 3, 9).unwrap();
    assert_eq!(
        titles(&moved),
        [
            t("B", &[]),
            t("C", &[]),
            t("A", &["Trips"]),
            t("Rome", &["Trips"])
        ]
    );
    assert_eq!(
        moved,
        "# Personal\n\n- [B](b.md)\n- [C](c.md)\n\n## Trips\n\n- [A](a.md)\n- [Rome](rome.md)\n"
    );
    // Rome above B, out of Trips.
    assert_eq!(
        titles(&move_note_before(text, 9, 4).unwrap()),
        [t("A", &[]), t("Rome", &[]), t("B", &[]), t("C", &[])]
    );
}

#[test]
fn a_note_move_that_would_change_nothing_or_is_not_between_notes_is_refused() {
    let text = "# Personal\n\n- [A](a.md)\n- [B](b.md)\n\n```\n- [Code](code.md)\n```\n\n## Trips\nprose\n";
    for (line, before) in [
        (3, 3), // itself
        (3, 4), // already just above B
        (1, 3), // the heading is no note
        (3, 1), // nor as the place
        (3, 7), // a line in a fence is no note
        (7, 3),
        (3, 11), // prose
        (3, 0),
        (0, 3),
        (3, 99),
        (99, 3),
        (usize::MAX, 3),
    ] {
        assert_eq!(
            move_note_before(text, line, before),
            None,
            "{line} {before}"
        );
    }
    assert_eq!(move_note_before("", 1, 1), None);
    // B above A: the move the first refusal is not.
    assert!(move_note_before(text, 4, 3).is_some());
}

#[test]
fn a_note_move_keeps_the_files_line_endings_and_everything_else() {
    let text = "# P\r\n\r\nprose\r\n- [A](a.md)\r\n  * <D:/my notes/b.md>\r\n";
    let moved = move_note_before(text, 5, 4).unwrap();
    assert_eq!(
        moved,
        "# P\r\n\r\nprose\r\n  * <D:/my notes/b.md>\r\n- [A](a.md)\r\n"
    );
}

#[test]
fn moving_notes_at_random_keeps_every_line_and_puts_the_moved_note_above_its_place() {
    let text = "# G\n\n- [A](a.md)\n- [B](b.md)\nprose\n- [C](c.md)\n\n## S\n\n- [D](d.md)\n- [E](e.md)\n\n### T\n- [F](f.md)\n";
    let mut doc = text.to_string();
    let mut seed = 7u64;
    let mut next = |n: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % n
    };
    let sorted_lines = |s: &str| {
        let mut l: Vec<String> = s.lines().map(str::to_string).collect();
        l.sort();
        l
    };
    for _ in 0..400 {
        let count = doc.lines().count();
        let (line, before) = (next(count + 2), next(count + 2));
        let lines: Vec<&str> = doc.lines().collect();
        let is_note =
            |n: usize| n >= 1 && n <= lines.len() && library::note_line(lines[n - 1]).is_some();
        let Some(new) = move_note_before(&doc, line, before) else {
            assert!(
                !is_note(line) || !is_note(before) || line == before || line + 1 == before,
                "{line} {before} refused in\n{doc}"
            );
            continue;
        };
        assert!(is_note(line) && is_note(before) && line != before && line + 1 != before);
        assert_eq!(sorted_lines(&new), sorted_lines(&doc), "every line kept");
        let moved = lines[line - 1];
        let above = lines[before - 1];
        let new_lines: Vec<&str> = new.lines().collect();
        let i = new_lines.iter().position(|l| *l == moved).unwrap();
        assert_eq!(new_lines.get(i + 1), Some(&above));
        assert_eq!(parse(&new, Path::new("")).entries.len(), 6);
        doc = new;
    }
}

#[test]
fn a_note_from_another_group_is_written_above_a_note_with_its_list_marker() {
    let text = "# Work\n\n  * [Plan](plan.md)\n- [Budget](budget.md)\nD:/bare.md\n";
    let added = add_note_before(text, 3, "My note", Path::new("D:/my notes/n.md")).unwrap();
    assert_eq!(
        added,
        "# Work\n\n  * [My note](<D:/my notes/n.md>)\n  * [Plan](plan.md)\n- [Budget](budget.md)\nD:/bare.md\n"
    );
    let added = add_note_before(text, 5, "N", Path::new("n.md")).unwrap();
    assert_eq!(
        titles(&added),
        [t("Plan", &[]), t("Budget", &[]), t("N", &[]), t("", &[])],
        "a bare path has no marker to copy: a list item as add_note writes it"
    );
    assert!(added.contains("\n- [N](n.md)\nD:/bare.md\n"));
    for before in [0, 1, 2, 6, usize::MAX] {
        assert_eq!(
            add_note_before(text, before, "N", Path::new("n.md")),
            None,
            "{before}"
        );
    }
}

#[test]
fn a_drop_in_the_tree_moves_the_note_where_it_shows() {
    // From the rows a pane draws to the written file and back to the rows.
    let text = "# Personal\n\n- [A](a.md)\n- [B](b.md)\n\n## Trips\n\n- [Rome](rome.md)\n- [Japan](japan.md)\n";
    let lib = Library {
        dir: PathBuf::from("D:/lib"),
        groups: vec![group("p.md", text)],
        omitted: 0,
    };
    let rows = tree::rows(&lib, &HashSet::new());
    let line_of = |title: &str| {
        lib.groups[0]
            .entries
            .iter()
            .find(|e| e.title == title)
            .map(|e: &Entry| e.line)
            .unwrap()
    };
    let apply = |held: &str, at: usize| -> String {
        let spot = tree::note_drop(&rows, at).unwrap();
        match spot.before {
            Some(before) => move_note_before(text, line_of(held), before).unwrap(),
            None if spot.section.is_empty() => {
                library::move_note_in_group(text, line_of(held)).unwrap()
            }
            None => library::move_note(text, line_of(held), &spot.section).unwrap(),
        }
    };
    let shown = |text: &str| {
        let lib = Library {
            dir: PathBuf::from("D:/lib"),
            groups: vec![group("p.md", text)],
            omitted: 0,
        };
        listed(&lib).remove(0)
    };
    // Rows: Personal, A, B, Trips, Rome, Japan.
    assert_eq!(shown(&apply("Japan", 1)), ["Japan", "A", "B", "Rome"]);
    assert_eq!(shown(&apply("Japan", 3)), ["A", "B", "Japan", "Rome"]);
    assert_eq!(shown(&apply("A", 5)), ["B", "Rome", "A", "Japan"]);
    assert_eq!(shown(&apply("A", 6)), ["B", "Rome", "Japan", "A"]);
}

/// Release review, finding 3: a sort another app wrote since this app read the file is kept
/// when this app only moved a group, and the other way round; the plain write writes over it.
#[test]
fn a_merged_write_keeps_what_another_app_wrote_since_the_read() {
    let dir = scratch("merged");
    let lib = library();
    let file = |name: &str| PathBuf::from(format!("D:/lib/{name}"));
    Order::default().write(&dir).unwrap();

    // This app reads; the other app chooses a sort; this app moves a group and writes.
    let read = Order::read(&dir);
    let theirs = Order {
        sort: Sort::Name,
        ..Order::default()
    };
    theirs.write(&dir).unwrap();
    let mut mine = read.clone();
    assert!(mine.move_group(&lib, &file("c-empty.md"), Some(&file("a-personal.md"))));
    let written = mine.write_merged(&dir, &read).unwrap();
    assert_eq!(written.sort, Sort::Name, "their sort is kept");
    assert_eq!(written.groups(), mine.groups(), "and the move is written");
    assert_eq!(Order::read(&dir), written);

    // The other way: the other app moves a group, this app chooses a sort.
    let read = written;
    let mut theirs = read.clone();
    assert!(theirs.move_group(&lib, &file("b-work.md"), Some(&file("c-empty.md"))));
    theirs.write(&dir).unwrap();
    let mut mine = read.clone();
    mine.sort = Sort::Created;
    let written = mine.write_merged(&dir, &read).unwrap();
    assert_eq!(written.sort, Sort::Created);
    assert_eq!(
        written.groups(),
        theirs.groups(),
        "their order of groups is kept"
    );
    assert_eq!(Order::read(&dir), written);

    // Both chose a sort: the one written last is it. A sort chosen back to what was read is
    // a change from the last write, since the order written is the next `read`.
    let read = written;
    Order {
        sort: Sort::Opened,
        ..read.clone()
    }
    .write(&dir)
    .unwrap();
    let mut mine = read.clone();
    mine.sort = Sort::Manual;
    let read = mine.write_merged(&dir, &read).unwrap();
    assert_eq!(read.sort, Sort::Manual);
    mine.sort = Sort::Created;
    let read = mine.write_merged(&dir, &read).unwrap();
    mine.sort = Sort::Manual;
    assert_eq!(mine.write_merged(&dir, &read).unwrap().sort, Sort::Manual);
    assert_eq!(Order::read(&dir).sort, Sort::Manual);

    // Nothing changed on disk: the merged write is the plain write, byte for byte.
    let read = Order::read(&dir);
    let mut mine = read.clone();
    mine.sort = Sort::Changed;
    assert!(mine.move_group(&lib, &file("b-work.md"), None));
    assert_eq!(mine.write_merged(&dir, &read).unwrap(), mine);
    let merged = std::fs::read_to_string(dir.join(FILE)).unwrap();
    mine.write(&dir).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap(), merged);

    // No file: made new, from the default order. A file that is not ours: refused, as written.
    std::fs::remove_file(dir.join(FILE)).unwrap();
    assert_eq!(mine.write_merged(&dir, &Order::default()).unwrap(), mine);
    assert_eq!(Order::read(&dir), mine);
    std::fs::write(dir.join(FILE), "my own notes\n").unwrap();
    assert!(mine.write_merged(&dir, &read).is_err());
    assert_eq!(
        std::fs::read_to_string(dir.join(FILE)).unwrap(),
        "my own notes\n"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_merge_takes_each_part_from_the_one_who_changed_it() {
    let order = |sort, groups: &[&str]| Order {
        sort,
        groups: groups.iter().map(PathBuf::from).collect(),
    };
    let read = order(Sort::Manual, &["a.md", "b.md"]);
    let now = order(Sort::Name, &["b.md", "a.md"]);
    assert_eq!(read.merged(&read, &now), now, "no change of mine: theirs");
    let mine = order(Sort::Opened, &["a.md", "b.md"]);
    assert_eq!(
        mine.merged(&read, &now),
        order(Sort::Opened, &["b.md", "a.md"])
    );
    let mine = order(Sort::Manual, &[]);
    assert_eq!(mine.merged(&read, &now), order(Sort::Name, &[]));
    assert_eq!(mine.merged(&read, &read), mine, "nothing new on disk: mine");
}

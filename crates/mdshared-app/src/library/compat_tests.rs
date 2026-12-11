//! What this toolkit writes into a library folder for the sorts and the manual order, read by the
//! reader mdedit 1.7.1 and mdview 1.3.0 were built with ([`super::old_reader`], toolkit
//! `7613c96`): the same groups, and in each the same notes with the same titles, paths and
//! sections, only in the order dragged.

use super::old_reader;
use super::order::{self, Order, Sort};
use super::times::{self, Times};
use super::*;
use std::time::{Duration, UNIX_EPOCH};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mdshared-compat-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Each note as both readers give it: title, path and sections.
type Note = (String, PathBuf, Vec<String>);

/// The library files of `dir` as the old reader takes them, each with its notes.
fn old_read(dir: &Path) -> Vec<(PathBuf, Vec<Note>)> {
    old_reader::library_files(dir)
        .into_iter()
        .map(|file| {
            let text = std::fs::read_to_string(&file).unwrap();
            let notes = old_reader::parse(&text, dir)
                .entries
                .into_iter()
                .map(|e| (e.title, e.path, e.sections))
                .collect();
            (file, notes)
        })
        .collect()
}

/// The same, as this toolkit's reader gives it.
fn new_read(dir: &Path) -> Vec<(PathBuf, Vec<Note>)> {
    let library = read(dir);
    library
        .groups
        .into_iter()
        .map(|g| {
            let text = std::fs::read_to_string(&g.file).unwrap();
            let notes = parse(&text, dir)
                .entries
                .into_iter()
                .map(|e| (e.title, e.path, e.sections))
                .collect();
            (g.file, notes)
        })
        .collect()
}

fn sorted(mut notes: Vec<Note>) -> Vec<Note> {
    notes.sort();
    notes
}

#[test]
fn a_library_sorted_and_dragged_here_reads_the_same_in_mdedit_1_7_1_and_mdview_1_3_0() {
    let dir = scratch("dragged");
    let personal = dir.join("personal.md");
    let work = dir.join("work.md");
    std::fs::write(
        &personal,
        "# Personal\r\n\r\nhome: Personal\r\n\r\n- [Inbox](in.md)\r\n- [Later](<my notes/later.md>)\r\n\r\n## Trips\r\n\r\n- [Rome](rome.md)\r\n  * D:/trips/japan.md\r\n",
    )
    .unwrap();
    std::fs::write(
        &work,
        "# Work\n\n- [Plan](plan.md)\n- [Budget](budget.md)\n",
    )
    .unwrap();
    // The notes themselves need not be there: a `.md` file in the folder would be a group.
    let before_personal = sorted(old_read(&dir)[0].1.clone());
    let before_work = sorted(old_read(&dir)[1].1.clone());

    // Drags in the manual sort: Rome above Inbox (out of Trips), Later to the end of Trips, and
    // Budget from Work above the Japan line of Personal (written there, then taken from Work).
    let line = |file: &Path, title: &str| {
        let text = std::fs::read_to_string(file).unwrap();
        parse(&text, &dir)
            .entries
            .into_iter()
            .find(|e| e.title == title || e.path.ends_with(title))
            .map(|e| e.line)
            .unwrap()
    };
    let rewrite = |file: &Path, change: &dyn Fn(&str) -> Option<String>| {
        let text = std::fs::read_to_string(file).unwrap();
        std::fs::write(file, change(&text).unwrap()).unwrap();
    };
    let (rome, inbox) = (line(&personal, "Rome"), line(&personal, "Inbox"));
    rewrite(&personal, &|t| move_note_before(t, rome, inbox));
    let later = line(&personal, "Later");
    rewrite(&personal, &|t| move_note(t, later, &["Trips".to_string()]));
    let japan = line(&personal, "japan.md");
    rewrite(&personal, &|t| {
        add_note_before(t, japan, "Budget", Path::new("budget.md"))
    });
    let budget = line(&work, "Budget");
    rewrite(&work, &|t| remove_note(t, budget));

    // The groups' order and a sort, and opens: files of their own beside the groups.
    let library = read(&dir);
    let mut order = Order::default();
    order.sort = Sort::Opened;
    assert!(order.move_group(&library, &work, Some(&personal)));
    order.write(&dir).unwrap();
    let when = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    times::record_open(&dir, &dir.join("in.md"), when).unwrap();
    times::record_open(&dir, &dir.join("rome.md"), when + Duration::from_secs(60)).unwrap();
    assert!(dir.join(order::FILE).is_file());
    assert!(dir.join(times::OPENED_FILE).is_file());

    // The old reader: the same two groups, nothing more, and every note with what it had.
    let old = old_read(&dir);
    assert_eq!(
        old.iter().map(|(f, _)| f.clone()).collect::<Vec<_>>(),
        [personal.clone(), work.clone()],
        "the order and the log of opens are no groups to it"
    );
    let budget_note = before_work
        .iter()
        .find(|n| n.0 == "Budget")
        .cloned()
        .unwrap();
    let mut want_personal = before_personal.clone();
    want_personal.push(budget_note.clone());
    let mut want_work = before_work.clone();
    want_work.retain(|n| n.0 != "Budget");
    // Moved notes change their sections, as the drag says; titles and paths are kept.
    let strip = |notes: &[Note]| -> Vec<(String, PathBuf)> {
        let mut v: Vec<_> = notes
            .iter()
            .map(|(t, p, _)| (t.clone(), p.clone()))
            .collect();
        v.sort();
        v
    };
    assert_eq!(strip(&old[0].1), strip(&want_personal));
    assert_eq!(strip(&old[1].1), strip(&want_work));
    let sections: Vec<(&str, Vec<String>)> = old[0]
        .1
        .iter()
        .map(|(t, p, s)| {
            let name = if t.is_empty() {
                p.file_name().and_then(|n| n.to_str()).unwrap_or_default()
            } else {
                t.as_str()
            };
            (name, s.clone())
        })
        .collect();
    let trips = vec!["Trips".to_string()];
    assert_eq!(
        sections,
        [
            ("Rome", vec![]),
            ("Inbox", vec![]),
            ("Budget", trips.clone()),
            ("japan.md", trips.clone()),
            ("Later", trips.clone()),
        ],
        "in the order dragged"
    );

    // And this toolkit reads exactly what the old reader reads.
    assert_eq!(new_read(&dir), old);
    // The order kept beside them: Work dragged first, and the sort by last opened, which puts
    // Personal, whose notes were opened, first.
    let library = read(&dir);
    let kept = Order::read(&dir);
    assert_eq!(kept.sort, Sort::Opened);
    assert_eq!(library.groups[kept.manual(&library)[0]].file, work);
    let shown = order::arranged(&library, &kept, &Times::read(&library));
    assert_eq!(shown.groups[0].file, personal);
    assert_eq!(shown.groups[0].entries[0].title, "Rome", "opened last");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_old_reader_is_the_one_this_toolkit_still_has() {
    // Every library file of the tests of this module, read by both: the copy is the reader as it
    // was, and the reader now has not moved from it.
    let base = Path::new("/lib");
    for text in [
        "# G\n\n- [A](a.md)\n\n## S\n\n### T\n\n- <b c.md>\n```\n- [X](x.md)\n```\nhome: H\n",
        "plain prose\n- a sentence in a list\n- D:\\x\\y.md\n* [T](<a%20b.md>)\n",
        "",
        "# \n## \n#### deep\n- [](e.md)\n",
    ] {
        let old: Vec<Note> = old_reader::parse(text, base)
            .entries
            .into_iter()
            .map(|e| (e.title, e.path, e.sections))
            .collect();
        let new: Vec<Note> = parse(text, base)
            .entries
            .into_iter()
            .map(|e| (e.title, e.path, e.sections))
            .collect();
        assert_eq!(new, old, "{text:?}");
        assert_eq!(
            parse(text, base).sections,
            old_reader::parse(text, base).sections
        );
    }
}

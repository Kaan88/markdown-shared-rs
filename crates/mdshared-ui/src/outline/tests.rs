//! Tests of the outline: the rows it flattens to, late children, the keys, every change to
//! the tree with a selection in the way, and a run of pseudo-random changes checked against a
//! plain recursive flattening.

use super::*;

type Tree = Outline<&'static str>;

fn leaf(id: &'static str) -> Node<&'static str> {
    Node::leaf(id)
}

fn branch(id: &'static str) -> Node<&'static str> {
    Node::branch(id)
}

/// Two accounts. `work` has been listed: an inbox, sent mail and an archive of two years.
/// `home` has not been listed yet.
fn mail() -> Tree {
    let mut o = Outline::new();
    assert!(o.set_children(None, [branch("work"), branch("home")]));
    assert!(o.set_children(
        Some(&"work"),
        [leaf("inbox"), leaf("sent"), branch("archive")]
    ));
    assert!(o.set_children(Some(&"archive"), [leaf("2024"), leaf("2025")]));
    o
}

/// The same with everything under `work` open: work, inbox, sent, archive, 2024, 2025, home.
fn open_mail() -> Tree {
    let mut o = mail();
    assert!(o.expand_all(&"work"));
    o
}

/// The rows as text: indented by depth, `+` closed, `-` open, `~` open and waiting, `.` no
/// children, and ` <` after the selected one.
fn show(o: &Tree) -> Vec<String> {
    let line = |r: &Row<&str>| {
        let mark = match (r.loading, r.expanded, r.has_children) {
            (true, _, _) => '~',
            (_, true, _) => '-',
            (_, _, true) => '+',
            _ => '.',
        };
        let sel = if o.selected() == Some(&r.id) {
            " <"
        } else {
            ""
        };
        format!("{}{mark}{}{sel}", "  ".repeat(r.depth), r.id)
    };
    o.visible().iter().map(line).collect()
}

/// The flattening done the plain way, by recursion over the public questions.
fn plain<K: Clone + Eq + Hash>(o: &Outline<K>, parent: Option<&K>, depth: usize) -> Vec<Row<K>> {
    let mut out = Vec::new();
    let kids = o.children(parent);
    for (i, k) in kids.iter().enumerate() {
        out.push(Row {
            id: k.clone(),
            depth,
            has_children: o.has_children(k),
            expanded: o.is_expanded(k),
            is_last: i + 1 == kids.len(),
            loading: o.is_expanded(k) && o.awaits_children(k),
        });
        if o.is_expanded(k) {
            out.extend(plain(o, Some(k), depth + 1));
        }
    }
    out
}

/// What must hold after any call: the tree is a forest that holds every node once, the rows
/// are the plain flattening, and the selection is a row.
fn check<K: Clone + Eq + Hash + std::fmt::Debug>(o: &Outline<K>) {
    let mut seen = HashSet::new();
    let mut stack: Vec<(Option<&K>, &K)> = o.children(None).iter().map(|k| (None, k)).collect();
    while let Some((parent, k)) = stack.pop() {
        assert!(seen.insert(k.clone()), "{k:?} is in the tree twice");
        assert_eq!(o.parent(k), parent, "the parent of {k:?}");
        assert!(o.contains(k));
        stack.extend(o.children(Some(k)).iter().map(|c| (Some(k), c)));
    }
    assert_eq!(seen.len(), o.len(), "a node is not under any root");
    assert_eq!(o.is_empty(), o.visible().is_empty());
    assert_eq!(o.visible(), plain(o, None, 0));
    for (i, row) in o.visible().iter().enumerate() {
        assert_eq!(o.index_of(&row.id), Some(i));
        assert!(row.has_children || !row.expanded);
    }
    for id in &seen {
        if o.index_of(id).is_none() {
            let hidden = o
                .parent(id)
                .is_some_and(|p| o.index_of(p).is_none() || !o.is_expanded(p));
            assert!(hidden, "{id:?} should be a row");
        }
    }
    if let Some(sel) = o.selected() {
        assert!(o.index_of(sel).is_some(), "the selection {sel:?} is no row");
        assert_eq!(o.selected_index(), o.index_of(sel));
    } else {
        assert_eq!(o.selected_index(), None);
    }
    let loading = o.visible().iter().filter(|r| r.loading);
    assert_eq!(
        o.wanted(),
        loading.map(|r| r.id.clone()).collect::<Vec<_>>()
    );
    for id in o.expanded() {
        assert!(o.is_expanded(&id));
    }
}

#[test]
fn the_rows_are_the_open_nodes_in_order_with_their_depth() {
    let mut o = mail();
    assert_eq!(show(&o), ["+work", "+home"]);
    assert_eq!((o.len(), o.is_empty()), (7, false));
    assert!(o.expand(&"work"));
    assert_eq!(
        show(&o),
        ["-work", "  .inbox", "  .sent", "  +archive", "+home"]
    );
    assert!(o.expand(&"archive"));
    assert_eq!(
        show(&o),
        [
            "-work",
            "  .inbox",
            "  .sent",
            "  -archive",
            "    .2024",
            "    .2025",
            "+home"
        ]
    );
    let last: Vec<bool> = o.visible().iter().map(|r| r.is_last).collect();
    assert_eq!(last, [false, false, false, true, false, true, true]);
    assert_eq!(o.index_of(&"2025"), Some(5));
    assert_eq!(o.children(None), ["work", "home"]);
    assert_eq!(o.children(Some(&"archive")), ["2024", "2025"]);
    assert_eq!(o.parent(&"2024"), Some(&"archive"));
    assert_eq!(o.parent(&"work"), None);
    assert!(o.is_within(&"2024", &"work") && o.is_within(&"work", &"work"));
    assert!(!o.is_within(&"work", &"2024") && !o.is_within(&"2024", &"home"));
    assert_eq!(o.expanded(), ["work", "archive"]);
    check(&o);
    // A node is made as it was asked for.
    assert!(branch("a").claims_children() && !leaf("a").claims_children());
    assert_eq!(leaf("a").id(), &"a");
    o.clear();
    assert!(o.is_empty() && o.visible().is_empty() && o.selected().is_none());
}

#[test]
fn a_node_that_claims_children_opens_before_it_has_them_and_is_wanted_until_answered() {
    let mut o: Tree = Outline::default();
    o.set_children(None, [branch("work")]);
    assert!(o.has_children(&"work") && o.awaits_children(&"work"));
    assert!(o.children(Some(&"work")).is_empty());
    assert!(o.wanted().is_empty(), "closed, nothing is wanted");
    assert!(o.expand(&"work"));
    assert_eq!(show(&o), ["~work"]);
    assert_eq!(o.wanted(), ["work"]);
    assert!(!o.expand(&"work"), "it is open already");
    assert_eq!(o.wanted(), ["work"], "a question, not a queue");
    // The listing arrives.
    assert!(o.set_children(Some(&"work"), [branch("archive"), leaf("inbox")]));
    assert_eq!(show(&o), ["-work", "  +archive", "  .inbox"]);
    assert!(o.wanted().is_empty() && !o.awaits_children(&"work"));
    // Opened under a closed node: not wanted until that one opens.
    assert!(o.collapse(&"work"));
    assert!(o.expand(&"archive"));
    assert_eq!(show(&o), ["+work"]);
    assert!(o.wanted().is_empty());
    assert!(o.expand(&"work"));
    assert_eq!(show(&o), ["-work", "  ~archive", "  .inbox"]);
    assert_eq!(o.wanted(), ["archive"]);
    // Answered with nothing: no chevron, and it cannot be opened.
    assert!(o.set_children(Some(&"archive"), []));
    assert_eq!(show(&o), ["-work", "  .archive", "  .inbox"]);
    assert!(!o.is_expanded(&"archive") && !o.expand(&"archive"));
    assert!(o.expanded() == ["work"]);
    // Given a child later, it is open as it was left.
    assert!(o.insert(Some(&"archive"), 0, leaf("2024")));
    assert_eq!(show(&o), ["-work", "  -archive", "    .2024", "  .inbox"]);
    // Listed again as a branch, an answered node does not wait again.
    assert!(o.set_children(None, [branch("work")]));
    assert!(!o.awaits_children(&"work") && o.wanted().is_empty());
    check(&o);
}

#[test]
fn the_keys_move_as_in_a_windows_tree_view() {
    let mut o = mail();
    for key in [Key::Left, Key::Right, Key::ExpandAll] {
        assert!(!o.key(key, 4), "nothing selected: {key:?}");
    }
    assert!(o.key(Key::Down, 4));
    assert_eq!(o.selected(), Some(&"work"));
    assert!(o.key(Key::Right, 4), "a closed node opens");
    assert_eq!(show(&o)[0], "-work <");
    assert!(o.key(Key::Right, 4), "an open one gives its first child");
    assert_eq!(o.selected(), Some(&"inbox"));
    assert!(!o.key(Key::Right, 4), "nothing under a leaf");
    assert!(o.key(Key::Down, 4) && o.key(Key::Down, 4));
    assert_eq!(o.selected(), Some(&"archive"));
    assert!(o.key(Key::Right, 4) && o.key(Key::Right, 4));
    assert_eq!(o.selected(), Some(&"2024"));
    assert!(o.key(Key::Left, 4), "a leaf gives its parent");
    assert_eq!(o.selected(), Some(&"archive"));
    assert!(o.key(Key::Left, 4), "an open node closes");
    assert_eq!(
        (o.selected(), o.is_expanded(&"archive")),
        (Some(&"archive"), false)
    );
    assert!(o.key(Key::Left, 4), "a closed one gives its parent");
    assert_eq!(o.selected(), Some(&"work"));
    assert!(o.key(Key::Left, 4));
    assert_eq!(show(&o), ["+work <", "+home"]);
    assert!(!o.key(Key::Left, 4), "a closed root has nowhere to go");
    assert!(
        !o.key(Key::Home, 4) && !o.key(Key::Up, 4),
        "it is the first"
    );
    assert!(o.key(Key::End, 4));
    assert_eq!(o.selected(), Some(&"home"));
    assert!(
        !o.key(Key::Down, 4) && !o.key(Key::End, 4),
        "it is the last"
    );
    // A node that waits for its children opens, is wanted, and has no child to go to.
    assert!(o.key(Key::Right, 4));
    assert_eq!(o.wanted(), ["home"]);
    assert!(!o.key(Key::Right, 4));
    check(&o);

    // Pages: seven rows, three at a time; a page of nothing is a page of one.
    let mut o = open_mail();
    assert_eq!(o.select(&"work"), Some(0));
    assert!(o.key(Key::PageDown, 3));
    assert_eq!(o.selected(), Some(&"archive"));
    assert!(o.key(Key::PageDown, 3));
    assert_eq!(o.selected(), Some(&"home"));
    assert!(!o.key(Key::PageDown, 3));
    assert!(o.key(Key::PageUp, 0));
    assert_eq!(o.selected(), Some(&"2025"));
    assert!(o.key(Key::PageUp, 3));
    assert_eq!(o.selected(), Some(&"sent"));
    assert!(o.key(Key::Home, 3));
    assert_eq!(o.selected(), Some(&"work"));
    // With nothing selected the backward keys start at the last row.
    o.deselect();
    assert!(o.key(Key::Up, 3));
    assert_eq!(o.selected(), Some(&"home"));

    // The star opens everything under the selection, and only that.
    let mut o = mail();
    o.select(&"work");
    assert!(o.key(Key::ExpandAll, 1));
    assert_eq!(
        show(&o),
        [
            "-work <",
            "  .inbox",
            "  .sent",
            "  -archive",
            "    .2024",
            "    .2025",
            "+home"
        ]
    );
    assert!(!o.key(Key::ExpandAll, 1), "all open already");
    o.select(&"inbox");
    assert!(!o.key(Key::ExpandAll, 1), "nothing under a leaf");
    // An empty tree takes every key and does nothing.
    let mut none: Tree = Outline::new();
    for key in [
        Key::Up,
        Key::Down,
        Key::Home,
        Key::End,
        Key::PageUp,
        Key::PageDown,
        Key::Left,
        Key::Right,
        Key::ExpandAll,
    ] {
        assert!(!none.key(key, 0), "{key:?}");
    }
    assert_eq!(none.selected(), None);
}

#[test]
fn closing_a_node_keeps_what_was_open_under_it_and_takes_a_selection_inside_it() {
    let mut o = open_mail();
    assert_eq!(o.select(&"2025"), Some(5));
    assert!(o.collapse(&"work"));
    assert_eq!(show(&o), ["+work <", "+home"]);
    assert!(!o.collapse(&"work") && !o.collapse(&"nope") && !o.collapse(&"inbox"));
    assert!(o.toggle(&"work"));
    assert_eq!(o.visible().len(), 7, "the archive is open as it was left");
    assert!(o.is_expanded(&"archive"));
    assert!(o.toggle(&"archive"));
    assert_eq!(o.visible().len(), 5);
    assert!(!o.toggle(&"inbox") && !o.toggle(&"nope"));
    // A selection that is not inside stays.
    o.select(&"home");
    o.collapse(&"work");
    assert_eq!(o.selected(), Some(&"home"));
    check(&o);
}

#[test]
fn revealing_and_selecting_open_the_ancestors() {
    let mut o = mail();
    assert_eq!(o.index_of(&"2025"), None);
    assert_eq!(o.reveal(&"2025"), Some(5));
    assert_eq!(o.expanded(), ["work", "archive"]);
    assert_eq!(o.selected(), None, "revealing selects nothing");
    assert_eq!(o.reveal(&"work"), Some(0));
    assert_eq!(o.reveal(&"nope"), None);
    let mut o = mail();
    assert_eq!(o.select(&"2024"), Some(4));
    assert_eq!((o.selected(), o.selected_index()), (Some(&"2024"), Some(4)));
    assert_eq!(o.select(&"nope"), None);
    assert_eq!(o.selected(), Some(&"2024"), "an unknown id changes nothing");
    assert!(o.deselect() && !o.deselect());
    assert_eq!(o.selected_index(), None);
    check(&o);
}

#[test]
fn a_listing_read_again_keeps_what_stays_drops_what_went_and_takes_what_moved() {
    let mut o = open_mail();
    o.select(&"2024");
    // `sent` is gone, `drafts` is new; the parent itself and a second `inbox` are skipped.
    assert!(o.set_children(
        Some(&"work"),
        [
            leaf("drafts"),
            branch("archive"),
            leaf("inbox"),
            leaf("inbox"),
            leaf("work")
        ],
    ));
    assert_eq!(
        show(&o),
        [
            "-work",
            "  .drafts",
            "  -archive",
            "    .2024 <",
            "    .2025",
            "  .inbox",
            "+home"
        ]
    );
    assert!(!o.contains(&"sent") && !o.awaits_children(&"archive"));
    check(&o);
    // The selected folder goes: the row above it takes the selection.
    o.select(&"2025");
    assert!(o.set_children(Some(&"archive"), [leaf("2024")]));
    assert_eq!(o.selected(), Some(&"2024"));
    // Its parent and the row above that go too: the nearest row above that is still there.
    assert!(o.set_children(Some(&"work"), [leaf("inbox")]));
    assert_eq!(show(&o), ["-work <", "  .inbox", "+home"]);
    assert_eq!(o.len(), 3);
    assert!(!o.contains(&"2024") && !o.is_expanded(&"archive"));
    check(&o);

    // Children that were elsewhere move here with what they hold.
    let mut o = open_mail();
    assert!(o.set_children(Some(&"home"), [leaf("archive"), leaf("sent")]));
    assert_eq!(o.children(Some(&"work")), ["inbox"]);
    assert_eq!(o.children(Some(&"home")), ["archive", "sent"]);
    assert_eq!(o.parent(&"archive"), Some(&"home"));
    assert_eq!(o.children(Some(&"archive")), ["2024", "2025"]);
    assert_eq!(show(&o), ["-work", "  .inbox", "+home"]);
    check(&o);
    // One that was under a dropped sibling survives the sibling.
    let mut o = mail();
    assert!(o.set_children(Some(&"work"), [leaf("2024")]));
    assert_eq!(o.children(Some(&"work")), ["2024"]);
    assert!(!o.contains(&"archive") && !o.contains(&"2025"));
    assert_eq!(o.len(), 3);
    check(&o);
    // An ancestor cannot become a child: it is skipped, the rest is taken.
    let mut o = mail();
    assert!(o.set_children(Some(&"archive"), [leaf("work"), leaf("x")]));
    assert_eq!(o.children(Some(&"archive")), ["x"]);
    assert_eq!(o.parent(&"work"), None);
    check(&o);
    // A parent that is not there: nothing.
    assert!(!o.set_children(Some(&"nope"), [leaf("a")]));
    assert!(!o.contains(&"a"));
    // New roots: everything else goes, and the selection with it.
    o.select(&"x");
    assert!(o.set_children(None, [leaf("only")]));
    assert_eq!((show(&o), o.len()), (vec![".only <".to_string()], 1));
    assert!(o.set_children(None, []));
    assert!(o.is_empty() && o.selected().is_none() && o.expanded().is_empty());
    check(&o);
}

#[test]
fn removing_the_selection_moves_it_to_the_row_above_or_the_parent() {
    let mut o = open_mail();
    o.select(&"sent");
    assert!(o.remove(&"sent"));
    assert_eq!(o.selected(), Some(&"inbox"), "the row above");
    assert!(o.remove(&"inbox"));
    assert_eq!(
        o.selected(),
        Some(&"work"),
        "the first child goes: the parent"
    );
    // Removed from above: the selection is inside what goes.
    o.select(&"2025");
    assert!(o.remove(&"archive"));
    assert_eq!(show(&o), [".work <", "+home"]);
    assert_eq!(o.len(), 2);
    assert!(!o.contains(&"2024") && o.expanded().is_empty());
    // The first row goes: the row that is first now.
    assert!(o.remove(&"work"));
    assert_eq!(o.selected(), Some(&"home"));
    assert!(o.remove(&"home"));
    assert!(o.is_empty() && o.selected().is_none());
    assert!(!o.remove(&"home"), "it is not there");
    check(&o);
    // A selection elsewhere does not move.
    let mut o = open_mail();
    o.select(&"home");
    assert!(o.remove(&"work"));
    assert_eq!(show(&o), ["+home <"]);
    check(&o);
}

#[test]
fn a_rename_changes_the_id_and_nothing_else() {
    let mut o = open_mail();
    o.select(&"archive");
    let before = show(&o);
    assert!(o.rename(&"archive", "old"));
    assert_eq!(o.children(Some(&"work")), ["inbox", "sent", "old"]);
    assert_eq!(o.parent(&"2024"), Some(&"old"));
    assert!(o.is_expanded(&"old") && !o.contains(&"archive"));
    assert_eq!(o.selected(), Some(&"old"));
    let after: Vec<String> = show(&o)
        .iter()
        .map(|l| l.replace("old", "archive"))
        .collect();
    assert_eq!(after, before);
    assert!(!o.rename(&"old", "inbox"), "the new id is taken");
    assert!(!o.rename(&"old", "old") && !o.rename(&"nope", "x"));
    assert!(o.rename(&"work", "job"));
    assert_eq!(o.children(None), ["job", "home"]);
    assert_eq!(o.parent(&"inbox"), Some(&"job"));
    assert_eq!(o.expanded(), ["job", "old"]);
    check(&o);
}

#[test]
fn a_node_moves_with_what_is_under_it_but_never_into_itself() {
    let mut o = open_mail();
    let before = show(&o);
    assert!(!o.move_to(&"work", Some(&"work"), 0), "into itself");
    assert!(!o.move_to(&"work", Some(&"archive"), 0), "into its child");
    assert!(!o.move_to(&"work", Some(&"2025"), 0), "into its grandchild");
    assert!(!o.move_to(&"nope", None, 0) && !o.move_to(&"sent", Some(&"nope"), 0));
    assert_eq!(show(&o), before);
    check(&o);
    // Under a closed node: the selection that went with it is that node's now.
    o.select(&"2025");
    assert!(o.move_to(&"archive", Some(&"home"), 0));
    assert_eq!(show(&o), ["-work", "  .inbox", "  .sent", "+home <"]);
    assert_eq!(o.parent(&"archive"), Some(&"home"));
    // The new parent still waits for its own listing, and shows what it has meanwhile.
    assert!(o.expand(&"home"));
    assert_eq!(
        show(&o)[3..],
        ["~home <", "  -archive", "    .2024", "    .2025"]
    );
    assert_eq!(o.wanted(), ["home"]);
    // Within one parent it is a reordering; the index counts the other siblings.
    assert!(o.move_to(&"sent", Some(&"work"), 0));
    assert_eq!(o.children(Some(&"work")), ["sent", "inbox"]);
    assert!(o.move_to(&"sent", Some(&"work"), 99));
    assert_eq!(o.children(Some(&"work")), ["inbox", "sent"]);
    assert!(o.move_to(&"inbox", Some(&"work"), 1));
    assert_eq!(o.children(Some(&"work")), ["sent", "inbox"]);
    // To the roots.
    assert!(o.move_to(&"inbox", None, 1));
    assert_eq!(o.children(None), ["work", "inbox", "home"]);
    assert_eq!(o.parent(&"inbox"), None);
    check(&o);
}

#[test]
fn one_node_is_added_where_it_is_asked_for() {
    let mut o: Tree = Outline::new();
    assert!(o.insert(None, 0, leaf("b")));
    assert!(o.insert(None, 0, leaf("a")));
    assert!(o.insert(None, 99, branch("c")));
    assert_eq!(show(&o), [".a", ".b", "+c"]);
    assert!(o.insert(Some(&"a"), 0, leaf("a1")));
    assert!(o.has_children(&"a") && !o.awaits_children(&"a"));
    assert!(!o.insert(None, 0, leaf("a1")), "the id is taken");
    assert!(!o.insert(Some(&"nope"), 0, leaf("z")));
    assert!(!o.contains(&"z"));
    // A folder made under one that has not been listed: it still waits for the listing.
    assert!(o.insert(Some(&"c"), 0, leaf("c1")));
    assert!(o.awaits_children(&"c"));
    assert_eq!(o.len(), 5);
    check(&o);
}

#[test]
fn the_row_geometry_is_that_of_rows() {
    let o = open_mail();
    let area = Rect::new(10.0, 100.0, 200.0, 60.0);
    let rows = o.rows(20.0, 60.0, 30.0);
    assert_eq!(
        rows,
        Rows {
            scroll: 30.0,
            ..Rows::new(20.0, 60.0, 7)
        }
    );
    assert_eq!(rows.visible(), 1..5);
    assert_eq!(o.row_at(area, 20.0, 30.0, 15.0, 100.0), Some(1));
    assert_eq!(
        o.rect(area, 20.0, 30.0, 2),
        Some(Rect::new(10.0, 110.0, 200.0, 20.0))
    );
    for y in 90..170 {
        for x in [5.0, 15.0, 215.0] {
            let y = y as f32;
            assert_eq!(o.row_at(area, 20.0, 30.0, x, y), rows.row_at(area, x, y));
            // The row a point falls in is the row whose rectangle holds the point.
            if let Some(i) = o.row_at(area, 20.0, 30.0, x, y) {
                assert!(o.rect(area, 20.0, 30.0, i).unwrap().contains(x, y));
            }
        }
    }
    assert_eq!(
        o.rect(area, 20.0, 30.0, 6).map(|r| r.y),
        Some(190.0),
        "off screen too"
    );
    assert_eq!(o.rect(area, 20.0, 30.0, 7), None, "past the last row");
    // Sizes that are not numbers: no row, no rectangle, no panic.
    let nan = f32::NAN;
    assert_eq!(o.row_at(area, nan, 0.0, 15.0, 110.0), None);
    assert_eq!(o.row_at(area, 20.0, f32::INFINITY, 15.0, 110.0), None);
    assert_eq!(o.row_at(area, 0.0, 0.0, 15.0, 110.0), None);
    assert_eq!(o.row_at(area, 20.0, 0.0, nan, nan), None);
    assert_eq!(
        o.row_at(Rect::new(nan, nan, nan, nan), 20.0, 0.0, 15.0, 110.0),
        None
    );
    assert_eq!(o.rect(area, nan, 0.0, 0), None);
    assert_eq!(o.rect(area, 20.0, nan, 0), None);
    let odd = o.rows(nan, f32::INFINITY, f32::NEG_INFINITY);
    assert_eq!(odd, Rows::new(0.0, 0.0, 7));
    assert_eq!((odd.visible(), odd.reveal(3), odd.page()), (0..0, 0.0, 1));
    // An empty tree.
    let none: Tree = Outline::new();
    assert_eq!(none.rows(20.0, 60.0, 0.0).visible(), 0..0);
    assert_eq!(none.row_at(area, 20.0, 0.0, 15.0, 110.0), None);
    assert_eq!(none.rect(area, 20.0, 0.0, 0), None);
}

#[test]
fn ids_the_tree_does_not_hold_are_ignored_everywhere() {
    for mut o in [Outline::new(), open_mail()] {
        o.select(&"inbox");
        let before = (show(&o), o.len(), o.expanded());
        assert!(!o.contains(&"nope") && o.parent(&"nope").is_none());
        assert!(o.children(Some(&"nope")).is_empty());
        assert!(!o.has_children(&"nope") && !o.awaits_children(&"nope"));
        assert!(!o.is_expanded(&"nope") && o.index_of(&"nope").is_none());
        assert!(!o.is_within(&"nope", &"nope") && !o.is_within(&"nope", &"work"));
        assert!(!o.expand(&"nope") && !o.collapse(&"nope") && !o.toggle(&"nope"));
        assert!(!o.expand_all(&"nope"));
        assert!(o.reveal(&"nope").is_none() && o.select(&"nope").is_none());
        assert!(!o.set_children(Some(&"nope"), [leaf("q")]));
        assert!(!o.insert(Some(&"nope"), 0, leaf("q")));
        assert!(!o.remove(&"nope") && !o.rename(&"nope", "q"));
        assert!(!o.move_to(&"nope", None, 0));
        assert_eq!((show(&o), o.len(), o.expanded()), before);
        check(&o);
    }
}

#[test]
fn a_very_deep_chain_is_walked_without_running_out_of_stack() {
    const DEEP: u32 = 50_000;
    let mut o: Outline<u32> = Outline::new();
    assert!(o.insert(None, 0, Node::leaf(0)));
    for i in 1..DEEP {
        assert!(o.insert(Some(&(i - 1)), 0, Node::leaf(i)));
    }
    assert_eq!(o.visible().len(), 1);
    assert!(o.is_within(&(DEEP - 1), &0));
    assert!(
        !o.move_to(&0, Some(&(DEEP - 1)), 0),
        "the root under its last leaf"
    );
    assert_eq!(o.select(&(DEEP - 1)), Some(DEEP as usize - 1));
    assert_eq!(o.visible().len(), DEEP as usize);
    assert_eq!(o.visible()[DEEP as usize - 1].depth, DEEP as usize - 1);
    assert_eq!(o.expanded().len(), DEEP as usize - 1);
    assert!(o.collapse(&0));
    assert_eq!(o.selected(), Some(&0));
    assert!(o.expand_all(&0) || o.visible().len() == DEEP as usize);
    assert!(o.remove(&1));
    assert_eq!((o.len(), o.visible().len()), (1, 1));
}

#[test]
fn any_run_of_changes_leaves_a_forest_whose_rows_are_the_plain_flattening() {
    let mut seed = 0x9e37_79b9u32;
    let mut next = move |below: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) % below
    };
    let keys = [
        Key::Up,
        Key::Down,
        Key::Home,
        Key::End,
        Key::PageUp,
        Key::PageDown,
        Key::Left,
        Key::Right,
        Key::ExpandAll,
    ];
    let mut o: Outline<u32> = Outline::new();
    for step in 0..6000 {
        // Fourteen ids, so that most of them are in the tree and many calls are refused.
        let id = next(14);
        let other = next(14);
        let parent = (next(4) > 0).then_some(other);
        let node = |id: u32| {
            if id.is_multiple_of(3) {
                Node::branch(id)
            } else {
                Node::leaf(id)
            }
        };
        let (len, sel) = (o.len(), o.selected().copied());
        match next(13) {
            0 | 1 => {
                let took = o.insert(parent.as_ref(), next(4) as usize, node(id));
                assert_eq!(o.len(), len + usize::from(took));
            }
            2 => {
                let known = o.contains(&id);
                assert_eq!(o.remove(&id), known);
                assert!(!o.contains(&id) && o.len() <= len);
            }
            3 | 4 => {
                let into_itself = parent.is_some_and(|p| o.is_within(&p, &id));
                let moved = o.move_to(&id, parent.as_ref(), next(4) as usize);
                assert!(!(moved && into_itself), "step {step}: a cycle was let in");
                assert_eq!(o.len(), len);
                if moved {
                    assert_eq!(o.parent(&id), parent.as_ref());
                }
            }
            5 => {
                let list: Vec<Node<u32>> = (0..next(5)).map(|_| node(next(14))).collect();
                let ids: Vec<u32> = list.iter().map(|n| *n.id()).collect();
                if o.set_children(parent.as_ref(), list) {
                    for child in o.children(parent.as_ref()) {
                        assert!(ids.contains(child));
                    }
                }
            }
            6 => {
                let fits = o.contains(&id) && !o.contains(&(other + 100));
                assert_eq!(o.rename(&id, other + 100), fits);
                // And back, so that the ids stay few.
                if fits {
                    assert!(o.rename(&(other + 100), id));
                }
                assert_eq!((o.len(), o.selected().copied()), (len, sel));
            }
            7 => {
                o.expand(&id);
            }
            8 => {
                o.toggle(&id);
            }
            9 => {
                o.expand_all(&id);
            }
            10 => {
                assert_eq!(o.select(&id).is_some(), o.contains(&id));
            }
            11 => {
                assert_eq!(o.reveal(&id).is_some(), o.contains(&id));
            }
            _ => {
                let before = (o.visible().to_vec(), o.selected().copied());
                let changed = o.key(keys[next(9) as usize], next(4) as usize);
                let now = (o.visible().to_vec(), o.selected().copied());
                assert_eq!(changed, before != now, "step {step}");
            }
        }
        check(&o);
        if sel.is_some() && !o.is_empty() {
            assert!(
                o.selected().is_some(),
                "step {step}: the selection was lost"
            );
        }
    }
}

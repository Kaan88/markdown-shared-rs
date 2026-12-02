//! Tests of a cascade whose menus hold rich rows ([`Cascade::new_marked`]): the geometry of a
//! submenu beside a two-line row, the keys over headings, the ids of danger and multi-check rows,
//! and that a cascade of plain nodes is what it was. The sheet:
//! `cargo test -p mdshared-ui cascade_marked_sheet -- --ignored`, then open
//! target/specimen/cascade-marked-*.png.

use super::*;
use crate::gfx::{Face, Gfx};
use crate::menu::{Lead, MarkedItem};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const AREA: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);
const RED: [u8; 3] = [0xd1, 0x34, 0x38];
const GREEN: [u8; 3] = [0x10, 0x7c, 0x10];
const BLUE: [u8; 3] = [0x0f, 0x6c, 0xbd];

/// A menu of an account switcher: a heading, a two-line row that opens colours, plain rows, a
/// danger row, a checked row and a multi-check row.
fn rich_nodes() -> Vec<MarkedNode<u8>> {
    let account: MarkedItem<u8> =
        Item::new(1, "Robin")
            .two_line("robin@example.org")
            .lead(Lead::Round {
                text: "R".into(),
                fill: BLUE,
            });
    vec![
        MarkedNode::new(Item::new(0, "Switch account").heading()),
        MarkedNode::submenu(
            account,
            vec![
                MarkedNode::new(Item::new(9, "Colour").heading()),
                MarkedNode::new(Item::new(10, "Red").inline_lead(Lead::Dot(RED), 12.0)),
                MarkedNode::new(Item::new(11, "Green").inline_lead(Lead::Dot(GREEN), 12.0)),
                MarkedNode::new(Item::new(12, "Blue").inline_lead(Lead::Dot(BLUE), 12.0)),
            ],
        ),
        MarkedNode::new(Item::new(2, "Settings")),
        MarkedNode::new(Item::new(3, "Sign out").sep().danger()),
        MarkedNode::new(Item::new(4, "Pinned").checked(true)),
        MarkedNode::new(Item::new(5, "Show unread").multi_check(false)),
    ]
}

fn rich() -> Cascade<u8> {
    let mut c = Cascade::new_marked(rich_nodes(), Rect::new(100.0, 100.0, 0.0, 0.0));
    place(&mut c);
    c
}

fn place(c: &mut Cascade<u8>) {
    let mut bmp = Bitmap::new(800, 600);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    c.place_in(&mut p, AREA);
}

fn on(c: &Cascade<u8>, level: usize, row: usize) -> (f32, f32) {
    let r = c.menu(level).unwrap().row_rect(row);
    (r.x + 20.0, r.cy())
}

fn hover(c: &Cascade<u8>, level: usize) -> Option<usize> {
    c.menu(level).and_then(|m| m.hover)
}

fn at(ms: u64, t0: Instant) -> Instant {
    t0 + Duration::from_millis(ms)
}

#[test]
fn a_two_line_row_opens_its_submenu_beside_its_own_row_rectangle() {
    let mut c = rich();
    let (x, y) = on(&c, 0, 1);
    let t0 = Instant::now();
    c.pointer(x, y, t0);
    assert_eq!(c.depth(), 1);
    assert!(c.deadline().is_some());
    assert!(c.tick(at(400, t0)));
    place(&mut c);
    let (root, sub) = (c.menu(0).unwrap(), c.menu(1).unwrap());
    let row = root.row_rect(1);
    assert!(row.h > 40.0, "the two-line row is tall: {row:?}");
    assert!(root.opens_submenu(1) && !root.opens_submenu(2));
    assert_eq!(sub.rect().x, root.rect().right() + GAP);
    // The submenu's first row is level with the row that opened it, as for a plain row.
    let first_shown = sub.row_rect(1);
    assert!(first_shown.y >= row.y - 1.0 && first_shown.y <= row.y + 30.0);
    assert_eq!(hover(&c, 0), Some(1));
}

#[test]
fn the_hit_test_and_the_submenu_anchor_use_the_marked_row_heights() {
    let mut c = rich();
    let root = c.menu(0).unwrap();
    let two = root.row_rect(1);
    let head = root.row_rect(0);
    assert_eq!(head.h, crate::menu::HEADING_H);
    assert_eq!(two.h, crate::menu::TWO_LINE_H);
    // The bottom edge of the tall row still opens its submenu; the heading above does not.
    assert_eq!(c.click(two.x + 10.0, two.bottom() - 2.0), Outcome::Changed);
    assert_eq!(c.path(), &[1]);
    let heading_at = (head.x + 10.0, head.cy());
    assert_eq!(c.click(heading_at.0, heading_at.1), Outcome::Nothing);
    assert_eq!(
        c.path(),
        &[1],
        "a heading neither closes nor opens anything"
    );
}

#[test]
fn danger_checked_and_multi_check_rows_report_their_ids() {
    let mut c = rich();
    let (x, y) = on(&c, 0, 3);
    assert!(c.menu(0).unwrap().is_danger(3));
    assert_eq!(c.click(x, y), Outcome::Chosen(3));
    assert!(!c.keeps_open());
    let (x, y) = on(&c, 0, 4);
    assert_eq!(c.click(x, y), Outcome::Chosen(4));
    assert!(!c.keeps_open());
    // A multi-check row turns over and keeps the cascade open, by the pointer and by the keys.
    let (x, y) = on(&c, 0, 5);
    assert!(!c.menu(0).unwrap().items[5].checked);
    assert_eq!(c.click(x, y), Outcome::Chosen(5));
    assert!(c.keeps_open() && c.menu(0).unwrap().items[5].checked);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(5));
    assert!(c.keeps_open() && !c.menu(0).unwrap().items[5].checked);
    assert_eq!(c.key(&KeyName::Up), Outcome::Changed);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(4));
    assert!(!c.keeps_open(), "choosing another row clears it");
}

#[test]
fn the_keys_skip_headings_in_every_menu() {
    let mut c = rich();
    // From nothing, Down lands on the first row that is not the heading.
    assert_eq!(c.key(&KeyName::Down), Outcome::Changed);
    assert_eq!(hover(&c, 0), Some(1));
    assert_eq!(c.key(&KeyName::Home), Outcome::Changed);
    assert_eq!(hover(&c, 0), Some(1));
    // Up from the first selectable row wraps past the end, never onto the heading.
    assert_eq!(c.key(&KeyName::Up), Outcome::Changed);
    assert_eq!(hover(&c, 0), Some(5));
    assert_eq!(c.key(&KeyName::End), Outcome::Changed);
    assert_eq!(hover(&c, 0), Some(5));
    // Into the submenu: its heading is skipped for the first row too.
    assert_eq!(c.key(&KeyName::Home), Outcome::Changed);
    assert_eq!(c.key(&KeyName::Right), Outcome::Changed);
    assert_eq!((c.focus(), hover(&c, 1)), (1, Some(1)));
    assert_eq!(c.key(&KeyName::Up), Outcome::Changed);
    assert_eq!(hover(&c, 1), Some(3));
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(12));
}

#[test]
fn right_opens_the_submenu_of_a_two_line_row_and_left_closes_it() {
    let mut c = rich();
    c.key(&KeyName::Down);
    assert_eq!(c.key(&KeyName::Right), Outcome::Changed);
    assert_eq!((c.depth(), c.focus(), c.path()), (2, 1, &[1][..]));
    assert_eq!(c.key(&KeyName::Left), Outcome::Changed);
    assert_eq!((c.depth(), c.focus()), (1, 0));
    // Right on a row with no submenu, Left in the root: the keys are not the cascade's.
    c.key(&KeyName::Down);
    assert_eq!(c.key(&KeyName::Right), Outcome::Ignored);
    assert_eq!(c.key(&KeyName::Left), Outcome::Ignored);
    assert_eq!(c.key(&KeyName::Escape), Outcome::Close);
}

#[test]
fn a_heading_never_opens_a_submenu_even_with_children() {
    let nodes = vec![
        MarkedNode::submenu(
            Item::new(0, "Heading").heading(),
            vec![MarkedNode::new(Item::new(1, "Hidden"))],
        ),
        MarkedNode::new(Item::new(2, "Row")),
    ];
    let mut c = Cascade::new_marked(nodes, Rect::new(50.0, 50.0, 0.0, 0.0));
    place(&mut c);
    let (x, y) = on(&c, 0, 0);
    assert_eq!(c.click(x, y), Outcome::Nothing);
    c.pointer(x, y, Instant::now());
    assert_eq!((c.depth(), c.deadline()), (1, None));
    assert_eq!(c.key(&KeyName::Right), Outcome::Ignored);
}

fn shot(draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new(800, 600);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.fill(AREA, LIGHT.page);
    draw(&mut p);
    bmp
}

fn plain_nodes() -> Vec<Node<u8>> {
    vec![
        Node::new(Item::new(1, "&New").hint("Ctrl+N")),
        Node::submenu(
            Item::new(2, "Open &recent"),
            vec![
                Node::new(Item::new(20, "a.md")),
                Node::new(Item::new(21, "b.md").checked(true)),
            ],
        ),
        Node::new(Item::new(3, "Disabled").enabled(false)),
        Node::new(Item::new(4, "&Quit").sep()),
    ]
}

#[test]
fn a_cascade_of_plain_nodes_draws_and_answers_as_the_plain_menus_it_was_made_of() {
    for pal in [&LIGHT, &DARK] {
        // The old path, copied: a `Menu::new` of the items with the submenu rows marked, the
        // submenu a `Menu::new` placed beside the row.
        let items = |nodes: &[Node<u8>]| nodes.iter().map(|n| n.item.clone()).collect::<Vec<_>>();
        let nodes = plain_nodes();
        let mut root = Menu::new(items(&nodes), 0.0, 0.0, false)
            .submenu_rows([1])
            .around(Rect::new(100.0, 100.0, 0.0, 0.0));
        let mut sub = Menu::new(items(&nodes[1].children), 0.0, 0.0, false);
        sub.set_around(Around::Beside(Rect::default(), false));
        let old = shot(|p| {
            root.place_in(p, AREA);
            let r = root.row_rect(1);
            let outer = root.rect();
            sub.set_around(Around::Beside(Rect::new(outer.x, r.y, outer.w, r.h), false));
            root.hover = Some(1);
            sub.place_in(p, AREA);
            root.draw_in(p, pal, AREA);
            sub.draw_in(p, pal, AREA);
        });
        let mut c = Cascade::new(plain_nodes(), Rect::new(100.0, 100.0, 0.0, 0.0));
        let new = shot(|p| {
            c.place_in(p, AREA);
            let r = c.menu(0).unwrap().row_rect(1);
            assert_eq!(c.click(r.x + 20.0, r.cy()), Outcome::Changed);
            c.draw_in(p, pal, AREA);
        });
        assert_eq!(old.pixels, new.pixels, "the pixels are the old ones");
        // Outcomes: the same rows are chosen, skipped and opened as before.
        let (x, y) = on(&c, 1, 1);
        assert_eq!(c.click(x, y), Outcome::Chosen(21));
        assert!(!c.keeps_open());
        let (x, y) = on(&c, 0, 2);
        assert_eq!(c.click(x, y), Outcome::Nothing);
        let (x, y) = on(&c, 0, 3);
        assert_eq!(c.click(x, y), Outcome::Chosen(4));
        assert_eq!(c.click(790.0, 10.0), Outcome::Outside);
    }
}

#[test]
fn nonsense_input_to_a_marked_cascade_does_nothing_and_does_not_panic() {
    let mut empty: Cascade<u8> =
        Cascade::new_marked(Vec::new(), Rect::new(f32::NAN, 5.0, 0.0, 0.0));
    place(&mut empty);
    for key in [
        KeyName::Down,
        KeyName::Up,
        KeyName::Home,
        KeyName::End,
        KeyName::Right,
        KeyName::Enter,
    ] {
        let _ = empty.key(&key);
    }
    assert!(!empty.keeps_open());
    assert_eq!(empty.click(f32::NAN, f32::INFINITY), Outcome::Outside);
    assert!(!empty.pointer(f32::NAN, 1.0, Instant::now()));
    assert!(!empty.wheel(1.0, 1.0, f32::NAN));
    // Only headings: no key lights anything and Enter chooses nothing.
    let only = vec![
        MarkedNode::new(Item::new(0, "A").heading()),
        MarkedNode::new(Item::new(1, "B").heading()),
    ];
    let mut c = Cascade::new_marked(only, Rect::new(10.0, 10.0, 0.0, 0.0));
    place(&mut c);
    for key in [KeyName::Down, KeyName::Up, KeyName::Home, KeyName::End] {
        c.key(&key);
        assert_eq!(hover(&c, 0), None);
    }
    assert_eq!(c.key(&KeyName::Enter), Outcome::Nothing);
    // A cascade in an area too small for it and an empty-children node still work.
    let mut tiny = rich();
    let mut bmp = Bitmap::new(40, 40);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    tiny.key(&KeyName::Down);
    tiny.key(&KeyName::Right);
    tiny.draw_in(&mut p, &LIGHT, Rect::new(0.0, 0.0, 40.0, 40.0));
    tiny.draw_in(&mut p, &LIGHT, Rect::new(0.0, 0.0, f32::NAN, 0.0));
}

/// The sheet: an account menu with a two-line row, a danger row and a checked row, and a
/// submenu of colour swatch rows open beside it, in both palettes at 100% and 150%.
#[test]
#[ignore = "writes target/specimen/cascade-marked-*.png for a person to look at"]
fn cascade_marked_sheet() {
    const W: f32 = 520.0;
    const H: f32 = 330.0;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&dir).unwrap();
    for (pal, theme) in [(&LIGHT, "light"), (&DARK, "dark")] {
        for (scale, tag) in [(1.0, ""), (1.5, "-150")] {
            let mut bmp = Bitmap::new((W * scale) as u32, (H * scale) as u32);
            let mut gfx = Gfx::new();
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                let area = Rect::new(0.0, 0.0, W, H);
                p.fill(area, pal.page);
                p.text(
                    Face::Ui,
                    11.0,
                    16.0,
                    14.0,
                    "a rich cascade: Robin's row open",
                    pal.muted,
                    400.0,
                );
                let mut c = Cascade::new_marked(rich_nodes(), Rect::new(20.0, 30.0, 0.0, 0.0));
                c.place_in(&mut p, area);
                c.key(&KeyName::Down);
                c.key(&KeyName::Right);
                c.key(&KeyName::Down);
                c.draw_in(&mut p, pal, area);
            }
            bmp.write_png(&dir.join(format!("cascade-marked-{theme}{tag}.png")))
                .unwrap();
        }
    }
}

#[test]
fn a_multi_check_turned_over_in_a_submenu_stays_so_after_the_submenu_is_closed_and_opened() {
    let nodes = vec![
        MarkedNode::submenu(
            Item::new(1, "Show"),
            vec![
                MarkedNode::new(Item::new(20, "Unread").multi_check(false)),
                MarkedNode::new(Item::new(21, "Flagged").multi_check(true)),
            ],
        ),
        MarkedNode::new(Item::new(2, "Top").multi_check(false)),
    ];
    let mut c = Cascade::new_marked(nodes, Rect::new(100.0, 100.0, 0.0, 0.0));
    place(&mut c);
    let (x, y) = on(&c, 0, 0);
    assert_eq!(c.click(x, y), Outcome::Changed);
    place(&mut c);
    let (x, y) = on(&c, 1, 0);
    assert_eq!(c.click(x, y), Outcome::Chosen(20));
    assert!(c.keeps_open() && c.menu(1).unwrap().items[0].checked);
    // Left closes the submenu, Right opens it again from the same tree.
    assert_eq!(c.key(&KeyName::Left), Outcome::Changed);
    assert_eq!(c.depth(), 1);
    assert_eq!(c.key(&KeyName::Right), Outcome::Changed);
    place(&mut c);
    assert_eq!(c.depth(), 2);
    let sub = c.menu(1).unwrap();
    assert!(sub.items[0].checked, "the toggle is kept");
    assert!(sub.items[1].checked, "an untouched mark is as it was");
    // The root's own row is kept the same way.
    let (x, y) = on(&c, 0, 1);
    assert_eq!(c.click(x, y), Outcome::Chosen(2));
    assert!(c.menu(0).unwrap().items[1].checked);
}

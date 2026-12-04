//! Tests of the popup nodes: `cargo test -p mdshared-ui --features a11y a11y`. They place the
//! popups with a painter but assert relations (a row's bounds against its rectangle and the
//! body, names, roles, states, ids), never a font's widths or a pixel position.

use super::super::*;
use super::*;
use crate::combo::{ComboBox, draw_combo_menu};
use crate::dropdown::{Dropdown, draw_dropdown_menu};
use crate::gfx::{Gfx, Painter};
use crate::keys::{KeyName, Mods, label};
use crate::menu::{Item, MarkedItem};
use crate::palette::Entry;
use crate::submenu::{MarkedNode, Outcome as CascadeOutcome};
use crate::theme::LIGHT;
use mdshared_text::Bitmap;

const AREA: Rect = Rect::new(0.0, 0.0, 600.0, 500.0);
const WIN: Rect = Rect::new(0.0, 0.0, 900.0, 640.0);
const FIELD: Rect = Rect::new(40.0, 30.0, 200.0, 32.0);
const NONE: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
    control: false,
};

fn with_painter(f: impl FnOnce(&mut Painter)) {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    f(&mut p);
}

fn placed(items: Vec<MarkedItem<u8>>) -> Menu<u8> {
    let mut m = Menu::new_marked(items, 20.0, 10.0, false)
        .access_keys(true)
        .submenu_rows([8]);
    with_painter(|p| m.place_in(p, AREA));
    m
}

/// A heading, a plain row with a shortcut and an access key, a check, two radios, a disabled
/// row, a two-line row with a shortcut, a plain row and a submenu row.
fn items() -> Vec<MarkedItem<u8>> {
    vec![
        Item::new(0, "Account").heading(),
        Item::new(1, "&Save").hint("Ctrl+S").into(),
        Item::new(2, "Word wrap").checked(true).into(),
        Item::new(3, "Large").radio(true),
        Item::new(4, "Small").radio(false),
        Item::new(5, "Export").enabled(false).into(),
        Item::new(6, "Share").hint("Ctrl+H").two_line("to a folder"),
        Item::new(7, "Print").into(),
        Item::new(8, "More").into(),
    ]
}

/// Builds a frame of a page button and `build`'s popup, hidden-behind nothing. The focus is the
/// popup's active row when `focus_on_active`, else its field, else the page.
fn frame(
    tree: &mut Tree,
    focus_on_active: bool,
    build: impl FnOnce(&mut Tree) -> PopupNodes,
) -> (TreeUpdate, PopupNodes) {
    tree.begin();
    let nodes = build(tree);
    let page = id("Page");
    tree.add(page, button("Page", "Page", FIELD, false));
    tree.add(tree.root(), window("App", 1.0, vec![page, nodes.popup]));
    let focus = match (focus_on_active, nodes.active) {
        (true, Some(a)) => a,
        _ => nodes.field.unwrap_or(page),
    };
    (tree.end(focus), nodes)
}

fn get(u: &TreeUpdate, n: NodeId) -> &accesskit::Node {
    &u.nodes
        .iter()
        .find(|(i, _)| *i == n)
        .unwrap_or_else(|| panic!("node {n:?} not in the update"))
        .1
}

fn has(u: &TreeUpdate, n: NodeId) -> bool {
    u.nodes.iter().any(|(i, _)| *i == n)
}

fn menu_frame(m: &Menu<u8>) -> (TreeUpdate, PopupNodes) {
    frame(&mut Tree::new(id("Root")), true, |t| {
        menu(t, m, "Actions", "Actions")
    })
}

fn row(u: &TreeUpdate, i: usize) -> &accesskit::Node {
    get(u, item_id(id("Actions"), i))
}

// ---- A1: menus ----------------------------------------------------------------------------------

#[test]
fn every_shown_row_of_a_placed_menu_is_a_menu_item_named_as_drawn_with_bounds_inside_the_body() {
    let m = placed(items());
    let (u, nodes) = menu_frame(&m);
    let menu_node = get(&u, nodes.popup);
    assert_eq!(menu_node.role(), Role::Menu);
    assert_eq!(menu_node.label(), Some("Actions"));
    assert_eq!(menu_node.children().len(), 9);
    let body = m.body_rect();
    for i in 0..9 {
        let n = row(&u, i);
        let b = n.bounds().expect("a placed row has bounds");
        let want = clip(m.row_rect(i), body).map(bounds);
        assert_eq!(Some(b), want, "row {i}");
        assert!(b.x1 > b.x0 && b.y1 > b.y0, "row {i} is not empty");
    }
    // Names as drawn: the access mark is not part of the name; the letter is the access key.
    assert_eq!(row(&u, 1).role(), Role::MenuItem);
    assert_eq!(row(&u, 1).label(), Some("Save"));
    assert_eq!(row(&u, 1).access_key(), Some("S"));
    assert_eq!(row(&u, 1).keyboard_shortcut(), Some(label("Ctrl+S")));
    // The shortcut also reaches a reader through the description, and nothing else does.
    assert_eq!(row(&u, 1).description(), Some(label("Ctrl+S")));
    // Checks and radios.
    assert_eq!(row(&u, 2).role(), Role::MenuItemCheckBox);
    assert_eq!(row(&u, 2).toggled(), Some(Toggled::True));
    assert_eq!(row(&u, 3).role(), Role::MenuItemRadio);
    assert_eq!(row(&u, 3).toggled(), Some(Toggled::True));
    assert_eq!(row(&u, 4).role(), Role::MenuItemRadio);
    assert_eq!(row(&u, 4).toggled(), Some(Toggled::False));
    // A plain row has no description of its own.
    assert_eq!(row(&u, 7).description(), None);
    assert_eq!(row(&u, 7).keyboard_shortcut(), None);
    // The detail line comes first, then the shortcut.
    let folder = format!("to a folder, {}", label("Ctrl+H"));
    assert_eq!(row(&u, 6).description(), Some(folder.as_str()));
    // A heading is a label with no actions; a disabled row is disabled with none.
    assert_eq!(row(&u, 0).role(), Role::Label);
    assert!(!row(&u, 0).supports_action(Action::Click));
    assert!(row(&u, 5).is_disabled());
    assert!(!row(&u, 5).supports_action(Action::Click));
    assert!(row(&u, 1).supports_action(Action::Click));
    assert!(row(&u, 1).supports_action(Action::Focus));
    assert!(row(&u, 1).supports_action(Action::ScrollIntoView));
}

#[test]
fn a_menu_that_does_not_read_access_keys_names_the_row_as_it_is() {
    let mut m = Menu::new(vec![Item::new(1u8, "Fish & Chips")], 20.0, 10.0, false);
    with_painter(|p| m.place_in(p, AREA));
    let (u, _) = menu_frame(&m);
    assert_eq!(row(&u, 0).label(), Some("Fish & Chips"));
    assert_eq!(row(&u, 0).access_key(), None);
}

#[test]
fn a_detail_line_that_holds_the_shortcut_is_not_followed_by_it_again() {
    let mut m = Menu::new_marked(
        vec![
            Item::new(1u8, "Share")
                .hint("Ctrl+H")
                .two_line(format!("by mail, {}", label("Ctrl+H"))),
        ],
        20.0,
        10.0,
        false,
    );
    with_painter(|p| m.place_in(p, AREA));
    let (u, _) = menu_frame(&m);
    // The detail holds the shortcut as the platform prints it ("⌘H" on macOS).
    let want = format!("by mail, {}", label("Ctrl+H"));
    assert_eq!(row(&u, 0).description(), Some(want.as_str()));
}

#[test]
fn rows_the_filter_hides_are_left_out_and_positions_count_only_actionable_rows() {
    let mut m = Menu::new_marked(
        vec![
            Item::new(0u8, "Mail").heading(),
            Item::new(1, "Alpha").into(),
            Item::new(2, "Beta").enabled(false).into(),
            Item::new(3, "Gamma").into(),
            Item::new(4, "Delta").into(),
        ],
        20.0,
        10.0,
        false,
    )
    .with_filter("Filter");
    with_painter(|p| m.place_in(p, AREA));
    let (u, nodes) = menu_frame(&m);
    let list = get(&u, nodes.popup);
    // The filter field first, then the five rows.
    assert_eq!(list.children().len(), 6);
    assert_eq!(list.size_of_set(), Some(3));
    assert_eq!(row(&u, 1).position_in_set(), Some(0));
    assert_eq!(row(&u, 3).position_in_set(), Some(1));
    assert_eq!(row(&u, 4).position_in_set(), Some(2));
    assert_eq!(row(&u, 2).position_in_set(), None);
    let field = nodes.field.expect("a filtered menu has its field");
    assert_eq!(get(&u, field).role(), Role::TextInput);
    assert_eq!(get(&u, field).label(), Some("Filter"));

    m.set_query("ta");
    with_painter(|p| m.place_in(p, AREA));
    let (u, nodes) = menu_frame(&m);
    let list = get(&u, nodes.popup);
    let kept: Vec<usize> = (0..5).filter(|&i| m.is_shown(i)).collect();
    assert!(kept.len() < 5 && !kept.is_empty());
    assert_eq!(list.children().len(), kept.len() + 1);
    for i in 0..5 {
        assert_eq!(
            has(&u, item_id(id("Actions"), i)),
            kept.contains(&i),
            "row {i}"
        );
    }
    assert_eq!(get(&u, nodes.field.unwrap()).value(), Some("ta"));
}

#[test]
fn a_row_scrolled_out_of_a_menu_has_no_bounds_but_takes_scroll_into_view() {
    let long: Vec<MarkedItem<u8>> = (0..40)
        .map(|i| Item::new(i, format!("Row {i}")).into())
        .collect();
    let mut m = Menu::new_marked(long, 20.0, 10.0, false);
    with_painter(|p| m.place_in(p, Rect::new(0.0, 0.0, 400.0, 200.0)));
    assert!(m.scrolls());
    let (u, _) = menu_frame(&m);
    let body = m.body_rect();
    let outside = (0..40)
        .find(|&i| clip(m.row_rect(i), body).is_none())
        .expect("a long menu has rows outside its body");
    let n = row(&u, outside);
    assert!(n.bounds().is_none());
    assert!(n.supports_action(Action::ScrollIntoView));
    assert!(n.supports_action(Action::Click));
    assert!(row(&u, 0).bounds().is_some());
}

#[test]
fn a_submenu_row_expands_and_collapses_and_is_never_invocable() {
    let m = placed(items());
    let (u, _) = menu_frame(&m);
    let more = row(&u, 8);
    assert_eq!(more.role(), Role::MenuItem);
    assert_eq!(more.has_popup(), Some(HasPopup::Menu));
    assert_eq!(more.is_expanded(), Some(false));
    assert!(more.supports_action(Action::Expand));
    assert!(more.supports_action(Action::Collapse));
    assert!(more.supports_action(Action::Focus));
    assert!(!more.supports_action(Action::Click));
    assert!(more.children().is_empty());
}

#[test]
fn the_lit_row_is_active_and_none_is_when_nothing_is_lit() {
    let mut m = placed(items());
    let (_, nodes) = menu_frame(&m);
    assert_eq!(nodes.active, None);
    assert!(m.highlight(7));
    let (u, nodes) = menu_frame(&m);
    assert_eq!(nodes.active, Some(item_id(id("Actions"), 7)));
    assert_eq!(u.focus, item_id(id("Actions"), 7));
}

#[test]
fn an_unplaced_menu_and_nan_rects_give_rows_without_bounds_and_no_panic() {
    // Never placed: its rectangle is zero, and a row cut to nothing has no bounds.
    let m = Menu::new_marked(items(), 20.0, 10.0, false);
    let (u, nodes) = menu_frame(&m);
    assert_eq!(get(&u, nodes.popup).children().len(), 9);
    for i in 0..9 {
        assert!(row(&u, i).bounds().is_none(), "row {i}");
    }
    // An empty menu.
    let empty = Menu::<u8>::new_marked(Vec::new(), 20.0, 10.0, false);
    let (u, nodes) = menu_frame(&empty);
    assert!(get(&u, nodes.popup).children().is_empty());
    // A NaN anchor and area.
    let mut nan = Menu::new_marked(items(), f32::NAN, f32::INFINITY, false);
    with_painter(|p| nan.place_in(p, Rect::new(f32::NAN, 0.0, f32::NAN, 10.0)));
    let (u, nodes) = menu_frame(&nan);
    assert_eq!(get(&u, nodes.popup).role(), Role::Menu);
    // A palette that was laid out in NaN, and one with nothing in it.
    let mut t = Tree::new(id("Root"));
    t.begin();
    let mut p = Palette::new();
    p.layout(Rect::new(f32::NAN, f32::NAN, f32::NAN, f32::NAN), f32::NAN);
    assert_eq!(palette(&mut t, &p, "Commands", "Palette").active, None);
    let mut p = commands();
    p.layout(Rect::new(f32::NAN, 0.0, 0.0, f32::INFINITY), f32::NAN);
    palette(&mut t, &p, "Commands", "Palette");
}

// ---- A1: cascades -------------------------------------------------------------------------------

fn tree_nodes() -> Vec<MarkedNode<u8>> {
    vec![
        MarkedNode::new(Item::new(1, "New")),
        MarkedNode::submenu(
            Item::new(2, "Open recent"),
            vec![
                MarkedNode::new(Item::new(20, "a.md")),
                MarkedNode::submenu(
                    Item::new(21, "Older"),
                    vec![MarkedNode::new(Item::new(210, "b.md"))],
                ),
            ],
        ),
        MarkedNode::lazy(Item::new(3, "Accounts"), "Loading"),
        MarkedNode::new(Item::new(4, "Quit")),
    ]
}

fn open_cascade() -> Cascade<u8> {
    let mut c = Cascade::new_marked(tree_nodes(), Rect::new(100.0, 100.0, 0.0, 0.0));
    with_painter(|p| c.place_in(p, AREA));
    c
}

fn cascade_frame(c: &Cascade<u8>) -> (TreeUpdate, PopupNodes) {
    frame(&mut Tree::new(id("Root")), true, |t| {
        cascade(t, c, "File", "File")
    })
}

fn open_row(c: &mut Cascade<u8>, level: usize, row: usize) {
    assert!(c.highlight(level, row));
    c.key(&KeyName::Right);
    with_painter(|p| c.place_in(p, AREA));
}

#[test]
fn the_open_path_of_a_cascade_nests_each_submenu_under_its_row() {
    let mut c = open_cascade();
    let (u, nodes) = cascade_frame(&c);
    // Closed: the row is collapsed and has no children.
    let root = id("File");
    let recent = get(&u, item_id(root, 1));
    assert_eq!(recent.is_expanded(), Some(false));
    assert!(recent.children().is_empty());
    assert_eq!(nodes.popup, root);

    open_row(&mut c, 0, 1);
    open_row(&mut c, 1, 1);
    assert_eq!(c.depth(), 3);
    let (u, nodes) = cascade_frame(&c);
    let recent = get(&u, item_id(root, 1));
    assert_eq!(recent.is_expanded(), Some(true));
    let sub = item_id(item_id(root, 1), usize::MAX);
    assert_eq!(recent.children(), &[sub]);
    let sub_node = get(&u, sub);
    assert_eq!(sub_node.role(), Role::Menu);
    assert_eq!(sub_node.label(), Some("Open recent"));
    assert_eq!(sub_node.children().len(), 2);
    let older = get(&u, item_id(sub, 1));
    assert_eq!(older.is_expanded(), Some(true));
    let sub2 = item_id(item_id(sub, 1), usize::MAX);
    assert_eq!(older.children(), &[sub2]);
    assert_eq!(get(&u, sub2).children(), &[item_id(sub2, 0)]);
    assert_eq!(get(&u, item_id(sub2, 0)).label(), Some("b.md"));
    // The level with the keys gives the active row.
    assert_eq!(c.focus(), 2);
    assert_eq!(
        nodes.active,
        c.menu(2).unwrap().hover.map(|i| item_id(sub2, i))
    );
    // Every row of every open level maps back to its level and row, and nothing else does.
    for (level, menu_id) in [(0, root), (1, sub), (2, sub2)] {
        for r in 0..c.menu(level).unwrap().items.len() {
            assert_eq!(
                cascade_row("File", &c, item_id(menu_id, r)),
                Some((level, r))
            );
        }
    }
    assert_eq!(cascade_row("File", &c, root), None);
    assert_eq!(cascade_row("File", &c, id("Elsewhere")), None);
}

#[test]
fn a_lazy_placeholder_row_takes_no_action() {
    let mut c = open_cascade();
    open_row(&mut c, 0, 2);
    assert_eq!(c.depth(), 2);
    let (u, _) = cascade_frame(&c);
    let sub = item_id(item_id(id("File"), 2), usize::MAX);
    let placeholder = get(&u, item_id(sub, 0));
    assert_eq!(placeholder.label(), Some("Loading"));
    assert!(placeholder.is_disabled());
    assert!(!placeholder.supports_action(Action::Click));
    assert!(!placeholder.supports_action(Action::Focus));
}

#[test]
fn a_cascade_filter_field_is_the_field_of_the_level_with_the_keys() {
    let mut c = Cascade::new_marked(tree_nodes(), Rect::new(100.0, 40.0, 0.0, 0.0))
        .root_filter("Filter files");
    with_painter(|p| c.place_in(p, AREA));
    let (u, nodes) = cascade_frame(&c);
    let field = nodes.field.unwrap();
    assert_eq!(field, id("FileFilter"));
    assert_eq!(get(&u, field).label(), Some("Filter files"));
}

// ---- A1: lists ----------------------------------------------------------------------------------

fn sort_dropdown() -> Dropdown<u8> {
    Dropdown::new([(0, "Name"), (1, "Size"), (2, "Date")], 1)
}

fn open_dropdown(d: &mut Dropdown<u8>) {
    assert_eq!(
        d.key(FIELD, &KeyName::Enter, NONE),
        crate::dropdown::Outcome::Opened
    );
    with_painter(|p| draw_dropdown_menu(p, &LIGHT, d, AREA));
}

#[test]
fn a_closed_dropdown_gives_no_list_and_a_closed_combo_none() {
    let mut t = Tree::new(id("Root"));
    t.begin();
    assert_eq!(
        dropdown_list(&mut t, &sort_dropdown(), "Sort", "SortList"),
        None
    );
    assert_eq!(
        combo_list(&mut t, &ComboBox::new(["a", "b"]), "Font", "FontList"),
        None
    );
}

#[test]
fn the_dropdown_list_marks_the_chosen_option_selected() {
    let mut d = sort_dropdown();
    open_dropdown(&mut d);
    let mut t = Tree::new(id("Root"));
    let (u, nodes) = frame(&mut t, false, |t| {
        dropdown_list(t, &d, "Sort", "SortList").unwrap()
    });
    let list = get(&u, nodes.popup);
    assert_eq!(list.role(), Role::ListBox);
    assert_eq!(list.children().len(), 3);
    for (i, name) in ["Name", "Size", "Date"].into_iter().enumerate() {
        let n = get(&u, item_id(nodes.popup, i));
        assert_eq!(n.role(), Role::ListBoxOption);
        assert_eq!(n.label(), Some(name));
        assert_eq!(n.is_selected(), Some(i == 1), "{name}");
        assert!(n.supports_action(Action::Click));
        let b = n.bounds().unwrap();
        assert!(b.x1 > b.x0 && b.y1 > b.y0);
    }
    // The highlight is the active row, and a request's node maps back by option index.
    let lit = d.menu().unwrap().hover;
    assert_eq!(nodes.active, lit.map(|i| item_id(nodes.popup, i)));
    assert_eq!(
        key_of("SortList", d.len(), item_id(nodes.popup, 2)),
        Some(2)
    );
}

#[test]
fn combo_rows_are_keyed_by_suggestion_so_a_filter_keeps_their_ids() {
    let mut c = ComboBox::new(["Segoe UI", "Consolas", "Cascadia Code", "Arial"]);
    c.open(FIELD);
    with_painter(|p| draw_combo_menu(p, &LIGHT, &mut c, AREA));
    let mut t = Tree::new(id("Root"));
    let (u, nodes) = frame(&mut t, false, |t| {
        combo_list(t, &c, "Font", "FontList").unwrap()
    });
    assert_eq!(get(&u, nodes.popup).children().len(), 4);
    let cascadia = item_id(nodes.popup, 2);
    assert_eq!(get(&u, cascadia).label(), Some("Cascadia Code"));

    c.set_text("Ca");
    c.edited(FIELD);
    with_painter(|p| draw_combo_menu(p, &LIGHT, &mut c, AREA));
    let (u, nodes) = frame(&mut Tree::new(id("Root")), false, |t| {
        combo_list(t, &c, "Font", "FontList").unwrap()
    });
    assert!(get(&u, nodes.popup).children().len() < 4);
    assert!(has(&u, cascadia), "the suggestion keeps its id");
    assert_eq!(get(&u, cascadia).label(), Some("Cascadia Code"));
    assert_eq!(key_of("FontList", c.suggestions().len(), cascadia), Some(2));

    // A row is selected when its suggestion is the text.
    c.set_text("Arial");
    c.edited(FIELD);
    with_painter(|p| draw_combo_menu(p, &LIGHT, &mut c, AREA));
    let (u, nodes) = frame(&mut Tree::new(id("Root")), false, |t| {
        combo_list(t, &c, "Font", "FontList").unwrap()
    });
    assert_eq!(get(&u, item_id(nodes.popup, 3)).is_selected(), Some(true));
    // Only the suggestion that matches is left, and keeps the id it had.
    assert!(!has(&u, item_id(nodes.popup, 0)));
}

#[test]
fn the_editable_combo_box_has_value_expansion_and_set_value() {
    let n = editable_combo_box("Font", "FontBox", FIELD, "Cas", true);
    assert_eq!(n.role(), Role::EditableComboBox);
    assert_eq!(n.value(), Some("Cas"));
    assert_eq!(n.is_expanded(), Some(true));
    for a in [
        Action::Expand,
        Action::Collapse,
        Action::Focus,
        Action::SetValue,
    ] {
        assert!(n.supports_action(a), "{a:?}");
    }
    assert_eq!(
        editable_combo_box("Font", "FontBox", FIELD, "", false).is_expanded(),
        Some(false)
    );
}

// ---- A1: the palette ----------------------------------------------------------------------------

fn commands() -> Palette {
    let mut p = Palette::new();
    p.set_groups(vec![(1, "Pages".into()), (2, "Settings".into())]);
    p.set_entries(vec![
        Entry::new(1, "Open").group(1).hint("Ctrl+O"),
        Entry::new(2, "Save").group(1).enabled(false),
        Entry::new(3, "Appearance").group(2).hint("Settings"),
    ]);
    p.set_footer(Some("3 results".into()));
    p.layout(WIN, 40.0);
    p
}

fn palette_frame(p: &Palette) -> (TreeUpdate, PopupNodes) {
    frame(&mut Tree::new(id("Root")), false, |t| {
        palette(t, p, "Commands", "Pal")
    })
}

#[test]
fn the_palette_gives_query_results_groups_message_and_footer() {
    let p = commands();
    let (u, nodes) = palette_frame(&p);
    let card = get(&u, nodes.popup);
    assert_eq!(card.role(), Role::Dialog);
    assert!(card.is_modal());
    assert_eq!(nodes.field, Some(id("PalQuery")));
    assert_eq!(get(&u, id("PalQuery")).role(), Role::TextInput);
    let results_id = id("PalResults");
    let results = get(&u, results_id);
    assert_eq!(results.role(), Role::ListBox);
    assert_eq!(results.size_of_set(), Some(p.len()));
    // Two groups, each labelled by its name, holding their rows.
    let g1 = get(&u, id("PalGroup1"));
    let g2 = get(&u, id("PalGroup2"));
    assert_eq!(g1.role(), Role::Group);
    assert_eq!(g1.label(), Some("Pages"));
    assert_eq!(g2.label(), Some("Settings"));
    assert_eq!(
        g1.children(),
        &[item_id(results_id, 1), item_id(results_id, 2)]
    );
    assert_eq!(g2.children(), &[item_id(results_id, 3)]);
    // Rows: the highlight is not `selected`, the hint is the description, disabled is disabled.
    let open = get(&u, item_id(results_id, 1));
    assert_eq!(open.role(), Role::ListBoxOption);
    assert_eq!(open.description(), Some(label("Ctrl+O")));
    assert_eq!(open.is_selected(), None);
    assert!(open.supports_action(Action::Click));
    let save = get(&u, item_id(results_id, 2));
    assert!(save.is_disabled());
    assert!(!save.supports_action(Action::Click));
    assert_eq!(get(&u, id("PalFooter")).value(), Some("3 results"));
    // The selected row is the active one.
    let sel = p.selected_index().unwrap();
    assert_eq!(
        nodes.active,
        Some(item_id(results_id, p.listed_ids()[sel] as usize))
    );
}

#[test]
fn the_palettes_current_row_can_be_chosen_with_a_click_a_client_reaches() {
    let p = commands();
    let (u, nodes) = palette_frame(&p);
    let sel = p.selected_index().expect("a row is selected on open");
    let key = p.listed_ids()[sel] as usize;
    let row = get(&u, item_id(id("PalResults"), key));
    // The row is current, and not `selected`: AccessKit offers Invoke only to a node with no
    // selected state, and Select on a selected node sends nothing.
    assert_eq!(nodes.active, Some(item_id(id("PalResults"), key)));
    assert_eq!(row.is_selected(), None);
    assert!(row.supports_action(Action::Click));
}

#[test]
fn the_palette_message_row_takes_a_click_only_while_nothing_is_selected() {
    let mut p = Palette::new();
    p.set_entries(Vec::new());
    p.set_message(Some("Search the web".into()));
    p.layout(WIN, 40.0);
    let (u, _) = palette_frame(&p);
    let msg = get(&u, id("PalMessage"));
    assert_eq!(msg.role(), Role::Button);
    assert_eq!(msg.label(), Some("Search the web"));
    assert_eq!(
        p.selected_index().is_none(),
        msg.supports_action(Action::Click)
    );
}

#[test]
fn headings_and_notes_take_no_action() {
    let mut p = Palette::new();
    p.set_entries(vec![
        Entry::heading(100, "Results"),
        Entry::new(1, "Open"),
        Entry::note(101, "More are not shown"),
    ]);
    p.layout(WIN, 40.0);
    let (u, _) = palette_frame(&p);
    let results = id("PalResults");
    for (key, label) in [(100, "Results"), (101, "More are not shown")] {
        let n = get(&u, item_id(results, key));
        assert_eq!(n.role(), Role::Label);
        assert_eq!(n.label(), Some(label));
        assert!(!n.supports_action(Action::Click));
        assert!(!n.supports_action(Action::Focus));
    }
    assert!(get(&u, item_id(results, 1)).supports_action(Action::Click));
}

// ---- A2: requests map back ----------------------------------------------------------------------

#[test]
fn key_of_cascade_row_and_palette_entry_map_every_row_id_back() {
    for i in 0..9 {
        assert_eq!(key_of("Actions", 9, item_id(id("Actions"), i)), Some(i));
    }
    assert_eq!(key_of("Actions", 9, item_id(id("Actions"), 9)), None);

    let p = commands();
    let results = id("PalResults");
    for e in p.listed_ids() {
        assert_eq!(
            palette_entry("Pal", &p, item_id(results, e as usize)),
            Some(e)
        );
    }
    assert_eq!(palette_entry("Pal", &p, id("PalQuery")), None);
    assert_eq!(palette_entry("Pal", &p, item_id(results, 99)), None);
    assert_eq!(palette_entry("Other", &p, item_id(results, 1)), None);
}

#[test]
fn dropdown_highlight_then_enter_gives_changed_as_a_release_on_the_row_does() {
    for row in [0, 2] {
        let mut by_key = sort_dropdown();
        let mut by_click = sort_dropdown();
        open_dropdown(&mut by_key);
        open_dropdown(&mut by_click);
        let r = by_click.menu().unwrap().row_rect(row);
        by_click.press(FIELD, r.cx(), r.cy());
        let clicked = by_click.release(FIELD, r.cx(), r.cy());
        assert!(by_key.menu_mut().unwrap().highlight(row));
        let keyed = by_key.key(FIELD, &KeyName::Enter, NONE);
        assert_eq!(keyed, clicked, "row {row}");
        assert_eq!(by_key.selected(), Some(row));
        assert!(!by_key.is_open());
    }
}

#[test]
fn a_cascade_row_found_by_its_node_acts_as_a_click_on_it() {
    let mut c = open_cascade();
    let node = item_id(id("File"), 3);
    let (level, row) = cascade_row("File", &c, node).unwrap();
    assert!(c.highlight(level, row));
    assert_eq!(c.key(&KeyName::Enter), CascadeOutcome::Chosen(4));
}

// ---- A4: only what changed is sent --------------------------------------------------------------

#[test]
fn moving_a_menu_highlight_changes_no_node_only_the_focus() {
    let mut m = placed(items());
    let mut t = Tree::new(id("Root"));
    assert!(m.highlight(1));
    let (first, _) = frame(&mut t, true, |t| menu(t, &m, "Actions", "Actions"));
    assert!(first.tree.is_some());
    assert!(m.highlight(4));
    let (second, nodes) = frame(&mut t, true, |t| menu(t, &m, "Actions", "Actions"));
    assert!(second.nodes.is_empty(), "{} nodes sent", second.nodes.len());
    assert_eq!(second.focus, nodes.active.unwrap());
    assert_ne!(first.focus, second.focus);
}

fn sorted(u: &TreeUpdate) -> Vec<NodeId> {
    let mut v: Vec<NodeId> = u.nodes.iter().map(|(i, _)| *i).collect();
    v.sort_by_key(|n| n.0);
    v
}

#[test]
fn moving_a_combo_or_palette_highlight_sends_only_the_owner() {
    // The palette: the query box only (its active descendant); no row carries the highlight.
    let mut p = Palette::new();
    p.set_entries(vec![
        Entry::new(1, "Open"),
        Entry::new(2, "Save"),
        Entry::new(3, "Close"),
        Entry::new(4, "Quit"),
    ]);
    p.layout(WIN, 40.0);
    let mut t = Tree::new(id("Root"));
    let send = |p: &Palette, t: &mut Tree| {
        t.begin();
        let nodes = palette(t, p, "Commands", "Pal");
        let field = nodes.field.unwrap();
        assert!(set_active_descendant(t, field, nodes.active));
        assert!(set_controls(t, field, id("PalResults")));
        let page = id("Page");
        t.add(page, button("Page", "Page", FIELD, false));
        t.add(t.root(), window("App", 1.0, vec![page, nodes.popup]));
        t.hide_behind(nodes.popup);
        t.end(field)
    };
    send(&p, &mut t);
    let before = p.selected_index().unwrap();
    assert!(p.select(2));
    assert_ne!(before, 2);
    let u = send(&p, &mut t);
    assert_eq!(sorted(&u), vec![id("PalQuery")]);

    // The combo box: the owner only, as the options' states do not change with the highlight.
    let mut c = ComboBox::new(["Segoe UI", "Consolas", "Arial"]);
    c.open(FIELD);
    with_painter(|pt| draw_combo_menu(pt, &LIGHT, &mut c, AREA));
    let mut t = Tree::new(id("Root"));
    let send = |c: &ComboBox, t: &mut Tree| {
        t.begin();
        let list = combo_list(t, c, "Font", "FontList").unwrap();
        let owner = id("FontBox");
        t.add(
            owner,
            editable_combo_box("Font", "FontBox", FIELD, c.text(), true),
        );
        assert!(set_active_descendant(t, owner, list.active));
        assert!(set_controls(t, owner, list.popup));
        t.add(t.root(), window("App", 1.0, vec![owner, list.popup]));
        t.end(owner)
    };
    send(&c, &mut t);
    assert!(c.menu_mut().unwrap().highlight(1));
    let u = send(&c, &mut t);
    assert_eq!(sorted(&u), vec![id("FontBox")]);
}

#[test]
fn set_active_descendant_names_the_row_and_the_owner_stays_focus() {
    let mut t = Tree::new(id("Root"));
    t.begin();
    let owner = id("Box");
    let row = id("Row");
    t.add(owner, editable_combo_box("Box", "Box", FIELD, "", true));
    t.add(row, button("Row", "Row", FIELD, false));
    assert!(set_active_descendant(&mut t, owner, Some(row)));
    assert!(set_controls(&mut t, owner, row));
    t.add(t.root(), window("App", 1.0, vec![owner, row]));
    let u = t.end(owner);
    assert_eq!(u.focus, owner);
    let n = get(&u, owner);
    assert_eq!(n.active_descendant(), Some(row));
    assert_eq!(n.controls(), &[row]);

    t.begin();
    t.add(owner, editable_combo_box("Box", "Box", FIELD, "", true));
    assert!(set_active_descendant(&mut t, owner, None));
    t.add(row, button("Row", "Row", FIELD, false));
    t.add(t.root(), window("App", 1.0, vec![owner, row]));
    let u = t.end(owner);
    assert_eq!(get(&u, owner).active_descendant(), None);

    // An owner not added this frame: nothing happens, and it says so.
    t.begin();
    assert!(!set_active_descendant(&mut t, id("Missing"), Some(row)));
    assert!(!set_controls(&mut t, id("Missing"), row));
}

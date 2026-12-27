//! The caller's sections and edit-command overrides, and the popup built for one opening.
//! The caller supplies commands and handles their ids. Spelling and writing tools live in the
//! application.

use std::collections::HashSet;
use std::time::Instant;

use super::MenuAction;
use crate::gfx::{Painter, Rect};
use crate::keys::{KeyName, Mods};
use crate::menu::{AccessMatch, Around, Item, Look, Menu};
use crate::submenu::{Cascade, Node, Outcome, RootAlign, RootFit};
use crate::theme::Palette;

/// A group of application rows. A section is separated from the previous group by a line
/// when it has any rows. Row labels use the menu's access-key syntax: "&Open" marks O,
/// and "&&" is a literal ampersand. Use [crate::menu::escape_access] for labels from data.
#[derive(Clone, Debug, Default)]
pub struct ContextSection {
    rows: Vec<Node<u32>>,
}

impl ContextSection {
    /// An empty section. Empty sections are skipped when the menu opens.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a command. Choosing an enabled row returns its id. The label, hint, enabled
    /// state and any separator are used; these are plain rows without leading marks or icons.
    pub fn item(mut self, row: Item<u32>) -> Self {
        self.rows.push(Node::new(plain(row)));
        self
    }

    /// Appends a parent and one level of commands. The parent only opens its children.
    /// An empty list omits the submenu altogether. A disabled parent cannot open.
    pub fn submenu(mut self, parent: Item<u32>, children: Vec<Item<u32>>) -> Self {
        if !children.is_empty() {
            self.rows.push(Node::submenu(
                plain(parent),
                children
                    .into_iter()
                    .map(|row| Node::new(plain(row)))
                    .collect(),
            ));
        }
        self
    }
}

fn plain(mut row: Item<u32>) -> Item<u32> {
    row.icon = "";
    row.checked = false;
    row.checkable = false;
    row
}

/// Sections and edit-command overrides for future openings of a text area's context menu.
/// For a repeated command id, the first occurrence in menu order owns it, even if disabled.
/// The children of a submenu count at the parent's place in that order. Later application
/// commands with that id are omitted, and later delegated edit rows stay visible but disabled.
/// Submenu parents only open their children and their ids do not count as command ids.
#[derive(Clone, Debug)]
pub struct ContextMenu {
    before: Vec<ContextSection>,
    after: Vec<ContextSection>,
    reported: [Option<(u32, Option<bool>)>; 6],
}

impl ContextMenu {
    /// Puts the sections in caller order before and after the text area's six edit rows.
    /// Both lists may be empty. Each edit row initially runs its usual action.
    pub fn new(before: Vec<ContextSection>, after: Vec<ContextSection>) -> Self {
        Self {
            before,
            after,
            reported: [None; 6],
        }
    }

    /// Gives the caller this built-in command. An enabled choice returns
    /// [super::Outcome::AppMenu] with `id` and leaves the edit to the caller.
    /// `enabled` overrides the normal state when supplied. The row stays visible even
    /// when disabled, and calling this again for the same command replaces its override.
    /// The id shares the same space as the ids of application commands. If it already belongs
    /// to an earlier command in menu order, the edit row is disabled.
    pub fn report_edit(mut self, action: MenuAction, id: u32, enabled: Option<bool>) -> Self {
        self.reported[edit_index(action)] = Some((id, enabled));
        self
    }

    pub(super) fn popup(&self, edits: Vec<Item<MenuAction>>, at: (f32, f32), look: Look) -> Popup {
        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        for section in &self.before {
            append(
                &mut rows,
                section
                    .rows
                    .iter()
                    .filter_map(|row| app_node(row, &mut seen)),
            );
        }
        append(
            &mut rows,
            edits.into_iter().map(|mut row| {
                let choice = match self.reported[edit_index(row.id)] {
                    Some((id, enabled)) => {
                        row.enabled = seen.insert(id) && enabled.unwrap_or(row.enabled);
                        Choice::App(id)
                    }
                    None => Choice::Edit(row.id),
                };
                Node::new(with_choice(row, choice))
            }),
        );
        for section in &self.after {
            append(
                &mut rows,
                section
                    .rows
                    .iter()
                    .filter_map(|row| app_node(row, &mut seen)),
            );
        }
        if rows.iter().any(Node::opens) {
            let mut tree = Cascade::at(rows, at.0, at.1)
                .access_keys(true)
                .keys_cancel_wait(true)
                .slide_to_fit()
                .with_look(look);
            if let Some(root) = tree.menu_mut(0) {
                root.submenu_hints = true;
            }
            Popup::Tree(tree)
        } else {
            let items = rows.into_iter().map(|node| node.item).collect();
            let mut menu = Menu::new(items, at.0, at.1, false)
                .access_keys(true)
                .with_look(look);
            let anchor = Rect::new(at.0, at.1, 0.0, 0.0);
            menu.set_around(Around::By(anchor, RootAlign::Left, RootFit::Slide));
            Popup::Flat(Box::new(menu))
        }
    }
}

fn edit_index(action: MenuAction) -> usize {
    match action {
        MenuAction::Undo => 0,
        MenuAction::Redo => 1,
        MenuAction::Cut => 2,
        MenuAction::Copy => 3,
        MenuAction::Paste => 4,
        MenuAction::SelectAll => 5,
    }
}

fn append(rows: &mut Vec<Node<Choice>>, group: impl IntoIterator<Item = Node<Choice>>) {
    let mut group = group.into_iter();
    if let Some(mut first) = group.next() {
        first.item.separator_before = !rows.is_empty();
        rows.push(first);
        rows.extend(group);
    }
}

fn app_node(node: &Node<u32>, seen: &mut HashSet<u32>) -> Option<Node<Choice>> {
    let id = node.item.id;
    let item = || with_choice(node.item.clone(), Choice::App(id));
    if node.children.is_empty() {
        return seen.insert(id).then(|| Node::new(item()));
    }
    let children: Vec<_> = node
        .children
        .iter()
        .filter_map(|child| app_node(child, seen))
        .collect();
    (!children.is_empty()).then(|| Node::submenu(item(), children))
}

fn with_choice<T>(row: Item<T>, id: Choice) -> Item<Choice> {
    Item {
        id,
        label: row.label,
        hint: row.hint,
        icon: row.icon,
        enabled: row.enabled,
        checked: row.checked,
        checkable: row.checkable,
        separator_before: row.separator_before,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Edit(MenuAction),
    App(u32),
}

// Each visible popup owns its rows and their choices, independently of future openings.
pub(super) enum Popup {
    Stock(Cascade<MenuAction>),
    Flat(Box<Menu<Choice>>),
    Tree(Cascade<Choice>),
}

impl Popup {
    pub(super) fn configured(&self) -> bool {
        !matches!(self, Self::Stock(_))
    }

    pub(super) fn contains(&self, (x, y): (f32, f32)) -> bool {
        match self {
            Self::Stock(menu) => menu.contains(x, y),
            Self::Flat(menu) => menu.contains(x, y),
            Self::Tree(menu) => menu.contains(x, y),
        }
    }

    pub(super) fn key(&mut self, key: &KeyName, mods: Mods) -> Outcome<Choice> {
        if self.configured() {
            if *key == KeyName::Tab {
                return Outcome::Close;
            }
            if matches!(key, KeyName::Char(_)) && (mods.ctrl || mods.control) {
                return Outcome::Nothing;
            }
        }
        match self {
            Self::Stock(menu) => stock_outcome(menu.key(key)),
            Self::Tree(menu) => menu.context_key(key),
            Self::Flat(menu) => match key {
                KeyName::Escape => Outcome::Close,
                KeyName::Up | KeyName::Down => {
                    menu.step(*key == KeyName::Down);
                    Outcome::Changed
                }
                KeyName::Home | KeyName::End => {
                    menu.hover = None;
                    menu.step(*key == KeyName::Home);
                    Outcome::Changed
                }
                KeyName::Enter | KeyName::Space => {
                    menu.chosen().map_or(Outcome::Nothing, Outcome::Chosen)
                }
                KeyName::Char(c) => match menu.cycle_access_key(*c) {
                    Some(AccessMatch::Unique(id)) => Outcome::Chosen(id),
                    Some(AccessMatch::Highlighted) => Outcome::Changed,
                    None => Outcome::Ignored,
                },
                _ => Outcome::Ignored,
            },
        }
    }

    pub(super) fn click(&mut self, (x, y): (f32, f32)) -> Outcome<Choice> {
        match self {
            Self::Stock(menu) => stock_outcome(menu.click(x, y)),
            Self::Flat(menu) => menu.click(x, y),
            Self::Tree(menu) => menu.click(x, y),
        }
    }

    pub(super) fn pointer(&mut self, (x, y): (f32, f32), now: Instant) -> bool {
        match self {
            Self::Stock(menu) => menu.pointer(x, y, now),
            Self::Flat(menu) => menu.route_pointer(x, y).changed,
            Self::Tree(menu) => menu.route_pointer(x, y, now).changed,
        }
    }

    pub(super) fn wheel(&mut self, (x, y): (f32, f32), dy: f32) -> bool {
        match self {
            Self::Stock(menu) => menu.wheel(x, y, -dy),
            Self::Flat(menu) => menu.route_wheel(x, y, -dy).changed,
            Self::Tree(menu) => menu.route_wheel(x, y, -dy).changed,
        }
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        match self {
            Self::Stock(menu) => menu.deadline(),
            Self::Flat(_) => None,
            Self::Tree(menu) => menu.deadline(),
        }
    }

    pub(super) fn tick(&mut self, now: Instant) -> bool {
        match self {
            Self::Stock(menu) => menu.tick(now),
            Self::Flat(_) => false,
            Self::Tree(menu) => menu.tick(now),
        }
    }

    pub(super) fn draw(&mut self, p: &mut Painter, pal: &Palette, window: Rect) {
        match self {
            Self::Stock(menu) => menu.draw_in(p, pal, window),
            Self::Flat(menu) => menu.draw_in(p, pal, window),
            Self::Tree(menu) => menu.draw_in(p, pal, window),
        }
    }

    pub(super) fn bounds(&self) -> Option<Rect> {
        match self {
            Self::Stock(menu) => {
                (menu.menu(0)?.rect() != Rect::default()).then(|| menu.presence_bounds())
            }
            Self::Flat(menu) => (menu.rect() != Rect::default()).then(|| menu.presence_bounds()),
            Self::Tree(menu) => (0..menu.depth())
                .all(|level| {
                    menu.menu(level)
                        .is_some_and(|m| m.rect() != Rect::default())
                })
                .then(|| menu.presence_bounds()),
        }
    }
}

fn stock_outcome(out: Outcome<MenuAction>) -> Outcome<Choice> {
    match out {
        Outcome::Nothing => Outcome::Nothing,
        Outcome::Changed => Outcome::Changed,
        Outcome::Chosen(action) => Outcome::Chosen(Choice::Edit(action)),
        Outcome::Close => Outcome::Close,
        Outcome::Outside => Outcome::Outside,
        Outcome::Ignored => Outcome::Ignored,
    }
}

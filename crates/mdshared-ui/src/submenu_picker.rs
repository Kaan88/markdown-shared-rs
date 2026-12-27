//! A folder tree in one cascade level. The caller supplies folders in preorder, owns the
//! window events and acts on the chosen id. Deliberately not here: loading folders, moving mail
//! or deciding which folders an account offers as destinations.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::{Cascade, MarkedNode, Outcome};
use crate::gfx::{Face, Painter, Rect};
use crate::keys::{KeyName, Mods};
use crate::menu::{Item, Menu};
use crate::outline::{Key, Outline, Row};
use crate::rows::{Nav, Rows};
use crate::textfield::Preedit;
use crate::theme::Palette;

#[cfg(feature = "host")]
#[path = "submenu_picker_host.rs"]
pub(super) mod host;

const INDENT: f32 = 14.0;
const DISCLOSURE: f32 = 16.0;
const ICON: f32 = 20.0;
const LABEL_ROOM: f32 = 36.0;

/// A destination and its depth in a preorder folder list. The label is displayed literally.
#[derive(Clone, Debug)]
pub struct FolderRow<T> {
    id: T,
    name: String,
    depth: usize,
    icon: &'static str,
}

impl<T> FolderRow<T> {
    /// Makes one destination. Depth zero is a root. Larger depths attach to the nearest
    /// preceding shallower row, even if some depth values were skipped.
    pub fn new(id: T, display_name: impl Into<String>, depth: usize) -> Self {
        Self {
            id,
            name: display_name.into(),
            depth,
            icon: "",
        }
    }

    /// Draws a glyph before the label. An empty path leaves the row without an icon.
    pub fn with_icon(mut self, icon: &'static str) -> Self {
        self.icon = icon;
        self
    }
}

/// The folders and search options for a submenu opened by [MarkedNode::folder_picker].
/// Each opening starts with an empty query and all branches expanded.
#[derive(Clone, Debug)]
pub struct FolderPicker<T> {
    items: Vec<FolderRow<T>>,
    keys: Vec<String>,
    tree: Outline<usize>,
    placeholder: String,
    empty: String,
    fold: bool,
}

impl<T: PartialEq> FolderPicker<T> {
    /// Takes preorder rows and omits the current destination, if present. Its children
    /// take its place under its parent, keeping their order and losing one level of indent.
    /// An empty input still opens a searchable level with a disabled empty row.
    pub fn new(
        rows: impl IntoIterator<Item = FolderRow<T>>,
        current: Option<&T>,
        placeholder: impl Into<String>,
    ) -> Self {
        let mut items = Vec::new();
        let mut parents = Vec::new();
        let mut stack: Vec<(usize, Option<usize>)> = Vec::new();
        for row in rows {
            while stack.last().is_some_and(|(depth, _)| *depth >= row.depth) {
                stack.pop();
            }
            let parent = stack.last().and_then(|&(_, parent)| parent);
            if current == Some(&row.id) {
                stack.push((row.depth, parent));
            } else {
                let id = items.len();
                stack.push((row.depth, Some(id)));
                parents.push((id, parent));
                items.push(row);
            }
        }
        let keys = items.iter().map(|row| row.name.to_lowercase()).collect();
        let tree = Outline::from_expanded_preorder(parents);
        for row in tree.visible() {
            items[row.id].depth = row.depth;
        }
        Self {
            items,
            keys,
            tree,
            placeholder: placeholder.into(),
            empty: "No folders".into(),
            fold: false,
        }
    }
}

impl<T> FolderPicker<T> {
    /// Also ignores combining marks after canonical decomposition of the query and names.
    /// Off by default. In either mode the original spelling is displayed.
    pub fn fold_diacritics(mut self, on: bool) -> Self {
        if self.fold != on {
            self.keys = self
                .items
                .iter()
                .map(|row| search_key(&row.name, on))
                .collect();
            self.fold = on;
        }
        self
    }

    /// Changes the words in the disabled row shown with no destinations or no matches.
    /// The default is "No folders".
    pub fn when_empty(mut self, words: impl Into<String>) -> Self {
        self.empty = words.into();
        self
    }
}

fn search_key(text: &str, fold: bool) -> String {
    let lower = text.to_lowercase();
    if fold {
        lower.nfd().filter(|c| !is_combining_mark(*c)).collect()
    } else {
        lower
    }
}

impl<T> MarkedNode<T> {
    /// Makes a row that opens a folder picker, even when it is empty. Folder labels are
    /// destinations, including folders with children. The opener's own id is never chosen.
    pub fn folder_picker(item: Item<T>, picker: FolderPicker<T>) -> Self {
        let mut node = Self::new(item);
        node.picker = Some(Box::new(picker));
        node
    }
}

/// The open level's displayed rows, selection, and pointer hover. Menu items are a drawing
/// projection. Activation always reads the source row from this mapping.
#[derive(Clone)]
pub(crate) struct Level<T> {
    picker: FolderPicker<T>,
    empty_id: T,
    raw: String,
    query: String,
    shown: Vec<Row<usize>>,
    pub(crate) pointer: Option<usize>,
    /// The placement area and scale at which the cascade last anchored this picker.
    pub(crate) anchor_space: Option<(Rect, f32)>,
    // A new opening owns new field gestures. A new row mapping invalidates a held result,
    // even if the same source is still at the same coordinates after an edit.
    #[cfg(feature = "host")]
    pub(super) opening: std::sync::Arc<()>,
    #[cfg(feature = "host")]
    pub(super) rows_version: std::sync::Arc<()>,
    #[cfg(feature = "host")]
    pub(crate) caret: Option<Rect>,
}

impl<T: Clone> Level<T> {
    fn menu(cascade: &Cascade<T>, picker: &FolderPicker<T>, empty_id: T) -> Menu<T> {
        let mut menu = cascade
            .build([], [], None)
            .access_keys(false)
            .with_filter(&picker.placeholder)
            .with_filter_undo();
        menu.picker = Some(Box::new(Self {
            picker: picker.clone(),
            empty_id,
            raw: String::new(),
            query: String::new(),
            shown: Vec::new(),
            pointer: None,
            anchor_space: None,
            #[cfg(feature = "host")]
            opening: std::sync::Arc::new(()),
            #[cfg(feature = "host")]
            rows_version: std::sync::Arc::new(()),
            #[cfg(feature = "host")]
            caret: None,
        }));
        refresh(&mut menu, ScrollAfterRows::Top);
        menu
    }

    pub(crate) fn count(&self) -> usize {
        self.shown.len()
    }

    /// The full tree's row count for sizing the card, including room for its empty row.
    pub(crate) fn card_rows(&self) -> usize {
        self.picker.items.len().max(1)
    }

    fn source(&self, row: usize) -> Option<usize> {
        Some(self.shown.get(row)?.id)
    }

    fn selected(&self) -> Option<usize> {
        let source = *self.picker.tree.selected()?;
        self.shown.binary_search_by_key(&source, |row| row.id).ok()
    }

    fn select(&mut self, row: usize) -> bool {
        self.source(row)
            .is_some_and(|source| self.picker.tree.select(&source).is_some())
    }

    fn choice(&self, row: usize) -> Option<T> {
        let source = self.source(row)?;
        self.picker.tree.index_of(&source)?;
        Some(self.picker.items[source].id.clone())
    }

    fn disclosure(&self, row: usize, r: Rect) -> Option<Rect> {
        let row = self.shown.get(row)?;
        (self.raw.trim().is_empty() && row.has_children)
            .then(|| Rect::new(r.x + indent(r, row.depth), r.y, DISCLOSURE.min(r.w), r.h))
    }

    pub(crate) fn has_icons(&self) -> bool {
        self.picker.items.iter().any(|item| !item.icon.is_empty())
    }

    /// Uses every destination's effective depth, including rows hidden by a query or fold.
    pub(crate) fn natural_width(&self, p: &mut Painter, text: f32, lead: f32) -> f32 {
        let empty = lead + p.measure(Face::Ui, text, &self.picker.empty) + 16.0;
        self.picker
            .items
            .iter()
            .fold(180.0_f32.max(empty), |width, item| {
                let indent = DISCLOSURE + ICON + (item.depth as f32 * INDENT).min(100.0);
                width.max(lead + indent + p.measure(Face::Ui, text, &item.name) + 16.0)
            })
    }

    pub(crate) fn draw_row(&self, p: &mut Painter, pal: &Palette, i: usize, r: Rect, text: f32) {
        let Some(row) = self.shown.get(i) else {
            p.text(
                Face::Ui,
                text,
                r.x + 9.0,
                r.cy(),
                &self.picker.empty,
                pal.faint,
                r.w - 17.0,
            );
            return;
        };
        let item = &self.picker.items[row.id];
        if let Some(d) = self.disclosure(i, r) {
            crate::glyph::draw_disclosure(
                p,
                d.cx(),
                d.cy(),
                10.0,
                f32::from(u8::from(row.expanded)),
                pal.muted,
            );
        }
        let mut x = r.x + indent(r, row.depth) + DISCLOSURE;
        if !item.icon.is_empty() {
            p.icon(item.icon, 14.0, x + ICON / 2.0, r.cy(), pal.muted);
            x += ICON;
        }
        p.text(
            Face::Ui,
            text,
            x,
            r.cy(),
            &item.name,
            pal.text,
            r.right() - x - 8.0,
        );
    }
}

fn indent(r: Rect, depth: usize) -> f32 {
    (depth as f32 * INDENT).min((r.w - DISCLOSURE - ICON - LABEL_ROOM).max(0.0))
}

/// How placement treats the viewport after the picker replaces its result rows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScrollAfterRows {
    Top,
    Clamp,
    Reveal,
}

fn refresh<T: Clone>(menu: &mut Menu<T>, scroll: ScrollAfterRows) {
    let level = menu.picker.as_mut().expect("folder picker level");
    level.shown = level
        .picker
        .tree
        .visible()
        .iter()
        .filter(|row| level.query.is_empty() || level.picker.keys[row.id].contains(&level.query))
        .cloned()
        .collect();
    if (scroll == ScrollAfterRows::Top || level.selected().is_none()) && !level.select(0) {
        level.picker.tree.deselect();
    }
    level.pointer = None;
    #[cfg(feature = "host")]
    {
        level.rows_version = std::sync::Arc::new(());
    }
    let items = if level.shown.is_empty() {
        vec![Item::new(level.empty_id.clone(), level.picker.empty.clone()).enabled(false)]
    } else {
        level
            .shown
            .iter()
            .map(|row| {
                let item = &level.picker.items[row.id];
                Item::new(item.id.clone(), &item.name).icon(item.icon)
            })
            .collect()
    };
    let selected = level.selected();
    menu.replace_picker_rows(items, selected, scroll);
}

pub(crate) fn refilter<T: Clone>(menu: &mut Menu<T>) -> bool {
    let raw = menu.query();
    if menu.picker.as_ref().expect("folder picker level").raw == raw {
        return false;
    }
    let raw = raw.to_owned();
    let level = menu.picker.as_mut().expect("folder picker level");
    level.query = search_key(raw.trim(), level.picker.fold);
    level.raw = raw;
    refresh(menu, ScrollAfterRows::Top);
    true
}

#[derive(Clone, Copy)]
pub(super) enum PickerKey {
    Field,
    Taken,
    Tab,
    Enter,
    Escape,
    Move(Nav),
    Branch(Key),
}

fn picker_key<T: Clone>(menu: &mut Menu<T>, key: &KeyName, mods: Mods, repeat: bool) -> PickerKey {
    let field = menu.filter_field_mut().expect("folder picker field");
    if field.field().preedit().is_some() {
        return PickerKey::Taken;
    }
    if is_focus_tab(key, mods) {
        return if repeat {
            PickerKey::Taken
        } else {
            PickerKey::Tab
        };
    }
    if matches!(key, KeyName::Escape | KeyName::Enter) && repeat {
        return PickerKey::Taken;
    }
    if mods != Mods::default() {
        return PickerKey::Field;
    }
    match key {
        KeyName::Enter => PickerKey::Enter,
        KeyName::Escape => PickerKey::Escape,
        KeyName::Up => PickerKey::Move(Nav::Up),
        KeyName::Down => PickerKey::Move(Nav::Down),
        KeyName::Home => PickerKey::Move(Nav::Home),
        KeyName::End => PickerKey::Move(Nav::End),
        KeyName::PageUp => PickerKey::Move(Nav::PageUp),
        KeyName::PageDown => PickerKey::Move(Nav::PageDown),
        KeyName::Left if field.text().trim().is_empty() => PickerKey::Branch(Key::Left),
        KeyName::Right if field.text().trim().is_empty() => PickerKey::Branch(Key::Right),
        _ => PickerKey::Field,
    }
}

pub(super) fn is_focus_tab(key: &KeyName, mods: Mods) -> bool {
    *key == KeyName::Tab && !mods.ctrl && !mods.control && !mods.alt
}

impl<T: Clone> Cascade<T> {
    /// The level of the open folder picker, including when the pointer's dwell opened it.
    /// None when the open path contains only ordinary menus.
    pub fn folder_picker_level(&self) -> Option<usize> {
        self.menus
            .len()
            .checked_sub(1)
            .filter(|&k| self.menus[k].picker.is_some())
    }

    /// Shows or clears uncommitted input-method text in the open picker's field. Its results
    /// and selection stay where they are. Returns [Outcome::Ignored] without an open picker.
    pub fn picker_preedit(&mut self, preedit: Option<Preedit>) -> Outcome<T> {
        let Some(k) = self.folder_picker_level() else {
            return Outcome::Ignored;
        };
        let restored = self.cancel_wait();
        let field = self.menus[k]
            .filter_field_mut()
            .expect("folder picker field");
        outcome(restored | field.field_mut().set_preedit(preedit))
    }

    /// Commits input-method text once through the open picker's field. A changed query
    /// selects the first match and scrolls to the top. Returns [Outcome::Ignored] without
    /// an open picker.
    pub fn picker_commit(&mut self, text: &str) -> Outcome<T> {
        let Some(k) = self.folder_picker_level() else {
            return Outcome::Ignored;
        };
        let restored = self.cancel_wait();
        let menu = &mut self.menus[k];
        let field = menu
            .filter_field_mut()
            .expect("folder picker field")
            .field_mut();
        let preedit = field.preedit().is_some();
        let changed = field.commit_ime(text);
        outcome(restored | changed | preedit | refilter(menu))
    }

    pub(super) fn picker_menu(&self, picker: &FolderPicker<T>, empty_id: T) -> Menu<T> {
        Level::menu(self, picker, empty_id)
    }

    pub(super) fn picker_select(&mut self, k: usize, row: usize) -> bool {
        let menu = &mut self.menus[k];
        if !menu.picker.as_mut().is_some_and(|p| p.select(row)) {
            return false;
        }
        menu.highlight(row)
    }

    fn picker_choose(&mut self, k: usize, row: usize) -> Outcome<T> {
        self.keep_open = false;
        if !self.menus[k]
            .items
            .get(row)
            .is_some_and(|item| item.enabled)
        {
            return Outcome::Nothing;
        }
        self.menus[k]
            .picker
            .as_ref()
            .and_then(|level| level.choice(row))
            .map_or(Outcome::Nothing, Outcome::Chosen)
    }

    pub(super) fn picker_click(&mut self, k: usize, x: f32, y: f32) -> Outcome<T> {
        let Some(row) = self.row_at(k, x, y) else {
            return Outcome::Nothing;
        };
        let menu = &mut self.menus[k];
        let rect = menu.row_rect(row);
        let level = menu.picker.as_mut().expect("folder picker level");
        if level
            .disclosure(row, rect)
            .is_some_and(|r| r.contains(x, y))
            && let Some(source) = level.source(row)
        {
            level.picker.tree.toggle(&source);
            refresh(menu, ScrollAfterRows::Clamp);
            return Outcome::Changed;
        }
        self.picker_choose(k, row)
    }

    pub(super) fn picker_key_typed(
        &mut self,
        k: usize,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        repeat: bool,
    ) -> Outcome<T> {
        let restored = self.cancel_wait();
        let action = picker_key(&mut self.menus[k], key, mods, repeat);
        let out = self.picker_action(k, action);
        if !matches!(action, PickerKey::Field) {
            return if restored && matches!(out, Outcome::Nothing) {
                Outcome::Changed
            } else {
                out
            };
        }
        let letter;
        let typed = if typed.is_none() && crate::keys::types_text(mods) {
            letter = match key {
                KeyName::Char(c) => Some(c.to_string()),
                KeyName::Space => Some(" ".to_owned()),
                _ => None,
            };
            letter.as_deref()
        } else {
            typed
        };
        let menu = &mut self.menus[k];
        let field = menu.filter_field_mut().expect("folder picker field");
        let used = !matches!(
            field.key(key, mods, typed, true, repeat),
            crate::controls::field::Outcome::Unused
        );
        let edited = refilter(menu);
        if restored || edited || used {
            Outcome::Changed
        } else {
            Outcome::Ignored
        }
    }

    fn picker_action(&mut self, k: usize, action: PickerKey) -> Outcome<T> {
        let menu = &mut self.menus[k];
        match action {
            PickerKey::Field => Outcome::Ignored,
            PickerKey::Taken => Outcome::Nothing,
            PickerKey::Tab => {
                self.picker_tab_forwarded = true;
                Outcome::Ignored
            }
            PickerKey::Escape if menu.query().is_empty() => {
                let opener = self.path[k - 1];
                self.close_after(k - 1);
                self.picker_escape_closed = true;
                self.focus = k - 1;
                self.hold_path(k - 1);
                self.menus[k - 1].hover = Some(opener);
                Outcome::Changed
            }
            PickerKey::Escape => {
                menu.filter_field_mut()
                    .expect("folder picker field")
                    .clear();
                refilter(menu);
                Outcome::Changed
            }
            // Not a folder that the scrollbar took out of view, first match of a query or not.
            // One that only the wheel did is still chosen, as it always was.
            PickerKey::Enter if menu.bar_had_pointer() && menu.lit_out_of_view() => {
                Outcome::Nothing
            }
            PickerKey::Enter => {
                let selected = menu.picker.as_ref().and_then(|p| p.selected());
                selected.map_or(Outcome::Nothing, |i| self.picker_choose(k, i))
            }
            PickerKey::Move(nav) => {
                let level = menu.picker.as_ref().expect("folder picker level");
                let rows = Rows::new(menu.look().row, menu.picker_body_height(), level.count());
                if let Some(to) = rows.nav(level.selected(), nav) {
                    self.picker_select(k, to);
                    Outcome::Changed
                } else {
                    Outcome::Nothing
                }
            }
            PickerKey::Branch(key) => {
                let level = menu.picker.as_mut().expect("folder picker level");
                let tree = &mut level.picker.tree;
                let before = tree.visible().len();
                if !tree.key(key, 1) {
                    return Outcome::Nothing;
                }
                if before != tree.visible().len() {
                    refresh(menu, ScrollAfterRows::Reveal);
                } else if let Some(row) = level.selected() {
                    menu.highlight(row);
                }
                Outcome::Changed
            }
        }
    }
}

pub(super) fn outcome<T>(changed: bool) -> Outcome<T> {
    if changed {
        Outcome::Changed
    } else {
        Outcome::Nothing
    }
}

#[cfg(test)]
#[path = "submenu_picker_tests.rs"]
mod tests;

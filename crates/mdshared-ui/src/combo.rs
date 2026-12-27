//! An editable combo box: a text field joined to a drop-down list of suggestions, for a font
//! picker, a path with recent entries, or any value that is usually one of a list but may be
//! typed. It is the typed sibling of [`crate::dropdown`].
//!
//! The model, [`ComboBox`], holds the text (a [`TextField`]), the suggestions, which of them
//! match the text, and, while it is open, the [`Menu`] that lists them. The caller owns the
//! field's rectangle (passed to every call that may open the list; after a scroll or a resize an
//! open list follows [`ComboBox::set_field`]), the keyboard focus, the label, and what a commit
//! means. Events go in and an [`Outcome`] comes back.
//!
//! - **Typing filters the list.** Every edit that changes the text keeps the suggestions that
//!   contain it, ignoring case, those that begin with it first and otherwise in the order
//!   given, and opens the list on them (it closes when none match). An empty text matches all.
//!   Nothing is highlighted by typing, so Enter still commits what was typed.
//! - **Arrows choose.** Closed, Down, Up, Alt+Down, Alt+Up and F4 open the list (all the
//!   suggestions when the text is one of them, with it highlighted; else the matches). Open, Up
//!   and Down move the highlight and stop at the ends. In a list made with
//!   [`ComboBox::with_groups`], Home and End go to the first and last options, and the page
//!   keys move by the number of fully exposed options (at least one). Otherwise Home and End
//!   stay with the text's caret and the page keys are taken without moving.
//!   The highlighted suggestion is shown in the list only; the text changes when it is chosen.
//! - **Enter commits**: the highlighted suggestion, put in the field, or with none highlighted
//!   the typed text, and closes the list ([`Outcome::Committed`]; read [`ComboBox::text`]).
//! - **Escape closes** the open list with the text as it is; with the list closed it is the
//!   caller's. Tab closes the list and is the caller's.
//! - The pointer: a press on the arrow button opens or closes the list; a click on a row (press
//!   and release on the same row) commits it; a press on the text keeps the list open and is
//!   the caller's to give to [`crate::textfield::FieldInput`]
//!   ([`ComboBox::input_area`], [`ComboBox::field_mut`]), so the caret still goes where it
//!   was clicked; a press anywhere else closes the list. After an edit through the input,
//!   call [`ComboBox::edited`] so that the list follows the text.
//! - When the field loses the keyboard, [`ComboBox::focus_lost`] closes the list. Whether the
//!   text is committed then is the caller's call.
//!
//! While the list is open give it pointer events first, as for any popup
//! ([`crate::popup`]): [`ComboBox::route_pointer`] and [`ComboBox::route_wheel`] (or
//! [`Menu::route_pointer`] and [`Menu::route_wheel`] through [`ComboBox::menu_mut`]). Draw the
//! list last with [`draw_combo_menu`].
//!
//! Deliberately not here: completing the text inline as it is typed (the selected tail of
//! Windows' autocomplete), fuzzy matching (`mdshared_app::fuzzy` ranks; give the ranked labels
//! to [`ComboBox::set_suggestions`]), reading the file system for a path, remembering recent
//! entries (`mdshared_app::recents`), a rendered preview of each font, motion, and the
//! accessible node (`a11y::editable_combo_box` from [`ComboBox::text`] and [`ComboBox::is_open`],
//! and the open list's rows, `a11y::combo_list`, both feature `a11y`).
//! Not seen by a person.

use crate::anim::{Animator, AsId};
use crate::controls::field::{ERROR_H, ERROR_TEXT, PAD, RADIUS, TEXT, error_ink};
use crate::gfx::{Face, Painter, Rect, mix};
use crate::glyph;
use crate::keys::{KeyName, Mods};
use crate::menu::{Around, Item, Menu, MenuBarHold};
use crate::textfield::{FieldArea, FieldColors, FieldHit, TextField};
use crate::theme::Palette;
use std::time::{Duration, Instant};

pub use crate::controls::field::HEIGHT;

/// The width of the arrow button at the right of the field, in logical px.
pub const ARROW_W: f32 = 28.0;

/// The gap between the field and the list, in logical px, as [`crate::dropdown::MENU_GAP`].
pub const MENU_GAP: f32 = 4.0;

/// The most rows the list holds; matches past it are left out. The list scrolls within it.
pub const MAX_ROWS: usize = 200;

/// What an event did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Not the combo box's: a key it does not use, a press elsewhere while closed, a press on
    /// the text (give it to the field's input).
    Unused,
    /// Taken, nothing shows a change.
    None,
    /// Taken; redraw (the highlight moved, a button is held).
    Redraw,
    /// An editing key; `true` when the text changed (the list follows it).
    Edited(bool),
    /// The list opened.
    Opened,
    /// The list closed with nothing committed.
    Closed,
    /// The text is committed: a suggestion chosen, or Enter on typed text. The list is closed.
    Committed,
}

/// What a point is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Hit {
    /// Off the field.
    #[default]
    Outside,
    /// The text.
    Text,
    /// The arrow button.
    Arrow,
}

struct Group {
    end: usize,
    name: Option<String>,
}

#[derive(Clone, Copy)]
enum MenuPress {
    Option(usize),
    Background,
}

/// An editable combo box's text, suggestions and open list. See the module doc.
pub struct ComboBox {
    field: TextField,
    placeholder: String,
    error: Option<String>,
    suggestions: Vec<String>,
    /// The muted secondary value of each suggestion, parallel to `suggestions`; empty for a
    /// suggestion with none ([`ComboBox::with_details`]).
    details: Vec<String>,
    /// Source blocks in declaration order. Empty when the data has no named block.
    groups: Vec<Group>,
    /// The suggestions the list shows, as indices into `suggestions`, in the list's order.
    shown: Vec<usize>,
    menu: Option<Menu<usize>>,
    /// A press on the arrow button is held.
    arrow_held: bool,
    /// The option or background a press in the open list went down on.
    menu_pressed: Option<MenuPress>,
    /// The press on the list's scrollbar, which outlives the list.
    bar_hold: MenuBarHold,
    /// The open list shows every suggestion, not the matches ([`ComboBox::open`]).
    all: bool,
    /// The list's rows are drawn in high contrast ([`ComboBox::set_high_contrast`]).
    high_contrast: bool,
    /// A commit replaces the text as one undoable step ([`ComboBox::with_undo`]).
    undo_commit: bool,
    /// The row whose value is the text carries a check ([`ComboBox::with_check`]).
    check: bool,
    /// The suggestion the last commit chose, until [`ComboBox::take_chosen`] takes it.
    #[cfg_attr(not(feature = "host"), allow(dead_code))]
    chosen: Option<usize>,
    /// How many times the list was built or closed; the host's damage tells a rebuilt list
    /// (placed only when drawn) from a moved highlight by it.
    #[cfg_attr(not(feature = "host"), allow(dead_code))]
    builds: u32,
    #[cfg(feature = "host")]
    swallow_escape: bool,
    #[cfg(feature = "host")]
    swallow_release: Option<crate::host::Button>,
}

impl Default for ComboBox {
    fn default() -> ComboBox {
        ComboBox::new(Vec::<String>::new())
    }
}

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl crate::press::LetGo for ComboBox {
    fn let_go(&mut self) -> bool {
        self.cancel()
    }
}

impl ComboBox {
    /// An empty combo box offering `suggestions`, in the order given. Empty strings are left
    /// out; duplicates are kept as given.
    pub fn new<S: Into<String>>(suggestions: impl IntoIterator<Item = S>) -> ComboBox {
        let mut c = ComboBox {
            field: TextField::new(),
            placeholder: String::new(),
            error: None,
            suggestions: Vec::new(),
            details: Vec::new(),
            groups: Vec::new(),
            shown: Vec::new(),
            menu: None,
            arrow_held: false,
            menu_pressed: None,
            bar_hold: MenuBarHold::default(),
            all: false,
            high_contrast: false,
            undo_commit: false,
            check: false,
            chosen: None,
            builds: 0,
            #[cfg(feature = "host")]
            swallow_escape: false,
            #[cfg(feature = "host")]
            swallow_release: None,
        };
        c.suggestions = clean(suggestions);
        c.details = vec![String::new(); c.suggestions.len()];
        c
    }

    /// The same combo box with `text` drawn while the text is empty.
    pub fn with_placeholder(mut self, text: impl Into<String>) -> ComboBox {
        self.placeholder = text.into();
        self
    }

    /// The same combo box with `text` in the field, caret at the end.
    pub fn with_text(mut self, text: &str) -> ComboBox {
        self.field.set_text(text);
        self
    }

    /// The text in the field.
    pub fn text(&self) -> &str {
        self.field.text()
    }

    /// Replaces the text from the application's side, caret at the end. An open list closes.
    pub fn set_text(&mut self, text: &str) {
        self.field.set_text(text);
        self.close();
    }

    /// The suggestions, in the order given.
    pub fn suggestions(&self) -> &[String] {
        &self.suggestions
    }

    /// Replaces the suggestions (a new list of recent paths, the fonts once they are read).
    /// Empty strings are left out. An open list is filtered again by the text; it closes when
    /// nothing matches.
    pub fn set_suggestions<S: Into<String>>(&mut self, suggestions: impl IntoIterator<Item = S>) {
        let list = clean(suggestions);
        let details = vec![String::new(); list.len()];
        self.replace_suggestions(list, details, Vec::new());
    }

    /// [`set_suggestions`](Self::set_suggestions) for suggestions with a muted secondary value
    /// each, given as `(title, detail)`: the title is the row's label, the detail is drawn
    /// muted at the right of the row (as a menu draws a shortcut). A pair with an empty title
    /// is left out; an empty detail is a row with a title only. See
    /// [`ComboBox::with_details`] for what the field shows and what is searched.
    pub fn set_suggestions_with_details<S: Into<String>, D: Into<String>>(
        &mut self,
        suggestions: impl IntoIterator<Item = (S, D)>,
    ) {
        let (list, details): (Vec<String>, Vec<String>) = suggestions
            .into_iter()
            .map(|(s, d)| (s.into(), d.into()))
            .filter(|(s, _)| !s.is_empty())
            .unzip();
        self.replace_suggestions(list, details, Vec::new());
    }

    /// The same combo box with these suggestions, each a `(title, detail)` pair, in place of
    /// the ones it has ([`set_suggestions_with_details`](Self::set_suggestions_with_details)).
    ///
    /// **What the field shows.** A row with a detail is a title for people and a value for the
    /// program ("Sonnet 5.5" and `claude-sonnet-5-5`). Choosing it puts the *detail* in the
    /// field, since that is the value that is kept and the one a person types for a model that
    /// is not listed; the title shows in the list only. A row with no detail puts its title in
    /// the field, as every row of a list made by [`ComboBox::new`] does
    /// ([`ComboBox::value`] is the text a row puts). The text is matched against both the
    /// title and the detail, ignoring case, so "sonnet" and "5-5" each find the row; a row
    /// whose title or detail begins with the text comes first. The check
    /// ([`with_check`](Self::with_check)) goes on the row whose value is the text.
    pub fn with_details<S: Into<String>, D: Into<String>>(
        mut self,
        suggestions: impl IntoIterator<Item = (S, D)>,
    ) -> ComboBox {
        self.set_suggestions_with_details(suggestions);
        self
    }

    /// The same combo box with ordered groups of `(title, detail)` suggestions. See
    /// [`set_suggestions_with_groups`](Self::set_suggestions_with_groups) for how the
    /// groups are displayed and how their options are numbered.
    pub fn with_groups<N, I, S, D>(mut self, groups: impl IntoIterator<Item = (N, I)>) -> Self
    where
        N: Into<String>,
        I: IntoIterator<Item = (S, D)>,
        S: Into<String>,
        D: Into<String>,
    {
        self.set_suggestions_with_groups(groups);
        self
    }

    /// Replaces all suggestions with ordered blocks. Suggestion indices count options across
    /// blocks in the order given, skipping empty titles. Each nonempty block with a name
    /// gets a heading when it has a visible option. Repeated names label separate blocks,
    /// and empty or whitespace-only names leave their blocks unlabelled. If no named block
    /// survives, the box behaves as a flat list.
    ///
    /// [`matches`](Self::matches) still ranks titles and details across the full list before
    /// applying the cap. [`shown`](Self::shown) puts those matches in block order and keeps
    /// their rank within each block. An open list keeps its mode and the first displayed
    /// match for the previously highlighted value, if there is one.
    pub fn set_suggestions_with_groups<N, I, S, D>(
        &mut self,
        groups: impl IntoIterator<Item = (N, I)>,
    ) where
        N: Into<String>,
        I: IntoIterator<Item = (S, D)>,
        S: Into<String>,
        D: Into<String>,
    {
        let mut list = Vec::new();
        let mut details = Vec::new();
        let mut blocks = Vec::new();
        for (name, options) in groups {
            let start = list.len();
            for (title, detail) in options {
                let (title, detail) = (title.into(), detail.into());
                if !title.is_empty() {
                    list.push(title);
                    details.push(detail);
                }
            }
            if start < list.len() {
                let name = name.into();
                blocks.push(Group {
                    end: list.len(),
                    name: (!name.trim().is_empty()).then_some(name),
                });
            }
        }
        if blocks.iter().all(|group| group.name.is_none()) {
            blocks.clear();
        }
        self.replace_suggestions(list, details, blocks);
    }

    /// The text suggestion `i` puts in the field when it is chosen: its detail when it has
    /// one, else its title. `None` when `i` is out of range.
    pub fn value(&self, i: usize) -> Option<&str> {
        let title = self.suggestions.get(i)?;
        Some(match self.details.get(i).map(String::as_str) {
            Some(d) if !d.is_empty() => d,
            _ => title,
        })
    }

    /// The muted secondary value of suggestion `i`: empty when it has none or `i` is out of
    /// range.
    pub fn detail(&self, i: usize) -> &str {
        self.details.get(i).map_or("", String::as_str)
    }

    /// The same combo box with a check on the row whose value ([`ComboBox::value`]) is the
    /// text in the field, as a drop-down's list ticks the chosen option: the same row height,
    /// padding and check. Off by default, so a combo box made before this draws as it did; with
    /// it on, every row keeps room for the check.
    pub fn with_check(mut self, on: bool) -> ComboBox {
        self.set_check(on);
        self
    }

    /// [`with_check`](Self::with_check) on a combo box already made; an open list is built
    /// again.
    pub fn set_check(&mut self, on: bool) {
        if self.check != on {
            self.check = on;
            self.rebuild_open();
        }
    }

    /// Makes choosing a suggestion one undoable step, for a field with undo on
    /// ([`TextField::set_undo`]; this turns it on). Without it a commit puts the text in with
    /// [`TextField::set_text`], which forgets the history, and the field's undo and redo
    /// start afresh as before.
    pub fn with_undo(mut self) -> ComboBox {
        self.set_undo(true);
        self
    }

    /// [`with_undo`](Self::with_undo) as a setter, on or off. Turning it off turns the field's
    /// undo off, which forgets its history.
    pub fn set_undo(&mut self, on: bool) {
        self.undo_commit = on;
        self.field.set_undo(on);
    }

    /// Puts suggestion `i`'s value ([`ComboBox::value`]) in the field and closes the list,
    /// whether or not the list is open and whether or not the row is in
    /// [`shown`](Self::shown): the answer to a click on a row a screen reader reports.
    /// [`Outcome::Committed`]; [`Outcome::None`] with nothing changed when `i` is out of
    /// range. It is what moving the highlight to the row and pressing Enter does. With
    /// [`with_undo`](Self::with_undo) the text is replaced as one undoable step.
    pub fn choose(&mut self, i: usize) -> Outcome {
        if i >= self.suggestions.len() {
            return Outcome::None;
        }
        self.put_value(i);
        self.close();
        Outcome::Committed
    }

    /// The suggestion the last commit put in the field, once: `None` after a commit of the
    /// typed text, or when it was taken already.
    #[cfg_attr(not(feature = "host"), allow(dead_code))]
    pub(crate) fn take_chosen(&mut self) -> Option<usize> {
        self.chosen.take()
    }

    /// Takes the open list out of the combo box, leaving it closed: for a host that holds the
    /// list itself (the settings form keeps it where a drop-down's menu is kept).
    pub(crate) fn take_list(&mut self) -> Option<Menu<usize>> {
        self.shown.clear();
        self.all = false;
        self.menu_pressed = None;
        self.menu.take()
    }

    /// How many times the list was built or closed.
    #[cfg_attr(not(feature = "host"), allow(dead_code))]
    pub(crate) fn builds(&self) -> u32 {
        self.builds
    }

    fn replace_suggestions(&mut self, list: Vec<String>, details: Vec<String>, groups: Vec<Group>) {
        let kept = self
            .highlighted()
            .and_then(|i| self.value(i))
            .map(str::to_owned);
        self.suggestions = list;
        self.details = details;
        self.groups = groups;
        if let Some(field) = self.menu_field() {
            if self.all {
                self.show_all(field, None);
            } else {
                self.open_matching(field, None);
            }
            if let Some(text) = kept
                && let Some(row) = self
                    .shown
                    .iter()
                    .position(|&k| self.value(k) == Some(text.as_str()))
                && let Some(menu) = self.menu.as_mut()
            {
                menu.highlight(row);
            }
        }
    }

    /// The suggestions that match `text`, as indices into [`ComboBox::suggestions`]: those that
    /// contain it, ignoring case, those that begin with it first, otherwise in the given order;
    /// all of them for an empty text; at most [`MAX_ROWS`].
    pub fn matches(&self, text: &str) -> Vec<usize> {
        let needle = text.to_lowercase();
        let mut begins = Vec::new();
        let mut within = Vec::new();
        for (i, s) in self.suggestions.iter().enumerate() {
            let hay = s.to_lowercase();
            let detail = self.detail(i).to_lowercase();
            if hay.starts_with(&needle) || (!detail.is_empty() && detail.starts_with(&needle)) {
                begins.push(i);
            } else if hay.contains(&needle) || (!detail.is_empty() && detail.contains(&needle)) {
                within.push(i);
            }
        }
        begins.extend(within);
        begins.truncate(MAX_ROWS);
        begins
    }

    /// The suggestions the open list shows, as indices into [`ComboBox::suggestions`]; empty
    /// while closed.
    pub fn shown(&self) -> &[usize] {
        if self.menu.is_some() {
            &self.shown
        } else {
            &[]
        }
    }

    /// The suggestion the list's highlight is on, as an index into
    /// [`ComboBox::suggestions`], if the list is open and one is highlighted.
    pub fn highlighted(&self) -> Option<usize> {
        let row = self.menu.as_ref()?.hover?;
        self.shown.get(row).copied()
    }

    /// The field the text is kept in.
    pub fn field(&self) -> &TextField {
        &self.field
    }

    /// The field, for [`crate::textfield::FieldInput`]. After an edit through it, call
    /// [`ComboBox::edited`].
    pub fn field_mut(&mut self) -> &mut TextField {
        &mut self.field
    }

    /// The text was edited from outside the model (through
    /// [`crate::textfield::FieldInput`] or `field_mut`): the list follows it, as it does a
    /// typed key. `field` is where the field is now. [`Outcome::Opened`] when the list opened,
    /// [`Outcome::Closed`] when it closed, [`Outcome::Redraw`] when it changed while open.
    pub fn edited(&mut self, field: Rect) -> Outcome {
        let was_open = self.is_open();
        self.open_matching(field, None);
        match (was_open, self.is_open()) {
            (false, true) => Outcome::Opened,
            (true, false) => Outcome::Closed,
            (true, true) => Outcome::Redraw,
            (false, false) => Outcome::None,
        }
    }

    /// The error message under the box, if any.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Sets the error message: the frame turns the danger ink and the message goes under it.
    pub fn set_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    /// Removes the error message and its band.
    pub fn clear_error(&mut self) {
        self.error = None;
    }

    /// The height the field wants: [`HEIGHT`], plus [`ERROR_H`] while there is an error.
    pub fn height(&self) -> f32 {
        HEIGHT + if self.error.is_some() { ERROR_H } else { 0.0 }
    }

    /// Whether the list is open.
    pub fn is_open(&self) -> bool {
        self.menu.is_some()
    }

    /// The open list, for its rectangle and for [`crate::popup`]'s routing.
    pub fn menu(&self) -> Option<&Menu<usize>> {
        self.menu.as_ref()
    }

    /// The open list, to route the pointer and the wheel ([`ComboBox::route_pointer`], or
    /// [`Menu::route_pointer`]).
    pub fn menu_mut(&mut self) -> Option<&mut Menu<usize>> {
        self.menu.as_mut()
    }

    /// Whether the left press that is down began on the list's scrollbar, also when the list has
    /// closed or was built again since.
    pub(crate) fn bar_press_down(&self) -> bool {
        self.bar_hold.is_down(self.menu.as_ref())
    }

    /// Opens the list under `field` on the suggestions that match the text; all of them when
    /// the text is one of them (ignoring case; it is highlighted) or matches none, as Windows'
    /// drop button always shows the list. [`Outcome::Opened`], [`Outcome::Redraw`] when it was
    /// open, [`Outcome::Closed`] when an open list could not be placed by `field`, and
    /// [`Outcome::None`] with no suggestions or a `field` that cannot be used.
    pub fn open(&mut self, field: Rect) -> Outcome {
        let was_open = self.is_open();
        let text = self.field.text().to_lowercase();
        let exact = (0..self.suggestions.len())
            .position(|i| self.value(i).is_some_and(|v| v.to_lowercase() == text));
        if exact.is_some() || self.matches(self.field.text()).is_empty() {
            self.show_all(field, exact);
        } else {
            self.open_matching(field, None);
        }
        match (was_open, self.is_open()) {
            (false, true) => Outcome::Opened,
            (true, true) => Outcome::Redraw,
            (true, false) => Outcome::Closed,
            (false, false) => Outcome::None,
        }
    }

    /// Turns the high-contrast look of the list's rows on or off ([`Menu::set_high_contrast`]);
    /// kept across every rebuild of the list.
    pub fn set_high_contrast(&mut self, on: bool) {
        self.high_contrast = on;
        if let Some(menu) = self.menu.as_mut() {
            menu.set_high_contrast(on);
        }
    }

    /// Closes the list with nothing committed. `true` when it was open.
    pub fn close(&mut self) -> bool {
        self.menu_pressed = None;
        self.shown.clear();
        self.all = false;
        self.bar_hold.note_closing(self.menu.as_ref());
        let was = self.menu.take().is_some();
        if was {
            self.builds = self.builds.wrapping_add(1);
        }
        was
    }

    /// The field lost the keyboard: the list closes and a held press is let go. `true` when
    /// anything changed.
    pub fn focus_lost(&mut self) -> bool {
        let held = std::mem::take(&mut self.arrow_held);
        let bar = self.bar_hold.cancel(self.menu.as_mut());
        self.close() || held || bar
    }

    /// Moves an open list to `field`, where the field now is (a scroll, a resize). A closed
    /// list, or a `field` that cannot be used, is left alone.
    pub fn set_field(&mut self, field: Rect) {
        if !usable(field) {
            return;
        }
        if let Some(menu) = self.menu.as_mut() {
            let around = Around::Clear(anchor(field));
            if menu.around == Some(around) && menu.min_w == field.w.max(0.0) {
                return;
            }
            menu.set_around(around);
            menu.set_min_width(field.w);
            if let Some(row) = menu.hover {
                menu.highlight(row);
            }
        }
    }

    /// A key while the keyboard is on the combo box; `typed` is the key event's text and
    /// `clipboard` lets Ctrl+C, X and V use the clipboard. `field` is where the field is now.
    /// See the module doc for the keys.
    pub fn key(
        &mut self,
        field: Rect,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clipboard: bool,
    ) -> Outcome {
        let plain = !mods.ctrl && !mods.alt && !mods.control && !mods.shift;
        let alt_arrow =
            mods.alt && !mods.ctrl && !mods.control && matches!(key, KeyName::Up | KeyName::Down);
        let f4 = *key == KeyName::F(4) && !mods.alt && !mods.ctrl && !mods.control;
        if self.is_open() {
            let after_bar = self.row_after_bar();
            // A suggestion that cannot be seen is shown first, not chosen.
            if (alt_arrow || f4 || (plain && *key == KeyName::Enter))
                && self.menu.as_mut().is_some_and(Menu::enter_brings_back)
            {
                return Outcome::Redraw;
            }
            match key {
                _ if alt_arrow || f4 => {
                    return if self.highlighted().is_some() {
                        self.commit_highlight()
                    } else {
                        self.close();
                        Outcome::Closed
                    };
                }
                KeyName::Escape if plain => {
                    self.close();
                    return Outcome::Closed;
                }
                KeyName::Tab => {
                    self.close();
                    return Outcome::Unused;
                }
                KeyName::Enter if plain => {
                    if self.highlighted().is_some() {
                        return self.commit_highlight();
                    }
                    self.close();
                    return Outcome::Committed;
                }
                KeyName::Up
                | KeyName::Down
                | KeyName::Home
                | KeyName::End
                | KeyName::PageUp
                | KeyName::PageDown
                    if plain && !self.groups.is_empty() =>
                {
                    return self.grouped_key(key);
                }
                KeyName::Up | KeyName::Down if plain => {
                    let n = self.shown.len();
                    let Some(menu) = self.menu.as_mut() else {
                        return Outcome::None;
                    };
                    let to = match (key, menu.hover) {
                        (KeyName::Down, None) => after_bar.unwrap_or(0),
                        (KeyName::Down, Some(k)) => (k + 1).min(n.saturating_sub(1)),
                        (_, None) => after_bar.unwrap_or(n.saturating_sub(1)),
                        (_, Some(k)) => k.saturating_sub(1),
                    };
                    return if menu.hover != Some(to) && menu.highlight(to) {
                        Outcome::Redraw
                    } else {
                        Outcome::None
                    };
                }
                KeyName::PageUp | KeyName::PageDown => return Outcome::None,
                _ => {}
            }
        } else {
            if alt_arrow || f4 || (plain && matches!(key, KeyName::Up | KeyName::Down)) {
                return self.open(field);
            }
            if plain && *key == KeyName::Enter {
                return Outcome::Committed;
            }
        }
        match key {
            KeyName::Enter | KeyName::Escape | KeyName::Tab | KeyName::Up | KeyName::Down => {
                Outcome::Unused
            }
            _ => match self.field.handle_key(key, mods, typed, clipboard) {
                Some(true) => {
                    self.open_matching(field, None);
                    Outcome::Edited(true)
                }
                Some(false) => Outcome::Edited(false),
                None => Outcome::Unused,
            },
        }
    }

    /// Where Up and Down go on in a list whose scrollbar had the pointer: the row of the text,
    /// or the first row in view when that one is not.
    fn row_after_bar(&self) -> Option<usize> {
        let text = self.field.text().to_lowercase();
        let is_text = |k: usize| self.value(k).is_some_and(|v| v.to_lowercase() == text);
        let menu = self.menu.as_ref()?;
        menu.row_after_bar(self.shown.iter().position(|&k| is_text(k)))
    }

    fn grouped_key(&mut self, key: &KeyName) -> Outcome {
        let after_bar = self.row_after_bar();
        let Some(menu) = &mut self.menu else {
            return Outcome::None;
        };
        let last = self.shown.len().saturating_sub(1);
        let to = match key {
            KeyName::Home => 0,
            KeyName::End => last,
            KeyName::Up => menu
                .hover
                .map_or(after_bar.unwrap_or(last), |i| i.saturating_sub(1)),
            KeyName::Down => menu
                .hover
                .map_or(after_bar.unwrap_or(0), |i| i.saturating_add(1).min(last)),
            KeyName::PageUp => menu
                .hover
                .map_or(last, |i| i.saturating_sub(menu.exposed_page())),
            KeyName::PageDown => menu
                .hover
                .map_or(0, |i| i.saturating_add(menu.exposed_page()).min(last)),
            _ => return Outcome::Unused,
        };
        if menu.reveal_option(to) {
            Outcome::Redraw
        } else {
            Outcome::None
        }
    }

    /// Where the text is drawn: [`PAD`] in from the left, short of the arrow button.
    pub fn text_rect(&self, r: Rect) -> Rect {
        Rect::new(r.x + PAD, r.y, (r.w - PAD - ARROW_W).max(0.0), r.h)
    }

    /// The arrow button: [`ARROW_W`] wide at the right of `r` (narrower when `r` is).
    pub fn arrow_rect(&self, r: Rect) -> Rect {
        let w = ARROW_W.min(r.w.max(0.0));
        Rect::new(r.right() - w, r.y, w, r.h.max(0.0))
    }

    /// What a point in `r` is over, changing nothing.
    pub fn hit(&self, r: Rect, x: f32, y: f32) -> Hit {
        if !usable(r) || !r.contains(x, y) {
            Hit::Outside
        } else if self.arrow_rect(r).contains(x, y) {
            Hit::Arrow
        } else {
            Hit::Text
        }
    }

    /// The frame and shaped text geometry for [`crate::textfield::FieldInput`], with `scale`
    /// from the painter; the arrow button is left out.
    pub fn input_area(&self, r: Rect, scale: f32) -> FieldArea {
        let r = if usable(r) { r } else { Rect::default() };
        let frame = Rect::new(r.x, r.y, (r.w - ARROW_W).max(0.0), r.h);
        FieldArea::new(
            frame,
            FieldHit {
                area: self.text_rect(r),
                face: Face::Ui,
                size: TEXT,
                scale,
            },
        )
    }

    /// The pointer moved: an open list's highlight follows it, and is dropped off the list (so
    /// Enter then commits the typed text), as [`Menu::route_pointer`] does. `true` when it
    /// changed.
    pub fn pointer(&mut self, x: f32, y: f32) -> bool {
        match &mut self.menu {
            Some(menu) if x.is_finite() && y.is_finite() => menu.pointer_with_bar(x, y),
            _ => false,
        }
    }

    /// A primary press at `(x, y)`; `field` is where the field is. On an open list's row the
    /// row is remembered for the release ([`Outcome::Redraw`]). On the arrow button the list
    /// opens or closes ([`Outcome::Opened`], [`Outcome::Closed`]) and the button is held. On
    /// the text, [`Outcome::Unused`] and the list stays: give the press to the field's input.
    /// Anywhere else an open list closes ([`Outcome::Closed`]); a closed one answers
    /// [`Outcome::Unused`].
    ///
    /// A press on the open list's scrollbar is the bar's: the thumb is held, or the track pages
    /// towards the press and repeats while it is held ([`bar_deadline`](Self::bar_deadline)).
    /// The repeat is timed from the system's clock; [`press_at`](Self::press_at) takes the time.
    pub fn press(&mut self, field: Rect, x: f32, y: f32) -> Outcome {
        self.press_at(field, x, y, Instant::now())
    }

    /// [`press`](Self::press) with the time of the event, from which a held scrollbar track's
    /// repeat is timed.
    pub fn press_at(&mut self, field: Rect, x: f32, y: f32, now: Instant) -> Outcome {
        self.arrow_held = false;
        self.menu_pressed = None;
        self.bar_hold.clear_for_new_press();
        if let Some(menu) = &mut self.menu
            && x.is_finite()
            && y.is_finite()
            && menu.contains(x, y)
        {
            // A press on the scrollbar is the bar's: no row is remembered.
            if self.bar_hold.press(menu, x, y, now) {
                return Outcome::Redraw;
            }
            menu.pointer(x, y);
            self.menu_pressed = menu
                .hover
                .map(MenuPress::Option)
                .or_else(|| (!self.groups.is_empty()).then_some(MenuPress::Background));
            return Outcome::Redraw;
        }
        match self.hit(field, x, y) {
            Hit::Arrow => {
                self.arrow_held = true;
                if self.close() {
                    Outcome::Closed
                } else {
                    match self.open(field) {
                        Outcome::Opened => Outcome::Opened,
                        _ => Outcome::Redraw,
                    }
                }
            }
            Hit::Text => Outcome::Unused,
            Hit::Outside => {
                if self.close() {
                    Outcome::Closed
                } else {
                    Outcome::Unused
                }
            }
        }
    }

    /// The button-up at `(x, y)`. On the row the press went down on, that suggestion is
    /// committed ([`Outcome::Committed`]). A held arrow button is let go
    /// ([`Outcome::Redraw`]). Otherwise [`Outcome::Unused`].
    pub fn release(&mut self, x: f32, y: f32) -> Outcome {
        // Whatever the point is, and even if the list closed or was built again meanwhile: the
        // release of a press on the scrollbar is the bar's.
        if let Some(redraw) = self.bar_hold.release(self.menu.as_mut(), x, y) {
            self.menu_pressed = None;
            return if redraw {
                Outcome::Redraw
            } else {
                Outcome::None
            };
        }
        let pressed = self.menu_pressed.take();
        if let Some(menu) = &mut self.menu
            && let Some(pressed) = pressed
        {
            let grouped = !self.groups.is_empty();
            let valid = x.is_finite() && y.is_finite();
            let changed = (valid || grouped) && menu.pointer(x, y);
            if let MenuPress::Option(row) = pressed
                && menu.hover == Some(row)
            {
                return self.commit_highlight();
            }
            if grouped && changed {
                return Outcome::Redraw;
            }
            return Outcome::None;
        }
        if std::mem::take(&mut self.arrow_held) {
            return Outcome::Redraw;
        }
        Outcome::Unused
    }

    /// Whether a press on the arrow button is held: draw it pressed.
    pub fn arrow_held(&self) -> bool {
        self.arrow_held
    }

    /// The wheel turned by `dy` logical px over `(x, y)`: an open list under the pointer
    /// scrolls. `true` when it moved.
    pub fn wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        match &mut self.menu {
            Some(menu) if dy.is_finite() && menu.contains(x, y) => menu.scroll_by(dy),
            _ => false,
        }
    }

    /// When the held track of the open list's scrollbar pages again, or `None`: wake then and
    /// call [`bar_tick`](Self::bar_tick). The host's route sets a timer for it itself.
    pub fn bar_deadline(&self) -> Option<Instant> {
        self.menu.as_ref()?.bar_deadline()
    }

    /// Pages the open list again if the held track's repeat is due at `now`. `true` when the
    /// list is to be drawn again.
    pub fn bar_tick(&mut self, now: Instant) -> bool {
        self.menu
            .as_mut()
            .is_some_and(|menu| menu.bar_tick(now).redraw())
    }

    /// Drops a press under way (the window lost the pointer); the list stays open. `true` when
    /// there was one.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) -> bool {
        let bar = self.bar_hold.cancel(self.menu.as_mut());
        let had = self.arrow_held || self.menu_pressed.is_some() || bar;
        self.arrow_held = false;
        self.menu_pressed = None;
        had
    }

    /// Everything [`draw_combo`] can paint for a field in `r`: the box and the error band (not
    /// the list: [`Menu::drawn_bounds`]). `None` when `r` cannot be drawn.
    pub fn damage_rect(&self, r: Rect) -> Option<Rect> {
        if !usable(r) {
            return None;
        }
        let band = if self.error.is_some() { ERROR_H } else { 0.0 };
        Some(Rect::new(r.x, r.y, r.w, r.h + band))
    }

    fn commit_highlight(&mut self) -> Outcome {
        match self.highlighted() {
            Some(i) => self.choose(i),
            None => {
                self.close();
                self.chosen = None;
                Outcome::Committed
            }
        }
    }

    /// Puts the value of suggestion `i` in the field, as one undoable step when asked to.
    fn put_value(&mut self, i: usize) {
        let text = self.value(i).unwrap_or_default().to_owned();
        if self.undo_commit {
            self.field.replace_as_step(&text);
        } else {
            self.field.set_text(&text);
        }
        self.chosen = Some(i);
    }

    /// Builds an open list again from what it shows now, keeping its highlight.
    fn rebuild_open(&mut self) {
        if let Some(field) = self.menu_field() {
            let row = self.menu.as_ref().and_then(|m| m.hover);
            self.build(field, row);
        }
    }

    /// The field's rectangle an open list was placed by.
    fn menu_field(&self) -> Option<Rect> {
        match self.menu.as_ref()?.around? {
            Around::Clear(a) => Some(Rect::new(a.x, a.y + MENU_GAP, a.w, a.h - 2.0 * MENU_GAP)),
            _ => None,
        }
    }

    /// Opens (or rebuilds) the list on every suggestion, `exact` highlighted.
    fn show_all(&mut self, field: Rect, exact: Option<usize>) {
        let n = self.suggestions.len();
        // Keep the exact one in the list even past MAX_ROWS.
        let start = exact.map_or(0, |e| e.saturating_sub(MAX_ROWS - 1));
        self.shown = (start..n.min(start + MAX_ROWS)).collect();
        let row = exact.and_then(|e| self.shown.iter().position(|&k| k == e));
        self.build(field, row);
        self.all = self.menu.is_some();
    }

    /// Opens (or rebuilds) the list on the matches of the text, or closes it when none match.
    fn open_matching(&mut self, field: Rect, highlight: Option<usize>) {
        self.all = false;
        self.shown = self.matches(self.field.text());
        if !self.groups.is_empty() {
            // Stable sort leaves the search rank within a block intact, after the search cap.
            let groups = &self.groups;
            self.shown.sort_by_key(|&i| group_of(groups, i));
        }
        if self.shown.is_empty() {
            self.close();
        } else {
            self.build(field, highlight);
        }
    }

    fn build(&mut self, field: Rect, highlight: Option<usize>) {
        if self.shown.is_empty() || !usable(field) {
            self.close();
            return;
        }
        let text = self.field.text();
        let items: Vec<Item<usize>> = self
            .shown
            .iter()
            .map(|&k| {
                let mut item = Item::new(k, self.suggestions[k].clone());
                // The detail is set as it is, not through `Item::hint`, which words a
                // shortcut the platform's way.
                item.hint = self.details[k].clone();
                if self.check {
                    item = item.checked(self.value(k) == Some(text));
                }
                item
            })
            .collect();
        let mut menu = Menu::new(items, field.x, field.bottom(), false).min_width(field.w);
        if !self.groups.is_empty() {
            let mut previous = None;
            let boundaries = self.shown.iter().enumerate().filter_map(|(row, &i)| {
                let block = group_of(&self.groups, i);
                if previous.replace(block) == Some(block) {
                    return None;
                }
                Some((row, self.groups[block].name.clone()))
            });
            menu.set_option_groups(boundaries.collect());
        }
        menu.set_around(Around::Clear(anchor(field)));
        menu.set_high_contrast(self.high_contrast);
        if let Some(row) = highlight {
            menu.highlight(row);
        }
        self.bar_hold.adopt(self.menu.as_ref(), &mut menu);
        self.menu_pressed = None;
        self.builds = self.builds.wrapping_add(1);
        self.menu = Some(menu);
    }
}

fn group_of(groups: &[Group], option: usize) -> usize {
    groups.partition_point(|group| group.end <= option)
}

fn clean<S: Into<String>>(suggestions: impl IntoIterator<Item = S>) -> Vec<String> {
    suggestions
        .into_iter()
        .map(Into::into)
        .filter(|s| !s.is_empty())
        .collect()
}

fn anchor(field: Rect) -> Rect {
    Rect::new(
        field.x,
        field.y - MENU_GAP,
        field.w,
        field.h + 2.0 * MENU_GAP,
    )
}

fn usable(r: Rect) -> bool {
    r.w > 0.0
        && r.h > 0.0
        && [r.x, r.y, r.w, r.h, r.right(), r.bottom()]
            .into_iter()
            .all(f32::is_finite)
}

/// How the combo box's field is drawn just now, from the caller's own state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The keyboard is on it: the accent edge and the 2 px inner glow, as the framed field draws them.
    pub focused: bool,
    /// It cannot be used: the frame is the line, the text and arrow faint.
    pub disabled: bool,
    /// The pointer is over the arrow button: the hover fill.
    pub hovered_arrow: bool,
    /// The palette is a high-contrast one, as [`crate::controls::field::Look::high_contrast`].
    pub high_contrast: bool,
}

/// Draws the field in `r`: the frame as [`crate::controls::field::draw`] draws it, the text
/// (or the placeholder), the arrow button (hover and held fills; the chevron points up while
/// the list is open), and the error message under the box. `caret_on` as for the framed field.
/// The list is drawn separately, last, with [`draw_combo_menu`].
pub fn draw_combo(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    combo: &mut ComboBox,
    look: Look,
    caret_on: bool,
) {
    if !usable(r) {
        return;
    }
    let hc = crate::controls::button::high_contrast(pal, look.high_contrast);
    let ink = error_ink(pal, hc);
    let edge = if look.disabled {
        pal.line
    } else if combo.error.is_some() {
        ink
    } else if look.focused {
        pal.accent
    } else if hc {
        pal.line
    } else {
        crate::tokens::legible(mix(pal.line, pal.text, 0.3), pal.field, 3.0)
    };
    p.frame(r, RADIUS, pal.field, edge);
    let a = combo.arrow_rect(r);
    let fill = Rect::new(
        a.x + 3.0,
        a.y + 3.0,
        (a.w - 6.0).max(0.0),
        (a.h - 6.0).max(0.0),
    );
    if !look.disabled {
        if combo.arrow_held {
            p.rbox(fill, 3.0, pal.press);
        } else if look.hovered_arrow {
            p.rbox(fill, 3.0, pal.hover);
        }
    }
    let chevron = if look.disabled {
        pal.faint
    } else if look.hovered_arrow || combo.arrow_held {
        pal.text
    } else {
        pal.muted
    };
    let icon = if combo.is_open() {
        glyph::UP
    } else {
        glyph::DOWN
    };
    p.icon(icon, 12.0, a.cx(), a.cy(), chevron);
    if look.focused && !look.disabled {
        crate::controls::field::focus_glow(p, r, edge, hc);
    }
    let colors = FieldColors {
        text: if look.disabled { pal.faint } else { pal.text },
        placeholder: if look.disabled { pal.faint } else { pal.muted },
        selection: pal.selection,
        caret: if look.disabled { pal.faint } else { pal.text },
    };
    let area = combo.text_rect(r);
    let focused = look.focused && !look.disabled;
    let ComboBox {
        field, placeholder, ..
    } = &mut *combo;
    field.draw(
        p,
        area,
        Face::Ui,
        TEXT,
        &colors,
        placeholder,
        focused,
        caret_on,
    );
    if let Some(message) = combo.error.as_deref() {
        let cy = r.bottom() + ERROR_H / 2.0;
        p.icon(glyph::WARN, 12.0, r.x + 7.0, cy, ink);
        p.text(
            Face::Ui,
            ERROR_TEXT,
            r.x + 17.0,
            cy,
            message,
            ink,
            (r.w - 17.0).max(0.0),
        );
    }
}

/// [`draw_combo`] with a caret that blinks at the system's rate, as
/// [`crate::controls::field::draw_blinking`] does.
#[allow(clippy::too_many_arguments)] // drawing call: a rectangle, the model and its style
pub fn draw_combo_blinking(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    blink: Option<Duration>,
    r: Rect,
    combo: &mut ComboBox,
    look: Look,
) {
    let caret_on = combo
        .field
        .blink_caret(anim, id, blink, look.focused && !look.disabled);
    draw_combo(p, pal, r, combo, look, caret_on);
}

/// Draws the open list inside `area` (the window), over everything else: draw it last. Placing
/// it sets its rectangle for the pointer. A closed combo box draws nothing.
pub fn draw_combo_menu(p: &mut Painter, pal: &Palette, combo: &mut ComboBox, area: Rect) {
    if let Some(menu) = &mut combo.menu {
        menu.draw_in(p, pal, area);
    }
}

#[cfg(feature = "host")]
#[path = "combo_input.rs"]
mod input;
#[cfg(feature = "host")]
pub use input::InputOutcome;

#[cfg(test)]
#[path = "combo_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "combo_details_tests.rs"]
mod details_tests;

#[cfg(test)]
#[path = "combo_groups_tests.rs"]
mod groups_tests;

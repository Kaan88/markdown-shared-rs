//! Text rows shown as combo boxes ([`Form::show_as_combo`]): a [`Row::Text`] whose id the form
//! was given keeps its free text and gains an arrow button at the right of the field and a list
//! of suggestions, each with a title and a muted secondary value (a model's name and its id).
//! Nothing else about the row changes: it is built with [`Row::text`], its value comes and goes
//! as [`Value::Text`], the field takes typing as every text row's does, and every change is an
//! [`Outcome::Changed`] with the text. A form never told of a combo draws and answers as it
//! always has.
//!
//! The list is a [`crate::combo::ComboBox`]'s list, held by the form in the same place as a
//! choice row's drop-down menu, so the pointer, the wheel and the drawing are the ones the
//! drop-down has: directly under the field, left-aligned, at least as wide as the field, the
//! drop-down list's row height and padding, a check on the row whose value is the text, and
//! above the field when there is no room below. Under the system's contrast theme
//! ([`Form::set_high_contrast`]) its lit row is the Highlight colour, as the drop-down's is.
//!
//! - **Typing filters.** Every edit that changes the text (a key, a paste, an undo) shows the
//!   suggestions whose title or secondary value contains it, ignoring case, those that begin
//!   with it first, and closes the list when none match. Nothing is lit by typing, so Enter
//!   keeps the typed text.
//! - **What a choice puts in the field** is the suggestion's secondary value when it has one,
//!   else its title ([`crate::combo::ComboBox::with_details`]): the id is what is kept and what a
//!   person types for one that is not listed. The title is in the list only. The choice is
//!   one [`Outcome::Changed`] with that text, and one undo step with [`Form::set_undo`].
//! - **Free text is kept.** Escape with the list open closes it and keeps the text, and is
//!   [`Outcome::Redraw`], not `Closed`: the form's own Escape is the next one. Tab closes the list
//!   and moves on. A press on the field's text closes the list and puts the caret there; a
//!   press on the arrow, or anywhere outside, closes it.
//! - **Keys on the row**: with the list closed, Down, Alt+Down and F4 open it (all the
//!   suggestions when the text is one of them, lit; else the matches) and Up leaves the box
//!   as it does for any text row; open, Up and Down move the lit row and stop at the ends, Enter or
//!   Alt+Up and Alt+Down or F4 choose it, and with none lit Enter closes the list and
//!   keeps the text.
//!
//! The marks are ids, kept by the form: they outlast [`Form::set_rows`], so a row rebuilt with
//! the same id is still a combo; an open list closes at `set_rows`, with no report.
//!
//! Deliberately not here: a combo in the paged form ([`pages`](super::pages)), which draws the
//! row as its text field; an edit menu while the list is open (right press does nothing until
//! the list is closed); motion (the list appears at once); a secret row (it is left as a text
//! row, since a list of its values would show them).

use super::{Form, Outcome, Row, Value};
use crate::combo::{ARROW_W, ComboBox};
use crate::gfx::{Painter, Rect};
use crate::glyph;
use crate::keys::{KeyName, Mods};
use crate::menu::Menu;
use crate::theme::Palette as Colors;

/// The combo rows' suggestions, by row id.
#[derive(Default)]
pub(super) struct Combos(Vec<(u32, ComboBox)>);

impl Form {
    /// Shows the text row `id` as a combo box offering `suggestions`, each a `(title, detail)`
    /// pair: the list shows the title with the detail muted at its right; choosing a row puts
    /// the detail in the field (the title when the detail is empty). Calling it again for an id
    /// replaces its suggestions. See the [module](self) for the keys, the pointer and what is
    /// searched. Returns whether the form has such a text row now (not a secret one); with
    /// none, nothing is drawn differently until one comes.
    pub fn show_as_combo<S: Into<String>, D: Into<String>>(
        &mut self,
        id: u32,
        suggestions: impl IntoIterator<Item = (S, D)>,
    ) -> bool {
        let mut combo = ComboBox::default()
            .with_details(suggestions)
            .with_check(true);
        combo.set_high_contrast(self.high_contrast);
        match self.combos.0.iter_mut().find(|(k, _)| *k == id) {
            Some((_, c)) => *c = combo,
            None => self.combos.0.push((id, combo)),
        }
        // A list built from the old suggestions is gone.
        if let Some(i) = self.combo_row_of(id) {
            self.close_combo_of(i);
        }
        self.combo_row_of(id).is_some()
    }

    /// Whether the list of combo row `id` is open.
    pub fn combo_open(&self, id: u32) -> bool {
        self.combo_list_row()
            .is_some_and(|i| self.rows[i].id() == Some(id))
    }

    /// Closes an open combo list with nothing chosen and the text as it is, for the window
    /// losing the keyboard. `true` when one was open.
    pub fn close_combo(&mut self) -> bool {
        match self.combo_list_row() {
            Some(_) => {
                self.menu = None;
                self.menu_pressed = None;
                true
            }
            None => false,
        }
    }

    fn combo_row_of(&self, id: u32) -> Option<usize> {
        let i = self.rows.iter().position(|r| r.id() == Some(id))?;
        self.is_combo(i).then_some(i)
    }

    /// Whether row `i` is a text row shown as a combo box.
    pub(super) fn is_combo(&self, i: usize) -> bool {
        matches!(
            self.rows.get(i),
            Some(Row::Text { id, secret: false, .. }) if self.combos.0.iter().any(|(k, _)| k == id)
        ) && !self.protects_row_value(i)
    }

    /// The combo row whose list is the open menu.
    pub(super) fn combo_list_row(&self) -> Option<usize> {
        let (i, _) = self.menu.as_ref()?;
        self.is_combo(*i).then_some(*i)
    }

    /// The arrow button of combo row `i`, at the right of its field.
    pub(super) fn combo_arrow(&self, i: usize) -> Rect {
        let c = self.control_rect(i);
        let w = ARROW_W.min(c.w.max(0.0));
        Rect::new(c.right() - w, c.y, w, c.h)
    }

    fn combo_mut(&mut self, i: usize) -> Option<&mut ComboBox> {
        let id = self.rows.get(i)?.id()?;
        self.combos
            .0
            .iter_mut()
            .find(|(k, _)| *k == id)
            .map(|(_, c)| c)
    }

    pub(super) fn close_combo_of(&mut self, i: usize) {
        if matches!(&self.menu, Some((k, _)) if *k == i) {
            self.menu = None;
            self.menu_pressed = None;
        }
    }

    /// Opens (`all`: the whole list, as the arrow does) or filters (the text was edited) the
    /// list of combo row `i` on the field's text, and holds its menu as the form's open menu.
    pub(super) fn combo_list(&mut self, i: usize, all: bool) {
        if !self.is_combo(i) {
            return;
        }
        let field = self.control_rect(i);
        let text = self.fields[i].text().to_owned();
        let high_contrast = self.high_contrast;
        let Some(combo) = self.combo_mut(i) else {
            return;
        };
        combo.close();
        combo.set_high_contrast(high_contrast);
        // The combo box's own field is only where the text it filters by is kept.
        combo.field_mut().set_text(&text);
        if all {
            combo.open(field);
        } else {
            combo.edited(field);
        }
        let menu: Option<Menu<usize>> = combo.take_list();
        self.menu_pressed = None;
        match menu {
            Some(menu) => self.set_menu(i, menu),
            None => self.menu = None,
        }
    }

    /// After an edit of row `i`'s text: the list follows it (opens, filters or closes).
    pub(super) fn combo_follow(&mut self, i: usize) {
        if self.is_combo(i) {
            self.combo_list(i, false);
        }
    }

    /// The arrow button was pressed: the list opens, or closes when it was open.
    pub(super) fn combo_toggle(&mut self, i: usize) {
        if self.combo_list_row() == Some(i) {
            self.menu = None;
            self.menu_pressed = None;
        } else {
            self.combo_list(i, true);
        }
    }

    /// Suggestion `k` of combo row `i` was chosen: its value goes in the field.
    pub(super) fn combo_chosen(&mut self, i: usize, k: usize) -> Outcome {
        let Some(text) = self
            .combo_mut(i)
            .and_then(|c| c.value(k).map(str::to_owned))
        else {
            return Outcome::Redraw;
        };
        let Row::Text { id, value, .. } = &mut self.rows[i] else {
            return Outcome::Redraw;
        };
        if self.undo {
            self.fields[i].replace_as_step(&text);
        } else {
            self.fields[i].set_text(&text);
        }
        let text = self.fields[i].text().to_owned();
        self.focus = Some(i);
        if *value == text {
            return Outcome::Redraw;
        }
        value.clone_from(&text);
        Outcome::Changed {
            id: *id,
            value: Value::Text(text),
        }
    }

    /// A key while a combo row has the keyboard, before the form's own: the list's keys. `None`
    /// for a key that is the text's or the form's.
    pub(super) fn combo_key(&mut self, key: &KeyName, mods: Mods) -> Option<Outcome> {
        let plain = !mods.ctrl && !mods.alt && !mods.control && !mods.shift;
        let alt = mods.alt && !mods.ctrl && !mods.control;
        let f4 = *key == KeyName::F(4) && !mods.alt && !mods.ctrl && !mods.control;
        if let Some(i) = self.combo_list_row() {
            let after_bar = self.combo_row_after_bar(i);
            let (_, menu) = self.menu.as_mut()?;
            let n = menu.items.len();
            return match key {
                KeyName::Escape if plain => {
                    self.popup_escape = true;
                    self.menu = None;
                    Some(Outcome::Redraw)
                }
                KeyName::Tab => {
                    self.menu = None;
                    None
                }
                KeyName::Up | KeyName::Down if plain => {
                    let to = match (key, menu.hover) {
                        (KeyName::Down, None) => after_bar.unwrap_or(0),
                        (KeyName::Down, Some(k)) => (k + 1).min(n.saturating_sub(1)),
                        (_, None) => after_bar.unwrap_or(n.saturating_sub(1)),
                        (_, Some(k)) => k.saturating_sub(1),
                    };
                    Some(if menu.hover != Some(to) && menu.highlight(to) {
                        Outcome::Redraw
                    } else {
                        Outcome::None
                    })
                }
                KeyName::Enter if plain => Some(self.combo_commit(i)),
                KeyName::Up | KeyName::Down if alt => Some(self.combo_commit(i)),
                _ if f4 => Some(self.combo_commit(i)),
                _ => None,
            };
        }
        let i = self.focus.filter(|&i| self.is_combo(i))?;
        if f4
            || (alt && matches!(key, KeyName::Up | KeyName::Down))
            || (plain && *key == KeyName::Down)
        {
            self.combo_list(i, true);
            return Some(Outcome::Redraw);
        }
        None
    }

    /// Where Up and Down go on in the open list of combo row `i` after its scrollbar had the
    /// pointer, as in a [`ComboBox`]'s own list.
    fn combo_row_after_bar(&self, i: usize) -> Option<usize> {
        let (_, menu) = self.menu.as_ref()?;
        let id = self.rows.get(i)?.id()?;
        let (_, combo) = self.combos.0.iter().find(|(k, _)| *k == id)?;
        let text = self.fields[i].text().to_lowercase();
        let is_text = |k: usize| combo.value(k).is_some_and(|v| v.to_lowercase() == text);
        menu.row_after_bar(menu.items.iter().position(|item| is_text(item.id)))
    }

    /// Enter on an open list: the lit row is chosen; with none lit the list closes and the
    /// typed text stays.
    fn combo_commit(&mut self, i: usize) -> Outcome {
        // A suggestion that cannot be seen is shown first, not chosen.
        if self
            .menu
            .as_mut()
            .is_some_and(|(_, m)| m.enter_brings_back())
        {
            return Outcome::Redraw;
        }
        let lit = self.menu.as_ref().and_then(|(_, m)| m.chosen());
        self.menu = None;
        self.menu_pressed = None;
        match lit {
            Some(k) => self.combo_chosen(i, k),
            None => Outcome::Redraw,
        }
    }

    /// Draws combo row `i`'s arrow: a chevron down, up while its list is open.
    pub(super) fn draw_combo_arrow(&self, p: &mut Painter, pal: &Colors, i: usize) {
        let a = self.combo_arrow(i);
        let open = self.combo_list_row() == Some(i);
        let icon = if open { glyph::UP } else { glyph::DOWN };
        let ink = if open { pal.text } else { pal.muted };
        p.icon(icon, 12.0, a.cx(), a.cy(), ink);
    }
}

//! The keyboard, committed and composing input-method text, the right-click edit menu, the
//! deadline of a drag's edge scroll and the menu's submenu delay: the rest of one area's input.

use std::time::Instant;

use super::context::{Choice, Popup};
use super::nav::Nav;
use super::{Area, ContextMenu, InputArea, MAX_PASTE_BYTES, MenuAction, Outcome, TabKey, TextArea};
use crate::cursor::Cursor;
use crate::gfx::{Gfx, Painter, Rect};
use crate::keys::{KeyName, Mods};
use crate::menu::Item;
use crate::submenu::{Cascade, Outcome as MenuOutcome};
use crate::textfield::context::{Clipboard, SystemClipboard};
use crate::theme::Palette;

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl crate::press::LetGo for TextArea {
    fn let_go(&mut self) -> bool {
        let held = self.is_dragging();
        let menu = self.cancel();
        held || menu
    }
}

impl TextArea {
    /// A key, for the area that has the keyboard: see the [module](super) for what each does.
    /// `typed` is the text the key produced. An open menu takes every key first (its own: Up,
    /// Down, Enter, Escape, an access key; the rest it drops). The keys the area does not use
    /// come back [`Outcome::Unused`]. This treats the event as a fresh key-down. Use
    /// [`key_with_repeat`](Self::key_with_repeat) when the caller forwards held keys too.
    pub fn key(
        &mut self,
        gfx: &mut Gfx,
        area: Area,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
    ) -> Outcome {
        self.key_with_repeat(gfx, area, key, mods, typed, false)
    }

    /// Routes a key as [`key`](Self::key) does, with the event's repeat flag. An open
    /// configured menu consumes repeated Enter, Space and letter keys without acting on them.
    /// After either menu closes from a key choice, repeats of that key stay consumed until
    /// a fresh key-down. Other keys can still repeat for navigation and editing.
    pub fn key_with_repeat(
        &mut self,
        gfx: &mut Gfx,
        area: Area,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        repeat: bool,
    ) -> Outcome {
        self.key_with_repeat_in(gfx, area.unclipped(), key, mods, typed, repeat)
    }

    /// Routes a fresh key, with the caret and editing tied to the full layout. A new keyboard
    /// menu opens at a visible anchor, or the opening is unused when the pane hides the area.
    pub fn key_in(
        &mut self,
        gfx: &mut Gfx,
        input: InputArea,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
    ) -> Outcome {
        self.key_with_repeat_in(gfx, input, key, mods, typed, false)
    }

    /// Routes a key with its repeat flag, using the current pane for a fresh menu anchor.
    /// An existing popup and focused editing still receive keys while the area is hidden.
    pub fn key_with_repeat_in(
        &mut self,
        gfx: &mut Gfx,
        input: InputArea,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        repeat: bool,
    ) -> Outcome {
        if !repeat {
            self.menu_choice_key = None;
        } else if self.menu_choice_key.as_ref() == Some(key)
            || (matches!(key, KeyName::Enter | KeyName::Space | KeyName::Char(_))
                && self.menu.as_ref().is_some_and(Popup::configured))
        {
            return Outcome::Taken;
        }
        self.key_in_with(gfx, input, key, mods, typed, &mut SystemClipboard)
    }

    #[cfg(test)]
    pub(super) fn key_with(
        &mut self,
        gfx: &mut Gfx,
        area: Area,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clip: &mut impl Clipboard,
    ) -> Outcome {
        self.key_in_with(gfx, area.unclipped(), key, mods, typed, clip)
    }

    fn key_in_with(
        &mut self,
        gfx: &mut Gfx,
        input: InputArea,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clip: &mut impl Clipboard,
    ) -> Outcome {
        let area = input.layout;
        if let Some(menu) = &mut self.menu {
            let outcome = menu.key(key, mods);
            if matches!(outcome, MenuOutcome::Chosen(_)) {
                self.menu_choice_key = Some(key.clone());
            }
            return self.menu_outcome_with(outcome, clip);
        }
        let geo = self.geo(area);
        if *key == KeyName::F(10) && mods.shift && !mods.ctrl && !mods.control && !mods.alt {
            let visible = input.bounds();
            if input.clip.is_some() && visible.is_none() {
                return Outcome::Unused;
            }
            // Keep the original preferred point when the pane encloses the layout.
            let cut = visible.filter(|r| *r != super::hit_clip::Bounds::of(area.rect));
            let anchor = |at| cut.map_or(at, |r| r.project(at));
            if self.context_menu.is_some() {
                let at = (area.rect.x + 16.0, area.rect.y + 16.0);
                return self.open_context_menu_at_with(anchor(at), clip);
            }
            self.pointer.cancel();
            let at = match &geo {
                Some(geo) => {
                    self.settle(gfx, geo);
                    let r = self.caret_rect_in(gfx, geo);
                    (r.x, r.bottom())
                }
                None => (area.rect.x, area.rect.y),
            };
            self.open_menu_with(anchor(at), clip);
            return Outcome::Redraw;
        }
        if self.preedit.is_some() && matches!(key, KeyName::Enter | KeyName::Escape) {
            // The input method's own: it commits or cancels the composition.
            return Outcome::Taken;
        }
        let (key, mods) = crate::keys::text_key(key.clone(), mods);
        let outcome = self.key_inner(gfx, geo, &key, mods, typed, clip);
        if outcome.taken() {
            self.pointer.cancel();
            if let Some(geo) = self.geo(area) {
                self.settle(gfx, &geo);
            }
        }
        outcome
    }

    fn key_inner(
        &mut self,
        gfx: &mut Gfx,
        geo: Option<super::layout::Geo>,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clip: &mut impl Clipboard,
    ) -> Outcome {
        let (ctrl, shift, alt) = (mods.ctrl, mods.shift, mods.alt);
        let edited = |changed: bool| {
            if changed {
                Outcome::Edited
            } else {
                Outcome::Taken
            }
        };
        let nav = match key {
            KeyName::Left if !alt => Some(if ctrl { Nav::WordLeft } else { Nav::Left }),
            KeyName::Right if !alt => Some(if ctrl { Nav::WordRight } else { Nav::Right }),
            KeyName::Up if !alt && !ctrl => Some(Nav::Up),
            KeyName::Down if !alt && !ctrl => Some(Nav::Down),
            KeyName::Home if !alt => Some(if ctrl { Nav::TextStart } else { Nav::LineStart }),
            KeyName::End if !alt => Some(if ctrl { Nav::TextEnd } else { Nav::LineEnd }),
            KeyName::PageUp if !alt && !ctrl => Some(Nav::PageUp),
            KeyName::PageDown if !alt && !ctrl => Some(Nav::PageDown),
            _ => None,
        };
        if let Some(nav) = nav {
            let Some(geo) = geo else {
                return Outcome::Taken;
            };
            return if self.nav(gfx, &geo, nav, shift) {
                Outcome::Redraw
            } else {
                Outcome::Taken
            };
        }
        match key {
            KeyName::Up | KeyName::Down if ctrl && !alt && !shift => {
                let Some(geo) = geo else {
                    return Outcome::Taken;
                };
                let dy = if *key == KeyName::Up {
                    -geo.pitch()
                } else {
                    geo.pitch()
                };
                if self.scroll_y(gfx, &geo, dy) {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                }
            }
            KeyName::Backspace | KeyName::Delete if !alt => {
                edited(self.erase(*key == KeyName::Delete, ctrl))
            }
            KeyName::Enter if !ctrl && !alt && !self.read_only => edited(self.type_text("\n")),
            KeyName::Tab if !ctrl && !alt && !shift && !self.read_only => match self.tab_key {
                TabKey::Insert => edited(self.type_text("\t")),
                TabKey::Spaces => {
                    let n = self.spaces_to_tab_stop();
                    edited(self.type_text(&" ".repeat(n)))
                }
                TabKey::MoveFocus => Outcome::Unused,
            },
            KeyName::Char(c) if ctrl && !alt => match c {
                'a' => {
                    let before = self.caret();
                    self.select_all();
                    if before != self.caret() {
                        Outcome::Redraw
                    } else {
                        Outcome::Taken
                    }
                }
                'c' => {
                    self.copy_to(clip);
                    Outcome::Taken
                }
                'x' => edited(self.cut_to(clip)),
                'v' => self.paste_outcome(clip),
                'z' if shift => edited(self.redo()),
                'z' => edited(self.undo()),
                'y' if !shift => edited(self.redo()),
                'f' if !shift => Outcome::Find,
                _ => Outcome::Unused,
            },
            KeyName::F(3) if !ctrl && !alt => {
                let found = if shift {
                    self.find_previous()
                } else {
                    self.find_next()
                };
                if found.is_some() {
                    Outcome::Redraw
                } else {
                    Outcome::Unused
                }
            }
            KeyName::Escape | KeyName::Tab | KeyName::Enter | KeyName::F(_) => Outcome::Unused,
            _ => {
                // Text: a typed key with no shortcut modifier (AltGr on Windows, Option on a Mac).
                let Some(t) = typed.filter(|t| !t.is_empty() && !t.chars().any(char::is_control))
                else {
                    return Outcome::Unused;
                };
                if !crate::keys::types_text(mods) {
                    return Outcome::Unused;
                }
                if self.read_only {
                    return Outcome::Taken;
                }
                edited(self.type_text(t))
            }
        }
    }

    /// The spaces from the caret's column to the next tab stop, columns counted in chars from
    /// the paragraph's start with tabs expanded.
    fn spaces_to_tab_stop(&self) -> usize {
        let p = self.buf.para(self.buf.para_of(self.caret));
        let mut col = 0;
        for c in self.buf.text()[p.start..self.caret.max(p.start)].chars() {
            col += if c == '\t' {
                self.tab_width - col % self.tab_width
            } else {
                1
            };
        }
        self.tab_width - col % self.tab_width
    }

    /// Copies the selection to the clipboard. True when the clipboard took it.
    pub fn copy(&mut self) -> bool {
        self.copy_to(&mut SystemClipboard)
    }

    /// Copies the selection and deletes it, only if the clipboard took it (never in a read-only
    /// area). True when the text changed.
    pub fn cut(&mut self) -> bool {
        self.cut_to(&mut SystemClipboard)
    }

    /// Inserts the clipboard's text, read up to [`MAX_PASTE_BYTES`] (a longer one is not
    /// pasted) and cleaned, replacing the selection, as one undo step. True when the text
    /// changed. A clipboard with nothing to paste (none, empty, or only control characters)
    /// leaves the text and the selection alone, and Ctrl+V then answers [`Outcome::Unused`].
    pub fn paste(&mut self) -> bool {
        self.paste_from(&mut SystemClipboard)
    }

    fn copy_to(&mut self, clip: &mut impl Clipboard) -> bool {
        self.has_selection() && clip.write(self.selected_text())
    }

    fn cut_to(&mut self, clip: &mut impl Clipboard) -> bool {
        !self.read_only && self.copy_to(clip) && self.delete_selection()
    }

    fn paste_from(&mut self, clip: &mut impl Clipboard) -> bool {
        self.paste_outcome(clip) == Outcome::Edited
    }

    /// What Ctrl+V does and answers. [`Outcome::Unused`] when there is nothing to paste;
    /// [`Outcome::Taken`] when there is and it is not put in (a read-only area, a text past the
    /// limit or that cannot be read, none of it fitting).
    fn paste_outcome(&mut self, clip: &mut impl Clipboard) -> Outcome {
        if self.read_only {
            return Outcome::Taken;
        }
        match clip
            .read(MAX_PASTE_BYTES)
            .filter(|t| t.len() <= MAX_PASTE_BYTES)
        {
            Some(text) if super::buffer::clean(&text).is_empty() => Outcome::Unused,
            Some(text) if self.insert(&text) => Outcome::Edited,
            Some(_) => Outcome::Taken,
            None if clip.may_have_text() => Outcome::Taken,
            None => Outcome::Unused,
        }
    }

    /// Text an input method committed (or a key's text that came with no key name, as an emoji
    /// panel's), for the area that has the keyboard: inserted as typing. Dropped while the menu
    /// is open. Empty or control-only text leaves the text and the selection alone: it answers
    /// [`Outcome::Redraw`] when it ended a composition, else [`Outcome::Unused`].
    pub fn text_input(&mut self, text: &str) -> Outcome {
        if self.menu.is_some() {
            return Outcome::Taken;
        }
        let had = self.preedit.is_some();
        if super::buffer::clean(text).is_empty() {
            self.commit_ime(text);
            return if had {
                Outcome::Redraw
            } else {
                Outcome::Unused
            };
        }
        if self.commit_ime(text) {
            self.pointer.cancel();
            Outcome::Edited
        } else if had {
            Outcome::Redraw
        } else {
            Outcome::Taken
        }
    }

    /// What an input method is composing, for the area that has the keyboard.
    pub fn preedit_input(&mut self, preedit: Option<crate::textfield::Preedit>) -> Outcome {
        if self.menu.is_some() {
            return Outcome::Taken;
        }
        if self.set_preedit(preedit) {
            self.reveal = true;
            Outcome::Redraw
        } else {
            Outcome::Taken
        }
    }

    /// A secondary (right) press at `at`. On the area it ends a drag, moves the caret to the
    /// press when it is outside the selection, and opens the edit menu there
    /// ([`Outcome::Focus`]). The stock menu closes first and answers [`Outcome::Redraw`] when
    /// closed by a press off the area. A configured menu takes a press inside it. Outside it
    /// closes and the press goes on to its target, answering [`Outcome::Unused`] off the area.
    /// In that case repaint the old [`edit_menu_bounds`](Self::edit_menu_bounds) if placed.
    /// With `host`, [`on_event`](Self::on_event) takes care of that damage.
    pub fn secondary_press(&mut self, gfx: &mut Gfx, area: Area, at: (f32, f32)) -> Outcome {
        self.secondary_press_in(gfx, area.unclipped(), at)
    }

    /// Opens a menu from a visible point at the real pointer position. A popup already open
    /// keeps its window-wide dismissal and pass-through rules.
    pub fn secondary_press_in(
        &mut self,
        gfx: &mut Gfx,
        input: InputArea,
        at: (f32, f32),
    ) -> Outcome {
        self.secondary_press_in_with(gfx, input, at, &mut SystemClipboard)
    }

    #[cfg(test)]
    pub(super) fn secondary_press_with(
        &mut self,
        gfx: &mut Gfx,
        area: Area,
        at: (f32, f32),
        clip: &mut impl Clipboard,
    ) -> Outcome {
        self.secondary_press_in_with(gfx, area.unclipped(), at, clip)
    }

    fn secondary_press_in_with(
        &mut self,
        gfx: &mut Gfx,
        input: InputArea,
        at: (f32, f32),
        clip: &mut impl Clipboard,
    ) -> Outcome {
        let area = input.layout;
        self.pointer.last_at = Some(at);
        if self
            .menu
            .as_ref()
            .is_some_and(|m| m.configured() && m.contains(at))
        {
            return Outcome::Taken;
        }
        let stock_was_open = matches!(self.menu.take(), Some(Popup::Stock(_)));
        self.pointer.cancel();
        let inside = input.contains(at);
        let Some(geo) = self.geo(area).filter(|_| inside) else {
            return if stock_was_open {
                Outcome::Redraw
            } else {
                Outcome::Unused
            };
        };
        self.settle(gfx, &geo);
        let (hit, affinity) = self.hit_point(gfx, &geo, at);
        let sel = self.selection();
        if !(sel.start <= hit && hit <= sel.end && !sel.is_empty()) {
            self.set_selection(hit, hit);
            self.affinity = affinity;
        }
        if self.context_menu.is_some() {
            self.open_context_menu_at_with(at, clip);
        } else {
            self.set_preedit(None);
            self.open_menu_with(at, clip);
        }
        Outcome::Focus
    }

    /// A press of any other button (middle, back, forward): ends a drag and closes the menu.
    /// [`Outcome::Redraw`] when a menu closed, else [`Outcome::Unused`].
    pub fn other_press(&mut self, at: (f32, f32)) -> Outcome {
        self.pointer.last_at = Some(at);
        self.pointer.cancel();
        if self.menu.take().is_some() {
            Outcome::Redraw
        } else {
            Outcome::Unused
        }
    }

    /// Ends a drag, breaks a run of clicks and closes the menu: when the window loses the
    /// keyboard, a press is lost, the scale changes or the area is hidden. True when a menu
    /// closed. The text, caret and selection stay.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) -> bool {
        self.pointer.cancel();
        self.menu.take().is_some()
    }

    /// Whether a primary press on the area is held (a drag may be under way).
    pub fn is_dragging(&self) -> bool {
        self.pointer.is_held()
    }

    /// When [`tick`](Self::tick) is due: the next step of a drag's edge scroll, or the menu's
    /// submenu delay. `None` when there is nothing to wait for, so an idle area asks for no
    /// wake-up.
    pub fn deadline(&self) -> Option<Instant> {
        let drag = self.pointer.deadline();
        let menu = self.menu.as_ref().and_then(Popup::deadline);
        match (drag, menu) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Does what was due at `now`: a step of a drag's edge scroll, the menu's submenu. Early or
    /// repeated calls do nothing. [`Outcome::Redraw`] when something moved, else
    /// [`Outcome::Unused`].
    pub fn tick(&mut self, gfx: &mut Gfx, area: Area, now: Instant) -> Outcome {
        self.tick_in(gfx, area.unclipped(), now)
    }

    /// Advances due edge scrolling at the current pane and any independent popup timer.
    /// A due text drag with no visible text pauses until the caller replays its pointer.
    pub fn tick_in(&mut self, gfx: &mut Gfx, input: InputArea, now: Instant) -> Outcome {
        let mut moved = false;
        if let Some(menu) = &mut self.menu {
            moved |= menu.tick(now);
        }
        moved |= self.drag_tick(gfx, input, now);
        if moved {
            Outcome::Redraw
        } else {
            Outcome::Unused
        }
    }

    /// The cursor at `at`: the arrow while the menu is open and over a scrollbar, the I-beam
    /// over the text and during a text drag, `None` (the caller's choice) elsewhere.
    pub fn cursor_at(&mut self, gfx: &mut Gfx, area: Area, at: (f32, f32)) -> Option<Cursor> {
        self.cursor_at_in(gfx, area.unclipped(), at)
    }

    /// A cursor for the visible area. An open menu offers the default cursor, and a held grab
    /// offers the text cursor, even outside the pane. Otherwise hidden points give `None`.
    pub fn cursor_at_in(
        &mut self,
        gfx: &mut Gfx,
        input: InputArea,
        at: (f32, f32),
    ) -> Option<Cursor> {
        let area = input.layout;
        if self.menu.is_some() {
            return Some(Cursor::Default);
        }
        if self.pointer.is_held() {
            return Some(Cursor::Text);
        }
        let geo = self.geo(area)?;
        if !input.contains(at) {
            return None;
        }
        let (down, across) = self.bars_in(gfx, &geo, area);
        let on_bar = [down, across]
            .into_iter()
            .flatten()
            .any(|(track, _)| track.contains(at.0, at.1));
        Some(if on_bar {
            Cursor::Default
        } else {
            Cursor::Text
        })
    }

    /// The edit menu's items, enabled as they apply now, for a caller that shows them in a menu
    /// of its own (and passes the chosen one to [`apply_menu`](Self::apply_menu)): Undo, Redo,
    /// Cut, Copy, Paste and Select all, worded as the area was told.
    pub fn context_menu(&self) -> Vec<Item<MenuAction>> {
        self.context_menu_with(&mut SystemClipboard, false)
    }

    fn context_menu_with(
        &self,
        clip: &mut impl Clipboard,
        configured: bool,
    ) -> Vec<Item<MenuAction>> {
        use crate::textfield::{ContextAction as C, EditLabels};
        let editable = !self.read_only;
        let sel = self.has_selection();
        let english = EditLabels::ENGLISH;
        let labels = self.labels.as_ref().unwrap_or(&english);
        let word = |action, mnemonic: &'static str| {
            if configured && self.labels.is_none() {
                mnemonic
            } else {
                labels.label(action)
            }
        };
        let (undo, redo) = self
            .undo_words
            .as_ref()
            .map(|(undo, redo)| (undo.as_ref(), redo.as_ref()))
            .unwrap_or(if configured {
                ("&Undo", "&Redo")
            } else {
                ("Undo", "Redo")
            });
        let hint = |text| if configured { text } else { "" };
        let redo_shortcut = if cfg!(target_os = "macos") {
            "Ctrl+Shift+Z"
        } else {
            "Ctrl+Y"
        };
        vec![
            Item::new(MenuAction::Undo, undo)
                .hint(hint("Ctrl+Z"))
                .enabled(self.can_undo()),
            Item::new(MenuAction::Redo, redo)
                .hint(hint(redo_shortcut))
                .enabled(self.can_redo()),
            Item::new(MenuAction::Cut, word(C::Cut, "Cu&t"))
                .hint(hint("Ctrl+X"))
                .enabled(editable && sel)
                .sep(),
            Item::new(MenuAction::Copy, word(C::Copy, "&Copy"))
                .hint(hint("Ctrl+C"))
                .enabled(sel),
            Item::new(MenuAction::Paste, word(C::Paste, "&Paste"))
                .hint(hint("Ctrl+V"))
                .enabled(editable && clip.may_have_text()),
            Item::new(MenuAction::SelectAll, word(C::SelectAll, "Select &all"))
                .hint(hint("Ctrl+A"))
                .enabled(!self.is_empty())
                .sep(),
        ]
    }

    /// Applies an item of the edit menu, checking again that it applies. True when the text
    /// changed, a selection was made or text was copied.
    pub fn apply_menu(&mut self, action: MenuAction) -> bool {
        self.apply_menu_with(action, &mut SystemClipboard)
    }

    fn apply_menu_with(&mut self, action: MenuAction, clip: &mut impl Clipboard) -> bool {
        match action {
            MenuAction::Undo => self.undo(),
            MenuAction::Redo => self.redo(),
            MenuAction::Cut => self.cut_to(clip),
            MenuAction::Copy => self.copy_to(clip),
            MenuAction::Paste => self.paste_from(clip),
            MenuAction::SelectAll if !self.is_empty() => {
                self.select_all();
                true
            }
            MenuAction::SelectAll => false,
        }
    }

    /// Sets the menu for subsequent openings. The visible menu keeps the rows, enabled states
    /// and commands it opened with. `None` restores the stock menu for the next opening.
    /// Use [`hit_test`](Self::hit_test) to choose rows based on the point before forwarding a
    /// right press. If the press already opened a popup, set the new menu then replace it
    /// at the press point with [`open_context_menu_at`](Self::open_context_menu_at).
    pub fn set_context_menu(&mut self, menu: Option<ContextMenu>) {
        self.context_menu = menu;
    }

    /// Opens or replaces the context menu at a logical point, preserving the selection. Ends
    /// a drag, any preedit and the current undo step. A non-finite coordinate is treated as zero.
    /// An open popup is replaced using the latest [`set_context_menu`](Self::set_context_menu)
    /// registration. Returns [`Outcome::Redraw`]. Use the old menu's bounds as well when
    /// repainting by parts.
    pub fn open_context_menu_at(&mut self, at: (f32, f32)) -> Outcome {
        self.open_context_menu_at_with(at, &mut SystemClipboard)
    }

    pub(super) fn open_context_menu_at_with(
        &mut self,
        at: (f32, f32),
        clip: &mut impl Clipboard,
    ) -> Outcome {
        self.pointer.cancel();
        self.set_preedit(None);
        self.end_undo_step();
        self.open_menu_with(at, clip);
        Outcome::Redraw
    }

    fn open_menu_with(&mut self, at: (f32, f32), clip: &mut impl Clipboard) {
        let sane = |v: f32| if v.is_finite() { v } else { 0.0 };
        let at = (sane(at.0), sane(at.1));
        let edits = self.context_menu_with(clip, self.context_menu.is_some());
        let popup = if let Some(config) = &self.context_menu {
            config.popup(edits, at, self.look.unwrap_or(crate::menu::Look::ROUNDED))
        } else {
            let nodes = edits.into_iter().map(Into::into).collect();
            let mut menu = Cascade::at(nodes, at.0, at.1);
            if let Some(look) = self.look {
                menu = menu.with_look(look);
            }
            Popup::Stock(menu)
        };
        self.menu = Some(popup);
    }

    pub(super) fn menu_outcome(&mut self, outcome: MenuOutcome<Choice>) -> Outcome {
        self.menu_outcome_with(outcome, &mut SystemClipboard)
    }

    fn menu_outcome_with(
        &mut self,
        outcome: MenuOutcome<Choice>,
        clip: &mut impl Clipboard,
    ) -> Outcome {
        match outcome {
            MenuOutcome::Chosen(Choice::App(id)) => {
                self.menu = None;
                Outcome::AppMenu(id)
            }
            MenuOutcome::Chosen(Choice::Edit(action)) => {
                self.menu = None;
                // What the action itself says, not a comparison of lengths and step counts:
                // with the history full, a paste as long as the selection it replaces changes
                // neither. Copy and Select all also answer true and edit nothing.
                let changed = self.apply_menu_with(action, clip);
                let edits = matches!(
                    action,
                    MenuAction::Undo | MenuAction::Redo | MenuAction::Cut | MenuAction::Paste
                );
                if changed && edits {
                    Outcome::Edited
                } else {
                    Outcome::Redraw
                }
            }
            MenuOutcome::Close | MenuOutcome::Outside => {
                self.menu = None;
                Outcome::Redraw
            }
            MenuOutcome::Changed => Outcome::Redraw,
            _ => Outcome::Taken,
        }
    }

    /// Whether the edit menu is open.
    pub fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    /// Closes the menu if it is open; true when it was.
    pub fn close_menu(&mut self) -> bool {
        self.menu.take().is_some()
    }

    /// The open stock edit menu, for a caller that places or draws it its own way
    /// ([`Cascade::draw_in_presence`], [`Cascade::draw_animated`], [`Cascade::place_in`]).
    /// `None` when closed or a configured popup is open. [`draw_menu`](Self::draw_menu)
    /// draws either popup, and the area routes the keys and pointer to it.
    pub fn menu(&self) -> Option<&Cascade<MenuAction>> {
        match &self.menu {
            Some(Popup::Stock(menu)) => Some(menu),
            _ => None,
        }
    }

    /// The open stock edit menu, mutable, for drawing it (see [`menu`](Self::menu)).
    pub fn menu_mut(&mut self) -> Option<&mut Cascade<MenuAction>> {
        match &mut self.menu {
            Some(Popup::Stock(menu)) => Some(menu),
            _ => None,
        }
    }

    /// Places the open menu inside `window` and draws it. Call it last, after everything else,
    /// every frame the menu is open. Nothing when it is closed.
    pub fn draw_menu(&mut self, p: &mut Painter, pal: &Palette, window: Rect) {
        if let Some(menu) = &mut self.menu {
            menu.draw(p, pal, window);
        }
    }

    /// A rectangle covering the open menu and its shadow as last placed, or `None` when it is
    /// closed or not placed yet. Keep the old one to repaint it when the menu closes or moves.
    pub fn edit_menu_bounds(&self) -> Option<Rect> {
        self.menu.as_ref().and_then(Popup::bounds)
    }
}

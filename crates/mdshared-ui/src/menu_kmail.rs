//! The opt-in knobs of batch K-mail (mdmail's mail list, account switcher and tag flyout) that
//! lay a [`Menu`] out and draw its edges: the gap between rows ([`Menu::row_gap`]), the columns of
//! a one-line row ([`Menu::columns`]), a one-line row's small lead ([`MarkedItem::inline_lead`]),
//! the current row, a hint as a pill and a chip in the detail line, and the filter field in the
//! menu's header ([`Menu::with_filter`]). Every one is off until it is set: a menu that sets none
//! lays out and draws as it did, pinned by `kmail_pin_tests`.
//!
//! The filter is a [`FramedField`] the menu owns, above the rows and not scrolling with them.
//! The application owns the events: it passes keys to [`Menu::filter_key`] first, and a press on
//! the field to [`Menu::filter_field_mut`]. The keyboard is in the field while no row is lit and
//! in the list while one is, so there is no focus to keep in step: [`Menu::pointer`] lighting a
//! row is the keyboard leaving the field.
//!
//! Deliberately not here: a caret that blinks (the field is drawn with its caret on), fuzzy
//! matching (a row stays when its label has every word of the query, in any case), headings and
//! separators while a query is typed (both go, so the matches sit together), and any rule about
//! access keys with a filter on: [`Menu::access_key`] still works (on rows on show), so an
//! application that wants typed letters in the field simply does not call it.

use super::{ARROW, Face, Item, MarkedItem, Menu, Painter, Rect, Rgb};
use crate::controls::field::{self, FramedField};
use crate::gfx::mix;
use crate::infobar::{Severity, severity_colors_in};
use crate::keys::{KeyName, Mods};
use crate::theme::Palette;

/// The shortcut pill's own opaque background on both glass and solid rows.
pub(super) fn hint_pill_fill(pal: &Palette) -> Rgb {
    mix(pal.popup, pal.text, if pal.dark { 0.14 } else { 0.08 })
}

/// The height of a menu's filter header ([`Menu::with_filter`]): 8 px, the 32 px field, 4 px.
pub const FILTER_H: f32 = 44.0;
/// The room round the filter field, at its top and its sides.
const FILTER_PAD: f32 = 8.0;
/// The size of a pill's text, and the pill's height and the room either side of its text.
const PILL_TEXT: f32 = 11.5;
const PILL_H: f32 = 18.0;
const PILL_PAD: f32 = 7.0;
/// A chip's text size, height and room either side of its text, and the gap before it.
const CHIP_TEXT: f32 = 11.0;
const CHIP_H: f32 = 16.0;
const CHIP_PAD: f32 = 7.0;
const CHIP_GAP: f32 = 8.0;
/// The largest a [`Lead::Dot`](super::Lead::Dot) is drawn, whatever size its row gives it.
pub(super) const DOT_MAX: f32 = 12.0;

/// The colour of a chip in a row's detail line ([`Item::chip`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChipTone {
    /// Quiet: the muted ink on a faint tint of the text colour.
    Neutral,
    /// The accent.
    Info,
    /// Something worked.
    Success,
    /// Something needs attention ("Sign in again").
    Warning,
    /// Something failed.
    Error,
}

/// What [`Menu::filter_key`] did with a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FilterKey {
    /// Not the filter's: the application's, as it would be without one (Enter, Tab, Escape
    /// with nothing to clear, Space on a lit row).
    Unused,
    /// The query changed, so the rows shown did; no row is lit.
    Edited,
    /// Only the caret, the selection or the lit row moved: redraw.
    Moved,
    /// Escape emptied the query. The menu stays open; the next Escape is [`FilterKey::Unused`].
    Cleared,
}

/// The state of a menu's filter.
#[derive(Clone)]
pub(super) struct Filter {
    field: FramedField,
    /// Where the field was last placed.
    rect: Rect,
    /// Whether the lit row was lit from the keyboard (Down, Up), not by the pointer.
    key_lit: bool,
    /// The keyboard-lit row the pointer left for no row; the next Enter chooses it again.
    parked: Option<usize>,
    /// The query [`Menu::follow_query`] last saw; `None` until it looks for the first time.
    seen: Option<String>,
    /// The query as the field held it when last lowercased, and its lowercase form, so
    /// [`Menu::hidden`] lowercases it once per change and not once per row per call.
    lower: LowerCache,
}

#[cfg(test)]
thread_local! {
    /// How many times this thread rebuilt a [`LowerCache`], for the test that counts them.
    static LOWER_REBUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// [`Filter`]'s lowercase query cache; a copy of a menu starts it empty.
#[derive(Default)]
struct LowerCache(std::sync::Mutex<(String, String)>);

impl Clone for LowerCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl<T> Item<T> {
    /// Makes this the current row of an account switcher: filled as a lit row is and marked by an
    /// accent bar at its left, with no check mark in place of the dot and the count. For
    /// [`Menu::new_marked`].
    pub fn current(self) -> MarkedItem<T> {
        MarkedItem::from(self).current()
    }

    /// Makes this row's hint a quiet pill (an unread count). For [`Menu::new_marked`].
    pub fn hint_pill(self) -> MarkedItem<T> {
        MarkedItem::from(self).hint_pill()
    }

    /// Puts a chip in `tone` after this row's detail line ("Sign in again"). It makes the row
    /// two lines high, as [`Item::two_line`] does. For [`Menu::new_marked`].
    pub fn chip(self, text: impl Into<String>, tone: ChipTone) -> MarkedItem<T> {
        MarkedItem::from(self).chip(text, tone)
    }

    /// Gives this one-line row a [`Lead`](super::Lead) of `size` px square, centred in the
    /// icon's column, in place of its icon; the row keeps its height. For [`Menu::new_marked`].
    pub fn inline_lead(self, lead: super::Lead, size: f32) -> MarkedItem<T> {
        MarkedItem::from(self).inline_lead(lead, size)
    }
}

impl<T> MarkedItem<T> {
    /// The same row as the current one ([`Item::current`]).
    pub fn current(mut self) -> Self {
        self.rich.current = true;
        self
    }

    /// The same row with its hint a pill ([`Item::hint_pill`]).
    pub fn hint_pill(mut self) -> Self {
        self.rich.hint_pill = true;
        self
    }

    /// The same row with a chip after its detail line ([`Item::chip`]); a second call replaces
    /// the first.
    pub fn chip(mut self, text: impl Into<String>, tone: ChipTone) -> Self {
        self.rich.chip = Some((text.into(), tone));
        if self.rich.detail.is_none() {
            self.rich.detail = Some(String::new());
        }
        self
    }

    /// The same row with a small lead ([`Item::inline_lead`]); a size that is not finite or not
    /// positive is 20, and one over [`TWO_LINE_H`](super::TWO_LINE_H) is that.
    pub fn inline_lead(mut self, lead: super::Lead, size: f32) -> Self {
        self.rich.lead = Some(lead);
        self.rich.lead_size = Some(if size.is_finite() && size > 0.0 {
            size.min(super::TWO_LINE_H)
        } else {
            20.0
        });
        self
    }

    /// The same row with its check mark on or off, drawn on a row of any kind: a two-line
    /// row's mark is at its right, a one-line row's in the check column. A heading never shows
    /// one. Like [`Item::checked`], it makes the row checkable, so the column is kept.
    pub fn checked(mut self, on: bool) -> Self {
        if !self.rich.heading {
            self.item.checked = on;
            self.item.checkable = true;
        }
        self
    }
}

impl<T: Clone> Menu<T> {
    /// The same menu with `px` between its rows, on top of their heights (a 52 px two-line row
    /// with 2 gives a pitch of 54). The gap is not part of a row, so no pointer is on it; a
    /// separator takes the gap's place before its row. A size that is not finite or not
    /// positive is none, and one over 32 is 32.
    pub fn row_gap(mut self, px: f32) -> Self {
        self.row_gap = if px.is_finite() {
            px.clamp(0.0, 32.0)
        } else {
            0.0
        };
        self
    }

    /// The same menu with its one-line rows' columns set: the centre of the check mark, the
    /// centre of the icon or [`inline lead`](Item::inline_lead), and the start of the label, each
    /// in logical px from the row's left side (the toolkit's own, with marks and icons both, are
    /// 18, 38 and 56). A value that is not finite or is outside 0..=200 leaves the menu's own
    /// columns. Two-line rows and headings lay themselves out and ignore them.
    pub fn columns(mut self, check_x: f32, lead_x: f32, label_x: f32) -> Self {
        let ok = |v: f32| v.is_finite() && (0.0..=200.0).contains(&v);
        self.cols =
            (ok(check_x) && ok(lead_x) && ok(label_x)).then_some((check_x, lead_x, label_x));
        self
    }

    /// The same menu with a text field in its header: typing narrows the rows to those whose
    /// label has every word of the query (case does not matter), Down moves into the list and
    /// Up from its first row back, Escape empties the field before it closes the menu. See
    /// [`filter_key`](Self::filter_key). `placeholder` shows while the field is empty.
    pub fn with_filter(mut self, placeholder: impl Into<String>) -> Self {
        let field = FramedField::new()
            .with_icon(crate::glyph::SEARCH)
            .with_placeholder(placeholder);
        self.filter = Some(Box::new(Filter {
            field,
            rect: Rect::default(),
            key_lit: false,
            parked: None,
            seen: None,
            lower: LowerCache::default(),
        }));
        self
    }

    /// The same menu with undo and redo in its filter field, off by default: Ctrl+Z undoes and
    /// Ctrl+Y or Ctrl+Shift+Z redoes through [`filter_key`](Self::filter_key), which answers
    /// [`FilterKey::Edited`] as it does for typing. Call it after
    /// [`with_filter`](Self::with_filter); a menu without a filter is returned as it is.
    /// [`set_query`](Self::set_query) and Escape's emptying of the query start the history
    /// afresh. The menu has no edit menu of its own for the field: an application that gives
    /// the field one keeps a [`FieldInput`](crate::textfield::FieldInput) beside it, and turns
    /// on its [`undo_rows`](crate::textfield::FieldInput::undo_rows) for the rows.
    pub fn with_filter_undo(mut self) -> Self {
        self.set_filter_undo(true);
        self
    }

    /// Turns the filter field's undo on or off ([`with_filter_undo`](Self::with_filter_undo));
    /// nothing without a filter. Off forgets the history.
    pub fn set_filter_undo(&mut self, on: bool) {
        if let Some(f) = self.filter.as_mut() {
            f.field.field_mut().set_undo(on);
        }
    }

    /// Whether the menu has a filter field.
    pub fn has_filter(&self) -> bool {
        self.filter.is_some()
    }

    /// The text of the filter field; empty without a filter.
    pub fn query(&self) -> &str {
        self.filter.as_ref().map_or("", |f| f.field.text())
    }

    /// Replaces the query (a saved one, or a test's). The lit row is let go in an ordinary
    /// filter, and a changed query takes the list to its top. In a folder picker a changed query
    /// selects the first match, if any.
    pub fn set_query(&mut self, text: &str) {
        if let Some(f) = self.filter.as_mut() {
            f.field.field_mut().set_text(text);
            self.follow_query();
            if self.picker.is_none() {
                self.unlight();
            }
        }
    }

    /// Takes the list to its top when the query is another one than at the last look, however it
    /// was edited: by a key, or in the field itself ([`filter_field_mut`](Self::filter_field_mut):
    /// a paste, a cut, an undo, an application's edit menu). So every placement and every key
    /// look. True when it changed. The first look only notes the query: a menu that has not been
    /// shown keeps the row or the place it is to open at.
    pub(crate) fn follow_query(&mut self) -> bool {
        if self.picker.is_some() {
            return crate::submenu::picker::refilter(self);
        }
        let Some(f) = self.filter.as_mut() else {
            return false;
        };
        if f.seen.as_deref() == Some(f.field.text()) {
            return false;
        }
        let shown = f.seen.replace(f.field.text().to_owned()).is_some();
        if shown {
            f.parked = None;
            // A row that is no longer lit is not brought into view.
            self.reveal = self.reveal.filter(|_| self.hover == self.reveal);
            self.back_to_top();
            if self.hover.is_some_and(|i| {
                self.hidden(i) || (!self.rows.is_empty() && !self.row_in_view(i))
            }) {
                self.unlight();
            }
        }
        shown
    }

    /// Lets the lit row go, however it was lit.
    pub(super) fn unlight(&mut self) {
        self.mark_key_lit(false);
        self.set_keyboard_hover(None);
    }

    /// Whether the keyboard is in the filter field. A folder picker keeps the field focused
    /// while a match is selected. An ordinary filtered menu gives the keys to its lit row.
    pub fn filter_focused(&self) -> bool {
        self.filter.is_some() && (self.picker.is_some() || self.hover.is_none())
    }

    /// Where the filter field was last placed, or an empty rectangle without a filter or before
    /// the first draw. It does not move with the rows' scroll.
    pub fn filter_rect(&self) -> Rect {
        if self.picker.is_some() {
            return self.header_field_rect(true);
        }
        self.filter.as_ref().map(|f| f.rect).unwrap_or_default()
    }

    /// The filter's field, for the application's pointer and clipboard routing
    /// ([`FramedField::press`] with [`filter_rect`](Self::filter_rect), the text input). `None`
    /// without a filter. The rows shown follow whatever text it holds at the next placement, from
    /// the top of the list when it changed.
    pub fn filter_field_mut(&mut self) -> Option<&mut FramedField> {
        self.filter.as_mut().map(|f| &mut f.field)
    }

    /// Whether row `index` is on show: false past the last row and for a row the query hides.
    pub fn is_shown(&self, index: usize) -> bool {
        index < self.items.len() && !self.hidden(index)
    }

    /// Whether the query hides row `index`: a heading while there is a query, and a row whose
    /// label lacks a word of it. False with no filter or an empty query.
    pub(crate) fn hidden(&self, index: usize) -> bool {
        if self.picker.is_some() {
            return false;
        }
        let Some(f) = &self.filter else {
            return false;
        };
        let raw = f.field.text();
        if raw.trim().is_empty() {
            return false;
        }
        let Some(item) = self.items.get(index) else {
            return false;
        };
        if self.is_heading(index) {
            return true;
        }
        let mut cache = f.lower.0.lock().unwrap_or_else(|e| e.into_inner());
        if cache.0 != raw {
            *cache = (raw.to_string(), raw.to_lowercase());
            #[cfg(test)]
            LOWER_REBUILDS.with(|n| n.set(n.get() + 1));
        }
        let label = self.shown(&item.label).0.to_lowercase();
        !cache.1.split_whitespace().all(|w| label.contains(w))
    }

    /// The part of the menu below its header: where a row can be hit, as
    /// [`body_contains`](Self::body_contains) says for a point. For the accessibility tree, which
    /// cuts each row's bounds to it.
    pub(crate) fn body_rect(&self) -> Rect {
        let head = self.header_h().min(self.rect.h.max(0.0));
        Rect::new(
            self.rect.x,
            self.rect.y + head,
            self.rect.w,
            self.rect.h - head,
        )
    }

    /// The hint the filter field shows while it is empty; empty without a filter.
    #[cfg(feature = "a11y")]
    pub(crate) fn filter_hint(&self) -> &str {
        self.filter.as_ref().map_or("", |f| f.field.placeholder())
    }

    /// Whether a point is in the menu below its header: where a row can be hit.
    pub(crate) fn body_contains(&self, x: f32, y: f32) -> bool {
        let head = self.header_h();
        self.rect.contains(x, y) && y >= self.rect.y + head
    }

    /// Whether a query hides rows, so separators go too.
    pub(crate) fn filtering(&self) -> bool {
        !self.query().trim().is_empty()
    }

    /// The height of the header above the rows: [`FILTER_H`] with a filter, else 0.
    pub(super) fn header_h(&self) -> f32 {
        if self.filter.is_some() { FILTER_H } else { 0.0 }
    }

    /// The first row on show, which takes no gap before it.
    pub(super) fn first_shown(&self) -> usize {
        (0..self.items.len())
            .find(|&i| !self.hidden(i))
            .unwrap_or(0)
    }

    /// The room above row `index` besides the rows before it: its separator, else the row gap
    /// (none above the first row on show, and none for a row that is hidden).
    pub(super) fn before(&self, index: usize, look: &super::Look, first: usize) -> f32 {
        if self.hidden(index) {
            return 0.0;
        }
        if self.items[index].separator_before && !self.filtering() {
            look.separator
        } else if index > first {
            self.row_gap
        } else {
            0.0
        }
    }

    /// The first row on show that can be lit.
    fn first_lightable(&self) -> Option<usize> {
        (0..self.items.len()).find(|&i| self.items[i].enabled && !self.hidden(i))
    }

    /// A key while the menu is open, for a menu with a filter ([`with_filter`](Self::with_filter));
    /// `typed` is the text the key produced and `repeat` the event's repeat flag. Give it the key
    /// first and act on what it answers.
    ///
    /// * In the field (no row lit), text and editing keys edit the query
    ///   ([`FilterKey::Edited`] when it changed) and Down lights the first row. Enter lights the
    ///   first row on show and is [`FilterKey::Unused`]: the application's own Enter then
    ///   chooses it ([`activate`](Self::activate)). After the scrollbar was used
    ///   ([`bar_press`](Self::bar_press), [`bar_pointer`](Self::bar_pointer)) it lights nothing
    ///   while the query is empty, until a row is lit again.
    /// * In the list, Up and Down move the lit row, Up from the first returning to the field;
    ///   text goes to the field and lets the row go; Space, Enter, Tab and the rest are `Unused`.
    /// * Escape empties a query ([`FilterKey::Cleared`], one of only spaces included); with nothing to empty it is `Unused`,
    ///   so the application closes the menu. An Escape that repeats because the key is held is
    ///   always swallowed (`Moved`), so a held key that emptied the query does not go on to close
    ///   the menu; only a fresh press closes it.
    ///
    /// A menu with no filter answers `Unused` to everything.
    pub fn filter_key(
        &mut self,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        repeat: bool,
    ) -> FilterKey {
        if self.filter.is_none() {
            return FilterKey::Unused;
        }
        self.follow_query();
        let plain = !mods.ctrl && !mods.alt && !mods.control;
        // A row the scrollbar took out of view is not chosen unseen.
        if matches!(key, KeyName::Enter | KeyName::Space) && self.lit_out_of_view() {
            return FilterKey::Moved;
        }
        match key {
            KeyName::Escape if plain => {
                // The raw query decides, not the trimmed one: a query of only spaces shows
                // every row, but it is text in the field, and Escape clears it first.
                if !self.query().is_empty() {
                    self.set_query("");
                    return FilterKey::Cleared;
                }
                return if repeat {
                    FilterKey::Moved
                } else {
                    FilterKey::Unused
                };
            }
            KeyName::Down if plain => {
                let moved = match self.hover {
                    None => self.light(self.first_lightable()),
                    Some(_) => {
                        self.step(true);
                        FilterKey::Moved
                    }
                };
                self.mark_key_lit(true);
                return moved;
            }
            KeyName::Up if plain => {
                return match self.hover {
                    Some(i) if self.first_lightable() == Some(i) => {
                        self.hover = None;
                        self.mark_key_lit(false);
                        FilterKey::Moved
                    }
                    Some(_) => {
                        self.step(false);
                        self.mark_key_lit(true);
                        FilterKey::Moved
                    }
                    None => FilterKey::Unused,
                };
            }
            KeyName::Enter | KeyName::Tab if self.hover.is_none() => {
                if *key == KeyName::Enter && plain {
                    // A row the keyboard lit and the pointer then left for no row is still the
                    // one Enter means; otherwise the first on show.
                    let parked = self
                        .filter
                        .as_mut()
                        .and_then(|f| f.parked.take())
                        .filter(|&i| self.is_shown(i) && self.items[i].enabled);
                    let row = parked.or_else(|| self.first_lightable());
                    self.light(row.filter(|&i| self.enter_may_choose(i)));
                }
                return FilterKey::Unused;
            }
            _ => {}
        }
        let text = typed.is_some_and(|t| t.chars().any(|c| !c.is_control()));
        if self.hover.is_some() && (!text || *key == KeyName::Space || !plain) {
            return FilterKey::Unused;
        }
        self.hover = None;
        let Some(f) = self.filter.as_mut() else {
            return FilterKey::Unused;
        };
        f.key_lit = false;
        f.parked = None;
        let out = f.field.key(key, mods, typed, true, repeat);
        self.follow_query();
        match out {
            field::Outcome::Used(true) | field::Outcome::Cleared => FilterKey::Edited,
            field::Outcome::Used(false) => FilterKey::Moved,
            _ => FilterKey::Unused,
        }
    }

    /// The row the keyboard lit is no longer the one Enter means.
    pub(super) fn forget_key_row(&mut self) {
        self.mark_key_lit(false);
    }

    /// Notes whether the row now lit was lit from the keyboard, and forgets a parked one.
    fn mark_key_lit(&mut self, lit: bool) {
        if let Some(f) = self.filter.as_mut() {
            f.key_lit = lit;
            f.parked = None;
        }
    }

    /// The pointer moved from the lit row `before` to `after`. A row the keyboard lit and the
    /// pointer left for no row is parked, so an Enter in the field still chooses it; a row the
    /// pointer lit is not.
    pub(super) fn pointer_moved(&mut self, before: Option<usize>, after: Option<usize>) {
        let Some(f) = self.filter.as_mut() else {
            return;
        };
        match (before, after) {
            (Some(i), None) if f.key_lit => f.parked = Some(i),
            (_, Some(_)) => {
                f.key_lit = false;
                f.parked = None;
            }
            _ => {}
        }
    }

    /// Lights `row`, if any, and says the lit row moved.
    fn light(&mut self, row: Option<usize>) -> FilterKey {
        match row {
            Some(i) => {
                self.highlight(i);
                FilterKey::Moved
            }
            None => FilterKey::Unused,
        }
    }

    /// Places the filter field in the menu just placed, and draws it with the line under it.
    pub(super) fn draw_header(&mut self, p: &mut Painter, pal: &Palette) {
        let (rect, focused, hc) = (self.rect, self.filter_focused(), self.high_contrast);
        let field_rect = self.header_field_rect(false);
        let Some(f) = self.filter.as_mut() else {
            return;
        };
        f.rect = field_rect;
        let look = field::Look {
            focused,
            high_contrast: hc,
            ..field::Look::default()
        };
        let _caret = field::draw_with_caret(p, pal, f.rect, &mut f.field, look, true);
        #[cfg(feature = "host")]
        if let Some(picker) = &mut self.picker {
            picker.caret = _caret;
        }
        let line = Rect::new(rect.x + 1.0, rect.y + FILTER_H - 1.0, rect.w - 2.0, 1.0);
        p.fill(line, pal.popup_line);
    }

    fn header_field_rect(&self, clip: bool) -> Rect {
        let rect = self.rect;
        Rect::new(
            rect.x + FILTER_PAD,
            rect.y + FILTER_PAD,
            (rect.w - 2.0 * FILTER_PAD).max(0.0),
            if clip {
                field::HEIGHT.min((rect.h - FILTER_PAD).max(0.0))
            } else {
                field::HEIGHT
            },
        )
    }

    /// Whether row `index` is the current one ([`Item::current`]). False past the last row.
    pub fn is_current(&self, index: usize) -> bool {
        self.rich(index).is_some_and(|r| r.current)
    }

    /// Whether row `index` shows its hint as a pill ([`Item::hint_pill`]). False past the last
    /// row.
    pub fn has_hint_pill(&self, index: usize) -> bool {
        self.rich(index).is_some_and(|r| r.hint_pill)
    }

    /// The chip row `index` shows in its detail line ([`Item::chip`]): its text and tone.
    pub fn row_chip(&self, index: usize) -> Option<(&str, ChipTone)> {
        let (text, tone) = self.rich(index)?.chip.as_ref()?;
        Some((text, *tone))
    }

    /// The fill of the current row and the bar at its left, drawn before its text.
    pub(super) fn draw_current(
        &self,
        p: &mut Painter,
        pal: &Palette,
        index: usize,
        r: Rect,
        on_glass: bool,
    ) {
        if !self.is_current(index) {
            return;
        }
        if on_glass || self.hover != Some(index) {
            p.rbox_a(r, self.look.hover_radius, pal.hover, self.lit_alpha());
        }
        let h = (r.h - 20.0).max(12.0);
        p.rbox(
            Rect::new(r.x + 2.0, r.cy() - h / 2.0, 3.0, h),
            1.5,
            pal.accent,
        );
    }

    /// The width of a hint pill: its text and the room either side of it.
    pub(super) fn pill_width(&self, p: &mut Painter, hint: &str) -> f32 {
        p.measure(Face::Ui, PILL_TEXT, hint) + 2.0 * PILL_PAD
    }

    /// Draws the arrow of a row that opens a submenu, its hint (a pill when asked), or both at the
    /// right of `r`, and answers the room it takes. `strong` is the high-contrast highlight.
    pub(super) fn draw_trailing(
        &self,
        p: &mut Painter,
        pal: &Palette,
        index: usize,
        r: Rect,
        strong: bool,
    ) -> f32 {
        let item = &self.items[index];
        let ink = |c| if strong { pal.on_accent } else { c };
        let arrow = if self.opens_submenu(index) {
            let c = ink(if item.enabled { pal.muted } else { pal.faint });
            p.icon(crate::glyph::RIGHT, 12.0, r.right() - 12.0, r.cy(), c);
            if !self.submenu_hints {
                return ARROW - 2.0;
            }
            ARROW - 2.0
        } else {
            0.0
        };
        let right = r.right() - arrow;
        let hint = if item.hint.is_empty() {
            0.0
        } else if self.has_hint_pill(index) {
            let w = self.pill_width(p, &item.hint);
            let pill = Rect::new(right - 10.0 - w, r.cy() - PILL_H / 2.0, w, PILL_H);
            let (fill, text) = if strong {
                (mix(pal.accent, pal.on_accent, 0.25), pal.on_accent)
            } else {
                let text = if !item.enabled {
                    pal.faint
                } else {
                    self.pill_hint_ink(pal)
                };
                (hint_pill_fill(pal), text)
            };
            p.rbox(pill, PILL_H / 2.0, fill);
            p.text_center(Face::Ui, PILL_TEXT, pill, &item.hint, text);
            w + 18.0
        } else {
            p.text_right(
                Face::Ui,
                12.0,
                right - 10.0,
                r.cy(),
                &item.hint,
                ink(if item.enabled {
                    self.hint_ink(pal)
                } else {
                    pal.faint
                }),
            ) + 18.0
        };
        arrow + hint
    }

    /// The width of row `index`'s chip and the gap before it, `detail` being the line it follows.
    pub(super) fn chip_width(&self, p: &mut Painter, index: usize, detail: &str) -> f32 {
        let Some((text, _)) = self.row_chip(index) else {
            return 0.0;
        };
        let gap = if detail.is_empty() { 0.0 } else { CHIP_GAP };
        gap + p.measure(Face::Semibold, CHIP_TEXT, text) + 2.0 * CHIP_PAD
    }

    /// Draws row `index`'s chip after its detail line, which starts at `x` and is centred on
    /// `y`, when the two fit in `room`.
    pub(super) fn draw_chip(
        &self,
        p: &mut Painter,
        pal: &Palette,
        index: usize,
        (x, y, room): (f32, f32, f32),
        detail: &str,
    ) {
        let Some((text, tone)) = self.row_chip(index) else {
            return;
        };
        let before = if detail.is_empty() {
            0.0
        } else {
            p.measure(Face::Ui, super::DETAIL_TEXT, detail) + CHIP_GAP
        };
        let w = p.measure(Face::Semibold, CHIP_TEXT, text) + 2.0 * CHIP_PAD;
        if before + w > room {
            return;
        }
        let (fill, ink) = tone_colours(pal, tone, self.high_contrast);
        let chip = Rect::new(x + before, y - CHIP_H / 2.0, w, CHIP_H);
        p.rbox(chip, CHIP_H / 2.0, fill);
        p.text_center(Face::Semibold, CHIP_TEXT, chip, text, ink);
    }

    /// Draws row `index`'s inline lead centred on `cx`, `cy` when it has one, and says so.
    pub(super) fn draw_inline_lead(&self, p: &mut Painter, index: usize, cx: f32, cy: f32) -> bool {
        let Some(r) = self.rich(index) else {
            return false;
        };
        let (Some(lead), Some(size), None) = (&r.lead, r.lead_size, &r.detail) else {
            return false;
        };
        let square = Rect::new(cx - size / 2.0, cy - size / 2.0, size, size);
        super::rows::draw_lead(p, square, lead, self.items[index].enabled);
        true
    }

    /// Whether any row has an inline lead, which takes the icon column.
    pub(super) fn has_inline_leads(&self) -> bool {
        self.rich
            .iter()
            .any(|r| r.lead.is_some() && r.lead_size.is_some() && r.detail.is_none())
    }
}

/// The fill and ink of a chip of `tone`.
fn tone_colours(pal: &Palette, tone: ChipTone, high_contrast: bool) -> (Rgb, Rgb) {
    let severity = match tone {
        ChipTone::Neutral => return (mix(pal.popup, pal.text, 0.1), pal.muted),
        ChipTone::Info => Severity::Info,
        ChipTone::Success => Severity::Success,
        ChipTone::Warning => Severity::Warning,
        ChipTone::Error => Severity::Error,
    };
    let ink = severity_colors_in(severity, pal, high_contrast).ink;
    (mix(pal.popup, ink, if pal.dark { 0.22 } else { 0.12 }), ink)
}

#[cfg(test)]
#[path = "menu_kmail_tests.rs"]
mod tests;

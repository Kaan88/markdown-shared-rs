//! The richer rows of a [`Menu`] (Barbican's ask K-e), all opt in through [`MarkedItem`] and
//! [`Menu::new_marked`], so an [`Item`] literal and a menu made by [`Menu::new`] are unchanged:
//!
//! * a **danger** row ([`Item::danger`]): its label and icon in the error ink, the colour an
//!   InfoBar's error and a field's error use, for an action that destroys (Delete, Sign out);
//! * a **heading** row ([`Item::heading`]): [`HEADING_H`] px high, its text [`HEADING_TEXT`] px
//!   semibold in the muted colour, never lit, never chosen, skipped by the arrow keys;
//! * a **two-line** row ([`Item::two_line`]): [`TWO_LINE_H`] px high, a leading [`Lead`] (an
//!   avatar's initials in a tile or a circle, or a glyph in a tile) [`LEAD_SIZE`] px square, the
//!   label over a muted second line of [`DETAIL_TEXT`] px (an account switcher, identities);
//! * a **multi-check** row ([`Item::multi_check`]): a check mark that turns over when the row is
//!   chosen, and a menu that stays open ([`Menu::activate`], [`Menu::keeps_open`]), for tagging
//!   with several tags in one visit.
//!
//! A [`Cascade`](crate::submenu::Cascade) made with `Cascade::new_marked` takes all of these rows
//! at every level, a multi-check row included: its mark turns over when it is chosen and
//! `Cascade::keeps_open` is true.
//!
//! Deliberately not here: [`row_span_with`] knows the plain row height only: use [`Menu::row_rect`] for a menu
//! with headings or two-line rows. Also not here: a photo in a two-line row's lead (initials or a glyph only; draw a photo over
//! [`Menu::row_rect`] if needed); a heading's own separator (use [`Item::sep`] before it); a
//! danger row's own highlight colour (it is lit as any row, with the hover fill).

use super::{Item, Look, MarkedItem, Menu, row_span_with};
use crate::gfx::{Face, Painter, Rect, Rgb};
use crate::theme::Palette;

/// The height of a heading row ([`Item::heading`]), in logical px.
pub const HEADING_H: f32 = 26.0;
/// The size of a heading row's text, semibold, in logical px.
pub const HEADING_TEXT: f32 = 11.0;
/// The room before a heading's text, from the menu's side, in logical px.
pub const HEADING_PAD: f32 = 14.0;
/// The height of a two-line row ([`Item::two_line`]), in logical px.
pub const TWO_LINE_H: f32 = 52.0;
/// The side of a two-line row's leading tile or circle, in logical px.
pub const LEAD_SIZE: f32 = 32.0;
/// The size of a two-line row's second line, in logical px.
pub const DETAIL_TEXT: f32 = 12.0;
/// The room before a two-line row's lead, and between the lead and the text, in logical px.
const LEAD_GAP: f32 = 10.0;
/// The room a two-line row's check mark takes at its right, before the hint.
const MARK_W: f32 = 24.0;

/// What a two-line row shows before its text ([`MarkedItem::lead`]).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Lead {
    /// Initials (one or two letters, the caller's choice) in white on a rounded square of
    /// `fill`, its corners 23% of its side, as Barbican's account tiles.
    Tile { text: String, fill: Rgb },
    /// Initials in white on a circle of `fill`.
    Round { text: String, fill: Rgb },
    /// A glyph from [`crate::glyph`] in white on a rounded square of `fill`.
    Icon { glyph: &'static str, fill: Rgb },
    /// A filled circle of this colour, as a tag's dot, as wide as its lead's square up to
    /// 12 px. It takes no text.
    Dot(Rgb),
}

/// The kind of a row past its mark, kept beside the item so that [`Item`]'s fields stay as
/// they are.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Rich {
    pub(crate) danger: bool,
    pub(crate) heading: bool,
    pub(crate) stays_open: bool,
    pub(crate) detail: Option<String>,
    pub(crate) lead: Option<Lead>,
    /// The side of a one-line row's lead ([`Item::inline_lead`]).
    pub(crate) lead_size: Option<f32>,
    /// The current row ([`Item::current`]).
    pub(crate) current: bool,
    /// The hint is drawn as a pill ([`Item::hint_pill`]).
    pub(crate) hint_pill: bool,
    /// A chip after the detail line ([`Item::chip`]).
    pub(crate) chip: Option<(String, super::ChipTone)>,
}

impl<T> Item<T> {
    /// Makes this a danger row: its label and icon in the error ink (the palette's `danger`
    /// on a light palette, [`crate::infobar::DARK_ERROR_INK`] on a dark one that is not high
    /// contrast). Chosen and lit as any row. For [`Menu::new_marked`].
    pub fn danger(self) -> MarkedItem<T> {
        MarkedItem::from(self).danger()
    }

    /// Makes this a heading row: its label drawn [`HEADING_TEXT`] px semibold in the muted
    /// colour, [`HEADING_H`] px high, never lit and never chosen (it is disabled; the id is
    /// never returned). An icon, a hint or a check on it is not drawn. For
    /// [`Menu::new_marked`].
    pub fn heading(mut self) -> MarkedItem<T> {
        self.enabled = false;
        self.checkable = false;
        self.checked = false;
        let mut m = MarkedItem::from(self);
        m.rich.heading = true;
        m
    }

    /// Makes this a check row that keeps the menu open: chosen, its mark turns over and
    /// [`Menu::keeps_open`] is true, so the application leaves the menu open. `on` is the
    /// mark it starts with. For [`Menu::new_marked`].
    pub fn multi_check(self, on: bool) -> MarkedItem<T> {
        MarkedItem::from(self.checked(on)).stays_open()
    }

    /// Makes this a two-line row: the label over `detail` in the muted colour, [`TWO_LINE_H`]
    /// px high; give it a [`Lead`] with [`MarkedItem::lead`]. An icon on it is not drawn (the
    /// lead takes its place); a hint is, at the right. An empty `detail` still makes the row
    /// two lines high, its second line blank. For [`Menu::new_marked`].
    pub fn two_line(self, detail: impl Into<String>) -> MarkedItem<T> {
        MarkedItem::from(self).detail(detail)
    }
}

impl<T> MarkedItem<T> {
    /// The same row drawn in the error ink ([`Item::danger`]).
    pub fn danger(mut self) -> Self {
        self.rich.danger = true;
        self
    }

    /// The same row keeping the menu open when chosen, its check mark turning over
    /// ([`Item::multi_check`]). It makes the row checkable.
    pub fn stays_open(mut self) -> Self {
        self.item.checkable = true;
        self.rich.stays_open = true;
        self
    }

    /// The same row with a second line ([`Item::two_line`]).
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.rich.detail = Some(detail.into());
        self
    }

    /// The same row with `lead` before its text. Drawn only on a two-line row
    /// ([`Item::two_line`]); a one-line row keeps its icon.
    pub fn lead(mut self, lead: Lead) -> Self {
        self.rich.lead = Some(lead);
        self
    }
}

impl<T: Clone> Menu<T> {
    pub(crate) fn rich(&self, index: usize) -> Option<&Rich> {
        if index < self.items.len() {
            self.rich.get(index)
        } else {
            None
        }
    }

    /// Whether row `index` is a danger row ([`Item::danger`]). False past the last row.
    pub fn is_danger(&self, index: usize) -> bool {
        self.rich(index).is_some_and(|r| r.danger)
    }

    /// Whether row `index` is a heading ([`Item::heading`]). False past the last row.
    pub fn is_heading(&self, index: usize) -> bool {
        self.rich(index).is_some_and(|r| r.heading)
    }

    /// Whether row `index` keeps the menu open when chosen ([`Item::multi_check`]). False past
    /// the last row.
    pub fn stays_open(&self, index: usize) -> bool {
        self.rich(index).is_some_and(|r| r.stays_open)
    }

    /// Whether the lit row keeps the menu open: after [`click`](Self::click) gave
    /// `Outcome::Chosen`, or [`activate`](Self::activate) an id, the application leaves the
    /// menu open when this is true. False with no lit row.
    pub fn keeps_open(&self) -> bool {
        self.hover.is_some_and(|i| self.stays_open(i))
    }

    /// Chooses the lit row, for Enter, Space, or after [`access_key`](Self::access_key) lit a
    /// row (which returns the id but turns nothing over): its id and whether the menu
    /// stays open. A multi-check row ([`Item::multi_check`]) turns its mark over first, so
    /// `items[i].checked` is the new state. `None` with no lit row, or a disabled one (a
    /// heading included). [`click`](Self::click) does the same for a pointer.
    pub fn activate(&mut self) -> Option<(T, bool)> {
        let i = self.hover?;
        let id = self.chosen()?;
        let keep = self.stays_open(i);
        if keep {
            self.items[i].checked = !self.items[i].checked;
        }
        Some((id, keep))
    }

    /// The height of row `index` in `look`: a heading's, a two-line row's, or the look's row.
    pub(crate) fn row_h(&self, index: usize, look: &Look) -> f32 {
        if self.hidden(index) {
            return 0.0;
        }
        match self.rich(index) {
            Some(r) if r.heading => HEADING_H,
            Some(r) if r.detail.is_some() => TWO_LINE_H.max(look.row),
            _ => look.row,
        }
    }

    /// Where row `index` sits below the menu's top and its height: [`row_span_with`] for a
    /// menu of plain rows, and the rows' own heights otherwise.
    pub(crate) fn span(&self, index: usize, look: &Look) -> (f32, f32) {
        if self.rich.is_empty()
            && self.row_gap == 0.0
            && self.filter.is_none()
            && self.option_groups.is_empty()
        {
            return row_span_with(&self.items, index, look);
        }
        let first = self.first_shown();
        let mut y = look.pad;
        for i in 0..self.items.len() {
            y += self.before(i, look, first) + self.option_heading_h(i);
            if i == index {
                return (y, self.row_h(i, look));
            }
            y += self.row_h(i, look);
        }
        (y, look.row)
    }

    /// The width row `index` asks for past the plain measure, or `None` for a plain row.
    pub(crate) fn rich_width(&self, p: &mut Painter, index: usize, hint: f32) -> Option<f32> {
        let r = self.rich(index)?;
        let item = &self.items[index];
        if r.heading {
            let (label, _) = self.shown(&item.label);
            return Some(heading_width(p, &label));
        }
        let detail = r.detail.as_ref()?;
        let (label, _) = self.shown(&item.label);
        let second = p.measure(Face::Ui, DETAIL_TEXT, detail) + self.chip_width(p, index, detail);
        let text = p.measure(Face::Ui, self.look.text, &label).max(second);
        // The row is inset from the menu's sides; the text keeps 8 px before the hint or edge,
        // and 8 to spare, and a checkable row keeps the mark's room.
        let mark = if item.checkable { MARK_W } else { 0.0 };
        Some(2.0 * self.look.inset + LEAD_GAP + LEAD_SIZE + LEAD_GAP + text + hint + mark + 16.0)
    }

    /// The ink of row `index`'s label and icon: the error ink on a danger row.
    pub(crate) fn rich_ink(&self, pal: &Palette, index: usize, plain: Rgb) -> Rgb {
        if self.is_danger(index) && self.items[index].enabled {
            crate::controls::field::error_ink(pal, self.high_contrast)
        } else {
            plain
        }
    }

    /// Draws a heading or a two-line row in `r` and says so; a plain row draws nothing here.
    /// `strong` is the high-contrast highlight, whose ink is `on_accent`.
    pub(crate) fn draw_rich(
        &self,
        p: &mut Painter,
        pal: &Palette,
        index: usize,
        r: Rect,
        strong: bool,
    ) -> bool {
        let Some(rich) = self.rich(index) else {
            return false;
        };
        let item = &self.items[index];
        if rich.heading {
            let (label, _) = self.shown(&item.label);
            draw_heading(p, self.detail_ink(pal), self.rect, r.cy(), &label);
            return true;
        }
        let Some(detail) = &rich.detail else {
            return false;
        };
        let ink = |c| if strong { pal.on_accent } else { c };
        let lead = Rect::new(
            r.x + LEAD_GAP,
            r.cy() - LEAD_SIZE / 2.0,
            LEAD_SIZE,
            LEAD_SIZE,
        );
        if let Some(l) = &rich.lead {
            draw_lead(p, lead, l, item.enabled);
        }
        let hint_w = self.draw_trailing(p, pal, index, r, strong);
        let x = lead.right() + LEAD_GAP;
        let mark_w = if item.checkable { MARK_W } else { 0.0 };
        let room = r.right() - x - hint_w - mark_w - 8.0;
        let main = ink(self.rich_ink(pal, index, if item.enabled { pal.text } else { pal.faint }));
        let (label, key) = self.shown(&item.label);
        p.text(
            Face::Ui,
            self.look.text,
            x,
            r.cy() - 9.0,
            &label,
            main,
            room,
        );
        if let Some(key) = key.filter(|_| self.access_visible)
            && p.measure(Face::Ui, self.look.text, &label) <= room
        {
            p.underline_range(Face::Ui, self.look.text, x, r.cy() - 9.0, &label, key, main);
        }
        let quiet = ink(if item.enabled {
            self.detail_ink(pal)
        } else {
            pal.faint
        });
        p.text(Face::Ui, DETAIL_TEXT, x, r.cy() + 9.0, detail, quiet, room);
        self.draw_chip(p, pal, index, (x, r.cy() + 9.0, room), detail);
        if item.checked && !rich.current {
            super::draw_mark(
                p,
                self.is_radio(index),
                r.right() - hint_w - MARK_W / 2.0,
                r.cy(),
                ink(pal.accent),
            );
        }
        true
    }
}

pub(super) fn heading_width(p: &mut Painter, label: &str) -> f32 {
    2.0 * HEADING_PAD + p.measure(Face::Semibold, HEADING_TEXT, label)
}

pub(super) fn draw_heading(p: &mut Painter, ink: Rgb, card: Rect, cy: f32, label: &str) {
    let x = card.x + HEADING_PAD;
    let room = card.right() - HEADING_PAD - x;
    p.text(Face::Semibold, HEADING_TEXT, x, cy, label, ink, room);
}

/// The side of a [`Lead::Dot`] as the menu draws it, and so as a drop-down's field does.
pub(crate) const DOT_SIZE: f32 = super::kmail::DOT_MAX;

/// Draws a [`Lead::Dot`] of `fill` centred on `cx`, `cy`, faded to half when `enabled` is false:
/// exactly what a menu row's dot is, for a drop-down's closed field.
pub(crate) fn draw_dot(p: &mut Painter, cx: f32, cy: f32, fill: Rgb, enabled: bool) {
    let square = Rect::new(cx - DOT_SIZE / 2.0, cy - DOT_SIZE / 2.0, DOT_SIZE, DOT_SIZE);
    draw_lead(p, square, &Lead::Dot(fill), enabled);
}

/// Draws `lead` in the square `r`, faded to half for a disabled row.
pub(crate) fn draw_lead(p: &mut Painter, r: Rect, lead: &Lead, enabled: bool) {
    const WHITE: Rgb = [255, 255, 255];
    let a = if enabled { 1.0 } else { 0.5 };
    let (radius, fill) = match lead {
        Lead::Tile { fill, .. } | Lead::Icon { fill, .. } => (r.w * 0.23, *fill),
        Lead::Round { fill, .. } => (r.w / 2.0, *fill),
        Lead::Dot(fill) => {
            let d = r.w.min(r.h).min(super::kmail::DOT_MAX);
            let dot = Rect::new(r.cx() - d / 2.0, r.cy() - d / 2.0, d, d);
            return p.rbox_a(dot, d / 2.0, *fill, a);
        }
    };
    p.rbox_a(r, radius, fill, a);
    let ink = if enabled {
        WHITE
    } else {
        crate::gfx::mix(fill, WHITE, 0.5)
    };
    match lead {
        Lead::Tile { text, .. } | Lead::Round { text, .. } => {
            let inside = r.inset(r.w * 0.1);
            let clip = p.clip(inside);
            p.text_center(Face::Semibold, 15.0 * r.w / LEAD_SIZE, inside, text, ink);
            p.restore(clip);
        }
        Lead::Icon { glyph, .. } => p.icon(glyph, 16.0 * r.w / LEAD_SIZE, r.cx(), r.cy(), ink),
        Lead::Dot(_) => {}
    }
}

#[cfg(test)]
#[path = "menu_rows_tests.rs"]
mod tests;

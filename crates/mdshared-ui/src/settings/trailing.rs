//! An action row with several controls at its right ([`Form::show_with_controls`]): a pill
//! after the label (a short word in a rounded outline, "Primary"), a button, and an overflow
//! button "..." that opens a menu of its own. It is the row of an application's list of
//! addresses, drawn by the form instead of over it.
//!
//! The row is an ordinary [`Row::Action`](super::Row::Action) (its label, and a help line from
//! [`Form::describe_action`]) with a mark by its id, as [`Form::show_as_slider`] marks a number
//! row; its own button is not drawn. The controls:
//!
//! - **the overflow button** ([`Slot::More`], [`RowControls::more`]): a 32 by 28 subtle
//!   button at the row's right edge. A click or Enter or Space opens a menu of the given words
//!   under it; choosing one is reported as below. Two opt-in variants: [`RowControls::more_items_full`]
//!   gives the menu full items (checks, separators, danger, disabled rows, shortcuts, icons), and
//!   [`RowControls::more_reported`] opens no menu at all and only reports the press, for an
//!   application that opens a menu of its own under [`Form::slot_rect`].
//! - **the button** ([`Slot::Button`], [`RowControls::button`]): a secondary button just left
//!   of the overflow slot, as wide as its word.
//! - **the pill** ([`Slot::Pill`], [`RowControls::pill`]): drawn after the label's text. It is
//!   a statement, not a control, unless [`RowControls::pill_pressable`] says so; a label too
//!   long to leave room for it hides it.
//!
//! **The slots do not move.** The overflow slot is reserved at the right edge whether or not a
//! row has the button, and the button's slot sits against it, so the buttons of a list of rows
//! line up in two columns when some rows lack one control: an empty slot stays empty and the
//! others do not shift into it. [`Form::slot_rect`] gives the rectangle each control has, empty
//! for a control the row lacks.
//!
//! **Pointer and keys.** Each control has a hit rectangle ([`Form::slot_rect`]), hovers, and acts
//! when the button comes up on the control it went down on. Each is a Tab stop: Tab and Shift+Tab
//! step through the row's controls, left to right, before leaving the row, and the keyboard's
//! ring is drawn on the one the keyboard is on ([`Form::focus_slot`]). Enter and Space act on
//! it. A row with no control to stop on is not a stop at all.
//!
//! **What comes back.** Pressing the button or a pressable pill is an
//! [`Outcome::Action`](super::Outcome::Action) with the row's id, choosing a menu item too; what
//! was pressed is told by [`Form::take_control_press`], which gives each press once. For the
//! overflow button, `item` is the index of the item chosen in the list the caller gave (every
//! item counts, a separator is not an item of its own), and `None` when the button was only
//! pressed ([`RowControls::more_reported`]: the application's own menu). Opening the
//! menu is [`Outcome::Redraw`](super::Outcome::Redraw). The menu is the form's own (a dropdown
//! has the same one), so it takes the keys and the pointer, closes on Escape or a press outside
//! it, and is drawn over the page.
//!
//! **A form's footer** ([`RowControls::footer`], opt-in): the row that ends an inline form. It
//! holds two buttons at its right edge, side by side and in this order: a secondary Cancel
//! ([`Slot::Cancel`]) and the primary commit (Save, Create: [`Slot::Button`]). No overflow slot
//! is reserved and no pill is drawn. Both are Tab stops, Cancel first. When the two do not fit
//! beside each other inside the row, they stack, commit above Cancel, both right-aligned, if the
//! row is tall enough for two; otherwise they keep one line from the row's left padding and the
//! commit's caption is cut. [`Form::footer_fits`] tells the application which, so it can give a
//! shorter caption.
//!
//! Deliberately not here: controls on a text row (that is [`Form::show_with_suffix`], in
//! `settings/suffix.rs`), more than one button, a pill that is not text, icons on the button,
//! disabled controls, headings or sub-menus in the overflow menu, a menu that stays open after
//! a choice, and the application's own meaning of a press. (The overflow menu's items may be
//! more than words, but only by the opt-in [`RowControls::more_items_full`].)

use super::{Form, Look, Outcome, Row, Target};
use crate::controls::button;
use crate::gfx::{Face, Painter, Rect, Rgb, mix};
use crate::glyph;
use crate::menu::{Item, MarkedItem, Menu};
use crate::theme::Palette as Colors;

/// The width of the overflow button, and of its reserved slot.
pub const TRAILING_MORE_W: f32 = 32.0;
/// The room between the button and the overflow slot.
pub const TRAILING_GAP: f32 = 8.0;
/// The room between a label and the pill after it.
const PILL_GAP: f32 = 8.0;
/// The pill's height, and the room at each side of its word.
const PILL_H: f32 = 18.0;
const PILL_PAD: f32 = 8.0;
/// The room kept for the label whatever else the row holds.
const LABEL_MIN: f32 = 40.0;

/// Where a control of a row with several controls is ([`Form::show_with_controls`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Slot {
    /// The pill after the label.
    Pill,
    /// The button.
    Button,
    /// The overflow button and its menu.
    More,
    /// The box of a text row that has a suffix ([`Form::show_with_suffix`]): the part of the
    /// row that takes typed text. It is the first stop of such a row.
    Field,
    /// The Show or Hide word inside the box of a secret text row that has one
    /// ([`FieldSuffix::show_secret`](super::FieldSuffix::show_secret)).
    ShowSecret,
    /// A footer's Cancel ([`RowControls::footer`]); its commit is [`Slot::Button`].
    Cancel,
}

/// What a trailing control did, as [`Form::take_control_press`] gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ControlPress {
    /// The row's id.
    pub id: u32,
    /// The control.
    pub slot: Slot,
    /// For the overflow menu, the index of the item chosen in the list given to
    /// [`RowControls::more`] or [`RowControls::more_items_full`]; `None` for a button or a
    /// pill, and for the overflow button when it was only pressed
    /// ([`RowControls::more_reported`]: the application opens its own menu).
    pub item: Option<usize>,
}

/// The controls of one row with several ([`Form::show_with_controls`]). A control that is not
/// given is not drawn and its slot stays empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowControls {
    pill: Option<String>,
    pill_pressable: bool,
    button: Option<String>,
    /// The labels of the overflow menu's items (of either kind); empty for none.
    more: Vec<String>,
    /// The full items, when [`RowControls::more_items_full`] gave them; ids are the indices.
    more_full: Option<Vec<MarkedItem<usize>>>,
    /// The overflow button only reports its press ([`RowControls::more_reported`]).
    more_reported: bool,
    dropdown_label: Option<String>,
    /// A form's footer ([`RowControls::footer`]): `button` is its primary commit, `cancel` its
    /// secondary Cancel, if any.
    footer: bool,
    cancel: Option<String>,
}

impl RowControls {
    /// No controls.
    pub fn new() -> RowControls {
        RowControls::default()
    }

    /// A pill after the label with `text`; empty takes it away.
    pub fn pill(mut self, text: impl Into<String>) -> RowControls {
        let text = text.into();
        self.pill = (!text.is_empty()).then_some(text);
        self
    }

    /// Whether the pill is a control (a Tab stop, a hit rectangle that acts) and not only a
    /// statement. Off by default.
    pub fn pill_pressable(mut self, on: bool) -> RowControls {
        self.pill_pressable = on;
        self
    }

    /// The row that ends an inline form (see the [module](self)): a secondary `cancel` and the
    /// primary `commit` side by side at the row's right, Cancel first; both Tab stops. It replaces
    /// any pill, button or overflow button. An empty `commit` gives no footer (no controls), and
    /// an empty `cancel` a lone primary commit.
    pub fn footer(cancel: impl Into<String>, commit: impl Into<String>) -> RowControls {
        let (cancel, commit) = (cancel.into(), commit.into());
        if commit.is_empty() {
            return RowControls::default();
        }
        RowControls {
            button: Some(commit),
            footer: true,
            cancel: Some(cancel).filter(|c| !c.is_empty()),
            ..RowControls::default()
        }
    }

    /// Whether this is a form's footer ([`footer`](Self::footer)).
    pub fn is_footer(&self) -> bool {
        self.footer
    }

    /// The footer's Cancel caption, if there is one.
    pub fn cancel_text(&self) -> Option<&str> {
        self.cancel.as_deref()
    }

    /// A button with `text`; empty takes it away.
    pub fn button(mut self, text: impl Into<String>) -> RowControls {
        let text = text.into();
        self.button = (!text.is_empty()).then_some(text);
        self
    }

    /// Draws the menu control as a labeled dropdown to the left of the secondary button.
    /// Set the menu items or ask the form to report its opening with [`Self::more_reported`].
    pub fn dropdown_label(mut self, text: impl Into<String>) -> Self {
        self.dropdown_label = Some(text.into());
        self
    }

    /// An overflow button whose menu holds `items`, in order; none takes the button away.
    pub fn more(mut self, items: &[&str]) -> RowControls {
        self.more = items.iter().map(|s| s.to_string()).collect();
        self.more_full = None;
        self.more_reported = false;
        self
    }

    /// An overflow button whose menu shows `items` as a [`Menu`] would: separators
    /// ([`Item::sep`]), checks and radio dots ([`Item::checked`], [`Item::radio`]), danger
    /// ([`Item::danger`]), disabled rows ([`Item::enabled`]), shortcuts, icons. Choosing one
    /// gives [`Outcome::Action`] and a [`ControlPress`] whose `item` is the index in `items`,
    /// whatever separators or disabled rows lie before it. A disabled item cannot be chosen,
    /// by pointer or by key; opening by key lights the first item that can be. The id each
    /// item was built with is ignored (the index is the id), so `Item::new((), "Remove")`
    /// will do. The menu closes after a choice, even for a row marked
    /// [`stays_open`](MarkedItem::stays_open). No items take the button away, as
    /// [`more`](Self::more) does; it replaces an earlier `more`, `more_items_full` or
    /// `more_reported`. [`more_items`](Self::more_items) then gives the items' labels.
    pub fn more_items_full<T>(
        mut self,
        items: impl IntoIterator<Item = MarkedItem<T>>,
    ) -> RowControls {
        let items: Vec<MarkedItem<usize>> = items
            .into_iter()
            .enumerate()
            .map(|(k, m)| m.with_id(k))
            .collect();
        self.more = items.iter().map(|m| m.label().to_string()).collect();
        // No items is no button, as for `more(&[])`: not a button with an empty menu.
        self.more_full = if items.is_empty() { None } else { Some(items) };
        self.more_reported = false;
        self
    }

    /// An overflow button that opens no menu: it is drawn and is a Tab stop as ever, but a
    /// click, Enter or Space gives [`Outcome::Action`] with the row's id and a [`ControlPress`]
    /// with `slot` [`Slot::More`] and `item` `None`, and the application opens a menu of its
    /// own under [`Form::slot_rect`]`(row, Slot::More)`. [`Form::open_more`] returns false for
    /// such a row. It replaces an earlier `more` or `more_items_full`, which in turn replace it.
    pub fn more_reported(mut self) -> RowControls {
        self.more = Vec::new();
        self.more_full = None;
        self.more_reported = true;
        self
    }

    /// Whether the row has an overflow button, of either kind.
    fn has_more(&self) -> bool {
        self.more_reported || !self.more.is_empty()
    }

    /// Whether the overflow button only reports its press ([`more_reported`](Self::more_reported)).
    pub fn is_more_reported(&self) -> bool {
        self.more_reported
    }

    /// The pill's word, if there is a pill.
    pub fn pill_text(&self) -> Option<&str> {
        self.pill.as_deref()
    }

    /// Whether the pill is a control.
    pub fn is_pill_pressable(&self) -> bool {
        self.pill_pressable
    }

    /// The button's word, if there is a button.
    pub fn button_text(&self) -> Option<&str> {
        self.button.as_deref()
    }

    /// The overflow menu's items; empty when there is no overflow button or it only reports
    /// its press. For [`more_items_full`](Self::more_items_full), the items' labels in order.
    pub fn more_items(&self) -> &[String] {
        &self.more
    }
}

/// Where the controls of a row are, an empty rectangle for one it lacks.
#[derive(Clone, Copy, Default)]
struct Slots {
    pill: Rect,
    button: Rect,
    more: Rect,
    /// A footer's Cancel.
    cancel: Rect,
}

impl Form {
    /// Draws the action row `id` with `controls` at its right instead of its own button (see
    /// the [module](self)); kept by id through [`set_rows`](Self::set_rows), and replaced by a
    /// second call for the same id (which closes that row's open overflow menu when the controls
    /// differ, since the menu is a copy of the old items). Empty `controls` take the mark away: the row is the plain
    /// action row again. Returns whether the form has such an action row now.
    pub fn show_with_controls(&mut self, id: u32, controls: RowControls) -> bool {
        let replaced = self.trailing.iter().find(|(k, _)| *k == id).map(|(_, c)| c)
            != Some(&controls)
            && (controls != RowControls::default() || self.trailing.iter().any(|(k, _)| *k == id));
        if replaced
            && let Some((i, _)) = &self.menu
            && self.rows.get(*i).and_then(Row::id) == Some(id)
        {
            // The open overflow menu is a copy of the old items: its highlight and its
            // indices would name items that are no longer there.
            self.menu = None;
        }
        self.trailing.retain(|(k, _)| *k != id);
        if controls != RowControls::default() {
            self.trailing.push((id, controls));
        }
        self.laid = false;
        self.rows
            .iter()
            .any(|r| matches!(r, Row::Action { id: k, .. } if *k == id))
    }

    /// The controls of action row `i`, when it was marked.
    pub(super) fn controls_of(&self, i: usize) -> Option<&RowControls> {
        match self.rows.get(i) {
            Some(Row::Action { id, .. }) => {
                self.trailing.iter().find(|(k, _)| k == id).map(|(_, c)| c)
            }
            _ => None,
        }
    }

    /// The widths a row of controls is laid out from, measured with `p`.
    pub(super) fn look_trailing(&self, p: &mut Painter, i: usize, label: &str) -> Look {
        let Some(c) = self.controls_of(i) else {
            return Look::None;
        };
        // A footer's two buttons take the pill's and the button's places: its Cancel
        // (secondary) and its commit (primary).
        let pill = if c.footer {
            c.cancel
                .as_deref()
                .map_or(0.0, |t| button::width(p, t, button::Kind::Secondary))
        } else {
            c.pill.as_deref().map_or(0.0, |t| {
                (p.measure(Face::Ui, 11.0, t) + 2.0 * PILL_PAD).ceil()
            })
        };
        let kind = if c.footer {
            button::Kind::Primary
        } else {
            button::Kind::Secondary
        };
        let button = c
            .button
            .as_deref()
            .map_or(0.0, |t| button::width(p, t, kind));
        // The label in the face it is drawn in ([`Style::label_face`](super::Style::label_face)).
        let (face, size) = self.label_font();
        Look::Trailing(p.measure(face, size, label).ceil(), pill, button)
    }

    /// Where row `i`'s label starts.
    fn trailing_label_x(&self, i: usize, row: Rect) -> f32 {
        if self.inline.is_some() {
            self.inline_label_x(i, row)
        } else {
            row.x + 12.0
        }
    }

    /// Where each control of row `i` is, as last laid out and scrolled.
    fn slots(&self, i: usize) -> Slots {
        let (Some(c), Some(Look::Trailing(label_w, pill_w, button_w))) =
            (self.controls_of(i), self.looks.get(i))
        else {
            return Slots::default();
        };
        if !self.geometry_ready() || !self.row_on_page(i) {
            return Slots::default();
        }
        let row = self.row_rect(i);
        let right = row.right() - 14.0;
        // The style's height on an inline page (K-set), else 28.
        let control_h = self.control_h();
        let y = (row.cy() - control_h / 2.0).round();
        if c.footer {
            return self.footer_slots(i, row, *pill_w, *button_w);
        }
        let more_x = (right - TRAILING_MORE_W).round();
        let mut more = if !c.has_more() {
            Rect::default()
        } else {
            Rect::new(more_x, y, TRAILING_MORE_W, control_h)
        };
        // The overflow slot is held whether or not it is filled: the button stays where it was.
        let mut button = if c.button.is_none() {
            Rect::default()
        } else {
            Rect::new(
                (more_x - TRAILING_GAP - button_w).round(),
                y,
                button_w.round(),
                control_h,
            )
        };
        if c.dropdown_label.is_some() {
            if button.w > 0.0 {
                button.x = right - button.w;
            }
            let edge = if button.w > 0.0 {
                button.x - TRAILING_GAP
            } else {
                right
            };
            let room = (edge - self.trailing_label_x(i, row) - LABEL_MIN - 12.0).max(0.0);
            if c.has_more() {
                let width = room.min(200.0);
                more = Rect::new(edge - width, y, width, control_h);
            }
        }
        let lead = [button, more]
            .iter()
            .filter(|r| r.w > 0.0)
            .map(|r| r.x)
            .fold(right, f32::min);
        let label_x = self.trailing_label_x(i, row);
        let room = lead - label_x - 12.0;
        let pill = if c.pill.is_some() && room >= LABEL_MIN + PILL_GAP + pill_w {
            let shown = label_w.min(room - pill_w - PILL_GAP);
            let cy = row.cy() - if self.help_of(i).is_empty() { 0.0 } else { 7.5 };
            Rect::new(
                label_x + shown + PILL_GAP,
                cy - PILL_H / 2.0,
                *pill_w,
                PILL_H,
            )
        } else {
            Rect::default()
        };
        Slots {
            pill,
            button,
            more,
            cancel: Rect::default(),
        }
    }

    /// A footer's places in `row`: Cancel (`cancel_w` wide, none when 0) then the commit
    /// (`commit_w`) at the right; stacked when they do not fit beside each other and the row
    /// holds two; else on one line from the left padding, the commit cut to what is left.
    fn footer_slots(&self, i: usize, row: Rect, cancel_w: f32, commit_w: f32) -> Slots {
        let right = row.right() - 14.0;
        let left = self.trailing_label_x(i, row).min(right);
        let control_h = self.control_h();
        let (commit_w, cancel_w) = (commit_w.round(), cancel_w.round());
        let gap = if cancel_w > 0.0 { TRAILING_GAP } else { 0.0 };
        let y = (row.cy() - control_h / 2.0).round();
        if left + cancel_w + gap + commit_w <= right {
            let button = Rect::new(right - commit_w, y, commit_w, control_h);
            let cancel = if cancel_w > 0.0 {
                Rect::new(button.x - gap - cancel_w, y, cancel_w, control_h)
            } else {
                Rect::default()
            };
            return Slots {
                button,
                cancel,
                ..Slots::default()
            };
        }
        let stack_gap = 6.0;
        if cancel_w > 0.0
            && row.h >= 2.0 * control_h + stack_gap + 8.0
            && left + commit_w.max(cancel_w) <= right
        {
            let top = (row.cy() - control_h - stack_gap / 2.0).round();
            let button = Rect::new(right - commit_w, top, commit_w, control_h);
            let cancel = Rect::new(
                right - cancel_w,
                top + control_h + stack_gap,
                cancel_w,
                control_h,
            );
            return Slots {
                button,
                cancel,
                ..Slots::default()
            };
        }
        let room = (right - left).max(0.0);
        let cancel_w = cancel_w.min(room);
        let cancel = if cancel_w > 0.0 {
            Rect::new(left, y, cancel_w, control_h)
        } else {
            Rect::default()
        };
        let start = if cancel_w > 0.0 {
            cancel.right() + gap
        } else {
            left
        };
        let button = Rect::new(start, y, (right - start).max(0.0), control_h);
        Slots {
            button,
            cancel,
            ..Slots::default()
        }
    }

    /// Whether footer row `id`'s two buttons are side by side or stacked whole (true), or cut
    /// to one line (false: the application may give a shorter caption). True for a row that is
    /// not a footer, or not laid out yet.
    pub fn footer_fits(&self, id: u32) -> bool {
        let Some(i) = self.rows.iter().position(|r| r.id() == Some(id)) else {
            return true;
        };
        let (Some(c), Some(Look::Trailing(_, cancel_w, commit_w))) =
            (self.controls_of(i), self.looks.get(i))
        else {
            return true;
        };
        if !c.footer || !self.geometry_ready() || !self.row_on_page(i) {
            return true;
        }
        let s = self.slots(i);
        s.button.w + 0.5 >= commit_w.round()
            && (c.cancel.is_none() || s.cancel.w + 0.5 >= cancel_w.round())
    }

    /// Whether row `i` has trailing controls with a button or an overflow button (not only a
    /// pill).
    pub(super) fn has_trailing_buttons(&self, i: usize) -> bool {
        self.controls_of(i)
            .is_some_and(|c| c.button.is_some() || c.has_more())
    }

    /// The room a visible pill takes from the label, with the gap before it.
    pub(super) fn pill_room(&self, i: usize) -> f32 {
        let s = self.slots(i);
        if s.pill.w > 0.0 {
            s.pill.w + PILL_GAP
        } else {
            0.0
        }
    }

    /// The control rectangle of row `i`: from the leftmost of the button and the overflow
    /// button to the row's padding, empty at the right edge when there are neither.
    pub(super) fn trailing_control(&self, i: usize, row: Rect) -> Rect {
        let s = self.slots(i);
        let right = row.right() - 14.0;
        let left = [s.button, s.more, s.cancel]
            .iter()
            .filter(|r| r.w > 0.0)
            .map(|r| r.x)
            .fold(right, f32::min);
        let control_h = self.control_h();
        Rect::new(
            left,
            (row.cy() - control_h / 2.0).round(),
            right - left,
            control_h,
        )
    }

    /// Where control `slot` of row `i` is as last laid out, scrolling included: its hit
    /// rectangle. Empty for a control the row lacks (an empty slot), a pill that did not fit,
    /// a row that is not marked ([`show_with_controls`](Self::show_with_controls)), or a form
    /// not laid out yet.
    pub fn slot_rect(&self, i: usize, slot: Slot) -> Rect {
        if matches!(self.rows.get(i), Some(Row::Text { .. })) {
            return self.suffix_rect(i, slot);
        }
        let s = self.slots(i);
        match slot {
            Slot::Pill => s.pill,
            Slot::Button => s.button,
            Slot::More => s.more,
            Slot::Cancel => s.cancel,
            Slot::Field | Slot::ShowSecret => Rect::default(),
        }
    }

    /// The control under `(x, y)` in row `i`, else the row.
    pub(super) fn control_target(&self, i: usize, x: f32, y: f32) -> Target {
        let s = self.slots(i);
        let pressable = self.controls_of(i).is_some_and(|c| c.pill_pressable);
        [
            (Slot::More, s.more),
            (Slot::Button, s.button),
            (Slot::Cancel, s.cancel),
            (Slot::Pill, if pressable { s.pill } else { Rect::default() }),
        ]
        .into_iter()
        .find(|(_, r)| r.w > 0.0 && r.contains(x, y))
        .map_or(Target::Row(i), |(slot, _)| Target::Control(i, slot))
    }

    /// The controls of row `i` the keyboard stops on, left to right.
    pub(super) fn focusable_slots(&self, i: usize) -> Vec<Slot> {
        if matches!(self.rows.get(i), Some(Row::Text { .. })) {
            return self.suffix_slots(i);
        }
        let Some(c) = self.controls_of(i) else {
            return Vec::new();
        };
        let s = self.slots(i);
        let ready = self.geometry_ready();
        let mut v = Vec::new();
        if c.footer {
            // Cancel, then the commit: in the order they are drawn
            if c.cancel.is_some() {
                v.push(Slot::Cancel);
            }
            v.push(Slot::Button);
            return v;
        }
        // A pill that did not fit is not there to stop on (before a layout, assume it fits).
        if c.pill.is_some() && c.pill_pressable && (!ready || s.pill.w > 0.0) {
            v.push(Slot::Pill);
        }
        if c.has_more() && c.dropdown_label.is_some() {
            v.push(Slot::More);
        }
        if c.button.is_some() {
            v.push(Slot::Button);
        }
        if c.has_more() && c.dropdown_label.is_none() {
            v.push(Slot::More);
        }
        v
    }

    /// Whether row `i` is a Tab stop: every row but one with controls and none to stop on.
    pub(super) fn has_stop(&self, i: usize) -> bool {
        self.controls_of(i).is_none() || !self.focusable_slots(i).is_empty()
    }

    /// The control the keyboard is on in row `i`: the one it went to, else the first.
    pub(super) fn slot_at_focus(&self, i: usize) -> Option<Slot> {
        let list = self.focusable_slots(i);
        self.slot_focus
            .filter(|(row, _)| *row == i)
            .map(|(_, s)| s)
            .filter(|s| list.contains(s))
            .or_else(|| list.first().copied())
    }

    /// The row and control the keyboard is on, when it is on a row with several controls or a
    /// text row with a suffix ([`Slot::Field`] while it is in the box).
    pub fn focus_slot(&self) -> Option<(u32, Slot)> {
        let f = self.focus?;
        let id = self.rows.get(f)?.id()?;
        self.slot_at_focus(f).map(|s| (id, s))
    }

    /// Moves the keyboard to the next (or previous) control inside row `f`. False when it
    /// is at that end, or the row is not one with controls: the Tab leaves the row.
    pub(super) fn step_slot(&mut self, f: usize, forward: bool) -> bool {
        let list = self.focusable_slots(f);
        if list.is_empty() {
            return false;
        }
        let Some(at) = self
            .slot_at_focus(f)
            .and_then(|s| list.iter().position(|k| *k == s))
        else {
            return false;
        };
        let to = if forward {
            at + 1
        } else {
            match at.checked_sub(1) {
                Some(to) => to,
                None => return false,
            }
        };
        match list.get(to) {
            Some(&slot) => {
                self.slot_focus = Some((f, slot));
                true
            }
            None => false,
        }
    }

    /// Control `slot` of row `i` acts: the button and a pressable pill report an action, the
    /// overflow button opens its menu (`keyboard`: with its first item lit).
    pub(super) fn activate_slot(&mut self, i: usize, slot: Slot, keyboard: bool) -> Outcome {
        let Some(id) = self.rows.get(i).and_then(Row::id) else {
            return Outcome::None;
        };
        if !self.focusable_slots(i).contains(&slot) {
            return Outcome::None;
        }
        match slot {
            Slot::More => {
                // Before layout the button has no place to hang the menu from.
                if self.slots(i).more.w <= 0.0 {
                    return Outcome::None;
                }
                if self.controls_of(i).is_some_and(|c| c.more_reported) {
                    self.control_press = Some(ControlPress {
                        id,
                        slot,
                        item: None,
                    });
                    return Outcome::Action(id);
                }
                self.open_more_menu(i, keyboard);
                Outcome::Redraw
            }
            Slot::Field => Outcome::None,
            Slot::ShowSecret => self.toggle_reveal(i),
            Slot::Button | Slot::Pill | Slot::Cancel => {
                self.control_press = Some(ControlPress {
                    id,
                    slot,
                    item: None,
                });
                Outcome::Action(id)
            }
        }
    }

    /// Opens the overflow menu of row `i` under its button.
    fn open_more_menu(&mut self, i: usize, keyboard: bool) {
        let Some(c) = self.controls_of(i) else {
            return;
        };
        if c.more_reported || self.is_inert(i) {
            return;
        }
        let m = self.slots(i).more;
        let mut menu = match &c.more_full {
            Some(full) => {
                let mut menu =
                    Menu::new_marked(full.iter().cloned(), m.right(), m.bottom() + 4.0, true);
                if keyboard {
                    // The first row that can be chosen, not a disabled one.
                    menu.step(true);
                }
                menu
            }
            None => {
                let items: Vec<Item<usize>> = c
                    .more
                    .iter()
                    .enumerate()
                    .map(|(k, t)| Item::new(k, t.clone()))
                    .collect();
                let mut menu = Menu::new(items, m.right(), m.bottom() + 4.0, true);
                if keyboard && !c.more.is_empty() {
                    menu.hover = Some(0);
                }
                menu
            }
        };
        self.menu_bar
            .adopt(self.menu.as_ref().map(|(_, old)| old), &mut menu);
        self.menu = Some((i, menu));
        self.slot_focus = Some((i, Slot::More));
        if matches!(self.drag, super::Drag::Slider(..) | super::Drag::Number(_)) {
            self.drag = super::Drag::None;
        }
    }

    /// Opens the overflow menu of the row `id`, as a press on its button does (for an
    /// application's own commands or tests), and puts the keyboard on it. Returns false when
    /// the form is not laid out, the row has no overflow button, or its button only reports
    /// its press ([`RowControls::more_reported`]: there is no menu to open), or the row is
    /// disabled or a note ([`Form::set_disabled`]): no menu opens on a row that is not a control.
    pub fn open_more(&mut self, id: u32) -> bool {
        let Some(i) = self.rows.iter().position(|r| r.id() == Some(id)) else {
            return false;
        };
        if !self.focusable_slots(i).contains(&Slot::More)
            || self.slots(i).more.w <= 0.0
            || self.controls_of(i).is_some_and(|c| c.more_reported)
            || self.is_inert(i)
        {
            return false;
        }
        self.focus = Some(i);
        self.open_more_menu(i, false);
        true
    }

    /// Changes a reported dropdown's displayed label. Its width is independent of its
    /// label, so the current placement and any open menu remain usable.
    pub fn set_reported_dropdown_label(&mut self, id: u32, label: &str) -> bool {
        let Some((_, controls)) = self
            .trailing
            .iter_mut()
            .find(|(key, controls)| *key == id && controls.more_reported)
        else {
            return false;
        };
        let Some(text) = &mut controls.dropdown_label else {
            return false;
        };
        if text == label {
            return false;
        }
        label.clone_into(text);
        true
    }

    /// Opens a reported menu with the given items at its own button. Use this after a
    /// [`RowControls::more_reported`] action to populate items at the moment of opening.
    /// The items' ids come back in [`ControlPress::item`]. Returns false for an inactive row
    /// or an empty menu.
    pub fn open_reported_menu(
        &mut self,
        id: u32,
        items: Vec<Item<usize>>,
        selected: Option<usize>,
    ) -> bool {
        let Some(i) = self.rows.iter().position(|r| r.id() == Some(id)) else {
            return false;
        };
        let anchor = self.slots(i).more;
        if anchor.w <= 0.0
            || self.is_inert(i)
            || items.is_empty()
            || !self.controls_of(i).is_some_and(|c| c.more_reported)
        {
            return false;
        }
        let mut menu = Menu::new(items, anchor.x, anchor.bottom() + 4.0, false)
            .around(anchor)
            .min_width(anchor.w);
        if let Some(index) = selected {
            menu.highlight(index);
        } else {
            menu.step(true);
        }
        self.focus = Some(i);
        self.slot_focus = Some((i, Slot::More));
        self.menu_bar
            .adopt(self.menu.as_ref().map(|(_, old)| old), &mut menu);
        self.menu = Some((i, menu));
        self.menu_pressed = None;
        true
    }

    /// What the last control that acted was, once: `None` if nothing has since the last call.
    /// Taken after an [`Outcome::Action`] for a row marked with
    /// [`show_with_controls`](Self::show_with_controls), or for the button of a text row marked
    /// with [`show_with_suffix`](Self::show_with_suffix) (slot [`Slot::Button`]).
    pub fn take_control_press(&mut self) -> Option<ControlPress> {
        self.control_press.take()
    }

    /// An item of the open menu was chosen: for a row of controls, the press of its overflow
    /// item; for a choice row, its new value.
    pub(super) fn menu_chosen(&mut self, i: usize, k: usize) -> Outcome {
        if self.is_combo(i) {
            return self.combo_chosen(i, k);
        }
        match (self.controls_of(i), self.rows.get(i).and_then(Row::id)) {
            (Some(_), Some(id)) => {
                self.control_press = Some(ControlPress {
                    id,
                    slot: Slot::More,
                    item: Some(k),
                });
                Outcome::Action(id)
            }
            _ => self.pick(i, k).or_redraw(),
        }
    }

    /// Draws row `i`'s controls; `bg` is what the row stands on, and `ring_on` shows the
    /// keyboard's ring.
    pub(super) fn draw_trailing(
        &self,
        p: &mut Painter,
        pal: &Colors,
        i: usize,
        bg: Rgb,
        ring_on: bool,
    ) {
        let Some(c) = self.controls_of(i) else {
            return;
        };
        let s = self.slots(i);
        let hot = |slot| self.hover == Some(Target::Control(i, slot));
        let held = |slot| hot(slot) && self.pressed == Some(Target::Control(i, slot));
        let on = if ring_on { self.slot_at_focus(i) } else { None };
        if let Some(text) = c.cancel.as_deref().filter(|_| s.cancel.w > 0.0) {
            let look = button::Look {
                hovered: hot(Slot::Cancel),
                pressed: held(Slot::Cancel),
                focused: on == Some(Slot::Cancel),
                ..button::Look::default()
            };
            button::draw(p, pal, s.cancel, text, button::Kind::Secondary, look);
        }
        if let Some(text) = c.button.as_deref().filter(|_| s.button.w > 0.0) {
            let look = button::Look {
                hovered: hot(Slot::Button),
                pressed: held(Slot::Button),
                focused: on == Some(Slot::Button),
                ..button::Look::default()
            };
            let kind = if c.footer {
                button::Kind::Primary
            } else {
                button::Kind::Secondary
            };
            button::draw(p, pal, s.button, text, kind, look);
        }
        if s.more.w > 0.0 {
            let open = matches!(&self.menu, Some((k, _)) if *k == i);
            let look = button::Look {
                hovered: hot(Slot::More),
                pressed: held(Slot::More),
                open,
                focused: on == Some(Slot::More),
                ..button::Look::default()
            };
            if let Some(label) = &c.dropdown_label {
                button::draw(p, pal, s.more, "", button::Kind::Secondary, look);
                p.text(
                    Face::Ui,
                    13.0,
                    s.more.x + 10.0,
                    s.more.cy(),
                    label,
                    pal.text,
                    s.more.w - 32.0,
                );
                p.icon(
                    glyph::DOWN,
                    12.0,
                    s.more.right() - 13.0,
                    s.more.cy(),
                    pal.muted,
                );
            } else {
                button::draw(p, pal, s.more, "", button::Kind::Subtle, look);
                p.icon(glyph::MORE, 16.0, s.more.cx(), s.more.cy(), pal.text);
            }
        }
        if let Some(text) = c.pill.as_deref().filter(|_| s.pill.w > 0.0) {
            let pressable = c.pill_pressable;
            if on == Some(Slot::Pill) {
                p.rbox(s.pill.inset(-3.0), PILL_H / 2.0 + 3.0, pal.accent);
                p.rbox(s.pill.inset(-1.5), PILL_H / 2.0 + 1.5, bg);
            }
            let fill = if pressable && hot(Slot::Pill) {
                mix(bg, pal.text, 0.06)
            } else {
                bg
            };
            p.frame(s.pill, PILL_H / 2.0, fill, pal.line);
            p.text(
                Face::Ui,
                11.0,
                s.pill.x + PILL_PAD,
                s.pill.cy(),
                text,
                pal.muted,
                s.pill.w - 2.0 * PILL_PAD + 2.0,
            );
        }
    }
}

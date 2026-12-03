//! The date picker's time list: an opt-in way to choose the time from a list of times, in a field
//! drawn like a [`dropdown`](crate::dropdown) field, and to add a time to a date-only picker and
//! take it away again.
//!
//! # Who owns what
//!
//! [`TimeList`] holds the settings the caller chooses: the step between rows (15 minutes), a
//! 24-hour or a 12-hour clock, the words "AM" and "PM", the text of an "Add a time" link and of a
//! "No time" row, and the time that "Add a time" puts in. [`DatePicker::with_time_list`] turns it
//! on; a picker that is not given one draws, lays out and answers exactly as it did before. The
//! caller still owns the events, the focus and the words, and it still owns the clock: it tells
//! the picker the time of day with [`DatePicker::set_now`] and the picker never reads one.
//!
//! # What the picker does with it
//!
//! - The time field is a dropdown-style field showing the whole time ("09:30", or "9:30 AM" on a
//!   12-hour clock), [`TIME_LIST_W`] wide, beside the date field. A press on it opens a list of
//!   the times of the day, one row every [`TimeList::step`] minutes from midnight, in a
//!   [`Menu`](crate::menu::Menu) placed as a drop-down's list is placed (under the field, above
//!   where there is no room, scrolling where it is taller than the room). The list opens
//!   scrolled to the current time and highlights it: the row of the time itself, ticked, or,
//!   when the time is not on a row, the first row after it. A time after the last row is
//!   highlighted at the first row, midnight.
//! - A press on a row sets the time and closes the list ([`Outcome::Changed`], or
//!   [`Outcome::Closed`] when the time was that row's already). A press on the field closes the
//!   list; a press elsewhere closes it and may go on ([`Outcome::ClosedOutside`]).
//! - With the list open the keys are the list's: Up and Down move the highlight and stop at the
//!   first and last row, Page Up and Page Down move it eight rows, Home and End go to the ends,
//!   Enter and Space choose the highlighted row, Escape closes with nothing changed, and Tab
//!   closes and is [`Outcome::Unused`], so the caller moves the focus.
//! - With the list closed the field takes keys as it always did ([`DatePicker::time_key`]): Left
//!   and Right choose the hours or the minutes, Up and Down step the part round the clock, and
//!   digits type it. The hours are the 24-hour clock's even when the field shows a 12-hour one.
//!   [`DatePicker::time_key_in`] adds Enter, Space and Alt+Down, which open the list.
//!
//! # Adding and removing a time
//!
//! With [`TimeList::with_add_link`] a picker that has no time shows the link's text, in the
//! accent colour and underlined, where the time field would be. A press on it, or Enter, Space or
//! Alt+Down from [`DatePicker::time_key_in`], gives the picker a time and opens the list on it.
//! The time is [`TimeList::with_add_default`] when the caller gave one and otherwise the first row
//! after the time of day [`DatePicker::set_now`] was given (a quarter of an hour after 09:30 is
//! 09:45; an exact quarter is not "after" itself). The call answers [`Outcome::Changed`], because
//! the time changed; read [`DatePicker::is_open`] to see the list. Escape then closes the list and
//! keeps the time. The link is a Tab stop of the caller's focus whenever [`DatePicker::parts`]
//! gives a second rectangle.
//!
//! Removing the time is a first row, "No time", in the list ([`TimeList::with_no_time_row`]),
//! and not a clear button in the field. The date field already has its clear button, and the
//! time field is a dropdown-style field with its arrow at the right, where a second button
//! would have to go: it would take room from a field 104 px wide and need its own hit, press,
//! hold and focus state. A row costs none of that, is reached by the keys (Up from the first
//! time, or Home) as well as the pointer, and is the pattern a drop-down already has for "none".
//! Picking it takes the time away ([`Outcome::Changed`], and [`DatePicker::time`] is `None`);
//! then the link, if the caller gave one, is back. Without a link there would be no way to
//! bring the time back, so give both or neither.
//!
//! # Drawing
//!
//! [`draw`](super::draw) draws the field or the link in place of the plain time field, and
//! [`draw_time_list`] draws the open list over everything, last, as the dropdown's
//! `draw_dropdown_menu` does. The list is placed when it is drawn, so a press can find its rows
//! after one frame has been drawn, as with a drop-down.
//!
//! Deliberately not here: a list that follows its field when the window is resized or the page
//! scrolls (the list is placed where the field was when it opened; close it and open it again,
//! as with the calendar), the list's enter animation, typing a time with a 12-hour clock's own
//! hour numbers, seconds, steps that do not divide the day into whole rows from midnight, and
//! the clock: [`DatePicker::set_now`] is how the time of day comes in.

use super::{DatePicker, Look, Outcome, TEXT, Time};
use crate::controls::field;
use crate::dropdown::{self, MENU_GAP};
use crate::focus::draw_ring;
use crate::gfx::{Face, Painter, Rect};
use crate::keys::{KeyName, Mods};
use crate::menu::{Around, Item, Menu};
use crate::theme::Palette;

/// The width of the time field, and of the "Add a time" link's place, when the picker has a
/// [`TimeList`]: wide enough for "12:45 PM" and its arrow.
pub const TIME_LIST_W: f32 = 104.0;
/// The least width [`DatePicker::with_time_cell_width`] gives the time list's cell, 72 px: the
/// width at which a 24-hour time ("09:30") still shows whole.
pub const TIME_LIST_MIN_W: f32 = 72.0;
/// The step between rows when none is given, in minutes.
pub const DEFAULT_STEP: u16 = 15;
/// The longest step, in minutes: half a day, two rows.
pub const MAX_STEP: u16 = 720;
/// The id of the "No time" row; the others are the row's number among the times.
const NO_TIME: usize = usize::MAX;
/// How many rows Page Up and Page Down move.
const PAGE: usize = 8;

/// The settings of a picker's time list. See the module's documentation. Every setting has a
/// default, and a builder method changes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeList {
    step: u16,
    twelve_hour: bool,
    am: String,
    pm: String,
    no_time: Option<String>,
    add: Option<String>,
    add_default: Option<Time>,
}

impl Default for TimeList {
    /// [`TimeList::new`].
    fn default() -> TimeList {
        TimeList::new()
    }
}

impl TimeList {
    /// A time list with a row every 15 minutes, a 24-hour clock, "AM" and "PM" for a 12-hour
    /// one, no "No time" row and no "Add a time" link.
    pub fn new() -> TimeList {
        TimeList {
            step: DEFAULT_STEP,
            twelve_hour: false,
            am: "AM".into(),
            pm: "PM".into(),
            no_time: None,
            add: None,
            add_default: None,
        }
    }

    /// A row every `minutes` minutes from midnight. Zero is taken as the default, 15, and a step
    /// over [`MAX_STEP`] as [`MAX_STEP`]. A step that does not divide a day leaves a shorter
    /// last gap (a 7 minute step ends at 23:55).
    pub fn with_step(mut self, minutes: u16) -> TimeList {
        self.step = match minutes {
            0 => DEFAULT_STEP,
            m => m.min(MAX_STEP),
        };
        self
    }

    /// A 12-hour clock ("9:30 AM") when `on`, the 24-hour clock ("09:30") when not, which is
    /// the default.
    pub fn with_twelve_hour(mut self, on: bool) -> TimeList {
        self.twelve_hour = on;
        self
    }

    /// The words after the time of a 12-hour clock, before noon and from noon on, for a
    /// translation.
    pub fn with_suffixes(mut self, am: impl Into<String>, pm: impl Into<String>) -> TimeList {
        self.am = am.into();
        self.pm = pm.into();
        self
    }

    /// A first row with this text ("No time") that takes the time away. An empty text is a row
    /// with no words, so give it some.
    pub fn with_no_time_row(mut self, label: impl Into<String>) -> TimeList {
        self.no_time = Some(label.into());
        self
    }

    /// The text of the link ("Add a time") a picker with no time shows where the time field
    /// would be. About 100 px fit; a longer text is shortened with an ellipsis.
    pub fn with_add_link(mut self, text: impl Into<String>) -> TimeList {
        self.add = Some(text.into());
        self
    }

    /// The time the link puts in, in place of the first row after the time of day.
    pub fn with_add_default(mut self, time: Time) -> TimeList {
        self.add_default = Some(time);
        self
    }

    /// The minutes between rows.
    pub fn step(&self) -> u16 {
        self.step
    }

    /// Whether the clock is a 12-hour one.
    pub fn twelve_hour(&self) -> bool {
        self.twelve_hour
    }

    /// The text of the "No time" row, when there is one.
    pub fn no_time_label(&self) -> Option<&str> {
        self.no_time.as_deref()
    }

    /// The text of the "Add a time" link, when there is one.
    pub fn add_label(&self) -> Option<&str> {
        self.add.as_deref()
    }

    /// The time the link puts in, when the caller gave one.
    pub fn add_default(&self) -> Option<Time> {
        self.add_default
    }

    /// How many rows of times the list has: one every step from midnight.
    pub fn rows(&self) -> usize {
        usize::from(1440u16.div_ceil(self.step.max(1)))
    }

    /// The time of row `k` of the times (the "No time" row is not counted); `None` past the
    /// last.
    pub fn time_of(&self, k: usize) -> Option<Time> {
        if k >= self.rows() {
            return None;
        }
        let m = k * usize::from(self.step.max(1));
        Time::new((m / 60) as u8, (m % 60) as u8)
    }

    /// The number of the first row at or after `time`; the first row (midnight) when `time` is
    /// after the last.
    pub fn row_at_or_after(&self, time: Time) -> usize {
        let step = usize::from(self.step.max(1));
        let m = usize::from(time.hour()) * 60 + usize::from(time.minute());
        let k = m.div_ceil(step);
        if k < self.rows() { k } else { 0 }
    }

    /// The time of the first row after `time`, which is never `time` itself; midnight when
    /// `time` is at or after the last row.
    pub fn next_after(&self, time: Time) -> Time {
        let step = usize::from(self.step.max(1));
        let m = usize::from(time.hour()) * 60 + usize::from(time.minute());
        let k = m / step + 1;
        self.time_of(if k < self.rows() { k } else { 0 })
            .unwrap_or_default()
    }

    /// The text of `time` as the field and the rows show it: "09:30" on a 24-hour clock, "9:30
    /// AM" on a 12-hour one (noon is "12:00" with the second word, midnight "12:00" with the
    /// first).
    pub fn format(&self, time: Time) -> String {
        if !self.twelve_hour {
            return format!("{:02}:{:02}", time.hour(), time.minute());
        }
        let h = match time.hour() % 12 {
            0 => 12,
            h => h,
        };
        let word = if time.hour() < 12 { &self.am } else { &self.pm };
        format!("{h}:{:02} {word}", time.minute())
    }
}

impl DatePicker {
    /// The picker with a time list: the time field is a dropdown-style field that opens a list
    /// of times, and, if `list` has a link, a picker with no time shows it. See the module's
    /// documentation. A picker not given one is as it was. Giving a picker a list while its
    /// time list is open closes the open one.
    pub fn with_time_list(mut self, list: TimeList) -> DatePicker {
        // An open list's rows were built from the old settings, so a row shown and the time it
        // commits could disagree: the list closes, and opens again from the new settings.
        self.list = None;
        self.times = Some(list);
        self
    }

    /// The picker with the time list's cell `w` logical px wide instead of [`TIME_LIST_W`] (104):
    /// for a row too narrow for a full date beside the default cell. The width is the cell of a
    /// picker with a time and the place of the "Add a time" link alike, and the open list is
    /// at least as wide. It has no effect on a picker with no time list.
    ///
    /// Legibility: `w` is raised to [`TIME_LIST_MIN_W`] (72), where a 24-hour time still shows
    /// whole; a NaN or infinite `w` is ignored. A cell narrower than [`TIME_LIST_W`] draws the
    /// time with a tighter left margin (8 px, not 11) so a 24-hour time fits at 76. Text that
    /// still does not fit, such as "12:30 PM" on a 12-hour clock, is cut at the room the cell has
    /// (the painter cuts it short with an ellipsis); give a 12-hour clock at least 96. A wider cell is drawn as the
    /// default is. Never calling this leaves layout and drawing exactly as they were.
    pub fn with_time_cell_width(mut self, w: f32) -> DatePicker {
        if w.is_finite() {
            self.time_cell_w = Some(w.max(TIME_LIST_MIN_W));
        }
        self
    }

    /// The width the caller set for the time list's cell, after the least was applied; `None`
    /// when it did not, and the cell is [`TIME_LIST_W`].
    pub fn time_cell_width(&self) -> Option<f32> {
        self.time_cell_w
    }

    /// The time list's settings, when the picker has them.
    pub fn time_list(&self) -> Option<&TimeList> {
        self.times.as_ref()
    }

    /// Tells the picker the time of day, for the link's first row after it. The picker keeps
    /// it until the next call; it starts as midnight.
    pub fn set_now(&mut self, now: Time) {
        self.now = now;
    }

    /// The time of day the picker was last told.
    pub fn now(&self) -> Time {
        self.now
    }

    /// Whether the time list is open. [`is_open`](Self::is_open) is true then too.
    pub fn time_list_open(&self) -> bool {
        self.list.is_some()
    }

    /// The open time list, for its rectangle ([`Menu::rect`], set when it is first drawn), its
    /// highlight and the caller's pointer routing; `None` while closed.
    pub fn time_menu(&self) -> Option<&Menu<usize>> {
        self.list.as_ref()
    }

    /// Opens the time list under the time field of `r`, the picker's whole rectangle; it is
    /// placed in the window when [`draw_time_list`] draws it. Any open calendar closes. The list is scrolled to
    /// the picker's time and highlights it; with no time, to the first row after
    /// [`now`](Self::now). Returns false, and opens nothing, when the picker has no time list
    /// or no time field to open it under, or `r` is not a rectangle that can be drawn.
    pub fn open_time_list(&mut self, r: Rect) -> bool {
        let (Some(cfg), (_, Some(cell))) = (self.times.as_ref(), self.parts(r)) else {
            return false;
        };
        if !sane(cell) {
            return false;
        }
        let at = self.time.unwrap_or(self.now);
        let target = match self.time {
            Some(_) => cfg.row_at_or_after(at),
            None => cfg.row_at_or_after(cfg.next_after(at)),
        };
        let exact = self.time.is_some_and(|t| cfg.time_of(target) == Some(t));
        let lead = usize::from(cfg.no_time.is_some());
        let mut items: Vec<Item<usize>> = Vec::with_capacity(cfg.rows() + lead);
        if let Some(label) = &cfg.no_time {
            items.push(Item::new(NO_TIME, label.clone()));
        }
        for k in 0..cfg.rows() {
            let time = cfg.time_of(k).unwrap_or_default();
            let mut item = Item::new(k, cfg.format(time)).checked(exact && k == target);
            if k == 0 && lead == 1 {
                item = item.sep();
            }
            items.push(item);
        }
        let anchor = Rect::new(cell.x, cell.y - MENU_GAP, cell.w, cell.h + 2.0 * MENU_GAP);
        let mut menu = Menu::new(items, cell.x, cell.bottom(), false).min_width(cell.w);
        menu.set_around(Around::Clear(anchor));
        menu.highlight(target + lead);
        self.popup = None;
        self.typed = None;
        self.field.cancel_press();
        self.list = Some(menu);
        true
    }

    /// The pointer moved to `(x, y)`: the open list's highlight follows it. Returns true when
    /// the highlight changed; false for a closed list and for a point that is not finite.
    pub fn time_list_pointer(&mut self, x: f32, y: f32) -> bool {
        match &mut self.list {
            Some(menu) if x.is_finite() && y.is_finite() => menu.pointer(x, y),
            _ => false,
        }
    }

    /// The wheel turned by `dy` logical px over `(x, y)` (positive towards the end): an open list
    /// under the pointer scrolls. Returns true if it moved.
    pub fn time_list_wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        match &mut self.list {
            Some(menu)
                if dy.is_finite() && x.is_finite() && y.is_finite() && menu.contains(x, y) =>
            {
                menu.scroll_by(dy)
            }
            _ => false,
        }
    }

    /// [`time_key`](Self::time_key) with the keys that open the list: while the time field has
    /// the keyboard and the list is closed, Enter and Space (and Alt+Down) open it under `r` ([`Outcome::Opened`]), or, on the link of a picker with no time, add a time and
    /// open the list on it ([`Outcome::Changed`]). Everything else is `time_key`'s, which also
    /// takes the keys while the list is open. A picker with no time list is `time_key` itself.
    pub fn time_key_in(&mut self, key: &KeyName, mods: Mods, r: Rect) -> Outcome {
        if self.times.is_some() && self.list.is_none() && !mods.ctrl && !mods.control {
            let opens = match key {
                KeyName::Enter | KeyName::Space => !mods.alt,
                KeyName::Down => mods.alt,
                _ => false,
            };
            if opens {
                return self.open_or_add(r);
            }
        }
        self.time_key(key, mods)
    }

    /// Opens the list on the time, or, with no time, adds one and opens it.
    pub(super) fn open_or_add(&mut self, r: Rect) -> Outcome {
        if self.time.is_some() {
            return if self.open_time_list(r) {
                Outcome::Opened
            } else {
                Outcome::Unused
            };
        }
        let Some(cfg) = self.times.as_ref().filter(|c| c.add.is_some()) else {
            return Outcome::Unused;
        };
        let added = cfg.add_default.unwrap_or_else(|| cfg.next_after(self.now));
        let typed = self.typed.take();
        self.time = Some(added);
        if !self.open_time_list(r) {
            // No list can open under `r` (no room, or no time field): the time stays unset.
            self.time = None;
            self.typed = typed;
            return Outcome::Unused;
        }
        Outcome::Changed
    }

    /// A press while the list is open: a row is picked, anything else closes it.
    pub(super) fn press_list(&mut self, r: Rect, x: f32, y: f32) -> Outcome {
        let Some(menu) = self.list.as_mut() else {
            return Outcome::Unused;
        };
        let finite = x.is_finite() && y.is_finite();
        if finite && menu.contains(x, y) {
            menu.pointer(x, y);
            return match menu.chosen() {
                Some(id) => self.pick(id),
                None => Outcome::Redraw,
            };
        }
        self.list = None;
        if finite && r.contains(x, y) {
            Outcome::Closed
        } else {
            Outcome::ClosedOutside
        }
    }

    /// A key while the list is open.
    pub(super) fn list_key(&mut self, key: &KeyName, mods: Mods) -> Outcome {
        let Some(menu) = self.list.as_mut() else {
            return Outcome::Unused;
        };
        match key {
            KeyName::Escape => {
                self.list = None;
                return Outcome::Closed;
            }
            KeyName::Tab => {
                self.list = None;
                return Outcome::Unused;
            }
            _ if mods.ctrl || mods.alt || mods.control => return Outcome::Unused,
            _ => {}
        }
        let last = menu.items.len().saturating_sub(1);
        let to = match key {
            KeyName::Up => menu.hover.map_or(0, |k| k.saturating_sub(1)),
            KeyName::Down => menu.hover.map_or(0, |k| (k + 1).min(last)),
            KeyName::PageUp => menu.hover.map_or(0, |k| k.saturating_sub(PAGE)),
            KeyName::PageDown => menu.hover.map_or(0, |k| (k + PAGE).min(last)),
            KeyName::Home => 0,
            KeyName::End => last,
            KeyName::Enter | KeyName::Space => {
                return match menu.chosen() {
                    Some(id) => self.pick(id),
                    None => {
                        self.list = None;
                        Outcome::Closed
                    }
                };
            }
            _ => return Outcome::Unused,
        };
        menu.highlight(to);
        Outcome::Redraw
    }

    /// Closes the list with the choice of row `id`.
    fn pick(&mut self, id: usize) -> Outcome {
        self.list = None;
        self.typed = None;
        let before = self.time;
        self.time = match (id, self.times.as_ref()) {
            (NO_TIME, _) => None,
            (k, Some(cfg)) => cfg.time_of(k).or(before),
            (_, None) => before,
        };
        if self.time == before {
            Outcome::Closed
        } else {
            Outcome::Changed
        }
    }
}

/// A rectangle that can be drawn and hit: finite, no wider than a million px, with both sides
/// positive.
fn sane(r: Rect) -> bool {
    [r.x, r.y, r.w, r.h]
        .iter()
        .all(|v| v.is_finite() && v.abs() < 1.0e6)
        && r.w > 0.0
        && r.h > 0.0
}

/// Draws the time field or, with no time, the "Add a time" link in `t`, for a picker with a time
/// list: the dropdown's field with the time as its text and its arrow, the chosen part
/// highlighted while the time field has the keyboard.
pub(super) fn draw_cell(p: &mut Painter, pal: &Palette, t: Rect, picker: &DatePicker, look: Look) {
    let Some(cfg) = picker.times.as_ref() else {
        return;
    };
    let off = look.disabled;
    if !sane(t) {
        return;
    }
    let Some(time) = picker.time else {
        let text = cfg.add.as_deref().unwrap_or("");
        let ink = if off { pal.faint } else { pal.accent };
        let x = t.x + 4.0;
        let w = p.text(Face::Ui, TEXT, x, t.cy(), text, ink, t.w - 8.0);
        p.fill(Rect::new(x, t.cy() + 8.0, w, 1.0), ink);
        if look.time_focused && look.ring && !off {
            draw_ring(p, pal, t, field::RADIUS);
        }
        return;
    };
    dropdown::field(p, pal, t, "", picker.list.is_some() && !off, off);
    let text = cfg.format(time);
    // A cell narrower than the default gives the text 3 px more room on the left.
    let (pad, room) = if t.w < TIME_LIST_W {
        (8.0, t.w - 32.0)
    } else {
        (11.0, t.w - 36.0)
    };
    let x = t.x + pad;
    if look.time_focused && !off {
        let colon = text.find(':').unwrap_or(0);
        let before = p.measure(Face::Ui, TEXT, &text[..colon]);
        let (lead, w) = match picker.part {
            super::TimePart::Hour => (0.0, before),
            super::TimePart::Minute => {
                let lead = p.measure(Face::Ui, TEXT, &text[..=colon]);
                (lead, p.measure(Face::Ui, TEXT, &text[colon + 1..colon + 3]))
            }
        };
        p.fill_a(
            Rect::new(x + lead - 2.0, t.cy() - 9.0, w + 4.0, 18.0),
            pal.selection,
            0.35,
        );
    }
    p.text(
        Face::Ui,
        TEXT,
        x,
        t.cy(),
        &text,
        if off { pal.faint } else { pal.text },
        room,
    );
    if look.time_focused && look.ring && !off {
        draw_ring(p, pal, t, field::RADIUS);
    }
}

/// Draws the open time list inside `area` (the window), over everything else: draw it last,
/// after [`draw_popup`](super::draw_popup). Placing it sets its rectangle for the pointer. A
/// picker whose list is closed draws nothing.
pub fn draw_time_list(p: &mut Painter, pal: &Palette, picker: &mut DatePicker, area: Rect) {
    if let Some(menu) = picker.list.as_mut().filter(|_| sane(area)) {
        menu.draw_in(p, pal, area);
    }
}

#[cfg(test)]
#[path = "timelist_tests.rs"]
mod tests;

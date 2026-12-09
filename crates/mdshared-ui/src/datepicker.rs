//! A date picker: a framed field that shows a date and opens a month calendar in a flyout, with
//! an optional time field (hours and minutes) beside it.
//!
//! # Who owns what
//!
//! [`DatePicker`] holds the date, the time, the open calendar and the flyout it sits in. The
//! caller owns the events, the focus, today's date and the words. It passes presses, releases
//! and keys in and acts on the [`Outcome`]; it gives today as an argument (from
//! [`Date::from_unix`] and its own clock and offset; nothing here reads a clock), and the month
//! names, the weekday names and the first day of the week in [`Labels`], so a translation
//! replaces them. The date field and the time field are two Tab stops of the caller's
//! [`focus`](crate::focus); it tells [`draw`] which one has the keyboard.
//!
//! # The calendar
//!
//! [`Calendar`] is the popup's model: the month shown, a keyboard cursor on one day, and the
//! selected day. [`CalendarLayout`] places a header (previous month, the month's name and year,
//! next month), a row of weekday names and six weeks of seven days, from the first day of the
//! week the labels give, so every month fits and the popup never changes size. Days of the
//! months before and after are shown faint and can be picked. Today has a ring, the selected
//! day the accent fill, the cursor the focus ring.
//!
//! Keys while the calendar is open: the arrows move the cursor a day or a week, Page Up and Page
//! Down a month (with Shift a year), Home and End to the start and end of the week, Enter or
//! Space picks the cursor's day, and Escape closes with nothing changed. The month follows the
//! cursor. On the closed date field Enter, Space and Alt+Down open the calendar. On the time
//! field Left and Right choose the hours or the minutes, Up and Down step the chosen part round
//! the clock, and two digits type it.
//!
//! The field is [`controls::field`](crate::controls::field)'s framed field, drawn with the date
//! as its text and a clear button that empties the date. The popup is a
//! [`flyout::Flyout`](crate::flyout::Flyout) and routes its presses as one: a press outside
//! closes it and may go on ([`Outcome::ClosedOutside`]), a press on the field closes it and
//! goes no further.
//!
//! # The time list
//!
//! A picker given a [`TimeList`] ([`DatePicker::with_time_list`]) draws its time field like a
//! [`dropdown`](crate::dropdown) field and opens a list of times (every 15 minutes, or the step
//! chosen) under it, on a 24-hour or a 12-hour clock, scrolled to and highlighting the current
//! time. It can also show an "Add a time" link while there is no time, and a "No time" row that
//! takes the time away. All of that is opt in and is described in the [`timelist`] module's
//! text; a picker not given a `TimeList` is the picker described above, unchanged.
//!
//! Deliberately not here: time zones (a date and a time here are wall-clock values with no
//! offset), calendars other than the Gregorian (no Hijri, Hebrew, Japanese eras or week
//! numbers), seconds, typing a date into the field (the field is read-only; the calendar is how
//! a date is chosen), ranges of dates, and disabled or marked days. A 12-hour clock is only the
//! time list's way of showing the time: the keys still type and step the 24-hour clock's hours.
//!
//! The sheet is `cargo test -p mdshared-ui datepicker_sheet -- --ignored`, which writes
//! `target/specimen/datepicker.png` and `datepicker-150.png`, light beside dark. The time
//! list's is `datepicker_time_list_sheet`, which writes
//! `target/specimen/datepicker-time-list-{light,dark}[-150].png`.

mod date;
mod timelist;

pub use date::{Date, Time, days_in_month, is_leap};
pub use timelist::{
    DEFAULT_STEP, MAX_STEP, TIME_LIST_MIN_W, TIME_LIST_W, TimeList, draw_time_list,
};

use crate::controls::field::{self, FramedField, Hit};
use crate::flyout::{self, Flyout};
use crate::focus::draw_ring;
use crate::gfx::{Face, Painter, Rect};
use crate::glyph;
use crate::keys::{KeyName, Mods};
use crate::layout::{Flex, Item};
use crate::menu::Menu;
use crate::theme::Palette;

/// The side of one day's square in the calendar.
pub const CELL: f32 = 32.0;
/// The height of the calendar's header: the month and the two arrows.
pub const HEADER_H: f32 = 32.0;
/// The height of the row of weekday names.
pub const WEEKDAYS_H: f32 = 24.0;
/// The calendar's content size, seven days by a header, the weekday names and six weeks.
pub const CALENDAR_SIZE: (f32, f32) = (7.0 * CELL, HEADER_H + WEEKDAYS_H + 6.0 * CELL);
/// The width of the time field.
pub const TIME_W: f32 = 76.0;
/// The space between the date field and the time field.
pub const TIME_GAP: f32 = 8.0;
/// The text size of the calendar.
pub const TEXT: f32 = 13.0;

/// A calendar outline, in the 16 px box of [`crate::glyph`].
pub const CALENDAR_ICON: &str = "M3 3h10a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM2 6.5h12M5 1.5v3M11 1.5v3";
/// The arrow to the previous month, [`glyph::RIGHT`] turned round.
const LEFT_ICON: &str = "M10.2 3.5L5.7 8l4.5 4.5";

/// The order of day, month and year in the field's text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    /// "30 November 2026". The default.
    #[default]
    DayMonthYear,
    /// "November 30, 2026".
    MonthDayYear,
    /// "2026 November 30".
    YearMonthDay,
}

/// The words of the picker, which a translation replaces, and the first day of the week.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Labels {
    /// The months' names, January first.
    pub months: [String; 12],
    /// The weekdays' short names as the calendar's column heads, Monday first whatever the
    /// first day of the week is.
    pub weekdays: [String; 7],
    /// The first day of the week: 0 is Monday, 6 is Sunday; a larger number counts as Monday.
    pub first_weekday: u8,
    /// The order of the parts in the field's text.
    pub order: Order,
    /// The field's text while there is no date.
    pub placeholder: String,
}

impl Default for Labels {
    /// [`Labels::english`].
    fn default() -> Labels {
        Labels::english()
    }
}

impl Labels {
    /// English names, the week from Monday, day before month, "Pick a date" while empty.
    pub fn english() -> Labels {
        let months = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        let weekdays = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
        Labels {
            months: months.map(String::from),
            weekdays: weekdays.map(String::from),
            first_weekday: 0,
            order: Order::DayMonthYear,
            placeholder: "Pick a date".into(),
        }
    }

    fn first(&self) -> u8 {
        if self.first_weekday < 7 {
            self.first_weekday
        } else {
            0
        }
    }

    /// The name of `month` (1 to 12); empty out of range.
    pub fn month(&self, month: u8) -> &str {
        self.months
            .get(usize::from(month).wrapping_sub(1))
            .map_or("", String::as_str)
    }

    /// The field's text for `date` in the labels' [`Order`].
    pub fn date_text(&self, date: Date) -> String {
        let (d, m, y) = (date.day(), self.month(date.month()), date.year());
        match self.order {
            Order::DayMonthYear => format!("{d} {m} {y}"),
            Order::MonthDayYear => format!("{m} {d}, {y}"),
            Order::YearMonthDay => format!("{y} {m} {d}"),
        }
    }

    /// The calendar's title for a month: "November 2026".
    pub fn month_title(&self, year: i32, month: u8) -> String {
        format!("{} {year}", self.month(month))
    }
}

/// What a calendar press hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarHit {
    /// The arrow to the previous month.
    Previous,
    /// The arrow to the next month.
    Next,
    /// A day's square.
    Day(Date),
}

/// What a key or a press did to a calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarOutcome {
    /// Not the calendar's.
    Unused,
    /// The cursor or the month moved: redraw.
    Moved,
    /// A day was picked.
    Picked(Date),
}

/// The month a popup shows, its keyboard cursor and its selected day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Calendar {
    /// Any day of the shown month; its first day is what counts.
    shown: Date,
    cursor: Date,
    selected: Option<Date>,
}

impl Calendar {
    /// A calendar on the month of `selected`, or of `today` when there is none, with the cursor
    /// on that day.
    pub fn new(selected: Option<Date>, today: Date) -> Calendar {
        let at = selected.unwrap_or(today);
        let mut c = Calendar {
            shown: at.first_of_month(),
            cursor: at,
            selected,
        };
        c.move_to(at);
        c
    }

    /// The first day of the month shown.
    pub fn shown(&self) -> Date {
        self.shown
    }

    /// The day the keyboard is on.
    pub fn cursor(&self) -> Date {
        self.cursor
    }

    /// The day that was selected when the calendar opened, or picked since.
    pub fn selected(&self) -> Option<Date> {
        self.selected
    }

    /// The 42 days the calendar shows: from the first day of the week on or before the first of
    /// the month, six weeks. A month whose first day is the first of the week starts in the top
    /// row.
    pub fn days(&self, first_weekday: u8) -> [Date; 42] {
        let first = if first_weekday < 7 { first_weekday } else { 0 };
        let start = self.shown.first_of_month();
        let back = (i64::from(start.weekday()) - i64::from(first)).rem_euclid(7);
        let top = start.add_days(-back);
        std::array::from_fn(|i| top.add_days(i as i64))
    }

    /// Moves the cursor to `day` and shows its month. The calendar stays between February of
    /// year 1 and November of year 9999, so its six weeks never run off the range of [`Date`]; a
    /// day beyond is taken as the nearest end of that span.
    pub fn move_to(&mut self, day: Date) {
        let lo = Date::new(1, 2, 1).unwrap_or(day);
        let hi = Date::new(9999, 11, 30).unwrap_or(day);
        let day = day.clamp(lo, hi);
        self.cursor = day;
        self.shown = day.first_of_month();
    }

    /// Shows the month `n` months on (back when negative), the cursor going with it.
    pub fn turn(&mut self, n: i32) {
        self.move_to(self.cursor.add_months(n));
    }

    /// What a press on `hit` does: an arrow turns the month, a day is picked (and becomes the
    /// selected one).
    pub fn click(&mut self, hit: CalendarHit) -> CalendarOutcome {
        match hit {
            CalendarHit::Previous => self.turn(-1),
            CalendarHit::Next => self.turn(1),
            CalendarHit::Day(d) => {
                self.move_to(d);
                self.selected = Some(d);
                return CalendarOutcome::Picked(d);
            }
        }
        CalendarOutcome::Moved
    }

    /// A key, with the labels' first day of the week for Home and End. See the module's
    /// documentation for the keys; anything else, and any key with Ctrl, Alt or the Mac's
    /// Control key, is unused.
    pub fn key(&mut self, key: &KeyName, mods: Mods, first_weekday: u8) -> CalendarOutcome {
        if mods.ctrl || mods.alt || mods.control {
            return CalendarOutcome::Unused;
        }
        let first = if first_weekday < 7 { first_weekday } else { 0 };
        let c = self.cursor;
        let into_week = (i64::from(c.weekday()) - i64::from(first)).rem_euclid(7);
        let to = match key {
            KeyName::Left => c.add_days(-1),
            KeyName::Right => c.add_days(1),
            KeyName::Up => c.add_days(-7),
            KeyName::Down => c.add_days(7),
            KeyName::PageUp => c.add_months(if mods.shift { -12 } else { -1 }),
            KeyName::PageDown => c.add_months(if mods.shift { 12 } else { 1 }),
            KeyName::Home => c.add_days(-into_week),
            KeyName::End => c.add_days(6 - into_week),
            KeyName::Enter | KeyName::Space => return self.click(CalendarHit::Day(c)),
            _ => return CalendarOutcome::Unused,
        };
        self.move_to(to);
        CalendarOutcome::Moved
    }
}

/// Where the parts of a calendar are, for its content rectangle's top left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalendarLayout {
    /// The calendar's rectangle, [`CALENDAR_SIZE`] at the corner given.
    pub rect: Rect,
}

impl CalendarLayout {
    /// The calendar with its top left corner at `(x, y)`.
    pub fn new(x: f32, y: f32) -> CalendarLayout {
        CalendarLayout {
            rect: Rect::new(x, y, CALENDAR_SIZE.0, CALENDAR_SIZE.1),
        }
    }

    /// The arrow to the previous month, a square at the header's left.
    pub fn previous(&self) -> Rect {
        Rect::new(self.rect.x, self.rect.y, CELL, HEADER_H)
    }

    /// The arrow to the next month, a square at the header's right.
    pub fn next(&self) -> Rect {
        Rect::new(self.rect.right() - CELL, self.rect.y, CELL, HEADER_H)
    }

    /// The month's title between the arrows.
    pub fn title(&self) -> Rect {
        Rect::new(
            self.rect.x + CELL,
            self.rect.y,
            self.rect.w - 2.0 * CELL,
            HEADER_H,
        )
    }

    /// The head of column `col` (0 to 6), where a weekday's name goes.
    pub fn weekday(&self, col: usize) -> Rect {
        Rect::new(
            self.rect.x + col as f32 * CELL,
            self.rect.y + HEADER_H,
            CELL,
            WEEKDAYS_H,
        )
    }

    /// The square of the `i`-th of the 42 days, row by row.
    pub fn day(&self, i: usize) -> Rect {
        Rect::new(
            self.rect.x + (i % 7) as f32 * CELL,
            self.rect.y + HEADER_H + WEEKDAYS_H + (i / 7) as f32 * CELL,
            CELL,
            CELL,
        )
    }

    /// What `(x, y)` is on, for `calendar`'s days with the first day of the week given; `None`
    /// off the arrows and days, and for NaN.
    pub fn hit(
        &self,
        calendar: &Calendar,
        first_weekday: u8,
        x: f32,
        y: f32,
    ) -> Option<CalendarHit> {
        if self.previous().contains(x, y) {
            return Some(CalendarHit::Previous);
        }
        if self.next().contains(x, y) {
            return Some(CalendarHit::Next);
        }
        let days = calendar.days(first_weekday);
        (0..42)
            .find(|&i| self.day(i).contains(x, y))
            .map(|i| CalendarHit::Day(days[i]))
    }
}

/// Which part of the time field the keys change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimePart {
    /// The hours. The default.
    #[default]
    Hour,
    /// The minutes.
    Minute,
}

/// What a press, a release or a key did to the picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Not the picker's: pass it on.
    Unused,
    /// Taken; something the picker draws changed (a held button, the cursor, the month).
    Redraw,
    /// The calendar opened.
    Opened,
    /// The calendar closed with nothing changed (Escape, a press on the field).
    Closed,
    /// A press away from the picker closed the calendar; the press may go on to what is under
    /// it.
    ClosedOutside,
    /// The date or the time changed (a day picked, which closes the calendar, the clear button,
    /// a time key): read them again.
    Changed,
}

/// A date field with a calendar popup and an optional time field. See the module's
/// documentation.
#[derive(Clone)]
pub struct DatePicker {
    date: Option<Date>,
    time: Option<Time>,
    field: FramedField,
    popup: Option<(Flyout, Calendar)>,
    part: TimePart,
    /// The first digit typed into the time part, waiting for the second.
    typed: Option<u8>,
    /// The time list's settings, when the picker has them ([`DatePicker::with_time_list`]).
    times: Option<TimeList>,
    /// The caller's width for the time list's cell ([`DatePicker::with_time_cell_width`]).
    time_cell_w: Option<f32>,
    /// The open time list.
    list: Option<Menu<usize>>,
    /// The time of day the caller last gave ([`DatePicker::set_now`]).
    now: Time,
}

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl crate::press::LetGo for DatePicker {
    fn let_go(&mut self) -> bool {
        self.cancel()
    }
}

impl DatePicker {
    /// A picker showing `date`, with no time field.
    pub fn new(date: Option<Date>) -> DatePicker {
        DatePicker {
            date,
            time: None,
            field: FramedField::new().with_icon(CALENDAR_ICON),
            popup: None,
            part: TimePart::Hour,
            typed: None,
            times: None,
            time_cell_w: None,
            list: None,
            now: Time::default(),
        }
    }

    /// The picker with a time field showing `time`.
    pub fn with_time(mut self, time: Time) -> DatePicker {
        self.time = Some(time);
        self
    }

    /// The date shown; `None` when there is none.
    pub fn date(&self) -> Option<Date> {
        self.date
    }

    /// Sets the date from the application, closing the calendar.
    pub fn set_date(&mut self, date: Option<Date>) {
        self.date = date;
        self.close();
    }

    /// The time, when the picker has a time field.
    pub fn time(&self) -> Option<Time> {
        self.time
    }

    /// Sets the time from the application; `Some` adds the time field and `None` removes it. An
    /// open time list closes when the time changes.
    pub fn set_time(&mut self, time: Option<Time>) {
        // An open time list shows the old time ticked and highlighted (and Enter could restore
        // it), so it closes when the time changes; setting the time it already has keeps it.
        if time.is_none() || time != self.time {
            self.list = None;
        }
        self.time = time;
        self.typed = None;
    }

    /// The part of the time field the keys change.
    pub fn time_part(&self) -> TimePart {
        self.part
    }

    /// Whether the calendar is open, or the time list ([`DatePicker::time_list_open`]).
    pub fn is_open(&self) -> bool {
        self.popup.is_some() || self.list.is_some()
    }

    /// The open calendar's model.
    pub fn calendar(&self) -> Option<&Calendar> {
        self.popup.as_ref().map(|(_, c)| c)
    }

    /// The open flyout, for the caller's pointer routing ([`crate::popup`]) and its focus scope
    /// ([`flyout::open_scope`]).
    pub fn flyout(&self) -> Option<&Flyout> {
        self.popup.as_ref().map(|(f, _)| f)
    }

    /// The date field's and the time field's rectangles in `r`, the picker's whole rectangle:
    /// the time field [`TIME_W`] wide at the right when there is one, and `None` for it when
    /// there is not. With a [`TimeList`] the cell is [`TIME_LIST_W`] wide, and a picker with no
    /// time has it too when the list has an "Add a time" link: the link's place. The caller can
    /// set that width ([`with_time_cell_width`](Self::with_time_cell_width)).
    pub fn parts(&self, r: Rect) -> (Rect, Option<Rect>) {
        let w = match &self.times {
            Some(t) if self.time.is_some() || t.add_label().is_some() => {
                self.time_cell_w.unwrap_or(TIME_LIST_W)
            }
            _ if self.time.is_some() => TIME_W,
            _ => return (r, None),
        };
        let cells = Flex::row()
            .gap(TIME_GAP)
            .layout(r, &[Item::flex(1.0), Item::fixed(w)]);
        (cells[0], Some(cells[1]))
    }

    /// Opens the calendar under the date field of `r`, placed in `area` (the window), on the
    /// month of the date or of `today`.
    pub fn open(&mut self, r: Rect, area: Rect, today: Date) {
        let (anchor, _) = self.parts(r);
        self.field.cancel_press();
        self.list = None;
        let mut f = Flyout::new(anchor, CALENDAR_SIZE).padding(8.0);
        f.place_in(area);
        self.popup = Some((f, Calendar::new(self.date, today)));
    }

    /// Closes the calendar with nothing changed.
    pub fn close(&mut self) {
        self.popup = None;
        self.list = None;
        self.field.cancel_press();
    }

    /// Lets go of everything a lost press or a lost keyboard leaves behind: a held clear button
    /// and a first digit typed into the time field. Call it when the window loses the pointer
    /// or the focus, and when the time field loses the keyboard. Returns whether anything the
    /// picker draws changed.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) -> bool {
        self.typed = None;
        self.field.cancel_press()
    }

    /// The open calendar's layout, in its flyout's content rectangle.
    pub fn calendar_layout(&self) -> Option<CalendarLayout> {
        self.popup.as_ref().map(|(f, _)| {
            let c = f.content_rect();
            CalendarLayout::new(c.x, c.y)
        })
    }

    /// A primary press at `(x, y)`, with `r` the picker's rectangle, `area` the window and
    /// `labels` for the calendar's columns. While the calendar is open it takes the press
    /// first: a day is picked ([`Outcome::Changed`]), an arrow turns the month, a press on the
    /// field closes it ([`Outcome::Closed`]) and one elsewhere closes it and may go on
    /// ([`Outcome::ClosedOutside`]). Closed, a press on the clear button holds it (the release
    /// clears), one elsewhere on the date field opens the calendar, one on the time field
    /// chooses the hours or the minutes by its half, and one off the picker is
    /// [`Outcome::Unused`]. With a [`TimeList`], an open time list takes the press first (a row
    /// is picked, [`Outcome::Changed`]; one elsewhere closes it, as for the calendar), and a
    /// press on the time field opens the list ([`Outcome::Opened`]) or, on the "Add a time"
    /// link, adds a time and opens it ([`Outcome::Changed`]).
    pub fn press(
        &mut self,
        r: Rect,
        area: Rect,
        x: f32,
        y: f32,
        today: Date,
        labels: &Labels,
    ) -> Outcome {
        if self.list.is_some() {
            return self.press_list(r, x, y);
        }
        if let Some((f, mut cal)) = self.popup {
            return match f.pointer_down(x, y) {
                flyout::Outcome::Inside => {
                    let layout = self
                        .calendar_layout()
                        .unwrap_or(CalendarLayout::new(0.0, 0.0));
                    let Some(hit) = layout.hit(&cal, labels.first(), x, y) else {
                        return Outcome::Redraw;
                    };
                    match cal.click(hit) {
                        CalendarOutcome::Picked(d) => {
                            self.date = Some(d);
                            self.popup = None;
                            Outcome::Changed
                        }
                        _ => {
                            self.popup = Some((f, cal));
                            Outcome::Redraw
                        }
                    }
                }
                flyout::Outcome::Unused => Outcome::Unused,
                flyout::Outcome::Outside if self.on_picker(r, x, y) => {
                    self.popup = None;
                    Outcome::Closed
                }
                flyout::Outcome::Anchor | flyout::Outcome::Close => {
                    self.popup = None;
                    Outcome::Closed
                }
                flyout::Outcome::Outside => {
                    self.popup = None;
                    Outcome::ClosedOutside
                }
            };
        }
        let (date_r, time_r) = self.parts(r);
        if let Some(t) = time_r.filter(|t| t.contains(x, y)) {
            if self.times.is_some() {
                return self.open_or_add(r);
            }
            self.part = if x < t.cx() {
                TimePart::Hour
            } else {
                TimePart::Minute
            };
            self.typed = None;
            return Outcome::Redraw;
        }
        self.sync_field(labels);
        match self.field.press(date_r, x, y) {
            Hit::Outside => Outcome::Unused,
            Hit::Clear => Outcome::Redraw,
            Hit::Text => {
                self.open(r, area, today);
                Outcome::Opened
            }
        }
    }

    fn on_picker(&self, r: Rect, x: f32, y: f32) -> bool {
        r.contains(x, y)
    }

    /// The button-up after [`press`](Self::press): when the press held the clear button and is
    /// let go on it, the date is emptied ([`Outcome::Changed`]); otherwise nothing.
    pub fn release(&mut self, r: Rect, x: f32, y: f32) -> Outcome {
        let held = self.field.clear_held();
        let (date_r, _) = self.parts(r);
        if self.field.release(date_r, x, y) {
            self.date = None;
            return Outcome::Changed;
        }
        if held {
            Outcome::Redraw
        } else {
            Outcome::Unused
        }
    }

    /// A key while the date field has the keyboard. An open time list takes every key first (see
    /// [`DatePicker::time_key`]). Otherwise, with the calendar open, it takes it (Escape closes,
    /// Enter or Space picks); closed, Enter, Space and Alt+Down open the calendar under `r` in
    /// `area`. Tab closes an open calendar and is still [`Outcome::Unused`], so the caller moves
    /// the focus (and redraws); everything else unused is [`Outcome::Unused`].
    pub fn key(
        &mut self,
        key: &KeyName,
        mods: Mods,
        r: Rect,
        area: Rect,
        today: Date,
        labels: &Labels,
    ) -> Outcome {
        if self.list.is_some() {
            return self.list_key(key, mods);
        }
        if let Some((f, cal)) = self.popup.as_mut() {
            if *key == KeyName::Tab {
                // The focus moves on: the calendar closes, and the Tab is the caller's.
                self.close();
                return Outcome::Unused;
            }
            if f.key(key) == flyout::Outcome::Close {
                self.popup = None;
                return Outcome::Closed;
            }
            return match cal.key(key, mods, labels.first()) {
                CalendarOutcome::Unused => Outcome::Unused,
                CalendarOutcome::Moved => Outcome::Redraw,
                CalendarOutcome::Picked(d) => {
                    self.date = Some(d);
                    self.popup = None;
                    Outcome::Changed
                }
            };
        }
        let opens = match key {
            KeyName::Enter | KeyName::Space => !mods.ctrl && !mods.alt,
            KeyName::Down => mods.alt,
            _ => false,
        };
        if opens {
            self.open(r, area, today);
            Outcome::Opened
        } else {
            Outcome::Unused
        }
    }

    /// A key while the time field has the keyboard. Left and Right choose the part, Up and Down
    /// step it round the clock, and digits type it: one digit waits for a second (or is taken
    /// alone when a second could not make a valid number), two make the part and move from the
    /// hours to the minutes. Without a time field, and for any other key, [`Outcome::Unused`].
    /// While the time list is open it is the list's key: Up and Down move the highlight, Enter
    /// picks, Escape closes (see the module's "The time list" section).
    pub fn time_key(&mut self, key: &KeyName, mods: Mods) -> Outcome {
        if self.list.is_some() {
            return self.list_key(key, mods);
        }
        let Some(t) = self.time else {
            return Outcome::Unused;
        };
        if mods.ctrl || mods.alt || mods.control {
            return Outcome::Unused;
        }
        let (h, m) = (t.hour(), t.minute());
        let hours = self.part == TimePart::Hour;
        let (value, limit) = if hours { (h, 24) } else { (m, 60) };
        let set = |v: u8| {
            if hours {
                Time::new(v, m)
            } else {
                Time::new(h, v)
            }
        };
        match key {
            KeyName::Left | KeyName::Right => {
                let part = if *key == KeyName::Left {
                    TimePart::Hour
                } else {
                    TimePart::Minute
                };
                self.typed = None;
                if part == self.part {
                    return Outcome::Unused;
                }
                self.part = part;
                Outcome::Redraw
            }
            KeyName::Up | KeyName::Down => {
                let v = if *key == KeyName::Up {
                    (value + 1) % limit
                } else {
                    (value + limit - 1) % limit
                };
                self.typed = None;
                self.time = set(v);
                Outcome::Changed
            }
            KeyName::Char(c) if c.is_ascii_digit() => {
                let digit = *c as u8 - b'0';
                let v = match self.typed.take() {
                    Some(first) => first * 10 + digit,
                    None if digit * 10 >= limit => digit,
                    None => {
                        self.typed = Some(digit);
                        self.time = set(digit);
                        return Outcome::Changed;
                    }
                };
                let v = if v < limit { v } else { digit };
                self.time = set(v);
                if hours {
                    self.part = TimePart::Minute;
                }
                Outcome::Changed
            }
            _ => Outcome::Unused,
        }
    }

    /// Puts the date's text in the framed field.
    fn sync_field(&mut self, labels: &Labels) {
        let text = self.date.map(|d| labels.date_text(d)).unwrap_or_default();
        if self.field.text() != text {
            self.field.field_mut().set_text(&text);
        }
        if self.field.placeholder() != labels.placeholder {
            self.field.set_placeholder(labels.placeholder.clone());
        }
    }
}

/// Which part of the picker has the keyboard, and how it looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The date field has the keyboard.
    pub date_focused: bool,
    /// The time field has the keyboard.
    pub time_focused: bool,
    /// The focus ring shows (the keyboard was used; [`crate::focus::Focus::ring_visible`]).
    pub ring: bool,
    /// The picker cannot be used.
    pub disabled: bool,
    /// The palette is a high-contrast one; see [`field::Look::high_contrast`].
    pub high_contrast: bool,
}

/// Draws the closed picker in `r`: the framed date field with the date in the labels' words (or
/// the placeholder) and a calendar icon, and the time field as `HH:MM` with the chosen part
/// highlighted while it has the keyboard. The calendar is [`draw_popup`]'s, drawn last, over
/// everything. It changes nothing the caller can see; the field's own text is brought up to date.
pub fn draw(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    picker: &mut DatePicker,
    labels: &Labels,
    look: Look,
) {
    picker.sync_field(labels);
    let (date_r, time_r) = picker.parts(r);
    let field_look = field::Look {
        focused: look.date_focused || picker.popup.is_some(),
        disabled: look.disabled,
        pressed_clear: picker.field.clear_held(),
        high_contrast: look.high_contrast,
        ..field::Look::default()
    };
    field::draw(p, pal, date_r, &mut picker.field, field_look, false);
    if let Some(t) = time_r.filter(|_| picker.times.is_some()) {
        timelist::draw_cell(p, pal, t, picker, look);
        return;
    }
    let Some((t, time)) = time_r.zip(picker.time) else {
        return;
    };
    let edge = if look.time_focused && !look.disabled {
        pal.accent
    } else {
        pal.line
    };
    p.frame(t, field::RADIUS, pal.field, edge);
    let ink = if look.disabled { pal.faint } else { pal.text };
    let halves = [
        (TimePart::Hour, format!("{:02}", time.hour())),
        (TimePart::Minute, format!("{:02}", time.minute())),
    ];
    let colon_w = p.measure(Face::Ui, TEXT, ":");
    let digits_w = p.measure(Face::Ui, TEXT, "00");
    let left = t.cx() - colon_w / 2.0 - digits_w;
    for (k, (part, text)) in halves.iter().enumerate() {
        let x = left + k as f32 * (digits_w + colon_w);
        if look.time_focused && !look.disabled && *part == picker.part {
            p.fill_a(
                Rect::new(x - 2.0, t.cy() - 9.0, digits_w + 4.0, 18.0),
                pal.selection,
                0.35,
            );
        }
        p.text(Face::Ui, TEXT, x, t.cy(), text, ink, digits_w + 1.0);
    }
    p.text(
        Face::Ui,
        TEXT,
        left + digits_w,
        t.cy(),
        ":",
        ink,
        colon_w + 1.0,
    );
    if look.time_focused && look.ring && !look.disabled {
        draw_ring(p, pal, t, field::RADIUS);
    }
}

/// Draws the open calendar, if any: the flyout's card, the header with the month and its arrows,
/// the weekday names from the labels' first day of the week, and six weeks of days. Days of
/// other months are faint; `today` has a ring in the accent, the selected day the accent fill,
/// the keyboard's day the focus ring while `ring`, and `hovered` (from
/// [`CalendarLayout::hit`] at the pointer) the hover fill.
pub fn draw_popup(
    p: &mut Painter,
    pal: &Palette,
    picker: &DatePicker,
    labels: &Labels,
    today: Date,
    hovered: Option<CalendarHit>,
    ring: bool,
) {
    let (Some((f, cal)), Some(layout)) = (picker.popup.as_ref(), picker.calendar_layout()) else {
        return;
    };
    flyout::draw_card(p, pal, f.rect());
    let old = p.clip(f.rect());
    let shown = cal.shown();
    p.text_center(
        Face::Semibold,
        TEXT,
        layout.title(),
        &labels.month_title(shown.year(), shown.month()),
        pal.text,
    );
    for (hit, r, icon) in [
        (CalendarHit::Previous, layout.previous(), LEFT_ICON),
        (CalendarHit::Next, layout.next(), glyph::RIGHT),
    ] {
        let r = r.inset(3.0);
        if hovered == Some(hit) {
            p.rbox(r, 4.0, pal.hover);
        }
        p.icon(icon, 16.0, r.cx(), r.cy(), pal.text);
    }
    let first = labels.first();
    for col in 0..7 {
        let name = &labels.weekdays[(usize::from(first) + col) % 7];
        p.text_center(Face::Ui, 12.0, layout.weekday(col), name, pal.muted);
    }
    for (i, day) in cal.days(first).into_iter().enumerate() {
        let r = layout.day(i).inset(2.0);
        let selected = cal.selected() == Some(day);
        let other = day.month() != shown.month();
        if selected {
            p.rbox(r, r.w / 2.0, pal.accent);
        } else if hovered == Some(CalendarHit::Day(day)) {
            p.rbox(r, r.w / 2.0, pal.hover);
        }
        if day == today && !selected {
            p.frame(
                r,
                r.w / 2.0,
                if hovered == Some(CalendarHit::Day(day)) {
                    pal.hover
                } else {
                    pal.popup
                },
                pal.accent,
            );
        }
        let ink = if selected {
            pal.on_accent
        } else if other {
            pal.faint
        } else {
            pal.text
        };
        let face = if day == today {
            Face::Semibold
        } else {
            Face::Ui
        };
        p.text_center(face, TEXT, r, &day.day().to_string(), ink);
        if ring && day == cal.cursor() {
            draw_ring(p, pal, r, r.w / 2.0);
        }
    }
    p.restore(old);
}

#[cfg(test)]
#[path = "datepicker_tests.rs"]
mod tests;

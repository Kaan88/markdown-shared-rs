//! Tests of the date picker's time list. The sheet is `cargo test -p mdshared-ui
//! datepicker_time_list_sheet -- --ignored`, which writes
//! `target/specimen/datepicker-time-list-{light,dark}[-150].png`.

use super::*;
use crate::datepicker::{Date, Labels, TIME_GAP, TIME_W, TimePart, draw, draw_popup};
use crate::dropdown::{Dropdown, draw_dropdown};
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

fn d(y: i32, m: u8, day: u8) -> Date {
    Date::new(y, m, day).unwrap()
}

fn t(h: u8, m: u8) -> Time {
    Time::new(h, m).unwrap()
}

fn today() -> Date {
    d(2026, 11, 30)
}

const R: Rect = Rect::new(20.0, 20.0, 300.0, field::HEIGHT);
const AREA: Rect = Rect::new(0.0, 0.0, 600.0, 500.0);

fn plain() -> Mods {
    Mods::default()
}

fn alt() -> Mods {
    Mods {
        alt: true,
        ..Mods::default()
    }
}

fn full() -> TimeList {
    TimeList::new()
        .with_no_time_row("No time")
        .with_add_link("Add a time")
}

fn with_time(h: u8, m: u8, list: TimeList) -> DatePicker {
    DatePicker::new(Some(d(2026, 11, 12)))
        .with_time(t(h, m))
        .with_time_list(list)
}

fn date_only(list: TimeList) -> DatePicker {
    DatePicker::new(Some(d(2026, 11, 12))).with_time_list(list)
}

/// Draws the picker, its calendar and its time list, as a window would.
fn drawn(pal: &Palette, picker: &mut DatePicker, look: Look, scale: f32) -> Bitmap {
    let labels = Labels::english();
    let mut bmp = Bitmap::new((AREA.w * scale) as u32, (AREA.h * scale) as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(AREA, pal.page);
        draw(&mut p, pal, R, picker, &labels, look);
        draw_popup(&mut p, pal, picker, &labels, today(), None, look.ring);
        draw_time_list(&mut p, pal, picker, AREA);
    }
    bmp
}

fn px(b: &Bitmap, x: f32, y: f32) -> [u8; 3] {
    let i = ((y as u32 * b.width + x as u32) * 4) as usize;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

fn cell(picker: &DatePicker) -> Rect {
    picker.parts(R).1.unwrap()
}

/// Opens the list with a press on the time cell and draws it once, so its rows are placed.
fn open(picker: &mut DatePicker) {
    let c = cell(picker);
    let out = picker.press(R, AREA, c.cx(), c.cy(), today(), &Labels::english());
    assert!(matches!(out, Outcome::Opened | Outcome::Changed), "{out:?}");
    drawn(&LIGHT, picker, Look::default(), 1.0);
}

fn highlighted(picker: &DatePicker) -> Option<usize> {
    picker.time_menu().and_then(|m| m.hover)
}

#[test]
fn the_list_opens_scrolled_to_the_time_and_highlights_it() {
    for pal in [&LIGHT, &DARK] {
        let mut picker = with_time(9, 30, full());
        let c = cell(&picker);
        assert_eq!(c.w, TIME_LIST_W);
        const { assert!(TIME_LIST_W >= 90.0) };
        let out = picker.press(R, AREA, c.cx(), c.cy(), today(), &Labels::english());
        assert_eq!(out, Outcome::Opened);
        assert!(picker.is_open() && picker.time_list_open() && picker.calendar().is_none());
        let b = drawn(pal, &mut picker, Look::default(), 1.0);
        let menu = picker.time_menu().unwrap();
        // The "No time" row, then a row every quarter from midnight: 09:30 is the 38th time.
        let row = 1 + 38;
        assert_eq!(menu.hover, Some(row));
        assert_eq!(menu.items.len(), 1 + 96);
        assert_eq!(menu.items[row].label, "09:30");
        assert!(menu.items[row].checked);
        assert_eq!(menu.items.iter().filter(|i| i.checked).count(), 1);
        // The list is taller than the room, so it scrolls, and the row is in view.
        assert!(menu.scrolls() && menu.scroll() > 0.0);
        let rr = menu.row_rect(row);
        assert!(
            menu.rect().contains(rr.cx(), rr.cy()),
            "{rr:?} {:?}",
            menu.rect()
        );
        // The highlighted row is filled, and its neighbour is not.
        let above = menu.row_rect(row - 1);
        let at = |r: Rect| px(&b, r.x + 3.0, r.cy());
        assert_ne!(at(rr), at(above));
        assert_eq!(at(above), pal.popup);
        // The list hangs under the field, left edges level, as a drop-down's does.
        assert!(menu.rect().y >= c.bottom());
        assert_eq!(menu.rect().x, c.x);
    }
}

#[test]
fn a_time_off_the_rows_highlights_the_first_row_after_it() {
    let cases = [
        ((9, 20), (9, 30), false),
        ((9, 31), (9, 45), false),
        ((9, 0), (9, 0), true),
        ((0, 1), (0, 15), false),
        ((23, 45), (23, 45), true),
        // After the last row: round to midnight, the first.
        ((23, 50), (0, 0), false),
    ];
    for ((h, m), (th, tm), exact) in cases {
        let mut picker = with_time(h, m, full());
        open(&mut picker);
        let menu = picker.time_menu().unwrap();
        let row = highlighted(&picker).unwrap();
        assert_eq!(menu.items[row].label, format!("{th:02}:{tm:02}"), "{h}:{m}");
        assert_eq!(menu.items[row].checked, exact, "{h}:{m}");
        // A second way: the first row in the list that is not before the time.
        let want = (0..96)
            .map(|k| (k / 4, (k % 4) * 15))
            .find(|&(rh, rm)| (rh, rm) >= (h as usize, m as usize))
            .unwrap_or((0, 0));
        assert_eq!((th as usize, tm as usize), want, "{h}:{m}");
    }
}

#[test]
fn the_rows_are_found_the_slow_way_too_for_every_minute_and_step() {
    for step in [1u16, 5, 7, 15, 30, 60, 720] {
        let list = TimeList::new().with_step(step);
        let rows: Vec<u32> = (0..list.rows())
            .map(|k| {
                let t = list.time_of(k).unwrap();
                u32::from(t.hour()) * 60 + u32::from(t.minute())
            })
            .collect();
        assert_eq!(rows[0], 0);
        assert!(rows.windows(2).all(|w| w[1] - w[0] == u32::from(step)));
        assert!(*rows.last().unwrap() < 1440);
        assert!(*rows.last().unwrap() + u32::from(step) >= 1440);
        assert_eq!(list.time_of(rows.len()), None);
        for m in (0..1440u32).step_by(if step == 1 { 7 } else { 1 }) {
            let time = t((m / 60) as u8, (m % 60) as u8);
            let at_or_after = rows.iter().position(|&r| r >= m).unwrap_or(0);
            assert_eq!(list.row_at_or_after(time), at_or_after, "{step} {m}");
            let after = rows.iter().position(|&r| r > m).unwrap_or(0);
            assert_eq!(
                list.next_after(time),
                list.time_of(after).unwrap(),
                "{step} {m}"
            );
        }
    }
}

#[test]
fn with_no_time_the_link_adds_the_next_quarter_after_the_given_now() {
    let cases = [
        ((9, 30), (9, 45)),
        ((9, 31), (9, 45)),
        ((9, 44), (9, 45)),
        ((0, 0), (0, 15)),
        ((23, 45), (0, 0)),
        ((23, 59), (0, 0)),
    ];
    for (now, want) in cases {
        let mut picker = date_only(full());
        picker.set_now(t(now.0, now.1));
        assert_eq!(picker.now(), t(now.0, now.1));
        let c = cell(&picker);
        let out = picker.press(R, AREA, c.cx(), c.cy(), today(), &Labels::english());
        assert_eq!(out, Outcome::Changed, "{now:?}");
        assert_eq!(picker.time(), Some(t(want.0, want.1)), "{now:?}");
        assert!(picker.time_list_open());
        drawn(&LIGHT, &mut picker, Look::default(), 1.0);
        let menu = picker.time_menu().unwrap();
        assert_eq!(
            menu.items[highlighted(&picker).unwrap()].label,
            format!("{:02}:{:02}", want.0, want.1)
        );
    }
}

#[test]
fn a_default_given_by_the_caller_is_what_the_link_adds() {
    let mut picker = date_only(full().with_add_default(t(17, 5)));
    picker.set_now(t(9, 30));
    let c = cell(&picker);
    picker.press(R, AREA, c.cx(), c.cy(), today(), &Labels::english());
    assert_eq!(picker.time(), Some(t(17, 5)));
    assert_eq!(
        full().with_add_default(t(1, 2)).add_default(),
        Some(t(1, 2))
    );
    // The list opens on the first row after it.
    drawn(&LIGHT, &mut picker, Look::default(), 1.0);
    let menu = picker.time_menu().unwrap();
    assert_eq!(menu.items[highlighted(&picker).unwrap()].label, "17:15");
    assert!(menu.items.iter().all(|i| !i.checked));
}

#[test]
fn a_click_on_a_row_sets_the_time_and_closes_the_list() {
    let mut picker = with_time(9, 30, full());
    open(&mut picker);
    let row = picker.time_menu().unwrap().row_rect(1 + 37);
    assert_eq!(picker.time_menu().unwrap().items[1 + 37].label, "09:15");
    let out = picker.press(R, AREA, row.cx(), row.cy(), today(), &Labels::english());
    assert_eq!(out, Outcome::Changed);
    assert_eq!(picker.time(), Some(t(9, 15)));
    assert!(!picker.is_open());
    // The date was not touched.
    assert_eq!(picker.date(), Some(d(2026, 11, 12)));
    // The row of the time it already has closes the list and changes nothing.
    open(&mut picker);
    let row = picker.time_menu().unwrap().row_rect(1 + 37);
    let out = picker.press(R, AREA, row.cx(), row.cy(), today(), &Labels::english());
    assert_eq!(out, Outcome::Closed);
    assert_eq!(picker.time(), Some(t(9, 15)));
}

#[test]
fn the_keys_move_the_highlight_and_enter_picks_and_escape_closes() {
    let mut picker = with_time(9, 30, full());
    assert_eq!(
        picker.time_key_in(&KeyName::Enter, plain(), R),
        Outcome::Opened
    );
    drawn(&LIGHT, &mut picker, Look::default(), 1.0);
    assert_eq!(highlighted(&picker), Some(39));
    assert_eq!(picker.time_key(&KeyName::Down, plain()), Outcome::Redraw);
    assert_eq!(picker.time_key(&KeyName::Down, plain()), Outcome::Redraw);
    assert_eq!(highlighted(&picker), Some(41));
    picker.time_key(&KeyName::Up, plain());
    assert_eq!(highlighted(&picker), Some(40));
    picker.time_key(&KeyName::PageDown, plain());
    assert_eq!(highlighted(&picker), Some(48));
    picker.time_key(&KeyName::PageUp, plain());
    picker.time_key(&KeyName::PageUp, plain());
    assert_eq!(highlighted(&picker), Some(32));
    // The keys also work through the date field's `key`, as a caller that routes all keys to an
    // open picker would send them.
    let out = picker.key(
        &KeyName::Down,
        plain(),
        R,
        AREA,
        today(),
        &Labels::english(),
    );
    assert_eq!(out, Outcome::Redraw);
    assert_eq!(highlighted(&picker), Some(33));
    assert_eq!(picker.time_key(&KeyName::Enter, plain()), Outcome::Changed);
    assert_eq!(picker.time(), Some(t(8, 0)));
    assert!(!picker.is_open());
    // Escape closes with nothing changed.
    picker.time_key_in(&KeyName::Space, plain(), R);
    assert!(picker.time_list_open());
    picker.time_key(&KeyName::Down, plain());
    assert_eq!(picker.time_key(&KeyName::Escape, plain()), Outcome::Closed);
    assert!(!picker.is_open());
    assert_eq!(picker.time(), Some(t(8, 0)));
    // Alt+Down opens, Home and End go to the ends and stop there.
    assert_eq!(
        picker.time_key_in(&KeyName::Down, alt(), R),
        Outcome::Opened
    );
    picker.time_key(&KeyName::Home, plain());
    assert_eq!(highlighted(&picker), Some(0));
    picker.time_key(&KeyName::Up, plain());
    assert_eq!(highlighted(&picker), Some(0));
    picker.time_key(&KeyName::End, plain());
    assert_eq!(highlighted(&picker), Some(96));
    picker.time_key(&KeyName::Down, plain());
    assert_eq!(highlighted(&picker), Some(96));
    // A letter and a key with Ctrl are not the list's; Tab closes and is the caller's.
    assert_eq!(
        picker.time_key(&KeyName::Char('x'), plain()),
        Outcome::Unused
    );
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    assert_eq!(picker.time_key(&KeyName::Up, ctrl), Outcome::Unused);
    assert!(picker.time_list_open());
    assert_eq!(picker.time_key(&KeyName::Tab, plain()), Outcome::Unused);
    assert!(!picker.is_open());
    assert_eq!(picker.time(), Some(t(8, 0)));
}

#[test]
fn presses_away_from_the_list_close_it_and_only_those_off_the_picker_go_on() {
    let labels = Labels::english();
    let mut picker = with_time(9, 30, full());
    open(&mut picker);
    let c = cell(&picker);
    assert_eq!(
        picker.press(R, AREA, c.cx(), c.cy(), today(), &labels),
        Outcome::Closed
    );
    assert!(!picker.is_open());
    open(&mut picker);
    let (date_r, _) = picker.parts(R);
    assert_eq!(
        picker.press(R, AREA, date_r.x + 20.0, date_r.cy(), today(), &labels),
        Outcome::Closed
    );
    open(&mut picker);
    assert_eq!(
        picker.press(R, AREA, 590.0, 10.0, today(), &labels),
        Outcome::ClosedOutside
    );
    assert!(!picker.is_open());
    assert_eq!(picker.time(), Some(t(9, 30)));
}

#[test]
fn the_pointer_moves_the_highlight_and_the_wheel_scrolls_the_list() {
    let mut picker = with_time(9, 30, full());
    open(&mut picker);
    let (before, scroll) = {
        let m = picker.time_menu().unwrap();
        (highlighted(&picker), m.scroll())
    };
    let row = picker.time_menu().unwrap().row_rect(1 + 37);
    assert!(picker.time_list_pointer(row.cx(), row.cy()));
    assert_ne!(highlighted(&picker), before);
    assert_eq!(highlighted(&picker), Some(38));
    assert!(!picker.time_list_pointer(row.cx(), row.cy()));
    let m = picker.time_menu().unwrap().rect();
    assert!(picker.time_list_wheel(m.cx(), m.cy(), 60.0));
    assert!(picker.time_menu().unwrap().scroll() > scroll);
    assert!(!picker.time_list_wheel(1.0, 1.0, 60.0));
    // Closed, they do nothing.
    picker.close();
    assert!(!picker.time_list_pointer(row.cx(), row.cy()));
    assert!(!picker.time_list_wheel(m.cx(), m.cy(), 10.0));
}

#[test]
fn a_twelve_hour_clock_formats_the_field_and_the_rows() {
    let list = TimeList::new().with_twelve_hour(true);
    assert!(list.twelve_hour());
    let cases = [
        ((0, 0), "12:00 AM"),
        ((0, 5), "12:05 AM"),
        ((9, 30), "9:30 AM"),
        ((11, 59), "11:59 AM"),
        ((12, 0), "12:00 PM"),
        ((13, 45), "1:45 PM"),
        ((23, 59), "11:59 PM"),
    ];
    for ((h, m), want) in cases {
        assert_eq!(list.format(t(h, m)), want);
    }
    assert_eq!(TimeList::new().format(t(9, 30)), "09:30");
    assert_eq!(TimeList::new().format(t(0, 5)), "00:05");
    let words = TimeList::new()
        .with_twelve_hour(true)
        .with_suffixes("vorm.", "nachm.");
    assert_eq!(words.format(t(9, 30)), "9:30 vorm.");
    assert_eq!(words.format(t(15, 0)), "3:00 nachm.");
    // The open list shows the rows so.
    let mut picker = with_time(13, 45, list.with_no_time_row("No time"));
    open(&mut picker);
    let menu = picker.time_menu().unwrap();
    assert_eq!(menu.items[1].label, "12:00 AM");
    assert_eq!(menu.items[menu.hover.unwrap()].label, "1:45 PM");
    assert_eq!(menu.items.last().unwrap().label, "11:45 PM");
}

#[test]
fn a_time_is_added_with_the_link_and_taken_away_with_the_no_time_row() {
    let labels = Labels::english();
    let mut picker = date_only(full());
    picker.set_now(t(14, 10));
    let (date_r, link) = picker.parts(R);
    let link = link.expect("the link has a place");
    assert_eq!(link.w, TIME_LIST_W);
    assert_eq!(date_r.right() + TIME_GAP, link.x);
    assert_eq!(picker.time(), None);
    // Pressing the link adds a time, tells the caller it changed and opens the list.
    assert_eq!(
        picker.press(R, AREA, link.cx(), link.cy(), today(), &labels),
        Outcome::Changed
    );
    assert_eq!(picker.time(), Some(t(14, 15)));
    assert!(picker.time_list_open());
    // Escape keeps the time that was added.
    picker.time_key(&KeyName::Escape, plain());
    assert_eq!(picker.time(), Some(t(14, 15)));
    assert_eq!(picker.parts(R).1.unwrap().w, TIME_LIST_W);
    // The "No time" row takes it away: the first row, reached with Home.
    picker.time_key_in(&KeyName::Enter, plain(), R);
    drawn(&LIGHT, &mut picker, Look::default(), 1.0);
    assert_eq!(picker.time_menu().unwrap().items[0].label, "No time");
    picker.time_key(&KeyName::Home, plain());
    assert_eq!(picker.time_key(&KeyName::Enter, plain()), Outcome::Changed);
    assert_eq!(picker.time(), None);
    assert!(!picker.is_open());
    // The link is back, in the same place, and works again, also by key.
    assert_eq!(picker.parts(R), (date_r, Some(link)));
    assert_eq!(
        picker.time_key_in(&KeyName::Enter, plain(), R),
        Outcome::Changed
    );
    assert_eq!(picker.time(), Some(t(14, 15)));
    // And a click on the "No time" row does the same.
    drawn(&LIGHT, &mut picker, Look::default(), 1.0);
    // The list opens with its highlighted row at the foot of the view: scroll back to the top.
    let m = picker.time_menu().unwrap().rect();
    assert!(picker.time_list_wheel(m.cx(), m.cy(), -10_000.0));
    let row = picker.time_menu().unwrap().row_rect(0);
    assert_eq!(
        picker.press(R, AREA, row.cx(), row.cy(), today(), &labels),
        Outcome::Changed
    );
    assert_eq!(picker.time(), None);
}

#[test]
fn without_a_link_a_picker_with_no_time_has_no_time_field_and_without_the_row_no_such_row() {
    let mut picker = date_only(TimeList::new());
    assert_eq!(picker.parts(R), (R, None));
    assert!(!picker.open_time_list(R));
    assert_eq!(
        picker.time_key_in(&KeyName::Enter, plain(), R),
        Outcome::Unused
    );
    picker.set_time(Some(t(9, 0)));
    open(&mut picker);
    let menu = picker.time_menu().unwrap();
    assert_eq!(menu.items.len(), 96);
    assert_eq!(menu.items[0].label, "00:00");
    assert!(!menu.items[0].separator_before);
    assert_eq!(
        highlighted(&picker).map(|k| menu.items[k].label.as_str()),
        Some("09:00")
    );
    // Setting the time away closes the list.
    picker.set_time(None);
    assert!(!picker.is_open());
}

#[test]
fn typing_on_the_closed_field_works_as_before() {
    let mut picker = with_time(8, 30, full());
    for c in ['1', '4'] {
        assert_eq!(
            picker.time_key(&KeyName::Char(c), plain()),
            Outcome::Changed
        );
    }
    assert_eq!(picker.time(), Some(t(14, 30)));
    assert_eq!(picker.time_part(), TimePart::Minute);
    assert_eq!(picker.time_key(&KeyName::Up, plain()), Outcome::Changed);
    assert_eq!(picker.time(), Some(t(14, 31)));
    picker.time_key(&KeyName::Left, plain());
    assert_eq!(picker.time_key(&KeyName::Down, plain()), Outcome::Changed);
    assert_eq!(picker.time(), Some(t(13, 31)));
    assert!(!picker.is_open());
    // The list highlights what was typed.
    open(&mut picker);
    let menu = picker.time_menu().unwrap();
    assert_eq!(menu.items[highlighted(&picker).unwrap()].label, "13:45");
    // `time_key_in` is `time_key` for the keys that do not open the list.
    picker.close();
    assert_eq!(
        picker.time_key_in(&KeyName::Up, plain(), R),
        Outcome::Changed
    );
    assert_eq!(picker.time(), Some(t(14, 31)));
}

#[test]
fn the_calendar_and_the_list_are_never_open_together() {
    let labels = Labels::english();
    let mut picker = with_time(9, 30, full());
    let (date_r, _) = picker.parts(R);
    open(&mut picker);
    picker.close();
    assert_eq!(
        picker.press(R, AREA, date_r.x + 20.0, date_r.cy(), today(), &labels),
        Outcome::Opened
    );
    assert!(picker.calendar().is_some());
    assert!(picker.open_time_list(R));
    assert!(picker.calendar().is_none() && picker.time_list_open());
    picker.open(R, AREA, today());
    assert!(picker.calendar().is_some() && !picker.time_list_open());
    picker.set_date(None);
    assert!(!picker.is_open());
}

#[test]
fn the_time_field_looks_like_a_dropdown_field() {
    for pal in [&LIGHT, &DARK] {
        let mut picker = with_time(9, 30, full());
        let b = drawn(pal, &mut picker, Look::default(), 1.0);
        let c = cell(&picker);
        // The same text in a drop-down, drawn at the same place.
        let dd = Dropdown::new([(0, "09:30")], 0);
        let mut bmp = Bitmap::new(AREA.w as u32, AREA.h as u32);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.fill(AREA, pal.page);
            draw_dropdown(&mut p, pal, c, &dd, crate::dropdown::Look::default());
        }
        for y in (c.y as u32)..(c.bottom() as u32) {
            for x in (c.x as u32)..(c.right() as u32) {
                assert_eq!(
                    px(&b, x as f32, y as f32),
                    px(&bmp, x as f32, y as f32),
                    "({x}, {y})"
                );
            }
        }
        // Open, it has the hover look a drop-down's field has.
        let mut open = with_time(9, 30, full());
        open.open_time_list(R);
        let o = drawn(pal, &mut open, Look::default(), 1.0);
        let hot = Dropdown::new([(0, "09:30")], 0);
        let mut hot_dd = hot;
        hot_dd.open_menu(c);
        let mut bmp = Bitmap::new(AREA.w as u32, AREA.h as u32);
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.fill(AREA, pal.page);
            draw_dropdown(&mut p, pal, c, &hot_dd, crate::dropdown::Look::default());
        }
        assert_eq!(px(&o, c.x + 2.0, c.cy()), px(&bmp, c.x + 2.0, c.cy()));
        assert_eq!(
            px(&o, c.x + 40.0, c.y + 1.0),
            px(&bmp, c.x + 40.0, c.y + 1.0)
        );
    }
}

#[test]
fn the_link_is_drawn_in_the_accent_and_the_focused_part_is_marked() {
    for pal in [&LIGHT, &DARK] {
        let mut linked = date_only(full());
        let b = drawn(pal, &mut linked, Look::default(), 1.0);
        let c = cell(&linked);
        let near = |c: [u8; 3]| (0..3).all(|i| c[i].abs_diff(pal.accent[i]) < 40);
        let mut seen = false;
        for y in (c.y as u32)..(c.bottom() as u32) {
            for x in (c.x as u32)..(c.right() as u32) {
                seen |= near(px(&b, x as f32, y as f32));
            }
        }
        assert!(seen, "no accent pixel where the link is");
        // Nothing of the link where the cell would be without the list's link.
        let bare = drawn(pal, &mut date_only(TimeList::new()), Look::default(), 1.0);
        assert_ne!(b.pixels, bare.pixels);
        // Focus: the chosen part has a fill that the other part has not.
        let mut picker = with_time(9, 30, full());
        let rest = drawn(pal, &mut picker, Look::default(), 1.0);
        let focus = Look {
            time_focused: true,
            ..Look::default()
        };
        let hours = drawn(pal, &mut picker, focus, 1.0);
        picker.time_key(&KeyName::Right, plain());
        let minutes = drawn(pal, &mut picker, focus, 1.0);
        assert_ne!(rest.pixels, hours.pixels);
        assert_ne!(hours.pixels, minutes.pixels);
        let c = cell(&picker);
        let (x0, y) = (c.x + 12.0, c.cy() - 7.0);
        assert_ne!(px(&hours, x0, y), px(&rest, x0, y));
        assert_eq!(px(&minutes, x0, y), px(&rest, x0, y));
        // Disabled, nothing is marked.
        let off = Look {
            time_focused: true,
            disabled: true,
            ..Look::default()
        };
        let dim = drawn(pal, &mut picker, off, 1.0);
        assert_eq!(px(&dim, x0, y), px(&dim, x0 - 1.0, y));
    }
}

/// The picker's drawing and answers before the time list existed, frozen: a picker that is not
/// given a [`TimeList`] must still draw and answer as this does.
mod unchanged {
    use super::*;

    pub fn draw_old(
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
            focused: look.date_focused || picker.is_open(),
            disabled: look.disabled,
            pressed_clear: picker.field.clear_held(),
            high_contrast: look.high_contrast,
            ..field::Look::default()
        };
        field::draw(p, pal, date_r, &mut picker.field, field_look, false);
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
}

#[test]
fn a_picker_without_a_time_list_draws_pixel_for_pixel_as_before() {
    let labels = Labels::english();
    let looks = [
        Look::default(),
        Look {
            time_focused: true,
            ring: true,
            ..Look::default()
        },
        Look {
            date_focused: true,
            ring: true,
            ..Look::default()
        },
        Look {
            disabled: true,
            ..Look::default()
        },
    ];
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            for look in looks {
                for time in [None, Some(t(8, 5)), Some(t(23, 59))] {
                    for date in [None, Some(d(2026, 11, 12))] {
                        for hours in [true, false] {
                            let make = || {
                                let mut pk = DatePicker::new(date);
                                if let Some(tm) = time {
                                    pk = pk.with_time(tm);
                                }
                                if !hours {
                                    pk.time_key(&KeyName::Right, plain());
                                }
                                pk
                            };
                            let mut new = make();
                            let b = drawn(pal, &mut new, look, scale);
                            let mut old = make();
                            let mut bmp =
                                Bitmap::new((AREA.w * scale) as u32, (AREA.h * scale) as u32);
                            let mut gfx = Gfx::new();
                            {
                                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                                p.fill(AREA, pal.page);
                                unchanged::draw_old(&mut p, pal, R, &mut old, &labels, look);
                            }
                            assert!(b.pixels == bmp.pixels, "{time:?} {date:?} {look:?} {scale}");
                        }
                    }
                }
            }
        }
    }
    // And with a calendar open, the popup is the same one.
    let mut open = DatePicker::new(Some(d(2026, 11, 12))).with_time(t(9, 0));
    open.open(R, AREA, today());
    let b = drawn(&LIGHT, &mut open, Look::default(), 1.0);
    let mut bmp = Bitmap::new(AREA.w as u32, AREA.h as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(AREA, LIGHT.page);
        unchanged::draw_old(&mut p, &LIGHT, R, &mut open, &labels, Look::default());
        draw_popup(&mut p, &LIGHT, &open, &labels, today(), None, false);
    }
    assert!(b.pixels == bmp.pixels);
}

#[test]
fn a_picker_without_a_time_list_lays_out_and_answers_as_before() {
    let labels = Labels::english();
    // Layout: the time field is TIME_W wide, only when there is a time.
    let bare = DatePicker::new(None);
    assert_eq!(bare.parts(R), (R, None));
    let timed = DatePicker::new(None).with_time(t(8, 30));
    let (date_r, c) = timed.parts(R);
    let c = c.unwrap();
    assert_eq!((c.w, date_r.right() + TIME_GAP), (TIME_W, c.x));
    assert!(bare.time_list().is_none() && !bare.time_list_open() && bare.time_menu().is_none());
    // Answers, in the order a caller would send them.
    let mut picker = DatePicker::new(Some(d(2026, 11, 12))).with_time(t(8, 30));
    assert_eq!(
        picker.press(R, AREA, c.right() - 5.0, c.cy(), today(), &labels),
        Outcome::Redraw
    );
    assert_eq!(picker.time_part(), TimePart::Minute);
    assert!(!picker.is_open());
    // Enter on the time field is not a key it takes, with or without the new method.
    assert_eq!(picker.time_key(&KeyName::Enter, plain()), Outcome::Unused);
    assert_eq!(
        picker.time_key_in(&KeyName::Enter, plain(), R),
        Outcome::Unused
    );
    assert_eq!(
        picker.time_key_in(&KeyName::Down, alt(), R),
        Outcome::Unused
    );
    assert_eq!(picker.time_key(&KeyName::Up, plain()), Outcome::Changed);
    assert_eq!(picker.time(), Some(t(8, 31)));
    assert!(!picker.open_time_list(R));
    let (date_r, _) = picker.parts(R);
    assert_eq!(
        picker.press(R, AREA, date_r.x + 20.0, date_r.cy(), today(), &labels),
        Outcome::Opened
    );
    assert!(picker.calendar().is_some() && picker.is_open() && !picker.time_list_open());
    assert_eq!(
        picker.key(&KeyName::Escape, plain(), R, AREA, today(), &labels),
        Outcome::Closed
    );
    assert_eq!(
        picker.press(R, AREA, 590.0, 400.0, today(), &labels),
        Outcome::Unused
    );
    // A date-only picker has no time cell to press and no time key.
    let mut date_only = DatePicker::new(None);
    assert_eq!(date_only.time_key(&KeyName::Up, plain()), Outcome::Unused);
    assert_eq!(
        date_only.press(R, AREA, R.right() - 5.0, R.cy(), today(), &labels),
        Outcome::Opened
    );
}

#[test]
fn the_step_is_a_parameter_and_nonsense_steps_are_taken_as_something_sane() {
    assert_eq!(TimeList::new().step(), DEFAULT_STEP);
    assert_eq!(TimeList::default(), TimeList::new());
    assert_eq!(TimeList::new().with_step(0).step(), 15);
    assert_eq!(TimeList::new().with_step(u16::MAX).step(), MAX_STEP);
    assert_eq!(TimeList::new().with_step(30).rows(), 48);
    assert_eq!(TimeList::new().with_step(720).rows(), 2);
    assert_eq!(TimeList::new().with_step(1).rows(), 1440);
    let mut picker = with_time(9, 30, TimeList::new().with_step(30));
    open(&mut picker);
    let menu = picker.time_menu().unwrap();
    assert_eq!(menu.items.len(), 48);
    assert_eq!(menu.items[highlighted(&picker).unwrap()].label, "09:30");
    // Every minute is a row: a list of 1440 opens and picks.
    let mut fine = with_time(9, 31, TimeList::new().with_step(1));
    open(&mut fine);
    assert_eq!(fine.time_menu().unwrap().items.len(), 1440);
    assert_eq!(fine.time_key(&KeyName::Down, plain()), Outcome::Redraw);
    assert_eq!(fine.time_key(&KeyName::Enter, plain()), Outcome::Changed);
    assert_eq!(fine.time(), Some(t(9, 32)));
}

#[test]
fn nonsense_input_does_not_panic_and_leaves_the_picker_whole() {
    let labels = Labels::english();
    let nasty = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1.0e9,
        1.0e9,
        0.0,
    ];
    for &a in &nasty {
        for &b in &nasty {
            let r = Rect::new(a, b, a, b);
            let mut picker = date_only(full());
            let _ = picker.parts(r);
            let _ = picker.open_time_list(r);
            let _ = picker.press(r, AREA, a, b, today(), &labels);
            let _ = picker.time_key_in(&KeyName::Enter, plain(), r);
            let mut picker = with_time(9, 30, full());
            let _ = picker.open_time_list(r);
            let _ = picker.time_list_pointer(a, b);
            let _ = picker.time_list_wheel(a, b, a);
            let _ = picker.press(r, AREA, a, b, today(), &labels);
            let _ = picker.press(R, AREA, a, b, today(), &labels);
            picker.close();
            picker.open_time_list(R);
            drawn(&LIGHT, &mut picker, Look::default(), 1.0);
            let _ = picker.press(R, AREA, a, b, today(), &labels);
            picker.open_time_list(R);
            let _ = picker.time_list_wheel(a, b, 10.0);
            let _ = picker.time_list_pointer(a, b);
            let mut bmp = Bitmap::new(300, 100);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            draw_time_list(&mut p, &LIGHT, &mut picker, r);
        }
    }
    // Empty words, a long link, and a list with no rows' worth of area.
    let list = TimeList::new()
        .with_add_link("")
        .with_no_time_row("")
        .with_suffixes("", "")
        .with_twelve_hour(true);
    let mut picker = date_only(list);
    picker.set_now(t(23, 59));
    picker.open_or_add(R);
    drawn(&LIGHT, &mut picker, Look::default(), 1.0);
    picker.set_time(None);
    let long = "A very long text for the link that has to be cut short ".repeat(5);
    let mut picker = date_only(full().with_add_link(long));
    drawn(&DARK, &mut picker, Look::default(), 1.5);
    let mut bmp = Bitmap::new(30, 30);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let mut open = with_time(1, 1, full());
    open.open_time_list(R);
    draw_time_list(&mut p, &LIGHT, &mut open, Rect::new(0.0, 0.0, 0.0, 0.0));
    draw_time_list(
        &mut p,
        &LIGHT,
        &mut open,
        Rect::new(0.0, 0.0, f32::NAN, 5.0),
    );
    // A closed picker draws no list.
    draw_time_list(&mut p, &LIGHT, &mut with_time(1, 1, full()), AREA);
    // A time past the end of the rows and an id past the end give nothing.
    assert_eq!(TimeList::new().time_of(96), None);
    assert_eq!(TimeList::new().time_of(usize::MAX), None);
}

#[test]
fn pseudo_random_presses_and_keys_keep_the_picker_in_a_valid_state() {
    let labels = Labels::english();
    let keys = [
        KeyName::Up,
        KeyName::Down,
        KeyName::Left,
        KeyName::Right,
        KeyName::Home,
        KeyName::End,
        KeyName::PageUp,
        KeyName::PageDown,
        KeyName::Enter,
        KeyName::Space,
        KeyName::Escape,
        KeyName::Tab,
        KeyName::Char('1'),
        KeyName::Char('9'),
        KeyName::Char('x'),
    ];
    for (seed, list) in [
        (7u64, full()),
        (99, full().with_twelve_hour(true).with_step(10)),
    ] {
        let mut s = seed;
        let mut next = move |n: u64| {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (s >> 33) % n
        };
        let mut picker = date_only(list.clone());
        for step in 0..3000 {
            match next(6) {
                0 => {
                    let key = &keys[next(keys.len() as u64) as usize];
                    let mods = Mods {
                        alt: next(8) == 0,
                        shift: next(8) == 0,
                        ..Mods::default()
                    };
                    picker.time_key_in(key, mods, R);
                }
                1 => {
                    let key = &keys[next(keys.len() as u64) as usize];
                    picker.key(key, plain(), R, AREA, today(), &labels);
                }
                2 => {
                    let (x, y) = (next(620) as f32, next(260) as f32);
                    picker.press(R, AREA, x, y, today(), &labels);
                }
                3 => {
                    let (x, y) = (next(620) as f32, next(500) as f32);
                    picker.time_list_pointer(x, y);
                    picker.time_list_wheel(x, y, next(200) as f32 - 100.0);
                }
                4 => {
                    drawn(&LIGHT, &mut picker, Look::default(), 1.0);
                }
                _ => picker.set_now(t(next(24) as u8, next(60) as u8)),
            }
            if picker.time_list_open() {
                assert!(picker.calendar().is_none(), "step {step}");
                assert!(picker.is_open());
                let menu = picker.time_menu().unwrap();
                assert!(menu.hover.is_none_or(|h| h < menu.items.len()));
                // An open list always belongs to a picker that has a time.
                assert!(picker.time().is_some());
            }
            if let Some(tm) = picker.time() {
                assert!(tm.hour() < 24 && tm.minute() < 60);
            }
        }
    }
}

/// The sheet: a picker with its list open, a date-only picker with the link, and a 12-hour one
/// with its list open, in one palette each, at scale 1 and 1.5.
#[test]
#[ignore]
fn datepicker_time_list_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    let labels = Labels::english();
    for (pal, name) in [(&LIGHT, "light"), (&DARK, "dark")] {
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            let (w, h) = (720.0, 360.0);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            let area = Rect::new(0.0, 0.0, w, h);
            p.fill(area, pal.page);
            let focus = Look {
                time_focused: true,
                ring: true,
                ..Look::default()
            };
            // The list, open, on a timed picker (a time off the rows, so it is not ticked).
            let ra = Rect::new(16.0, 16.0, 290.0, field::HEIGHT);
            let mut a = with_time(9, 30, full());
            a.open_time_list(ra);
            draw(&mut p, pal, ra, &mut a, &labels, focus);
            // Date-only, with the link, and the same with the keyboard on it.
            let rb = Rect::new(420.0, 16.0, 290.0, field::HEIGHT);
            let mut b = date_only(full());
            draw(&mut p, pal, rb, &mut b, &labels, Look::default());
            let rb2 = Rect::new(420.0, 62.0, 290.0, field::HEIGHT);
            let mut b2 = date_only(full());
            draw(&mut p, pal, rb2, &mut b2, &labels, focus);
            // A 12-hour picker: closed beside the link, and one with its list open lower down.
            let rc = Rect::new(420.0, 108.0, 290.0, field::HEIGHT);
            let twelve = || full().with_twelve_hour(true);
            let mut c = DatePicker::new(Some(d(2026, 11, 30))).with_time(t(15, 45));
            c = c.with_time_list(twelve());
            draw(&mut p, pal, rc, &mut c, &labels, focus);
            let rd = Rect::new(420.0, 154.0, 290.0, field::HEIGHT);
            let mut dd = DatePicker::new(Some(d(2026, 11, 30)))
                .with_time(t(8, 5))
                .with_time_list(twelve());
            dd.open_time_list(rd);
            draw(&mut p, pal, rd, &mut dd, &labels, Look::default());
            // The lists last, over everything: the second one over the first's column.
            draw_time_list(&mut p, pal, &mut a, area);
            draw_time_list(&mut p, pal, &mut dd, area);
            bmp.write_png(&out.join(format!("datepicker-time-list-{name}{suffix}.png")))
                .unwrap();
        }
    }
}

#[test]
fn replacing_the_list_settings_closes_an_open_list_so_a_row_commits_what_it_shows() {
    let mut picker = with_time(9, 0, full().with_step(15));
    open(&mut picker);
    assert!(picker.time_list_open());
    let picker = picker.with_time_list(full().with_step(30));
    assert!(!picker.time_list_open(), "the old rows are gone");
    // Opened again, every row commits the time it shows.
    let mut picker = picker;
    open(&mut picker);
    let items = picker.time_menu().unwrap().items.clone();
    for (i, item) in items.iter().enumerate().skip(1) {
        let mut p = with_time(9, 0, full().with_step(30));
        open(&mut p);
        let row = p.time_menu().unwrap().row_rect(i);
        p.press(R, AREA, row.cx(), row.cy(), today(), &Labels::english());
        let shown = p.time().map(|t| p.time_list().unwrap().format(t));
        if p.time() != Some(t(9, 0)) {
            assert_eq!(shown.as_deref(), Some(item.label.as_str()));
        }
    }
}

#[test]
fn setting_another_time_closes_an_open_list_and_the_same_time_keeps_it() {
    let mut picker = with_time(9, 0, full());
    open(&mut picker);
    picker.set_time(Some(t(9, 0)));
    assert!(picker.time_list_open(), "the same time changes nothing");
    picker.set_time(Some(t(14, 30)));
    assert!(!picker.time_list_open());
    // Enter cannot restore the old time from a list that is gone.
    assert_eq!(picker.time(), Some(t(14, 30)));
    open(&mut picker);
    assert_eq!(highlighted(&picker), Some(1 + 14 * 4 + 2));
}

#[test]
fn add_a_time_in_a_rectangle_with_no_room_changes_nothing() {
    let none = Rect::new(20.0, 20.0, 0.0, 0.0);
    let mut picker = date_only(full());
    picker.set_now(t(9, 5));
    assert_eq!(
        picker.time_key_in(&KeyName::Enter, plain(), none),
        Outcome::Unused
    );
    assert_eq!(picker.time(), None);
    assert!(!picker.time_list_open());
    // The same call in a real rectangle still adds the time and opens the list.
    assert_eq!(
        picker.time_key_in(&KeyName::Enter, plain(), R),
        Outcome::Changed
    );
    assert!(picker.time().is_some());
    assert!(picker.time_list_open());
}

// ---- the caller-set width of the time list's cell ----

fn sized(w: f32) -> DatePicker {
    with_time(9, 30, full()).with_time_cell_width(w)
}

fn same_pixels(a: &Bitmap, b: &Bitmap) -> bool {
    a.width == b.width && a.pixels == b.pixels
}

/// Whether any pixel of the 16 px band around the cell's middle, between `x0` and `x1`, is not
/// the field's fill.
fn inked(b: &Bitmap, c: Rect, x0: f32, x1: f32) -> bool {
    (x0 as u32..x1 as u32)
        .any(|x| (0..16).any(|dy| px(b, x as f32, c.cy() - 8.0 + dy as f32) != LIGHT.field))
}

#[test]
fn a_picker_never_given_a_width_keeps_the_default_cell_in_layout_and_pixels() {
    let plain_picker = with_time(9, 30, full());
    assert_eq!(plain_picker.time_cell_width(), None);
    assert_eq!(cell(&plain_picker).w, TIME_LIST_W);
    // The link's place too.
    assert_eq!(date_only(full()).parts(R).1.unwrap().w, TIME_LIST_W);
    // Asking for the default width draws the very same pixels as not asking, in both palettes
    // and with the keyboard on either part.
    for pal in [&LIGHT, &DARK] {
        for part in [TimePart::Hour, TimePart::Minute] {
            let look = Look {
                time_focused: true,
                ring: true,
                ..Look::default()
            };
            let mut a = with_time(9, 30, full());
            let mut b = with_time(9, 30, full()).with_time_cell_width(TIME_LIST_W);
            a.part = part;
            b.part = part;
            assert!(same_pixels(
                &drawn(pal, &mut a, look, 1.0),
                &drawn(pal, &mut b, look, 1.0)
            ));
        }
    }
}

#[test]
fn the_default_cell_still_draws_its_text_at_eleven_px() {
    let mut a = with_time(9, 30, full());
    let b = drawn(&LIGHT, &mut a, Look::default(), 1.0);
    let c = cell(&a);
    assert!(
        inked(&b, c, c.x + 11.0, c.x + 14.0),
        "the text begins at 11 px"
    );
    assert!(!inked(&b, c, c.x + 3.0, c.x + 10.0), "nothing before it");
}

#[test]
fn a_caller_width_sets_the_cell_and_the_date_field_takes_the_rest() {
    let picker = sized(76.0);
    assert_eq!(picker.time_cell_width(), Some(76.0));
    let (date_r, c) = picker.parts(R);
    let c = c.unwrap();
    assert_eq!(c.w, 76.0);
    assert_eq!(c.right(), R.right());
    assert_eq!(date_r.right() + TIME_GAP, c.x);
    assert_eq!(date_r.w, R.w - TIME_GAP - 76.0);
    // A wider one works the same way.
    assert_eq!(sized(150.0).parts(R).1.unwrap().w, 150.0);
    // The link's place has the width too, and a picker with no list has none to size.
    assert_eq!(
        date_only(full())
            .with_time_cell_width(76.0)
            .parts(R)
            .1
            .unwrap()
            .w,
        76.0
    );
    let no_list = DatePicker::new(None)
        .with_time(t(9, 0))
        .with_time_cell_width(90.0);
    assert_eq!(no_list.parts(R).1.unwrap().w, TIME_W);
    let none = DatePicker::new(None).with_time_cell_width(90.0);
    assert!(none.parts(R).1.is_none());
}

#[test]
fn a_width_below_the_least_is_raised_and_nonsense_is_ignored() {
    assert_eq!(sized(40.0).parts(R).1.unwrap().w, TIME_LIST_MIN_W);
    assert_eq!(sized(-5.0).parts(R).1.unwrap().w, TIME_LIST_MIN_W);
    assert_eq!(sized(0.0).time_cell_width(), Some(TIME_LIST_MIN_W));
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let p = sized(bad);
        assert_eq!(p.time_cell_width(), None);
        assert_eq!(p.parts(R).1.unwrap().w, TIME_LIST_W);
    }
    // A cell wider than the row leaves the date field no width, never a negative one.
    let narrow = Rect::new(0.0, 0.0, 60.0, field::HEIGHT);
    let (date_r, c) = sized(76.0).parts(narrow);
    assert!(date_r.w >= 0.0 && c.unwrap().w >= 0.0);
}

#[test]
fn a_press_hits_the_narrow_cell_and_misses_where_the_old_cell_reached() {
    let labels = Labels::english();
    let mut picker = sized(76.0);
    let c = cell(&picker);
    // 90 px from the right edge is inside the default cell (104) but outside a 76 px one.
    let x = R.right() - 90.0;
    assert!(x >= R.right() - TIME_LIST_W && x < c.x);
    picker.press(R, AREA, x, c.cy(), today(), &labels);
    assert!(
        !picker.time_list_open(),
        "the time list does not open there"
    );
    picker.close();
    // The edges of the cell open it.
    for x in [c.x + 0.5, c.right() - 0.5] {
        let mut p = sized(76.0);
        assert_eq!(
            p.press(R, AREA, x, c.cy(), today(), &labels),
            Outcome::Opened
        );
        assert!(p.time_list_open());
    }
    // And the default picker still opens there.
    let mut old = with_time(9, 30, full());
    assert_eq!(
        old.press(R, AREA, x, c.cy(), today(), &labels),
        Outcome::Opened
    );
}

#[test]
fn the_open_list_is_at_least_as_wide_as_the_narrow_cell_and_sits_under_it() {
    let mut picker = sized(76.0);
    open(&mut picker);
    let c = cell(&picker);
    let m = picker.time_menu().unwrap().rect();
    assert!(m.w >= 76.0 - 0.01);
    assert_eq!(m.x, c.x);
}

#[test]
fn every_24_hour_time_fits_the_cell_at_the_least_width() {
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(8, 8);
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let mut widest: f32 = 0.0;
    for h in 0..24u8 {
        for m in 0..60u8 {
            let s = TimeList::new().format(t(h, m));
            widest = widest.max(p.measure(Face::Ui, TEXT, &s));
        }
    }
    assert!(widest <= TIME_LIST_MIN_W - 32.0, "{widest}");
}

#[test]
fn the_narrow_cell_draws_the_text_three_px_further_left_and_keeps_the_arrow() {
    let mut narrow = sized(76.0);
    let b = drawn(&LIGHT, &mut narrow, Look::default(), 1.0);
    let c = cell(&narrow);
    assert!(inked(&b, c, c.x + 8.0, c.x + 11.0), "text starts at 8 px");
    assert!(
        inked(&b, c, c.right() - 20.0, c.right() - 10.0),
        "the arrow"
    );
}

#[test]
fn the_link_and_the_keyboard_highlight_work_in_a_narrow_cell() {
    let mut picker = date_only(full()).with_time_cell_width(76.0);
    picker.set_now(t(10, 0));
    let c = picker.parts(R).1.unwrap();
    let focus = Look {
        time_focused: true,
        ring: true,
        ..Look::default()
    };
    drawn(&LIGHT, &mut picker, focus, 1.0);
    assert_eq!(
        picker.press(R, AREA, c.cx(), c.cy(), today(), &Labels::english()),
        Outcome::Changed
    );
    assert!(picker.time().is_some());
    drawn(&DARK, &mut picker, focus, 1.5);
}

/// The sheet of the caller's cell width: the default beside 76 px in a 232 px row, the link, the
/// list open, and a 12-hour clock at 76 and 96. `cargo test -p mdshared-ui
/// datepicker_time_cell_sheet -- --ignored` writes `target/specimen/datepicker-time-cell-*.png`.
#[test]
#[ignore]
fn datepicker_time_cell_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    let labels = Labels::english();
    for (pal, name) in [(&LIGHT, "light"), (&DARK, "dark")] {
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            let (w, h) = (520.0, 440.0);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            let area = Rect::new(0.0, 0.0, w, h);
            p.fill(area, pal.page);
            for (x, y, list, width) in [
                (16.0, 16.0, full(), None),
                (16.0, 62.0, full(), Some(76.0)),
                (270.0, 16.0, full().with_twelve_hour(true), Some(76.0)),
                (270.0, 62.0, full().with_twelve_hour(true), Some(96.0)),
            ] {
                let r = Rect::new(x, y, 232.0, field::HEIGHT);
                let mut pk = with_time(9, 30, list);
                if let Some(w) = width {
                    pk = pk.with_time_cell_width(w);
                }
                draw(&mut p, pal, r, &mut pk, &labels, Look::default());
            }
            let rl = Rect::new(16.0, 108.0, 232.0, field::HEIGHT);
            let mut link = date_only(full()).with_time_cell_width(76.0);
            draw(&mut p, pal, rl, &mut link, &labels, Look::default());
            let ro = Rect::new(16.0, 154.0, 232.0, field::HEIGHT);
            let mut open_p = with_time(9, 30, full()).with_time_cell_width(76.0);
            open_p.open_time_list(ro);
            draw(&mut p, pal, ro, &mut open_p, &labels, Look::default());
            draw_time_list(&mut p, pal, &mut open_p, area);
            bmp.write_png(&out.join(format!("datepicker-time-cell-{name}{suffix}.png")))
                .unwrap();
        }
    }
}

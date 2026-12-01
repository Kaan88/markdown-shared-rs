//! Tests of the date picker. The sheet is `cargo test -p mdshared-ui datepicker_sheet --
//! --ignored`, which writes `target/specimen/datepicker.png` and `datepicker-150.png`.

use super::*;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

fn d(y: i32, m: u8, day: u8) -> Date {
    Date::new(y, m, day).unwrap()
}

const TODAY: (i32, u8, u8) = (2026, 11, 30);

fn today() -> Date {
    d(TODAY.0, TODAY.1, TODAY.2)
}

const R: Rect = Rect::new(20.0, 20.0, 240.0, field::HEIGHT);
const AREA: Rect = Rect::new(0.0, 0.0, 600.0, 500.0);

fn shift() -> Mods {
    Mods {
        shift: true,
        ..Mods::default()
    }
}

#[test]
fn the_six_weeks_start_on_the_labels_first_day_and_hold_the_whole_month() {
    let cal = Calendar::new(Some(d(2026, 11, 15)), today());
    for first in 0..8u8 {
        let days = cal.days(first);
        let want = if first < 7 { first } else { 0 };
        assert_eq!(days[0].weekday(), want, "first {first}");
        assert!(days[0] <= d(2026, 11, 1) && days[0] > d(2026, 10, 24));
        assert!(days.contains(&d(2026, 11, 30)));
        // A second way: each is the one before plus a day.
        for w in days.windows(2) {
            assert_eq!(w[1].days() - w[0].days(), 1);
        }
    }
    // 1 June 2026 is a Monday: with Monday first the month starts in the top row.
    assert_eq!(
        Calendar::new(Some(d(2026, 6, 3)), today()).days(0)[0],
        d(2026, 6, 1)
    );
}

#[test]
fn the_keys_move_the_cursor_and_the_month_follows() {
    let mut cal = Calendar::new(Some(d(2026, 11, 30)), today());
    assert_eq!(
        cal.key(&KeyName::Right, Mods::default(), 0),
        CalendarOutcome::Moved
    );
    assert_eq!(cal.cursor(), d(2026, 12, 1));
    assert_eq!(cal.shown(), d(2026, 12, 1));
    cal.key(&KeyName::Up, Mods::default(), 0);
    assert_eq!(cal.cursor(), d(2026, 11, 24));
    cal.key(&KeyName::Down, Mods::default(), 0);
    cal.key(&KeyName::Left, Mods::default(), 0);
    assert_eq!(cal.cursor(), d(2026, 11, 30));
    cal.key(&KeyName::PageDown, Mods::default(), 0);
    assert_eq!(cal.cursor(), d(2026, 12, 30));
    cal.key(&KeyName::PageUp, shift(), 0);
    assert_eq!(cal.cursor(), d(2025, 12, 30));
    // 2025-12-30 is a Tuesday: Home goes to Monday, or to Sunday when the week starts then.
    cal.key(&KeyName::Home, Mods::default(), 0);
    assert_eq!(cal.cursor(), d(2025, 12, 29));
    cal.key(&KeyName::End, Mods::default(), 0);
    assert_eq!(cal.cursor(), d(2026, 1, 4));
    cal.key(&KeyName::Home, Mods::default(), 6);
    assert_eq!(cal.cursor(), d(2026, 1, 4));
    assert_eq!(
        cal.key(&KeyName::Tab, Mods::default(), 0),
        CalendarOutcome::Unused
    );
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    assert_eq!(cal.key(&KeyName::Left, ctrl, 0), CalendarOutcome::Unused);
    assert_eq!(
        cal.key(&KeyName::Enter, Mods::default(), 0),
        CalendarOutcome::Picked(d(2026, 1, 4))
    );
    assert_eq!(cal.selected(), Some(d(2026, 1, 4)));
}

#[test]
fn pseudo_random_keys_keep_the_cursor_in_the_shown_month() {
    let mut cal = Calendar::new(None, today());
    let keys = [
        KeyName::Left,
        KeyName::Right,
        KeyName::Up,
        KeyName::Down,
        KeyName::PageUp,
        KeyName::PageDown,
        KeyName::Home,
        KeyName::End,
    ];
    let mut seed: u32 = 12345;
    for _ in 0..5000 {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let key = &keys[(seed >> 16) as usize % keys.len()];
        let mods = if seed & 1 == 0 {
            shift()
        } else {
            Mods::default()
        };
        cal.key(key, mods, (seed >> 8) as u8 % 7);
        assert_eq!(cal.shown(), cal.cursor().first_of_month());
        assert!(cal.days(0).contains(&cal.cursor()));
    }
}

#[test]
fn the_layout_hits_the_arrows_and_the_days() {
    let cal = Calendar::new(Some(d(2026, 11, 15)), today());
    let l = CalendarLayout::new(10.0, 10.0);
    let p = l.previous();
    let n = l.next();
    assert_eq!(l.hit(&cal, 0, p.cx(), p.cy()), Some(CalendarHit::Previous));
    assert_eq!(l.hit(&cal, 0, n.cx(), n.cy()), Some(CalendarHit::Next));
    assert_eq!(l.hit(&cal, 0, l.title().cx(), l.title().cy()), None);
    let days = cal.days(0);
    for i in [0, 6, 20, 41] {
        let r = l.day(i);
        assert_eq!(
            l.hit(&cal, 0, r.cx(), r.cy()),
            Some(CalendarHit::Day(days[i]))
        );
    }
    assert_eq!(l.hit(&cal, 0, f32::NAN, 20.0), None);
    assert_eq!(l.day(41).bottom(), l.rect.bottom());
    assert_eq!(l.weekday(6).right(), l.rect.right());
}

#[test]
fn a_press_on_the_field_opens_the_calendar_and_a_day_picks_and_closes() {
    let labels = Labels::english();
    let mut picker = DatePicker::new(Some(d(2026, 11, 15)));
    assert_eq!(
        picker.press(R, AREA, R.x + 60.0, R.cy(), today(), &labels),
        Outcome::Opened
    );
    assert!(picker.is_open());
    let f = picker.flyout().unwrap().rect();
    assert!(f.y >= R.bottom(), "the calendar opens below the field");
    let l = picker.calendar_layout().unwrap();
    // The arrow turns the month and keeps the calendar open.
    let n = l.next();
    assert_eq!(
        picker.press(R, AREA, n.cx(), n.cy(), today(), &labels),
        Outcome::Redraw
    );
    assert_eq!(picker.calendar().unwrap().shown(), d(2026, 12, 1));
    let cal = *picker.calendar().unwrap();
    let i = cal
        .days(0)
        .iter()
        .position(|&x| x == d(2026, 12, 24))
        .unwrap();
    let r = l.day(i);
    assert_eq!(
        picker.press(R, AREA, r.cx(), r.cy(), today(), &labels),
        Outcome::Changed
    );
    assert_eq!(picker.date(), Some(d(2026, 12, 24)));
    assert!(!picker.is_open());
}

#[test]
fn presses_away_close_the_calendar_and_only_those_off_the_picker_go_on() {
    let labels = Labels::english();
    let mut picker = DatePicker::new(None);
    picker.open(R, AREA, today());
    assert_eq!(picker.calendar().unwrap().cursor(), today());
    assert_eq!(
        picker.press(R, AREA, 590.0, 490.0, today(), &labels),
        Outcome::ClosedOutside
    );
    picker.open(R, AREA, today());
    assert_eq!(
        picker.press(R, AREA, R.x + 5.0, R.cy(), today(), &labels),
        Outcome::Closed
    );
    picker.open(R, AREA, today());
    assert_eq!(
        picker.press(R, AREA, f32::NAN, 1.0, today(), &labels),
        Outcome::Unused
    );
    assert!(picker.is_open());
    picker.close();
    assert_eq!(
        picker.press(R, AREA, 590.0, 490.0, today(), &labels),
        Outcome::Unused
    );
    assert_eq!(picker.date(), None);
}

#[test]
fn keys_open_move_pick_and_escape_closes_with_nothing_changed() {
    let labels = Labels::english();
    let mut picker = DatePicker::new(Some(d(2026, 11, 15)));
    let k =
        |p: &mut DatePicker, key: KeyName, mods: Mods| p.key(&key, mods, R, AREA, today(), &labels);
    assert_eq!(
        k(&mut picker, KeyName::Down, Mods::default()),
        Outcome::Unused
    );
    let alt = Mods {
        alt: true,
        ..Mods::default()
    };
    assert_eq!(k(&mut picker, KeyName::Down, alt), Outcome::Opened);
    assert_eq!(
        k(&mut picker, KeyName::Right, Mods::default()),
        Outcome::Redraw
    );
    assert_eq!(
        k(&mut picker, KeyName::Escape, Mods::default()),
        Outcome::Closed
    );
    assert_eq!(picker.date(), Some(d(2026, 11, 15)));
    assert_eq!(
        k(&mut picker, KeyName::Enter, Mods::default()),
        Outcome::Opened
    );
    k(&mut picker, KeyName::Right, Mods::default());
    assert_eq!(
        k(&mut picker, KeyName::Space, Mods::default()),
        Outcome::Changed
    );
    assert_eq!(picker.date(), Some(d(2026, 11, 16)));
    assert_eq!(
        k(&mut picker, KeyName::Tab, Mods::default()),
        Outcome::Unused
    );
}

#[test]
fn the_clear_button_empties_the_date_on_release() {
    let labels = Labels::english();
    let mut picker = DatePicker::new(Some(d(2026, 11, 15)));
    picker.sync_field(&labels);
    let c = picker.field.clear_rect(R).unwrap();
    assert_eq!(
        picker.press(R, AREA, c.cx(), c.cy(), today(), &labels),
        Outcome::Redraw
    );
    assert!(!picker.is_open());
    assert_eq!(picker.release(R, c.cx(), c.cy()), Outcome::Changed);
    assert_eq!(picker.date(), None);
    assert_eq!(picker.release(R, c.cx(), c.cy()), Outcome::Unused);
}

#[test]
fn the_time_field_steps_wraps_and_takes_two_digits() {
    let mut picker = DatePicker::new(None);
    assert_eq!(
        picker.time_key(&KeyName::Up, Mods::default()),
        Outcome::Unused
    );
    picker.set_time(Time::new(23, 58));
    assert_eq!(
        picker.time_key(&KeyName::Up, Mods::default()),
        Outcome::Changed
    );
    assert_eq!(picker.time(), Time::new(0, 58));
    picker.time_key(&KeyName::Down, Mods::default());
    assert_eq!(picker.time(), Time::new(23, 58));
    picker.time_key(&KeyName::Right, Mods::default());
    assert_eq!(picker.time_part(), TimePart::Minute);
    picker.time_key(&KeyName::Up, Mods::default());
    picker.time_key(&KeyName::Up, Mods::default());
    assert_eq!(picker.time(), Time::new(23, 0));
    picker.time_key(&KeyName::Left, Mods::default());
    for c in ['0', '9'] {
        picker.time_key(&KeyName::Char(c), Mods::default());
    }
    assert_eq!(picker.time(), Time::new(9, 0));
    assert_eq!(picker.time_part(), TimePart::Minute);
    // No minute starts with 7 (70 is past 59), so a 7 is taken alone.
    picker.time_key(&KeyName::Char('7'), Mods::default());
    assert_eq!(picker.time(), Time::new(9, 7));
    picker.time_key(&KeyName::Char('4'), Mods::default());
    picker.time_key(&KeyName::Char('5'), Mods::default());
    assert_eq!(picker.time(), Time::new(9, 45));
    // Hours: 2 waits, then 9 makes 29, which is no hour: the 9 is taken alone.
    picker.time_key(&KeyName::Left, Mods::default());
    picker.time_key(&KeyName::Char('2'), Mods::default());
    assert_eq!(picker.time(), Time::new(2, 45));
    picker.time_key(&KeyName::Char('9'), Mods::default());
    assert_eq!(picker.time(), Time::new(9, 45));
    assert_eq!(
        picker.time_key(&KeyName::Char('x'), Mods::default()),
        Outcome::Unused
    );
}

#[test]
fn a_press_on_the_time_field_chooses_its_half() {
    let labels = Labels::english();
    let mut picker = DatePicker::new(None).with_time(Time::new(8, 30).unwrap());
    let (date_r, t) = picker.parts(R);
    let t = t.unwrap();
    assert_eq!(t.w, TIME_W);
    assert_eq!(date_r.right() + TIME_GAP, t.x);
    picker.press(R, AREA, t.right() - 5.0, t.cy(), today(), &labels);
    assert_eq!(picker.time_part(), TimePart::Minute);
    picker.press(R, AREA, t.x + 5.0, t.cy(), today(), &labels);
    assert_eq!(picker.time_part(), TimePart::Hour);
    assert!(!picker.is_open());
}

#[test]
fn the_labels_name_months_in_order_and_survive_nonsense() {
    let mut l = Labels::english();
    assert_eq!(l.date_text(d(2026, 11, 30)), "30 November 2026");
    l.order = Order::MonthDayYear;
    assert_eq!(l.date_text(d(2026, 11, 30)), "November 30, 2026");
    l.order = Order::YearMonthDay;
    assert_eq!(l.date_text(d(2026, 1, 2)), "2026 January 2");
    assert_eq!(l.month(0), "");
    assert_eq!(l.month(13), "");
    assert_eq!(l.month_title(2026, 11), "November 2026");
    l.first_weekday = 200;
    assert_eq!(l.first(), 0);
    assert_eq!(Labels::default(), Labels::english());
}

fn drawn(
    pal: &Palette,
    picker: &mut DatePicker,
    labels: &Labels,
    look: Look,
    scale: f32,
) -> Bitmap {
    let mut bmp = Bitmap::new((600.0 * scale) as u32, (500.0 * scale) as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(AREA, pal.page);
        draw(&mut p, pal, R, picker, labels, look);
        draw_popup(&mut p, pal, picker, labels, today(), None, look.ring);
    }
    bmp
}

fn px(b: &Bitmap, x: f32, y: f32) -> [u8; 3] {
    let i = ((y as u32 * b.width + x as u32) * 4) as usize;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

#[test]
fn the_selected_day_takes_the_accent_and_today_a_ring_in_both_palettes() {
    let labels = Labels::english();
    for pal in [&LIGHT, &DARK] {
        let mut picker = DatePicker::new(Some(d(2026, 11, 10)));
        picker.open(R, AREA, today());
        let b = drawn(pal, &mut picker, &labels, Look::default(), 1.0);
        let l = picker.calendar_layout().unwrap();
        let days = picker.calendar().unwrap().days(0);
        let sel = l.day(days.iter().position(|&x| x == d(2026, 11, 10)).unwrap());
        // Just inside the round fill, away from the digits.
        assert_eq!(px(&b, sel.cx(), sel.y + 4.0), pal.accent);
        let t = l
            .day(days.iter().position(|&x| x == today()).unwrap())
            .inset(2.0);
        let near = |c: [u8; 3]| (0..3).all(|i| c[i].abs_diff(pal.accent[i]) < 48);
        let ring = (0..6).any(|k| near(px(&b, t.cx(), t.y + k as f32)));
        assert!(ring, "today has no ring");
        // A closed picker draws nothing where the calendar was.
        picker.close();
        let closed = drawn(pal, &mut picker, &labels, Look::default(), 1.0);
        assert_eq!(px(&closed, sel.cx(), sel.y + 4.0), pal.page);
    }
}

#[test]
fn the_time_field_draws_and_highlights_its_part_only_with_the_keyboard() {
    let labels = Labels::english();
    for pal in [&LIGHT, &DARK] {
        let mut picker = DatePicker::new(None).with_time(Time::new(8, 30).unwrap());
        let rest = drawn(pal, &mut picker, &labels, Look::default(), 1.0);
        let focused = Look {
            time_focused: true,
            ..Look::default()
        };
        let on = drawn(pal, &mut picker, &labels, focused, 1.0);
        assert_ne!(rest.pixels, on.pixels);
        let none = drawn(
            pal,
            &mut DatePicker::new(None),
            &labels,
            Look::default(),
            1.0,
        );
        assert_ne!(none.pixels, rest.pixels, "the time field drew nothing");
    }
}

/// The sheet: a closed picker with a time field and an open calendar with today and a
/// selected day, light beside dark, at scale 1 and 1.5.
#[test]
#[ignore]
fn datepicker_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    let labels = Labels::english();
    for (scale, file) in [(1.0, "datepicker.png"), (1.5, "datepicker-150.png")] {
        let (w, h) = (680.0, 380.0);
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (k, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
            let ox = k as f32 * w / 2.0;
            let half = Rect::new(ox, 0.0, w / 2.0, h);
            p.fill(half, pal.page);
            let r = Rect::new(ox + 16.0, 16.0, 300.0, field::HEIGHT);
            let mut picker =
                DatePicker::new(Some(d(2026, 11, 12))).with_time(Time::new(9, 5).unwrap());
            picker.open(r, half, today());
            picker.key(&KeyName::Right, Mods::default(), r, half, today(), &labels);
            let look = Look {
                date_focused: true,
                ring: true,
                ..Look::default()
            };
            draw(&mut p, pal, r, &mut picker, &labels, look);
            let l = picker.calendar_layout().unwrap();
            let hover = l.hit(
                picker.calendar().unwrap(),
                0,
                l.day(30).cx(),
                l.day(30).cy(),
            );
            draw_popup(&mut p, pal, &picker, &labels, today(), hover, true);
        }
        bmp.write_png(&out.join(file)).unwrap();
    }
}

#[test]
fn tab_closes_the_calendar_and_cancel_lets_go_of_a_held_clear_button() {
    let labels = Labels::english();
    let mut picker = DatePicker::new(Some(d(2026, 11, 15)));
    picker.open(R, AREA, today());
    assert_eq!(
        picker.key(&KeyName::Tab, Mods::default(), R, AREA, today(), &labels),
        Outcome::Unused
    );
    assert!(!picker.is_open());
    picker.sync_field(&labels);
    let c = picker.field.clear_rect(R).unwrap();
    picker.press(R, AREA, c.cx(), c.cy(), today(), &labels);
    assert!(picker.cancel());
    assert_eq!(picker.release(R, c.cx(), c.cy()), Outcome::Unused);
    assert_eq!(picker.date(), Some(d(2026, 11, 15)));
}

#[test]
fn the_calendar_stays_inside_the_range_of_dates_at_both_ends() {
    for at in [d(9999, 12, 31), d(1, 1, 1)] {
        let mut cal = Calendar::new(Some(at), today());
        for first in 0..7 {
            let days = cal.days(first);
            for w in days.windows(2) {
                assert_eq!(w[1].days() - w[0].days(), 1, "{at:?} first {first}");
            }
            assert_eq!(days[0].weekday(), first);
        }
        cal.key(&KeyName::PageDown, shift(), 0);
        cal.key(&KeyName::PageUp, shift(), 0);
        assert!(cal.days(6).windows(2).all(|w| w[1] > w[0]));
    }
}

#[test]
fn hours_twenty_to_twenty_three_take_two_digits() {
    for (second, hour) in [('0', 20), ('1', 21), ('2', 22), ('3', 23)] {
        let mut picker = DatePicker::new(None).with_time(Time::new(8, 30).unwrap());
        picker.time_key(&KeyName::Char('2'), Mods::default());
        picker.time_key(&KeyName::Char(second), Mods::default());
        assert_eq!(picker.time(), Time::new(hour, 30));
        assert_eq!(picker.time_part(), TimePart::Minute);
    }
}

/// On a Mac the Control key is `Mods::control`, not the primary modifier: a key with it is the
/// caller's, as one with Ctrl or Alt is, and moves nothing.
#[test]
fn a_key_with_the_macs_control_key_is_left_to_the_caller() {
    let control = Mods {
        control: true,
        ..Mods::default()
    };
    let mut cal = Calendar::new(Some(d(2026, 11, 30)), today());
    for key in [
        KeyName::Left,
        KeyName::Right,
        KeyName::Up,
        KeyName::Down,
        KeyName::PageUp,
        KeyName::PageDown,
        KeyName::Home,
        KeyName::End,
        KeyName::Enter,
    ] {
        assert_eq!(
            cal.key(&key, control, 0),
            CalendarOutcome::Unused,
            "{key:?}"
        );
    }
    assert_eq!(cal.cursor(), d(2026, 11, 30));
    let mut picker = DatePicker::new(None);
    picker.set_time(Time::new(23, 58));
    for key in [KeyName::Up, KeyName::Down, KeyName::Right, KeyName::Left] {
        assert_eq!(picker.time_key(&key, control), Outcome::Unused, "{key:?}");
    }
    assert_eq!(picker.time(), Time::new(23, 58));
    assert_eq!(picker.time_part(), TimePart::Hour);
}

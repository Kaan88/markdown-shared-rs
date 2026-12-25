//! Tests of the drop-down's two opt-ins: `reselect` (choosing the chosen option again is
//! reported like a change) and the placeholder (no option chosen yet). Above all that a
//! drop-down with neither draws and answers exactly as it did.
//!
//! The sheet: `cargo test -p mdshared-ui dropdown_reselect_sheet -- --ignored`, then open
//! target/specimen/dropdown-reselect.png and dropdown-reselect-150.png.

use super::*;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const FIELD: Rect = Rect::new(40.0, 30.0, 200.0, DROPDOWN_H);
const AREA: Rect = Rect::new(0.0, 0.0, 400.0, 300.0);
const PALETTES: [&Palette; 4] = [&LIGHT, &DARK, &HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK];
const NONE: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
    control: false,
};
const ALT: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: true,
    control: false,
};
const BLUE: Rgb = [30, 60, 220];

/// A reminder list: the last option opens a dialog, so it must be pickable twice.
fn reminder() -> Dropdown<u8> {
    Dropdown::new(
        [
            (0, "None"),
            (1, "5 minutes before"),
            (2, "1 day before"),
            (3, "Custom..."),
        ],
        3,
    )
}

fn place<T>(d: &mut Dropdown<T>) {
    let mut bmp = Bitmap::new(400, 300);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    draw_dropdown_menu(&mut p, &LIGHT, d, AREA);
}

fn open<T>(d: &mut Dropdown<T>) {
    assert_eq!(d.key(FIELD, &KeyName::Enter, NONE), Outcome::Opened);
    place(d);
}

fn click_row<T>(d: &mut Dropdown<T>, i: usize) -> Outcome {
    let r = d.menu().unwrap().row_rect(i);
    d.press(FIELD, r.cx(), r.cy());
    d.release(FIELD, r.cx(), r.cy())
}

// ---- reselect -----------------------------------------------------------------------------

#[test]
fn with_it_off_the_default_choosing_the_chosen_option_reports_nothing_as_before() {
    for mut d in [reminder(), reminder().reselect(false)] {
        assert!(!d.reselects());
        open(&mut d);
        assert_eq!(click_row(&mut d, 3), Outcome::Closed, "a click");
        open(&mut d);
        assert_eq!(
            d.key(FIELD, &KeyName::Enter, NONE),
            Outcome::Closed,
            "Enter"
        );
        open(&mut d);
        assert_eq!(
            d.key(FIELD, &KeyName::Space, NONE),
            Outcome::Closed,
            "Space"
        );
        open(&mut d);
        assert_eq!(d.key(FIELD, &KeyName::F(4), NONE), Outcome::Closed, "F4");
        assert_eq!(d.selected(), Some(3));
    }
}

#[test]
fn with_it_on_a_click_on_the_chosen_row_reports_its_index_and_closes() {
    let mut d = reminder().reselect(true);
    assert!(d.reselects());
    open(&mut d);
    assert_eq!(click_row(&mut d, 3), Outcome::Changed(3));
    assert!(!d.is_open());
    assert_eq!(d.selected(), Some(3));
    // Again, and a different row still reports as a change does.
    open(&mut d);
    assert_eq!(click_row(&mut d, 3), Outcome::Changed(3));
    open(&mut d);
    assert_eq!(click_row(&mut d, 0), Outcome::Changed(0));
    assert_eq!(d.selected(), Some(0));
}

#[test]
fn with_it_on_enter_space_f4_and_alt_arrows_in_the_open_list_re_pick() {
    for (k, m) in [
        (KeyName::Enter, NONE),
        (KeyName::Space, NONE),
        (KeyName::F(4), NONE),
        (KeyName::Down, ALT),
        (KeyName::Up, ALT),
    ] {
        let mut d = reminder().reselect(true);
        open(&mut d);
        assert_eq!(d.key(FIELD, &k, m), Outcome::Changed(3), "{k:?}");
        assert!(!d.is_open());
    }
}

#[test]
fn with_it_on_moving_the_highlight_away_and_back_still_picks_what_is_highlighted() {
    let mut d = reminder().reselect(true);
    open(&mut d);
    assert_eq!(d.key(FIELD, &KeyName::Up, NONE), Outcome::Redraw);
    assert_eq!(d.key(FIELD, &KeyName::Down, NONE), Outcome::Redraw);
    assert_eq!(d.key(FIELD, &KeyName::Enter, NONE), Outcome::Changed(3));
    open(&mut d);
    d.key(FIELD, &KeyName::Up, NONE);
    assert_eq!(d.key(FIELD, &KeyName::Enter, NONE), Outcome::Changed(2));
}

#[test]
fn with_it_on_escape_tab_and_a_press_outside_still_close_with_no_report() {
    let mut d = reminder().reselect(true);
    open(&mut d);
    assert_eq!(d.key(FIELD, &KeyName::Escape, NONE), Outcome::Closed);
    open(&mut d);
    assert_eq!(d.key(FIELD, &KeyName::Tab, NONE), Outcome::Closed);
    open(&mut d);
    assert_eq!(d.press(FIELD, 390.0, 290.0), Outcome::Closed);
    // A press on the chosen row with the release away from it chooses nothing.
    open(&mut d);
    let (a, b) = (d.menu().unwrap().row_rect(3), d.menu().unwrap().row_rect(0));
    d.press(FIELD, a.cx(), a.cy());
    assert_eq!(d.release(FIELD, b.cx(), b.cy()), Outcome::None);
    assert!(d.is_open());
}

#[test]
fn with_it_on_the_closed_keys_are_the_same_as_with_it_off() {
    let script = [
        KeyName::Up,
        KeyName::Up,
        KeyName::Home,
        KeyName::Up,
        KeyName::Down,
        KeyName::Right,
        KeyName::End,
        KeyName::Down,
        KeyName::Left,
        KeyName::Char('c'),
        KeyName::Char('n'),
        KeyName::Char('z'),
        KeyName::Escape,
        KeyName::Tab,
    ];
    let (mut off, mut on) = (reminder(), reminder().reselect(true));
    for k in &script {
        assert_eq!(
            off.key(FIELD, k, NONE),
            on.key(FIELD, k, NONE),
            "{k:?}: moving keys never re-pick"
        );
        assert_eq!(off.selected(), on.selected());
        assert!(!off.is_open() && !on.is_open());
    }
}

#[test]
fn with_it_on_a_random_run_differs_from_off_only_where_off_says_closed_for_a_pick() {
    let mut s = 0x9e37_79b9u32;
    let mut next = move |n: u32| {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (s >> 8) % n
    };
    let keys = [
        KeyName::Up,
        KeyName::Down,
        KeyName::Home,
        KeyName::End,
        KeyName::Enter,
        KeyName::Space,
        KeyName::Escape,
        KeyName::F(4),
        KeyName::Char('c'),
    ];
    let (mut off, mut on) = (reminder(), reminder().reselect(true));
    for _ in 0..600 {
        let (a, b) = if next(4) == 0 {
            // A click on a random row if open, else on the field.
            let i = next(4) as usize;
            let go = |d: &mut Dropdown<u8>| match d.menu().map(|m| m.row_rect(i)) {
                Some(r) => {
                    d.press(FIELD, r.cx(), r.cy());
                    d.release(FIELD, r.cx(), r.cy())
                }
                None => {
                    d.press(FIELD, FIELD.cx(), FIELD.cy());
                    d.release(FIELD, FIELD.cx(), FIELD.cy())
                }
            };
            (go(&mut off), go(&mut on))
        } else {
            let k = &keys[next(keys.len() as u32) as usize];
            (off.key(FIELD, k, NONE), on.key(FIELD, k, NONE))
        };
        place(&mut off);
        place(&mut on);
        let before = off.selected();
        assert!(a == b || (a == Outcome::Closed && matches!(b, Outcome::Changed(_))));
        if a != b {
            assert_eq!(b, Outcome::Changed(before.unwrap()), "the same index");
        }
        assert_eq!(off.selected(), on.selected());
        assert_eq!(off.is_open(), on.is_open());
    }
}

// ---- the placeholder ----------------------------------------------------------------------

fn pending() -> Dropdown<u8> {
    reminder().with_placeholder("Choose a reminder")
}

#[test]
fn a_dropdown_with_a_placeholder_has_no_choice_until_one_is_made() {
    let mut d = pending();
    assert!(!d.has_choice());
    assert_eq!(d.placeholder(), Some("Choose a reminder"));
    assert_eq!(d.selected(), None);
    assert_eq!(d.selected_value(), None);
    assert_eq!(d.selected_label(), "");
    assert_eq!(d.selected_dot(), None);
    assert_eq!(d.len(), 4, "the options are all real ones");
    assert!(reminder().has_choice() && reminder().placeholder().is_none());
    assert!(!Dropdown::<u8>::new(Vec::<(u8, &str)>::new(), 0).has_choice());
    // Even the option `new` started from is a change.
    assert!(d.select(3));
    assert!(d.has_choice());
    assert_eq!((d.selected(), d.selected_value()), (Some(3), Some(&3)));
    assert_eq!(d.selected_label(), "Custom...");
    assert!(!d.select(3), "now it is an ordinary choice");
}

#[test]
fn select_past_the_last_option_keeps_a_placeholder_unchosen() {
    let mut d = pending();
    assert!(!d.select(9));
    assert!(!d.has_choice());
}

#[test]
fn the_open_list_of_a_pending_dropdown_ticks_and_highlights_nothing() {
    let mut d = pending();
    open(&mut d);
    let m = d.menu().unwrap();
    assert_eq!(m.hover, None);
    assert!(m.items.iter().all(|i| !i.checked));
    // Enter with nothing highlighted closes with no choice.
    assert_eq!(d.key(FIELD, &KeyName::Enter, NONE), Outcome::Closed);
    assert!(!d.has_choice());
}

#[test]
fn any_row_picked_from_a_pending_dropdown_is_reported_even_the_starting_one() {
    for i in 0..4 {
        let mut d = pending();
        open(&mut d);
        assert_eq!(click_row(&mut d, i), Outcome::Changed(i));
        assert_eq!(d.selected(), Some(i));
    }
    // By keys: the first Down highlights where the keys start (here 3), Enter picks it.
    let mut d = pending();
    open(&mut d);
    assert_eq!(d.key(FIELD, &KeyName::Down, NONE), Outcome::Redraw);
    assert_eq!(d.menu().unwrap().hover, Some(3));
    assert_eq!(d.key(FIELD, &KeyName::Enter, NONE), Outcome::Changed(3));
    // A pick made, the list ticks it and a second pick of it reports nothing (reselect off).
    open(&mut d);
    assert_eq!(d.menu().unwrap().hover, Some(3));
    assert!(d.menu().unwrap().items[3].checked);
    assert_eq!(d.key(FIELD, &KeyName::Enter, NONE), Outcome::Closed);
}

#[test]
fn a_pending_dropdowns_closed_keys_make_the_first_choice_from_where_it_started() {
    let mut d = Dropdown::new([(0, "a"), (1, "b"), (2, "c")], 0).with_placeholder("-");
    assert_eq!(d.key(FIELD, &KeyName::Up, NONE), Outcome::Changed(0));
    let mut d = Dropdown::new([(0, "a"), (1, "b"), (2, "c")], 0).with_placeholder("-");
    assert_eq!(d.key(FIELD, &KeyName::Down, NONE), Outcome::Changed(1));
    let mut d = Dropdown::new([(0, "a"), (1, "b"), (2, "c")], 0).with_placeholder("-");
    assert_eq!(d.key(FIELD, &KeyName::Char('c'), NONE), Outcome::Changed(2));
    let mut d = Dropdown::new([(0, "a"), (1, "b"), (2, "c")], 0).with_placeholder("-");
    assert_eq!(d.key(FIELD, &KeyName::Home, NONE), Outcome::Changed(0));
    assert!(d.has_choice());
}

#[test]
fn a_placeholder_with_no_options_does_not_open_and_chooses_nothing() {
    let mut d = Dropdown::<u8>::new(Vec::<(u8, &str)>::new(), 0).with_placeholder("none");
    assert_eq!(d.key(FIELD, &KeyName::Enter, NONE), Outcome::Unused);
    assert!(d.open_menu(FIELD).is_none());
    assert!(!d.has_choice());
}

// ---- drawing ------------------------------------------------------------------------------

fn field_of<T>(pal: &Palette, d: &Dropdown<T>, look: Look, scale: f32) -> Bitmap {
    let mut bmp = Bitmap::new((AREA.w * scale) as u32, (AREA.h * scale) as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(AREA, pal.popup);
        draw_dropdown(&mut p, pal, FIELD, d, look);
    }
    bmp
}

/// The pixels of two renders that differ (as a list of byte offsets).
fn differing(a: &Bitmap, b: &Bitmap) -> Vec<usize> {
    assert_eq!(a.pixels.len(), b.pixels.len());
    (0..a.pixels.len() / 4)
        .filter(|k| a.pixels[k * 4..k * 4 + 4] != b.pixels[k * 4..k * 4 + 4])
        .collect()
}

/// The pixels that are not the ground, as offsets, inside the field's text row.
fn inked(bmp: &Bitmap, ground: &Bitmap) -> Vec<usize> {
    differing(bmp, ground)
}

#[test]
fn the_default_dropdown_draws_the_same_pixels_with_the_opt_ins_named_off() {
    for pal in PALETTES {
        for look in [
            Look::default(),
            Look {
                hovered: true,
                ..Look::default()
            },
            Look {
                disabled: true,
                ..Look::default()
            },
            Look {
                focused: true,
                ..Look::default()
            },
        ] {
            let plain = field_of(pal, &reminder().with_dot(3, BLUE), look, 1.0);
            let named = field_of(
                pal,
                &reminder().reselect(false).with_dot(3, BLUE),
                look,
                1.0,
            );
            assert!(differing(&plain, &named).is_empty());
        }
        // An open list too: reselect changes how a pick is reported, not a pixel.
        let (mut a, mut b) = (reminder(), reminder().reselect(true));
        a.open_menu(FIELD);
        b.open_menu(FIELD);
        let draw = |d: &mut Dropdown<u8>| {
            let mut bmp = Bitmap::new(400, 300);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.fill(AREA, pal.popup);
            draw_dropdown(&mut p, pal, FIELD, d, Look::default());
            draw_dropdown_menu(&mut p, pal, d, AREA);
            bmp
        };
        assert!(differing(&draw(&mut a), &draw(&mut b)).is_empty());
    }
}

#[test]
fn a_placeholder_is_the_text_in_the_muted_colour_where_a_label_would_be() {
    for pal in PALETTES {
        for scale in [1.0, 1.5] {
            let ground = field_of(pal, &Dropdown::new([(0, "")], 0), Look::default(), scale);
            // The same words as a chosen label and as a placeholder.
            let label = Dropdown::new([(0, "Choose a reminder")], 0);
            let ghost =
                Dropdown::new([(0, "Other"), (1, "More")], 0).with_placeholder("Choose a reminder");
            let as_label = field_of(pal, &label, Look::default(), scale);
            let as_ghost = field_of(pal, &ghost, Look::default(), scale);
            let (ink_l, ink_g) = (inked(&as_label, &ground), inked(&as_ghost, &ground));
            assert!(!ink_l.is_empty());
            // The same glyph shapes, so the same pixels carry ink ...
            assert_eq!(ink_l, ink_g, "{scale}");
            // ... in another colour, unless the palette makes the two one colour.
            if pal.muted != pal.text {
                assert!(!differing(&as_label, &as_ghost).is_empty());
            }
        }
    }
}

#[test]
fn a_placeholder_shows_no_lead_dot_and_makes_no_room_for_one() {
    for pal in PALETTES {
        let dotted = reminder().with_placeholder("Pick").with_dot(3, BLUE);
        let bare = reminder().with_placeholder("Pick");
        assert!(dotted.has_dots(), "the list will show the dots");
        let a = field_of(pal, &dotted, Look::default(), 1.0);
        let b = field_of(pal, &bare, Look::default(), 1.0);
        assert!(differing(&a, &b).is_empty());
        // Once chosen, the dot appears.
        let mut chosen = reminder().with_placeholder("Pick").with_dot(3, BLUE);
        chosen.select(3);
        let c = field_of(pal, &chosen, Look::default(), 1.0);
        assert!(!differing(&a, &c).is_empty());
    }
}

#[test]
fn a_disabled_placeholder_is_faint_and_a_chosen_dropdown_has_no_placeholder_look() {
    for pal in PALETTES {
        let off = Look {
            disabled: true,
            ..Look::default()
        };
        let ghost = field_of(pal, &pending(), off, 1.0);
        let label = field_of(
            pal,
            &Dropdown::new([(0, "Other"), (1, "x")], 0).with_placeholder("Choose a reminder"),
            off,
            1.0,
        );
        assert!(differing(&ghost, &label).is_empty());
        let mut picked = pending();
        picked.select(1);
        let plain = reminder();
        let mut plain_picked = plain;
        plain_picked.select(1);
        assert!(
            differing(
                &field_of(pal, &picked, Look::default(), 1.0),
                &field_of(pal, &plain_picked, Look::default(), 1.0)
            )
            .is_empty(),
            "after a pick it is an ordinary field"
        );
    }
}

#[test]
#[ignore = "writes target/specimen/dropdown-reselect*.png for a person to look at"]
fn dropdown_reselect_sheet() {
    for (scale, file) in [
        (1.0, "dropdown-reselect.png"),
        (1.5, "dropdown-reselect-150.png"),
    ] {
        let (pw, h) = (300.0, 200.0);
        let mut bmp = Bitmap::new((pw * 3.0 * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (k, pal) in [&LIGHT, &DARK, &HIGH_CONTRAST_LIGHT]
            .into_iter()
            .enumerate()
        {
            let x = k as f32 * pw + 24.0;
            p.fill(Rect::new(k as f32 * pw, 0.0, pw, h), pal.popup);
            let mut chosen = pending();
            chosen.select(1);
            let rows = [
                (pending(), Look::default()),
                (
                    pending().with_dot(3, BLUE),
                    Look {
                        hovered: true,
                        ..Look::default()
                    },
                ),
                (
                    pending(),
                    Look {
                        focused: true,
                        ..Look::default()
                    },
                ),
                (
                    pending(),
                    Look {
                        disabled: true,
                        ..Look::default()
                    },
                ),
                (chosen, Look::default()),
            ];
            for (n, (d, look)) in rows.iter().enumerate() {
                let r = Rect::new(x, 20.0 + n as f32 * 36.0, 240.0, DROPDOWN_H);
                draw_dropdown(&mut p, pal, r, d, *look);
            }
        }
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
        std::fs::create_dir_all(&out).unwrap();
        bmp.write_png(&out.join(file)).unwrap();
    }
}

#[cfg(feature = "host")]
mod host_routing {
    use super::*;
    use crate::dropdown::InputOutcome;
    use crate::host::{Button, Event, KeyPress};

    fn send<T>(d: &mut Dropdown<T>, focused: bool, e: Event) -> InputOutcome<usize> {
        let out = d.route(FIELD, focused, std::time::Instant::now(), &e).0;
        place(d);
        out
    }

    fn click<T>(d: &mut Dropdown<T>, (x, y): (f32, f32)) -> InputOutcome<usize> {
        send(
            d,
            false,
            Event::Press {
                x,
                y,
                button: Button::Left,
                clicks: 1,
            },
        );
        send(
            d,
            false,
            Event::Release {
                x,
                y,
                button: Button::Left,
            },
        )
    }

    fn key<T>(d: &mut Dropdown<T>, name: KeyName) -> InputOutcome<usize> {
        send(
            d,
            true,
            Event::Key(KeyPress {
                name: Some(name),
                mods: NONE,
                text: None,
                repeat: false,
            }),
        )
    }

    fn open_it<T>(d: &mut Dropdown<T>) {
        click(d, (FIELD.cx(), FIELD.cy()));
        assert!(d.is_open());
    }

    fn row<T>(d: &Dropdown<T>, i: usize) -> (f32, f32) {
        let r = d.menu().unwrap().row_rect(i);
        (r.cx(), r.cy())
    }

    #[test]
    fn off_the_chosen_row_is_a_redraw_and_on_it_is_chosen_again() {
        let mut off = reminder();
        open_it(&mut off);
        let at = row(&off, 3);
        assert_eq!(click(&mut off, at), InputOutcome::Redraw);

        let mut on = reminder().reselect(true);
        open_it(&mut on);
        let at = row(&on, 3);
        let out = click(&mut on, at);
        assert_eq!(out, InputOutcome::Chosen(3));
        assert!(out.redraw() && out.taken());
        assert!(!on.is_open());
    }

    #[test]
    fn off_enter_in_the_list_is_a_redraw_and_on_it_is_chosen_again() {
        let mut off = reminder();
        open_it(&mut off);
        assert_eq!(key(&mut off, KeyName::Enter), InputOutcome::Redraw);
        let mut on = reminder().reselect(true);
        assert_eq!(
            key(&mut on, KeyName::Enter),
            InputOutcome::Redraw,
            "it opens"
        );
        assert!(on.is_open());
        assert_eq!(key(&mut on, KeyName::Enter), InputOutcome::Chosen(3));
        assert!(!on.is_open());
    }

    #[test]
    fn closed_arrows_escape_and_a_press_outside_are_what_they_were_with_it_on() {
        let mut on = reminder().reselect(true);
        assert_eq!(key(&mut on, KeyName::Up), InputOutcome::Chosen(2));
        assert_eq!(key(&mut on, KeyName::Home), InputOutcome::Chosen(0));
        assert_eq!(key(&mut on, KeyName::Up), InputOutcome::Taken);
        open_it(&mut on);
        assert_eq!(key(&mut on, KeyName::Escape), InputOutcome::Redraw);
        assert!(!on.is_open());
        open_it(&mut on);
        assert_eq!(
            click(&mut on, (390.0, 290.0)),
            InputOutcome::Unused,
            "the release is not ours"
        );
        assert!(!on.is_open());
    }

    #[test]
    fn a_pending_dropdown_reports_the_first_pick_through_the_host() {
        let mut d = reminder().with_placeholder("Choose");
        open_it(&mut d);
        let at = row(&d, 3);
        assert_eq!(click(&mut d, at), InputOutcome::Chosen(3));
        assert_eq!(d.selected(), Some(3));
    }
}

//! Tests for [`crate::controls::field`]: the box and the error band, the leading icon's and the
//! clear button's room, a press held on the clear button and let go on or off it, the real focus
//! after a clear, the error's ink on all four palettes, the focused edge, Escape and repeat,
//! the editing keys and a quiet disabled look.

use super::*;
use crate::anim::Animator;
use crate::controls::button::high_contrast;
use crate::cover::contrast;
use crate::gfx::{Gfx, Rect};
use crate::textfield::FieldColors;
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const PAGE_W: u32 = 260;
const PAGE_H: u32 = 80;
const R: Rect = Rect::new(10.0, 10.0, 220.0, HEIGHT);

#[test]
fn framed_text_uses_shaped_clicks_drag_edge_scroll_and_the_edit_menu() {
    use crate::anim::{Clock, ManualClock};
    use crate::textfield::{FieldInput, FieldOutcome};

    let clock = ManualClock::new();
    let mut framed = FramedField::new().with_icon(glyph::SEARCH);
    let mut gfx = Gfx::new();
    let mut input = FieldInput::new().timing(Duration::from_millis(500), (3.0, 3.0));
    framed.field_mut().set_text("alpha beta");
    let area = framed.input_area(R, 1.0);
    assert_eq!(area.text().area, framed.text_rect(R));
    assert_eq!(area.frame(), R);
    assert!(
        !framed
            .input_area(Rect::new(f32::NAN, 0.0, 30.0, 30.0), 1.0)
            .contains((1.0, 1.0))
    );
    let prefix_width = {
        let mut bmp = Bitmap::new(1, 1);
        Painter::new(&mut bmp, &mut gfx, 1.0).measure(Face::Ui, TEXT, "alpha be")
    };
    assert!(prefix_width > 0.0);
    let in_word = (area.text().area.x + prefix_width, R.cy());
    let in_icon = (R.x + 3.0, R.cy());
    let press = |framed: &mut FramedField, input: &mut FieldInput, gfx: &mut Gfx, at| {
        let a = framed.primary_input_area(R, 1.0, at);
        input.press(framed.field_mut(), gfx, a, at, Mods::default(), clock.now())
    };
    assert_eq!(
        press(&mut framed, &mut input, &mut gfx, in_icon),
        FieldOutcome::Focus
    );
    assert_eq!(framed.field().caret(), (0, 0));
    assert!(
        input
            .pointer_move(framed.field_mut(), &mut gfx, area, in_word, clock.now())
            .redraw()
    );
    assert!(framed.field().selected_text().starts_with("alpha"));
    input.release(framed.field_mut(), &mut gfx, area, in_word, clock.now());
    clock.advance(Duration::from_secs(1));
    for expected in ["", "beta", "alpha beta"] {
        assert_eq!(
            press(&mut framed, &mut input, &mut gfx, in_word),
            FieldOutcome::Focus
        );
        input.release(framed.field_mut(), &mut gfx, area, in_word, clock.now());
        assert_eq!(framed.field().selected_text(), expected);
        clock.advance(Duration::from_millis(50));
    }
    assert_eq!(
        input.secondary_press(framed.field_mut(), &mut gfx, area, in_word, clock.now()),
        FieldOutcome::Focus
    );
    assert!(input.menu_open());
    assert_eq!(framed.field().selected_text(), "alpha beta");
    assert!(
        input
            .key(
                framed.field_mut(),
                &mut gfx,
                area,
                &KeyName::Escape,
                Mods::default(),
                None
            )
            .taken()
    );
    assert!(!input.menu_open());

    framed.field_mut().set_text(&"alpha beta gamma ".repeat(40));
    clock.advance(Duration::from_secs(1));
    assert_eq!(
        press(&mut framed, &mut input, &mut gfx, in_icon),
        FieldOutcome::Focus
    );
    let beyond = (R.right() + 100.0, R.cy());
    input.pointer_move(framed.field_mut(), &mut gfx, area, beyond, clock.now());
    let at = input
        .deadline()
        .expect("the held drag asks for another frame");
    clock.advance(at.duration_since(clock.now()));
    assert!(
        input
            .tick(framed.field_mut(), &mut gfx, area, clock.now())
            .redraw()
    );

    let clear = framed.clear_rect(R).unwrap();
    let at = (clear.cx(), clear.cy());
    assert_eq!(
        press(&mut framed, &mut input, &mut gfx, at),
        FieldOutcome::Unused
    );
    assert!(!input.is_dragging());
    assert!(input.deadline().is_none());
    assert!(framed.clear_held());
    assert!(framed.cancel_press());
    assert!(!framed.release(R, at.0, at.1));
    assert!(!framed.is_empty());
    assert_eq!(
        press(&mut framed, &mut input, &mut gfx, at),
        FieldOutcome::Unused
    );
    assert!(framed.release(R, at.0, at.1));
    assert!(framed.is_empty());
}

fn palettes() -> [(&'static str, &'static Palette); 4] {
    [
        ("light", &LIGHT),
        ("dark", &DARK),
        ("high-contrast light", &HIGH_CONTRAST_LIGHT),
        ("high-contrast dark", &HIGH_CONTRAST_DARK),
    ]
}

fn blank(pal: &Palette) -> Bitmap {
    let mut bmp = Bitmap::new(PAGE_W, PAGE_H);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, PAGE_W as f32, PAGE_H as f32), pal.page);
    }
    bmp
}

fn drawn(pal: &Palette, field: &mut FramedField, look: Look, caret_on: bool) -> Bitmap {
    let mut bmp = blank(pal);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        draw(&mut p, pal, R, field, look, caret_on);
    }
    bmp
}

/// The colour of a pixel as RGB.
fn at(bmp: &Bitmap, x: usize, y: usize) -> [u8; 3] {
    let o = (y * bmp.width as usize + x) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

/// How many pixels in `area` hold exactly `c`.
fn count_in(bmp: &Bitmap, c: [u8; 3], area: Rect) -> usize {
    let mut n = 0;
    for y in 0..bmp.height as usize {
        for x in 0..bmp.width as usize {
            if area.contains(x as f32, y as f32) && at(bmp, x, y) == c {
                n += 1;
            }
        }
    }
    n
}

/// How many pixels in `area` are not `background`: ink of any shade or colour.
fn ink_in(bmp: &Bitmap, background: [u8; 3], area: Rect) -> usize {
    let mut n = 0;
    for y in 0..bmp.height as usize {
        for x in 0..bmp.width as usize {
            if area.contains(x as f32, y as f32) && at(bmp, x, y) != background {
                n += 1;
            }
        }
    }
    n
}

/// `r` without the frame's own one-pixel edge at the top and bottom.
fn inner_of(r: Rect) -> Rect {
    Rect::new(r.x, r.y + 2.0, r.w, (r.h - 4.0).max(0.0))
}

fn filled(text: &str) -> FramedField {
    let mut f = FramedField::new();
    f.field_mut().set_text(text);
    f
}

fn type_key(f: &mut FramedField, text: &str) -> Outcome {
    f.key(
        &KeyName::Char('x'),
        Mods::default(),
        Some(text),
        false,
        false,
    )
}

#[test]
fn the_field_is_as_high_as_its_box_and_an_error_takes_a_band_below() {
    let mut f = FramedField::new();
    assert_eq!(f.height(), HEIGHT);
    assert_eq!(f.error(), None);
    assert_eq!(f.error_rect(R), None);
    assert_eq!(f.text(), "");
    assert!(f.is_empty());
    f.set_error("A name is needed");
    assert_eq!(f.error(), Some("A name is needed"));
    assert_eq!(f.height(), HEIGHT + ERROR_H);
    let band = f.error_rect(R).unwrap();
    assert_eq!(band, Rect::new(R.x, R.bottom(), R.w, ERROR_H));
    f.clear_error();
    assert_eq!(f.height(), HEIGHT);
    assert_eq!(f.error(), None);
    // The builders set the icon and the placeholder and keep the text.
    let g = FramedField::new()
        .with_icon(crate::glyph::SEARCH)
        .with_placeholder("Search");
    assert_eq!(g.icon(), Some(crate::glyph::SEARCH));
    assert_eq!(g.placeholder(), "Search");
    assert!(g.is_empty());
    assert_eq!(FramedField::default().icon(), None);
}

#[test]
fn the_clear_button_is_on_the_right_and_only_while_there_is_text() {
    let mut f = FramedField::new();
    assert_eq!(
        f.clear_rect(R),
        None,
        "an empty field offers a clear button"
    );
    f.field_mut().set_text("abc");
    let c = f.clear_rect(R).unwrap();
    assert_eq!(c.w, CLEAR);
    assert_eq!(c.h, CLEAR);
    assert_eq!(c.right(), R.right() - CLEAR_PAD);
    assert_eq!(c.cy(), R.cy());
    // Clearing takes it away again.
    assert!(f.clear());
    assert_eq!(f.clear_rect(R), None);
    assert!(!f.clear(), "an empty field said it cleared something");
}

#[test]
fn a_leading_icon_and_the_clear_button_leave_their_room_beside_the_text() {
    let plain = FramedField::new();
    let t = plain.text_rect(R);
    assert_eq!(t.x, R.x + PAD);
    assert_eq!(t.right(), R.right() - PAD - CLEAR - CLEAR_PAD);
    assert_eq!(t.y, R.y);
    assert_eq!(t.h, R.h);
    assert_eq!(plain.icon_rect(R), None);
    let icon = FramedField::new().with_icon(crate::glyph::SEARCH);
    assert_eq!(icon.icon_rect(R), Some(Rect::new(R.x, R.y, ICON_W, R.h)));
    assert_eq!(icon.text_rect(R).x, R.x + ICON_W);
    // The text does not shift when the first character arrives: the clear button's room is
    // reserved whether or not it shows.
    let mut with_text = icon.clone();
    with_text.field_mut().set_text("abc");
    assert_eq!(with_text.text_rect(R), icon.text_rect(R));
    // A box narrower than its furniture still gives a rectangle that cannot be drawn in.
    let narrow = plain.text_rect(Rect::new(0.0, 0.0, 8.0, HEIGHT));
    assert_eq!(narrow.w, 0.0);
}

#[test]
fn the_clear_button_empties_the_field_on_release_over_it_not_on_press() {
    let mut f = filled("abc");
    let c = f.clear_rect(R).unwrap();
    let t = f.text_rect(R);
    // The text area places the caret and leaves the text alone.
    assert_eq!(f.press(R, t.cx(), t.cy()), Hit::Text);
    assert_eq!(f.text(), "abc");
    // A press on the clear button only holds it...
    assert_eq!(f.press(R, c.cx(), c.cy()), Hit::Clear);
    assert!(f.clear_held());
    assert_eq!(f.text(), "abc", "a press cleared before the button went up");
    // ...and letting go off it clears nothing.
    assert!(
        !f.release(R, R.cx(), R.cy()),
        "a release off the button cleared it"
    );
    assert_eq!(f.text(), "abc");
    assert!(!f.clear_held());
    // A press that began in the text and was let go on the clear button clears nothing either.
    assert_eq!(f.press(R, t.cx(), t.cy()), Hit::Text);
    assert!(!f.release(R, c.cx(), c.cy()));
    assert_eq!(f.text(), "abc");
    // The press held and let go on the button empties it.
    assert_eq!(f.press(R, c.cx(), c.cy()), Hit::Clear);
    assert!(f.release(R, c.cx(), c.cy()));
    assert_eq!(f.text(), "");
    assert_eq!(f.field().caret(), (0, 0));
    assert!(
        !f.release(R, c.cx(), c.cy()),
        "an empty field cleared again"
    );
    // Off the box nothing happens.
    assert_eq!(f.press(R, R.right() + 1.0, R.cy()), Hit::Outside);
    assert_eq!(
        f.press(R, R.cx(), f.error_rect(R).map_or(R.bottom(), |b| b.cy())),
        Hit::Outside
    );
    // Nonsense is outside.
    assert_eq!(f.press(R, f32::NAN, R.cy()), Hit::Outside);
}

#[test]
fn the_clear_button_keeps_the_fields_real_focus() {
    use crate::focus::Focus;
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum W {
        Field,
        Next,
    }
    for (name, pal) in palettes() {
        let mut f = filled("abc");
        // The real focus model: the field is focused, its neighbour comes next on Tab.
        let mut focus: Focus<W> = Focus::new();
        focus.begin_frame();
        focus.add(W::Field);
        focus.add(W::Next);
        focus.end_frame();
        focus.focus(W::Field);
        let focused = Look {
            focused: true,
            ..Look::default()
        };
        let before = drawn(pal, &mut f, focused, true);
        let c = f.clear_rect(R).unwrap();
        assert_eq!(f.press(R, c.cx(), c.cy()), Hit::Clear);
        focus.pointer_used();
        assert!(f.release(R, c.cx(), c.cy()));
        assert!(
            focus.is_focused(W::Field),
            "the clear button moved the focus in {name}"
        );
        // The field still has the keyboard: Tab goes on to its neighbour, not from scratch.
        focus.tab(false);
        assert!(
            focus.is_focused(W::Next),
            "the focus did not continue from the field in {name}"
        );
        // And the focused, empty field still draws its caret at the start of the text area; an
        // unfocused one draws nothing there.
        let after = drawn(pal, &mut f, focused, true);
        assert_ne!(
            before.pixels, after.pixels,
            "the clear button changed nothing"
        );
        let area = f.text_rect(R);
        let mut same = FramedField::new();
        let unfocused = drawn(pal, &mut same, Look::default(), false);
        assert_eq!(
            count_in(&unfocused, pal.text, area),
            0,
            "an unfocused empty field drew ink in {name}"
        );
        assert!(
            count_in(&after, pal.text, area) > 0,
            "the caret went away with the focus in {name}"
        );
        assert_eq!(
            at(&after, area.x as usize, area.cy() as usize),
            pal.text,
            "the caret is not at the start in {name}"
        );
    }
}

#[test]
fn an_error_turns_the_frame_and_draws_its_message_under_the_box() {
    for (name, pal) in palettes() {
        let mut plain = FramedField::new();
        let clean = drawn(pal, &mut plain, Look::default(), false);
        let band = Rect::new(R.x, R.bottom(), R.w, ERROR_H);
        assert_eq!(
            count_in(&clean, pal.danger, band),
            0,
            "a field without an error drew a message in {name}"
        );
        let mut e = FramedField::new();
        e.set_error("A name is needed");
        let with = drawn(
            pal,
            &mut e,
            Look {
                high_contrast: high_contrast(pal, false),
                ..Look::default()
            },
            false,
        );
        let ink = error_ink(pal, high_contrast(pal, false));
        assert_ne!(
            clean.pixels, with.pixels,
            "the error drew nothing in {name}"
        );
        assert!(
            count_in(&with, ink, band) > 0,
            "no message in the error's ink in {name}"
        );
        // The frame itself is the error's ink.
        assert_eq!(
            at(&with, R.cx() as usize, R.y as usize),
            ink,
            "the frame is not the error's ink in {name}"
        );
        // Nothing was drawn below the error's band.
        assert_eq!(
            count_in(
                &with,
                ink,
                Rect::new(0.0, band.bottom() + 1.0, PAGE_W as f32, 1.0)
            ),
            0
        );
    }
}

#[test]
fn the_error_message_and_its_frame_read_on_every_palette() {
    for (name, pal) in palettes() {
        let hc = high_contrast(pal, false);
        let ink = error_ink(pal, hc);
        let on_page = contrast(ink, pal.page);
        let on_field = contrast(ink, pal.field);
        assert!(
            on_page >= 4.5,
            "the error message is {on_page:.2}:1 on the page in {name}"
        );
        assert!(
            on_field >= 3.0,
            "the error frame is {on_field:.2}:1 on the field in {name}"
        );
        // A dark palette that is not high contrast takes the info bar's ink; the others take
        // their own danger colour.
        if pal.dark && !hc {
            assert_eq!(ink, crate::infobar::DARK_ERROR_INK);
        } else {
            assert_eq!(ink, pal.danger);
        }
    }
}

#[test]
fn the_focused_field_draws_the_accent_edge_and_an_inner_glow() {
    for (name, pal) in palettes() {
        let mut f = filled("abc");
        let rest = drawn(pal, &mut f, Look::default(), true);
        let focused = drawn(
            pal,
            &mut f,
            Look {
                focused: true,
                ..Look::default()
            },
            true,
        );
        assert_ne!(rest.pixels, focused.pixels, "no focus mark in {name}");
        assert_eq!(
            at(&focused, R.cx() as usize, R.y as usize),
            pal.accent,
            "the focused frame is not the accent in {name}"
        );
        let edge = if high_contrast(pal, false) {
            pal.line
        } else {
            crate::tokens::legible(mix(pal.line, pal.text, 0.3), pal.field, 3.0)
        };
        assert_eq!(
            at(&rest, R.cx() as usize, R.y as usize),
            edge,
            "the resting frame is not the quiet edge in {name}"
        );
        // The glow is a quarter of the accent over the field, the same just inside the top
        // and the bottom edge: no straight bar along the bottom.
        let (x, top, bottom) = (
            R.cx() as usize,
            R.y as usize + 1,
            (R.bottom() - 2.0) as usize,
        );
        let glow = at(&focused, x, bottom);
        if high_contrast(pal, false) {
            // Under high contrast the 2 px are solid: as strong as the old bar.
            assert_eq!(
                glow, pal.accent,
                "the high-contrast mark is not solid in {name}"
            );
        } else {
            assert_ne!(glow, pal.accent, "a bar along the bottom in {name}");
            assert_ne!(glow, pal.field, "no glow in {name}");
        }
        assert_eq!(glow, at(&focused, x, top), "the glow is not even in {name}");
        assert_eq!(
            at(&focused, x, R.y as usize + 3),
            pal.field,
            "the glow is wider than 2 px in {name}"
        );
    }
}

#[test]
fn a_high_contrast_palette_takes_the_lines_own_colour_for_the_resting_edge() {
    // The two toolkit high-contrast palettes are recognised without the flag; the flag does the
    // same for a system contrast theme on an ordinary palette.
    for (name, pal) in palettes() {
        let mut f = FramedField::new();
        let hc = high_contrast(pal, false);
        let b = drawn(
            pal,
            &mut f,
            Look {
                high_contrast: hc,
                ..Look::default()
            },
            false,
        );
        let edge = if hc {
            pal.line
        } else {
            crate::tokens::legible(mix(pal.line, pal.text, 0.3), pal.field, 3.0)
        };
        assert_eq!(
            at(&b, R.cx() as usize, R.y as usize),
            edge,
            "the resting edge in {name}"
        );
    }
    let mut f = FramedField::new();
    let flagged = drawn(
        &LIGHT,
        &mut f,
        Look {
            high_contrast: true,
            ..Look::default()
        },
        false,
    );
    assert_eq!(at(&flagged, R.cx() as usize, R.y as usize), LIGHT.line);
    let plain = drawn(&LIGHT, &mut f, Look::default(), false);
    assert_ne!(
        flagged.pixels, plain.pixels,
        "the high-contrast flag changed nothing"
    );
}

#[test]
fn the_light_resting_frame_reads_against_the_field_fill() {
    let mut field = FramedField::new();
    let bmp = drawn(&LIGHT, &mut field, Look::default(), false);
    let x = R.cx() as usize;
    let y = R.y as usize;
    assert!(contrast(at(&bmp, x, y), at(&bmp, x, y + 2)) >= 3.0);
}

#[test]
fn escape_clears_only_when_it_is_turned_on_and_only_with_text() {
    let none = Mods::default();
    let mut f = filled("abc");
    assert!(!f.escape_clears(), "Escape clears by default");
    assert_eq!(
        f.key(&KeyName::Escape, none, None, false, false),
        Outcome::Unused
    );
    assert_eq!(f.text(), "abc", "Escape cleared an ordinary field");
    f.set_escape_clears(true);
    assert!(f.escape_clears());
    // A held Escape clears once: the repeat is ignored and the text stays cleared.
    assert_eq!(
        f.key(&KeyName::Escape, none, None, false, true),
        Outcome::Unused
    );
    assert_eq!(f.text(), "abc", "a repeat of Escape cleared the field");
    assert_eq!(
        f.key(&KeyName::Escape, none, None, false, false),
        Outcome::Cleared
    );
    assert!(f.is_empty());
    // An empty field's Escape is the caller's, so a dialog still closes.
    assert_eq!(
        f.key(&KeyName::Escape, none, None, false, false),
        Outcome::Unused
    );
    // Ctrl, Alt or the Mac's Control with Escape is somebody else's key, even with text.
    f.field_mut().set_text("x");
    for mods in [
        Mods {
            ctrl: true,
            ..Mods::default()
        },
        Mods {
            alt: true,
            ..Mods::default()
        },
        Mods {
            control: true,
            ..Mods::default()
        },
    ] {
        assert_eq!(
            f.key(&KeyName::Escape, mods, None, false, false),
            Outcome::Unused
        );
        assert_eq!(f.text(), "x");
    }
}

#[test]
fn editing_keys_go_to_the_field_and_the_rest_is_the_callers() {
    let none = Mods::default();
    let mut f = FramedField::new();
    assert_eq!(type_key(&mut f, "a"), Outcome::Used(true));
    assert_eq!(f.text(), "a");
    assert_eq!(type_key(&mut f, "b"), Outcome::Used(true));
    assert_eq!(f.text(), "ab");
    assert_eq!(
        f.key(&KeyName::Left, none, None, false, false),
        Outcome::Used(false)
    );
    assert_eq!(f.field().caret(), (1, 1));
    // A repeat of Backspace keeps deleting: it is the field's own key.
    assert_eq!(
        f.key(&KeyName::Backspace, none, None, false, true),
        Outcome::Used(true)
    );
    assert_eq!(f.text(), "b");
    // Enter, Tab and the arrows are the caller's.
    for k in [KeyName::Enter, KeyName::Tab, KeyName::Up, KeyName::Down] {
        assert_eq!(
            f.key(&k, none, None, false, false),
            Outcome::Unused,
            "{k:?}"
        );
    }
    assert_eq!(f.text(), "b");
}

#[test]
fn the_field_shows_its_placeholder_while_empty_and_not_after() {
    for (name, pal) in palettes() {
        // An empty field with no placeholder draws nothing but its frame: its text area, inside
        // the frame, is the field's own fill.
        let mut bare = FramedField::new();
        let quiet = drawn(pal, &mut bare, Look::default(), false);
        let inner = inner_of(bare.text_rect(R));
        assert_eq!(
            ink_in(&quiet, pal.field, inner),
            0,
            "an empty field with no placeholder drew ink in {name}"
        );
        let mut f = FramedField::new().with_placeholder("Search");
        let area = f.text_rect(R);
        let empty = drawn(pal, &mut f, Look::default(), false);
        let mut reference = blank(pal);
        let mut gfx = Gfx::new();
        let mut rf = FramedField::new();
        {
            let mut p = Painter::new(&mut reference, &mut gfx, 1.0);
            let edge = if high_contrast(pal, false) {
                pal.line
            } else {
                crate::tokens::legible(mix(pal.line, pal.text, 0.3), pal.field, 3.0)
            };
            p.frame(R, RADIUS, pal.field, edge);
            let colors = FieldColors {
                text: pal.text,
                placeholder: pal.muted,
                selection: pal.selection,
                caret: pal.text,
            };
            rf.field_mut().draw(
                &mut p,
                area,
                crate::gfx::Face::Ui,
                TEXT,
                &colors,
                "Search",
                false,
                false,
            );
        }
        assert_eq!(
            empty.pixels, reference.pixels,
            "the placeholder is not the muted colour, or is not drawn, in {name}"
        );
        f.field_mut().set_text("abc");
        let filled = drawn(pal, &mut f, Look::default(), false);
        assert!(
            ink_in(&filled, pal.field, inner_of(area)) > 0,
            "the text is not drawn in {name}"
        );
        assert_ne!(
            empty.pixels, filled.pixels,
            "a filled field still shows its placeholder in {name}"
        );
    }
}

#[test]
fn a_disabled_field_is_quiet_and_offers_no_clear_button() {
    for (name, pal) in palettes() {
        let mut f = filled("abc");
        let quiet = Look {
            disabled: true,
            ..Look::default()
        };
        let base = drawn(pal, &mut f, quiet, false);
        // The clear button takes no hover or press mark while the field is disabled.
        let loud = drawn(
            pal,
            &mut f,
            Look {
                disabled: true,
                hovered_clear: true,
                pressed_clear: true,
                focused: true,
                high_contrast: true,
            },
            true,
        );
        assert_eq!(
            loud.pixels, base.pixels,
            "a disabled field took a mark in {name}"
        );
        // The text is the faint colour: a disabled field drawn by hand is the same picture.
        let area = f.text_rect(R);
        assert_eq!(count_in(&base, pal.text, area), 0, "the text is not faint");
        let mut reference = blank(pal);
        let mut gfx = Gfx::new();
        let mut rf = filled("abc");
        {
            let mut p = Painter::new(&mut reference, &mut gfx, 1.0);
            p.frame(R, RADIUS, pal.field, pal.line);
            let colors = FieldColors {
                text: pal.faint,
                placeholder: pal.faint,
                selection: pal.selection,
                caret: pal.faint,
            };
            rf.field_mut().draw(
                &mut p,
                area,
                crate::gfx::Face::Ui,
                TEXT,
                &colors,
                "",
                false,
                false,
            );
        }
        assert_eq!(base.pixels, reference.pixels, "in {name}");
        assert_eq!(at(&base, R.cx() as usize, R.y as usize), pal.line);
    }
}

#[test]
fn a_field_with_no_room_draws_nothing() {
    let page = blank(&LIGHT);
    let mut f = filled("abc");
    f.set_error("A name is needed");
    for r in [
        Rect::new(10.0, 10.0, 0.0, HEIGHT),
        Rect::new(10.0, 10.0, 80.0, 0.0),
        Rect::new(10.0, 10.0, -5.0, HEIGHT),
        Rect::new(f32::NAN, 10.0, 80.0, HEIGHT),
        Rect::new(10.0, f32::INFINITY, 80.0, HEIGHT),
        Rect::new(10.0, 10.0, f32::NAN, HEIGHT),
    ] {
        let mut bmp = page.clone();
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            draw(
                &mut p,
                &LIGHT,
                r,
                &mut f,
                Look {
                    focused: true,
                    hovered_clear: true,
                    pressed_clear: true,
                    disabled: false,
                    high_contrast: true,
                },
                true,
            );
        }
        assert_eq!(bmp.pixels, page.pixels, "drew {r:?}");
    }
}

#[test]
fn the_damage_rect_holds_every_pixel_the_field_draws_and_nothing_for_nonsense() {
    for (name, pal) in palettes() {
        let mut field = filled("a long line of text that runs past the box's right edge");
        field.set_error("A message under the box, also long enough to run past its edge");
        let look = Look {
            focused: true,
            hovered_clear: true,
            ..Look::default()
        };
        let bmp = drawn(pal, &mut field, look, true);
        let damage = field.damage_rect(R).unwrap();
        let page = at(&blank(pal), 0, 0);
        let everything = Rect::new(0.0, 0.0, PAGE_W as f32, PAGE_H as f32);
        let inside = ink_in(&bmp, page, damage);
        assert!(inside > 0, "{name}");
        assert_eq!(ink_in(&bmp, page, everything), inside, "{name}");
    }
    let field = filled("text");
    assert_eq!(field.damage_rect(R), Some(R));
    for bad in [
        Rect::new(f32::NAN, 0.0, 10.0, 10.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 10.0),
        Rect::new(0.0, 0.0, 0.0, 10.0),
        Rect::new(0.0, 0.0, 10.0, -1.0),
    ] {
        assert_eq!(field.damage_rect(bad), None, "{bad:?}");
    }
}

/// A field drawn without the window host: the caller's animator on a clock moved by hand, the
/// blink as the caller read it from the system, and plain [`draw`] given a `bool`.
struct Blinker {
    field: FramedField,
    anim: Animator,
    clock: crate::anim::ManualClock,
    blink: Option<Duration>,
    focused: bool,
}

const HALF: Duration = Duration::from_millis(530);

impl Blinker {
    fn new() -> Blinker {
        Blinker {
            field: filled("alpha beta"),
            anim: Animator::new(),
            clock: crate::anim::ManualClock::new(),
            blink: Some(HALF),
            focused: true,
        }
    }

    /// One frame `ms` later: whether the caret is on, and how long until the next deadline.
    /// What is drawn is checked to be what [`draw`] draws with that `bool`.
    fn frame(&mut self, ms: u64) -> (bool, Option<Duration>) {
        use crate::anim::Clock;
        self.clock.advance_ms(ms);
        let now = self.clock.now();
        self.anim.begin_frame(now);
        let caret_on =
            self.field
                .field_mut()
                .blink_caret(&mut self.anim, "field", self.blink, self.focused);
        let look = Look {
            focused: self.focused,
            ..Look::default()
        };
        drawn(&LIGHT, &mut self.field, look, caret_on);
        let next = self.anim.end_frame();
        (caret_on, next.map(|at| at - now))
    }
}

#[test]
fn a_field_drawn_without_cx_blinks_at_the_deadlines_its_animator_gives() {
    let mut b = Blinker::new();
    assert_eq!(b.frame(0), (true, Some(HALF)));
    // Drawn again early for something else: the same phase, and the rest of the wait.
    assert_eq!(b.frame(200), (true, Some(Duration::from_millis(330))));
    assert_eq!(b.frame(330), (false, Some(HALF)));
    assert_eq!(b.frame(530), (true, Some(HALF)));
    assert_eq!(b.frame(530), (false, Some(HALF)));
}

/// Something done to a field between two frames.
type Act<'a> = &'a mut dyn FnMut(&mut FramedField);

#[test]
fn an_edit_or_a_caret_move_shows_the_caret_of_a_field_drawn_without_cx_again() {
    use crate::textfield::FieldInput;
    use std::time::Instant;

    let mut b = Blinker::new();
    let mut input = FieldInput::new();
    let mut gfx = Gfx::new();
    let none = Mods::default();
    let acts: [(&str, Act<'_>); 5] = [
        ("typing", &mut |f| {
            type_key(f, "x");
        }),
        ("Backspace", &mut |f| {
            f.key(&KeyName::Backspace, none, None, false, false);
        }),
        ("a caret key", &mut |f| {
            f.key(&KeyName::Left, none, None, false, false);
        }),
        ("a press in the text", &mut |f| {
            let area = f.input_area(R, 1.0);
            let at = (f.text_rect(R).x + 2.0, R.cy());
            let now = Instant::now();
            input.press(f.field_mut(), &mut gfx, area, at, none, now);
            input.release(f.field_mut(), &mut gfx, area, at, now);
        }),
        ("the clear button", &mut |f| {
            f.clear();
        }),
    ];
    b.frame(0);
    for (what, act) in acts {
        // Into the off phase, then the edit, drawn part of the way through it.
        assert_eq!(b.frame(530), (false, Some(HALF)), "{what}");
        act(&mut b.field);
        assert_eq!(b.frame(100), (true, Some(HALF)), "{what}");
    }
}

#[test]
fn a_field_drawn_without_cx_is_steady_or_dark_with_nothing_to_wake_for() {
    // The system's caret does not blink (`platform::caret_blink_time` gave `None`).
    let mut off = Blinker::new();
    off.blink = None;
    assert_eq!(off.frame(0), (true, None));
    assert_eq!(off.frame(530), (true, None));

    // Motion is reduced.
    let mut reduced = Blinker::new();
    reduced.anim.set_system_reduced(true);
    assert_eq!(reduced.frame(0), (true, None));
    assert_eq!(reduced.frame(530), (true, None));

    // Not focused, and a selection shown: no caret. Focus starts the blink with it shown.
    let mut away = Blinker::new();
    away.focused = false;
    assert_eq!(away.frame(0), (false, None));
    away.focused = true;
    assert_eq!(away.frame(700), (true, Some(HALF)));
    away.field.field_mut().select_all();
    assert_eq!(away.frame(10), (false, None));
}

#[test]
fn the_underline_edge_is_off_by_default_and_draws_nothing_new_until_asked() {
    for (name, pal) in palettes() {
        let mut plain = filled("abc");
        assert!(!plain.underline_edge());
        let mut asked = filled("abc").with_underline_edge();
        asked.set_underline_edge(false);
        for focused in [false, true] {
            let look = Look {
                focused,
                ..Look::default()
            };
            assert_eq!(
                drawn(pal, &mut plain, look, false).pixels,
                drawn(pal, &mut asked, look, false).pixels,
                "turned off, the underline edge changed the field in {name}"
            );
        }
    }
}

#[test]
fn the_underline_edge_rests_on_the_line_with_a_three_to_one_bottom_and_focuses_in_accent() {
    for (name, pal) in [("light", &LIGHT), ("dark", &DARK)] {
        let mut f = filled("abc").with_underline_edge();
        assert!(f.underline_edge());
        let quiet = crate::tokens::legible(mix(pal.line, pal.text, 0.3), pal.field, 3.0);
        assert!(contrast(quiet, pal.field) >= 3.0 - 1e-3, "{name}");
        let rest = drawn(pal, &mut f, Look::default(), false);
        let (cx, bottom) = (R.cx() as usize, R.bottom() as usize);
        assert_eq!(at(&rest, cx, R.y as usize), pal.line, "top in {name}");
        assert_eq!(
            at(&rest, R.x as usize, R.cy() as usize),
            pal.line,
            "side in {name}"
        );
        assert_eq!(at(&rest, cx, bottom - 1), quiet, "bottom edge in {name}");
        assert_eq!(
            at(&rest, cx, bottom - 2),
            pal.field,
            "a one-pixel bottom in {name}"
        );
        let focused = drawn(
            pal,
            &mut f,
            Look {
                focused: true,
                ..Look::default()
            },
            false,
        );
        assert_eq!(
            at(&focused, cx, R.y as usize),
            pal.line,
            "focused top in {name}"
        );
        assert_eq!(
            at(&focused, R.x as usize, R.cy() as usize),
            pal.line,
            "focused side in {name}"
        );
        for dy in 1..=3 {
            assert_eq!(
                at(&focused, cx, bottom - dy),
                pal.accent,
                "underline in {name}"
            );
        }
        assert_eq!(
            at(&focused, cx, bottom - 4),
            pal.field,
            "three pixels deep in {name}"
        );
    }
}

#[test]
fn errors_disabled_fields_and_high_contrast_ignore_the_underline_edge() {
    for (name, pal) in palettes() {
        for look in [
            Look::default(),
            Look {
                disabled: true,
                ..Look::default()
            },
            Look {
                focused: true,
                high_contrast: true,
                ..Look::default()
            },
            Look {
                focused: true,
                ..Look::default()
            },
            Look {
                focused: true,
                disabled: true,
                ..Look::default()
            },
        ] {
            let mut plain = filled("abc");
            let mut asked = filled("abc").with_underline_edge();
            plain.set_error("bad");
            asked.set_error("bad");
            assert_eq!(
                drawn(pal, &mut plain, look, false).pixels,
                drawn(pal, &mut asked, look, false).pixels,
                "an error with the underline edge in {name}"
            );
            plain.clear_error();
            asked.clear_error();
            if look.disabled || high_contrast(pal, look.high_contrast) {
                assert_eq!(
                    drawn(pal, &mut plain, look, false).pixels,
                    drawn(pal, &mut asked, look, false).pixels,
                    "{look:?} with the underline edge in {name}"
                );
            }
        }
    }
}

#[test]
fn the_underline_edge_survives_tiny_and_broken_rectangles() {
    let mut f = filled("abc").with_underline_edge();
    for r in [
        Rect::new(10.0, 10.0, 1.0, 1.0),
        Rect::new(10.0, 10.0, 0.0, 20.0),
        Rect::new(f32::NAN, 10.0, 50.0, 20.0),
        Rect::new(10.0, 10.0, f32::INFINITY, 20.0),
    ] {
        let mut bmp = blank(&LIGHT);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        for focused in [false, true] {
            let look = Look {
                focused,
                ..Look::default()
            };
            draw(&mut p, &LIGHT, r, &mut f, look, true);
        }
    }
}

/// The underline edge at rest, hovered by nothing, focused, with an error and disabled, beside
/// the default frame: `cargo test -p mdshared-ui underline_edge_sheet -- --ignored`, PNGs in
/// `target/specimen/`.
#[test]
#[ignore]
fn underline_edge_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    for (pal, theme) in [(&LIGHT, "light"), (&DARK, "dark")] {
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            let mut bmp = Bitmap::new((520.0 * scale) as u32, (230.0 * scale) as u32);
            bmp.clear(pal.page);
            {
                let mut gfx = Gfx::new();
                let p = &mut Painter::new(&mut bmp, &mut gfx, scale);
                for (col, under) in [false, true].into_iter().enumerate() {
                    let x = 12.0 + 255.0 * col as f32;
                    let rows: [(Look, Option<&str>); 4] = [
                        (Look::default(), None),
                        (
                            Look {
                                focused: true,
                                ..Look::default()
                            },
                            None,
                        ),
                        (Look::default(), Some("Not an address")),
                        (
                            Look {
                                disabled: true,
                                ..Look::default()
                            },
                            None,
                        ),
                    ];
                    for (i, (look, err)) in rows.into_iter().enumerate() {
                        let mut f = filled("someone@example.org").with_placeholder("Address");
                        f.set_underline_edge(under);
                        if let Some(e) = err {
                            f.set_error(e);
                        }
                        let r = Rect::new(x, 12.0 + 52.0 * i as f32, 240.0, 32.0);
                        draw(p, pal, r, &mut f, look, true);
                    }
                }
            }
            bmp.write_png(&out.join(format!("underline-edge-{theme}{suffix}.png")))
                .unwrap();
        }
    }
}

/// Draws each of the four framed controls that carry the focus glow (the field, the combo box,
/// the number field and the token field) into a page `margin` logical px larger than the box on
/// every side, at `scale`, focused or not. Returns the bitmaps in that order.
fn four_controls(pal: &Palette, scale: f32, focused: bool, disabled: bool) -> Vec<Bitmap> {
    use crate::combo::{self, ComboBox};
    use crate::controls::number::{self, NumberField};
    use crate::tokenfield::{self, TokenField};
    let (w, h) = (PAGE_W as f32, PAGE_H as f32);
    let r = Rect::new(10.0, 10.0, 220.0, HEIGHT);
    let page = || {
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        Painter::new(&mut bmp, &mut gfx, scale).fill(Rect::new(0.0, 0.0, w, h), pal.page);
        bmp
    };
    let mut out = Vec::new();
    let mut gfx = Gfx::new();
    let mut bmp = page();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        let look = Look {
            focused,
            disabled,
            ..Look::default()
        };
        draw(&mut p, pal, r, &mut filled("abc"), look, false);
    }
    out.push(bmp);
    let mut bmp = page();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        let look = combo::Look {
            focused,
            disabled,
            ..combo::Look::default()
        };
        let mut c = ComboBox::new(["One", "Two"]).with_text("One");
        combo::draw_combo(&mut p, pal, r, &mut c, look, false);
    }
    out.push(bmp);
    let mut bmp = page();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        let look = number::Look {
            focused,
            disabled,
            ..number::Look::default()
        };
        let mut n = NumberField::new(0.0, 10.0, 1.0, 5.0);
        number::draw(&mut p, pal, r, &mut n, look, false);
    }
    out.push(bmp);
    let mut bmp = page();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        let look = tokenfield::Look {
            focused,
            disabled,
            ..tokenfield::Look::default()
        };
        let mut t = TokenField::new();
        t.push("one");
        let l = t.layout(&mut p, r);
        tokenfield::draw(&mut p, pal, r, &mut t, &l, look, false);
    }
    out.push(bmp);
    out
}

#[test]
fn the_focus_glow_stays_inside_the_rectangle_in_every_framed_control() {
    for (name, pal) in palettes() {
        for scale in [1.0f32, 1.5] {
            let on = four_controls(pal, scale, true, false);
            let off = four_controls(pal, scale, false, false);
            for (i, (a, b)) in on.iter().zip(&off).enumerate() {
                assert_ne!(a.pixels, b.pixels, "control {i} shows no focus in {name}");
                let (w, h) = (a.width as usize, a.height as usize);
                let (x0, y0) = ((R.x * scale) as usize, (R.y * scale) as usize);
                let (x1, y1) = (
                    ((R.right() * scale).ceil() as usize).min(w),
                    ((R.bottom() * scale).ceil() as usize).min(h),
                );
                for y in 0..h {
                    for x in 0..w {
                        let inside = x >= x0 && x < x1 && y >= y0 && y < y1;
                        if !inside {
                            let o = (y * w + x) * 4;
                            assert_eq!(
                                a.pixels[o..o + 4],
                                b.pixels[o..o + 4],
                                "control {i} paints outside its rectangle at {x},{y} in {name} at {scale}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_bottom_edge_has_the_glow_and_no_accent_bar_in_every_framed_control() {
    // At the bottom middle, just inside the border, the pixel is the glow and not the accent
    // bar of before.
    for (name, pal) in palettes() {
        let on = four_controls(pal, 1.0, true, false);
        for (i, b) in on.iter().enumerate() {
            let at_ = |x: f32, y: f32| at(b, x as usize, y as usize);
            let straight = at_(R.cx(), R.bottom() - 2.0);
            if high_contrast(pal, false) {
                assert_eq!(straight, pal.accent, "control {i} is not solid in {name}");
                assert_eq!(
                    at_(R.x + 1.5, R.cy()),
                    pal.accent,
                    "control {i}: no solid side in {name}"
                );
            } else {
                assert_ne!(straight, pal.accent, "control {i} has a bar in {name}");
                assert_ne!(straight, pal.field, "control {i} has no glow in {name}");
                assert_eq!(
                    at_(R.x + 1.5, R.cy()),
                    straight,
                    "control {i}: uneven in {name}"
                );
            }
        }
    }
}

#[test]
fn unfocused_and_disabled_drawing_is_the_plain_frame_without_a_glow() {
    // A focused-but-disabled box draws exactly as a disabled box, and an unfocused field is the
    // frame the field has always had: the palette's field in the quiet edge, nothing more.
    for (name, pal) in palettes() {
        let a = four_controls(pal, 1.0, true, true);
        let b = four_controls(pal, 1.0, false, true);
        for (i, (x, y)) in a.iter().zip(&b).enumerate() {
            assert_eq!(
                x.pixels, y.pixels,
                "a disabled control {i} shows focus in {name}"
            );
        }
        let mut f = FramedField::new();
        let rest = drawn(pal, &mut f, Look::default(), false);
        let mut plain = blank(pal);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut plain, &mut gfx, 1.0);
            let hc = high_contrast(pal, false);
            let edge = if hc {
                pal.line
            } else {
                crate::tokens::legible(mix(pal.line, pal.text, 0.3), pal.field, 3.0)
            };
            p.frame(R, RADIUS, pal.field, edge);
        }
        assert_eq!(
            rest.pixels, plain.pixels,
            "an unfocused field changed in {name}"
        );
    }
}

/// A sheet for a person to look at: a focused field, combo box, number field, token field and
/// date picker, light and dark, at 100% and 150%. `cargo test --release -p mdshared-ui
/// focus_glow_sheet -- --ignored`; PNGs in `$FOCUS_G_OUT` (default `target/specimen`).
#[test]
#[ignore]
fn focus_glow_sheet() {
    use crate::combo::{self, ComboBox};
    use crate::controls::number::{self, NumberField};
    use crate::datepicker::{self, DatePicker, Labels};
    use crate::tokenfield::{self, TokenField};
    let out = match std::env::var("FOCUS_G_OUT") {
        Ok(d) => std::path::PathBuf::from(d),
        Err(_) => std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen"),
    };
    for (pal, theme) in [
        (&LIGHT, "light"),
        (&DARK, "dark"),
        (&HIGH_CONTRAST_LIGHT, "hc-light"),
    ] {
        for (scale, sfx) in [(1.0f32, "100"), (1.5, "150")] {
            let (w, h) = (332.0f32, 250.0f32);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            {
                let p = &mut Painter::new(&mut bmp, &mut gfx, scale);
                p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
                let r = |n: f32| Rect::new(16.0, 14.0 + 46.0 * n, 296.0, 32.0);
                let mut f = filled("someone@example.org");
                draw(
                    p,
                    pal,
                    r(0.0),
                    &mut f,
                    Look {
                        focused: true,
                        ..Look::default()
                    },
                    true,
                );
                let mut c = ComboBox::new(["Segoe UI", "Consolas"]).with_text("Segoe UI");
                let look = combo::Look {
                    focused: true,
                    ..combo::Look::default()
                };
                combo::draw_combo(p, pal, r(1.0), &mut c, look, true);
                let mut n = NumberField::new(0.0, 100.0, 1.0, 42.0);
                let look = number::Look {
                    focused: true,
                    ..number::Look::default()
                };
                number::draw(p, pal, r(2.0), &mut n, look, true);
                let mut t = TokenField::new();
                t.push("anna");
                t.push("ben");
                let l = t.layout(p, r(3.0));
                let look = tokenfield::Look {
                    focused: true,
                    ..tokenfield::Look::default()
                };
                tokenfield::draw(p, pal, r(3.0), &mut t, &l, look, true);
                let mut d = DatePicker::new(crate::datepicker::Date::new(2026, 11, 15));
                let look = datepicker::Look {
                    date_focused: true,
                    ..datepicker::Look::default()
                };
                datepicker::draw(p, pal, r(4.0), &mut d, &Labels::english(), look);
            }
            bmp.write_png(&out.join(format!("focus-{theme}-{sfx}.png")))
                .unwrap();
        }
    }
}

#[test]
fn with_undo_lets_ctrl_z_and_ctrl_y_through_key_and_without_it_they_stay_unused() {
    use crate::keys::{KeyName, Mods};
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    let type_in = |f: &mut FramedField| {
        for c in "mail".chars() {
            let s = c.to_string();
            f.key(&KeyName::Char(c), Mods::default(), Some(&s), false, false);
        }
    };
    let mut plain = FramedField::new();
    type_in(&mut plain);
    assert_eq!(
        plain.key(&KeyName::Char('z'), ctrl, None, false, false),
        Outcome::Unused
    );
    assert_eq!(plain.field().text(), "mail");
    let mut f = FramedField::new().with_undo();
    assert!(f.field().has_undo());
    type_in(&mut f);
    assert_eq!(
        f.key(&KeyName::Char('z'), ctrl, None, false, false),
        Outcome::Used(true)
    );
    assert_eq!(f.field().text(), "");
    assert_eq!(
        f.key(&KeyName::Char('y'), ctrl, None, false, false),
        Outcome::Used(true)
    );
    assert_eq!(f.field().text(), "mail");
}

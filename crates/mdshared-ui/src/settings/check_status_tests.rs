//! Check boxes, row codes and status lines on settings rows ([`super::check_status`]). Drawing
//! is tested by pixels against the toolkit's own check box and against the same form without the
//! mark; geometry as relations between rectangles, never as the width of a font's text.
//!
//! The sheet: `cargo test -p mdshared-ui settings_checkbox_status_sheet -- --ignored`, into the
//! folder in `SPECIMEN_DIR` (else target/specimen/).

use super::{FieldSuffix, Form, Outcome, Row, Slot, Value};
use crate::anim::{Animator, Clock, ManualClock};
use crate::controls::ChoiceLook;
use crate::controls::checkbox::{self, State};
use crate::gfx::{Gfx, Painter, Rect, Rgb};
use crate::infobar::{Severity, severity_colors_in};
use crate::keys::{KeyName, Mods};
use crate::menu::ChipTone;
use crate::theme::{DARK, LIGHT, Palette};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const NONE: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
    control: false,
};
const WINDOW: Rect = Rect::new(0.0, 0.0, 800.0, 520.0);

const SWITCH: u32 = 1;
const MODEL_A: u32 = 2;
const MODEL_B: u32 = 3;
const KEY: u32 = 4;
const TEST: u32 = 5;
const NOTE: u32 = 6;
const NAME: u32 = 7;
const HELPED: u32 = 8;
const OTHER: u32 = 9;

fn rows() -> Vec<Row> {
    vec![
        Row::header("AI"),
        Row::toggle(SWITCH, "Stream answers", true),
        Row::toggle(MODEL_A, "Fast model", true),
        Row::toggle(MODEL_B, "Large model", false),
        Row::text(KEY, "API key", "sk-secret-1234").secret(),
        Row::action(TEST, "Test connection", "Test"),
        Row::toggle(NOTE, "A note", true),
        Row::text(NAME, "Name", "abc"),
        Row::toggle(HELPED, "Helped", false).help("Its own help"),
        Row::toggle(OTHER, "Other", true),
    ]
}

fn form(inline: bool) -> Form {
    let f = Form::new("S", rows());
    if inline { f.inline(560.0) } else { f }
}

struct T {
    f: Form,
    gfx: Gfx,
}

impl T {
    fn new(inline: bool) -> T {
        T::with(form(inline))
    }
    fn with(f: Form) -> T {
        let mut t = T { f, gfx: Gfx::new() };
        t.draw(&LIGHT, 1.0);
        t
    }
    fn draw(&mut self, pal: &Palette, scale: f32) -> Bitmap {
        let mut bmp = Bitmap::new((WINDOW.w * scale) as u32, (WINDOW.h * scale) as u32);
        let mut p = Painter::new(&mut bmp, &mut self.gfx, scale);
        p.fill(WINDOW, pal.page);
        self.f.draw(&mut p, pal, WINDOW, false);
        bmp
    }
    fn row(&self, id: u32) -> usize {
        self.f
            .rows()
            .iter()
            .position(|r| r.id() == Some(id))
            .unwrap()
    }
    fn ctrl(&self, id: u32) -> Rect {
        self.f.control_rect(self.row(id))
    }
    fn rowr(&self, id: u32) -> Rect {
        self.f.rect_of_row(self.row(id))
    }
    fn value(&self, id: u32) -> Value {
        self.f.rows()[self.row(id)].value().unwrap()
    }
    fn click_at(&mut self, x: f32, y: f32) -> Outcome {
        let a = self.f.press(x, y, NONE, 1);
        match self.f.release(x, y) {
            Outcome::None => a,
            o => o,
        }
    }
    fn key(&mut self, k: KeyName) -> Outcome {
        self.f.key(&k, NONE, None)
    }
    fn focus(&mut self, id: u32) {
        assert!(self.f.focus_row(id));
        self.f.focus_visible = true;
    }
}

fn changed(id: u32, v: bool) -> Outcome {
    Outcome::Changed {
        id,
        value: Value::Bool(v),
    }
}

fn pixel(b: &Bitmap, x: u32, y: u32) -> [u8; 4] {
    let i = (y as usize * b.width as usize + x as usize) * 4;
    [
        b.pixels[i],
        b.pixels[i + 1],
        b.pixels[i + 2],
        b.pixels[i + 3],
    ]
}

fn rgb_of(q: [u8; 4]) -> Rgb {
    [q[2], q[1], q[0]]
}

/// The device pixels of `r` at `scale`.
fn dev(r: Rect, scale: f32) -> (u32, u32, u32, u32) {
    (
        (r.x * scale).floor().max(0.0) as u32,
        (r.y * scale).floor().max(0.0) as u32,
        (r.right() * scale).ceil().max(0.0) as u32,
        (r.bottom() * scale).ceil().max(0.0) as u32,
    )
}

fn same_in(a: &Bitmap, b: &Bitmap, r: Rect, scale: f32) -> bool {
    let (x0, y0, x1, y1) = dev(r, scale);
    (y0..y1).all(|y| (x0..x1).all(|x| pixel(a, x, y) == pixel(b, x, y)))
}

fn plain_in(a: &Bitmap, r: Rect, scale: f32, ground: Rgb) -> bool {
    let (x0, y0, x1, y1) = dev(r, scale);
    (y0..y1).all(|y| (x0..x1).all(|x| rgb_of(pixel(a, x, y)) == ground))
}

fn palettes() -> [(&'static str, Palette); 4] {
    [
        ("light", LIGHT),
        ("dark", DARK),
        ("hc-light", HIGH_CONTRAST_LIGHT),
        ("hc-dark", HIGH_CONTRAST_DARK),
    ]
}

/// The toolkit's check box drawn alone on `ground`, at the form's geometry.
fn reference(
    pal: &Palette,
    scale: f32,
    ground: Rgb,
    ctrl: Rect,
    state: State,
    look: ChoiceLook,
) -> Bitmap {
    let mut bmp = Bitmap::new((WINDOW.w * scale) as u32, (WINDOW.h * scale) as u32);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.fill(WINDOW, ground);
    checkbox::draw(&mut p, pal, ctrl.inset(-4.0), "", state, look);
    bmp
}

/// The ground of a form's row: a pixel to the right of the control.
fn ground(t: &T, b: &Bitmap, id: u32, scale: f32) -> Rgb {
    let c = t.ctrl(id);
    let (x, y) = (((c.right() + 7.0) * scale) as u32, (c.cy() * scale) as u32);
    rgb_of(pixel(b, x, y))
}

// ---- the pin ------------------------------------------------------------------------------------

#[test]
fn a_form_with_none_of_the_new_marks_draws_as_before() {
    for inline in [false, true] {
        for (name, pal) in palettes() {
            for scale in [1.0, 1.5] {
                let plain = T::new(inline).draw(&pal, scale).pixels;
                // Marks that do nothing: unknown ids, rows of the wrong kind, empty texts.
                let mut f = form(inline);
                assert!(!f.set_row_code(99, "x"));
                assert!(!f.set_row_code(KEY, "x"));
                assert!(f.set_row_code(SWITCH, ""), "an empty text is a removal");
                assert!(!f.set_status(99, Some(("x".into(), ChipTone::Error))));
                assert!(f.set_status(SWITCH, None));
                assert!(f.set_status(KEY, Some((String::new(), ChipTone::Error))));
                assert!(!f.show_as_checkbox(KEY));
                assert!(!f.show_as_checkbox(99));
                assert!(!f.show_as_switch(99));
                assert!(
                    T::with(f).draw(&pal, scale).pixels == plain,
                    "{name} {inline} {scale}"
                );
                // A mark put on and taken off again.
                let mut t = T::new(inline);
                t.f.show_as_checkbox(MODEL_A);
                t.f.set_row_code(MODEL_A, "gpt");
                t.f.set_status(TEST, Some(("Ok".into(), ChipTone::Success)));
                assert!(t.draw(&pal, scale).pixels != plain);
                t.f.show_as_switch(MODEL_A);
                t.f.set_row_code(MODEL_A, "");
                t.f.set_status(TEST, None);
                assert!(
                    t.draw(&pal, scale).pixels == plain,
                    "{name} {inline} {scale}"
                );
            }
        }
    }
}

#[test]
fn a_form_with_none_of_the_new_marks_hits_and_keys_as_before() {
    let mut t = T::new(true);
    let c = t.ctrl(SWITCH);
    assert_eq!((c.w, c.h), (40.0, 20.0));
    // The label is no hit on a switch row; the switch is.
    let r = t.rowr(SWITCH);
    assert_eq!(t.click_at(r.x + 14.0, r.cy()), Outcome::None);
    assert_eq!(t.click_at(c.cx(), c.cy()), changed(SWITCH, false));
    t.focus(SWITCH);
    assert_eq!(t.key(KeyName::Right), changed(SWITCH, true));
    assert_eq!(t.key(KeyName::Left), changed(SWITCH, false));
}

// ---- the check box ------------------------------------------------------------------------------

#[test]
fn a_checkbox_row_draws_the_toolkits_check_box_where_the_switch_ended() {
    for inline in [false, true] {
        for (name, pal) in palettes() {
            for scale in [1.0, 1.5] {
                let mut t = T::new(inline);
                let switch_right = t.ctrl(SWITCH).right();
                assert!(t.f.show_as_checkbox(MODEL_A));
                assert!(t.f.show_as_checkbox(MODEL_B));
                let b = t.draw(&pal, scale);
                for (id, state) in [(MODEL_A, State::Checked), (MODEL_B, State::Unchecked)] {
                    let c = t.ctrl(id);
                    assert_eq!((c.w, c.h), (18.0, 18.0), "{name}");
                    assert_eq!(c.right(), switch_right);
                    let g = ground(&t, &b, id, scale);
                    let want = reference(&pal, scale, g, c, state, ChoiceLook::default());
                    assert!(
                        same_in(&b, &want, c.inset(-7.0), scale),
                        "{name} {inline} {scale} {id}"
                    );
                    // The switch's old left part is plain ground.
                    let left = Rect::new(c.x - 22.0, c.y, 21.0, c.h);
                    assert!(plain_in(&b, left, scale, g), "{name} {inline} {scale}");
                }
            }
        }
    }
}

#[test]
fn a_press_anywhere_on_a_checkbox_row_flips_it_and_an_unmarked_toggles_label_does_nothing() {
    for inline in [false, true] {
        let mut t = T::new(inline);
        t.f.show_as_checkbox(MODEL_A);
        t.draw(&LIGHT, 1.0);
        let r = t.rowr(MODEL_A);
        assert_eq!(t.click_at(r.x + 14.0, r.cy()), changed(MODEL_A, false));
        assert_eq!(t.value(MODEL_A), Value::Bool(false));
        let c = t.ctrl(MODEL_A);
        assert_eq!(t.click_at(c.cx(), c.cy()), changed(MODEL_A, true));
        // Between the label and the box, where the switch has no hit.
        assert_eq!(
            t.click_at(r.right() - 60.0, r.cy()),
            changed(MODEL_A, false)
        );
        let s = t.rowr(SWITCH);
        assert_eq!(t.click_at(s.x + 14.0, s.cy()), Outcome::None);
        assert_eq!(t.value(SWITCH), Value::Bool(true));
    }
}

#[test]
fn space_and_enter_flip_a_checkbox_row_and_left_and_right_are_unused() {
    let mut t = T::new(false);
    t.f.show_as_checkbox(MODEL_A);
    t.focus(MODEL_A);
    assert_eq!(t.key(KeyName::Space), changed(MODEL_A, false));
    assert_eq!(t.key(KeyName::Enter), changed(MODEL_A, true));
    for _ in 0..2 {
        assert_eq!(t.key(KeyName::Left), Outcome::Unused);
        assert_eq!(t.key(KeyName::Right), Outcome::Unused);
        assert_eq!(t.value(MODEL_A), Value::Bool(true));
    }
    t.key(KeyName::Space);
    assert_eq!(t.key(KeyName::Left), Outcome::Unused);
    assert_eq!(t.key(KeyName::Right), Outcome::Unused);
    assert_eq!(t.value(MODEL_A), Value::Bool(false));
}

#[test]
fn a_cancelled_or_moved_off_press_on_a_checkbox_row_changes_nothing() {
    let mut t = T::new(false);
    t.f.show_as_checkbox(MODEL_A);
    let r = t.rowr(MODEL_A);
    t.f.press(r.x + 14.0, r.cy(), NONE, 1);
    t.f.cancel();
    assert_eq!(t.f.release(r.x + 14.0, r.cy()), Outcome::None);
    assert_eq!(t.value(MODEL_A), Value::Bool(true));
    // Pressed here, let go on another row.
    let o = t.rowr(OTHER);
    t.f.press(r.x + 14.0, r.cy(), NONE, 1);
    assert_eq!(t.f.release(o.x + 14.0, o.cy()), Outcome::None);
    assert_eq!(t.value(MODEL_A), Value::Bool(true));
    assert_eq!(t.value(OTHER), Value::Bool(true));
    // Let go outside the card.
    t.f.press(r.x + 14.0, r.cy(), NONE, 1);
    assert_eq!(t.f.release(-50.0, -50.0), Outcome::None);
    assert_eq!(t.value(MODEL_A), Value::Bool(true));
}

#[test]
fn a_hovered_pressed_focused_and_disabled_checkbox_draw_their_choice_looks() {
    for (name, pal) in palettes() {
        for scale in [1.0, 1.5] {
            let cases: [(&str, ChoiceLook); 4] = [
                (
                    "hover",
                    ChoiceLook {
                        hovered: true,
                        ..Default::default()
                    },
                ),
                (
                    "press",
                    ChoiceLook {
                        hovered: true,
                        pressed: true,
                        ..Default::default()
                    },
                ),
                (
                    "focus",
                    ChoiceLook {
                        focused: true,
                        ..Default::default()
                    },
                ),
                (
                    "off",
                    ChoiceLook {
                        disabled: true,
                        ..Default::default()
                    },
                ),
            ];
            for (what, look) in cases {
                let mut t = T::new(true);
                t.f.show_as_checkbox(MODEL_A);
                t.draw(&pal, scale);
                let mut c = t.ctrl(MODEL_A);
                match what {
                    "hover" => {
                        t.f.pointer_move(c.cx(), c.cy());
                    }
                    "press" => {
                        t.f.pointer_move(c.cx(), c.cy());
                        t.f.press(c.cx(), c.cy(), NONE, 1);
                    }
                    "focus" => t.focus(MODEL_A),
                    _ => {
                        t.f.set_disabled(MODEL_A, Some("Not now".into()));
                    }
                }
                let b = t.draw(&pal, scale);
                c = t.ctrl(MODEL_A);
                let g = ground(&t, &b, MODEL_A, scale);
                let want = reference(&pal, scale, g, c, State::Checked, look);
                assert!(
                    same_in(&b, &want, c.inset(-7.0), scale),
                    "{name} {what} {scale}"
                );
            }
        }
    }
}

#[test]
fn a_checkbox_row_is_as_tall_as_the_switch_row() {
    for inline in [false, true] {
        let mut t = T::new(inline);
        let before = t.rowr(MODEL_A);
        let help_before = t.rowr(HELPED);
        t.f.show_as_checkbox(MODEL_A);
        t.f.show_as_checkbox(HELPED);
        t.draw(&LIGHT, 1.0);
        assert_eq!(t.rowr(MODEL_A), before);
        assert_eq!(t.rowr(HELPED), help_before);
        // Centred on the row, at the switch's right edge.
        let c = t.ctrl(MODEL_A);
        assert!((c.cy() - before.cy()).abs() <= 0.5);
        assert_eq!(c.right(), t.ctrl(SWITCH).right());
    }
}

#[test]
fn show_as_switch_gives_back_the_unmarked_pixels() {
    let plain = T::new(true).draw(&DARK, 1.5).pixels;
    let mut t = T::new(true);
    assert!(t.f.show_as_checkbox(MODEL_A));
    assert!(t.draw(&DARK, 1.5).pixels != plain);
    assert!(t.f.show_as_switch(MODEL_A));
    assert!(t.draw(&DARK, 1.5).pixels == plain);
}

#[test]
fn set_rows_keeps_the_new_marks_by_id() {
    let mut t = T::new(true);
    t.f.show_as_checkbox(MODEL_A);
    t.f.set_row_code(MODEL_A, "fast-1");
    t.f.set_status(TEST, Some(("Connected.".into(), ChipTone::Success)));
    let before = t.draw(&LIGHT, 1.0).pixels;
    t.f.set_rows(rows());
    assert!(t.draw(&LIGHT, 1.0).pixels == before);
    assert_eq!(t.ctrl(MODEL_A).w, 18.0);
    // A row that comes back as another kind keeps its mark but draws nothing from it.
    let mut other = rows();
    other[2] = Row::text(MODEL_A, "Fast model", "x");
    t.f.set_rows(other.clone());
    let b = t.draw(&LIGHT, 1.0).pixels;
    let mut fresh = Form::new("S", other).inline(560.0);
    fresh.set_status(TEST, Some(("Connected.".into(), ChipTone::Success)));
    assert!(T::with(fresh).draw(&LIGHT, 1.0).pixels == b);
}

#[test]
fn the_marks_refuse_rows_that_are_not_toggles_and_a_note_wins() {
    let mut f = form(true);
    assert!(!f.show_as_checkbox(NAME));
    assert!(!f.show_as_switch(TEST));
    assert!(!f.set_row_code(NAME, "x"));
    assert!(!f.set_row_code(TEST, "x"));
    assert!(f.set_row_code(MODEL_A, "x"));
    // A note shows its label only, whatever it was marked with.
    let mut want = form(true);
    want.show_as_note(NOTE);
    let mut want = T::with(want);
    let w = want.draw(&LIGHT, 1.0);
    f.show_as_note(NOTE);
    f.show_as_checkbox(NOTE);
    f.set_row_code(NOTE, "code");
    f.set_status(NOTE, Some(("Hidden".into(), ChipTone::Error)));
    f.set_row_code(MODEL_A, "");
    let mut t = T::with(f);
    let b = t.draw(&LIGHT, 1.0);
    assert_eq!(t.rowr(NOTE), want.rowr(NOTE));
    assert_eq!(t.f.control_rect(t.row(NOTE)), Rect::default());
    assert!(b.pixels == w.pixels);
}

#[test]
fn the_animated_form_draws_a_checkbox_row_as_draw_does_on_every_frame() {
    let mut t = T::new(true);
    t.f.show_as_checkbox(MODEL_A);
    t.f.show_as_checkbox(MODEL_B);
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    let mut frame = |t: &mut T, ms: u64| {
        clock.advance_ms(ms);
        anim.begin_frame(clock.now());
        let mut bmp = Bitmap::new(WINDOW.w as u32, WINDOW.h as u32);
        {
            let mut p = Painter::new(&mut bmp, &mut t.gfx, 1.0);
            p.fill(WINDOW, LIGHT.page);
            t.f.draw_animated(&mut p, &LIGHT, WINDOW, false, &mut anim, "s");
        }
        anim.end_frame();
        (bmp, anim.animating())
    };
    frame(&mut t, 16);
    // A value change shows at once, with the clock hardly moved.
    let r = t.rowr(MODEL_B);
    assert_eq!(t.click_at(r.x + 14.0, r.cy()), changed(MODEL_B, true));
    t.f.pointer_move(-10.0, -10.0);
    let (a, _) = frame(&mut t, 1);
    let plain = t.draw(&LIGHT, 1.0);
    let c = t.ctrl(MODEL_B);
    assert!(same_in(&a, &plain, c.inset(-8.0), 1.0));
    let (a, _) = frame(&mut t, 16);
    assert!(same_in(&a, &plain, c.inset(-8.0), 1.0));
}

// ---- the status ---------------------------------------------------------------------------------

fn neutral() -> Option<(String, ChipTone)> {
    Some(("Connected.".to_string(), ChipTone::Neutral))
}

#[test]
fn a_neutral_status_draws_as_describe_action_draws_the_same_text() {
    for inline in [false, true] {
        for (_, pal) in palettes() {
            let mut a = T::new(inline);
            assert!(a.f.describe_action(TEST, "Connected."));
            let mut b = T::new(inline);
            assert!(b.f.set_status(TEST, neutral()));
            assert!(a.draw(&pal, 1.5).pixels == b.draw(&pal, 1.5).pixels);
        }
    }
}

fn dist(a: Rgb, b: Rgb) -> i32 {
    (0..3)
        .map(|k| (i32::from(a[k]) - i32::from(b[k])).pow(2))
        .sum()
}

#[test]
fn a_toned_status_differs_only_in_its_help_line_and_leans_to_the_tones_ink() {
    for (name, pal) in palettes() {
        for (tone, severity) in [
            (ChipTone::Success, Severity::Success),
            (ChipTone::Warning, Severity::Warning),
            (ChipTone::Error, Severity::Error),
            (ChipTone::Info, Severity::Info),
        ] {
            let mut base = T::new(true);
            base.f.set_status(TEST, neutral());
            let a = base.draw(&pal, 1.0);
            let mut t = T::new(true);
            t.f.set_status(TEST, Some(("Connected.".into(), tone)));
            let b = t.draw(&pal, 1.0);
            let r = t.rowr(TEST);
            let ctrl = t.ctrl(TEST);
            let ink = severity_colors_in(severity, &pal, false).ink;
            let (mut lean, mut away) = (0, 0);
            let (mut nearest_a, mut nearest_b) = (i32::MAX, i32::MAX);
            for y in 0..a.height {
                for x in 0..a.width {
                    let (p, q) = (pixel(&a, x, y), pixel(&b, x, y));
                    if p == q {
                        continue;
                    }
                    // Every changed pixel is in the help line: left of the button, below the
                    // label's centre, inside the row.
                    let (fx, fy) = (x as f32, y as f32);
                    assert!(
                        fx < ctrl.x && fy > r.cy() && fy < r.bottom(),
                        "{name} {tone:?} changed {x},{y}"
                    );
                    nearest_a = nearest_a.min(dist(rgb_of(p), ink));
                    nearest_b = nearest_b.min(dist(rgb_of(q), ink));
                    if dist(rgb_of(q), ink) < dist(rgb_of(p), ink) {
                        lean += 1;
                    } else {
                        away += 1;
                    }
                }
            }
            assert!(lean > 0, "{name} {tone:?}: {lean} lean, {away} away");
            assert!(nearest_b < nearest_a, "{name} {tone:?} reaches the ink");
        }
    }
}

#[test]
fn a_status_makes_a_row_without_help_as_tall_as_one_with_help_and_none_takes_it_back() {
    for inline in [false, true] {
        let mut t = T::new(inline);
        let plain = t.rowr(TEST).h;
        let mut g = T::new(inline);
        g.f.describe_action(TEST, "x");
        g.draw(&LIGHT, 1.0);
        let with_help = g.rowr(TEST).h;
        assert!(with_help > plain);
        assert!(t.f.set_status(TEST, neutral()));
        t.draw(&LIGHT, 1.0);
        assert_eq!(t.rowr(TEST).h, with_help);
        assert!(t.f.set_status(TEST, None));
        t.draw(&LIGHT, 1.0);
        assert_eq!(t.rowr(TEST).h, plain);
    }
}

#[test]
fn a_disabled_reason_wins_over_a_status_and_a_status_wins_over_describe_action_and_row_help() {
    let mut t = T::new(true);
    t.f.describe_action(TEST, "Described");
    t.f.set_status(HELPED, neutral());
    assert_eq!(t.f.help_of(t.row(HELPED)), "Connected.");
    assert_eq!(t.f.help_of(t.row(TEST)), "Described");
    t.f.set_status(TEST, Some(("Status".into(), ChipTone::Error)));
    assert_eq!(t.f.help_of(t.row(TEST)), "Status");
    t.f.set_disabled(TEST, Some("Needs a key".into()));
    assert_eq!(t.f.help_of(t.row(TEST)), "Needs a key");
    t.f.set_disabled(TEST, None);
    assert_eq!(t.f.help_of(t.row(TEST)), "Status");
    t.f.set_status(TEST, None);
    assert_eq!(t.f.help_of(t.row(TEST)), "Described");
    t.f.show_as_note(TEST);
    t.f.set_status(TEST, Some(("Status".into(), ChipTone::Error)));
    assert_eq!(t.f.help_of(t.row(TEST)), "");
}

#[test]
fn set_high_contrast_changes_nothing_a_status_or_checkbox_draws() {
    for (_, pal) in palettes() {
        let mut t = T::new(true);
        t.f.show_as_checkbox(MODEL_A);
        t.f.set_row_code(MODEL_A, "fast");
        t.f.set_status(TEST, Some(("Bad".into(), ChipTone::Error)));
        let a = t.draw(&pal, 1.0).pixels;
        assert!(t.f.set_high_contrast(true));
        assert!(t.draw(&pal, 1.0).pixels == a);
    }
}

fn keyed(inline: bool) -> T {
    let mut t = T::new(inline);
    t.f.show_with_suffix(
        KEY,
        FieldSuffix::new()
            .show_secret("Show", "Hide")
            .button("Test"),
    );
    t.draw(&LIGHT, 1.0);
    t
}

#[test]
fn a_status_on_a_text_row_with_a_suffix_sits_in_the_help_slot_and_moves_no_part() {
    for inline in [false, true] {
        let mut t = keyed(inline);
        let i = t.row(KEY);
        let slots = |t: &T| {
            let r = t.rowr(KEY);
            let boxes = [Slot::Field, Slot::ShowSecret, Slot::Button].map(|s| t.f.slot_rect(i, s));
            (r, boxes)
        };
        let (r0, s0) = slots(&t);
        let a = t.draw(&LIGHT, 1.0);
        let text = Some(("Could not reach it.".to_string(), ChipTone::Error));
        assert!(t.f.set_status(KEY, text));
        let b = t.draw(&LIGHT, 1.0);
        let (r1, s1) = slots(&t);
        assert!(r1.h > r0.h, "the row is taller");
        assert_eq!(t.f.help_of(i), "Could not reach it.");
        for k in 0..3 {
            // The same size and x, and the same place against the row's centre.
            assert!(s1[k].w > 0.0);
            assert_eq!((s0[k].x, s0[k].w, s0[k].h), (s1[k].x, s1[k].w, s1[k].h));
            assert!(((s0[k].cy() - r0.cy()) - (s1[k].cy() - r1.cy())).abs() <= 0.5);
            assert_eq!(t.f.control_rect(i).w, super::TEXT_W);
        }
        // The line is under the label, left of the box, and the box's own pixels are as before
        // (the row moved with its centre only if the rows above are as tall as before).
        assert_eq!(r0.y, r1.y);
        let help = Rect::new(
            r1.x + 12.0,
            r1.cy() + 2.0,
            s1[0].x - r1.x - 24.0,
            r1.h / 2.0 - 4.0,
        );
        let none = Rect::new(help.x, r0.y, help.w, 1.0);
        assert!(!same_in(&a, &b, help, 1.0), "the line is drawn there");
        assert!(same_in(&a, &b, none, 1.0));
        // The button still takes a click and reports it as before.
        let btn = s1[2];
        assert_eq!(t.click_at(btn.cx(), btn.cy()), Outcome::Action(KEY));
        assert_eq!(t.f.take_control_press().map(|p| p.slot), Some(Slot::Button));
        // A click on the Show word is the Show word's.
        let show = s1[1];
        assert_eq!(t.click_at(show.cx(), show.cy()), Outcome::Redraw);
        assert!(t.f.is_secret_shown(KEY));
    }
}

// ---- the code -----------------------------------------------------------------------------------

#[test]
fn a_code_text_draws_only_between_the_label_and_the_control() {
    for inline in [false, true] {
        for scale in [1.0, 1.5] {
            let mut t = T::new(inline);
            t.f.show_as_checkbox(MODEL_A);
            let plain = t.draw(&LIGHT, scale);
            assert!(t.f.set_row_code(MODEL_A, "model-id-7"));
            let b = t.draw(&LIGHT, scale);
            let r = t.rowr(MODEL_A);
            let c = t.ctrl(MODEL_A);
            assert!(!same_in(&plain, &b, r, scale));
            // Everything from 11 px before the control on is as before, and so is everything
            // above and below the row.
            let from = c.x - 11.0;
            assert!(same_in(
                &plain,
                &b,
                Rect::new(from, r.y, WINDOW.w - from, r.h),
                scale
            ));
            assert!(same_in(
                &plain,
                &b,
                Rect::new(0.0, 0.0, WINDOW.w, r.y),
                scale
            ));
            assert!(same_in(
                &plain,
                &b,
                Rect::new(0.0, r.bottom(), WINDOW.w, WINDOW.h - r.bottom()),
                scale
            ));
            // An empty text gives back the plain pixels.
            assert!(t.f.set_row_code(MODEL_A, ""));
            assert!(t.draw(&LIGHT, scale).pixels == plain.pixels);
            // The code works on a switch too, ending before it.
            let mut s = T::new(inline);
            let before = s.draw(&LIGHT, scale);
            assert!(s.f.set_row_code(SWITCH, "x1"));
            let after = s.draw(&LIGHT, scale);
            let (r, c) = (s.rowr(SWITCH), s.ctrl(SWITCH));
            assert!(!same_in(&before, &after, r, scale));
            let from = c.x - 11.0;
            assert!(same_in(
                &before,
                &after,
                Rect::new(from, r.y, WINDOW.w - from, r.h),
                scale
            ));
        }
    }
}

#[test]
fn a_very_long_code_text_leaves_the_label_its_first_40_px() {
    for inline in [false, true] {
        let mut t = T::new(inline);
        t.f.show_as_checkbox(MODEL_A);
        let plain = t.draw(&LIGHT, 1.0);
        assert!(t.f.set_row_code(MODEL_A, "m".repeat(400)));
        let b = t.draw(&LIGHT, 1.0);
        let r = t.rowr(MODEL_A);
        let c = t.ctrl(MODEL_A);
        let label_x = if inline {
            t.f.inline_label_x(t.row(MODEL_A), r)
        } else {
            r.x + 12.0
        };
        assert!(same_in(&plain, &b, Rect::new(label_x, r.y, 40.0, r.h), 1.0));
        assert!(!same_in(&plain, &b, r, 1.0), "the code is drawn");
        // Nothing reaches the control, and the code stays inside the row.
        assert!(same_in(&plain, &b, c.inset(-4.0), 1.0));
        assert!(same_in(&plain, &b, Rect::new(0.0, 0.0, r.x, WINDOW.h), 1.0));
    }
}

// ---- nonsense -----------------------------------------------------------------------------------

#[test]
fn nonsense_ids_and_empty_forms_do_not_panic() {
    let mut f = Form::new("", Vec::new());
    for id in [0, 1, u32::MAX] {
        assert!(!f.show_as_checkbox(id));
        assert!(!f.show_as_switch(id));
        assert!(!f.set_row_code(id, "x"));
        assert!(!f.set_row_code(id, ""));
        assert!(!f.set_status(id, Some(("x".into(), ChipTone::Warning))));
        assert!(!f.set_status(id, None));
    }
    let mut t = T::with(f);
    t.draw(&LIGHT, 1.0);
    t.f.set_rows(rows());
    t.f.show_as_checkbox(MODEL_A);
    t.f.set_row_code(MODEL_A, "\u{0}\n\u{202e}\u{e9}\u{1f600}");
    t.f.set_status(MODEL_A, Some(("\n\t".repeat(50), ChipTone::Error)));
    t.f.set_status(u32::MAX, neutral());
    for scale in [0.0, f32::NAN, 1.0] {
        let mut bmp = Bitmap::new(200, 100);
        let mut p = Painter::new(&mut bmp, &mut t.gfx, scale);
        t.f.draw(&mut p, &LIGHT, Rect::new(0.0, 0.0, 200.0, 100.0), false);
    }
    for w in [0.0, -5.0, f32::NAN, f32::INFINITY] {
        let mut bmp = Bitmap::new(64, 64);
        let mut p = Painter::new(&mut bmp, &mut t.gfx, 1.0);
        t.f.draw(&mut p, &LIGHT, Rect::new(0.0, 0.0, w, w), false);
    }
    // A seeded walk of marks and events.
    let mut s: u32 = 0x1234_5678;
    let mut next = move || {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        s >> 8
    };
    let mut t = T::new(true);
    for _ in 0..300 {
        let id = next() % 11;
        match next() % 7 {
            0 => {
                t.f.show_as_checkbox(id);
            }
            1 => {
                t.f.show_as_switch(id);
            }
            2 => {
                t.f.set_row_code(id, ["", "a", "long-code-text"][(next() % 3) as usize]);
            }
            3 => {
                let tone =
                    [ChipTone::Neutral, ChipTone::Success, ChipTone::Error][(next() % 3) as usize];
                let on = next() % 2 == 0;
                t.f.set_status(id, on.then(|| ("s".to_string(), tone)));
            }
            4 => {
                t.click_at((next() % 800) as f32, (next() % 520) as f32);
            }
            5 => {
                let k = [KeyName::Space, KeyName::Left, KeyName::Tab, KeyName::Down]
                    [(next() % 4) as usize]
                    .clone();
                t.key(k);
            }
            _ => {
                t.draw(&LIGHT, 1.0);
            }
        }
    }
}

// ---- the sheet ----------------------------------------------------------------------------------

/// Writes the specimens a person looks at: mdmail's AI settings page with check-box rows, row
/// codes, status lines and an API-key row with Show and Test, in four states one under the
/// other (at rest, the keyboard on a box, hover, disabled rows with the key shown). Into the
/// folder in `SPECIMEN_DIR`, else `target/specimen/`.
#[test]
#[ignore = "writes PNGs for a person to look at"]
fn settings_checkbox_status_sheet() {
    let dir = std::env::var("SPECIMEN_DIR").map_or_else(
        |_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen"),
        std::path::PathBuf::from,
    );
    std::fs::create_dir_all(&dir).unwrap();
    for (name, pal) in palettes() {
        for (scale, tag) in [(1.0, ""), (1.5, "-150")] {
            for (inline, kind) in [(true, "inline"), (false, "dialog")] {
                let bmp = sheet(&pal, scale, inline);
                let file = format!("settings-checkbox-status-{kind}-{name}{tag}.png");
                bmp.write_png(&dir.join(file)).unwrap();
            }
        }
    }
}

const STATES: usize = 4;

fn sheet(pal: &Palette, scale: f32, inline: bool) -> Bitmap {
    let page = Rect::new(0.0, 0.0, 640.0, 470.0);
    let (w, h) = ((page.w * scale) as u32, (page.h * scale) as u32);
    let mut out = Bitmap::new(w, h * STATES as u32);
    let mut gfx = Gfx::new();
    for n in 0..STATES {
        let base = vec![
            Row::header("AI assistant"),
            Row::toggle(1, "Stream answers", true),
            Row::toggle(2, "Claude Sonnet", true),
            Row::toggle(3, "Claude Haiku", false),
            Row::toggle(4, "Offline model", true),
            Row::toggle(
                5,
                "A model whose label is long enough to need cutting",
                true,
            ),
            Row::text(6, "API key", "sk-ant-api03-1234567890").secret(),
            Row::action(7, "Test connection", "Test"),
            Row::action(8, "Get the list", "Get"),
            Row::text(9, "Endpoint", "https://api.example.com/v1"),
        ];
        let mut f = Form::new("Settings", base);
        if inline {
            f = f.inline(560.0);
        }
        for id in [2, 3, 4, 5] {
            f.show_as_checkbox(id);
        }
        f.set_row_code(2, "claude-sonnet-4-5");
        f.set_row_code(3, "claude-haiku-4-5");
        f.set_row_code(4, "llama3:8b");
        f.set_row_code(5, "an-extremely-long-model-identifier-with-odd-habits");
        f.show_with_suffix(
            6,
            FieldSuffix::new()
                .show_secret("Show", "Hide")
                .button("Test"),
        );
        f.set_status(6, Some(("Connected.".into(), ChipTone::Success)));
        f.set_status(7, Some(("Testing...".into(), ChipTone::Neutral)));
        f.set_status(
            8,
            Some(("Could not reach the server.".into(), ChipTone::Error)),
        );
        f.set_status(
            9,
            Some(("Uses a plain connection.".into(), ChipTone::Warning)),
        );
        let mut bmp = Bitmap::new(w, h);
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            f.layout(&mut p, page);
        }
        match n {
            1 => {
                f.focus_row(3);
                f.focus_visible = true;
            }
            2 => {
                let i = f.rows().iter().position(|r| r.id() == Some(2)).unwrap();
                let r = f.rect_of_row(i);
                f.pointer_move(r.x + 20.0, r.cy());
            }
            3 => {
                f.set_disabled(3, Some("Needs a key".into()));
                f.set_disabled(4, Some("Not installed".into()));
                f.set_secret_shown(6, true);
            }
            _ => {}
        }
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            p.fill(page, pal.page);
            f.draw(&mut p, pal, page, false);
        }
        let row = (w * 4) as usize;
        for y in 0..h as usize {
            let to = (n * h as usize + y) * row;
            out.pixels[to..to + row].copy_from_slice(&bmp.pixels[y * row..(y + 1) * row]);
        }
    }
    out
}

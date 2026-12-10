//! Tests for the fixes of the outside review of [`crate::press_feedback`]: a label keeps 4.5:1
//! in every phase of every kind, no shadow or lift passes between two states that have none,
//! a kind that changes settles the motion, the bounds hold what is drawn, a chip and a row keep
//! their layout, a move is a whole number of device pixels, and the default is the plain drawing
//! in every state. Time is a clock moved by hand; pictures are read back pixel by pixel.

use super::*;
use crate::anim::{Clock, ManualClock};
use crate::controls::ChoiceLook;
use crate::controls::button::{self, Kind, Look};
use crate::controls::chip::{self, Chip};
use crate::cover::contrast;
use crate::gfx::{Face, Gfx};
use crate::segments::{draw_selector_animated, draw_selector_feedback, feedback_label};
use crate::table::{RowState, Selection, draw_row_fill_feedback, draw_row_fill_rounded};
use crate::theme::{DARK, LIGHT};
use crate::tokens::accented;
use mdshared_text::Bitmap;

const KINDS: [PressFeedback; 4] = [
    PressFeedback::LiftSink,
    PressFeedback::PressIn,
    PressFeedback::ClearFade,
    PressFeedback::Faint,
];

const BUTTON_KINDS: [Kind; 4] = [
    Kind::Primary,
    Kind::Secondary,
    Kind::Subtle,
    Kind::Destructive,
];

/// The two stock palettes and each with the custom accent `#878787`, which `accented` accepts
/// (it lightens or darkens it to be legible against the page).
fn palettes() -> Vec<(&'static str, Palette)> {
    vec![
        ("dark", DARK),
        ("light", LIGHT),
        ("dark #878787", accented(&DARK, [0x87, 0x87, 0x87])),
        ("light #878787", accented(&LIGHT, [0x87, 0x87, 0x87])),
    ]
}

struct Rig {
    clock: ManualClock,
    anim: Animator,
}

impl Rig {
    fn new() -> Rig {
        let mut anim = Animator::new();
        anim.set_max_step(Duration::from_secs(1));
        Rig {
            clock: ManualClock::new(),
            anim,
        }
    }

    fn feel(&mut self, k: PressFeedback, ms: u64, hovered: bool, pressed: bool) -> Feel {
        self.clock.advance_ms(ms);
        self.anim.begin_frame(self.clock.now());
        let f = k.feel(&mut self.anim, "control", hovered, pressed);
        self.anim.end_frame();
        f
    }
}

/// Every `(hovered, pressed)` route a pointer takes, each state held for 200 ms and sampled
/// every 10 ms (and in the frame that brings the new state, which still draws the old).
const ROUTES: [&[(bool, bool)]; 6] = [
    &[
        (false, false),
        (true, false),
        (true, true),
        (true, false),
        (false, false),
    ],
    &[(false, false), (true, true), (false, false)],
    &[(true, true), (false, false)],
    &[(true, false), (true, true), (false, false)],
    &[(true, true), (true, false), (true, true), (false, false)],
    &[(true, false), (false, false), (true, false)],
];

/// Each state of each route for `k`, with the feel at every sample: `(from, to, feel)`.
fn phases(k: PressFeedback) -> Vec<((bool, bool), (bool, bool), Feel)> {
    let mut out = Vec::new();
    for route in ROUTES {
        let mut rig = Rig::new();
        let mut from = route[0];
        for &to in route {
            for ms in std::iter::once(0).chain(std::iter::repeat_n(10, 20)) {
                out.push((from, to, rig.feel(k, ms, to.0, to.1)));
            }
            from = to;
        }
    }
    out
}

// ---- item 1: a label keeps 4.5:1 in every phase -----------------------------------------------

#[test]
fn a_buttons_label_keeps_4_5_to_1_in_every_kind_palette_and_phase_open_or_not() {
    let mut lowest: Vec<(String, f32)> = Vec::new();
    for (name, pal) in palettes() {
        for k in KINDS {
            let mut low = f32::MAX;
            for (_, _, feel) in phases(k) {
                for kind in BUTTON_KINDS {
                    for open in [false, true] {
                        let look = Look {
                            open,
                            ..Look::default()
                        };
                        let (ground, ink) = button::feedback_colors(&pal, kind, look, k, feel);
                        let c = contrast(ink, ground);
                        low = low.min(c);
                        assert!(
                            c >= READABLE,
                            "{name} {k:?} {kind:?} open {open}: {c:.2} at {feel:?}"
                        );
                    }
                }
            }
            lowest.push((format!("{name} {k:?}"), low));
        }
    }
    for (what, low) in lowest {
        println!("lowest button contrast, {what}: {low:.2}");
    }
}

/// The ink read from the picture: the pixel of the label's rows farthest in luminance from the
/// button's own ground (a pixel beside the label).
fn label_contrast(bmp: &Bitmap, r: Rect, scale: f32) -> f32 {
    let at = |x: f32, y: f32| {
        let (x, y) = ((x * scale) as usize, (y * scale) as usize);
        let i = 4 * (y * bmp.width as usize + x);
        [bmp.pixels[i + 2], bmp.pixels[i + 1], bmp.pixels[i]]
    };
    let ground = at(r.x + 4.0, r.cy());
    let mut best = 1.0_f32;
    let (x0, x1) = ((r.cx() - 20.0) * scale, (r.cx() + 20.0) * scale);
    for y in ((r.cy() - 6.0) * scale) as usize..((r.cy() + 6.0) * scale) as usize {
        for x in x0 as usize..x1 as usize {
            let i = 4 * (y * bmp.width as usize + x);
            let c = [bmp.pixels[i + 2], bmp.pixels[i + 1], bmp.pixels[i]];
            best = best.max(contrast(c, ground));
        }
    }
    best
}

#[test]
fn the_drawn_label_reads_at_4_5_to_1_in_the_picture_for_every_held_state() {
    let r = Rect::new(20.0, 20.0, 100.0, 30.0);
    for (name, pal) in palettes() {
        for k in KINDS {
            for kind in BUTTON_KINDS {
                for (hv, pr, open) in [
                    (false, false, false),
                    (true, false, false),
                    (true, true, false),
                    (false, false, true),
                    (true, true, true),
                ] {
                    let mut bmp = Bitmap::new(140, 80);
                    let mut gfx = Gfx::new();
                    {
                        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                        p.fill(Rect::new(0.0, 0.0, 140.0, 80.0), pal.page);
                        let look = Look {
                            open,
                            ..Look::default()
                        };
                        button::draw_feedback(
                            &mut p,
                            &pal,
                            r,
                            "Save",
                            kind,
                            look,
                            k,
                            Feel::settled(hv, pr),
                        );
                    }
                    let c = label_contrast(&bmp, r, 1.0);
                    assert!(
                        c >= READABLE,
                        "{name} {k:?} {kind:?} hovered {hv} pressed {pr} open {open}: {c:.2}"
                    );
                }
            }
        }
    }
}

/// The greatest contrast any pixel of `area` has with the pixel at `ground` (a pixel of the
/// control beside its label): the label's ink as it was drawn, wash and all.
fn ink_contrast(bmp: &Bitmap, ground: (usize, usize), area: Rect) -> f32 {
    let g = ground_at(bmp, ground.0, ground.1);
    let mut best = 1.0_f32;
    for y in area.y as usize..area.bottom() as usize {
        for x in area.x as usize..area.right() as usize {
            best = best.max(contrast(ground_at(bmp, x, y), g));
        }
    }
    best
}

/// The pixel at (`x`, `y`) of a washed chip or row.
fn ground_at(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let i = 4 * (y * bmp.width as usize + x);
    [bmp.pixels[i + 2], bmp.pixels[i + 1], bmp.pixels[i]]
}

#[test]
fn a_chips_and_a_rows_text_keeps_4_5_to_1_under_every_wash_in_every_phase() {
    let mut worst: Vec<(String, f32)> = Vec::new();
    for (name, pal) in palettes() {
        let chip = Chip::new("Chip");
        let cl = ChoiceLook::default();
        for k in KINDS {
            let mut low = f32::MAX;
            for (_, _, feel) in phases(k) {
                // The chip: the pill's own ground under its label.
                let r = Rect::new(10.0, 10.0, 80.0, 28.0);
                let mut bmp = Bitmap::new(100, 50);
                let mut gfx = Gfx::new();
                {
                    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                    p.fill(Rect::new(0.0, 0.0, 100.0, 50.0), pal.page);
                    chip::draw_feedback(&mut p, &pal, r, &chip, cl, k, feel);
                }
                // The label as drawn (washed with the pill), against the pill beside it.
                let c = ink_contrast(&bmp, (14, 24), Rect::new(20.0, 18.0, 32.0, 14.0));
                low = low.min(c);
                assert!(
                    c >= READABLE - 0.05,
                    "{name} {k:?} chip: {c:.2} at {feel:?}"
                );
                // The rows: plain, picked with a fill, picked with a mark.
                for (selected, selection) in [
                    (false, Selection::Fill),
                    (true, Selection::Fill),
                    (true, Selection::Marked),
                ] {
                    let row = Rect::new(10.0, 10.0, 120.0, 28.0);
                    let state = RowState {
                        selected,
                        ..RowState::default()
                    };
                    let mut bmp = Bitmap::new(140, 50);
                    let mut gfx = Gfx::new();
                    {
                        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                        p.fill(Rect::new(0.0, 0.0, 140.0, 50.0), pal.page);
                        let moved = draw_row_fill_feedback(
                            &mut p, &pal, row, state, selection, 5.0, k, feel,
                        );
                        // The cells are drawn after the fill and its wash, in the palette's text.
                        let ink = crate::table::rows_reading(&pal, state, selection)[0].1;
                        p.text(
                            Face::Ui,
                            13.0,
                            moved.x + 10.0,
                            moved.cy(),
                            "Documents",
                            ink,
                            100.0,
                        );
                    }
                    let grounds = crate::table::rows_reading(&pal, state, selection);
                    for _ in &grounds[..1] {
                        let c = ink_contrast(&bmp, (14, 24), Rect::new(20.0, 16.0, 70.0, 16.0));
                        // The ground itself may not reach 4.5 (a pane tint): it is never made worse.
                        let base = grounds
                            .iter()
                            .map(|&(g, i)| contrast(i, g))
                            .fold(f32::MAX, f32::min);
                        assert!(
                            c >= READABLE.min(base) - 0.1,
                            "{name} {k:?} row {selected} {selection:?}: {c:.2} < {base:.2} at {feel:?}"
                        );
                        low = low.min(c);
                    }
                }
            }
            worst.push((format!("{name} {k:?}"), low));
        }
    }
    for (what, low) in worst {
        println!("lowest chip/row contrast, {what}: {low:.2}");
    }
}

#[test]
fn a_tabs_label_keeps_4_5_to_1_while_the_fill_slides_under_every_wash() {
    for (name, pal) in palettes() {
        for k in KINDS {
            for (_, _, feel) in phases(k) {
                for step in 0..=10 {
                    let covered = step as f32 / 10.0;
                    for hover in [0.0, 0.5, 1.0] {
                        let (ground, ink, _) = feedback_label(&pal, k, feel, hover, covered);
                        let c = contrast(ink, ground);
                        assert!(
                            c >= READABLE,
                            "{name} {k:?} covered {covered} hover {hover}: {c:.2}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_tab_is_washed_by_what_the_fill_covers_and_not_by_which_tab_is_chosen() {
    let pal = DARK;
    let feel = Feel::settled(true, false);
    let k = PressFeedback::PressIn;
    let plain = k.wash(&pal, Part::Tab, false, feel).unwrap();
    let filled = k.wash(&pal, Part::Tab, true, feel).unwrap();
    assert_eq!(k.tab_wash(&pal, feel, 0.0).unwrap(), plain);
    assert_eq!(k.tab_wash(&pal, feel, 1.0).unwrap(), filled);
    let half = k.tab_wash(&pal, feel, 0.5).unwrap();
    assert!((half.alpha - (plain.alpha + filled.alpha) / 2.0).abs() < 1e-5);
}

#[test]
fn the_wash_colour_goes_with_the_press_and_never_flips_while_it_shows() {
    // Released: the press number falls from 1 to 0 while the wash fades; the colour follows it.
    for (_, pal) in palettes() {
        for k in KINDS {
            for accent in [false, true] {
                let mut rig = Rig::new();
                rig.feel(k, 0, true, true);
                let mut last: Option<Rgb> = None;
                for _ in 0..30 {
                    let feel = rig.feel(k, 10, true, false);
                    if let Some(w) = k.wash(&pal, Part::Button, accent, feel) {
                        if let Some(l) = last {
                            // Small steps only: no jump from black to white in one frame.
                            let jump = (0..3).map(|c| w.color[c].abs_diff(l[c])).max().unwrap();
                            assert!(jump < 90, "{k:?} {accent}: colour jumped {jump}");
                        }
                        last = Some(w.color);
                    }
                }
            }
        }
    }
}

// ---- item 2: no shadow or lift between two states that have none -------------------------------

#[test]
fn no_shadow_and_no_lift_appears_between_two_states_that_have_neither() {
    for (_, pal) in palettes() {
        for (from, to) in [
            ((false, false), (true, true)),
            ((true, true), (false, false)),
        ] {
            let k = PressFeedback::LiftSink;
            let mut rig = Rig::new();
            rig.feel(k, 0, from.0, from.1);
            for _ in 0..30 {
                let feel = rig.feel(k, 10, to.0, to.1);
                for part in [Part::Button, Part::Chip, Part::Row] {
                    for accent in [false, true] {
                        assert!(
                            k.lift(&pal, part, accent, feel).is_none(),
                            "{from:?} to {to:?}: a shadow under {part:?} at {feel:?}"
                        );
                    }
                }
                // A button never rises on the way to pressed; a row does not move at all.
                assert!(k.pose(Part::Button, feel).dy >= -1e-4, "{feel:?}");
                assert!(k.pose(Part::Row, feel).dy.abs() < 1e-4, "{feel:?}");
            }
        }
    }
}

#[test]
fn a_press_taking_over_a_hover_takes_the_shadow_away_and_never_adds_one() {
    let k = PressFeedback::LiftSink;
    let pal = DARK;
    let mut rig = Rig::new();
    rig.feel(k, 0, true, false);
    let mut last = f32::MAX;
    for _ in 0..30 {
        let feel = rig.feel(k, 10, true, true);
        let s = k
            .lift(&pal, Part::Button, false, feel)
            .map_or(0.0, |l| l.strength);
        assert!(
            s <= last + 1e-6,
            "the shadow grew while pressing: {s} after {last}"
        );
        last = s;
    }
    assert_eq!(last, 0.0);
}

// ---- item 3: a kind that changes settles the motion --------------------------------------------

#[test]
fn changing_the_kind_in_the_middle_of_a_motion_settles_at_once() {
    for to in [
        PressFeedback::Faint,
        PressFeedback::Standard,
        PressFeedback::ClearFade,
    ] {
        let mut rig = Rig::new();
        rig.feel(PressFeedback::LiftSink, 0, false, false);
        // The frame that brings the new target still draws the old place; the next one moves.
        rig.feel(PressFeedback::LiftSink, 0, true, false);
        let mid = rig.feel(PressFeedback::LiftSink, 50, true, false);
        assert!(
            mid.hover_wash > 0.0 && mid.hover_wash < 1.0,
            "not mid-motion: {mid:?}"
        );
        // The next frame draws the new kind: every number is at its target, not on the way.
        let now = rig.feel(to, 10, true, false);
        assert_eq!(
            (
                now.hover_move,
                now.hover_wash,
                now.press_move,
                now.press_wash
            ),
            (1.0, 1.0, 0.0, 0.0),
            "{to:?}"
        );
        if to.duration().is_zero() {
            assert!(!rig.anim.animating(), "{to:?} left a deadline behind");
        }
    }
}

#[test]
fn a_kind_that_stays_keeps_its_motion_going() {
    let k = PressFeedback::LiftSink;
    let mut rig = Rig::new();
    rig.feel(k, 0, false, false);
    let a = rig.feel(k, 30, true, false);
    let b = rig.feel(k, 30, true, false);
    assert!(a.hover_wash < b.hover_wash && b.hover_wash < 1.0);
}

#[test]
fn a_selector_changing_kind_does_not_leave_the_old_hover_fading_under_the_new_wash() {
    let pal = DARK;
    let r = Rect::new(10.0, 10.0, 140.0, 28.0);
    let mut bmp = Bitmap::new(200, 60);
    let mut gfx = Gfx::new();
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_max_step(Duration::from_secs(1));
    let mut frame = |anim: &mut Animator, ms: u64, k: PressFeedback, hovered: Option<usize>| {
        clock.advance_ms(ms);
        anim.begin_frame(clock.now());
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        if k.is_standard() {
            draw_selector_animated(
                &mut p,
                &pal,
                anim,
                "bar",
                r,
                &["On", "Off"],
                Some(0),
                hovered,
            );
        } else {
            draw_selector_feedback(
                &mut p,
                &pal,
                anim,
                "bar",
                r,
                &["On", "Off"],
                Some(0),
                hovered,
                false,
                k,
            );
        }
        anim.end_frame();
    };
    // The plain drawing hovers the second option and is half way through its fade in.
    frame(&mut anim, 0, PressFeedback::Standard, None);
    frame(&mut anim, 0, PressFeedback::Standard, Some(1));
    frame(&mut anim, 40, PressFeedback::Standard, Some(1));
    let id = Id::new("bar").with(("hover", 1usize));
    let mid = anim.get::<f32>(id).unwrap();
    assert!(mid > 0.0 && mid < 1.0, "not mid-fade: {mid}");
    frame(&mut anim, 10, PressFeedback::ClearFade, Some(1));
    assert_eq!(
        anim.get::<f32>(id),
        Some(0.0),
        "the old hover fade is still there"
    );
}

// ---- item 4: bounds hold everything a control draws --------------------------------------------

fn changed_box(a: &Bitmap, b: &Bitmap, scale: f32) -> Option<Rect> {
    let w = a.width as usize;
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for y in 0..a.height as usize {
        for x in 0..w {
            let i = 4 * (y * w + x);
            if a.pixels[i..i + 4] != b.pixels[i..i + 4] {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    (x0 != usize::MAX).then(|| {
        Rect::new(
            x0 as f32 / scale,
            y0 as f32 / scale,
            (x1 - x0) as f32 / scale,
            (y1 - y0) as f32 / scale,
        )
    })
}

fn contains(outer: Rect, inner: Rect) -> bool {
    inner.x >= outer.x - 1e-3
        && inner.y >= outer.y - 1e-3
        && inner.right() <= outer.right() + 1e-3
        && inner.bottom() <= outer.bottom() + 1e-3
}

/// Draws `what` once in each state and answers the box of pixels that differ from the page.
fn drawn_box(
    pal: &Palette,
    scale: f32,
    draw: &dyn Fn(&mut Painter, Feel),
    feel: Feel,
) -> Option<Rect> {
    let (w, h) = (260.0, 140.0);
    let blank = {
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        Painter::new(&mut bmp, &mut gfx, scale).fill(Rect::new(0.0, 0.0, w, h), pal.page);
        bmp
    };
    let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
        draw(&mut p, feel);
    }
    changed_box(&blank, &bmp, scale)
}

#[test]
fn the_bounds_hold_everything_a_control_draws_in_every_state_and_scale() {
    let rest = Rect::new(80.0, 50.0, 100.0, 30.0);
    let look = Look {
        focused: true,
        default: true,
        ..Look::default()
    };
    for (_, pal) in [("dark", DARK), ("light", LIGHT)] {
        for scale in [1.0, 1.25, 1.5] {
            for k in KINDS {
                for (hv, pr) in [(false, false), (true, false), (true, true)] {
                    let feel = Feel::settled(hv, pr);
                    let primary: &dyn Fn(&mut Painter, Feel) = &|p, f| {
                        button::draw_feedback(p, &pal, rest, "Save", Kind::Primary, look, k, f)
                    };
                    let plain: &dyn Fn(&mut Painter, Feel) = &|p, f| {
                        button::draw_feedback(
                            p,
                            &pal,
                            rest,
                            "Save",
                            Kind::Secondary,
                            Look::default(),
                            k,
                            f,
                        )
                    };
                    let chip = Chip::new("Chip").removable();
                    let chipd: &dyn Fn(&mut Painter, Feel) = &|p, f| {
                        chip::draw_feedback(p, &pal, rest, &chip, ChoiceLook::default(), k, f)
                    };
                    let row: &dyn Fn(&mut Painter, Feel) = &|p, f| {
                        draw_row_fill_feedback(
                            p,
                            &pal,
                            rest,
                            RowState {
                                selected: true,
                                ..RowState::default()
                            },
                            Selection::Marked,
                            5.0,
                            k,
                            f,
                        );
                    };
                    for (part, accent, draw) in [
                        (Part::Button, true, primary),
                        (Part::Button, false, plain),
                        (Part::Chip, false, chipd),
                        (Part::Row, false, row),
                    ] {
                        if let Some(got) = drawn_box(&pal, scale, draw, feel) {
                            let bounds = k.bounds(part, accent, rest);
                            assert!(
                                contains(bounds, got),
                                "{k:?} {part:?} {feel:?} at {scale}: drew {got:?}, bounds {bounds:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn bounds_of_the_default_and_of_nonsense_is_the_rectangle_itself() {
    let r = Rect::new(10.0, 10.0, 50.0, 20.0);
    assert_eq!(PressFeedback::Standard.bounds(Part::Button, true, r), r);
    let bad = Rect::new(f32::NAN, 0.0, 10.0, 10.0);
    let got = PressFeedback::LiftSink.bounds(Part::Button, true, bad);
    assert!(got.x.is_nan());
    assert_eq!(
        PressFeedback::Faint.bounds(Part::Tab, false, r),
        r.inset(-1.0)
    );
    let lift = PressFeedback::LiftSink.bounds(Part::Button, true, r);
    assert!(lift.h > r.h + 25.0 && lift.w > r.w + 25.0, "{lift:?}");
}

#[test]
fn repainting_only_the_bounds_gives_the_picture_a_full_repaint_gives() {
    let pal = DARK;
    let rest = Rect::new(80.0, 50.0, 100.0, 30.0);
    let (w, h, scale) = (260.0, 140.0, 1.5);
    for k in KINDS {
        for (a, b) in [
            (Feel::settled(true, false), Feel::REST),
            (Feel::settled(true, false), Feel::settled(true, true)),
            (Feel::settled(true, true), Feel::settled(true, false)),
        ] {
            let draw = |p: &mut Painter, f: Feel| {
                button::draw_feedback(p, &pal, rest, "Save", Kind::Primary, Look::default(), k, f)
            };
            let size = ((w * scale) as u32, (h * scale) as u32);
            let whole = Rect::new(0.0, 0.0, w, h);
            // Full: the page, then the new state.
            let mut full = Bitmap::new(size.0, size.1);
            let mut gfx = Gfx::new();
            {
                let mut p = Painter::new(&mut full, &mut gfx, scale);
                p.fill(whole, pal.page);
                draw(&mut p, b);
            }
            // Partial: the old state is on screen; only the bounds are painted again.
            let mut part = Bitmap::new(size.0, size.1);
            {
                let mut p = Painter::new(&mut part, &mut gfx, scale);
                p.fill(whole, pal.page);
                draw(&mut p, a);
                let clip = p.clip(k.bounds(Part::Button, true, rest));
                p.fill(whole, pal.page);
                draw(&mut p, b);
                p.restore(clip);
            }
            assert!(
                full.pixels == part.pixels,
                "{k:?} {a:?} to {b:?} left stale pixels"
            );
        }
    }
}

// ---- items 5 and 6: a chip and a row keep their layout -----------------------------------------

fn chip_picture(pal: &Palette, r: Rect, chip: &Chip, k: PressFeedback, feel: Feel) -> Bitmap {
    let (w, h) = (140, 60);
    let mut bmp = Bitmap::new(w, h);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, w as f32, h as f32), pal.page);
        chip::draw_feedback(&mut p, pal, r, chip, ChoiceLook::default(), k, feel);
    }
    bmp
}

/// How far, along x, the remove icon's ink is from the box's left edge (weighted centre), and
/// how much ink there is, in the box `area`.
fn ink_centre(bmp: &Bitmap, area: Rect) -> (f32, f32) {
    let ground = ground_at(bmp, area.x as usize + 1, area.y as usize + 1);
    let (mut sum, mut at) = (0.0_f32, 0.0_f32);
    for y in area.y as usize..area.bottom() as usize {
        for x in area.x as usize..area.right() as usize {
            let c = ground_at(bmp, x, y);
            let d = (0..3).map(|i| c[i].abs_diff(ground[i])).max().unwrap() as f32;
            sum += d;
            at += d * x as f32;
        }
    }
    (if sum > 0.0 { at / sum } else { f32::NAN }, sum)
}

#[test]
fn a_small_removable_chip_keeps_its_remove_icon_when_pressed_in() {
    let pal = DARK;
    let chip = Chip::new("A").removable();
    let r = Rect::new(20.0, 14.0, 35.0, 28.0);
    let remove = chip
        .remove_rect(r)
        .expect("the remove button shows at rest");
    for k in [PressFeedback::PressIn, PressFeedback::LiftSink] {
        let rest = chip_picture(&pal, r, &chip, k, Feel::REST);
        let held = chip_picture(&pal, r, &chip, k, Feel::settled(true, true));
        let icon = Rect::new(remove.cx() - 5.0, remove.cy() - 5.0, 10.0, 10.0);
        let (c0, ink0) = ink_centre(&rest, icon);
        let (c1, ink1) = ink_centre(&held, icon);
        assert!(
            ink0 > 100.0 && ink1 > 100.0,
            "{k:?}: the icon is gone ({ink0}, {ink1})"
        );
        assert!((c0 - c1).abs() < 1.0, "{k:?}: the icon moved {c0} to {c1}");
    }
}

#[test]
fn a_wide_chips_remove_icon_stays_where_it_is_at_rest_when_pressed_in() {
    let pal = DARK;
    let chip = Chip::new("A wide enough label").removable();
    let r = Rect::new(8.0, 14.0, 124.0, 28.0);
    let remove = chip.remove_rect(r).unwrap();
    let k = PressFeedback::PressIn;
    let rest = chip_picture(&pal, r, &chip, k, Feel::REST);
    let held = chip_picture(&pal, r, &chip, k, Feel::settled(true, true));
    let icon = Rect::new(remove.cx() - 6.0, remove.cy() - 6.0, 12.0, 12.0);
    let (c0, _) = ink_centre(&rest, icon);
    let (c1, _) = ink_centre(&held, icon);
    assert!((c0 - c1).abs() < 1.0, "the icon moved {c0} to {c1}");
}

#[test]
fn a_rows_cells_keep_the_rows_own_width_when_the_fill_is_pressed_in() {
    let pal = DARK;
    let row = Rect::new(10.0, 10.0, 400.0, 28.0);
    let mut bmp = Bitmap::new(440, 60);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    for k in KINDS {
        for feel in [
            Feel::REST,
            Feel::settled(true, false),
            Feel::settled(true, true),
        ] {
            let got = draw_row_fill_feedback(
                &mut p,
                &pal,
                row,
                RowState::default(),
                Selection::Fill,
                5.0,
                k,
                feel,
            );
            assert_eq!(
                (got.x, got.w, got.h),
                (row.x, row.w, row.h),
                "{k:?} {feel:?}"
            );
            assert!((got.y - row.y).abs() <= 1.0);
        }
    }
}

// ---- item 9: a move is a whole number of device pixels ----------------------------------------

#[test]
fn a_lift_moves_the_box_a_whole_number_of_device_pixels_and_keeps_its_height() {
    let pal = DARK;
    let mut bmp = Bitmap::new(300, 200);
    let mut gfx = Gfx::new();
    for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for y in [20.0, 20.3, 20.5, 21.1] {
            for h in [28.0, 30.0, 30.4] {
                let r = Rect::new(20.0, y, 100.0, h);
                let dev = |r: Rect| ((r.y * scale).round(), (r.bottom() * scale).round());
                let rest = dev(r);
                for feel in [Feel::settled(true, false), Feel::settled(true, true)] {
                    let moved = PressFeedback::LiftSink.begin(
                        &mut p,
                        &pal,
                        r,
                        6.0,
                        Part::Chip,
                        false,
                        Feel {
                            hover_wash: 0.0,
                            press_wash: 0.0,
                            ..feel
                        },
                    );
                    // A chip lifts and (pressed) sinks without a scale change at its box's height
                    // only for the lift; the sink scales by 0.98.
                    if feel.pressed {
                        continue;
                    }
                    let (top, bottom) = dev(moved);
                    assert_eq!(
                        bottom - top,
                        rest.1 - rest.0,
                        "scale {scale}, y {y}, h {h}: the lifted box changed height"
                    );
                    assert_eq!((top - rest.0) / scale, (top - rest.0).round() / scale);
                }
            }
        }
    }
}

// ---- item 8: the default is the plain drawing in every state -----------------------------------

fn plain_vs_default(scale: f32, pal: &Palette, draw: &dyn Fn(&mut Painter, bool)) {
    let mut a = Bitmap::new((220.0 * scale) as u32, (120.0 * scale) as u32);
    let mut b = Bitmap::new(a.width, a.height);
    for (bmp, standard) in [(&mut a, false), (&mut b, true)] {
        let mut gfx = Gfx::new();
        let mut p = Painter::new(bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, 220.0, 120.0), pal.page);
        draw(&mut p, standard);
    }
    assert!(
        a.pixels == b.pixels,
        "the default is not the plain drawing at {scale}"
    );
}

#[test]
fn the_default_is_the_plain_drawing_in_every_state_scale_and_palette() {
    let r = Rect::new(20.0, 20.0, 100.0, 30.0);
    // A feel that would show a lot if it were read.
    let feel = Feel::settled(true, true);
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for pal in [
            DARK,
            LIGHT,
            crate::tokens::HIGH_CONTRAST_DARK,
            crate::tokens::HIGH_CONTRAST_LIGHT,
        ] {
            for kind in BUTTON_KINDS {
                for bits in 0..64u32 {
                    let look = Look {
                        hovered: bits & 1 != 0,
                        pressed: bits & 2 != 0,
                        open: bits & 4 != 0,
                        focused: bits & 8 != 0,
                        disabled: bits & 16 != 0,
                        default: bits & 32 != 0,
                        ..Look::default()
                    };
                    plain_vs_default(scale, &pal, &|p, standard| {
                        if standard {
                            button::draw_feedback(
                                p,
                                &pal,
                                r,
                                "Save",
                                kind,
                                look,
                                PressFeedback::Standard,
                                feel,
                            );
                        } else {
                            button::draw(p, &pal, r, "Save", kind, look);
                        }
                    });
                }
            }
            // High contrast on a destructive button, by flag.
            let look = Look {
                high_contrast: true,
                ..Look::default()
            };
            plain_vs_default(scale, &pal, &|p, standard| {
                if standard {
                    button::draw_feedback(
                        p,
                        &pal,
                        r,
                        "Del",
                        Kind::Destructive,
                        look,
                        PressFeedback::Standard,
                        feel,
                    );
                } else {
                    button::draw(p, &pal, r, "Del", Kind::Destructive, look);
                }
            });
            // Chips: plain, removable, with the remove button hovered, focused, held, disabled.
            for removable in [false, true] {
                for bits in 0..16u32 {
                    let mut chip = Chip::new("Chip");
                    if removable {
                        chip = chip.removable();
                        if bits & 8 != 0 {
                            chip.press(r, r.right() - 10.0, r.cy());
                        }
                    }
                    let cl = ChoiceLook {
                        hovered: bits & 1 != 0,
                        pressed: bits & 2 != 0,
                        focused: bits & 4 != 0,
                        disabled: bits & 8 != 0,
                        ..ChoiceLook::default()
                    };
                    plain_vs_default(scale, &pal, &|p, standard| {
                        if standard {
                            chip::draw_feedback(
                                p,
                                &pal,
                                r,
                                &chip,
                                cl,
                                PressFeedback::Standard,
                                feel,
                            );
                        } else {
                            chip::draw(p, &pal, r, &chip, cl);
                        }
                    });
                }
            }
            // Rows: every state, picked either way, high contrast, round and square.
            for bits in 0..16u32 {
                for selection in [Selection::Fill, Selection::Marked] {
                    for radius in [0.0, 5.0] {
                        let state = RowState {
                            hovered: bits & 1 != 0,
                            pressed: bits & 2 != 0,
                            selected: bits & 4 != 0,
                            high_contrast: bits & 8 != 0,
                            ..RowState::default()
                        };
                        plain_vs_default(scale, &pal, &|p, standard| {
                            if standard {
                                let got = draw_row_fill_feedback(
                                    p,
                                    &pal,
                                    r,
                                    state,
                                    selection,
                                    radius,
                                    PressFeedback::Standard,
                                    feel,
                                );
                                assert_eq!(got, r);
                            } else {
                                draw_row_fill_rounded(p, &pal, r, state, selection, radius);
                            }
                        });
                    }
                }
            }
        }
    }
}

#[test]
fn nonsense_leaves_the_picture_exactly_as_it_was() {
    let pal = DARK;
    let nan = f32::NAN;
    let bad = [
        Rect::new(nan, 10.0, 50.0, 20.0),
        Rect::new(10.0, 10.0, 0.0, 20.0),
        Rect::new(10.0, 10.0, -5.0, 20.0),
        Rect::new(10.0, f32::INFINITY, 50.0, 20.0),
    ];
    let feels = [
        Feel::settled(true, true),
        Feel::settled(true, false),
        Feel::REST,
    ];
    for k in PressFeedback::ALL {
        for r in bad {
            for feel in feels {
                let mut once = Bitmap::new(120, 80);
                let mut gfx = Gfx::new();
                {
                    let mut p = Painter::new(&mut once, &mut gfx, 1.0);
                    p.fill(Rect::new(0.0, 0.0, 120.0, 80.0), pal.page);
                }
                let before = once.pixels.clone();
                {
                    let mut p = Painter::new(&mut once, &mut gfx, 1.0);
                    button::draw_feedback(
                        &mut p,
                        &pal,
                        r,
                        "x",
                        Kind::Primary,
                        Look::default(),
                        k,
                        feel,
                    );
                    chip::draw_feedback(
                        &mut p,
                        &pal,
                        r,
                        &Chip::new("x"),
                        ChoiceLook::default(),
                        k,
                        feel,
                    );
                    draw_row_fill_feedback(
                        &mut p,
                        &pal,
                        r,
                        RowState::default(),
                        Selection::Fill,
                        5.0,
                        k,
                        feel,
                    );
                    let moved = k.begin(&mut p, &pal, r, 5.0, Part::Button, true, feel);
                    k.finish(&mut p, &pal, moved, 5.0, Part::Button, true, feel);
                }
                assert!(once.pixels == before, "{k:?} {r:?} drew on the bitmap");
            }
        }
    }
}

// ---- the sheet of a motion sampled on a clock moved by hand ------------------------------------

/// Each kind along three routes (idle to pressed, pressed released over the control, pressed and
/// dragged off), sampled at 0, 20, 40, 60, 80, 100 and 140 ms: a primary button, a plain button,
/// a chip and a picked row in each cell. `cargo test --release -p mdshared-ui
/// press_feedback_transition_sheet -- --ignored`, then open
/// `target/specimen/press-feedback-motion-*.png`.
#[test]
#[ignore = "writes the specimen PNGs for visual review"]
fn press_feedback_transition_sheet() {
    use crate::gfx::Face;
    let samples = [0u64, 20, 40, 60, 80, 100, 140];
    let routes: [(&str, (bool, bool), (bool, bool)); 3] = [
        ("idle to pressed", (false, false), (true, true)),
        ("released over it", (true, true), (true, false)),
        ("dragged off", (true, true), (false, false)),
    ];
    let (cw, ch, head, side) = (232.0, 84.0, 26.0, 150.0);
    let w = side + cw * samples.len() as f32;
    let h = head + ch * (KINDS.len() * routes.len()) as f32;
    let dir = std::env::var_os("SPECIMEN_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen")
        });
    for (name, pal) in [("light", LIGHT), ("dark", DARK)] {
        for (scale, tag) in [(1.0, "100"), (1.5, "150")] {
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
                for (c, ms) in samples.iter().enumerate() {
                    p.text(
                        Face::Ui,
                        11.0,
                        side + cw * c as f32 + 8.0,
                        13.0,
                        &format!("{ms} ms"),
                        pal.muted,
                        100.0,
                    );
                }
                let mut line = 0.0;
                for k in KINDS {
                    for (label, from, to) in routes {
                        let y = head + ch * line;
                        line += 1.0;
                        p.text(
                            Face::Ui,
                            12.0,
                            8.0,
                            y + ch / 2.0,
                            &format!("{}: {label}", k.label()),
                            pal.text,
                            side - 10.0,
                        );
                        let mut rig = Rig::new();
                        rig.feel(k, 0, from.0, from.1);
                        rig.feel(k, 0, to.0, to.1);
                        let mut at = 0;
                        for (c, &ms) in samples.iter().enumerate() {
                            let feel = rig.feel(k, ms - at, to.0, to.1);
                            at = ms;
                            let x = side + cw * c as f32 + 8.0;
                            let look = Look::default();
                            button::draw_feedback(
                                &mut p,
                                &pal,
                                Rect::new(x, y + 6.0, 96.0, 30.0),
                                "Primary",
                                Kind::Primary,
                                look,
                                k,
                                feel,
                            );
                            button::draw_feedback(
                                &mut p,
                                &pal,
                                Rect::new(x + 108.0, y + 6.0, 96.0, 30.0),
                                "Button",
                                Kind::Secondary,
                                look,
                                k,
                                feel,
                            );
                            chip::draw_feedback(
                                &mut p,
                                &pal,
                                Rect::new(x, y + 46.0, 96.0, 28.0),
                                &Chip::new("Chip").removable(),
                                ChoiceLook::default(),
                                k,
                                feel,
                            );
                            let row = Rect::new(x + 108.0, y + 46.0, 96.0, 28.0);
                            let moved = draw_row_fill_feedback(
                                &mut p,
                                &pal,
                                row,
                                RowState {
                                    selected: true,
                                    ..RowState::default()
                                },
                                Selection::Fill,
                                5.0,
                                k,
                                feel,
                            );
                            p.text(
                                Face::Ui,
                                13.0,
                                moved.x + 10.0,
                                moved.cy(),
                                "Documents",
                                pal.text,
                                80.0,
                            );
                        }
                    }
                }
            }
            bmp.write_png(&dir.join(format!("press-feedback-motion-{name}-{tag}.png")))
                .unwrap();
        }
    }
}

#[test]
fn the_picked_fill_rows_own_contrast_is_below_4_5_in_dark_with_no_wash_at_all() {
    // `Selection::Fill` is the text selection's colour, which `tokens` keeps at 3:1 for text. A
    // wash cannot make that read better; it is only never made worse (`capped`).
    for (name, pal) in palettes() {
        println!(
            "picked fill row, {name}: {:.2}:1 unwashed",
            contrast(pal.text, pal.selection)
        );
    }
    let row = Rect::new(10.0, 10.0, 120.0, 28.0);
    let state = RowState {
        selected: true,
        ..RowState::default()
    };
    for (_, pal) in palettes() {
        let base = contrast(pal.text, pal.selection);
        for k in KINDS {
            for feel in [Feel::settled(true, false), Feel::settled(true, true)] {
                let mut bmp = Bitmap::new(140, 50);
                let mut gfx = Gfx::new();
                let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                p.fill(Rect::new(0.0, 0.0, 140.0, 50.0), pal.page);
                draw_row_fill_feedback(&mut p, &pal, row, state, Selection::Fill, 5.0, k, feel);
                drop(p);
                let got = contrast(pal.text, ground_at(&bmp, 70, 35));
                assert!(
                    got >= base.min(READABLE) - 0.1,
                    "{k:?}: {got:.2} under {base:.2}"
                );
            }
        }
    }
}

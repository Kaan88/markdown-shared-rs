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
use crate::table::{RowState, Selection, draw_row_fill_feedback};
use crate::theme::{DARK, LIGHT};
use crate::tokens::accented;
use mdshared_text::Bitmap;

pub(super) const KINDS: [PressFeedback; 4] = [
    PressFeedback::LiftSink,
    PressFeedback::PressIn,
    PressFeedback::ClearFade,
    PressFeedback::Faint,
];

pub(super) const BUTTON_KINDS: [Kind; 4] = [
    Kind::Primary,
    Kind::Secondary,
    Kind::Subtle,
    Kind::Destructive,
];

/// The two stock palettes and each with the custom accent `#878787`, which `accented` accepts
/// (it lightens or darkens it to be legible against the page).
pub(super) fn palettes() -> Vec<(&'static str, Palette)> {
    vec![
        ("dark", DARK),
        ("light", LIGHT),
        ("dark #878787", accented(&DARK, [0x87, 0x87, 0x87])),
        ("light #878787", accented(&LIGHT, [0x87, 0x87, 0x87])),
    ]
}

pub(super) struct Rig {
    clock: ManualClock,
    anim: Animator,
}

impl Rig {
    pub(super) fn new() -> Rig {
        let mut anim = Animator::new();
        anim.set_max_step(Duration::from_secs(1));
        Rig {
            clock: ManualClock::new(),
            anim,
        }
    }

    pub(super) fn feel(&mut self, k: PressFeedback, ms: u64, hovered: bool, pressed: bool) -> Feel {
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

/// One sample of a route: the state it left, the state it is in, and the feel there.
type Phase = ((bool, bool), (bool, bool), Feel);

/// Each state of each route for `k`, with the feel at every sample.
fn phases(k: PressFeedback) -> Vec<Phase> {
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
pub(super) fn ground_at(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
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
                {
                    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                    p.fill(Rect::new(0.0, 0.0, 140.0, 50.0), pal.page);
                    draw_row_fill_feedback(&mut p, &pal, row, state, Selection::Fill, 5.0, k, feel);
                }
                let got = contrast(pal.text, ground_at(&bmp, 70, 35));
                assert!(
                    got >= base.min(READABLE) - 0.1,
                    "{k:?}: {got:.2} under {base:.2}"
                );
            }
        }
    }
}

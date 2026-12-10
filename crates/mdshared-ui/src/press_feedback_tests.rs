//! Tests for [`crate::press_feedback`]: the numbers of each kind (offsets, wash alpha, scale,
//! timing), the animation on a clock moved by hand, the pixels each control draws, and a sheet.
//!
//! The sheet is `cargo test --release -p mdshared-ui press_feedback_sheet -- --ignored`, which
//! writes `target/specimen/press-feedback-{light,dark}-{100,150}.png`.

use super::*;
use crate::anim::{Clock, ManualClock};
use crate::controls::ChoiceLook;
use crate::controls::button::{self, Kind};
use crate::controls::chip::{self, Chip};
use crate::gfx::{Face, Gfx, mix};
use crate::segments::draw_selector_animated;
use crate::table::{RowState, Selection, draw_row_fill_feedback, draw_row_fill_rounded};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const KINDS: [PressFeedback; 4] = [
    PressFeedback::LiftSink,
    PressFeedback::PressIn,
    PressFeedback::ClearFade,
    PressFeedback::Faint,
];

fn pixel(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let i = 4 * (y * bmp.width as usize + x);
    [bmp.pixels[i + 2], bmp.pixels[i + 1], bmp.pixels[i]]
}

fn near(a: Rgb, b: Rgb, by: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= by)
}

fn page(pal: &Palette, w: u32, h: u32, scale: f32, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new((w as f32 * scale) as u32, (h as f32 * scale) as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, w as f32, h as f32), pal.page);
        draw(&mut p);
    }
    bmp
}

const BTN: Rect = Rect::new(20.0, 20.0, 100.0, 30.0);

// ---- the numbers -------------------------------------------------------------------------------

#[test]
fn names_round_trip_and_the_default_is_the_current_behaviour() {
    assert_eq!(PressFeedback::default(), PressFeedback::Standard);
    for k in PressFeedback::ALL {
        assert_eq!(PressFeedback::from_name(k.name()), Some(k));
        assert_eq!(
            PressFeedback::from_name(&format!("  {}  ", k.name().to_uppercase())),
            Some(k)
        );
        assert!(!k.label().is_empty());
    }
    assert_eq!(PressFeedback::from_name("sink"), None);
    assert!(PressFeedback::Standard.is_standard());
    assert!(!PressFeedback::Faint.is_standard());
}

#[test]
fn each_kind_has_the_durations_and_curves_of_the_mockup() {
    let ms = |k: PressFeedback| k.duration().as_millis();
    assert_eq!(ms(PressFeedback::LiftSink), 140);
    assert_eq!(ms(PressFeedback::PressIn), 130);
    assert_eq!(ms(PressFeedback::ClearFade), 90);
    assert_eq!(ms(PressFeedback::Faint), 0);
    assert_eq!(
        PressFeedback::LiftSink.easing().points_for_test(),
        (0.2, 0.8, 0.2, 1.0)
    );
    assert_eq!(
        PressFeedback::PressIn.easing().points_for_test(),
        (0.2, 0.9, 0.3, 1.35)
    );
    assert_eq!(PressFeedback::ClearFade.easing(), Easing::EASE);
    for k in KINDS {
        let len = k.move_motion().length().unwrap();
        assert_eq!(len, k.duration(), "{}", k.name());
        assert_eq!(k.wash_motion().length().unwrap(), k.duration());
    }
    assert_eq!(PressFeedback::Faint.move_motion(), Motion::SNAP);
    assert_eq!(PressFeedback::Faint.wash_motion(), Motion::SNAP);
}

/// A copy of the curve's points through the public accessors, so the test reads the numbers.
trait Points {
    fn points_for_test(self) -> (f32, f32, f32, f32);
}
impl Points for Easing {
    fn points_for_test(self) -> (f32, f32, f32, f32) {
        match self {
            Easing::CubicBezier(b) => b.points(),
            other => panic!("not a bezier: {other:?}"),
        }
    }
}

#[test]
fn lift_and_sink_moves_up_one_pixel_on_hover_and_sinks_to_098_pressed() {
    let k = PressFeedback::LiftSink;
    let at = |h, p, part| k.pose(part, Feel::settled(h, p));
    assert_eq!(
        at(false, false, Part::Button),
        Pose {
            dy: 0.0,
            scale: 1.0
        }
    );
    assert_eq!(
        at(true, false, Part::Button),
        Pose {
            dy: -1.0,
            scale: 1.0
        }
    );
    assert_eq!(
        at(true, true, Part::Button),
        Pose {
            dy: 1.0,
            scale: 0.98
        }
    );
    assert_eq!(at(true, true, Part::Chip), at(true, true, Part::Button));
    // A row lifts 1 px and is at rest pressed.
    assert_eq!(
        at(true, false, Part::Row),
        Pose {
            dy: -1.0,
            scale: 1.0
        }
    );
    assert_eq!(
        at(true, true, Part::Row),
        Pose {
            dy: 0.0,
            scale: 1.0
        }
    );
    // A tab is washed only.
    assert_eq!(
        at(true, true, Part::Tab),
        Pose {
            dy: 0.0,
            scale: 1.0
        }
    );
    // A press without a hover is no press.
    assert_eq!(
        at(false, true, Part::Button),
        at(false, false, Part::Button)
    );
}

#[test]
fn press_in_scales_to_095_a_row_to_0992_and_the_others_never_move() {
    let on = Feel::settled(true, true);
    assert_eq!(PressFeedback::PressIn.pose(Part::Button, on).scale, 0.95);
    assert_eq!(PressFeedback::PressIn.pose(Part::Chip, on).scale, 0.95);
    assert_eq!(PressFeedback::PressIn.pose(Part::Row, on).scale, 0.992);
    assert_eq!(PressFeedback::PressIn.pose(Part::Button, on).dy, 0.0);
    for k in [
        PressFeedback::ClearFade,
        PressFeedback::Faint,
        PressFeedback::Standard,
    ] {
        for part in [Part::Button, Part::Chip, Part::Tab, Part::Row] {
            assert_eq!(
                k.pose(part, on),
                Pose {
                    dy: 0.0,
                    scale: 1.0
                }
            );
        }
    }
}

#[test]
fn washes_have_the_alphas_and_colours_of_each_kind_in_dark_and_light() {
    let alpha = |k: PressFeedback, pal: &Palette, part, accent, h, p| {
        k.wash(pal, part, accent, Feel::settled(h, p))
    };
    for (k, hov, act) in [
        (PressFeedback::LiftSink, 0.10, 0.20),
        (PressFeedback::PressIn, 0.13, 0.22),
        (PressFeedback::ClearFade, 0.13, 0.22),
        (PressFeedback::Faint, 0.07, 0.12),
    ] {
        assert_eq!(k.alphas(), (hov, act));
        let h = alpha(k, &DARK, Part::Button, false, true, false).unwrap();
        let q = alpha(k, &DARK, Part::Button, false, true, true).unwrap();
        assert!((h.alpha - hov).abs() < 1e-6 && (q.alpha - act).abs() < 1e-6);
        // Dark: white on hover. Pressed black, except Faint, which has one colour.
        assert_eq!(h.color, [255, 255, 255]);
        let pressed = if k == PressFeedback::Faint {
            [255; 3]
        } else {
            [0; 3]
        };
        assert_eq!(q.color, pressed, "{}", k.name());
        // Light: the hover wash is black, as a white one would not show.
        let h = alpha(k, &LIGHT, Part::Button, false, true, false).unwrap();
        let q = alpha(k, &LIGHT, Part::Button, false, true, true).unwrap();
        assert_eq!((h.color, q.color), ([0; 3], [0; 3]), "{}", k.name());
        // A row's washes are 0.55 of a button's.
        let r = alpha(k, &DARK, Part::Row, false, true, false).unwrap();
        assert!((r.alpha - hov * 0.55).abs() < 1e-6);
        assert!(alpha(k, &DARK, Part::Button, false, false, false).is_none());
    }
    assert!(
        alpha(
            PressFeedback::Standard,
            &DARK,
            Part::Button,
            false,
            true,
            true
        )
        .is_none()
    );
    // An accent-filled control: its label's colour at 16%, black at 26%; Faint stays plain.
    let h = alpha(
        PressFeedback::LiftSink,
        &DARK,
        Part::Button,
        true,
        true,
        false,
    )
    .unwrap();
    let q = alpha(
        PressFeedback::LiftSink,
        &DARK,
        Part::Button,
        true,
        true,
        true,
    )
    .unwrap();
    assert_eq!((h.color, h.alpha), (DARK.on_accent, 0.16));
    assert_eq!((q.color, q.alpha), ([0; 3], 0.26));
    let f = alpha(PressFeedback::Faint, &DARK, Part::Button, true, true, false).unwrap();
    assert_eq!((f.color, f.alpha), ([255; 3], 0.07));
}

#[test]
fn only_lift_and_sink_casts_a_shadow_and_a_press_takes_it_away() {
    let on = Feel::settled(true, false);
    let l = PressFeedback::LiftSink
        .lift(&DARK, Part::Button, false, on)
        .unwrap();
    assert_eq!(l.shade, Shade::new(0.0, 6.0, 14.0, 0.40));
    assert_eq!((l.tint, l.strength), ([0; 3], 1.0));
    let a = PressFeedback::LiftSink
        .lift(&DARK, Part::Button, true, on)
        .unwrap();
    assert_eq!(a.shade, Shade::new(0.0, 6.0, 16.0, 0.48));
    assert_eq!(a.tint, DARK.accent);
    let r = PressFeedback::LiftSink
        .lift(&DARK, Part::Row, false, on)
        .unwrap();
    assert_eq!(r.shade, Shade::new(0.0, 5.0, 12.0, 0.35));
    assert!(
        PressFeedback::LiftSink
            .lift(&DARK, Part::Tab, false, on)
            .is_none()
    );
    assert!(
        PressFeedback::LiftSink
            .lift(&DARK, Part::Button, false, Feel::settled(true, true))
            .is_none()
    );
    assert!(
        PressFeedback::LiftSink
            .lift(&DARK, Part::Button, false, Feel::REST)
            .is_none()
    );
    for k in [
        PressFeedback::PressIn,
        PressFeedback::ClearFade,
        PressFeedback::Faint,
        PressFeedback::Standard,
    ] {
        assert!(k.lift(&DARK, Part::Button, false, on).is_none());
    }
}

// ---- the motion, on a clock moved by hand ------------------------------------------------------

struct Rig {
    clock: ManualClock,
    anim: Animator,
}

impl Rig {
    fn new() -> Rig {
        Rig {
            clock: ManualClock::new(),
            anim: {
                // A frame may be as long as the test says: the default caps a step.
                let mut a = Animator::new();
                a.set_max_step(Duration::from_secs(1));
                a
            },
        }
    }

    fn feel(&mut self, k: PressFeedback, ms: u64, hovered: bool, pressed: bool) -> Feel {
        self.clock.advance_ms(ms);
        self.anim.begin_frame(self.clock.now());
        let f = k.feel(&mut self.anim, "button", hovered, pressed);
        self.anim.end_frame();
        f
    }
}

#[test]
fn the_lift_follows_the_140_ms_curve_and_the_wash_follows_ease() {
    let k = PressFeedback::LiftSink;
    let mut rig = Rig::new();
    rig.feel(k, 0, false, false);
    // The frame that brings the new target still draws the old place.
    assert_eq!(k.pose(Part::Button, rig.feel(k, 0, true, false)).dy, 0.0);
    let mid = rig.feel(k, 70, true, false);
    let want = -Easing::bezier(0.2, 0.8, 0.2, 1.0).at(0.5);
    assert!(
        (k.pose(Part::Button, mid).dy - want).abs() < 0.02,
        "{mid:?}"
    );
    let w = k.wash(&DARK, Part::Button, false, mid).unwrap().alpha;
    assert!((w - 0.10 * Easing::EASE.at(0.5)).abs() < 0.005, "{w}");
    let done = rig.feel(k, 80, true, false);
    assert_eq!(k.pose(Part::Button, done).dy, -1.0);
    assert!((k.wash(&DARK, Part::Button, false, done).unwrap().alpha - 0.10).abs() < 1e-5);
    // Pressed: sinks from the lifted place to +1 px and 0.98 over the same time.
    rig.feel(k, 0, true, true);
    let end = rig.feel(k, 140, true, true);
    assert_eq!(
        k.pose(Part::Button, end),
        Pose {
            dy: 1.0,
            scale: 0.98
        }
    );
    assert!(k.lift(&DARK, Part::Button, false, end).is_none());
    // Let go: back up, and the wash settles on the hover value.
    rig.feel(k, 0, true, false);
    let up = rig.feel(k, 140, true, false);
    assert_eq!(k.pose(Part::Button, up).dy, -1.0);
    // The pointer leaves: all of it fades out, and the frame is at rest.
    rig.feel(k, 0, false, false);
    let gone = rig.feel(k, 140, false, false);
    assert!(gone.is_rest());
    assert!(k.wash(&DARK, Part::Button, false, gone).is_none());
}

#[test]
fn press_in_overshoots_its_target_and_springs_back() {
    let k = PressFeedback::PressIn;
    let mut rig = Rig::new();
    rig.feel(k, 0, true, false);
    rig.feel(k, 0, true, true);
    let mut least = 1.0_f32;
    for _ in 0..13 {
        let f = rig.feel(k, 10, true, true);
        least = least.min(k.pose(Part::Button, f).scale);
    }
    assert!(
        least < 0.95,
        "the curve overshoots, so it dips under 0.95: {least}"
    );
    let end = rig.feel(k, 20, true, true);
    assert!((k.pose(Part::Button, end).scale - 0.95).abs() < 1e-5);
}

#[test]
fn faint_and_reduced_motion_are_at_their_targets_at_once() {
    let mut rig = Rig::new();
    rig.feel(PressFeedback::Faint, 0, false, false);
    let f = rig.feel(PressFeedback::Faint, 0, true, true);
    assert_eq!(f, Feel::settled(true, true));
    let mut rig = Rig::new();
    rig.anim.set_system_reduced(true);
    let k = PressFeedback::LiftSink;
    rig.feel(k, 0, false, false);
    let f = rig.feel(k, 0, true, false);
    assert_eq!(k.pose(Part::Button, f).dy, -1.0, "{f:?}");
}

// ---- the pixels --------------------------------------------------------------------------------

fn button_at(pal: &Palette, kind: Kind, k: PressFeedback, feel: Feel, scale: f32) -> Bitmap {
    page(pal, 140, 80, scale, |p| {
        button::draw_feedback(p, pal, BTN, "Save", kind, button::Look::default(), k, feel);
    })
}

#[test]
fn the_default_draws_the_plain_functions_pixel_for_pixel_in_every_state() {
    for pal in [&DARK, &LIGHT] {
        for scale in [1.0, 1.5] {
            for (h, q) in [(false, false), (true, false), (true, true)] {
                let look = button::Look {
                    hovered: h,
                    pressed: q,
                    ..button::Look::default()
                };
                // The feel is not read: give it something else.
                let other = Feel::settled(!h, !q);
                for kind in Kind::ALL {
                    let plain = page(pal, 140, 80, scale, |p| {
                        button::draw(p, pal, BTN, "Save", kind, look)
                    });
                    let std = page(pal, 140, 80, scale, |p| {
                        let k = PressFeedback::Standard;
                        button::draw_feedback(p, pal, BTN, "Save", kind, look, k, other)
                    });
                    assert_eq!(plain.pixels, std.pixels, "{} {h} {q}", kind.name());
                }
                let c = Chip::new("Alex").removable();
                let r = Rect::new(10.0, 10.0, 120.0, chip::HEIGHT);
                let cl = ChoiceLook {
                    hovered: h,
                    pressed: q,
                    ..ChoiceLook::default()
                };
                let plain = page(pal, 140, 50, scale, |p| chip::draw(p, pal, r, &c, cl));
                let std = page(pal, 140, 50, scale, |p| {
                    chip::draw_feedback(p, pal, r, &c, cl, PressFeedback::Standard, other)
                });
                assert_eq!(plain.pixels, std.pixels);
                let row = Rect::new(10.0, 10.0, 120.0, 28.0);
                let state = RowState {
                    hovered: h,
                    pressed: q,
                    ..RowState::default()
                };
                for sel in [Selection::Fill, Selection::Marked] {
                    for radius in [0.0, 5.0] {
                        let plain = page(pal, 140, 50, scale, |p| {
                            draw_row_fill_rounded(p, pal, row, state, sel, radius)
                        });
                        let mut moved = row;
                        let std = page(pal, 140, 50, scale, |p| {
                            let k = PressFeedback::Standard;
                            moved =
                                draw_row_fill_feedback(p, pal, row, state, sel, radius, k, other);
                        });
                        assert_eq!(plain.pixels, std.pixels);
                        assert_eq!(moved, row);
                    }
                }
            }
        }
    }
}

#[test]
fn the_default_selector_is_the_plain_animated_selector() {
    for pal in [&DARK, &LIGHT] {
        let labels = ["All", "Apps", "Files"];
        let r = Rect::new(10.0, 10.0, 200.0, 28.0);
        let draw = |feedback: Option<PressFeedback>| {
            let mut anim = Animator::new();
            anim.begin_frame(ManualClock::new().now());
            page(pal, 230, 50, 1.0, |p| {
                match feedback {
                    None => {
                        draw_selector_animated(p, pal, &mut anim, "t", r, &labels, Some(0), Some(1))
                    }
                    Some(k) => crate::segments::draw_selector_feedback(
                        p,
                        pal,
                        &mut anim,
                        "t",
                        r,
                        &labels,
                        Some(0),
                        Some(1),
                        true,
                        k,
                    ),
                };
            })
        };
        assert_eq!(
            draw(None).pixels,
            draw(Some(PressFeedback::Standard)).pixels
        );
    }
}

#[test]
fn at_rest_every_kind_draws_the_standard_rest_pixel_for_pixel() {
    for pal in [&DARK, &LIGHT] {
        for kind in Kind::ALL {
            let std = button_at(pal, kind, PressFeedback::Standard, Feel::REST, 1.0);
            for k in KINDS {
                let b = button_at(pal, kind, k, Feel::REST, 1.0);
                assert_eq!(std.pixels, b.pixels, "{} {}", kind.name(), k.name());
            }
        }
    }
}

#[test]
fn a_hover_wash_lightens_a_button_in_dark_and_darkens_it_in_light() {
    for (pal, white) in [(&DARK, true), (&LIGHT, false)] {
        let rest = button_at(
            pal,
            Kind::Secondary,
            PressFeedback::ClearFade,
            Feel::REST,
            1.0,
        );
        let hov = button_at(
            pal,
            Kind::Secondary,
            PressFeedback::ClearFade,
            Feel::settled(true, false),
            1.0,
        );
        let down = button_at(
            pal,
            Kind::Secondary,
            PressFeedback::ClearFade,
            Feel::settled(true, true),
            1.0,
        );
        // A pixel of the fill clear of the label: the left padding.
        let (x, y) = (26, 35);
        let base = pixel(&rest, x, y);
        let tone = if white { [255; 3] } else { [0; 3] };
        assert!(near(pixel(&hov, x, y), mix(base, tone, 0.13), 2), "hover");
        // Pressed is black at 22% in both.
        assert!(
            near(pixel(&down, x, y), mix(base, [0; 3], 0.22), 2),
            "pressed"
        );
    }
}

#[test]
fn lift_moves_the_box_up_a_pixel_and_shades_the_page_below_it() {
    for pal in [&DARK, &LIGHT] {
        let k = PressFeedback::LiftSink;
        let rest = button_at(pal, Kind::Secondary, k, Feel::REST, 1.0);
        let hov = button_at(pal, Kind::Secondary, k, Feel::settled(true, false), 1.0);
        // The top edge row of the box moves from y 20 to y 19.
        assert_eq!(pixel(&rest, 60, 19), pal.page);
        assert_ne!(pixel(&hov, 60, 19), pal.page);
        // The shadow lies below the box (the box's bottom is y 49 hovered, 50 at rest).
        assert_eq!(pixel(&rest, 60, 56), pal.page);
        assert_ne!(pixel(&hov, 60, 56), pal.page, "shadow under the lifted box");
        // Pressed: no shadow.
        let down = button_at(pal, Kind::Secondary, k, Feel::settled(true, true), 1.0);
        assert_eq!(pixel(&down, 60, 56), pal.page);
        // Clear fade never casts one.
        let clear = button_at(
            pal,
            Kind::Secondary,
            PressFeedback::ClearFade,
            Feel::settled(true, false),
            1.0,
        );
        assert_eq!(pixel(&clear, 60, 56), pal.page);
    }
}

#[test]
fn a_primary_buttons_shadow_is_tinted_with_the_accent() {
    let k = PressFeedback::LiftSink;
    let plain = button_at(&DARK, Kind::Secondary, k, Feel::settled(true, false), 1.0);
    let primary = button_at(&DARK, Kind::Primary, k, Feel::settled(true, false), 1.0);
    let (a, b) = (pixel(&plain, 60, 54), pixel(&primary, 60, 54));
    let sum = |c: Rgb| c.iter().map(|v| *v as u32).sum::<u32>();
    assert!(sum(a) < sum(DARK.page), "black shadow darkens {a:?}");
    assert!(sum(b) > sum(DARK.page), "accent shadow lightens {b:?}");
}

#[test]
fn press_in_shrinks_the_box_to_095_about_its_centre() {
    let k = PressFeedback::PressIn;
    let rest = button_at(&DARK, Kind::Secondary, k, Feel::REST, 1.0);
    let down = button_at(&DARK, Kind::Secondary, k, Feel::settled(true, true), 1.0);
    // The rest box spans x 20..120; the pressed one 22.5..117.5 and y 20.75..49.25.
    assert_ne!(pixel(&rest, 21, 35), DARK.page);
    assert_eq!(pixel(&down, 21, 35), DARK.page);
    assert_ne!(pixel(&down, 25, 35), DARK.page);
    assert_eq!(pixel(&down, 60, 17), DARK.page);
}

#[test]
fn the_tinted_shadow_is_the_black_one_when_the_tint_is_black_and_leaves_the_box_alone() {
    let draw = |tint: Option<Rgb>| {
        page(&DARK, 100, 80, 1.0, |p| {
            let r = Rect::new(20.0, 20.0, 60.0, 30.0);
            let layers = [Shade::new(0.0, 6.0, 14.0, 0.4)];
            match tint {
                None => p.soft_shadow(r, 5.0, &layers, 1.0),
                Some(t) => p.soft_shadow_tinted(r, 5.0, &layers, 1.0, t),
            }
        })
    };
    let (black, tinted, red) = (draw(None), draw(Some([0; 3])), draw(Some([255, 0, 0])));
    for (a, b) in black.pixels.iter().zip(&tinted.pixels) {
        assert!(a.abs_diff(*b) <= 1);
    }
    assert_eq!(
        pixel(&red, 50, 35),
        DARK.page,
        "inside the box is not touched"
    );
    let c = pixel(&red, 50, 56);
    assert!(c[0] > DARK.page[0] && c[1] < DARK.page[1], "{c:?}");
}

#[test]
fn a_row_lifts_a_pixel_and_hands_back_the_rectangle_it_drew() {
    let row = Rect::new(10.0, 10.0, 120.0, 28.0);
    let state = RowState {
        selected: true,
        ..RowState::default()
    };
    let mut got = row;
    let k = PressFeedback::LiftSink;
    page(&DARK, 140, 60, 1.0, |p| {
        got = draw_row_fill_feedback(
            p,
            &DARK,
            row,
            state,
            Selection::Fill,
            5.0,
            k,
            Feel::settled(true, false),
        );
    });
    assert_eq!(got, Rect::new(10.0, 9.0, 120.0, 28.0));
    page(&DARK, 140, 60, 1.0, |p| {
        got = draw_row_fill_feedback(
            p,
            &DARK,
            row,
            state,
            Selection::Fill,
            5.0,
            k,
            Feel::settled(true, true),
        );
    });
    assert_eq!(got, row, "a pressed row sits at rest");
}

#[test]
fn a_tab_is_washed_in_its_own_option_and_a_chosen_one_in_its_label_colour() {
    let labels = ["All", "Apps", "Files"];
    let r = Rect::new(10.0, 10.0, 240.0, 28.0);
    let mut rects = Vec::new();
    let mut draw = |hovered, pressed| {
        let mut anim = Animator::new();
        anim.begin_frame(ManualClock::new().now());
        page(&DARK, 260, 50, 1.0, |p| {
            rects = crate::segments::draw_selector_feedback(
                p,
                &DARK,
                &mut anim,
                "tabs",
                r,
                &labels,
                Some(0),
                hovered,
                pressed,
                PressFeedback::ClearFade,
            );
        })
    };
    let rest = draw(None, false);
    let hov = draw(Some(1), false);
    let on_chosen = draw(Some(0), false);
    let down = draw(Some(1), true);
    // The second option's left padding, clear of its label.
    let (x, y) = ((rects[1].x + 4.0) as usize, 24);
    assert_eq!(pixel(&rest, x, y), DARK.popup);
    assert!(near(pixel(&hov, x, y), mix(DARK.popup, [255; 3], 0.13), 2));
    assert!(near(pixel(&down, x, y), mix(DARK.popup, [0; 3], 0.22), 2));
    // The chosen option is accent filled: washed in the label's colour at 16%.
    let a = pixel(&on_chosen, (rects[0].x + 4.0) as usize, 24);
    assert!(near(a, mix(DARK.accent, DARK.on_accent, 0.16), 2), "{a:?}");
}

#[test]
fn nonsense_in_draws_nothing_and_does_not_panic() {
    let nan = Rect::new(f32::NAN, 0.0, 10.0, 10.0);
    let feel = PressFeedback::LiftSink.feel(&mut Animator::new(), "x", true, true);
    let mut feels = vec![feel, Feel::REST];
    feels.push(Feel {
        hover_move: f32::NAN,
        press_move: f32::INFINITY,
        hover_wash: f32::NEG_INFINITY,
        ..Feel::settled(true, true)
    });
    for pal in [&DARK, &LIGHT] {
        for k in PressFeedback::ALL {
            for f in &feels {
                for r in [
                    nan,
                    Rect::new(0.0, 0.0, 0.0, 10.0),
                    Rect::new(1.0, 1.0, f32::INFINITY, 4.0),
                ] {
                    let mut bmp = Bitmap::new(20, 20);
                    let mut gfx = Gfx::new();
                    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                    assert_eq!(k.begin(&mut p, pal, r, 4.0, Part::Button, true, *f).w, r.w);
                    k.finish(&mut p, pal, r, 4.0, Part::Row, false, *f);
                    button::draw_feedback(
                        &mut p,
                        pal,
                        r,
                        "x",
                        Kind::Primary,
                        button::Look::default(),
                        k,
                        *f,
                    );
                }
                let pose = k.pose(Part::Button, *f);
                assert!(pose.dy.is_finite() && pose.scale.is_finite());
                if let Some(w) = k.wash(pal, Part::Row, true, *f) {
                    assert!((0.0..=1.0).contains(&w.alpha));
                }
            }
        }
    }
}

// ---- the sheet ---------------------------------------------------------------------------------

/// Every kind, in rest, hover and pressed, for a primary button, a plain button, a chip, a tab
/// bar and a row, light and dark, at scale 1 and 1.5. `cargo test --release -p mdshared-ui
/// press_feedback_sheet -- --ignored`, then open `target/specimen/press-feedback-*.png`.
#[test]
#[ignore = "writes the specimen PNGs for visual review"]
fn press_feedback_sheet() {
    let (w, band, head) = (720.0, 46.0, 28.0);
    let all = PressFeedback::ALL;
    let h = head + band * 3.0 * all.len() as f32 + 8.0;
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
                for (c, t) in ["primary", "button", "chip", "tab", "row"]
                    .iter()
                    .enumerate()
                {
                    let x = [150.0, 262.0, 372.0, 462.0, 586.0][c];
                    p.text(Face::Ui, 11.0, x, 14.0, t, pal.muted, 100.0);
                }
                let mut y = head;
                for k in all {
                    for (label, hv, pr) in [
                        ("rest", false, false),
                        ("hover", true, false),
                        ("pressed", true, true),
                    ] {
                        p.text(
                            Face::Ui,
                            12.0,
                            12.0,
                            y + band / 2.0,
                            &format!("{}  {label}", k.label()),
                            pal.text,
                            130.0,
                        );
                        let feel = Feel::settled(hv, pr);
                        let look = button::Look {
                            hovered: hv,
                            pressed: pr,
                            ..button::Look::default()
                        };
                        let cy = y + (band - 30.0) / 2.0;
                        button::draw_feedback(
                            &mut p,
                            &pal,
                            Rect::new(150.0, cy, 96.0, 30.0),
                            "Primary",
                            Kind::Primary,
                            look,
                            k,
                            feel,
                        );
                        button::draw_feedback(
                            &mut p,
                            &pal,
                            Rect::new(262.0, cy, 96.0, 30.0),
                            "Button",
                            Kind::Secondary,
                            look,
                            k,
                            feel,
                        );
                        let cl = ChoiceLook {
                            hovered: false,
                            pressed: false,
                            ..ChoiceLook::default()
                        };
                        let chip = Chip::new("Chip");
                        chip::draw_feedback(
                            &mut p,
                            &pal,
                            Rect::new(372.0, y + (band - 28.0) / 2.0, 76.0, 28.0),
                            &chip,
                            cl,
                            k,
                            feel,
                        );
                        let mut anim = Animator::new();
                        anim.begin_frame(ManualClock::new().now());
                        let bar = Rect::new(462.0, y + (band - 28.0) / 2.0, 112.0, 28.0);
                        crate::segments::draw_selector_feedback(
                            &mut p,
                            &pal,
                            &mut anim,
                            "tab",
                            bar,
                            &["On", "Off"],
                            Some(0),
                            hv.then_some(1),
                            pr,
                            k,
                        );
                        let row = Rect::new(586.0, y + (band - 28.0) / 2.0, 120.0, 28.0);
                        let moved = draw_row_fill_feedback(
                            &mut p,
                            &pal,
                            row,
                            RowState {
                                hovered: hv,
                                pressed: pr,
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
                            100.0,
                        );
                        y += band;
                    }
                }
            }
            bmp.write_png(&dir.join(format!("press-feedback-{name}-{tag}.png")))
                .unwrap();
        }
    }
}

use super::*;
use crate::anim::{Clock, ManualClock};
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

const BOX: Rect = Rect::new(40.0, 32.0, 100.0, 28.0);
const AREA: Rect = Rect::new(0.0, 0.0, 320.0, 144.0);

fn render(pal: &Palette, scale: f32, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new((AREA.w * scale) as u32, (AREA.h * scale) as u32);
    bmp.clear(pal.page);
    draw(&mut Painter::new(&mut bmp, &mut Gfx::new(), scale));
    bmp
}

fn pixel(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let at = (y * bmp.width as usize + x) * 4;
    [bmp.pixels[at + 2], bmp.pixels[at + 1], bmp.pixels[at]]
}

#[test]
fn hover_and_faint_use_the_palette_wash_on_opaque_and_clear_faces() {
    for (base, neutral, wash) in [(&LIGHT, [255; 3], [0; 3]), (&DARK, [0; 3], [255; 3])] {
        let pal = Palette {
            page: neutral,
            ..*base
        };
        for scale in [1.0, 1.5] {
            for (press, state, alpha) in [
                (PressStyle::LiftAndSink, State::Hovered, 0.10),
                (PressStyle::Faint, State::Hovered, 0.07),
                (PressStyle::Faint, State::Pressed, 0.12),
            ] {
                let pose = press.pose(state, MotionStyle::None, false);
                for fill in [Some(neutral), None] {
                    let mut bmp = Bitmap::new((AREA.w * scale) as u32, (AREA.h * scale) as u32);
                    bmp.clear(neutral);
                    Surface {
                        fill,
                        ..Surface::default()
                    }
                    .draw(
                        &mut Painter::new(&mut bmp, &mut Gfx::new(), scale),
                        &pal,
                        BOX,
                        pose,
                    );
                    let sample = pixel(
                        &bmp,
                        (BOX.cx() * scale) as usize,
                        (BOX.cy() * scale) as usize,
                    );
                    let expected = if fill.is_some() {
                        mix(neutral, wash, alpha)
                    } else {
                        // A wash directly over the bitmap truncates the coverage to parts
                        // of 256 and truncates the final channel as well.
                        let parts = (alpha * 256.0) as u32;
                        let channel = (u32::from(wash[0]) * parts
                            + u32::from(neutral[0]) * (256 - parts))
                            / 256;
                        [channel as u8; 3]
                    };
                    assert_ne!(sample, neutral);
                    assert_eq!(
                        sample, expected,
                        "dark={}, scale={scale}, fill={fill:?}, {press:?} {state:?}",
                        pal.dark
                    );
                }
            }
        }
    }
}

#[test]
fn damage_covers_the_overshooting_release_and_the_hover_shadow_at_both_scales() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    let face = Rect::new(80.0, 50.0, 1400.0, 50.0);
    let mut sample = |ms, state| {
        clock.advance_ms(ms);
        anim.begin_frame(clock.now());
        let pose = PressStyle::PressIn.animate(&mut anim, "wide", state, MotionStyle::Lively, true);
        anim.end_frame();
        pose
    };
    sample(0, State::Pressed);
    sample(0, State::Rest);
    let overshoot = (0..11)
        .map(|_| sample(18, State::Rest))
        .max_by(|a, b| a.scale().total_cmp(&b.scale()))
        .unwrap();
    assert!(overshoot.rect(face).x < face.x - 3.0);
    let hover = PressStyle::LiftAndSink.pose(State::Hovered, MotionStyle::Lively, true);
    for pal in [&LIGHT, &DARK] {
        let surface = Surface {
            radius: 8.0,
            fill: Some(pal.accent),
            finish: Finish::SoftDepth,
            depth: Depth::Primary,
            ..Default::default()
        };
        for scale in [1.0, 1.5] {
            for pose in [overshoot, hover] {
                let render = |clip| {
                    let mut bmp = Bitmap::new((1600.0 * scale) as u32, (170.0 * scale) as u32);
                    bmp.clear(pal.page);
                    let mut gfx = Gfx::new();
                    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                    if clip {
                        p.clip(surface.damage(face));
                    }
                    surface.draw(&mut p, pal, face, pose);
                    bmp.pixels
                };
                assert!(
                    render(false) == render(true),
                    "damage clipped pixels at scale {scale}"
                );
            }
        }
    }
}

#[test]
fn press_styles_take_their_own_wash_and_travel_and_stop_scheduling_at_rest() {
    let hover = PressStyle::LiftAndSink.pose(State::Hovered, MotionStyle::Subtle, false);
    assert_eq!(hover.rect(BOX).y, BOX.y - 1.0);
    let down = PressStyle::LiftAndSink.pose(State::Pressed, MotionStyle::Lively, false);
    assert!((down.scale() - 0.96).abs() < 1e-6);
    assert!((down.rect(BOX).cy() - BOX.cy() - 2.0).abs() < 1e-5);
    assert_eq!(
        PressStyle::PressIn
            .pose(State::Pressed, MotionStyle::Subtle, false)
            .scale(),
        0.95
    );
    assert_eq!(
        PressStyle::ClearFade
            .pose(State::Pressed, MotionStyle::Subtle, false)
            .wash,
        (0.0, 0.22)
    );
    assert_eq!(
        PressStyle::Faint
            .pose(State::Pressed, MotionStyle::Lively, true)
            .wash,
        (0.12, 0.0)
    );
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_max_step(std::time::Duration::from_secs(1));
    let mut frame = |ms, state, reduced| {
        clock.advance_ms(ms);
        anim.set_system_reduced(reduced);
        anim.begin_frame(clock.now());
        let pose =
            PressStyle::LiftAndSink.animate(&mut anim, "button", state, MotionStyle::Subtle, true);
        (pose, anim.end_frame().is_some())
    };
    assert_eq!(frame(0, State::Rest, false), (Pose::default(), false));
    assert_eq!(frame(0, State::Hovered, false), (Pose::default(), true));
    let (half, more) = frame(65, State::Hovered, false);
    assert!(more && half.rect(BOX).y < BOX.y && half.rect(BOX).y > BOX.y - 1.0);
    assert_eq!(
        frame(75, State::Hovered, false),
        (
            PressStyle::LiftAndSink.pose(State::Hovered, MotionStyle::Subtle, true),
            false
        )
    );
    let (reduced, more) = frame(0, State::Pressed, true);
    assert!(!more && reduced.rect(BOX) == BOX && reduced.wash == (0.0, 0.26));
}

#[test]
fn top_light_and_tinted_depth_touch_only_the_expected_edges() {
    for (pal, scale) in [(&LIGHT, 1.0), (&LIGHT, 1.5), (&DARK, 1.0), (&DARK, 1.5)] {
        let at = |bmp: &Bitmap, x, y| {
            pixel(
                bmp,
                (x as f32 * scale) as usize,
                (y as f32 * scale) as usize,
            )
        };
        let flat = Surface {
            radius: 8.0,
            fill: Some(pal.accent),
            ..Surface::default()
        };
        let depth = Surface {
            finish: Finish::SoftDepth,
            depth: Depth::Primary,
            ..flat
        };
        let b = render(pal, scale, |p| {
            flat.draw(p, pal, BOX, Pose::default());
        });
        let s = render(pal, scale, |p| {
            depth.draw(p, pal, BOX, Pose::default());
        });
        assert_eq!(at(&s, 90, 47), pal.accent);
        assert_ne!(at(&s, 90, 32), at(&b, 90, 32));
        assert_eq!(at(&s, 90, 59), at(&b, 90, 59));
        assert_ne!(at(&s, 90, 64), at(&b, 90, 64));
        let bounds = depth.damage(BOX);
        for y in 0..s.height as usize {
            for x in 0..s.width as usize {
                assert!(
                    bounds.contains(x as f32 / scale, y as f32 / scale)
                        || pixel(&s, x, y) == pal.page
                );
            }
        }
        let shade = [Shade::new(0.0, 3.0, 10.0, 0.45)];
        let black = render(pal, scale, |p| p.soft_shadow(BOX, 8.0, &shade, 1.0));
        let tinted_black = render(pal, scale, |p| {
            p.soft_shadow_tinted(BOX, 8.0, &shade, 1.0, [0; 3])
        });
        assert_eq!(black.pixels, tinted_black.pixels);
        let red = render(pal, scale, |p| {
            p.soft_shadow_tinted(BOX, 8.0, &shade, 1.0, [255, 0, 0])
        });
        let ink = at(&red, 90, 62);
        assert!(ink[0] > at(&black, 90, 62)[0] && ink[1] < pal.page[1]);
        let pressed = render(pal, scale, |p| {
            depth.draw(
                p,
                pal,
                BOX,
                PressStyle::LiftAndSink.pose(State::Pressed, MotionStyle::Subtle, true),
            );
        });
        assert_eq!(at(&pressed, 90, 64), pal.page);
    }
}

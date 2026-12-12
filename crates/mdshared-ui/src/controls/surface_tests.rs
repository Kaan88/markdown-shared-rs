use super::*;
use crate::anim::{Clock, ManualClock};
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT, Palette};
use mdshared_text::Bitmap;

const BOX: Rect = Rect::new(40.0, 32.0, 100.0, 28.0);
const AREA: Rect = Rect::new(0.0, 0.0, 320.0, 144.0);

fn render(pal: &Palette, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new(AREA.w as u32, AREA.h as u32);
    bmp.clear(pal.page);
    draw(&mut Painter::new(&mut bmp, &mut Gfx::new(), 1.0));
    bmp
}

fn pixel(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let at = (y * bmp.width as usize + x) * 4;
    [bmp.pixels[at + 2], bmp.pixels[at + 1], bmp.pixels[at]]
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
    for pal in [&LIGHT, &DARK] {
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
        let b = render(pal, |p| {
            flat.draw(p, pal, BOX, Pose::default());
        });
        let s = render(pal, |p| {
            depth.draw(p, pal, BOX, Pose::default());
        });
        assert_eq!(pixel(&s, 90, 47), pal.accent);
        assert_ne!(pixel(&s, 90, 32), pixel(&b, 90, 32));
        assert_eq!(pixel(&s, 90, 59), pixel(&b, 90, 59));
        assert_ne!(pixel(&s, 90, 64), pixel(&b, 90, 64));
        let bounds = depth.damage(BOX);
        for y in 0..AREA.h as usize {
            for x in 0..AREA.w as usize {
                assert!(bounds.contains(x as f32, y as f32) || pixel(&s, x, y) == pal.page);
            }
        }
        let shade = [Shade::new(0.0, 3.0, 10.0, 0.45)];
        let black = render(pal, |p| p.soft_shadow(BOX, 8.0, &shade, 1.0));
        let tinted_black = render(pal, |p| p.soft_shadow_tinted(BOX, 8.0, &shade, 1.0, [0; 3]));
        assert_eq!(black.pixels, tinted_black.pixels);
        let red = render(pal, |p| {
            p.soft_shadow_tinted(BOX, 8.0, &shade, 1.0, [255, 0, 0])
        });
        let ink = pixel(&red, 90, 62);
        assert!(ink[0] > pixel(&black, 90, 62)[0] && ink[1] < pal.page[1]);
        let pressed = render(pal, |p| {
            depth.draw(
                p,
                pal,
                BOX,
                PressStyle::LiftAndSink.pose(State::Pressed, MotionStyle::Subtle, true),
            );
        });
        assert_eq!(pixel(&pressed, 90, 64), pal.page);
    }
}

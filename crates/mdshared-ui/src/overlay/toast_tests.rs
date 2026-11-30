use super::*;
use crate::anim::Stack;
use crate::anim::{Clock, ManualClock};
use crate::gfx::{Face, Gfx};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const PAGE: Rect = Rect::new(0.0, 0.0, 640.0, 400.0);

fn with_painter<R>(f: impl FnOnce(&mut Painter) -> R) -> R {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    f(&mut p)
}

fn shot(pal: &Palette, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new(PAGE.w as u32, PAGE.h as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(PAGE, pal.page);
        draw(&mut p);
    }
    bmp
}

fn undo() -> RichToast {
    with_painter(|p| {
        Bubble::toast_with(
            p,
            PAGE,
            Some(crate::glyph::INFO),
            "Moved to Archive",
            Some("Undo"),
            Some(8),
            true,
        )
    })
}

#[test]
fn a_toast_with_only_text_stands_where_a_plain_toast_stands() {
    for text in ["Saved", "A longer message of an odd width, iii", ""] {
        with_painter(|p| {
            let plain = Bubble::toast(p, text, PAGE);
            let rich = Bubble::toast_with(p, PAGE, None, text, None, None, false);
            assert_eq!(plain.rect, rich.rect);
            for pal in [&LIGHT, &DARK] {
                assert_eq!(
                    shot(pal, |p| plain.draw(p, pal)).pixels,
                    shot(pal, |p| rich.draw(p, pal, None)).pixels
                );
            }
            assert!(rich.action.is_none() && rich.close.is_none() && rich.glyph_rect().is_none());
        });
    }
}

#[test]
fn the_parts_sit_in_order_inside_the_card_and_hits_find_them() {
    let t = undo();
    let (a, c, g) = (t.action.unwrap(), t.close.unwrap(), t.glyph_rect().unwrap());
    for r in [a, c, g] {
        assert!(r.x >= t.rect.x && r.right() <= t.rect.right(), "{r:?}");
        assert!(r.y >= t.rect.y && r.bottom() <= t.rect.bottom(), "{r:?}");
    }
    assert!(g.right() < a.x && a.right() < c.x);
    assert!((t.rect.cx() - PAGE.cx()).abs() <= 1.0);
    assert_eq!(t.rect.bottom(), PAGE.bottom() - 28.0);
    assert_eq!(t.hit(a.cx(), a.cy()), Some(ToastHit::Action));
    assert_eq!(t.hit(c.cx(), c.cy()), Some(ToastHit::Close));
    assert_eq!(t.hit(g.cx(), g.cy()), Some(ToastHit::Body));
    assert_eq!(t.hit(t.rect.x - 1.0, t.rect.cy()), None);
    assert_eq!(t.hit(f32::NAN, t.rect.cy()), None);
}

#[test]
fn a_long_text_is_cut_to_the_page_and_the_parts_stay_whole() {
    let long = "A message far too long to fit on one toast across a narrow page ".repeat(4);
    let narrow = Rect::new(0.0, 0.0, 360.0, 300.0);
    let t = with_painter(|p| Bubble::toast_with(p, narrow, None, &long, Some("Undo"), None, true));
    assert!(t.rect.w <= narrow.w - 32.0 + 0.5);
    let (a, c) = (t.action.unwrap(), t.close.unwrap());
    assert!(a.right() < c.x && c.right() <= t.rect.right());
}

#[test]
fn nonsense_sizes_place_and_draw_without_panicking() {
    for page in [
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(f32::NAN, 0.0, 100.0, 100.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 100.0),
    ] {
        let t =
            with_painter(|p| Bubble::toast_with(p, page, Some(""), "", Some(""), Some(0), true));
        assert!(t.rect.w.is_finite() && t.rect.y.is_finite());
        shot(&LIGHT, |p| t.draw(p, &LIGHT, Some(ToastHit::Close)));
    }
}

#[test]
fn the_action_is_accent_ink_and_presence_one_is_the_plain_draw() {
    for pal in [&LIGHT, &DARK] {
        let t = undo();
        let still = shot(pal, |p| t.draw(p, pal, None));
        let there = shot(pal, |p| t.draw_presence(p, pal, 1.0, None));
        assert_eq!(still.pixels, there.pixels);
        let gone = shot(pal, |p| t.draw_presence(p, pal, 0.0, None));
        assert_eq!(gone.pixels, shot(pal, |_| ()).pixels);
        let a = t.action.unwrap();
        let mut accent = 0;
        for y in a.y as usize..a.bottom() as usize {
            for x in a.x as usize..a.right() as usize {
                let o = (y * still.width as usize + x) * 4;
                let c = [still.pixels[o + 2], still.pixels[o + 1], still.pixels[o]];
                let d: i32 = (0..3)
                    .map(|i| (c[i] as i32 - pal.accent[i] as i32).abs())
                    .sum();
                accent += (d < 60) as usize;
            }
        }
        assert!(accent > 5, "no accent action");
        let hover = shot(pal, |p| t.draw(p, pal, Some(ToastHit::Close)));
        assert_ne!(hover.pixels, still.pixels);
        // Presence bounds hold every pixel the toast touches as it rises.
        let b = t.presence_bounds();
        let mid = shot(pal, |p| t.draw_presence(p, pal, 0.5, None));
        let blank = shot(pal, |_| ());
        for y in 0..PAGE.h as usize {
            for x in 0..PAGE.w as usize {
                let o = (y * PAGE.w as usize + x) * 4;
                if mid.pixels[o..o + 4] != blank.pixels[o..o + 4] {
                    assert!(b.contains(x as f32 + 0.5, y as f32 + 0.5), "{x},{y}");
                }
            }
        }
    }
}

#[test]
fn the_stack_shows_three_bottom_centre_eight_apart() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    let mut stack = toast_stack_new();
    for i in 0..4 {
        stack.push(Toast::new(format!("Toast {i}")).closable(true), None);
    }
    let mut placed = Vec::new();
    for _ in 0..60 {
        clock.advance_ms(16);
        anim.begin_frame(clock.now());
        let mut bmp = Bitmap::new(PAGE.w as u32, PAGE.h as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        placed = toast_stack(&mut p, &LIGHT, PAGE, &mut stack, &mut anim, "toasts", None);
        anim.end_frame();
    }
    assert_eq!(placed.len(), STACK_MAX);
    // The newest at the bottom, where one toast stands; each above it a height and a gap up.
    let bottoms: Vec<f32> = placed.iter().map(|(_, t)| t.rect.bottom()).collect();
    let base = PAGE.bottom() - 28.0;
    assert_eq!(
        bottoms,
        vec![base, base - TOAST_H - 8.0, base - 2.0 * (TOAST_H + 8.0)]
    );
    assert_eq!(placed[0].1.toast.text(), "Toast 3");
    for (_, t) in &placed {
        assert!((t.rect.cx() - PAGE.cx()).abs() <= 1.0);
    }
}

/// Rich toasts in a stack of three, the top one on its way in, light and dark at scale 1 and
/// 1.5: `cargo test -p mdshared-ui toast_stack_sheet -- --ignored`, PNGs in `target/specimen/`.
#[test]
#[ignore]
fn toast_stack_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    for (pal, theme) in [(&LIGHT, "light"), (&DARK, "dark")] {
        for (scale, sfx) in [(1.0, ""), (1.5, "-150")] {
            let clock = ManualClock::new();
            let mut anim = Animator::new();
            let mut stack = toast_stack_new();
            stack.push(
                Toast::new("Event saved to Work").glyph(crate::glyph::CHECK),
                None,
            );
            stack.push(
                Toast::new("Sending \u{201c}Re: Q3 planning\u{201d}\u{2026}")
                    .action("Undo")
                    .countdown(Some(8)),
                None,
            );
            stack.push(
                Toast::new("Moved to Archive")
                    .glyph(crate::glyph::INFO)
                    .action("Undo")
                    .closable(true),
                None,
            );
            let mut bmp = Bitmap::new((PAGE.w * scale) as u32, (PAGE.h * scale) as u32);
            for _ in 0..40 {
                clock.advance_ms(16);
                anim.begin_frame(clock.now());
                let mut gfx = Gfx::new();
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                p.fill(PAGE, pal.page);
                toast_stack(&mut p, pal, PAGE, &mut stack, &mut anim, "toasts", None);
                anim.end_frame();
            }
            bmp.write_png(&out.join(format!("toast-stack-{theme}{sfx}.png")))
                .unwrap();
        }
    }
}

#[test]
fn the_width_is_the_sum_of_the_parts_and_a_countdown_keeps_two_digits_of_room() {
    with_painter(|p| {
        let t = Toast::new("Moved")
            .glyph(crate::glyph::INFO)
            .action("Undo")
            .countdown(Some(9))
            .closable(true);
        let r = t.place(p, 300.0, 300.0, 600.0);
        // A second way: padding, the parts and a gap between each two, the close square.
        let text = p.measure(Face::Ui, 13.0, "Moved").ceil();
        let action = p.measure(Face::Semibold, 13.0, "Undo").ceil();
        let count = p.measure(Face::Ui, 12.0, "88 s").ceil();
        let sum =
            2.0 * TOAST_PAD + 16.0 + text + action + count + 3.0 * TOAST_GAP + TOAST_GAP + 24.0
                - 8.0;
        assert_eq!(r.rect.w, sum.round());
        // From 10 to 9 the card keeps its place.
        let ten = t.clone().countdown(Some(10)).place(p, 300.0, 300.0, 600.0);
        assert_eq!(ten.rect, r.rect);
        // No trailing gap: text alone with a glyph ends at the padding.
        let g = Toast::new("Hi")
            .glyph(crate::glyph::INFO)
            .place(p, 300.0, 300.0, 600.0);
        let hi = p.measure(Face::Ui, 13.0, "Hi").ceil();
        assert_eq!(
            g.rect.w,
            (2.0 * TOAST_PAD + 16.0 + TOAST_GAP + hi).max(80.0).round()
        );
    });
}

#[test]
fn on_a_narrow_page_the_parts_stay_on_the_card() {
    with_painter(|p| {
        let t = Toast::new("Moved to Archive")
            .glyph(crate::glyph::INFO)
            .action("Undo")
            .countdown(Some(8))
            .closable(true);
        for max in [0.0, 50.0, 120.0, f32::NAN, f32::INFINITY] {
            let r = t.place(p, f32::NAN, f32::INFINITY, max);
            let (a, c) = (r.action.unwrap(), r.close.unwrap());
            assert!(r.rect.w.is_finite());
            assert!(
                a.x >= r.rect.x && a.right() < c.x && c.right() <= r.rect.right(),
                "{max}"
            );
        }
    });
}

#[test]
fn the_stack_hovers_the_keyed_toast_and_draws_from_the_top_down() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    let mut stack = toast_stack_new();
    let a = stack.push(Toast::new("One").action("Undo"), None);
    let b = stack.push(Toast::new("Two").action("Undo"), None);
    let draw = |stack: &mut Stack<Toast>, anim: &mut Animator, hover| {
        let mut bmp = Bitmap::new(PAGE.w as u32, PAGE.h as u32);
        let mut gfx = Gfx::new();
        let placed;
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.fill(PAGE, LIGHT.page);
            placed = toast_stack(&mut p, &LIGHT, PAGE, stack, anim, "toasts", hover);
        }
        (bmp, placed)
    };
    let mut last = None;
    for _ in 0..60 {
        clock.advance_ms(16);
        anim.begin_frame(clock.now());
        last = Some(draw(&mut stack, &mut anim, None));
        anim.end_frame();
    }
    let (plain, placed) = last.unwrap();
    assert_eq!(placed[0].0, b);
    anim.begin_frame(clock.now());
    let (lit, _) = draw(&mut stack, &mut anim, Some((a, ToastHit::Action)));
    anim.end_frame();
    // Only the upper toast (key `a`) changes: its action is underlined.
    let lower = placed[0].1.rect;
    let upper = placed[1].1.rect;
    let mut changed_upper = false;
    for y in 0..PAGE.h as usize {
        for x in 0..PAGE.w as usize {
            let o = (y * PAGE.w as usize + x) * 4;
            if plain.pixels[o..o + 4] != lit.pixels[o..o + 4] {
                assert!(upper.contains(x as f32, y as f32), "{x},{y}");
                changed_upper = true;
            }
        }
    }
    assert!(changed_upper);
    // The lower card's top edge row is the card's own line, not darkened by the upper shadow:
    // the lower one is drawn last.
    let o = ((lower.y as usize + 1) * PAGE.w as usize + lower.cx() as usize) * 4;
    let c = [plain.pixels[o + 2], plain.pixels[o + 1], plain.pixels[o]];
    assert_eq!(c, LIGHT.popup);
}

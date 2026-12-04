use super::*;
use crate::anim::{Animator, Clock, Id, ManualClock, document, pop};
use crate::gfx::{Gfx, mix};
use crate::overlay::{DIALOG_RISE, dialog_bounds, dialog_card, draw_dialog_card_footer};
use crate::scrollarea::ScrollArea;
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const PALETTES: [(&Palette, &str); 4] = [
    (&LIGHT, "light"),
    (&DARK, "dark"),
    (&HIGH_CONTRAST_LIGHT, "hc-light"),
    (&HIGH_CONTRAST_DARK, "hc-dark"),
];
const UNDER: [u8; 3] = [40, 90, 200];
const AREA: Rect = Rect::new(20.0, 10.0, 160.0, 120.0);

fn bitmap(scale: f32, w: f32, h: f32) -> Bitmap {
    let mut b = Bitmap::new((w * scale).ceil() as u32, (h * scale).ceil() as u32);
    b.clear(UNDER);
    b
}

fn draw(scale: f32, paint: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
    let mut b = bitmap(scale, 200.0, 140.0);
    paint(&mut Painter::new(&mut b, &mut Gfx::new(), scale));
    b
}

fn px(b: &Bitmap, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * b.width + x) * 4) as usize;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 1)
}

// ---- the model -----------------------------------------------------------------------------

fn placed() -> Sheet<u32> {
    let mut focus = Focus::new();
    let mut s = Sheet::open(&mut focus, SCOPE, None);
    s.place(Rect::new(0.0, 0.0, 400.0, 300.0), 200.0, 160.0);
    s
}

#[test]
fn a_press_on_the_card_is_inside_on_the_scrim_is_scrim_and_elsewhere_is_consumed() {
    let mut s = placed();
    assert_eq!(s.card(), Rect::new(100.0, 70.0, 200.0, 160.0));
    assert_eq!(s.press(150.0, 100.0), SheetOutcome::Inside);
    assert_eq!(s.press(10.0, 10.0), SheetOutcome::Scrim);
    assert_eq!(s.press(399.0, 299.0), SheetOutcome::Scrim);
    assert_eq!(s.press(400.0, 150.0), SheetOutcome::Consumed, "the rail");
    assert_eq!(s.press(-1.0, 5.0), SheetOutcome::Consumed);
    // The card's own top left is on it, its right edge is not.
    assert_eq!(s.press(100.0, 70.0), SheetOutcome::Inside);
    assert_eq!(s.press(300.0, 100.0), SheetOutcome::Scrim);
}

#[test]
fn a_release_acts_only_after_a_press_that_began_on_the_card() {
    let mut s = placed();
    // The click that opened the sheet: a release with no press.
    assert_eq!(s.release(150.0, 100.0), SheetOutcome::Consumed);
    // Card to card, and card to the scrim (the release is still the content's).
    s.press(150.0, 100.0);
    assert_eq!(s.release(150.0, 100.0), SheetOutcome::Inside);
    s.press(150.0, 100.0);
    assert_eq!(s.release(5.0, 5.0), SheetOutcome::Inside);
    // Scrim to card acts on nothing, and so does the second release of one press.
    s.press(5.0, 5.0);
    assert_eq!(s.release(150.0, 100.0), SheetOutcome::Consumed);
    s.press(150.0, 100.0);
    s.release(150.0, 100.0);
    assert_eq!(s.release(150.0, 100.0), SheetOutcome::Consumed);
    // A press outside the area is held as nothing.
    s.press(500.0, 5.0);
    assert_eq!(s.release(150.0, 100.0), SheetOutcome::Consumed);
}

#[test]
fn cancel_drops_a_held_press_so_the_release_acts_on_nothing_and_says_whether_there_was_one() {
    let mut s = placed();
    assert!(!s.cancel());
    s.press(150.0, 100.0);
    assert!(s.cancel());
    assert!(!s.cancel());
    assert_eq!(s.release(150.0, 100.0), SheetOutcome::Consumed);
    s.press(5.0, 5.0);
    assert!(s.cancel(), "a press on the scrim is held too");
}

#[test]
fn a_press_state_machine_agrees_with_a_plain_model_on_random_input() {
    let mut s = placed();
    // The plain model: where the last press was, and the answer it earns.
    let (card, area) = (s.card(), s.area());
    let mut last: Option<(f32, f32)> = None;
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = move |n: u64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    for _ in 0..4000 {
        let (x, y) = (next(460) as f32 - 30.0, next(360) as f32 - 30.0);
        match next(3) {
            0 => {
                let want = if card.contains(x, y) {
                    SheetOutcome::Inside
                } else if area.contains(x, y) {
                    SheetOutcome::Scrim
                } else {
                    SheetOutcome::Consumed
                };
                assert_eq!(s.press(x, y), want);
                last = Some((x, y));
            }
            1 => {
                let want = match last.take() {
                    Some((px, py)) if card.contains(px, py) => SheetOutcome::Inside,
                    _ => SheetOutcome::Consumed,
                };
                assert_eq!(s.release(x, y), want);
            }
            _ => {
                assert_eq!(s.cancel(), last.take().is_some());
            }
        }
    }
}

#[test]
fn escape_closes_and_every_other_key_is_the_contents() {
    let s = placed();
    assert_eq!(s.key(&KeyName::Escape), SheetOutcome::Close);
    for k in [KeyName::Tab, KeyName::Enter, KeyName::Space, KeyName::Down] {
        assert_eq!(s.key(&k), SheetOutcome::Inside, "{k:?}");
    }
}

#[test]
fn hit_is_inside_on_the_card_and_changes_nothing() {
    let s = placed();
    let before = s;
    assert_eq!(s.hit(150.0, 100.0), SheetOutcome::Inside);
    assert_eq!(s.hit(5.0, 5.0), SheetOutcome::Consumed);
    assert_eq!(s.hit(f32::NAN, 5.0), SheetOutcome::Consumed);
    assert_eq!(s, before);
}

#[test]
fn a_card_press_keeps_moves_and_release_inside_until_released_or_cancelled() {
    let mut s = placed();
    assert_eq!(s.press(150.0, 100.0), SheetOutcome::Inside);
    assert_eq!(s.hit(5.0, 5.0), SheetOutcome::Inside);
    assert_eq!(s.hit(500.0, 5.0), SheetOutcome::Inside);
    assert_eq!(s.hit(f32::NAN, 5.0), SheetOutcome::Consumed);
    assert_eq!(s.release(500.0, 5.0), SheetOutcome::Inside);
    assert_eq!(s.hit(5.0, 5.0), SheetOutcome::Consumed);
    s.press(150.0, 100.0);
    s.cancel();
    assert_eq!(s.hit(5.0, 5.0), SheetOutcome::Consumed);
    s.press(5.0, 5.0);
    assert_eq!(s.hit(5.0, 5.0), SheetOutcome::Consumed);
}

#[test]
fn points_that_are_not_numbers_are_consumed() {
    let mut s = placed();
    for (x, y) in [
        (f32::NAN, 100.0),
        (100.0, f32::NAN),
        (f32::INFINITY, 100.0),
        (100.0, f32::NEG_INFINITY),
    ] {
        assert_eq!(s.press(x, y), SheetOutcome::Consumed);
        assert_eq!(s.hit(x, y), SheetOutcome::Consumed);
    }
    // A bad press does not leave an earlier good one held; a bad release acts on nothing.
    s.press(150.0, 100.0);
    s.press(f32::NAN, 0.0);
    assert!(!s.cancel());
    s.press(150.0, 100.0);
    assert_eq!(s.release(f32::NAN, 1.0), SheetOutcome::Consumed);
}

#[test]
fn a_sheet_that_is_not_placed_or_placed_in_nonsense_takes_every_press_and_none_is_inside() {
    let mut focus = Focus::new();
    let mut s = Sheet::open(&mut focus, SCOPE, None);
    assert_eq!(s.press(1.0, 1.0), SheetOutcome::Consumed);
    let nan = f32::NAN;
    for area in [
        Rect::new(nan, 0.0, 100.0, 100.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 100.0),
    ] {
        s.place(area, 50.0, 50.0);
        assert_eq!((s.area(), s.card()), (Rect::default(), Rect::default()));
        assert_eq!(s.press(0.0, 0.0), SheetOutcome::Consumed);
    }
    for (cw, ch) in [(nan, nan), (f32::INFINITY, -4.0), (0.0, 0.0), (-1.0, 1e30)] {
        s.place(Rect::new(0.0, 0.0, 300.0, 200.0), cw, ch);
        let c = s.card();
        assert!(
            c.x.is_finite() && c.w.is_finite() && c.h.is_finite(),
            "{c:?}"
        );
    }
    assert_eq!(
        sheet_card(Rect::new(0.0, 0.0, nan, 5.0), 10.0, 10.0),
        Rect::default()
    );
}

#[test]
fn sheet_card_in_an_area_at_the_origin_is_dialog_card_and_elsewhere_it_is_moved() {
    for (w, h, cw, ch) in [
        (400.0, 300.0, 320.0, 200.0),
        (180.0, 150.0, 560.0, 500.0),
        (500.0, 90.0, 300.0, 300.0),
    ] {
        let at_origin = sheet_card(Rect::new(0.0, 0.0, w, h), cw, ch);
        assert_eq!(at_origin, dialog_card(cw, ch, w, h));
        let moved = sheet_card(Rect::new(30.0, 12.0, w, h), cw, ch);
        assert_eq!(
            moved,
            Rect::new(
                at_origin.x + 30.0,
                at_origin.y + 12.0,
                at_origin.w,
                at_origin.h
            )
        );
    }
}

// ---- the focus -------------------------------------------------------------------------------

const OPENER: u32 = 1;
const OTHER: u32 = 2;
const SCOPE: u32 = 10;
const FIRST: u32 = 11;
const SECOND: u32 = 12;
const THIRD: u32 = 13;
const INNER: u32 = 20;
const INNER_ITEM: u32 = 21;

fn frame(focus: &mut Focus<u32>, open: bool, opener: bool) {
    focus.begin_frame();
    if opener {
        focus.add(OPENER);
    }
    focus.add(OTHER);
    if open {
        for id in [FIRST, SECOND, THIRD] {
            focus.add_in(SCOPE, id);
        }
    }
    focus.end_frame();
}

fn opened() -> (Focus<u32>, Sheet<u32>) {
    let mut focus = Focus::new();
    frame(&mut focus, false, true);
    assert!(focus.focus(OPENER));
    let sheet = Sheet::open(&mut focus, SCOPE, None);
    frame(&mut focus, true, true);
    (focus, sheet)
}

#[test]
fn tab_cycles_only_inside_an_open_sheet() {
    let (mut focus, _sheet) = opened();
    assert_eq!(focus.focused(), Some(FIRST));
    let mut seen = Vec::new();
    for shift in [false, false, false, false, true, true, true] {
        assert!(focus.tab(shift));
        seen.push(focus.focused().unwrap());
    }
    assert_eq!(seen, [SECOND, THIRD, FIRST, SECOND, FIRST, THIRD, SECOND]);
}

#[test]
fn the_named_first_widget_takes_the_focus() {
    let mut focus = Focus::new();
    frame(&mut focus, false, true);
    focus.focus(OPENER);
    let _s = Sheet::open(&mut focus, SCOPE, Some(THIRD));
    frame(&mut focus, true, true);
    assert_eq!(focus.focused(), Some(THIRD));
}

#[test]
fn closing_returns_the_focus_to_the_opener() {
    let (mut focus, mut sheet) = opened();
    focus.tab(false);
    assert_eq!(sheet.scope(), SCOPE);
    assert!(sheet.close(&mut focus));
    assert_eq!(focus.scope(), None);
    assert_eq!(focus.focused(), Some(OPENER));
    frame(&mut focus, false, true);
    assert_eq!(focus.focused(), Some(OPENER));
    assert!(!sheet.close(&mut focus), "closed already");
}

#[test]
fn with_the_opener_gone_the_focus_goes_where_pop_scope_sends_it() {
    let (mut focus, mut sheet) = opened();
    // The opener is not declared once the sheet has closed; so the focus is not on it.
    assert!(sheet.close(&mut focus));
    frame(&mut focus, false, false);
    assert_ne!(focus.focused(), Some(OPENER));
    assert_eq!(focus.scope(), None);
    assert!(focus.focused().is_none() || focus.focused() == Some(OTHER));
}

#[test]
fn close_does_nothing_while_an_inner_scope_is_open() {
    let (mut focus, mut sheet) = opened();
    crate::flyout::open_scope(&mut focus, INNER, None);
    focus.begin_frame();
    focus.add(OPENER);
    focus.add(OTHER);
    for id in [FIRST, SECOND, THIRD] {
        focus.add_in(SCOPE, id);
    }
    focus.add_in(INNER, INNER_ITEM);
    focus.end_frame();
    assert_eq!(focus.scope(), Some(INNER));
    assert!(!sheet.close(&mut focus));
    assert_eq!(focus.scope(), Some(INNER));
    assert!(crate::flyout::close_scope(&mut focus, INNER));
    assert!(sheet.close(&mut focus));
    assert_eq!(focus.focused(), Some(OPENER));
}

#[test]
fn two_sheets_with_one_scope_id_are_one_scope() {
    let mut focus = Focus::new();
    frame(&mut focus, false, true);
    focus.focus(OPENER);
    let mut a = Sheet::open(&mut focus, SCOPE, None);
    let mut b = Sheet::open(&mut focus, SCOPE, None);
    frame(&mut focus, true, true);
    // Each opened a scope with the same id, and each close pops the innermost one.
    assert!(b.close(&mut focus));
    assert!(a.close(&mut focus));
    assert_eq!(focus.scope(), None);
}

// ---- the scrim ---------------------------------------------------------------------------------

#[test]
fn the_scrim_is_the_page_colour_at_80_percent_light_and_85_dark() {
    assert_eq!((SCRIM_LIGHT, SCRIM_DARK), (0.80, 0.85));
    for (pal, name) in PALETTES {
        let a = if pal.dark { 0.85 } else { 0.80 };
        assert_eq!(scrim_alpha(pal), a, "{name}");
        for scale in [1.0, 1.5] {
            let b = draw(scale, |p| draw_scrim(p, pal, AREA, 0.0, 1.0));
            let (x, y) = ((AREA.cx() * scale) as u32, (AREA.cy() * scale) as u32);
            assert!(
                near(px(&b, x, y), mix(UNDER, pal.page, a)),
                "{name} at {scale}"
            );
        }
    }
}

#[test]
fn the_scrim_leaves_everything_outside_its_area_unchanged() {
    for (pal, name) in PALETTES {
        for scale in [1.0, 1.5] {
            let b = draw(scale, |p| draw_scrim(p, pal, AREA, 12.0, 1.0));
            let plain = draw(scale, |_| {});
            for y in 0..b.height {
                for x in 0..b.width {
                    let (lx, ly) = (x as f32 / scale, y as f32 / scale);
                    if !AREA.inset(-1.0).contains(lx, ly) {
                        assert_eq!(px(&b, x, y), px(&plain, x, y), "{name} {x},{y}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_rounded_scrim_leaves_the_corner_outside_its_round_and_dims_inside_it() {
    for (pal, name) in PALETTES {
        for scale in [1.0, 1.5] {
            let b = draw(scale, |p| draw_scrim(p, pal, AREA, 16.0, 1.0));
            let at = |lx: f32, ly: f32| px(&b, (lx * scale) as u32, (ly * scale) as u32);
            assert_eq!(
                at(AREA.x + 0.5, AREA.y + 0.5),
                UNDER,
                "{name}: the very corner"
            );
            assert_ne!(
                at(AREA.x + 8.0, AREA.y + 8.0),
                UNDER,
                "{name}: inside the round"
            );
            assert_ne!(
                at(AREA.x + 40.0, AREA.y + 0.5),
                UNDER,
                "{name}: along the top edge"
            );
            // A square one dims its corner.
            let sq = draw(scale, |p| draw_scrim(p, pal, AREA, 0.0, 1.0));
            assert_ne!(
                px(
                    &sq,
                    (AREA.x * scale) as u32 + 1,
                    (AREA.y * scale) as u32 + 1
                ),
                UNDER
            );
        }
    }
}

#[test]
fn an_area_past_the_window_is_cut_square_there() {
    for scale in [1.0, 1.5] {
        // Like Purge's content card: 12 px past the window at the right and the bottom.
        let area = Rect::new(20.0, 10.0, 192.0, 142.0);
        let b = draw(scale, |p| draw_scrim(p, &LIGHT, area, 12.0, 1.0));
        let (x, y) = (b.width - 1, b.height - 1);
        assert!(near(px(&b, x, y), mix(UNDER, LIGHT.page, 0.8)), "{scale}");
        assert_eq!(px(&b, (20.0 * scale) as u32, (10.0 * scale) as u32), UNDER);
    }
}

#[test]
fn draw_scrim_at_presence_one_is_draw_scrim_with_pixel_for_pixel() {
    for (pal, name) in PALETTES {
        for scale in [1.0, 1.5] {
            let with = draw(scale, |p| {
                draw_scrim_with(p, AREA, 12.0, pal.page, scrim_alpha(pal))
            });
            for t in [1.0, 2.0, f32::NAN, f32::INFINITY] {
                let b = draw(scale, |p| draw_scrim(p, pal, AREA, 12.0, t));
                assert_eq!(b.pixels, with.pixels, "{name} t {t}");
            }
        }
    }
}

#[test]
fn at_presence_zero_it_draws_nothing_and_the_dimming_grows_with_presence() {
    for (pal, name) in PALETTES {
        let plain = draw(1.0, |_| {});
        for t in [0.0, -1.0, f32::NEG_INFINITY] {
            assert_eq!(
                draw(1.0, |p| draw_scrim(p, pal, AREA, 12.0, t)).pixels,
                plain.pixels,
                "{name}"
            );
        }
        let (cx, cy) = (AREA.cx() as u32, AREA.cy() as u32);
        let dist = |t: f32| {
            let b = draw(1.0, |p| draw_scrim(p, pal, AREA, 12.0, t));
            let c = px(&b, cx, cy);
            c.iter()
                .zip(UNDER)
                .map(|(a, b)| a.abs_diff(b) as i32)
                .sum::<i32>()
        };
        let (a, b, c) = (dist(0.25), dist(0.5), dist(1.0));
        assert!(0 < a && a < b && b < c, "{name}: {a} {b} {c}");
        // At mid presence the pixel is the page colour at half the alpha.
        let half = px(&draw(1.0, |p| draw_scrim(p, pal, AREA, 0.0, 0.5)), cx, cy);
        assert!(
            near(half, mix(UNDER, pal.page, scrim_alpha(pal) * 0.5)),
            "{name}"
        );
    }
}

#[test]
fn a_scrim_given_nonsense_draws_nothing_or_what_it_can() {
    let plain = draw(1.0, |_| {});
    let nan = f32::NAN;
    let page = LIGHT.page;
    let empties = [
        Rect::new(nan, 0.0, 10.0, 10.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 10.0),
        Rect::new(0.0, 0.0, 0.0, 10.0),
        Rect::new(0.0, 0.0, 10.0, -5.0),
        Rect::default(),
    ];
    for r in empties {
        assert_eq!(
            draw(1.0, |p| draw_scrim_with(p, r, 4.0, page, 1.0)).pixels,
            plain.pixels,
            "{r:?}"
        );
        assert_eq!(
            draw(1.0, |p| draw_scrim(p, &LIGHT, r, 4.0, 1.0)).pixels,
            plain.pixels,
            "{r:?}"
        );
    }
    assert_eq!(
        draw(1.0, |p| draw_scrim_with(p, AREA, 4.0, page, nan)).pixels,
        plain.pixels
    );
    assert_eq!(
        draw(1.0, |p| draw_scrim_with(p, AREA, 4.0, page, -1.0)).pixels,
        plain.pixels
    );
    // Too much alpha is 1; a bad radius is square.
    let one = draw(1.0, |p| draw_scrim_with(p, AREA, 0.0, page, 1.0));
    assert_eq!(
        draw(1.0, |p| draw_scrim_with(p, AREA, 0.0, page, 7.0)).pixels,
        one.pixels
    );
    for r in [nan, f32::INFINITY, f32::NEG_INFINITY, -3.0] {
        assert_eq!(
            draw(1.0, |p| draw_scrim_with(p, AREA, r, page, 1.0)).pixels,
            one.pixels,
            "{r}"
        );
    }
    // Huge and far areas do not hang or panic.
    for r in [
        Rect::new(-2e9, -2e9, 4e9, 4e9),
        Rect::new(1e30, 0.0, 1e30, 10.0),
    ] {
        draw(1.5, |p| draw_scrim(p, &DARK, r, 12.0, 0.5));
    }
}

#[test]
fn every_pixel_the_scrim_changes_is_inside_scrim_presence_bounds() {
    let areas = [
        AREA,
        Rect::new(20.3, 10.7, 100.6, 80.2),
        Rect::new(0.0, 0.0, 200.0, 140.0),
    ];
    for (pal, name) in PALETTES {
        for scale in [1.0, 1.5] {
            for area in areas {
                for t in [0.3, 1.0] {
                    let b = draw(scale, |p| draw_scrim(p, pal, area, 12.0, t));
                    let plain = draw(scale, |_| {});
                    let bounds = scrim_presence_bounds(area);
                    for y in 0..b.height {
                        for x in 0..b.width {
                            if px(&b, x, y) != px(&plain, x, y) {
                                let (lx, ly) = ((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
                                assert!(bounds.contains(lx, ly), "{name} {scale} {area:?} {x},{y}");
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(
        scrim_presence_bounds(AREA),
        Rect::new(18.0, 8.0, 164.0, 124.0)
    );
}

#[test]
fn the_scrim_fades_in_on_the_animator() {
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    // The steps below are longer than the stall guard allows.
    anim.set_max_step(std::time::Duration::from_secs(1));
    let key = Id::new("sheet");
    let mut ts = Vec::new();
    for ms in [0, 20, 40, 400, 400] {
        clock.advance_ms(ms);
        anim.begin_frame(clock.now());
        let t = anim.value_from(key, 0.0_f32, 1.0, document::DIALOG.enter);
        anim.end_frame();
        ts.push(t);
        // The scrim drawn at that t is the scrim at that t, not at some other (the painter
        // rounds the blend a little more than a plain mix does, hence 3).
        let b = draw(1.0, |p| draw_scrim(p, &LIGHT, AREA, 0.0, t));
        let want = mix(UNDER, LIGHT.page, 0.8 * t.clamp(0.0, 1.0));
        assert!(
            px(&b, AREA.cx() as u32, AREA.cy() as u32)
                .iter()
                .zip(want)
                .all(|(a, b)| a.abs_diff(b) <= 3),
            "t {t}: {:?} want {want:?}",
            px(&b, AREA.cx() as u32, AREA.cy() as u32)
        );
    }
    assert_eq!(ts[0], 0.0);
    assert!(ts[1] > 0.0 && ts[1] < 1.0, "{ts:?}");
    assert!(ts[2] > ts[1] && ts[2] < 1.0, "{ts:?}");
    assert_eq!(ts[4], 1.0);
}

// ---- a sheet whose body scrolls ------------------------------------------------------------------

#[test]
fn a_scrolled_body_leaves_the_footer_pixel_for_pixel() {
    for (pal, name) in PALETTES {
        for scale in [1.0, 1.5] {
            let card = Rect::new(10.0, 5.0, 180.0, 130.0);
            let mut out = Vec::new();
            for offset in [0.0, 30.0] {
                out.push(draw(scale, |p| {
                    let footer = draw_dialog_card_footer(p, pal, card, 8.0, Some(1.0), 40.0);
                    let body = Rect::new(
                        card.x + 1.0,
                        card.y + 1.0,
                        card.w - 2.0,
                        footer.y - card.y - 1.0,
                    );
                    let mut scroll = ScrollArea::default();
                    scroll.set_view((body.w as f64, body.h as f64));
                    scroll.set_content((body.w as f64, 400.0));
                    scroll.set_offset((0.0, offset));
                    let scrolled = scroll.scrolled(p, body);
                    for row in 0..20 {
                        let c = if row % 2 == 0 {
                            [220, 30, 30]
                        } else {
                            [30, 200, 30]
                        };
                        p.fill(Rect::new(0.0, row as f32 * 20.0, body.w, 20.0), c);
                    }
                    scrolled.restore(p);
                }));
            }
            let footer_y = ((card.bottom() - 1.0 - 40.0) * scale).ceil() as u32;
            let mut body_differs = false;
            for y in 0..out[0].height {
                for x in 0..out[0].width {
                    let same = px(&out[0], x, y) == px(&out[1], x, y);
                    if y >= footer_y {
                        assert!(same, "{name} {scale}: footer pixel {x},{y}");
                    } else if !same {
                        body_differs = true;
                    }
                }
            }
            assert!(body_differs, "{name} {scale}: the body scrolled");
        }
    }
}

#[test]
fn a_scrim_and_a_popping_card_draw_together_without_the_scrim_reaching_the_card_at_rest() {
    // Composed: scrim, then the card through pop. At rest the card's centre is the card's own.
    let card = sheet_card(AREA, 120.0, 80.0);
    let only_card = draw(1.0, |p| {
        pop(p, dialog_bounds(card), 1.0, (0.0, DIALOG_RISE), |p| {
            draw_dialog_card_footer(p, &LIGHT, card, 8.0, Some(1.0), 30.0);
        });
    });
    let both = draw(1.0, |p| {
        draw_scrim(p, &LIGHT, AREA, 12.0, 1.0);
        pop(p, dialog_bounds(card), 1.0, (0.0, DIALOG_RISE), |p| {
            draw_dialog_card_footer(p, &LIGHT, card, 8.0, Some(1.0), 30.0);
        });
    });
    let (x, y) = (card.cx() as u32, card.y as u32 + 10);
    assert_eq!(px(&both, x, y), px(&only_card, x, y));
}

// ---- the sheet to look at --------------------------------------------------------------------------

#[test]
#[ignore = "writes pictures to look at"]
fn tk14_sheet_specimen() {
    let out = std::path::Path::new("C:/Users/kaank/Desktop/toolkit-specimens-2026-12-03/tk14");
    std::fs::create_dir_all(out).unwrap();
    for (pal, name) in PALETTES {
        for (scale, pct) in [(1.0_f32, 100), (1.5, 150)] {
            // The window is 520 x 360. The content card runs 12 px past it and is round at its
            // top left only; a 48 px rail is not dimmed.
            let (w, h) = (520.0, 360.0);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            bmp.clear(pal.pane);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            let content = Rect::new(48.0, 0.0, w - 48.0 + 12.0, h + 12.0);
            p.rbox(content, 12.0, pal.page);
            for i in 0..8 {
                p.rbox(
                    Rect::new(70.0, 24.0 + i as f32 * 40.0, 280.0, 28.0),
                    4.0,
                    pal.hover,
                );
                p.rbox(
                    Rect::new(70.0, 24.0 + i as f32 * 40.0, 4.0, 28.0),
                    2.0,
                    pal.accent,
                );
            }
            // Three presences side by side would not fit; show the sheet at rest.
            let card = sheet_card(content, 300.0, 200.0);
            draw_scrim(&mut p, pal, content, 12.0, 1.0);
            pop(&mut p, dialog_bounds(card), 1.0, (0.0, DIALOG_RISE), |p| {
                let footer = draw_dialog_card_footer(p, pal, card, 8.0, Some(1.0), 56.0);
                p.rbox(
                    Rect::new(card.x + 20.0, card.y + 20.0, 160.0, 12.0),
                    3.0,
                    pal.text,
                );
                for r in 0..3 {
                    p.rbox(
                        Rect::new(card.x + 20.0, card.y + 44.0 + r as f32 * 22.0, 240.0, 12.0),
                        3.0,
                        pal.muted,
                    );
                }
                p.rbox(
                    Rect::new(footer.right() - 100.0, footer.y + 12.0, 80.0, 32.0),
                    6.0,
                    pal.accent,
                );
            });
            // A strip along the bottom at presence 0.4, drawn over its own band, for the fade.
            let band = Rect::new(0.0, h - 36.0, 48.0, 36.0);
            p.rbox(band, 0.0, pal.accent);
            draw_scrim(&mut p, pal, band, 0.0, 0.4);
            bmp.write_png(&out.join(format!("sheet-{name}-{pct}.png")))
                .unwrap();
        }
    }
}

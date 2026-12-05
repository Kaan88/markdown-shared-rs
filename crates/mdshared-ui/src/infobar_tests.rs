use super::*;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const ALL: [Severity; 4] = [
    Severity::Info,
    Severity::Success,
    Severity::Warning,
    Severity::Error,
];

fn sample() -> InfoBar {
    InfoBar::new(
        Severity::Info,
        "Update available",
        "A new version is ready. It can install when the application closes.",
    )
}

/// A painter over a small scratch bitmap, for the measuring the model does.
fn scratch() -> (Bitmap, Gfx) {
    (Bitmap::new(8, 8), Gfx::new())
}

fn at(bmp: &Bitmap, x: f32, y: f32) -> Rgb {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

fn count_in(bmp: &Bitmap, r: Rect, c: Rgb, tol: i32) -> usize {
    let (x0, x1) = (r.x.max(0.0) as usize, r.right().max(0.0) as usize);
    let (y0, y1) = (r.y.max(0.0) as usize, r.bottom().max(0.0) as usize);
    let mut n = 0;
    for y in y0..y1.min(bmp.height as usize) {
        for x in x0..x1.min(bmp.width as usize) {
            let p = at(bmp, x as f32, y as f32);
            if p.iter()
                .zip(c)
                .all(|(a, b)| (*a as i32 - b as i32).abs() <= tol)
            {
                n += 1;
            }
        }
    }
    n
}

fn shot(pal: &Palette, w: u32, h: u32, draw: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
    let mut bmp = Bitmap::new(w, h);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, w as f32, h as f32), pal.page);
        draw(&mut p);
    }
    bmp
}

#[test]
fn a_long_message_makes_the_bar_taller_and_a_narrow_one_taller_still() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let short = InfoBar::new(Severity::Info, "Title", "One line.");
    let long = InfoBar::new(
        Severity::Info,
        "Title",
        "This message is long enough that it needs more than one line in the same column, \
         and another line after that, so the bar has to grow to hold it.",
    );
    let (short_h, long_h) = (short.height(&mut p, 420.0), long.height(&mut p, 420.0));
    assert!(long_h > short_h, "{long_h} is not taller than {short_h}");
    assert!(
        long.height(&mut p, 180.0) > long_h,
        "a narrower column should wrap the same message into more lines"
    );
    // Both heights include the padding at each side exactly once.
    assert!(short_h >= 2.0 * PAD);
}

#[test]
fn disabling_the_right_action_preserves_layout_and_leaves_only_the_left_action_interactive() {
    let mut bar = sample().action(1, "Retry").action(2, "Details");
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let rect = Rect::new(0.0, 0.0, 400.0, bar.height(&mut p, 400.0));
    let before = bar.parts(&mut p, rect);
    let layout = bar.layout(&mut p, rect);
    let (next, next_button) = before.actions[0];
    let (id, button) = before.actions[1];
    assert!(bar.action_enabled(id));
    bar.set_action_enabled(id, false);

    assert_eq!(bar.height(&mut p, 400.0), rect.h);
    assert_eq!(bar.layout(&mut p, rect).actions, layout.actions);
    assert_eq!(bar.parts(&mut p, rect).close, before.close);
    assert_eq!(bar.hit(&mut p, rect, button.cx(), button.cy()), None);
    assert!(
        !bar.action_enabled(id),
        "a saved keyboard target is disabled"
    );
    assert!(!bar.action_enabled(12345));
    assert_eq!(bar.parts(&mut p, rect).actions, vec![(next, next_button)]);
    assert_eq!(
        bar.hit(&mut p, rect, next_button.cx(), next_button.cy()),
        Some(Hit::Action(next))
    );

    bar.set_action_enabled(id, true);
    assert!(bar.action_enabled(id));
    assert_eq!(bar.parts(&mut p, rect), before);
    assert_eq!(
        bar.hit(&mut p, rect, button.cx(), button.cy()),
        Some(Hit::Action(id))
    );
}

#[test]
fn a_disabled_inline_action_keeps_its_button_rectangle() {
    let mut bar = InfoBar::new(Severity::Info, "Title", "")
        .action(1, "Retry")
        .action(2, "Details")
        .inline_actions(true);
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let rect = Rect::new(10.0, 20.0, 460.0, bar.height(&mut p, 460.0));
    assert!(bar.actions_inline(&mut p, rect));
    let button = bar.parts(&mut p, rect).actions[1].1;
    assert_eq!(bar.action_rect(&mut p, rect, 2), Some(button));

    bar.set_action_enabled(2, false);
    assert_eq!(bar.action_rect(&mut p, rect, 2), Some(button));
    assert_eq!(bar.hit(&mut p, rect, button.cx(), button.cy()), None);
    assert_eq!(bar.action_rect(&mut p, rect, 99), None);
    assert_eq!(bar.action_rect(&mut p, rect, OVERFLOW_ID), None);
}

#[test]
fn an_overflowed_bar_reports_disabled_visible_buttons_but_has_no_rect_for_hidden_actions() {
    let mut bar = overflowing();
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let rect = Rect::new(10.0, 20.0, 460.0, bar.height(&mut p, 460.0));
    let parts = bar.parts(&mut p, rect);
    let button = parts.actions[1].1;
    let dots = parts.actions[2].1;
    assert_eq!(bar.action_rect(&mut p, rect, 2), Some(button));
    assert_eq!(bar.action_rect(&mut p, rect, 3), None);
    assert!(bar.action_enabled(OVERFLOW_ID));
    assert_eq!(bar.action_rect(&mut p, rect, OVERFLOW_ID), Some(dots));

    bar.set_action_enabled(2, false);
    bar.set_action_enabled(3, false);
    bar.set_action_enabled(4, false);
    assert_eq!(bar.action_rect(&mut p, rect, 2), Some(button));
    assert_eq!(bar.hit(&mut p, rect, button.cx(), button.cy()), None);
    assert_eq!(bar.action_rect(&mut p, rect, 3), None);
    assert!(!bar.action_enabled(OVERFLOW_ID));
    assert_eq!(bar.action_rect(&mut p, rect, OVERFLOW_ID), Some(dots));
    assert_eq!(bar.hit(&mut p, rect, dots.cx(), dots.cy()), None);
}

#[test]
fn the_overflow_id_names_the_dots_button_when_present_and_an_app_action_otherwise() {
    let bar = sample().action(OVERFLOW_ID, "Retry").action(2, "Details");
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let rect = Rect::new(10.0, 20.0, 460.0, bar.height(&mut p, 460.0));
    let retry = bar.parts(&mut p, rect).actions[0].1;
    assert_eq!(bar.action_rect(&mut p, rect, OVERFLOW_ID), Some(retry));

    let mut bar = bar.overflow_after(1);
    let dots = bar.parts(&mut p, rect).actions[1].1;
    assert_eq!(bar.action_rect(&mut p, rect, OVERFLOW_ID), Some(dots));
    bar.set_action_enabled(2, false);
    assert!(!bar.action_enabled(OVERFLOW_ID));
    assert_eq!(bar.action_rect(&mut p, rect, OVERFLOW_ID), Some(dots));
}

#[test]
fn at_one_and_a_half_scale_an_action_rectangle_matches_parts_and_hits_at_its_centre() {
    let bar = sample().action(7, "Retry");
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.5);
    let rect = Rect::new(10.25, 20.5, 460.0, bar.height(&mut p, 460.0));
    let button = bar.action_rect(&mut p, rect, 7).unwrap();

    assert_eq!(bar.parts(&mut p, rect).actions, vec![(7, button)]);
    assert_eq!(
        bar.hit(&mut p, rect, button.cx(), button.cy()),
        Some(Hit::Action(7))
    );
}

#[test]
fn at_one_and_a_half_scale_a_disabled_buttons_frame_is_painted_in_its_returned_rectangle() {
    let mut bar = sample().action(7, "Retry");
    let mut bmp = Bitmap::new(750, 300);
    let mut gfx = Gfx::new();
    let button;
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.5);
        let rect = Rect::new(10.0, 20.0, 460.0, bar.height(&mut p, 460.0));
        let enabled = bar.parts(&mut p, rect).actions[0].1;
        bar.set_action_enabled(7, false);
        button = bar.action_rect(&mut p, rect, 7).unwrap();
        assert_eq!(button, enabled);
        assert!(bar.parts(&mut p, rect).actions.is_empty());
        assert_eq!(bar.hit(&mut p, rect, button.cx(), button.cy()), None);
        draw_infobar(&mut p, &LIGHT, rect, &bar, None);
    }
    // At the top centre the snapped, square section of the frame is the palette line.
    let x = (button.cx() * 1.5).round();
    let y = (button.y * 1.5).round();
    assert_eq!(at(&bmp, x, y), LIGHT.line);
    assert_eq!(at(&bmp, x, y + 3.0), LIGHT.field);
}

#[test]
fn an_id_shared_by_a_visible_and_a_hidden_action_returns_the_visible_button() {
    let bar = sample()
        .action_with(7, "Visible", ActionKind::Secondary)
        .action_with(7, "Hidden", ActionKind::Secondary)
        .overflow_after(1);
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let rect = Rect::new(10.0, 20.0, 460.0, bar.height(&mut p, 460.0));
    assert_eq!(bar.overflowed()[0].id, 7);
    let visible = bar.parts(&mut p, rect).actions[0];
    assert_eq!(visible.0, 7);
    assert_eq!(bar.action_rect(&mut p, rect, 7), Some(visible.1));
}

#[test]
fn a_short_bar_reports_the_unclipped_button_rectangle_but_draws_within_the_bar() {
    let bar = sample().action(7, "Retry");
    let rect = Rect::new(10.0, 20.0, 300.0, 15.0);
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let button = bar.action_rect(&mut p, rect, 7).unwrap();
    assert_eq!(bar.parts(&mut p, rect).actions[0].1, button);
    assert!(button.bottom() > rect.bottom());
    let bmp = shot(&LIGHT, 400, 200, |p| {
        draw_infobar(p, &LIGHT, rect, &bar, None)
    });
    assert_eq!(
        count_in(
            &bmp,
            Rect::new(0.0, rect.bottom(), 400.0, 165.0),
            LIGHT.page,
            0
        ),
        400 * 165
    );
}

#[test]
fn shared_action_ids_return_the_first_button_even_when_it_is_disabled() {
    let mut bar = sample().action(7, "Retry").action(7, "Details");
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let rect = Rect::new(10.0, 20.0, 460.0, bar.height(&mut p, 460.0));
    let parts = bar.parts(&mut p, rect);
    let [(7, first), (7, second)] = parts.actions.as_slice() else {
        panic!("expected two buttons sharing id 7");
    };
    assert!(first.right() < second.x);
    assert_eq!(bar.action_rect(&mut p, rect, 7), Some(*first));

    bar.set_action_enabled(7, false);
    assert!(bar.parts(&mut p, rect).actions.is_empty());
    assert_eq!(bar.action_rect(&mut p, rect, 7), Some(*first));
}

#[test]
fn a_disabled_action_draws_the_disabled_frame_with_the_bar_font_even_with_stale_input() {
    let rect = Rect::new(10.0, 10.0, 400.0, 130.0);
    for pal in [&LIGHT, &DARK] {
        for kind in [
            ActionKind::Accent,
            ActionKind::Secondary,
            ActionKind::Subtle,
        ] {
            let bare = InfoBar::new(Severity::Info, "Purge", "Working");
            let original = bare.clone().action_with(7, "Retry", kind);
            let mut bar = original.clone();
            bar.set_action_enabled(7, false);
            let active = Look {
                hover: Some(Hit::Action(7)),
                pressed: Some(Hit::Action(7)),
                focused: Some(Hit::Action(7)),
                ..Look::default()
            };
            let expected = shot(pal, 430, 150, |p| {
                let button = original.parts(p, rect).actions[0].1;
                draw_infobar(p, pal, rect, &bare, None);
                p.frame(button, button::RADIUS, pal.field, pal.line);
                p.text_center(Face::Ui, 12.5, button, "Retry", pal.faint);
            });
            let actual = shot(pal, 430, 150, |p| {
                draw_infobar_with(p, pal, rect, &bar, active)
            });
            assert_eq!(actual.pixels, expected.pixels);

            bar.set_action_enabled(7, true);
            let restored = shot(pal, 430, 150, |p| {
                draw_infobar_with(p, pal, rect, &bar, active)
            });
            let default = shot(pal, 430, 150, |p| {
                draw_infobar_with(p, pal, rect, &original, active)
            });
            assert_eq!(restored.pixels, default.pixels);
            assert_ne!(actual.pixels, default.pixels);
        }
    }
}

#[test]
fn a_long_disabled_label_has_room_for_the_face_the_button_draws() {
    let label = "W".repeat(64);
    let bar = sample().action(1, &label);
    let rect = Rect::new(0.0, 0.0, 1400.0, 140.0);
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let enabled = bar.layout(&mut p, rect).actions[0].1;
    let mut bar = bar;
    bar.set_action_enabled(1, false);
    let disabled = bar.layout(&mut p, rect).actions[0].1;
    let label_width = p.measure(Face::Ui, 12.5, &label);
    assert!(disabled.w > label_width);
    assert_eq!(disabled, enabled);
}

#[test]
fn disabling_an_action_keeps_a_title_that_just_fits_on_the_inline_row() {
    let mut bar = InfoBar::new(Severity::Info, "W".repeat(28), "")
        .action(1, "Retry")
        .action(2, "Details")
        .inline_actions(true);
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let title_width = p.measure(Face::Semibold, TITLE_TEXT, bar.title());
    assert!(title_width >= MIN_INLINE_TEXT);
    let width = title_width.ceil()
        + PAD * 2.0
        + ICON
        + GAP * 3.0
        + CLOSE_SIZE
        + 4.0
        + bar_button_w(&mut p, "Retry")
        + bar_button_w(&mut p, "Details");
    let height = bar.height(&mut p, width);
    let rect = Rect::new(0.0, 0.0, width, height);
    let before = bar.layout(&mut p, rect);
    assert!(before.inline);
    assert!(!bar.actions_inline(&mut p, Rect::new(0.0, 0.0, width - 1.0, height)));

    bar.set_action_enabled(2, false);
    let after = bar.layout(&mut p, rect);
    assert!(after.inline);
    assert_eq!(after.title, before.title);
    assert_eq!(after.actions, before.actions);
    assert_eq!(bar.height(&mut p, width), height);
}

#[test]
fn both_action_builders_enable_a_new_action_even_if_its_id_was_disabled() {
    let mut bar = sample().action(1, "Retry");
    bar.set_action_enabled(1, false);
    bar.set_action_enabled(2, false);
    let other = bar.clone().action(2, "Details");
    assert!(other.action_enabled(2));
    assert!(!other.action_enabled(1));
    let plain = bar.clone().action(1, "Retry now");
    let kinded = bar.action_with(1, "Retry now", ActionKind::Secondary);
    for mut added in [plain, kinded] {
        assert_eq!(added.actions().len(), 2);
        assert!(added.action_enabled(1));
        added.set_action_enabled(1, false);
        let full = added.action(1, "Retry later");
        assert_eq!(full.actions().len(), 2);
        assert!(!full.action_enabled(1));
    }
}

#[test]
fn equality_depends_on_which_actions_are_disabled_regardless_of_order() {
    let mut lhs = sample().action(1, "Retry").action(2, "Details");
    let mut rhs = lhs.clone();
    lhs.set_action_enabled(1, false);
    lhs.set_action_enabled(2, false);
    lhs.set_action_enabled(1, false);
    rhs.set_action_enabled(2, false);
    assert_ne!(lhs, rhs);
    rhs.set_action_enabled(1, false);
    assert_eq!(lhs, rhs);
}

#[test]
fn the_overflow_button_is_disabled_while_every_hidden_action_is_disabled() {
    let rect = Rect::new(10.0, 10.0, 460.0, 160.0);
    let original = overflowing();
    let mut bar = original.clone();
    bar.set_action_enabled(3, false);
    bar.set_action_enabled(4, false);
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let (_, dots) = *bar.layout(&mut p, rect).overflow_button().unwrap();
    let mut without_dots = original.clone();
    without_dots.actions.clear();
    without_dots.kinds.clear();
    let look = Look {
        hover: Some(Hit::Action(OVERFLOW_ID)),
        pressed: Some(Hit::Action(OVERFLOW_ID)),
        focused: Some(Hit::Action(OVERFLOW_ID)),
        ..Look::default()
    };
    for pal in [&LIGHT, &DARK] {
        let expected = shot(pal, 480, 180, |p| {
            draw_infobar(p, pal, rect, &without_dots, None);
            button::draw(
                p,
                pal,
                dots,
                "",
                button::Kind::Secondary,
                button::Look {
                    disabled: true,
                    ..button::Look::default()
                },
            );
            p.icon(glyph::MORE, 16.0, dots.cx(), dots.cy(), pal.faint);
        });
        let actual = shot(pal, 480, 180, |p| {
            draw_infobar_with(p, pal, rect, &bar, look)
        });
        assert_eq!(
            pixels_in(&actual, dots, 1.0),
            pixels_in(&expected, dots, 1.0)
        );
        let rest = shot(pal, 480, 180, |p| draw_infobar(p, pal, rect, &bar, None));
        assert_eq!(actual.pixels, rest.pixels);
    }
    assert_eq!(bar.hit(&mut p, rect, dots.cx(), dots.cy()), None);
    assert!(
        bar.parts(&mut p, rect)
            .actions
            .iter()
            .all(|&(id, _)| id != OVERFLOW_ID)
    );
    assert!(bar.overflow_menu(&mut p, rect).is_none());

    bar.set_action_enabled(4, true);
    assert_eq!(
        bar.hit(&mut p, rect, dots.cx(), dots.cy()),
        Some(Hit::Action(OVERFLOW_ID))
    );
    assert_eq!(bar.parts(&mut p, rect), original.parts(&mut p, rect));
    assert!(bar.overflow_menu(&mut p, rect).is_some());
}

#[test]
fn action_enabled_reports_whether_saved_focus_can_open_overflow() {
    let mut bar = overflowing();
    assert!(bar.action_enabled(OVERFLOW_ID));
    bar.set_action_enabled(3, false);
    assert!(bar.action_enabled(OVERFLOW_ID));
    bar.set_action_enabled(4, false);
    assert!(!bar.action_enabled(OVERFLOW_ID));
    bar.set_action_enabled(3, true);
    assert!(bar.action_enabled(OVERFLOW_ID));
    assert!(!bar.overflow_after(4).action_enabled(OVERFLOW_ID));
}

#[test]
fn an_overflow_menu_item_with_the_overflow_id_keeps_its_own_state() {
    let mut bar = sample()
        .action_with(1, "Open", ActionKind::Accent)
        .action_with(OVERFLOW_ID, "Retry", ActionKind::Secondary)
        .action_with(3, "Details", ActionKind::Secondary);
    assert!(bar.action_enabled(OVERFLOW_ID));
    bar.set_action_enabled(OVERFLOW_ID, false);
    assert!(!bar.action_enabled(OVERFLOW_ID));

    let bar = bar.overflow_after(1);
    assert!(bar.action_enabled(OVERFLOW_ID));
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let rect = Rect::new(0.0, 0.0, 460.0, 160.0);
    let menu = bar.overflow_menu(&mut p, rect).unwrap();
    assert_eq!(menu.items[0].id, OVERFLOW_ID);
    assert!(!menu.items[0].enabled);
    assert!(menu.items[1].enabled);
}

#[test]
fn a_disabled_overflow_action_cannot_be_highlighted_or_chosen() {
    let mut bar = overflowing();
    let id = bar.overflowed()[0].id;
    bar.set_action_enabled(id, false);
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let mut menu = bar
        .overflow_menu(&mut p, Rect::new(0.0, 0.0, 460.0, 160.0))
        .unwrap();
    menu.place_in(&mut p, Rect::new(0.0, 0.0, 460.0, 400.0));
    let row = menu.row_rect(0);
    assert!(!menu.highlight(0));
    assert_eq!(menu.chosen(), None);
    assert_eq!(
        menu.click(row.cx(), row.cy()),
        crate::submenu::Outcome::Nothing
    );
    menu.step(true);
    assert_eq!(menu.chosen(), Some(bar.overflowed()[1].id));
}

#[test]
fn hit_finds_both_actions_the_close_button_and_nothing_else() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let bar = sample().action(7, "Install").action(9, "Details");
    let rect = Rect::new(0.0, 0.0, 460.0, bar.height(&mut p, 460.0));
    let l = bar.layout(&mut p, rect);
    assert_eq!(l.actions.len(), 2);
    for &(id, r) in &l.actions {
        assert_eq!(
            bar.hit(&mut p, rect, r.cx(), r.cy()),
            Some(Hit::Action(id)),
            "the centre of action {id}"
        );
    }
    let close = l.close.expect("a closable bar has a close button");
    assert_eq!(
        bar.hit(&mut p, rect, close.cx(), close.cy()),
        Some(Hit::Close)
    );
    // A point on the message, and one outside the bar, belong to nothing.
    assert_eq!(
        bar.hit(&mut p, rect, l.message.x + 1.0, l.message.y + 1.0),
        None
    );
    assert_eq!(bar.hit(&mut p, rect, -20.0, -20.0), None);
    assert_eq!(bar.hit(&mut p, rect, rect.right() + 20.0, rect.cy()), None);
    assert_eq!(bar.hit(&mut p, rect, rect.cx(), rect.bottom() + 5.0), None);
}

#[test]
fn a_bar_that_cannot_be_closed_has_no_close_button_or_hit() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let bar = sample().closable(false);
    let rect = Rect::new(0.0, 0.0, 460.0, bar.height(&mut p, 460.0));
    let l = bar.layout(&mut p, rect);
    assert!(l.close.is_none());
    let corner = (
        rect.right() - PAD - CLOSE_SIZE / 2.0,
        rect.y + PAD + CLOSE_SIZE / 2.0,
    );
    assert_eq!(bar.hit(&mut p, rect, corner.0, corner.1), None);
    assert!(!bar.is_closable());
}

#[test]
fn a_third_action_is_not_taken() {
    let bar = sample()
        .action(1, "One")
        .action(2, "Two")
        .action(3, "Three");
    assert_eq!(bar.actions().len(), MAX_ACTIONS);
    assert_eq!(
        bar.actions().iter().map(|a| a.id).collect::<Vec<_>>(),
        [1, 2]
    );
}

#[test]
fn the_stack_places_bars_inside_the_area_without_overlapping() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let bars = vec![
        InfoBar::new(Severity::Info, "One", "The first bar."),
        InfoBar::new(Severity::Success, "Two", "The second, with an action.").action(4, "Undo"),
        InfoBar::new(Severity::Warning, "Three", "The third."),
        InfoBar::new(Severity::Error, "Four", "The fourth."),
    ];
    let area = Rect::new(40.0, 30.0, 500.0, 600.0);
    let rects = stack_layout(&mut p, area, &bars);
    assert_eq!(rects.len(), bars.len());
    for (bar, r) in bars.iter().zip(&rects) {
        assert_eq!(r.h, bar.height(&mut p, area.w));
        assert_eq!(r.x, area.x);
        assert_eq!(r.w, area.w);
        assert!(r.y >= area.y && r.bottom() <= area.bottom());
    }
    for pair in rects.windows(2) {
        assert!(
            pair[0].bottom() + STACK_GAP <= pair[1].y + 1e-3,
            "{:?} and {:?} are too close",
            pair[0],
            pair[1]
        );
        assert!(pair[0].bottom() <= pair[1].y, "the bars overlap");
    }
}

#[test]
fn a_stack_that_is_too_short_keeps_every_rectangle_inside_it() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let bars = vec![
        InfoBar::new(Severity::Info, "One", "The first bar."),
        InfoBar::new(Severity::Info, "Two", "The second bar."),
        InfoBar::new(Severity::Info, "Three", "The third bar."),
        InfoBar::new(Severity::Info, "Four", "The fourth bar."),
    ];
    let area = Rect::new(10.0, 20.0, 300.0, 90.0);
    let rects = stack_layout(&mut p, area, &bars);
    assert_eq!(rects.len(), bars.len());
    for pair in rects.windows(2) {
        assert!(pair[0].bottom() <= pair[1].y + 1e-3);
    }
    for r in &rects {
        assert!(r.y >= area.y && r.bottom() <= area.bottom() + 1e-3);
    }
    // The last bars have no room at all rather than crossing the bottom.
    assert!(rects.iter().any(|r| r.h == 0.0));
}

#[test]
fn every_severity_draws_its_glyph_in_its_own_colour() {
    for pal in [&LIGHT, &DARK] {
        let mut inks = Vec::new();
        for severity in ALL {
            let ink = severity_colors(severity, pal).ink;
            inks.push(ink);
            let bmp = shot(pal, 420, 120, |p| {
                let bar = InfoBar::new(severity, "Title", "A message about the news.");
                let rect = Rect::new(0.0, 0.0, 420.0, bar.height(p, 420.0));
                draw_infobar(p, pal, rect, &bar, None);
            });
            let glyph = Rect::new(PAD, PAD, ICON, ICON + TITLE_H);
            assert!(
                count_in(&bmp, glyph.inset(-2.0), ink, 8) > 0,
                "{severity:?} put no {ink:?} ink in its glyph"
            );
        }
        for (i, a) in inks.iter().enumerate() {
            for b in &inks[i + 1..] {
                assert_ne!(a, b, "two severities share an ink");
            }
        }
    }
}

/// The device pixels of `r` (logical, at `scale`) as BGRA bytes, row after row.
fn pixels_in(bmp: &Bitmap, r: Rect, scale: f32) -> Vec<u8> {
    let (x0, x1) = ((r.x * scale) as usize, (r.right() * scale) as usize);
    let (y0, y1) = ((r.y * scale) as usize, (r.bottom() * scale) as usize);
    let mut out = Vec::new();
    for y in y0..y1.min(bmp.height as usize) {
        let o = y * bmp.width as usize * 4;
        out.extend_from_slice(&bmp.pixels[o + x0 * 4..o + x1.min(bmp.width as usize) * 4]);
    }
    out
}

/// Every device pixel where `a` and `b` differ.
fn differences(a: &Bitmap, b: &Bitmap) -> Vec<(usize, usize)> {
    let w = a.width as usize;
    a.pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.pixels.as_chunks::<4>().0)
        .enumerate()
        .filter(|(_, (p, q))| p != q)
        .map(|(i, _)| (i % w, i / w))
        .collect()
}

#[test]
fn the_close_cross_is_drawn_only_when_the_bar_is_closable() {
    // The cross is checked against the same card with no text at all, so no antialiased letter
    // can stand in for it or hide it.
    for pal in [&LIGHT, &DARK] {
        let (mut bmp, mut gfx) = scratch();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let rect = Rect::new(0.0, 0.0, 420.0, sample().height(&mut p, 420.0));
        let close = sample().parts(&mut p, rect).close.expect("closable");
        let draw = |bar: InfoBar| {
            shot(pal, 420, 120, move |p| {
                draw_infobar(p, pal, rect, &bar, None)
            })
        };
        let with_text = draw(sample());
        let bare_open = draw(InfoBar::new(Severity::Info, "", ""));
        let bare_shut = draw(InfoBar::new(Severity::Info, "", "").closable(false));
        let fill = severity_colors(Severity::Info, pal).fill;
        let area = close.w as usize * close.h as usize;
        assert_eq!(
            count_in(&bare_shut, close, fill, 0),
            area,
            "a bar that cannot be closed drew something where the cross goes"
        );
        assert!(
            count_in(&bare_open, close, fill, 0) < area,
            "the close cross is missing from the closable bar"
        );
        assert!(
            pixels_in(&with_text, close, 1.0) == pixels_in(&bare_open, close, 1.0),
            "the bar's text reaches into the close button"
        );
    }
}

#[test]
fn the_parts_are_the_rectangles_hit_answers_for() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let bars = [
        sample().action(7, "Install").action(9, "Details"),
        sample().action(3, "Undo").closable(false),
        InfoBar::new(Severity::Error, "", "").action(1, "OK"),
        InfoBar::new(Severity::Warning, "Short", "")
            .action(4, "Retry")
            .action(5, "Cancel"),
    ];
    for bar in &bars {
        // Its own height, and squeezed so small that the controls crowd each other.
        for (w, squeeze) in [(460.0, false), (300.0, false), (60.0, true)] {
            let h = if squeeze { 30.0 } else { bar.height(&mut p, w) };
            let rect = Rect::new(20.0, 10.0, w, h);
            let parts = bar.parts(&mut p, rect);
            assert_eq!(parts.actions.len(), bar.actions().len());
            assert_eq!(parts.close.is_some(), bar.is_closable());
            for (&(id, _), action) in parts.actions.iter().zip(bar.actions()) {
                assert_eq!(id, action.id, "the parts are not in the drawing order");
            }
            if !squeeze {
                for &(id, r) in &parts.actions {
                    assert_eq!(bar.hit(&mut p, rect, r.cx(), r.cy()), Some(Hit::Action(id)));
                }
                if let Some(c) = parts.close {
                    assert_eq!(bar.hit(&mut p, rect, c.cx(), c.cy()), Some(Hit::Close));
                }
            }
            // A second, plain way to answer every point: the close square first, then the
            // first action that holds it, and only inside the bar.
            let mut y = rect.y - 4.0;
            while y < rect.bottom() + 4.0 {
                let mut x = rect.x - 4.0;
                while x < rect.right() + 4.0 {
                    let expected = if !rect.contains(x, y) {
                        None
                    } else if parts.close.is_some_and(|c| c.contains(x, y)) {
                        Some(Hit::Close)
                    } else {
                        parts
                            .actions
                            .iter()
                            .find(|(_, r)| r.contains(x, y))
                            .map(|&(id, _)| Hit::Action(id))
                    };
                    assert_eq!(bar.hit(&mut p, rect, x, y), expected, "at ({x}, {y})");
                    x += 1.5;
                }
                y += 1.5;
            }
        }
    }
}

#[test]
fn an_action_under_a_short_text_stays_below_the_close_button() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    for (title, message) in [("", ""), ("T", ""), ("", "Hi."), ("Title", "Short.")] {
        let bar = InfoBar::new(Severity::Info, title, message).action(1, "OK");
        let rect = Rect::new(0.0, 0.0, 300.0, bar.height(&mut p, 300.0));
        let parts = bar.parts(&mut p, rect);
        let close = parts.close.expect("closable");
        let (_, ok) = parts.actions[0];
        assert!(
            ok.y >= rect.y + PAD + CLOSE_SIZE + GAP,
            "{title:?}/{message:?}: the action's top {} is beside the close button",
            ok.y
        );
        assert!(ok.y >= close.bottom(), "{ok:?} overlaps {close:?}");
        assert!(
            ok.bottom() + PAD <= rect.bottom() + 1e-3,
            "the card is too short for {ok:?}"
        );
    }
    // The point the two once shared is the close button's alone.
    let bar = InfoBar::new(Severity::Info, "", "").action(1, "OK");
    let rect = Rect::new(0.0, 0.0, 300.0, bar.height(&mut p, 300.0));
    assert_eq!(bar.hit(&mut p, rect, 276.0, 28.0), Some(Hit::Close));
    let (_, ok) = bar.parts(&mut p, rect).actions[0];
    assert!(!ok.contains(276.0, 28.0));
}

/// `draw_infobar` as it was before `draw_infobar_with` existed, kept to prove it still draws
/// the same pixels.
fn old_draw_infobar(p: &mut Painter, pal: &Palette, rect: Rect, bar: &InfoBar, hover: Option<Hit>) {
    let colors = severity_colors(bar.severity, pal);
    let l = bar.layout(p, rect);
    let clip = p.clip(rect);
    p.frame(rect, RADIUS, colors.fill, colors.line);
    p.icon(
        bar.severity.glyph(),
        ICON,
        l.icon.cx(),
        l.icon.cy(),
        colors.ink,
    );
    if !bar.title.is_empty() {
        p.text(
            Face::Semibold,
            TITLE_TEXT,
            l.title.x,
            l.title.cy(),
            &bar.title,
            pal.text,
            l.title.w,
        );
    }
    if !bar.message.is_empty() {
        p.paragraph(
            Face::Ui,
            MESSAGE_TEXT,
            l.message.x,
            l.message.y,
            l.message.w,
            &bar.message,
            pal.text,
        );
    }
    for (k, (action, (_, button))) in bar.actions.iter().zip(&l.actions).enumerate() {
        bar_button(
            p,
            pal,
            button.x,
            button.cy(),
            &action.label,
            k == 0,
            hover == Some(Hit::Action(action.id)),
            false,
        );
    }
    if let Some(close) = l.close {
        if hover == Some(Hit::Close) {
            p.rbox(close, 5.0, mix(colors.fill, pal.text, 0.10));
        }
        p.icon(glyph::CLOSE, 10.0, close.cx(), close.cy(), pal.muted);
    }
    p.restore(clip);
}

#[test]
fn draw_infobar_draws_what_it_drew_before_the_look_was_added() {
    let bars = [
        sample().action(7, "Install").action(9, "Details"),
        sample().action(7, "Install").closable(false),
        InfoBar::new(Severity::Error, "", ""),
    ];
    let hovers = [
        None,
        Some(Hit::Action(7)),
        Some(Hit::Action(9)),
        Some(Hit::Action(99)),
        Some(Hit::Close),
    ];
    for pal in [&LIGHT, &DARK, &HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
        for bar in &bars {
            for hover in hovers {
                let draw = |f: &dyn Fn(&mut Painter, Rect)| {
                    shot(pal, 460, 140, |p| {
                        let rect = Rect::new(4.0, 4.0, 440.0, bar.height(p, 440.0));
                        f(p, rect)
                    })
                };
                let old = draw(&|p, r| old_draw_infobar(p, pal, r, bar, hover));
                let now = draw(&|p, r| draw_infobar(p, pal, r, bar, hover));
                let with = draw(&|p, r| {
                    draw_infobar_with(
                        p,
                        pal,
                        r,
                        bar,
                        Look {
                            hover,
                            ..Look::default()
                        },
                    )
                });
                assert!(
                    old.pixels == now.pixels,
                    "draw_infobar changed, hover {hover:?}"
                );
                assert!(
                    old.pixels == with.pixels,
                    "the hover-only look differs, {hover:?}"
                );
            }
        }
    }
}

#[test]
fn a_press_shows_only_on_the_control_under_the_pointer() {
    for pal in [&LIGHT, &DARK] {
        let bar = sample().action(7, "Install").action(9, "Details");
        let (mut bmp, mut gfx) = scratch();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let rect = Rect::new(0.0, 0.0, 460.0, bar.height(&mut p, 460.0));
        let parts = bar.parts(&mut p, rect);
        let draw = |look: Look| {
            shot(pal, 460, 140, |p| {
                draw_infobar_with(p, pal, rect, &bar, look)
            })
        };
        let rest = draw(Look::default());
        let mut controls: Vec<(Hit, Rect)> = parts
            .actions
            .iter()
            .map(|&(id, r)| (Hit::Action(id), r))
            .collect();
        controls.push((Hit::Close, parts.close.unwrap()));
        for (hit, r) in controls {
            let hovered = draw(Look {
                hover: Some(hit),
                ..Look::default()
            });
            let pressed = draw(Look {
                hover: Some(hit),
                pressed: Some(hit),
                ..Look::default()
            });
            let left = draw(Look {
                pressed: Some(hit),
                ..Look::default()
            });
            let changed = differences(&hovered, &pressed);
            assert!(
                !changed.is_empty(),
                "{hit:?} has no press look on {}",
                pal.dark
            );
            for &(x, y) in &changed {
                assert!(
                    r.contains(x as f32 + 0.5, y as f32 + 0.5),
                    "pressing {hit:?} changed ({x}, {y}), outside {r:?}"
                );
            }
            assert!(
                left.pixels == rest.pixels,
                "a press the pointer has left still shows on {hit:?}"
            );
        }
    }
}

#[test]
fn the_focused_control_gets_the_accent_ring_just_outside_it() {
    for pal in [&LIGHT, &DARK] {
        let bar = sample().action(7, "Install").action(9, "Details");
        let (mut bmp, mut gfx) = scratch();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let rect = Rect::new(0.0, 0.0, 460.0, bar.height(&mut p, 460.0));
        let parts = bar.parts(&mut p, rect);
        let draw = |look: Look| {
            shot(pal, 460, 140, |p| {
                draw_infobar_with(p, pal, rect, &bar, look)
            })
        };
        let rest = draw(Look::default());
        let mut controls: Vec<(Hit, Rect)> = parts
            .actions
            .iter()
            .map(|&(id, r)| (Hit::Action(id), r))
            .collect();
        controls.push((Hit::Close, parts.close.unwrap()));
        for (hit, r) in controls {
            for hover in [None, Some(hit)] {
                let plain = draw(Look {
                    hover,
                    ..Look::default()
                });
                let focused = draw(Look {
                    hover,
                    focused: Some(hit),
                    ..Look::default()
                });
                let changed = differences(&plain, &focused);
                assert!(!changed.is_empty(), "{hit:?} took no focus ring");
                for &(x, y) in &changed {
                    let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                    assert!(
                        r.inset(-4.0).contains(cx, cy) && !r.inset(1.0).contains(cx, cy),
                        "the ring of {hit:?} drew at ({x}, {y}), not just outside {r:?}"
                    );
                }
                assert!(
                    count_in(&focused, r.inset(-4.0), pal.accent, 8)
                        > count_in(&plain, r.inset(-4.0), pal.accent, 8),
                    "the ring of {hit:?} is not in the accent"
                );
            }
        }
        // Focus on something the bar does not have marks nothing.
        let missing = Some(Hit::Action(99));
        let look = Look {
            focused: missing,
            pressed: missing,
            hover: missing,
            high_contrast: false,
        };
        assert!(
            draw(look).pixels == rest.pixels,
            "an action the bar lacks was marked"
        );
        let shut = sample().closable(false);
        let plain = shot(pal, 460, 140, |p| draw_infobar(p, pal, rect, &shut, None));
        let focused = shot(pal, 460, 140, |p| {
            draw_infobar_with(
                p,
                pal,
                rect,
                &shut,
                Look {
                    focused: Some(Hit::Close),
                    ..Look::default()
                },
            )
        });
        assert!(
            plain.pixels == focused.pixels,
            "a bar with no close button drew its ring"
        );
    }
}

#[test]
fn a_wrapped_message_stays_above_the_actions_and_inside_the_card_at_scale_one_and_a_half() {
    const SCALE: f32 = 1.5;
    let title = "This file has changed";
    let message = "Someone else saved it while you were editing, so the copy on disk is not \
                   the one in front of you. Reload it or keep yours.";
    let full = InfoBar::new(Severity::Warning, title, message)
        .action(1, "Reload")
        .action(2, "Keep mine");
    for pal in [&LIGHT, &DARK] {
        for w in [240.0, 330.0] {
            let mut bmp = Bitmap::new(8, 8);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, SCALE);
            let rect = Rect::new(10.0, 10.0, w, full.height(&mut p, w));
            let parts = full.parts(&mut p, rect);
            let one_line = p.paragraph_height(Face::Ui, MESSAGE_TEXT, f32::INFINITY, message);
            let lines = full.layout(&mut p, rect).message.h;
            assert!(lines > 2.0 * one_line, "{w} wide, the message did not wrap");
            let actions_top = parts
                .actions
                .iter()
                .map(|(_, r)| r.y)
                .fold(f32::MAX, f32::min);
            for (_, r) in &parts.actions {
                assert!(
                    r.bottom() + PAD <= rect.bottom() + 1e-3,
                    "{r:?} leaves the card"
                );
            }
            // The message's own ink: the same card and title with and without it, both with no
            // actions and closable, so its column and place are the full bar's.
            let draw = |bar: InfoBar| {
                let size = |v: f32| ((v + 20.0) * SCALE) as u32;
                let mut bmp = Bitmap::new(size(w), size(rect.h));
                let mut gfx = Gfx::new();
                {
                    let mut p = Painter::new(&mut bmp, &mut gfx, SCALE);
                    p.fill(Rect::new(0.0, 0.0, w + 20.0, rect.h + 20.0), pal.page);
                    draw_infobar(&mut p, pal, rect, &bar, None);
                }
                bmp
            };
            let with = draw(InfoBar::new(Severity::Warning, title, message));
            let without = draw(InfoBar::new(Severity::Warning, title, ""));
            let ink = differences(&with, &without);
            assert!(!ink.is_empty(), "the message drew nothing");
            let inside = rect.inset(PAD);
            for &(x, y) in &ink {
                let (lx, ly) = (x as f32 / SCALE, y as f32 / SCALE);
                let (rx, by) = ((x + 1) as f32 / SCALE, (y + 1) as f32 / SCALE);
                assert!(
                    by <= actions_top,
                    "{w} wide on {}: ink at device ({x}, {y}) reaches the actions at {actions_top}",
                    pal.dark
                );
                assert!(
                    lx >= inside.x && rx <= inside.right() && ly >= inside.y,
                    "{w} wide: ink at device ({x}, {y}) is outside the card's padding"
                );
            }
        }
    }
}

#[test]
fn the_card_is_filled_in_the_severity_colour_in_both_themes() {
    for pal in [&LIGHT, &DARK] {
        for severity in ALL {
            let colors = severity_colors(severity, pal);
            let bmp = shot(pal, 420, 120, |p| {
                let bar = InfoBar::new(severity, "Title", "A message.");
                let rect = Rect::new(0.0, 0.0, 420.0, bar.height(p, 420.0));
                draw_infobar(p, pal, rect, &bar, None);
            });
            let inside = Rect::new(2.0, 30.0, 2.0, 10.0);
            assert_eq!(
                count_in(&bmp, inside, colors.fill, 1),
                inside.w as usize * inside.h as usize,
                "{severity:?} is not filled with {:?}",
                colors.fill
            );
        }
    }
}

#[test]
fn high_contrast_palettes_get_their_own_inks() {
    for severity in ALL {
        let light = severity_colors(severity, &LIGHT);
        let dark = severity_colors(severity, &DARK);
        let hc_light = severity_colors(severity, &HIGH_CONTRAST_LIGHT);
        let hc_dark = severity_colors(severity, &HIGH_CONTRAST_DARK);
        assert_ne!(light.ink, hc_light.ink);
        assert_ne!(dark.ink, hc_dark.ink);
        assert_eq!(hc_light.fill, HIGH_CONTRAST_LIGHT.page);
        assert_eq!(hc_dark.fill, HIGH_CONTRAST_DARK.page);
        assert_eq!(hc_light.line, hc_light.ink);
        assert_eq!(hc_dark.line, hc_dark.ink);
    }
}

#[test]
fn the_system_contrast_theme_gets_the_high_contrast_colours_when_told() {
    // Desert-like: white window, black text, a dark blue highlight. Not one of the toolkit's
    // two high-contrast palettes, so only the flag makes it high contrast.
    let colors = crate::tokens::SystemColors {
        window: rgb(0xfffaef),
        window_text: rgb(0x3d3d3d),
        highlight: rgb(0x903909),
        highlight_text: rgb(0xfff5e3),
        hot_light: rgb(0x1c5e75),
        gray_text: rgb(0x676767),
        button_face: rgb(0xfffaef),
        button_text: rgb(0x3d3d3d),
    };
    let pal = crate::tokens::Tokens::from_system_colors(&colors).palette;
    for severity in ALL {
        let told = severity_colors_in(severity, &pal, true);
        assert_eq!(told.fill, pal.page, "{severity:?}");
        assert_eq!(told.line, told.ink, "{severity:?}");
        let untold = severity_colors(severity, &pal);
        assert_ne!(
            untold.fill, pal.page,
            "{severity:?}: untold is the old light look"
        );
    }
    // The look's flag reaches the drawing: the card is the page, not the tinted fill.
    let bar = sample();
    let rect = Rect::new(0.0, 0.0, 360.0, 120.0);
    let card = |high_contrast| {
        let bmp = shot(&pal, 360, 120, |p| {
            draw_infobar_with(
                p,
                &pal,
                rect,
                &bar,
                Look {
                    high_contrast,
                    ..Look::default()
                },
            )
        });
        at(&bmp, 354.0, 60.0)
    };
    assert_eq!(card(true), pal.page);
    assert_eq!(card(false), severity_colors(Severity::Info, &pal).fill);
}

#[test]
fn the_dark_error_ink_reads_on_the_dark_surfaces() {
    use crate::cover::contrast;
    let ink = severity_colors(Severity::Error, &DARK).ink;
    assert_eq!(ink, DARK_ERROR_INK);
    let fill = severity_colors(Severity::Error, &DARK).fill;
    for ground in [DARK.page, DARK.pane, DARK.bar, DARK.popup, fill] {
        assert!(
            contrast(ink, ground) >= 4.5,
            "{ground:?}: {}",
            contrast(ink, ground)
        );
    }
    // Light and the high-contrast palettes keep the palette's danger.
    assert_eq!(severity_colors(Severity::Error, &LIGHT).ink, LIGHT.danger);
    assert_eq!(
        severity_colors(Severity::Error, &HIGH_CONTRAST_DARK).ink,
        HIGH_CONTRAST_DARK.danger
    );
}

#[test]
fn an_empty_bar_is_the_padding_high_and_has_no_hits() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let bare = InfoBar::new(Severity::Info, "", "").closable(false);
    assert_eq!(bare.height(&mut p, 300.0), 2.0 * PAD);
    let rect = Rect::new(0.0, 0.0, 300.0, 2.0 * PAD);
    assert_eq!(bare.hit(&mut p, rect, rect.cx(), rect.cy()), None);
    // With a close button it is the close button's height, so the cross fits.
    let closable = InfoBar::new(Severity::Info, "", "");
    assert_eq!(closable.height(&mut p, 300.0), 2.0 * PAD + CLOSE_SIZE);
}

#[test]
fn nonsense_sizes_give_finite_heights_and_no_panics() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let bar = sample().action(1, "Install");
    for width in [0.0, -50.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let h = bar.height(&mut p, width);
        assert!(h.is_finite() && h > 0.0, "{width} gave {h}");
    }
    let rect = Rect::new(0.0, 0.0, 300.0, bar.height(&mut p, 300.0));
    assert_eq!(bar.hit(&mut p, rect, f32::NAN, 4.0), None);
    let before = stack_layout(
        &mut p,
        Rect::new(f32::NAN, f32::INFINITY, f32::NAN, -3.0),
        &[bar.clone(), bar],
    );
    for r in &before {
        assert!(r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite());
        assert_eq!(r.w, 0.0);
        assert_eq!(r.h, 0.0);
    }
}

#[test]
#[ignore]
fn infobar_sheets() {
    use std::path::Path;
    const W: f32 = 860.0;
    const H: f32 = 840.0;
    let out = |name: &str| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/specimen")
            .join(name)
    };
    let bars = || {
        vec![
            InfoBar::new(
                Severity::Info,
                "Update available",
                "A new version is ready to install.",
            ),
            InfoBar::new(
                Severity::Info,
                "Update available",
                "A new version is ready to install.",
            )
            .action(1, "Install")
            .action(2, "Later"),
            InfoBar::new(Severity::Success, "Saved", "Your changes are on disk."),
            InfoBar::new(Severity::Success, "Saved", "Your changes are on disk.")
                .action(3, "Open folder"),
            InfoBar::new(
                Severity::Warning,
                "This file has changed",
                "Someone else saved it while you were editing.",
            ),
            InfoBar::new(
                Severity::Warning,
                "This file has changed",
                "Someone else saved it while you were editing.",
            )
            .action(4, "Reload")
            .action(5, "Keep mine")
            .closable(false),
            InfoBar::new(
                Severity::Error,
                "Could not save",
                "The folder is read-only.",
            ),
            InfoBar::new(
                Severity::Error,
                "Could not save",
                "The folder is read-only. Choose another place to save the document.",
            )
            .action(6, "Save as…")
            .action(7, "Details"),
        ]
    };
    for (scale, sfx) in [(1.0, ""), (1.5, "-150")] {
        for (pal, theme) in [(&LIGHT, "light"), (&DARK, "dark")] {
            let mut bmp = Bitmap::new((W * scale) as u32, (H * scale) as u32);
            let mut gfx = Gfx::new();
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                p.fill(Rect::new(0.0, 0.0, W, H), pal.page);
                let area = Rect::new(30.0, 30.0, W - 60.0, H - 60.0);
                let list = bars();
                let rects = stack_layout(&mut p, area, &list);
                for (bar, rect) in list.iter().zip(&rects) {
                    draw_infobar(&mut p, pal, *rect, bar, None);
                }
            }
            bmp.write_png(&out(&format!("infobar-{theme}{sfx}.png")))
                .unwrap();
        }
    }
}

fn invitation() -> InfoBar {
    InfoBar::new(
        Severity::Info,
        "Invitation: design review",
        "Robin invited you to a meeting.",
    )
    .action_with(1, "Accept", ActionKind::Secondary)
    .action_with(2, "Tentative", ActionKind::Secondary)
    .action_with(3, "Decline", ActionKind::Subtle)
}

#[test]
fn kinds_that_match_the_old_pair_draw_the_old_pair() {
    let old = sample().action(1, "Install").action(2, "Later");
    let new = sample()
        .action_with(1, "Install", ActionKind::Accent)
        .action_with(2, "Later", ActionKind::Secondary);
    let mixed = sample()
        .action(1, "Install")
        .action_with(2, "Later", ActionKind::Secondary);
    assert_eq!(old.action_kind(0), Some(ActionKind::Accent));
    assert_eq!(old.action_kind(1), Some(ActionKind::Secondary));
    assert_eq!(old.action_kind(2), None);
    assert_eq!(mixed.action_kind(0), Some(ActionKind::Accent));
    let r = Rect::new(0.0, 0.0, 420.0, 140.0);
    for pal in [&LIGHT, &DARK] {
        let draw = |bar: &InfoBar| {
            shot(pal, 420, 140, |p| {
                draw_infobar(p, pal, r, bar, Some(Hit::Action(2)))
            })
        };
        assert_eq!(draw(&old).pixels, draw(&new).pixels);
        assert_eq!(draw(&old).pixels, draw(&mixed).pixels);
    }
}

#[test]
fn up_to_six_kinded_actions_wrap_into_right_aligned_rows_inside_the_bar() {
    let mut bar = sample();
    for id in 0..8 {
        bar = bar.action_with(id, format!("Action {id}"), ActionKind::Subtle);
    }
    assert_eq!(bar.actions().len(), MAX_KIND_ACTIONS);
    // The old builder still stops at two.
    let two = sample().action(1, "a").action(2, "b").action(3, "c");
    assert_eq!(two.actions().len(), 2);
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    for w in [260.0, 420.0, 900.0] {
        let h = bar.height(&mut p, w);
        let rect = Rect::new(10.0, 20.0, w, h);
        let parts = bar.parts(&mut p, rect);
        assert_eq!(parts.actions.len(), MAX_KIND_ACTIONS);
        for (i, (id, a)) in parts.actions.iter().enumerate() {
            assert_eq!(bar.action_rect(&mut p, rect, *id), Some(*a));
            assert!(a.x >= rect.x + PAD - 0.01 && a.right() <= rect.right() - PAD + 0.01);
            assert!(
                a.bottom() <= rect.bottom() - PAD + 0.01,
                "inside the card at {w}"
            );
            assert_eq!(
                bar.hit(&mut p, rect, a.cx(), a.cy()),
                Some(Hit::Action(*id))
            );
            for (_, b) in &parts.actions[i + 1..] {
                let overlap =
                    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom();
                assert!(!overlap, "two actions overlap at {w}");
            }
        }
        // Each row ends at the bar's right padding.
        let rows: std::collections::BTreeSet<i32> =
            parts.actions.iter().map(|(_, a)| a.y as i32).collect();
        for y in &rows {
            let right = parts
                .actions
                .iter()
                .filter(|(_, a)| a.y as i32 == *y)
                .map(|(_, a)| a.right())
                .fold(f32::MIN, f32::max);
            assert!((right - (rect.right() - PAD)).abs() < 0.01);
        }
        if w < 400.0 {
            assert!(rows.len() > 1, "six actions in one row at {w}");
            let &(id, last) = parts.actions.last().unwrap();
            let mut disabled = bar.clone();
            disabled.set_action_enabled(id, false);
            assert_eq!(disabled.action_rect(&mut p, rect, id), Some(last));
        }
    }
}

#[test]
fn a_subtle_action_has_no_fill_until_the_pointer_is_over_it() {
    for pal in [&LIGHT, &DARK] {
        let bar = invitation();
        let (mut bmp, mut gfx) = scratch();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let r = Rect::new(0.0, 0.0, 460.0, bar.height(&mut p, 460.0));
        let parts = bar.parts(&mut p, r);
        let (accept, decline) = (parts.actions[0].1, parts.actions[2].1);
        let fill = severity_colors(Severity::Info, pal).fill;
        let rest = shot(pal, 460, 160, |p| draw_infobar(p, pal, r, &bar, None));
        // At rest the subtle button is the card; a secondary one has its quiet fill.
        assert_eq!(at(&rest, decline.x + 3.0, decline.y + 3.0), fill);
        assert_ne!(at(&rest, accept.x + 3.0, accept.y + 3.0), fill);
        let hover = shot(pal, 460, 160, |p| {
            draw_infobar(p, pal, r, &bar, Some(Hit::Action(3)))
        });
        assert_ne!(at(&hover, decline.x + 3.0, decline.y + 3.0), fill);
    }
}

#[test]
fn inline_actions_sit_on_the_title_row_only_for_a_one_line_bar_that_fits() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    // A title and nothing else: the actions share its row when they fit.
    let one_line = || {
        InfoBar::new(Severity::Info, "Update available", "")
            .action_with(1, "Install", ActionKind::Accent)
            .action_with(2, "Later", ActionKind::Subtle)
    };
    let below = one_line();
    let inline = one_line().inline_actions(true);
    let wide = Rect::new(0.0, 0.0, 720.0, inline.height(&mut p, 720.0));
    assert!(inline.actions_inline(&mut p, wide));
    assert!(!below.actions_inline(&mut p, wide));
    let parts = inline.parts(&mut p, wide);
    let close = parts.close.unwrap();
    for (_, a) in &parts.actions {
        assert_eq!(a.y, wide.y + PAD, "level with the close button");
        assert!(a.right() <= close.x, "left of the close button");
    }
    assert!(inline.height(&mut p, 720.0) < below.height(&mut p, 720.0));
    // Narrow: the title would keep less than its least width, so the actions go below.
    let narrow = Rect::new(0.0, 0.0, 250.0, inline.height(&mut p, 250.0));
    assert!(!inline.actions_inline(&mut p, narrow));
    assert_eq!(inline.height(&mut p, 250.0), below.height(&mut p, 250.0));
    assert_eq!(inline.parts(&mut p, narrow), below.parts(&mut p, narrow));
    // A message, a meta line or a slot: a bottom row, right-aligned, as without the flag.
    let with_message = invitation().inline_actions(true);
    let with_meta = one_line().inline_actions(true).meta("Thursday");
    let with_slot = one_line().inline_actions(true).slot(20.0);
    for bar in [&with_message, &with_meta, &with_slot] {
        let r = Rect::new(0.0, 0.0, 720.0, bar.height(&mut p, 720.0));
        assert!(!bar.actions_inline(&mut p, r));
        let parts = bar.parts(&mut p, r);
        let last = parts.actions.last().unwrap().1;
        assert_eq!(last.right(), r.right() - PAD, "right-aligned");
        assert_eq!(last.bottom(), r.bottom() - PAD, "on the bottom row");
        assert!(parts.actions.iter().all(|(_, a)| a.y > r.y + PAD + 1.0));
    }
    let plain_message = invitation();
    let r = Rect::new(0.0, 0.0, 720.0, plain_message.height(&mut p, 720.0));
    assert_eq!(
        with_message.parts(&mut p, r),
        plain_message.parts(&mut p, r),
        "the flag changes nothing for a bar with a message"
    );
    // No actions: nothing to put inline, and the bar is the plain one.
    let bare = sample().inline_actions(true);
    assert!(!bare.actions_inline(&mut p, wide));
    assert_eq!(bare.height(&mut p, 720.0), sample().height(&mut p, 720.0));
}

#[test]
fn a_meta_line_and_a_slot_go_under_the_message_and_grow_the_bar() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let plain = sample().closable(false);
    let h0 = plain.height(&mut p, 400.0);
    let meta = plain.clone().meta("Thursday 14:00, Room 2");
    assert_eq!(meta.meta_text(), "Thursday 14:00, Room 2");
    assert_eq!(meta.height(&mut p, 400.0), h0 + 2.0 + META_H);
    let slotted = meta.clone().slot(28.4);
    assert_eq!(
        slotted.height(&mut p, 400.0),
        h0 + 2.0 + META_H + GAP + 28.0
    );
    let r = Rect::new(5.0, 7.0, 400.0, slotted.height(&mut p, 400.0));
    let s = slotted.slot_rect(&mut p, r).unwrap();
    assert_eq!(s.h, 28.0);
    assert_eq!(s.bottom(), r.bottom() - PAD);
    assert_eq!(s.x, r.x + PAD + ICON + GAP);
    assert!(plain.slot_rect(&mut p, r).is_none());
    for bad in [f32::NAN, f32::INFINITY, -5.0, 0.2] {
        assert!(
            plain.clone().slot(bad).slot_rect(&mut p, r).is_none(),
            "{bad}"
        );
    }
    let tall = plain.clone().slot(1e9).slot_rect(&mut p, r).unwrap();
    assert_eq!(tall.h, MAX_SLOT);
    // The meta line is drawn in the muted colour, under the message.
    for pal in [&LIGHT, &DARK] {
        let bmp = shot(pal, 420, 200, |p| draw_infobar(p, pal, r, &meta, None));
        let line = Rect::new(r.x + PAD + ICON + GAP, s.y - GAP - META_H, 200.0, META_H);
        assert!(
            count_in(&bmp, line, pal.muted, 24) > 10,
            "no muted meta line"
        );
    }
    // With actions below, the slot stays above them.
    let both = slotted.action_with(1, "Open", ActionKind::Secondary);
    let r = Rect::new(0.0, 0.0, 400.0, both.height(&mut p, 400.0));
    let s = both.slot_rect(&mut p, r).unwrap();
    let a = both.parts(&mut p, r).actions[0].1;
    assert!(a.y >= s.bottom() + GAP - 0.01);
}

/// Kinded actions, inline actions, the meta line and a slot (drawn as a few chips), light and
/// dark at scale 1 and 1.5: `cargo test -p mdshared-ui infobar_layout_sheet -- --ignored`, PNGs
/// in `target/specimen/`.
#[test]
#[ignore]
fn infobar_layout_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    let bars = [
        invitation()
            .inline_actions(true)
            .meta("Thursday 14:00 to 15:00, Room 2"),
        invitation()
            .inline_actions(true)
            .meta("Thursday 14:00 to 15:00, Room 2")
            .slot(24.0)
            .action_with(4, "Propose new time", ActionKind::Subtle),
        InfoBar::new(Severity::Warning, "Images are blocked", "")
            .inline_actions(true)
            .action_with(1, "Show images", ActionKind::Secondary)
            .action_with(2, "Always from this sender", ActionKind::Subtle),
    ];
    for (pal, theme) in [(&LIGHT, "light"), (&DARK, "dark")] {
        for (scale, sfx) in [(1.0, ""), (1.5, "-150")] {
            let mut bmp = Bitmap::new((560.0 * scale) as u32, (360.0 * scale) as u32);
            let mut gfx = Gfx::new();
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                p.fill(Rect::new(0.0, 0.0, 560.0, 360.0), pal.page);
                let area = Rect::new(12.0, 12.0, 536.0, 340.0);
                let rects = stack_layout(&mut p, area, &bars);
                for (bar, r) in bars.iter().zip(rects) {
                    draw_infobar(&mut p, pal, r, bar, None);
                    if let Some(s) = bar.slot_rect(&mut p, r) {
                        let mut x = s.x;
                        for label in ["Robin", "Sam", "+3"] {
                            let w = p.measure(Face::Ui, 12.0, label) + 16.0;
                            let chip = Rect::new(x, s.y, w, s.h);
                            p.rbox(chip, s.h / 2.0, pal.hover);
                            p.text_center(Face::Ui, 12.0, chip, label, pal.text);
                            x += w + 6.0;
                        }
                    }
                }
            }
            bmp.write_png(&out.join(format!("infobar-layout-{theme}{sfx}.png")))
                .unwrap();
        }
    }
}

/// The layout before the opt-in options, copied: the height and the action rectangles.
fn old_layout(bar: &InfoBar, p: &mut Painter, rect: Rect) -> (f32, Vec<Rect>, Option<Rect>) {
    let closable = bar.is_closable();
    let close = closable.then(|| {
        Rect::new(
            rect.right() - PAD - CLOSE_SIZE,
            rect.y + PAD,
            CLOSE_SIZE,
            CLOSE_SIZE,
        )
    });
    let reserved = if close.is_some() {
        CLOSE_SIZE + 4.0
    } else {
        0.0
    };
    let text_x = rect.x + PAD + ICON + GAP;
    let text_w = (rect.right() - PAD - reserved - text_x).max(0.0);
    let title_h = if bar.title().is_empty() { 0.0 } else { 18.0 };
    let message_top = rect.y + PAD + title_h + if title_h > 0.0 { 2.0 } else { 0.0 };
    let message_h = p.paragraph_height(Face::Ui, 12.5, text_w, bar.message());
    let mut actions_top =
        message_top + message_h + if bar.actions().is_empty() { 0.0 } else { GAP };
    if close.is_some() {
        actions_top = actions_top.max(rect.y + PAD + CLOSE_SIZE + GAP);
    }
    let widths: Vec<f32> = bar
        .actions()
        .iter()
        .map(|a| bar_button_w(p, &a.label))
        .collect();
    let total = widths.iter().sum::<f32>() + GAP * widths.len().saturating_sub(1) as f32;
    let mut x = (rect.right() - PAD - total).max(rect.x + PAD);
    let mut actions = Vec::new();
    for w in &widths {
        actions.push(Rect::new(x, actions_top, *w, ACTION_H));
        x += w + GAP;
    }
    let content = if bar.actions().is_empty() {
        (message_top - rect.y) + message_h
    } else {
        (actions_top - rect.y) + ACTION_H
    };
    let lowest = content.max(PAD + if closable { CLOSE_SIZE } else { 0.0 });
    (lowest + PAD, actions, close)
}

#[test]
fn a_bar_without_the_new_options_lays_out_as_the_old_code_did() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let bars = [
        sample(),
        sample().action(1, "Install"),
        sample()
            .action(1, "Install now")
            .action(2, "Later, when it closes"),
        sample()
            .closable(false)
            .action(1, "Install")
            .action(2, "Later"),
        InfoBar::new(Severity::Error, "", "").action(1, "Retry"),
        InfoBar::new(Severity::Warning, "Title only", ""),
    ];
    for bar in &bars {
        for w in [0.0, 40.0, 60.0, 120.0, 180.0, 260.0, 420.0, 900.0] {
            let h = bar.height(&mut p, w);
            let r = Rect::new(3.0, 5.0, w, h);
            let (oh, actions, close) = old_layout(bar, &mut p, r);
            assert_eq!(h, oh, "height at {w}");
            let parts = bar.parts(&mut p, r);
            let now: Vec<Rect> = parts.actions.iter().map(|(_, a)| *a).collect();
            assert_eq!(now, actions, "actions at {w}");
            assert_eq!(parts.close, close);
        }
    }
}

#[test]
fn a_title_wider_than_the_column_beside_the_actions_puts_them_below() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let wide_title = InfoBar::new(
        Severity::Info,
        "A title long enough to need the whole width of the bar on its own line and then some more words",
        "",
    )
    .inline_actions(true)
    .action_with(1, "Open", ActionKind::Secondary);
    let w = 560.0;
    let r = Rect::new(0.0, 0.0, w, wide_title.height(&mut p, w));
    assert!(!wide_title.actions_inline(&mut p, r));
    // With meta and a slot, the actions go on the bottom row under them, not beside the text.
    let bar = invitation()
        .inline_actions(true)
        .meta("Thursday")
        .slot(20.0);
    let r = Rect::new(0.0, 0.0, 720.0, bar.height(&mut p, 720.0));
    assert!(!bar.actions_inline(&mut p, r));
    let s = bar.slot_rect(&mut p, r).unwrap();
    let first = bar.parts(&mut p, r).actions[0].1;
    assert!(first.y >= s.bottom() + GAP - 0.01);
    assert_eq!(first.bottom(), r.bottom() - PAD);
}

#[test]
fn a_bar_may_draw_its_own_glyph_in_its_severitys_ink() {
    let bar = sample();
    assert_eq!(bar.glyph(), Severity::Info.glyph());
    let own = sample().icon(crate::glyph::FOLDER);
    assert_eq!(own.glyph(), crate::glyph::FOLDER);
    assert_eq!(sample().icon("").glyph(), Severity::Info.glyph());
    let r = Rect::new(0.0, 0.0, 400.0, 90.0);
    for pal in [&LIGHT, &DARK] {
        let a = shot(pal, 400, 90, |p| draw_infobar(p, pal, r, &bar, None));
        let b = shot(pal, 400, 90, |p| draw_infobar(p, pal, r, &own, None));
        assert_ne!(a.pixels, b.pixels);
        // Only the glyph's square changes.
        let icon = Rect::new(PAD - 1.0, PAD, ICON + 2.0, 18.0);
        for y in 0..90usize {
            for x in 0..400usize {
                let o = (y * 400 + x) * 4;
                if a.pixels[o..o + 4] != b.pixels[o..o + 4] {
                    assert!(icon.contains(x as f32, y as f32), "{x},{y}");
                }
            }
        }
        let ink = severity_colors(Severity::Info, pal).ink;
        assert!(count_in(&b, icon, ink, 30) > 3);
    }
}

/// An invitation whose first action is the primary one and whose actions past the second sit
/// behind the "..." button.
fn overflowing() -> InfoBar {
    InfoBar::new(
        Severity::Info,
        "Invitation: design review",
        "Robin invited you.",
    )
    .action_with(1, "Accept", ActionKind::Accent)
    .action_with(2, "Tentative", ActionKind::Secondary)
    .action_with(3, "Decline", ActionKind::Subtle)
    .action_with(4, "Propose new time", ActionKind::Subtle)
    .overflow_after(2)
}

#[test]
fn overflow_after_keeps_the_first_actions_and_adds_one_dots_button_with_its_own_id() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let bar = overflowing();
    let r = Rect::new(0.0, 0.0, 560.0, bar.height(&mut p, 560.0));
    let parts = bar.parts(&mut p, r);
    let ids: Vec<u32> = parts.actions.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, [1, 2, OVERFLOW_ID]);
    let dots = parts.actions[2].1;
    assert_eq!((dots.w, dots.h), (OVERFLOW_W, ACTION_H));
    assert_eq!(dots.right(), r.right() - PAD, "last, at the right");
    assert!(parts.actions[1].1.right() < dots.x, "after the others");
    assert_eq!(bar.overflowed().len(), 2);
    assert_eq!(bar.overflowed()[0].id, 3);
    assert_eq!(bar.overflowed()[1].id, 4);
    // The dots button is hit as an action with the reserved id; a hidden action is not hit.
    let c = (dots.cx(), dots.cy());
    assert_eq!(bar.hit(&mut p, r, c.0, c.1), Some(Hit::Action(OVERFLOW_ID)));
    // N or fewer actions: no button, and a bar with no ask is the plain one.
    let few = overflowing().overflow_after(4);
    assert!(few.overflowed().is_empty());
    assert!(few.overflow_menu(&mut p, r).is_none());
    let ids: Vec<u32> = few.parts(&mut p, r).actions.iter().map(|a| a.0).collect();
    assert_eq!(ids, [1, 2, 3, 4]);
    let plain = invitation();
    let same = invitation();
    assert_eq!(plain.parts(&mut p, r), same.parts(&mut p, r));
    // At least one action stays a button.
    let one = overflowing().overflow_after(0);
    let ids: Vec<u32> = one.parts(&mut p, r).actions.iter().map(|a| a.0).collect();
    assert_eq!(ids, [1, OVERFLOW_ID]);
    assert_eq!(one.overflowed().len(), 3);
}

#[test]
fn the_overflow_menu_lists_the_hidden_actions_and_chooses_the_ids_a_button_reports() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let bar = overflowing();
    let r = Rect::new(0.0, 0.0, 560.0, bar.height(&mut p, 560.0));
    let mut menu = bar.overflow_menu(&mut p, r).expect("something is hidden");
    menu.place(&mut p, 560.0, 400.0);
    let dots = bar.parts(&mut p, r).actions[2].1;
    // It hangs from the dots button and holds one row for each hidden action.
    assert!(menu.rect().y > dots.y, "under the button");
    assert!(menu.rect().x < dots.right() && menu.rect().right() > dots.x - 1.0);
    let first = menu.row_rect(0);
    let second = menu.row_rect(1);
    assert!(second.y > first.y);
    let mr = menu.rect();
    let mid = |row: Rect| (mr.x + mr.w / 2.0, row.cy());
    let (x, y) = mid(first);
    assert!(menu.pointer(x, y));
    assert_eq!(menu.chosen(), Some(3), "Decline's own id");
    let (x, y) = mid(second);
    assert!(menu.pointer(x, y));
    assert_eq!(menu.chosen(), Some(4), "Propose new time's own id");
    // Nothing hidden: no menu.
    assert!(invitation().overflow_menu(&mut p, r).is_none());
}

#[test]
fn the_dots_button_draws_hover_press_and_focus_and_the_hidden_actions_are_not_drawn() {
    let bar = overflowing();
    let dots = {
        let (mut bmp, mut gfx) = scratch();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let r = Rect::new(0.0, 0.0, 560.0, bar.height(&mut p, 560.0));
        bar.parts(&mut p, r).actions[2].1
    };
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0f32, 1.5] {
            let paint = |look: Look| {
                let mut bmp = Bitmap::new((560.0 * scale) as u32, (200.0 * scale) as u32);
                let mut gfx = Gfx::new();
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                let r = Rect::new(0.0, 0.0, 560.0, bar.height(&mut p, 560.0));
                p.fill(Rect::new(0.0, 0.0, 560.0, 200.0), pal.page);
                draw_infobar_with(&mut p, pal, r, &bar, look);
                bmp
            };
            let at = |b: &Bitmap, x: f32, y: f32| {
                let o = ((y * scale) as usize * b.width as usize + (x * scale) as usize) * 4;
                [b.pixels[o + 2], b.pixels[o + 1], b.pixels[o]]
            };
            let rest = paint(Look::default());
            let hover = paint(Look {
                hover: Some(Hit::Action(OVERFLOW_ID)),
                ..Look::default()
            });
            let press = paint(Look {
                hover: Some(Hit::Action(OVERFLOW_ID)),
                pressed: Some(Hit::Action(OVERFLOW_ID)),
                ..Look::default()
            });
            let focus = paint(Look {
                focused: Some(Hit::Action(OVERFLOW_ID)),
                ..Look::default()
            });
            let (x, y) = (dots.x + 6.0, dots.y + 4.0);
            let fill = at(&rest, x, y);
            assert_ne!(
                fill,
                severity_colors(Severity::Info, pal).fill,
                "a filled quiet button"
            );
            assert_ne!(at(&hover, x, y), fill, "hover");
            assert_ne!(at(&press, x, y), at(&hover, x, y), "press");
            // The ring is just outside the rectangle.
            assert!(
                (1..=4).any(|d| {
                    let x = dots.x - d as f32;
                    at(&focus, x, dots.cy()) != at(&rest, x, dots.cy())
                }),
                "no ring"
            );
            // Three dots in the text colour at the centre; none of Decline's label anywhere.
            let ink = at(&rest, dots.cx(), dots.cy());
            assert_ne!(ink, fill, "the dots");
            let row = Rect::new(0.0, dots.y, dots.x - 140.0, dots.h);
            let mut hidden_text = false;
            let mut yy = row.y;
            while yy < row.bottom() {
                let mut xx = 0.0;
                while xx < row.right() {
                    if at(&rest, xx, yy) == pal.text {
                        hidden_text = true;
                    }
                    xx += 1.0;
                }
                yy += 1.0;
            }
            assert!(!hidden_text, "no hidden action on the bar");
        }
    }
}

/// The drawing of a bar from before InfoBar F (`1b6cd82^1`), copied: the action loop is the
/// plain zip of the actions with their buttons, with no "..." button. The rest is the same text.
fn frozen_draw_infobar_before_overflow(
    p: &mut Painter,
    pal: &Palette,
    rect: Rect,
    bar: &InfoBar,
    look: Look,
) {
    let colors = severity_colors_in(bar.severity, pal, look.high_contrast);
    let l = bar.layout(p, rect);
    let clip = p.clip(rect);
    p.frame(rect, RADIUS, colors.fill, colors.line);
    p.icon(bar.glyph(), ICON, l.icon.cx(), l.icon.cy(), colors.ink);
    if !bar.title.is_empty() {
        p.text(
            Face::Semibold,
            TITLE_TEXT,
            l.title.x,
            l.title.cy(),
            &bar.title,
            pal.text,
            l.title.w,
        );
    }
    if !bar.message.is_empty() {
        p.paragraph(
            Face::Ui,
            MESSAGE_TEXT,
            l.message.x,
            l.message.y,
            l.message.w,
            &bar.message,
            pal.text,
        );
    }
    for (k, (action, (_, button))) in bar.actions.iter().zip(&l.actions).enumerate() {
        let id = Some(Hit::Action(action.id));
        if look.focused == id {
            draw_ring(p, pal, *button, BUTTON_RADIUS);
        }
        let (hovered, pressed) = (look.hover == id, look.pressed == id);
        match bar.action_kind(k) {
            Some(ActionKind::Subtle) => {
                if hovered {
                    let lift = if pressed { CLOSE_PRESS } else { CLOSE_HOVER };
                    p.rbox(*button, BUTTON_RADIUS, mix(colors.fill, pal.text, lift));
                }
                p.text_center(Face::Ui, 12.5, *button, &action.label, pal.text);
            }
            kind => {
                bar_button(
                    p,
                    pal,
                    button.x,
                    button.cy(),
                    &action.label,
                    kind == Some(ActionKind::Accent),
                    hovered,
                    pressed,
                );
            }
        }
    }
    if let Some(close) = l.close {
        if look.focused == Some(Hit::Close) {
            draw_ring(p, pal, close, BUTTON_RADIUS);
        }
        if look.hover == Some(Hit::Close) {
            let lift = if look.pressed == Some(Hit::Close) {
                CLOSE_PRESS
            } else {
                CLOSE_HOVER
            };
            p.rbox(close, BUTTON_RADIUS, mix(colors.fill, pal.text, lift));
        }
        p.icon(glyph::CLOSE, 10.0, close.cx(), close.cy(), pal.muted);
    }
    p.restore(clip);
}

#[test]
fn a_bar_without_overflow_after_draws_exactly_as_the_frozen_drawing_from_before() {
    let bars = [
        invitation(),
        invitation().overflow_after(3),
        InfoBar::new(Severity::Info, "Pick one", "Two actions.")
            .action_with(u32::MAX, "Keep", ActionKind::Accent)
            .action_with(2, "Drop", ActionKind::Subtle),
        InfoBar::new(Severity::Info, "Pick one", "Two actions.")
            .action_with(u32::MAX, "Keep", ActionKind::Accent)
            .action_with(2, "Drop", ActionKind::Subtle)
            .overflow_after(2),
    ];
    for (n, bar) in bars.iter().enumerate() {
        for hover in [None, Some(Hit::Action(u32::MAX)), Some(Hit::Action(2))] {
            let look = Look {
                hover,
                ..Look::default()
            };
            let paint = |frozen: bool| {
                let mut bmp = Bitmap::new(560, 200);
                let mut gfx = Gfx::new();
                {
                    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                    p.fill(Rect::new(0.0, 0.0, 560.0, 200.0), LIGHT.page);
                    let r = Rect::new(0.0, 0.0, 560.0, bar.height(&mut p, 560.0));
                    if frozen {
                        frozen_draw_infobar_before_overflow(&mut p, &LIGHT, r, bar, look);
                    } else {
                        draw_infobar_with(&mut p, &LIGHT, r, bar, look);
                    }
                }
                bmp.pixels.clone()
            };
            assert!(paint(false) == paint(false), "deterministic");
            let (a, b) = (paint(true), paint(false));
            if let Some(i) = (0..a.len()).find(|&i| a[i] != b[i]) {
                panic!(
                    "bar {n}, hover {hover:?}: first at x {} y {}",
                    i / 4 % 560,
                    i / 4 / 560
                );
            }
        }
    }
}

#[test]
fn an_action_with_the_overflow_id_draws_its_label_and_is_hit_as_a_button() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let bar = InfoBar::new(Severity::Info, "Pick one", "Two actions.")
        .action_with(u32::MAX, "Keep", ActionKind::Accent)
        .action_with(2, "Drop", ActionKind::Subtle);
    let twin = InfoBar::new(Severity::Info, "Pick one", "Two actions.")
        .action_with(7, "Keep", ActionKind::Accent)
        .action_with(2, "Drop", ActionKind::Subtle);
    let r = Rect::new(0.0, 0.0, 560.0, bar.height(&mut p, 560.0));
    let rects = |b: &InfoBar, p: &mut Painter| -> Vec<Rect> {
        b.parts(p, r).actions.iter().map(|a| a.1).collect()
    };
    assert_eq!(rects(&bar, &mut p), rects(&twin, &mut p));
    let keep = bar.parts(&mut p, r).actions[0].1;
    assert_eq!(
        bar.hit(&mut p, r, keep.cx(), keep.cy()),
        Some(Hit::Action(u32::MAX))
    );
    let paint = |b: &InfoBar| {
        let mut bmp = Bitmap::new(560, 200);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.fill(Rect::new(0.0, 0.0, 560.0, 200.0), LIGHT.page);
            draw_infobar(&mut p, &LIGHT, r, b, None);
        }
        bmp.pixels.clone()
    };
    assert!(paint(&bar) == paint(&twin), "label, not dots");
    // With overflow on, the menu hangs from the real "..." button, not from the app's action.
    let more = InfoBar::new(Severity::Info, "Pick one", "Three actions.")
        .action_with(u32::MAX, "Keep", ActionKind::Accent)
        .action_with(2, "Drop", ActionKind::Secondary)
        .action_with(3, "Later", ActionKind::Secondary)
        .overflow_after(2);
    let r2 = Rect::new(0.0, 0.0, 560.0, more.height(&mut p, 560.0));
    let parts = more.parts(&mut p, r2);
    let dots = parts.actions.last().unwrap().1;
    let menu = more.overflow_menu(&mut p, r2).unwrap();
    let mut menu = menu;
    menu.place(&mut p, 560.0, 400.0);
    assert!(
        menu.rect().x < dots.right() && menu.rect().right() > dots.x - 1.0,
        "hung from the \"...\" button"
    );
}

/// The bars of InfoBar F, light and dark at scale 1 and 1.5: a primary accent action, quiet
/// ones, the "..." overflow and B's placement. The `overflow_after(2)` lines are what a
/// before-sheet leaves out: `cargo test -p mdshared-ui infobar_f_sheet -- --ignored`, PNGs in
/// `target/specimen/`.
#[test]
#[ignore]
fn infobar_f_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    let invite = || {
        InfoBar::new(
            Severity::Info,
            "Invitation: design review",
            "Robin invited you to a meeting.",
        )
        .inline_actions(true)
        .meta("Thursday 14:00 to 15:00, Room 2")
        .action_with(1, "Accept", ActionKind::Accent)
        .action_with(2, "Tentative", ActionKind::Secondary)
        .action_with(3, "Decline", ActionKind::Subtle)
        .overflow_after(2)
    };
    let bars = [
        invite(),
        invite()
            .slot(24.0)
            .action_with(4, "Propose new time", ActionKind::Subtle),
        InfoBar::new(Severity::Warning, "Images are blocked", "")
            .inline_actions(true)
            .action_with(1, "Show images", ActionKind::Accent)
            .action_with(2, "Always from this sender", ActionKind::Secondary)
            .overflow_after(2),
    ];
    for (pal, theme) in [(&LIGHT, "light"), (&DARK, "dark")] {
        for (scale, sfx) in [(1.0f32, ""), (1.5, "-150")] {
            let (w, h) = (560.0f32, 370.0f32);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
                let rects = stack_layout(&mut p, Rect::new(12.0, 12.0, 536.0, 346.0), &bars);
                for (bar, r) in bars.iter().zip(rects) {
                    draw_infobar(&mut p, pal, r, bar, None);
                    if let Some(s) = bar.slot_rect(&mut p, r) {
                        let mut x = s.x;
                        for label in ["Robin", "Sam", "+3"] {
                            let w = p.measure(Face::Ui, 12.0, label) + 16.0;
                            let chip = Rect::new(x, s.y, w, s.h);
                            p.rbox(chip, s.h / 2.0, pal.hover);
                            p.text_center(Face::Ui, 12.0, chip, label, pal.text);
                            x += w + 6.0;
                        }
                    }
                }
            }
            bmp.write_png(&out.join(format!("infobar-f-{theme}{sfx}.png")))
                .unwrap();
        }
    }
}

/// Hue in degrees of an Rgb, and its chroma (max minus min).
fn hue_chroma(c: Rgb) -> (f32, f32) {
    let [r, g, b] = c.map(|v| v as f32);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let d = mx - mn;
    if d == 0.0 {
        return (0.0, 0.0);
    }
    let h = if mx == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, d)
}

fn hue_gap(a: f32, b: f32) -> f32 {
    let d = (a - b).abs();
    d.min(360.0 - d)
}

#[test]
fn the_default_palettes_keep_their_info_fill_and_every_other_severity() {
    assert_eq!(severity_colors(Severity::Info, &LIGHT).fill, rgb(0xeef5fc));
    assert_eq!(severity_colors(Severity::Info, &DARK).fill, rgb(0x1b2a33));
    assert_eq!(severity_colors(Severity::Info, &LIGHT).ink, LIGHT.accent);
    assert_eq!(
        severity_colors(Severity::Info, &LIGHT).line,
        mix(rgb(0xeef5fc), LIGHT.accent, 0.45)
    );
    // The other severities do not follow the accent.
    for pal in [&LIGHT, &DARK] {
        let mut other = *pal;
        other.accent = rgb(0xaf553b);
        for severity in [Severity::Success, Severity::Warning, Severity::Error] {
            assert_eq!(
                severity_colors(severity, pal),
                severity_colors(severity, &other)
            );
        }
    }
}

#[test]
fn a_terracotta_accent_gives_an_info_bar_one_hue_family_for_border_glyph_and_fill() {
    for (pal, accent) in [(&LIGHT, rgb(0xaf553b)), (&DARK, rgb(0xdc7b53))] {
        let mut custom = *pal;
        custom.accent = accent;
        let c = severity_colors(Severity::Info, &custom);
        assert_eq!(c.ink, accent);
        let (ah, _) = hue_chroma(accent);
        for (name, colour) in [("fill", c.fill), ("line", c.line)] {
            let (h, chroma) = hue_chroma(colour);
            assert!(chroma > 0.0, "{name} has a hue");
            assert!(
                hue_gap(h, ah) < 25.0,
                "{name} hue {h} is not the accent's {ah} (dark: {})",
                pal.dark
            );
        }
        // Nowhere near the old blue fill, which sat 180 degrees from terracotta.
        let (blue, _) = hue_chroma(severity_colors(Severity::Info, pal).fill);
        assert!(hue_gap(hue_chroma(c.fill).0, blue) > 90.0);
        // Still a light tint on light and a dark one on dark, so the text keeps its contrast.
        let lum = |c: Rgb| c.iter().map(|&v| v as u32).sum::<u32>() / 3;
        if pal.dark {
            assert!(lum(c.fill) < 80);
        } else {
            assert!(lum(c.fill) > 200);
        }
    }
}

/// A reader banner with a message of a few lines, as mdmail draws them.
fn remote_images() -> InfoBar {
    InfoBar::new(
        Severity::Warning,
        "Remote images are blocked",
        "This message loads pictures from the sender's servers, which tells them you opened it. \
         Load them only if you trust the sender.",
    )
    .action_with(1, "Load images", ActionKind::Secondary)
    .action_with(2, "Always for this sender", ActionKind::Subtle)
}

#[test]
fn side_actions_sit_beside_a_wrapped_message_centred_on_it_and_left_of_the_close_button() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let mut side = remote_images().side_actions(true);
    let below = remote_images();
    let w = 760.0;
    let r = Rect::new(10.0, 20.0, w, side.height(&mut p, w));
    assert!(side.actions_beside(&mut p, r));
    assert!(!side.actions_inline(&mut p, r), "not the title row");
    let parts = side.parts(&mut p, r);
    let close = parts.close.unwrap();
    let last = parts.actions.last().unwrap().1;
    assert!(
        (last.right() - (close.x - 4.0)).abs() < 0.01,
        "ends before the close button"
    );
    // One row, the gap apart, centred on the text block (title and message).
    let ys: Vec<f32> = parts.actions.iter().map(|(_, a)| a.y).collect();
    assert!(ys.iter().all(|y| *y == ys[0]));
    let l = side.layout(&mut p, r);
    let text_top = r.y + PAD;
    let text_bottom = l.message.bottom();
    assert!(
        text_bottom - text_top > ACTION_H,
        "the message wraps to more lines"
    );
    let mid = (text_top + text_bottom) / 2.0;
    assert!(
        (parts.actions[0].1.cy() - mid).abs() < 0.01,
        "centred on the text"
    );
    // The message wraps narrower, to the left of the first button.
    assert!(l.message.right() + GAP <= parts.actions[0].1.x + 0.01);
    // Shorter than the same bar with its actions on a bottom row.
    assert!(side.height(&mut p, w) < below.height(&mut p, w));
    for (id, a) in &parts.actions {
        assert!(a.bottom() <= r.bottom() - PAD + 0.01, "inside the card");
        assert_eq!(side.hit(&mut p, r, a.cx(), a.cy()), Some(Hit::Action(*id)));
        assert_eq!(side.action_rect(&mut p, r, *id), Some(*a));
    }
    let (id, button) = parts.actions[0];
    side.set_action_enabled(id, false);
    assert!(side.actions_beside(&mut p, r));
    assert_eq!(side.action_rect(&mut p, r, id), Some(button));
}

#[test]
fn a_side_action_rectangle_follows_the_bottom_row_when_the_side_column_would_be_taller() {
    let mut bar = InfoBar::new(Severity::Warning, "Remote images", "Warning ".repeat(128))
        .action_with(1, "Load images", ActionKind::Secondary)
        .action_with(2, "Always for this sender", ActionKind::Subtle)
        .side_actions(true);
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let button_widths: f32 = bar
        .actions()
        .iter()
        .map(|action| bar_button_w(&mut p, &action.label))
        .sum();
    let width = 300.0 + button_widths;
    let rect = Rect::new(10.0, 20.0, width, bar.height(&mut p, width));
    let beside = bar.layout_with(&mut p, rect, true);
    assert!(beside.side && beside.height > rect.h);
    assert!(!bar.actions_beside(&mut p, rect));
    let bottom_row = bar.layout_with(&mut p, rect, false);
    let (id, button) = bottom_row.actions[0];
    assert!(button.y > bottom_row.message.bottom());
    assert_eq!(bar.action_rect(&mut p, rect, id), Some(button));

    bar.set_action_enabled(id, false);
    assert_eq!(bar.action_rect(&mut p, rect, id), Some(button));
}

#[test]
fn side_actions_fall_back_to_the_bottom_row_when_the_text_would_lose_its_room() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let side = remote_images().side_actions(true);
    let below = remote_images();
    for w in [300.0, 420.0] {
        let r = Rect::new(0.0, 0.0, w, side.height(&mut p, w));
        assert!(!side.actions_beside(&mut p, r), "too narrow at {w}");
        assert_eq!(side.height(&mut p, w), below.height(&mut p, w));
        assert_eq!(side.parts(&mut p, r), below.parts(&mut p, r));
    }
    // Wide enough for the column, but the narrowed message would make the bar taller than the
    // bottom row does: the bottom row.
    let spam = InfoBar::new(
        Severity::Error,
        "This might be spam",
        "It came from an address that has never written to you, and the link text does not          match where the links go.",
    )
    .action_with(1, "Not spam", ActionKind::Secondary)
    .action_with(2, "Move to Junk", ActionKind::Accent);
    let spam_side = spam.clone().side_actions(true);
    let r = Rect::new(0.0, 0.0, 440.0, spam_side.height(&mut p, 440.0));
    assert!(!spam_side.actions_beside(&mut p, r));
    assert_eq!(spam_side.parts(&mut p, r), spam.parts(&mut p, r));
    for w in [300.0, 440.0, 600.0, 760.0, 1200.0] {
        assert!(
            spam_side.height(&mut p, w) <= spam.height(&mut p, w),
            "never taller at {w}"
        );
    }
    // A slot or no actions: as without the flag.
    let slotted = remote_images().slot(24.0);
    let r = Rect::new(0.0, 0.0, 760.0, slotted.height(&mut p, 760.0));
    let slotted_side = slotted.clone().side_actions(true);
    assert!(!slotted_side.actions_beside(&mut p, r));
    assert_eq!(slotted_side.parts(&mut p, r), slotted.parts(&mut p, r));
    let bare = sample().side_actions(true);
    let r = Rect::new(0.0, 0.0, 760.0, bare.height(&mut p, 760.0));
    assert!(!bare.actions_beside(&mut p, r));
    assert_eq!(bare.height(&mut p, 760.0), sample().height(&mut p, 760.0));
}

#[test]
fn side_actions_leave_a_one_line_inline_bar_on_its_title_row() {
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let one_line = || {
        InfoBar::new(Severity::Info, "Update available", "")
            .action_with(1, "Install", ActionKind::Accent)
            .action_with(2, "Later", ActionKind::Subtle)
            .inline_actions(true)
    };
    let both = one_line().side_actions(true);
    let r = Rect::new(0.0, 0.0, 720.0, both.height(&mut p, 720.0));
    assert!(both.actions_inline(&mut p, r));
    assert!(!both.actions_beside(&mut p, r));
    assert_eq!(both.parts(&mut p, r), one_line().parts(&mut p, r));
    assert_eq!(both.height(&mut p, 720.0), one_line().height(&mut p, 720.0));
}

#[test]
fn side_actions_draw_nothing_outside_the_card_and_take_nonsense_sizes() {
    let bar = remote_images().side_actions(true).overflow_after(1);
    let (mut bmp, mut gfx) = scratch();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    for w in [f32::NAN, f32::INFINITY, -5.0, 0.0, 1.0] {
        let h = bar.height(&mut p, w);
        assert!(h.is_finite() && h >= 0.0, "height at {w}");
    }
    // The "..." button is in the column too, and the menu hangs from it.
    let r = Rect::new(0.0, 0.0, 760.0, bar.height(&mut p, 760.0));
    assert!(bar.actions_beside(&mut p, r));
    let parts = bar.parts(&mut p, r);
    assert_eq!(parts.actions.last().unwrap().0, OVERFLOW_ID);
    assert!(bar.overflow_menu(&mut p, r).is_some());
    for pal in [&LIGHT, &DARK] {
        let below = r.bottom().ceil() + 1.0;
        let h = below as u32 + 20;
        let shot = shot(pal, 780, h, |p| draw_infobar(p, pal, r, &bar, None));
        let outside = Rect::new(0.0, below, 780.0, 20.0);
        assert_eq!(
            count_in(&shot, outside, pal.page, 0),
            780 * 20,
            "below the card"
        );
    }
}

#[test]
#[ignore]
fn infobar_side_actions_sheets() {
    use std::path::Path;
    const W: f32 = 820.0;
    let out = |name: &str| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/specimen")
            .join(name)
    };
    let spam = || {
        InfoBar::new(
            Severity::Error,
            "This might be spam",
            "It came from an address that has never written to you, and the link text does not \
             match where the links go.",
        )
        .action_with(1, "Not spam", ActionKind::Secondary)
        .action_with(2, "Move to Junk", ActionKind::Accent)
    };
    let bars = |side: bool| {
        vec![
            remote_images().side_actions(side),
            spam().side_actions(side),
            remote_images().side_actions(side).closable(false),
        ]
    };
    for (scale, sfx) in [(1.0, ""), (1.5, "-150")] {
        for (pal, theme) in [(&LIGHT, "light"), (&DARK, "dark")] {
            for (width, wname) in [(W - 60.0, "wide"), (440.0, "narrow")] {
                let h = 30.0 + 2.0 * 380.0;
                let mut bmp = Bitmap::new((W * scale) as u32, (h * scale) as u32);
                let mut gfx = Gfx::new();
                {
                    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                    p.fill(Rect::new(0.0, 0.0, W, h), pal.page);
                    for (n, side) in [false, true].into_iter().enumerate() {
                        let area = Rect::new(30.0, 30.0 + n as f32 * 380.0, width, 360.0);
                        let list = bars(side);
                        let rects = stack_layout(&mut p, area, &list);
                        for (bar, rect) in list.iter().zip(&rects) {
                            draw_infobar(&mut p, pal, *rect, bar, None);
                        }
                    }
                }
                bmp.write_png(&out(&format!("infobar-side-{wname}-{theme}{sfx}.png")))
                    .unwrap();
            }
        }
    }
}

// ---- TK25: a fixed Information fill ----

const VIOLET: Rgb = [0x8b, 0x5c, 0xf6];

fn four_palettes() -> [(&'static str, Palette); 4] {
    [
        ("light", LIGHT),
        ("dark", DARK),
        ("hc-light", HIGH_CONTRAST_LIGHT),
        ("hc-dark", HIGH_CONTRAST_DARK),
    ]
}

fn with_accent(pal: &Palette, accent: Rgb) -> Palette {
    let mut p = *pal;
    p.accent = accent;
    p
}

fn accents() -> [Rgb; 5] {
    [
        LIGHT.accent,
        DARK.accent,
        VIOLET,
        rgb(0xaf553b),
        rgb(0x2e8b57),
    ]
}

/// A copy of `severity_colors_in` as it was before TK25.
fn colors_before_tk25(severity: Severity, pal: &Palette, high_contrast: bool) -> SeverityColors {
    use Severity::*;
    let high_contrast = high_contrast || *pal == HIGH_CONTRAST_LIGHT || *pal == HIGH_CONTRAST_DARK;
    let ink = match severity {
        Info => pal.accent,
        Warning => pal.warn,
        Error if pal.dark && !high_contrast => DARK_ERROR_INK,
        Error => pal.danger,
        Success if high_contrast && pal.dark => rgb(0x7ee787),
        Success if high_contrast => rgb(0x006400),
        Success if pal.dark => rgb(0x6ccb5f),
        Success => rgb(0x0f7b0f),
    };
    let fill = if high_contrast {
        pal.page
    } else if pal.dark {
        match severity {
            Info => info_fill(pal.accent, rgb(0x1b2a33), pal_default_accent(true), 0.12),
            Success => rgb(0x1d2b1d),
            Warning => rgb(0x332a1c),
            Error => rgb(0x34201e),
        }
    } else {
        match severity {
            Info => info_fill(pal.accent, rgb(0xeef5fc), pal_default_accent(false), 0.10),
            Success => rgb(0xeffaef),
            Warning => rgb(0xfff7e6),
            Error => rgb(0xfdf1f0),
        }
    };
    let line = if high_contrast {
        ink
    } else {
        mix(fill, ink, 0.45)
    };
    SeverityColors { ink, fill, line }
}

#[test]
fn without_the_opt_in_every_colour_is_what_it_was_before_for_any_accent() {
    for (_, base) in four_palettes() {
        for accent in accents() {
            let pal = with_accent(&base, accent);
            for severity in ALL {
                for hc in [false, true] {
                    let before = colors_before_tk25(severity, &pal, hc);
                    assert_eq!(severity_colors_in(severity, &pal, hc), before);
                    assert_eq!(
                        severity_colors_with(severity, &pal, hc, InfoFill::Accent),
                        before
                    );
                }
                assert_eq!(
                    severity_colors(severity, &pal),
                    colors_before_tk25(severity, &pal, false)
                );
            }
        }
    }
}

#[test]
fn the_default_of_a_bar_is_the_accent_fill() {
    assert_eq!(sample().info_fill_kind(), InfoFill::Accent);
    assert_eq!(InfoFill::default(), InfoFill::Accent);
    assert_eq!(
        sample().info_fill(InfoFill::Fixed).info_fill_kind(),
        InfoFill::Fixed
    );
}

#[test]
fn a_default_empty_bar_matches_the_explicit_default_without_text() {
    let r = Rect::new(0.0, 0.0, 200.0, 80.0);
    let bar = InfoBar::new(Severity::Info, "", "");
    for (_, pal) in four_palettes() {
        for scale in [1.0_f32, 1.5] {
            let draw = |bar: &InfoBar| {
                let mut bmp = Bitmap::new((200.0 * scale) as u32, (80.0 * scale) as u32);
                let mut gfx = Gfx::new();
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                draw_infobar(&mut p, &pal, r, bar, None);
                bmp.pixels
            };
            assert_eq!(draw(&bar), draw(&bar.clone().info_fill(InfoFill::Accent)));
        }
    }
}

#[test]
fn a_default_bar_matches_an_explicit_default_for_all_palettes_scales_and_accents() {
    let r = Rect::new(0.0, 0.0, 420.0, 110.0);
    for (_, base) in four_palettes() {
        for accent in accents() {
            let pal = with_accent(&base, accent);
            for severity in ALL {
                for scale in [1.0f32, 1.5] {
                    let bar = InfoBar::new(severity, "Title", "A message that wraps a little.")
                        .action(1, "Do it")
                        .action(2, "Later");
                    let draw = |bar: &InfoBar| {
                        let (w, h) = ((430.0 * scale) as u32, (120.0 * scale) as u32);
                        let mut bmp = Bitmap::new(w, h);
                        let mut gfx = Gfx::new();
                        {
                            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                            p.fill(Rect::new(0.0, 0.0, 430.0, 120.0), pal.page);
                            draw_infobar(&mut p, &pal, r, bar, None);
                        }
                        bmp.pixels
                    };
                    assert_eq!(
                        draw(&bar),
                        draw(&bar.clone().info_fill(InfoFill::Accent)),
                        "{severity:?} scale {scale}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_fixed_fill_is_the_mockup_blue_for_any_accent_and_the_edge_mixes_the_accent() {
    for accent in accents() {
        for (base, fill) in [(LIGHT, 0xeef5fc), (DARK, 0x1b2a33)] {
            let pal = with_accent(&base, accent);
            let c = severity_colors_with(Severity::Info, &pal, false, InfoFill::Fixed);
            assert_eq!(c.fill, rgb(fill), "accent {accent:?} dark {}", pal.dark);
            assert_eq!(c.ink, accent);
            assert_eq!(c.line, mix(rgb(fill), accent, 0.45));
        }
    }
}

#[test]
fn the_fixed_fill_with_the_default_accent_equals_the_accent_fill() {
    for pal in [LIGHT, DARK] {
        assert_eq!(
            severity_colors_with(Severity::Info, &pal, false, InfoFill::Fixed),
            severity_colors(Severity::Info, &pal)
        );
    }
}

#[test]
fn the_fixed_fill_leaves_the_other_severities_and_high_contrast_alone() {
    for (_, base) in four_palettes() {
        for accent in accents() {
            let pal = with_accent(&base, accent);
            for hc in [false, true] {
                for severity in ALL {
                    let fixed = severity_colors_with(severity, &pal, hc, InfoFill::Fixed);
                    let plain = severity_colors_in(severity, &pal, hc);
                    let high = hc || pal == HIGH_CONTRAST_LIGHT || pal == HIGH_CONTRAST_DARK;
                    if severity != Severity::Info || high {
                        assert_eq!(fixed, plain, "{severity:?} hc {hc}");
                    }
                }
            }
        }
    }
    // High contrast keeps the page as the fill and the ink as the frame.
    for pal in [HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK] {
        let c = severity_colors_with(Severity::Info, &pal, false, InfoFill::Fixed);
        assert_eq!(c.fill, pal.page);
        assert_eq!(c.line, c.ink);
    }
    let sys = severity_colors_with(Severity::Info, &LIGHT, true, InfoFill::Fixed);
    assert_eq!(sys.fill, LIGHT.page);
}

#[test]
fn a_fixed_bar_draws_the_fixed_fill_and_other_severities_draw_as_before() {
    let r = Rect::new(0.0, 0.0, 420.0, 90.0);
    for base in [LIGHT, DARK] {
        let pal = with_accent(&base, VIOLET);
        let draw =
            |bar: &InfoBar| shot(&pal, 430, 100, |p| draw_infobar(p, &pal, r, bar, None)).pixels;
        let info = InfoBar::new(Severity::Info, "Title", "Message");
        let fixed = info.clone().info_fill(InfoFill::Fixed);
        assert_ne!(draw(&info), draw(&fixed));
        let bmp = shot(&pal, 430, 100, |p| draw_infobar(p, &pal, r, &fixed, None));
        let want = severity_colors_with(Severity::Info, &pal, false, InfoFill::Fixed).fill;
        assert_eq!(at(&bmp, 300.0, 40.0), want);
        for severity in [Severity::Success, Severity::Warning, Severity::Error] {
            let bar = InfoBar::new(severity, "Title", "Message");
            assert_eq!(
                draw(&bar),
                draw(&bar.clone().info_fill(InfoFill::Fixed)),
                "{severity:?}"
            );
        }
    }
    // High contrast: unchanged.
    for pal in [HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK] {
        let info = InfoBar::new(Severity::Info, "Title", "Message");
        let a = shot(&pal, 430, 100, |p| draw_infobar(p, &pal, r, &info, None)).pixels;
        let fixed = info.info_fill(InfoFill::Fixed);
        let b = shot(&pal, 430, 100, |p| draw_infobar(p, &pal, r, &fixed, None)).pixels;
        assert_eq!(a, b);
    }
}

#[test]
fn text_on_the_fixed_fill_reaches_4_5_to_1_for_any_accent() {
    for accent in accents() {
        for base in [LIGHT, DARK] {
            let pal = with_accent(&base, accent);
            let fill = severity_colors_with(Severity::Info, &pal, false, InfoFill::Fixed).fill;
            for (name, ink) in [("text", pal.text), ("muted", pal.muted)] {
                let ratio = crate::cover::contrast(ink, fill);
                assert!(
                    ratio >= 4.5,
                    "{name} on {fill:?} dark {}: {ratio}",
                    pal.dark
                );
            }
        }
    }
}

fn infobar_specimen_dir(
    target: Option<std::ffi::OsString>,
    cwd: &std::path::Path,
) -> std::path::PathBuf {
    let target = target
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    let absolute = if target.is_absolute() {
        target
    } else {
        cwd.join(target)
    };
    absolute.join("specimen")
}

#[test]
fn the_infobar_sheet_directory_is_absolute_for_a_relative_target() {
    let cwd = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let relative = infobar_specimen_dir(Some("relative-target".into()), cwd);
    assert!(relative.is_absolute());
    assert_eq!(relative, cwd.join("relative-target").join("specimen"));
    let absolute = cwd.join("absolute-target");
    assert_eq!(
        infobar_specimen_dir(Some(absolute.clone().into()), cwd),
        absolute.join("specimen")
    );
    assert!(infobar_specimen_dir(None, cwd).is_absolute());
}

/// Default and opt-in Info bars, Violet and the default accent, on the four palettes at 100%
/// and 150%: `cargo test --release -p mdshared-ui infobar_tk25_sheet -- --ignored`, PNGs in
/// `target/specimen/` under the configured Cargo target directory.
#[test]
#[ignore]
fn infobar_tk25_sheet() {
    let out = infobar_specimen_dir(
        std::env::var_os("CARGO_TARGET_DIR"),
        &std::env::current_dir().unwrap(),
    );
    std::fs::create_dir_all(&out).unwrap();
    for (theme, base) in four_palettes() {
        for (scale, sfx) in [(1.0f32, ""), (1.5, "-150")] {
            let (w, h) = (1000.0f32, 490.0f32);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                p.fill(Rect::new(0.0, 0.0, w, h), base.page);
                let mut y = 12.0;
                for (name, accent) in [("default accent", base.accent), ("Violet", VIOLET)] {
                    let pal = with_accent(&base, accent);
                    for (fi, (label, fill)) in [
                        ("default", InfoFill::Accent),
                        ("opt-in fixed", InfoFill::Fixed),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let x = 12.0 + fi as f32 * 490.0;
                        p.text(
                            Face::Ui,
                            12.0,
                            x,
                            y + 8.0,
                            &format!("{name}, {label}"),
                            pal.muted,
                            470.0,
                        );
                        let mut yy = y + 20.0;
                        for severity in [Severity::Info, Severity::Warning] {
                            let bar = InfoBar::new(
                                severity,
                                "Update available",
                                "A new version is ready.",
                            )
                            .action(1, "Install")
                            .info_fill(fill);
                            let r = Rect::new(x, yy, 470.0, 46.0 + 0.0);
                            let hgt = bar.height(&mut p, 470.0);
                            draw_infobar_with(
                                &mut p,
                                &pal,
                                Rect::new(r.x, r.y, r.w, hgt),
                                &bar,
                                Look {
                                    high_contrast: theme.starts_with("hc"),
                                    ..Look::default()
                                },
                            );
                            yy += hgt + 6.0;
                        }
                    }
                    y += 232.0;
                }
            }
            bmp.write_png(&out.join(format!("infobar-tk25-{theme}{sfx}.png")))
                .unwrap();
        }
    }
}

use super::*;
use crate::anim::{Clock, ManualClock, Policy};
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

/// At rest, and with an animator that does not animate, each animated piece draws what its
/// plain function draws, pixel for pixel; on its way, something else.
#[test]
fn the_animated_pieces_are_the_plain_ones_at_rest() {
    let pal = crate::theme::LIGHT;
    let area = Rect::new(0.0, 0.0, 400.0, TITLE_H);
    let shot = |f: &mut dyn FnMut(&mut Painter)| {
        let mut bmp = Bitmap::new(400, TITLE_H as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(area, pal.title);
        f(&mut p);
        bmp.pixels
    };
    let close = win_button_rect(400.0, 0);
    let min = win_button_rect(400.0, 2);
    let tab = |hovered| TabState {
        hovered,
        next_quiet: true,
        ..TabState::default()
    };
    let plain = |hovered: bool| {
        shot(&mut |p| {
            draw_win_button(p, &pal, WinButton::Close, close, false, hovered, false);
            draw_win_button(p, &pal, WinButton::Min, min, false, hovered, false);
            draw_tab(p, &pal, 50.0, 120.0, 400.0, "Notes.md", &tab(hovered));
            draw_new_tab_button(p, &pal, 170.0, 300.0, hovered, false);
        })
    };
    let moving = |anim: &mut Animator, hovered: bool| {
        shot(&mut |p| {
            let (a, s) = (&mut *anim, hovered);
            draw_win_button_animated(
                p,
                &pal,
                a,
                "close",
                WinButton::Close,
                close,
                false,
                s,
                false,
            );
            draw_win_button_animated(p, &pal, a, "min", WinButton::Min, min, false, s, false);
            draw_tab_animated(p, &pal, a, "tab", 50.0, 120.0, 400.0, "Notes.md", &tab(s));
            draw_new_tab_button_animated(p, &pal, a, "new", 170.0, 300.0, s, false);
        })
    };
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    let mut frame = |hovered: bool| {
        anim.begin_frame(clock.now());
        let px = moving(&mut anim, hovered);
        anim.end_frame();
        px
    };
    assert!(frame(false) == plain(false), "first seen: at rest");
    // The motion starts on the frame that asks, from the rest look (no flash of the full
    // hover); one later it is on its way.
    let first = frame(true);
    assert!(
        first != plain(true),
        "the first frame of a hover is not the full hover"
    );
    let cols = |px: &[u8], x0: usize, x1: usize| {
        (0..TITLE_H as usize)
            .flat_map(|y| px[(y * 400 + x0) * 4..(y * 400 + x1) * 4].to_vec())
            .collect::<Vec<u8>>()
    };
    let rest = plain(false);
    // The caption buttons, the new-tab button and the tab left of its label (its close
    // button shows at once, so the whole tab is not the rest look).
    for (x0, x1, what) in [
        (min.x as usize, 400, "the caption buttons"),
        (174, 262, "the new-tab button"),
        (50, 84, "the tab"),
    ] {
        assert!(
            cols(&first, x0, x1) == cols(&rest, x0, x1),
            "{what} at rest"
        );
    }
    clock.advance_ms(40);
    let on_way = frame(true);
    assert!(
        on_way != plain(true) && on_way != plain(false),
        "on its way"
    );
    clock.advance_ms(500);
    assert!(frame(true) == plain(true), "arrived");
    assert!(
        frame(false) == plain(true),
        "the way back starts from the full hover"
    );
    clock.advance_ms(40);
    let back = frame(false);
    assert!(
        back != plain(true) && back != plain(false),
        "on its way back"
    );
    clock.advance_ms(500);
    assert!(frame(false) == plain(false), "back at rest");
    let mut still = Animator::new();
    still.set_policy(Policy::Never);
    for hovered in [false, true] {
        still.begin_frame(clock.now());
        assert!(moving(&mut still, hovered) == plain(hovered));
        still.end_frame();
    }
}

#[test]
fn tabs_keep_natural_width_when_room() {
    assert_eq!(tab_widths(&[100.0, 150.0], 1000.0), vec![100.0, 150.0]);
    assert_eq!(tab_widths(&[40.0, 400.0], 1000.0), vec![TAB_MIN, TAB_MAX]);
    assert!(tab_widths(&[], 10.0).is_empty());
}

#[test]
fn crowded_tabs_cap_the_widest_first() {
    let w = tab_widths(&[100.0, 220.0, 220.0], 440.0);
    assert_eq!(w[0], 100.0);
    assert!(w[1] == w[2] && w[1] <= 170.0 && w[1] >= 160.0);
    assert!(w.iter().sum::<f32>() <= 440.0);
}

#[test]
fn many_tabs_squeeze_to_the_floor() {
    let w = tab_widths(&[200.0; 8], 500.0);
    assert!(w.iter().all(|&x| (TAB_FLOOR..TAB_MIN).contains(&x)));
    assert!(w.iter().sum::<f32>() <= 500.0);
    assert_eq!(tab_widths(&[200.0; 20], 100.0), vec![TAB_FLOOR; 20]);
}

#[test]
fn caption_buttons_sit_from_the_right() {
    assert_eq!(win_button_rect(1000.0, 0).x, 954.0);
    assert_eq!(win_button_rect(1000.0, 2).x, 862.0);
}

#[test]
fn button_fill_states() {
    let pal = crate::theme::LIGHT;
    assert_eq!(button_fill(&pal, false, false, false, false), None);
    assert_eq!(button_fill(&pal, false, false, true, false), Some(pal.on));
    assert_eq!(
        button_fill(&pal, true, false, false, false),
        Some(pal.hover)
    );
    assert_eq!(button_fill(&pal, true, true, false, false), Some(pal.press));
    // A held press that left the button shows nothing.
    assert_eq!(button_fill(&pal, false, true, false, false), None);
    assert_eq!(
        button_fill(&pal, false, false, false, true),
        Some(pal.press)
    );
}

// ---- metrics & CS5 tests -----------------------------------------------------------------------

fn pixel(bmp: &Bitmap, x: usize, y: usize) -> [u8; 4] {
    let at = (y * bmp.width as usize + x) * 4;
    bmp.pixels[at..at + 4].try_into().unwrap()
}

fn solid(rgb: Rgb) -> [u8; 4] {
    let mut bmp = Bitmap::new(2, 2);
    let mut gfx = Gfx::new();
    Painter::new(&mut bmp, &mut gfx, 1.0).fill(Rect::new(0.0, 0.0, 2.0, 2.0), rgb);
    pixel(&bmp, 0, 0)
}

#[test]
fn default_metrics_match_built_in_constants() {
    let m = Metrics::default();
    assert_eq!(m, Metrics::DEFAULT);
    assert_eq!(m.title_h(), TITLE_H);
    assert_eq!(m.bar_h(), BAR_H);
    assert_eq!(m.win_btn_w(), WIN_BTN_W);
    assert_eq!(m.tab_min(), TAB_MIN);
    assert_eq!(m.tab_max(), TAB_MAX);
    assert_eq!(m.tab_floor(), TAB_FLOOR);
    assert_eq!(m.tabs_x(), TABS_X);
    assert_eq!(m.tabs_left(), TABS_LEFT);
    assert_eq!(m.new_tab_w(), NEW_TAB_W);
    assert_eq!(m.drag_min(), DRAG_MIN);
}

#[test]
fn tab_layout_derives_close_button_icon_and_label_room_from_metrics() {
    let active = TabState {
        active: true,
        ..TabState::default()
    };

    // Large close button (32 px) stays 9 px inside the tab's right edge and never overlaps the
    // next tab; tiny threshold grows from 64 to 76 px so icon, label and close button stay clear.
    let big_close = Metrics::new().with_tab_close_size(32.0);
    let x = 40.0;
    let w = 150.0;
    let drawn = tab_rects_with(&big_close, x, w, &active, &TabStyle::DEFAULT);
    let cb = drawn.close.expect("close button shown at w = 150");
    assert_eq!(cb.w, 32.0);
    assert_eq!(cb.h, 32.0);
    assert_eq!(cb.right(), x + w - 9.0);
    assert!(cb.right() <= drawn.tab.right());
    assert!(cb.y >= drawn.tab.y && cb.bottom() <= drawn.tab.bottom());
    // Below tiny_w (34 + 42 = 76), close button hides cleanly.
    assert!(
        tab_rects_with(&big_close, x, 75.0, &active, &TabStyle::DEFAULT)
            .close
            .is_none()
    );
    assert!(
        tab_rects_with(&big_close, x, 76.0, &active, &TabStyle::DEFAULT)
            .close
            .is_some()
    );

    // When tab_close_size exceeds tab height (title_h = 28, inset = 6 -> tab_h = 22), the close
    // box clamps to tab_h so it stays inside the tab vertically and horizontally.
    let short_tab = Metrics::new().with_title_h(28.0).with_tab_close_size(32.0);
    let short_drawn = tab_rects_with(&short_tab, x, 140.0, &active, &TabStyle::DEFAULT);
    let scb = short_drawn.close.unwrap();
    assert_eq!(scb.w, 22.0);
    assert_eq!(scb.h, 22.0);
    assert_eq!(scb.right(), x + 140.0 - 9.0);
    assert!(scb.y >= short_drawn.tab.y && scb.bottom() <= short_drawn.tab.bottom());

    // Natural tab width grows by the extra close-button and icon sizes.
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let base_nat = tab_natural_width_with(&Metrics::DEFAULT, &mut p, "Notes.md");
    let big_close_nat = tab_natural_width_with(&big_close, &mut p, "Notes.md");
    assert!((big_close_nat - base_nat - 12.0).abs() < 1e-4);

    let big_icon = Metrics::new().with_tab_icon_size(20.0);
    let big_icon_nat = tab_natural_width_with(&big_icon, &mut p, "Notes.md");
    assert!((big_icon_nat - base_nat - 7.0).abs() < 1e-4);

    // Drawing with a long label and big_close leaves the close button's left edge clear of label
    // ink, and big_icon shifts the label right past x + 41.
    let mut bmp_bc = Bitmap::new(240, TITLE_H as u32);
    {
        let mut p = Painter::new(&mut bmp_bc, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 240.0, TITLE_H), LIGHT.title);
        draw_tab_with(
            &big_close,
            &mut p,
            &LIGHT,
            40.0,
            150.0,
            240.0,
            "A_Very_Long_Tab_Label_That_Must_Truncate",
            &active,
            &TabStyle::DEFAULT,
        );
    }
    let bar_px = solid(LIGHT.bar);
    // The 8 px inside the close box to the left of its centered 8.5 px glyph must stay plain bar
    // fill (not overwritten by label text).
    for px_x in (cb.x as usize)..((cb.x + 8.0) as usize) {
        assert_eq!(
            pixel(&bmp_bc, px_x, cb.cy() as usize),
            bar_px,
            "label bled into close button at x={px_x}"
        );
    }
    // Non-closable tabs do not reserve close-button space for label visibility or width:
    // with_tab_close_size(32.0) and a 75 px tab still draws the label (29 px free) identically to
    // Metrics::DEFAULT in both plain and animated draw paths.
    let no_close = TabStyle::new().with_closable(false);
    let mut bmp_nc_big = Bitmap::new(160, TITLE_H as u32);
    let mut bmp_nc_def = Bitmap::new(160, TITLE_H as u32);
    let mut bmp_nc_blank = Bitmap::new(160, TITLE_H as u32);
    for (bmp, m, label) in [
        (&mut bmp_nc_big, &big_close, "Tab"),
        (&mut bmp_nc_def, &Metrics::DEFAULT, "Tab"),
        (&mut bmp_nc_blank, &big_close, ""),
    ] {
        let mut p = Painter::new(bmp, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 160.0, TITLE_H), LIGHT.title);
        let d = draw_tab_with(
            m, &mut p, &LIGHT, 20.0, 75.0, 160.0, label, &active, &no_close,
        );
        assert_eq!(d.close, None);
    }
    assert_eq!(bmp_nc_big.pixels, bmp_nc_def.pixels);
    assert_ne!(bmp_nc_big.pixels, bmp_nc_blank.pixels);

    // Same for the animated quiet-hover path mid-fade (t in (0, 1)).
    let quiet_hover = TabState {
        hovered: true,
        next_quiet: true,
        ..TabState::default()
    };
    let clock = ManualClock::new();
    let mut anim_big = Animator::new();
    let mut anim_def = Animator::new();
    let mut anim_blank = Animator::new();
    for (advance, hovered) in [(0_u64, false), (0, true), (40, true)] {
        if advance > 0 {
            clock.advance_ms(advance);
        }
        let now = clock.now();
        let st = TabState {
            hovered,
            ..quiet_hover
        };
        let mut run = |m: &Metrics, anim: &mut Animator, label: &str| {
            let mut bmp = Bitmap::new(160, TITLE_H as u32);
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.fill(Rect::new(0.0, 0.0, 160.0, TITLE_H), LIGHT.title);
            anim.begin_frame(now);
            draw_tab_animated_with(
                m, &mut p, &LIGHT, anim, "nc", 20.0, 75.0, 160.0, label, &st, &no_close,
            );
            anim.end_frame();
            bmp.pixels
        };
        let px_big = run(&big_close, &mut anim_big, "Tab");
        let px_def = run(&Metrics::DEFAULT, &mut anim_def, "Tab");
        let px_blank = run(&big_close, &mut anim_blank, "");
        assert_eq!(px_big, px_def);
        assert_ne!(px_big, px_blank);
    }
}

#[test]
fn tab_widths_with_honours_fractional_bounds_and_non_finite_availability() {
    let m_frac = Metrics::new()
        .with_tab_floor(36.5)
        .with_tab_min(90.4)
        .with_tab_max(100.6);

    // Fractional max (100.6) never rounds up to 101.0; fractional min (90.4) never rounds to 90.0.
    let roomy = tab_widths_with(&m_frac, &[50.0, 200.0], 500.0);
    assert_eq!(roomy, vec![90.4, 100.6]);
    assert!(roomy.iter().all(|&w| (36.5..=100.6).contains(&w)));

    // Fractional floor (36.5) never drops to 36.0 via lo.floor().
    let tight = tab_widths_with(&m_frac, &[120.0, 120.0], 73.0);
    assert_eq!(tight, vec![36.5, 36.5]);
    let slightly_above = tab_widths_with(&m_frac, &[120.0, 120.0], 73.8);
    assert_eq!(slightly_above, vec![36.5, 36.5]);
    assert!(slightly_above.iter().sum::<f32>() <= 73.8);

    // Non-finite availability (+inf, -inf, NaN) and non-positive availability return floor widths.
    for avail in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 0.0, -20.0] {
        assert_eq!(
            tab_widths_with(&m_frac, &[100.0, 100.0], avail),
            vec![36.5, 36.5],
            "avail={avail}"
        );
    }
    assert!(tab_widths_with(&m_frac, &[], f32::INFINITY).is_empty());
}

#[test]
fn non_default_metrics_change_layout_hit_testing_and_radii() {
    let m = Metrics::new()
        .with_title_h(52.0)
        .with_bar_h(36.0)
        .with_win_btn_w(56.0)
        .with_tab_min(70.0)
        .with_tab_max(160.0)
        .with_tab_floor(30.0)
        .with_tab_top_inset(8.0)
        .with_tab_radius(0.0)
        .with_tab_close_size(24.0)
        .with_new_tab_btn(34.0);

    assert_eq!(m.title_rect(800.0), Rect::new(0.0, 0.0, 800.0, 52.0));
    assert_eq!(m.bar_rect(800.0), Rect::new(0.0, 52.0, 800.0, 36.0));

    // Caption button geometry and hit-testing follow the wider, taller metrics.
    let close = win_button_rect_with(&m, 800.0, 0);
    assert_eq!(close, Rect::new(744.0, 0.0, 56.0, 52.0));
    assert_eq!(
        win_button_at_with(&m, 800.0, 770.0, 48.0),
        Some(WinButton::Close)
    );
    assert_eq!(
        win_button_at_with(&m, 800.0, 700.0, 48.0),
        Some(WinButton::Max)
    );
    assert_eq!(
        win_button_at_with(&m, 800.0, 650.0, 48.0),
        Some(WinButton::Min)
    );
    assert_eq!(win_button_at_with(&m, 800.0, 600.0, 48.0), None);
    assert_eq!(win_button_at_with(&m, 800.0, 770.0, 53.0), None);

    // Tab widths honour custom min, max, floor.
    assert_eq!(
        tab_widths_with(&m, &[40.0, 300.0], 500.0),
        vec![70.0, 160.0]
    );
    assert_eq!(tab_widths_with(&m, &[200.0; 10], 100.0), vec![30.0; 10]);

    // Active tab with radius 0 draws square top corners (pixel at (x, tab.y) is active fill, not
    // title background, whereas radius 8 leaves the top-left corner pixel as title background).
    let s = TabState {
        active: true,
        ..TabState::default()
    };
    let mut gfx = Gfx::new();
    let mut bmp_sq = Bitmap::new(300, 52);
    let mut bmp_rd = Bitmap::new(300, 52);
    let drawn_sq = {
        let mut p = Painter::new(&mut bmp_sq, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 300.0, 52.0), LIGHT.title);
        draw_tab_with(
            &m,
            &mut p,
            &LIGHT,
            40.0,
            120.0,
            300.0,
            "Files",
            &s,
            &TabStyle::DEFAULT,
        )
    };
    let m_round = m.with_tab_radius(10.0);
    {
        let mut p = Painter::new(&mut bmp_rd, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 300.0, 52.0), LIGHT.title);
        draw_tab_with(
            &m_round,
            &mut p,
            &LIGHT,
            40.0,
            120.0,
            300.0,
            "Files",
            &s,
            &TabStyle::DEFAULT,
        );
    }
    assert_eq!(drawn_sq.tab, Rect::new(40.0, 8.0, 120.0, 44.0));
    assert_eq!(drawn_sq.close.unwrap().h, 24.0);
    assert_eq!(pixel(&bmp_sq, 40, 8), solid(LIGHT.bar));
    assert_eq!(pixel(&bmp_rd, 40, 8), solid(LIGHT.title));
}

#[test]
fn tab_style_supports_custom_y_icon_no_close_and_custom_fill() {
    let m = Metrics::DEFAULT;
    let custom_fill = [30, 110, 190];
    let custom_row = [220, 225, 230];
    let style = TabStyle::new()
        .with_y(24.0)
        .with_icon(glyph::FOLDER)
        .with_icon_color([255, 255, 255])
        .with_closable(false)
        .with_active_fill(custom_fill)
        .with_row_fill(custom_row);

    let s = TabState {
        active: true,
        hovered: true,
        pinned: true,
        ..TabState::default()
    };

    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(300, 80);
    let drawn = {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 300.0, 80.0), custom_row);
        draw_tab_with(
            &m, &mut p, &LIGHT, 50.0, 150.0, 300.0, "Projects", &s, &style,
        )
    };

    // Placed at y = 24: top 24 rows are untouched custom_row, tab starts at y = 24 + 6 = 30.
    assert_eq!(drawn.tab, Rect::new(50.0, 30.0, 150.0, TITLE_H - 6.0));
    // No close button even when active, hovered and pinned.
    assert_eq!(drawn.close, None);
    assert_eq!(drawn, tab_rects_with(&m, 50.0, 150.0, &s, &style));

    let row_px = solid(custom_row);
    let fill_px = solid(custom_fill);
    for y in 0..24 {
        assert_eq!(
            pixel(&bmp, 100, y),
            row_px,
            "row {y} above tab must stay untouched"
        );
    }
    // Interior of active tab uses custom_fill, not LIGHT.bar.
    assert_eq!(pixel(&bmp, 185, 36), fill_px);
    // Outward bottom-left corner right beside the tab bottom uses custom_fill.
    assert_eq!(pixel(&bmp, 49, 63), fill_px);
    // Corner cutout above the outward curve uses custom_row.
    assert_eq!(pixel(&bmp, 43, 57), row_px);

    // Custom icon draws different pixels than the default DOC icon.
    let mut bmp_doc = Bitmap::new(300, 80);
    {
        let mut p = Painter::new(&mut bmp_doc, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 300.0, 80.0), custom_row);
        let doc_style = TabStyle::new()
            .with_y(24.0)
            .with_closable(false)
            .with_active_fill(custom_fill)
            .with_row_fill(custom_row);
        draw_tab_with(
            &m, &mut p, &LIGHT, 50.0, 150.0, 300.0, "Projects", &s, &doc_style,
        );
    }
    assert_ne!(bmp.pixels, bmp_doc.pixels);

    // New-tab button at y = 24 shifts down by 24 px.
    let nb0 = new_tab_button_rect_with(&m, 200.0, 260.0, 0.0);
    let nb24 = new_tab_button_rect_with(&m, 200.0, 260.0, 24.0);
    assert_eq!(nb24.y, nb0.y + 24.0);
}

/// The active tab's curves on a title row drawn by `under`, at `scale`, with the tab from 60 to
/// 180 of 240 logical px. `under` draws or marks the row before the tab.
fn active_tab_over(
    pal: &Palette,
    scale: f32,
    style: &TabStyle<'_>,
    under: impl Fn(&mut Painter),
) -> Bitmap {
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(
        (240.0 * scale).round() as u32,
        (TITLE_H * scale).round() as u32,
    );
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    p.fill(Rect::new(0.0, 0.0, 240.0, TITLE_H), pal.title);
    under(&mut p);
    let s = TabState {
        active: true,
        ..TabState::default()
    };
    let m = Metrics::DEFAULT;
    draw_tab_with(&m, &mut p, pal, 60.0, 120.0, 240.0, "Notes.md", &s, style);
    bmp
}

const SCALES: [f32; 7] = [1.0, 1.09, 1.25, 1.34, 1.5, 1.75, 2.0];

#[test]
fn the_curves_beside_the_active_tab_are_the_painted_ones_on_a_flat_row() {
    for pal in [LIGHT, DARK] {
        for scale in SCALES {
            let left_alone = active_tab_over(&pal, scale, &TabStyle::DEFAULT, |_| {});
            // The way the curves were drawn before: the row's colour painted into them.
            let painted = TabStyle::new().with_row_fill(pal.title);
            let painted = active_tab_over(&pal, scale, &painted, |_| {});
            assert!(left_alone.pixels == painted.pixels, "scale {scale}");
        }
    }
}

#[test]
fn the_curves_beside_the_active_tab_leave_the_row_as_it_is() {
    // The square each curve is drawn in, in device px: left of the tab, and right of it.
    let squares = |scale: f32| {
        let d = move |v: f32| (v * scale).round() as usize;
        [(d(52.0), d(60.0)), (d(180.0), d(188.0))]
            .into_iter()
            .flat_map(move |(x0, x1)| {
                (d(32.0)..d(40.0)).flat_map(move |y| (x0..x1).map(move |x| (x, y)))
            })
    };
    for pal in [LIGHT, DARK] {
        let (title, bar, hover) = (solid(pal.title), solid(pal.bar), solid(pal.hover));
        for scale in SCALES {
            let flat = active_tab_over(&pal, scale, &TabStyle::DEFAULT, |_| {});

            // A frosted row, marked before its tabs are drawn: the backdrop still shows through
            // every pixel the curve does not wholly cover.
            let frosted = active_tab_over(&pal, scale, &TabStyle::DEFAULT, |p| {
                let row = p.dev_rect(Rect::new(0.0, 0.0, 240.0, TITLE_H));
                crate::frost::mark(p.bmp, row);
            });
            let (mut through, mut solid_px) = (0, 0);
            for (x, y) in squares(scale) {
                let (a, b) = (pixel(&frosted, x, y), pixel(&flat, x, y));
                assert_eq!(a[..3], b[..3], "the colours are the flat row's");
                if a == bar {
                    solid_px += 1;
                } else {
                    assert_eq!(a[3], crate::frost::MARK, "({x}, {y}) at {scale}");
                    through += 1;
                }
            }
            assert!(through > solid_px && solid_px > 0, "scale {scale}");

            // With the frame's key, as the host sets it, the curve's edge pixels are mixed for
            // the compositor instead: neither all fill nor all backdrop.
            let key = crate::frost::Key::new(crate::frost::key_colour(&pal), 0);
            let keyed = active_tab_over(&pal, scale, &TabStyle::DEFAULT, |p| {
                let row = p.dev_rect(Rect::new(0.0, 0.0, 240.0, TITLE_H));
                crate::frost::mark(p.bmp, row);
                p.set_frost_key(Some(key));
            });
            let mut edge = 0;
            for (x, y) in squares(scale) {
                let (a, b) = (pixel(&keyed, x, y), pixel(&frosted, x, y));
                if a[3] == crate::frost::MARK || a[3] == 255 {
                    assert_eq!(a, b, "({x}, {y}) at {scale}");
                } else {
                    assert_eq!(b[3], crate::frost::MARK);
                    edge += usize::from((32..224).contains(&a[3]));
                }
            }
            assert!(edge > 0, "the curve has a smooth edge at {scale}");

            // The tab's own sides are its fill down to the bar, with nothing showing through.
            let d = |v: f32| (v * scale).round() as usize;
            for y in d(32.0)..d(40.0) {
                assert_eq!(pixel(&frosted, d(60.0), y), bar, "row {y} at {scale}");
                assert_eq!(pixel(&frosted, d(180.0) - 1, y), bar, "row {y} at {scale}");
            }

            // Hovered neighbours, drawn before the active tab: their fill keeps its corners.
            let hovered = |p: &mut Painter| {
                let s = TabState {
                    hovered: true,
                    ..TabState::default()
                };
                draw_tab(p, &pal, 0.0, 60.0, 240.0, "", &s);
                draw_tab(p, &pal, 180.0, 60.0, 240.0, "", &s);
            };
            let mut alone = Bitmap::new(flat.width, flat.height);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut alone, &mut gfx, scale);
            p.fill(Rect::new(0.0, 0.0, 240.0, TITLE_H), pal.title);
            hovered(&mut p);
            let both = active_tab_over(&pal, scale, &TabStyle::DEFAULT, hovered);
            let mut kept = 0;
            for (x, y) in squares(scale) {
                if pixel(&flat, x, y) == title {
                    assert_eq!(
                        pixel(&both, x, y),
                        pixel(&alone, x, y),
                        "({x}, {y}) at {scale}"
                    );
                    kept += usize::from(pixel(&alone, x, y) == hover);
                }
            }
            assert!(
                kept > 0,
                "the hover fill reaches into the square at {scale}"
            );
        }
    }
}

#[test]
fn animated_with_matches_plain_with_at_rest_for_custom_metrics_and_style() {
    let m = Metrics::new()
        .with_title_h(48.0)
        .with_tab_hover_radius(10.0)
        .with_new_tab_radius(10.0);
    let style = TabStyle::new()
        .with_y(12.0)
        .with_icon(glyph::FOLDER)
        .with_closable(false);
    let s = TabState {
        hovered: true,
        next_quiet: true,
        ..TabState::default()
    };
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_policy(Policy::Never);
    anim.begin_frame(clock.now());

    let mut gfx = Gfx::new();
    let mut bmp_plain = Bitmap::new(300, 64);
    let mut bmp_anim = Bitmap::new(300, 64);
    let r_plain = {
        let mut p = Painter::new(&mut bmp_plain, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 300.0, 64.0), DARK.title);
        let d = draw_tab_with(&m, &mut p, &DARK, 30.0, 140.0, 300.0, "Work", &s, &style);
        draw_new_tab_button_with(&m, &mut p, &DARK, 170.0, 220.0, 12.0, true, false);
        d
    };
    let r_anim = {
        let mut p = Painter::new(&mut bmp_anim, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, 300.0, 64.0), DARK.title);
        let d = draw_tab_animated_with(
            &m, &mut p, &DARK, &mut anim, "t1", 30.0, 140.0, 300.0, "Work", &s, &style,
        );
        draw_new_tab_button_animated_with(
            &m, &mut p, &DARK, &mut anim, "n1", 170.0, 220.0, 12.0, true, false,
        );
        d
    };
    anim.end_frame();
    assert_eq!(r_plain, r_anim);
    assert_eq!(bmp_plain.pixels, bmp_anim.pixels);
}

#[test]
fn from_sizes_matches_default_and_keeps_chrome_only_fields() {
    use crate::tokens::Sizes;

    assert_eq!(Metrics::from_sizes(&Sizes::DEFAULT), Metrics::DEFAULT);
    assert_eq!(Metrics::from(Sizes::DEFAULT), Metrics::DEFAULT);

    let sizes = Sizes {
        radius_popup: 4.0,
        ..Sizes::DEFAULT
    };
    let m = Metrics::from_sizes(&sizes).with_bar_h(36.0);
    assert_eq!(m.tab_radius(), 4.0);
    assert_eq!(m.bar_h(), 36.0);
    assert_eq!(m.title_h(), TITLE_H);
    assert_eq!(m.tab_min(), TAB_MIN);
    assert_eq!(m.win_btn_w(), WIN_BTN_W);

    let bad = Sizes {
        radius_popup: f32::NAN,
        ..Sizes::DEFAULT
    };
    assert_eq!(Metrics::from_sizes(&bad), Metrics::DEFAULT);
}

#[test]
fn nonsense_metrics_and_inputs_never_panic() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -10.0] {
        let m = Metrics::new()
            .with_title_h(bad)
            .with_bar_h(bad)
            .with_win_btn_w(bad)
            .with_win_btn_icon(bad)
            .with_tab_min(bad)
            .with_tab_max(bad)
            .with_tab_floor(bad)
            .with_tabs_x(bad)
            .with_tabs_left(bad)
            .with_new_tab_w(bad)
            .with_new_tab_btn(bad)
            .with_drag_min(bad)
            .with_tab_top_inset(bad)
            .with_tab_radius(bad)
            .with_tab_hover_radius(bad)
            .with_close_radius(bad)
            .with_new_tab_radius(bad)
            .with_tab_text_size(bad)
            .with_tab_icon_size(bad)
            .with_tab_close_size(bad);
        assert_eq!(m, Metrics::DEFAULT);

        let ts = TabStyle::new().with_y(bad);
        if !bad.is_finite() {
            assert_eq!(ts.y(), 0.0);
        }
    }
    // Positive-only fields also reject 0.0.
    let m0 = Metrics::new()
        .with_title_h(0.0)
        .with_win_btn_w(0.0)
        .with_tab_floor(0.0);
    assert_eq!(m0, Metrics::DEFAULT);

    // Inverted bounds (floor > min > max) normalize cleanly.
    let inv = Metrics::new()
        .with_tab_floor(120.0)
        .with_tab_min(80.0)
        .with_tab_max(50.0);
    assert_eq!(
        tab_widths_with(&inv, &[f32::NAN, f32::INFINITY, -5.0], 500.0),
        vec![120.0; 3]
    );
    assert_eq!(
        tab_widths_with(&inv, &[100.0, 100.0], f32::NAN),
        vec![120.0; 2]
    );
    assert_eq!(
        win_button_at_with(&Metrics::DEFAULT, f32::NAN, 10.0, 10.0),
        None
    );
    assert_eq!(Metrics::DEFAULT.title_rect(f32::NAN).w, 0.0);
    assert_eq!(Metrics::DEFAULT.bar_rect(-20.0).w, 0.0);
}

/// Writes `target/specimen/chrome-metrics.png` and `chrome-metrics-150.png` (light above dark):
/// default title row vs a taller, square-cornered, custom-styled tab row.
#[test]
#[ignore = "writes target/specimen/chrome-metrics*.png for visual review"]
fn chrome_metrics_specimen() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();

    let alt = Metrics::new()
        .with_title_h(48.0)
        .with_tab_radius(4.0)
        .with_tab_hover_radius(4.0)
        .with_tab_top_inset(6.0);
    let w = 520.0;
    let h = TITLE_H + 8.0 + alt.title_h() + 12.0;

    for (scale, suffix) in [(1.0_f32, ""), (1.5_f32, "-150")] {
        let mut bmp = Bitmap::new((w * scale).round() as u32, (h * 2.0 * scale).round() as u32);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for (idx, pal) in [LIGHT, DARK].iter().enumerate() {
            let oy = idx as f32 * h;
            p.fill(Rect::new(0.0, oy, w, h), pal.bar);
            p.fill(Rect::new(0.0, oy, w, TITLE_H), pal.title);
            let active = TabState {
                active: true,
                ..TabState::default()
            };
            let quiet = TabState {
                next_quiet: true,
                ..TabState::default()
            };
            draw_tab_with(
                &Metrics::DEFAULT,
                &mut p,
                pal,
                16.0,
                140.0,
                w,
                "Default.md",
                &active,
                &TabStyle::new().with_y(oy),
            );
            draw_tab_with(
                &Metrics::DEFAULT,
                &mut p,
                pal,
                156.0,
                120.0,
                w,
                "Other.md",
                &quiet,
                &TabStyle::new().with_y(oy),
            );
            draw_new_tab_button_with(
                &Metrics::DEFAULT,
                &mut p,
                pal,
                276.0,
                340.0,
                oy,
                false,
                false,
            );

            let y2 = oy + TITLE_H + 8.0;
            p.fill(Rect::new(0.0, y2, w, alt.title_h()), pal.title);
            let styled = TabStyle::new()
                .with_y(y2)
                .with_icon(glyph::FOLDER)
                .with_closable(false)
                .with_active_fill(pal.page);
            draw_tab_with(
                &alt,
                &mut p,
                pal,
                16.0,
                150.0,
                w,
                "Documents",
                &active,
                &styled,
            );
            draw_tab_with(
                &alt,
                &mut p,
                pal,
                166.0,
                130.0,
                w,
                "Downloads",
                &quiet,
                &TabStyle::new().with_y(y2).with_icon(glyph::FOLDER),
            );
            draw_new_tab_button_with(&alt, &mut p, pal, 296.0, 340.0, y2, true, false);
        }
        let path = out.join(format!("chrome-metrics{suffix}.png"));
        bmp.write_png(&path).unwrap();
    }
}

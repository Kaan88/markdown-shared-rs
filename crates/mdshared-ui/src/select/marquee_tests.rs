use super::*;
use crate::anim::{Clock, ManualClock};
use crate::gfx::{Gfx, Rgb};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const AREA: Rect = Rect::new(10., 20., 200., 100.);

#[test]
fn item_drags_and_clicks_are_left_to_the_application() {
    let rows = Rows::new(20., 100., 3);
    let mut s = Selection::new();
    s.select_only(2);
    let mut m = Marquee::default();
    for (at, item) in [
        ((30., 30.), true),
        ((50., 30.), true),
        ((50., 19.), false),
        ((210., 50.), false),
        ((f32::NAN, 50.), false),
    ] {
        assert!(!m.press(&rows, AREA, at, item, Mods::default(), &s));
    }
    assert!(m.press(&rows, AREA, (150., 90.), false, Mods::default(), &s));
    assert!(!m.drag(&rows, AREA, (154., 94.)));
    assert!(m.preview().is_none());
    assert!(!m.release(&mut s));
    assert_eq!(s.single(), Some(2));
    assert!(m.press(&rows, AREA, (150., 90.), false, Mods::default(), &s));
    assert!(m.drag(&rows, AREA, (150., 40.)));
    assert_eq!(m.preview().unwrap().iter().collect::<Vec<_>>(), [1, 2]);
    assert!(crate::press::let_go_all(&mut [&mut m]));
    assert!(!m.cancel());
    assert!(!m.release(&mut s));
    assert_eq!(s.single(), Some(2));
}

#[test]
fn a_shrinking_band_always_uses_the_original_selection_and_anchor() {
    let rows = Rows::new(20., 100., 6);
    for (ctrl, shift, expected) in [
        (false, false, vec![2, 3]),
        (true, false, vec![0, 2, 3, 5]),
        (false, true, vec![0, 1, 2, 3]),
        (true, true, vec![0, 1, 2, 3, 5]),
    ] {
        let mut s = Selection::new();
        s.select_only(0);
        s.toggle(5);
        let mut m = Marquee::default();
        assert!(m.press(
            &rows,
            AREA,
            (160., 65.),
            false,
            Mods {
                ctrl,
                shift,
                ..Mods::default()
            },
            &s
        ));
        assert!(m.drag(&rows, AREA, (160., 120.)));
        assert!(m.drag(&rows, AREA, (140., 100.)));
        assert!(m.release(&mut s));
        assert_eq!(s.iter().collect::<Vec<_>>(), expected);
        assert_eq!(s.anchor(), Some(if shift { 0 } else { 2 }));
        assert_eq!(s.cursor(), Some(3));
    }
}

#[test]
fn reversing_and_scrolling_matches_rectangle_overlap_even_with_the_start_off_screen() {
    let mut rows = Rows::new(20., 100., 100);
    rows.scroll = 500.;
    let mut m = Marquee::default();
    assert!(m.press(
        &rows,
        AREA,
        (150., 65.),
        false,
        Mods::default(),
        &Selection::new()
    ));
    let mut seed = 21_u32;
    for _ in 0..512 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        rows.scroll = (seed % 1901) as f32;
        let y = ((seed >> 16) % 200) as f32 - 20.;
        assert!(m.drag(&rows, AREA, (100., y)));
        let end = y.clamp(20., 120.) - 20. + rows.scroll;
        let expected: Vec<_> = (0..rows.count)
            .filter(|&i| {
                let top = (i * 20) as f32;
                top + 20. > end.min(545.) && top < end.max(545.)
            })
            .collect();
        let s = m.preview().unwrap();
        assert_eq!(s.iter().collect::<Vec<_>>(), expected);
        assert_eq!(
            s.cursor(),
            if end < 545. {
                expected.first()
            } else {
                expected.last()
            }
            .copied()
        );
    }
}

#[test]
fn a_fractional_scroll_cannot_move_either_side_of_a_boundary_press() {
    let area = Rect::new(20., 100., 200., 112.);
    for (end, expected) in [(150., 1), (105., 0)] {
        let mut rows = Rows::new(28., 112., 100);
        let mut m = Marquee::default();
        assert!(m.press(
            &rows,
            area,
            (80., 128.),
            false,
            Mods::default(),
            &Selection::new()
        ));
        rows.scroll = 0.3;
        assert!(m.drag(&rows, area, (100., end)));
        assert_eq!(m.preview().unwrap().single(), Some(expected));
    }
}

#[test]
fn slow_edge_motion_accumulates_in_both_directions_far_down_the_list() {
    for (y, sign) in [(59., -1.), (81., 1.)] {
        let mut rows = Rows::new(28., 100., 100_000);
        rows.scroll = 1_000_000.;
        let clock = ManualClock::new();
        let mut m = Marquee::default();
        m.press(
            &rows,
            AREA,
            (100., 70.),
            false,
            Mods::default(),
            &Selection::new(),
        );
        m.drag(&rows, AREA, (100., y));
        for _ in 0..=16 {
            assert!(m.tick(&mut rows, AREA, clock.now()));
            clock.advance_ms(16);
        }
        assert_eq!(rows.scroll, 1_000_000. + sign * 0.25);
        rows.scroll = 200.;
        clock.advance_ms(14);
        assert!(m.tick(&mut rows, AREA, clock.now()));
        assert!((rows.scroll - (200. + sign * 0.03)).abs() < 0.0001);
    }
}

#[test]
fn the_tree_maps_visible_indices_to_leaves_and_collapsed_units_only() {
    use crate::outline::{Node, Outline};
    let mut outline = Outline::new();
    outline.set_children(None, [Node::branch(1), Node::branch(2)]);
    outline.set_children(Some(&1), [Node::leaf(3)]);
    outline.set_children(Some(&2), [Node::leaf(4)]);
    outline.expand(&1);
    let visible = outline.visible();
    let rows = Rows::new(28., 100., visible.len());
    let mut m = Marquee::default();
    let mut s = Selection::new();
    s.select_all(visible.len());
    assert!(m.press(&rows, AREA, (30., 21.), false, Mods::default(), &s));
    assert!(m.drag.source().is_none());
    assert!(m.drag(&rows, AREA, (120., 110.)));
    assert!(m.drag.source().unwrap().base.ranges().is_empty());
    let units: Vec<_> = m
        .preview()
        .unwrap()
        .iter()
        .map(|i| &visible[i])
        .filter(|r| !r.expanded)
        .map(|r| r.id)
        .collect();
    assert_eq!(units, [3, 2]);
}

#[test]
fn the_timer_extends_a_stationary_drag_then_stops_at_the_end() {
    let mut rows = Rows::new(20., 100., 8);
    let mut m = Marquee::default();
    let clock = ManualClock::new();
    assert!(m.press(
        &rows,
        AREA,
        (180., 30.),
        false,
        Mods::default(),
        &Selection::new()
    ));
    assert!(!m.tick(&mut rows, AREA, clock.now()));
    assert!(m.drag(&rows, AREA, (170., 300.)));
    assert_eq!(m.preview().unwrap().len(), 5);
    for _ in 0..30 {
        if !m.tick(&mut rows, AREA, clock.now()) {
            break;
        }
        clock.advance_ms(16);
    }
    assert_eq!(rows.scroll, 60.);
    assert_eq!(m.preview().unwrap().len(), 8);
    assert!(!m.tick(&mut rows, AREA, clock.now()));
}

#[test]
fn odd_sizes_and_empty_lists_do_not_invent_rows() {
    for h in [f32::NAN, f32::INFINITY, 0., -1., f32::MIN_POSITIVE, 20.] {
        let rows = Rows::new(h, 100., 0);
        let mut m = Marquee::default();
        let mut s = Selection::new();
        if m.press(&rows, AREA, (25., 30.), false, Mods::default(), &s) {
            assert!(m.drag(&rows, AREA, (60., 30.)));
            assert!(!m.drag(&rows, AREA, (60., f32::NAN)));
            assert!(m.release(&mut s));
            assert!(s.is_empty());
        }
    }
}

fn render(pal: &Palette, scale: f32, active: bool) -> Bitmap {
    let mut bmp = Bitmap::new((220. * scale) as u32, (140. * scale) as u32);
    bmp.clear(pal.page);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, scale);
    let mut rows = Rows::new(20., 100., 20);
    let mut m = Marquee::default();
    m.press(
        &rows,
        AREA,
        (160., 30.),
        false,
        Mods::default(),
        &Selection::new(),
    );
    rows.scroll = 40.;
    if active {
        m.drag(&rows, AREA, (60., 90.));
        for i in m.preview().unwrap().iter() {
            let row = rows.rect(AREA, i);
            if row.y >= AREA.y {
                p.rbox(row, 4., pal.on);
                if Some(i) == m.preview().unwrap().cursor() {
                    p.outline(row, 4., pal.accent);
                }
            }
        }
    }
    draw_marquee(&mut p, pal, &rows, AREA, &m);
    bmp
}

#[test]
fn the_accent_edge_and_wash_are_clipped_without_a_false_edge_at_the_top() {
    for pal in [LIGHT, DARK] {
        for scale in [1., 1.5] {
            let bmp = render(&pal, scale, true);
            let pixel = |x: f32, y: f32| -> Rgb {
                let i = 4 * ((y * scale) as usize * bmp.width as usize + (x * scale) as usize);
                [bmp.pixels[i + 2], bmp.pixels[i + 1], bmp.pixels[i]]
            };
            assert_eq!(pixel(60., 30.), pal.accent);
            assert_eq!(pixel(60., 18.), pal.page);
            assert_eq!(pixel(50., 30.), pal.on);
            assert_ne!(pixel(100., 30.), pal.on);
            assert_ne!(pixel(100., 30.), pal.accent);
            assert_eq!(pixel(100., 20.), pixel(100., 30.));
            let idle = render(&pal, scale, false);
            let mut blank = idle.clone();
            blank.clear(pal.page);
            assert_eq!(idle.pixels, blank.pixels);
        }
    }
}

#[test]
#[ignore = "visual inspection"]
fn marquee_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    for (name, pal) in [("light", LIGHT), ("dark", DARK)] {
        for scale in [1., 1.5] {
            render(&pal, scale, true)
                .write_png(&out.join(format!("marquee-{name}-{scale}.png")))
                .unwrap();
        }
    }
}

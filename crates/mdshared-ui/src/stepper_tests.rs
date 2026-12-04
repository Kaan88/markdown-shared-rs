use super::*;
use crate::anim::{Clock, ManualClock, Policy};
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const PALETTES: [&Palette; 4] = [&LIGHT, &DARK, &HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK];
const ALL: [State; 7] = [
    State::Done,
    State::Busy,
    State::Current,
    State::Pending,
    State::Warning,
    State::Failed,
    State::Skipped,
];

fn bg(pal: &Palette) -> [u8; 3] {
    pal.page
}

fn render(pal: &Palette, scale: f32, w: f32, h: f32, f: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new((w * scale).ceil() as u32, (h * scale).ceil() as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, w, h), bg(pal));
        f(&mut p);
    }
    bmp
}

fn at(bmp: &Bitmap, x: f32, y: f32) -> [u8; 3] {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]]
}

fn near(a: [u8; 3], b: [u8; 3]) -> i32 {
    (0..3)
        .map(|i| (i32::from(a[i]) - i32::from(b[i])).abs())
        .sum()
}

/// Whether a pixel within one device pixel of the logical point is within `tol` of `c`.
fn has(bmp: &Bitmap, scale: f32, x: f32, y: f32, c: [u8; 3], tol: i32) -> bool {
    let (px, py) = ((x * scale) as i32, (y * scale) as i32);
    (-1..=1).any(|dy| {
        (-1..=1).any(|dx| {
            let (qx, qy) = (px + dx, py + dy);
            qx >= 0
                && qy >= 0
                && (qx as u32) < bmp.width
                && (qy as u32) < bmp.height
                && near(at(bmp, qx as f32, qy as f32), c) <= tol
        })
    })
}

/// The point on a mark's ring at `turns` clockwise from the top.
fn on_ring(m: Rect, turns: f32) -> (f32, f32) {
    let a = turns * std::f32::consts::TAU;
    (m.cx() + RING_R * a.sin(), m.cy() - RING_R * a.cos())
}

/// A single mark with no text: a layout of one column.
fn one(state: State, glyph: Option<&'static str>) -> (Layout, [Step<'static>; 1]) {
    let mut s = Step::new("", state);
    s.glyph = glyph;
    (layout(Rect::new(0.0, 0.0, 80.0, 0.0), &[0.0]), [s])
}

fn mask(pal: &Palette, scale: f32, state: State, g: Option<&'static str>) -> Vec<bool> {
    let (l, steps) = one(state, g);
    let bmp = render(pal, scale, 80.0, 94.0, |p| {
        draw(p, pal, &l, &steps, Look::default());
    });
    bmp.pixels
        .chunks(4)
        .map(|px| [px[2], px[1], px[0]] != bg(pal))
        .collect()
}

fn six(state: [State; 6]) -> Vec<Step<'static>> {
    let names = [
        ("Recorded", glyph::SAVE),
        ("Installer data", glyph::BOX),
        ("Uninstaller running", glyph::PLAY),
        ("Checked gone", glyph::VIEW),
        ("Leftovers", glyph::SEARCH),
        ("Review", glyph::SHIELD),
    ];
    names
        .iter()
        .zip(state)
        .map(|(&(n, g), s)| Step::new(n, s).glyph(g).detail("detail"))
        .collect()
}

const WIDTHS: [f32; 6] = [70.0, 84.0, 120.0, 96.0, 62.0, 48.0];

// ---- layout -------------------------------------------------------------------------------

#[test]
fn six_steps_wrap_into_two_rows_of_three_at_684_and_stay_in_one_row_at_900() {
    let narrow = layout(Rect::new(0.0, 0.0, 684.0, 0.0), &WIDTHS);
    assert_eq!(
        (narrow.len(), narrow.rows(), narrow.height()),
        (6, 2, 2.0 * ROW_H)
    );
    assert_eq!(narrow.column(3).unwrap().x, narrow.column(0).unwrap().x);
    assert_eq!(narrow.column(3).unwrap().y, ROW_H);
    let wide = layout(Rect::new(0.0, 0.0, 900.0, 0.0), &WIDTHS);
    assert_eq!((wide.rows(), wide.height()), (1, ROW_H));
    // The rule itself: 684 / 6 = 114 < 120 + 16 wraps; 900 / 6 = 150 >= 136 does not.
    let exact = layout(Rect::new(0.0, 0.0, 6.0 * (120.0 + 2.0 * PAD), 0.0), &WIDTHS);
    assert_eq!(exact.rows(), 1);
    let short = layout(
        Rect::new(0.0, 0.0, 6.0 * (120.0 + 2.0 * PAD) - 0.5, 0.0),
        &WIDTHS,
    );
    assert_eq!(short.rows(), 2);
}

#[test]
fn the_columns_tile_the_area_and_never_overlap() {
    for (w, widths) in [
        (684.0, &WIDTHS[..]),
        (900.0, &WIDTHS[..]),
        (333.3, &WIDTHS[..5]),
        (1000.0, &WIDTHS[..1]),
        (57.7, &WIDTHS[..]),
    ] {
        let l = layout(Rect::new(13.5, 7.0, w, 0.0), widths);
        for row in 0..l.rows() {
            let cols: Vec<Rect> = (0..l.len())
                .filter_map(|i| l.column(i))
                .filter(|c| c.y == 7.0 + row as f32 * ROW_H)
                .collect();
            assert_eq!(cols[0].x, 13.5);
            let first_row = (0..l.len())
                .filter(|&i| l.column(i).unwrap().y == 7.0)
                .count();
            let full = cols.len() == first_row;
            let total: f32 = cols.iter().map(|c| c.w).sum();
            if full {
                assert!((total - w).abs() < 0.01, "{total} vs {w}");
                assert!((cols.last().unwrap().right() - (13.5 + w)).abs() < 0.001);
            } else {
                // A last row with fewer steps stops short, on the same grid.
                assert!(total < w);
            }
            for pair in cols.windows(2) {
                assert_eq!(
                    pair[0].right(),
                    pair[1].x,
                    "each starts where the last ends"
                );
            }
        }
    }
}

#[test]
fn five_steps_are_three_and_two_and_one_step_takes_the_whole_width() {
    let l = layout(Rect::new(0.0, 0.0, 300.0, 0.0), &[90.0; 5]);
    assert_eq!(l.rows(), 2);
    let on_top = (0..5).filter(|&i| l.column(i).unwrap().y == 0.0).count();
    assert_eq!(on_top, 3);
    // Row 2 sits on the same grid, left-aligned.
    assert_eq!(l.column(3).unwrap(), Rect::new(0.0, ROW_H, 100.0, ROW_H));
    assert_eq!(l.column(4).unwrap(), Rect::new(100.0, ROW_H, 100.0, ROW_H));
    let l = layout(Rect::new(5.0, 6.0, 400.0, 0.0), &[500.0]);
    assert_eq!(
        (l.rows(), l.column(0)),
        (1, Some(Rect::new(5.0, 6.0, 400.0, ROW_H)))
    );
    // Two steps too wide for a row make two rows of one.
    let l = layout(Rect::new(0.0, 0.0, 100.0, 0.0), &[90.0, 90.0]);
    assert_eq!((l.rows(), l.column(1).unwrap().y), (2, ROW_H));
}

#[test]
fn nonsense_areas_and_widths_give_nothing_drawn_and_never_panic() {
    let none = layout(Rect::new(0.0, 0.0, 500.0, 0.0), &[]);
    assert_eq!((none.len(), none.rows(), none.height()), (0, 0, 0.0));
    assert!(none.is_empty() && none.column(0).is_none() && none.mark(0).is_none());
    for area in [
        Rect::new(0.0, 0.0, f32::NAN, 0.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 0.0),
        Rect::new(f32::NAN, 0.0, 100.0, 0.0),
        Rect::new(0.0, f32::NEG_INFINITY, 100.0, 0.0),
        Rect::new(0.0, 0.0, -5.0, 0.0),
        Rect::new(0.0, 0.0, 0.0, 0.0),
    ] {
        let l = layout(area, &WIDTHS);
        assert_eq!((l.len(), l.height()), (6, 0.0));
        for i in 0..8 {
            assert!(l.column(i).is_none() && l.mark(i).is_none() && l.connector(i).is_none());
        }
        let steps = six([State::Busy; 6]);
        assert_eq!(damage(&l, &steps), None);
        render(&LIGHT, 1.0, 50.0, 50.0, |p| {
            draw(p, &LIGHT, &l, &steps, Look::default())
        });
    }
    // NaN widths count as 0; an infinite one forces the second row; negative ones count as 0.
    let l = layout(
        Rect::new(0.0, 0.0, 600.0, 0.0),
        &[f32::NAN, -4.0, f32::NEG_INFINITY],
    );
    assert_eq!(l.rows(), 1);
    let l = layout(
        Rect::new(0.0, 0.0, 600.0, 0.0),
        &[10.0, f32::INFINITY, 10.0],
    );
    assert_eq!(l.rows(), 2);
    // More steps than the layout has, fewer, and a phase that is not a number.
    let l = layout(Rect::new(0.0, 0.0, 600.0, 0.0), &WIDTHS[..3]);
    for steps in [
        six([State::Busy; 6]),
        six([State::Busy; 6])[..1].to_vec(),
        vec![],
    ] {
        for phase in [
            None,
            Some(f32::NAN),
            Some(f32::INFINITY),
            Some(-7.3),
            Some(1e30),
        ] {
            render(&LIGHT, 1.0, 600.0, 100.0, |p| {
                draw_at(p, &LIGHT, &l, &steps, Look::default(), phase);
            });
        }
    }
}

#[test]
fn a_mark_is_square_and_centred_and_the_connector_runs_between_the_insets() {
    let l = layout(Rect::new(0.0, 0.0, 600.0, 0.0), &[50.0; 3]);
    let (m0, m1) = (l.mark(0).unwrap(), l.mark(1).unwrap());
    assert_eq!((m0.w, m0.h, m0.cx(), m0.y), (MARK, MARK, 100.0, 12.0));
    let c = l.connector(1).unwrap();
    assert_eq!(
        (c.x, c.right(), c.h),
        (m0.cx() + LINE_INSET, m1.cx() - LINE_INSET, LINE)
    );
    assert_eq!(c.cy(), m0.cy());
}

#[test]
fn the_connector_is_missing_for_the_first_step_the_first_of_row_two_and_narrow_columns() {
    let wide = layout(Rect::new(0.0, 0.0, 900.0, 0.0), &WIDTHS);
    assert!(wide.connector(0).is_none() && wide.connector(1).is_some());
    let wrapped = layout(Rect::new(0.0, 0.0, 684.0, 0.0), &WIDTHS);
    assert!(
        wrapped.connector(3).is_none(),
        "the first of the second row"
    );
    assert!(wrapped.connector(2).is_some() && wrapped.connector(4).is_some());
    assert!(wide.connector(99).is_none());
    // Centres 44 px apart leave no line; just over leaves one.
    let tight = layout(Rect::new(0.0, 0.0, 88.0, 0.0), &[0.0, 0.0]);
    assert!(tight.connector(1).is_none());
    let loose = layout(Rect::new(0.0, 0.0, 88.2, 0.0), &[0.0, 0.0]);
    assert!(loose.connector(1).is_some());
}

#[test]
fn damage_is_the_busy_marks_one_pixel_larger_and_nothing_without_one() {
    let l = layout(Rect::new(0.0, 0.0, 900.0, 0.0), &WIDTHS);
    let mut states = [State::Done; 6];
    assert_eq!(damage(&l, &six(states)), None);
    states[2] = State::Busy;
    let m = l.mark(2).unwrap();
    assert_eq!(
        damage(&l, &six(states)),
        Some(Rect::new(m.x - 1.0, m.y - 1.0, MARK + 2.0, MARK + 2.0))
    );
    states[4] = State::Busy;
    let d = damage(&l, &six(states)).unwrap();
    assert_eq!(
        (d.x, d.right()),
        (m.x - 1.0, l.mark(4).unwrap().right() + 1.0)
    );
    // Current does not turn, so it is not damage.
    states = [State::Current; 6];
    assert_eq!(damage(&l, &six(states)), None);
}

// ---- states, words ------------------------------------------------------------------------

#[test]
fn only_busy_and_current_are_current_and_only_pending_is_not_reached() {
    for s in ALL {
        assert_eq!(s.is_current(), matches!(s, State::Busy | State::Current));
        assert_eq!(s.reached(), s != State::Pending);
    }
}

#[test]
fn a_step_is_built_with_new_and_its_builders() {
    let s = Step::new("A", State::Done);
    assert_eq!(
        (s.label, s.detail, s.glyph, s.state),
        ("A", "", None, State::Done)
    );
    let s = s.detail("d").glyph(glyph::PLAY);
    assert_eq!((s.detail, s.glyph), ("d", Some(glyph::PLAY)));
    assert_eq!(
        Look::new(true),
        Look {
            high_contrast: true
        }
    );
    assert!(!Look::default().high_contrast);
}

#[test]
fn the_words_are_english_by_default_and_each_can_be_replaced() {
    let w = Words::default();
    assert_eq!(w, Words::ENGLISH);
    let said: Vec<&str> = ALL.iter().map(|&s| w.word(s)).collect();
    assert_eq!(
        said,
        [
            "done",
            "in progress",
            "your turn",
            "pending",
            "done, with a warning",
            "failed",
            "skipped"
        ]
    );
    let mine = Words::ENGLISH
        .done("fertig")
        .busy("läuft")
        .current("dran")
        .pending("offen")
        .warning("mit Warnung")
        .failed("Fehler")
        .skipped(String::from("übersprungen"));
    let said: Vec<&str> = ALL.iter().map(|&s| mine.word(s)).collect();
    assert_eq!(
        said,
        [
            "fertig",
            "läuft",
            "dran",
            "offen",
            "mit Warnung",
            "Fehler",
            "übersprungen"
        ]
    );
    assert_eq!(Words::ENGLISH.sub_line(State::Pending), "Pending");
    assert_eq!(
        Words::ENGLISH.sub_line(State::Warning),
        "Done, with a warning"
    );
    assert_eq!(mine.sub_line(State::Skipped), "Übersprungen");
    assert_eq!(Words::ENGLISH.pending("").sub_line(State::Pending), "");
}

#[test]
fn an_item_reads_its_label_and_its_state_and_not_its_place() {
    let w = Words::ENGLISH;
    assert_eq!(
        item_label(&Step::new("Uninstaller running", State::Busy), &w),
        "Uninstaller running, in progress"
    );
    assert_eq!(
        item_label(&Step::new("Review", State::Current), &w),
        "Review, your turn"
    );
    assert_eq!(item_label(&Step::new("", State::Failed), &w), "failed");
    assert!(!item_label(&Step::new("A", State::Done).detail("x of y"), &w).contains("of"));
}

#[test]
fn the_status_is_the_current_step_then_the_first_failed_then_the_last_reached() {
    let w = Words::ENGLISH;
    let s = |states: [State; 4]| {
        let steps: Vec<Step> = ["a", "b", "c", "d"]
            .iter()
            .zip(states)
            .map(|(n, st)| Step::new(n, st))
            .collect();
        status_text(&steps, &w)
    };
    use State::*;
    assert_eq!(
        s([Done, Failed, Busy, Pending]).as_deref(),
        Some("c, in progress")
    );
    assert_eq!(
        s([Done, Current, Busy, Pending]).as_deref(),
        Some("b, your turn")
    );
    assert_eq!(
        s([Done, Failed, Skipped, Failed]).as_deref(),
        Some("b, failed")
    );
    assert_eq!(
        s([Done, Done, Warning, Pending]).as_deref(),
        Some("c, done, with a warning")
    );
    assert_eq!(s([Done, Done, Done, Done]).as_deref(), Some("d, done"));
    assert_eq!(s([Pending; 4]), None);
    assert_eq!(status_text(&[], &w), None);
    // The detail does not change it: a ticking elapsed time announces nothing.
    let a = [Step::new("x", Busy).detail("00:01")];
    let b = [Step::new("x", Busy).detail("00:02")];
    assert_eq!(status_text(&a, &w), status_text(&b, &w));
}

// ---- drawing ------------------------------------------------------------------------------

#[test]
fn the_seven_states_have_seven_different_shapes_in_every_palette_and_scale() {
    for pal in PALETTES {
        for scale in [1.0, 1.5] {
            let masks: Vec<Vec<bool>> = ALL
                .iter()
                .map(|&s| mask(pal, scale, s, Some(glyph::PLAY)))
                .collect();
            for (i, m) in masks.iter().enumerate() {
                assert!(m.iter().any(|&b| b), "{:?} draws something", ALL[i]);
                for (j, n) in masks.iter().enumerate().skip(i + 1) {
                    assert_ne!(m, n, "{:?} and {:?} look alike", ALL[i], ALL[j]);
                }
            }
        }
    }
}

#[test]
fn a_step_without_a_glyph_shows_its_number_and_the_numbers_differ() {
    let steps = [
        Step::new("", State::Pending),
        Step::new("", State::Pending),
        Step::new("", State::Pending).glyph(glyph::PLAY),
    ];
    let l = layout(Rect::new(0.0, 0.0, 300.0, 0.0), &[0.0; 3]);
    let bmp = render(&LIGHT, 1.0, 300.0, 94.0, |p| {
        draw(p, &LIGHT, &l, &steps, Look::default())
    });
    let cut = |i: usize| -> Vec<[u8; 3]> {
        let m = l.mark(i).unwrap();
        let mut v = Vec::new();
        for y in (m.y as usize + 8)..(m.bottom() as usize - 8) {
            for x in (m.x as usize + 8)..(m.right() as usize - 8) {
                v.push(at(&bmp, x as f32, y as f32));
            }
        }
        v
    };
    let plain: Vec<[u8; 3]> = vec![bg(&LIGHT); cut(0).len()];
    assert_ne!(cut(0), plain, "the 1 has ink");
    assert_ne!(cut(1), plain, "the 2 has ink");
    assert_ne!(cut(0), cut(1), "a 1 is not a 2");
    assert_ne!(cut(0), cut(2), "a glyph is not a number");
}

#[test]
fn the_still_busy_ring_has_its_gap_at_three_oclock_and_a_current_ring_is_whole() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let l = layout(Rect::new(0.0, 0.0, 300.0, 0.0), &[0.0; 4]);
            let steps = [
                Step::new("", State::Busy),
                Step::new("", State::Current),
                Step::new("", State::Pending),
                Step::new("", State::Skipped),
            ];
            let bmp = render(pal, scale, 300.0, 94.0, |p| {
                draw(p, pal, &l, &steps, Look::default());
            });
            let (gap, body) = (
                on_ring(l.mark(0).unwrap(), 0.25),
                on_ring(l.mark(0).unwrap(), 0.875),
            );
            assert!(
                has(&bmp, scale, body.0, body.1, pal.accent, 30),
                "ring at 0.875"
            );
            assert!(
                !has(&bmp, scale, gap.0, gap.1, pal.accent, 120),
                "no accent in the gap"
            );
            let m = l.mark(1).unwrap();
            let (x, y) = on_ring(m, 0.25);
            assert!(
                has(&bmp, scale, x, y, pal.accent, 30),
                "current is whole at 3 o'clock"
            );
            let (x, y) = on_ring(m, 0.875);
            assert!(has(&bmp, scale, x, y, pal.accent, 30));
            let m = l.mark(2).unwrap();
            let (x, y) = on_ring(m, 0.875);
            assert!(
                has(&bmp, scale, x, y, pal.faint, 30),
                "pending is the quiet ring"
            );
            let (x, y) = on_ring(m, 0.25);
            assert!(has(&bmp, scale, x, y, pal.faint, 30), "all round");
        }
    }
}

#[test]
fn a_turned_ring_moves_its_gap_clockwise_by_the_phase() {
    let l = layout(Rect::new(0.0, 0.0, 100.0, 0.0), &[0.0]);
    let steps = [Step::new("", State::Busy)];
    let bmp = render(&LIGHT, 1.0, 100.0, 94.0, |p| {
        draw_at(p, &LIGHT, &l, &steps, Look::default(), Some(0.5));
    });
    let m = l.mark(0).unwrap();
    // A half turn: the gap is now at nine o'clock, and three o'clock is ring.
    let (x, y) = on_ring(m, 0.75);
    assert!(!has(&bmp, 1.0, x, y, LIGHT.accent, 120));
    let (x, y) = on_ring(m, 0.25);
    assert!(has(&bmp, 1.0, x, y, LIGHT.accent, 30));
}

#[test]
fn done_failed_and_warning_are_discs_in_the_severity_inks_and_rings_in_high_contrast() {
    for (state, sev) in [
        (State::Done, Severity::Success),
        (State::Failed, Severity::Error),
        (State::Warning, Severity::Warning),
    ] {
        for pal in PALETTES {
            let hc = pal == &HIGH_CONTRAST_LIGHT || pal == &HIGH_CONTRAST_DARK;
            let ink = severity_colors_in(sev, pal, hc).ink;
            let (l, steps) = one(state, None);
            let bmp = render(pal, 1.0, 80.0, 94.0, |p| {
                draw(p, pal, &l, &steps, Look::default())
            });
            let m = l.mark(0).unwrap();
            // The edge of the mark is always in the ink; the middle (beside the glyph's
            // strokes) is a fill only off high contrast.
            let edge = (m.cx() + 15.0, m.cy());
            assert!(has(&bmp, 1.0, edge.0, edge.1, ink, 30), "{state:?}");
            let inner = (m.cx() - 10.0, m.cy() + 4.0);
            assert_eq!(
                has(&bmp, 1.0, inner.0, inner.1, ink, 30),
                !hc,
                "{state:?} fill, hc {hc}"
            );
        }
    }
    // The flag does the same to a palette that is not a high-contrast one.
    let (l, steps) = one(State::Done, None);
    let ink = severity_colors_in(Severity::Success, &LIGHT, true).ink;
    let bmp = render(&LIGHT, 1.0, 80.0, 94.0, |p| {
        draw(p, &LIGHT, &l, &steps, Look::new(true))
    });
    let m = l.mark(0).unwrap();
    assert!(has(&bmp, 1.0, m.cx() + 15.0, m.cy(), ink, 30));
    assert!(!has(&bmp, 1.0, m.cx() - 10.0, m.cy() + 4.0, ink, 30));
}

#[test]
fn high_contrast_draws_the_busy_ring_and_the_current_label_in_the_text_colour() {
    for pal in [&HIGH_CONTRAST_LIGHT, &HIGH_CONTRAST_DARK] {
        let l = layout(Rect::new(0.0, 0.0, 100.0, 0.0), &[0.0]);
        let steps = [Step::new("", State::Busy)];
        let bmp = render(pal, 1.0, 100.0, 94.0, |p| {
            draw(p, pal, &l, &steps, Look::default())
        });
        let (x, y) = on_ring(l.mark(0).unwrap(), 0.875);
        assert!(has(&bmp, 1.0, x, y, pal.text, 200));
    }
}

#[test]
fn the_connector_is_in_the_success_ink_once_the_step_is_reached_and_in_the_line_colour_before() {
    for pal in [&LIGHT, &DARK] {
        let l = layout(Rect::new(0.0, 0.0, 600.0, 0.0), &[10.0; 3]);
        let steps = [
            Step::new("", State::Done),
            Step::new("", State::Current),
            Step::new("", State::Pending),
        ];
        let bmp = render(pal, 1.0, 600.0, 94.0, |p| {
            draw(p, pal, &l, &steps, Look::default())
        });
        let ok = severity_colors_in(Severity::Success, pal, false).ink;
        for (i, want) in [(1, ok), (2, pal.line)] {
            let c = l.connector(i).unwrap();
            assert_eq!(
                at(&bmp, c.cx().floor(), c.cy().floor()),
                want,
                "into step {i}"
            );
            assert_eq!(
                at(&bmp, c.cx().floor(), c.cy().floor() - 1.0),
                want,
                "two px thick"
            );
        }
        assert_eq!(l.connector(0), None);
    }
}

#[test]
fn a_long_label_stays_inside_its_column() {
    let long = "W".repeat(300);
    let detail = "d".repeat(300);
    for scale in [1.0, 1.5] {
        for pal in [&LIGHT, &DARK] {
            let steps = [Step::new(&long, State::Pending).detail(&detail)];
            let l = layout(Rect::new(100.0, 0.0, 100.0, 0.0), &[400.0]);
            let col = l.column(0).unwrap();
            let bmp = render(pal, scale, 300.0, 94.0, |p| {
                draw(p, pal, &l, &steps, Look::default());
            });
            let mut inside = 0;
            for y in
                ((col.y + LABEL_AT) * scale) as u32..((col.y + DETAIL_AT + DETAIL_H) * scale) as u32
            {
                for x in 0..bmp.width {
                    let px = at(&bmp, x as f32, y as f32);
                    let logical = x as f32 / scale;
                    if px != bg(pal) {
                        assert!(
                            logical >= col.x + PAD - 1.0 && logical < col.right() - PAD + 1.0,
                            "ink at {logical}"
                        );
                        inside += 1;
                    }
                }
            }
            assert!(inside > 20, "the elided text is there");
        }
    }
}

#[test]
fn the_current_label_is_in_the_accent_and_the_others_in_the_text_colour() {
    let l = layout(Rect::new(0.0, 0.0, 400.0, 0.0), &[50.0, 50.0]);
    let steps = [
        Step::new("MMMM", State::Busy),
        Step::new("MMMM", State::Done),
    ];
    let bmp = render(&LIGHT, 1.0, 400.0, 94.0, |p| {
        draw(p, &LIGHT, &l, &steps, Look::default())
    });
    let band = |i: usize, c: [u8; 3]| {
        let col = l.column(i).unwrap();
        (col.x as u32..col.right() as u32).any(|x| {
            ((col.y + LABEL_AT) as u32..(col.y + LABEL_AT + LABEL_H) as u32)
                .any(|y| near(at(&bmp, x as f32, y as f32), c) < 40)
        })
    };
    assert!(band(0, LIGHT.accent) && !band(0, LIGHT.text));
    assert!(band(1, LIGHT.text) && !band(1, LIGHT.accent));
}

// ---- motion -------------------------------------------------------------------------------

fn frame(anim: &mut Animator, pal: &Palette, l: &Layout, steps: &[Step]) -> (Bitmap, bool) {
    let bmp = render(pal, 1.0, 900.0, 94.0, |p| {
        draw_animated(p, pal, anim, "strip", l, steps, Look::default());
    });
    (bmp, anim.end_frame().is_some())
}

#[test]
fn reduced_motion_draws_exactly_what_draw_draws_and_asks_for_no_frame() {
    for pal in PALETTES {
        let l = layout(Rect::new(0.0, 0.0, 900.0, 0.0), &WIDTHS);
        let steps = six([
            State::Done,
            State::Done,
            State::Busy,
            State::Pending,
            State::Pending,
            State::Pending,
        ]);
        let still = render(pal, 1.0, 900.0, 94.0, |p| {
            draw(p, pal, &l, &steps, Look::default())
        });
        let clock = ManualClock::new();
        for how in 0..2 {
            let mut anim = Animator::new();
            if how == 0 {
                anim.set_policy(Policy::Never);
            } else {
                anim.set_system_reduced(true);
            }
            anim.begin_frame(clock.now());
            let (bmp, more) = frame(&mut anim, pal, &l, &steps);
            assert!(
                bmp.pixels == still.pixels,
                "reduced motion is the still picture"
            );
            assert!(!more, "and asks for no frame");
        }
    }
}

#[test]
fn with_no_busy_step_nothing_is_asked_for_even_when_motion_is_on() {
    let l = layout(Rect::new(0.0, 0.0, 900.0, 0.0), &WIDTHS);
    let steps = six([
        State::Done,
        State::Done,
        State::Current,
        State::Pending,
        State::Failed,
        State::Skipped,
    ]);
    let still = render(&LIGHT, 1.0, 900.0, 94.0, |p| {
        draw(p, &LIGHT, &l, &steps, Look::default())
    });
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    anim.set_policy(Policy::Always);
    anim.begin_frame(clock.now());
    let (bmp, more) = frame(&mut anim, &LIGHT, &l, &steps);
    assert!(bmp.pixels == still.pixels && !more);
}

#[test]
fn a_busy_ring_turns_under_motion_and_only_inside_the_damage() {
    for pal in [&LIGHT, &DARK] {
        let l = layout(Rect::new(0.0, 0.0, 900.0, 0.0), &WIDTHS);
        let steps = six([
            State::Done,
            State::Done,
            State::Busy,
            State::Pending,
            State::Pending,
            State::Pending,
        ]);
        let clock = ManualClock::new();
        let mut anim = Animator::new();
        anim.set_policy(Policy::Always);
        anim.set_max_step(Duration::from_secs(2));
        anim.begin_frame(clock.now());
        let (first, more) = frame(&mut anim, pal, &l, &steps);
        assert!(more, "a busy ring asks for the next frame");
        clock.advance(TURN / 4);
        anim.begin_frame(clock.now());
        let (second, more) = frame(&mut anim, pal, &l, &steps);
        assert!(more);
        assert!(first.pixels != second.pixels, "the ring moved");
        let d = damage(&l, &steps).unwrap();
        for y in 0..first.height {
            for x in 0..first.width {
                if d.contains(x as f32 + 0.5, y as f32 + 0.5) {
                    continue;
                }
                assert_eq!(
                    at(&first, x as f32, y as f32),
                    at(&second, x as f32, y as f32)
                );
            }
        }
        // A whole turn on is the picture of the start.
        clock.advance(TURN * 3 / 4);
        anim.begin_frame(clock.now());
        let (third, _) = frame(&mut anim, pal, &l, &steps);
        assert!(third.pixels == first.pixels);
    }
}

#[test]
fn a_phase_that_is_not_a_number_draws_the_still_ring_and_whole_turns_are_the_same_picture() {
    let l = layout(Rect::new(0.0, 0.0, 900.0, 0.0), &WIDTHS);
    let steps = six([State::Busy; 6]);
    let at_phase = |ph: Option<f32>| {
        render(&LIGHT, 1.0, 900.0, 94.0, |p| {
            draw_at(p, &LIGHT, &l, &steps, Look::default(), ph);
        })
        .pixels
    };
    let still = at_phase(None);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(at_phase(Some(bad)) == still);
    }
    assert!(
        at_phase(Some(0.0)) == still
            && at_phase(Some(1.0)) == still
            && at_phase(Some(3.0)) == still
    );
    assert!(at_phase(Some(0.3)) != still);
}

// ---- accessibility ------------------------------------------------------------------------

#[cfg(feature = "a11y")]
mod uia {
    use super::*;
    use crate::a11y::{self, Tree, id, item_id, window};
    use accesskit::{Action, Live, Role, TreeUpdate};

    fn node(u: &TreeUpdate, n: accesskit::NodeId) -> &accesskit::Node {
        &u.nodes.iter().find(|(i, _)| *i == n).expect("the node").1
    }

    fn steps<'a>() -> Vec<Step<'a>> {
        six([
            State::Done,
            State::Done,
            State::Busy,
            State::Pending,
            State::Pending,
            State::Pending,
        ])
    }

    #[test]
    fn the_strip_is_a_list_of_six_items_that_say_their_place_and_state() {
        let l = layout(Rect::new(10.0, 20.0, 684.0, 0.0), &WIDTHS);
        let mut steps = steps();
        steps[5].state = State::Current;
        let mut tree = Tree::new(id("W"));
        tree.begin();
        let area = Some(Rect::new(10.0, 20.0, 684.0, l.height()));
        let list = accessibility(
            &mut tree,
            "Progress",
            "Pipeline",
            area,
            &l,
            &steps,
            &Words::ENGLISH,
        );
        tree.add(tree.root(), window("W", 1.0, vec![list]));
        let u = tree.end(tree.root());
        let ln = node(&u, list);
        assert_eq!(ln.role(), Role::List);
        assert_eq!((ln.size_of_set(), ln.label()), (Some(6), Some("Progress")));
        assert_eq!(ln.children().len(), 6);
        for i in 0..6 {
            let it = node(&u, item_id(list, i));
            assert_eq!(it.role(), Role::ListItem);
            assert_eq!(it.position_in_set(), Some(i));
            assert_eq!(it.author_id(), Some(format!("Pipeline_{i}").as_str()));
            assert!(!it.supports_action(Action::Click) && !it.supports_action(Action::Focus));
            let col = l.column(i).unwrap();
            let b = it.bounds().expect("bounds");
            assert_eq!(
                (b.x0 as f32, b.y0 as f32, b.x1 as f32, b.y1 as f32),
                (col.x, col.y, col.right(), col.bottom())
            );
        }
        assert_eq!(
            node(&u, item_id(list, 2)).label(),
            Some("Uninstaller running, in progress")
        );
        assert_eq!(
            node(&u, item_id(list, 5)).label(),
            Some("Review, your turn")
        );
        assert_eq!(node(&u, item_id(list, 0)).description(), Some("detail"));
    }

    #[test]
    fn a_detail_is_the_description_so_the_name_holds_still_while_it_ticks() {
        let l = layout(Rect::new(0.0, 0.0, 900.0, 0.0), &WIDTHS);
        let build = |detail: &'static str| {
            let steps = [
                Step::new("Uninstaller", State::Busy).detail(detail),
                Step::new("Next", State::Pending),
            ];
            let mut tree = Tree::new(id("W"));
            tree.begin();
            let list = accessibility(&mut tree, "", "P", None, &l, &steps, &Words::ENGLISH);
            tree.add(tree.root(), window("W", 1.0, vec![list]));
            let u = tree.end(tree.root());
            let it = node(&u, item_id(list, 0));
            (
                it.label().map(String::from),
                it.description().map(String::from),
            )
        };
        let (a, b) = (build("00:01 elapsed"), build("00:02 elapsed"));
        assert_eq!(a.0, b.0);
        assert_ne!(a.1, b.1);
        // A step with no detail has no description.
        let steps = [Step::new("A", State::Done)];
        let mut tree = Tree::new(id("W"));
        tree.begin();
        let list = accessibility(&mut tree, "", "P", None, &l, &steps, &Words::ENGLISH);
        tree.add(tree.root(), window("W", 1.0, vec![list]));
        let u = tree.end(tree.root());
        assert_eq!(node(&u, item_id(list, 0)).description(), None);
        assert!(node(&u, item_id(list, 0)).bounds().is_some());
    }

    #[test]
    fn a_strip_with_no_place_has_items_without_bounds() {
        let l = layout(Rect::new(0.0, 0.0, f32::NAN, 0.0), &WIDTHS);
        let mut tree = Tree::new(id("W"));
        tree.begin();
        let list = accessibility(&mut tree, "", "P", None, &l, &steps(), &Words::ENGLISH);
        tree.add(tree.root(), window("W", 1.0, vec![list]));
        let u = tree.end(tree.root());
        assert!(node(&u, item_id(list, 3)).bounds().is_none());
        assert_eq!(node(&u, list).size_of_set(), Some(6));
    }

    #[test]
    fn the_live_text_is_polite_and_holds_the_value() {
        let n = a11y::live_text(
            "Uninstaller, in progress",
            "Status",
            Rect::new(0.0, 0.0, 1.0, 1.0),
        );
        assert_eq!(n.live(), Some(Live::Polite));
        assert_eq!(n.value(), Some("Uninstaller, in progress"));
        assert_eq!(n.role(), Role::Label);
        assert_eq!(
            a11y::text("x", "T", Rect::new(0.0, 0.0, 1.0, 1.0)).live(),
            None
        );
    }

    #[test]
    fn the_status_node_is_sent_when_it_first_appears_and_when_it_changes_and_not_between() {
        let l = layout(Rect::new(0.0, 0.0, 900.0, 0.0), &WIDTHS);
        let status = id("Status");
        let mut tree = Tree::new(id("W"));
        let mut frames = Vec::new();
        let mut moved = steps();
        for step in [0, 0, 1] {
            if step == 1 {
                moved[2].state = State::Done;
                moved[3].state = State::Busy;
            }
            tree.begin();
            let list = accessibility(&mut tree, "P", "P", None, &l, &moved, &Words::ENGLISH);
            let text = status_text(&moved, &Words::ENGLISH).unwrap();
            tree.add(
                status,
                a11y::live_text(&text, "Status", Rect::new(0.0, 0.0, 1.0, 1.0)),
            );
            tree.add(tree.root(), window("W", 1.0, vec![list, status]));
            frames.push(tree.end(tree.root()));
        }
        assert!(frames[0].nodes.iter().any(|(i, _)| *i == status), "added");
        assert!(
            !frames[1].nodes.iter().any(|(i, _)| *i == status),
            "unchanged: not sent"
        );
        let last = node(&frames[2], status);
        assert_eq!(last.value(), Some("Checked gone, in progress"));
        assert_eq!(last.live(), Some(Live::Polite));
    }
}

// ---- the sheet ----------------------------------------------------------------------------

/// The pictures to look at: Purge's six steps in a few mixes of state, and one of every state,
/// at 900 and 684 px, in the four palettes, at 100% and 150%.
/// `cargo test --release -p mdshared-ui stepper_sheet -- --ignored`, then open the PNGs in
/// `STEPPER_SPECIMEN_DIR` (default `target/specimen`).
#[test]
#[ignore]
fn stepper_sheet() {
    const BOX: &str = "M2 3h12v3H2zM3 6v7h10V6M6.500 8.500h3";
    const SHIELD: &str = "M8 1.8l5.2 1.9v4c0 3.2-2.2 5.5-5.2 6.6-3-1.1-5.2-3.4-5.2-6.6v-4z";
    let out = std::env::var("STEPPER_SPECIMEN_DIR").map_or_else(
        |_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen"),
        std::path::PathBuf::from,
    );
    std::fs::create_dir_all(&out).unwrap();
    let glyphs = [
        glyph::SAVE,
        BOX,
        glyph::PLAY,
        glyph::VIEW,
        glyph::SEARCH,
        SHIELD,
    ];
    let names = [
        "Recorded",
        "Installer data",
        "Uninstaller running",
        "Checked gone",
        "Leftovers",
        "Review",
    ];
    let details = [
        "412 entries read",
        "NSIS · signed",
        "00:18 elapsed",
        "Registration and EXE",
        "Files, registry, tasks",
        "Choose items",
    ];
    let strip = |active: usize, last: State| -> Vec<Step<'static>> {
        (0..6)
            .map(|i| {
                let state = match i.cmp(&active) {
                    std::cmp::Ordering::Less => State::Done,
                    std::cmp::Ordering::Equal => last,
                    std::cmp::Ordering::Greater => State::Pending,
                };
                let mut s = Step::new(names[i], state).glyph(glyphs[i]);
                s.detail = if state == State::Pending {
                    "Pending"
                } else {
                    details[i]
                };
                s
            })
            .collect()
    };
    let every: Vec<Step<'static>> = ALL
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            let mut st = Step::new(
                [
                    "Done", "Busy", "Current", "Pending", "Warning", "Failed", "Skipped",
                ][i],
                s,
            )
            .glyph(glyphs[i % 6]);
            st.detail = if i == 0 { "with detail" } else { "" };
            st
        })
        .collect();
    let numbered: Vec<Step<'static>> = (0..4)
        .map(|i| {
            Step::new(
                ["One", "Two", "Three", "Four"][i],
                [State::Done, State::Busy, State::Pending, State::Pending][i],
            )
        })
        .collect();
    for (pal, name) in [
        (&LIGHT, "light"),
        (&DARK, "dark"),
        (&HIGH_CONTRAST_LIGHT, "hc-light"),
        (&HIGH_CONTRAST_DARK, "hc-dark"),
    ] {
        for (scale, tag) in [(1.0_f32, "100"), (1.5, "150")] {
            let mut gfx = Gfx::new();
            let (w, h) = (920.0_f32, 1400.0_f32);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
                let mut y = 6.0;
                let mut put = |p: &mut Painter, width: f32, steps: &[Step], phase: Option<f32>| {
                    let widths = label_widths(p, steps);
                    let l = layout(Rect::new(10.0, y, width, 0.0), &widths);
                    draw_at(p, pal, &l, steps, Look::default(), phase);
                    y += l.height() + 8.0;
                };
                for width in [900.0, 684.0] {
                    put(&mut p, width, &strip(2, State::Busy), None);
                    put(&mut p, width, &strip(2, State::Busy), Some(0.5));
                    put(&mut p, width, &strip(5, State::Current), None);
                }
                let mut failed = strip(3, State::Failed);
                failed[4].state = State::Skipped;
                put(&mut p, 900.0, &failed, None);
                let mut warn = strip(5, State::Warning);
                warn[0].state = State::Done;
                put(&mut p, 684.0, &warn, None);
                put(&mut p, 900.0, &every, None);
                put(&mut p, 400.0, &numbered, None);
            }
            bmp.write_png(&out.join(format!("stepper-{name}-{tag}.png")))
                .unwrap();
        }
    }
}

//! More tests for the fixes of the outside review of [`crate::press_feedback`]: what the bounds
//! hold, a chip's and a row's layout, a move of whole device pixels, the default drawing in every
//! state, nonsense in, and the sheet of a motion sampled on a clock moved by hand. See
//! `press_feedback_review_tests.rs` for the contrast, shadow and kind-change tests.

use super::review_tests::{BUTTON_KINDS, KINDS, Rig, ground_at};
use super::*;
use crate::controls::ChoiceLook;
use crate::controls::button::{self, Kind, Look};
use crate::controls::chip::{self, Chip};
use crate::gfx::{Face, Gfx};
use crate::table::{RowState, Selection, draw_row_fill_feedback, draw_row_fill_rounded};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

// ---- item 4: bounds hold everything a control draws --------------------------------------------

fn changed_box(a: &Bitmap, b: &Bitmap, scale: f32) -> Option<Rect> {
    let w = a.width as usize;
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for y in 0..a.height as usize {
        for x in 0..w {
            let i = 4 * (y * w + x);
            if a.pixels[i..i + 4] != b.pixels[i..i + 4] {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    (x0 != usize::MAX).then(|| {
        Rect::new(
            x0 as f32 / scale,
            y0 as f32 / scale,
            (x1 - x0) as f32 / scale,
            (y1 - y0) as f32 / scale,
        )
    })
}

fn contains(outer: Rect, inner: Rect) -> bool {
    inner.x >= outer.x - 1e-3
        && inner.y >= outer.y - 1e-3
        && inner.right() <= outer.right() + 1e-3
        && inner.bottom() <= outer.bottom() + 1e-3
}

/// Draws `what` once in each state and answers the box of pixels that differ from the page.
fn drawn_box(
    pal: &Palette,
    scale: f32,
    draw: &dyn Fn(&mut Painter, Feel),
    feel: Feel,
) -> Option<Rect> {
    let (w, h) = (260.0, 140.0);
    let blank = {
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        Painter::new(&mut bmp, &mut gfx, scale).fill(Rect::new(0.0, 0.0, w, h), pal.page);
        bmp
    };
    let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
        draw(&mut p, feel);
    }
    changed_box(&blank, &bmp, scale)
}

#[test]
fn the_bounds_hold_everything_a_control_draws_in_every_state_and_scale() {
    let rest = Rect::new(80.0, 50.0, 100.0, 30.0);
    let look = Look {
        focused: true,
        default: true,
        ..Look::default()
    };
    for (_, pal) in [("dark", DARK), ("light", LIGHT)] {
        for scale in [1.0, 1.25, 1.5] {
            for k in KINDS {
                for (hv, pr) in [(false, false), (true, false), (true, true)] {
                    let feel = Feel::settled(hv, pr);
                    let primary: &dyn Fn(&mut Painter, Feel) = &|p, f| {
                        button::draw_feedback(p, &pal, rest, "Save", Kind::Primary, look, k, f)
                    };
                    let plain: &dyn Fn(&mut Painter, Feel) = &|p, f| {
                        button::draw_feedback(
                            p,
                            &pal,
                            rest,
                            "Save",
                            Kind::Secondary,
                            Look::default(),
                            k,
                            f,
                        )
                    };
                    let chip = Chip::new("Chip").removable();
                    let chipd: &dyn Fn(&mut Painter, Feel) = &|p, f| {
                        chip::draw_feedback(p, &pal, rest, &chip, ChoiceLook::default(), k, f)
                    };
                    let row: &dyn Fn(&mut Painter, Feel) = &|p, f| {
                        draw_row_fill_feedback(
                            p,
                            &pal,
                            rest,
                            RowState {
                                selected: true,
                                ..RowState::default()
                            },
                            Selection::Marked,
                            5.0,
                            k,
                            f,
                        );
                    };
                    for (part, accent, draw) in [
                        (Part::Button, true, primary),
                        (Part::Button, false, plain),
                        (Part::Chip, false, chipd),
                        (Part::Row, false, row),
                    ] {
                        if let Some(got) = drawn_box(&pal, scale, draw, feel) {
                            let bounds = k.bounds(part, accent, rest);
                            assert!(
                                contains(bounds, got),
                                "{k:?} {part:?} {feel:?} at {scale}: drew {got:?}, bounds {bounds:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn bounds_of_the_default_and_of_nonsense_is_the_rectangle_itself() {
    let r = Rect::new(10.0, 10.0, 50.0, 20.0);
    assert_eq!(PressFeedback::Standard.bounds(Part::Button, true, r), r);
    let bad = Rect::new(f32::NAN, 0.0, 10.0, 10.0);
    let got = PressFeedback::LiftSink.bounds(Part::Button, true, bad);
    assert!(got.x.is_nan());
    assert_eq!(
        PressFeedback::Faint.bounds(Part::Tab, false, r),
        r.inset(-1.0)
    );
    let lift = PressFeedback::LiftSink.bounds(Part::Button, true, r);
    assert!(lift.h > r.h + 25.0 && lift.w > r.w + 25.0, "{lift:?}");
}

#[test]
fn repainting_only_the_bounds_gives_the_picture_a_full_repaint_gives() {
    let pal = DARK;
    let rest = Rect::new(80.0, 50.0, 100.0, 30.0);
    let (w, h, scale) = (260.0, 140.0, 1.5);
    for k in KINDS {
        for (a, b) in [
            (Feel::settled(true, false), Feel::REST),
            (Feel::settled(true, false), Feel::settled(true, true)),
            (Feel::settled(true, true), Feel::settled(true, false)),
        ] {
            let draw = |p: &mut Painter, f: Feel| {
                button::draw_feedback(p, &pal, rest, "Save", Kind::Primary, Look::default(), k, f)
            };
            let size = ((w * scale) as u32, (h * scale) as u32);
            let whole = Rect::new(0.0, 0.0, w, h);
            // Full: the page, then the new state.
            let mut full = Bitmap::new(size.0, size.1);
            let mut gfx = Gfx::new();
            {
                let mut p = Painter::new(&mut full, &mut gfx, scale);
                p.fill(whole, pal.page);
                draw(&mut p, b);
            }
            // Partial: the old state is on screen; only the bounds are painted again.
            let mut part = Bitmap::new(size.0, size.1);
            {
                let mut p = Painter::new(&mut part, &mut gfx, scale);
                p.fill(whole, pal.page);
                draw(&mut p, a);
                let clip = p.clip(k.bounds(Part::Button, true, rest));
                p.fill(whole, pal.page);
                draw(&mut p, b);
                p.restore(clip);
            }
            assert!(
                full.pixels == part.pixels,
                "{k:?} {a:?} to {b:?} left stale pixels"
            );
        }
    }
}

// ---- items 5 and 6: a chip and a row keep their layout -----------------------------------------

fn chip_picture(pal: &Palette, r: Rect, chip: &Chip, k: PressFeedback, feel: Feel) -> Bitmap {
    let (w, h) = (140, 60);
    let mut bmp = Bitmap::new(w, h);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(Rect::new(0.0, 0.0, w as f32, h as f32), pal.page);
        chip::draw_feedback(&mut p, pal, r, chip, ChoiceLook::default(), k, feel);
    }
    bmp
}

/// How far, along x, the remove icon's ink is from the box's left edge (weighted centre), and
/// how much ink there is, in the box `area`.
fn ink_centre(bmp: &Bitmap, area: Rect) -> (f32, f32) {
    let ground = ground_at(bmp, area.x as usize + 1, area.y as usize + 1);
    let (mut sum, mut at) = (0.0_f32, 0.0_f32);
    for y in area.y as usize..area.bottom() as usize {
        for x in area.x as usize..area.right() as usize {
            let c = ground_at(bmp, x, y);
            let d = (0..3).map(|i| c[i].abs_diff(ground[i])).max().unwrap() as f32;
            sum += d;
            at += d * x as f32;
        }
    }
    (if sum > 0.0 { at / sum } else { f32::NAN }, sum)
}

#[test]
fn a_small_removable_chip_keeps_its_remove_icon_when_pressed_in() {
    let pal = DARK;
    let chip = Chip::new("A").removable();
    let r = Rect::new(20.0, 14.0, 35.0, 28.0);
    let remove = chip
        .remove_rect(r)
        .expect("the remove button shows at rest");
    for k in [PressFeedback::PressIn, PressFeedback::LiftSink] {
        let rest = chip_picture(&pal, r, &chip, k, Feel::REST);
        let held = chip_picture(&pal, r, &chip, k, Feel::settled(true, true));
        let icon = Rect::new(remove.cx() - 5.0, remove.cy() - 5.0, 10.0, 10.0);
        let (c0, ink0) = ink_centre(&rest, icon);
        let (c1, ink1) = ink_centre(&held, icon);
        assert!(
            ink0 > 100.0 && ink1 > 100.0,
            "{k:?}: the icon is gone ({ink0}, {ink1})"
        );
        assert!((c0 - c1).abs() < 1.0, "{k:?}: the icon moved {c0} to {c1}");
    }
}

#[test]
fn a_wide_chips_remove_icon_stays_where_it_is_at_rest_when_pressed_in() {
    let pal = DARK;
    let chip = Chip::new("A wide enough label").removable();
    let r = Rect::new(8.0, 14.0, 124.0, 28.0);
    let remove = chip.remove_rect(r).unwrap();
    let k = PressFeedback::PressIn;
    let rest = chip_picture(&pal, r, &chip, k, Feel::REST);
    let held = chip_picture(&pal, r, &chip, k, Feel::settled(true, true));
    let icon = Rect::new(remove.cx() - 6.0, remove.cy() - 6.0, 12.0, 12.0);
    let (c0, _) = ink_centre(&rest, icon);
    let (c1, _) = ink_centre(&held, icon);
    assert!((c0 - c1).abs() < 1.0, "the icon moved {c0} to {c1}");
}

#[test]
fn a_rows_cells_keep_the_rows_own_width_when_the_fill_is_pressed_in() {
    let pal = DARK;
    let row = Rect::new(10.0, 10.0, 400.0, 28.0);
    let mut bmp = Bitmap::new(440, 60);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    for k in KINDS {
        for feel in [
            Feel::REST,
            Feel::settled(true, false),
            Feel::settled(true, true),
        ] {
            let got = draw_row_fill_feedback(
                &mut p,
                &pal,
                row,
                RowState::default(),
                Selection::Fill,
                5.0,
                k,
                feel,
            );
            assert_eq!(
                (got.x, got.w, got.h),
                (row.x, row.w, row.h),
                "{k:?} {feel:?}"
            );
            assert!((got.y - row.y).abs() <= 1.0);
        }
    }
}

// ---- item 9: a move is a whole number of device pixels ----------------------------------------

#[test]
fn a_lift_moves_the_box_a_whole_number_of_device_pixels_and_keeps_its_height() {
    let pal = DARK;
    let mut bmp = Bitmap::new(300, 200);
    let mut gfx = Gfx::new();
    for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        for y in [20.0, 20.3, 20.5, 21.1] {
            for h in [28.0, 30.0, 30.4] {
                let r = Rect::new(20.0, y, 100.0, h);
                let dev = |r: Rect| ((r.y * scale).round(), (r.bottom() * scale).round());
                let rest = dev(r);
                for feel in [Feel::settled(true, false), Feel::settled(true, true)] {
                    let moved = PressFeedback::LiftSink.begin(
                        &mut p,
                        &pal,
                        r,
                        6.0,
                        Part::Chip,
                        false,
                        Feel {
                            hover_wash: 0.0,
                            press_wash: 0.0,
                            ..feel
                        },
                    );
                    // A chip lifts and (pressed) sinks without a scale change at its box's height
                    // only for the lift; the sink scales by 0.98.
                    if feel.pressed {
                        continue;
                    }
                    let (top, bottom) = dev(moved);
                    assert_eq!(
                        bottom - top,
                        rest.1 - rest.0,
                        "scale {scale}, y {y}, h {h}: the lifted box changed height"
                    );
                    assert_eq!((top - rest.0) / scale, (top - rest.0).round() / scale);
                }
            }
        }
    }
}

// ---- item 8: the default is the plain drawing in every state -----------------------------------

fn plain_vs_default(scale: f32, pal: &Palette, draw: &dyn Fn(&mut Painter, bool)) {
    let mut a = Bitmap::new((220.0 * scale) as u32, (120.0 * scale) as u32);
    let mut b = Bitmap::new(a.width, a.height);
    for (bmp, standard) in [(&mut a, false), (&mut b, true)] {
        let mut gfx = Gfx::new();
        let mut p = Painter::new(bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, 220.0, 120.0), pal.page);
        draw(&mut p, standard);
    }
    assert!(
        a.pixels == b.pixels,
        "the default is not the plain drawing at {scale}"
    );
}

#[test]
fn the_default_is_the_plain_drawing_in_every_state_scale_and_palette() {
    let r = Rect::new(20.0, 20.0, 100.0, 30.0);
    // A feel that would show a lot if it were read.
    let feel = Feel::settled(true, true);
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for pal in [
            DARK,
            LIGHT,
            crate::tokens::HIGH_CONTRAST_DARK,
            crate::tokens::HIGH_CONTRAST_LIGHT,
        ] {
            for kind in BUTTON_KINDS {
                for bits in 0..64u32 {
                    let look = Look {
                        hovered: bits & 1 != 0,
                        pressed: bits & 2 != 0,
                        open: bits & 4 != 0,
                        focused: bits & 8 != 0,
                        disabled: bits & 16 != 0,
                        default: bits & 32 != 0,
                        ..Look::default()
                    };
                    plain_vs_default(scale, &pal, &|p, standard| {
                        if standard {
                            button::draw_feedback(
                                p,
                                &pal,
                                r,
                                "Save",
                                kind,
                                look,
                                PressFeedback::Standard,
                                feel,
                            );
                        } else {
                            button::draw(p, &pal, r, "Save", kind, look);
                        }
                    });
                }
            }
            // High contrast on a destructive button, by flag.
            let look = Look {
                high_contrast: true,
                ..Look::default()
            };
            plain_vs_default(scale, &pal, &|p, standard| {
                if standard {
                    button::draw_feedback(
                        p,
                        &pal,
                        r,
                        "Del",
                        Kind::Destructive,
                        look,
                        PressFeedback::Standard,
                        feel,
                    );
                } else {
                    button::draw(p, &pal, r, "Del", Kind::Destructive, look);
                }
            });
            // Chips: plain, removable, with the remove button hovered, focused, held, disabled.
            for removable in [false, true] {
                for bits in 0..16u32 {
                    let mut chip = Chip::new("Chip");
                    if removable {
                        chip = chip.removable();
                        if bits & 8 != 0 {
                            chip.press(r, r.right() - 10.0, r.cy());
                        }
                    }
                    let cl = ChoiceLook {
                        hovered: bits & 1 != 0,
                        pressed: bits & 2 != 0,
                        focused: bits & 4 != 0,
                        disabled: bits & 8 != 0,
                        ..ChoiceLook::default()
                    };
                    plain_vs_default(scale, &pal, &|p, standard| {
                        if standard {
                            chip::draw_feedback(
                                p,
                                &pal,
                                r,
                                &chip,
                                cl,
                                PressFeedback::Standard,
                                feel,
                            );
                        } else {
                            chip::draw(p, &pal, r, &chip, cl);
                        }
                    });
                }
            }
            // Rows: every state, picked either way, high contrast, round and square.
            for bits in 0..16u32 {
                for selection in [Selection::Fill, Selection::Marked] {
                    for radius in [0.0, 5.0] {
                        let state = RowState {
                            hovered: bits & 1 != 0,
                            pressed: bits & 2 != 0,
                            selected: bits & 4 != 0,
                            high_contrast: bits & 8 != 0,
                        };
                        plain_vs_default(scale, &pal, &|p, standard| {
                            if standard {
                                let got = draw_row_fill_feedback(
                                    p,
                                    &pal,
                                    r,
                                    state,
                                    selection,
                                    radius,
                                    PressFeedback::Standard,
                                    feel,
                                );
                                assert_eq!(got, r);
                            } else {
                                draw_row_fill_rounded(p, &pal, r, state, selection, radius);
                            }
                        });
                    }
                }
            }
        }
    }
}

#[test]
fn nonsense_leaves_the_picture_exactly_as_it_was() {
    let pal = DARK;
    let nan = f32::NAN;
    let bad = [
        Rect::new(nan, 10.0, 50.0, 20.0),
        Rect::new(10.0, 10.0, 0.0, 20.0),
        Rect::new(10.0, 10.0, -5.0, 20.0),
        Rect::new(10.0, f32::INFINITY, 50.0, 20.0),
    ];
    let feels = [
        Feel::settled(true, true),
        Feel::settled(true, false),
        Feel::REST,
    ];
    for k in PressFeedback::ALL {
        for r in bad {
            for feel in feels {
                let mut once = Bitmap::new(120, 80);
                let mut gfx = Gfx::new();
                {
                    let mut p = Painter::new(&mut once, &mut gfx, 1.0);
                    p.fill(Rect::new(0.0, 0.0, 120.0, 80.0), pal.page);
                }
                let before = once.pixels.clone();
                {
                    let mut p = Painter::new(&mut once, &mut gfx, 1.0);
                    button::draw_feedback(
                        &mut p,
                        &pal,
                        r,
                        "x",
                        Kind::Primary,
                        Look::default(),
                        k,
                        feel,
                    );
                    chip::draw_feedback(
                        &mut p,
                        &pal,
                        r,
                        &Chip::new("x"),
                        ChoiceLook::default(),
                        k,
                        feel,
                    );
                    draw_row_fill_feedback(
                        &mut p,
                        &pal,
                        r,
                        RowState::default(),
                        Selection::Fill,
                        5.0,
                        k,
                        feel,
                    );
                    let moved = k.begin(&mut p, &pal, r, 5.0, Part::Button, true, feel);
                    k.finish(&mut p, &pal, moved, 5.0, Part::Button, true, feel);
                }
                assert!(once.pixels == before, "{k:?} {r:?} drew on the bitmap");
            }
        }
    }
}

// ---- the sheet of a motion sampled on a clock moved by hand ------------------------------------

/// A route of the transition sheet: its name, where it starts and where it goes.
type Route = (&'static str, (bool, bool), (bool, bool));

/// Each kind along three routes (idle to pressed, pressed released over the control, pressed and
/// dragged off), sampled at 0, 20, 40, 60, 80, 100 and 140 ms: a primary button, a plain button,
/// a chip and a picked row in each cell. `cargo test --release -p mdshared-ui
/// press_feedback_transition_sheet -- --ignored`, then open
/// `target/specimen/press-feedback-motion-*.png`.
#[test]
#[ignore = "writes the specimen PNGs for visual review"]
fn press_feedback_transition_sheet() {
    let samples = [0u64, 20, 40, 60, 80, 100, 140];
    let routes: [Route; 3] = [
        ("idle to pressed", (false, false), (true, true)),
        ("released over it", (true, true), (true, false)),
        ("dragged off", (true, true), (false, false)),
    ];
    let (cw, ch, head, side) = (232.0, 84.0, 26.0, 150.0);
    let w = side + cw * samples.len() as f32;
    let h = head + ch * (KINDS.len() * routes.len()) as f32;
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
                for (c, ms) in samples.iter().enumerate() {
                    p.text(
                        Face::Ui,
                        11.0,
                        side + cw * c as f32 + 8.0,
                        13.0,
                        &format!("{ms} ms"),
                        pal.muted,
                        100.0,
                    );
                }
                let mut line = 0.0;
                for k in KINDS {
                    for (label, from, to) in routes {
                        let y = head + ch * line;
                        line += 1.0;
                        p.text(
                            Face::Ui,
                            12.0,
                            8.0,
                            y + ch / 2.0,
                            &format!("{}: {label}", k.label()),
                            pal.text,
                            side - 10.0,
                        );
                        let mut rig = Rig::new();
                        rig.feel(k, 0, from.0, from.1);
                        rig.feel(k, 0, to.0, to.1);
                        let mut at = 0;
                        for (c, &ms) in samples.iter().enumerate() {
                            let feel = rig.feel(k, ms - at, to.0, to.1);
                            at = ms;
                            let x = side + cw * c as f32 + 8.0;
                            let look = Look::default();
                            button::draw_feedback(
                                &mut p,
                                &pal,
                                Rect::new(x, y + 6.0, 96.0, 30.0),
                                "Primary",
                                Kind::Primary,
                                look,
                                k,
                                feel,
                            );
                            button::draw_feedback(
                                &mut p,
                                &pal,
                                Rect::new(x + 108.0, y + 6.0, 96.0, 30.0),
                                "Button",
                                Kind::Secondary,
                                look,
                                k,
                                feel,
                            );
                            chip::draw_feedback(
                                &mut p,
                                &pal,
                                Rect::new(x, y + 46.0, 96.0, 28.0),
                                &Chip::new("Chip").removable(),
                                ChoiceLook::default(),
                                k,
                                feel,
                            );
                            let row = Rect::new(x + 108.0, y + 46.0, 96.0, 28.0);
                            let moved = draw_row_fill_feedback(
                                &mut p,
                                &pal,
                                row,
                                RowState {
                                    selected: true,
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
                                80.0,
                            );
                        }
                    }
                }
            }
            bmp.write_png(&dir.join(format!("press-feedback-motion-{name}-{tag}.png")))
                .unwrap();
        }
    }
}

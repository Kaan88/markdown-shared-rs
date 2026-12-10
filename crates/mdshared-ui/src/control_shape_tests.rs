//! Tests for [`crate::control_shape`]: the numbers of each kind (from the mockup's CSS), the
//! pixels each kind draws, the plain drawings pinned against the `Standard` shape, and a sheet.
//!
//! The sheet is `cargo test --release -p mdshared-ui control_shape_sheet -- --ignored`, which
//! writes `target/specimen/control-shape-{light,dark}-{100,150}.png`.

use super::*;
use crate::check::{self, Tick};
use crate::controls::checkbox::State;
use crate::controls::field::{self, FramedField};
use crate::controls::number::{self, NumberField};
use crate::dropdown::{self, Dropdown};
use crate::gfx::{Face, Gfx};
use crate::theme::{DARK, LIGHT};
use crate::toggle::{self, TOGGLE_H, TOGGLE_W, Toggle};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const KINDS: [ControlShape; 3] = [
    ControlShape::Outlined,
    ControlShape::SoftFilled,
    ControlShape::WindowsStock,
];

fn draw_page(pal: &Palette, w: u32, h: u32, scale: f32, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new((w as f32 * scale) as u32, (h as f32 * scale) as u32);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, w as f32, h as f32), pal.pane);
        draw(&mut p);
    }
    bmp
}

fn pixel(bmp: &Bitmap, x: usize, y: usize) -> Rgb {
    let i = 4 * (y * bmp.width as usize + x);
    [bmp.pixels[i + 2], bmp.pixels[i + 1], bmp.pixels[i]]
}

fn near(a: Rgb, b: Rgb, by: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= by)
}

/// `ink` laid over `base` at `a`.
fn over(base: Rgb, ink: Rgb, a: f32) -> Rgb {
    mix(base, ink, a)
}

fn ink(pal: &Palette) -> Rgb {
    if pal.dark { [255; 3] } else { [0; 3] }
}

/// The wash alphas of the mockup, by step: `--w06` to `--w55`, dark then light.
fn w(pal: &Palette, step: usize) -> f32 {
    let dark = [0x0f, 0x1a, 0x29, 0x4d, 0x8c];
    let light = [0x0d, 0x14, 0x24, 0x47, 0x80];
    (if pal.dark { dark } else { light })[step] as f32 / 255.0
}

/// Rest, hover, in use, and disabled (with everything else on, which it must ignore).
const ST: [ControlState; 4] = [
    ControlState {
        hovered: false,
        focused: false,
        disabled: false,
    },
    ControlState {
        hovered: true,
        focused: false,
        disabled: false,
    },
    ControlState {
        hovered: false,
        focused: true,
        disabled: false,
    },
    ControlState {
        hovered: true,
        focused: true,
        disabled: true,
    },
];

// ---- the numbers -------------------------------------------------------------------------------

#[test]
fn names_round_trip_and_the_default_is_the_current_drawing() {
    assert_eq!(ControlShape::default(), ControlShape::Standard);
    for k in ControlShape::ALL {
        assert_eq!(ControlShape::from_name(k.name()), Some(k));
        assert_eq!(
            ControlShape::from_name(&format!("  {}  ", k.name().to_uppercase())),
            Some(k)
        );
        assert!(!k.label().is_empty());
    }
    assert_eq!(ControlShape::from_name("round"), None);
    assert!(ControlShape::Standard.is_standard());
    assert!(!ControlShape::Outlined.is_standard());
    assert_eq!(ControlShape::ALL[0], ControlShape::Standard);
}

#[test]
fn standard_has_no_style_of_its_own() {
    for pal in [DARK, LIGHT] {
        for s in ST {
            for part in [BoxPart::Field, BoxPart::Dropdown] {
                assert_eq!(ControlShape::Standard.box_style(&pal, part, s), None);
            }
            assert_eq!(ControlShape::Standard.tick_style(&pal, true, s), None);
            assert_eq!(ControlShape::Standard.switch_style(&pal, s), None);
        }
    }
}

#[test]
fn the_washes_are_the_mockups_in_dark_and_light() {
    // --w06 .. --w55: #ffffff0f 1a 29 4d 8c over a dark page, #000000 0d 14 24 47 80 over a light.
    for (pal, expect) in [
        (DARK, [0x0f, 0x1a, 0x29, 0x4d, 0x8c]),
        (LIGHT, [0x0d, 0x14, 0x24, 0x47, 0x80]),
    ] {
        let steps = [W::W06, W::W10, W::W16, W::W30, W::W55];
        for (s, e) in steps.into_iter().zip(expect) {
            let got = wash(&pal, s);
            assert_eq!(got.color, ink(&pal));
            assert!((got.alpha * 255.0 - e as f32).abs() < 1e-3);
        }
    }
}

#[test]
fn outlined_box_values() {
    for pal in [DARK, LIGHT] {
        let at = |s| {
            ControlShape::Outlined
                .box_style(&pal, BoxPart::Field, s)
                .unwrap()
        };
        let rest = at(ST[0]);
        assert_eq!(rest.radius, 4.0);
        assert_eq!(rest.fill.alpha, 1.0);
        let fill = if pal.dark {
            mix(pal.page, pal.pane, 0.45)
        } else {
            mix(pal.pane, pal.title, 0.45)
        };
        assert_eq!(rest.fill.color, fill);
        let e = rest.edge.unwrap();
        assert_eq!((e.width, e.color), (1.0, ink(&pal)));
        assert!((e.alpha - w(&pal, 2)).abs() < 1e-6, "edge wash 16%");
        assert_eq!(rest.underline, None);
        assert_eq!(rest.ring, None);
        // Hover: the edge's wash is 30%.
        assert!((at(ST[1]).edge.unwrap().alpha - w(&pal, 3)).abs() < 1e-6);
        // In use: the accent edge and a 3 px ring of the accent at 32%.
        let used = at(ST[2]);
        assert_eq!(used.edge.unwrap().color, pal.accent);
        assert_eq!(used.edge.unwrap().alpha, 1.0);
        let ring = used.ring.unwrap();
        assert_eq!(
            (ring.color, ring.width, ring.alpha),
            (pal.accent, 3.0, 0.32)
        );
        // Disabled drops hover and use: a quiet edge, no ring.
        let off = at(ST[3]);
        assert_eq!(off.ring, None);
        assert!((off.edge.unwrap().alpha - w(&pal, 1)).abs() < 1e-6);
    }
}

#[test]
fn the_outlined_fill_is_a_little_darker_than_the_pane_in_both_palettes() {
    for pal in [DARK, LIGHT] {
        let f = ControlShape::Outlined
            .box_style(&pal, BoxPart::Dropdown, ST[0])
            .unwrap()
            .fill
            .color;
        let lum = |c: Rgb| c.iter().map(|v| *v as u32).sum::<u32>();
        assert!(
            lum(f) < lum(pal.pane),
            "{f:?} is darker than {:?}",
            pal.pane
        );
    }
}

#[test]
fn soft_box_values() {
    for pal in [DARK, LIGHT] {
        let at = |s| {
            ControlShape::SoftFilled
                .box_style(&pal, BoxPart::Dropdown, s)
                .unwrap()
        };
        let rest = at(ST[0]);
        assert_eq!(rest.radius, 4.0);
        assert_eq!(rest.edge, None);
        assert_eq!(rest.underline, None);
        assert_eq!(rest.ring, None);
        assert!((rest.fill.alpha - w(&pal, 1)).abs() < 1e-6, "fill wash 10%");
        assert_eq!(rest.fill.color, ink(&pal));
        assert!(
            (at(ST[1]).fill.alpha - w(&pal, 2)).abs() < 1e-6,
            "hover 16%"
        );
        let used = at(ST[2]).ring.unwrap();
        assert_eq!((used.color, used.width, used.alpha), (pal.accent, 2.0, 1.0));
        let off = at(ST[3]);
        assert_eq!(off.ring, None);
        assert!((off.fill.alpha - w(&pal, 0)).abs() < 1e-6);
    }
}

#[test]
fn stock_box_values_differ_between_a_field_and_a_dropdown() {
    for pal in [DARK, LIGHT] {
        let at = |part, s| ControlShape::WindowsStock.box_style(&pal, part, s).unwrap();
        let field = at(BoxPart::Field, ST[0]);
        assert_eq!(field.radius, 4.0);
        assert!((field.fill.alpha - w(&pal, 0)).abs() < 1e-6, "fill 6%");
        assert!(
            (field.edge.unwrap().alpha - w(&pal, 1)).abs() < 1e-6,
            "edge 10%"
        );
        let under = field.underline.unwrap();
        assert!((under.alpha - w(&pal, 4)).abs() < 1e-6, "bottom 55%");
        assert_eq!(under.width, 1.0);
        let used = at(BoxPart::Field, ST[2]).underline.unwrap();
        assert_eq!((used.color, used.width, used.alpha), (pal.accent, 2.0, 1.0));
        // A field does not change on hover; a drop-down's fill goes to 10%.
        assert_eq!(at(BoxPart::Field, ST[1]).fill, field.fill);
        let dd = at(BoxPart::Dropdown, ST[0]);
        assert_eq!(dd.underline, None);
        assert!((at(BoxPart::Dropdown, ST[1]).fill.alpha - w(&pal, 1)).abs() < 1e-6);
        // A drop-down in use shows the accent bottom edge (the mockup shows nothing).
        assert_eq!(
            at(BoxPart::Dropdown, ST[2]).underline.unwrap().color,
            pal.accent
        );
        assert_eq!(at(BoxPart::Field, ST[3]).underline, None);
    }
}

#[test]
fn tick_box_values() {
    for pal in [DARK, LIGHT] {
        let at = |k: ControlShape, on, s| k.tick_style(&pal, on, s).unwrap();
        for k in KINDS {
            let on = at(k, true, ST[0]);
            assert_eq!(
                on.fill,
                Some(Paint {
                    color: pal.accent,
                    alpha: 1.0
                })
            );
            assert_eq!(on.edge, None);
            assert_eq!(on.mark, pal.on_accent);
            assert_eq!(on.radius, 4.0);
            // No hover look.
            assert_eq!(at(k, false, ST[1]), at(k, false, ST[0]));
            // Disabled is the standard's quiet on box.
            let dis = at(k, true, ST[3]);
            assert_eq!(dis.fill.unwrap().color, mix(pal.field, pal.accent, 0.4));
            assert_eq!(dis.mark, pal.faint);
            assert_eq!(dis.ring, None);
        }
        let o = at(ControlShape::Outlined, false, ST[0]);
        assert_eq!(o.fill, None);
        assert_eq!(
            o.edge,
            Some(Edge {
                color: pal.muted,
                alpha: 1.0,
                width: 1.5
            })
        );
        // In use: a solid 2 px accent ring in every shape (the outlined halo does not hold 3:1).
        for k in KINDS {
            let ring = at(k, false, ST[2]).ring.unwrap();
            assert_eq!(
                (ring.color, ring.width, ring.alpha),
                (pal.accent, 2.0, 1.0),
                "{k:?}"
            );
        }
        let s = at(ControlShape::SoftFilled, false, ST[0]);
        assert!(
            (s.fill.unwrap().alpha - w(&pal, 2)).abs() < 1e-6,
            "wash 16%"
        );
        assert_eq!(s.edge, None);
        let ring = at(ControlShape::SoftFilled, false, ST[2]).ring.unwrap();
        assert_eq!((ring.width, ring.alpha), (2.0, 1.0));
        let t = at(ControlShape::WindowsStock, false, ST[0]);
        assert_eq!(t.fill, None);
        let e = t.edge.unwrap();
        assert_eq!(e.width, 1.0);
        assert!((e.alpha - w(&pal, 4)).abs() < 1e-6, "edge 55%");
    }
}

#[test]
fn switch_values() {
    for pal in [DARK, LIGHT] {
        for k in [ControlShape::Outlined, ControlShape::SoftFilled] {
            let s = k.switch_style(&pal, ST[0]).unwrap();
            let track = s.off_track.unwrap();
            assert!((track.alpha - w(&pal, 2)).abs() < 1e-6, "track wash 16%");
            assert_eq!(s.edge, None);
            assert_eq!(s.inset, 2.0);
            assert_eq!((s.knob_off, s.knob_on), ([255; 3], [255; 3]));
            assert_eq!(s.shadow, Some(Shade::new(0.0, 1.0, 3.0, 0.40)));
            assert_eq!(s.on_track, pal.accent);
        }
        let win = ControlShape::WindowsStock
            .switch_style(&pal, ST[0])
            .unwrap();
        assert_eq!(win.off_track, None);
        assert!(
            (win.edge.unwrap().alpha - w(&pal, 4)).abs() < 1e-6,
            "edge 55%"
        );
        assert_eq!(win.inset, 4.0);
        assert_eq!((win.knob_off, win.knob_on), (pal.muted, pal.on_accent));
        assert_eq!(win.shadow, None);
        // In use: a solid 2 px accent ring in every shape.
        for k in [
            ControlShape::Outlined,
            ControlShape::SoftFilled,
            ControlShape::WindowsStock,
        ] {
            let ring = k.switch_style(&pal, ST[2]).unwrap().ring.unwrap();
            assert_eq!(
                (ring.color, ring.width, ring.alpha),
                (pal.accent, 2.0, 1.0),
                "{k:?}"
            );
        }
        assert_eq!(
            ControlShape::SoftFilled
                .switch_style(&pal, ST[3])
                .unwrap()
                .ring,
            None
        );
    }
}

// ---- the plain drawings, pixel for pixel -------------------------------------------------------

fn same(a: &Bitmap, b: &Bitmap, what: &str) {
    assert_eq!((a.width, a.height), (b.width, b.height), "{what}");
    assert!(a.pixels == b.pixels, "{what}: the pictures differ");
}

const BOX: Rect = Rect::new(10.0, 10.0, 150.0, 30.0);

fn field_with(text: &str) -> FramedField {
    let mut f = FramedField::new().with_placeholder("Filter");
    f.field_mut().set_text(text);
    f
}

#[test]
fn standard_draws_the_field_the_number_field_and_the_dropdown_as_the_plain_functions_do() {
    for pal in [DARK, LIGHT, HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT] {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for (focused, disabled, hovered) in [
                (false, false, false),
                (true, false, true),
                (false, true, false),
            ] {
                let look = field::Look {
                    focused,
                    disabled,
                    ..field::Look::default()
                };
                let plain = draw_page(&pal, 180, 70, scale, |p| {
                    field::draw(p, &pal, BOX, &mut field_with("abc"), look, true)
                });
                let shaped = draw_page(&pal, 180, 70, scale, |p| {
                    let mut f = field_with("abc");
                    let std = ControlShape::Standard;
                    field::draw_shaped(p, &pal, BOX, &mut f, look, true, std, hovered)
                });
                same(&plain, &shaped, "field");
                let mut err = field_with("abc");
                err.set_error("No");
                let mut err2 = err.clone();
                let plain = draw_page(&pal, 180, 70, scale, |p| {
                    field::draw(p, &pal, BOX, &mut err, look, false)
                });
                let shaped = draw_page(&pal, 180, 70, scale, |p| {
                    let std = ControlShape::Standard;
                    field::draw_shaped(p, &pal, BOX, &mut err2, look, false, std, hovered)
                });
                same(&plain, &shaped, "field with an error");

                let nlook = number::Look {
                    focused,
                    disabled,
                    hovered: if hovered {
                        number::Hit::Up
                    } else {
                        number::Hit::Outside
                    },
                    ..number::Look::default()
                };
                let mut n1 = NumberField::new(0.0, 10.0, 1.0, 4.0);
                let mut n2 = n1.clone();
                let plain = draw_page(&pal, 180, 70, scale, |p| {
                    number::draw(p, &pal, BOX, &mut n1, nlook, true)
                });
                let shaped = draw_page(&pal, 180, 70, scale, |p| {
                    let std = ControlShape::Standard;
                    number::draw_shaped(p, &pal, BOX, &mut n2, nlook, true, std)
                });
                same(&plain, &shaped, "number field");

                let dlook = dropdown::Look {
                    hovered,
                    focused,
                    disabled,
                };
                let d = Dropdown::new([(1, "One"), (2, "Two")], 1);
                let plain = draw_page(&pal, 180, 70, scale, |p| {
                    dropdown::draw_dropdown(p, &pal, BOX, &d, dlook)
                });
                let shaped = draw_page(&pal, 180, 70, scale, |p| {
                    let std = ControlShape::Standard;
                    dropdown::draw_dropdown_shaped(p, &pal, BOX, &d, dlook, std)
                });
                same(&plain, &shaped, "dropdown");
            }
        }
    }
}

#[test]
fn standard_draws_the_tick_box_and_the_switch_as_the_plain_functions_do() {
    let tick_r = Rect::new(10.0, 10.0, 16.0, 16.0);
    let sw_r = Rect::new(40.0, 10.0, TOGGLE_W, TOGGLE_H);
    let std = ControlShape::Standard;
    for pal in [DARK, LIGHT, HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT] {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for on in [false, true] {
                for tick in [
                    Tick::new(on),
                    Tick::new(on).with_focus(),
                    Tick::disabled(on),
                ] {
                    for state in [State::Unchecked, State::Checked, State::Mixed] {
                        let plain = draw_page(&pal, 100, 40, scale, |p| {
                            check::draw_tick_state(p, &pal, tick_r, state, tick)
                        });
                        let shaped = draw_page(&pal, 100, 40, scale, |p| {
                            check::draw_tick_state_shaped(p, &pal, tick_r, state, tick, std)
                        });
                        same(&plain, &shaped, "tick box");
                    }
                    let plain = draw_page(&pal, 100, 40, scale, |p| {
                        check::draw_tick(p, &pal, tick_r, tick)
                    });
                    let shaped = draw_page(&pal, 100, 40, scale, |p| {
                        check::draw_tick_shaped(p, &pal, tick_r, tick, std)
                    });
                    same(&plain, &shaped, "tick box");
                }
                for look in [
                    toggle::Look::default(),
                    toggle::Look {
                        hovered: true,
                        pressed: true,
                        focused: true,
                        ..toggle::Look::default()
                    },
                    toggle::Look {
                        disabled: true,
                        ..toggle::Look::default()
                    },
                ] {
                    let t = Toggle::new(on);
                    let plain = draw_page(&pal, 100, 40, scale, |p| {
                        toggle::draw_toggle(p, &pal, sw_r, &t, look)
                    });
                    let shaped = draw_page(&pal, 100, 40, scale, |p| {
                        toggle::draw_toggle_shaped(p, &pal, sw_r, &t, look, std)
                    });
                    same(&plain, &shaped, "switch");
                }
            }
        }
    }
}

#[test]
fn under_high_contrast_every_shape_draws_the_standard_look() {
    let tick_r = Rect::new(10.0, 10.0, 16.0, 16.0);
    let sw_r = Rect::new(40.0, 10.0, TOGGLE_W, TOGGLE_H);
    for pal in [HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT] {
        for k in KINDS {
            let look = field::Look {
                focused: true,
                ..field::Look::default()
            };
            let plain = draw_page(&pal, 180, 70, 1.0, |p| {
                field::draw(p, &pal, BOX, &mut field_with("abc"), look, true)
            });
            let shaped = draw_page(&pal, 180, 70, 1.0, |p| {
                let mut f = field_with("abc");
                field::draw_shaped(p, &pal, BOX, &mut f, look, true, k, true)
            });
            same(&plain, &shaped, "field");
            let nlook = number::Look {
                focused: true,
                ..number::Look::default()
            };
            let mut n1 = NumberField::new(0.0, 10.0, 1.0, 4.0);
            let mut n2 = n1.clone();
            let plain = draw_page(&pal, 180, 70, 1.0, |p| {
                number::draw(p, &pal, BOX, &mut n1, nlook, true)
            });
            let shaped = draw_page(&pal, 180, 70, 1.0, |p| {
                number::draw_shaped(p, &pal, BOX, &mut n2, nlook, true, k)
            });
            same(&plain, &shaped, "number field");
            let d = Dropdown::new([(1, "One"), (2, "Two")], 1);
            let dlook = dropdown::Look {
                hovered: true,
                focused: true,
                disabled: false,
            };
            let plain = draw_page(&pal, 180, 70, 1.0, |p| {
                dropdown::draw_dropdown(p, &pal, BOX, &d, dlook)
            });
            let shaped = draw_page(&pal, 180, 70, 1.0, |p| {
                dropdown::draw_dropdown_shaped(p, &pal, BOX, &d, dlook, k)
            });
            same(&plain, &shaped, "drop-down");
            // An on box, and an off box in use: the shapes' off box and focus ring differ from
            // the standard's, so the second is the one that shows the fallback.
            for tick in [Tick::new(true), Tick::new(false).with_focus()] {
                let plain = draw_page(&pal, 60, 40, 1.0, |p| {
                    check::draw_tick(p, &pal, tick_r, tick)
                });
                let shaped = draw_page(&pal, 60, 40, 1.0, |p| {
                    check::draw_tick_shaped(p, &pal, tick_r, tick, k)
                });
                same(&plain, &shaped, "tick box");
            }
            for on in [false, true] {
                let t = Toggle::new(on);
                let slook = toggle::Look {
                    focused: true,
                    ..toggle::Look::default()
                };
                let plain = draw_page(&pal, 100, 40, 1.0, |p| {
                    toggle::draw_toggle(p, &pal, sw_r, &t, slook)
                });
                let shaped = draw_page(&pal, 100, 40, 1.0, |p| {
                    toggle::draw_toggle_shaped(p, &pal, sw_r, &t, slook, k)
                });
                same(&plain, &shaped, "switch");
            }
        }
    }
}

#[test]
fn nonsense_rectangles_draw_nothing_and_do_not_panic() {
    let pal = DARK;
    let bad = [
        Rect::new(f32::NAN, 0.0, 20.0, 20.0),
        Rect::new(0.0, 0.0, 0.0, 20.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 20.0),
        Rect::new(5.0, 5.0, -4.0, 20.0),
    ];
    let blank = draw_page(&pal, 40, 40, 1.0, |_| {});
    for k in KINDS {
        for r in bad {
            let got = draw_page(&pal, 40, 40, 1.0, |p| {
                let mut f = field_with("a");
                field::draw_shaped(p, &pal, r, &mut f, field::Look::default(), true, k, true);
                let d = Dropdown::new([(1, "a")], 0);
                dropdown::draw_dropdown_shaped(p, &pal, r, &d, dropdown::Look::default(), k);
                check::draw_tick_state_shaped(p, &pal, r, State::Mixed, Tick::new(true), k);
                let t = Toggle::new(true);
                toggle::draw_toggle_shaped(p, &pal, r, &t, toggle::Look::default(), k);
            });
            same(&blank, &got, "a rectangle that cannot be drawn");
        }
        // A tiny box and a number that is not a number must not panic either.
        let _ = draw_page(&pal, 40, 40, 1.5, |p| {
            let r = Rect::new(2.0, 2.0, 3.0, 3.0);
            paint_box(p, r, &k.box_style(&pal, BoxPart::Field, ST[2]).unwrap());
            paint_switch(p, r, &k.switch_style(&pal, ST[2]).unwrap(), f32::NAN);
            paint_tick_box(p, r, &k.tick_style(&pal, true, ST[2]).unwrap());
        });
    }
}

#[test]
fn the_bounds_are_the_rectangle_the_shapes_reach_past() {
    let r = Rect::new(20.0, 15.0, 150.0, 30.0);
    assert_eq!(ControlShape::Standard.bounds(r), r);
    // Outlined and soft filled: the switch's knob shadow sets the margin, 4 px past the sides,
    // 3 px past the top (the shadow is drawn 1 px down) and 5 px past the bottom, over the 3 px
    // of the outlined box's ring.
    let wide = Rect::new(16.0, 12.0, 158.0, 38.0);
    assert_eq!(ControlShape::Outlined.bounds(r), wide);
    assert_eq!(ControlShape::SoftFilled.bounds(r), wide);
    // Windows stock casts no shadow: 3 px all round, for the standard look's focus ring that a
    // shaped function draws under a high-contrast palette (its own rings are 2 px).
    assert_eq!(
        ControlShape::WindowsStock.bounds(r),
        Rect::new(17.0, 12.0, 156.0, 36.0)
    );
    // A rectangle that is not finite or has no area answers itself, as Standard does.
    for k in ControlShape::ALL {
        for bad in [
            Rect::new(f32::NAN, 0.0, 10.0, 10.0),
            Rect::new(0.0, 0.0, 0.0, 10.0),
            Rect::new(1.0, 1.0, -3.0, 10.0),
            Rect::new(0.0, 0.0, f32::INFINITY, 10.0),
        ] {
            let got = k.bounds(bad);
            let bits = |r: Rect| (r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits());
            assert_eq!(bits(got), bits(bad), "{k:?}");
        }
    }
}

#[test]
fn no_shaped_drawing_reaches_past_the_bounds_the_shape_answers() {
    // Both palettes and both high-contrast ones (where every shape draws the standard look, whose
    // focus ring lies 3 px out), a whole and a fractional origin, four scales, every state; a
    // switch of the usual size and one narrower than it is tall, at rest and with its knob part
    // of the way across. Each drawing is compared with itself clipped to the answered rectangle
    // as the host clips a redraw (device px, rounded outwards): any pixel past it differs.
    let mut gfx = Gfx::new();
    for pal in [DARK, LIGHT, HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT] {
        for (x, y) in [(20.0, 15.0), (20.3, 15.6)] {
            let r = Rect::new(x, y, 150.0, 30.0);
            let tick_r = Rect::new(x, y, 16.0, 16.0);
            let switches = [
                Rect::new(x, y, TOGGLE_W, TOGGLE_H),
                Rect::new(x, y, 10.0, 20.0),
            ];
            for k in KINDS {
                for scale in [1.0, 1.25, 1.5, 2.0] {
                    for s in ST {
                        let at = format!("{k:?} {s:?} at {scale}, {x},{y}, {:?}", pal.accent);
                        let mut fits = |w, h, b, draw: &dyn Fn(&mut Painter)| {
                            stays_within(&mut gfx, &pal, w, h, scale, b, draw)
                        };
                        // A field with text (no error: the message under the box is the
                        // control's own damage, not the shape's), a number box, a drop-down.
                        let look = field::Look {
                            focused: s.focused,
                            disabled: s.disabled,
                            ..field::Look::default()
                        };
                        let field = |p: &mut Painter| {
                            let mut f = field_with("abc");
                            field::draw_shaped(p, &pal, r, &mut f, look, true, k, s.hovered)
                        };
                        assert!(fits(200, 70, k.bounds(r), &field), "field {at}");
                        let nlook = number::Look {
                            focused: s.focused,
                            disabled: s.disabled,
                            hovered: if s.hovered {
                                number::Hit::Up
                            } else {
                                number::Hit::Outside
                            },
                            ..number::Look::default()
                        };
                        let num = |p: &mut Painter| {
                            let mut n = NumberField::new(0.0, 10.0, 1.0, 4.0);
                            number::draw_shaped(p, &pal, r, &mut n, nlook, true, k)
                        };
                        assert!(fits(200, 70, k.bounds(r), &num), "number {at}");
                        let d = Dropdown::new([(1, "One")], 1);
                        let dlook = dropdown::Look {
                            hovered: s.hovered,
                            focused: s.focused,
                            disabled: s.disabled,
                        };
                        let drop = |p: &mut Painter| {
                            dropdown::draw_dropdown_shaped(p, &pal, r, &d, dlook, k)
                        };
                        assert!(fits(200, 70, k.bounds(r), &drop), "drop-down {at}");
                        // A tick box, off, on and mixed.
                        for state in [State::Unchecked, State::Checked, State::Mixed] {
                            let tick = Tick {
                                on: state == State::Checked,
                                enabled: !s.disabled,
                                focused: s.focused,
                            };
                            let draw = |p: &mut Painter| {
                                check::draw_tick_state_shaped(p, &pal, tick_r, state, tick, k)
                            };
                            let b = k.bounds(tick_r);
                            assert!(fits(60, 50, b, &draw), "tick box {state:?} {at}");
                        }
                        // A switch, off and on, still and part of the way across.
                        let slook = toggle::Look {
                            hovered: s.hovered,
                            focused: s.focused,
                            disabled: s.disabled,
                            ..toggle::Look::default()
                        };
                        for sw in switches {
                            let b = k.bounds(sw);
                            for on in [false, true] {
                                let draw = |p: &mut Painter| {
                                    let t = Toggle::new(on);
                                    toggle::draw_toggle_shaped(p, &pal, sw, &t, slook, k)
                                };
                                assert!(fits(70, 50, b, &draw), "switch {on} {sw:?} {at}");
                            }
                            let moving = |p: &mut Painter| switch_moving(p, &pal, sw, slook, k);
                            assert!(fits(70, 50, b, &moving), "switch moving {sw:?} {at}");
                            let style = k.switch_style(&pal, s).unwrap();
                            for t in [0.25, 0.5, 0.75] {
                                let draw = |p: &mut Painter| paint_switch(p, sw, &style, t);
                                assert!(fits(70, 50, b, &draw), "switch at {t} {sw:?} {at}");
                            }
                        }
                    }
                }
            }
        }
    }
    // The margin is there to be used: in use a box of the first two kinds, a tick box and a
    // switch draw past their rectangle.
    for pal in [DARK, LIGHT] {
        let r = Rect::new(20.0, 15.0, 150.0, 30.0);
        let tick_r = Rect::new(20.0, 15.0, 16.0, 16.0);
        let sw_r = Rect::new(20.0, 15.0, TOGGLE_W, TOGGLE_H);
        for k in KINDS {
            for scale in [1.0, 1.5] {
                let used = ST[2];
                let blank = draw_page(&pal, 200, 70, scale, |_| {});
                let look = field::Look {
                    focused: true,
                    ..field::Look::default()
                };
                let got = draw_page(&pal, 200, 70, scale, |p| {
                    let mut f = field_with("abc");
                    field::draw_shaped(p, &pal, r, &mut f, look, true, k, false)
                });
                let d = Dropdown::new([(1, "One")], 1);
                let dlook = dropdown::Look {
                    focused: true,
                    ..dropdown::Look::default()
                };
                let lit = draw_page(&pal, 200, 70, scale, |p| {
                    dropdown::draw_dropdown_shaped(p, &pal, r, &d, dlook, k)
                });
                if matches!(k, ControlShape::Outlined | ControlShape::SoftFilled) {
                    let what = format!("{k:?} {used:?} never uses the margin");
                    assert!(touches_outside(&blank, &got, r, scale), "field {what}");
                    assert!(touches_outside(&blank, &lit, r, scale), "drop-down {what}");
                }
                let blank = draw_page(&pal, 60, 50, scale, |_| {});
                let got = draw_page(&pal, 60, 50, scale, |p| {
                    check::draw_tick_shaped(p, &pal, tick_r, Tick::new(false).with_focus(), k)
                });
                assert!(
                    touches_outside(&blank, &got, tick_r, scale),
                    "tick box {k:?}"
                );
                let blank = draw_page(&pal, 70, 50, scale, |_| {});
                let got = draw_page(&pal, 70, 50, scale, |p| {
                    let slook = toggle::Look {
                        focused: true,
                        ..toggle::Look::default()
                    };
                    toggle::draw_toggle_shaped(p, &pal, sw_r, &Toggle::new(true), slook, k)
                });
                assert!(touches_outside(&blank, &got, sw_r, scale), "switch {k:?}");
            }
        }
    }
}

#[test]
fn a_pressed_high_contrast_switch_keeps_the_standard_pressed_look() {
    let r = Rect::new(20.0, 15.0, TOGGLE_W, TOGGLE_H);
    let t = Toggle::new(false);
    let hovered = toggle::Look {
        hovered: true,
        ..toggle::Look::default()
    };
    let pressed = toggle::Look {
        pressed: true,
        ..hovered
    };
    for pal in [HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT] {
        let plain = |look| {
            draw_page(&pal, 80, 50, 1.0, |p| {
                toggle::draw_toggle(p, &pal, r, &t, look)
            })
        };
        let expected = plain(pressed);
        assert!(expected.pixels != plain(hovered).pixels);
        for shape in KINDS {
            let shaped = draw_page(&pal, 80, 50, 1.0, |p| {
                toggle::draw_toggle_shaped(p, &pal, r, &t, pressed, shape)
            });
            same(&expected, &shaped, shape.name());
        }
    }
}

#[test]
fn a_checked_shaped_tick_box_with_no_area_paints_nothing_in_high_contrast() {
    let r = Rect::new(20.0, 15.0, 0.0, 16.0);
    // A stray check is invisible on backgrounds that match `on_accent`.
    let background = |p: &mut Painter| p.fill(Rect::new(0.0, 0.0, 60.0, 50.0), [120; 3]);
    for pal in [HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT] {
        let blank = draw_page(&pal, 60, 50, 1.0, background);
        for shape in ControlShape::ALL {
            let checked = draw_page(&pal, 60, 50, 1.0, |p| {
                background(p);
                check::draw_tick_shaped(p, &pal, r, Tick::new(true).with_focus(), shape)
            });
            same(&blank, &checked, shape.name());
        }
    }
}

fn assert_clear_button_does_not_paint_outside_damage(r: Rect) {
    let pal = LIGHT;
    let look = field::Look {
        hovered_clear: true,
        ..field::Look::default()
    };
    let mut gfx = Gfx::new();
    let damage = field_with("abc").damage_rect(r).unwrap();
    let plain_fits = stays_within(&mut gfx, &pal, 140, 50, 1.0, damage, &|p| {
        field::draw(p, &pal, r, &mut field_with("abc"), look, false)
    });
    let shaped_fit = KINDS.map(|shape| {
        let damage = join(damage, shape.bounds(r));
        stays_within(&mut gfx, &pal, 140, 50, 1.0, damage, &|p| {
            field::draw_shaped(
                p,
                &pal,
                r,
                &mut field_with("abc"),
                look,
                false,
                shape,
                false,
            )
        })
    });
    assert!(
        plain_fits && shaped_fit.into_iter().all(|fits| fits),
        "field fits its damage with plain drawing {plain_fits} and with {KINDS:?} {shaped_fit:?}"
    );
}

#[test]
fn a_narrow_field_does_not_draw_or_hit_its_clear_button() {
    let r = Rect::new(20.0, 15.0, 10.0, 20.0);
    assert_clear_button_does_not_paint_outside_damage(r);
    let mut f = field_with("abc");
    assert_eq!(f.clear_rect(r), None);
    assert_eq!(f.press(r, r.x + 4.0, r.cy()), field::Hit::Text);
    assert!(!f.release(r, r.x + 4.0, r.cy()));
    assert_eq!(f.field().text(), "abc");

    let mut f = f.with_trailing_room(12.0);
    let mut fits = Rect::new(
        r.x,
        r.y,
        field::CLEAR + field::CLEAR_PAD + 12.0,
        field::HEIGHT,
    );
    let clear = f.clear_rect(fits).unwrap();
    assert_eq!(clear.x, r.x);
    assert_eq!(f.press(fits, clear.cx(), clear.cy()), field::Hit::Clear);
    fits.w -= 1.0;
    assert_eq!(f.clear_rect(fits), None);
    assert!(!f.release(fits, clear.cx(), clear.cy()));
    assert_eq!(f.field().text(), "abc");
}

#[test]
fn a_short_field_does_not_draw_or_hit_its_clear_button() {
    let short = Rect::new(20.0, 15.0, 100.0, 10.0);
    assert_clear_button_does_not_paint_outside_damage(short);

    let mut f = field_with("abc");
    let fits = Rect::new(short.x, short.y, short.w, field::CLEAR);
    let clear = f.clear_rect(fits).unwrap();
    assert_eq!(clear.y, fits.y);
    assert_eq!(clear.bottom(), fits.bottom());

    assert_eq!(f.clear_rect(short), None);
    assert_eq!(f.press(short, clear.cx(), short.cy()), field::Hit::Text);
    assert_eq!(f.press(fits, clear.cx(), clear.cy()), field::Hit::Clear);
    assert!(!f.release(short, clear.cx(), short.cy()));
    assert_eq!(f.field().text(), "abc");
}

#[test]
fn a_narrow_dropdown_keeps_the_selected_dot_and_arrow_within_its_damage() {
    let pal = LIGHT;
    let r = Rect::new(20.0, 15.0, 10.0, 20.0);
    let dot = [220, 36, 120];
    let dropdown = Dropdown::new([(1, "One")], 1).with_dot(0, dot);
    let look = dropdown::Look::default();
    let mut gfx = Gfx::new();

    let plain_fits = stays_within(&mut gfx, &pal, 60, 50, 1.0, r, &|p| {
        dropdown::draw_dropdown(p, &pal, r, &dropdown, look);
    });
    let shaped_fit = KINDS.map(|shape| {
        stays_within(&mut gfx, &pal, 60, 50, 1.0, shape.bounds(r), &|p| {
            dropdown::draw_dropdown_shaped(p, &pal, r, &dropdown, look, shape);
        })
    });
    assert!(
        plain_fits && shaped_fit.into_iter().all(|fits| fits),
        "drop-down fits its damage with plain drawing {plain_fits} and with {KINDS:?} {shaped_fit:?}"
    );

    // This width shows only the left part of the dot. It should still show its colour.
    let r = Rect::new(r.x, r.y, 17.0, r.h);
    let drawn = draw_page(&pal, 60, 50, 1.0, |p| {
        dropdown::draw_dropdown_shaped(p, &pal, r, &dropdown, look, ControlShape::WindowsStock);
    });
    assert_eq!(pixel(&drawn, 35, 25), dot);
    assert_eq!(pixel(&drawn, 37, 25), pal.pane);
}

const MULTILINE_ERROR: &str = "Invalid value\nUse a shorter value\nTry again";

#[test]
fn the_error_band_shows_the_joined_message_and_elides_it_to_the_available_width() {
    let pal = LIGHT;
    let full = "Invalid value Use a shorter value Try again";
    let narrow = 155.0;
    let mut bmp = Bitmap::new(1, 1);
    let mut gfx = fixed_gfx();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    assert!(p.measure(Face::Ui, field::ERROR_TEXT, full) <= 400.0 - 17.0);
    let elided = p.elide(Face::Ui, field::ERROR_TEXT, full, narrow - 17.0);
    assert_ne!(elided, full);
    assert!(elided.ends_with('…'));

    let draw = |width, message, is_number| {
        let mut bmp = Bitmap::new(440, 75);
        let mut gfx = fixed_gfx();
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.fill(Rect::new(0.0, 0.0, 440.0, 75.0), pal.pane);
            let r = Rect::new(20.0, 15.0, width, 32.0);
            if is_number {
                let mut n = NumberField::new(0.0, 10.0, 1.0, 4.0);
                n.set_error(message);
                number::draw(&mut p, &pal, r, &mut n, number::Look::default(), false);
            } else {
                let mut f = field_with("Value");
                f.set_error(message);
                field::draw(&mut p, &pal, r, &mut f, field::Look::default(), false);
            }
        }
        bmp
    };
    for is_number in [false, true] {
        for (width, input, want) in [
            (400.0, MULTILINE_ERROR, full),
            (narrow, MULTILINE_ERROR, elided.as_str()),
            (
                400.0,
                "\r\n \tInvalid  value \t\r\n\t Use a shorter value\n\nTry again\n",
                "Invalid  value Use a shorter value Try again",
            ),
        ] {
            let expected = draw(width, want, is_number);
            assert_ne!(expected.pixels, draw(width, "", is_number).pixels);
            same(&draw(width, input, is_number), &expected, input);
        }
    }
}

#[test]
fn a_grid_of_control_contents_fits_the_reported_damage() {
    let pal = LIGHT;
    let mut gfx = fixed_gfx();
    let mut escaped = Vec::new();
    for shape in ControlShape::ALL {
        for (scale, offset) in [(1.0, 0.0), (1.25, 0.4), (1.5, 0.4), (2.0, 0.4)] {
            for (w, h) in [
                (1.0, 1.0),
                (2.0, 16.0),
                (10.0, 20.0),
                (6.0, 50.0),
                (17.0, 10.0),
                (100.0, 4.0),
                (100.0, 10.0),
                (100.0, 32.0),
                (150.0, 32.0),
            ] {
                let r = Rect::new(20.0 + offset, 15.0 + offset, w, h);
                let bounds = shape.bounds(r);
                let mut check = |damage, label, option, draw: &dyn Fn(&mut Painter)| {
                    if !stays_within(&mut gfx, &pal, 180, 90, scale, damage, draw) {
                        escaped.push(format!("{shape:?} at {scale}: {label} {w}x{h} ({option})"));
                    }
                };
                // At rest the mark and the box fit the frame itself in every shape.
                check(r, "tick box", "checked", &|p| {
                    check::draw_tick_shaped(p, &pal, r, Tick::new(true), shape);
                });
                for dot in [false, true] {
                    let mut dropdown = Dropdown::new([(1, "Value")], 1);
                    dropdown.set_dot(0, dot.then_some([220, 36, 120]));
                    check(
                        bounds,
                        "drop-down",
                        if dot { "dot" } else { "no dot" },
                        &|p| {
                            dropdown::draw_dropdown_shaped(
                                p,
                                &pal,
                                r,
                                &dropdown,
                                dropdown::Look::default(),
                                shape,
                            );
                        },
                    );
                }
                for error in [false, true] {
                    let message = if error { "multiline error" } else { "no error" };
                    let make_number = || {
                        let mut n = NumberField::new(0.0, 10.0, 1.0, 4.0);
                        if error {
                            n.set_error(MULTILINE_ERROR);
                        }
                        n
                    };
                    check(
                        join(bounds, make_number().damage_rect(r).unwrap()),
                        "number",
                        message,
                        &|p| {
                            let look = number::Look {
                                focused: true,
                                hovered: number::Hit::Up,
                                ..number::Look::default()
                            };
                            number::draw_shaped(p, &pal, r, &mut make_number(), look, true, shape);
                        },
                    );
                    for (round, icon, label) in [
                        (false, false, "field"),
                        (false, true, "field with icon"),
                        (true, false, "pill field"),
                        (true, true, "pill field with icon"),
                    ] {
                        let make_field = || {
                            let mut f = field_with("Value");
                            if round {
                                f = f.with_round_ends();
                            }
                            if icon {
                                f = f.with_icon(crate::glyph::IMAGE);
                            }
                            if error {
                                f.set_error(MULTILINE_ERROR);
                            }
                            f
                        };
                        check(
                            join(bounds, make_field().damage_rect(r).unwrap()),
                            label,
                            message,
                            &|p| {
                                let look = field::Look {
                                    focused: true,
                                    hovered_clear: true,
                                    ..field::Look::default()
                                };
                                field::draw_shaped(
                                    p,
                                    &pal,
                                    r,
                                    &mut make_field(),
                                    look,
                                    true,
                                    shape,
                                    false,
                                );
                            },
                        );
                    }
                }
            }
        }
    }
    assert!(
        escaped.is_empty(),
        "drawing escaped the damage rectangle:\n{}",
        escaped.join("\n")
    );
}

#[test]
fn clearing_multiline_errors_with_partial_damage_matches_a_clean_frame() {
    let pal = LIGHT;
    let r = Rect::new(20.0, 15.0, 150.0, 32.0);
    let mut gfx = fixed_gfx();
    let mut compare = |damage: Rect, draw: &mut dyn FnMut(&mut Painter, bool)| {
        let page = Rect::new(0.0, 0.0, 180.0, 85.0);
        let mut partial = Bitmap::new(180, 85);
        let mut clean = Bitmap::new(180, 85);
        {
            let mut p = Painter::new(&mut partial, &mut gfx, 1.0);
            p.fill(page, pal.pane);
            draw(&mut p, false);
            let (x0, y0, x1, y1) = device_out(damage, 1.0);
            p.clip_to_dev(x0, y0, x1, y1);
            p.fill(page, pal.pane);
            draw(&mut p, true);
        }
        {
            let mut p = Painter::new(&mut clean, &mut gfx, 1.0);
            p.fill(page, pal.pane);
            draw(&mut p, true);
        }
        partial.pixels == clean.pixels
    };

    let mut f = field_with("Value");
    f.set_error(MULTILINE_ERROR);
    let field_matches = compare(f.damage_rect(r).unwrap(), &mut |p, clear| {
        if clear {
            f.clear_error();
        }
        field::draw(p, &pal, r, &mut f, field::Look::default(), false);
    });
    let mut n = NumberField::new(0.0, 10.0, 1.0, 4.0);
    n.set_error(MULTILINE_ERROR);
    let number_matches = compare(n.damage_rect(r).unwrap(), &mut |p, clear| {
        if clear {
            n.clear_error();
        }
        number::draw(p, &pal, r, &mut n, number::Look::default(), false);
    });
    assert!(
        field_matches && number_matches,
        "cleared error matches clean frame: field={field_matches}, number={number_matches}"
    );
}

#[test]
fn a_switch_shadow_stays_within_the_bounds_at_a_sixteenth_scale() {
    let r = Rect::new(20.0, 15.0, TOGGLE_W, TOGGLE_H);
    let pal = LIGHT;
    let scale = 1.0 / 16.0;
    let mut gfx = Gfx::new();
    for shape in [ControlShape::Outlined, ControlShape::SoftFilled] {
        let style = shape.switch_style(&pal, ST[0]).unwrap();
        let no_shadow = SwitchStyle {
            shadow: None,
            ..style
        };
        let drawn = draw_page(&pal, 96, 80, scale, |p| paint_switch(p, r, &style, 0.0));
        let bare = draw_page(&pal, 96, 80, scale, |p| paint_switch(p, r, &no_shadow, 0.0));
        assert!(
            drawn.pixels != bare.pixels,
            "{}: the shadow is visible",
            shape.name()
        );
        assert!(
            stays_within(&mut gfx, &pal, 96, 80, scale, shape.bounds(r), &|p| {
                paint_switch(p, r, &style, 0.0);
            }),
            "{}: the shadow fits the damage",
            shape.name()
        );
    }
}

#[test]
fn a_moved_and_shrunk_field_redrawn_over_both_damage_areas_matches_a_clean_frame() {
    let (old, new) = (
        Rect::new(20.3, 35.6, 150.0, 30.0),
        Rect::new(30.5, 12.5, 90.0, 25.0),
    );
    let (old_shape, new_shape) = (ControlShape::Outlined, ControlShape::WindowsStock);
    let (pal, scale) = (DARK, 1.25);
    let page = Rect::new(0.0, 0.0, 200.0, 100.0);
    let mut old_field = field_with("Before");
    old_field.set_error("Invalid value");
    let old_damage = join(old_shape.bounds(old), old_field.damage_rect(old).unwrap());
    let mut new_field = field_with("After");
    let new_damage = join(new_shape.bounds(new), new_field.damage_rect(new).unwrap());
    let mut draw_new = |p: &mut Painter| {
        field::draw_shaped(
            p,
            &pal,
            new,
            &mut new_field,
            field::Look::default(),
            false,
            new_shape,
            false,
        );
    };
    let mut partial = draw_page(&pal, 200, 100, scale, |p| {
        let focused = field::Look {
            focused: true,
            ..field::Look::default()
        };
        field::draw_shaped(
            p,
            &pal,
            old,
            &mut old_field,
            focused,
            true,
            old_shape,
            false,
        );
    });
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut partial, &mut gfx, scale);
        let (x0, y0, x1, y1) = device_out(join(old_damage, new_damage), scale);
        p.clip_to_dev(x0, y0, x1, y1);
        p.fill(page, pal.pane);
        draw_new(&mut p);
    }
    let clean = draw_page(&pal, 200, 100, scale, draw_new);
    same(&clean, &partial, "second frame");
}

#[test]
fn a_narrow_switch_keeps_its_knob_inside_its_rectangle() {
    // A switch narrower than it is tall: the knob's diameter is the width less the insets, so
    // it stays inside the rectangle, off and on, and the bounds hold its shadow.
    let sw = Rect::new(20.0, 15.0, 10.0, 20.0);
    let pal = DARK;
    for k in KINDS {
        let style = SwitchStyle {
            shadow: None,
            ..k.switch_style(&pal, ST[0]).unwrap()
        };
        for t in [0.0, 1.0] {
            let bmp = draw_page(&pal, 70, 50, 1.0, |p| {
                paint_switch(p, sw, &style, t);
            });
            // The stock knob is a 2 px circle here. Even its partly covered pixels count.
            let track = draw_page(&pal, 70, 50, 1.0, |p| {
                let no_knob = SwitchStyle {
                    inset: sw.w / 2.0,
                    ..style
                };
                paint_switch(p, sw, &no_knob, t);
            });
            let mut knob_visible = false;
            for y in 0..50 {
                for x in 0..70 {
                    if pixel(&bmp, x, y) != pixel(&track, x, y) {
                        knob_visible = true;
                        assert!(
                            (20..30).contains(&x) && (15..35).contains(&y),
                            "{k:?} at {t}: the knob at {x},{y}"
                        );
                    }
                }
            }
            assert!(knob_visible, "{k:?} at {t}: the knob is visible");
        }
    }
    // Outlined: the 3 px all round (12 to 38 down), the shadow of the 6 px knob (16 to 34
    // across), and the standard switch's 14 px knob, which a high-contrast palette draws 4 px
    // from either end of so narrow a rectangle (12 to 38 across).
    assert_eq!(
        ControlShape::Outlined.bounds(sw),
        Rect::new(12.0, 12.0, 26.0, 26.0)
    );
}

/// A switch drawn part of the way across: turned on at rest, then off, and drawn 48 ms into the
/// slide (the first frame is drawn with nothing showing, so only the moving one paints).
fn switch_moving(p: &mut Painter, pal: &Palette, r: Rect, look: toggle::Look, k: ControlShape) {
    use crate::anim::{Animator, Clock, ManualClock};
    let clock = ManualClock::new();
    let mut anim = Animator::new();
    let frame = |p: &mut Painter, on: bool, anim: &mut Animator| {
        anim.begin_frame(clock.now());
        let t = Toggle::new(on);
        toggle::draw_toggle_animated_shaped(p, pal, anim, "s", r, &t, look, k);
        anim.end_frame();
    };
    let hidden = p.clip_to_dev(0, 0, 0, 0);
    frame(p, true, &mut anim);
    for _ in 0..2 {
        clock.advance_ms(16);
        frame(p, false, &mut anim);
    }
    p.restore(hidden);
    clock.advance_ms(16);
    frame(p, false, &mut anim);
}

#[test]
fn an_animated_outlined_switch_has_a_knob_between_the_ends_mid_slide() {
    let r = Rect::new(10.0, 10.0, TOGGLE_W, TOGGLE_H);
    let pal = DARK;
    let look = toggle::Look::default();
    let shape = ControlShape::Outlined;
    let knob = shape.switch_style(&pal, ST[0]).unwrap().knob_off;
    let knob_left = |bmp: &Bitmap| {
        (0..bmp.width as usize)
            .find(|&x| pixel(bmp, x, 20) == knob)
            .expect("the knob is visible")
    };
    let at_rest = |on| {
        let end = draw_page(&pal, 70, 40, 1.0, |p| {
            toggle::draw_toggle_shaped(p, &pal, r, &Toggle::new(on), look, shape);
        });
        knob_left(&end)
    };
    let moving = draw_page(&pal, 70, 40, 1.0, |p| {
        switch_moving(p, &pal, r, look, shape)
    });
    let (off, mid, on) = (at_rest(false), knob_left(&moving), at_rest(true));
    assert!(
        off < mid && mid < on,
        "knob left at off {off}, mid-slide {mid}, on {on}"
    );
}

/// `r` in device px at `scale`, rounded outwards as the host rounds a redraw request.
fn device_out(r: Rect, scale: f32) -> (i32, i32, i32, i32) {
    (
        (r.x * scale).floor() as i32,
        (r.y * scale).floor() as i32,
        (r.right() * scale).ceil() as i32,
        (r.bottom() * scale).ceil() as i32,
    )
}

/// Whether `draw` paints nothing past `bounds`: a `w` x `h` page at `scale` drawn whole, and the
/// same page drawn with its clip set to `bounds` (in device px, rounded outwards as the host
/// rounds a redraw request), are the same pixels.
fn stays_within(
    gfx: &mut Gfx,
    pal: &Palette,
    w: u32,
    h: u32,
    scale: f32,
    bounds: Rect,
    draw: &dyn Fn(&mut Painter),
) -> bool {
    let mut page = |clip: Option<(i32, i32, i32, i32)>| {
        let mut bmp = Bitmap::new((w as f32 * scale) as u32, (h as f32 * scale) as u32);
        {
            let mut p = Painter::new(&mut bmp, gfx, scale);
            p.fill(Rect::new(0.0, 0.0, w as f32, h as f32), pal.pane);
            if let Some((x0, y0, x1, y1)) = clip {
                p.clip_to_dev(x0, y0, x1, y1);
            }
            draw(&mut p);
        }
        bmp
    };
    let whole = page(None);
    let cut = page(Some(device_out(bounds, scale)));
    whole.pixels == cut.pixels
}

/// Whether any pixel that changed from `blank` lies outside `r`: the margin is there to be used.
fn touches_outside(blank: &Bitmap, got: &Bitmap, r: Rect, scale: f32) -> bool {
    assert_eq!((blank.width, blank.height), (got.width, got.height));
    for y in 0..got.height as usize {
        for x in 0..got.width as usize {
            let i = 4 * (y * got.width as usize + x);
            if got.pixels[i..i + 4] != blank.pixels[i..i + 4] {
                let (lx, ly) = (x as f32 / scale, y as f32 / scale);
                if lx < r.x || lx >= r.right() || ly < r.y || ly >= r.bottom() {
                    return true;
                }
            }
        }
    }
    false
}

// ---- the pixels --------------------------------------------------------------------------------

/// A text box in `BOX` on the pane at scale 1.
fn field_page(pal: &Palette, k: ControlShape, s: ControlState) -> Bitmap {
    let look = field::Look {
        focused: s.focused,
        disabled: s.disabled,
        ..field::Look::default()
    };
    draw_page(pal, 180, 60, 1.0, |p| {
        let mut f = FramedField::new();
        field::draw_shaped(p, pal, BOX, &mut f, look, false, k, s.hovered)
    })
}

#[test]
fn an_outlined_field_has_the_darker_fill_the_wash_edge_and_the_ring() {
    for pal in [DARK, LIGHT] {
        let fill = ControlShape::Outlined
            .box_style(&pal, BoxPart::Field, ST[0])
            .unwrap()
            .fill
            .color;
        let (mx, top) = (100usize, 10usize);
        let rest = field_page(&pal, ControlShape::Outlined, ST[0]);
        assert_eq!(pixel(&rest, mx, 25), fill, "interior");
        let edge = over(fill, ink(&pal), w(&pal, 2));
        assert!(near(pixel(&rest, mx, top), edge, 2), "edge");
        assert_eq!(
            pixel(&rest, mx, top - 1),
            pal.pane,
            "nothing outside at rest"
        );
        let hot = field_page(&pal, ControlShape::Outlined, ST[1]);
        let edge = over(fill, ink(&pal), w(&pal, 3));
        assert!(near(pixel(&hot, mx, top), edge, 2), "hover edge");
        let used = field_page(&pal, ControlShape::Outlined, ST[2]);
        assert!(near(pixel(&used, mx, top), pal.accent, 2), "accent edge");
        for y in [top - 1, top - 2, top - 3] {
            let ring = over(pal.pane, pal.accent, 0.32);
            assert!(near(pixel(&used, mx, y), ring, 3), "ring row {y}");
        }
        assert_eq!(pixel(&used, mx, top - 4), pal.pane, "the ring is 3 px");
        let off = field_page(&pal, ControlShape::Outlined, ST[3]);
        assert_eq!(pixel(&off, mx, top - 2), pal.pane, "no ring disabled");
    }
}

#[test]
fn a_soft_field_is_a_wash_with_no_edge_and_a_solid_ring() {
    for pal in [DARK, LIGHT] {
        let rest = field_page(&pal, ControlShape::SoftFilled, ST[0]);
        let want = over(pal.pane, ink(&pal), w(&pal, 1));
        assert!(near(pixel(&rest, 100, 25), want, 2));
        assert!(
            near(pixel(&rest, 100, 10), want, 2),
            "no edge: the fill reaches the box's own edge"
        );
        let hot = field_page(&pal, ControlShape::SoftFilled, ST[1]);
        let want = over(pal.pane, ink(&pal), w(&pal, 2));
        assert!(near(pixel(&hot, 100, 25), want, 2));
        let used = field_page(&pal, ControlShape::SoftFilled, ST[2]);
        assert_eq!(pixel(&used, 100, 9), pal.accent);
        assert_eq!(pixel(&used, 100, 8), pal.accent);
        assert_eq!(pixel(&used, 100, 7), pal.pane);
    }
}

#[test]
fn a_stock_field_has_a_stronger_bottom_edge_that_turns_accent_in_use() {
    for pal in [DARK, LIGHT] {
        let fill = over(pal.pane, ink(&pal), w(&pal, 0));
        let rest = field_page(&pal, ControlShape::WindowsStock, ST[0]);
        assert!(near(pixel(&rest, 100, 25), fill, 2));
        let top = over(fill, ink(&pal), w(&pal, 1));
        assert!(near(pixel(&rest, 100, 10), top, 2), "top edge 10%");
        let bottom = over(fill, ink(&pal), w(&pal, 4));
        assert!(near(pixel(&rest, 100, 39), bottom, 2), "bottom edge 55%");
        let used = field_page(&pal, ControlShape::WindowsStock, ST[2]);
        assert_eq!(pixel(&used, 100, 39), pal.accent);
        assert_eq!(pixel(&used, 100, 38), pal.accent);
        assert!(near(pixel(&used, 100, 37), fill, 2));
        assert!(near(pixel(&used, 100, 10), top, 2));
    }
}

#[test]
fn a_shaped_field_with_an_error_has_the_error_ink_edge() {
    for pal in [DARK, LIGHT] {
        let ink_c = field::error_ink(&pal, false);
        for k in KINDS {
            let mut f = FramedField::new();
            f.set_error("No");
            let page = draw_page(&pal, 180, 60, 1.0, |p| {
                let look = field::Look::default();
                field::draw_shaped(p, &pal, BOX, &mut f, look, false, k, false)
            });
            assert!(near(pixel(&page, 100, 10), ink_c, 2), "{k:?}");
        }
    }
}

#[test]
fn a_tick_box_is_outlined_washed_or_stocked_and_an_on_box_is_the_accent() {
    let r = Rect::new(10.0, 10.0, 16.0, 16.0);
    for pal in [DARK, LIGHT] {
        let cell = |k, tick| {
            draw_page(&pal, 40, 40, 1.0, |p| {
                check::draw_tick_shaped(p, &pal, r, tick, k)
            })
        };
        let o = cell(ControlShape::Outlined, Tick::new(false));
        assert_eq!(pixel(&o, 18, 10), pal.muted, "outline");
        assert_eq!(pixel(&o, 18, 18), pal.pane, "no fill");
        let s = cell(ControlShape::SoftFilled, Tick::new(false));
        let wash = over(pal.pane, ink(&pal), w(&pal, 2));
        assert!(near(pixel(&s, 18, 12), wash, 2));
        assert!(near(pixel(&s, 18, 10), wash, 2), "no edge");
        let t = cell(ControlShape::WindowsStock, Tick::new(false));
        let edge = over(pal.pane, ink(&pal), w(&pal, 4));
        assert!(near(pixel(&t, 18, 10), edge, 2));
        assert_eq!(pixel(&t, 18, 18), pal.pane);
        for k in KINDS {
            let on = cell(k, Tick::new(true));
            assert_eq!(pixel(&on, 12, 18), pal.accent, "{k:?} on");
            // The check is drawn over the centre: something other than the accent.
            let has_mark = (14..24).any(|x| (14..24).any(|y| pixel(&on, x, y) != pal.accent));
            assert!(has_mark, "{k:?}: the tick shows");
        }
        for k in KINDS {
            let used = cell(k, Tick::new(false).with_focus());
            assert_eq!(pixel(&used, 18, 9), pal.accent, "{k:?} ring");
            assert_eq!(pixel(&used, 18, 8), pal.accent, "{k:?} ring");
            assert_eq!(pixel(&used, 18, 7), pal.pane, "{k:?} ring is 2 px");
        }
    }
}

#[test]
fn a_disabled_unticked_box_is_drawn_as_the_standard_one_is() {
    let r = Rect::new(10.0, 10.0, 16.0, 16.0);
    for pal in [DARK, LIGHT] {
        let std = |tick| draw_page(&pal, 40, 40, 1.0, |p| check::draw_tick(p, &pal, r, tick));
        for k in KINDS {
            // `tick_style` answers None, and the pixels are the standard's.
            assert_eq!(k.tick_style(&pal, false, ST[3]), None, "{k:?}");
            let shaped = draw_page(&pal, 40, 40, 1.0, |p| {
                check::draw_tick_shaped(p, &pal, r, Tick::disabled(false), k)
            });
            same(&std(Tick::disabled(false)), &shaped, "a disabled off box");
        }
        // The quiet on box and the quiet mixed box were the standard's already; they stay.
        let std_on = draw_page(&pal, 40, 40, 1.0, |p| {
            check::draw_tick(p, &pal, r, Tick::disabled(true))
        });
        let std_mixed = draw_page(&pal, 40, 40, 1.0, |p| {
            check::draw_tick_mixed(p, &pal, r, Tick::disabled(false))
        });
        for k in KINDS {
            let on = draw_page(&pal, 40, 40, 1.0, |p| {
                check::draw_tick_shaped(p, &pal, r, Tick::disabled(true), k)
            });
            same(&std_on, &on, "a disabled on box");
            let mixed = draw_page(&pal, 40, 40, 1.0, |p| {
                check::draw_tick_mixed_shaped(p, &pal, r, Tick::disabled(false), k)
            });
            same(&std_mixed, &mixed, "a disabled mixed box");
        }
    }
}

#[test]
fn a_mixed_shaped_box_is_filled_with_the_bar_across() {
    let r = Rect::new(10.0, 10.0, 16.0, 16.0);
    let pal = LIGHT;
    for k in KINDS {
        let bmp = draw_page(&pal, 40, 40, 1.0, |p| {
            check::draw_tick_state_shaped(p, &pal, r, State::Mixed, Tick::new(false), k)
        });
        assert_eq!(pixel(&bmp, 12, 18), pal.accent);
        assert_eq!(pixel(&bmp, 18, 18), pal.on_accent, "the bar");
    }
}

#[test]
fn the_switches_have_a_filled_track_and_a_white_knob_or_an_outline_and_a_small_knob() {
    let r = Rect::new(10.0, 10.0, TOGGLE_W, TOGGLE_H);
    let cy = 20usize;
    for pal in [DARK, LIGHT] {
        let cell = |k, on, look| {
            draw_page(&pal, 70, 40, 1.0, |p| {
                toggle::draw_toggle_shaped(p, &pal, r, &Toggle::new(on), look, k)
            })
        };
        let look = toggle::Look::default();
        for k in [ControlShape::Outlined, ControlShape::SoftFilled] {
            let off = cell(k, false, look);
            let track = over(pal.pane, ink(&pal), w(&pal, 2));
            assert!(near(pixel(&off, 40, cy), track, 2), "track");
            assert_eq!(pixel(&off, 20, cy), [255; 3], "the white knob at the left");
            assert!(
                near(pixel(&off, 10 + 36, cy), track, 2),
                "the knob is not at the right"
            );
            let on = cell(k, true, look);
            assert_eq!(pixel(&on, 15, cy), pal.accent, "accent track");
            assert_eq!(pixel(&on, 40, cy), [255; 3], "the white knob at the right");
        }
        let off = cell(ControlShape::WindowsStock, false, look);
        assert_eq!(pixel(&off, 40, cy), pal.pane, "no track fill");
        let edge = over(pal.pane, ink(&pal), w(&pal, 4));
        assert!(near(pixel(&off, 30, 10), edge, 2), "edge 55%");
        assert_eq!(pixel(&off, 20, cy), pal.muted, "the small knob");
        let on = cell(ControlShape::WindowsStock, true, look);
        assert_eq!(pixel(&on, 15, cy), pal.accent);
        assert_eq!(pixel(&on, 40, cy), pal.on_accent);
        // Hover and press change nothing in a shaped switch.
        let hot = toggle::Look {
            hovered: true,
            pressed: true,
            ..look
        };
        let k = ControlShape::Outlined;
        same(&cell(k, true, look), &cell(k, true, hot), "hover");
    }
}

#[test]
fn a_disabled_shaped_switch_is_washed_and_a_focused_one_has_a_ring() {
    let r = Rect::new(10.0, 10.0, TOGGLE_W, TOGGLE_H);
    let pal = DARK;
    let draw = |k, look| {
        draw_page(&pal, 70, 40, 1.0, |p| {
            let t = Toggle::new(true);
            toggle::draw_toggle_shaped(p, &pal, r, &t, look, k)
        })
    };
    let live = draw(ControlShape::SoftFilled, toggle::Look::default());
    let dis = draw(
        ControlShape::SoftFilled,
        toggle::Look {
            disabled: true,
            ..toggle::Look::default()
        },
    );
    assert!(near(
        pixel(&dis, 15, 20),
        over(pal.accent, pal.popup, 0.55),
        2
    ));
    assert_ne!(pixel(&dis, 15, 20), pixel(&live, 15, 20));
    // In use: a solid 2 px accent ring, outlined and soft alike.
    for k in [ControlShape::Outlined, ControlShape::SoftFilled] {
        let ring = draw(
            k,
            toggle::Look {
                focused: true,
                ..toggle::Look::default()
            },
        );
        assert_eq!(pixel(&ring, 30, 9), pal.accent, "{k:?}");
        assert_eq!(pixel(&ring, 30, 8), pal.accent, "{k:?}");
        assert_eq!(pixel(&ring, 30, 7), pal.pane, "{k:?} ring is 2 px");
        assert_eq!(pixel(&live, 30, 9), pal.pane);
        // The lower ring, under the knob (at the right, 32 to 48) and before the corner (from
        // 40): the knob's shadow falls across the ring's rows, and the ring is painted over it.
        for x in [36, 38] {
            assert_eq!(pixel(&ring, x, 30), pal.accent, "{k:?} lower ring at {x}");
            assert_eq!(pixel(&ring, x, 31), pal.accent, "{k:?} lower ring at {x}");
            assert_ne!(
                pixel(&live, x, 30),
                pal.pane,
                "{k:?}: the shadow reaches the row"
            );
        }
    }
}

#[test]
fn an_animated_shaped_switch_at_rest_is_the_still_one_and_standard_is_the_plain_animation() {
    use crate::anim::{Animator, Clock, ManualClock};
    let r = Rect::new(10.0, 10.0, TOGGLE_W, TOGGLE_H);
    let pal = LIGHT;
    let look = toggle::Look::default();
    for on in [false, true] {
        let t = Toggle::new(on);
        let still = draw_page(&pal, 70, 40, 1.0, |p| {
            toggle::draw_toggle_shaped(p, &pal, r, &t, look, ControlShape::Outlined)
        });
        let mut anim = Animator::new();
        anim.begin_frame(ManualClock::new().now());
        let moving = draw_page(&pal, 70, 40, 1.0, |p| {
            let k = ControlShape::Outlined;
            toggle::draw_toggle_animated_shaped(p, &pal, &mut anim, "s", r, &t, look, k)
        });
        same(&still, &moving, "at rest");
        let plain = draw_page(&pal, 70, 40, 1.0, |p| {
            let mut anim = Animator::new();
            toggle::draw_toggle_animated(p, &pal, &mut anim, "s", r, &t, look)
        });
        let std = draw_page(&pal, 70, 40, 1.0, |p| {
            let mut anim = Animator::new();
            let k = ControlShape::Standard;
            toggle::draw_toggle_animated_shaped(p, &pal, &mut anim, "s", r, &t, look, k)
        });
        same(&plain, &std, "standard animated");
    }
}

#[test]
fn the_shaped_dropdown_draws_its_label_and_arrow_over_the_shaped_box() {
    let pal = DARK;
    let d = Dropdown::new([(1, "One"), (2, "Two")], 1);
    let bmp = draw_page(&pal, 180, 60, 1.0, |p| {
        let (look, k) = (dropdown::Look::default(), ControlShape::SoftFilled);
        dropdown::draw_dropdown_shaped(p, &pal, BOX, &d, look, k)
    });
    let want = over(pal.pane, ink(&pal), w(&pal, 1));
    assert!(near(pixel(&bmp, 100, 25), want, 2));
    let lit = |x0: usize, x1: usize| {
        (x0..x1).any(|x| (12..38).any(|y| pixel(&bmp, x, y) != pixel(&bmp, 100, 25)))
    };
    assert!(lit(18, 50), "the label");
    assert!(lit(140, 152), "the arrow");
}

// ---- frozen baselines --------------------------------------------------------------------------

fn fnv(bmp: &Bitmap) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in &bmp.pixels {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// A field state of the frozen baselines, in the order their hashes are listed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum FSt {
    Normal,
    Focused,
    Disabled,
    Error,
    Placeholder,
    Selection,
}

/// A number box state of the frozen baselines, in the order their hashes are listed. (A number
/// box has no placeholder of its own.)
#[derive(Clone, Copy, Debug, PartialEq)]
enum NSt {
    Normal,
    Focused,
    Disabled,
    Error,
    Selection,
}

/// The `Gfx` of the baselines, the same on every system: the repository's own test fonts
/// (`mdshared-text/testdata/fonts`, regular and semibold, whose glyphs are rectangles and
/// triangles) and nothing of the system's ([`Gfx::with_fonts`]), the toolkit's own rasteriser
/// (DirectWrite off), and greyscale antialiasing (not the system's subpixel order).
fn fixed_gfx() -> Gfx {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../mdshared-text/testdata/fonts");
    let files = ["fixed-regular.ttf", "fixed-semibold.ttf"].map(|n| dir.join(n));
    let refs: Vec<&std::path::Path> = files.iter().map(|f| f.as_path()).collect();
    let fonts = mdshared_text::fixed_fonts(&refs).expect("the test fonts load");
    let mut gfx = Gfx::with_fonts(&fonts);
    gfx.set_directwrite(false);
    gfx.set_subpixel(mdshared_text::Subpixel::None);
    gfx
}

/// A 180 x 70 page of the pane at `scale`, drawn by `draw` with [`fixed_gfx`].
fn fixed_page(pal: &Palette, scale: f32, draw: impl FnOnce(&mut Painter)) -> Bitmap {
    let (w, h) = (180.0f32, 70.0f32);
    let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
    let mut gfx = fixed_gfx();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, w, h), pal.pane);
        draw(&mut p);
    }
    bmp
}

/// The field of the baselines: text "abc" (empty for the placeholder), the placeholder
/// "Filter", an error "No", the selection all, the caret on, in `BOX` on a [`fixed_page`].
/// Identical to the copy that took the hashes at 2ad01c4d, except that it draws here through
/// `draw_shaped` with [`ControlShape::Standard`], there through the plain `draw`.
fn field_shot(pal: &Palette, scale: f32, st: FSt) -> Bitmap {
    let look = field::Look {
        focused: matches!(st, FSt::Focused | FSt::Selection),
        disabled: st == FSt::Disabled,
        ..field::Look::default()
    };
    fixed_page(pal, scale, |p| {
        let mut f = FramedField::new().with_placeholder("Filter");
        if st != FSt::Placeholder {
            f.field_mut().set_text("abc");
        }
        if st == FSt::Error {
            f.set_error("No");
        }
        if st == FSt::Selection {
            f.field_mut().select_all();
        }
        field::draw_shaped(
            p,
            pal,
            BOX,
            &mut f,
            look,
            true,
            ControlShape::Standard,
            false,
        );
    })
}

/// The number box of the baselines: 4.0 between 0 and 10, an error "No", the selection all,
/// the caret on, in `BOX` on a [`fixed_page`]; drawn through `draw_shaped` with
/// [`ControlShape::Standard`] (at 2ad01c4d through the plain `draw`).
fn number_shot(pal: &Palette, scale: f32, st: NSt) -> Bitmap {
    let look = number::Look {
        focused: matches!(st, NSt::Focused | NSt::Selection),
        disabled: st == NSt::Disabled,
        ..number::Look::default()
    };
    fixed_page(pal, scale, |p| {
        let mut n = NumberField::new(0.0, 10.0, 1.0, 4.0);
        if st == NSt::Error {
            n.set_error("No");
        }
        if st == NSt::Selection {
            n.field_mut().select_all();
        }
        number::draw_shaped(p, pal, BOX, &mut n, look, true, ControlShape::Standard);
    })
}

#[test]
fn the_standard_field_and_number_draws_still_give_the_pixels_hashed_at_2ad01c4d() {
    // The hashes were taken at 2ad01c4d, the commit before the shaped drawings: the plain
    // `field::draw` and `number::draw` as that commit rendered them. They are asserted here
    // against `draw_shaped` with [`ControlShape::Standard`], so the standard-vs-shaped
    // comparisons above, which draw the two sides through one code path, cannot both move
    // without this test saying so.
    //
    // What is hashed is the same on every system: each shot is drawn on a `fixed_page`, whose
    // `fixed_gfx` has the repository's own test fonts and none of the system's, the toolkit's
    // own rasteriser (DirectWrite off) and greyscale antialiasing (the machine's subpixel order
    // is not read into it); the icons are the toolkit's own drawings. The hash is FNV-1a 64
    // (`fnv`) over the bitmap's bytes (BGRA, rows top down).
    //
    // The matrix: eleven states (the field's `FSt` and the number box's `NSt`, in the order the
    // tables list them), each a row of 16 hashes: the palettes LIGHT, DARK,
    // HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT, each at scales 1, 1.25, 1.5 and 2 (hash
    // `i * 4 + j` for palette `i`, scale `j`); 176 hashes.
    //
    // To take them again: check out 2ad01c4d; add to `gfx/fixed.rs`'s `#[cfg(test)] impl Gfx`
    // the `set_subpixel` it has here; put in a test module of mdshared-ui copies of `BOX`,
    // `fnv`, `fixed_gfx`, `fixed_page`, `field_shot` and `number_shot` from here, with
    // `field::draw(p, pal, BOX, &mut f, look, true)` and `number::draw(p, pal, BOX, &mut n,
    // look, true)` in place of the two `draw_shaped` calls; print `fnv` of every shot in the
    // order above; run it with `cargo test --release -p mdshared-ui --lib <the test>`. The
    // hashes below were taken that way on Windows, and CI's Linux and Apple Silicon runners
    // gave the same (the Intel Mac runs only on pushes to `main`).
    let pals: [&Palette; 4] = [&LIGHT, &DARK, &HIGH_CONTRAST_DARK, &HIGH_CONTRAST_LIGHT];
    let scales = [1.0, 1.25, 1.5, 2.0];
    let field = [
        (
            FSt::Normal,
            [
                0x77160a5cf132b24d,
                0x9a7a24c9b7de1e35,
                0x247dd7c745a32391,
                0xc09cb23e6f462a19,
                0x6e979444d58d3541,
                0xe1e6a0521795a41c,
                0xa6f450e188d7d0d6,
                0x230cea3d56501b59,
                0xca1ff4556f7590d4,
                0x7b5251a52122b059,
                0xfcab6d2908c5b82d,
                0x94c6db1c3fc5de77,
                0x3c6331aef4c2fe3f,
                0x0b5e574474be7a98,
                0xe3c9b40b2ee43d7f,
                0xd642eec004dc19ea,
            ],
        ),
        (
            FSt::Focused,
            [
                0x981c344749a4ad79,
                0xd2549d1f22f81cf9,
                0x1c666aab0e2243eb,
                0x2b7b52f92e4f3e1d,
                0x04537ba90844142d,
                0x71d7d686975f596b,
                0xf2ed3198a0e85544,
                0xb033fff14d4727f1,
                0x39309b2466e28a48,
                0x83fdb92e96a617f6,
                0x3f668ee23b6b27a5,
                0xfe464785c86d332d,
                0x71e1a7d3fe2eb12e,
                0xf407d184f41e4a56,
                0x71caec5096a9cb40,
                0x8ccdba1e1b12da56,
            ],
        ),
        (
            FSt::Disabled,
            [
                0x195bc0f32b158c6d,
                0xe5c3a3064aadda73,
                0x076cfc28f35e9b87,
                0xc6169ef0805bccf7,
                0x28479ba3ca170bda,
                0x455155d0083da78c,
                0xd84a52d4cf86db48,
                0x16e000e7d09cd574,
                0x629d0dad25263626,
                0x34a2efed8a7e84b8,
                0xe1d34f02c6cddff4,
                0x2e628da14cdf276e,
                0x1667878fb4d150be,
                0x84972a30f2b7d5aa,
                0x2542e2a088fa9383,
                0xf762daeca9e6fcc2,
            ],
        ),
        (
            FSt::Error,
            [
                0x7c62fb9adef6c6e0,
                0xbbbf2f2689316150,
                0x64a5587cbd0bf791,
                0x1cf249ff92464f71,
                0xd45095c9f15783f6,
                0x94c02bbf40fc1a17,
                0x5bca2449d5a3f1c1,
                0x701c083f9db4d7a4,
                0x9412c003fb2c05a5,
                0x0beff6146ccd5d42,
                0xac12a0171140ad47,
                0x182af4aae03f0c1b,
                0xa6682bea1661a4e5,
                0x74af818c8d18e3d1,
                0x62c48f1235406dc4,
                0x57bcd8bfd97bfa48,
            ],
        ),
        (
            FSt::Placeholder,
            [
                0x57d7214b627c1ff2,
                0x6cdf53067934a62d,
                0x885c9e8be36ac923,
                0x0bc6313edbdc4936,
                0x68f2845bab5bd326,
                0x49f202381f05ddb2,
                0x030b51a932890364,
                0xa4657546cac33664,
                0x150beb1952a050bf,
                0x478561d6cf46ea9b,
                0xca908833c3f351c4,
                0xfe0041698bac2855,
                0x74760c23b1a27185,
                0xd8db30ceacf1e628,
                0x20bfd861c2f152ca,
                0x328bcff937048a40,
            ],
        ),
        (
            FSt::Selection,
            [
                0x83171f99c37040fb,
                0xbacd30bae335d4bc,
                0x00b4aeeeb1f93cb9,
                0x7684ce8fa5e556c8,
                0x72f60e453f4c7f26,
                0x3fc2d8d888b7a281,
                0x5e0fc756a3144b5e,
                0xf1e009b42142a931,
                0x60018968e67f4117,
                0x0332721b8c13c020,
                0x41bacbdd4a886e7b,
                0x29b31bcfdf1ff2ce,
                0xffe28f8c4d371d59,
                0x8027a943f41d1ceb,
                0xd8181176617df29c,
                0xcd325ed9bc2e91e9,
            ],
        ),
    ];
    for (st, hashes) in field {
        for (i, pal) in pals.iter().enumerate() {
            for (j, scale) in scales.iter().enumerate() {
                let got = fnv(&field_shot(pal, *scale, st));
                assert_eq!(got, hashes[i * 4 + j], "{st:?} at {scale}: {got:#018x}");
            }
        }
    }
    let number = [
        (
            NSt::Normal,
            [
                0x46474d64dca13ea9,
                0xda59ceba142cf2f7,
                0xefe93a4a907e58cd,
                0x0e173facc8385670,
                0x8a2126694c3dfb7f,
                0x1bae68ffaeb8247c,
                0x96960d02606ffed8,
                0x4cbe9210beb3d97f,
                0x74800807d642ecf5,
                0x4eb7b356c8fb92cd,
                0xef6cd7a839098ae2,
                0x5b1f41edaebc3570,
                0xca058b6c1f6ba414,
                0x1389e8e53cc177fc,
                0xe5e522d2d38772f9,
                0xf68b4fee5c0fb47a,
            ],
        ),
        (
            NSt::Focused,
            [
                0x195ac65549632cb5,
                0xec3cfaa6c3404233,
                0xea0c823a34ee01c7,
                0xa8a321c60450ded4,
                0xe1256fe807460657,
                0xd92ce815b09d11ef,
                0x8462a45ca26d6d52,
                0xc738cac22df0615f,
                0xa180870772996309,
                0xf68397fbb8dc45e2,
                0x3498f658483f761e,
                0xaa819f67e58469d2,
                0x6c1b00ce4696efc1,
                0x897e9523ff2c9a82,
                0x4d3c038cc11bc0d2,
                0xa67fc8a9c89c6926,
            ],
        ),
        (
            NSt::Disabled,
            [
                0x96c8a918c772eed8,
                0xd8d6c9f8ab789be5,
                0x6b4bebbd89c6eb68,
                0x3c88097491e372d3,
                0xb8444e30aa875b1c,
                0x262bf03ab05092a6,
                0xa0788952d5d61b29,
                0x41ab867a414c22af,
                0xfb38f736daeed489,
                0x09338ae9a999c111,
                0x1f0bf5abde396862,
                0x0873ac900c09befa,
                0x554edbf9b1ba4409,
                0x94ef00766157f74c,
                0xa42aa5c3ac44ff2d,
                0xa8efdcb49cb861f2,
            ],
        ),
        (
            NSt::Error,
            [
                0x61044e5da42b757c,
                0x173d6235bd49a9c2,
                0x831e3e00da048305,
                0x6022bc77b501a8f8,
                0xded445b567911fc0,
                0x591418512820e10b,
                0xd0b7a93a68d3dc3f,
                0x2174bb5453766782,
                0x44b61c7cf0f226ec,
                0x746e31add1218626,
                0x618d90dd72c6bb24,
                0x057af3dd506c66d0,
                0xbf345a9b270c08aa,
                0xd1ccee7036077cfd,
                0xe8563c7bd6d2edb6,
                0x3b84f8d776fed808,
            ],
        ),
        (
            NSt::Selection,
            [
                0xeeb3aef4c241f0c0,
                0x4c37ace6aaa8dce5,
                0x8e895f3d1db514bc,
                0x4d68218c5861a34f,
                0xa83bba8bd8741297,
                0xa9c54e63b8474f89,
                0x4e9fd9e79b55b27c,
                0xfb40661d6fbd289b,
                0x20ab9fdaed868e5f,
                0x9c7267717b893af5,
                0x68dfa7e419b228a5,
                0x1da1249efb30b5c1,
                0xb677c2f981bd359d,
                0x02547824f5df426d,
                0x676562fb00eb4bc5,
                0x16747eaef807c89a,
            ],
        ),
    ];
    for (st, hashes) in number {
        for (i, pal) in pals.iter().enumerate() {
            for (j, scale) in scales.iter().enumerate() {
                let got = fnv(&number_shot(pal, *scale, st));
                assert_eq!(got, hashes[i * 4 + j], "{st:?} at {scale}: {got:#018x}");
            }
        }
    }
}

// ---- a sheet -----------------------------------------------------------------------------------

/// Every kind (columns, the standard one first for comparison) in rest, hover, in use and
/// disabled (rows) for a text box, a drop-down, a tick box (off and on) and a switch (off and
/// on), light and dark, at scale 1 and 1.5. `cargo test --release -p mdshared-ui
/// control_shape_sheet -- --ignored`, then open `target/specimen/control-shape-*.png`.
#[test]
#[ignore = "writes the specimen PNGs for visual review"]
fn control_shape_sheet() {
    let (sheet_w, band, head, label_w, col) = (900.0, 40.0, 50.0, 110.0, 196.0);
    let groups = ["text box", "drop-down", "tick box", "switch"];
    let off = ControlState {
        disabled: true,
        ..ControlState::default()
    };
    let states = [
        ("rest", ST[0]),
        ("hover", ST[1]),
        ("in use", ST[2]),
        ("disabled", off),
    ];
    let gap = 16.0;
    let h = head + (band * states.len() as f32 + gap) * groups.len() as f32;
    let dir = std::env::var_os("SPECIMEN_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen")
        });
    for (name, pal) in [("light", LIGHT), ("dark", DARK)] {
        for (scale, tag) in [(1.0, "100"), (1.5, "150")] {
            let mut bmp = Bitmap::new((sheet_w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                p.fill(Rect::new(0.0, 0.0, sheet_w, h), pal.pane);
                for (c, k) in ControlShape::ALL.iter().enumerate() {
                    let x = label_w + c as f32 * col;
                    p.text(Face::Ui, 12.0, x, 22.0, k.label(), pal.text, col - 12.0);
                }
                let mut y = head;
                for g in groups {
                    p.text(Face::Ui, 11.0, 12.0, y + 4.0, g, pal.muted, label_w);
                    for (label, s) in states {
                        let cy = y + band / 2.0;
                        p.text(Face::Ui, 12.0, 12.0, cy, label, pal.text, 90.0);
                        for (c, k) in ControlShape::ALL.iter().enumerate() {
                            let x = label_w + c as f32 * col;
                            let wide = Rect::new(x, cy - 15.0, col - 28.0, 30.0);
                            sheet_cell(&mut p, &pal, g, wide, cy, s, *k);
                        }
                        y += band;
                    }
                    y += gap;
                }
            }
            bmp.write_png(&dir.join(format!("control-shape-{name}-{tag}.png")))
                .unwrap();
        }
    }
}

fn sheet_cell(
    p: &mut Painter,
    pal: &Palette,
    group: &str,
    wide: Rect,
    cy: f32,
    s: ControlState,
    k: ControlShape,
) {
    match group {
        "text box" => {
            let mut f = FramedField::new().with_placeholder("Filter: *.mp4");
            f.field_mut()
                .set_text(if s.disabled { "disabled" } else { "sprawl" });
            let look = field::Look {
                focused: s.focused,
                disabled: s.disabled,
                ..field::Look::default()
            };
            field::draw_shaped(p, pal, wide, &mut f, look, s.focused, k, s.hovered);
        }
        "drop-down" => {
            let d = Dropdown::new([(1, "Light"), (2, "Dark")], 1);
            let look = dropdown::Look {
                hovered: s.hovered,
                focused: s.focused,
                disabled: s.disabled,
            };
            dropdown::draw_dropdown_shaped(p, pal, wide, &d, look, k);
        }
        "tick box" => {
            for (i, on) in [false, true].into_iter().enumerate() {
                let tick = Tick {
                    on,
                    enabled: !s.disabled,
                    focused: s.focused,
                };
                let r = Rect::new(wide.x + 4.0 + i as f32 * 40.0, cy - 9.0, 18.0, 18.0);
                check::draw_tick_shaped(p, pal, r, tick, k);
            }
        }
        _ => {
            for (i, on) in [false, true].into_iter().enumerate() {
                let r = Rect::new(
                    wide.x + 4.0 + i as f32 * 60.0,
                    cy - TOGGLE_H / 2.0,
                    TOGGLE_W,
                    TOGGLE_H,
                );
                let look = toggle::Look {
                    hovered: s.hovered,
                    focused: s.focused,
                    disabled: s.disabled,
                    ..toggle::Look::default()
                };
                toggle::draw_toggle_shaped(p, pal, r, &Toggle::new(on), look, k);
            }
        }
    }
}

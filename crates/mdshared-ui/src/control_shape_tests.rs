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
    for pal in [DARK, LIGHT, HIGH_CONTRAST_DARK] {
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
            let plain = draw_page(&pal, 60, 40, 1.0, |p| {
                check::draw_tick(p, &pal, tick_r, Tick::new(true))
            });
            let shaped = draw_page(&pal, 60, 40, 1.0, |p| {
                check::draw_tick_shaped(p, &pal, tick_r, Tick::new(true), k)
            });
            same(&plain, &shaped, "tick box");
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
    // Windows stock casts no shadow: its rings keep it at 2 px.
    assert_eq!(
        ControlShape::WindowsStock.bounds(r),
        Rect::new(18.0, 13.0, 154.0, 34.0)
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
    let r = Rect::new(20.0, 15.0, 150.0, 30.0);
    let tick_r = Rect::new(20.0, 15.0, 16.0, 16.0);
    let sw_r = Rect::new(20.0, 15.0, TOGGLE_W, TOGGLE_H);
    for pal in [DARK, LIGHT] {
        for k in KINDS {
            let bounds = k.bounds(r);
            let tick_bounds = k.bounds(tick_r);
            let sw_bounds = k.bounds(sw_r);
            for scale in [1.0, 1.5] {
                for s in ST {
                    let blank = draw_page(&pal, 200, 70, scale, |_| {});
                    // A field with text (no error: the message under the box is the control's
                    // own drawing, not the shape's). Its icon and clear button stay inside `r`.
                    let look = field::Look {
                        focused: s.focused,
                        disabled: s.disabled,
                        ..field::Look::default()
                    };
                    let got = draw_page(&pal, 200, 70, scale, |p| {
                        let mut f = field_with("abc");
                        field::draw_shaped(p, &pal, r, &mut f, look, true, k, s.hovered)
                    });
                    assert!(within(&blank, &got, bounds, scale), "field {k:?} {s:?}");
                    // A drop-down.
                    let d = Dropdown::new([(1, "One")], 1);
                    let dlook = dropdown::Look {
                        hovered: s.hovered,
                        focused: s.focused,
                        disabled: s.disabled,
                    };
                    let lit = draw_page(&pal, 200, 70, scale, |p| {
                        dropdown::draw_dropdown_shaped(p, &pal, r, &d, dlook, k)
                    });
                    assert!(within(&blank, &lit, bounds, scale), "drop-down {k:?} {s:?}");
                    // In use a box of these two kinds has a ring outside `r`.
                    let box_rings = matches!(k, ControlShape::Outlined | ControlShape::SoftFilled);
                    if s.focused && !s.disabled && box_rings {
                        assert!(
                            touches_outside(&blank, &got, r, scale),
                            "field {k:?} {s:?} never uses the margin"
                        );
                        assert!(
                            touches_outside(&blank, &lit, r, scale),
                            "drop-down {k:?} {s:?} never uses the margin"
                        );
                    }
                    // A tick box, off and on.
                    let tick = Tick {
                        on: true,
                        enabled: !s.disabled,
                        focused: s.focused,
                    };
                    for on in [false, true] {
                        let tick = Tick { on, ..tick };
                        let blank = draw_page(&pal, 60, 50, scale, |_| {});
                        let got = draw_page(&pal, 60, 50, scale, |p| {
                            check::draw_tick_shaped(p, &pal, tick_r, tick, k)
                        });
                        assert!(
                            within(&blank, &got, tick_bounds, scale),
                            "tick box {k:?} {tick:?}"
                        );
                        if s.focused && !s.disabled {
                            assert!(
                                touches_outside(&blank, &got, tick_r, scale),
                                "tick box {k:?} {tick:?} never uses the margin"
                            );
                        }
                    }
                    // A switch, off and on.
                    let slook = toggle::Look {
                        hovered: s.hovered,
                        focused: s.focused,
                        disabled: s.disabled,
                        ..toggle::Look::default()
                    };
                    for on in [false, true] {
                        let t = Toggle::new(on);
                        let blank = draw_page(&pal, 70, 50, scale, |_| {});
                        let got = draw_page(&pal, 70, 50, scale, |p| {
                            toggle::draw_toggle_shaped(p, &pal, sw_r, &t, slook, k)
                        });
                        assert!(within(&blank, &got, sw_bounds, scale), "switch {k:?} {s:?}");
                        if s.focused && !s.disabled {
                            assert!(
                                touches_outside(&blank, &got, sw_r, scale),
                                "switch {k:?} {s:?} never uses the margin"
                            );
                        }
                    }
                }
            }
        }
    }
}

/// Whether every pixel that changed from `blank` lies in `bounds` (pages at `scale`: a pixel
/// counts when it and the rectangle meet at all).
fn within(blank: &Bitmap, got: &Bitmap, bounds: Rect, scale: f32) -> bool {
    assert_eq!((blank.width, blank.height), (got.width, got.height));
    for y in 0..got.height as usize {
        for x in 0..got.width as usize {
            let i = 4 * (y * got.width as usize + x);
            if got.pixels[i..i + 4] != blank.pixels[i..i + 4] {
                let (lx, ly) = (x as f32 / scale, y as f32 / scale);
                if lx + 1.0 / scale > bounds.x
                    && lx < bounds.right()
                    && ly + 1.0 / scale > bounds.y
                    && ly < bounds.bottom()
                {
                    continue;
                }
                return false;
            }
        }
    }
    true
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

/// The field of the baselines: text "abc" (empty for the placeholder), the placeholder
/// "Filter", an error "No", the selection all, the caret on. Identical to the copy that took
/// the hashes at 2ad01c4d, except that it draws here through `draw_shaped` with
/// [`ControlShape::Standard`], there through the plain `draw`.
fn field_shot(pal: &Palette, scale: f32, st: FSt) -> Bitmap {
    let look = field::Look {
        focused: matches!(st, FSt::Focused | FSt::Selection),
        disabled: st == FSt::Disabled,
        ..field::Look::default()
    };
    draw_page(pal, 180, 70, scale, |p| {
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
/// the caret on; drawn through `draw_shaped` with [`ControlShape::Standard`].
fn number_shot(pal: &Palette, scale: f32, st: NSt) -> Bitmap {
    let look = number::Look {
        focused: matches!(st, NSt::Focused | NSt::Selection),
        disabled: st == NSt::Disabled,
        ..number::Look::default()
    };
    draw_page(pal, 180, 70, scale, |p| {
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
    // `field::draw` and `number::draw` as that commit rendered them. Light, dark and both
    // high-contrast palettes (rows, in that order) at scales 1, 1.25, 1.5 and 2 (four hashes a
    // row). They are asserted here against `draw_shaped` with
    // [`ControlShape::Standard`], so the standard-vs-shaped comparisons above, which draw the
    // two sides through one code path, cannot both move without this test saying so.
    let pals: [&Palette; 4] = [&LIGHT, &DARK, &HIGH_CONTRAST_DARK, &HIGH_CONTRAST_LIGHT];
    let scales = [1.0, 1.25, 1.5, 2.0];
    let field = [
        (
            FSt::Normal,
            [
                0x60c688dea2a6927f,
                0x6115f89b4d8b959e,
                0x8612400ddea9278d,
                0xc89aa2e8db9fdff2,
                0x8cda180e3cdad36a,
                0x7e5368d91092c7be,
                0xf1d4424501ebf2e3,
                0xef4050a045c4958a,
                0x8b291856743525e0,
                0x704d472bd4f00ed9,
                0xf42e87bfa9238cde,
                0x7f5e1c19edfe2d6f,
                0x15bdb96210aebdc1,
                0x4c688a0021794024,
                0x11c84e23aa67f31f,
                0x4f58a2add3362b0d,
            ],
        ),
        (
            FSt::Focused,
            [
                0xc48d1a244d4bcfbe,
                0x1eee15086fafaddc,
                0x88a04cd0554733f6,
                0x611db53677f1188a,
                0xe447daa47bd89ff2,
                0x42253ed385b9f466,
                0x4812d009febbb2b6,
                0xcac33ba76a067916,
                0xfc7eac7deb210596,
                0x3925f30b08134e5e,
                0xae95300f930d94c5,
                0x74fbd99eac65b76d,
                0xceb77d3ccf7cfeb9,
                0x0530079a6c091cc6,
                0x46f50cb77153c285,
                0x351ef60718f9bf95,
            ],
        ),
        (
            FSt::Disabled,
            [
                0x0e2c3198884a8d98,
                0xdc33d1e2bc38c244,
                0x3f43a51035867bf2,
                0x8eed7e9cfbd4e6f8,
                0x711ca001a635a804,
                0x7291caed508684d2,
                0x0afda62739e0115b,
                0x414f46a0fa6c883b,
                0xdd7513ff3d5a7fdd,
                0x43225ce0e642d361,
                0xd40c5e5c02f450f9,
                0xb92763e6dcc598e6,
                0xb0755783505fff04,
                0xbf40378327fc983b,
                0x307d97c2c2c3d97e,
                0x8e1176705d34b709,
            ],
        ),
        (
            FSt::Error,
            [
                0x9e457746eb255f8b,
                0xa3ce6c14c31892b6,
                0x3d73a7c512de66b7,
                0xee95e70312ef26c6,
                0x2e980fffea02e0c6,
                0x5d300cb3030f56fc,
                0x56c574b6fd1781e8,
                0xcd4f69a9c735583f,
                0x21c0025367938cce,
                0x948699ebd3a14b26,
                0x2df68447907027f5,
                0xfa51d1242ecf0820,
                0x08ebf2c0437292b6,
                0x4e698bb90c4f2dc6,
                0xec5654a933952353,
                0xa8882b2d6e9b874c,
            ],
        ),
        (
            FSt::Placeholder,
            [
                0x7a7aee9cee4ad6ce,
                0x07d5d67c82ffe091,
                0x375c9fd68cdc8672,
                0x2a6759855a7a9034,
                0x19a9960eb3a018f0,
                0x0c66ffd8eafd34f8,
                0x1fb955119ed48d37,
                0xa64a57c0f00d6832,
                0xff307cea3757f439,
                0x46d224ec7c827b52,
                0xe6d753c4934a2219,
                0xd01dd4a374866116,
                0x9d9e8c468c1c2d12,
                0x936bdf48bf182245,
                0xac2cae284bd544bf,
                0x5aa1af221f3110e7,
            ],
        ),
        (
            FSt::Selection,
            [
                0x4ed0dd74b677ad80,
                0x34d4c44336c49e98,
                0xbc6615cb4996820f,
                0xa17986d91243f040,
                0xe81daf0776d031fe,
                0x0385cf5ee795db50,
                0x4ed1121f10ad1eb5,
                0x1ce3b6cd50137ee5,
                0xe27ac5fc5440ae06,
                0x19e2ab54a67ff7c2,
                0x23d2fdcd8509a843,
                0xde36f2d4cb90058a,
                0xa3979abbde939bc7,
                0x02479a759ddffac3,
                0x24898b3b5476981e,
                0x935a1fd033f5fa4c,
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
                0xc67ab205c0dfd289,
                0x1a945502ee88048c,
                0x0f7cb4abad287523,
                0xb5ab2483e11e3255,
                0x629c2138c3f73867,
                0x8d5761695c6e5e06,
                0xb47beb1c8eceada8,
                0x7a7dd05f6c94fd1a,
                0xaece2eaf70a15ca5,
                0x827f311018d9a104,
                0x8bdea8f809d58152,
                0xd42d73fd4e47837e,
                0x6f71b200f3d59855,
                0x4fc762f397f889a6,
                0x143557484335eadb,
                0x22b38b2ab9b83dd6,
            ],
        ),
        (
            NSt::Focused,
            [
                0x005cdbc3bcc1c0b9,
                0xec42c29d64251354,
                0x39d8ac8de4a68801,
                0x0e8a42903eef0179,
                0x4f02b6b1cd9d3177,
                0x1493b03668dfaf55,
                0xa8d86df5df5b3747,
                0xaae3c720eec7d15e,
                0xf4b1f6e66f69f14d,
                0x6efcc62570d5903f,
                0x585165950e573acb,
                0x00cb34edb37e7200,
                0x1519a39421bc80d4,
                0xce177966385217f8,
                0x5ac284a3b076da4d,
                0x9fe23816b2bcffda,
            ],
        ),
        (
            NSt::Disabled,
            [
                0xc9223732292cae0d,
                0xe738eb1f8c618a9b,
                0x9c998e4a7157f0cb,
                0xf104193f5a922e20,
                0xf0247c0d705dfb4d,
                0x8c5183ea3c1057cf,
                0xdaf7db5516bac33d,
                0xd3ab46ff74b0aad1,
                0x15ff2bf29c2752bb,
                0xf3ddb21d15c5caa3,
                0xb9eb32d766773359,
                0x8853ab3ca4152535,
                0x36ee1ce26f9f9fee,
                0x8251985003fd20e2,
                0x044fe619b4c3fcf1,
                0x7e77bf72e63bf348,
            ],
        ),
        (
            NSt::Error,
            [
                0xa821136f0b1bcba9,
                0xc4355a45322fc760,
                0xb1623e9adfc68705,
                0x302e23d714a27df9,
                0x5b9623ab9699926b,
                0xbc49b93bd9b113d8,
                0x5bdc63f6b472df83,
                0x0a66726187fa5bef,
                0x69a1b7475b880ab3,
                0xaafb7af4f0440e7b,
                0x5e9662d549e32909,
                0x6d52cdc9d8756a85,
                0x8c5685fb8aa330be,
                0xf56e4eaae35e9f70,
                0x77547684fd7638b7,
                0xfc133ac8bc827db3,
            ],
        ),
        (
            NSt::Selection,
            [
                0xedc9cb3fa8cafb38,
                0xc54e477c94358cde,
                0xaf3e62bcfc7b2345,
                0x688fd49941d48709,
                0x7dc143074a403287,
                0x1f55817b3f3a60fc,
                0x037c93104bd1efc6,
                0x1c2762c4b84b6b06,
                0x998c9c346044a046,
                0x07395960b9ad054d,
                0x8b1e05f6cb8b99f0,
                0xad24a9b03d6dd0d6,
                0x31c8926b90e95ea7,
                0x01d3f199b8c932d4,
                0x2503d833cc4bd8c0,
                0xe24678776450396a,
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

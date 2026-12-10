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
        let ring = at(ControlShape::Outlined, false, ST[2]).ring.unwrap();
        assert_eq!((ring.width, ring.alpha), (3.0, 0.32));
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
        let ring = ControlShape::Outlined
            .switch_style(&pal, ST[2])
            .unwrap()
            .ring
            .unwrap();
        assert_eq!((ring.width, ring.alpha), (3.0, 0.32));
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
        for scale in [1.0, 1.5] {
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
        for scale in [1.0, 1.5] {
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
            let plain = draw_page(&pal, 60, 40, 1.0, |p| {
                check::draw_tick(p, &pal, tick_r, Tick::new(true))
            });
            let shaped = draw_page(&pal, 60, 40, 1.0, |p| {
                check::draw_tick_shaped(p, &pal, tick_r, Tick::new(true), k)
            });
            same(&plain, &shaped, "tick box");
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
        let used = cell(ControlShape::SoftFilled, Tick::new(false).with_focus());
        assert_eq!(pixel(&used, 18, 9), pal.accent);
        assert_eq!(pixel(&used, 18, 8), pal.accent);
        assert_eq!(pixel(&used, 18, 7), pal.pane);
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
    let draw = |look| {
        draw_page(&pal, 70, 40, 1.0, |p| {
            let t = Toggle::new(true);
            toggle::draw_toggle_shaped(p, &pal, r, &t, look, ControlShape::SoftFilled)
        })
    };
    let live = draw(toggle::Look::default());
    let dis = draw(toggle::Look {
        disabled: true,
        ..toggle::Look::default()
    });
    assert!(near(
        pixel(&dis, 15, 20),
        over(pal.accent, pal.popup, 0.55),
        2
    ));
    assert_ne!(pixel(&dis, 15, 20), pixel(&live, 15, 20));
    let ring = draw(toggle::Look {
        focused: true,
        ..toggle::Look::default()
    });
    assert_eq!(pixel(&ring, 30, 9), pal.accent);
    assert_eq!(pixel(&live, 30, 9), pal.pane);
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

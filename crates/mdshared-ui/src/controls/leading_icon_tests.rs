//! Tests for the opt-in options Barbican's composer asked for: a button with a leading icon
//! ([`draw_with_icon`], [`width_with_icon`]), the 32 by 32 subtle icon button it is built from,
//! and the framed field's face ([`FramedField::with_face`]).
//!
//! The options are opt-in, so the main facts are of one shape: with the option left alone the
//! drawing is the old drawing, pixel for pixel. The sheet a person looks at:
//! `cargo test -p mdshared-ui leading_icon_sheet -- --ignored`, then open
//! `target/specimen/leading-icon-{light,dark}{,-150}.png`.

use super::*;
use crate::controls::field::{self, FramedField};
use crate::controls::icon_button;
use crate::gfx::{Gfx, Rect};
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const PAGE: (u32, u32) = (220, 60);
const R: Rect = Rect::new(10.0, 10.0, 120.0, HEIGHT);

fn canvas(pal: &Palette, scale: f32, f: impl FnOnce(&mut Painter)) -> Bitmap {
    let mut bmp = Bitmap::new(
        (PAGE.0 as f32 * scale) as u32,
        (PAGE.1 as f32 * scale) as u32,
    );
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        p.fill(Rect::new(0.0, 0.0, PAGE.0 as f32, PAGE.1 as f32), pal.page);
        f(&mut p);
    }
    bmp
}

fn looks() -> [Look; 6] {
    [
        Look::default(),
        Look {
            hovered: true,
            ..Look::default()
        },
        Look {
            hovered: true,
            pressed: true,
            ..Look::default()
        },
        Look {
            focused: true,
            ..Look::default()
        },
        Look {
            disabled: true,
            ..Look::default()
        },
        Look {
            default: true,
            ..Look::default()
        },
    ]
}

#[test]
fn without_an_icon_the_button_is_drawn_pixel_for_pixel_as_before() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            for kind in Kind::ALL {
                for look in looks() {
                    let old = canvas(pal, scale, |p| draw(p, pal, R, "Send", kind, look));
                    let new = canvas(pal, scale, |p| {
                        draw_with_icon(p, pal, R, None, "Send", kind, look)
                    });
                    assert_eq!(old.pixels, new.pixels, "{} {look:?}", kind.name());
                }
            }
        }
    }
}

#[test]
fn an_icon_adds_pixels_inside_the_button_and_moves_the_label_right_of_it() {
    for pal in [&LIGHT, &DARK] {
        let plain = canvas(pal, 1.0, |p| {
            draw(p, pal, R, "Send", Kind::Primary, Look::default())
        });
        let with = canvas(pal, 1.0, |p| {
            draw_with_icon(
                p,
                pal,
                R,
                Some(crate::glyph::SEND),
                "Send",
                Kind::Primary,
                Look::default(),
            )
        });
        assert_ne!(plain.pixels, with.pixels);
        // Nothing is drawn outside the button.
        let w = plain.width as usize;
        let inside = |x: usize, y: usize| {
            (x as f32) >= R.x
                && (x as f32) < R.right()
                && (y as f32) >= R.y
                && (y as f32) < R.bottom()
        };
        for y in 0..plain.height as usize {
            for x in 0..w {
                if !inside(x, y) {
                    let o = (y * w + x) * 4;
                    assert_eq!(plain.pixels[o..o + 4], with.pixels[o..o + 4], "{x},{y}");
                }
            }
        }
    }
}

#[test]
fn the_icon_is_drawn_in_the_labels_ink() {
    // A primary button: the icon's strokes are `on_accent`, which the fill is not.
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(PAGE.0, PAGE.1);
    let w = {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(
            Rect::new(0.0, 0.0, PAGE.0 as f32, PAGE.1 as f32),
            LIGHT.page,
        );
        let r = Rect::new(
            10.0,
            10.0,
            width_with_icon(&mut p, "Send", Kind::Primary),
            HEIGHT,
        );
        draw_with_icon(
            &mut p,
            &LIGHT,
            r,
            Some(crate::glyph::SEND),
            "Send",
            Kind::Primary,
            Look::default(),
        );
        r.w
    };
    let ink = LIGHT.on_accent;
    let mut found = 0;
    let left = 10 + ((w - (LEADING_ICON + LEADING_GAP)) / 2.0) as usize;
    for y in 10..42usize {
        for x in 10..left.min(10 + w as usize) {
            let o = (y * PAGE.0 as usize + x) * 4;
            if [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]] == ink {
                found += 1;
            }
        }
    }
    assert!(found > 0, "the icon's strokes are in the label's ink");
}

#[test]
fn the_width_with_an_icon_is_the_old_width_plus_the_icon_and_its_gap() {
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(1, 1);
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    for kind in Kind::ALL {
        assert_eq!(
            width_with_icon(&mut p, "Send", kind),
            width(&mut p, "Send", kind) + LEADING_ICON + LEADING_GAP
        );
        // No label, no gap.
        assert_eq!(
            width_with_icon(&mut p, "", kind),
            width(&mut p, "", kind) + LEADING_ICON
        );
    }
}

#[test]
fn nonsense_rectangles_and_long_labels_draw_nothing_odd() {
    let pal = &LIGHT;
    for r in [
        Rect::new(f32::NAN, 0.0, 50.0, 32.0),
        Rect::new(0.0, 0.0, -5.0, 32.0),
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 32.0),
    ] {
        let a = canvas(pal, 1.0, |_| {});
        let b = canvas(pal, 1.0, |p| {
            draw_with_icon(
                p,
                pal,
                r,
                Some(crate::glyph::SEND),
                "Send",
                Kind::Primary,
                Look::default(),
            )
        });
        assert_eq!(a.pixels, b.pixels, "{r:?}");
    }
    // A button narrower than its icon keeps the icon inside it too.
    let tiny = Rect::new(10.0, 10.0, 8.0, HEIGHT);
    let cut = canvas(pal, 1.0, |p| {
        draw_with_icon(
            p,
            pal,
            tiny,
            Some(crate::glyph::SEND),
            "",
            Kind::Secondary,
            Look::default(),
        )
    });
    let box_only = canvas(pal, 1.0, |p| {
        draw(p, pal, tiny, "", Kind::Secondary, Look::default())
    });
    let w = cut.width as usize;
    for y in 0..cut.height as usize {
        for x in 0..w {
            if (x as f32) >= tiny.right() {
                let o = (y * w + x) * 4;
                assert_eq!(cut.pixels[o..o + 4], box_only.pixels[o..o + 4], "{x},{y}");
            }
        }
    }
    // A label far too wide stays inside the button.
    let narrow = Rect::new(10.0, 10.0, 60.0, HEIGHT);
    let plain = canvas(pal, 1.0, |_| {});
    let long = canvas(pal, 1.0, |p| {
        draw_with_icon(
            p,
            pal,
            narrow,
            Some(crate::glyph::SEND),
            "A label that is much too long to fit",
            Kind::Secondary,
            Look::default(),
        )
    });
    let w = plain.width as usize;
    for y in 0..plain.height as usize {
        for x in 0..w {
            let outside = (x as f32) < narrow.x
                || (x as f32) >= narrow.right()
                || (y as f32) < narrow.y
                || (y as f32) >= narrow.bottom();
            if outside {
                let o = (y * w + x) * 4;
                assert_eq!(plain.pixels[o..o + 4], long.pixels[o..o + 4], "{x},{y}");
            }
        }
    }
}

#[test]
fn the_icon_button_is_the_thirty_two_square_subtle_button_with_the_icon_alone() {
    assert_eq!(icon_button::SIZE, 32.0);
    assert_eq!(icon_button::rect(3.0, 4.0), Rect::new(3.0, 4.0, 32.0, 32.0));
    let r = icon_button::rect(10.0, 10.0);
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            for look in looks() {
                let a = canvas(pal, scale, |p| {
                    icon_button::draw(p, pal, r, crate::glyph::SEND, look)
                });
                let b = canvas(pal, scale, |p| {
                    draw_with_icon(p, pal, r, Some(crate::glyph::SEND), "", Kind::Subtle, look)
                });
                assert_eq!(a.pixels, b.pixels, "{look:?}");
            }
        }
    }
}

#[test]
fn the_send_glyph_is_in_the_list_and_draws_inside_its_grid() {
    assert!(crate::glyph::ALL.contains(&("SEND", crate::glyph::SEND)));
    let bmp = canvas(&LIGHT, 1.0, |p| {
        p.icon(crate::glyph::SEND, 16.0, 40.0, 30.0, LIGHT.text)
    });
    let mut n = 0;
    for y in 0..PAGE.1 as usize {
        for x in 0..PAGE.0 as usize {
            let o = (y * PAGE.0 as usize + x) * 4;
            if [bmp.pixels[o + 2], bmp.pixels[o + 1], bmp.pixels[o]] != LIGHT.page {
                n += 1;
                assert!((32..=48).contains(&x) && (22..=38).contains(&y), "{x},{y}");
            }
        }
    }
    assert!(n > 20);
}

// ---- the framed field's face ----------------------------------------------------------------

fn field_drawn(pal: &Palette, scale: f32, face: Option<Face>, text: &str) -> Bitmap {
    let mut f = FramedField::new();
    if let Some(face) = face {
        f = f.with_face(face);
    }
    f.field_mut().set_text(text);
    canvas(pal, scale, |p| {
        field::draw(
            p,
            pal,
            Rect::new(10.0, 10.0, 180.0, field::HEIGHT),
            &mut f,
            field::Look::default(),
            false,
        )
    })
}

#[test]
fn a_field_that_never_sets_a_face_is_drawn_pixel_for_pixel_in_the_ui_face() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            let old = field_drawn(pal, scale, None, "Quarterly report");
            let ui = field_drawn(pal, scale, Some(Face::Ui), "Quarterly report");
            assert_eq!(old.pixels, ui.pixels);
        }
    }
    assert_eq!(FramedField::new().face(), Face::Ui);
}

#[test]
fn a_semibold_field_draws_its_text_and_its_placeholder_in_semibold() {
    for pal in [&LIGHT, &DARK] {
        let ui = field_drawn(pal, 1.0, None, "Quarterly report");
        let semi = field_drawn(pal, 1.0, Some(Face::Semibold), "Quarterly report");
        assert_ne!(ui.pixels, semi.pixels);
        let f = FramedField::new().with_face(Face::Semibold);
        assert_eq!(f.face(), Face::Semibold);
    }
    let mut a = FramedField::new().with_placeholder("Subject");
    let mut b = FramedField::new()
        .with_placeholder("Subject")
        .with_face(Face::Semibold);
    let draw_it = |f: &mut FramedField| {
        canvas(&LIGHT, 1.0, |p| {
            field::draw(
                p,
                &LIGHT,
                Rect::new(10.0, 10.0, 180.0, field::HEIGHT),
                f,
                field::Look::default(),
                false,
            )
        })
    };
    assert_ne!(draw_it(&mut a).pixels, draw_it(&mut b).pixels);
}

#[test]
fn the_face_reaches_the_shaped_input_area_and_leaves_the_geometry_alone() {
    let r = Rect::new(10.0, 10.0, 180.0, field::HEIGHT);
    let plain = FramedField::new().with_icon(crate::glyph::SEARCH);
    let semi = FramedField::new()
        .with_icon(crate::glyph::SEARCH)
        .with_face(Face::Semibold);
    assert_eq!(plain.input_area(r, 1.0).text().face, Face::Ui);
    assert_eq!(semi.input_area(r, 1.0).text().face, Face::Semibold);
    assert_eq!(
        plain.input_area(r, 1.0).text().area,
        semi.input_area(r, 1.0).text().area
    );
    assert_eq!(plain.height(), semi.height());
    assert_eq!(plain.text_rect(r), semi.text_rect(r));
}

/// The sheet: a Send button and an icon button, a plain and a semibold Subject field, in light
/// and dark at scales 1 and 1.5.
#[test]
#[ignore = "writes pictures to look at"]
fn leading_icon_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    for (name, pal) in [("light", &LIGHT), ("dark", &DARK)] {
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            let (w, h) = (360.0, 240.0);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
            let mut x = 10.0;
            for kind in Kind::ALL {
                let bw = width_with_icon(&mut p, "Send", kind);
                draw_with_icon(
                    &mut p,
                    pal,
                    Rect::new(x, 10.0, bw, HEIGHT),
                    Some(crate::glyph::SEND),
                    "Send",
                    kind,
                    Look::default(),
                );
                x += bw + 8.0;
            }
            let mut x = 10.0;
            for look in [looks()[0], looks()[1], looks()[2], looks()[3], looks()[4]] {
                icon_button::draw(
                    &mut p,
                    pal,
                    icon_button::rect(x, 54.0),
                    crate::glyph::SEND,
                    look,
                );
                x += 40.0;
            }
            let mut a = FramedField::new().with_placeholder("Subject");
            a.field_mut().set_text("Quarterly report");
            let mut b = FramedField::new()
                .with_placeholder("Subject")
                .with_face(Face::Semibold);
            b.field_mut().set_text("Quarterly report");
            let mut c = FramedField::new()
                .with_placeholder("Subject")
                .with_face(Face::Semibold);
            for (i, f) in [&mut a, &mut b, &mut c].into_iter().enumerate() {
                field::draw(
                    &mut p,
                    pal,
                    Rect::new(10.0, 100.0 + 44.0 * i as f32, 240.0, field::HEIGHT),
                    f,
                    field::Look::default(),
                    false,
                );
            }
            bmp.write_png(&out.join(format!("leading-icon-{name}{suffix}.png")))
                .unwrap();
        }
    }
}

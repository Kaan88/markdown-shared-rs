use super::*;
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use mdshared_text::{Bitmap, fixed_fonts};

const W: f32 = 520.0;
const H: f32 = 400.0;
const ANCHOR: Rect = Rect::new(220.0, 120.0, 80.0, 32.0);

fn image(pal: &Palette, scale: f32, paint: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
    let mut bmp = Bitmap::new((W * scale) as u32, (H * scale) as u32);
    bmp.clear(pal.page);
    paint(&mut Painter::new(&mut bmp, &mut Gfx::new(), scale));
    bmp
}

fn tip(p: &mut Painter<'_>, label: &str, shortcut: &str, anchor: Rect) -> ShortcutTip {
    Bubble::tip_shortcut(p, label, shortcut, anchor, W, H)
}

/// The device pixels that differ between two pictures, as (x, y).
fn differing(a: &Bitmap, b: &Bitmap) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for y in 0..a.height {
        for x in 0..a.width {
            let i = ((y * a.width + x) * 4) as usize;
            if a.pixels[i..i + 4] != b.pixels[i..i + 4] {
                out.push((x, y));
            }
        }
    }
    out
}

#[test]
fn an_empty_shortcut_is_the_plain_tip_pixel_for_pixel() {
    for pal in [&LIGHT, &DARK] {
        for scale in [1.0, 1.5] {
            for (label, anchor) in [
                ("Archive", ANCHOR),
                ("", ANCHOR),
                ("Mark as read", Rect::new(2.3, 380.2, 40.4, 24.0)),
                (&"a very long label ".repeat(40), ANCHOR),
            ] {
                let plain = image(pal, scale, |p| {
                    Bubble::tip(p, label, anchor, W, H).draw(p, pal);
                });
                let with = image(pal, scale, |p| {
                    let t = tip(p, label, "", anchor);
                    t.draw(p, pal);
                });
                assert!(plain.pixels == with.pixels);
                let faded = image(pal, scale, |p| {
                    Bubble::tip(p, label, anchor, W, H).draw_presence(p, pal, 0.4);
                });
                let faded_with = image(pal, scale, |p| {
                    tip(p, label, "", anchor).draw_presence(p, pal, 0.4);
                });
                assert!(faded.pixels == faded_with.pixels);
            }
        }
    }
}

#[test]
fn the_shortcut_is_drawn_in_the_muted_colour_to_the_right_of_the_label() {
    let mut loud = LIGHT;
    loud.muted = [255, 0, 0];
    let mut other = LIGHT;
    other.muted = [0, 0, 255];
    let (a, b) = (
        image(&loud, 1.0, |p| {
            tip(p, "Archive", "Shift+U", ANCHOR).draw(p, &loud)
        }),
        image(&other, 1.0, |p| {
            tip(p, "Archive", "Shift+U", ANCHOR).draw(p, &other)
        }),
    );
    let r = measure(|p| tip(p, "Archive", "Shift+U", ANCHOR).rect());
    let label_w = measure(|p| p.measure(Face::Ui, 12.0, "Archive"));
    let muted_ink = differing(&a, &b);
    assert!(muted_ink.len() > 20);
    for (x, y) in &muted_ink {
        assert!(*x as f32 >= r.x + 9.0 + label_w + 11.0, "{x}");
        assert!(r.contains(*x as f32, *y as f32));
    }
    // The label is in the text colour: changing that colour changes only pixels left of the gap.
    let mut text_changed = LIGHT;
    text_changed.text = [0, 200, 0];
    let c = image(&text_changed, 1.0, |p| {
        tip(p, "Archive", "Shift+U", ANCHOR).draw(p, &text_changed)
    });
    let base = image(&LIGHT, 1.0, |p| {
        tip(p, "Archive", "Shift+U", ANCHOR).draw(p, &LIGHT)
    });
    let label_ink = differing(&base, &c);
    assert!(label_ink.len() > 20);
    for (x, _) in &label_ink {
        assert!((*x as f32) < r.x + 9.0 + label_w + 2.0, "{x}");
    }
}

fn measure<T>(f: impl FnOnce(&mut Painter<'_>) -> T) -> T {
    f(&mut Painter::new(
        &mut Bitmap::new(1, 1),
        &mut Gfx::new(),
        1.0,
    ))
}

use crate::gfx::Face;

#[test]
fn the_bubble_is_as_wide_as_both_texts_a_gap_and_the_padding() {
    measure(|p| {
        let t = tip(p, "Archive", "E", ANCHOR);
        let want =
            p.measure(Face::Ui, 12.0, "Archive") + 12.0 + p.measure(Face::Ui, 12.0, "E") + 18.0;
        assert_eq!(t.rect().w, want.ceil());
        assert_eq!(t.rect().h, 26.0);
        let plain = Bubble::tip(p, "Archive", ANCHOR, W, H);
        assert!(t.rect().w > plain.rect.w);
        assert_eq!(t.rect().y, plain.rect.y);
        assert_eq!(t.label(), "Archive");
        assert_eq!(t.shortcut(), "E");
        assert!(t.bounds().contains(t.rect().x, t.rect().y));
    });
}

#[test]
fn it_is_placed_like_a_plain_tip_against_the_anchor_and_the_window() {
    measure(|p| {
        for anchor in [
            ANCHOR,
            Rect::new(0.0, 0.0, 20.0, 20.0),
            Rect::new(500.0, 10.0, 20.0, 20.0),
            Rect::new(480.0, 380.0, 40.0, 20.0),
            Rect::new(3.0, 385.0, 10.0, 12.0),
        ] {
            let t = tip(p, "Mark as read", "Shift+U", anchor);
            let plain = Bubble::tip(p, "Mark as read", anchor, W, H);
            assert_eq!(t.rect().y, plain.rect.y, "{anchor:?}");
            assert!(
                t.rect().x >= 8.0 && t.rect().right() <= W - 8.0,
                "{anchor:?}"
            );
            // Centred on the anchor where the window leaves room.
            let centred = anchor.cx() - t.rect().w / 2.0;
            if centred >= 8.0 && centred + t.rect().w <= W - 8.0 {
                assert!((t.rect().x - centred).abs() <= 0.5, "{anchor:?}");
            }
        }
        // Below the anchor, and above it at the foot of the window.
        assert_eq!(
            tip(p, "A", "B", ANCHOR).rect().y,
            (ANCHOR.bottom() + 6.0).round()
        );
        let low = Rect::new(200.0, 380.0, 40.0, 16.0);
        assert!(tip(p, "A", "B", low).rect().bottom() <= low.y);
    });
}

#[test]
fn a_long_label_is_cut_with_an_ellipsis_and_the_shortcut_stays_whole() {
    let label = "A rather long label that cannot possibly fit ".repeat(20);
    let t = measure(|p| tip(p, &label, "Shift+U", ANCHOR));
    assert!(t.label().ends_with('…'));
    assert!(t.label().len() < label.len());
    assert_eq!(t.shortcut(), "Shift+U");
    assert_eq!(t.rect().w, W - 16.0);
    let mut loud = LIGHT;
    loud.muted = [255, 0, 0];
    let mut other = LIGHT;
    other.muted = [0, 0, 255];
    let (a, b) = (
        image(&loud, 1.0, |p| {
            tip(p, &label, "Shift+U", ANCHOR).draw(p, &loud)
        }),
        image(&other, 1.0, |p| {
            tip(p, &label, "Shift+U", ANCHOR).draw(p, &other)
        }),
    );
    let sc_w = measure(|p| p.measure(Face::Ui, 12.0, "Shift+U"));
    let ink = differing(&a, &b);
    let right = ink.iter().map(|(x, _)| *x).max().unwrap() as f32;
    let left = ink.iter().map(|(x, _)| *x).min().unwrap() as f32;
    assert!(right <= W - 8.0 - 9.0 + 1.0);
    assert!(right - left >= sc_w - 4.0);
}

#[test]
fn nonsense_input_does_not_panic() {
    let nan = f32::NAN;
    let inf = f32::INFINITY;
    image(&LIGHT, 1.0, |p| {
        for anchor in [
            Rect::new(nan, nan, nan, nan),
            Rect::new(inf, -inf, inf, inf),
            Rect::new(1e30, 1e30, 1e30, 1e30),
            Rect::default(),
        ] {
            for (w, h) in [
                (W, H),
                (0.0, 0.0),
                (nan, nan),
                (-5.0, 3.0),
                (inf, inf),
                (10.0, 400.0),
            ] {
                for (label, shortcut) in
                    [("", ""), ("", "E"), ("Archive", "E"), ("x\0\u{301}", "👩‍💻")]
                {
                    let t = Bubble::tip_shortcut(p, label, shortcut, anchor, w, h);
                    t.draw(p, &LIGHT);
                    t.draw_presence(p, &LIGHT, 0.5);
                    let _ = (t.bounds(), t.presence_bounds());
                }
            }
        }
        let long = "é".repeat(20_000);
        tip(p, &long, &long, ANCHOR).draw(p, &LIGHT);
        tip(p, "ok", "E", ANCHOR).draw_presence(p, &LIGHT, f32::NAN);
    });
}

#[test]
fn fading_at_one_is_the_plain_draw_and_at_zero_draws_nothing() {
    let t = |p: &mut Painter<'_>| tip(p, "Delete", "Del", ANCHOR);
    let drawn = image(&DARK, 1.0, |p| t(p).draw(p, &DARK));
    let one = image(&DARK, 1.0, |p| t(p).draw_presence(p, &DARK, 1.0));
    assert!(drawn.pixels == one.pixels);
    let bare = image(&DARK, 1.0, |_| {});
    let zero = image(&DARK, 1.0, |p| t(p).draw_presence(p, &DARK, 0.0));
    assert!(bare.pixels == zero.pixels);
    let half = image(&DARK, 1.0, |p| t(p).draw_presence(p, &DARK, 0.5));
    assert!(half.pixels != bare.pixels && half.pixels != drawn.pixels);
    let b = measure(|p| t(p).presence_bounds());
    for (x, y) in differing(&bare, &half) {
        assert!(b.contains(x as f32, y as f32));
    }
}

#[test]
#[ignore = "writes a picture to look at"]
fn tip_shortcut_specimen() {
    let _ = fixed_fonts;
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    for (pal, theme) in [(&LIGHT, "light"), (&DARK, "dark")] {
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            let picture = image(pal, scale, |p| {
                let rows = [
                    ("Archive", "E"),
                    ("Reply", "R"),
                    ("Mark as read", "Shift+U"),
                    ("Delete", "Del"),
                    ("Archive", ""),
                ];
                for (i, (label, sc)) in rows.into_iter().enumerate() {
                    let anchor = Rect::new(
                        30.0 + 160.0 * (i % 3) as f32,
                        30.0 + 80.0 * (i / 3) as f32,
                        80.0,
                        28.0,
                    );
                    p.frame(anchor, 5.0, pal.popup, pal.popup_line);
                    tip(p, label, sc, anchor).draw(p, pal);
                }
                // Near the right edge, flipped above at the foot, and a label cut short.
                let edge = Rect::new(470.0, 140.0, 40.0, 28.0);
                p.frame(edge, 5.0, pal.popup, pal.popup_line);
                tip(p, "Mark as read", "Shift+U", edge).draw(p, pal);
                let foot = Rect::new(40.0, 360.0, 80.0, 28.0);
                p.frame(foot, 5.0, pal.popup, pal.popup_line);
                tip(p, "Move to trash", "Del", foot).draw(p, pal);
                let narrow = Bubble::tip_shortcut(
                    p,
                    &"Long label ".repeat(30),
                    "Ctrl+Shift+K",
                    Rect::new(200.0, 220.0, 80.0, 28.0),
                    300.0,
                    H,
                );
                narrow.draw(p, pal);
            });
            picture
                .write_png(&out.join(format!("tip-shortcut-{theme}{suffix}.png")))
                .unwrap();
        }
    }
}

#[test]
fn in_a_window_barely_wider_than_the_padding_nothing_is_drawn_outside_the_frame() {
    let mut loud = LIGHT;
    loud.muted = [255, 0, 0];
    let mut other = LIGHT;
    other.muted = [0, 0, 255];
    for win_w in [18.0, 24.0, 30.0, 40.0] {
        let paint = |pal: &Palette| {
            let mut bmp = Bitmap::new(W as u32, H as u32);
            bmp.clear(pal.page);
            let mut gfx = Gfx::new();
            let (rect, shortcut) = {
                let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                let t = Bubble::tip_shortcut(&mut p, "Archive", "Shift+U", ANCHOR, win_w, H);
                t.draw(&mut p, pal);
                (t.rect(), t.shortcut().to_string())
            };
            (bmp, rect, shortcut)
        };
        let (a, frame, shortcut) = paint(&loud);
        let (b, ..) = paint(&other);
        // The muted colour is the shortcut's alone: where it changes the picture, a shortcut is
        // drawn, and that has to be inside the frame.
        for (x, y) in differing(&a, &b) {
            assert!(
                frame.contains(x as f32 + 0.5, y as f32 + 0.5),
                "win {win_w}: ({x}, {y}) is outside {frame:?}"
            );
        }
        if win_w <= 24.0 {
            assert!(shortcut.is_empty(), "no room for even its ellipsis");
        }
    }
}

//! Tests of `live_picture`: the copy is checked byte for byte against the source, the pixels
//! around it against the page drawn before, the stretch against the plain formula, the
//! rounded corners against `Painter::image`, and the plan against a walk over every pixel.

use super::*;
use crate::gfx::Gfx;
use mdshared_text::Bitmap;

/// The page colour under every picture, as the bitmap holds it (BGRA).
const PAGE: [u8; 4] = [40, 90, 200, 255];

/// A small pseudo-random generator with a fixed seed, for the walks.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }

    /// A whole number in `lo..hi`.
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % (hi - lo) as u32) as i32
    }
}

/// A frame's bytes, `w` by `h` with rows `stride` bytes apart: every pixel differs from its
/// neighbours and from the page, its fourth byte is `alpha(x, y)`, and the padding between
/// rows is 0xEE, which no pixel holds in its first three bytes.
fn source(w: u32, h: u32, stride: usize, alpha: impl Fn(u32, u32) -> u8) -> Vec<u8> {
    let mut bytes = vec![0xEE; stride * h as usize];
    for y in 0..h {
        for x in 0..w {
            let o = y as usize * stride + x as usize * 4;
            bytes[o..o + 4].copy_from_slice(&[
                (x * 7 + y * 3) as u8 % 200,
                (x * 5 + y * 11 + 1) as u8 % 200,
                (x + y * 13 + 2) as u8 % 200,
                alpha(x, y),
            ]);
        }
    }
    bytes
}

/// The source pixel at `x, y` of a frame made by [`source`].
fn source_at(bytes: &[u8], stride: usize, x: usize, y: usize) -> [u8; 4] {
    let o = y * stride + x * 4;
    [bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]
}

/// A page of `w` by `h` device px, filled with [`PAGE`], with `draw` on it at `scale`.
fn page(w: u32, h: u32, scale: f32, draw: impl FnOnce(&mut Painter<'_>)) -> Bitmap {
    let mut bmp = Bitmap::new(w, h);
    for px in bmp.pixels.as_chunks_mut::<4>().0 {
        *px = PAGE;
    }
    let mut gfx = Gfx::new();
    draw(&mut Painter::new(&mut bmp, &mut gfx, scale));
    bmp
}

fn at(bmp: &Bitmap, x: i32, y: i32) -> [u8; 4] {
    let o = (y as usize * bmp.width as usize + x as usize) * 4;
    [
        bmp.pixels[o],
        bmp.pixels[o + 1],
        bmp.pixels[o + 2],
        bmp.pixels[o + 3],
    ]
}

/// Checks every pixel of `bmp`: inside `area` (device px, far edges outside) it is
/// `inside(x, y)` offsets from the area's corner; outside it is still the page.
fn check(bmp: &Bitmap, area: (i32, i32, i32, i32), inside: impl Fn(usize, usize) -> [u8; 4]) {
    for y in 0..bmp.height as i32 {
        for x in 0..bmp.width as i32 {
            let got = at(bmp, x, y);
            if x >= area.0 && x < area.2 && y >= area.1 && y < area.3 {
                let want = inside((x - area.0) as usize, (y - area.1) as usize);
                assert_eq!(got, want, "inside at {x},{y}");
            } else {
                assert_eq!(got, PAGE, "outside at {x},{y}");
            }
        }
    }
}

#[test]
fn a_frame_of_the_rectangles_size_is_copied_byte_for_byte_and_nothing_outside_changes() {
    for scale in [1.0_f32, 1.25, 1.5, 2.0] {
        let dst = Rect::new(7.0, 5.0, 33.0, 21.0);
        let (w, h) = device_size(dst, scale).unwrap();
        let bytes = source(w, h, w as usize * 4, |_, _| 255);
        let mut placed = (0, 0, 0, 0);
        let bmp = page(120, 80, scale, |p| {
            placed = p.dev_rect(dst);
            let frame = Frame::new(&bytes, w, h);
            assert!(LivePicture::default().draw(p, frame, dst));
        });
        assert_eq!(
            (placed.2 - placed.0, placed.3 - placed.1),
            (w as i32, h as i32)
        );
        check(&bmp, placed, |x, y| source_at(&bytes, w as usize * 4, x, y));
        // The same thing said of the bytes: each drawn row is the source row.
        for y in 0..h as usize {
            let o = ((placed.1 as usize + y) * 120 + placed.0 as usize) * 4;
            let row = w as usize * 4;
            assert_eq!(bmp.pixels[o..o + row], bytes[y * row..(y + 1) * row]);
        }
    }
}

#[test]
fn the_fourth_byte_of_an_opaque_frame_is_ignored_and_written_as_255() {
    // 254 is the mark the frosted chrome keeps in the bitmap's fourth byte: an opaque frame
    // must not be able to write it.
    let bytes = source(20, 10, 80, |x, y| if (x + y) % 2 == 0 { 254 } else { 0 });
    let dst = Rect::new(3.0, 4.0, 20.0, 10.0);
    let bmp = page(40, 30, 1.0, |p| {
        assert!(LivePicture::new(Format::Opaque).draw(p, Frame::new(&bytes, 20, 10), dst));
    });
    check(&bmp, (3, 4, 23, 14), |x, y| {
        let s = source_at(&bytes, 80, x, y);
        [s[0], s[1], s[2], 255]
    });
}

#[test]
fn a_stride_wider_than_a_row_skips_the_padding_and_needs_no_bytes_after_the_last_row() {
    let stride = 20 * 4 + 12;
    let mut bytes = source(20, 10, stride, |_, _| 255);
    // The last row holds its pixels and nothing more, as a mapped texture's may.
    bytes.truncate(stride * 9 + 80);
    let frame = Frame::with_stride(&bytes, 20, 10, stride);
    assert!(frame.usable());
    let dst = Rect::new(1.0, 2.0, 20.0, 10.0);
    let bmp = page(30, 20, 1.0, |p| {
        assert!(LivePicture::default().draw(p, frame, dst));
    });
    check(&bmp, (1, 2, 21, 12), |x, y| source_at(&bytes, stride, x, y));
}

#[test]
fn the_painters_clip_cuts_the_copy_and_a_clip_beside_the_picture_draws_nothing() {
    let bytes = source(40, 30, 160, |_, _| 255);
    let dst = Rect::new(10.0, 10.0, 40.0, 30.0);
    let bmp = page(80, 60, 1.0, |p| {
        let old = p.clip(Rect::new(20.0, 5.0, 15.0, 22.0));
        assert!(LivePicture::default().draw(p, Frame::new(&bytes, 40, 30), dst));
        p.restore(old);
        let old = p.clip(Rect::new(60.0, 45.0, 10.0, 10.0));
        assert!(!LivePicture::default().draw(p, Frame::new(&bytes, 40, 30), dst));
        p.restore(old);
    });
    // The clip's part of the picture, with the source pixels that belong there.
    check(&bmp, (20, 10, 35, 27), |x, y| {
        source_at(&bytes, 160, x + 10, y)
    });
}

#[test]
fn the_painters_offset_moves_the_picture_by_whole_device_pixels() {
    let dst = Rect::new(4.0, 6.0, 20.0, 12.0);
    let (w, h) = device_size(dst, 1.5).unwrap();
    let bytes = source(w, h, w as usize * 4, |_, _| 255);
    let mut placed = (0, 0, 0, 0);
    let bmp = page(100, 80, 1.5, |p| {
        let old = p.offset(9.0, 13.0);
        placed = p.dev_rect(dst);
        assert!(LivePicture::default().draw(p, Frame::new(&bytes, w, h), dst));
        p.restore_offset(old);
    });
    assert_eq!(placed.0, 6 + 14);
    check(&bmp, placed, |x, y| source_at(&bytes, w as usize * 4, x, y));
}

#[test]
fn a_smaller_frame_is_laid_at_the_corner_and_the_rest_of_the_rectangle_is_left_alone() {
    let bytes = source(12, 7, 48, |_, _| 255);
    let dst = Rect::new(5.0, 5.0, 30.0, 20.0);
    let bmp = page(50, 40, 1.0, |p| {
        assert!(LivePicture::default().draw(p, Frame::new(&bytes, 12, 7), dst));
    });
    check(&bmp, (5, 5, 17, 12), |x, y| source_at(&bytes, 48, x, y));
}

#[test]
fn a_larger_frame_is_cut_at_the_rectangles_right_and_bottom_edges() {
    let bytes = source(60, 50, 240, |_, _| 255);
    let dst = Rect::new(5.0, 5.0, 30.0, 20.0);
    let bmp = page(50, 40, 1.0, |p| {
        assert!(LivePicture::default().draw(p, Frame::new(&bytes, 60, 50), dst));
    });
    check(&bmp, (5, 5, 35, 25), |x, y| source_at(&bytes, 240, x, y));
}

#[test]
fn a_stretched_frame_takes_the_source_pixel_under_each_device_pixels_centre() {
    // Stretched, squeezed, one of each, a single source pixel, and far more squeezed than
    // one step a pixel.
    for (fw, fh) in [(7_u32, 5_u32), (90, 70), (13, 64), (1, 1), (400, 3)] {
        let stride = fw as usize * 4 + 8;
        let bytes = source(fw, fh, stride, |_, _| 255);
        let dst = Rect::new(6.0, 4.0, 31.0, 23.0);
        let live = LivePicture::default().fit(Fit::Stretch);
        let bmp = page(50, 40, 1.0, |p| {
            assert!(live.draw(p, Frame::with_stride(&bytes, fw, fh, stride), dst));
        });
        // The plain way: floor((2 i + 1) * source / (2 n)) with a division for each pixel.
        check(&bmp, (6, 4, 37, 27), |x, y| {
            let sx = (2 * x + 1) * fw as usize / 62;
            let sy = (2 * y + 1) * fh as usize / 46;
            source_at(&bytes, stride, sx, sy)
        });
        // A clip that starts in the middle starts the walk in the middle.
        let cut = page(50, 40, 1.0, |p| {
            let old = p.clip(Rect::new(19.0, 11.0, 9.0, 30.0));
            assert!(live.draw(p, Frame::with_stride(&bytes, fw, fh, stride), dst));
            p.restore(old);
        });
        check(&cut, (19, 11, 28, 27), |x, y| {
            at(&bmp, x as i32 + 19, y as i32 + 11)
        });
    }
}

#[test]
fn a_stretched_frame_of_the_rectangles_size_is_the_plain_copy() {
    let bytes = source(30, 20, 120, |_, _| 255);
    let dst = Rect::new(5.0, 5.0, 30.0, 20.0);
    let draw = |fit| {
        page(50, 40, 1.0, |p| {
            assert!(
                LivePicture::default()
                    .fit(fit)
                    .draw(p, Frame::new(&bytes, 30, 20), dst)
            );
        })
    };
    assert_eq!(draw(Fit::Stretch).pixels, draw(Fit::Clip).pixels);
}

#[test]
fn a_premultiplied_frame_is_laid_over_the_page_and_keeps_the_pages_fourth_byte() {
    // Columns of alpha 255, 128, 1 and 0, the colours multiplied by it as the format says.
    let alphas = [255_u8, 128, 1, 0];
    let mut bytes = vec![0_u8; 16 * 8 * 4];
    for (i, px) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let a = alphas[(i % 16) / 4];
        let straight = [(i * 9 % 256) as u32, (i * 5 % 256) as u32, 200];
        let pre = straight.map(|c| ((c * a as u32 + 127) / 255) as u8);
        *px = [pre[0], pre[1], pre[2], a];
    }
    let dst = Rect::new(2.0, 2.0, 16.0, 8.0);
    let bmp = page(24, 14, 1.0, |p| {
        let frame = Frame::new(&bytes, 16, 8);
        assert!(LivePicture::new(Format::Premultiplied).draw(p, frame, dst));
    });
    check(&bmp, (2, 2, 18, 10), |x, y| {
        let s = source_at(&bytes, 64, x, y);
        // A second way: floating point, rounded to the nearest.
        let mix = |ch: usize| {
            let v = s[ch] as f64 + PAGE[ch] as f64 * (255.0 - s[3] as f64) / 255.0;
            (v + 0.5).floor().min(255.0) as u8
        };
        let want = [mix(0), mix(1), mix(2), PAGE[3]];
        match s[3] {
            255 => assert_eq!([want[0], want[1], want[2]], [s[0], s[1], s[2]]),
            0 => assert_eq!(want, PAGE),
            _ => {}
        }
        want
    });
}

#[test]
fn a_premultiplied_colour_above_its_alpha_stops_at_255() {
    let bytes = [250_u8, 250, 250, 10].repeat(4);
    let bmp = page(4, 4, 1.0, |p| {
        let live = LivePicture::new(Format::Premultiplied);
        assert!(live.draw(p, Frame::new(&bytes, 2, 2), Rect::new(1.0, 1.0, 2.0, 2.0)));
    });
    // 250 + 200 * 245 / 255 is far past 255.
    assert_eq!(at(&bmp, 1, 1)[2], 255);
    assert_eq!(at(&bmp, 0, 0), PAGE);
}

#[test]
fn rounded_corners_match_the_painters_image_and_the_rest_is_still_the_source() {
    for (scale, radius) in [(1.0_f32, 6.0_f32), (1.5, 8.0), (2.0, 300.0)] {
        let dst = Rect::new(4.0, 3.0, 40.0, 26.0);
        let (w, h) = device_size(dst, scale).unwrap();
        let bytes = source(w, h, w as usize * 4, |_, _| 255);
        // The same pixels as straight RGBA, for `Painter::image`.
        let rgba: Vec<u8> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|s| [s[2], s[1], s[0], 255])
            .collect();
        let mut placed = (0, 0, 0, 0);
        let live = page(100, 70, scale, |p| {
            placed = p.dev_rect(dst);
            let picture = LivePicture::default().radius(radius);
            assert!(picture.draw(p, Frame::new(&bytes, w, h), dst));
        });
        let image = page(100, 70, scale, |p| p.image(&rgba, w, h, dst, radius, 1.0));
        let rad = (radius * scale).min(w as f32 / 2.0).min(h as f32 / 2.0);
        let band = rad.ceil() as i32;
        let (mut cut, mut whole) = (0, 0);
        for y in 0..70 {
            for x in 0..100 {
                let (a, b) = (at(&live, x, y), at(&image, x, y));
                for ch in 0..3 {
                    assert!(
                        a[ch].abs_diff(b[ch]) <= 2,
                        "{x},{y} at {scale}: {a:?} {b:?}"
                    );
                }
                let inside = x >= placed.0 && x < placed.2 && y >= placed.1 && y < placed.3;
                if !inside {
                    assert_eq!(a, PAGE);
                    continue;
                }
                let in_corner = (x < placed.0 + band || x >= placed.2 - band)
                    && (y < placed.1 + band || y >= placed.3 - band);
                let s = source_at(
                    &bytes,
                    w as usize * 4,
                    (x - placed.0) as usize,
                    (y - placed.1) as usize,
                );
                if !in_corner {
                    assert_eq!(a, s, "outside the corner squares at {x},{y}");
                    whole += 1;
                } else if a == PAGE {
                    cut += 1;
                }
            }
        }
        // The very corner pixel is cut away, and there is a copied middle (none when the
        // radius is half the smaller side and the bands meet, but then the sides remain).
        assert_eq!(at(&live, placed.0, placed.1), PAGE);
        assert_eq!(at(&live, placed.2 - 1, placed.3 - 1), PAGE);
        assert!(cut >= 4 && whole > 0, "{cut} cut, {whole} whole at {scale}");
    }
}

#[test]
fn a_radius_that_is_not_a_number_or_is_below_zero_does_not_panic() {
    let bytes = source(20, 20, 80, |_, _| 255);
    let dst = Rect::new(2.0, 2.0, 20.0, 20.0);
    let square = page(24, 24, 1.0, |p| {
        assert!(LivePicture::default().draw(p, Frame::new(&bytes, 20, 20), dst));
    });
    for radius in [-5.0, -0.0, f32::NEG_INFINITY] {
        let bmp = page(24, 24, 1.0, |p| {
            let picture = LivePicture::default().radius(radius);
            assert!(picture.draw(p, Frame::new(&bytes, 20, 20), dst));
        });
        assert_eq!(bmp.pixels, square.pixels, "radius {radius}");
    }
    // Infinite and NaN round as far as half the smaller side, as `Painter::image` does.
    let half = page(24, 24, 1.0, |p| {
        let picture = LivePicture::default().radius(10.0);
        assert!(picture.draw(p, Frame::new(&bytes, 20, 20), dst));
    });
    for radius in [f32::INFINITY, f32::NAN, 1.0e30] {
        let bmp = page(24, 24, 1.0, |p| {
            let picture = LivePicture::default().radius(radius);
            assert!(picture.draw(p, Frame::new(&bytes, 20, 20), dst));
        });
        assert_eq!(bmp.pixels, half.pixels, "radius {radius}");
    }
}

#[test]
fn nonsense_frames_rectangles_and_scales_draw_nothing_and_do_not_panic() {
    let bytes = source(8, 8, 32, |_, _| 255);
    let good = Rect::new(1.0, 1.0, 8.0, 8.0);
    let frames = [
        Frame::new(&bytes, 0, 8),
        Frame::new(&bytes, 8, 0),
        Frame::new(&[], 8, 8),
        Frame::new(&bytes[..255], 8, 8),
        Frame::new(&bytes, 9, 8),
        Frame::new(&bytes, u32::MAX, u32::MAX),
        Frame::with_stride(&bytes, 8, 8, 31),
        Frame::with_stride(&bytes, 8, 8, 0),
        Frame::with_stride(&bytes, 8, 8, 33),
        Frame::with_stride(&bytes, 8, 8, usize::MAX),
    ];
    let rects = [
        Rect::new(1.0, 1.0, 0.0, 8.0),
        Rect::new(1.0, 1.0, 8.0, 0.0),
        Rect::new(1.0, 1.0, -8.0, 8.0),
        Rect::new(f32::NAN, 1.0, 8.0, 8.0),
        Rect::new(1.0, 1.0, f32::INFINITY, 8.0),
        Rect::new(1.0, f32::NEG_INFINITY, 8.0, 8.0),
        Rect::new(1.0, 1.0, 8.0, f32::NAN),
        Rect::new(500.0, 1.0, 8.0, 8.0),
        Rect::new(-500.0, -500.0, 8.0, 8.0),
        Rect::new(1.0, 1.0, 0.2, 0.2),
    ];
    for fit in [Fit::Clip, Fit::Stretch] {
        for format in [Format::Opaque, Format::Premultiplied] {
            let live = LivePicture::new(format).fit(fit).radius(3.0);
            let bmp = page(16, 16, 1.0, |p| {
                for frame in frames {
                    assert!(!frame.usable(), "{frame:?}");
                    assert!(!live.draw(p, frame, good), "{frame:?}");
                }
                for rect in rects {
                    assert!(!live.draw(p, Frame::new(&bytes, 8, 8), rect), "{rect:?}");
                }
            });
            check(&bmp, (0, 0, 0, 0), |_, _| PAGE);
            for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
                let bmp = page(16, 16, scale, |p| {
                    assert!(
                        !live.draw(p, Frame::new(&bytes, 8, 8), good),
                        "scale {scale}"
                    );
                });
                check(&bmp, (0, 0, 0, 0), |_, _| PAGE);
            }
        }
    }
}

#[test]
fn a_huge_rectangle_draws_only_what_the_bitmap_holds() {
    let bytes = source(8, 8, 32, |_, _| 255);
    // Clipped: the frame at the corner. Stretched: every pixel is a source pixel.
    let huge = Rect::new(-1.0e30, -1.0e30, 2.0e30, 2.0e30);
    let far = Rect::new(2.0, 3.0, 3.0e9, 3.0e9);
    let bmp = page(16, 16, 1.0, |p| {
        assert!(LivePicture::default().draw(p, Frame::new(&bytes, 8, 8), far));
    });
    check(&bmp, (2, 3, 10, 11), |x, y| source_at(&bytes, 32, x, y));
    for rect in [huge, far] {
        let bmp = page(16, 16, 1.0, |p| {
            let live = LivePicture::new(Format::Premultiplied)
                .fit(Fit::Stretch)
                .radius(4.0);
            live.draw(p, Frame::new(&bytes, 8, 8), rect);
            LivePicture::default().draw(p, Frame::new(&bytes, 8, 8), rect);
        });
        assert_eq!(bmp.pixels.len(), 16 * 16 * 4);
    }
}

#[test]
fn a_bitmap_with_no_pixels_or_a_short_buffer_is_left_alone() {
    let bytes = source(8, 8, 32, |_, _| 255);
    let dst = Rect::new(0.0, 0.0, 8.0, 8.0);
    let mut gfx = Gfx::new();
    let mut empty = Bitmap::new(0, 0);
    let mut p = Painter::new(&mut empty, &mut gfx, 1.0);
    assert!(!LivePicture::default().draw(&mut p, Frame::new(&bytes, 8, 8), dst));
    let mut short = Bitmap::new(8, 8);
    short.pixels.truncate(100);
    let mut p = Painter::new(&mut short, &mut gfx, 1.0);
    assert!(!LivePicture::default().draw(&mut p, Frame::new(&bytes, 8, 8), dst));
    assert!(short.pixels.iter().all(|&b| b == 0));
}

#[test]
fn drawing_keeps_no_state_so_a_second_draw_and_a_copied_picture_give_the_same_pixels() {
    let bytes = source(30, 20, 120, |x, _| (x * 8) as u8);
    let dst = Rect::new(5.0, 5.0, 30.0, 20.0);
    let live = LivePicture::new(Format::Premultiplied).radius(5.0);
    let copy = live;
    assert_eq!(live, copy);
    let once = page(50, 40, 1.0, |p| {
        live.draw(p, Frame::new(&bytes, 30, 20), dst);
    });
    let opaque = source(30, 20, 120, |_, _| 255);
    let twice = page(50, 40, 1.0, |p| {
        // An opaque frame in between replaces everything; the same call then gives the
        // same picture only if nothing was remembered.
        LivePicture::default().draw(p, Frame::new(&opaque, 30, 20), dst);
        p.fill(Rect::new(0.0, 0.0, 50.0, 40.0), [PAGE[2], PAGE[1], PAGE[0]]);
        copy.draw(p, Frame::new(&bytes, 30, 20), dst);
    });
    assert_eq!(once.pixels, twice.pixels);
}

#[test]
fn device_size_is_the_size_the_painter_places_the_rectangle_at() {
    let mut rng = Lcg(0x5EED_CA11);
    let mut bmp = Bitmap::new(4, 4);
    let mut gfx = Gfx::new();
    for _ in 0..4000 {
        let scale = [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0][rng.next() as usize % 7];
        let r = Rect::new(
            rng.range(-4000, 4000) as f32 / 8.0,
            rng.range(-4000, 4000) as f32 / 8.0,
            rng.range(0, 30000) as f32 / 8.0,
            rng.range(0, 30000) as f32 / 8.0,
        );
        let mut p = Painter::new(&mut bmp, &mut gfx, scale);
        // An offset moves both edges alike and so does not change the size.
        p.offset(rng.range(-50, 50) as f32, rng.range(-50, 50) as f32);
        let (x0, y0, x1, y1) = p.dev_rect(r);
        let want = (x1 > x0 && y1 > y0).then_some(((x1 - x0) as u32, (y1 - y0) as u32));
        assert_eq!(device_size(r, scale), want, "{r:?} at {scale}");
    }
    // The map of the brief: the whole of a 2560 x 1000 px area at each usual scale.
    for scale in [1.0_f32, 1.25, 1.5, 2.0] {
        let r = Rect::new(0.0, 0.0, 2560.0 / scale, 1000.0 / scale);
        assert_eq!(device_size(r, scale), Some((2560, 1000)));
    }
}

#[test]
fn device_size_of_nonsense_is_none() {
    let good = Rect::new(1.0, 1.0, 8.0, 8.0);
    for scale in [0.0, -2.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(device_size(good, scale), None);
    }
    for r in [
        Rect::new(f32::NAN, 1.0, 8.0, 8.0),
        Rect::new(1.0, 1.0, f32::INFINITY, 8.0),
        Rect::new(1.0, 1.0, 0.0, 8.0),
        Rect::new(1.0, 1.0, 8.0, -3.0),
        Rect::new(1.0, 1.0, 0.3, 0.3),
    ] {
        assert_eq!(device_size(r, 1.0), None, "{r:?}");
    }
    // Far past what a bitmap can be: the edges stop at the painter's own limits.
    let huge = device_size(Rect::new(-1.0e30, 0.0, 2.0e30, 10.0), 1.0);
    assert_eq!(huge, Some((u32::MAX, 10)));
}

#[test]
fn a_frame_says_its_size_and_whether_it_can_be_drawn() {
    let bytes = [0_u8; 100];
    assert_eq!(Frame::new(&bytes, 5, 5).size(), (5, 5));
    assert!(Frame::new(&bytes, 5, 5).usable());
    assert!(!Frame::new(&bytes, 5, 6).usable());
    assert!(!Frame::new(&bytes[..99], 5, 5).usable());
    // Rows 24 bytes apart: four of them and the fifth's own 20 bytes are 116.
    assert!(!Frame::with_stride(&bytes, 5, 5, 24).usable());
    assert!(Frame::with_stride(&bytes, 5, 4, 24).usable());
    assert!(Frame::with_stride(&bytes[..92], 5, 4, 24).usable());
    assert!(!Frame::with_stride(&bytes[..91], 5, 4, 24).usable());
    assert!(!Frame::with_stride(&bytes, 5, 4, 19).usable());
    assert_eq!(Frame::with_stride(&bytes, 5, 4, 24).size(), (5, 4));
    // The pixels are not printed.
    let text = format!("{:?}", Frame::new(&bytes, 5, 5));
    assert_eq!(
        text,
        "Frame { width: 5, height: 5, stride: 20, bytes: 100 }"
    );
}

#[test]
fn the_default_picture_is_opaque_clipped_and_square() {
    assert_eq!(LivePicture::default(), LivePicture::new(Format::Opaque));
    assert_eq!(Format::default(), Format::Opaque);
    assert_eq!(Fit::default(), Fit::Clip);
    assert_eq!(
        LivePicture::default(),
        LivePicture::new(Format::Opaque).fit(Fit::Clip).radius(0.0)
    );
    assert_ne!(LivePicture::default(), LivePicture::default().radius(1.0));
    assert_ne!(
        LivePicture::default(),
        LivePicture::default().fit(Fit::Stretch)
    );
}

#[test]
fn the_plan_writes_exactly_the_pixels_a_walk_over_every_pixel_finds() {
    let mut rng = Lcg(0xCA11_0001);
    for round in 0..3000 {
        let bitmap = (rng.range(1, 40) as u32, rng.range(1, 40) as u32);
        let source = (rng.range(1, 50) as u32, rng.range(1, 50) as u32);
        let x0 = rng.range(-30, 50);
        let y0 = rng.range(-30, 50);
        let placed = (x0, y0, x0 + rng.range(-3, 60), y0 + rng.range(-3, 60));
        // A clip inside the bitmap, as the painter keeps it; sometimes empty.
        let cx = rng.range(0, bitmap.0 as i32 + 1);
        let cy = rng.range(0, bitmap.1 as i32 + 1);
        let clip = (
            cx,
            cy,
            rng.range(cx - 2, bitmap.0 as i32 + 1),
            rng.range(cy - 2, bitmap.1 as i32 + 1),
        );
        let fit = if round % 2 == 0 {
            Fit::Clip
        } else {
            Fit::Stretch
        };
        let plan = Plan::new(source, placed, clip, bitmap, fit);
        let (pw, ph) = (placed.2 - placed.0, placed.3 - placed.1);
        let mut seen: Option<(i64, i64, i64, i64)> = None;
        for y in 0..bitmap.1 as i32 {
            for x in 0..bitmap.0 as i32 {
                let in_rect = x >= placed.0 && x < placed.2 && y >= placed.1 && y < placed.3;
                let in_clip = x >= clip.0 && x < clip.2 && y >= clip.1 && y < clip.3;
                if !in_rect || !in_clip {
                    continue;
                }
                let (i, j) = ((x - placed.0) as u32, (y - placed.1) as u32);
                // Where the pixel reads from, the plain way.
                let from = if fit == Fit::Stretch {
                    Some((
                        (2 * i + 1) * source.0 / (2 * pw as u32),
                        (2 * j + 1) * source.1 / (2 * ph as u32),
                    ))
                } else {
                    (i < source.0 && j < source.1).then_some((i, j))
                };
                let Some(from) = from else {
                    continue;
                };
                let plan = plan.expect("a pixel is written, so there is a plan");
                let got = (plan.source_col(x as i64), plan.source_row(y as i64));
                assert_eq!(got, (from.0 as usize, from.1 as usize), "round {round}");
                let (x, y) = (x as i64, y as i64);
                seen = Some(match seen {
                    None => (x, y, x + 1, y + 1),
                    Some(s) => (s.0.min(x), s.1.min(y), s.2.max(x + 1), s.3.max(y + 1)),
                });
            }
        }
        // The written pixels are a rectangle, so their box is the plan's.
        assert_eq!(
            plan.map(|p| p.seen),
            seen,
            "round {round}: {placed:?} {clip:?}"
        );
    }
}

#[test]
fn a_huge_rectangle_under_an_offset_is_placed_without_overflowing() {
    let bytes = source(8, 8, 32, |_, _| 255);
    // Edges that saturate the 32-bit range, under offsets that would carry them past it.
    let far = Rect::new(2.0, 3.0, 3.0e9, 3.0e9);
    let huge = Rect::new(-1.0e30, -1.0e30, 2.0e30, 2.0e30);
    let max = Rect::new(-f32::MAX, -f32::MAX, f32::MAX, f32::MAX);
    for origin in [
        (4, 5),
        (-4, -5),
        (i32::MAX - 3, i32::MIN + 3),
        (i32::MIN, i32::MAX),
    ] {
        for rect in [far, huge, max] {
            for fit in [Fit::Clip, Fit::Stretch] {
                for format in [Format::Opaque, Format::Premultiplied] {
                    let live = LivePicture::new(format).fit(fit).radius(4.0);
                    let bmp = page(16, 16, 1.5, |p| {
                        p.restore_offset(origin);
                        live.draw(p, Frame::new(&bytes, 8, 8), rect);
                    });
                    assert_eq!(bmp.pixels.len(), 16 * 16 * 4);
                }
            }
        }
    }
    // A far edge past the range under a small offset still puts the frame where it belongs.
    let bmp = page(16, 16, 1.0, |p| {
        p.restore_offset((4, 5));
        assert!(LivePicture::default().draw(p, Frame::new(&bytes, 8, 8), far));
    });
    check(&bmp, (6, 8, 14, 16), |x, y| source_at(&bytes, 32, x, y));
}

#[test]
fn the_placement_is_the_painters_dev_rect_for_ordinary_rectangles_and_offsets() {
    let mut rng = Lcg(41);
    for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        page(4, 4, scale, |p| {
            for _ in 0..2000 {
                p.restore_offset((rng.range(-5000, 5000), rng.range(-5000, 5000)));
                let r = Rect::new(
                    rng.range(-3000, 3000) as f32 + rng.range(0, 8) as f32 / 8.0,
                    rng.range(-3000, 3000) as f32 + rng.range(0, 8) as f32 / 8.0,
                    rng.range(0, 3000) as f32 + rng.range(0, 8) as f32 / 8.0,
                    rng.range(0, 3000) as f32 + rng.range(0, 8) as f32 / 8.0,
                );
                assert_eq!(place(p, r), p.dev_rect(r), "{r:?} at {scale}");
            }
        });
    }
}

#[test]
fn a_clip_holding_only_cut_away_corner_pixels_writes_nothing_and_says_so() {
    let bytes = source(20, 20, 80, |_, _| 255);
    let dst = Rect::new(0.0, 0.0, 20.0, 20.0);
    for format in [Format::Opaque, Format::Premultiplied] {
        for fit in [Fit::Clip, Fit::Stretch] {
            let live = LivePicture::new(format).fit(fit).radius(10.0);
            let bmp = page(24, 24, 1.0, |p| {
                // The top-left pixel of the rectangle, wholly outside the rounded corner.
                p.clip(Rect::new(0.0, 0.0, 1.0, 1.0));
                assert!(!live.draw(p, Frame::new(&bytes, 20, 20), dst));
            });
            check(&bmp, (0, 0, 0, 0), |_, _| PAGE);
            // One pixel further in along the diagonal is partly covered and is written.
            let bmp = page(24, 24, 1.0, |p| {
                p.clip(Rect::new(3.0, 3.0, 1.0, 1.0));
                assert!(live.draw(p, Frame::new(&bytes, 20, 20), dst));
            });
            assert_ne!(at(&bmp, 3, 3), PAGE);
        }
    }
}

#[test]
fn a_clip_through_a_rounded_corner_draws_the_unclipped_pixels_inside_it_and_nothing_outside() {
    for scale in [1.0_f32, 1.5] {
        let dst = Rect::new(3.0, 2.0, 30.0, 20.0);
        let (w, h) = device_size(dst, scale).unwrap();
        let bytes = source(w, h, w as usize * 4, |x, _| (x * 9 % 256) as u8);
        for format in [Format::Opaque, Format::Premultiplied] {
            let live = LivePicture::new(format).radius(8.0);
            let whole = page(60, 40, scale, |p| {
                assert!(live.draw(p, Frame::new(&bytes, w, h), dst));
            });
            // A clip across the top-left corner's curve: part of it cut away, part covered.
            let mut clip = (0, 0, 0, 0);
            let cut = page(60, 40, scale, |p| {
                p.clip(Rect::new(4.0, 3.0, 6.0, 5.0));
                clip = p.clip_dev();
                assert!(live.draw(p, Frame::new(&bytes, w, h), dst));
            });
            let mut written = 0;
            for y in 0..40 {
                for x in 0..60 {
                    let inside = x >= clip.0 && x < clip.2 && y >= clip.1 && y < clip.3;
                    let want = if inside { at(&whole, x, y) } else { PAGE };
                    assert_eq!(at(&cut, x, y), want, "{x},{y} at {scale}");
                    written += usize::from(inside && want != PAGE);
                }
            }
            assert!(
                written > 0 && at(&cut, clip.0, clip.1) == PAGE,
                "at {scale}"
            );
        }
    }
}

/// What one bitmap pixel `d` becomes under the source pixel `s` at the corner coverage
/// `cover`, worked in floating point: the second way of computing every path of the copy.
fn reference(d: [u8; 4], s: [u8; 4], cover: f32, format: Format) -> [u8; 4] {
    if cover <= 0.0 {
        return d;
    }
    let alpha = match format {
        Format::Opaque => 1.0,
        Format::Premultiplied => s[3] as f32 / 255.0,
    };
    let keep = 1.0 - alpha * cover;
    let mix = |ch: usize| ((s[ch] as f32 * cover + d[ch] as f32 * keep) + 0.5).min(255.0) as u8;
    let fourth = match format {
        Format::Opaque if cover >= 1.0 => 255,
        _ => d[3],
    };
    [mix(0), mix(1), mix(2), fourth]
}

#[test]
fn every_path_matches_a_pixel_by_pixel_reference_on_a_bitmap_whose_fourth_byte_is_not_255() {
    // The page's fourth byte is 77, so a pixel that keeps it and one that writes 255 differ.
    const UNDER: [u8; 4] = [40, 90, 200, 77];
    for scale in [1.0_f32, 1.5] {
        let dst = Rect::new(3.0, 2.0, 30.0, 20.0);
        let (w, h) = device_size(dst, scale).unwrap();
        for (fw, fh) in [(w, h), (w * 2 / 3, h + 5)] {
            let bytes = source(fw, fh, fw as usize * 4, |x, y| {
                [255, 0, 128, 3][((x + y) % 4) as usize]
            });
            // Premultiplied colours at most their alpha, as the format says.
            let pre: Vec<u8> = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|s| {
                    let a = u32::from(s[3]);
                    let c = |v: u8| ((u32::from(v) * a + 127) / 255) as u8;
                    [c(s[0]), c(s[1]), c(s[2]), s[3]]
                })
                .collect();
            for format in [Format::Opaque, Format::Premultiplied] {
                let bytes = if format == Format::Opaque {
                    &bytes
                } else {
                    &pre
                };
                for fit in [Fit::Clip, Fit::Stretch] {
                    for radius in [0.0_f32, 7.0] {
                        let live = LivePicture::new(format).fit(fit).radius(radius);
                        let mut bmp = Bitmap::new(60, 40);
                        for px in bmp.pixels.as_chunks_mut::<4>().0 {
                            *px = UNDER;
                        }
                        let mut gfx = Gfx::new();
                        let placed;
                        {
                            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                            placed = p.dev_rect(dst);
                            assert!(live.draw(&mut p, Frame::new(bytes, fw, fh), dst));
                        }
                        let (pw, ph) = (placed.2 - placed.0, placed.3 - placed.1);
                        let stretched = fit == Fit::Stretch && (fw, fh) != (w, h);
                        let rad = (radius * scale)
                            .min(pw as f32 / 2.0)
                            .min(ph as f32 / 2.0)
                            .max(0.0);
                        let (mut kept, mut set) = (0, 0);
                        for y in 0..40 {
                            for x in 0..60 {
                                let (i, j) = ((x - placed.0) as i64, (y - placed.1) as i64);
                                let (sx, sy) = if stretched {
                                    (
                                        Plan::nearest(i, pw as i64, fw as i64),
                                        Plan::nearest(j, ph as i64, fh as i64),
                                    )
                                } else {
                                    (i as usize, j as usize)
                                };
                                let inside = i >= 0
                                    && j >= 0
                                    && i < pw as i64
                                    && j < ph as i64
                                    && sx < fw as usize
                                    && sy < fh as usize;
                                let got = at(&bmp, x, y);
                                if !inside {
                                    assert_eq!(got, UNDER, "outside at {x},{y}");
                                    continue;
                                }
                                let s = source_at(bytes, fw as usize * 4, sx, sy);
                                let cover = corner_cover(x, y, placed, rad);
                                let want = reference(UNDER, s, cover, format);
                                let what = format!(
                                    "{format:?} {fit:?} r{radius} {fw}x{fh} at {scale}, {x},{y}"
                                );
                                for ch in 0..3 {
                                    assert!(
                                        got[ch].abs_diff(want[ch]) <= 1,
                                        "{what}: {got:?} {want:?}"
                                    );
                                }
                                assert_eq!(got[3], want[3], "fourth byte, {what}");
                                if got[3] == 255 {
                                    set += 1;
                                } else {
                                    kept += 1;
                                }
                            }
                        }
                        // Opaque writes 255 except at partly covered corner pixels, which keep
                        // the page's byte; premultiplied always keeps it.
                        match format {
                            Format::Opaque => assert!(set > 0, "{format:?} {fit:?} r{radius}"),
                            Format::Premultiplied => assert_eq!(set, 0),
                        }
                        if radius > 0.0 || format == Format::Premultiplied {
                            assert!(kept > 0, "{format:?} {fit:?} r{radius} at {scale}");
                        }
                    }
                }
            }
        }
    }
}

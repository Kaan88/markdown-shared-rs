//! The pixel route by numbers and by pixels: the blend against floating point, the books of the
//! contents (handles, changes, wakes, stale handles), and what a present lays against the
//! same drawing made straight over the content.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use mdshared_text::Bitmap;

use super::super::paint_slot;
use super::{LayerPixels, Soft, over};
use crate::gfx::{Face, Gfx, Painter, Rect, Rgb};
use crate::theme::{DARK, LIGHT, Palette};

/// A small generator with a fixed seed, for the sweeps.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
}

fn counting() -> (Arc<AtomicUsize>, super::Waker) {
    let n = Arc::new(AtomicUsize::new(0));
    let m = n.clone();
    (
        n,
        Arc::new(move || {
            m.fetch_add(1, Ordering::SeqCst);
        }),
    )
}

/// A frame of `w` x `h` opaque pixels of one colour, as bytes B, G, R, A.
fn flat(w: u32, h: u32, c: Rgb) -> Vec<u8> {
    [c[2], c[1], c[0], 255].repeat((w * h) as usize)
}

fn rgb(px: u32) -> Rgb {
    [(px >> 16) as u8, (px >> 8) as u8, px as u8]
}

#[test]
fn over_is_straight_premultiplied_compositing_to_within_half_a_level() {
    let mut r = Lcg(7);
    for _ in 0..20000 {
        let a = r.next() % 256;
        // A premultiplied pixel: no channel above the alpha.
        let ch = |r: &mut Lcg| if a == 0 { 0 } else { r.next() % (a + 1) };
        let top = (a << 24) | (ch(&mut r) << 16) | (ch(&mut r) << 8) | ch(&mut r);
        let under = r.next() & 0x00ff_ffff;
        let got = over(top, under);
        assert_eq!(got >> 24, 255, "the result is opaque");
        for s in [0, 8, 16] {
            let want = f64::from((top >> s) & 0xff)
                + (1.0 - f64::from(a) / 255.0) * f64::from((under >> s) & 0xff);
            let got = f64::from((got >> s) & 0xff);
            assert!(
                (got - want.min(255.0)).abs() <= 0.5 + 1e-9,
                "top {top:08x} under {under:06x} channel {s}: {got} against {want}"
            );
        }
    }
}

#[test]
fn over_keeps_an_opaque_top_shows_the_under_through_nothing_and_holds_bad_premultiplied_input() {
    assert_eq!(over(0xff12_3456, 0x00ab_cdef), 0xff12_3456);
    assert_eq!(over(0, 0x00ab_cdef), 0xffab_cdef);
    // Colour above its alpha (not premultiplied): held to 255, no wrap.
    assert_eq!(over(0x10ff_ffff, 0x00ff_ffff), 0xffff_ffff);
}

#[test]
fn a_frame_written_is_kept_and_its_handle_names_nothing_once_the_layer_is_gone() {
    let (_, wake) = counting();
    let mut soft = Soft::new(wake);
    let a = soft.create().unwrap();
    let b = soft.create().unwrap();
    let (pa, pb) = (soft.pixels(a).unwrap(), soft.pixels(b).unwrap());
    assert_ne!(pa, pb);
    assert_eq!(pa.size(), None, "nothing written yet");
    assert!(pa.write(3, 2, 12, &flat(3, 2, [1, 2, 3]), None));
    assert_eq!(pa.size(), Some((3, 2)));
    assert_eq!(soft.remove(a), Some(false));
    assert!(!pa.write(3, 2, 12, &flat(3, 2, [1, 2, 3]), None));
    assert_eq!(pa.size(), None);
    assert!(!pa.clear());
    assert!(pb.write(1, 1, 4, &flat(1, 1, [9, 9, 9]), None));
    // A rebuild lets go of every content: the old handles name nothing, new ones are given.
    soft.rebuild();
    assert!(!pb.write(1, 1, 4, &flat(1, 1, [9, 9, 9]), None));
    let nb = soft.pixels(b).unwrap();
    assert_ne!(nb, pb);
    assert_eq!(
        nb.size(),
        None,
        "a new content shows the ground until written"
    );
    drop(soft);
    assert!(
        !nb.write(1, 1, 4, &flat(1, 1, [9, 9, 9]), None),
        "the window is gone"
    );
}

#[test]
fn nonsense_frames_are_refused_and_change_nothing() {
    let (_, wake) = counting();
    let mut soft = Soft::new(wake);
    let id = soft.create().unwrap();
    let p = soft.pixels(id).unwrap();
    assert!(p.write(2, 2, 8, &flat(2, 2, [5, 5, 5]), None));
    // A stride shorter than a row, bytes shorter than the frame, a side past the limit.
    assert!(!p.write(2, 2, 7, &flat(2, 2, [6, 6, 6]), None));
    assert!(!p.write(2, 2, 8, &flat(2, 1, [6, 6, 6]), None));
    assert!(!p.write(16385, 1, 16385 * 4, &[0; 16385 * 4], None));
    assert!(!p.write(u32::MAX, 1, usize::MAX, &[], None));
    assert_eq!(p.size(), Some((2, 2)));
    // A changed rectangle wholly outside the frame reads nothing and is still an answer.
    assert!(p.write(2, 2, 8, &flat(2, 2, [6, 6, 6]), Some((5, 5, 3, 3))));
    assert!(p.write(2, 2, 8, &flat(2, 2, [6, 6, 6]), Some((0, 0, 0, 0))));
    assert!(p.write(
        2,
        2,
        8,
        &flat(2, 2, [6, 6, 6]),
        Some((1, 1, u32::MAX, u32::MAX))
    ));
    // No area: the content goes and the ground shows.
    assert!(p.write(0, 7, 0, &[], None));
    assert_eq!(p.size(), None);
}

#[test]
fn only_the_changed_part_is_read_and_a_new_size_is_read_whole() {
    let (_, wake) = counting();
    let mut soft = Soft::new(wake);
    let id = soft.create().unwrap();
    let p = soft.pixels(id).unwrap();
    soft.place(id, (0, 0, 4, 4), [0, 0, 0]).unwrap();
    assert!(p.write(4, 4, 16, &flat(4, 4, [10, 10, 10]), None));
    // A second frame of another colour that says only its top-left pixel changed.
    assert!(p.write(4, 4, 16, &flat(4, 4, [200, 0, 0]), Some((0, 0, 1, 1))));
    let laid = |soft: &Soft| {
        let mut bmp = Bitmap::new(4, 4);
        bmp.pixels.fill(0); // all open ground
        let mut out = vec![0u32; 16];
        soft.lay(&bmp, &mut out, 4, 0, (0, 0, 4, 4));
        out
    };
    let out = laid(&soft);
    assert_eq!(rgb(out[0]), [200, 0, 0]);
    assert_eq!(
        rgb(out[5]),
        [10, 10, 10],
        "outside the change the old frame stays"
    );
    // Another size is taken whole, whatever is said changed.
    assert!(p.write(2, 2, 8, &flat(2, 2, [0, 90, 0]), Some((0, 0, 1, 1))));
    let out = laid(&soft);
    assert_eq!(rgb(out[5]), [0, 90, 0]);
    assert_eq!(rgb(out[15]), [0, 0, 0], "beyond the frame the ground shows");
}

#[test]
fn many_frames_wake_the_host_once_until_it_takes_the_change() {
    let (n, wake) = counting();
    let mut soft = Soft::new(wake);
    let id = soft.create().unwrap();
    let p = soft.pixels(id).unwrap();
    soft.place(id, (10, 20, 110, 70), [0, 0, 0]).unwrap();
    for _ in 0..5 {
        assert!(p.write(4, 4, 16, &flat(4, 4, [1, 1, 1]), Some((1, 1, 2, 2))));
    }
    assert_eq!(n.load(Ordering::SeqCst), 1);
    // The change lies at the slot's top-left corner, in device px of the window.
    assert_eq!(soft.take_changes((200, 200)), vec![(10, 20, 14, 24)]);
    assert_eq!(soft.take_changes((200, 200)), vec![], "taken");
    assert!(p.write(4, 4, 16, &flat(4, 4, [1, 1, 1]), Some((1, 1, 1, 1))));
    assert_eq!(
        n.load(Ordering::SeqCst),
        2,
        "a wake again after the host took the change"
    );
    assert_eq!(soft.take_changes((200, 200)), vec![(11, 21, 12, 22)]);
}

#[test]
fn a_change_is_cut_to_the_slot_and_the_window_and_dropped_for_a_hidden_layer() {
    let (_, wake) = counting();
    let mut soft = Soft::new(wake);
    let id = soft.create().unwrap();
    let p = soft.pixels(id).unwrap();
    // A slot that reaches past the window's right edge, and a frame larger than the slot.
    soft.place(id, (-5, 50, 95, 80), [0, 0, 0]).unwrap();
    assert!(p.write(300, 300, 1200, &flat(300, 300, [1, 1, 1]), None));
    assert_eq!(soft.take_changes((60, 100)), vec![(0, 50, 60, 80)]);
    soft.hide(id).unwrap();
    assert!(p.write(300, 300, 1200, &flat(300, 300, [1, 1, 1]), None));
    assert_eq!(soft.take_changes((60, 100)), vec![]);
    // A clear changes what the last frame covered.
    soft.place(id, (0, 0, 10, 10), [0, 0, 0]).unwrap();
    assert!(p.write(4, 4, 16, &flat(4, 4, [1, 1, 1]), None));
    let _ = soft.take_changes((60, 100));
    assert!(p.clear());
    assert_eq!(soft.take_changes((60, 100)), vec![(0, 0, 4, 4)]);
}

#[test]
fn lay_touches_only_slot_pixels_keeps_opaque_ones_puts_later_layers_above_and_minds_the_margin() {
    let (_, wake) = counting();
    let mut soft = Soft::new(wake);
    let a = soft.create().unwrap();
    let b = soft.create().unwrap();
    soft.place(a, (0, 0, 4, 4), [0, 0, 0]).unwrap();
    soft.place(b, (2, 2, 6, 6), [0, 0, 0]).unwrap();
    assert!(
        soft.pixels(a)
            .unwrap()
            .write(4, 4, 16, &flat(4, 4, [100, 0, 0]), None)
    );
    assert!(
        soft.pixels(b)
            .unwrap()
            .write(4, 4, 16, &flat(4, 4, [0, 0, 100]), None)
    );
    let mut bmp = Bitmap::new(8, 8);
    bmp.pixels.fill(0);
    // One opaque toolkit pixel inside slot a.
    bmp.pixels[(8 + 1) * 4..(8 + 1) * 4 + 4].copy_from_slice(&[1, 2, 3, 255]);
    // A buffer with a margin of 2 on every side, rows of 12.
    let (m, stride) = (2usize, 12usize);
    let mut out = vec![0x0012_3456u32; stride * stride];
    let laid = soft.lay(&bmp, &mut out, stride, m, (0, 0, 8, 8));
    assert_eq!(
        laid,
        15 + 16,
        "every open pixel of each slot: the overlap twice"
    );
    let at = |x: usize, y: usize| out[(y + m) * stride + x + m];
    assert_eq!(
        at(1, 1),
        0xff03_0201,
        "the opaque toolkit pixel as the frame has it"
    );
    assert_eq!(rgb(at(0, 0)), [100, 0, 0]);
    assert_eq!(rgb(at(3, 3)), [0, 0, 100], "the later layer above");
    assert_eq!(rgb(at(5, 5)), [0, 0, 100]);
    assert_eq!(
        at(7, 7),
        0x0012_3456,
        "outside every slot nothing is written"
    );
    assert_eq!(out[0], 0x0012_3456, "the margin is not written");
    // A buffer too short for the rectangle: what lies past it is skipped, nothing panics.
    let mut short = vec![0u32; 20];
    soft.lay(&bmp, &mut short, 4, 0, (0, 0, 8, 8));
}

#[test]
fn a_frame_pixel_with_alpha_below_255_shows_the_ground_through_translucent_content() {
    let (_, wake) = counting();
    let mut soft = Soft::new(wake);
    let id = soft.create().unwrap();
    soft.place(id, (0, 0, 1, 1), [0, 0, 200]).unwrap();
    // Content at half alpha, premultiplied red.
    assert!(
        soft.pixels(id)
            .unwrap()
            .write(1, 1, 4, &[0, 0, 128, 128], None)
    );
    let mut bmp = Bitmap::new(1, 1);
    bmp.pixels.fill(0);
    let mut out = vec![0u32; 1];
    soft.lay(&bmp, &mut out, 1, 0, (0, 0, 1, 1));
    assert_eq!(rgb(out[0]), [128, 0, 100]);
}

/// The slot's content at a device pixel: a gradient far from any ground.
fn content(x: usize, y: usize, w: usize, h: usize) -> Rgb {
    let (fx, fy) = (x as f32 / w.max(1) as f32, y as f32 / h.max(1) as f32);
    [
        (30.0 + 210.0 * fx) as u8,
        (230.0 - 180.0 * fy) as u8,
        (60.0 + 150.0 * fx * fy) as u8,
    ]
}

fn overlay(p: &mut Painter, pal: &Palette) {
    p.shadow(Rect::new(30.0, 30.0, 90.0, 50.0), 8.0, pal.dark);
    p.fill_a(Rect::new(20.0, 100.0, 120.0, 40.0), [128, 128, 128], 0.6);
    p.rbox_a(Rect::new(150.0, 40.0, 90.0, 50.0), 14.0, pal.accent, 0.8);
    p.rbox(Rect::new(150.0, 110.0, 60.0, 40.0), 9.0, pal.accent);
    p.text(
        Face::Ui,
        13.0,
        30.0,
        170.0,
        "Text on the open ground",
        pal.text,
        200.0,
    );
}

#[test]
fn what_a_present_lays_is_the_overlay_drawn_straight_over_the_content() {
    let mut gfx = Gfx::new();
    for scale in [1.0f32, 1.5] {
        for (pal, ground) in [(&DARK, [0x14, 0x1a, 0x24]), (&LIGHT, [0xff, 0xff, 0xff])] {
            let (w, h) = ((260.0 * scale) as u32, (200.0 * scale) as u32);
            let slot = Rect::new(10.0, 10.0, 240.0, 180.0);
            // The reference: the content in the bitmap at alpha 0, the overlay drawn over it by
            // a layered painter.
            let mut reference = Bitmap::new(w, h);
            reference.clear(pal.pane);
            let d = Painter::new(&mut reference, &mut gfx, scale).dev_rect(slot);
            let d = (d.0 as usize, d.1 as usize, d.2 as usize, d.3 as usize);
            let (sw, sh) = (d.2 - d.0, d.3 - d.1);
            for y in 0..sh {
                for x in 0..sw {
                    let c = content(x, y, sw, sh);
                    let o = ((d.1 + y) * w as usize + d.0 + x) * 4;
                    reference.pixels[o..o + 4].copy_from_slice(&[c[2], c[1], c[0], 0]);
                }
            }
            {
                let mut p = Painter::new(&mut reference, &mut gfx, scale);
                p.set_layered();
                overlay(&mut p, pal);
            }
            // The pixel route: the slot placed over its ground, the overlay, then the present
            // lays the content under the frame.
            let mut frame = Bitmap::new(w, h);
            frame.clear(pal.pane);
            let placed = {
                let mut p = Painter::new(&mut frame, &mut gfx, scale);
                let all = (0, 0, w as i32, h as i32);
                let placed = paint_slot(&mut p, all, slot, ground).expect("a slot with area");
                overlay(&mut p, pal);
                placed
            };
            let (_, wake) = counting();
            let mut soft = Soft::new(wake);
            let id = soft.create().unwrap();
            soft.place(id, placed, ground).unwrap();
            let mut bytes = Vec::with_capacity(sw * sh * 4);
            for y in 0..sh {
                for x in 0..sw {
                    let c = content(x, y, sw, sh);
                    bytes.extend_from_slice(&[c[2], c[1], c[0], 255]);
                }
            }
            let px = soft.pixels(id).unwrap();
            assert!(px.write(sw as u32, sh as u32, sw * 4, &bytes, None));
            let mut out = vec![0u32; (w * h) as usize];
            super::super::super::frame::copy_rect(
                &frame.pixels,
                &mut out,
                w as usize,
                (0, 0, w as usize, h as usize),
            );
            soft.lay(&frame, &mut out, w as usize, 0, (0, 0, w, h));
            let mut worst = 0u8;
            for (i, px) in out.iter().enumerate() {
                let r = &reference.pixels[i * 4..i * 4 + 3];
                let got = rgb(*px);
                for c in 0..3 {
                    worst = worst.max(got[c].abs_diff(r[2 - c]));
                }
            }
            // The ground is taken out with an alpha of 8 bits and the rest laid over the
            // content: each rounds, and no more than that may be lost (as on Windows).
            assert!(
                worst <= 2,
                "dark {} scale {scale}: off by {worst}",
                pal.dark
            );
        }
    }
}

#[test]
fn layer_at_finds_the_top_most_shown_slot() {
    let (_, wake) = counting();
    let mut soft = Soft::new(wake);
    let a = soft.create().unwrap();
    let b = soft.create().unwrap();
    soft.place(a, (0, 0, 10, 10), [0, 0, 0]).unwrap();
    soft.place(b, (5, 5, 20, 20), [0, 0, 0]).unwrap();
    assert_eq!(soft.at(2, 2), Some((a, (0, 0, 10, 10))));
    assert_eq!(soft.at(7, 7), Some((b, (5, 5, 20, 20))));
    assert_eq!(soft.at(20, 20), None, "the far edges are not in the slot");
    assert_eq!(soft.at(-1, 3), None);
    soft.hide(b).unwrap();
    assert_eq!(soft.at(7, 7), Some((a, (0, 0, 10, 10))));
    assert_eq!(soft.at(i64::MAX, i64::MIN), None);
}

#[test]
fn a_moved_slot_the_frame_did_not_draw_whole_is_drawn_again_and_the_frame_s_figures_are_kept() {
    let (_, wake) = counting();
    let mut soft = Soft::new(wake);
    let id = soft.create().unwrap();
    soft.place(id, (0, 0, 10, 10), [0, 0, 0]).unwrap();
    assert!(
        soft.after_frame(1, (100, 100), &[(0, 0, 100, 100)])
            .is_empty()
    );
    let f = soft.last().unwrap();
    assert_eq!((f.frame, f.uploaded, f.committed), (1, 0, false));
    // Moved in a frame that drew only a corner of the new place.
    soft.place(id, (50, 50, 60, 60), [0, 0, 0]).unwrap();
    let bmp = {
        let mut b = Bitmap::new(100, 100);
        b.pixels.fill(0);
        b
    };
    let mut out = vec![0u32; 100 * 100];
    assert_eq!(soft.lay(&bmp, &mut out, 100, 0, (50, 50, 52, 52)), 4);
    let redraw = soft.after_frame(2, (100, 100), &[(50, 50, 52, 52)]);
    assert!(!redraw.is_empty(), "the slot is drawn again");
    assert_eq!(
        soft.last().unwrap().uploaded,
        4,
        "the pixels the present laid"
    );
    soft.forget_laid();
    let _ = soft.after_frame(3, (100, 100), &[(0, 0, 100, 100)]);
    assert_eq!(soft.last().unwrap().uploaded, 0);
}

#[test]
fn a_handle_is_good_on_another_thread() {
    let (n, wake) = counting();
    let mut soft = Soft::new(wake);
    let id = soft.create().unwrap();
    soft.place(id, (0, 0, 2, 2), [0, 0, 0]).unwrap();
    let p: LayerPixels = soft.pixels(id).unwrap();
    std::thread::spawn(move || assert!(p.write(2, 2, 8, &flat(2, 2, [7, 7, 7]), None)))
        .join()
        .unwrap();
    assert_eq!(n.load(Ordering::SeqCst), 1);
    assert_eq!(soft.take_changes((2, 2)), vec![(0, 0, 2, 2)]);
}

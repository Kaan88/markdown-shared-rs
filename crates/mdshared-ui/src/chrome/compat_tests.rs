//! Non-circular compatibility tests comparing the current `chrome` API (existing wrappers and
//! `*_with` functions at `Metrics::DEFAULT` / `TabStyle::DEFAULT`) against an unmodified copy of
//! the `0588e518` implementation.

use super::*;
use crate::anim::{Clock, ManualClock, Policy};
use crate::gfx::Gfx;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

/// Exact copy of the `0588e518:crates/mdshared-ui/src/chrome.rs` functions, used strictly as a
/// test oracle so default-equivalence is proved independently of the new delegation paths.
#[allow(clippy::too_many_arguments)]
mod old_0588e518 {
    use super::{
        Animator, AsId, Face, Id, Painter, Palette, Rect, Rgb, TAB_FLOOR, TAB_MAX, TAB_MIN, TABS_X,
        TITLE_H, TabDrawn, TabState, WIN_BTN_W, WinButton, document, glyph, mix,
    };

    pub fn button_fill(
        pal: &Palette,
        hovered: bool,
        pressed: bool,
        on: bool,
        open: bool,
    ) -> Option<Rgb> {
        if open || (pressed && hovered) {
            Some(pal.press)
        } else if hovered {
            Some(if on {
                mix(pal.on, pal.text, 0.06)
            } else {
                pal.hover
            })
        } else if on {
            Some(pal.on)
        } else {
            None
        }
    }

    pub fn win_button_rect(right: f32, n: usize) -> Rect {
        Rect::new(
            right - (n as f32 + 1.0) * WIN_BTN_W,
            0.0,
            WIN_BTN_W,
            TITLE_H,
        )
    }

    pub fn draw_win_button(
        p: &mut Painter,
        pal: &Palette,
        kind: WinButton,
        b: Rect,
        maximized: bool,
        hovered: bool,
        pressed: bool,
    ) {
        let g = match kind {
            WinButton::Close => glyph::WIN_CLOSE,
            WinButton::Max if maximized => glyph::WIN_RESTORE,
            WinButton::Max => glyph::WIN_MAX,
            WinButton::Min => glyph::WIN_MIN,
        };
        let pressed = pressed && hovered;
        let mut color = pal.text;
        if kind == WinButton::Close && hovered {
            p.fill(
                b,
                if pressed {
                    mix(pal.danger, [0, 0, 0], 0.15)
                } else {
                    pal.danger
                },
            );
            color = [255, 255, 255];
        } else if hovered {
            p.fill(b, if pressed { pal.press } else { pal.hover });
        }
        p.icon(g, 10.0, b.cx(), b.cy(), color);
    }

    pub fn tab_natural_width(p: &mut Painter, label: &str) -> f32 {
        p.measure(Face::Semibold, 12.5, label) + 74.0
    }

    pub fn tab_widths(natural: &[f32], avail: f32) -> Vec<f32> {
        let wants: Vec<f32> = natural
            .iter()
            .map(|w| w.clamp(TAB_MIN, TAB_MAX).round())
            .collect();
        let sum: f32 = wants.iter().sum();
        if sum <= avail || wants.is_empty() {
            return wants;
        }
        let fits = |cap: f32| wants.iter().map(|w| w.min(cap)).sum::<f32>() <= avail;
        let (mut lo, mut hi) = (TAB_FLOOR, TAB_MAX);
        if !fits(lo) {
            return vec![TAB_FLOOR; wants.len()];
        }
        for _ in 0..40 {
            let mid = (lo + hi) / 2.0;
            if fits(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let cap = lo.floor();
        wants.iter().map(|w| w.min(cap)).collect()
    }

    pub fn draw_tab(
        p: &mut Painter,
        pal: &Palette,
        x: f32,
        w: f32,
        row_w: f32,
        label: &str,
        s: &TabState,
    ) -> TabDrawn {
        let tab = Rect::new(x, 6.0, w, TITLE_H - 6.0);
        if s.active {
            let old = p.clip(Rect::new(0.0, 0.0, row_w, TITLE_H));
            p.rbox(Rect::new(x, 6.0, w, TITLE_H), 8.0, pal.bar);
            for (cx, sq) in [(x - 8.0, x - 8.0), (x + w + 8.0, x + w)] {
                let corner = Rect::new(sq, TITLE_H - 8.0, 8.0, 8.0);
                let o2 = p.clip(corner);
                p.fill(corner, pal.bar);
                p.rbox(
                    Rect::new(cx - 8.0, TITLE_H - 16.0, 16.0, 16.0),
                    8.0,
                    pal.title,
                );
                p.restore(o2);
            }
            p.restore(old);
        } else if s.hovered || s.dragging {
            p.rbox(Rect::new(x + 2.0, 9.0, w - 4.0, 28.0), 6.0, pal.hover);
        } else if s.next_quiet {
            let px = p.px();
            p.fill(Rect::new(x + w - px, 15.0, px, 16.0), pal.line);
        }
        let cy = 23.0;
        let show_close = (s.active || s.hovered || s.pinned) && w >= 64.0;
        let tiny = w < 64.0;
        let icon_x = if tiny { x + w / 2.0 } else { x + 19.0 };
        let (g, gc) = if s.missing {
            (glyph::WARN, pal.warn)
        } else if s.active {
            (glyph::DOC, pal.accent)
        } else {
            (glyph::DOC, pal.muted)
        };
        p.icon(g, 13.0, icon_x, cy, gc);
        if !tiny {
            let tx = x + 34.0;
            let max = w - 34.0 - if show_close { 30.0 } else { 12.0 };
            let (face, color) = if s.active {
                (Face::Semibold, pal.text)
            } else if s.hovered {
                (Face::Ui, pal.text)
            } else {
                (Face::Ui, pal.muted)
            };
            let color = if s.missing { pal.faint } else { color };
            let drawn = p.text(face, 12.5, tx, cy, label, color, max);
            if s.missing {
                let px = p.px().max(1.0);
                p.fill(Rect::new(tx, cy + 0.5, drawn, px), pal.faint);
            }
        }
        let close = show_close.then(|| {
            let b = Rect::new(x + w - 29.0, cy - 10.0, 20.0, 20.0);
            if let Some(fill) = button_fill(pal, s.close_hovered, s.close_pressed, false, false) {
                p.rbox(b, 4.0, fill);
            }
            let (g, size) = if s.pinned {
                (glyph::PIN, 12.0)
            } else {
                (glyph::CLOSE, 8.5)
            };
            p.icon(
                g,
                size,
                b.cx(),
                b.cy(),
                if s.close_hovered { pal.text } else { pal.muted },
            );
            b
        });
        TabDrawn { tab, close }
    }

    pub fn draw_new_tab_button(
        p: &mut Painter,
        pal: &Palette,
        x: f32,
        avail: f32,
        hovered: bool,
        pressed: bool,
    ) -> Rect {
        let b = Rect::new((x + 4.0).min(TABS_X + avail + 4.0), 8.0, 30.0, 30.0);
        if let Some(fill) = button_fill(pal, hovered, pressed, false, false) {
            p.rbox(b, 6.0, fill);
        }
        p.icon(glyph::PLUS, 12.0, b.cx(), b.cy() - 0.5, pal.text);
        b
    }

    pub fn button_fill_animated(
        anim: &mut Animator,
        id: impl AsId,
        pal: &Palette,
        hovered: bool,
        pressed: bool,
        on: bool,
        open: bool,
    ) -> Option<(Rgb, f32)> {
        let t = anim.toggle(Id::new(id).with("hover"), hovered, document::HOVER);
        if open || (pressed && hovered) || t >= 1.0 || t <= 0.0 {
            let lit = if open || (pressed && hovered) {
                hovered
            } else {
                t > 0.0
            };
            return button_fill(pal, lit, pressed && hovered, on, open).map(|c| (c, 1.0));
        }
        let lit = button_fill(pal, true, false, on, false).unwrap_or(pal.hover);
        match button_fill(pal, false, false, on, false) {
            Some(rest) => Some((mix(rest, lit, t), 1.0)),
            None => Some((lit, t)),
        }
    }

    pub fn draw_win_button_animated(
        p: &mut Painter,
        pal: &Palette,
        anim: &mut Animator,
        id: impl AsId,
        kind: WinButton,
        b: Rect,
        maximized: bool,
        hovered: bool,
        pressed: bool,
    ) {
        let t = anim.toggle(Id::new(id).with("hover"), hovered, document::HOVER);
        if (pressed && hovered) || t >= 1.0 || t <= 0.0 {
            let lit = (pressed && hovered) || t > 0.0;
            return draw_win_button(p, pal, kind, b, maximized, lit, pressed);
        }
        let g = match kind {
            WinButton::Close => glyph::WIN_CLOSE,
            WinButton::Max if maximized => glyph::WIN_RESTORE,
            WinButton::Max => glyph::WIN_MAX,
            WinButton::Min => glyph::WIN_MIN,
        };
        let color = if kind == WinButton::Close {
            p.fill_a(b, pal.danger, t);
            mix(pal.text, [255, 255, 255], t)
        } else {
            p.fill_a(b, pal.hover, t);
            pal.text
        };
        p.icon(g, 10.0, b.cx(), b.cy(), color);
    }

    pub fn draw_tab_animated(
        p: &mut Painter,
        pal: &Palette,
        anim: &mut Animator,
        id: impl AsId,
        x: f32,
        w: f32,
        row_w: f32,
        label: &str,
        s: &TabState,
    ) -> TabDrawn {
        let quiet = !s.active && !s.dragging;
        let t = anim.toggle(Id::new(id).with("hover"), s.hovered, document::HOVER);
        if !quiet || t >= 1.0 || (t <= 0.0 && !s.hovered) {
            let s = TabState {
                hovered: s.hovered || (quiet && t >= 1.0),
                ..*s
            };
            return draw_tab(p, pal, x, w, row_w, label, &s);
        }
        p.rbox_a(Rect::new(x + 2.0, 9.0, w - 4.0, 28.0), 6.0, pal.hover, t);
        if s.next_quiet {
            let px = p.px();
            p.fill_a(Rect::new(x + w - px, 15.0, px, 16.0), pal.line, 1.0 - t);
        }
        let cy = 23.0;
        let show_close = (s.hovered || s.pinned) && w >= 64.0;
        let tiny = w < 64.0;
        let icon_x = if tiny { x + w / 2.0 } else { x + 19.0 };
        let (g, gc) = if s.missing {
            (glyph::WARN, pal.warn)
        } else {
            (glyph::DOC, pal.muted)
        };
        p.icon(g, 13.0, icon_x, cy, gc);
        if !tiny {
            let tx = x + 34.0;
            let max = w - 34.0 - if show_close { 30.0 } else { 12.0 };
            let color = if s.missing {
                pal.faint
            } else {
                mix(pal.muted, pal.text, t)
            };
            let drawn = p.text(Face::Ui, 12.5, tx, cy, label, color, max);
            if s.missing {
                let px = p.px().max(1.0);
                p.fill(Rect::new(tx, cy + 0.5, drawn, px), pal.faint);
            }
        }
        let close = show_close.then(|| {
            let b = Rect::new(x + w - 29.0, cy - 10.0, 20.0, 20.0);
            if let Some(fill) = button_fill(pal, s.close_hovered, s.close_pressed, false, false) {
                p.rbox(b, 4.0, fill);
            }
            let (g, size) = if s.pinned {
                (glyph::PIN, 12.0)
            } else {
                (glyph::CLOSE, 8.5)
            };
            p.icon(
                g,
                size,
                b.cx(),
                b.cy(),
                if s.close_hovered { pal.text } else { pal.muted },
            );
            b
        });
        TabDrawn {
            tab: Rect::new(x, 6.0, w, TITLE_H - 6.0),
            close,
        }
    }

    pub fn draw_new_tab_button_animated(
        p: &mut Painter,
        pal: &Palette,
        anim: &mut Animator,
        id: impl AsId,
        x: f32,
        avail: f32,
        hovered: bool,
        pressed: bool,
    ) -> Rect {
        let fill = button_fill_animated(anim, id, pal, hovered, pressed, false, false);
        match fill {
            Some((_, a)) if a < 1.0 => {
                let b = Rect::new((x + 4.0).min(TABS_X + avail + 4.0), 8.0, 30.0, 30.0);
                p.rbox_a(b, 6.0, pal.hover, a);
                p.icon(glyph::PLUS, 12.0, b.cx(), b.cy() - 0.5, pal.text);
                b
            }
            _ => draw_new_tab_button(p, pal, x, avail, fill.is_some(), pressed),
        }
    }
}

fn rect_bits_eq(a: Rect, b: Rect) -> bool {
    a.x.to_bits() == b.x.to_bits()
        && a.y.to_bits() == b.y.to_bits()
        && a.w.to_bits() == b.w.to_bits()
        && a.h.to_bits() == b.h.to_bits()
}

fn drawn_bits_eq(a: TabDrawn, b: TabDrawn) -> bool {
    rect_bits_eq(a.tab, b.tab)
        && match (a.close, b.close) {
            (Some(x), Some(y)) => rect_bits_eq(x, y),
            (None, None) => true,
            _ => false,
        }
}

fn vec_f32_bits_eq(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(x, y)| (x.is_nan() && y.is_nan()) || x.to_bits() == y.to_bits())
}

#[test]
fn existing_chrome_geometry_matches_0588e518_including_edge_inputs() {
    let m = Metrics::DEFAULT;

    for right in [
        800.0,
        0.0,
        -20.0,
        12.0,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        for n in 0..4 {
            let old = old_0588e518::win_button_rect(right, n);
            let cur = win_button_rect(right, n);
            let with = win_button_rect_with(&m, right, n);
            assert!(
                rect_bits_eq(old, cur),
                "right={right}, n={n}: {old:?} vs {cur:?}"
            );
            assert!(
                rect_bits_eq(old, with),
                "right={right}, n={n}: {old:?} vs {with:?}"
            );
        }
    }

    // Legacy tab_widths must reproduce 0588e518 exactly on normal AND edge inputs.
    let edge_cases: &[(&[f32], f32)] = &[
        (&[], 100.0),
        (&[100.0, 150.0], 1000.0),
        (&[40.0, 400.0], 1000.0),
        (&[100.0, 220.0, 220.0], 440.0),
        (&[200.0; 8], 500.0),
        (&[200.0; 20], 100.0),
        (&[f32::NAN], 300.0),
        (&[f32::NAN, 120.0], 300.0),
        (&[f32::INFINITY, f32::NEG_INFINITY, -10.0, 0.0], 500.0),
        (&[100.0, 150.0], 0.0),
        (&[100.0, 150.0], -50.0),
        (&[100.0, 150.0], f32::NAN),
        (&[100.0, 150.0], f32::INFINITY),
        (&[100.0, 150.0], f32::NEG_INFINITY),
    ];
    for &(nat, avail) in edge_cases {
        let old = old_0588e518::tab_widths(nat, avail);
        let cur = tab_widths(nat, avail);
        assert!(
            vec_f32_bits_eq(&old, &cur),
            "tab_widths({nat:?}, {avail}): old={old:?} cur={cur:?}"
        );
    }
    assert_eq!(tab_widths(&[f32::NAN], 300.0), vec![220.0]);

    // For finite valid inputs, tab_widths_with(&Metrics::DEFAULT, ..) also matches 0588e518.
    for &(nat, avail) in &[
        (&[][..], 100.0),
        (&[100.0, 150.0][..], 1000.0),
        (&[40.0, 400.0][..], 1000.0),
        (&[100.0, 220.0, 220.0][..], 440.0),
        (&[200.0; 8][..], 500.0),
        (&[200.0; 20][..], 100.0),
        (&[100.0, 150.0][..], 0.0),
        (&[100.0, 150.0][..], -50.0),
    ] {
        let old = old_0588e518::tab_widths(nat, avail);
        let with = tab_widths_with(&m, nat, avail);
        assert!(
            vec_f32_bits_eq(&old, &with),
            "tab_widths_with({nat:?}, {avail}): old={old:?} with={with:?}"
        );
    }
}

#[test]
fn chrome_drawing_at_default_matches_0588e518_pixel_for_pixel_including_edges() {
    let m = Metrics::DEFAULT;
    let states = [
        TabState {
            active: true,
            ..TabState::default()
        },
        TabState {
            hovered: true,
            close_hovered: true,
            ..TabState::default()
        },
        TabState {
            hovered: true,
            close_hovered: true,
            close_pressed: true,
            ..TabState::default()
        },
        TabState {
            dragging: true,
            ..TabState::default()
        },
        TabState {
            missing: true,
            active: true,
            ..TabState::default()
        },
        TabState {
            pinned: true,
            next_quiet: true,
            ..TabState::default()
        },
        TabState {
            next_quiet: true,
            ..TabState::default()
        },
    ];

    for pal in [LIGHT, DARK] {
        let mut gfx = Gfx::new();

        // Standard strip + tiny tabs + caption buttons + new-tab button.
        let mut render = |mode: usize| {
            let mut bmp = Bitmap::new(720, TITLE_H as u32);
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.fill(Rect::new(0.0, 0.0, 720.0, TITLE_H), pal.title);
            let mut out = Vec::new();
            let nat = match mode {
                0 => old_0588e518::tab_natural_width(&mut p, "README.md"),
                1 => tab_natural_width(&mut p, "README.md"),
                _ => tab_natural_width_with(&m, &mut p, "README.md"),
            };
            for (i, s) in states.iter().enumerate() {
                // Far enough apart that no tab's fill reaches the outward curves of the active
                // one beside it: there the old code painted a square over it, a fault since put
                // right (`the_curves_beside_the_active_tab_leave_the_row_as_it_is`).
                let x = 16.0 + i as f32 * 84.0;
                let w = if i == 5 { 50.0 } else { 76.0 };
                let d = match mode {
                    0 => old_0588e518::draw_tab(&mut p, &pal, x, w, 720.0, "Notes.md", s),
                    1 => draw_tab(&mut p, &pal, x, w, 720.0, "Notes.md", s),
                    _ => {
                        let d = draw_tab_with(
                            &m,
                            &mut p,
                            &pal,
                            x,
                            w,
                            720.0,
                            "Notes.md",
                            s,
                            &TabStyle::DEFAULT,
                        );
                        assert!(drawn_bits_eq(
                            d,
                            tab_rects_with(&m, x, w, s, &TabStyle::DEFAULT)
                        ));
                        d
                    }
                };
                out.push(d);
            }
            let nb = match mode {
                0 => old_0588e518::draw_new_tab_button(&mut p, &pal, 595.0, 560.0, true, false),
                1 => draw_new_tab_button(&mut p, &pal, 595.0, 560.0, true, false),
                _ => {
                    let r =
                        draw_new_tab_button_with(&m, &mut p, &pal, 595.0, 560.0, 0.0, true, false);
                    assert!(rect_bits_eq(
                        r,
                        new_tab_button_rect_with(&m, 595.0, 560.0, 0.0)
                    ));
                    r
                }
            };
            for (n, kind, hov, prs) in [
                (0, WinButton::Close, true, true),
                (1, WinButton::Max, true, false),
                (2, WinButton::Min, false, false),
            ] {
                let r = match mode {
                    0 => old_0588e518::win_button_rect(720.0, n),
                    1 => win_button_rect(720.0, n),
                    _ => win_button_rect_with(&m, 720.0, n),
                };
                match mode {
                    0 => old_0588e518::draw_win_button(&mut p, &pal, kind, r, true, hov, prs),
                    1 => draw_win_button(&mut p, &pal, kind, r, true, hov, prs),
                    _ => draw_win_button_with(&m, &mut p, &pal, kind, r, true, hov, prs),
                }
            }
            (bmp.pixels, nat, out, nb)
        };

        let (mut px_old, nat_old, out_old, nb_old) = render(0);
        // The one difference, a fault since put right: the old box rounded its own bottom
        // corners inside the row, which left the two lowest pixels of an active tab's sides
        // short of its fill. Everything else is the old drawing.
        for d in states.iter().zip(&out_old).filter(|(s, _)| s.active) {
            let tab = d.1.tab;
            for x in [tab.x as usize, tab.right() as usize - 1] {
                for y in [TITLE_H as usize - 2, TITLE_H as usize - 1] {
                    let at = (y * 720 + x) * 4;
                    let [r, g, b] = pal.bar;
                    px_old[at..at + 4].copy_from_slice(&[b, g, r, 255]);
                }
            }
        }
        let (px_cur, nat_cur, out_cur, nb_cur) = render(1);
        let (px_with, nat_with, out_with, nb_with) = render(2);
        assert_eq!(nat_old, nat_cur);
        assert_eq!(nat_old, nat_with);
        assert_eq!(px_old, px_cur);
        assert_eq!(px_old, px_with);
        assert!(rect_bits_eq(nb_old, nb_cur));
        assert!(rect_bits_eq(nb_old, nb_with));
        for ((a, b), c) in out_old.iter().zip(&out_cur).zip(&out_with) {
            assert!(drawn_bits_eq(*a, *b));
            assert!(drawn_bits_eq(*a, *c));
        }

        // Edge inputs: tiny window, zero/negative/NaN/infinite widths and positions.
        for &(x, w, row_w, avail) in &[
            (0.0, 0.0, 0.0, 0.0),
            (0.0, 2.0, 12.0, 8.0),
            (5.0, -10.0, 20.0, -5.0),
            (f32::NAN, 80.0, 100.0, f32::NAN),
            (10.0, f32::NAN, 100.0, f32::INFINITY),
            (f32::NEG_INFINITY, 80.0, 100.0, f32::NEG_INFINITY),
        ] {
            let s = TabState {
                hovered: true,
                next_quiet: true,
                ..TabState::default()
            };
            let mut run_edge = |mode: usize| {
                let mut bmp = Bitmap::new(64, TITLE_H as u32);
                let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                p.fill(Rect::new(0.0, 0.0, 64.0, TITLE_H), pal.title);
                let d = match mode {
                    0 => old_0588e518::draw_tab(&mut p, &pal, x, w, row_w, "X", &s),
                    1 => draw_tab(&mut p, &pal, x, w, row_w, "X", &s),
                    _ => draw_tab_with(&m, &mut p, &pal, x, w, row_w, "X", &s, &TabStyle::DEFAULT),
                };
                let nb = match mode {
                    0 => old_0588e518::draw_new_tab_button(&mut p, &pal, x, avail, true, false),
                    1 => draw_new_tab_button(&mut p, &pal, x, avail, true, false),
                    _ => draw_new_tab_button_with(&m, &mut p, &pal, x, avail, 0.0, true, false),
                };
                (bmp.pixels, d, nb)
            };
            let (p0, d0, n0) = run_edge(0);
            let (p1, d1, n1) = run_edge(1);
            let (p2, d2, n2) = run_edge(2);
            assert_eq!(p0, p1, "edge ({x}, {w}, {row_w}, {avail})");
            assert_eq!(p0, p2, "edge ({x}, {w}, {row_w}, {avail})");
            assert!(drawn_bits_eq(d0, d1));
            assert!(drawn_bits_eq(d0, d2));
            assert!(rect_bits_eq(n0, n1));
            assert!(rect_bits_eq(n0, n2));
        }
    }
}

#[test]
fn chrome_animated_paths_match_0588e518_at_every_frame() {
    let m = Metrics::DEFAULT;
    let pal = LIGHT;
    let close = win_button_rect(400.0, 0);
    let min = win_button_rect(400.0, 2);

    let clock = ManualClock::new();
    let mut anim_old = Animator::new();
    let mut anim_cur = Animator::new();
    let mut anim_with = Animator::new();

    let steps: &[(u64, bool, bool)] = &[
        (0, false, false),
        (0, true, false),
        (40, true, false),
        (500, true, false),
        (0, false, false),
        (40, false, false),
        (500, false, false),
        (0, true, true),
    ];

    for &(advance_ms, hovered, pressed) in steps {
        if advance_ms > 0 {
            clock.advance_ms(advance_ms);
        }
        let now = clock.now();
        let tab = TabState {
            hovered,
            next_quiet: true,
            ..TabState::default()
        };

        let frame = |mode: usize, anim: &mut Animator| {
            let mut bmp = Bitmap::new(400, TITLE_H as u32);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            p.fill(Rect::new(0.0, 0.0, 400.0, TITLE_H), pal.title);
            anim.begin_frame(now);
            let (d, nb) = match mode {
                0 => {
                    old_0588e518::draw_win_button_animated(
                        &mut p,
                        &pal,
                        anim,
                        "close",
                        WinButton::Close,
                        close,
                        false,
                        hovered,
                        pressed,
                    );
                    old_0588e518::draw_win_button_animated(
                        &mut p,
                        &pal,
                        anim,
                        "min",
                        WinButton::Min,
                        min,
                        false,
                        hovered,
                        pressed,
                    );
                    let d = old_0588e518::draw_tab_animated(
                        &mut p, &pal, anim, "tab", 50.0, 120.0, 400.0, "Notes.md", &tab,
                    );
                    let nb = old_0588e518::draw_new_tab_button_animated(
                        &mut p, &pal, anim, "new", 170.0, 300.0, hovered, pressed,
                    );
                    (d, nb)
                }
                1 => {
                    draw_win_button_animated(
                        &mut p,
                        &pal,
                        anim,
                        "close",
                        WinButton::Close,
                        close,
                        false,
                        hovered,
                        pressed,
                    );
                    draw_win_button_animated(
                        &mut p,
                        &pal,
                        anim,
                        "min",
                        WinButton::Min,
                        min,
                        false,
                        hovered,
                        pressed,
                    );
                    let d = draw_tab_animated(
                        &mut p, &pal, anim, "tab", 50.0, 120.0, 400.0, "Notes.md", &tab,
                    );
                    let nb = draw_new_tab_button_animated(
                        &mut p, &pal, anim, "new", 170.0, 300.0, hovered, pressed,
                    );
                    (d, nb)
                }
                _ => {
                    draw_win_button_animated_with(
                        &m,
                        &mut p,
                        &pal,
                        anim,
                        "close",
                        WinButton::Close,
                        close,
                        false,
                        hovered,
                        pressed,
                    );
                    draw_win_button_animated_with(
                        &m,
                        &mut p,
                        &pal,
                        anim,
                        "min",
                        WinButton::Min,
                        min,
                        false,
                        hovered,
                        pressed,
                    );
                    let d = draw_tab_animated_with(
                        &m,
                        &mut p,
                        &pal,
                        anim,
                        "tab",
                        50.0,
                        120.0,
                        400.0,
                        "Notes.md",
                        &tab,
                        &TabStyle::DEFAULT,
                    );
                    let nb = draw_new_tab_button_animated_with(
                        &m, &mut p, &pal, anim, "new", 170.0, 300.0, 0.0, hovered, pressed,
                    );
                    (d, nb)
                }
            };
            anim.end_frame();
            (bmp.pixels, d, nb)
        };

        let (p0, d0, n0) = frame(0, &mut anim_old);
        let (p1, d1, n1) = frame(1, &mut anim_cur);
        let (p2, d2, n2) = frame(2, &mut anim_with);
        assert_eq!(p0, p1, "step ({advance_ms}, {hovered}, {pressed})");
        assert_eq!(p0, p2, "step ({advance_ms}, {hovered}, {pressed})");
        assert!(drawn_bits_eq(d0, d1));
        assert!(drawn_bits_eq(d0, d2));
        assert!(rect_bits_eq(n0, n1));
        assert!(rect_bits_eq(n0, n2));
    }

    // Also verify Policy::Never matches 0588e518.
    let mut still_old = Animator::new();
    let mut still_with = Animator::new();
    still_old.set_policy(Policy::Never);
    still_with.set_policy(Policy::Never);
    let now = clock.now();
    for hovered in [false, true] {
        let tab = TabState {
            hovered,
            next_quiet: true,
            ..TabState::default()
        };
        let mut bmp0 = Bitmap::new(400, TITLE_H as u32);
        let mut bmp1 = Bitmap::new(400, TITLE_H as u32);
        let mut gfx = Gfx::new();
        still_old.begin_frame(now);
        {
            let mut p = Painter::new(&mut bmp0, &mut gfx, 1.0);
            p.fill(Rect::new(0.0, 0.0, 400.0, TITLE_H), pal.title);
            old_0588e518::draw_tab_animated(
                &mut p,
                &pal,
                &mut still_old,
                "t",
                50.0,
                120.0,
                400.0,
                "Notes.md",
                &tab,
            );
        }
        still_old.end_frame();
        still_with.begin_frame(now);
        {
            let mut p = Painter::new(&mut bmp1, &mut gfx, 1.0);
            p.fill(Rect::new(0.0, 0.0, 400.0, TITLE_H), pal.title);
            draw_tab_animated_with(
                &m,
                &mut p,
                &pal,
                &mut still_with,
                "t",
                50.0,
                120.0,
                400.0,
                "Notes.md",
                &tab,
                &TabStyle::DEFAULT,
            );
        }
        still_with.end_frame();
        assert_eq!(bmp0.pixels, bmp1.pixels);
    }
}

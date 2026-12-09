use super::*;
use crate::shadow::{Mode, RouteKind as R, Session};

/// Every answer an X11 window manager can give.
const WMS: [X11Wm; 4] = [
    X11Wm {
        frame_extents: false,
        composited: false,
    },
    X11Wm {
        frame_extents: true,
        composited: false,
    },
    X11Wm {
        frame_extents: false,
        composited: true,
    },
    X11Wm {
        frame_extents: true,
        composited: true,
    },
];

/// A window manager that offers both: KWin on Xwayland, Mutter, a compositing X11 desktop.
const CAPABLE: X11Wm = WMS[3];

/// Every mode, session, KWin answer and window manager answer.
fn every_case() -> impl Iterator<Item = (Mode, Session, bool, X11Wm)> {
    let modes = [Mode::Auto, Mode::Client, Mode::Kwin, Mode::None];
    let sessions = [
        (Session::Wayland, true),
        (Session::Wayland, false),
        (Session::X11, false),
        (Session::Other, false),
    ];
    modes.into_iter().flat_map(move |m| {
        sessions
            .into_iter()
            .flat_map(move |(s, k)| WMS.into_iter().map(move |wm| (m, s, k, wm)))
    })
}

#[test]
fn the_host_mode_table_holds_for_every_combination() {
    use Mode::*;
    for wm in WMS.into_iter().map(Some).chain([Option::None]) {
        // None stays none; without children the environment's mode, whatever the session.
        assert_eq!(host_mode(None, false, wm), None);
        assert_eq!(host_mode(None, true, wm), None);
        for env in [Auto, Client, Kwin] {
            assert_eq!(host_mode(env, false, wm), env, "{env:?} {wm:?}");
        }
    }
    // Children off X11 (Wayland): KWin's protocol only, as before.
    for env in [Auto, Client, Kwin] {
        assert_eq!(host_mode(env, true, Option::None), Kwin);
    }
    // Children on X11: Auto takes the margin only where both are offered ...
    for wm in WMS {
        let want = if wm == CAPABLE { Client } else { None };
        assert_eq!(host_mode(Auto, true, Some(wm)), want, "{wm:?}");
        // ... and the forced modes stay forced (KWin's then has nothing on X11).
        assert_eq!(host_mode(Client, true, Some(wm)), Client);
        assert_eq!(host_mode(Kwin, true, Some(wm)), Kwin);
    }
}

#[test]
fn the_default_config_on_kde_takes_kwin_without_the_feature_and_the_margin_with_it() {
    // `Config::new` asks for round corners.
    let round = Corners::Round;
    let wm = X11Wm::default();
    assert_eq!(
        route(Mode::Auto, false, round, false, Session::Wayland, true, wm),
        R::Kwin,
        "without client-margin KDE still gets a shadow, square"
    );
    assert_eq!(
        route(Mode::Auto, false, round, true, Session::Wayland, true, wm),
        R::ClientWayland,
        "with client-margin the corners need the margin's alpha"
    );
    assert_eq!(
        route(
            Mode::Auto,
            false,
            Corners::Square,
            true,
            Session::Wayland,
            true,
            wm
        ),
        R::Kwin,
        "square corners keep KWin's protocol"
    );
}

#[test]
fn other_desktops_get_the_margin_only_when_it_is_built() {
    for corners in [Corners::Square, Corners::Small, Corners::Round] {
        for wm in WMS {
            assert_eq!(
                route(
                    Mode::Auto,
                    false,
                    corners,
                    true,
                    Session::Wayland,
                    false,
                    wm
                ),
                R::ClientWayland
            );
            assert_eq!(
                route(
                    Mode::Auto,
                    false,
                    corners,
                    false,
                    Session::Wayland,
                    false,
                    wm
                ),
                R::None
            );
            // X11 without children: nothing unless forced, whatever the window manager offers.
            assert_eq!(
                route(Mode::Auto, false, corners, true, Session::X11, false, wm),
                R::None
            );
            assert_eq!(
                route(Mode::Client, false, corners, true, Session::X11, false, wm),
                R::ClientX11
            );
        }
    }
}

#[test]
fn native_children_take_kwin_on_wayland_and_the_margin_on_a_capable_x11_desktop() {
    for built in [false, true] {
        for corners in [Corners::Square, Corners::Round] {
            for (env, session, kwin, wm) in every_case() {
                let got = route(env, true, corners, built, session, kwin, wm);
                let want = match (env, session) {
                    (Mode::None, _) | (_, Session::Other) => R::None,
                    (_, Session::Wayland) if kwin => R::Kwin,
                    (_, Session::Wayland) => R::None,
                    (Mode::Auto, Session::X11) if built && wm == CAPABLE => R::ClientX11,
                    (Mode::Client, Session::X11) if built => R::ClientX11,
                    (_, Session::X11) => R::None,
                };
                assert_eq!(
                    got, want,
                    "{env:?} {corners:?} {built} {session:?} {kwin} {wm:?}"
                );
                // Never the Wayland margin: the children there are not embedded.
                assert_ne!(got, R::ClientWayland);
            }
        }
    }
}

#[test]
fn md_shadow_none_turns_every_route_off() {
    for children in [false, true] {
        for built in [false, true] {
            for session in [Session::Wayland, Session::X11, Session::Other] {
                for wm in WMS {
                    assert_eq!(
                        route(
                            Mode::None,
                            children,
                            Corners::Round,
                            built,
                            session,
                            true,
                            wm
                        ),
                        R::None
                    );
                }
            }
        }
    }
}

#[test]
fn content_and_surface_sizes_are_inverse_and_zero_stays_zero() {
    let i = Inset { m: 36 };
    assert_eq!(i.content((672, 472)), (600, 400));
    assert_eq!(i.surface((600, 400)), (672, 472));
    for (w, h) in [(1, 1), (73, 73), (600, 400), (3440, 1440)] {
        assert_eq!(i.content(i.surface((w, h))), (w, h));
    }
    // Minimized: a zero side stays zero so the host still reads it as minimized.
    assert_eq!(i.content((0, 0)), (0, 0));
    assert_eq!(i.content((0, 472)), (0, 400));
    // A surface smaller than the margins: one px of content, never zero.
    assert_eq!(i.content((50, 72)), (1, 1));
    // No margin: the two are one.
    let none = Inset::default();
    assert_eq!(none.content((900, 640)), (900, 640));
    assert_eq!(none.surface((900, 640)), (900, 640));
    assert_eq!(Inset { m: u32::MAX }.surface((5, 5)), (u32::MAX, u32::MAX));
}

#[test]
fn the_margin_in_logical_px_gives_its_device_px_back_at_every_scale() {
    for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 1.1, 1.33] {
        let m = (crate::shadow::EXTENT * f64::from(scale)).ceil() as u32;
        let logical = Inset { m }.logical(scale);
        assert_eq!((logical * scale).round() as u32, m, "scale {scale}");
    }
    assert_eq!(Inset { m: 54 }.logical(1.5), 36.0);
    assert_eq!(Inset::default().logical(2.0), 0.0);
    // A scale that is not one counts as 1.
    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(Inset { m: 36 }.logical(bad), 36.0);
    }
}

#[test]
fn the_content_on_screen_is_the_surface_moved_in_by_the_margin() {
    use mdshared_app::sister::Rect;
    let i = Inset { m: 36 };
    assert_eq!(
        i.on_screen((100, -50), (872, 672)),
        Rect {
            x: 136,
            y: -14,
            w: 800,
            h: 600
        }
    );
    // No margin: the client area itself.
    assert_eq!(
        Inset::default().on_screen((100, 50), (800, 600)),
        Rect {
            x: 100,
            y: 50,
            w: 800,
            h: 600
        }
    );
    // Minimized stays zero; past the edges of i32 saturates.
    assert_eq!(
        i.on_screen((0, 0), (0, 0)),
        Rect {
            x: 36,
            y: 36,
            w: 0,
            h: 0
        }
    );
    let far = Inset { m: u32::MAX }.on_screen((i32::MAX - 1, i32::MIN), (10, 10));
    assert_eq!((far.x, far.y, far.w, far.h), (i32::MAX, -1, 1, 1));
    // The same rectangle a second way: the surface's rectangle shrunk by m on every side.
    for (at, size, m) in [((0, 0), (200, 100), 45u32), ((-30, 7), (1090, 840), 45)] {
        let r = Inset { m }.on_screen(at, size);
        assert_eq!(r.x + r.w as i32 + m as i32, at.0 + size.0 as i32);
        assert_eq!(r.y + r.h as i32 + m as i32, at.1 + size.1 as i32);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_first_size_grown_by_the_margin_opens_its_content_at_the_size_asked_for() {
    use winit::dpi::{LogicalSize, PhysicalSize, Size};
    let asked = (800.0, 600.0);
    let grown =
        crate::shadow::grown_by_margin(Some(Size::Logical(LogicalSize::new(asked.0, asked.1))));
    assert_eq!(grown, Some(Size::Logical(LogicalSize::new(872.0, 672.0))));
    // At every scale where the margin is whole, the surface less the margin on each side is
    // the content asked for, in device px (the host's Inset, as it reads the window).
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let surface: PhysicalSize<u32> = grown.unwrap().to_physical(scale);
        let m = (crate::shadow::EXTENT * scale).ceil() as u32;
        let content = Inset { m }.content((surface.width, surface.height));
        let want: PhysicalSize<u32> = LogicalSize::new(asked.0, asked.1).to_physical(scale);
        assert_eq!(content, (want.width, want.height), "scale {scale}");
    }
    // A physical size, or none, is left alone.
    let physical = Some(Size::Physical(PhysicalSize::new(800, 600)));
    assert_eq!(crate::shadow::grown_by_margin(physical), physical);
    assert_eq!(crate::shadow::grown_by_margin(None), None);
}

#[test]
fn the_pointer_moves_back_by_the_margin_and_then_to_logical_px() {
    let i = Inset { m: 54 };
    // Scale 1.5: the margin is 54 device px, 36 logical.
    assert_eq!(i.pointer(54.0, 54.0, 1.5), (0.0, 0.0));
    assert_eq!(i.pointer(204.0, 354.0, 1.5), (100.0, 200.0));
    // On the resize band outside the content: negative.
    assert_eq!(i.pointer(48.0, 51.0, 1.5), (-4.0, -2.0));
    // No margin: what `logical` gives, as before.
    assert_eq!(Inset::default().pointer(150.0, 75.0, 1.5), (100.0, 50.0));
    // Nonsense in, nothing out.
    assert_eq!(i.pointer(f64::NAN, f64::INFINITY, 1.0), (0.0, 0.0));
    assert_eq!(i.pointer(64.0, 64.0, f32::NAN), (10.0, 10.0));
}

#[test]
fn rectangles_move_out_by_the_margin() {
    let i = Inset { m: 36 };
    assert_eq!(i.to_surface((0, 0, 600, 400)), (36, 36, 636, 436));
    assert_eq!(Inset::default().to_surface((1, 2, 3, 4)), (1, 2, 3, 4));
    assert_eq!(
        Inset { m: 10 }.to_surface((u32::MAX, 0, u32::MAX, 1)),
        (u32::MAX, 10, u32::MAX, 11)
    );
}

#[test]
fn input_is_taken_on_the_content_and_its_band_only_when_there_is_a_margin() {
    let i = Inset { m: 36 };
    let surface = (672, 472);
    // The content and the 6 px band at scale 1.
    assert!(i.takes_input(36.0, 36.0, surface, 1.0));
    assert!(i.takes_input(30.0, 30.0, surface, 1.0));
    assert!(i.takes_input(641.9, 441.9, surface, 1.0));
    // The rest of the shadow goes through.
    assert!(!i.takes_input(29.0, 100.0, surface, 1.0));
    assert!(!i.takes_input(100.0, 442.0, surface, 1.0));
    assert!(!i.takes_input(0.0, 0.0, surface, 1.0));
    // Scale 2: the band is 12 device px.
    let i2 = Inset { m: 72 };
    assert!(i2.takes_input(60.0, 60.0, (1344, 944), 2.0));
    assert!(!i2.takes_input(59.0, 60.0, (1344, 944), 2.0));
    // No margin: everything, so a drag held outside the window keeps reporting.
    assert!(Inset::default().takes_input(-500.0, 9e9, (10, 10), 1.0));
    assert!(Inset::default().takes_input(f64::NAN, 0.0, (10, 10), f32::NAN));
}

/// BGRA bytes of a `w` x `h` content whose pixel (x, y) has blue x, green y, red 7 and alpha `a`.
fn content(w: usize, h: usize, a: u8) -> Vec<u8> {
    let mut v = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            v.extend_from_slice(&[x as u8, y as u8, 7, a]);
        }
    }
    v
}

#[test]
fn the_copy_lands_at_the_margin_and_leaves_the_margin_alone() {
    let (w, h, m) = (4usize, 3usize, 2usize);
    let (sw, sh) = (w + 2 * m, h + 2 * m);
    let src = content(w, h, 0xFF);
    let mut dst = vec![0xDEAD_BEEFu32; sw * sh];
    copy_inset(&src, w, &mut dst, sw, m, (0, 0, w, h), false);
    for y in 0..sh {
        for x in 0..sw {
            let got = dst[y * sw + x];
            let inside = (m..m + w).contains(&x) && (m..m + h).contains(&y);
            if inside {
                let (cx, cy) = (x - m, y - m);
                assert_eq!(got, 0xFF07_0000 | (cy as u32) << 8 | cx as u32, "({x},{y})");
            } else {
                assert_eq!(got, 0xDEAD_BEEF, "margin ({x},{y}) untouched");
            }
        }
    }
}

#[test]
fn a_copy_with_no_margin_is_the_old_copy_pixel_for_pixel() {
    let (w, h) = (5usize, 4usize);
    let src = content(w, h, 0x80);
    for r in [(0, 0, 5, 4), (1, 1, 3, 3), (4, 0, 9, 9), (3, 0, 1, 4)] {
        let mut old = vec![0u32; w * h];
        let mut new = vec![0u32; w * h];
        crate::host::frame::copy_rect(&src, &mut old, w, r);
        copy_inset(&src, w, &mut new, w, 0, r, false);
        assert_eq!(old, new, "{r:?}");
    }
}

#[test]
fn an_opaque_copy_sets_every_alpha_and_changes_no_colour() {
    let (w, h, m) = (3usize, 2usize, 1usize);
    let sw = w + 2 * m;
    let src = content(w, h, 0);
    let mut dst = vec![0u32; sw * (h + 2 * m)];
    copy_inset(&src, w, &mut dst, sw, m, (0, 0, w, h), true);
    for y in 0..h {
        for x in 0..w {
            let px = dst[(y + m) * sw + x + m];
            assert_eq!(px >> 24, 0xFF);
            assert_eq!(px & 0x00FF_FFFF, 0x07_0000 | (y as u32) << 8 | x as u32);
        }
    }
    assert_eq!(dst[0], 0, "the margin is not made opaque");
}

#[test]
fn a_copy_never_reaches_past_either_buffer() {
    let src = content(4, 4, 0xFF);
    // A destination too small for the margin and the content.
    let mut dst = vec![0u32; 5 * 5];
    copy_inset(&src, 4, &mut dst, 5, 2, (0, 0, 4, 4), true);
    assert!(dst[2 * 5 + 2] != 0 && dst[4 * 5 + 4] != 0);
    // Empty and absurd inputs do nothing and do not panic.
    copy_inset(&[], 4, &mut dst, 5, 2, (0, 0, 4, 4), true);
    copy_inset(&src, 4, &mut [], 0, 2, (0, 0, 4, 4), true);
    copy_inset(&src, 4, &mut dst, 5, 99, (0, 0, 4, 4), true);
    copy_inset(&src, 4, &mut dst, 5, 0, (9, 9, 2, 2), true);
}

#[test]
fn without_the_feature_or_off_linux_the_host_shadow_is_the_plain_window() {
    let s = HostShadow::default();
    assert_eq!(s.inset(), Inset::default());
    assert!(!s.wants_alpha());
    assert!(!s.opaque_copy(), "the present stays the old copy");
    assert_eq!(s.kind(), "");
    let mut s = s;
    let mut buffer = vec![1u32; 4];
    assert!(!s.after_copy(&mut buffer, (2, 2), 0, &[0; 16], None));
    assert_eq!(buffer, [1; 4]);
}

#[test]
// The update is empty without `host-shadow`, and sets the shadow with it.
#[allow(clippy::needless_update)]
fn a_window_made_transparent_without_a_shadow_is_still_written_opaque() {
    let s = HostShadow {
        transparent: true,
        ..HostShadow::default()
    };
    assert!(s.opaque_copy());
    assert!(!s.wants_alpha(), "no alpha is asked of the surface");
    assert_eq!(s.inset(), Inset::default());
}

#[test]
fn a_press_on_the_margin_and_its_release_are_both_dropped() {
    let mut s = Swallowed::default();
    assert!(s.drops(true, true, Button::Left), "the press");
    assert!(s.drops(true, false, Button::Left), "its release");
    assert_eq!(s, Swallowed::default(), "nothing is left remembered");
    // The release is dropped wherever it comes, the content included.
    assert!(s.drops(true, true, Button::Left));
    assert!(s.drops(false, false, Button::Left));
    assert!(
        !s.drops(false, false, Button::Left),
        "a second release goes on"
    );
}

#[test]
fn a_margin_press_whose_release_comes_after_the_focus_was_lost_has_its_release_dropped() {
    // The keyboard goes between the press and the release; the host tells held presses lost
    // and leaves the dropped ones alone. The pointer grab still delivers the release.
    let mut s = Swallowed::default();
    assert!(s.drops(true, true, Button::Left), "the press");
    assert!(
        s.drops(false, false, Button::Left),
        "its late release, the pointer now on the content"
    );
    assert_eq!(s, Swallowed::default());
    assert!(
        !s.drops(false, true, Button::Left),
        "the next click goes on"
    );
    assert!(!s.drops(false, false, Button::Left));
}

#[test]
fn a_margin_press_whose_release_never_comes_leaves_a_later_click_on_the_content_whole() {
    // The release was lost (the focus went and no grab delivered it).
    let mut s = Swallowed::default();
    assert!(s.drops(true, true, Button::Left));
    assert!(!s.drops(false, true, Button::Left), "the press goes on");
    assert!(!s.drops(false, false, Button::Left), "and its release");
}

#[test]
fn a_press_on_the_content_released_on_the_margin_is_passed_on() {
    let mut s = Swallowed::default();
    assert!(!s.drops(false, true, Button::Left));
    assert!(!s.drops(true, false, Button::Left));
}

#[test]
fn two_buttons_are_kept_apart() {
    let mut s = Swallowed::default();
    assert!(s.drops(true, true, Button::Left), "left on the margin");
    assert!(!s.drops(false, true, Button::Right), "right on the content");
    assert!(
        !s.drops(true, false, Button::Right),
        "right's release goes on"
    );
    assert!(s.drops(false, false, Button::Left), "left's is dropped");

    // Right on the content does not forget left's margin press.
    assert!(s.drops(true, true, Button::Left));
    assert!(!s.drops(false, true, Button::Right));
    assert!(!s.drops(false, false, Button::Right));
    assert!(s.drops(false, false, Button::Left));
}

#[cfg(all(target_os = "linux", feature = "host-shadow"))]
#[test]
fn only_a_client_route_keeps_the_first_size_grown_by_the_margin() {
    use super::keeps_growth;
    assert!(keeps_growth(Some("client")));
    assert!(keeps_growth(Some("client-x11")));
    // KWin's route draws outside the window, and no shadow draws nothing: both take back the
    // margin the first size was grown by.
    assert!(!keeps_growth(Some("kwin")));
    assert!(!keeps_growth(None));
}

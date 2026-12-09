use super::*;
use crate::shadow::{Mode, RouteKind as R, Session};

#[test]
fn native_children_keep_only_kwins_route_and_none_stays_none() {
    for env in [Mode::Auto, Mode::Client, Mode::Kwin] {
        assert_eq!(host_mode(env, false), env);
        assert_eq!(host_mode(env, true), Mode::Kwin);
    }
    assert_eq!(host_mode(Mode::None, false), Mode::None);
    assert_eq!(host_mode(Mode::None, true), Mode::None);
}

#[test]
fn the_default_config_on_kde_takes_kwin_without_the_feature_and_the_margin_with_it() {
    // `Config::new` asks for round corners.
    let round = Corners::Round;
    assert_eq!(
        route(Mode::Auto, false, round, false, Session::Wayland, true),
        R::Kwin,
        "without client-margin KDE still gets a shadow, square"
    );
    assert_eq!(
        route(Mode::Auto, false, round, true, Session::Wayland, true),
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
            true
        ),
        R::Kwin,
        "square corners keep KWin's protocol"
    );
}

#[test]
fn other_desktops_get_the_margin_only_when_it_is_built() {
    for corners in [Corners::Square, Corners::Small, Corners::Round] {
        assert_eq!(
            route(Mode::Auto, false, corners, true, Session::Wayland, false),
            R::ClientWayland
        );
        assert_eq!(
            route(Mode::Auto, false, corners, false, Session::Wayland, false),
            R::None
        );
        // X11: nothing unless forced (a tiled window would shade its neighbour).
        assert_eq!(
            route(Mode::Auto, false, corners, true, Session::X11, false),
            R::None
        );
        assert_eq!(
            route(Mode::Client, false, corners, true, Session::X11, false),
            R::ClientX11
        );
    }
}

#[test]
fn a_window_with_native_children_never_gets_a_margin() {
    for built in [false, true] {
        for corners in [Corners::Square, Corners::Round] {
            for env in [Mode::Auto, Mode::Client, Mode::Kwin] {
                for (session, kwin) in [
                    (Session::Wayland, true),
                    (Session::Wayland, false),
                    (Session::X11, false),
                    (Session::Other, false),
                ] {
                    let got = route(env, true, corners, built, session, kwin);
                    assert!(
                        matches!(got, R::Kwin | R::None),
                        "{env:?} {corners:?} {built} {session:?} {kwin}: {got:?}"
                    );
                    assert_eq!(got == R::Kwin, session == Session::Wayland && kwin);
                }
            }
        }
    }
}

#[test]
fn md_shadow_none_turns_every_route_off() {
    for children in [false, true] {
        for built in [false, true] {
            for session in [Session::Wayland, Session::X11, Session::Other] {
                assert_eq!(
                    route(Mode::None, children, Corners::Round, built, session, true),
                    R::None
                );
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

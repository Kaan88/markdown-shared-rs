//! Putting a window where the other application asked: the viewer and the editor side by side.
//! Rectangles are in physical screen pixels, as winit reports them.
//!
//! On Windows and X11 the window is moved directly. A Wayland client cannot position itself, so
//! on KDE the window is moved by a small KWin script, loaded through KWin's scripting interface
//! on the session bus; elsewhere on Wayland [`set`] returns false and the caller can say so.

use mdshared_app::sister::Rect;
use winit::monitor::MonitorHandle;
use winit::window::Window;

/// `area` cut into two halves side by side: left, then right. An odd width gives the extra pixel
/// to the right.
pub fn halves(area: Rect) -> (Rect, Rect) {
    let left = area.w / 2;
    (
        Rect { w: left, ..area },
        Rect {
            x: area.x + left as i32,
            w: area.w - left,
            ..area
        },
    )
}

/// The area of the monitor the window is on that it may fill: on Windows without the taskbar. Under
/// X11 and Wayland the whole monitor: a panel is not subtracted here, and [`set`] keeps a window
/// out from under KDE's panels itself.
pub fn work_area(window: &Window) -> Option<Rect> {
    Some(work_area_of(&window.current_monitor()?))
}

/// [`work_area`] of a monitor, for a window that is to go there.
pub(crate) fn work_area_of(monitor: &MonitorHandle) -> Rect {
    let (at, size) = (monitor.position(), monitor.size());
    let whole = Rect {
        x: at.x,
        y: at.y,
        w: size.width,
        h: size.height,
    };
    work_of_monitor(monitor).unwrap_or(whole)
}

#[cfg(windows)]
fn work_of_monitor(monitor: &MonitorHandle) -> Option<Rect> {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO};
    use winit::platform::windows::MonitorHandleExtWindows;
    // SAFETY: a record of plain numbers, for which all zero is a value.
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    // SAFETY: `info` is a live MONITORINFO with its size set; a handle whose monitor is gone makes
    // the call answer 0.
    let ok = unsafe { GetMonitorInfoW(monitor.hmonitor() as _, &mut info) };
    let work = info.rcWork;
    (ok != 0 && work.right > work.left && work.bottom > work.top).then(|| Rect {
        x: work.left,
        y: work.top,
        w: (work.right - work.left) as u32,
        h: (work.bottom - work.top) as u32,
    })
}

/// macOS: the screen's `visibleFrame`, which leaves out the menu bar and the Dock. AppKit gives it
/// in points from the bottom left; winit's monitor is in pixels from the top left, so the frame's
/// insets on each side are taken off the monitor's rectangle ([`inset`]).
#[cfg(target_os = "macos")]
fn work_of_monitor(monitor: &MonitorHandle) -> Option<Rect> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSScreen;
    use objc2_foundation::{NSNumber, NSString};
    use winit::platform::macos::MonitorHandleExtMacOS;
    let id = monitor.native_id();
    let mtm = MainThreadMarker::new()?;
    let key = NSString::from_str("NSScreenNumber");
    let screen = NSScreen::screens(mtm).iter().find(|s| {
        s.deviceDescription()
            .objectForKey(&key)
            .and_then(|n| n.downcast_ref::<NSNumber>().map(|n| n.unsignedIntValue()))
            == Some(id)
    })?;
    let (frame, visible) = (screen.frame(), screen.visibleFrame());
    let (at, size) = (monitor.position(), monitor.size());
    let whole = Rect {
        x: at.x,
        y: at.y,
        w: size.width,
        h: size.height,
    };
    let left = visible.origin.x - frame.origin.x;
    let bottom = visible.origin.y - frame.origin.y;
    let right = frame.origin.x + frame.size.width - (visible.origin.x + visible.size.width);
    let top = frame.origin.y + frame.size.height - (visible.origin.y + visible.size.height);
    inset(whole, [left, top, right, bottom], monitor.scale_factor())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn work_of_monitor(_monitor: &MonitorHandle) -> Option<Rect> {
    None
}

/// `whole` less `insets` (left, top, right, bottom, in points) at `scale` pixels per point; `None`
/// when nothing would be left.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn inset(whole: Rect, insets: [f64; 4], scale: f64) -> Option<Rect> {
    let px = |v: f64| (v.max(0.0) * scale).round() as i64;
    let [l, t, r, b] = insets.map(px);
    let w = i64::from(whole.w) - l - r;
    let h = i64::from(whole.h) - t - b;
    (w > 0 && h > 0).then(|| Rect {
        x: whole.x + l as i32,
        y: whole.y + t as i32,
        w: w as u32,
        h: h as u32,
    })
}

/// Moves and resizes `window` to `rect`, un-maximising it first. True when the window was moved or
/// a move was asked for: under KDE on Wayland the move is made by KWin on a helper thread a moment
/// later, and a failure there is silent. False where nothing can be done (Wayland on another
/// desktop), so the caller can show a hint.
pub fn set(window: &Window, rect: Rect) -> bool {
    set_then_maximize(window, rect, false)
}

/// [`set`], then maximizes the window when `maximize` is true, in the order the desktop needs.
/// Under KDE on Wayland the move is a KWin script run a moment later on a helper thread, and that
/// script un-maximizes the window before it sets the rectangle, so a `set_maximized(true)` made
/// right after [`set`] can come first and be undone; here the maximize is the script's own last
/// step instead. Everywhere else it is [`set`] and then `Window::set_maximized(true)`. True as
/// for [`set`]; false, and the window not maximized, where nothing can be done.
pub(crate) fn set_then_maximize(window: &Window, rect: Rect, maximize: bool) -> bool {
    #[cfg(target_os = "linux")]
    if is_wayland(window) {
        return kde_session() && kwin::place(window, rect, maximize);
    }
    set_now(window, rect);
    if maximize {
        window.set_maximized(true);
    }
    true
}

/// The move and resize of [`set`] where the window system does it at once (not Wayland).
fn set_now(window: &Window, rect: Rect) {
    window.set_maximized(false);
    #[cfg(windows)]
    if crate::snap::has_outer_resize(window) && set_now_outer_frame(window, rect) {
        return;
    }
    place_outer(window, rect);
    // On the way to a monitor of another scale winit sizes the window by the new scale, and may
    // move it, in a message inside one of the two calls: once more, now that it is there. Only on
    // Windows, where both calls are done when they return.
    #[cfg(windows)]
    {
        let (at, size) = (window.outer_position(), window.outer_size());
        let there = at.is_ok_and(|at| (at.x, at.y) == (rect.x, rect.y));
        if !there || (size.width, size.height) != (rect.w, rect.h) {
            place_outer(window, rect);
        }
    }
}

/// Moves the window's outer rectangle to `rect`, then sizes it.
fn place_outer(window: &Window, rect: Rect) {
    use winit::dpi::{PhysicalPosition, PhysicalSize};
    // The rectangle is the outer one; the size asked for is the inner one.
    let (outer, inner) = (window.outer_size(), window.inner_size());
    let frame_w = outer.width.saturating_sub(inner.width);
    let frame_h = outer.height.saturating_sub(inner.height);
    window.set_outer_position(PhysicalPosition::new(rect.x, rect.y));
    // The size is not asked for again if the window is already that size, which would flash a
    // resize on some systems; the result is ignored, as the window may take another size.
    let _ = window.request_inner_size(PhysicalSize::new(
        rect.w.saturating_sub(frame_w).max(1),
        rect.h.saturating_sub(frame_h).max(1),
    ));
}

/// Places a Windows window with the invisible outer sizing frame so that its client rectangle
/// (`GetClientRect` mapped via `ClientToScreen`) lands at `rect`. Queries the target monitor's
/// DPI first and re-applies once using the effective frame if the resulting client rectangle
/// differs from the request. Winit may have changed both the client size and position in a DPI
/// message during the first move.
#[cfg(windows)]
fn set_now_outer_frame(window: &Window, rect: Rect) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) else {
        return false;
    };
    let hwnd = handle.hwnd.get() as _;
    let target = [
        rect.x,
        rect.y,
        rect.x.saturating_add(rect.w as i32),
        rect.y.saturating_add(rect.h as i32),
    ];
    let place_with_insets = |(fx, fy)| {
        let out = add_frame(rect, fx, fy);
        crate::snap::with_framed_resize(window, || {
            // SAFETY: `hwnd` is this live window; `SWP_NOZORDER` ignores the insert-after handle.
            unsafe {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    out.x,
                    out.y,
                    out.w.max(1) as i32,
                    out.h.max(1) as i32,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        });
    };
    place_with_insets(crate::snap::outer_frame_insets_for_rect(window, target));
    if client_rect(window) != Some(rect) {
        place_with_insets(crate::snap::outer_frame_insets(window, false));
    }
    true
}

/// Reads the current client position and size via winit's `ClientToScreen` and `GetClientRect`
/// calls, so placement can see what actually landed after synchronous window messages.
#[cfg(windows)]
fn client_rect(window: &Window) -> Option<Rect> {
    let at = window.inner_position().ok()?;
    let size = window.inner_size();
    Some(Rect {
        x: at.x,
        y: at.y,
        w: size.width,
        h: size.height,
    })
}

/// Strips the invisible left, right and bottom sizing frame `(fx, fy)` from an outer Win32 window
/// rectangle so callers see the visible window rectangle.
#[cfg(any(windows, test))]
fn strip_frame(rect: Rect, fx: i32, fy: i32) -> Rect {
    let fx = fx.max(0);
    let fy = fy.max(0);
    let dx = (fx as u32).min(rect.w / 2);
    let dy = (fy as u32).min(rect.h);
    Rect {
        x: rect.x.saturating_add(dx as i32),
        y: rect.y,
        w: rect.w.saturating_sub(dx.saturating_mul(2)).max(1),
        h: rect.h.saturating_sub(dy).max(1),
    }
}

/// Adds the invisible left, right and bottom sizing frame `(fx, fy)` around a visible window
/// rectangle to get the Win32 outer window rectangle.
#[cfg(any(windows, test))]
fn add_frame(rect: Rect, fx: i32, fy: i32) -> Rect {
    let fx = fx.max(0);
    let fy = fy.max(0);
    Rect {
        x: rect.x.saturating_sub(fx),
        y: rect.y,
        w: rect.w.saturating_add((fx as u32).saturating_mul(2)),
        h: rect.h.saturating_add(fy as u32),
    }
}

/// The window's outer rectangle, where the desktop tells (a Wayland client is not told its
/// position).
///
/// On Windows, when the invisible outer sizing frame ([`crate::window::enable_outer_resize`]) is
/// active on a restored window, this returns the **client rectangle** in screen pixels
/// (`GetClientRect` mapped via `ClientToScreen`, equal to `GetWindowRect` less the system sizing
/// frame insets on left, right and bottom — excluding DWM's 1 px drawn border rather than
/// `DWMWA_EXTENDED_FRAME_BOUNDS`), so saved placements and side-by-side tiling round-trip exact
/// client sizes with no hard-coded border offset and no drift.
pub fn outer(window: &Window) -> Option<Rect> {
    let at = window.outer_position().ok()?;
    let size = window.outer_size();
    let rect = Rect {
        x: at.x,
        y: at.y,
        w: size.width,
        h: size.height,
    };
    #[cfg(windows)]
    {
        let (fx, fy) = crate::snap::outer_frame_insets(window, true);
        if fx > 0 || fy > 0 {
            return Some(strip_frame(rect, fx, fy));
        }
    }
    Some(rect)
}

/// Where a window was before it was placed for a side-by-side preview.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Before {
    /// The outer rectangle it had.
    pub outer: Rect,
    /// Its inner size then, in physical px: what a session file keeps.
    pub inner: (u32, u32),
    pub maximized: bool,
    /// For a window that was maximized: the rectangle it goes back to when restored, as
    /// [`normal_rect`] tells it. [`set`] un-maximizes and moves the window, which replaces that
    /// rectangle with the one it was put at, so it is kept here and given back by [`Tiling::restore`].
    pub normal: Option<Rect>,
    /// Where it was put.
    pub tiled: Rect,
}

/// How far a placed window may be from where it was put and still count as untouched: a desktop
/// may round, or keep a pixel of frame.
const SLACK: u32 = 4;

impl Before {
    /// Whether a window that is at `now` is still where it was put: the user has neither moved
    /// nor resized nor maximised it since.
    pub fn untouched(&self, now: Rect, maximized: bool) -> bool {
        let t = self.tiled;
        !maximized
            && now.x.abs_diff(t.x) <= SLACK
            && now.y.abs_diff(t.y) <= SLACK
            && now.w.abs_diff(t.w) <= SLACK
            && now.h.abs_diff(t.h) <= SLACK
    }
}

/// A window's side-by-side arrangement: where it was before, for as long as it stays where the
/// arrangement put it. A window the user has moved since is theirs, and is not put back.
#[derive(Debug, Default)]
pub struct Tiling(Option<Before>);

impl Tiling {
    /// [`set`], remembering first where the window is. A window that is still where an earlier
    /// call put it keeps what was remembered then. Where the desktop does not tell a window its
    /// position nothing is remembered, and nothing will be put back.
    pub fn set(&mut self, window: &Window, rect: Rect) -> bool {
        let maximized = window.is_maximized();
        let inner = window.inner_size();
        self.0 = remember(
            self.0,
            outer(window),
            (inner.width, inner.height),
            maximized,
            maximized.then(|| normal_rect(window)).flatten(),
            rect,
        );
        let placed = set(window, rect);
        if !placed {
            self.0 = None;
        }
        placed
    }

    /// Where the window was before, if it is still where the arrangement put it. `None` once the
    /// user has moved it (and then for good), and when nothing is arranged.
    pub fn before(&mut self, window: &Window) -> Option<Before> {
        let before = self.0?;
        let still = outer(window).is_some_and(|now| before.untouched(now, window.is_maximized()));
        if !still {
            self.0 = None;
        }
        self.0
    }

    /// The arrangement is over: puts the window back where it was, unless the user has moved it
    /// since. True when it was put back.
    pub fn restore(&mut self, window: &Window) -> bool {
        let before = self.before(window);
        self.0 = None;
        match before {
            Some(before) if before.maximized => {
                window.set_maximized(true);
                if let Some(normal) = before.normal {
                    set_normal_rect(window, normal);
                }
                true
            }
            Some(before) => set(window, before.outer),
            None => false,
        }
    }

    /// Whether something is remembered, without looking at the window.
    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }

    /// Forgets the arrangement without moving anything.
    pub fn forget(&mut self) {
        self.0 = None;
    }
}

/// What to remember when a window that is at `now` is about to be put at `tiled`: what was
/// remembered already while the window is still where it was put then, else where it is now.
fn remember(
    had: Option<Before>,
    now: Option<Rect>,
    inner: (u32, u32),
    maximized: bool,
    normal: Option<Rect>,
    tiled: Rect,
) -> Option<Before> {
    let now = now?;
    let kept = had.filter(|before| before.untouched(now, maximized));
    Some(match kept {
        Some(before) => Before { tiled, ..before },
        None => Before {
            outer: now,
            inner,
            maximized,
            normal,
            tiled,
        },
    })
}

/// The rectangle a maximized window goes back to when it is restored, where the system keeps one
/// (Windows). It is in the coordinates `GetWindowPlacement` uses, which `SetWindowPlacement`
/// takes back as they are, with the invisible outer sizing frame at the restored rectangle's
/// monitor DPI stripped when active so it matches [`outer`].
#[cfg(windows)]
pub(crate) fn normal_rect(window: &Window) -> Option<Rect> {
    let wp = placement(window)?;
    let r = wp.rcNormalPosition;
    (r.right > r.left && r.bottom > r.top).then(|| {
        let rect = Rect {
            x: r.left,
            y: r.top,
            w: (r.right - r.left) as u32,
            h: (r.bottom - r.top) as u32,
        };
        let (fx, fy) =
            crate::snap::outer_frame_insets_for_rect(window, [r.left, r.top, r.right, r.bottom]);
        if fx > 0 || fy > 0 {
            strip_frame(rect, fx, fy)
        } else {
            rect
        }
    })
}

/// Sets the rectangle a maximized window goes back to, leaving it maximized.
#[cfg(windows)]
fn set_normal_rect(window: &Window, normal: Rect) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_SHOWMAXIMIZED, SetWindowPlacement};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Some(mut wp) = placement(window) else {
        return;
    };
    let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) else {
        return;
    };
    let target = [
        normal.x,
        normal.y,
        normal.x.saturating_add(normal.w as i32),
        normal.y.saturating_add(normal.h as i32),
    ];
    let (fx, fy) = crate::snap::outer_frame_insets_for_rect(window, target);
    let normal = if fx > 0 || fy > 0 {
        add_frame(normal, fx, fy)
    } else {
        normal
    };
    wp.rcNormalPosition.left = normal.x;
    wp.rcNormalPosition.top = normal.y;
    wp.rcNormalPosition.right = normal.x.saturating_add(normal.w as i32);
    wp.rcNormalPosition.bottom = normal.y.saturating_add(normal.h as i32);
    wp.showCmd = SW_SHOWMAXIMIZED as _;
    // SAFETY: `wp` is a WINDOWPLACEMENT with its length set, from `GetWindowPlacement`; the
    // handle is this window's.
    unsafe { SetWindowPlacement(handle.hwnd.get() as _, &wp) };
}

#[cfg(windows)]
fn placement(
    window: &Window,
) -> Option<windows_sys::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowPlacement, WINDOWPLACEMENT};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let mut wp: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
    wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
    // SAFETY: `wp` is a WINDOWPLACEMENT with its length set; the handle is this window's.
    (unsafe { GetWindowPlacement(handle.hwnd.get() as _, &mut wp) } != 0).then_some(wp)
}

#[cfg(not(windows))]
pub(crate) fn normal_rect(_window: &Window) -> Option<Rect> {
    None
}

#[cfg(not(windows))]
fn set_normal_rect(_window: &Window, _normal: Rect) {}

#[cfg(target_os = "linux")]
fn is_wayland(window: &Window) -> bool {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    window
        .window_handle()
        .is_ok_and(|h| matches!(h.as_raw(), RawWindowHandle::Wayland(_)))
}

/// `$XDG_CURRENT_DESKTOP` lists KDE.
#[cfg(target_os = "linux")]
fn kde_session() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| lists_kde(&d))
}

/// `desktops` is a colon-separated `$XDG_CURRENT_DESKTOP`.
#[cfg(target_os = "linux")]
fn lists_kde(desktops: &str) -> bool {
    desktops.split(':').any(|d| d.eq_ignore_ascii_case("KDE"))
}

/// The KWin script that places the window of process `pid` at `rect`, in KWin's logical pixels,
/// kept inside the area the panels of the screen it lands on leave free (the window's own screen
/// when no screen holds the rectangle's centre). With `maximize` the window is maximized after
/// that, so the rectangle is the one it restores to.
#[cfg(target_os = "linux")]
fn kwin_script(pid: u32, rect: Rect, maximize: bool) -> String {
    let Rect { x, y, w, h } = rect;
    let then = if maximize {
        "\tw.setMaximize(true, true);\n"
    } else {
        ""
    };
    format!(
        "var list = workspace.windowList ? workspace.windowList() : workspace.clientList();\n\
         for (var i = 0; i < list.length; i++) {{\n\
         \tvar w = list[i];\n\
         \tif (w.pid !== {pid}) continue;\n\
         \tvar a = null, screens = workspace.screens || [];\n\
         \tfor (var s = 0; s < screens.length && !a; s++) {{\n\
         \t\tvar g = screens[s].geometry, cx = {x} + {w} / 2, cy = {y} + {h} / 2;\n\
         \t\tif (cx >= g.x && cx < g.x + g.width && cy >= g.y && cy < g.y + g.height)\n\
         \t\t\ta = workspace.clientArea(KWin.PlacementArea, screens[s], workspace.currentDesktop);\n\
         \t}}\n\
         \tif (!a) a = workspace.clientArea(KWin.PlacementArea, w);\n\
         \tvar left = Math.max({x}, a.x), top = Math.max({y}, a.y);\n\
         \tvar right = Math.min({x} + {w}, a.x + a.width), bottom = Math.min({y} + {h}, a.y + a.height);\n\
         \tif (right <= left || bottom <= top) {{ left = {x}; top = {y}; right = {x} + {w}; bottom = {y} + {h}; }}\n\
         \tw.setMaximize(false, false);\n\
         \tw.frameGeometry = {{x: left, y: top, width: right - left, height: bottom - top}};\n\
         {then}\
         }}\n"
    )
}

#[cfg(target_os = "linux")]
mod kwin {
    use super::{Rect, Window, kwin_script};

    /// Asks KWin, on a helper thread, to place the window, and to maximize it after that when
    /// `maximize`. KWin works in logical pixels.
    pub fn place(window: &Window, rect: Rect, maximize: bool) -> bool {
        let scale = window.scale_factor().max(0.1);
        let logical = |v: f64| (v / scale).round() as i32;
        let rect = Rect {
            x: logical(rect.x as f64),
            y: logical(rect.y as f64),
            w: logical(rect.w as f64).max(1) as u32,
            h: logical(rect.h as f64).max(1) as u32,
        };
        let pid = std::process::id();
        std::thread::Builder::new()
            .name("mdshared-place".into())
            .spawn(move || _ = run(pid, &kwin_script(pid, rect, maximize)))
            .is_ok()
    }

    /// Writes `script` to the runtime folder, has KWin load and run it, and removes it again.
    fn run(pid: u32, script: &str) -> Option<()> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from)?;
        let file = runtime.join(format!("mdshared-place-{pid}.js"));
        std::fs::write(&file, script).ok()?;
        let done = call(pid, &file);
        _ = std::fs::remove_file(&file);
        done
    }

    fn call(pid: u32, file: &std::path::Path) -> Option<()> {
        let bus = zbus::blocking::Connection::session().ok()?;
        let name = format!("mdshared-place-{pid}");
        let scripting = |method: &str, body: &(&str, &str)| {
            bus.call_method(
                Some("org.kde.KWin"),
                "/Scripting",
                Some("org.kde.kwin.Scripting"),
                method,
                body,
            )
        };
        let id: i32 = scripting("loadScript", &(file.to_str()?, &name))
            .ok()?
            .body()
            .deserialize()
            .ok()?;
        // The object of a loaded script is `/Scripting/Script<id>` in Plasma 6 and `/<id>` in 5.
        let run = |path: String| {
            bus.call_method(
                Some("org.kde.KWin"),
                path,
                Some("org.kde.kwin.Script"),
                "run",
                &(),
            )
        };
        let ran = run(format!("/Scripting/Script{id}")).or_else(|_| run(format!("/{id}")));
        _ = bus.call_method(
            Some("org.kde.KWin"),
            "/Scripting",
            Some("org.kde.kwin.Scripting"),
            "unloadScript",
            &(&name,),
        );
        ran.ok().map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_bar_and_the_dock_are_taken_off_in_pixels() {
        let whole = Rect {
            x: 0,
            y: 0,
            w: 2880,
            h: 1800,
        };
        // A 25 pt menu bar at the top and a 70 pt Dock at the bottom, on a Retina screen.
        let work = inset(whole, [0.0, 25.0, 0.0, 70.0], 2.0).unwrap();
        assert_eq!((work.x, work.y, work.w, work.h), (0, 50, 2880, 1610));
        // A Dock at the left of a second screen to the left of the first.
        let second = Rect {
            x: -1920,
            y: 0,
            w: 1920,
            h: 1080,
        };
        let work = inset(second, [64.0, 0.0, 0.0, 0.0], 1.0).unwrap();
        assert_eq!((work.x, work.w), (-1856, 1856));
        assert_eq!(inset(second, [0.0, 600.0, 0.0, 600.0], 1.0), None);
    }

    #[test]
    fn the_place_before_the_first_tiling_is_kept_until_the_user_moves_the_window() {
        let rect = |x, y, w, h| Rect { x, y, w, h };
        let (home, left, right) = (
            rect(200, 150, 1100, 700),
            rect(0, 0, 960, 1040),
            rect(960, 0, 960, 1040),
        );
        // Nothing remembered: where the window is now.
        let first = remember(None, Some(home), (1100, 700), false, None, left).unwrap();
        assert_eq!(
            (first.outer, first.tiled, first.maximized),
            (home, left, false)
        );
        // Tiled again while still where it was put: the first place stays, the target changes.
        let again = remember(Some(first), Some(left), (960, 1040), false, None, right).unwrap();
        assert_eq!(
            (again.outer, again.inner, again.tiled),
            (home, (1100, 700), right)
        );
        // The user moved it in between: that place is the one to go back to.
        let moved = rect(300, 40, 800, 600);
        let after = remember(Some(first), Some(moved), (800, 600), false, None, right).unwrap();
        assert_eq!((after.outer, after.tiled), (moved, right));
        // A desktop that does not tell the position: nothing to remember.
        assert_eq!(remember(Some(first), None, (1, 1), false, None, left), None);
        // A maximised window is remembered as that.
        assert!(
            remember(None, Some(home), (1, 1), true, None, left)
                .unwrap()
                .maximized
        );
    }

    #[test]
    fn the_normal_rectangle_of_a_maximized_window_survives_being_tiled_again() {
        let rect = |x, y, w, h| Rect { x, y, w, h };
        let (screen, normal) = (rect(0, 0, 3440, 1392), rect(100, 80, 900, 600));
        let (left, right) = (rect(0, 0, 1720, 1392), rect(1720, 0, 1720, 1392));
        // Maximized, then put on the left half: what it goes back to is kept with the rest.
        let first = remember(None, Some(screen), (3440, 1392), true, Some(normal), left).unwrap();
        assert_eq!((first.maximized, first.normal), (true, Some(normal)));
        // Tiled again while still where it was put: not maximized now, and the half it was put
        // at is not its normal rectangle; the first one stays.
        let again = remember(Some(first), Some(left), (1720, 1392), false, None, right).unwrap();
        assert_eq!((again.maximized, again.normal), (true, Some(normal)));
        // The user moved it in between: the new place is the one to go back to, with no normal
        // rectangle of a window that is not maximized.
        let moved = rect(300, 40, 800, 600);
        let after = remember(Some(first), Some(moved), (800, 600), false, None, right).unwrap();
        assert_eq!((after.maximized, after.normal), (false, None));
    }

    #[test]
    fn a_window_is_untouched_within_a_few_pixels_of_where_it_was_put() {
        let tiled = Rect {
            x: 0,
            y: 0,
            w: 960,
            h: 1040,
        };
        let before = remember(None, Some(tiled), (1, 1), false, None, tiled).unwrap();
        assert!(before.untouched(tiled, false));
        assert!(before.untouched(
            Rect {
                x: -3,
                h: 1037,
                ..tiled
            },
            false
        ));
        assert!(!before.untouched(Rect { x: 40, ..tiled }, false));
        assert!(!before.untouched(Rect { w: 900, ..tiled }, false));
        // Maximised since: the user's doing.
        assert!(!before.untouched(tiled, true));
    }

    #[test]
    fn halves_tile_the_area() {
        let area = Rect {
            x: -1920,
            y: 24,
            w: 1921,
            h: 1000,
        };
        let (left, right) = halves(area);
        assert_eq!(
            left,
            Rect {
                x: -1920,
                y: 24,
                w: 960,
                h: 1000
            }
        );
        assert_eq!(
            right,
            Rect {
                x: -960,
                y: 24,
                w: 961,
                h: 1000
            }
        );
        assert_eq!(left.x + left.w as i32, right.x);
        assert_eq!(left.w + right.w, area.w);
    }

    #[test]
    fn strip_frame_and_add_frame_round_trip_without_drift() {
        for rect in [
            Rect {
                x: 0,
                y: 0,
                w: 1200,
                h: 800,
            },
            Rect {
                x: -1920,
                y: 40,
                w: 960,
                h: 1040,
            },
            Rect {
                x: 100,
                y: 100,
                w: 400,
                h: 300,
            },
        ] {
            for (fx, fy) in [(0, 0), (8, 8), (12, 12), (16, 16)] {
                let outer = add_frame(rect, fx, fy);
                assert_eq!(outer.x, rect.x - fx);
                assert_eq!(outer.y, rect.y);
                assert_eq!(outer.w, rect.w + (fx as u32) * 2);
                assert_eq!(outer.h, rect.h + fy as u32);
                assert_eq!(strip_frame(outer, fx, fy), rect);
            }
        }
        // Negative insets are treated as zero and tiny rects stay at least 1x1.
        let tiny = Rect {
            x: 10,
            y: 20,
            w: 4,
            h: 3,
        };
        let stripped = strip_frame(tiny, 8, 8);
        assert!(stripped.w >= 1 && stripped.h >= 1);
        assert_eq!(add_frame(tiny, -5, -5), tiny);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_kwin_script_names_the_process_and_the_rectangle() {
        let script = kwin_script(
            4242,
            Rect {
                x: 10,
                y: -20,
                w: 800,
                h: 600,
            },
            false,
        );
        assert!(script.contains("w.pid !== 4242"), "{script}");
        assert!(script.contains("Math.max(10, a.x)") && script.contains("Math.max(-20, a.y)"));
        assert!(script.contains("Math.min(10 + 800, a.x + a.width)"));
        assert!(script.contains("w.setMaximize(false, false)"));
        assert!(script.contains("w.frameGeometry ="));
        assert!(script.contains("KWin.PlacementArea") && script.contains("screens[s].geometry"));
        assert_eq!(script.matches('{').count(), script.matches('}').count());
        assert!(!script.contains("setMaximize(true"), "{script}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_kwin_script_that_maximizes_does_it_after_the_rectangle_inside_the_window_loop() {
        let rect = Rect {
            x: 0,
            y: 0,
            w: 640,
            h: 480,
        };
        let script = kwin_script(7, rect, true);
        let unmax = script
            .find("w.setMaximize(false, false)")
            .expect("un-maximize");
        let geometry = script.find("w.frameGeometry =").expect("geometry");
        let max = script.find("w.setMaximize(true, true);").expect("maximize");
        assert!(unmax < geometry && geometry < max, "{script}");
        // In the loop's body, for the matching window only: before the loop's closing brace.
        let loop_end = script.rfind('}').unwrap();
        assert!(max < loop_end, "{script}");
        assert_eq!(script.matches('{').count(), script.matches('}').count());
        assert_eq!(script.matches("setMaximize").count(), 2);
        // Without the maximize the script is the same text less that one line.
        assert_eq!(
            script.replace("\tw.setMaximize(true, true);\n", ""),
            kwin_script(7, rect, false)
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_a_kde_desktop_is_taken_for_kde() {
        assert!(lists_kde("KDE") && lists_kde("ubuntu:kde"));
        assert!(!lists_kde("GNOME") && !lists_kde("X-KDE-Something") && !lists_kde(""));
    }
}

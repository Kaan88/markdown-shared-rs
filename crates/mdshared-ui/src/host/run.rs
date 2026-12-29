//! What the host does for one window during a call of the loop ([`Turn`]): it calls the
//! application and then does what was asked (shows the window, sets the cursor, asks for the
//! accessibility tree). The loop itself, which gives each window its turn, is `handler.rs`; the
//! entry points a turn is given are in `turn.rs`, the reduction of the window's events in
//! `reduce.rs`, the frame in `paint.rs`.

use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use mdshared_app::backdrop::Backdrop;
use winit::event_loop::ActiveEventLoop;
use winit::window::{ResizeDirection, Window};

use super::children::Children;
use super::cover::DeviceRect;
use super::cx::Cx;
use super::desk::Desk;
use super::frame::{Damage, let_go, let_go_frame, minimized, present, wants_frame};
use super::input::{clean_scale, logical};
#[cfg(test)]
pub(super) use super::paint::{begin_damage, draw_place_present, paint_regions};
use super::paint::{region_rect, under};
#[cfg(all(feature = "a11y", windows))]
use super::pane::Win;
use super::pane::{Fonts, Pane};
#[cfg(test)]
pub(super) use super::reduce::file_event;
use super::timers::NamedTimers;
use super::{App, Event, Proxy};
use crate::corners::Corners;
use crate::cursor::Cursor;
use crate::gfx::Rect;
use crate::{chrome, platform, snap, window};

/// The handle the layers' system side is made on: the `HWND` on Windows, the address of
/// winit's `NSView` on macOS.
#[cfg(all(feature = "layers", any(windows, target_os = "macos")))]
pub(super) fn layer_handle(w: &Window) -> Option<isize> {
    #[cfg(windows)]
    return hwnd(w);
    #[cfg(target_os = "macos")]
    {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match w.window_handle().ok()?.as_raw() {
            RawWindowHandle::AppKit(h) => Some(h.ns_view.as_ptr() as isize),
            _ => None,
        }
    }
}

#[cfg(windows)]
pub(super) fn hwnd(w: &Window) -> Option<isize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Runs `f`, the host's own show, hide, maximize or restore of the window, so that a window kept
/// in the background ([`Config::background`](super::Config::background)) is neither activated nor raised by it (Windows;
/// elsewhere, and out of the background, it only runs `f`).
pub(super) fn quietly<R>(background: bool, f: impl FnOnce() -> R) -> R {
    #[cfg(windows)]
    if background {
        return platform::background::quietly(f);
    }
    let _ = background;
    f()
}

/// [`quietly`] for what the host does to a window until it has been seen (`shown`: it has): one that
/// is not to have the keyboard from its first show ([`Config::activate`](super::Config::activate))
/// is not activated by it either, also when it opens maximized (Windows).
pub(super) fn opening<R>(w: &Window, c: &super::Config, shown: bool, f: impl FnOnce() -> R) -> R {
    #[cfg(windows)]
    if !shown
        && !c.activate
        && let Some(h) = hwnd(w)
    {
        return quietly(c.background, || {
            platform::background::without_activating(h, f)
        });
    }
    let _ = (w, shown);
    quietly(c.background, f)
}

/// Whether the person is working in this window: it, or a native child of it, has the keyboard.
pub(super) fn in_front(w: &Window) -> bool {
    #[cfg(windows)]
    return hwnd(w).is_some_and(platform::owner::in_front);
    #[cfg(not(windows))]
    w.has_focus()
}

/// The dark title-bar mode and the corners (Windows; nothing elsewhere).
pub(super) fn style(w: &Window, dark: bool, corners: Corners) {
    #[cfg(windows)]
    if let Some(h) = hwnd(w) {
        platform::style_window(h, dark);
        crate::corners::set_window_corners(h, corners);
    }
    #[cfg(not(windows))]
    let _ = (w, dark, corners);
}

/// Keeps the title-bar mode `dark`, which the application chose, on the window through the
/// system's settings changes (Windows, [`platform::title_theme`]; nothing elsewhere, where the
/// mode does not exist). When the window's procedure cannot be replaced the mode is not kept,
/// and lasts until the next settings change as it did before.
pub(super) fn keep_dark(w: &Window, dark: bool) {
    #[cfg(windows)]
    if let Some(h) = hwnd(w) {
        platform::title_theme::keep(h, dark);
    }
    #[cfg(not(windows))]
    let _ = (w, dark);
}

/// Puts the keeper of the title-bar mode in front of the window's procedure with no mode kept
/// yet, so that a later [`keep_dark`] only records the mode (Windows; nothing elsewhere). Called
/// when the window is made, before AccessKit subclasses it.
pub(super) fn watch_dark(w: &Window) {
    #[cfg(windows)]
    if let Some(h) = hwnd(w) {
        platform::title_theme::install(h);
    }
    #[cfg(not(windows))]
    let _ = w;
}

/// Whether a title-bar mode is kept on the window (Windows); true elsewhere, where there is no
/// mode to correct.
pub(super) fn dark_kept(w: &Window) -> bool {
    #[cfg(windows)]
    {
        hwnd(w).is_some_and(|h| platform::title_theme::kept(h).is_some())
    }
    #[cfg(not(windows))]
    {
        let _ = w;
        true
    }
}

/// Whether [`Cx::set_dark`](super::Cx::set_dark) sets the mode on the window: when it differs
/// from the one the host last set (`current`), and also at the first pin (`pinned` false), since
/// winit may have put the system's mode on an unpinned window at a settings change without the
/// host knowing, so `current` is not then what the window shows.
pub(super) fn must_style(current: bool, wanted: bool, pinned: bool) -> bool {
    current != wanted || !pinned
}

/// Queue the exposed area for the next draw and return it for an immediate present if
/// the visible client still matches the backing bitmap.
pub(super) fn released_cover_repaint<T>(
    children: &mut Children<T>,
    damage: &mut Damage,
    scale: f32,
    backed_client: impl FnOnce() -> Option<(u32, u32)>,
) -> Option<DeviceRect> {
    let area = children.take_cover_damage()?;
    damage.add(region_rect(area, scale));
    let (width, height) = backed_client()?;
    (area.2 <= width && area.3 <= height).then_some(area)
}

/// Fires the named timers of one turn: the names due when the turn began (earliest first, set
/// order at one instant), each only while it is still waiting and still due — a callback may
/// have cancelled or moved it. Anything set during the turn, even at `now`, is not in the
/// snapshot and waits for the next turn, so a callback that re-arms itself cannot spin the
/// loop. `fire` answers whether to go on (false stops, for an application that exited). True
/// when at least one timer fired.
pub(super) fn fire_due_timers(
    timers: &mut NamedTimers,
    now: Instant,
    mut fire: impl FnMut(&mut NamedTimers, &str) -> bool,
) -> bool {
    let mut fired = false;
    for name in timers.due_at(now) {
        if !timers.take_if_due(&name, now) {
            continue;
        }
        fired = true;
        if !fire(timers, &name) {
            break;
        }
    }
    fired
}

/// Whether the window can be hidden with `set_visible` and drawn again later. On Wayland a
/// window is a surface of its own and winit's `set_visible` is a no-op there, so hiding it
/// would only freeze it: [`Cx::hide_window`](super::cx::Cx::hide_window) does nothing and the
/// window keeps drawing.
pub(super) fn can_hide(w: &Window) -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        !matches!(
            w.window_handle().map(|h| h.as_raw()),
            Ok(RawWindowHandle::Wayland(_))
        )
    }
    #[cfg(any(not(unix), target_os = "macos"))]
    {
        let _ = w;
        true
    }
}

/// Whether the window is on X11 (XWayland included), where winit's `set_minimized(false)` asks
/// the window manager to activate the window (`_NET_ACTIVE_WINDOW`).
pub(super) fn on_x11(w: &Window) -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        matches!(
            w.window_handle().map(|h| h.as_raw()),
            Ok(RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_))
        )
    }
    #[cfg(any(not(unix), target_os = "macos"))]
    {
        let _ = w;
        false
    }
}

/// The in-client resize band for a restored window: `OUTSIDE_ONLY` when a Linux `client-margin`
/// shadow provides an active outer resize band (not while tiled on X11, where the margin stays
/// nonzero for child windows but the outer input band is zeroed), `TOP_ONLY` when Windows keeps
/// the invisible sizing frame on left, right and bottom, else `ALL`.
pub(super) fn resize_band(margin: u32, tiled: bool, outer_resize: bool) -> window::ResizeBand {
    if margin > 0 && !tiled {
        window::ResizeBand::OUTSIDE_ONLY
    } else if outer_resize {
        window::ResizeBand::TOP_ONLY
    } else {
        window::ResizeBand::ALL
    }
}

/// Maps winit's `WindowEvent::Moved` outer position to the visible client origin when the
/// invisible outer sizing frame is active on Windows (left inset `outer_insets.0`, top flush).
pub(super) fn moved_position(at: (i32, i32), outer_insets: (i32, i32)) -> (i32, i32) {
    (at.0.saturating_add(outer_insets.0.max(0)), at.1)
}

/// Whether high contrast is on, read where it is cheap: Windows (`SPI_GETHIGHCONTRAST`). Off
/// Windows the portal read can wait half a second, and the host shows no backdrop there to turn
/// off, so it is not read (the application reads it itself).
pub(super) fn read_high_contrast() -> bool {
    #[cfg(windows)]
    return platform::system_high_contrast();
    #[cfg(not(windows))]
    false
}

/// One window at work: its own state (`pane`), taken from the desk for as long as this lasts, and
/// what all windows share.
pub(super) struct Turn<'a, A: App> {
    pub(super) app: &'a mut A,
    pub(super) proxy: &'a Proxy<A::Message>,
    pub(super) gfx: &'a mut Fonts,
    /// The other windows, and what is asked of the host as a whole.
    pub(super) desk: &'a mut Desk,
    /// What a window is made with ([`Cx::open_window`]).
    pub(super) el: Option<&'a ActiveEventLoop>,
    pub(super) pane: &'a mut Pane,
}

impl<A: App> Turn<'_, A> {
    /// Calls the application with a [`Cx`], then does what it asked.
    pub(super) fn call(&mut self, now: Instant, f: impl FnOnce(&mut A, &mut Cx<'_, A::Message>)) {
        if self.closing() {
            return;
        }
        let win = &self.pane.win;
        let mut cx = Cx {
            window: &win.window,
            config: &self.pane.config,
            anim: &mut self.pane.anim,
            timers: &mut self.pane.timers,
            proxy: self.proxy,
            st: &mut self.pane.st,
            now,
            drawing: None,
            gfx: Some(&mut *self.gfx),
            desk: &mut *self.desk,
            el: self.el,
        };
        f(self.app, &mut cx);
        self.after();
    }

    /// After a call: the cursor, the snap rectangle, the accessibility tree. The tree waits for
    /// the frame when one is coming, so that it reads the layout that frame draws.
    pub(super) fn after(&mut self) {
        #[cfg(target_os = "macos")]
        if std::mem::take(&mut self.pane.st.menu_closed) {
            self.tell_lost(Instant::now());
        }
        self.sync_window();
        if std::mem::take(&mut self.pane.st.show) {
            self.show(Instant::now());
        }
        let frame_coming = wants_frame(self.pane.st.vis.hidden(), &self.pane.st.damage);
        if self.pane.st.touched && !frame_coming {
            self.refresh_tree(false);
        }
        self.release_unseen();
    }

    /// With [`Config::release_when_hidden`](super::Config::release_when_hidden), once the window is minimized or hidden by the
    /// application: the bitmap and the window's buffer become one pixel and the caches are
    /// emptied. The next frame, which is not drawn until the window is seen again, builds them
    /// and draws everything.
    fn release_unseen(&mut self) {
        if !self.pane.release.enabled() {
            return;
        }
        let win = &mut self.pane.win;
        let system = if self.pane.st.vis.hidden() {
            win.window.is_minimized()
        } else {
            None
        };
        if !self.pane.release.due(self.pane.st.vis, system) {
            return;
        }
        if self.desk.fonts_in_sight(self.pane.st.fonts) {
            // Another window draws with these caches: only the frame goes.
            let_go_frame(&mut win.bmp, &mut self.pane.st.damage);
        } else {
            let gfx = self.gfx.get(self.pane.st.fonts);
            let_go(&mut win.bmp, gfx, &mut self.pane.st.damage);
        }
        // A surface that will not shrink only keeps its size: the next present resizes it.
        let _ = win.surface.resize(NonZeroU32::MIN, NonZeroU32::MIN);
    }

    /// Shows a window the application hid: draw and present it while it is still hidden, then
    /// show it, then read the keyboard. Called from `after`, which the host runs after every
    /// call, so the draw happens before the window is on screen. A window shown this way is
    /// drawn as it will be when active, so the frosted chrome does not flip after the map.
    pub(super) fn show(&mut self, now: Instant) {
        if !self.pane.st.vis.app_hidden() {
            return;
        }
        self.pane.st.vis.set_app_hidden(false);
        self.pane.st.touched = true;
        if self.pane.st.vis.owner_gone() {
            // Its owner is hidden or minimized: it comes back on the screen with it.
            self.pane.put_away = true;
            return;
        }
        // In the background the system will not activate it: drawn as the keyboard says.
        self.reveal(now, !self.pane.st.background);
    }

    /// Draws the whole window and presents it to a window that is still hidden, then shows it
    /// and presents it again, so its client area is never seen undrawn. The first call (the
    /// launch) also builds the accessibility tree before showing. `assume_active` is true when
    /// reached from [`Cx::show_window`](super::cx::Cx::show_window): the window is drawn as the
    /// system will activate it, then the keyboard is read again and corrected. The launch path
    /// (`assume_active` false) keeps its old behaviour exactly: it draws as `focused` says and
    /// only sends `Focus(false)` when the system refuses the activation.
    pub(super) fn reveal(&mut self, now: Instant, assume_active: bool) {
        let first = !self.pane.st.shown;
        self.pane.st.shown = true;
        let was = self.pane.st.focused;
        let assumed = assume_active || was;
        self.pane.st.focused = assumed;
        // The shadow is attached as for an active window: drawn as this frame is.
        self.sync_shadow(assumed);
        self.pane.st.damage.all();
        self.frame(now);
        if self.closing() {
            // Asked before, or in the draw: it is not shown for a moment first.
            return;
        }
        if first {
            self.refresh_tree(true);
        }
        let window = &self.pane.win.window;
        opening(window, &self.pane.config, !first, || {
            window.set_visible(true)
        });
        self.pane.st.on_screen = true;
        // winit shows a window made without the keyboard without giving it one every time, not only
        // the first. Shown again by the application it is a window like any other. Before the
        // keyboard is read below.
        if cfg!(windows) && assume_active && !first && !self.pane.config.activate {
            self.activate();
        }
        self.present_all(now);
        let win = &self.pane.win;
        let has = win.window.has_focus();
        self.sync_shadow(has);
        if assume_active {
            self.pane.st.focused = has;
            if has != assumed {
                // The frame drew the other focus, and the chrome may look different by it.
                self.pane.st.damage.all();
            }
            if has != was {
                self.call(now, |app, cx| app.event(cx, Event::Focus(has)));
                if !has {
                    self.tell_lost(now);
                }
            }
        } else if self.pane.st.focused && !has {
            // The system refused the activation the first frame was drawn for.
            self.pane.st.focused = false;
            if self.pane.st.backdrop != Backdrop::Off {
                self.pane.st.damage.all();
            }
            self.call(now, |app, cx| app.event(cx, Event::Focus(false)));
            self.tell_lost(now);
        }
    }

    /// Tell the application once for each held press interrupted by focus loss or
    /// native menu tracking. Clear the set before calling the application again. The presses
    /// dropped on the shadow's margin are left alone: their releases may still come (X11's and
    /// Wayland's pointer grab outlives the keyboard), and must still be dropped. One that never
    /// comes is forgotten by the next press of its button that is passed on
    /// ([`Swallowed::drops`]).
    pub(super) fn tell_lost(&mut self, now: Instant) {
        for button in self.pane.held.take() {
            self.call(now, |app, cx| app.event(cx, Event::PressLost { button }));
        }
    }

    pub(super) fn has_child_focus_tracking(&self) -> bool {
        self.pane.st.children.any() || self.pane.child_focus.pending()
    }

    pub(super) fn update_focus(&mut self, now: Instant, focused: bool) {
        let changed = self.pane.st.focused != focused;
        self.pane.st.focused = focused;
        if focused {
            self.pane
                .anim
                .set_system_reduced(platform::motion_reduced());
            self.read_contrast(now, false);
        }
        if changed && self.pane.st.backdrop != Backdrop::Off {
            self.pane.st.damage.all();
        }
        if !focused {
            self.pane.cursor.forget();
        }
        // The shadow is lighter behind a window without the keyboard.
        self.sync_shadow(focused);
    }

    /// Brings the Linux shadow in line with the window (`active`: the window has the keyboard);
    /// when what it draws changed, everything is drawn again. Nothing without it.
    pub(super) fn sync_shadow(&mut self, active: bool) {
        let win = &mut self.pane.win;
        if win.shadow.update(&win.window, active) {
            self.pane.st.damage.all();
        }
    }

    pub(super) fn settle_child_focus(&mut self, now: Instant) {
        #[cfg(any(target_os = "macos", all(target_os = "linux", feature = "host-gtk")))]
        self.pane.st.children.forget_detached();
        if !self.has_child_focus_tracking() {
            return;
        }
        let winit_focus = || {
            (
                self.pane.st.children.focused(),
                self.pane.win.window.has_focus(),
            )
        };
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        let (child, parent) = self
            .pane
            .st
            .children
            .x11_focus()
            .unwrap_or_else(winit_focus);
        #[cfg(not(all(target_os = "linux", feature = "host-gtk")))]
        let (child, parent) = winit_focus();
        let changes =
            self.pane
                .child_focus
                .settle(child, parent, self.pane.st.focused, self.pane.st.mods);
        if let Some(mods) = changes.mods {
            self.pane.st.mods = mods;
            self.call(now, |app, cx| app.event(cx, Event::Modifiers(mods)));
        }
        if let Some(focused) = changes.focus {
            self.update_focus(now, focused);
            self.call(now, |app, cx| app.event(cx, Event::Focus(focused)));
            if !focused {
                self.tell_lost(now);
            }
        }
        if let Some(child) = changes.child {
            self.call(now, |app, cx| app.event(cx, Event::ChildFocus(child)));
        }
    }

    /// Released covers, cursor, snap rectangle and input method, after a call or a frame.
    pub(super) fn sync_window(&mut self) {
        self.repaint_released_covers();
        self.sync_cursor();
        let win = &self.pane.win;
        self.pane
            .st
            .ime
            .sync(&win.window, self.pane.st.scale, win.shadow.inset().m);
        if self.pane.snap_sent != Some(self.pane.st.snap) {
            self.pane.snap_sent = Some(self.pane.st.snap);
            snap::set_maximize_button_rect(&win.window, self.pane.st.snap);
        }
    }

    /// The parent present clipped out the cover window while it was visible. Restore that
    /// area from the current bitmap in the same turn as the release, and keep it in the
    /// damage in case the application has drawing to do there too.
    pub(super) fn repaint_released_covers(&mut self) {
        let area = released_cover_repaint(
            &mut self.pane.st.children,
            &mut self.pane.st.damage,
            self.pane.st.scale,
            || {
                if !self.pane.st.on_screen || self.pane.st.vis.hidden() {
                    return None;
                }
                let win = &self.pane.win;
                let client = win.content_size();
                (client == (win.bmp.width, win.bmp.height)).then_some(client)
            },
        );
        if let Some(area) = area {
            let win = &mut self.pane.win;
            let _ = present(
                &mut win.surface,
                &win.bmp,
                &[area],
                self.pane.frost.key(),
                &mut win.shadow,
                &under(&self.pane.st),
            );
        }
    }

    /// The resize cursor on the edge band, else the application's.
    fn sync_cursor(&mut self) {
        let win = &self.pane.win;
        let edge = self.edge(self.pane.pointer);
        let want = edge.map_or(self.pane.st.cursor, Cursor::of_resize);
        if let Some(icon) = self.pane.cursor.set(want) {
            win.window.set_cursor(icon);
        }
        // A raw cursor ([`Cx::set_raw_cursor`]) stands aside for the resize cursors. After
        // winit's cursor is set, which shows it at once: back from the band, the raw cursor
        // is shown last, with no move of winit's cursor over it.
        #[cfg(windows)]
        if let Some(h) = hwnd(&win.window) {
            crate::platform::raw_cursor::stand_aside(h, edge.is_some());
        }
    }

    /// The resize direction at `at` (logical px): only for a restored window drawn by us whose size
    /// may be changed, with the pointer seen, and not over the snap rectangle or a place the
    /// application keeps.
    pub(super) fn edge(&self, at: (f32, f32)) -> Option<ResizeDirection> {
        let fixed = !self.pane.st.resizable;
        if fixed || self.pane.st.maximized || chrome::NATIVE_FRAME || !self.pane.pointer_seen {
            return None;
        }
        let kept = |r: &Rect| r.contains(at.0, at.1);
        if self.pane.st.snap.as_ref().is_some_and(kept) || self.pane.st.no_resize.iter().any(kept) {
            return None;
        }
        resize_band(
            self.pane.st.margin,
            self.pane.st.tiled,
            self.pane.outer_resize,
        )
        .edge_at(at.0, at.1, self.pane.st.size.0, self.pane.st.size.1)
    }

    /// Asks the application for its nodes and gives the adapter what changed: only once an
    /// assistive technology has asked (Windows' adapter stays active from then on), unless `always` (once, before the window is shown, so the
    /// first request is served a real tree). Not asked, the tree is marked stale.
    #[cfg(all(feature = "a11y", windows))]
    pub(super) fn refresh_tree(&mut self, always: bool) {
        self.pane.st.touched = false;
        if self.closing() {
            return;
        }
        let win = &mut self.pane.win;
        let Ok(mut access) = self.pane.access.lock() else {
            return;
        };
        let access = &mut *access;
        let Win {
            window, adapter, ..
        } = win;
        let mut cx = Cx {
            window,
            config: &self.pane.config,
            anim: &mut self.pane.anim,
            timers: &mut self.pane.timers,
            proxy: self.proxy,
            st: &mut self.pane.st,
            now: Instant::now(),
            drawing: None,
            gfx: Some(&mut *self.gfx),
            desk: &mut *self.desk,
            // No window is made inside the adapter's update.
            el: None,
        };
        let app = &mut *self.app;
        let mut build = || {
            access.tree.begin();
            access.focus = app.accessibility(&mut cx, &mut access.tree);
            access.stale = false;
            access.tree.end(access.focus)
        };
        if always {
            let update = build();
            adapter.update_if_active(|| update);
        } else {
            let mut built = false;
            adapter.update_if_active(|| {
                built = true;
                build()
            });
            if !built {
                access.stale = true;
            }
        }
        // A redraw asked for while the nodes were built is the application's business; the
        // tree is not asked again for it.
        self.pane.st.touched = false;
    }

    /// No adapter here: the tree is not asked for.
    #[cfg(not(all(feature = "a11y", windows)))]
    pub(super) fn refresh_tree(&mut self, _always: bool) {
        self.pane.st.touched = false;
    }

    pub(super) fn read_window(&mut self) {
        self.pane.read_window();
    }

    /// Reads high contrast again; on a switch, turns the backdrop by it, redraws everything and
    /// tells the application. `colours`: the watch woke, which it also does when the contrast
    /// theme's colours change with the switch still on, so the application is told anyway.
    pub(super) fn read_contrast(&mut self, now: Instant, colours: bool) {
        let hc = read_high_contrast();
        if hc != self.pane.st.high_contrast || (colours && hc) {
            self.pane.st.high_contrast = hc;
            self.pane.st.damage.all();
            self.call(now, |app, cx| app.event(cx, Event::Contrast(hc)));
        }
    }

    /// Brings the backdrop in line with the application's wish, the contrast and the focus.
    /// True when the chrome turned frosted or flat: everything is drawn again.
    #[cfg(windows)]
    pub(super) fn sync_frost(&mut self) -> bool {
        let want =
            crate::tokens::allowed_backdrop(self.pane.st.backdrop, self.pane.st.high_contrast);
        if !self.pane.frost.concerns(want) {
            return false;
        }
        let win = &mut self.pane.win;
        let mut sys = crate::frost::WindowSystem(hwnd(&win.window));
        self.pane.frost.set_veil(self.pane.st.veil);
        let changed = self
            .pane
            .frost
            .sync(want, self.pane.st.focused, &self.pane.st.pal, &mut sys);
        if changed {
            // Every mark goes: the chrome puts its own back when it is drawn frosted.
            for px in win.bmp.pixels.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }
        changed
    }

    /// No backdrop off Windows: the frame is presented without alpha (stock softbuffer), so
    /// keyed-out chrome would be black. The chrome stays flat.
    #[cfg(not(windows))]
    pub(super) fn sync_frost(&mut self) -> bool {
        false
    }
}

#[cfg(windows)]
pub(super) fn windows_attributes(
    attrs: winit::window::WindowAttributes,
    config: &super::Config,
) -> winit::window::WindowAttributes {
    use winit::platform::windows::WindowAttributesExtWindows;
    attrs
        .with_undecorated_shadow(true)
        .with_drag_and_drop(config.winit_drop_target)
}

impl Pane {
    /// The window's size, scale and state as the window says them now.
    pub(super) fn read_window(&mut self) {
        let win = &self.win;
        let w = &win.window;
        self.st.scale = clean_scale(w.scale_factor());
        let surface = w.inner_size();
        self.surface_read = (surface.width, surface.height);
        // The content's size: what the application lays out in, the shadow's margin left out.
        let (sw, sh) = win.content_size();
        self.st.margin = win.shadow.inset().m;
        self.st.tiled = win.shadow.tiled();
        if self
            .st
            .vis
            .set_minimized(minimized((sw, sh), w.is_minimized()))
        {
            // Seen again after being minimized.
            self.st.damage.all();
        }
        if sw > 0 && sh > 0 {
            self.st.size = logical(f64::from(sw), f64::from(sh), self.st.scale);
        }
        self.st.maximized = w.is_maximized();
        if let Some(mhz) = w
            .current_monitor()
            .and_then(|m| m.refresh_rate_millihertz())
            .filter(|&r| r > 0)
        {
            self.anim
                .set_frame_interval(Duration::from_secs_f64(1000.0 / f64::from(mhz)));
        }
    }
}

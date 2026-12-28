//! What the host does for one window during a call of the loop: it reduces the window's events,
//! calls the application, draws the damage and presents it ([`Turn`]). The loop itself, which
//! gives each window its turn, is `handler.rs`; the entry points a turn is given are in
//! `turn.rs`.

use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use mdshared_app::backdrop::Backdrop;
use mdshared_text::Bitmap;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::{ResizeDirection, Window};

use super::children::{Children, Plan};
use super::cover::DeviceRect;
use super::cx::{Cx, Shared};
use super::desk::Desk;
use super::file_drop::read_point;
use super::frame::{Damage, DevBox, let_go, let_go_frame, minimized, present, wants_frame};
use super::input::{button, clean_scale, click_slop, count_press, key, logical, moved, wheel};
use super::pane::{Fonts, Pane, Win};
use super::presents::{Presents, Sent};
use super::timers::NamedTimers;
use super::{App, Button, Event, Proxy};
use crate::anim::Animator;
use crate::corners::Corners;
use crate::cursor::Cursor;
use crate::gfx::{Gfx, Painter, Rect};
use crate::keys::Mods;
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

/// `d` (device px, x0, y0, x1, y1) as a rectangle in logical px at `scale`.
fn region_rect(d: (u32, u32, u32, u32), scale: f32) -> Rect {
    Rect::new(
        d.0 as f32 / scale,
        d.1 as f32 / scale,
        (d.2 - d.0) as f32 / scale,
        (d.3 - d.1) as f32 / scale,
    )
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

/// Paints `pieces` (device px) into `bmp`, one call each, with the painter clipped to that
/// piece: the loop [`Host::frame`] runs for an application that draws regions. `draw` is given
/// the painter, the animator, the piece in logical px and its device clip. The animator's group
/// is reset before each call, as `begin_frame` does for the one-call frame, so a group set in
/// one region's draw does not leak into the next.
#[allow(clippy::too_many_arguments)] // a drawing loop: bitmap, animator, timers and pieces
pub(super) fn paint_regions(
    bmp: &mut Bitmap,
    gfx: &mut Gfx,
    anim: &mut Animator,
    timers: &mut NamedTimers,
    key: Option<crate::frost::Key>,
    scale: f32,
    pieces: &[(u32, u32, u32, u32)],
    mut draw: impl FnMut(&mut Painter, &mut Animator, &mut NamedTimers, Rect, (i32, i32, i32, i32)),
) {
    for &dev in pieces {
        let clip = (dev.0 as i32, dev.1 as i32, dev.2 as i32, dev.3 as i32);
        let region = region_rect(dev, scale);
        anim.ungroup();
        let mut p = Painter::new(bmp, gfx, scale);
        p.set_frost_key(key);
        p.clip(region);
        draw(&mut p, anim, timers, region, clip);
    }
}

/// Numbers a draw request even if it clips away, so a caller waiting for it gets a report.
/// An expose with no draw request can repeat the bitmap without taking a new number.
pub(super) fn begin_damage(presents: &mut Presents, damage: &Damage) -> Option<u64> {
    (!damage.is_empty()).then(|| presents.begin())
}

/// One frame's order: draw every damage piece, work out the children's changes (`plan`), put
/// this frame's pixels for what those changes uncover and cover on screen (`reveal`, only when
/// the plan has any), move the children (`place`), then present the damage as always.
///
/// The native commits stay outside all damage callbacks. Why the reveal comes before the move,
/// and why the move still comes before the present: the window's present clips its children
/// out, so it can write neither under a child that is still in place (a leaving child's old
/// rectangle, before the move) nor under one that has arrived (an entering child's new
/// rectangle, after it). Presenting first would leave the leaving child's rectangle stale;
/// presenting after the move, as before this step was added, leaves the entering child's
/// rectangle stale and puts the leaving child's rectangle on screen only after the move, and
/// the compositor can show a frame in between. The reveal writes both rectangles before the
/// move ([`Children::reveal`](super::children::Children::reveal)); the present after it is
/// unchanged. A frame whose plan reveals nothing runs exactly draw, place, present. What
/// `present` answers is what this answers, so the host can report how the present went.
pub(super) fn draw_place_present<S, R>(
    state: &mut S,
    bmp: &mut Bitmap,
    draw: impl FnOnce(&mut S, &mut Bitmap),
    plan: impl FnOnce(&mut S) -> Plan,
    reveal: impl FnOnce(&S, &Plan, &Bitmap),
    place: impl FnOnce(&mut S, Plan),
    present: impl FnOnce(&S, &Bitmap) -> R,
) -> R {
    draw(state, bmp);
    let plan = plan(state);
    if !plan.reveal.is_empty() {
        reveal(state, &plan, bmp);
    }
    place(state, plan);
    present(state, bmp)
}

/// What a present lays under the frame's pixels over a slot (`frame::Under`): the content of
/// the window's layers on Linux's pixel route, nothing elsewhere and in a window without layers.
fn under(st: &Shared) -> impl Fn(&Bitmap, &mut [u32], usize, usize, DevBox) + '_ {
    move |bmp, dst, stride, m, r| {
        #[cfg(all(feature = "layers", target_os = "linux"))]
        if let Some(layers) = st.layers.as_ref() {
            layers.lay(bmp, dst, stride, m, r);
        }
        #[cfg(not(all(feature = "layers", target_os = "linux")))]
        let _ = (st, bmp, dst, stride, m, r);
    }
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
        if first {
            self.refresh_tree(true);
        }
        let window = &self.pane.win.window;
        quietly(self.pane.st.background, || window.set_visible(true));
        self.pane.st.on_screen = true;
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

    fn has_child_focus_tracking(&self) -> bool {
        self.pane.st.children.any() || self.pane.child_focus.pending()
    }

    fn update_focus(&mut self, now: Instant, focused: bool) {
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
    fn sync_shadow(&mut self, active: bool) {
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
    fn sync_window(&mut self) {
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
    fn edge(&self, at: (f32, f32)) -> Option<ResizeDirection> {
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

    fn read_window(&mut self) {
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
    fn sync_frost(&mut self) -> bool {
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
    fn sync_frost(&mut self) -> bool {
        false
    }

    /// Draws the damage and presents it. Nothing while the window cannot be seen: the damage
    /// waits.
    fn frame(&mut self, now: Instant) {
        if self.pane.st.vis.hidden() {
            return;
        }
        // A held layer frame ([`Cx::hold_layers`]) is the last one drawn until it is committed:
        // the damage waits, so the frame that follows is laid out at the size of its own time.
        // One whose time has come is committed here too (a redraw the system asks for inside
        // its sizing loop comes before the loop's own deadline would).
        #[cfg(all(feature = "layers", windows))]
        {
            let _ = self.release_due_layers(now);
            if self.layers_held() {
                return;
            }
            // A hold asked in a draw is that frame's alone: nothing left over from before.
            if let Some(layers) = self.pane.st.layers.as_mut() {
                layers.drop_hold();
            }
        }
        let win = &mut self.pane.win;
        let s = win.content_size();
        let (w, h) = (s.0.max(1), s.1.max(1));
        if win.bmp.width != w || win.bmp.height != h {
            self.pane.st.children.cancel_covers();
            let _ = self.pane.st.children.take_cover_damage();
            win.bmp = Bitmap::new(w, h);
            self.pane.st.damage.all();
        }
        if self.sync_frost() {
            self.pane.st.damage.all();
        }
        let scale = self.pane.st.scale;
        let damage = self.pane.st.damage.take();
        let Some(id) = begin_damage(&mut self.pane.st.presents, &damage) else {
            return;
        };
        let Some(union) = damage.device(scale, w, h) else {
            // The damage fell wholly outside the window: nothing is drawn or presented, but
            // `after` kept the tree for one, so it is built now. The frame still has its number
            // and says it presented nothing, so a caller waiting on it is not left waiting.
            self.report(id, Sent::Nothing, None, false, now);
            if self.pane.st.touched {
                self.refresh_tree(false);
            }
            return;
        };
        let pieces = if damage.collects() {
            damage.pieces(scale, w, h)
        } else {
            Vec::new()
        };
        // One call per rectangle only when the application asked for it and there is more than
        // one; otherwise the old one-call frame with the union, unchanged.
        let regioned = pieces.len() > 1;
        self.pane.st.animated.reset();
        let win = &mut self.pane.win;
        let Win {
            window,
            bmp,
            surface,
            shadow,
            ..
        } = win;
        let (app, gfx, anim, timers, proxy) = (
            &mut *self.app,
            self.gfx.get(self.pane.st.fonts),
            &mut self.pane.anim,
            &mut self.pane.timers,
            self.proxy,
        );
        let desk = &mut *self.desk;
        let config = &self.pane.config;
        let key = self.pane.frost.key().copied();
        // Where the content lies in the surface, for the X11 children's offset and clip.
        let (margin, radius) = shadow.clip();
        let presented: &[(u32, u32, u32, u32)] = if regioned { &pieces } else { &[union] };
        let revealed = std::cell::Cell::new(None);
        // macOS: the frame's draw (where the application may size its content), the present
        // (whose own transaction nests in this one) and the layers' work below are one Core
        // Animation change, so a slot moves and resizes with the window's pixels.
        #[cfg(all(feature = "layers", target_os = "macos"))]
        let transaction = self
            .pane
            .st
            .layers
            .as_ref()
            .map(|_| crate::platform::layers::Transaction::begin());
        let sent = draw_place_present(
            &mut self.pane.st,
            bmp,
            |st, bmp| {
                anim.begin_frame(now);
                if regioned {
                    paint_regions(
                        bmp,
                        gfx,
                        anim,
                        timers,
                        key,
                        scale,
                        presented,
                        |p, anim, timers, region, clip| {
                            #[cfg(feature = "layers")]
                            super::layers::layer_painter(p, st.layers.is_some(), key.is_some());
                            let mut cx = Cx {
                                window,
                                config,
                                anim,
                                timers,
                                proxy,
                                st,
                                now,
                                drawing: Some((clip, key.is_some())),
                                gfx: None,
                                desk: &mut *desk,
                                el: None,
                            };
                            app.draw(&mut cx, p, region);
                        },
                    );
                } else {
                    let clip = (
                        union.0 as i32,
                        union.1 as i32,
                        union.2 as i32,
                        union.3 as i32,
                    );
                    let damage = region_rect(union, scale);
                    let mut p = Painter::new(bmp, gfx, scale);
                    p.set_frost_key(key);
                    p.clip(damage);
                    #[cfg(feature = "layers")]
                    super::layers::layer_painter(&mut p, st.layers.is_some(), key.is_some());
                    let mut cx = Cx {
                        window,
                        config,
                        anim,
                        timers,
                        proxy,
                        st,
                        now,
                        drawing: Some((clip, key.is_some())),
                        gfx: None,
                        desk: &mut *desk,
                        el: None,
                    };
                    app.draw(&mut cx, &mut p, damage);
                }
                st.deadlines.anim = anim.end_frame();
            },
            |st| {
                st.children.set_surface(margin, (w, h), radius);
                let plan = st.children.plan(scale, (w, h));
                if plan.has_covers() || st.children.cover_deadline().is_some() {
                    st.children.prepare_covers(&plan);
                }
                plan
            },
            |st, plan, bmp| revealed.set(st.children.reveal(plan, bmp, key.as_ref())),
            |st, plan| st.children.apply_plan(plan),
            |st, bmp| {
                // What other presents laid since the last frame (an expose, a released cover,
                // the content alone) is not this frame's: its figures start here.
                #[cfg(all(feature = "layers", target_os = "linux"))]
                if let Some(layers) = st.layers.as_ref() {
                    layers.forget_laid();
                }
                present(surface, bmp, presented, key.as_ref(), shadow, &under(st))
            },
        );
        // Right after the frame's pixels went to the window: the layers move and the front
        // surface takes this frame's pixels over them, in one composition change.
        #[cfg(all(feature = "layers", any(windows, target_os = "macos")))]
        self.layers_after_present(id, presented, key.is_some(), &sent);
        #[cfg(all(feature = "layers", target_os = "macos"))]
        drop(transaction);
        // Linux: the content was laid under the frame in the present itself; the books take
        // this frame's slots as shown.
        #[cfg(all(feature = "layers", target_os = "linux"))]
        self.layers_after_frame(id, presented, &sent);
        self.sync_window();
        // Asked for before the frame (and kept for it by `after`), or said during it: the tree
        // reads the layout just drawn. A redraw asked for while drawing does not count.
        if self.pane.st.touched {
            self.refresh_tree(false);
        }
        self.report(id, sent, revealed.get(), false, now);
    }

    /// Brings the composition layers up to the frame just presented
    /// ([`Layers::after_present`](super::layers::Layers)): nothing without
    /// [`Config::layers`](super::Config::layers), and nothing for a frame that presented nothing. What the layers ask
    /// to have drawn again is added to the damage, and a reset of their system side is kept
    /// for the end of the turn, when the application is told. `keyed` is true while a backdrop
    /// key is in force, which keeps the front surface to the slots.
    #[cfg(all(feature = "layers", any(windows, target_os = "macos")))]
    fn layers_after_present(
        &mut self,
        frame: u64,
        presented: &[(u32, u32, u32, u32)],
        keyed: bool,
        sent: &Sent,
    ) {
        let win = &self.pane.win;
        let Some(layers) = self.pane.st.layers.as_mut() else {
            return;
        };
        let h = layer_handle(&win.window);
        let Some(h) = h.filter(|_| *sent != Sent::Nothing) else {
            // A hold asked in this frame's draw is this frame's or nothing.
            layers.drop_hold();
            return;
        };
        // On macOS the window's pixels and the layers are one transaction: a frame at a new
        // size needs no whole frame on the front.
        let whole_ok = !keyed && cfg!(windows);
        let after = layers.after_present(h, frame, &win.bmp, presented, whole_ok);
        let held = layers.held_until();
        let scale = self.pane.st.scale;
        for r in after.redraw {
            self.pane.st.damage.add(region_rect(r, scale));
        }
        if after.reset {
            self.pane.st.layers_reset = true;
            self.pane.st.damage.all();
        }
        // Only Windows holds ([`Cx::hold_layers`]).
        #[cfg(windows)]
        if let Some(until) = held {
            self.arm_hold_timer(until);
        }
        #[cfg(not(windows))]
        let _ = held;
    }

    /// Sets a system timer for a held layer frame's instant (`platform::hold_timer`): it is
    /// dispatched inside the system's modal loops too, where `about_to_wait` and its
    /// deadline do not come while the pointer is still (a border drag).
    #[cfg(all(feature = "layers", windows))]
    pub(super) fn arm_hold_timer(&self, until: Instant) {
        let Some(h) = hwnd(&self.pane.win.window) else {
            return;
        };
        let proxy = self.proxy.0.clone();
        let wake: std::rc::Rc<dyn Fn()> = std::rc::Rc::new(move || {
            let _ = proxy.send_event(super::Wake::LayersDue);
        });
        // A millisecond more: the system's timer may come a little before the instant.
        let after = until.saturating_duration_since(Instant::now()) + Duration::from_millis(1);
        platform::hold_timer::arm(h, after, wake);
    }

    /// Asks winit for a redraw when there is damage to draw, none is asked for yet, and no
    /// layer frame is held.
    pub(super) fn ask_frame(&mut self) {
        #[cfg(all(feature = "layers", windows))]
        let held = self.layers_held();
        #[cfg(not(all(feature = "layers", windows)))]
        let held = false;
        if wants_frame(self.pane.st.vis.hidden(), &self.pane.st.damage)
            && !self.pane.requested
            && !held
        {
            self.pane.requested = true;
            self.pane.win.window.request_redraw();
        }
    }

    /// Whether a layer frame is held ([`Cx::hold_layers`]): no frame is drawn meanwhile.
    #[cfg(all(feature = "layers", windows))]
    fn layers_held(&self) -> bool {
        self.pane
            .st
            .layers
            .as_ref()
            .is_some_and(|l| l.held_until().is_some())
    }

    /// Commits a held layer frame ([`Cx::hold_layers`]) whose instant has come, and answers
    /// the instant of the one still held, if any. A failed commit has the system's side let go
    /// of and the whole window drawn again; the application is told at the end of the next
    /// turn, which that redraw brings.
    #[cfg(all(feature = "layers", windows))]
    pub(super) fn release_due_layers(&mut self, now: Instant) -> Option<Instant> {
        let win = &self.pane.win;
        let layers = self.pane.st.layers.as_mut()?;
        if layers.due(now) {
            let size = win.window.inner_size();
            let window = hwnd(&win.window).map(|h| (h, (size.width, size.height)));
            if layers.release(window).is_err() {
                self.pane.st.layers_reset = true;
                self.pane.st.damage.all();
            }
        }
        self.pane.st.layers.as_ref()?.held_until()
    }

    /// Linux's pixel route after a frame: the books take its slots as shown, and a slot that
    /// moved or changed ground where the frame did not draw it is drawn again.
    #[cfg(all(feature = "layers", target_os = "linux"))]
    fn layers_after_frame(&mut self, frame: u64, presented: &[(u32, u32, u32, u32)], sent: &Sent) {
        let win = &self.pane.win;
        let Some(layers) = self.pane.st.layers.as_mut() else {
            return;
        };
        if *sent == Sent::Nothing {
            return;
        }
        let redraw = layers.after_frame(frame, &win.bmp, presented);
        let scale = self.pane.st.scale;
        for r in redraw {
            self.pane.st.damage.add(region_rect(r, scale));
        }
    }

    /// Linux's pixel route: presents what changed in the layers' content since the last turn,
    /// laid under the frame the window already has, without asking the application to draw.
    /// Nothing while the window cannot be seen (the change waits for the next frame), and
    /// nothing from a bitmap of another size than the window's content (a resize whose frame
    /// is not drawn yet, a bitmap let go of): the changes are dropped and the whole frame that
    /// is asked for lays every content.
    #[cfg(all(feature = "layers", target_os = "linux"))]
    pub(super) fn present_layers(&mut self) {
        if self.pane.st.vis.hidden() {
            return;
        }
        let win = &mut self.pane.win;
        let Some(layers) = self.pane.st.layers.as_mut() else {
            return;
        };
        let size = (win.bmp.width, win.bmp.height);
        let content = win.content_size();
        let window = (content.0.max(1), content.1.max(1));
        let rects = layers.take_changes(size, window);
        if size != window {
            // The frame that reallocates the bitmap draws everything (`frame`).
            self.pane.st.damage.all();
            return;
        }
        if rects.is_empty() {
            return;
        }
        let layers = &*layers;
        let _ = present(
            &mut win.surface,
            &win.bmp,
            &rects,
            None,
            &mut win.shadow,
            &|bmp, dst, stride, m, r| {
                layers.lay(bmp, dst, stride, m, r);
            },
        );
        // Not a frame: what it laid is not in the next frame's figures.
        layers.forget_laid();
    }

    /// Records how frame `id`'s present went and tells the application
    /// ([`App::presented`]), after everything else the frame did, so a redraw it asks for here
    /// comes in the next frame. `repeat` is true for the same pixels presented again.
    fn report(&mut self, id: u64, sent: Sent, reveal: Option<bool>, repeat: bool, now: Instant) {
        let on_screen = self.pane.st.on_screen;
        self.pane.st.children.parent_presented(&sent, on_screen);
        let report =
            self.pane
                .st
                .presents
                .finish(id, sent, reveal, on_screen, repeat, Instant::now());
        self.call(now, |app, cx| app.presented(cx, &report));
    }

    /// Presents the whole bitmap again, as it is, and reports it as a repeat of the last frame.
    fn present_all(&mut self, now: Instant) {
        let key = self.pane.frost.key().copied();
        let win = &mut self.pane.win;
        let (w, h) = (win.bmp.width, win.bmp.height);
        let sent = present(
            &mut win.surface,
            &win.bmp,
            &[(0, 0, w, h)],
            key.as_ref(),
            &mut win.shadow,
            &under(&self.pane.st),
        );
        let id = self.pane.st.presents.drawn();
        self.report(id, sent, None, true, now);
    }

    /// winit's event as the toolkit's, after what the host does with it itself. `None` when
    /// the application is not told.
    pub(super) fn reduce(&mut self, now: Instant, event: WindowEvent) -> Option<Event> {
        let window = self.pane.win.window.clone();
        self.pane.st.children.cover_window_event(&event);
        let scale = self.pane.st.scale;
        if self.pane.child_focus.flush_before_input()
            && matches!(
                event,
                WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::KeyboardInput { .. }
            )
        {
            self.settle_child_focus(now);
        }
        Some(match event {
            WindowEvent::CloseRequested => Event::CloseRequested,
            WindowEvent::RedrawRequested => {
                // A size taken without a `Resized` (winit on Wayland applies
                // `request_inner_size` at once and says nothing): handled as one, and the
                // application told, before this frame lays out in the old size.
                let surface = window.inner_size();
                if super::resize::unreported(
                    self.pane.surface_read,
                    (surface.width, surface.height),
                ) && let Some(ev) = self.reduce(now, WindowEvent::Resized(surface))
                {
                    self.call(now, |app, cx| app.event(cx, ev));
                }
                // One the loop did not ask for is the system's: the window needs all its
                // pixels again, from the bitmap (mdview's rule), after drawing any damage.
                let expose = !std::mem::take(&mut self.pane.requested);
                if self.pane.st.vis.hidden() {
                    return None;
                }
                let content = self.pane.win.content_size();
                let bmp = (self.pane.win.bmp.width, self.pane.win.bmp.height);
                if expose && bmp != content {
                    self.pane.st.damage.all();
                }
                self.frame(now);
                if expose {
                    self.present_all(now);
                }
                // winit 0.30 on Windows keeps back every event that arrives while the
                // application handles `RedrawRequested` and hands it over only with the next
                // event of another kind. A size the window took during the frame (a
                // `request_inner_size` from `draw` or `presented`) is such an event: its
                // `Resized` would wait, and the window stay at the old layout, until something
                // else woke the loop. One empty wake turns the loop and brings it.
                #[cfg(windows)]
                {
                    let surface = window.inner_size();
                    if super::resize::unreported(
                        self.pane.surface_read,
                        (surface.width, surface.height),
                    ) {
                        let _ = self.proxy.0.send_event(super::Wake::Turn);
                    }
                }
                return None;
            }
            WindowEvent::Resized(_) => {
                // A maximize, a restore or a tile arrives as a resize: the margin first, so the
                // size read next is the content's.
                self.sync_shadow(self.pane.st.focused);
                self.read_window();
                #[cfg(target_os = "macos")]
                self.pane.st.children.resize_appkit();
                if self.pane.st.vis.hidden() {
                    // Minimized or covered: nothing to lay out, and the size kept is the last
                    // real one. A tree kept for a frame that will not come now is built at
                    // once. A window the application hid is not OS-hidden: its new size is
                    // still delivered, so it can lay out while away.
                    let tell = self.pane.st.vis.app_hidden() && !self.pane.st.vis.os_hidden();
                    self.after();
                    if tell {
                        let (w, h) = self.pane.st.size;
                        return Some(Event::Resize { w, h });
                    }
                    return None;
                }
                self.pane.st.damage.all();
                // Bounds may have moved with the layout: the tree is asked again.
                self.pane.st.touched = true;
                let (w, h) = self.pane.st.size;
                Event::Resize { w, h }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.sync_shadow(self.pane.st.focused);
                self.read_window();
                self.pane.st.damage.all();
                self.pane.st.children.rescale();
                // The snap rectangle is sent in device px: again at the new scale; and the
                // accessibility tree's bounds are device px too.
                self.pane.snap_sent = None;
                self.pane.st.touched = true;
                Event::Scale(self.pane.st.scale)
            }
            WindowEvent::Moved(at) => {
                #[cfg(windows)]
                let insets = snap::outer_frame_insets(&window, true);
                #[cfg(not(windows))]
                let insets = (0, 0);
                let pos = moved_position((at.x, at.y), insets);
                return moved(pos, scale, window.is_minimized() == Some(true));
            }
            WindowEvent::ThemeChanged(t) => {
                self.read_contrast(now, false);
                Event::Theme {
                    dark: t == winit::window::Theme::Dark,
                }
            }
            WindowEvent::Occluded(occluded) => {
                if self.pane.st.vis.set_occluded(occluded) {
                    self.pane.st.damage.all();
                }
                // Hidden now, a tree kept for a frame is built at once.
                self.after();
                return None;
            }
            WindowEvent::Focused(focused) => {
                #[cfg(all(target_os = "linux", feature = "host-gtk"))]
                let focused = if !self.has_child_focus_tracking()
                    && let Some(active) = self
                        .pane
                        .st
                        .children
                        .menu_server()
                        .and_then(|s| s.host_has_focus())
                {
                    // A GTK seat grab sends winit a FocusOut/FocusIn pair while X
                    // still directs keyboard input to the very same host window.
                    if active == self.pane.st.focused {
                        return None;
                    }
                    active
                } else {
                    focused
                };
                if self.has_child_focus_tracking() {
                    if !focused {
                        // winit can call us inside WM_KILLFOCUS, before its new owner has focus.
                        self.pane.child_focus.losing();
                        return None;
                    }
                    let regained = self.pane.child_focus.gained(self.pane.st.focused);
                    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
                    let regained = regained || (self.desk.gtk && self.pane.st.focused);
                    if regained {
                        self.settle_child_focus(now);
                        return None;
                    }
                }
                self.update_focus(now, focused);
                Event::Focus(focused)
            }
            WindowEvent::ModifiersChanged(m) => {
                let mods = Mods::from_winit(m.state());
                if self.has_child_focus_tracking() && self.pane.child_focus.modifiers(mods) {
                    return None;
                }
                self.pane.st.mods = mods;
                Event::Modifiers(mods)
            }
            WindowEvent::CursorMoved { position, .. } => {
                let size = window.inner_size();
                let (inset, surface) = (self.pane.win.shadow.inset(), (size.width, size.height));
                // On the shadow's margin, past the resize band: the window is not there (the
                // compositor lets such presses through to what is behind). A drag keeps going.
                // Moving out onto it is leaving the window, for hover states.
                let out = !self.pane.held.any()
                    && !inset.takes_input(position.x, position.y, surface, scale);
                let was_out = std::mem::replace(&mut self.pane.pointer_out, out);
                if out {
                    if !was_out && self.pane.pointer_seen {
                        self.pane.pointer_seen = false;
                        self.pane.cursor.forget();
                        return Some(Event::PointerLeave);
                    }
                    return None;
                }
                self.pane.pointer = inset.pointer(position.x, position.y, scale);
                self.pane.pointer_seen = true;
                let (x, y) = self.pane.pointer;
                Event::PointerMove { x, y }
            }
            WindowEvent::CursorLeft { .. } => {
                self.pane.pointer_seen = false;
                if std::mem::take(&mut self.pane.pointer_out) {
                    // Moving onto the margin already said PointerLeave.
                    return None;
                }
                self.pane.cursor.forget();
                Event::PointerLeave
            }
            // A press on the margin, or the release of one ([`Swallowed::drops`]). A press
            // passed on (an edge resize included) forgets a dropped press of its button. A
            // button the toolkit has no name for goes on to the next arm, which drops it.
            WindowEvent::MouseInput {
                state, button: b, ..
            } if button(b).is_some_and(|b| {
                self.pane
                    .swallowed
                    .drops(self.pane.pointer_out, state.is_pressed(), b)
            }) =>
            {
                return None;
            }
            WindowEvent::MouseWheel { .. } if self.pane.pointer_out => return None,
            WindowEvent::MouseInput {
                state, button: b, ..
            } => {
                let b = button(b)?;
                let (x, y) = self.pane.pointer;
                match state {
                    ElementState::Pressed => {
                        if b == Button::Left
                            && let Some(dir) = self.edge(self.pane.pointer)
                        {
                            let _ = window.drag_resize_window(dir);
                            return None;
                        }
                        let slop = click_slop(self.pane.double_click_size, scale);
                        let clicks = count_press(
                            &mut self.pane.clicks,
                            &mut self.pane.st.forget_click,
                            now,
                            (x, y),
                            b,
                            self.pane.double_click,
                            slop,
                        );
                        self.pane.held.press(b);
                        Event::Press {
                            x,
                            y,
                            button: b,
                            clicks,
                        }
                    }
                    ElementState::Released => {
                        self.pane.held.release(b);
                        Event::Release { x, y, button: b }
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => wheel(delta, scale, self.pane.st.mods.shift),
            // Native children can forward input to the parent.
            // Check the native owner now, since ChildFocus may settle later in this turn.
            #[cfg(any(target_os = "macos", all(target_os = "linux", feature = "host-gtk")))]
            WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_)
                if self.pane.st.children.focused().is_some() =>
            {
                return None;
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state.is_pressed() => key(
                &event.logical_key,
                self.pane.st.mods,
                event.text.as_deref(),
                event.repeat,
            ),
            WindowEvent::Ime(ime) => return self.pane.st.ime.event(ime),
            WindowEvent::DroppedFile(path) if self.pane.config.file_drop_points => {
                // Kept until the turn ends; the point is read for the first file only.
                #[cfg(windows)]
                let handle = hwnd(&window);
                #[cfg(not(windows))]
                let handle = None;
                self.pane
                    .drops
                    .push(path, || read_point(handle, f64::from(scale)));
                return None;
            }
            event => return file_event(event),
        })
    }
}

/// A file dragged from the system as the toolkit's event; `None` for every other event.
pub(super) fn file_event(event: WindowEvent) -> Option<Event> {
    match event {
        WindowEvent::HoveredFile(path) => Some(Event::FileHovered(path)),
        WindowEvent::HoveredFileCancelled => Some(Event::FileHoverCancelled),
        WindowEvent::DroppedFile(path) => Some(Event::FileDropped(path)),
        _ => None,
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

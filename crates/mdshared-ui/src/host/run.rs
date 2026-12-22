//! The loop: winit's `ApplicationHandler` for the one window, which reduces its events, calls
//! the application, draws the damage and decides when to wake.

use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use mdshared_app::backdrop::Backdrop;
use mdshared_text::Bitmap;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{ResizeDirection, Window, WindowId};

use super::child_focus::ChildFocus;
use super::children::{Children, Plan};
use super::cover::DeviceRect;
use super::cx::{Cx, Shared};
use super::file_drop::{DropBatch, read_point};
use super::frame::{
    Damage, Deadlines, DevBox, Release, Visibility, let_go, minimized, present, wants_frame,
};
use super::input::{
    Clicks, Held, button, clean_scale, click_slop, count_press, key, logical, moved, wheel,
};
use super::margin::{HostShadow, Swallowed};
use super::presents::{Presents, Sent};
use super::timers::NamedTimers;
use super::{App, Button, Config, Event, Proxy, Wake};
use crate::anim::Animator;
use crate::corners::Corners;
use crate::cursor::{Cursor, CursorState};
use crate::frost::Frost;
use crate::gfx::{Gfx, Painter, Rect};
use crate::keys::Mods;
use crate::theme::LIGHT;
use crate::{chrome, platform, snap, window};

/// The window and what draws into it, once it exists.
struct Win {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    /// The content, device px: the window the person sees. The surface is larger by the
    /// shadow's margin on Linux's client routes ([`HostShadow`]), the same size everywhere else.
    bmp: Bitmap,
    /// The Linux shadow and rounded corners (feature `host-shadow`); nothing elsewhere.
    shadow: HostShadow,
    #[cfg(all(feature = "a11y", windows))]
    adapter: accesskit_winit::Adapter,
}

impl Win {
    /// The content's size, device px: the surface's (`inner_size`) less the shadow's margin.
    /// Zero on a side when the surface is (minimized).
    fn content_size(&self) -> (u32, u32) {
        let s = self.window.inner_size();
        self.shadow.inset().content((s.width, s.height))
    }
}

pub(super) struct Host<A: App> {
    app: A,
    config: Config,
    proxy: Proxy<A::Message>,
    win: Option<Win>,
    gfx: Gfx,
    anim: Animator,
    /// The application's named timers ([`Cx::timer_at`]).
    timers: NamedTimers,
    /// The same deadline given to winit, for the GLib loop that waits outside it.
    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) next_deadline: Option<Instant>,
    /// This pump delivered events or ran host work that may have touched the X11 connection.
    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) gtk_pump_work: bool,
    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    use_gtk: bool,
    st: Shared,
    child_focus: ChildFocus,
    cursor: CursorState,
    frost: Frost,
    /// The pointer, logical px.
    pointer: (f32, f32),
    /// The pointer has been over the window since it last left: until then `pointer` is not
    /// where it is, and no resize cursor is shown for it.
    pointer_seen: bool,
    /// The pointer is on the shadow's margin outside the window's resize band, where it does
    /// not count (Linux's client routes only; always false elsewhere).
    pointer_out: bool,
    /// Presses ignored on the shadow's margin: their releases are ignored too, even after the
    /// window lost the keyboard (the pointer grab can still deliver them then).
    swallowed: Swallowed,
    clicks: Clicks,
    /// The buttons the application was told went down and not yet up: told lost
    /// ([`Event::PressLost`]) after a `Focus(false)`.
    held: Held,
    double_click: Duration,
    /// The double-click rectangle, device px.
    double_click_size: (u32, u32),
    /// Whether the frame's buffers and caches are to be let go of while the window is out of
    /// sight, and whether they have been.
    release: Release,
    /// What [`snap`] was last told; `None` before the first time and after a change of scale.
    snap_sent: Option<Option<Rect>>,
    /// The invisible system outer sizing frame is active on Windows (`window::enable_outer_resize`),
    /// so left, right and bottom resize outside the client area and only the top edge keeps an
    /// in-client band.
    outer_resize: bool,
    /// The loop asked the window for a redraw and has not had it yet.
    requested: bool,
    /// The surface's size, device px, when [`Host::read_window`] last read it: a different one
    /// at a redraw is a size the window took without a `Resized` ([`super::resize`]).
    surface_read: (u32, u32),
    /// The files of the drop that is arriving ([`Config::file_drop_points`]).
    drops: DropBatch,
    #[cfg(all(feature = "a11y", windows))]
    access: Shared11y,
}

/// The accessibility tree, shared with the adapter's activation handler, which asks for it
/// inside the window procedure (on Windows, the window's own thread).
#[cfg(all(feature = "a11y", windows))]
pub(super) type Shared11y = std::sync::Arc<std::sync::Mutex<Access>>;

#[cfg(all(feature = "a11y", windows))]
pub(super) struct Access {
    pub(super) tree: crate::a11y::Tree,
    /// The node with the keyboard, as the application last answered.
    focus: accesskit::NodeId,
    /// The application was not asked while nobody listened: the tree may be behind.
    stale: bool,
}

/// Opens the window `config` describes and runs `app` in it until it calls [`Cx::exit`]. Call it
/// on the main thread (macOS requires it), once per process. Fails when winit cannot make its
/// event loop or the loop ends with an error.
pub fn run<A: App>(config: Config, app: A) -> Result<(), winit::error::EventLoopError> {
    let collect = app.damage_regions();
    #[allow(unused_mut)]
    let mut builder = EventLoop::<Wake<A::Message>>::with_user_event();
    // In the background the application is not brought forward at launch (winit's default
    // activates it over every other one).
    #[cfg(target_os = "macos")]
    if config.background {
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        builder.with_activate_ignoring_other_apps(false);
    }
    let event_loop = builder.build()?;
    let mut host = make_host(&event_loop, config, app, collect);
    event_loop.run_app(&mut host)
}

/// Runs an X11 host and GTK3 together on the main thread, including when X11 is provided by
/// XWayland. GTK is ready before [`App::start`]. A GTK callback can post an application message
/// through [`Cx::proxy`] while the host is idle. Call this once per process, with the feature
/// `host-gtk` on Linux. Returns an error if winit or GTK cannot start on X11 or winit reports
/// a failed exit. Before GTK starts, a set `GDK_BACKEND` must allow `x11` or `*`.
/// Use [`run`] for the usual host, including native Wayland.
///
/// Xlib has one error handler per process, and winit's replaces GDK's. An X error raised on
/// GTK's own connection (for example WebKitGTK's `glXDestroyWindow` on a window already gone)
/// would be kept by winit and make it panic at its next check of its own requests. So before
/// [`App::start`] this registers, once per process, a winit Xlib error hook that drops the
/// errors whose display is GDK's X11 display; errors on winit's own display still reach winit,
/// and GDK's error traps keep working. An application needs no hook of its own for this.
#[cfg(all(target_os = "linux", feature = "host-gtk"))]
pub fn run_gtk<A: App>(config: Config, app: A) -> Result<(), Box<dyn std::error::Error>> {
    use winit::platform::x11::EventLoopBuilderExtX11;

    let collect = app.damage_regions();
    let mut event_loop = EventLoop::<Wake<A::Message>>::with_user_event()
        .with_x11()
        .build()?;
    super::gtk_loop::init()?;
    // Before any GTK child exists: X errors on GTK's connection must not reach winit, which
    // would panic at its next error check (see the doc above).
    crate::platform::child_window::keep_gtk_errors_from_winit(&event_loop);
    let mut host = make_host(&event_loop, config, app, collect);
    host.use_gtk = true;
    super::gtk_loop::run(&mut event_loop, &mut host)?;
    Ok(())
}

/// Runs the host and GTK3 together on the main thread, each on the window system it picks for
/// itself: native Wayland where the session has it (winit's choice; GDK's, as `GDK_BACKEND`
/// allows), else X11. For an application whose GTK content is not a window of the host's but
/// is drawn off screen, such as a WebKitGTK view whose frames are handed to a composition
/// layer ([`LayerTarget::pixels`](super::LayerTarget::pixels), feature `layers`): GTK's main
/// context then runs while the host waits, as with [`run_gtk`]. Call it once per process, on
/// Linux with the feature `host-gtk`. Returns an error when winit or GTK cannot start.
///
/// No X11 children: the two toolkits may be on different window systems, so use [`run_gtk`]
/// for [`Cx::register_x11_child`](super::Cx::register_x11_child) (its focus tracking is not
/// set up here). Nothing is done about Xlib's error handler either: GTK's windows are not the
/// host's children here, so an X error on GTK's connection is GDK's own.
#[cfg(all(target_os = "linux", feature = "host-gtk"))]
pub fn run_gtk_native<A: App>(config: Config, app: A) -> Result<(), Box<dyn std::error::Error>> {
    let collect = app.damage_regions();
    let mut event_loop = EventLoop::<Wake<A::Message>>::with_user_event().build()?;
    super::gtk_loop::init_native()?;
    let mut host = make_host(&event_loop, config, app, collect);
    super::gtk_loop::run(&mut event_loop, &mut host)?;
    Ok(())
}

fn make_host<A: App>(
    event_loop: &EventLoop<Wake<A::Message>>,
    config: Config,
    app: A,
    collect: bool,
) -> Host<A> {
    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy = Proxy(event_loop.create_proxy());
    #[cfg(all(feature = "a11y", windows))]
    let access: Shared11y = {
        let root = crate::a11y::id("mdshared-ui host window");
        std::sync::Arc::new(std::sync::Mutex::new(Access {
            tree: crate::a11y::Tree::new(root),
            focus: root,
            stale: true,
        }))
    };
    let st = Shared {
        #[cfg(all(feature = "a11y", windows))]
        access: access.clone(),
        title: config.title.clone(),
        scale: 1.0,
        size: config.size,
        margin: 0,
        tiled: false,
        focused: false,
        maximized: false,
        vis: Visibility::default(),
        mods: Mods::default(),
        dark: config.dark,
        corners: config.corners,
        high_contrast: false,
        damage: Damage::with_pieces(collect),
        animated: Damage::with_pieces(collect),
        deadlines: Deadlines::default(),
        cursor: Cursor::Default,
        snap: None,
        ime: Default::default(),
        backdrop: Backdrop::Off,
        veil: None,
        pal: LIGHT,
        exit: false,
        touched: false,
        show: false,
        shown: false,
        no_resize: Vec::new(),
        children: Children::new(config.native_children),
        presents: Default::default(),
        on_screen: false,
        background: config.background,
        forget_click: false,
        #[cfg(all(feature = "layers", any(windows, target_os = "macos")))]
        layers: super::layers::for_config(config.layers, config.layers_software),
        // The content's wake may be called on any thread: the proxy is kept behind a lock. Made
        // only for a window with layers.
        #[cfg(all(feature = "layers", target_os = "linux"))]
        layers: super::layers::for_config_pixels(config.layers, || {
            let wake = std::sync::Mutex::new(proxy.0.clone());
            std::sync::Arc::new(move || {
                if let Ok(wake) = wake.lock() {
                    let _ = wake.send_event(Wake::Layers);
                }
            })
        }),
        #[cfg(all(
            feature = "layers",
            not(any(windows, target_os = "macos", target_os = "linux"))
        ))]
        layers: None,
        #[cfg(feature = "layers")]
        layers_reset: false,
        #[cfg(all(feature = "layers", target_os = "macos"))]
        layer_input: None,
        #[cfg(target_os = "macos")]
        menu_closed: false,
    };
    // With `Config::fonts` the window's text is drawn with those files only (TK-1).
    let gfx = super::gfx_for(&config);
    let release = Release::new(config.release_when_hidden);
    Host {
        app,
        config,
        proxy,
        win: None,
        gfx,
        anim: Animator::new(),
        timers: NamedTimers::default(),
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        next_deadline: None,
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        gtk_pump_work: false,
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        use_gtk: false,
        st,
        child_focus: ChildFocus::default(),
        cursor: CursorState::new(),
        frost: Frost::default(),
        pointer: (0.0, 0.0),
        pointer_seen: false,
        pointer_out: false,
        swallowed: Swallowed::default(),
        clicks: Clicks::default(),
        held: Held::default(),
        release,
        double_click: platform::double_click_time(),
        double_click_size: platform::double_click_size(),
        snap_sent: None,
        outer_resize: false,
        requested: false,
        surface_read: (0, 0),
        drops: DropBatch::default(),
        #[cfg(all(feature = "a11y", windows))]
        access,
    }
}

/// Serves the whole tree at once when an assistive technology first asks, inside the window
/// procedure (the loop's proxy alone would answer with a placeholder first). A tree not kept up to
/// date while nobody listened is served as it is, and the loop is woken to ask for the nodes
/// again.
#[cfg(all(feature = "a11y", windows))]
struct Latest<M: 'static> {
    access: Shared11y,
    wake: winit::event_loop::EventLoopProxy<Wake<M>>,
}

#[cfg(all(feature = "a11y", windows))]
impl<M: Send + 'static> accesskit::ActivationHandler for Latest<M> {
    fn request_initial_tree(&mut self) -> Option<accesskit::TreeUpdate> {
        let access = self.access.lock().ok()?;
        if access.stale || access.tree.is_empty() {
            let _ = self.wake.send_event(Wake::Refresh);
        }
        // Never built yet (asked while the window is still being made): nothing, so that the
        // first update the loop gives, which then holds every node and the tree's info, is the
        // adapter's first tree. A tree served here and the updates after it must agree.
        if access.tree.is_empty() {
            return None;
        }
        Some(access.tree.full(access.focus))
    }
}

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
/// in the background ([`Config::background`]) is neither activated nor raised by it (Windows;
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
fn watch_dark(w: &Window) {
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
fn read_high_contrast() -> bool {
    #[cfg(windows)]
    return platform::system_high_contrast();
    #[cfg(not(windows))]
    false
}

impl<A: App> Host<A> {
    /// Whether this is the GTK host ([`run_gtk`]): only it offsets X11 children by the margin.
    fn gtk(&self) -> bool {
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        return self.use_gtk;
        #[cfg(not(all(target_os = "linux", feature = "host-gtk")))]
        false
    }

    /// Calls the application with a [`Cx`], then does what it asked.
    fn call(&mut self, now: Instant, f: impl FnOnce(&mut A, &mut Cx<'_, A::Message>)) {
        let Some(win) = self.win.as_ref() else {
            return;
        };
        let mut cx = Cx {
            window: &win.window,
            anim: &mut self.anim,
            timers: &mut self.timers,
            proxy: &self.proxy,
            st: &mut self.st,
            now,
            drawing: None,
            gfx: Some(&mut self.gfx),
        };
        f(&mut self.app, &mut cx);
        self.after();
    }

    /// After a call: the cursor, the snap rectangle, the accessibility tree. The tree waits for
    /// the frame when one is coming, so that it reads the layout that frame draws.
    fn after(&mut self) {
        #[cfg(target_os = "macos")]
        if std::mem::take(&mut self.st.menu_closed) {
            self.tell_lost(Instant::now());
        }
        self.sync_window();
        if std::mem::take(&mut self.st.show) {
            self.show(Instant::now());
        }
        let frame_coming = wants_frame(self.st.vis.hidden(), &self.st.damage);
        if self.st.touched && !frame_coming {
            self.refresh_tree(false);
        }
        self.release_unseen();
    }

    /// With [`Config::release_when_hidden`], once the window is minimized or hidden by the
    /// application: the bitmap and the window's buffer become one pixel and the caches are
    /// emptied. The next frame, which is not drawn until the window is seen again, builds them
    /// and draws everything.
    fn release_unseen(&mut self) {
        if !self.release.enabled() {
            return;
        }
        let Some(win) = self.win.as_mut() else {
            return;
        };
        let system = if self.st.vis.hidden() {
            win.window.is_minimized()
        } else {
            None
        };
        if !self.release.due(self.st.vis, system) {
            return;
        }
        let_go(&mut win.bmp, &mut self.gfx, &mut self.st.damage);
        // A surface that will not shrink only keeps its size: the next present resizes it.
        let _ = win.surface.resize(NonZeroU32::MIN, NonZeroU32::MIN);
    }

    /// Shows a window the application hid: draw and present it while it is still hidden, then
    /// show it, then read the keyboard. Called from `after`, which the host runs after every
    /// call, so the draw happens before the window is on screen. A window shown this way is
    /// drawn as it will be when active, so the frosted chrome does not flip after the map.
    fn show(&mut self, now: Instant) {
        if !self.st.vis.app_hidden() {
            return;
        }
        self.st.vis.set_app_hidden(false);
        self.st.touched = true;
        // In the background the system will not activate it: drawn as the keyboard says.
        self.reveal(now, !self.st.background);
    }

    /// Draws the whole window and presents it to a window that is still hidden, then shows it
    /// and presents it again, so its client area is never seen undrawn. The first call (the
    /// launch) also builds the accessibility tree before showing. `assume_active` is true when
    /// reached from [`Cx::show_window`](super::cx::Cx::show_window): the window is drawn as the
    /// system will activate it, then the keyboard is read again and corrected. The launch path
    /// (`assume_active` false) keeps its old behaviour exactly: it draws as `focused` says and
    /// only sends `Focus(false)` when the system refuses the activation.
    fn reveal(&mut self, now: Instant, assume_active: bool) {
        let first = !self.st.shown;
        self.st.shown = true;
        let was = self.st.focused;
        let assumed = assume_active || was;
        self.st.focused = assumed;
        // The shadow is attached as for an active window: drawn as this frame is.
        self.sync_shadow(assumed);
        self.st.damage.all();
        self.frame(now);
        if first {
            self.refresh_tree(true);
        }
        if let Some(win) = self.win.as_ref() {
            let window = &win.window;
            quietly(self.st.background, || window.set_visible(true));
        }
        self.st.on_screen = true;
        self.present_all(now);
        let Some(win) = self.win.as_ref() else {
            return;
        };
        let has = win.window.has_focus();
        self.sync_shadow(has);
        if assume_active {
            self.st.focused = has;
            if has != assumed {
                // The frame drew the other focus, and the chrome may look different by it.
                self.st.damage.all();
            }
            if has != was {
                self.call(now, |app, cx| app.event(cx, Event::Focus(has)));
                if !has {
                    self.tell_lost(now);
                }
            }
        } else if self.st.focused && !has {
            // The system refused the activation the first frame was drawn for.
            self.st.focused = false;
            if self.st.backdrop != Backdrop::Off {
                self.st.damage.all();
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
    fn tell_lost(&mut self, now: Instant) {
        for button in self.held.take() {
            self.call(now, |app, cx| app.event(cx, Event::PressLost { button }));
        }
    }

    fn has_child_focus_tracking(&self) -> bool {
        self.st.children.any() || self.child_focus.pending()
    }

    fn update_focus(&mut self, now: Instant, focused: bool) {
        let changed = self.st.focused != focused;
        self.st.focused = focused;
        if focused {
            self.anim.set_system_reduced(platform::motion_reduced());
            self.read_contrast(now, false);
        }
        if changed && self.st.backdrop != Backdrop::Off {
            self.st.damage.all();
        }
        if !focused {
            self.cursor.forget();
        }
        // The shadow is lighter behind a window without the keyboard.
        self.sync_shadow(focused);
    }

    /// Brings the Linux shadow in line with the window (`active`: the window has the keyboard);
    /// when what it draws changed, everything is drawn again. Nothing without it.
    fn sync_shadow(&mut self, active: bool) {
        let Some(win) = self.win.as_mut() else {
            return;
        };
        if win.shadow.update(&win.window, active) {
            self.st.damage.all();
        }
    }

    fn settle_child_focus(&mut self, now: Instant) {
        #[cfg(any(target_os = "macos", all(target_os = "linux", feature = "host-gtk")))]
        self.st.children.forget_detached();
        if !self.has_child_focus_tracking() {
            return;
        }
        let winit_focus = || {
            (
                self.st.children.focused(),
                self.win.as_ref().is_some_and(|w| w.window.has_focus()),
            )
        };
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        let (child, parent) = self.st.children.x11_focus().unwrap_or_else(winit_focus);
        #[cfg(not(all(target_os = "linux", feature = "host-gtk")))]
        let (child, parent) = winit_focus();
        let changes = self
            .child_focus
            .settle(child, parent, self.st.focused, self.st.mods);
        if let Some(mods) = changes.mods {
            self.st.mods = mods;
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

    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) fn x11_child_fd(&self) -> Option<std::os::fd::RawFd> {
        self.st.children.x11_fd()
    }

    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) fn drain_x11_child_events(&self) -> bool {
        self.st.children.drain_x11_events()
    }

    /// Released covers, cursor, snap rectangle and input method, after a call or a frame.
    fn sync_window(&mut self) {
        self.repaint_released_covers();
        self.sync_cursor();
        if let Some(win) = self.win.as_ref() {
            self.st
                .ime
                .sync(&win.window, self.st.scale, win.shadow.inset().m);
        }
        if let Some(win) = self.win.as_ref()
            && self.snap_sent != Some(self.st.snap)
        {
            self.snap_sent = Some(self.st.snap);
            snap::set_maximize_button_rect(&win.window, self.st.snap);
        }
    }

    /// The parent present clipped out the cover window while it was visible. Restore that
    /// area from the current bitmap in the same turn as the release, and keep it in the
    /// damage in case the application has drawing to do there too.
    fn repaint_released_covers(&mut self) {
        let area = released_cover_repaint(
            &mut self.st.children,
            &mut self.st.damage,
            self.st.scale,
            || {
                if !self.st.on_screen || self.st.vis.hidden() {
                    return None;
                }
                let win = self.win.as_ref()?;
                let client = win.content_size();
                (client == (win.bmp.width, win.bmp.height)).then_some(client)
            },
        );
        if let (Some(area), Some(win)) = (area, self.win.as_mut()) {
            let _ = present(
                &mut win.surface,
                &win.bmp,
                &[area],
                self.frost.key(),
                &mut win.shadow,
                &under(&self.st),
            );
        }
    }

    /// The resize cursor on the edge band, else the application's.
    fn sync_cursor(&mut self) {
        let Some(win) = self.win.as_ref() else {
            return;
        };
        let edge = self.edge(self.pointer);
        let want = edge.map_or(self.st.cursor, Cursor::of_resize);
        if let Some(icon) = self.cursor.set(want) {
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

    /// The resize direction at `at` (logical px): only for a restored window drawn by us, with
    /// the pointer seen, and not over the snap rectangle or a place the application keeps.
    fn edge(&self, at: (f32, f32)) -> Option<ResizeDirection> {
        if self.st.maximized || chrome::NATIVE_FRAME || !self.pointer_seen {
            return None;
        }
        let kept = |r: &Rect| r.contains(at.0, at.1);
        if self.st.snap.as_ref().is_some_and(kept) || self.st.no_resize.iter().any(kept) {
            return None;
        }
        resize_band(self.st.margin, self.st.tiled, self.outer_resize).edge_at(
            at.0,
            at.1,
            self.st.size.0,
            self.st.size.1,
        )
    }

    /// Asks the application for its nodes and gives the adapter what changed: only once an
    /// assistive technology has asked (Windows' adapter stays active from then on), unless `always` (once, before the window is shown, so the
    /// first request is served a real tree). Not asked, the tree is marked stale.
    #[cfg(all(feature = "a11y", windows))]
    fn refresh_tree(&mut self, always: bool) {
        self.st.touched = false;
        let Some(win) = self.win.as_mut() else {
            return;
        };
        let Ok(mut access) = self.access.lock() else {
            return;
        };
        let access = &mut *access;
        let Win {
            window, adapter, ..
        } = win;
        let mut cx = Cx {
            window,
            anim: &mut self.anim,
            timers: &mut self.timers,
            proxy: &self.proxy,
            st: &mut self.st,
            now: Instant::now(),
            drawing: None,
            gfx: Some(&mut self.gfx),
        };
        let app = &mut self.app;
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
        self.st.touched = false;
    }

    /// No adapter here: the tree is not asked for.
    #[cfg(not(all(feature = "a11y", windows)))]
    fn refresh_tree(&mut self, _always: bool) {
        self.st.touched = false;
    }

    /// The window's size, scale and state as the window says them now.
    fn read_window(&mut self) {
        let Some(win) = self.win.as_ref() else {
            return;
        };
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

    /// Reads high contrast again; on a switch, turns the backdrop by it, redraws everything and
    /// tells the application. `colours`: the watch woke, which it also does when the contrast
    /// theme's colours change with the switch still on, so the application is told anyway.
    fn read_contrast(&mut self, now: Instant, colours: bool) {
        let hc = read_high_contrast();
        if hc != self.st.high_contrast || (colours && hc) {
            self.st.high_contrast = hc;
            self.st.damage.all();
            self.call(now, |app, cx| app.event(cx, Event::Contrast(hc)));
        }
    }

    /// Brings the backdrop in line with the application's wish, the contrast and the focus.
    /// True when the chrome turned frosted or flat: everything is drawn again.
    #[cfg(windows)]
    fn sync_frost(&mut self) -> bool {
        let want = crate::tokens::allowed_backdrop(self.st.backdrop, self.st.high_contrast);
        if !self.frost.concerns(want) {
            return false;
        }
        let Some(win) = self.win.as_mut() else {
            return false;
        };
        let mut sys = crate::frost::WindowSystem(hwnd(&win.window));
        self.frost.set_veil(self.st.veil);
        let changed = self
            .frost
            .sync(want, self.st.focused, &self.st.pal, &mut sys);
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
        if self.st.vis.hidden() {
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
            if let Some(layers) = self.st.layers.as_mut() {
                layers.drop_hold();
            }
        }
        let Some(win) = self.win.as_mut() else {
            return;
        };
        let s = win.content_size();
        let (w, h) = (s.0.max(1), s.1.max(1));
        if win.bmp.width != w || win.bmp.height != h {
            self.st.children.cancel_covers();
            let _ = self.st.children.take_cover_damage();
            win.bmp = Bitmap::new(w, h);
            self.st.damage.all();
        }
        if self.sync_frost() {
            self.st.damage.all();
        }
        let scale = self.st.scale;
        let damage = self.st.damage.take();
        let Some(id) = begin_damage(&mut self.st.presents, &damage) else {
            return;
        };
        let Some(union) = damage.device(scale, w, h) else {
            // The damage fell wholly outside the window: nothing is drawn or presented, but
            // `after` kept the tree for one, so it is built now. The frame still has its number
            // and says it presented nothing, so a caller waiting on it is not left waiting.
            self.report(id, Sent::Nothing, None, false, now);
            if self.st.touched {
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
        self.st.animated.reset();
        let Some(win) = self.win.as_mut() else {
            return;
        };
        let Win {
            window,
            bmp,
            surface,
            shadow,
            ..
        } = win;
        let (app, gfx, anim, timers, proxy) = (
            &mut self.app,
            &mut self.gfx,
            &mut self.anim,
            &mut self.timers,
            &self.proxy,
        );
        let key = self.frost.key().copied();
        // Where the content lies in the surface, for the X11 children's offset and clip.
        let (margin, radius) = shadow.clip();
        let presented: &[(u32, u32, u32, u32)] = if regioned { &pieces } else { &[union] };
        let revealed = std::cell::Cell::new(None);
        // macOS: the frame's draw (where the application may size its content), the present
        // (whose own transaction nests in this one) and the layers' work below are one Core
        // Animation change, so a slot moves and resizes with the window's pixels.
        #[cfg(all(feature = "layers", target_os = "macos"))]
        let transaction = self
            .st
            .layers
            .as_ref()
            .map(|_| crate::platform::layers::Transaction::begin());
        let sent = draw_place_present(
            &mut self.st,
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
                                anim,
                                timers,
                                proxy,
                                st,
                                now,
                                drawing: Some((clip, key.is_some())),
                                gfx: None,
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
                        anim,
                        timers,
                        proxy,
                        st,
                        now,
                        drawing: Some((clip, key.is_some())),
                        gfx: None,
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
        if self.st.touched {
            self.refresh_tree(false);
        }
        self.report(id, sent, revealed.get(), false, now);
    }

    /// Brings the composition layers up to the frame just presented
    /// ([`Layers::after_present`](super::layers::Layers)): nothing without
    /// [`Config::layers`], and nothing for a frame that presented nothing. What the layers ask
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
        let (Some(layers), Some(win)) = (self.st.layers.as_mut(), self.win.as_ref()) else {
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
        let scale = self.st.scale;
        for r in after.redraw {
            self.st.damage.add(region_rect(r, scale));
        }
        if after.reset {
            self.st.layers_reset = true;
            self.st.damage.all();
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
    fn arm_hold_timer(&self, until: Instant) {
        let Some(h) = self.win.as_ref().and_then(|w| hwnd(&w.window)) else {
            return;
        };
        let proxy = self.proxy.0.clone();
        let wake: std::rc::Rc<dyn Fn()> = std::rc::Rc::new(move || {
            let _ = proxy.send_event(Wake::LayersDue);
        });
        // A millisecond more: the system's timer may come a little before the instant.
        let after = until.saturating_duration_since(Instant::now()) + Duration::from_millis(1);
        platform::hold_timer::arm(h, after, wake);
    }

    /// Asks winit for a redraw when there is damage to draw, none is asked for yet, and no
    /// layer frame is held.
    fn ask_frame(&mut self) {
        #[cfg(all(feature = "layers", windows))]
        let held = self.layers_held();
        #[cfg(not(all(feature = "layers", windows)))]
        let held = false;
        if wants_frame(self.st.vis.hidden(), &self.st.damage)
            && !self.requested
            && !held
            && let Some(win) = self.win.as_ref()
        {
            self.requested = true;
            win.window.request_redraw();
        }
    }

    /// Whether a layer frame is held ([`Cx::hold_layers`]): no frame is drawn meanwhile.
    #[cfg(all(feature = "layers", windows))]
    fn layers_held(&self) -> bool {
        self.st
            .layers
            .as_ref()
            .is_some_and(|l| l.held_until().is_some())
    }

    /// Commits a held layer frame ([`Cx::hold_layers`]) whose instant has come, and answers
    /// the instant of the one still held, if any. A failed commit has the system's side let go
    /// of and the whole window drawn again; the application is told at the end of the next
    /// turn, which that redraw brings.
    #[cfg(all(feature = "layers", windows))]
    fn release_due_layers(&mut self, now: Instant) -> Option<Instant> {
        let win = self.win.as_ref()?;
        let layers = self.st.layers.as_mut()?;
        if layers.due(now) {
            let size = win.window.inner_size();
            let window = hwnd(&win.window).map(|h| (h, (size.width, size.height)));
            if layers.release(window).is_err() {
                self.st.layers_reset = true;
                self.st.damage.all();
            }
        }
        self.st.layers.as_ref()?.held_until()
    }

    /// Linux's pixel route after a frame: the books take its slots as shown, and a slot that
    /// moved or changed ground where the frame did not draw it is drawn again.
    #[cfg(all(feature = "layers", target_os = "linux"))]
    fn layers_after_frame(&mut self, frame: u64, presented: &[(u32, u32, u32, u32)], sent: &Sent) {
        let (Some(layers), Some(win)) = (self.st.layers.as_mut(), self.win.as_ref()) else {
            return;
        };
        if *sent == Sent::Nothing {
            return;
        }
        let redraw = layers.after_frame(frame, &win.bmp, presented);
        let scale = self.st.scale;
        for r in redraw {
            self.st.damage.add(region_rect(r, scale));
        }
    }

    /// Linux's pixel route: presents what changed in the layers' content since the last turn,
    /// laid under the frame the window already has, without asking the application to draw.
    /// Nothing while the window cannot be seen (the change waits for the next frame), and
    /// nothing from a bitmap of another size than the window's content (a resize whose frame
    /// is not drawn yet, a bitmap let go of): the changes are dropped and the whole frame that
    /// is asked for lays every content.
    #[cfg(all(feature = "layers", target_os = "linux"))]
    fn present_layers(&mut self) {
        if self.st.vis.hidden() {
            return;
        }
        let (Some(layers), Some(win)) = (self.st.layers.as_mut(), self.win.as_mut()) else {
            return;
        };
        let size = (win.bmp.width, win.bmp.height);
        let content = win.content_size();
        let window = (content.0.max(1), content.1.max(1));
        let rects = layers.take_changes(size, window);
        if size != window {
            // The frame that reallocates the bitmap draws everything (`frame`).
            self.st.damage.all();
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
        let on_screen = self.st.on_screen;
        self.st.children.parent_presented(&sent, on_screen);
        let report = self
            .st
            .presents
            .finish(id, sent, reveal, on_screen, repeat, Instant::now());
        self.call(now, |app, cx| app.presented(cx, &report));
    }

    /// Presents the whole bitmap again, as it is, and reports it as a repeat of the last frame.
    fn present_all(&mut self, now: Instant) {
        let key = self.frost.key().copied();
        let Some(win) = self.win.as_mut() else {
            return;
        };
        let (w, h) = (win.bmp.width, win.bmp.height);
        let sent = present(
            &mut win.surface,
            &win.bmp,
            &[(0, 0, w, h)],
            key.as_ref(),
            &mut win.shadow,
            &under(&self.st),
        );
        let id = self.st.presents.drawn();
        self.report(id, sent, None, true, now);
    }

    /// winit's event as the toolkit's, after what the host does with it itself. `None` when
    /// the application is not told.
    fn reduce(&mut self, now: Instant, event: WindowEvent) -> Option<Event> {
        let window = self.win.as_ref()?.window.clone();
        self.st.children.cover_window_event(&event);
        let scale = self.st.scale;
        if self.child_focus.flush_before_input()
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
                if super::resize::unreported(self.surface_read, (surface.width, surface.height))
                    && let Some(ev) = self.reduce(now, WindowEvent::Resized(surface))
                {
                    self.call(now, |app, cx| app.event(cx, ev));
                }
                // One the loop did not ask for is the system's: the window needs all its
                // pixels again, from the bitmap (mdview's rule), after drawing any damage.
                let expose = !std::mem::take(&mut self.requested);
                if self.st.vis.hidden() {
                    return None;
                }
                let content = self.win.as_ref().map(Win::content_size);
                let bmp = self.win.as_ref().map(|w| (w.bmp.width, w.bmp.height));
                if expose && bmp != content {
                    self.st.damage.all();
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
                    if super::resize::unreported(self.surface_read, (surface.width, surface.height))
                    {
                        let _ = self.proxy.0.send_event(Wake::Turn);
                    }
                }
                return None;
            }
            WindowEvent::Resized(_) => {
                // A maximize, a restore or a tile arrives as a resize: the margin first, so the
                // size read next is the content's.
                self.sync_shadow(self.st.focused);
                self.read_window();
                #[cfg(target_os = "macos")]
                self.st.children.resize_appkit();
                if self.st.vis.hidden() {
                    // Minimized or covered: nothing to lay out, and the size kept is the last
                    // real one. A tree kept for a frame that will not come now is built at
                    // once. A window the application hid is not OS-hidden: its new size is
                    // still delivered, so it can lay out while away.
                    let tell = self.st.vis.app_hidden() && !self.st.vis.os_hidden();
                    self.after();
                    if tell {
                        let (w, h) = self.st.size;
                        return Some(Event::Resize { w, h });
                    }
                    return None;
                }
                self.st.damage.all();
                // Bounds may have moved with the layout: the tree is asked again.
                self.st.touched = true;
                let (w, h) = self.st.size;
                Event::Resize { w, h }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.sync_shadow(self.st.focused);
                self.read_window();
                self.st.damage.all();
                self.st.children.rescale();
                // The snap rectangle is sent in device px: again at the new scale; and the
                // accessibility tree's bounds are device px too.
                self.snap_sent = None;
                self.st.touched = true;
                Event::Scale(self.st.scale)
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
                if self.st.vis.set_occluded(occluded) {
                    self.st.damage.all();
                }
                // Hidden now, a tree kept for a frame is built at once.
                self.after();
                return None;
            }
            WindowEvent::Focused(focused) => {
                #[cfg(all(target_os = "linux", feature = "host-gtk"))]
                let focused = if !self.has_child_focus_tracking()
                    && let Some(active) = self
                        .st
                        .children
                        .menu_server()
                        .and_then(|s| s.host_has_focus())
                {
                    // A GTK seat grab sends winit a FocusOut/FocusIn pair while X
                    // still directs keyboard input to the very same host window.
                    if active == self.st.focused {
                        return None;
                    }
                    active
                } else {
                    focused
                };
                if self.has_child_focus_tracking() {
                    if !focused {
                        // winit can call us inside WM_KILLFOCUS, before its new owner has focus.
                        self.child_focus.losing();
                        return None;
                    }
                    let regained = self.child_focus.gained(self.st.focused);
                    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
                    let regained = regained || (self.use_gtk && self.st.focused);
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
                if self.has_child_focus_tracking() && self.child_focus.modifiers(mods) {
                    return None;
                }
                self.st.mods = mods;
                Event::Modifiers(mods)
            }
            WindowEvent::CursorMoved { position, .. } => {
                let (inset, surface) = self.win.as_ref().map_or_else(Default::default, |w| {
                    let s = w.window.inner_size();
                    (w.shadow.inset(), (s.width, s.height))
                });
                // On the shadow's margin, past the resize band: the window is not there (the
                // compositor lets such presses through to what is behind). A drag keeps going.
                // Moving out onto it is leaving the window, for hover states.
                let out =
                    !self.held.any() && !inset.takes_input(position.x, position.y, surface, scale);
                let was_out = std::mem::replace(&mut self.pointer_out, out);
                if out {
                    if !was_out && self.pointer_seen {
                        self.pointer_seen = false;
                        self.cursor.forget();
                        return Some(Event::PointerLeave);
                    }
                    return None;
                }
                self.pointer = inset.pointer(position.x, position.y, scale);
                self.pointer_seen = true;
                let (x, y) = self.pointer;
                Event::PointerMove { x, y }
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointer_seen = false;
                if std::mem::take(&mut self.pointer_out) {
                    // Moving onto the margin already said PointerLeave.
                    return None;
                }
                self.cursor.forget();
                Event::PointerLeave
            }
            // A press on the margin, or the release of one ([`Swallowed::drops`]). A press
            // passed on (an edge resize included) forgets a dropped press of its button. A
            // button the toolkit has no name for goes on to the next arm, which drops it.
            WindowEvent::MouseInput {
                state, button: b, ..
            } if button(b).is_some_and(|b| {
                self.swallowed
                    .drops(self.pointer_out, state.is_pressed(), b)
            }) =>
            {
                return None;
            }
            WindowEvent::MouseWheel { .. } if self.pointer_out => return None,
            WindowEvent::MouseInput {
                state, button: b, ..
            } => {
                let b = button(b)?;
                let (x, y) = self.pointer;
                match state {
                    ElementState::Pressed => {
                        if b == Button::Left
                            && let Some(dir) = self.edge(self.pointer)
                        {
                            let _ = window.drag_resize_window(dir);
                            return None;
                        }
                        let slop = click_slop(self.double_click_size, scale);
                        let clicks = count_press(
                            &mut self.clicks,
                            &mut self.st.forget_click,
                            now,
                            (x, y),
                            b,
                            self.double_click,
                            slop,
                        );
                        self.held.press(b);
                        Event::Press {
                            x,
                            y,
                            button: b,
                            clicks,
                        }
                    }
                    ElementState::Released => {
                        self.held.release(b);
                        Event::Release { x, y, button: b }
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => wheel(delta, scale, self.st.mods.shift),
            // Native children can forward input to the parent.
            // Check the native owner now, since ChildFocus may settle later in this turn.
            #[cfg(any(target_os = "macos", all(target_os = "linux", feature = "host-gtk")))]
            WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_)
                if self.st.children.focused().is_some() =>
            {
                return None;
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state.is_pressed() => key(
                &event.logical_key,
                self.st.mods,
                event.text.as_deref(),
                event.repeat,
            ),
            WindowEvent::Ime(ime) => return self.st.ime.event(ime),
            WindowEvent::DroppedFile(path) if self.config.file_drop_points => {
                // Kept until the turn ends; the point is read for the first file only.
                #[cfg(windows)]
                let handle = hwnd(&window);
                #[cfg(not(windows))]
                let handle = None;
                self.drops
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
    config: &Config,
) -> winit::window::WindowAttributes {
    use winit::platform::windows::WindowAttributesExtWindows;
    attrs
        .with_undecorated_shadow(true)
        .with_drag_and_drop(config.winit_drop_target)
}

impl<A: App> ApplicationHandler<Wake<A::Message>> for Host<A> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.win.is_some() {
            return;
        }
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        {
            self.gtk_pump_work = true;
        }
        let c = &self.config;
        let attrs = Window::default_attributes()
            .with_title(c.title.clone())
            .with_decorations(false)
            .with_visible(false)
            // In the background the first show is SW_SHOWNOACTIVATE on Windows.
            .with_active(!c.background)
            .with_inner_size(LogicalSize::new(f64::from(c.size.0), f64::from(c.size.1)))
            .with_min_inner_size(LogicalSize::new(
                f64::from(c.min_size.0),
                f64::from(c.min_size.1),
            ));
        #[cfg(windows)]
        let attrs = windows_attributes(attrs, c);
        let attrs = window::identify(attrs, &c.app_id, c.icon_png);
        // Linux with `host-shadow`: transparent and grown by the margin on the client route.
        let asked = attrs.inner_size;
        let attrs = HostShadow::prepare(attrs, c.corners, c.native_children, self.gtk(), el);
        let transparent = attrs.transparent;
        // Grown for a client route: taken back if that route is not the one attached.
        let grown_from = (attrs.inner_size != asked).then_some(c.size);
        // Shown, the window is activated (winit's `with_active`, true unless set): the first
        // frame is drawn as it will be seen, focused, so the chrome does not flip at launch.
        let will_be_active = attrs.active;
        let window = match el.create_window(attrs) {
            Ok(w) => Rc::new(w),
            Err(e) => {
                eprintln!("mdshared-ui host: no window: {e}");
                el.exit();
                return;
            }
        };
        window::created(&window);
        style(&window, self.st.dark, self.st.corners);
        // Before AccessKit's adapter subclasses the window: see `title_theme`'s **Order**.
        if self.config.dark_pinned {
            keep_dark(&window, self.st.dark);
        } else {
            watch_dark(&window);
        }
        self.outer_resize = window::enable_outer_resize(&window);
        let shadow = HostShadow::attach(
            &window,
            self.config.corners,
            self.config.native_children,
            self.gtk(),
            self.config.min_size,
            transparent,
            grown_from,
        );
        // Before the first show: behind the foreground window, and never activated by a press.
        #[cfg(windows)]
        if self.st.background
            && let Some(h) = hwnd(&window)
        {
            // A window that could not be kept would be activated by its first show: refuse
            // to open it rather than take the keyboard in a background run.
            if !platform::background::keep(h) {
                eprintln!("mdshared-ui host: the window could not be kept in the background");
                el.exit();
                return;
            }
        }
        // Before the window is shown: AccessKit panics on a visible one.
        #[cfg(all(feature = "a11y", windows))]
        let adapter = accesskit_winit::Adapter::with_mixed_handlers(
            el,
            &window,
            Latest {
                access: self.access.clone(),
                wake: self.proxy.0.clone(),
            },
            self.proxy.0.clone(),
        );
        let surface = softbuffer::Context::new(window.clone())
            .and_then(|context| softbuffer::Surface::new(&context, window.clone()));
        #[allow(unused_mut)]
        let mut surface = match surface {
            Ok(s) => s,
            Err(e) => {
                eprintln!("mdshared-ui host: no surface: {e}");
                el.exit();
                return;
            }
        };
        // The client routes need an alpha channel: the patched softbuffer's call (docs/LINUX.md).
        #[cfg(all(
            target_os = "linux",
            feature = "host-shadow",
            feature = "client-margin"
        ))]
        surface.set_premultiplied_alpha(shadow.wants_alpha());
        #[cfg(all(target_os = "linux", feature = "host-shadow"))]
        if std::env::var_os("MDSHARED_SHADOW_LOG").is_some() {
            eprintln!("mdshared-ui host: shadow route {:?}", shadow.kind());
        }
        self.st.children.attach(&*window);
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        if self.use_gtk {
            let proxy = self.proxy.0.clone();
            self.st.children.attach_x11(&window, move || {
                let _ = proxy.send_event(Wake::ChildFocus);
            });
        }
        self.win = Some(Win {
            window: window.clone(),
            surface,
            bmp: Bitmap::new(1, 1),
            shadow,
            #[cfg(all(feature = "a11y", windows))]
            adapter,
        });
        self.read_window();
        // Hidden, the window cannot be minimized; a zero size reported for it is not one.
        self.st.vis = Visibility::default();
        self.st.focused = will_be_active || window.has_focus();
        self.st.high_contrast = read_high_contrast();
        self.anim.set_system_reduced(platform::motion_reduced());
        let now = Instant::now();
        self.call(now, |app, cx| app.start(cx));
        // The first frame, to the hidden window; then the tree, read from what it laid out;
        // then shown, and presented again. An application that hid the window in `start` (a
        // launch to the tray) is not shown; one that showed itself there has already been
        // drawn and shown by `after`.
        if !self.st.vis.app_hidden() && !self.st.shown {
            self.reveal(now, false);
        }
        // The contrast switch reaches no winit event on Windows: the host watches it (a no-op
        // elsewhere). After the first frame: it waits a few ms for its window.
        let proxy = self.proxy.0.clone();
        let motion = proxy.clone();
        platform::watch_motion_reduced(move || {
            let _ = motion.send_event(Wake::Motion);
        });
        platform::watch_contrast(move || {
            let _ = proxy.send_event(Wake::Contrast);
        });
        if self.st.exit {
            el.exit();
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, wake: Wake<A::Message>) {
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        {
            self.gtk_pump_work = true;
        }
        if self.st.exit {
            // Winding down: what arrives now is dropped (`Proxy::send`'s doc).
            return;
        }
        let now = Instant::now();
        match wake {
            Wake::Message(m) => self.call(now, |app, cx| app.message(cx, m)),
            #[cfg(any(target_os = "macos", all(target_os = "linux", feature = "host-gtk")))]
            Wake::ChildFocus => self.settle_child_focus(now),
            #[cfg(all(feature = "layers", target_os = "macos"))]
            Wake::LayerPress(press) => {
                let layer = self
                    .st
                    .layers
                    .as_ref()
                    .and_then(|l| l.layer_of_target(press.target as *const std::ffi::c_void));
                let button = super::layers::content_button(press.button);
                if let (Some(layer), Some(button)) = (layer, button) {
                    let (x, y) = (press.x as f32, press.y as f32);
                    self.call(now, |app, cx| {
                        app.event(
                            cx,
                            Event::LayerPress {
                                layer,
                                x,
                                y,
                                button,
                            },
                        )
                    });
                }
            }
            Wake::Contrast => self.read_contrast(now, true),
            // Sent to turn the loop (the redraw's note); the turn is all it is for.
            #[cfg(windows)]
            Wake::Turn => {}
            // A held frame's time limit: committed here, and what waited is drawn, whichever
            // loop the thread is in (a border drag's sizing loop calls no `about_to_wait`
            // while the pointer is still).
            #[cfg(all(feature = "layers", windows))]
            Wake::LayersDue => {
                // Come a little early: set again for what is left.
                if let Some(until) = self.release_due_layers(now) {
                    self.arm_hold_timer(until);
                }
                self.ask_frame();
            }
            // A layer's content has a new frame: presented at the end of the turn.
            #[cfg(all(feature = "layers", target_os = "linux"))]
            Wake::Layers => {}
            Wake::Motion => {
                self.anim.set_system_reduced(platform::motion_reduced());
                // What moves now snaps, or what was still starts: the frame says which.
                self.st.damage.all();
            }
            #[cfg(all(feature = "a11y", windows))]
            // Through `after`, so that a frame already asked for is drawn first and the
            // nodes read its layout.
            Wake::Refresh => {
                self.st.touched = true;
                self.after();
            }
            #[cfg(all(feature = "a11y", windows))]
            Wake::Access(e) => match e.window_event {
                accesskit_winit::WindowEvent::ActionRequested(req) => {
                    self.call(now, |app, cx| app.event(cx, Event::Action(req)));
                }
                // Not sent while the direct handler (`Latest`) is installed: it answers the
                // first request, or sends `Wake::Refresh` when the tree was never built. Kept
                // for an adapter that sends it.
                accesskit_winit::WindowEvent::InitialTreeRequested => self.refresh_tree(false),
                // Not sent on Windows (accesskit_winit drops the deactivation handler there):
                // once asked, the tree is built for the life of the window.
                accesskit_winit::WindowEvent::AccessibilityDeactivated => {}
            },
        }
        if self.st.exit {
            el.exit();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        {
            self.gtk_pump_work = true;
        }
        let Some(win) = self.win.as_mut() else {
            return;
        };
        #[cfg(all(feature = "a11y", windows))]
        win.adapter.process_event(&win.window, &event);
        let pressed = matches!(
            event,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            }
        ) && id == win.window.id();
        // A press in the window takes the keyboard back from a native child. With layers, a
        // press on a layer's content with nothing drawn over it is the content's, and does not.
        #[cfg(not(feature = "layers"))]
        let takes = pressed && self.config.native_children;
        #[cfg(feature = "layers")]
        let takes = pressed && {
            #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
            let open = self.st.layers.as_ref().map(|layers| {
                let s = self.st.scale;
                // A press with no place seen for the pointer (none yet, or it left) is not
                // known to be on a layer's content: it takes the keyboard back.
                let at = self.pointer_seen.then(|| {
                    (
                        (self.pointer.0 * s).floor() as i64,
                        (self.pointer.1 * s).floor() as i64,
                    )
                });
                layers.open_at(&win.bmp, at)
            });
            #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
            let open = None;
            super::layers::press_takes_focus(self.config.native_children, open)
        };
        if takes {
            self.st.children.focus_parent();
        }
        let now = Instant::now();
        self.call(now, |app, cx| app.raw(cx, &event));
        if let Some(ev) = self.reduce(now, event) {
            let lost = ev == Event::Focus(false);
            self.call(now, |app, cx| app.event(cx, ev));
            if lost {
                self.tell_lost(now);
            }
        }
        if self.st.exit {
            // Ended here, not in `about_to_wait`: a close from the system alone (the taskbar's
            // "Close window") is followed by no other event (mdview's finding).
            el.exit();
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        // Winit does not send another Focused(false) when the main window deactivates
        // while a child owns the keyboard. Reconcile on loop turns, with no polling timer.
        self.settle_child_focus(now);
        // The layers' system side was dropped in this turn: the application attaches again.
        #[cfg(feature = "layers")]
        if std::mem::take(&mut self.st.layers_reset) {
            self.call(now, |app, cx| app.event(cx, Event::LayersRebuilt));
            // Told: what the old targets pointed at was kept alive until here.
            #[cfg(any(windows, target_os = "macos"))]
            if let Some(layers) = self.st.layers.as_mut() {
                layers.released();
            }
        }
        // A show asked for from a draw (where `after` does not run) is done here.
        if std::mem::take(&mut self.st.show) {
            #[cfg(all(target_os = "linux", feature = "host-gtk"))]
            {
                self.gtk_pump_work = true;
            }
            self.show(now);
        }
        // The files of a drop that came in this turn go to the application as one event.
        if let Some(drop) = self.drops.take() {
            self.call(now, |app, cx| app.event(cx, Event::FilesDropped(drop)));
        }
        let hidden = self.st.vis.hidden();
        let due = self.st.deadlines.take_due(now, hidden);
        if due.anim {
            let moving = self.st.animated.take();
            let (w, h) = self
                .win
                .as_ref()
                .map_or((1, 1), |win| (win.bmp.width, win.bmp.height));
            // Motion named wholly outside the window would give a frame with nothing to draw,
            // and so no new deadline: the animation would stop. The whole window is drawn.
            if moving.is_empty() || moving.device(self.st.scale, w, h).is_none() {
                self.st.damage.all();
            } else {
                self.st.damage.merge(moving);
            }
        }
        if due.timer {
            self.call(now, |app, cx| app.event(cx, Event::Wake(now)));
        }
        // Named timers come whether or not the window is seen: the names due when the turn
        // begins, each still waiting and due when its turn comes. Anything set meanwhile,
        // even at `now`, waits for the next turn, so re-arming from a callback cannot spin.
        let fired = if let Some(win) = self.win.as_ref() {
            let window = &win.window;
            let st = &mut self.st;
            let anim = &mut self.anim;
            let gfx = &mut self.gfx;
            let proxy = &self.proxy;
            let app = &mut self.app;
            fire_due_timers(&mut self.timers, now, |timers, name| {
                {
                    let mut cx = Cx {
                        window,
                        anim: &mut *anim,
                        timers: &mut *timers,
                        proxy,
                        st: &mut *st,
                        now,
                        drawing: None,
                        gfx: Some(&mut *gfx),
                    };
                    app.timer_fired(&mut cx, name);
                }
                !st.exit
            })
        } else {
            false
        };
        if fired {
            self.after();
        }
        if self.st.exit {
            el.exit();
            return;
        }
        // An application that hid or showed the window in a timer callback changed this.
        let hidden = self.st.vis.hidden();
        let next =
            self.st
                .children
                .before_wait(Instant::now(), &self.st.deadlines, &self.timers, hidden);
        // A held layer frame is committed at its instant, and the loop wakes for it.
        #[cfg(all(feature = "layers", windows))]
        let next = match (next, self.release_due_layers(Instant::now())) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        self.repaint_released_covers();
        // New frames of the layers' content, presented under the frame the window has.
        #[cfg(all(feature = "layers", target_os = "linux"))]
        self.present_layers();
        self.ask_frame();
        el.set_control_flow(match next {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        });
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        {
            self.gtk_pump_work |= due.timer || fired;
            self.next_deadline = next;
        }
    }
}

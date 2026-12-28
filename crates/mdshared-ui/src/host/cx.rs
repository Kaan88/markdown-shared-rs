//! What an application may ask of the host during a call: the [`Cx`], and the state it shares
//! with the loop.

use std::{rc::Rc, time::Instant};

use mdshared_app::backdrop::Backdrop;
use mdshared_text::image::Image;
use winit::event_loop::ActiveEventLoop;
use winit::raw_window_handle::RawWindowHandle;
use winit::window::Window;

use super::children::Children;
use super::desk::Desk;
use super::frame::{Damage, Deadlines, Restore, Visibility, restore_step};
use super::ime::InputMethod;
use super::pane::Fonts;
use super::presents::{Presented, Presents};
use super::timers::NamedTimers;
use super::windows::WindowKey;
use super::{Config, Proxy};
use crate::anim::Animator;
use crate::child_window::{
    Capabilities, CaptureSource, CoverTicket, CoverUntilReady, DeviceBounds, Error as ChildError,
    Id as ChildId, PresentOrder as ChildPresentOrder, SetBounds, Visibility as ChildVisibility,
};
use crate::corners::Corners;
use crate::cursor::Cursor;
use crate::frost;
use crate::gfx::{Gfx, Painter, Rect};
use crate::keys::Mods;
use crate::theme::Palette;
use crate::window;

/// The host's state that a [`Cx`] reads and writes.
pub(super) struct Shared {
    /// Which window this is; `WindowKey::NONE` for the stand-in.
    pub(super) key: WindowKey,
    /// The window that owns this one.
    pub(super) owner: Option<WindowKey>,
    /// Whether the person and the caption calls may change its size.
    pub(super) resizable: bool,
    /// A plain Escape asks it to close.
    pub(super) escape_closes: bool,
    /// A modal window over it is open, and the window has been told.
    pub(super) blocked: bool,
    /// The font set it draws with (`pane::Fonts`).
    pub(super) fonts: usize,
    /// The accessibility tree the adapter serves, for [`Cx::accessibility_accepts`].
    #[cfg(all(feature = "a11y", windows))]
    pub(super) access: super::pane::Shared11y,
    pub(super) title: String,
    pub(super) scale: f32,
    pub(super) size: (f32, f32),
    /// The shadow's margin between the surface and the content, device px (0: none), as of the
    /// last read of the window.
    pub(super) margin: u32,
    /// The shadow's client route says the window is maximized, tiled or fullscreen.
    pub(super) tiled: bool,
    pub(super) focused: bool,
    pub(super) maximized: bool,
    pub(super) vis: Visibility,
    pub(super) mods: Mods,
    pub(super) dark: bool,
    pub(super) corners: Corners,
    pub(super) high_contrast: bool,
    pub(super) damage: Damage,
    /// What the last frame said was in motion.
    pub(super) animated: Damage,
    pub(super) deadlines: Deadlines,
    pub(super) cursor: Cursor,
    pub(super) snap: Option<Rect>,
    pub(super) ime: InputMethod,
    pub(super) backdrop: Backdrop,
    /// The application's veil over the backdrop ([`Cx::set_backdrop_veil`]).
    pub(super) veil: Option<u8>,
    pub(super) pal: Palette,
    /// A call asked for a redraw or said the accessibility tree changed.
    pub(super) touched: bool,
    /// The application asked to be shown again ([`Cx::show_window`]); the loop draws first and
    /// then shows.
    pub(super) show: bool,
    /// The window has been shown once already (the first frame's show).
    pub(super) shown: bool,
    /// Where the resize band is off ([`Cx::set_no_resize`]).
    pub(super) no_resize: Vec<Rect>,
    pub(super) children: Children,
    /// The frame counter and the last present's report ([`Cx::next_frame`], [`Cx::last_present`]).
    pub(super) presents: Presents,
    /// The window has been shown to the person: false from launch until the first frame's show,
    /// and while the application has hidden it.
    pub(super) on_screen: bool,
    /// The window is kept in the background ([`Config::background`](super::Config::background)).
    pub(super) background: bool,
    /// The application asked that the next press start a new click count
    /// ([`Cx::forget_click`]).
    pub(super) forget_click: bool,
    /// The window's composition layers: `None` unless it was made with
    /// [`Config::layers`](super::Config::layers) (and on every system but Windows).
    #[cfg(feature = "layers")]
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(super) layers: Option<super::layers::Layers>,
    /// The layers' system side was dropped: the application is told at the end of the turn.
    #[cfg(feature = "layers")]
    pub(super) layers_reset: bool,
    /// macOS: the watch over the slots' mouse input (presses on the content, moves over the
    /// toolkit's pixels), made with the window's first layer.
    #[cfg(all(feature = "layers", target_os = "macos"))]
    pub(super) layer_input: Option<crate::platform::layers::SlotInput>,
    /// AppKit tracked a menu while the host callback was on the stack. Its
    /// tracking loop may have consumed releases for presses held by the host.
    #[cfg(target_os = "macos")]
    pub(super) menu_closed: bool,
}

/// The host's side of the loop that an [`App`](super::App) may touch during a call: what it asks
/// for here takes effect when the call returns.
pub struct Cx<'a, M: 'static> {
    pub(super) window: &'a Window,
    /// What the window was made with.
    pub(super) config: &'a Config,
    pub(super) anim: &'a mut Animator,
    /// The application's named timers ([`Cx::timer_at`]).
    pub(super) timers: &'a mut NamedTimers,
    pub(super) proxy: &'a Proxy<M>,
    pub(super) st: &'a mut Shared,
    pub(super) now: Instant,
    /// During [`App::draw`](super::App::draw): the frame's device rectangle, and whether the
    /// chrome is frosted.
    pub(super) drawing: Option<((i32, i32, i32, i32), bool)>,
    /// The window's own [`Gfx`], lent for a call outside a draw ([`Cx::gfx`]). `None` during
    /// [`App::draw`](super::App::draw), where the painter holds it.
    pub(super) gfx: Option<&'a mut Fonts>,
    /// The other windows, and what is asked of the host as a whole.
    pub(super) desk: &'a mut Desk,
    /// What a window is made with; `None` in a call that may make none.
    pub(super) el: Option<&'a ActiveEventLoop>,
}

impl<M: 'static> Cx<'_, M> {
    /// Asks for `r` (logical px) to be drawn again. Rectangles asked for before the frame are
    /// joined where they overlap; an application whose
    /// [`damage_regions`](super::App::damage_regions) is true gets each piece as its own `draw`
    /// call and present, while every other one frame draws the union. One that is empty or not
    /// made of numbers asks for nothing. Outside [`App::draw`](super::App::draw) it also has the
    /// accessibility tree asked for again; during a draw (the next frame of an animation) it
    /// does not: say [`accessibility_changed`](Self::accessibility_changed) when a frame moved
    /// what the tree reports.
    pub fn request_redraw(&mut self, r: Rect) {
        self.st.damage.add(r);
        if self.drawing.is_none() {
            self.st.touched = true;
        }
    }

    /// The number the next frame the host draws will have ([`Presented::frame`]). Read it when
    /// asking for a redraw: the change is in that frame, or in a later one if the window is
    /// hidden or minimized and the frame waits (the damage is kept), so the report to wait for
    /// is the first with `frame` at least this number, `ok` and `on_screen`. During
    /// [`App::draw`](super::App::draw) it is the number of the frame after the one drawing.
    pub fn next_frame(&self) -> u64 {
        self.st.presents.next()
    }

    /// The report of the frame presented last, the one [`App::presented`](super::App::presented)
    /// got most recently: `None` before the first. A poll for an application that would
    /// rather read it in a timer or an event than in the callback.
    pub fn last_present(&self) -> Option<&Presented> {
        self.st.presents.last()
    }

    /// Asks for the whole window to be drawn again, as [`request_redraw`](Self::request_redraw).
    pub fn request_redraw_all(&mut self) {
        self.st.damage.all();
        if self.drawing.is_none() {
            self.st.touched = true;
        }
    }

    /// During [`App::draw`](super::App::draw): `r` holds something in motion, so the animator's
    /// next deadline redraws it. Rectangles are joined; a frame that names none has the whole
    /// window redrawn at the deadline. Outside a draw it does nothing.
    pub fn animating(&mut self, r: Rect) {
        if self.drawing.is_some() {
            self.st.animated.add(r);
        }
    }

    /// The cursor the application wants where the pointer is. The host shows it (and the resize
    /// cursors on the edge band), telling the window only on a change. It ends a raw cursor
    /// ([`set_raw_cursor`](Self::set_raw_cursor)).
    pub fn set_cursor(&mut self, cursor: Cursor) {
        self.st.cursor = cursor;
        #[cfg(windows)]
        self.end_raw_cursor();
    }

    /// The window's animator. Use it during [`App::draw`](super::App::draw), where the host has
    /// begun its frame; its deadline then wakes the loop by itself (see the
    /// [module](super)). Outside a draw no frame is begun: a value given a new target there is
    /// seen at the next frame, and an [`Animator::wake_at`] asked there wakes nothing until some
    /// frame is drawn, since the host reads the animator's deadline only when a frame ends. For
    /// a timer asked from an event, use [`Cx::wake_at`].
    pub fn anim(&mut self) -> &mut Animator {
        self.anim
    }

    /// Asks for [`Event::Wake`](super::Event::Wake) at `at` (the earliest of all asked for
    /// wins), whether or not anything is drawn. It comes once; ask again for a later one. For a
    /// tooltip's delay, a toast's end, a `--seconds` limit.
    pub fn wake_at(&mut self, at: Instant) {
        self.st.deadlines.wake_at(at);
    }

    /// Sets the timer called `name` to `at`, or moves it when one of that name is already
    /// waiting. When it comes the application gets
    /// [`App::timer_fired`](super::App::timer_fired) with its name, once: ask again for a
    /// repeating timer. Named timers are folded into the same one wake-up as
    /// [`wake_at`](Self::wake_at) and the animator's deadline, so several of them (a caret's
    /// blink, an autosave, a toast's end) still cost one `WaitUntil`; the loop sleeps until the
    /// earliest. An instant already past is due at the next turn of the loop, even when set
    /// from [`App::timer_fired`](super::App::timer_fired): a timer set during a turn waits for
    /// the next one, so re-arming at [`now`](Self::now) cannot spin the loop.
    ///
    /// A name is just a string the application chooses; setting it twice moves that one timer.
    /// Timers keep running while the window is hidden ([`hide_window`](Self::hide_window)).
    pub fn timer_at(&mut self, name: &str, at: Instant) {
        self.timers.set(name, at);
    }

    /// Cancels the named timer `name`; true when one was waiting. A timer that has already
    /// come is not cancelled (it is gone).
    pub fn cancel_timer(&mut self, name: &str) -> bool {
        self.timers.cancel(name)
    }

    /// The named timers themselves, for a widget that keeps one by its instant.
    pub(crate) fn named_timers(&mut self) -> &mut NamedTimers {
        self.timers
    }

    /// Hides the window but keeps the loop alive (close to tray): timers and worker messages
    /// still come, and the application still gets every call, but no frame is drawn or
    /// presented until [`show_window`](Self::show_window). The window is not minimized and not
    /// closed: its place, size and state stay as they were. This needs no tray icon of its
    /// own; showing the window again is the application's (a tray icon, a second launch, a
    /// global shortcut), which the host does not provide.
    ///
    /// **On Wayland this does nothing.** A Wayland window is a surface of its own and winit's
    /// `set_visible` is a no-op there, so hiding it would only freeze it. The flag is not set
    /// and the window keeps drawing; an application that offers close to tray must not rely on
    /// it hiding there ([`hidden`](Self::hidden) stays false). Windows and macOS hide it.
    pub fn hide_window(&mut self) {
        if !super::run::can_hide(self.window) {
            return;
        }
        if !self.st.vis.app_hidden() {
            self.st.children.hide_parent(&mut self.st.vis);
            self.st.show = false;
            let window = self.window;
            super::run::quietly(self.st.background, || window.set_visible(false));
            // A window that is not on screen has no keyboard.
            self.st.focused = false;
            self.st.on_screen = false;
        }
    }

    /// Shows a window hidden by [`hide_window`](Self::hide_window) again. The host draws and
    /// presents it once while it is still hidden, then shows it, so the client area is never
    /// seen undrawn; the whole window is drawn because it may have been resized or covered
    /// while away. The keyboard is read again (a window hidden from launch has none). Nothing
    /// when the window was not hidden by the application.
    pub fn show_window(&mut self) {
        if self.stands_in() {
            return;
        }
        if self.st.vis.app_hidden() {
            self.st.show = true;
            self.st.damage.all();
        }
    }

    /// Whether the application hid the window with [`hide_window`](Self::hide_window).
    pub fn hidden(&self) -> bool {
        self.st.vis.app_hidden()
    }

    /// The time the host read for this call (a frame's time during a draw): what a model is
    /// given instead of reading a clock.
    pub fn now(&self) -> Instant {
        self.now
    }

    /// The window's own [`Gfx`] (its fonts, shaping and glyph caches), for measuring or
    /// hit-testing shaped text in an event: a press placed in a field
    /// ([`FieldInput`](crate::textfield::FieldInput)), a settings form's pointer. It is the
    /// same `Gfx` the frames are drawn with, so text is measured as it was drawn (the same
    /// fonts, [`Config::fonts`](super::Config::fonts) included) and no second set of font
    /// caches is kept. Lent for every call outside a draw: an event, a message, a named timer,
    /// [`App::start`](super::App::start) and the accessibility tree.
    ///
    /// `None` during [`App::draw`](super::App::draw), where the painter already holds it: use
    /// the painter's `gfx` field there. Borrowing it costs nothing: it is a reference the host
    /// hands in with the call, not a lock, so nothing here can panic or block.
    pub fn gfx(&mut self) -> Option<&mut Gfx> {
        let fonts = self.st.fonts;
        self.gfx.as_deref_mut().map(|g| g.get(fonts))
    }

    /// The scale: device px per logical px.
    pub fn scale(&self) -> f32 {
        self.st.scale
    }

    /// The client area, logical px.
    pub fn size(&self) -> (f32, f32) {
        self.st.size
    }

    /// The margin between the window's surface and its content, logical px: how far the
    /// content's top-left corner lies in from the surface's on each side. 0 without a
    /// client-drawn shadow (Windows, macOS, a build without `host-shadow` and `client-margin`,
    /// KWin's route, no route at all) and on Wayland while the window is maximized, tiled or
    /// fullscreen (the surface is the content then). On X11's client route the margin stays
    /// in force in those states too (it then lies off screen or over a neighbour, cleared to
    /// transparent), and so does this answer, since the surface is still larger by it.
    ///
    /// Under the margin winit's `inner_size`, `App::raw`'s events, [`Self::window`] and
    /// `window_state::capture` are in surface coordinates, and [`Self::size`] and every event
    /// the host itself gives are in content coordinates: subtract the margin from a raw surface
    /// position to get the content's. In device px it is `(margin() * scale()).round()`,
    /// exactly. As of the last resize or change of scale.
    pub fn margin(&self) -> f32 {
        super::margin::Inset { m: self.st.margin }.logical(self.st.scale)
    }

    /// Whether the window manager holds the window to a size of its own: maximized, tiled
    /// (snapped to a screen edge or corner) or fullscreen, as far as the host can tell. An
    /// application that remembers its window's size keeps only a size from a window that is none
    /// of these. winit tells maximized and fullscreen apart but not tiled; this does, on Linux
    /// with `host-shadow` and `client-margin` while the client-drawn shadow is in force (on Wayland
    /// a margin of 0, on X11 the window manager's `_NET_WM_STATE` and `_GTK_EDGE_CONSTRAINTS`).
    /// Elsewhere (Windows, macOS, KWin's route, no shadow) it is false: there the host cannot
    /// tell, so check `maximized` and `fullscreen` too. As of the last resize or change of scale.
    pub fn tiled(&self) -> bool {
        self.st.tiled
    }

    /// The content's rectangle on the desktop, physical screen px (as `place::outer` and
    /// `window_state` measure): the surface's position moved in by the margin
    /// ([`Self::margin`]), and the content's size, which is [`Self::size`] at the scale. Without a
    /// margin it is the client area. `None` where the system does not tell a window its position:
    /// on Wayland always, and wherever winit's `inner_position` fails.
    pub fn content_rect(&self) -> Option<mdshared_app::sister::Rect> {
        content_rect(self.window, self.st.margin)
    }

    /// Whether the window or a registered native child has the keyboard. True for the first
    /// frame, which is drawn before the window is shown and as the system will show it (see
    /// the [module](super)).
    pub fn focused(&self) -> bool {
        self.st.focused
    }

    /// Whether the window is maximized.
    pub fn maximized(&self) -> bool {
        self.st.maximized
    }

    /// Whether high contrast is on, as the host last read it
    /// ([`Event::Contrast`](super::Event::Contrast)). Always false off Windows, where the host
    /// does not read it.
    pub fn high_contrast(&self) -> bool {
        self.st.high_contrast
    }

    /// The modifiers held now.
    pub fn mods(&self) -> Mods {
        self.st.mods
    }

    /// The window's title, as last set.
    pub fn title(&self) -> &str {
        &self.st.title
    }

    /// A proxy that sends [`App::message`](super::App::message)s from any thread.
    pub fn proxy(&self) -> Proxy<M> {
        self.proxy.clone()
    }

    /// The winit window itself, for what the host does not wrap (for example the monitor).
    /// Do not make it visible or change its decorations.
    pub fn window(&self) -> &Window {
        self.window
    }

    /// Opts the window into host-managed input methods. Give `Some(caret)` while an editable
    /// surface has the keyboard, with its caret in logical pixels from the client area's top
    /// left, after any application scrolling or offsets. Give `None` when no editable surface
    /// has focus. Keep `Some(caret)` when the window itself blurs but the same editor is still
    /// selected, so a pending commit can still reach that editor. A negative size or unusable
    /// coordinates skip placement, not permission.
    ///
    /// Update this in the event that moves the caret or in the following draw. The host also
    /// remaps the last area at a new scale. Switching from one caret to another does not
    /// detach IME. If the application wants to discard the old editor's composition before
    /// handing focus over, call [`Self::cancel_ime_composition`] and clear its local preedit.
    /// Do not also set IME permission or placement on [`Self::window`].
    ///
    /// Use reduced [`Event::Key`](super::Event::Key), [`Event::Text`](super::Event::Text) and
    /// [`Event::Preedit`](super::Event::Preedit) for editing, not both raw and reduced events.
    /// Clear a pending preedit on [`Event::ImeDisabled`](super::Event::ImeDisabled).
    /// `FieldInput::event` does this for a hosted field.
    pub fn set_ime_focus(&mut self, caret: Option<Rect>) {
        self.st.ime.set_focus(caret);
    }

    /// Asks Windows to discard the current native composition without detaching IME from
    /// the window. Call before switching editors if the old composition should be dropped,
    /// and clear the corresponding editor's local preedit. The new caret can be supplied in
    /// the same call to the application; no intermediate `set_ime_focus(None)` is needed.
    ///
    /// Returns true if the input method accepted the request. Returns false if host-managed
    /// IME is not allowed, the system has no usable input context, or this is not Windows.
    pub fn cancel_ime_composition(&mut self) -> bool {
        #[cfg(windows)]
        {
            self.st.ime.allowed() && crate::platform::ime::cancel(self.window)
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    pub(crate) fn ime_managed(&self) -> bool {
        self.st.ime.managed()
    }

    /// Reports what this window's backend can do with native children. Available from
    /// [`App::start`](super::App::start), before creating or registering a child. A Win32
    /// window supports all five operations. AppKit supports embedding and parking.
    /// The GTK host on X11 or XWayland supports embedding and parking when both toolkits
    /// are on the same X server. Native Wayland and unavailable handles report no support. Registration requires
    /// [`Config::native_children`](super::Config::native_children).
    pub fn child_window_capabilities(&self) -> Capabilities {
        self.st.children.capabilities()
    }

    /// Registers a Win32 child of [`window`](Self::window) on this thread, without taking
    /// ownership or changing the window yet. Enable [`Config::native_children`](super::Config::native_children)
    /// first and create the child hidden or already outside the client area. Give it a slot in
    /// `draw`; unregister before destroying or reparenting it, so a reused native handle cannot
    /// stand for an earlier child.
    /// Linux and macOS return [`ChildError::Unsupported`].
    pub fn register_child(&mut self, child: RawWindowHandle) -> Result<ChildId, ChildError> {
        self.st.children.register(self.window, child, None)
    }

    /// Registers a borrowed macOS view, such as wry's `WebViewExtMacOS::webview()`, after
    /// it was built as a child of [`window`](Self::window). Enable
    /// [`Config::native_children`](super::Config::native_children) and create the child
    /// hidden or offscreen. The view must be a direct subview of winit's view on the main
    /// thread, or this returns [`ChildError::InvalidWindow`]. A live view can be registered
    /// once. Returns [`ChildError::Disabled`] if native child management is off.
    ///
    /// The host keeps a weak reference and owns the view's frame while registered. A view
    /// found detached or destroyed makes its id stale. Give the child a logical slot in
    /// `draw` with [`Self::place_child`]. To draw a menu or modal across the slot, hide or
    /// park the child and draw a placeholder beneath the overlay.
    #[cfg(target_os = "macos")]
    pub fn register_appkit_child(
        &mut self,
        child: &objc2_app_kit::NSView,
    ) -> Result<ChildId, ChildError> {
        let proxy = self.proxy.0.clone();
        self.st
            .children
            .register_appkit(self.window, child, move || {
                let _ = proxy.send_event(super::Wake::ChildFocus);
            })
    }

    /// Creates a hidden, application-owned X11 container directly inside the host window.
    /// Pass its borrowed Xlib handle to wry's `build_as_child`, then register this outer
    /// window with [`Self::register_x11_child`]. Keep the owner alive until the engine has
    /// been dropped and the container unregistered. Returns [`ChildError::Unsupported`]
    /// outside a GTK host on X11 or XWayland, and [`ChildError::Disabled`] if child
    /// management is off.
    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub fn create_x11_child_container(
        &self,
    ) -> Result<crate::child_window::X11ChildContainer, ChildError> {
        self.st.children.create_x11_container()
    }

    /// Registers a borrowed, initially hidden or offscreen, direct X11 child. The host
    /// validates the XID on its X server and owns the container's bounds and mapping while
    /// registered. For an engine with a separate inner window, supply an adapter that
    /// sizes it at container-local (0, 0) in device pixels. If its sizing API only accepts
    /// integer logical pixels, round the size up and let the outer window clip it.
    ///
    /// Use [`Self::place_child`] during draw. A destroyed or reparented window makes the
    /// id stale. Unregister before destroying or reparenting the container yourself.
    /// Under the X11 shadow's margin (`client-x11`) the host replaces the window's X Shape
    /// bounding region with the content's rounded rectangle while it is registered, and
    /// removes it when it is unregistered.
    /// Returns [`ChildError::Unsupported`] outside the GTK X11 host or for a non-X11 handle,
    /// [`ChildError::Disabled`] if child management is off, or [`ChildError::InvalidWindow`]
    /// for an XID that does not name a live direct X11 child.
    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub fn register_x11_child(
        &mut self,
        child: RawWindowHandle,
        bounds: Option<Rc<dyn SetBounds>>,
    ) -> Result<ChildId, ChildError> {
        self.st.children.register_x11(child, bounds)
    }

    /// Registers a Win32 child of [`window`](Self::window) for its focus alone: the host says
    /// [`Event::ChildFocus`](super::Event::ChildFocus) with the id when the keyboard goes to
    /// that window (or to a window inside it) and `ChildFocus(None)` when it comes back,
    /// instead of taking the move for the whole window losing the keyboard
    /// ([`Event::Focus`](super::Event::Focus)`(false)`, with the modifiers reset and held
    /// presses dropped). Nothing else is done to the window: the host never moves, shows,
    /// hides, covers or captures it, and [`place_child`](Self::place_child) and the other
    /// child calls answer [`ChildError::UnknownChild`] for its id.
    ///
    /// Meant for the window a WebView2 in composition mode keeps for the keyboard (a 0 x 0
    /// `Chrome_WidgetWin_0` that is a direct child of the host's window): the page is shown
    /// by a layer ([`create_layer`](Self::create_layer)), and this makes the host see the
    /// keyboard in the page as a move within its window. Keys pressed in the page go to that
    /// window and to WebView2's own events (`AcceleratorKeyPressed`); the host neither sees
    /// nor stops them. A press in the host's window takes the keyboard back, as for a child
    /// registered with [`register_child`](Self::register_child), except, with
    /// [`Config::layers`](super::Config::layers), a press on a layer's content with nothing
    /// drawn over it.
    ///
    /// Needs [`Config::native_children`](super::Config::native_children) or, with the feature
    /// `layers`, `Config::layers`: [`ChildError::Disabled`] otherwise. The window must be a
    /// live direct child on this thread ([`ChildError::InvalidWindow`]) that is not registered
    /// already ([`ChildError::AlreadyRegistered`]). [`unregister_child`](Self::unregister_child)
    /// ends it; do that before the window is destroyed. Linux answers
    /// [`ChildError::Unsupported`].
    ///
    /// macOS, with the feature `layers` and `Config::layers`: `child` is an AppKit handle whose
    /// view is a layer's target ([`LayerTarget::visual`](super::LayerTarget::visual)), and the
    /// child has the keyboard while the key window's first responder is that view or one inside
    /// it (the `WKWebView` put there, or its own subviews). Any other view is
    /// [`ChildError::InvalidWindow`] (a raw pointer to a view the host does not hold carries no
    /// lifetime). Unregister it before the layer is removed or rebuilt, and register the new
    /// target after [`Event::LayersRebuilt`](super::Event::LayersRebuilt). Without
    /// `Config::layers` macOS answers [`ChildError::Unsupported`], as before.
    pub fn register_focus_child(&mut self, child: RawWindowHandle) -> Result<ChildId, ChildError> {
        #[cfg(windows)]
        {
            #[cfg(feature = "layers")]
            let also = self.st.layers.is_some();
            #[cfg(not(feature = "layers"))]
            let also = false;
            self.st.children.register_focus(self.window, child, also)
        }
        #[cfg(all(target_os = "macos", feature = "layers"))]
        {
            use winit::raw_window_handle::RawWindowHandle;
            // Without layers macOS has nothing to register here, as before.
            let Some(layers) = self.st.layers.as_ref() else {
                return Err(ChildError::Unsupported);
            };
            // Only a view the host made and holds (a layer's target) is taken: a raw pointer
            // to any other view carries no lifetime.
            let RawWindowHandle::AppKit(handle) = child else {
                return Err(ChildError::InvalidWindow);
            };
            let view = layers
                .target_view(handle.ns_view.as_ptr())
                .ok_or(ChildError::InvalidWindow)?;
            let proxy = self.proxy.0.clone();
            self.st
                .children
                .register_focus_view(self.window, &view, move || {
                    let _ = proxy.send_event(super::Wake::ChildFocus);
                })
        }
        #[cfg(not(any(windows, all(target_os = "macos", feature = "layers"))))]
        {
            let _ = child;
            Err(ChildError::Unsupported)
        }
    }

    /// Like [`register_child`](Self::register_child), with the OS bounds method of an engine
    /// that needs to resize its own contents as well as its outer window. The host uses this
    /// method instead of moving the HWND itself; the host still manages native visibility.
    /// Prefer a [`Weak`](std::rc::Weak) reference from the adapter to that engine.
    pub fn register_child_with_bounds(
        &mut self,
        child: RawWindowHandle,
        bounds: Rc<dyn SetBounds>,
    ) -> Result<ChildId, ChildError> {
        self.st.children.register(self.window, child, Some(bounds))
    }

    /// Stops managing `child` and forgets any pending placement, without hiding or destroying it.
    /// On X11, returns keyboard focus to the host if the child subtree owns it.
    /// Returns false if it was not registered.
    pub fn unregister_child(&mut self, child: ChildId) -> bool {
        self.st.children.remove(child)
    }

    /// During [`App::draw`](super::App::draw), submits a logical slot for `child`. A frame applies
    /// the last submission for each child before presenting, even with several damage pieces.
    /// Omitting a child leaves its last placement alone. Submit `Hidden` when changing to a page
    /// without it and include the old and new slots in the frame's damage when they need repainting.
    /// A failed native move is not cached; the host attempts to hide the child and a later
    /// submission can try again. The application must not move or hide a registered child itself.
    pub fn place_child(
        &mut self,
        child: ChildId,
        slot: Rect,
        visibility: ChildVisibility,
    ) -> Result<(), ChildError> {
        if self.drawing.is_none() {
            return Err(ChildError::NotDrawing);
        }
        self.st.children.place(child, slot, visibility)
    }

    /// During [`App::draw`](super::App::draw), submits the final slot of a move or drag.
    /// For a child with a cover enabled, this makes one fresh capture attempt even while
    /// moves are being throttled. A shown child can be submitted again at its applied slot
    /// without sending duplicate bounds. A successful cover begins a fresh timeout and uses
    /// the usual readiness ticket. A later submission in the same frame replaces this one.
    /// For children with the cover off, this behaves like [`Self::place_child`].
    pub fn place_child_final(
        &mut self,
        child: ChildId,
        slot: Rect,
        visibility: ChildVisibility,
    ) -> Result<(), ChildError> {
        if self.drawing.is_none() {
            return Err(ChildError::NotDrawing);
        }
        self.st
            .children
            .place_for_frame(child, slot, visibility, true)
    }

    /// Chooses what the host does around `child`'s moves from now on: [`ChildPresentOrder::Reveal`]
    /// (the default) or [`ChildPresentOrder::MoveThenPresent`], for an application that paints
    /// the child itself before it shows or moves it (mdmail's reader WebView2) and does not want
    /// the host's reveal of the window's pixels. It touches only `child`; every other child, and
    /// a child never given a choice, keeps the default. Callable at any time, not only in `draw`.
    /// On a backend without reveal support, all children move before the regular present.
    pub fn set_child_present_order(
        &mut self,
        child: ChildId,
        order: ChildPresentOrder,
    ) -> Result<(), ChildError> {
        self.st.children.set_order(child, order)
    }

    /// Enables a still cover for a registered Windows child that moves between two shown
    /// rectangles. Pass `None` to disable it and release any current cover. Each child starts
    /// with the cover off. The existing present order still applies. Returns
    /// [`ChildError::UnknownChild`] for an id that is no longer registered.
    pub fn set_child_cover(
        &mut self,
        child: ChildId,
        option: Option<CoverUntilReady>,
    ) -> Result<(), ChildError> {
        self.st.children.set_cover(child, option)
    }

    /// The current cover's ticket and target bounds in device pixels. Read this in
    /// [`App::presented`](super::App::presented) after the move and keep the ticket with the
    /// child's request to draw at those bounds. Gives `None` for an unknown child, an
    /// uncovered child, or a move the host could not cover.
    pub fn child_cover_target(&self, child: ChildId) -> Option<(CoverTicket, DeviceBounds)> {
        self.st.children.cover_target(child)
    }

    /// Releases the cover and requests a repaint after the child reports that it has drawn
    /// at the ticket's target size. Returns whether a cover was released. Old tickets,
    /// repeated acknowledgements and unknown children are ignored.
    pub fn child_ready(&mut self, child: ChildId, ticket: CoverTicket) -> bool {
        self.st.children.ready(child, ticket)
    }

    /// During [`App::draw`](super::App::draw), asks for [`ChildPresentOrder::MoveThenPresent`] for
    /// `child` in this frame only, whatever its setting: the host moves it and presents, writing
    /// nothing for it first. The next frame is back to the child's own setting unless this is
    /// called again. Meant for a frame the application knows its own priming covers, such as each
    /// frame of a drag-resize of a panel beside a visible child.
    pub fn keep_child_order_this_frame(&mut self, child: ChildId) -> Result<(), ChildError> {
        if self.drawing.is_none() {
            return Err(ChildError::NotDrawing);
        }
        self.st.children.keep_order_once(child)
    }

    /// Prints the still-shown child at its last applied placement, even if this frame has
    /// queued a hide. Call once before covering it, then keep and draw the returned opaque
    /// RGBA image under the overlay. For a composed parent capture, call before presenting
    /// the overlay, or it may already be in the image. The native call is synchronous and may fail or return
    /// incomplete pixels for some children; the application decides its fallback. Never
    /// captures implicitly. An input bitmap over 64 MiB is refused, including for a parent crop.
    /// Returns [`ChildError::Unsupported`] for a registered child on AppKit.
    pub fn capture_child(
        &self,
        child: ChildId,
        source: CaptureSource,
    ) -> Result<Image, ChildError> {
        self.st.children.capture(child, source)
    }

    /// Makes the next press count as a single click, whatever came before it: the presses
    /// already counted are forgotten. Call it while handling a press that was used up
    /// dismissing something (a popover, a menu): a second click right after it, at the same
    /// place and within the double-click time, would otherwise arrive as
    /// [`Event::Press`](super::Event::Press) with `clicks` 2 and act as a double click on what
    /// the dismissing click never reached. It has no other effect, and the forgetting ends with
    /// the next press, so it does not outlive that.
    /// [`Popover::on_event`](crate::flyout::popover::Popover::on_event) calls it itself.
    pub fn forget_click(&mut self) {
        self.st.forget_click = true;
    }

    /// Starts moving the window with the pointer: call it from the
    /// [`Event::Press`](super::Event::Press) of the left button on the title row. Nothing when
    /// the system refuses.
    pub fn drag_window(&mut self) {
        if self.stands_in() {
            return;
        }
        let _ = self.window.drag_window();
    }

    /// Does what a double click on the title row does on this system
    /// ([`window::title_double_click`]).
    /// In the background ([`Config::background`](super::Config::background)) it neither
    /// activates nor raises the window.
    /// Nothing for a window that cannot be resized ([`Config::resizable`](super::Config::resizable)).
    pub fn title_double_click(&mut self) {
        if !self.st.resizable {
            return;
        }
        let window = self.window;
        super::run::quietly(self.st.background, || window::title_double_click(window));
    }

    /// Maximizes the window, or restores it when it is maximized (the caption's middle button).
    /// In the background ([`Config::background`](super::Config::background)) it neither
    /// activates nor raises the window.
    /// Nothing for a window that cannot be resized ([`Config::resizable`](super::Config::resizable)).
    pub fn toggle_maximize(&mut self) {
        if !self.st.resizable {
            return;
        }
        let window = self.window;
        super::run::quietly(self.st.background, || {
            window.set_maximized(!window.is_maximized());
        });
    }

    /// Minimizes the window. In the background
    /// ([`Config::background`](super::Config::background)) on Windows it is minimized without
    /// activating the next window (`SW_SHOWMINNOACTIVE`), so the foreground stays where it was.
    ///
    /// A window with an owner has no taskbar button to come back from: its outermost owner is
    /// minimized, and it goes off the screen with it.
    pub fn minimize(&mut self) {
        if self.stands_in() {
            return;
        }
        if self.st.owner.is_some() {
            self.desk.minimize = Some(self.desk.book.root(self.st.key));
            return;
        }
        #[cfg(windows)]
        if self.st.background
            && let Some(h) = super::run::hwnd(self.window)
        {
            crate::platform::background::minimize(h);
            // winit reads the window's state first and finds it minimized already: this only
            // brings its own record up to date, and shows nothing.
            self.window.set_minimized(true);
            return;
        }
        self.window.set_minimized(true);
    }

    /// Brings the window back: a minimized one to how it was before (maximized or not), else a
    /// maximized one to its normal size. Nothing for a window that is neither.
    ///
    /// **On Wayland this does nothing**, also for a maximized window: winit cannot tell whether
    /// a window is minimized there, and taking the maximized state off a minimized one would
    /// change how it comes back. [`toggle_maximize`](Self::toggle_maximize) restores a
    /// maximized window there.
    ///
    /// **On X11 in the background, a minimized window stays minimized.** The only way winit
    /// brings one back there asks the window manager to activate it, so nothing is done:
    /// [`window`](Self::window)`().is_minimized()` stays `Some(true)`, no event comes and no
    /// frame is drawn until a person brings the window back (its taskbar entry). A maximized
    /// window that is not minimized is brought to its normal size as elsewhere.
    ///
    /// In the background ([`Config::background`](super::Config::background)) it neither activates nor
    /// raises the window.
    pub fn restore(&mut self) {
        if self.stands_in() {
            return;
        }
        let window = self.window;
        #[cfg(windows)]
        if self.st.background
            && window.is_minimized() == Some(true)
            && let Some(h) = super::run::hwnd(window)
        {
            crate::platform::background::restore(h);
            // As in `minimize`: winit finds the window restored already and only updates its
            // own record.
            window.set_minimized(false);
            return;
        }
        let step = restore_step(
            window.is_minimized(),
            window.is_maximized(),
            self.st.background && super::run::on_x11(window),
        );
        super::run::quietly(self.st.background, || match step {
            Restore::Unminimize => window.set_minimized(false),
            Restore::Unmaximize => window.set_maximized(false),
            Restore::Nothing => {}
        });
    }

    /// Puts the window where the settings value `saved` says it was when
    /// [`window_state::Saver`](crate::window_state::Saver) (or
    /// [`window_state::capture`](crate::window_state::capture)) wrote it: on its monitor if that
    /// still exists, else on the nearest, at that monitor's scale, shrunk and moved onto its
    /// work area, and maximized if it was
    /// ([`window_state::restore_place`](crate::window_state::restore_place), which under KDE on
    /// Wayland has KWin maximize after its move). Call it from
    /// [`App::start`](super::App::start), while the window is still hidden, so that it is first
    /// seen in its place. True when the window was placed.
    ///
    /// False, and nothing done, when the value does not read (a first start, a damaged
    /// settings line) or the desktop does not let a window be placed (Wayland outside KDE):
    /// the window then opens at [`Config::size`](super::Config::size) where the system puts it.
    /// In the background ([`Config::background`](super::Config::background)) it neither
    /// activates nor raises the window. The size the host reports follows by an
    /// [`Event::Resize`](super::Event::Resize).
    ///
    /// False too under KDE on Wayland while more than one window is open: KWin is asked by
    /// process there and would move them all.
    pub fn restore_place(&mut self, saved: &str) -> bool {
        if self.stands_in() {
            return false;
        }
        if self.has_company() && !super::run::can_hide(self.window) {
            return false;
        }
        let window = self.window;
        super::run::quietly(self.st.background, || {
            // One call for both: under KDE on Wayland the move is KWin's, a moment later, and
            // a maximize made here after it would be undone by it.
            crate::window_state::restore_place(window, saved).is_some()
        })
    }

    /// Whether the window is kept in the background
    /// ([`Config::background`](super::Config::background)).
    pub fn background(&self) -> bool {
        self.st.background
    }

    /// Ends the loop after this call: every window closes and [`run`](super::run) returns. A
    /// message a worker sends after this is dropped ([`Proxy::send`]). To close one window and
    /// go on, see [`close_window`](Self::close_window).
    pub fn exit(&mut self) {
        self.desk.exit = true;
    }

    /// Sets the window's title (the taskbar's, and the default accessibility tree's).
    pub fn set_title(&mut self, title: &str) {
        if self.st.title != title {
            self.st.title = title.to_string();
            self.window.set_title(title);
        }
    }

    /// Where the maximize caption button is drawn (logical px), so Windows 11 shows the snap
    /// layouts over it ([`snap`](crate::snap)); `None` while it is not there to press (a dialog
    /// over it). Sent to the system only on a change, and again after a change of scale. The
    /// resize band is off over it. Set it in [`App::start`](super::App::start) as well as
    /// where it is drawn: the system is told by a frame change, which a first frame drawn with
    /// it set in `draw` would then draw again.
    pub fn set_maximize_button(&mut self, rect: Option<Rect>) {
        self.st.snap = rect;
    }

    /// The places (logical px) where a press is the application's even on any in-client resize
    /// band of a restored window: a scroll bar along a top edge, or along the right or bottom on
    /// a route without an outer resize frame (Linux without `client-margin`), or a row of buttons
    /// along an edge. On Windows the left, right and bottom resize bands sit outside the visible
    /// window automatically, and on Linux with `client-margin` all four do, so only the remaining
    /// in-client band is affected. Replaces the places given before; an empty list gives the band
    /// back everywhere. The snap rectangle ([`set_maximize_button`](Self::set_maximize_button))
    /// is left out of the band anyway. Use [`add_no_resize`](Self::add_no_resize) or
    /// [`add_no_resize_bars`](Self::add_no_resize_bars) to append rectangles from several panes.
    pub fn set_no_resize(&mut self, places: &[Rect]) {
        self.st.no_resize.clear();
        self.st.no_resize.extend_from_slice(places);
    }

    /// Appends `rect` (logical px) to the places kept off the in-client resize band
    /// ([`set_no_resize`](Self::set_no_resize)), without clearing earlier ones. Empty, non-finite
    /// or already-listed rectangles are ignored. Call [`set_no_resize`](Self::set_no_resize) with
    /// `&[]` (or the window's fixed chrome rectangles) when layout changes, then add each pane's
    /// edge controls or scrollbars.
    pub fn add_no_resize(&mut self, rect: Rect) {
        if rect.x.is_finite()
            && rect.y.is_finite()
            && rect.w.is_finite()
            && rect.h.is_finite()
            && rect.w > 0.0
            && rect.h > 0.0
            && !self.st.no_resize.contains(&rect)
        {
            self.st.no_resize.push(rect);
        }
    }

    /// Appends the visible track rectangles of `bars` (`ScrollArea::bars`, `Rows::thumb`,
    /// `Sections::thumb`, `scroll::scrollbars`) to the places kept off the in-client resize band
    /// ([`add_no_resize`](Self::add_no_resize)).
    pub fn add_no_resize_bars(&mut self, bars: crate::scroll::Bars) {
        if let Some((track, _)) = bars.0 {
            self.add_no_resize(track);
        }
        if let Some((track, _)) = bars.1 {
            self.add_no_resize(track);
        }
    }

    /// The backdrop wanted behind the chrome: Mica, Acrylic or `Off` (the default). `pal` is the
    /// palette the chrome is drawn in: its flat colour is what is taken out of the chrome
    /// ([`frost::key_colour`]). A change of either redraws the whole window. The backdrop is used
    /// only on Windows, never under high contrast, only while the system shows one, and only
    /// while the window has the keyboard; off Windows nothing is shown (see the
    /// [module](super)).
    pub fn set_backdrop(&mut self, backdrop: Backdrop, pal: &Palette) {
        if self.st.backdrop != backdrop || self.st.pal != *pal {
            self.st.backdrop = backdrop;
            self.st.pal = *pal;
            self.st.damage.all();
        }
    }

    /// How much of the chrome's flat colour stays over the backdrop, 0 (none: all backdrop) to
    /// 255 (opaque), in place of the backdrop's own (Mica 0, Acrylic 150, [`crate::frost::veil`]): for
    /// an application whose backdrop strength is a setting. `None` (the default) goes back to
    /// the backdrop's own. A change redraws the whole window; nothing else is asked of the
    /// system.
    pub fn set_backdrop_veil(&mut self, veil: Option<u8>) {
        if self.st.veil != veil {
            self.st.veil = veil;
            self.st.damage.all();
        }
    }

    /// Whether the chrome is frosted in the frame being drawn ([`Cx::frost`] marks it then).
    /// Always false off Windows and outside a draw.
    pub fn frosted(&self) -> bool {
        self.drawing.is_some_and(|(_, on)| on)
    }

    /// During [`App::draw`](super::App::draw), after drawing a chrome region `r` (logical px)
    /// flat and before drawing anything over it (a menu, a tooltip): lets the backdrop through
    /// it ([`frost::mark`]), within the frame's damage. Nothing while the chrome is not
    /// frosted, or outside a draw.
    pub fn frost(&mut self, p: &mut Painter, r: Rect) {
        let Some((clip, true)) = self.drawing else {
            return;
        };
        let d = p.dev_rect(r);
        let cut = (
            d.0.max(clip.0),
            d.1.max(clip.1),
            d.2.min(clip.2),
            d.3.min(clip.3),
        );
        if cut.0 < cut.2 && cut.1 < cut.3 {
            frost::mark(p.bmp, cut);
        }
    }

    /// The dark title-bar mode of Windows; see [`Config::dark`](super::Config::dark). The mode
    /// set here is kept from now on through the system's settings changes, which would
    /// otherwise put the system's own mode back on the window: an application that pins dark
    /// or light calls it once, and one that follows the system calls it from
    /// [`Event::Theme`](super::Event::Theme).
    pub fn set_dark(&mut self, dark: bool) {
        let pinned = super::run::dark_kept(self.window);
        if super::run::must_style(self.st.dark, dark, pinned) {
            self.st.dark = dark;
            super::run::style(self.window, dark, self.st.corners);
        }
        super::run::keep_dark(self.window, dark);
    }

    /// Something in the accessibility tree changed: the host asks
    /// [`App::accessibility`](super::App) again after this call, or after the frame when the
    /// call is followed by one. During [`App::draw`](super::App::draw), after that frame: so a
    /// layout made in `draw`, or moved by an animation, reaches the tree. Nothing without `a11y`.
    pub fn accessibility_changed(&mut self) {
        self.st.touched = true;
    }

    /// Whether a request for `node` (an [`Event::Action`](super::Event::Action), through
    /// [`a11y::request`](crate::a11y::request) and
    /// [`Request::node`](crate::a11y::Request::node)) is for a node an assistive technology can
    /// reach in the tree as last built: it is in that tree and neither it nor an ancestor is
    /// hidden ([`Tree::accepts`](crate::a11y::Tree::accepts)). The host delivers every action
    /// as it comes, so an application with a popup or a modal dialog open asks first, and
    /// returns when the answer is no: a client that kept an element behind the popup cannot
    /// then press it.
    ///
    /// It looks at the host's tree for a moment. Called from [`App::accessibility`](super::App),
    /// while the tree is being built, it cannot look and says true. Where no adapter serves the
    /// tree (every system but Windows so far) no request arrives, and the answer is true.
    #[cfg(feature = "a11y")]
    pub fn accessibility_accepts(&self, node: accesskit::NodeId) -> bool {
        #[cfg(windows)]
        {
            self.st
                .access
                .try_lock()
                .map_or(true, |access| access.tree.accepts(node))
        }
        #[cfg(not(windows))]
        {
            let _ = node;
            true
        }
    }
}

/// The rectangle of `window`'s content on the desktop, with the shadow's `margin` (device px)
/// left out ([`Cx::content_rect`]).
pub(super) fn content_rect(window: &Window, margin: u32) -> Option<mdshared_app::sister::Rect> {
    let at = window.inner_position().ok()?;
    let size = window.inner_size();
    Some(super::margin::Inset { m: margin }.on_screen((at.x, at.y), (size.width, size.height)))
}

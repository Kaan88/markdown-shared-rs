//! What an application asks of the host about native children of its window: what the backend can
//! do, registering a child, its slot in a frame, its cover and a picture of it. All of it is on
//! [`Cx`], beside the calls of `cx.rs`.
//!
//! Deliberately not here: the children themselves (`children.rs`) and the types that name them
//! ([`child_window`](super::child_window)).

use std::rc::Rc;

use mdshared_text::image::Image;
use winit::raw_window_handle::RawWindowHandle;

use super::cx::Cx;
use crate::child_window::{
    Capabilities, CaptureSource, CoverTicket, CoverUntilReady, DeviceBounds, Error as ChildError,
    Id as ChildId, PresentOrder as ChildPresentOrder, SetBounds, Visibility as ChildVisibility,
};
use crate::gfx::Rect;

impl<M: 'static> Cx<'_, M> {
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
}

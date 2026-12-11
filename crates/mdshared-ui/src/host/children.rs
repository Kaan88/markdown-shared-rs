//! The host's borrowed children: collect placement while painting, apply it once before present.
//!
//! A frame in which a child's placement changes runs in three steps (see
//! [`draw_place_present`](super::run::draw_place_present)): [`Children::plan`] works out every
//! change and what it uncovers or covers ([`Reveal`]), [`Children::reveal`] puts this frame's
//! pixels for those rectangles on screen when the backend supports reveal, and
//! [`Children::apply_plan`] moves the children. The host then presents the frame. A frame with
//! no change plans nothing, reveals nothing and allocates nothing.

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use mdshared_text::Bitmap;
use mdshared_text::image::Image;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use crate::child_window::{
    Capabilities, CaptureSource, CoverTicket, CoverUntilReady, DeviceBounds, Error, Frame, Id,
    Placement, PresentOrder, SetBounds, Visibility,
};
use crate::frost;
use crate::gfx::Rect;
use crate::platform::child_window::{self, NativeChild, NativeCover, Piece};

use super::cover::{Cover, DeviceRect, Request};

#[path = "children/covers.rs"]
mod covers;
use covers::exposed;

/// The last id handed out by any host in this process. Ids are never reused, not even by
/// another host or a later run of the host: an old [`Id`] then names nothing, rather than a
/// child registered with a host that started after it.
static LAST_ID: AtomicU64 = AtomicU64::new(0);

struct Child<T> {
    id: Id,
    native: NativeChild,
    adapter: Option<Rc<dyn SetBounds>>,
    frame: Frame,
    /// The child's standing choice of what the host does around its move.
    order: PresentOrder,
    /// Set during a frame's draw to keep [`PresentOrder::MoveThenPresent`] for that frame's
    /// plan only; `plan` clears it.
    keep_once: bool,
    cover: Cover<T>,
}

pub(super) struct Children<T = NativeCover> {
    enabled: bool,
    capabilities: Capabilities,
    children: Vec<Child<T>>,
    /// Children registered for their focus only ([`Children::register_focus`]): the host
    /// reports the keyboard going to them and coming back, and never places, shows, hides,
    /// covers, reveals or captures them. Kept apart so that nothing that walks `children` sees
    /// them.
    #[cfg(windows)]
    focus_only: Vec<(Id, NativeChild)>,
    can_cover: bool,
    exposed_cover: Option<DeviceRect>,
    #[cfg(target_os = "macos")]
    input_watch: Option<child_window::InputWatch>,
    /// macOS: layer target views registered for their focus alone
    /// ([`Children::register_focus_view`]), and the run-loop observer that wakes the host
    /// when the first responder moves while there are any. Apart from `children` and
    /// `input_watch`, so nothing that walks or drops those sees them.
    #[cfg(all(target_os = "macos", feature = "layers"))]
    focus_views: Vec<(Id, child_window::FocusView)>,
    #[cfg(all(target_os = "macos", feature = "layers"))]
    focus_watch: Option<child_window::InputWatch>,
    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    x11: Option<Rc<child_window::X11Server>>,
}

impl Children {
    pub(super) fn new(enabled: bool) -> Self {
        Self::empty(enabled)
    }

    pub(super) fn apply_plan(&mut self, plan: Plan) {
        self.apply_plan_with(plan, NativeChild::apply);
    }

    #[cfg(test)]
    pub(super) fn with_fakes(n: usize) -> Self {
        Self::fake_children(n)
    }
}

impl<T> Children<T> {
    fn empty(enabled: bool) -> Self {
        Self {
            enabled,
            capabilities: Capabilities::default(),
            children: Vec::new(),
            #[cfg(windows)]
            focus_only: Vec::new(),
            can_cover: false,
            exposed_cover: None,
            #[cfg(target_os = "macos")]
            input_watch: None,
            #[cfg(all(target_os = "macos", feature = "layers"))]
            focus_views: Vec::new(),
            #[cfg(all(target_os = "macos", feature = "layers"))]
            focus_watch: None,
            #[cfg(all(target_os = "linux", feature = "host-gtk"))]
            x11: None,
        }
    }

    pub(super) fn attach(&mut self, window: &impl HasWindowHandle) {
        self.capabilities = child_window::capabilities(window);
    }

    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) fn attach_x11(&mut self, window: &Window, wake: impl Fn() + 'static) {
        if let Ok(server) = child_window::X11Server::new(window, wake) {
            self.x11 = Some(server);
            self.capabilities = child_window::x11_capabilities();
        }
    }

    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) fn x11_fd(&self) -> Option<std::os::fd::RawFd> {
        self.x11.as_ref().filter(|_| self.any()).map(|s| s.fd())
    }

    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) fn drain_x11_events(&self) -> bool {
        self.x11.as_ref().is_some_and(|server| server.drain())
    }

    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) fn menu_server(&self) -> Option<&child_window::X11Server> {
        self.x11.as_deref()
    }

    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) fn create_x11_container(&self) -> Result<child_window::X11ChildContainer, Error> {
        self.x11_server()?.container()
    }

    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) fn register_x11(
        &mut self,
        raw: RawWindowHandle,
        adapter: Option<Rc<dyn SetBounds>>,
    ) -> Result<Id, Error> {
        self.forget_detached();
        let native = NativeChild::from_handle(self.x11_server()?, raw)?;
        self.register_native(native, adapter)
    }

    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    fn x11_server(&self) -> Result<&Rc<child_window::X11Server>, Error> {
        let server = self.x11.as_ref().ok_or(Error::Unsupported)?;
        self.enabled.then_some(server).ok_or(Error::Disabled)
    }

    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) fn forget_detached(&mut self) {
        if let Some(server) = &self.x11 {
            server.drain();
            self.children.retain(|c| c.native.is_live());
        }
    }

    pub(super) fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    pub(super) fn register(
        &mut self,
        window: &Window,
        raw: RawWindowHandle,
        adapter: Option<Rc<dyn SetBounds>>,
    ) -> Result<Id, Error> {
        let native = NativeChild::new(window, raw, self.enabled)?;
        self.register_native(native, adapter)
    }

    /// Registers `raw`, a direct Win32 child of `window` on this thread, for its focus alone:
    /// [`focused`](Self::focused) answers its id while it (or a window inside it) has the
    /// keyboard, and [`focus_parent`](Self::focus_parent) takes the keyboard back from it.
    /// Nothing else is ever done to the window: it is not placed, shown, hidden, covered,
    /// revealed or captured, and no placement can be submitted for its id
    /// ([`Error::UnknownChild`]). Allowed when native children are managed or `also` is true
    /// (the window has composition layers). A window registered either way already is
    /// [`Error::AlreadyRegistered`].
    #[cfg(windows)]
    pub(super) fn register_focus(
        &mut self,
        window: &impl HasWindowHandle,
        raw: RawWindowHandle,
        also: bool,
    ) -> Result<Id, Error> {
        let native = NativeChild::new(window, raw, self.enabled || also)?;
        if self.children.iter().any(|c| c.native == native)
            || self.focus_only.iter().any(|(_, n)| *n == native)
        {
            return Err(Error::AlreadyRegistered);
        }
        let id = self.issue()?;
        self.focus_only.push((id, native));
        Ok(id)
    }

    #[cfg(target_os = "macos")]
    pub(super) fn register_appkit(
        &mut self,
        window: &Window,
        view: &objc2_app_kit::NSView,
        wake: impl Fn() + 'static,
    ) -> Result<Id, Error> {
        let native = NativeChild::from_view(window, view, self.enabled)?;
        let watch = if self.input_watch.is_none() {
            Some(child_window::InputWatch::new(&native, wake).ok_or(Error::InvalidWindow)?)
        } else {
            None
        };
        let id = self.register_native(native, None)?;
        if let Some(watch) = watch {
            self.input_watch = Some(watch);
        }
        self.children.last_mut().unwrap().native.manage_frame();
        Ok(id)
    }

    /// Registers `view`, a layer's target view inside `window`'s view, for its focus
    /// alone: [`focused`](Self::focused) answers its id while the key window's first responder
    /// is it or a view inside it, and [`focus_parent`](Self::focus_parent) takes the keyboard
    /// back from it. Nothing else is ever done to the view. `wake` is called at the end of a
    /// run-loop turn in which the first responder changed. A view registered already is
    /// [`Error::AlreadyRegistered`]; one not in a window, [`Error::InvalidWindow`].
    #[cfg(all(target_os = "macos", feature = "layers"))]
    pub(super) fn register_focus_view(
        &mut self,
        window: &Window,
        view: &objc2_app_kit::NSView,
        wake: impl Fn() + 'static,
    ) -> Result<Id, Error> {
        let parent = child_window::parent_view(window).ok_or(Error::InvalidWindow)?;
        let parent = &*parent;
        if self.focus_views.iter().any(|(_, f)| f.is(view)) {
            return Err(Error::AlreadyRegistered);
        }
        let watch = if self.focus_watch.is_none() {
            Some(child_window::InputWatch::observe(parent, wake).ok_or(Error::InvalidWindow)?)
        } else {
            None
        };
        let id = self.issue()?;
        if let Some(watch) = watch {
            self.focus_watch = Some(watch);
        }
        self.focus_views
            .push((id, child_window::FocusView::new(view, parent)));
        Ok(id)
    }

    /// Retires a detached view's id even if the application later reattaches that view.
    #[cfg(target_os = "macos")]
    pub(super) fn forget_detached(&mut self) {
        self.children.retain(|c| c.native.is_attached());
        if self.children.is_empty() {
            self.input_watch = None;
        }
    }

    fn index(&self, id: Id) -> Option<usize> {
        let index = self.children.iter().position(|c| c.id == id)?;
        #[cfg(any(target_os = "macos", all(target_os = "linux", feature = "host-gtk")))]
        if !self.children[index].native.is_attached() {
            return None;
        }
        Some(index)
    }

    fn register_native(
        &mut self,
        native: NativeChild,
        adapter: Option<Rc<dyn SetBounds>>,
    ) -> Result<Id, Error> {
        if self.children.iter().any(|c| c.native == native) {
            return Err(Error::AlreadyRegistered);
        }
        #[cfg(windows)]
        if self.focus_only.iter().any(|(_, n)| *n == native) {
            return Err(Error::AlreadyRegistered);
        }
        let id = self.issue()?;
        self.children.push(Child {
            id,
            native,
            adapter,
            frame: Frame::default(),
            order: PresentOrder::default(),
            keep_once: false,
            cover: Cover::default(),
        });
        Ok(id)
    }

    /// The next id, unique in the process; [`Error::TooManyChildren`] when they have run out.
    fn issue(&mut self) -> Result<Id, Error> {
        LAST_ID
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |last| {
                last.checked_add(1)
            })
            .map(|last| Id(last + 1))
            .map_err(|_| Error::TooManyChildren)
    }

    pub(super) fn remove(&mut self, id: Id) -> bool {
        #[cfg(any(target_os = "macos", all(target_os = "linux", feature = "host-gtk")))]
        self.forget_detached();
        #[cfg(windows)]
        if let Some(i) = self.focus_only.iter().position(|(f, _)| *f == id) {
            self.focus_only.remove(i);
            return true;
        }
        #[cfg(all(target_os = "macos", feature = "layers"))]
        if let Some(i) = self.focus_views.iter().position(|(f, _)| *f == id) {
            self.focus_views.remove(i);
            if self.focus_views.is_empty() {
                self.focus_watch = None;
            }
            return true;
        }
        if let Some(i) = self.index(id) {
            let mut child = self.children.remove(i);
            exposed(&mut self.exposed_cover, child.cover.clear());
            #[cfg(target_os = "macos")]
            if self.children.is_empty() {
                self.input_watch = None;
            }
            true
        } else {
            false
        }
    }

    pub(super) fn place(
        &mut self,
        id: Id,
        slot: Rect,
        visibility: Visibility,
    ) -> Result<(), Error> {
        self.place_for_frame(id, slot, visibility, false)
    }

    /// Sets `id`'s standing [`PresentOrder`].
    pub(super) fn set_order(&mut self, id: Id, order: PresentOrder) -> Result<(), Error> {
        let i = self.index(id).ok_or(Error::UnknownChild)?;
        self.children[i].order = order;
        Ok(())
    }

    /// Asks for [`PresentOrder::MoveThenPresent`] for `id` in the frame being drawn.
    pub(super) fn keep_order_once(&mut self, id: Id) -> Result<(), Error> {
        let i = self.index(id).ok_or(Error::UnknownChild)?;
        self.children[i].keep_once = true;
        Ok(())
    }

    pub(super) fn capture(&self, id: Id, source: CaptureSource) -> Result<Image, Error> {
        let i = self.index(id).ok_or(Error::UnknownChild)?;
        let child = &self.children[i];
        if !self.capabilities.synchronous_capture {
            return Err(Error::Unsupported);
        }
        let Some(Placement::Shown(bounds)) = child.frame.applied else {
            return Err(Error::NotShown);
        };
        child.native.capture(bounds, source)
    }

    pub(super) fn rescale(&mut self) {
        self.cancel_covers();
        for child in &mut self.children {
            #[cfg(not(target_os = "macos"))]
            child.frame.rescale();
            #[cfg(target_os = "macos")]
            child.frame.parent_changed();
        }
    }

    /// Tells the X11 children where the content lies in the window's surface, before a frame's
    /// [`Children::plan`]: the shadow's margin `m` (device px on every side), the content's
    /// size and its corner radius (device px). A shown X11 child is then placed `m` px further
    /// in and cut to the content's rounded rectangle. When any of the three changed, every child
    /// is placed again in this frame ([`Children::surface_changed`]). A window with no margin
    /// and square corners records no content size: its children are placed and clipped as
    /// before, and a resize alone places none of them again. Nothing on the other backends,
    /// whose children are placed in the content's own coordinates.
    #[cfg_attr(
        not(all(target_os = "linux", feature = "host-gtk")),
        allow(unused_variables)
    )]
    pub(super) fn set_surface(&mut self, m: u32, content: (u32, u32), radius: u32) {
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        {
            let content = if m == 0 && radius == 0 {
                (0, 0)
            } else {
                content
            };
            if let Some(server) = &self.x11
                && server.set_surface(child_window::SurfaceFrame { m, content, radius })
            {
                self.surface_changed();
            }
        }
    }

    /// The window's surface moved under the children (the margin, the content's size or its
    /// corners changed): forget where each child was put, so the next plan places it again
    /// from its last slot even when the application does not submit it again.
    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) fn surface_changed(&mut self) {
        for child in &mut self.children {
            child.frame.surface_moved();
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn resize_appkit(&mut self) {
        for child in &mut self.children {
            child.frame.parent_changed();
        }
    }

    /// Takes every child's submission of this frame and works out which placements change, and
    /// what the window must show before they do ([`Plan::new`]). Nothing moves yet. A frame
    /// with no change gives an empty plan, which allocates nothing.
    pub(super) fn plan(&mut self, scale: f32, client: (u32, u32)) -> Plan {
        let mut changes = Vec::new();
        let mut keep = Vec::new();
        let mut moves = Vec::new();
        let mut covers = Vec::new();
        for (i, child) in self.children.iter_mut().enumerate() {
            let once = std::mem::take(&mut child.keep_once);
            if let Some((to, final_placement)) = child.frame.take_submission(scale, client) {
                let from = child.frame.applied;
                if self.capabilities.move_cover
                    && self.can_cover
                    && let Some(request) = child.cover.request(from, to, client, final_placement)
                {
                    covers.push((i, request));
                }
                if from == Some(to) {
                    continue;
                }
                changes.push((i, from, to));
                if !self.capabilities.reveal {
                    continue;
                }
                if once || child.order == PresentOrder::MoveThenPresent {
                    keep.push(i);
                } else if child.order == PresentOrder::RevealWithStrips && is_visible_move(from, to)
                {
                    moves.push((i, from, to));
                }
            }
        }
        if !self.capabilities.reveal {
            return Plan {
                changes: changes.into_iter().map(|(i, _, to)| (i, to)).collect(),
                covers,
                ..Plan::default()
            };
        }
        let mut plan = Plan::with_orders(changes, client, &keep);
        plan.covers = covers;
        if !moves.is_empty() {
            let occupied: Vec<(usize, DeviceBounds)> = self
                .children
                .iter()
                .enumerate()
                .filter_map(|(i, c)| match c.frame.applied {
                    Some(Placement::Shown(b)) => Some((i, b)),
                    _ => None,
                })
                .collect();
            plan.add_strips(&moves, &occupied, client);
        }
        plan
    }

    /// Puts this frame's pixels for `plan`'s [`Reveal`] rectangles straight into the window,
    /// before any child moves. The clip protects each visible child unless it is leaving the
    /// client area or owns a strip in the strip pass. `key` takes the frosted
    /// chrome's flat colour out, as the present does. Nothing at all for a plan that reveals
    /// nothing. `Some(ok)` is the platform's answer when a reveal was needed (false when no
    /// child's handles resolve or when a call or piece fails).
    pub(super) fn reveal(
        &self,
        plan: &Plan,
        bmp: &Bitmap,
        key: Option<&frost::Key>,
    ) -> Option<bool> {
        self.reveal_with(plan, bmp, key, NativeChild::reveal)
    }

    fn reveal_with(
        &self,
        plan: &Plan,
        bmp: &Bitmap,
        key: Option<&frost::Key>,
        mut write: impl FnMut(&NativeChild, &[&NativeChild], &[Piece]) -> Option<bool>,
    ) -> Option<bool> {
        if plan.reveal.is_empty() {
            return None;
        }
        let mut write = |lifted: &[&NativeChild], pieces: &[Piece]| {
            self.children
                .iter()
                .find_map(|child| write(&child.native, lifted, pieces))
                .unwrap_or(false)
        };
        let native = |&i: &usize| self.children.get(i).map(|c| &c.native);
        let mut ok = true;
        if !plan.reveal.rects.is_empty() {
            let pieces: Vec<_> = plan
                .reveal
                .rects
                .iter()
                .filter_map(|&r| super::frame::rect_pixels(bmp, r, key))
                .collect();
            let lifted: Vec<_> = plan.reveal.lifted.iter().filter_map(native).collect();
            ok &= write(&lifted, &pieces);
        }
        if !plan.reveal.strips.is_empty() {
            // Each strip lies under its mover and may reach under a departing child.
            let pieces: Vec<_> = plan
                .reveal
                .strips
                .iter()
                .filter_map(|&(_, r)| super::frame::rect_pixels(bmp, r, key))
                .collect();
            let mut owners: Vec<usize> = plan.reveal.strips.iter().map(|&(i, _)| i).collect();
            owners.dedup();
            let lifted: Vec<_> = plan
                .reveal
                .lifted
                .iter()
                .chain(&owners)
                .filter_map(native)
                .collect();
            ok &= write(&lifted, &pieces);
        }
        Some(ok)
    }

    /// Moves the children as `plan` says, in registration order. A failed move records no
    /// placement, so a later frame tries again.
    fn apply_plan_with(
        &mut self,
        plan: Plan,
        apply: impl Fn(&NativeChild, Placement, bool, Option<&dyn SetBounds>, bool) -> bool,
    ) {
        for (i, placement) in plan.changes {
            let Some(child) = self.children.get_mut(i) else {
                continue;
            };
            let was_visible = child.frame.applied.is_some_and(|p| p != Placement::Hidden)
                || std::mem::take(&mut child.frame.kept_visible);
            // A child whose strip was just written must not have its old pixels copied to
            // its new place: the strip is part of them.
            let copy = plan.reveal.copy_bits(i);
            child.frame.applied = apply(
                &child.native,
                placement,
                was_visible,
                child.adapter.as_deref(),
                copy,
            )
            .then_some(placement);
            if child.frame.applied.is_none()
                || (child.cover.deadline().is_some() && !child.native.is_visible())
            {
                exposed(&mut self.exposed_cover, child.cover.clear());
            }
        }
    }

    /// A list of `n` children that name no window: enough to plan with, not to place.
    #[cfg(test)]
    fn fake_children(n: usize) -> Self {
        let mut c = Self::empty(false);
        c.capabilities.reveal = true;
        c.capabilities.move_cover = true;
        c.capabilities.synchronous_capture = true;
        for k in 0..n {
            c.register_native(NativeChild::fake(k as isize + 1), None)
                .expect("a distinct child and an available id");
        }
        c
    }

    #[cfg(test)]
    pub(super) fn ids(&self) -> Vec<Id> {
        self.children.iter().map(|c| c.id).collect()
    }

    /// Records `plan`'s placements as applied, as a successful `apply_plan` would.
    #[cfg(test)]
    pub(super) fn settle(&mut self, plan: &Plan) {
        for &(i, to) in &plan.changes {
            self.children[i].frame.applied = Some(to);
        }
    }

    pub(super) fn focus_parent(&self) {
        // A press in the main window did not hit a child. Do not take focus from any other
        // window, and do not call SetFocus at all when the parent already has it.
        let taken = self.children.iter().any(|c| c.native.focus_parent());
        #[cfg(windows)]
        let taken = taken || self.focus_only.iter().any(|(_, n)| n.focus_parent());
        #[cfg(all(target_os = "macos", feature = "layers"))]
        let taken = taken || self.focus_views.iter().any(|(_, f)| f.focus_parent());
        let _ = taken;
    }

    pub(super) fn any(&self) -> bool {
        #[cfg(windows)]
        if !self.focus_only.is_empty() {
            return true;
        }
        #[cfg(all(target_os = "macos", feature = "layers"))]
        if !self.focus_views.is_empty() {
            return true;
        }
        !self.children.is_empty()
    }

    pub(super) fn focused(&self) -> Option<Id> {
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        if let Some((owner, _)) = self.x11_focus() {
            return owner;
        }
        let placed = self
            .children
            .iter()
            .find(|c| c.native.has_focus())
            .map(|c| c.id);
        #[cfg(windows)]
        let placed = placed.or_else(|| {
            self.focus_only
                .iter()
                .find(|(_, n)| n.has_focus())
                .map(|(id, _)| *id)
        });
        #[cfg(all(target_os = "macos", feature = "layers"))]
        let placed = placed.or_else(|| {
            self.focus_views
                .iter()
                .find(|(_, f)| f.has_focus())
                .map(|(id, _)| *id)
        });
        placed
    }

    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) fn x11_focus(&self) -> Option<(Option<Id>, bool)> {
        let server = self.x11.as_ref()?;
        server.drain();
        let branch = server.focused_branch();
        let owner = branch.and_then(|window| {
            self.children
                .iter()
                .find(|c| c.native.contains_branch(window))
                .map(|c| c.id)
        });
        Some((owner, branch.is_some()))
    }
}

/// The changes of one frame: which child (by its place in registration order) goes where, and
/// what the window must show before they move.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Plan {
    changes: Vec<(usize, Placement)>,
    pub(super) reveal: Reveal,
    covers: Vec<(usize, Request)>,
}

/// The window's own pixels to put on screen before children move, so that what the
/// compositor shows between the move and the frame's present is this frame's picture rather
/// than whatever the window last held there.
///
/// The window's present clips its children out (winit gives the window `WS_CLIPCHILDREN`), so
/// the pixels under a shown child are never written while it is there: they are whatever was
/// drawn there before the child came, which can be seconds old. When the child leaves, the
/// compositor can show those old pixels for one frame before the present after the move lands.
/// When a child enters a rectangle, the present after the move skips it, so until the child's
/// own content is drawn (a WebView2 takes a frame or more) the old pixels show through it.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Reveal {
    /// Device rectangles (x0, y0, x1, y1) cut to the client area, in the order of the changes.
    pub(super) rects: Vec<(u32, u32, u32, u32)>,
    /// The children (place in registration order) leaving the client area this frame, which
    /// are not kept out of the reveal: their pixels are about to go.
    pub(super) lifted: Vec<usize>,
    /// The strips of old rectangles that visible children uncover by moving or shrinking,
    /// each with its child (place in registration order): device rectangles cut to the client
    /// area, in the order of the changes. Written after `rects`, with the owners and the
    /// leaving children in `lifted` lifted out of the clip. See [`strip`](super::strip).
    pub(super) strips: Vec<(usize, (u32, u32, u32, u32))>,
}

impl Reveal {
    /// Whether nothing at all is to be written.
    pub(super) fn is_empty(&self) -> bool {
        self.rects.is_empty() && self.strips.is_empty()
    }

    fn copy_bits(&self, child: usize) -> bool {
        !self.strips.iter().any(|&(owner, _)| owner == child)
    }
}

/// Whether a child goes from one shown rectangle to a different one: the case whose old
/// rectangle's uncovered part is refreshed.
fn is_visible_move(from: Option<Placement>, to: Placement) -> bool {
    matches!((from, to), (Some(Placement::Shown(a)), Placement::Shown(b)) if a != b)
}

impl Plan {
    pub(super) fn has_covers(&self) -> bool {
        !self.covers.is_empty()
    }

    /// The plan for `changes`: for each, the child's place in registration order, the
    /// placement in force (`None` before the first) and the new one. `client` is the client
    /// area in device px.
    ///
    /// Which rectangles are revealed, and why:
    ///
    /// * A child leaving the client area (shown, then hidden or parked) reveals its old
    ///   rectangle, and is lifted out of the clip there, since nothing of its own pixels is
    ///   needed again: a hidden child is repainted when shown, and a parked one sits wholly
    ///   outside the client, so a later move back has nothing to copy and repaints too.
    /// * A child coming into the client area or moving within it reveals its new rectangle.
    ///   It is not yet there (a moving child is still at its old place and keeps its pixels
    ///   there), so this writes only where the window's own pixels will lie under it.
    /// * A moving child's old rectangle is not revealed whole: it is still under the child,
    ///   and Windows moves a child by copying its pixels from the old place to the new one, so
    ///   writing over them would copy the window's picture into the child. [`Plan::add_strips`]
    ///   handles the exposed part for children that opt in.
    /// * Parked to hidden, hidden to parked, and parked to parked show nothing in the client
    ///   area: nothing is revealed.
    #[cfg(test)]
    pub(super) fn new(
        changes: Vec<(usize, Option<Placement>, Placement)>,
        client: (u32, u32),
    ) -> Plan {
        Plan::with_orders(changes, client, &[])
    }

    /// Like [`new`](Self::new), except that the children named in `moves_first` (places in
    /// registration order) take [`PresentOrder::MoveThenPresent`]: they reveal nothing and are
    /// not lifted, so for them the frame is exactly move, present. Their placements are still
    /// in the plan, in order. An opted-out child that leaves still clips its old slot. A
    /// reveal-enabled child entering that slot in the same frame can show stale parent pixels
    /// until it paints. The other children are planned as `new` does.
    pub(super) fn with_orders(
        changes: Vec<(usize, Option<Placement>, Placement)>,
        client: (u32, u32),
        moves_first: &[usize],
    ) -> Plan {
        let mut plan = Plan {
            changes: Vec::new(),
            reveal: Reveal::default(),
            covers: Vec::new(),
        };
        if changes.is_empty() {
            return plan;
        }
        let rect = |b: DeviceBounds| device_rect(b, client);
        for (i, from, to) in changes {
            if moves_first.contains(&i) {
                plan.changes.push((i, to));
                continue;
            }
            let old = match from {
                Some(Placement::Shown(b)) => Some(b),
                _ => None,
            };
            let new = match to {
                Placement::Shown(b) => Some(b),
                _ => None,
            };
            if let (Some(b), None) = (old, new)
                && let Some(r) = rect(b)
            {
                plan.reveal.rects.push(r);
                plan.reveal.lifted.push(i);
            }
            if let Some(b) = new.filter(|&b| old != Some(b)) {
                plan.reveal.rects.extend(rect(b));
            }
            plan.changes.push((i, to));
        }
        plan
    }

    /// Adds the exposed strip for each eligible move ([`strip::exposed`]). Cut out the mover's
    /// new rectangle, other children's current rectangles unless lifted for leaving, and
    /// other children's destination rectangles. `client` cuts device rectangles to the window.
    pub(super) fn add_strips(
        &mut self,
        changes: &[(usize, Option<Placement>, Placement)],
        occupied: &[(usize, DeviceBounds)],
        client: (u32, u32),
    ) {
        for &(i, from, to) in changes {
            let (Some(Placement::Shown(old)), Placement::Shown(new)) = (from, to) else {
                continue;
            };
            if old == new {
                continue;
            }
            let Some(old) = device_rect(old, client) else {
                continue;
            };
            let others: Vec<_> = occupied
                .iter()
                .filter(|&&(j, _)| j != i && !self.reveal.lifted.contains(&j))
                .copied()
                .chain(self.changes.iter().filter_map(|&(j, to)| match to {
                    Placement::Shown(b) if j != i => Some((j, b)),
                    _ => None,
                }))
                .filter_map(|(_, b)| device_rect(b, client))
                .collect();
            let strips = super::strip::exposed(old, device_rect(new, client), &others);
            self.reveal
                .strips
                .extend(strips.into_iter().map(|r| (i, r)));
        }
    }

    /// The children that change, in order, with where each goes.
    #[cfg(test)]
    pub(super) fn placements_for_test(&self) -> Vec<(usize, Placement)> {
        self.changes.clone()
    }

    /// The children that move, by place in registration order, for a test of the order.
    #[cfg(test)]
    pub(super) fn changes_for_test(&self) -> Vec<usize> {
        self.changes.iter().map(|&(i, _)| i).collect()
    }

    /// Whether any placement changes.
    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
}

/// `b` as device x0, y0, x1, y1 cut to a client area of `client` device px; `None` when nothing
/// of it is inside.
pub(super) fn device_rect(b: DeviceBounds, client: (u32, u32)) -> Option<DeviceRect> {
    let clamp = |v: i64, max: u32| v.clamp(0, i64::from(max)) as u32;
    let (x0, y0) = (i64::from(b.x), i64::from(b.y));
    let (x1, y1) = (x0 + i64::from(b.width), y0 + i64::from(b.height));
    let r = (
        clamp(x0, client.0),
        clamp(y0, client.1),
        clamp(x1, client.0),
        clamp(y1, client.1),
    );
    (r.0 < r.2 && r.1 < r.3).then_some(r)
}

#[cfg(test)]
#[path = "children_tests.rs"]
mod reveal_tests;

#[cfg(test)]
mod tests {
    use std::num::NonZeroIsize;

    use winit::raw_window_handle::{HandleError, HasWindowHandle, Win32WindowHandle, WindowHandle};

    use super::*;

    #[test]
    fn ids_are_not_reused_by_another_host_or_after_one_is_removed() {
        let (mut a, mut b) = (Children::new(false), Children::new(false));
        let ids = [
            a.issue(),
            b.issue(),
            a.issue(),
            Children::new(false).issue(),
        ]
        .map(|id| id.expect("ids are left"));
        for (i, x) in ids.iter().enumerate() {
            for y in &ids[i + 1..] {
                assert_ne!(x, y, "{ids:?}");
            }
        }
    }

    #[test]
    fn duplicate_registration_and_stale_ids_do_not_affect_live_children() {
        let mut children = Children::with_fakes(1);
        let other = Children::with_fakes(1);
        let stale = children.ids()[0];
        let native = NativeChild::fake(1);
        assert_eq!(
            children.register_native(native, None),
            Err(Error::AlreadyRegistered)
        );
        assert_eq!(children.ids(), [stale]);
        assert!(children.remove(stale));
        let current = children
            .register_native(NativeChild::fake(1), None)
            .unwrap();
        assert_ne!(stale, current);
        for id in [stale, other.ids()[0]] {
            assert!(!children.remove(id));
            assert_eq!(
                children.place(id, Rect::default(), Visibility::Hidden),
                Err(Error::UnknownChild)
            );
            assert_eq!(
                children.capture(id, CaptureSource::Child),
                Err(Error::UnknownChild)
            );
        }
        assert_eq!(children.ids(), [current]);
    }

    #[test]
    fn a_backend_without_reveal_moves_in_order_and_skips_all_reveal_work() {
        let mut children = two_children();
        let [a, b] = submit_both(&mut children);
        let plan = children.plan(1.0, (200, 100));
        children.settle(&plan);
        children.capabilities = Capabilities {
            embedding: true,
            ..Capabilities::default()
        };
        children.can_cover = true;
        children
            .set_cover(a, Some(CoverUntilReady::default()))
            .unwrap();
        children
            .set_order(a, PresentOrder::RevealWithStrips)
            .unwrap();
        children
            .place(a, Rect::new(50.0, 0.0, 20.0, 20.0), Visibility::Shown)
            .unwrap();
        children
            .place(b, Rect::default(), Visibility::Hidden)
            .unwrap();
        let plan = children.plan(1.0, (200, 100));
        assert_eq!(
            plan.changes,
            [(0, shown(50, 0, 20, 20)), (1, Placement::Hidden)]
        );
        assert_eq!(plan.reveal, Reveal::default());
        assert!(!plan.has_covers());
        assert_eq!(
            children.reveal_with(&plan, &Bitmap::new(1, 1), None, |_, _, _| {
                panic!("no native reveal")
            }),
            None
        );
        children.apply_plan_with(plan, |_, _, was_visible, _, copy_bits| {
            assert!(was_visible && copy_bits);
            true
        });
        assert_eq!(
            children.children[0].frame.applied,
            Some(shown(50, 0, 20, 20))
        );
        assert_eq!(children.children[1].frame.applied, Some(Placement::Hidden));
    }

    #[test]
    fn a_failed_move_can_be_retried_and_an_unchanged_slot_does_no_native_work() {
        let mut children = Children::with_fakes(1);
        let id = children.ids()[0];
        let client = (100, 100);
        let slot = Rect::new(20.0, 10.0, 30.0, 25.0);
        let expected = shown(20, 10, 30, 25);
        children.settle(&Plan::new(vec![(0, None, shown(0, 0, 30, 25))], client));
        children.place(id, slot, Visibility::Shown).unwrap();
        let plan = children.plan(1.0, client);
        children.apply_plan_with(plan, |_, placement, was_visible, _, _| {
            assert_eq!(placement, expected);
            assert!(was_visible);
            false
        });
        assert_eq!(
            children.capture(id, CaptureSource::Child),
            Err(Error::NotShown)
        );

        children.place(id, slot, Visibility::Shown).unwrap();
        let plan = children.plan(1.0, client);
        assert_eq!(plan.changes, [(0, expected)]);
        children.apply_plan_with(plan, |_, placement, was_visible, _, _| {
            assert_eq!(placement, expected);
            assert!(!was_visible);
            true
        });
        children.place(id, slot, Visibility::Shown).unwrap();
        let plan = children.plan(1.0, client);
        assert_eq!(plan, Plan::default());
        assert_eq!(
            children.reveal_with(&plan, &Bitmap::new(1, 1), None, |_, _, _| {
                panic!("no native reveal")
            }),
            None
        );
        children.apply_plan_with(plan, |_, _, _, _, _| panic!("no native move"));
    }

    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    #[test]
    fn a_surface_move_places_a_shown_child_again_without_showing_it_again() {
        let mut children = Children::with_fakes(2);
        let ids = children.ids();
        let client = (100, 100);
        let slot = Rect::new(20.0, 10.0, 30.0, 25.0);
        children.place(ids[0], slot, Visibility::Shown).unwrap();
        children.place(ids[1], slot, Visibility::Hidden).unwrap();
        let plan = children.plan(1.0, client);
        children.apply_plan_with(plan, |_, _, was_visible, _, _| {
            assert!(!was_visible, "the first placement shows it");
            true
        });

        // The margin, the content's size or the corners changed, twice before a frame.
        children.surface_changed();
        children.surface_changed();
        let plan = children.plan(1.0, client);
        assert_eq!(
            plan.changes.len(),
            1,
            "the shown child is placed again, the hidden not"
        );
        children.apply_plan_with(plan, |_, placement, was_visible, _, _| {
            assert_eq!(placement, shown(20, 10, 30, 25));
            assert!(was_visible, "still mapped: no map, no set_visible(true)");
            true
        });

        // Remembered once: a later placement of a child hidden meanwhile shows it again.
        children.place(ids[0], slot, Visibility::Hidden).unwrap();
        let plan = children.plan(1.0, client);
        children.apply_plan_with(plan, |_, _, _, _, _| true);
        children.surface_changed();
        children.place(ids[0], slot, Visibility::Shown).unwrap();
        let plan = children.plan(1.0, client);
        children.apply_plan_with(plan, |_, _, was_visible, _, _| {
            assert!(!was_visible);
            true
        });
    }

    fn at(x: i32, y: i32, width: i32, height: i32) -> DeviceBounds {
        DeviceBounds {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_child_leaving_reveals_its_old_rectangle_and_is_lifted_out_of_the_clip() {
        let client = (200, 100);
        for to in [Placement::Hidden, Placement::Parked(at(-40, -30, 40, 30))] {
            let plan = Plan::new(
                vec![(3, Some(Placement::Shown(at(10, 20, 40, 30))), to)],
                client,
            );
            assert_eq!(plan.reveal.rects, [(10, 20, 50, 50)], "{to:?}");
            assert_eq!(plan.reveal.lifted, [3]);
            assert_eq!(plan.changes, [(3, to)]);
        }
    }

    #[test]
    fn a_child_entering_reveals_its_new_rectangle_and_keeps_every_clip() {
        let client = (200, 100);
        for from in [
            None,
            Some(Placement::Hidden),
            Some(Placement::Parked(at(-40, -30, 40, 30))),
        ] {
            let to = Placement::Shown(at(10, 20, 40, 30));
            let plan = Plan::new(vec![(0, from, to)], client);
            assert_eq!(plan.reveal.rects, [(10, 20, 50, 50)], "{from:?}");
            assert!(plan.reveal.lifted.is_empty());
            assert_eq!(plan.changes, [(0, to)]);
        }
    }

    #[test]
    fn a_moving_child_reveals_only_its_new_rectangle_so_its_own_pixels_can_be_copied() {
        let plan = Plan::new(
            vec![(
                1,
                Some(Placement::Shown(at(0, 0, 40, 30))),
                Placement::Shown(at(20, 10, 50, 30)),
            )],
            (200, 100),
        );
        assert_eq!(plan.reveal.rects, [(20, 10, 70, 40)]);
        assert!(plan.reveal.lifted.is_empty(), "the child keeps its pixels");
    }

    #[test]
    fn changes_that_show_nothing_in_the_client_area_reveal_nothing() {
        let parked = Placement::Parked(at(-40, -30, 40, 30));
        for (from, to) in [
            (Some(parked), Placement::Hidden),
            (Some(Placement::Hidden), parked),
            (None, parked),
            (None, Placement::Hidden),
            (Some(parked), Placement::Parked(at(-60, -30, 60, 30))),
        ] {
            let plan = Plan::new(vec![(0, from, to)], (200, 100));
            assert_eq!(plan.reveal, Reveal::default(), "{from:?} -> {to:?}");
            assert!(!plan.is_empty());
        }
        let none = Plan::new(Vec::new(), (200, 100));
        assert!(none.is_empty());
        assert_eq!(none, Plan::default());
    }

    #[test]
    fn revealed_rectangles_are_cut_to_the_client_area_and_left_out_when_wholly_outside() {
        let client = (100, 50);
        let shown = |b| Placement::Shown(b);
        let plan = Plan::new(
            vec![
                (0, None, shown(at(-10, 40, 30, 30))),
                (1, Some(shown(at(90, -5, 40, 20))), Placement::Hidden),
                (2, None, shown(at(100, 0, 10, 10))),
                (
                    3,
                    None,
                    shown(at(i32::MAX - 1, i32::MAX - 1, i32::MAX, i32::MAX)),
                ),
                (
                    4,
                    Some(shown(at(i32::MIN, i32::MIN, 1, 1))),
                    Placement::Hidden,
                ),
            ],
            client,
        );
        assert_eq!(plan.reveal.rects, [(0, 40, 20, 50), (90, 0, 100, 15)]);
        assert_eq!(plan.reveal.lifted, [1]);
        assert_eq!(plan.changes.len(), 5);
        assert!(
            Plan::new(vec![(0, None, shown(at(0, 0, 9, 9)))], (0, 0))
                .reveal
                .rects
                .is_empty()
        );
    }

    /// Several children at once against a plain second computation: each leaving child's old
    /// rectangle and each arriving or moving child's new one, in the order of the changes.
    #[test]
    fn many_changes_reveal_what_a_plain_rule_says_in_order() {
        let mut seed = 0x2545_f491_u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) % n
        };
        let client = (120, 80);
        for _ in 0..200 {
            let mut pick = || match next(3) {
                0 => Placement::Hidden,
                1 => Placement::Parked(at(-20, -20, 20, 20)),
                _ => Placement::Shown(at(
                    next(160) as i32 - 20,
                    next(120) as i32 - 20,
                    1 + next(60) as i32,
                    1 + next(60) as i32,
                )),
            };
            let changes: Vec<_> = (0..4)
                .map(|i| (i, Some(pick()), pick()))
                .filter(|(_, from, to)| *from != Some(*to))
                .collect();
            let plan = Plan::new(changes.clone(), client);
            let (mut rects, mut lifted) = (Vec::new(), Vec::new());
            for &(i, from, to) in &changes {
                let cut = |b: DeviceBounds| {
                    let x0 = b.x.clamp(0, 120) as u32;
                    let y0 = b.y.clamp(0, 80) as u32;
                    let x1 = (b.x + b.width).clamp(0, 120) as u32;
                    let y1 = (b.y + b.height).clamp(0, 80) as u32;
                    (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1))
                };
                match (from, to) {
                    (Some(Placement::Shown(a)), Placement::Shown(b)) => {
                        rects.extend(cut(b).filter(|_| a != b))
                    }
                    (Some(Placement::Shown(a)), _) => {
                        if let Some(r) = cut(a) {
                            rects.push(r);
                            lifted.push(i);
                        }
                    }
                    (_, Placement::Shown(b)) => rects.extend(cut(b)),
                    _ => {}
                }
            }
            assert_eq!(plan.reveal.rects, rects, "{changes:?}");
            assert_eq!(plan.reveal.lifted, lifted, "{changes:?}");
            assert_eq!(plan.changes.len(), changes.len());
        }
    }

    fn shown(x: i32, y: i32, w: i32, h: i32) -> Placement {
        Placement::Shown(at(x, y, w, h))
    }

    #[test]
    fn a_move_or_shrink_between_shown_rectangles_adds_the_strip_it_uncovers() {
        let client = (200, 100);
        let mut plan = Plan::new(
            vec![(1, Some(shown(10, 10, 40, 30)), shown(30, 10, 40, 30))],
            client,
        );
        plan.add_strips(
            &[(1, Some(shown(10, 10, 40, 30)), shown(30, 10, 40, 30))],
            &[(1, at(10, 10, 40, 30))],
            client,
        );
        assert_eq!(
            plan.reveal.rects,
            [(30, 10, 70, 40)],
            "the new rectangle, as before"
        );
        assert_eq!(plan.reveal.strips, [(1, (10, 10, 30, 40))]);
        assert!(plan.reveal.lifted.is_empty());
        assert!(!plan.reveal.is_empty());
    }

    #[test]
    fn only_a_move_between_two_shown_rectangles_has_a_strip() {
        let client = (200, 100);
        let parked = Placement::Parked(at(-40, -30, 40, 30));
        let old = shown(10, 10, 40, 30);
        for (from, to) in [
            (None, old),
            (Some(Placement::Hidden), old),
            (Some(parked), old),
            (Some(old), Placement::Hidden),
            (Some(old), parked),
            (Some(old), old),
            (Some(old), shown(0, 0, 100, 100)),
        ] {
            let changes = vec![(0, from, to)];
            let mut plan = Plan::new(changes.clone(), client);
            let before = plan.reveal.rects.clone();
            plan.add_strips(&changes, &[(0, at(10, 10, 40, 30))], client);
            assert!(plan.reveal.strips.is_empty(), "{from:?} -> {to:?}");
            assert_eq!(plan.reveal.rects, before);
        }
    }

    #[test]
    fn a_child_that_moves_first_reveals_nothing_and_is_not_lifted() {
        let client = (200, 100);
        let shown = Placement::Shown(at(10, 20, 40, 30));
        let parked = Placement::Parked(at(-40, -30, 40, 30));
        // Leaving, entering and moving: the same placements as the default, no reveal.
        for (from, to) in [
            (Some(shown), Placement::Hidden),
            (Some(shown), parked),
            (None, shown),
            (Some(Placement::Hidden), shown),
            (Some(Placement::Shown(at(0, 0, 40, 30))), shown),
        ] {
            let plan = Plan::with_orders(vec![(2, from, to)], client, &[2]);
            assert_eq!(plan.reveal, Reveal::default(), "{from:?} -> {to:?}");
            assert_eq!(plan.changes, [(2, to)]);
            assert_eq!(
                Plan::with_orders(vec![(2, from, to)], client, &[]),
                Plan::new(vec![(2, from, to)], client)
            );
        }
    }

    #[test]
    fn with_one_child_moving_first_the_others_are_planned_as_by_default() {
        let client = (200, 100);
        let a = Placement::Shown(at(10, 20, 40, 30));
        let b = Placement::Shown(at(100, 0, 50, 50));
        let changes = vec![(0, Some(a), Placement::Hidden), (1, None, b)];
        let both = Plan::new(changes.clone(), client);
        assert_eq!(both.reveal.rects, [(10, 20, 50, 50), (100, 0, 150, 50)]);
        // Child 0 moves first: only child 1's entry is revealed, and 0 is not lifted.
        let plan = Plan::with_orders(changes.clone(), client, &[0]);
        assert_eq!(plan.reveal.rects, [(100, 0, 150, 50)]);
        assert!(plan.reveal.lifted.is_empty());
        assert_eq!(
            plan.changes, both.changes,
            "every child still moves, in order"
        );
        // Child 1 moves first: only child 0's departure is revealed, and 0 is lifted.
        let plan = Plan::with_orders(changes.clone(), client, &[1]);
        assert_eq!(plan.reveal.rects, [(10, 20, 50, 50)]);
        assert_eq!(plan.reveal.lifted, [0]);
        // Both: nothing to reveal.
        let plan = Plan::with_orders(changes, client, &[0, 1]);
        assert_eq!(plan.reveal, Reveal::default());
        assert_eq!(plan.changes, both.changes);
    }

    fn two_children() -> Children {
        Children::with_fakes(2)
    }

    fn submit_both(c: &mut Children) -> [Id; 2] {
        let ids = [c.children[0].id, c.children[1].id];
        for (n, id) in ids.into_iter().enumerate() {
            let slot = Rect::new(10.0 * (n as f32 + 1.0), 0.0, 20.0, 20.0);
            c.place(id, slot, Visibility::Shown).expect("known");
        }
        ids
    }

    #[test]
    fn by_default_every_child_is_revealed() {
        let mut c = two_children();
        submit_both(&mut c);
        let plan = c.plan(1.0, (200, 100));
        assert_eq!(plan.reveal.rects, [(10, 0, 30, 20), (20, 0, 40, 20)]);
    }

    #[test]
    fn a_standing_choice_applies_to_that_child_in_every_frame_and_to_no_other() {
        let mut c = two_children();
        let [a, b] = submit_both(&mut c);
        assert_eq!(
            c.set_order(Id(u64::MAX), PresentOrder::MoveThenPresent),
            Err(Error::UnknownChild)
        );
        c.set_order(a, PresentOrder::MoveThenPresent).unwrap();
        let plan = c.plan(1.0, (200, 100));
        assert_eq!(
            plan.reveal.rects,
            [(20, 0, 40, 20)],
            "only the second child"
        );
        assert_eq!(plan.changes.len(), 2);
        for (i, to) in plan.changes {
            c.children[i].frame.applied = Some(to);
        }
        // The next frame moves both again; the choice is still there.
        c.place(a, Rect::new(50.0, 0.0, 20.0, 20.0), Visibility::Shown)
            .unwrap();
        c.place(b, Rect::new(80.0, 0.0, 20.0, 20.0), Visibility::Shown)
            .unwrap();
        let plan = c.plan(1.0, (200, 100));
        assert_eq!(plan.reveal.rects, [(80, 0, 100, 20)]);
        // Back to the default.
        c.set_order(a, PresentOrder::Reveal).unwrap();
        c.place(a, Rect::new(5.0, 0.0, 20.0, 20.0), Visibility::Shown)
            .unwrap();
        c.place(b, Rect::new(85.0, 0.0, 20.0, 20.0), Visibility::Shown)
            .unwrap();
        assert_eq!(c.plan(1.0, (200, 100)).reveal.rects.len(), 2);
    }

    #[test]
    fn a_one_frame_request_holds_for_one_plan_only() {
        let mut c = two_children();
        let [a, b] = submit_both(&mut c);
        assert_eq!(c.keep_order_once(Id(u64::MAX)), Err(Error::UnknownChild));
        c.keep_order_once(b).unwrap();
        let plan = c.plan(1.0, (200, 100));
        assert_eq!(plan.reveal.rects, [(10, 0, 30, 20)], "the first child only");
        // The next frame is the default again, whatever the first did.
        c.place(a, Rect::new(50.0, 0.0, 20.0, 20.0), Visibility::Shown)
            .unwrap();
        c.place(b, Rect::new(80.0, 0.0, 20.0, 20.0), Visibility::Shown)
            .unwrap();
        assert_eq!(c.plan(1.0, (200, 100)).reveal.rects.len(), 2);
    }

    #[test]
    fn a_request_for_a_frame_in_which_the_child_does_not_move_is_spent_with_it() {
        let mut c = two_children();
        let [a, _] = submit_both(&mut c);
        c.plan(1.0, (200, 100));
        c.keep_order_once(a).unwrap();
        // `a` submits nothing this frame, so nothing moves, and the request ends here.
        assert!(c.plan(1.0, (200, 100)).is_empty());
        c.place(a, Rect::new(50.0, 0.0, 20.0, 20.0), Visibility::Shown)
            .unwrap();
        assert_eq!(c.plan(1.0, (200, 100)).reveal.rects, [(50, 0, 70, 20)]);
    }

    #[test]
    fn no_live_window_is_needed_to_check_the_opt_in_or_unsupported_backend() {
        struct NoWindow;
        impl HasWindowHandle for NoWindow {
            fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
                Err(HandleError::Unavailable)
            }
        }

        let raw = Win32WindowHandle::new(NonZeroIsize::MIN).into();
        if cfg!(windows) {
            assert_eq!(
                NativeChild::new(&NoWindow, raw, false),
                Err(Error::Disabled)
            );
            assert_eq!(
                NativeChild::new(&NoWindow, raw, true),
                Err(Error::InvalidWindow)
            );
        } else {
            for enabled in [false, true] {
                assert_eq!(
                    NativeChild::new(&NoWindow, raw, enabled),
                    Err(Error::Unsupported)
                );
            }
        }
        let mut children = Children::new(false);
        assert!(!children.remove(Id(1)));
        assert_eq!(
            children.place(Id(1), Rect::default(), Visibility::Hidden),
            Err(Error::UnknownChild)
        );
        assert_eq!(
            children.capture(Id(1), CaptureSource::Child),
            Err(Error::UnknownChild)
        );
        children.rescale();
        let plan = children.plan(1.0, (100, 100));
        assert!(plan.is_empty());
        children.reveal(&plan, &Bitmap::new(1, 1), None);
        children.apply_plan(plan);
        assert!(!children.any());
        assert!(children.focused().is_none());
        children.focus_parent();
    }

    #[cfg(windows)]
    #[test]
    fn a_focus_only_child_needs_one_of_the_two_opt_ins_and_a_live_window() {
        struct NoWindow;
        impl HasWindowHandle for NoWindow {
            fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
                Err(HandleError::Unavailable)
            }
        }
        let raw = Win32WindowHandle::new(NonZeroIsize::MIN).into();
        // Neither native children nor layers: refused before the window is looked at.
        let mut off = Children::new(false);
        assert_eq!(
            off.register_focus(&NoWindow, raw, false),
            Err(Error::Disabled)
        );
        // Either one lets it through to the check of the window itself.
        assert_eq!(
            off.register_focus(&NoWindow, raw, true),
            Err(Error::InvalidWindow)
        );
        let mut on = Children::new(true);
        assert_eq!(
            on.register_focus(&NoWindow, raw, false),
            Err(Error::InvalidWindow)
        );
        assert!(!off.any() && !on.any());
    }

    #[cfg(windows)]
    #[test]
    fn a_focus_only_child_is_tracked_for_focus_and_seen_by_nothing_else() {
        let mut children = Children::with_fakes(1);
        let placed = children.ids()[0];
        let id = Id(u64::MAX);
        children.focus_only.push((id, NativeChild::fake(77)));
        assert!(children.any());
        // The fake names no window: nobody has the keyboard, and taking it back does nothing.
        assert!(children.focused().is_none());
        children.focus_parent();
        // No placement, order, cover or capture can name it.
        let slot = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert_eq!(
            children.place(id, slot, Visibility::Shown),
            Err(Error::UnknownChild)
        );
        assert_eq!(
            children.set_order(id, PresentOrder::MoveThenPresent),
            Err(Error::UnknownChild)
        );
        assert_eq!(children.set_cover(id, None), Err(Error::UnknownChild));
        assert_eq!(
            children.capture(id, CaptureSource::Child),
            Err(Error::UnknownChild)
        );
        assert!(children.cover_target(id).is_none());
        // What a frame plans is what it plans without it.
        children
            .place(placed, slot, Visibility::Shown)
            .expect("the placed child");
        let with = children.plan(1.0, (100, 100));
        let mut alone = Children::with_fakes(1);
        let only = alone.ids()[0];
        alone
            .place(only, slot, Visibility::Shown)
            .expect("the placed child");
        assert_eq!(with, alone.plan(1.0, (100, 100)));
        assert_eq!(children.ids(), vec![placed]);
        // The same window cannot be registered as a placed child too.
        assert_eq!(
            children.register_native(NativeChild::fake(77), None),
            Err(Error::AlreadyRegistered)
        );
        // Unregistering ends the tracking and leaves the placed child alone.
        assert!(children.remove(id));
        assert!(!children.remove(id));
        assert!(children.any());
        assert_eq!(children.ids(), vec![placed]);
    }
}

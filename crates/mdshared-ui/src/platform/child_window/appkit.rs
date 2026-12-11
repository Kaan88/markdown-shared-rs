//! Places borrowed AppKit views inside winit's view and observes the key window's responder.
//! The app owns the views and their contents. This backend handles neither capture nor
//! drawing over a child.

use std::cell::{Cell, RefCell};
use std::ptr;

use block2::RcBlock;
use mdshared_text::image::Image;
use objc2::rc::{Retained, Weak};
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSResponder, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindow,
};
use objc2_core_foundation::{
    CFRetained, CFRunLoop, CFRunLoopActivity, CFRunLoopObserver, kCFRunLoopCommonModes,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use super::Piece;
use crate::child_window::{Capabilities, CaptureSource, DeviceBounds, Error, Placement, SetBounds};

pub(super) const CAPABILITIES: Capabilities = Capabilities {
    embedding: true,
    parking: true,
    synchronous_capture: false,
    reveal: false,
    move_cover: false,
};

#[cfg_attr(test, derive(Debug))]
pub(crate) struct NativeChild {
    child: Weak<NSView>,
    parent: Weak<NSView>,
    detached: Cell<bool>,
    original_mask: Option<NSAutoresizingMaskOptions>,
    #[cfg(test)]
    fake: Option<isize>,
}

impl NativeChild {
    pub(crate) fn new(
        _: &impl HasWindowHandle,
        _: RawWindowHandle,
        _: bool,
    ) -> Result<Self, Error> {
        // The raw registration APIs are Win32-only. A raw child view pointer carries no
        // lifetime that would allow the host to safely make a weak reference.
        Err(Error::Unsupported)
    }

    pub(crate) fn from_view(window: &Window, child: &NSView, enabled: bool) -> Result<Self, Error> {
        let _main = MainThreadMarker::new().ok_or(Error::InvalidWindow)?;
        let handle = window.window_handle().map_err(|_| Error::InvalidWindow)?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return Err(Error::Unsupported);
        };
        if !enabled {
            return Err(Error::Disabled);
        }
        // SAFETY: winit lends its live NSView for the lifetime of the window handle above.
        // We are on the main thread and only keep a zeroing weak reference.
        let parent = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        let native = Self {
            child: Weak::new(child),
            parent: Weak::new(parent),
            detached: Cell::new(false),
            original_mask: None,
            #[cfg(test)]
            fake: None,
        };
        native.attached().ok_or(Error::InvalidWindow)?;
        Ok(native)
    }

    #[cfg(test)]
    pub(crate) fn fake(id: isize) -> Self {
        Self {
            child: Weak::default(),
            parent: Weak::default(),
            detached: Cell::new(false),
            original_mask: None,
            fake: Some(id),
        }
    }

    fn attached(&self) -> Option<(Retained<NSView>, Retained<NSView>, Retained<NSWindow>)> {
        MainThreadMarker::new()?;
        if self.detached.get() {
            return None;
        }
        let views = (|| {
            let child = self.child.load()?;
            let parent = self.parent.load()?;
            // SAFETY: Both views are retained on the main thread. AppKit's superview,
            // when present, is a live NSView.
            let superview = unsafe { child.superview() }?;
            if !ptr::eq(&*superview, &*parent) {
                return None;
            }
            let window = parent.window()?;
            Some((child, parent, window))
        })();
        self.detached.set(views.is_none());
        views
    }

    pub(crate) fn is_attached(&self) -> bool {
        #[cfg(test)]
        if self.fake.is_some() {
            return true;
        }
        self.attached().is_some()
    }

    pub(crate) fn manage_frame(&mut self) {
        if let Some((child, parent, _)) = self.attached() {
            // AppKit 14 changed the default. Setting this to true is supported back to 10.9.
            parent.setClipsToBounds(true);
            self.original_mask = Some(child.autoresizingMask());
            child.setAutoresizingMask(NSAutoresizingMaskOptions::empty());
        }
    }

    pub(crate) fn apply(
        &self,
        placement: Placement,
        _: bool,
        _: Option<&dyn SetBounds>,
        _: bool,
    ) -> bool {
        let Some((child, parent, window)) = self.attached() else {
            return false;
        };
        if !matches!(placement, Placement::Shown(_)) && owns_responder(&child, &window) {
            window.makeFirstResponder(Some(&parent));
            // Resigning focus can run view code, which may detach the child.
            if !self.is_attached() {
                return false;
            }
        }
        match placement {
            Placement::Hidden => child.setHidden(true),
            Placement::Parked(bounds) | Placement::Shown(bounds) => {
                child.setFrame(frame_in_points(
                    bounds,
                    window.backingScaleFactor(),
                    parent.bounds(),
                    parent.isFlipped(),
                ));
                // Changing the frame can notify observers synchronously.
                if !self.is_attached() {
                    return false;
                }
                child.setHidden(false);
            }
        }
        true
    }

    pub(crate) fn focus_parent(&self) -> bool {
        self.attached().is_some_and(|(child, parent, window)| {
            window.isKeyWindow() && return_focus(&child, &parent, &window)
        })
    }

    pub(crate) fn has_focus(&self) -> bool {
        self.attached().is_some_and(|(child, _, window)| {
            window.isKeyWindow()
                && !child.isHiddenOrHasHiddenAncestor()
                && owns_responder(&child, &window)
        })
    }

    pub(crate) fn is_visible(&self) -> bool {
        self.attached()
            .is_some_and(|(child, _, _)| !child.isHiddenOrHasHiddenAncestor())
    }

    pub(crate) fn capture(&self, _: DeviceBounds, _: CaptureSource) -> Result<Image, Error> {
        Err(Error::Unsupported)
    }

    pub(crate) fn reveal(&self, _: &[&Self], _: &[Piece]) -> Option<bool> {
        None
    }
}

impl PartialEq for NativeChild {
    fn eq(&self, other: &Self) -> bool {
        #[cfg(test)]
        if self.fake.is_some() || other.fake.is_some() {
            return self.fake == other.fake;
        }
        let (Some((a, _, _)), Some((b, _, _))) = (self.attached(), other.attached()) else {
            return false;
        };
        ptr::eq(&*a, &*b)
    }
}

impl Drop for NativeChild {
    fn drop(&mut self) {
        if let Some(mask) = self.original_mask
            && let Some((child, _, _)) = self.attached()
        {
            child.setAutoresizingMask(mask);
        }
    }
}

fn frame_in_points(bounds: DeviceBounds, scale: f64, parent: NSRect, flipped: bool) -> NSRect {
    let x = f64::from(bounds.x) / scale;
    let top = f64::from(bounds.y) / scale;
    let width = f64::from(bounds.width) / scale;
    let height = f64::from(bounds.height) / scale;
    let y = if flipped {
        top
    } else {
        parent.size.height - top - height
    };
    NSRect::new(
        NSPoint::new(parent.origin.x + x, parent.origin.y + y),
        NSSize::new(width, height),
    )
}

fn owns_responder(child: &NSView, window: &NSWindow) -> bool {
    window
        .firstResponder()
        .and_then(|r| r.downcast::<NSView>().ok())
        .is_some_and(|view| ptr::eq(&*view, child) || view.isDescendantOf(child))
}

fn return_focus(child: &NSView, parent: &NSView, window: &NSWindow) -> bool {
    owns_responder(child, window) && window.makeFirstResponder(Some(parent))
}

/// Winit's view of `window`, on the main thread.
#[cfg(feature = "layers")]
pub(crate) fn parent_view(window: &Window) -> Option<Retained<NSView>> {
    MainThreadMarker::new()?;
    let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    // SAFETY: winit lends its live NSView for the lifetime of the window handle above, and
    // this is the main thread; the view is retained before the borrow ends.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    Some(objc2::Message::retain(view))
}

/// A view registered for its focus alone (feature `layers`: a layer's target view, which the
/// host made and holds): it is never placed, shown or hidden here. It has the keyboard while
/// the key window's first responder is it or a view inside it.
#[cfg(feature = "layers")]
pub(crate) struct FocusView {
    view: Weak<NSView>,
    parent: Weak<NSView>,
}

#[cfg(feature = "layers")]
impl FocusView {
    /// `view` inside `parent`, winit's view.
    pub(crate) fn new(view: &NSView, parent: &NSView) -> Self {
        Self {
            view: Weak::new(view),
            parent: Weak::new(parent),
        }
    }

    /// Whether this is `view`.
    pub(crate) fn is(&self, view: &NSView) -> bool {
        self.view.load().is_some_and(|v| ptr::eq(&*v, view))
    }

    fn live(&self) -> Option<(Retained<NSView>, Retained<NSView>, Retained<NSWindow>)> {
        MainThreadMarker::new()?;
        let view = self.view.load()?;
        let parent = self.parent.load()?;
        let window = parent.window()?;
        Some((view, parent, window))
    }

    pub(crate) fn has_focus(&self) -> bool {
        self.live().is_some_and(|(view, _, window)| {
            window.isKeyWindow()
                && !view.isHiddenOrHasHiddenAncestor()
                && owns_responder(&view, &window)
        })
    }

    pub(crate) fn focus_parent(&self) -> bool {
        self.live().is_some_and(|(view, parent, window)| {
            window.isKeyWindow() && return_focus(&view, &parent, &window)
        })
    }
}

/// Per-parent input setup, kept while at least one child is registered. The run-loop
/// observer sees first-responder changes that need not generate a winit event. The tracking
/// area sends mouse moves to winit's view even when a WebKit descendant has the keyboard.
pub(crate) struct InputWatch {
    observer: CFRetained<CFRunLoopObserver>,
    parent: Weak<NSView>,
    tracking: Option<Retained<NSTrackingArea>>,
}

impl InputWatch {
    pub(crate) fn new(child: &NativeChild, wake: impl Fn() + 'static) -> Option<Self> {
        let (_, parent, window) = child.attached()?;
        let observer = Self::observer(&window, wake)?;
        // Winit's view implements mouseMoved: and turns it into CursorMoved. AppKit also
        // delivers ordinary mouse moves when that view has focus, so duplicates can occur.
        let options = NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::ActiveInKeyWindow
            | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: The attached parent is winit's live NSView on the main thread. It handles
        // the tracking area's mouseMoved: selector, and no user info is passed.
        let tracking = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                parent.bounds(),
                options,
                Some(&parent),
                None,
            )
        };
        parent.addTrackingArea(&tracking);
        Some(Self {
            observer,
            parent: Weak::new(&*parent),
            tracking: Some(tracking),
        })
    }

    /// The run-loop observer alone, for views registered for their focus: the layers' own
    /// tracking area already brings winit's view the mouse moves.
    #[cfg(feature = "layers")]
    pub(crate) fn observe(parent: &NSView, wake: impl Fn() + 'static) -> Option<Self> {
        let window = parent.window()?;
        Some(Self {
            observer: Self::observer(&window, wake)?,
            parent: Weak::new(parent),
            tracking: None,
        })
    }

    /// Wakes the host at the end of each run-loop turn in which the key window's first
    /// responder changed.
    fn observer(
        window: &NSWindow,
        wake: impl Fn() + 'static,
    ) -> Option<CFRetained<CFRunLoopObserver>> {
        let window = Weak::new(window);
        let loop_ = CFRunLoop::main()?;
        let last = RefCell::new(None::<Weak<NSResponder>>);
        let sample = RcBlock::new(move |_, _| {
            let current = window
                .load()
                .filter(|window| window.isKeyWindow())
                .and_then(|window| window.firstResponder());
            let mut last = last.borrow_mut();
            let old = last.as_ref().and_then(Weak::load);
            if last.is_some() != current.is_some()
                || old.as_deref().map(ptr::from_ref) != current.as_deref().map(ptr::from_ref)
            {
                *last = current.as_deref().map(Weak::new);
                wake();
            }
        });
        let activities = CFRunLoopActivity::BeforeWaiting | CFRunLoopActivity::Exit;
        // SAFETY: Core Foundation copies the block and accepts a null allocator. The block
        // is installed only on the main run loop and owns its captured state.
        let observer = unsafe {
            CFRunLoopObserver::with_handler(None, activities.bits(), true, 0, Some(&sample))
        }?;
        // SAFETY: This is Core Foundation's process-lifetime common modes constant.
        loop_.add_observer(Some(&observer), unsafe { kCFRunLoopCommonModes });
        Some(observer)
    }
}

impl Drop for InputWatch {
    fn drop(&mut self) {
        self.observer.invalidate();
        if let (Some(parent), Some(tracking)) = (self.parent.load(), &self.tracking) {
            parent.removeTrackingArea(tracking);
        }
    }
}

pub(crate) struct NativeCover;

impl NativeCover {
    pub(crate) fn show(
        _: &NativeChild,
        _: DeviceBounds,
        _: Image,
        _: Option<&Self>,
    ) -> Option<Self> {
        None
    }

    pub(crate) fn flush() -> bool {
        false
    }

    pub(crate) fn preserve_pixels(&self, _: DeviceBounds, _: &mut Image) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retina_frames_keep_both_snapped_edges_for_either_parent_orientation() {
        let parent = NSRect::new(NSPoint::new(3.0, 5.0), NSSize::new(400.0, 300.0));
        let bounds = DeviceBounds {
            x: -3,
            y: 7,
            width: 125,
            height: 19,
        };
        for scale in [1.0, 2.0] {
            for flipped in [false, true] {
                let frame = frame_in_points(bounds, scale, parent, flipped);
                let x = frame.origin.x - parent.origin.x;
                let y = frame.origin.y - parent.origin.y;
                let (top, bottom) = if flipped {
                    (y, y + frame.size.height)
                } else {
                    (
                        parent.size.height - y - frame.size.height,
                        parent.size.height - y,
                    )
                };
                assert_eq!(x * scale, f64::from(bounds.x));
                assert_eq!(
                    (x + frame.size.width) * scale,
                    f64::from(bounds.x + bounds.width)
                );
                assert_eq!(top * scale, f64::from(bounds.y));
                assert_eq!(bottom * scale, f64::from(bounds.y + bounds.height));
            }
        }
    }
}

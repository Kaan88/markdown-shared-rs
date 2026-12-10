//! The AppKit edge of the example `layers_appkit`: makes the content (a `WKWebView` and a
//! plain coloured view), puts it in a layer's target view, and reads back what AppKit and the
//! screen show: where a slot's view lies, which view a press would reach, and the colour of
//! one point of the window as composed.

use std::ffi::c_void;
use std::ptr;

use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSBitmapImageRep, NSColorSpace, NSView};
use objc2_core_graphics::{
    CGColor, CGDisplayBounds, CGMainDisplayID, CGWindowImageOption, CGWindowListOption,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// The view a layer's target points at.
///
/// # Panics
/// On a null pointer.
fn target_view(target: *mut c_void) -> Retained<NSView> {
    assert!(!target.is_null(), "a layer target");
    // SAFETY: `LayerTarget::visual` on macOS is the host's live inner `NSView`, kept alive by
    // the host until the layer is removed or `LayersRebuilt` is handled; this is the main
    // thread, and the view is retained before the borrow ends.
    let view = unsafe { &*target.cast::<NSView>() };
    objc2::Message::retain(view)
}

/// Winit's view of `window`.
fn winit_view(window: &Window) -> Retained<NSView> {
    let handle = window.window_handle().expect("a window handle");
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        panic!("not an AppKit window");
    };
    // SAFETY: winit lends its live NSView for the lifetime of the window, on the main thread.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    objc2::Message::retain(view)
}

/// Puts `view` in the layer's target view, filling it and following its size.
pub(super) fn attach(view: &NSView, target: *mut c_void) {
    let target = target_view(target);
    view.removeFromSuperview();
    view.setFrame(target.bounds());
    view.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    target.addSubview(view);
}

/// A web view showing `html`, in the layer's target view.
pub(super) fn web_view(html: &str, target: *mut c_void) -> Retained<WKWebView> {
    let mtm = MainThreadMarker::new().expect("the main thread");
    // SAFETY: WebKit's own initializers, on the main thread, with a fresh configuration; the
    // HTML is a live string and no base URL is given.
    let web = unsafe {
        let config = WKWebViewConfiguration::new(mtm);
        let web =
            WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), NSRect::ZERO, &config);
        let _ = web.loadHTMLString_baseURL(&NSString::from_str(html), None);
        web
    };
    attach(&web, target);
    web
}

/// Whether the web view is still loading its page.
pub(super) fn loading(web: &WKWebView) -> bool {
    // SAFETY: a property read on the main thread.
    unsafe { web.isLoading() }
}

/// A plain view filled with `rgb` (sRGB), in the layer's target view: content that is not a
/// web page, as a video or a map would be.
pub(super) fn plain_view(rgb: [u8; 3], target: *mut c_void) -> Retained<NSView> {
    let mtm = MainThreadMarker::new().expect("the main thread");
    let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
    view.setWantsLayer(true);
    let [r, g, b] = rgb.map(|c| f64::from(c) / 255.0);
    let colour = CGColor::new_srgb(r, g, b, 1.0);
    if let Some(layer) = view.layer() {
        layer.setBackgroundColor(Some(&colour));
    }
    attach(&view, target);
    view
}

/// A small square of `rgb` (sRGB) shown straight in winit's view at `(x, y)` (points,
/// top-down), not in a layer: the reference a layer's colour is compared with, as the window
/// server composes and captures both through the same display profile.
pub(super) fn swatch(window: &Window, rgb: [u8; 3], x: f64, y: f64) -> Retained<NSView> {
    let mtm = MainThreadMarker::new().expect("the main thread");
    let parent = winit_view(window);
    let top = if parent.isFlipped() {
        y
    } else {
        parent.bounds().size.height - y - 16.0
    };
    let view = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(x, top), NSSize::new(16.0, 16.0)),
    );
    view.setWantsLayer(true);
    let [r, g, b] = rgb.map(|c| f64::from(c) / 255.0);
    if let Some(layer) = view.layer() {
        layer.setBackgroundColor(Some(&CGColor::new_srgb(r, g, b, 1.0)));
        // Above the window's own pixels (softbuffer's layer), as the layers are.
        layer.setZPosition(1.0);
    }
    parent.addSubview(&view);
    view
}

/// The frame (points, in winit's view, top-down) of the slot view that holds the target, and
/// whether it shows.
pub(super) fn slot_frame(target: *mut c_void) -> Option<((f64, f64, f64, f64), bool)> {
    let target = target_view(target);
    // SAFETY: AppKit's superview, read on the main thread, is a live NSView or none.
    let slot = unsafe { target.superview() }?;
    // SAFETY: as above.
    let parent = unsafe { slot.superview() }?;
    let f = slot.frame();
    let top = if parent.isFlipped() {
        f.origin.y
    } else {
        parent.bounds().size.height - f.origin.y - f.size.height
    };
    Some((
        (f.origin.x, top, f.size.width, f.size.height),
        !slot.isHiddenOrHasHiddenAncestor(),
    ))
}

/// What a press at `(x, y)` (points, top-down, in winit's view) would reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    /// Winit's view: the toolkit's.
    Toolkit,
    /// The content in the target of this index.
    Content(usize),
    Other,
}

pub(super) fn hit(window: &Window, x: f64, y: f64, targets: &[*mut c_void]) -> Hit {
    let view = winit_view(window);
    let local = NSPoint::new(
        x,
        if view.isFlipped() {
            y
        } else {
            view.bounds().size.height - y
        },
    );
    // `hitTest:` takes a point in the receiver's superview.
    // SAFETY: AppKit's superview, read on the main thread, is a live NSView or none.
    let point = match unsafe { view.superview() } {
        Some(sup) => view.convertPoint_toView(local, Some(&sup)),
        None => local,
    };
    let Some(found) = view.hitTest(point) else {
        return Hit::Other;
    };
    if ptr::eq(&*found, &*view) {
        return Hit::Toolkit;
    }
    for (i, &t) in targets.iter().enumerate() {
        let t = target_view(t);
        if ptr::eq(&*found, &*t) || found.isDescendantOf(&t) {
            return Hit::Content(i);
        }
    }
    Hit::Other
}

/// Writes a PNG of the window's content as the window server composed it (a process may read
/// its own windows without the right to record the screen). False when it could not.
pub(super) fn save_window(window: &Window, path: &std::path::Path) -> bool {
    let view = winit_view(window);
    let Some(win) = view.window() else {
        return false;
    };
    let screen = win.convertRectToScreen(view.convertRect_toView(view.bounds(), None));
    let height = CGDisplayBounds(CGMainDisplayID()).size.height;
    let rect = NSRect::new(
        NSPoint::new(
            screen.origin.x,
            height - screen.origin.y - screen.size.height,
        ),
        screen.size,
    );
    let Ok(number) = u32::try_from(win.windowNumber()) else {
        return false;
    };
    #[allow(deprecated)]
    let Some(image) = objc2_core_graphics::CGWindowListCreateImage(
        rect,
        CGWindowListOption::OptionIncludingWindow,
        number,
        CGWindowImageOption::BoundsIgnoreFraming | CGWindowImageOption::BestResolution,
    ) else {
        return false;
    };
    let bitmap = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
    // SAFETY: an empty dictionary is a valid set of properties for any file type.
    let data = unsafe {
        bitmap.representationUsingType_properties(
            objc2_app_kit::NSBitmapImageFileType::PNG,
            &objc2_foundation::NSDictionary::new(),
        )
    };
    data.is_some_and(|d| std::fs::write(path, d.to_vec()).is_ok())
}

/// Posts a mouse event of `kind` at `(x, y)` (points, top-down, in winit's view) to the
/// application's own queue: it then goes through AppKit's event monitors and its hit test as a
/// real one would. Needs no right to post events to the system.
fn post(window: &Window, kind: objc2_app_kit::NSEventType, x: f64, y: f64) {
    let mtm = MainThreadMarker::new().expect("the main thread");
    let view = winit_view(window);
    let Some(win) = view.window() else {
        return;
    };
    let local = NSPoint::new(
        x,
        if view.isFlipped() {
            y
        } else {
            view.bounds().size.height - y
        },
    );
    let at = view.convertPoint_toView(local, None);
    let clicks = isize::from(kind != objc2_app_kit::NSEventType::MouseMoved);
    let event = objc2_app_kit::NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        kind,
        at,
        objc2_app_kit::NSEventModifierFlags::empty(),
        objc2_foundation::NSProcessInfo::processInfo().systemUptime(),
        win.windowNumber(),
        None,
        0,
        clicks,
        if clicks > 0 { 1.0 } else { 0.0 },
    );
    if let Some(event) = event {
        objc2_app_kit::NSApplication::sharedApplication(mtm).postEvent_atStart(&event, false);
    }
}

/// A mouse move to `(x, y)`.
pub(super) fn post_move(window: &Window, x: f64, y: f64) {
    post(window, objc2_app_kit::NSEventType::MouseMoved, x, y);
}

/// A left click (down and up) at `(x, y)`.
pub(super) fn post_click(window: &Window, x: f64, y: f64) {
    post(window, objc2_app_kit::NSEventType::LeftMouseDown, x, y);
    post(window, objc2_app_kit::NSEventType::LeftMouseUp, x, y);
}

/// Makes `view` (the web view) the window's first responder, as a click in the page would.
pub(super) fn focus(view: &NSView) -> bool {
    view.window()
        .is_some_and(|w| w.makeFirstResponder(Some(view)))
}

/// Gives the keyboard back to winit's view.
pub(super) fn focus_toolkit(window: &Window) -> bool {
    let view = winit_view(window);
    view.window()
        .is_some_and(|w| w.makeFirstResponder(Some(&view)))
}

/// The colour (sRGB) of the window at `(x, y)` (points, top-down, in winit's view) as the
/// window server composed it, or `None` when it cannot be read (no permission to record the
/// screen, no window).
pub(super) fn pixel(window: &Window, x: f64, y: f64) -> Option<[u8; 3]> {
    let view = winit_view(window);
    let win = view.window()?;
    let local = NSPoint::new(
        x.floor(),
        if view.isFlipped() {
            y.floor()
        } else {
            view.bounds().size.height - y.floor() - 1.0
        },
    );
    let rect = NSRect::new(local, NSSize::new(1.0, 1.0));
    let screen = win.convertRectToScreen(view.convertRect_toView(rect, None));
    let height = CGDisplayBounds(CGMainDisplayID()).size.height;
    let rect = NSRect::new(
        NSPoint::new(
            screen.origin.x,
            height - screen.origin.y - screen.size.height,
        ),
        screen.size,
    );
    #[allow(deprecated)]
    let image = objc2_core_graphics::CGWindowListCreateImage(
        rect,
        CGWindowListOption::OptionIncludingWindow,
        u32::try_from(win.windowNumber()).ok()?,
        CGWindowImageOption::BoundsIgnoreFraming | CGWindowImageOption::BestResolution,
    )?;
    let bitmap = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
    let colour = bitmap.colorAtX_y(bitmap.pixelsWide() / 2, bitmap.pixelsHigh() / 2)?;
    let colour = colour.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    if colour.alphaComponent() < 0.9 {
        return None;
    }
    Some(
        [
            colour.redComponent(),
            colour.greenComponent(),
            colour.blueComponent(),
        ]
        .map(|c| (c * 255.0).round() as u8),
    )
}

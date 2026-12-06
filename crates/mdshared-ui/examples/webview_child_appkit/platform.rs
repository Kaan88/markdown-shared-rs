//! AppKit probes for the smoke test. Reads native geometry, checks the host's input
//! tracking and sends test input to the example's window.

use std::ptr;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::{cell::RefCell, rc::Rc};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{AnyThread, Message, msg_send};
use objc2_app_kit::{
    NSAccessibilityElementProtocol, NSBitmapImageRep, NSColorSpace, NSEvent, NSEventModifierFlags,
    NSEventType, NSMenu, NSMenuDidBeginTrackingNotification, NSTrackingAreaOptions, NSView,
    NSWindow,
};
use objc2_core_foundation::{
    CFAbsoluteTimeGetCurrent, CFRetained, CFRunLoop, CFRunLoopTimer, kCFRunLoopCommonModes,
};
use objc2_core_graphics::{
    CGDisplayBounds, CGEvent, CGEventField, CGEventTapLocation, CGEventType, CGMainDisplayID,
    CGMouseButton, CGPreflightPostEventAccess, CGWindowImageOption, CGWindowListOption,
};
use objc2_foundation::{
    NSArray, NSNotification, NSNotificationCenter, NSPoint, NSRange, NSRect, NSSize, ns_string,
};
use objc2_quartz_core::{CALayer, kCAGravityTopLeft};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

pub(super) const PARENT_POINT: (f32, f32) = (50.0, 48.0);
pub(super) const PAGE_COLOR: [u8; 3] = [0x38, 0xa4, 0x82];
pub(super) const PAINT_COLOR: u32 = 0xc03872;

#[derive(Clone, Copy)]
pub(super) enum MenuInput {
    Dismiss,
    ChooseSubmenu,
    Click,
}

// Wait for AppKit to place the menu, then click the center of its actual row in
// display coordinates. Keep a timeout in tracking mode so a missing row fails the test.
fn click_when_visible(menu: Retained<NSMenu>) -> CFRetained<CFRunLoopTimer> {
    let start = CFAbsoluteTimeGetCurrent();
    let posted = std::cell::Cell::new(false);
    let click = RcBlock::new(move |_: *mut CFRunLoopTimer| {
        if CFAbsoluteTimeGetCurrent() - start > 3.0 {
            menu.cancelTrackingWithoutAnimation();
            return;
        }
        if posted.get() {
            return;
        }
        let Some(item) = menu.itemAtIndex(0) else {
            return;
        };
        let frame = item.accessibilityFrame();
        if frame.size.width <= 0.0 || frame.size.height <= 0.0 {
            return;
        }
        let point = NSPoint::new(
            frame.origin.x + frame.size.width / 2.0,
            CGDisplayBounds(CGMainDisplayID()).size.height
                - frame.origin.y
                - frame.size.height / 2.0,
        );
        println!("Clicking menu row {frame:?} at Quartz point {point:?}");
        posted.set(true);
        for kind in [
            CGEventType::MouseMoved,
            CGEventType::LeftMouseDown,
            CGEventType::LeftMouseUp,
        ] {
            if let Some(event) = CGEvent::new_mouse_event(None, kind, point, CGMouseButton::Left) {
                CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
            }
        }
    });
    // SAFETY: Core Foundation copies this block. The main loop runs it in menu
    // tracking mode, and track_menu invalidates the timer before returning.
    unsafe {
        let timer =
            CFRunLoopTimer::with_handler(None, start + 0.2, 0.05, 0, 0, Some(&click)).unwrap();
        CFRunLoop::main()
            .unwrap()
            .add_timer(Some(&timer), kCFRunLoopCommonModes);
        timer
    }
}

/// Drive the real tracking loop. A host timer cannot run until the App callback returns.
pub(super) fn track_menu<T>(input: MenuInput, open: impl FnOnce() -> T) -> T {
    let tracked = Arc::new(AtomicBool::new(false));
    let seen = tracked.clone();
    let timer = Rc::new(RefCell::new(None));
    let click_timer = timer.clone();
    let observer = RcBlock::new(move |notification: ptr::NonNull<NSNotification>| {
        // SAFETY: The notification center lends the notification throughout this call.
        let Some(menu) = (unsafe { notification.as_ref() })
            .object()
            .and_then(|object| object.downcast::<NSMenu>().ok())
        else {
            return;
        };
        if matches!(input, MenuInput::Click) {
            seen.store(true, Ordering::Relaxed);
            *click_timer.borrow_mut() = Some(click_when_visible(menu));
            return;
        }
        let seen = seen.clone();
        let act = RcBlock::new(move || {
            seen.store(true, Ordering::Relaxed);
            if matches!(input, MenuInput::ChooseSubmenu)
                && let Some(sub) = menu.itemAtIndex(0).and_then(|item| item.submenu())
                && sub.numberOfItems() > 0
            {
                sub.performActionForItemAtIndex(0);
            }
            menu.cancelTrackingWithoutAnimation();
        });
        // SAFETY: AppKit posts menu tracking on the main thread. The main run loop
        // copies the block, which retains the menu, and common modes include tracking.
        unsafe {
            CFRunLoop::main()
                .unwrap()
                .perform_block(Some(kCFRunLoopCommonModes.unwrap()), Some(&act));
        }
    });
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: The callback owns its captures and observes only AppKit's main-thread
    // tracking notification. A nil queue delivers it on the posting thread.
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSMenuDidBeginTrackingNotification),
            None,
            None,
            &observer,
        )
    };
    let result = open();
    if let Some(timer) = timer.take() {
        timer.invalidate();
    }
    // SAFETY: This is the observer token returned by this notification center.
    unsafe { center.removeObserver((*token).as_ref()) };
    assert!(
        tracked.load(Ordering::Relaxed),
        "AppKit did not track the popup"
    );
    result
}

fn parent_of(view: &NSView) -> Retained<NSView> {
    // SAFETY: The example calls this on the main thread with its live WKWebView.
    unsafe { view.superview() }.expect("attached WKWebView")
}

pub(super) fn check_view(view: &NSView, expected: (i32, i32, i32, i32), hidden: bool) {
    let parent = parent_of(view);
    assert!(parent.clipsToBounds());
    let window = parent.window().expect("host window");
    // A flipped view's backing rectangle can still have an upward Y axis. Convert both
    // rectangles through the same bottom-up window coordinates, then measure from the top
    // of the parent's backing rectangle. The window decoration offset cancels out.
    let backing = |rect| window.convertRectToBacking(parent.convertRect_toView(rect, None));
    let bounds = parent.bounds();
    let frame_in_parent = view.frame();
    let client = backing(bounds);
    let frame = backing(frame_in_parent);
    let client_top = client.origin.y + client.size.height;
    let edges = [
        frame.origin.x - client.origin.x,
        client_top - (frame.origin.y + frame.size.height),
        frame.origin.x + frame.size.width - client.origin.x,
        client_top - frame.origin.y,
    ];
    let (left, top, right, bottom) = expected;
    for (actual, wanted) in edges.into_iter().zip([left, top, right, bottom]) {
        assert!(
            (actual - f64::from(wanted)).abs() < 0.001,
            "backing edges {edges:?}, expected {expected:?}, parent bounds {bounds:?}, child frame {frame_in_parent:?}, flipped {}, backing scale {}",
            parent.isFlipped(),
            window.backingScaleFactor(),
        );
    }
    println!(
        "Backing edges {edges:?} matched at {}× (parent flipped: {}, child frame: {frame_in_parent:?})",
        window.backingScaleFactor(),
        parent.isFlipped(),
    );
    assert_eq!(view.isHidden(), hidden);
}

fn sublayers(layer: &CALayer) -> Option<Retained<NSArray<CALayer>>> {
    // SAFETY: Core Animation supplies a homogeneous array of CALayers. The example reads
    // its window's layer tree on the main thread.
    unsafe { layer.sublayers() }
}

pub(super) fn paint_layer(window: &Window) -> Retained<CALayer> {
    let handle = window.window_handle().expect("host handle").as_raw();
    let RawWindowHandle::AppKit(handle) = handle else {
        panic!("expected the host's AppKit view");
    };
    // SAFETY: The host lends its NSView for this call on the main thread.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let root = view.layer().expect("layer-backed host view");
    // SAFETY: This contents gravity is a process-lifetime Core Animation constant.
    let gravity = unsafe { kCAGravityTopLeft };
    // Record the softbuffer layer before wry adds any subviews or WebKit layers.
    let layers = sublayers(&root).expect("host sublayers");
    let mut paint = layers.iter().filter(|layer| {
        &*layer.contentsGravity() == gravity
            && layer.anchorPoint() == NSPoint::ZERO
            && layer.isGeometryFlipped()
    });
    let layer = paint.next().expect("softbuffer paint layer");
    assert!(paint.next().is_none(), "one softbuffer paint layer");
    layer
}

fn branch(root: &CALayer, mut layer: Retained<CALayer>) -> Option<Retained<CALayer>> {
    loop {
        let parent = layer.superlayer()?;
        if ptr::eq(&*parent, root) {
            return Some(layer);
        }
        layer = parent;
    }
}

fn dump_layer(layer: &CALayer, index: usize, depth: usize, paint: &CALayer, web: Option<&CALayer>) {
    let parent = layer.superlayer();
    let mark = if ptr::eq(layer, paint) {
        " (softbuffer)"
    } else if web.is_some_and(|web| ptr::eq(layer, web)) {
        " (WKWebView)"
    } else {
        ""
    };
    eprintln!(
        "{:indent$}[{index}] {} {:p}{mark} z={} superlayer={:p} hidden={} opacity={} gravity={}",
        "",
        layer.class().name().to_string_lossy(),
        layer,
        layer.zPosition(),
        parent.as_deref().map_or(ptr::null(), ptr::from_ref),
        layer.isHidden(),
        layer.opacity(),
        layer.contentsGravity(),
        indent = 2 * depth,
    );
    if let Some(layers) = sublayers(layer) {
        for (i, layer) in layers.iter().enumerate() {
            dump_layer(&layer, i, depth + 1, paint, web);
        }
    }
}

fn layer_order(
    root: &CALayer,
    web: Option<&CALayer>,
    paint: &CALayer,
) -> (Option<usize>, Option<usize>, bool) {
    let child = web.and_then(|layer| branch(root, layer.retain()));
    let index = |needle: &CALayer| {
        sublayers(root)?
            .iter()
            .position(|layer| ptr::eq(&*layer, needle))
    };
    let paint_index = index(paint);
    let child_index = child.as_deref().and_then(index);
    let in_front = child
        .as_ref()
        .zip(child_index.zip(paint_index))
        .is_some_and(|(child, (child_index, paint_index))| {
            child.zPosition() > paint.zPosition()
                || (child.zPosition() == paint.zPosition() && child_index > paint_index)
        });
    (child_index, paint_index, in_front)
}

pub(super) fn report_initial_layers(view: &NSView, paint: &CALayer) {
    let root = parent_of(view).layer().expect("layer-backed host view");
    let web = view.layer();
    let (child_index, paint_index, in_front) = layer_order(&root, web.as_deref(), paint);
    println!(
        "First present layer order. WebKit branch {child_index:?}, softbuffer {paint_index:?}, WebKit above paint {in_front}"
    );
}

pub(super) fn check_composition(view: &NSView, paint: &CALayer, pixel: Option<[u8; 3]>) {
    let root = parent_of(view).layer().expect("layer-backed host view");
    let web = view.layer();
    let (child_index, paint_index, in_front) = layer_order(&root, web.as_deref(), paint);
    let visible = pixel.map(matches_page).unwrap_or(in_front);
    println!(
        "Composited slot pixel {pixel:?}, WebKit branch index {child_index:?}, softbuffer index {paint_index:?}"
    );
    if !visible || !in_front {
        eprintln!("AppKit host layer tree");
        dump_layer(&root, 0, 0, paint, web.as_deref());
        if child_index.is_none()
            && let Some(web) = web.as_deref()
        {
            eprintln!("WKWebView layer outside the host root");
            dump_layer(web, 0, 0, paint, Some(web));
        }
    }
    assert!(
        visible,
        "Could not verify the visible WKWebView. Expected page RGB {PAGE_COLOR:?}, sampled {pixel:?}, host fallback #{PAINT_COLOR:06x}"
    );
}

pub(super) fn matches_page(pixel: [u8; 3]) -> bool {
    // WindowServer captures go through the runner's display color profile. Keep enough
    // tolerance for that conversion, far less than the distance to the magenta fallback.
    pixel
        .into_iter()
        .zip(PAGE_COLOR)
        .all(|(actual, want)| actual.abs_diff(want) <= 24)
}

// This example only captures its own window. The Quartz window-list API supplies the
// WindowServer composite, including the web process, without requesting desktop recording.
#[allow(deprecated)]
pub(super) fn composed_pixel(view: &NSView) -> Option<[u8; 3]> {
    let parent = parent_of(view);
    let window = parent.window()?;
    let frame = view.frame();
    let y = if parent.isFlipped() { 0.85 } else { 0.15 };
    let rect = NSRect::new(
        NSPoint::new(
            (frame.origin.x + frame.size.width * 0.5).floor(),
            (frame.origin.y + frame.size.height * y).floor(),
        ),
        NSSize::new(2.0, 2.0),
    );
    let screen = window.convertRectToScreen(parent.convertRect_toView(rect, None));
    let height = CGDisplayBounds(CGMainDisplayID()).size.height;
    let rect = NSRect::new(
        NSPoint::new(
            screen.origin.x,
            height - screen.origin.y - screen.size.height,
        ),
        screen.size,
    );
    let image = objc2_core_graphics::CGWindowListCreateImage(
        rect,
        CGWindowListOption::OptionIncludingWindow,
        u32::try_from(window.windowNumber()).ok()?,
        CGWindowImageOption::BoundsIgnoreFraming | CGWindowImageOption::NominalResolution,
    )?;
    let bitmap = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
    let color = bitmap.colorAtX_y(bitmap.pixelsWide() / 2, bitmap.pixelsHigh() / 2)?;
    let color = color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    if color.alphaComponent() < 0.9 {
        return None;
    }
    Some(
        [
            color.redComponent(),
            color.greenComponent(),
            color.blueComponent(),
        ]
        .map(|channel| (channel * 255.0).round() as u8),
    )
}

pub(super) fn check_tracking(view: &NSView, expected: usize) {
    let parent = parent_of(view);
    let options = NSTrackingAreaOptions::MouseMoved
        | NSTrackingAreaOptions::ActiveInKeyWindow
        | NSTrackingAreaOptions::InVisibleRect;
    let count = parent
        .trackingAreas()
        .iter()
        .filter(|area| {
            area.options() == options
                && area
                    .owner()
                    .and_then(|owner| owner.downcast::<NSView>().ok())
                    .is_some_and(|owner| ptr::eq(&*owner, &*parent))
        })
        .count();
    assert_eq!(count, expected, "parent mouse tracking areas");
}

pub(super) fn child_is_first_responder(view: &NSView) -> bool {
    let window = view.window().expect("host window");
    window.isKeyWindow()
        && window
            .firstResponder()
            .and_then(|responder| responder.downcast::<NSView>().ok())
            .is_some_and(|responder| ptr::eq(&*responder, view) || responder.isDescendantOf(view))
}

pub(super) fn parent_is_first_responder(view: &NSView) -> bool {
    let parent = parent_of(view);
    let window = parent.window().expect("host window");
    window.isKeyWindow()
        && window
            .firstResponder()
            .is_some_and(|responder| ptr::eq(&*responder, &**parent))
}

fn point_in_window(parent: &NSView, (left, top): (f32, f32)) -> NSPoint {
    let (left, top) = (f64::from(left), f64::from(top));
    let bounds = parent.bounds();
    let y = if parent.isFlipped() {
        top
    } else {
        bounds.size.height - top
    };
    parent.convertPoint_toView(
        NSPoint::new(bounds.origin.x + left, bounds.origin.y + y),
        None,
    )
}

fn mouse_event(kind: NSEventType, location: NSPoint, number: isize) -> Retained<NSEvent> {
    NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        kind,
        location,
        NSEventModifierFlags::empty(),
        0.0,
        number,
        None,
        0,
        1,
        0.0,
    )
    .expect("create a mouse event")
}

fn quartz_point(window: &NSWindow, location: NSPoint) -> NSPoint {
    let screen = window.convertPointToScreen(location);
    let height = CGDisplayBounds(CGMainDisplayID()).size.height;
    NSPoint::new(screen.x, height - screen.y)
}

pub(super) fn move_over_parent(view: &NSView) {
    check_tracking(view, 1);
    let parent = parent_of(view);
    let window = parent.window().expect("host window");
    let location = point_in_window(&parent, PARENT_POINT);
    if CGPreflightPostEventAccess() {
        let event = CGEvent::new_mouse_event(
            None,
            CGEventType::MouseMoved,
            quartz_point(&window, location),
            CGMouseButton::Left,
        )
        .expect("create a Quartz mouse move");
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    } else {
        // A runner without event-posting permission still checks the installed area's owner
        // and that winit handles the mouseMoved: callback while the child is first responder.
        println!(
            "Quartz event posting unavailable. Exercising the tracking area's owner in process"
        );
        parent.mouseMoved(&mouse_event(
            NSEventType::MouseMoved,
            location,
            window.windowNumber(),
        ));
    }
}

pub(super) fn press_parent(view: &NSView) {
    let parent = parent_of(view);
    let window = parent.window().expect("host window");
    let location = point_in_window(&parent, PARENT_POINT);
    if CGPreflightPostEventAccess() {
        for kind in [CGEventType::RightMouseDown, CGEventType::RightMouseUp] {
            let event = CGEvent::new_mouse_event(
                None,
                kind,
                quartz_point(&window, location),
                CGMouseButton::Right,
            )
            .expect("create a Quartz right button event");
            CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
        }
    } else {
        // Winit reads the numeric button field. Set it explicitly on an event built
        // in the window's coordinates, then deliver it to the parent responder.
        for kind in [NSEventType::RightMouseDown, NSEventType::RightMouseUp] {
            let event = mouse_event(kind, location, window.windowNumber());
            let quartz = event.CGEvent().expect("Quartz backing for the mouse event");
            CGEvent::set_integer_value_field(
                Some(&quartz),
                CGEventField::MouseEventButtonNumber,
                i64::from(CGMouseButton::Right.0),
            );
            let event = NSEvent::eventWithCGEvent(&quartz).expect("AppKit right button event");
            assert_eq!(event.buttonNumber(), 1);
            if kind == NSEventType::RightMouseDown {
                parent.rightMouseDown(&event);
            } else {
                parent.rightMouseUp(&event);
            }
        }
    }
}

/// Exercise the winit responder directly, as AppKit does when WebKit forwards a key.
pub(super) fn forward_escape(view: &NSView) {
    let parent = parent_of(view);
    let window = parent.window().expect("host window");
    let escape = ns_string!("\u{1b}");
    for kind in [NSEventType::KeyDown, NSEventType::KeyUp] {
        let event =
            NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                kind,
                NSPoint::ZERO,
                NSEventModifierFlags::empty(),
                0.0,
                window.windowNumber(),
                None,
                escape,
                escape,
                false,
                53,
            )
            .expect("create an Escape key event");
        if kind == NSEventType::KeyDown {
            parent.keyDown(&event);
        } else {
            parent.keyUp(&event);
        }
    }
}

pub(super) fn forward_composition(view: &NSView) {
    let parent = parent_of(view);
    let text = ns_string!("composition probe");
    let replacement = NSRange::new(0, 0);
    // SAFETY: Winit's view implements NSTextInputClient. These are its AppKit callbacks with
    // a live NSString and ranges within the marked string, invoked on the main thread.
    unsafe {
        let _: () = msg_send![&parent, setMarkedText: text,
            selectedRange: NSRange::new(0, 1),
            replacementRange: replacement];
        let _: () = msg_send![&parent, insertText: text, replacementRange: replacement];
        let _: () = msg_send![&parent, setMarkedText: ns_string!(""),
            selectedRange: NSRange::new(0, 0), replacementRange: replacement];
    }
}

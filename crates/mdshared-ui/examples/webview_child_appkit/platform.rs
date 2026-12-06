//! AppKit probes for the smoke test. Reads native geometry, checks the host's input
//! tracking and sends test input to the example's window.

use std::ptr;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSTrackingAreaOptions, NSView,
};
use objc2_core_graphics::{
    CGDisplayBounds, CGEvent, CGEventTapLocation, CGEventType, CGMainDisplayID, CGMouseButton,
    CGPreflightPostEventAccess,
};
use objc2_foundation::{NSPoint, NSRange, ns_string};
use objc2_quartz_core::kCAGravityTopLeft;

pub(super) const PARENT_POINT: (f32, f32) = (50.0, 48.0);

fn parent_of(view: &NSView) -> Retained<NSView> {
    // SAFETY: The example calls this on the main thread with its live WKWebView.
    unsafe { view.superview() }.expect("attached WKWebView")
}

pub(super) fn check_view(
    view: &NSView,
    expected: (i32, i32, i32, i32),
    hidden: bool,
    parked: bool,
) {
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
            "backing edges {edges:?}, expected {expected:?}; parent bounds {bounds:?}, +             child frame {frame_in_parent:?}, flipped {}, backing scale {}",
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
    if parked {
        let size = view.visibleRect().size;
        assert!(
            size.width == 0.0 || size.height == 0.0,
            "parked view must be clipped"
        );
    }
    if !hidden && !parked {
        check_layer_order(view, &parent);
    }
}

fn check_layer_order(view: &NSView, parent: &NSView) {
    let root = parent.layer().expect("layer-backed host view");
    let mut child = view.layer().expect("layer-backed WKWebView");
    // AppKit can put a wrapper layer between the child and the parent.
    while let Some(above) = child.superlayer() {
        if ptr::eq(&*above, &*root) {
            break;
        }
        child = above;
    }
    // SAFETY: Core Animation's sublayers array contains only CALayer objects. The app
    // owns the views and reads their layer tree here on the main thread.
    let layers = unsafe { root.sublayers() }.expect("host sublayers");
    let child_index = layers.iter().position(|layer| ptr::eq(&*layer, &*child));
    // SAFETY: This is Core Animation's process-lifetime contents gravity constant.
    let gravity = unsafe { kCAGravityTopLeft };
    let paint_index = layers
        .iter()
        .position(|layer| &*layer.contentsGravity() == gravity)
        .expect("softbuffer's top-left contents layer");
    let paint = layers.objectAtIndex(paint_index);
    assert!(
        child_index.is_some_and(|index| {
            child.zPosition() > paint.zPosition()
                || (child.zPosition() == paint.zPosition() && index > paint_index)
        }),
        "WKWebView must be above the softbuffer layer"
    );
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

fn point_in_window(parent: &NSView) -> NSPoint {
    let (left, top) = PARENT_POINT;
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

pub(super) fn move_over_parent(view: &NSView) {
    check_tracking(view, 1);
    let parent = parent_of(view);
    let window = parent.window().expect("host window");
    let location = point_in_window(&parent);
    if CGPreflightPostEventAccess() {
        let screen = window.convertPointToScreen(location);
        let height = CGDisplayBounds(CGMainDisplayID()).size.height;
        let event = CGEvent::new_mouse_event(
            None,
            CGEventType::MouseMoved,
            NSPoint::new(screen.x, height - screen.y),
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
    let mtm = MainThreadMarker::new().expect("main thread");
    let app = NSApplication::sharedApplication(mtm);
    for kind in [NSEventType::RightMouseDown, NSEventType::RightMouseUp] {
        app.postEvent_atStart(
            &mouse_event(kind, point_in_window(&parent), window.windowNumber()),
            false,
        );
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

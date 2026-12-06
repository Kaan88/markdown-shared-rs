//! AppKit probes for the smoke test. Reads native geometry and queues a press in the
//! example's own window, without requiring permission to post system-wide events.

use std::ptr;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSView};
use objc2_foundation::NSPoint;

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
    let client = parent.convertRectToBacking(parent.bounds());
    let frame = parent.convertRectToBacking(view.frame());
    let x = frame.origin.x - client.origin.x;
    let y = frame.origin.y - client.origin.y;
    let top = if parent.isFlipped() {
        y
    } else {
        client.size.height - y - frame.size.height
    };
    let edges = [x, top, x + frame.size.width, top + frame.size.height];
    let (left, top, right, bottom) = expected;
    for (actual, wanted) in edges.into_iter().zip([left, top, right, bottom]) {
        assert!(
            (actual - f64::from(wanted)).abs() < 0.001,
            "backing edges {edges:?}, expected {expected:?}"
        );
    }
    assert_eq!(view.isHidden(), hidden);
    if parked {
        let size = view.visibleRect().size;
        assert!(
            size.width == 0.0 || size.height == 0.0,
            "parked view must be clipped"
        );
    }
}

pub(super) fn parent_is_first_responder(view: &NSView) -> bool {
    let parent = parent_of(view);
    let window = parent.window().expect("host window");
    window.isKeyWindow()
        && window
            .firstResponder()
            .is_some_and(|responder| ptr::eq(&*responder, &**parent))
}

pub(super) fn press_parent(view: &NSView) {
    let parent = parent_of(view);
    let window = parent.window().expect("host window");
    let mtm = MainThreadMarker::new().expect("main thread");
    let app = NSApplication::sharedApplication(mtm);
    let bounds = parent.bounds();
    let y = if parent.isFlipped() {
        48.0
    } else {
        bounds.size.height - 48.0
    };
    let location = parent.convertPoint_toView(
        NSPoint::new(bounds.origin.x + 50.0, bounds.origin.y + y),
        None,
    );
    for kind in [NSEventType::LeftMouseDown, NSEventType::LeftMouseUp] {
        let event =
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,
                location,
                NSEventModifierFlags::empty(),
                0.0,
                window.windowNumber(),
                None,
                0,
                1,
                1.0,
            )
            .expect("create a mouse event");
        app.postEvent_atStart(&event, false);
    }
}

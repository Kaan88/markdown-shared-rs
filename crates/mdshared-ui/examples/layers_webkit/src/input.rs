//! Pointer input for a WebKitGTK view drawn off screen: the host hands the application its
//! pointer events, and the application gives the ones that land on the page (by
//! `Cx::layer_at`, after its own menus and dialogs had their say) to the view as GDK events,
//! in the view's own coordinates. GTK has no safe way to fill in a button event, so the fields
//! are set through `gdk::ffi`, as GDK sets them for a real press.

use gtk::gdk;
use gtk::glib::translate::{ToGlibPtr, ToGlibPtrMut};
use gtk::prelude::*;

/// Sends a motion to `(x, y)`, then a press and a release of the first button there, to
/// `view` (its coordinates, GTK px). False when the view has no window yet.
pub fn click(view: &impl IsA<gtk::Widget>, x: f64, y: f64) -> bool {
    let widget = view.as_ref();
    let Some(window) = widget.window() else {
        return false;
    };
    let device = window
        .display()
        .default_seat()
        .and_then(|seat| seat.pointer());
    let time = (gtk::glib::monotonic_time() / 1000) as u32;
    let button1 = gdk::ffi::GDK_BUTTON1_MASK;
    for (kind, state) in [
        (gdk::EventType::MotionNotify, 0),
        (gdk::EventType::ButtonPress, 0),
        (gdk::EventType::ButtonRelease, button1),
    ] {
        let mut event = gdk::Event::new(kind);
        let raw: *mut gdk::ffi::GdkEvent = event.to_glib_none_mut().0;
        // SAFETY: `raw` is the event `gdk_event_new` made for `kind`, owned by `event` and
        // alive for this block; its `motion` or `button` member is the one GDK reads for that
        // type. The window is given with a reference of its own, which `gdk_event_free` drops.
        unsafe {
            if kind == gdk::EventType::MotionNotify {
                let m = &mut (*raw).motion;
                m.window = window.to_glib_full();
                m.send_event = 1;
                m.time = time;
                (m.x, m.y, m.x_root, m.y_root) = (x, y, x, y);
                m.state = state;
            } else {
                let b = &mut (*raw).button;
                b.window = window.to_glib_full();
                b.send_event = 1;
                b.time = time;
                (b.x, b.y, b.x_root, b.y_root) = (x, y, x, y);
                b.state = state;
                b.button = 1;
            }
        }
        if let Some(device) = device.as_ref() {
            event.set_device(Some(device));
        }
        widget.event(&event);
    }
    true
}

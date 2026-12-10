//! Pointer input for a WebKitGTK view drawn off screen: the host hands the application its
//! pointer events, and the application gives the ones that land on the page (by
//! `Cx::layer_open_at`, after its own menus and dialogs had their say) to the view as GDK
//! events, in the view's own coordinates. GTK has no safe way to fill in a button event, so the fields
//! are set through `gdk::ffi`, as GDK sets them for a real press.
//!
//! A drag (text selection) is a press, motions with the first button's mask in their state, and
//! a release: WebKit reads the mask, not its own memory of the press, so a motion sent without
//! it while the button is held ends the selection. `x_root` and `y_root` are the point in the
//! root window's coordinates, as GDK fills them (the off-screen window's origin plus the point).

use gtk::gdk;
use gtk::glib::translate::{ToGlibPtr, ToGlibPtrMut};
use gtk::prelude::*;

/// What a pointer event forwarded to the page is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    /// The pointer moved; `held` says whether the first button is down (a drag).
    Motion { held: bool },
    /// The first button went down.
    Press,
    /// The first button came up.
    Release,
}

/// Sends one pointer event at `(x, y)` (the view's coordinates, GTK px) to `view`. False when
/// the view has no window yet.
pub fn send(view: &impl IsA<gtk::Widget>, what: Pointer, x: f64, y: f64) -> bool {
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
    // The state is what was held before the event: a press has no button yet, a release and a
    // motion during a drag have the first.
    let (kind, state) = match what {
        Pointer::Motion { held } => (gdk::EventType::MotionNotify, if held { button1 } else { 0 }),
        Pointer::Press => (gdk::EventType::ButtonPress, 0),
        Pointer::Release => (gdk::EventType::ButtonRelease, button1),
    };
    // The root window's coordinates of the point: the off-screen window's origin plus it.
    let (ox, oy) = window.root_coords(0, 0);
    let (rx, ry) = (f64::from(ox) + x, f64::from(oy) + y);
    let mut event = gdk::Event::new(kind);
    let raw: *mut gdk::ffi::GdkEvent = event.to_glib_none_mut().0;
    // SAFETY: `raw` is the event `gdk_event_new` made for `kind`, owned by `event` and alive
    // for this block; its `motion` or `button` member is the one GDK reads for that type. The
    // window is given with a reference of its own, which `gdk_event_free` drops.
    unsafe {
        if kind == gdk::EventType::MotionNotify {
            let m = &mut (*raw).motion;
            m.window = window.to_glib_full();
            m.send_event = 1;
            m.time = time;
            (m.x, m.y, m.x_root, m.y_root) = (x, y, rx, ry);
            m.state = state;
        } else {
            let b = &mut (*raw).button;
            b.window = window.to_glib_full();
            b.send_event = 1;
            b.time = time;
            (b.x, b.y, b.x_root, b.y_root) = (x, y, rx, ry);
            b.state = state;
            b.button = 1;
        }
    }
    if let Some(device) = device.as_ref() {
        event.set_device(Some(device));
    }
    widget.event(&event);
    true
}

/// A click of the first button at `(x, y)` of `view`: a motion there, a press and a release.
/// False when the view has no window yet.
pub fn click(view: &impl IsA<gtk::Widget>, x: f64, y: f64) -> bool {
    [
        Pointer::Motion { held: false },
        Pointer::Press,
        Pointer::Release,
    ]
    .into_iter()
    .all(|what| send(view, what, x, y))
}

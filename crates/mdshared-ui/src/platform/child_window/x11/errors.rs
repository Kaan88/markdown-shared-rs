//! Keeps X errors raised on GTK's own X connection away from winit, for `host::run_gtk`.
//!
//! Xlib has one error handler for the whole process, and winit installs its own when its event
//! loop opens, in place of GDK's. winit keeps the last error its handler was given and fails at
//! its next check of a request of its own: an error that belongs to GTK's connection (WebKitGTK
//! destroying a GLX window that is already gone, a GLXBadWindow) then makes winit panic with
//! an unrelated message such as "Failed to unfocus input context", and the host ends. winit lets
//! a hook claim an error before it keeps it (`winit::platform::x11::register_xlib_error_hook`).
//! The hook installed here claims exactly the errors whose display is GDK's Xlib display, and
//! leaves every other one, winit's own display included, to winit.
//!
//! GDK's error traps are untouched: while GTK code holds a trap, GDK's own handler is in place
//! and takes the error itself. A claimed error outside a trap is dropped silently: GDK's handler,
//! which would have printed it, is no longer the process's.
//!
//! Deliberately not here: errors on any other connection (a third Xlib display the application
//! opens is the application's to hook), and reporting GTK's errors anywhere.

use std::sync::Once;
use std::sync::atomic::{AtomicUsize, Ordering};

use gtk::prelude::*;
use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

/// GDK's Xlib display, as an address; 0 before [`keep_gtk_errors_from_winit`].
static GTK_DISPLAY: AtomicUsize = AtomicUsize::new(0);
/// winit's Xlib display, as an address; 0 when unknown.
static WINIT_DISPLAY: AtomicUsize = AtomicUsize::new(0);
/// The hook is registered with winit once per process.
static HOOK: Once = Once::new();

/// Makes the X errors of GDK's default display never reach winit (see the module doc). Call it
/// on the GTK thread after `gtk::init` and before any GTK child exists; `winit` is the event
/// loop (or anything with winit's display handle). Returns whether the errors are now kept
/// away: false when GTK has no X11 display, or when GDK and winit share one Xlib display, in
/// which case nothing is claimed, so winit's own errors still reach it. A second call moves the
/// claim to the displays it is given; the hook is registered once.
pub(crate) fn keep_gtk_errors_from_winit(winit: &impl HasDisplayHandle) -> bool {
    let Some(gdk) = gtk::gdk::Display::default().filter(|d| d.type_().name() == "GdkX11Display")
    else {
        return false;
    };
    // SAFETY: `gdk` is a live GdkX11Display, borrowed for the call; the answer is only kept as
    // an address to compare with, never dereferenced.
    let gtk_display = unsafe { super::gdk_x11_display_get_xdisplay(gdk.as_ptr()) }.addr();
    let winit_display = match winit.display_handle().map(|h| h.as_raw()) {
        Ok(RawDisplayHandle::Xlib(d)) => d.display.map_or(0, |p| p.as_ptr().addr()),
        _ => 0,
    };
    if !claims(gtk_display, gtk_display, winit_display) {
        return false;
    }
    GTK_DISPLAY.store(gtk_display, Ordering::Release);
    WINIT_DISPLAY.store(winit_display, Ordering::Release);
    HOOK.call_once(|| {
        winit::platform::x11::register_xlib_error_hook(Box::new(|display, _event| {
            claims(
                display.addr(),
                GTK_DISPLAY.load(Ordering::Acquire),
                WINIT_DISPLAY.load(Ordering::Acquire),
            )
        }));
    });
    true
}

/// Whether an X error raised on the Xlib display at address `display` is GTK's to drop: it is
/// GDK's display (`gtk`), which is known (not 0) and is not winit's (`winit`, 0 when unknown).
/// An error on winit's display always stays winit's, even if the two were one.
fn claims(display: usize, gtk: usize, winit: usize) -> bool {
    display != 0 && display == gtk && display != winit
}

#[cfg(test)]
mod tests {
    use super::claims;

    #[test]
    fn only_errors_on_gtks_own_display_are_kept_from_winit() {
        let (gtk, winit) = (0x1000, 0x2000);
        assert!(claims(gtk, gtk, winit));
        assert!(claims(gtk, gtk, 0), "winit's display unknown");
        assert!(!claims(winit, gtk, winit), "winit's own errors reach winit");
        assert!(!claims(0x3000, gtk, winit), "a third display is not GTK's");
    }

    #[test]
    fn nothing_is_claimed_before_gtks_display_is_known_or_when_both_share_one() {
        assert!(!claims(0, 0, 0));
        assert!(!claims(0x1000, 0, 0x2000));
        assert!(!claims(0x1000, 0, 0));
        assert!(
            !claims(0x1000, 0x1000, 0x1000),
            "one shared display stays winit's"
        );
    }
}

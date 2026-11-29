//! What the system asks of the running application with an Apple Event: to open files
//! ([`on_open`]), or to come back when the person opens it again ([`on_reopen`]).
//!
//! Files: on macOS a double-click in Finder,
//! "Open With", a drop on the Dock icon, or `open -a` reach a bundle as an Apple Event
//! (`kAEOpenDocuments`), not as arguments, and winit 0.30 does not pass that event on. AppKit puts
//! its own handler in place while the application finishes launching (it hands the files to its
//! document system, which knows none of ours, and says "cannot open files in the Markdown
//! document format"), so ours is installed when the application will finish launching, the
//! place Apple names for it: after AppKit's, and before the event that launched the application.
//! Elsewhere there is no such event and [`on_open`] does nothing.
//!
//! Reopen: opening a bundle that is already running (a click on its Dock icon, a double-click on
//! it in Finder, `open -a`) starts no second process; the running one is sent
//! `kAEReopenApplication`, which winit 0.30 does not pass on either. A window the application
//! hid (to the tray) would have no way back by those routes. [`on_reopen`] installs a handler of
//! its own in the same way and at the same time. It takes the place of AppKit's handler, which
//! brings back a minimised window when no window is on screen: an application that asks to be
//! told does that itself. An application that does not call it keeps AppKit's handling, whether
//! or not it calls [`on_open`]. Elsewhere [`on_reopen`] does nothing.

use std::path::PathBuf;

/// Calls `open` with the files each time the system asks this application to open some. Call it
/// once, after the event loop is made and before it runs; `open` runs on the main thread, so it
/// should hand the paths to the loop (an `EventLoopProxy`) rather than open them itself.
pub fn on_open(open: impl Fn(Vec<PathBuf>) + Send + 'static) {
    imp::install(Box::new(open));
}

/// Calls `reopen` each time the person opens this application while it runs (macOS: the Dock
/// icon, Finder, `open -a`). Call it on the main thread once the event loop is made, before or
/// while it runs. `reopen` runs on the main thread and takes the place of AppKit's own answer, so
/// it should hand the request to the loop (an `EventLoopProxy`), which then shows its window,
/// takes it out of the minimised state and focuses it, whether it was hidden, minimised or only
/// behind others. A second call replaces the closure of the first. The event comes only to an
/// application that LaunchServices knows, a bundle; a program started by its path in a
/// terminal is not sent it. Elsewhere this does nothing and `reopen` is dropped unused.
pub fn on_reopen(reopen: impl Fn() + Send + 'static) {
    imp::install_reopen(Box::new(reopen));
}

#[cfg(target_os = "macos")]
mod imp {
    use super::PathBuf;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{AllocAnyThread, define_class, msg_send, sel};
    use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager};
    use std::sync::Mutex;

    type Open = Box<dyn Fn(Vec<PathBuf>) + Send>;
    static OPEN: Mutex<Option<Open>> = Mutex::new(None);

    /// `'aevt'`, `'odoc'` and `'----'` (the direct object: the list of files).
    const CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
    const OPEN_DOCUMENTS: u32 = u32::from_be_bytes(*b"odoc");
    const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "MdsharedOpenDocuments"]
        struct Handler;

        impl Handler {
            #[unsafe(method(willFinishLaunching:))]
            fn will_finish_launching(&self, _note: &AnyObject) {
                set_handler(self);
            }

            #[unsafe(method(handleOpen:withReply:))]
            fn handle_open(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
                let paths = files_of(event);
                if paths.is_empty() {
                    return;
                }
                if let Some(open) = OPEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                    open(paths);
                }
            }
        }
    );

    /// The files an open-documents event names: its direct object is a list of file URLs, or one.
    fn files_of(event: &NSAppleEventDescriptor) -> Vec<PathBuf> {
        let Some(list) = event.paramDescriptorForKeyword(DIRECT_OBJECT) else {
            return Vec::new();
        };
        let path = |d: &NSAppleEventDescriptor| {
            d.fileURLValue()
                .and_then(|url| url.path())
                .map(|p| PathBuf::from(p.to_string()))
        };
        let n = list.numberOfItems();
        if n <= 0 {
            return path(&list).into_iter().collect();
        }
        (1..=n)
            .filter_map(|i| list.descriptorAtIndex(i))
            .filter_map(|d| path(&d))
            .collect()
    }

    /// Makes `handler` the open-documents handler.
    fn set_handler(handler: &Handler) {
        let manager = NSAppleEventManager::sharedAppleEventManager();
        // SAFETY: the selector is the handler's own method, of the signature the manager calls;
        // the handler is kept for the process's life.
        unsafe {
            manager.setEventHandler_andSelector_forEventClass_andEventID(
                handler as &AnyObject,
                sel!(handleOpen:withReply:),
                CORE_EVENT_CLASS,
                OPEN_DOCUMENTS,
            );
        }
    }

    pub(super) fn install(open: Open) {
        use objc2_foundation::{NSNotificationCenter, NSString};
        *OPEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(open);
        // SAFETY: a plain NSObject subclass without instance variables, made with `init`; the
        // event manager and the notification centre do not retain it, so it is never released.
        let handler: Retained<Handler> = unsafe { msg_send![Handler::alloc(), init] };
        // Now, for an application already running, and again when it will finish launching,
        // after AppKit has put its own handler in place.
        set_handler(&handler);
        let name = NSString::from_str("NSApplicationWillFinishLaunchingNotification");
        // SAFETY: the selector is the handler's own one-argument method.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &handler as &AnyObject,
                sel!(willFinishLaunching:),
                Some(&name),
                None,
            );
        }
        std::mem::forget(handler);
    }

    type Reopen = Box<dyn Fn() + Send>;
    static REOPEN: Mutex<Option<Reopen>> = Mutex::new(None);

    /// `'rapp'`, in the class `'aevt'`.
    const REOPEN_APPLICATION: u32 = u32::from_be_bytes(*b"rapp");

    // A class of its own, so that what `on_open` installs does not depend on `on_reopen`, nor
    // the other way round.
    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "MdsharedReopen"]
        struct ReopenHandler;

        impl ReopenHandler {
            #[unsafe(method(willFinishLaunching:))]
            fn will_finish_launching(&self, _note: &AnyObject) {
                set_reopen_handler(self);
            }

            #[unsafe(method(handleReopen:withReply:))]
            fn handle_reopen(&self, _event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
                if let Some(reopen) = REOPEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                    reopen();
                }
            }
        }
    );

    /// Makes `handler` the reopen handler.
    fn set_reopen_handler(handler: &ReopenHandler) {
        let manager = NSAppleEventManager::sharedAppleEventManager();
        // SAFETY: the selector is the handler's own method, of the signature the manager calls;
        // the handler is kept for the process's life.
        unsafe {
            manager.setEventHandler_andSelector_forEventClass_andEventID(
                handler as &AnyObject,
                sel!(handleReopen:withReply:),
                CORE_EVENT_CLASS,
                REOPEN_APPLICATION,
            );
        }
    }

    pub(super) fn install_reopen(reopen: Reopen) {
        use objc2_foundation::{NSNotificationCenter, NSString};
        let first = REOPEN
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(reopen)
            .is_none();
        if !first {
            return;
        }
        // SAFETY: a plain NSObject subclass without instance variables, made with `init`; the
        // event manager and the notification centre do not retain it, so it is never released.
        let handler: Retained<ReopenHandler> = unsafe { msg_send![ReopenHandler::alloc(), init] };
        // Now and when it will finish launching, as for the open-documents handler.
        set_reopen_handler(&handler);
        let name = NSString::from_str("NSApplicationWillFinishLaunchingNotification");
        // SAFETY: the selector is the handler's own one-argument method.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &handler as &AnyObject,
                sel!(willFinishLaunching:),
                Some(&name),
                None,
            );
        }
        std::mem::forget(handler);
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub(super) fn install(_open: Box<dyn Fn(Vec<super::PathBuf>) + Send>) {}

    pub(super) fn install_reopen(_reopen: Box<dyn Fn() + Send>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    // On macOS this changes the test process's Apple Event handler and no more; elsewhere the
    // closure is only dropped. Nothing sends a test process the event: the example `tray`, run
    // as a bundle on CI's macOS job, is what receives it.
    #[test]
    fn asking_to_be_told_of_a_reopen_calls_nothing_by_itself() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let calls = Arc::new(AtomicUsize::new(0));
        for _ in 0..2 {
            let seen = calls.clone();
            on_reopen(move || {
                seen.fetch_add(1, Ordering::SeqCst);
            });
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}

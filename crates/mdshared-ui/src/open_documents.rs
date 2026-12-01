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

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

/// Calls `open` with the files each time the system asks this application to open some. Call it
/// once, after the event loop is made and before it runs; `open` runs on the main thread, so it
/// should hand the paths to the loop (an `EventLoopProxy`) rather than open them itself. A
/// second call replaces the closure. Files asked for while `open` runs (it ran a modal loop,
/// say) are given to it once it returns.
pub fn on_open(open: impl Fn(Vec<PathBuf>) + Send + 'static) {
    imp::install(Box::new(open));
}

/// Calls `reopen` each time the person opens this application while it runs (macOS: the Dock
/// icon, Finder, `open -a`). Call it on the main thread once the event loop is made, before or
/// while it runs. `reopen` runs on the main thread and takes the place of AppKit's own answer, so
/// it should hand the request to the loop (an `EventLoopProxy`), which then shows its window,
/// takes it out of the minimised state and focuses it, whether it was hidden, minimised or only
/// behind others. A second call replaces the closure of the first, also from inside `reopen`. A
/// reopen asked for while `reopen` runs is not passed on: one is being answered. The event comes only to an
/// application that LaunchServices knows, a bundle; a program started by its path in a
/// terminal is not sent it. Elsewhere this does nothing and `reopen` is dropped unused.
pub fn on_reopen(reopen: impl Fn() + Send + 'static) {
    imp::install_reopen(Box::new(reopen));
}

/// Calls the closure kept in `slot` with the lock released, so the closure may set a new one
/// (`on_reopen` again) without waiting on the lock it is called under. It is taken out for the
/// call and put back after, unless a new one was set meanwhile, which then stays. A panic in it
/// stops here (it is called from an Objective-C method, which a panic must not leave), and the
/// closure is kept. While it runs the slot is empty, so the same event arriving inside the call
/// (from a nested run loop) finds none: `false` is answered then, and the caller keeps what the
/// event carried for later (files) or lets it go (a reopen, already being answered).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn call_unlocked<F: ?Sized>(slot: &Mutex<Option<Box<F>>>, call: impl FnOnce(&F)) -> bool {
    let Some(f) = slot.lock().unwrap_or_else(PoisonError::into_inner).take() else {
        return false;
    };
    _ = catch_unwind(AssertUnwindSafe(|| call(&f)));
    let mut held = slot.lock().unwrap_or_else(PoisonError::into_inner);
    if held.is_none() {
        *held = Some(f);
    }
    true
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
    /// Files of an open event that came while `open` ran.
    static PENDING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    /// Whether the open handler is in place: set by the first `install`.
    static OPEN_INSTALLED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);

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
                // Files that come while `open` runs (from a nested run loop) are kept and given
                // to it once it returns.
                if !super::call_unlocked(&OPEN, |open| open(paths.clone())) {
                    PENDING.lock().unwrap_or_else(|e| e.into_inner()).extend(paths);
                    return;
                }
                loop {
                    let more = std::mem::take(&mut *PENDING.lock().unwrap_or_else(|e| e.into_inner()));
                    if more.is_empty() || !super::call_unlocked(&OPEN, |open| open(more.clone())) {
                        return;
                    }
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
        if OPEN_INSTALLED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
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
    /// Whether the reopen handler is in place: set by the first `install_reopen`.
    static REOPEN_INSTALLED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);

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
                super::call_unlocked(&REOPEN, |reopen| reopen());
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
        *REOPEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(reopen);
        // Not by the slot being empty before: it is empty while the closure runs.
        if REOPEN_INSTALLED.swap(true, std::sync::atomic::Ordering::SeqCst) {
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

    #[test]
    fn the_closure_is_called_unlocked_and_may_replace_itself() {
        type Slot = Mutex<Option<Box<dyn Fn() + Send>>>;
        static SLOT: Slot = Mutex::new(None);
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        fn second() {
            CALLS.fetch_add(10, std::sync::atomic::Ordering::SeqCst);
        }
        *SLOT.lock().unwrap() = Some(Box::new(|| {
            CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            // As `on_reopen` from inside the handler: this lock would deadlock under the old call.
            *SLOT.lock().unwrap() = Some(Box::new(second));
        }));
        call_unlocked(&SLOT, |f| f());
        call_unlocked(&SLOT, |f| f());
        assert_eq!(CALLS.load(std::sync::atomic::Ordering::SeqCst), 11);
    }

    #[test]
    fn a_panicking_closure_stops_there_and_is_kept() {
        let slot: Mutex<Option<Box<dyn Fn() + Send>>> =
            Mutex::new(Some(Box::new(|| panic!("a test's panic"))));
        call_unlocked(&slot, |f| f());
        assert!(slot.lock().unwrap().is_some());
        let empty: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);
        assert!(!call_unlocked(&empty, |f| f()));
    }
}

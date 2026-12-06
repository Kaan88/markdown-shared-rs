//! Track one AppKit menu. Its action target lives for this call, and only records
//! a leaf index. No host callback or first-responder change is needed.

use std::cell::Cell;
use std::io;

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSControlStateValueOn, NSMenu, NSMenuItem, NSView};
use objc2_foundation::{NSPoint, NSString};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use super::mapping::Row;
use crate::gfx::Rect;

define_class!(
    // SAFETY: This main-thread NSObject owns only its selection cell.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MdsharedContextMenuTarget"]
    #[ivars = Cell<Option<usize>>]
    struct Target;

    impl Target {
        #[unsafe(method(mdSelect:))]
        fn select(&self, sender: &NSMenuItem) {
            self.ivars().set(usize::try_from(sender.tag()).ok());
        }
    }
);

fn build(title: &NSString, rows: &[Row], target: &Target) -> Retained<NSMenu> {
    let mtm = target.mtm();
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), title);
    menu.setAutoenablesItems(false);
    for row in rows {
        if row.separator {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
        }
        let item = NSMenuItem::new(mtm);
        let title = NSString::from_str(&row.title);
        item.setTitle(&title);
        if !row.children.is_empty() {
            item.setSubmenu(Some(&build(&title, &row.children, target)));
        } else if let Some(command) = row.command {
            item.setTag(command as isize);
            // SAFETY: The target implements this selector for NSMenuItem senders and
            // outlives the menu and every item, including during native tracking.
            unsafe {
                item.setAction(Some(sel!(mdSelect:)));
                item.setTarget(Some(target));
            }
        }
        if row.checkable && row.checked {
            item.setState(NSControlStateValueOn);
        }
        item.setEnabled(row.enabled);
        menu.addItem(&item);
    }
    menu
}

pub(super) fn popup(window: &Window, anchor: Rect, rows: &[Row]) -> io::Result<Option<usize>> {
    let mtm = MainThreadMarker::new().ok_or(io::ErrorKind::Unsupported)?;
    let handle = window
        .window_handle()
        .map_err(|_| io::ErrorKind::Unsupported)?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return Err(io::ErrorKind::Unsupported.into());
    };
    // SAFETY: The borrowed winit window owns this live NSView on the main thread.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    if !view.window().is_some_and(|window| window.isVisible()) {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let bounds = view.bounds();
    let top = f64::from(anchor.bottom());
    let point = NSPoint::new(
        bounds.origin.x + f64::from(anchor.x),
        bounds.origin.y
            + if view.isFlipped() {
                top
            } else {
                bounds.size.height - top
            },
    );
    let target = Target::alloc(mtm).set_ivars(Cell::new(None));
    // SAFETY: Initialize the NSObject superclass after setting this target's ivars.
    let target: Retained<Target> = unsafe { msg_send![super(target), init] };
    let menu = build(&NSString::new(), rows, &target);
    menu.popUpMenuPositioningItem_atLocation_inView(None, point, Some(view));
    Ok(target.ivars().get())
}

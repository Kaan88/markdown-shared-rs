//! The macOS backend: an `NSStatusItem` in the menu bar, through `objc2-app-kit`.
//!
//! AppKit lets a status item be made and touched on the main thread only, while the
//! [`Tray`](super::Tray) is a value that may be moved to any thread, as on the other systems.
//! So the AppKit objects never leave the main thread: they are kept in a list of that thread's
//! own, and the tray holds a number that finds them. [`Icon::open`] and every change made off
//! the main thread answer an error; a tray dropped off it asks the main thread to take the item
//! away, which it does when its run loop turns.
//!
//! The item's button sends its presses to a target object of ours, and has no menu of its own,
//! because a status item with a menu opens it on every click and reports none. For a press that
//! opens the menu ([`bar::answer`]) the menu is lent to the item, the button is pressed once
//! from code, and the menu is taken back. That press runs the menu's own event loop until the
//! menu closes, during which the application's events are handled and it may change the menu
//! or drop the tray; nothing is borrowed across it.
//!
//! The picture given to [`Icon::open`] and [`Icon::set_icon`] is not a template image: it keeps
//! its own colours, as on the other systems. The one given to [`Icon::set_template_icon`] is:
//! AppKit reads its alpha alone and draws the shape in the menu bar's colour.

use std::cell::{Cell, RefCell};
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use mdshared_text::image::{Image, encode_png};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{
    AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class,
    msg_send, sel,
};
use objc2_app_kit::{
    NSApplication, NSBitmapImageRep, NSControlStateValueOff, NSControlStateValueOn, NSEventMask,
    NSEventModifierFlags, NSEventType, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem,
    NSVariableStatusItemLength,
};
use objc2_foundation::{NSData, NSObjectNSThreadPerformAdditions, NSSize, NSString};

use super::bar::{self, Answer, Press, Row};
use super::{Entry, Event, Identity, Inbox};

/// The next tray's number.
static NEXT: AtomicU64 = AtomicU64::new(1);

thread_local! {
    /// The trays' targets, each with its tray's number. Only the main thread's list ever holds
    /// any.
    static TARGETS: RefCell<Vec<(u64, Retained<Target>)>> = const { RefCell::new(Vec::new()) };
}

/// What a target holds.
struct Held {
    inbox: Arc<Inbox>,
    item: Retained<NSStatusItem>,
    menu: RefCell<Option<Retained<NSMenu>>>,
    /// The menu is open: a press meanwhile does not open it again.
    open: Cell<bool>,
}

define_class!(
    // SAFETY: NSObject has no requirements of its subclasses, and Target has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MdsharedTrayTarget"]
    #[ivars = Held]
    struct Target;

    impl Target {
        #[unsafe(method(mdPress:))]
        fn press(&self, _sender: Option<&AnyObject>) {
            self.pressed();
        }

        #[unsafe(method(mdChoose:))]
        fn choose(&self, sender: &NSMenuItem) {
            if let Ok(id) = u32::try_from(sender.tag()) {
                self.ivars().inbox.push(Event::Chosen(id));
            }
        }
    }
);

impl Target {
    /// The button's action: what the event being handled asks for.
    fn pressed(&self) {
        let event = NSApplication::sharedApplication(self.mtm()).currentEvent();
        let (press, control) = event.map_or((Press::NoPointer, false), |e| {
            let press = match e.r#type() {
                NSEventType::LeftMouseDown | NSEventType::LeftMouseUp => Press::Primary,
                NSEventType::RightMouseDown | NSEventType::RightMouseUp => Press::Secondary,
                NSEventType::OtherMouseDown | NSEventType::OtherMouseUp => Press::Other,
                _ => Press::NoPointer,
            };
            (
                press,
                e.modifierFlags().contains(NSEventModifierFlags::Control),
            )
        });
        match bar::answer(press, control) {
            Answer::Report(event) => self.ivars().inbox.push(event),
            Answer::OpenMenu => self.open_menu(),
        }
    }

    /// Opens the menu under the icon and returns when it closed. No menu, nothing.
    fn open_menu(&self) {
        let held = self.ivars();
        let Some(menu) = held.menu.borrow().clone() else {
            return;
        };
        if held.open.replace(true) {
            return;
        }
        // The application may drop the tray while the menu is open; this keeps the target, and
        // with it the item, until the press is over.
        let _keep = self.retain();
        held.item.setMenu(Some(&menu));
        if let Some(button) = held.item.button(self.mtm()) {
            // SAFETY: a plain press of our own button, with no sender.
            unsafe { button.performClick(None) };
        }
        held.item.setMenu(None);
        held.open.set(false);
    }
}

/// Takes the tray `key`'s item out of the menu bar. On the main thread only; elsewhere the list
/// is empty and nothing happens.
fn remove(key: u64) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let target = TARGETS.with_borrow_mut(|all| {
        let at = all.iter().position(|(k, _)| *k == key)?;
        Some(all.swap_remove(at).1)
    });
    let Some(target) = target else {
        return;
    };
    let held = target.ivars();
    if let Some(button) = held.item.button(mtm) {
        // SAFETY: no target and no action: the button sends nothing from here on.
        unsafe {
            button.setTarget(None);
            button.setAction(None);
        }
    }
    if let Some(menu) = held.menu.take() {
        menu.cancelTracking();
    }
    NSStatusBar::systemStatusBar().removeStatusItem(&held.item);
}

define_class!(
    // SAFETY: NSObject has no requirements of its subclasses, and Removal has no Drop.
    #[unsafe(super(NSObject))]
    #[name = "MdsharedTrayRemoval"]
    #[ivars = u64]
    struct Removal;

    impl Removal {
        #[unsafe(method(mdRemove))]
        fn run(&self) {
            remove(*self.ivars());
        }
    }
);

/// Asks the main thread to take the item of tray `key` away.
fn remove_on_main(key: u64) {
    let removal = Removal::alloc().set_ivars(key);
    // SAFETY: NSObject's `init`.
    let removal: Retained<Removal> = unsafe { msg_send![super(removal), init] };
    // SAFETY: the selector is the object's own method, without an argument; the run loop keeps
    // the object until it has run it.
    unsafe {
        removal.performSelectorOnMainThread_withObject_waitUntilDone(sel!(mdRemove), None, false);
    }
}

/// Runs `f` with the target of tray `key`, on the main thread.
fn with_target<T>(key: u64, f: impl FnOnce(&Target, MainThreadMarker) -> T) -> io::Result<T> {
    let mtm = main_thread()?;
    // The target is taken out of the borrow first: `f` calls AppKit, which may call back.
    let target = TARGETS
        .with_borrow(|all| all.iter().find(|(k, _)| *k == key).map(|(_, t)| t.clone()))
        .ok_or_else(|| io::Error::other("the status item is gone"))?;
    Ok(f(&target, mtm))
}

fn main_thread() -> io::Result<MainThreadMarker> {
    MainThreadMarker::new()
        .ok_or_else(|| io::Error::other("a status item is made and changed on the main thread"))
}

/// An `NSImage` of the menu bar's size, with a representation for a screen of one pixel a point
/// and one for two, from what [`bar::pictures`] or [`bar::from_sizes`] answered.
fn picture(
    made: Option<((u32, u32), [Image; 2])>,
    template: bool,
) -> io::Result<Retained<NSImage>> {
    let ((w, h), sized) =
        made.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the icon has no pixels"))?;
    let size = NSSize::new(f64::from(w), f64::from(h));
    let image = NSImage::initWithSize(NSImage::alloc(), size);
    for one in sized {
        let data = NSData::with_bytes(&encode_png(&one));
        let rep = NSBitmapImageRep::imageRepWithData(&data)
            .ok_or_else(|| io::Error::other("AppKit did not take the icon"))?;
        rep.setSize(size);
        image.addRepresentation(&rep);
    }
    image.setTemplate(template);
    Ok(image)
}

/// The tray's handle on its status item.
pub(super) struct Icon {
    key: u64,
}

impl Icon {
    pub(super) fn open(identity: &Identity, icon: &Image, inbox: Arc<Inbox>) -> io::Result<Icon> {
        let mtm = main_thread()?;
        let image = picture(bar::pictures(icon), false)?;
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let Some(button) = item.button(mtm) else {
            NSStatusBar::systemStatusBar().removeStatusItem(&item);
            return Err(io::Error::other("the status item has no button"));
        };
        // The name under which macOS remembers where the person put the item.
        item.setAutosaveName(Some(&NSString::from_str(identity.id)));
        button.setImage(Some(&image));
        button.setToolTip(Some(&NSString::from_str(identity.name)));
        let target = Target::alloc(mtm).set_ivars(Held {
            inbox,
            item: item.clone(),
            menu: RefCell::new(None),
            open: Cell::new(false),
        });
        // SAFETY: NSObject's `init`.
        let target: Retained<Target> = unsafe { msg_send![super(target), init] };
        // SAFETY: the selector is the target's own one-argument method. The button does not
        // retain its target; `TARGETS` does, until `remove` has cleared the button's.
        unsafe {
            button.setTarget(Some(&target));
            button.setAction(Some(sel!(mdPress:)));
        }
        // Every button's release, not its press. A menu opened from the press would run inside
        // the button's mouse tracking and take the release that tracking waits for: the main
        // thread then stays in it until the next click, and an application that ends from a
        // chosen item does not exit.
        button.sendActionOn(
            NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp | NSEventMask::OtherMouseUp,
        );
        let key = NEXT.fetch_add(1, Ordering::Relaxed);
        TARGETS.with_borrow_mut(|all| all.push((key, target)));
        Ok(Icon { key })
    }

    pub(super) fn set_icon(&mut self, icon: &Image) -> io::Result<()> {
        // Checked before AppKit is asked for the picture, as `with_target` checks it again.
        main_thread()?;
        self.show(picture(bar::pictures(icon), false)?)
    }

    pub(super) fn set_template_icon(&mut self, sizes: &[Image]) -> io::Result<()> {
        // Checked before AppKit is asked for the picture, as `with_target` checks it again.
        main_thread()?;
        self.show(picture(bar::from_sizes(sizes), true)?)
    }

    fn show(&mut self, image: Retained<NSImage>) -> io::Result<()> {
        with_target(self.key, |target, mtm| {
            if let Some(button) = target.ivars().item.button(mtm) {
                button.setImage(Some(&image));
            }
        })
    }

    pub(super) fn set_tooltip(&mut self, text: &str) -> io::Result<()> {
        with_target(self.key, |target, mtm| {
            if let Some(button) = target.ivars().item.button(mtm) {
                button.setToolTip(Some(&NSString::from_str(text)));
            }
        })
    }

    pub(super) fn set_menu(&mut self, entries: &[Entry]) -> io::Result<()> {
        let rows = bar::rows(entries);
        with_target(self.key, |target, mtm| {
            let menu = (!rows.is_empty()).then(|| menu(mtm, target, &rows));
            // The old menu is dropped after the borrow ends.
            let old = target.ivars().menu.replace(menu);
            drop(old);
        })
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        if MainThreadMarker::new().is_some() {
            remove(self.key);
        } else {
            remove_on_main(self.key);
        }
    }
}

/// The `NSMenu` of `rows`, whose items are chosen at `target`.
fn menu(mtm: MainThreadMarker, target: &Target, rows: &[Row]) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    // Otherwise AppKit enables and disables the items by what their target answers.
    menu.setAutoenablesItems(false);
    for row in rows {
        let item = match row {
            Row::Separator => NSMenuItem::separatorItem(mtm),
            Row::Item {
                tag,
                title,
                tooltip,
                enabled,
                on,
            } => {
                // SAFETY: the selector is the target's own one-argument method.
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(mtm),
                        &NSString::from_str(title),
                        Some(sel!(mdChoose:)),
                        &NSString::from_str(""),
                    )
                };
                // SAFETY: the item does not retain its target; `TARGETS` does until `remove`,
                // which closes the menu first, and a press that has the menu open keeps it too.
                unsafe { item.setTarget(Some(target)) };
                item.setTag(*tag as isize);
                item.setEnabled(*enabled);
                item.setState(if *on {
                    NSControlStateValueOn
                } else {
                    NSControlStateValueOff
                });
                item.setToolTip(tooltip.as_deref().map(NSString::from_str).as_deref());
                item
            }
        };
        menu.addItem(&item);
    }
    menu
}

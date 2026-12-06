//! Track a GTK3 popup on the same X server as the host. The nested GLib loop
//! services native widgets. Only the outer host loop pumps winit.

use std::cell::Cell;
use std::io;
use std::rc::Rc;

use gtk::{gdk, glib, prelude::*};

use super::mapping::Row;
use crate::gfx::Rect;
use crate::platform::child_window::X11Server;

fn build(rows: &[Row], choice: &Rc<Cell<Option<usize>>>) -> gtk::Menu {
    let menu = gtk::Menu::new();
    for row in rows {
        if row.separator {
            menu.append(&gtk::SeparatorMenuItem::new());
        }
        // GDK strings are NUL-terminated. Keep text after an embedded NUL visible.
        let title = row.title.replace('\0', "�");
        let item = if row.checkable {
            let item = gtk::CheckMenuItem::with_label(&title);
            item.set_active(row.checked);
            item.upcast::<gtk::MenuItem>()
        } else {
            gtk::MenuItem::with_label(&title)
        };
        item.set_sensitive(row.enabled);
        if !row.children.is_empty() {
            item.set_submenu(Some(&build(&row.children, choice)));
        } else if let Some(command) = row.command {
            let choice = choice.clone();
            item.connect_activate(move |_| choice.set(Some(command)));
        }
        menu.append(&item);
    }
    menu.show_all();
    menu
}

pub(super) fn popup(
    server: &X11Server,
    host_scale: f32,
    anchor: Rect,
    rows: &[Row],
) -> io::Result<Option<usize>> {
    let parent = server.gdk_parent().ok_or(io::ErrorKind::Unsupported)?;
    if !parent.is_visible() || !parent.is_viewable() {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let ratio = f64::from(host_scale) / f64::from(parent.scale_factor());
    let coord = |value: f32, extent: i32| {
        ((f64::from(value) * ratio).round() as i32).clamp(0, extent.max(0))
    };
    let (_, _, width, height) = parent.geometry();
    let x = coord(anchor.x, width);
    let y = coord(anchor.y, height);
    let rect = gdk::Rectangle::new(
        x,
        y,
        coord(anchor.right(), width) - x,
        coord(anchor.bottom(), height) - y,
    );

    // A winit press has no current GDK event. Supply the seat's pointing device
    // for GTK's grab, including when the application opened the menu by keyboard.
    let pointer = parent
        .display()
        .default_seat()
        .and_then(|seat| seat.pointer())
        .ok_or(io::ErrorKind::Unsupported)?;
    let mut trigger = gdk::Event::new(gdk::EventType::ButtonPress);
    trigger.set_device(Some(&pointer));
    let choice = Rc::new(Cell::new(None));
    let menu = build(rows, &choice);
    server.popup_menu.set(Some(&menu));
    let tracking = glib::MainLoop::new(None, false);
    let wake = tracking.clone();
    menu.connect_hide(move |_| wake.quit());
    menu.popup_at_rect(
        &parent,
        &rect,
        gdk::Gravity::SouthWest,
        gdk::Gravity::NorthWest,
        Some(&trigger),
    );
    // A failed grab can return before entering tracking. Never wait for a hide
    // signal from a menu that did not open.
    if !menu.is_mapped() {
        return Err(io::ErrorKind::Unsupported.into());
    }
    tracking.run();
    Ok(choice.get())
}

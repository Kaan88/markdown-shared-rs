//! Track a GTK3 popup on the same X server as the host. The nested GLib loop
//! services native widgets. Only the outer host loop pumps winit.

use std::cell::Cell;
use std::io;
use std::rc::Rc;

use gtk::{gdk, glib, prelude::*};

use super::mapping::Row;
use crate::gfx::Rect;
use crate::platform::child_window::{SurfaceFrame, X11Server};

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

/// The menu's anchor in the GDK parent window's coordinates (GDK's logical px, `gdk_scale`
/// device px each): `anchor` (the host's logical px from the content's top left, at
/// `host_scale`) moved past the shadow's margin (`frame.m` device px, so `m / gdk_scale` here)
/// and clamped to the content's rectangle, which is `frame.content` device px from the margin.
/// A frame that knows no content (zero size) clamps to the parent's `extent` alone. Returns
/// x, y, width and height. Without a margin this is the old anchor, the anchor scaled and
/// clamped to the parent.
fn anchor_rect(
    anchor: Rect,
    host_scale: f32,
    gdk_scale: i32,
    extent: (i32, i32),
    frame: SurfaceFrame,
) -> (i32, i32, i32, i32) {
    let gdk_scale = f64::from(gdk_scale.max(1));
    let ratio = f64::from(host_scale) / gdk_scale;
    let m = f64::from(frame.m) / gdk_scale;
    let low = m.round() as i32;
    let high = |content: u32, extent: i32| {
        let extent = extent.max(0);
        if frame.content == (0, 0) {
            extent
        } else {
            (((f64::from(frame.m) + f64::from(content)) / gdk_scale).round() as i32)
                .min(extent)
                .max(low.min(extent))
        }
    };
    let (hx, hy) = (
        high(frame.content.0, extent.0),
        high(frame.content.1, extent.1),
    );
    let coord = |value: f32, high: i32| {
        let at = (f64::from(value) * ratio + m).round();
        // Non-finite or vast values saturate in the cast; the clamp brings them in.
        (at as i32).clamp(low.min(high), high)
    };
    let (x, y) = (coord(anchor.x, hx), coord(anchor.y, hy));
    (
        x,
        y,
        coord(anchor.right(), hx) - x,
        coord(anchor.bottom(), hy) - y,
    )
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
    let (_, _, width, height) = parent.geometry();
    let (x, y, w, h) = anchor_rect(
        anchor,
        host_scale,
        parent.scale_factor(),
        (width, height),
        server.surface(),
    );
    let rect = gdk::Rectangle::new(x, y, w, h);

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

#[cfg(test)]
mod tests {
    use super::*;

    /// The anchor as it was computed before the margin: scaled, rounded, clamped to the parent.
    fn old(anchor: Rect, host: f32, gdk: i32, extent: (i32, i32)) -> (i32, i32, i32, i32) {
        let ratio = f64::from(host) / f64::from(gdk);
        let coord = |value: f32, extent: i32| {
            ((f64::from(value) * ratio).round() as i32).clamp(0, extent.max(0))
        };
        let x = coord(anchor.x, extent.0);
        let y = coord(anchor.y, extent.1);
        (
            x,
            y,
            coord(anchor.right(), extent.0) - x,
            coord(anchor.bottom(), extent.1) - y,
        )
    }

    #[test]
    fn without_a_margin_the_anchor_is_the_old_one() {
        for (anchor, host, gdk, extent) in [
            (Rect::new(87.5, 100.5, 0.0, 0.0), 1.0, 1, (520, 320)),
            (Rect::new(10.0, 20.0, 30.0, 40.0), 2.0, 2, (520, 320)),
            (Rect::new(10.0, 20.0, 30.0, 40.0), 2.0, 1, (1040, 640)),
            (Rect::new(-5.0, 900.0, 3000.0, 4.0), 1.5, 1, (780, 480)),
            (
                Rect::new(f32::NAN, f32::INFINITY, 1.0, 1.0),
                1.0,
                1,
                (520, 320),
            ),
        ] {
            assert_eq!(
                anchor_rect(anchor, host, gdk, extent, SurfaceFrame::default()),
                old(anchor, host, gdk, extent),
                "{anchor:?} {host} {gdk}"
            );
        }
    }

    #[test]
    fn the_anchor_moves_by_the_margin_and_stays_on_the_content() {
        // Scale 1: a 520x320 content in a 592x392 surface.
        let frame = SurfaceFrame {
            m: 36,
            content: (520, 320),
            radius: 8,
        };
        let extent = (592, 392);
        let at = |anchor| anchor_rect(anchor, 1.0, 1, extent, frame);
        assert_eq!(at(Rect::new(87.0, 100.0, 0.0, 0.0)), (123, 136, 0, 0));
        assert_eq!(at(Rect::new(10.0, 20.0, 30.0, 40.0)), (46, 56, 30, 40));
        // Clamped to the content, not to the surface: never on the shadow.
        assert_eq!(at(Rect::new(-50.0, -50.0, 0.0, 0.0)), (36, 36, 0, 0));
        assert_eq!(at(Rect::new(600.0, 400.0, 0.0, 0.0)), (556, 356, 0, 0));
        assert_eq!(
            at(Rect::new(500.0, 300.0, 100.0, 100.0)),
            (536, 336, 20, 20)
        );
        // Host scale 2 under GDK scale 2: the margin is 72 device px, 36 GDK px.
        let frame = SurfaceFrame {
            m: 72,
            content: (1040, 640),
            radius: 16,
        };
        let got = anchor_rect(Rect::new(10.0, 20.0, 5.0, 5.0), 2.0, 2, (592, 392), frame);
        assert_eq!(got, (46, 56, 5, 5));
        // Host scale 2 under GDK scale 1 (GDK_SCALE unset): GDK px are device px.
        let got = anchor_rect(Rect::new(10.0, 20.0, 5.0, 5.0), 2.0, 1, (1184, 784), frame);
        assert_eq!(got, (92, 112, 10, 10));
        // Nonsense: no panic, inside the content.
        let (x, y, w, h) = anchor_rect(
            Rect::new(f32::NAN, f32::NEG_INFINITY, f32::INFINITY, 1.0),
            1.0,
            0,
            extent,
            SurfaceFrame {
                m: 36,
                content: (520, 320),
                radius: 0,
            },
        );
        assert!((36..=556).contains(&x) && (36..=356).contains(&y) && w >= 0 && h >= 0);
    }
}

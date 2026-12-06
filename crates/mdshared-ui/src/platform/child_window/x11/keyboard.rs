//! Keep parent keyboard focus when X delivers keys to a GTK descendant under the pointer.
//! The filter handles core and XInput2 key events. Winit still handles the key map, input
//! method, and delivery to the host. The filter leaves unrelated GTK windows alone.

use std::ffi::c_void;
use std::ptr::{NonNull, null_mut};
use std::rc::{Rc, Weak};

use gtk::gdk::ffi;
use x11_dl::{xinput2, xlib};
use x11rb::protocol::xproto::{
    ConnectionExt, EventMask, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, KeyPressEvent,
};

use super::Server;

pub(super) struct Filter(Box<State>);

struct State {
    server: Weak<Server>,
    display: NonNull<xlib::Display>,
    xi_opcode: Option<i32>,
}

impl Filter {
    pub(super) fn new(server: &Rc<Server>, display: NonNull<xlib::Display>) -> Self {
        let xi_opcode = server
            .connection
            .query_extension(b"XInputExtension")
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .filter(|reply| reply.present)
            .map(|reply| i32::from(reply.major_opcode));
        let state = Box::new(State {
            server: Rc::downgrade(server),
            display,
            xi_opcode,
        });
        // SAFETY: This runs on GTK's thread. The boxed callback data remains live until
        // Drop removes the filter on the same thread. NULL selects a global GDK filter.
        unsafe { ffi::gdk_window_add_filter(null_mut(), Some(filter_key), state.data()) };
        Self(state)
    }
}

impl Drop for Filter {
    fn drop(&mut self) {
        // SAFETY: The callback and its still-live data match the original registration.
        unsafe { ffi::gdk_window_remove_filter(null_mut(), Some(filter_key), self.0.data()) };
    }
}

impl State {
    fn data(&self) -> *mut c_void {
        std::ptr::from_ref(self).cast_mut().cast()
    }
}

unsafe extern "C" fn filter_key(
    raw: *mut ffi::GdkXEvent,
    _: *mut ffi::GdkEvent,
    data: *mut c_void,
) -> ffi::GdkFilterReturn {
    // SAFETY: GDK passes the State registered above and an XEvent from its X11 display,
    // both valid for this callback. XAnyEvent is the common header of every XEvent.
    let (state, event, display) = unsafe {
        let event = &*raw.cast::<xlib::XEvent>();
        (&*data.cast::<State>(), event, event.any.display)
    };
    if display != state.display.as_ptr() {
        return ffi::GDK_FILTER_CONTINUE;
    }
    let Some(server) = state
        .server
        .upgrade()
        .filter(|s| !s.watched.borrow().is_empty())
    else {
        return ffi::GDK_FILTER_CONTINUE;
    };
    // SAFETY: The native event and any populated XInput cookie remain live until GDK
    // resumes translating the event. decode_key checks the event type and extension.
    let Some(event) = (unsafe { decode_key(event, state.xi_opcode) }) else {
        return ffi::GDK_FILTER_CONTINUE;
    };
    let forwarded = forward_key(&server, event);
    server.wake_after_gtk_requests(false);
    if forwarded {
        ffi::GDK_FILTER_REMOVE
    } else {
        ffi::GDK_FILTER_CONTINUE
    }
}

unsafe fn decode_key(event: &xlib::XEvent, xi_opcode: Option<i32>) -> Option<KeyPressEvent> {
    match event.get_type() {
        xlib::KeyPress | xlib::KeyRelease => {
            // SAFETY: The type selects the XKeyEvent member.
            let key = unsafe { event.key };
            Some(KeyPressEvent {
                response_type: key.type_ as u8,
                detail: key.keycode.try_into().ok()?,
                time: key.time as u32,
                root: key.root.try_into().ok()?,
                event: key.window.try_into().ok()?,
                root_x: key.x_root as i16,
                root_y: key.y_root as i16,
                state: (key.state as u16).into(),
                same_screen: key.same_screen != 0,
                ..KeyPressEvent::default()
            })
        }
        xlib::GenericEvent => {
            // SAFETY: A generic event has the cookie member.
            let cookie = unsafe { event.generic_event_cookie };
            if Some(cookie.extension) != xi_opcode
                || !matches!(cookie.evtype, xinput2::XI_KeyPress | xinput2::XI_KeyRelease)
            {
                return None;
            }
            // SAFETY: GDK populated the XInput2 cookie before calling its filters.
            // For XI_KeyPress and XI_KeyRelease the non-null payload is an XIDeviceEvent.
            let key = unsafe { cookie.data.cast::<xinput2::XIDeviceEvent>().as_ref()? };
            let buttons = if key.buttons.mask_len > 0 && !key.buttons.mask.is_null() {
                // SAFETY: A nonempty cookie button mask contains at least one byte.
                unsafe { *key.buttons.mask }
            } else {
                0
            };
            let modifiers = key.mods.effective as u16 & 0xff;
            let buttons = u16::from(buttons & 0b11_1110) << 7;
            let group = (key.group.effective as u16 & 3) << 13;
            Some(KeyPressEvent {
                response_type: key.evtype as u8,
                detail: key.detail.try_into().ok()?,
                time: key.time as u32,
                root: key.root.try_into().ok()?,
                event: key.event.try_into().ok()?,
                root_x: key.root_x.floor() as i16,
                root_y: key.root_y.floor() as i16,
                state: (modifiers | buttons | group).into(),
                same_screen: true,
                ..KeyPressEvent::default()
            })
        }
        _ => None,
    }
}

fn forward_key(server: &Server, mut event: KeyPressEvent) -> bool {
    use gtk::prelude::WidgetExt;
    if server
        .popup_menu
        .upgrade()
        .is_some_and(|menu| menu.is_mapped())
    {
        return false;
    }
    if server.focused_window() != Some(server.parent) {
        return false;
    }
    let Some(branch) = server.branch_under(server.parent, event.event) else {
        return false;
    };
    if !server
        .watched
        .borrow()
        .get(&branch)
        .and_then(Weak::upgrade)
        .is_some_and(|live| live.get())
    {
        return false;
    }
    let mask = match event.response_type {
        KEY_PRESS_EVENT => EventMask::KEY_PRESS,
        KEY_RELEASE_EVENT => EventMask::KEY_RELEASE,
        _ => return false,
    };
    let c = &server.connection;
    if event.same_screen {
        if let Some(at) = c
            .translate_coordinates(event.root, server.parent, event.root_x, event.root_y)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
        {
            event.event_x = at.dst_x;
            event.event_y = at.dst_y;
        }
        event.child = branch;
    }
    event.event = server.parent;
    // Winit selects core keys on its window, even when GTK selected XI2 on the child.
    c.send_event(false, server.parent, mask, event)
        .is_ok_and(|cookie| cookie.check().is_ok())
}

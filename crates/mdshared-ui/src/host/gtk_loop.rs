//! Wait for host work on GTK's main context: the X11 host of `run_gtk`, and the host on either
//! window system of `run_gtk_native`. The host still owns event handling and deadlines.
//! Deliberately outside this loop are WebKit views and their native window placement.

use std::ffi::OsStr;
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

use gtk::glib::{self, IOCondition, MainContext, MainLoop, Priority, source};
use gtk::prelude::*;
use winit::error::EventLoopError;
use winit::event_loop::EventLoop;
use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};

use super::handler::Host;
use super::{App, Wake};

pub(super) fn init() -> Result<(), glib::BoolError> {
    if !gtk::is_initialized() {
        if !allows_x11(std::env::var_os("GDK_BACKEND").as_deref()) {
            return Err(glib::bool_error!("GDK_BACKEND must allow x11 or *"));
        }
        gtk::gdk::set_allowed_backends("x11");
    } else if !gtk::is_initialized_main_thread() {
        return Err(glib::bool_error!("GTK was initialized on another thread"));
    }
    gtk::init()?;
    // GTK may already have been initialized by the app, before we could select its backend.
    if !gtk::gdk::Display::default().is_some_and(|d| d.type_().name() == "GdkX11Display") {
        return Err(glib::bool_error!("GTK needs an X11 display for the host"));
    }
    Ok(())
}

/// GTK on whichever window system GDK picks (`GDK_BACKEND`, else Wayland where there is one),
/// for [`run_gtk_native`](super::handler::run_gtk_native). Only the thread is checked.
pub(super) fn init_native() -> Result<(), glib::BoolError> {
    if gtk::is_initialized() && !gtk::is_initialized_main_thread() {
        return Err(glib::bool_error!("GTK was initialized on another thread"));
    }
    gtk::init()
}

fn allows_x11(backends: Option<&OsStr>) -> bool {
    backends.is_none_or(|backends| {
        backends
            .as_encoded_bytes()
            .split(|byte| *byte == b',')
            .any(|name| matches!(name, b"x11" | b"*"))
    })
}

pub(super) fn run<A: App>(
    event_loop: &mut EventLoop<Wake<A::Message>>,
    host: &mut Host<A>,
) -> Result<(), EventLoopError> {
    let context = MainContext::default();
    let glib_loop = MainLoop::new(Some(&context), false);
    loop {
        // Each pump starts by checking XPending, which flushes the shared X connection and
        // checks events already buffered by Xlib. After host work (including a softbuffer
        // present), pump again before sleeping: buffered X requests and events do not make
        // the descriptor readable. Keep GTK callbacks moving during a stream of winit events.
        loop {
            host.gtk_pump_work = false;
            match event_loop.pump_app_events(Some(Duration::ZERO), host) {
                PumpStatus::Exit(0) => return Ok(()),
                PumpStatus::Exit(code) => return Err(EventLoopError::ExitFailure(code)),
                PumpStatus::Continue => {
                    // Checked child requests can already have read focus events off the
                    // fd after this turn's focus query. Reconcile on another pump.
                    let child_work = host.drain_x11_child_events();
                    if !host.gtk_pump_work && !child_work {
                        break;
                    }
                    context.iteration(false);
                }
            }
        }

        let wake = glib_loop.clone();
        let fd = source::unix_fd_source_new(
            event_loop.as_raw_fd(),
            IOCondition::IN,
            Some("mdshared-ui winit events"),
            Priority::DEFAULT,
            move |_, _| {
                wake.quit();
                glib::ControlFlow::Break
            },
        );
        fd.attach(Some(&context));

        let child_fd = host.x11_child_fd().map(|fd| {
            let wake = glib_loop.clone();
            let source = source::unix_fd_source_new(
                fd,
                IOCondition::IN | IOCondition::HUP | IOCondition::ERR,
                Some("mdshared-ui X11 child events"),
                Priority::DEFAULT,
                move |_, _| {
                    wake.quit();
                    glib::ControlFlow::Break
                },
            );
            source.attach(Some(&context));
            source
        });

        let deadline = host.next_deadline.map(|at| {
            let wake = glib_loop.clone();
            let source = source::timeout_source_new(
                timeout_delay(at, Instant::now()),
                Some("mdshared-ui host deadline"),
                Priority::DEFAULT,
                move || {
                    wake.quit();
                    glib::ControlFlow::Break
                },
            );
            source.attach(Some(&context));
            source
        });

        // GTK sources keep dispatching while winit sleeps. The FD and deadline sources end
        // this wait; remove both before pumping so the next turn can set a fresh deadline.
        glib_loop.run();
        fd.destroy();
        if let Some(source) = child_fd {
            source.destroy();
        }
        if let Some(source) = deadline {
            source.destroy();
        }
    }
}

fn timeout_delay(at: Instant, now: Instant) -> Duration {
    let remaining = at.saturating_duration_since(now);
    // GLib takes an unsigned 32-bit millisecond interval. Round up so winit sees a due
    // deadline, and recheck unusually distant deadlines after GLib's longest interval.
    let millis = remaining.as_nanos().div_ceil(1_000_000);
    Duration::from_millis(u32::try_from(millis).unwrap_or(u32::MAX).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gdk_backends_must_include_x11_or_the_wildcard_when_set() {
        assert!(allows_x11(None));
        for list in ["x11", "*", "wayland,x11", "wayland,*"] {
            assert!(allows_x11(Some(OsStr::new(list))), "{list:?}");
        }
        for list in [
            "",
            "wayland",
            "wayland,broadway",
            "x11-extra",
            "wayland, x11",
        ] {
            assert!(!allows_x11(Some(OsStr::new(list))), "{list:?}");
        }
    }

    #[test]
    fn glib_timeouts_round_up_and_fit_its_millisecond_range() {
        let now = Instant::now();
        let max = Duration::from_millis(u64::from(u32::MAX));
        for (deadline, expected) in [
            (now - Duration::from_millis(1), Duration::ZERO),
            (now, Duration::ZERO),
            (now + Duration::from_nanos(1), Duration::from_millis(1)),
            (now + Duration::from_millis(2), Duration::from_millis(2)),
            (now + max + Duration::from_secs(1), max),
        ] {
            assert_eq!(timeout_delay(deadline, now), expected);
        }
    }
}

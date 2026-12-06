//! Run with `host-gtk` under an X11 display and a session bus. A GTK source wakes the idle
//! host and changes the window's colour. A separate X11 connection reads the new colour before
//! the host sets its timer and exits. CI bounds the whole run with a watchdog.

#[cfg(target_os = "linux")]
mod linux {
    use std::cell::Cell;
    use std::fs;
    use std::io;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use gtk::glib;
    use mdshared_ui::gfx::{Painter, Rect, rgb};
    use mdshared_ui::host::{self, App, Config, Cx, Event, Presented};
    use mdshared_ui::theme::LIGHT;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::image::Image;
    use x11rb::protocol::xproto::{ConnectionExt, InputFocus};

    const QUIET: Duration = Duration::from_millis(650);
    const LATE: Duration = Duration::from_millis(250);
    const NEW_COLOUR: u32 = 0x376b91;

    struct ThreadSample {
        cpu_ns: u64,
        sleeps: u64,
    }

    impl ThreadSample {
        fn read() -> io::Result<Self> {
            let schedstat = fs::read_to_string("/proc/thread-self/schedstat")?;
            let status = fs::read_to_string("/proc/thread-self/status")?;
            let cpu_ns = schedstat.split_whitespace().next();
            let sleeps = status
                .lines()
                .find_map(|line| line.strip_prefix("voluntary_ctxt_switches:"));
            Ok(Self {
                cpu_ns: read_counter(cpu_ns)?,
                sleeps: read_counter(sleeps)?,
            })
        }
    }

    fn read_counter(value: Option<&str>) -> io::Result<u64> {
        value
            .and_then(|value| value.trim().parse().ok())
            .ok_or_else(|| io::Error::other("missing scheduler counter in /proc/thread-self"))
    }

    struct GtkWake {
        scheduled: Instant,
        dispatched: Instant,
        before: io::Result<ThreadSample>,
        after: io::Result<ThreadSample>,
    }

    enum Message {
        GtkWake(GtkWake),
        Pixel(Result<u32, String>),
    }

    struct Probe {
        changed_colour: bool,
        focused_window: bool,
        requested_blur: bool,
        frame_to_read: Option<u64>,
        timer: Option<Instant>,
        finished: Rc<Cell<bool>>,
    }

    impl App for Probe {
        type Message = Message;

        fn start(&mut self, cx: &mut Cx<'_, Message>) {
            assert!(gtk::is_initialized_main_thread());
            assert!(matches!(
                cx.window().window_handle().unwrap().as_raw(),
                RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)
            ));
            let proxy = cx.proxy();
            // Let the first expose, resize and focus events settle before measuring idle.
            glib::timeout_add_local_once(Duration::from_millis(250), move || {
                let before = ThreadSample::read();
                let scheduled = Instant::now() + QUIET;
                glib::timeout_add_local_once(QUIET, move || {
                    proxy.send(Message::GtkWake(GtkWake {
                        scheduled,
                        dispatched: Instant::now(),
                        before,
                        after: ThreadSample::read(),
                    }));
                });
            });
        }

        fn event(&mut self, cx: &mut Cx<'_, Message>, event: Event) {
            if event == Event::Focus(false) && self.changed_colour {
                assert!(
                    self.requested_blur,
                    "the GTK menu grab sent a spurious focus loss"
                );
                assert!(!cx.focused());
                self.finished.set(true);
                cx.exit();
            }
        }

        fn draw(&mut self, _: &mut Cx<'_, Message>, p: &mut Painter, damage: Rect) {
            let colour = if self.changed_colour {
                rgb(NEW_COLOUR)
            } else {
                LIGHT.page
            };
            p.fill(damage, colour);
        }

        fn message(&mut self, cx: &mut Cx<'_, Message>, message: Message) {
            match message {
                Message::GtkWake(wake) => {
                    assert!(!self.changed_colour);
                    assert!(wake.dispatched < wake.scheduled + LATE, "GTK woke late");
                    assert!(cx.now() < wake.dispatched + LATE, "winit woke late");
                    let before = wake.before.unwrap();
                    let after = wake.after.unwrap();
                    let cpu = Duration::from_nanos(after.cpu_ns - before.cpu_ns);
                    let sleeps = after.sleeps - before.sleeps;
                    println!(
                        "Idle for {QUIET:?}: {sleeps} voluntary context switches, {cpu:?} on CPU"
                    );
                    assert!(sleeps <= 4, "the idle UI thread woke repeatedly");
                    assert!(cpu < Duration::from_millis(50), "the idle UI thread spun");

                    assert!(
                        cx.focused(),
                        "the childless host has keyboard focus before the menu"
                    );
                    self.changed_colour = true;
                    self.frame_to_read = Some(cx.next_frame());
                    cx.request_redraw_all();
                    // Activate a real GTK menu item from inside its tracking loop. The
                    // pending host frame and the timer below still have to run afterward.
                    glib::idle_add_local_once(|| {
                        use gtk::prelude::*;
                        let menu = gtk::grab_get_current()
                            .unwrap()
                            .downcast::<gtk::Menu>()
                            .unwrap();
                        menu.activate_item(&menu.children()[0], true);
                    });
                    let item = mdshared_ui::menu::Item::new(7, "Reply")
                        .checked(true)
                        .into();
                    assert_eq!(
                        cx.show_native_context_menu(Rect::new(16.0, 16.0, 0.0, 0.0), &[item])
                            .unwrap(),
                        Some(7)
                    );
                }
                Message::Pixel(pixel) => {
                    let pixel = pixel.expect("read the pixel from the X server");
                    assert_eq!(
                        pixel, NEW_COLOUR,
                        "the message-driven frame got stuck in the X11 connection"
                    );
                    println!("X server pixel after message-driven redraw: {pixel:#08x}");
                    // The first host deadline is set only after the server pixel was checked.
                    let deadline = cx.now() + Duration::from_millis(120);
                    self.timer = Some(deadline);
                    cx.timer_at("probe", deadline);
                }
            }
        }

        fn presented(&mut self, cx: &mut Cx<'_, Message>, report: &Presented) {
            if !self.focused_window && report.ok && report.on_screen {
                // Xvfb runs this probe without a window manager to activate the host.
                set_focus(xid(cx));
                self.focused_window = true;
            }
            if self
                .frame_to_read
                .is_some_and(|frame| report.frame >= frame)
                && report.ok
                && report.on_screen
            {
                self.frame_to_read = None;
                let window = xid(cx);
                let proxy = cx.proxy();
                // The read uses a separate X connection and runs before sending the next host
                // message. It cannot flush the present or wake winit before taking the sample.
                glib::timeout_add_local_once(Duration::from_millis(80), move || {
                    proxy.send(Message::Pixel(
                        server_pixel(window).map_err(|err| err.to_string()),
                    ));
                });
            }
        }

        fn timer_fired(&mut self, cx: &mut Cx<'_, Message>, name: &str) {
            assert_eq!(name, "probe");
            let late = cx.now().checked_duration_since(self.timer.take().unwrap());
            println!("Host timer lateness: {late:?}");
            assert!(
                late.is_some_and(|late| late < LATE),
                "host timer missed its deadline"
            );
            assert!(
                cx.focused(),
                "the command kept keyboard focus after selection"
            );
            // A real transfer still has to reach the app after the grab events drain.
            self.requested_blur = true;
            set_focus(x11rb::NONE);
        }
    }

    fn xid(cx: &Cx<'_, Message>) -> u32 {
        match cx.window().window_handle().unwrap().as_raw() {
            RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).unwrap(),
            RawWindowHandle::Xcb(handle) => handle.window.get(),
            _ => unreachable!("the host opened an X11 window"),
        }
    }

    fn set_focus(window: u32) {
        let (observer, _) = x11rb::connect(None).unwrap();
        observer
            .set_input_focus(InputFocus::NONE, window, x11rb::CURRENT_TIME)
            .unwrap()
            .check()
            .unwrap();
    }

    fn server_pixel(window: u32) -> Result<u32, Box<dyn std::error::Error>> {
        let (observer, _) = x11rb::connect(None)?;
        let (image, _) = Image::get(&observer, window, 16, 16, 1, 1)?;
        Ok(image.get_pixel(0, 0) & 0x00ff_ffff)
    }

    pub(super) fn run() {
        let finished = Rc::new(Cell::new(false));
        let app = Probe {
            changed_colour: false,
            focused_window: false,
            requested_blur: false,
            frame_to_read: None,
            timer: None,
            finished: finished.clone(),
        };
        let result = host::run_gtk(Config::new("GTK host smoke test"), app);
        if std::env::args().any(|arg| arg == "--reject-gdk-backend") {
            let error = result.expect_err("the X11 host must reject a Wayland-only GDK_BACKEND");
            assert!(error.to_string().contains("GDK_BACKEND"), "{error}");
            println!("Rejected incompatible GDK_BACKEND: {error}");
            return;
        }
        result.unwrap();
        assert!(finished.get(), "the host exited before the probe completed");
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    linux::run();
}

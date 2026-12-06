//! Run with `host-gtk` under an X11 display and a session bus. A GTK source wakes the idle
//! host, which then fires its own timer and exits. CI bounds the whole run with a watchdog.

#[cfg(target_os = "linux")]
mod linux {
    use std::cell::Cell;
    use std::fs;
    use std::io;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use gtk::glib;
    use mdshared_ui::gfx::{Painter, Rect};
    use mdshared_ui::host::{self, App, Config, Cx, Event};
    use mdshared_ui::theme::LIGHT;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    const QUIET: Duration = Duration::from_millis(650);
    const LATE: Duration = Duration::from_millis(250);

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

    struct Probe {
        timer: Option<Instant>,
        finished: Rc<Cell<bool>>,
    }

    impl App for Probe {
        type Message = GtkWake;

        fn start(&mut self, cx: &mut Cx<'_, GtkWake>) {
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
                    proxy.send(GtkWake {
                        scheduled,
                        dispatched: Instant::now(),
                        before,
                        after: ThreadSample::read(),
                    });
                });
            });
        }

        fn event(&mut self, _: &mut Cx<'_, GtkWake>, _: Event) {}

        fn draw(&mut self, _: &mut Cx<'_, GtkWake>, p: &mut Painter, damage: Rect) {
            p.fill(damage, LIGHT.page);
        }

        fn message(&mut self, cx: &mut Cx<'_, GtkWake>, wake: GtkWake) {
            assert!(self.timer.is_none());
            assert!(wake.dispatched < wake.scheduled + LATE, "GTK woke late");
            assert!(cx.now() < wake.dispatched + LATE, "winit woke late");
            let before = wake.before.unwrap();
            let after = wake.after.unwrap();
            let cpu = Duration::from_nanos(after.cpu_ns - before.cpu_ns);
            let sleeps = after.sleeps - before.sleeps;
            println!("Idle for {QUIET:?}: {sleeps} voluntary context switches, {cpu:?} on CPU");
            assert!(sleeps <= 4, "the idle UI thread woke repeatedly");
            assert!(cpu < Duration::from_millis(50), "the idle UI thread spun");

            // This is the host's first deadline. No further GTK source or X input is needed.
            let deadline = cx.now() + Duration::from_millis(120);
            self.timer = Some(deadline);
            cx.timer_at("probe", deadline);
        }

        fn timer_fired(&mut self, cx: &mut Cx<'_, GtkWake>, name: &str) {
            assert_eq!(name, "probe");
            let late = cx.now().checked_duration_since(self.timer.take().unwrap());
            println!("Host timer lateness: {late:?}");
            assert!(
                late.is_some_and(|late| late < LATE),
                "host timer missed its deadline"
            );
            self.finished.set(true);
            cx.exit();
        }
    }

    pub(super) fn run() {
        let finished = Rc::new(Cell::new(false));
        let app = Probe {
            timer: None,
            finished: finished.clone(),
        };
        host::run_gtk(Config::new("GTK host smoke test"), app).unwrap();
        assert!(finished.get(), "the host exited before the probe completed");
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    linux::run();
}

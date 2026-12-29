//! The loop with real windows, on a desktop that is never shown (`test_desktop.rs`): the tests
//! that need winit, softbuffer and the system to answer. What can be decided without a window is
//! tested in `desk_tests.rs`, `windows.rs` and `turn.rs`. Here are the application and the loop of
//! the tests, one window as before and each window by itself; the rest is in `loop_tests/`.
//!
//! winit makes one event loop in a process, so one thread owns it and the tests take turns on it
//! ([`real`]). Each has a host and windows of its own and leaves none behind. Nothing here reads
//! the real keyboard or pointer: what a person does is given to the host as the event it is
//! reduced to, or as the message the system would send.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::rc::Rc;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use winit::event::{DeviceId, ElementState, MouseButton};
use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
use winit::platform::windows::EventLoopBuilderExtWindows;

use super::super::pane::{FAIL_AT, Stage};
use super::super::{Cx, Event, KeyPress, Presented, test_desktop as system};
use super::*;
use crate::gfx::{Painter, Rect};
use crate::host::OpenAt;
use crate::keys::{KeyName, Mods};

#[path = "loop_tests/closing.rs"]
mod closing;
#[path = "loop_tests/keyboard.rs"]
mod keyboard;
#[path = "loop_tests/opening.rs"]
mod opening;
#[path = "loop_tests/owners.rs"]
mod owners;

const SECOND: Duration = Duration::from_secs(1);

/// What the application of the tests was told, in order, with the window each call came with.
#[derive(Clone, Debug, PartialEq)]
enum Said {
    Started,
    Told(Event),
    Drew,
    /// A frame was presented to a window that is on the screen (`true`) or still hidden.
    Presented(bool),
    Got(u32),
    Timer(String),
    Closed(WindowKey),
    NoneLeft,
    /// Asked for its accessibility nodes.
    #[cfg(feature = "a11y")]
    Tree,
}

type Work = dyn FnOnce(&mut Probe, &mut Cx<'_, Job>) + Send;

/// A message: something to do in the application, with the `Cx` it came with.
struct Job(Box<Work>);

type Once = Box<dyn FnOnce(&mut Cx<'_, Job>)>;

type Hook<A> = Box<dyn FnMut(&mut Cx<'_, Job>, A)>;

#[derive(Default)]
struct Probe {
    log: Vec<(WindowKey, Said)>,
    /// It goes on without a window.
    stays: bool,
    on_start: Option<Once>,
    on_draw: Option<Hook<()>>,
    /// A frame was presented to a window that is on the screen.
    on_seen: Option<Hook<()>>,
    on_timer: Option<Hook<String>>,
    on_event: Option<Hook<Event>>,
}

impl App for Probe {
    type Message = Job;

    fn start(&mut self, cx: &mut Cx<'_, Job>) {
        self.log.push((cx.window_key(), Said::Started));
        if let Some(f) = self.on_start.take() {
            f(cx);
        }
    }

    fn event(&mut self, cx: &mut Cx<'_, Job>, event: Event) {
        self.log.push((cx.window_key(), Said::Told(event.clone())));
        if let Some(f) = self.on_event.as_mut() {
            f(cx, event);
        }
    }

    fn draw(&mut self, cx: &mut Cx<'_, Job>, p: &mut Painter, _damage: Rect) {
        self.log.push((cx.window_key(), Said::Drew));
        let (w, h) = cx.size();
        p.fill(Rect::new(0.0, 0.0, w, h), crate::theme::LIGHT.page);
        if let Some(f) = self.on_draw.as_mut() {
            f(cx, ());
        }
    }

    fn message(&mut self, cx: &mut Cx<'_, Job>, message: Job) {
        (message.0)(self, cx);
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, Job>, name: &str) {
        self.log.push((cx.window_key(), Said::Timer(name.into())));
        if let Some(f) = self.on_timer.as_mut() {
            f(cx, name.into());
        }
    }

    fn presented(&mut self, cx: &mut Cx<'_, Job>, report: &Presented) {
        if report.ok {
            self.log
                .push((cx.window_key(), Said::Presented(report.on_screen)));
        }
        if report.on_screen
            && let Some(f) = self.on_seen.as_mut()
        {
            f(cx, ());
        }
    }

    fn window_closed(&mut self, cx: &mut Cx<'_, Job>, key: WindowKey) {
        self.log.push((cx.window_key(), Said::Closed(key)));
    }

    fn last_window_closed(&mut self, cx: &mut Cx<'_, Job>) {
        self.log.push((cx.window_key(), Said::NoneLeft));
        if !self.stays {
            cx.exit();
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(
        &mut self,
        cx: &mut Cx<'_, Job>,
        tree: &mut crate::a11y::Tree,
    ) -> accesskit::NodeId {
        self.log.push((cx.window_key(), Said::Tree));
        let root = tree.root();
        tree.add(
            root,
            crate::a11y::window(cx.title(), cx.scale(), Vec::new()),
        );
        root
    }
}

type Step = Box<dyn FnOnce(&mut Host<Probe>, &ActiveEventLoop)>;

/// The host, with what a test does to it at the end of a turn.
struct Driver {
    host: Host<Probe>,
    steps: Vec<Step>,
}

impl ApplicationHandler<Wake<Job>> for Driver {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        self.host.resumed(el);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, wake: Wake<Job>) {
        self.host.user_event(el, wake);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        self.host.window_event(el, id, event);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        for step in std::mem::take(&mut self.steps) {
            step(&mut self.host, el);
        }
        self.host.about_to_wait(el);
    }
}

/// A running application and its loop, turned by the test.
struct Real<'a> {
    ev: &'a mut EventLoop<Wake<Job>>,
    driver: Driver,
    /// The loop ended: [`super::run`] would have returned.
    ended: bool,
}

/// Runs `test` on the loop's thread with an application begun from `config`, and passes on its
/// panic.
fn real(config: Config, probe: impl FnOnce() -> Probe + Send + 'static, test: fn(&mut Real)) {
    type Work = Box<dyn FnOnce(&mut EventLoop<Wake<Job>>) + Send>;
    static THREAD: OnceLock<Mutex<Sender<Work>>> = OnceLock::new();
    let thread = THREAD.get_or_init(|| {
        let (send, work) = channel::<Work>();
        std::thread::spawn(move || {
            system::enter();
            let mut ev = EventLoop::<Wake<Job>>::with_user_event()
                .with_any_thread(true)
                .build()
                .expect("an event loop");
            for w in work {
                w(&mut ev);
            }
        });
        Mutex::new(send)
    });
    let (done, result) = channel();
    let work: Work = Box::new(move |ev| {
        let r = catch_unwind(AssertUnwindSafe(|| {
            let host = make_host(ev, config, probe());
            let mut real = Real {
                ev,
                driver: Driver {
                    host,
                    steps: Vec::new(),
                },
                ended: false,
            };
            real.settle();
            test(&mut real);
        }));
        let _ = done.send(r);
    });
    thread
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .send(work)
        .expect("the loop's thread runs");
    match result.recv_timeout(180 * SECOND) {
        Ok(Ok(())) => {}
        // Said again here: what the loop's thread printed is kept with another test's output.
        Ok(Err(panic)) => match (
            panic.downcast_ref::<String>(),
            panic.downcast_ref::<&'static str>(),
        ) {
            (Some(text), _) => panic!("on the loop's thread: {text}"),
            (_, Some(text)) => panic!("on the loop's thread: {text}"),
            _ => resume_unwind(panic),
        },
        Err(e) => panic!("the loop's thread gave no answer: {e}"),
    }
}

/// [`real`] with a plain window of 300 by 200 titled "one".
fn plain(test: fn(&mut Real)) {
    real(titled("one"), Probe::default, test);
}

/// [`plain`], for an application that goes on without a window.
fn staying(test: fn(&mut Real)) {
    let stays = || Probe {
        stays: true,
        ..Probe::default()
    };
    real(titled("one"), stays, test);
}

fn titled(title: &str) -> Config {
    Config::new(title).size(300.0, 200.0).min_size(50.0, 50.0)
}

impl Real<'_> {
    /// One turn, waiting at most `wait` for something to happen.
    fn pump(&mut self, wait: Duration) {
        if self.ended {
            return;
        }
        if let PumpStatus::Exit(_) = self.ev.pump_app_events(Some(wait), &mut self.driver) {
            self.ended = true;
        }
    }

    /// Turns the loop until everything under way has been done.
    fn settle(&mut self) {
        for _ in 0..12 {
            self.pump(Duration::ZERO);
        }
    }

    /// Turns the loop until `done`, which is what the test waits for.
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Host<Probe>) -> bool) {
        let end = Instant::now() + 10 * SECOND;
        while !done(&mut self.driver.host) {
            assert!(Instant::now() < end, "waited in vain: {what}");
            self.pump(Duration::from_millis(2));
        }
    }

    /// Does `f` in the loop, between two events, and then what it asked for.
    fn on<R: 'static>(
        &mut self,
        f: impl FnOnce(&mut Host<Probe>, &ActiveEventLoop) -> R + 'static,
    ) -> R {
        let out = Rc::new(RefCell::new(None));
        let to = out.clone();
        self.driver.steps.push(Box::new(move |host, el| {
            let r = f(host, el);
            host.settle(el);
            *to.borrow_mut() = Some(r);
        }));
        for _ in 0..100 {
            if let Some(r) = out.borrow_mut().take() {
                return r;
            }
            self.pump(Duration::ZERO);
        }
        panic!("the loop did not come to the step");
    }

    /// Does `f` in a call to the application with the window `key`.
    fn cx<R: 'static>(
        &mut self,
        key: WindowKey,
        f: impl FnOnce(&mut Cx<'_, Job>) -> R + 'static,
    ) -> R {
        self.on(move |host, el| {
            let mut out = None;
            host.with(el, key, |t| {
                t.call(Instant::now(), |_, cx| out = Some(f(cx)));
            });
            out.expect("the window is open")
        })
    }

    fn open(&mut self, config: Config) -> WindowKey {
        let key = self
            .cx(WindowKey::FIRST, move |cx| cx.open_window(config))
            .expect("the window opens");
        self.settle();
        key
    }

    /// Gives the window an event of winit's.
    fn event(&mut self, key: WindowKey, event: WindowEvent) {
        self.on(move |host, el| {
            let id = host.desk.pane(key).expect("open").win.window.id();
            host.window_event(el, id, event);
        });
    }

    /// Gives the window an event as it is after the reduction (a key, which winit lets nobody
    /// else make).
    fn tell(&mut self, key: WindowKey, event: Event) {
        self.on(move |host, el| {
            host.with(el, key, |t| t.tell(Instant::now(), event));
        });
    }

    fn host(&mut self) -> &mut Host<Probe> {
        &mut self.driver.host
    }

    fn pane(&mut self, key: WindowKey) -> &Pane {
        self.driver.host.desk.pane(key).expect("the window is open")
    }

    fn hwnd(&mut self, key: WindowKey) -> isize {
        super::super::run::hwnd(&self.pane(key).win.window).expect("a handle")
    }

    /// What was said since the last time.
    fn log(&mut self) -> Vec<(WindowKey, Said)> {
        std::mem::take(&mut self.driver.host.app.log)
    }

    /// The same, of one window.
    fn log_of(&mut self, key: WindowKey) -> Vec<Said> {
        let mine = |(k, s)| (k == key).then_some(s);
        self.log().into_iter().filter_map(mine).collect()
    }
}

impl Drop for Real<'_> {
    /// Closes every window and ends the loop, also after a test that failed.
    fn drop(&mut self) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            FAIL_AT.set(None);
            platform::owner::MOVING.set(false);
            platform::owner::on_move(None);
            if self.ended {
                return;
            }
            self.driver.steps.clear();
            self.on(|host, el| {
                host.app = Probe {
                    stays: true,
                    ..Probe::default()
                };
                let keys: Vec<WindowKey> = host.desk.book.keys().collect();
                for key in keys {
                    host.desk.book.close(key);
                }
                host.settle(el);
                if let Some(pane) = host.desk.part(WindowKey::NONE) {
                    host.leave(*pane);
                }
            });
            // winit destroys a window by a message of its own.
            self.settle();
            self.driver.steps.push(Box::new(|host, el| {
                host.desk.exit = true;
                el.exit();
            }));
            for _ in 0..100 {
                self.pump(Duration::ZERO);
            }
        }));
    }
}

fn count(log: &[Said], what: &Said) -> usize {
    log.iter().filter(|s| *s == what).count()
}

fn press() -> WindowEvent {
    WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        state: ElementState::Pressed,
        button: MouseButton::Left,
    }
}

fn moved_to(x: f64, y: f64) -> WindowEvent {
    WindowEvent::CursorMoved {
        device_id: DeviceId::dummy(),
        position: winit::dpi::PhysicalPosition::new(x, y),
    }
}

fn escape() -> Event {
    Event::Key(KeyPress {
        name: Some(KeyName::Escape),
        mods: Mods::default(),
        text: None,
        repeat: false,
    })
}

const ONE: WindowKey = WindowKey::FIRST;

// ---- one window, as before -----------------------------------------------------------------

#[test]
fn a_window_is_drawn_and_presented_while_hidden_then_shown_and_then_the_loop_rests() {
    plain(|r| {
        let log = r.log();
        assert!(log.iter().all(|(k, _)| *k == ONE), "{log:?}");
        let said: Vec<&Said> = log.iter().map(|(_, s)| s).collect();
        let at = |s: &Said| said.iter().position(|x| *x == s).expect("said");
        assert_eq!(at(&Said::Started), 0);
        assert!(at(&Said::Drew) < at(&Said::Presented(false)));
        assert!(at(&Said::Presented(false)) < at(&Said::Presented(true)));
        let h = r.hwnd(ONE);
        assert!(system::visible(h));
        // Nothing to do: it waits for an event, and nothing is drawn however often it turns.
        r.settle();
        assert_eq!(r.on(|_, el| el.control_flow()), ControlFlow::Wait);
        assert_eq!(r.log(), Vec::new());
    });
}

#[test]
fn the_last_window_ends_the_application_that_says_nothing_about_it() {
    plain(|r| {
        r.log();
        r.driver.steps.push(Box::new(|host, el| {
            host.with(el, ONE, |t| {
                t.call(Instant::now(), |_, cx| {
                    assert!(cx.close_window(cx.window_key()));
                    assert!(!cx.close_window(cx.window_key()), "once");
                    assert_eq!(cx.windows(), Vec::new());
                });
            });
            host.settle(el);
        }));
        r.settle();
        assert!(r.ended);
        assert_eq!(
            r.log(),
            [
                (WindowKey::NONE, Said::Closed(ONE)),
                (WindowKey::NONE, Said::NoneLeft),
            ]
        );
    });
}

#[test]
fn a_request_to_close_closes_nothing_by_itself() {
    plain(|r| {
        r.log();
        let h = r.hwnd(ONE);
        system::ask_to_close(h);
        r.settle();
        assert_eq!(r.log_of(ONE), [Said::Told(Event::CloseRequested)]);
        assert!(system::exists(h) && !r.ended);
    });
}

// ---- each window by itself -------------------------------------------------------------------

#[test]
fn a_window_at_work_draws_alone() {
    plain(|r| {
        let two = r.open(titled("two"));
        r.log();
        for _ in 0..5 {
            r.cx(two, |cx| cx.request_redraw(Rect::new(0.0, 0.0, 10.0, 10.0)));
            r.settle();
        }
        let log = r.log();
        let drew = |key| log.iter().filter(|e| **e == (key, Said::Drew)).count();
        assert_eq!((drew(ONE), drew(two)), (0, 5));
        // From the other window's call it is the same.
        r.cx(ONE, move |cx| {
            cx.with_window(two, |cx| cx.request_redraw_all());
        });
        r.settle();
        let log = r.log();
        let drew = |key| log.iter().filter(|e| **e == (key, Said::Drew)).count();
        assert_eq!((drew(ONE), drew(two)), (0, 1));
    });
}

#[test]
fn the_loop_waits_for_the_earliest_deadline_whichever_window_has_it() {
    plain(|r| {
        let two = r.open(titled("two"));
        let now = Instant::now();
        let (far, near) = (now + 3600 * SECOND, now + 1800 * SECOND);
        let waits = |r: &mut Real| {
            r.settle();
            r.on(|_, el| el.control_flow())
        };
        for (a, b) in [(ONE, two), (two, ONE)] {
            // The far one alone, in one window; then a nearer one in the other.
            r.cx(a, move |cx| cx.timer_at("far", far));
            assert_eq!(waits(r), ControlFlow::WaitUntil(far));
            r.cx(b, move |cx| cx.timer_at("near", near));
            assert_eq!(waits(r), ControlFlow::WaitUntil(near));
            r.cx(b, |cx| assert!(cx.cancel_timer("near")));
            assert_eq!(waits(r), ControlFlow::WaitUntil(far));
            // The names are each window's own.
            r.cx(b, |cx| assert!(!cx.cancel_timer("far")));
            r.cx(a, |cx| assert!(cx.cancel_timer("far")));
            assert_eq!(waits(r), ControlFlow::Wait);
        }
        // And it comes, with a far one in both.
        r.cx(ONE, move |cx| cx.timer_at("far", far));
        r.cx(two, move |cx| {
            cx.timer_at("far", near);
            cx.timer_at("soon", Instant::now() + Duration::from_millis(30));
        });
        r.log();
        let soon = (two, Said::Timer("soon".into()));
        r.until("the timer", |h| h.app.log.contains(&soon));
        assert_eq!(r.log(), [soon]);
    });
}

#[test]
fn a_scale_belongs_to_the_window_that_is_on_the_monitor() {
    plain(|r| {
        let two = r.open(titled("two"));
        let was = r.pane(ONE).st.scale;
        let to = if was == 2.0 { 1.0 } else { 2.0 };
        r.log();
        let h = r.hwnd(two);
        system::change_dpi(h, (96.0 * to) as u32);
        r.settle();
        assert_eq!((r.pane(ONE).st.scale, r.pane(two).st.scale), (was, to));
        let log = r.log();
        assert!(
            log.contains(&(two, Said::Told(Event::Scale(to)))),
            "{log:?}"
        );
        assert!(log.contains(&(two, Said::Drew)));
        assert!(log.iter().all(|(k, _)| *k == two), "{log:?}");
        // Its bitmap is of its own size.
        let p = r.pane(two);
        assert_eq!((p.win.bmp.width, p.win.bmp.height), p.win.content_size());
    });
}

#[test]
fn the_other_windows_deadlines_come_while_one_is_held_by_its_frame() {
    plain(|r| {
        let two = r.open(titled("two"));
        let h = r.hwnd(ONE);
        // Not only that they come: that they come inside the hold, which lasts until they have.
        let seen = Rc::new(RefCell::new(Vec::new()));
        let to = seen.clone();
        r.host().app.on_timer = Some(Box::new(move |_, name| {
            to.borrow_mut().push((name, system::holding()));
        }));
        for attempt in 1.. {
            assert!(
                attempt <= 50,
                "the hold never began before the timers were due"
            );
            seen.borrow_mut().clear();
            r.log();
            let due = Instant::now() + Duration::from_millis(50 * attempt);
            r.cx(two, move |cx| {
                cx.timer_at("a", due);
                cx.timer_at("b", due + Duration::from_millis(40));
            });
            platform::owner::MOVING.set(true);
            let both = seen.clone();
            system::hold_frame(h, move || both.borrow().len() == 2);
            // One turn: the whole of the hold is inside it.
            r.until("the hold", |_| system::hold_began().is_some());
            platform::owner::MOVING.set(false);
            if system::hold_began().is_some_and(|began| began < due) {
                break;
            }
            // On a machine this busy the timers did not have to wait for the hold: once more,
            // with more time.
            let both = seen.clone();
            r.until("both timers", move |_| both.borrow().len() == 2);
        }
        let timer = |n: &str| (two, Said::Timer(n.into()));
        assert_eq!(r.log(), [timer("a"), timer("b")]);
        assert_eq!(*seen.borrow(), [("a".into(), true), ("b".into(), true)]);
    });
}

// ---- accessibility ---------------------------------------------------------------------------

#[cfg(feature = "a11y")]
#[test]
fn each_window_serves_a_tree_of_its_own_and_a_change_asks_only_the_window_it_is_in() {
    plain(|r| {
        let two = r.open(titled("two"));
        let name = |r: &mut Real, key| {
            let access = r.pane(key).access.lock().unwrap();
            let update = access.tree.full(access.focus);
            let root = update
                .nodes
                .iter()
                .find(|(id, _)| *id == access.tree.root());
            root.unwrap().1.label().map(str::to_string)
        };
        assert_eq!(name(r, ONE).as_deref(), Some("one"));
        assert_eq!(name(r, two).as_deref(), Some("two"));
        // Asked here, since another program may ask any window at any time: from then on both
        // keep their trees up.
        for key in [ONE, two] {
            let h = r.hwnd(key);
            assert!(system::ask_for_tree(h));
        }
        r.settle();
        for key in [ONE, two] {
            r.log();
            r.cx(key, |cx| cx.accessibility_changed());
            r.settle();
            assert_eq!(r.log(), [(key, Said::Tree)]);
        }
        // A title set in one is in its tree, after the redraw it asked for, and in no other.
        r.cx(two, |cx| {
            cx.set_title("new");
            cx.accessibility_changed();
        });
        r.settle();
        assert_eq!(name(r, ONE).as_deref(), Some("one"));
        assert_eq!(name(r, two).as_deref(), Some("new"));
        // It closes with its tree asked for, and the other can still be asked.
        r.cx(ONE, move |cx| cx.close_window(two));
        r.settle();
        assert!(r.host().desk.leaving.is_empty(), "its adapter is gone");
        let h = r.hwnd(ONE);
        assert!(system::ask_for_tree(h));
    });
}

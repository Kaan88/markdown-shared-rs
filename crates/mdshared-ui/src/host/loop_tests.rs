//! The loop with real windows, on a desktop that is never shown (`test_desktop.rs`): the tests
//! that need winit, softbuffer and the system to answer. What can be decided without a window is
//! tested in `desk_tests.rs`, `windows.rs` and `turn.rs`.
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
                if let Some(pane) = host.desk.take(WindowKey::NONE) {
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

// ---- opening ---------------------------------------------------------------------------------

#[test]
fn a_window_opened_later_has_its_own_first_frame_before_it_is_seen() {
    plain(|r| {
        r.log();
        let two = r.cx(ONE, |cx| {
            let two = cx.open_window(titled("two").size(500.0, 100.0)).unwrap();
            assert_eq!(cx.windows(), [ONE, two]);
            // It exists, is not shown yet, and can be set up from here.
            let seen = cx.with_window(two, |cx| (cx.window().is_visible(), cx.size()));
            assert_eq!(seen, Some((Some(false), (500.0, 100.0))));
            two
        });
        r.settle();
        let log = r.log();
        assert!(!log.contains(&(ONE, Said::Drew)), "{log:?}");
        let two_said: Vec<Said> = log
            .into_iter()
            .filter_map(|(k, s)| (k == two).then_some(s))
            .collect();
        let at = |s: &Said| two_said.iter().position(|x| x == s).expect("said");
        assert!(at(&Said::Drew) < at(&Said::Presented(false)));
        assert!(at(&Said::Presented(false)) < at(&Said::Presented(true)));
        assert_eq!(count(&two_said, &Said::Started), 0);
        let h = r.hwnd(two);
        assert!(system::visible(h));
        assert_eq!(system::owner(h), 0, "independent");
        assert_eq!(r.pane(ONE).st.size, (300.0, 200.0));
        assert_eq!(r.pane(two).st.size, (500.0, 100.0));
        // The caches are there once.
        assert_eq!(r.host().fonts.made(), 1);
    });
}

#[test]
fn windows_can_be_opened_from_the_start_call_and_come_after_the_first() {
    let probe = || Probe {
        on_start: Some(Box::new(|cx| {
            cx.open_window(titled("two").owned_by(cx.window_key()))
                .unwrap();
        })),
        ..Probe::default()
    };
    real(titled("one"), probe, |r| {
        let log = r.log();
        let shown = |k: u64| {
            log.iter()
                .position(|e| *e == (WindowKey(k), Said::Presented(true)))
        };
        assert!(shown(1).unwrap() < shown(2).unwrap(), "{log:?}");
        let (one, two) = (r.hwnd(ONE), r.hwnd(WindowKey(2)));
        assert_eq!(system::owner(two), one);
    });
}

#[test]
fn an_open_that_fails_at_any_step_leaves_nothing_and_the_next_one_works() {
    // In the background, so that every step is taken.
    real(titled("one").background(true), Probe::default, |r| {
        for stage in [
            Stage::Window,
            Stage::Background,
            Stage::Access,
            Stage::Surface,
        ] {
            r.log();
            let error = r.cx(ONE, move |cx| {
                FAIL_AT.set(Some(stage));
                let e = cx.open_window(titled("broken").modal_to(ONE)).unwrap_err();
                assert_eq!(FAIL_AT.get(), None, "the step was come to");
                assert_eq!(cx.windows(), [ONE]);
                assert!(!cx.blocked(), "no dialog stands over it");
                e
            });
            match stage {
                Stage::Window => assert!(matches!(error, OpenError::Window(_))),
                Stage::Background => assert_eq!(error, OpenError::Background),
                Stage::Access => assert_eq!(error, OpenError::Access),
                Stage::Surface => assert!(matches!(error, OpenError::Surface(_))),
            }
            r.settle();
            let titles = system::titles();
            assert!(!titles.contains(&"broken".to_string()), "{stage:?}");
            assert_eq!(r.log(), Vec::new(), "nobody was told of it: {stage:?}");
            // The others go on, and the next one opens.
            r.cx(ONE, |cx| cx.request_redraw_all());
            r.settle();
            assert_eq!(count(&r.log_of(ONE), &Said::Drew), 1);
            let next = r.open(titled("next"));
            assert!(system::titles().contains(&"next".to_string()));
            assert!(count(&r.log_of(next), &Said::Drew) > 0);
            r.cx(ONE, move |cx| cx.close_window(next));
            r.settle();
            assert!(!system::titles().contains(&"next".to_string()));
        }
    });
}

#[test]
fn a_first_window_that_cannot_be_made_ends_the_loop_and_the_application_is_not_started() {
    let probe = || {
        FAIL_AT.set(Some(Stage::Surface));
        Probe::default()
    };
    real(titled("one"), probe, |r| {
        assert!(r.ended);
        assert_eq!(r.log(), Vec::new());
    });
}

#[test]
fn a_window_is_refused_without_its_owner_in_a_draw_after_the_end_and_beside_gtk() {
    let probe = || Probe {
        on_draw: Some(Box::new(|cx, ()| {
            assert_eq!(cx.open_window(titled("no")), Err(OpenError::NotNow));
            // Nor through another window's `Cx`.
            for key in cx.windows() {
                let r = cx.with_window(key, |cx| cx.open_window(titled("no")));
                assert!(r.is_none_or(|r| r == Err(OpenError::NotNow)));
            }
        })),
        ..Probe::default()
    };
    real(titled("one"), probe, |r| {
        let two = r.open(titled("two"));
        r.cx(ONE, move |cx| {
            cx.close_window(two);
            let late = cx.open_window(titled("no").owned_by(two));
            assert_eq!(late, Err(OpenError::NoOwner));
            let never = cx.open_window(titled("no").modal_to(WindowKey::NONE));
            assert_eq!(never, Err(OpenError::NoOwner));
        });
        r.on(|host, el| {
            host.desk.one_window = true;
            host.with(el, ONE, |t| {
                t.call(Instant::now(), |_, cx| {
                    let r = cx.open_window(titled("no"));
                    assert_eq!(r, Err(OpenError::OneWindow));
                });
            });
            host.desk.one_window = false;
        });
        r.driver.steps.push(Box::new(|host, el| {
            host.with(el, ONE, |t| {
                t.call(Instant::now(), |_, cx| {
                    cx.exit();
                    let r = cx.open_window(titled("no"));
                    assert_eq!(r, Err(OpenError::NotNow));
                });
            });
        }));
        r.settle();
        assert!(r.ended);
    });
}

#[test]
fn a_window_opens_over_its_owner_and_a_fixed_one_cannot_be_sized() {
    plain(|r| {
        r.cx(ONE, |cx| {
            let to = winit::dpi::PhysicalPosition::new(200, 150);
            cx.window().set_outer_position(to);
        });
        r.settle();
        let dialog = r.open(
            titled("two")
                .size(120.0, 80.0)
                .owned_by(ONE)
                .resizable(false),
        );
        let middle = |r: &mut Real, key| {
            let c = r.cx(key, |cx| cx.content_rect()).expect("known on Windows");
            (c.x + c.w as i32 / 2, c.y + c.h as i32 / 2)
        };
        let (a, b) = (middle(r, ONE), middle(r, dialog));
        assert!(
            (a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1,
            "{a:?} {b:?}"
        );
        let (one, two) = (r.hwnd(ONE), r.hwnd(dialog));
        assert!(system::sizable(one) && !system::sizable(two));
        let before = system::rect(two);
        r.cx(dialog, |cx| {
            cx.toggle_maximize();
            cx.title_double_click();
        });
        r.settle();
        assert_eq!(system::rect(two), before);
        assert!(!r.pane(dialog).st.maximized);
        // Its edge is a place like any other.
        r.log();
        r.event(dialog, moved_to(1.0, 40.0));
        r.event(dialog, press());
        let pressed = |s: &Said| matches!(s, Said::Told(Event::Press { .. }));
        assert!(r.log_of(dialog).iter().any(pressed));
        // A place asked for is the place taken.
        let at = r.open(titled("three").open_at(OpenAt::At { x: 40, y: 60 }));
        let c = r.cx(at, |cx| cx.content_rect()).unwrap();
        assert_eq!((c.x, c.y), (40, 60));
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
        r.on(move |_, _| {});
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
        r.cx(two, |cx| {
            cx.timer_at("a", Instant::now() + Duration::from_millis(40));
            cx.timer_at("b", Instant::now() + Duration::from_millis(80));
        });
        r.log();
        // Not only that they come: that they come in time, inside the hold.
        let seen = Rc::new(RefCell::new(Vec::new()));
        let to = seen.clone();
        r.host().app.on_timer = Some(Box::new(move |_, name| {
            to.borrow_mut().push((name, system::holding()));
        }));
        platform::owner::MOVING.set(true);
        system::hold_frame(h, Duration::from_millis(400));
        // One turn: the whole of the hold is inside it.
        let begun = Instant::now();
        r.pump(Duration::from_millis(20));
        assert!(begun.elapsed() >= Duration::from_millis(400));
        platform::owner::MOVING.set(false);
        let timer = |n: &str| (two, Said::Timer(n.into()));
        assert_eq!(r.log(), [timer("a"), timer("b")]);
        assert_eq!(*seen.borrow(), [("a".into(), true), ("b".into(), true)]);
    });
}

// ---- owners ----------------------------------------------------------------------------------

#[test]
fn a_modal_window_takes_the_owners_input_until_it_closes() {
    plain(|r| {
        // The owner had a press under way, and the pointer over it.
        r.event(ONE, moved_to(50.0, 50.0));
        r.event(ONE, press());
        r.log();
        let dialog = r.open(titled("two").modal_to(ONE));
        let owner = r.hwnd(ONE);
        assert!(!system::enabled(owner));
        let ended = r.log_of(ONE);
        assert_eq!(
            ended
                .iter()
                .filter(|s| matches!(s, Said::Told(Event::PressLost { .. } | Event::PointerLeave)))
                .count(),
            2,
            "{ended:?}"
        );
        r.cx(ONE, |cx| assert!(cx.blocked()));
        r.cx(dialog, |cx| {
            assert!(!cx.blocked());
            assert_eq!(cx.owner(), Some(ONE));
        });
        r.log();
        // What a person does there is told to nobody.
        for event in [moved_to(60.0, 60.0), press(), WindowEvent::CloseRequested] {
            r.event(ONE, event);
        }
        let told = |s: &Said| matches!(s, Said::Told(e) if !matches!(e, Event::Focus(_)));
        assert!(!r.log_of(ONE).iter().any(told));
        // It still draws.
        r.cx(ONE, |cx| cx.request_redraw_all());
        r.settle();
        assert_eq!(count(&r.log_of(ONE), &Said::Drew), 1);
        // Escape asks the dialog to close, and only asks.
        r.tell(dialog, escape());
        assert_eq!(r.log_of(dialog), [Said::Told(Event::CloseRequested)]);
        r.cx(dialog, move |cx| assert!(cx.close_window(dialog)));
        r.settle();
        assert!(system::enabled(owner));
        assert_eq!(count(&r.log_of(ONE), &Said::Closed(dialog)), 1);
        r.event(ONE, press());
        let pressed = |s: &Said| matches!(s, Said::Told(Event::Press { .. }));
        assert!(r.log_of(ONE).iter().any(pressed));
        // Escape in a window that is no dialog is a key.
        r.tell(ONE, escape());
        assert_eq!(r.log_of(ONE), [Said::Told(escape())]);
    });
}

#[test]
fn a_dialog_the_application_hides_frees_its_owner_and_blocks_it_again_when_shown() {
    plain(|r| {
        let dialog = r.open(titled("two").modal_to(ONE));
        let owner = r.hwnd(ONE);
        r.cx(dialog, |cx| cx.hide_window());
        assert!(system::enabled(owner));
        r.cx(dialog, |cx| cx.show_window());
        assert!(!system::enabled(owner));
        // Two dialogs: the owner is free after the second.
        let other = r.open(titled("three").modal_to(ONE));
        r.cx(ONE, move |cx| cx.close_window(dialog));
        assert!(!system::enabled(owner));
        r.cx(ONE, move |cx| cx.close_window(other));
        assert!(system::enabled(owner));
    });
}

#[test]
fn a_window_closes_after_the_windows_it_owns_and_each_is_told_once() {
    staying(|r| {
        let two = r.open(titled("two").owned_by(ONE));
        let three = r.open(titled("three").modal_to(two));
        let four = r.open(titled("four"));
        let hwnds = [r.hwnd(two), r.hwnd(three)];
        r.log();
        r.cx(four, move |cx| {
            assert!(cx.close_window(two));
            assert_eq!(cx.windows(), [ONE, four]);
            assert!(cx.with_window(three, |_| ()).is_none());
        });
        r.settle();
        let closed: Vec<_> = r
            .log()
            .into_iter()
            .filter(|(_, s)| matches!(s, Said::Closed(_) | Said::NoneLeft))
            .collect();
        assert_eq!(
            closed,
            [(ONE, Said::Closed(three)), (ONE, Said::Closed(two))]
        );
        assert!(!hwnds.iter().any(|h| system::exists(*h)));
        assert_eq!(r.cx(ONE, |cx| cx.windows()), [ONE, four]);
    });
}

#[test]
fn nothing_is_drawn_in_an_owned_window_while_its_owner_is_minimized() {
    plain(|r| {
        let two = r.open(titled("two").owned_by(ONE));
        let three = r.open(titled("three").owned_by(two));
        let free = r.open(titled("four"));
        let owner = r.hwnd(ONE);
        system::minimize(owner);
        r.settle();
        r.log();
        for key in [two, three, free] {
            r.cx(key, |cx| {
                cx.request_redraw_all();
                cx.animating(Rect::new(0.0, 0.0, 5.0, 5.0));
            });
        }
        r.settle();
        let log = r.log();
        let drew = |key| log.iter().filter(|e| **e == (key, Said::Drew)).count();
        assert_eq!((drew(two), drew(three), drew(free)), (0, 0, 1));
        // Windows paints no hidden window. That the host does not even ask, and does not wake
        // for their motion, is its own doing.
        for key in [two, three] {
            assert!(!r.pane(key).requested && r.pane(key).st.vis.hidden());
        }
        system::restore(owner);
        r.settle();
        let log = r.log();
        for key in [two, three] {
            assert!(log.contains(&(key, Said::Drew)), "{key:?} {log:?}");
        }
    });
}

#[test]
fn an_owned_window_goes_and_comes_with_an_owner_the_application_hides() {
    plain(|r| {
        let two = r.open(titled("two").owned_by(ONE));
        let h = r.hwnd(two);
        r.cx(ONE, |cx| cx.hide_window());
        assert!(!system::visible(h));
        // One opened meanwhile waits, and one the application hides stays hidden.
        let three = r.open(titled("three").owned_by(ONE));
        let late = r.hwnd(three);
        assert!(!system::visible(late));
        r.cx(two, |cx| cx.hide_window());
        r.cx(ONE, |cx| cx.show_window());
        assert!(!system::visible(h) && system::visible(late));
        r.cx(two, |cx| cx.show_window());
        assert!(system::visible(h));
        // A window without a taskbar button minimizes the one that has it.
        r.cx(two, |cx| cx.minimize());
        r.settle();
        assert!(r.pane(ONE).st.vis.minimized());
        // Asked to come forward, it brings its owner back with it.
        r.cx(ONE, move |cx| assert!(cx.bring_forward(two)));
        r.settle();
        assert!(!r.pane(ONE).st.vis.minimized() && !r.pane(two).st.vis.gone());
        r.cx(ONE, |cx| assert!(!cx.bring_forward(WindowKey(99))));
    });
}

// ---- closing and what comes too late ---------------------------------------------------------

#[test]
fn an_application_that_stays_without_a_window_hears_messages_and_opens_one_again() {
    staying(|r| {
        r.log();
        let proxy = r.driver.host.proxy.clone();
        r.cx(ONE, |cx| cx.close_window(ONE));
        r.settle();
        assert_eq!(
            r.log(),
            [
                (WindowKey::NONE, Said::Closed(ONE)),
                (WindowKey::NONE, Said::NoneLeft),
            ]
        );
        assert!(!r.ended);
        // At rest, with nothing to be seen.
        assert_eq!(r.on(|_, el| el.control_flow()), ControlFlow::Wait);
        assert!(!system::titles().contains(&"one".to_string()));
        // One for a window that has closed goes nowhere; one for the application arrives.
        let sent = proxy.send_to(ONE, Job(Box::new(|app, cx| app.got(cx, 1))));
        assert!(sent);
        assert!(proxy.send(Job(Box::new(|app, cx| {
            app.got(cx, 2);
            assert_eq!(cx.windows(), Vec::new());
            // What is asked of no window does nothing: the one that stands in stays unseen.
            cx.show_window();
            cx.toggle_maximize();
            cx.minimize();
            cx.restore();
            assert!(!cx.restore_place("v1 10 10 200 200 0"));
            assert_eq!(cx.window().is_visible(), Some(false));
            cx.request_redraw_all();
            assert!(!cx.close_window(cx.window_key()));
            cx.open_window(titled("again")).unwrap();
        }))));
        r.settle();
        let two = WindowKey(2);
        let log = r.log();
        assert_eq!(log[0], (WindowKey::NONE, Said::Got(2)));
        assert!(log.contains(&(two, Said::Presented(true))), "{log:?}");
        assert!(log[1..].iter().all(|(k, _)| *k == two), "{log:?}");
        // From now on it stands for the application, and has messages of its own.
        proxy.send(Job(Box::new(|app, cx| app.got(cx, 3))));
        proxy.send_to(two, Job(Box::new(|app, cx| app.got(cx, 4))));
        proxy.send_to(ONE, Job(Box::new(|app, cx| app.got(cx, 5))));
        r.settle();
        assert_eq!(r.log(), [(two, Said::Got(3)), (two, Said::Got(4))]);
        // And the last one is told again.
        r.cx(two, move |cx| cx.close_window(two));
        assert_eq!(
            r.log(),
            [
                (WindowKey::NONE, Said::Closed(two)),
                (WindowKey::NONE, Said::NoneLeft),
            ]
        );
    });
}

impl Probe {
    fn got(&mut self, cx: &mut Cx<'_, Job>, n: u32) {
        self.log.push((cx.window_key(), Said::Got(n)));
    }
}

#[test]
fn a_window_closed_in_its_own_timer_gets_no_later_one_and_the_others_do() {
    let probe = || Probe {
        on_timer: Some(Box::new(|cx, name| {
            if name == "a" {
                cx.close_window(cx.window_key());
            }
        })),
        ..Probe::default()
    };
    real(titled("one"), probe, |r| {
        let two = r.open(titled("two"));
        r.log();
        r.cx(two, move |cx| {
            let now = Instant::now();
            for name in ["a", "b"] {
                cx.timer_at(name, now);
            }
            cx.with_window(ONE, |cx| cx.timer_at("c", now + Duration::from_millis(20)));
        });
        let c = (ONE, Said::Timer("c".into()));
        r.until("the other window's timer", |h| h.app.log.contains(&c));
        let timers: Vec<_> = r
            .log()
            .into_iter()
            .filter(|(_, s)| matches!(s, Said::Timer(_)))
            .collect();
        assert_eq!(timers, [(two, Said::Timer("a".into())), c]);
    });
}

#[test]
fn a_window_the_system_destroys_counts_as_closed() {
    plain(|r| {
        let two = r.open(titled("two"));
        let three = r.open(titled("three").modal_to(ONE));
        r.log();
        for key in [two, three] {
            let h = r.hwnd(key);
            system::destroy(h);
            r.settle();
            assert_eq!(count(&r.log_of(ONE), &Said::Closed(key)), 1);
        }
        assert_eq!(r.cx(ONE, |cx| cx.windows()), [ONE]);
        let one = r.hwnd(ONE);
        assert!(system::enabled(one));
        r.open(titled("four"));
    });
}

#[test]
fn a_hand_over_window_outlives_every_other() {
    staying(|r| {
        let h = r.cx(ONE, |cx| {
            super::super::run::hwnd(cx.app_window().unwrap()).unwrap()
        });
        r.log();
        r.cx(ONE, |cx| cx.close_window(ONE));
        r.settle();
        assert!(system::exists(h) && !system::visible(h));
        assert_eq!(r.log().len(), 2);
        let two = r.on(|host, el| {
            let mut key = None;
            host.with_app(el, |t| {
                t.call(Instant::now(), |_, cx| {
                    let again = super::super::run::hwnd(cx.app_window().unwrap());
                    key = Some((cx.open_window(titled("two")).unwrap(), again));
                });
            });
            key.unwrap()
        });
        assert_eq!(two, (WindowKey(2), Some(h)));
    });
}

#[test]
fn windows_that_open_windows_and_close_each_other_come_to_rest() {
    staying(|r| {
        // Thirty of them, each opened from the one before, every third a dialog of it.
        let mut last = ONE;
        for n in 0..30 {
            let config = match n % 3 {
                0 => titled("modal").modal_to(last),
                1 => titled("owned").owned_by(last),
                _ => titled("free"),
            };
            last = r.cx(last, move |cx| cx.open_window(config)).unwrap();
        }
        r.settle();
        assert_eq!(r.host().desk.book.len(), 31);
        assert_eq!(r.host().fonts.made(), 1);
        r.log();
        r.cx(last, |cx| {
            for key in cx.windows() {
                cx.close_window(key);
            }
        });
        r.settle();
        let log = r.log();
        let closed = |k: u64| {
            log.iter()
                .filter(|(_, s)| *s == Said::Closed(WindowKey(k)))
                .count()
        };
        assert!((1..=31).all(|k| closed(k) == 1), "{log:?}");
        assert_eq!(log.last().map(|(_, s)| s), Some(&Said::NoneLeft));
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

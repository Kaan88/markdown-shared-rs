//! Self-closing AppKit smoke test. Run with `cargo run -p mdshared-ui --features host
//! --example webview_child_appkit` in a macOS desktop session.

#[cfg(target_os = "macos")]
#[path = "webview_child_appkit/platform.rs"]
mod platform;

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    smoke::run()
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("webview_child_appkit requires a macOS desktop session");
}

#[cfg(target_os = "macos")]
mod smoke {
    use std::cell::Cell;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::process::ExitCode;
    use std::rc::Rc;
    use std::time::Duration;

    use mdshared_ui::child_window::{CaptureSource, Error, Id, Visibility};
    use mdshared_ui::gfx::{Painter, Rect, rgb};
    use mdshared_ui::host::{self, App, Button, Config, Cx, Event, Presented};
    use mdshared_ui::keys::KeyName;
    use mdshared_ui::theme::LIGHT;
    use objc2::rc::Retained;
    use objc2_quartz_core::CALayer;
    use winit::event::{ElementState, Ime, WindowEvent};
    use winit::keyboard::{Key, NamedKey};
    use wry::{WebView, WebViewBuilder, WebViewExtMacOS};

    use super::platform;

    const PAGE: &str = r#"<!doctype html>
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>
  html { background: #38a482 }
  body { font: 16px system-ui; margin: 12px; overflow: hidden }
  #columns { display: grid; grid-template-columns: 1fr 1fr; gap: 8px }
  @media (max-width: 300px) { #columns { grid-template-columns: 1fr } }
</style>
<h2>Mail preview</h2>
<div id="columns"><span id="first">From</span><span id="second">Subject</span></div>
<p><input id="entry" aria-label="Reply" placeholder="Reply"></p>
<script>
  const send = message => window.ipc.postMessage(message);
  const entry = document.getElementById('entry');
  const layout = () => {
    const wrapped = document.getElementById('second').offsetTop >
                    document.getElementById('first').offsetTop;
    send('layout ' + innerWidth + ' ' + Number(wrapped));
  };
  const reportFocus = () => {
    if (document.hasFocus() && document.activeElement === entry) send('focused');
  };
  window.focusReply = () => { entry.focus(); requestAnimationFrame(reportFocus); };
  window.addEventListener('focus', () => requestAnimationFrame(reportFocus));
  window.addEventListener('load', () => {
    requestAnimationFrame(() => requestAnimationFrame(() => send('ready')));
    new ResizeObserver(layout).observe(document.documentElement);
    layout();
  });
</script>"#;

    type Message = (usize, String);
    type Edges = (i32, i32, i32, i32);

    // The fractional origins and right edges yield odd backing coordinates at scale 2.
    const WIDE: [Rect; 2] = [
        Rect::new(18.26, 75.26, 382.5, 236.5),
        Rect::new(418.26, 75.26, 240.5, 236.5),
    ];
    const NARROW: [Rect; 2] = [
        Rect::new(18.26, 75.26, 198.5, 236.5),
        Rect::new(238.26, 75.26, 240.5, 236.5),
    ];

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Phase {
        Open,
        Composition,
        Narrow,
        FocusForPress,
        MenuTimer,
        MenuFrame,
        Hover,
        ChildInput,
        Press,
        PressMenu,
        PressCancelled,
        ParentKey,
        FocusForHide,
        Hide,
        FocusForPark,
        Park,
        Restore,
    }

    impl Phase {
        fn visibility(self, slot: usize) -> Visibility {
            match (self, slot) {
                (Self::Hide | Self::FocusForPark | Self::Park, 0) => Visibility::Hidden,
                (Self::Park, 1) => Visibility::Parked,
                _ => Visibility::Shown,
            }
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Outcome {
        Running,
        Passed,
        Failed,
    }

    struct Smoke {
        views: Vec<(Id, WebView)>,
        paint: Option<Retained<CALayer>>,
        pixels: [Option<[u8; 3]>; 2],
        capture_attempts: usize,
        phase: Phase,
        ready: [bool; 2],
        layout: [Option<(f64, bool)>; 2],
        focused: Option<Id>,
        page_focused: [bool; 2],
        forwarded_key: bool,
        pressed: bool,
        parked_reply: bool,
        edges: [Edges; 2],
        frame: u64,
        presented: bool,
        outcome: Rc<Cell<Outcome>>,
    }

    impl Smoke {
        /// A callback can run inside AppKit, across a boundary Rust cannot unwind through.
        fn checked(
            &mut self,
            cx: &mut Cx<'_, Message>,
            callback: impl FnOnce(&mut Self, &mut Cx<'_, Message>),
        ) {
            if self.outcome.get() == Outcome::Running
                && catch_unwind(AssertUnwindSafe(|| callback(self, cx))).is_err()
            {
                // The panic hook has already printed the failure at its source.
                self.outcome.set(Outcome::Failed);
                cx.exit();
            }
        }

        fn redraw(&mut self, cx: &mut Cx<'_, Message>, phase: Phase) {
            self.phase = phase;
            self.presented = false;
            self.frame = cx.next_frame();
            cx.request_redraw_all();
        }

        fn give_page_focus(&mut self, phase: Phase, i: usize) {
            self.phase = phase;
            self.page_focused[i] = false;
            let (_, web) = &self.views[i];
            web.focus().expect("make the web view first responder");
            web.evaluate_script("focusReply()")
                .expect("focus the reply field");
        }

        fn page_has_focus(&self, i: usize) -> bool {
            self.focused == Some(self.views[i].0) && self.page_focused[i]
        }

        fn parent_has_focus(&self, cx: &Cx<'_, Message>) -> bool {
            self.focused.is_none()
                && cx.focused()
                && platform::parent_is_first_responder(&self.views[0].1.webview())
        }

        fn reflowed(&self, cx: &Cx<'_, Message>, page: usize, wrapped: bool) -> bool {
            let (left, _, right, _) = self.edges[page];
            let points = f64::from(right - left) / cx.window().scale_factor();
            self.layout[page]
                .is_some_and(|(width, stack)| (width - points).abs() <= 1.0 && stack == wrapped)
        }

        fn advance(&mut self, cx: &mut Cx<'_, Message>) {
            match self.phase {
                Phase::Open
                    if self.presented
                        && self.ready == [true; 2]
                        && self.reflowed(cx, 0, false)
                        && self.reflowed(cx, 1, true) =>
                {
                    println!("Both pages ready in their backing-pixel slots");
                    self.phase = Phase::Composition;
                    cx.timer_at("composition", cx.now() + Duration::from_millis(75));
                }
                Phase::Narrow
                    if self.presented && self.reflowed(cx, 0, true) && cx.window().has_focus() =>
                {
                    println!("The narrower slot reflowed to one column");
                    self.give_page_focus(Phase::FocusForPress, 0);
                }
                Phase::FocusForPress if self.page_has_focus(0) => {
                    assert!(cx.focused());
                    self.redraw(cx, Phase::MenuTimer);
                    cx.timer_at("menu", cx.now());
                    let anchor = Rect::new(40.0, 100.0, 0.0, 0.0);
                    let leaf = mdshared_ui::menu::Item::new(42, "Reply").into();
                    let nodes = [mdshared_ui::submenu::Node::submenu(
                        mdshared_ui::menu::Item::new(1, "Message"),
                        vec![leaf],
                    )];
                    for (input, expected) in [
                        (platform::MenuInput::Dismiss, None),
                        (platform::MenuInput::ChooseSubmenu, Some(42)),
                    ] {
                        let result = platform::track_menu(input, || {
                            cx.show_native_context_menu(anchor, &nodes)
                        });
                        assert_eq!(result.unwrap(), expected);
                    }
                    if objc2_core_graphics::CGPreflightPostEventAccess() {
                        let item = mdshared_ui::menu::Item::new(7, "Reply to message").into();
                        let result = platform::track_menu(platform::MenuInput::Click, || {
                            cx.show_native_context_menu(anchor, &[item])
                        });
                        assert_eq!(result.unwrap(), Some(7), "Quartz click selection");
                        println!("Quartz clicked the native Reply to message item");
                    }
                    assert!(platform::child_is_first_responder(
                        &self.views[0].1.webview()
                    ));
                }
                Phase::MenuFrame if self.presented && self.page_has_focus(0) => {
                    println!(
                        "Dismissed an NSMenu over WebKit and received the pending timer and frame"
                    );
                    self.phase = Phase::Hover;
                    platform::move_over_parent(&self.views[0].1.webview());
                }
                Phase::PressCancelled if self.parent_has_focus(cx) => {
                    println!(
                        "The press-opened menu released the widget and the parent has keyboard focus"
                    );
                    self.phase = Phase::ParentKey;
                    platform::forward_escape(&self.views[0].1.webview());
                }
                Phase::FocusForHide if self.page_has_focus(0) => self.redraw(cx, Phase::Hide),
                Phase::Hide if self.presented && self.parent_has_focus(cx) => {
                    println!("Hiding kept the old frame and returned focus");
                    self.give_page_focus(Phase::FocusForPark, 1);
                }
                Phase::FocusForPark if self.page_has_focus(1) => self.redraw(cx, Phase::Park),
                Phase::Park if self.presented && self.parent_has_focus(cx) && self.parked_reply => {
                    println!("Parking clipped the live page and returned focus");
                    self.redraw(cx, Phase::Restore);
                }
                Phase::Restore if self.presented => {
                    let (id, web) = &self.views[1];
                    let view = web.webview();
                    view.removeFromSuperview();
                    assert_eq!(
                        cx.capture_child(*id, CaptureSource::Parent),
                        Err(Error::UnknownChild)
                    );
                    assert!(!cx.unregister_child(*id));
                    assert_eq!(cx.register_appkit_child(&view), Err(Error::InvalidWindow));
                    let (first_id, first_web) = &self.views[0];
                    platform::check_tracking(&first_web.webview(), 1);
                    assert!(cx.unregister_child(*first_id));
                    platform::check_tracking(&first_web.webview(), 0);
                    println!("Both slots restored and the detached id became stale");
                    self.outcome.set(Outcome::Passed);
                    cx.exit();
                }
                _ => {}
            }
        }
    }

    impl Smoke {
        fn start(&mut self, cx: &mut Cx<'_, Message>) {
            let caps = cx.child_window_capabilities();
            assert!(caps.embedding && caps.parking);
            assert!(!caps.reveal && !caps.move_cover && !caps.synchronous_capture);
            self.paint = Some(platform::paint_layer(cx.window()));
            for i in 0..2 {
                let proxy = cx.proxy();
                let web = WebViewBuilder::new()
                    .with_visible(false)
                    .with_focused(false)
                    .with_html(PAGE)
                    .with_ipc_handler(move |request| {
                        proxy.send((i, request.into_body()));
                    })
                    .build_as_child(cx.window())
                    .expect("build a child WKWebView");
                let view = web.webview();
                let id = cx
                    .register_appkit_child(&view)
                    .expect("register the WKWebView");
                assert_eq!(
                    cx.register_appkit_child(&view),
                    Err(Error::AlreadyRegistered)
                );
                assert_eq!(
                    cx.capture_child(id, CaptureSource::Child),
                    Err(Error::Unsupported)
                );
                self.views.push((id, web));
            }
            platform::check_tracking(&self.views[0].1.webview(), 1);
            cx.wake_at(cx.now() + Duration::from_secs(30));
        }

        fn draw(&mut self, cx: &mut Cx<'_, Message>, p: &mut Painter, area: Rect) {
            p.fill(area, LIGHT.page);
            let slots = if matches!(self.phase, Phase::Open | Phase::Composition) {
                WIDE
            } else {
                NARROW
            };
            for (i, ((id, _), slot)) in self.views.iter().zip(slots).enumerate() {
                self.edges[i] = p.dev_rect(slot);
                p.fill(slot, rgb(platform::PAINT_COLOR));
                cx.place_child(*id, slot, self.phase.visibility(i))
                    .expect("place registered view");
            }
        }

        fn presented(&mut self, cx: &mut Cx<'_, Message>, report: &Presented) {
            assert_eq!(report.reveal_ok, None);
            assert!(report.error.is_none(), "{report:?}");
            if !report.ok || !report.on_screen || report.frame < self.frame || self.presented {
                return;
            }
            for (i, (_, web)) in self.views.iter().enumerate() {
                let (left, top, right, bottom) = self.edges[i];
                let visibility = self.phase.visibility(i);
                let expected = if visibility == Visibility::Parked {
                    // A parked child ends at the top-left of its clipping parent.
                    (left - right, top - bottom, 0, 0)
                } else {
                    (left, top, right, bottom)
                };
                let view = web.webview();
                platform::check_view(&view, expected, visibility == Visibility::Hidden);
                if self.phase == Phase::Open {
                    platform::report_initial_layers(
                        &view,
                        self.paint.as_deref().expect("softbuffer paint layer"),
                    );
                }
            }
            if self.phase == Phase::Park {
                self.views[1]
                    .1
                    .evaluate_script("ipc.postMessage('parked')")
                    .unwrap();
            }
            self.presented = true;
            self.advance(cx);
        }

        fn message(&mut self, cx: &mut Cx<'_, Message>, (i, message): Message) {
            match message.split_whitespace().collect::<Vec<_>>().as_slice() {
                ["ready"] => self.ready[i] = true,
                ["layout", width, wrapped] => {
                    self.layout[i] = Some((width.parse().unwrap(), *wrapped == "1"));
                }
                ["focused"] => self.page_focused[i] = true,
                ["parked"] if i == 1 => self.parked_reply = true,
                ["forwarded-input"] if i == 0 && self.phase == Phase::ChildInput => {
                    assert!(self.forwarded_key, "winit must receive the forwarded key");
                    assert!(platform::child_is_first_responder(
                        &self.views[0].1.webview()
                    ));
                    println!("The host suppressed forwarded key and composition events");
                    self.phase = Phase::Press;
                    platform::press_parent(&self.views[0].1.webview());
                }
                _ => panic!("unexpected message from page {i}: {message}"),
            }
            self.advance(cx);
        }

        fn check_composition(&mut self, cx: &mut Cx<'_, Message>) {
            for ((_, web), pixel) in self.views.iter().zip(&mut self.pixels) {
                if !pixel.is_some_and(platform::matches_page)
                    && let Some(sample) = platform::composed_pixel(&web.webview())
                {
                    *pixel = Some(sample);
                }
            }
            self.capture_attempts += 1;
            if self.capture_attempts < 12
                && self
                    .pixels
                    .iter()
                    .any(|pixel| !pixel.is_some_and(platform::matches_page))
            {
                // Page scripts can report readiness before the remote layer is composited.
                cx.timer_at("composition", cx.now() + Duration::from_millis(75));
                return;
            }
            let paint = self.paint.as_deref().expect("softbuffer paint layer");
            for ((_, web), pixel) in self.views.iter().zip(self.pixels) {
                platform::check_composition(&web.webview(), paint, pixel);
            }
            if !cx.window().has_focus() {
                cx.window().focus_window();
            }
            self.redraw(cx, Phase::Narrow);
        }

        fn event(&mut self, cx: &mut Cx<'_, Message>, event: Event) {
            match event {
                Event::ChildFocus(id) => self.focused = id,
                Event::PointerMove { x, y } if self.phase == Phase::Hover => {
                    let (left, top) = platform::PARENT_POINT;
                    if (x - left).abs() < 2.0 && (y - top).abs() < 2.0 {
                        let view = self.views[0].1.webview();
                        assert!(
                            self.page_has_focus(0) && platform::child_is_first_responder(&view)
                        );
                        println!("A pointer move over the parent arrived while WebKit had focus");
                        self.phase = Phase::ChildInput;
                        platform::forward_escape(&view);
                        platform::forward_composition(&view);
                    }
                }
                Event::Key(_)
                | Event::Text(_)
                | Event::Preedit(_)
                | Event::ImeEnabled
                | Event::ImeDisabled
                    if self.phase == Phase::ChildInput =>
                {
                    panic!("child input leaked into the host: {event:?}");
                }
                Event::Key(key)
                    if self.phase == Phase::ParentKey && key.name == Some(KeyName::Escape) =>
                {
                    self.give_page_focus(Phase::FocusForHide, 0);
                }
                Event::Press {
                    button: Button::Right,
                    ..
                } if self.phase == Phase::Press => {
                    self.phase = Phase::PressMenu;
                    self.pressed = true;
                    cx.timer_at("press cancelled", cx.now());
                    let anchor = Rect::new(40.0, 100.0, 0.0, 0.0);
                    let item = mdshared_ui::menu::Item::new(7, "Reply to message").into();
                    let result = platform::track_menu(platform::MenuInput::Dismiss, || {
                        cx.show_native_context_menu(anchor, &[item])
                    });
                    assert_eq!(result.unwrap(), None);
                }
                Event::PressLost {
                    button: Button::Right,
                } => {
                    assert_eq!(self.phase, Phase::PressMenu);
                    assert!(std::mem::take(&mut self.pressed));
                    self.phase = Phase::PressCancelled;
                }
                Event::Focus(false)
                    if !matches!(self.phase, Phase::Open | Phase::Composition | Phase::Narrow) =>
                {
                    panic!("the host lost window focus in {:?}", self.phase);
                }
                Event::Wake(_) => {
                    panic!(
                        "WKWebView smoke test timed out in {:?}. Ready {:?}, layout {:?}, child {:?}, page focus {:?}, right press {}, native parent focus {}",
                        self.phase,
                        self.ready,
                        self.layout,
                        self.focused,
                        self.page_focused,
                        self.pressed,
                        self.views.first().is_some_and(|(_, web)| {
                            platform::parent_is_first_responder(&web.webview())
                        }),
                    )
                }
                _ => {}
            }
            self.advance(cx);
        }

        fn raw(&mut self, cx: &mut Cx<'_, Message>, event: &WindowEvent) {
            if self.phase != Phase::ChildInput {
                return;
            }
            match event {
                WindowEvent::KeyboardInput { event, .. }
                    if event.state == ElementState::Pressed
                        && event.logical_key == Key::Named(NamedKey::Escape) =>
                {
                    self.forwarded_key = true;
                }
                WindowEvent::Ime(Ime::Commit(text)) if text == "composition probe" => {
                    // A proxy message lets this raw event go through the host reducer first.
                    assert!(cx.proxy().send((0, "forwarded-input".into())));
                }
                _ => {}
            }
        }
    }

    impl App for Smoke {
        type Message = Message;

        fn start(&mut self, cx: &mut Cx<'_, Message>) {
            self.checked(cx, Smoke::start);
        }

        fn draw(&mut self, cx: &mut Cx<'_, Message>, p: &mut Painter, area: Rect) {
            self.checked(cx, |app, cx| app.draw(cx, p, area));
        }

        fn presented(&mut self, cx: &mut Cx<'_, Message>, report: &Presented) {
            self.checked(cx, |app, cx| app.presented(cx, report));
        }

        fn message(&mut self, cx: &mut Cx<'_, Message>, message: Message) {
            self.checked(cx, |app, cx| app.message(cx, message));
        }

        fn event(&mut self, cx: &mut Cx<'_, Message>, event: Event) {
            self.checked(cx, |app, cx| app.event(cx, event));
        }

        fn timer_fired(&mut self, cx: &mut Cx<'_, Message>, name: &str) {
            if name == "press cancelled" {
                self.checked(cx, |app, _| {
                    assert!(!app.pressed, "PressLost must precede the next timer")
                });
            } else if name == "composition" && self.phase == Phase::Composition {
                self.checked(cx, Smoke::check_composition);
            } else if name == "menu" && self.phase == Phase::MenuTimer {
                self.phase = Phase::MenuFrame;
                self.checked(cx, Smoke::advance);
            }
        }

        fn raw(&mut self, cx: &mut Cx<'_, Message>, event: &WindowEvent) {
            self.checked(cx, |app, cx| app.raw(cx, event));
        }
    }

    pub(super) fn run() -> ExitCode {
        let outcome = Rc::new(Cell::new(Outcome::Running));
        if let Err(error) = host::run(
            Config::new("WKWebView child slots")
                .size(700.0, 380.0)
                .native_children(true),
            Smoke {
                views: Vec::new(),
                paint: None,
                pixels: [None; 2],
                capture_attempts: 0,
                phase: Phase::Open,
                ready: [false; 2],
                layout: [None; 2],
                focused: None,
                page_focused: [false; 2],
                forwarded_key: false,
                pressed: false,
                parked_reply: false,
                edges: [(0, 0, 0, 0); 2],
                frame: 1,
                presented: false,
                outcome: outcome.clone(),
            },
        ) {
            eprintln!("Could not run the window host: {error}");
            return ExitCode::FAILURE;
        }
        match outcome.get() {
            Outcome::Passed => ExitCode::SUCCESS,
            Outcome::Failed => ExitCode::FAILURE,
            Outcome::Running => {
                eprintln!("The test window closed before verification");
                ExitCode::FAILURE
            }
        }
    }
}

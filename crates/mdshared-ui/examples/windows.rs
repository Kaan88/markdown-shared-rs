//! Several windows in one host loop: a small download manager.
//!
//! `cargo run -p mdshared-ui --features host --example windows [-- --stay --script --seconds N
//! --measure N]`, with `host,a11y` for the accessibility trees (served on Windows).
//!
//! The main window has two buttons. **New download** opens a progress window: independent, with a
//! taskbar button of its own, of a fixed size, and without taking the keyboard
//! (`Config::activate(false)`), because a download can begin while the person types. It is
//! smaller than the usual least size and says none: a later window opens at the size asked for.
//! A worker thread sends its progress to that one window (`Proxy::send_to`); what it sends after
//! the window was closed is dropped by the host. **Options** opens a window owned by the main one
//! and modal to it (`Config::modal_to`): it is centred over it, stays above it, and until it is
//! closed the main window takes no input. Escape and its close button both arrive as
//! `CloseRequested`.
//!
//! The application keeps one [`View`] for each window, found by `Cx::window_key` at the head of
//! every call and dropped in `App::window_closed`. Closing the main window leaves the others open.
//! After the last one the example ends, or with `--stay` goes on as an application in the tray
//! does: a worker's message opens the main window again two seconds later.
//!
//! `--script` does all of this with nobody at the mouse and prints each step. `--seconds N` ends
//! it after N seconds. `--measure N` opens progress windows until N windows are open, prints for
//! each its size and the time from the request to its first frame on the screen, and then does
//! nothing, so that its memory and its idle work can be read from outside. With `--seconds` it
//! says at the end how many frames were drawn after the last window was there.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[cfg(feature = "a11y")]
use mdshared_ui::a11y::{self, accesskit};
use mdshared_ui::chrome::{self, WinButton};
use mdshared_ui::controls::button::{self, Kind, Look};
use mdshared_ui::gfx::{Face, Painter, Rect};
use mdshared_ui::host::{self, App, Button, Config, Cx, Event, OpenError, Presented, WindowKey};
use mdshared_ui::keys::KeyName;
use mdshared_ui::press::{self, Armed};
use mdshared_ui::slider;
use mdshared_ui::theme::{DARK, LIGHT, Palette};

enum Msg {
    /// How far the download of the window it is sent to has come, 0 to 1.
    Progress(f32),
    /// The tray icon was clicked, if this example had one.
    ComeBack,
    /// The time of `--seconds` is up.
    End,
}

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    NewDownload,
    Options,
    Close,
}

/// Every place a press can land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Title,
    Caption(WinButton),
    Action(Action),
}

/// What a window shows.
#[derive(Clone, Copy, Debug)]
enum Content {
    Main,
    Progress { number: u32, done: f32 },
    Options,
}

/// The application's state of one window: what it shows, and its own hover, press and focus.
struct View {
    content: Content,
    hover: Option<Target>,
    pressed: Armed<Target>,
    /// Which of its buttons has the keyboard.
    focus: Option<usize>,
}

impl View {
    fn new(content: Content) -> View {
        View {
            content,
            hover: None,
            pressed: Armed::new(),
            focus: None,
        }
    }

    /// Its buttons, in the order of Tab.
    fn buttons(&self) -> &'static [(Action, &'static str, Rect)] {
        const Y: f32 = chrome::TITLE_H + 24.0;
        const LOW: Rect = Rect {
            x: 24.0,
            y: chrome::TITLE_H + 92.0,
            w: 120.0,
            h: 32.0,
        };
        const NEW: Rect = Rect {
            x: 24.0,
            y: Y,
            w: 150.0,
            h: 32.0,
        };
        const OPTIONS: Rect = Rect { x: 186.0, ..NEW };
        match self.content {
            Content::Main => &[
                (Action::NewDownload, "New download", NEW),
                (Action::Options, "Options", OPTIONS),
            ],
            Content::Progress { .. } => &[(Action::Close, "Cancel", LOW)],
            Content::Options => &[(Action::Close, "Close", LOW)],
        }
    }

    /// Its caption buttons: a window of a fixed size cannot be maximized, and an owned one has
    /// no taskbar button to be minimized to.
    fn captions(&self) -> &'static [WinButton] {
        if chrome::NATIVE_FRAME {
            return &[];
        }
        match self.content {
            Content::Main => &[WinButton::Close, WinButton::Max, WinButton::Min],
            Content::Progress { .. } => &[WinButton::Close, WinButton::Min],
            Content::Options => &[WinButton::Close],
        }
    }

    fn caption_rect(&self, w: f32, b: WinButton) -> Rect {
        let n = self.captions().iter().position(|x| *x == b).unwrap_or(0);
        chrome::win_button_rect(w, n)
    }

    fn target(&self, w: f32, x: f32, y: f32) -> Option<Target> {
        for b in self.captions() {
            if self.caption_rect(w, *b).contains(x, y) {
                return Some(Target::Caption(*b));
            }
        }
        for (a, _, r) in self.buttons() {
            if r.contains(x, y) {
                return Some(Target::Action(*a));
            }
        }
        (y < chrome::TITLE_H).then_some(Target::Title)
    }
}

struct Downloads {
    pal: Palette,
    views: BTreeMap<WindowKey, View>,
    /// The main window, while it is open.
    main: Option<WindowKey>,
    begun: u32,
    stay: bool,
    script: bool,
    seconds: Option<u64>,
    measure: usize,
    /// When each window that has not been seen yet was asked for (`--measure`).
    asked: BTreeMap<WindowKey, Instant>,
    frames: u64,
    /// How many of them had been drawn when all windows of `--measure` had been seen.
    frames_when_ready: Option<u64>,
}

fn main_config() -> Config {
    Config::new("Downloads")
        .size(520.0, 300.0)
        .min_size(360.0, 180.0)
        .app_id("mdshared-windows")
        .background_from_env()
}

impl Downloads {
    /// Opens a progress window and starts its worker.
    fn new_download(&mut self, cx: &mut Cx<'_, Msg>) -> Result<WindowKey, OpenError> {
        self.begun += 1;
        let number = self.begun;
        let asked = Instant::now();
        let config = Config::new(&format!("Download {number}"))
            .size(400.0, 180.0)
            .resizable(false)
            .activate(false);
        let key = cx.open_window(config)?;
        self.asked.insert(key, asked);
        let content = Content::Progress { number, done: 0.0 };
        self.views.insert(key, View::new(content));
        if self.measure == 0 {
            let proxy = cx.proxy();
            std::thread::spawn(move || {
                for n in 1..=100 {
                    std::thread::sleep(Duration::from_millis(60));
                    // False only when the application has ended. For a window that was closed
                    // the host drops it; a real worker is told to stop in `window_closed`.
                    if !proxy.send_to(key, Msg::Progress(n as f32 / 100.0)) {
                        break;
                    }
                }
            });
        }
        Ok(key)
    }

    fn options(&mut self, cx: &mut Cx<'_, Msg>) -> Result<WindowKey, OpenError> {
        let config = Config::new("Options")
            .size(360.0, 180.0)
            .resizable(false)
            .modal_to(cx.window_key());
        let key = cx.open_window(config)?;
        self.views.insert(key, View::new(Content::Options));
        Ok(key)
    }

    fn act(&mut self, cx: &mut Cx<'_, Msg>, action: Action) {
        let opened = match action {
            Action::NewDownload => self.new_download(cx),
            Action::Options => self.options(cx),
            Action::Close => {
                cx.close_window(cx.window_key());
                return;
            }
        };
        // Nothing is left of a window that did not open; the others go on.
        if let Err(e) = opened {
            eprintln!("windows: {e}");
        }
    }

    /// The view of the window this call is about.
    fn view(&mut self, cx: &Cx<'_, Msg>) -> Option<&mut View> {
        self.views.get_mut(&cx.window_key())
    }
}

/// The steps of `--script`, one every 400 ms.
const SCRIPT: [&str; 8] = [
    "download", "download", "options", "escape", "minimize", "restore", "main", "rest",
];

impl App for Downloads {
    type Message = Msg;

    fn start(&mut self, cx: &mut Cx<'_, Msg>) {
        self.views.insert(cx.window_key(), View::new(Content::Main));
        self.main = Some(cx.window_key());
        let now = cx.now();
        if let Some(s) = self.seconds {
            // Not a timer of this window, which would go with it: a message to the application.
            let proxy = cx.proxy();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(s));
                proxy.send(Msg::End);
            });
        }
        if self.script {
            for (n, step) in SCRIPT.iter().enumerate() {
                let at = now + Duration::from_millis(400 * (n as u64 + 1));
                cx.timer_at(&format!("{n} {step}"), at);
            }
        }
        match self.measure {
            0 => {}
            1 => cx.timer_at("ready", now + Duration::from_millis(500)),
            _ => cx.timer_at("open", now + Duration::from_millis(300)),
        }
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, Msg>, name: &str) {
        if name == "ready" {
            self.frames_when_ready = Some(self.frames);
            println!("ready");
            return;
        }
        if name == "open" {
            if let Err(e) = self.new_download(cx) {
                eprintln!("windows: {e}");
            }
            if self.views.len() < self.measure {
                cx.timer_at("open", cx.now() + Duration::from_millis(200));
            } else {
                // Once the last one has been drawn and shown.
                cx.timer_at("ready", cx.now() + Duration::from_millis(500));
            }
            return;
        }
        let step = name.split(' ').next_back().unwrap_or_default();
        let result = match step {
            "download" => self.new_download(cx).map(|_| ()),
            "options" => self.options(cx).map(|_| ()),
            "escape" => {
                // As the host tells Escape in a modal window: the application closes it.
                let dialog = cx.windows().last().copied();
                if let Some(key) = dialog {
                    cx.with_window(key, |cx| self.event(cx, Event::CloseRequested));
                }
                Ok(())
            }
            "minimize" => {
                cx.minimize();
                Ok(())
            }
            "restore" => {
                cx.restore();
                Ok(())
            }
            _ => {
                for key in cx.windows() {
                    if step == "rest" || Some(key) == self.main {
                        cx.close_window(key);
                    }
                }
                Ok(())
            }
        };
        let open = cx.windows();
        println!(
            "{step}: {result:?}, open {open:?}, blocked {}",
            cx.blocked()
        );
        if step == "main"
            && let Some(key) = open.first()
        {
            // The first window's timers went with it: the last step is another window's.
            let at = cx.now() + Duration::from_millis(400);
            cx.with_window(*key, |cx| cx.timer_at("rest", at));
        }
    }

    fn message(&mut self, cx: &mut Cx<'_, Msg>, message: Msg) {
        match message {
            Msg::Progress(to) => {
                let Some(Content::Progress { done, .. }) = self.view(cx).map(|v| &mut v.content)
                else {
                    return;
                };
                *done = to;
                cx.request_redraw_all();
                cx.accessibility_changed();
            }
            Msg::End => {
                println!("end after {} frames", self.frames);
                if let Some(then) = self.frames_when_ready {
                    println!("{} of them while idle", self.frames - then);
                }
                cx.exit();
            }
            // No window is open, so this comes with `WindowKey::NONE`; opening one works. No
            // `Event::Theme` came meanwhile either: the mode is read again.
            Msg::ComeBack => {
                let dark = mdshared_ui::platform::system_is_dark();
                self.pal = if dark { DARK } else { LIGHT };
                match cx.open_window(main_config().dark(dark)) {
                    Ok(key) => {
                        println!("back as {key:?}");
                        self.views.insert(key, View::new(Content::Main));
                        self.main = Some(key);
                    }
                    Err(e) => eprintln!("windows: {e}"),
                }
            }
        }
    }

    fn window_closed(&mut self, _cx: &mut Cx<'_, Msg>, key: WindowKey) {
        println!("closed {key:?}");
        self.views.remove(&key);
        self.asked.remove(&key);
        if self.main == Some(key) {
            self.main = None;
        }
    }

    fn last_window_closed(&mut self, cx: &mut Cx<'_, Msg>) {
        println!("no window is open");
        if !self.stay {
            cx.exit();
            return;
        }
        let proxy = cx.proxy();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            proxy.send(Msg::ComeBack);
        });
    }

    fn event(&mut self, cx: &mut Cx<'_, Msg>, event: Event) {
        let w = cx.size().0;
        let Some(view) = self.view(cx) else {
            return;
        };
        if press::is_lost(&event) && press::let_go_all(&mut [&mut view.pressed]) {
            cx.request_redraw_all();
        }
        let mut act = None;
        match event {
            Event::PointerMove { x, y } => {
                let t = view.target(w, x, y);
                if t != view.hover {
                    view.hover = t;
                    cx.request_redraw_all();
                }
            }
            Event::PointerLeave => {
                view.hover = None;
                cx.request_redraw_all();
            }
            Event::Press {
                x,
                y,
                button: Button::Left,
                clicks,
            } => match view.target(w, x, y) {
                Some(Target::Title) if clicks == 2 => cx.title_double_click(),
                Some(Target::Title) => cx.drag_window(),
                Some(t) => {
                    view.pressed.press(t);
                    cx.request_redraw_all();
                }
                None => {}
            },
            Event::Release {
                x,
                y,
                button: Button::Left,
            } => {
                let over = view.target(w, x, y);
                match view.pressed.release(over.as_ref()) {
                    Some(Target::Caption(WinButton::Close)) => act = Some(Action::Close),
                    Some(Target::Caption(WinButton::Max)) => cx.toggle_maximize(),
                    Some(Target::Caption(WinButton::Min)) => cx.minimize(),
                    Some(Target::Action(a)) => act = Some(a),
                    Some(Target::Title) | None => {}
                }
                cx.request_redraw_all();
            }
            Event::Key(k) if k.name == Some(KeyName::Tab) && !k.mods.ctrl && !k.mods.alt => {
                let n = view.buttons().len();
                let step = if k.mods.shift { n - 1 } else { 1 };
                view.focus = Some(view.focus.map_or(0, |f| (f + step) % n));
                cx.request_redraw_all();
                cx.accessibility_changed();
            }
            Event::Key(k)
                if !k.repeat && k.name.as_ref().is_some_and(|n| button::key(n, k.mods)) =>
            {
                act = view.focus.map(|f| view.buttons()[f].0);
            }
            // The close button of the taskbar, Alt+F4, and Escape in the modal window.
            Event::CloseRequested => act = Some(Action::Close),
            Event::Focus(_) => cx.request_redraw_all(),
            Event::Theme { dark } => {
                // Told to every window: each has a title bar of its own.
                self.pal = if dark { DARK } else { LIGHT };
                cx.set_dark(dark);
                cx.request_redraw_all();
            }
            #[cfg(feature = "a11y")]
            Event::Action(req) => {
                if let a11y::Request::Click(n) = a11y::request(req) {
                    let hit = view.buttons().iter().find(|b| a11y::id(b.1) == n);
                    act = hit.map(|b| b.0);
                }
            }
            _ => {}
        }
        if let Some(a) = act {
            self.act(cx, a);
        }
    }

    fn presented(&mut self, cx: &mut Cx<'_, Msg>, report: &Presented) {
        if report.on_screen
            && let Some(at) = self.asked.remove(&cx.window_key())
            && self.measure > 0
        {
            let ms = at.elapsed().as_secs_f64() * 1000.0;
            let (w, h) = cx.size();
            let key = cx.window_key();
            println!("first frame of {key:?}, {w} by {h}, after {ms:.1} ms");
        }
    }

    fn draw(&mut self, cx: &mut Cx<'_, Msg>, p: &mut Painter, damage: Rect) {
        self.frames += 1;
        let pal = self.pal;
        let (w, _) = cx.size();
        p.fill(damage, pal.page);
        p.fill(Rect::new(0.0, 0.0, w, chrome::TITLE_H), pal.title);
        let Some(view) = self.views.get(&cx.window_key()) else {
            return;
        };
        let ink = if cx.focused() { pal.text } else { pal.muted };
        let x = if chrome::NATIVE_FRAME {
            chrome::TABS_LEFT
        } else {
            16.0
        };
        let title = cx.title();
        p.text(
            Face::Semibold,
            13.0,
            x,
            chrome::TITLE_H / 2.0,
            title,
            ink,
            w - 180.0,
        );
        for b in view.captions() {
            let t = Target::Caption(*b);
            let (over, down) = (view.hover == Some(t), view.pressed.is(&t));
            let r = view.caption_rect(w, *b);
            chrome::draw_win_button(p, &pal, *b, r, cx.maximized(), over, down);
        }
        let y = chrome::TITLE_H + 30.0;
        match view.content {
            Content::Main => {}
            Content::Progress { number, done } => {
                let text = format!("file-{number}.zip, {:.0} %", done * 100.0);
                p.text(Face::Ui, 13.0, 24.0, y, &text, pal.text, w - 48.0);
                slider::draw_progress(p, &pal, Rect::new(24.0, y + 20.0, w - 48.0, 6.0), done);
            }
            Content::Options => {
                let text = "The main window waits until this one is closed.";
                p.text(Face::Ui, 13.0, 24.0, y, text, pal.text, w - 48.0);
            }
        }
        for (n, (a, label, r)) in view.buttons().iter().enumerate() {
            let t = Target::Action(*a);
            let over = view.hover == Some(t);
            let look = Look {
                hovered: over,
                pressed: over && view.pressed.is(&t),
                focused: view.focus == Some(n) && cx.focused(),
                ..Look::default()
            };
            button::draw(p, &pal, *r, label, Kind::Secondary, look);
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&mut self, cx: &mut Cx<'_, Msg>, tree: &mut a11y::Tree) -> accesskit::NodeId {
        let root = tree.root();
        let Some(view) = self.views.get(&cx.window_key()) else {
            tree.add(root, a11y::window(cx.title(), cx.scale(), Vec::new()));
            return root;
        };
        let mut nodes = Vec::new();
        if let Content::Progress { done, .. } = view.content {
            let r = Rect::new(24.0, chrome::TITLE_H + 50.0, cx.size().0 - 48.0, 6.0);
            let id = a11y::id("Progress");
            tree.add(id, a11y::progress("Progress", "Progress", r, Some(done)));
            nodes.push(id);
        }
        for (_, label, r) in view.buttons() {
            let id = a11y::id(label);
            tree.add(id, a11y::button(label, label, *r, false));
            nodes.push(id);
        }
        tree.add(root, a11y::window(cx.title(), cx.scale(), nodes));
        view.focus.map_or(root, |f| a11y::id(view.buttons()[f].1))
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| args.iter().any(|a| a == name);
    let number = |name: &str| {
        let at = args.iter().position(|a| a == name)?;
        args.get(at + 1)?.parse::<u64>().ok()
    };
    let dark = mdshared_ui::platform::system_is_dark();
    let app = Downloads {
        pal: if dark { DARK } else { LIGHT },
        views: BTreeMap::new(),
        main: None,
        begun: 0,
        stay: has("--stay"),
        script: has("--script"),
        seconds: number("--seconds"),
        measure: number("--measure").unwrap_or(0) as usize,
        asked: BTreeMap::new(),
        frames: 0,
        frames_when_ready: None,
    };
    if let Err(e) = host::run(main_config().dark(dark), app) {
        eprintln!("windows: {e}");
        std::process::exit(1);
    }
}

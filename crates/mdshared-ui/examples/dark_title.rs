//! The dark title-bar mode kept through a settings change (roadmap W14):
//! `cargo run -p mdshared-ui --features host --example dark_title [-- --seconds N --dark
//! --light --no-pin]`.
//!
//! On Windows winit puts the system's app mode back on a window at every `WM_SETTINGCHANGE`,
//! so a window pinned dark on a light system (or light on a dark one) lost its title-bar mode
//! at the first settings change. The host keeps the mode an application chose with
//! `Config::dark` or `Cx::set_dark`.
//!
//! The example pins the mode the system does not have (`--dark` or `--light` choose), and with
//! nobody at the machine checks itself: 400 ms in it sends its own window, and only it, the
//! message the system broadcasts after a settings change, and prints the mode DWM has for the
//! window before and after; 400 ms later it changes the mode with `Cx::set_dark`, sends the
//! message again and prints again. The last line is `kept: yes`, `kept: NO` (and the process
//! ends with status 1), or `kept: cannot tell` where the mode cannot be read. `--no-pin` leaves
//! `Config::dark` out and never calls `set_dark`: such a window is not kept, and on a dark
//! system the run shows the mode changing under it (on a light system nothing changes, since
//! the window opens light). No setting of the system is changed and no other window is told.
//! `--seconds N` closes it after N seconds; with `MDSHARED_BACKGROUND=1` it stays in the
//! background. Off Windows there is no such mode: the window opens and says so.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use mdshared_ui::gfx::{Face, Painter, Rect};
use mdshared_ui::host::{self, App, Config, Cx, Event};
use mdshared_ui::platform;
use mdshared_ui::theme::{DARK, LIGHT};

#[cfg(windows)]
#[path = "dark_title/platform.rs"]
mod platform_edge;

#[cfg(not(windows))]
mod platform_edge {
    use winit::window::Window;

    pub(super) fn dark(_window: &Window) -> Option<bool> {
        None
    }

    pub(super) fn settings_change(_window: &Window) -> bool {
        false
    }
}

struct Demo {
    /// The mode pinned now; `None` with `--no-pin`.
    pinned: Option<bool>,
    /// What each check found: the mode wanted and the mode DWM had after the message.
    checks: Vec<(bool, Option<bool>)>,
    lines: Vec<String>,
    /// `--seconds N`: when the window closes itself.
    seconds: Option<u64>,
    /// Set when a check found another mode than the pinned one: the process's status.
    failed: Rc<Cell<bool>>,
}

impl Demo {
    fn say(&mut self, cx: &mut Cx<'_, ()>, line: String) {
        println!("{line}");
        self.lines.push(line);
        cx.request_redraw_all();
    }

    /// Sends the window the settings-change message and notes the mode before and after.
    fn check(&mut self, cx: &mut Cx<'_, ()>, what: &str) {
        let before = platform_edge::dark(cx.window());
        let sent = platform_edge::settings_change(cx.window());
        let after = platform_edge::dark(cx.window());
        let line = format!(
            "{what}: pinned {:?}, DWM dark before {before:?}, message sent {sent}, after {after:?}",
            self.pinned
        );
        self.say(cx, line);
        if let Some(want) = self.pinned {
            self.checks.push((want, after.filter(|_| sent)));
        }
    }

    /// The verdict over every check: `Some(true)` when the mode was the pinned one after each
    /// message, `Some(false)` when one differed, `None` when it could not be read or nothing
    /// was pinned.
    fn verdict(&self) -> Option<bool> {
        if self.checks.is_empty() || self.checks.iter().any(|(_, got)| got.is_none()) {
            return None;
        }
        Some(self.checks.iter().all(|&(want, got)| got == Some(want)))
    }
}

impl App for Demo {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        println!(
            "start: system dark {}, pinned {:?}, DWM dark {:?}, background {}",
            platform::system_is_dark(),
            self.pinned,
            platform_edge::dark(cx.window()),
            cx.background()
        );
        cx.timer_at("first", cx.now() + Duration::from_millis(400));
        cx.timer_at("second", cx.now() + Duration::from_millis(800));
        if let Some(s) = self.seconds {
            cx.timer_at("close", cx.now() + Duration::from_secs(s));
        }
    }

    fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        match event {
            Event::Theme { dark } => println!("the system's theme changed: dark {dark}"),
            Event::CloseRequested => cx.exit(),
            _ => {}
        }
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, ()>, name: &str) {
        match name {
            "first" => self.check(cx, "after a settings change"),
            "second" => {
                if let Some(pinned) = self.pinned {
                    // The other mode, by the call an application makes when its own theme
                    // setting changes.
                    cx.set_dark(!pinned);
                    self.pinned = Some(!pinned);
                }
                self.check(cx, "after set_dark and a settings change");
                let line = match self.verdict() {
                    Some(true) => "kept: yes",
                    Some(false) => "kept: NO",
                    None => "kept: cannot tell (nothing pinned, or the mode cannot be read)",
                };
                self.failed.set(self.verdict() == Some(false));
                self.say(cx, line.to_string());
            }
            _ => cx.exit(),
        }
    }

    fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, _damage: Rect) {
        let pal = if self.pinned == Some(true) {
            DARK
        } else {
            LIGHT
        };
        let (w, h) = cx.size();
        p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
        let mut y = 28.0;
        for line in &self.lines {
            p.text(Face::Ui, 13.0, 16.0, y, line, pal.text, w - 32.0);
            y += 22.0;
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut seconds = None;
    let mut pin = true;
    let mut pinned = !platform::system_is_dark();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--seconds" => seconds = args.next().and_then(|s| s.parse::<u64>().ok()),
            "--dark" => pinned = true,
            "--light" => pinned = false,
            "--no-pin" => pin = false,
            _ => {}
        }
    }
    let mut config = Config::new("mdshared-ui dark title")
        .size(760.0, 200.0)
        .min_size(480.0, 160.0)
        .app_id("mdshared-dark-title")
        .background_from_env();
    if pin {
        config = config.dark(pinned);
    }
    let failed = Rc::new(Cell::new(false));
    let demo = Demo {
        pinned: pin.then_some(pinned),
        checks: Vec::new(),
        lines: Vec::new(),
        seconds,
        failed: failed.clone(),
    };
    if let Err(e) = host::run(config, demo) {
        eprintln!("dark_title: {e}");
        std::process::exit(1);
    }
    if failed.get() {
        std::process::exit(1);
    }
}

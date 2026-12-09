//! The smallest whole application on the window host: the starting point of
//! [docs/PORTING.md](../../../docs/PORTING.md), kept compiling by CI so the guide's code cannot
//! go stale.
//!
//! `cargo run -p mdshared-ui --features host --example app_skeleton [-- --seconds N]`, with
//! `host,a11y` for the accessibility tree (served on Windows), and on Linux `host-shadow` for the
//! window's shadow (docs/LINUX.md).
//!
//! One window: a title row the user drags (a double click does what the system does there) with
//! the three caption buttons, a push button that counts its clicks, a line of text a worker
//! thread updates every second, and a named timer. It shows each rule an application keeps:
//!
//! - the model is plain state, `draw` paints from it and changes nothing, and `event` changes
//!   it and asks for a redraw of what changed;
//! - on macOS ([`chrome::NATIVE_FRAME`]) the system draws the close, minimise and zoom buttons
//!   at the row's left: the application draws and hit-tests no caption buttons there, asks for
//!   no snap layouts, and starts its title after the system's buttons ([`chrome::TABS_LEFT`]);
//! - the push button works from the keyboard too: Tab and Shift+Tab put the keyboard on it and
//!   take it off (it is the window's one stop), Enter or Space presses it (a held key presses it
//!   once), and the focus ring shows where the keyboard is. The pointer, the keys and an
//!   assistive technology's Click all go through one function, `press_count`;
//! - a press is remembered until its release ([`press::Armed`]), and every press the window
//!   holds is given up in one function, `let_go`, on [`Event::PressLost`] (the window lost the
//!   keyboard in the middle of it), `Focus(false)` and `Scale` ([`press::is_lost`]) without
//!   acting;
//! - the light or dark palette is read at start and follows the system: [`Event::Theme`] where
//!   winit reports a change, and `platform::watch_system_dark` (the settings portal on Linux,
//!   where winit reports none) through a message;
//! - a worker reaches the loop only through the [`host::Proxy`], with a message;
//! - the `match` on [`Event`] ends with `_ => {}`: the enum is `non_exhaustive`.
//!
//! - with the `a11y` feature, the tree is built from the same model, answers the node that has
//!   the keyboard, and takes the reader's Click and Focus on the button.
//!
//! **Copied into an application** (docs/PORTING.md, "In ten minutes"), `feature = "a11y"` below
//! is the application's own feature, not the toolkit's: Cargo features belong to each package.
//! The application declares one that turns on the toolkit's (`a11y = ["mdshared-ui/a11y"]`),
//! and AccessKit is reached through the toolkit's re-export (`mdshared_ui::a11y::accesskit`), so
//! the application needs no dependency of its own on it. An application that always ships
//! accessibility can turn `mdshared-ui/a11y` on in its dependency line and drop the `cfg`s.
//!
//! The text field, the menus, the settings form, a focus order over many controls (`focus`) and
//! the rest are in the other examples (`field_input`, `controls`, `settings_textfield`, `host`)
//! and in docs/CATALOGUE.md.

use std::time::Duration;

#[cfg(feature = "a11y")]
use mdshared_ui::a11y::{self, accesskit};
use mdshared_ui::chrome::{self, WinButton};
use mdshared_ui::controls::button::{self, Kind, Look};
use mdshared_ui::gfx::{Face, Painter, Rect};
use mdshared_ui::host::{self, App, Button, Config, Cx, Event};
use mdshared_ui::keys::KeyName;
use mdshared_ui::press::{self, Armed};
use mdshared_ui::theme::{DARK, LIGHT, Palette};
use mdshared_ui::window;

/// What a worker thread tells the loop.
enum Msg {
    Tick(u32),
    /// The system's light or dark setting may have changed (Linux's settings portal).
    Theme,
}

/// Every place a press can land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Title,
    Caption(WinButton),
    Count,
}

/// The push button, logical px from the window's top-left.
const COUNT: Rect = Rect {
    x: 24.0,
    y: chrome::TITLE_H + 24.0,
    w: 140.0,
    h: 32.0,
};
/// What a redraw of the push button covers: the button and its focus ring, which lies up to
/// three px outside it (`focus::draw_ring`).
fn count_area() -> Rect {
    COUNT.inset(-4.0)
}
/// Where the title's text starts: after the system's buttons on macOS.
const TITLE_X: f32 = if chrome::NATIVE_FRAME {
    chrome::TABS_LEFT
} else {
    16.0
};
/// The line the worker's ticks are shown on.
const STATUS: Rect = Rect {
    x: 24.0,
    y: chrome::TITLE_H + 72.0,
    w: 400.0,
    h: 24.0,
};

struct Skeleton {
    pal: Palette,
    hover: Option<Target>,
    /// The target of the left press now held: acted on at its release, if the release lands
    /// on it, and dropped by `let_go`.
    pressed: Armed<Target>,
    /// The keyboard is on the push button: Tab put it there, or a reader's Focus did.
    count_focused: bool,
    clicks: u32,
    ticks: u32,
    /// `--seconds N`: when the window closes itself (a smoke run).
    seconds: Option<u64>,
}

impl Skeleton {
    fn target(&self, w: f32, x: f32, y: f32) -> Option<Target> {
        // On macOS the system's buttons are at the row's left and take their own clicks.
        if !chrome::NATIVE_FRAME {
            for b in [WinButton::Close, WinButton::Max, WinButton::Min] {
                if caption(w, b).contains(x, y) {
                    return Some(Target::Caption(b));
                }
            }
        }
        if COUNT.contains(x, y) {
            Some(Target::Count)
        } else if y < chrome::TITLE_H {
            Some(Target::Title)
        } else {
            None
        }
    }

    /// Asks for the redraw of what `t` covers.
    fn redraw(cx: &mut Cx<'_, Msg>, t: Option<Target>) {
        let w = cx.size().0;
        match t {
            Some(Target::Caption(b)) => cx.request_redraw(caption(w, b)),
            Some(Target::Count) => cx.request_redraw(count_area()),
            Some(Target::Title) | None => {}
        }
    }

    /// Lets go of every press the window holds, without acting on any. A widget that holds a
    /// press of its own (a slider, a drop-down, a text field's `FieldInput`) is added to this
    /// one list; the ones whose answer must be acted on (`settings::Form::cancel`, a slider's
    /// `release`) are called beside it. See `mdshared_ui::press`.
    fn let_go(&mut self, cx: &mut Cx<'_, Msg>) {
        let held = self.pressed.held().copied();
        if press::let_go_all(&mut [&mut self.pressed]) {
            Self::redraw(cx, held);
        }
    }

    /// The push button was pressed: by the pointer's release on it, by Enter or Space while the
    /// keyboard is on it, or by a reader's Click. One function, so the three cannot drift apart.
    fn press_count(&mut self, cx: &mut Cx<'_, Msg>) {
        self.clicks += 1;
        cx.request_redraw(count_area());
        cx.accessibility_changed();
    }

    /// Puts the keyboard on the push button (`true`) or takes it off.
    fn focus_count(&mut self, cx: &mut Cx<'_, Msg>, on: bool) {
        if self.count_focused != on {
            self.count_focused = on;
            cx.request_redraw(count_area());
            cx.accessibility_changed();
        }
    }
}

fn caption(w: f32, b: WinButton) -> Rect {
    let n = match b {
        WinButton::Close => 0,
        WinButton::Max => 1,
        WinButton::Min => 2,
    };
    chrome::win_button_rect(w, n)
}

impl App for Skeleton {
    type Message = Msg;

    fn start(&mut self, cx: &mut Cx<'_, Msg>) {
        // Workers start here, each with a clone of the proxy. `send` answers false once the
        // window is gone: the worker stops then.
        let proxy = cx.proxy();
        std::thread::spawn(move || {
            for n in 1.. {
                std::thread::sleep(Duration::from_secs(1));
                if !proxy.send(Msg::Tick(n)) {
                    break;
                }
            }
        });
        // On Linux the theme comes from the settings portal, which winit does not watch: the
        // watch's wake runs on a helper thread, so it only sends a message.
        let proxy = cx.proxy();
        mdshared_ui::platform::watch_system_dark(move || {
            proxy.send(Msg::Theme);
        });
        if let Some(s) = self.seconds {
            cx.timer_at("close", cx.now() + Duration::from_secs(s));
        }
    }

    fn event(&mut self, cx: &mut Cx<'_, Msg>, event: Event) {
        let w = cx.size().0;
        // The window lost a press (no release is coming), the keyboard, or its scale changed:
        // let go of everything held, without acting. The event still reaches its arm below.
        if press::is_lost(&event) {
            self.let_go(cx);
        }
        match event {
            Event::PointerMove { x, y } => {
                let t = self.target(w, x, y);
                if t != self.hover {
                    Self::redraw(cx, self.hover);
                    Self::redraw(cx, t);
                    self.hover = t;
                }
            }
            Event::PointerLeave => {
                Self::redraw(cx, self.hover.take());
            }
            Event::Press {
                x,
                y,
                button: Button::Left,
                clicks,
            } => match self.target(w, x, y) {
                Some(Target::Title) if clicks == 2 => cx.title_double_click(),
                Some(Target::Title) => cx.drag_window(),
                Some(t) => {
                    self.pressed.press(t);
                    Self::redraw(cx, Some(t));
                }
                None => {}
            },
            Event::Release {
                x,
                y,
                button: Button::Left,
            } => {
                Self::redraw(cx, self.pressed.held().copied());
                // Fires only when the release lands on the target the press began on.
                let Some(t) = self.pressed.release(self.target(w, x, y).as_ref()) else {
                    return;
                };
                match t {
                    Target::Caption(WinButton::Close) => cx.exit(),
                    Target::Caption(WinButton::Max) => cx.toggle_maximize(),
                    Target::Caption(WinButton::Min) => cx.minimize(),
                    Target::Count => self.press_count(cx),
                    Target::Title => {}
                }
            }
            Event::Theme { dark } => {
                self.pal = if dark { DARK } else { LIGHT };
                cx.set_dark(dark);
                cx.request_redraw_all();
            }
            // The push button is the window's one Tab stop, so Tab and Shift+Tab both put the
            // keyboard on it when it is elsewhere and take it off when it is there. With more
            // controls, `focus::Focus` keeps the order (the `controls` example).
            Event::Key(k) if k.name == Some(KeyName::Tab) && !k.mods.ctrl && !k.mods.alt => {
                self.focus_count(cx, !self.count_focused);
            }
            // Enter or Space presses the button with the keyboard on it; a held key, once.
            Event::Key(k)
                if self.count_focused
                    && !k.repeat
                    && k.name.as_ref().is_some_and(|n| button::key(n, k.mods)) =>
            {
                self.press_count(cx);
            }
            // The focus changes how the title row, the caption buttons and the focus ring look.
            Event::Focus(_) => cx.request_redraw_all(),
            Event::CloseRequested => cx.exit(),
            #[cfg(feature = "a11y")]
            Event::Action(req) => match a11y::request(req) {
                a11y::Request::Click(n) if n == a11y::id("Count") => self.press_count(cx),
                a11y::Request::Focus(n) if n == a11y::id("Count") => self.focus_count(cx, true),
                _ => {}
            },
            _ => {}
        }
    }

    fn message(&mut self, cx: &mut Cx<'_, Msg>, message: Msg) {
        match message {
            Msg::Tick(n) => {
                self.ticks = n;
                cx.request_redraw(STATUS);
            }
            Msg::Theme => {
                let dark = mdshared_ui::platform::system_is_dark();
                if dark != self.pal.dark {
                    self.pal = if dark { DARK } else { LIGHT };
                    cx.set_dark(dark);
                    cx.request_redraw_all();
                }
            }
        }
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, Msg>, name: &str) {
        if name == "close" {
            cx.exit();
        }
    }

    fn draw(&mut self, cx: &mut Cx<'_, Msg>, p: &mut Painter, damage: Rect) {
        // Paint every pixel of the damage: the bitmap still holds the last frame there.
        let pal = self.pal;
        let (w, _) = cx.size();
        p.fill(damage, pal.page);

        let title = Rect::new(0.0, 0.0, w, chrome::TITLE_H);
        p.fill(title, pal.title);
        let ink = if cx.focused() { pal.text } else { pal.muted };
        p.text(
            Face::Semibold,
            13.0,
            TITLE_X,
            title.cy(),
            cx.title(),
            ink,
            300.0,
        );
        // On macOS the system draws its own buttons, and there are no snap layouts.
        if !chrome::NATIVE_FRAME {
            for b in [WinButton::Min, WinButton::Max, WinButton::Close] {
                let t = Some(Target::Caption(b));
                chrome::draw_win_button(
                    p,
                    &pal,
                    b,
                    caption(w, b),
                    cx.maximized(),
                    self.hover == t,
                    self.pressed.is(&Target::Caption(b)),
                );
            }
            // Windows 11's snap layouts over the maximize button, clear of the resize band.
            let mut max = caption(w, WinButton::Max);
            if !cx.maximized() {
                max.y += window::EDGE;
                max.h -= window::EDGE;
            }
            cx.set_maximize_button(Some(max));
        }

        let over = self.hover == Some(Target::Count);
        let look = Look {
            hovered: over,
            pressed: over && self.pressed.is(&Target::Count),
            // The ring shows only while the window has the keyboard.
            focused: self.count_focused && cx.focused(),
            ..Look::default()
        };
        let label = format!("Clicked {}", self.clicks);
        button::draw(p, &pal, COUNT, &label, Kind::Secondary, look);

        let status = format!("The worker has ticked {} times", self.ticks);
        p.text(
            Face::Ui,
            13.0,
            STATUS.x,
            STATUS.cy(),
            &status,
            pal.muted,
            STATUS.w,
        );
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&mut self, cx: &mut Cx<'_, Msg>, tree: &mut a11y::Tree) -> accesskit::NodeId {
        // Under `a11y::window` the bounds are logical px: its transform scales them.
        let root = tree.root();
        let count = a11y::id("Count");
        tree.add(root, a11y::window(cx.title(), cx.scale(), vec![count]));
        let label = format!("Clicked {}", self.clicks);
        tree.add(count, a11y::button(&label, "Count", COUNT, false));
        // The node that has the keyboard, or the root when nothing has it.
        if self.count_focused { count } else { root }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut seconds = None;
    while let Some(a) = args.next() {
        if a == "--seconds" {
            seconds = args.next().and_then(|s| s.parse().ok());
        }
    }
    let dark = mdshared_ui::platform::system_is_dark();
    let app = Skeleton {
        pal: if dark { DARK } else { LIGHT },
        hover: None,
        pressed: Armed::new(),
        count_focused: false,
        clicks: 0,
        ticks: 0,
        seconds,
    };
    let config = Config::new("App skeleton")
        .size(640.0, 400.0)
        .min_size(420.0, 260.0)
        .app_id("mdshared-app-skeleton")
        .dark(dark)
        .background_from_env();
    if let Err(e) = host::run(config, app) {
        eprintln!("app_skeleton: {e}");
        std::process::exit(1);
    }
}

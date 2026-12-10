//! The window host at work (roadmap W1):
//! `cargo run -p mdshared-ui --features host --example host [-- --seconds N --wrapped-tip --dark
//! --cycle --place "<value>"]`,
//! and with
//! `--features host,a11y` on Windows its accessibility tree too.
//!
//! One window: a title row with the caption buttons (drag it, double-click it, rest on the
//! maximize button for the snap layouts), frosted over Mica where the system shows it (Windows
//! only; elsewhere the title row stays flat), and a search field in it (a `FramedField` routed
//! by `on_event` with the window's own `Gfx`, which redraws only itself and its edit menu, and
//! leaves at least `chrome::DRAG_MIN` of the row empty for the drag); a button
//! with a tooltip after a delay; a text field whose caret blinks at the system's rate; and a
//! worker thread that sends a message every second through the host's proxy. Each frame prints
//! the rectangle it drew, and each thing the window does is printed, so a run with nobody
//! looking still shows the damage, the wake-ups and the messages. `--seconds N` closes it after
//! N seconds by a timer of the host. Use `--wrapped-tip` to see a longer tooltip on the button
//! and `--dark` to draw the demo in the dark palette. `--cycle` takes the window through the
//! host's own state changes, one every 400 ms from half a second in: maximize, minimize,
//! restore, restore, minimize and restore at normal size, maximize, restore by toggling, the
//! title row's double click twice, hide and show; each step prints the state it left.
//! The caption buttons and Hello are hit-tested by hand and their press is a `press::Armed`,
//! let go with everything else in one function on `PressLost`, `Focus(false)` and `Scale`
//! (roadmap W13); `--lose-press` shows it with nobody at the mouse: half a second in it arms
//! Hello as a press would, a quarter of a second later it hands the example the events of a
//! lost press, then the release that comes too late, and prints that Hello did not fire.
//! The window's place is kept as an application keeps it (roadmap W12): every `Event::Moved` and
//! `Resize` tells a `window_state::Saver`, which captures once the window has been still for half
//! a second and prints the settings value when it changed (`place: ...`, and once more at the
//! end); `--place "<value>"` puts the window back where such a value says before it is first
//! shown (`Cx::restore_place`), also a value that names a place off every screen.
//! With `MDSHARED_BACKGROUND=1` the window is kept in
//! the background (`Config::background_from_env`), which is how a test run leaves the keyboard
//! where it was.

use std::time::{Duration, Instant};

use mdshared_app::backdrop::Backdrop;
#[cfg(feature = "a11y")]
use mdshared_ui::a11y;
use mdshared_ui::chrome::{self, WinButton};
use mdshared_ui::controls::field::{self, FramedField};
use mdshared_ui::cursor::Cursor;
use mdshared_ui::gfx::{Face, Painter, Rect};
use mdshared_ui::host::{self, App, Button, Config, Cx, Event};
use mdshared_ui::overlay::Bubble;
use mdshared_ui::press::{self, Armed};
use mdshared_ui::textfield::{FieldColors, FieldInput, FieldOutcome, TextField};
use mdshared_ui::theme::{DARK, LIGHT, Palette};
use mdshared_ui::window_state::Saver;
use mdshared_ui::{platform, window};

/// How long the pointer rests on the button before its tooltip shows.
const TIP_DELAY: Duration = Duration::from_millis(600);
const TIP_TEXT: &str = "Prints hello on stdout";
const WRAPPED_TIP_TEXT: &str = "Prints hello on stdout and adds one to the hello count. The \
                                worker keeps sending ticks whether or not you press the button.";

enum Msg {
    Tick(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Title,
    Caption(WinButton),
    Search,
    Hello,
    Field,
}

struct Demo {
    pal: Palette,
    /// The title row's search field, and its pointer selection and edit menu.
    search: FramedField,
    search_input: FieldInput,
    search_focused: bool,
    /// The pointer is over the search field's clear button.
    over_clear: bool,
    field: TextField,
    field_focused: bool,
    /// The field's caret stops, from the last frame (the painter measures them).
    stops: Vec<f32>,
    blink: Option<Duration>,
    hover: Option<Target>,
    hover_since: Option<Instant>,
    tip: bool,
    wrapped_tip: bool,
    /// The press of the buttons this example hit-tests itself (the caption buttons, Hello).
    pressed: Armed<Target>,
    hellos: u32,
    ticks: u32,
    frames: u32,
    until: Option<Instant>,
    seconds: Option<u64>,
    /// `--cycle`: the window is taken through its states by named timers.
    cycle: bool,
    /// `--lose-press`: a press on Hello is armed and then lost, by named timers.
    lose_press: bool,
    /// `--place`: the settings value the window's place is restored from.
    saved_place: Option<String>,
    /// Captures the window's place once it has been still for a while.
    place: Saver,
}

/// The named timer that captures the window's place.
const PLACE_TIMER: &str = "place";

/// The steps of `--cycle`, in order.
const CYCLE: [&str; 12] = [
    "maximize",
    "minimize",
    "restore",
    "restore",
    "minimize",
    "restore",
    "toggle",
    "toggle",
    "double-click",
    "double-click",
    "hide",
    "show",
];

fn title_row(w: f32) -> Rect {
    Rect::new(0.0, 0.0, w, chrome::TITLE_H)
}

fn caption(w: f32, b: WinButton) -> Rect {
    let n = match b {
        WinButton::Close => 0,
        WinButton::Max => 1,
        WinButton::Min => 2,
    };
    chrome::win_button_rect(w, n)
}

/// Where the title row's search field starts (after the title), its widest, and its narrowest
/// before it is left out.
const SEARCH_X: f32 = 180.0;
const SEARCH_W: f32 = 280.0;
const SEARCH_MIN: f32 = 80.0;

/// The title row's search field: after the title, and short of the caption buttons by at least
/// [`chrome::DRAG_MIN`] of empty row, so the row can still be dragged, double-clicked and
/// snapped. `None` when the window is too narrow for a usable field.
fn search_rect(w: f32) -> Option<Rect> {
    let right = caption(w, WinButton::Min).x - chrome::DRAG_MIN;
    let width = (right - SEARCH_X).min(SEARCH_W);
    (width >= SEARCH_MIN).then(|| Rect::new(SEARCH_X, 6.0, width, chrome::TITLE_H - 12.0))
}

const HELLO: Rect = Rect::new(24.0, 72.0, 140.0, 32.0);
const FIELD: Rect = Rect::new(24.0, 128.0, 320.0, 32.0);
const FOOTER: Rect = Rect::new(24.0, 180.0, 600.0, 24.0);

/// The band the tooltip may cover, under or over the button.
fn tip_band(w: f32) -> Rect {
    Rect::new(0.0, HELLO.y - 40.0, w, HELLO.h + 80.0)
}

fn field_inner() -> Rect {
    FIELD.inset(8.0)
}

impl Demo {
    fn target(&self, w: f32, x: f32, y: f32) -> Option<Target> {
        for b in [WinButton::Min, WinButton::Max, WinButton::Close] {
            if caption(w, b).contains(x, y) {
                return Some(Target::Caption(b));
            }
        }
        // The field's hit comes before the title row's, which takes the rest of the row.
        if search_rect(w).is_some_and(|r| r.contains(x, y)) {
            Some(Target::Search)
        } else if title_row(w).contains(x, y) {
            Some(Target::Title)
        } else if HELLO.contains(x, y) {
            Some(Target::Hello)
        } else if FIELD.contains(x, y) {
            Some(Target::Field)
        } else {
            None
        }
    }

    fn rect_of(t: Target, w: f32) -> Rect {
        match t {
            Target::Title => title_row(w),
            Target::Caption(b) => caption(w, b),
            Target::Search => search_rect(w).unwrap_or_default(),
            Target::Hello => HELLO,
            Target::Field => FIELD,
        }
    }

    fn redraw(cx: &mut Cx<'_, Msg>, t: Option<Target>) {
        if let Some(t) = t {
            let w = cx.size().0;
            cx.request_redraw(Self::rect_of(t, w));
        }
    }

    /// Asks again for whichever timer is still to come: the host gives one wake-up, the
    /// earliest asked for.
    fn timers(&self, cx: &mut Cx<'_, Msg>) {
        if let Some(t) = self.until {
            cx.wake_at(t);
        }
        if let (Some(Target::Hello), Some(since), false) = (self.hover, self.hover_since, self.tip)
        {
            cx.wake_at(since + TIP_DELAY);
        }
    }

    /// Gives the title row's search field first refusal of an event; true when it took it.
    /// It measures with the window's own `Gfx` and asks to redraw only itself and its menu,
    /// so what its answer changes elsewhere (the body field's focus) is redrawn here.
    fn search_event(&mut self, cx: &mut Cx<'_, Msg>, event: &Event) -> bool {
        let Some(r) = search_rect(cx.size().0) else {
            return false;
        };
        let outcome =
            self.search
                .on_event(cx, &mut self.search_input, r, self.search_focused, event);
        match outcome {
            FieldOutcome::Focus => {
                self.hide_tip(cx);
                self.search_focused = true;
                if std::mem::take(&mut self.field_focused) {
                    cx.request_redraw(FIELD);
                }
            }
            FieldOutcome::Edited => println!("search: {:?}", self.search.text()),
            _ => {}
        }
        outcome.taken()
    }

    /// Lets go of every press the example holds, without acting on any: the one function to
    /// add a press-holding widget to. The title row's search field is routed by `on_event`
    /// with every event, and lets go by itself.
    fn let_go(&mut self) -> bool {
        press::let_go_all(&mut [&mut self.pressed])
    }

    /// The window is closing: a change of place that was still waiting is taken now.
    fn save_place_now(&mut self, cx: &mut Cx<'_, Msg>) {
        if let Some(value) = self.place.capture_now(cx.window()) {
            println!("place at the end: {value}");
        }
    }

    fn hide_tip(&mut self, cx: &mut Cx<'_, Msg>) {
        if self.tip {
            self.tip = false;
            self.redraw_tip(cx);
        }
    }

    fn redraw_tip(&self, cx: &mut Cx<'_, Msg>) {
        if self.wrapped_tip {
            // The tip can extend past the band once it is more than one line high.
            cx.request_redraw_all();
        } else {
            cx.request_redraw(tip_band(cx.size().0));
        }
    }
}

impl App for Demo {
    type Message = Msg;

    fn start(&mut self, cx: &mut Cx<'_, Msg>) {
        let proxy = cx.proxy();
        std::thread::spawn(move || {
            let mut n = 0;
            loop {
                std::thread::sleep(Duration::from_secs(1));
                n += 1;
                if !proxy.send(Msg::Tick(n)) {
                    break;
                }
            }
        });
        cx.set_backdrop(Backdrop::Mica, &self.pal);
        if let Some(saved) = &self.saved_place {
            let placed = cx.restore_place(saved);
            println!(
                "place: restored {placed}, window now at {:?}",
                mdshared_ui::place::outer(cx.window())
            );
            self.place = Saver::new().with_saved(saved);
        }
        self.blink = platform::caret_blink_time();
        if let Some(s) = self.seconds {
            self.until = Some(cx.now() + Duration::from_secs(s));
        }
        self.timers(cx);
        if self.lose_press {
            cx.timer_at("lose press: arm", cx.now() + Duration::from_millis(500));
            cx.timer_at("lose press: lose", cx.now() + Duration::from_millis(750));
        }
        if self.cycle {
            for i in 0..CYCLE.len() {
                let at = Duration::from_millis(500 + 400 * i as u64);
                cx.timer_at(&format!("cycle {i}"), cx.now() + at);
            }
        }
        println!(
            "start: background {}, scale {}, size {:?}, margin {}, content on screen {:?}, caret blink {:?}",
            cx.background(),
            cx.scale(),
            cx.size(),
            cx.margin(),
            cx.content_rect(),
            self.blink
        );
    }

    // The old click-only field route; `examples/field_input.rs` shows `FieldInput`.
    #[allow(deprecated)]
    fn event(&mut self, cx: &mut Cx<'_, Msg>, event: Event) {
        let w = cx.size().0;
        // A lost press, a lost keyboard and a change of scale: every press this window holds is
        // let go in one place (roadmap W13). The event still goes on to its own arm below.
        if press::is_lost(&event) && self.let_go() {
            println!("press let go on {event:?}");
            cx.request_redraw_all();
        }
        if self.search_event(cx, &event) {
            return;
        }
        match event {
            Event::PointerMove { x, y } => {
                let t = self.target(w, x, y);
                if t != self.hover {
                    Self::redraw(cx, self.hover);
                    Self::redraw(cx, t);
                    self.hide_tip(cx);
                    self.hover = t;
                    self.hover_since = (t == Some(Target::Hello)).then(|| cx.now());
                    self.timers(cx);
                }
                let over_clear = search_rect(w)
                    .and_then(|r| self.search.clear_rect(r))
                    .is_some_and(|c| c.contains(x, y));
                if over_clear != self.over_clear {
                    self.over_clear = over_clear;
                    Self::redraw(cx, Some(Target::Search));
                }
                let text = t == Some(Target::Field) || (t == Some(Target::Search) && !over_clear);
                cx.set_cursor(if text || self.search_input.is_dragging() {
                    Cursor::Text
                } else {
                    Cursor::Default
                });
            }
            Event::PointerLeave => {
                Self::redraw(cx, self.hover);
                self.hide_tip(cx);
                self.hover = None;
            }
            Event::Press {
                x,
                y,
                button: Button::Left,
                clicks,
            } => {
                let t = self.target(w, x, y);
                self.hide_tip(cx);
                let was = self.field_focused;
                self.field_focused = t == Some(Target::Field);
                if was != self.field_focused {
                    cx.request_redraw(FIELD);
                }
                // The search field answered its own presses; one anywhere else takes its focus.
                if std::mem::take(&mut self.search_focused) {
                    Self::redraw(cx, Some(Target::Search));
                }
                match t {
                    Some(Target::Title) if clicks == 2 => cx.title_double_click(),
                    Some(Target::Title) => cx.drag_window(),
                    Some(Target::Field) => {
                        let inner = field_inner();
                        self.field.press(x - inner.x, &self.stops, cx.mods().shift);
                        cx.request_redraw(FIELD);
                    }
                    Some(t) => {
                        self.pressed.press(t);
                        Self::redraw(cx, Some(t));
                    }
                    None => {}
                }
            }
            Event::Release {
                button: Button::Left,
                ..
            } => {
                // The button the press began on fires only if the pointer is still on it; a
                // press that was let go (`let_go`) fires nothing.
                Self::redraw(cx, self.pressed.held().copied());
                let Some(t) = self.pressed.release(self.hover.as_ref()) else {
                    return;
                };
                match t {
                    Target::Caption(WinButton::Close) => cx.exit(),
                    Target::Caption(WinButton::Max) => cx.toggle_maximize(),
                    Target::Caption(WinButton::Min) => cx.minimize(),
                    Target::Hello => {
                        self.hellos += 1;
                        println!("hello {}", self.hellos);
                        cx.request_redraw(FOOTER);
                    }
                    _ => {}
                }
            }
            Event::Key(k) if self.field_focused => {
                if let Some(name) = &k.name
                    && self
                        .field
                        .handle_key(name, k.mods, k.text.as_deref(), true)
                        .is_some()
                {
                    cx.request_redraw(FIELD);
                } else if k.name == Some(mdshared_ui::keys::KeyName::Escape) {
                    self.field_focused = false;
                    cx.request_redraw(FIELD);
                }
            }
            Event::Text(t) if self.field_focused => {
                if self.field.insert(&t) {
                    cx.request_redraw(FIELD);
                }
            }
            Event::Wake(now) => {
                if self.until.is_some_and(|u| u <= now) {
                    println!(
                        "wake: {} seconds are up, closing",
                        self.seconds.unwrap_or(0)
                    );
                    self.save_place_now(cx);
                    cx.exit();
                    return;
                }
                if self.hover == Some(Target::Hello)
                    && self.hover_since.is_some_and(|s| s + TIP_DELAY <= now)
                    && !self.tip
                {
                    println!("wake: tooltip");
                    self.tip = true;
                    self.redraw_tip(cx);
                }
                self.timers(cx);
            }
            Event::Focus(f) => {
                println!("focus {f}");
                cx.request_redraw_all();
            }
            Event::Resize { w, h } => {
                println!("resize {w} x {h}");
                // A resize, a maximize and a restore change the place to save too.
                let at = self.place.changed(cx.now());
                cx.timer_at(PLACE_TIMER, at);
            }
            Event::Moved { x, y } => {
                println!("moved to {x}, {y}");
                let at = self.place.changed(cx.now());
                cx.timer_at(PLACE_TIMER, at);
            }
            Event::Scale(s) => println!("scale {s}"),
            Event::CloseRequested => {
                println!("close requested");
                self.save_place_now(cx);
                cx.exit();
            }
            #[cfg(feature = "a11y")]
            Event::Action(req) => {
                println!("a11y action {:?} on {:?}", req.action, req.target_node);
                if req.action == accesskit::Action::Click && req.target_node == a11y::id("Hello") {
                    self.hellos += 1;
                    cx.request_redraw(FOOTER);
                }
            }
            _ => {}
        }
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, Msg>, name: &str) {
        if let Some(step) = name.strip_prefix("lose press: ") {
            // No input is sent to the desktop: the example arms its own model as a press on
            // Hello would, and then hands itself the events the host sends for a lost press.
            let (x, y) = (HELLO.x + HELLO.w / 2.0, HELLO.y + HELLO.h / 2.0);
            if step == "arm" {
                self.hover = Some(Target::Hello);
                self.pressed.press(Target::Hello);
                println!(
                    "lose press: Hello armed {}",
                    self.pressed.is(&Target::Hello)
                );
                cx.request_redraw(HELLO);
            } else {
                let before = self.hellos;
                let button = Button::Left;
                self.event(cx, Event::Focus(false));
                self.event(cx, Event::PressLost { button });
                // The release that comes anyway, on the button the press began on.
                self.event(cx, Event::Release { x, y, button });
                println!(
                    "lose press: armed {}, Hello fired {} times after the lost press",
                    self.pressed.is_armed(),
                    self.hellos - before
                );
                self.hover = None;
            }
            return;
        }
        if name == PLACE_TIMER {
            // The window has been still for the saver's delay: an application writes the value
            // to its settings file here.
            match self.place.capture(cx.now(), cx.window()) {
                Some(value) => println!("place: {value}"),
                None => println!("place: unchanged"),
            }
            return;
        }
        if let Some(step) = name
            .strip_prefix("cycle ")
            .and_then(|i| i.parse::<usize>().ok())
            .and_then(|i| CYCLE.get(i))
        {
            match *step {
                "maximize" | "toggle" => cx.toggle_maximize(),
                "minimize" => cx.minimize(),
                "restore" => cx.restore(),
                "double-click" => cx.title_double_click(),
                "hide" => cx.hide_window(),
                _ => cx.show_window(),
            }
            println!(
                "cycle: {step}: maximized {}, minimized {:?}, focused {}, hidden {}",
                cx.window().is_maximized(),
                cx.window().is_minimized(),
                cx.focused(),
                cx.hidden()
            );
            return;
        }
        if let Some(r) = search_rect(cx.size().0) {
            self.search.on_timer(cx, &mut self.search_input, r, name);
        }
    }

    fn message(&mut self, cx: &mut Cx<'_, Msg>, m: Msg) {
        let Msg::Tick(n) = m;
        self.ticks = n;
        println!("message: tick {n}");
        cx.request_redraw(FOOTER);
    }

    fn draw(&mut self, cx: &mut Cx<'_, Msg>, p: &mut Painter, damage: Rect) {
        self.frames += 1;
        println!(
            "frame {}: drew {:.0},{:.0} {:.0}x{:.0}",
            self.frames, damage.x, damage.y, damage.w, damage.h
        );
        let pal = self.pal;
        let (w, h) = cx.size();
        p.fill(damage, pal.page);

        // The title row: flat, then marked for the backdrop, then the buttons over it.
        let title = title_row(w);
        p.fill(title, pal.title);
        cx.frost(p, title);
        p.text(
            Face::Semibold,
            13.0,
            16.0,
            title.cy(),
            "mdshared-ui host",
            pal.text,
            SEARCH_X - 24.0,
        );
        if let Some(r) = search_rect(w) {
            let look = field::Look {
                focused: self.search_focused && cx.focused(),
                hovered_clear: self.over_clear,
                pressed_clear: self.search.clear_held(),
                high_contrast: cx.high_contrast(),
                ..field::Look::default()
            };
            field::draw_blinking(
                p,
                &pal,
                cx.anim(),
                "search",
                self.blink,
                r,
                &mut self.search,
                look,
            );
            if look.focused {
                cx.animating(r);
            }
        }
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
        // Snap layouts over the maximize button, less the resize band at the top.
        let mut max = caption(w, WinButton::Max);
        if !cx.maximized() {
            max.y += window::EDGE;
            max.h -= window::EDGE;
        }
        cx.set_maximize_button(Some(max));

        let fill = if self
            .pressed
            .shows_pressed(&Target::Hello, self.hover.as_ref())
        {
            pal.press
        } else if self.hover == Some(Target::Hello) {
            pal.hover
        } else {
            pal.bar
        };
        p.rbox(HELLO, 4.0, fill);
        p.text_center(Face::Ui, 14.0, HELLO, "Say hello", pal.text);

        p.rbox(FIELD, 4.0, pal.field);
        let inner = field_inner();
        let colors = FieldColors {
            text: pal.text,
            placeholder: pal.muted,
            selection: pal.selection,
            caret: pal.text,
        };
        let focused = self.field_focused && cx.focused();
        self.field.draw_blinking(
            p,
            cx.anim(),
            "field",
            self.blink,
            inner,
            Face::Ui,
            14.0,
            &colors,
            "Type here",
            focused,
        );
        self.stops = p.caret_stops(Face::Ui, 14.0, &self.field.display());
        if focused {
            // The caret's blink redraws the field only.
            cx.animating(FIELD);
        }

        let footer = format!(
            "worker ticks: {}, hellos: {}, frames drawn: {}",
            self.ticks, self.hellos, self.frames
        );
        p.text(
            Face::Ui,
            13.0,
            FOOTER.x,
            FOOTER.cy(),
            &footer,
            pal.muted,
            FOOTER.w,
        );

        if self.tip {
            if self.wrapped_tip {
                Bubble::tip_wrapped(p, WRAPPED_TIP_TEXT, HELLO, w, h, 340.0).draw(p, &pal);
            } else {
                Bubble::tip(p, TIP_TEXT, HELLO, w, h).draw(p, &pal);
            }
        }
        // The search field's edit menu, over everything else.
        self.search_input
            .draw_menu(p, &pal, Rect::new(0.0, 0.0, w, h));
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&mut self, cx: &mut Cx<'_, Msg>, tree: &mut a11y::Tree) -> accesskit::NodeId {
        // Under `a11y::window` the bounds are logical px: its transform scales them.
        let root = tree.root();
        let (hello, field, search) = (a11y::id("Hello"), a11y::id("Field"), a11y::id("Search"));
        let mut kids = vec![hello, field];
        if let Some(r) = search_rect(cx.size().0) {
            kids.insert(0, search);
            tree.add(
                search,
                a11y::text_input("Search", "Search", r, self.search.text(), false),
            );
        }
        tree.add(root, a11y::window(cx.title(), cx.scale(), kids));
        tree.add(hello, a11y::button("Say hello", "Hello", HELLO, false));
        tree.add(
            field,
            a11y::text_input("Text", "Field", FIELD, self.field.text(), false),
        );
        if self.search_focused {
            search
        } else if self.field_focused {
            field
        } else {
            root
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut seconds = None;
    let mut wrapped_tip = false;
    let mut pal = LIGHT;
    let mut cycle = false;
    let mut saved_place = None;
    let mut lose_press = false;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--seconds" => seconds = args.next().and_then(|s| s.parse().ok()),
            "--wrapped-tip" => wrapped_tip = true,
            "--dark" => pal = DARK,
            "--cycle" => cycle = true,
            "--place" => saved_place = args.next(),
            "--lose-press" => lose_press = true,
            _ => {}
        }
    }
    let demo = Demo {
        pal,
        search: FramedField::new()
            .with_icon(mdshared_ui::glyph::SEARCH)
            .with_placeholder("Search"),
        search_input: FieldInput::new(),
        search_focused: false,
        over_clear: false,
        field: TextField::new(),
        field_focused: true,
        stops: Vec::new(),
        blink: None,
        hover: None,
        hover_since: None,
        tip: false,
        wrapped_tip,
        pressed: Armed::new(),
        hellos: 0,
        ticks: 0,
        frames: 0,
        until: None,
        seconds,
        cycle,
        lose_press,
        saved_place,
        place: Saver::new(),
    };
    let config = Config::new("mdshared-ui host")
        .size(720.0, 420.0)
        .min_size(480.0, 300.0)
        .app_id("mdshared-host")
        .background_from_env();
    let started = Instant::now();
    if let Err(e) = host::run(config, demo) {
        eprintln!("host: {e}");
        std::process::exit(1);
    }
    println!("ended after {:.1} s", started.elapsed().as_secs_f64());
}

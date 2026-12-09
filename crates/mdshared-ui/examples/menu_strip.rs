//! A menu bar inside the window: File, Options and Help, with ticks, shortcut texts, a greyed
//! item and submenus, usable by the keyboard alone.
//!
//! `cargo run -p mdshared-ui --features host --example menu_strip [-- --seconds N --dark
//! --background]`
//!
//! Alt (or F10) lights the bar, Alt+F, Alt+O and Alt+H open a menu, the arrows move, Enter
//! chooses, Escape goes back a level. With a menu open, moving the pointer along the bar
//! switches menus. Each chosen command is printed and shown in the window; the three ticks
//! under Options turn over. `--seconds N` closes the window after N seconds by a timer of the
//! host; `--background` (or `MDSHARED_BACKGROUND=1`) opens it without taking the keyboard or
//! coming in front, for a smoke run on a machine somebody is working at.

use std::time::Duration;

use mdshared_ui::gfx::{Face, Painter, Rect};
use mdshared_ui::host::{self, App, Button, Config, Cx, Event};
use mdshared_ui::menu::Item;
use mdshared_ui::menu_strip::{self, MenuStrip, Outcome, TopMenu};
use mdshared_ui::submenu::Node;
use mdshared_ui::theme::{DARK, LIGHT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cmd {
    NewScan,
    Open,
    Exit,
    Settings,
    /// A row that only opens a submenu; never chosen.
    Submenu,
    Names,
    Cushions,
    Units(u8),
    ScanOnPick,
    Restart,
    About,
    Updates,
}

/// The names of the units under Options, Sizes in.
const UNITS: [&str; 4] = ["&Best fit", "&KB", "&MB", "&GB"];

struct Demo {
    strip: MenuStrip<Cmd>,
    dark: bool,
    names: bool,
    cushions: bool,
    scan_on_pick: bool,
    unit: u8,
    last: String,
    pointer: (f32, f32),
    seconds: Option<u64>,
}

impl Demo {
    fn file() -> TopMenu<Cmd> {
        TopMenu::new(
            "&File",
            vec![
                Item::new(Cmd::NewScan, "&New Scan").hint("Ctrl+N").into(),
                Item::new(Cmd::Open, "&Open Folder...")
                    .hint("Ctrl+O")
                    .into(),
                Item::new(Cmd::Exit, "E&xit").hint("Alt+F4").sep().into(),
            ],
        )
    }

    /// Options, with the ticks as they stand now.
    fn options(&self) -> TopMenu<Cmd> {
        let units = UNITS
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let id = Cmd::Units(i as u8);
                Node::new(Item::new(id, *name).checked(self.unit == i as u8))
            })
            .collect();
        TopMenu::new(
            "&Options",
            vec![
                Node::new(
                    Item::new(Cmd::Settings, "&Settings...")
                        .hint("Ctrl+Shift+S")
                        .checked(false),
                ),
                Node::submenu(
                    Item::new(Cmd::Submenu, "&Map").checked(false).sep(),
                    vec![
                        Node::new(
                            Item::new(Cmd::Names, "Folder and File &Names")
                                .hint("Ctrl+Shift+N")
                                .checked(self.names),
                        ),
                        Node::new(
                            Item::new(Cmd::Cushions, "&Cushion Shading").checked(self.cushions),
                        ),
                    ],
                ),
                Node::submenu(Item::new(Cmd::Submenu, "Si&zes in").checked(false), units),
                Node::new(
                    Item::new(Cmd::ScanOnPick, "Scan as Soon as a &Drive Is Picked")
                        .checked(self.scan_on_pick),
                ),
                Node::new(
                    Item::new(Cmd::Restart, "&Restart as Administrator")
                        .checked(false)
                        .enabled(false)
                        .sep(),
                ),
            ],
        )
    }

    fn help() -> TopMenu<Cmd> {
        TopMenu::new(
            "&Help",
            vec![
                Item::new(Cmd::About, "&About").into(),
                Item::new(Cmd::Updates, "Check for &Updates").into(),
            ],
        )
    }

    /// Acts on what the strip answered: runs a chosen command, and draws again.
    fn act(&mut self, cx: &mut Cx<'_, ()>, out: Outcome<Cmd>) {
        match out {
            Outcome::Ignored | Outcome::Nothing => return,
            Outcome::Chosen(cmd) => {
                match cmd {
                    Cmd::Exit => cx.exit(),
                    Cmd::Names => self.names = !self.names,
                    Cmd::Cushions => self.cushions = !self.cushions,
                    Cmd::ScanOnPick => self.scan_on_pick = !self.scan_on_pick,
                    Cmd::Units(i) => self.unit = i,
                    _ => {}
                }
                // The ticks changed: Options is made again from the state.
                let options = self.options();
                self.strip.set_menu(1, options);
                self.last = format!("Chosen: {cmd:?}");
                println!("{}", self.last);
            }
            Outcome::Left => println!("left the bar"),
            Outcome::Outside => println!("a press outside closed the menu"),
            Outcome::Changed => {}
        }
        cx.request_redraw_all();
    }

    /// Asks the host to wake when a submenu the pointer rests on is due.
    fn wake(&self, cx: &mut Cx<'_, ()>) {
        if let Some(due) = self.strip.deadline() {
            cx.wake_at(due);
        }
    }
}

impl App for Demo {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        if let Some(s) = self.seconds {
            cx.timer_at("close", cx.now() + Duration::from_secs(s));
        }
        println!("start: background {}", cx.background());
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, ()>, name: &str) {
        if name == "close" {
            println!("{} seconds are up, closing", self.seconds.unwrap_or(0));
            cx.exit();
        }
    }

    fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        // Each arm answers whether what is drawn changed.
        let redraw = match event {
            Event::CloseRequested => {
                cx.exit();
                false
            }
            Event::Theme { dark } => {
                self.dark = dark;
                true
            }
            Event::PointerMove { x, y } => {
                self.pointer = (x, y);
                // The strip first: while a menu is open nothing under it is lit.
                self.strip.route_pointer(x, y, cx.now()).changed
            }
            Event::PointerLeave => self.strip.pointer_left(),
            Event::Press {
                x,
                y,
                button: Button::Left,
                ..
            } => {
                let out = self.strip.press(x, y);
                self.act(cx, out);
                false
            }
            Event::Wheel { dy, .. } => {
                let (x, y) = self.pointer;
                self.strip.route_wheel(x, y, dy).changed
            }
            // Every change of the modifiers: this is how the strip hears of Alt.
            Event::Modifiers(mods) => {
                let out = self.strip.modifiers(mods);
                self.act(cx, out);
                false
            }
            // Every key, also while the strip is idle (Alt+letter, F10).
            Event::Key(k) => {
                if let Some(name) = k.name {
                    let out = self.strip.key(&name, k.mods);
                    self.act(cx, out);
                }
                false
            }
            // Alt+Tab took the keyboard: the release of Alt never comes.
            Event::Focus(false) => self.strip.close(),
            Event::Wake(now) => self.strip.tick(now),
            _ => false,
        };
        if redraw {
            cx.request_redraw_all();
        }
        self.wake(cx);
    }

    fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, _: Rect) {
        let pal = if self.dark { DARK } else { LIGHT };
        let (w, h) = cx.size();
        let window = Rect::new(0.0, 0.0, w, h);
        p.fill(window, pal.page);
        let bar = Rect::new(0.0, 0.0, w, menu_strip::HEIGHT);
        p.fill(bar, pal.bar);
        self.strip.set_high_contrast(cx.high_contrast());
        self.strip.layout(p, bar);
        menu_strip::draw_bar(p, &pal, &self.strip);

        let lines = [
            "Alt or F10 lights the bar. Alt+F, Alt+O, Alt+H open a menu.",
            "Left and Right move between menus, Up and Down inside one.",
            "Right opens a submenu, Left closes it. Enter chooses. Escape goes back.",
            "With a menu open, move the pointer along the bar.",
        ];
        for (i, line) in lines.iter().enumerate() {
            let y = 80.0 + 22.0 * i as f32;
            p.text(Face::Ui, 13.0, 24.0, y, line, pal.muted, w - 48.0);
        }
        let state = if self.strip.open().is_some() {
            "a menu is open"
        } else if self.strip.is_active() {
            "the bar has the keyboard"
        } else {
            "idle"
        };
        p.text(Face::Ui, 13.0, 24.0, 190.0, state, pal.text, w - 48.0);
        p.text(Face::Ui, 13.0, 24.0, 212.0, &self.last, pal.text, w - 48.0);
        // The menus last, over everything.
        menu_strip::draw_menus(p, &pal, &mut self.strip, window);
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (mut seconds, mut dark, mut background) = (None, false, false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--seconds" => seconds = args.next().and_then(|s| s.parse().ok()),
            "--dark" => dark = true,
            "--background" => background = true,
            _ => {}
        }
    }
    let mut demo = Demo {
        strip: MenuStrip::new(Vec::new()),
        dark,
        names: true,
        cushions: true,
        scan_on_pick: false,
        unit: 0,
        last: "Nothing chosen yet.".to_string(),
        pointer: (0.0, 0.0),
        seconds,
    };
    demo.strip = MenuStrip::new(vec![Demo::file(), demo.options(), Demo::help()]);
    let mut config = Config::new("mdshared-ui menu strip")
        .size(720.0, 460.0)
        .min_size(420.0, 320.0)
        .background_from_env();
    if background {
        config = config.background(true);
    }
    if let Err(e) = host::run(config, demo) {
        eprintln!("menu_strip: {e}");
        std::process::exit(1);
    }
}

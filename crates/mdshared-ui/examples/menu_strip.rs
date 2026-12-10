//! A menu bar inside the window: File, Options and Help, with ticks, shortcut texts, a greyed
//! item and submenus, usable by the keyboard alone.
//!
//! `cargo run -p mdshared-ui --features host --example menu_strip [-- --seconds N --dark
//! --background --joined --frosted]`
//!
//! Options has two ticks for the look: "Joined to the Bar" draws the open title as a tab of
//! its menu ([`MenuStrip::joined`]), and "Frosted" gives the menus a frosted fill
//! ([`mdshared_ui::menu::Glass`]) through which the rows and the coloured blocks of the window
//! show, blurred. `--joined` and `--frosted` start with them on. A right click anywhere opens
//! a context menu with a submenu, frosted too when the tick is on.
//!
//! Alt (or F10) lights the bar, Alt+F, Alt+O and Alt+H open a menu, the arrows move, Enter
//! chooses, Escape goes back a level. With a menu open, moving the pointer along the bar
//! switches menus. Each chosen command is printed and shown in the window; the three ticks
//! under Options turn over. `--seconds N` closes the window after N seconds by a timer of the
//! host; `--background` (or `MDSHARED_BACKGROUND=1`) opens it without taking the keyboard or
//! coming in front, for a smoke run on a machine somebody is working at.

use std::time::Duration;

use mdshared_ui::gfx::{Face, Painter, Rect, rgb};
use mdshared_ui::host::{self, App, Button, Config, Cx, Event};
use mdshared_ui::menu::{Glass, Item, Look};
use mdshared_ui::menu_strip::{self, MenuStrip, Outcome, TopMenu};
use mdshared_ui::submenu::{self, Cascade, Node};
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
    /// The open title is drawn as a tab of its menu.
    Joined,
    /// The menus are frosted.
    Frosted,
    /// A row of the right-click menu.
    Context(u8),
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
    joined: bool,
    frosted: bool,
    /// The right-click menu, while it is open.
    context: Option<Cascade<Cmd>>,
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
                    Item::new(Cmd::Joined, "&Joined to the Bar")
                        .checked(self.joined)
                        .sep(),
                ),
                Node::new(Item::new(Cmd::Frosted, "&Frosted").checked(self.frosted)),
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

    /// The look of every menu: the rounded one, frosted when the tick is on.
    fn look(&self) -> Look {
        let mut look = Look::ROUNDED;
        if self.frosted {
            look.glass = Some(Glass::DEFAULT);
        }
        look
    }

    /// The bar, made from the state: its menus, their look and whether it is joined.
    fn bar(&self) -> MenuStrip<Cmd> {
        MenuStrip::new(vec![Demo::file(), self.options(), Demo::help()])
            .with_menu_look(self.look())
            .joined(self.joined)
    }

    /// The right-click menu at `x`, `y`.
    fn context_at(&self, x: f32, y: f32) -> Cascade<Cmd> {
        let row = |i: u8, label: &str| Item::new(Cmd::Context(i), label);
        let sort = vec![
            Node::new(row(10, "By &Name").checked(true)),
            Node::new(row(11, "By &Size").checked(false)),
            Node::new(row(12, "By &Date Modified").checked(false)),
        ];
        let nodes = vec![
            Node::new(row(0, "&Open").hint("Enter")),
            Node::new(row(1, "Open in &Explorer").hint("Ctrl+E")),
            Node::submenu(row(2, "&Sort By").sep(), sort),
            Node::new(row(3, "&Copy Path").hint("Ctrl+Shift+C")),
            Node::new(row(4, "P&roperties").hint("Alt+Enter").sep()),
        ];
        Cascade::at(nodes, x, y)
            .with_look(self.look())
            .access_keys(true)
    }

    /// Runs a chosen command and writes it in the window.
    fn run(&mut self, cx: &mut Cx<'_, ()>, cmd: Cmd) {
        match cmd {
            Cmd::Exit => cx.exit(),
            Cmd::Names => self.names = !self.names,
            Cmd::Cushions => self.cushions = !self.cushions,
            Cmd::ScanOnPick => self.scan_on_pick = !self.scan_on_pick,
            Cmd::Units(i) => self.unit = i,
            Cmd::Joined => self.joined = !self.joined,
            Cmd::Frosted => self.frosted = !self.frosted,
            _ => {}
        }
        self.last = format!("Chosen: {cmd:?}");
        println!("{}", self.last);
    }

    /// Acts on what the right-click menu answered.
    fn act_context(&mut self, cx: &mut Cx<'_, ()>, out: submenu::Outcome<Cmd>) {
        match out {
            submenu::Outcome::Nothing | submenu::Outcome::Ignored => return,
            submenu::Outcome::Chosen(cmd) => {
                self.run(cx, cmd);
                self.context = None;
            }
            submenu::Outcome::Close | submenu::Outcome::Outside => self.context = None,
            submenu::Outcome::Changed => {}
        }
        cx.request_redraw_all();
    }

    /// Acts on what the strip answered: runs a chosen command, and draws again.
    fn act(&mut self, cx: &mut Cx<'_, ()>, out: Outcome<Cmd>) {
        match out {
            Outcome::Ignored | Outcome::Nothing => return,
            Outcome::Chosen(cmd) => {
                self.run(cx, cmd);
                if matches!(cmd, Cmd::Joined | Cmd::Frosted) {
                    // The look changed: the bar is made again, closed.
                    self.strip = self.bar();
                } else {
                    // The ticks changed: Options is made again from the state.
                    let options = self.options();
                    self.strip.set_menu(1, options);
                    // The line that names the command is drawn under a menu that may have
                    // stayed open: a frosted one takes a new copy of what is under it.
                    self.strip.under_changed();
                }
            }
            Outcome::Left => println!("left the bar"),
            Outcome::Outside => println!("a press outside closed the menu"),
            Outcome::Changed => {}
        }
        cx.request_redraw_all();
    }

    /// Asks the host to wake when a submenu the pointer rests on is due.
    fn wake(&self, cx: &mut Cx<'_, ()>) {
        let context = self.context.as_ref().and_then(Cascade::deadline);
        if let Some(due) = self.strip.deadline().or(context) {
            cx.wake_at(due);
        }
    }

    /// The window's content: rows of text and a mosaic of coloured blocks, for the frosted
    /// menus to stand over.
    fn content(&self, p: &mut Painter, pal: &mdshared_ui::theme::Palette, w: f32) {
        let rows = [
            ("Windows", "31.4 GB"),
            ("Program Files", "24.9 GB"),
            ("Users\\Public\\Videos", "18.2 GB"),
            ("Users\\Public\\Documents", "9.7 GB"),
            ("ProgramData", "6.1 GB"),
            ("Recovery", "2.8 GB"),
            ("pagefile.sys", "2.4 GB"),
        ];
        for (i, (name, size)) in rows.iter().enumerate() {
            let y = 250.0 + 26.0 * i as f32;
            p.text(Face::Ui, 13.5, 24.0, y, name, pal.text, 200.0);
            p.text_right(Face::Ui, 13.0, 300.0, y, size, pal.muted);
        }
        let blocks = [
            (0.0, 0.0, 120.0, 150.0, 0xE8457A),
            (124.0, 0.0, 80.0, 90.0, 0x2C7C84),
            (124.0, 94.0, 80.0, 56.0, 0xF2B134),
            (0.0, 154.0, 76.0, 110.0, 0x4A7BE0),
            (80.0, 154.0, 124.0, 66.0, 0x7C4DD6),
            (80.0, 224.0, 124.0, 40.0, 0x38A860),
        ];
        let x0 = (w - 230.0).max(330.0);
        for (x, y, bw, bh, c) in blocks {
            p.rbox(Rect::new(x0 + x, 60.0 + y, bw, bh), 3.0, rgb(c));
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
                // A menu first: while one is open nothing under it is lit.
                match &mut self.context {
                    Some(c) => c.pointer(x, y, cx.now()),
                    None => self.strip.route_pointer(x, y, cx.now()).changed,
                }
            }
            Event::PointerLeave => self.strip.pointer_left(),
            Event::Press {
                x,
                y,
                button: Button::Left,
                ..
            } => {
                if let Some(c) = &mut self.context {
                    let out = c.click(x, y);
                    self.act_context(cx, out);
                } else {
                    let out = self.strip.press(x, y);
                    self.act(cx, out);
                }
                false
            }
            Event::Press {
                x,
                y,
                button: Button::Right,
                ..
            } => {
                self.strip.close();
                self.context = Some(self.context_at(x, y));
                true
            }
            Event::Wheel { dy, .. } => {
                let (x, y) = self.pointer;
                match &mut self.context {
                    Some(c) => c.wheel(x, y, dy),
                    None => self.strip.route_wheel(x, y, dy).changed,
                }
            }
            // Every change of the modifiers: this is how the strip hears of Alt.
            Event::Modifiers(mods) => {
                let out = self.strip.modifiers(mods);
                self.act(cx, out);
                false
            }
            // Every key, also while the strip is idle (Alt+letter, F10).
            Event::Key(k) => {
                if let (Some(name), Some(c)) = (&k.name, &mut self.context) {
                    let out = c.key(name);
                    self.act_context(cx, out);
                } else if let Some(name) = k.name {
                    let out = self.strip.key(&name, k.mods);
                    self.act(cx, out);
                }
                false
            }
            // Alt+Tab took the keyboard: the release of Alt never comes.
            Event::Focus(false) => self.context.take().is_some() | self.strip.close(),
            Event::Wake(now) => {
                let context = self.context.as_mut().is_some_and(|c| c.tick(now));
                self.strip.tick(now) | context
            }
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

        self.content(p, &pal, w);
        let lines = [
            "Alt or F10 lights the bar. Alt+F, Alt+O, Alt+H open a menu.",
            "Left and Right move between menus, Up and Down inside one.",
            "Right opens a submenu, Left closes it. Enter chooses. Escape goes back.",
            "With a menu open, move the pointer along the bar. A right click opens a menu.",
        ];
        for (i, line) in lines.iter().enumerate() {
            let y = 80.0 + 22.0 * i as f32;
            p.text(
                Face::Ui,
                13.0,
                24.0,
                y,
                line,
                pal.muted,
                (w - 290.0).max(300.0),
            );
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
        // The menus last, over everything. Nothing under them changes between two draws
        // but what `act` already told the strip of, so a frosted menu keeps its copy.
        menu_strip::draw_menus(p, &pal, &mut self.strip, window);
        if let Some(c) = &mut self.context {
            c.set_high_contrast(cx.high_contrast());
            c.draw_in(p, &pal, window);
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (mut seconds, mut dark, mut background) = (None, false, false);
    let (mut joined, mut frosted) = (false, false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--seconds" => seconds = args.next().and_then(|s| s.parse().ok()),
            "--dark" => dark = true,
            "--background" => background = true,
            "--joined" => joined = true,
            "--frosted" => frosted = true,
            _ => {}
        }
    }
    let mut demo = Demo {
        strip: MenuStrip::new(Vec::new()),
        dark,
        names: true,
        cushions: true,
        scan_on_pick: false,
        joined,
        frosted,
        context: None,
        unit: 0,
        last: "Nothing chosen yet.".to_string(),
        pointer: (0.0, 0.0),
        seconds,
    };
    demo.strip = demo.bar();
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

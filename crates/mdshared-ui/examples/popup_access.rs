//! The accessibility nodes of the toolkit's popups, in one window, for a UI Automation client to
//! drive (roadmap TK-5): `cargo run --release -p mdshared-ui --features host,a11y --example
//! popup_access [-- --seconds N]`, probed by `tests/uia/popup_access.ps1`.
//!
//! Five owners in a row and a button behind them: "Actions" (a menu button that opens a
//! `Cascade` with a heading, a check, two radios, a disabled row, a submenu and a lazy row),
//! "Sort" (a `Dropdown`), "Font" (a `ComboBox`), "Palette" (a `Palette`, also Ctrl+K) and
//! "Behind", which counts its presses. The menu and the palette cover the page, so they
//! `hide_behind` themselves; the two lists are anchored to their fields and leave the page usable.
//!
//! The window answers a request from a reader or a client the way the toolkit's documentation
//! says (the "Popups" section of the `a11y` module) and prints what it did, one line each:
//! `a11y request ..`, `refused ..`, `chosen N`, `sort changed I`, `font committed TEXT`,
//! `palette chosen ID`, `behind pressed N`, `closed`. When a popup closes the frame ends with
//! the popup's owner as the focus, which the toolkit leaves to the application. It has little pointer handling of its own
//! (a press on an owner opens it); the keys and the requests drive it. With `MDSHARED_BACKGROUND=1`
//! the window is kept in the background (`Config::background_from_env`).

use std::time::{Duration, Instant};

use mdshared_ui::a11y::{self, Request};
use mdshared_ui::combo::{self, ComboBox};
use mdshared_ui::dropdown::{self, Dropdown};
use mdshared_ui::gfx::{Face, Painter, Rect};
use mdshared_ui::host::{self, App, Button, Config, Cx, Event};
use mdshared_ui::keys::{KeyName, Mods};
use mdshared_ui::menu::Item;
use mdshared_ui::palette::{self, Entry, Palette};
use mdshared_ui::submenu::{Cascade, MarkedNode, Outcome};
use mdshared_ui::theme::{LIGHT, Palette as Colors};

const ACTIONS: Rect = Rect::new(24.0, 48.0, 120.0, 32.0);
const SORT: Rect = Rect::new(160.0, 48.0, 160.0, dropdown::DROPDOWN_H);
const FONT: Rect = Rect::new(336.0, 48.0, 200.0, 32.0);
const PALETTE: Rect = Rect::new(552.0, 48.0, 120.0, 32.0);
const BEHIND: Rect = Rect::new(24.0, 140.0, 160.0, 32.0);
const NONE: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
    control: false,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Open {
    None,
    Menu,
    Sort,
    Font,
    Palette,
}

struct Demo {
    pal: Colors,
    open: Open,
    /// The last popup that was open: when none is, the keyboard goes back to its owner, as it
    /// does for the mouse.
    last: Open,
    menu: Cascade<u8>,
    sort: Dropdown<u8>,
    font: ComboBox,
    palette: Palette,
    behind: u32,
    until: Option<Instant>,
    seconds: Option<u64>,
}

fn menu() -> Cascade<u8> {
    Cascade::new_marked(
        vec![
            MarkedNode::new(Item::new(0, "View").heading()),
            MarkedNode::new(Item::new(1, "&Word wrap").checked(true).hint("Alt+Z")),
            MarkedNode::new(Item::new(2, "Small").radio(false)),
            MarkedNode::new(Item::new(3, "Large").radio(true)),
            MarkedNode::new(Item::new(4, "Export").enabled(false)),
            MarkedNode::submenu(
                Item::new(5, "Open recent"),
                vec![
                    MarkedNode::new(Item::new(50, "a.md")),
                    MarkedNode::new(Item::new(51, "b.md")),
                ],
            ),
            MarkedNode::lazy(Item::new(6, "Accounts"), "Loading"),
            MarkedNode::new(Item::new(7, "Quit")),
        ],
        ACTIONS,
    )
    .access_keys(true)
}

fn commands() -> Palette {
    let mut p = Palette::new();
    p.set_placeholder("Search commands");
    p.set_groups(vec![(1, "Pages".into()), (2, "Settings".into())]);
    p.set_entries(vec![
        Entry::new(1, "Programs").group(1).hint("Ctrl+1"),
        Entry::new(2, "Leftovers").group(1).hint("Ctrl+2"),
        Entry::new(3, "Appearance").group(2).hint("Settings"),
        Entry::new(4, "Reset").group(2).enabled(false),
    ]);
    p
}

impl Demo {
    fn close(&mut self, cx: &mut Cx<'_, ()>) {
        if self.open != Open::None {
            self.open = Open::None;
            self.sort.close();
            self.font.close();
            println!("closed");
            cx.request_redraw_all();
        }
    }

    fn open_menu(&mut self, cx: &mut Cx<'_, ()>, which: Open) {
        self.close(cx);
        match which {
            Open::Menu => self.menu = menu(),
            Open::Sort => {
                self.sort.open_menu(SORT);
            }
            Open::Font => {
                self.font.open(FONT);
            }
            Open::Palette => self.palette.open(""),
            Open::None => {}
        }
        self.open = which;
        self.last = which;
        cx.request_redraw_all();
    }

    fn owner_at(x: f32, y: f32) -> Option<Open> {
        [
            (ACTIONS, Open::Menu),
            (SORT, Open::Sort),
            (FONT, Open::Font),
            (PALETTE, Open::Palette),
        ]
        .into_iter()
        .find(|(r, _)| r.contains(x, y))
        .map(|(_, o)| o)
    }

    fn cascade_outcome(&mut self, cx: &mut Cx<'_, ()>, o: Outcome<u8>) {
        match o {
            Outcome::Chosen(id) => {
                println!("chosen {id}");
                self.close(cx);
            }
            Outcome::Close | Outcome::Outside => self.close(cx),
            _ => cx.request_redraw_all(),
        }
    }

    fn palette_outcome(&mut self, cx: &mut Cx<'_, ()>, o: palette::Outcome) {
        match o {
            palette::Outcome::Chosen(id) => {
                println!("palette chosen {id}");
                self.close(cx);
            }
            palette::Outcome::Submitted => {
                println!("palette submitted {:?}", self.palette.query());
                self.close(cx);
            }
            palette::Outcome::Closed => self.close(cx),
            _ => cx.request_redraw_all(),
        }
    }

    fn sort_outcome(&mut self, cx: &mut Cx<'_, ()>, o: dropdown::Outcome) {
        match o {
            dropdown::Outcome::Changed(i) => {
                println!("sort changed {i}");
                self.open = Open::None;
                println!("closed");
            }
            dropdown::Outcome::Closed => {
                self.open = Open::None;
                println!("closed");
            }
            _ => {}
        }
        cx.request_redraw_all();
    }

    fn font_outcome(&mut self, cx: &mut Cx<'_, ()>, o: combo::Outcome) {
        match o {
            combo::Outcome::Committed => {
                println!("font committed {}", self.font.text());
                self.open = Open::None;
                println!("closed");
            }
            combo::Outcome::Closed => {
                self.open = Open::None;
                println!("closed");
            }
            _ => {}
        }
        cx.request_redraw_all();
    }

    /// A key while a popup is open.
    fn key(&mut self, cx: &mut Cx<'_, ()>, name: &KeyName, mods: Mods, text: Option<&str>) {
        match self.open {
            Open::Menu => {
                let o = self.menu.key(name);
                self.cascade_outcome(cx, o);
            }
            Open::Sort => {
                let o = self.sort.key(SORT, name, mods);
                self.sort_outcome(cx, o);
            }
            Open::Font => {
                let o = self.font.key(FONT, name, mods, text, false);
                self.font_outcome(cx, o);
            }
            Open::Palette => {
                let o = self.palette.key(name, mods, text);
                self.palette_outcome(cx, o);
            }
            Open::None => {}
        }
    }

    /// A request for a node of the open popup: the documented answers.
    fn row_request(&mut self, cx: &mut Cx<'_, ()>, req: &Request) {
        let node = req.node();
        match self.open {
            Open::Menu => {
                let Some((level, row)) = a11y::cascade_row("ActionsMenu", &self.menu, node) else {
                    return;
                };
                if !self.menu.highlight(level, row) {
                    return;
                }
                let o = match req {
                    Request::Click(_) => self.menu.key(&KeyName::Enter),
                    Request::Expand(_) => self.menu.key(&KeyName::Right),
                    _ => Outcome::Changed,
                };
                self.cascade_outcome(cx, o);
            }
            Open::Sort => {
                let Some(i) = a11y::key_of("SortList", self.sort.len(), node) else {
                    return;
                };
                if let Some(m) = self.sort.menu_mut() {
                    m.highlight(i);
                }
                if matches!(req, Request::Click(_)) {
                    let o = self.sort.key(SORT, &KeyName::Enter, NONE);
                    self.sort_outcome(cx, o);
                }
            }
            Open::Font => {
                let Some(k) = a11y::key_of("FontList", self.font.suggestions().len(), node) else {
                    return;
                };
                let Some(pos) = self.font.shown().iter().position(|&s| s == k) else {
                    return;
                };
                if let Some(m) = self.font.menu_mut() {
                    m.highlight(pos);
                }
                if matches!(req, Request::Click(_)) {
                    let o = self.font.key(FONT, &KeyName::Enter, NONE, None, false);
                    self.font_outcome(cx, o);
                }
            }
            Open::Palette => {
                if node == a11y::id("PaletteMessage") {
                    let o = self.palette.key(&KeyName::Enter, NONE, None);
                    self.palette_outcome(cx, o);
                    return;
                }
                let Some(entry) = a11y::palette_entry("Palette", &self.palette, node) else {
                    return;
                };
                let Some(pos) = self.palette.listed_ids().iter().position(|&e| e == entry) else {
                    return;
                };
                if self.palette.select(pos) && matches!(req, Request::Click(_)) {
                    let o = self.palette.key(&KeyName::Enter, NONE, None);
                    self.palette_outcome(cx, o);
                }
            }
            Open::None => {}
        }
        cx.request_redraw_all();
    }

    fn action(&mut self, cx: &mut Cx<'_, ()>, req: Request) {
        println!("a11y request {req:?}");
        // A node behind the popup, or one that is not in the tree, is not acted on.
        if !cx.accessibility_accepts(req.node()) {
            println!("refused {:?}", req.node());
            return;
        }
        let owners = [
            ("Actions", Open::Menu),
            ("Sort", Open::Sort),
            ("Font", Open::Font),
            ("PaletteButton", Open::Palette),
        ];
        for (author, which) in owners {
            if req.node() != a11y::id(author) {
                continue;
            }
            match req {
                Request::Click(_) | Request::Expand(_) if self.open != which => {
                    self.open_menu(cx, which);
                }
                Request::Collapse(_) if self.open == which => self.close(cx),
                Request::SetValue(_, ref text) if which == Open::Font => {
                    self.font.set_text(text);
                    self.font.edited(FONT);
                    if self.font.is_open() {
                        self.open = Open::Font;
                    }
                    cx.request_redraw_all();
                }
                _ => {}
            }
            return;
        }
        if req.node() == a11y::id("Behind") {
            if matches!(req, Request::Click(_)) {
                self.behind += 1;
                println!("behind pressed {}", self.behind);
                cx.request_redraw_all();
            }
            return;
        }
        self.row_request(cx, &req);
    }

    fn button(p: &mut Painter, pal: &Colors, r: Rect, label: &str) {
        p.rbox(r, 4.0, pal.bar);
        p.text_center(Face::Ui, 14.0, r, label, pal.text);
    }
}

impl App for Demo {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        if let Some(s) = self.seconds {
            let t = cx.now() + Duration::from_secs(s);
            self.until = Some(t);
            cx.wake_at(t);
        }
    }

    fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        match event {
            Event::Press {
                x,
                y,
                button: Button::Left,
                ..
            } if self.open == Open::None => {
                if let Some(which) = Self::owner_at(x, y) {
                    self.open_menu(cx, which);
                } else if BEHIND.contains(x, y) {
                    self.behind += 1;
                    println!("behind pressed {}", self.behind);
                    cx.request_redraw_all();
                }
            }
            Event::Key(k) => {
                let Some(name) = k.name else { return };
                if name == KeyName::Char('k') && k.mods.ctrl {
                    self.open_menu(cx, Open::Palette);
                } else if self.open != Open::None {
                    self.key(cx, &name, k.mods, k.text.as_deref());
                }
            }
            Event::Wake(now) => {
                if self.until.is_some_and(|u| u <= now) {
                    println!("seconds are up, closing");
                    cx.exit();
                }
            }
            Event::CloseRequested => cx.exit(),
            Event::Focus(_) => cx.request_redraw_all(),
            Event::Action(req) => self.action(cx, a11y::request(req)),
            _ => {}
        }
    }

    fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, _damage: Rect) {
        let pal = self.pal;
        let (w, h) = cx.size();
        let all = Rect::new(0.0, 0.0, w, h);
        p.fill(all, pal.page);
        Self::button(p, &pal, ACTIONS, "Actions");
        dropdown::draw_dropdown(p, &pal, SORT, &self.sort, dropdown::Look::default());
        combo::draw_combo(p, &pal, FONT, &mut self.font, combo::Look::default(), false);
        Self::button(p, &pal, PALETTE, "Palette");
        Self::button(p, &pal, BEHIND, &format!("Behind: {}", self.behind));
        match self.open {
            Open::Menu => self.menu.draw_in(p, &pal, all),
            Open::Sort => dropdown::draw_dropdown_menu(p, &pal, &mut self.sort, all),
            Open::Font => combo::draw_combo_menu(p, &pal, &mut self.font, all),
            Open::Palette => self.palette.draw(p, &pal, all, 0.0, false),
            Open::None => {}
        }
    }

    fn accessibility(&mut self, cx: &mut Cx<'_, ()>, tree: &mut a11y::Tree) -> accesskit::NodeId {
        let open = self.open;
        let owner = |a: &str| a11y::id(a);
        let (actions, sort, font, pal_button, behind) = (
            owner("Actions"),
            owner("Sort"),
            owner("Font"),
            owner("PaletteButton"),
            owner("Behind"),
        );
        tree.add(
            actions,
            a11y::menu_button("Actions", "Actions", ACTIONS, open == Open::Menu, false),
        );
        tree.add(
            sort,
            a11y::combo_box(
                "Sort",
                "Sort",
                SORT,
                self.sort.selected_label(),
                open == Open::Sort,
            ),
        );
        tree.add(
            font,
            a11y::editable_combo_box("Font", "Font", FONT, self.font.text(), open == Open::Font),
        );
        tree.add(
            pal_button,
            a11y::button("Palette", "PaletteButton", PALETTE, false),
        );
        tree.add(behind, a11y::button("Behind", "Behind", BEHIND, false));
        let mut kids = vec![actions, sort, font, pal_button, behind];
        let mut focus = tree.root();
        match open {
            Open::Menu => {
                let n = a11y::cascade(tree, &self.menu, "Actions menu", "ActionsMenu");
                // The menu's owner stays reachable, so that Collapse on it can close the menu:
                // it goes in a group with the menu, and the group is what everything else is
                // hidden behind.
                let front = a11y::id("ActionsFront");
                tree.add(
                    front,
                    a11y::group("Actions", "ActionsFront", ACTIONS, vec![actions, n.popup]),
                );
                tree.hide_behind(front);
                kids.retain(|k| *k != actions);
                kids.push(front);
                focus = n.active.or(n.field).unwrap_or(actions);
            }
            Open::Sort => {
                if let Some(n) = a11y::dropdown_list(tree, &self.sort, "Sort by", "SortList") {
                    a11y::set_controls(tree, sort, n.popup);
                    a11y::set_active_descendant(tree, sort, n.active);
                    kids.push(n.popup);
                }
                focus = sort;
            }
            Open::Font => {
                if let Some(n) = a11y::combo_list(tree, &self.font, "Fonts", "FontList") {
                    a11y::set_controls(tree, font, n.popup);
                    a11y::set_active_descendant(tree, font, n.active);
                    kids.push(n.popup);
                }
                focus = font;
            }
            Open::Palette => {
                let (w, h) = cx.size();
                self.palette.layout(Rect::new(0.0, 0.0, w, h), 0.0);
                let n = a11y::palette(tree, &self.palette, "Commands", "Palette");
                tree.hide_behind(n.popup);
                if let Some(field) = n.field {
                    a11y::set_active_descendant(tree, field, n.active);
                    focus = field;
                }
                kids.push(n.popup);
            }
            // Closed: the focus goes back to the owner of the popup that was open.
            Open::None => {
                focus = match self.last {
                    Open::Menu => actions,
                    Open::Sort => sort,
                    Open::Font => font,
                    Open::Palette => pal_button,
                    Open::None => focus,
                };
            }
        }
        tree.add(tree.root(), a11y::window(cx.title(), cx.scale(), kids));
        focus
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
    let demo = Demo {
        pal: LIGHT,
        open: Open::None,
        last: Open::None,
        menu: menu(),
        sort: Dropdown::new([(0, "Name"), (1, "Size"), (2, "Date")], 0),
        font: ComboBox::new(["Segoe UI", "Consolas", "Cascadia Code", "Arial"])
            .with_placeholder("Font"),
        palette: commands(),
        behind: 0,
        until: None,
        seconds,
    };
    let config = Config::new("mdshared-ui popup access")
        .size(720.0, 420.0)
        .app_id("mdshared-popup-access")
        .background_from_env();
    if let Err(e) = host::run(config, demo) {
        eprintln!("popup_access: {e}");
        std::process::exit(1);
    }
}

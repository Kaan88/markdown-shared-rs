//! The demonstration: two layers side by side under the toolkit's own menu and dialog.
//!
//! The left slot is a WebView2 in composition mode (the page is drawn by the system's
//! compositor into the layer; there is no child window over the frame), the right one a swap
//! chain whose picture moves by itself, with no frame of the toolkit's drawn for it. A menu
//! with its shadow and a tooltip lie across both slots, or a dialog with its scrim over the
//! whole window, in the light and the dark palette. Each slot's ground colour is its
//! content's own background and changes with the palette.
//!
//! Keys while the window has the keyboard: M the menu, D the dialog, T the palette, Escape
//! closes what is open, F6 gives the page the keyboard. In the page, F6 and Escape come back
//! through WebView2's `AcceleratorKeyPressed`: F6 takes the keyboard back to the window,
//! Escape closes what is open. The pointer over the page is forwarded to it while nothing of
//! the toolkit's is open.
//!
//! `--rounded` gives both slots corners of 14 px (`Cx::place_layer_rounded`); the pictures of
//! `--shots` are then named `layers-demo-rounded-*`.
//!
//! `--shots` runs by itself: it shows the four pictures in turn, saves what
//! Windows.Graphics.Capture sees of the window for each under `target/specimen`, then gives
//! the page the keyboard and posts F6 and Escape to it (messages in this process's own queue,
//! nothing is typed into the system), says what came back, rebuilds the layers once and exits.

use std::time::Duration;

use mdshared_ui::child_window::Id as ChildId;
use mdshared_ui::gfx::{Face, Painter, Rect, Rgb};
use mdshared_ui::host::{App, Button, Config, Cx, Event, LayerId, Presented};
use mdshared_ui::keys::KeyName;
use mdshared_ui::menu::{Item, Menu};
use mdshared_ui::overlay::{self, Bubble};
use mdshared_ui::theme::{DARK, LIGHT, Palette};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN, COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP,
    COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE, COREWEBVIEW2_MOUSE_EVENT_KIND_WHEEL,
};

use super::capture::{Capture, write_png};
use super::content::Chain;
use super::web::{self, Inbox, Note, VK_ESCAPE, VK_F6, Web};

const PAGE: &str = "<!doctype html><html><head><meta charset=utf-8><style>\
html,body{margin:0;background:#fffdf5;color:#222;font:15px Segoe UI,sans-serif}\
html{color-scheme:light}html.dark{color-scheme:dark}\
html.dark,html.dark body{background:#1e1e1e;color:#ddd}\
h1{margin:0;padding:16px 20px;background:#2d6cdf;color:#fff;font-size:22px}\
main{padding:12px 20px}input{font:inherit;padding:4px 6px;width:60%}</style></head><body>\
<h1>A WebView2 in a composition layer</h1><main><p><label>Reply: <input id=field \
placeholder='type here'></label></p><p id=said>Nothing pressed yet.</p><script>\
const post=m=>chrome.webview.postMessage(m);\
addEventListener('mousedown',e=>{said.textContent='Pressed at '+e.clientX+', '+e.clientY;\
post('mousedown '+e.clientX+','+e.clientY)});\
addEventListener('keydown',e=>post('keydown '+e.key));\
addEventListener('focus',()=>post('page focus'));addEventListener('blur',()=>post('page blur'));\
document.body.insertAdjacentHTML('beforeend','<p>'+'A mail body is long and the reader \
scrolls it. '.repeat(60)+'</p>');post('ready');</script></main></body></html>";

/// The page's background in each palette: the web slot's ground.
const PAGE_LIGHT: Rgb = [0xff, 0xfd, 0xf5];
const PAGE_DARK: Rgb = [0x1e, 0x1e, 0x1e];
/// The swap chain's background in each palette: the other slot's ground.
const CHAIN_LIGHT: Rgb = [0xe9, 0xee, 0xf6];
const CHAIN_DARK: Rgb = [0x14, 0x1a, 0x24];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Open {
    Nothing,
    Menu,
    Dialog,
}

pub struct Demo {
    shots: bool,
    software: bool,
    seconds: Option<u64>,
    dark: bool,
    open: Open,
    web_layer: Option<LayerId>,
    chain_layer: Option<LayerId>,
    web: Option<Web>,
    focus_child: Option<ChildId>,
    chain: Option<Chain>,
    inbox: Option<Inbox>,
    cap: Option<Capture>,
    ready: bool,
    tick: u32,
    step: usize,
    /// The web slot as last drawn, device px.
    web_slot: (i32, i32, i32, i32),
    web_bounds: (i32, i32, i32, i32),
    heard: Vec<u32>,
    rebuilds: usize,
    frames: u64,
    commits: u64,
    /// The radius of the slots' corners, logical px (`--rounded`): 0 for square slots.
    radius: f32,
}

impl Demo {
    pub fn new(shots: bool, software: bool, seconds: Option<u64>) -> Demo {
        Demo {
            shots,
            software,
            seconds,
            dark: false,
            open: Open::Nothing,
            web_layer: None,
            chain_layer: None,
            web: None,
            focus_child: None,
            chain: None,
            inbox: None,
            cap: None,
            ready: false,
            tick: 0,
            step: 0,
            web_slot: (0, 0, 0, 0),
            web_bounds: (0, 0, 0, 0),
            heard: Vec::new(),
            rebuilds: 0,
            frames: 0,
            commits: 0,
            radius: 0.0,
        }
    }

    /// Both slots with corners of `radius` logical px (`Cx::place_layer_rounded`).
    pub fn rounded(mut self, radius: f32) -> Demo {
        self.radius = radius;
        self
    }

    pub fn config(&self) -> Config {
        Config::new("layers")
            .size(1100.0, 720.0)
            .layers(true)
            .layers_software(self.software)
            .background_from_env()
    }

    /// The pictures' name part for a run with rounded slots.
    fn tag(&self) -> &'static str {
        if self.radius > 0.0 { "-rounded" } else { "" }
    }

    fn pal(&self) -> &'static Palette {
        if self.dark { &DARK } else { &LIGHT }
    }

    fn page_ground(&self) -> Rgb {
        if self.dark { PAGE_DARK } else { PAGE_LIGHT }
    }

    fn chain_ground(&self) -> Rgb {
        if self.dark { CHAIN_DARK } else { CHAIN_LIGHT }
    }

    /// The two slots, logical px, in a window of `size`.
    fn slots(size: (f32, f32)) -> (Rect, Rect) {
        let (w, h) = size;
        let half = ((w - 72.0) / 2.0).max(40.0);
        let tall = (h - 88.0).max(40.0);
        (
            Rect::new(24.0, 64.0, half, tall),
            Rect::new(48.0 + half, 64.0, half, tall),
        )
    }

    /// The swap chain's picture number `n`: its background with three bars that move.
    fn chain_picture(&self, n: u32, w: u32, h: u32) -> Vec<u32> {
        let px = |c: Rgb| {
            0xff00_0000 | (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2])
        };
        let mut out = vec![px(self.chain_ground()); (w * h) as usize];
        let bars: [(u32, Rgb); 3] = [
            (3, [0x2d, 0x6c, 0xdf]),
            (5, [0x1f, 0x9d, 0x55]),
            (8, [0xd9, 0x53, 0x4f]),
        ];
        for (i, (speed, c)) in bars.iter().enumerate() {
            let x0 = (n * speed) % w.saturating_sub(48).max(1);
            let y0 = 40 + i as u32 * 90;
            for y in y0..(y0 + 60).min(h) {
                let row = (y * w) as usize;
                out[row + x0 as usize..row + (x0 + 48).min(w) as usize].fill(px(*c));
            }
        }
        out
    }

    /// Gives both layers their content, at the start and after a rebuild.
    fn attach(&mut self, cx: &mut Cx<'_, ()>) {
        let size = cx.size();
        let s = cx.scale();
        let (_, right) = Self::slots(size);
        if let Some(layer) = self.chain_layer {
            let (w, h) = ((right.w * s).ceil() as u32, (right.h * s).ceil() as u32);
            let made = cx
                .layer_target(layer)
                .map_err(|e| e.to_string())
                .and_then(|t| Chain::attach(&t, w, h).map_err(|e| e.to_string()));
            match made {
                Ok(chain) => {
                    let picture = self.chain_picture(self.tick, w, h);
                    for _ in 0..2 {
                        let _ = chain.show(&picture);
                    }
                    self.chain = Some(chain);
                }
                Err(e) => println!("DEMO swap chain: {e}"),
            }
        }
        if let (Some(layer), Some(web)) = (self.web_layer, self.web.as_ref()) {
            match cx.layer_target(layer) {
                Ok(target) => {
                    if let Err(e) = web.attach(&target) {
                        println!("DEMO web view: {e}");
                    }
                }
                Err(e) => println!("DEMO web view target: {e}"),
            }
        }
        if let Err(e) = cx.commit_layers() {
            println!("DEMO commit: {e}");
        }
    }

    fn set_dark(&mut self, cx: &mut Cx<'_, ()>, dark: bool) {
        self.dark = dark;
        cx.set_dark(dark);
        if let Some(web) = &self.web {
            web.set_ground(self.page_ground());
            web.run(if dark {
                "document.documentElement.className='dark'"
            } else {
                "document.documentElement.className=''"
            });
        }
        cx.request_redraw_all();
    }

    fn set_open(&mut self, cx: &mut Cx<'_, ()>, open: Open) {
        if self.open != open {
            self.open = open;
            cx.request_redraw_all();
        }
    }

    /// What the web view's callbacks heard.
    fn read_inbox(&mut self, cx: &mut Cx<'_, ()>) {
        let Some(inbox) = self.inbox.clone() else {
            return;
        };
        for note in inbox.take() {
            match note {
                Note::Environment(env) => {
                    let parent = super::hwnd_of(cx.window());
                    web::create_controller(&env, parent, self.page_ground(), &inbox);
                }
                Note::Controller(comp) => {
                    let parent = super::hwnd_of(cx.window());
                    match Web::new(comp, parent, cx.scale(), PAGE, &inbox) {
                        Ok(web) => {
                            // The keyboard in the page is a move within the window, not the
                            // window losing it.
                            if let Some(h) = web.focus_window() {
                                let raw = super::raw_handle(h);
                                match cx.register_focus_child(raw) {
                                    Ok(id) => {
                                        println!("DEMO focus window registered: {id:?}");
                                        self.focus_child = Some(id);
                                    }
                                    Err(e) => println!("DEMO focus window not registered: {e:?}"),
                                }
                            } else {
                                println!("DEMO the controller has no focus window");
                            }
                            self.web = Some(web);
                            self.attach_web(cx);
                            cx.request_redraw_all();
                        }
                        Err(e) => println!("DEMO web view: {e}"),
                    }
                }
                Note::Error(e) => println!("DEMO web view: {e}"),
                Note::Message(m) => {
                    if m == "ready" {
                        self.ready = true;
                    }
                    println!("PAGE {m}");
                }
                Note::Accelerator(key) => {
                    self.heard.push(key);
                    if key == VK_F6 {
                        let back = self.web.as_ref().is_some_and(Web::leave);
                        println!("DEMO F6 came from the page: keyboard back in the window: {back}");
                    } else {
                        println!("DEMO Escape came from the page: closing {:?}", self.open);
                        self.set_open(cx, Open::Nothing);
                    }
                }
                Note::Focus(got) => println!("DEMO controller focus: {got}"),
            }
        }
    }

    fn attach_web(&mut self, cx: &mut Cx<'_, ()>) {
        if let (Some(layer), Some(web)) = (self.web_layer, self.web.as_ref()) {
            let attached = cx
                .layer_target(layer)
                .map_err(|e| e.to_string())
                .and_then(|t| web.attach(&t).map_err(|e| e.to_string()))
                .and_then(|()| cx.commit_layers().map_err(|e| e.to_string()));
            if let Err(e) = attached {
                println!("DEMO web view not attached: {e}");
            }
        }
    }

    /// Saves the newest picture of the window as `name`. The capture keeps only a few pictures
    /// until they are read, so the waiting ones are old: they are read away first, and the
    /// picture saved is the last one that arrives in the quarter second after.
    fn save(&mut self, name: &str) {
        let mut last = None;
        let until = std::time::Instant::now() + Duration::from_millis(250);
        while std::time::Instant::now() < until {
            match self.cap.as_mut().and_then(Capture::poll) {
                Some(shot) => last = Some(shot),
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        match last {
            Some(shot) => {
                let path = super::out_dir().join(name);
                match write_png(&shot, &path) {
                    Ok(()) => println!("SHOT {}", path.display()),
                    Err(e) => println!("SHOT {name} not written: {e}"),
                }
            }
            None => println!("SHOT {name}: the capture delivered no picture"),
        }
    }

    /// One step of the `--shots` run.
    fn next_step(&mut self, cx: &mut Cx<'_, ()>) {
        let wait = Duration::from_millis(900);
        match self.step {
            0 => {
                if !self.ready && self.tick < 200 {
                    // The page has not said it is ready: wait, 8 s at most.
                    cx.timer_at("step", cx.now() + Duration::from_millis(100));
                    return;
                }
                let hwnd = super::hwnd_of(cx.window());
                let size = cx.window().inner_size();
                match Capture::new(hwnd, (size.width + 64, size.height + 64)) {
                    Ok(cap) => self.cap = Some(cap),
                    Err(e) => println!("DEMO capture failed: {e}"),
                }
                self.set_open(cx, Open::Menu);
            }
            1 => {
                self.save(&format!("layers-demo{}-light-menu.png", self.tag()));
                self.set_open(cx, Open::Dialog);
            }
            2 => {
                self.save(&format!("layers-demo{}-light-dialog.png", self.tag()));
                self.set_dark(cx, true);
                self.set_open(cx, Open::Menu);
            }
            3 => {
                self.save(&format!("layers-demo{}-dark-menu.png", self.tag()));
                self.set_open(cx, Open::Dialog);
            }
            4 => {
                self.save(&format!("layers-demo{}-dark-dialog.png", self.tag()));
                // The keyboard goes into the page; F6 is posted to the page's focus window.
                let (focused, has, posted) = self.web.as_ref().map_or((false, false, false), |w| {
                    let focused = w.focus();
                    (focused, w.has_keyboard(), w.post_key(VK_F6))
                });
                println!(
                    "FOCUS MoveFocus: {focused} | the page's focus window has the keyboard: {has} \
                     | F6 posted: {posted} | host says focused: {}",
                    cx.focused()
                );
            }
            5 => {
                let f6 = self.heard.contains(&VK_F6);
                let in_page = self.web.as_ref().is_some_and(Web::has_keyboard);
                println!(
                    "FOCUS F6 reached AcceleratorKeyPressed: {f6} | keyboard still in the page: \
                     {in_page}"
                );
                // Again for Escape, with the dialog still open.
                let (has, posted) = self.web.as_ref().map_or((false, false), |w| {
                    w.focus();
                    (w.has_keyboard(), w.post_key(VK_ESCAPE))
                });
                println!("FOCUS back in the page: {has} | Escape posted: {posted}");
            }
            6 => {
                let esc = self.heard.contains(&VK_ESCAPE);
                println!(
                    "FOCUS Escape reached AcceleratorKeyPressed: {esc} | open now: {:?}",
                    self.open
                );
                // A rebuild, as after a lost device: the content is attached again.
                if let Some(chain) = self.chain.take() {
                    chain.detach();
                }
                if let Some(web) = &self.web {
                    web.detach();
                }
                println!("REBUILD asked: {:?}", cx.rebuild_layers());
            }
            7 => {
                self.save(&format!("layers-demo{}-after-rebuild.png", self.tag()));
                println!(
                    "REBUILD LayersRebuilt events: {} | frames {} | frames that committed {}",
                    self.rebuilds, self.frames, self.commits
                );
                self.end(cx);
                return;
            }
            _ => {}
        }
        self.step += 1;
        cx.timer_at("step", cx.now() + wait);
    }

    fn end(&mut self, cx: &mut Cx<'_, ()>) {
        if let Some(mut cap) = self.cap.take() {
            cap.stop();
        }
        if let Some(id) = self.focus_child.take() {
            cx.unregister_child(id);
        }
        if let Some(web) = self.web.take() {
            web.close();
        }
        if let Some(chain) = self.chain.take() {
            chain.detach();
        }
        for layer in [self.web_layer.take(), self.chain_layer.take()]
            .into_iter()
            .flatten()
        {
            cx.remove_layer(layer);
        }
        cx.exit();
    }

    /// The pointer over the open page, in device px from the page's corner.
    fn in_page(&self, cx: &Cx<'_, ()>, x: f32, y: f32) -> Option<(i32, i32)> {
        if self.open != Open::Nothing || self.web.is_none() {
            return None;
        }
        let s = cx.scale();
        let (px, py) = ((x * s) as i32, (y * s) as i32);
        let r = self.web_slot;
        (px >= r.0 && px < r.2 && py >= r.1 && py < r.3).then_some((px - r.0, py - r.1))
    }
}

impl App for Demo {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        match (cx.create_layer(), cx.create_layer()) {
            (Ok(web), Ok(chain)) => {
                self.web_layer = Some(web);
                self.chain_layer = Some(chain);
            }
            (a, b) => {
                println!("DEMO the layers could not be made: {a:?} {b:?}");
                cx.exit();
                return;
            }
        }
        self.attach(cx);
        let inbox = Inbox::new(cx.proxy());
        web::create_environment(&inbox);
        self.inbox = Some(inbox);
        cx.timer_at("tick", cx.now() + Duration::from_millis(40));
        if self.shots {
            cx.timer_at("step", cx.now() + Duration::from_millis(1200));
            cx.timer_at("end", cx.now() + Duration::from_secs(60));
        } else if let Some(s) = self.seconds {
            cx.timer_at("end", cx.now() + Duration::from_secs(s));
        }
    }

    fn message(&mut self, cx: &mut Cx<'_, ()>, (): ()) {
        self.read_inbox(cx);
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, ()>, name: &str) {
        match name {
            "tick" => {
                // The swap chain's next picture: no frame of the toolkit's is drawn for it.
                self.tick += 1;
                if let Some(chain) = &self.chain {
                    let (w, h) = chain.size();
                    let _ = chain.show(&self.chain_picture(self.tick, w, h));
                }
                cx.timer_at("tick", cx.now() + Duration::from_millis(40));
            }
            "step" => self.next_step(cx),
            "end" => self.end(cx),
            _ => {}
        }
    }

    fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        match event {
            Event::Key(key) => match key.name {
                Some(KeyName::Char('m')) => self.set_open(cx, Open::Menu),
                Some(KeyName::Char('d')) => self.set_open(cx, Open::Dialog),
                Some(KeyName::Char('t')) => self.set_dark(cx, !self.dark),
                Some(KeyName::Escape) => self.set_open(cx, Open::Nothing),
                Some(KeyName::F(6)) => {
                    if let Some(web) = &self.web {
                        web.focus();
                    }
                }
                _ => {}
            },
            Event::Press {
                x,
                y,
                button: Button::Left,
                ..
            } => match self.in_page(cx, x, y) {
                Some((px, py)) => {
                    if let Some(web) = &self.web {
                        web.focus();
                        web.mouse(COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN, 0, px, py);
                    }
                }
                None => self.set_open(cx, Open::Nothing),
            },
            Event::Release {
                x,
                y,
                button: Button::Left,
            } => {
                if let (Some((px, py)), Some(web)) = (self.in_page(cx, x, y), &self.web) {
                    web.mouse(COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP, 0, px, py);
                }
            }
            Event::PointerMove { x, y } => {
                if let (Some((px, py)), Some(web)) = (self.in_page(cx, x, y), &self.web) {
                    web.mouse(COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE, 0, px, py);
                }
            }
            Event::Wheel { dy, .. } => {
                if self.open == Open::Nothing
                    && let Some(web) = &self.web
                {
                    // A notch is 120 to the page; the host gives 48 px for one.
                    let data = (dy / 48.0 * 120.0) as i32;
                    web.mouse(COREWEBVIEW2_MOUSE_EVENT_KIND_WHEEL, data as u32, 10, 10);
                }
            }
            Event::ChildFocus(child) => println!("DEMO Event::ChildFocus({child:?})"),
            Event::Focus(focused) => println!("DEMO Event::Focus({focused})"),
            Event::Resize { .. } | Event::Scale(_) => {
                // The swap chain is made for the slot's size: again at the new one.
                if let Some(chain) = self.chain.take() {
                    chain.detach();
                }
                self.attach(cx);
            }
            Event::LayersRebuilt => {
                self.rebuilds += 1;
                if let Some(chain) = self.chain.take() {
                    chain.detach();
                }
                self.attach(cx);
            }
            Event::CloseRequested => self.end(cx),
            _ => {}
        }
    }

    fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, _damage: Rect) {
        let pal = self.pal();
        let (w, h) = cx.size();
        let all = Rect::new(0.0, 0.0, w, h);
        p.fill(all, pal.pane);
        p.text(
            Face::Semibold,
            15.0,
            24.0,
            32.0,
            "Composition layers: a WebView2 page and a swap chain under the toolkit's menu",
            pal.text,
            w - 48.0,
        );
        let (left, right) = Self::slots((w, h));
        // Each slot's ground first, then everything that may lie over it.
        if let Some(layer) = self.web_layer {
            let _ = cx.place_layer_rounded(p, layer, left, self.page_ground(), self.radius);
            self.web_slot = p.dev_rect(left);
        }
        if let Some(layer) = self.chain_layer {
            let _ = cx.place_layer_rounded(p, layer, right, self.chain_ground(), self.radius);
        }
        match self.open {
            Open::Nothing => {}
            Open::Menu => {
                let items = vec![
                    Item::new(0u32, "Reply").hint("Ctrl+R"),
                    Item::new(1, "Reply all"),
                    Item::new(2, "Forward").sep(),
                    Item::new(3, "Move to folder"),
                    Item::new(4, "Delete").hint("Del"),
                ];
                // Across the gap between the slots, and out over the title row.
                let mut menu = Menu::new(items, left.right() - 90.0, 40.0, false);
                menu.draw_in(p, pal, all);
                let tip = Bubble::tip(
                    p,
                    "A tooltip over the swap chain",
                    Rect::new(right.x + 80.0, right.y + 220.0, 60.0, 20.0),
                    w,
                    h,
                );
                tip.draw(p, pal);
            }
            Open::Dialog => {
                p.fill_a(all, [0, 0, 0], 0.28);
                let card = overlay::dialog_card(360.0, 170.0, w, h);
                overlay::draw_dialog_card(p, pal, card);
                p.text(
                    Face::Semibold,
                    15.0,
                    card.x + 20.0,
                    card.y + 30.0,
                    "Discard draft?",
                    pal.text,
                    card.w - 40.0,
                );
                p.text(
                    Face::Ui,
                    13.0,
                    card.x + 20.0,
                    card.y + 62.0,
                    "The scrim dims both layers; the card is above them.",
                    pal.muted,
                    card.w - 40.0,
                );
            }
        }
    }

    fn presented(&mut self, cx: &mut Cx<'_, ()>, report: &Presented) {
        if let Some(f) = cx.last_layer_frame().filter(|f| f.frame == report.frame) {
            self.frames += 1;
            self.commits += u64::from(f.committed);
        }
        // The page's size and place for the controller, when the slot moved.
        if self.web_bounds != self.web_slot
            && let Some(web) = &self.web
        {
            web.set_bounds(self.web_slot);
            self.web_bounds = self.web_slot;
        }
    }
}

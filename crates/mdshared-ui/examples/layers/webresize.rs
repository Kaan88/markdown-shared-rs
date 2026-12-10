//! The web resize check (mdmail's S3): a WebView2 page painted magenta fills a slot whose right
//! and bottom edges follow the window's, and the window is resized in steps. In every picture
//! Windows.Graphics.Capture delivers of the window, is the page's right edge where the window's
//! own pixels put the slot's edge?
//!
//! The window draws a green bar 8 px right of the slot's right edge, in its own pixels. In each
//! picture the row through the bar is read: the page's last magenta pixel and the bar's first
//! green one. At rest they are 8 px apart; a picture where they are further apart shows the
//! page short of its slot (the slot's ground in the gap), nearer shows the page past it. The
//! bar's place is also read against the picture's own width (the window's size as the system
//! composed it): a bar where the width puts it is "on time", else the window's pixels in that
//! picture are of an earlier size. So each mismatched picture says which side was late.
//!
//! The steps are 9 px by 5 px, 24 smaller and 24 back, as mdmail's check takes them, made from
//! a timer every `--interval` ms (16 by default) without waiting for anything, as a live resize
//! by the border does; `--cycles N` runs the triangle N times (2 by default).
//!
//! `--bounds` says when the page is given its new size (`ICoreWebView2Controller::put_Bounds`):
//!
//! - `presented` (the default): in `App::presented`, after the host's commit (mdmail's way
//!   before the fix);
//! - `draw`: in the draw, before the frame is presented and the layers committed;
//! - `hold`: the fix. [`Sizing::next`] decides: a size that grows anything goes to the page in
//!   the draw and the frame is held (`Cx::hold_layers`) until the page posts that it painted
//!   at that size (`Cx::release_layers`), 100 ms at most; a size that only shrinks goes to the
//!   page in `App::presented`, after the host's commit, so the page is never narrower than
//!   its slot's clip in any composed picture.
//!
//! `--silent` serves a page that never says it painted, so every hold ends at its time limit.
//! `--drag` resizes by a real drag of the window's right border instead of the timer: the
//! person's pointer is moved (`SendInput` from a thread of its own), 24 steps of 9 px to the
//! right, then held still for 1.5 s with the button down, inside the system's sizing loop. The
//! report then adds what the screen showed while the pointer was still: the last picture
//! before the button was let go (a window left undrawn at its new size shows there as
//! "window's pixels late").
//!
//! Prints `RESULT webresize-<bounds>: ...`. Pictures of the first mismatches go to
//! `target/specimen/layers-webresize-*.png`, and a timeline of steps, sizes given, frames,
//! the page's messages and pictures to `target/specimen/layers-webresize-<bounds>.csv`.

use std::time::Duration;

use mdshared_ui::gfx::{Painter, Rect, Rgb};
use mdshared_ui::host::{App, Config, Cx, Event, LayerId, Presented};
use winit::dpi::PhysicalSize;

use super::capture::{Capture, Shot, write_png};
use super::web::{self, Inbox, Note, Web};

const BG: Rgb = [96, 96, 96];
const GROUND: Rgb = [40, 40, 40];
const BAR: Rgb = [0, 255, 0];
const MAGENTA: Rgb = [255, 0, 255];
/// The slot: left and top fixed, right and bottom this far from the window's edges.
const LEFT: i32 = 40;
const TOP: i32 = 60;
const RIGHT_GAP: i32 = 60;
const BOTTOM_GAP: i32 = 40;
/// The bar's distance from the slot's right edge, and its height.
const BAR_AT: i32 = 8;
const BAR_H: i32 = 200;
/// How long a held frame waits for the page at most.
const HOLD: Duration = Duration::from_millis(100);

/// The page: magenta all over, and after each change of its size it says so from the third
/// animation frame after its `resize` event, by when the compositor has its picture at the new
/// size (one or two frames earlier were measured to be too soon now and then).
const PAGE: &str = "<!doctype html><html><head><meta charset=utf-8><style>\
html,body{margin:0;background:#ff00ff;height:100%}</style></head><body><script>\
const post=m=>chrome.webview.postMessage(m);\
addEventListener('resize',()=>{const w=innerWidth,h=innerHeight;\
requestAnimationFrame(()=>requestAnimationFrame(()=>requestAnimationFrame(\
()=>post('sized '+w+' '+h))))});post('ready')</script></body></html>";

/// [`PAGE`] that never says it painted (`--silent`): every hold ends at its time limit.
const PAGE_SILENT: &str = "<!doctype html><html><head><meta charset=utf-8><style>\
html,body{margin:0;background:#ff00ff;height:100%}</style></head><body><script>\
chrome.webview.postMessage('ready')</script></body></html>";

/// The border drag of `--drag`: steps, px a step, and how long the pointer is held still.
const DRAG_STEPS: usize = 24;
const DRAG_STEP: i32 = 9;
const DRAG_STILL: Duration = Duration::from_millis(1500);

/// When the page is given its new size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bounds {
    Draw,
    Presented,
    Hold,
}

pub struct Opts {
    pub bounds: Bounds,
    pub interval: Duration,
    pub cycles: usize,
    pub label: String,
    /// The page never says it painted.
    pub silent: bool,
    /// Resize by a real drag of the border.
    pub drag: bool,
}

/// What to do with a web view's bounds when its slot becomes `slot`, the page having `now`
/// (device px, left, top, right, bottom): the rule `hold` follows, and the one mdmail takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sizing {
    /// Give the page this now, in the draw (`None`: nothing now).
    pub now: Option<(i32, i32, i32, i32)>,
    /// Hold the frame until the page has painted at this width and height.
    pub hold: Option<(i32, i32)>,
    /// Give the page this once the frame is committed (after `App::presented` for a frame
    /// that was not held, after `Cx::release_layers` for one that was).
    pub later: Option<(i32, i32, i32, i32)>,
}

impl Sizing {
    /// The page is never narrower or shorter than its slot's clip: a side that grows goes to
    /// the page at once and the frame waits for it; a side that shrinks goes to the page only
    /// once the frame that cut the slot is committed, until when the clip hides the excess.
    pub fn next(slot: (i32, i32, i32, i32), now: (i32, i32, i32, i32)) -> Sizing {
        let (sw, sh) = (slot.2 - slot.0, slot.3 - slot.1);
        let (nw, nh) = (now.2 - now.0, now.3 - now.1);
        if (slot.0, slot.1, sw, sh) == (now.0, now.1, nw, nh) || sw <= 0 || sh <= 0 {
            return Sizing {
                now: None,
                hold: None,
                later: None,
            };
        }
        let (w, h) = (sw.max(nw), sh.max(nh));
        let grows = w > nw || h > nh || (slot.0, slot.1) != (now.0, now.1);
        let first = (slot.0, slot.1, slot.0 + w, slot.1 + h);
        Sizing {
            now: grows.then_some(first),
            hold: grows.then_some((w, h)),
            later: (first != slot).then_some(slot),
        }
    }
}

#[derive(Default)]
struct Tally {
    pictures: usize,
    unreadable: usize,
    in_step: usize,
    page_late: usize,
    window_late: usize,
    past: usize,
    other: usize,
    worst: i32,
    saved: usize,
    frames: usize,
    held: usize,
    released: usize,
    csv: String,
}

pub struct WebResize {
    o: Opts,
    layer: Option<LayerId>,
    inbox: Option<Inbox>,
    web: Option<Web>,
    cap: Option<Capture>,
    base: (i32, i32),
    origin: (i32, i32),
    extra: (i32, i32),
    step: usize,
    running: bool,
    done: bool,
    /// The page's bounds as last given (device px of the client area).
    bounds: (i32, i32, i32, i32),
    /// The slot's device rectangle of the last draw.
    slot: (i32, i32, i32, i32),
    /// Bounds that wait for the frame's commit.
    later: Option<(i32, i32, i32, i32)>,
    /// The size the held frame waits for the page to paint.
    waiting: Option<(i32, i32)>,
    tally: Tally,
    /// Every picture judged: its time, and the bar's and the page's offsets.
    seen: Vec<(i64, i32, i32)>,
    /// The border drag's thread, and what it reports.
    dragged: Option<std::sync::mpsc::Receiver<web::Drag>>,
    drag: Option<web::Drag>,
}

impl WebResize {
    pub fn new(o: Opts) -> WebResize {
        WebResize {
            o,
            layer: None,
            inbox: None,
            web: None,
            cap: None,
            base: (0, 0),
            origin: (0, 0),
            extra: (0, 0),
            step: 0,
            running: false,
            done: false,
            bounds: (0, 0, 0, 0),
            slot: (0, 0, 0, 0),
            later: None,
            waiting: None,
            tally: Tally::default(),
            seen: Vec::new(),
            dragged: None,
            drag: None,
        }
    }

    pub fn config(&self) -> Config {
        Config::new("layers webresize")
            .size(1000.0, 700.0)
            .min_size(300.0, 300.0)
            .layers(true)
            .background_from_env()
    }

    fn slot_for(size: (i32, i32)) -> (i32, i32, i32, i32) {
        (LEFT, TOP, size.0 - RIGHT_GAP, size.1 - BOTTOM_GAP)
    }

    /// The window's size at step `n`: a triangle wave of 24 steps of 9 x 5 px down and back.
    fn size_for(&self, n: usize) -> (i32, i32) {
        let k = (n % 48) as i32;
        let t = if k <= 24 { k } else { 48 - k };
        (self.base.0 - 9 * t, self.base.1 - 5 * t)
    }

    fn log(&mut self, what: &str) {
        if self.running {
            self.tally
                .csv
                .push_str(&format!("{},{what}\n", web::qpc_100ns()));
        }
    }

    fn give(&mut self, b: (i32, i32, i32, i32)) {
        if b == self.bounds {
            return;
        }
        if let Some(web) = &self.web {
            web.set_bounds(b);
            self.bounds = b;
            self.log(&format!("bounds,{},{}", b.2 - b.0, b.3 - b.1));
        }
    }

    fn read_inbox(&mut self, cx: &mut Cx<'_, ()>) {
        let Some(inbox) = self.inbox.clone() else {
            return;
        };
        for note in inbox.take() {
            match note {
                Note::Environment(env) => {
                    let parent = super::hwnd_of(cx.window());
                    web::create_controller(&env, parent, GROUND, &inbox);
                }
                Note::Controller(comp) => {
                    let parent = super::hwnd_of(cx.window());
                    let page = if self.o.silent { PAGE_SILENT } else { PAGE };
                    match Web::new(comp, parent, cx.scale(), page, &inbox) {
                        Ok(w) => {
                            let attached = self
                                .layer
                                .ok_or_else(|| String::from("no layer"))
                                .and_then(|l| cx.layer_target(l).map_err(|e| e.to_string()))
                                .and_then(|t| w.attach(&t).map_err(|e| e.to_string()))
                                .and_then(|()| cx.commit_layers().map_err(|e| e.to_string()));
                            if let Err(e) = attached {
                                println!("RESULT {}: not attached: {e}", self.o.label);
                                cx.exit();
                                return;
                            }
                            self.web = Some(w);
                            self.give(Self::slot_for(self.base));
                            cx.request_redraw_all();
                        }
                        Err(e) => {
                            println!("RESULT {}: web view: {e}", self.o.label);
                            cx.exit();
                        }
                    }
                }
                Note::Error(e) => {
                    println!("RESULT {}: web view: {e}", self.o.label);
                    cx.exit();
                }
                Note::Message(m) if m == "ready" => {
                    // Give the page time to paint, then start the capture.
                    cx.timer_at("capture", cx.now() + Duration::from_millis(700));
                }
                Note::Message(m) if m.starts_with("sized ") => {
                    self.log(&m.replace(' ', ","));
                    let mut it = m[6..].split(' ').filter_map(|v| v.parse::<i32>().ok());
                    let got = (it.next().unwrap_or(0), it.next().unwrap_or(0));
                    if self.waiting == Some(got) {
                        // The page painted the size the held frame gave it: both go now.
                        self.waiting = None;
                        if cx.release_layers() == Ok(true) {
                            self.tally.released += 1;
                            self.log("released");
                        }
                        if let Some(b) = self.later.take() {
                            self.give(b);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Reads every picture the capture holds.
    fn drain(&mut self) {
        let Some(mut cap) = self.cap.take() else {
            return;
        };
        while let Some(shot) = cap.poll() {
            if self.running {
                self.judge(&shot);
            }
        }
        self.cap = Some(cap);
    }

    /// The page's right edge and the bar's left edge in the row through the bar, picture px.
    fn edges(&self, shot: &Shot) -> Option<(i32, i32)> {
        let y = (self.origin.1 + TOP + BAR_H / 2) as usize;
        if y >= shot.h {
            return None;
        }
        let row = &shot.px[y * shot.w * 4..(y + 1) * shot.w * 4];
        let px = |x: usize| [row[x * 4 + 2], row[x * 4 + 1], row[x * 4]];
        let near = |p: [u8; 3], c: Rgb| (0..3).all(|i| p[i].abs_diff(c[i]) < 40);
        let start = (self.origin.0 + LEFT + 2).max(0) as usize;
        let mut page = None;
        for x in start..shot.w {
            let p = px(x);
            if near(p, MAGENTA) {
                page = Some(x as i32 + 1);
            } else if near(p, BAR) {
                return Some((page?, x as i32));
            }
        }
        None
    }

    fn judge(&mut self, shot: &Shot) {
        self.tally.pictures += 1;
        let Some((page, bar)) = self.edges(shot) else {
            self.tally.unreadable += 1;
            return;
        };
        let client_w = shot.w as i32 - self.extra.0;
        let want_bar = self.origin.0 + client_w - RIGHT_GAP + BAR_AT;
        // Both against where the picture's own width puts them: 0 is on time.
        let (bar_off, page_off) = (bar - want_bar, page + BAR_AT - want_bar);
        self.tally.csv.push_str(&format!(
            "{},picture,{},{},{bar_off},{page_off}\n",
            shot.time, shot.w, shot.h
        ));
        self.seen.push((shot.time, bar_off, page_off));
        let t = &mut self.tally;
        t.worst = t.worst.max((bar_off - page_off).abs());
        let kind = if page_off == bar_off {
            t.in_step += 1;
            return;
        } else if page_off > bar_off {
            t.past += 1;
            "past"
        } else if bar_off == 0 {
            t.page_late += 1;
            "page-late"
        } else if page_off == 0 {
            t.window_late += 1;
            "window-late"
        } else {
            t.other += 1;
            "other"
        };
        if t.saved < 3 {
            t.saved += 1;
            let name = format!("layers-{}-{kind}-{}.png", self.o.label, t.pictures);
            let _ = write_png(shot, &super::out_dir().join(name));
        }
    }

    fn finish(&mut self, cx: &mut Cx<'_, ()>) {
        if self.done {
            return;
        }
        self.done = true;
        self.drain();
        let t = &self.tally;
        let mismatched = t.page_late + t.window_late + t.past + t.other;
        println!(
            "RESULT {}: steps {} | frames {} (held {}, released by the page {}) | pictures {} | \
             unreadable {} | in step {} | mismatched {} (page late {}, window's pixels late {}, \
             page past its slot {}, other {}) | worst {} px",
            self.o.label,
            self.step,
            t.frames,
            t.held,
            t.released,
            t.pictures,
            t.unreadable,
            t.in_step,
            mismatched,
            t.page_late,
            t.window_late,
            t.past,
            t.other,
            t.worst,
        );
        if let Some(d) = self.drag {
            // What the screen showed while the pointer was held still: the last picture
            // before the button was let go, and every one from 200 ms into the stillness.
            let last = self.seen.iter().rfind(|p| p.0 <= d.released_at);
            let settled: Vec<_> = self
                .seen
                .iter()
                .filter(|p| p.0 >= d.still_from + 2_000_000 && p.0 <= d.released_at)
                .collect();
            let on_time = settled.iter().filter(|p| p.1 == 0 && p.2 == 0).count();
            println!(
                "STILL {}: press on the window {} | last picture before the release: {} | \
                 pictures from 200 ms into the stillness: {}, in step {}",
                self.o.label,
                d.on_window,
                last.map_or(String::from("none"), |p| format!(
                    "{} ms into the stillness, bar {} px, page {} px from where the picture's \
                     width puts them",
                    (p.0 - d.still_from) / 10_000,
                    p.1,
                    p.2
                )),
                settled.len(),
                on_time,
            );
        }
        let _ = std::fs::create_dir_all(super::out_dir());
        let path = super::out_dir().join(format!("layers-{}.csv", self.o.label));
        if let Err(e) = std::fs::write(&path, format!("time,what,a,b,c,d\n{}", self.tally.csv)) {
            eprintln!("cannot write {}: {e}", path.display());
        }
        if let Some(mut cap) = self.cap.take() {
            cap.stop();
        }
        if let Some(w) = self.web.take() {
            w.close();
        }
        if let Some(l) = self.layer.take() {
            cx.remove_layer(l);
        }
        cx.exit();
    }

    /// The resting picture: where the client area lies in a picture, and the run starts.
    fn calibrate(&mut self, cx: &mut Cx<'_, ()>) {
        let mut last = None;
        while let Some(shot) = self.cap.as_mut().and_then(Capture::poll) {
            last = Some(shot);
        }
        let Some(shot) = last else {
            println!("RESULT {}: the capture delivered no picture", self.o.label);
            self.finish(cx);
            return;
        };
        // The page's top-left corner in the picture is the slot's.
        let magenta = |p: &[u8]| {
            p[2].abs_diff(MAGENTA[0]) < 40
                && p[1].abs_diff(MAGENTA[1]) < 40
                && p[0].abs_diff(MAGENTA[2]) < 40
        };
        let found = (0..shot.h).find_map(|y| {
            (0..shot.w)
                .find(|&x| magenta(&shot.px[(y * shot.w + x) * 4..]))
                .map(|x| (x as i32, y as i32))
        });
        let Some((x, y)) = found else {
            println!("RESULT {}: the page is not in the picture", self.o.label);
            let name = format!("layers-{}-nopage.png", self.o.label);
            let _ = write_png(&shot, &super::out_dir().join(name));
            self.finish(cx);
            return;
        };
        self.origin = (x - LEFT, y - TOP);
        self.extra = (shot.w as i32 - self.base.0, shot.h as i32 - self.base.1);
        self.running = true;
        self.judge(&shot);
        println!(
            "calibrated: picture {}x{}, client origin {:?}, at rest in step: {}",
            shot.w,
            shot.h,
            self.origin,
            self.tally.in_step == 1
        );
        self.tally = Tally::default();
        self.seen.clear();
        if self.o.drag {
            self.start_drag(cx);
        } else {
            cx.timer_at("step", cx.now());
        }
    }

    /// Starts the border drag on a thread of its own; its report wakes the loop.
    fn start_drag(&mut self, cx: &mut Cx<'_, ()>) {
        let window = cx.window();
        let (Ok(pos), size) = (window.inner_position(), window.inner_size()) else {
            println!("RESULT {}: no window position", self.o.label);
            self.finish(cx);
            return;
        };
        let at = (
            pos.x + size.width as i32 - 2,
            pos.y + size.height as i32 / 2,
        );
        let hwnd = super::hwnd_of(window);
        let wake = cx.proxy().clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.dragged = Some(rx);
        self.step = DRAG_STEPS;
        let hwnd = hwnd.0 as isize;
        std::thread::spawn(move || {
            let hwnd = windows::Win32::Foundation::HWND(hwnd as *mut _);
            let d = web::drag_border(
                hwnd,
                at,
                DRAG_STEPS,
                DRAG_STEP,
                Duration::from_millis(16),
                DRAG_STILL,
            );
            let _ = tx.send(d);
            wake.send(());
        });
    }
}

impl App for WebResize {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        let size = cx.window().inner_size();
        self.base = (size.width as i32, size.height as i32);
        match cx.create_layer() {
            Ok(l) => self.layer = Some(l),
            Err(e) => {
                println!("RESULT {}: no layer: {e}", self.o.label);
                cx.exit();
                return;
            }
        }
        web::keep_display_on();
        let inbox = Inbox::new(cx.proxy());
        web::create_environment(&inbox);
        self.inbox = Some(inbox);
        cx.timer_at("watchdog", cx.now() + Duration::from_secs(120));
    }

    fn message(&mut self, cx: &mut Cx<'_, ()>, (): ()) {
        if let Some(d) = self.dragged.as_ref().and_then(|r| r.try_recv().ok()) {
            self.dragged = None;
            self.drag = Some(d);
            cx.timer_at("end", cx.now() + Duration::from_millis(500));
        }
        self.read_inbox(cx);
        self.drain();
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, ()>, name: &str) {
        match name {
            "watchdog" => {
                println!("watchdog: stopped at step {}", self.step);
                self.finish(cx);
            }
            "capture" => {
                let hwnd = super::hwnd_of(cx.window());
                // Room for the border drag's 216 px to the right.
                match Capture::new(hwnd, (self.base.0 as u32 + 320, self.base.1 as u32 + 64)) {
                    Ok(cap) => self.cap = Some(cap),
                    Err(e) => {
                        println!("RESULT {}: capture failed: {e}", self.o.label);
                        cx.exit();
                        return;
                    }
                }
                cx.request_redraw_all();
                cx.timer_at("calibrate", cx.now() + Duration::from_millis(1500));
            }
            "calibrate" => self.calibrate(cx),
            "step" => {
                self.drain();
                if self.step >= 48 * self.o.cycles {
                    // Let the last step settle, then report.
                    cx.timer_at("end", cx.now() + Duration::from_millis(400));
                    return;
                }
                self.step += 1;
                let (w, h) = self.size_for(self.step);
                self.log(&format!("step,{w},{h}"));
                let _ = cx
                    .window()
                    .request_inner_size(PhysicalSize::new(w as u32, h as u32));
                cx.timer_at("step", cx.now() + self.o.interval);
            }
            "end" => self.finish(cx),
            _ => {}
        }
    }

    fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        if event == Event::CloseRequested {
            cx.exit();
        }
        self.drain();
    }

    fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, _damage: Rect) {
        let (w, h) = (p.bmp.width as i32, p.bmp.height as i32);
        let s = p.scale;
        p.fill_dev(0, 0, w, h, BG, 1.0);
        let slot = Self::slot_for((w, h));
        self.slot = slot;
        if let Some(layer) = self.layer {
            let r = Rect::new(
                slot.0 as f32 / s,
                slot.1 as f32 / s,
                (slot.2 - slot.0) as f32 / s,
                (slot.3 - slot.1) as f32 / s,
            );
            if let Err(e) = cx.place_layer(p, layer, r, GROUND) {
                eprintln!("place_layer: {e}");
            }
        }
        p.fill_dev(
            slot.2 + BAR_AT,
            TOP,
            slot.2 + BAR_AT + 3,
            TOP + BAR_H,
            BAR,
            1.0,
        );
        if self.web.is_none() {
            return;
        }
        match self.o.bounds {
            Bounds::Draw => self.give(slot),
            Bounds::Presented => {}
            Bounds::Hold => {
                let next = Sizing::next(slot, self.bounds);
                if let Some(b) = next.now {
                    self.give(b);
                }
                self.later = next.later;
                self.waiting = next.hold;
                if next.hold.is_some() && cx.hold_layers(cx.now() + HOLD).is_ok() {
                    self.tally.held += usize::from(self.running);
                    self.log("held");
                }
            }
        }
    }

    fn presented(&mut self, cx: &mut Cx<'_, ()>, report: &Presented) {
        if !report.ok || report.repeat {
            return;
        }
        if self.running {
            self.tally.frames += 1;
        }
        self.log(&format!("presented,{}", self.slot.2 - self.slot.0));
        match self.o.bounds {
            Bounds::Presented => {
                let s = self.slot;
                self.give(s);
            }
            // A frame that was not held is committed by now: what waited for it goes.
            Bounds::Hold if !cx.layers_held() => {
                self.waiting = None;
                if let Some(b) = self.later.take() {
                    self.give(b);
                }
            }
            _ => {}
        }
        self.drain();
    }
}

#[cfg(test)]
mod tests {
    use super::Sizing;

    #[test]
    fn a_growing_slot_gives_the_page_its_size_at_once_and_holds_the_frame() {
        let s = Sizing::next((40, 60, 949, 660), (40, 60, 940, 655));
        assert_eq!(s.now, Some((40, 60, 949, 660)));
        assert_eq!(s.hold, Some((909, 600)));
        assert_eq!(s.later, None);
    }

    #[test]
    fn a_shrinking_slot_gives_the_page_its_size_only_after_the_commit() {
        let s = Sizing::next((40, 60, 931, 650), (40, 60, 940, 655));
        assert_eq!(s.now, None);
        assert_eq!(s.hold, None);
        assert_eq!(s.later, Some((40, 60, 931, 650)));
    }

    #[test]
    fn a_slot_wider_but_shorter_gives_the_larger_of_each_side_first() {
        let s = Sizing::next((40, 60, 949, 650), (40, 60, 940, 655));
        assert_eq!(s.now, Some((40, 60, 949, 655)));
        assert_eq!(s.hold, Some((909, 595)));
        assert_eq!(s.later, Some((40, 60, 949, 650)));
    }

    #[test]
    fn an_unchanged_or_empty_slot_asks_for_nothing() {
        let none = Sizing {
            now: None,
            hold: None,
            later: None,
        };
        assert_eq!(Sizing::next((1, 2, 3, 4), (1, 2, 3, 4)), none);
        assert_eq!(Sizing::next((5, 5, 5, 9), (1, 2, 3, 4)), none);
    }
}

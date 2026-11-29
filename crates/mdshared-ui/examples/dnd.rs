//! Drag and drop inside a window, and files dropped from the system (roadmap K8, L7):
//! `cargo run -p mdshared-ui --features host --example dnd [-- --seconds N]`.
//!
//! On the left, sixty messages: drag one up or down to reorder it (the list scrolls when the
//! pointer is held near its top or bottom edge), or onto a folder on the right to move it
//! there. The folders reorder by drag too. Escape cancels a drag, as does a release away from
//! every target. Files dragged in from Explorer (or Finder, or a file manager) light the drop
//! zone at the bottom, and each dropped file is printed and listed. `--seconds N` closes it
//! after N seconds.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use mdshared_ui::cursor::Cursor;
use mdshared_ui::dnd::{self, AutoScroll, Drag, FileHover, Release, Spot, Step, place};
use mdshared_ui::gfx::{Face, Painter, Rect};
use mdshared_ui::host::{self, App, Button, Config, Cx, Event};
use mdshared_ui::keys::KeyName;
use mdshared_ui::rows::Rows;
use mdshared_ui::theme::{LIGHT, Palette};

const ROW_H: f32 = 26.0;
const LIST: Rect = Rect::new(24.0, 60.0, 300.0, 300.0);
const FOLDERS: Rect = Rect::new(348.0, 60.0, 220.0, 300.0);
const ZONE: Rect = Rect::new(24.0, 376.0, 544.0, 76.0);

/// What is dragged.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Source {
    Message(usize),
    Folder(usize),
}

/// Where it would land.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    /// Between two messages.
    Messages(Spot),
    /// Onto a folder: a message moved there.
    Folder(usize),
    /// Between two folders.
    Folders(Spot),
}

struct Demo {
    pal: Palette,
    messages: Vec<String>,
    folders: Vec<(String, usize)>,
    list: Rows,
    drag: Drag<Source, Target>,
    auto: AutoScroll,
    files: FileHover,
    dropped: Vec<PathBuf>,
    until: Option<Instant>,
    seconds: Option<u64>,
}

impl Demo {
    fn folder_rows(&self) -> Rows {
        Rows::new(ROW_H, FOLDERS.h, self.folders.len())
    }

    /// The target under `(x, y)` for what is being dragged.
    fn target_at(&self, x: f32, y: f32) -> Option<Target> {
        let folders = self.folder_rows();
        match self.drag.source()? {
            Source::Message(_) => {
                if let Some(spot) = place::in_rows(&self.list, LIST, x, y, false) {
                    return Some(Target::Messages(spot));
                }
                folders.row_at(FOLDERS, x, y).map(Target::Folder)
            }
            Source::Folder(_) => {
                place::in_rows(&folders, FOLDERS, x, y, false).map(Target::Folders)
            }
        }
    }

    /// Scrolls the message list while a message is held near its edges; asks for the next step
    /// only while it moved.
    fn scroll_step(&mut self, cx: &mut Cx<'_, ()>, now: Instant) {
        let Some((x, y)) = self.drag.pointer() else {
            self.auto.stop();
            return;
        };
        let inside = x >= LIST.x && x < LIST.right();
        let v = if inside {
            self.auto.speed(LIST.y, LIST.bottom(), y)
        } else {
            0.0
        };
        if let Some(s) = self
            .auto
            .tick(now, v, self.list.scroll, self.list.max_scroll())
        {
            if s != self.list.scroll {
                self.list.scroll = s;
                let t = self.target_at(x, y);
                self.drag.set_target(t);
                cx.request_redraw_all();
            }
            cx.wake_at(now + dnd::FRAME);
        }
    }

    fn drop(&mut self, source: Source, target: Target) {
        match (source, target) {
            (Source::Message(i), Target::Messages(spot)) => {
                if let Some(to) = spot.place.moves(i) {
                    let m = self.messages.remove(i);
                    println!("moved \"{m}\" to place {to}");
                    self.messages.insert(to, m);
                }
            }
            (Source::Message(i), Target::Folder(f)) => {
                let m = self.messages.remove(i);
                self.folders[f].1 += 1;
                self.list.count = self.messages.len();
                println!("moved \"{m}\" into {}", self.folders[f].0);
            }
            (Source::Folder(i), Target::Folders(spot)) => {
                if let Some(to) = spot.place.moves(i) {
                    let f = self.folders.remove(i);
                    println!("moved folder {} to place {to}", f.0);
                    self.folders.insert(to, f);
                }
            }
            _ => {}
        }
    }
}

impl App for Demo {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        if let Some(s) = self.seconds {
            self.until = Some(cx.now() + Duration::from_secs(s));
            cx.wake_at(self.until.unwrap());
        }
    }

    fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        match event {
            Event::Press {
                x,
                y,
                button: Button::Left,
                ..
            } => {
                if let Some(i) = self.list.row_at(LIST, x, y) {
                    self.drag
                        .press(x, y, Source::Message(i), self.list.rect(LIST, i));
                } else if let Some(i) = self.folder_rows().row_at(FOLDERS, x, y) {
                    let r = self.folder_rows().rect(FOLDERS, i);
                    self.drag.press(x, y, Source::Folder(i), r);
                }
            }
            Event::PointerMove { x, y } => match self.drag.move_to(x, y) {
                Step::Nothing => {}
                step => {
                    if step == Step::Started {
                        cx.set_cursor(Cursor::Grabbing);
                    }
                    let t = self.target_at(x, y);
                    self.drag.set_target(t);
                    let now = cx.now();
                    self.scroll_step(cx, now);
                    cx.request_redraw_all();
                }
            },
            Event::Release {
                button: Button::Left,
                ..
            } => {
                self.auto.stop();
                match self.drag.release() {
                    Release::Click(s) => println!("click on {s:?}"),
                    Release::Drop { source, target } => self.drop(source, target),
                    Release::Cancel(s) => println!("released away from every target: {s:?}"),
                    Release::Nothing => {}
                }
                cx.set_cursor(Cursor::Default);
                cx.request_redraw_all();
            }
            Event::Key(k) if k.name == Some(KeyName::Escape) => {
                if let Some(s) = self.drag.cancel() {
                    println!("cancelled by Escape: {s:?}");
                    self.auto.stop();
                    cx.set_cursor(Cursor::Default);
                    cx.request_redraw_all();
                }
            }
            Event::PressLost { .. } => {
                self.drag.cancel();
                self.auto.stop();
                cx.request_redraw_all();
            }
            Event::FileHovered(path) => {
                println!("hovered: {}", path.display());
                if self.files.hover(&path) {
                    cx.request_redraw(ZONE);
                }
            }
            Event::FileHoverCancelled => {
                println!("hover cancelled");
                if self.files.end() {
                    cx.request_redraw(ZONE);
                }
            }
            Event::FileDropped(path) => {
                println!("dropped: {}", path.display());
                self.files.end();
                self.dropped.push(path);
                cx.request_redraw(ZONE);
            }
            Event::Wake(now) => {
                if self.until.is_some_and(|u| u <= now) {
                    cx.exit();
                    return;
                }
                if self.drag.is_dragging() {
                    self.scroll_step(cx, now);
                }
            }
            Event::CloseRequested => cx.exit(),
            _ => {}
        }
    }

    fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, damage: Rect) {
        let pal = self.pal;
        let (w, _) = cx.size();
        p.fill(damage, pal.page);
        p.text(
            Face::Semibold,
            13.0,
            24.0,
            30.0,
            "Drag messages to reorder them or onto a folder; drop files below",
            pal.text,
            w - 48.0,
        );

        // The messages.
        p.rbox(LIST, 6.0, pal.field);
        let clip = p.clip(LIST);
        let dragged = match self.drag.source() {
            Some(Source::Message(i)) => Some(*i),
            _ => None,
        };
        for i in self.list.visible() {
            let r = self.list.rect(LIST, i);
            let c = if dragged == Some(i) {
                pal.faint
            } else {
                pal.text
            };
            p.text(
                Face::Ui,
                13.0,
                r.x + 12.0,
                r.cy(),
                &self.messages[i],
                c,
                r.w - 24.0,
            );
        }
        if let Some(Target::Messages(spot)) = self.drag.target() {
            dnd::draw_spot(p, &pal, spot, 1.0);
        }
        p.restore(clip);

        // The folders, each lit while a message is over it.
        p.rbox(FOLDERS, 6.0, pal.pane);
        let folders = self.folder_rows();
        for i in folders.visible() {
            let r = folders.rect(FOLDERS, i);
            let on = self.drag.is_target(&Target::Folder(i));
            let amount = dnd::lit(cx.anim(), ("folder", i), on);
            dnd::draw_lit(p, &pal, r.inset(2.0), amount);
            let (name, n) = &self.folders[i];
            p.text(
                Face::Ui,
                13.0,
                r.x + 12.0,
                r.cy(),
                &format!("{name} ({n})"),
                pal.text,
                r.w - 24.0,
            );
        }
        if let Some(Target::Folders(spot)) = self.drag.target() {
            dnd::draw_spot(p, &pal, spot, 1.0);
        }

        // The drop zone for files from the system.
        let amount = dnd::lit(cx.anim(), "files", self.files.is_hovering());
        p.rbox(ZONE, 6.0, pal.field);
        dnd::draw_lit(p, &pal, ZONE, amount);
        let line = if self.files.is_hovering() {
            format!(
                "{} file(s) over the window: drop them",
                self.files.paths().len()
            )
        } else if let Some(last) = self.dropped.last() {
            format!("{} dropped; last: {}", self.dropped.len(), last.display())
        } else {
            "Drop files from Explorer here".to_string()
        };
        p.text(
            Face::Ui,
            13.0,
            ZONE.x + 12.0,
            ZONE.cy(),
            &line,
            pal.muted,
            ZONE.w - 24.0,
        );
        cx.animating(Rect::new(0.0, 0.0, w, ZONE.bottom() + 8.0));

        // The drag image last, over everything.
        if let (Some(image), Some(source)) = (self.drag.image(), self.drag.source()) {
            let text = match *source {
                Source::Message(i) => self.messages[i].clone(),
                Source::Folder(i) => self.folders[i].0.clone(),
            };
            let under = dnd::begin_image(p, &image);
            p.rbox(image.rect, 4.0, pal.popup);
            p.text(
                Face::Ui,
                13.0,
                image.rect.x + 12.0,
                image.rect.cy(),
                &text,
                pal.text,
                image.rect.w - 24.0,
            );
            dnd::end_image(p, &under, &image);
        }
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
    let messages: Vec<String> = (1..=60).map(|i| format!("Message {i}")).collect();
    let folders = ["Inbox", "Archive", "Receipts", "Travel", "Later"]
        .iter()
        .map(|n| (n.to_string(), 0))
        .collect();
    let demo = Demo {
        pal: LIGHT,
        list: Rows::new(ROW_H, LIST.h, messages.len()),
        messages,
        folders,
        drag: Drag::new(),
        auto: AutoScroll::new(),
        files: FileHover::new(),
        dropped: Vec::new(),
        until: None,
        seconds,
    };
    let config = Config::new("mdshared-ui drag and drop")
        .size(600.0, 480.0)
        .min_size(600.0, 480.0)
        .app_id("mdshared-dnd")
        .background_from_env();
    if let Err(e) = host::run(config, demo) {
        eprintln!("host: {e}");
        std::process::exit(1);
    }
}

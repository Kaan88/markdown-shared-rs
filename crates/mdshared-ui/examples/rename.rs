//! Renaming in place with `rename::Rename`: a short list of files and folders. Select a row
//! and press F2, or double click a row, and its name becomes a field with the stem selected
//! (the whole name for a folder). Enter commits, Escape or a click elsewhere cancels. Try a
//! name the system refuses (empty, `a?b`, `NUL`, a trailing dot on Windows) and a name
//! another row already has: the reason shows under the field until the next edit. Turn the
//! wheel while renaming: the field moves with its row and stays open when scrolled out of
//! view. Right-click the field for its edit menu, and try an input method in it.
//!
//! `cargo run -p mdshared-ui --features host --example rename`
//! (`-- --seconds N` closes it after N seconds, for a smoke run.)

use std::time::{Duration, Instant};

use mdshared_ui::{
    cursor::Cursor,
    gfx::{Face, Gfx, Painter, Rect},
    host::{self, App, Button, Config, Cx, Event},
    keys::KeyName,
    platform,
    rename::{self, Outcome, Place, Rename, Select},
    rows::Rows,
    theme::LIGHT,
};

const ROW_H: f32 = 28.0;
/// Where a row's name starts, from the row's left edge.
const LABEL_X: f32 = 34.0;
const TEXT: f32 = 13.0;

struct Item {
    name: String,
    folder: bool,
}

struct Demo {
    gfx: Gfx,
    items: Vec<Item>,
    selected: usize,
    scroll: f32,
    /// The row being renamed and its field, while a rename is under way.
    renaming: Option<(usize, Rename)>,
    said: String,
    blink: Option<Duration>,
    quit_at: Option<Instant>,
}

fn view(cx: &Cx<'_, ()>) -> Rect {
    let (w, h) = cx.size();
    Rect::new(16.0, 56.0, (w - 32.0).max(1.0), (h - 96.0).max(1.0))
}

impl Demo {
    fn rows(&self, view: Rect) -> Rows {
        let mut rows = Rows::new(ROW_H, view.h, self.items.len());
        rows.scroll = rows.clamp_scroll(self.scroll);
        rows
    }

    /// The field's place for row `i` now: the part of the row its name is drawn in, moved
    /// left by the field's padding so the name does not move when the field opens.
    fn place(&self, cx: &Cx<'_, ()>, i: usize) -> Place {
        let view = view(cx);
        let row = self.rows(view).rect(view, i);
        let frame = Rect::new(
            row.x + LABEL_X - rename::PAD,
            row.y + 2.0,
            row.w - LABEL_X - 8.0 + rename::PAD,
            row.h - 4.0,
        );
        Place::new(frame, view, cx.scale())
    }

    fn begin(&mut self, cx: &mut Cx<'_, ()>, i: usize) {
        let item = &self.items[i];
        let select = if item.folder {
            Select::All
        } else {
            Select::Stem
        };
        self.renaming = Some((i, Rename::new(&item.name, select).text_size(TEXT)));
        self.selected = i;
        self.said = "Enter commits, Escape cancels.".into();
        cx.request_redraw_all();
    }

    /// The rename is over: the input method goes with it.
    fn end(&mut self, cx: &mut Cx<'_, ()>) {
        if self.renaming.take().is_some() {
            cx.cancel_ime_composition();
            cx.set_ime_focus(None);
            cx.set_cursor(Cursor::Default);
            cx.request_redraw_all();
        }
    }

    /// The user committed a name the system allows: the application's own check, then the
    /// rename itself.
    fn commit(&mut self, cx: &mut Cx<'_, ()>) {
        let Some((i, field)) = &mut self.renaming else {
            return;
        };
        let (i, name) = (*i, field.name().to_owned());
        let taken = self
            .items
            .iter()
            .enumerate()
            .any(|(j, other)| j != i && other.name.eq_ignore_ascii_case(&name));
        if taken {
            field.refuse(format!("There is already an item called {name}."));
            cx.request_redraw_all();
            return;
        }
        self.said = format!("Renamed {} to {name}.", self.items[i].name);
        self.items[i].name = name;
        self.end(cx);
    }
}

impl App for Demo {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        if let Some(at) = self.quit_at {
            cx.wake_at(at);
        }
    }

    fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        if let Event::Wake(now) = event
            && self.quit_at.is_some_and(|at| now >= at)
        {
            cx.exit();
            return;
        }
        // The rename first, while there is one: it has the keyboard.
        if let Some(i) = self.renaming.as_ref().map(|(i, _)| *i) {
            let place = self.place(cx, i);
            let (_, field) = self.renaming.as_mut().expect("checked above");
            let out = field.event(cx, &mut self.gfx, place, &event);
            if let Event::PointerMove { x, y } = event {
                cx.set_cursor(field.cursor_at(place, (x, y)).unwrap_or(Cursor::Default));
            }
            match out {
                Outcome::Commit => self.commit(cx),
                Outcome::Cancel => {
                    self.said = "Cancelled.".into();
                    self.end(cx);
                }
                _ => {}
            }
            // A press outside ended the rename and still selects the row under it.
            let press_went_on = self.renaming.is_none() && matches!(event, Event::Press { .. });
            if out.taken() && !press_went_on {
                return;
            }
        }
        let view = view(cx);
        match event {
            Event::Press {
                x,
                y,
                button: Button::Left,
                clicks,
            } => {
                if let Some(i) = self.rows(view).row_at(view, x, y) {
                    self.selected = i;
                    if clicks == 2 {
                        self.begin(cx, i);
                    }
                    cx.request_redraw_all();
                }
            }
            Event::Wheel { dy, .. } => {
                self.scroll = self.rows(view).clamp_scroll(self.scroll + dy);
                cx.request_redraw_all();
            }
            Event::Key(k) => match k.name {
                Some(KeyName::F(2)) => self.begin(cx, self.selected),
                Some(KeyName::Up) => {
                    self.selected = self.selected.saturating_sub(1);
                    cx.request_redraw_all();
                }
                Some(KeyName::Down) => {
                    self.selected = (self.selected + 1).min(self.items.len() - 1);
                    cx.request_redraw_all();
                }
                _ => {}
            },
            Event::Focus(_) | Event::Resize { .. } => cx.request_redraw_all(),
            Event::CloseRequested => cx.exit(),
            _ => {}
        }
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, ()>, name: &str) {
        if let Some(i) = self.renaming.as_ref().map(|(i, _)| *i) {
            let place = self.place(cx, i);
            let (_, field) = self.renaming.as_mut().expect("checked above");
            field.timer_fired(cx, &mut self.gfx, place, name);
        }
    }

    fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, _: Rect) {
        let (w, h) = cx.size();
        let window = Rect::new(0.0, 0.0, w, h);
        let pal = LIGHT;
        p.fill(window, pal.page);
        p.text(
            Face::Semibold,
            16.0,
            16.0,
            28.0,
            "Rename in place",
            pal.text,
            w - 32.0,
        );
        p.text(
            Face::Ui,
            12.0,
            16.0,
            h - 20.0,
            &self.said,
            pal.muted,
            w - 32.0,
        );

        let view = view(cx);
        let rows = self.rows(view);
        p.rbox(view, 6.0, pal.pane);
        let renaming = self.renaming.as_ref().map(|(i, _)| *i);
        let old = p.clip(view);
        for i in rows.visible() {
            let row = rows.rect(view, i);
            if i == self.selected {
                p.rbox(row.inset(2.0), 4.0, pal.on);
            }
            let item = &self.items[i];
            let glyph = if item.folder {
                mdshared_ui::glyph::FOLDER
            } else {
                mdshared_ui::glyph::DOC
            };
            p.icon(glyph, 14.0, row.x + 18.0, row.cy(), pal.muted);
            if renaming != Some(i) {
                p.text(
                    Face::Ui,
                    TEXT,
                    row.x + LABEL_X,
                    row.cy(),
                    &item.name,
                    pal.text,
                    row.w - LABEL_X - 8.0,
                );
            }
        }
        p.restore(old);

        // The field over its row, then its reason and its menu over everything.
        let mut ime_caret = None;
        if let Some(i) = renaming {
            let place = self.place(cx, i);
            let focused = cx.focused();
            let (_, field) = self.renaming.as_mut().expect("checked above");
            ime_caret = rename::draw_blinking(
                p,
                &pal,
                cx.anim(),
                "rename",
                self.blink,
                place,
                field,
                focused,
            );
            rename::draw_reason(p, &pal, place, field, window);
            if field.menu_open() {
                ime_caret = None;
            }
            field.draw_menu(p, &pal, window);
        }
        cx.set_ime_focus(ime_caret);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut quit_at = None;
    while let Some(arg) = args.next() {
        if arg == "--seconds" {
            let secs: f64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(2.0);
            quit_at = Some(Instant::now() + Duration::from_secs_f64(secs.max(0.0)));
        }
    }
    let item = |name: &str, folder: bool| Item {
        name: name.to_owned(),
        folder,
    };
    host::run(
        Config::new("Rename demo")
            .size(380.0, 320.0)
            .min_size(300.0, 240.0)
            .background_from_env(),
        Demo {
            gfx: Gfx::new(),
            items: vec![
                item("Inbox", true),
                item("Drafts v1.2", true),
                item("notes.md", false),
                item("archive.tar.gz", false),
                item(".gitignore", false),
                item("Makefile", false),
                item("günlük.md", false),
                item("report 2026.pdf", false),
                item("photo.png", false),
                item("todo.txt", false),
                item(
                    "a very long name that does not fit in the field at all.md",
                    false,
                ),
            ],
            selected: 2,
            scroll: 0.0,
            renaming: None,
            said: "F2 or a double click renames the selected row.".into(),
            blink: platform::caret_blink_time(),
            quit_at,
        },
    )?;
    Ok(())
}

//! A table whose columns the user arranges (roadmap L4):
//! `cargo run -p mdshared-ui --features host --example table_columns [-- --seconds N]`.
//!
//! A secondary press on the header opens a menu that ticks columns on and off and resets them;
//! a title dragged past a few pixels moves its column (Escape cancels); a click on a title
//! sorts; an edge dragged resizes. Name is pinned: it has no row in the menu and nothing moves
//! in front of it. After each change the table's settings line is written to a file in the
//! temporary folder (`--settings PATH` for another), and read back at the next start, so the
//! arrangement survives a restart.
//!
//! `--seconds N` closes the window after N seconds. `--script` makes the example drive itself
//! through the same handlers a person's pointer reaches: it opens the menu on a title and
//! chooses the row of "Allocated", so two runs in a row show the column going and coming back
//! with no input from anybody. `MDSHARED_BACKGROUND=1` keeps the window from taking the focus.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use mdshared_app::settings;
use mdshared_ui::cursor::{self, Cursor};
use mdshared_ui::gfx::{Face, Painter, Rect};
use mdshared_ui::host::{self, App, Button, Config, Cx, Event};
use mdshared_ui::keys::KeyName;
use mdshared_ui::menu::Menu;
use mdshared_ui::submenu::Outcome;
use mdshared_ui::table::{self, Align, Column, ColumnChoice, HeaderRelease, Table};
use mdshared_ui::theme::{LIGHT, Palette};

const ROW_H: f32 = 26.0;
const PAD: f32 = 20.0;
const TOP: f32 = 56.0;
/// The key of the table's line in the settings file.
const KEY: &str = "columns";

const NAME: u32 = 1;
const SIZE: u32 = 2;
const ALLOCATED: u32 = 3;
const FILES: u32 = 4;
const MODIFIED: u32 = 5;
const ATTRIBUTES: u32 = 6;

/// One row: the texts of its six cells, by the column's index, and the numbers to sort by.
struct Entry {
    cells: [&'static str; 6],
    bytes: u64,
    files: u64,
}

fn entries() -> Vec<Entry> {
    let e = |cells, bytes, files| Entry {
        cells,
        bytes,
        files,
    };
    vec![
        e(
            [
                "Windows",
                "31.4 GB",
                "31.9 GB",
                "214,880",
                "2026-12-01 09:14",
                "D",
            ],
            31_400,
            214_880,
        ),
        e(
            [
                "Program Files",
                "18.2 GB",
                "18.4 GB",
                "96,402",
                "2026-11-28 17:40",
                "RD",
            ],
            18_200,
            96_402,
        ),
        e(
            [
                "Users",
                "12.7 GB",
                "12.8 GB",
                "58,117",
                "2026-12-08 22:03",
                "D",
            ],
            12_700,
            58_117,
        ),
        e(
            [
                "pagefile.sys",
                "8.0 GB",
                "8.0 GB",
                "1",
                "2026-12-09 07:55",
                "HSA",
            ],
            8_000,
            1,
        ),
        e(
            [
                "ProgramData",
                "4.1 GB",
                "4.2 GB",
                "21,930",
                "2026-12-07 13:26",
                "HD",
            ],
            4_100,
            21_930,
        ),
        e(
            [
                "hiberfil.sys",
                "3.2 GB",
                "3.2 GB",
                "1",
                "2026-12-09 07:55",
                "HSA",
            ],
            3_200,
            1,
        ),
        e(
            [
                "Recovery",
                "0.6 GB",
                "0.6 GB",
                "12",
                "2026-10-02 11:08",
                "HSD",
            ],
            600,
            12,
        ),
    ]
}

struct Demo {
    pal: Palette,
    table: Table,
    rows: Vec<Entry>,
    menu: Option<Menu<ColumnChoice>>,
    /// Where the settings line is kept.
    path: PathBuf,
    until: Option<Instant>,
    seconds: Option<u64>,
    /// The steps of `--script` still to do, and when the next is due.
    script: Option<(u8, Instant)>,
}

impl Demo {
    /// Where the header is in a window `w` wide.
    fn header(&self, w: f32) -> Rect {
        Rect::new(PAD, TOP, (w - 2.0 * PAD).max(0.0), table::HEADER_H)
    }

    /// Sorts the rows the way the table says.
    fn sort_rows(&mut self) {
        let Some(sort) = self.table.sort() else {
            return;
        };
        let k = self.table.index_of(sort.column).unwrap_or(0);
        self.rows.sort_by(|a, b| match sort.column {
            SIZE | ALLOCATED => a.bytes.cmp(&b.bytes),
            FILES => a.files.cmp(&b.files),
            _ => a.cells[k].to_lowercase().cmp(&b.cells[k].to_lowercase()),
        });
        if sort.descending {
            self.rows.reverse();
        }
    }

    /// Writes the table's line to the settings file.
    fn save(&self) {
        let line = self.table.to_setting();
        let mut out = settings::Writer::new("table_columns");
        out.line(KEY, &line);
        match settings::write_atomic(&self.path, &out.finish()) {
            Ok(()) => println!("saved   {KEY}={line}"),
            Err(e) => eprintln!("could not save {}: {e}", self.path.display()),
        }
    }

    /// A secondary press at `(x, y)`: on the header it opens the columns' menu there.
    fn secondary_press(&mut self, cx: &mut Cx<'_, ()>, x: f32, y: f32) {
        let (w, _) = cx.size();
        if self.table.hit(self.header(w), x, y).is_some() {
            // A title in the pointer's hand is put back first.
            self.table.cancel();
            let items = self.table.column_menu("Reset columns", |c| c);
            self.menu = Some(Menu::new(items, x, y, false));
            cx.request_redraw_all();
        }
    }

    /// A primary press at `(x, y)`: the open menu's first, then the header's.
    fn primary_press(&mut self, cx: &mut Cx<'_, ()>, x: f32, y: f32) {
        let (w, _) = cx.size();
        if let Some(menu) = &mut self.menu {
            match menu.click(x, y) {
                Outcome::Chosen(choice) => {
                    self.menu = None;
                    if self.table.apply_choice(choice) {
                        println!("chose   {choice:?}");
                        self.save();
                    }
                }
                Outcome::Outside | Outcome::Close => self.menu = None,
                _ => {}
            }
            cx.request_redraw_all();
            return;
        }
        if self.table.press_movable(self.header(w), x, y).is_some() {
            cx.request_redraw_all();
        }
    }

    /// One step of `--script`: open the menu on the first title after Name, then choose the
    /// row of Allocated, through the handlers above.
    fn script_step(&mut self, cx: &mut Cx<'_, ()>, step: u8) {
        let (w, _) = cx.size();
        let header = self.header(w);
        match step {
            0 => {
                let second = self.table.shown().nth(1).unwrap_or(0);
                let cell = self.table.cell(header, second);
                self.secondary_press(cx, cell.x + 24.0, cell.cy());
            }
            _ => {
                let allocated = self.table.index_of(ALLOCATED);
                let row = self.menu.as_ref().and_then(|menu| {
                    let items = self.table.column_menu("", |c| c);
                    let at = items
                        .iter()
                        .position(|i| Some(i.id) == allocated.map(ColumnChoice::Toggle))?;
                    Some(menu.row_rect(at))
                });
                match row {
                    Some(r) => self.primary_press(cx, r.cx(), r.cy()),
                    None => eprintln!("script: the menu is not open"),
                }
            }
        }
    }
}

impl App for Demo {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        let now = cx.now();
        if let Some(s) = self.seconds {
            self.until = Some(now + Duration::from_secs(s));
            cx.wake_at(self.until.unwrap());
        }
        if let Some((_, at)) = &mut self.script {
            *at = now + Duration::from_millis(500);
            cx.wake_at(*at);
        }
    }

    fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        let (w, _) = cx.size();
        let header = self.header(w);
        match event {
            Event::Press {
                x,
                y,
                button: Button::Right,
                ..
            } => self.secondary_press(cx, x, y),
            Event::Press {
                x,
                y,
                button: Button::Left,
                ..
            } => self.primary_press(cx, x, y),
            Event::PointerMove { x, y } => {
                if let Some(menu) = &mut self.menu {
                    // The menu is over the table: the move is its own.
                    if menu.route_pointer(x, y).changed {
                        cx.request_redraw_all();
                    }
                    cx.set_cursor(Cursor::Default);
                    return;
                }
                if self.table.drag_to(header, x, y) {
                    cx.request_redraw_all();
                }
                let cursor = match self.table.moving() {
                    Some(_) => Cursor::Grabbing,
                    None => cursor::of_header(self.table.hit(header, x, y)).unwrap_or_default(),
                };
                cx.set_cursor(cursor);
            }
            Event::Release {
                x,
                y,
                button: Button::Left,
            } => {
                match self.table.release_at(header, x, y) {
                    HeaderRelease::Click(k) => {
                        if self.table.toggle_sort(k).is_some() {
                            self.sort_rows();
                            self.save();
                        }
                    }
                    HeaderRelease::Moved(k) => {
                        println!("moved   {}", self.table.columns()[k].title);
                        self.save();
                    }
                    HeaderRelease::Resized(_) => self.save(),
                    _ => {}
                }
                cx.request_redraw_all();
            }
            Event::Key(k) if k.name == Some(KeyName::Escape) => {
                if self.menu.take().is_some() || self.table.cancel() {
                    cx.request_redraw_all();
                }
            }
            Event::PressLost { .. } => {
                if self.table.cancel() {
                    cx.request_redraw_all();
                }
            }
            Event::Wake(now) => {
                if self.until.is_some_and(|u| u <= now) {
                    cx.exit();
                    return;
                }
                if let Some((step, at)) = self.script {
                    if at <= now {
                        self.script_step(cx, step);
                        self.script = (step == 0).then(|| (1, now + Duration::from_millis(500)));
                    }
                    if let Some((_, at)) = self.script {
                        cx.wake_at(at);
                    }
                }
                // A wake comes once, and the earliest asked for wins: ask again for the end.
                if let Some(until) = self.until {
                    cx.wake_at(until);
                }
            }
            Event::CloseRequested => cx.exit(),
            _ => {}
        }
    }

    fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, damage: Rect) {
        let pal = self.pal;
        let (w, h) = cx.size();
        p.fill(damage, pal.page);
        p.text(
            Face::Semibold,
            13.0,
            PAD,
            30.0,
            "Right-click the header to choose columns; drag a title to move it",
            pal.text,
            w - 2.0 * PAD,
        );
        let header = self.header(w);
        self.table.layout(header.w);
        let clip = p.clip(Rect::new(header.x, header.y, header.w, h - header.y));
        let hot = self
            .table
            .moving()
            .map(|m| table::HeaderHit::Title(m.column));
        table::draw_header(p, &pal, &self.table, header, hot, hot.is_some());
        for (n, entry) in self.rows.iter().enumerate() {
            let row = Rect::new(
                header.x,
                header.bottom() + n as f32 * ROW_H,
                header.w,
                ROW_H,
            );
            // Only the shown columns, each in its own cell wherever the user put it.
            for k in self.table.shown() {
                let ink = if k == 0 { pal.text } else { pal.muted };
                let align = self.table.columns()[k].align;
                table::draw_cell_text(p, self.table.cell(row, k), align, entry.cells[k], ink);
            }
        }
        table::draw_header_move(p, &pal, &self.table, header);
        p.restore(clip);
        if let Some(menu) = &mut self.menu {
            menu.draw(p, &pal, w, h);
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut seconds = None;
    let mut script = false;
    let mut path = std::env::temp_dir().join("mdshared-table-columns-example.ini");
    while let Some(a) = args.next() {
        match a.as_str() {
            "--seconds" => seconds = args.next().and_then(|s| s.parse().ok()),
            "--script" => script = true,
            "--settings" => path = args.next().map(PathBuf::from).unwrap_or(path),
            _ => {}
        }
    }
    let mut table = Table::new(vec![
        Column::new(NAME, "Name", 180.0).min(100.0).flex(1.0),
        Column::new(SIZE, "Size", 90.0).align(Align::Right),
        Column::new(ALLOCATED, "Allocated", 90.0).align(Align::Right),
        Column::new(FILES, "Files", 76.0).align(Align::Right),
        Column::new(MODIFIED, "Modified", 136.0),
        Column::new(ATTRIBUTES, "Attributes", 86.0),
    ])
    .with_pinned(&[NAME]);
    // The line the last run saved, if there is one; any text is safe to give the table.
    match settings::read(&path) {
        Ok(Some(text)) => {
            if let Some((_, line)) = settings::pairs(&text).find(|(key, _)| *key == KEY) {
                println!("loaded  {KEY}={line}");
                table.apply_setting(line);
            }
        }
        Ok(None) => println!("no settings yet at {}", path.display()),
        Err(e) => eprintln!("could not read {}: {e}", path.display()),
    }
    let titles: Vec<&str> = table
        .shown()
        .map(|k| table.columns()[k].title.as_str())
        .collect();
    println!("shown   {}", titles.join(", "));
    let mut demo = Demo {
        pal: LIGHT,
        table,
        rows: entries(),
        menu: None,
        path,
        until: None,
        seconds,
        script: script.then(|| (0, Instant::now())),
    };
    demo.sort_rows();
    let config = Config::new("mdshared-ui table columns")
        .size(760.0, 320.0)
        .min_size(520.0, 320.0)
        .app_id("mdshared-table-columns")
        .background_from_env();
    if let Err(e) = host::run(config, demo) {
        eprintln!("host: {e}");
        std::process::exit(1);
    }
}

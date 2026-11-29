//! A compose window: a message body in a `textarea::TextArea`, with a find bar the application
//! draws. Ctrl+F opens the bar (seeded with the selection), Enter and Shift+Enter (or F3 and
//! Shift+F3) go to the next and previous match, the two toggles are match case and whole word,
//! Replace and All replace one match or every one (each one undo step), and Escape closes the
//! bar. Try typing, Enter, Tab, Ctrl+Z and Ctrl+Y, the arrows and Page keys, double and triple
//! clicks, dragging past the bottom, the wheel and the scrollbar, the right-click menu, an input
//! method's composition, and resizing the window (the text at the top stays there).
//!
//! `cargo run -p mdshared-ui --features host --example textarea`
//! (`-- --seconds N` closes it after N seconds, for a smoke run; `-- --big` opens a megabyte.)

use std::time::{Duration, Instant};

use mdshared_ui::{
    cursor::Cursor,
    gfx::{Face, Painter, Rect},
    host::{self, App, Button, Config, Cx, Event},
    keys::KeyName,
    platform,
    textarea::{Area, AreaColors, FindOptions, Outcome, TextArea},
    textfield::{FieldArea, FieldColors, FieldHit, FieldInput, FieldOutcome, TextField},
    theme::{LIGHT, Palette},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    Body,
    Find,
    Replace,
}

/// The find bar's buttons, left to right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Btn {
    Case,
    Word,
    Prev,
    Next,
    Replace,
    All,
    Close,
}

const BUTTONS: [(Btn, &str, f32); 7] = [
    (Btn::Case, "Aa", 30.0),
    (Btn::Word, "W", 30.0),
    (Btn::Prev, "↑", 28.0),
    (Btn::Next, "↓", 28.0),
    (Btn::Replace, "Replace", 62.0),
    (Btn::All, "All", 36.0),
    (Btn::Close, "×", 26.0),
];

struct Compose {
    body: TextArea,
    find: TextField,
    find_input: FieldInput,
    replace: TextField,
    replace_input: FieldInput,
    bar: bool,
    options: FindOptions,
    focus: Focus,
    blink: Option<Duration>,
    quit_at: Option<Instant>,
}

const PAD: f32 = 16.0;
const HEADER: f32 = 64.0;
const BAR: f32 = 40.0;

impl Compose {
    fn bar_y(&self) -> f32 {
        HEADER
    }

    fn body_frame(&self, cx: &Cx<'_, ()>) -> Rect {
        let (w, h) = cx.size();
        let top = HEADER + if self.bar { BAR } else { 0.0 };
        Rect::new(PAD, top, (w - 2.0 * PAD).max(0.0), (h - top - PAD).max(0.0))
    }

    fn body_area(&self, cx: &Cx<'_, ()>) -> Area {
        Area::new(self.body_frame(cx).inset(8.0), Face::Ui, 14.0, cx.scale())
    }

    fn field_area(&self, cx: &Cx<'_, ()>, which: Focus) -> FieldArea {
        let y = self.bar_y() + 6.0;
        let x = if which == Focus::Find {
            PAD
        } else {
            PAD + 360.0
        };
        let w = if which == Focus::Find { 170.0 } else { 120.0 };
        let frame = Rect::new(x, y, w, 28.0);
        FieldArea::new(
            frame,
            FieldHit {
                area: frame.inset(6.0),
                face: Face::Ui,
                size: 13.0,
                scale: cx.scale(),
            },
        )
    }

    fn buttons(&self) -> Vec<(Btn, &'static str, Rect)> {
        let y = self.bar_y() + 6.0;
        let mut x = PAD + 176.0;
        let mut out = Vec::new();
        for (b, label, w) in BUTTONS {
            if b == Btn::Replace {
                x = PAD + 486.0;
            }
            out.push((b, label, Rect::new(x, y, w, 28.0)));
            x += w + 4.0;
        }
        out
    }

    fn status(&self) -> String {
        let s = self.body.find_status();
        if self.find.text().is_empty() {
            String::new()
        } else if s.total == 0 {
            "No results".into()
        } else {
            match s.current {
                Some(i) => format!("{} of {}", i + 1, s.total),
                None => format!("{} found", s.total),
            }
        }
    }

    fn refind(&mut self) {
        self.body.set_find(self.find.text(), self.options);
    }

    fn open_bar(&mut self, cx: &mut Cx<'_, ()>) {
        if let Some(seed) = self.body.find_seed().map(str::to_owned) {
            self.find.set_text(&seed);
        }
        self.find.select_all();
        self.bar = true;
        self.set_focus(cx, Focus::Find);
        self.refind();
        cx.request_redraw_all();
    }

    fn close_bar(&mut self, cx: &mut Cx<'_, ()>) {
        self.bar = false;
        self.body.clear_find();
        self.set_focus(cx, Focus::Body);
        cx.request_redraw_all();
    }

    fn set_focus(&mut self, cx: &mut Cx<'_, ()>, to: Focus) {
        if self.focus != to {
            cx.cancel_ime_composition();
            self.body.set_preedit(None);
            self.find.set_preedit(None);
            self.replace.set_preedit(None);
            self.focus = to;
            cx.request_redraw_all();
        }
    }

    fn button(&mut self, cx: &mut Cx<'_, ()>, b: Btn) {
        match b {
            Btn::Case => {
                self.options.match_case = !self.options.match_case;
                self.refind();
            }
            Btn::Word => {
                self.options.whole_word = !self.options.whole_word;
                self.refind();
            }
            Btn::Prev => {
                self.body.find_previous();
            }
            Btn::Next => {
                self.body.find_next();
            }
            Btn::Replace => {
                self.body.replace(self.replace.text());
            }
            Btn::All => {
                self.body.replace_all(self.replace.text());
            }
            Btn::Close => return self.close_bar(cx),
        }
        cx.request_redraw_all();
    }

    /// The find and replace fields' input; true when one of them took the event.
    fn bar_event(&mut self, cx: &mut Cx<'_, ()>, event: &Event) -> bool {
        if !self.bar {
            return false;
        }
        for which in [Focus::Find, Focus::Replace] {
            let area = self.field_area(cx, which);
            let focused = self.focus == which;
            let (field, input) = if which == Focus::Find {
                (&mut self.find, &mut self.find_input)
            } else {
                (&mut self.replace, &mut self.replace_input)
            };
            let outcome = input.on_event(cx, field, area, focused, event);
            if outcome == FieldOutcome::Focus {
                self.set_focus(cx, which);
            }
            if outcome == FieldOutcome::Edited && which == Focus::Find {
                self.refind();
                self.body.find_next();
                cx.request_redraw_all();
            }
            if outcome.taken() {
                return true;
            }
        }
        if let Event::Key(k) = event
            && self.focus != Focus::Body
        {
            match k.name {
                Some(KeyName::Enter) | Some(KeyName::F(3)) => {
                    if k.mods.shift {
                        self.body.find_previous();
                    } else if self.focus == Focus::Replace && k.name == Some(KeyName::Enter) {
                        self.body.replace(self.replace.text());
                    } else {
                        self.body.find_next();
                    }
                    cx.request_redraw_all();
                    return true;
                }
                Some(KeyName::Escape) => {
                    self.close_bar(cx);
                    return true;
                }
                Some(KeyName::Tab) => {
                    let next = if self.focus == Focus::Find {
                        Focus::Replace
                    } else {
                        Focus::Find
                    };
                    self.set_focus(cx, next);
                    return true;
                }
                _ => {}
            }
        }
        if let Event::Press {
            x,
            y,
            button: Button::Left,
            ..
        } = *event
            && let Some((b, _, _)) = self
                .buttons()
                .into_iter()
                .find(|(_, _, r)| r.contains(x, y))
        {
            self.button(cx, b);
            return true;
        }
        false
    }
}

impl App for Compose {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        if let Some(at) = self.quit_at {
            cx.wake_at(at);
        }
    }

    fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        match event {
            Event::Wake(now) if self.quit_at.is_some_and(|at| now >= at) => return cx.exit(),
            Event::CloseRequested => return cx.exit(),
            Event::Resize { .. } | Event::Focus(_) => cx.request_redraw_all(),
            _ => {}
        }
        if self.bar_event(cx, &event) {
            return;
        }
        let area = self.body_area(cx);
        let outcome = self
            .body
            .on_event(cx, area, self.focus == Focus::Body, &event);
        match outcome {
            Outcome::Focus => self.set_focus(cx, Focus::Body),
            Outcome::Find => self.open_bar(cx),
            Outcome::Edited if self.bar => cx.request_redraw_all(),
            _ => {}
        }
        if let Event::PointerMove { x, y } = event {
            let cursor = self.cursor(cx, (x, y));
            cx.set_cursor(cursor);
        }
        if !outcome.taken()
            && let Event::Key(k) = &event
            && k.name == Some(KeyName::Escape)
            && self.bar
        {
            self.close_bar(cx);
        }
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, ()>, name: &str) {
        let area = self.body_area(cx);
        if self.body.on_timer(cx, area, name).taken() {
            return;
        }
        let find = self.field_area(cx, Focus::Find);
        if self
            .find_input
            .on_timer(cx, &mut self.find, find, name)
            .taken()
        {
            return;
        }
        let replace = self.field_area(cx, Focus::Replace);
        self.replace_input
            .on_timer(cx, &mut self.replace, replace, name);
    }

    fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, _: Rect) {
        let pal: Palette = LIGHT;
        let (w, h) = cx.size();
        let window = Rect::new(0.0, 0.0, w, h);
        p.fill(window, pal.page);
        p.text(
            Face::Ui,
            13.0,
            PAD,
            22.0,
            "To: ada@example.org",
            pal.muted,
            w,
        );
        p.text(
            Face::Semibold,
            15.0,
            PAD,
            46.0,
            "Subject: notes on the parser",
            pal.text,
            w,
        );
        let window_focused = cx.focused();
        let mut ime = None;
        if self.bar {
            p.fill(
                Rect::new(0.0, self.bar_y(), w, BAR),
                mdshared_ui::gfx::mix(pal.page, pal.line, 0.25),
            );
            let colors = FieldColors {
                text: pal.text,
                placeholder: pal.muted,
                selection: pal.selection,
                caret: pal.text,
            };
            for which in [Focus::Find, Focus::Replace] {
                let a = self.field_area(cx, which);
                p.rbox(a.frame(), 5.0, pal.field);
                let focused = window_focused && self.focus == which;
                let (field, id, hint) = if which == Focus::Find {
                    (&mut self.find, "find", "Find")
                } else {
                    (&mut self.replace, "replace", "Replace with")
                };
                let on = field.blink_caret(cx.anim(), id, self.blink, focused);
                let caret = field.draw_with_caret(
                    p,
                    a.text().area,
                    Face::Ui,
                    13.0,
                    &colors,
                    hint,
                    focused,
                    on,
                );
                if self.focus == which {
                    ime = Some(caret);
                }
            }
            for (b, label, r) in self.buttons() {
                let lit = (b == Btn::Case && self.options.match_case)
                    || (b == Btn::Word && self.options.whole_word);
                p.rbox(r, 5.0, if lit { pal.accent } else { pal.field });
                let ink = if lit { pal.on_accent } else { pal.text };
                p.text_center(Face::Ui, 13.0, r, label, ink);
            }
            let status = self.status();
            p.text_right(
                Face::Ui,
                12.0,
                w - PAD,
                self.bar_y() + BAR / 2.0,
                &status,
                pal.muted,
            );
        }
        let frame = self.body_frame(cx);
        p.rbox(frame, 6.0, pal.field);
        let area = self.body_area(cx);
        let focused = window_focused && self.focus == Focus::Body;
        let caret = self.body.draw_blinking(
            p,
            cx.anim(),
            "body",
            self.blink,
            area,
            &AreaColors::from_palette(&pal),
            focused,
        );
        self.body.draw_bars(p, &pal, area, false);
        if self.focus == Focus::Body && !self.body.menu_open() {
            ime = caret;
        }
        if self.body.menu_open() || self.find_input.menu_open() || self.replace_input.menu_open() {
            ime = None;
        }
        cx.set_ime_focus(ime);
        let words = self.body.text().split_whitespace().count();
        p.text_right(
            Face::Ui,
            11.0,
            frame.right() - 4.0,
            frame.bottom() + 8.0,
            &format!("{words} words"),
            pal.muted,
        );
        self.find_input.draw_menu(p, &pal, window);
        self.replace_input.draw_menu(p, &pal, window);
        self.body.draw_menu(p, &pal, window);
    }
}

impl Compose {
    fn cursor(&mut self, cx: &mut Cx<'_, ()>, at: (f32, f32)) -> Cursor {
        if self.bar {
            for which in [Focus::Find, Focus::Replace] {
                let a = self.field_area(cx, which);
                let input = if which == Focus::Find {
                    &self.find_input
                } else {
                    &self.replace_input
                };
                if let Some(c) = input.cursor_at(a, at) {
                    return c;
                }
            }
        }
        let area = self.body_area(cx);
        cx.gfx()
            .and_then(|g| self.body.cursor_at(g, area, at))
            .unwrap_or(Cursor::Default)
    }
}

const LETTER: &str = "Dear Ada,

Thanks for the notes on the parser. I read them twice: the part about the cat flap was the \
most useful, and the table of cases made the tricky ones easy to follow.

\tA line indented with a tab.
\tAnother, to show the tab stops line up.

Some words in other scripts: café, İstanbul, 日本語のテキスト, مرحبا, and an emoji 😀.

A very long word to see it break: Pneumonoultramicroscopicsilicovolcanoconiosis\
Pneumonoultramicroscopicsilicovolcanoconiosis.

— Grace
";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut quit_at = None;
    let mut big = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--seconds" => {
                let secs: f64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(2.0);
                quit_at = Some(Instant::now() + Duration::from_secs_f64(secs.max(0.0)));
            }
            "--big" => big = true,
            _ => {}
        }
    }
    let text = if big {
        (0..20_000)
            .map(|i| format!("Line {i}: lorem ipsum dolor sit amet, consectetur adipiscing.\n"))
            .collect()
    } else {
        LETTER.to_owned()
    };
    host::run(
        Config::new("Text area")
            .size(720.0, 520.0)
            .min_size(480.0, 300.0),
        Compose {
            body: TextArea::with_text(&text)
                .placeholder("Write your message")
                .timer_name("body"),
            find: TextField::new(),
            find_input: FieldInput::new().timer_name("find"),
            replace: TextField::new(),
            replace_input: FieldInput::new().timer_name("replace"),
            bar: false,
            options: FindOptions::default(),
            focus: Focus::Body,
            blink: platform::caret_blink_time(),
            quit_at,
        },
    )?;
    Ok(())
}

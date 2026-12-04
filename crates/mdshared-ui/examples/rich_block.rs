//! A styled block with an input method, over a toy model: one paragraph of mixed styles, one
//! caret, and the three edits (typing, Backspace and Delete, a commit). It is the window to try
//! `richtext::block` and `richtext::ime` with a real input method, which no test can: type
//! Japanese or Chinese and watch the underlined preedit, the thick clause, the candidate list
//! standing beside the composition (not over it), the text after the caret moving along, a
//! commit with Enter and a cancel with Escape or by Backspacing to empty. Scroll the wheel while
//! composing (the candidate list follows), drag the window to a monitor at another scale, try
//! Win+. for emoji and a dead-key accent. A click places the caret and cancels a composition.
//!
//! The application's part is small, and is what mdmail does: ask `Composer::on_event` first, shape
//! with `compose` while it has a composition and `layout` otherwise, apply `Committed`, and give
//! `Cx::set_ime_focus` the composition's area in every draw.
//!
//! `cargo run -p mdshared-ui --features host --example rich_block`
//! (`-- --seconds N` closes it after N seconds, for a smoke run.)

use std::ops::Range;
use std::time::{Duration, Instant};

use mdshared_ui::{
    gfx::{Face, Painter, Rect},
    host::{self, App, Button, Config, Cx, Event},
    keys::{self, KeyName},
    richtext::{
        block::{
            BlockColors, BlockStyle, BlockText, Caret, Ink, InlineBox, RichLayouts, RunStyle, Span,
            Step, draw, draw_caret,
        },
        ime::{Composer, ImeOutcome, candidate_area},
    },
    theme::LIGHT,
};

const ID: u64 = 1;
const ORIGIN: (f32, f32) = (24.0, 56.0);

struct Demo {
    text: String,
    spans: Vec<Span>,
    revision: u64,
    caret: Caret,
    layouts: RichLayouts,
    composer: Composer,
    scroll: f32,
    quit_at: Option<Instant>,
}

impl Demo {
    fn boxes(&self) -> Vec<InlineBox> {
        self.text
            .char_indices()
            .filter(|&(_, c)| c == '\u{FFFC}')
            .map(|(i, _)| InlineBox::new(i as u64, i, 28.0, 18.0))
            .collect()
    }

    /// Puts `text` over `range` and the caret after it; the spans' ends follow.
    fn edit(&mut self, range: Range<usize>, text: &str) {
        let (a, b) = (
            range.start.min(self.text.len()),
            range.end.min(self.text.len()),
        );
        let map = |o: usize| {
            if o <= a {
                o
            } else if o >= b {
                o - (b - a) + text.len()
            } else {
                a
            }
        };
        self.text.replace_range(a..b, text);
        for s in &mut self.spans {
            s.range = map(s.range.start)..map(s.range.end);
        }
        self.spans.retain(|s| s.range.start < s.range.end);
        self.caret = Caret::at(a + text.len());
        self.revision += 1;
    }

    fn at(&self) -> (u64, Range<usize>) {
        (ID, self.caret.offset..self.caret.offset)
    }

    fn apply(&mut self, cx: &mut Cx<'_, ()>, out: ImeOutcome) -> bool {
        match out {
            ImeOutcome::Committed { replace, text, .. } => {
                self.layouts.end_composition();
                self.edit(replace, &text);
            }
            ImeOutcome::Ended { .. } => self.layouts.end_composition(),
            ImeOutcome::Composing => {}
            _ => return false,
        }
        cx.request_redraw_all();
        true
    }

    fn width(cx: &Cx<'_, ()>) -> f32 {
        (cx.size().0 - 2.0 * ORIGIN.0).max(100.0)
    }
}

fn style(pal_text: [u8; 3], link: [u8; 3]) -> BlockStyle {
    BlockStyle::new(17.0, pal_text, link)
}

impl App for Demo {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        if let Some(at) = self.quit_at {
            cx.wake_at(at);
        }
        cx.set_ime_focus(Some(Rect::new(ORIGIN.0, ORIGIN.1, 1.0, 20.0)));
    }

    fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        if let Event::Wake(now) = event
            && self.quit_at.is_some_and(|at| now >= at)
        {
            cx.exit();
            return;
        }
        // The input method first: it knows the composition, the application the selection.
        let at = self.at();
        let out = self.composer.on_event(cx, true, &event, at);
        if self.apply(cx, out) {
            return;
        }
        let composing = self.composer.composition().is_some();
        let (w, scale) = (Self::width(cx), cx.scale());
        let Some(block) = self.layouts.cached(ID, self.revision, w, scale) else {
            return;
        };
        match event {
            Event::Press {
                x,
                y,
                button: Button::Left,
                ..
            } => {
                if composing {
                    let out = self.composer.cancel();
                    cx.cancel_ime_composition();
                    self.apply(cx, out);
                }
                self.caret = block.hit_test(x - ORIGIN.0, y - ORIGIN.1 + self.scroll);
                cx.request_redraw_all();
            }
            Event::Wheel { dy, .. } => {
                self.scroll = (self.scroll - dy).max(0.0);
                cx.request_redraw_all();
            }
            Event::Key(k) if !composing => {
                let c = self.caret;
                let step = |s: Step| if let Step::To(c) = s { c } else { self.caret };
                match &k.name {
                    Some(KeyName::Left) => self.caret = step(block.left(c)),
                    Some(KeyName::Right) => self.caret = step(block.right(c)),
                    Some(KeyName::Home) => self.caret = block.line_start(c),
                    Some(KeyName::End) => self.caret = block.line_end(c),
                    Some(KeyName::Backspace) => {
                        let from = block.grapheme_before(c.offset);
                        self.edit(from..c.offset, "");
                    }
                    Some(KeyName::Delete) => {
                        let to = block.grapheme_after(c.offset);
                        self.edit(c.offset..to, "");
                    }
                    Some(KeyName::Escape) => cx.exit(),
                    _ => match k.text.as_deref() {
                        Some(t)
                            if keys::types_text(k.mods)
                                && !t.is_empty()
                                && !t.chars().any(char::is_control) =>
                        {
                            self.edit(c.offset..c.offset, t);
                        }
                        _ => return,
                    },
                }
                cx.request_redraw_all();
            }
            Event::CloseRequested => cx.exit(),
            _ => {}
        }
    }

    fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, _: Rect) {
        let (w, h) = cx.size();
        let pal = LIGHT;
        p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
        p.text(
            Face::Semibold,
            16.0,
            ORIGIN.0,
            22.0,
            "richtext::block with an input method",
            pal.text,
            w - 48.0,
        );
        let colors = BlockColors::from_palette(&pal);
        let boxes = self.boxes();
        let t = BlockText::new(&self.text, style(pal.text, pal.accent))
            .spans(&self.spans)
            .boxes(&boxes);
        let width = Self::width(cx);
        let block = match self.composer.composition() {
            Some(comp) => {
                self.layouts
                    .compose(&mut *p.gfx, ID, self.revision, width, cx.scale(), &t, comp)
            }
            None => self
                .layouts
                .layout(&mut *p.gfx, ID, self.revision, width, cx.scale(), &t),
        };
        let top = ORIGIN.1 - self.scroll;
        let viewport = Rect::new(0.0, ORIGIN.1 - 8.0, w, h - ORIGIN.1);
        let old = p.clip(Rect::new(0.0, viewport.y, w, viewport.h));
        draw(
            p,
            &block,
            ORIGIN.0,
            top,
            &colors,
            &[],
            Some((self.caret, cx.focused())),
        );
        for pb in block.boxes() {
            let r = Rect::new(ORIGIN.0 + pb.rect.x, top + pb.rect.y, pb.rect.w, pb.rect.h);
            p.fill(r, [150, 160, 180]);
        }
        let caret = draw_caret(p, &block, ORIGIN.0, top, self.caret, &colors, cx.focused());
        p.restore(old);
        // The input method's place, every frame: it follows the caret, the scroll and the scale,
        // and the host sends it to the system only when it has changed.
        let area = block
            .ime_area()
            .map_or(caret, |a| Rect::new(ORIGIN.0 + a.x, top + a.y, a.w, a.h));
        cx.set_ime_focus(candidate_area(area, viewport));
    }

    fn timer_fired(&mut self, _: &mut Cx<'_, ()>, _: &str) {}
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
    let text = "Type here with an input method: \u{FFFC} a picture stands in the line, and the \
                text goes on, with bold, italic and a link, so a wrapped line shows how the \
                preedit pushes the rest along instead of covering it.";
    let find = |needle: &str| {
        let i = text.find(needle).unwrap();
        i..i + needle.len()
    };
    let spans = vec![
        Span::new(find("bold"), RunStyle::default().bold()),
        Span::new(find("italic"), RunStyle::default().italic()),
        Span::new(find("a link"), RunStyle::default().link(1).ink(Ink::Link)),
    ];
    host::run(
        Config::new("richtext::block input method")
            .size(520.0, 360.0)
            .min_size(320.0, 240.0)
            .background_from_env(),
        Demo {
            text: text.into(),
            spans,
            revision: 1,
            caret: Caret::at(0),
            layouts: RichLayouts::new(),
            composer: Composer::new(),
            scroll: 0.0,
            quit_at,
        },
    )?;
    Ok(())
}

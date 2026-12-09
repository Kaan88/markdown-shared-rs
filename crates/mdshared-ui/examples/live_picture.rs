//! A picture that changes on every tick, with toolkit-drawn things over it, and what it costs:
//! the measured example of [`mdshared_ui::live_picture`] (roadmap CA11).
//!
//! `cargo run --release -p mdshared-ui --features host --example live_picture -- --seconds 5
//! --size 2560x1000`
//!
//! One window on the window host: a title row, and under it the picture, which fills the rest
//! of the window. The picture stands for a 3D view read back from the graphics card: four
//! frames of BGRA bytes are made once, at the picture's size in device px, and each tick
//! shows the next one, so every tick copies pixels the window did not hold. Over it the
//! toolkit draws a legend card with a shadow, a tooltip that moves, a readout whose text
//! changes every tick and a translucent status bar along the bottom. A tick asks for a
//! redraw of the picture's rectangle only: the title row is not drawn again, and on a steady
//! tick (the window's buffer is the one presented last, buffer age 1) not presented again
//! either; otherwise the host presents the whole window.
//!
//! Flags:
//!
//! - `--seconds N` closes the window after N seconds and prints the measurements (without
//!   it, they are printed when the window is closed).
//! - `--size WxH` is the picture's size in device px (1280x500 when left out). The window is
//!   that plus the title row; the system may refuse a window larger than the screen, and the
//!   size the window really had is printed.
//! - `--fps N` is how many ticks a second are asked for (60 when left out); `--fps 0` asks
//!   for the next tick as soon as one is presented, to see the most the loop can do.
//! - `--premultiplied` draws frames with alpha (`Format::Premultiplied`) instead of opaque.
//! - `--radius R` rounds the picture's corners by R logical px.
//! - `--headless` opens no window: it times the copy alone, and the overlays, into a bitmap
//!   of 2560x1000 and of 3840x1500 device px (or of the one `--size` given), at scale 1.
//!
//! The window never takes the keyboard and opens behind the window in use
//! (`Config::background`), so a run does not disturb whoever is working at the machine.
//!
//! What is printed, per tick, in milliseconds (median, 95th percentile, largest): `copy` is
//! `LivePicture::draw`, and with `--premultiplied` or `--radius` also the fill of the page
//! under the picture, which those need on every tick so as not to be laid over the last
//! frame; `overlay` is the toolkit's drawing over it; `present` is from the end of
//! `App::draw` to the host's report, which is the host's copy of the damaged rectangle into
//! the window's buffer and softbuffer's present of it, and also the host's housekeeping
//! between them (the child windows' plan, the window's sync, the present's bookkeeping), so
//! it is an upper bound on the present itself; `frame` is the three together.
//! Making the four frames is not in any of them (a real application gets its frame from
//! elsewhere). The process's CPU time is not read here: measure it from outside (the
//! feature's notes, docs/features/ca11-live-picture.md, give the command).

use std::time::{Duration, Instant};

use mdshared_text::Bitmap;
use mdshared_ui::chrome::{self, WinButton};
use mdshared_ui::controls::display;
use mdshared_ui::gfx::{Face, Gfx, Painter, Rect};
use mdshared_ui::host::{self, App, Button, Config, Cx, Event, Presented};
use mdshared_ui::live_picture::{self, Fit, Format, Frame, LivePicture};
use mdshared_ui::theme::{DARK, Palette};

/// How many different frames are made and shown in turn.
const FRAMES: usize = 4;
/// Ticks left out of the numbers at the start: the first frames lay out text for the first
/// time and touch memory for the first time.
const WARM_UP: u64 = 10;

/// `FRAMES` frames of `w` by `h` BGRA pixels, each a pattern of moving bands so that no two
/// are alike. With `alpha`, the pixels are premultiplied and translucent in squares.
fn make_frames(w: u32, h: u32, alpha: bool) -> Vec<Vec<u8>> {
    (0..FRAMES as u32)
        .map(|k| {
            let mut bytes = vec![0_u8; w as usize * h as usize * 4];
            for (i, px) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (i as u32 % w, i as u32 / w);
                let b = ((x + k * 96) >> 2) as u8;
                let g = ((y + k * 64) >> 2) as u8;
                let r = (((x + y) >> 3) + k * 48) as u8;
                let a = if alpha && ((x >> 6) + (y >> 6)) % 2 == 0 {
                    128
                } else {
                    255
                };
                let pre = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
                *px = [pre(b), pre(g), pre(r), a];
            }
            bytes
        })
        .collect()
}

/// What the toolkit draws over the picture `map` on tick `tick`: a card, a tooltip, a
/// readout and a status bar. All of it lies inside `map`.
fn overlays(p: &mut Painter, pal: &Palette, map: Rect, tick: u64, size: (u32, u32)) {
    // A legend: a card with a shadow, a heading and four swatches with their labels.
    let card = Rect::new(map.x + 16.0, map.y + 16.0, 220.0, 156.0);
    p.shadow(card, 8.0, pal.dark);
    display::draw_card(p, pal, card, false);
    let inner = display::card_content(card);
    p.text(
        Face::Semibold,
        13.0,
        inner.x,
        inner.y + 10.0,
        "Legend",
        pal.text,
        inner.w,
    );
    let rows = [
        ("Documents", pal.accent),
        ("Pictures", pal.folder),
        ("Programs", pal.warn),
        ("Everything else", pal.muted),
    ];
    for (i, (label, colour)) in rows.into_iter().enumerate() {
        let cy = inner.y + 36.0 + i as f32 * 26.0;
        p.rbox(Rect::new(inner.x, cy - 7.0, 14.0, 14.0), 3.0, colour);
        p.text(
            Face::Ui,
            13.0,
            inner.x + 24.0,
            cy,
            label,
            pal.text,
            inner.w - 24.0,
        );
    }

    // A tooltip that follows something moving: it crosses the middle and comes back.
    let span = (map.w - 260.0).max(1.0);
    let step = (tick % 240) as f32 / 240.0;
    let along = if step < 0.5 {
        step * 2.0
    } else {
        2.0 - step * 2.0
    };
    let tip = Rect::new(
        map.x + 20.0 + along * (span - 20.0),
        map.cy() - 24.0,
        220.0,
        48.0,
    );
    p.shadow(tip, 6.0, pal.dark);
    p.frame(tip, 6.0, pal.popup, pal.popup_line);
    p.text(
        Face::Semibold,
        13.0,
        tip.x + 12.0,
        tip.y + 16.0,
        "C:\\Users\\Example\\Videos",
        pal.text,
        tip.w - 24.0,
    );
    p.text(
        Face::Ui,
        12.0,
        tip.x + 12.0,
        tip.y + 34.0,
        "48.2 GB in 1,204 files",
        pal.muted,
        tip.w - 24.0,
    );

    // A readout whose text is new on every tick, top right.
    let readout = Rect::new(map.right() - 236.0, map.y + 16.0, 220.0, 28.0);
    p.rbox_a(readout, 14.0, pal.popup, 0.85);
    let text = format!("tick {tick}  {} x {} px", size.0, size.1);
    p.text_center(Face::Ui, 12.0, readout, &text, pal.text);

    // A translucent status bar along the bottom, the picture showing through.
    let bar = Rect::new(map.x, map.bottom() - 28.0, map.w, 28.0);
    p.fill_a(bar, pal.bar, 0.8);
    p.text(
        Face::Ui,
        12.0,
        bar.x + 16.0,
        bar.cy(),
        "Drawn by the toolkit over a frame that changes every tick",
        pal.muted,
        bar.w - 32.0,
    );
}

/// The times of one kind of step, in milliseconds, one for each measured tick.
#[derive(Default)]
struct Times(Vec<f32>);

impl Times {
    fn add(&mut self, d: Duration) {
        self.0.push(d.as_secs_f32() * 1000.0);
    }

    /// The median, the 95th percentile and the largest, or zeros when there are none.
    fn summary(&self) -> (f32, f32, f32) {
        let mut v = self.0.clone();
        v.sort_by(f32::total_cmp);
        let at = |q: f32| v.get(((v.len() as f32 - 1.0) * q).round() as usize);
        match (at(0.5), at(0.95), v.last()) {
            (Some(&m), Some(&p), Some(&x)) => (m, p, x),
            _ => (0.0, 0.0, 0.0),
        }
    }

    fn line(&self, name: &str) -> String {
        let (median, p95, max) = self.summary();
        format!("  {name:<28} {median:>8.3} {p95:>8.3} {max:>8.3}")
    }
}

struct Demo {
    pal: Palette,
    live: LivePicture,
    alpha: bool,
    /// Whether the page is filled under the picture on every tick: with `--premultiplied` or
    /// `--radius`, where the picture is laid over what the bitmap holds and would otherwise
    /// be laid over its own last frame and the last overlays. A square opaque picture
    /// replaces every pixel it covers and needs no fill.
    clear: bool,
    /// The frames shown in turn and the device size they were made for.
    frames: Vec<Vec<u8>>,
    made_for: (u32, u32),
    /// The picture's size asked for with `--size`, device px.
    want: (u32, u32),
    fps: u32,
    seconds: Option<u64>,
    close_hover: bool,
    close_pressed: bool,
    /// How many ticks have been asked for; the frame shown is this modulo `FRAMES`.
    tick: u64,
    /// When the next tick is due, with `fps` above zero.
    due: Option<Instant>,
    /// The tick a redraw of the picture alone was asked for and not yet drawn.
    asked: bool,
    /// The times read in the last `draw` of a tick: its start, after the copy, at its end.
    drawn: Option<(Instant, Instant, Instant)>,
    copy: Times,
    overlay: Times,
    present: Times,
    frame: Times,
    /// The end of the first and of the last measured present.
    span: Option<(Instant, Instant)>,
    /// The window's size and scale when it last drew, for the report.
    seen: ((f32, f32), f32),
    printed: bool,
}

impl Demo {
    /// The picture's rectangle: everything under the title row.
    fn map(size: (f32, f32)) -> Rect {
        Rect::new(
            0.0,
            chrome::TITLE_H,
            size.0,
            (size.1 - chrome::TITLE_H).max(0.0),
        )
    }

    /// Makes the frames again when the picture's device size is not the one they have.
    fn fit_frames(&mut self, size: (f32, f32), scale: f32) {
        let Some(dev) = live_picture::device_size(Demo::map(size), scale) else {
            return;
        };
        if dev != self.made_for {
            self.frames = make_frames(dev.0, dev.1, self.alpha);
            self.made_for = dev;
        }
    }

    /// The device row the picture starts on at `scale`: where the title row ends, as the
    /// painter rounds its edge.
    fn picture_top(scale: f32) -> f32 {
        (chrome::TITLE_H * scale).round()
    }

    /// The picture's rectangle with its top moved onto the device row the picture starts on,
    /// half a device pixel in: the host rounds damage outwards to whole device px, and the
    /// title row's height need not be a whole number of device px (40 logical px at a scale
    /// of 4/3 is 53.3), so a redraw of [`map`](Self::map) itself could take in the title
    /// row's last device row. This one starts on the picture's first row at every scale.
    fn tick_rect(size: (f32, f32), scale: f32) -> Rect {
        let map = Demo::map(size);
        let top = (Demo::picture_top(scale) + 0.5) / scale;
        Rect::new(map.x, top, map.w, (map.bottom() - top).max(0.0))
    }

    /// Shows the next frame: asks for the picture's rectangle only.
    fn next_tick(&mut self, cx: &mut Cx<'_, ()>) {
        self.tick += 1;
        self.asked = true;
        cx.request_redraw(Demo::tick_rect(cx.size(), cx.scale()));
    }

    fn report(&mut self) {
        if self.printed {
            return;
        }
        self.printed = true;
        let ((w, h), scale) = self.seen;
        let dev = |v: f32| (v * scale).round() as u32;
        println!(
            "live_picture: window {} x {} device px at scale {scale}, picture {} x {} \
             (asked {} x {}), {}, {} ticks a second asked",
            dev(w),
            dev(h),
            self.made_for.0,
            self.made_for.1,
            self.want.0,
            self.want.1,
            if self.alpha {
                "premultiplied"
            } else {
                "opaque"
            },
            self.fps,
        );
        let n = self.frame.0.len();
        let rate = match self.span {
            Some((first, last)) if n > 1 && last > first => {
                (n - 1) as f32 / (last - first).as_secs_f32()
            }
            _ => 0.0,
        };
        println!(
            "  {n} ticks measured after {WARM_UP} left out (each drew the picture only), {rate:.1} a second presented"
        );
        println!(
            "  {:<28} {:>8} {:>8} {:>8}",
            "milliseconds", "median", "p95", "max"
        );
        let copy = if self.clear {
            "copy (page fill + draw)"
        } else {
            "copy (LivePicture::draw)"
        };
        println!("{}", self.copy.line(copy));
        println!("{}", self.overlay.line("overlay (toolkit drawing)"));
        println!("{}", self.present.line("present (host, incl. upkeep)"));
        println!("{}", self.frame.line("frame (the three together)"));
    }
}

impl App for Demo {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        // The size asked for is in device px and the scale is known only now: ask for the
        // window that gives the picture that size. The system may give less.
        let title = (chrome::TITLE_H * cx.scale()).round() as u32;
        let size = winit::dpi::PhysicalSize::new(self.want.0, self.want.1 + title);
        let _ = cx.window().request_inner_size(size);
        if let Some(s) = self.seconds {
            cx.timer_at("close", cx.now() + Duration::from_secs(s));
        }
        if self.fps > 0 {
            self.due = Some(cx.now());
            cx.timer_at("tick", cx.now());
        } else {
            self.next_tick(cx);
        }
    }

    fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        let close = chrome::win_button_rect(cx.size().0, 0);
        match event {
            // Made here and not in `draw`, so that no tick's time holds it.
            Event::Resize { .. } | Event::Scale(_) => {
                self.fit_frames(cx.size(), cx.scale());
                cx.request_redraw_all();
            }
            Event::PointerMove { x, y } => {
                let over = close.contains(x, y);
                if over != self.close_hover {
                    self.close_hover = over;
                    cx.request_redraw(close);
                }
            }
            Event::PointerLeave if self.close_hover => {
                self.close_hover = false;
                cx.request_redraw(close);
            }
            Event::Press {
                x,
                y,
                button: Button::Left,
                ..
            } => {
                if close.contains(x, y) {
                    self.close_pressed = true;
                    cx.request_redraw(close);
                } else if y < chrome::TITLE_H {
                    cx.drag_window();
                }
            }
            Event::Release {
                x,
                y,
                button: Button::Left,
            } if self.close_pressed => {
                self.close_pressed = false;
                cx.request_redraw(close);
                if close.contains(x, y) {
                    self.report();
                    cx.exit();
                }
            }
            Event::PressLost {
                button: Button::Left,
            } => {
                self.close_pressed = false;
                cx.request_redraw(close);
            }
            Event::Focus(_) => cx.request_redraw(Rect::new(0.0, 0.0, cx.size().0, chrome::TITLE_H)),
            Event::CloseRequested => {
                self.report();
                cx.exit();
            }
            _ => {}
        }
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, ()>, name: &str) {
        match name {
            "close" => {
                self.report();
                cx.exit();
            }
            "tick" => {
                self.next_tick(cx);
                // Keep the beat: the next tick is one period after this one was due, or now
                // when the loop has fallen behind.
                let period = Duration::from_secs_f64(1.0 / f64::from(self.fps.max(1)));
                let next = (self.due.unwrap_or(cx.now()) + period).max(cx.now());
                self.due = Some(next);
                cx.timer_at("tick", next);
            }
            _ => {}
        }
    }

    fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, damage: Rect) {
        let pal = self.pal;
        let size = cx.size();
        let map = Demo::map(size);
        self.seen = (size, cx.scale());
        // Where the damage starts and the title row ends, compared in device px: the damage
        // is whole device px handed over in logical px, which at a fractional scale need
        // not meet the title row's logical edge exactly.
        let scale = p.scale;
        let title_end = Demo::picture_top(scale);
        let starts = (damage.y * scale).round();
        // The title row, only when the damage reaches it: a tick's does not.
        if starts < title_end {
            let title = Rect::new(0.0, 0.0, size.0, chrome::TITLE_H);
            p.fill(title, pal.title);
            let ink = if cx.focused() { pal.text } else { pal.muted };
            p.text(
                Face::Semibold,
                13.0,
                16.0,
                title.cy(),
                cx.title(),
                ink,
                400.0,
            );
            if !chrome::NATIVE_FRAME {
                chrome::draw_win_button(
                    p,
                    &pal,
                    WinButton::Close,
                    chrome::win_button_rect(size.0, 0),
                    cx.maximized(),
                    self.close_hover,
                    self.close_pressed,
                );
            }
        }
        if (damage.bottom() * scale).round() <= title_end {
            return;
        }
        // A frame of another size than the picture (a resize the frames have not followed
        // yet) is cut, so the page shows where it does not reach.
        let fits = live_picture::device_size(map, p.scale) == Some(self.made_for);
        if !fits {
            self.fit_frames(size, p.scale);
            p.fill(map, pal.page);
        }
        let bytes = &self.frames[self.tick as usize % FRAMES];
        let frame = Frame::new(bytes, self.made_for.0, self.made_for.1);
        let begun = Instant::now();
        // The page under a picture that is laid over the bitmap (see `clear`), timed with
        // the copy: it is part of what such a picture costs.
        if self.clear && fits {
            p.fill(map, pal.page);
        }
        self.live.draw(p, frame, map);
        let copied = Instant::now();
        overlays(p, &pal, map, self.tick, self.made_for);
        let done = Instant::now();
        // Only a tick's own frame is measured: one that drew the picture and nothing else.
        let alone = self.asked && fits && starts >= title_end;
        self.asked = false;
        self.drawn = alone.then_some((begun, copied, done));
    }

    fn presented(&mut self, cx: &mut Cx<'_, ()>, report: &Presented) {
        if report.repeat {
            return;
        }
        if let Some((begun, copied, done)) = self.drawn.take()
            && report.ok
            && self.tick > WARM_UP
        {
            self.copy.add(copied - begun);
            self.overlay.add(done - copied);
            self.present.add(report.at - done);
            self.frame.add(report.at - begun);
            let first = self.span.map_or(report.at, |s| s.0);
            self.span = Some((first, report.at));
        }
        if self.fps == 0 {
            self.next_tick(cx);
        }
    }
}

/// Times `run` `rounds` times and prints the median and the least, in milliseconds, with the
/// megabytes a second the median is for `bytes` bytes.
fn time(name: &str, rounds: usize, bytes: usize, mut run: impl FnMut(usize)) {
    let mut times = Times::default();
    for round in 0..rounds {
        let begun = Instant::now();
        run(round);
        times.add(begun.elapsed());
    }
    let (median, _, _) = times.summary();
    let least = times.0.iter().copied().fold(f32::INFINITY, f32::min);
    let rate = bytes as f32 / 1.0e6 / (median / 1000.0);
    println!("  {name:<46} {median:>8.3} {least:>8.3} {rate:>9.0}");
}

/// No window: the copy alone, its variants and the overlays, into a bitmap of `w` by `h`.
fn headless(w: u32, h: u32) {
    let mut bmp = Bitmap::new(w, h);
    let mut gfx = Gfx::new();
    let whole = Rect::new(0.0, 0.0, w as f32, h as f32);
    let opaque = make_frames(w, h, false);
    let bytes = w as usize * h as usize * 4;
    println!(
        "headless, {w} x {h} device px at scale 1, {:.1} MB a frame",
        bytes as f32 / 1.0e6
    );
    println!(
        "  {:<46} {:>8} {:>8} {:>9}",
        "milliseconds", "median", "least", "MB/s"
    );

    time("memcpy of the frame (the floor)", 200, bytes, |i| {
        bmp.pixels.copy_from_slice(&opaque[i % FRAMES]);
    });
    let live = LivePicture::default();
    time("LivePicture, opaque, same size", 200, bytes, |i| {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        live.draw(&mut p, Frame::new(&opaque[i % FRAMES], w, h), whole);
    });
    time(
        "LivePicture, opaque, same size, radius 8",
        200,
        bytes,
        |i| {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            live.radius(8.0)
                .draw(&mut p, Frame::new(&opaque[i % FRAMES], w, h), whole);
        },
    );
    let (hw, hh) = (w / 2, h / 2);
    let half = make_frames(hw, hh, false);
    time("LivePicture, opaque, stretched from half", 50, bytes, |i| {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        let frame = Frame::new(&half[i % FRAMES], hw, hh);
        live.fit(Fit::Stretch).draw(&mut p, frame, whole);
    });
    let translucent = make_frames(w, h, true);
    let blended = LivePicture::new(Format::Premultiplied);
    time("LivePicture, premultiplied, same size", 50, bytes, |i| {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        blended.draw(&mut p, Frame::new(&translucent[i % FRAMES], w, h), whole);
    });
    time("the overlays of the windowed run", 200, 0, |i| {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        overlays(&mut p, &DARK, whole, i as u64, (w, h));
    });
    // What the window host does next with a damaged rectangle, written again here because
    // the host's own function is private: BGRA bytes into the window buffer's u32 pixels.
    let mut window = vec![0_u32; w as usize * h as usize];
    time(
        "bytes to a u32 window buffer (as the host)",
        200,
        bytes,
        |_| {
            for (d, px) in window.iter_mut().zip(bmp.pixels.as_chunks::<4>().0) {
                *d = u32::from_le_bytes(*px);
            }
        },
    );
    // Keep the results alive so the copies cannot be thrown away as unused.
    println!(
        "  (checksum {})",
        window[window.len() / 2] ^ u32::from(bmp.pixels[bytes / 2])
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (mut seconds, mut size, mut fps) = (None, None, 60_u32);
    let (mut alpha, mut radius, mut windowless) = (false, 0.0_f32, false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--seconds" => seconds = args.next().and_then(|s| s.parse().ok()),
            "--size" => {
                size = args.next().and_then(|s| {
                    let (w, h) = s.split_once(['x', 'X'])?;
                    Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))
                });
            }
            "--fps" => fps = args.next().and_then(|s| s.parse().ok()).unwrap_or(60),
            "--premultiplied" => alpha = true,
            "--radius" => radius = args.next().and_then(|s| s.parse().ok()).unwrap_or(0.0),
            "--headless" => windowless = true,
            _ => {}
        }
    }
    // A size a bitmap can hold and a person can wait for.
    let size = size.map(|(w, h)| (w.clamp(64, 8192), h.clamp(64, 8192)));
    if windowless {
        match size {
            Some((w, h)) => headless(w, h),
            None => {
                headless(2560, 1000);
                headless(3840, 1500);
            }
        }
        return;
    }
    let want = size.unwrap_or((1280, 500));
    let format = if alpha {
        Format::Premultiplied
    } else {
        Format::Opaque
    };
    let app = Demo {
        pal: DARK,
        live: LivePicture::new(format).radius(radius),
        alpha,
        clear: alpha || radius > 0.0 || radius.is_nan(),
        frames: Vec::new(),
        made_for: (0, 0),
        want,
        fps: fps.min(1000),
        seconds,
        close_hover: false,
        close_pressed: false,
        tick: 0,
        due: None,
        asked: false,
        drawn: None,
        copy: Times::default(),
        overlay: Times::default(),
        present: Times::default(),
        frame: Times::default(),
        span: None,
        seen: ((0.0, 0.0), 1.0),
        printed: false,
    };
    // The size is set in device px once the scale is known (`start`); the window never takes
    // the keyboard and opens behind the window in use.
    let config = Config::new("Live picture")
        .size(want.0 as f32, want.1 as f32 + chrome::TITLE_H)
        .min_size(320.0, 200.0)
        .app_id("mdshared-live-picture")
        .dark(true)
        .background(true);
    if let Err(e) = host::run(config, app) {
        eprintln!("live_picture: {e}");
        std::process::exit(1);
    }
}

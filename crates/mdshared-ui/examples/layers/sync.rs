//! The sync check: do the window's own pixels (softbuffer's copy of the frame) and the layers'
//! composition change reach the screen in the same composed picture?
//!
//! Each frame moves a layer's slot (7 px down while scrolling; with `--resize` the window
//! shrinks and grows and the slot stays 60 px from its right and bottom edges). The frame draws
//! a magenta marker beside the slot's top-left corner, in the toolkit's bitmap; the layer's
//! content, a swap chain, has a green line along its top and left edges. After each present the
//! application reads every picture Windows.Graphics.Capture delivers of its own window until
//! one shows the frame settled, and counts the pictures in which the marker's row is not the
//! content's row (or, resizing, its column the content's column). A random wait of 0 to 7.5 ms
//! follows, so that the frames are spread over the display's refresh period. An opaque card
//! with a blended band round it lies over part of the slot, so that every frame also keys and
//! uploads pixels to the front surface.
//!
//! `--control` draws the marker one step behind on purpose: every frame must then be counted
//! as mismatched, which shows the check sees a one-step lag.
//!
//! A run is reported INVALID when no two pictures the capture delivered were closer than one
//! and a half refresh periods of the window's monitor: with the display asleep (it sleeps
//! after some minutes without input) the capture comes every second refresh or slower and the
//! counts are not a measurement of the two paths. Run it with the display awake.

use std::time::{Duration, Instant};

use mdshared_ui::gfx::{Painter, Rect, Rgb};
use mdshared_ui::host::{App, Config, Cx, Event, LayerId, Presented};
use winit::dpi::PhysicalSize;

use super::capture::{Capture, Shot, write_png};
use super::content::Chain;

pub const SLOT_W: i32 = 300;
pub const SLOT_H: i32 = 150;
const STUB: i32 = 30;
const BG: Rgb = [96, 96, 96];
const GROUND: Rgb = [40, 40, 40];
const MARKER: Rgb = [255, 0, 255];
const EDGE: Rgb = [0, 255, 0];
const FILL: Rgb = [0, 90, 200];
const CARD: Rgb = [228, 228, 232];

/// The content's picture: a solid fill with a 1 px line along its top and its left edge.
pub fn content_pixels(w: i32, h: i32) -> Vec<u32> {
    let px =
        |c: Rgb| 0xff00_0000 | (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2]);
    let mut out = vec![px(FILL); (w * h) as usize];
    for x in 0..w {
        out[x as usize] = px(EDGE);
    }
    for y in 0..h {
        out[(y * w) as usize] = px(EDGE);
    }
    out
}

pub struct Opts {
    pub frames: usize,
    pub resize: bool,
    pub software: bool,
    pub jitter: bool,
    pub control: bool,
    pub label: String,
}

/// Where the marker and the content's edge are in a captured picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Marks {
    ym: Option<i32>,
    yv: Option<i32>,
    xm: Option<i32>,
    xv: Option<i32>,
}

fn near(p: [u8; 3], c: Rgb) -> bool {
    // `p` is blue, green, red.
    p[0].abs_diff(c[2]) < 24 && p[1].abs_diff(c[1]) < 24 && p[2].abs_diff(c[0]) < 24
}

fn marks(shot: &Shot) -> Marks {
    let (w, h) = (shot.w, shot.h);
    let mut rows_m = vec![0u32; h];
    let mut cols_m = vec![0u32; w];
    let mut rows_v = vec![0u32; h];
    let mut cols_v = vec![0u32; w];
    for y in 0..h {
        let row = &shot.px[y * w * 4..(y + 1) * w * 4];
        for (x, p) in row.as_chunks::<4>().0.iter().enumerate() {
            let p = [p[0], p[1], p[2]];
            if near(p, MARKER) {
                rows_m[y] += 1;
                cols_m[x] += 1;
            } else if near(p, EDGE) {
                rows_v[y] += 1;
                cols_v[x] += 1;
            }
        }
    }
    let best = |v: &[u32], least: u32| {
        let (i, &n) = v
            .iter()
            .enumerate()
            .max_by_key(|(i, n)| (**n, usize::MAX - *i))?;
        (n >= least).then_some(i as i32)
    };
    Marks {
        ym: best(&rows_m, 15),
        xm: best(&cols_m, 15),
        yv: best(&rows_v, 60),
        xv: best(&cols_v, 20),
    }
}

#[derive(Default)]
struct Tally {
    shots: usize,
    unreadable: usize,
    mismatch_shots: usize,
    gdi_ahead: usize,
    layer_ahead: usize,
    frames_mismatched: usize,
    timeouts: usize,
    /// Resize only: pictures in which the marker or the content was not where the picture's
    /// own size puts the slot.
    marker_loose: usize,
    content_loose: usize,
    frames_loose: usize,
    worst: i32,
    /// The host's work for the layers after each present, microseconds.
    host_us: Vec<f64>,
    whole_frames: usize,
    committed: usize,
    uploaded: u64,
    /// The capture's time stamp of the last picture read, and the least gap between two
    /// pictures read one after the other, both in the capture's 100 ns units.
    last_shot: Option<i64>,
    least_gap: Option<i64>,
}

pub struct Sync {
    o: Opts,
    layer: Option<LayerId>,
    chain: Option<Chain>,
    cap: Option<Capture>,
    running: bool,
    n: usize,
    /// Device size of the client area the last frame was drawn at.
    drawn: (i32, i32),
    base: (i32, i32),
    /// The size frame `n` must be drawn at (resize only).
    target: (i32, i32),
    /// Where the client area's origin is in a picture, and how much larger a picture is.
    origin: (i32, i32),
    extra: (i32, i32),
    tally: Tally,
    rng: u64,
    csv: String,
    rebuilds: usize,
    /// The refresh period of the window's monitor in milliseconds, when the system says it.
    refresh_ms: Option<f64>,
}

/// Whether a run whose capture delivered no two pictures closer than `least_gap_ms` measured
/// anything, at the refresh period `refresh_ms`: `Some(false)` at one and a half periods or
/// more (the capture came every second refresh or slower: a display asleep), `None` when
/// either is unknown.
fn cadence_valid(least_gap_ms: Option<f64>, refresh_ms: Option<f64>) -> Option<bool> {
    let (gap, period) = (least_gap_ms?, refresh_ms?);
    (period > 0.0).then_some(gap < 1.5 * period)
}

impl Sync {
    pub fn new(o: Opts) -> Sync {
        Sync {
            o,
            layer: None,
            chain: None,
            cap: None,
            running: false,
            n: 0,
            drawn: (0, 0),
            base: (0, 0),
            target: (0, 0),
            origin: (0, 0),
            extra: (0, 0),
            tally: Tally::default(),
            rng: 0x2545_f491_4f6c_dd1d,
            csv: String::from("frame,shot_time,shot_w,shot_h,ym,yv,xm,xv,expect_x,expect_y\n"),
            rebuilds: 0,
            refresh_ms: None,
        }
    }

    pub fn config(&self) -> Config {
        Config::new("layers sync")
            .size(1000.0, 760.0)
            .min_size(300.0, 300.0)
            .layers(true)
            .layers_software(self.o.software)
            .background_from_env()
    }

    /// The slot's left and top in device px for frame `n` in a client area of `size`.
    fn slot(&self, n: usize, size: (i32, i32)) -> (i32, i32) {
        if self.o.resize {
            (size.0 - 60 - SLOT_W, size.1 - 60 - SLOT_H)
        } else {
            let mut range = (size.1 - 100).max(8);
            while range % 7 == 0 || range % 2 == 0 {
                range -= 1;
            }
            (200, 40 + ((7 * n as i32) % range))
        }
    }

    /// The card that lies over part of the slot, device px: fixed in the window while the slot
    /// scrolls under it, moving with the slot while the window is resized.
    fn card(&self, n: usize, size: (i32, i32)) -> (i32, i32, i32, i32) {
        if self.o.resize {
            let (l, t) = self.slot(n, size);
            (l + 180, t + 60, l + 180 + 100, t + 60 + 70)
        } else {
            (380, 300, 620, 520)
        }
    }

    fn size_for(&self, n: usize) -> (i32, i32) {
        if !self.o.resize {
            return self.base;
        }
        // A triangle wave: 40 steps smaller, 40 steps back.
        let k = (n % 80) as i32;
        let t = if k <= 40 { k } else { 80 - k };
        (self.base.0 - 3 * t, self.base.1 - 2 * t)
    }

    fn random(&mut self) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Gives the layer its content: a swap chain with the edge picture in both its buffers.
    fn attach(&mut self, cx: &mut Cx<'_, ()>) -> Result<(), String> {
        let layer = self.layer.ok_or("no layer")?;
        let target = cx.layer_target(layer).map_err(|e| e.to_string())?;
        let chain =
            Chain::attach(&target, SLOT_W as u32, SLOT_H as u32).map_err(|e| e.to_string())?;
        let picture = content_pixels(SLOT_W, SLOT_H);
        for _ in 0..2 {
            chain.show(&picture).map_err(|e| e.to_string())?;
        }
        cx.commit_layers().map_err(|e| e.to_string())?;
        println!(
            "device: {} (generation {})",
            if target.software {
                "software rasterizer (WARP)"
            } else {
                "hardware"
            },
            target.generation
        );
        self.chain = Some(chain);
        Ok(())
    }

    /// Asks for frame `n`: a redraw of what the slot's move changes, or the next size.
    fn ask(&mut self, cx: &mut Cx<'_, ()>) {
        self.target = self.size_for(self.n);
        if self.o.resize {
            // From inside `App::presented`: the host turns its loop for the size it took.
            let size = PhysicalSize::new(self.target.0 as u32, self.target.1 as u32);
            let _ = cx.window().request_inner_size(size);
            return;
        }
        let s = cx.scale();
        let (_, old) = self.slot(self.n.saturating_sub(1), self.base);
        let (l, new) = self.slot(self.n, self.base);
        for t in [old - 7, old, new] {
            cx.request_redraw(Rect::new(
                (l - STUB - 2) as f32 / s,
                (t - STUB - 2) as f32 / s,
                (SLOT_W + STUB + 4) as f32 / s,
                (SLOT_H + STUB + 4) as f32 / s,
            ));
        }
    }

    /// Reads every waiting picture until one shows frame `n` settled, or 250 ms pass.
    fn watch(&mut self) {
        let Some(mut cap) = self.cap.take() else {
            return;
        };
        let (l, t) = self.slot(self.n, self.target);
        let want = (l + self.origin.0, t + self.origin.1);
        let until = Instant::now() + Duration::from_millis(250);
        let mut frame_bad = false;
        let mut frame_loose = false;
        let mut settled = false;
        // The control's marker is one step behind for good: it settles there.
        let lag = if self.o.control && !self.o.resize {
            7
        } else {
            0
        };
        while Instant::now() < until && !settled {
            let Some(shot) = cap.poll() else {
                std::thread::sleep(Duration::from_micros(200));
                continue;
            };
            let m = marks(&shot);
            self.tally.shots += 1;
            if let Some(last) = self.tally.last_shot {
                let gap = shot.time - last;
                if gap > 0 {
                    self.tally.least_gap = Some(self.tally.least_gap.map_or(gap, |g| g.min(gap)));
                }
            }
            self.tally.last_shot = Some(shot.time);
            let f = |v: Option<i32>| v.map_or(String::new(), |v| v.to_string());
            self.csv.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{}\n",
                self.n,
                shot.time,
                shot.w,
                shot.h,
                f(m.ym),
                f(m.yv),
                f(m.xm),
                f(m.xv),
                want.0,
                want.1
            ));
            let (Some(ym), Some(yv)) = (m.ym, m.yv) else {
                self.tally.unreadable += 1;
                continue;
            };
            let x_off = match (m.xm, m.xv) {
                (Some(xm), Some(xv)) if self.o.resize => xm - xv,
                _ => 0,
            };
            if ym != yv || x_off != 0 {
                self.tally.mismatch_shots += 1;
                frame_bad = true;
                self.tally.worst = self.tally.worst.max((ym - yv).abs()).max(x_off.abs());
                // Which side shows the new frame already.
                if ym == want.1 && yv != want.1 {
                    self.tally.gdi_ahead += 1;
                } else if yv == want.1 && ym != want.1 {
                    self.tally.layer_ahead += 1;
                }
            }
            if self.o.resize {
                // Where this picture's own size puts the slot.
                let cw = shot.w as i32 - self.extra.0;
                let chh = shot.h as i32 - self.extra.1;
                let (al, at) = self.slot(self.n, (cw, chh));
                let (al, at) = (al + self.origin.0, at + self.origin.1);
                let marker = m.xm.is_some_and(|x| x != al) || ym != at;
                let content = m.xv.is_some_and(|x| x != al) || yv != at;
                if marker {
                    self.tally.marker_loose += 1;
                }
                if content {
                    self.tally.content_loose += 1;
                }
                frame_loose |= marker || content;
            }
            let size_ok = !self.o.resize
                || (shot.w as i32 - self.extra.0, shot.h as i32 - self.extra.1) == self.target;
            let x_ok = !self.o.resize || (m.xm == Some(want.0) && m.xv == Some(want.0));
            settled = ym == want.1 - lag && yv == want.1 && x_ok && size_ok;
        }
        if !settled {
            self.tally.timeouts += 1;
        }
        if frame_bad {
            self.tally.frames_mismatched += 1;
        }
        if frame_loose {
            self.tally.frames_loose += 1;
        }
        self.cap = Some(cap);
    }

    fn finish(&mut self, cx: &mut Cx<'_, ()>) {
        let t = &mut self.tally;
        t.host_us.sort_by(|a, b| a.total_cmp(b));
        let pick = |v: &[f64], q: f64| {
            if v.is_empty() {
                0.0
            } else {
                v[((v.len() - 1) as f64 * q).round() as usize]
            }
        };
        println!(
            "RESULT {}: frames {} | pictures {} | unreadable {} | frames with a mismatched \
             picture {} | mismatched pictures {} (window's pixels ahead {}, layer ahead {}, \
             worst {} px) | not settled in 250 ms {}",
            self.o.label,
            self.n.min(self.o.frames),
            t.shots,
            t.unreadable,
            t.frames_mismatched,
            t.mismatch_shots,
            t.gdi_ahead,
            t.layer_ahead,
            t.worst,
            t.timeouts,
        );
        println!(
            "RESULT {} host: layer work after the present, loop thread, median {:.0} us | p95 \
             {:.0} us | max {:.0} us | frames that carried the whole frame {} | frames that \
             committed {} | pixels uploaded {} | device rebuilds {}",
            self.o.label,
            pick(&t.host_us, 0.5),
            pick(&t.host_us, 0.95),
            pick(&t.host_us, 1.0),
            t.whole_frames,
            t.committed,
            t.uploaded,
            self.rebuilds,
        );
        // The capture's time stamps are in 100 ns units.
        let least_ms = t.least_gap.map(|g| g as f64 / 10_000.0);
        let show = |v: Option<f64>| v.map_or(String::from("unknown"), |v| format!("{v:.2} ms"));
        println!(
            "RESULT {} cadence: least gap between two pictures {} | refresh period {} | {}",
            self.o.label,
            show(least_ms),
            show(self.refresh_ms),
            match cadence_valid(least_ms, self.refresh_ms) {
                Some(true) => "valid",
                Some(false) => {
                    "INVALID: the capture came every second refresh or slower (the display \
                     asleep?), so the counts above are not a result; run again with the \
                     display awake"
                }
                None => "not judged (a number is missing)",
            }
        );
        if self.o.resize {
            println!(
                "RESULT {} anchoring: frames with a picture whose marker or content was not at \
                 the picture's own right and bottom anchor {} | pictures: marker off {}, content \
                 off {}",
                self.o.label, t.frames_loose, t.marker_loose, t.content_loose
            );
        }
        let path = super::out_dir().join(format!("layers-sync-{}.csv", self.o.label));
        let _ = std::fs::create_dir_all(super::out_dir());
        if let Err(e) = std::fs::write(&path, &self.csv) {
            eprintln!("cannot write {}: {e}", path.display());
        }
        if let Some(mut cap) = self.cap.take() {
            cap.stop();
        }
        if let Some(chain) = self.chain.take() {
            chain.detach();
        }
        if let Some(layer) = self.layer.take() {
            cx.remove_layer(layer);
        }
        cx.exit();
    }
}

impl App for Sync {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        let size = cx.window().inner_size();
        self.base = (size.width as i32, size.height as i32);
        self.refresh_ms = cx
            .window()
            .current_monitor()
            .and_then(|m| m.refresh_rate_millihertz())
            .filter(|&mhz| mhz > 0)
            .map(|mhz| 1.0e6 / f64::from(mhz));
        self.target = self.base;
        let made = cx.create_layer().map_err(|e| e.to_string()).and_then(|id| {
            self.layer = Some(id);
            self.attach(cx)
        });
        if let Err(e) = made {
            println!("RESULT {}: the layer could not be made: {e}", self.o.label);
            cx.exit();
            return;
        }
        cx.wake_at(cx.now() + Duration::from_millis(900));
        cx.timer_at("watchdog", cx.now() + Duration::from_secs(240));
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, ()>, name: &str) {
        if name == "watchdog" {
            println!("watchdog: stopped at frame {}", self.n);
            self.finish(cx);
        }
    }

    fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        match event {
            Event::Wake(_) if !self.running && self.cap.is_none() => {
                // The window is shown by now: start the capture and give it time to deliver.
                let hwnd = super::hwnd_of(cx.window());
                match Capture::new(hwnd, (self.base.0 as u32 + 64, self.base.1 as u32 + 64)) {
                    Ok(cap) => {
                        println!(
                            "capture: Windows.Graphics.Capture, border off: {}",
                            cap.border_off
                        );
                        self.cap = Some(cap);
                    }
                    Err(e) => {
                        println!("RESULT {}: capture failed: {e}", self.o.label);
                        cx.exit();
                        return;
                    }
                }
                cx.request_redraw_all();
                cx.wake_at(cx.now() + Duration::from_millis(600));
            }
            Event::Wake(_) if !self.running => {
                // Calibrate on the resting frame: where the client area is in a picture.
                let mut last = None;
                while let Some(shot) = self.cap.as_mut().and_then(Capture::poll) {
                    last = Some(shot);
                }
                let Some(shot) = last else {
                    println!("RESULT {}: the capture delivered no picture", self.o.label);
                    self.finish(cx);
                    return;
                };
                let m = marks(&shot);
                let (l, t) = self.slot(0, self.base);
                let (Some(xv), Some(yv)) = (m.xv, m.yv) else {
                    println!(
                        "RESULT {}: the layer's content is not in the capture ({m:?})",
                        self.o.label
                    );
                    let name = format!("layers-sync-{}-nocontent.png", self.o.label);
                    let _ = write_png(&shot, &super::out_dir().join(name));
                    self.finish(cx);
                    return;
                };
                self.origin = (xv - l, yv - t);
                self.extra = (shot.w as i32 - self.base.0, shot.h as i32 - self.base.1);
                println!(
                    "calibrated: picture {}x{}, client origin in it {:?}, marks {m:?}",
                    shot.w, shot.h, self.origin
                );
                let name = format!("layers-sync-{}-rest.png", self.o.label);
                let _ = write_png(&shot, &super::out_dir().join(name));
                self.running = true;
                self.n = 1;
                self.ask(cx);
            }
            Event::LayersRebuilt => {
                self.rebuilds += 1;
                if let Some(chain) = self.chain.take() {
                    chain.detach();
                }
                if let Err(e) = self.attach(cx) {
                    println!("RESULT {}: no content after a rebuild: {e}", self.o.label);
                    self.finish(cx);
                }
            }
            Event::CloseRequested => cx.exit(),
            _ => {}
        }
    }

    fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, _damage: Rect) {
        let (w, h) = (p.bmp.width as i32, p.bmp.height as i32);
        self.drawn = (w, h);
        let s = p.scale;
        let (l, t) = self.slot(self.n, (w, h));
        p.fill_dev(0, 0, w, h, BG, 1.0);
        if let Some(layer) = self.layer {
            let slot = Rect::new(
                l as f32 / s,
                t as f32 / s,
                SLOT_W as f32 / s,
                SLOT_H as f32 / s,
            );
            if let Err(e) = cx.place_layer(p, layer, slot, GROUND) {
                eprintln!("place_layer: {e}");
            }
        }
        // The marker, beside the slot in the window's own pixels. The control's is a step late.
        let mt = if self.o.control && !self.o.resize && self.running {
            t - 7
        } else {
            t
        };
        p.fill_dev(l - STUB, mt, l, mt + 1, MARKER, 1.0);
        p.fill_dev(l, mt - STUB, l + 1, mt, MARKER, 1.0);
        // Something of the toolkit's over the slot: a blended band, then an opaque card.
        let c = self.card(self.n, (w, h));
        p.fill_dev(c.0 - 8, c.1 - 8, c.2 + 8, c.3 + 8, [0, 0, 0], 0.25);
        p.fill_dev(c.0, c.1, c.2, c.3, CARD, 1.0);
    }

    fn presented(&mut self, cx: &mut Cx<'_, ()>, report: &Presented) {
        if !self.running || !report.ok || report.repeat || self.drawn != self.target {
            return;
        }
        if let Some(f) = cx.last_layer_frame().filter(|f| f.frame == report.frame) {
            let t = &mut self.tally;
            t.host_us
                .push((f.key + f.upload + f.commit).as_secs_f64() * 1e6);
            t.whole_frames += usize::from(f.whole);
            t.committed += usize::from(f.committed);
            t.uploaded += f.uploaded;
        }
        self.watch();
        if self.n >= self.o.frames {
            self.finish(cx);
            return;
        }
        if self.o.jitter {
            // Spread the frames over the display's refresh period, so the two paths do not
            // always start at the same moment of it.
            let wait = Duration::from_secs_f64(self.random() * 0.0075);
            let until = Instant::now() + wait;
            while Instant::now() < until {
                std::hint::spin_loop();
            }
        }
        self.n += 1;
        self.ask(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::cadence_valid;

    #[test]
    fn a_capture_every_second_refresh_or_slower_makes_the_run_invalid() {
        let period = Some(1000.0 / 143.0);
        // One refresh apart, with some jitter: a measurement.
        assert_eq!(cadence_valid(Some(6.9), period), Some(true));
        assert_eq!(cadence_valid(Some(10.0), period), Some(true));
        // Two refreshes apart and more: the display was asleep.
        assert_eq!(cadence_valid(Some(13.9), period), Some(false));
        assert_eq!(cadence_valid(Some(33.0), Some(1000.0 / 60.0)), Some(false));
        // Missing numbers judge nothing.
        assert_eq!(cadence_valid(None, period), None);
        assert_eq!(cadence_valid(Some(7.0), None), None);
        assert_eq!(cadence_valid(Some(7.0), Some(0.0)), None);
    }
}

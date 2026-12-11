//! The cost check: what the layers add to a frame on the loop's thread.
//!
//! The window is made `W` x `H` device px (2560 x 1440 unless given) and drawn whole,
//! back to back, in four ways, 300 frames each after 30 to warm up:
//!
//! - `no layer shown`: the layer is hidden. The host makes no system call for it.
//! - `clear 300x400`: a 300 x 400 px slot with nothing drawn over it. Its pixels are keyed and
//!   found clear, and nothing is uploaded or committed.
//! - `overlap 300x400`: the same slot under a scrim and a moving box, so all of it is keyed,
//!   uploaded and committed every frame. This is the figure the design is held to.
//! - `overlap 1200x900`: a large slot under the same.
//!
//! Two clocks: the application's, from the end of its `draw` to the entry of `presented`
//! (softbuffer's present of the whole window, then the host's layer work), and the host's own
//! split of the layer work (`Cx::last_layer_frame`). Both are of the loop's thread only: what
//! the system's compositor and the graphics card do afterwards is not in them.

use std::time::{Duration, Instant};

use mdshared_ui::gfx::{Painter, Rect, Rgb};
use mdshared_ui::host::{App, Config, Cx, Event, LayerId, Presented};
use winit::dpi::PhysicalSize;

use super::content::Chain;

const BG: Rgb = [96, 96, 96];
const GROUND: Rgb = [40, 40, 40];
const BAR: Rgb = [255, 0, 255];
const WARM: usize = 30;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Hidden,
    Clear,
    Overlap,
    OverlapLarge,
}

const MODES: [(Mode, &str); 4] = [
    (Mode::Hidden, "no layer shown"),
    (Mode::Clear, "clear 300x400"),
    (Mode::Overlap, "overlap 300x400"),
    (Mode::OverlapLarge, "overlap 1200x900"),
];

pub struct Cost {
    want: (u32, u32),
    frames: usize,
    software: bool,
    layer: Option<LayerId>,
    chain: Option<Chain>,
    mode: usize,
    n: usize,
    phase: u8,
    drawn: (u32, u32),
    draw_end: Option<Instant>,
    /// Per mode: present and layer work together (the application's clock), then the host's
    /// key, upload, commit and their sum, milliseconds.
    rows: Vec<[Vec<f64>; 5]>,
    uploaded: Vec<u64>,
}

impl Cost {
    pub fn new(want: (u32, u32), frames: usize, software: bool) -> Cost {
        Cost {
            want,
            frames,
            software,
            layer: None,
            chain: None,
            mode: 0,
            n: 0,
            phase: 0,
            drawn: (0, 0),
            draw_end: None,
            rows: (0..MODES.len()).map(|_| Default::default()).collect(),
            uploaded: vec![0; MODES.len()],
        }
    }

    pub fn config(&self) -> Config {
        Config::new("layers cost")
            .size(900.0, 600.0)
            .min_size(300.0, 300.0)
            .layers(true)
            .layers_software(self.software)
            .background_from_env()
    }

    /// The slot of the mode at work, device px: left, top, width, height.
    fn slot(&self) -> Option<(i32, i32, i32, i32)> {
        match MODES[self.mode].0 {
            Mode::Hidden => None,
            Mode::Clear | Mode::Overlap => Some((100, 100, 300, 400)),
            Mode::OverlapLarge => Some((100, 100, 1200, 900)),
        }
    }

    fn report(&mut self) {
        let stat = |v: &mut Vec<f64>| {
            v.sort_by(|a, b| a.total_cmp(b));
            if v.is_empty() {
                return (0.0, 0.0);
            }
            let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
            (at(0.5), at(0.95))
        };
        println!(
            "COST client {}x{} (asked {}x{}), {} frames per mode after {WARM} to warm up, \
             loop thread only, ms as median / p95",
            self.drawn.0, self.drawn.1, self.want.0, self.want.1, self.frames
        );
        let mut base = (0.0, 0.0);
        for (i, (_, name)) in MODES.iter().enumerate() {
            let cols: Vec<(f64, f64)> = self.rows[i].iter_mut().map(stat).collect();
            if i == 0 {
                base = cols[0];
            }
            let frames = self.rows[i][0].len().max(1) as u64;
            println!(
                "COST {name}: present + layer work {:.3} / {:.3} (over no layer shown {:+.3} / \
                 {:+.3}) | host's layer work {:.3} / {:.3} = key {:.3} / {:.3} + upload {:.3} / \
                 {:.3} + commit {:.3} / {:.3} | pixels uploaded per frame {}",
                cols[0].0,
                cols[0].1,
                cols[0].0 - base.0,
                cols[0].1 - base.1,
                cols[4].0,
                cols[4].1,
                cols[1].0,
                cols[1].1,
                cols[2].0,
                cols[2].1,
                cols[3].0,
                cols[3].1,
                self.uploaded[i] / frames,
            );
        }
    }

    fn end(&mut self, cx: &mut Cx<'_, ()>) {
        self.report();
        if let Some(chain) = self.chain.take() {
            chain.detach();
        }
        if let Some(layer) = self.layer.take() {
            cx.remove_layer(layer);
        }
        cx.exit();
    }
}

impl App for Cost {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        let made = cx.create_layer().map_err(|e| e.to_string()).and_then(|id| {
            self.layer = Some(id);
            let target = cx.layer_target(id).map_err(|e| e.to_string())?;
            let chain = Chain::attach(&target, 1200, 900).map_err(|e| e.to_string())?;
            let picture = vec![0xff00_5ac8u32; 1200 * 900];
            for _ in 0..2 {
                chain.show(&picture).map_err(|e| e.to_string())?;
            }
            cx.commit_layers().map_err(|e| e.to_string())?;
            println!(
                "device: {}",
                if target.software {
                    "software rasterizer (WARP)"
                } else {
                    "hardware"
                }
            );
            self.chain = Some(chain);
            Ok(())
        });
        if let Err(e) = made {
            println!("COST: the layer could not be made: {e}");
            cx.exit();
            return;
        }
        cx.wake_at(cx.now() + Duration::from_millis(800));
        cx.timer_at("watchdog", cx.now() + Duration::from_secs(240));
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, ()>, name: &str) {
        if name == "watchdog" {
            println!(
                "watchdog: stopped in mode {} at frame {}",
                self.mode, self.n
            );
            self.end(cx);
        }
    }

    fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        match event {
            Event::Wake(_) if self.phase == 0 => {
                // Larger than the monitor is allowed once the window says so itself.
                let size = PhysicalSize::new(self.want.0, self.want.1);
                cx.window().set_max_inner_size(Some(size));
                let _ = cx.window().request_inner_size(size);
                self.phase = 1;
                cx.wake_at(cx.now() + Duration::from_millis(1200));
            }
            Event::Wake(_) if self.phase == 1 => {
                let size = cx.window().inner_size();
                println!("window is {}x{} device px", size.width, size.height);
                self.phase = 2;
                cx.request_redraw_all();
            }
            Event::CloseRequested => cx.exit(),
            _ => {}
        }
    }

    fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, _damage: Rect) {
        let (w, h) = (p.bmp.width as i32, p.bmp.height as i32);
        self.drawn = (w as u32, h as u32);
        let s = p.scale;
        p.fill_dev(0, 0, w, h, BG, 1.0);
        // Something that changes every frame, beside the slot.
        let bar = 1400 + (self.n as i32 * 13) % (w - 1440).max(1);
        p.fill_dev(bar, 0, bar + 40, h, BAR, 1.0);
        let Some(layer) = self.layer else {
            return;
        };
        match self.slot() {
            None => {
                let _ = cx.hide_layer(layer);
            }
            Some((l, t, sw, sh)) => {
                let slot = Rect::new(l as f32 / s, t as f32 / s, sw as f32 / s, sh as f32 / s);
                if let Err(e) = cx.place_layer(p, layer, slot, GROUND) {
                    eprintln!("place_layer: {e}");
                }
                if MODES[self.mode].0 != Mode::Clear {
                    // A scrim over all of the slot and a box that moves: every pixel of the
                    // slot is keyed to something, and the block differs from the last.
                    p.fill_dev(l, t, l + sw, t + sh, [0, 0, 0], 0.28);
                    let x = l + (self.n as i32 * 7) % (sw - 60).max(1);
                    p.fill_dev(x, t + 40, x + 60, t + 100, [230, 230, 235], 1.0);
                }
            }
        }
        self.draw_end = Some(Instant::now());
    }

    fn presented(&mut self, cx: &mut Cx<'_, ()>, report: &Presented) {
        if self.phase < 2 {
            return;
        }
        let Some(end) = self.draw_end.take() else {
            cx.request_redraw_all();
            return;
        };
        let total = end.elapsed();
        if report.ok && !report.repeat && self.n >= WARM {
            let ms = |d: Duration| d.as_secs_f64() * 1e3;
            let f = cx.last_layer_frame().filter(|f| f.frame == report.frame);
            let (key, upload, commit, px) = f.map_or((0.0, 0.0, 0.0, 0), |f| {
                (ms(f.key), ms(f.upload), ms(f.commit), f.uploaded)
            });
            let row = &mut self.rows[self.mode];
            row[0].push(ms(total));
            row[1].push(key);
            row[2].push(upload);
            row[3].push(commit);
            row[4].push(key + upload + commit);
            self.uploaded[self.mode] += px;
        }
        self.n += 1;
        if self.n >= self.frames + WARM {
            self.n = 0;
            self.mode += 1;
            if self.mode >= MODES.len() {
                self.mode = MODES.len() - 1;
                self.end(cx);
                return;
            }
        }
        cx.request_redraw_all();
    }
}

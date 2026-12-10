//! A WebKitGTK page in a composition layer on Linux (the pixel route of `host::layers`): the
//! page is drawn by WebKitGTK in a GTK offscreen window, each frame is handed to the layer's
//! `LayerPixels`, and the host lays its own frame over it at every present, so the toolkit's
//! opaque bar and translucent scrim drawn across the slot show above the live page.
//!
//! The probe, with a deadline: the page's colour reaches the layer; on X11 a second connection
//! reads the window's pixels (the open page, the bar over it, the scrim over it, the chrome
//! beside it); a click is forwarded to the page as GDK events and the page's own handler
//! changes its colour, which reaches the screen with no draw of the application's; a rebuild
//! of the layers makes the old handle dead and the new one shows the page again.
//!
//! Modes: no argument, `host::run_gtk_native` (winit and GDK each on what the session offers);
//! `--gtk-x11`, `host::run_gtk` (both on X11); `--wayland`, `run_gtk_native` with both on
//! native Wayland, where no pixels can be read back from the compositor (the rest is checked).
//!
//! This is the recipe an application follows: `Config::layers(true)`, check
//! `Cx::layer_capabilities().pixels`, a WebKitGTK view with hardware acceleration off in a
//! `gtk::OffscreenWindow` the slot's size, its `damage-event` copied into the layer, and
//! pointer events forwarded to the view (`input.rs`).

mod input;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{cairo, gdk};
use mdshared_ui::gfx::{Painter, Rect, Rgb, rgb};
use mdshared_ui::host::{self, App, Config, Cx, Event, LayerId, LayerPixels, Proxy};
use webkit2gtk::{HardwareAccelerationPolicy, LoadEvent, SettingsExt, WebView, WebViewExt};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::image::Image;

const CHROME: u32 = 0x2b2b30;
/// The slot's ground, and the page's background until it is drawn.
const GROUND: Rgb = [0x20, 0x20, 0x20];
const PAGE: Rgb = [200, 30, 30];
const CLICKED: Rgb = [30, 60, 200];
const BAR: u32 = 0x1e9e3c;
const SLOT: Rect = Rect::new(40.0, 40.0, 400.0, 260.0);
/// In the slot: the toolkit's opaque bar, its half-black scrim, and the page's button.
const BAR_AT: Rect = Rect::new(20.0, 200.0, 200.0, 30.0);
const SCRIM_AT: Rect = Rect::new(260.0, 20.0, 100.0, 80.0);
const BUTTON: (f64, f64) = (340.0, 180.0);
/// A point of open page, in the slot.
const OPEN: (f32, f32) = (10.0, 10.0);
const DEADLINE: Duration = Duration::from_secs(40);
const SETTLE: Duration = Duration::from_millis(300);

const HTML: &str = r#"<html><body style="margin:0;background:rgb(200,30,30)">
<div style="position:absolute;left:300px;top:150px;width:80px;height:60px;background:#fff"
 onclick="document.body.style.background='rgb(30,60,200)'"></div></body></html>"#;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let config = Config::new("Layer probe").size(480.0, 340.0).layers(true);
    let finished = Rc::new(Cell::new(false));
    let probe = Probe::new(finished.clone(), mode == "--wayland");
    match mode.as_str() {
        "--gtk-x11" => host::run_gtk(config, probe)?,
        "" | "--wayland" => host::run_gtk_native(config, probe)?,
        other => return Err(format!("unknown mode {other}").into()),
    }
    if !finished.get() {
        return Err("the layer probe did not finish".into());
    }
    Ok(())
}

#[derive(Debug)]
enum Message {
    /// A frame of the page was written to the layer (`wrote`), and its colour at `OPEN`.
    Frame {
        colour: Rgb,
        wrote: bool,
    },
    Loaded,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Page,
    Clicked,
    Rebuilt,
    Done,
}

struct Probe {
    finished: Rc<Cell<bool>>,
    wayland: bool,
    stage: Stage,
    /// The stage's colour was written and the check is waiting for its timer.
    settling: bool,
    layer: Option<LayerId>,
    pixels: Rc<Cell<Option<LayerPixels>>>,
    old: Option<LayerPixels>,
    view: Option<WebView>,
    /// Kept alive with the view.
    offscreen: Option<gtk::OffscreenWindow>,
    frames: Rc<RefCell<u64>>,
}

impl Probe {
    fn new(finished: Rc<Cell<bool>>, wayland: bool) -> Probe {
        Probe {
            finished,
            wayland,
            stage: Stage::Page,
            settling: false,
            layer: None,
            pixels: Rc::new(Cell::new(None)),
            old: None,
            view: None,
            offscreen: None,
            frames: Rc::new(RefCell::new(0)),
        }
    }

    fn want(&self) -> Rgb {
        match self.stage {
            Stage::Page => PAGE,
            _ => CLICKED,
        }
    }

    /// The checks of the screen once the stage's colour has been presented.
    fn check(&mut self, cx: &mut Cx<'_, Message>) {
        let s = cx.scale();
        let want = self.want();
        let layer = self.layer.expect("a layer");
        let at = |r: Rect, dx: f32, dy: f32| (SLOT.x + r.x + dx, SLOT.y + r.y + dy);
        let open = (SLOT.x + OPEN.0, SLOT.y + OPEN.1);
        assert_eq!(cx.layer_at(open.0, open.1), Some((layer, OPEN.0, OPEN.1)));
        assert_eq!(cx.layer_at(5.0, 5.0), None);
        let frame = cx.last_layer_frame().expect("a frame laid the layer");
        println!(
            "stage {:?}: {} frames of the page written; the last frame laid {} px in {:?}",
            self.stage,
            self.frames.borrow(),
            frame.uploaded,
            frame.key
        );
        if self.wayland {
            println!("native Wayland: no pixels read back from the compositor");
        } else {
            let window = xid(cx);
            let read = |p: (f32, f32)| {
                screen_pixel(window, (p.0 * s) as i16, (p.1 * s) as i16).expect("read a pixel")
            };
            let half = [want[0] / 2, want[1] / 2, want[2] / 2];
            let cases = [
                ("the open page", read(open), want),
                (
                    "the toolkit's bar over the page",
                    read(at(BAR_AT, 10.0, 10.0)),
                    rgb(BAR),
                ),
                (
                    "the scrim over the page",
                    read(at(SCRIM_AT, 10.0, 10.0)),
                    half,
                ),
                (
                    "the chrome beside the slot",
                    read((10.0, 10.0)),
                    rgb(CHROME),
                ),
            ];
            for (what, got, want) in cases {
                let off = (0..3).map(|c| got[c].abs_diff(want[c])).max().unwrap();
                assert!(off <= 6, "{what}: {got:?} on screen, {want:?} wanted");
                println!("{what}: {got:?}");
            }
        }
        match self.stage {
            Stage::Page => {
                let view = self.view.as_ref().expect("the view");
                assert!(input::click(view, BUTTON.0, BUTTON.1), "the click was sent");
                println!("clicked the page's button through GDK events");
                self.stage = Stage::Clicked;
            }
            Stage::Clicked => {
                self.old = self.pixels.get();
                cx.rebuild_layers().expect("a rebuild");
                self.stage = Stage::Rebuilt;
            }
            Stage::Rebuilt => {
                println!("PASS");
                self.stage = Stage::Done;
                self.finished.set(true);
                cx.exit();
            }
            Stage::Done => {}
        }
    }
}

impl App for Probe {
    type Message = Message;

    fn start(&mut self, cx: &mut Cx<'_, Message>) {
        let caps = cx.layer_capabilities();
        assert!(caps.embedding && caps.pixels && !caps.system, "{caps:?}");
        let raw = cx.window().window_handle().unwrap().as_raw();
        let gdk_kind = gdk::Display::default().map(|d| d.type_().name().to_string());
        println!("host window {raw:?}; GDK display {gdk_kind:?}");
        if self.wayland {
            assert!(matches!(raw, RawWindowHandle::Wayland(_)));
            assert_eq!(gdk_kind.as_deref(), Some("GdkWaylandDisplay"));
        } else {
            assert!(matches!(
                raw,
                RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)
            ));
        }
        let layer = cx.create_layer().expect("a layer");
        self.layer = Some(layer);
        let target = cx.layer_target(layer).expect("its target");
        self.pixels.set(Some(target.pixels));

        // The page, the slot's size in device px: GTK sizes in its own (integer) scale.
        let offscreen = gtk::OffscreenWindow::new();
        let s = cx.scale();
        let gtk_scale = offscreen.scale_factor().max(1);
        let (w, h) = (
            ((SLOT.w * s).ceil() as i32 + gtk_scale - 1) / gtk_scale,
            ((SLOT.h * s).ceil() as i32 + gtk_scale - 1) / gtk_scale,
        );
        let view = WebView::new();
        if let Some(settings) = WebViewExt::settings(&view) {
            settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
        }
        // No white frame before the page: the view's own background is the ground (S4).
        view.set_background_color(&gdk::RGBA::new(
            f64::from(GROUND[0]) / 255.0,
            f64::from(GROUND[1]) / 255.0,
            f64::from(GROUND[2]) / 255.0,
            1.0,
        ));
        view.set_size_request(w, h);
        offscreen.set_default_size(w, h);
        offscreen.add(&view);
        offscreen.show_all();

        let pixels = self.pixels.clone();
        let frames = self.frames.clone();
        let proxy: Proxy<Message> = cx.proxy();
        offscreen.connect_damage_event(move |win, ev| {
            let colour_and_write = copy_frame(win, ev, pixels.get());
            if let Some((colour, wrote)) = colour_and_write {
                *frames.borrow_mut() += u64::from(wrote);
                proxy.send(Message::Frame { colour, wrote });
            }
            false
        });
        let proxy: Proxy<Message> = cx.proxy();
        view.connect_load_changed(move |_, event| {
            if event == LoadEvent::Finished {
                proxy.send(Message::Loaded);
            }
        });
        view.load_html(HTML, None);
        self.view = Some(view);
        self.offscreen = Some(offscreen);
        cx.timer_at("deadline", cx.now() + DEADLINE);
    }

    fn event(&mut self, cx: &mut Cx<'_, Message>, event: Event) {
        if event == Event::LayersRebuilt {
            let layer = self.layer.expect("a layer");
            let old = self.old.take().expect("the old handle");
            assert!(
                !old.write(1, 1, 4, &[0, 0, 0, 255], None),
                "the old handle is dead"
            );
            let target = cx.layer_target(layer).expect("a new target");
            assert_ne!(target.pixels, old);
            assert_eq!(target.pixels.size(), None, "the new content is empty");
            self.pixels.set(Some(target.pixels));
            println!("rebuilt: the old handle is dead, a new one was given");
            // The page draws again into the new handle.
            if let Some(view) = self.view.as_ref() {
                view.queue_draw();
            }
        }
    }

    fn draw(&mut self, cx: &mut Cx<'_, Message>, p: &mut Painter, damage: Rect) {
        p.fill(damage, rgb(CHROME));
        if let Some(layer) = self.layer {
            cx.place_layer(p, layer, SLOT, GROUND).expect("the slot");
        }
        let inside = |r: Rect| Rect::new(SLOT.x + r.x, SLOT.y + r.y, r.w, r.h);
        p.fill(inside(BAR_AT), rgb(BAR));
        p.fill_a(inside(SCRIM_AT), [0, 0, 0], 0.5);
    }

    fn message(&mut self, cx: &mut Cx<'_, Message>, message: Message) {
        match message {
            Message::Loaded => println!("the page loaded"),
            Message::Frame { colour, wrote } => {
                let want = self.want();
                let near = (0..3).all(|c| colour[c].abs_diff(want[c]) <= 2);
                if wrote && near && !self.settling && self.stage != Stage::Done {
                    self.settling = true;
                    cx.timer_at("check", cx.now() + SETTLE);
                }
            }
        }
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, Message>, name: &str) {
        match name {
            "check" => {
                self.settling = false;
                self.check(cx);
            }
            _ => {
                eprintln!(
                    "deadline: stage {:?}, {} frames written",
                    self.stage,
                    self.frames.borrow()
                );
                cx.exit();
            }
        }
    }
}

/// Copies what the offscreen window shows into the layer, the damaged part only, and answers
/// the colour at `OPEN` and whether it was written.
fn copy_frame(
    win: &gtk::OffscreenWindow,
    ev: &gdk::EventExpose,
    pixels: Option<LayerPixels>,
) -> Option<(Rgb, bool)> {
    let surface = win.surface()?;
    let scale = win.scale_factor();
    let alloc = win.allocation();
    let (w, h) = (alloc.width() * scale, alloc.height() * scale);
    if w <= 0 || h <= 0 {
        return None;
    }
    let image = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).ok()?;
    image.set_device_scale(f64::from(scale), f64::from(scale));
    {
        let cr = cairo::Context::new(&image).ok()?;
        cr.set_operator(cairo::Operator::Source);
        cr.set_source_surface(&surface, 0.0, 0.0).ok()?;
        cr.paint().ok()?;
    }
    image.flush();
    let area = ev.area();
    let changed = (
        (area.x() * scale).max(0) as u32,
        (area.y() * scale).max(0) as u32,
        (area.width() * scale).max(0) as u32,
        (area.height() * scale).max(0) as u32,
    );
    let stride = image.stride() as usize;
    let mut out = None;
    image
        .with_data(|data| {
            let (x, y) = (OPEN.0 as usize, OPEN.1 as usize);
            let o = y * stride + x * 4;
            let colour = [data[o + 2], data[o + 1], data[o]];
            let wrote =
                pixels.is_some_and(|p| p.write(w as u32, h as u32, stride, data, Some(changed)));
            out = Some((colour, wrote));
        })
        .ok()?;
    out
}

fn xid(cx: &Cx<'_, Message>) -> u32 {
    match cx.window().window_handle().unwrap().as_raw() {
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).unwrap(),
        RawWindowHandle::Xcb(handle) => handle.window.get(),
        _ => unreachable!("the host opened an X11 window"),
    }
}

/// The colour the X server shows at device px `(x, y)` of `window`, from a connection of its own.
fn screen_pixel(window: u32, x: i16, y: i16) -> Result<Rgb, Box<dyn std::error::Error>> {
    let (observer, _) = x11rb::connect(None)?;
    let (image, _) = Image::get(&observer, window, x, y, 1, 1)?;
    Ok(rgb(image.get_pixel(0, 0) & 0x00ff_ffff))
}

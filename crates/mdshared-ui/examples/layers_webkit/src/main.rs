//! A WebKitGTK page in a composition layer on Linux (the pixel route of `host::layers`): the
//! page is drawn by WebKitGTK in a GTK offscreen window, each frame is handed to the layer's
//! `LayerPixels`, and the host lays its own frame over it at every present, so the toolkit's
//! opaque bar and translucent scrim drawn across the slot show above the live page.
//!
//! The probe, with a deadline: the page's colour reaches the layer; on X11 a second connection
//! reads the window's pixels (the open page, the bar over it, the scrim over it, the chrome
//! beside it); `Cx::layer_open_at` answers the layer on the open page only, not over the bar
//! or the scrim, where `Cx::layer_at` (the slot alone) answers it everywhere in the slot; a
//! click is forwarded to the page as GDK events and ticks a checkbox, whose CSS changes the
//! page's colour (JavaScript is off: the page's script, which would turn it green,
//! never runs), which reaches the screen with no draw of the application's; a click on a link
//! is refused by the policy handler and its address handed to the application, the page
//! staying as it was; a rebuild of the layers makes the old handle dead and the new one shows
//! the page again.
//!
//! Modes: no argument, `host::run_gtk_native` (winit and GDK each on what the session offers);
//! `--gtk-x11`, `host::run_gtk` (both on X11); `--wayland`, `run_gtk_native` with both on
//! native Wayland, where no pixels can be read back from the compositor (the rest is checked).
//!
//! This is the recipe an application follows: `Config::layers(true)`, check
//! `Cx::layer_capabilities().pixels`, a WebKitGTK view with hardware acceleration off in a
//! `gtk::OffscreenWindow` the slot's size, its `damage-event` copied into the layer, and
//! pointer events forwarded to the view (`input.rs`). The view is set up as an email client
//! must set one up for HTML it did not write (`harden`): an ephemeral context, JavaScript off,
//! every navigation and new window refused (a link's address goes to the application), no
//! context menu, script dialog, file chooser, permission, download, full screen or
//! notification. Remote content (images, style sheets) is not blocked here: an application
//! that must block it adds a `WebKitUserContentFilter` or a web process extension.

mod input;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{cairo, gdk};
use mdshared_ui::gfx::{Painter, Rect, Rgb, rgb};
use mdshared_ui::host::{self, App, Config, Cx, Event, LayerId, LayerPixels, Proxy};
use webkit2gtk::{
    DownloadExt, FileChooserRequestExt, HardwareAccelerationPolicy, LoadEvent,
    NavigationPolicyDecision, NavigationPolicyDecisionExt, NavigationType, PermissionRequestExt,
    PolicyDecisionExt, PolicyDecisionType, ResponsePolicyDecision, ResponsePolicyDecisionExt,
    SettingsExt, URIRequestExt, WebContext, WebContextExt, WebView, WebViewExt,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::image::Image;

const CHROME: u32 = 0x2b2b30;
/// The slot's ground, and the page's background until it is drawn.
const GROUND: Rgb = [0x20, 0x20, 0x20];
const PAGE: Rgb = [200, 30, 30];
const CLICKED: Rgb = [30, 60, 200];
/// What the page's script would paint, were JavaScript on.
const SCRIPTED: Rgb = [0, 255, 0];
const BAR: u32 = 0x1e9e3c;
const SLOT: Rect = Rect::new(40.0, 40.0, 400.0, 260.0);
/// In the slot: the toolkit's opaque bar, its half-black scrim, and the page's button.
const BAR_AT: Rect = Rect::new(20.0, 200.0, 200.0, 30.0);
const SCRIM_AT: Rect = Rect::new(260.0, 20.0, 100.0, 80.0);
const BUTTON: (f64, f64) = (340.0, 180.0);
/// The page's link, in the slot, and where it points.
const LINK: (f64, f64) = (80.0, 120.0);
const LINK_URL: &str = "https://example.invalid/mail";
/// A point of open page, in the slot.
const OPEN: (f32, f32) = (10.0, 10.0);
const DEADLINE: Duration = Duration::from_secs(40);
const SETTLE: Duration = Duration::from_millis(300);

/// The page: a checkbox drawn as a white box (a click ticks it with JavaScript off, and CSS
/// turns the page blue), a link, and a script that would turn the page green if it ran.
const HTML: &str = r#"<html><head><style>
body{margin:0;background:rgb(200,30,30)}
#bg{position:fixed;left:0;top:0;right:0;bottom:0;background:rgb(200,30,30)}
#b{position:absolute;left:300px;top:150px;width:80px;height:60px;margin:0;border:0;
 -webkit-appearance:none;appearance:none;background:#fff;z-index:1}
#b:checked~#bg{background:rgb(30,60,200)}
a{position:absolute;left:40px;top:100px;width:80px;height:40px;background:#fff;z-index:1}
</style></head><body><input id="b" type="checkbox"><a href="https://example.invalid/mail"></a>
<div id="bg"></div>
<script>document.getElementById('bg').style.background='rgb(0,255,0)'</script>
</body></html>"#;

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
    /// A link in the page was clicked: the navigation was refused, and this is its address.
    Link(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Page,
    Clicked,
    Linked,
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
    /// GTK's scale for the off-screen window: the view's px are device px divided by it.
    gtk_scale: i32,
    /// The first button went down on the page and is still down: motions go to the page as a
    /// drag until it comes up, wherever the pointer is.
    held: bool,
    frames: Rc<RefCell<u64>>,
    link: Option<String>,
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
            gtk_scale: 1,
            held: false,
            frames: Rc::new(RefCell::new(0)),
            link: None,
        }
    }

    /// A logical point of the slot (from its top-left corner) in the view's coordinates (GTK
    /// px).
    fn in_view(&self, cx: &Cx<'_, Message>, x: f32, y: f32) -> (f64, f64) {
        let k = f64::from(cx.scale()) / f64::from(self.gtk_scale.max(1));
        (f64::from(x) * k, f64::from(y) * k)
    }

    /// Forwards a pointer event of the host's to the page when it lands on the page's open
    /// ground (`Cx::layer_open_at`: nothing of the toolkit's drawn over it in the last frame),
    /// or continues a drag that began there.
    fn forward(&mut self, cx: &Cx<'_, Message>, what: input::Pointer, x: f32, y: f32) {
        let (Some(layer), Some(view)) = (self.layer, self.view.as_ref()) else {
            return;
        };
        let open = cx.layer_open_at(x, y).filter(|o| o.0 == layer);
        let on_page = open.is_some();
        // The point in the slot: from the open answer, or (a drag gone over an overlay or out
        // of the slot) from the slot the application placed.
        let (sx, sy) = open.map_or((x - SLOT.x, y - SLOT.y), |o| (o.1, o.2));
        let send = match what {
            input::Pointer::Press => {
                self.held = on_page;
                on_page
            }
            input::Pointer::Release => std::mem::take(&mut self.held),
            input::Pointer::Motion { .. } => on_page || self.held,
        };
        if send {
            let what = match what {
                input::Pointer::Motion { .. } => input::Pointer::Motion { held: self.held },
                other => other,
            };
            let (vx, vy) = self.in_view(cx, sx, sy);
            input::send(view, what, vx, vy);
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
        // The slot holds the layer wherever it is; its open ground only where nothing of the
        // toolkit's is drawn over it: not over the bar or the scrim, and not beside the slot.
        let near = |got: Option<(LayerId, f32, f32)>, want: (f32, f32)| {
            got.is_some_and(|g| {
                g.0 == layer && (g.1 - want.0).abs() < 0.01 && (g.2 - want.1).abs() < 0.01
            })
        };
        assert!(near(cx.layer_at(open.0, open.1), OPEN));
        assert!(near(cx.layer_open_at(open.0, open.1), OPEN));
        let bar = at(BAR_AT, 10.0, 10.0);
        assert!(near(
            cx.layer_at(bar.0, bar.1),
            (bar.0 - SLOT.x, bar.1 - SLOT.y)
        ));
        assert_eq!(
            cx.layer_open_at(bar.0, bar.1),
            None,
            "the bar is over the page"
        );
        let scrim = at(SCRIM_AT, 10.0, 10.0);
        assert_eq!(
            cx.layer_open_at(scrim.0, scrim.1),
            None,
            "the scrim is over the page"
        );
        assert_eq!(cx.layer_at(5.0, 5.0), None);
        assert_eq!(cx.layer_open_at(5.0, 5.0), None);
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
                let button = (SLOT.x + BUTTON.0 as f32, SLOT.y + BUTTON.1 as f32);
                assert!(near(
                    cx.layer_open_at(button.0, button.1),
                    (BUTTON.0 as f32, BUTTON.1 as f32)
                ));
                let view = self.view.as_ref().expect("the view");
                assert!(input::click(view, BUTTON.0, BUTTON.1), "the click was sent");
                println!("clicked the page's checkbox through GDK events");
                self.stage = Stage::Clicked;
            }
            Stage::Clicked => {
                let view = self.view.as_ref().expect("the view");
                assert!(input::click(view, LINK.0, LINK.1), "the click was sent");
                println!("clicked the page's link through GDK events");
                self.stage = Stage::Linked;
            }
            Stage::Linked => {
                // The colours above were read after the refused navigation: the page stayed.
                assert_eq!(self.link.as_deref(), Some(LINK_URL));
                println!("the link was refused and its address handed over; the page stayed");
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
        self.gtk_scale = gtk_scale;
        // Nothing of the page is kept on disk: no cookies, no cache, no storage.
        let context = WebContext::new_ephemeral();
        let view = WebView::with_context(&context);
        if let Some(settings) = WebViewExt::settings(&view) {
            settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
        }
        // The next navigation is the application's own `load_html`, and only it is let through.
        let allow = Rc::new(Cell::new(false));
        harden(&view, &context, &allow, cx.proxy());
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
        let kept = RefCell::new(None);
        offscreen.connect_damage_event(move |win, ev| {
            let colour_and_write = copy_frame(win, ev, pixels.get(), &kept);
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
        allow.set(true);
        view.load_html(HTML, None);
        self.view = Some(view);
        self.offscreen = Some(offscreen);
        cx.timer_at("deadline", cx.now() + DEADLINE);
    }

    fn event(&mut self, cx: &mut Cx<'_, Message>, event: Event) {
        match event {
            Event::PointerMove { x, y } => {
                self.forward(cx, input::Pointer::Motion { held: false }, x, y);
            }
            Event::Press {
                x,
                y,
                button: host::Button::Left,
                ..
            } => self.forward(cx, input::Pointer::Press, x, y),
            Event::Release {
                x,
                y,
                button: host::Button::Left,
            } => self.forward(cx, input::Pointer::Release, x, y),
            _ => {}
        }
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
            Message::Link(url) => {
                println!("a link was clicked: {url}");
                self.link = Some(url);
                if self.stage == Stage::Linked && !self.settling {
                    self.settling = true;
                    cx.timer_at("check", cx.now() + SETTLE);
                }
            }
            Message::Frame { colour, wrote } => {
                let near_to = |want: Rgb| (0..3).all(|c| colour[c].abs_diff(want[c]) <= 2);
                assert!(
                    !near_to(SCRIPTED),
                    "the page's script ran: JavaScript is on"
                );
                let near = near_to(self.want());
                // The link's stage is checked when its address arrives, not on a frame.
                let by_frame = matches!(self.stage, Stage::Page | Stage::Clicked | Stage::Rebuilt);
                if wrote && near && !self.settling && by_frame {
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
/// the colour at `OPEN` and whether it was written. `kept` is one image surface for every
/// frame, made again only at a new size: each damage paints only its own rectangle into it.
fn copy_frame(
    win: &gtk::OffscreenWindow,
    ev: &gdk::EventExpose,
    pixels: Option<LayerPixels>,
    kept: &RefCell<Option<cairo::ImageSurface>>,
) -> Option<(Rgb, bool)> {
    let surface = win.surface()?;
    let scale = win.scale_factor();
    let alloc = win.allocation();
    let (w, h) = (alloc.width() * scale, alloc.height() * scale);
    if w <= 0 || h <= 0 {
        return None;
    }
    let mut kept = kept.borrow_mut();
    let fresh = !kept
        .as_ref()
        .is_some_and(|i| i.width() == w && i.height() == h);
    if fresh {
        let image = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).ok()?;
        image.set_device_scale(f64::from(scale), f64::from(scale));
        *kept = Some(image);
    }
    let image = kept.as_ref()?;
    // A new surface is painted whole; else only the damaged rectangle (GTK px).
    let area = ev.area();
    let (ax, ay, aw, ah) = if fresh {
        (0, 0, alloc.width(), alloc.height())
    } else {
        (area.x(), area.y(), area.width(), area.height())
    };
    {
        let cr = cairo::Context::new(image).ok()?;
        cr.rectangle(f64::from(ax), f64::from(ay), f64::from(aw), f64::from(ah));
        cr.clip();
        cr.set_operator(cairo::Operator::Source);
        cr.set_source_surface(&surface, 0.0, 0.0).ok()?;
        cr.paint().ok()?;
    }
    let changed = (
        (ax * scale).max(0) as u32,
        (ay * scale).max(0) as u32,
        (aw * scale).max(0) as u32,
        (ah * scale).max(0) as u32,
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

/// Sets `view` up for HTML the application did not write (a mail): JavaScript off, every
/// navigation and new window refused but the one the application allows next (`allow`, set
/// just before its own `load_html`; a link's address is sent as `Message::Link`), and no
/// context menu, script dialog, file chooser, permission, download, full screen or
/// notification. WebKit's own pop-ups (a select's list, the context menu, drag and drop) do
/// not work in an off-screen window anyway.
fn harden(view: &WebView, context: &WebContext, allow: &Rc<Cell<bool>>, proxy: Proxy<Message>) {
    if let Some(settings) = WebViewExt::settings(view) {
        settings.set_enable_javascript(false);
        settings.set_enable_javascript_markup(false);
        settings.set_javascript_can_open_windows_automatically(false);
        settings.set_enable_html5_local_storage(false);
        settings.set_enable_html5_database(false);
        settings.set_enable_webgl(false);
        settings.set_enable_webaudio(false);
        settings.set_enable_media_stream(false);
        settings.set_enable_fullscreen(false);
        settings.set_enable_developer_extras(false);
        settings.set_enable_dns_prefetching(false);
        settings.set_enable_hyperlink_auditing(false);
        settings.set_allow_file_access_from_file_urls(false);
        settings.set_allow_universal_access_from_file_urls(false);
    }
    let allow = allow.clone();
    view.connect_decide_policy(move |_, decision, kind| {
        match kind {
            PolicyDecisionType::NavigationAction | PolicyDecisionType::NewWindowAction => {
                let action = decision
                    .downcast_ref::<NavigationPolicyDecision>()
                    .and_then(|d| d.navigation_action());
                let how = action.as_ref().map(|a| a.navigation_type());
                // The application's own load: a navigation of no other kind, asked for once.
                if kind == PolicyDecisionType::NavigationAction
                    && how == Some(NavigationType::Other)
                    && allow.replace(false)
                {
                    decision.use_();
                    return true;
                }
                if how == Some(NavigationType::LinkClicked) {
                    let url = action
                        .as_ref()
                        .and_then(|a| a.request())
                        .and_then(|r| r.uri())
                        .map(|u| u.to_string())
                        .unwrap_or_default();
                    proxy.send(Message::Link(url));
                }
                decision.ignore();
                true
            }
            // A response WebKit cannot show would become a download: refused.
            PolicyDecisionType::Response => {
                let shows = decision
                    .downcast_ref::<ResponsePolicyDecision>()
                    .is_some_and(|r| r.is_mime_type_supported());
                if !shows {
                    decision.ignore();
                    return true;
                }
                false
            }
            _ => {
                decision.ignore();
                true
            }
        }
    });
    view.connect_create(|_, _| None);
    view.connect_context_menu(|_, _, _, _| true);
    view.connect_script_dialog(|_, _| true);
    view.connect_run_file_chooser(|_, request| {
        request.cancel();
        true
    });
    view.connect_permission_request(|_, request| {
        request.deny();
        true
    });
    view.connect_enter_fullscreen(|_| true);
    view.connect_show_notification(|_, _| true);
    view.connect_print(|_, _| true);
    context.connect_download_started(|_, download| download.cancel());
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

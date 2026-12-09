//! A WebKitGTK page in each of two X11 child containers. The probe owns the browser and
//! drives the real pointer and keyboard through XTEST. A second X connection measures
//! the native layout and reads the displayed pixels. Run with `--wayland` for the fallback.
//! Run with `--margin` from the `webview_child_x11_margin` manifest (the host's client-drawn
//! shadow built in) to check the same under the shadow's margin: the route, the children moved
//! by the margin and cut to the rounded content, and their containers' depth.

mod x11;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use mdshared_ui::child_window::{Capabilities, Error};
use mdshared_ui::gfx::{Painter, Rect, rgb};
use mdshared_ui::host::{self, App, Config, Cx, Event, Presented};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

const CHROME: u32 = 0x443866;
const PAGE: u32 = 0x178d85;
const DEADLINE: Duration = Duration::from_secs(25);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::new("Child window probe")
        .size(520.0, 320.0)
        .min_size(400.0, 270.0)
        .native_children(true);
    let finished = Rc::new(Cell::new(false));
    let mode = std::env::args().nth(1);
    if mode.as_deref() == Some("--wayland") {
        host::run(
            config,
            Fallback {
                finished: finished.clone(),
                wayland: true,
            },
        )?;
    } else if mode.as_deref() == Some("--mismatched-display") {
        gtk::init()?;
        let name = std::env::var("MDSHARED_GDK_DISPLAY")?;
        assert_ne!(std::env::var("DISPLAY")?, name);
        let display = gtk::gdk::Display::open(&name).expect("open the second X server");
        gtk::gdk::DisplayManager::get().set_default_display(&display);
        host::run_gtk(
            config,
            Fallback {
                finished: finished.clone(),
                wayland: false,
            },
        )?;
    } else if mode.as_deref() == Some("--margin") {
        // The same content as without the margin where the window manager does not place the
        // window by its `_GTK_FRAME_EXTENTS` (the surface is then the size asked for): 520x320
        // inside a 36 px margin.
        let config = config.size(592.0, 392.0);
        host::run_gtk(config, x11::Probe::new(finished.clone(), true))?;
    } else {
        host::run_gtk(config, x11::Probe::new(finished.clone(), false))?;
    }
    if !finished.get() {
        return Err("the child window probe did not finish".into());
    }
    Ok(())
}

struct Fallback {
    finished: Rc<Cell<bool>>,
    wayland: bool,
}

impl App for Fallback {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        let raw = cx.window().window_handle().unwrap().as_raw();
        if self.wayland {
            assert!(std::env::var_os("DISPLAY").is_none());
            assert!(matches!(raw, RawWindowHandle::Wayland(_)));
        } else {
            assert!(matches!(
                raw,
                RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)
            ));
        }
        assert_eq!(cx.child_window_capabilities(), Capabilities::default());
        assert_eq!(
            cx.create_x11_child_container().err(),
            Some(Error::Unsupported)
        );
        assert_eq!(cx.register_x11_child(raw, None), Err(Error::Unsupported));
        let item = mdshared_ui::menu::Item::new(7, "Reply").into();
        assert_eq!(
            cx.show_native_context_menu(Rect::default(), &[item])
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::Unsupported
        );
        cx.timer_at("timeout", cx.now() + DEADLINE);
    }

    fn event(&mut self, _: &mut Cx<'_, ()>, _: Event) {}

    fn draw(&mut self, _: &mut Cx<'_, ()>, p: &mut Painter, damage: Rect) {
        p.fill(damage, rgb(CHROME));
    }

    fn presented(&mut self, cx: &mut Cx<'_, ()>, result: &Presented) {
        assert!(result.ok);
        if result.on_screen && !self.finished.replace(true) {
            println!(
                "{} declined X11 children and presented the fallback",
                if self.wayland {
                    "Native Wayland"
                } else {
                    "Separate X servers"
                }
            );
            cx.exit();
        }
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, ()>, _: &str) {
        cx.exit();
    }
}

//! A WebKitGTK page in each of two X11 child containers. The probe owns the browser and
//! drives the real pointer and keyboard through XTEST. A second X connection measures
//! the native layout and reads the displayed pixels. Run with `--wayland` for the fallback.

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
    if std::env::args_os().any(|arg| arg == "--wayland") {
        host::run(config, Fallback(finished.clone()))?;
    } else {
        host::run_gtk(config, x11::Probe::new(finished.clone()))?;
    }
    if !finished.get() {
        return Err("the child window probe did not finish".into());
    }
    Ok(())
}

struct Fallback(Rc<Cell<bool>>);

impl App for Fallback {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        assert!(std::env::var_os("DISPLAY").is_none());
        let raw = cx.window().window_handle().unwrap().as_raw();
        assert!(matches!(raw, RawWindowHandle::Wayland(_)));
        assert_eq!(cx.child_window_capabilities(), Capabilities::default());
        assert_eq!(
            cx.create_x11_child_container().err(),
            Some(Error::Unsupported)
        );
        assert_eq!(cx.register_x11_child(raw, None), Err(Error::Unsupported));
        cx.timer_at("timeout", cx.now() + DEADLINE);
    }

    fn event(&mut self, _: &mut Cx<'_, ()>, _: Event) {}

    fn draw(&mut self, _: &mut Cx<'_, ()>, p: &mut Painter, damage: Rect) {
        p.fill(damage, rgb(CHROME));
    }

    fn presented(&mut self, cx: &mut Cx<'_, ()>, result: &Presented) {
        assert!(result.ok);
        if result.on_screen {
            println!("Native Wayland declined X11 children and presented the fallback");
            self.0.set(true);
            cx.exit();
        }
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, ()>, _: &str) {
        cx.exit();
    }
}

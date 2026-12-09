//! The check that a window without `Config::layers` has nothing of the layers: every layer
//! call that can be made is refused (no layer id can be had, so `place_layer` cannot even be
//! tried), no layer frame is ever reported, and the process has loaded neither
//! DirectComposition nor Direct3D 11 after presenting thirty frames. Built with the feature
//! `layers` on, which is the case that could go wrong: with it off the code is not compiled at
//! all. A program of its own, because the example `layers` links Direct3D itself (its capture
//! and its swap chain), so those libraries are in that process whatever the host does.
//!
//! `cargo run --release -p mdshared-ui --features host,layers --example layers_off`, with
//! `MDSHARED_BACKGROUND=1`. It ends by itself, prints one line that starts with OFF and ends
//! with PASS or FAIL, and exits with 1 on FAIL.

#[cfg(not(windows))]
fn main() {
    eprintln!("Composition layers need Windows.");
}

#[cfg(windows)]
fn main() {
    if let Err(e) = mdshared_ui::host::run(off::Off::config(), off::Off::default()) {
        eprintln!("host: {e}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod off {
    use std::time::Duration;

    use mdshared_ui::gfx::{Painter, Rect};
    use mdshared_ui::host::{App, Config, Cx, Event, LayerError, Presented};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::core::w;

    /// Whether the process has loaded dcomp.dll, and d3d11.dll.
    fn loaded() -> (bool, bool) {
        // SAFETY: queries of the process's own module list by static names; nothing is loaded.
        unsafe {
            (
                GetModuleHandleW(w!("dcomp.dll")).is_ok(),
                GetModuleHandleW(w!("d3d11.dll")).is_ok(),
            )
        }
    }

    #[derive(Default)]
    pub struct Off {
        frames: u32,
        refused: bool,
        no_report: bool,
    }

    impl Off {
        pub fn config() -> Config {
            // No `.layers(true)`: the window every application has today.
            Config::new("layers off")
                .size(640.0, 420.0)
                .background_from_env()
        }
    }

    impl App for Off {
        type Message = ();

        fn start(&mut self, cx: &mut Cx<'_, ()>) {
            self.refused = cx.create_layer() == Err(LayerError::Disabled)
                && cx.commit_layers() == Err(LayerError::Disabled)
                && cx.rebuild_layers() == Err(LayerError::Disabled);
            self.no_report = true;
            cx.wake_at(cx.now() + Duration::from_millis(100));
            cx.timer_at("end", cx.now() + Duration::from_secs(20));
        }

        fn timer_fired(&mut self, cx: &mut Cx<'_, ()>, _name: &str) {
            println!("OFF: timed out after {} frames", self.frames);
            cx.exit();
        }

        fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
            match event {
                Event::Wake(_) if self.frames < 30 => cx.request_redraw_all(),
                Event::Wake(_) => {
                    let (dcomp, d3d11) = loaded();
                    let pass = self.refused && self.no_report && !dcomp && !d3d11;
                    println!(
                        "OFF: layer calls refused as Disabled: {} | no layer frame reported: {} | dcomp.dll \n                         loaded: {dcomp} | d3d11.dll loaded: {d3d11} | frames presented: {} | {}",
                        self.refused,
                        self.no_report,
                        self.frames,
                        if pass { "PASS" } else { "FAIL" }
                    );
                    if !pass {
                        std::process::exit(1);
                    }
                    cx.exit();
                }
                Event::CloseRequested => cx.exit(),
                _ => {}
            }
        }

        fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, _damage: Rect) {
            let (w, h) = cx.size();
            p.fill(Rect::new(0.0, 0.0, w, h), [70, 90, 110]);
            self.no_report &= cx.last_layer_frame().is_none();
        }

        fn presented(&mut self, cx: &mut Cx<'_, ()>, report: &Presented) {
            if report.repeat {
                return;
            }
            self.frames += 1;
            self.no_report &= cx.last_layer_frame().is_none();
            cx.wake_at(cx.now() + Duration::from_millis(5));
        }
    }
}

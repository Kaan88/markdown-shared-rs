//! `taskbar::Overlay` on a real taskbar button: a plain window whose button carries a count.
//! Each key press adds one, Backspace clears it. `--check` sets 3, saves the badge as
//! `taskbar_badge.png` in the current folder, prints whether the shell took it, and exits.

#[cfg(not(windows))]
fn main() {
    println!("taskbar_badge is for Windows: the overlay is Windows only");
}

#[cfg(windows)]
fn main() {
    demo::run();
}

#[cfg(windows)]
mod demo {
    use mdshared_ui::taskbar::{self, Overlay};
    use mdshared_ui::theme::LIGHT;
    use winit::application::ApplicationHandler;
    use winit::event::{ElementState, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
    use winit::keyboard::{Key, NamedKey};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use winit::window::{Window, WindowId};

    struct App {
        check: bool,
        tries: u32,
        count: u32,
        window: Option<Window>,
        overlay: Option<Overlay>,
    }

    impl App {
        fn hwnd(&self) -> Option<windows_sys::Win32::Foundation::HWND> {
            match self.window.as_ref()?.window_handle().ok()?.as_raw() {
                RawWindowHandle::Win32(h) => Some(h.hwnd.get() as _),
                _ => None,
            }
        }

        fn show(&mut self) -> std::io::Result<()> {
            let hwnd = self
                .hwnd()
                .ok_or_else(|| std::io::Error::other("no window"))?;
            let label = format!("{} new", self.count);
            let overlay = self.overlay.as_mut().expect("made in resumed");
            overlay.set_count(hwnd, self.count, &LIGHT, &label)
        }
    }

    impl ApplicationHandler for App {
        fn resumed(&mut self, el: &ActiveEventLoop) {
            if self.window.is_none() {
                let attrs = Window::default_attributes().with_title("taskbar badge");
                self.window = Some(el.create_window(attrs).expect("a window"));
                self.overlay = Some(Overlay::new().expect("the taskbar"));
                if self.check {
                    self.count = 3;
                    let png = taskbar::count_badge(3, &LIGHT, 64).expect("a badge");
                    let mut bmp = mdshared_text::Bitmap::new(64, 64);
                    bmp.clear([255, 255, 255]);
                    bmp.image(&png.rgba, 64, 64, 0.0, 0.0, 64.0, 64.0);
                    bmp.write_png(std::path::Path::new("taskbar_badge.png"))
                        .expect("saved");
                }
                el.set_control_flow(ControlFlow::Poll);
            }
        }

        fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
            match event {
                WindowEvent::CloseRequested => el.exit(),
                WindowEvent::KeyboardInput { event, .. }
                    if event.state == ElementState::Pressed && !self.check =>
                {
                    self.count = match event.logical_key {
                        Key::Named(NamedKey::Backspace) => 0,
                        _ => self.count + 1,
                    };
                    if let Err(e) = self.show() {
                        eprintln!("overlay: {e}");
                    }
                }
                _ => {}
            }
        }

        fn about_to_wait(&mut self, el: &ActiveEventLoop) {
            if !self.check || self.tries == u32::MAX {
                return;
            }
            // The button exists a moment after the window shows; try for about five seconds.
            self.tries += 1;
            match self.show() {
                Ok(()) => {
                    println!("the shell took the overlay after {} tries", self.tries);
                    self.tries = u32::MAX;
                    std::thread::sleep(std::time::Duration::from_secs(10));
                    el.exit();
                }
                Err(e) if self.tries >= 500 => {
                    println!("the shell refused the overlay: {e}");
                    self.tries = u32::MAX;
                    el.exit();
                }
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
    }

    pub fn run() {
        let mut app = App {
            check: std::env::args().any(|a| a == "--check"),
            tries: 0,
            count: 0,
            window: None,
            overlay: None,
        };
        EventLoop::new()
            .expect("an event loop")
            .run_app(&mut app)
            .expect("ran");
    }
}

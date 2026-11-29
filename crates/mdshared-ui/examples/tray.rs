//! Puts an icon in the system's tray and prints what the person does with it:
//! `cargo run -p mdshared-ui --example tray -- [seconds]`.
//!
//! Click the icon, middle-click it, or open its menu (a right click) and choose an item; each
//! event is printed. "Shuffle" turns its tick on and off, which changes the menu; the tooltip
//! counts the events. It exits after the given seconds (default 60), or when "Quit" is chosen.
//!
//! On macOS the icon is a one-colour template glyph (a ring around a dot), which the system
//! draws in the menu bar's colour; elsewhere the call that asks for it does nothing.
//!
//! On macOS the status item needs the main thread's run loop, so there it runs a winit loop
//! with no window, wired as an application would be. It also prints "reopen" when it is opened
//! again while running (only as a bundle; `.github/scripts/mac-tray-smoke.sh` makes one), and
//! after the given seconds drops the tray from another thread and stays five seconds more, so
//! the icon can be seen to go.

use std::time::{Duration, Instant};

use mdshared_text::image::Image;
use mdshared_ui::menu::Item;
use mdshared_ui::tray::{Event, Identity, Tray};

const PLAY: u32 = 1;
const SHUFFLE: u32 = 2;
const QUIT: u32 = 3;

/// A round note-blue icon, 32 px.
fn icon() -> Image {
    let size = 32u32;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = (x as f32 - 15.5, y as f32 - 15.5);
            let inside = (dx * dx + dy * dy).sqrt() <= 15.0;
            rgba.extend_from_slice(if inside {
                &[30, 120, 220, 255]
            } else {
                &[0, 0, 0, 0]
            });
        }
    }
    Image::new(size, size, rgba).expect("the icon's size matches its pixels")
}

/// A ring around a dot, black on transparency with the shape in the alpha, `size` px square:
/// drawn on a grid of 18 with a pixel of room around it, smoothed by sixteen samples a pixel.
fn glyph(size: u32) -> Image {
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    let unit = 18.0 / size as f32;
    for y in 0..size {
        for x in 0..size {
            let mut hits = 0u32;
            for s in 0..16u32 {
                let sx = (x as f32 + ((s % 4) as f32 + 0.5) / 4.0) * unit - 9.0;
                let sy = (y as f32 + ((s / 4) as f32 + 0.5) / 4.0) * unit - 9.0;
                let r = (sx * sx + sy * sy).sqrt();
                hits += u32::from(r <= 3.0 || (6.0..=8.0).contains(&r));
            }
            rgba.extend_from_slice(&[0, 0, 0, (hits * 255 / 16) as u8]);
        }
    }
    Image::new(size, size, rgba).expect("the glyph's size matches its pixels")
}

fn menu(shuffle: bool) -> Vec<Item<u32>> {
    vec![
        Item::new(PLAY, "&Play / Pause").hint("Space"),
        Item::new(SHUFFLE, "&Shuffle").checked(shuffle),
        Item {
            separator_before: true,
            ..Item::new(QUIT, "&Quit")
        },
    ]
}

/// The tray and what the example keeps about it.
struct Demo {
    tray: Tray,
    shuffle: bool,
    count: u32,
}

impl Demo {
    /// Puts the icon in the tray with its menu; `None`, with the reason printed, when the
    /// system has no tray to give.
    fn start(wake: impl Fn() + Send + Sync + 'static) -> Option<Demo> {
        let identity = Identity {
            name: "mdshared example",
            id: "mdshared_example",
        };
        let mut tray = match Tray::new(&identity, &icon(), wake) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("no tray icon: {e}");
                return None;
            }
        };
        // Does something on macOS only.
        if let Err(e) = tray.set_template_icon(&[glyph(18), glyph(36)]) {
            eprintln!("template icon: {e}");
        }
        if let Err(e) = tray.set_menu(&menu(false)) {
            eprintln!("menu: {e}");
        }
        _ = tray.set_tooltip("mdshared example: no events yet");
        println!("the icon is in the tray");
        Some(Demo {
            tray,
            shuffle: false,
            count: 0,
        })
    }

    /// Prints and answers the events that wait; false when "Quit" was chosen.
    fn answer(&mut self) -> bool {
        for event in self.tray.events() {
            println!("{event:?}");
            self.count += 1;
            _ = self
                .tray
                .set_tooltip(&format!("mdshared example: {} events", self.count));
            match event {
                Event::Chosen(QUIT) => return false,
                Event::Chosen(SHUFFLE) => {
                    self.shuffle = !self.shuffle;
                    _ = self.tray.set_menu(&menu(self.shuffle));
                }
                _ => {}
            }
        }
        true
    }
}

/// How long to run, from the first argument.
fn seconds() -> Duration {
    Duration::from_secs(
        std::env::args()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(60),
    )
}

#[cfg(not(target_os = "macos"))]
fn main() {
    let Some(mut demo) = Demo::start(|| {}) else {
        return;
    };
    let end = Instant::now() + seconds();
    while Instant::now() < end {
        if !demo.answer() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{Demo, Duration, Instant, seconds};
    use mdshared_ui::open_documents;
    use winit::application::ApplicationHandler;
    use winit::event::{StartCause, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
    use winit::window::WindowId;

    enum Message {
        Tray,
        Reopen,
    }

    struct App {
        proxy: EventLoopProxy<Message>,
        demo: Option<Demo>,
        /// When to drop the tray, and after that when to exit.
        end: Instant,
        dropped: bool,
    }

    impl ApplicationHandler<Message> for App {
        fn resumed(&mut self, el: &ActiveEventLoop) {
            let proxy = self.proxy.clone();
            self.demo = Demo::start(move || _ = proxy.send_event(Message::Tray));
            if self.demo.is_none() {
                el.exit();
            }
            self.end = Instant::now() + seconds();
        }

        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

        fn user_event(&mut self, el: &ActiveEventLoop, message: Message) {
            match message {
                Message::Reopen => println!("reopen"),
                Message::Tray => {
                    if self.demo.as_mut().is_some_and(|d| !d.answer()) {
                        el.exit();
                    }
                }
            }
        }

        fn new_events(&mut self, el: &ActiveEventLoop, cause: StartCause) {
            if !matches!(cause, StartCause::ResumeTimeReached { .. }) {
                return;
            }
            if self.dropped {
                el.exit();
            } else if let Some(demo) = self.demo.take() {
                // From another thread, the harder of the two ways to take the icon away.
                _ = std::thread::spawn(move || drop(demo)).join();
                println!("the icon was dropped");
                self.dropped = true;
                self.end = Instant::now() + Duration::from_secs(5);
            }
        }

        fn about_to_wait(&mut self, el: &ActiveEventLoop) {
            el.set_control_flow(ControlFlow::WaitUntil(self.end));
        }
    }

    pub(super) fn run() {
        let el = EventLoop::<Message>::with_user_event()
            .build()
            .expect("an event loop");
        let proxy = el.create_proxy();
        open_documents::on_reopen(move || _ = proxy.send_event(Message::Reopen));
        let mut app = App {
            proxy: el.create_proxy(),
            demo: None,
            end: Instant::now() + seconds(),
            dropped: false,
        };
        el.run_app(&mut app).expect("the event loop ran");
    }
}

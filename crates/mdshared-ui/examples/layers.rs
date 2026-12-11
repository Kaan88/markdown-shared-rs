//! Composition layers (feature `layers`, Windows): content the system's compositor shows inside
//! a host window, under the toolkit's own menus and dialogs. See `mdshared_ui::host::layers`.
//!
//! `cargo run --release -p mdshared-ui --features host,layers --example layers -- <what>`, with
//! `MDSHARED_BACKGROUND=1` to keep the window from taking the keyboard. `<what>` is one of:
//!
//! - nothing, or `demo [--shots] [--software] [--seconds N] [--rounded]`: two slots, a WebView2 page in
//!   composition mode and a swap chain whose picture moves, under a menu with its shadow or a
//!   dialog with its scrim, light and dark (`layers/demo.rs` has the keys). The WebView2 is a
//!   development dependency of this example only (`webview2-com`, already used by the example
//!   `webview_child`); the toolkit crate depends on no web engine.
//! - `sync [--resize] [--frames N] [--software] [--no-jitter] [--control]`: whether the
//!   window's own pixels and the layers reach the screen together, by Windows.Graphics.Capture
//!   of the window itself (`layers/sync.rs`): 600 scrolled frames, or 200 resize steps.
//! - `cost [WxH] [--frames N] [--software]`: what the layers add to a frame on the loop's
//!   thread (`layers/cost.rs`), at 2560x1440 unless a size is given.
//! - `webresize [--bounds presented|draw|hold] [--interval MS] [--cycles N] [--silent] [--drag]`: a WebView2 page
//!   in a slot that follows the window's edges while the window is resized in steps, read by
//!   Windows.Graphics.Capture: whether the page's edge and the window's own pixels move in the
//!   same composed picture (`layers/webresize.rs`), with the page sized at one of three
//!   moments; `hold` is `Cx::hold_layers` and `Cx::release_layers` at work.
//!
//! That a window made without `Config::layers` has nothing of the layers is the example
//! `layers_off`'s to show.
//!
//! Every run but the plain demo ends by itself and prints lines that start with RESULT, COST,
//! SHOT, FOCUS or REBUILD. Pictures and tables go to `target/specimen/layers-*`.

#[cfg(windows)]
#[path = "layers/capture.rs"]
mod capture;
#[cfg(windows)]
#[path = "layers/content.rs"]
mod content;
#[cfg(windows)]
#[path = "layers/cost.rs"]
mod cost;
#[cfg(windows)]
#[path = "layers/demo.rs"]
mod demo;
#[cfg(windows)]
#[path = "layers/sync.rs"]
mod sync;
#[cfg(windows)]
#[path = "layers/web.rs"]
mod web;
#[cfg(windows)]
#[path = "layers/webresize.rs"]
mod webresize;

/// Where the pictures and tables go: the workspace's `target/specimen`.
#[cfg(windows)]
fn out_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen")
}

/// The host window's handle, for the capture and the web view.
#[cfg(windows)]
fn hwnd_of(w: &winit::window::Window) -> windows::Win32::Foundation::HWND {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match w.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => {
            windows::Win32::Foundation::HWND(h.hwnd.get() as *mut core::ffi::c_void)
        }
        _ => windows::Win32::Foundation::HWND::default(),
    }
}

/// A window handle as the host's child registration takes it.
#[cfg(windows)]
fn raw_handle(h: windows::Win32::Foundation::HWND) -> winit::raw_window_handle::RawWindowHandle {
    use winit::raw_window_handle::{RawWindowHandle, Win32WindowHandle};
    let n = std::num::NonZeroIsize::new(h.0 as isize).unwrap_or(std::num::NonZeroIsize::MIN);
    RawWindowHandle::Win32(Win32WindowHandle::new(n))
}

#[cfg(windows)]
fn main() {
    use mdshared_ui::host;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let value = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let frames = |default: usize| {
        value("--frames")
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let software = has("--software");
    let result = match args.first().map(String::as_str) {
        Some("sync") => {
            let resize = has("--resize");
            let label = format!(
                "{}{}{}{}",
                if resize { "resize" } else { "scroll" },
                if software { "-software" } else { "" },
                if has("--no-jitter") { "-nojitter" } else { "" },
                if has("--control") { "-control" } else { "" },
            );
            let app = sync::Sync::new(sync::Opts {
                frames: frames(if resize { 200 } else { 600 }),
                resize,
                software,
                jitter: !has("--no-jitter"),
                control: has("--control"),
                label,
            });
            host::run(app.config(), app)
        }
        Some("webresize") => {
            let (bounds, name) = match value("--bounds").as_deref() {
                Some("draw") => (webresize::Bounds::Draw, "draw"),
                Some("hold") => (webresize::Bounds::Hold, "hold"),
                _ => (webresize::Bounds::Presented, "presented"),
            };
            let app = webresize::WebResize::new(webresize::Opts {
                bounds,
                interval: std::time::Duration::from_millis(
                    value("--interval")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(16),
                ),
                cycles: value("--cycles").and_then(|v| v.parse().ok()).unwrap_or(2),
                label: format!(
                    "webresize-{name}{}{}",
                    if has("--silent") { "-silent" } else { "" },
                    if has("--drag") { "-drag" } else { "" }
                ),
                silent: has("--silent"),
                drag: has("--drag"),
            });
            host::run(app.config(), app)
        }
        Some("cost") => {
            let size = args
                .get(1)
                .and_then(|s| s.split_once('x'))
                .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                .unwrap_or((2560, 1440));
            let app = cost::Cost::new(size, frames(300), software);
            host::run(app.config(), app)
        }
        None | Some("demo") => {
            let seconds = value("--seconds").and_then(|v| v.parse().ok());
            let app = demo::Demo::new(has("--shots"), software, seconds)
                .rounded(if has("--rounded") { 14.0 } else { 0.0 });
            host::run(app.config(), app)
        }
        Some(other) => {
            eprintln!("layers: unknown mode {other}; one of demo, sync, cost, webresize");
            Ok(())
        }
    };
    if let Err(e) = result {
        eprintln!("host: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Composition layers need Windows.");
}

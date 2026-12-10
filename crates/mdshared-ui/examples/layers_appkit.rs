//! Composition layers on macOS (feature `layers`): a `WKWebView` and a plain coloured view
//! shown in two layers of a host window, under a menu-like box with its shadow and a
//! translucent scrim that the toolkit draws across them. The macOS counterpart of the Windows
//! example `layers` (`demo`); see `mdshared_ui::host::layers`.
//!
//! `cargo run --release -p mdshared-ui --features host,layers --example layers_appkit` runs a
//! self-check and ends by itself: `layer_capabilities` says `embedding` and `system`; the
//! slots' views lie where the slots are, before and after a move, a resize of the window and a
//! rebuild; a press over the toolkit's box reaches the toolkit and one on open content reaches
//! the content, and `layer_open_at` names the layer at open content and nothing under the box
//! or off the slots; the composed window shows the page, the coloured view, the box (the same colour over a layer as beside it) and the scrim's
//! darkening; the keyboard going into the page and back is `ChildFocus(Some)` and
//! `ChildFocus(None)`; mouse events posted to the application's own queue (they pass AppKit's
//! event monitors and hit test as real ones do): a click on the open page is told as
//! `Event::LayerPress` for the page's layer at the click's place, with no `Press`, and one on
//! the box over the page is a `Press` and no `LayerPress`; the pointer moved from the page onto
//! the box takes the page's `:hover` off (a mark on the page turns red under `:hover`; SKIP
//! where posted moves do not hover the page, as in a window that is not the key window); a
//! removed layer leaves the window. Each check prints a line that starts with CHECK, and the
//! last line is `RESULT PASS` or `RESULT FAIL` (exit code 1). Colour checks need the right to
//! record the screen and say SKIP without it; focus checks need the window to be the key window
//! and say SKIP when it is not. With `-- --shots DIR` the self-check also writes a picture of
//! its window for each state it checks.
//!
//! `-- --hold SECONDS [--animate] [--resize] [--shots DIR]` shows the window for that long with
//! no checks: the coloured slot slides to and fro (`--animate`) and the window grows and
//! shrinks (`--resize`), for looking at by eye; with `--shots` it writes eight pictures of its
//! own window to `DIR`, a quarter of a second apart (lines that start with SHOT).

#[cfg(target_os = "macos")]
#[path = "layers_appkit/platform.rs"]
mod platform;

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("layers_appkit needs macOS; the Windows example is `layers`.");
}

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    demo::run()
}

#[cfg(target_os = "macos")]
mod demo {
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::process::ExitCode;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use mdshared_ui::child_window::Id;
    use mdshared_ui::gfx::{Face, Painter, Rect, Rgb};
    use mdshared_ui::host::{self, App, Button, Config, Cx, Event, LayerId, Presented};
    use objc2::rc::Retained;
    use objc2_app_kit::NSView;
    use objc2_web_kit::WKWebView;
    use winit::dpi::LogicalSize;
    use winit::raw_window_handle::{AppKitWindowHandle, RawWindowHandle};

    use super::platform::{self, Hit};

    const PAGE_RGB: [u8; 3] = [0x38, 0xa4, 0x82];
    const PAGE: &str = r#"<!doctype html>
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>
  html, body { background: #38a482; margin: 0; height: 100% }
  body { font: 15px system-ui; color: #fff; padding: 14px; box-sizing: border-box }
  input { font: inherit; margin-top: 8px }
  #mark { position: fixed; left: 12px; bottom: 12px; width: 48px; height: 24px; background: #2f6f5b }
  html:hover #mark { background: #e03030 }
</style>
<div id="mark"></div>
<h3>A web page in a layer</h3>
<p>The box and the scrim are the toolkit's, drawn over the page.</p>
<input placeholder="Type here">"#;
    /// The plain view's colour, and the slot's ground under it.
    const PLAIN_RGB: [u8; 3] = [0xc0, 0x38, 0x72];
    const WINDOW: Rgb = [0xf3, 0xf3, 0xf3];
    const BOX: Rgb = [0x2b, 0x4c, 0xc8];
    const INK: Rgb = [0x20, 0x20, 0x20];
    const FIRST_SIZE: (f64, f64) = (760.0, 480.0);

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Phase {
        Load,
        Settle(&'static str),
        /// Posted mouse input: the step, see `Demo::input`.
        Input(u32),
        Move(u32),
        Resize,
        FocusIn,
        FocusOut,
        Rebuild,
        Remove,
        Done,
        Hold,
    }

    struct Demo {
        phase: Phase,
        web_layer: Option<LayerId>,
        plain_layer: Option<LayerId>,
        web: Option<Retained<WKWebView>>,
        plain: Option<Retained<NSView>>,
        /// Reference squares of the page's and the plain view's colours, outside the layers.
        swatches: Vec<Retained<NSView>>,
        focus_id: Option<Id>,
        /// What the posted input brought: `Event::LayerPress`es and `Event::Press`es.
        layer_presses: Vec<(LayerId, Button, f32, f32)>,
        presses: u32,
        /// The page's hover mark as read before the pointer came onto the page.
        mark_off: Option<[u8; 3]>,
        shift: f32,
        size: (f32, f32),
        checks: Vec<(String, Option<bool>, String)>,
        hold: Option<(Instant, Duration, bool, bool)>,
        /// With `--shots DIR`: where hold mode writes pictures of its own window, and how many
        /// it has written.
        shots: Option<(std::path::PathBuf, u32)>,
        outcome: Rc<Cell<Option<bool>>>,
    }

    impl Demo {
        fn web_slot(&self) -> Rect {
            Rect::new(20.0, 60.0, 330.0, self.size.1 - 140.0)
        }

        fn plain_slot(&self) -> Rect {
            Rect::new(370.0 + self.shift, 60.0, 300.0, self.size.1 - 140.0)
        }

        fn menu(&self) -> Rect {
            Rect::new(250.0, 100.0, 200.0, 120.0)
        }

        fn scrim(&self) -> Rect {
            let s = self.plain_slot();
            Rect::new(s.x, s.y + s.h - 60.0, s.w, 60.0)
        }

        fn target(&self, cx: &Cx<'_, ()>, layer: Option<LayerId>) -> Option<*mut c_void> {
            cx.layer_target(layer?).ok().map(|t| t.visual)
        }

        fn note(&mut self, name: &str, ok: Option<bool>, detail: String) {
            let word = match ok {
                Some(true) => "PASS",
                Some(false) => "FAIL",
                None => "SKIP",
            };
            println!("CHECK {name} {word} {detail}");
            self.checks.push((name.to_string(), ok, detail));
        }

        fn after(&self, cx: &mut Cx<'_, ()>, name: &str, ms: u64) {
            cx.timer_at(name, cx.now() + Duration::from_millis(ms));
        }

        /// Every check of one state of the window.
        fn check(&mut self, cx: &mut Cx<'_, ()>, label: &str) {
            if let Some((dir, _)) = &self.shots {
                let path = dir.join(format!("layers-appkit-check-{label}.png"));
                let ok = platform::save_window(cx.window(), &path);
                println!(
                    "SHOT {} {}",
                    path.display(),
                    if ok { "ok" } else { "FAILED" }
                );
            }
            let web_t = self.target(cx, self.web_layer);
            let plain_t = self.target(cx, self.plain_layer);
            // The slot views lie where the slots are.
            for (name, target, slot) in [
                ("web", web_t, self.web_slot()),
                ("plain", plain_t, self.plain_slot()),
            ] {
                let Some(t) = target else {
                    continue;
                };
                let got = platform::slot_frame(t);
                let want = (
                    f64::from(slot.x),
                    f64::from(slot.y),
                    f64::from(slot.w),
                    f64::from(slot.h),
                );
                let ok = got.is_some_and(|((x, y, w, h), shown)| {
                    shown
                        && (x - want.0).abs() < 0.01
                        && (y - want.1).abs() < 0.01
                        && (w - want.2).abs() < 0.01
                        && (h - want.3).abs() < 0.01
                });
                self.note(
                    &format!("{label}/{name}-frame"),
                    Some(ok),
                    format!("view {got:?}, slot {want:?}"),
                );
            }
            // Presses: on the box over the page, on the open page, on the open plain view.
            let targets: Vec<*mut c_void> = [web_t, plain_t].into_iter().flatten().collect();
            let menu = self.menu();
            let over = (f64::from(menu.x) + 50.0, f64::from(menu.y) + 60.0);
            let web_open = (60.0, f64::from(self.web_slot().y) + 220.0);
            let plain = self.plain_slot();
            let plain_open = (f64::from(plain.x) + 200.0, f64::from(plain.y) + 150.0);
            let window = cx.window();
            let hits = [
                ("press-on-box", over, Hit::Toolkit),
                ("press-on-page", web_open, Hit::Content(0)),
                ("press-on-plain", plain_open, Hit::Content(1)),
            ];
            let results: Vec<_> = hits
                .iter()
                .map(|&(n, (x, y), want)| (n, platform::hit(window, x, y, &targets), want))
                .collect();
            for (n, got, want) in results {
                self.note(
                    &format!("{label}/{n}"),
                    Some(got == want),
                    format!("{got:?}, want {want:?}"),
                );
            }
            // The open ground as the host noted it from the frames: the page's layer at the open
            // page (at the place inside its slot), nothing under the box, the plain view's layer
            // at its open part, nothing on the window's own ground.
            let web_slot = self.web_slot();
            let open_at = |(x, y): (f64, f64)| cx.layer_open_at(x as f32, y as f32);
            let in_web = (
                web_open.0 as f32 - web_slot.x,
                web_open.1 as f32 - web_slot.y,
            );
            let grounds = [
                (
                    "open-ground-page",
                    open_at(web_open),
                    self.web_layer.map(|l| (l, in_web.0, in_web.1)),
                ),
                ("open-ground-under-box", open_at(over), None),
                (
                    "open-ground-plain",
                    open_at(plain_open),
                    self.plain_layer.map(|l| (l, 200.0, 150.0)),
                ),
                ("open-ground-window", open_at((10.0, 30.0)), None),
            ];
            for (n, got, want) in grounds {
                let ok = match (got, want) {
                    (Some(g), Some(w)) => {
                        g.0 == w.0 && (g.1 - w.1).abs() < 0.01 && (g.2 - w.2).abs() < 0.01
                    }
                    (None, None) => true,
                    _ => false,
                };
                self.note(
                    &format!("{label}/{n}"),
                    Some(ok),
                    format!("{got:?}, want {want:?}"),
                );
            }
            // Colours, as composed.
            let gap = (f64::from(menu.x) + 110.0, f64::from(menu.y) + 60.0);
            let scrim = self.scrim();
            let scrim_at = (f64::from(scrim.x) + 200.0, f64::from(scrim.y) + 30.0);
            let read = |(x, y): (f64, f64)| platform::pixel(window, x, y);
            let (p_over, p_gap, p_web, p_plain, p_scrim) = (
                read(over),
                read(gap),
                read(web_open),
                read(plain_open),
                read(scrim_at),
            );
            // Where `start` put the swatches (they stay there when the window grows).
            let (ref_page, ref_plain) = (
                read((FIRST_SIZE.0 - 52.0, 28.0)),
                read((FIRST_SIZE.0 - 28.0, 28.0)),
            );
            let near = |a: [u8; 3], b: [u8; 3], d: i32| {
                a.iter()
                    .zip(b)
                    .all(|(&x, y)| (i32::from(x) - i32::from(y)).abs() <= d)
            };
            let mut colour = |n: &str, got: Option<[u8; 3]>, want: Option<[u8; 3]>, d: i32| {
                let ok = got.zip(want).map(|(g, w)| near(g, w, d));
                self.note(
                    &format!("{label}/{n}"),
                    ok,
                    format!("{got:02x?}, want {want:02x?} within {d}"),
                );
            };
            colour("colour-box-over-page-as-beside", p_over, p_gap, 3);
            // The content as composed in its layer against the same colour shown straight in
            // the window (the capture goes through the display's profile).
            colour("colour-open-page", p_web, ref_page, 3);
            colour("colour-open-plain", p_plain, ref_plain, 3);
            // About half the plain view's light (the scrim is black at alpha 0.5): each channel
            // between 0.4 and 0.6 of the open view's, as read back. The capture's colour
            // conversion is not linear in the stored levels, so a fixed distance from half
            // depends on the display (measured 0.52 to 0.57 on two Macs).
            let ratio = p_scrim.zip(p_plain).map(|(s, o)| {
                s.iter()
                    .zip(o)
                    .all(|(&s, o)| o > 0 && (0.4..=0.6).contains(&(f32::from(s) / f32::from(o))))
            });
            self.note(
                &format!("{label}/colour-scrim-over-plain"),
                ratio,
                format!("{p_scrim:02x?} over {p_plain:02x?}, each channel 0.4 to 0.6 of it"),
            );
        }

        fn finish(&mut self, cx: &mut Cx<'_, ()>) {
            let failed = self.checks.iter().filter(|c| c.1 == Some(false)).count();
            let skipped = self.checks.iter().filter(|c| c.1.is_none()).count();
            println!(
                "RESULT {} ({} checks, {failed} failed, {skipped} skipped)",
                if failed == 0 { "PASS" } else { "FAIL" },
                self.checks.len()
            );
            self.outcome.set(Some(failed == 0));
            self.phase = Phase::Done;
            cx.exit();
        }

        fn attach_all(&mut self, cx: &mut Cx<'_, ()>) {
            if let (Some(web), Some(t)) = (self.web.clone(), self.target(cx, self.web_layer)) {
                platform::attach(&web, t);
            }
            if let (Some(plain), Some(t)) = (self.plain.clone(), self.target(cx, self.plain_layer))
            {
                platform::attach(&plain, t);
            }
            if let Some(t) = self.target(cx, self.web_layer) {
                let raw = RawWindowHandle::AppKit(AppKitWindowHandle::new(
                    std::ptr::NonNull::new(t).expect("a target"),
                ));
                match cx.register_focus_child(raw) {
                    Ok(id) => self.focus_id = Some(id),
                    Err(e) => self.note("register-focus", Some(false), format!("{e:?}")),
                }
            }
        }

        fn next(&mut self, cx: &mut Cx<'_, ()>) {
            match self.phase {
                Phase::Settle("first") => {
                    self.check(cx, "first");
                    self.phase = Phase::Move(0);
                    cx.request_redraw_all();
                }
                Phase::Settle("moved") => {
                    self.check(cx, "moved");
                    self.phase = Phase::Resize;
                    let (w, h) = FIRST_SIZE;
                    let _ = cx
                        .window()
                        .request_inner_size(LogicalSize::new(w + 120.0, h + 80.0));
                    self.after(cx, "resized", 700);
                }
                Phase::Settle("resized") => {
                    self.check(cx, "resized");
                    self.phase = Phase::FocusIn;
                    let ok = self.web.as_ref().is_some_and(|w| platform::focus(w));
                    if !ok || !cx.window().has_focus() {
                        self.note(
                            "focus",
                            None,
                            String::from("the window is not the key window"),
                        );
                        self.rebuild(cx);
                    } else {
                        self.after(cx, "focus timeout", 2000);
                    }
                }
                Phase::Settle("rebuilt") => {
                    self.check(cx, "rebuilt");
                    // Last, as it moves the keyboard into the page and back.
                    self.phase = Phase::Input(0);
                    self.input(cx);
                }
                Phase::Remove => {
                    let plain_open = {
                        let s = self.plain_slot();
                        (f64::from(s.x) + 200.0, f64::from(s.y) + 150.0)
                    };
                    let target = self.target(cx, self.plain_layer);
                    let removed = self.plain_layer.take().is_some_and(|l| cx.remove_layer(l));
                    let gone = target.and_then(platform::slot_frame);
                    let hit = platform::hit(cx.window(), plain_open.0, plain_open.1, &[]);
                    self.note(
                        "removed",
                        Some(removed && gone.is_none() && hit == Hit::Toolkit),
                        format!("removed {removed}, view {gone:?}, press {hit:?}"),
                    );
                    self.finish(cx);
                }
                _ => {}
            }
        }

        /// Mouse input posted to the application's own event queue (as the window server would
        /// deliver it, through AppKit's event monitors and hit test), one step a timer:
        /// hover on the page, then off it onto the box drawn over it, then a press on the open
        /// page and one on the box.
        fn input(&mut self, cx: &mut Cx<'_, ()>) {
            let Phase::Input(step) = self.phase else {
                return;
            };
            let menu = self.menu();
            let over = (f64::from(menu.x) + 50.0, f64::from(menu.y) + 60.0);
            let gap = (f64::from(menu.x) + 110.0, f64::from(menu.y) + 160.0);
            let web = self.web_slot();
            let open = (60.0, f64::from(web.y) + 220.0);
            // Away from where the colour checks read the page.
            let click = (200.0, f64::from(web.y) + 160.0);
            let mark = (f64::from(web.x) + 36.0, f64::from(web.y + web.h) - 24.0);
            let red = |c: Option<[u8; 3]>| c.map(|c| c[0] > 0xb0 && c[1] < 0x70);
            let window = cx.window();
            match step {
                // Onto the window's own ground, beside the page.
                0 => platform::post_move(window, gap.0, gap.1),
                1 => {
                    self.mark_off = platform::pixel(window, mark.0, mark.1);
                    platform::post_move(window, open.0, open.1);
                }
                2 => {
                    let on = red(platform::pixel(window, mark.0, mark.1));
                    if on != Some(true) {
                        self.note(
                            "hover-on-page",
                            None,
                            format!("posted moves do not hover the page here ({on:?})"),
                        );
                    } else {
                        self.note("hover-on-page", Some(true), String::from("the page hovers"));
                    }
                    platform::post_move(window, over.0, over.1);
                }
                3 => {
                    let mark_now = platform::pixel(window, mark.0, mark.1);
                    let hovered = self.checks.last().is_some_and(|c| c.1 == Some(true));
                    let ok = hovered.then(|| red(mark_now) == Some(false));
                    self.note(
                        "hover-off-under-box",
                        ok,
                        format!(
                            "mark {mark_now:02x?}, before the page {:02x?}",
                            self.mark_off
                        ),
                    );
                    self.layer_presses.clear();
                    self.presses = 0;
                    platform::post_click(window, click.0, click.1);
                }
                4 => {
                    let ok = self.presses == 0
                        && self.layer_presses.len() == 1
                        && self.layer_presses[0].0 == self.web_layer.expect("a layer")
                        && self.layer_presses[0].1 == Button::Left
                        && (f64::from(self.layer_presses[0].2) - click.0).abs() < 1.0
                        && (f64::from(self.layer_presses[0].3) - click.1).abs() < 1.0;
                    self.note(
                        "press-on-page-is-layer-press",
                        Some(ok),
                        format!("{:?}, {} Press", self.layer_presses, self.presses),
                    );
                    self.layer_presses.clear();
                    self.presses = 0;
                    platform::post_click(window, over.0, over.1);
                }
                _ => {
                    let ok = self.presses == 1 && self.layer_presses.is_empty();
                    self.note(
                        "press-on-box-is-press",
                        Some(ok),
                        format!("{} Press, {:?}", self.presses, self.layer_presses),
                    );
                    // The page took the keyboard with the first press: give it back.
                    platform::focus_toolkit(cx.window());
                    if let Some((dir, _)) = &self.shots {
                        let path = dir.join("layers-appkit-after-press.png");
                        let ok = platform::save_window(cx.window(), &path);
                        println!(
                            "SHOT {} {}",
                            path.display(),
                            if ok { "ok" } else { "FAILED" }
                        );
                    }
                    self.phase = Phase::Remove;
                    self.next(cx);
                    return;
                }
            }
            self.phase = Phase::Input(step + 1);
            self.after(cx, "input", 350);
        }

        fn rebuild(&mut self, cx: &mut Cx<'_, ()>) {
            self.phase = Phase::Rebuild;
            if let Some(id) = self.focus_id.take() {
                cx.unregister_child(id);
            }
            if let Err(e) = cx.rebuild_layers() {
                self.note("rebuild", Some(false), format!("{e:?}"));
                self.finish(cx);
            }
        }
    }

    impl App for Demo {
        type Message = ();

        fn start(&mut self, cx: &mut Cx<'_, ()>) {
            let made = (cx.create_layer(), cx.create_layer());
            let (Ok(web), Ok(plain)) = made else {
                eprintln!("no layers: {made:?}");
                self.note("create", Some(false), format!("{made:?}"));
                self.finish(cx);
                return;
            };
            self.web_layer = Some(web);
            self.plain_layer = Some(plain);
            let caps = cx.layer_target(web).expect("a target");
            self.note(
                "target",
                Some(!caps.visual.is_null() && caps.device.is_null() && !caps.software),
                format!("{caps:?}"),
            );
            // The attach path an application picks: a visual of the system's compositor.
            let can = cx.layer_capabilities();
            self.note(
                "capabilities",
                Some(can.embedding && can.system && !can.pixels),
                format!("{can:?}"),
            );
            let web_t = caps.visual;
            let plain_t = cx.layer_target(plain).expect("a target").visual;
            self.web = Some(platform::web_view(PAGE, web_t));
            self.plain = Some(platform::plain_view(PLAIN_RGB, plain_t));
            if self.hold.is_none() {
                let w = FIRST_SIZE.0;
                self.swatches = vec![
                    platform::swatch(cx.window(), PAGE_RGB, w - 60.0, 20.0),
                    platform::swatch(cx.window(), PLAIN_RGB, w - 36.0, 20.0),
                ];
            }
            self.attach_all(cx);
            let _ = cx.commit_layers();
            if self.hold.is_none() {
                self.after(cx, "load", 200);
                self.after(cx, "watchdog", 40_000);
            } else {
                self.phase = Phase::Hold;
                self.after(cx, "tick", 16);
            }
        }

        fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
            match event {
                Event::Resize { w, h } => {
                    self.size = (w, h);
                    cx.request_redraw_all();
                }
                Event::CloseRequested => cx.exit(),
                Event::LayerPress {
                    layer,
                    x,
                    y,
                    button,
                } => self.layer_presses.push((layer, button, x, y)),
                Event::Press { .. } => self.presses += 1,
                Event::ChildFocus(id) => match self.phase {
                    Phase::FocusIn if id.is_some() && id == self.focus_id => {
                        self.note("focus-in", Some(true), format!("{id:?}"));
                        self.phase = Phase::FocusOut;
                        platform::focus_toolkit(cx.window());
                    }
                    Phase::FocusOut if id.is_none() => {
                        self.note("focus-out", Some(true), String::from("ChildFocus(None)"));
                        self.rebuild(cx);
                    }
                    _ => {}
                },
                Event::LayersRebuilt => {
                    self.attach_all(cx);
                    let _ = cx.commit_layers();
                    if self.phase == Phase::Rebuild {
                        self.phase = Phase::Settle("rebuilt");
                        self.after(cx, "settle", 500);
                    }
                    cx.request_redraw_all();
                }
                _ => {}
            }
        }

        fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, _damage: Rect) {
            let (w, h) = self.size;
            p.fill(Rect::new(0.0, 0.0, w, h), WINDOW);
            p.text(
                Face::Semibold,
                15.0,
                20.0,
                30.0,
                "Composition layers on macOS",
                INK,
                w - 40.0,
            );
            if let Some(l) = self.web_layer {
                let _ = cx.place_layer(p, l, self.web_slot(), PAGE_RGB);
            }
            if let Some(l) = self.plain_layer {
                let _ = cx.place_layer(p, l, self.plain_slot(), PLAIN_RGB);
                p.fill_a(self.scrim(), [0, 0, 0], 0.5);
            }
            let menu = self.menu();
            p.shadow(menu, 8.0, false);
            p.rbox(menu, 8.0, BOX);
            p.text(
                Face::Ui,
                13.0,
                menu.x + 14.0,
                menu.y + 24.0,
                "A box over both layers",
                [0xff, 0xff, 0xff],
                menu.w - 28.0,
            );
            p.text(
                Face::Ui,
                12.0,
                20.0,
                h - 40.0,
                "Below: the window's own pixels. Above the slots: the front layer.",
                INK,
                w - 40.0,
            );
        }

        fn presented(&mut self, cx: &mut Cx<'_, ()>, _report: &Presented) {
            if let Phase::Move(n) = self.phase {
                if n < 30 {
                    self.shift += 2.0;
                    self.phase = Phase::Move(n + 1);
                    cx.request_redraw_all();
                } else {
                    self.phase = Phase::Settle("moved");
                    self.after(cx, "settle", 400);
                }
            }
        }

        fn timer_fired(&mut self, cx: &mut Cx<'_, ()>, name: &str) {
            match name {
                "watchdog" if self.phase != Phase::Done => {
                    self.note(
                        "watchdog",
                        Some(false),
                        format!("stuck in {:?}", self.phase),
                    );
                    self.finish(cx);
                }
                "load" if self.phase == Phase::Load => {
                    if self.web.as_deref().is_some_and(platform::loading) {
                        self.after(cx, "load", 100);
                    } else {
                        self.phase = Phase::Settle("first");
                        self.after(cx, "settle", 600);
                    }
                }
                "settle" => self.next(cx),
                "input" => self.input(cx),
                "resized" if self.phase == Phase::Resize => {
                    self.phase = Phase::Settle("resized");
                    self.next(cx);
                }
                "focus timeout" if matches!(self.phase, Phase::FocusIn | Phase::FocusOut) => {
                    self.note(
                        "focus",
                        Some(false),
                        format!("no ChildFocus in {:?}", self.phase),
                    );
                    self.rebuild(cx);
                }
                "tick" => {
                    let Some((from, long, animate, resize)) = self.hold else {
                        return;
                    };
                    let t = from.elapsed().as_secs_f32();
                    if from.elapsed() >= long {
                        cx.exit();
                        return;
                    }
                    // From 1.5 s on, one picture every quarter of a second, eight at most.
                    if let Some((dir, n)) = self.shots.as_mut()
                        && *n < 8
                        && t >= 1.5 + 0.25 * *n as f32
                    {
                        *n += 1;
                        let name = format!(
                            "layers-appkit-{}{}-{n}.png",
                            if animate { "animate" } else { "still" },
                            if resize { "-resize" } else { "" }
                        );
                        let path = dir.join(name);
                        let ok = platform::save_window(cx.window(), &path);
                        println!(
                            "SHOT {} {}",
                            path.display(),
                            if ok { "ok" } else { "FAILED" }
                        );
                    }
                    if animate {
                        self.shift = 40.0 * (t * 2.0).sin() + 40.0;
                        cx.request_redraw_all();
                    }
                    if resize {
                        let k = f64::from((t * 1.5).sin());
                        let _ = cx.window().request_inner_size(LogicalSize::new(
                            FIRST_SIZE.0 + 120.0 + 100.0 * k,
                            FIRST_SIZE.1 + 40.0 + 60.0 * k,
                        ));
                    }
                    self.after(cx, "tick", 16);
                }
                _ => {}
            }
        }
    }

    pub(super) fn run() -> ExitCode {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let has = |f: &str| args.iter().any(|a| a == f);
        let hold = args
            .iter()
            .position(|a| a == "--hold")
            .and_then(|i| args.get(i + 1))
            .and_then(|s| s.parse::<u64>().ok())
            .map(|s| {
                (
                    Instant::now(),
                    Duration::from_secs(s),
                    has("--animate"),
                    has("--resize"),
                )
            });
        let outcome = Rc::new(Cell::new(None));
        let demo = Demo {
            phase: Phase::Load,
            web_layer: None,
            plain_layer: None,
            web: None,
            plain: None,
            swatches: Vec::new(),
            focus_id: None,
            layer_presses: Vec::new(),
            presses: 0,
            mark_off: None,
            shift: 0.0,
            size: (FIRST_SIZE.0 as f32, FIRST_SIZE.1 as f32),
            checks: Vec::new(),
            hold,
            shots: args
                .iter()
                .position(|a| a == "--shots")
                .and_then(|i| args.get(i + 1))
                .map(|d| (std::path::PathBuf::from(d), 0)),
            outcome: outcome.clone(),
        };
        let config = Config::new("Composition layers (macOS)")
            .size(FIRST_SIZE.0 as f32, FIRST_SIZE.1 as f32)
            .layers(true);
        if let Err(e) = host::run(config, demo) {
            eprintln!("host: {e}");
            return ExitCode::FAILURE;
        }
        match (hold.is_some(), outcome.get()) {
            (true, _) | (false, Some(true)) => ExitCode::SUCCESS,
            _ => ExitCode::FAILURE,
        }
    }
}

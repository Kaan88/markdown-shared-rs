//! A WebView2 (through wry) as a registered native child in a toolkit layout slot. The slot
//! moves and resizes, keyboard focus goes into the page and is handed back by a press in the
//! parent, the child is captured three ways and hidden under a scrim, then shown again. The
//! program checks what it can, prints what it found and closes itself. With
//! `MDSHARED_BACKGROUND=1` the window is kept in the background, and the three checks that need
//! it active (the child focus events, `cx.focused()`) are skipped.
//!
//! `--shot PATH` saves the toolkit frame under the scrim (with the capture drawn in the slot)
//! at PATH, and beside it, named after PATH's stem: the screen's own pixels of the window at
//! each phase (`-live-1`, `-live-2`, `-scrim-screen`, `-live-3`), and each capture as it came
//! back (`-capture-parent`, `-capture-child`, `-preview`, and the `-print-*` diagnostics).

#[cfg(windows)]
#[path = "webview_child/platform.rs"]
mod platform;

#[cfg(not(windows))]
fn main() {
    eprintln!("A WebView2 child window needs Windows.");
}

#[cfg(windows)]
fn main() {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::{Rc, Weak};
    use std::time::{Duration, Instant};

    use mdshared_text::image::{self, Image, Limits};
    use mdshared_ui::child_window::{
        CaptureSource, CoverUntilReady, DeviceBounds, Id, SetBounds, Visibility,
    };
    use mdshared_ui::gfx::{Face, Painter, Rect, rgb};
    use mdshared_ui::host::{self, App, Config, Cx, Event, Presented};
    use mdshared_ui::layout::{Flex, Insets, Item};
    use mdshared_ui::overlay;
    use mdshared_ui::theme::LIGHT;
    use wry::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
    use wry::{PageLoadEvent, WebView, WebViewBuilder, WebViewExtWindows};

    const BLUE: [u8; 3] = [0x2d, 0x6c, 0xdf];
    const GREEN: [u8; 3] = [0x1f, 0x9d, 0x55];

    const PARAGRAPH: &str = "A mail body is long and the reader scrolls it. This paragraph \
        repeats so the page is taller than its slot: the scroll bar and the clipped bottom edge \
        show in the captures whether the web content or only the container was printed. ";

    fn html() -> String {
        format!(
            "<!doctype html><html><head><meta charset=utf-8><style>\
             body{{font:15px Segoe UI,sans-serif;margin:0;background:#fffdf5;color:#222}}\
             #head{{background:#2d6cdf;color:#fff;margin:0;padding:18px 20px;font-size:24px}}\
             main{{padding:12px 20px}} input{{font:inherit;padding:4px 6px;width:60%}}\
             </style></head><body><h1 id=head>Phase 1: a WebView2 child</h1><main>\
             <p><label>Reply: <input id=field placeholder='type here'></label> \
             <a id=link href='#end'>Jump to the end</a></p><p>{}</p>\
             <p id=end>The end of the message.</p></main></body></html>",
            PARAGRAPH.repeat(40)
        )
    }

    const LISTEN: &str = "window.addEventListener('focus',()=>window.ipc.postMessage('window focus'));\
        window.addEventListener('blur',()=>window.ipc.postMessage('window blur'));\
        document.addEventListener('focusin',e=>window.ipc.postMessage('focusin '+(e.target.id||e.target.tagName)));\
        document.addEventListener('keydown',e=>window.ipc.postMessage('keydown '+e.key));";

    enum Msg {
        Loaded,
        Page(String),
        Preview(Result<Vec<u8>, String>),
    }

    /// The host's bounds and visibility, passed on to wry so the WebView2 controller follows
    /// the container.
    struct WryBounds {
        webview: Weak<WebView>,
        bounds: RefCell<Vec<DeviceBounds>>,
        shown: RefCell<Vec<bool>>,
    }

    impl SetBounds for WryBounds {
        fn set_device_bounds(&self, b: DeviceBounds) -> bool {
            self.bounds.borrow_mut().push(b);
            self.webview.upgrade().is_some_and(|w| {
                w.set_bounds(wry::Rect {
                    position: PhysicalPosition::new(b.x, b.y).into(),
                    size: PhysicalSize::new(b.width as u32, b.height as u32).into(),
                })
                .is_ok()
            })
        }

        fn set_visible(&self, shown: bool) {
            self.shown.borrow_mut().push(shown);
            if let Some(w) = self.webview.upgrade() {
                let _ = w.set_visible(shown);
            }
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Phase {
        Loading,
        Live1,
        Live2,
        Capture,
        WaitPreview,
        Scrim,
        LiveAgain,
        CoverReleased,
    }

    struct Demo {
        webview: Option<Rc<WebView>>,
        adapter: Option<Rc<WryBounds>>,
        id: Option<Id>,
        phase: Phase,
        loaded: bool,
        capture: Option<Image>,
        preview: Option<Result<Vec<u8>, String>>,
        preview_waits: u32,
        child_focus: Vec<Option<Id>>,
        window_focus: Vec<bool>,
        presses: u32,
        page: Vec<String>,
        failures: Rc<RefCell<Vec<String>>>,
        shot: Option<PathBuf>,
        cover_check: bool,
        cover_started: Option<Instant>,
        old_cover_pixels: Option<[[u8; 4]; 2]>,
    }

    fn slot(size: (f32, f32), moved: bool) -> (Rect, Rect) {
        let body = Rect::new(0.0, 96.0, size.0, (size.1 - 120.0).max(0.0));
        let flex = Flex::row().padding(Insets::xy(24.0, 0.0)).gap(16.0);
        if moved {
            let b = flex.layout(body, &[Item::fixed(240.0), Item::flex(1.0)]);
            let web = Rect::new(b[1].x, b[1].y + 48.0, b[1].w, (b[1].h - 48.0).max(0.0));
            (web, b[0])
        } else {
            let b = flex.layout(body, &[Item::flex(1.0), Item::fixed(200.0)]);
            (b[0], b[1])
        }
    }

    fn physical(r: Rect, scale: f32) -> DeviceBounds {
        let edge = |v: f32| (v * scale).round() as i32;
        let (x, y) = (edge(r.x), edge(r.y));
        DeviceBounds {
            x,
            y,
            width: edge(r.right()) - x,
            height: edge(r.bottom()) - y,
        }
    }

    fn crop(img: &Image, b: DeviceBounds) -> Option<Image> {
        if b.x < 0
            || b.y < 0
            || b.width <= 0
            || b.height <= 0
            || (b.x + b.width) as u32 > img.width
            || (b.y + b.height) as u32 > img.height
        {
            return None;
        }
        let mut out = Vec::with_capacity(b.width as usize * b.height as usize * 4);
        for y in b.y..b.y + b.height {
            let row = (y as usize * img.width as usize + b.x as usize) * 4;
            out.extend_from_slice(&img.rgba[row..row + b.width as usize * 4]);
        }
        Image::new(b.width as u32, b.height as u32, out)
    }

    /// A plain description of a picture: its size, how much is black, how many colours and
    /// how much is near the heading's blue or green.
    fn describe(img: &Image) -> String {
        let px = img.rgba.as_chunks::<4>().0;
        let n = px.len().max(1) as f32;
        let black = px.iter().filter(|p| p[..3] == [0, 0, 0]).count() as f32 / n;
        let near = |c: [u8; 3]| {
            px.iter()
                .filter(|p| (0..3).all(|i| p[i].abs_diff(c[i]) <= 12))
                .count() as f32
                / n
        };
        let mut colours: Vec<u32> = px
            .iter()
            .step_by(7)
            .map(|p| u32::from_le_bytes([p[0], p[1], p[2], 0]))
            .collect();
        colours.sort_unstable();
        colours.dedup();
        format!(
            "{}x{}, {:.1}% black, {} colours sampled, {:.1}% heading blue, {:.1}% heading green",
            img.width,
            img.height,
            black * 100.0,
            colours.len(),
            near(BLUE) * 100.0,
            near(GREEN) * 100.0
        )
    }

    /// The mean absolute difference of two pictures of one size, per channel, 0 to 255.
    fn difference(a: &Image, b: &Image) -> Option<f32> {
        if (a.width, a.height) != (b.width, b.height) {
            return None;
        }
        let sum: u64 = a
            .rgba
            .iter()
            .zip(&b.rgba)
            .enumerate()
            .filter(|(i, _)| i % 4 != 3)
            .map(|(_, (x, y))| u64::from(x.abs_diff(*y)))
            .sum();
        Some(sum as f32 / (a.rgba.len() as f32 * 0.75))
    }

    impl Demo {
        fn cover_pixels(&self, cx: &Cx<'_, Msg>) -> Option<[[u8; 4]; 2]> {
            let old = physical(slot(cx.size(), false).0, cx.scale());
            let new = physical(slot(cx.size(), true).0, cx.scale());
            let (parent, _) = self.parent_and_child(cx);
            let screen = platform::screen_grab(parent)?;
            Some([
                screen.pixel((old.x + 10) as u32, (old.y + 10) as u32)?,
                screen.pixel((new.x + new.width - 30) as u32, (new.y + 10) as u32)?,
            ])
        }

        fn check(&self, ok: bool, what: &str) {
            println!("{} {what}", if ok { "ok:  " } else { "FAIL:" });
            if !ok {
                self.failures.borrow_mut().push(what.to_owned());
            }
        }

        /// A check that needs the window active. In the background (`MDSHARED_BACKGROUND=1`)
        /// the window is never activated, so the host reports no keyboard of its own and no
        /// child focus: the check is skipped and said so.
        fn check_active(&self, cx: &Cx<'_, Msg>, ok: bool, what: &str) {
            if cx.background() {
                println!("skip: {what} (in the background the window is never active)");
            } else {
                self.check(ok, what);
            }
        }

        fn sibling(&self, tag: &str) -> Option<PathBuf> {
            let path = self.shot.as_deref()?;
            let stem = path.file_stem()?.to_string_lossy();
            Some(path.with_file_name(format!("{stem}-{tag}.png")))
        }

        fn save(&self, tag: &str, img: &Image) {
            if let Some(path) = self.sibling(tag) {
                std::fs::write(&path, image::encode_png(img)).expect("write a shot");
                println!("shot: {}", path.display());
            }
        }

        fn webview(&self) -> &WebView {
            self.webview.as_deref().expect("webview built")
        }

        fn parent_and_child(&self, cx: &Cx<'_, Msg>) -> (platform::Hwnd, platform::Hwnd) {
            (
                platform::parent(cx.window()),
                platform::hwnd(self.webview().hwnd()),
            )
        }

        /// Checks the container and the controller against the slot's device bounds.
        fn check_bounds(&self, cx: &Cx<'_, Msg>, moved: bool) {
            let (parent, child) = self.parent_and_child(cx);
            let b = physical(slot(cx.size(), moved).0, cx.scale());
            let got = platform::rect_in_parent(child, parent);
            self.check(
                got == (b.x, b.y, b.x + b.width, b.y + b.height),
                &format!("container at the slot {b:?}: {got:?}"),
            );
            let size = platform::controller_size(self.webview());
            self.check(
                size == Some((b.width, b.height)),
                &format!("controller sized to the slot: {size:?}"),
            );
            self.check(platform::visible(child), "container visible");
        }

        fn grab(&self, cx: &Cx<'_, Msg>, tag: &str) -> Option<Image> {
            let (parent, _) = self.parent_and_child(cx);
            let fs = platform::focus_state(parent, platform::hwnd(self.webview().hwnd()));
            if !fs.foreground_is_parent {
                println!(
                    "note: the window is not in the foreground; the screen grab may show what covers it"
                );
            }
            let img = platform::screen_grab(parent);
            match &img {
                Some(img) => {
                    println!("screen {tag}: {}", describe(img));
                    self.save(tag, img);
                }
                None => println!("screen {tag}: the grab failed"),
            }
            img
        }

        fn focus_report(&self, cx: &Cx<'_, Msg>, when: &str) -> platform::FocusState {
            let (parent, child) = self.parent_and_child(cx);
            let fs = platform::focus_state(parent, child);
            println!(
                "focus {when}: GetFocus {} (parent {}, in the child {}), the foreground thread's focus {} (in the child {}), the window in the foreground {}; ChildFocus events {:?}, Focus events {:?}, cx.focused() {}",
                fs.local,
                fs.local_is_parent,
                fs.local_in_child,
                fs.foreground_focus,
                fs.foreground_focus_in_child,
                fs.foreground_is_parent,
                self.child_focus,
                self.window_focus,
                cx.focused()
            );
            fs
        }

        fn eval(&self, js: &str) {
            if let Err(e) = self.webview().evaluate_script(js) {
                println!("note: evaluate_script failed: {e}");
            }
        }

        fn next(&mut self, cx: &mut Cx<'_, Msg>, phase: Phase, ms: u64) {
            self.phase = phase;
            cx.request_redraw_all();
            cx.timer_at("step", cx.now() + Duration::from_millis(ms));
        }

        fn finish(&self, cx: &mut Cx<'_, Msg>) {
            if let Some(id) = self.id {
                self.check(cx.unregister_child(id), "unregistered");
            }
            cx.exit();
        }
    }

    impl App for Demo {
        type Message = Msg;

        fn start(&mut self, cx: &mut Cx<'_, Msg>) {
            let loaded = cx.proxy();
            let page = cx.proxy();
            let webview = WebViewBuilder::new()
                .with_html(html())
                .with_visible(false)
                .with_focused(false)
                .with_bounds(wry::Rect {
                    position: LogicalPosition::new(-4000.0, -4000.0).into(),
                    size: LogicalSize::new(100.0, 100.0).into(),
                })
                .with_initialization_script(LISTEN)
                .with_ipc_handler(move |req| {
                    page.send(Msg::Page(req.body().clone()));
                })
                .with_on_page_load_handler(move |event, _| {
                    if matches!(event, PageLoadEvent::Finished) {
                        loaded.send(Msg::Loaded);
                    }
                })
                .build_as_child(cx.window())
                .expect("build the WebView2 child");
            let webview = Rc::new(webview);
            let adapter = Rc::new(WryBounds {
                webview: Rc::downgrade(&webview),
                bounds: RefCell::default(),
                shown: RefCell::default(),
            });
            let id = cx
                .register_child_with_bounds(platform::raw(webview.hwnd()), adapter.clone())
                .expect("register wry's container");
            if self.cover_check {
                cx.set_child_cover(
                    id,
                    Some(CoverUntilReady::default().with_timeout(Duration::from_millis(250))),
                )
                .expect("cover the reader on a move");
            }
            self.webview = Some(webview);
            self.adapter = Some(adapter);
            self.id = Some(id);
            cx.timer_at("watchdog", cx.now() + Duration::from_secs(40));
            cx.request_redraw_all();
        }

        fn event(&mut self, cx: &mut Cx<'_, Msg>, event: Event) {
            match event {
                Event::CloseRequested => cx.exit(),
                Event::ChildFocus(id) => self.child_focus.push(id),
                Event::Focus(f) => self.window_focus.push(f),
                Event::Press { .. } => self.presses += 1,
                _ => {}
            }
        }

        fn message(&mut self, cx: &mut Cx<'_, Msg>, message: Msg) {
            match message {
                Msg::Loaded => {
                    println!("page loaded");
                    if !self.loaded {
                        self.loaded = true;
                        cx.timer_at("step", cx.now() + Duration::from_millis(900));
                    }
                }
                Msg::Page(text) => {
                    println!("page: {text}");
                    self.page.push(text);
                }
                Msg::Preview(result) => {
                    match &result {
                        Ok(bytes) => println!("preview: {} PNG bytes", bytes.len()),
                        Err(e) => println!("preview: failed, {e}"),
                    }
                    self.preview = Some(result);
                }
            }
        }

        fn presented(&mut self, cx: &mut Cx<'_, Msg>, _: &Presented) {
            if !self.cover_check || self.phase != Phase::Live1 {
                return;
            }
            let id = self.id.expect("registered");
            if cx.child_cover_target(id).is_some() {
                if self.cover_started.is_none() {
                    self.cover_started = Some(cx.now());
                    self.check(
                        platform::composition_ready(),
                        "the compositor shows the moved reader under the cover",
                    );
                    self.check(
                        self.cover_pixels(cx) == self.old_cover_pixels,
                        "the cover shows old pixels both outside and above the moved WebView2",
                    );
                }
            } else if let Some(start) = self.cover_started.take() {
                self.check(
                    cx.now().duration_since(start) < Duration::from_secs(2),
                    "the cover deadline wakes an idle host without readiness",
                );
                self.phase = Phase::CoverReleased;
                cx.timer_at("cover-readback", cx.now() + Duration::from_millis(150));
            } else {
                self.check(false, "the host installed a cover for the WebView2 move");
                self.finish(cx);
            }
        }

        fn timer_fired(&mut self, cx: &mut Cx<'_, Msg>, name: &str) {
            if name == "cover-readback" {
                self.check_bounds(cx, true);
                self.check(
                    platform::composition_ready(),
                    "the compositor shows the released cover area",
                );
                let pixels = self.cover_pixels(cx);
                self.check(
                    pixels.is_some_and(|[old, new]| old[..3] != BLUE && new[..3] == BLUE),
                    &format!("the exposed parent and the moved reader are both visible after release: {pixels:?}"),
                );
                self.finish(cx);
                return;
            }
            if name == "watchdog" {
                self.check(
                    false,
                    &format!("finished before the watchdog (at {:?})", self.phase),
                );
                cx.exit();
                return;
            }
            let id = self.id.expect("registered");
            let (parent, child) = self.parent_and_child(cx);
            match self.phase {
                Phase::CoverReleased => unreachable!("handled by the cover readback timer"),
                Phase::Loading => {
                    println!("\n-- live 1: the first slot");
                    self.check_bounds(cx, false);
                    if self.cover_check {
                        self.old_cover_pixels = self.cover_pixels(cx);
                        self.check(
                            self.old_cover_pixels.is_some_and(|[old, new]| old[..3] == BLUE && new[..3] != BLUE),
                            "the old slot shows the WebView2 heading beside the parent's own pixels",
                        );
                        self.phase = Phase::Live1;
                        cx.request_redraw_all();
                        return;
                    }
                    let adapter = self.adapter.as_ref().expect("adapter");
                    println!(
                        "adapter: bounds {:?}, shown {:?}",
                        adapter.bounds.borrow(),
                        adapter.shown.borrow()
                    );
                    for d in platform::descendants(child) {
                        println!(
                            "window under the container: {:?} {} {}, client {:?}",
                            d.hwnd,
                            d.class,
                            if d.other_process {
                                "(another process)"
                            } else {
                                "(this process)"
                            },
                            d.client
                        );
                    }
                    self.grab(cx, "live-1");
                    self.focus_report(cx, "before focusing the page");
                    let moved = self.webview().focus();
                    println!("wry focus (MoveFocus programmatic): {moved:?}");
                    self.next(cx, Phase::Live1, 900);
                }
                Phase::Live1 => {
                    println!("\n-- live 2: moved and resized");
                    self.check_bounds(cx, true);
                    let b = physical(slot(cx.size(), true).0, cx.scale());
                    let adapter = self.adapter.as_ref().expect("adapter");
                    self.check(
                        adapter.bounds.borrow().last() == Some(&b),
                        "the adapter got the moved slot",
                    );
                    self.grab(cx, "live-2");
                    let fs = self.focus_report(cx, "after wry focus");
                    self.check(
                        fs.local_in_child || fs.foreground_focus_in_child,
                        "the keyboard is inside the container after wry's focus",
                    );
                    self.check_active(
                        cx,
                        self.child_focus.last() == Some(&Some(id)),
                        "Event::ChildFocus(Some(id)) after the page took the keyboard",
                    );
                    self.check_active(
                        cx,
                        cx.focused(),
                        "cx.focused() stays true with the keyboard in the child",
                    );
                    self.eval(
                        "const h=document.getElementById('head');h.style.background='#1f9d55';\
                         h.textContent='Phase 2: moved and resized';\
                         document.getElementById('field').focus();\
                         window.ipc.postMessage('state active='+document.activeElement.id+' hasFocus='+document.hasFocus());",
                    );
                    self.next(cx, Phase::Live2, 900);
                }
                Phase::Live2 => {
                    println!(
                        "\n-- focus hand-back: a press posted to the parent outside the child"
                    );
                    self.check(
                        self.page.iter().any(|m| m == "focusin field"),
                        "the page's input took focus (focusin field)",
                    );
                    self.check(
                        self.page
                            .iter()
                            .any(|m| m.starts_with("state active=field hasFocus=true")),
                        "the page reports document.hasFocus() with the input active",
                    );
                    let s = cx.scale();
                    platform::post_click(parent, (40.0 * s) as i32, (40.0 * s) as i32);
                    self.next(cx, Phase::Capture, 700);
                }
                Phase::Capture => {
                    let fs = self.focus_report(cx, "after the posted press");
                    self.check(self.presses > 0, "the host saw the posted press");
                    self.check(fs.local_is_parent, "GetFocus is the parent after the press");
                    self.check_active(
                        cx,
                        self.child_focus.last() == Some(&None),
                        "Event::ChildFocus(None) after the press",
                    );
                    self.check(
                        self.page.iter().any(|m| m == "window blur"),
                        "the page saw a window blur",
                    );
                    println!("\n-- captures, the heading is now green");
                    let screen = self.grab(cx, "before-capture");
                    let b = physical(slot(cx.size(), true).0, cx.scale());
                    let screen_slot = screen.as_ref().and_then(|s| crop(s, b));
                    if let Some(s) = &screen_slot {
                        self.save("before-capture-slot", s);
                    }
                    for source in [CaptureSource::Parent, CaptureSource::Child] {
                        let tag = match source {
                            CaptureSource::Parent => "capture-parent",
                            _ => "capture-child",
                        };
                        match cx.capture_child(id, source) {
                            Ok(img) => {
                                let diff = screen_slot.as_ref().and_then(|s| difference(s, &img));
                                println!(
                                    "{tag}: {}; differs from the screen by {diff:?}",
                                    describe(&img)
                                );
                                self.save(tag, &img);
                                if source == CaptureSource::Parent {
                                    self.capture = Some(img);
                                }
                            }
                            Err(e) => println!("{tag}: {e:?}"),
                        }
                    }
                    // Diagnostics: what PrintWindow gives for each window and flag.
                    let mut targets = vec![("container", child)];
                    for d in platform::descendants(child) {
                        targets.push((if d.other_process { "browser" } else { "inner" }, d.hwnd));
                    }
                    for (i, (what, hwnd)) in targets.iter().enumerate() {
                        for (flags, fname) in [
                            (0, "0"),
                            (platform::PW_CLIENTONLY, "client"),
                            (
                                platform::PW_CLIENTONLY | platform::PW_RENDERFULLCONTENT,
                                "client-full",
                            ),
                        ] {
                            let tag = format!("print-{i}-{what}-{fname}");
                            match platform::print_window(*hwnd, flags) {
                                Some(img) => {
                                    println!("{tag}: {}", describe(&img));
                                    self.save(&tag, &img);
                                }
                                None => println!("{tag}: PrintWindow failed"),
                            }
                        }
                    }
                    let proxy = cx.proxy();
                    match platform::capture_preview(&self.webview().webview(), move |r| {
                        proxy.send(Msg::Preview(r));
                    }) {
                        Ok(()) => println!("preview: asked"),
                        Err(e) => println!("preview: refused, {e}"),
                    }
                    self.next(cx, Phase::WaitPreview, 200);
                }
                Phase::WaitPreview => {
                    if self.preview.is_none() && self.preview_waits < 25 {
                        self.preview_waits += 1;
                        cx.timer_at("step", cx.now() + Duration::from_millis(200));
                        return;
                    }
                    println!("preview waited {} ms", 200 * (self.preview_waits + 1));
                    match self.preview.take() {
                        Some(Ok(bytes)) => match image::decode(&bytes, Limits::DEFAULT) {
                            Ok(img) => {
                                println!("preview: {}", describe(&img));
                                self.save("preview", &img);
                            }
                            Err(e) => println!("preview: undecodable, {e:?}"),
                        },
                        Some(Err(e)) => println!("preview: failed, {e}"),
                        None => println!("preview: no answer in time"),
                    }
                    println!("\n-- scrim: the child hidden, its capture drawn in the slot");
                    self.next(cx, Phase::Scrim, 900);
                }
                Phase::Scrim => {
                    self.check(
                        !platform::visible(child),
                        "container hidden under the scrim",
                    );
                    let adapter = self.adapter.as_ref().expect("adapter");
                    self.check(
                        adapter.shown.borrow().last() == Some(&false),
                        "the adapter heard the hide",
                    );
                    self.grab(cx, "scrim-screen");
                    println!("\n-- live again");
                    self.next(cx, Phase::LiveAgain, 1200);
                }
                Phase::LiveAgain => {
                    self.check_bounds(cx, true);
                    let adapter = self.adapter.as_ref().expect("adapter");
                    self.check(
                        adapter.shown.borrow().last() == Some(&true),
                        "the adapter heard the show",
                    );
                    self.grab(cx, "live-3");
                    self.finish(cx);
                }
            }
        }

        fn draw(&mut self, cx: &mut Cx<'_, Msg>, p: &mut Painter, _: Rect) {
            let (w, h) = cx.size();
            p.fill(Rect::new(0.0, 0.0, w, h), rgb(0xf0f4f9));
            p.text(
                Face::Semibold,
                24.0,
                24.0,
                34.0,
                "WebView2 in the layout",
                LIGHT.text,
                w - 48.0,
            );
            p.text(
                Face::Ui,
                14.0,
                24.0,
                63.0,
                "The web page moves and resizes with its slot, then sits under a scrim as a picture.",
                LIGHT.muted,
                w - 48.0,
            );
            let moved = !matches!(self.phase, Phase::Loading);
            let (web, side) = slot(cx.size(), moved);
            p.frame(web, 0.0, rgb(0xe0e8f1), rgb(0xa3b2c5));
            p.frame(side, 0.0, rgb(0xe8eef5), rgb(0xa3b2c5));
            p.text(
                Face::Ui,
                13.0,
                side.x + 12.0,
                side.y + 24.0,
                "A toolkit panel",
                LIGHT.muted,
                side.w - 24.0,
            );
            let vis = if self.phase == Phase::Scrim {
                Visibility::Hidden
            } else {
                Visibility::Shown
            };
            if let Some(id) = self.id {
                cx.place_child(id, web, vis).expect("submit the web slot");
            }
            if self.phase == Phase::Scrim {
                if let Some(img) = &self.capture {
                    p.image(&img.rgba, img.width, img.height, web, 0.0, 1.0);
                }
                overlay::draw_backdrop(p, &LIGHT, w, h);
                let card = Rect::new((w - 380.0) / 2.0, h - 120.0, 380.0, 84.0);
                overlay::draw_dialog_card(p, &LIGHT, card);
                p.text(
                    Face::Semibold,
                    16.0,
                    card.x + 16.0,
                    card.y + 25.0,
                    "The web page is now a still image",
                    LIGHT.text,
                    card.w - 32.0,
                );
                p.text(
                    Face::Ui,
                    13.0,
                    card.x + 16.0,
                    card.y + 53.0,
                    "Captured from the parent, then hidden.",
                    LIGHT.muted,
                    card.w - 32.0,
                );
                if let Some(path) = self.shot.as_deref() {
                    p.bmp.write_png(path).expect("write the scrim frame");
                    println!(
                        "shot: {} (the toolkit frame under the scrim)",
                        path.display()
                    );
                }
            }
        }
    }

    let mut args = std::env::args_os().skip(1);
    let mode = args.next();
    let cover_check = mode.as_deref() == Some(std::ffi::OsStr::new("--cover-check"));
    let shot = if mode.as_deref() == Some(std::ffi::OsStr::new("--shot")) {
        Some(PathBuf::from(args.next().expect("path after --shot")))
    } else {
        None
    };
    let failures = Rc::new(RefCell::new(Vec::new()));
    host::run(
        Config::new("mdshared-ui: a WebView2 child")
            .size(900.0, 580.0)
            .native_children(true)
            .background_from_env(),
        Demo {
            webview: None,
            adapter: None,
            id: None,
            phase: Phase::Loading,
            loaded: false,
            capture: None,
            preview: None,
            preview_waits: 0,
            child_focus: Vec::new(),
            window_focus: Vec::new(),
            presses: 0,
            page: Vec::new(),
            failures: failures.clone(),
            shot,
            cover_check,
            cover_started: None,
            old_cover_pixels: None,
        },
    )
    .expect("run the host");
    let failures = failures.borrow();
    if failures.is_empty() {
        println!("\nAll checks passed.");
    } else {
        println!("\n{} checks failed:", failures.len());
        for f in failures.iter() {
            println!("  {f}");
        }
        std::process::exit(1);
    }
}

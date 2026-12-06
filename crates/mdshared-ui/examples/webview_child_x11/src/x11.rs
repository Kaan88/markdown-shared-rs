//! Browser layout and input checks for the X11 example, driven by the host timer and page IPC.

use std::cell::Cell;
use std::ptr::NonNull;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use gtk::prelude::*;
use mdshared_ui::child_window::{
    DeviceBounds, Error, Id, SetBounds, Visibility, X11ChildContainer,
};
use mdshared_ui::gfx::{Painter, Rect, rgb};
use mdshared_ui::host::{App, Cx, Event, Presented};
use winit::raw_window_handle::{
    HasWindowHandle, RawWindowHandle, WaylandWindowHandle, XcbWindowHandle, XlibWindowHandle,
};
use wry::{WebView, WebViewBuilder, WebViewExtUnix};
use x11rb::connection::Connection;
use x11rb::image::Image;
use x11rb::protocol::xproto::{
    BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, ConnectionExt, CreateWindowAux, InputFocus,
    KEY_PRESS_EVENT, KEY_RELEASE_EVENT, MOTION_NOTIFY_EVENT, MapState, Window, WindowClass,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME};

use super::{CHROME, DEADLINE, PAGE};

const HTML: &str = r#"<!doctype html>
<meta name="viewport" content="width=device-width,initial-scale=1">
<style>
html, body { margin: 0; background: #178d85; }
input { margin: 8px; width: 85px; }
#measure { width: 70px; }
@media (max-width: 200px) { #measure { width: 30px; } }
</style>
<input aria-label="Keyboard probe" spellcheck="false"><div id="measure"></div>
<script>
const field = document.querySelector("input");
function measure() {
  ipc.postMessage([innerWidth, innerHeight, devicePixelRatio, measureBox.offsetWidth].join(","));
}
const measureBox = document.getElementById("measure");
addEventListener("load", measure);
addEventListener("resize", measure);
field.addEventListener("input", () => ipc.postMessage("typed:" + field.value));
addEventListener("keydown", event => ipc.postMessage("key:" + event.key));
addEventListener("keyup", event => ipc.postMessage("up:" + event.key));
</script>"#;

const INITIAL: [Rect; 2] = [
    Rect {
        x: 24.5,
        y: 70.5,
        w: 269.5,
        h: 191.5,
    },
    Rect {
        x: 315.0,
        y: 80.0,
        w: 175.5,
        h: 169.5,
    },
];
const MOVED: [Rect; 2] = [
    Rect {
        x: 37.5,
        y: 84.5,
        w: 155.5,
        h: 147.5,
    },
    Rect {
        x: 219.5,
        y: 62.5,
        w: 267.5,
        h: 197.5,
    },
];

// wry sizes its own foreign GTK window in integer GTK pixels. An odd physical size
// needs the next whole GTK pixel so the private window covers the exact outer clip.
struct Viewport(Weak<WebView>);

impl SetBounds for Viewport {
    fn set_device_bounds(&self, b: DeviceBounds) -> bool {
        assert_eq!((b.x, b.y), (0, 0));
        self.0.upgrade().is_some_and(|web| {
            let scale = web.webview().scale_factor().max(1);
            let logical = |px| (px + scale - 1) / scale;
            web.set_bounds(wry::Rect {
                position: wry::dpi::LogicalPosition::new(0, 0).into(),
                size: wry::dpi::LogicalSize::new(logical(b.width), logical(b.height)).into(),
            })
            .is_ok()
        })
    }
}

struct Child {
    web: Rc<WebView>,
    container: Rc<X11ChildContainer>,
    window: Window,
    id: Id,
    viewport: Option<[i32; 4]>,
}

#[derive(Debug, PartialEq, Eq)]
enum Stage {
    Initial,
    Reflow,
    ChildKey,
    AwaitChildField,
    ParentMove,
    ParentClick,
    ParentKey,
    Hidden,
    Parked,
    Restored,
    OutOfRange,
    Recovered,
    SwitchChild,
    AwaitChildSwitch,
    ReleaseFocused,
    KeyAfterRelease,
    KeyAfterContainerDrop,
}

pub(super) struct Probe {
    finished: Rc<Cell<bool>>,
    server: Option<Rc<Observer>>,
    children: Vec<Child>,
    stage: Stage,
    painted: bool,
    owner: Option<Id>,
    pointer_over_parent: bool,
    parent_pressed: bool,
    parent_typed: bool,
    parent_typed_after_release: bool,
    parent_typed_after_drop: bool,
    first_field_focused: bool,
    child_typed: bool,
    switch_clicked: Rc<Cell<Option<Instant>>>,
}

impl Probe {
    pub(super) fn new(finished: Rc<Cell<bool>>) -> Self {
        Self {
            finished,
            server: None,
            children: Vec::new(),
            stage: Stage::Initial,
            painted: false,
            owner: None,
            pointer_over_parent: false,
            parent_pressed: false,
            parent_typed: false,
            parent_typed_after_release: false,
            parent_typed_after_drop: false,
            first_field_focused: false,
            child_typed: false,
            switch_clicked: Rc::default(),
        }
    }

    fn slots(&self) -> [Rect; 2] {
        match self.stage {
            Stage::Initial => INITIAL,
            Stage::OutOfRange => [
                Rect {
                    w: 70_000.0,
                    ..MOVED[0]
                },
                MOVED[1],
            ],
            _ => MOVED,
        }
    }

    fn visibility(&self) -> [Visibility; 2] {
        match self.stage {
            Stage::Hidden => [Visibility::Hidden, Visibility::Shown],
            Stage::Parked => [Visibility::Hidden, Visibility::Parked],
            _ => [Visibility::Shown; 2],
        }
    }

    fn advance(&mut self, cx: &mut Cx<'_, (usize, String)>) {
        let server = self.server.as_ref().unwrap();
        let scale = cx.scale();
        let parent = ((20.0 * scale) as i32, (37.0 * scale) as i32);
        match self.stage {
            Stage::KeyAfterRelease => {
                if self.parent_typed_after_release && self.owner.is_none() {
                    let Child {
                        web,
                        container,
                        id,
                        window,
                        ..
                    } = self.children.pop().unwrap();
                    server.focus(server.inner(window).unwrap());
                    drop(web);
                    gtk::gdk::Display::default().unwrap().sync();
                    // Exercise the owned container's Drop independently of unregistration.
                    drop(container);
                    assert_eq!(server.focused(), server.parent);
                    assert!(
                        !cx.unregister_child(id),
                        "destroying the container retires its registration"
                    );
                    server.key(b'd');
                    self.stage = Stage::KeyAfterContainerDrop;
                }
                return;
            }
            Stage::KeyAfterContainerDrop => {
                if self.parent_typed_after_drop {
                    println!("X11 child probe passed at host scale {scale}");
                    self.finished.set(true);
                    cx.exit();
                }
                return;
            }
            _ => {}
        }
        let [first, second] = self.children.as_slice() else {
            panic!("expected two children")
        };
        let slots = self.slots();
        let visibility = self.visibility();
        let [a, b] = slots.map(|slot| edges(slot, scale));
        let ready = |child: &Child, bounds, narrow| server.ready(child, bounds, narrow);
        let clear = |bounds: DeviceBounds| {
            server.pixel(
                bounds.x + bounds.width - 1,
                bounds.y + bounds.height - 1,
                CHROME,
            )
        };
        let next = match self.stage {
            Stage::Initial if self.painted && ready(first, a, false) && ready(second, b, true) => {
                Stage::Reflow
            }
            Stage::Reflow if ready(first, a, true) && ready(second, b, false) => {
                if server.focused() != server.parent {
                    return;
                }
                server.move_pointer(a.x + (28.0 * scale) as i32, a.y + (15.0 * scale) as i32);
                server.click();
                Stage::ChildKey
            }
            Stage::ChildKey if self.owner == Some(first.id) => {
                // Focus the WebKit widget and the DOM input after the native focus test.
                // That keeps this keyboard assertion independent of the theme's hit box.
                first.web.focus().unwrap();
                first.web.evaluate_script(
                    "field.focus(); ipc.postMessage(document.activeElement === field ? 'field-focused' : 'field-unfocused');",
                ).unwrap();
                Stage::AwaitChildField
            }
            Stage::AwaitChildField if self.owner == Some(first.id) && self.first_field_focused => {
                server.key(b'a');
                Stage::ParentMove
            }
            Stage::ParentMove if self.child_typed && !self.pointer_over_parent => {
                server.move_pointer(parent.0, parent.1);
                return;
            }
            Stage::ParentMove if self.child_typed && self.pointer_over_parent => {
                assert_eq!(self.owner, Some(first.id));
                server.click();
                Stage::ParentClick
            }
            Stage::ParentClick
                if self.parent_pressed
                    && self.owner.is_none()
                    && server.focused() == server.parent =>
            {
                server.move_pointer(a.x + (28.0 * scale) as i32, a.y + (15.0 * scale) as i32);
                assert_eq!(server.pointer_child(), first.window);
                assert_eq!(server.focused(), server.parent);
                // Leave the pointer over the live child while Escape goes to the
                // popup's grab. The following 'b' must go to the parent again.
                let observer = server.clone();
                let child = first.window;
                gtk::glib::idle_add_local_once(move || {
                    assert_eq!(observer.state(child), MapState::VIEWABLE);
                    assert!(gtk::grab_get_current().is_some_and(|w| w.is::<gtk::Menu>()));
                    observer.key(0xff1b_u32); // XK_Escape
                });
                let anchor = Rect::new(MOVED[0].x + 50.0, MOVED[0].y + 30.0, 0.0, 0.0);
                let item = mdshared_ui::menu::Item::new(7, "Reply").into();
                assert_eq!(cx.show_native_context_menu(anchor, &[item]).unwrap(), None);
                assert_eq!(server.focused(), server.parent);
                server.key(b'b');
                Stage::ParentKey
            }
            Stage::ParentKey if self.parent_typed => {
                server.focus(server.inner(first.window).unwrap());
                Stage::Hidden
            }
            Stage::Hidden
                if server.state(first.window) == MapState::UNMAPPED
                    && clear(a)
                    && self.owner.is_none()
                    && server.focused() == server.parent =>
            {
                server.focus(server.inner(second.window).unwrap());
                Stage::Parked
            }
            Stage::Parked
                if self.owner.is_none()
                    && server.focused() == server.parent
                    && server.state(second.window) == MapState::VIEWABLE
                    && server.bounds(second.window)
                        == (DeviceBounds {
                            x: -b.width,
                            y: -b.height,
                            ..b
                        })
                    && clear(b) =>
            {
                Stage::Restored
            }
            Stage::Restored if ready(first, a, true) && ready(second, b, false) => {
                Stage::OutOfRange
            }
            Stage::OutOfRange if server.state(first.window) == MapState::UNMAPPED => {
                Stage::Recovered
            }
            Stage::Recovered if ready(first, a, true) => {
                server.focus(server.inner(first.window).unwrap());
                Stage::SwitchChild
            }
            Stage::SwitchChild if self.owner == Some(first.id) => {
                server.move_pointer(b.x + (28.0 * scale) as i32, b.y + (15.0 * scale) as i32);
                let server = server.clone();
                let clicked = self.switch_clicked.clone();
                // Let the pointer move settle. After this one GTK callback, no probe
                // timer or extra input wakes the host before the test's watchdog.
                gtk::glib::timeout_add_local_once(Duration::from_millis(120), move || {
                    clicked.set(Some(Instant::now()));
                    server.click();
                });
                Stage::AwaitChildSwitch
            }
            Stage::ReleaseFocused if self.owner == Some(second.id) => {
                let Child {
                    web, container, id, ..
                } = self.children.pop().unwrap();
                drop(web);
                gtk::gdk::Display::default().unwrap().sync();
                assert!(cx.unregister_child(id));
                assert_eq!(
                    server.focused(),
                    server.parent,
                    "releasing a focused child must return X focus to the host"
                );
                drop(container);
                server.move_pointer(parent.0, parent.1);
                server.key(b'c');
                Stage::KeyAfterRelease
            }
            _ => return,
        };
        println!("X11 child probe: {:?} -> {next:?}", self.stage);
        self.stage = next;
        if self.slots() != slots || self.visibility() != visibility {
            cx.request_redraw_all();
        }
    }
}

impl App for Probe {
    type Message = (usize, String);

    fn start(&mut self, cx: &mut Cx<'_, Self::Message>) {
        let caps = cx.child_window_capabilities();
        assert!(caps.embedding && caps.parking);
        assert!(!caps.synchronous_capture && !caps.reveal && !caps.move_cover);
        let parent = xid(cx.window().window_handle().unwrap().as_raw());
        if let Ok(scale) = std::env::var("WINIT_X11_SCALE_FACTOR") {
            assert_eq!(cx.scale(), scale.parse::<f32>().unwrap());
        }
        let server = Rc::new(Observer::new(parent));
        server.check_registration(cx);
        for index in 0..2 {
            let container = Rc::new(cx.create_x11_child_container().unwrap());
            let raw = container.window_handle().unwrap().as_raw();
            let proxy = cx.proxy();
            let web = Rc::new(
                WebViewBuilder::new()
                    .with_html(HTML)
                    .with_focused(false)
                    .with_ipc_handler(move |request| {
                        proxy.send((index, request.into_body()));
                    })
                    .build_as_child(&*container)
                    .unwrap(),
            );
            let owner = Rc::downgrade(&container);
            web.webview()
                .connect_button_press_event(move |view, event| {
                    if let Some((container, target)) = owner
                        .upgrade()
                        .zip(view.toplevel().and_then(|top| top.window()))
                    {
                        container.focus_gtk_window(&target, event.time());
                    }
                    gtk::glib::Propagation::Proceed
                });
            web.webview().connect_key_press_event(move |_, event| {
                println!(
                    "X11 child probe: GTK view {index} received {:?}",
                    event.keyval()
                );
                gtk::glib::Propagation::Proceed
            });
            let id = cx
                .register_x11_child(raw, Some(Rc::new(Viewport(Rc::downgrade(&web)))))
                .unwrap();
            assert_eq!(
                cx.register_x11_child(raw, None),
                Err(Error::AlreadyRegistered)
            );
            self.children.push(Child {
                web,
                container,
                window: xid(raw),
                id,
                viewport: None,
            });
        }
        self.server = Some(server);
        cx.timer_at("timeout", cx.now() + DEADLINE);
        cx.timer_at("probe", cx.now());
    }

    fn event(&mut self, cx: &mut Cx<'_, Self::Message>, event: Event) {
        match event {
            Event::ChildFocus(owner) => {
                self.owner = owner;
                if self.stage == Stage::SwitchChild && owner == Some(self.children[0].id) {
                    cx.timer_at("probe", cx.now());
                }
                if self.stage == Stage::AwaitChildSwitch && owner == Some(self.children[1].id) {
                    let clicked = self
                        .switch_clicked
                        .get()
                        .expect("second child focused before its click");
                    assert!(
                        clicked.elapsed() < Duration::from_secs(1),
                        "child switch did not promptly wake the host"
                    );
                    println!("X11 child probe: AwaitChildSwitch -> ReleaseFocused");
                    self.stage = Stage::ReleaseFocused;
                    cx.timer_at("probe", cx.now());
                }
            }
            Event::PointerMove { y, .. }
                if self.stage == Stage::ParentMove && (30.0..45.0).contains(&y) =>
            {
                self.pointer_over_parent = true;
            }
            Event::Press { y, .. } if (30.0..45.0).contains(&y) => self.parent_pressed = true,
            Event::Key(key) if key.text.as_deref() == Some("a") => {
                panic!("browser key reached host")
            }
            Event::Key(key) if key.text.as_deref() == Some("b") => {
                assert!(!self.parent_typed, "host received its key twice");
                self.parent_typed = true;
            }
            Event::Key(key) if key.text.as_deref() == Some("c") => {
                self.parent_typed_after_release = true
            }
            Event::Key(key) if key.text.as_deref() == Some("d") => {
                self.parent_typed_after_drop = true
            }
            _ => {}
        }
    }

    fn draw(&mut self, cx: &mut Cx<'_, Self::Message>, p: &mut Painter, damage: Rect) {
        p.fill(damage, rgb(CHROME));
        for ((child, slot), visibility) in self
            .children
            .iter()
            .zip(self.slots())
            .zip(self.visibility())
        {
            cx.place_child(child.id, slot, visibility).unwrap();
        }
    }

    fn message(&mut self, _: &mut Cx<'_, Self::Message>, (index, msg): Self::Message) {
        assert!(
            !matches!(msg.as_str(), "key:b" | "up:b" | "key:c" | "key:d"),
            "host key reached page {index}: {msg}"
        );
        if msg == "field-focused" && index == 0 {
            self.first_field_focused = true;
        } else if msg == "typed:a" && index == 0 {
            self.child_typed = true;
        } else if msg == "key:a" {
            println!("X11 child probe: page {index} received its key");
        } else if let Ok(values) = msg
            .split(',')
            .map(str::parse)
            .collect::<Result<Vec<_>, _>>()
            && let Ok(viewport) = values.try_into()
        {
            self.children[index].viewport = Some(viewport);
        }
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, Self::Message>, name: &str) {
        if name == "timeout" {
            let server = self.server.as_ref().unwrap();
            eprintln!(
                "timed out at {:?}, owner {:?}, native focus {:#x}, pointer={} pressed={} parent key={} field focused={} child key={}",
                self.stage,
                self.owner,
                server.focused(),
                self.pointer_over_parent,
                self.parent_pressed,
                self.parent_typed,
                self.first_field_focused,
                self.child_typed
            );
            for child in &self.children {
                eprintln!(
                    "window {:#x}: {:?}, {:?}, private geometry {:?}, page {:?}",
                    child.window,
                    server.bounds(child.window),
                    server.state(child.window),
                    server.inner(child.window).map(|inner| server.bounds(inner)),
                    child.viewport
                );
            }
            cx.exit();
        } else {
            self.advance(cx);
            if !matches!(self.stage, Stage::SwitchChild | Stage::AwaitChildSwitch) {
                cx.timer_at("probe", cx.now() + Duration::from_millis(35));
            }
        }
    }

    fn presented(&mut self, _: &mut Cx<'_, Self::Message>, result: &Presented) {
        assert_eq!(result.reveal_ok, None);
        self.painted |= result.ok && result.on_screen;
    }
}

struct Observer {
    c: RustConnection,
    root: Window,
    parent: Window,
}

impl Observer {
    fn new(parent: Window) -> Self {
        let (c, screen) = x11rb::connect(None).unwrap();
        let root = c.setup().roots[screen].root;
        Self { c, root, parent }
    }

    fn check_registration(&self, cx: &mut Cx<'_, (usize, String)>) {
        assert_eq!(
            cx.register_x11_child(WaylandWindowHandle::new(NonNull::dangling()).into(), None),
            Err(Error::Unsupported)
        );
        let create = |parent| {
            let window = self.c.generate_id().unwrap();
            self.c
                .create_window(
                    COPY_DEPTH_FROM_PARENT,
                    window,
                    parent,
                    0,
                    0,
                    1,
                    1,
                    0,
                    WindowClass::INPUT_OUTPUT,
                    0,
                    &CreateWindowAux::new(),
                )
                .unwrap()
                .check()
                .unwrap();
            window
        };
        let outside = create(self.root);
        let window = create(self.parent);
        let nested = create(window);
        let raw = |window: Window| XcbWindowHandle::new(window.try_into().unwrap()).into();
        for invalid in [raw(outside), raw(nested), XlibWindowHandle::new(0).into()] {
            assert_eq!(
                cx.register_x11_child(invalid, None),
                Err(Error::InvalidWindow)
            );
        }
        let stale = cx.register_x11_child(raw(window), None).unwrap();
        for parent in [outside, self.parent] {
            self.c
                .reparent_window(window, parent, 0, 0)
                .unwrap()
                .check()
                .unwrap();
        }
        assert!(!cx.unregister_child(stale));
        let stale = cx.register_x11_child(raw(window), None).unwrap();
        self.c.destroy_window(window).unwrap().check().unwrap();
        assert!(!cx.unregister_child(stale));
        self.c.destroy_window(outside).unwrap().check().unwrap();
    }

    fn bounds(&self, window: Window) -> DeviceBounds {
        let g = self.c.get_geometry(window).unwrap().reply().unwrap();
        DeviceBounds {
            x: g.x.into(),
            y: g.y.into(),
            width: g.width.into(),
            height: g.height.into(),
        }
    }

    fn state(&self, window: Window) -> MapState {
        self.c
            .get_window_attributes(window)
            .unwrap()
            .reply()
            .unwrap()
            .map_state
    }

    fn inner(&self, window: Window) -> Option<Window> {
        self.c
            .query_tree(window)
            .unwrap()
            .reply()
            .unwrap()
            .children
            .first()
            .copied()
    }

    fn ready(&self, child: &Child, bounds: DeviceBounds, narrow: bool) -> bool {
        let (Some([width, height, scale, measure]), Some(inner)) =
            (child.viewport, self.inner(child.window))
        else {
            return false;
        };
        let adjusted = |value| (value + scale - 1) / scale * scale;
        self.bounds(child.window) == bounds
            && self.state(child.window) == MapState::VIEWABLE
            && self.bounds(inner)
                == (DeviceBounds {
                    x: 0,
                    y: 0,
                    width: adjusted(bounds.width),
                    height: adjusted(bounds.height),
                })
            && (width * scale, height * scale) == (adjusted(bounds.width), adjusted(bounds.height))
            && measure == if narrow { 30 } else { 70 }
            && self.pixel(
                bounds.x + bounds.width - 1,
                bounds.y + bounds.height - 1,
                PAGE,
            )
            && self.pixel(
                bounds.x + bounds.width,
                bounds.y + bounds.height - 1,
                CHROME,
            )
            && self.pixel(
                bounds.x + bounds.width - 1,
                bounds.y + bounds.height,
                CHROME,
            )
    }

    fn root_point(&self, x: i32, y: i32) -> (i16, i16) {
        let p = self
            .c
            .translate_coordinates(
                self.parent,
                self.root,
                x.try_into().unwrap(),
                y.try_into().unwrap(),
            )
            .unwrap()
            .reply()
            .unwrap();
        (p.dst_x, p.dst_y)
    }

    fn pixel(&self, x: i32, y: i32, colour: u32) -> bool {
        let (x, y) = self.root_point(x, y);
        Image::get(&self.c, self.root, x, y, 1, 1)
            .is_ok_and(|(image, _)| image.get_pixel(0, 0) & 0xff_ffff == colour)
    }

    fn input(&self, event: u8, detail: u8, x: i16, y: i16) {
        self.c
            .xtest_fake_input(event, detail, CURRENT_TIME, self.root, x, y, 0)
            .unwrap()
            .check()
            .unwrap();
    }

    fn move_pointer(&self, x: i32, y: i32) {
        let (x, y) = self.root_point(x, y);
        self.input(MOTION_NOTIFY_EVENT, 0, x, y);
    }

    fn click(&self) {
        self.input(BUTTON_PRESS_EVENT, 1, 0, 0);
        self.input(BUTTON_RELEASE_EVENT, 1, 0, 0);
    }

    fn key(&self, keysym: impl Into<u32>) {
        let keysym = keysym.into();
        let setup = self.c.setup();
        let mapping = self
            .c
            .get_keyboard_mapping(setup.min_keycode, setup.max_keycode - setup.min_keycode + 1)
            .unwrap()
            .reply()
            .unwrap();
        let code = mapping
            .keysyms
            .chunks_exact(usize::from(mapping.keysyms_per_keycode))
            .position(|symbols| symbols[0] == keysym)
            .unwrap();
        let code = setup.min_keycode + u8::try_from(code).unwrap();
        self.input(KEY_PRESS_EVENT, code, 0, 0);
        self.input(KEY_RELEASE_EVENT, code, 0, 0);
    }

    fn focus(&self, window: Window) {
        self.c
            .set_input_focus(InputFocus::PARENT, window, CURRENT_TIME)
            .unwrap()
            .check()
            .unwrap();
    }

    fn focused(&self) -> Window {
        self.c.get_input_focus().unwrap().reply().unwrap().focus
    }

    fn pointer_child(&self) -> Window {
        self.c
            .query_pointer(self.parent)
            .unwrap()
            .reply()
            .unwrap()
            .child
    }
}

fn xid(raw: RawWindowHandle) -> Window {
    match raw {
        RawWindowHandle::Xlib(handle) => handle.window.try_into().unwrap(),
        RawWindowHandle::Xcb(handle) => handle.window.get(),
        _ => panic!("expected an X11 window"),
    }
}

fn edges(slot: Rect, scale: f32) -> DeviceBounds {
    let snap = |edge: f32| (edge * scale).round() as i32;
    let (x, y) = (snap(slot.x), snap(slot.y));
    DeviceBounds {
        x,
        y,
        width: snap(slot.right()) - x,
        height: snap(slot.bottom()) - y,
    }
}

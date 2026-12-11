//! A WebView2 in composition mode as a layer's content: the controller has no window to show
//! the page in, it draws into the visual the host hands out (`Cx::layer_target`), and the
//! application forwards the pointer to it. What its callbacks hear is left in an inbox, and the
//! loop is woken to read it.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use mdshared_ui::gfx::Rgb;
use mdshared_ui::host::{LayerTarget, Proxy};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS, COREWEBVIEW2_COLOR, COREWEBVIEW2_KEY_EVENT_KIND,
    COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
    COREWEBVIEW2_MOUSE_EVENT_KIND, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, CreateCoreWebView2EnvironmentWithOptions,
    ICoreWebView2, ICoreWebView2CompositionController, ICoreWebView2Controller,
    ICoreWebView2Controller2, ICoreWebView2Controller3, ICoreWebView2ControllerOptions,
    ICoreWebView2ControllerOptions3, ICoreWebView2Environment, ICoreWebView2Environment3,
    ICoreWebView2Environment10,
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, CreateCoreWebView2CompositionControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, FocusChangedEventHandler,
    WebMessageReceivedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, PostMessageW, WM_KEYDOWN};
use windows::core::{HSTRING, IUnknown, Interface, PCWSTR, PWSTR, w};

/// What a callback heard.
pub enum Note {
    Environment(ICoreWebView2Environment),
    Controller(ICoreWebView2CompositionController),
    Error(String),
    /// A string the page posted (`chrome.webview.postMessage`).
    Message(String),
    /// A key the page did not use came to `AcceleratorKeyPressed`: its virtual-key code. The
    /// example takes F6 and Escape (marks them handled) and leaves every other key to the page.
    Accelerator(u32),
    /// The controller's GotFocus (`true`) or LostFocus.
    Focus(bool),
}

/// Where the callbacks leave their notes, and how they wake the loop.
#[derive(Clone)]
pub struct Inbox {
    notes: Rc<RefCell<Vec<Note>>>,
    wake: Proxy<()>,
}

impl Inbox {
    pub fn new(wake: Proxy<()>) -> Inbox {
        Inbox {
            notes: Rc::new(RefCell::new(Vec::new())),
            wake,
        }
    }

    fn push(&self, note: Note) {
        self.notes.borrow_mut().push(note);
        self.wake.send(());
    }

    /// Everything heard since the last call.
    pub fn take(&self) -> Vec<Note> {
        std::mem::take(&mut *self.notes.borrow_mut())
    }
}

fn colour(c: Rgb) -> COREWEBVIEW2_COLOR {
    COREWEBVIEW2_COLOR {
        A: 255,
        R: c[0],
        G: c[1],
        B: c[2],
    }
}

/// Starts a WebView2 environment with its user data under the workspace's `target`. The answer
/// comes as [`Note::Environment`] or [`Note::Error`].
pub fn create_environment(inbox: &Inbox) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/layers-wv2");
    let _ = std::fs::create_dir_all(&dir);
    let dir = HSTRING::from(dir.to_string_lossy().as_ref());
    let to = inbox.clone();
    let handler =
        CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |err, env| {
            match (err, env) {
                (Ok(()), Some(env)) => to.push(Note::Environment(env)),
                (e, _) => to.push(Note::Error(format!("environment: {e:?}"))),
            }
            Ok(())
        }));
    // SAFETY: the strings and the handler live for the call; the loader copies what it keeps.
    let made =
        unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &dir, None, &handler) };
    if let Err(e) = made {
        inbox.push(Note::Error(format!("environment call: {e}")));
    }
}

/// Starts a composition controller in the window `parent`, its default background `ground`
/// from before it exists where the runtime allows, so that nothing lighter or darker is shown
/// before the page paints. The answer comes as [`Note::Controller`] or [`Note::Error`].
pub fn create_controller(env: &ICoreWebView2Environment, parent: HWND, ground: Rgb, inbox: &Inbox) {
    let to = inbox.clone();
    let handler = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(
        move |err, comp| {
            match (err, comp) {
                (Ok(()), Some(comp)) => to.push(Note::Controller(comp)),
                (e, _) => to.push(Note::Error(format!("composition controller: {e:?}"))),
            }
            Ok(())
        },
    ));
    // SAFETY: COM calls on live objects; the handler is kept by WebView2 until it runs.
    let made = unsafe {
        let options: Option<ICoreWebView2ControllerOptions> = env
            .cast::<ICoreWebView2Environment10>()
            .ok()
            .and_then(|e| e.CreateCoreWebView2ControllerOptions().ok())
            .filter(|o| {
                o.cast::<ICoreWebView2ControllerOptions3>()
                    .is_ok_and(|o3| o3.SetDefaultBackgroundColor(colour(ground)).is_ok())
            });
        match (&options, env.cast::<ICoreWebView2Environment10>()) {
            (Some(o), Ok(e10)) => {
                e10.CreateCoreWebView2CompositionControllerWithOptions(parent, o, &handler)
            }
            _ => env
                .cast::<ICoreWebView2Environment3>()
                .and_then(|e3| e3.CreateCoreWebView2CompositionController(parent, &handler)),
        }
    };
    if let Err(e) = made {
        inbox.push(Note::Error(format!("controller call: {e}")));
    }
}

/// A live composition controller and its page.
pub struct Web {
    ctl: ICoreWebView2Controller,
    comp: ICoreWebView2CompositionController,
    web: ICoreWebView2,
    parent: HWND,
}

impl Web {
    /// Hooks the controller's events, sets its scale and gives it the page `html`. It has no
    /// visual yet: [`attach`](Self::attach) gives it one.
    pub fn new(
        comp: ICoreWebView2CompositionController,
        parent: HWND,
        scale: f32,
        html: &str,
        inbox: &Inbox,
    ) -> windows::core::Result<Web> {
        // SAFETY: COM calls on live objects on the thread that made them; the handlers are
        // kept by WebView2.
        unsafe {
            let ctl: ICoreWebView2Controller = comp.cast()?;
            if let Ok(c3) = ctl.cast::<ICoreWebView2Controller3>() {
                let _ = c3.SetShouldDetectMonitorScaleChanges(false);
                let _ = c3.SetBoundsMode(COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS);
                let _ = c3.SetRasterizationScale(f64::from(scale));
            }
            let web = ctl.CoreWebView2()?;
            let mut token = 0i64;
            let to = inbox.clone();
            web.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut text = PWSTR::null();
                        if args.TryGetWebMessageAsString(&mut text).is_ok() {
                            to.push(Note::Message(take_pwstr(text)));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            // Keys the page does not use reach the application here, as with a windowed
            // WebView2: nothing of the host's stands between the page and this event.
            let to = inbox.clone();
            ctl.add_AcceleratorKeyPressed(
                &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else {
                        return Ok(());
                    };
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                    let mut key = 0u32;
                    args.KeyEventKind(&mut kind)?;
                    args.VirtualKey(&mut key)?;
                    let down = kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        || kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN;
                    if down && (key == VK_F6 || key == VK_ESCAPE) {
                        args.SetHandled(true)?;
                        to.push(Note::Accelerator(key));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let to = inbox.clone();
            ctl.add_GotFocus(
                &FocusChangedEventHandler::create(Box::new(move |_, _| {
                    to.push(Note::Focus(true));
                    Ok(())
                })),
                &mut token,
            )?;
            let to = inbox.clone();
            ctl.add_LostFocus(
                &FocusChangedEventHandler::create(Box::new(move |_, _| {
                    to.push(Note::Focus(false));
                    Ok(())
                })),
                &mut token,
            )?;
            web.NavigateToString(&HSTRING::from(html))?;
            Ok(Web {
                ctl,
                comp,
                web,
                parent,
            })
        }
    }

    /// Makes the layer's target the page's root visual and shows the page. The caller says
    /// `Cx::commit_layers` afterwards.
    pub fn attach(&self, target: &LayerTarget) -> windows::core::Result<()> {
        // SAFETY: the pointer is the host's live visual (`Cx::layer_target`), borrowed for the
        // call; WebView2 counts it for as long as it keeps it. COM calls on live objects.
        unsafe {
            let visual = IUnknown::from_raw_borrowed(&target.visual)
                .ok_or_else(windows::core::Error::empty)?;
            self.comp.SetRootVisualTarget(visual)?;
            self.ctl.SetIsVisible(true)
        }
    }

    /// Takes the page off its visual: before the layer is removed or when the host's layers
    /// were rebuilt.
    pub fn detach(&self) {
        // SAFETY: a COM call on a live controller.
        let _ = unsafe { self.comp.SetRootVisualTarget(None) };
    }

    /// The page's rectangle in device px of the window's client area. The layer shows the
    /// page at its slot whatever is said here; the controller needs the rectangle for the
    /// page's size and for where its own popups open.
    pub fn set_bounds(&self, r: (i32, i32, i32, i32)) {
        // SAFETY: a COM call on a live controller.
        let _ = unsafe {
            self.ctl.SetBounds(RECT {
                left: r.0,
                top: r.1,
                right: r.2,
                bottom: r.3,
            })
        };
    }

    /// The background shown where the page has painted nothing.
    pub fn set_ground(&self, ground: Rgb) {
        // SAFETY: COM calls on a live controller.
        unsafe {
            if let Ok(c2) = self.ctl.cast::<ICoreWebView2Controller2>() {
                let _ = c2.SetDefaultBackgroundColor(colour(ground));
            }
        }
    }

    /// Runs `script` in the page; its result is not read.
    pub fn run(&self, script: &str) {
        // SAFETY: a COM call on a live view; the string lives for the call.
        let _ = unsafe { self.web.ExecuteScript(&HSTRING::from(script), None) };
    }

    /// One mouse event at `(x, y)` device px from the page's own top-left corner.
    pub fn mouse(&self, kind: COREWEBVIEW2_MOUSE_EVENT_KIND, data: u32, x: i32, y: i32) {
        // SAFETY: a COM call on a live controller.
        let _ = unsafe {
            self.comp.SendMouseInput(
                kind,
                COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
                data,
                POINT { x, y },
            )
        };
    }

    /// Gives the page the keyboard.
    pub fn focus(&self) -> bool {
        // SAFETY: a COM call on a live controller.
        unsafe {
            self.ctl
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
                .is_ok()
        }
    }

    /// The window the controller keeps for the keyboard: in composition mode a 0 x 0
    /// `Chrome_WidgetWin_0` that is a direct child of the host's window. This is what the
    /// application registers with `Cx::register_focus_child`.
    pub fn focus_window(&self) -> Option<HWND> {
        // SAFETY: a query for a child window by class name; the string is static.
        unsafe { FindWindowExW(Some(self.parent), None, w!("Chrome_WidgetWin_0"), None).ok() }
    }

    /// Whether the keyboard (of this thread) is in the controller's focus window.
    pub fn has_keyboard(&self) -> bool {
        // SAFETY: a query of the thread's own input state.
        let focus = unsafe { GetFocus() };
        self.focus_window().is_some_and(|w| w == focus)
    }

    /// Takes the keyboard (of this thread) back to the host's window: what the example does
    /// when F6 arrives from the page. It does not bring the window forward.
    pub fn leave(&self) -> bool {
        // SAFETY: SetFocus on the host's own window on its own thread.
        unsafe {
            let _ = SetFocus(Some(self.parent));
            GetFocus() == self.parent
        }
    }

    /// Posts a key-down for the virtual key `key` to the controller's focus window: a message
    /// in this process's own queue, not input to the system, so nothing is taken from the
    /// person at the machine. False when there is no such window.
    pub fn post_key(&self, key: u32) -> bool {
        let Some(to) = self.focus_window() else {
            return false;
        };
        // SAFETY: a posted message to a window of this thread; a repeat count of one.
        unsafe { PostMessageW(Some(to), WM_KEYDOWN, WPARAM(key as usize), LPARAM(1)).is_ok() }
    }

    /// Closes the controller.
    pub fn close(self) {
        self.detach();
        // SAFETY: a COM call on a live controller.
        let _ = unsafe { self.ctl.Close() };
    }
}

pub const VK_ESCAPE: u32 = 0x1b;
pub const VK_F6: u32 = 0x75;

/// Keeps the display on while the process runs (the measuring modes need the compositor at the
/// monitor's full rate: a display that went to sleep composes every second refresh or slower).
/// Resets the display's idle timer; changes nothing else.
pub fn keep_display_on() {
    const ES_CONTINUOUS: u32 = 0x8000_0000;
    const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
    const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadExecutionState(flags: u32) -> u32;
    }
    // SAFETY: a call with plain flags; it only changes the power manager's idle timers.
    unsafe {
        SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
    }
}

/// The system's performance counter in 100 ns units: the clock of the capture's time stamps.
pub fn qpc_100ns() -> i64 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryPerformanceCounter(count: *mut i64) -> i32;
        fn QueryPerformanceFrequency(freq: *mut i64) -> i32;
    }
    let (mut c, mut f) = (0i64, 0i64);
    // SAFETY: two reads of the system's counter into live locals.
    unsafe {
        QueryPerformanceCounter(&mut c);
        QueryPerformanceFrequency(&mut f);
    }
    if f <= 0 {
        return 0;
    }
    (i128::from(c) * 10_000_000 / i128::from(f)) as i64
}

/// When a border drag ([`drag_border`]) stopped moving and when it let go, on [`qpc_100ns`]'s
/// clock; `on_window` says whether the press landed on the window it was meant for.
#[derive(Clone, Copy, Debug, Default)]
pub struct Drag {
    pub on_window: bool,
    pub still_from: i64,
    pub released_at: i64,
}

/// A real drag of a window's border by the mouse, for the system's own sizing loop: the
/// pointer is put on the screen point `at` (on the window's right edge band), the left button
/// pressed, the pointer moved `steps` times by `step` px to the right `interval` apart, held
/// still for `still`, and the button let go. The window is put above every other one first.
/// Meant for a thread of its own: the window's
/// thread is inside the sizing loop meanwhile. It moves the person's real pointer.
pub fn drag_border(
    window: HWND,
    at: (i32, i32),
    steps: usize,
    step: i32,
    interval: std::time::Duration,
    still: std::time::Duration,
) -> Drag {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
        SendInput,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GA_ROOT, GetAncestor, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetCursorPos,
        SetWindowPos, WindowFromPoint,
    };
    let button = |flags| {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        // SAFETY: one live input record of the size given.
        unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
    };
    let mut drag = Drag::default();
    // SAFETY: plain calls on screen points and a window handle.
    unsafe {
        // Above every other window, so that the press lands on it (no activation needed).
        let _ = SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let _ = SetCursorPos(at.0, at.1);
        std::thread::sleep(std::time::Duration::from_millis(80));
        let _ = SetCursorPos(at.0, at.1);
        std::thread::sleep(std::time::Duration::from_millis(80));
        let under = WindowFromPoint(POINT { x: at.0, y: at.1 });
        drag.on_window = GetAncestor(under, GA_ROOT) == window;
    }
    button(MOUSEEVENTF_LEFTDOWN);
    std::thread::sleep(std::time::Duration::from_millis(120));
    for i in 1..=steps as i32 {
        // SAFETY: a plain call on a screen point.
        let _ = unsafe { SetCursorPos(at.0 + i * step, at.1) };
        std::thread::sleep(interval);
    }
    drag.still_from = qpc_100ns();
    std::thread::sleep(still);
    drag.released_at = qpc_100ns();
    button(MOUSEEVENTF_LEFTUP);
    drag
}

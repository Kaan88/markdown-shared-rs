//! One window of the host: everything that is its own (the system's window, the surface, the
//! bitmap, the animator, the timers, the focus, the pointer, the accessibility tree and its
//! adapter), and how it is made ([`open`]). What windows share (the application, the proxy, the
//! font and drawing caches) is not here.
//!
//! [`open`] makes the window hidden and answers the step that failed, with nothing left of the
//! attempt: every part made so far is dropped with it. The first window and every later one are
//! made by the same steps, so a window opened later is not another kind of window.

use std::rc::Rc;
use std::time::Duration;

use mdshared_app::backdrop::Backdrop;
use mdshared_app::sister::Rect as ScreenRect;
use mdshared_text::Bitmap;
use winit::dpi::LogicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowButtons};

use super::child_focus::ChildFocus;
use super::children::Children;
use super::cx::Shared;
use super::desk::Away;
use super::file_drop::DropBatch;
use super::frame::{Damage, Deadlines, Release, Visibility};
use super::input::{Clicks, Held};
use super::margin::{HostShadow, Swallowed};
use super::timers::NamedTimers;
use super::windows::{OpenAt, OpenError, WindowKey, centred, device_size, inside};
use super::{Config, Proxy};
use crate::anim::Animator;
use crate::cursor::{Cursor, CursorState};
use crate::frost::Frost;
use crate::gfx::{Gfx, Rect};
use crate::keys::Mods;
use crate::theme::LIGHT;
use crate::{place, platform, window, window_state};

/// The window and what draws into it.
pub(super) struct Win {
    pub(super) window: Rc<Window>,
    pub(super) surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    /// The content, device px: the window the person sees. The surface is larger by the
    /// shadow's margin on Linux's client routes ([`HostShadow`]), the same size everywhere else.
    pub(super) bmp: Bitmap,
    /// The Linux shadow and rounded corners (feature `host-shadow`); nothing elsewhere.
    pub(super) shadow: HostShadow,
    #[cfg(all(feature = "a11y", windows))]
    pub(super) adapter: accesskit_winit::Adapter,
}

impl Win {
    /// The content's size, device px: the surface's (`inner_size`) less the shadow's margin.
    /// Zero on a side when the surface is (minimized).
    pub(super) fn content_size(&self) -> (u32, u32) {
        let s = self.window.inner_size();
        self.shadow.inset().content((s.width, s.height))
    }
}

/// One window with all its own state.
pub(super) struct Pane {
    pub(super) config: Config,
    pub(super) win: Win,
    pub(super) anim: Animator,
    /// The application's named timers for this window ([`Cx::timer_at`](super::Cx::timer_at)).
    pub(super) timers: NamedTimers,
    pub(super) st: Shared,
    pub(super) child_focus: ChildFocus,
    pub(super) cursor: CursorState,
    pub(super) frost: Frost,
    /// The pointer, logical px.
    pub(super) pointer: (f32, f32),
    /// The pointer has been over the window since it last left: until then `pointer` is not
    /// where it is, and no resize cursor is shown for it.
    pub(super) pointer_seen: bool,
    /// The pointer is on the shadow's margin outside the window's resize band, where it does
    /// not count (Linux's client routes only; always false elsewhere).
    pub(super) pointer_out: bool,
    /// Presses ignored on the shadow's margin: their releases are ignored too, even after the
    /// window lost the keyboard (the pointer grab can still deliver them then).
    pub(super) swallowed: Swallowed,
    pub(super) clicks: Clicks,
    /// The buttons the application was told went down and not yet up: told lost
    /// ([`Event::PressLost`](super::Event::PressLost)) after a `Focus(false)`.
    pub(super) held: Held,
    pub(super) double_click: Duration,
    /// The double-click rectangle, device px.
    pub(super) double_click_size: (u32, u32),
    /// Whether the frame's buffers and caches are to be let go of while the window is out of
    /// sight, and whether they have been.
    pub(super) release: Release,
    /// What [`snap`](crate::snap) was last told; `None` before the first time and after a change
    /// of scale.
    pub(super) snap_sent: Option<Option<Rect>>,
    /// The invisible system outer sizing frame is active on Windows (`window::enable_outer_resize`),
    /// so left, right and bottom resize outside the client area and only the top edge keeps an
    /// in-client band.
    pub(super) outer_resize: bool,
    /// The loop asked the window for a redraw and has not had it yet.
    pub(super) requested: bool,
    /// The surface's size, device px, when the host last read it: a different one at a redraw is
    /// a size the window took without a `Resized` ([`super::resize`]).
    pub(super) surface_read: (u32, u32),
    /// Files are held over the window, as far as it was told.
    pub(super) hovered: bool,
    /// The files of the drop that is arriving ([`Config::file_drop_points`]).
    pub(super) drops: DropBatch,
    #[cfg(all(feature = "a11y", windows))]
    pub(super) access: Shared11y,
    /// Made and not shown yet: its first frame is due.
    pub(super) fresh: bool,
    /// The application reached this window from a call that came with another one
    /// ([`Cx::with_window`](super::Cx::with_window)): what it asked for is done after that call.
    pub(super) visited: bool,
    /// How its owners were out of sight when the host last looked.
    pub(super) owner_away: Away,
    /// The host took the window off the screen with its hidden owner, and shows it again with it.
    pub(super) put_away: bool,
}

/// The accessibility tree, shared with the adapter's activation handler, which asks for it
/// inside the window procedure (on Windows, the window's own thread).
#[cfg(all(feature = "a11y", windows))]
pub(super) type Shared11y = std::sync::Arc<std::sync::Mutex<Access>>;

#[cfg(all(feature = "a11y", windows))]
pub(super) struct Access {
    pub(super) tree: crate::a11y::Tree,
    /// The node with the keyboard, as the application last answered.
    pub(super) focus: accesskit::NodeId,
    /// The application was not asked while nobody listened: the tree may be behind.
    pub(super) stale: bool,
}

/// Serves the whole tree at once when an assistive technology first asks, inside the window
/// procedure (the loop's proxy alone would answer with a placeholder first). A tree not kept up to
/// date while nobody listened is served as it is, and the loop is woken to ask for the nodes
/// again.
#[cfg(all(feature = "a11y", windows))]
struct Latest<M: 'static> {
    access: Shared11y,
    key: WindowKey,
    wake: winit::event_loop::EventLoopProxy<super::Wake<M>>,
}

#[cfg(all(feature = "a11y", windows))]
impl<M: Send + 'static> accesskit::ActivationHandler for Latest<M> {
    fn request_initial_tree(&mut self) -> Option<accesskit::TreeUpdate> {
        let access = self.access.lock().ok()?;
        if access.stale || access.tree.is_empty() {
            let _ = self.wake.send_event(super::Wake::Refresh(self.key));
        }
        // Never built yet (asked while the window is still being made): nothing, so that the
        // first update the loop gives, which then holds every node and the tree's info, is the
        // adapter's first tree. A tree served here and the updates after it must agree.
        if access.tree.is_empty() {
            return None;
        }
        Some(access.tree.full(access.focus))
    }
}

/// The font and drawing caches, one [`Gfx`] for each set of fonts in use. Windows that draw with
/// the same fonts share one: a label measured or rasterized for one window is there for the
/// next, and the caches are kept once.
#[derive(Default)]
pub(super) struct Fonts {
    sets: Vec<FontSet>,
}

struct FontSet {
    /// A config that names its fonts.
    config: Config,
    /// Made when it is first used, let go of when no window draws with it.
    gfx: Option<Gfx>,
    /// Used since its caches were last emptied.
    used: bool,
}

impl Fonts {
    /// The set for a window made with `config`: the one of the same font files, else a new one.
    pub(super) fn index(&mut self, config: &Config) -> usize {
        let files = |f: &Option<mdshared_text::FixedFonts>| f.as_ref().map(|f| f.files().to_vec());
        let want = files(&config.fonts);
        if let Some(i) = self
            .sets
            .iter()
            .position(|s| files(&s.config.fonts) == want)
        {
            return i;
        }
        self.sets.push(FontSet {
            config: config.clone(),
            gfx: None,
            used: false,
        });
        self.sets.len() - 1
    }

    /// The caches of the set `i`.
    pub(super) fn get(&mut self, i: usize) -> &mut Gfx {
        let set = &mut self.sets[i];
        set.used = true;
        set.gfx.get_or_insert_with(|| super::gfx_for(&set.config))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.sets.is_empty()
    }

    /// How many sets hold a `Gfx` now.
    #[cfg(test)]
    pub(super) fn made(&self) -> usize {
        self.sets.iter().filter(|s| s.gfx.is_some()).count()
    }

    /// Empties the caches of every set that was used since and that `idle` says nobody needs
    /// now; `open` says whether any window is still made with the set. One without a window is
    /// let go of whole, except the first, which the next window most likely uses.
    pub(super) fn rest(&mut self, idle: impl Fn(usize) -> bool, open: impl Fn(usize) -> bool) {
        for (i, set) in self.sets.iter_mut().enumerate() {
            if !set.used || !idle(i) {
                continue;
            }
            set.used = false;
            if i > 0 && !open(i) {
                set.gfx = None;
            } else if let Some(gfx) = set.gfx.as_mut() {
                gfx.release_caches();
            }
        }
    }
}

/// The steps of [`open`] that can fail, for the tests, which fail each one in turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    Window,
    Background,
    Surface,
}

#[cfg(test)]
thread_local! {
    /// The step the next [`open`] fails at.
    pub(super) static FAIL_AT: std::cell::Cell<Option<Stage>> = const { std::cell::Cell::new(None) };
}

/// Whether a test asked for `stage` to fail (once).
fn injected(stage: Stage) -> bool {
    #[cfg(test)]
    return FAIL_AT.with(|f| {
        let hit = f.get() == Some(stage);
        if hit {
            f.set(None);
        }
        hit
    });
    #[cfg(not(test))]
    {
        let _ = stage;
        false
    }
}

/// What [`open`] needs to know beside the window's config.
pub(super) struct Opening<'a> {
    pub(super) key: WindowKey,
    /// The owner's window, and its content's rectangle on the desktop where the system tells it.
    pub(super) owner: Option<(&'a Window, Option<ScreenRect>)>,
    /// The font set ([`Fonts::index`]).
    pub(super) fonts: usize,
    /// The application draws its damage piece by piece.
    pub(super) collect: bool,
    /// The host of `run_gtk`.
    pub(super) gtk: bool,
}

/// The state a window starts with.
fn shared<M: Send + 'static>(
    config: &Config,
    o: &Opening<'_>,
    proxy: &Proxy<M>,
    #[cfg(all(feature = "a11y", windows))] access: &Shared11y,
) -> Shared {
    // Only layers need the proxy here (their content wakes the loop).
    #[cfg(not(all(feature = "layers", target_os = "linux")))]
    let _ = proxy;
    Shared {
        key: o.key,
        owner: config.owner,
        resizable: config.resizable,
        escape_closes: config.escape(),
        blocked: false,
        fonts: o.fonts,
        #[cfg(all(feature = "a11y", windows))]
        access: access.clone(),
        title: config.title.clone(),
        scale: 1.0,
        size: config.size,
        margin: 0,
        tiled: false,
        focused: false,
        maximized: false,
        vis: Visibility::default(),
        mods: Mods::default(),
        dark: config.dark,
        dark_pinned: config.dark_pinned,
        corners: config.corners,
        high_contrast: false,
        damage: Damage::with_pieces(o.collect),
        animated: Damage::with_pieces(o.collect),
        deadlines: Deadlines::default(),
        cursor: Cursor::Default,
        snap: None,
        ime: Default::default(),
        backdrop: Backdrop::Off,
        veil: None,
        pal: LIGHT,
        touched: false,
        show: false,
        shown: false,
        no_resize: Vec::new(),
        children: Children::new(config.native_children),
        presents: Default::default(),
        on_screen: false,
        background: config.background,
        forget_click: false,
        #[cfg(all(feature = "layers", any(windows, target_os = "macos")))]
        layers: super::layers::for_config(config.layers, config.layers_software),
        // The content's wake may be called on any thread: the proxy is kept behind a lock. Made
        // only for a window with layers.
        #[cfg(all(feature = "layers", target_os = "linux"))]
        layers: super::layers::for_config_pixels(config.layers, || {
            let wake = std::sync::Mutex::new(proxy.0.clone());
            std::sync::Arc::new(move || {
                if let Ok(wake) = wake.lock() {
                    let _ = wake.send_event(super::Wake::Layers);
                }
            })
        }),
        #[cfg(all(
            feature = "layers",
            not(any(windows, target_os = "macos", target_os = "linux"))
        ))]
        layers: None,
        #[cfg(feature = "layers")]
        layers_reset: false,
        #[cfg(all(feature = "layers", target_os = "macos"))]
        layer_input: None,
        #[cfg(target_os = "macos")]
        menu_closed: false,
    }
}

/// The attributes of a window made with `config`, before the platform's own.
fn attributes(config: &Config) -> winit::window::WindowAttributes {
    let c = config;
    let mut attrs = Window::default_attributes()
        .with_title(c.title.clone())
        .with_decorations(false)
        .with_visible(false)
        // In the background the first show is SW_SHOWNOACTIVATE on Windows.
        .with_active(!c.background && c.activate)
        .with_inner_size(LogicalSize::new(f64::from(c.size.0), f64::from(c.size.1)))
        .with_min_inner_size(LogicalSize::new(
            f64::from(c.min_size.0),
            f64::from(c.min_size.1),
        ));
    // Left as winit makes them unless asked for, so a window without these options is made
    // exactly as before they existed.
    let mut buttons = WindowButtons::all();
    if !c.resizable {
        attrs = attrs.with_resizable(false);
        buttons.remove(WindowButtons::MAXIMIZE);
    }
    if c.owner.is_some() {
        // It has no taskbar button to come back from: its outermost owner is minimized instead.
        buttons.remove(WindowButtons::MINIMIZE);
    }
    if buttons != WindowButtons::all() {
        attrs = attrs.with_enabled_buttons(buttons);
    }
    attrs
}

/// The window's own icon ([`Config::window_icon`]) on Windows (title bar, Alt+Tab, taskbar) and
/// X11.
fn with_icon(
    attrs: winit::window::WindowAttributes,
    icon: Option<winit::window::Icon>,
) -> winit::window::WindowAttributes {
    let Some(icon) = icon else {
        return attrs;
    };
    #[cfg(windows)]
    let attrs = {
        use winit::platform::windows::WindowAttributesExtWindows;
        attrs.with_taskbar_icon(Some(icon.clone()))
    };
    attrs.with_window_icon(Some(icon))
}

/// Puts the window, still hidden, where `config` says it opens.
fn put(window: &Window, config: &Config, owner: Option<(&Window, Option<ScreenRect>)>) {
    let at = match (&config.open_at, owner) {
        (Some(at), _) => at.clone(),
        (None, Some(_)) => OpenAt::Owner,
        (None, None) => return,
    };
    // A Wayland window is not told where it is and cannot say where it goes. `place::set` would
    // ask KWin there, which finds windows by process and would move all of them.
    if !super::run::can_hide(window) {
        return;
    }
    let at = match at {
        OpenAt::Saved(saved) => {
            // Maximizing shows a hidden window for a moment, and would activate it.
            let restore = || window_state::restore_place(window, &saved).is_some();
            if super::run::opening(window, config, false, restore) {
                return;
            }
            OpenAt::Owner
        }
        at => at,
    };
    let near = owner.map_or(window, |(w, _)| w);
    let size = |scale: f64| device_size(config.size, scale);
    let rect = match at {
        OpenAt::Owner => {
            let Some((over, work)) = owner.and_then(|(w, r)| Some((r?, place::work_area(w)?)))
            else {
                return;
            };
            centred(over, size(near.scale_factor()), work)
        }
        OpenAt::Centre => {
            let Some(work) = place::work_area(near) else {
                return;
            };
            centred(work, size(near.scale_factor()), work)
        }
        OpenAt::At { x, y } => {
            // The monitor that holds the point says the scale; off every monitor, the window's.
            let on = window.available_monitors().find(|m| {
                let (p, s) = (m.position(), m.size());
                let within = |v: i32, from: i32, len: u32| {
                    i64::from(v) >= i64::from(from)
                        && i64::from(v) < i64::from(from) + i64::from(len)
                };
                within(x, p.x, s.width) && within(y, p.y, s.height)
            });
            let Some(m) = on else {
                return;
            };
            let work = place::work_area_of(&m);
            inside((i64::from(x), i64::from(y)), size(m.scale_factor()), work)
        }
        OpenAt::System | OpenAt::Saved(_) => return,
    };
    place::set(window, rect);
}

/// Makes the window `config` describes, hidden, and everything of its own. The host then lets
/// the application start in it, draws its first frame and shows it.
pub(super) fn open<M: Send + 'static>(
    el: &ActiveEventLoop,
    proxy: &Proxy<M>,
    config: Config,
    o: Opening<'_>,
) -> Result<Box<Pane>, OpenError> {
    let c = &config;
    let attrs = attributes(c);
    #[cfg(windows)]
    let attrs = super::run::windows_attributes(attrs, c);
    #[cfg(windows)]
    let attrs = match o.owner.and_then(|(w, _)| super::run::hwnd(w)) {
        Some(owner) => {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs.with_owner_window(owner)
        }
        None => attrs,
    };
    let attrs = window::identify(attrs, &c.app_id, c.icon_png);
    let attrs = with_icon(attrs, c.window_icon.clone());
    // Linux with `host-shadow`: transparent and grown by the margin on the client route.
    let asked = attrs.inner_size;
    let attrs = HostShadow::prepare(attrs, c.corners, c.native_children, o.gtk, el);
    let transparent = attrs.transparent;
    // Grown for a client route: taken back if that route is not the one attached.
    let grown_from = (attrs.inner_size != asked).then_some(c.size);
    // Shown, the window is activated (winit's `with_active`, true unless set): the first
    // frame is drawn as it will be seen, focused, so the chrome does not flip at launch.
    let will_be_active = attrs.active;
    if injected(Stage::Window) {
        return Err(OpenError::Window("injected".into()));
    }
    let window = match el.create_window(attrs) {
        Ok(w) => Rc::new(w),
        Err(e) => return Err(OpenError::Window(e.to_string())),
    };
    window::created(&window);
    super::run::style(&window, c.dark, c.corners);
    // Before AccessKit's adapter subclasses the window: see `title_theme`'s **Order**.
    if c.dark_pinned {
        super::run::keep_dark(&window, c.dark);
    } else {
        super::run::watch_dark(&window);
    }
    // One of a fixed size has no frame to be sized by.
    let outer_resize = c.resizable && window::enable_outer_resize(&window);
    let shadow = HostShadow::attach(
        &window,
        c.corners,
        c.native_children,
        o.gtk,
        c.min_size,
        transparent,
        grown_from,
    );
    // Before the first show: behind the foreground window, and never activated by a press.
    #[cfg(windows)]
    if c.background
        && let Some(h) = super::run::hwnd(&window)
        // A window that could not be kept would be activated by its first show: refuse
        // to open it rather than take the keyboard in a background run.
        && (injected(Stage::Background) || !platform::background::keep(h))
    {
        return Err(OpenError::Background);
    }
    #[cfg(not(windows))]
    if injected(Stage::Background) {
        return Err(OpenError::Background);
    }
    put(&window, c, o.owner);
    #[cfg(all(feature = "a11y", windows))]
    let access: Shared11y = {
        let root = crate::a11y::id("mdshared-ui host window");
        std::sync::Arc::new(std::sync::Mutex::new(Access {
            tree: crate::a11y::Tree::new(root),
            focus: root,
            stale: true,
        }))
    };
    // Before the window is shown: AccessKit panics on a visible one.
    #[cfg(all(feature = "a11y", windows))]
    let adapter = accesskit_winit::Adapter::with_mixed_handlers(
        el,
        &window,
        Latest {
            access: access.clone(),
            key: o.key,
            wake: proxy.0.clone(),
        },
        proxy.0.clone(),
    );
    let surface = if injected(Stage::Surface) {
        return Err(OpenError::Surface("injected".into()));
    } else {
        softbuffer::Context::new(window.clone())
            .and_then(|context| softbuffer::Surface::new(&context, window.clone()))
    };
    #[allow(unused_mut)]
    let mut surface = surface.map_err(|e| OpenError::Surface(e.to_string()))?;
    // The client routes need an alpha channel: the patched softbuffer's call (docs/LINUX.md).
    #[cfg(all(
        target_os = "linux",
        feature = "host-shadow",
        feature = "client-margin"
    ))]
    surface.set_premultiplied_alpha(shadow.wants_alpha());
    #[cfg(all(target_os = "linux", feature = "host-shadow"))]
    if std::env::var_os("MDSHARED_SHADOW_LOG").is_some() {
        eprintln!("mdshared-ui host: shadow route {:?}", shadow.kind());
    }
    let mut st = shared(
        c,
        &o,
        proxy,
        #[cfg(all(feature = "a11y", windows))]
        &access,
    );
    st.children.attach(&*window);
    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    if o.gtk {
        let proxy = proxy.0.clone();
        st.children.attach_x11(&window, move || {
            let _ = proxy.send_event(super::Wake::ChildFocus);
        });
    }
    st.focused = will_be_active || window.has_focus();
    st.high_contrast = super::run::read_high_contrast();
    let mut anim = Animator::new();
    anim.set_system_reduced(platform::motion_reduced());
    let release = Release::new(c.release_when_hidden);
    let mut pane = Box::new(Pane {
        config,
        win: Win {
            window,
            surface,
            bmp: Bitmap::new(1, 1),
            shadow,
            #[cfg(all(feature = "a11y", windows))]
            adapter,
        },
        anim,
        timers: NamedTimers::default(),
        st,
        child_focus: ChildFocus::default(),
        cursor: CursorState::new(),
        frost: Frost::default(),
        pointer: (0.0, 0.0),
        pointer_seen: false,
        pointer_out: false,
        swallowed: Swallowed::default(),
        clicks: Clicks::default(),
        held: Held::default(),
        double_click: platform::double_click_time(),
        double_click_size: platform::double_click_size(),
        release,
        snap_sent: None,
        outer_resize,
        requested: false,
        surface_read: (0, 0),
        hovered: false,
        drops: DropBatch::default(),
        #[cfg(all(feature = "a11y", windows))]
        access,
        fresh: true,
        visited: false,
        owner_away: Away::No,
        put_away: false,
    });
    pane.read_window();
    // Hidden, the window cannot be minimized; a zero size reported for it is not one.
    pane.st.vis = Visibility::default();
    Ok(pane)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_with_the_same_fonts_share_one_set_and_an_idle_set_is_let_go_of() {
        let mut fonts = Fonts::default();
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../mdshared-text/testdata/fonts");
        let first = std::fs::read_dir(file)
            .unwrap()
            .filter_map(|e| Some(e.ok()?.path()))
            .find(|p| p.extension().is_some_and(|e| e == "ttf" || e == "otf"))
            .expect("a font among the test data");
        let own = mdshared_text::fixed_fonts(&[first.as_path()]).unwrap();
        let system = fonts.index(&Config::new("a"));
        assert_eq!(fonts.index(&Config::new("b")), system);
        let other = fonts.index(&Config::new("c").fonts(own.clone()));
        assert_ne!(other, system);
        assert_eq!(fonts.index(&Config::new("d").fonts(own)), other);
        assert_eq!(fonts.made(), 0, "made when first drawn with");
        fonts.get(system);
        fonts.get(other);
        assert_eq!(fonts.made(), 2);
        // Somebody still draws with both: nothing goes.
        fonts.rest(|_| false, |_| true);
        assert_eq!(fonts.made(), 2);
        // Both idle with their windows hidden: kept, emptied.
        fonts.rest(|_| true, |_| true);
        assert_eq!(fonts.made(), 2);
        // No window is left: the first set stays for the next one, the other goes. One not
        // used since it was emptied is not looked at again.
        fonts.get(system);
        fonts.get(other);
        fonts.rest(|_| true, |_| false);
        assert_eq!(fonts.made(), 1);
        fonts.get(other);
        assert_eq!(fonts.made(), 2, "and comes back when it is needed");
    }

    #[test]
    fn a_plain_window_is_made_with_winits_own_buttons_and_an_owned_or_fixed_one_without_some() {
        let plain = attributes(&Config::new("a"));
        assert!(plain.resizable && plain.active);
        assert_eq!(plain.enabled_buttons, WindowButtons::all());
        let fixed = attributes(&Config::new("a").resizable(false));
        assert!(!fixed.resizable);
        assert!(!fixed.enabled_buttons.contains(WindowButtons::MAXIMIZE));
        assert!(fixed.enabled_buttons.contains(WindowButtons::MINIMIZE));
        let dialog = attributes(&Config::new("a").modal_to(WindowKey::FIRST));
        assert!(!dialog.enabled_buttons.contains(WindowButtons::MINIMIZE));
        assert!(dialog.enabled_buttons.contains(WindowButtons::MAXIMIZE));
        assert!(!attributes(&Config::new("a").activate(false)).active);
        assert!(!attributes(&Config::new("a").background(true)).active);
    }

    #[test]
    fn an_icon_that_is_no_picture_is_left_out() {
        let made = |config: Config| with_icon(Window::default_attributes(), config.window_icon);
        let broken = made(Config::new("a").window_icon(b"not a png"));
        assert!(broken.window_icon.is_none());
        assert!(made(Config::new("a")).window_icon.is_none());
        // One made while the program runs.
        let mut picture = Bitmap::new(16, 16);
        picture.pixels.fill(200);
        let file = std::env::temp_dir().join(format!("mdshared-icon-{}.png", std::process::id()));
        picture.write_png(&file).unwrap();
        let bytes: Vec<u8> = std::fs::read(&file).unwrap();
        let _ = std::fs::remove_file(&file);
        assert!(
            made(Config::new("a").window_icon(&bytes))
                .window_icon
                .is_some()
        );
    }
}

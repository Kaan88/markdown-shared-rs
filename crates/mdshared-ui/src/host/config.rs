//! How a window is made: the [`Config`] an application gives [`run`] for its first window and
//! [`Cx::open_window`] for every later one, and the `Gfx` for the fonts a config names.
//!
//! Deliberately not here: the making itself (`pane.rs`).

// The doc comments link to these.
#[cfg(feature = "layers")]
#[allow(unused_imports)]
use super::LayerError;
#[allow(unused_imports)]
use super::{App, Cx, Event, FileDrop, run};
use super::{OpenAt, WindowKey};
use crate::corners::Corners;

/// How the window is made. Built with [`Config::new`] and the builder methods; every one has a
/// default.
#[derive(Clone, Debug)]
pub struct Config {
    pub(super) title: String,
    pub(super) size: (f32, f32),
    pub(super) min_size: (f32, f32),
    /// Which sides of `min_size` the application said.
    pub(super) min_size_given: (bool, bool),
    pub(super) app_id: String,
    pub(super) icon_png: Option<&'static [u8]>,
    pub(super) dark: bool,
    /// [`Config::dark`] was called: the mode is the application's choice, kept through the
    /// system's settings changes.
    pub(super) dark_pinned: bool,
    pub(super) corners: Corners,
    pub(super) fonts: Option<mdshared_text::FixedFonts>,
    pub(super) native_children: bool,
    pub(super) release_when_hidden: bool,
    pub(super) background: bool,
    pub(super) winit_drop_target: bool,
    pub(super) file_drop_points: bool,
    /// [`Config::app_id`] was called; else a later window takes the first one's.
    pub(super) app_id_given: bool,
    pub(super) owner: Option<WindowKey>,
    pub(super) modal: bool,
    pub(super) resizable: bool,
    pub(super) activate: bool,
    pub(super) escape_closes: Option<bool>,
    pub(super) open_at: Option<OpenAt>,
    pub(super) window_icon: Option<winit::window::Icon>,
    #[cfg(feature = "layers")]
    pub(super) layers: bool,
    #[cfg(feature = "layers")]
    pub(super) layers_software: bool,
}

/// What a window opened later takes over from the one it is opened from, apart from the fonts.
#[derive(Clone, Debug, Default)]
pub(super) struct Inherited {
    pub(super) app_id: String,
    /// The mode as it is now, and whether the application chose it.
    pub(super) dark: bool,
    pub(super) dark_pinned: bool,
    pub(super) background: bool,
}

/// The environment variable [`Config::background_from_env`] reads: `1`, `true`, `yes` or `on`
/// (any case, spaces around ignored) keep the window in the background.
pub const BACKGROUND_ENV: &str = "MDSHARED_BACKGROUND";

impl Config {
    /// A window titled `title`, 900 x 640 logical px, at least 520 x 360, light title bar,
    /// round corners, the title as its Linux app id.
    pub fn new(title: &str) -> Config {
        Config {
            title: title.to_string(),
            size: (900.0, 640.0),
            min_size: (520.0, 360.0),
            min_size_given: (false, false),
            app_id: title.to_string(),
            icon_png: None,
            dark: false,
            dark_pinned: false,
            corners: Corners::Round,
            fonts: None,
            native_children: false,
            release_when_hidden: false,
            background: false,
            winit_drop_target: true,
            file_drop_points: false,
            app_id_given: false,
            owner: None,
            modal: false,
            resizable: true,
            activate: true,
            escape_closes: None,
            open_at: None,
            window_icon: None,
            #[cfg(feature = "layers")]
            layers: false,
            #[cfg(feature = "layers")]
            layers_software: false,
        }
    }

    /// The size it opens at, logical px. Not a positive number: the default.
    pub fn size(mut self, w: f32, h: f32) -> Config {
        self.size = (positive(w, 900.0), positive(h, 640.0));
        self
    }

    /// The smallest it may be made, logical px. Not a positive number: the default, 520 by 360.
    ///
    /// The default is no larger than [`size`](Self::size) for a window of [`Cx::open_window`] and
    /// for one that is not [`resizable`](Self::resizable), so that a small one opens as small as
    /// it was asked for. The window [`run`] opens is at least 520 by 360 unless this says less.
    pub fn min_size(mut self, w: f32, h: f32) -> Config {
        self.min_size = (positive(w, 520.0), positive(h, 360.0));
        self.min_size_given = (w.is_finite() && w > 0.0, h.is_finite() && h > 0.0);
        self
    }

    /// Makes a least size that was not said no larger than the size.
    pub(super) fn fit_min_size(&mut self) {
        if !self.min_size_given.0 {
            self.min_size.0 = self.min_size.0.min(self.size.0);
        }
        if !self.min_size_given.1 {
            self.min_size.1 = self.min_size.1.min(self.size.1);
        }
    }

    /// The Linux app id and X11 class ([`window::identify`](crate::window::identify)); the
    /// desktop entry repeats it.
    pub fn app_id(mut self, id: &str) -> Config {
        self.app_id = id.to_string();
        self.app_id_given = true;
        self
    }

    /// A PNG for the X11 window icon ([`window::identify`](crate::window::identify)); ignored
    /// elsewhere.
    pub fn icon_png(mut self, png: &'static [u8]) -> Config {
        self.icon_png = Some(png);
        self
    }

    /// The dark title-bar mode of Windows (the system's own parts: the shadow's edge, the
    /// window's menu). [`Cx::set_dark`] changes it later.
    ///
    /// The mode given here, dark or light, is kept: winit puts the system's own mode back on
    /// the window at every settings change of the system (`WM_SETTINGCHANGE`, sent for any
    /// setting at all), and the host sets this one again after it. A config that never calls
    /// this opens light and is not kept, as before: such a window takes the system's mode at
    /// the first settings change, until the application calls [`Cx::set_dark`].
    pub fn dark(mut self, dark: bool) -> Config {
        self.dark = dark;
        self.dark_pinned = true;
        self
    }

    /// The window's corners on Windows 11
    /// ([`corners::set_window_corners`](crate::corners::set_window_corners)), and on Linux with
    /// the features `host-shadow` and `client-margin` (see the module's "The Linux shadow").
    /// Anything but [`Corners::Square`] makes KDE take the client margin there, which can cut
    /// them; square keeps KWin's shadow protocol.
    pub fn corners(mut self, corners: Corners) -> Config {
        self.corners = corners;
        self
    }

    /// Gives the window an owner, for [`Cx::open_window`]: it opens centred over it
    /// ([`OpenAt::Owner`]), is minimized, hidden and closed with it, and on Windows stays above
    /// it and has no taskbar button of its own. The owner still takes input. Nothing for the
    /// window [`run`] opens.
    ///
    /// On Linux and macOS the host does its part of this (the place where the system allows one,
    /// closing, hiding, no frames while the owner is minimized); staying above the owner is not
    /// asked of the system there.
    pub fn owned_by(mut self, owner: WindowKey) -> Config {
        self.owner = Some(owner);
        self.modal = false;
        self
    }

    /// [`owned_by`](Self::owned_by), and modal: until this window has closed, its owner is told
    /// nothing a person does (Windows disables it), and a press on it brings this one in front.
    /// A plain Escape asks this window to close ([`escape_closes`](Self::escape_closes)), and
    /// closing gives the keyboard back to the owner. While the application hides it
    /// ([`Cx::hide_window`]) the owner is free.
    pub fn modal_to(mut self, owner: WindowKey) -> Config {
        self.owner = Some(owner);
        self.modal = true;
        self
    }

    /// Whether a plain Escape in the window comes as [`Event::CloseRequested`] instead of a key,
    /// so that the application answers Escape and the close button in one place. On for a modal
    /// window and off for every other one unless said here. Turn it off for a dialog in which
    /// Escape first closes something of its own (a menu, a drop-down): it gets the key then.
    pub fn escape_closes(mut self, on: bool) -> Config {
        self.escape_closes = Some(on);
        self
    }

    /// Whether the window's size may be changed by its edges, by snapping and by maximizing. On
    /// by default. Off, it keeps [`size`](Self::size), [`Cx::toggle_maximize`] and
    /// [`Cx::title_double_click`] do nothing, and no edge resizes.
    pub fn resizable(mut self, on: bool) -> Config {
        self.resizable = on;
        self
    }

    /// Whether showing the window for the first time gives it the keyboard. On by default. Off
    /// for one that opens by itself (a download that began): on Windows it then comes up without
    /// taking the keyboard, also maximized ([`OpenAt::Saved`]). From then on it is a window like any
    /// other: a press gives it the keyboard, and so does [`Cx::show_window`] after a hide. It can
    /// still come up over the window the person works in; [`background`](Self::background) puts it
    /// behind that one, and keeps it from ever taking the keyboard. Leave it on for a modal window:
    /// its owner takes no input any more, so a person who types would type to nobody.
    pub fn activate(mut self, on: bool) -> Config {
        self.activate = on;
        self
    }

    /// Where the window opens. Unless said, over its owner, or where the system puts it when it
    /// has none.
    pub fn open_at(mut self, at: OpenAt) -> Config {
        self.open_at = Some(at);
        self
    }

    /// A PNG for this window's own icon on Windows (title bar, Alt+Tab, taskbar) and X11, in
    /// place of the program's. [`icon_png`](Self::icon_png) stays X11's alone.
    ///
    /// The bytes may be the program's own (`include_bytes!`) or made while it runs (the icon of the
    /// file a window is about). They are decoded here, so that a program that never asks for an
    /// icon does not carry the decoder. A picture that does not decode is left out.
    pub fn window_icon(mut self, png: &[u8]) -> Config {
        self.window_icon = mdshared_text::decode_png_rgba(png)
            .and_then(|(rgba, w, h)| winit::window::Icon::from_rgba(rgba, w, h).ok());
        self
    }

    /// Whether a plain Escape asks the window to close.
    pub(super) fn escape(&self) -> bool {
        self.escape_closes
            .unwrap_or(self.modal && self.owner.is_some())
    }

    /// Fills in what a window opened later takes over when it is not said.
    pub(super) fn inherit(&mut self, from: Inherited) {
        if !self.app_id_given {
            self.app_id = from.app_id;
        }
        if !self.dark_pinned {
            self.dark = from.dark;
            self.dark_pinned = from.dark_pinned;
        }
        self.background |= from.background;
    }

    /// Draws the window's text with `fonts` and nothing else: the host makes its `Gfx` with
    /// [`Gfx::with_fonts`](crate::gfx::Gfx::with_fonts) instead of
    /// [`Gfx::new`](crate::gfx::Gfx::new), so no family installed on the machine, no script
    /// fallback and no colour emoji font can draw a glyph of it, and the system's fonts are not
    /// enumerated on the window's thread by the host. The host makes no other `Gfx`; one the
    /// application makes itself for measuring should be made the same way. Without this call the
    /// window draws with the system's fonts, as before.
    ///
    /// The painter's [`text`](crate::gfx::Painter::text) ends a line it shortens with U+2026,
    /// which the caller never passed: a caller that checks which characters the fonts can draw
    /// adds U+2026 to the characters it requires (see
    /// [`Gfx::with_fonts`](crate::gfx::Gfx::with_fonts)).
    pub fn fonts(mut self, fonts: mdshared_text::FixedFonts) -> Config {
        self.fonts = Some(fonts);
        self
    }

    /// Enables management of Win32 child windows and AppKit subviews. Off by default.
    /// Query [`Cx::child_window_capabilities`] before creating a child.
    pub fn native_children(mut self, enabled: bool) -> Config {
        self.native_children = enabled;
        self
    }

    /// Lets go of what the window is drawn with while it is minimized or hidden by the
    /// application ([`Cx::hide_window`]): the frame's bitmap and the window's buffer are made
    /// one pixel and the host's `Gfx` empties its caches
    /// ([`Gfx::release_caches`](crate::gfx::Gfx::release_caches)). When the window is seen again
    /// they are built anew and the whole window is drawn, so that first frame takes longer. For
    /// an application that stays in a tray or on the taskbar for long. Off by default.
    ///
    /// A window that is only covered keeps everything. How much goes depends on the system.
    /// Windows frees the window's buffer. On X11 the shared memory segment stays at its size
    /// (softbuffer only grows it), so the bitmap and the caches are what goes there, and only
    /// if the system tells the window it was minimized. On Wayland the system does not say that
    /// a window is minimized and `hide_window` does nothing, so nothing is let go of. What the
    /// application holds itself, a second `Gfx` for measuring among it, is its own to release.
    pub fn release_when_hidden(mut self, release: bool) -> Config {
        self.release_when_hidden = release;
        self
    }

    /// Keeps the window in the background: it opens without taking the keyboard or coming in
    /// front of the window the person is working in, and the host's own calls never activate it
    /// or raise it later. For test, automation and screenshot runs. Off by default, and off it
    /// changes nothing.
    ///
    /// What holds, by system:
    ///
    /// - **Windows.** The window is made with winit's `with_active(false)`, so its first show is
    ///   `SW_SHOWNOACTIVATE`, and it is placed, still hidden, just behind the foreground window
    ///   (not behind one that is always on top or is this process's own). It has the style
    ///   `WS_EX_NOACTIVATE`, kept through winit's rewrites of the style, and a press in it
    ///   (`WM_MOUSEACTIVATE`) is delivered but does not activate it, so a click, a move by the
    ///   title row ([`Cx::drag_window`]) and a resize by the edge leave the foreground where it
    ///   was. [`Cx::show_window`], [`Cx::hide_window`], [`Cx::toggle_maximize`],
    ///   [`Cx::title_double_click`] and [`Cx::restore`] neither activate nor raise it (the
    ///   host adds `SWP_NOACTIVATE | SWP_NOZORDER` to the moves they make), and
    ///   [`Cx::minimize`] is `SW_SHOWMINNOACTIVE`. The first frame is drawn unfocused.
    ///   A person can still give it the keyboard on purpose (its taskbar button, Alt+Tab).
    ///   If the style or the window procedure cannot be set, the host prints why and exits
    ///   before showing the window, rather than let it be activated.
    /// - **macOS.** The event loop does not activate the application at launch
    ///   (`with_activate_ignoring_other_apps(false)`) and the window is made with
    ///   `with_active(false)`. Showing it is still winit's `makeKeyAndOrderFront`: it becomes
    ///   the application's key window, which takes no keyboard from another application while
    ///   this one is not active. Compiled, not run.
    /// - **Linux.** winit 0.30 ignores `with_active` on X11 and Wayland: whether a new window
    ///   gets the keyboard is the window manager's or compositor's policy. The host calls no
    ///   focus or activation request of its own. So on X11 [`Cx::restore`] leaves a minimized
    ///   window minimized: bringing it back is such a request there. Compiled, not run.
    ///
    /// Not covered anywhere: what the application asks for itself through [`Cx::window`] (a
    /// `focus_window`, a `request_user_attention`, a `set_maximized` of its own), and windows it
    /// opens itself (a native child, a tray menu).
    pub fn background(mut self, background: bool) -> Config {
        self.background = background;
        self
    }

    /// Chooses whether winit registers its file drop target on Windows. On by default.
    /// Pass `false` to skip winit's call to `OleInitialize` at window creation and leave
    /// the window free for the application's own OLE drop target. This does not defer
    /// COM initialization. Winit 0.30.13 also calls `CoInitializeEx` for the taskbar
    /// before [`App::start`].
    ///
    /// With the target off, winit sends no file hover or drop events on Windows, even
    /// with [`Config::file_drop_points`] on. This setting has no effect on other systems.
    pub fn winit_drop_target(mut self, enabled: bool) -> Config {
        self.winit_drop_target = enabled;
        self
    }

    /// Sends the files of a drop together, with the point they landed at: one
    /// [`Event::FilesDropped`] for each drop, in place of the [`Event::FileDropped`] for each
    /// file. The host gathers the files of a loop turn and sends them as that turn ends; the
    /// point is read when the first file arrives.
    ///
    /// The point ([`FileDrop::at`]) is logical px from the top-left of the client area. On
    /// Windows it is the cursor's position then, `None` when it is outside the client area; on
    /// Linux (Wayland has no global pointer) and on macOS (not written in this cut) it is always
    /// `None`. There are no points while files are only hovered: winit sends none while the
    /// system runs its drag loop. Off by default, and with it off nothing changes.
    pub fn file_drop_points(mut self, on: bool) -> Config {
        self.file_drop_points = on;
        self
    }

    /// Lets the window have composition layers ([`layers`](crate::host::layers), feature
    /// `layers`): [`Cx::create_layer`] then works. Off by default, and off the window has no
    /// layer state: every layer call answers [`LayerError::Disabled`], nothing is made, and
    /// the window is presented exactly as without the feature. On, nothing is made either
    /// until the first layer is, or [`Cx::rebuild_layers`] is asked (the devices are made
    /// then), and a frame that changes nothing a layer shows makes no system call for them. On
    /// Linux nothing of the system's is made at all: the host lays the content, handed over as
    /// pixels, under its frame (`LayerTarget::pixels`). On macOS every frame of the window is
    /// then drawn and presented inside one Core Animation transaction, with the layers'
    /// changes.
    ///
    /// The two routes take different content, so an application that turns this on for every
    /// system picks its attach path by [`Cx::layer_capabilities`] in [`App::start`]: `system`
    /// attach to `LayerTarget::visual` (Windows), `pixels` write frames to
    /// `LayerTarget::pixels` (Linux), neither keep the child-window path. Not by
    /// [`Cx::create_layer`] succeeding: on Linux it succeeds (it answered `Unsupported` before
    /// the pixel route), with a target whose `visual` and `device` are null.
    ///
    /// On, a press that lands on a layer's content with nothing of the toolkit's drawn over it
    /// no longer takes the keyboard back from a native child of the window (the focus window
    /// of a web view, [`Cx::register_focus_child`]); every other press still does.
    #[cfg(feature = "layers")]
    pub fn layers(mut self, enabled: bool) -> Config {
        self.layers = enabled;
        self
    }

    /// Makes the layers' graphics device the software rasterizer (WARP) even where a hardware
    /// device could be made: for tests, and for a machine whose driver misbehaves. Off by
    /// default: hardware first, WARP when that fails. Nothing without [`layers`](Self::layers).
    #[cfg(feature = "layers")]
    pub fn layers_software(mut self, software: bool) -> Config {
        self.layers_software = software;
        self
    }

    /// [`background`](Self::background)`(true)` when the environment variable
    /// [`BACKGROUND_ENV`] (`MDSHARED_BACKGROUND`) is `1`, `true`, `yes` or `on`, any case. Any
    /// other value, or none, leaves the config as it was: an application's own
    /// `background(true)` is not turned off by it. The toolkit's examples call it, so a test run
    /// sets the variable and every window it opens stays in the background; an application
    /// that wants the same for its automation calls it too. The host never reads the variable
    /// on its own.
    pub fn background_from_env(self) -> Config {
        if env_says_background(std::env::var_os(BACKGROUND_ENV).as_deref()) {
            self.background(true)
        } else {
            self
        }
    }
}

/// Whether a value of [`BACKGROUND_ENV`] asks for the background: `1`, `true`, `yes` or `on`, in
/// any case and with spaces around. Nothing else does (unset, empty, `0`, not Unicode).
pub(super) fn env_says_background(value: Option<&std::ffi::OsStr>) -> bool {
    let Some(v) = value.and_then(|v| v.to_str()) else {
        return false;
    };
    let v = v.trim();
    ["1", "true", "yes", "on"]
        .iter()
        .any(|on| v.eq_ignore_ascii_case(on))
}

/// The `Gfx` for a window made with `config`: [`Gfx::with_fonts`](crate::gfx::Gfx::with_fonts) when
/// [`Config::fonts`] was given, [`Gfx::new`](crate::gfx::Gfx::new) otherwise. The host makes no
/// other.
pub(super) fn gfx_for(config: &Config) -> crate::gfx::Gfx {
    match &config.fonts {
        Some(fonts) => crate::gfx::Gfx::with_fonts(fonts),
        None => crate::gfx::Gfx::new(),
    }
}

fn positive(v: f32, default: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { default }
}

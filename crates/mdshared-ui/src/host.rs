//! The window host: the winit loop, the softbuffer present and the timers of a window, or of
//! several in the one loop ("Several windows" below), so that an application writes its model, its drawing and its reactions, and not the loop that
//! every application here has rewritten (roadmap W1, at Purge's scope). Behind the feature
//! `host`; with `a11y` too, on Windows, the host also serves the application's AccessKit tree to
//! UI Automation.
//!
//! An application starts from the example `app_skeleton` (the smallest whole application on the
//! host) and `docs/PORTING.md` (the features to turn on, the rules every application keeps, what
//! to use when). On Linux it turns on `host-shadow` too, or its window has no shadow there.
//!
//! **Who owns what.** The application implements [`App`] and keeps its models, its hits and its
//! state; [`run`] owns winit's `ApplicationHandler`, the softbuffer surface, the bitmap the frame
//! is drawn into, the [`Gfx`](crate::gfx::Gfx) (fonts and glyph caches) and the window's one
//! [`Animator`](crate::anim::Animator). Nothing is called back into a widget: the host hands the
//! application plain [`Event`]s, and the application tells the host what it wants through the
//! [`Cx`] it is given with each one (a redraw of a rectangle, a cursor, a wake-up, the window
//! dragged).
//!
//! **Events.** winit's window events are reduced to the toolkit's own, in logical px: the
//! pointer moving, a press (with its click count, for a double click) and a release, the wheel
//! (a notch is [`WHEEL_LINE`] px, Shift turns it sideways by
//! [`viewport::wheel_delta`](crate::viewport::wheel_delta)), a key press as a
//! [`keys::KeyName`](crate::keys::KeyName) with the modifiers and the text it typed, the text
//! and composition of an input method, the focus, the scale, the size, the window's move on the
//! desktop, the system's theme and
//! contrast, files dragged in from the system, and the close request. A worker's reply arrives
//! through [`App::message`], sent from any thread with the [`Proxy`] that [`Cx::proxy`] gives.
//!
//! **Frames.** The application asks for a redraw of a rectangle ([`Cx::request_redraw`]); the
//! rectangles asked for before a frame are kept. An application that did not ask for regions
//! ([`App::damage_regions`] is false, the default) is drawn once and sent one rectangle, the
//! one that holds them all, as before. One that did gets one `draw` call and one presented
//! rectangle per piece, the painter clipped to each (softbuffer's `present_with_damage`).
//! Pieces are disjoint in logical px and overlap is joined; at a fractional scale two
//! neighbours can round to share one device column, which is copied twice harmlessly. The
//! bitmap keeps the rest of the last frame. A resize, a change of scale, a change of the
//! backdrop or of its palette, and the window coming back from being covered, minimized or
//! hidden by the application repaint everything. A window that is covered (winit's `Occluded`),
//! minimized (a size of zero, or `is_minimized`; winit 0.30 never says `Occluded` on Windows)
//! or hidden by the application ([`Cx::hide_window`]) is not drawn until it is seen again. With
//! [`Config::release_when_hidden`] (off by default) a minimized or hidden window also gives up
//! its bitmap, its buffer and the caches of its `Gfx` until then.
//!
//! **Every animated value on every frame.** A frame that draws only its damage still ends the
//! animator's frame, and [`Animator::end_frame`](crate::anim::Animator::end_frame) forgets every
//! name the frame did not ask for: a value that is not asked for in a frame starts afresh the
//! next time, and a blink stops. So [`App::draw`] must ask for every animated value on every
//! frame, whatever the damage (the drawing outside the damage is clipped and costs little), or
//! name the others with [`Animator::keep`](crate::anim::Animator::keep). The host does not skip
//! ending a partial frame instead: the deadline of the next frame comes from `end_frame` alone,
//! and the commonest partial frame (a caret's blink, which draws the field only) needs it.
//!
//! **One wake-up.** The animator's deadline (`end_frame`), which already holds a caret's blink
//! ([`TextField::blink_caret`](crate::textfield::TextField::blink_caret)) and anything else in
//! motion, the application's own one-shot timer ([`Cx::wake_at`], a tooltip's delay) and its
//! named timers ([`Cx::timer_at`], an autosave, a toast's end) are folded into one
//! `ControlFlow::WaitUntil`; with none, the loop waits for an event (`ControlFlow::Wait`) and an
//! idle window does no work. When the animator's deadline comes, the host redraws what the last
//! frame said was moving ([`Cx::animating`]; the whole window if it said nothing). When a timer
//! comes, the application gets [`Event::Wake`] or [`App::timer_fired`] and decides. A named
//! timer can be moved or cancelled by its name; two due together are told together.
//! On Linux, `host-gtk` adds `run_gtk` for applications that need GTK3 on the same thread as
//! the host. It starts both toolkits on X11 and lets GLib wait for winit events and deadlines.
//!
//! **The window.** Undecorated, with the size and the minimum size of the [`Config`], the
//! system's shadow on Windows, and the dark title-bar mode and corners of the config. A mode
//! the application chose ([`Config::dark`], [`Cx::set_dark`]) is kept through the system's
//! settings changes, at each of which winit would put the system's own mode back. On Windows a
//! restored window keeps the invisible system sizing frame outside its left, right and bottom
//! edges (`window::enable_outer_resize`) and an 8 px in-client band along the top
//! ([`window::ResizeBand::TOP_ONLY`]), so scrollbars at the right and bottom keep the pointer;
//! Linux `client-margin` resizes on its outer shadow margin alone
//! ([`window::ResizeBand::OUTSIDE_ONLY`]), and other undecorated routes keep the 8 px in-client
//! band ([`window::edge_at`](crate::window::edge_at)) with [`Cx::set_no_resize`] /
//! [`Cx::add_no_resize_bars`] for edge scrollbars. The title row
//! is the application's, which drags the window by [`Cx::drag_window`] and gets snap layouts by
//! [`Cx::set_maximize_button`]. The application may hide the window but keep it alive, for a
//! close to a tray ([`Cx::hide_window`], [`Cx::show_window`]): timers and messages still come,
//! nothing is drawn while it is hidden, and it is drawn whole when shown again. On Wayland
//! `set_visible` is a no-op, so there `hide_window` does nothing and the window keeps drawing.
//! The tray icon that would bring it back is the application's to add ([`crate::tray`]); the
//! host provides no icon of its own.
//!
//! **File drops on Windows.** By default winit registers an OLE drop target when it creates
//! the window. An application that will register its own target later can turn off winit's
//! target before calling [`run`] with [`Config::winit_drop_target`].
//!
//! **The Linux shadow** (feature `host-shadow`). The host gives its window the drop shadow and
//! the rounded corners of [`shadow`](crate::shadow), following that module's steps, so the
//! application turns features on and writes nothing. Without `client-margin` KDE on Wayland gets
//! KWin's shadow (square corners) and other desktops none; with `client-margin` and the patched
//! winit and softbuffer (`docs/LINUX.md`) the window is drawn inside a transparent margin that
//! holds the shadow, its corners cut to [`Config::corners`]. Maximized, tiled and fullscreen it
//! is square with no margin on Wayland; on X11 it is square but the margin stays, cleared to
//! transparent and taking no input. `MD_SHADOW` picks a route and `MDSHARED_NO_SHADOW` turns it
//! off, as for every window of the toolkit. On X11 the client route is taken only when forced
//! with `MD_SHADOW=client`, or for a `run_gtk` window with [`Config::native_children`] whose window
//! manager places windows by `_GTK_FRAME_EXTENTS` and composites them (KWin on XWayland, a
//! compositing X11 desktop): there the host moves its X11 children by the margin and cuts them to
//! the rounded content, and opens [`Cx::show_native_context_menu`] at the content's anchor. On
//! Wayland a window with native children takes KWin's route only. Every size, position, damage
//! rectangle and accessibility bound the host gives the application is the window's own (the
//! content), never the larger surface. Not so what winit gives directly: on a client route the
//! events of [`App::raw`] and the window of [`Cx::window`] are in surface coordinates (larger by
//! the margin on every side, positions moved by it), so touch or pen read from `App::raw` is off
//! by the margin there, and so is an X11 window the application places in the host's window by
//! itself rather than through [`Cx::place_child`].
//!
//! **Native children** (opt-in). [`Config::native_children`] enables management on Windows
//! and macOS. Use [`Cx::register_child`] for a Win32 child and `Cx::register_appkit_child`
//! for a borrowed AppKit view. Give their layout slots to [`Cx::place_child`] in `draw`.
//! The host applies them before the present, and a press in the main window takes the
//! keyboard back from a registered child.
//! On Windows, when a child leaves its rectangle (hidden or parked) or comes into one, the host
//! first writes that frame's pixels for the rectangle straight into the window, under the child,
//! so the compositor never shows the window's older pixels there while the child moves. A child
//! the application primes itself opts out per child ([`Cx::set_child_present_order`]) or for one
//! frame ([`Cx::keep_child_order_this_frame`]) and is then moved and presented as before.
//! A transfer into a child gives [`Event::ChildFocus`], not a window focus loss or a modifier
//! reset. On AppKit, the host still gets pointer moves over the parent while a child has
//! focus. The toolkit skips forwarded keys and input-method events while a child owns the
//! first responder. [`App::raw`] still receives the original winit events.
//! On Windows, [`Cx::capture_child`] can freeze the child before the application parks or hides
//! it under a scrim. On macOS, hide or park children that intersect an overlay and draw a
//! placeholder beneath it. See [`crate::child_window`] for the visibility rules.
//!
//! [`Cx::register_focus_child`] registers a Win32 child for its focus alone (the keyboard window
//! of a web view shown by a layer), or on macOS a layer's target view: the same focus events,
//! and no placement or visibility.
//!
//! **Composition layers** (feature `layers`, Windows, macOS and Linux, opt-in with
//! `Config::layers`). Content of the system's compositor (a WebView2 in composition mode, a
//! swap chain) on Windows, a `WKWebView` (any `NSView`) on macOS, or pixels the application
//! hands over (a WebKitGTK view drawn off screen) on Linux, in slots of the window, above the
//! frame and under the toolkit's own menus and dialogs: [`layers`]. The present described
//! above is not changed by it (on macOS it is made inside the frame's Core Animation
//! transaction); without `Config::layers` the window has no
//! layer state and the host only finds that out (after a present, at a press, at a turn's end).
//!
//! **A size asked for during a frame** (Windows). winit 0.30 holds back the events that arrive
//! while `RedrawRequested` is handled until an event of another kind comes, so a
//! `Window::request_inner_size` (or a maximize) made from [`App::draw`] or [`App::presented`]
//! used to leave the window at its old layout until something else woke the loop. The host now
//! sees after the frame that the window's size is one it has not read and turns the loop once,
//! which brings the `Resized` and the frame at the new size, and with it whatever else was
//! held back in that frame. Events held back in a frame that did not change the window's size
//! (a focus change made from a draw) still wait for the next event.
//!
//! **The backdrop** (Windows only). Mica or Acrylic ([`Cx::set_backdrop`]) is asked for through
//! [`frost::Frost`](crate::frost::Frost): never under high contrast
//! ([`tokens::allowed_backdrop`](crate::tokens::allowed_backdrop), with the contrast the host
//! watches), and refused when the system shows none (transparency off, battery saver). The chrome
//! the application marks with [`Cx::frost`] lets it through. Off Windows there is no backdrop:
//! the frame is presented without alpha (stock softbuffer presents Xrgb8888), so keyed-out
//! chrome would show black; the host reports none ([`Cx::frosted`] is false) until it can
//! present with alpha.
//!
//! **The first frame.** The window is created hidden, the first frame is drawn and presented to
//! it, then it is shown and the frame presented again (a frame presented to a hidden window
//! shows nothing): mdview's rules, which use no DWM cloak. So it never shows white. The first
//! frame is drawn as focused, since a window winit shows is activated (`with_active`, true by
//! default); if it turns out not to have the keyboard once shown, it is drawn again unfocused.
//!
//! **In the background** ([`Config::background`], or [`Config::background_from_env`] with
//! `MDSHARED_BACKGROUND=1`, for test and automation runs) the window opens without taking the
//! keyboard and without coming in front of the window in use, its first frame is drawn
//! unfocused, and the host's own show, hide, maximize, minimize and restore never activate it;
//! on Windows a press in it does not activate it either. What holds on each system is in
//! [`Config::background`].
//!
//! **Accessibility** (features `host` and `a11y`). The application adds its nodes to the
//! host's [`a11y::Tree`](crate::a11y::Tree) in [`App::accessibility`]; the host begins and ends
//! that tree, so AccessKit gets only what changed, and keeps it whole for the system's first
//! request (served at once, inside the window procedure). On Windows the AccessKit adapter is made
//! with `with_mixed_handlers` before the window is shown. The host asks for the nodes once
//! after the first frame, before the window is shown, and then only once an assistive
//! technology has asked (on Windows the adapter stays active from then on, for the life of
//! the window): after a call that asked for a redraw or said
//! [`Cx::accessibility_changed`], after a resize or a change of scale, and after a frame in
//! which `draw` said [`Cx::accessibility_changed`] (so bounds laid out in `draw` are read after
//! it). A call that is followed by a frame is answered after that frame (a redraw asked for
//! wholly outside the window draws nothing, and the nodes are asked for at once). Until one
//! asks nothing is built; when one arrives it is served the last tree at once and the
//! nodes are asked for again straight after. A request from one (Invoke, Toggle, Focus,
//! ScrollIntoView) is [`Event::Action`]. Elsewhere there is no adapter yet and the nodes are
//! not asked for.
//!
//! **Several windows.** [`run`] opens the first; [`Cx::open_window`] opens another at any later
//! moment, from a [`Config`] of its own, in the same loop (winit allows one loop in a process).
//! There is still one [`App`]: each call says which window it is about with [`Cx::window_key`],
//! and [`Cx::with_window`] reaches another window from it. Everything a window has is its own:
//! size and scale, damage, animator, timers, focus, pointer, input method, cursor, backdrop,
//! accessibility tree and hidden first frame. The font and drawing caches are shared by the
//! windows that draw with the same fonts. The loop waits for the earliest deadline of them all,
//! and a window with nothing to do does nothing.
//!
//! A window can have an owner ([`Config::owned_by`]): it opens centred over it, is minimized,
//! hidden and closed with it and, on Windows, stays above it and has no taskbar button. Without
//! one it is independent. It can be modal to its owner ([`Config::modal_to`]): the owner is told
//! nothing a person does until the modal window has closed, a plain Escape in it asks it to
//! close, and closing gives the keyboard back to the owner. A dialog needs none of this when it
//! is drawn in its window's own pixels ([`dialog`](crate::dialog)).
//!
//! [`Event::CloseRequested`] closes nothing: the application answers with [`Cx::close_window`]
//! (or [`Cx::hide_window`]). [`App::window_closed`] tells of each window that went, and
//! [`App::last_window_closed`] decides what the last one means: the end, unless it is written
//! otherwise (an application in the tray goes on, and opens a window again when asked).
//! A worker's message goes to the application ([`Proxy::send`]) or to one window
//! ([`Proxy::send_to`]), and is dropped when that one has closed. A window that cannot be opened
//! is an [`OpenError`] for the call that asked, and changes nothing else.
//!
//! While a person moves one window by its frame, Windows runs a loop of its own, in which winit's
//! deadlines do not come. With other windows open the host keeps them going by a system timer; a
//! window alone waits, as before. The GTK hosts (`run_gtk`, `run_gtk_native`) keep to one window.
//!
//! Deliberately not here: tabs, and a tab torn into a window (the application moves its own
//! state and opens a window for it); the Linux
//! shadow without the feature `host-shadow` (above; an application that draws its own window,
//! as mdview does, wires [`shadow`](crate::shadow) itself); a client margin around native
//! children; an accessibility adapter on Linux, which would have to add the margin to the
//! content's bounds; a backdrop off Windows (above); the settings file the window's place is
//! kept in between runs (the host says when the window moved, [`Event::Moved`], and puts a
//! saved place back, [`Cx::restore_place`]; [`window_state::Saver`](crate::window_state::Saver)
//! waits and captures; the key and the file are the application's); a menu
//! bar, a tray, a file drop, touch, pinch and pen, and key releases, none of which is reduced
//! to an [`Event`] (an application that needs one reads winit's own in [`App::raw`]); a GPU.
//! Tested: everything pure (the damage's pieces and their device rectangles, the deadlines, the
//! named timers, the covered, minimized and application-hidden window, the click count, the
//! reduction of events, the shadow's route and its content and surface coordinates) in
//! `host_tests.rs`, `timers_tests.rs` and `host/margin_tests.rs`; the window parts by the
//! examples `host` and `host_regions`, compiled and run headless for a few seconds on Windows,
//! not seen by a person; the Linux shadow by the example `host` in a headless nested KWin
//! (`kwin_wayland --virtual`), both routes, not seen by a person; macOS only compiled.
//!
//! **Presents.** After every frame the host tells the application how the present went:
//! [`App::presented`] gets a [`Presented`] (the frame's number, success or the failure's text,
//! the Windows reveal's result), [`Cx::last_present`] reads the same value, and
//! [`Cx::next_frame`] gives the number of the frame a redraw asked for now will be drawn in. A
//! frame with nothing to present says so. Input timestamps from the system's queue are not
//! reported (see `docs/features/host-present-result.md`).
//!
//! The parts: `cx` (what the application may ask), `input` (winit's input reduced), `frame`
//! (the damage, the deadlines, the present), `windows` (keys, places, errors), `desk` (which
//! windows are open and who owns whom), `pane` (one window and its making), `margin` (the Linux shadow, content and surface), `presents` (the frame counter and the report),
//! `timers` (the named timers), `layers` (the composition layers, with the feature), `run` and
//! `turn` (one window's work) and `handler` (the loop).

use std::time::Instant;

use winit::event_loop::EventLoopProxy;

use crate::corners::Corners;
use crate::gfx::{Painter, Rect};
use crate::keys::{KeyName, Mods};
use crate::textfield::Preedit;

mod child_focus;
pub mod child_window;
mod children;
mod cover;
mod cx;
mod cx_windows;
mod desk;
mod file_drop;
mod frame;
#[cfg(all(target_os = "linux", feature = "host-gtk"))]
mod gtk_loop;
mod handler;
mod ime;
mod input;
#[cfg(feature = "layers")]
pub mod layers;
mod margin;
mod native_menu;
mod pane;
mod presents;
mod raw_cursor;
mod resize;
mod run;
mod strip;
#[cfg(all(test, windows))]
mod test_desktop;
mod timers;
mod turn;
mod windows;

pub use file_drop::FileDrop;
pub(crate) use timers::NamedTimers;

pub use cx::Cx;
pub use handler::run;
#[cfg(all(target_os = "linux", feature = "host-gtk"))]
pub use handler::run_gtk;
#[cfg(all(target_os = "linux", feature = "host-gtk"))]
pub use handler::run_gtk_native;
#[cfg(feature = "layers")]
pub use layers::{LayerCapabilities, LayerError, LayerFrame, LayerId, LayerPixels, LayerTarget};
pub use presents::Presented;
pub use windows::{OpenAt, OpenError, WindowKey};

/// One notch of a mouse wheel, in logical px: what a wheel that reports lines (winit's
/// `LineDelta`) moves per line. mdview counts a notch as this much too.
pub const WHEEL_LINE: f32 = 48.0;

// ---- events ----------------------------------------------------------------------------------

/// A mouse button. Buttons beyond these five are not reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

/// A key pressed (or repeated while held).
#[derive(Clone, Debug, PartialEq)]
pub struct KeyPress {
    /// The key as shortcuts name it ([`keys::key_name`](crate::keys::key_name)); `None` for a key
    /// the shortcut strings have no name for (a modifier alone, a media key).
    pub name: Option<KeyName>,
    /// The modifiers held.
    pub mods: Mods,
    /// The text the key typed, as winit gives it (control characters included: a caller that
    /// edits passes it to [`TextField::handle_key`](crate::textfield::TextField::handle_key),
    /// which drops them).
    pub text: Option<String>,
    /// True when the key is held and the system repeats it.
    pub repeat: bool,
}

/// What happened to the window, in the toolkit's terms. Positions and sizes are logical px;
/// a pointer's position is from the top-left of the window's client area, except
/// [`Moved`](Event::Moved), whose position is the window's own on the desktop.
///
/// The enum is `non_exhaustive`: a `match` on it needs a `_` arm, so a variant added later (or
/// one that only a feature brings) breaks no application.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Event {
    /// The pointer moved to `(x, y)`. Sent on the resize band too, where a press resizes.
    PointerMove { x: f32, y: f32 },
    /// The pointer left the window.
    PointerLeave,
    /// A button went down at `(x, y)`. `clicks` is 1, then 2 for a double click and 3 for a
    /// triple, counted while the presses of one button come within the system's double-click
    /// time and its double-click rectangle (`SM_CXDOUBLECLK` by `SM_CYDOUBLECLK` device px on
    /// Windows, centred on the press before). It stops at 3: a fourth press in the same run is
    /// 3 again. Not sent for a press on the resize band of a restored window, which resizes it.
    Press {
        x: f32,
        y: f32,
        button: Button,
        clicks: u32,
    },
    /// A button went up at `(x, y)`.
    Release { x: f32, y: f32, button: Button },
    /// The wheel or a touchpad moved the view: `dx` across, `dy` down, logical px, positive when
    /// the content should move right or down (winit's sign: a wheel turned away from the user,
    /// to scroll up, gives a positive `dy`). A vertical wheel with Shift held arrives as `dx`.
    /// `precise` is true for a touchpad's movement and false for a wheel's whole notches
    /// ([`WHEEL_LINE`] each): pixel deltas, and on Windows line deltas that are not a whole
    /// number of lines (a precision touchpad reports fractions of a line).
    Wheel { dx: f32, dy: f32, precise: bool },
    /// A key went down.
    Key(KeyPress),
    /// The keyboard's context-menu key (the Menu or Apps key, Windows' `VK_APPS`) went down:
    /// open the focused thing's context menu as for Shift+F10, at the caret or the focused row.
    /// `mods` are the modifiers held and `repeat` is true for an auto-repeat of a held key,
    /// as in [`KeyPress`]. Sent instead of an [`Event::Key`] with no name, which is what this
    /// key was before and what every other key without a [`KeyName`](crate::keys::KeyName)
    /// still is. Many keyboards have none, and macOS has no such key, so an application keeps
    /// Shift+F10 working too. See [`keys::is_menu_key`](crate::keys::is_menu_key) for
    /// applications that read winit events themselves.
    MenuKey { mods: Mods, repeat: bool },
    /// Text an input method committed (an accent typed with a dead key, Chinese or Japanese
    /// input). For focus and candidate placement use [`Cx::set_ime_focus`]. Without opting in,
    /// input methods keep their old default (allowed on macOS only).
    Text(String),
    /// What an input method is composing, `None` when it stopped.
    Preedit(Option<Preedit>),
    /// The input method started accepting composition input. Sent only after opting in with
    /// [`Cx::set_ime_focus`]. On Windows this marks the start of a composition, not merely
    /// that the window allows one.
    ImeEnabled,
    /// The input method stopped. Discard any preedit left on screen without inserting it.
    /// Sent only after opting in with [`Cx::set_ime_focus`].
    ImeDisabled,
    /// The modifiers held changed ([`Cx::mods`] has them too).
    Modifiers(Mods),
    /// The window got (`true`) or lost the keyboard. With native children managed by the host,
    /// this is for the whole window; a move of focus within it is [`Self::ChildFocus`].
    Focus(bool),
    /// A registered native child got keyboard focus, or no registered child now has it.
    /// An internal move does not unfocus the main window's appearance or cancel held presses.
    ChildFocus(Option<child_window::Id>),
    /// The window lost the keyboard with `button` still held since its [`Press`](Event::Press):
    /// the press is gone, and no [`Release`](Event::Release) is coming for it. Sent right after
    /// [`Focus(false)`](Event::Focus), once for each button held (left, right, middle, back,
    /// forward). winit 0.30 on Windows sends no release when Alt+Tab, a dialog or another
    /// window takes the mouse in the middle of a press, so a widget left holding a drag would
    /// follow the pointer when it comes back with no button down, or act on the next release.
    ///
    /// Answer it, `Focus(false)` and [`Scale`](Event::Scale) in one function that lets go of
    /// every press the application holds: [`press::is_lost`](crate::press::is_lost) says when,
    /// [`press::let_go_all`](crate::press::let_go_all) calls the widgets, and
    /// [`press::Armed`](crate::press::Armed) holds the press of buttons hit-tested by hand.
    /// Each widget's own call is its `cancel` (or `let_go`): [`textfield::FieldInput::cancel`](crate::textfield::FieldInput::cancel),
    /// [`palette::Palette::cancel`](crate::palette::Palette::cancel),
    /// [`settings::Form::cancel`](crate::settings::Form::cancel), and the others that hold a
    /// press. Each drops the press without acting on what is under the pointer, which a
    /// release would do. A release that does come later anyway is still sent, as winit sends
    /// it; a widget that has let go ignores it.
    /// On macOS a native context menu can consume the mouse-up in its own tracking loop.
    /// The host also sends this event for each held press when the menu callback returns.
    ///
    /// An application whose `match` has a `_` arm and ignores it behaves as before.
    PressLost { button: Button },
    /// The scale changed: a monitor of another density, or the system's setting. The whole
    /// window is redrawn after it.
    Scale(f32),
    /// The window's size changed, logical px. The whole window is redrawn after it.
    Resize { w: f32, h: f32 },
    /// The window was moved: `(x, y)` is where its top-left corner is now on the desktop, in
    /// logical px (winit's outer position, in physical screen px, divided by the window's
    /// scale; the origin is the desktop's, so a window on a monitor to the left of or above the
    /// primary one has negative numbers). It is the corner that
    /// [`window_state::capture`](crate::window_state::capture) measures from: under a
    /// client-drawn shadow on Linux, the surface's, not the content's.
    ///
    /// It is the moment to note that the window's place changed
    /// ([`window_state::Saver::changed`](crate::window_state::Saver::changed)), and comes many
    /// times during a drag by the title row. A maximize and a restore come as a
    /// [`Resize`](Event::Resize), usually with a `Moved` beside it. Nothing is redrawn for it.
    /// Not sent while the window is minimized (Windows parks a minimized window far off the
    /// screen and says it moved there), and never on Wayland, where a window is not told where
    /// it is.
    ///
    /// An application whose `match` has a `_` arm compiles as before, and that arm now runs on
    /// every move: one that does work there (a redraw, a log line) does it on each move too.
    Moved { x: f32, y: f32 },
    /// The system's light or dark mode changed.
    Theme { dark: bool },
    /// High contrast was switched on (`true`) or off, or the contrast theme's colours changed
    /// with it still on (`true` again: one contrast theme for another, or its colours arriving
    /// after the switch): the application makes its tokens again ([`tokens`](crate::tokens)). The host has already turned the backdrop off or on by it
    /// and redraws everything. Windows only: there the host watches the contrast itself
    /// ([`platform::watch_contrast`](crate::platform::watch_contrast), whose one wake it takes,
    /// so an application of the host does not call it) and reads it again on a change of theme
    /// and when the window gains the keyboard. Elsewhere it is never sent: the portal read can
    /// wait half a second, so the application reads
    /// [`platform::system_high_contrast`](crate::platform::system_high_contrast) itself, off the
    /// loop's thread.
    Contrast(bool),
    /// The time asked for by [`Cx::wake_at`] came; the instant is now. Ask again for a later
    /// one. A named timer set with [`Cx::timer_at`] comes to
    /// [`App::timer_fired`](App::timer_fired) instead, with its name.
    Wake(Instant),
    /// The window's close button of the system, Alt+F4 or the taskbar asked to close. The
    /// window stays open unless the application calls [`Cx::close_window`] or [`Cx::exit`]. A
    /// plain Escape in a window that closes on it ([`Config::escape_closes`]) comes as this too.
    CloseRequested,
    /// A file dragged from the system (Explorer, Finder, a file manager) came over the window.
    /// When several are dragged together each comes in an event of its own, one after the
    /// other. There is no position: winit does not give one, and on Windows the system runs its
    /// own loop during the drag, so no [`PointerMove`](Event::PointerMove) comes either; the
    /// whole window is the target. [`dnd::FileHover`](crate::dnd::FileHover) keeps the set.
    FileHovered(std::path::PathBuf),
    /// The files hovered over the window left it without being dropped (or the drag was
    /// cancelled). Sent once however many were hovered. Not sent after a drop.
    FileHoverCancelled,
    /// A drop of files, together, with where it landed (only with
    /// [`Config::file_drop_points`]; then it is sent instead of the [`FileDropped`](Event::FileDropped)
    /// events). One event for each drop, sent when the loop turn that brought the files ends.
    FilesDropped(FileDrop),
    /// A file was dropped on the window: one event for each file of the drop, in the order the
    /// system gives them, and no cancel after them. Nothing marks the last one; an application
    /// that wants the files together takes them on its next [`Wake`](Event::Wake) or frame.
    FileDropped(std::path::PathBuf),
    /// An assistive technology asked for an action (features `host` and `a11y`; only Windows
    /// has an adapter that sends any).
    #[cfg(feature = "a11y")]
    Action(accesskit::ActionRequest),
    /// The system's side of the composition layers was dropped (feature `layers`): the
    /// graphics device was lost, a call on it failed (in a frame's layer work or in
    /// [`Cx::remove_layer`]), or the application asked
    /// ([`Cx::rebuild_layers`]; on Linux, where nothing of the system's can be lost, only
    /// then: every [`LayerPixels`] handed out before names nothing afterwards). Every [`LayerTarget`] handed out before is dead when the
    /// handler of this event returns (the host keeps what they point at alive until then): let go of
    /// what was attached, ask [`Cx::layer_target`] for each layer again and attach again. The
    /// layers keep their ids and their slots, and the whole window is drawn after this. When
    /// the devices could not be made again `layer_target` answers
    /// [`LayerError::Failed`]; [`Cx::rebuild_layers`] tries once more.
    #[cfg(feature = "layers")]
    LayersRebuilt,
    /// A press on a layer's open content (feature `layers`; sent on macOS only): the button
    /// went down at `(x, y)` (logical px) where nothing of the toolkit's lies over the layer,
    /// and AppKit sent the press to the content (the page), not to the host. It is the
    /// toolkit's cue for what it does on a press outside a popup: close a menu, a dropdown or a
    /// tooltip that lies beside the slot. Nothing else is sent for the press (no `Press`, no
    /// `Release`), and the content has it whatever the application does: the event tells, it
    /// does not ask. It arrives just after AppKit handed the press to the content (the host is
    /// woken for it), with the layer as the host knows it then; a press on a layer removed in
    /// between is not told.
    ///
    /// Windows sends none: there every press in the window is an [`Event::Press`] and the
    /// application forwards it to the content itself (a WebView2 composition controller's
    /// `SendMouseInput`), so it hears every press already.
    #[cfg(feature = "layers")]
    LayerPress {
        layer: LayerId,
        x: f32,
        y: f32,
        button: Button,
    },
}

// ---- the application -------------------------------------------------------------------------

/// What an application gives the host. The host calls these on the loop's thread, one at a
/// time; each gets a [`Cx`] to ask the host for things.
pub trait App: 'static {
    /// A message from a worker thread, sent with [`Proxy::send`].
    type Message: Send + 'static;

    /// The first window exists (hidden, before its first frame): a place to start workers with
    /// [`Cx::proxy`], ask for a backdrop, read the scale. Nothing by default.
    fn start(&mut self, cx: &mut Cx<'_, Self::Message>) {
        let _ = cx;
    }

    /// Something happened. The application updates its models and asks for a redraw of what
    /// changed.
    fn event(&mut self, cx: &mut Cx<'_, Self::Message>, event: Event);

    /// Draws the frame's damage: `damage` (logical px) is the rectangle that must be painted,
    /// every pixel of it (the bitmap holds the last frame there, the background included), and
    /// the painter is clipped to it. Drawing outside it is cut off. A redraw asked for here
    /// comes in the next frame.
    ///
    /// When [`damage_regions`](Self::damage_regions) answers true this is called once per
    /// damage rectangle, each call given that rectangle; otherwise once, with the one rectangle
    /// holding them all.
    ///
    /// **Ask for every animated value on every frame, whatever the damage** (or name it with
    /// [`Animator::keep`](crate::anim::Animator::keep)): the animator's frame ends after every
    /// draw, partial ones included, and forgets the names a frame did not ask for. A value not
    /// asked for in a frame that drew only a caret starts afresh, and a blink that is not asked
    /// for stops. The simplest way is to draw the whole window every time and let the clip cut
    /// it to the damage.
    fn draw(&mut self, cx: &mut Cx<'_, Self::Message>, p: &mut Painter, damage: Rect);

    /// A worker's message arrived. Nothing by default.
    fn message(&mut self, cx: &mut Cx<'_, Self::Message>, message: Self::Message) {
        let _ = (cx, message);
    }

    /// The named timer `name`, set with [`Cx::timer_at`], came due. It is gone: ask for another
    /// with [`Cx::timer_at`] for a repeating timer. The turn's due names were taken as a
    /// snapshot when it began (earliest first, set order at one instant), and each fires only
    /// while it is still waiting and still due: cancelling or moving a sibling here is obeyed.
    /// A timer set here, even at [`Cx::now`], waits for the next turn. Nothing by default.
    fn timer_fired(&mut self, cx: &mut Cx<'_, Self::Message>, name: &str) {
        let _ = (cx, name);
    }

    /// A frame's present ended: the host handed the frame's pixels to the window (or had none
    /// to hand) and says how it went, as [`Presented`]. Called on the loop's thread after every
    /// frame the host counts, once the draw and the present are over, so it is the place to
    /// start a wait that must begin only when a change is on screen: ask
    /// [`Cx::next_frame`] when asking for the redraw, and start the wait on the report whose
    /// `frame` is at least that number, `ok` is true and `on_screen` is true. A failed or empty
    /// report means the change is not shown yet: ask for the redraw again. The report is also
    /// kept for [`Cx::last_present`]. A redraw asked for here comes in the next frame. Nothing
    /// by default, and a window whose application leaves it alone behaves as before.
    fn presented(&mut self, cx: &mut Cx<'_, Self::Message>, report: &Presented) {
        let _ = (cx, report);
    }

    /// The window `key` has closed: by [`Cx::close_window`], with its owner, or because the system
    /// took it. Told once for each, with the `Cx` of the oldest open window, or of none
    /// ([`WindowKey::NONE`]). The place to drop what the application kept for it. Not told when
    /// the application ends ([`Cx::exit`]). Nothing by default.
    fn window_closed(&mut self, cx: &mut Cx<'_, Self::Message>, key: WindowKey) {
        let _ = (cx, key);
    }

    /// No window is open any more, after the last [`window_closed`](Self::window_closed). Ends
    /// the application by default. One that goes on without a window (a tray icon) writes this
    /// to do nothing: messages still come, with a `Cx` whose window is [`WindowKey::NONE`], and
    /// [`Cx::open_window`] works from them. A timer set here ([`Cx::timer_at`]) runs too.
    fn last_window_closed(&mut self, cx: &mut Cx<'_, Self::Message>) {
        cx.exit();
    }

    /// Whether [`draw`](Self::draw) wants one call per damage rectangle instead of one call for
    /// the rectangle holding them all. False by default, which draws once with the union and is
    /// what every application did before this existed; the host then pays one rectangle and no
    /// allocation for the damage, as before.
    ///
    /// When true, a frame with two far-apart rectangles (a blinking caret and a scrolling list)
    /// makes two `draw` calls, each given one rectangle and clipped to it, and presents the two
    /// rectangles with `present_with_damage`: the gap between them is neither drawn nor sent to
    /// the window. Overlapping rectangles are joined, so the pieces are disjoint in logical px;
    /// at a fractional scale the outward rounding can still make two neighbours share one
    /// device column, which is copied twice (the same pixels). At most sixteen pieces are kept;
    /// beyond that the union is drawn as one rectangle, so a long-hidden window cannot grow the
    /// list without bound. Drawing the whole scene in every call is correct (the clip cuts it);
    /// draw only the rectangle to save the work. Read once before [`App::start`](Self::start),
    /// not per frame.
    fn damage_regions(&self) -> bool {
        false
    }

    /// Adds the window's accessibility nodes to `tree` and answers the node that has the
    /// keyboard ([`a11y::Tree::root`](crate::a11y::Tree::root) when nothing has it). Feature
    /// `a11y`. The host has begun `tree` and ends it after this call
    /// ([`a11y::Tree::end`](crate::a11y::Tree::end)): add the root, under
    /// [`tree.root()`](crate::a11y::Tree::root), and every node it reaches, all of them each time.
    /// Made with [`a11y::window`](crate::a11y::window) and [`Cx::scale`], the root's transform
    /// makes the bounds of everything under it logical px; a root without it needs bounds in
    /// device px ([`access_rect`]). By default the root with the window's title and nothing in
    /// it. Asked for on Windows only, where the adapter serves it, and only once an assistive
    /// technology has asked: from then on, for the life of the window, after every call that
    /// changed something, as Windows' adapter does not go back to idle (see the module's
    /// "Accessibility"). It is called inside the adapter's update: build nodes only, and do not
    /// act on the window from here (minimize, drag, focus, close), which would re-enter it.
    #[cfg(feature = "a11y")]
    fn accessibility(
        &mut self,
        cx: &mut Cx<'_, Self::Message>,
        tree: &mut crate::a11y::Tree,
    ) -> accesskit::NodeId {
        let root = tree.root();
        tree.add(
            root,
            crate::a11y::window(cx.title(), cx.scale(), Vec::new()),
        );
        root
    }

    /// Every winit event of the window, before the host reduces it to an [`Event`], for what
    /// the host does not reduce: touch and pen, key releases, a file dropped. Nothing by
    /// default. The host still does its own work with the event afterwards (a press on the
    /// resize band still resizes), so an application that acts on one here leaves its
    /// [`Event`] alone. Touch is not mapped to the pointer by the host: whether Windows also
    /// sends the mouse messages it promotes from touch to a winit window has not been tried.
    fn raw(&mut self, cx: &mut Cx<'_, Self::Message>, event: &winit::event::WindowEvent) {
        let _ = (cx, event);
    }
}

/// A rectangle in logical px as AccessKit's bounds: device px of the client area. A scale that
/// is not a positive number counts as 1.
#[cfg(feature = "a11y")]
pub fn access_rect(r: Rect, scale: f32) -> accesskit::Rect {
    let s = f64::from(input::clean_scale(f64::from(scale)));
    accesskit::Rect {
        x0: f64::from(r.x) * s,
        y0: f64::from(r.y) * s,
        x1: f64::from(r.x + r.w) * s,
        y1: f64::from(r.y + r.h) * s,
    }
}

// ---- the config ------------------------------------------------------------------------------

/// How the window is made. Built with [`Config::new`] and the builder methods; every one has a
/// default.
#[derive(Clone, Debug)]
pub struct Config {
    title: String,
    size: (f32, f32),
    min_size: (f32, f32),
    app_id: String,
    icon_png: Option<&'static [u8]>,
    dark: bool,
    /// [`Config::dark`] was called: the mode is the application's choice, kept through the
    /// system's settings changes.
    dark_pinned: bool,
    corners: Corners,
    fonts: Option<mdshared_text::FixedFonts>,
    native_children: bool,
    release_when_hidden: bool,
    background: bool,
    winit_drop_target: bool,
    file_drop_points: bool,
    /// [`Config::app_id`] was called; else a later window takes the first one's.
    app_id_given: bool,
    owner: Option<WindowKey>,
    modal: bool,
    resizable: bool,
    activate: bool,
    escape_closes: Option<bool>,
    open_at: Option<OpenAt>,
    window_icon: Option<&'static [u8]>,
    #[cfg(feature = "layers")]
    layers: bool,
    #[cfg(feature = "layers")]
    layers_software: bool,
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

    /// The smallest it may be made, logical px. Not a positive number: the default.
    pub fn min_size(mut self, w: f32, h: f32) -> Config {
        self.min_size = (positive(w, 520.0), positive(h, 360.0));
        self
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
    /// taking the keyboard, and takes it from a press as any other. Not
    /// [`background`](Self::background), which keeps the window from ever taking it.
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
    pub fn window_icon(mut self, png: &'static [u8]) -> Config {
        self.window_icon = Some(png);
        self
    }

    /// Whether a plain Escape asks the window to close.
    fn escape(&self) -> bool {
        self.escape_closes
            .unwrap_or(self.modal && self.owner.is_some())
    }

    /// Fills in what a window opened from another one takes from it when it is not said: the
    /// app id, the fonts, the dark mode as it is now (`dark`) and the background mode.
    fn inherit(&mut self, from: &Config, dark: bool) {
        if !self.app_id_given {
            self.app_id = from.app_id.clone();
        }
        if !self.dark_pinned {
            self.dark = dark;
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
fn env_says_background(value: Option<&std::ffi::OsStr>) -> bool {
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
fn gfx_for(config: &Config) -> crate::gfx::Gfx {
    match &config.fonts {
        Some(fonts) => crate::gfx::Gfx::with_fonts(fonts),
        None => crate::gfx::Gfx::new(),
    }
}

fn positive(v: f32, default: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { default }
}

// ---- the proxy -------------------------------------------------------------------------------

/// What reaches the loop from outside it.
enum Wake<M> {
    Message(M),
    /// For one window.
    MessageTo(WindowKey, M),
    /// AppKit or GTK changed the native focus owner within the host's window.
    #[cfg(any(target_os = "macos", all(target_os = "linux", feature = "host-gtk")))]
    ChildFocus,
    /// A press on a layer's open content, seen before AppKit sent it there (macOS).
    #[cfg(all(feature = "layers", target_os = "macos"))]
    LayerPress(crate::platform::layers::ContentPress),
    /// The contrast watch saw high contrast switch, or its colours change (Windows).
    Contrast,
    /// Nothing to do: sent by the host to itself so that winit turns its loop once more and
    /// hands over the events it kept back while a frame was drawn (see `run.rs`, the redraw), and
    /// by a system timer for the next deadline while a window is being moved (`handler.rs`).
    #[cfg(windows)]
    Turn,
    /// A held layer frame's time limit came ([`Cx::hold_layers`]): sent from a system timer,
    /// which the system's modal loops (a border drag) dispatch too.
    #[cfg(all(feature = "layers", windows))]
    LayersDue,
    /// The system's wish for less motion changed while the window had the keyboard (Windows'
    /// "Animation effects", Linux's portal).
    Motion,
    /// A layer's content has a new frame to present (Linux's pixel route).
    #[cfg(all(feature = "layers", target_os = "linux"))]
    Layers,
    /// An assistive technology arrived while the tree was not kept up to date: it was served
    /// the last one, and the nodes are asked for again.
    #[cfg(all(feature = "a11y", windows))]
    Refresh(WindowKey),
    #[cfg(all(feature = "a11y", windows))]
    Access(accesskit_winit::Event),
}

#[cfg(all(feature = "a11y", windows))]
impl<M> From<accesskit_winit::Event> for Wake<M> {
    fn from(e: accesskit_winit::Event) -> Wake<M> {
        Wake::Access(e)
    }
}

/// Sends messages to the application from any thread: a worker's replies. Clone it freely.
pub struct Proxy<M: 'static>(EventLoopProxy<Wake<M>>);

impl<M: 'static> Clone for Proxy<M> {
    fn clone(&self) -> Proxy<M> {
        Proxy(self.0.clone())
    }
}

impl<M: 'static> Proxy<M> {
    /// Hands `message` to the loop, which passes it to [`App::message`] and wakes if it was
    /// waiting. The `Cx` is the oldest open window's: the first one's for as long as it is open. False when the loop has ended (the window closed): a worker stops then.
    ///
    /// After [`Cx::exit`] the loop is winding down: a message sent then may still answer true,
    /// but it is dropped, not delivered. A worker that must know its last message arrived has
    /// the application say so before it calls `exit`.
    pub fn send(&self, message: M) -> bool {
        self.0.send_event(Wake::Message(message)).is_ok()
    }

    /// Hands `message` to the window `window`: [`App::message`] is called with that window's `Cx`.
    /// It is dropped when the window has closed before it arrives, so a worker may go on sending
    /// without knowing. False only when the loop has ended.
    pub fn send_to(&self, window: WindowKey, message: M) -> bool {
        self.0.send_event(Wake::MessageTo(window, message)).is_ok()
    }
}

#[cfg(test)]
#[path = "host_tests.rs"]
mod tests;

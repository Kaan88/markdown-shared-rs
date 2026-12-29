//! The loop: winit's `ApplicationHandler` for all windows. It gives each event to its window's
//! [`Turn`], and after every call settles what the calls asked of the host as a whole
//! ([`Host::settle`]): windows made in it get their first frame, windows asked to close are
//! closed and the application is told, owners are blocked and freed. Before it waits, it asks
//! every window when it must be woken next and waits for the earliest.
//!
//! With one window this is the loop the host always had: `settle` finds nothing to do, and the
//! one window's deadline is the earliest.

use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId;

use super::config::Inherited;
use super::desk::{Away, Desk, earliest};
use super::pane::{self, Fonts, Opening, Pane};
use super::run::Turn;
use super::turn::Worked;
use super::windows::{OpenError, WindowKey};
use super::{App, Config, Proxy, Wake};
use crate::platform;

pub(super) struct Host<A: App> {
    app: A,
    /// The first window's, until it is made.
    config: Option<Config>,
    proxy: Proxy<A::Message>,
    fonts: Fonts,
    desk: Desk,
    /// The first window was made: from here on the application is there to be told things.
    started: bool,
    /// The deadline given to winit, for the GLib loop that waits outside it.
    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) next_deadline: Option<Instant>,
    /// This pump delivered events or ran host work that may have touched the X11 connection.
    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) gtk_pump_work: bool,
}

/// Opens the window `config` describes and runs `app` in it until it calls [`Cx::exit`]. Call it
/// on the main thread (macOS requires it), once per process. Fails when winit cannot make its
/// event loop or the loop ends with an error. Further windows are opened in the same loop
/// ([`Cx::open_window`](super::Cx::open_window)).
///
/// [`Cx::exit`]: super::Cx::exit
pub fn run<A: App>(config: Config, app: A) -> Result<(), winit::error::EventLoopError> {
    #[allow(unused_mut)]
    let mut builder = EventLoop::<Wake<A::Message>>::with_user_event();
    // In the background the application is not brought forward at launch (winit's default
    // activates it over every other one).
    #[cfg(target_os = "macos")]
    if config.background {
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        builder.with_activate_ignoring_other_apps(false);
    }
    let event_loop = builder.build()?;
    let mut host = make_host(&event_loop, config, app);
    event_loop.run_app(&mut host)
}

/// Runs an X11 host and GTK3 together on the main thread, including when X11 is provided by
/// XWayland. GTK is ready before [`App::start`]. A GTK callback can post an application message
/// through [`Cx::proxy`] while the host is idle. Call this once per process, with the feature
/// `host-gtk` on Linux. Returns an error if winit or GTK cannot start on X11 or winit reports
/// a failed exit. Before GTK starts, a set `GDK_BACKEND` must allow `x11` or `*`.
/// Use [`run`] for the usual host, including native Wayland. This host has one window:
/// [`Cx::open_window`](super::Cx::open_window) answers [`OpenError::OneWindow`].
///
/// Xlib has one error handler per process, and winit's replaces GDK's. An X error raised on
/// GTK's own connection (for example WebKitGTK's `glXDestroyWindow` on a window already gone)
/// would be kept by winit and make it panic at its next check of its own requests. So before
/// [`App::start`] this registers, once per process, a winit Xlib error hook that drops the
/// errors whose display is GDK's X11 display; errors on winit's own display still reach winit,
/// and GDK's error traps keep working. An application needs no hook of its own for this.
///
/// [`Cx::proxy`]: super::Cx::proxy
#[cfg(all(target_os = "linux", feature = "host-gtk"))]
pub fn run_gtk<A: App>(config: Config, app: A) -> Result<(), Box<dyn std::error::Error>> {
    use winit::platform::x11::EventLoopBuilderExtX11;

    let mut event_loop = EventLoop::<Wake<A::Message>>::with_user_event()
        .with_x11()
        .build()?;
    super::gtk_loop::init()?;
    // Before any GTK child exists: X errors on GTK's connection must not reach winit, which
    // would panic at its next error check (see the doc above).
    crate::platform::child_window::keep_gtk_errors_from_winit(&event_loop);
    let mut host = make_host(&event_loop, config, app);
    host.desk.gtk = true;
    host.desk.one_window = true;
    super::gtk_loop::run(&mut event_loop, &mut host)?;
    Ok(())
}

/// Runs the host and GTK3 together on the main thread, each on the window system it picks for
/// itself: native Wayland where the session has it (winit's choice; GDK's, as `GDK_BACKEND`
/// allows), else X11. For an application whose GTK content is not a window of the host's but
/// is drawn off screen, such as a WebKitGTK view whose frames are handed to a composition
/// layer ([`LayerTarget::pixels`](super::LayerTarget::pixels), feature `layers`): GTK's main
/// context then runs while the host waits, as with [`run_gtk`]. Call it once per process, on
/// Linux with the feature `host-gtk`. Returns an error when winit or GTK cannot start. One
/// window, as with [`run_gtk`].
///
/// No X11 children: the two toolkits may be on different window systems, so use [`run_gtk`]
/// for [`Cx::register_x11_child`](super::Cx::register_x11_child) (its focus tracking is not
/// set up here). Nothing is done about Xlib's error handler either: GTK's windows are not the
/// host's children here, so an X error on GTK's connection is GDK's own.
#[cfg(all(target_os = "linux", feature = "host-gtk"))]
pub fn run_gtk_native<A: App>(config: Config, app: A) -> Result<(), Box<dyn std::error::Error>> {
    let mut event_loop = EventLoop::<Wake<A::Message>>::with_user_event().build()?;
    super::gtk_loop::init_native()?;
    let mut host = make_host(&event_loop, config, app);
    host.desk.one_window = true;
    super::gtk_loop::run(&mut event_loop, &mut host)?;
    Ok(())
}

pub(super) fn make_host<A: App>(
    event_loop: &EventLoop<Wake<A::Message>>,
    config: Config,
    app: A,
) -> Host<A> {
    event_loop.set_control_flow(ControlFlow::Wait);
    Host {
        desk: Desk::new(app.damage_regions()),

        app,
        config: Some(config),
        proxy: Proxy(event_loop.create_proxy()),
        fonts: Fonts::default(),
        started: false,
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        next_deadline: None,
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        gtk_pump_work: false,
    }
}

impl<A: App> Host<A> {
    /// Lets `f` work in the window `key`. `None` when it is not open.
    pub(super) fn with<R>(
        &mut self,
        el: &ActiveEventLoop,
        key: WindowKey,
        f: impl FnOnce(&mut Turn<'_, A>) -> R,
    ) -> Option<R> {
        let mut pane = self.desk.take(key)?;
        let r = f(&mut Turn {
            app: &mut self.app,
            proxy: &self.proxy,
            gfx: &mut self.fonts,
            desk: &mut self.desk,
            el: Some(el),
            pane: &mut pane,
        });
        self.desk.put(pane);
        Some(r)
    }

    /// Lets `f` work in every open window, oldest first.
    fn each(&mut self, el: &ActiveEventLoop, mut f: impl FnMut(&mut Turn<'_, A>)) {
        let keys: Vec<WindowKey> = self.desk.book.keys().collect();
        for key in keys {
            self.with(el, key, &mut f);
        }
    }

    /// Lets `f` work in the window that stands for the application: the oldest open one, or the
    /// stand-in when none is open. False when there is none to be had.
    fn with_app(&mut self, el: &ActiveEventLoop, f: impl FnOnce(&mut Turn<'_, A>)) -> bool {
        let key = match self.desk.book.app_key() {
            Some(key) => key,
            None => {
                if let Err(e) = stand_in(&mut self.desk, &mut self.fonts, el, &self.proxy) {
                    eprintln!("mdshared-ui host: no stand-in window: {e}");
                    return false;
                }
                WindowKey::NONE
            }
        };
        self.with(el, key, f).is_some()
    }

    /// The window an event of winit's is for.
    fn key_of(&self, id: WindowId) -> Option<WindowKey> {
        self.desk
            .panes()
            .find(|p| p.win.window.id() == id)
            .map(|p| p.st.key)
    }

    /// Does what the calls since the last time asked of the host as a whole, until nothing is
    /// left: each step can call the application, which can ask for more. Ends the loop when the
    /// application asked for that.
    fn settle(&mut self, el: &ActiveEventLoop) {
        while !self.desk.exit && self.settle_one(el) {}
        if self.desk.exit {
            el.exit();
            return;
        }
        if !std::mem::take(&mut self.desk.fonts_due) {
            return;
        }
        let desk = &self.desk;
        self.fonts.rest(
            // Caches go when a window asked for it and no window that draws with them is seen,
            // or when no window is left.
            |i| {
                let mut with = desk.panes().filter(|p| p.st.fonts == i).peekable();
                with.peek().is_none()
                    || !desk.fonts_in_sight(i) && with.any(|p| p.release.released())
            },
            |i| desk.panes().any(|p| p.st.fonts == i),
        );
    }

    /// One thing of [`settle`](Self::settle). False when nothing was left to do.
    fn settle_one(&mut self, el: &ActiveEventLoop) -> bool {
        let now = Instant::now();
        // A window reached from another one's call has its cursor, its show and its tree done.
        let visited = self.desk.panes().find(|p| p.visited).map(|p| p.st.key);
        if let Some(key) = visited {
            self.with(el, key, |t| {
                t.pane.visited = false;
                t.after();
            });
            return true;
        }
        if let Some(key) = self.desk.minimize.take() {
            self.with(el, key, |t| t.call(now, |_, cx| cx.minimize()));
            return true;
        }
        if let Some(key) = self.desk.book.next_closing() {
            self.close(el, key);
            return true;
        }
        if let Some(key) = self.desk.closed.pop_front() {
            if !self.with_app(el, |t| t.call(now, |app, cx| app.window_closed(cx, key))) {
                self.desk.exit = true;
            }
            return true;
        }
        if self.desk.book.len() > 0 {
            self.desk.told_empty = false;
        } else if self.started && !std::mem::replace(&mut self.desk.told_empty, true) {
            if !self.with_app(el, |t| t.call(now, |app, cx| app.last_window_closed(cx))) {
                self.desk.exit = true;
            }
            return true;
        }
        if let Some(key) = self.unlinked() {
            let (blocked, away) = (self.desk.book.blocked(key), self.desk.book.owner_away(key));
            self.with(el, key, |t| t.link(now, blocked, away));
            return true;
        }
        // Before a new window is shown, which has the keyboard from then on.
        if let Some(key) = self.desk.next.take() {
            let front = self.desk.book.front_of(key);
            self.with(el, front, |t| t.activate());
            return true;
        }
        let fresh = self.desk.panes().find(|p| p.fresh).map(|p| p.st.key);
        if let Some(key) = fresh {
            self.with(el, key, |t| t.first_show(now));
            return true;
        }
        if let Some(forward) = self.desk.forward.take() {
            // Its owners first, so that it does not come up over nothing; the modal window over
            // it, if there is one, is the one that is to be in front.
            let front = self.desk.book.front_of(forward.key);
            for k in self.desk.book.chain(front) {
                self.with(el, k, |t| t.bring_back(now, forward.show));
            }
            self.desk.raise = Some(front);
            return true;
        }
        // Now that those that go with their owners are on the screen again: one that is not
        // would have the keyboard unseen.
        if let Some(key) = self.desk.raise.take() {
            self.with(el, key, |t| t.activate());
            return true;
        }
        false
    }

    /// Notes in the book which windows are out of sight, and answers one whose blocking or whose
    /// owner's absence it has not been told of.
    fn unlinked(&mut self) -> Option<WindowKey> {
        // One window has no other to hang together with.
        if self.desk.book.len() < 2 && self.desk.panes().all(|p| !p.st.blocked) {
            return None;
        }
        self.note_away();
        let book = &self.desk.book;
        self.desk
            .panes()
            .find(|p| {
                book.blocked(p.st.key) != p.st.blocked || book.owner_away(p.st.key) != p.owner_away
            })
            .map(|p| p.st.key)
    }

    /// Writes into the book which windows are out of sight now.
    fn note_away(&mut self) {
        let away: Vec<(WindowKey, Away)> = self
            .desk
            .panes()
            .map(|p| {
                let away = if p.st.vis.app_hidden() {
                    Away::Hidden
                } else if p.st.vis.minimized() {
                    Away::Minimized
                } else {
                    Away::No
                };
                (p.st.key, away)
            })
            .collect();
        for (key, away) in away {
            self.desk.fonts_due |= self.desk.book.set_away(key, away);
        }
    }

    /// Closes the window `key` for good. The nearest owner that stays open is let go of first
    /// and given the keyboard if this window had it: with that owner still disabled when the
    /// window goes, the system would hand the keyboard to another application. The owner is not
    /// shown and not restored for it: an application may close a dialog to go into the tray.
    fn close(&mut self, el: &ActiveEventLoop, key: WindowKey) {
        let now = Instant::now();
        // As it is now: the call that asked for this may have hidden another dialog.
        self.note_away();
        let front = self.with(el, key, |t| t.in_front()).unwrap_or(false);
        // Not the direct owner alone: closed from the dialog over it, that one goes next, and no
        // longer has the keyboard to pass on.
        let heir = self.desk.book.heir(key);
        let pane = self.desk.part(key);
        self.desk.book.remove(key);
        if let Some(owner) = heir {
            let (blocked, away) = (
                self.desk.book.blocked(owner),
                self.desk.book.owner_away(owner),
            );
            // Another modal window over the owner is the one to go on in.
            let next = self.desk.book.front_of(owner);
            self.with(el, owner, |t| t.link(now, blocked, away));
            if front {
                self.with(el, next, |t| t.activate());
            }
        }
        if let Some(pane) = pane {
            self.leave(*pane);
        }
        #[cfg(windows)]
        if self.desk.book.len() < 2 {
            platform::owner::on_move(None);
        }
        self.desk.closed.push_back(key);
    }

    /// Lets go of a window's parts, those that draw into it before the window itself.
    fn leave(&mut self, mut pane: Pane) {
        self.desk.fonts_due = true;
        pane.st.children.cancel_covers();
        #[cfg(windows)]
        if let Some(h) = super::run::hwnd(&pane.win.window) {
            platform::hold_timer::forget(h);
        }
        #[cfg(all(feature = "layers", target_os = "macos"))]
        drop(pane.st.layer_input.take());
        #[cfg(feature = "layers")]
        drop(pane.st.layers.take());
        let pane::Win {
            window,
            surface,
            bmp: _,
            shadow: _,
            #[cfg(all(feature = "a11y", windows))]
            adapter,
        } = pane.win;
        #[cfg(all(feature = "a11y", windows))]
        self.desk.leaving.push(super::desk::Leaving {
            id: window.id(),
            _adapter: adapter,
            gone: false,
        });
        drop(surface);
        drop(window);
    }

    /// The end of a loop turn for every window: its due work, then what that asked for, then its
    /// frames; the instant of the earliest wake-up.
    fn end_turn(&mut self, el: &ActiveEventLoop) -> (Option<Instant>, Worked) {
        let now = Instant::now();
        let mut worked = Worked::default();
        let mut keys: Vec<WindowKey> = self.desk.book.keys().collect();
        if self.desk.stand_in().is_some() {
            keys.push(WindowKey::NONE);
        }
        for key in keys {
            if self.desk.exit {
                break;
            }
            if let Some(w) = self.with(el, key, |t| t.work(now)) {
                worked.shown |= w.shown;
                worked.timers |= w.timers;
            }
        }
        self.settle(el);
        if self.desk.exit {
            return (None, worked);
        }
        let mut next = Vec::with_capacity(self.desk.book.len() + 1);
        self.each(el, |t| next.push(t.before_wait()));
        if self.desk.stand_in().is_some() {
            next.extend(self.with(el, WindowKey::NONE, |t| t.before_wait()));
        }
        (earliest(next), worked)
    }

    /// While a person moves or resizes one window by its frame, the system runs a loop of its
    /// own: events still come, the loop's end and its deadlines do not. A window alone waits, as
    /// it always did; with others open they go on, by ending the turn here and by a system timer
    /// for the next deadline. The move's beginning wakes the loop (`platform::owner::on_move`), so
    /// they go on too while the person holds the frame still.
    #[cfg(windows)]
    fn keep_turning(&mut self, el: &ActiveEventLoop) {
        if self.desk.exit || self.desk.book.len() < 2 || !platform::owner::in_move_loop() {
            return;
        }
        let (next, _) = self.end_turn(el);
        let Some(h) = self
            .desk
            .panes()
            .find_map(|p| super::run::hwnd(&p.win.window))
        else {
            return;
        };
        if let Some(at) = next {
            let proxy = self.proxy.0.clone();
            platform::hold_timer::arm_turn(
                h,
                at.saturating_duration_since(Instant::now()),
                std::rc::Rc::new(move || {
                    let _ = proxy.send_event(Wake::Turn);
                }),
            );
        }
    }

    #[cfg(not(windows))]
    fn keep_turning(&mut self, _el: &ActiveEventLoop) {}

    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) fn x11_child_fd(&self) -> Option<std::os::fd::RawFd> {
        self.desk.panes().find_map(|p| p.st.children.x11_fd())
    }

    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) fn drain_x11_child_events(&self) -> bool {
        // Every window's, also after one that had some.
        let mut any = false;
        for p in self.desk.panes() {
            any |= p.st.children.drain_x11_events();
        }
        any
    }

    /// Makes the first window. The rest of the loop is for an application that has one.
    fn open_first(&mut self, el: &ActiveEventLoop, mut config: Config) -> Result<(), OpenError> {
        if !config.resizable {
            // Another one is at least 520 by 360 unless it says less, as it always was.
            config.fit_min_size();
        }
        self.desk.kept = Inherited {
            app_id: config.app_id.clone(),
            dark: config.dark,
            dark_pinned: config.dark_pinned,
            background: config.background,
        };
        let key = self.desk.book.next_key();
        let opening = Opening {
            key,
            owner: None,
            fonts: self.fonts.index(&config),
            collect: self.desk.collect,
            gtk: gtk(&self.desk),
        };
        let pane = pane::open(el, &self.proxy, config, opening)?;
        self.desk.book.add(key, None, false);
        self.desk.put(pane);
        Ok(())
    }
}

/// Whether this is the host of `run_gtk`: only it offsets X11 children by the shadow's margin.
pub(super) fn gtk(desk: &Desk) -> bool {
    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    return desk.gtk;
    #[cfg(not(all(target_os = "linux", feature = "host-gtk")))]
    {
        let _ = desk;
        false
    }
}

/// Makes the window that stands in when none is open, unless it is there: a plain hidden one,
/// never shown.
pub(super) fn stand_in<M: Send + 'static>(
    desk: &mut Desk,
    fonts: &mut Fonts,
    el: &ActiveEventLoop,
    proxy: &Proxy<M>,
) -> Result<(), OpenError> {
    if desk.stand_in().is_some() {
        return Ok(());
    }
    let mut config = Config::new("").app_id(&desk.kept.app_id);
    // It takes no part in anything a person does.
    config.activate = false;
    config.resizable = false;
    config.winit_drop_target = false;
    let opening = Opening {
        key: WindowKey::NONE,
        owner: None,
        // The first window's: what the application measures with while nothing is open.
        fonts: if fonts.is_empty() {
            fonts.index(&config)
        } else {
            0
        },
        collect: false,
        gtk: false,
    };
    let mut pane = pane::open(el, proxy, config, opening)?;
    pane.fresh = false;
    pane.st.focused = false;
    pane.st.background = desk.kept.background;
    pane.st.vis.set_app_hidden(true);
    desk.put(pane);
    Ok(())
}

impl<A: App> ApplicationHandler<Wake<A::Message>> for Host<A> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let Some(config) = self.config.take() else {
            return;
        };
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        {
            self.gtk_pump_work = true;
        }
        if let Err(e) = self.open_first(el, config) {
            eprintln!("mdshared-ui host: {e}");
            self.desk.exit = true;
            el.exit();
            return;
        }
        self.started = true;
        let now = Instant::now();
        self.with(el, WindowKey::FIRST, |t| {
            t.call(now, |app, cx| app.start(cx));
            t.first_show(now);
        });
        // The contrast switch reaches no winit event on Windows: the host watches it (a no-op
        // elsewhere). After the first frame: it waits a few ms for its window. Each watch has one
        // wake in the process: every window is told by it.
        let proxy = self.proxy.0.clone();
        let motion = proxy.clone();
        platform::watch_motion_reduced(move || {
            let _ = motion.send_event(Wake::Motion);
        });
        platform::watch_contrast(move || {
            let _ = proxy.send_event(Wake::Contrast);
        });
        self.settle(el);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, wake: Wake<A::Message>) {
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        {
            self.gtk_pump_work = true;
        }
        if self.desk.exit || !self.started {
            // Winding down: what arrives now is dropped (`Proxy::send`'s doc).
            return;
        }
        let now = Instant::now();
        match wake {
            Wake::Message(m) => {
                self.with_app(el, |t| t.call(now, |app, cx| app.message(cx, m)));
            }
            // One for a window that has closed goes nowhere.
            Wake::MessageTo(key, m) => {
                if self.desk.book.is_open(key) {
                    self.with(el, key, |t| t.call(now, |app, cx| app.message(cx, m)));
                }
            }
            #[cfg(any(target_os = "macos", all(target_os = "linux", feature = "host-gtk")))]
            Wake::ChildFocus => self.each(el, |t| t.settle_child_focus(now)),
            #[cfg(all(feature = "layers", target_os = "macos"))]
            Wake::LayerPress(press) => {
                self.each(el, |t| {
                    // Only one window holds the layer pressed on.
                    let layer =
                        t.pane.st.layers.as_ref().and_then(|l| {
                            l.layer_of_target(press.target as *const std::ffi::c_void)
                        });
                    let button = super::layers::content_button(press.button);
                    if let (Some(layer), Some(button)) = (layer, button)
                        && !t.pane.st.blocked
                    {
                        let (x, y) = (press.x as f32, press.y as f32);
                        t.call(now, |app, cx| {
                            app.event(
                                cx,
                                super::Event::LayerPress {
                                    layer,
                                    x,
                                    y,
                                    button,
                                },
                            )
                        });
                    }
                })
            }
            Wake::Contrast => self.each(el, |t| t.read_contrast(now, true)),
            // Sent to turn the loop (the redraw's note); the turn is all it is for.
            #[cfg(windows)]
            Wake::Turn => {}
            // A held frame's time limit: committed here, and what waited is drawn, whichever
            // loop the thread is in (a border drag's sizing loop calls no `about_to_wait`
            // while the pointer is still).
            #[cfg(all(feature = "layers", windows))]
            Wake::LayersDue => self.each(el, |t| {
                // Come a little early: set again for what is left.
                if let Some(until) = t.release_due_layers(now) {
                    t.arm_hold_timer(until);
                }
                t.ask_frame();
            }),
            // A layer's content has a new frame: presented at the end of the turn.
            #[cfg(all(feature = "layers", target_os = "linux"))]
            Wake::Layers => {}
            Wake::Motion => {
                let reduced = platform::motion_reduced();
                self.each(el, |t| {
                    t.pane.anim.set_system_reduced(reduced);
                    // What moves now snaps, or what was still starts: the frame says which.
                    t.pane.st.damage.all();
                });
            }
            #[cfg(all(feature = "a11y", windows))]
            // Through `after`, so that a frame already asked for is drawn first and the
            // nodes read its layout.
            Wake::Refresh(key) => {
                self.with(el, key, |t| {
                    t.pane.st.touched = true;
                    t.after();
                });
            }
            #[cfg(all(feature = "a11y", windows))]
            Wake::Access(e) => {
                // The window it came from may have closed since.
                if let Some(key) = self.key_of(e.window_id) {
                    self.with(el, key, |t| match e.window_event {
                        // A window with a modal one over it takes nothing.
                        accesskit_winit::WindowEvent::ActionRequested(_) if t.pane.st.blocked => {}
                        accesskit_winit::WindowEvent::ActionRequested(req) => {
                            t.call(now, |app, cx| app.event(cx, super::Event::Action(req)));
                        }
                        // Not sent while the direct handler (`Latest`) is installed: it answers
                        // the first request, or sends `Wake::Refresh` when the tree was never
                        // built. Kept for an adapter that sends it.
                        accesskit_winit::WindowEvent::InitialTreeRequested => t.refresh_tree(false),
                        // Not sent on Windows (accesskit_winit drops the deactivation handler
                        // there): once asked, the tree is built for the life of the window.
                        accesskit_winit::WindowEvent::AccessibilityDeactivated => {}
                    });
                }
            }
        }
        self.settle(el);
        self.keep_turning(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        {
            self.gtk_pump_work = true;
        }
        #[cfg(all(feature = "a11y", windows))]
        let destroyed = matches!(event, WindowEvent::Destroyed);
        if let Some(key) = self.key_of(id) {
            self.with(el, key, |t| t.window_event(event));
            // Ended here, not in `about_to_wait`: a close from the system alone (the taskbar's
            // "Close window") is followed by no other event (mdview's finding).
            self.settle(el);
            self.keep_turning(el);
        }
        // After `settle`: a window the system destroyed left the desk only there.
        #[cfg(all(feature = "a11y", windows))]
        if destroyed {
            for l in self.desk.leaving.iter_mut().filter(|l| l.id == id) {
                l.gone = true;
            }
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        // Outside every window procedure: see `Leaving`.
        #[cfg(all(feature = "a11y", windows))]
        self.desk.leaving.retain(|l| !l.gone);
        let (next, worked) = self.end_turn(el);
        #[cfg(not(all(target_os = "linux", feature = "host-gtk")))]
        let _ = worked;
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        {
            self.gtk_pump_work |= worked.shown || worked.timers;
        }
        if self.desk.exit {
            return;
        }
        el.set_control_flow(match next {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        });
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        {
            self.next_deadline = next;
        }
    }
}

#[cfg(all(test, windows))]
#[path = "loop_tests.rs"]
mod loop_tests;
